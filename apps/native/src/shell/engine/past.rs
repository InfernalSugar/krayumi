//! Change the past (S15-T05): every editable stroke of the active layer listed in the
//! History panel's Strokes tab, oldest first, each with a small picture; pick one (there or
//! on the canvas with Vector select) and change its colour, size, opacity, pressure or brush,
//! or delete it. The layer is drawn again from its strokes where that stroke was, so every
//! later stroke stays exactly as it was drawn (the vector layers' redraw: `lines_tool::edit`).
//! Each change is one undo step; a slider dragged is one step too.
//!
//! Strokes that other paint landed on (a filter, a distort or warp…) became plain pixels
//! when it did (`lines_tool::bake_tainted`): the tab says how many and why, and keeps the
//! rest editable.

use std::time::Instant;

use krayumi_together::lines::{LineStroke, STRIDE};

use super::tools::lines_tool;
use super::{Engine, brushes};
use crate::state::State;

/// Points kept for a row's small picture.
const PATH_POINTS: usize = 24;
/// Slider moves this close together are one undo step.
const JOIN_MS: u128 = 900;
/// The size slider's range (a multiple of the brush's own size, as the panel's).
pub const SIZE_MIN: f32 = 0.25;
pub const SIZE_MAX: f32 = 64.0;

/// A stroke as the Strokes tab lists it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PastRow {
    pub id: String,
    /// its brush's name, and whether it's an erase mark
    pub brush: String,
    pub erase: bool,
    pub colour: [f32; 4],
    /// the size (a multiple of the brush's own), its width on the canvas (px), opacity 0–1
    pub size: f32,
    pub px: f32,
    pub opacity: f32,
    /// the stroke's path in a unit box (its longer side 0–1), for the small picture
    pub path: Vec<(f32, f32)>,
}

/// What the Strokes tab shows (the engine's, each pass something changed).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PastView {
    /// the layer listed (the painter's id)
    pub layer: u32,
    /// why its strokes can't be changed (None: they can)
    pub why_not: Option<String>,
    /// oldest first (shared: the panel reads them every pass)
    pub rows: std::sync::Arc<Vec<PastRow>>,
    /// strokes of this layer that became plain pixels (their steps still done)
    pub baked: usize,
    /// the stroke picked, and its pressure curve's power now (1: as drawn)
    pub picked: Option<String>,
    pub pressure: f32,
}

/// The engine's side: what the list was made for, and the stroke picked: its id and its
/// pressures as they were when picked (the pressure curve works from those, so it can go
/// back to as drawn; everything else is taken from the stroke as it is now).
#[derive(Debug, Default)]
pub struct Past {
    key: Option<(u64, u32, u32, u32, usize, bool)>,
    origin: Option<(String, Vec<f32>)>,
    /// the last change: what it was and when (the next one of the same kind joins it)
    last: Option<(String, Instant)>,
}

/// The list made again when anything it shows changed (only while the Strokes tab is open).
pub fn publish(e: &mut Engine, s: &mut State) {
    if s.tooling.history_tab != 1 {
        e.past.key = None;
        return;
    }
    let layer = e.painter.active_layer();
    let drawing = e.painter.layer_drawing(layer);
    let locked = e
        .painter
        .layers()
        .iter()
        .any(|l| l.id == layer && l.props.locked);
    let baked_done = e.lines.baked.values().filter(|b| b.2).count();
    let key = (
        e.painter.edits(),
        layer,
        drawing,
        s.settings.editable_strokes,
        baked_done,
        locked,
    );
    // (a stroke picked on the canvas with Vector select shows its card too)
    let canvas_pick = s
        .tooling
        .line_sel
        .as_ref()
        .filter(|l| l.layer == layer && l.ids.len() == 1)
        .map(|l| l.ids[0].clone());
    if canvas_pick.is_some() && canvas_pick != s.tooling.past.picked {
        pick(e, s, canvas_pick);
    }
    if e.past.key == Some(key) {
        return;
    }
    e.past.key = Some(key);
    let mut v = PastView {
        layer,
        picked: s.tooling.past.picked.clone(),
        pressure: s.tooling.past.pressure,
        ..PastView::default()
    };
    v.why_not = why_not(e, s, layer, drawing);
    if v.why_not.is_none() {
        v.rows = std::sync::Arc::new(lines_tool::strokes_of(e, layer).iter().map(row).collect());
    }
    v.baked = baked(e, drawing);
    if v.picked
        .as_ref()
        .is_some_and(|p| !v.rows.iter().any(|r| &r.id == p))
    {
        v.picked = None;
        e.past.origin = None;
    }
    s.tooling.past = v;
}

