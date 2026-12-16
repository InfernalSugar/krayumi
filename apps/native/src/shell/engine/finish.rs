//! Finishing a cut (S9-T04): compositing by the layers' roles, and the look laid over the
//! picture, as an anime cut is finished before it goes out.
//!
//! - **Roles.** Each layer is the background, a cel (the characters; layers with no role)
//!   or an effect (glows, sparks, light): `State::roles`, kept with the project.
//! - **By role:** the background softened (as out of focus behind the characters), the cels
//!   lit by a light's colour, the effect layers glowing. Softening or lighting composites the
//!   three apart (background, then cels, then effects over them).
//! - **Over the picture:** a gradient of two colours top to bottom (laid normal, multiply,
//!   screen, overlay or soft light), a vignette, and film grain, new every frame.
//! - **The grade (S15-T12):** the cut's colours turned, saturated, brightened, given more
//!   or less contrast, warmed or cooled and tinted, then a gradient map (dark parts to one
//!   colour, light ones to another), over every frame, before the gradient and vignette.
//! - Each cut has its own finish ([`ppstudio::Finish`], `CutData::finish`); the same
//!   functions finish exports ([`canvas_stage`] on the canvas's picture, [`frame_stage`] on
//!   the frame the camera shows), fast playback's pictures and the card's preview, so they
//!   all look the same.

#![allow(clippy::needless_range_loop)]

use std::collections::BTreeMap;
use std::sync::Arc;

use ppstudio::Finish;
use rayon::prelude::*;

use super::Engine;
use super::frames::{self, cuts};
use crate::state::State;

pub const OPEN: &str = "Finishing…";
pub const CLOSE: &str = "Finish: close";
/// "Finish: glow <0–1>|glow-size <px>|glow-from effects|bright|gradient <0–1>|top <#hex>|
/// bottom <#hex>|mode <mode>|grain <0–1>|grain-size <px>|vignette <0–1>|blur <px>|
/// light <0–1>|light-colour <#hex>|look <id>|clear|to-scene|play on|off|tab <n>", and the
/// grade (S15-T12): "Finish: hue <−180–180>|saturation|brightness|contrast|warmth|tint
/// <−1–1>|map <0–1>|map-dark <#hex>|map-light <#hex>|grade-reset|copy|paste"
pub const PREFIX: &str = "Finish: ";
/// "Finish: role <layer> background|cel|effect" (the layer: its painter id, or "active")
pub const ROLE: &str = "Finish: role ";
/// (spelt out: practice checks look for them)
pub const LOOK: &str = "Finish: look ";
pub const GLOW: &str = "Finish: glow ";
pub const PASTE: &str = "Finish: paste";
/// The grade's sliders (word, name, its least and most, its step).
pub const GRADES: [(&str, &str, f32, f32, f32); 6] = [
    ("brightness", "Brightness", -1.0, 1.0, 0.1),
    ("contrast", "Contrast", -1.0, 1.0, 0.1),
    ("saturation", "Saturation", -1.0, 1.0, 0.1),
    ("warmth", "Cool – warm", -1.0, 1.0, 0.1),
    ("tint", "Green – magenta", -1.0, 1.0, 0.1),
    ("hue", "Hue", -180.0, 180.0, 15.0),
];

/// The gradient's ways of laying its colours (id, name).
pub const MODES: [(&str, &str); 5] = [
    ("normal", "Normal"),
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
    ("soft-light", "Soft light"),
];

/// The roles (id, name), as the card shows them.
pub const ROLES: [(&str, &str); 3] = [
    ("background", "Background"),
    ("cel", "Cel"),
    ("effect", "Effect"),
];

/// Ready-made looks: id, name, what it's for, and the finish.
pub fn looks() -> Vec<(&'static str, &'static str, &'static str, Finish)> {
    let base = Finish::default();
    vec![
        (
            "sunset",
            "Sunset",
            "Warm light on the characters, an orange sky fading down, a soft glow",
            Finish {
                glow: 0.35,
                gradient_top: "#ff9a4d".into(),
                gradient_bottom: "#5a2d82".into(),
                gradient: 0.35,
                gradient_mode: "soft-light".into(),
                cel_light: "#ffc58a".into(),
                cel_light_amount: 0.35,
                vignette: 0.25,
                ..base.clone()
            },
        ),
        (
            "night",
            "Night",
            "Cool blue over everything, the corners dark, lights glowing",
            Finish {
                glow: 0.6,
                gradient_top: "#1b2a5e".into(),
                gradient_bottom: "#3b4f8f".into(),
                gradient: 0.55,
                gradient_mode: "multiply".into(),
                cel_light: "#8fa8ff".into(),
                cel_light_amount: 0.3,
                vignette: 0.45,
                ..base.clone()
            },
        ),
        (
            "film",
            "Old film",
            "Grain that moves every frame and dark corners, as if shot on film",
            Finish {
                grain: 0.45,
                grain_size: 1.5,
                vignette: 0.4,
                gradient_top: "#f2d9a6".into(),
                gradient_bottom: "#d9b77a".into(),
                gradient: 0.2,
                gradient_mode: "multiply".into(),
                ..base.clone()
            },
        ),
        (
            "depth",
            "Focus on the characters",
            "The background softened behind them, as a camera focused on them",
            Finish {
                background_blur: 6.0,
                vignette: 0.15,
                ..base.clone()
            },
        ),
        (
            "magic",
            "Magic",
            "Strong glow on the effect layers and a light haze",
            Finish {
                glow: 0.85,
                glow_size: 40.0,
                gradient_top: "#ffffff".into(),
                gradient_bottom: "#c9b8ff".into(),
                gradient: 0.15,
                gradient_mode: "screen".into(),
                ..base
            },
        ),
    ]
}

/// The Finishing card ([`State::finish_ui`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FinishUi {
    /// the cut it's on (scene, cut)
    pub cut: (usize, usize),
    /// 0: the look, 1: colour, 2: the grade, 3: the layers' roles
    pub tab: usize,
    /// a finish copied to paste on another cut (Copy, then Paste)
    pub copied: Option<Finish>,
    /// the preview of the frame on show: what it was made of, its size and pixels
    pub preview: Option<(u64, u32, u32, Arc<Vec<u8>>)>,
}

