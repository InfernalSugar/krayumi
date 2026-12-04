//! Live copies (Krita's clone layers): a layer that shows another layer's pixels (through
//! its mask) as they are now, following each change, with its own opacity, blend mode,
//! style, mask and place in the stack: for a shadow or glow made from a character, a
//! reflection, or effects that follow the source. Painting on its colour any other way
//! makes it a plain copy (undo brings it back), as for text.

use std::collections::HashSet;

use crate::layers::mask_value;
use crate::{Edit, Layer, LayerProps, MAX_LAYERS, Painter, TileKey, TileMap};

impl Painter {
    /// Add a live copy of layer `src` just above it (one undo step). Returns its id (0:
    /// busy, no room, or a layer that can't be copied: an adjustment layer, or a copy's
    /// own copy).
    pub fn add_live_copy(&mut self, src: u32) -> u32 {
        if !self.idle() || self.layers.len() >= MAX_LAYERS {
            return 0;
        }
        let Some(si) = self.index_of(src) else {
            return 0;
        };
        if self.layers[si].props.adjust.is_some() {
            return 0;
        }
        self.stop_mask_editing();
        let id = self.next_id;
        self.next_id += 1;
        let name: String = format!("{} (live copy)", self.layers[si].props.name)
            .chars()
            .take(60)
            .collect();
        let mut props = LayerProps::named(name);
        props.copy_of = src;
        let mut layer = Layer::new(id, props);
        layer.surface.tiles = self.copy_source(si);
        layer.drawing = self.next_drawing;
        self.next_drawing += 1;
        layer.group = self.layers[si].group;
        self.perform(Edit::Insert {
            index: si + 1,
            layer: Box::new(layer),
        });
        self.active = id;
        id
    }

    /// Make layer `id` a live copy of `src` without an undo step (opening a project), its
    /// pixels made again from `src`'s. False if either isn't there, or it's itself.
    pub fn set_live_copy_silent(&mut self, id: u32, src: u32) -> bool {
        if id == src || self.index_of(src).is_none() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.adjust.is_some() {
            return false;
        }
        self.layers[idx].props.copy_of = src;
        self.resync_copy(idx);
        true
    }

