//! Filters (Procreate's Adjustments, Photoshop's Filter menu): Gaussian, box, zoom,
//! spin, surface and motion blur, sharpen, noise, halftone, chromatic aberration, bloom
//! and glitch. Like the
//! adjustments in [`crate::adjust`], pure functions from a layer's original
//! tiles to new ones, so they preview live and undo as one step; the selection
//! and alpha lock apply the same way.

use hokusai::TILE_SIZE;
use hokusai::tile::empty_tile;

use crate::adjust::{Area, finish};
use crate::layers::{premul_fix15, unpremul_srgb};
use crate::{TileKey, TileMap};

const TS: i64 = TILE_SIZE as i64;

/// A filter and its settings. Zero amounts change nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Filter {
    /// Gaussian blur: `radius` px (the spread, σ, as Photoshop's Radius)
    Gaussian { radius: f32 },
    /// one even box blur, `radius` px each way
    BoxBlur { radius: f32 },
    /// streaks out from a centre (`cx`, `cy`: 0–1 of the canvas): each pixel mixes the
    /// way toward it, `amount` 0–1 of the distance (Photoshop's Radial blur, Zoom)
    Zoom { amount: f32, cx: f32, cy: f32 },
    /// turned about a centre (`cx`, `cy`: 0–1 of the canvas) over `angle` degrees
    /// (Photoshop's Radial blur, Spin)
    Spin { angle: f32, cx: f32, cy: f32 },
    /// Procreate's Perspective blur: streaks pointing at a spot (`cx`, `cy`: 0–1 of the
    /// canvas), sharp there and longer the farther away, `amount` 0–1 (at 1 a streak is
    /// as long as its distance from the spot); `angle` (degrees) set: all one way
    /// (Directional), None: each toward the spot (Positional)
    Perspective {
        amount: f32,
        cx: f32,
        cy: f32,
        angle: Option<f32>,
    },
    /// smooths flat areas and keeps edges: `radius` px, colours more than about
    /// `threshold` (0–1) apart aren't mixed (Photoshop's Surface blur)
    Surface { radius: f32, threshold: f32 },
    /// unsharp mask: `amount` 0… (1 = 100 %), blur `radius` in px
    Sharpen { amount: f32, radius: f32 },
    /// smear along `angle` (degrees) over `distance` px
    MotionBlur { angle: f32, distance: f32 },
    /// grain: `amount` 0–1, grey (`mono`) or coloured; `seed` picks the pattern
    Noise { amount: f32, mono: bool, seed: u32 },
    /// dots `size` px apart; ink dots per channel, or one black screen (`mono`)
    Halftone { size: f32, mono: bool },
    /// red and blue pulled apart from the canvas centre, `amount` px at the corners
    Chromatic { amount: f32 },
    /// glow around light parts: lightness `threshold` 0–1, `size` px, `strength` 0…
    Bloom {
        threshold: f32,
        size: f32,
        strength: f32,
    },
    /// bands shifted sideways with their channels split: `amount` 0–1, bands
    /// `block` px tall; the same `seed` gives the same glitch
    Glitch { amount: f32, block: f32, seed: u32 },
    /// a camera lens's blur: a disc (or a polygon of `blades` sides, 3–8; 0 round) of
    /// `radius` px, bright spots blooming into discs by `bright` 0–1 (Photoshop's Lens blur)
    Lens {
        radius: f32,
        bright: f32,
        blades: f32,
    },
    /// unsharp mask: `amount` 0… (1 = 100 %), blur `radius` px; changes smaller than
    /// `threshold` (0–1 of the lightness) are left alone, so grain isn't sharpened
    Unsharp {
        amount: f32,
        radius: f32,
        threshold: f32,
    },
    /// noise reduction: each pixel the median of its neighbours `radius` px each way
    /// (across, then down: quick, and close to the square's median)
    Median { radius: f32 },
    /// `levels` (2–32) steps per channel
    Posterize { levels: f32 },
    /// black or white by lightness against `level` 0–1
    Threshold { level: f32 },
    /// colours turned to their opposite, `amount` 0–1 of the way
    Invert { amount: f32 },
    /// a grey relief lit from `angle` (degrees), `height` px, `amount` 0…
    Emboss {
        angle: f32,
        height: f32,
        amount: f32,
    },
    /// squares of `size` px, each one colour (Photoshop's Mosaic)
    Pixelate { size: f32 },
    /// oil paint: smooth strokes that keep edges (a Kuwahara filter, `radius` px)
    OilPaint { radius: f32 },
    /// edges drawn dark on white, `amount` 0…
    FindEdges { amount: f32 },
    /// only the detail finer than `radius` px, on mid grey (for sharpening in Overlay)
    HighPass { radius: f32 },
    /// soft grey clouds over the canvas: features `scale` px, `detail` 1–8 layers of
    /// finer noise; `seed` picks the pattern
    Clouds { scale: f32, detail: f32, seed: u32 },
    /// pixels moved by smooth noise: up to `amount` px, features `scale` px
    Displace { amount: f32, scale: f32, seed: u32 },
    /// barrel (`amount` > 0) or pincushion (< 0, −1–1) distortion about `cx`, `cy` (0–1)
    LensDistort { amount: f32, cx: f32, cy: f32 },
    /// darker toward the edges: `amount` 0–1, clear out to `size` (0–1 of the way to a
    /// corner), fading over `soft` 0–1
    Vignette { amount: f32, size: f32, soft: f32 },
    /// a colour lifted out to transparency, keeping what's mixed with it (Krita's Colour
    /// to alpha: a paper colour out of a scan); colours within `threshold` 0–1 of it go
    /// fully clear. White: Remove white, for scanned line art
    ColourToAlpha { threshold: f32, colour: [f32; 3] },
}

/// Every filter's name, in the apps' menu order (a smart filter's number is its place
/// here).
pub const KINDS: [&str; 31] = [
    "gaussian",
    "box",
    "lens",
    "zoom",
    "spin",
    "perspective",
    "perspective-dir",
    "surface",
    "motion",
    "median",
    "sharpen",
    "unsharp",
    "highpass",
    "noise",
    "halftone",
    "emboss",
    "pixelate",
    "oil",
    "edges",
    "glitch",
    "bloom",
    "clouds",
    "chromatic",
    "lens-distort",
    "displace",
    "vignette",
    "posterize",
    "threshold",
    "invert",
    "colour-alpha",
    "remove-white",
];

impl Filter {
    /// A filter from its name and numbers (as the app passes them): `a`, `b`, `c`, `d`
    /// are its settings in the order above, `flag` is `mono`.
    pub fn from_parts(kind: &str, parts: [f32; 4], flag: bool, seed: u32) -> Option<Self> {
        // (kept to sensible sizes, whoever sent them: a huge radius from a file or a peer
        // would hold the app up for ever; past the apps' sliders, twice over)
        let fin = |v: f32| if v.is_finite() { v } else { 0.0 };
        let [a, b, c, d] = parts.map(fin);
        let (a, b, c, d) = match kind {
            "motion" => (a.clamp(-360.0, 360.0), b.clamp(0.0, 200.0), c, d),
            "spin" | "emboss" => (
                a.clamp(-360.0, 360.0),
                b.clamp(0.0, 200.0),
                c.clamp(0.0, 10.0),
                d,
            ),
            "perspective" | "perspective-dir" | "zoom" | "lens-distort" | "vignette" => (
                a.clamp(-2.0, 2.0),
                b.clamp(-2.0, 3.0),
                c.clamp(-2.0, 3.0),
                d.clamp(-360.0, 360.0),
            ),
            "displace" => (a.clamp(0.0, 400.0), b.clamp(1.0, 1000.0), c, d),
            "clouds" => (a.clamp(1.0, 2000.0), b.clamp(1.0, 8.0), c, d),
            "pixelate" | "halftone" => (a.clamp(0.0, 400.0), b, c, d),
            "colour-alpha" | "remove-white" | "posterize" | "threshold" | "invert" | "noise"
            | "glitch" => (
                a.clamp(0.0, 255.0),
                b.clamp(0.0, 200.0),
                c.clamp(0.0, 1.0),
                d.clamp(0.0, 1.0),
            ),
            // blurs and the rest: radii and sizes
            _ => (
                a.clamp(-200.0, 200.0),
                b.clamp(-200.0, 200.0),
                c.clamp(-200.0, 200.0),
                d,
            ),
        };
        Some(match kind {
            "perspective" | "perspective-dir" => Filter::Perspective {
                amount: a,
                cx: b,
                cy: c,
                angle: (kind == "perspective-dir").then_some(d),
            },
            "gaussian" => Filter::Gaussian { radius: a },
            "box" => Filter::BoxBlur { radius: a },
            "zoom" => Filter::Zoom {
                amount: a,
                cx: b,
                cy: c,
            },
            "spin" => Filter::Spin {
                angle: a,
                cx: b,
                cy: c,
            },
            "surface" => Filter::Surface {
                radius: a,
                threshold: b,
            },
            "sharpen" => Filter::Sharpen {
                amount: a,
                radius: b,
            },
            "motion" => Filter::MotionBlur {
                angle: a,
                distance: b,
            },
            "noise" => Filter::Noise {
                amount: a,
                mono: flag,
                seed,
            },
            "halftone" => Filter::Halftone {
                size: a,
                mono: flag,
            },
            "chromatic" => Filter::Chromatic { amount: a },
            "bloom" => Filter::Bloom {
                threshold: a,
                size: b,
                strength: c,
            },
            "glitch" => Filter::Glitch {
                amount: a,
                block: b,
                seed,
            },
            "lens" => Filter::Lens {
                radius: a,
                bright: b,
                blades: c,
            },
            "unsharp" => Filter::Unsharp {
                amount: a,
                radius: b,
                threshold: c,
            },
            "median" => Filter::Median { radius: a },
            "posterize" => Filter::Posterize { levels: a },
            "threshold" => Filter::Threshold { level: a },
            "invert" => Filter::Invert { amount: a },
            "emboss" => Filter::Emboss {
                angle: a,
                height: b,
                amount: c,
            },
            "pixelate" => Filter::Pixelate { size: a },
            "oil" => Filter::OilPaint { radius: a },
            "edges" => Filter::FindEdges { amount: a },
            "highpass" => Filter::HighPass { radius: a },
            "clouds" => Filter::Clouds {
                scale: a,
                detail: b,
                seed,
            },
            "displace" => Filter::Displace {
                amount: a,
                scale: b,
                seed,
            },
            "lens-distort" => Filter::LensDistort {
                amount: a,
                cx: b,
                cy: c,
            },
            "vignette" => Filter::Vignette {
                amount: a,
                size: b,
                soft: c,
            },
            "colour-alpha" => Filter::ColourToAlpha {
                threshold: a,
                colour: [b, c, d].map(|v| v.clamp(0.0, 1.0)),
            },
            "remove-white" => Filter::ColourToAlpha {
                threshold: a,
                colour: [1.0; 3],
            },
            _ => return None,
        })
    }

