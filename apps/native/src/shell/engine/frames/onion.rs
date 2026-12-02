//! The onion skin's picture: the drawings before and after, tinted, laid over each other on
//! transparency, and the canvas's picture with it multiplied underneath.
//!
//! Made tile by tile (only where those drawings have paint) on every core, from drawings
//! unpacked once and kept until they change, so going to another frame costs little.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use brush::Painter;
use rayon::prelude::*;

const TILE: usize = 64;
type Key = (i32, i32);
/// A drawing's painted tiles, straight-alpha RGBA8, 64 × 64 each.
type Tiles = Arc<HashMap<Key, Box<[u8]>>>;

/// Shift & trace (the current app's): how far the onion skin's drawings before and after
/// are moved (x, y canvas px) and turned (degrees, about the canvas's middle), only how they
/// show, to line a drawing up with its neighbours; which side the controls move; and the
/// frame it's for (another frame: back where they belong).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shift {
    pub before: [f32; 3],
    pub after: [f32; 3],
    pub after_side: bool,
    pub at: (u32, usize, usize),
    /// its card shows (over the canvas), and where a drag on its pad last was
    pub open: bool,
    pub drag: Option<(f32, f32)>,
}

impl Shift {
    pub fn on(&self) -> bool {
        self.before != [0.0; 3] || self.after != [0.0; 3]
    }

    /// The side the controls move.
    pub fn side(&mut self) -> &mut [f32; 3] {
        if self.after_side {
            &mut self.after
        } else {
            &mut self.before
        }
    }

    /// Moved (x, y) and turned (degrees) a step: big ones with Shift (the current app's
    /// nudges: 2 px, or 20; 1°, or 10°).
    pub fn nudge(&mut self, dx: f32, dy: f32, dr: f32, big: bool) {
        let k = if big { 10.0 } else { 1.0 };
        let s = self.side();
        s[0] += dx * k * 2.0;
        s[1] += dy * k * 2.0;
        s[2] += dr * k;
    }

    pub fn put_back(&mut self) {
        self.before = [0.0; 3];
        self.after = [0.0; 3];
    }
}

