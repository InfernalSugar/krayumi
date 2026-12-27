//! Spot healing, the patch tool and content-aware fill (S19-T04): the Clone tool's other
//! two modes and the selection's "Content-aware fill", all filling from the picture around
//! them with [`brush::inpaint`] (texture synthesis, not generated art).
//!
//! - **Spot heal:** brush over a speck of dust or a stray line; when the stroke ends, what
//!   it covered is filled from the texture around it. No source to set.
//! - **Patch:** with an area selected (Lasso), drag it onto a clean area; the selected area
//!   takes what's there, blended so its edges match where it is.
//! - **Content-aware fill:** the selection filled from around it.
//!
//! Each works on the active layer, keeps to the selection (spot heal) and to alpha lock,
//! runs on a thread of its own (the window carries on; a note says it's working), and
//! lands as one undo step. If the layer was painted on meanwhile, the fill goes only where
//! it was asked for, over the paint as it is now.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use super::{Engine, Phase, Sample};
use crate::state::{State, Tool};

/// The Clone tool's modes (`Tooling::clone_mode`): copy from a source (with or without
/// Heal), spot heal, patch.
pub const MODES: [&str; 3] = ["Clone", "Spot heal", "Patch"];
pub const SPOT: usize = 1;
pub const PATCH: usize = 2;

/// The actions: the selection filled; the Clone tool's mode picked.
pub const CONTENT_FILL: &str = "Content-aware fill";
pub const MODE_CLONE: &str = "Clone: copy from a source";
pub const MODE_SPOT: &str = "Clone: spot heal";
pub const MODE_PATCH: &str = "Clone: patch";

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Fill,
    Patch(i64, i64),
}

/// A fill or patch under way on its own thread.
pub struct Job {
    layer: u32,
    /// where it changes the layer (canvas-sized; 0–255)
    mask: Vec<u8>,
    alpha_lock: bool,
    rx: Receiver<Option<Vec<u8>>>,
    started: Instant,
    what: &'static str,
}

/// The spot-heal stroke being brushed, or the patch being dragged (`Engine::heal_drag`).
#[derive(Debug, Clone, PartialEq)]
pub enum Drag {
    /// the stroke's points and the brush's diameter (canvas px)
    Spot(Vec<[f32; 2]>, f32),
    /// where the drag began and where it is now
    Patch([f32; 2], [f32; 2]),
}

/// Whether the pointer is the healing modes' (the Clone tool in Spot heal or Patch).
pub fn takes(s: &State) -> bool {
    s.tool == Tool::Clone && s.tooling.clone_mode != 0
}

/// The pointer, in Spot heal or Patch.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, p: Sample) {
    let at = [p.x, p.y];
    match (phase, s.tooling.clone_mode) {
        (Phase::Down, SPOT) => {
            s.tooling.heal_drag = Some(Drag::Spot(vec![at], s.brush_px().max(2.0)));
        }
        (Phase::Down, PATCH) => {
            if !e.painter.has_selection() {
                s.project.note =
                    "Patch: select the area to mend first (Lasso), then drag it onto a clean area."
                        .into();
                return;
            }
            s.tooling.heal_drag = Some(Drag::Patch(at, at));
        }
        (Phase::Move, _) => match s.tooling.heal_drag.as_mut() {
            Some(Drag::Spot(pts, _)) => {
                if pts.last() != Some(&at) {
                    pts.push(at);
                }
            }
            Some(Drag::Patch(_, now)) => *now = at,
            None => {}
        },
        (Phase::Up, _) => match s.tooling.heal_drag.take() {
            Some(Drag::Spot(mut pts, size)) => {
                if pts.last() != Some(&at) {
                    pts.push(at);
                }
                let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
                let mut mask = stroke_mask(&pts, size, w, h);
                if e.painter.has_selection() {
                    let sel = e.painter.selection_mask();
                    for (m, s) in mask.iter_mut().zip(&sel) {
                        *m = ((*m as u32 * *s as u32 + 127) / 255) as u8;
                    }
                }
                start(e, s, mask, Kind::Fill, "Healing");
            }
            Some(Drag::Patch(from, to)) => {
                let (dx, dy) = ((to[0] - from[0]).round(), (to[1] - from[1]).round());
                if dx.abs() + dy.abs() < 1.0 {
                    return;
                }
                let sel = e.painter.selection_mask();
                start(e, s, sel, Kind::Patch(dx as i64, dy as i64), "Patching");
            }
            None => {}
        },
        _ => {}
    }
}

