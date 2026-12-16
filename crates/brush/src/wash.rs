//! Watercolour washes: a stroke's paint settling the way watercolour dries.
//!
//! - **Wet edge**: pigment gathers at the rim of the wash, so the rim stays strong
//!   and the middle dries paler (Procreate's "wet edges").
//! - **Bleed**: paint creeps out past the stroke into the paper in soft, uneven
//!   blooms.
//! - **Granulation**: pigment settles unevenly into the paper, leaving it speckled.
//!
//! It is applied once, when the stroke ends, to what the stroke changed: the stroke's
//! undo snapshot holds the pixels as they were, so the change at each pixel is known
//! (premultiplied, so scaling it or spreading it is plain arithmetic). The blurs that
//! find the rim and spread the bleed run on a coarser grid, so a big wash stays quick.

use std::collections::HashMap;

use hokusai::{TILE_SIZE, TilePixels, TiledSurface};
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;

/// (the browser build is single-threaded: the same steps, one after another)
#[cfg(target_arch = "wasm32")]
trait OneCore<T> {
    fn par_iter(&self) -> std::slice::Iter<'_, T>;
    fn par_iter_mut(&mut self) -> std::slice::IterMut<'_, T>;
}

#[cfg(target_arch = "wasm32")]
impl<T> OneCore<T> for [T] {
    fn par_iter(&self) -> std::slice::Iter<'_, T> {
        self.iter()
    }
    fn par_iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.iter_mut()
    }
}

use crate::{TileKey, UndoSurface};

/// How a stroke settles (each 0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wash {
    /// how much paler the middle dries than the rim (0: evenly)
    pub edge: f32,
    /// how far and how much paint creeps out past the stroke
    pub bleed: f32,
    /// how speckled the pigment settles
    pub granulation: f32,
}

impl Wash {
    /// A wash, or None when it would change nothing.
    pub fn new(edge: f32, bleed: f32, granulation: f32) -> Option<Self> {
        let c = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let w = Self {
            edge: c(edge),
            bleed: c(bleed),
            granulation: c(granulation),
        };
        (w.edge >= 0.01 || w.bleed >= 0.01 || w.granulation >= 0.01).then_some(w)
    }

    /// How far past the stroke's own paint the bleed reaches, as a multiple of the
    /// brush's radius.
    pub fn reach(&self) -> f32 {
        1.8 * self.bleed
    }
}

/// The most grid cells a wash's blurs work on (a bigger stroke gets a coarser grid).
const MAX_CELLS: usize = 400_000;
const FULL: f32 = 32768.0;

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h & 0xff_ffff) as f32 / 0xff_ffff as f32
}

/// A 256 × 256 repeating table of smooth noise made of two layers `cells_a` and
/// `cells_b` cells across (each a whole number, so it tiles), mixed `mix` : 1 − `mix`.
fn table(cells_a: i32, cells_b: i32, mix: f32, seed: u32) -> Vec<f32> {
    // one layer: its lattice of random values (hashed once each), then smoothly
    // interpolated at every table pixel
    let layer = |cells: i32, seed: u32| -> Vec<f32> {
        let lattice: Vec<f32> = (0..cells * cells)
            .map(|i| hash(i % cells, i / cells, seed))
            .collect();
        let g =
            |i: i32, j: i32| lattice[(j.rem_euclid(cells) * cells + i.rem_euclid(cells)) as usize];
        let k = cells as f32 / 256.0;
        let fade = |t: f32| t * t * (3.0 - 2.0 * t);
        let mut out = vec![0.0f32; 256 * 256];
        for y in 0..256 {
            let fy = y as f32 * k;
            let (y0, ty) = (fy.floor() as i32, fade(fy - fy.floor()));
            for x in 0..256 {
                let fx = x as f32 * k;
                let (x0, tx) = (fx.floor() as i32, fade(fx - fx.floor()));
                let top = g(x0, y0) * (1.0 - tx) + g(x0 + 1, y0) * tx;
                let bot = g(x0, y0 + 1) * (1.0 - tx) + g(x0 + 1, y0 + 1) * tx;
                out[y * 256 + x] = top * (1.0 - ty) + bot * ty;
            }
        }
        out
    };
    let (a, b) = (layer(cells_a, seed), layer(cells_b, seed + 1));
    a.iter()
        .zip(&b)
        .map(|(a, b)| mix * a + (1.0 - mix) * b)
        .collect()
}

