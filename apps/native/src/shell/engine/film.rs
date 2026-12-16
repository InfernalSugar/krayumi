//! Films of the drawing being made, as the current app's (`film.ts`, the page's `runFilm`):
//!
//! - **Timelapse:** the pictures taken after every change (the file's, then this session's),
//!   played over about the length chosen, ending on the finished picture held 1.5 s.
//! - **Drawn live:** the strokes of the frame showing drawn again at the speed they were
//!   drawn (2×, 4×, 8×; long pauses shortened), the lines held, then an eased dissolve into
//!   the finished frame (fills and everything that isn't a stroke), through the cut's camera.
//!
//! Made on another thread into MP4, WebM or GIF (the export's encoder), with its progress;
//! Cancel stops it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use krayumi_export::{Format, Spec};

use super::Engine;
use super::strokelog::Logged;
use crate::state::State;

/// Frames a second of the films.
pub const FILM_FPS: u32 = 24;
const GAP_MIN: f64 = 0.1;
const GAP_MAX: f64 = 0.5;
const HOLD_MAX: f64 = 0.25;

/// The Film dialog's settings (in [`State::film`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FilmUi {
    /// 0: the timelapse; 1: drawn live
    pub kind: usize,
    /// 0 MP4, 1 WebM, 2 GIF
    pub format: usize,
    /// the timelapse: about how long (seconds)
    pub seconds: f32,
    /// drawn live: how many times faster than drawn; of the camera's size
    pub speed: f32,
    pub half: bool,
    /// how many pictures the timelapse has; the frame's strokes and how long they took
    pub pictures: usize,
    pub strokes: usize,
    pub drawn_seconds: f64,
    /// working: frames done of how many; what went wrong; where it went
    pub progress: Option<(u32, u32)>,
    pub note: String,
}

pub const FORMATS: [(&str, Format); 3] = [
    ("MP4", Format::Mp4),
    ("WebM", Format::Webm),
    ("GIF", Format::Gif),
];

/// When each point of the strokes is drawn in a drawn-live film (`(stroke, points drawn,
/// t)`), and how long the drawing takes (the current app's `liveSchedule`).
pub fn live_schedule(strokes: &[Logged], speed: f64) -> (Vec<(usize, usize, f64)>, f64) {
    let k = 1.0 / speed.max(0.1);
    let mut events = Vec::new();
    let mut clock = 0.0;
    let mut prev_end: Option<f64> = None;
    for (i, s) in strokes.iter().enumerate() {
        let pts = &s.points;
        let Some(first) = pts.first() else { continue };
        let gap = match prev_end {
            None => GAP_MIN,
            Some(e) if first.3 >= e => ((first.3 - e) / 1000.0).clamp(GAP_MIN, GAP_MAX),
            // (an earlier session: times started again)
            Some(_) => GAP_MAX / 2.0,
        };
        clock += gap * k;
        for j in 0..pts.len() {
            if j > 0 {
                clock += ((pts[j].3 - pts[j - 1].3) / 1000.0).clamp(0.0, HOLD_MAX) * k;
            }
            events.push((i, j + 1, clock));
        }
        // (finished: one past the last point)
        events.push((i, pts.len() + 1, clock));
        prev_end = pts.last().map(|p| p.3);
    }
    (events, clock)
}

/// The drawing part as pictures: each shows the first `upTo` events and is held `repeat`
/// frames; a new picture only when a stroke moved (the current app's `liveSteps`).
pub fn live_steps(times: &[f64], frames: u32, fps: u32) -> Vec<(usize, u32)> {
    let mut out: Vec<(usize, u32)> = Vec::new();
    let mut e = 0;
    for i in 0..frames {
        let t = (i + 1) as f64 / fps as f64;
        let from = e;
        while e < times.len() && times[e] <= t {
            e += 1;
        }
        match out.last_mut() {
            Some(last) if e == from => last.1 += 1,
            _ => out.push((e, 1)),
        }
    }
    out
}