/// The canvas pixels a stroke of `size` (diameter) along `pts` covers: 255 inside, a pixel
/// of soft edge.
pub fn stroke_mask(pts: &[[f32; 2]], size: f32, w: usize, h: usize) -> Vec<u8> {
    let mut mask = vec![0u8; w * h];
    let r = size / 2.0;
    let mut stamp = |cx: f32, cy: f32| {
        let (x0, x1) = (
            ((cx - r - 1.0).floor().max(0.0)) as usize,
            ((cx + r + 1.0).ceil() as usize).min(w),
        );
        let (y0, y1) = (
            ((cy - r - 1.0).floor().max(0.0)) as usize,
            ((cy + r + 1.0).ceil() as usize).min(h),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                let v = ((r + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
                let m = &mut mask[y * w + x];
                *m = (*m).max(v);
            }
        }
    };
    let step = (r / 3.0).max(0.5);
    for (i, p) in pts.iter().enumerate() {
        let prev = if i == 0 { *p } else { pts[i - 1] };
        let len = (p[0] - prev[0]).hypot(p[1] - prev[1]);
        let n = (len / step).ceil().max(1.0) as usize;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            stamp(
                prev[0] + (p[0] - prev[0]) * t,
                prev[1] + (p[1] - prev[1]) * t,
            );
        }
    }
    mask
}

/// Starts a job on the active layer (refusing, with a note, where it can't go).
fn start(e: &mut Engine, s: &mut State, mask: Vec<u8>, kind: Kind, what: &'static str) {
    if e.heal.is_some() {
        s.project.note = "Still working on the last one…".into();
        return;
    }
    if mask.iter().all(|&m| m == 0) {
        return;
    }
    let layer = e.painter.active_layer();
    let Some(props) = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == layer)
        .map(|l| l.props.clone())
    else {
        return;
    };
    if props.locked {
        s.project.note = "This layer is locked.".into();
        return;
    }
    if props.lines || !props.text.is_empty() || !props.fill.is_empty() || props.adjust.is_some() {
        s.project.note = format!(
            "{what} works on a paint layer: this one is {}.",
            if props.lines {
                "a vector layer"
            } else if !props.text.is_empty() {
                "a text layer"
            } else if !props.fill.is_empty() {
                "a fill layer"
            } else {
                "an adjustment layer"
            }
        );
        return;
    }
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let rgba = e.painter.layer_rgba(layer);
    let hard: Vec<u8> = mask.iter().map(|&m| if m > 0 { 255 } else { 0 }).collect();
    let (tx, rx) = channel();
    let work = move || {
        let out = match kind {
            Kind::Fill => brush::inpaint::fill(&rgba, w, h, &hard),
            Kind::Patch(dx, dy) => brush::inpaint::patch(&rgba, w, h, &hard, dx, dy),
        };
        let _ = tx.send(out);
    };
    // (Help's live previews play on a clock of their own, on a small canvas: there it's
    // done at once, so the preview shows it)
    let inline = e.heal_inline;
    if inline {
        work();
    } else {
        std::thread::Builder::new()
            .name("krayumi-heal".into())
            .spawn(work)
            .ok();
    }
    s.project.note = format!("{what}…");
    e.heal = Some(Box::new(Job {
        layer,
        mask,
        alpha_lock: props.alpha_lock,
        rx,
        started: Instant::now(),
        what,
    }));
    if inline {
        tick(e, s);
    }
}

