//! Redraw at a higher resolution (S15-T04): File › Redraw at a higher resolution…. A raster
//! app can only stretch pixels; Krayumi keeps the strokes, so a picture drawn at 1080p can
//! be drawn again at ×2, ×3 or ×4 with crisp lines.
//!
//! The canvas is made bigger as Canvas size does with "resize the drawing" (every drawing's
//! pixels stretched, the editable strokes scaled with their brush sizes, cameras, guides and
//! texts moved: [`super::canvas_size`]), then every drawing whose strokes are all kept is
//! drawn again from them at the new size, over its base (what was under the strokes,
//! stretched). Drawings whose strokes became plain pixels (a fill, a filter, a transform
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
/// big), and what happens to each layer.
#[derive(Debug, Clone, PartialEq)]
pub struct RedrawUi {
    pub factor: u32,
    pub sizes: Vec<(u32, Option<(u32, u32)>)>,
    pub layers: Vec<(String, Fate)>,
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
    s.redraw = Some(RedrawUi {
        factor,
        sizes,
        layers: survey(e, s),
    });
}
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
        "a fill, filter or transform made its strokes plain pixels"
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
    (w.max(h) <= canvas_size::MOST).then_some((w, h))
}

/// The canvas ×`k`, every drawing that can be drawn again from its strokes at the new size:
/// one undo step. How many drawings were drawn again.
pub fn apply(e: &mut Engine, s: &mut State, k: u32) -> Result<usize, String> {
    let from = (e.painter.width(), e.painter.height());
    let to = size_at(e, k).ok_or_else(|| {
        format!(
            "×{k} would be bigger than {0} × {0}, the largest canvas.",
            canvas_size::MOST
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
}
