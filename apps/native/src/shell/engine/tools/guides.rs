//! Drawing guides, as the current app's `guides.ts`: a grid (square or isometric), perspective
//! (1, 2 or 3 vanishing points), a ruler, symmetry (mirrors or N copies about a centre that
//! can move) and a composition overlay, plus the drawing assist that keeps a stroke on a
//! guide's direction. Positions are document pixels. A project keeps its own
//! (`extra.guides`, the current app's shape), so they read the same in either app.

use serde::{Deserialize, Serialize};

pub type Pt = [f32; 2];
pub type Seg = [f32; 4];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub on: bool,
    /// "square" or "isometric"
    pub kind: String,
    /// canvas pixels (shown and typed in `unit`)
    pub size: f32,
    /// the unit its size is shown in: "px", "mm", "cm" or "in" (at the drawing's print
    /// resolution)
    #[serde(default = "px", skip_serializing_if = "is_px")]
    pub unit: String,
    /// its own look: a colour ("#rrggbb"; none: Settings' grid colour), how strong (0–1)
    /// and how thick its lines are (screen pixels)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub opacity: f32,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub thickness: f32,
}

fn px() -> String {
    "px".into()
}
fn is_px(u: &String) -> bool {
    u == "px"
}
fn one() -> f32 {
    1.0
}
fn is_one(v: &f32) -> bool {
    *v == 1.0
}

/// The grid's units, and how many make an inch (none for pixels).
pub const GRID_UNITS: [(&str, Option<f32>); 4] = [
    ("px", None),
    ("mm", Some(25.4)),
    ("cm", Some(2.54)),
    ("in", Some(1.0)),
];

/// A grid size in `unit` rounded to the unit's step: a tenth of a mm, a hundredth of a cm
/// or an inch (never down to nothing).
pub fn grid_step(v: f32, unit: &str) -> f32 {
    let k = if unit == "mm" { 10.0 } else { 100.0 };
    ((v * k).round() / k).max(1.0 / k)
}

/// `px` canvas pixels in `unit`, `dpi` pixels an inch.
pub fn from_px(px: f32, unit: &str, dpi: f32) -> f32 {
    match GRID_UNITS.iter().find(|u| u.0 == unit).and_then(|u| u.1) {
        Some(k) => px / dpi.max(1.0) * k,
        None => px,
    }
}