    /// Turn a live copy into a plain layer, keeping its pixels (one undo step). False if
    /// it isn't one.
    pub fn unlink_copy(&mut self, id: u32) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.copy_of == 0 {
            return false;
        }
        let before = self.layers[idx].props.clone();
        self.layers[idx].props.copy_of = 0;
        self.push_step(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// Layer `si`'s pixels as they show through its mask.
    fn copy_source(&self, si: usize) -> TileMap {
        let l = &self.layers[si];
        crate::bake(&l.colour().tiles, l.mask_surface().map(|m| &m.tiles))
    }

    /// Live copy `idx` made again from its source whole.
    pub(crate) fn resync_copy(&mut self, idx: usize) {
        let src = self.layers[idx].props.copy_of;
        let Some(si) = self.index_of(src) else {
            return;
        };
        let tiles = self.copy_source(si);
        let s = self.layers[idx].colour_mut();
        let keys: Vec<TileKey> = s.tiles.keys().chain(tiles.keys()).copied().collect();
        s.tiles = tiles;
        s.dirty.extend(keys);
    }

    /// Live copies follow what changed in their sources since the last time (before the
    /// changes are taken: [`Self::flush`], [`Self::take_changes`]). A copy whose source
    /// is gone becomes plain.
    pub(crate) fn sync_copies(&mut self) {
        if !self.layers.iter().any(|l| l.props.copy_of != 0) {
            return;
        }
        for idx in 0..self.layers.len() {
            let src = self.layers[idx].props.copy_of;
            if src == 0 {
                continue;
            }
            let Some(si) = self.index_of(src) else {
                self.layers[idx].props.copy_of = 0;
                continue;
            };
            let l = &self.layers[si];
            let mut keys: HashSet<TileKey> = l.surface.dirty.iter().copied().collect();
            if let Some(m) = &l.mask {
                keys.extend(m.dirty.iter().copied());
            }
            if keys.is_empty() {
                continue;
            }
            let colour = &l.colour().tiles;
            let mask = l.mask_surface().map(|m| &m.tiles);
            let made: Vec<(TileKey, Option<Box<crate::TilePixels>>)> = keys
                .into_iter()
                .map(|k| {
                    let t = colour.get(&k).map(|t| {
                        let mut t = t.clone();
                        if let Some(m) = mask.and_then(|m| m.get(&k)) {
                            for (row, mrow) in t.iter_mut().zip(m.iter()) {
                                for (p, mp) in row.iter_mut().zip(mrow.iter()) {
                                    let v = mask_value(*mp);
                                    for c in p.iter_mut() {
                                        *c = (*c as f32 * v).round() as u16;
                                    }
                                }
                            }
                        }
                        t
                    });
                    (k, t)
                })
                .collect();
            let s = self.layers[idx].colour_mut();
            for (k, t) in made {
                match t {
                    Some(t) => {
                        s.tiles.insert(k, t);
                    }
                    None => {
                        s.tiles.remove(&k);
                    }
                }
                s.dirty.insert(k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hokusai::tile::empty_tile;

    fn paint(p: &mut Painter, id: u32, x: i32, y: i32) {
        let rgba = [200u8, 30, 30, 255].repeat(10 * 10);
        let tiles = p.placed_tiles(x, y, 10, 10, &rgba);
        let l = p.layer_mut(id).unwrap();
        for (k, t) in tiles {
            // (over what's there: a tile holds more than this square)
            let to = l.surface.tiles.entry(k).or_insert_with(empty_tile);
            for (row, trow) in to.iter_mut().zip(t.iter()) {
                for (p, q) in row.iter_mut().zip(trow.iter()) {
                    if q[3] > 0 {
                        *p = *q;
                    }
                }
            }
            l.surface.dirty.insert(k);
        }
    }

    fn alpha(p: &Painter, id: u32, x: i32, y: i32) -> u16 {
        let ts = hokusai::TILE_SIZE as i32;
        let l = &p.layers[p.index_of(id).unwrap()];
        l.colour()
            .tiles
            .get(&(x.div_euclid(ts), y.div_euclid(ts)))
            .map_or(0, |t| {
                t[y.rem_euclid(ts) as usize][x.rem_euclid(ts) as usize][3]
            })
    }

    #[test]
    fn a_live_copy_follows_its_source() {
        let mut p = Painter::new(200, 200);
        let src = p.add_layer("Hero");
        paint(&mut p, src, 10, 10);
        p.flush();
        let c = p.add_live_copy(src);
        assert_ne!(c, 0);
        assert_eq!(
            p.index_of(c),
            Some(p.index_of(src).unwrap() + 1),
            "just above it"
        );
        assert!(alpha(&p, c, 15, 15) > 32000, "made from it");
        // the source changes: the copy follows at the next flush
        paint(&mut p, src, 150, 150);
        assert_eq!(alpha(&p, c, 155, 155), 0);
        p.flush();
        assert!(alpha(&p, c, 155, 155) > 32000);
        // the source's tile cleared: the copy follows that too (for the GPU's changes too)
        p.layer_mut(src).unwrap().surface.tiles.remove(&(2, 2));
        p.layer_mut(src).unwrap().surface.dirty.insert((2, 2));
        p.take_changes();
        assert_eq!(alpha(&p, c, 155, 155), 0);
        // undo takes the copy away
        assert!(p.undo());
        assert!(p.index_of(c).is_none());
    }

    #[test]
    fn unlinked_or_orphaned_copies_stay_as_they_are() {
        let mut p = Painter::new(100, 100);
        let src = p.add_layer("A");
        paint(&mut p, src, 0, 0);
        let c = p.add_live_copy(src);
        assert!(p.unlink_copy(c));
        paint(&mut p, src, 50, 50);
        p.flush();
        assert_eq!(alpha(&p, c, 55, 55), 0, "no longer follows");
        assert!(p.undo());
        p.flush();
        let c2 = p.add_live_copy(src);
        assert_ne!(c2, 0);
        assert!(
            alpha(&p, c2, 5, 5) > 32000,
            "made: {}",
            alpha(&p, src, 5, 5)
        );
        assert!(p.remove_layer_silent(src));
        p.flush();
        let l = &p.layers[p.index_of(c2).unwrap()];
        assert_eq!(l.props.copy_of, 0, "its source gone: plain");
        assert!(alpha(&p, c2, 5, 5) > 32000, "its pixels kept");
        // silent (opening a project)
        let a = p.add_layer("B");
        paint(&mut p, a, 20, 20);
        let b = p.add_layer("C");
        assert!(p.set_live_copy_silent(b, a));
        assert!(alpha(&p, b, 25, 25) > 32000);
        assert!(!p.set_live_copy_silent(b, b));
    }
}