/// granulation at each canvas pixel (repeating every 256 px): fine specks over
/// coarser patches, with contrast (most of the paper takes the pigment)
fn grains() -> &'static [f32] {
    static T: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        table(80, 28, 0.4, 11)
            .into_iter()
            .map(|n| ((n - 0.35) * 1.8).clamp(0.0, 1.0))
            .collect()
    })
}

/// the bloom's outline noise: a 256-px repeating table, features ~32 px (sampled
/// scaled to the brush)
fn blooms() -> &'static [f32] {
    static T: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    T.get_or_init(|| table(8, 26, 0.7, 21))
}

/// Make the noise tables now (when a watercolour brush is chosen), not on the first
/// stroke's lift.
pub fn warm() {
    let _ = (grains(), blooms());
}

/// bilinear sample of a 256-px repeating table at (x, y)
fn sample256(t: &[f32], x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let at = |i: i64, j: i64| t[((j & 255) * 256 + (i & 255)) as usize];
    let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
    let bot = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
    top * (1.0 - ty) + bot * ty
}

/// A box blur of radius `r` cells along rows then columns, twice (close to a
/// Gaussian); what's outside the grid counts as nothing.
fn blur(buf: &mut [f32], w: usize, h: usize, r: f32) {
    let r = r.round() as usize;
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let norm = 1.0 / (2 * r + 1) as f32;
    let mut line = Vec::new();
    for _ in 0..2 {
        for y in 0..h {
            line.clear();
            line.extend_from_slice(&buf[y * w..(y + 1) * w]);
            pass(&line, &mut buf[y * w..(y + 1) * w], r, norm);
        }
        let mut col = vec![0.0; h];
        for x in 0..w {
            line.clear();
            line.extend((0..h).map(|y| buf[y * w + x]));
            pass(&line, &mut col, r, norm);
            for (y, v) in col.iter().enumerate() {
                buf[y * w + x] = *v;
            }
        }
    }
}

/// one sliding-window pass: `out[i]` = mean of `src[i-r..=i+r]` (zero outside)
fn pass(src: &[f32], out: &mut [f32], r: usize, norm: f32) {
    let n = src.len();
    let mut sum: f32 = src.iter().take(r.min(n)).sum();
    for i in 0..n {
        if i + r < n {
            sum += src[i + r];
        }
        out[i] = sum * norm;
        if i >= r {
            sum -= src[i - r];
        }
    }
}

/// 0 below `a`, 1 above `b`, smooth between
fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A grid of `w` × `h` cells over the stroke (each `cell` canvas px a side).
struct Grid {
    w: usize,
    h: usize,
}

/// How much of the stroke's paint stays at a pixel: the middle of the wash `1 - edge`,
/// its rim all of it; less again where the pigment granulates.
fn keep(w: &Wash, cov: f32, around: f32, x: i64, y: i64) -> f32 {
    let mut f = 1.0;
    if w.edge > 0.0 && cov > 1e-5 {
        // `around` is the coverage blurred over the rim's width: near the rim it is
        // well under the pixel's own, deep inside the same
        let t = (2.0 * (1.0 - around / cov)).clamp(0.0, 1.0);
        // (t^1.5: the rim's strength falling off inwards)
        let rim = t * t.sqrt();
        f -= w.edge * (1.0 - rim);
    }
    if w.granulation > 0.0 {
        let n = grains()[((y & 255) * 256 + (x & 255)) as usize];
        f *= 1.0 - 0.6 * w.granulation * n;
    }
    f
}