/// Smooth in and out (0 → 1), for the dissolve.
pub fn ease(x: f64) -> f64 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The film's frames at `fps` for about `seconds` (each picture held a whole number of
/// frames, or skipped when there are too many), then the finished picture held: which
/// picture each frame shows (the current app's `filmPlan`).
pub fn film_plan(pictures: usize, fps: u32, seconds: f32, hold: f32) -> Vec<usize> {
    if pictures == 0 {
        return Vec::new();
    }
    let n = ((seconds * fps as f32).round() as usize).max(1);
    let mut out: Vec<usize> = (0..n)
        .map(|i| (pictures - 1).min(i * pictures / n))
        .collect();
    out.extend(std::iter::repeat_n(
        pictures - 1,
        (hold * fps as f32).round() as usize,
    ));
    out
}

/// Runs of equal neighbours: (value, repeat).
pub fn runs(items: &[usize]) -> Vec<(usize, u32)> {
    let mut out: Vec<(usize, u32)> = Vec::new();
    for &x in items {
        match out.last_mut() {
            Some(l) if l.0 == x => l.1 += 1,
            _ => out.push((x, 1)),
        }
    }
    out
}

/// The strokes that made the frame showing: on these layers, drawn on the drawing each
/// shows (one before strokes noted their drawing counts when its layer has one drawing).
pub fn strokes_of_frame(
    strokes: &[Logged],
    pairs: &[(u32, u32)],
    drawings_on_layer: &dyn Fn(u32) -> usize,
) -> Vec<Logged> {
    strokes
        .iter()
        .filter(|s| {
            let Some(&(_, d)) = pairs.iter().find(|p| p.0 == s.layer) else {
                return false;
            };
            if s.points.is_empty() || d == 0 {
                return false;
            }
            // (as the current app's: a stroke noted on a drawing is that drawing's, one
            // noted on none is the layer's when it has one drawing)
            match s.drawing {
                Some(n) => n == d,
                None => drawings_on_layer(s.layer) <= 1,
            }
        })
        .cloned()
        .collect()
}

/// A film being made.
#[derive(Default)]
pub struct FilmJob {
    rx: Option<mpsc::Receiver<Msg>>,
    stop: Arc<AtomicBool>,
}

enum Msg {
    Progress(u32, u32),
    Done(Result<String, String>),
}

/// The pairs (layer, drawing) showing on the frame shown, for visible plain layers.
fn frame_pairs(e: &Engine, s: &State) -> Vec<(u32, u32)> {
    s.sheet
        .tracks
        .iter()
        .zip(&s.layers)
        .filter(|(_, l)| l.visible && !l.adjust)
        .map(|(t, _)| (t.layer, t.drawing_at(s.frame)))
        .filter(|(l, d)| *d != 0 && e.painter.layers().iter().any(|p| p.id == *l))
        .collect()
}

/// The Film dialog: what there is to make a film of.
pub fn open(e: &mut Engine, s: &mut State) {
    s.playing = false;
    let strokes = frame_strokes(e, s);
    let (_, secs) = live_schedule(&strokes, 1.0);
    // (from the timelapse player: as long as it played at its speed)
    let seconds = s.film_seconds.take().unwrap_or(15.0);
    s.film = Some(FilmUi {
        kind: 0,
        format: 0,
        seconds,
        speed: 2.0,
        half: false,
        pictures: e.timelapse.len(),
        strokes: strokes.len(),
        drawn_seconds: secs,
        progress: None,
        note: String::new(),
    });
}

/// The strokes of the frame showing: the file's log (by its ids, made the painter's) and
/// those painted here.
pub(crate) fn frame_strokes(e: &mut Engine, s: &State) -> Vec<Logged> {
    let painter_of: std::collections::HashMap<u32, u32> = e
        .files
        .doc
        .layer_ids
        .iter()
        .map(|(p, f)| (*f, *p))
        .collect();
    let mut all: Vec<Logged> = Vec::new();
    if let Some(o) = e.files.doc.source.as_mut()
        && o.has("strokes.json")
        && let Ok(b) = o.entry("strokes.json", 512 << 20)
        && let Ok(serde_json::Value::Array(v)) = serde_json::from_slice::<serde_json::Value>(&b)
    {
        for x in &v {
            if let Some(mut st) = super::strokelog::from_json(x) {
                // (the file's drawing as the painter has it; one it never opened: none
                // shown, as drawing 0)
                st.drawing = st.drawing.map(|d| {
                    let key = (st.layer, format!("D{d}"));
                    e.files.doc.drawing_ids.get(&key).copied().unwrap_or(0)
                });
                match painter_of.get(&st.layer) {
                    Some(p) => st.layer = *p,
                    None => continue,
                }
                all.push(st);
            }
        }
    }
    all.extend(e.strokelog.strokes().cloned());
    let pairs = frame_pairs(e, s);
    let count = |layer: u32| {
        s.sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .map_or(0, |t| t.drawings().len())
    };
    strokes_of_frame(&all, &pairs, &count)
}