/// `v` of `unit` in canvas pixels, `dpi` pixels an inch.
pub fn to_px(v: f32, unit: &str, dpi: f32) -> f32 {
    match GRID_UNITS.iter().find(|u| u.0 == unit).and_then(|u| u.1) {
        Some(k) => v / k * dpi.max(1.0),
        None => v,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Perspective {
    /// 0: off
    pub points: u8,
    /// the vanishing points (the first `points` are used)
    pub vps: Vec<Pt>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ruler {
    pub on: bool,
    pub a: Pt,
    pub b: Pt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Symmetry {
    /// "off", "vertical", "horizontal", "quadrant" or "radial"
    pub mode: String,
    /// radial: how many parts (2–32)
    pub n: f32,
    pub c: Pt,
    /// radial: mirrored parts in between, as a kaleidoscope (off: only turned copies, as
    /// before)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirror: bool,
    /// vertical, horizontal, both: copies turned round the centre instead of mirrored
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rotational: bool,
    /// the axis turned, degrees (clockwise)
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f32,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// The most parts radial symmetry makes.
pub const MOST_PARTS: f32 = brush::MOST_RADIAL as f32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Composition {
    /// one of [`COMPOSITIONS`], or "custom" (a guide of one's own, kept as it came)
    pub preset: String,
    pub flip_x: bool,
    pub flip_y: bool,
    #[serde(default)]
    pub offset: Option<Pt>,
    #[serde(default)]
    pub scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Guides {
    pub grid: Grid,
    pub perspective: Perspective,
    pub ruler: Ruler,
    pub symmetry: Symmetry,
    pub composition: Composition,
    /// drawing assistants (ellipses, parallel lines…: [`super::assistants`])
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assistants: Vec<super::assistants::Assistant>,
    /// wrap-around: paint off one edge comes in at the other (a seamless tile), and the
    /// canvas shows 3 × 3
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wrap: bool,
    /// light sources over the drawing, to see how its shapes would be lit (a guide: only on
    /// screen until built into layers, [`crate::shell::engine::light_guide`])
    #[serde(default, skip_serializing_if = "Lighting::unused")]
    pub lighting: Lighting,
}

/// One light source (Guides › Light sources…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lamp {
    /// where it is over the drawing (canvas pixels; it may be off the canvas)
    pub at: Pt,
    /// how high above the page, as a share of the canvas's longer side (low: long, raking
    /// light; high: light from the front)
    pub height: f32,
    /// its colour, "#rrggbb"
    pub colour: String,
    /// how bright (0–2; 1 as bright as daylight on white)
    pub strength: f32,
    /// sunlight: so far away that its light comes from one direction everywhere (from the
    /// canvas's middle towards it), never fading; else a lamp, lighting what's nearest most
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sun: bool,
    /// switched off (kept, not lighting anything)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// One shadow tone (Light sources, Cel: up to [`MOST_TONES`]; Smooth uses the first): how
/// far it reaches into each shape from the side away from the light (0–1 of the shape's
/// own thickness), its colour (multiplied in) and how strongly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tone {
    pub size: f32,
    pub colour: String,
    pub opacity: f32,
}

/// The most shadow tones (Cel).
pub const MOST_TONES: usize = 4;

pub fn tone(size: f32, colour: &str, opacity: f32) -> Tone {
    Tone {
        size,
        colour: colour.into(),
        opacity,
    }
}

/// A look of the painter's own (Light sources › Save), kept in the settings: its name,
/// the look ([`Lighting::look`]) and the light's colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightPreset {
    pub name: String,
    pub look: Lighting,
    pub light: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TonesOrOld {
    Tones(Vec<Tone>),
    Old(#[allow(dead_code)] u8),
}

fn tones_or_old<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Tone>, D::Error> {
    Ok(match TonesOrOld::deserialize(d)? {
        TonesOrOld::Tones(v) if !v.is_empty() => v,
        _ => first_tones(),
    })
}

fn first_tones() -> Vec<Tone> {
    vec![tone(0.38, "#6a5a8c", 0.55)]
}

/// How the drawing is shaded (Guides › Light sources…): the drawing's flat colour areas
/// (split by the line art, if asked) each get a shadow on the side away from the light and
/// a highlight on the side towards it, sized to each area. Shown over the drawing on
/// screen only, until Build paints it in as layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lighting {
    /// the preview over the drawing and the light's handle shown
    pub show: bool,
    /// the light (the first that's on lights the drawing; the pose mannequin takes all)
    pub lamps: Vec<Lamp>,
    /// the pose mannequin's light everywhere, even in shadow (0–1)
    pub ambient: f32,
    /// how strongly the preview shows over the drawing (0–1)
    #[serde(default = "one")]
    pub preview: f32,
    /// Cel: hard-edged tones, each its own layer; off: Smooth, one soft shadow
    #[serde(default)]
    pub cel: bool,
    /// the shadow tones (Smooth: the first; files from before, a count of bands, read as
    /// the first tone alone)
    #[serde(default = "first_tones", deserialize_with = "tones_or_old")]
    pub tones: Vec<Tone>,
    /// Smooth: how soft the shadow's edge (0–1)
    #[serde(default = "a_quarter")]
    pub blur: f32,
    /// the highlight: how far it reaches in from the side towards the light (0–1; 0: none)
    /// and how strongly; its colour is the light's
    #[serde(default = "highlight_size")]
    pub highlight: f32,
    #[serde(default = "half")]
    pub highlight_opacity: f32,
    /// a colour over every shape, multiplied in ("" or 0: none), as evening or night
    /// light tints everything
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tint: String,
    #[serde(default)]
    pub tint_amount: f32,
    /// the line art splits areas of one colour into shapes of their own
    #[serde(default = "yes")]
    pub lines: bool,
    /// how much counts as line art (0: only black lines; 1: any darkish line)
    #[serde(default = "half")]
    pub line_strength: f32,
    /// shadow on the side towards the light, highlight away (backlight looks)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    /// the preset last picked (shown on the card)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset: String,
}

fn half() -> f32 {
    0.5
}

fn a_quarter() -> f32 {
    0.25
}

fn highlight_size() -> f32 {
    0.12
}

fn yes() -> bool {
    true
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            show: false,
            lamps: Vec::new(),
            ambient: 0.35,
            preview: 1.0,
            cel: false,
            tones: first_tones(),
            blur: a_quarter(),
            highlight: highlight_size(),
            highlight_opacity: half(),
            tint: String::new(),
            tint_amount: 0.0,
            lines: true,
            line_strength: half(),
            reverse: false,
            preset: String::new(),
        }
    }
}

impl Lighting {
    /// Nothing to keep in a file (no lights, nothing shown, the look as it starts).
    pub fn unused(&self) -> bool {
        let d = Lighting::default();
        !self.show && self.lamps.is_empty() && self.look() == d.look()
    }

    /// The look alone (what a preset holds): everything but the lights and the preview.
    pub fn look(&self) -> Lighting {
        Lighting {
            show: false,
            lamps: Vec::new(),
            preview: 1.0,
            preset: String::new(),
            ..self.clone()
        }
    }

    /// The look `p` put on, keeping the lights, the preview and whether it shows.
    pub fn put_look(&mut self, p: &Lighting) {
        let keep = (
            self.show,
            std::mem::take(&mut self.lamps),
            self.preview,
            self.ambient,
        );
        *self = p.look();
        (self.show, self.lamps, self.preview, self.ambient) = keep;
    }

    /// The lights that light (shown and switched on).
    pub fn lit(&self) -> impl Iterator<Item = &Lamp> {
        self.lamps.iter().filter(|l| !l.off)
    }

    /// Whether the preview shows: on, with a light switched on.
    pub fn showing(&self) -> bool {
        self.show && self.lit().next().is_some()
    }
}

/// The most light sources a drawing keeps.
pub const MOST_LAMPS: usize = 16;

/// A new light: up and to the left of the canvas's middle (the usual "light from the top
/// left"), warm white; the second and later ones each a little further round.
pub fn new_lamp(n: usize, w: f32, h: f32) -> Lamp {
    let a = (225.0f32 + 70.0 * n as f32).to_radians();
    let r = w.min(h) * 0.38;
    Lamp {
        at: [w / 2.0 + a.cos() * r, h / 2.0 + a.sin() * r],
        height: 0.35,
        colour: if n == 0 { "#fff2d6" } else { "#ffffff" }.into(),
        strength: 1.0,
        sun: false,
        off: false,
    }
}

pub const COMPOSITIONS: [&str; 9] = [
    "off",
    "thirds",
    "phi",
    "spiral",
    "triangles",
    "diagonals",
    "cross",
    "armature",
    "safe",
];
pub const SYMMETRY_MODES: [&str; 5] = ["off", "vertical", "horizontal", "quadrant", "radial"];
/// how small or big a composition guide can be made (of the canvas's size)
pub const MIN_SCALE: f32 = 0.1;
pub const MAX_SCALE: f32 = 4.0;
/// the golden cut
pub const PHI_CUT: f32 = 0.618_034;

pub fn no_composition() -> Composition {
    Composition {
        preset: "off".into(),
        flip_x: false,
        flip_y: false,
        offset: Some([0.0, 0.0]),
        scale: Some(1.0),
        custom: None,
    }
}

/// The guides a new canvas starts with: all off, every point in the middle.
pub fn default_guides(w: f32, h: f32) -> Guides {
    Guides {
        grid: Grid {
            on: false,
            kind: "square".into(),
            size: (w.min(h) / 8.0).round(),
            unit: px(),
            colour: None,
            opacity: 1.0,
            thickness: 1.0,
        },
        perspective: Perspective {
            points: 0,
            vps: vp_layout(1, w, h),
        },
        ruler: Ruler {
            on: false,
            a: [w * 0.2, h * 0.5],
            b: [w * 0.8, h * 0.5],
        },
        symmetry: Symmetry {
            mode: "off".into(),
            n: 6.0,
            c: [w / 2.0, h / 2.0],
            mirror: false,
            rotational: false,
            angle: 0.0,
        },
        composition: no_composition(),
        assistants: Vec::new(),
        wrap: false,
        lighting: Lighting::default(),
    }
}

/// Where the vanishing points start: 1-point in the middle; 2-point either side; 3-point
/// adds one just inside the bottom edge.
pub fn vp_layout(points: u8, w: f32, h: f32) -> Vec<Pt> {
    vec![
        if points >= 2 {
            [w * 0.15, h * 0.4]
        } else {
            [w * 0.5, h * 0.4]
        },
        [w * 0.85, h * 0.4],
        [w * 0.5, h * 0.9],
    ]
}

/// Where 3-point's third point used to start (below the canvas): still counts as not moved.
fn old_layout(w: f32, h: f32) -> Vec<Pt> {
    vec![[w * 0.15, h * 0.4], [w * 0.85, h * 0.4], [w * 0.5, h * 1.6]]
}

/// A handle for a point off the canvas: pinned to its edge (`inset` inside) on the line
/// from the middle, with the direction it lies in. None when it's on the canvas.
pub fn edge_pin(p: Pt, w: f32, h: f32, inset: f32) -> Option<(Pt, f32)> {
    if p[0] >= 0.0 && p[0] <= w && p[1] >= 0.0 && p[1] <= h {
        return None;
    }
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (dx, dy) = (p[0] - cx, p[1] - cy);
    let (hx, hy) = ((w / 2.0 - inset).max(0.0), (h / 2.0 - inset).max(0.0));
    let t = (if dx != 0.0 {
        hx / dx.abs()
    } else {
        f32::INFINITY
    })
    .min(if dy != 0.0 {
        hy / dy.abs()
    } else {
        f32::INFINITY
    });
    Some(([cx + dx * t, cy + dy * t], dy.atan2(dx)))
}

/// The same guides with every point back in its centred place.
pub fn centred(g: &Guides, w: f32, h: f32) -> Guides {
    let d = default_guides(w, h);
    Guides {
        grid: g.grid.clone(),
        perspective: Perspective {
            points: g.perspective.points,
            vps: vp_layout(g.perspective.points, w, h),
        },
        ruler: Ruler {
            on: g.ruler.on,
            ..d.ruler
        },
        symmetry: Symmetry {
            c: d.symmetry.c,
            ..g.symmetry.clone()
        },
        composition: g.composition.clone(),
        // (assistants stay where they were put)
        assistants: g.assistants.clone(),
        wrap: g.wrap,
        // (lights too)
        lighting: g.lighting.clone(),
    }
}

/// Switching perspective: points still where the old mode put them move to the new mode's.
pub fn with_perspective(g: &Guides, points: u8, w: f32, h: f32) -> Guides {
    let near = |a: &[Pt], b: &[Pt]| {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]) < 1.0)
    };
    let vps = &g.perspective.vps;
    let untouched = near(vps, &vp_layout(g.perspective.points, w, h))
        || near(vps, &vp_layout(if points > 0 { 1 } else { 2 }, w, h))
        || near(vps, &old_layout(w, h));
    let mut out = g.clone();
    out.perspective = Perspective {
        points,
        vps: if untouched {
            vp_layout(points, w, h)
        } else {
            vps.clone()
        },
    };
    out
}

