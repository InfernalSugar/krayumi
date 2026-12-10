//! Fill layers in the app: the fill's settings as the window sets them ([`FillSet`]), as
//! the file keeps them (FORMAT.md, "Fill layers") and as the engine draws them
//! ([`brush::fill::Fill`]); and the window's ticks ([`tick`]): a new fill layer when it
//! opens for one, the layer redrawn live as the settings change, kept (one undo step) or
//! put back when it closes.
//!
//! Speed lines and focus lines (S20-T06) are fills too ([`brush::speed_lines`]): on the
//! canvas, the active one's handles ([`handles`]) are dragged to move them ([`pointer`]),
//! the lines drawn again live and kept as one undo step when let go.

use brush::fill::Fill;
use brush::gradient::{Ramp, Shape};
use brush::speed_lines::{SpeedKind, SpeedLines};
use brush::style::PatternKind;
use serde_json::{Value, json};

use super::files::load::{colour_hex, hex_colour};
use super::{Engine, Phase};
use crate::state::State;

/// What a fill is, as the window's tabs show them.
pub const KINDS: [&str; 5] = [
    "Colour",
    "Gradient",
    "Pattern",
    "Speed lines",
    "Focus lines",
];
/// The kinds that are lines ([`KINDS`]).
pub const SPEED: usize = 3;
pub const FOCUS: usize = 4;
/// The action that sets the active speed or focus lines layer to a description (FORMAT.md,
/// "Fill layers"), or adds a layer with them when the active layer isn't one; one undo
/// step.
pub const LINES_OP: &str = "Speed lines: ";
/// The patterns, as the window shows them.
pub const PATTERNS: [(PatternKind, &str); 4] = [
    (PatternKind::Dots, "Dots"),
    (PatternKind::Stripes, "Stripes"),
    (PatternKind::Checks, "Checks"),
    (PatternKind::Grid, "Grid"),
];

/// A fill's settings, every kind's kept while another is picked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FillSet {
    /// 0 colour, 1 gradient, 2 pattern ([`KINDS`])
    pub kind: usize,
    /// the colour; a gradient's first colour; the pattern's colour
    pub colour: [f32; 3],
    /// a gradient's last colour
    pub to: [f32; 3],
    /// a gradient's own stops (the gradient editor's; None: `colour` to `to`)
    pub ramp: Option<Ramp>,
    /// degrees, 0 = left to right, 90 = bottom to top
    pub angle: f32,
    pub shape: Shape,
    /// a gradient dithered (no banding)
    pub dither: bool,
    pub pattern: PatternKind,
    /// a pattern's cell, px
    pub scale: f32,
    /// a pattern's back colour (None: see-through)
    pub back: Option<[f32; 3]>,
    /// speed or focus lines' settings (their colour is `colour`, their kind `kind`'s)
    pub lines: SpeedLines,
}

impl Default for FillSet {
    fn default() -> Self {
        FillSet {
            kind: 0,
            colour: [1.0; 3],
            to: [0.0; 3],
            ramp: None,
            angle: 0.0,
            shape: Shape::Linear,
            dither: true,
            pattern: PatternKind::Dots,
            scale: 24.0,
            back: None,
            lines: SpeedLines::default(),
        }
    }
}

fn hex3(c: [f32; 3]) -> String {
    colour_hex([c[0], c[1], c[2], 1.0])
}

fn colour_of(v: &Value, key: &str) -> Option<[f32; 3]> {
    let c = hex_colour(v.get(key)?.as_str()?)?;
    Some([c[0], c[1], c[2]])
}

/// A number as the file keeps it: to a hundredth.
fn hundredth(v: f32) -> f64 {
    (v as f64 * 100.0).round() / 100.0
}

/// Lines' settings as the file keeps them (in range, numbers to a hundredth): what's drawn
/// is always this, so the lines drawn now and those drawn again from the file are the same.
fn kept(l: SpeedLines) -> SpeedLines {
    let r = |v: f32| hundredth(v) as f32;
    let l = l.checked();
    SpeedLines {
        width: r(l.width),
        taper: r(l.taper),
        length_jitter: r(l.length_jitter),
        angle: r(l.angle),
        spacing_jitter: r(l.spacing_jitter),
        centre: l.centre.map(r),
        rx: r(l.rx),
        ry: r(l.ry),
        turn: r(l.turn),
        angle_jitter: r(l.angle_jitter),
        edge: r(l.edge),
        ..l
    }
    .checked()
}

