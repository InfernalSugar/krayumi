//! Light sources (Guides › Light sources…): lights placed over the drawing, as many as
//! wanted, each dragged round the canvas, with its own colour, strength and height, to see
//! how the drawing's shapes would be lit, as a help for shading.
//!
//! - **The lights** are part of the guides ([`Lighting`]), kept with the project: a lamp
//!   (it lights what's nearest most) or sunlight (one direction everywhere, from the
//!   canvas's middle towards it). A light's handle on the canvas drags it.
//! - **The shapes** are read from the drawing as it shows: every part the line art closes
//!   off (and every painted area) is taken as a rounded form, puffed up from its outline
//!   like a pillow ([`geometry`]: as high in the middle as it's wide, a round profile). A
//!   flat drawing has no depth, so it's an estimate: right for simple forms (a head, an
//!   arm, a ball, a sleeve), not for small detail. Parts that fill the canvas (a painted
//!   background) are taken as flat, facing you.
//! - **The preview** ([`shade`]) is a light map multiplied into the canvas on screen
//!   only: the side away from the lights darker, each light's colour on what it reaches,
//!   a highlight where a shiny form faces it. Never in the drawing or its exports.
//! - **Styles**: soft and round; cel shading's flat bands; or cast shadows, a hard line
//!   where light turns to shadow, the shadow fading darker as it turns away, and every
//!   shape casting a hard shadow on the others and on the paper ([`blocked_by`]: a ray
//!   walked towards the light over the shapes' heights).
//! - **Build** paints it in: a Shading layer (Multiply) and a Highlights layer (Screen) on
//!   top, for the frame on show, as plain paint to paint over. One undo step. The preview
//!   is hidden after it (over the layers it would light the drawing twice).
//! - **The pose mannequin** is lit by the same lights ([`camera_lamps`]).
//!
//! Actions (`Action::Other`): [`OPEN`], `Light sources: close`, `… show on|off`,
//! `… add`, `… remove <i>`, `… pick <i>`, `… move <i> <x> <y>`, `… colour <i> #rrggbb`,
//! `… strength <i> <0–2>`, `… height <i> <0.02–2>`, `… sun <i> on|off`,
//! `… switch <i> on|off`, `… style soft|cel|cast`, `… ambient <0–1>`, `… gloss <0–1>`, `… preview <0–1>`, `… build`.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use rayon::prelude::*;

use super::Engine;
use super::mannequin::render::LampLight;
use super::tools::guides::{Lighting, MOST_LAMPS, new_lamp};
use crate::state::State;

pub const OPEN: &str = "Light sources…";
pub const PREFIX: &str = "Light sources: ";
pub const CLOSE: &str = "Light sources: close";
/// (spelt out: practice checks look for them)
pub const ADD: &str = "Light sources: add";
pub const BUILD: &str = "Light sources: build";
/// The built layers' names.
pub const SHADING_LAYER: &str = "Light: shading";
pub const HIGHLIGHT_LAYER: &str = "Light: highlights";
/// The light map's longer side (px): the shapes are read at this size, and the light is
/// worked out at it (light changes slowly across a form, so it's smooth enlarged).
pub const MAP_SIDE: u32 = 640;
/// How long the pen must rest before the shapes are read again after a change.
const SETTLE: Duration = Duration::from_millis(350);

/// The card's state ([`State::light_guide`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LightGuideUi {
    /// the light picked (its settings on the card)
    pub picked: usize,
    pub note: String,
}

