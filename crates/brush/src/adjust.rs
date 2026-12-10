//! Whole-layer adjustments (hue / saturation, brightness / contrast, blur,
//! recolour) and gradient fills. Pure functions from a layer's original tiles
//! to new tiles, so the painter can preview them live and undo them as one step.

use hokusai::TILE_SIZE;
use hokusai::tile::empty_tile;

use crate::gradient::dithered;
pub use crate::gradient::{Ramp, Shape};
use crate::layers::{Blend, merge_pixel, premul_fix15, unpremul_srgb};
use crate::{TileKey, TileMap};

/// Colour adjustments. All zero / `None` = unchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ColourAdjust {
    /// degrees, −180…180
    pub hue: f32,
    /// −1 (grey) … 1 (twice as saturated)
    pub saturation: f32,
    /// −1 … 1
    pub brightness: f32,
    /// −1 (flat grey) … 1 (much stronger)
    pub contrast: f32,
    /// blur radius, canvas pixels
    pub blur: f32,
    /// paint everything in this colour (sRGB 0–1), keeping its transparency
    pub recolour: Option<[f32; 3]>,
    /// curves / levels: a look-up table per channel (R, G, B), sRGB 0–255 → 0–255,
    /// applied after the other changes
    pub tone: Option<[[u8; 256]; 3]>,
    /// gradient map: each pixel's lightness (0–255) → a colour, applied last
    pub map: Option<[[u8; 3]; 256]>,
    /// colour balance: a table per channel (R, G, B, sRGB 0–255 → 0–255, from
    /// [`balance_tables`]) and whether each pixel keeps its lightness; after the hue to
    /// contrast changes, before curves / levels
    pub balance: Option<([[u8; 256]; 3], bool)>,
}

/// Colour balance's settings: for the shadows, midtones and highlights, how far towards red
/// (from cyan), green (from magenta) and blue (from yellow), each −1…1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Balance {
    pub shadows: [f32; 3],
    pub midtones: [f32; 3],
    pub highlights: [f32; 3],
}

impl Balance {
    pub fn is_none(&self) -> bool {
        self.shadows == [0.0; 3] && self.midtones == [0.0; 3] && self.highlights == [0.0; 3]
    }
}

/// How much of each tone a channel value (0–1) is: shadows, midtones, highlights.
///
/// Colour balance's tone ranges and shift, after ProCraft's `fs_balance`
/// (github.com/bearcraft-studios/procraft, `crates/gpu/src/shaders/filter.wgsl`,
/// MIT OR Apache-2.0, © the ProCraft authors).
fn tones(v: f32) -> [f32; 3] {
    let sh = (0.5 - 4.0 * (v - 1.0 / 3.0)).clamp(0.0, 1.0);
    let mid = (0.5 + 4.0 * (v - 1.0 / 3.0)).clamp(0.0, 1.0)
        * (0.5 - 4.0 * (v - 2.0 / 3.0)).clamp(0.0, 1.0);
    let hi = (0.5 + 4.0 * (v - 2.0 / 3.0)).clamp(0.0, 1.0);
    [sh, mid, hi]
}

