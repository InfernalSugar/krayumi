//! The recorder (local builds only).
//!
//! The app's thread notes where it is (a stack of named steps, each with its start) and what
//! each finished step took; at the end of each frame the frame's steps are added up. A frame
//! over the slow line is written down with its steps. A watchdog thread looks at the stack
//! every 50 ms: a frame still running after the freeze line is written down while it is
//! still stuck, with the steps it is inside, and again as it goes on. Strokes are kept point
//! by point with what each point cost, and written to their own file for replaying.
//!
//! Everything is written by a writer thread to `<folder>/session-<time>.jsonl` (one JSON
//! object a line) and `<folder>/strokes/stroke-<time>-<n>.json`.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{Recorded, Snapshot, StrokeStats, quote};

/// How long a frame may take before it's written down as slow, and as a freeze.
#[derive(Debug, Clone, Copy)]
pub struct Lines {
    pub slow: Duration,
    pub freeze: Duration,
}

impl Default for Lines {
    fn default() -> Self {
        Lines {
            slow: Duration::from_millis(25),
            freeze: Duration::from_millis(250),
        }
    }
}

struct Stroke {
    rec: Recorded,
    started: Instant,
    /// each point's engine time, ns
    took: Vec<u64>,
    /// the steps run while it was drawn: count, total and longest ns
    steps: HashMap<&'static str, (u64, u64, u64)>,
    /// the slow frames during it
    slow_frames: u32,
}

/// The slowest recent frame: its ms, its slowest steps, and when.
type Worst = (f32, Vec<(&'static str, f32)>, Instant);

struct Rec {
    started: Instant,
    lines: Lines,
    out: Option<Sender<Out>>,
    folder: PathBuf,
    recording: bool,
    /// the steps the app's thread is inside: name and start
    stack: Vec<(&'static str, Instant)>,
    /// this frame's finished steps: count, total ns, longest ns
    frame_steps: HashMap<&'static str, (u64, u64, u64)>,
    frame_start: Option<Instant>,
    /// the watchdog's last note of this frame (it notes again at 2×, 4×… the freeze line)
    frame_noted: Duration,
    frames: VecDeque<f32>,
    worst: Option<Worst>,
    stroke: Option<Stroke>,
    last_stroke: Option<StrokeStats>,
    strokes_written: u64,
    slow_frames: u64,
    freezes: u64,
    longest_freeze: Option<(f32, String)>,
}

enum Out {
    Line(String),
    Stroke(String, String),
}

static REC: OnceLock<Mutex<Rec>> = OnceLock::new();

fn rec() -> Option<std::sync::MutexGuard<'static, Rec>> {
    REC.get()
        .map(|m| m.lock().unwrap_or_else(|e| e.into_inner()))
}

fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

/// Starts recording into `folder` (made if missing). Called once at start-up; the calls
/// below do nothing before it. Returns the session log's path.
pub fn start(folder: PathBuf, lines: Lines) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder.join("strokes"))?;
    // (a cap: the newest sessions and strokes are kept, so the folder can't fill the disk)
    trim(&folder, "session-", 30);
    trim(&folder.join("strokes"), "stroke-", 1000);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let log = folder.join(format!("session-{stamp}.jsonl"));
    let mut file = std::io::BufWriter::new(std::fs::File::create(&log)?);
    let (tx, rx) = channel::<Out>();
    let strokes = folder.join("strokes");
    std::thread::Builder::new()
        .name("probe-writer".into())
        .spawn(move || {
            for o in rx {
                match o {
                    Out::Line(l) => {
                        let _ = file.write_all(l.as_bytes());
                        let _ = file.write_all(b"\n");
                        let _ = file.flush();
                    }
                    Out::Stroke(name, body) => {
                        let _ = std::fs::write(strokes.join(name), body);
                    }
                }
            }
        })?;
    let r = Rec {
        started: Instant::now(),
        lines,
        out: Some(tx),
        folder: folder.clone(),
        recording: true,
        stack: Vec::new(),
        frame_steps: HashMap::new(),
        frame_start: None,
        frame_noted: Duration::ZERO,
        frames: VecDeque::new(),
        worst: None,
        stroke: None,
        last_stroke: None,
        strokes_written: 0,
        slow_frames: 0,
        freezes: 0,
        longest_freeze: None,
    };
    if REC.set(Mutex::new(r)).is_err() {
        return Ok(log);
    }
    event("start", || {
        format!(
            "\"pid\":{},\"slowMs\":{},\"freezeMs\":{}",
            std::process::id(),
            ms(lines.slow),
            ms(lines.freeze)
        )
    });
    std::thread::Builder::new()
        .name("probe-watchdog".into())
        .spawn(watchdog)?;
    Ok(log)
}