/// The light map over the canvas ([`State::light_map`]): straight RGBA, `w` × `h`, the
/// canvas's shape. Each colour is how much light falls there, halved (128: as it is,
/// darker below, brighter above); alpha: where the drawing's shapes are.
#[derive(Debug, Clone, PartialEq)]
pub struct LightMap {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// The shapes read from the drawing, at the light map's size.
#[derive(Debug, Clone, Default)]
pub struct Geometry {
    pub w: usize,
    pub h: usize,
    /// canvas pixels per map pixel
    pub scale: f32,
    /// 1 where there's a shape
    pub mask: Vec<u8>,
    /// how high the surface is (canvas pixels)
    pub height: Vec<f32>,
    /// its normal (y down, z towards you)
    pub normal: Vec<[f32; 3]>,
}

/// What the shapes were read for: the painter's edits, the frame, the canvas's size, how
/// many layers show.
type Key = (u64, u64, u32, u32, u64);

/// The engine's side: the shapes read, the key they were read for, a read under way.
#[derive(Default)]
pub struct Cache {
    geo: Option<Arc<Geometry>>,
    key: Option<Key>,
    reading: Option<Receiver<Geometry>>,
    /// the key being read, and when it was asked
    asked: Option<(Key, Instant)>,
    /// what the map was last shaded with
    shaded: Option<(Lighting, usize)>,
    geo_n: usize,
}

/// A colour "#rrggbb" as 0–1 numbers (white if it isn't one).
pub fn rgb(hex: &str) -> [f32; 3] {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return [1.0; 3];
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map_or(1.0, |v| v as f32 / 255.0);
    [c(0), c(2), c(4)]
}

/// 0–1 numbers as "#rrggbb".
pub fn hex(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// Ready-made light colours: (name, colour).
pub const COLOURS: [(&str, &str); 8] = [
    ("Daylight", "#ffffff"),
    ("Warm sun", "#fff2d6"),
    ("Sunset", "#ffb36b"),
    ("Candle", "#ff8a3d"),
    ("Sky", "#9cc8ff"),
    ("Moon", "#b9c3ff"),
    ("Neon pink", "#ff4fd2"),
    ("Toxic green", "#7dff6a"),
];

/// The map's size for a `w` × `h` canvas (its longer side [`MAP_SIDE`] at most).
pub fn map_size(w: u32, h: u32) -> (usize, usize) {
    let k = (MAP_SIDE as f32 / w.max(h).max(1) as f32).min(1.0);
    (
        ((w as f32 * k).round() as usize).max(1),
        ((h as f32 * k).round() as usize).max(1),
    )
}

/// The picture (straight RGBA, `w` × `h`) made `sw` × `sh` by averaging (colour weighted
/// by how opaque it is); a block with dark line art in it keeps that ink, whole, so thin
/// lines still close off the shapes they draw.
pub fn shrink(rgba: &[u8], w: usize, h: usize, sw: usize, sh: usize) -> Vec<u8> {
    let mut out = vec![0u8; sw * sh * 4];
    out.par_chunks_mut(sw * 4).enumerate().for_each(|(y, row)| {
        let y0 = y * h / sh;
        let y1 = ((y + 1) * h / sh).max(y0 + 1).min(h);
        for x in 0..sw {
            let x0 = x * w / sw;
            let x1 = ((x + 1) * w / sw).max(x0 + 1).min(w);
            let mut acc = [0f32; 4];
            // (the darkest ink in the block, if any)
            let mut inked: Option<[u8; 4]> = None;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let p = &rgba[(yy * w + xx) * 4..(yy * w + xx) * 4 + 4];
                    if ink(p) && inked.is_none_or(|q| luma(p) < luma(&q)) {
                        inked = Some([p[0], p[1], p[2], 255]);
                    }
                    let a = p[3] as f32;
                    for c in 0..3 {
                        acc[c] += p[c] as f32 * a;
                    }
                    acc[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            let o = &mut row[x * 4..x * 4 + 4];
            if let Some(q) = inked {
                o.copy_from_slice(&q);
            } else if acc[3] > 0.0 {
                for c in 0..3 {
                    o[c] = (acc[c] / acc[3]).round() as u8;
                }
                o[3] = (acc[3] / n).round() as u8;
            }
        }
    });
    out
}

/// Whether a pixel is paint (opaque enough, and not paper white).
fn painted(p: &[u8]) -> bool {
    p[3] > 128 && p[..3].iter().any(|&c| c < 232)
}

/// Whether a pixel is line art (dark ink).
fn ink(p: &[u8]) -> bool {
    p[3] > 128 && luma(p) < 80
}

/// A pixel's lightness (0–255).
fn luma(p: &[u8]) -> u32 {
    (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) / 256
}

/// The parts of a picture (`w` wide, straight RGBA): each 4-connected run of pixels that
/// pass `keep` and aren't walls, a label each (0: none), and their sizes.
fn parts(keep: &[bool], wall: &[bool], w: usize) -> (Vec<u32>, Vec<usize>) {
    let n = keep.len();
    let h = n / w.max(1);
    let mut label = vec![0u32; n];
    let mut sizes = vec![0usize];
    let mut stack = Vec::new();
    for start in 0..n {
        if !keep[start] || wall[start] || label[start] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        let mut count = 0;
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            count += 1;
            let (x, y) = (i % w, i / w);
            let mut go = |j: usize| {
                if keep[j] && !wall[j] && label[j] == 0 {
                    label[j] = id;
                    stack.push(j);
                }
            };
            if x > 0 {
                go(i - 1);
            }
            if x + 1 < w {
                go(i + 1);
            }
            if y > 0 {
                go(i - w);
            }
            if y + 1 < h {
                go(i + w);
            }
        }
        sizes.push(count);
    }
    (label, sizes)
}

/// The shapes inflated: `u` with ∇²u = −4 inside (`inside`), 0 on their outlines, so
/// that √u is a half ball for a disc (u = R² − r²) and smooth for any outline. Solved
/// coarse to fine: each level's answer, enlarged, starts the next, which a few sweeps
/// (over-relaxed Gauss–Seidel) settle. The canvas's edge isn't an outline: a shape running
/// off it is cut there, not rounded.
pub fn inflate(inside: &[bool], w: usize, h: usize) -> Vec<f32> {
    const BASE: usize = 40;
    if w <= BASE || h <= BASE {
        let mut u = vec![0f32; w * h];
        relax(&mut u, inside, w, h, 400, 1.9);
        return u;
    }
    // a level half the size: a cell is inside only if all its pixels are (thin lines
    // between parts stay between them)
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut ci = vec![false; cw * ch];
    for (j, c) in ci.iter_mut().enumerate() {
        let (cx, cy) = (j % cw, j / cw);
        *c = (0..4).all(|k| {
            let (x, y) = ((cx * 2 + k % 2).min(w - 1), (cy * 2 + k / 2).min(h - 1));
            inside[y * w + x]
        });
    }
    let cu = inflate(&ci, cw, ch);
    // (a level's numbers are in its own pixels: four times as big a pixel finer)
    let mut u: Vec<f32> = (0..w * h)
        .map(|i| {
            if !inside[i] {
                return 0.0;
            }
            let (x, y) = (i % w, i / w);
            cu[(y / 2).min(ch - 1) * cw + (x / 2).min(cw - 1)] * 4.0
        })
        .collect();
    relax(&mut u, inside, w, h, 30, 1.8);
    u
}

/// Sweeps of over-relaxed Gauss–Seidel for ∇²u = −4 inside, 0 outside, the canvas's
/// edge mirrored.
fn relax(u: &mut [f32], inside: &[bool], w: usize, h: usize, sweeps: usize, omega: f32) {
    for _ in 0..sweeps {
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if !inside[i] {
                    continue;
                }
                let here = u[i];
                let l = if x > 0 { u[i - 1] } else { here };
                let r = if x + 1 < w { u[i + 1] } else { here };
                let t = if y > 0 { u[i - w] } else { here };
                let b = if y + 1 < h { u[i + w] } else { here };
                let gs = (l + r + t + b + 4.0) / 4.0;
                u[i] = here + omega * (gs - here);
            }
        }
    }
}

