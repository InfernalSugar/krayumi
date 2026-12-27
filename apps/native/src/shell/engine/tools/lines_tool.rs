//! Editing a vector layer's strokes, as the current app's (`line-layers.svelte.ts`): the
//! Vector select tool (Shift+V) picks strokes by a tap (Shift adds or takes away) or a box;
//! picked strokes move, scale (corners), turn (the handle above), have a point dragged (one
//! stroke), go with the arrow keys, are deleted, take the colour, size, opacity or brush
//! chosen, and copy and paste as strokes; the eraser on a vector layer takes whole lines or
//! stays as an erase mark over them. Each one undo step; the layer drawn again from its
//! strokes where they changed. A slow drag (heavy brushes) lifts the strokes and slides them
//! as pixels until it's let go.

use std::collections::HashSet;
use std::time::Instant;

use super::super::brushes::LineTexture as _;

use hokusai::BrushSetting;
use krayumi_together::lines::LineStroke;

use super::super::lines_geom as g;
use super::super::quickshape as g_shape;
use super::super::{Engine, Phase};
use crate::state::State;

/// How close a tap must come (screen px, past a stroke's half width): a pen display's
/// tip lands a few pixels off the line it aims at (#1124).
const SEL_TOL: f32 = 14.0;
/// A drag of this many strokes lifts them at once.
const LIFT_COUNT: usize = 200;

/// The picked strokes: their layer, drawing and ids.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineSel {
    pub layer: u32,
    pub drawing: u32,
    pub ids: Vec<String>,
}

/// What the canvas draws for the picked strokes: their paths (thinned), their box, and the
/// one stroke's draggable points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineView {
    pub paths: Vec<Vec<g::Pt>>,
    pub b: Option<g::Box4>,
    pub points: Vec<g::Pt>,
}

/// The picked strokes' look, for the canvas (after any change to them).
pub fn publish(e: &mut Engine, s: &mut State) {
    // (strokes being bent show as they bend)
    if e.tools.lines.bend.is_some() {
        show_bend(e, s);
        return;
    }
    if s.tooling.line_sel.is_none() {
        s.tooling.line_view = None;
        return;
    }
    let sel = selected(e, s);
    // (8,000 points in all at most, every path at least its ends: many picked strokes
    // cost the screen no more than a few)
    let shown = sel.len().min(400);
    let each = (8000 / shown.max(1)).clamp(2, 200);
    let paths = sel
        .iter()
        .take(400)
        .map(|x| {
            let (from, to) = g::span_of(x);
            let n = to - from;
            let step = n.div_ceil(each).max(1);
            let mut p: Vec<g::Pt> = (from..to)
                .step_by(step)
                .map(|i| (x.pts[i * 6], x.pts[i * 6 + 1]))
                .collect();
            if to > from && (to - 1 - from) % step != 0 {
                p.push((x.pts[(to - 1) * 6], x.pts[(to - 1) * 6 + 1]));
            }
            p
        })
        .collect();
    let points = point_handles(e, s).map(|p| p.2).unwrap_or_default();
    s.tooling.line_view = Some(LineView {
        paths,
        b: g::path_box(&sel),
        points,
    });
}

/// A press of the Vector select tool in progress.
#[derive(Debug, Clone)]
pub enum LineDrag {
    Box {
        start: g::Pt,
        add: bool,
    },
    Move {
        start: g::Pt,
        before: Vec<LineStroke>,
        ids: HashSet<String>,
    },
    Scale {
        corner: usize,
        b: g::Box4,
        before: Vec<LineStroke>,
        ids: HashSet<String>,
    },
    Rotate {
        start: g::Pt,
        c: g::Pt,
        before: Vec<LineStroke>,
        ids: HashSet<String>,
    },
    Point {
        id: String,
        hs: Vec<usize>,
        h: usize,
        start: g::Pt,
        before: Vec<LineStroke>,
    },
    /// a snapped shape's handle (a corner, an end, an axis): the shape changes, the stroke
    /// is drawn along it
    Shape {
        id: String,
        h: usize,
        shape: g_shape::EditShape,
        /// a 3D form's depth (its back follows), measured as the drag began
        depth: Option<(f64, f64)>,
    },
}

/// A change shown live (a drag), not yet a step.
#[derive(Debug, Clone)]
pub struct Live {
    layer: u32,
    before: Vec<LineStroke>,
    shown: Vec<LineStroke>,
    lifted: bool,
}

/// What the engine keeps for this between events.
#[derive(Debug, Default)]
pub struct LineTool {
    pub drag: Option<LineDrag>,
    pub live: Option<Live>,
    /// Edit Shape with a slow brush: the shape the handle is at, not drawn yet (drawn when
    /// the last drawing's cost has passed, and always when the pen lifts), and when the
    /// last was drawn and how long it took
    reshape_wait: Option<(u32, String, g_shape::EditShape, Back)>,
    pub(crate) reshape_last: Option<(Instant, std::time::Duration)>,
    /// Edit Shape moving or turning the whole shape: the map from where it was when the
    /// drag began (a slow brush's strokes then slide as pixels instead of being drawn again
    /// at every move). None: a handle reshapes it.
    pub(crate) reshape_m: Option<g::Affine>,
    /// the shape being edited: the pen as its stroke went, so it's drawn again with the
    /// stroke's own pressure, lean and pace
    pub shape_pen: Option<g_shape::Along>,
    /// the strokes copied (Ctrl+C with strokes picked)
    pub copied: Vec<LineStroke>,
    /// the colour, size, opacity and brush last seen (a change restyles the picked
    /// strokes), and when the last restyle was (a slider dragged: one step)
    style: Option<([f32; 4], f32, f32, String)>,
    restyled: Option<Instant>,
    /// a drag's latest point not shown yet (moves are taken once a frame: a fast pen
    /// doesn't queue up work)
    pending: Option<(g::Pt, bool)>,
    /// the strokes picked from another tool (held on with the Brush): they stay picked once
    /// the pen lifts, a press on them edits them, one elsewhere puts that tool back (the
    /// current app's `picking2`)
    pub picked: bool,
    /// the tool when last seen ([`tick`]): another tool picked lets the strokes go
    tool_was: Option<crate::state::Tool>,
    /// Smudge bending the strokes ([`bend`])
    pub bend: Option<Bend>,
    /// done since the last tick, for the practice ("lines:cut")
    did: Option<&'static str>,
}

/// A bend under way: the layer, its strokes as they were and as they're being bent, which
/// were bent, the brush's reach and where the pen was.
#[derive(Debug, Clone)]
pub struct Bend {
    layer: u32,
    /// the layer's drawing and how deep undo was when it began (changed: it's let go)
    drawing: u32,
    depth: usize,
    was: Vec<LineStroke>,
    now: Vec<LineStroke>,
    bent: Vec<bool>,
    reach: f32,
    at: g::Pt,
}

// ---- the strokes, drawn again ----

/// The strokes of the drawing `layer` shows now.
pub fn strokes_of(e: &mut Engine, layer: u32) -> Vec<LineStroke> {
    let d = e.painter.layer_drawing(layer);
    if d == 0 {
        return Vec::new();
    }
    if let Some(l) = e.lines.store.get(&d) {
        return l.clone();
    }
    let mut v = super::super::files::file_strokes(e, d);
    v.extend(e.lines.done(d).into_iter().cloned());
    v
}

/// Whether the strokes of the drawing `layer` shows can be picked up: a vector layer's, or a
/// plain layer's kept editable (and no other paint has landed on them since).
pub fn editable(e: &Engine, layer: u32) -> bool {
    if is_line_layer(e, layer) {
        return true;
    }
    let d = e.painter.layer_drawing(layer);
    d != 0
        && e.lines.plain.contains(&d)
        && !e.lines.tainted.contains(&d)
        && e.painter
            .layers()
            .iter()
            .any(|l| l.id == layer && !l.props.locked)
}

/// The stroke on `layer` under `at` (document px), if there's one to pick up.
pub fn stroke_at(e: &mut Engine, s: &State, layer: u32, at: g::Pt) -> Option<String> {
    if !editable(e, layer) {
        return None;
    }
    let list = strokes_of(e, layer);
    let zoom = s.view.zoom.max(1e-3);
    g::hit_test(&list, at.0, at.1, SEL_TOL / zoom).map(|i| list[i].id.clone())
}

/// Pick up stroke `id` on `layer` (the pen held on it at `at`): it's picked and lifted at
/// once, so it slides with the pen as pixels the GPU shows; the pen's moves and lifting go
/// to [`pointer`] (a move, then put down where it's let go: one undo step).
pub fn grab(e: &mut Engine, s: &mut State, layer: u32, id: String, at: g::Pt) -> bool {
    if e.tools.lines.live.is_some() {
        cancel(e, s);
    }
    let list = strokes_of(e, layer);
    if !list.iter().any(|x| x.id == id) {
        return false;
    }
    let ids: HashSet<String> = [id.clone()].into();
    let d = e.painter.layer_drawing(layer);
    select(s, layer, d, vec![id]);
    let before = g::detach(&list, &ids, false);
    e.tools.lines.drag = Some(LineDrag::Move {
        start: at,
        before: before.clone(),
        ids: ids.clone(),
    });
    // (shown as it is, then lifted: the drag costs the screen only)
    preview(e, layer, before.clone(), None);
    lift_strokes(e, layer, &ids, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], &before);
    publish(e, s);
    true
}

/// What a Vector select tap that picked nothing says (#1124): paint there that isn't a line
/// any more (covered by other paint, or drawn with a brush that keeps no line), or no line
/// there at all.
fn missed_note(e: &mut Engine, layer: u32, at: g::Pt) -> String {
    e.gpu_late_now();
    let (x, y) = (at.0.round() as i32, at.1.round() as i32);
    let px = e.painter.layer_rgba_box(layer, x - 3, y - 3, x + 4, y + 4);
    let paint = px.as_chunks::<4>().0.iter().any(|p| p[3] > 24);
    if paint {
        "Vector select can't pick that: it's plain paint now (a brush that keeps no line, or \
         other paint over it). Select (M) or the Magic wand (W) can take it."
            .into()
    } else {
        "No line there: tap right on a line (Shift+tap picks more, drag a box round several)."
            .into()
    }
}