/// Whether a fill's description is speed or focus lines (without reading all of it: the
/// app's own description names its kind so).
pub fn is_lines(spec: &str) -> bool {
    spec.contains(r#""kind":"speed""#) || spec.contains(r#""kind":"focus""#)
}

/// A seed for new lines, from the clock (it's kept, so the lines stay as they came out).
pub fn new_seed() -> u32 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    ((t ^ (t >> 32)) as u32).max(1)
}

/// The seed after `seed` (New lines: the same settings, other lines).
pub fn next_seed(seed: u32) -> u32 {
    seed.wrapping_mul(747_796_405)
        .wrapping_add(2_891_336_453)
        .max(1)
}

impl FillSet {
    /// Settings starting from the colour painted with.
    pub fn with_colour(c: [f32; 3]) -> Self {
        FillSet {
            colour: c,
            ..Default::default()
        }
    }

    /// The file's description (FORMAT.md, "Fill layers").
    pub fn spec(&self) -> String {
        let v = match self.kind {
            1 => {
                // (from, to and radial too: what older versions read)
                let r = self.gradient();
                let ends = (
                    r.colours()[0].colour,
                    r.colours()[r.colours().len() - 1].colour,
                );
                let mut v = json!({
                    "kind": "gradient",
                    "from": hex3(ends.0),
                    "to": hex3(ends.1),
                    "angle": self.angle.round().rem_euclid(360.0),
                    "radial": self.shape == Shape::Radial,
                    "shape": self.shape.id(),
                });
                if self.dither {
                    v["dither"] = json!(true);
                }
                if let Some(r) = &self.ramp {
                    let g = super::gradients::to_json(r);
                    v["stops"] = g["stops"].clone();
                    v["alphas"] = g["alphas"].clone();
                }
                v
            }
            2 => json!({
                "kind": "pattern",
                "pattern": self.pattern.as_str(),
                "scale": self.scale.round().clamp(2.0, 400.0),
                "colour": hex3(self.colour),
                "back": self.back.map(hex3),
            }),
            SPEED => {
                let l = kept(self.lines);
                json!({
                    "kind": "speed",
                    "colour": hex3(self.colour),
                    "seed": l.seed,
                    "count": l.count,
                    "width": hundredth(l.width),
                    "taper": hundredth(l.taper),
                    "length": hundredth(l.length_jitter),
                    "angle": hundredth(l.angle),
                    "spacing": hundredth(l.spacing_jitter),
                })
            }
            FOCUS => {
                let l = kept(self.lines);
                json!({
                    "kind": "focus",
                    "colour": hex3(self.colour),
                    "seed": l.seed,
                    "count": l.count,
                    "width": hundredth(l.width),
                    "taper": hundredth(l.taper),
                    "length": hundredth(l.length_jitter),
                    "x": hundredth(l.centre[0]),
                    "y": hundredth(l.centre[1]),
                    "rx": hundredth(l.rx),
                    "ry": hundredth(l.ry),
                    "turn": hundredth(l.turn),
                    "jitter": hundredth(l.angle_jitter),
                    "filled": l.filled,
                    "edge": hundredth(l.edge),
                })
            }
            _ => json!({ "kind": "colour", "colour": hex3(self.colour) }),
        };
        v.to_string()
    }