/// The job's result, when it's come: put into the layer (one undo step). Whether anything
/// changed for the window.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(job) = e.heal.as_ref() else {
        return false;
    };
    let got = match job.rx.try_recv() {
        Ok(got) => got,
        Err(TryRecvError::Empty) => return false,
        Err(TryRecvError::Disconnected) => None,
    };
    let Some(job) = e.heal.take() else {
        return false;
    };
    let Some(done) = got else {
        s.project.note = match job.what {
            "Patching" => "Patch: the area dragged to runs off the picture.".into(),
            _ => "Nothing around it to fill from.".into(),
        };
        return true;
    };
    // (over the layer as it is now, only where it was asked for)
    let now = e.painter.layer_rgba(job.layer);
    if now.len() != done.len() {
        return true;
    }
    let mut out = now.clone();
    for (i, &m) in job.mask.iter().enumerate() {
        if m == 0 {
            continue;
        }
        let a = m as f32 / 255.0;
        let o = i * 4;
        let keep_alpha = now[o + 3];
        for k in 0..4 {
            out[o + k] = (now[o + k] as f32 * (1.0 - a) + done[o + k] as f32 * a).round() as u8;
        }
        if job.alpha_lock {
            out[o + 3] = keep_alpha;
        }
    }
    if e.painter.replace_layer_rgba(job.layer, &out, true) {
        s.tooling.history_done += 1;
        s.heals[match job.what {
            "Healing" => 0,
            "Patching" => 1,
            _ => 2,
        }] += 1;
        s.project.unsaved = true;
        s.project.note = format!(
            "{} in {:.1} s (one undo step).",
            match job.what {
                "Patching" => "Patched",
                "Filling" => "Filled",
                _ => "Healed",
            },
            job.started.elapsed().as_secs_f32()
        );
    } else {
        s.project.note.clear();
    }
    true
}

/// When to look for the result next (while one is coming).
pub fn next_tick_at(e: &Engine) -> Option<Instant> {
    e.heal
        .as_ref()
        .map(|_| Instant::now() + Duration::from_millis(30))
}

/// What the interface asked for. Whether it was this part's.
pub fn apply(e: &mut Engine, s: &mut State, a: &str) -> bool {
    match a {
        CONTENT_FILL => {
            if !e.painter.has_selection() {
                s.project.note = "Content-aware fill: select the area to fill first.".into();
                return true;
            }
            let sel = e.painter.selection_mask();
            start(e, s, sel, Kind::Fill, "Filling");
        }
        MODE_CLONE | MODE_SPOT | MODE_PATCH => {
            s.tool = Tool::Clone;
            s.tooling.clone_mode = match a {
                MODE_SPOT => SPOT,
                MODE_PATCH => PATCH,
                _ => 0,
            };
            s.tooling.heal_drag = None;
        }
        _ => return false,
    }
    true
}