/// Whether `layer` is a vector layer (its strokes editable here).
pub fn is_line_layer(e: &Engine, layer: u32) -> bool {
    e.painter
        .layers()
        .iter()
        .any(|l| l.id == layer && l.props.lines && !l.props.locked)
}

fn brush_for(s: &LineStroke) -> Option<hokusai::Brush> {
    let src = super::super::brush_by_id(&s.brush)?;
    let n = u32::from_str_radix(s.color.trim_start_matches('#'), 16).ok()?;
    let rgb = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
    let mut b = super::super::lines::replay_brush(&src, s.size as f32, s.opacity as f32, rgb);
    if s.erase {
        b.get_mut(BrushSetting::Eraser).base_value = 1.0;
    }
    if s.shape.is_some() {
        super::super::lines::shaped(&mut b);
    }
    Some(b)
}

/// The strokes of `list` that reach `tiles`, replayed into the redraw begun.
fn replay(e: &mut Engine, list: &[LineStroke], tiles: &[i32]) {
    replay_into(&mut e.painter, list, tiles, &mut e.tex_ids);
}

/// Strokes drawn on their own, `w` × `h`, as a picture (straight RGBA8): Redraw's preview.
pub fn render_strokes(list: &[LineStroke], w: u32, h: u32) -> Vec<u8> {
    let mut p = brush::Painter::new(w, h);
    let layer = p.layers()[0].id;
    let tiles: Vec<i32> = (0..h.div_ceil(64) as i32)
        .flat_map(|ty| (0..w.div_ceil(64) as i32).flat_map(move |tx| [tx, ty]))
        .collect();
    if !p.lines_begin(layer, &tiles) {
        return vec![0; (w * h * 4) as usize];
    }
    let mut ids = std::collections::HashMap::new();
    replay_into(&mut p, list, &tiles, &mut ids);
    p.lines_commit();
    p.flush();
    p.drawing_rgba(p.layer_drawing(layer))
}

/// `ids`: the pictures `p` has (picture id → the painter's), as [`super::super::brushes::style`]
/// keeps them.
fn replay_into(
    p: &mut brush::Painter,
    list: &[LineStroke],
    tiles: &[i32],
    ids: &mut std::collections::HashMap<String, u32>,
) {
    use super::super::brushes;
    let on = g::on_tiles(list, tiles);
    let groups = g::replay_groups(&on);
    for (s, grp) in on.iter().zip(groups) {
        let Some(b) = brush_for(s) else { continue };
        // (textured as it was painted)
        brushes::style(p, &brushes::Texture::of_line(s.texture.as_ref()), ids);
        p.lines_stroke(&b, s.seed, &s.pts, grp);
        if let Some((f, t)) = super::super::lines::feel_of(s) {
            p.lines_feel(f, t);
        }
        if let Some((a, z)) = s.dabs {
            p.lines_span(a, z);
        }
        for c in &s.clip {
            if let Some(cb) = brush_for(c) {
                brushes::style(p, &brushes::Texture::of_line(c.texture.as_ref()), ids);
                p.lines_clip(&cb, c.seed, &c.pts);
            }
        }
    }
}

/// Edit Shape: stroke `id` on `layer` drawn along `shape` (a handle dragged), shown live; one
/// step when [`reshape_end`] keeps it.
/// A 3D form's second stroke (`<id>.3d`: what shows of it besides the front), as a shape is
/// drawn again: left as it is, taken away (flat again), or along these points.
#[derive(Debug, Clone, PartialEq)]
pub enum Back {
    Keep,
    Remove,
    Set(Vec<(f32, f32)>),
}

/// Whether `x` is one of stroke `id`'s 3D form's other strokes (`<id>.3d`, `<id>.3d2`…).
pub fn is_back_of(x: &str, id: &str) -> bool {
    x.strip_prefix(&back_id(id))
        .is_some_and(|rest| rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit()))
}

/// The id of stroke `id`'s 3D back.
pub fn back_id(id: &str) -> String {
    format!("{id}.3d")
}

/// Stroke `id`'s 3D depth on `layer`, when it has a back: the back's first straight run (it
/// starts at a front corner and goes straight back by the depth, then turns).
pub fn back_depth(e: &mut Engine, layer: u32, id: &str) -> Option<(f64, f64)> {
    let list = match &e.tools.lines.live {
        Some(l) => l.shown.clone(),
        None => strokes_of(e, layer),
    };
    let bid = back_id(id);
    let b = list.iter().find(|x| x.id == bid)?;
    let p: Vec<(f32, f32)> = b.pts.chunks(6).map(|q| (q[0], q[1])).collect();
    run_depth(&p)
}

/// How far a path runs straight from its start before it turns (more than 10° off its first
/// step's way): the 3D depth its first run went back by.
pub fn run_depth(p: &[(f32, f32)]) -> Option<(f64, f64)> {
    if p.len() < 2 {
        return None;
    }
    let (x0, y0) = p[0];
    let way = (p[1].1 - y0).atan2(p[1].0 - x0);
    let mut end = p[1];
    for w in p.windows(2).skip(1) {
        let a = (w[1].1 - w[0].1).atan2(w[1].0 - w[0].0);
        let mut d = (a - way).abs();
        if d > std::f32::consts::PI {
            d = std::f32::consts::TAU - d;
        }
        if d > 10f32.to_radians() {
            break;
        }
        end = w[1];
    }
    Some(((end.0 - x0) as f64, (end.1 - y0) as f64))
}

pub fn reshape_live(e: &mut Engine, layer: u32, id: &str, shape: &g_shape::EditShape, back: Back) {
    // (a drawing that took long, a smudging brush's: the next waits as long again, so the
    // pen's moves never pile up behind it; the latest shape is the one drawn)
    let now = Instant::now();
    // (never more often than it can keep up: the pen's moves come every few ms, a big
    // shape takes longer than that to draw, and they'd pile up behind it)
    if let Some((at, cost)) = e.tools.lines.reshape_last
        && now.duration_since(at) < reshape_gap(cost)
    {
        e.tools.lines.reshape_wait = Some((layer, id.to_string(), shape.clone(), back));
        return;
    }
    e.tools.lines.reshape_wait = None;
    reshape_now(e, layer, id, shape, &back);
    e.tools.lines.reshape_last = Some((Instant::now(), now.elapsed()));
}

/// Edit Shape with a slow brush: a shape waiting is drawn once its time comes (the
/// engine's tick asks). Whether it drew.
pub fn reshape_catch_up(e: &mut Engine) -> bool {
    let _probe = krayumi_probe::span("lines.reshape_catch_up");
    let Some((at, cost)) = e.tools.lines.reshape_last else {
        return false;
    };
    if e.tools.lines.reshape_wait.is_none() || Instant::now().duration_since(at) < reshape_gap(cost)
    {
        return false;
    }
    let Some((layer, id, shape, back)) = e.tools.lines.reshape_wait.take() else {
        return false;
    };
    let t = Instant::now();
    reshape_now(e, layer, &id, &shape, &back);
    e.tools.lines.reshape_last = Some((Instant::now(), t.elapsed()));
    true
}

/// When a shape waiting (see [`reshape_catch_up`]) is due.
pub fn reshape_due(e: &Engine) -> Option<Instant> {
    let (at, cost) = e.tools.lines.reshape_last?;
    e.tools
        .lines
        .reshape_wait
        .as_ref()
        .map(|_| at + reshape_gap(cost))
}

/// How long after a drawing of the shape that took `cost` the next may be: as long again
/// (so half the time is the pen's and the screen's), at least a frame.
fn reshape_gap(cost: std::time::Duration) -> std::time::Duration {
    cost.max(std::time::Duration::from_millis(4))
}

/// The stroke `id` made `shape` at once (no waiting on the last drawing's cost).
pub fn reshape_now_once(
    e: &mut Engine,
    layer: u32,
    id: &str,
    shape: &g_shape::EditShape,
    back: Back,
) {
    e.tools.lines.reshape_wait = None;
    reshape_now(e, layer, id, shape, &back);
    e.tools.lines.reshape_last = Some((Instant::now(), std::time::Duration::ZERO));
}

fn reshape_now(e: &mut Engine, layer: u32, id: &str, shape: &g_shape::EditShape, back: &Back) {
    let list = match &e.tools.lines.live {
        Some(l) => l.shown.clone(),
        None => strokes_of(e, layer),
    };
    let pressure = g_shape::pressure(shape);
    let along = |path: &[(f32, f32)]| -> Vec<f32> {
        g_shape::resample(path, 3.0)
            .into_iter()
            .flat_map(|(px, py)| [px, py, pressure, 0.0, 0.0, 0.008])
            .collect()
    };
    // (the shape itself: with the pen as its stroke went, where that's known)
    let pen = e.tools.lines.shape_pen.clone();
    let front = |path: &[(f32, f32)]| -> Vec<f32> {
        match &pen {
            Some(al) => g_shape::along_outline(path, al, pressure)
                .into_iter()
                .flat_map(|(x, y, p, t, dt)| [x, y, p, t.0, t.1, dt as f32])
                .collect(),
            None => along(path),
        }
    };
    // a 3D form: the edges you'd see of it, the first drawn by the shape's own stroke, the
    // others by strokes after it (`<id>.3d`, `<id>.3d2`…), any it had before gone
    if shape.solid().is_some() {
        let lines = super::super::solid::paths(shape);
        let mut next: Vec<LineStroke> = Vec::with_capacity(list.len() + lines.len());
        for x in list {
            if is_back_of(&x.id, id) {
                continue;
            }
            if x.id != id {
                next.push(x);
                continue;
            }
            let mut n = x.clone();
            n.pts = lines.first().map(|l| along(l)).unwrap_or_default();
            n.shape = Some(shape.clone());
            let template = n.clone();
            next.push(n);
            for (k, l) in lines.iter().enumerate().skip(1) {
                let mut b = template.clone();
                b.id = if k == 1 {
                    back_id(id)
                } else {
                    format!("{}{k}", back_id(id))
                };
                b.pts = along(l);
                b.shape = None;
                b.link = None;
                b.clip = Vec::new();
                b.dabs = None;
                b.span = None;
                next.push(b);
            }
        }
        reshape_preview(e, layer, id, next);
        return;
    }
    // (made flat, or no 3D form: a 3D form's extra strokes go; its first, `<id>.3d`, as
    // `back` says)
    let bid = back_id(id);
    let list: Vec<LineStroke> = list
        .into_iter()
        .filter(|x| x.id == bid || !is_back_of(&x.id, id) || matches!(back, Back::Keep))
        .collect();
    let mut next: Vec<LineStroke> = Vec::with_capacity(list.len() + 1);
    let mut placed = false;
    for x in list {
        if x.id == bid {
            match back {
                Back::Keep => next.push(x),
                Back::Remove => {}
                Back::Set(path) if path.len() >= 2 => {
                    let mut b = x.clone();
                    b.pts = along(path);
                    next.push(b);
                    placed = true;
                }
                Back::Set(_) => {}
            }
            continue;
        }
        if x.id != id {
            next.push(x);
            continue;
        }
        let mut n = x.clone();
        n.pts = front(&g_shape::shape_path(shape));
        n.shape = Some(shape.clone());
        // (a 3D form's back, made new: the front's brush and colour, right after it)
        let fresh = match back {
            Back::Set(path) if path.len() >= 2 && !placed => {
                let mut b = n.clone();
                b.id = bid.clone();
                b.pts = along(path);
                b.shape = None;
                b.link = None;
                b.clip = Vec::new();
                b.dabs = None;
                b.span = None;
                Some(b)
            }
            _ => None,
        };
        next.push(n);
        if let Some(b) = fresh {
            next.push(b);
            placed = true;
        }
    }
    // (made new before the back came round in the list: the old one went)
    if placed {
        let mut seen = false;
        next.retain(|x| {
            if x.id != bid {
                return true;
            }
            let keep = !seen;
            seen = true;
            keep
        });
    }
    reshape_preview(e, layer, id, next);
}

