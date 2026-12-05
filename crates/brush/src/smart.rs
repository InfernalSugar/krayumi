//! Smart layers (Photoshop's smart objects, Krita's transform masks): a layer that keeps
//! the pixels it was made from and the projective matrix that places them now. Each
//! transform of the whole layer that's kept is joined to that matrix and the layer drawn
//! again from the source, once: scaling down and up again, or turning it several times,
//! doesn't blur it. Painting on its colour any other way (or transforming part of it, or
//! warping it) makes it a plain layer (undo brings the source back), as for text.

use std::sync::Arc;

use hokusai::TILE_SIZE;

use crate::{
    DecodedTile, Edit, H_IDENTITY, LayerProps, Painter, Snapshot, TileKey, TileMap,
    TransformSession, copy_tiles,
};

/// A smart layer's source: its pixels when it became smart, and the matrix that places
/// them (canvas → canvas, row-major 3×3).
#[derive(Clone)]
pub struct Smart {
    tiles: Arc<TileMap>,
    pub m: [f32; 9],
}

impl Smart {
    /// The source's tiles.
    pub fn tiles(&self) -> impl Iterator<Item = ((i32, i32), DecodedTile)> + '_ {
        self.tiles.iter().map(|(k, t)| (*k, DecodedTile(t.clone())))
    }

    /// The same source placed `dx`, `dy` pixels further along.
    pub(crate) fn translated(&self, dx: f32, dy: f32) -> Smart {
        let mut m = self.m;
        // (a translation after the placement: row 0 and 1 take dx, dy of row 2)
        for c in 0..3 {
            m[c] += dx * m[6 + c];
            m[3 + c] += dy * m[6 + c];
        }
        Smart {
            tiles: self.tiles.clone(),
            m,
        }
    }

    /// Whether it's placed as it was made (not moved, scaled or turned).
    pub fn placed_as_made(&self) -> bool {
        self.m
            .iter()
            .zip(H_IDENTITY)
            .all(|(a, b)| (a - b).abs() < 1e-6)
    }
}

/// A layer's smart source as [`LayerProps`] keeps it: shared (settings are copied often),
/// the same only if it's the very same source.
#[derive(Clone)]
pub struct SmartRef(pub Arc<Smart>);

impl PartialEq for SmartRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for SmartRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Smart")
            .field("tiles", &self.0.tiles.len())
            .field("m", &self.0.m)
            .finish()
    }
}

/// `a` after `b` (row-major 3×3): (a·b)(p) = a(b(p)).
fn h_mul(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
    let mut out = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
        }
    }
    // kept with its last entry 1 (as the app's matrices are), when it can be
    if out[8].abs() > 1e-9 {
        let k = out[8];
        out.iter_mut().for_each(|v| *v /= k);
    }
    out
}

/// The box (inclusive) of the painted pixels in `tiles`.
pub(crate) fn tiles_box(tiles: &TileMap) -> Option<(i64, i64, i64, i64)> {
    let ts = TILE_SIZE as i64;
    let mut b = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for (&(tx, ty), t) in tiles {
        for (py, row) in t.iter().enumerate() {
            for (px, p) in row.iter().enumerate() {
                if p[3] > 0 {
                    let (x, y) = (tx as i64 * ts + px as i64, ty as i64 * ts + py as i64);
                    b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
                }
            }
        }
    }
    (b.0 <= b.2).then_some(b)
}