/// Colour balance as a table per channel: each value moved by its shadows', midtones' and
/// highlights' settings, as much as it is of each.
pub fn balance_tables(b: &Balance) -> [[u8; 256]; 3] {
    let mut t = [[0u8; 256]; 3];
    for (k, table) in t.iter_mut().enumerate() {
        for (i, out) in table.iter_mut().enumerate() {
            let v = i as f32 / 255.0;
            let w = tones(v);
            let moved =
                v + 0.7 * (w[0] * b.shadows[k] + w[1] * b.midtones[k] + w[2] * b.highlights[k]);
            *out = (moved.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    t
}

/// `c` at lightness `y`: the same change to all three, and where that leaves the 0–1 range,
/// less colour (towards the grey of that lightness) so the lightness stays exact.
pub fn keep_luma(c: [f32; 3], y: f32) -> [f32; 3] {
    let y = y.clamp(0.0, 1.0);
    let d = y - balance_luma(c);
    let moved = c.map(|v| v + d);
    let mut k: f32 = 1.0;
    for v in moved {
        if v > 1.0 {
            k = k.min((1.0 - y) / (v - y));
        } else if v < 0.0 {
            k = k.min(y / (y - v));
        }
    }
    moved.map(|v| (y + (v - y) * k).clamp(0.0, 1.0))
}

/// A colour's lightness, as colour balance keeps it (Rec. 601 luma).
pub fn balance_luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

impl ColourAdjust {
    /// The blur as the box blurs' radius (three across, three down), px; 0: no blur.
    pub fn box_radius(&self) -> u32 {
        if self.blur >= 1.0 {
            (self.blur / 2.0).round().max(1.0) as u32
        } else {
            0
        }
    }

    /// Changes colours (not just blurs).
    pub fn recolours(&self) -> bool {
        self.recolour.is_some()
            || self.hue != 0.0
            || self.saturation != 0.0
            || self.brightness != 0.0
            || self.contrast != 0.0
            || self.tone.is_some()
            || self.map.is_some()
            || self.balance.is_some()
    }
}

/// A gradient laid from `from` to `to` (the Gradient tool's): its shape, its colours and
/// opacities ([`Ramp`]), and whether it's dithered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub shape: Shape,
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub ramp: Ramp,
    pub dither: bool,
}

impl Gradient {
    /// Two colours (`c0` with alpha `a0` to `c1` / `a1`), linear or radial, not dithered.
    pub fn two(
        radial: bool,
        from: (f32, f32),
        to: (f32, f32),
        c0: [f32; 3],
        a0: f32,
        c1: [f32; 3],
        a1: f32,
    ) -> Gradient {
        Gradient {
            shape: if radial { Shape::Radial } else { Shape::Linear },
            from,
            to,
            ramp: Ramp::two(c0, a0, c1, a1),
            dither: false,
        }
    }
}

/// Where the changes may land.
pub struct Area<'a> {
    pub width: u32,
    pub height: u32,
    /// 255 = selected, per canvas pixel (`None`: everywhere)
    pub selection: Option<&'a [u8]>,
    /// alpha lock: transparency stays as it was
    pub keep_alpha: bool,
}

impl Area<'_> {
    /// How much a change counts here: 0 outside the selection, 1 inside, in
    /// between on a feathered edge.
    fn weight(&self, x: i64, y: i64) -> f32 {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return 0.0;
        }
        self.selection.map_or(1.0, |s| {
            s[y as usize * self.width as usize + x as usize] as f32 / 255.0
        })
    }
}

const TS: i64 = TILE_SIZE as i64;

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

fn rgb_to_hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let [r, g, b] = c;
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

/// One colour (sRGB 0–1) with the colour changes of `a` applied.
pub fn colour_op(a: &ColourAdjust, mut c: [f32; 3]) -> [f32; 3] {
    if let Some(rc) = a.recolour {
        c = rc;
    }
    if a.hue != 0.0 || a.saturation != 0.0 {
        let (h, s, v) = rgb_to_hsv(c);
        c = hsv_to_rgb(
            h + a.hue / 360.0,
            (s * (1.0 + a.saturation)).clamp(0.0, 1.0),
            v,
        );
    }
    if a.brightness != 0.0 {
        c = c.map(|v| v + a.brightness * 0.5);
    }
    if a.contrast != 0.0 {
        let f = if a.contrast >= 0.0 {
            1.0 / (1.0 - a.contrast.min(0.95))
        } else {
            1.0 + a.contrast
        };
        c = c.map(|v| (v - 0.5) * f + 0.5);
    }
    let mut c = c.map(|v| v.clamp(0.0, 1.0));
    if let Some((t, keep)) = &a.balance {
        let before = c;
        c = [0, 1, 2].map(|i| lut_at(&t[i], c[i]));
        if *keep {
            // (its lightness as it was: the same change to all three)
            c = keep_luma(c, balance_luma(before));
        }
    }
    if let Some(t) = &a.tone {
        c = [0, 1, 2].map(|i| lut_at(&t[i], c[i]));
    }
    if let Some(m) = &a.map {
        let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let f = l.clamp(0.0, 1.0) * 255.0;
        let (i, t) = (f.floor() as usize, f.fract());
        let j = (i + 1).min(255);
        c = [0, 1, 2].map(|k| (m[i][k] as f32 * (1.0 - t) + m[j][k] as f32 * t) / 255.0);
    }
    c
}