/// Edit Shape's `next` shown live: moved or turned whole ([`LineTool::reshape_m`]), stroke
/// `id` and its 3D back are taken along as pixels if drawing them is slow (a heavy brush
/// drawn again at every move would hold the window up).
fn reshape_preview(e: &mut Engine, layer: u32, id: &str, next: Vec<LineStroke>) {
    let m = e.tools.lines.reshape_m;
    match (m, e.tools.lines.live.as_ref().map(|l| l.before.clone())) {
        (Some(m), Some(from)) => {
            let ids: HashSet<String> = from
                .iter()
                .filter(|x| x.id == id || is_back_of(&x.id, id))
                .map(|x| x.id.clone())
                .collect();
            preview(e, layer, next, Some((&ids, m, &from)));
        }
        _ => preview(e, layer, next, None),
    }
}

/// Edit Shape: the reshaped stroke kept, one undo step.
/// Strokes are being dragged or reshaped: what's on the layer changes with every move, and
/// counts once they're let go.
pub fn dragging(e: &Engine) -> bool {
    e.tools.lines.live.is_some()
}

pub fn reshape_end(e: &mut Engine) {
    finish(e);
}

/// Other paint landed on editable strokes' tiles (the painter's `take_tainted` runs:
/// drawing, count, x, y…): the strokes there (and the older ones under them) become plain
/// pixels, the others stay editable (the current app's `tainted`). Joins the last step.
pub fn bake_tainted(e: &mut Engine, runs: &[i32]) {
    for (d, keys) in parse_runs(runs) {
        let before = strokes_of_drawing(e, d);
        let start = g::strokes_on_keys(&before, &keys);
        if start.is_empty() {
            continue;
        }
        let Some((keep, baked)) = bake_some(e, d, &before, &start, &keys) else {
            continue;
        };
        let count = baked.len();
        let note = e.lines.edited(d, Some(before), keep);
        if note != 0 && e.painter.push_note(note) {
            e.painter.join_last_edits();
            e.lines.baked.insert(note, (d, count, true));
        }
    }
}

/// The painter's tainted runs (`take_tainted`): each drawing and its tiles.
fn parse_runs(runs: &[i32]) -> Vec<(u32, HashSet<(i32, i32)>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 1 < runs.len() {
        let d = runs[at] as u32;
        let n = runs[at + 1].max(0) as usize;
        let keys: HashSet<(i32, i32)> = runs[at + 2..(at + 2 + 2 * n).min(runs.len())]
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| (c[0], c[1]))
            .collect();
        at += 2 + 2 * n;
        out.push((d, keys));
    }
    out
}

/// The layer showing drawing `d` (the active one if none does).
fn layer_showing(e: &Engine, d: u32) -> u32 {
    e.painter
        .layers()
        .iter()
        .map(|l| l.id)
        .find(|&id| e.painter.layer_drawing(id) == d)
        .unwrap_or(e.painter.active_layer())
}

/// Strokes `start` of drawing `d` (and those the plan takes with them) made plain pixels in
/// its base: the strokes still editable and those baked; None if none were.
fn bake_some(
    e: &mut Engine,
    d: u32,
    before: &[LineStroke],
    start: &[usize],
    keys: &HashSet<(i32, i32)>,
) -> Option<(Vec<LineStroke>, Vec<LineStroke>)> {
    let layer = layer_showing(e, d);
    // (a stroke that smudged paint now gone can't be replayed as it was)
    let (keep, baked, replay, drop) = g::bake_plan(before, start, |s| {
        brush_for(s).is_some() && !(s.smudge && g::stroke_tiles(s).iter().any(|t| keys.contains(t)))
    });
    if baked.is_empty() {
        return None;
    }
    if !replay.is_empty() {
        let all: Vec<i32> = replay.iter().chain(&drop).copied().collect();
        if e.painter.base_begin(d, layer, &all) {
            replay_into(&mut e.painter, &baked, &all, &mut e.tex_ids);
            e.painter.lines_commit();
        }
    }
    if !drop.is_empty() {
        e.painter.base_drop(d, &drop);
    }
    Some((keep, baked))
}

// ---- strokes following a transform ----

/// The editable strokes a move, scale, turn or flip of `layer` takes along (their ids):
/// every one, or with a selection those wholly inside it. None: the layer's strokes
/// aren't kept editable (a vector layer's go their own way), or there are none.
pub fn strokes_following(e: &mut Engine, layer: u32) -> Option<HashSet<String>> {
    if is_line_layer(e, layer) {
        return None;
    }
    let d = e.painter.layer_drawing(layer);
    if d == 0 || !e.lines.plain.contains(&d) || e.lines.tainted.contains(&d) {
        return None;
    }
    let list = strokes_of_drawing(e, d);
    if list.is_empty() {
        return None;
    }
    let (w, h) = (e.painter.width() as i64, e.painter.height() as i64);
    let sel = e
        .painter
        .has_selection()
        .then(|| e.painter.selection_mask())
        .filter(|m| m.len() == (w * h) as usize);
    let inside = |st: &LineStroke| {
        let Some(m) = &sel else { return true };
        st.pts.chunks(krayumi_together::lines::STRIDE).all(|p| {
            let (x, y) = (p[0].round() as i64, p[1].round() as i64);
            x >= 0 && y >= 0 && x < w && y < h && m[(y * w + x) as usize] > 0
        })
    };
    let ids: HashSet<String> = list
        .iter()
        .filter(|s| inside(s))
        .map(|s| s.id.clone())
        .collect();
    (!ids.is_empty()).then_some(ids)
}

/// A move, scale, turn or flip by `m` was just kept on `layer` (the painter kept what it
/// did: `xf_*`): the strokes `follow` move along and stay editable, drawn again where they
/// land over the pixels that were under them, moved the same way; others it changed
/// become plain pixels. All in the transform's undo step.
pub fn follow_transform(e: &mut Engine, layer: u32, m: g::Affine, follow: &HashSet<String>) {
    let d = e.painter.layer_drawing(layer);
    let runs = parse_runs(&e.painter.take_tainted());
    // other drawings the transform painted on: as any paint does
    let mut keys = HashSet::new();
    let mut others = Vec::new();
    for (rd, k) in runs {
        if rd == d {
            keys.extend(k);
        } else {
            others.push(rd as i32);
            others.push(k.len() as i32);
            for (x, y) in k {
                others.extend([x, y]);
            }
        }
    }
    if !others.is_empty() {
        bake_tainted(e, &others);
    }
    if d == 0 || e.painter.xf_drawing() != d {
        // (nothing kept to follow: the strokes it painted on become plain pixels)
        let mut back = vec![d as i32, keys.len() as i32];
        for (x, y) in &keys {
            back.extend([*x, *y]);
        }
        bake_tainted(e, &back);
        e.painter.xf_forget();
        return;
    }
    let before = strokes_of_drawing(e, d);
    // strokes the transform changed but didn't move whole: plain pixels
    let start: Vec<usize> = g::strokes_on_keys(&before, &keys)
        .into_iter()
        .filter(|&i| !follow.contains(&before[i].id))
        .collect();
    let (keep, baked) = if start.is_empty() {
        (before.clone(), Vec::new())
    } else {
        bake_some(e, d, &before, &start, &keys).unwrap_or((before.clone(), Vec::new()))
    };
    let (w, h) = (e.painter.width(), e.painter.height());
    let moving: Vec<&LineStroke> = keep.iter().filter(|s| follow.contains(&s.id)).collect();
    let after: Vec<LineStroke> = if moving.is_empty() {
        keep.clone()
    } else {
        // the layer as it was without its editable strokes (but those just baked)…
        if e.painter.xf_without_begin() {
            let all: Vec<i32> = g::tiles_of(&baked.iter().map(g::bounds).collect::<Vec<_>>(), w, h);
            replay_into(&mut e.painter, &baked, &all, &mut e.tex_ids);
            e.painter.lines_commit();
        }
        // …moved as the transform moved it: under the strokes where they land
        let after: Vec<LineStroke> = keep
            .iter()
            .map(|s| {
                if follow.contains(&s.id) {
                    g::transform(s, m)
                } else {
                    s.clone()
                }
            })
            .collect();
        let moved: Vec<g::Box4> = after
            .iter()
            .filter(|s| follow.contains(&s.id))
            .map(g::bounds)
            .collect();
        let tiles = g::smudge_area(&after, g::tiles_of(&moved, w, h), w, h);
        e.painter.xf_base(&tiles);
        if !tiles.is_empty() && e.painter.lines_begin(layer, &tiles) {
            replay_into(&mut e.painter, &after, &tiles, &mut e.tex_ids);
            e.painter.lines_commit();
            if e.painter.lines_push() {
                e.painter.join_last_edits();
            }
        }
        after
    };
    e.painter.xf_forget();
    if after == before {
        return;
    }
    let count = baked.len();
    let note = e.lines.edited(d, Some(before), after);
    if note != 0 && e.painter.push_note(note) {
        e.painter.join_last_edits();
        if count > 0 {
            e.lines.baked.insert(note, (d, count, true));
        }
    }
}

