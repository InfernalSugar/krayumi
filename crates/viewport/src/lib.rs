//! An endless picture, drawn a screen at a time (S15-T14, the sketchbook's renderer).
//!
//! The normal canvas keeps one picture the size of the whole canvas. A sketchbook has no
//! size, so it can't: instead this keeps
//!
//! - the **drawn tiles** only (64 × 64, anywhere: negative places too), and
//! - a **pyramid** of smaller copies above them: level 1 is half size (each tile there
//!   stands for 2 × 2 tiles below), level 2 a quarter, and so on up to [`LEVELS`]. A change
//!   to a tile makes only the tiles above it again ([`Pyramid::update`]).
//!
//! A view (where its middle is, its zoom, the screen's size) is put together from the level
//! whose pixels are closest to the screen's ([`Pyramid::render`]): zoomed far out, a
//! handful of small tiles stand for hundreds of drawings, so panning and zooming cost about
//! the same whatever is drawn and however far apart.
//!
//! Nothing here knows about layers, brushes or files: the app flattens its layers into the
//! tiles it gives ([`over`]), and saves what it likes. The normal canvas could use the same
//! renderer later.

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;

/// A tile's side (px), as the paint engine's.
pub const TILE: usize = 64;
const TILE_BYTES: usize = TILE * TILE * 4;
/// Levels above the drawn tiles: the top one's pixel stands for 2⁷ = 128 drawn pixels;
/// 1 % zoom (100 drawn pixels a screen pixel) uses level 6, so one more is headroom.
pub const LEVELS: usize = 7;
/// The zoom's range (0.01 = 1 %, 64 = 6400 %).
pub const ZOOM_MIN: f32 = 0.01;
pub const ZOOM_MAX: f32 = 64.0;

/// A tile's place: (column, row) at its level.
pub type Key = (i32, i32);
/// A tile's pixels: premultiplied RGBA8, row by row.
type Px = Box<[u8; TILE_BYTES]>;

/// What's on screen: where the view's middle is (document pixels), its zoom (screen
/// pixels per document pixel) and the screen's size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub cx: f64,
    pub cy: f64,
    pub zoom: f32,
    pub w: u32,
    pub h: u32,
}

impl View {
    /// The document point under screen point (x, y).
    pub fn to_doc(&self, x: f32, y: f32) -> (f64, f64) {
        let z = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX) as f64;
        (
            self.cx + (x as f64 - self.w as f64 / 2.0) / z,
            self.cy + (y as f64 - self.h as f64 / 2.0) / z,
        )
    }

    /// Where document point (x, y) shows on screen.
    pub fn to_screen(&self, x: f64, y: f64) -> (f32, f32) {
        let z = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX) as f64;
        (
            ((x - self.cx) * z + self.w as f64 / 2.0) as f32,
            ((y - self.cy) * z + self.h as f64 / 2.0) as f32,
        )
    }

    /// Zoomed by `k` about screen point (x, y) (it stays over the same document point),
    /// within [`ZOOM_MIN`]–[`ZOOM_MAX`].
    pub fn zoomed_at(&self, k: f32, x: f32, y: f32) -> View {
        let before = self.to_doc(x, y);
        let mut v = *self;
        v.zoom = (self.zoom.clamp(ZOOM_MIN, ZOOM_MAX) * k).clamp(ZOOM_MIN, ZOOM_MAX);
        let after = v.to_doc(x, y);
        v.cx += before.0 - after.0;
        v.cy += before.1 - after.1;
        v
    }

    /// Moved by a drag of (dx, dy) screen pixels.
    pub fn panned(&self, dx: f32, dy: f32) -> View {
        let z = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX) as f64;
        View {
            cx: self.cx - dx as f64 / z,
            cy: self.cy - dy as f64 / z,
            ..*self
        }
    }

    /// A view of `w` × `h` showing the document box `b` (x0, y0, x1, y1) whole, with a
    /// margin.
    pub fn fitting(b: (f64, f64, f64, f64), w: u32, h: u32) -> View {
        let (bw, bh) = ((b.2 - b.0).max(1.0), (b.3 - b.1).max(1.0));
        let zoom = ((w as f64 / bw).min(h as f64 / bh) * 0.9) as f32;
        View {
            cx: (b.0 + b.2) / 2.0,
            cy: (b.1 + b.3) / 2.0,
            zoom: zoom.clamp(ZOOM_MIN, ZOOM_MAX),
            w,
            h,
        }
    }

    /// The pyramid level whose pixels are closest to this zoom's screen pixels (one level
    /// pixel is 2^level document pixels).
    pub fn level(&self) -> usize {
        let per_screen_px = 1.0 / self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        (per_screen_px.log2().floor().max(0.0) as usize).min(LEVELS)
    }
}

/// The drawn tiles and their smaller copies.
pub struct Pyramid {
    /// level 0: the drawn tiles; level n: the copies at 1/2ⁿ
    levels: Vec<HashMap<Key, Px>>,
    /// tiles above a change, still to make again (by level, from 1)
    stale: Vec<HashSet<Key>>,
    /// the drawn tiles' box (columns, rows), when known
    extent: Option<(i32, i32, i32, i32)>,
    extent_known: bool,
}

