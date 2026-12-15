//! The debugging tool (local builds only: `--features devtools`; release builds have none
//! of this). It records what the app does — every stroke point by point, every action, and
//! where each frame's time goes, step by step — to find what makes it slow or freeze.
//!
//! - `<state>/devtools/session-<time>.jsonl`: one line per event. `slow` and `freeze` lines
//!   are frames over 25 ms / 250 ms with their steps; `stuck` lines are written by a
//!   watchdog *while* a frame is still running, with the steps it is inside (so a freeze is
//!   caught even if the app never comes back); `stroke` lines carry each stroke's timings.
//! - `<state>/devtools/strokes/stroke-<time>-<n>.json`: each stroke, replayable.
//! - F12 shows the timings overlay.
//! - `krayumi --devtools-replay <stroke.json> [--repeat 3] [--hold 600 --drag 60]` runs a
//!   recorded stroke again with no window and prints where its time went. `--hold` keeps the
//!   pen down at the end (QuickShape snaps), `--drag` then moves it that many times (a held
//!   shape dragged): the gesture behind the chalk freeze of 2026-12-08.
//!
//! The lines can be changed with `KRAYUMI_DEVTOOLS_SLOW_MS` and `KRAYUMI_DEVTOOLS_FREEZE_MS`;
//! `KRAYUMI_DEVTOOLS=0` turns the recording off for a run. Nothing here is ever sent
//! anywhere: bug reports and crash reports don't read this folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::shell::engine::{Engine, Phase, Sample};
use crate::state::{State, Tool};

/// The overlay shown (F12).
pub static OVERLAY: AtomicBool = AtomicBool::new(false);

/// The folder the recordings go in.
pub fn folder() -> PathBuf {
    crate::paths::state_dir().join("devtools")
}

fn env_ms(name: &str, default: u64) -> Duration {
    let ms = match std::env::var(name) {
        Ok(v) => v.trim().parse().unwrap_or_else(|_| {
            eprintln!("krayumi devtools: {name}={v} isn't a number of ms; {default} it is");
            default
        }),
        Err(_) => default,
    };
    Duration::from_millis(ms)
}

/// Starts recording (once, at start-up).
pub fn start() {
    if std::env::var("KRAYUMI_DEVTOOLS").is_ok_and(|v| v == "0") {
        return;
    }
    let lines = krayumi_probe::Lines {
        slow: env_ms("KRAYUMI_DEVTOOLS_SLOW_MS", 25),
        freeze: env_ms("KRAYUMI_DEVTOOLS_FREEZE_MS", 250),
        stroke_files: true,
    };
    start_with(lines);
}

fn start_with(lines: krayumi_probe::Lines) {
    match krayumi_probe::start(folder(), lines) {
        Ok(log) => eprintln!("krayumi devtools: recording to {}", log.display()),
        Err(e) => eprintln!("krayumi devtools: can't record ({e})"),
    }
}

/// F12 held down (its repeats ignored).
static F12_DOWN: AtomicBool = AtomicBool::new(false);

/// The overlay on or off (its Hide button).
pub fn toggle_overlay() {
    OVERLAY.fetch_xor(true, Ordering::Relaxed);
}

/// F12 pressed or let go: the overlay turned on or off once a press. Whether it changed.
pub fn f12(pressed: bool) -> bool {
    let was = F12_DOWN.swap(pressed, Ordering::Relaxed);
    if pressed && !was {
        toggle_overlay();
        return true;
    }
    false
}

/// A recorded stroke, read back.
pub fn read_stroke(path: &Path) -> Result<krayumi_probe::Recorded, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let f = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let canvas = v
        .get("canvas")
        .and_then(|c| c.as_array())
        .map(|c| {
            (
                c.first().and_then(|x| x.as_u64()).unwrap_or(1920) as u32,
                c.get(1).and_then(|x| x.as_u64()).unwrap_or(1080) as u32,
            )
        })
        .unwrap_or((1920, 1080));
    let points = v
        .get("points")
        .and_then(|p| p.as_array())
        .ok_or("no points")?
        .iter()
        .filter_map(|p| {
            let a = p.as_array()?;
            let n = |i: usize| a.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
            Some([n(0), n(1), n(2), n(3), n(4), n(5)])
        })
        .collect::<Vec<_>>();
    if points.is_empty() {
        return Err("the stroke has no points".into());
    }
    Ok(krayumi_probe::Recorded {
        brush: v.get("brush").and_then(|x| x.as_str()).unwrap_or("").into(),
        tool: v
            .get("tool")
            .and_then(|x| x.as_str())
            .unwrap_or("Brush")
            .into(),
        size: f("size"),
        opacity: f("opacity"),
        canvas,
        colour: v
            .get("colour")
            .and_then(|c| c.as_array())
            .map(|c| {
                std::array::from_fn(|i| c.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32)
            })
            .unwrap_or([0.1, 0.1, 0.1]),
        line_layer: v
            .get("lineLayer")
            .and_then(|x| x.as_bool())
            .unwrap_or(false),
        shape_hold_ms: v.get("shapeHoldMs").and_then(|x| x.as_u64()).unwrap_or(550) as u32,
        points,
    })
}

