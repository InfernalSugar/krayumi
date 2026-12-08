//! The whole canvas mapped through an affine transform (S18-T44): Flip canvas (a mirror),
//! and Crop with a turned frame (a turn and a shift, maybe a scale). Every drawing (an
//! animation's other frames too, the ones kept here), every mask and the editable strokes'
//! bases go through it, as one undo step ("Canvas size", the same step a resize makes).

use std::collections::HashSet;

use hokusai::TILE_SIZE;
use hokusai::tile::empty_tile;

use crate::{Edit, Painter, TileKey, TileMap, lines};

/// Where each old canvas point goes: `x' = a·x + b·y + c`, `y' = d·x + e·y + f` (canvas px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasMap(pub [f64; 6]);

impl CanvasMap {
    /// Mirrored across the canvas, `w` × `h`: left to right (`h_flip`), else top to bottom.
    pub fn flip(w: u32, h: u32, h_flip: bool) -> CanvasMap {
        if h_flip {
            CanvasMap([-1.0, 0.0, w as f64, 0.0, 1.0, 0.0])
        } else {
            CanvasMap([1.0, 0.0, 0.0, 0.0, -1.0, h as f64])
        }
    }

    /// A frame centred at `c`, `angle` radians turned, `size` big, becoming the whole new
    /// canvas `to` (stretched to it when the sizes differ: a resample).
    pub fn crop(c: (f64, f64), size: (f64, f64), angle: f64, to: (u32, u32)) -> CanvasMap {
        let (sx, sy) = (to.0 as f64 / size.0, to.1 as f64 / size.1);
        let (cs, sn) = (angle.cos(), angle.sin());
        // (old point - c) turned back by `angle`, stretched, then from the new canvas's middle
        let (a, b) = (cs * sx, sn * sx);
        let (d, e) = (-sn * sy, cs * sy);
        let (mx, my) = (to.0 as f64 / 2.0, to.1 as f64 / 2.0);
        CanvasMap([a, b, mx - a * c.0 - b * c.1, d, e, my - d * c.0 - e * c.1])
    }

    pub fn point(&self, x: f64, y: f64) -> (f64, f64) {
        let m = self.0;
        (m[0] * x + m[1] * y + m[2], m[3] * x + m[4] * y + m[5])
    }

    pub fn inverse(&self) -> Option<CanvasMap> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * e - b * d;
        if det.abs() < 1e-12 {
            return None;
        }
        let (ia, ib, id, ie) = (e / det, -b / det, -d / det, a / det);
        Some(CanvasMap([
            ia,
            ib,
            -(ia * c + ib * f),
            id,
            ie,
            -(id * c + ie * f),
        ]))
    }

    /// Whether every pixel lands on a pixel (a mirror or a shift): no smoothing needed.
    pub fn exact(&self) -> bool {
        let m = self.0;
        let whole = |v: f64| (v - v.round()).abs() < 1e-9;
        m[..2]
            .iter()
            .chain(&m[3..5])
            .all(|v| whole(*v) && v.abs() <= 1.0)
            && whole(m[2])
            && whole(m[5])
    }

    /// How much it stretches lengths (on average): a stroke's width follows it.
    pub fn stretch(&self) -> f64 {
        let [a, b, _, d, e, _] = self.0;
        (a * e - b * d).abs().sqrt()
    }
}