/// Keeps the newest `keep` files named `<prefix>…` in `dir`.
fn trim(dir: &std::path::Path, prefix: &str, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut v: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.0));
    for (_, p) in v.into_iter().skip(keep) {
        let _ = std::fs::remove_file(p);
    }
}

impl Rec {
    fn t(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }
    fn write(&self, kind: &str, body: &str) {
        if !self.recording {
            return;
        }
        if let Some(o) = &self.out {
            let sep = if body.is_empty() { "" } else { "," };
            let _ = o.send(Out::Line(format!(
                "{{\"t\":{:.1},\"k\":{}{sep}{body}}}",
                self.t(),
                quote(kind)
            )));
        }
    }
    fn stack_text(&self, now: Instant) -> String {
        let parts: Vec<String> = self
            .stack
            .iter()
            .map(|(n, at)| format!("[{},{:.1}]", quote(n), ms(now - *at)))
            .collect();
        format!("[{}]", parts.join(","))
    }
    fn stack_names(&self) -> String {
        let v: Vec<&str> = self.stack.iter().map(|(n, _)| *n).collect();
        if v.is_empty() {
            "(between steps)".into()
        } else {
            v.join(" › ")
        }
    }
}

fn watchdog() {
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let Some(mut r) = rec() else { return };
        let Some(start) = r.frame_start else { continue };
        let now = Instant::now();
        let long = now - start;
        // (noted at the freeze line, then at twice, four times… as long)
        let next = if r.frame_noted.is_zero() {
            r.lines.freeze
        } else {
            r.frame_noted * 2
        };
        if long >= next {
            r.frame_noted = long;
            let body = format!(
                "\"ms\":{:.1},\"inside\":{},\"stroke\":{}",
                ms(long),
                r.stack_text(now),
                r.stroke.as_ref().map_or("null".into(), |s| format!(
                    "{{\"brush\":{},\"points\":{}}}",
                    quote(&s.rec.brush),
                    s.rec.points.len()
                ))
            );
            r.write("stuck", &body);
        }
    }
}