impl std::fmt::Debug for Pyramid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pyramid")
            .field("drawn", &self.drawn())
            .field("bytes", &self.bytes())
            .finish()
    }
}

fn empty() -> Px {
    Box::new([0u8; TILE_BYTES])
}

/// The tile above `k` (one level up).
fn parent(k: Key) -> Key {
    (k.0.div_euclid(2), k.1.div_euclid(2))
}

impl Default for Pyramid {
    fn default() -> Pyramid {
        Pyramid::new()
    }
}

impl Pyramid {
    pub fn new() -> Pyramid {
        Pyramid {
            levels: (0..=LEVELS).map(|_| HashMap::new()).collect(),
            stale: (0..=LEVELS).map(|_| HashSet::new()).collect(),
            extent: None,
            extent_known: true,
        }
    }

    /// How many tiles are drawn (level 0).
    pub fn drawn(&self) -> usize {
        self.levels.first().map_or(0, HashMap::len)
    }

    /// Bytes the pixels take, every level.
    pub fn bytes(&self) -> usize {
        self.levels.iter().map(|l| l.len() * TILE_BYTES).sum()
    }

    /// The drawn tiles' places.
    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.levels
            .first()
            .into_iter()
            .flat_map(|l| l.keys().copied())
    }

    /// A drawn tile's pixels, as straight RGBA8 (None: nothing drawn there). They're kept
    /// premultiplied, so nearly see-through pixels come back close, not exact: the app
    /// keeps its own pixels for saving.
    pub fn tile(&self, k: Key) -> Option<Vec<u8>> {
        self.levels.first()?.get(&k).map(|p| unpremultiply(&p[..]))
    }

    /// The tile at `k` drawn as `rgba` (straight RGBA8, [`TILE`] × [`TILE`]), or nothing
    /// (None, or every pixel see-through: then it takes no room at all). The levels above
    /// it are made again at the next [`Pyramid::update`].
    pub fn set_tile(&mut self, k: Key, rgba: Option<&[u8]>) {
        // (a buffer of the wrong size is refused, never taken as "nothing")
        if rgba.is_some_and(|p| p.len() < TILE_BYTES) {
            debug_assert!(false, "a tile is {TILE_BYTES} bytes");
            return;
        }
        let px = rgba.filter(|p| p.chunks(4).any(|q| q[3] > 0));
        match px {
            Some(p) => {
                let mut t = empty();
                premultiply(&p[..TILE_BYTES], &mut t[..]);
                self.levels[0].insert(k, t);
                if self.extent_known {
                    self.extent = Some(match self.extent {
                        None => (k.0, k.1, k.0, k.1),
                        Some(e) => (e.0.min(k.0), e.1.min(k.1), e.2.max(k.0), e.3.max(k.1)),
                    });
                }
            }
            None => {
                if self.levels[0].remove(&k).is_some() {
                    // (it may have been at the edge: found again when asked)
                    self.extent_known = false;
                }
            }
        }
        self.stale[1].insert(parent(k));
    }

    /// Everything drawn goes.
    pub fn clear(&mut self) {
        *self = Pyramid::new();
    }

    /// Makes again every tile above a change, level by level (each from the four below).
    pub fn update(&mut self) {
        for l in 1..=LEVELS {
            let keys: Vec<Key> = self.stale[l].drain().collect();
            if keys.is_empty() {
                continue;
            }
            let below = &self.levels[l - 1];
            let made: Vec<(Key, Option<Px>)> =
                keys.par_iter().map(|&k| (k, shrink(below, k))).collect();
            for (k, t) in made {
                match t {
                    Some(t) => {
                        self.levels[l].insert(k, t);
                    }
                    None => {
                        self.levels[l].remove(&k);
                    }
                }
                if l < LEVELS {
                    self.stale[l + 1].insert(parent(k));
                }
            }
        }
    }

    /// Whether some levels wait for [`Pyramid::update`].
    pub fn is_stale(&self) -> bool {
        self.stale.iter().any(|s| !s.is_empty())
    }

    /// The box everything drawn fits in (document pixels: x0, y0, x1, y1), if anything is.
    pub fn bounds(&mut self) -> Option<(f64, f64, f64, f64)> {
        if !self.extent_known {
            self.extent = self.keys().fold(None, |e, k| {
                Some(match e {
                    None => (k.0, k.1, k.0, k.1),
                    Some(e) => (e.0.min(k.0), e.1.min(k.1), e.2.max(k.0), e.3.max(k.1)),
                })
            });
            self.extent_known = true;
        }
        let t = TILE as f64;
        self.extent.map(|e| {
            (
                e.0 as f64 * t,
                e.1 as f64 * t,
                (e.2 as f64 + 1.0) * t,
                (e.3 as f64 + 1.0) * t,
            )
        })
    }

    /// The view put together into `out` (straight RGBA8, `view.w` × `view.h`, opaque): the
    /// paper (`paper`, RGB) under the level that fits the zoom. Call [`Pyramid::update`]
    /// first for changes to show zoomed out.
    pub fn render(&self, view: &View, paper: [u8; 3], out: &mut [u8]) {
        let (w, h) = (view.w as usize, view.h as usize);
        if out.len() < w * h * 4 || w == 0 || h == 0 || self.levels.is_empty() {
            return;
        }
        let lv = view.level();
        let tiles = &self.levels[lv];
        let scale = (1u64 << lv) as f64;
        let z = view.zoom.clamp(ZOOM_MIN, ZOOM_MAX) as f64;
        // a screen pixel's step in level pixels, and where the left edge falls
        let step = 1.0 / (z * scale);
        let x0 = (view.cx - w as f64 / 2.0 / z) / scale;
        let y0 = (view.cy - h as f64 / 2.0 / z) / scale;
        out[..w * h * 4]
            .par_chunks_mut(w * 4)
            .enumerate()
            .for_each(|(sy, row)| {
                let ly = y0 + (sy as f64 + 0.5) * step;
                let ty = (ly / TILE as f64).floor() as i32;
                let py = (ly - ty as f64 * TILE as f64).clamp(0.0, (TILE - 1) as f64) as usize;
                let mut held: Option<(i32, Option<&Px>)> = None;
                for sx in 0..w {
                    let lx = x0 + (sx as f64 + 0.5) * step;
                    let tx = (lx / TILE as f64).floor() as i32;
                    let t = match held {
                        Some((k, t)) if k == tx => t,
                        _ => {
                            let t = tiles.get(&(tx, ty));
                            held = Some((tx, t));
                            t
                        }
                    };
                    let o = sx * 4;
                    match t {
                        None => {
                            row[o..o + 3].copy_from_slice(&paper);
                        }
                        Some(t) => {
                            let px = (lx - tx as f64 * TILE as f64).clamp(0.0, (TILE - 1) as f64)
                                as usize;
                            let i = (py * TILE + px) * 4;
                            let a = t[i + 3] as u32;
                            for c in 0..3 {
                                row[o + c] = (t[i + c] as u32 + paper[c] as u32 * (255 - a) / 255)
                                    .min(255) as u8;
                            }
                        }
                    }
                    row[o + 3] = 255;
                }
            });
    }
}