/// The tiles of `t` through `m` onto a `w` × `h` canvas. Each new pixel's middle is taken
/// back through the inverse and read from the old pixels: the nearest one for an exact map,
/// else between the four nearest (premultiplied, so edges stay clean).
// (pixel loops index tiles by row and column, as the rest of the crate's)
#[allow(clippy::needless_range_loop)]
pub(crate) fn map_tiles(t: &TileMap, m: &CanvasMap, w: u32, h: u32) -> TileMap {
    let Some(inv) = m.inverse() else {
        return TileMap::new();
    };
    let exact = m.exact();
    let ts = TILE_SIZE as i64;
    let mut out = TileMap::new();
    for key in mapped_keys(t, m, w, h) {
        let (bx, by) = (key.0 as i64 * ts, key.1 as i64 * ts);
        let mut tile = empty_tile();
        let mut any = false;
        let read = |x: i64, y: i64| -> [u16; 4] {
            let (tx, ty) = (x.div_euclid(ts), y.div_euclid(ts));
            t.get(&(tx as i32, ty as i32)).map_or([0; 4], |s| {
                s[y.rem_euclid(ts) as usize][x.rem_euclid(ts) as usize]
            })
        };
        for py in 0..TILE_SIZE {
            let y = by + py as i64;
            if y >= h as i64 {
                break;
            }
            for px in 0..TILE_SIZE {
                let x = bx + px as i64;
                if x >= w as i64 {
                    break;
                }
                let (sx, sy) = inv.point(x as f64 + 0.5, y as f64 + 0.5);
                let p = if exact {
                    read(sx.floor() as i64, sy.floor() as i64)
                } else {
                    let (fx, fy) = (sx - 0.5, sy - 0.5);
                    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
                    let (u, v) = ((fx - x0 as f64) as f32, (fy - y0 as f64) as f32);
                    let q = [
                        (read(x0, y0), (1.0 - u) * (1.0 - v)),
                        (read(x0 + 1, y0), u * (1.0 - v)),
                        (read(x0, y0 + 1), (1.0 - u) * v),
                        (read(x0 + 1, y0 + 1), u * v),
                    ];
                    let mut o = [0u16; 4];
                    for (k, ok) in o.iter_mut().enumerate() {
                        let s: f32 = q.iter().map(|(p, wgt)| p[k] as f32 * wgt).sum();
                        *ok = s.round().clamp(0.0, u16::MAX as f32) as u16;
                    }
                    // (premultiplied: a colour is never more than its alpha)
                    for k in 0..3 {
                        o[k] = o[k].min(o[3]);
                    }
                    o
                };
                if p[3] > 0 {
                    tile[py][px] = p;
                    any = true;
                }
            }
        }
        if any {
            out.insert(key, tile);
        }
    }
    out
}

/// The new canvas's tiles the old tiles of `t` reach through `m`.
fn mapped_keys(t: &TileMap, m: &CanvasMap, w: u32, h: u32) -> Vec<TileKey> {
    let mut keys: HashSet<TileKey> = HashSet::new();
    for &k in t.keys() {
        keys.extend(tile_reach(k, m, w, h));
    }
    let mut v: Vec<TileKey> = keys.into_iter().collect();
    v.sort_unstable();
    v
}

/// The new canvas's tiles an old tile `k` covers through `m` (a tile of slack round it).
pub(crate) fn tile_reach(k: TileKey, m: &CanvasMap, w: u32, h: u32) -> Vec<TileKey> {
    let ts = TILE_SIZE as f64;
    let (x0, y0) = (k.0 as f64 * ts, k.1 as f64 * ts);
    let corners = [
        m.point(x0, y0),
        m.point(x0 + ts, y0),
        m.point(x0, y0 + ts),
        m.point(x0 + ts, y0 + ts),
    ];
    let lo_x = corners.iter().map(|p| p.0).fold(f64::MAX, f64::min) - 1.0;
    let hi_x = corners.iter().map(|p| p.0).fold(f64::MIN, f64::max) + 1.0;
    let lo_y = corners.iter().map(|p| p.1).fold(f64::MAX, f64::min) - 1.0;
    let hi_y = corners.iter().map(|p| p.1).fold(f64::MIN, f64::max) + 1.0;
    let cols = (w as f64 / ts).ceil() as i32;
    let rows = (h as f64 / ts).ceil() as i32;
    let tx0 = ((lo_x / ts).floor() as i32).max(0);
    let ty0 = ((lo_y / ts).floor() as i32).max(0);
    let tx1 = ((hi_x / ts).floor() as i32).min(cols - 1);
    let ty1 = ((hi_y / ts).floor() as i32).min(rows - 1);
    let mut v = Vec::new();
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            v.push((tx, ty));
        }
    }
    v
}