/// Make the film into `path`.
pub fn start(e: &mut Engine, s: &mut State, path: PathBuf) {
    // (the pictures are in the project's colour space)
    let space = e.space();
    let Some(ui) = s.film.clone() else { return };
    let format = FORMATS[ui.format.min(2)].1;
    let video = format != Format::Gif;
    let even = move |v: u32| if video { (v & !1).max(2) } else { v.max(1) };
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let st = stop.clone();
    // (Settings' video quality and credits, as the current app's film)
    let quality = super::export::quality(s);
    let meta = super::export::credits(s);
    if ui.kind == 0 {
        // the timelapse: the file's pictures (read on the thread) and those taken here
        let file = s.project.path.clone();
        let in_file = e.timelapse.in_file.len();
        let taken: Vec<Vec<u8>> = e.timelapse.taken.iter().map(|p| p.jpeg.clone()).collect();
        let total_pics = in_file + taken.len();
        if total_pics == 0 {
            if let Some(f) = &mut s.film {
                f.note = "No timelapse yet: it records as you draw.".into();
            }
            return;
        }
        let (lw, lh) = e.timelapse.taken.last().map_or((0, 0), |p| (p.w, p.h));
        let seconds = ui.seconds;
        std::thread::Builder::new()
            .name("film".into())
            .spawn(move || {
                let r = (|| -> Result<String, String> {
                    let mut opened = file.as_ref().and_then(|p| {
                        let f = std::fs::File::open(p).ok()?;
                        ppstudio::Opened::read(std::io::BufReader::new(f)).ok()
                    });
                    let mut get = |i: usize| -> Result<image::RgbaImage, String> {
                        let jpeg = if i < in_file {
                            opened
                                .as_mut()
                                .ok_or("the project's file")?
                                .timelapse_picture(i)
                                .map_err(|e| e.to_string())?
                        } else {
                            taken[i - in_file].clone()
                        };
                        Ok(image::load_from_memory(&jpeg)
                            .map_err(|e| e.to_string())?
                            .to_rgba8())
                    };
                    // the film's size: the last picture's
                    let last = get(total_pics - 1)?;
                    let (w, h) = if lw > 0 {
                        (lw, lh)
                    } else {
                        (last.width(), last.height())
                    };
                    let (ow, oh) = (even(w), even(h));
                    let plan = runs(&film_plan(total_pics, FILM_FPS, seconds, 1.5));
                    let total: u32 = plan.iter().map(|x| x.1).sum();
                    let mut job = krayumi_export::Job::begin(Spec {
                        format,
                        path: path.to_string_lossy().into_owned(),
                        width: ow,
                        height: oh,
                        input: None,
                        fps: FILM_FPS,
                        transparent: false,
                        frames: plan.len() as u32,
                        total,
                        once: false,
                        audio: None,
                        quality,
                        meta: meta.clone(),
                        dpi: None,
                        lean: false,
                        yuv: false,
                        background: true,
                        space,
                        print: None,
                        one_bit: None,
                    })?;
                    let mut sent = 0;
                    for (i, repeat) in plan {
                        if st.load(Ordering::Relaxed) {
                            job.cancel();
                            return Err("cancelled".into());
                        }
                        let pic = if i + 1 == total_pics {
                            last.clone()
                        } else {
                            get(i)?
                        };
                        let (pw, ph) = (pic.width(), pic.height());
                        let px = super::export::worker::framed_frame(
                            pic.as_raw(),
                            (pw, ph),
                            1,
                            [0.0, 0.0, pw as f64, ph as f64],
                            (ow, oh),
                            false,
                        );
                        job.frame(&px, repeat)?;
                        sent += repeat;
                        let _ = tx.send(Msg::Progress(sent, total));
                    }
                    job.end()
                })();
                let _ = tx.send(Msg::Done(r));
            })
            .ok();
    } else {
        // drawn live: the frame's strokes drawn again on a painter of its own
        let strokes = frame_strokes(e, s);
        if strokes.is_empty() {
            if let Some(f) = &mut s.film {
                f.note = "No strokes on this frame to draw again.".into();
            }
            return;
        }
        let pairs = frame_pairs(e, s);
        let (w, h) = (e.painter.width(), e.painter.height());
        // the finished frame, as the document shows it
        e.painter.flush();
        let finished = e.painter.rgba().to_vec();
        let cam = super::frames::cuts::camera_of(s, s.cuts.scene, s.cuts.cut);
        let cam = [cam.x, cam.y, cam.w, cam.h];
        let k = if ui.half { 0.5 } else { 1.0 };
        let (ow, oh) = (
            even((cam[2] * k).round() as u32),
            even((cam[3] * k).round() as u32),
        );
        // (bottom first, as the painter stacks them: each layer added goes on top)
        let names: Vec<(u32, String)> = e
            .painter
            .layers()
            .iter()
            .filter(|p| pairs.iter().any(|(l, _)| *l == p.id))
            .map(|p| (p.id, p.props.name.clone()))
            .collect();
        let speed = ui.speed as f64;
        std::thread::Builder::new()
            .name("film".into())
            .spawn(move || {
                let r = (|| -> Result<String, String> {
                    let (events, duration) = live_schedule(&strokes, speed);
                    let draw_frames = ((duration * FILM_FPS as f64).ceil() as u32).max(1);
                    let (pause, fade, hold) = (12, 14, 36);
                    let times: Vec<f64> = events.iter().map(|v| v.2).collect();
                    let steps = live_steps(&times, draw_frames, FILM_FPS);
                    let total = draw_frames + pause + fade + hold;
                    let mut job = krayumi_export::Job::begin(Spec {
                        format,
                        path: path.to_string_lossy().into_owned(),
                        width: ow,
                        height: oh,
                        input: None,
                        fps: FILM_FPS,
                        transparent: false,
                        frames: steps.len() as u32 + 1 + fade + 1,
                        total,
                        once: false,
                        audio: None,
                        quality,
                        meta: meta.clone(),
                        dpi: None,
                        lean: false,
                        yuv: false,
                        background: true,
                        space,
                        print: None,
                        one_bit: None,
                    })?;
                    // a painter of the frame's layers, the strokes drawn on it again
                    let mut p = brush::Painter::new(w, h);
                    let first = p.layers()[0].id;
                    let mut ids = std::collections::HashMap::new();
                    for (i, (l, name)) in names.iter().enumerate() {
                        let id = if i == 0 {
                            first
                        } else {
                            p.add_layer_silent(name)
                        };
                        ids.insert(*l, id);
                    }
                    let brushes: Vec<Option<hokusai::Brush>> = strokes
                        .iter()
                        .map(|st| {
                            if st.clone.is_some() {
                                return None;
                            }
                            let src = super::brush_by_id(&st.brush)?;
                            let n =
                                u32::from_str_radix(st.color.trim_start_matches('#'), 16).ok()?;
                            let mut b = super::lines::replay_brush(
                                &src,
                                st.size,
                                st.opacity,
                                [(n >> 16) as u8, (n >> 8) as u8, n as u8],
                            );
                            if st.eraser {
                                b.get_mut(hokusai::BrushSetting::Eraser).base_value = 1.0;
                            }
                            Some(b)
                        })
                        .collect();
                    let mut done = vec![0usize; strokes.len()];
                    let mut open: Option<usize> = None;
                    let mut draw_to = |p: &mut brush::Painter, i: usize, n: usize| {
                        let Some(b) = &brushes[i] else { return };
                        let st = &strokes[i];
                        if done[i] == usize::MAX {
                            return;
                        }
                        if open != Some(i) {
                            if let Some(o) = open.take()
                                && let Some(ob) = &brushes[o]
                            {
                                p.end_stroke(ob);
                            }
                            p.set_active_layer(*ids.get(&st.layer).unwrap_or(&first));
                            p.begin_stroke();
                            open = Some(i);
                        }
                        let to = n.min(st.points.len());
                        let mut last_t = if done[i] > 0 {
                            st.points[done[i] - 1].3
                        } else {
                            st.points[0].3
                        };
                        for &(x, y, pr, t) in &st.points[done[i]..to] {
                            p.stroke_to(b, x, y, pr, 0.0, 0.0, ((t - last_t) / 1000.0).max(0.0));
                            last_t = t;
                        }
                        done[i] = to;
                        if n > st.points.len() {
                            p.end_stroke(b);
                            open = None;
                            done[i] = usize::MAX;
                        }
                    };
                    let frame = |p: &mut brush::Painter| -> Vec<u8> {
                        p.flush();
                        super::export::worker::framed_frame(
                            p.rgba(),
                            (w, h),
                            1,
                            cam,
                            (ow, oh),
                            false,
                        )
                    };
                    let mut sent = 0;
                    let mut send = |job: &mut krayumi_export::Job,
                                    px: &[u8],
                                    repeat: u32|
                     -> Result<(), String> {
                        if st.load(Ordering::Relaxed) {
                            return Err("cancelled".into());
                        }
                        job.frame(px, repeat)?;
                        sent += repeat;
                        let _ = tx.send(Msg::Progress(sent, total));
                        Ok(())
                    };
                    let mut e_at = 0;
                    let r = (|| -> Result<(), String> {
                        for (up_to, repeat) in &steps {
                            while e_at < *up_to {
                                let (i, n, _) = events[e_at];
                                draw_to(&mut p, i, n);
                                e_at += 1;
                            }
                            let px = frame(&mut p);
                            send(&mut job, &px, *repeat)?;
                        }
                        while e_at < events.len() {
                            let (i, n, _) = events[e_at];
                            draw_to(&mut p, i, n);
                            e_at += 1;
                        }
                        let lines = frame(&mut p);
                        send(&mut job, &lines, pause)?;
                        let done_px = super::export::worker::framed_frame(
                            &finished,
                            (w, h),
                            1,
                            cam,
                            (ow, oh),
                            false,
                        );
                        for i in 1..=fade {
                            let mut px = lines.clone();
                            super::export::worker::blend(
                                &mut px,
                                &done_px,
                                ease(i as f64 / fade as f64) as f32,
                            );
                            send(&mut job, &px, 1)?;
                        }
                        send(&mut job, &done_px, hold)?;
                        Ok(())
                    })();
                    match r {
                        Ok(()) => job.end(),
                        Err(m) => {
                            job.cancel();
                            Err(m)
                        }
                    }
                })();
                let _ = tx.send(Msg::Done(r));
            })
            .ok();
    }
    e.film = FilmJob { rx: Some(rx), stop };
    if let Some(f) = &mut s.film {
        f.progress = Some((0, 1));
        f.note.clear();
    }
}