/// The drawing's shapes from its picture at the map's size (`w` × `h`, straight RGBA),
/// `scale` canvas pixels a map pixel: which pixels are shapes, how high each is, and its
/// normal.
pub fn geometry(small: &[u8], w: usize, h: usize, scale: f32) -> Geometry {
    let n = w * h;
    if n == 0 || small.len() != n * 4 {
        return Geometry::default();
    }
    let px = |i: usize| &small[i * 4..i * 4 + 4];
    let wall: Vec<bool> = (0..n).map(|i| ink(px(i))).collect();
    // the areas the line art closes off (white or not) are shapes, and so is paint
    let all = vec![true; n];
    let (areas, _) = parts(&all, &wall, w);
    let mut outside = std::collections::HashSet::new();
    for x in 0..w {
        outside.insert(areas[x]);
        outside.insert(areas[(h - 1) * w + x]);
    }
    for y in 0..h {
        outside.insert(areas[y * w]);
        outside.insert(areas[y * w + w - 1]);
    }
    let shape: Vec<bool> = (0..n)
        .map(|i| painted(px(i)) || (areas[i] != 0 && !outside.contains(&areas[i])))
        .collect();
    let (label, sizes) = parts(&shape, &wall, w);
    // a part touching three or more of the canvas's sides is the background: flat
    let mut sides = vec![0u8; sizes.len()];
    for x in 0..w {
        sides[label[x] as usize] |= 1;
        sides[label[(h - 1) * w + x] as usize] |= 2;
    }
    for y in 0..h {
        sides[label[y * w] as usize] |= 4;
        sides[label[y * w + w - 1] as usize] |= 8;
    }
    let flat: Vec<bool> = sides.iter().map(|s| s.count_ones() >= 3).collect();
    // each part inflated from its outline (a disc becomes a half ball): smooth, with no
    // ridge down its middle
    let parted: Vec<bool> = (0..n)
        .map(|i| {
            let l = label[i] as usize;
            l != 0 && !flat[l]
        })
        .collect();
    let mut height: Vec<f32> = inflate(&parted, w, h)
        .into_iter()
        .map(|u| u.max(0.0).sqrt())
        .collect();
    // the lines between parts: as high as the parts round them (no trench along each line)
    for _ in 0..2 {
        let before = height.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if !(wall[i] && shape_near(&shape, &wall, w, h, x, y)) {
                    continue;
                }
                let mut acc = 0.0;
                let mut k = 0.0;
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if label[j] != 0 || wall[j] {
                        acc += before[j];
                        k += 1.0;
                    }
                }
                if k > 0.0 {
                    height[i] = acc / k;
                }
            }
        }
    }
    // smoothed a little, inside the shapes
    let inside: Vec<bool> = (0..n)
        .map(|i| label[i] != 0 || (wall[i] && height[i] > 0.0))
        .collect();
    for _ in 0..2 {
        let before = height.clone();
        height.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, v) in row.iter_mut().enumerate() {
                let i = y * w + x;
                if !inside[i] {
                    continue;
                }
                let mut acc = 0.0;
                let mut k = 0.0;
                for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                            continue;
                        }
                        let j = ny as usize * w + nx as usize;
                        if inside[j] {
                            acc += before[j];
                            k += 1.0;
                        }
                    }
                }
                *v = acc / k;
            }
        });
    }
    let at = |x: i64, y: i64, here: f32| -> f32 {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return here;
        }
        let j = y as usize * w + x as usize;
        if inside[j] { height[j] } else { 0.0 }
    };
    let normal: Vec<[f32; 3]> = (0..n)
        .into_par_iter()
        .map(|i| {
            if !inside[i] {
                return [0.0, 0.0, 1.0];
            }
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            let hh = height[i];
            let gx = (at(x + 1, y, hh) - at(x - 1, y, hh)) / 2.0;
            let gy = (at(x, y + 1, hh) - at(x, y - 1, hh)) / 2.0;
            unit([-gx, -gy, 1.0])
        })
        .collect();
    let mask = inside.iter().map(|&b| b as u8).collect();
    Geometry {
        w,
        h,
        scale,
        mask,
        height: height.iter().map(|v| v * scale).collect(),
        normal,
    }
}

/// Whether a wall pixel touches a shape (a line drawn round or inside one).
fn shape_near(shape: &[bool], wall: &[bool], w: usize, h: usize, x: usize, y: usize) -> bool {
    [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)]
        .iter()
        .any(|(dx, dy)| {
            let (nx, ny) = (x as i64 + dx, y as i64 + dy);
            nx >= 0
                && ny >= 0
                && nx < w as i64
                && ny < h as i64
                && shape[ny as usize * w + nx as usize]
                && !wall[ny as usize * w + nx as usize]
        })
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How much light of each colour falls on a surface at canvas point `p` (x, y, height)
/// facing `n`, from the lights of `l` on a `w` × `h` canvas (1: as it is; below, darker;
/// above, brighter), and the highlight's share of that.
pub fn light_at(l: &Lighting, p: [f32; 3], n: [f32; 3], w: f32, h: f32) -> ([f32; 3], [f32; 3]) {
    light_at_with(l, p, n, w, h, &|_, _| false)
}