/// Settle the stroke just painted on `s` (its snapshot still recording) as `w` says.
/// `radius` is the brush's in canvas px; with `keep_alpha` (alpha lock) nothing bleeds.
#[allow(clippy::needless_range_loop)]
pub(crate) fn settle(s: &mut UndoSurface, w: Wash, radius: f32, keep_alpha: bool) {
    let Some(rec) = s.recording.as_ref() else {
        return;
    };
    if rec.is_empty() {
        return;
    }
    let before: HashMap<TileKey, Option<Box<TilePixels>>> = rec.clone();
    let ts = TILE_SIZE as i64;
    let (mut tx0, mut ty0, mut tx1, mut ty1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(x, y) in before.keys() {
        (tx0, ty0, tx1, ty1) = (tx0.min(x), ty0.min(y), tx1.max(x), ty1.max(y));
    }
    let edge_w = (radius * 0.3).clamp(1.2, 32.0);
    let bleed_w = if keep_alpha {
        0.0
    } else {
        (radius * w.reach()).min(160.0)
    };
    let margin = (bleed_w * 1.5).ceil() as i64 + 2;
    let (x0, y0) = (tx0 as i64 * ts - margin, ty0 as i64 * ts - margin);
    let (x1, y1) = (
        (tx1 as i64 + 1) * ts + margin,
        (ty1 as i64 + 1) * ts + margin,
    );
    let (pw, ph) = ((x1 - x0) as usize, (y1 - y0) as usize);
    // (at least 2 px: a thin brush's long stroke would otherwise mean a grid as big as
    // the stroke's whole box, and a slow lift)
    let mut cell = ((edge_w.min(bleed_w.max(edge_w))) / 3.0).floor().max(2.0) as usize;
    while pw.div_ceil(cell) * ph.div_ceil(cell) > MAX_CELLS {
        cell += 1;
    }
    let g = Grid {
        w: pw.div_ceil(cell),
        h: ph.div_ceil(cell),
    };
    let n = g.w * g.h;

    let px_of = |t: &Option<&TilePixels>, px: usize, py: usize| t.map_or([0u16; 4], |t| t[py][px]);
    let tiles = &s.tiles;
    let tile_now = |k: &TileKey| tiles.get(k).map(|b| &**b);
    let delta = |b: [u16; 4], a: [u16; 4]| -> [f32; 4] {
        [
            a[0] as f32 - b[0] as f32,
            a[1] as f32 - b[1] as f32,
            a[2] as f32 - b[2] as f32,
            a[3] as f32 - b[3] as f32,
        ]
    };
    let cover = |d: &[f32; 4]| d.iter().fold(0.0f32, |m, v| m.max(v.abs())) / FULL;

    // the stroke's change and coverage, averaged into the grid: each tile's own cells
    // summed on every core, then added up in a fixed order (the same sums every time)
    let mut cov = vec![0.0f32; n];
    let mut chg = vec![[0.0f32; 4]; n];
    let mut painted: Vec<(&TileKey, &Option<Box<TilePixels>>)> = before.iter().collect();
    painted.sort_unstable_by_key(|(k, _)| **k);
    let parts: Vec<Vec<(usize, f32, [f32; 4])>> = painted
        .par_iter()
        .map(|(key, old)| {
            let (old, now) = (old.as_deref(), tile_now(key));
            // (the cells this tile covers: a little window of the grid)
            let (ox, oy) = (key.0 as i64 * ts - x0, key.1 as i64 * ts - y0);
            let (cx0, cy0) = (ox as usize / cell, oy as usize / cell);
            let span = TILE_SIZE / cell + 2;
            let mut local = vec![(0.0f32, [0.0f32; 4]); span * span];
            let mut any = false;
            for py in 0..TILE_SIZE {
                for px in 0..TILE_SIZE {
                    let d = delta(px_of(&old, px, py), px_of(&now, px, py));
                    let c = cover(&d);
                    if c == 0.0 {
                        continue;
                    }
                    any = true;
                    let (x, y) = (ox as usize + px, oy as usize + py);
                    let li = (y / cell - cy0) * span + (x / cell - cx0);
                    local[li].0 += c;
                    for (v, dv) in local[li].1.iter_mut().zip(d) {
                        *v += dv;
                    }
                }
            }
            if !any {
                return Vec::new();
            }
            local
                .into_iter()
                .enumerate()
                .filter(|(_, (c, _))| *c != 0.0)
                .map(|(li, (c, d))| {
                    let (lx, ly) = (li % span, li / span);
                    ((cy0 + ly) * g.w + cx0 + lx, c, d)
                })
                .collect()
        })
        .collect();
    for (i, c, d) in parts.into_iter().flatten() {
        cov[i] += c;
        for (v, dv) in chg[i].iter_mut().zip(d) {
            *v += dv;
        }
    }
    let per = 1.0 / (cell * cell) as f32;
    for i in 0..n {
        cov[i] *= per;
        for v in chg[i].iter_mut() {
            *v *= per;
        }
    }
    let mut around = cov.clone();
    blur(&mut around, g.w, g.h, edge_w / cell as f32);

    // the paint that bleeds: the settled change, spread out
    let bleeds = bleed_w >= 1.0 && w.bleed > 0.0;
    let mut spread: [Vec<f32>; 4] = Default::default();
    let mut spread_cov = Vec::new();
    if bleeds {
        // (the four channels spread at once)
        spread.par_iter_mut().enumerate().for_each(|(k, out)| {
            *out = (0..n)
                .map(|i| {
                    let (cx, cy) = ((i % g.w) as i64, (i / g.w) as i64);
                    let (x, y) = (x0 + cx * cell as i64, y0 + cy * cell as i64);
                    chg[i][k] * keep(&w, cov[i], around[i], x, y)
                })
                .collect();
            blur(out, g.w, g.h, bleed_w / cell as f32);
        });
        spread_cov = (0..n)
            .map(|i| (0..4).fold(0.0f32, |m, k| m.max(spread[k][i].abs())) / FULL)
            .collect();
    }
    let bloom_cell = (radius * 0.9).max(6.0);
    let peak = cov.iter().fold(0.0f32, |m, v| m.max(*v));

    // every pixel the stroke changed (and, bleeding, the ones around it): settled
    let mut keys: Vec<TileKey> = before.keys().copied().collect();
    if bleeds {
        // the tiles around the painted ones, as far as the bleed reaches, where some
        // of it got to
        let m = ((margin + ts - 1) / ts) as i32;
        let mut near = std::collections::HashSet::new();
        for &(tx, ty) in before.keys() {
            for dy in -m..=m {
                for dx in -m..=m {
                    let k = (tx + dx, ty + dy);
                    if !before.contains_key(&k) {
                        near.insert(k);
                    }
                }
            }
        }
        let reached = |k: &TileKey| {
            let cx0 = ((k.0 as i64 * ts - x0).max(0) as usize / cell).min(g.w - 1);
            let cy0 = ((k.1 as i64 * ts - y0).max(0) as usize / cell).min(g.h - 1);
            let cx1 = (((k.0 as i64 + 1) * ts - x0).max(0) as usize / cell).min(g.w - 1);
            let cy1 = (((k.1 as i64 + 1) * ts - y0).max(0) as usize / cell).min(g.h - 1);
            (cy0..=cy1)
                .any(|cy| (cx0..=cx1).any(|cx| spread_cov[cy * g.w + cx] * 2.0 > peak * 0.06))
        };
        keys.extend(near.into_iter().filter(reached));
    }
    // the grids are read row by row: per tile its columns' cells and weights once, per
    // pixel row each grid's row blended once, so a pixel costs a lerp a grid (the tiles
    // on every core, each with its own rows)
    let fields: Vec<&[f32]> = if bleeds {
        vec![
            &around,
            &spread_cov,
            &spread[0],
            &spread[1],
            &spread[2],
            &spread[3],
        ]
    } else {
        vec![&around]
    };
    let cell_of = |v: i64, origin: i64, n: usize| {
        let gv = ((v - origin) as f32 + 0.5) / cell as f32 - 0.5;
        let f = gv.floor();
        let i0 = (f as i64).clamp(0, n as i64 - 1) as usize;
        let i1 = (f as i64 + 1).clamp(0, n as i64 - 1) as usize;
        (i0, i1, gv - f)
    };
    let out: Vec<(TileKey, Box<TilePixels>)> = keys
        .par_iter()
        .filter_map(|&key| {
            let mut cols = [(0usize, 0usize, 0.0f32); TILE_SIZE];
            let mut rows: Vec<Vec<f32>> = vec![Vec::new(); fields.len()];
            let old = before.get(&key);
            let painted = old.is_some();
            let now = tile_now(&key);
            let old = match old {
                Some(o) => o.as_deref(),
                None => now,
            };
            let mut tile: Box<TilePixels> =
                Box::new(now.copied().unwrap_or([[[0; 4]; TILE_SIZE]; TILE_SIZE]));
            let mut changed = false;
            let (tx0, ty0) = (key.0 as i64 * ts, key.1 as i64 * ts);
            for (px, c) in cols.iter_mut().enumerate() {
                *c = cell_of(tx0 + px as i64, x0, g.w);
            }
            let cmin = cols[0].0;
            let span = cols[TILE_SIZE - 1].1 - cmin + 1;
            for py in 0..TILE_SIZE {
                let y = ty0 + py as i64;
                if y < y0 || y >= y1 {
                    continue;
                }
                let (j0, j1, ty) = cell_of(y, y0, g.h);
                for (f, row) in fields.iter().zip(rows.iter_mut()) {
                    row.clear();
                    row.extend(
                        (cmin..cmin + span)
                            .map(|i| f[j0 * g.w + i] * (1.0 - ty) + f[j1 * g.w + i] * ty),
                    );
                }
                let at = |r: usize, px: usize| {
                    let (i0, i1, t) = cols[px];
                    let row = &rows[r];
                    row[i0 - cmin] * (1.0 - t) + row[i1 - cmin] * t
                };
                for px in 0..TILE_SIZE {
                    let x = tx0 + px as i64;
                    if x < x0 || x >= x1 {
                        continue;
                    }
                    let b = px_of(&old, px, py);
                    let d = if painted {
                        delta(b, px_of(&now, px, py))
                    } else {
                        [0.0; 4]
                    };
                    let c = cover(&d);
                    let mut o = [0.0f32; 4];
                    if c > 0.0 {
                        let f = keep(&w, c, at(0, px), x, y);
                        o = d.map(|v| v * f);
                    }
                    if bleeds {
                        let sc = at(1, px);
                        // (the outline is never under 0.055 of the peak: nothing to do below)
                        if sc > peak * 0.05 && peak > 0.0 {
                            // how much of the stroke's paint has crept this far; the bloom
                            // ends, unevenly, where that drops under its outline
                            let q = sc / peak;
                            let k = 32.0 / bloom_cell;
                            let n = sample256(blooms(), x as f32 * k, y as f32 * k);
                            let outline = 0.08 + 0.3 * n * (1.0 - 0.6 * w.bleed);
                            let inside = smooth(outline - 0.025, outline + 0.025, q);
                            if inside > 0.0 {
                                // a flat, paler wash, darker along its own edge
                                let rim = 1.0 + 0.8 * (1.0 - smooth(outline, outline + 0.12, q));
                                let level = peak * (0.3 + 0.25 * w.bleed) * rim;
                                // (where the stroke's own paint is stronger, it stays: the
                                // two join without a seam)
                                let k = inside * (1.0 - smooth(0.8, 1.0, cover(&o) / level));
                                for (ch, v) in o.iter_mut().enumerate() {
                                    let t = at(2 + ch, px) * level / sc;
                                    *v += (t - *v) * k;
                                }
                            }
                        }
                    }
                    if c == 0.0 && o.iter().all(|v| v.abs() < 0.5) {
                        continue;
                    }
                    let a = (b[3] as f32 + o[3]).round().clamp(0.0, FULL);
                    let mut p = [0u16; 4];
                    for ch in 0..3 {
                        p[ch] = (b[ch] as f32 + o[ch]).round().clamp(0.0, a) as u16;
                    }
                    p[3] = a as u16;
                    if tile[py][px] != p {
                        tile[py][px] = p;
                        changed = true;
                    }
                }
            }
            changed.then_some((key, tile))
        })
        .collect();
    for (key, tile) in out {
        let t = s.tile_request_start(key.0, key.1);
        *t = *tile;
        s.tile_request_end(key.0, key.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_to_settle_is_no_wash() {
        assert!(Wash::new(0.0, 0.0, 0.0).is_none());
        assert!(Wash::new(f32::NAN, 0.0, 0.0).is_none());
        let w = Wash::new(2.0, 0.5, -1.0).unwrap();
        assert_eq!((w.edge, w.bleed, w.granulation), (1.0, 0.5, 0.0));
    }

    #[test]
    fn blur_spreads_and_keeps_the_total_inside() {
        let (w, h) = (21, 21);
        let mut b = vec![0.0; w * h];
        b[10 * w + 10] = 1.0;
        blur(&mut b, w, h, 2.0);
        let sum: f32 = b.iter().sum();
        assert!((sum - 1.0).abs() < 1e-3, "{sum}");
        assert!(b[10 * w + 10] < 0.2 && b[10 * w + 12] > 0.0);
    }

    #[test]
    fn rim_keeps_more_than_the_middle() {
        let w = Wash::new(0.6, 0.0, 0.0).unwrap();
        // deep inside, the coverage around equals the pixel's own; at the rim, half
        let middle = keep(&w, 1.0, 1.0, 0, 0);
        let rim = keep(&w, 1.0, 0.5, 0, 0);
        assert!((middle - 0.4).abs() < 1e-4, "{middle}");
        assert!((rim - 1.0).abs() < 1e-4, "{rim}");
    }

    #[test]
    fn noise_tables_repeat_without_seams() {
        let t = blooms();
        // the table's last column runs on into its first
        let edge: f32 = (0..256)
            .map(|y| (t[y * 256 + 255] - t[y * 256]).abs())
            .sum::<f32>()
            / 256.0;
        let inner: f32 = (0..256)
            .map(|y| (t[y * 256 + 128] - t[y * 256 + 127]).abs())
            .sum::<f32>()
            / 256.0;
        assert!(edge < inner * 3.0 + 0.01, "seam {edge} vs {inner}");
        assert!(grains().iter().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(sample256(t, 3.0, 4.0), sample256(t, 259.0, 260.0));
    }
}