/// Why the strokes of `layer` can't be changed now (None: they can).
fn why_not(e: &Engine, s: &State, layer: u32, drawing: u32) -> Option<String> {
    let pl = e.painter.layers().iter().find(|l| l.id == layer)?;
    if pl.props.adjust.is_some() {
        return Some("An adjustment layer has no strokes.".into());
    }
    if pl.props.locked {
        return Some("This layer is locked. Unlock it to change its strokes.".into());
    }
    if lines_tool::editable(e, layer) {
        return None;
    }
    if drawing == 0 || e.painter.drawing_empty(drawing) {
        return Some("Nothing is painted on this layer yet.".into());
    }
    if s.settings.editable_strokes == 0 {
        return Some(
            "Strokes aren't kept editable. Turn on Settings › Editable strokes per layer: the \
             strokes you paint from then on can be changed later."
                .into(),
        );
    }
    Some(
        "This layer's paint is plain pixels (it was imported, or painted before strokes were \
         kept editable). New strokes painted on it can be changed later."
            .into(),
    )
}

/// How many strokes of `drawing` became plain pixels (their steps still done).
fn baked(e: &Engine, drawing: u32) -> usize {
    e.lines
        .baked
        .values()
        .filter(|(d, _, done)| *d == drawing && *done)
        .map(|(_, n, _)| n)
        .sum()
}

fn row(x: &LineStroke) -> PastRow {
    let rgb = parse_hex(&x.color);
    PastRow {
        id: x.id.clone(),
        brush: brushes::name(&x.brush),
        erase: x.erase,
        colour: [rgb[0], rgb[1], rgb[2], 1.0],
        size: x.size as f32,
        px: brushes::diameter(&x.brush, x.size as f32),
        opacity: x.opacity as f32,
        path: unit_path(&x.pts),
    }
}

/// `#rrggbb` as 0–1 RGB (black when it isn't one).
pub fn parse_hex(h: &str) -> [f32; 3] {
    let h = h.trim_start_matches('#');
    let c = |i: usize| {
        h.get(i..i + 2)
            .and_then(|x| u8::from_str_radix(x, 16).ok())
            .map_or(0.0, |v| v as f32 / 255.0)
    };
    [c(0), c(2), c(4)]
}

/// A stroke's points, at most [`PATH_POINTS`] of them, fitted in a unit box (centred,
/// its proportions kept).
pub fn unit_path(pts: &[f32]) -> Vec<(f32, f32)> {
    let n = pts.len() / STRIDE;
    if n == 0 {
        return Vec::new();
    }
    let at = |i: usize| (pts[i * STRIDE], pts[i * STRIDE + 1]);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for i in 0..n {
        let (x, y) = at(i);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let side = (x1 - x0).max(y1 - y0).max(1e-3);
    let (ox, oy) = ((side - (x1 - x0)) / 2.0, (side - (y1 - y0)) / 2.0);
    let k = PATH_POINTS.min(n);
    (0..k)
        .map(|j| {
            let i = if k == 1 { 0 } else { j * (n - 1) / (k - 1) };
            let (x, y) = at(i);
            ((x - x0 + ox) / side, (y - y0 + oy) / side)
        })
        .collect()
}

/// The pressures of a stroke's points.
fn pressures(x: &LineStroke) -> Vec<f32> {
    x.pts
        .chunks(STRIDE)
        .map(|p| p.get(2).copied().unwrap_or(1.0))
        .collect()
}

/// Picks a stroke (None: none): its card shows, and the canvas marks it.
fn pick(e: &mut Engine, s: &mut State, id: Option<String>) {
    e.past.last = None;
    let layer = e.painter.active_layer();
    let drawing = e.painter.layer_drawing(layer);
    e.past.origin = id.as_ref().and_then(|id| {
        lines_tool::strokes_of(e, layer)
            .into_iter()
            .find(|x| &x.id == id)
            .map(|x| (x.id.clone(), pressures(&x)))
    });
    s.tooling.past.pressure = 1.0;
    s.tooling.past.picked = e.past.origin.as_ref().map(|x| x.0.clone());
    s.tooling.line_sel = s.tooling.past.picked.clone().map(|id| lines_tool::LineSel {
        layer,
        drawing,
        ids: vec![id],
    });
    e.past.key = None;
}

/// Undo or redo: the next slider move is a step of its own, and the pressure curve starts
/// again from the stroke as it is now.
pub fn undone(e: &mut Engine, s: &mut State) {
    e.past.last = None;
    if let Some((id, _)) = e.past.origin.clone() {
        let layer = e.painter.active_layer();
        e.past.origin = lines_tool::strokes_of(e, layer)
            .into_iter()
            .find(|x| x.id == id)
            .map(|x| (x.id.clone(), pressures(&x)));
        s.tooling.past.pressure = 1.0;
        e.past.key = None;
    }
}

/// The Strokes tab's actions (`Past: …`). Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Past: ") else {
        return false;
    };
    let (what, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    match what {
        // (`#n`: the layer's n-th stroke, oldest first, as the list numbers them)
        "pick" if arg.starts_with('#') => {
            let layer = e.painter.active_layer();
            let n = arg[1..].parse::<usize>().unwrap_or(0);
            let id = lines_tool::strokes_of(e, layer)
                .get(n.wrapping_sub(1))
                .map(|x| x.id.clone());
            pick(e, s, id);
        }
        "pick" => pick(e, s, Some(arg.to_string())),
        "unpick" => pick(e, s, None),
        "colour" | "brush" | "size" | "opacity" | "pressure" | "delete" => {
            change(e, s, what, arg);
        }
        _ => return false,
    }
    true
}