    /// Read a description (None: not a fill's). Missing settings take their defaults.
    pub fn parse(spec: &str) -> Option<FillSet> {
        let v: Value = serde_json::from_str(spec).ok()?;
        let d = FillSet::default();
        let kind = match v.get("kind")?.as_str()? {
            "colour" => 0,
            "gradient" => 1,
            "pattern" => 2,
            "speed" => SPEED,
            "focus" => FOCUS,
            _ => return None,
        };
        let num = |k: &str| v.get(k).and_then(Value::as_f64).map(|n| n as f32);
        let l = SpeedLines::default();
        let int = |k: &str, or: u32| {
            v.get(k)
                .and_then(Value::as_u64)
                .map_or(or, |n| n.min(u32::MAX as u64) as u32)
        };
        let lines = SpeedLines {
            kind: if kind == SPEED {
                SpeedKind::Parallel
            } else {
                SpeedKind::Focus
            },
            seed: int("seed", l.seed),
            count: int("count", l.count),
            width: num("width").unwrap_or(l.width),
            taper: num("taper").unwrap_or(l.taper),
            length_jitter: num("length").unwrap_or(l.length_jitter),
            angle: num("angle").unwrap_or(l.angle),
            spacing_jitter: num("spacing").unwrap_or(l.spacing_jitter),
            centre: [
                num("x").unwrap_or(l.centre[0]),
                num("y").unwrap_or(l.centre[1]),
            ],
            rx: num("rx").unwrap_or(l.rx),
            ry: num("ry").unwrap_or(l.ry),
            turn: num("turn").unwrap_or(l.turn),
            angle_jitter: num("jitter").unwrap_or(l.angle_jitter),
            filled: v.get("filled").and_then(Value::as_bool).unwrap_or(true),
            edge: num("edge").unwrap_or(l.edge),
        }
        .checked();
        let colour = if kind == 1 {
            colour_of(&v, "from")
        } else {
            colour_of(&v, "colour")
        };
        Some(FillSet {
            kind,
            colour: colour.unwrap_or(d.colour),
            to: colour_of(&v, "to").unwrap_or(d.to),
            angle: num("angle")
                .filter(|a| a.is_finite())
                .map_or(d.angle, |a| a.rem_euclid(360.0)),
            ramp: v.get("stops").and(super::gradients::from_json(&v)),
            shape: v
                .get("shape")
                .and_then(Value::as_str)
                .and_then(Shape::from_id)
                .unwrap_or(if v.get("radial").and_then(Value::as_bool) == Some(true) {
                    Shape::Radial
                } else {
                    Shape::Linear
                }),
            // (gradients made before dithering: as they were)
            dither: if kind == 1 {
                v.get("dither").and_then(Value::as_bool).unwrap_or(false)
            } else {
                d.dither
            },
            pattern: v
                .get("pattern")
                .and_then(Value::as_str)
                .and_then(|p| PATTERNS.iter().find(|(k, _)| k.as_str() == p))
                .map_or(d.pattern, |(k, _)| *k),
            scale: num("scale")
                .filter(|s| s.is_finite())
                .map_or(d.scale, |s| s.clamp(2.0, 400.0)),
            back: colour_of(&v, "back"),
            lines,
        })
    }

    /// New speed lines (`kind` [`SPEED`]) or focus lines ([`FOCUS`]) in colour `c` over a
    /// `w`×`h` canvas (focus lines round its middle), with a new seed.
    pub fn new_lines(kind: usize, c: [f32; 3], w: f32, h: f32) -> Self {
        let mut set = FillSet::with_colour(c);
        set.set_kind(kind, w, h);
        set.lines.seed = new_seed();
        set
    }

    /// Picks kind `kind` (the window's tabs). Lines picked for the first time are placed on
    /// a `w`×`h` canvas: focus lines round its middle, sized to it.
    pub fn set_kind(&mut self, kind: usize, w: f32, h: f32) {
        let was_lines = self.lines_kind();
        if (kind == SPEED || kind == FOCUS) && !was_lines {
            let l = &mut self.lines;
            let side = w.min(h).max(1.0);
            l.centre = [w / 2.0, h / 2.0];
            l.rx = side * 0.28;
            l.ry = side * 0.2;
            l.width = (side / 80.0).clamp(2.0, 60.0);
            l.edge = (side / 500.0).clamp(1.0, 6.0);
            l.count = if kind == SPEED { 60 } else { 120 };
        } else if kind == SPEED && self.kind == FOCUS {
            self.lines.count = 60;
        } else if kind == FOCUS && self.kind == SPEED {
            self.lines.count = 120;
        }
        self.kind = kind;
        self.lines.kind = if kind == SPEED {
            SpeedKind::Parallel
        } else {
            SpeedKind::Focus
        };
    }

    /// A gradient's colours: its own stops, or `colour` to `to`.
    pub fn gradient(&self) -> Ramp {
        self.ramp
            .unwrap_or_else(|| Ramp::two(self.colour, 1.0, self.to, 1.0))
    }

    /// Whether it's speed or focus lines.
    pub fn lines_kind(&self) -> bool {
        self.kind == SPEED || self.kind == FOCUS
    }

    /// The settings as a canvas change moves them: points through `point`, sizes by
    /// `stretch` (x, y). (Lines are drawn again over the new canvas, at its size.)
    pub fn moved(&self, point: impl Fn(f32, f32) -> (f32, f32), stretch: (f32, f32)) -> FillSet {
        let mut m = *self;
        if self.lines_kind() {
            let l = &mut m.lines;
            let (x, y) = point(l.centre[0], l.centre[1]);
            l.centre = [x, y];
            l.rx *= stretch.0;
            l.ry *= stretch.1;
            let k = (stretch.0 * stretch.1).sqrt();
            l.width *= k;
            l.edge *= k;
            *l = l.checked();
        }
        m
    }