/// Each onion entry's shift ((drawing, colour, opacity) triples): the before colour's
/// drawings move with the before side, the after colour's with the after side, the rest
/// (pinned frames, the stage light table) stay.
pub fn shifts_of(s: &crate::state::State, entries: &[u32]) -> Vec<[f32; 3]> {
    use crate::settings::Onion as O;
    let o = &s.settings.onion;
    let before = O::rgb(&o.before_colour, super::ONION_BEFORE);
    let after = O::rgb(&o.after_colour, super::ONION_AFTER);
    entries
        .chunks(3)
        .map(|e| {
            if e[1] == before {
                s.shift.before
            } else if e[1] == after {
                s.shift.after
            } else {
                [0.0; 3]
            }
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct Onion {
    /// drawings unpacked, by id
    cache: HashMap<u32, Tiles>,
    /// the onion skin (straight RGBA8, document size)
    pub px: Vec<u8>,
    /// the tiles it has paint in
    touched: Vec<Key>,
}

/// An entry's tint (sRGB 0–1) from its colour (0xRRGGBB), or −1s for the drawing's own
/// colours ([`super::OWN_COLOURS`]).
pub fn tint_of(c: u32) -> [f32; 3] {
    if c & super::OWN_COLOURS != 0 {
        return [-1.0; 3];
    }
    [
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
    ]
}

/// The tint, or for the drawing's own colours (a negative tint) the pixel's `rgb`.
fn own_or(tint: [f32; 3], rgb: &[u8]) -> [f32; 3] {
    if tint[0] >= 0.0 {
        return tint;
    }
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
    ]
}

fn unpack(packed: &[u8]) -> HashMap<Key, Box<[u8]>> {
    let count = packed
        .get(..4)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) as usize;
    let bytes = TILE * TILE * 4;
    let mut out = HashMap::with_capacity(count);
    for k in 0..count {
        let at = 4 + k * (8 + bytes);
        let Some(head) = packed.get(at..at + 8) else {
            break;
        };
        let tx = i32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let ty = i32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        if let Some(px) = packed.get(at + 8..at + 8 + bytes) {
            out.insert((tx, ty), px.into());
        }
    }
    out
}

impl Onion {
    /// A drawing changed: unpack it again when it's next needed.
    pub fn forget(&mut self, drawing: u32) {
        self.cache.remove(&drawing);
    }

    fn tiles(&mut self, p: &Painter, drawing: u32) -> Tiles {
        self.cache
            .entry(drawing)
            .or_insert_with(|| Arc::new(unpack(&p.drawing_tiles_packed(drawing))))
            .clone()
    }

    /// As [`Onion::build`], each entry moved and turned as `shifts` say (shift & trace): the
    /// whole canvas made again, each pixel from where it came from (the nearest).
    pub fn build_shifted(
        &mut self,
        p: &Painter,
        entries: &[u32],
        shifts: &[[f32; 3]],
    ) -> Option<[u32; 4]> {
        if shifts.iter().all(|s| *s == [0.0; 3]) {
            return self.build(p, entries);
        }
        let (w, h) = (p.width() as usize, p.height() as usize);
        self.px = vec![0; w * h * 4];
        let layers: Vec<(Tiles, [f32; 3], f32, [f32; 4])> = entries
            .as_chunks::<3>()
            .0
            .iter()
            .zip(shifts.iter().chain(std::iter::repeat(&[0.0; 3])))
            .map(|(&[d, c, o], sh)| {
                let tint = tint_of(c);
                let r = sh[2].to_radians();
                (
                    self.tiles(p, d),
                    tint,
                    o.min(255) as f32 / 255.0,
                    [sh[0], sh[1], r.cos(), r.sin()],
                )
            })
            .collect();
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        self.px
            .par_chunks_mut(w * 4)
            .enumerate()
            .for_each(|(y, row)| {
                for x in 0..w {
                    let (mut rgb, mut alpha) = ([0f32; 3], 0f32);
                    for (tiles, tint, op, [dx, dy, co, si]) in &layers {
                        let qx = x as f32 + 0.5 - cx - dx;
                        let qy = y as f32 + 0.5 - cy - dy;
                        let sx = co * qx + si * qy + cx;
                        let sy = -si * qx + co * qy + cy;
                        if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 {
                            continue;
                        }
                        let (ix, iy) = (sx as usize, sy as usize);
                        let k = ((ix / TILE) as i32, (iy / TILE) as i32);
                        let Some(src) = tiles.get(&k) else { continue };
                        let sa = src[((iy % TILE) * TILE + ix % TILE) * 4 + 3];
                        if sa == 0 {
                            continue;
                        }
                        let a = sa as f32 / 255.0 * op;
                        let keep = alpha * (1.0 - a);
                        let out = a + keep;
                        let at = ((iy % TILE) * TILE + ix % TILE) * 4;
                        let tint = own_or(*tint, &src[at..at + 3]);
                        for c in 0..3 {
                            rgb[c] = (tint[c] * a + rgb[c] * keep) / out.max(1e-6);
                        }
                        alpha = out;
                    }
                    if alpha > 0.0 {
                        for c in 0..3 {
                            row[x * 4 + c] = (rgb[c] * 255.0).round() as u8;
                        }
                        row[x * 4 + 3] = (alpha * 255.0).round() as u8;
                    }
                }
            });
        // (every tile: the next build clears them all)
        let tx = w.div_ceil(TILE) as i32;
        let ty = h.div_ceil(TILE) as i32;
        self.touched = (0..ty).flat_map(|y| (0..tx).map(move |x| (x, y))).collect();
        Some([0, 0, w as u32, h as u32])
    }

    /// The onion skin for `entries` ((drawing, colour 0xRRGGBB, opacity 0–255) triples,
    /// farthest first, each laid over the ones before). Returns where it changed (x, y, w,
    /// h), if anywhere.
    pub fn build(&mut self, p: &Painter, entries: &[u32]) -> Option<[u32; 4]> {
        let (w, h) = (p.width() as usize, p.height() as usize);
        if self.px.len() != w * h * 4 {
            self.px = vec![0; w * h * 4];
            self.touched.clear();
        }
        // the last one's tiles go
        for &(tx, ty) in &self.touched {
            for_rows(w, h, tx, ty, |row, x0, x1| {
                self.px[(row * w + x0) * 4..(row * w + x1) * 4].fill(0);
            });
        }
        let layers: Vec<(Tiles, [f32; 3], f32)> = entries
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&[d, c, o]| {
                let tint = tint_of(c);
                (self.tiles(p, d), tint, o.min(255) as f32 / 255.0)
            })
            .collect();
        let keys: Vec<Key> = layers
            .iter()
            .flat_map(|(t, ..)| t.keys().copied())
            .collect::<HashSet<Key>>()
            .into_iter()
            .filter(|&(tx, ty)| {
                tx >= 0 && ty >= 0 && (tx as usize) * TILE < w && (ty as usize) * TILE < h
            })
            .collect();
        let done: Vec<(Key, Vec<u8>)> = keys
            .par_iter()
            .map(|&k| {
                let mut rgb = vec![[0f32; 3]; TILE * TILE];
                let mut alpha = vec![0f32; TILE * TILE];
                for (tiles, tint, op) in &layers {
                    let Some(src) = tiles.get(&k) else { continue };
                    for i in 0..TILE * TILE {
                        let sa = src[i * 4 + 3];
                        if sa == 0 {
                            continue;
                        }
                        let a = sa as f32 / 255.0 * op;
                        let keep = alpha[i] * (1.0 - a);
                        let out = a + keep;
                        let tint = own_or(*tint, &src[i * 4..i * 4 + 3]);
                        for c in 0..3 {
                            rgb[i][c] = (tint[c] * a + rgb[i][c] * keep) / out.max(1e-6);
                        }
                        alpha[i] = out;
                    }
                }
                let mut px = vec![0u8; TILE * TILE * 4];
                for i in 0..TILE * TILE {
                    if alpha[i] > 0.0 {
                        for c in 0..3 {
                            px[i * 4 + c] = (rgb[i][c] * 255.0).round() as u8;
                        }
                        px[i * 4 + 3] = (alpha[i] * 255.0).round() as u8;
                    }
                }
                (k, px)
            })
            .collect();
        for ((tx, ty), px) in &done {
            for_rows(w, h, *tx, *ty, |row, x0, x1| {
                let r = row - *ty as usize * TILE;
                let n = x1 - x0;
                self.px[(row * w + x0) * 4..(row * w + x1) * 4]
                    .copy_from_slice(&px[r * TILE * 4..(r * TILE + n) * 4]);
            });
        }
        let before = std::mem::replace(&mut self.touched, keys);
        bounds(before.iter().chain(&self.touched), w, h)
    }
}

