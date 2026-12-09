//! The recorder (local builds only).
//!
//! The app's thread (the one that called [`start`]) notes where it is: a stack of named
//! steps, each with its start and the time its own inner steps took. When a step ends, its
//! whole time and its *own* time (less its inner steps) are added to the frame's list. At
//! the end of each frame the steps are added up; a frame over the slow line is written down
//! with its steps, the culprit (the step with the most time of its own) first. Waits that
//! aren't work (pacing, playback holding a frame) are left out with [`waiting`]. A watchdog
//! thread looks at the stack every 50 ms: a frame still running past the freeze line is
//! written down while it's still stuck, with the steps it's inside, and again as it goes on.
//! Strokes are kept point by point with what each point cost, times from the stroke's start,
//! and written to their own file for replaying.
//!
//! Spans from other threads are ignored: one stack, the app's own.
//!
//! Everything is written by a writer thread to `<folder>/session-<time>.jsonl` (one JSON
//! object a line) and `<folder>/strokes/stroke-<time>-<pid>-<n>.json`.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{Recorded, Snapshot, StrokeStats, quote};

/// How long a frame may take before it's written down as slow, and as a freeze; whether
/// strokes get files of their own (not for replays: they'd record themselves).
#[derive(Debug, Clone, Copy)]
pub struct Lines {
    pub slow: Duration,
    pub freeze: Duration,
    pub stroke_files: bool,
}

impl Default for Lines {
    fn default() -> Self {
        Lines {
            slow: Duration::from_millis(25),
            freeze: Duration::from_millis(250),
            stroke_files: true,
        }
    }
}

/// A step's numbers: times run, whole ns, longest ns, own ns (less its inner steps).
#[derive(Debug, Clone, Copy, Default)]
struct Step {
    count: u64,
    total: u64,
    most: u64,
    own: u64,
}

impl Step {
    fn add(&mut self, total: u64, own: u64) {
        self.count += 1;
        self.total += total;
        self.most = self.most.max(total);
        self.own += own;
    }
}

struct Stroke {
    rec: Recorded,
    started: Instant,
    /// the first point's input time, ms (the points' times are from it)
    t0: Option<u32>,
    /// each point's engine time, ns, and their sum and the longest (kept as they come)
    took: Vec<u64>,
    took_sum: u64,
    took_most: u64,
    steps: HashMap<&'static str, Step>,
    slow_frames: u32,
}

/// The slowest recent frame: its ms, its slowest steps (by their own time), and when.
type Worst = (f32, Vec<(&'static str, f32)>, Instant);

/// A step being run: its name, start, and its inner steps' time so far.
type Open = (&'static str, Instant, u64);

struct Rec {
    started: Instant,
    lines: Lines,
    out: Option<Sender<Out>>,
    folder: PathBuf,
    recording: bool,
    /// the app's own thread: the one whose steps count
    app: ThreadId,
    stack: Vec<Open>,
    frame_steps: HashMap<&'static str, Step>,
    frame_start: Option<Instant>,
    /// time this frame spent waiting (not work), and since when it's waiting now
    frame_waited: Duration,
    waiting_since: Option<Instant>,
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

/// The recorder, on the app's own thread only.
fn rec_here() -> Option<std::sync::MutexGuard<'static, Rec>> {
    let r = rec()?;
    (r.app == std::thread::current().id()).then_some(r)
}

fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

fn ms_of(ns: u64) -> f32 {
    ns as f32 / 1e6
}

/// Starts recording into `folder` (made if missing), from the app's own thread. Called once
/// at start-up; the calls below do nothing before it. Returns the session log's path.
pub fn start(folder: PathBuf, lines: Lines) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder.join("strokes"))?;
    // (a cap: the newest sessions and strokes are kept, so the folder can't fill the disk)
    trim(&folder, "session-", 30);
    trim(&folder.join("strokes"), "stroke-", 1000);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let log = folder.join(format!("session-{stamp}-{}.jsonl", std::process::id()));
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
        app: std::thread::current().id(),
        stack: Vec::new(),
        frame_steps: HashMap::new(),
        frame_start: None,
        frame_waited: Duration::ZERO,
        waiting_since: None,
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
            .map(|(n, at, _)| format!("[{},{:.1}]", quote(n), ms(now - *at)))
            .collect();
        format!("[{}]", parts.join(","))
    }
    fn stack_names(&self) -> String {
        let v: Vec<&str> = self.stack.iter().map(|(n, _, _)| *n).collect();
        if v.is_empty() {
            "(between steps)".into()
        } else {
            v.join(" › ")
        }
    }
    fn stroke_brief(&self) -> String {
        self.stroke.as_ref().map_or("null".into(), |s| {
            format!(
                "{{\"brush\":{},\"points\":{}}}",
                quote(&s.rec.brush),
                s.rec.points.len()
            )
        })
    }
}