/// Guides from a project, checked (None: anything missing or not a number).
pub fn read_guides(v: &serde_json::Value) -> Option<Guides> {
    let mut g: Guides = serde_json::from_value(serde_json::json!({
        "grid": v.get("grid")?,
        "perspective": v.get("perspective")?,
        "ruler": v.get("ruler")?,
        "symmetry": v.get("symmetry")?,
        "composition": v.get("composition").cloned().unwrap_or(serde_json::Value::Null),
    }))
    .or_else(|_| {
        // (a project from before composition guides: none)
        serde_json::from_value::<Guides>(serde_json::json!({
            "grid": v.get("grid"),
            "perspective": v.get("perspective"),
            "ruler": v.get("ruler"),
            "symmetry": v.get("symmetry"),
            "composition": serde_json::to_value(no_composition()).ok(),
        }))
    })
    .ok()?;
    let ok = (g.grid.kind == "square" || g.grid.kind == "isometric")
        && g.grid.size > 0.0
        && g.perspective.points <= 3
        && g.perspective.vps.len() == 3
        && SYMMETRY_MODES.contains(&g.symmetry.mode.as_str())
        && [g.ruler.a, g.ruler.b, g.symmetry.c]
            .iter()
            .chain(g.perspective.vps.iter())
            .all(|p| p.iter().all(|v| v.is_finite()));
    if !ok {
        return None;
    }
    // (the newer settings kept in range: a file from elsewhere mustn't break them)
    g.symmetry.n = g.symmetry.n.clamp(2.0, MOST_PARTS);
    if !g.symmetry.angle.is_finite() {
        g.symmetry.angle = 0.0;
    }
    g.symmetry.angle = (g.symmetry.angle + 180.0).rem_euclid(360.0) - 180.0;
    if !GRID_UNITS.iter().any(|u| u.0 == g.grid.unit) {
        g.grid.unit = px();
    }
    g.grid.opacity = if g.grid.opacity.is_finite() {
        g.grid.opacity.clamp(0.05, 1.0)
    } else {
        1.0
    };
    g.grid.thickness = if g.grid.thickness.is_finite() {
        g.grid.thickness.clamp(0.5, 4.0)
    } else {
        1.0
    };
    g.composition = read_composition(v.get("composition"));
    g.assistants = super::assistants::read_assistants(v.get("assistants"));
    g.wrap = v
        .get("wrap")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    Some(g)
}

/// A saved composition overlay (anything odd: off), its place held to sensible limits.
pub fn read_composition(v: Option<&serde_json::Value>) -> Composition {
    // field by field, as the current app reads it (a missing or odd field: its default)
    let Some(c) = v.and_then(|v| v.as_object()) else {
        return no_composition();
    };
    let preset = c.get("preset").and_then(|p| p.as_str()).unwrap_or("");
    let custom = c
        .get("custom")
        .filter(|x| preset == "custom" && x.is_object());
    if !COMPOSITIONS.contains(&preset) && custom.is_none() {
        return no_composition();
    }
    let num = |v: Option<&serde_json::Value>, a: f32, b: f32, d: f32| {
        v.and_then(|x| x.as_f64())
            .filter(|x| x.is_finite())
            .map_or(d, |x| (x as f32).clamp(a, b))
    };
    let o = c.get("offset").and_then(|o| o.as_array());
    let at = |k: usize| num(o.and_then(|o| o.get(k)), -1.0, 1.0, 0.0);
    Composition {
        preset: preset.to_string(),
        flip_x: c.get("flipX") == Some(&serde_json::Value::Bool(true)),
        flip_y: c.get("flipY") == Some(&serde_json::Value::Bool(true)),
        offset: Some([at(0), at(1)]),
        scale: Some(num(c.get("scale"), MIN_SCALE, MAX_SCALE, 1.0)),
        custom: custom.cloned(),
    }
}

pub fn symmetry_on(g: &Guides) -> bool {
    g.symmetry.mode != "off"
}

pub fn composition_on(g: &Guides) -> bool {
    g.composition.preset != "off"
        && (g.composition.preset != "custom" || g.composition.custom.is_some())
}