/// The rectangle around these tiles, clipped to the canvas.
fn bounds<'a>(keys: impl Iterator<Item = &'a Key>, w: usize, h: usize) -> Option<[u32; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for &(tx, ty) in keys {
        let (x, y) = (tx.max(0) as usize * TILE, ty.max(0) as usize * TILE);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max((x + TILE).min(w));
        y1 = y1.max((y + TILE).min(h));
    }
    (x0 < x1 && y0 < y1).then(|| [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
}

/// The rectangle around two.
pub fn union(a: Option<[u32; 4]>, b: Option<[u32; 4]>) -> Option<[u32; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (x0, y0) = (a[0].min(b[0]), a[1].min(b[1]));
            let (x1, y1) = (
                (a[0] + a[2]).max(b[0] + b[2]),
                (a[1] + a[3]).max(b[1] + b[3]),
            );
            Some([x0, y0, x1 - x0, y1 - y0])
        }
        (a, None) => a,
        (None, b) => b,
    }
}

/// Each canvas row of tile (tx, ty): (row, first x, end x), clipped to the canvas.
fn for_rows(w: usize, h: usize, tx: i32, ty: i32, mut f: impl FnMut(usize, usize, usize)) {
    let (x0, y0) = (tx as usize * TILE, ty as usize * TILE);
    let x1 = (x0 + TILE).min(w);
    for row in y0..(y0 + TILE).min(h) {
        f(row, x0, x1);
    }
}