/// The longest side of the card's preview.
pub const PREVIEW_SIDE: u32 = 400;

/// A layer's role (none: a cel).
pub fn role_of(s: &State, layer: u32) -> &str {
    s.roles.get(&layer).map_or("cel", String::as_str)
}

/// The layers of a picture by role, as some painter's ids.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Roles {
    pub background: Vec<u32>,
    pub cels: Vec<u32>,
    pub effects: Vec<u32>,
}

impl Roles {
    /// Layers (some painter's id, and the id their role is kept by) sorted by role.
    pub fn of(layers: impl Iterator<Item = (u32, u32)>, roles: &BTreeMap<u32, String>) -> Roles {
        let mut r = Roles::default();
        for (id, key) in layers {
            match roles.get(&key).map(String::as_str) {
                Some("background") => r.background.push(id),
                Some("effect") => r.effects.push(id),
                _ => r.cels.push(id),
            }
        }
        r
    }

    fn all(&self) -> impl Iterator<Item = u32> + '_ {
        self.background
            .iter()
            .chain(&self.cels)
            .chain(&self.effects)
            .copied()
    }

    /// Every layer but `keep` (to hide them).
    fn all_but(&self, keep: &[u32]) -> Vec<u32> {
        self.all().filter(|id| !keep.contains(id)).collect()
    }
}

/// Whether finishing composites the roles apart (the background softened or the cels lit).
pub fn splits(f: &Finish, r: &Roles) -> bool {
    (f.background_blur > 0.0 && !r.background.is_empty())
        || (f.cel_light_amount > 0.0 && !f.cel_light.is_empty() && !r.cels.is_empty())
}

fn hex(c: &str) -> Option<[f32; 3]> {
    if c.len() != 7 || !c.starts_with('#') {
        return None;
    }
    let v = u32::from_str_radix(&c[1..], 16).ok()?;
    Some([
        ((v >> 16) & 255) as f32 / 255.0,
        ((v >> 8) & 255) as f32 / 255.0,
        (v & 255) as f32 / 255.0,
    ])
}