/// The symmetry axes to draw (long lines through the centre; radial: its spokes).
pub fn symmetry_axes(g: &Guides, w: f32, h: f32) -> Vec<Seg> {
    if !symmetry_on(g) {
        return Vec::new();
    }
    let [cx, cy] = g.symmetry.c;
    let far = 2.0 * w.hypot(h);
    // (turned with the axis)
    let turn = g.symmetry.angle.to_radians();
    let at = |a: f32| {
        [
            cx - a.cos() * far,
            cy - a.sin() * far,
            cx + a.cos() * far,
            cy + a.sin() * far,
        ]
    };
    use std::f32::consts::{FRAC_PI_2, TAU};
    match g.symmetry.mode.as_str() {
        "vertical" => vec![at(turn + FRAC_PI_2)],
        "horizontal" => vec![at(turn)],
        "quadrant" => vec![at(turn), at(turn + FRAC_PI_2)],
        _ => {
            let n = brush::Symmetry::radial_parts(
                g.symmetry.n.clamp(2.0, MOST_PARTS) as u32,
                !g.symmetry.mirror,
            ) as usize;
            (0..n)
                .map(|k| {
                    let a = k as f32 / n as f32 * TAU - FRAC_PI_2 + turn;
                    [cx, cy, cx + a.cos() * far, cy + a.sin() * far]
                })
                .collect()
        }
    }
}

const ISO_X: f32 = 0.866_025_4; // cos 30°
const ISO_Y: f32 = 0.5; // sin 30°

/// Unit directions a stroke starting at `p` may snap to on a layer with drawing assist: a
/// square grid's across and down, an isometric grid's three axes, and the lines to the
/// vanishing points (one point: flat sides too; two point: verticals stay vertical).
pub fn snap_directions(g: &Guides, p: Pt) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::new();
    if g.grid.on && g.grid.kind == "square" {
        out.extend([[1.0, 0.0], [0.0, 1.0]]);
    }
    if g.grid.on && g.grid.kind == "isometric" {
        out.extend([[0.0, 1.0], [ISO_X, -ISO_Y], [ISO_X, ISO_Y]]);
    }
    let n = g.perspective.points as usize;
    if n > 0 {
        for vp in g.perspective.vps.iter().take(n) {
            let (dx, dy) = (vp[0] - p[0], vp[1] - p[1]);
            let l = dx.hypot(dy);
            if l > 1.0 {
                out.push([dx / l, dy / l]);
            }
        }
        if n == 1 {
            out.extend([[1.0, 0.0], [0.0, 1.0]]);
        }
        if n == 2 {
            out.push([0.0, 1.0]);
        }
    }
    let mut uniq: Vec<Pt> = Vec::new();
    for u in out {
        if !uniq.contains(&u) {
            uniq.push(u);
        }
    }
    uniq
}

/// The direction (of `dirs`, either way along it) closest to the movement `d`.
pub fn closest_direction(dirs: &[Pt], d: Pt) -> Option<Pt> {
    let l = d[0].hypot(d[1]);
    if dirs.is_empty() || l == 0.0 {
        return None;
    }
    let mut best = None;
    let mut best_dot = -1.0;
    for u in dirs {
        let dot = ((u[0] * d[0] + u[1] * d[1]) / l).abs();
        if dot > best_dot {
            best = Some(*u);
            best_dot = dot;
        }
    }
    best
}

/// `p` projected onto the line through `origin` along unit `u`.
pub fn project(origin: Pt, u: Pt, p: Pt) -> Pt {
    let t = (p[0] - origin[0]) * u[0] + (p[1] - origin[1]) * u[1];
    [origin[0] + t * u[0], origin[1] + t * u[1]]
}

/// If `p` is within `reach` of the ruler, the ruler's line (a point on it, its direction).
pub fn ruler_line(g: &Guides, p: Pt, reach: f32) -> Option<(Pt, Pt)> {
    if !g.ruler.on {
        return None;
    }
    let (a, b) = (g.ruler.a, g.ruler.b);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy);
    if l < 1.0 {
        return None;
    }
    let u = [dx / l, dy / l];
    let t = (p[0] - a[0]) * u[0] + (p[1] - a[1]) * u[1];
    if t < -reach || t > l + reach {
        return None;
    }
    let foot = [a[0] + t * u[0], a[1] + t * u[1]];
    ((p[0] - foot[0]).hypot(p[1] - foot[1]) <= reach).then_some((foot, u))
}

/// an isometric grid's distance between crossings along its upright lines
fn iso_step(s: f32) -> f32 {
    s / ISO_X
}

/// The grid's lines covering the canvas.
pub fn grid_lines(g: &Guides, w: f32, h: f32) -> Vec<Seg> {
    let s = g.grid.size.max(4.0);
    let mut out = Vec::new();
    let mut x = s;
    while x < w {
        out.push([x, 0.0, x, h]);
        x += s;
    }
    if g.grid.kind == "square" {
        let mut y = s;
        while y < h {
            out.push([0.0, y, w, y]);
            y += s;
        }
        return out;
    }
    // isometric: lines at ±30° through the same points as `snap_to_grid`
    let k = (std::f32::consts::PI / 6.0).tan();
    let d = iso_step(s);
    let mut n = 0;
    while n as f32 * d <= h + w * k {
        out.push([0.0, n as f32 * d, w, n as f32 * d - w * k]);
        n += 1;
    }
    let mut n = ((-w * k) / d).ceil() as i64;
    while n as f32 * d <= h {
        out.push([0.0, n as f32 * d, w, n as f32 * d + w * k]);
        n += 1;
    }
    out
}

/// The grid crossing nearest `p` (with the grid off, `p` itself).
/// Shift + drag: a stroke goes straight, in 15° steps (across, down and 45° among them):
/// the twelve directions a line can take (each one way; a stroke goes either way along it).
pub fn straight_dirs() -> Vec<Pt> {
    (0..12)
        .map(|k| {
            let a = (k as f32 * super::SNAP_DEG).to_radians();
            [a.cos(), a.sin()]
        })
        .collect()
}

pub fn snap_to_grid(g: &Guides, p: Pt) -> Pt {
    if !g.grid.on {
        return p;
    }
    let s = g.grid.size.max(4.0);
    if g.grid.kind == "square" {
        return [(p[0] / s).round() * s, (p[1] / s).round() * s];
    }
    let d = iso_step(s);
    let mut best = p;
    let mut bd = f32::INFINITY;
    for m in [(p[0] / s).floor(), (p[0] / s).floor() + 1.0] {
        let q = [m * s, ((p[1] / d - m / 2.0).round() + m / 2.0) * d];
        let dist = (q[0] - p[0]).hypot(q[1] - p[1]);
        if dist < bd {
            best = q;
            bd = dist;
        }
    }
    best
}

/// Rays from a vanishing point, for drawing perspective.
pub fn perspective_rays(vp: Pt, w: f32, h: f32, n: usize) -> Vec<Seg> {
    let far = 2.0 * w.hypot(h);
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [vp[0], vp[1], vp[0] + a.cos() * far, vp[1] + a.sin() * far]
        })
        .collect()
}

/// The rectangle a composition guide fills on a w × h canvas: x, y, width, height.
pub fn composition_frame(c: &Composition, w: f32, h: f32) -> [f32; 4] {
    let s = c.scale.unwrap_or(1.0);
    let [ox, oy] = c.offset.unwrap_or([0.0, 0.0]);
    let (fw, fh) = (w * s, h * s);
    [w * (0.5 + ox) - fw / 2.0, h * (0.5 + oy) - fh / 2.0, fw, fh]
}