/// Waits for a job to land (tests and demos).
#[cfg(test)]
pub fn finish(e: &mut Engine, s: &mut State) {
    for _ in 0..2000 {
        if e.heal.is_none() {
            return;
        }
        tick(e, s);
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the heal never finished");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_with_size(w: u32, h: u32) -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    fn select_rect(e: &mut Engine, x0: usize, y0: usize, x1: usize, y1: usize) {
        let w = e.painter.width() as usize;
        let h = e.painter.height() as usize;
        let m: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                    255
                } else {
                    0
                }
            })
            .collect();
        assert!(e.painter.set_selection(&m, 0));
    }

    fn speckled(e: &mut Engine) -> u32 {
        // cream paper with a dark speck at (40, 40)
        let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
        let mut px = Vec::with_capacity(w * h * 4);
        for i in 0..w * h {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let n = ((i * 7919) % 13) as u8;
            if (x - 40.0).hypot(y - 40.0) < 3.0 {
                px.extend([20, 20, 20, 255]);
            } else {
                px.extend([230 + n, 222 + n, 205 + n, 255]);
            }
        }
        let id = e.painter.active_layer();
        assert!(e.painter.replace_layer_rgba(id, &px, false));
        id
    }

    fn at(x: f32, y: f32) -> Sample {
        Sample {
            x,
            y,
            pressure: 0.5,
            tilt: (0.0, 0.0),
            ms: 0,
        }
    }

    #[test]
    fn a_spot_heal_stroke_removes_a_speck_in_one_undo_step() {
        let (mut e, mut s) = engine_with_size(96, 96);
        let id = speckled(&mut e);
        s.tool = Tool::Clone;
        s.tooling.clone_mode = SPOT;
        s.set_brush_px(10.0);
        let depth = e.painter.undo_depth();
        pointer(&mut e, &mut s, Phase::Down, at(38.0, 40.0));
        pointer(&mut e, &mut s, Phase::Move, at(42.0, 40.0));
        pointer(&mut e, &mut s, Phase::Up, at(42.0, 40.0));
        finish(&mut e, &mut s);
        let px = e.painter.layer_rgba(id);
        let c = (40 * 96 + 40) * 4;
        assert!(px[c] > 200, "the speck's still there: {:?}", &px[c..c + 4]);
        assert_eq!(e.painter.undo_depth(), depth + 1);
        assert!(s.project.note.starts_with("Healed"), "{}", s.project.note);
    }

    #[test]
    fn spot_heal_keeps_to_the_selection() {
        let (mut e, mut s) = engine_with_size(96, 96);
        let id = speckled(&mut e);
        // a selection that leaves the speck out
        select_rect(&mut e, 60, 60, 90, 90);
        s.tool = Tool::Clone;
        s.tooling.clone_mode = SPOT;
        s.set_brush_px(10.0);
        pointer(&mut e, &mut s, Phase::Down, at(40.0, 40.0));
        pointer(&mut e, &mut s, Phase::Up, at(40.0, 40.0));
        finish(&mut e, &mut s);
        let px = e.painter.layer_rgba(id);
        let c = (40 * 96 + 40) * 4;
        assert!(px[c] < 40);
    }

    #[test]
    fn a_patch_needs_a_selection_and_a_drag() {
        let (mut e, mut s) = engine_with_size(96, 96);
        let id = speckled(&mut e);
        s.tool = Tool::Clone;
        s.tooling.clone_mode = PATCH;
        pointer(&mut e, &mut s, Phase::Down, at(40.0, 40.0));
        assert!(s.project.note.starts_with("Patch: select"));
        select_rect(&mut e, 34, 34, 46, 46);
        pointer(&mut e, &mut s, Phase::Down, at(40.0, 40.0));
        pointer(&mut e, &mut s, Phase::Move, at(60.0, 70.0));
        pointer(&mut e, &mut s, Phase::Up, at(60.0, 70.0));
        finish(&mut e, &mut s);
        let px = e.painter.layer_rgba(id);
        let c = (40 * 96 + 40) * 4;
        assert!(px[c] > 200, "{:?}", &px[c..c + 4]);
        assert!(s.project.note.starts_with("Patched"), "{}", s.project.note);
    }

    #[test]
    fn content_aware_fill_fills_the_selection_and_undoes() {
        let (mut e, mut s) = engine_with_size(96, 96);
        let id = speckled(&mut e);
        let before = e.painter.layer_rgba(id);
        assert!(apply(&mut e, &mut s, CONTENT_FILL));
        assert!(s.project.note.contains("select the area"));
        select_rect(&mut e, 34, 34, 46, 46);
        assert!(apply(&mut e, &mut s, CONTENT_FILL));
        finish(&mut e, &mut s);
        let px = e.painter.layer_rgba(id);
        assert!(px[(40 * 96 + 40) * 4] > 200);
        assert!(e.painter.undo());
        assert_eq!(e.painter.layer_rgba(id), before);
    }

    #[test]
    fn alpha_lock_keeps_the_layers_see_through_parts() {
        let (mut e, mut s) = engine_with_size(64, 64);
        let id = e.painter.active_layer();
        // a see-through layer with an opaque blot: filled from clear surroundings, but
        // alpha locked, so the blot stays as opaque as it was
        let mut px = vec![0u8; 64 * 64 * 4];
        for y in 28..36 {
            for x in 28..36 {
                px[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4].copy_from_slice(&[200, 0, 0, 255]);
            }
        }
        assert!(e.painter.replace_layer_rgba(id, &px, false));
        let mut props = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .clone();
        props.alpha_lock = true;
        assert!(e.painter.set_layer_props(id, props, false));
        select_rect(&mut e, 26, 26, 38, 38);
        apply(&mut e, &mut s, CONTENT_FILL);
        finish(&mut e, &mut s);
        let out = e.painter.layer_rgba(id);
        assert_eq!(out[(32 * 64 + 32) * 4 + 3], 255);
    }
}