/// Cancel the film being made.
pub fn cancel(e: &mut Engine) {
    e.film.stop.store(true, Ordering::Relaxed);
}

/// Each frame: the film's progress; once made, where it went.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(rx) = &e.film.rx else { return false };
    let mut changed = false;
    let mut done = None;
    while let Ok(m) = rx.try_recv() {
        match m {
            Msg::Progress(a, b) => {
                if let Some(f) = &mut s.film {
                    f.progress = Some((a, b));
                }
                changed = true;
            }
            Msg::Done(r) => done = Some(r),
        }
    }
    if let Some(r) = done {
        e.film.rx = None;
        match r {
            Ok(where_) => {
                s.film = None;
                s.project.note = format!("Exported to {where_}");
            }
            Err(m) => {
                if let Some(f) = &mut s.film {
                    f.progress = None;
                    f.note = if m.contains("cancelled") {
                        "Cancelled.".into()
                    } else {
                        format!("Couldn’t make the film: {m}")
                    };
                }
            }
        }
        changed = true;
    }
    changed
}

pub fn next_tick_at(e: &Engine) -> Option<std::time::Instant> {
    e.film
        .rx
        .is_some()
        .then(|| std::time::Instant::now() + std::time::Duration::from_millis(50))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(t: &[f64]) -> Logged {
        Logged {
            brush: "b".into(),
            eraser: false,
            layer: 1,
            drawing: Some(1),
            color: "#000000".into(),
            size: 1.0,
            opacity: 1.0,
            clone: None,
            points: t.iter().map(|&t| (0.0, 0.0, 0.5, t)).collect(),
        }
    }

    #[test]
    fn as_the_current_app() {
        // (film.test.ts) the first stroke after a short gap, points at their pace, pauses kept short
        let (ev, d) = live_schedule(
            &[stroke(&[0.0, 100.0, 200.0]), stroke(&[5000.0, 5100.0])],
            1.0,
        );
        assert!((ev[0].2 - 0.1).abs() < 1e-9);
        assert_eq!(ev.len(), 3 + 1 + 2 + 1);
        assert!((ev[2].2 - 0.3).abs() < 1e-9);
        assert!((d - (0.3 + 0.5 + 0.1)).abs() < 1e-9, "{d}");
        // twice as fast: half as long
        let (_, d2) = live_schedule(
            &[stroke(&[0.0, 100.0, 200.0]), stroke(&[5000.0, 5100.0])],
            2.0,
        );
        assert!((d2 - d / 2.0).abs() < 1e-9);
        // a picture only when something new is drawn
        assert_eq!(live_steps(&[0.01, 0.02, 0.2], 6, 24), [(2, 4), (3, 2)]);
        assert_eq!(ease(0.5), 0.5);
        assert_eq!(film_plan(3, 4, 1.0, 0.5), [0, 0, 1, 2, 2, 2]);
        assert_eq!(runs(&[0, 0, 1, 2, 2]), [(0, 2), (1, 1), (2, 2)]);
        let s = [
            stroke(&[0.0]),
            Logged {
                drawing: Some(2),
                ..stroke(&[0.0])
            },
            Logged {
                drawing: None,
                layer: 3,
                ..stroke(&[0.0])
            },
        ];
        assert_eq!(strokes_of_frame(&s, &[(1, 1), (3, 9)], &|_| 1).len(), 2);
        assert_eq!(strokes_of_frame(&s, &[(1, 1), (3, 9)], &|_| 2).len(), 1);
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_timelapse_and_a_drawn_live_film_are_made() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        (s.view.doc_w, s.view.doc_h) = (320, 240);
        let mut e = Engine::new(320, 240);
        e.tick(&mut s, Instant::now());
        s.tool = crate::state::Tool::Brush;
        s.brush_id = "deevad-liner".into();
        for (k, y) in [60.0, 120.0, 180.0].into_iter().enumerate() {
            e.down(&s, 30.0, y, 0.8, (0.0, 0.0), 0);
            for i in 1..30 {
                e.moved(
                    30.0 + i as f32 * 8.0,
                    y + (i as f32 * 0.3).sin() * 10.0,
                    0.8,
                    (0.0, 0.0),
                    k as u32 * 1000 + i * 16,
                );
            }
            e.up();
            // (until its picture is taken after the rest: waited for, not timed, as a busy
            // machine's ticks come late; #1000)
            let t = Instant::now();
            while e.timelapse.len() < k + 1 && t.elapsed() < Duration::from_secs(20) {
                e.tick(&mut s, Instant::now());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                t.elapsed() >= super::super::timelapse::REST,
                "taken only after the rest"
            );
        }
        assert_eq!(e.timelapse.len(), 3);
        let d = std::env::temp_dir().join(format!("krayumi-film-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for kind in [0, 1] {
            open(&mut e, &mut s);
            let ui = s.film.as_mut().unwrap();
            assert_eq!((ui.pictures, ui.strokes), (3, 3));
            ui.kind = kind;
            ui.format = 2; // GIF
            ui.seconds = 2.0;
            ui.speed = 8.0;
            let out = d.join(format!("film{kind}.gif"));
            start(&mut e, &mut s, out.clone());
            let t = Instant::now();
            while s.film.is_some() && t.elapsed() < Duration::from_secs(60) {
                e.tick(&mut s, Instant::now());
                assert!(
                    s.film.as_ref().is_none_or(|f| f.note.is_empty()),
                    "{:?}",
                    s.film
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(s.film.is_none(), "made");
            assert!(
                s.project.note.starts_with("Exported to"),
                "{}",
                s.project.note
            );
            // a GIF: its pictures (each a graphic control block), a few at least
            let b = std::fs::read(&out).unwrap();
            assert_eq!(&b[..6], b"GIF89a");
            let pictures = b.windows(3).filter(|w| *w == [0x21, 0xF9, 0x04]).count();
            assert!(pictures >= 3, "{pictures} pictures");
            // 320×240
            assert_eq!(u16::from_le_bytes([b[6], b[7]]), 320);
            assert_eq!(u16::from_le_bytes([b[8], b[9]]), 240);
        }
    }
}