/// A tile one level up from the four below it (2 × 2 average of premultiplied pixels).
fn shrink(below: &HashMap<Key, Px>, k: Key) -> Option<Px> {
    let kids = [
        (0usize, 0usize, below.get(&(k.0 * 2, k.1 * 2))),
        (1, 0, below.get(&(k.0 * 2 + 1, k.1 * 2))),
        (0, 1, below.get(&(k.0 * 2, k.1 * 2 + 1))),
        (1, 1, below.get(&(k.0 * 2 + 1, k.1 * 2 + 1))),
    ];
    if kids.iter().all(|c| c.2.is_none()) {
        return None;
    }
    let mut out = empty();
    let half = TILE / 2;
    for (qx, qy, kid) in kids {
        let Some(src) = kid else { continue };
        for y in 0..half {
            for x in 0..half {
                let o = ((qy * half + y) * TILE + qx * half + x) * 4;
                for c in 0..4 {
                    let s = |dx: usize, dy: usize| {
                        src[((2 * y + dy) * TILE + 2 * x + dx) * 4 + c] as u32
                    };
                    out[o + c] = ((s(0, 0) + s(1, 0) + s(0, 1) + s(1, 1) + 2) / 4) as u8;
                }
            }
        }
    }
    Some(out)
}

fn premultiply(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks(4).zip(dst.chunks_mut(4)) {
        let a = s[3] as u32;
        for c in 0..3 {
            d[c] = ((s[c] as u32 * a + 127) / 255) as u8;
        }
        d[3] = s[3];
    }
}

fn unpremultiply(src: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; src.len()];
    for (p, o) in src.chunks(4).zip(out.chunks_mut(4)) {
        let a = p[3] as u32;
        if a == 0 {
            continue;
        }
        for c in 0..3 {
            o[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
        o[3] = p[3];
    }
    out
}

/// `src` (straight RGBA8) laid over `dst` (straight RGBA8, the same size) at `opacity`
/// (0–1), the normal way: the app flattens its layers into a tile with this.
pub fn over(dst: &mut [u8], src: &[u8], opacity: f32) {
    let k = opacity.clamp(0.0, 1.0);
    for (d, s) in dst.chunks_mut(4).zip(src.chunks(4)) {
        let sa = s[3] as f32 / 255.0 * k;
        if sa <= 0.0 {
            continue;
        }
        let da = d[3] as f32 / 255.0;
        let oa = sa + da * (1.0 - sa);
        for c in 0..3 {
            let v = (s[c] as f32 * sa + d[c] as f32 * da * (1.0 - sa)) / oa.max(1e-6);
            d[c] = v.round().clamp(0.0, 255.0) as u8;
        }
        d[3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

#[cfg(test)]
mod tests;