/// The canvas's size as a redraw's tiles are bounded by it ([`g::tiles_of`]): a
/// sketchbook's page has no edges (0 × 0), its painter's own small canvas isn't the page.
fn edges(e: &Engine) -> (u32, u32) {
    if e.painter.unbounded() {
        (0, 0)
    } else {
        (e.painter.width(), e.painter.height())
    }
}

/// A drawing's editable strokes, as they are now.
pub(crate) fn strokes_of_drawing(e: &mut Engine, d: u32) -> Vec<LineStroke> {
    if let Some(l) = e.lines.store.get(&d) {
        return l.clone();
    }
    let mut v = super::super::files::file_strokes(e, d);
    v.extend(e.lines.done(d).into_iter().cloned());
    v
}

/// Every tile of the drawing `layer` shows drawn again from its strokes, over its base
/// (Redraw at a higher resolution: the strokes are already at the new size). One undo step
/// of its own; false (nothing changed) if the layer can't be redrawn (locked, busy).
pub fn redraw_whole(e: &mut Engine, layer: u32) -> bool {
    let d = e.painter.layer_drawing(layer);
    if d == 0 {
        return false;
    }
    let list = strokes_of_drawing(e, d);
    if list.is_empty() {
        return false;
    }
    let boxes: Vec<g::Box4> = list.iter().map(g::bounds).collect();
    if !redraw(e, layer, &list, &boxes) {
        e.painter.lines_cancel();
        return false;
    }
    e.painter.lines_push()
}

/// The tiles under `boxes` drawn again from `list` (not a step until `record`).
fn redraw(e: &mut Engine, layer: u32, list: &[LineStroke], boxes: &[g::Box4]) -> bool {
    let (w, h) = edges(e);
    let mut tiles = g::smudge_area(list, g::tiles_of(boxes, w, h), w, h);
    if tiles.is_empty() {
        // (nothing on the canvas changes: one tile, so the step still exists)
        tiles = vec![0, 0];
    }
    if !e.painter.lines_begin(layer, &tiles) {
        return false;
    }
    // (on the GPU where it can: the strokes wait for the commit)
    let gpu = e.gpu_redraw();
    if gpu.is_some() {
        e.painter.lines_gpu();
    }
    replay(e, list, &tiles);
    match gpu {
        Some(mut g) => e.painter.lines_commit_gpu(&mut g),
        None => e.painter.lines_commit(),
    }
}

/// The line edits pending become one undo step, the strokes' change with it.
fn record(e: &mut Engine, layer: u32, after: Vec<LineStroke>) -> bool {
    if !e.painter.lines_push() {
        return false;
    }
    let d = e.painter.layer_drawing(layer);
    let before = e.lines.store.get(&d).cloned();
    let note = e.lines.edited(d, before, after);
    if e.painter.push_note(note) {
        e.painter.join_last_edits();
    }
    true
}

/// Where `a` and `b` differ (strokes compared by id and contents).
fn changed(a: &[LineStroke], b: &[LineStroke]) -> Vec<g::Box4> {
    let ia: std::collections::HashMap<&str, &LineStroke> =
        a.iter().map(|s| (s.id.as_str(), s)).collect();
    let ib: std::collections::HashMap<&str, &LineStroke> =
        b.iter().map(|s| (s.id.as_str(), s)).collect();
    let gone = a.iter().filter(|s| ib.get(s.id.as_str()) != Some(s));
    let new = b.iter().filter(|s| ia.get(s.id.as_str()) != Some(s));
    gone.chain(new).map(g::bounds).collect()
}

/// One edit, one undo step: the strokes of `layer` become `next`.
pub fn edit(e: &mut Engine, layer: u32, next: Vec<LineStroke>) -> bool {
    if e.tools.lines.live.is_some() {
        return false;
    }
    let before = strokes_of(e, layer);
    let boxes = changed(&before, &next);
    if boxes.is_empty() {
        return false;
    }
    if !redraw(e, layer, &next, &boxes) {
        e.painter.lines_cancel();
        return false;
    }
    record(e, layer, next)
}

/// Shows `next` live (a drag). `lift`: it's `from` with `ids` under one matrix `m`; if
/// drawing them is slow they're lifted and slide as pixels from then on.
fn preview(
    e: &mut Engine,
    layer: u32,
    next: Vec<LineStroke>,
    lift: Option<(&HashSet<String>, g::Affine, &[LineStroke])>,
) {
    if e.tools.lines.live.is_none() {
        let now = strokes_of(e, layer);
        e.tools.lines.live = Some(Live {
            layer,
            before: now.clone(),
            shown: now,
            lifted: false,
        });
    }
    if e.tools.lines.live.as_ref().is_some_and(|l| l.lifted) {
        // (lifted: they slide on the screen, nothing is drawn)
        if let Some((_, m, _)) = lift {
            e.float_move(m);
            if let Some(l) = e.tools.lines.live.as_mut() {
                l.shown = next;
            }
        }
        return;
    }
    // (many strokes under one matrix, or smudging ones (each redraw smudges everything
    // under it again: seconds with a big brush): lifted straight away, not drawn moved first)
    if let Some((ids, m, from)) = lift
        && (ids.len() >= LIFT_COUNT || from.iter().any(|s| s.smudge && ids.contains(&s.id)))
    {
        lift_strokes(e, layer, ids, m, from);
        if let Some(l) = e.tools.lines.live.as_mut()
            && l.lifted
        {
            l.shown = next;
            return;
        }
    }
    let shown = e
        .tools
        .lines
        .live
        .as_ref()
        .map(|l| l.shown.clone())
        .unwrap_or_default();
    let boxes = changed(&shown, &next);
    if boxes.is_empty() {
        return;
    }
    let t0 = Instant::now();
    if !redraw(e, layer, &next, &boxes) {
        return;
    }
    if let Some(l) = e.tools.lines.live.as_mut() {
        l.shown = next;
    }
    if let Some((ids, m, from)) = lift
        && t0.elapsed() > e.slide_after
    {
        lift_strokes(e, layer, ids, m, from);
    }
}