impl Painter {
    /// The whole canvas through `m` onto a new `width` × `height` canvas: every drawing (an
    /// animation's other frames kept here too), every mask, the editable strokes' bases,
    /// and text layers' descriptions as `texts` gives them. One undo step. False if busy.
    pub fn map_canvas(
        &mut self,
        width: u32,
        height: u32,
        m: &CanvasMap,
        texts: &[(u32, String)],
    ) -> bool {
        if !self.idle()
            || width == 0
            || height == 0
            || width > crate::SIDE_LIMIT
            || height > crate::SIDE_LIMIT
            || m.inverse().is_none()
        {
            return false;
        }
        self.stop_mask_editing();
        self.ensure_drawings();
        let redo = |t: &TileMap| map_tiles(t, m, width, height);
        let drawings = self
            .layers
            .iter()
            .filter(|l| l.drawing != 0)
            .map(|l| (l.drawing, &l.surface.tiles))
            .chain(self.cels.iter().map(|(&d, t)| (d, t)))
            .map(|(d, t)| (d, redo(t)))
            .collect();
        let masks = self
            .layers
            .iter()
            .filter_map(|l| l.mask.as_ref().map(|mk| (l.id, redo(&mk.tiles))))
            .collect();
        let bases = self
            .bases
            .iter()
            .map(|(&d, b)| {
                (
                    d,
                    lines::transform_base(b, redo, |k| tile_reach(k, m, width, height)),
                )
            })
            .collect();
        let known: HashSet<u32> = self.layers.iter().map(|l| l.id).collect();
        let texts = texts
            .iter()
            .filter(|(id, _)| known.contains(id))
            .cloned()
            .collect();
        self.perform(Edit::Canvas {
            width,
            height,
            drawings,
            masks,
            texts,
            bases,
            swaps: Vec::new(),
            colours: None,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_flip_crop_and_invert() {
        let f = CanvasMap::flip(100, 50, true);
        assert_eq!(f.point(10.0, 5.0), (90.0, 5.0));
        assert!(f.exact());
        let v = CanvasMap::flip(100, 50, false);
        assert_eq!(v.point(10.0, 5.0), (10.0, 45.0));
        // a frame's middle becomes the new canvas's middle; turned 90°, its top-right corner
        // comes round
        let c = CanvasMap::crop((50.0, 25.0), (40.0, 20.0), 0.0, (40, 20));
        assert_eq!(c.point(50.0, 25.0), (20.0, 10.0));
        assert_eq!(c.point(30.0, 15.0), (0.0, 0.0));
        assert!(c.exact());
        let r = CanvasMap::crop(
            (0.0, 0.0),
            (10.0, 10.0),
            std::f64::consts::FRAC_PI_2,
            (10, 10),
        );
        let p = r.point(1.0, 0.0);
        assert!(
            (p.0 - 5.0).abs() < 1e-9 && (p.1 - 4.0).abs() < 1e-9,
            "{p:?}"
        );
        assert!(r.exact(), "a quarter turn: pixel on pixel");
        let five = CanvasMap::crop((0.0, 0.0), (10.0, 10.0), 5f64.to_radians(), (10, 10));
        assert!(!five.exact(), "a slight turn: smoothed");
        let inv = r.inverse().unwrap();
        let q = inv.point(p.0, p.1);
        assert!((q.0 - 1.0).abs() < 1e-9 && q.1.abs() < 1e-9);
        // resampled: twice the pixels
        let s = CanvasMap::crop((10.0, 10.0), (20.0, 20.0), 0.0, (40, 40));
        assert!((s.stretch() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_flipped_canvas_mirrors_every_pixel_and_undo_brings_it_back() {
        let mut p = Painter::new(130, 70);
        let id = p.layers()[0].id;
        let w = 130usize;
        let mut m = vec![0u8; 130 * 70];
        for y in 10..20 {
            for x in 5..15 {
                m[y * w + x] = 255;
            }
        }
        p.set_selection(&m, 0);
        assert!(p.fill_selection([255, 0, 0], 1.0));
        p.deselect();
        let at = |p: &Painter, x: usize, y: usize| p.layer_rgba(id)[(y * w + x) * 4 + 3];
        assert!(at(&p, 6, 12) > 0 && at(&p, 123, 12) == 0);
        assert!(p.map_canvas(130, 70, &CanvasMap::flip(130, 70, true), &[]));
        assert!(at(&p, 6, 12) == 0 && at(&p, 123, 12) > 0, "mirrored");
        assert_eq!(at(&p, 115, 12), 255, "pixel for pixel: x 14 lands on 115");
        assert!(p.undo());
        assert!(at(&p, 6, 12) > 0 && at(&p, 123, 12) == 0, "back");
        // a turned crop: a new size, the paint inside it kept
        let mid = (10.0, 15.0);
        assert!(p.map_canvas(
            30,
            30,
            &CanvasMap::crop(mid, (30.0, 30.0), 5f64.to_radians(), (30, 30)),
            &[]
        ));
        assert_eq!((p.width(), p.height()), (30, 30));
        let l = p.layer_rgba(id);
        assert!(l[(15 * 30 + 15) * 4 + 3] > 200, "the middle still painted");
    }
}