impl Painter {
    /// Make layer `id` a smart layer: its pixels now are kept as its source (one undo
    /// step). False if busy, already smart, or a layer that keeps something else (text,
    /// lines, a fill, an adjustment).
    pub fn make_smart(&mut self, id: u32) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        let l = &self.layers[idx];
        let p = &l.props;
        if p.smart.is_some()
            || p.adjust.is_some()
            || !p.text.is_empty()
            || !p.fill.is_empty()
            || p.lines
        {
            return false;
        }
        let tiles = copy_tiles(&l.colour().tiles);
        let before = l.props.clone();
        self.layers[idx].props.smart = Some(SmartRef(Arc::new(Smart {
            tiles: Arc::new(tiles),
            m: H_IDENTITY,
        })));
        self.push_step(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// Turn a smart layer into a plain one, keeping its pixels as they show (one undo
    /// step). False if it isn't one.
    pub fn rasterize_smart(&mut self, id: u32) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.smart.is_none() {
            return false;
        }
        let before = self.layers[idx].props.clone();
        self.layers[idx].props.smart = None;
        self.push_step(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// Layer `id`'s smart source (None: not a smart layer).
    pub fn smart_of(&self, id: u32) -> Option<&Smart> {
        let l = self.layers.iter().find(|l| l.id == id)?;
        l.props.smart.as_ref().map(|s| &*s.0)
    }

    /// Give layer `id` a smart source without an undo step (opening a project: its pixels
    /// as placed come from the file). False if the layer isn't there or can't be smart.
    pub fn set_smart_silent(
        &mut self,
        id: u32,
        tiles: impl IntoIterator<Item = ((i32, i32), DecodedTile)>,
        m: [f32; 9],
    ) -> bool {
        if !m.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some(l) = self.layer_mut(id) else {
            return false;
        };
        if l.props.adjust.is_some() {
            return false;
        }
        let tiles: TileMap = tiles.into_iter().map(|(k, t)| (k, t.0)).collect();
        l.props.smart = Some(SmartRef(Arc::new(Smart {
            tiles: Arc::new(tiles),
            m,
        })));
        true
    }

    /// Keeping transform `t` of a smart layer (all of it lifted, no warp): the layer is
    /// drawn from its source under the matrices joined, and the source's matrix follows,
    /// as one undo step. False if it isn't such a transform (it's kept the usual way).
    pub(crate) fn smart_commit(&mut self, t: &TransformSession, whole: bool) -> bool {
        let Some(li) = self.index_of(t.layer) else {
            return false;
        };
        if !whole || t.cover.is_some() || t.under.is_some() || self.layers[li].editing_mask {
            return false;
        }
        let Some(sm) = self.layers[li].props.smart.clone() else {
            return false;
        };
        let m = h_mul(t.m, sm.0.m);
        let src = &sm.0.tiles;
        // the source lifted whole, drawn into an empty layer under `m`
        let mut s = TransformSession {
            layer: t.layer,
            original: TileMap::new(),
            base: TileMap::new(),
            float: Vec::new(),
            fx0: 0,
            fy0: 0,
            fw: 0,
            fh: 0,
            last: None,
            m: H_IDENTITY,
            cover: None,
            under: None,
        };
        if let Some((x0, y0, x1, y1)) = tiles_box(src) {
            let ts = TILE_SIZE as i64;
            let (fw, fh) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
            let mut float = vec![[0u16; 4]; fw * fh];
            for (&(tx, ty), tile) in src.iter() {
                for (py, row) in tile.iter().enumerate() {
                    for (px, p) in row.iter().enumerate() {
                        let (x, y) = (tx as i64 * ts + px as i64, ty as i64 * ts + py as i64);
                        if p[3] > 0 {
                            float[(y - y0) as usize * fw + (x - x0) as usize] = *p;
                        }
                    }
                }
            }
            (s.fx0, s.fy0, s.fw, s.fh, s.float) = (x0, y0, fw, fh, float);
        }
        let shown = {
            let surf = &mut self.layers[li].surface;
            let keys: Vec<TileKey> = surf.tiles.keys().copied().collect();
            surf.dirty.extend(keys.iter().copied());
            self.dirty.extend(keys);
            std::mem::take(&mut surf.tiles)
        };
        if s.fw > 0 && !self.preview_float(&mut s, m) {
            // (behind the camera: kept as the plain transform left it)
            self.layers[li].surface.tiles = shown;
            return false;
        }
        let now = &self.layers[li].surface.tiles;
        let mut snap = Snapshot::new();
        for key in t.original.keys().chain(now.keys()) {
            let before = t.original.get(key);
            if before != now.get(key) {
                snap.insert(*key, before.cloned());
            }
        }
        let before: LayerProps = self.layers[li].props.clone();
        self.layers[li].props.smart = Some(SmartRef(Arc::new(Smart {
            tiles: sm.0.tiles.clone(),
            m,
        })));
        let mut e = Edit::Batch(vec![
            Edit::Tiles {
                drawing: 0,
                layer: t.layer,
                mask: false,
                snap,
            },
            Edit::Props {
                layer: t.layer,
                props: before,
            },
        ]);
        // (editable strokes there become plain pixels, as for any transform)
        self.taint(&mut e);
        self.push_step(e);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers::unpremul_srgb;

    fn px(p: &Painter, id: u32, x: i32, y: i32) -> [u16; 4] {
        let ts = TILE_SIZE as i32;
        let l = &p.layers[p.index_of(id).unwrap()];
        l.colour()
            .tiles
            .get(&(x.div_euclid(ts), y.div_euclid(ts)))
            .map_or([0; 4], |t| {
                t[y.rem_euclid(ts) as usize][x.rem_euclid(ts) as usize]
            })
    }

    /// A layer with a fine checker (1 px squares) over (40..80, 40..80).
    fn checker(p: &mut Painter) -> u32 {
        let id = p.add_layer("Art");
        let mut rgba = vec![0u8; 40 * 40 * 4];
        for y in 0..40 {
            for x in 0..40 {
                let v = if (x + y) % 2 == 0 { 0 } else { 255 };
                rgba[(y * 40 + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let tiles = p.placed_tiles(40, 40, 40, 40, &rgba);
        let l = p.layer_mut(id).unwrap();
        l.surface.tiles = tiles;
        id
    }

    /// Scale by `k` about (60, 60) and keep it.
    fn scale(p: &mut Painter, k: f32) -> bool {
        assert!(!p.transform_begin().is_empty());
        let c = 60.0 * (1.0 - k);
        assert!(p.transform_preview([k, 0.0, 0.0, k, c, c]));
        p.transform_commit()
    }

    /// How far a row of the checker is from black / white squares (0: as sharp as made).
    fn blur(p: &Painter, id: u32) -> f32 {
        (45..75)
            .map(|x| {
                let (c, _) = unpremul_srgb(px(p, id, x, 58));
                (c[0] - c[0].round()).abs()
            })
            .sum::<f32>()
            / 30.0
    }

    #[test]
    fn a_smart_layer_scaled_down_and_up_stays_sharp() {
        let mut plain = Painter::new(128, 128);
        let a = checker(&mut plain);
        let mut smart = Painter::new(128, 128);
        let b = checker(&mut smart);
        assert!(smart.make_smart(b));
        for p in [&mut plain, &mut smart] {
            assert!(scale(p, 0.5));
            assert!(scale(p, 2.0));
        }
        let (pb, sb) = (blur(&plain, a), blur(&smart, b));
        assert!(sb < 0.02, "the smart layer is as made: {sb}");
        assert!(pb > 0.2, "the plain layer blurred: {pb}");
        let s = smart.smart_of(b).unwrap();
        assert!(s.placed_as_made(), "{:?}", s.m);
        assert!(
            smart.layers[smart.index_of(b).unwrap()]
                .props
                .smart
                .is_some()
        );
    }

    #[test]
    fn undo_puts_back_the_pixels_and_the_matrix() {
        let mut p = Painter::new(128, 128);
        let id = checker(&mut p);
        assert!(p.make_smart(id));
        let made = px(&p, id, 41, 40);
        assert!(scale(&mut p, 0.5));
        let m = p.smart_of(id).unwrap().m;
        assert!((m[0] - 0.5).abs() < 1e-5);
        assert!(p.undo());
        assert_eq!(px(&p, id, 41, 40), made);
        assert!(p.smart_of(id).unwrap().placed_as_made());
        assert!(p.undo(), "making it smart was a step too");
        assert!(p.smart_of(id).is_none());
    }

    #[test]
    fn painting_or_part_of_it_makes_it_plain() {
        let mut p = Painter::new(128, 128);
        let id = checker(&mut p);
        assert!(p.make_smart(id));
        assert!(!p.make_smart(id), "already smart");
        // a part of it moved: a plain transform, the layer plain
        p.set_selection(
            &{
                let mut m = vec![0u8; 128 * 128];
                for y in 40..60 {
                    for x in 40..60 {
                        m[y * 128 + x] = 255;
                    }
                }
                m
            },
            0,
        );
        assert!(!p.transform_begin().is_empty());
        assert!(p.transform_preview([1.0, 0.0, 0.0, 1.0, 5.0, 0.0]));
        assert!(p.transform_commit());
        assert!(p.smart_of(id).is_none());
        assert!(p.undo());
        assert!(p.smart_of(id).is_some(), "undo brings it back");
        p.deselect();
        assert!(p.rasterize_smart(id));
        assert!(p.smart_of(id).is_none());
    }

    #[test]
    fn the_source_goes_out_and_back_byte_for_byte() {
        let mut p = Painter::new(128, 128);
        let id = checker(&mut p);
        assert!(p.make_smart(id));
        assert!(scale(&mut p, 0.75));
        let s = p.smart_of(id).unwrap();
        let tiles: Vec<_> = s
            .tiles()
            .map(|(k, t)| (k, DecodedTile::from_bytes(&t.to_bytes()).unwrap()))
            .collect();
        let m = s.m;
        let mut q = Painter::new(128, 128);
        let id2 = q.add_layer("Art");
        assert!(q.set_smart_silent(id2, tiles, m));
        let a: Vec<_> = p
            .smart_of(id)
            .unwrap()
            .tiles()
            .map(|(k, t)| (k, t.to_bytes()))
            .collect();
        let mut a = a;
        let mut b: Vec<_> = q
            .smart_of(id2)
            .unwrap()
            .tiles()
            .map(|(k, t)| (k, t.to_bytes()))
            .collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
        assert_eq!(q.smart_of(id2).unwrap().m, m);
    }

    #[test]
    fn joined_matrices() {
        let a = [2.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0];
        let b = [1.0, 0.0, 5.0, 0.0, 1.0, 3.0, 0.0, 0.0, 1.0];
        let m = h_mul(a, b);
        // b then a: (0,0) → (5,3) → (11,6)
        let (x, y) = crate::h_apply(m, 0.0, 0.0).unwrap();
        assert!((x - 11.0).abs() < 1e-5 && (y - 6.0).abs() < 1e-5);
    }
}