/// [`light_at`], with `blocked(dir, reach)` saying whether something stands between the
/// point and a light (towards `dir`, within `reach` canvas pixels across): what the Cast
/// shadows style asks ([`blocked_by`]).
pub fn light_at_with(
    l: &Lighting,
    p: [f32; 3],
    n: [f32; 3],
    w: f32,
    h: f32,
    blocked: &(dyn Fn([f32; 3], f32) -> bool + Sync),
) -> ([f32; 3], [f32; 3]) {
    let long = w.max(h).max(1.0);
    let amb = l.ambient.clamp(0.0, 1.0);
    let mut diff = [amb; 3];
    let mut spec = [0f32; 3];
    let shiny = l.gloss.clamp(0.0, 1.0);
    let power = 6.0 + 58.0 * shiny;
    // (less round: the facing turned towards you, flatter forms)
    // (a value from a file that isn't a number: as if unset)
    let round = if l.round.is_finite() {
        l.round.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let n = unit([n[0] * round, n[1] * round, n[2] * round + (1.0 - round)]);
    // (cel shading: where light turns to shadow, as a share of facing the light)
    let edge = 0.05
        + 0.85
            * if l.edge.is_finite() {
                l.edge.clamp(0.0, 1.0)
            } else {
                0.5
            };
    for lamp in l.lit() {
        let c = rgb(&lamp.colour);
        let k = lamp.strength.clamp(0.0, 4.0);
        let z = lamp.height.max(0.01) * long;
        let (dir, fall, reach) = if lamp.sun {
            (
                unit([lamp.at[0] - w / 2.0, lamp.at[1] - h / 2.0, z]),
                1.0,
                f32::INFINITY,
            )
        } else {
            let v = [lamp.at[0] - p[0], lamp.at[1] - p[1], z - p[2]];
            let d = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            // (fading with distance, gently: still a little light across the canvas)
            let t = d / long;
            (unit(v), 1.0 / (1.0 + 1.6 * t * t), v[0].hypot(v[1]))
        };
        let raw = dot(n, dir).max(0.0);
        let lit = if l.cast {
            // a hard line where it turns, then a fade into the dark; a lit part in
            // another shape's shadow takes the shadow's tone
            if raw >= edge && !blocked(dir, reach) {
                1.0
            } else {
                cast_fade(raw.min(edge), edge)
            }
        } else if l.cel {
            cel_band(raw, edge, l.tones)
        } else {
            raw
        };
        let half = unit([dir[0], dir[1], dir[2] + 1.0]);
        // (no shine in a cast shadow)
        let s = if raw > 0.0 && shiny > 0.0 && (!l.cast || lit >= 1.0) {
            let glint = dot(n, half).max(0.0).powf(power);
            if l.cel || l.cast {
                // (a hard-edged shine where the soft one would be strong)
                if glint > 0.5 { shiny } else { 0.0 }
            } else {
                glint * shiny * 1.4
            }
        } else {
            0.0
        };
        for i in 0..3 {
            diff[i] += (1.0 - amb) * c[i] * k * lit * fall;
            spec[i] += c[i] * k * s * fall;
        }
    }
    (diff, spec)
}

/// Cel shading's band for a surface facing the light `raw` (0–1): fully lit past `edge`;
/// with three tones, half-lit for the band before it; else in shadow.
pub fn cel_band(raw: f32, edge: f32, tones: u8) -> f32 {
    if raw >= edge {
        1.0
    } else if tones >= 3 && raw >= edge * 0.45 {
        0.5
    } else {
        0.0
    }
}

/// The Cast shadows style's shadow (0–1 of the light) for a surface facing the light
/// `raw` (below `edge`): lightest by the line where it turns, darker as it turns away.
pub fn cast_fade(raw: f32, edge: f32) -> f32 {
    let t = (raw / edge.max(1e-4)).clamp(0.0, 1.0);
    0.05 + 0.3 * t * t
}

/// Whether the shapes `g` stand between canvas point `p` (x, y, height) and a light
/// towards `dir` (within `reach` canvas pixels across): a ray walked across the shapes'
/// heights a map pixel at a time, until it's above the highest.
pub fn blocked_by(g: &Geometry, top: f32, p: [f32; 3], dir: [f32; 3], reach: f32) -> bool {
    let flat = dir[0].hypot(dir[1]);
    if flat < 1e-4 || g.w == 0 {
        return false;
    }
    let (sx, sy, rise) = (dir[0] / flat, dir[1] / flat, dir[2] / flat);
    let step = g.scale.max(1e-3);
    // (a little above the surface: a shape never shades itself where it faces the light)
    let lift = 1.5 * step;
    let mut t = 1.5 * step;
    while t < reach {
        let z = p[2] + lift + rise * t;
        if z > top {
            return false;
        }
        let (x, y) = ((p[0] + sx * t) / step, (p[1] + sy * t) / step);
        if x < 0.0 || y < 0.0 || x >= g.w as f32 || y >= g.h as f32 {
            return false;
        }
        let j = y as usize * g.w + x as usize;
        if g.mask[j] != 0 && g.height[j] > z {
            return true;
        }
        t += step;
    }
    false
}

/// The light at the map's pixel `i` (before halving: the true numbers), or None where
/// there's no shape and, in the Cast shadows style, no shadow cast on the paper.
pub fn map_light(
    g: &Geometry,
    l: &Lighting,
    paper: &Lighting,
    top: f32,
    i: usize,
    w: f32,
    h: f32,
) -> Option<[f32; 3]> {
    let p = [
        ((i % g.w) as f32 + 0.5) * g.scale,
        ((i / g.w) as f32 + 0.5) * g.scale,
        if g.mask[i] == 0 { 0.0 } else { g.height[i] },
    ];
    let block = |dir: [f32; 3], reach: f32| blocked_by(g, top, p, dir, reach);
    if g.mask[i] != 0 {
        let (d, s) = light_at_with(l, p, g.normal[i], w, h, &block);
        return Some([d[0] + s[0], d[1] + s[1], d[2] + s[2]]);
    }
    if !l.cast {
        return None;
    }
    // the paper: lying flat, as it is unless a shape's shadow falls on it
    let open = light_at_with(paper, p, [0.0, 0.0, 1.0], w, h, &|_, _| false).0;
    let shaded = light_at_with(paper, p, [0.0, 0.0, 1.0], w, h, &block).0;
    if (0..3).all(|c| shaded[c] >= open[c] - 1e-4) {
        return None;
    }
    Some(std::array::from_fn(|c| {
        (shaded[c] / open[c].max(1e-4)).min(1.0)
    }))
}

/// The lights as the paper takes them ([`map_light`]): lit wherever a light reaches it,
/// however low (the shadow line is the shapes'), so only a cast shadow darkens it.
pub fn paper_lighting(l: &Lighting) -> Lighting {
    Lighting {
        edge: 0.0,
        ..l.clone()
    }
}

/// The shapes' highest point (canvas pixels).
fn tallest(g: &Geometry) -> f32 {
    g.height.iter().copied().fold(0.0, f32::max)
}

/// The light map for the shapes `g` lit by `l` (a canvas `w` × `h`): see [`LightMap`].
pub fn shade(g: &Geometry, l: &Lighting, w: f32, h: f32) -> Vec<u8> {
    let mut out = vec![0u8; g.w * g.h * 4];
    if g.mask.is_empty() {
        return out;
    }
    let top = tallest(g);
    let paper = paper_lighting(l);
    out.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
        let Some(v) = map_light(g, l, &paper, top, i, w, h) else {
            o.copy_from_slice(&[128, 128, 128, 0]);
            return;
        };
        for c in 0..3 {
            o[c] = (v[c] / 2.0 * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        o[3] = 255;
    });
    out
}

/// The lights as the pose mannequin takes them: each light's direction in the camera's
/// frame (x right, y up, z towards you), its colour times its strength; and the ambient
/// light. Lamps are taken from the canvas's middle (the figure's place), so near or far
/// only changes how strong they are a little.
pub fn camera_lamps(l: &Lighting, w: f32, h: f32) -> (Vec<LampLight>, f32) {
    let long = w.max(h).max(1.0);
    let lamps = l
        .lit()
        .map(|lamp| {
            let (dx, dy) = (lamp.at[0] - w / 2.0, lamp.at[1] - h / 2.0);
            let z = lamp.height.max(0.01) * long;
            let dir = unit([dx, -dy, z]);
            let fall = if lamp.sun {
                1.0
            } else {
                let t = (dx * dx + dy * dy + z * z).sqrt() / long;
                (1.0 / (1.0 + 1.6 * t * t)).max(0.35) / (1.0 / (1.0 + 1.6 * 0.16))
            };
            let c = rgb(&lamp.colour);
            let k = lamp.strength.clamp(0.0, 4.0) * fall.min(1.0);
            (dir, [c[0] * k, c[1] * k, c[2] * k])
        })
        .collect();
    (lamps, l.ambient.clamp(0.0, 1.0))
}

/// The lights' state of the open project, for the mannequin: None while the light guide's
/// off (it keeps its own light then).
pub fn mannequin_lights(s: &State) -> Option<(Vec<LampLight>, f32)> {
    let l = &s.tooling.guides.lighting;
    if !l.showing() {
        return None;
    }
    let (w, h) = s.tooling.guides_for;
    Some(camera_lamps(l, w as f32, h as f32))
}

/// Keeps the light map up to date: the shapes read again (on a thread of their own) a
/// moment after the drawing changes, the map shaded again when the lights change. Whether
/// the map changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let l = s.tooling.guides.lighting.clone();
    if !l.showing() {
        e.light_guide.shaded = None;
        e.light_guide.asked = None;
        e.light_guide.reading = None;
        if s.light_map.is_some() {
            s.light_map = None;
            return true;
        }
        return false;
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    let mut changed = false;
    // a read finished
    if let Some(rx) = &e.light_guide.reading {
        match rx.try_recv() {
            Ok(g) => {
                e.light_guide.geo = Some(Arc::new(g));
                e.light_guide.geo_n += 1;
                e.light_guide.key = e.light_guide.asked.map(|a| a.0);
                e.light_guide.reading = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => e.light_guide.reading = None,
        }
    }
    // the drawing changed: read it again once the pen has rested a moment (at once the
    // first time)
    let key: Key = (
        e.painter.edits(),
        s.frame as u64,
        w,
        h,
        s.layers.iter().filter(|x| x.visible).count() as u64,
    );
    if e.light_guide.key != Some(key) && e.light_guide.reading.is_none() {
        let since = match e.light_guide.asked {
            Some((k, at)) if k == key => at,
            _ => {
                let now = Instant::now();
                e.light_guide.asked = Some((key, now));
                now
            }
        };
        let due = e.light_guide.geo.is_none() || since.elapsed() >= SETTLE;
        if due && !e.is_stroking() && super::frames::gpu::pen_quiet(e) {
            start_read(e, s, key);
        }
    }
    // shaded again when the lights or the shapes changed
    if let Some(g) = e.light_guide.geo.clone() {
        let now = (l.clone(), e.light_guide.geo_n);
        if e.light_guide.shaded.as_ref() != Some(&now) || s.light_map.is_none() {
            let px = shade(&g, &l, w as f32, h as f32);
            s.light_map = Some(LightMap {
                w: g.w as u32,
                h: g.h as u32,
                rgba: Arc::new(px),
            });
            e.light_guide.shaded = Some(now);
            changed = true;
        }
    }
    changed
}

/// When [`tick`] next has something to do: a read under way looked at, a change read once
/// it's settled.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    if !s.tooling.guides.lighting.showing() {
        return None;
    }
    if e.light_guide.reading.is_some() {
        return Some(Instant::now() + Duration::from_millis(40));
    }
    match e.light_guide.asked {
        Some((k, at)) if e.light_guide.key != Some(k) => Some(at + SETTLE),
        _ => None,
    }
}