/// A named step, timed until dropped.
pub struct Span(Option<(&'static str, Instant)>);

pub fn span(name: &'static str) -> Span {
    let Some(mut r) = rec() else {
        return Span(None);
    };
    let now = Instant::now();
    r.stack.push((name, now));
    Span(Some((name, now)))
}

impl Drop for Span {
    fn drop(&mut self) {
        let Some((name, at)) = self.0 else { return };
        let Some(mut r) = rec() else { return };
        let ns = at.elapsed().as_nanos() as u64;
        // (its own entry: steps end in the order they began, but a dropped-early guard
        // mustn't take another's place)
        if let Some(i) = r.stack.iter().rposition(|(n, t)| *n == name && *t == at) {
            r.stack.truncate(i);
        }
        let e = r.frame_steps.entry(name).or_default();
        e.0 += 1;
        e.1 += ns;
        e.2 = e.2.max(ns);
        if let Some(s) = &mut r.stroke {
            let e = s.steps.entry(name).or_default();
            e.0 += 1;
            e.1 += ns;
            e.2 = e.2.max(ns);
        }
    }
}

pub fn measure<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    let _s = span(name);
    f()
}

/// Something that happened: `text` is the JSON object's other fields (`"a":1,"b":"x"`), or
/// a plain description (put in `"what"`) when it doesn't start with a quote.
pub fn event(kind: &'static str, text: impl FnOnce() -> String) {
    let Some(r) = rec() else { return };
    if !r.recording {
        return;
    }
    let t = text();
    let body = if t.starts_with('"') || t.is_empty() {
        t
    } else {
        format!("\"what\":{}", quote(&t))
    };
    r.write(kind, &body);
}

/// A frame's work begins (after waiting for input).
pub fn frame_begin() {
    let Some(mut r) = rec() else { return };
    r.frame_start = Some(Instant::now());
    r.frame_noted = Duration::ZERO;
    r.frame_steps.clear();
}

/// The frame's work is done (presented).
pub fn frame_end() {
    let Some(mut r) = rec() else { return };
    let Some(start) = r.frame_start.take() else {
        return;
    };
    let took = start.elapsed();
    let t = ms(took);
    r.frames.push_back(t);
    while r.frames.len() > 240 {
        r.frames.pop_front();
    }
    let mut steps: Vec<(&'static str, (u64, u64, u64))> = r.frame_steps.drain().collect();
    steps.sort_by_key(|e| std::cmp::Reverse(e.1.1));
    let top: Vec<(&'static str, f32)> = steps
        .iter()
        .take(6)
        .map(|(n, (_, total, _))| (*n, *total as f32 / 1e6))
        .collect();
    // the slowest recent frame (forgotten after 5 s)
    let now = Instant::now();
    let keep = r
        .worst
        .as_ref()
        .is_some_and(|(w, _, at)| *w >= t && now - *at < Duration::from_secs(5));
    if !keep {
        r.worst = Some((t, top.clone(), now));
    }
    if took >= r.lines.slow {
        r.slow_frames += 1;
        if let Some(s) = &mut r.stroke {
            s.slow_frames += 1;
        }
        let frozen = took >= r.lines.freeze;
        if frozen {
            r.freezes += 1;
            let what = top
                .first()
                .map_or("(no step named)".to_string(), |(n, _)| n.to_string());
            if r.longest_freeze.as_ref().is_none_or(|(m, _)| t > *m) {
                r.longest_freeze = Some((t, what));
            }
        }
        let parts: Vec<String> = steps
            .iter()
            .map(|(n, (c, total, most))| {
                format!(
                    "[{},{},{:.2},{:.2}]",
                    quote(n),
                    c,
                    *total as f32 / 1e6,
                    *most as f32 / 1e6
                )
            })
            .collect();
        let body = format!(
            "\"ms\":{t:.2},\"steps\":[{}],\"stroke\":{}",
            parts.join(","),
            r.stroke.as_ref().map_or("null".into(), |s| format!(
                "{{\"brush\":{},\"points\":{}}}",
                quote(&s.rec.brush),
                s.rec.points.len()
            ))
        );
        r.write(if frozen { "freeze" } else { "slow" }, &body);
    }
}

/// A stroke begins (the pen or button down on the canvas).
pub fn stroke_begin(make: impl FnOnce() -> Recorded) {
    let Some(mut r) = rec() else { return };
    let rec = make();
    r.last_stroke = Some(StrokeStats {
        brush: rec.brush.clone(),
        live: true,
        ..Default::default()
    });
    r.stroke = Some(Stroke {
        rec,
        started: Instant::now(),
        took: Vec::new(),
        steps: HashMap::new(),
        slow_frames: 0,
    });
}

/// A point of the stroke (x, y, pressure, tilt x, tilt y, ms).
pub fn stroke_point(p: [f32; 6]) {
    let Some(mut r) = rec() else { return };
    if let Some(s) = &mut r.stroke {
        s.rec.points.push(p);
    }
}

/// What the engine took for the stroke's last point.
pub fn stroke_point_took(ns: u64) {
    let Some(mut r) = rec() else { return };
    let Some(s) = &mut r.stroke else { return };
    s.took.push(ns);
    let worst = s.took.iter().copied().max().unwrap_or(0) as f32 / 1e6;
    let mean = s.took.iter().sum::<u64>() as f32 / s.took.len() as f32 / 1e6;
    let points = s.rec.points.len();
    if let Some(l) = &mut r.last_stroke {
        (l.points, l.worst_ms, l.mean_ms) = (points, worst, mean);
    }
}

/// The stroke ends: written to its own file, with its timings in the session log.
pub fn stroke_end() {
    let Some(mut r) = rec() else { return };
    let Some(s) = r.stroke.take() else { return };
    let mut took = s.took.clone();
    took.sort_unstable();
    let at = |q: f32| {
        took.get(((took.len() as f32 - 1.0) * q).round() as usize)
            .map_or(0.0, |v| *v as f32 / 1e6)
    };
    let (p50, p95, worst) = (at(0.5), at(0.95), at(1.0));
    let mean = if took.is_empty() {
        0.0
    } else {
        took.iter().sum::<u64>() as f32 / took.len() as f32 / 1e6
    };
    let mut steps: Vec<_> = s.steps.iter().collect();
    steps.sort_by_key(|e| std::cmp::Reverse(e.1.1));
    let parts: Vec<String> = steps
        .iter()
        .take(16)
        .map(|(n, (c, total, most))| {
            format!(
                "[{},{},{:.2},{:.2}]",
                quote(n),
                c,
                *total as f32 / 1e6,
                *most as f32 / 1e6
            )
        })
        .collect();
    let timing = format!(
        "\"seconds\":{:.3},\"pointMs\":{{\"mean\":{mean:.3},\"p50\":{p50:.3},\"p95\":{p95:.3},\"worst\":{worst:.3}}},\"slowFrames\":{},\"steps\":[{}]",
        s.started.elapsed().as_secs_f32(),
        s.slow_frames,
        parts.join(",")
    );
    r.strokes_written += 1;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let name = format!("stroke-{stamp}-{}.json", r.strokes_written);
    let file = r.folder.join("strokes").join(&name);
    if r.recording
        && let Some(o) = &r.out
    {
        let _ = o.send(Out::Stroke(
            name.clone(),
            s.rec.to_json(&format!("\"timing\":{{{timing}}},")),
        ));
    }
    let body = format!(
        "\"brush\":{},\"tool\":{},\"size\":{},\"points\":{},\"file\":{},{timing}",
        quote(&s.rec.brush),
        quote(&s.rec.tool),
        s.rec.size,
        s.rec.points.len(),
        quote(&file.to_string_lossy())
    );
    r.write("stroke", &body);
    r.last_stroke = Some(StrokeStats {
        brush: s.rec.brush.clone(),
        points: s.rec.points.len(),
        worst_ms: worst,
        mean_ms: mean,
        live: false,
        file: Some(file.to_string_lossy().into_owned()),
    });
}

/// Recording started (a local build that called [`start`]).
pub fn active() -> bool {
    REC.get().is_some()
}

/// For the overlay.
pub fn snapshot() -> Option<Snapshot> {
    let r = rec()?;
    Some(Snapshot {
        frames: r.frames.iter().copied().collect(),
        worst: r.worst.as_ref().map(|(t, v, _)| (*t, v.clone())),
        stroke: r.last_stroke.clone(),
        slow_frames: r.slow_frames,
        freezes: r.freezes,
        longest_freeze: r.longest_freeze.clone(),
        folder: r.folder.to_string_lossy().into_owned(),
        recording: r.recording,
    })
}

/// Pauses or resumes writing (the overlay's button).
pub fn set_recording(on: bool) {
    if let Some(mut r) = rec() {
        r.recording = on;
    }
}

/// The steps the app's thread is in now (for tests and the overlay).
pub fn inside() -> String {
    rec().map_or(String::new(), |r| r.stack_names())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stuck_frame_is_noted_while_stuck_and_a_stroke_gets_its_file() {
        let dir = std::env::temp_dir().join(format!("probe-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = start(
            dir.clone(),
            Lines {
                slow: Duration::from_millis(5),
                freeze: Duration::from_millis(60),
            },
        )
        .unwrap();
        frame_begin();
        stroke_begin(|| Recorded {
            brush: "chalk".into(),
            tool: "Brush".into(),
            size: 12.0,
            opacity: 1.0,
            canvas: (100, 100),
            points: vec![],
        });
        for i in 0..3 {
            stroke_point([i as f32, 0.0, 0.5, 0.0, 0.0, i as f32]);
            let t = Instant::now();
            {
                let _a = span("engine.pointer");
                let _b = span("held.repaint");
                std::thread::sleep(Duration::from_millis(if i == 1 { 200 } else { 1 }));
            }
            stroke_point_took(t.elapsed().as_nanos() as u64);
        }
        frame_end();
        stroke_end();
        // (the writer thread)
        std::thread::sleep(Duration::from_millis(300));
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("\"k\":\"stuck\""), "{text}");
        assert!(text.contains("held.repaint"), "{text}");
        assert!(text.contains("\"k\":\"freeze\""), "{text}");
        assert!(text.contains("\"k\":\"stroke\""), "{text}");
        let strokes: Vec<_> = std::fs::read_dir(dir.join("strokes")).unwrap().collect();
        assert_eq!(strokes.len(), 1);
        let snap = snapshot().unwrap();
        assert_eq!(snap.freezes, 1);
        assert!(snap.stroke.unwrap().worst_ms >= 190.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
