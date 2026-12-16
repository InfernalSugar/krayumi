//! Layer styles: a stroke (outline), drop shadow and outer glow drawn around a
//! layer's paint without changing it. Rendered from the layer's tiles into new
//! tiles that show in its place; the canvas keeps them per layer and redraws
//! only around what changed (see `Painter::flush`).

use hokusai::tile::empty_tile;
use hokusai::{TILE_SIZE, TilePixels};

use crate::TileMap;
use crate::layers::{mask_value, premul_fix15, unpremul_srgb};

/// Where a stroke sits on the paint's edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StrokePosition {
    #[default]
    Outside,
    Inside,
    Centre,
}

impl StrokePosition {
    pub fn as_str(self) -> &'static str {
        match self {
            StrokePosition::Outside => "outside",
            StrokePosition::Inside => "inside",
            StrokePosition::Centre => "centre",
        }
    }
}

/// An outline around the paint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub on: bool,
    /// px, 1–100
    pub size: f32,
    /// sRGB 0–1
    pub colour: [f32; 3],
    pub position: StrokePosition,
    /// 0–1
    pub opacity: f32,
}

/// A soft copy of the paint's shape, offset away from the light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub on: bool,
    pub colour: [f32; 3],
    pub opacity: f32,
    /// where the light comes from, degrees anticlockwise from the right (120 =
    /// upper left: the shadow falls down and to the right)
    pub angle: f32,
    /// px, 0–200
    pub distance: f32,
    /// softness, px, 0–100
    pub blur: f32,
}

/// A soft halo around the paint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glow {
    pub on: bool,
    pub colour: [f32; 3],
    /// px, 1–100
    pub size: f32,
    pub opacity: f32,
}

/// The effects inside the paint (Photoshop's other layer styles): each clipped to the
/// paint, over it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inner {
    /// a shadow cast inward from the edge, away from the light
    pub shadow: Shadow,
    /// a soft light along the inside of the edge
    pub glow: Glow,
    /// raised edges, lit from the light's angle
    pub bevel: Bevel,
    /// soft satin-like folds
    pub satin: Satin,
    /// the paint all one colour
    pub colour: Overlay,
    /// the paint shaded from one colour to another along an angle
    pub gradient: Gradient,
    /// the paint covered with a pattern
    pub pattern: Pattern,
}

/// Bevel and emboss.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bevel {
    pub on: bool,
    /// px, 1–50
    pub size: f32,
    /// where the light comes from, degrees anticlockwise from the right
    pub angle: f32,
    /// 0–1
    pub opacity: f32,
    /// how steep the edges look, 0.1–5
    pub depth: f32,
}

/// Satin: a colour where the paint's shape, shifted both ways by `distance` along
/// `angle` and softened by `size`, doesn't match itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Satin {
    pub on: bool,
    pub colour: [f32; 3],
    pub opacity: f32,
    pub angle: f32,
    /// px, 0–100
    pub distance: f32,
    /// softness, px, 0–100
    pub size: f32,
}

/// A colour overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlay {
    pub on: bool,
    pub colour: [f32; 3],
    pub opacity: f32,
}

/// A gradient overlay: `from` to `to` across the canvas along `angle`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub on: bool,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub angle: f32,
    pub opacity: f32,
}

/// The patterns a pattern overlay can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PatternKind {
    #[default]
    Dots,
    Stripes,
    Checks,
    Grid,
}

impl PatternKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PatternKind::Dots => "dots",
            PatternKind::Stripes => "stripes",
            PatternKind::Checks => "checks",
            PatternKind::Grid => "grid",
        }
    }

    /// How much of the pattern covers canvas pixel (x, y), 0–1, cells `scale` px.
    pub(crate) fn cover(self, x: f32, y: f32, scale: f32) -> f32 {
        let (u, v) = ((x / scale).rem_euclid(1.0), (y / scale).rem_euclid(1.0));
        let soft = |d: f32| (d * scale + 0.5).clamp(0.0, 1.0);
        match self {
            PatternKind::Dots => {
                let d = 0.3 - ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
                soft(d)
            }
            PatternKind::Stripes => soft(0.25 - (u - 0.5).abs()),
            PatternKind::Checks => {
                let (cx, cy) = ((x / scale).floor() as i64, (y / scale).floor() as i64);
                ((cx + cy).rem_euclid(2)) as f32
            }
            PatternKind::Grid => {
                let line = 1.0 / scale;
                soft(line - u.min(1.0 - u)).max(soft(line - v.min(1.0 - v)))
            }
        }
    }
}

/// A pattern overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pattern {
    pub on: bool,
    pub kind: PatternKind,
    /// the pattern's cell, px, 2–200
    pub scale: f32,
    pub colour: [f32; 3],
    pub opacity: f32,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            shadow: Shadow {
                on: false,
                colour: [0.0; 3],
                opacity: 0.5,
                angle: 120.0,
                distance: 5.0,
                blur: 5.0,
            },
            glow: Glow {
                on: false,
                colour: [1.0, 237.0 / 255.0, 135.0 / 255.0],
                size: 10.0,
                opacity: 0.75,
            },
            bevel: Bevel {
                on: false,
                size: 6.0,
                angle: 120.0,
                opacity: 0.75,
                depth: 1.0,
            },
            satin: Satin {
                on: false,
                colour: [0.0; 3],
                opacity: 0.5,
                angle: 19.0,
                distance: 11.0,
                size: 14.0,
            },
            colour: Overlay {
                on: false,
                colour: [1.0, 0.0, 0.0],
                opacity: 1.0,
            },
            gradient: Gradient {
                on: false,
                from: [0.0; 3],
                to: [1.0; 3],
                angle: 90.0,
                opacity: 1.0,
            },
            pattern: Pattern {
                on: false,
                kind: PatternKind::Dots,
                scale: 12.0,
                colour: [0.0; 3],
                opacity: 0.5,
            },
        }
    }
}

impl Inner {
    /// Any effect on.
    pub fn any(&self) -> bool {
        self.shadow.on
            || self.glow.on
            || self.bevel.on
            || self.satin.on
            || self.colour.on
            || self.gradient.on
            || self.pattern.on
    }

    /// The inner shadow's offset in whole pixels (away from the light).
    fn offset(&self) -> (i64, i64) {
        let a = self.shadow.angle.to_radians();
        (
            (-a.cos() * self.shadow.distance).round() as i64,
            (a.sin() * self.shadow.distance).round() as i64,
        )
    }

    /// How far (px) outside the paint these effects read.
    fn reach(&self) -> i64 {
        let mut r = 0;
        if self.shadow.on {
            let (ox, oy) = self.offset();
            r = r.max(ox.abs().max(oy.abs()) + spread(self.shadow.blur) + 1);
        }
        if self.glow.on {
            r = r.max(spread(self.glow.size) + 1);
        }
        if self.bevel.on {
            r = r.max(spread(self.bevel.size) + 2);
        }
        if self.satin.on {
            r = r.max(self.satin.distance.ceil() as i64 + spread(self.satin.size) + 1);
        }
        r
    }

    /// From the inner effects' numbers (see [`LayerStyle::from_numbers`]).
    fn from_numbers(n: &[f32]) -> Self {
        let rgb = |i: usize| [n[i], n[i + 1], n[i + 2]].map(|v| v.clamp(0.0, 1.0));
        let unit = |v: f32| v.clamp(0.0, 1.0);
        Self {
            shadow: Shadow {
                on: n[0] != 0.0,
                colour: rgb(1),
                opacity: unit(n[4]),
                angle: n[5].rem_euclid(360.0),
                distance: n[6].clamp(0.0, 200.0),
                blur: n[7].clamp(0.0, 100.0),
            },
            glow: Glow {
                on: n[8] != 0.0,
                colour: rgb(9),
                size: n[12].clamp(1.0, 100.0),
                opacity: unit(n[13]),
            },
            bevel: Bevel {
                on: n[14] != 0.0,
                size: n[15].clamp(1.0, 50.0),
                angle: n[16].rem_euclid(360.0),
                opacity: unit(n[17]),
                depth: n[18].clamp(0.1, 5.0),
            },
            satin: Satin {
                on: n[19] != 0.0,
                colour: rgb(20),
                opacity: unit(n[23]),
                angle: n[24].rem_euclid(360.0),
                distance: n[25].clamp(0.0, 100.0),
                size: n[26].clamp(0.0, 100.0),
            },
            colour: Overlay {
                on: n[27] != 0.0,
                colour: rgb(28),
                opacity: unit(n[31]),
            },
            gradient: Gradient {
                on: n[32] != 0.0,
                from: rgb(33),
                to: rgb(36),
                angle: n[39].rem_euclid(360.0),
                opacity: unit(n[40]),
            },
            pattern: Pattern {
                on: n[41] != 0.0,
                kind: match n[42] as i32 {
                    1 => PatternKind::Stripes,
                    2 => PatternKind::Checks,
                    3 => PatternKind::Grid,
                    _ => PatternKind::Dots,
                },
                scale: n[43].clamp(2.0, 200.0),
                colour: rgb(44),
                opacity: unit(n[47]),
            },
        }
    }