/// Steps as JSON, `[name, times, whole ms, longest ms, own ms]`, most time of their own first.
fn steps_text(steps: &[(&'static str, Step)], most: usize) -> String {
    let parts: Vec<String> = steps
        .iter()
        .take(most)
        .map(|(n, s)| {
            format!(
                "[{},{},{:.2},{:.2},{:.2}]",
                quote(n),
                s.count,
                ms_of(s.total),
                ms_of(s.most),
                ms_of(s.own)
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}

fn by_own(map: impl IntoIterator<Item = (&'static str, Step)>) -> Vec<(&'static str, Step)> {
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.1.own));
    v
}

fn watchdog() {
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let Some(mut r) = rec() else { return };
        // (a wait isn't work: nothing is stuck while the frame waits)
        if r.waiting_since.is_some() {
            continue;
        }
        let Some(start) = r.frame_start else { continue };
        let now = Instant::now();
        let long = (now - start).saturating_sub(r.frame_waited);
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
                r.stroke_brief()
            );
            r.write("stuck", &body);
        }
    }
}

/// A named step, timed until dropped (on the app's own thread; elsewhere nothing).
pub struct Span(Option<(&'static str, Instant)>);

pub fn span(name: &'static str) -> Span {
    let Some(mut r) = rec_here() else {
        return Span(None);
    };
    let now = Instant::now();
    r.stack.push((name, now, 0));
    Span(Some((name, now)))
}

impl Drop for Span {
    fn drop(&mut self) {
        let Some((name, at)) = self.0 else { return };
        let Some(mut r) = rec_here() else { return };
        let ns = at.elapsed().as_nanos() as u64;
        // its own entry (steps end in the order they began; a guard dropped early mustn't
        // take another's place), and the time its inner steps took
        let Some(i) = r.stack.iter().rposition(|(n, t, _)| *n == name && *t == at) else {
            return;
        };
        let inner = r.stack[i].2;
        r.stack.truncate(i);
        // (its time is its parent's inner time)
        if let Some(p) = r.stack.last_mut() {
            p.2 += ns;
        }
        let own = ns.saturating_sub(inner);
        r.frame_steps.entry(name).or_default().add(ns, own);
        if let Some(s) = &mut r.stroke {
            s.steps.entry(name).or_default().add(ns, own);
        }
    }
}

pub fn measure<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    let _s = span(name);
    f()
}

/// A wait that isn't work (pacing a frame, playback holding one until it's due): left out
/// of the frame's time, and the watchdog doesn't count it.
pub fn waiting<R>(f: impl FnOnce() -> R) -> R {
    if let Some(mut r) = rec_here() {
        r.waiting_since = Some(Instant::now());
    }
    let out = f();
    if let Some(mut r) = rec_here()
        && let Some(t) = r.waiting_since.take()
    {
        r.frame_waited += t.elapsed();
    }
    out
}

/// Something that happened: `text` is the JSON object's other fields (`"a":1,"b":"x"`), or
/// a plain description (put in `"what"`) when it doesn't start with a quote. (The text is
/// made before the recorder is locked.)
pub fn event(kind: &'static str, text: impl FnOnce() -> String) {
    if !rec().is_some_and(|r| r.recording) {
        return;
    }
    let t = text();
    let body = if t.starts_with('"') || t.is_empty() {
        t
    } else {
        format!("\"what\":{}", quote(&t))
    };
    if let Some(r) = rec() {
        r.write(kind, &body);
    }
}

/// A frame's work begins (after waiting for input).
pub fn frame_begin() {
    let Some(mut r) = rec_here() else { return };
    r.frame_start = Some(Instant::now());
    r.frame_noted = Duration::ZERO;
    r.frame_waited = Duration::ZERO;
    r.waiting_since = None;
    r.frame_steps.clear();
}

/// A frame given up without its time noted (the loop left: its window or device going).
pub fn frame_drop() {
    let Some(mut r) = rec_here() else { return };
    r.frame_start = None;
    r.waiting_since = None;
    r.frame_steps.clear();
    r.stack.clear();
}

/// Drops the frame when the loop it's made in is left, however it's left.
pub struct LoopGuard;

impl Drop for LoopGuard {
    fn drop(&mut self) {
        frame_drop();
    }
}

/// The frame's work is done (presented).
pub fn frame_end() {
    let Some(mut r) = rec_here() else { return };
    let Some(start) = r.frame_start.take() else {
        return;
    };
    let took = start.elapsed().saturating_sub(r.frame_waited);
    let t = ms(took);
    r.frames.push_back(t);
    while r.frames.len() > 240 {
        r.frames.pop_front();
    }
    let steps = by_own(r.frame_steps.drain());
    let top: Vec<(&'static str, f32)> = steps
        .iter()
        .take(6)
        .map(|(n, s)| (*n, ms_of(s.own)))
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
        // (the culprit: the step with the most time of its own)
        let culprit = steps.first().map_or("(no step named)", |(n, _)| *n);
        if frozen {
            r.freezes += 1;
            if r.longest_freeze.as_ref().is_none_or(|(m, _)| t > *m) {
                r.longest_freeze = Some((t, culprit.to_string()));
            }
        }
        let body = format!(
            "\"ms\":{t:.2},\"culprit\":{},\"steps\":{},\"stroke\":{}",
            quote(culprit),
            steps_text(&steps, usize::MAX),
            r.stroke_brief()
        );
        r.write(if frozen { "freeze" } else { "slow" }, &body);
    }
}

/// A stroke begins (the pen or button down on the canvas, a drawing tool).
pub fn stroke_begin(make: impl FnOnce() -> Recorded) {
    if rec_here().is_none() {
        return;
    }
    let rec = make();
    let Some(mut r) = rec_here() else { return };
    r.last_stroke = Some(StrokeStats {
        brush: rec.brush.clone(),
        live: true,
        ..Default::default()
    });
    r.stroke = Some(Stroke {
        rec,
        started: Instant::now(),
        t0: None,
        took: Vec::new(),
        took_sum: 0,
        took_most: 0,
        steps: HashMap::new(),
        slow_frames: 0,
    });
}

/// A point of the stroke: x, y, pressure, tilt x, tilt y, and its input time (ms, any
/// clock: kept from the stroke's first point, so it stays exact however long the
/// computer has been on).
pub fn stroke_point(p: [f32; 5], ms: u32) {
    let Some(mut r) = rec_here() else { return };
    if let Some(s) = &mut r.stroke {
        let t0 = *s.t0.get_or_insert(ms);
        let t = ms.wrapping_sub(t0) as f32;
        s.rec.points.push([p[0], p[1], p[2], p[3], p[4], t]);
    }
}

/// What the engine took for the stroke's last point.
pub fn stroke_point_took(ns: u64) {
    let Some(mut r) = rec_here() else { return };
    let Some(s) = &mut r.stroke else { return };
    s.took.push(ns);
    s.took_sum += ns;
    s.took_most = s.took_most.max(ns);
    let (worst, mean, points) = (
        ms_of(s.took_most),
        ms_of(s.took_sum) / s.took.len() as f32,
        s.rec.points.len(),
    );
    if let Some(l) = &mut r.last_stroke {
        (l.points, l.worst_ms, l.mean_ms) = (points, worst, mean);
    }
}

/// The stroke ends: written to its own file, with its timings in the session log.
pub fn stroke_end() {
    let Some(s) = rec_here().and_then(|mut r| r.stroke.take()) else {
        return;
    };
    // (the sorting and the JSON made with the recorder unlocked)
    let mut took = s.took.clone();
    took.sort_unstable();
    let at = |q: f32| {
        took.get(((took.len() as f32 - 1.0) * q).round() as usize)
            .map_or(0.0, |v| ms_of(*v))
    };
    let (p50, p95, worst) = (at(0.5), at(0.95), at(1.0));
    let mean = if took.is_empty() {
        0.0
    } else {
        ms_of(s.took_sum) / took.len() as f32
    };
    let steps = by_own(s.steps.iter().map(|(n, st)| (*n, *st)));
    let timing = format!(
        "\"seconds\":{:.3},\"pointMs\":{{\"mean\":{mean:.3},\"p50\":{p50:.3},\"p95\":{p95:.3},\"worst\":{worst:.3}}},\"slowFrames\":{},\"steps\":{}",
        s.started.elapsed().as_secs_f32(),
        s.slow_frames,
        steps_text(&steps, 16)
    );
    let Some(mut r) = rec_here() else { return };
    r.strokes_written += 1;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let name = format!(
        "stroke-{stamp}-{}-{}.json",
        std::process::id(),
        r.strokes_written
    );
    let file = r.folder.join("strokes").join(&name);
    let filed = r.lines.stroke_files && r.recording;
    if filed && let Some(o) = &r.out {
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
        if filed {
            quote(&file.to_string_lossy())
        } else {
            "null".into()
        }
    );
    r.write("stroke", &body);
    r.last_stroke = Some(StrokeStats {
        brush: s.rec.brush.clone(),
        points: s.rec.points.len(),
        worst_ms: worst,
        mean_ms: mean,
        live: false,
        file: filed.then(|| file.to_string_lossy().into_owned()),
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

    /// One test (the recorder is one a process): a stuck frame noted while stuck, the
    /// culprit by its own time, other threads' steps left out, a wait not counted, times
    /// kept from the stroke's start, pausing, and the stroke's file.
    #[test]
    fn the_recorder_notes_what_it_should() {
        let dir = std::env::temp_dir().join(format!("probe-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = start(
            dir.clone(),
            Lines {
                slow: Duration::from_millis(5),
                freeze: Duration::from_millis(60),
                stroke_files: true,
            },
        )
        .unwrap();
        frame_begin();
        // (a long uptime's clock: the times are kept from the stroke's first point)
        let t0 = 3_900_000_000u32;
        stroke_begin(|| Recorded {
            brush: "chalk".into(),
            tool: "Brush".into(),
            size: 12.0,
            opacity: 1.0,
            canvas: (100, 100),
            ..Default::default()
        });
        for i in 0..3u32 {
            stroke_point([i as f32, 0.0, 0.5, 0.0, 0.0], t0.wrapping_add(i * 7));
            let t = Instant::now();
            {
                let _a = span("engine.pointer");
                let _b = span("held.repaint");
                std::thread::sleep(Duration::from_millis(if i == 1 { 200 } else { 1 }));
            }
            stroke_point_took(t.elapsed().as_nanos() as u64);
        }
        // (another thread's step: not on the app's stack)
        std::thread::spawn(|| {
            let _x = span("worker.step");
            std::thread::sleep(Duration::from_millis(5));
        })
        .join()
        .unwrap();
        // (a wait: not the frame's work)
        waiting(|| std::thread::sleep(Duration::from_millis(300)));
        frame_end();
        stroke_end();
        // a frame of only waiting isn't slow
        let slow_before = snapshot().unwrap().slow_frames;
        frame_begin();
        waiting(|| std::thread::sleep(Duration::from_millis(40)));
        frame_end();
        assert_eq!(snapshot().unwrap().slow_frames, slow_before);
        // paused: nothing written
        set_recording(false);
        event("hidden", || "not written".into());
        set_recording(true);
        // (the writer thread)
        std::thread::sleep(Duration::from_millis(300));
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("\"k\":\"stuck\""), "{text}");
        assert!(text.contains("held.repaint"), "{text}");
        assert!(text.contains("\"k\":\"freeze\""), "{text}");
        assert!(
            text.contains("\"culprit\":\"held.repaint\""),
            "the inner step is the culprit, not its caller: {text}"
        );
        assert!(!text.contains("worker.step"), "{text}");
        assert!(!text.contains("not written"), "{text}");
        assert!(text.contains("\"k\":\"stroke\""), "{text}");
        let strokes: Vec<_> = std::fs::read_dir(dir.join("strokes"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(strokes.len(), 1);
        let body = std::fs::read_to_string(strokes[0].path()).unwrap();
        assert!(body.contains(",0]") && body.contains(",14]"), "{body}");
        let snap = snapshot().unwrap();
        assert_eq!(snap.freezes, 1);
        assert_eq!(snap.longest_freeze.unwrap().1, "held.repaint");
        let st = snap.stroke.unwrap();
        assert!(st.worst_ms >= 190.0);
        // the freeze is the work, not the wait: about 200 ms, not 500
        let worst = snap.frames.iter().copied().fold(0.0, f32::max);
        assert!(worst < 400.0, "{worst}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