    /// Changes nothing at these settings.
    fn is_noop(&self) -> bool {
        match *self {
            Filter::Gaussian { radius } => radius < 0.1,
            Filter::BoxBlur { radius } => radius < 1.0,
            Filter::Zoom { amount, .. } => amount <= 0.0,
            Filter::Spin { angle, .. } => angle.abs() < 0.1,
            Filter::Perspective { amount, .. } => amount <= 0.0,
            Filter::Surface { radius, threshold } => radius < 1.0 || threshold <= 0.0,
            Filter::Sharpen { amount, radius } => amount <= 0.0 || radius < 1.0,
            Filter::MotionBlur { distance, .. } => distance < 1.0,
            Filter::Noise { amount, .. } => amount <= 0.0,
            Filter::Halftone { size, .. } => size < 2.0,
            Filter::Chromatic { amount } => amount < 0.05,
            Filter::Bloom { size, strength, .. } => strength <= 0.0 || size < 1.0,
            Filter::Glitch { amount, block, .. } => amount <= 0.0 || block < 1.0,
            Filter::Lens { radius, .. } => radius < 1.0,
            Filter::Unsharp { amount, radius, .. } => amount <= 0.0 || radius < 1.0,
            Filter::Median { radius } => radius < 1.0,
            Filter::Posterize { levels } => levels >= 255.0 || levels < 2.0,
            Filter::Threshold { .. } => false,
            Filter::Invert { amount } => amount <= 0.0,
            Filter::Emboss { amount, height, .. } => amount <= 0.0 || height < 0.5,
            Filter::Pixelate { size } => size < 2.0,
            Filter::OilPaint { radius } => radius < 1.0,
            Filter::FindEdges { amount } => amount <= 0.0,
            Filter::HighPass { radius } => radius < 0.5,
            Filter::Clouds { scale, .. } => scale < 1.0,
            Filter::Displace { amount, scale, .. } => amount < 0.5 || scale < 1.0,
            Filter::LensDistort { amount, .. } => amount.abs() < 1e-3,
            Filter::Vignette { amount, .. } => amount <= 0.0,
            Filter::ColourToAlpha { .. } => false,
        }
    }
}

/// A small, well mixed hash (the same inputs always give the same number).
fn hash(a: u32, b: u32, seed: u32) -> u32 {
    let mut h = a
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(b.wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// 0–1 from a hash.
fn unit(h: u32) -> f32 {
    h as f32 / u32::MAX as f32
}

/// Premultiplied fix15 pixels as floats over a box of the canvas (transparent
/// outside it). Each filter reads the original from one and writes another.
#[derive(Clone)]
struct Buf {
    x0: i64,
    y0: i64,
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

impl Buf {
    /// The layer over the box its paint covers, grown by `pad` px for the paint
    /// to spread into, kept to the canvas (None: nothing on the canvas).
    fn load(orig: &TileMap, pad: i64, area: &Area<'_>) -> Option<Buf> {
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for &(tx, ty) in orig.keys() {
            x0 = x0.min(tx as i64 * TS);
            y0 = y0.min(ty as i64 * TS);
            x1 = x1.max((tx as i64 + 1) * TS);
            y1 = y1.max((ty as i64 + 1) * TS);
        }
        let (x0, y0) = (
            (x0.saturating_sub(pad)).max(0),
            (y0.saturating_sub(pad)).max(0),
        );
        let (x1, y1) = (
            (x1.saturating_add(pad)).min(area.width as i64),
            (y1.saturating_add(pad)).min(area.height as i64),
        );
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut px = vec![[0f32; 4]; w * h];
        crate::adjust::load_rows(orig, x0, y0, w, &mut px);
        Some(Buf { x0, y0, w, h, px })
    }

    /// The pixel at canvas (x, y); transparent outside the box.
    fn at(&self, x: i64, y: i64) -> [f32; 4] {
        let (bx, by) = (x - self.x0, y - self.y0);
        if bx < 0 || by < 0 || bx >= self.w as i64 || by >= self.h as i64 {
            return [0.0; 4];
        }
        self.px[by as usize * self.w + bx as usize]
    }

    /// Read between pixels (canvas coordinates; pixel x's centre is x + 0.5).
    fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (ix, iy) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - ix, fy - iy);
        let (ix, iy) = (ix as i64, iy as i64);
        let (a, b) = (self.at(ix, iy), self.at(ix + 1, iy));
        let (c, d) = (self.at(ix, iy + 1), self.at(ix + 1, iy + 1));
        [0, 1, 2, 3].map(|k| {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bottom = c[k] + (d[k] - c[k]) * tx;
            top + (bottom - top) * ty
        })
    }

    /// A new picture over the same box: `f(x, y)` for each pixel.
    fn map(&self, f: impl Fn(i64, i64) -> [f32; 4] + Sync) -> Buf {
        let mut px = vec![[0f32; 4]; self.px.len()];
        let row = |(y, out): (usize, &mut [[f32; 4]])| {
            for (x, p) in out.iter_mut().enumerate() {
                *p = f(self.x0 + x as i64, self.y0 + y as i64);
            }
        };
        // (each row on its own: natively on every core)
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            px.par_chunks_mut(self.w).enumerate().for_each(row);
        }
        #[cfg(target_arch = "wasm32")]
        px.chunks_mut(self.w).enumerate().for_each(row);
        Buf { px, ..*self }
    }

    /// A Gaussian blur of spread `sigma` px, in place: an exact kernel when small, three
    /// box blurs sized to the same spread when larger (within a percent or two, and as
    /// quick at any size).
    fn gaussian(&mut self, sigma: f32) {
        if sigma <= 3.0 {
            self.gaussian_exact(sigma);
        } else {
            crate::adjust::box_blurs(&mut self.px, self.w, self.h, &boxes_for_gauss(sigma));
        }
    }

    /// The exact Gaussian: a kernel out to 3σ, across then down.
    fn gaussian_exact(&mut self, sigma: f32) {
        let r = (sigma * 3.0).ceil().max(1.0) as i64;
        let mut k: Vec<f32> = (-r..=r)
            .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
            .collect();
        let total: f32 = k.iter().sum();
        k.iter_mut().for_each(|v| *v /= total);
        let (w, h) = (self.w as i64, self.h as i64);
        let pass = |src: &[[f32; 4]], across: bool| -> Vec<[f32; 4]> {
            let mut out = vec![[0f32; 4]; src.len()];
            let row = |(y, o): (usize, &mut [[f32; 4]])| {
                for (x, p) in o.iter_mut().enumerate() {
                    let mut s = [0f32; 4];
                    for (j, kv) in k.iter().enumerate() {
                        let d = j as i64 - r;
                        let (sx, sy) = if across {
                            (x as i64 + d, y as i64)
                        } else {
                            (x as i64, y as i64 + d)
                        };
                        if sx < 0 || sy < 0 || sx >= w || sy >= h {
                            continue;
                        }
                        let v = src[(sy * w + sx) as usize];
                        for c in 0..4 {
                            s[c] += v[c] * kv;
                        }
                    }
                    *p = s;
                }
            };
            #[cfg(not(target_arch = "wasm32"))]
            {
                use rayon::prelude::*;
                out.par_chunks_mut(self.w).enumerate().for_each(row);
            }
            #[cfg(target_arch = "wasm32")]
            out.chunks_mut(self.w).enumerate().for_each(row);
            out
        };
        let a = pass(&self.px, true);
        self.px = pass(&a, false);
    }

    /// Three box blurs (≈ Gaussian) of radius `r` px, in place.
    fn blur(&mut self, r: usize) {
        crate::adjust::box_blur3(&mut self.px, self.w, self.h, r);
    }

    /// Back to tiles (empty ones left out).
    fn tiles(&self) -> TileMap {
        let (x1, y1) = (self.x0 + self.w as i64, self.y0 + self.h as i64);
        let keys: Vec<(i64, i64)> = ((self.y0 / TS)..=((y1 - 1) / TS))
            .flat_map(|ty| ((self.x0 / TS)..=((x1 - 1) / TS)).map(move |tx| (tx, ty)))
            .collect();
        let one = |(tx, ty): (i64, i64)| {
            let mut t = empty_tile();
            let mut any = false;
            for (py, row) in t.iter_mut().enumerate() {
                for (pxi, p) in row.iter_mut().enumerate() {
                    let v = self.at(tx * TS + pxi as i64, ty * TS + py as i64);
                    *p = to_px(v);
                    any |= p[3] > 0;
                }
            }
            any.then_some(((tx as i32, ty as i32), t))
        };
        // (each tile on its own: natively on every core)
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            keys.into_par_iter().filter_map(one).collect()
        }
        #[cfg(target_arch = "wasm32")]
        keys.into_iter().filter_map(one).collect()
    }
}

/// A float pixel as fix15 (premultiplied: colour never exceeds alpha).
fn to_px(v: [f32; 4]) -> [u16; 4] {
    let a = v[3].round().clamp(0.0, 32768.0) as u16;
    if a == 0 {
        return [0; 4];
    }
    let c = |x: f32| (x.round().max(0.0) as u16).min(a);
    [c(v[0]), c(v[1]), c(v[2]), a]
}