    /// The inner effects' JSON fields (no braces), as the app's layer style has them.
    fn json_fields(&self) -> String {
        let hex = |c: [f32; 3]| {
            let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            format!("\"#{:02x}{:02x}{:02x}\"", b[0], b[1], b[2])
        };
        let num = |v: f32| (v * 1000.0).round() / 1000.0;
        let (s, g, b, sa, c, gr, p) = (
            &self.shadow,
            &self.glow,
            &self.bevel,
            &self.satin,
            &self.colour,
            &self.gradient,
            &self.pattern,
        );
        format!(
            r#""innerShadow":{{"on":{},"colour":{},"opacity":{},"angle":{},"distance":{},"blur":{}}},"innerGlow":{{"on":{},"colour":{},"size":{},"opacity":{}}},"bevel":{{"on":{},"size":{},"angle":{},"opacity":{},"depth":{}}},"satin":{{"on":{},"colour":{},"opacity":{},"angle":{},"distance":{},"size":{}}},"colourOverlay":{{"on":{},"colour":{},"opacity":{}}},"gradientOverlay":{{"on":{},"from":{},"to":{},"angle":{},"opacity":{}}},"patternOverlay":{{"on":{},"kind":"{}","scale":{},"colour":{},"opacity":{}}}"#,
            s.on,
            hex(s.colour),
            num(s.opacity),
            num(s.angle),
            num(s.distance),
            num(s.blur),
            g.on,
            hex(g.colour),
            num(g.size),
            num(g.opacity),
            b.on,
            num(b.size),
            num(b.angle),
            num(b.opacity),
            num(b.depth),
            sa.on,
            hex(sa.colour),
            num(sa.opacity),
            num(sa.angle),
            num(sa.distance),
            num(sa.size),
            c.on,
            hex(c.colour),
            num(c.opacity),
            gr.on,
            hex(gr.from),
            hex(gr.to),
            num(gr.angle),
            num(gr.opacity),
            p.on,
            p.kind.as_str(),
            num(p.scale),
            hex(p.colour),
            num(p.opacity),
        )
    }
}

/// A smart filter: a filter kept on the layer (Photoshop's smart filters, Krita's filter
/// masks), redrawn from its paint whenever it changes; its settings as the apps pass a
/// filter (`kind` of [`crate::filters::KINDS`], four numbers, grey, pattern).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmartFilter {
    pub on: bool,
    pub kind: usize,
    pub parts: [f32; 4],
    pub mono: bool,
    pub seed: u32,
}

impl SmartFilter {
    /// The filter it is (None: an unknown kind).
    pub fn filter(&self) -> Option<crate::filters::Filter> {
        let kind = crate::filters::KINDS.get(self.kind)?;
        crate::filters::Filter::from_parts(kind, self.parts, self.mono, self.seed)
    }
}

/// How many smart filters a layer can have.
pub const SMART_FILTERS: usize = 4;
/// Numbers a smart filter takes: on, kind, four settings, grey, pattern.
const SMART_NUMBERS: usize = 8;

/// A layer's style. Each effect keeps its settings while it's off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerStyle {
    pub stroke: Stroke,
    pub shadow: Shadow,
    pub glow: Glow,
    /// the effects inside the paint
    pub inner: Inner,
    /// smart filters, applied to the paint in order before the effects
    pub filters: [Option<SmartFilter>; SMART_FILTERS],
    /// keyframed motion on this frame (the apps set it from the layer's keys as frames
    /// show; never saved or shared with the style)
    pub motion: Option<Motion>,
    /// a screentone: the paint shown as a manga tone, before the other effects (see
    /// [`crate::tone`]; saved in the style's JSON as `"tone"`, not in its numbers)
    pub tone: Option<crate::tone::Tone>,
}

/// Less blur than this on a motion is none.
pub const BLUR_MIN: f32 = 0.05;
/// The most blur a motion key gives, px.
pub const BLUR_MAX: f32 = 100.0;

/// A layer moved, turned, sized, faded and blurred as it shows (keyframed properties):
/// about the canvas's middle, nothing about its paint changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// 0–1
    pub opacity: f32,
    /// px across and down
    pub dx: f32,
    pub dy: f32,
    /// 1 = as it is
    pub scale: f32,
    /// degrees, anticlockwise (screen y down)
    pub angle: f32,
    /// a Gaussian blur over the moved layer, px (σ, as Photoshop's Radius; 0: sharp)
    pub blur: f32,
}

impl Motion {
    pub const NONE: Motion = Motion {
        opacity: 1.0,
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        angle: 0.0,
        blur: 0.0,
    };

    /// Changes nothing.
    pub fn is_none(&self) -> bool {
        (self.opacity - 1.0).abs() < 1e-4
            && self.dx.abs() < 1e-3
            && self.dy.abs() < 1e-3
            && (self.scale - 1.0).abs() < 1e-4
            && self.angle.abs() < 1e-3
            && self.blur < BLUR_MIN
    }
}

#[allow(clippy::needless_range_loop)]
/// The layer's tiles moved as `m` says on a `w`×`h` canvas (each pixel read back through
/// the motion, between pixels), faded by its opacity.
pub fn move_tiles(colour: &TileMap, m: &Motion, (w, h): (u32, u32)) -> TileMap {
    if colour.is_empty() || m.opacity <= 0.0 || m.scale.abs() < 1e-4 {
        return TileMap::new();
    }
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (s, c) = m.angle.to_radians().sin_cos();
    let k = 1.0 / m.scale;
    // canvas point → where it comes from: back through the shift, the turn and the size
    let from = |x: f32, y: f32| -> (f32, f32) {
        let (ux, uy) = (x - cx - m.dx, y - cy - m.dy);
        // (screen y down: an anticlockwise turn back is clockwise on screen)
        let (rx, ry) = (ux * c - uy * s, ux * s + uy * c);
        (cx + rx * k, cy + ry * k)
    };
    let get = |x: i64, y: i64| -> [f32; 4] {
        let key = (x.div_euclid(TS) as i32, y.div_euclid(TS) as i32);
        colour.get(&key).map_or([0.0; 4], |t| {
            t[y.rem_euclid(TS) as usize][x.rem_euclid(TS) as usize].map(|v| v as f32)
        })
    };
    let keys: Vec<(i32, i32)> = (0..h.div_ceil(TILE_SIZE as u32) as i32)
        .flat_map(|ty| (0..w.div_ceil(TILE_SIZE as u32) as i32).map(move |tx| (tx, ty)))
        .collect();
    let op = m.opacity.min(1.0);
    let one = |&(tx, ty): &(i32, i32)| -> Option<((i32, i32), Box<TilePixels>)> {
        let mut t = empty_tile();
        let mut any = false;
        for py in 0..TILE_SIZE {
            for px in 0..TILE_SIZE {
                let (x, y) = (tx as i64 * TS + px as i64, ty as i64 * TS + py as i64);
                let (sx, sy) = from(x as f32 + 0.5, y as f32 + 0.5);
                let (fx, fy) = (sx - 0.5, sy - 0.5);
                let (ix, iy) = (fx.floor(), fy.floor());
                let (ax, ay) = (fx - ix, fy - iy);
                let (ix, iy) = (ix as i64, iy as i64);
                let (a, b) = (get(ix, iy), get(ix + 1, iy));
                let (cc, d) = (get(ix, iy + 1), get(ix + 1, iy + 1));
                let mut v = [0u16; 4];
                for i in 0..4 {
                    let top = a[i] + (b[i] - a[i]) * ax;
                    let bot = cc[i] + (d[i] - cc[i]) * ax;
                    v[i] = ((top + (bot - top) * ay) * op).round().clamp(0.0, 32768.0) as u16;
                }
                any |= v[3] > 0;
                t[py][px] = v;
            }
        }
        any.then_some(((tx, ty), t))
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        keys.par_iter().filter_map(one).collect()
    }
    #[cfg(target_arch = "wasm32")]
    keys.iter().filter_map(one).collect()
}