/// The strokes a slow drag moves lifted: the layer drawn again without them, they go to
/// the engine as pixels (where they started) to slide under the drag's matrix.
fn lift_strokes(
    e: &mut Engine,
    layer: u32,
    ids: &HashSet<String>,
    m: g::Affine,
    from: &[LineStroke],
) {
    let moving: Vec<LineStroke> = from
        .iter()
        .filter(|s| ids.contains(&s.id))
        .cloned()
        .collect();
    if moving.is_empty() || moving.iter().any(|s| s.erase) {
        return;
    }
    // smudging strokes pick up the paint under them, so drawn alone they'd look wrong: their
    // picture is the layer with them less the layer without them (exactly as they show)
    if moving.iter().any(|s| s.smudge) {
        lift_from_layer(e, layer, ids, m);
        return;
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    let tiles = g::tiles_of(&moving.iter().map(g::bounds).collect::<Vec<_>>(), w, h);
    let Some(live) = e.tools.lines.live.clone() else {
        return;
    };
    let now: Vec<g::Box4> = live
        .shown
        .iter()
        .filter(|s| ids.contains(&s.id))
        .map(g::bounds)
        .collect();
    let rest: Vec<LineStroke> = live
        .shown
        .iter()
        .filter(|s| !ids.contains(&s.id))
        .cloned()
        .collect();
    if tiles.is_empty() || !redraw(e, layer, &rest, &now) {
        return;
    }
    // their pixels, drawn once on a painter of their own, slid as one picture on the screen
    // (the Transform tool's way: a move costs nothing but the screen)
    let mut p = brush::Painter::new(w, h);
    let id = p.layers()[0].id;
    p.set_lines_silent(id, true);
    if p.lines_begin(id, &tiles) {
        let gpu = e.gpu_redraw();
        if gpu.is_some() {
            p.lines_gpu();
        }
        replay_into(&mut p, &moving, &tiles, &mut Default::default());
        let done = match gpu {
            Some(mut g) => p.lines_commit_gpu(&mut g),
            None => p.lines_commit(),
        };
        if done {
            let px = p.layer_rgba(id);
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
            for (i, c) in px.as_chunks::<4>().0.iter().enumerate() {
                if c[3] > 0 {
                    let (x, y) = (i as u32 % w, i as u32 / w);
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
            if x0 <= x1 {
                let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
                let mut crop = Vec::with_capacity((cw * ch * 4) as usize);
                for y in y0..=y1 {
                    let i = ((y * w + x0) * 4) as usize;
                    crop.extend_from_slice(&px[i..i + (cw * 4) as usize]);
                }
                e.float_pixels(crop, cw, ch, (x0 as f32, y0 as f32));
                e.float_move(m);
                if let Some(l) = e.tools.lines.live.as_mut() {
                    l.lifted = true;
                }
                return;
            }
        }
    }
    // (couldn't: the strokes back where they're shown)
    redraw(e, layer, &live.shown, &now);
}

/// [`lift_strokes`] for smudging strokes: the layer's pixels where they are, kept, then the
/// layer drawn again without them; what changed is their picture, slid under the drag.
fn lift_from_layer(e: &mut Engine, layer: u32, ids: &HashSet<String>, m: g::Affine) {
    let Some(live) = e.tools.lines.live.clone() else {
        return;
    };
    let (w, h) = (e.painter.width(), e.painter.height());
    let now: Vec<g::Box4> = live
        .shown
        .iter()
        .filter(|s| ids.contains(&s.id))
        .map(g::bounds)
        .collect();
    let rest: Vec<LineStroke> = live
        .shown
        .iter()
        .filter(|s| !ids.contains(&s.id))
        .cloned()
        .collect();
    // (their box, on the canvas)
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for b in &now {
        (x0, y0, x1, y1) = (x0.min(b[0]), y0.min(b[1]), x1.max(b[2]), y1.max(b[3]));
    }
    let x0 = (x0.floor().max(0.0) as u32).min(w);
    let y0 = (y0.floor().max(0.0) as u32).min(h);
    let x1 = (x1.ceil().max(0.0) as u32).min(w);
    let y1 = (y1.ceil().max(0.0) as u32).min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let crop = |px: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
        for y in y0..y1 {
            let i = ((y * w + x0) * 4) as usize;
            out.extend_from_slice(&px[i..i + ((x1 - x0) * 4) as usize]);
        }
        out
    };
    e.painter.flush();
    let with = crop(&e.painter.layer_rgba(layer));
    if !redraw(e, layer, &rest, &now) {
        return;
    }
    e.painter.flush();
    let without = crop(&e.painter.layer_rgba(layer));
    // their picture: where the layer differs, the pixel as it was with them
    let mut pic = with;
    let mut any = false;
    for (a, b) in pic
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(without.as_chunks::<4>().0)
    {
        if a == b {
            a.copy_from_slice(&[0, 0, 0, 0]);
        } else {
            any = true;
        }
    }
    if !any {
        redraw(e, layer, &live.shown, &now);
        return;
    }
    e.float_pixels(pic, x1 - x0, y1 - y0, (x0 as f32, y0 as f32));
    e.float_move(m);
    if let Some(l) = e.tools.lines.live.as_mut() {
        l.lifted = true;
    }
}

/// `next` shown live on `layer` (Line weight's choices as they change); [`keep_live`]
/// makes it one undo step, [`cancel`] drops it.
pub fn show_live(e: &mut Engine, layer: u32, next: Vec<LineStroke>) {
    preview(e, layer, next, None);
}

/// The change shown live becomes one undo step.
pub fn keep_live(e: &mut Engine) {
    finish(e);
}

/// The live change becomes one undo step (none if nothing changed).
fn finish(e: &mut Engine) {
    // (Edit Shape with a slow brush: where the handle let go, drawn if it was waiting)
    if let Some((layer, id, shape, back)) = e.tools.lines.reshape_wait.take() {
        reshape_now(e, layer, &id, &shape, &back);
    }
    e.tools.lines.reshape_last = None;
    e.tools.lines.reshape_m = None;
    let Some(live) = e.tools.lines.live.take() else {
        return;
    };
    if live.shown == live.before {
        // (picked up and let go where it was: the layer as it was, and what floated for
        // the drag goes, or it stays on the screen as a copy of the strokes)
        if live.lifted {
            e.float = None;
        }
        e.painter.lines_cancel();
        return;
    }
    if live.lifted {
        // the lifted strokes, drawn exactly where they landed (the layer has them off)
        e.float = None;
        let boxes = changed(&live.before, &live.shown);
        if !redraw(e, live.layer, &live.shown, &boxes) {
            e.painter.lines_cancel();
            return;
        }
    }
    record(e, live.layer, live.shown);
}

/// A live change dropped: the layer as it was.
pub fn cancel(e: &mut Engine, s: &mut State) {
    e.tools.lines.drag = None;
    e.tools.lines.reshape_wait = None;
    e.tools.lines.reshape_last = None;
    e.tools.lines.reshape_m = None;
    s.tooling.line_marquee = None;
    e.tools.lines.pending = None;
    if e.tools.lines.live.take().is_some_and(|l| l.lifted) {
        e.float = None;
    }
    e.painter.lines_cancel();
}

// ---- the selection ----

/// The picked strokes as they are now (the live ones while dragging).
pub fn selected(e: &mut Engine, s: &State) -> Vec<LineStroke> {
    let Some(sel) = &s.tooling.line_sel else {
        return Vec::new();
    };
    let ids: HashSet<&str> = sel.ids.iter().map(String::as_str).collect();
    let list = match &e.tools.lines.live {
        Some(l) => l.shown.clone(),
        None => strokes_of(e, sel.layer),
    };
    list.into_iter()
        .filter(|x| ids.contains(x.id.as_str()))
        .collect()
}

/// The box round the picked paths.
pub fn sel_box(e: &mut Engine, s: &State) -> Option<g::Box4> {
    g::path_box(&selected(e, s))
}

/// The selection's handles: 4 corners (scale), then the turn handle.
pub fn transform_handles(b: g::Box4, zoom: f32) -> [g::Pt; 5] {
    let pad = 8.0 / zoom;
    let [x0, y0, x1, y1] = [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad];
    [
        (x0, y0),
        (x1, y0),
        (x1, y1),
        (x0, y1),
        ((x0 + x1) / 2.0, y0 - 24.0 / zoom),
    ]
}

/// The one picked stroke's draggable points (a snapped shape: its handles, its corners or
/// ends and axes, with no point indices).
pub fn point_handles(e: &mut Engine, s: &State) -> Option<(String, Vec<usize>, Vec<g::Pt>)> {
    let sel = selected(e, s);
    let [one] = sel.as_slice() else { return None };
    if let Some(shape) = &one.shape {
        return Some((
            one.id.clone(),
            Vec::new(),
            super::super::solid::handles(shape),
        ));
    }
    let hs = g::handles(one, 24);
    let pts = hs
        .iter()
        .map(|&i| (one.pts[i * 6], one.pts[i * 6 + 1]))
        .collect();
    Some((one.id.clone(), hs, pts))
}

/// The picked strokes stay picked while they're there (after undo, another frame).
pub fn keep_selection(e: &mut Engine, s: &mut State) {
    let Some(sel) = s.tooling.line_sel.clone() else {
        return;
    };
    if e.tools.lines.live.is_some() || e.tools.lines.drag.is_some() {
        return;
    }
    let d = e.painter.layer_drawing(sel.layer);
    if d == 0 || !editable(e, sel.layer) {
        s.tooling.line_sel = None;
        return;
    }
    let here: HashSet<String> = strokes_of(e, sel.layer)
        .into_iter()
        .filter(|x| !x.erase)
        .map(|x| x.id)
        .collect();
    let ids: Vec<String> = sel
        .ids
        .iter()
        .filter(|i| here.contains(*i))
        .cloned()
        .collect();
    s.tooling.line_sel = (!ids.is_empty()).then_some(LineSel {
        layer: sel.layer,
        drawing: d,
        ids,
    });
}

fn select(s: &mut State, layer: u32, drawing: u32, ids: Vec<String>) {
    s.tooling.line_sel = (!ids.is_empty()).then_some(LineSel {
        layer,
        drawing,
        ids,
    });
}

// ---- the Vector select tool ----

/// A press of the Vector select tool at (x, y) (document px). Shift adds or takes away.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, at: g::Pt) {
    let _probe = krayumi_probe::span("lines.pointer");
    // the line width brush: drags thicken or thin the strokes instead of picking
    if s.tooling.line_width != super::super::line_fix::Width::Pick {
        super::super::line_fix::width(e, s, phase, at);
        return;
    }
    let layer = e.painter.active_layer();
    let zoom = s.view.zoom.max(1e-3);
    let shift = s.tooling.shift;
    match phase {
        Phase::Down => {
            if e.tools.lines.live.is_some() {
                cancel(e, s);
            }
            // (a vector layer's strokes, or a layer's newest ones kept editable)
            if !editable(e, layer) {
                s.project.note = "Vector select picks editable strokes: a vector layer's, or a \
                                  layer's newest (Settings › Editable strokes)."
                    .into();
                return;
            }
            let d = e.painter.layer_drawing(layer);
            let list = strokes_of(e, layer);
            let mut ids: HashSet<String> = match &s.tooling.line_sel {
                Some(sel) if sel.layer == layer => sel.ids.iter().cloned().collect(),
                _ => HashSet::new(),
            };
            let near = |p: g::Pt| (p.0 - at.0).hypot(p.1 - at.1) <= 12.0 / zoom;
            if !ids.is_empty() && !shift {
                // (one stroke's own points first: a straight line's ends sit on the box's
                // corners)
                if let Some((id, hs, pts)) = point_handles(e, s)
                    && let Some(h) = pts.iter().position(|p| near(*p))
                {
                    if let Some(shape) = list
                        .iter()
                        .find(|x| x.id == id)
                        .and_then(|x| x.shape.clone())
                    {
                        let depth = back_depth(e, layer, &id);
                        e.tools.lines.drag = Some(LineDrag::Shape {
                            id,
                            h,
                            shape,
                            depth,
                        });
                        return;
                    }
                    let before = g::detach(&list, &ids, false);
                    e.tools.lines.drag = Some(LineDrag::Point {
                        id,
                        hs,
                        h,
                        start: at,
                        before,
                    });
                    return;
                }
                if let Some(b) = sel_box(e, s) {
                    let th = transform_handles(b, zoom);
                    let picked = list.clone();
                    if near(th[4]) {
                        let c = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
                        e.tools.lines.drag = Some(LineDrag::Rotate {
                            start: at,
                            c,
                            before: g::detach(&picked, &ids, false),
                            ids,
                        });
                        return;
                    }
                    if let Some(k) = th[..4].iter().position(|p| near(*p)) {
                        e.tools.lines.drag = Some(LineDrag::Scale {
                            corner: k,
                            b,
                            before: g::detach(&picked, &ids, false),
                            ids,
                        });
                        return;
                    }
                }
                if let Some((id, hs, pts)) = point_handles(e, s)
                    && let Some(h) = pts.iter().position(|p| near(*p))
                {
                    // (a snapped shape: its handle reshapes it)
                    if let Some(shape) = list
                        .iter()
                        .find(|x| x.id == id)
                        .and_then(|x| x.shape.clone())
                    {
                        let depth = back_depth(e, layer, &id);
                        e.tools.lines.drag = Some(LineDrag::Shape {
                            id,
                            h,
                            shape,
                            depth,
                        });
                        return;
                    }
                    let before = g::detach(&list, &ids, false);
                    e.tools.lines.drag = Some(LineDrag::Point {
                        id,
                        hs,
                        h,
                        start: at,
                        before,
                    });
                    return;
                }
            }
            if let Some(i) = g::hit_test(&list, at.0, at.1, SEL_TOL / zoom) {
                let id = list[i].id.clone();
                if shift {
                    if !ids.remove(&id) {
                        ids.insert(id);
                    }
                    let mut v: Vec<String> = list
                        .iter()
                        .filter(|x| ids.contains(&x.id))
                        .map(|x| x.id.clone())
                        .collect();
                    v.dedup();
                    select(s, layer, d, v);
                    return;
                }
                if !ids.contains(&id) {
                    ids = [id.clone()].into();
                    select(s, layer, d, vec![id]);
                }
                let before = g::detach(&list, &ids, false);
                e.tools.lines.drag = Some(LineDrag::Move {
                    start: at,
                    before,
                    ids,
                });
                return;
            }
            // inside the selection's box: it moves
            if !shift
                && !ids.is_empty()
                && let Some(b) = sel_box(e, s)
                && at.0 >= b[0]
                && at.0 <= b[2]
                && at.1 >= b[1]
                && at.1 <= b[3]
            {
                let before = g::detach(&list, &ids, false);
                e.tools.lines.drag = Some(LineDrag::Move {
                    start: at,
                    before,
                    ids,
                });
                return;
            }
            if !shift {
                s.tooling.line_sel = None;
            }
            e.tools.lines.drag = Some(LineDrag::Box {
                start: at,
                add: shift,
            });
            s.tooling.line_marquee = Some([at.0, at.1, at.0, at.1]);
        }
        Phase::Move => {
            if e.tools.lines.drag.is_some() {
                e.tools.lines.pending = Some((at, shift));
            }
        }
        Phase::Up => {
            // (the last move first)
            if let Some((p, sh)) = e.tools.lines.pending.take() {
                moved(e, s, layer, p, sh);
            }
            let Some(d) = e.tools.lines.drag.take() else {
                return;
            };
            if let LineDrag::Box { add, .. } = d {
                let Some(m) = s.tooling.line_marquee.take() else {
                    return;
                };
                let b = [
                    m[0].min(m[2]),
                    m[1].min(m[3]),
                    m[0].max(m[2]),
                    m[1].max(m[3]),
                ];
                if b[2] - b[0] < 1.0 && b[3] - b[1] < 1.0 {
                    // (a tap that picked nothing says why, never nothing at all, #1124)
                    if !add {
                        s.project.note = missed_note(e, layer, (m[0], m[1]));
                    }
                    return;
                }
                let list = strokes_of(e, layer);
                let mut ids: Vec<String> = match (&s.tooling.line_sel, add) {
                    (Some(sel), true) if sel.layer == layer => sel.ids.clone(),
                    _ => Vec::new(),
                };
                for i in g::in_box(&list, b) {
                    if !ids.contains(&list[i].id) {
                        ids.push(list[i].id.clone());
                    }
                }
                let dr = e.painter.layer_drawing(layer);
                select(s, layer, dr, ids);
                return;
            }
            finish(e);
            keep_selection(e, s);
            publish(e, s);
        }
    }
}

fn moved(e: &mut Engine, s: &mut State, layer: u32, at: g::Pt, shift: bool) {
    let Some(d) = e.tools.lines.drag.clone() else {
        return;
    };
    let map = |before: &[LineStroke], ids: &HashSet<String>, m: g::Affine| -> Vec<LineStroke> {
        before
            .iter()
            .map(|x| {
                if ids.contains(&x.id) {
                    g::transform(x, m)
                } else {
                    x.clone()
                }
            })
            .collect()
    };
    match d {
        LineDrag::Box { start, .. } => {
            s.tooling.line_marquee = Some([start.0, start.1, at.0, at.1]);
        }
        LineDrag::Move { start, before, ids } => {
            let (mut dx, mut dy) = (at.0 - start.0, at.1 - start.1);
            if shift {
                // in 15° steps (across, down, 45° among them)
                let a = dy.atan2(dx);
                let step = super::SNAP_DEG.to_radians();
                let k = (a / step).round() * step;
                let len = dx.hypot(dy) * (a - k).cos();
                (dx, dy) = (k.cos() * len, k.sin() * len);
            }
            let m = [1.0, 0.0, 0.0, 1.0, dx, dy];
            let next = map(&before, &ids, m);
            preview(e, layer, next, Some((&ids, m, &before)));
        }
        LineDrag::Scale {
            corner,
            b,
            before,
            ids,
        } => {
            // the corner opposite stays put
            let (fx, gx) = if corner == 1 || corner == 2 {
                (b[0], b[2])
            } else {
                (b[2], b[0])
            };
            let (fy, gy) = if corner >= 2 {
                (b[1], b[3])
            } else {
                (b[3], b[1])
            };
            let nz = |v: f32| if v == 0.0 { 1.0 } else { v };
            let (mut sx, mut sy) = ((at.0 - fx) / nz(gx - fx), (at.1 - fy) / nz(gy - fy));
            // (a flat box, a straight line across or down: the way it has no size follows
            // the way it has, not the pointer's distance from it, which flung it far)
            if (gy - fy).abs() < 1e-3 && (gx - fx).abs() >= 1e-3 {
                sy = sx;
            } else if (gx - fx).abs() < 1e-3 && (gy - fy).abs() >= 1e-3 {
                sx = sy;
            }
            if shift || !sx.is_finite() || !sy.is_finite() {
                let k = sx.abs().max(sy.abs());
                let sg = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
                (sx, sy) = (sg(sx) * k, sg(sy) * k);
            }
            let tiny = |v: f32| {
                if v.abs() < 0.02 {
                    if v < 0.0 { -0.02 } else { 0.02 }
                } else {
                    v
                }
            };
            (sx, sy) = (tiny(sx), tiny(sy));
            let m = [sx, 0.0, 0.0, sy, fx - fx * sx, fy - fy * sy];
            let next = map(&before, &ids, m);
            preview(e, layer, next, Some((&ids, m, &before)));
        }
        LineDrag::Rotate {
            start,
            c,
            before,
            ids,
        } => {
            let a0 = (start.1 - c.1).atan2(start.0 - c.0);
            let mut a = (at.1 - c.1).atan2(at.0 - c.0) - a0;
            if shift {
                let st = std::f32::consts::PI / 12.0;
                a = (a / st).round() * st;
            }
            let m = g::rotate_about(a, c.0, c.1);
            let next = map(&before, &ids, m);
            preview(e, layer, next, Some((&ids, m, &before)));
        }
        LineDrag::Point {
            id,
            hs,
            h,
            start,
            before,
        } => {
            let (dx, dy) = (at.0 - start.0, at.1 - start.1);
            let next = before
                .iter()
                .map(|x| {
                    if x.id == id {
                        g::drag_handle(x, &hs, h, dx, dy)
                    } else {
                        x.clone()
                    }
                })
                .collect();
            preview(e, layer, next, None);
        }
        LineDrag::Shape {
            id,
            h,
            shape,
            depth,
        } => {
            // (a 3D form's: its handles on its face, its depth last; drawn from it whole)
            let next = super::super::solid::move_handle(&shape, h, at, shift);
            // (an older 3D form's back, kept with no turn: follows its front, as deep)
            let back = match depth {
                Some(d) if next.solid().is_none() => Back::Set(g_shape::solid_back(&next, d)),
                _ => Back::Keep,
            };
            reshape_live(e, layer, &id, &next, back);
            e.tools.lines.drag = Some(LineDrag::Shape {
                id,
                h,
                shape: next,
                depth,
            });
        }
    }
}

/// Whether (x, y) (document px) is on the picked strokes: a handle, a point, inside their
/// box or on one of them (the current app's `onSelection`).
pub fn on_selection(e: &mut Engine, s: &State, at: g::Pt) -> bool {
    if s.tooling.line_sel.is_none() {
        return false;
    }
    let zoom = s.view.zoom.max(1e-3);
    let near = |p: &g::Pt| (p.0 - at.0).hypot(p.1 - at.1) <= 12.0 / zoom;
    if let Some(b) = sel_box(e, s) {
        if transform_handles(b, zoom).iter().any(near) {
            return true;
        }
        if at.0 >= b[0] && at.0 <= b[2] && at.1 >= b[1] && at.1 <= b[3] {
            return true;
        }
    }
    if point_handles(e, s).is_some_and(|(_, _, pts)| pts.iter().any(near)) {
        return true;
    }
    g::hit_test(&selected(e, s), at.0, at.1, SEL_TOL / zoom).is_some()
}

// ---- the actions ----

/// The picked strokes and their layer, when there are some and nothing is live.
fn picked(e: &Engine, s: &State) -> Option<(u32, HashSet<String>)> {
    let sel = s.tooling.line_sel.as_ref()?;
    (e.tools.lines.live.is_none()).then(|| (sel.layer, sel.ids.iter().cloned().collect()))
}

/// The line actions (`Lines: …`). Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Lines: ") else {
        return false;
    };
    // the eraser's mode on a vector layer ("Lines: eraser cut"), Smudge's bend on or off
    if let Some(m) = rest.strip_prefix("eraser ") {
        if let Some(k) = LineErase::ALL
            .iter()
            .find(|x| x.name().eq_ignore_ascii_case(m) || (m == "mark" && **x == LineErase::Mark))
        {
            s.tooling.line_erase = *k;
        }
        return true;
    }
    if let Some(on) = rest.strip_prefix("bend ") {
        s.tooling.line_bend = on == "on";
        return true;
    }
    // the correction sliders shown live, kept; the width brush's mode ("Lines: width thicker")
    if name == super::super::line_fix::FIX {
        super::super::line_fix::fix(e, s);
        return true;
    }
    // (with the sliders' values: "Lines: fix <smooth> <simplify> <taper>", 0 to 1 each)
    if let Some(v) = rest.strip_prefix("fix ")
        && let [a, b, c] = v
            .split(' ')
            .filter_map(|x| x.parse::<f32>().ok())
            .collect::<Vec<_>>()[..]
    {
        let f = &mut s.tooling.line_fix;
        (f.smooth, f.simplify, f.taper) = (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0), c.clamp(0.0, 1.0));
        super::super::line_fix::fix(e, s);
        return true;
    }
    if name == super::super::line_fix::FIX_KEEP {
        super::super::line_fix::keep(e, s);
        return true;
    }
    if let Some(m) = rest.strip_prefix("width ") {
        if let Some(k) = super::super::line_fix::Width::ALL
            .iter()
            .find(|x| x.name().eq_ignore_ascii_case(m))
        {
            s.tooling.line_width = *k;
        }
        return true;
    }
    match rest {
        "delete" => {
            if let Some((layer, ids)) = picked(e, s) {
                let next: Vec<LineStroke> = strokes_of(e, layer)
                    .into_iter()
                    .filter(|x| !ids.contains(&x.id))
                    .collect();
                s.tooling.line_sel = None;
                edit(e, layer, next);
            }
        }
        "deselect" => s.tooling.line_sel = None,
        "copy" => {
            if let Some((layer, ids)) = picked(e, s) {
                let list = g::detach(&strokes_of(e, layer), &ids, false);
                e.tools.lines.copied = list
                    .into_iter()
                    .filter(|x| ids.contains(&x.id) && !x.erase)
                    .collect();
            }
        }
        "cut" => {
            apply(e, s, "Lines: copy");
            apply(e, s, "Lines: delete");
        }
        "paste" => paste(e, s),
        r if r.starts_with("nudge ") => {
            let v: Vec<f32> = r[6..].split(' ').filter_map(|x| x.parse().ok()).collect();
            if let ([dx, dy], Some((layer, ids))) = (v.as_slice(), picked(e, s)) {
                let list = g::detach(&strokes_of(e, layer), &ids, false);
                let m = [1.0, 0.0, 0.0, 1.0, *dx, *dy];
                let next = list
                    .iter()
                    .map(|x| {
                        if ids.contains(&x.id) {
                            g::transform(x, m)
                        } else {
                            x.clone()
                        }
                    })
                    .collect();
                edit(e, layer, next);
            }
        }
        _ => return false,
    }
    true
}