/// A 0–255 table read at v (0–1), between entries.
fn lut_at(t: &[u8; 256], v: f32) -> f32 {
    let f = v.clamp(0.0, 1.0) * 255.0;
    let (i, k) = (f.floor() as usize, f.fract());
    let j = (i + 1).min(255);
    (t[i] as f32 * (1.0 - k) + t[j] as f32 * k) / 255.0
}

/// The layer's pixels as floats into `px` (a picture `w` wide whose top left is canvas
/// (x0, y0); rows it doesn't reach stay as they are): row by row, natively on every core.
pub(crate) fn load_rows(orig: &TileMap, x0: i64, y0: i64, w: usize, px: &mut [[f32; 4]]) {
    let row = |(ry, out): (usize, &mut [[f32; 4]])| {
        let y = y0 + ry as i64;
        let (ty, py) = (y.div_euclid(TS), y.rem_euclid(TS) as usize);
        let x1 = x0 + w as i64;
        let mut tx = x0.div_euclid(TS);
        while tx * TS < x1 {
            if let Some(t) = orig.get(&(tx as i32, ty as i32)) {
                for (pxi, p) in t[py].iter().enumerate() {
                    let x = tx * TS + pxi as i64;
                    if x >= x0 && x < x1 {
                        out[(x - x0) as usize] = p.map(|v| v as f32);
                    }
                }
            }
            tx += 1;
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        px.par_chunks_mut(w).enumerate().for_each(row);
    }
    #[cfg(target_arch = "wasm32")]
    px.chunks_mut(w).enumerate().for_each(row);
}

/// Three box blurs (≈ Gaussian) of radius `r` over a `w` × `h` float picture, in place: each
/// pass along every row, then down every column (each line on its own: natively on every
/// core, the same sums in the same order, so the same pixels as one core makes).
#[allow(clippy::needless_range_loop)]
pub(crate) fn box_blur3(buf: &mut [[f32; 4]], w: usize, h: usize, r: usize) {
    box_blurs(buf, w, h, &[r, r, r]);
}

/// Box blurs one after another, of these radii (px), each across then down, in place
/// (outside the buffer is transparent).
pub(crate) fn box_blurs(buf: &mut [[f32; 4]], w: usize, h: usize, radii: &[usize]) {
    if w == 0 || h == 0 {
        return;
    }
    for &r in radii {
        box_pass(buf, w, h, r);
    }
}

/// One box blur of radius `r`, across then down.
#[allow(clippy::needless_range_loop)]
fn box_pass(buf: &mut [[f32; 4]], w: usize, h: usize, r: usize) {
    let k = 1.0 / (2 * r + 1) as f32;
    // one line (`n` long, its i-th pixel at `get(i)`), blurred into `tmp`
    fn line(n: usize, r: usize, k: f32, get: impl Fn(usize) -> [f32; 4], tmp: &mut [[f32; 4]]) {
        let mut sum = [0f32; 4];
        for i in 0..=r.min(n - 1) {
            let p = get(i);
            for c in 0..4 {
                sum[c] += p[c];
            }
        }
        for i in 0..n {
            tmp[i] = sum.map(|v| v * k);
            if i + r + 1 < n {
                let p = get(i + r + 1);
                for c in 0..4 {
                    sum[c] += p[c];
                }
            }
            if i >= r {
                let p = get(i - r);
                for c in 0..4 {
                    sum[c] -= p[c];
                }
            }
        }
    }
    {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            buf.par_chunks_mut(w).for_each_init(
                || vec![[0f32; 4]; w],
                |tmp, row| {
                    line(w, r, k, |i| row[i], tmp);
                    row.copy_from_slice(&tmp[..w]);
                },
            );
            // (columns: each written by one thread only)
            struct Shared(*mut [f32; 4]);
            unsafe impl Sync for Shared {}
            unsafe impl Send for Shared {}
            let base = Shared(buf.as_mut_ptr());
            let base = &base;
            (0..w).into_par_iter().for_each_init(
                || vec![[0f32; 4]; h],
                |tmp, x| {
                    // SAFETY: column x is read and written by this call alone, inside the buffer
                    let at = |y: usize| unsafe { *base.0.add(y * w + x) };
                    line(h, r, k, at, tmp);
                    for (y, v) in tmp.iter().enumerate().take(h) {
                        unsafe { *base.0.add(y * w + x) = *v };
                    }
                },
            );
        }
        #[cfg(target_arch = "wasm32")]
        {
            let mut tmp = vec![[0f32; 4]; w.max(h)];
            for y in 0..h {
                let row = &mut buf[y * w..(y + 1) * w];
                line(w, r, k, |i| row[i], &mut tmp);
                row.copy_from_slice(&tmp[..w]);
            }
            for x in 0..w {
                line(h, r, k, |y| buf[y * w + x], &mut tmp);
                for y in 0..h {
                    buf[y * w + x] = tmp[y];
                }
            }
        }
    }
}