/// Reads the drawing's shapes on a thread of their own.
fn start_read(e: &mut Engine, s: &mut State, key: Key) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let (sw, sh) = map_size(w as u32, h as u32);
    let small = shrink(e.painter.rgba(), w, h, sw, sh);
    let scale = w as f32 / sw as f32;
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("light-guide".into())
        .spawn(move || {
            crate::priority::lower_this_thread(10);
            let _ = tx.send(geometry(&small, sw, sh, scale));
        });
    if spawned.is_ok() {
        e.light_guide.reading = Some(rx);
        e.light_guide.asked = Some((key, Instant::now()));
    }
}

/// The card opened (and the preview shown, with a first light if there's none).
fn open(s: &mut State) {
    let (w, h) = s.tooling.guides_for;
    let l = &mut s.tooling.guides.lighting;
    l.show = true;
    if l.lamps.is_empty() {
        l.lamps.push(new_lamp(0, w as f32, h as f32));
    }
    let picked = s.light_guide.as_ref().map_or(0, |u| u.picked);
    s.light_guide = Some(LightGuideUi {
        picked: picked.min(l.lamps.len() - 1),
        note: String::new(),
    });
}

/// Opens, closes, changes or builds. Whether `name` was one of its actions.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(s);
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let (w, h) = s.tooling.guides_for;
    let args: Vec<&str> = arg.split_whitespace().collect();
    let num = |i: usize| {
        args.get(i)
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
    };
    let at = |i: usize| args.get(i).and_then(|v| v.parse::<usize>().ok());
    let on = |i: usize| args.get(i).is_some_and(|v| *v == "on");
    let l = &mut s.tooling.guides.lighting;
    match word {
        "close" => s.light_guide = None,
        "show" => l.show = on(0),
        "add" => {
            if l.lamps.len() < MOST_LAMPS {
                l.lamps.push(new_lamp(l.lamps.len(), w as f32, h as f32));
                l.show = true;
                let n = l.lamps.len() - 1;
                if let Some(u) = s.light_guide.as_mut() {
                    u.picked = n;
                }
            } else if let Some(u) = s.light_guide.as_mut() {
                u.note = format!("{MOST_LAMPS} lights at most.");
            }
        }
        "remove" => {
            if let Some(i) = at(0).filter(|i| *i < l.lamps.len()) {
                l.lamps.remove(i);
                let n = l.lamps.len();
                if let Some(u) = s.light_guide.as_mut() {
                    u.picked = u.picked.min(n.saturating_sub(1));
                }
            }
        }
        "pick" => {
            if let (Some(i), Some(u)) = (at(0), s.light_guide.as_mut())
                && i < l.lamps.len()
            {
                u.picked = i;
            }
        }
        "move" => {
            if let (Some(i), Some(x), Some(y)) = (at(0), num(1), num(2))
                && let Some(lamp) = l.lamps.get_mut(i)
            {
                lamp.at = [x, y];
            }
        }
        "colour" => {
            if let (Some(i), Some(c)) = (at(0), args.get(1))
                && let Some(lamp) = l.lamps.get_mut(i)
                && c.len() == 7
                && c.starts_with('#')
            {
                lamp.colour = c.to_lowercase();
            }
        }
        "strength" => {
            if let (Some(i), Some(v)) = (at(0), num(1))
                && let Some(lamp) = l.lamps.get_mut(i)
            {
                lamp.strength = v.clamp(0.0, 2.0);
            }
        }
        "height" => {
            if let (Some(i), Some(v)) = (at(0), num(1))
                && let Some(lamp) = l.lamps.get_mut(i)
            {
                lamp.height = v.clamp(0.02, 2.0);
            }
        }
        "sun" => {
            if let Some(lamp) = at(0).and_then(|i| l.lamps.get_mut(i)) {
                lamp.sun = on(1);
            }
        }
        "switch" => {
            if let Some(lamp) = at(0).and_then(|i| l.lamps.get_mut(i)) {
                lamp.off = !on(1);
            }
        }
        "ambient" => {
            if let Some(v) = num(0) {
                l.ambient = v.clamp(0.0, 1.0);
            }
        }
        "gloss" => {
            if let Some(v) = num(0) {
                l.gloss = v.clamp(0.0, 1.0);
            }
        }
        "preview" => {
            if let Some(v) = num(0) {
                l.preview = v.clamp(0.0, 1.0);
            }
        }
        // cel shading or soft; its tones and where light turns to shadow; how round
        "style" => {
            l.cel = args.first().is_some_and(|a| *a == "cel");
            l.cast = args.first().is_some_and(|a| *a == "cast");
        }
        "tones" => {
            if let Some(v) = num(0) {
                l.tones = if v >= 3.0 { 3 } else { 2 };
            }
        }
        "edge" => {
            if let Some(v) = num(0) {
                l.edge = v.clamp(0.0, 1.0);
            }
        }
        "round" => {
            if let Some(v) = num(0) {
                l.round = v.clamp(0.0, 1.0);
            }
        }
        "build" => build(e, s),
        _ => return false,
    }
    s.project.unsaved = true;
    true
}