/// A guide of one's own (preset "custom"): its colour, its solid and its dashed lines as
/// polylines, placed and flipped on a w × h canvas. None for a built-in one.
#[allow(clippy::type_complexity)]
pub fn custom_lines(
    c: &Composition,
    w: f32,
    h: f32,
) -> Option<([f32; 4], Vec<Vec<Pt>>, Vec<Vec<Pt>>)> {
    if c.preset != "custom" {
        return None;
    }
    let d = super::compose::read_def(c.custom.as_ref()?)?;
    let [x, y, fw, fh] = composition_frame(c, w, h);
    let (solid, dashed) = super::compose::def_lines(&d, fw, fh);
    let place = |l: Vec<Pt>| -> Vec<Pt> {
        l.into_iter()
            .map(|p| {
                [
                    x + if c.flip_x { fw - p[0] } else { p[0] },
                    y + if c.flip_y { fh - p[1] } else { p[1] },
                ]
            })
            .collect()
    };
    let n = crate::settings::Onion::rgb(&d.color, 0xE8492F);
    let k = |sh: u32| ((n >> sh) & 255) as f32 / 255.0;
    Some((
        [k(16), k(8), k(0), d.opacity],
        solid.into_iter().map(place).collect(),
        dashed.into_iter().map(place).collect(),
    ))
}

/// A composition guide's lines as polylines (arcs drawn as points along them), placed and
/// flipped on a w × h canvas (a guide of one's own: [`custom_lines`]).
pub fn composition_lines(c: &Composition, w: f32, h: f32) -> Vec<Vec<Pt>> {
    let [x, y, fw, fh] = composition_frame(c, w, h);
    let (lines, arcs) = preset_shapes(&c.preset, fw, fh);
    let place = |p: Pt| {
        let px = if c.flip_x { fw - p[0] } else { p[0] };
        let py = if c.flip_y { fh - p[1] } else { p[1] };
        [x + px, y + py]
    };
    let mut out: Vec<Vec<Pt>> = lines
        .iter()
        .map(|l| vec![place([l[0], l[1]]), place([l[2], l[3]])])
        .collect();
    for a in arcs {
        out.push(a.iter().map(|p| place(*p)).collect());
    }
    out
}

/// A quarter of an ellipse from `from` to `to` (radii rx, ry), clockwise on screen, as
/// points along it.
pub(crate) fn quarter(from: Pt, to: Pt, rx: f32, ry: f32) -> Vec<Pt> {
    // its centre is one of the two corners the ends make; clockwise picks which
    let pick = |c: Pt| {
        let a0 = ((from[1] - c[1]) / ry).atan2((from[0] - c[0]) / rx);
        let a1 = ((to[1] - c[1]) / ry).atan2((to[0] - c[0]) / rx);
        let mut d = a1 - a0;
        while d <= -std::f32::consts::PI {
            d += std::f32::consts::TAU;
        }
        while d > std::f32::consts::PI {
            d -= std::f32::consts::TAU;
        }
        (c, a0, d)
    };
    let (c, a0, d) = [pick([to[0], from[1]]), pick([from[0], to[1]])]
        .into_iter()
        .find(|(_, _, d)| *d > 0.0)
        .unwrap_or(pick([to[0], from[1]]));
    (0..=16)
        .map(|i| {
            let a = a0 + d * i as f32 / 16.0;
            [c[0] + rx * a.cos(), c[1] + ry * a.sin()]
        })
        .collect()
}

/// A built-in guide's lines (and the spiral's arcs) for a w × h frame.
fn preset_shapes(preset: &str, w: f32, h: f32) -> (Vec<Seg>, Vec<Vec<Pt>>) {
    let mut lines: Vec<Seg> = Vec::new();
    let mut arcs: Vec<Vec<Pt>> = Vec::new();
    let across = |lines: &mut Vec<Seg>, k: f32| lines.push([w * k, 0.0, w * k, h]);
    let down = |lines: &mut Vec<Seg>, k: f32| lines.push([0.0, h * k, w, h * k]);
    match preset {
        "thirds" => {
            for k in [1.0 / 3.0, 2.0 / 3.0] {
                across(&mut lines, k);
                down(&mut lines, k);
            }
        }
        "phi" => {
            for k in [1.0 - PHI_CUT, PHI_CUT] {
                across(&mut lines, k);
                down(&mut lines, k);
            }
        }
        "cross" => {
            across(&mut lines, 0.5);
            down(&mut lines, 0.5);
            lines.extend([[0.0, 0.0, w, h], [w, 0.0, 0.0, h]]);
        }
        "diagonals" => {
            let m = w.min(h);
            lines.extend([
                [0.0, 0.0, m, m],
                [w, 0.0, w - m, m],
                [0.0, h, m, h - m],
                [w, h, w - m, h - m],
            ]);
        }
        "armature" => {
            let (mx, my) = (w / 2.0, h / 2.0);
            lines.extend([
                [0.0, 0.0, w, h],
                [w, 0.0, 0.0, h],
                [mx, 0.0, w, my],
                [w, my, mx, h],
                [mx, h, 0.0, my],
                [0.0, my, mx, 0.0],
                [0.0, 0.0, w, my],
                [0.0, 0.0, mx, h],
                [w, 0.0, 0.0, my],
                [w, 0.0, mx, h],
                [0.0, h, w, my],
                [0.0, h, mx, 0.0],
                [w, h, 0.0, my],
                [w, h, mx, 0.0],
            ]);
        }
        "safe" => {
            for k in [0.05, 0.1] {
                let (x0, y0, x1, y1) = (w * k, h * k, w * (1.0 - k), h * (1.0 - k));
                lines.extend([
                    [x0, y0, x1, y0],
                    [x1, y0, x1, y1],
                    [x1, y1, x0, y1],
                    [x0, y1, x0, y0],
                ]);
            }
        }
        "triangles" => {
            let foot = |p: Pt| {
                let t = (p[0] * w + p[1] * h) / (w * w + h * h);
                [t * w, t * h]
            };
            let (a, b) = (foot([w, 0.0]), foot([0.0, h]));
            lines.extend([[0.0, 0.0, w, h], [w, 0.0, a[0], a[1]], [0.0, h, b[0], b[1]]]);
        }
        "spiral" => {
            // the golden rectangles cut in turn, a quarter turn of the spiral in each
            let (mut x, mut y, mut rw, mut rh) = (0.0, 0.0, w, h);
            let mut side = if w >= h { 0 } else { 1 };
            for _ in 0..24 {
                if rw <= 1.0 || rh <= 1.0 {
                    break;
                }
                let s = PHI_CUT;
                match side {
                    0 => {
                        let pw = rw * s;
                        arcs.push(quarter([x, y + rh], [x + pw, y], pw, rh));
                        lines.push([x + pw, y, x + pw, y + rh]);
                        x += pw;
                        rw -= pw;
                    }
                    1 => {
                        let ph = rh * s;
                        arcs.push(quarter([x, y], [x + rw, y + ph], rw, ph));
                        lines.push([x, y + ph, x + rw, y + ph]);
                        y += ph;
                        rh -= ph;
                    }
                    2 => {
                        let pw = rw * s;
                        arcs.push(quarter([x + rw, y], [x + rw - pw, y + rh], pw, rh));
                        lines.push([x + rw - pw, y, x + rw - pw, y + rh]);
                        rw -= pw;
                    }
                    _ => {
                        let ph = rh * s;
                        arcs.push(quarter([x + rw, y + rh], [x, y + rh - ph], rw, ph));
                        lines.push([x, y + rh - ph, x + rw, y + rh - ph]);
                        rh -= ph;
                    }
                }
                side = (side + 1) % 4;
            }
        }
        _ => {}
    }
    (lines, arcs)
}

