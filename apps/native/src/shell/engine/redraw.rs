//! Redraw at a higher resolution (S15-T04): File › Redraw at a higher resolution…. A raster
//! app can only stretch pixels; Krayumi keeps the strokes, so a picture drawn at 1080p can
//! be drawn again at ×2, ×3 or ×4 with crisp lines.
//!
//! The canvas is made bigger as Canvas size does with "resize the drawing" (every drawing's
//! pixels stretched, the editable strokes scaled with their brush sizes, cameras, guides and
//! texts moved: [`super::canvas_size`]), then every drawing whose strokes are all kept is
//! drawn again from them at the new size, over its base (what was under the strokes,
//! stretched; a fill went in there too, under the strokes). Drawings whose strokes became plain pixels (a filter, a distort or warp
//! landed on them), imported pictures and drawings with no strokes kept stay stretched: the
//! window says which layers those are. One undo step.

use std::collections::{BTreeMap, BTreeSet};

use super::Engine;
use super::canvas_size;
use super::tools::lines_tool;
use crate::state::State;

/// The File menu's item (opens the window).
pub const ITEM: &str = "Redraw at a higher resolution…";
/// The action: this, then the factor (2, 3 or 4).
pub const REDRAW: &str = "Redraw at: ";

/// The window (in [`State::redraw`]): the factor picked, each factor's size (none: too
/// big), what happens to each layer, and a close-up: the same part stretched and
/// redrawn (side, stretched RGBA, redrawn RGBA), for the factor it was made at.
#[derive(Debug, Clone, PartialEq)]
pub struct RedrawUi {
    pub factor: u32,
    pub sizes: Vec<(u32, Option<(u32, u32)>)>,
    pub layers: Vec<(String, Fate)>,
    pub preview: Option<(u32, CloseUp)>,
}

/// A close-up: its side (pixels), stretched, redrawn (straight RGBA8).
pub type CloseUp = (u32, std::sync::Arc<Vec<u8>>, std::sync::Arc<Vec<u8>>);

/// The close-up's side on the canvas as it is (pixels): ×k of it is shown.
const PREVIEW_SIDE: u32 = 96;

/// A close-up of the active layer's drawing where its strokes are thickest: stretched ×`k`
/// and drawn again ×`k` (side, stretched, redrawn). None when it has no strokes kept.
pub fn preview(e: &mut Engine, s: &State, k: u32) -> Option<CloseUp> {
    let layer = s.sheet.tracks.get(s.active_layer)?.layer;
    let d = e.painter.layer_drawing(layer);
    if !redrawable(e, layer, d) {
        return None;
    }
    let strokes = lines_tool::strokes_of_drawing(e, d);
    let (w, h) = (e.painter.width(), e.painter.height());
    // the middle of the strokes' points
    let (mut sx, mut sy, mut n) = (0f64, 0f64, 0f64);
    for st in &strokes {
        for p in st.pts.chunks(krayumi_together::lines::STRIDE) {
            sx += p[0] as f64;
            sy += p[1] as f64;
            n += 1.0;
        }
    }
    if n == 0.0 {
        return None;
    }
    let side = PREVIEW_SIDE.min(w).min(h);
    let x0 = ((sx / n) as i64 - side as i64 / 2).clamp(0, (w - side) as i64) as u32;
    let y0 = ((sy / n) as i64 - side as i64 / 2).clamp(0, (h - side) as i64) as u32;
    let k = k.clamp(2, 4);
    // stretched: the drawing's pixels there, made bigger between pixels
    let rgba = e.painter.drawing_rgba(d);
    let big = side * k;
    let mut stretched = vec![0u8; (big * big * 4) as usize];
    for y in 0..big {
        for x in 0..big {
            let fx = (x as f32 + 0.5) / k as f32 - 0.5;
            let fy = (y as f32 + 0.5) / k as f32 - 0.5;
            let (ix, iy) = (fx.floor(), fy.floor());
            let (ax, ay) = (fx - ix, fy - iy);
            let get = |dx: f32, dy: f32| -> [f32; 4] {
                let px = (ix + dx).clamp(0.0, side as f32 - 1.0) as u32 + x0;
                let py = (iy + dy).clamp(0.0, side as f32 - 1.0) as u32 + y0;
                let i = ((py * w + px) * 4) as usize;
                let a = rgba[i + 3] as f32;
                [
                    rgba[i] as f32 * a,
                    rgba[i + 1] as f32 * a,
                    rgba[i + 2] as f32 * a,
                    a,
                ]
            };
            let (a, b, c, dd) = (get(0.0, 0.0), get(1.0, 0.0), get(0.0, 1.0), get(1.0, 1.0));
            let o = ((y * big + x) * 4) as usize;
            let mut v = [0f32; 4];
            for q in 0..4 {
                let top = a[q] + (b[q] - a[q]) * ax;
                let bot = c[q] + (dd[q] - c[q]) * ax;
                v[q] = top + (bot - top) * ay;
            }
            let al = v[3].max(1e-6);
            for q in 0..3 {
                stretched[o + q] = (v[q] / al).round().clamp(0.0, 255.0) as u8;
            }
            stretched[o + 3] = v[3].round().clamp(0.0, 255.0) as u8;
        }
    }
    // redrawn: the strokes ×k, moved so the close-up's corner is at 0, 0
    let plan = canvas_size::plan_resize((w, h), (w * k, h * k), true, (0.5, 0.5));
    let moved: Vec<_> = strokes
        .iter()
        .map(|st| {
            let mut m = canvas_size::move_stroke(st, &plan);
            for p in m.pts.chunks_mut(krayumi_together::lines::STRIDE) {
                p[0] -= (x0 * k) as f32;
                p[1] -= (y0 * k) as f32;
            }
            m
        })
        .collect();
    let redrawn = lines_tool::render_strokes(&moved, big, big);
    Some((
        big,
        std::sync::Arc::new(stretched),
        std::sync::Arc::new(redrawn),
    ))
}