/// sRGB colour (0–1) and alpha of a float pixel.
fn colour_of(v: [f32; 4]) -> ([f32; 3], f32) {
    unpremul_srgb(to_px(v))
}

/// Each painted pixel's sRGB colour and alpha (0–1) through `f`, at (x, y).
fn per_pixel(
    orig: &TileMap,
    area: &Area<'_>,
    f: impl Fn(i64, i64, [f32; 3], f32) -> ([f32; 3], f32) + Sync,
) -> TileMap {
    finish(orig, orig, orig.keys().copied(), area, |x, y, p| {
        if p[3] == 0 {
            return p;
        }
        let (c, a) = unpremul_srgb(p);
        let (c, a) = f(x, y, c, a);
        premul_fix15(c.map(|v| v.clamp(0.0, 1.0)), a.clamp(0.0, 1.0))
    })
}

/// Lightness of an sRGB colour (Rec. 709 weights).
fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Smooth value noise, 0–1, one feature per unit.
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ix, iy) = (ix as i32 as u32, iy as i32 as u32);
    let v = |dx: u32, dy: u32| unit(hash(ix.wrapping_add(dx), iy.wrapping_add(dy), seed));
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(fx), s(fy));
    let top = v(0, 0) + (v(1, 0) - v(0, 0)) * sx;
    let bottom = v(0, 1) + (v(1, 1) - v(0, 1)) * sx;
    top + (bottom - top) * sy
}

/// Fractal noise: `octaves` layers of value noise, each twice as fine and half as
/// strong (0–1).
fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut total) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += value_noise(x * freq, y * freq, seed.wrapping_add(o * 1013)) * amp;
        total += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / total
}

/// Whether offset (`dx`, `dy`) lies in the lens's shape: a disc of `radius` px, or a
/// polygon of `sides` sides (3 or more) around it.
fn in_lens(dx: f32, dy: f32, radius: f32, sides: f32) -> bool {
    let r = (dx * dx + dy * dy).sqrt();
    if sides < 3.0 {
        return r <= radius + 0.5;
    }
    let seg = std::f32::consts::TAU / sides;
    let a = dy.atan2(dx).rem_euclid(seg) - seg / 2.0;
    r <= radius * (seg / 2.0).cos() / a.cos() + 0.5
}

/// Lens blur: every pixel in the lens's shape counts, bright ones more. Past 8 px the
/// work is done on a picture shrunk to fit (a soft blur hides it) and stretched back, so
/// a big lens costs no more than a small one and a lone highlight still makes its disc.
fn lens_blur(src: &Buf, radius: f32, bright: f32, blades: f32) -> Buf {
    let s = (radius / 8.0).ceil().max(1.0) as usize;
    let (sw, sh) = (src.w.div_ceil(s), src.h.div_ceil(s));
    // shrunk: each s × s block's mean
    let mut small = vec![[0f32; 4]; sw * sh];
    for (i, m) in small.iter_mut().enumerate() {
        let (bx, by) = (i % sw * s, i / sw * s);
        let mut sum = [0f32; 4];
        let mut n = 0.0;
        for y in by..(by + s).min(src.h) {
            for x in bx..(bx + s).min(src.w) {
                let q = src.px[y * src.w + x];
                for k in 0..4 {
                    sum[k] += q[k];
                }
                n += 1.0;
            }
        }
        *m = sum.map(|v| v / n);
    }
    let r = radius / s as f32;
    let sides = blades.round();
    let reach = r.ceil() as i64 + 1;
    let taps: Vec<(i64, i64)> = (-reach..=reach)
        .flat_map(|y| (-reach..=reach).map(move |x| (x, y)))
        .filter(|&(x, y)| in_lens(x as f32, y as f32, r, sides))
        .collect();
    let boost = bright.clamp(0.0, 1.0) * 12.0;
    // each pixel's weight: bright spots weigh more and bloom into the lens's shape
    let weight: Vec<f32> = small
        .iter()
        .map(|q| {
            let l = if q[3] > 0.0 {
                ((0.2126 * q[0] + 0.7152 * q[1] + 0.0722 * q[2]) / q[3]).min(1.0)
            } else {
                0.0
            };
            1.0 + boost * l * l * l * l
        })
        .collect();
    let (swi, shi) = (sw as i64, sh as i64);
    let mut blurred = vec![[0f32; 4]; sw * sh];
    let row = |(y, out): (usize, &mut [[f32; 4]])| {
        for (x, o) in out.iter_mut().enumerate() {
            let mut sum = [0f32; 4];
            let mut wsum = 0.0;
            for &(dx, dy) in &taps {
                let (qx, qy) = (x as i64 + dx, y as i64 + dy);
                if qx < 0 || qy < 0 || qx >= swi || qy >= shi {
                    // (transparent past the box, weighing as unlit)
                    wsum += 1.0;
                    continue;
                }
                let i = (qy * swi + qx) as usize;
                let (q, w) = (small[i], weight[i]);
                wsum += w;
                for k in 0..4 {
                    sum[k] += q[k] * w;
                }
            }
            *o = sum.map(|v| v / wsum);
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        blurred.par_chunks_mut(sw).enumerate().for_each(row);
    }
    #[cfg(target_arch = "wasm32")]
    blurred.chunks_mut(sw).enumerate().for_each(row);
    if s == 1 {
        return Buf {
            px: blurred,
            ..*src
        };
    }
    // stretched back between the shrunk pixels' centres
    let get = |x: i64, y: i64| blurred[(y.clamp(0, shi - 1) * swi + x.clamp(0, swi - 1)) as usize];
    src.map(|x, y| {
        let fx = ((x - src.x0) as f32 + 0.5) / s as f32 - 0.5;
        let fy = ((y - src.y0) as f32 + 0.5) / s as f32 - 0.5;
        let (ix, iy) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - ix, fy - iy);
        let (ix, iy) = (ix as i64, iy as i64);
        let (a, b, c, d) = (
            get(ix, iy),
            get(ix + 1, iy),
            get(ix, iy + 1),
            get(ix + 1, iy + 1),
        );
        [0, 1, 2, 3].map(|k| {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bottom = c[k] + (d[k] - c[k]) * tx;
            top + (bottom - top) * ty
        })
    })
}

/// The Kuwahara filter: each pixel the mean of whichever of its four corner squares
/// (`r` + 1 px wide) varies least in lightness. Flat strokes, edges kept.
fn kuwahara(src: &Buf, r: i64) -> Buf {
    let (w, h) = (src.w, src.h);
    let n = r as usize + 1;
    // per pixel: colour, alpha, lightness, lightness² (for the variance)
    let mut m: Vec<[f32; 6]> = src
        .px
        .iter()
        .map(|q| {
            let l = (0.2126 * q[0] + 0.7152 * q[1] + 0.0722 * q[2]) / 32768.0;
            [q[0], q[1], q[2], q[3], l, l * l]
        })
        .collect();
    // the mean over the square ending at each pixel: across, then down (running sums)
    let run = |v: &mut [[f32; 6]], len: usize, stride: usize, count: usize, step: usize| {
        for line in 0..count {
            let base = line * step;
            let mut acc = [0f64; 6];
            let col: Vec<[f32; 6]> = (0..len).map(|i| v[base + i * stride]).collect();
            for i in 0..len {
                for k in 0..6 {
                    acc[k] += col[i][k] as f64;
                    if i >= n {
                        acc[k] -= col[i - n][k] as f64;
                    }
                }
                let c = (i + 1).min(n) as f64;
                v[base + i * stride] = acc.map(|a| (a / c) as f32);
            }
        }
    };
    run(&mut m, w, 1, h, w);
    run(&mut m, h, w, w, 1);
    let at = |x: i64, y: i64| -> [f32; 6] {
        let (x, y) = (x.clamp(0, w as i64 - 1), y.clamp(0, h as i64 - 1));
        m[y as usize * w + x as usize]
    };
    src.map(|x, y| {
        let (bx, by) = (x - src.x0, y - src.y0);
        let mut best = [0f32; 6];
        let mut least = f32::MAX;
        for (ox, oy) in [(0, 0), (r, 0), (0, r), (r, r)] {
            let q = at(bx + ox, by + oy);
            let var = q[5] - q[4] * q[4];
            if var < least {
                least = var;
                best = q;
            }
        }
        [best[0], best[1], best[2], best[3]]
    })
}

/// The mean of 8 samples along a streak (`at(t)`, t from 0 to 1).
fn streak(at: impl Fn(f32) -> [f32; 4]) -> [f32; 4] {
    let mut sum = [0f32; 4];
    for i in 0..8 {
        let v = at(i as f32 / 7.0);
        for k in 0..4 {
            sum[k] += v[k];
        }
    }
    sum.map(|v| v / 8.0)
}

/// The radii of three box blurs that together spread as a Gaussian of `sigma` px
/// (Wells' sizes: the boxes' widths picked so their variances add up to σ²).
fn boxes_for_gauss(sigma: f32) -> [usize; 3] {
    let n = 3.0f32;
    let ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let wlf = wl as f32;
    let m = ((12.0 * sigma * sigma - n * wlf * wlf - 4.0 * n * wlf - 3.0 * n) / (-4.0 * wlf - 4.0))
        .round() as i64;
    [0, 1, 2].map(|i| (((if i < m { wl } else { wu }) - 1) / 2).max(0) as usize)
}

/// Blur radius as the adjust blur takes it (three box blurs of half the size).
fn box_radius(size: f32) -> usize {
    (size / 2.0).round().max(1.0) as usize
}