/// The light as plain paint: a Shading layer (Multiply: how much light falls, never more
/// than as it is) and a Highlights layer (Screen: the light beyond that and the shine),
/// over everything, for the frame on show. One undo step; how it went is the card's note.
pub fn build(e: &mut Engine, s: &mut State) {
    let l = s.tooling.guides.lighting.clone();
    let note = |s: &mut State, t: &str| {
        if let Some(u) = s.light_guide.as_mut() {
            u.note = t.into();
        } else {
            s.project.note = t.into();
        }
    };
    if l.lit().next().is_none() {
        note(s, "Add a light first (or switch one on).");
        return;
    }
    super::frames::catch_up(e, s);
    e.painter.flush();
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let full = e.painter.rgba().to_vec();
    let (sw, sh) = map_size(w as u32, h as u32);
    let small = shrink(&full, w, h, sw, sh);
    let g = geometry(&small, sw, sh, w as f32 / sw as f32);
    if !g.mask.contains(&1) {
        note(
            s,
            "Nothing to light: draw a shape (closed lines, or paint) first.",
        );
        return;
    }
    let (dark, bright) = build_pixels(&g, &l, &full, w, h);
    let depth = e.painter.undo_depth();
    // (on top of everything: the painter's last layer is the top one)
    if let Some(top) = e.painter.layers().last().map(|l| l.id) {
        super::tools::colour::activate(e, s, top);
    }
    let mut made = 0;
    for (name, px, blend) in [
        (SHADING_LAYER, dark, brush::Blend::Multiply),
        (HIGHLIGHT_LAYER, bright, brush::Blend::Screen),
    ] {
        let id = super::frames::take_layer(e, s, name, &px);
        if id == 0 {
            continue;
        }
        if let Some(layer) = e.painter.layers().iter().find(|x| x.id == id) {
            let mut p = layer.props.clone();
            p.blend = blend;
            e.painter.set_layer_props(id, p, true);
        }
        made += 1;
    }
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    super::frames::sync(e, s);
    super::frames::show(e, s);
    s.project.unsaved = true;
    // (the preview hidden: over the built layers it would light the drawing twice)
    if made > 0 {
        s.tooling.guides.lighting.show = false;
    }
    note(
        s,
        if made == 0 {
            "Couldn't make the layers."
        } else {
            "Built: Light: shading (Multiply) and Light: highlights (Screen), on top. The preview's hidden now; switch Show on to change the lights again."
        },
    );
}