/// The strokes copied, pasted onto the active vector layer where they came from (a little
/// further on each time copies are there), one step, then picked.
fn paste(e: &mut Engine, s: &mut State) {
    let layer = e.painter.active_layer();
    let copied = e.tools.lines.copied.clone();
    if copied.is_empty() || !is_line_layer(e, layer) {
        return;
    }
    let list = strokes_of(e, layer);
    let step = g::paste_offset(&list, &copied, 12.0);
    let copies = g::paste_copies(&copied, step, step);
    let mut next = list;
    next.extend(copies.iter().cloned());
    if edit(e, layer, next) {
        let d = e.painter.layer_drawing(layer);
        select(s, layer, d, copies.into_iter().map(|x| x.id).collect());
    }
}

/// Each frame: the colour, size, opacity or brush chosen changed while strokes are picked
/// with the Vector select tool: they take it (a slider dragged: one step); picked strokes
/// that went (undo, another frame) drop out.
pub fn tick(e: &mut Engine, s: &mut State) {
    if let Some(d) = e.tools.lines.did.take() {
        crate::shell::tour::did(s, d);
    }
    let _probe = krayumi_probe::span("lines.tick");
    // a bend left behind (another tool, Bend off, or the layer's strokes changed under it:
    // an undo): let go, nothing changed
    if let Some(b) = e.tools.lines.bend.as_ref() {
        let stale = s.tool != crate::state::Tool::Smudge
            || !s.tooling.line_bend
            || e.painter.undo_depth() != b.depth
            || e.painter.layer_drawing(b.layer) != b.drawing;
        if stale {
            e.tools.lines.bend = None;
            s.tooling.line_view = None;
        }
    }
    // another tool picked (not Vector select): the strokes picked are let go, as the current
    // app's (a stroke picked with the Brush would otherwise be dragged by the Eraser's press)
    let was = e.tools.lines.tool_was.replace(s.tool);
    if was.is_some_and(|t| t != s.tool)
        && s.tool != crate::state::Tool::Lines
        && !e.grabbed
        && e.tools.lines.drag.is_none()
    {
        e.tools.lines.picked = false;
        s.tooling.line_sel = None;
        s.tooling.line_view = None;
    }
    // a drag's latest point, once a frame
    if let Some((p, sh)) = e.tools.lines.pending.take() {
        let layer = e.painter.active_layer();
        moved(e, s, layer, p, sh);
        publish(e, s);
    }
    let size = super::paint_scale(s);
    let now = (s.colour, size, super::stroke_opacity(s), s.brush_id.clone());
    let was = e.tools.lines.style.replace(now.clone());
    if s.tooling.line_sel.is_some() {
        keep_selection(e, s);
    }
    publish(e, s);
    let Some(was) = was else { return };
    if was == now || s.tool != crate::state::Tool::Lines {
        return;
    }
    let Some((layer, ids)) = picked(e, s) else {
        return;
    };
    let rgb = now.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let hex = super::super::lines::hex([rgb[0], rgb[1], rgb[2]]);
    let brush = super::super::brush_by_id(&now.3);
    let mut any = false;
    let next: Vec<LineStroke> = strokes_of(e, layer)
        .into_iter()
        .map(|x| {
            if !ids.contains(&x.id) {
                return x;
            }
            let mut n = x.clone();
            if now.0 != was.0 {
                n.color = hex.clone();
            }
            if (now.1 - was.1).abs() > 1e-6 {
                n.size = now.1 as f64;
            }
            if (now.2 - was.2).abs() > 1e-6 {
                n.opacity = now.2 as f64;
            }
            if now.3 != was.3 {
                restyle_brush_with(&mut n, &now.3, brush.as_ref());
            }
            if now.1 != was.1 || now.3 != was.3 {
                n.radius = (super::super::brushes::diameter(&n.brush, n.size as f32) / 2.0) as f64;
            }
            any |= n != x;
            n
        })
        .collect();
    if !any {
        return;
    }
    let join = e
        .tools
        .lines
        .restyled
        .is_some_and(|t| t.elapsed().as_millis() < 900);
    if edit(e, layer, next) {
        if join {
            e.painter.join_last_edits();
        }
        e.tools.lines.restyled = Some(Instant::now());
    }
}