/// `out` = the picture with the onion skin multiplied under it, in `r` (rows on every core).
pub fn compose(out: &mut [u8], pic: &[u8], onion: &[u8], w: u32, r: [u32; 4]) {
    let [x, y, rw, rh] = r;
    let stride = (w * 4) as usize;
    let (a, b) = ((x * 4) as usize, ((x + rw) * 4) as usize);
    let rows = (y as usize)..(y + rh) as usize;
    out[rows.start * stride..rows.end * stride]
        .par_chunks_mut(stride)
        .zip(pic[rows.start * stride..rows.end * stride].par_chunks(stride))
        .zip(onion[rows.start * stride..rows.end * stride].par_chunks(stride))
        .for_each(|((o, p), n)| {
            for ((o, p), n) in o[a..b]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(p[a..b].as_chunks::<4>().0)
                .zip(n[a..b].as_chunks::<4>().0)
            {
                let k = n[3] as u32;
                if k == 0 {
                    *o = *p;
                    continue;
                }
                for c in 0..3 {
                    // p × (1 − k + k·tint), in 0–255 integers
                    let m = 255 * 255 - k * (255 - n[c] as u32);
                    o[c] = ((p[c] as u32 * m + 255 * 255 / 2) / (255 * 255)) as u8;
                }
                o[3] = 255;
            }
        });
}

#[cfg(test)]
mod own_colour_tests {
    use super::*;

    #[test]
    fn a_tint_or_the_drawings_own_colours() {
        assert_eq!(tint_of(0xFF8000), [1.0, 128.0 / 255.0, 0.0]);
        let own = tint_of(super::super::OWN_COLOURS);
        assert!(own[0] < 0.0);
        assert_eq!(own_or(own, &[255, 0, 51]), [1.0, 0.0, 0.2]);
        assert_eq!(own_or([0.5; 3], &[255, 0, 51]), [0.5; 3]);
    }

    #[test]
    fn the_onion_shows_a_drawing_in_its_own_colours_when_asked() {
        let mut p = Painter::new(128, 64);
        let l = p.active_layer();
        let d = p.new_drawing();
        assert!(p.show_drawings(&[l, d]));
        p.fill_mask(&vec![255u8; 128 * 64], [200, 30, 40], 1.0);
        p.flush();
        let mut o = Onion::default();
        o.build(&p, &[d, 0x0000FF, 255]).expect("built");
        let i = (10 * 128 + 10) * 4;
        assert_eq!(&o.px[i..i + 3], &[0, 0, 255], "tinted blue");
        o.build(&p, &[d, super::super::OWN_COLOURS, 255])
            .expect("built");
        let got = &o.px[i..i + 3];
        assert!(
            got[0].abs_diff(200) <= 1 && got[1].abs_diff(30) <= 1 && got[2].abs_diff(40) <= 1,
            "its own red: {got:?}"
        );
        // moved (shift & trace): the same
        let mut o = Onion::default();
        o.build_shifted(&p, &[d, super::super::OWN_COLOURS, 255], &[[1.0, 0.0, 0.0]])
            .expect("built");
        assert!(o.px[i].abs_diff(200) <= 1);
    }
}