impl Default for LayerStyle {
    fn default() -> Self {
        Self {
            stroke: Stroke {
                on: false,
                size: 4.0,
                colour: [0.0; 3],
                position: StrokePosition::Outside,
                opacity: 1.0,
            },
            shadow: Shadow {
                on: false,
                colour: [0.0; 3],
                opacity: 0.5,
                angle: 120.0,
                distance: 10.0,
                blur: 8.0,
            },
            glow: Glow {
                on: false,
                colour: [1.0, 237.0 / 255.0, 135.0 / 255.0],
                size: 12.0,
                opacity: 0.75,
            },
            inner: Inner::default(),
            filters: [None; SMART_FILTERS],
            motion: None,
            tone: None,
        }
    }
}

/// How many numbers [`LayerStyle::from_numbers`] reads: the stroke, shadow and glow
/// ([`NUMBERS_OUTER`]), then the effects inside the paint.
pub const NUMBERS: usize = 69;
/// [`NUMBERS`] and the smart filters' (an app that sends smart filters sends this many).
pub const NUMBERS_FILTERS: usize = NUMBERS + SMART_FILTERS * SMART_NUMBERS;
/// The stroke's, shadow's and glow's numbers (an app that knows no inner effects sends
/// just these).
pub const NUMBERS_OUTER: usize = 21;

const TS: i64 = TILE_SIZE as i64;

impl LayerStyle {
    /// Every colour the style holds through `f` (sRGB-curve 0–1 numbers: a change of
    /// colour space).
    pub fn map_colours(&mut self, f: impl Fn([f32; 3]) -> [f32; 3]) {
        let i = &mut self.inner;
        for c in [
            &mut self.stroke.colour,
            &mut self.shadow.colour,
            &mut self.glow.colour,
            &mut i.shadow.colour,
            &mut i.glow.colour,
            &mut i.satin.colour,
            &mut i.colour.colour,
            &mut i.gradient.from,
            &mut i.gradient.to,
            &mut i.pattern.colour,
        ] {
            *c = f(*c);
        }
        if let Some(t) = &mut self.tone {
            t.colour = f(t.colour);
        }
    }

    /// Any effect on.
    pub fn any(&self) -> bool {
        self.stroke.on
            || self.shadow.on
            || self.glow.on
            || self.inner.any()
            || self.filtered()
            || self.motion.is_some_and(|m| !m.is_none())
            || self.tone.is_some()
    }

    /// Any smart filter on.
    pub fn filtered(&self) -> bool {
        self.filters
            .iter()
            .flatten()
            .any(|f| f.on && f.filter().is_some())
    }

    /// Read from numbers (how the app passes it): stroke on, size, r, g, b,
    /// position (0 outside, 1 inside, 2 centre), opacity; shadow on, r, g, b,
    /// opacity, angle, distance, blur; glow on, r, g, b, size, opacity. On = not
    /// 0, colours 0–1. Out-of-range values are clamped; `None` if the count is wrong.
    ///
    /// Then (when there are [`NUMBERS`] of them) the inner effects: inner shadow on, r, g,
    /// b, opacity, angle, distance, blur; inner glow on, r, g, b, size, opacity; bevel on,
    /// size, angle, opacity, depth; satin on, r, g, b, opacity, angle, distance, size;
    /// colour overlay on, r, g, b, opacity; gradient overlay on, r, g, b (from), r, g, b
    /// (to), angle, opacity; pattern overlay on, kind (0 dots, 1 stripes, 2 checks, 3
    /// grid), scale, r, g, b, opacity.
    pub fn from_numbers(n: &[f32]) -> Option<Self> {
        if ![NUMBERS_OUTER, NUMBERS, NUMBERS_FILTERS].contains(&n.len())
            || n.iter().any(|v| !v.is_finite())
        {
            return None;
        }
        let mut filters = [None; SMART_FILTERS];
        if n.len() == NUMBERS_FILTERS {
            for (i, f) in filters.iter_mut().enumerate() {
                let m = &n[NUMBERS + i * SMART_NUMBERS..NUMBERS + (i + 1) * SMART_NUMBERS];
                // (kind −1: no filter in this place)
                if m[1] < 0.0 || m[1] as usize >= crate::filters::KINDS.len() {
                    continue;
                }
                *f = Some(SmartFilter {
                    on: m[0] != 0.0,
                    kind: m[1] as usize,
                    parts: [m[2], m[3], m[4], m[5]],
                    mono: m[6] != 0.0,
                    seed: m[7].max(0.0) as u32,
                });
            }
        }
        let inner = if n.len() >= NUMBERS {
            Inner::from_numbers(&n[NUMBERS_OUTER..])
        } else {
            Inner::default()
        };
        let rgb = |i: usize| [n[i], n[i + 1], n[i + 2]].map(|v| v.clamp(0.0, 1.0));
        let unit = |v: f32| v.clamp(0.0, 1.0);
        Some(Self {
            stroke: Stroke {
                on: n[0] != 0.0,
                size: n[1].clamp(1.0, 100.0),
                colour: rgb(2),
                position: match n[5] as i32 {
                    1 => StrokePosition::Inside,
                    2 => StrokePosition::Centre,
                    _ => StrokePosition::Outside,
                },
                opacity: unit(n[6]),
            },
            shadow: Shadow {
                on: n[7] != 0.0,
                colour: rgb(8),
                opacity: unit(n[11]),
                angle: n[12].rem_euclid(360.0),
                distance: n[13].clamp(0.0, 200.0),
                blur: n[14].clamp(0.0, 100.0),
            },
            glow: Glow {
                on: n[15] != 0.0,
                colour: rgb(16),
                size: n[19].clamp(1.0, 100.0),
                opacity: unit(n[20]),
            },
            inner,
            filters,
            motion: None,
            tone: None,
        })
    }

    /// As JSON for the app (colours as #rrggbb). The inner effects go in only when one of
    /// them is on, so a style without them reads as it always has.
    pub fn json(&self) -> String {
        let mut out = self.json_outer();
        if self.inner.any() {
            out = format!("{},{}}}", &out[..out.len() - 1], self.inner.json_fields());
        }
        // smart filters, while there are any
        let list: Vec<String> = self
            .filters
            .iter()
            .flatten()
            .filter_map(|f| {
                let kind = crate::filters::KINDS.get(f.kind)?;
                let num = |v: f32| (v * 1000.0).round() / 1000.0;
                Some(format!(
                    r#"{{"on":{},"kind":"{}","a":{},"b":{},"c":{},"d":{},"mono":{},"seed":{}}}"#,
                    f.on,
                    kind,
                    num(f.parts[0]),
                    num(f.parts[1]),
                    num(f.parts[2]),
                    num(f.parts[3]),
                    f.mono,
                    f.seed
                ))
            })
            .collect();
        if !list.is_empty() {
            out = format!(
                "{},\"filters\":[{}]}}",
                &out[..out.len() - 1],
                list.join(",")
            );
        }
        // a screentone, while there is one
        if let Some(t) = &self.tone {
            out = format!("{},\"tone\":\"{}\"}}", &out[..out.len() - 1], t.spec());
        }
        out
    }

    fn json_outer(&self) -> String {
        let hex = |c: [f32; 3]| {
            let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            format!("\"#{:02x}{:02x}{:02x}\"", b[0], b[1], b[2])
        };
        let num = |v: f32| (v * 1000.0).round() / 1000.0;
        let (s, d, g) = (&self.stroke, &self.shadow, &self.glow);
        format!(
            r#"{{"stroke":{{"on":{},"size":{},"colour":{},"position":"{}","opacity":{}}},"shadow":{{"on":{},"colour":{},"opacity":{},"angle":{},"distance":{},"blur":{}}},"glow":{{"on":{},"colour":{},"size":{},"opacity":{}}}}}"#,
            s.on,
            num(s.size),
            hex(s.colour),
            s.position.as_str(),
            num(s.opacity),
            d.on,
            hex(d.colour),
            num(d.opacity),
            num(d.angle),
            num(d.distance),
            num(d.blur),
            g.on,
            hex(g.colour),
            num(g.size),
            num(g.opacity),
        )
    }