/// The two layers' pixels (canvas size, straight RGBA): the light map enlarged smoothly,
/// on the drawing's shapes as they are at full size.
pub fn build_pixels(
    g: &Geometry,
    l: &Lighting,
    full: &[u8],
    w: usize,
    h: usize,
) -> (Vec<u8>, Vec<u8>) {
    let (cw, ch) = (w as f32, h as f32);
    // the light at the map's pixels (before halving: the true numbers)
    let top = tallest(g);
    let paper = paper_lighting(l);
    let lit: Vec<Option<[f32; 3]>> = (0..g.w * g.h)
        .into_par_iter()
        .map(|i| map_light(g, l, &paper, top, i, cw, ch))
        .collect();
    let lightv: Vec<[f32; 3]> = lit.iter().map(|v| v.unwrap_or([1.0; 3])).collect();
    // (where there's a shape, or a shadow cast on the paper)
    let maskf: Vec<f32> = lit.iter().map(|v| v.map_or(0.0, |_| 1.0)).collect();
    let sample = |x: f32, y: f32| -> ([f32; 3], f32) {
        let fx = (x / g.scale - 0.5).clamp(0.0, (g.w - 1) as f32);
        let fy = (y / g.scale - 0.5).clamp(0.0, (g.h - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(g.w - 1), (y0 + 1).min(g.h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let mut c = [0f32; 3];
        let mut m = 0.0;
        for (xx, yy, k) in [
            (x0, y0, (1.0 - tx) * (1.0 - ty)),
            (x1, y0, tx * (1.0 - ty)),
            (x0, y1, (1.0 - tx) * ty),
            (x1, y1, tx * ty),
        ] {
            let j = yy * g.w + xx;
            for (cc, v) in c.iter_mut().zip(lightv[j]) {
                *cc += v * k;
            }
            m += maskf[j] * k;
        }
        (c, m)
    };
    let mut dark = vec![0u8; w * h * 4];
    let mut bright = vec![0u8; w * h * 4];
    dark.par_chunks_mut(w * 4)
        .zip(bright.par_chunks_mut(w * 4))
        .enumerate()
        .for_each(|(y, (drow, brow))| {
            for x in 0..w {
                let p = &full[(y * w + x) * 4..(y * w + x) * 4 + 4];
                let (c, m) = sample(x as f32 + 0.5, y as f32 + 0.5);
                // (the shapes' own edges at full size: paint, or inside the map's shape)
                if !(painted(p) || m > 0.5) {
                    continue;
                }
                let d = &mut drow[x * 4..x * 4 + 4];
                let b = &mut brow[x * 4..x * 4 + 4];
                for i in 0..3 {
                    d[i] = (c[i].min(1.0) * 255.0).round() as u8;
                    b[i] = ((c[i] - 1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                d[3] = 255;
                b[3] = if b[..3].iter().any(|&v| v > 0) {
                    255
                } else {
                    0
                };
            }
        });
    (dark, bright)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shrunk for the light, a thin line of ink stays whole (not averaged away to grey):
    /// line art still closes off its shapes.
    #[test]
    fn a_thin_ink_line_survives_the_shrink() {
        let (w, h) = (30usize, 30usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            let i = (y * w + 13) * 4;
            px[i..i + 4].copy_from_slice(&[20, 20, 24, 255]);
        }
        let small = shrink(&px, w, h, 10, 10);
        for y in 0..10 {
            let p = &small[(y * 10 + 4) * 4..(y * 10 + 4) * 4 + 4];
            assert!(ink(p), "row {y}: {p:?}");
        }
    }

    /// Cast shadows: with a low light from the left, the left square throws a hard shadow
    /// across the paper and onto the right square's lit side; the paper towards the light
    /// stays as it is; the other styles cast nothing.
    #[test]
    fn cast_shadows_fall_on_the_paper_and_the_next_shape() {
        let (w, h) = (200usize, 100usize);
        let mut px = vec![255u8; w * h * 4];
        for y in 30..70 {
            for x in (20..80).chain(120..180) {
                px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[90, 90, 90]);
            }
        }
        let g = geometry(&px, w, h, 1.0);
        let top = tallest(&g);
        let mut l = Lighting::default();
        l.lamps.push(Lamp {
            at: [0.0, 50.0],
            height: 0.05,
            colour: "#ffffff".into(),
            strength: 1.0,
            sun: true,
            off: false,
        });
        l.gloss = 0.0;
        let at = |l: &Lighting, x: usize, y: usize| {
            map_light(
                &g,
                l,
                &paper_lighting(l),
                top,
                y * w + x,
                w as f32,
                h as f32,
            )
        };
        // soft: the paper's left alone
        assert_eq!(at(&l, 95, 50), None);
        let soft_side = at(&l, 124, 50).expect("a shape")[0];
        l.cast = true;
        let shadow = at(&l, 95, 50).expect("a shadow cast on the paper");
        assert!(shadow[0] < 0.9, "{shadow:?}");
        assert_eq!(at(&l, 10, 50), None, "towards the light: no shadow");
        assert_eq!(at(&l, 95, 10), None, "above the shapes: no shadow");
        let cast_side = at(&l, 124, 50).expect("a shape")[0];
        assert!(
            cast_side < soft_side * 0.8,
            "in the left square's shadow: {cast_side} vs {soft_side}"
        );
        // and the fade: lighter by the line where it turns, darker further round
        assert!(cast_fade(0.45, 0.5) > cast_fade(0.1, 0.5));
        assert!(cast_fade(0.5, 0.5) < 1.0);
    }

    /// Cel shading: a ball lit from one side falls into flat bands (two tones: lit or in
    /// shadow; three: and a half-light), not a smooth fade; Roundness 0 reads it flat.
    #[test]
    fn cel_shading_paints_flat_bands_and_roundness_flattens() {
        let mut l = Lighting::default();
        l.lamps.push(Lamp {
            at: [0.0, 50.0],
            height: 0.6,
            colour: "#ffffff".into(),
            strength: 1.0,
            sun: true,
            off: false,
        });
        l.gloss = 0.0;
        let ball = |l: &Lighting| -> Vec<i32> {
            let mut seen: Vec<i32> = Vec::new();
            for k in 0..=40 {
                let a = k as f32 / 40.0 * std::f32::consts::PI;
                let n = [-a.cos(), 0.0, a.sin()];
                let (d, _) = light_at(l, [50.0, 50.0, 0.0], n, 100.0, 100.0);
                let v = (d[0] * 1000.0).round() as i32;
                if !seen.contains(&v) {
                    seen.push(v);
                }
            }
            seen
        };
        assert!(ball(&l).len() > 10, "soft: a smooth fade");
        l.cel = true;
        assert_eq!(ball(&l).len(), 2, "cel, two tones: lit or in shadow");
        l.tones = 3;
        assert_eq!(ball(&l).len(), 3, "and a half-light");
        // roundness 0: every point faces you, one light all over
        l.cel = false;
        l.round = 0.0;
        assert_eq!(ball(&l).len(), 1);
        assert_eq!(cel_band(0.9, 0.5, 2), 1.0);
        assert_eq!(cel_band(0.3, 0.5, 3), 0.5);
        assert_eq!(cel_band(0.1, 0.5, 3), 0.0);
    }
    use crate::shell::engine::tools::guides::Lamp;

    /// A white canvas with a black ring (a ball drawn as an outline), `n` × `n`.
    fn ring(n: usize) -> Vec<u8> {
        let mut px = vec![255u8; n * n * 4];
        let c = n as f32 / 2.0;
        for y in 0..n {
            for x in 0..n {
                let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
                if (d - n as f32 * 0.3).abs() < 1.5 {
                    let i = (y * n + x) * 4;
                    px[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        px
    }

    fn one_light(at: [f32; 2]) -> Lighting {
        Lighting {
            show: true,
            lamps: vec![Lamp {
                at,
                height: 0.3,
                colour: "#ffffff".into(),
                strength: 1.0,
                sun: false,
                off: false,
            }],
            ..Default::default()
        }
    }

    /// A disc inflates into a half ball: as high in the middle as its radius, smooth
    /// (each ring out a little lower than the last, the same all the way round).
    #[test]
    fn a_disc_inflates_into_a_half_ball() {
        let n = 120;
        let r = 50.0f32;
        let inside: Vec<bool> = (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as f32 + 0.5 - 60.0, (i / n) as f32 + 0.5 - 60.0);
                x.hypot(y) < r
            })
            .collect();
        let u = inflate(&inside, n, n);
        let h = |x: usize, y: usize| u[y * n + x].max(0.0).sqrt();
        let top = h(60, 60);
        assert!((top - r).abs() < r * 0.08, "middle {top}");
        // a sphere's height at 30 px out: √(50² − 30²) = 40
        for (x, y) in [(90, 60), (30, 60), (60, 90), (60, 30)] {
            let v = h(x, y);
            assert!((v - 40.0).abs() < 4.0, "({x}, {y}): {v}");
        }
        // falling steadily from the middle out
        let row: Vec<f32> = (60..108).map(|x| h(x, 60)).collect();
        assert!(row.windows(2).all(|p| p[1] <= p[0] + 0.05), "{row:?}");
    }

    #[test]
    fn a_closed_outline_is_a_shape_and_the_paper_isnt() {
        let n = 64;
        let g = geometry(&ring(n), n, n, 1.0);
        let c = n / 2;
        assert_eq!(g.mask[c * n + c], 1, "inside the ring");
        assert_eq!(g.mask[2 * n + 2], 0, "the paper round it");
        // highest in the middle
        assert!(g.height[c * n + c] > g.height[c * n + c - 15]);
    }

    #[test]
    fn the_side_facing_the_light_is_lighter() {
        let n = 64;
        let g = geometry(&ring(n), n, n, 1.0);
        // a light on the left
        let map = shade(&g, &one_light([0.0, 32.0]), n as f32, n as f32);
        let at = |x: usize, y: usize| map[(y * n + x) * 4] as i32;
        let (left, right) = (at(20, 32), at(44, 32));
        assert!(left > right + 20, "left {left} right {right}");
        // outside the shapes: as it is, and not covered
        assert_eq!(
            &map[(2 * n + 2) * 4..(2 * n + 2) * 4 + 4],
            &[128, 128, 128, 0]
        );
    }

    #[test]
    fn a_coloured_light_tints_what_it_reaches() {
        let n = 64;
        let g = geometry(&ring(n), n, n, 1.0);
        let mut l = one_light([0.0, 32.0]);
        l.lamps[0].colour = "#ff0000".into();
        let map = shade(&g, &l, n as f32, n as f32);
        let i = (32 * n + 20) * 4;
        assert!(map[i] > map[i + 1] + 20 && map[i] > map[i + 2] + 20);
    }

    #[test]
    fn several_lights_add_up_and_off_ones_dont_count() {
        let n = 64;
        let g = geometry(&ring(n), n, n, 1.0);
        let mut l = one_light([0.0, 32.0]);
        let one = shade(&g, &l, n as f32, n as f32);
        l.lamps.push(Lamp {
            at: [64.0, 32.0],
            ..l.lamps[0].clone()
        });
        let two = shade(&g, &l, n as f32, n as f32);
        let i = (32 * n + 44) * 4;
        assert!(two[i] > one[i] + 20, "the right side lit by the second");
        l.lamps[1].off = true;
        assert_eq!(shade(&g, &l, n as f32, n as f32), one);
    }

    #[test]
    fn build_makes_shading_and_highlights_only_on_the_shapes() {
        let n = 64;
        let px = ring(n);
        let g = geometry(&px, n, n, 1.0);
        let mut l = one_light([0.0, 32.0]);
        l.lamps[0].strength = 2.0;
        l.gloss = 1.0;
        let (dark, bright) = build_pixels(&g, &l, &px, n, n);
        // the paper: nothing
        assert_eq!(dark[(2 * n + 2) * 4 + 3], 0);
        // the far side: shaded
        let r = (32 * n + 44) * 4;
        assert_eq!(dark[r + 3], 255);
        assert!(dark[r] < 200);
        // the near side: some highlight
        assert!((0..n * n).any(|i| bright[i * 4 + 3] == 255));
    }

    #[test]
    fn mannequin_lamps_point_where_the_light_is() {
        let l = one_light([0.0, 0.0]);
        let (lamps, amb) = camera_lamps(&l, 100.0, 100.0);
        assert_eq!(lamps.len(), 1);
        let d = lamps[0].0;
        // up and to the left, towards you
        assert!(d[0] < 0.0 && d[1] > 0.0 && d[2] > 0.0);
        assert!((amb - l.ambient).abs() < 1e-6);
    }

    #[test]
    fn colours_read_and_write() {
        assert_eq!(hex(rgb("#ff8a3d")), "#ff8a3d");
        assert_eq!(rgb("nope"), [1.0; 3]);
    }

    #[test]
    fn the_lights_keep_in_the_guides_file_shape() {
        let mut g = crate::shell::engine::tools::guides::default_guides(100.0, 100.0);
        let empty = serde_json::to_value(&g).unwrap();
        assert!(
            empty.get("lighting").is_none(),
            "no lights: nothing written"
        );
        g.lighting = one_light([10.0, 20.0]);
        let v = serde_json::to_value(&g).unwrap();
        let back: crate::shell::engine::tools::guides::Guides = serde_json::from_value(v).unwrap();
        assert_eq!(back.lighting, g.lighting);
    }
}