fn tool_of(name: &str) -> Tool {
    match name {
        "Eraser" => Tool::Eraser,
        "Smudge" => Tool::Smudge,
        _ => Tool::Brush,
    }
}

/// How a replay goes.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReplayOptions {
    pub repeat: u32,
    /// the pen held still at the end this long, ms (QuickShape)
    pub hold_ms: u64,
    /// then dragged this many moves (a held shape moved)
    pub drag: u32,
}

/// One replay's result.
#[derive(Debug, Clone, Default)]
pub struct ReplayResult {
    /// each frame's work, ms
    pub frames: Vec<f32>,
    /// each drag move's work, ms (with `drag`)
    pub drag_moves: Vec<f32>,
    /// the held shape slid as pixels during the drag (too slow to repaint at every move)
    pub slid: bool,
}

fn pct(v: &[f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() as f32 - 1.0) * q).round() as usize]
}

/// Runs a recorded stroke again, headless, frame by frame as the app would (points grouped
/// by their time into ~16 ms frames, a tick after each group).
pub fn replay_once(rec: &krayumi_probe::Recorded, o: &ReplayOptions) -> ReplayResult {
    let mut s = State::demo();
    s.view.doc_w = rec.canvas.0;
    s.view.doc_h = rec.canvas.1;
    let mut e = Engine::new(rec.canvas.0, rec.canvas.1);
    e.tick(&mut s, Instant::now());
    s.tool = tool_of(&rec.tool);
    match s.tool {
        Tool::Eraser => s.eraser_id = rec.brush.clone(),
        Tool::Smudge => s.smudge_id = rec.brush.clone(),
        _ => s.brush_id = rec.brush.clone(),
    }
    if rec.size > 0.0 {
        s.brush_scale = rec.size;
    }
    if rec.opacity > 0.0 {
        s.colour[3] = rec.opacity;
    }
    (s.colour[0], s.colour[1], s.colour[2]) = (rec.colour[0], rec.colour[1], rec.colour[2]);
    s.settings.shape_hold_ms = rec.shape_hold_ms;
    if rec.line_layer {
        e.apply(&mut s, &crate::state::Action::NewLayer);
        let l = e.painter.active_layer();
        e.painter.set_lines_silent(l, true);
    }
    e.tick(&mut s, Instant::now());
    let smp = |p: &[f32; 6]| Sample {
        x: p[0],
        y: p[1],
        pressure: p[2],
        tilt: (p[3], p[4]),
        ms: p[5] as u32,
    };
    let mut out = ReplayResult::default();
    let pts = &rec.points;
    let frame = |e: &mut Engine, s: &mut State, f: &mut dyn FnMut(&mut Engine, &mut State)| {
        krayumi_probe::frame_begin();
        let t = Instant::now();
        f(e, s);
        e.tick(s, Instant::now());
        let took = t.elapsed().as_secs_f32() * 1000.0;
        krayumi_probe::frame_end();
        took
    };
    out.frames.push(frame(&mut e, &mut s, &mut |e, s| {
        e.pointer(s, Phase::Down, smp(&pts[0]))
    }));
    let mut i = 1;
    let last = if o.hold_ms > 0 || o.drag > 0 {
        pts.len()
    } else {
        pts.len().saturating_sub(1)
    };
    while i < last {
        let from = pts[i][5];
        let mut group = Vec::new();
        while i < last && pts[i][5] - from < 16.0 {
            group.push(pts[i]);
            i += 1;
        }
        out.frames.push(frame(&mut e, &mut s, &mut |e, s| {
            for p in &group {
                e.pointer(s, Phase::Move, smp(p));
            }
        }));
    }
    let Some(&end) = pts.last() else {
        return out;
    };
    if o.hold_ms > 0 {
        // (held still: the engine's clock is the real one, so the hold is waited for)
        let until = Instant::now() + Duration::from_millis(o.hold_ms);
        while Instant::now() < until {
            out.frames.push(frame(&mut e, &mut s, &mut |_, _| {}));
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    for k in 0..o.drag {
        // (round the end point, 40 px across: a held shape moved about)
        let a = k as f32 * 0.2;
        let p = [
            end[0] + 40.0 * a.cos(),
            end[1] + 40.0 * a.sin(),
            end[2],
            end[3],
            end[4],
            end[5] + 16.0 * (k + 1) as f32,
        ];
        let t = frame(&mut e, &mut s, &mut |e, s| {
            e.pointer(s, Phase::Move, smp(&p))
        });
        out.frames.push(t);
        out.drag_moves.push(t);
        out.slid |= e.float.is_some();
    }
    let up = if o.drag > 0 {
        let mut p = end;
        p[5] += 16.0 * (o.drag + 1) as f32;
        p
    } else {
        end
    };
    out.frames.push(frame(&mut e, &mut s, &mut |e, s| {
        e.pointer(s, Phase::Up, smp(&up))
    }));
    out
}

/// `krayumi --devtools-replay <stroke.json>`: replays and prints a report.
pub fn replay_cli(path: &str, o: ReplayOptions) -> Result<(), Box<dyn std::error::Error>> {
    // (timed as the app is, but its own strokes get no files: it would record itself)
    start_with(krayumi_probe::Lines {
        stroke_files: false,
        ..Default::default()
    });
    let rec = read_stroke(Path::new(path))?;
    if !matches!(rec.tool.as_str(), "Brush" | "Eraser" | "Smudge") {
        println!(
            "note: a {} stroke replays as a Brush stroke (only Brush, Eraser and Smudge replay as themselves)",
            rec.tool
        );
    }
    println!(
        "{}: {} {} points, size {}, canvas {}×{}",
        path,
        rec.tool,
        rec.points.len(),
        rec.size,
        rec.canvas.0,
        rec.canvas.1
    );
    println!("brush {}", rec.brush);
    for run in 1..=o.repeat.max(1) {
        let r = replay_once(&rec, &o);
        let total: f32 = r.frames.iter().sum();
        println!(
            "run {run}: {} frames, {:.0} ms in all; a frame p50 {:.2} ms, p95 {:.2} ms, worst {:.2} ms",
            r.frames.len(),
            total,
            pct(&r.frames, 0.5),
            pct(&r.frames, 0.95),
            pct(&r.frames, 1.0)
        );
        if !r.drag_moves.is_empty() {
            let n = r.drag_moves.len();
            let k = (n / 3).max(1);
            let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
            println!(
                "  held drag: {n} moves, p50 {:.2} ms, worst {:.2} ms; by thirds {:.2} / {:.2} / {:.2} ms",
                pct(&r.drag_moves, 0.5),
                pct(&r.drag_moves, 1.0),
                mean(&r.drag_moves[..k.min(n)]),
                mean(&r.drag_moves[k.min(n)..(2 * k).min(n)]),
                mean(&r.drag_moves[(2 * k).min(n)..])
            );
        }
    }
    if let Some(snap) = krayumi_probe::snapshot() {
        if let Some((t, steps)) = &snap.worst {
            println!("slowest recent frame {t:.1} ms:");
            for (n, ms) in steps {
                println!("  {ms:>8.2} ms  {n}");
            }
        }
        println!(
            "slow frames {}, freezes {}; the full log: {}",
            snap.slow_frames, snap.freezes, snap.folder
        );
    }
    // (the writer thread)
    std::thread::sleep(Duration::from_millis(200));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize) -> krayumi_probe::Recorded {
        krayumi_probe::Recorded {
            brush: crate::shell::engine::brushes::DEFAULT_BRUSH.into(),
            tool: "Brush".into(),
            size: 1.0,
            opacity: 1.0,
            canvas: (800, 600),
            colour: [0.1, 0.1, 0.1],
            line_layer: false,
            shape_hold_ms: 550,
            points: (0..n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    [
                        100.0 + 500.0 * t,
                        300.0 + 80.0 * (t * 6.0).sin(),
                        0.6,
                        0.0,
                        0.0,
                        i as f32 * 4.0,
                    ]
                })
                .collect(),
        }
    }

    #[test]
    fn a_recorded_stroke_reads_back_and_replays() {
        let rec = line(120);
        let dir = std::env::temp_dir().join(format!("kdt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("s.json");
        std::fs::write(&p, rec.to_json("\"timing\":{},")).unwrap();
        let back = read_stroke(&p).unwrap();
        assert_eq!(back.points.len(), 120);
        assert_eq!(back.canvas, (800, 600));
        assert_eq!(back.brush, rec.brush);
        let r = replay_once(&back, &ReplayOptions::default());
        assert!(r.frames.len() > 10, "{}", r.frames.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The freeze of 2026-12-08 (#719) as a guard: chalk, a heavy brush, held at the end of
    /// a long stroke (QuickShape snaps) and dragged about. Repainting it at every move froze
    /// the app; it must slide as pixels instead.
    #[test]
    fn a_held_chalk_shape_dragged_slides_as_pixels() {
        let mut rec = line(220);
        rec.brush = "aotz-039-chalk".into();
        rec.size = 3.0;
        rec.canvas = (2400, 1400);
        rec.shape_hold_ms = 200;
        for (i, p) in rec.points.iter_mut().enumerate() {
            // (a long, wavy stroke right across: a lot to repaint)
            let t = i as f32 / 220.0;
            p[0] = 100.0 + 2100.0 * t;
            p[1] = 700.0 + 300.0 * (t * 9.0).sin();
        }
        assert!(
            crate::shell::engine::brush_by_id(&rec.brush).is_some(),
            "the chalk brush"
        );
        let r = replay_once(
            &rec,
            &ReplayOptions {
                repeat: 1,
                hold_ms: 450,
                drag: 30,
            },
        );
        assert_eq!(r.drag_moves.len(), 30);
        assert!(
            r.slid,
            "the held chalk shape repainted at every move instead of sliding"
        );
    }
}