/// `src` laid over `dst` (straight RGBA8, the same size).
pub fn over(dst: &mut [u8], src: &[u8]) {
    dst.par_chunks_mut(4)
        .zip(src.par_chunks(4))
        .for_each(|(d, s)| {
            let sa = s[3] as f32 / 255.0;
            if sa <= 0.0 {
                return;
            }
            let da = d[3] as f32 / 255.0;
            let oa = sa + da * (1.0 - sa);
            for k in 0..3 {
                let c = (s[k] as f32 * sa + d[k] as f32 * da * (1.0 - sa)) / oa.max(1e-6);
                d[k] = c.round().clamp(0.0, 255.0) as u8;
            }
            d[3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
        });
}

/// One box pass along rows (`horizontal`) or columns, radius `r`, edges held: premultiplied
/// RGBA floats.
fn box_pass(px: &[[f32; 4]], w: usize, h: usize, r: usize, horizontal: bool) -> Vec<[f32; 4]> {
    let mut out = vec![[0.0f32; 4]; w * h];
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| {
        if horizontal {
            line * w + i
        } else {
            i * w + line
        }
    };
    let n = (2 * r + 1) as f32;
    let rows: Vec<Vec<[f32; 4]>> = (0..lines)
        .into_par_iter()
        .map(|line| {
            let get = |i: isize| px[at(line, i.clamp(0, len as isize - 1) as usize)];
            let mut sum = [0.0f32; 4];
            for i in -(r as isize)..=(r as isize) {
                let p = get(i);
                for k in 0..4 {
                    sum[k] += p[k];
                }
            }
            let mut row = Vec::with_capacity(len);
            for i in 0..len as isize {
                row.push(sum.map(|v| v / n));
                let (a, b) = (get(i - r as isize), get(i + r as isize + 1));
                for k in 0..4 {
                    sum[k] += b[k] - a[k];
                }
            }
            row
        })
        .collect();
    for (line, row) in rows.into_iter().enumerate() {
        for (i, p) in row.into_iter().enumerate() {
            out[at(line, i)] = p;
        }
    }
    out
}

/// A picture (straight RGBA8, `w` × `h`) softened by about `radius` px: three box blurs each
/// way (close to a Gaussian), done smaller for a big radius and grown back.
pub fn soften(px: &[u8], w: usize, h: usize, radius: f32) -> Vec<u8> {
    if radius < 0.5 || w == 0 || h == 0 || px.len() < w * h * 4 {
        return px.to_vec();
    }
    // (a big radius: on a smaller picture, the same softness)
    let q = ((radius / 6.0).floor() as usize).clamp(1, 16);
    let (sw, sh) = (w.div_ceil(q), h.div_ceil(q));
    let mut small = vec![[0.0f32; 4]; sw * sh];
    small.par_iter_mut().enumerate().for_each(|(i, o)| {
        let (sx, sy) = (i % sw, i / sw);
        let mut acc = [0.0f32; 4];
        let mut n = 0.0;
        for y in sy * q..((sy + 1) * q).min(h) {
            for x in sx * q..((sx + 1) * q).min(w) {
                let p = &px[(y * w + x) * 4..(y * w + x) * 4 + 4];
                let a = p[3] as f32 / 255.0;
                acc[0] += p[0] as f32 / 255.0 * a;
                acc[1] += p[1] as f32 / 255.0 * a;
                acc[2] += p[2] as f32 / 255.0 * a;
                acc[3] += a;
                n += 1.0;
            }
        }
        *o = acc.map(|v| v / f32::max(n, 1.0));
    });
    let r = ((radius / q as f32) / 2.0).round().max(1.0) as usize;
    let mut b = small;
    for _ in 0..3 {
        b = box_pass(&b, sw, sh, r, true);
        b = box_pass(&b, sw, sh, r, false);
    }
    // grown back (bilinear), straight again
    let mut out = vec![0u8; w * h * 4];
    out.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
        let (x, y) = (i % w, i / w);
        let fx = ((x as f32 + 0.5) / q as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
        let fy = ((y as f32 + 0.5) / q as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let mut p = [0.0f32; 4];
        for k in 0..4 {
            let top = b[y0 * sw + x0][k] * (1.0 - tx) + b[y0 * sw + x1][k] * tx;
            let bot = b[y1 * sw + x0][k] * (1.0 - tx) + b[y1 * sw + x1][k] * tx;
            p[k] = top * (1.0 - ty) + bot * ty;
        }
        let a = p[3].clamp(0.0, 1.0);
        for k in 0..3 {
            let c = if a > 1e-5 { p[k] / a } else { 0.0 };
            o[k] = (c * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        o[3] = (a * 255.0).round() as u8;
    });
    out
}

/// The brightest parts of a picture (what glows when no layer is an effect).
fn bright(px: &[u8]) -> Vec<u8> {
    px.par_chunks(4)
        .flat_map_iter(|p| {
            let l = (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0;
            let k = ((l - 0.72) / 0.28).clamp(0.0, 1.0) * p[3] as f32 / 255.0;
            [p[0], p[1], p[2], (k * 255.0) as u8]
        })
        .collect()
}

/// A glow (straight RGBA8, already softened) added to a picture, `amount` 0–1 (screened).
/// `radius`: how far it spread (px of this picture): a light spread wide is thin, so it's
/// strengthened by as much, and a small spark still lights round it.
pub fn add_glow(px: &mut [u8], glow: &[u8], amount: f32, radius: f32) {
    let k = amount.clamp(0.0, 1.0) * 2.0 * (1.0 + radius.max(0.0) / 4.0);
    px.par_chunks_mut(4)
        .zip(glow.par_chunks(4))
        .for_each(|(p, g)| {
            let ga = (g[3] as f32 / 255.0 * k).min(1.0);
            if ga <= 0.0 {
                return;
            }
            for c in 0..3 {
                let a = p[c] as f32 / 255.0;
                let b = g[c] as f32 / 255.0 * ga;
                p[c] = ((1.0 - (1.0 - a) * (1.0 - b)) * 255.0).round() as u8;
            }
            // (on transparency: the glow shows where there was nothing)
            p[3] = p[3].max((ga * 255.0).min(255.0) as u8);
        });
}

/// The cels lit by a light's colour (straight RGBA8, in place).
fn light(px: &mut [u8], colour: [f32; 3], amount: f32) {
    let a = amount.clamp(0.0, 1.0);
    px.par_chunks_mut(4).for_each(|p| {
        if p[3] == 0 {
            return;
        }
        for k in 0..3 {
            let c = p[k] as f32 / 255.0;
            let lit = (c * colour[k] * 1.15).min(1.0);
            p[k] = ((c + (lit - c) * a) * 255.0).round() as u8;
        }
    });
}

/// A gradient's colour laid on colour `c` (0–1) by `mode`.
fn lay(mode: &str, c: f32, g: f32) -> f32 {
    match mode {
        "multiply" => c * g,
        "screen" => 1.0 - (1.0 - c) * (1.0 - g),
        "overlay" => {
            if c < 0.5 {
                2.0 * c * g
            } else {
                1.0 - 2.0 * (1.0 - c) * (1.0 - g)
            }
        }
        "soft-light" => (1.0 - 2.0 * g) * c * c + 2.0 * g * c,
        _ => g,
    }
}

fn hash(seed: u32, x: u32, y: u32) -> f32 {
    let mut v = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (seed as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    v ^= v >> 31;
    v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v ^= v >> 29;
    (v >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// The canvas's part of finishing, on a picture of the canvas `k` times smaller (straight
/// RGBA8, `w` × `h`): the roles composited apart when the background is softened or the
/// cels lit (`render_alpha` gives the picture on transparency with some layers hidden),
/// then the glow.
#[allow(clippy::too_many_arguments)]
pub fn canvas_stage(
    base: Vec<u8>,
    (w, h): (u32, u32),
    k: u32,
    f: &Finish,
    roles: &Roles,
    transparent: bool,
    render_alpha: &dyn Fn(&[u32]) -> Vec<u8>,
) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let n = wu * hu * 4;
    if base.len() < n {
        return base;
    }
    let k = k.max(1) as f32;
    let mut px = base;
    let mut effects: Option<Vec<u8>> = None;
    if splits(f, roles) {
        let mut b = render_alpha(&roles.all_but(&roles.background));
        if f.background_blur > 0.0 {
            b = soften(&b, wu, hu, f.background_blur / k);
        }
        let mut c = render_alpha(&roles.all_but(&roles.cels));
        if let Some(col) = hex(&f.cel_light)
            && f.cel_light_amount > 0.0
        {
            light(&mut c, col, f.cel_light_amount);
        }
        let e = render_alpha(&roles.all_but(&roles.effects));
        let mut out = if transparent {
            vec![0u8; n]
        } else {
            vec![255u8; n]
        };
        if b.len() >= n && c.len() >= n && e.len() >= n {
            over(&mut out, &b);
            over(&mut out, &c);
            over(&mut out, &e);
            px = out;
        }
        effects = Some(e);
    }
    if f.glow > 0.0 {
        let from = if f.glow_from != "bright" && !roles.effects.is_empty() {
            effects.unwrap_or_else(|| render_alpha(&roles.all_but(&roles.effects)))
        } else {
            bright(&px)
        };
        if from.len() >= n {
            let g = soften(&from, wu, hu, f.glow_size / k);
            add_glow(&mut px, &g, f.glow, f.glow_size / k);
        }
    }
    px
}

/// The frame's part of finishing, on the picture the camera shows (straight RGBA8, `w` ×
/// `h`, `scale` of its pixels a canvas pixel): the gradient, the vignette and the grain
/// (`seed`: the frame, so it moves).
pub fn frame_stage(px: &mut [u8], size: (u32, u32), f: &Finish, scale: f32, seed: u32) {
    look_stage(px, size, f);
    grain_stage(px, size, f, scale, seed);
}

/// The grain alone ([`frame_stage`]'s last part: each output frame its own).
pub fn grain_stage(px: &mut [u8], size: (u32, u32), f: &Finish, scale: f32, seed: u32) {
    if f.grain <= 0.0 {
        return;
    }
    let only = Finish {
        grain: f.grain,
        grain_size: f.grain_size,
        ..Finish::default()
    };
    shade(px, size, &only, scale, seed);
}

/// The gradient and the vignette ([`frame_stage`] but the grain).
pub fn look_stage(px: &mut [u8], size: (u32, u32), f: &Finish) {
    let no_grain = Finish {
        grain: 0.0,
        ..f.clone()
    };
    shade(px, size, &no_grain, 1.0, 0);
}

/// A cut's grade, worked out once for a picture ([`Grade::apply`] on each pixel).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    /// the hue turned: a 3 × 3 matrix on linear-ish RGB (about the grey axis)
    turn: [[f32; 3]; 3],
    saturation: f32,
    brightness: f32,
    contrast: f32,
    warmth: f32,
    tint: f32,
    /// the gradient map's dark and light colours and how strongly
    map: Option<([f32; 3], [f32; 3], f32)>,
}

impl Grade {
    /// The finish's grade; None when it has none.
    pub fn of(f: &Finish) -> Option<Grade> {
        if !f.graded() {
            return None;
        }
        let a = f.hue.to_radians();
        let (c, s) = (a.cos(), a.sin());
        // (the hue turn used by CSS's hue-rotate: luma kept)
        let turn = [
            [
                0.213 + c * 0.787 - s * 0.213,
                0.715 - c * 0.715 - s * 0.715,
                0.072 - c * 0.072 + s * 0.928,
            ],
            [
                0.213 - c * 0.213 + s * 0.143,
                0.715 + c * 0.285 + s * 0.140,
                0.072 - c * 0.072 - s * 0.283,
            ],
            [
                0.213 - c * 0.213 - s * 0.787,
                0.715 - c * 0.715 + s * 0.715,
                0.072 + c * 0.928 + s * 0.072,
            ],
        ];
        let dark = hex(&f.map_dark);
        let light = hex(&f.map_light);
        let map = (f.map_amount > 0.0)
            .then(|| dark.or(light).zip(light.or(dark)))
            .flatten()
            .map(|(d, l)| (d, l, f.map_amount.clamp(0.0, 1.0)));
        Some(Grade {
            turn,
            saturation: f.saturation.clamp(-1.0, 1.0),
            brightness: f.brightness.clamp(-1.0, 1.0),
            contrast: f.contrast.clamp(-1.0, 1.0),
            warmth: f.warmth.clamp(-1.0, 1.0),
            tint: f.tint.clamp(-1.0, 1.0),
            map,
        })
    }

    /// One colour (0–1 RGB) graded: hue, saturation, warm and tint, brightness, contrast,
    /// then the gradient map.
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let m = &self.turn;
        let mut c = [0, 1, 2].map(|i| m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2]);
        if self.saturation != 0.0 {
            let l = luma(c);
            let k = 1.0 + self.saturation;
            c = c.map(|v| l + (v - l) * k);
        }
        // warm: more red, less blue; tint: magenta (less green) or green
        c[0] += 0.08 * self.warmth + 0.04 * self.tint;
        c[1] -= 0.08 * self.tint;
        c[2] += -0.08 * self.warmth + 0.04 * self.tint;
        if self.brightness > 0.0 {
            // (lifted toward white: highlights don't clip flat)
            c = c.map(|v| v + (1.0 - v) * self.brightness * 0.6);
        } else if self.brightness < 0.0 {
            c = c.map(|v| v * (1.0 + self.brightness * 0.6));
        }
        if self.contrast != 0.0 {
            let k = if self.contrast > 0.0 {
                1.0 + self.contrast * 1.5
            } else {
                1.0 + self.contrast * 0.8
            };
            c = c.map(|v| (v - 0.5) * k + 0.5);
        }
        c = c.map(|v| v.clamp(0.0, 1.0));
        if let Some((d, l, a)) = self.map {
            let t = luma(c);
            c = [0, 1, 2].map(|i| c[i] + (d[i] + (l[i] - d[i]) * t - c[i]) * a);
        }
        c
    }
}

fn shade(px: &mut [u8], (w, h): (u32, u32), f: &Finish, scale: f32, seed: u32) {
    let (wu, hu) = (w as usize, h as usize);
    if px.len() < wu * hu * 4 || wu == 0 || hu == 0 {
        return;
    }
    let graded = Grade::of(f);
    let top = hex(&f.gradient_top);
    let bottom = hex(&f.gradient_bottom);
    let grad = (f.gradient > 0.0)
        .then(|| top.or(bottom).zip(bottom.or(top)))
        .flatten();
    let mode = if f.gradient_mode.is_empty() {
        "normal"
    } else {
        f.gradient_mode.as_str()
    };
    let vig = f.vignette.clamp(0.0, 1.0);
    let grain = f.grain.clamp(0.0, 1.0) * 0.16;
    let cell = (f.grain_size * scale.max(0.01)).max(1.0);
    px.par_chunks_mut(wu * 4).enumerate().for_each(|(y, row)| {
        let t = if hu > 1 {
            y as f32 / (hu - 1) as f32
        } else {
            0.0
        };
        let g = grad.map(|(a, b)| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t));
        for (x, p) in row.chunks_mut(4).enumerate() {
            let mut c = [
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
            ];
            if let Some(gr) = &graded {
                c = gr.apply(c);
            }
            if let Some(g) = g {
                for i in 0..3 {
                    let l = lay(mode, c[i], g[i]).clamp(0.0, 1.0);
                    c[i] += (l - c[i]) * f.gradient;
                }
            }
            if vig > 0.0 {
                let dx = (x as f32 + 0.5) / wu as f32 * 2.0 - 1.0;
                let dy = (y as f32 + 0.5) / hu as f32 * 2.0 - 1.0;
                let d = ((dx * dx + dy * dy) / 2.0).sqrt();
                let s = ((d - 0.45) / 0.55).clamp(0.0, 1.0);
                let s = s * s * (3.0 - 2.0 * s);
                let k = 1.0 - vig * 0.85 * s;
                c = c.map(|v| v * k);
            }
            if grain > 0.0 {
                let n = hash(seed, (x as f32 / cell) as u32, (y as f32 / cell) as u32);
                c = c.map(|v| v + n * grain);
            }
            for i in 0..3 {
                p[i] = (c[i].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    });
}

/// [`frame_stage`] on the camera's part of a picture of the whole canvas, `k` times smaller
/// (as playback's pictures are: the camera's frame is cut out of them as they show).
pub fn in_camera(px: &mut [u8], (w, h): (u32, u32), k: u32, cam: [f64; 4], f: &Finish, seed: u32) {
    let k = k.max(1) as f64;
    let x0 = ((cam[0] / k).floor().max(0.0) as u32).min(w);
    let y0 = ((cam[1] / k).floor().max(0.0) as u32).min(h);
    let x1 = (((cam[0] + cam[2]) / k).ceil().max(0.0) as u32).clamp(x0, w);
    let y1 = (((cam[1] + cam[3]) / k).ceil().max(0.0) as u32).clamp(y0, h);
    let (cw, ch) = (x1 - x0, y1 - y0);
    if cw == 0 || ch == 0 || px.len() < (w * h * 4) as usize {
        return;
    }
    let row = |y: u32| ((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize;
    let mut part: Vec<u8> = (y0..y1).flat_map(|y| px[row(y)].to_vec()).collect();
    frame_stage(&mut part, (cw, ch), f, 1.0 / k as f32, seed);
    for (i, y) in (y0..y1).enumerate() {
        let n = (cw * 4) as usize;
        px[row(y)].copy_from_slice(&part[i * n..(i + 1) * n]);
    }
}

/// A cut's finish (None: none, or it changes nothing).
pub fn finish_of(s: &State, (si, ci): (usize, usize)) -> Option<&Finish> {
    s.cuts
        .scenes
        .get(si)?
        .cuts
        .get(ci)?
        .finish
        .as_ref()
        .filter(|f| !f.is_off())
}

/// Whether any cut of the scene has finishing.
pub fn scene_finished(s: &State, si: usize) -> bool {
    s.cuts.scenes.get(si).is_some_and(|sc| {
        sc.cuts
            .iter()
            .any(|c| c.finish.as_ref().is_some_and(|f| !f.is_off()))
    })
}

/// Whether playback shows the finishing (made ahead, as fast playback's pictures are):
/// asked for, and the cut (or, playing the scene, any cut of it) has some.
pub fn shows_playing(s: &State) -> bool {
    s.finish_play && scene_finished(s, s.cuts.scene)
}

/// The frame on show finished, fitted in [`PREVIEW_SIDE`] (as the card shows it): through
/// the cut's camera on this frame. Straight RGBA8 over white.
pub fn preview(e: &mut Engine, s: &State) -> (u32, u32, Vec<u8>) {
    let (si, ci, f) = (s.cuts.scene, s.cuts.cut, s.frame);
    let pairs = cuts::pairs_at(s, (si, ci, f));
    let ds: Vec<u32> = pairs.chunks(2).map(|c| c[1]).collect();
    frames::load_drawings(e, &ds);
    let cam = cuts::camera_at(s, si, ci, f);
    let c = [cam.x, cam.y, cam.w, cam.h];
    let fit = (PREVIEW_SIDE as f64 / cam.w).min(PREVIEW_SIDE as f64 / cam.h);
    let (fw, fh) = (
        ((cam.w * fit).round() as u32).max(1),
        ((cam.h * fit).round() as u32).max(1),
    );
    let k = super::export::worker::frame_shrink(c, (fw, fh));
    let p = &e.painter;
    let base = p.render_frame(&pairs, k, &[]);
    let size = p.frame_size(k);
    let roles = Roles::of(p.layers().iter().map(|l| (l.id, l.id)), &s.roles);
    let fin = finish_of(s, (si, ci)).cloned().unwrap_or_default();
    let painter = &e.painter;
    let src = canvas_stage(base, size, k, &fin, &roles, false, &|hidden| {
        painter.render_frame_alpha(&pairs, k, hidden)
    });
    let mut out = super::export::worker::framed_frame(&src, size, k, c, (fw, fh), false);
    frame_stage(&mut out, (fw, fh), &fin, fw as f32 / cam.w as f32, f);
    // (over white, as the canvas shows it)
    for px in out.chunks_mut(4) {
        let a = px[3] as u32;
        for k in 0..3 {
            px[k] = ((px[k] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
        px[3] = 255;
    }
    (fw, fh, out)
}

/// What the preview shows (the frame, its drawings, the finish, the roles, the camera).
fn preview_sig(e: &Engine, s: &State) -> u64 {
    use std::hash::{Hash, Hasher};
    let (si, ci, f) = (s.cuts.scene, s.cuts.cut, s.frame);
    let pairs = cuts::pairs_at(s, (si, ci, f));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (si, ci, f, &pairs, &s.roles).hash(&mut h);
    format!("{:?}", finish_of(s, (si, ci))).hash(&mut h);
    let c = cuts::camera_at(s, si, ci, f);
    [c.x, c.y, c.w, c.h].map(f64::to_bits).hash(&mut h);
    e.painter.edits().hash(&mut h);
    format!(
        "{:?}",
        e.painter
            .layers()
            .iter()
            .map(|l| (l.id, l.props.visible, l.props.opacity.to_bits()))
            .collect::<Vec<_>>()
    )
    .hash(&mut h);
    h.finish()
}

/// While the card is open: its preview made again when what it shows changed. Whether it
/// was.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = &s.finish_ui else {
        return false;
    };
    if e.is_stroking() || s.playing {
        return false;
    }
    let sig = preview_sig(e, s);
    if ui.preview.as_ref().is_some_and(|p| p.0 == sig) {
        return false;
    }
    let (w, h, px) = preview(e, s);
    if let Some(ui) = &mut s.finish_ui {
        ui.preview = Some((sig, w, h, Arc::new(px)));
    }
    true
}

/// Opens the card on the open cut.
pub fn open(s: &mut State) {
    s.finish_ui = Some(FinishUi {
        cut: (s.cuts.scene, s.cuts.cut),
        tab: 0,
        copied: s.finish_ui.as_ref().and_then(|u| u.copied.clone()),
        preview: None,
    });
}

fn put(s: &mut State, (si, ci): (usize, usize), f: Option<Finish>) -> bool {
    let f = f.map(Finish::fixed).filter(|f| !f.is_off());
    let Some(c) = s.cuts.scenes.get(si).and_then(|sc| sc.cuts.get(ci)) else {
        return false;
    };
    if c.finish == f {
        return false;
    }
    s.cuts.edit()[si].cuts[ci].finish = f;
    true
}

fn unit(arg: &str) -> Option<f32> {
    arg.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 1.0))
}

pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(s);
        return true;
    }
    if name == CLOSE {
        s.finish_ui = None;
        return true;
    }
    if let Some(rest) = name.strip_prefix(ROLE) {
        let mut it = rest.split_whitespace();
        let (Some(layer), Some(role)) = (it.next(), it.next()) else {
            return true;
        };
        let id = if layer == "active" {
            Some(e.painter.active_layer())
        } else {
            layer.parse::<u32>().ok()
        };
        if let Some(id) = id.filter(|id| e.painter.layers().iter().any(|l| l.id == *id))
            && ppstudio::LAYER_ROLES.contains(&role)
        {
            if role == "cel" {
                s.roles.remove(&id);
            } else {
                s.roles.insert(id, role.to_string());
            }
        }
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    // (the card follows the open cut)
    let cut = (s.cuts.scene, s.cuts.cut);
    if let Some(ui) = &mut s.finish_ui {
        ui.cut = cut;
    }
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.trim();
    let mut f = finish_of(s, cut)
        .cloned()
        .or_else(|| {
            s.cuts
                .scenes
                .get(cut.0)
                .and_then(|sc| sc.cuts.get(cut.1))
                .and_then(|c| c.finish.clone())
        })
        .unwrap_or_default();
    match word {
        "glow" => f.glow = unit(arg).unwrap_or(f.glow),
        "glow-size" => {
            if let Ok(v) = arg.parse::<f32>() {
                f.glow_size = v;
            }
        }
        "glow-from" => {
            f.glow_from = if arg == "bright" {
                arg.into()
            } else {
                String::new()
            }
        }
        "gradient" => f.gradient = unit(arg).unwrap_or(f.gradient),
        "top" => f.gradient_top = arg.to_string(),
        "bottom" => f.gradient_bottom = arg.to_string(),
        "mode" => f.gradient_mode = arg.to_string(),
        "grain" => f.grain = unit(arg).unwrap_or(f.grain),
        "grain-size" => {
            if let Ok(v) = arg.parse::<f32>() {
                f.grain_size = v;
            }
        }
        "vignette" => f.vignette = unit(arg).unwrap_or(f.vignette),
        "blur" => {
            if let Ok(v) = arg.parse::<f32>() {
                f.background_blur = v;
            }
        }
        "light" => f.cel_light_amount = unit(arg).unwrap_or(f.cel_light_amount),
        "light-colour" => f.cel_light = arg.to_string(),
        // the grade (S15-T12)
        "hue" | "saturation" | "brightness" | "contrast" | "warmth" | "tint" => {
            let Some(v) = arg.parse::<f32>().ok().filter(|v| v.is_finite()) else {
                return true;
            };
            let slot = match word {
                "hue" => &mut f.hue,
                "saturation" => &mut f.saturation,
                "brightness" => &mut f.brightness,
                "contrast" => &mut f.contrast,
                "warmth" => &mut f.warmth,
                _ => &mut f.tint,
            };
            // (to the slider's step, so steps add up to round numbers)
            *slot = if word == "hue" {
                v.round()
            } else {
                (v * 100.0).round() / 100.0
            };
        }
        "map" => f.map_amount = unit(arg).unwrap_or(f.map_amount),
        "map-dark" => f.map_dark = arg.to_string(),
        "map-light" => f.map_light = arg.to_string(),
        "grade-reset" => {
            let d = Finish::default();
            f.hue = d.hue;
            f.saturation = d.saturation;
            f.brightness = d.brightness;
            f.contrast = d.contrast;
            f.warmth = d.warmth;
            f.tint = d.tint;
            f.map_amount = d.map_amount;
            f.map_dark = d.map_dark;
            f.map_light = d.map_light;
        }
        // this cut's whole finish kept, to paste on another cut
        "copy" => {
            let fin = finish_of(s, cut).cloned();
            if let Some(ui) = &mut s.finish_ui {
                ui.copied = fin;
            }
            s.project.note = "Finish copied: go to another cut and Paste.".into();
            return true;
        }
        "paste" => {
            let Some(c) = s.finish_ui.as_ref().and_then(|u| u.copied.clone()) else {
                return true;
            };
            put(s, cut, Some(c));
            return true;
        }
        "look" => {
            if let Some((_, _, _, l)) = looks().into_iter().find(|l| l.0 == arg) {
                f = l;
            }
        }
        "clear" => {
            put(s, cut, None);
            return true;
        }
        // this cut's finish on every cut of its scene
        "to-scene" => {
            let fin = finish_of(s, cut).cloned();
            let n = s.cuts.scenes.get(cut.0).map_or(0, |sc| sc.cuts.len());
            let differs =
                (0..n).any(|ci| s.cuts.scenes[cut.0].cuts[ci].finish.as_ref() != fin.as_ref());
            if differs {
                for c in s.cuts.edit()[cut.0].cuts.iter_mut() {
                    c.finish = fin.clone();
                }
            }
            s.project.note = format!("Every cut of the scene is finished as this one ({n} cuts).");
            return true;
        }
        "play" => {
            s.finish_play = arg != "off";
            return true;
        }
        "tab" => {
            if let (Some(ui), Ok(t)) = (&mut s.finish_ui, arg.parse::<usize>()) {
                ui.tab = t.min(3);
            }
            return true;
        }
        _ => return true,
    }
    put(s, cut, Some(f));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, c: [u8; 4]) -> Vec<u8> {
        (0..w * h).flat_map(|_| c).collect()
    }

    #[test]
    fn softening_spreads_a_dot_and_keeps_its_colour() {
        let (w, h) = (64, 64);
        let mut px = vec![0u8; w * h * 4];
        for y in 30..34 {
            for x in 30..34 {
                px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[255, 40, 0, 255]);
            }
        }
        let s = soften(&px, w, h, 8.0);
        let at = |x: usize, y: usize| &s[(y * w + x) * 4..(y * w + x) * 4 + 4];
        // spread out, fainter at the middle, colour kept
        assert!(at(32, 32)[3] < 255 && at(32, 32)[3] > 5, "{:?}", at(32, 32));
        assert!(at(38, 32)[3] > 0, "{:?}", at(38, 32));
        assert!(at(32, 32)[0] > 200 && at(32, 32)[2] < 30);
        assert_eq!(at(0, 0)[3], 0);
        // a big radius takes the quick way and still spreads
        let big = soften(&px, w, h, 30.0);
        assert!(big[(32 * w + 50) * 4 + 3] > 0);
    }

    #[test]
    fn glow_from_an_effect_layer_lights_round_it() {
        let (w, h) = (48u32, 48u32);
        let base = solid(48, 48, [20, 20, 30, 255]);
        let mut spark = vec![0u8; 48 * 48 * 4];
        for y in 22..26 {
            for x in 22..26 {
                spark[(y * 48 + x) * 4..(y * 48 + x) * 4 + 4]
                    .copy_from_slice(&[255, 220, 120, 255]);
            }
        }
        let roles = Roles {
            background: vec![1],
            cels: vec![2],
            effects: vec![3],
        };
        let f = Finish {
            glow: 0.8,
            glow_size: 10.0,
            ..Finish::default()
        };
        let asked = std::cell::RefCell::new(Vec::new());
        let out = canvas_stage(base.clone(), (w, h), 1, &f, &roles, false, &|hidden| {
            asked.borrow_mut().push(hidden.to_vec());
            spark.clone()
        });
        // the effects alone were asked for (the rest hidden)
        assert_eq!(asked.borrow().as_slice(), &[vec![1, 2]]);
        let near = &out[(24 * 48 + 30) * 4..(24 * 48 + 30) * 4 + 3];
        let far = &out[(2 * 48 + 2) * 4..(2 * 48 + 2) * 4 + 3];
        assert!(near[0] > 60, "lit round the spark: {near:?}");
        assert_eq!(
            far,
            &base[(2 * 48 + 2) * 4..(2 * 48 + 2) * 4 + 3],
            "far: as it was"
        );
    }

    #[test]
    fn a_soft_background_and_lit_cels_composite_the_roles_apart() {
        let (w, h) = (32u32, 32u32);
        let n = 32 * 32 * 4;
        // background: a red half; cels: a grey square in the middle
        let mut bg = vec![0u8; n];
        for y in 0..32 {
            for x in 0..16 {
                bg[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let mut cel = vec![0u8; n];
        for y in 12..20 {
            for x in 12..20 {
                cel[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4].copy_from_slice(&[200, 200, 200, 255]);
            }
        }
        let roles = Roles {
            background: vec![1],
            cels: vec![2],
            effects: Vec::new(),
        };
        let f = Finish {
            background_blur: 6.0,
            cel_light: "#ff8000".into(),
            cel_light_amount: 1.0,
            ..Finish::default()
        };
        assert!(splits(&f, &roles));
        let out = canvas_stage(vec![255; n], (w, h), 1, &f, &roles, false, &|hidden| {
            if hidden.contains(&1) && hidden.contains(&2) {
                vec![0; n]
            } else if hidden.contains(&1) {
                cel.clone()
            } else {
                bg.clone()
            }
        });
        let at = |x: usize, y: usize| out[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4].to_vec();
        // the edge of the red half is soft now (pink across it)
        let edge = at(17, 2);
        assert!(edge[0] > 255 / 3 && edge[1] < 250, "{edge:?}");
        // the cel took the orange light (blue down)
        let c = at(16, 16);
        assert!(c[0] > c[2] + 60, "{c:?}");
    }

    #[test]
    fn the_gradient_vignette_and_grain_change_the_frame() {
        let (w, h) = (40u32, 30u32);
        let mut px = solid(40, 30, [200, 200, 200, 255]);
        let f = Finish {
            gradient_top: "#000000".into(),
            gradient_bottom: "#ffffff".into(),
            gradient: 1.0,
            gradient_mode: "normal".into(),
            ..Finish::default()
        };
        frame_stage(&mut px, (w, h), &f, 1.0, 0);
        assert!(px[0] < 10, "top black");
        assert!(px[((29 * 40) + 5) * 4] > 245, "bottom white");
        // vignette: corners darker than the middle
        let mut v = solid(40, 30, [200, 200, 200, 255]);
        let f = Finish {
            vignette: 1.0,
            ..Finish::default()
        };
        frame_stage(&mut v, (w, h), &f, 1.0, 0);
        assert!(v[0] < v[((15 * 40) + 20) * 4]);
        // grain: new each frame
        let f = Finish {
            grain: 1.0,
            ..Finish::default()
        };
        let mut a = solid(40, 30, [128, 128, 128, 255]);
        let mut b = a.clone();
        frame_stage(&mut a, (w, h), &f, 1.0, 1);
        frame_stage(&mut b, (w, h), &f, 1.0, 2);
        assert_ne!(a, b);
        assert!(a.chunks(4).any(|p| p[0] != 128));
    }

    #[test]
    fn a_finish_is_kept_with_its_cut_and_undone() {
        let mut e = Engine::new(64, 36);
        let mut s = State::demo();
        let cut = (s.cuts.scene, s.cuts.cut);
        assert!(apply(&mut e, &mut s, OPEN));
        assert!(apply(&mut e, &mut s, &format!("{LOOK}night")));
        let f = finish_of(&s, cut).expect("finished");
        assert!(f.glow > 0.0 && f.vignette > 0.0);
        assert!(apply(&mut e, &mut s, &format!("{GLOW}0")));
        assert_eq!(finish_of(&s, cut).unwrap().glow, 0.0);
        // roles: by layer
        let id = e.painter.active_layer();
        assert!(apply(&mut e, &mut s, &format!("{ROLE}{id} effect")));
        assert_eq!(role_of(&s, id), "effect");
        assert!(apply(&mut e, &mut s, &format!("{ROLE}{id} cel")));
        assert!(!s.roles.contains_key(&id));
        // cleared: nothing
        assert!(apply(&mut e, &mut s, "Finish: clear"));
        assert!(finish_of(&s, cut).is_none());
        // the preview is made
        frames::sync(&mut e, &mut s);
        open(&mut s);
        assert!(tick(&mut e, &mut s));
        let (_, w, h, px) = s.finish_ui.as_ref().unwrap().preview.clone().unwrap();
        assert_eq!(px.len(), (w * h * 4) as usize);
    }

    /// The grade (S15-T12): each control moves the colours the way it says, off is as drawn.
    #[test]
    fn the_grade_moves_colours_the_way_it_says() {
        assert_eq!(Grade::of(&Finish::default()), None);
        let g = |f: Finish| Grade::of(&f).expect("graded");
        let red = [0.8, 0.2, 0.2];
        let grey = [0.5, 0.5, 0.5];
        // the hue turned half round: red becomes cyan-ish
        let c = g(Finish {
            hue: 180.0,
            ..Finish::default()
        })
        .apply(red);
        assert!(c[0] < c[1] && c[0] < c[2], "{c:?}");
        // no saturation: grey, keeping its lightness
        let c = g(Finish {
            saturation: -1.0,
            ..Finish::default()
        })
        .apply(red);
        assert!(
            (c[0] - c[1]).abs() < 1e-4 && (c[1] - c[2]).abs() < 1e-4,
            "{c:?}"
        );
        // warmer: more red, less blue; magenta: less green
        let c = g(Finish {
            warmth: 1.0,
            ..Finish::default()
        })
        .apply(grey);
        assert!(c[0] > 0.55 && c[2] < 0.45, "{c:?}");
        let c = g(Finish {
            tint: 1.0,
            ..Finish::default()
        })
        .apply(grey);
        assert!(c[1] < 0.45, "{c:?}");
        // brighter and darker; more contrast spreads light and dark apart
        let up = g(Finish {
            brightness: 0.5,
            ..Finish::default()
        });
        assert!(up.apply(grey)[0] > 0.6 && up.apply([1.0; 3])[0] <= 1.0);
        let down = g(Finish {
            brightness: -0.5,
            ..Finish::default()
        });
        assert!(down.apply(grey)[0] < 0.4);
        let more = g(Finish {
            contrast: 0.5,
            ..Finish::default()
        });
        assert!(more.apply([0.3; 3])[0] < 0.3 && more.apply([0.7; 3])[0] > 0.7);
        // a gradient map: black to its dark colour, white to its light one
        let map = g(Finish {
            map_dark: "#1b2a5e".into(),
            map_light: "#fff1c9".into(),
            map_amount: 1.0,
            ..Finish::default()
        });
        let d = map.apply([0.0; 3]);
        assert!(
            (d[0] - 0x1b as f32 / 255.0).abs() < 0.01 && (d[2] - 0x5e as f32 / 255.0).abs() < 0.01
        );
        let l = map.apply([1.0; 3]);
        assert!((l[1] - 0xf1 as f32 / 255.0).abs() < 0.01, "{l:?}");
        // a graded finish isn't off; its numbers are kept in range
        let f = Finish {
            warmth: 3.0,
            hue: 400.0,
            saturation: f32::NAN,
            map_dark: "blue".into(),
            ..Finish::default()
        }
        .fixed();
        assert_eq!((f.warmth, f.hue, f.saturation), (1.0, 180.0, 0.0));
        assert!(f.map_dark.is_empty());
        assert!(!f.is_off());
    }

    /// Done when (S15-T12): a cut's grade shows the same in playback and export: both
    /// finish frames through [`frame_stage`], so a graded frame is graded either way.
    #[test]
    fn a_grade_is_on_the_frame_as_it_plays_and_exports() {
        let f = Finish {
            map_dark: "#ff0000".into(),
            map_light: "#ff0000".into(),
            map_amount: 1.0,
            ..Finish::default()
        };
        let mut px = solid(8, 8, [40, 200, 90, 255]);
        frame_stage(&mut px, (8, 8), &f, 1.0, 3);
        assert!(
            px.chunks(4).all(|p| p[0] > 250 && p[1] < 5 && p[2] < 5),
            "{:?}",
            &px[..4]
        );
        // (the grain alone leaves the grade out: it isn't laid twice)
        let mut px2 = solid(8, 8, [40, 200, 90, 255]);
        grain_stage(&mut px2, (8, 8), &f, 1.0, 3);
        assert_eq!(&px2[..4], &[40, 200, 90, 255]);
    }

    #[test]
    fn the_grade_is_set_reset_copied_and_pasted_between_cuts() {
        let mut e = Engine::new(64, 36);
        let mut s = State::demo();
        let second = crate::shell::engine::frames::cuts::CutData {
            id: 99,
            name: "Two".into(),
            ..Default::default()
        };
        s.cuts.edit()[0].cuts.push(second);
        let first = (s.cuts.scene, s.cuts.cut);
        assert!(apply(&mut e, &mut s, OPEN));
        let rev = s.cuts.rev;
        assert!(apply(&mut e, &mut s, "Finish: warmth 0.30000001"));
        assert!(apply(&mut e, &mut s, "Finish: hue -45"));
        assert!(apply(&mut e, &mut s, "Finish: map-dark #1b2a5e"));
        assert!(apply(&mut e, &mut s, "Finish: map 0.5"));
        assert_eq!(s.cuts.rev, rev + 4, "each one undo step");
        let f = finish_of(&s, first).expect("graded").clone();
        assert_eq!((f.warmth, f.hue, f.map_amount), (0.3, -45.0, 0.5));
        // copied, then pasted on the other cut
        assert!(apply(&mut e, &mut s, "Finish: copy"));
        let other = s.cuts.scenes[first.0].cuts.len() - 1;
        s.cuts.cut = other;
        assert_eq!(finish_of(&s, (first.0, other)), None);
        assert!(apply(&mut e, &mut s, PASTE));
        assert_eq!(finish_of(&s, (first.0, other)), Some(&f));
        // reset: the grade goes, the rest of the finish stays (here: nothing, so it's off)
        assert!(apply(&mut e, &mut s, "Finish: glow 0.4"));
        assert!(apply(&mut e, &mut s, "Finish: grade-reset"));
        let g = finish_of(&s, (first.0, other)).expect("the glow stays");
        assert!(!g.graded() && g.glow > 0.0);
        // (a word that isn't a number changes nothing)
        let rev = s.cuts.rev;
        assert!(apply(&mut e, &mut s, "Finish: contrast lots"));
        assert_eq!(s.cuts.rev, rev);
    }
}