    /// What the engine draws.
    pub fn fill(&self) -> Fill {
        match self.kind {
            1 => Fill::Gradient {
                ramp: self.gradient(),
                angle: self.angle,
                shape: self.shape,
                dither: self.dither,
            },
            2 => Fill::Pattern {
                kind: self.pattern,
                scale: self.scale,
                colour: self.colour,
                back: self.back,
            },
            // (as the file keeps them: the settings the kind has, and its colour, as kept)
            SPEED | FOCUS => {
                let l = kept(self.lines);
                let d = SpeedLines::default();
                let lines = if self.kind == SPEED {
                    SpeedLines {
                        kind: SpeedKind::Parallel,
                        centre: d.centre,
                        rx: d.rx,
                        ry: d.ry,
                        turn: d.turn,
                        angle_jitter: d.angle_jitter,
                        filled: d.filled,
                        edge: d.edge,
                        ..l
                    }
                } else {
                    SpeedLines {
                        kind: SpeedKind::Focus,
                        angle: d.angle,
                        spacing_jitter: d.spacing_jitter,
                        ..l
                    }
                };
                Fill::Lines {
                    lines,
                    colour: hex_colour(&hex3(self.colour))
                        .map_or(self.colour, |c| [c[0], c[1], c[2]]),
                }
            }
            _ => Fill::Colour(self.colour),
        }
    }
}

/// A handle on speed or focus lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// focus lines: the centre (the empty ellipse moves with it)
    Centre,
    /// focus lines: the ellipse's own x: its size that way, and its turn
    Rx,
    /// focus lines: the ellipse's own y: its size that way
    Ry,
    /// speed lines: their direction, out from the canvas's middle
    Angle,
}

/// The lines' handles on a `w`×`h` canvas (canvas px; the direction's `arm` px out).
pub fn handles(set: &FillSet, w: f32, h: f32, arm: f32) -> Vec<(Handle, [f32; 2])> {
    let l = set.lines.checked();
    match set.kind {
        FOCUS => {
            let (ex, ey) = l.axes();
            let c = l.centre;
            // (the size handles first: on a small ellipse they're near its centre)
            vec![
                (Handle::Rx, [c[0] + ex[0] * l.rx, c[1] + ex[1] * l.rx]),
                (Handle::Ry, [c[0] + ey[0] * l.ry, c[1] + ey[1] * l.ry]),
                (Handle::Centre, c),
            ]
        }
        SPEED => {
            let a = l.angle.to_radians();
            vec![(
                Handle::Angle,
                [w / 2.0 + a.cos() * arm, h / 2.0 - a.sin() * arm],
            )]
        }
        _ => Vec::new(),
    }
}

/// How far out speed lines' direction handle is (canvas px) at zoom `zoom`.
pub fn arm(w: f32, h: f32, zoom: f32) -> f32 {
    (w.min(h) * 0.3).max(40.0 / zoom.max(1e-3))
}

/// The settings with `handle` dragged to `to` on a `w`×`h` canvas.
pub fn dragged(set: &FillSet, handle: Handle, to: [f32; 2], w: f32, h: f32) -> FillSet {
    let mut m = *set;
    let l = &mut m.lines;
    let (vx, vy) = (to[0] - l.centre[0], to[1] - l.centre[1]);
    match handle {
        Handle::Centre => l.centre = to,
        Handle::Rx => {
            l.turn = (-vy).atan2(vx).to_degrees().rem_euclid(360.0);
            l.rx = vx.hypot(vy).max(1.0);
        }
        Handle::Ry => {
            let (_, ey) = l.axes();
            l.ry = (vx * ey[0] + vy * ey[1]).abs().max(1.0);
        }
        Handle::Angle => {
            let (dx, dy) = (to[0] - w / 2.0, to[1] - h / 2.0);
            if dx.hypot(dy) > 1e-3 {
                l.angle = (-dy).atan2(dx).to_degrees().rem_euclid(360.0);
            }
        }
    }
    *l = l.checked();
    m
}

/// Speed or focus lines' handle being dragged, and the active layer's lines as last read.
#[derive(Debug, Default)]
pub struct LinesEdit {
    /// the layer, the handle, the settings as the drag began, and how far the handle was
    /// from the press (it keeps that far, so a press without a move changes nothing)
    drag: Option<(u32, Handle, FillSet, [f32; 2])>,
    /// what the handles were last read from: the layer, its description, and whether they
    /// could be dragged
    seen: (u32, String, bool),
}

/// The active layer's speed or focus lines, if they can be changed now (not locked or
/// hidden, the fill window not open): `(id, settings)`.
fn active_lines(e: &Engine, s: &State) -> Option<(u32, FillSet)> {
    let id = e.painter.active_layer();
    let l = e.painter.layers().iter().find(|l| l.id == id)?;
    if s.dialogs.fill.open || l.props.locked || !l.props.visible || !is_lines(&l.props.fill) {
        return None;
    }
    let set = FillSet::parse(&l.props.fill)?;
    set.lines_kind().then_some((id, set))
}