/// Opens the window (the engine looks at the layers first).
pub fn open(e: &mut Engine, s: &mut State) {
    super::frames::catch_up(e, s);
    let sizes: Vec<(u32, Option<(u32, u32)>)> =
        FACTORS.iter().map(|k| (*k, size_at(e, *k))).collect();
    let factor = sizes
        .iter()
        .find(|(_, z)| z.is_some())
        .map_or(2, |(k, _)| *k);
    let preview = preview(e, s, factor).map(|c| (factor, c));
    s.redraw = Some(RedrawUi {
        factor,
        sizes,
        layers: survey(e, s),
        preview,
    });
}

/// The close-up again, for the factor now picked.
pub const PREVIEW: &str = "Redraw: preview";
/// The factors offered.
pub const FACTORS: [u32; 3] = [2, 3, 4];

/// What happens to a layer.
#[derive(Debug, Clone, PartialEq)]
pub enum Fate {
    /// drawn again from its strokes (every drawing)
    Redrawn,
    /// some drawings drawn again, these many stretched
    Partly(usize),
    /// stretched as a picture: why
    Stretched(&'static str),
    /// drawn again by itself (text, fill and shape layers)
    Itself,
}

/// Each layer (top first): its name and what happens to it.
pub fn survey(e: &mut Engine, s: &State) -> Vec<(String, Fate)> {
    let map = layer_drawings(e, s);
    let layers: Vec<(u32, String, bool, bool, bool)> = e
        .painter
        .layers()
        .iter()
        .map(|l| {
            (
                l.id,
                l.props.name.clone(),
                !l.props.text.is_empty() || !l.props.fill.is_empty() || !l.props.shape.is_empty(),
                l.props.locked,
                l.props.adjust.is_some(),
            )
        })
        .collect();
    let mut out = Vec::new();
    for (id, name, itself, locked, adjust) in layers.into_iter().rev() {
        if adjust {
            continue;
        }
        let fate = if itself {
            Fate::Itself
        } else if locked {
            Fate::Stretched("locked")
        } else {
            let ds = map.get(&id).cloned().unwrap_or_default();
            let (ok, not): (Vec<u32>, Vec<u32>) = ds.iter().partition(|d| redrawable(e, id, **d));
            match (ok.len(), not.len()) {
                (0, 0) => continue,
                (0, _) => Fate::Stretched(why_not(e, &not)),
                (_, 0) => Fate::Redrawn,
                (_, n) => Fate::Partly(n),
            }
        };
        out.push((name, fate));
    }
    out
}

/// Why none of these drawings can be drawn again.
fn why_not(e: &Engine, ds: &[u32]) -> &'static str {
    if ds.iter().any(|d| e.lines.tainted.contains(d)) {
        "a filter, distort or warp made its strokes plain pixels"
    } else {
        "no strokes kept (imported, or painted before strokes were kept)"
    }
}