/// Three box blurs (≈ Gaussian) of the premultiplied layer, over the area the
/// paint can spread to.
#[allow(clippy::needless_range_loop)]
fn blur_map(orig: &TileMap, radius: f32, w: u32, h: u32) -> TileMap {
    let r = (radius / 2.0).round().max(1.0) as i64;
    if orig.is_empty() {
        return TileMap::new();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for &(tx, ty) in orig.keys() {
        x0 = x0.min(tx as i64 * TS);
        y0 = y0.min(ty as i64 * TS);
        x1 = x1.max((tx as i64 + 1) * TS);
        y1 = y1.max((ty as i64 + 1) * TS);
    }
    let pad = 3 * r + 1;
    let (x0, y0) = ((x0 - pad).max(0), (y0 - pad).max(0));
    let (x1, y1) = ((x1 + pad).min(w as i64), (y1 + pad).min(h as i64));
    if x0 >= x1 || y0 >= y1 {
        return TileMap::new();
    }
    let (rw, rh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut buf = vec![[0f32; 4]; rw * rh];
    load_rows(orig, x0, y0, rw, &mut buf);
    box_blur3(&mut buf, rw, rh, r as usize);
    let keys: Vec<(i64, i64)> = ((y0 / TS)..=((y1 - 1) / TS))
        .flat_map(|ty| ((x0 / TS)..=((x1 - 1) / TS)).map(move |tx| (tx, ty)))
        .collect();
    let buf = &buf;
    let one = |(tx, ty): (i64, i64)| {
        let mut t = empty_tile();
        let mut any = false;
        for py in 0..TILE_SIZE {
            for px in 0..TILE_SIZE {
                let (x, y) = (tx * TS + px as i64, ty * TS + py as i64);
                if x >= x0 && x < x1 && y >= y0 && y < y1 {
                    let v = buf[(y - y0) as usize * rw + (x - x0) as usize];
                    let a = v[3].round().clamp(0.0, 32768.0) as u16;
                    if a > 0 {
                        any = true;
                        // premultiplied: colour never exceeds alpha
                        t[py][px] = [
                            (v[0].round() as u16).min(a),
                            (v[1].round() as u16).min(a),
                            (v[2].round() as u16).min(a),
                            a,
                        ];
                    }
                }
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

/// Run `f(x, y, original pixel, new pixel) → pixel` over `keys`; tiles that end up
/// empty are dropped. Outside the selection the original stays.
pub(crate) fn finish(
    orig: &TileMap,
    src: &TileMap,
    keys: impl Iterator<Item = TileKey>,
    area: &Area<'_>,
    f: impl Fn(i64, i64, [u16; 4]) -> [u16; 4] + Sync,
) -> TileMap {
    // each tile on its own (natively on every core): from the original's and the source's
    let one = |key: TileKey| -> Option<(TileKey, Box<crate::TilePixels>)> {
        let o = orig.get(&key);
        let s = src.get(&key);
        let mut t = empty_tile();
        let mut any = false;
        for py in 0..TILE_SIZE {
            for px in 0..TILE_SIZE {
                let (x, y) = (key.0 as i64 * TS + px as i64, key.1 as i64 * TS + py as i64);
                let op = o.map_or([0; 4], |t| t[py][px]);
                let wt = area.weight(x, y);
                let mut p = if wt > 0.0 {
                    crate::lerp_px(op, f(x, y, s.map_or([0; 4], |t| t[py][px])), wt)
                } else {
                    op
                };
                if area.keep_alpha && p[3] != op[3] {
                    let (c, _) = unpremul_srgb(p);
                    let a = op[3] as f32 / 32768.0;
                    p = if p[3] == 0 { op } else { premul_fix15(c, a) };
                }
                any |= p[3] > 0;
                t[py][px] = p;
            }
        }
        any.then_some((key, t))
    };
    let keys: Vec<TileKey> = keys.collect();
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        keys.into_par_iter().filter_map(one).collect()
    }
    #[cfg(target_arch = "wasm32")]
    keys.into_iter().filter_map(one).collect()
}

/// The layer with an adjustment worked out elsewhere: `px` the whole canvas (as
/// [`load_rows`] gives it, adjusted), kept to the area as [`adjust_tiles`] keeps it (one
/// pass, each tile on its own: [`finish`] reading the canvas, not tiles of it).
pub fn from_canvas(orig: &TileMap, px: &[[u16; 4]], area: &Area<'_>) -> TileMap {
    let (w, h) = (area.width as i64, area.height as i64);
    if px.len() as i64 != w * h {
        return orig.clone();
    }
    let mut keys: Vec<TileKey> = (0..(h + TS - 1) / TS)
        .flat_map(|ty| (0..(w + TS - 1) / TS).map(move |tx| (tx as i32, ty as i32)))
        .chain(orig.keys().copied())
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let one = |key: TileKey| -> Option<(TileKey, Box<crate::TilePixels>)> {
        let o = orig.get(&key);
        let mut t = empty_tile();
        let mut any = false;
        for py in 0..TILE_SIZE {
            let y = key.1 as i64 * TS + py as i64;
            for (pxi, out) in t[py].iter_mut().enumerate() {
                let x = key.0 as i64 * TS + pxi as i64;
                let op = o.map_or([0; 4], |t| t[py][pxi]);
                let wt = area.weight(x, y);
                let mut p = if wt > 0.0 {
                    crate::lerp_px(op, px[(y * w + x) as usize], wt)
                } else {
                    op
                };
                if area.keep_alpha && p[3] != op[3] {
                    let (c, _) = unpremul_srgb(p);
                    let a = op[3] as f32 / 32768.0;
                    p = if p[3] == 0 { op } else { premul_fix15(c, a) };
                }
                any |= p[3] > 0;
                *out = p;
            }
        }
        any.then_some((key, t))
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        keys.into_par_iter().filter_map(one).collect()
    }
    #[cfg(target_arch = "wasm32")]
    keys.into_iter().filter_map(one).collect()
}

/// The layer with `a` applied.
pub fn adjust_tiles(orig: &TileMap, a: &ColourAdjust, area: &Area<'_>) -> TileMap {
    // (read from the original as it is when there's no blur: no copy of the layer)
    let blurred = (a.blur >= 1.0).then(|| blur_map(orig, a.blur, area.width, area.height));
    let src = blurred.as_ref().unwrap_or(orig);
    let colour = a.recolours();
    let mut keys: Vec<TileKey> = src.keys().chain(orig.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    finish(orig, src, keys.into_iter(), area, |_, _, p| {
        if !colour || p[3] == 0 {
            return p;
        }
        let (c, al) = unpremul_srgb(p);
        premul_fix15(colour_op(a, c), al)
    })
}

/// The layer with a gradient painted over it (normal blending).
pub fn gradient_tiles(orig: &TileMap, g: &Gradient, area: &Area<'_>) -> TileMap {
    let (tw, th) = (
        (area.width as i64 + TS - 1) / TS,
        (area.height as i64 + TS - 1) / TS,
    );
    let keys = (0..th).flat_map(|ty| (0..tw).map(move |tx| (tx as i32, ty as i32)));
    finish(orig, orig, keys, area, |x, y, p| {
        let t = g.shape.t_at(g.from, g.to, x as f32 + 0.5, y as f32 + 0.5);
        let (c, a) = g.ramp.sample(t);
        let c = if g.dither { dithered(c, x, y) } else { c };
        let src = premul_fix15(c, a);
        merge_pixel(p, src, 1.0, Blend::Normal)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn balanced(b: Balance, keep: bool, c: [f32; 3]) -> [f32; 3] {
        let a = ColourAdjust {
            balance: Some((balance_tables(&b), keep)),
            ..Default::default()
        };
        colour_op(&a, c)
    }

    #[test]
    fn colour_balance_warms_the_shadows_and_cools_the_highlights() {
        // shadows towards red and yellow, highlights towards cyan and blue
        let b = Balance {
            shadows: [0.4, 0.0, -0.4],
            midtones: [0.0; 3],
            highlights: [-0.4, 0.0, 0.4],
        };
        let dark = balanced(b, false, [0.15, 0.15, 0.15]);
        assert!(dark[0] > 0.2 && dark[2] < 0.1, "{dark:?}");
        let light = balanced(b, false, [0.85, 0.85, 0.85]);
        assert!(light[0] < 0.8 && light[2] > 0.9, "{light:?}");
        // a midtone grey is left alone by shadows and highlights both
        let mid = balanced(b, false, [0.5, 0.5, 0.5]);
        assert!(mid.iter().all(|v| (v - 0.5).abs() < 1.5 / 255.0), "{mid:?}");
    }

    #[test]
    fn colour_balance_at_zero_changes_nothing() {
        let t = balance_tables(&Balance::default());
        for table in &t {
            for (i, v) in table.iter().enumerate() {
                assert_eq!(*v as usize, i);
            }
        }
        assert!(Balance::default().is_none());
    }

    #[test]
    fn keep_lightness_keeps_each_pixels_lightness() {
        let b = Balance {
            shadows: [0.6, -0.3, 0.2],
            midtones: [-0.5, 0.5, 0.0],
            highlights: [0.0, -0.4, 0.7],
        };
        for c in [
            [0.1, 0.2, 0.3],
            [0.5, 0.4, 0.45],
            [0.7, 0.75, 0.6],
            [0.3, 0.6, 0.2],
        ] {
            let out = balanced(b, true, c);
            let d = (balance_luma(out) - balance_luma(c)).abs();
            assert!(d <= 1.0 / 255.0, "{c:?} → {out:?}: lightness off by {d}");
            assert_ne!(out, c, "the colour still moves");
        }
    }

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

    #[test]
    fn colour_adjustments() {
        let red = solid([0.8, 0.1, 0.1], 1.0, &[(0, 0)]);
        // curves: an inverting table on every channel
        let mut inv = [0u8; 256];
        for (i, v) in inv.iter_mut().enumerate() {
            *v = 255 - i as u8;
        }
        let t = adjust_tiles(
            &red,
            &ColourAdjust {
                tone: Some([inv; 3]),
                ..Default::default()
            },
            &AREA,
        );
        let (c, _) = at(&t, 5, 5);
        assert!(
            (c[0] - 0.2).abs() < 0.02 && (c[1] - 0.9).abs() < 0.02,
            "{c:?}"
        );
        // gradient map: dark → blue, light → yellow
        let mut map = [[0u8; 3]; 256];
        for (i, m) in map.iter_mut().enumerate() {
            let k = i as f32 / 255.0;
            *m = [
                (k * 255.0) as u8,
                (k * 255.0) as u8,
                ((1.0 - k) * 255.0) as u8,
            ];
        }
        let g = adjust_tiles(
            &red,
            &ColourAdjust {
                map: Some(map),
                ..Default::default()
            },
            &AREA,
        );
        let (c, _) = at(&g, 5, 5);
        assert!(c[2] > c[0], "dark red maps towards blue: {c:?}");
        // hue +120°: red → green
        let g = adjust_tiles(
            &red,
            &ColourAdjust {
                hue: 120.0,
                ..Default::default()
            },
            &AREA,
        );
        let (c, a) = at(&g, 5, 5);
        assert!(c[1] > 0.7 && c[0] < 0.2 && a > 0.99, "{c:?}");
        // saturation −1: grey
        let grey = adjust_tiles(
            &red,
            &ColourAdjust {
                saturation: -1.0,
                ..Default::default()
            },
            &AREA,
        );
        let (c, _) = at(&grey, 5, 5);
        assert!(
            (c[0] - c[1]).abs() < 0.02 && (c[1] - c[2]).abs() < 0.02,
            "{c:?}"
        );
        // brightness / contrast
        let b = adjust_tiles(
            &red,
            &ColourAdjust {
                brightness: 0.4,
                ..Default::default()
            },
            &AREA,
        );
        assert!(at(&b, 5, 5).0[1] > 0.25);
        let flat = adjust_tiles(
            &red,
            &ColourAdjust {
                contrast: -1.0,
                ..Default::default()
            },
            &AREA,
        );
        assert!((at(&flat, 5, 5).0[0] - 0.5).abs() < 0.02);
        // recolour keeps transparency
        let half = solid([0.0; 3], 0.5, &[(0, 0)]);
        let blue = adjust_tiles(
            &half,
            &ColourAdjust {
                recolour: Some([0.0, 0.0, 1.0]),
                ..Default::default()
            },
            &AREA,
        );
        let (c, a) = at(&blue, 5, 5);
        assert!(c[2] > 0.98 && (a - 0.5).abs() < 0.01);
    }

    #[test]
    fn blur_spreads_paint_and_selection_limits_it() {
        // a hard-edged block in tile (1, 0)
        let block = solid([0.0; 3], 1.0, &[(1, 0)]);
        let b = adjust_tiles(
            &block,
            &ColourAdjust {
                blur: 12.0,
                ..Default::default()
            },
            &AREA,
        );
        assert!(at(&b, 60, 30).1 > 0.05, "spreads left of the block");
        assert!(at(&b, 96, 30).1 > 0.95, "middle stays solid");
        assert!(at(&b, 20, 30).1 == 0.0, "not far");
        // only the left half of the canvas selected: the block is untouched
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
        let b = adjust_tiles(
            &block,
            &ColourAdjust {
                blur: 12.0,
                ..Default::default()
            },
            &area,
        );
        assert!(at(&b, 60, 30).1 > 0.05);
        assert!(
            (at(&b, 66, 30).1 - 1.0).abs() < 0.01,
            "outside the selection: as before"
        );
    }

    /// Three colour stops, each opacity its own, in each of the five shapes; dithered.
    #[test]
    fn many_stops_in_every_shape() {
        use crate::gradient::{AlphaStop, ColourStop};
        let stop = |at, colour| ColourStop {
            at,
            colour,
            mid: 0.5,
        };
        let op = |at, alpha| AlphaStop {
            at,
            alpha,
            mid: 0.5,
        };
        let ramp = Ramp::new(
            &[
                stop(0.0, [1.0, 0.0, 0.0]),
                stop(0.5, [0.0, 1.0, 0.0]),
                stop(1.0, [0.0, 0.0, 1.0]),
            ],
            &[op(0.0, 1.0), op(0.5, 0.5), op(1.0, 1.0)],
        );
        for shape in Shape::ALL {
            let g = Gradient {
                shape,
                from: (0.0, 64.0),
                to: (200.0, 64.0),
                ramp,
                dither: true,
            };
            let m = gradient_tiles(&TileMap::new(), &g, &AREA);
            // (an angle starts along the line from the start: a little way out along it)
            // (just above the line: an angle goes round counter-clockwise from it)
            let (x, y) = if shape == Shape::Angle {
                (60, 63)
            } else {
                (1, 64)
            };
            let (c, a) = at(&m, x, y);
            assert!(c[0] > 0.9 && a > 0.95, "{shape:?} starts red: {c:?} {a}");
            if shape != Shape::Angle {
                let (c, a) = at(&m, 100, 64);
                assert!(
                    c[1] > 0.9 && (a - 0.5).abs() < 0.05,
                    "{shape:?} green, half: {c:?} {a}"
                );
            }
        }
        // (reflected: the same either side of the start)
        let g = Gradient {
            shape: Shape::Reflected,
            from: (128.0, 64.0),
            to: (228.0, 64.0),
            ramp,
            dither: false,
        };
        let m = gradient_tiles(&TileMap::new(), &g, &AREA);
        assert_eq!(at(&m, 78, 64), at(&m, 177, 64));
    }

    #[test]
    fn gradients() {
        let g = Gradient::two(
            false,
            (0.0, 0.0),
            (256.0, 0.0),
            [1.0, 0.0, 0.0],
            1.0,
            [0.0, 0.0, 1.0],
            1.0,
        );
        let m = gradient_tiles(&TileMap::new(), &g, &AREA);
        assert!(at(&m, 2, 60).0[0] > 0.95);
        assert!(at(&m, 253, 60).0[2] > 0.95);
        let mid = at(&m, 128, 60).0;
        assert!(mid[0] > 0.3 && mid[2] > 0.3);
        // to transparent: fades out
        let fade = Gradient {
            ramp: Ramp::two([1.0, 0.0, 0.0], 1.0, [1.0, 0.0, 0.0], 0.0),
            ..g
        };
        let m = gradient_tiles(&TileMap::new(), &fade, &AREA);
        assert!(at(&m, 2, 60).1 > 0.95 && at(&m, 250, 60).1 < 0.05);
        // radial: centre is c0
        let r = Gradient {
            shape: Shape::Radial,
            from: (128.0, 64.0),
            to: (128.0, 0.0),
            ..g
        };
        let m = gradient_tiles(&TileMap::new(), &r, &AREA);
        assert!(at(&m, 128, 64).0[0] > 0.95 && at(&m, 128, 2).0[2] > 0.9);
        // alpha lock: only where there was paint
        let dot = solid([0.0; 3], 1.0, &[(0, 0)]);
        let m = gradient_tiles(
            &dot,
            &g,
            &Area {
                keep_alpha: true,
                ..AREA
            },
        );
        assert!(at(&m, 2, 2).0[0] > 0.95);
        assert_eq!(at(&m, 200, 60).1, 0.0);
    }
}