/// The layer with `f` applied.
pub fn filter_tiles(orig: &TileMap, f: &Filter, area: &Area<'_>) -> TileMap {
    if f.is_noop() || orig.is_empty() {
        return orig.clone();
    }
    // filters that keep each pixel where it is: per pixel, on the original
    match *f {
        Filter::Noise { amount, mono, seed } => {
            return finish(orig, orig, orig.keys().copied(), area, |x, y, p| {
                if p[3] == 0 {
                    return p;
                }
                let (c, a) = unpremul_srgb(p);
                let (xu, yu) = (x as u32, y as u32);
                let n = |k: u32| (unit(hash(xu, yu, seed.wrapping_add(k))) - 0.5) * amount;
                let c = if mono {
                    let d = n(0);
                    c.map(|v| v + d)
                } else {
                    [c[0] + n(0), c[1] + n(1), c[2] + n(2)]
                };
                premul_fix15(c, a)
            });
        }
        Filter::Halftone { size, mono } => {
            let Some(mut soft) = Buf::load(orig, size.ceil() as i64 * 2, area) else {
                return orig.clone();
            };
            soft.blur((size / 3.0).round().max(1.0) as usize);
            // screen angles: one black screen, or one per channel (as cyan, magenta, yellow)
            let angles: [f32; 3] = if mono { [45.0; 3] } else { [15.0, 75.0, 0.0] };
            return finish(orig, orig, orig.keys().copied(), area, |x, y, p| {
                if p[3] == 0 {
                    return p;
                }
                let (_, a) = unpremul_srgb(p);
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut out = [1.0f32; 3];
                for (ch, deg) in angles.iter().enumerate() {
                    if mono && ch > 0 {
                        out[ch] = out[0];
                        continue;
                    }
                    let (s, c) = deg.to_radians().sin_cos();
                    // into the screen's grid, to the middle of this dot's cell, and back
                    let (u, v) = (px * c + py * s, -px * s + py * c);
                    let (cu, cv) = (
                        ((u / size).floor() + 0.5) * size,
                        ((v / size).floor() + 0.5) * size,
                    );
                    let (cx, cy) = (cu * c - cv * s, cu * s + cv * c);
                    let (col, ca) = colour_of(soft.sample(cx, cy));
                    let val = if ca <= 0.0 {
                        1.0
                    } else if mono {
                        0.2126 * col[0] + 0.7152 * col[1] + 0.0722 * col[2]
                    } else {
                        col[ch]
                    };
                    // a dot's area follows the ink (1 − lightness)
                    let ink = (1.0 - val).clamp(0.0, 1.0);
                    let r = size * (ink / std::f32::consts::PI).sqrt();
                    let d = ((u - cu).powi(2) + (v - cv).powi(2)).sqrt();
                    out[ch] = if r > 0.0 {
                        1.0 - (r - d + 0.5).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                }
                premul_fix15(out, a)
            });
        }
        Filter::Posterize { levels } => {
            let n = levels.round().clamp(2.0, 255.0) - 1.0;
            return per_pixel(orig, area, |_, _, c, a| (c.map(|v| (v * n).round() / n), a));
        }
        Filter::Threshold { level } => {
            return per_pixel(orig, area, |_, _, c, a| {
                let v = if luma(c) >= level { 1.0 } else { 0.0 };
                ([v; 3], a)
            });
        }
        Filter::Invert { amount } => {
            let t = amount.min(1.0);
            return per_pixel(orig, area, |_, _, c, a| {
                (c.map(|v| v + (1.0 - 2.0 * v) * t), a)
            });
        }
        Filter::Vignette { amount, size, soft } => {
            let (cx, cy) = (area.width as f32 / 2.0, area.height as f32 / 2.0);
            let (inner, outer) = (size.clamp(0.0, 1.0), (size + soft.max(0.01)).min(2.0));
            return per_pixel(orig, area, |x, y, c, a| {
                let (nx, ny) = ((x as f32 + 0.5 - cx) / cx, (y as f32 + 0.5 - cy) / cy);
                let d = (nx * nx + ny * ny).sqrt() / std::f32::consts::SQRT_2;
                let t = ((d - inner) / (outer - inner)).clamp(0.0, 1.0);
                let k = 1.0 - amount.min(1.0) * t * t * (3.0 - 2.0 * t);
                (c.map(|v| v * k), a)
            });
        }
        Filter::ColourToAlpha { threshold, colour } => {
            let t = threshold.clamp(0.0, 0.99);
            return per_pixel(orig, area, |_, _, c, a| {
                // how opaque the paint must be to give this colour over the paper colour
                let need = (0..3).fold(0f32, |m, k| {
                    let (v, p) = (c[k], colour[k]);
                    m.max(if v > p {
                        (v - p) / (1.0 - p).max(1e-4)
                    } else if v < p {
                        (p - v) / p.max(1e-4)
                    } else {
                        0.0
                    })
                });
                if need <= 1e-4 {
                    return ([0.0; 3], 0.0);
                }
                let col =
                    [0, 1, 2].map(|k| (colour[k] + (c[k] - colour[k]) / need).clamp(0.0, 1.0));
                let keep = ((need - t) / (1.0 - t)).clamp(0.0, 1.0);
                (col, a * keep)
            });
        }
        Filter::Clouds {
            scale,
            detail,
            seed,
        } => {
            let octaves = detail.round().clamp(1.0, 8.0) as u32;
            // over the whole canvas, as Photoshop's Render clouds (alpha lock and the
            // selection keep it to the paint or the selected part)
            let (tw, th) = (
                (area.width as i64 + TS - 1) / TS,
                (area.height as i64 + TS - 1) / TS,
            );
            let mut keys: Vec<TileKey> = (0..th)
                .flat_map(|ty| (0..tw).map(move |tx| (tx as i32, ty as i32)))
                .collect();
            keys.extend(orig.keys().copied());
            keys.sort_unstable();
            keys.dedup();
            let (w, h) = (area.width as i64, area.height as i64);
            return finish(orig, orig, keys.into_iter(), area, |x, y, _| {
                if x >= w || y >= h {
                    return [0; 4];
                }
                let v = fbm(x as f32 / scale, y as f32 / scale, octaves, seed);
                premul_fix15([v; 3], 1.0)
            });
        }
        _ => {}
    }
    // (zoom and spin can carry paint anywhere on the canvas)
    let whole = area.width.max(area.height) as i64;
    let pad = match *f {
        Filter::Gaussian { radius } => (radius * 3.0).ceil() as i64 + 2,
        Filter::BoxBlur { radius } => radius.ceil() as i64 + 1,
        Filter::Zoom { .. } | Filter::Spin { .. } | Filter::Perspective { .. } => whole,
        Filter::Surface { radius, .. } => radius.ceil() as i64 + 1,
        Filter::Sharpen { radius, .. } => 3 * box_radius(radius) as i64 + 1,
        Filter::MotionBlur { distance, .. } => (distance / 2.0).ceil() as i64 + 2,
        Filter::Chromatic { amount } => amount.ceil() as i64 + 2,
        Filter::Bloom { size, .. } => 3 * box_radius(size) as i64 + 1,
        Filter::Glitch { amount, block, .. } => (amount * block * 5.0).ceil() as i64 + 2,
        Filter::Lens { radius, .. } => radius.ceil() as i64 + 1,
        Filter::Unsharp { radius, .. } => 3 * box_radius(radius) as i64 + 1,
        Filter::Median { radius } | Filter::OilPaint { radius } => radius.ceil() as i64 + 1,
        Filter::Emboss { height, .. } => height.ceil() as i64 + 1,
        Filter::Pixelate { size } => size.ceil() as i64,
        Filter::FindEdges { .. } => 2,
        Filter::HighPass { radius } => (radius * 3.0).ceil() as i64 + 2,
        Filter::Displace { amount, .. } => amount.ceil() as i64 + 1,
        Filter::LensDistort { .. } => whole,
        Filter::Noise { .. }
        | Filter::Halftone { .. }
        | Filter::Posterize { .. }
        | Filter::Threshold { .. }
        | Filter::Invert { .. }
        | Filter::Vignette { .. }
        | Filter::ColourToAlpha { .. }
        | Filter::Clouds { .. } => 0,
    };
    let Some(src) = Buf::load(orig, pad, area) else {
        return orig.clone();
    };
    let out = match *f {
        Filter::Gaussian { radius } => {
            let mut b = src.clone();
            b.gaussian(radius);
            b
        }
        Filter::BoxBlur { radius } => {
            let mut b = src.clone();
            let r = radius.round().max(1.0) as usize;
            crate::adjust::box_blurs(&mut b.px, b.w, b.h, &[r]);
            b
        }
        Filter::Zoom { amount, cx, cy } => {
            let (cx, cy) = (cx * area.width as f32, cy * area.height as f32);
            let amount = amount.min(1.0);
            // three passes of 8 samples, each 1/8 the length of the one before: each fills
            // the gaps the last left (a smooth streak from 24 samples, not hundreds)
            let mut b = src;
            for k in 0..3 {
                let len = amount / 8f32.powi(k);
                let from = b.clone();
                b = from.map(|x, y| {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let (dx, dy) = ((cx - px) * len, (cy - py) * len);
                    streak(|t| from.sample(px + dx * t, py + dy * t))
                });
            }
            b
        }
        Filter::Perspective {
            amount,
            cx,
            cy,
            angle,
        } => {
            let (cx, cy) = (cx * area.width as f32, cy * area.height as f32);
            let amount = amount.min(1.0);
            // (screen y points down: a positive angle points up and right)
            let way = angle.map(|a| {
                let (s, c) = a.to_radians().sin_cos();
                (c, -s)
            });
            // three passes, as zoom's: each streak centred on its pixel, 1/8 as long each time
            let mut b = src;
            for k in 0..3 {
                let len = amount / 8f32.powi(k);
                let from = b.clone();
                b = from.map(|x, y| {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let (vx, vy) = (px - cx, py - cy);
                    let dist = (vx * vx + vy * vy).sqrt();
                    // the streak: along the way set, or toward the spot; as long as `len` of
                    // the distance
                    let (ux, uy) = match way {
                        Some(u) => u,
                        None if dist > 0.0 => (vx / dist, vy / dist),
                        None => (0.0, 0.0),
                    };
                    let l = dist * len;
                    streak(|t| from.sample(px + ux * l * (t - 0.5), py + uy * l * (t - 0.5)))
                });
            }
            b
        }
        Filter::Spin { angle, cx, cy } => {
            let (cx, cy) = (cx * area.width as f32, cy * area.height as f32);
            let mut b = src;
            for k in 0..3 {
                let half = angle.to_radians() / 2.0 / 8f32.powi(k);
                let from = b.clone();
                b = from.map(|x, y| {
                    let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                    streak(|t| {
                        let (s, c) = (half * (t * 2.0 - 1.0)).sin_cos();
                        from.sample(cx + px * c - py * s, cy + px * s + py * c)
                    })
                });
            }
            b
        }
        Filter::Surface { radius, threshold } => {
            let r = radius.round().max(1.0) as i64;
            // Photoshop's weighting: full for equal colours, none past 2.5 × threshold;
            // across, then down (much quicker than the whole square, and alike)
            let reach = (threshold * 2.5).max(1e-3) * 32768.0;
            let pass = |from: &Buf, dx: i64, dy: i64| {
                from.map(|x, y| {
                    let p = from.at(x, y);
                    let mut sum = [0f32; 4];
                    let mut wsum = 0.0;
                    for o in -r..=r {
                        let q = from.at(x + o * dx, y + o * dy);
                        let d = (0..4).fold(0f32, |m, k| m.max((q[k] - p[k]).abs()));
                        let w = 1.0 - d / reach;
                        if w <= 0.0 {
                            continue;
                        }
                        wsum += w;
                        for k in 0..4 {
                            sum[k] += q[k] * w;
                        }
                    }
                    if wsum <= 0.0 {
                        p
                    } else {
                        sum.map(|v| v / wsum)
                    }
                })
            };
            let across = pass(&src, 1, 0);
            pass(&across, 0, 1)
        }
        Filter::Sharpen { amount, radius } => {
            let mut soft = src.clone();
            soft.blur(box_radius(radius));
            src.map(|x, y| {
                let (p, b) = (src.at(x, y), soft.at(x, y));
                let c = |k: usize| (p[k] + (p[k] - b[k]) * amount).clamp(0.0, p[3]);
                [c(0), c(1), c(2), p[3]]
            })
        }
        Filter::MotionBlur { angle, distance } => {
            let (dy, dx) = angle.to_radians().sin_cos();
            let n = distance.ceil() as usize + 1;
            src.map(|x, y| {
                let mut sum = [0f32; 4];
                for i in 0..n {
                    let t = (i as f32 / (n - 1) as f32 - 0.5) * distance;
                    // screen y points down: a positive angle smears up and right
                    let s = src.sample(x as f32 + 0.5 + dx * t, y as f32 + 0.5 - dy * t);
                    for k in 0..4 {
                        sum[k] += s[k];
                    }
                }
                sum.map(|v| v / n as f32)
            })
        }
        Filter::Chromatic { amount } => {
            let (cx, cy) = (area.width as f32 / 2.0, area.height as f32 / 2.0);
            let k = amount / (cx * cx + cy * cy).sqrt().max(1.0);
            src.map(|x, y| {
                let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let r = src.sample(cx + px * (1.0 - k), cy + py * (1.0 - k));
                let g = src.at(x, y);
                let b = src.sample(cx + px * (1.0 + k), cy + py * (1.0 + k));
                [r[0], g[1], b[2], r[3].max(g[3]).max(b[3])]
            })
        }
        Filter::Bloom {
            threshold,
            size,
            strength,
        } => {
            // the light parts only, then spread
            let mut glow = src.map(|x, y| {
                let p = src.at(x, y);
                let (c, _) = colour_of(p);
                let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                let w = ((l - threshold) / (1.0 - threshold).max(1e-3)).clamp(0.0, 1.0);
                p.map(|v| v * w)
            });
            glow.blur(box_radius(size));
            src.map(|x, y| {
                let (p, g) = (src.at(x, y), glow.at(x, y));
                let ga = (g[3] * strength).min(32768.0);
                let a = p[3] + (32768.0 - p[3]) * ga / 32768.0;
                let c = |k: usize| (p[k] + g[k] * strength).min(a);
                [c(0), c(1), c(2), a]
            })
        }
        Filter::Glitch {
            amount,
            block,
            seed,
        } => {
            let block = block.max(1.0);
            src.map(|x, y| {
                let band = (y as f32 / block).floor() as i32 as u32;
                let h = hash(band, 0, seed);
                if unit(h) >= amount {
                    return src.at(x, y);
                }
                // this band moves sideways, its red and blue a little apart
                let shift =
                    ((unit(hash(band, 1, seed)) * 2.0 - 1.0) * amount * block * 4.0).round();
                let split = (unit(hash(band, 2, seed)) * amount * block).round();
                let at = |dx: f32| src.at(x - (shift + dx) as i64, y);
                let (r, g, b) = (at(split), at(0.0), at(-split));
                [r[0], g[1], b[2], r[3].max(g[3]).max(b[3])]
            })
        }
        Filter::Lens {
            radius,
            bright,
            blades,
        } => lens_blur(&src, radius, bright, blades),
        Filter::Unsharp {
            amount,
            radius,
            threshold,
        } => {
            let mut soft = src.clone();
            soft.blur(box_radius(radius));
            src.map(|x, y| {
                let (p, b) = (src.at(x, y), soft.at(x, y));
                if p[3] <= 0.0 {
                    return p;
                }
                let d = (0.2126 * (p[0] - b[0]) + 0.7152 * (p[1] - b[1]) + 0.0722 * (p[2] - b[2]))
                    / p[3];
                if d.abs() < threshold {
                    return p;
                }
                let c = |k: usize| (p[k] + (p[k] - b[k]) * amount).clamp(0.0, p[3]);
                [c(0), c(1), c(2), p[3]]
            })
        }
        Filter::Median { radius } => {
            let r = radius.round().clamp(1.0, 50.0) as i64;
            let pass = |from: &Buf, dx: i64, dy: i64| {
                from.map(|x, y| {
                    let mut win: Vec<[f32; 4]> =
                        (-r..=r).map(|o| from.at(x + o * dx, y + o * dy)).collect();
                    let mid = win.len() / 2;
                    let mut out = [0f32; 4];
                    for (k, o) in out.iter_mut().enumerate() {
                        win.select_nth_unstable_by(mid, |a, b| a[k].total_cmp(&b[k]));
                        *o = win[mid][k];
                    }
                    let a = out[3];
                    [out[0].min(a), out[1].min(a), out[2].min(a), a]
                })
            };
            let across = pass(&src, 1, 0);
            pass(&across, 0, 1)
        }
        Filter::Emboss {
            angle,
            height,
            amount,
        } => {
            let (s, c) = angle.to_radians().sin_cos();
            // (screen y points down: a positive angle lights from up and right)
            let (dx, dy) = (c * height, -s * height);
            let hgt = |x: f32, y: f32| {
                let q = src.sample(x, y);
                (0.2126 * q[0] + 0.7152 * q[1] + 0.0722 * q[2]) / 32768.0
            };
            src.map(|x, y| {
                let p = src.at(x, y);
                if p[3] <= 0.0 {
                    return p;
                }
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let v = (0.5 + (hgt(px + dx, py + dy) - hgt(px - dx, py - dy)) * amount)
                    .clamp(0.0, 1.0);
                let g = premul_fix15([v; 3], p[3] / 32768.0);
                [g[0] as f32, g[1] as f32, g[2] as f32, g[3] as f32]
            })
        }
        Filter::Pixelate { size } => {
            let n = size.round().clamp(2.0, 2048.0) as i64;
            let (cw, ch) = (area.width as i64, area.height as i64);
            // each square's mean, squares lined up with the canvas
            let (bx0, by0) = (src.x0.div_euclid(n), src.y0.div_euclid(n));
            let bw = (src.x0 + src.w as i64 - 1).div_euclid(n) - bx0 + 1;
            let bh = (src.y0 + src.h as i64 - 1).div_euclid(n) - by0 + 1;
            let mut means = vec![[0f32; 4]; (bw * bh) as usize];
            for (i, m) in means.iter_mut().enumerate() {
                let (bx, by) = (bx0 + i as i64 % bw, by0 + i as i64 / bw);
                let mut sum = [0f32; 4];
                // (only the cell's pixels on the canvas: one cut by its edge isn't faded)
                let (x0, x1) = ((bx * n).max(0), ((bx + 1) * n).min(cw));
                let (y0, y1) = ((by * n).max(0), ((by + 1) * n).min(ch));
                for y in y0..y1 {
                    for x in x0..x1 {
                        let q = src.at(x, y);
                        for k in 0..4 {
                            sum[k] += q[k];
                        }
                    }
                }
                let count = ((x1 - x0).max(1) * (y1 - y0).max(1)) as f32;
                *m = sum.map(|v| v / count);
            }
            src.map(|x, y| {
                let (bx, by) = (x.div_euclid(n) - bx0, y.div_euclid(n) - by0);
                means[(by * bw + bx) as usize]
            })
        }
        Filter::OilPaint { radius } => kuwahara(&src, radius.round().clamp(1.0, 40.0) as i64),
        Filter::FindEdges { amount } => src.map(|x, y| {
            let p = src.at(x, y);
            let mut out = [0f32; 4];
            for (k, o) in out.iter_mut().enumerate().take(3) {
                let v = |dx: i64, dy: i64| src.at(x + dx, y + dy)[k];
                let gx = v(1, -1) + 2.0 * v(1, 0) + v(1, 1) - v(-1, -1) - 2.0 * v(-1, 0) - v(-1, 1);
                let gy = v(-1, 1) + 2.0 * v(0, 1) + v(1, 1) - v(-1, -1) - 2.0 * v(0, -1) - v(1, -1);
                let m = (gx * gx + gy * gy).sqrt() / 4.0 * amount;
                *o = (p[3] - m).clamp(0.0, p[3]);
            }
            out[3] = p[3];
            out
        }),
        Filter::HighPass { radius } => {
            let mut soft = src.clone();
            soft.gaussian(radius);
            src.map(|x, y| {
                let p = src.at(x, y);
                if p[3] <= 0.0 {
                    return p;
                }
                let (c, a) = colour_of(p);
                let (b, ba) = colour_of(soft.at(x, y));
                let b = if ba > 0.0 { b } else { c };
                let g = premul_fix15([0, 1, 2].map(|k| 0.5 + c[k] - b[k]), a);
                [g[0] as f32, g[1] as f32, g[2] as f32, g[3] as f32]
            })
        }
        Filter::Displace {
            amount,
            scale,
            seed,
        } => src.map(|x, y| {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (u, v) = (px / scale, py / scale);
            let dx = (fbm(u, v, 3, seed) * 2.0 - 1.0) * amount;
            let dy = (fbm(u, v, 3, seed.wrapping_add(7919)) * 2.0 - 1.0) * amount;
            src.sample(px + dx, py + dy)
        }),
        Filter::LensDistort { amount, cx, cy } => {
            let (cx, cy) = (cx * area.width as f32, cy * area.height as f32);
            let half = ((area.width as f32).powi(2) + (area.height as f32).powi(2)).sqrt() / 2.0;
            let k = amount.clamp(-1.0, 1.0) * 0.5;
            src.map(|x, y| {
                let (vx, vy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let r2 = (vx * vx + vy * vy) / (half * half);
                let f = 1.0 + k * r2;
                src.sample(cx + vx * f, cy + vy * f)
            })
        }
        Filter::Noise { .. }
        | Filter::Halftone { .. }
        | Filter::Posterize { .. }
        | Filter::Threshold { .. }
        | Filter::Invert { .. }
        | Filter::Vignette { .. }
        | Filter::ColourToAlpha { .. }
        // (each pixel where it is: done above)
        | Filter::Clouds { .. } => return orig.clone(),
    };
    let next = out.tiles();
    let mut keys: Vec<TileKey> = next.keys().chain(orig.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    finish(orig, &next, keys.into_iter(), area, |_, _, p| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(c: [f32; 3], a: f32, keys: &[TileKey]) -> TileMap {
        keys.iter()
            .map(|&k| {
                let mut t = empty_tile();
                for row in t.iter_mut() {
                    for p in row.iter_mut() {
                        *p = premul_fix15(c, a);
                    }
                }
                (k, t)
            })
            .collect()
    }

    fn at(m: &TileMap, x: i64, y: i64) -> ([f32; 3], f32) {
        m.get(&((x / TS) as i32, (y / TS) as i32))
            .map_or(([0.0; 3], 0.0), |t| {
                unpremul_srgb(t[(y % TS) as usize][(x % TS) as usize])
            })
    }

    const AREA: Area<'static> = Area {
        width: 256,
        height: 128,
        selection: None,
        keep_alpha: false,
    };

    const ALL_OFF: [Filter; 13] = [
        Filter::Gaussian { radius: 0.0 },
        Filter::BoxBlur { radius: 0.0 },
        Filter::Zoom {
            amount: 0.0,
            cx: 0.5,
            cy: 0.5,
        },
        Filter::Spin {
            angle: 0.0,
            cx: 0.5,
            cy: 0.5,
        },
        Filter::Surface {
            radius: 5.0,
            threshold: 0.0,
        },
        Filter::Sharpen {
            amount: 0.0,
            radius: 4.0,
        },
        Filter::MotionBlur {
            angle: 30.0,
            distance: 0.0,
        },
        Filter::Noise {
            amount: 0.0,
            mono: false,
            seed: 1,
        },
        Filter::Halftone {
            size: 0.0,
            mono: true,
        },
        Filter::Chromatic { amount: 0.0 },
        Filter::Bloom {
            threshold: 0.5,
            size: 10.0,
            strength: 0.0,
        },
        Filter::Glitch {
            amount: 0.0,
            block: 8.0,
            seed: 1,
        },
        Filter::Perspective {
            amount: 0.0,
            cx: 0.5,
            cy: 0.5,
            angle: Some(30.0),
        },
    ];

    #[test]
    fn nothing_changes_at_zero() {
        let m = solid([0.4, 0.6, 0.2], 1.0, &[(0, 0), (1, 1)]);
        for f in ALL_OFF {
            assert!(filter_tiles(&m, &f, &AREA) == m, "{f:?}");
        }
    }

    #[test]
    fn names_and_numbers() {
        assert_eq!(
            Filter::from_parts("bloom", [0.6, 12.0, 1.0, 0.0], false, 0),
            Some(Filter::Bloom {
                threshold: 0.6,
                size: 12.0,
                strength: 1.0
            })
        );
        assert_eq!(Filter::from_parts("nope", [0.0; 4], false, 0), None);
        assert_eq!(
            Filter::from_parts("gaussian", [4.0, 0.0, 0.0, 0.0], false, 0),
            Some(Filter::Gaussian { radius: 4.0 })
        );
        assert_eq!(
            Filter::from_parts("spin", [30.0, 0.2, 0.7, 0.0], false, 0),
            Some(Filter::Spin {
                angle: 30.0,
                cx: 0.2,
                cy: 0.7
            })
        );
    }

    /// The error function (Abramowitz and Stegun 7.1.26, within 1.5e-7).
    fn erf(x: f32) -> f32 {
        let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
        let y = 1.0
            - (((((1.061_405_4 * t - 1.453_152) * t) + 1.421_413_7) * t - 0.284_496_7) * t
                + 0.254_829_6)
                * t
                * (-x * x).exp();
        y.copysign(x)
    }

    /// An edge: black on the left tile, nothing on the right one (x = 64).
    fn edge() -> TileMap {
        solid([0.0; 3], 1.0, &[(0, 0), (0, 1)])
    }

    /// A Gaussian blur spreads an edge as the normal curve does: about 84 % one σ inside
    /// it, 16 % one σ outside, 50 % on it, both small (an exact kernel) and large (box
    /// blurs sized to match).
    #[test]
    fn gaussian_blur_spreads_an_edge_as_the_normal_curve() {
        for sigma in [2.0f32, 6.0, 12.0] {
            let out = filter_tiles(&edge(), &Filter::Gaussian { radius: sigma }, &AREA);
            // the normal curve's share left of the edge, for each pixel's centre near it
            let phi = |z: f32| 0.5 * (1.0 + erf(z / std::f32::consts::SQRT_2));
            for x in (64.0 - 2.0 * sigma) as i64..(64.0 + 2.0 * sigma) as i64 {
                let want = phi(-((x as f32 + 0.5) - 64.0) / sigma);
                let got = at(&out, x, 64).1;
                assert!(
                    (got - want).abs() < 0.03,
                    "σ {sigma}, x {x}: {got} vs {want}"
                );
            }
            assert!(
                at(&out, 64 + (sigma * 4.0) as i64, 64).1 < 0.01,
                "σ {sigma}: far out"
            );
        }
        assert_eq!(boxes_for_gauss(10.0).len(), 3);
    }

    /// A box blur is an even ramp across the edge, `radius` px each way, and keeps the
    /// paint (none lost, none made).
    #[test]
    fn box_blur_is_an_even_ramp() {
        let out = filter_tiles(&edge(), &Filter::BoxBlur { radius: 8.0 }, &AREA);
        // 17 px wide: from 1 to 0 in even steps
        let a = |x: i64| at(&out, x, 64).1;
        assert!(a(55) > 0.99 && a(72) < 0.01);
        assert!((a(60) - 12.0 / 17.0).abs() < 0.02, "{}", a(60));
        // (an odd symmetry about the edge: the paint is kept)
        for d in 0..9 {
            assert!((a(63 - d) + a(64 + d) - 1.0).abs() < 0.02, "{d}");
        }
    }

    /// Zoom streaks paint out from the centre, not in; spin carries it round the centre.
    #[test]
    fn zoom_and_spin_streak_toward_and_around_the_centre() {
        // a 16 px dot at (40, 64), the centre at (128, 64)
        let dot = {
            // (the dot as rows 56–71 of the canvas: tiles 0 and 1 down)
            let mut m = TileMap::new();
            for (y, x) in (56..72).flat_map(|y| (32..48).map(move |x| (y, x))) {
                let k = ((x / TS) as i32, (y / TS) as i32);
                m.entry(k).or_insert_with(empty_tile)[(y % TS) as usize][(x % TS) as usize] =
                    premul_fix15([0.0; 3], 1.0);
            }
            m
        };
        let zoom = Filter::Zoom {
            amount: 0.5,
            cx: 0.5,
            cy: 0.5,
        };
        let out = filter_tiles(&dot, &zoom, &AREA);
        assert!(at(&out, 20, 64).1 > 0.05, "streaked out from the centre");
        assert!(at(&out, 80, 64).1 < 0.01, "not in toward it");
        // spin by 90°: the dot (88 px left of the centre) reaches round the circle
        let spin = Filter::Spin {
            angle: 90.0,
            cx: 0.5,
            cy: 0.5,
        };
        let out = filter_tiles(&dot, &spin, &AREA);
        // 30° round from the dot, either way: on the circle of radius 88
        let r = 88.0f32;
        for deg in [-30.0f32, 30.0] {
            let (s, c) = deg.to_radians().sin_cos();
            let (x, y) = (128.0 - r * c, 64.0 - r * s);
            assert!(at(&out, x as i64, y as i64).1 > 0.02, "round by {deg}°");
        }
        assert!(at(&out, 128, 64).1 == 0.0, "the centre stays empty");
    }

    /// A 12 px square of black ink centred on (x, y).
    fn square(x: i64, y: i64) -> TileMap {
        let mut m = TileMap::new();
        for (py, px) in (y - 6..y + 6).flat_map(|py| (x - 6..x + 6).map(move |px| (py, px))) {
            let k = ((px / TS) as i32, (py / TS) as i32);
            m.entry(k).or_insert_with(empty_tile)[(py % TS) as usize][(px % TS) as usize] =
                premul_fix15([0.0; 3], 1.0);
        }
        m
    }

    /// Perspective blur: sharp at its spot, streaks farther off, toward the spot
    /// (Positional) or all one way (Directional).
    #[test]
    fn perspective_blur_is_sharp_at_its_spot_and_streaks_away_from_it() {
        // the spot at (32, 64); one square on it, one 160 px right of it
        let mut m = square(32, 64);
        m.extend(square(192, 64));
        let near = |m: &TileMap, x, y| at(m, x, y).1;
        let pos = Filter::Perspective {
            amount: 0.5,
            cx: 32.0 / 256.0,
            cy: 0.5,
            angle: None,
        };
        let out = filter_tiles(&m, &pos, &AREA);
        // on the spot: as it was (its edge still hard)
        assert!(
            near(&out, 33, 64) > 0.95 && near(&out, 41, 64) < 0.05,
            "sharp at the spot"
        );
        // far off: streaked along the line to the spot (sideways), not across it
        assert!(near(&out, 192 + 25, 64) > 0.03, "streaked out");
        assert!(near(&out, 192 - 25, 64) > 0.03, "and in");
        assert!(near(&out, 192, 64 + 25) < 0.01, "not across");
        // Directional, straight up: streaks up and down, not sideways
        let dir = Filter::Perspective {
            amount: 0.5,
            cx: 32.0 / 256.0,
            cy: 0.5,
            angle: Some(90.0),
        };
        let out = filter_tiles(&m, &dir, &AREA);
        assert!(near(&out, 192, 64 + 25) > 0.03, "streaked up and down");
        assert!(near(&out, 192 + 25, 64) < 0.01, "not sideways");
        assert!(near(&out, 33, 64) > 0.95, "still sharp at the spot");
        assert_eq!(
            Filter::from_parts("perspective-dir", [0.5, 0.125, 0.5, 90.0], false, 0),
            Some(dir)
        );
    }

    /// Surface blur mixes colours that are close and leaves a strong edge as it was.
    #[test]
    fn surface_blur_keeps_strong_edges_and_mixes_soft_ones() {
        let two = |a: f32, b: f32| {
            let mut m = solid([a; 3], 1.0, &[(0, 0), (0, 1)]);
            m.extend(solid([b; 3], 1.0, &[(1, 0), (1, 1)]));
            m
        };
        let f = Filter::Surface {
            radius: 6.0,
            threshold: 0.1,
        };
        let hard = filter_tiles(&two(0.1, 0.9), &f, &AREA);
        assert!(
            (at(&hard, 63, 64).0[0] - 0.1).abs() < 0.01,
            "kept: {:?}",
            at(&hard, 63, 64)
        );
        assert!((at(&hard, 64, 64).0[0] - 0.9).abs() < 0.01);
        let soft = filter_tiles(&two(0.48, 0.52), &f, &AREA);
        let (l, r) = (at(&soft, 63, 64).0[0], at(&soft, 64, 64).0[0]);
        assert!(r - l < 0.03, "mixed: {l} {r}");
    }

    #[test]
    fn sharpen_strengthens_edges() {
        let mut m = solid([0.3; 3], 1.0, &[(0, 0)]);
        m.extend(solid([0.7; 3], 1.0, &[(1, 0)]));
        let f = Filter::Sharpen {
            amount: 1.0,
            radius: 6.0,
        };
        let s = filter_tiles(&m, &f, &AREA);
        assert!(at(&s, 62, 30).0[0] < 0.28, "dark side darker");
        assert!(at(&s, 66, 30).0[0] > 0.72, "light side lighter");
        assert!((at(&s, 20, 30).0[0] - 0.3).abs() < 0.01, "flat parts stay");
        // only the left tile selected: the light side is untouched
        let mut sel = vec![0u8; 256 * 128];
        for y in 0..128 {
            for x in 0..64 {
                sel[y * 256 + x] = 255;
            }
        }
        let area = Area {
            selection: Some(&sel),
            ..AREA
        };
        let s = filter_tiles(&m, &f, &area);
        assert!(at(&s, 62, 30).0[0] < 0.28);
        assert!((at(&s, 66, 30).0[0] - 0.7).abs() < 0.01);
    }

    #[test]
    fn motion_blur_smears_one_way() {
        let block = solid([0.0; 3], 1.0, &[(1, 0)]);
        let f = Filter::MotionBlur {
            angle: 0.0,
            distance: 20.0,
        };
        let b = filter_tiles(&block, &f, &AREA);
        assert!(at(&b, 60, 30).1 > 0.1, "spreads sideways");
        assert!(at(&b, 96, 30).1 > 0.95, "middle stays");
        // the block spans the tile's full height: nothing above it to check, so
        // check it doesn't spread down
        assert_eq!(at(&b, 96, 70).1, 0.0, "not up or down");
    }

    #[test]
    fn noise_is_grain_and_repeatable() {
        let grey = solid([0.5; 3], 0.8, &[(0, 0)]);
        let f = Filter::Noise {
            amount: 0.4,
            mono: true,
            seed: 7,
        };
        let n = filter_tiles(&grey, &f, &AREA);
        assert!(n == filter_tiles(&grey, &f, &AREA));
        let mut changed = 0;
        for x in 0..64 {
            let (c, a) = at(&n, x, 5);
            assert!((a - 0.8).abs() < 0.01, "transparency kept");
            assert!((c[0] - c[1]).abs() < 0.02, "grey grain");
            if (c[0] - 0.5).abs() > 0.02 {
                changed += 1;
            }
        }
        assert!(changed > 30);
        let coloured = filter_tiles(
            &grey,
            &Filter::Noise {
                amount: 0.4,
                mono: false,
                seed: 7,
            },
            &AREA,
        );
        assert!((0..64).any(|x| {
            let c = at(&coloured, x, 5).0;
            (c[0] - c[2]).abs() > 0.05
        }));
    }

    #[test]
    fn halftone_makes_dots() {
        let grey = solid([0.5; 3], 1.0, &[(0, 0)]);
        let h = filter_tiles(
            &grey,
            &Filter::Halftone {
                size: 8.0,
                mono: true,
            },
            &AREA,
        );
        let (mut dark, mut light) = (0, 0);
        for y in 8..56 {
            for x in 8..56 {
                let (c, a) = at(&h, x, y);
                assert!(a > 0.99 && (c[0] - c[2]).abs() < 0.01);
                if c[0] < 0.1 {
                    dark += 1;
                }
                if c[0] > 0.9 {
                    light += 1;
                }
            }
        }
        assert!(dark > 200 && light > 200, "{dark} {light}");
        // colour: a red picture prints no cyan (red stays full)
        let red = solid([1.0, 0.0, 0.0], 1.0, &[(0, 0)]);
        let h = filter_tiles(
            &red,
            &Filter::Halftone {
                size: 8.0,
                mono: false,
            },
            &AREA,
        );
        assert!(at(&h, 30, 30).0[0] > 0.99);
    }

    #[test]
    fn chromatic_aberration_splits_outwards() {
        // white block on the right of the canvas (centre 128, 64)
        let white = solid([1.0; 3], 1.0, &[(3, 1)]);
        let f = Filter::Chromatic { amount: 12.0 };
        let c = filter_tiles(&white, &f, &AREA);
        // the block's edge nearest the centre: red pulls outwards, leaving cyan
        let (inner, _) = at(&c, 193, 65);
        assert!(inner[0] < 0.5 && inner[2] > 0.9, "{inner:?}");
        // and blue spills in towards the centre
        let (col, a) = at(&c, 190, 65);
        assert!(a > 0.5 && col[2] > 0.9 && col[0] < 0.1, "{col:?} {a}");
    }

    #[test]
    fn bloom_glows_from_light_parts_only() {
        let white = solid([1.0; 3], 1.0, &[(1, 0)]);
        let f = Filter::Bloom {
            threshold: 0.5,
            size: 16.0,
            strength: 1.0,
        };
        let b = filter_tiles(&white, &f, &AREA);
        assert!(at(&b, 58, 30).1 > 0.05, "glows outside");
        let dark = solid([0.1; 3], 1.0, &[(1, 0)]);
        let b = filter_tiles(&dark, &f, &AREA);
        assert_eq!(at(&b, 58, 30).1, 0.0, "dark parts don't glow");
    }

    #[test]
    fn glitch_repeats_with_its_seed() {
        let mut m = solid([0.2, 0.5, 0.9], 1.0, &[(1, 0)]);
        m.extend(solid([0.9, 0.3, 0.1], 1.0, &[(2, 0)]));
        let f = |seed| Filter::Glitch {
            amount: 0.6,
            block: 8.0,
            seed,
        };
        let a = filter_tiles(&m, &f(3), &AREA);
        assert!(
            a == filter_tiles(&m, &f(3), &AREA),
            "same seed, same glitch"
        );
        assert!(
            a != filter_tiles(&m, &f(4), &AREA),
            "another seed, another glitch"
        );
        assert!(a != m, "something moved");
    }

    /// The newer filters change nothing at their zero settings either.
    #[test]
    fn newer_filters_do_nothing_at_zero() {
        let m = solid([0.4, 0.6, 0.2], 1.0, &[(0, 0), (1, 1)]);
        for (kind, parts) in [
            ("lens", [0.0, 0.5, 0.0, 0.0]),
            ("unsharp", [0.0, 3.0, 0.0, 0.0]),
            ("median", [0.0; 4]),
            ("invert", [0.0; 4]),
            ("emboss", [45.0, 2.0, 0.0, 0.0]),
            ("pixelate", [1.0, 0.0, 0.0, 0.0]),
            ("oil", [0.0; 4]),
            ("edges", [0.0; 4]),
            ("highpass", [0.0; 4]),
            ("displace", [0.0, 20.0, 0.0, 0.0]),
            ("lens-distort", [0.0, 0.5, 0.5, 0.0]),
            ("vignette", [0.0, 0.5, 0.5, 0.0]),
        ] {
            let f = Filter::from_parts(kind, parts, false, 1).unwrap();
            assert!(filter_tiles(&m, &f, &AREA) == m, "{kind}");
        }
    }

    /// Every filter name the apps use is known to the engine.
    #[test]
    fn every_filter_name_parses() {
        for kind in [
            "gaussian",
            "box",
            "zoom",
            "spin",
            "perspective",
            "perspective-dir",
            "surface",
            "sharpen",
            "motion",
            "noise",
            "halftone",
            "chromatic",
            "bloom",
            "glitch",
            "lens",
            "unsharp",
            "median",
            "posterize",
            "threshold",
            "invert",
            "emboss",
            "pixelate",
            "oil",
            "edges",
            "highpass",
            "clouds",
            "displace",
            "lens-distort",
            "vignette",
            "colour-alpha",
            "remove-white",
        ] {
            assert!(
                Filter::from_parts(kind, [1.0; 4], false, 1).is_some(),
                "{kind}"
            );
        }
    }

    /// A lens blur keeps the paint (a blur, not a fade) and spreads an edge out to its
    /// radius and no farther.
    #[test]
    fn lens_blur_spreads_to_its_radius() {
        for blades in [0.0, 6.0] {
            let f = Filter::Lens {
                radius: 6.0,
                bright: 0.0,
                blades,
            };
            let out = filter_tiles(&edge(), &f, &AREA);
            let a = |x: i64| at(&out, x, 64).1;
            assert!(a(50) > 0.99, "inside stays");
            assert!(a(64 + 8) < 0.01, "nothing past the radius");
            assert!(a(64) > 0.05 && a(63) < 0.95, "the edge is soft");
        }
    }

    /// Bright spots grow into discs with `bright` up, darker ones don't.
    #[test]
    fn lens_blur_blooms_highlights() {
        let mut m = solid([0.1; 3], 1.0, &[(0, 0), (1, 0), (0, 1), (1, 1)]);
        let t = m.get_mut(&(1, 1)).unwrap();
        t[0][0] = premul_fix15([1.0; 3], 1.0); // one white pixel at (64, 64)
        let f = |bright| Filter::Lens {
            radius: 5.0,
            bright,
            blades: 0.0,
        };
        let plain = at(&filter_tiles(&m, &f(0.0), &AREA), 67, 64).0[0];
        let bloom = at(&filter_tiles(&m, &f(1.0), &AREA), 67, 64).0[0];
        assert!(bloom > plain + 0.02, "{bloom} vs {plain}");
    }

    /// Unsharp's threshold leaves small differences alone.
    #[test]
    fn unsharp_threshold_skips_grain() {
        let mut m = solid([0.5; 3], 1.0, &[(0, 0)]);
        m.get_mut(&(0, 0)).unwrap()[10][10] = premul_fix15([0.52; 3], 1.0);
        let f = |threshold| Filter::Unsharp {
            amount: 2.0,
            radius: 3.0,
            threshold,
        };
        // (away from the tile's edge, where the paint ends and is sharpened anyway)
        let px = |o: &TileMap| [at(o, 10, 10).0[0], at(o, 11, 10).0[0], at(o, 9, 9).0[0]];
        assert_eq!(
            px(&filter_tiles(&m, &f(0.1), &AREA)),
            px(&m),
            "grain kept as it was"
        );
        assert!(
            px(&filter_tiles(&m, &f(0.0), &AREA)) != px(&m),
            "no threshold: sharpened"
        );
    }

    /// Median takes a lone speck out and leaves a flat area alone.
    #[test]
    fn median_removes_specks() {
        let mut m = solid([0.3; 3], 1.0, &[(0, 0)]);
        m.get_mut(&(0, 0)).unwrap()[20][20] = premul_fix15([1.0; 3], 1.0);
        let out = filter_tiles(&m, &Filter::Median { radius: 2.0 }, &AREA);
        assert!((at(&out, 20, 20).0[0] - 0.3).abs() < 0.01);
        assert!((at(&out, 40, 40).0[0] - 0.3).abs() < 0.01);
    }

    /// Posterize, threshold and invert do what they say on each pixel.
    #[test]
    fn posterize_threshold_invert() {
        let m = solid([0.3, 0.6, 0.9], 1.0, &[(0, 0)]);
        let c = |f: Filter| at(&filter_tiles(&m, &f, &AREA), 5, 5).0;
        let p = c(Filter::Posterize { levels: 2.0 });
        assert!(
            p.iter()
                .zip([0.0, 1.0, 1.0])
                .all(|(a, b)| (a - b).abs() < 0.01),
            "{p:?}"
        );
        let t = c(Filter::Threshold { level: 0.5 });
        assert!(t.iter().all(|v| (v - 1.0).abs() < 0.01), "{t:?}");
        let i = c(Filter::Invert { amount: 1.0 });
        assert!(
            i.iter()
                .zip([0.7, 0.4, 0.1])
                .all(|(a, b)| (a - b).abs() < 0.01),
            "{i:?}"
        );
    }

    /// Pixelate makes squares of one colour, lined up with the canvas.
    #[test]
    fn pixelate_makes_squares() {
        let out = filter_tiles(&edge(), &Filter::Pixelate { size: 10.0 }, &AREA);
        // the square 60–69 straddles the edge at 64: 4 of 10 columns painted
        for x in 60..70 {
            assert!((at(&out, x, 5).1 - 0.4).abs() < 0.01, "{x}");
        }
        assert!(at(&out, 59, 5).1 > 0.99);
        // a cell cut by the canvas's edge keeps its paint (256 = 25 × 10 + 6)
        let full = solid([0.2; 3], 1.0, &[(0, 0), (1, 0), (2, 0), (3, 0)]);
        let out = filter_tiles(&full, &Filter::Pixelate { size: 10.0 }, &AREA);
        assert!(at(&out, 255, 5).1 > 0.99, "{}", at(&out, 255, 5).1);
    }

    /// Colour to alpha lifts the paper out and keeps the ink: white goes clear, black
    /// stays black, and mid grey becomes half see-through black.
    #[test]
    fn remove_white_lifts_the_paper() {
        let f = Filter::from_parts("remove-white", [0.0; 4], false, 0).unwrap();
        let px = |c: f32| {
            at(
                &filter_tiles(&solid([c; 3], 1.0, &[(0, 0)]), &f, &AREA),
                3,
                3,
            )
        };
        assert!(px(1.0).1 < 0.01);
        let (c, a) = px(0.0);
        assert!(a > 0.99 && c[0] < 0.01);
        let (c, a) = px(0.5);
        assert!((a - 0.5).abs() < 0.02 && c[0] < 0.02, "{c:?} {a}");
        // a coloured paper: only that colour goes
        let g = Filter::from_parts("colour-alpha", [0.0, 0.9, 0.85, 0.7], false, 0).unwrap();
        let paper = filter_tiles(&solid([0.9, 0.85, 0.7], 1.0, &[(0, 0)]), &g, &AREA);
        assert!(at(&paper, 3, 3).1 < 0.01);
    }

    /// Clouds cover the canvas, the same seed gives the same clouds, and alpha lock
    /// keeps them to the paint.
    #[test]
    fn clouds_cover_and_repeat() {
        let f = |seed| Filter::Clouds {
            scale: 40.0,
            detail: 4.0,
            seed,
        };
        let empty = TileMap::new();
        let a = filter_tiles(&solid([0.0; 3], 1.0, &[(0, 0)]), &f(3), &AREA);
        assert_eq!(a.len(), 8, "every tile of the 256 × 128 canvas");
        assert!(a == filter_tiles(&solid([0.0; 3], 1.0, &[(0, 0)]), &f(3), &AREA));
        assert!(a != filter_tiles(&solid([0.0; 3], 1.0, &[(0, 0)]), &f(4), &AREA));
        assert!(
            filter_tiles(&empty, &f(3), &AREA).is_empty(),
            "an empty layer stays empty"
        );
        let locked = Area {
            keep_alpha: true,
            ..AREA
        };
        let l = filter_tiles(&solid([0.0; 3], 1.0, &[(0, 0)]), &f(3), &locked);
        assert!(l.keys().all(|&k| k == (0, 0)));
    }

    /// Oil paint, find edges, high pass, emboss, displace, lens distortion and vignette
    /// each change a picture with an edge, keep it opaque where it was, and stay put
    /// on flat paint where they should.
    #[test]
    fn the_rest_change_an_edge() {
        for kind in [
            ("edges", [1.0, 0.0, 0.0, 0.0]),
            ("highpass", [3.0, 0.0, 0.0, 0.0]),
            ("emboss", [45.0, 2.0, 1.0, 0.0]),
            ("displace", [10.0, 30.0, 0.0, 0.0]),
            ("lens-distort", [0.5, 0.5, 0.5, 0.0]),
            ("vignette", [1.0, 0.2, 0.5, 0.0]),
        ] {
            let f = Filter::from_parts(kind.0, kind.1, false, 2).unwrap();
            let src = solid([0.8, 0.2, 0.2], 1.0, &[(0, 0), (0, 1)]);
            let out = filter_tiles(&src, &f, &AREA);
            assert!(out != src, "{}", kind.0);
        }
        // oil paint: a lone speck is painted over, flat paint kept
        let mut sp = solid([0.3; 3], 1.0, &[(0, 0)]);
        sp.get_mut(&(0, 0)).unwrap()[20][20] = premul_fix15([1.0; 3], 1.0);
        let o = filter_tiles(&sp, &Filter::OilPaint { radius: 3.0 }, &AREA);
        assert!(at(&o, 20, 20).0[0] < 0.4, "the speck mostly gone");
        assert!((at(&o, 40, 40).0[0] - 0.3).abs() < 0.01);
        // find edges: a line on the edge, white on flat paint
        let e = filter_tiles(&edge(), &Filter::FindEdges { amount: 1.0 }, &AREA);
        assert!(at(&e, 20, 20).0[0] > 0.99);
        // high pass: flat paint becomes mid grey
        let h = filter_tiles(&edge(), &Filter::HighPass { radius: 3.0 }, &AREA);
        assert!((at(&h, 20, 64).0[0] - 0.5).abs() < 0.02);
    }

    /// Settings from anywhere are kept to sensible sizes: every kind with huge numbers is
    /// quick.
    #[test]
    fn huge_settings_stay_quick() {
        let m = solid([0.4, 0.6, 0.2], 1.0, &[(0, 0), (1, 1)]);
        for kind in KINDS {
            for v in [1e9f32, -1e9, f32::NAN] {
                let f = Filter::from_parts(kind, [v; 4], true, 3).unwrap();
                let t = std::time::Instant::now();
                let _ = filter_tiles(&m, &f, &AREA);
                assert!(t.elapsed().as_secs_f32() < 5.0, "{kind} at {v}");
            }
        }
    }
}