/// Whether drawing `d` (on `layer`) can be drawn again from its strokes.
fn redrawable(e: &mut Engine, layer: u32, d: u32) -> bool {
    if d == 0 || e.lines.tainted.contains(&d) {
        return false;
    }
    let line_layer = e
        .painter
        .layers()
        .iter()
        .any(|l| l.id == layer && l.props.lines);
    (line_layer || e.lines.plain.contains(&d)) && !lines_tool::strokes_of_drawing(e, d).is_empty()
}

/// Every layer's drawings: those its cels show in every cut, and the one it shows now.
fn layer_drawings(e: &Engine, s: &State) -> BTreeMap<u32, BTreeSet<u32>> {
    let mut map: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for sc in s.cuts.with_sheet(&s.sheet) {
        for c in &sc.cuts {
            for (l, cels) in &c.tracks {
                for cel in cels {
                    if cel.drawing != 0 {
                        map.entry(*l).or_default().insert(cel.drawing);
                    }
                }
            }
        }
    }
    for l in e.painter.layers() {
        let d = e.painter.layer_drawing(l.id);
        if d != 0 {
            map.entry(l.id).or_default().insert(d);
        }
    }
    map
}

/// The size ×`k`, if it fits.
pub fn size_at(e: &Engine, k: u32) -> Option<(u32, u32)> {
    let (w, h) = (e.painter.width() * k, e.painter.height() * k);
    (w.max(h) <= canvas_size::most()).then_some((w, h))
}

/// The canvas ×`k`, every drawing that can be drawn again from its strokes at the new size:
/// one undo step. How many drawings were drawn again.
pub fn apply(e: &mut Engine, s: &mut State, k: u32) -> Result<usize, String> {
    let from = (e.painter.width(), e.painter.height());
    let to = size_at(e, k).ok_or_else(|| {
        format!(
            "×{k} would be bigger than {0} × {0}, the largest canvas.",
            canvas_size::most()
        )
    })?;
    super::frames::catch_up(e, s);
    // which drawings, decided before the strokes move
    let map = layer_drawings(e, s);
    let mut todo: Vec<(u32, u32)> = Vec::new();
    for (l, ds) in &map {
        for d in ds {
            if redrawable(e, *l, *d) {
                todo.push((*l, *d));
            }
        }
    }
    let plan = canvas_size::plan_resize(from, to, true, (0.5, 0.5));
    canvas_size::apply(e, s, &plan)?;
    let shown: Vec<u32> = e
        .painter
        .layers()
        .iter()
        .flat_map(|l| [l.id, e.painter.layer_drawing(l.id)])
        .collect();
    let mut n = 0;
    for (l, d) in todo {
        if !e.painter.show_drawings(&[l, d]) {
            continue;
        }
        if lines_tool::redraw_whole(e, l) {
            e.painter.join_last_edits();
            n += 1;
        }
    }
    e.painter.show_drawings(&shown);
    e.painter.flush();
    super::frames::history::record(e, s, true);
    s.project.note = format!(
        "Redrawn at {} × {}: {n} drawing{} drawn again from strokes.",
        to.0,
        to.1,
        if n == 1 { "" } else { "s" }
    );
    Ok(n)
}