    /// Stroke widths outside and inside the paint's edge.
    fn stroke_widths(&self) -> (f32, f32) {
        let s = &self.stroke;
        if !s.on {
            return (0.0, 0.0);
        }
        match s.position {
            StrokePosition::Outside => (s.size, 0.0),
            StrokePosition::Inside => (0.0, s.size),
            StrokePosition::Centre => (s.size / 2.0, s.size / 2.0),
        }
    }

    /// The shadow's offset in whole pixels.
    fn offset(&self) -> (i64, i64) {
        let a = self.shadow.angle.to_radians();
        (
            (-a.cos() * self.shadow.distance).round() as i64,
            (a.sin() * self.shadow.distance).round() as i64,
        )
    }

    /// How far (px) the style can reach from the paint (or from a change to it).
    pub fn reach(&self) -> i64 {
        let (out, inside) = self.stroke_widths();
        let stroke = if self.stroke.on {
            out.max(inside).ceil() as i64 + 2
        } else {
            0
        };
        let mut r = stroke;
        if self.shadow.on {
            let (ox, oy) = self.offset();
            r = r.max(stroke + ox.abs().max(oy.abs()) + spread(self.shadow.blur) + 1);
        }
        if self.glow.on {
            r = r.max(stroke + spread(self.glow.size) + 1);
        }
        r.max(self.inner.reach())
    }

    /// How far a change can show, in whole tiles ([`Self::reach`]'s; a smart filter can
    /// carry a change anywhere on the canvas).
    pub fn reach_tiles(&self) -> i32 {
        // (a smart filter or a moved layer: a change can show anywhere)
        if self.filtered() || self.motion.is_some_and(|m| !m.is_none()) {
            return i32::MAX / 4;
        }
        (self.reach() + TS - 1).div_euclid(TS) as i32
    }
}

/// A drop shadow's numbers for the GPU: colour, opacity, its blur's box radius (0: no
/// blur), offset (px).
pub type ShadowNumbers = ([f32; 3], f32, u32, (i32, i32));

/// A style the GPU can make (a stroke, drop shadow and outer glow only): its numbers as
/// `render_band` uses them (see [`LayerStyle::gpu`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuNumbers {
    /// how far (px) it reaches from the paint
    pub pad: i32,
    /// the stroke's widths outside and inside the edge (0: none), opacity, colour
    pub out_w: f32,
    pub in_w: f32,
    pub stroke_opacity: f32,
    pub stroke_colour: [f32; 3],
    /// the drop shadow: colour, opacity, its blur's box radius (0: no blur), offset (px)
    pub shadow: Option<ShadowNumbers>,
    /// the outer glow: colour, its blur's box radius (0: no blur), opacity
    pub glow: Option<([f32; 3], u32, f32)>,
}

impl LayerStyle {
    /// Its numbers for the GPU, which makes a stroke, a drop shadow and an outer glow; None
    /// with anything else on (the effects inside the paint, smart filters, a screentone, a
    /// move): the painter makes those.
    pub fn gpu(&self) -> Option<GpuNumbers> {
        if self.inner.any()
            || self.filtered()
            || self.tone.is_some()
            || self.motion.is_some_and(|m| !m.is_none())
            || !self.any()
        {
            return None;
        }
        let (out_w, in_w) = self.stroke_widths();
        let r = |size: f32| {
            if size < 1.0 {
                0
            } else {
                box_radius(size) as u32
            }
        };
        let (ox, oy) = self.offset();
        Some(GpuNumbers {
            pad: self.reach() as i32,
            out_w,
            in_w,
            stroke_opacity: self.stroke.opacity,
            stroke_colour: self.stroke.colour,
            shadow: self.shadow.on.then_some((
                self.shadow.colour,
                self.shadow.opacity,
                r(self.shadow.blur),
                (ox as i32, oy as i32),
            )),
            glow: self
                .glow
                .on
                .then_some((self.glow.colour, r(self.glow.size), self.glow.opacity)),
        })
    }
}

/// Box blur radius for a softness of `size` px (three passes ≈ Gaussian, as the
/// adjust blur).
fn box_radius(size: f32) -> usize {
    (size / 2.0).round().max(1.0) as usize
}

/// How far a blur of `size` spreads.
fn spread(size: f32) -> i64 {
    if size < 1.0 {
        0
    } else {
        3 * box_radius(size) as i64 + 1
    }
}

/// Three box blurs of a one-channel picture, in place.
#[allow(clippy::needless_range_loop)]
fn blur(buf: &mut [f32], w: usize, h: usize, size: f32) {
    if size < 1.0 || w == 0 || h == 0 {
        return;
    }
    let r = box_radius(size);
    let k = 1.0 / (2 * r + 1) as f32;
    let mut tmp = vec![0f32; w.max(h)];
    for _ in 0..3 {
        for y in 0..h {
            let row = &mut buf[y * w..(y + 1) * w];
            let mut sum: f32 = row[..=r.min(w - 1)].iter().sum();
            for x in 0..w {
                tmp[x] = sum * k;
                if x + r + 1 < w {
                    sum += row[x + r + 1];
                }
                if x >= r {
                    sum -= row[x - r];
                }
            }
            row.copy_from_slice(&tmp[..w]);
        }
        for x in 0..w {
            let mut sum = 0.0;
            for y in 0..=r.min(h - 1) {
                sum += buf[y * w + x];
            }
            for y in 0..h {
                tmp[y] = sum * k;
                if y + r + 1 < h {
                    sum += buf[(y + r + 1) * w + x];
                }
                if y >= r {
                    sum -= buf[(y - r) * w + x];
                }
            }
            for y in 0..h {
                buf[y * w + x] = tmp[y];
            }
        }
    }
}