// ---- rulers (the current app's `view-prefs.ts`) ----

/// Canvas pixels in one unit ("px", "in", "cm").
pub fn unit_px(unit: &str, ppi: f32) -> f32 {
    match unit {
        "in" => ppi,
        "cm" => ppi / 2.54,
        _ => 1.0,
    }
}

/// A length for people: "1920 px", "16.26 cm", "6.4 in".
/// `v` with `d` decimals as JavaScript's `toFixed` gives it: an exact tie goes up (away
/// from zero), where Rust's formatting goes to the even digit.
pub fn to_fixed(v: f64, d: usize) -> String {
    let long = format!("{:.*}", d + 30, v.abs());
    let dot = long.find('.').unwrap_or(long.len());
    let rest = &long[dot + 1 + d..];
    if rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0') {
        let k = 10f64.powi(d as i32);
        let up = ((v.abs() * k).trunc() + 1.0) / k;
        return format!("{}{:.*}", if v < 0.0 { "-" } else { "" }, d, up);
    }
    format!("{v:.d$}")
}

pub fn show_length(px: f32, unit: &str, ppi: f32) -> String {
    if unit == "px" {
        return format!("{} px", px.round());
    }
    let v = px as f64 / unit_px(unit, ppi) as f64;
    let s = to_fixed(v, if v < 10.0 { 2 } else { 1 });
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    format!("{s} {unit}")
}

