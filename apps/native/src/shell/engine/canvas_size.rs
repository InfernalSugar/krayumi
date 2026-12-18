//! Canvas size for a whole animation (the current app's `canvas-resize.ts`, `resizeAll` and
//! `cropToSelection`): a new size, where the drawing sits on it (an anchor: a crop, or more
//! room) or the drawing resized with it, and what that does to everything kept in canvas
//! pixels besides the drawings: editable strokes, text layers' boxes, the cuts' cameras and
//! the guides. One undo step.

use serde_json::Value;

use super::Engine;
use super::frames::{self, cuts::Camera};
use super::tools::guides::Guides;
use crate::state::State;

/// Where the drawing goes on the new canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub from: (u32, u32),
    pub to: (u32, u32),
    /// resized with the canvas (else it keeps its size and moves by dx, dy)
    pub scale: bool,
    pub dx: i32,
    pub dy: i32,
    /// the whole canvas through this instead (Flip canvas, a turned crop): `scale`, `dx`
    /// and `dy` aren't used
    pub map: Option<brush::canvas_map::CanvasMap>,
}

/// The anchors of the 3×3 grid, row by row (0–1 across and down: which part stays put).
pub const ANCHORS: [(f32, f32); 9] = [
    (0.0, 0.0),
    (0.5, 0.0),
    (1.0, 0.0),
    (0.0, 0.5),
    (0.5, 0.5),
    (1.0, 0.5),
    (0.0, 1.0),
    (0.5, 1.0),
    (1.0, 1.0),
];

/// The largest side a canvas can ever have (16K), where the graphics card allows it.
pub const LIMIT: u32 = 16384;

/// The graphics card's widest picture side (until it's known: 8K, as every card takes).
static DEVICE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(8192);

/// The graphics card's widest picture side, once it's known (the window's start).
pub fn set_device_most(px: u32) {
    DEVICE.store(px.max(4096), std::sync::atomic::Ordering::Relaxed);
}

/// The largest side a canvas can have on this computer: 16K where the card takes it.
pub fn most() -> u32 {
    DEVICE.load(std::sync::atomic::Ordering::Relaxed).min(LIMIT)
}

/// The plan for going from one size to another.
pub fn plan_resize(from: (u32, u32), to: (u32, u32), scale: bool, anchor: (f32, f32)) -> Plan {
    if scale {
        return Plan {
            from,
            to,
            scale,
            dx: 0,
            dy: 0,
            map: None,
        };
    }
    Plan {
        from,
        to,
        scale,
        dx: ((to.0 as f32 - from.0 as f32) * anchor.0).round() as i32,
        dy: ((to.1 as f32 - from.1 as f32) * anchor.1).round() as i32,
        map: None,
    }
}

/// The plan that crops to a rectangle (canvas px: x, y, w, h), keeping the drawing's size.
pub fn plan_crop(from: (u32, u32), r: (i32, i32, u32, u32)) -> Plan {
    Plan {
        from,
        to: (r.2.max(1), r.3.max(1)),
        scale: false,
        dx: -r.0,
        dy: -r.1,
        map: None,
    }
}

impl Plan {
    /// How much it stretches across and down (1, 1 when not scaling).
    pub fn stretch(&self) -> (f64, f64) {
        if let Some(m) = &self.map {
            let k = m.stretch();
            return (k, k);
        }
        if self.scale {
            (
                self.to.0 as f64 / self.from.0.max(1) as f64,
                self.to.1 as f64 / self.from.1.max(1) as f64,
            )
        } else {
            (1.0, 1.0)
        }
    }

    /// A point on the old canvas, on the new one.
    pub fn point(&self, x: f64, y: f64) -> (f64, f64) {
        if let Some(m) = &self.map {
            return m.point(x, y);
        }
        let (kx, ky) = self.stretch();
        (x * kx + self.dx as f64, y * ky + self.dy as f64)
    }

    /// Whether it changes anything.
    pub fn changes(&self) -> bool {
        self.map.is_some()
            || self.from != self.to
            || (!self.scale && (self.dx != 0 || self.dy != 0))
    }

    /// Why it can't be done, if it can't.
    pub fn check(&self) -> Result<(), String> {
        let (w, h) = self.to;
        if w == 0 || h == 0 {
            return Err("A canvas needs some width and height.".into());
        }
        if w > most() || h > most() {
            return Err(format!("A canvas is {} px across or down at most.", most()));
        }
        if !self.changes() {
            return Err("That's the size it is.".into());
        }
        Ok(())
    }
}