/// A stroke given the brush `id` (its reach, smudge and texture with it; its size kept).
pub fn restyle_brush(n: &mut LineStroke, id: &str) {
    let b = super::super::brush_by_id(id);
    restyle_brush_with(n, id, b.as_ref());
    n.radius = (super::super::brushes::diameter(&n.brush, n.size as f32) / 2.0) as f64;
}

fn restyle_brush_with(n: &mut LineStroke, id: &str, brush: Option<&hokusai::Brush>) {
    n.brush = id.to_string();
    n.texture = super::super::brushes::texture(id).for_line();
    n.reach = None;
    n.smudge = false;
    if let Some(b) = brush {
        let r = (brush::paint_reach(b) * 100.0).round() / 100.0;
        if r > 2.5 {
            n.reach = Some(r as f64);
        }
        n.smudge = brush::smudge_reach(b) > 0.0;
    }
}

// ---- Smudge bending a vector layer's strokes ----

/// Points no farther apart than this (canvas px) where a bend reaches: a long straight
/// piece bends smoothly, not as one hinge.
fn bend_spacing(reach: f32) -> f32 {
    (reach / 4.0).clamp(1.0, 12.0)
}

/// More points on a stroke where they're far apart (pressure and the rest of each point
/// in between, straight); a cut piece made a stroke of its own first.
fn resampled(s: &LineStroke, most: f32) -> LineStroke {
    let s = g::own_stroke(s);
    let n = g::point_count(&s);
    if n < 2 {
        return s;
    }
    let p = &s.pts;
    let mut out = Vec::with_capacity(p.len());
    for i in 0..n - 1 {
        let (a, b) = (&p[i * 6..i * 6 + 6], &p[(i + 1) * 6..(i + 1) * 6 + 6]);
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        let k = (d / most).ceil().max(1.0) as usize;
        for j in 0..k {
            let t = j as f32 / k as f32;
            out.extend((0..6).map(|c| a[c] + (b[c] - a[c]) * t));
        }
    }
    out.extend_from_slice(&p[(n - 1) * 6..n * 6]);
    let mut r = s.clone();
    r.pts = out;
    r.shape = None;
    r
}

/// Smudge on a vector layer with Bend on: the pen pushes the strokes' points near it the way
/// it moves (the nearer, the more), as Liquify pushes pixels. While it moves, only the bent
/// strokes' paths show (thin, as picked strokes do: a heavy brush never repaints at every
/// move); let go, the layer is drawn again once, one undo step. Whether it took the pen.
pub fn bend(e: &mut Engine, s: &mut State, phase: Phase, at: g::Pt) -> bool {
    match phase {
        Phase::Down => {
            let layer = e.painter.active_layer();
            if !is_line_layer(e, layer) {
                return false;
            }
            let was = strokes_of(e, layer);
            let reach = (s.brush_px() / 2.0).max(4.0) * 2.0;
            e.tools.lines.bend = Some(Bend {
                layer,
                drawing: e.painter.layer_drawing(layer),
                depth: e.painter.undo_depth(),
                now: was.clone(),
                bent: vec![false; was.len()],
                was,
                reach,
                at,
            });
            true
        }
        Phase::Move => {
            let Some(b) = e.tools.lines.bend.as_mut() else {
                return false;
            };
            let (dx, dy) = (at.0 - b.at.0, at.1 - b.at.1);
            if dx == 0.0 && dy == 0.0 {
                return true;
            }
            let (from, r) = (b.at, b.reach);
            b.at = at;
            let near = [from.0 - r, from.1 - r, from.0 + r, from.1 + r];
            for i in 0..b.now.len() {
                if b.now[i].erase || !g::touches(g::bounds(&b.now[i]), near) {
                    continue;
                }
                if !b.bent[i] {
                    // (first bent: as a stroke of its own, its points close enough)
                    b.now[i] = resampled(&b.now[i], bend_spacing(r));
                    b.bent[i] = true;
                }
                let st = &mut b.now[i];
                // (a smooth fall-off: all the way at the pen, nothing at its reach; the
                // erase marks that clip it bent with it, so its holes stay where they were on it)
                let push = |pts: &mut [f32]| {
                    for p in pts.chunks_mut(6) {
                        let d = (p[0] - from.0).hypot(p[1] - from.1);
                        if d < r {
                            let w = (1.0 - (d / r).powi(2)).powi(2);
                            p[0] += dx * w;
                            p[1] += dy * w;
                        }
                    }
                };
                push(&mut st.pts);
                for c in st.clip.iter_mut() {
                    push(&mut c.pts);
                }
            }
            show_bend(e, s);
            true
        }
        Phase::Up => {
            let Some(b) = e.tools.lines.bend.take() else {
                return false;
            };
            s.tooling.line_view = None;
            if !b.bent.iter().any(|x| *x) {
                return true;
            }
            let mut boxes: Vec<g::Box4> = Vec::new();
            for (i, on) in b.bent.iter().enumerate() {
                if *on {
                    boxes.push(g::bounds(&b.was[i]));
                    boxes.push(g::bounds(&b.now[i]));
                }
            }
            if redraw(e, b.layer, &b.now, &boxes) && e.painter.lines_push() {
                let d = e.painter.layer_drawing(b.layer);
                let before = e.lines.store.get(&d).cloned();
                let note = e.lines.edited(d, before, b.now);
                if e.painter.push_note(note) {
                    e.painter.join_last_edits();
                }
                crate::shell::tour::did(s, "lines:bent");
            } else {
                e.painter.lines_cancel();
            }
            true
        }
    }
}