/// A press on the active speed or focus lines' handle drags it (whatever the tool): the
/// lines are drawn again as it moves and kept as one undo step when it's let go. Whether
/// the pointer was the handles'.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, at: (f32, f32)) -> bool {
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    match phase {
        Phase::Down => {
            let Some((id, set)) = active_lines(e, s) else {
                return false;
            };
            let z = s.view.zoom.max(1e-3);
            let reach = super::tools::HANDLE_REACH / z;
            let hit = handles(&set, w, h, arm(w, h, z))
                .into_iter()
                .find(|(_, q)| (q[0] - at.0).hypot(q[1] - at.1) <= reach);
            let Some((handle, q)) = hit else {
                return false;
            };
            e.lines_edit.drag = Some((id, handle, set, [q[0] - at.0, q[1] - at.1]));
            true
        }
        Phase::Move | Phase::Up => {
            let Some((id, handle, set, off)) = e.lines_edit.drag else {
                return false;
            };
            let now = dragged(&set, handle, [at.0 + off[0], at.1 + off[1]], w, h);
            let spec = now.spec();
            let shown = e
                .painter
                .layers()
                .iter()
                .any(|l| l.id == id && l.props.fill == spec);
            if !shown {
                e.painter.fill_preview(id, &now.fill(), &spec);
            }
            if phase == Phase::Up {
                e.lines_edit.drag = None;
                e.painter.fill_commit();
                super::frames::sync(e, s);
            }
            true
        }
    }
}

/// [`LINES_OP`]: sets the active speed or focus lines layer to `spec` (one undo step), or
/// adds a layer with them when the active layer isn't one.
pub fn act(e: &mut Engine, s: &mut State, spec: &str) {
    let Some(set) = FillSet::parse(spec.trim()).filter(FillSet::lines_kind) else {
        s.project.note = "Those aren't speed or focus lines.".into();
        return;
    };
    let spec = set.spec();
    let id = e.painter.active_layer();
    let on_lines = e
        .painter
        .layers()
        .iter()
        .any(|l| l.id == id && is_lines(&l.props.fill));
    if on_lines {
        if e.painter.fill_preview(id, &set.fill(), &spec) {
            e.painter.fill_commit();
        }
        super::frames::sync(e, s);
        return;
    }
    let n = e.painter.layers().len() + 1;
    let name = lines_name(set.kind, n);
    let id = e.painter.add_fill_layer(&name, &set.fill(), &spec);
    if id == 0 {
        s.project.note = "No more layers can be added.".into();
        return;
    }
    super::tools::colour::activate(e, s, id);
    super::frames::adopt(e, s, id);
}

/// A new fill layer's name: what it is, and its number.
fn lines_name(kind: usize, n: usize) -> String {
    match kind {
        SPEED => format!("Speed lines {n}"),
        FOCUS => format!("Focus lines {n}"),
        _ => format!("Fill {n}"),
    }
}

/// The interface's copy of the active layer's speed or focus lines, for their handles
/// ([`crate::shell::engine::tools::ToolsUi::lines`]), read again when the layer, its
/// description or whether they can be dragged changes.
fn publish(e: &mut Engine, s: &mut State) {
    let id = e.painter.active_layer();
    let (spec, ok) = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .map_or(("", false), |l| {
            (l.props.fill.as_str(), !l.props.locked && l.props.visible)
        });
    let ok = ok && !s.dialogs.fill.open && is_lines(spec);
    let seen = &e.lines_edit.seen;
    if seen.0 == id && seen.2 == ok && seen.1 == spec {
        return;
    }
    let lines = if ok {
        FillSet::parse(spec).filter(FillSet::lines_kind)
    } else {
        None
    };
    e.lines_edit.seen = (id, spec.to_string(), ok);
    s.tooling.lines = lines;
}

/// The fill window, each tick: a fill layer made when it opens for a new one, the layer
/// shown with the settings as they change; kept when it closes (one undo step), or put
/// back with Cancel (a new layer goes again).
pub fn tick(e: &mut Engine, s: &mut State) {
    window_tick(e, s);
    publish(e, s);
}