/// The action ([`REDRAW`]). Whether `name` was one.
pub fn apply_action(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == ITEM {
        open(e, s);
        return true;
    }
    if name == PREVIEW {
        if let Some(k) = s.redraw.as_ref().map(|r| r.factor) {
            let p = preview(e, s, k).map(|c| (k, c));
            if let Some(r) = s.redraw.as_mut() {
                r.preview = p;
            }
        }
        return true;
    }
    let Some(k) = name
        .strip_prefix(REDRAW)
        .and_then(|x| x.parse::<u32>().ok())
    else {
        return false;
    };
    s.redraw = None;
    if let Err(m) = apply(e, s, k.clamp(2, 4)) {
        s.project.note = format!("Couldn’t redraw: {m}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::{Phase, Sample};
    use crate::state::{Action, Tool};
    use std::time::Instant;

    fn sheet(w: u32, h: u32) -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        s.tool = Tool::Brush;
        s.view.zoom = 1.0;
        s.settings.editable_strokes = 2000;
        s.settings.quick_shape = false;
        s.settings.hold_to_move = false;
        s.settings.hold_to_pick = false;
        s.brush_id = "deevad-liner".into();
        s.colour = [0.0, 0.0, 0.0, 1.0];
        (e, s)
    }

    fn stroke(e: &mut Engine, s: &mut State, a: (f32, f32), b: (f32, f32), bend: f32) {
        let n = 40;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let p = (
                a.0 + (b.0 - a.0) * t,
                a.1 + (b.1 - a.1) * t + bend * (t * std::f32::consts::PI).sin(),
            );
            let phase = match i {
                0 => Phase::Down,
                _ if i == n => Phase::Up,
                _ => Phase::Move,
            };
            e.pointer(
                s,
                phase,
                Sample {
                    x: p.0,
                    y: p.1,
                    pressure: 0.4 + 0.5 * t,
                    tilt: (0.0, 0.0),
                    ms: i * 8,
                },
            );
        }
        e.tick(s, Instant::now());
        e.painter.flush();
    }

    /// The drawing's alpha.
    fn alpha_of(e: &Engine) -> Vec<u8> {
        let l = e.painter.active_layer();
        e.painter
            .drawing_rgba(e.painter.layer_drawing(l))
            .chunks(4)
            .map(|p| p[3])
            .collect()
    }

    fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (*x as f64 - *y as f64).abs())
            .sum::<f64>()
            / a.len() as f64
    }

    /// Three strokes at `k` times the size, the brush `k` times as big.
    fn drawn_at(k: f32) -> (Engine, State) {
        let (mut e, mut s) = sheet((160.0 * k) as u32, (120.0 * k) as u32);
        s.set_brush_px(3.0 * k);
        for (a, b) in [
            ((20.0, 30.0), (140.0, 40.0)),
            ((30.0, 90.0), (130.0, 70.0)),
            ((80.0, 10.0), (90.0, 110.0)),
        ] {
            stroke(
                &mut e,
                &mut s,
                (a.0 * k, a.1 * k),
                (b.0 * k, b.1 * k),
                8.0 * k,
            );
        }
        (e, s)
    }

    #[test]
    fn redrawn_at_four_times_matches_drawing_at_four_times() {
        let (big, _) = drawn_at(4.0);
        let native = alpha_of(&big);
        // the same drawing made small, then stretched, and redrawn
        let (mut e, mut s) = drawn_at(1.0);
        let (mut e2, mut s2) = drawn_at(1.0);
        let survey = survey(&mut e, &s);
        assert!(
            survey
                .iter()
                .any(|(_, f)| matches!(f, Fate::Redrawn | Fate::Partly(_))),
            "{survey:?}"
        );
        let n = apply(&mut e, &mut s, 4).expect("redrawn");
        assert!(n >= 1);
        assert_eq!((e.painter.width(), e.painter.height()), (640, 480));
        let redrawn = alpha_of(&e);
        // stretched only (Canvas size, resizing the drawing)
        let plan = canvas_size::plan_resize((160, 120), (640, 480), true, (0.5, 0.5));
        canvas_size::apply(&mut e2, &mut s2, &plan).unwrap();
        e2.painter.flush();
        let stretched = alpha_of(&e2);
        let d_redrawn = mean_diff(&redrawn, &native);
        let d_stretched = mean_diff(&stretched, &native);
        assert!(
            d_redrawn < d_stretched * 0.5,
            "redrawn {d_redrawn:.3} vs stretched {d_stretched:.3} from the drawing made at ×4"
        );
        // one undo step back to the small canvas
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        e.painter.flush();
        assert_eq!((e.painter.width(), e.painter.height()), (160, 120));
        let _ = big.painter.width();
    }

    #[test]
    fn too_big_is_refused() {
        let (mut e, mut s) = sheet(3000, 2000);
        assert!(size_at(&e, 2).is_some());
        assert!(size_at(&e, 3).is_none());
        assert!(apply(&mut e, &mut s, 3).is_err());
        assert_eq!(e.painter.width(), 3000);
    }

    #[test]
    fn the_close_up_shows_redrawn_edges_sharper_than_stretched_ones() {
        let (mut e, mut s) = drawn_at(1.0);
        s.active_layer = s
            .sheet
            .tracks
            .iter()
            .position(|t| t.layer == e.painter.active_layer())
            .unwrap();
        let (side, before, after) = preview(&mut e, &s, 4).expect("a close-up");
        assert_eq!(side, 96 * 4);
        let soft = |v: &[u8]| v.chunks(4).filter(|p| p[3] > 20 && p[3] < 235).count();
        let ink = |v: &[u8]| v.chunks(4).filter(|p| p[3] >= 128).count();
        assert!(ink(&after) > 0 && ink(&before) > 0);
        // (the stretched edge is a soft ramp k pixels wide; redrawn, about one pixel)
        assert!(
            soft(&after) * 2 < soft(&before),
            "soft pixels: redrawn {} vs stretched {}",
            soft(&after),
            soft(&before)
        );
    }

    #[test]
    fn a_fill_inside_lines_keeps_them_redrawable() {
        let (mut e, mut s) = sheet(200, 160);
        s.set_brush_px(4.0);
        // a ring
        let n = 60;
        for i in 0..=n {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            let phase = match i {
                0 => Phase::Down,
                _ if i == n => Phase::Up,
                _ => Phase::Move,
            };
            e.pointer(
                &mut s,
                phase,
                Sample {
                    x: 100.0 + 50.0 * a.cos(),
                    y: 80.0 + 50.0 * a.sin(),
                    pressure: 0.8,
                    tilt: (0.0, 0.0),
                    ms: i * 8,
                },
            );
        }
        e.tick(&mut s, Instant::now());
        e.painter.flush();
        let layer = e.painter.active_layer();
        let d = e.painter.layer_drawing(layer);
        assert!(redrawable(&mut e, layer, d), "strokes kept");
        // filled inside
        assert!(
            e.painter
                .fill(100, 80, [40, 160, 220], 1.0, 0.1, false, 0, 0)
        );
        e.tick(&mut s, Instant::now());
        e.painter.flush();
        assert!(
            !e.lines.tainted.contains(&d),
            "the fill didn't make the ring plain pixels"
        );
        assert!(redrawable(&mut e, layer, d), "still redrawable");
        assert_eq!(lines_tool::strokes_of_drawing(&mut e, d).len(), 1);
        let px = |e: &Engine, x: u32, y: u32| {
            let w = e.painter.width();
            let v = e
                .painter
                .drawing_rgba(e.painter.layer_drawing(e.painter.active_layer()));
            let i = ((y * w + x) * 4) as usize;
            [v[i], v[i + 1], v[i + 2], v[i + 3]]
        };
        assert_eq!(px(&e, 100, 80)[3], 255, "filled");
        // redrawn ×2: the fill (in the base, stretched) inside, the ring drawn again on it
        apply(&mut e, &mut s, 2).unwrap();
        e.painter.flush();
        let inside = px(&e, 200, 160);
        assert!(inside[3] == 255 && inside[2] > 180, "the fill, {inside:?}");
        let ring = px(&e, 200 + 100, 160);
        assert!(ring[3] > 200 && ring[2] < 120, "the ring on top, {ring:?}");
        // one undo of the redraw, one of the fill: as it was
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        e.painter.flush();
        assert_eq!(px(&e, 100, 80)[3], 0, "the fill undone");
        let d = e.painter.layer_drawing(layer);
        assert!(redrawable(&mut e, layer, d));
    }
}