/// A camera framing the same part of the drawing on the new canvas (pulled back on, and
/// shrunk, if it ends up partly off it).
pub fn move_camera(p: &Plan, c: Camera) -> Camera {
    let (kx, ky) = p.stretch();
    let (x, y) = p.point(c.x, c.y);
    let (cw, ch) = (p.to.0 as f64, p.to.1 as f64);
    let w = (c.w * kx).round().clamp(1.0, cw);
    let h = (c.h * ky).round().clamp(1.0, ch);
    Camera {
        x: x.round().clamp(0.0, cw - w),
        y: y.round().clamp(0.0, ch - h),
        w,
        h,
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A text layer's description with its box moved (scaling: its size, wrap width and spacing
/// too). None: not a text.
pub fn move_text(json: &str, p: &Plan) -> Option<String> {
    let mut v: serde_json::Map<String, Value> = serde_json::from_str(json).ok()?;
    let (kx, ky) = p.stretch();
    let num = |v: &serde_json::Map<String, Value>, k: &str| v.get(k).and_then(Value::as_f64);
    let (x, y) = p.point(num(&v, "x").unwrap_or(0.0), num(&v, "y").unwrap_or(0.0));
    v.insert("x".into(), round2(x).into());
    v.insert("y".into(), round2(y).into());
    if p.scale {
        // (text can't stretch: its size follows the height, its wrap width the width)
        for (k, by) in [("size", ky), ("width", kx), ("letterSpacing", kx)] {
            if let Some(n) = num(&v, k) {
                v.insert(k.into(), round2(n * by).into());
            }
        }
    }
    serde_json::to_string(&v).ok()
}

/// The guides on the new canvas: they stay where they were on the drawing.
pub fn move_guides(g: &Guides, p: &Plan) -> Guides {
    let (kx, ky) = p.stretch();
    let pt = |q: [f32; 2]| {
        let (x, y) = p.point(q[0] as f64, q[1] as f64);
        [x as f32, y as f32]
    };
    let mut out = g.clone();
    out.grid.size = (g.grid.size * kx.min(ky) as f32).round().max(2.0);
    out.perspective.vps = g.perspective.vps.iter().map(|&q| pt(q)).collect();
    out.ruler.a = pt(g.ruler.a);
    out.ruler.b = pt(g.ruler.b);
    out.symmetry.c = pt(g.symmetry.c);
    for l in &mut out.lighting.lamps {
        l.at = pt(l.at);
    }
    out
}

/// An editable stroke on the new canvas (scaling: its width too). A snapped shape's handles
/// are let go (it stays a stroke).
pub fn move_stroke(
    st: &krayumi_together::lines::LineStroke,
    p: &Plan,
) -> krayumi_together::lines::LineStroke {
    let (kx, ky) = p.stretch();
    let mut out = st.clone();
    for q in out.pts.chunks_mut(krayumi_together::lines::STRIDE) {
        let (x, y) = p.point(q[0] as f64, q[1] as f64);
        q[0] = x as f32;
        q[1] = y as f32;
    }
    if p.scale {
        let k = (kx * ky).sqrt();
        out.radius = (out.radius * k).clamp(0.0, 5000.0);
        out.size = super::lines::scaled_size(out.size, k);
    }
    if let Some(l) = &mut out.link {
        let (x, y) = p.point(l.cx, l.cy);
        (l.cx, l.cy) = (x, y);
    }
    out.shape = None;
    out.clip = st.clip.iter().map(|c| move_stroke(c, p)).collect();
    out
}

/// The actions: a planned size ([`resize_action`]), and Crop to selection.
pub const RESIZE: &str = "Canvas size: ";
pub const CROP: &str = "Crop to selection";

/// The action that carries out `p`.
pub fn resize_action(p: &Plan) -> String {
    format!(
        "{RESIZE}{} {} {} {} {}",
        p.to.0, p.to.1, p.dx, p.dy, p.scale as u8
    )
}

/// Carries out Canvas size and Crop to selection; whether `name` was one. How it went is
/// the project's note.
pub fn apply_action(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let from = (e.painter.width(), e.painter.height());
    let plan = if name == CROP {
        match selection_box(e, s) {
            Some(r) => plan_crop(from, r),
            None => {
                s.project.note = "Select something first.".into();
                return true;
            }
        }
    } else if let Some(rest) = name.strip_prefix(RESIZE) {
        let n: Vec<i64> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
        let [w, h, dx, dy, scale] = n[..] else {
            return true;
        };
        Plan {
            from,
            to: (
                w.clamp(0, most() as i64 + 1) as u32,
                h.clamp(0, most() as i64 + 1) as u32,
            ),
            scale: scale != 0,
            dx: dx as i32,
            dy: dy as i32,
            map: None,
        }
    } else {
        return false;
    };
    if e.together.live() {
        s.project.note = "Canvas size can't change while drawing together.".into();
        return true;
    }
    if let Err(why) = apply(e, s, &plan) {
        s.project.note = if name == CROP {
            format!("Can't crop to that: {why}")
        } else {
            format!("Couldn't change the canvas size: {why}")
        };
    }
    true
}

/// The box around the selection (canvas px: x, y, w, h), if something is selected.
pub fn selection_box(e: &Engine, s: &State) -> Option<(i32, i32, u32, u32)> {
    s.tooling.selection.as_ref()?;
    let m = e.painter.selection_mask();
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    if m.len() != w * h {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..h {
        let row = &m[y * w..(y + 1) * w];
        if let Some(a) = row.iter().position(|&v| v > 0) {
            let b = row.iter().rposition(|&v| v > 0).unwrap_or(a);
            x0 = x0.min(a);
            x1 = x1.max(b);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
    }
    (x0 != usize::MAX).then(|| {
        (
            x0 as i32,
            y0 as i32,
            (x1 - x0 + 1) as u32,
            (y1 - y0 + 1) as u32,
        )
    })
}

/// Changes the canvas as planned: every drawing of every layer and frame, the masks, the
/// editable strokes, text layers' boxes, the cuts' cameras and the guides, in one undo step.
pub fn apply(e: &mut Engine, s: &mut State, p: &Plan) -> Result<(), String> {
    p.check()?;
    if (e.painter.width(), e.painter.height()) != p.from {
        return Err("the canvas changed meanwhile".into());
    }
    if s.tooling.text.is_some() {
        return Err("finish the text first".into());
    }
    if e.is_stroking() || e.painter.transforming() || e.float.is_some() {
        return Err("the canvas is busy (finish the transform or adjustment first)".into());
    }
    s.playing = false;
    // every drawing in the painter (the ones put away come back: the step changes them all)
    let kept: Vec<u32> = e.frames.store.drawings.keys().copied().collect();
    frames::load_drawings(e, &kept);
    let mut drawings: Vec<u32> = e.painter.kept_drawings();
    drawings.extend(
        e.painter
            .layers()
            .iter()
            .map(|l| e.painter.layer_drawing(l.id)),
    );
    drawings.retain(|&d| d != 0);
    drawings.sort_unstable();
    drawings.dedup();
    // the editable strokes, moved
    let strokes: Vec<(u32, Vec<_>, Vec<_>)> = drawings
        .iter()
        .filter_map(|&d| {
            let before = super::tools::lines_tool::strokes_of_drawing(e, d);
            (!before.is_empty()).then(|| {
                let after = before.iter().map(|st| move_stroke(st, p)).collect();
                (d, before, after)
            })
        })
        .collect();
    let texts: Vec<(u32, String)> = e
        .painter
        .layers()
        .iter()
        .filter(|l| !l.props.text.is_empty())
        .filter_map(|l| Some((l.id, move_text(&l.props.text, p)?)))
        .collect();
    let done = match &p.map {
        Some(m) => e.painter.map_canvas(p.to.0, p.to.1, m, &texts),
        None => e
            .painter
            .resize_canvas(p.to.0, p.to.1, p.dx, p.dy, p.scale, &texts),
    };
    if !done {
        return Err("the canvas is busy (finish the transform or adjustment first)".into());
    }
    for (d, before, after) in strokes {
        let note = e.lines.edited(d, Some(before), after);
        if e.painter.push_note(note) {
            e.painter.join_last_edits();
        }
    }
    // fill layers fill the new canvas (the same step)
    let fills: Vec<(u32, super::fill::FillSet)> = e
        .painter
        .layers()
        .iter()
        .filter_map(|l| Some((l.id, super::fill::FillSet::parse(&l.props.fill)?)))
        .collect();
    for (id, set) in fills {
        if set.lines_kind() {
            // speed and focus lines: moved with the canvas and drawn again at its new size
            // (sharp, never stretched pixels)
            let (kx, ky) = p.stretch();
            let moved = set.moved(
                |x, y| {
                    let q = p.point(x as f64, y as f64);
                    (q.0 as f32, q.1 as f32)
                },
                (kx as f32, ky as f32),
            );
            if e.painter.fill_preview(id, &moved.fill(), &moved.spec()) && e.painter.fill_commit() {
                e.painter.join_last_edits();
            }
        } else if e.painter.fill_redraw(id, &set.fill()) {
            e.painter.join_last_edits();
        }
    }
    // shape layers are drawn again where their pixels went (the same step)
    let shapes: Vec<(u32, super::shapes::ShapeSpec)> = e
        .painter
        .layers()
        .iter()
        .filter_map(|l| Some((l.id, super::shapes::ShapeSpec::parse(&l.props.shape)?)))
        .collect();
    for (id, sh) in shapes {
        let moved = super::shapes::moved(&sh, p);
        if super::shapes::redraw(e, id, &moved) {
            e.painter.join_last_edits();
        }
    }
    // the artboards stay on the drawing
    s.artboards = super::artboards::moved(&s.artboards, p);
    s.tooling.selection = None;
    // (the last stroke's end isn't where it was: no Shift+click line from it, as in the
    // current app)
    e.last_end = None;
    // the guides stay on the drawing (kept for the new size, so they aren't centred again)
    s.tooling.guides = move_guides(&s.tooling.guides, p);
    s.tooling.guides_for = p.to;
    // the cameras frame the same part of the drawing: the same step
    let moved: Vec<(usize, usize, Camera)> = s
        .cuts
        .scenes
        .iter()
        .enumerate()
        .flat_map(|(si, sc)| {
            sc.cuts
                .iter()
                .enumerate()
                .filter_map(move |(ci, c)| Some((si, ci, c.camera?)))
        })
        .map(|(si, ci, c)| (si, ci, move_camera(p, c)))
        .collect();
    if !moved.is_empty() {
        let scenes = s.cuts.edit();
        for (si, ci, c) in moved {
            scenes[si].cuts[ci].camera = Some(c);
        }
    }
    frames::history::record(e, s, true);
    s.project.unsaved = true;
    s.project.note = format!("Canvas: {} × {}", p.to.0, p.to.1);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_put_the_drawing_where_the_anchor_says() {
        let p = plan_resize((100, 50), (200, 100), false, (0.5, 0.5));
        assert_eq!((p.dx, p.dy), (50, 25));
        let p = plan_resize((100, 50), (200, 100), false, (1.0, 0.0));
        assert_eq!((p.dx, p.dy), (100, 0));
        let p = plan_resize((100, 50), (200, 100), true, (1.0, 1.0));
        assert_eq!((p.dx, p.dy, p.stretch()), (0, 0, (2.0, 2.0)));
        let c = plan_crop((100, 50), (10, 5, 30, 20));
        assert_eq!((c.to, c.dx, c.dy), ((30, 20), -10, -5));
        assert!(
            plan_resize((100, 50), (100, 50), false, (0.5, 0.5))
                .check()
                .is_err()
        );
        assert!(
            plan_resize((100, 50), (9000, 50), false, (0.5, 0.5))
                .check()
                .is_err()
        );
    }

    #[test]
    fn cameras_texts_and_strokes_follow_the_drawing() {
        let p = plan_crop((1000, 500), (100, 50, 400, 300));
        let c = move_camera(
            &p,
            Camera {
                x: 200.0,
                y: 100.0,
                w: 200.0,
                h: 100.0,
            },
        );
        assert_eq!((c.x, c.y, c.w, c.h), (100.0, 50.0, 200.0, 100.0));
        // a camera bigger than the canvas now: shrunk onto it
        let c = move_camera(
            &p,
            Camera {
                x: 0.0,
                y: 0.0,
                w: 1000.0,
                h: 500.0,
            },
        );
        assert_eq!((c.x, c.y, c.w, c.h), (0.0, 0.0, 400.0, 300.0));
        let t = move_text(r#"{"x":150,"y":60,"size":20,"text":"hi"}"#, &p).unwrap();
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!((v["x"].as_f64(), v["y"].as_f64()), (Some(50.0), Some(10.0)));
        assert_eq!(v["text"], "hi");
        let s = plan_resize((100, 100), (200, 50), true, (0.5, 0.5));
        let t = move_text(r#"{"x":10,"y":10,"size":20,"width":30}"#, &s).unwrap();
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["size"].as_f64(), Some(10.0));
        assert_eq!(v["width"].as_f64(), Some(60.0));
    }
}