fn window_tick(e: &mut Engine, s: &mut State) {
    let w = &mut s.dialogs.fill;
    if w.open {
        if w.layer == 0 {
            let set = w.set;
            let n = e.painter.layers().len() + 1;
            let name = lines_name(set.kind, n);
            let id = e.painter.add_fill_layer(&name, &set.fill(), &set.spec());
            if id == 0 {
                w.open = false;
                s.project.note = "No more layers can be added.".into();
                return;
            }
            w.layer = id;
            w.fresh = true;
            w.loaded = true;
            w.name = name;
            super::tools::colour::activate(e, s, id);
            super::frames::adopt(e, s, id);
            return;
        }
        let Some(spec) = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == w.layer)
            .map(|l| l.props.fill.clone())
        else {
            w.open = false;
            return;
        };
        if spec.is_empty() {
            // (it became a plain layer meanwhile)
            w.open = false;
            return;
        }
        if !w.loaded {
            let Some(set) = FillSet::parse(&spec) else {
                // (a kind of fill this app doesn't know, from a newer one: left as it is)
                w.open = false;
                w.layer = 0;
                s.project.note =
                    "This fill was made by a newer Krayumi: update to change it.".into();
                return;
            };
            w.set = set;
            w.loaded = true;
            return;
        }
        let now = w.set.spec();
        if now != spec {
            e.painter.fill_preview(w.layer, &w.set.fill(), &now);
        }
        return;
    }
    if w.layer == 0 {
        return;
    }
    let (id, fresh) = (w.layer, w.fresh);
    let cancelled = std::mem::take(&mut w.cancelled);
    w.layer = 0;
    w.fresh = false;
    if cancelled {
        e.painter.fill_cancel();
        if fresh && e.painter.layers().iter().any(|l| l.id == id) {
            // (the new layer was the last step)
            e.painter.undo();
        }
    } else {
        e.painter.fill_commit();
    }
    super::frames::sync(e, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_through_the_file_description_and_back() {
        let sets = [
            FillSet::with_colour([1.0, 0.0, 0.0]),
            FillSet {
                kind: 1,
                colour: [0.0, 0.0, 1.0],
                to: [1.0, 1.0, 0.0],
                angle: 45.0,
                shape: Shape::Radial,
                ..Default::default()
            },
            FillSet {
                kind: 1,
                ramp: Some(super::super::gradients::preset(
                    super::super::gradients::PRESETS[1].1,
                )),
                angle: 30.0,
                shape: Shape::Diamond,
                dither: true,
                ..Default::default()
            },
            FillSet {
                kind: 2,
                colour: [0.0, 1.0, 0.0],
                pattern: PatternKind::Grid,
                scale: 16.0,
                back: Some([1.0; 3]),
                ..Default::default()
            },
            FillSet {
                kind: 2,
                pattern: PatternKind::Stripes,
                back: None,
                ..Default::default()
            },
        ];
        for set in sets {
            let back = FillSet::parse(&set.spec()).unwrap();
            assert_eq!(back.spec(), set.spec());
            assert_eq!(back.kind, set.kind);
        }
        let g =
            FillSet::parse(r##"{"kind":"gradient","from":"#ff0000","to":"#0000ff","angle":-90}"##)
                .unwrap();
        assert_eq!(g.angle, 270.0);
        assert!(matches!(
            g.fill(),
            Fill::Gradient {
                shape: Shape::Linear,
                dither: false,
                ..
            }
        ));
        // (an older radial gradient: radial)
        let r = FillSet::parse(
            r##"{"kind":"gradient","from":"#ff0000","to":"#0000ff","radial":true}"##,
        )
        .unwrap();
        assert_eq!((r.shape, r.ramp), (Shape::Radial, None));
    }

    #[test]
    fn nonsense_is_not_a_fill_and_bad_numbers_take_defaults() {
        assert!(FillSet::parse("").is_none());
        assert!(FillSet::parse("{}").is_none());
        assert!(FillSet::parse(r#"{"kind":"marble"}"#).is_none());
        let p = FillSet::parse(r#"{"kind":"pattern","pattern":"zigzag","scale":99999}"#).unwrap();
        assert_eq!(p.pattern, PatternKind::Dots);
        assert_eq!(p.scale, 400.0);
        assert_eq!(p.back, None);
    }

    fn focus_set() -> FillSet {
        let mut set = FillSet::new_lines(FOCUS, [0.1, 0.1, 0.1], 1200.0, 800.0);
        set.lines.seed = 42;
        set
    }

    #[test]
    fn speed_and_focus_lines_go_through_the_file_description_and_back() {
        let mut speed = FillSet::new_lines(SPEED, [1.0, 0.0, 0.0], 800.0, 600.0);
        speed.lines.angle = 30.0;
        speed.lines.spacing_jitter = 0.25;
        speed.lines.seed = 9;
        speed.lines.width = 3.137;
        let mut focus = focus_set();
        focus.lines.centre = [100.004, 359.996];
        focus.lines.filled = false;
        focus.lines.turn = 15.5;
        focus.lines.angle_jitter = 0.3;
        for set in [speed, focus] {
            let spec = set.spec();
            assert!(is_lines(&spec), "{spec}");
            let back = FillSet::parse(&spec).unwrap();
            assert_eq!(back.spec(), spec);
            assert_eq!(back.kind, set.kind);
            assert_eq!(back.lines.seed, set.lines.seed);
            // what's drawn is the same too, the settings' numbers as the file keeps them
            assert_eq!(back.fill(), set.fill());
        }
        let f = FillSet::parse(&focus.spec()).unwrap();
        assert!(!f.lines.filled);
        assert_eq!(f.lines.turn, 15.5);
        assert!(matches!(
            f.fill(),
            Fill::Lines {
                lines: SpeedLines {
                    kind: SpeedKind::Focus,
                    ..
                },
                ..
            }
        ));
        // only what's given: the rest the defaults', numbers out of range kept in it
        let p = FillSet::parse(r#"{"kind":"speed","count":99999,"width":-4}"#).unwrap();
        assert_eq!(p.kind, SPEED);
        assert_eq!(p.lines.count, brush::speed_lines::MAX_COUNT);
        assert_eq!(p.lines.width, brush::speed_lines::WIDTH.0);
        assert!(!is_lines(&FillSet::with_colour([1.0; 3]).spec()));
    }

    #[test]
    fn handles_move_size_and_turn_the_lines() {
        let set = focus_set();
        let (w, h) = (1200.0, 800.0);
        let hs = handles(&set, w, h, 100.0);
        let at = |k: Handle| hs.iter().find(|(h, _)| *h == k).unwrap().1;
        assert_eq!(at(Handle::Centre), [600.0, 400.0]);
        // the centre moves the lines (and the empty middle)
        let m = dragged(&set, Handle::Centre, [700.0, 300.0], w, h);
        assert_eq!(m.lines.centre, [700.0, 300.0]);
        assert_ne!(m.fill(), set.fill());
        // the x handle sizes it and turns it: up from the right is 90°
        let up = dragged(&set, Handle::Rx, [600.0, 250.0], w, h);
        assert!((up.lines.turn - 90.0).abs() < 1e-3);
        assert!((up.lines.rx - 150.0).abs() < 1e-3);
        // the y handle sizes the other way
        let tall = dragged(&set, Handle::Ry, [600.0, 650.0], w, h);
        assert!((tall.lines.ry - 250.0).abs() < 1e-3);
        // speed lines turn with theirs
        let speed = FillSet::new_lines(SPEED, [0.0; 3], w, h);
        let hs = handles(&speed, w, h, 100.0);
        assert_eq!(hs.len(), 1);
        let turned = dragged(&speed, Handle::Angle, [600.0, 300.0], w, h);
        assert!((turned.lines.angle - 90.0).abs() < 1e-3);
    }

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
        e.tick(&mut s, std::time::Instant::now());
        (e, s)
    }

    fn at(x: f32, y: f32) -> super::super::Sample {
        super::super::Sample {
            x,
            y,
            pressure: 0.5,
            tilt: (0.0, 0.0),
            ms: 0,
        }
    }

    fn layer_spec(e: &Engine, id: u32) -> String {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.props.fill.clone())
            .unwrap_or_default()
    }

    /// A layer's tiles, in order.
    type Pixels = Vec<((i32, i32), Vec<[u16; 4]>)>;

    fn layer_tiles(e: &Engine, id: u32) -> Pixels {
        let mut out: Vec<_> = e
            .painter
            .layer_tiles(id)
            .into_iter()
            .map(|(k, t)| (k, t.iter().flatten().copied().collect()))
            .collect();
        out.sort_by_key(|(k, _)| *k);
        out
    }

    fn alpha(e: &Engine, id: u32, x: i32, y: i32) -> u16 {
        let ts = hokusai::TILE_SIZE as i32;
        e.painter
            .layer_tile(id, (x / ts, y / ts))
            .map_or(0, |t| t[(y % ts) as usize][(x % ts) as usize][3])
    }

    /// Focus lines made, their centre handle dragged on the canvas: drawn again at each
    /// move, kept as one undo step; the same seed gives the same lines again.
    #[test]
    fn dragging_a_handle_draws_the_lines_again_live_in_one_step() {
        let (mut e, mut s) = engine();
        let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
        let mut set = FillSet::new_lines(FOCUS, [0.0; 3], w, h);
        set.lines.seed = 5;
        e.apply(
            &mut s,
            &crate::state::Action::Other(format!("{LINES_OP}{}", set.spec())),
        );
        let id = e.painter.active_layer();
        assert_eq!(layer_spec(&e, id), set.spec());
        let i = s.sheet.tracks.iter().position(|t| t.layer == id).unwrap();
        assert!(s.layers[i].fill && s.layers[i].speed_lines);
        assert_eq!(s.sheet.tracks[i].kind, 'S');
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(s.tooling.lines, Some(set), "the handles are shown");
        let before = layer_tiles(&e, id);
        let steps = s.tooling.history_done;
        // the centre dragged right, a step at a time
        let c = set.lines.centre;
        e.pointer(&mut s, Phase::Down, at(c[0], c[1]));
        e.pointer(&mut s, Phase::Move, at(c[0] + 40.0, c[1]));
        let mid = layer_spec(&e, id);
        assert!(mid.contains(&format!("\"x\":{}", c[0] + 40.0)), "{mid}");
        let live = layer_tiles(&e, id);
        assert_ne!(live, before, "drawn again while dragging");
        e.pointer(&mut s, Phase::Move, at(c[0] + 80.0, c[1] - 20.0));
        e.pointer(&mut s, Phase::Up, at(c[0] + 80.0, c[1] - 20.0));
        e.tick(&mut s, std::time::Instant::now());
        let done = FillSet::parse(&layer_spec(&e, id)).unwrap();
        assert_eq!(done.lines.centre, [c[0] + 80.0, c[1] - 20.0]);
        assert_eq!(done.lines.seed, 5);
        assert_eq!(s.tooling.history_done, steps + 1, "one undo step");
        // the lines are what those settings draw: the same again from scratch
        let after = layer_tiles(&e, id);
        let (mut e2, mut s2) = engine();
        e2.apply(
            &mut s2,
            &crate::state::Action::Other(format!("{LINES_OP}{}", done.spec())),
        );
        assert_eq!(layer_tiles(&e2, e2.painter.active_layer()), after);
        // one undo puts them back where they were
        assert!(e.painter.undo());
        assert_eq!(layer_spec(&e, id), set.spec());
        assert_eq!(layer_tiles(&e, id), before);
        // a press away from the handles paints (on the layer's mask), as usual
        e.tick(&mut s, std::time::Instant::now());
        assert!(!pointer(&mut e, &mut s, Phase::Down, (5.0, 5.0)));
    }

    /// A fill this app doesn't know (a newer one's) is left as it is when its window opens.
    #[test]
    fn a_fill_of_a_kind_not_known_is_left_alone() {
        let (mut e, mut s) = engine();
        s.dialogs.fill.show_new([1.0, 0.0, 0.0]);
        tick(&mut e, &mut s);
        let id = s.dialogs.fill.layer;
        s.dialogs.fill.open = false;
        tick(&mut e, &mut s);
        let future = r#"{"kind":"marble","veins":3}"#;
        assert!(e.painter.set_fill_silent(id, future));
        s.dialogs.fill.show(id, "Fill");
        tick(&mut e, &mut s);
        tick(&mut e, &mut s);
        assert!(!s.dialogs.fill.open);
        assert_eq!(layer_spec(&e, id), future);
    }

    /// Canvas size with Scale on: the lines are drawn again at the new size, moved and
    /// sized with it (not their pixels stretched), in the same step.
    #[test]
    fn a_bigger_canvas_draws_the_lines_again_at_its_size() {
        use super::super::canvas_size;
        let (mut e, mut s) = engine();
        let (w, h) = (e.painter.width(), e.painter.height());
        let mut set = FillSet::new_lines(FOCUS, [0.0; 3], w as f32, h as f32);
        set.lines.seed = 3;
        e.apply(
            &mut s,
            &crate::state::Action::Other(format!("{LINES_OP}{}", set.spec())),
        );
        let id = e.painter.active_layer();
        let plan = canvas_size::plan_resize((w, h), (w * 2, h * 2), true, (0.5, 0.5));
        canvas_size::apply(&mut e, &mut s, &plan).unwrap();
        let big = FillSet::parse(&layer_spec(&e, id)).unwrap();
        assert_eq!(
            big.lines.centre,
            [set.lines.centre[0] * 2.0, set.lines.centre[1] * 2.0]
        );
        assert!((big.lines.rx - set.lines.rx * 2.0).abs() < 0.02);
        assert!((big.lines.width - set.lines.width * 2.0).abs() < 0.02);
        // its pixels are those settings drawn at the new size
        let drawn = brush::fill::fill_tiles(&big.fill(), w * 2, h * 2);
        let ts = hokusai::TILE_SIZE as i32;
        for (x, y) in [(10, 10), (w as i32, 40), (w as i32 * 2 - 3, h as i32)] {
            let want = drawn
                .get(&(x / ts, y / ts))
                .map_or(0, |t| t[(y % ts) as usize][(x % ts) as usize][3]);
            assert_eq!(alpha(&e, id, x, y), want, "{x},{y}");
        }
    }
}