/// A change to the picked stroke: one undo step (slider moves of one kind close together
/// join theirs).
fn change(e: &mut Engine, s: &mut State, what: &str, arg: &str) -> bool {
    let Some((id, mut origin)) = e.past.origin.clone() else {
        return false;
    };
    let layer = e.painter.active_layer();
    let locked = e
        .painter
        .layers()
        .iter()
        .any(|l| l.id == layer && l.props.locked);
    if locked || !lines_tool::editable(e, layer) {
        return false;
    }
    let list = lines_tool::strokes_of(e, layer);
    let Some(at) = list.iter().position(|x| x.id == id) else {
        return false;
    };
    let mut next = list.clone();
    let num = arg.parse::<f32>().ok();
    if what == "delete" {
        next.remove(at);
    } else {
        let x = &mut next[at];
        match (what, num) {
            ("colour", _) => {
                let [r, g, b, _] = s.colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                x.color = super::lines::hex([r, g, b]);
            }
            ("brush", _) => lines_tool::restyle_brush(x, &s.brush_id),
            ("size", Some(v)) => {
                x.size = v.clamp(SIZE_MIN, SIZE_MAX) as f64;
                x.radius = (brushes::diameter(&x.brush, x.size as f32) / 2.0) as f64;
            }
            ("opacity", Some(v)) => x.opacity = v.clamp(0.01, 1.0) as f64,
            ("pressure", Some(v)) => {
                let g = v.clamp(0.25, 4.0);
                // (its points changed shape since it was picked: from them as they are)
                if origin.len() != x.pts.len() / STRIDE {
                    origin = pressures(x);
                    e.past.origin = Some((id.clone(), origin.clone()));
                }
                x.pts = with_pressure(&x.pts, &origin, g);
                s.tooling.past.pressure = g;
            }
            _ => return false,
        }
    }
    let slider = matches!(what, "size" | "opacity" | "pressure");
    let join = slider
        && e.past
            .last
            .as_ref()
            .is_some_and(|(k, t)| k == what && t.elapsed().as_millis() < JOIN_MS);
    if !lines_tool::edit(e, layer, next) {
        return false;
    }
    if join {
        e.painter.join_last_edits();
    }
    e.past.last = Some((what.to_string(), Instant::now()));
    s.tooling.past_changes += 1;
    if what == "delete" {
        pick(e, s, None);
    }
    true
}

/// The points with each pressure set to its `origin` raised to the power `g` (above 1:
/// lighter, below: firmer); everything else as it is.
pub fn with_pressure(pts: &[f32], origin: &[f32], g: f32) -> Vec<f32> {
    let mut out = pts.to_vec();
    for (p, o) in out.chunks_mut(STRIDE).zip(origin) {
        if p.len() > 2 {
            p[2] = o.clamp(0.0, 1.0).powf(g);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_fits_a_unit_box_keeping_its_shape() {
        let mut pts = Vec::new();
        for i in 0..100 {
            pts.extend([10.0 + i as f32 * 2.0, 50.0, 0.5, 0.0, 0.0, 0.0]);
        }
        let p = unit_path(&pts);
        assert_eq!(p.len(), PATH_POINTS);
        assert_eq!(p[0], (0.0, 0.5));
        assert!((p[PATH_POINTS - 1].0 - 1.0).abs() < 1e-6);
        assert!(p.iter().all(|q| (q.1 - 0.5).abs() < 1e-6));
    }

    #[test]
    fn pressure_curves_keep_the_ends_and_bend_the_middle() {
        let pts = vec![0.0, 0.0, 0.25, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0];
        let o = [0.25, 1.0];
        let lighter = with_pressure(&pts, &o, 2.0);
        assert!((lighter[2] - 0.0625).abs() < 1e-6);
        assert_eq!(lighter[8], 1.0);
        let firmer = with_pressure(&lighter, &o, 0.5);
        assert!((firmer[2] - 0.5).abs() < 1e-6);
        // (x, y and the rest untouched)
        assert_eq!(&lighter[6..8], &pts[6..8]);
    }

    #[test]
    fn hex_colours_read_back() {
        assert_eq!(parse_hex("#ff0080"), [1.0, 0.0, 128.0 / 255.0]);
        assert_eq!(parse_hex("nope"), [0.0, 0.0, 0.0]);
    }
}