/// Distance from each pixel to the nearest `seed` pixel (0 on one; huge with
/// none): the exact Euclidean distance transform (Felzenszwalb & Huttenlocher),
/// a row pass and a column pass.
fn distance(seed: &[bool], w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1e20;
    let mut d: Vec<f32> = seed.iter().map(|&s| if s { 0.0 } else { FAR }).collect();
    let n = w.max(h);
    let (mut f, mut out) = (vec![0f32; n], vec![0f32; n]);
    let (mut v, mut z) = (vec![0usize; n], vec![0f32; n + 1]);
    // squared distance along one line, in place
    let mut line = |f: &mut [f32], out: &mut [f32]| {
        let n = f.len();
        let mut k = 0;
        v[0] = 0;
        z[0] = f32::NEG_INFINITY;
        z[1] = f32::INFINITY;
        for q in 1..n {
            let fq = f[q] + (q * q) as f32;
            let cross = |p: usize| (fq - (f[p] + (p * p) as f32)) / (2 * (q - p)) as f32;
            let mut s = cross(v[k]);
            while s <= z[k] {
                k -= 1;
                s = cross(v[k]);
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = f32::INFINITY;
        }
        k = 0;
        for (q, o) in out.iter_mut().enumerate().take(n) {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            let dq = q as f32 - p as f32;
            *o = dq * dq + f[p];
        }
        f.copy_from_slice(&out[..n]);
    };
    for y in 0..h {
        let row = &mut d[y * w..(y + 1) * w];
        line(row, &mut out[..w]);
    }
    for x in 0..w {
        for y in 0..h {
            f[y] = d[y * w + x];
        }
        line(&mut f[..h], &mut out[..h]);
        for y in 0..h {
            d[y * w + x] = f[y];
        }
    }
    d.iter_mut().for_each(|v| *v = v.sqrt());
    d
}

/// A layer pixel with its mask applied (premultiplied, so every channel scales), from tiles
/// looked up once a tile (not once a pixel: that was most of a small restyle's time).
#[inline]
fn masked_px(t: &TilePixels, m: Option<&TilePixels>, row: usize, col: usize) -> [u16; 4] {
    let p = t[row][col];
    match m {
        Some(m) if p[3] > 0 => {
            let v = mask_value(m[row][col]);
            p.map(|c| (c as f32 * v).round() as u16)
        }
        _ => p,
    }
}

/// The layer as it shows with its style (mask applied first): the tiles in the
/// box (tx0, ty0)–(tx1, ty1), inclusive. Tiles left empty aren't in the result.
pub fn render(
    colour: &TileMap,
    mask: Option<&TileMap>,
    style: &LayerStyle,
    (tx0, ty0, tx1, ty1): (i32, i32, i32, i32),
    canvas: (u32, u32),
) -> TileMap {
    if tx0 > tx1 || ty0 > ty1 {
        return TileMap::new();
    }
    // moved: the whole layer styled where it is, then moved, then the box's tiles
    if let Some(m) = style.motion.filter(|m| !m.is_none()) {
        let still = LayerStyle {
            motion: None,
            ..*style
        };
        let last = (
            canvas.0.div_ceil(TILE_SIZE as u32) as i32 - 1,
            canvas.1.div_ceil(TILE_SIZE as u32) as i32 - 1,
        );
        let whole = if still.any() {
            render(colour, mask, &still, (0, 0, last.0, last.1), canvas)
        } else {
            crate::bake(colour, mask)
        };
        let moved = move_tiles(&whole, &m, canvas);
        // (blurred on its keys: after the move, so it softens as it shows)
        let moved = if m.blur >= BLUR_MIN {
            let area = crate::adjust::Area {
                width: canvas.0,
                height: canvas.1,
                selection: None,
                keep_alpha: false,
            };
            crate::filters::filter_tiles(
                &moved,
                &crate::filters::Filter::Gaussian {
                    radius: m.blur.min(BLUR_MAX),
                },
                &area,
            )
        } else {
            moved
        };
        return moved
            .into_iter()
            .filter(|&((x, y), _)| x >= tx0 && x <= tx1 && y >= ty0 && y <= ty1)
            .collect();
    }
    // the smart filters first, on the whole layer (a filter reads around each pixel)
    let filtered;
    let colour = if style.filtered() {
        let area = crate::adjust::Area {
            width: canvas.0,
            height: canvas.1,
            selection: None,
            keep_alpha: false,
        };
        let mut t = colour.clone();
        for f in style.filters.iter().flatten().filter(|f| f.on) {
            if let Some(f) = f.filter() {
                t = crate::filters::filter_tiles(&t, &f, &area);
            }
        }
        filtered = t;
        &filtered
    } else {
        colour
    };
    // a screentone: the paint as the tone shows it (each pixel from its own: only the
    // tiles the effects read)
    let pad = style.reach();
    let toned;
    let colour = if let Some(t) = &style.tone {
        let p = (pad + TS - 1).div_euclid(TS) as i32;
        toned = crate::tone::tone_tiles(t, colour, (tx0 - p, ty0 - p, tx1 + p, ty1 + p));
        &toned
    } else {
        colour
    };
    // rows of tiles a few at a time: the padding stays small next to each band
    // (a few rows, as around a stroke: a row a band, so they're styled side by side)
    let rows = (ty1 - ty0 + 1) as i64;
    let band = ((2 * pad + TS - 1) / TS).max(if rows <= 8 { 1 } else { 4 }) as i32;
    let bands: Vec<(i32, i32)> = (ty0..=ty1)
        .step_by(band as usize)
        .map(|y| (y, (y + band - 1).min(ty1)))
        .collect();
    let one =
        |&(b0, b1): &(i32, i32)| render_band(colour, mask, style, (tx0, b0, tx1, b1), pad, canvas);
    #[cfg(not(target_arch = "wasm32"))]
    let parts: Vec<TileMap> = {
        use rayon::prelude::*;
        bands.par_iter().map(one).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let parts: Vec<TileMap> = bands.iter().map(one).collect();
    parts.into_iter().flatten().collect()
}

/// The whole layer with its style, on a `width`×`height` canvas.
pub fn render_all(
    colour: &TileMap,
    mask: Option<&TileMap>,
    style: &LayerStyle,
    width: u32,
    height: u32,
) -> TileMap {
    if colour.is_empty() {
        return TileMap::new();
    }
    let r = style
        .reach_tiles()
        .min(width.max(height).div_ceil(TILE_SIZE as u32) as i32);
    let (mut b0, mut b1) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
    for &(x, y) in colour.keys() {
        b0 = (b0.0.min(x), b0.1.min(y));
        b1 = (b1.0.max(x), b1.1.max(y));
    }
    let last = (
        width.div_ceil(TILE_SIZE as u32) as i32 - 1,
        height.div_ceil(TILE_SIZE as u32) as i32 - 1,
    );
    render(
        colour,
        mask,
        style,
        (
            (b0.0 - r).max(0),
            (b0.1 - r).max(0),
            (b1.0 + r).min(last.0),
            (b1.1 + r).min(last.1),
        ),
        (width, height),
    )
}

#[allow(clippy::needless_range_loop)]
fn render_band(
    colour: &TileMap,
    mask: Option<&TileMap>,
    style: &LayerStyle,
    (tx0, ty0, tx1, ty1): (i32, i32, i32, i32),
    pad: i64,
    (cw, ch): (u32, u32),
) -> TileMap {
    // the band in canvas px, and the window around it the effects read from
    let (x0, y0) = (tx0 as i64 * TS, ty0 as i64 * TS);
    let (x1, y1) = ((tx1 as i64 + 1) * TS, (ty1 as i64 + 1) * TS);
    let (wx0, wy0) = (x0 - pad, y0 - pad);
    let (ww, wh) = ((x1 - x0 + 2 * pad) as usize, (y1 - y0 + 2 * pad) as usize);
    let mut alpha = vec![0f32; ww * wh];
    let mut any = false;
    for ty in (wy0.div_euclid(TS))..=((wy0 + wh as i64 - 1).div_euclid(TS)) {
        for tx in (wx0.div_euclid(TS))..=((wx0 + ww as i64 - 1).div_euclid(TS)) {
            let key = (tx as i32, ty as i32);
            let Some(ct) = colour.get(&key) else {
                continue;
            };
            let mt = mask.and_then(|m| m.get(&key)).map(|t| &**t);
            for py in 0..TILE_SIZE {
                let y = ty * TS + py as i64 - wy0;
                if y < 0 || y >= wh as i64 {
                    continue;
                }
                for px in 0..TILE_SIZE {
                    let x = tx * TS + px as i64 - wx0;
                    if x < 0 || x >= ww as i64 {
                        continue;
                    }
                    let a = masked_px(ct, mt, py, px)[3] as f32 / 32768.0;
                    any |= a > 0.0;
                    alpha[y as usize * ww + x as usize] = a;
                }
            }
        }
    }
    if !any {
        return TileMap::new();
    }
    // the stroke: outside the edge (under the paint) and inside it (over the paint)
    let (out_w, in_w) = style.stroke_widths();
    // the edge: faint paint counts too (a light pencil line is outlined whole, not
    // just its darkest grains)
    let shape: Vec<bool> = alpha.iter().map(|&a| a >= 0.2).collect();
    let under: Option<Vec<f32>> = (out_w > 0.0).then(|| {
        distance(&shape, ww, wh)
            .into_iter()
            .map(|d| (out_w + 1.0 - d).clamp(0.0, 1.0) * style.stroke.opacity)
            .collect()
    });
    let over: Option<Vec<f32>> = (in_w > 0.0).then(|| {
        let outside: Vec<bool> = shape.iter().map(|s| !s).collect();
        distance(&outside, ww, wh)
            .into_iter()
            .zip(&alpha)
            .map(|(d, a)| (in_w + 1.0 - d).clamp(0.0, 1.0) * a * style.stroke.opacity)
            .collect()
    });
    // shadow and glow follow the paint with its outline
    let body = || -> Vec<f32> {
        match &under {
            Some(u) => alpha.iter().zip(u).map(|(a, u)| a.max(*u)).collect(),
            None => alpha.clone(),
        }
    };
    let shadow = style.shadow.on.then(|| {
        let mut b = body();
        blur(&mut b, ww, wh, style.shadow.blur);
        b
    });
    let glow = style.glow.on.then(|| {
        let mut b = body();
        blur(&mut b, ww, wh, style.glow.size);
        b.iter_mut()
            .for_each(|v| *v = (*v * 2.0).min(1.0) * style.glow.opacity);
        b
    });
    // the effects inside the paint: each from the paint's shape (`alpha`) or what's
    // outside it, read where the paint is
    let inn = &style.inner;
    let outside = || -> Vec<f32> { alpha.iter().map(|a| 1.0 - a).collect() };
    let in_shadow = inn.shadow.on.then(|| {
        let mut b = outside();
        blur(&mut b, ww, wh, inn.shadow.blur);
        b
    });
    let in_glow = inn.glow.on.then(|| {
        let mut b = outside();
        blur(&mut b, ww, wh, inn.glow.size);
        b.iter_mut()
            .for_each(|v| *v = (*v * 2.0).min(1.0) * inn.glow.opacity);
        b
    });
    // bevel: the paint's shape softened is a height; its slope toward the light is lit
    let bevel = inn.bevel.on.then(|| {
        let mut hgt = alpha.clone();
        blur(&mut hgt, ww, wh, inn.bevel.size);
        let a = inn.bevel.angle.to_radians();
        let (lx, ly) = (a.cos(), -a.sin());
        let k = inn.bevel.depth * inn.bevel.size.max(1.0);
        let mut shade = vec![0f32; ww * wh];
        for y in 1..wh.saturating_sub(1) {
            for x in 1..ww.saturating_sub(1) {
                let i = y * ww + x;
                let gx = (hgt[i + 1] - hgt[i - 1]) / 2.0;
                let gy = (hgt[i + ww] - hgt[i - ww]) / 2.0;
                // (the slope rises into the paint: an edge facing the light is lit)
                shade[i] = (-(gx * lx + gy * ly) * k).clamp(-1.0, 1.0);
            }
        }
        shade
    });
    let satin = inn.satin.on.then(|| {
        let mut b = alpha.clone();
        blur(&mut b, ww, wh, inn.satin.size);
        b
    });
    let (iox, ioy) = inn.offset();
    let (sdx, sdy) = {
        let a = inn.satin.angle.to_radians();
        (
            (a.cos() * inn.satin.distance).round() as i64,
            (-a.sin() * inn.satin.distance).round() as i64,
        )
    };
    let inner_on = inn.any();
    // the gradient overlay runs across the whole canvas along its angle
    let (gdx, gdy) = {
        let a = inn.gradient.angle.to_radians();
        (a.cos(), -a.sin())
    };
    let (gcx, gcy) = (cw as f32 / 2.0, ch as f32 / 2.0);
    let gspan = (gdx.abs() * cw as f32 + gdy.abs() * ch as f32).max(1.0) / 2.0;
    let (ox, oy) = style.offset();
    let at = |buf: &Option<Vec<f32>>, x: i64, y: i64| -> f32 {
        let Some(b) = buf else { return 0.0 };
        let (x, y) = (x - wx0, y - wy0);
        if x < 0 || y < 0 || x >= ww as i64 || y >= wh as i64 {
            0.0
        } else {
            b[y as usize * ww + x as usize]
        }
    };
    let mut out = TileMap::new();
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let key = (tx, ty);
            let mut t = empty_tile();
            let mut any = false;
            let ct = colour.get(&key).map(|t| &**t);
            let mt = mask.and_then(|m| m.get(&key)).map(|t| &**t);
            for py in 0..TILE_SIZE {
                for px in 0..TILE_SIZE {
                    let (x, y) = (tx as i64 * TS + px as i64, ty as i64 * TS + py as i64);
                    let p = ct.map_or([0; 4], |ct| masked_px(ct, mt, py, px));
                    let ao = at(&over, x, y);
                    if p[3] >= 32768 && ao <= 0.0 && !inner_on {
                        // solid paint, nothing on it: as it was
                        t[py][px] = p;
                        any = true;
                        continue;
                    }
                    let a_shadow = at(&shadow, x - ox, y - oy) * style.shadow.opacity;
                    let a_glow = at(&glow, x, y);
                    let a_under = at(&under, x, y);
                    if a_shadow <= 0.0
                        && a_glow <= 0.0
                        && a_under <= 0.0
                        && ao <= 0.0
                        && (!inner_on || p[3] == 0)
                    {
                        t[py][px] = p;
                        any |= p[3] > 0;
                        continue;
                    }
                    // bottom → top, each over what's below (straight sRGB colour)
                    let (mut c, mut a) = ([0f32; 3], 0f32);
                    let mut lay = |cs: [f32; 3], as_: f32| {
                        if as_ <= 0.0 {
                            return;
                        }
                        let ao = as_ + a * (1.0 - as_);
                        for i in 0..3 {
                            c[i] = (cs[i] * as_ + c[i] * a * (1.0 - as_)) / ao;
                        }
                        a = ao;
                    };
                    lay(style.shadow.colour, a_shadow);
                    lay(style.glow.colour, a_glow);
                    lay(style.stroke.colour, a_under);
                    let (pc, pa) = unpremul_srgb(p);
                    lay(pc, pa);
                    if inner_on && pa > 0.0 {
                        // over the paint, only where it is (bottom → top as Photoshop's
                        // panel lists them, from the bottom)
                        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                        let pt = &inn.pattern;
                        if pt.on {
                            lay(pt.colour, pt.kind.cover(fx, fy, pt.scale) * pt.opacity * pa);
                        }
                        let gr = &inn.gradient;
                        if gr.on {
                            let t = (((fx - gcx) * gdx + (fy - gcy) * gdy) / gspan * 0.5 + 0.5)
                                .clamp(0.0, 1.0);
                            let c = [0, 1, 2].map(|k| gr.from[k] + (gr.to[k] - gr.from[k]) * t);
                            lay(c, gr.opacity * pa);
                        }
                        if inn.colour.on {
                            lay(inn.colour.colour, inn.colour.opacity * pa);
                        }
                        if inn.satin.on {
                            let s = (at(&satin, x + sdx, y + sdy) - at(&satin, x - sdx, y - sdy))
                                .abs()
                                .min(1.0);
                            lay(inn.satin.colour, s * inn.satin.opacity * pa);
                        }
                        lay(inn.glow.colour, at(&in_glow, x, y) * pa);
                        if inn.shadow.on {
                            // (past the window: outside the paint)
                            let s = if in_shadow.is_some() {
                                let (sx, sy) = (x - iox, y - ioy);
                                let inside = sx >= wx0
                                    && sy >= wy0
                                    && sx < wx0 + ww as i64
                                    && sy < wy0 + wh as i64;
                                if inside { at(&in_shadow, sx, sy) } else { 1.0 }
                            } else {
                                0.0
                            };
                            lay(inn.shadow.colour, s * inn.shadow.opacity * pa);
                        }
                        let b = at(&bevel, x, y);
                        if b > 0.0 {
                            lay([1.0; 3], b * inn.bevel.opacity * pa);
                        } else if b < 0.0 {
                            lay([0.0; 3], -b * inn.bevel.opacity * pa);
                        }
                    }
                    lay(style.stroke.colour, ao);
                    let v = premul_fix15(c, a);
                    any |= v[3] > 0;
                    t[py][px] = v;
                }
            }
            if any {
                out.insert(key, t);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w`×`h` block of `c` at (x0, y0), as tiles.
    fn block(x0: i64, y0: i64, w: i64, h: i64, c: [f32; 3]) -> TileMap {
        let mut m = TileMap::new();
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let key = (x.div_euclid(TS) as i32, y.div_euclid(TS) as i32);
                let t = m.entry(key).or_insert_with(empty_tile);
                t[y.rem_euclid(TS) as usize][x.rem_euclid(TS) as usize] = premul_fix15(c, 1.0);
            }
        }
        m
    }

    fn at(m: &TileMap, x: i64, y: i64) -> ([f32; 3], f32) {
        m.get(&(x.div_euclid(TS) as i32, y.div_euclid(TS) as i32))
            .map_or(([0.0; 3], 0.0), |t| {
                unpremul_srgb(t[y.rem_euclid(TS) as usize][x.rem_euclid(TS) as usize])
            })
    }

    const RED: [f32; 3] = [1.0, 0.0, 0.0];

    fn style() -> LayerStyle {
        LayerStyle::default()
    }

    #[test]
    fn distances_are_exact() {
        let (w, h) = (23, 17);
        let mut seed = vec![false; w * h];
        for &(x, y) in &[(3, 4), (20, 2), (11, 15)] {
            seed[y * w + x] = true;
        }
        let d = distance(&seed, w, h);
        for y in 0..h {
            for x in 0..w {
                let want = [(3.0, 4.0), (20.0, 2.0), (11.0, 15.0)]
                    .iter()
                    .map(|&(sx, sy): &(f32, f32)| {
                        ((x as f32 - sx).powi(2) + (y as f32 - sy).powi(2)).sqrt()
                    })
                    .fold(f32::MAX, f32::min);
                assert!((d[y * w + x] - want).abs() < 1e-3, "({x}, {y})");
            }
        }
    }

    #[test]
    fn a_motion_keys_blur_softens_the_moved_layer() {
        let paint = block(70, 70, 40, 30, RED);
        let canvas = (256, 256);
        let all = (0, 0, 3, 3);
        let moved = |blur: f32| {
            let st = LayerStyle {
                motion: Some(Motion {
                    dx: 10.0,
                    blur,
                    ..Motion::NONE
                }),
                ..style()
            };
            render(&paint, None, &st, all, canvas)
        };
        // sharp: moved 10 px right, nothing outside the block
        let sharp = moved(0.0);
        assert!(at(&sharp, 85, 85).1 > 0.99);
        assert!(at(&sharp, 77, 85).1 < 0.01);
        // blurred: paint spreads past the edge, and the edge is half covered
        let soft = moved(6.0);
        assert!(at(&soft, 77, 85).1 > 0.05, "{}", at(&soft, 77, 85).1);
        assert!(
            (at(&soft, 80, 85).1 - 0.5).abs() < 0.15,
            "{}",
            at(&soft, 80, 85).1
        );
        assert!(at(&soft, 100, 85).1 > 0.95);
        // only a blur, no move: still applied
        assert!(
            !Motion {
                blur: 3.0,
                ..Motion::NONE
            }
            .is_none()
        );
    }

    #[test]
    fn no_effect_leaves_the_paint_as_it_was() {
        let paint = block(70, 70, 40, 30, RED);
        let out = render_all(&paint, None, &style(), 256, 256);
        assert_eq!(out, paint);
    }

    #[test]
    fn outside_stroke_rings_the_paint() {
        let paint = block(70, 70, 40, 40, RED);
        let mut s = style();
        s.stroke.on = true;
        s.stroke.size = 5.0;
        s.stroke.colour = [0.0, 0.0, 1.0];
        let out = render_all(&paint, None, &s, 256, 256);
        // just outside the left edge: blue, solid
        let (c, a) = at(&out, 67, 90);
        assert!(a > 0.99 && c[2] > 0.99 && c[0] < 0.01, "{c:?} {a}");
        // the paint stays red
        let (c, a) = at(&out, 90, 90);
        assert!(a > 0.99 && c[0] > 0.99, "{c:?}");
        // beyond the stroke: nothing
        assert_eq!(at(&out, 62, 90).1, 0.0);
        // inside: the edge turns blue, the middle stays red
        s.stroke.position = StrokePosition::Inside;
        let out = render_all(&paint, None, &s, 256, 256);
        assert!(at(&out, 72, 90).0[2] > 0.99);
        assert!(at(&out, 90, 90).0[0] > 0.99);
        assert_eq!(at(&out, 68, 90).1, 0.0, "nothing outside");
        // centre: both sides
        s.stroke.position = StrokePosition::Centre;
        let out = render_all(&paint, None, &s, 256, 256);
        assert!(at(&out, 68, 90).0[2] > 0.99 && at(&out, 71, 90).0[2] > 0.99);
        assert_eq!(at(&out, 64, 90).1, 0.0);
    }

    #[test]
    fn shadow_falls_away_from_the_light() {
        let paint = block(70, 70, 30, 30, RED);
        let mut s = style();
        s.shadow.on = true;
        s.shadow.blur = 0.0;
        s.shadow.distance = 10.0;
        s.shadow.angle = 90.0; // light from above: shadow straight down
        s.shadow.opacity = 1.0;
        let out = render_all(&paint, None, &s, 256, 256);
        let (c, a) = at(&out, 85, 105);
        assert!(a > 0.99 && c[0] < 0.01, "black under the block: {c:?} {a}");
        assert_eq!(at(&out, 85, 65).1, 0.0, "nothing above");
        assert!(at(&out, 85, 85).0[0] > 0.99, "paint over the shadow");
        // soft: fades out
        s.shadow.blur = 12.0;
        s.shadow.opacity = 0.5;
        let out = render_all(&paint, None, &s, 256, 256);
        let a = at(&out, 85, 112).1;
        assert!(a > 0.0 && a < 0.5, "{a}");
    }

    #[test]
    fn glow_surrounds_and_fades() {
        let paint = block(100, 100, 20, 20, RED);
        let mut s = style();
        s.glow.on = true;
        s.glow.size = 10.0;
        let out = render_all(&paint, None, &s, 256, 256);
        let near = at(&out, 97, 110).1;
        let far = at(&out, 90, 110).1;
        assert!(near > far && far > 0.0, "{near} {far}");
        assert_eq!(at(&out, 60, 110).1, 0.0);
    }

    #[test]
    fn mask_shapes_the_style() {
        let paint = block(64, 64, 64, 64, RED);
        // the mask hides the right half of the block (black paint)
        let mask = block(96, 64, 32, 64, [0.0; 3]);
        let mut s = style();
        s.stroke.on = true;
        s.stroke.size = 3.0;
        let out = render_all(&paint, Some(&mask), &s, 256, 256);
        assert!(at(&out, 97, 90).1 > 0.99, "stroke where the mask cuts");
        assert_eq!(at(&out, 110, 90).1, 0.0, "hidden part gone");
    }

    #[test]
    fn a_part_matches_the_whole() {
        let paint = block(30, 40, 90, 60, RED);
        let mut s = style();
        s.stroke.on = true;
        s.shadow.on = true;
        s.glow.on = true;
        let all = render_all(&paint, None, &s, 256, 256);
        let part = render(&paint, None, &s, (1, 1, 2, 2), (256, 256));
        // the same, give or take float rounding in the blurs
        for (k, t) in &part {
            let w = all.get(k).expect("tile in both");
            for (a, b) in t.iter().flatten().zip(w.iter().flatten()) {
                for c in 0..4 {
                    assert!((a[c] as i32 - b[c] as i32).abs() <= 8, "{k:?}: {a:?} {b:?}");
                }
            }
        }
        let inside = all
            .keys()
            .filter(|k| (1..=2).contains(&k.0) && (1..=2).contains(&k.1))
            .count();
        assert_eq!(part.len(), inside);
    }

    #[test]
    fn numbers_and_json() {
        let mut n = [0f32; NUMBERS];
        n[0] = 1.0;
        n[1] = 500.0;
        n[4] = 1.0;
        n[5] = 2.0;
        n[6] = 1.0;
        n[12] = -90.0;
        let s = LayerStyle::from_numbers(&n).unwrap();
        assert!(s.stroke.on && s.stroke.size == 100.0);
        assert_eq!(s.stroke.position, StrokePosition::Centre);
        assert_eq!(s.shadow.angle, 270.0);
        assert!(LayerStyle::from_numbers(&n[1..]).is_none());
        let j = s.json();
        assert!(
            j.contains(r##""colour":"#0000ff","position":"centre""##),
            "{j}"
        );
        assert!(!LayerStyle::default().any() && s.any());
        // the app's NO_STYLE (packages/paint/src/layer-style.ts) is this
        let d = LayerStyle::default().json();
        assert!(
            d.contains(r##""glow":{"on":false,"colour":"#ffed87","size":12"##),
            "{d}"
        );
    }

    /// The effects inside the paint: each stays inside it, and does what it says.
    #[test]
    fn inner_effects_stay_inside_and_do_their_job() {
        let paint = block(70, 70, 60, 60, RED);
        let show = |f: &dyn Fn(&mut LayerStyle)| {
            let mut s = style();
            f(&mut s);
            assert!(s.any());
            render_all(&paint, None, &s, 256, 256)
        };
        let outside_clear = |out: &TileMap| {
            assert_eq!(at(out, 60, 100).1, 0.0);
            assert_eq!(at(out, 100, 140).1, 0.0);
        };
        // colour overlay: blue all over
        let out = show(&|s| {
            s.inner.colour.on = true;
            s.inner.colour.colour = [0.0, 0.0, 1.0];
        });
        outside_clear(&out);
        assert!(at(&out, 100, 100).0[2] > 0.99 && at(&out, 100, 100).1 > 0.99);
        // gradient overlay, left to right: dark on the left, light on the right
        let out = show(&|s| {
            s.inner.gradient.on = true;
            s.inner.gradient.angle = 0.0;
        });
        outside_clear(&out);
        assert!(at(&out, 72, 100).0[1] < at(&out, 128, 100).0[1]);
        // stripes: some columns covered, some not
        let out = show(&|s| {
            s.inner.pattern.on = true;
            s.inner.pattern.kind = PatternKind::Stripes;
            s.inner.pattern.scale = 10.0;
            s.inner.pattern.opacity = 1.0;
        });
        outside_clear(&out);
        let reds: Vec<f32> = (80..90).map(|x| at(&out, x, 100).0[0]).collect();
        assert!(
            reds.iter().any(|r| *r > 0.9) && reds.iter().any(|r| *r < 0.1),
            "{reds:?}"
        );
        // inner shadow, light from the upper left: the top-left inside edge darkens, the
        // middle and the far edge don't
        let out = show(&|s| {
            s.inner.shadow.on = true;
            s.inner.shadow.opacity = 1.0;
        });
        outside_clear(&out);
        assert!(at(&out, 71, 71).0[0] < 0.6, "{:?}", at(&out, 71, 71));
        assert!(at(&out, 100, 100).0[0] > 0.99);
        assert!(
            at(&out, 126, 126).0[0] > at(&out, 73, 73).0[0] + 0.2,
            "the far edge lighter"
        );
        // inner glow: the edge goes toward the glow's colour, the middle stays
        let out = show(&|s| {
            s.inner.glow.on = true;
            s.inner.glow.colour = [0.0, 1.0, 0.0];
        });
        outside_clear(&out);
        assert!(at(&out, 71, 100).0[1] > 0.3);
        assert!(at(&out, 100, 100).0[1] < 0.05);
        // bevel, light from the left: the left edge lighter than the right
        let out = show(&|s| {
            s.inner.bevel.on = true;
            s.inner.bevel.angle = 180.0;
            s.inner.bevel.opacity = 1.0;
        });
        outside_clear(&out);
        let lum = |x| {
            let c = at(&out, x, 100).0;
            c[0] + c[1] + c[2]
        };
        assert!(
            lum(72) > lum(100) && lum(128) < lum(100),
            "{} {} {}",
            lum(72),
            lum(100),
            lum(128)
        );
        // satin: somewhere inside changes, outside stays clear
        let out = show(&|s| {
            s.inner.satin.on = true;
            s.inner.satin.opacity = 1.0;
        });
        outside_clear(&out);
        assert!((70..130).any(|x| at(&out, x, 100).0[0] < 0.95));
    }

    #[test]
    fn inner_effects_in_numbers_and_json() {
        // 21 numbers (no inner effects) still read
        let mut n = vec![0f32; NUMBERS_OUTER];
        n[1] = 4.0;
        let s = LayerStyle::from_numbers(&n).unwrap();
        assert!(!s.inner.any());
        assert!(!s.json().contains("innerShadow"), "left out when off");
        // all 69: the colour overlay on
        let mut n = vec![0f32; NUMBERS];
        n[NUMBERS_OUTER + 27] = 1.0;
        n[NUMBERS_OUTER + 28] = 1.0;
        n[NUMBERS_OUTER + 31] = 0.5;
        n[NUMBERS_OUTER + 42] = 2.0;
        let s = LayerStyle::from_numbers(&n).unwrap();
        assert!(s.inner.colour.on && s.inner.colour.opacity == 0.5);
        assert_eq!(s.inner.pattern.kind, PatternKind::Checks);
        let j = s.json();
        assert!(j.starts_with(r#"{"stroke":{"on":false,"size":1,"#), "{j}");
        assert!(j.contains(r##""colourOverlay":{"on":true,"colour":"#ff0000","opacity":0.5}"##));
        assert!(j.contains(r#""kind":"checks""#));
        assert!(j.ends_with("}}"));
        assert!(LayerStyle::from_numbers(&n[..30]).is_none());
    }

    fn smart(kind: &str, parts: [f32; 4]) -> Option<SmartFilter> {
        Some(SmartFilter {
            on: true,
            kind: crate::filters::KINDS
                .iter()
                .position(|k| *k == kind)
                .unwrap(),
            parts,
            mono: false,
            seed: 1,
        })
    }

    /// A smart filter shows on the layer without changing its paint; off, it's as if it
    /// weren't there; several go in order.
    #[test]
    fn smart_filters_show_without_changing_the_paint() {
        let paint = block(70, 70, 40, 40, RED);
        let mut s = style();
        s.filters[0] = smart("gaussian", [6.0, 0.0, 0.0, 0.0]);
        assert!(s.any() && s.filtered());
        let out = render_all(&paint, None, &s, 256, 256);
        // the edge is soft now: some paint outside the block, less at its edge
        assert!(at(&out, 66, 90).1 > 0.05);
        assert!(at(&out, 70, 90).1 < 0.9);
        assert_eq!(at(&paint, 66, 90).1, 0.0, "the paint itself unchanged");
        // off: the paint as it is
        s.filters[0].as_mut().unwrap().on = false;
        assert!(!s.any());
        // invert, then blur: blue-green (inverted red), softened
        s.filters[0] = smart("invert", [1.0, 0.0, 0.0, 0.0]);
        s.filters[1] = smart("gaussian", [4.0, 0.0, 0.0, 0.0]);
        let out = render_all(&paint, None, &s, 256, 256);
        let (c, a) = at(&out, 90, 90);
        assert!(c[0] < 0.05 && c[1] > 0.95 && a > 0.99, "{c:?}");
        assert!(at(&out, 67, 90).1 > 0.05);
        // with an effect too: the stroke goes around the filtered paint
        s.stroke.on = true;
        let out = render_all(&paint, None, &s, 256, 256);
        assert!(at(&out, 60, 90).1 > 0.0);
    }

    #[test]
    fn smart_filters_in_numbers_and_json() {
        let mut n = vec![0f32; NUMBERS_FILTERS];
        for i in 0..SMART_FILTERS {
            n[NUMBERS + i * 8 + 1] = -1.0; // (no filter there)
        }
        let at = NUMBERS + 8;
        n[at] = 1.0;
        n[at + 1] = 16.0; // pixelate
        n[at + 2] = 12.0;
        let s = LayerStyle::from_numbers(&n).unwrap();
        assert!(s.filters[0].is_none() && s.filters[1].is_some());
        assert!(s.filtered());
        let j = s.json();
        assert!(
            j.ends_with(
                r#""filters":[{"on":true,"kind":"pixelate","a":12,"b":0,"c":0,"d":0,"mono":false,"seed":0}]}"#
            ),
            "{j}"
        );
        // an unknown kind: no filter
        n[at + 1] = 99.0;
        assert!(LayerStyle::from_numbers(&n).unwrap().filters[1].is_none());
        // without any: the JSON as before
        assert!(!LayerStyle::default().json().contains("filters"));
    }

    #[test]
    fn a_grey_layer_with_a_tone_shows_as_dots_not_grey() {
        let grey = block(0, 0, 128, 128, [0.5; 3]);
        let style = LayerStyle {
            tone: Some(crate::tone::Tone::default()),
            ..LayerStyle::default()
        };
        assert!(style.any());
        let out = render_all(&grey, None, &style, 256, 256);
        // every pixel is ink (black) or paper (see-through): no grey paint left
        let (mut ink, mut paper) = (0, 0);
        for y in 0..128 {
            for x in 0..128 {
                let (c, a) = at(&out, x, y);
                if a > 0.99 {
                    assert!(c.iter().all(|v| *v < 0.01));
                    ink += 1;
                } else if a < 0.01 {
                    paper += 1;
                }
            }
        }
        assert!(
            ink > 128 * 128 / 3 && paper > 128 * 128 / 4,
            "{ink} ink, {paper} paper"
        );
        // and it reads back from the style's JSON
        let json = style.json();
        assert!(
            json.contains("\"tone\":\"dots 60 45 600 #000000 smooth\""),
            "{json}"
        );
    }
}