/// A ruler's ticks: where (screen px along it) and, numbered ones, their label. Canvas
/// pixel 0 is at `origin`, one canvas pixel is `scale` screen px (negative: mirrored); the
/// numbers in `unit`, at least `gap` apart on a 1-2-5 step, plain ticks between.
pub fn ruler_ticks(
    origin: f32,
    scale: f32,
    length: f32,
    unit: &str,
    ppi: f32,
    gap: f32,
) -> Vec<(f32, Option<String>)> {
    let per = unit_px(unit, ppi) * scale.abs();
    if !(per > 0.0 && per.is_finite()) || length <= 0.0 {
        return Vec::new();
    }
    let mut step = 10f32.powf((gap / per).log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if step * m * per >= gap {
            step *= m;
            break;
        }
    }
    let sub = if format!("{step}").starts_with('2') {
        4
    } else {
        5
    };
    let minor = step / sub as f32;
    let sign = if scale < 0.0 { -1.0 } else { 1.0 };
    let a = (0.0 - origin) / per * sign;
    let b = (length - origin) / per * sign;
    let (lo, hi) = (a.min(b), a.max(b));
    let first = (lo / minor).ceil() as i64;
    let last = (hi / minor).floor() as i64;
    if last - first > 2000 {
        return Vec::new();
    }
    let decimals = (-(step.log10() + 1e-6).floor()).max(0.0) as usize;
    (first..=last)
        .map(|i| {
            let v = i as f32 * minor;
            let at = origin + v * per * sign;
            let label = (i % sub as i64 == 0)
                .then(|| format!("{:.*}", decimals, (v / step).round() * step));
            (at, label)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // (the current app's guides.test.ts)

    #[test]
    fn perspective_assist_offers_lines_to_the_vanishing_points() {
        let mut g = default_guides(1000.0, 800.0);
        g.perspective = Perspective {
            points: 1,
            vps: vec![[500.0, 300.0], [0.0, 0.0], [0.0, 0.0]],
        };
        let dirs = snap_directions(&g, [100.0, 300.0]);
        assert_eq!(dirs.len(), 2, "{dirs:?}");
        assert!((dirs[0][0] - 1.0).abs() < 1e-5, "straight to the VP");
        assert_eq!(closest_direction(&dirs, [10.0, 1.0]), Some(dirs[0]));
        assert_eq!(closest_direction(&dirs, [1.0, 10.0]), Some([0.0, 1.0]));
    }

    #[test]
    fn assist_on_grids_keeps_strokes_on_their_axes() {
        let mut g = default_guides(1000.0, 800.0);
        assert!(snap_directions(&g, [100.0, 200.0]).is_empty(), "no guide");
        g.grid.on = true;
        let dirs = snap_directions(&g, [100.0, 200.0]);
        assert_eq!(dirs, [[1.0, 0.0], [0.0, 1.0]]);
        assert_eq!(closest_direction(&dirs, [10.0, -3.0]), Some([1.0, 0.0]));
        assert_eq!(closest_direction(&dirs, [-2.0, -10.0]), Some([0.0, 1.0]));
        assert_eq!(
            project([100.0, 200.0], [1.0, 0.0], [150.0, 204.0]),
            [150.0, 200.0]
        );
        g.grid.kind = "isometric".into();
        let dirs = snap_directions(&g, [100.0, 200.0]);
        assert_eq!(dirs.len(), 3);
        let angle = |d: Pt| {
            let u = closest_direction(&dirs, d).unwrap();
            let a = u[1].atan2(u[0]).to_degrees().round() as i32;
            if a > 90 { a - 180 } else { a }
        };
        assert_eq!(angle([1.0, 12.0]), 90);
        assert_eq!(angle([10.0, -5.0]), -30);
        assert_eq!(angle([10.0, 7.0]), 30);
        assert_eq!(angle([-10.0, 5.0]), -30);
    }

    #[test]
    fn the_ruler_within_reach_and_the_grids_drawn() {
        let mut g = default_guides(1000.0, 800.0);
        g.ruler = Ruler {
            on: true,
            a: [200.0, 300.0],
            b: [700.0, 300.0],
        };
        let (o, u) = ruler_line(&g, [400.0, 310.0], 20.0).unwrap();
        assert_eq!((o, u), ([400.0, 300.0], [1.0, 0.0]));
        assert!(ruler_line(&g, [400.0, 360.0], 20.0).is_none());
        assert!(ruler_line(&g, [760.0, 300.0], 20.0).is_none());
        g.grid = Grid {
            on: true,
            kind: "square".into(),
            size: 100.0,
            unit: "px".into(),
            colour: None,
            opacity: 1.0,
            thickness: 1.0,
        };
        assert_eq!(grid_lines(&g, 800.0, 600.0).len(), 7 + 5);
        g.grid.kind = "isometric".into();
        assert!(grid_lines(&g, 800.0, 600.0).len() > 20);
        // a grid crossing is on its lines
        let s = snap_to_grid(&g, [333.0, 222.0]);
        assert!((s[0] / 100.0 - (s[0] / 100.0).round()).abs() < 1e-4);
    }

    #[test]
    fn start_centred_and_centre_guides_puts_points_back() {
        let g = default_guides(1000.0, 800.0);
        assert_eq!(g.symmetry.c, [500.0, 400.0]);
        assert_eq!(g.perspective.vps[0], [500.0, 320.0]);
        let two = vp_layout(2, 1000.0, 800.0);
        assert!((two[0][0] + two[1][0] - 1000.0).abs() < 1e-3);
        assert_eq!(two[0][1], two[1][1]);
        let mut moved = with_perspective(&g, 2, 1000.0, 800.0);
        moved.symmetry = Symmetry {
            mode: "vertical".into(),
            n: 6.0,
            c: [120.0, 80.0],
            mirror: false,
            rotational: false,
            angle: 0.0,
        };
        moved.perspective.vps[0] = [10.0, 10.0];
        let c = centred(&moved, 1000.0, 800.0);
        assert_eq!(c.symmetry.c, [500.0, 400.0]);
        assert_eq!(c.symmetry.mode, "vertical");
        assert_eq!(c.perspective.points, 2);
        assert_eq!(c.perspective.vps, vp_layout(2, 1000.0, 800.0));
        // moved points stay when switching perspective
        assert_eq!(
            with_perspective(&moved, 3, 1000.0, 800.0).perspective.vps,
            moved.perspective.vps
        );
        // the old start below the canvas is laid out again
        let mut old = g.clone();
        old.perspective = Perspective {
            points: 3,
            vps: old_layout(1000.0, 800.0),
        };
        assert_eq!(
            with_perspective(&old, 3, 1000.0, 800.0).perspective.vps,
            vp_layout(3, 1000.0, 800.0)
        );
    }

    #[test]
    fn read_back_from_a_project_only_when_whole() {
        let g = default_guides(1000.0, 800.0);
        let v = serde_json::to_value(&g).unwrap();
        assert_eq!(read_guides(&v), Some(g.clone()));
        let mut bad = v.clone();
        bad["symmetry"]["mode"] = "sideways".into();
        assert_eq!(read_guides(&bad), None);
        let mut bad = v.clone();
        bad["ruler"]["a"] = serde_json::json!([0, "x"]);
        assert_eq!(read_guides(&bad), None);
        assert_eq!(read_guides(&serde_json::Value::Null), None);
        // a project from before composition guides: none
        let mut old = v.clone();
        old.as_object_mut().unwrap().remove("composition");
        assert_eq!(read_guides(&old).unwrap().composition.preset, "off");
    }

    #[test]
    fn a_point_off_the_canvas_gets_a_handle_on_its_edge() {
        let (pin, a) = edge_pin([500.0, 2000.0], 1000.0, 800.0, 10.0).unwrap();
        assert!((pin[0] - 500.0).abs() < 1e-3 && (pin[1] - 790.0).abs() < 1e-3);
        assert!((a - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!(edge_pin([10.0, 10.0], 1000.0, 800.0, 0.0).is_none());
        for p in vp_layout(3, 1000.0, 800.0) {
            assert!(
                edge_pin(p, 1000.0, 800.0, 0.0).is_none(),
                "{p:?} on the canvas"
            );
        }
    }

    #[test]
    fn rulers_count_in_their_units() {
        assert_eq!(show_length(1920.4, "px", 300.0), "1920 px");
        // (one decimal from 10 on, as the current app's `toFixed`)
        assert_eq!(show_length(1920.0, "cm", 300.0), "16.3 cm");
        assert_eq!(show_length(900.0, "cm", 300.0), "7.62 cm");
        assert_eq!(show_length(1920.0, "in", 300.0), "6.4 in");
        // at 100 %: numbers every 100 px (60 px apart at least), 5 ticks between
        let t = ruler_ticks(0.0, 1.0, 1000.0, "px", 300.0, 60.0);
        let labels: Vec<&str> = t.iter().filter_map(|(_, l)| l.as_deref()).collect();
        assert_eq!(&labels[..3], ["0", "100", "200"]);
        assert_eq!(t[1].0, 20.0);
        // zoomed out to a quarter: every 500 px
        let t = ruler_ticks(0.0, 0.25, 1000.0, "px", 300.0, 60.0);
        let labels: Vec<&str> = t.iter().filter_map(|(_, l)| l.as_deref()).collect();
        assert_eq!(labels[1], "500");
        // mirrored: the numbers count the other way
        let t = ruler_ticks(1000.0, -1.0, 1000.0, "px", 300.0, 60.0);
        assert!(
            t.iter()
                .any(|(at, l)| *at == 900.0 && l.as_deref() == Some("100"))
        );
    }

    #[test]
    fn composition_guides_fill_their_frame() {
        let mut c = no_composition();
        c.preset = "thirds".into();
        let l = composition_lines(&c, 900.0, 600.0);
        assert_eq!(l.len(), 4);
        assert!(l.iter().any(|p| (p[0][0] - 300.0).abs() < 1e-3));
        c.preset = "spiral".into();
        let s = composition_lines(&c, 1618.0, 1000.0);
        // the first quarter turn starts at the bottom left and reaches the first cut's top
        let first_arc = s.iter().find(|p| p.len() > 2).unwrap();
        assert!((first_arc[0][0] - 0.0).abs() < 1.0 && (first_arc[0][1] - 1000.0).abs() < 1.0);
        let end = first_arc[first_arc.len() - 1];
        assert!(
            (end[0] - 1000.0).abs() < 2.0 && end[1].abs() < 1.0,
            "{end:?}"
        );
        // placed: half size in the middle
        c.preset = "cross".into();
        c.scale = Some(0.5);
        assert_eq!(
            composition_frame(&c, 800.0, 600.0),
            [200.0, 150.0, 400.0, 300.0]
        );
        assert!(
            read_composition(Some(
                &serde_json::json!({"preset": "nope", "flipX": false, "flipY": false})
            ))
            .preset
                == "off"
        );
    }
}

#[cfg(test)]
mod qa_fixes {
    use super::*;

    #[test]
    fn ties_round_up_and_compositions_read_field_by_field() {
        // (batch 6 QA) 14904 px at 96 ppi is 155.25 in: JS shows 155.3
        assert_eq!(show_length(14904.0, "in", 96.0), "155.3 in");
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(to_fixed(1.005, 2), "1.00", "not a tie in binary");
        assert_eq!(to_fixed(2.5, 0), "3");
        let c = read_composition(Some(&serde_json::json!({"preset": "thirds"})));
        assert_eq!(
            (c.preset.as_str(), c.flip_x, c.offset),
            ("thirds", false, Some([0.0, 0.0]))
        );
        let c = read_composition(Some(
            &serde_json::json!({"preset": "thirds", "offset": 3, "flipY": true}),
        ));
        assert_eq!((c.flip_y, c.offset), (true, Some([0.0, 0.0])));
        assert_eq!(
            read_composition(Some(&serde_json::json!({"preset": "nope"}))).preset,
            "off"
        );
    }
}

#[cfg(test)]
mod s18_t46 {
    use super::*;

    /// The newer symmetry and grid settings: saved and read back, an older file without them
    /// reads as before, odd values are kept in range, and mm reads back as mm.
    #[test]
    fn symmetry_and_grid_settings_read_back_and_stay_in_range() {
        let mut g = default_guides(1000.0, 800.0);
        g.symmetry.mode = "radial".into();
        g.symmetry.n = 24.0;
        g.symmetry.mirror = true;
        g.symmetry.angle = 30.0;
        g.grid.unit = "mm".into();
        g.grid.colour = Some("#ff8800".into());
        g.grid.opacity = 0.4;
        g.grid.thickness = 2.0;
        let v = serde_json::to_value(&g).unwrap();
        assert_eq!(read_guides(&v).unwrap(), g);
        // an older file: none of the new keys, plain behaviour
        let mut old = v.clone();
        for k in ["mirror", "rotational", "angle"] {
            old["symmetry"].as_object_mut().unwrap().remove(k);
        }
        for k in ["unit", "colour", "opacity", "thickness"] {
            old["grid"].as_object_mut().unwrap().remove(k);
        }
        let o = read_guides(&old).unwrap();
        assert!(!o.symmetry.mirror && !o.symmetry.rotational && o.symmetry.angle == 0.0);
        assert_eq!(
            (o.grid.unit.as_str(), o.grid.opacity, o.grid.thickness),
            ("px", 1.0, 1.0)
        );
        // (and the defaults aren't written out)
        let plain = serde_json::to_value(default_guides(10.0, 10.0)).unwrap();
        assert!(plain["grid"].get("unit").is_none() && plain["symmetry"].get("mirror").is_none());
        // out of range
        let mut odd = v.clone();
        odd["symmetry"]["n"] = 90.0.into();
        odd["symmetry"]["angle"] = 400.0.into();
        odd["grid"]["unit"] = "furlong".into();
        odd["grid"]["opacity"] = 7.0.into();
        let o = read_guides(&odd).unwrap();
        assert_eq!(o.symmetry.n, MOST_PARTS);
        assert!((o.symmetry.angle - 40.0).abs() < 1e-3);
        assert_eq!(o.grid.unit, "px");
        assert_eq!(o.grid.opacity, 1.0);
        // 10 mm at 300 ppi is 118.1 px, and back
        let px = to_px(10.0, "mm", 300.0);
        assert!((px - 118.11).abs() < 0.01, "{px}");
        assert!((from_px(px, "mm", 300.0) - 10.0).abs() < 1e-4);
        assert_eq!(to_px(50.0, "px", 300.0), 50.0);
        // the axes turn with the axis
        let mut v = default_guides(1000.0, 800.0);
        v.symmetry.mode = "vertical".into();
        v.symmetry.angle = 90.0;
        let a = symmetry_axes(&v, 1000.0, 800.0)[0];
        // (upright turned a quarter round: across)
        assert!((a[1] - a[3]).abs() < 1.0, "{a:?}");
        // a mirrored radial with an odd count draws an even number of spokes
        v.symmetry.mode = "radial".into();
        v.symmetry.n = 5.0;
        v.symmetry.mirror = true;
        assert_eq!(symmetry_axes(&v, 1000.0, 800.0).len(), 6);
    }
}

#[cfg(test)]
mod s18_t46_axes {
    use super::*;

    /// The kaleidoscope's drawn lines are its mirror lines: a point mirrored across any
    /// line drawn is one of the stroke's copies (any count, any axis).
    #[test]
    fn the_lines_drawn_are_where_strokes_are_mirrored() {
        let (w, h) = (1000.0, 800.0);
        for n in 2..=12 {
            for angle in [0.0f32, 15.0, -40.0] {
                let mut g = default_guides(w, h);
                g.symmetry.mode = "radial".into();
                g.symmetry.mirror = true;
                g.symmetry.n = n as f32;
                g.symmetry.angle = angle;
                let [cx, cy] = g.symmetry.c;
                let sym = brush::Symmetry {
                    mode: brush::SymmetryMode::Radial(n),
                    cx,
                    cy,
                    angle: angle.to_radians(),
                    rotational: false,
                };
                let p = (cx + 130.0, cy + 47.0);
                let copies = sym.copies(p.0, p.1);
                for l in symmetry_axes(&g, w, h) {
                    let a = (l[3] - l[1]).atan2(l[2] - l[0]);
                    let (dx, dy) = (p.0 - cx, p.1 - cy);
                    let (s, c) = ((2.0 * a).sin(), (2.0 * a).cos());
                    let m = (cx + dx * c + dy * s, cy + dx * s - dy * c);
                    let on = (m.0 - p.0).hypot(m.1 - p.1) < 0.01
                        || copies.iter().any(|q| (q.0 - m.0).hypot(q.1 - m.1) < 0.05);
                    assert!(
                        on,
                        "n {n}, axis {angle}°: the line at {}° isn't a mirror",
                        a.to_degrees()
                    );
                }
            }
        }
        // a 2-part kaleidoscope mirrors left to right, as its upright line shows
        let sym = brush::Symmetry {
            mode: brush::SymmetryMode::Radial(2),
            cx: 100.0,
            cy: 100.0,
            angle: 0.0,
            rotational: false,
        };
        let c = sym.copies(130.0, 70.0);
        assert!(
            (c[0].0 - 70.0).abs() < 1e-3 && (c[0].1 - 70.0).abs() < 1e-3,
            "{c:?}"
        );
        // the grid's sizes never round to nothing
        assert_eq!(grid_step(0.004, "in"), 0.01);
        assert_eq!(grid_step(0.37, "cm"), 0.37);
        assert_eq!(grid_step(10.04, "mm"), 10.0);
    }
}