/// The strokes being bent, shown as paths over the canvas.
fn show_bend(e: &Engine, s: &mut State) {
    let Some(b) = e.tools.lines.bend.as_ref() else {
        return;
    };
    let paths = b
        .now
        .iter()
        .zip(&b.bent)
        .filter(|(_, on)| **on)
        .map(|(x, _)| x.pts.chunks(6).map(|p| (p[0], p[1])).collect())
        .collect();
    s.tooling.line_view = Some(LineView {
        paths,
        b: None,
        points: Vec::new(),
    });
}

// ---- the eraser on a vector layer ----

/// What the eraser does on a vector layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineErase {
    /// kept as an erase mark over the strokes it reached (they stay whole underneath)
    #[default]
    Mark,
    /// the strokes it crosses cut where it passed: the pieces each a stroke of its own
    Cut,
    /// every stroke it touched taken out
    Whole,
}

impl LineErase {
    pub const ALL: [LineErase; 3] = [LineErase::Mark, LineErase::Cut, LineErase::Whole];
    pub fn name(self) -> &'static str {
        match self {
            LineErase::Mark => "Erase",
            LineErase::Cut => "Cut",
            LineErase::Whole => "Whole lines",
        }
    }
}

/// The eraser's stroke `mark` cuts the strokes of `layer` it crosses: each one's dabs under
/// the eraser are left out and the runs between them become strokes of their own (new ids,
/// the same points, pressure and seed: drawn again, a piece is exactly the dabs it had).
/// A smudging stroke can't be cut so: the eraser stays as a mark over it. One undo step.
fn cut(e: &mut Engine, layer: u32, mark: LineStroke, list: Vec<LineStroke>) -> bool {
    let pieces_of = |e: &Engine, s: &LineStroke| -> Option<Vec<LineStroke>> {
        if s.erase || s.smudge || !g::mark_reaches(&mark, s) {
            return None;
        }
        let b = brush_for(s)?;
        let dabs = e.painter.lines_dabs(&b, s.seed, &s.pts);
        let n = dabs.len() / 4;
        if n == 0 {
            return None;
        }
        let (lo, hi) = s
            .dabs
            .map_or((0, n), |(a, z)| (a as usize, (z as usize).min(n)));
        let r = mark.radius as f32;
        let m = &mark.pts;
        let mp = g::point_count(&mark);
        // (a dab under the eraser: its middle within the eraser's reach of its path)
        // (only the eraser's segments near the stroke are looked at)
        let sb = g::bounds(s);
        let segs: Vec<(g::Pt, g::Pt)> = (0..mp)
            .map(|i| {
                let a = (m[i * 6], m[i * 6 + 1]);
                let b = if i + 1 < mp {
                    (m[(i + 1) * 6], m[(i + 1) * 6 + 1])
                } else {
                    a
                };
                (a, b)
            })
            .filter(|(a, b)| {
                g::touches(
                    [
                        a.0.min(b.0) - r,
                        a.1.min(b.1) - r,
                        a.0.max(b.0) + r,
                        a.1.max(b.1) + r,
                    ],
                    sb,
                )
            })
            .collect();
        let under = |x: f32, y: f32, dr: f32| {
            let reach = r + dr * 0.25;
            segs.iter()
                .any(|(a, b)| g::seg_dist(x, y, a.0, a.1, b.0, b.1) <= reach)
        };
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut start: Option<usize> = None;
        let mut any = false;
        for i in lo..hi {
            let d = &dabs[i * 4..i * 4 + 4];
            if under(d[1], d[2], d[3]) {
                any = true;
                if let Some(a) = start.take() {
                    runs.push((a, i));
                }
            } else if start.is_none() {
                start = Some(i);
            }
        }
        if let Some(a) = start {
            runs.push((a, hi));
        }
        if !any {
            return None;
        }
        // (pieces of a dab or two are crumbs: left out)
        Some(
            runs.into_iter()
                .filter(|(a, z)| z - a >= 3)
                .map(|(a, z)| {
                    let mut p = s.clone();
                    p.id = g::new_id();
                    p.dabs = Some((a as u32, z as u32));
                    // (the points it shows: those that painted its dabs, for picking it)
                    // (a brush trails behind the pen: a dab can lie a few points back
                    // from the one that painted it)
                    let from = (dabs[a * 4] as u32).saturating_sub(3);
                    let to = dabs[(z - 1) * 4] as u32 + 1;
                    p.span = Some((from, to.max(from + 1)));
                    p.shape = None;
                    p
                })
                .collect(),
        )
    };
    let mut next: Vec<LineStroke> = Vec::with_capacity(list.len() + 4);
    let mut boxes: Vec<g::Box4> = Vec::new();
    let mut cuts = 0;
    for s in &list {
        match pieces_of(e, s) {
            Some(pieces) => {
                cuts += 1;
                boxes.push(g::bounds(s));
                next.extend(pieces);
            }
            None => next.push(s.clone()),
        }
    }
    // (a smudging stroke it reached keeps the eraser as a mark over it)
    if list
        .iter()
        .any(|x| x.smudge && !x.erase && g::mark_reaches(&mark, x))
    {
        next.push(mark.clone());
    }
    if cuts == 0 && next.len() == list.len() {
        // (it only grazed them: its own pixels taken back, the layer its strokes again)
        if list.iter().any(|x| !x.erase && g::mark_reaches(&mark, x))
            && redraw(e, layer, &list, &[g::bounds(&mark)])
            && e.painter.lines_push()
        {
            e.painter.join_last_edits();
        } else {
            e.painter.lines_cancel();
        }
        return false;
    }
    boxes.push(g::bounds(&mark));
    if redraw(e, layer, &next, &boxes) && e.painter.lines_push() {
        e.painter.join_last_edits();
        let d = e.painter.layer_drawing(layer);
        let before = e.lines.store.get(&d).cloned();
        let note = e.lines.edited(d, before, next);
        if e.painter.push_note(note) {
            e.painter.join_last_edits();
        }
        cuts > 0
    } else {
        e.painter.lines_cancel();
        false
    }
}

/// The eraser's stroke just ended on a vector layer (`mark`: it, as a stroke with `erase`
/// set; the painter's step has its pixels): Whole lines takes every stroke it touched out
/// (drawn again without them); Normal keeps it as an erase mark over them (redrawn, they
/// give exactly the pixels it left). One undo step with the stroke's.
pub fn erased(e: &mut Engine, layer: u32, mark: LineStroke, mode: LineErase) {
    let list = strokes_of(e, layer);
    if mode == LineErase::Cut {
        if cut(e, layer, mark, list) {
            // (for the practice: said at the next tick)
            e.tools.lines.did = Some("lines:cut");
        }
        return;
    }
    if mode == LineErase::Whole {
        let mut gone: HashSet<usize> = HashSet::new();
        let p = &mark.pts;
        let r = mark.radius as f32;
        for i in 0..g::point_count(&mark) {
            let a = (p[i * 6], p[i * 6 + 1]);
            let b = if i + 1 < g::point_count(&mark) {
                (p[(i + 1) * 6], p[(i + 1) * 6 + 1])
            } else {
                a
            };
            gone.extend(g::erase_whole(&list, a, b, r));
        }
        // (the eraser's own pixels undone: the strokes it didn't take come back whole)
        let next: Vec<LineStroke> = list
            .iter()
            .enumerate()
            .filter(|(i, _)| !gone.contains(i))
            .map(|(_, x)| x.clone())
            .collect();
        let mut boxes: Vec<g::Box4> = gone.iter().map(|&i| g::bounds(&list[i])).collect();
        boxes.push(g::bounds(&mark));
        if redraw(e, layer, &next, &boxes) && e.painter.lines_push() {
            e.painter.join_last_edits();
            let d = e.painter.layer_drawing(layer);
            let before = e.lines.store.get(&d).cloned();
            let note = e.lines.edited(d, before, next);
            if e.painter.push_note(note) {
                e.painter.join_last_edits();
            }
        } else {
            e.painter.lines_cancel();
        }
        return;
    }
    // Normal: kept as a mark when it reached a stroke
    if !list.iter().any(|x| !x.erase && g::mark_reaches(&mark, x)) {
        return;
    }
    let d = e.painter.layer_drawing(layer);
    let before = e.lines.store.get(&d).cloned();
    let mut next = list;
    next.push(mark);
    let note = e.lines.edited(d, before, next);
    if e.painter.push_note(note) {
        e.painter.join_last_edits();
    }
}

/// How many pixels of `layer` come out otherwise when all its strokes are drawn again by the
/// painter (0: the layer is exactly its strokes).
#[cfg(test)]
pub fn redraw_diff(e: &mut Engine, layer: u32) -> u32 {
    let list = strokes_of(e, layer);
    let (w, h) = edges(e);
    let boxes: Vec<g::Box4> = list.iter().map(g::bounds).collect();
    let tiles = g::tiles_of(&boxes, w, h);
    if !e.painter.lines_begin(layer, &tiles) {
        return u32::MAX;
    }
    replay(e, &list, &tiles);
    e.painter.lines_diff()
}
