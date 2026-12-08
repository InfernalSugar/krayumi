//! Shape layers: a rectangle, ellipse or line kept editable, its fill and outline too. The
//! app describes the shape (`LayerProps::shape`, kept as given) and draws its pixels; the
//! engine keeps them, shows changes live and makes each change one undo step. Painting on
//! its colour any other way (or moving it) makes it a plain layer (undo brings the shape
//! back), as for text.

use crate::{Edit, Layer, LayerProps, Painter, Snapshot, TileKey, TileMap};

/// A shape layer being changed: the layer, and its tiles and settings from before.
pub(crate) struct ShapeEdit {
    layer: u32,
    before: (TileMap, LayerProps),
}

impl Painter {
    /// A new shape layer above the active one: `rgba` (straight-alpha sRGB, `w`×`h`) placed
    /// at (`x`, `y`), described by `spec` (one undo step). Returns its id (0: busy, no room,
    /// or the pixels the wrong size).
    #[allow(clippy::too_many_arguments)]
    pub fn add_shape_layer(
        &mut self,
        name: &str,
        spec: &str,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> u32 {
        if !self.idle()
            || self.layers.len() >= self.layer_cap()
            || rgba.len() != (w * h * 4) as usize
        {
            return 0;
        }
        self.stop_mask_editing();
        let id = self.next_id;
        self.next_id += 1;
        let index = self
            .index_of(self.active)
            .map_or(self.layers.len(), |i| i + 1);
        let mut props = LayerProps::named(if name.trim().is_empty() {
            format!("Shape {id}")
        } else {
            name.chars().take(60).collect()
        });
        props.shape = spec.to_string();
        let mut layer = Layer::new(id, props);
        layer.surface.tiles = self.placed_tiles(x, y, w as usize, h as usize, rgba);
        layer.drawing = self.next_drawing;
        self.next_drawing += 1;
        layer.group = index
            .checked_sub(1)
            .and_then(|i| self.layers.get(i))
            .map_or(0, |l| l.group);
        self.perform(Edit::Insert {
            index,
            layer: Box::new(layer),
        });
        self.active = id;
        id
    }

    /// The shape layer being changed (0: none).
    pub fn shape_layer(&self) -> u32 {
        self.shape_editing.as_ref().map_or(0, |e| e.layer)
    }

    /// Show shape layer `id` as `spec` with its pixels drawn again (no undo step yet: see
    /// [`Self::shape_commit`]). False if it isn't one, busy with another, or the wrong size.
    #[allow(clippy::too_many_arguments)]
    pub fn shape_preview(
        &mut self,
        id: u32,
        spec: &str,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> bool {
        if rgba.len() != (w * h * 4) as usize {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.shape.is_empty() {
            return false;
        }
        match &self.shape_editing {
            Some(e) if e.layer != id => return false,
            Some(_) => {}
            None => {
                if !self.idle() {
                    return false;
                }
                let l = &self.layers[idx];
                self.shape_editing = Some(ShapeEdit {
                    layer: id,
                    before: (l.colour().tiles.clone(), l.props.clone()),
                });
            }
        }
        let tiles = self.placed_tiles(x, y, w as usize, h as usize, rgba);
        let l = &mut self.layers[idx];
        let s = l.colour_mut();
        let old = std::mem::replace(&mut s.tiles, tiles);
        let keys: Vec<TileKey> = old.keys().chain(s.tiles.keys()).copied().collect();
        s.dirty.extend(keys);
        l.props.shape = spec.to_string();
        self.mark_layer(idx);
        true
    }

    /// Keep the shape previewed: one undo step. False if nothing changed.
    pub fn shape_commit(&mut self) -> bool {
        let Some(e) = self.shape_editing.take() else {
            return false;
        };
        let Some(idx) = self.index_of(e.layer) else {
            return false;
        };
        let (tiles, props) = e.before;
        let l = &self.layers[idx];
        if l.props.shape == props.shape && l.colour().tiles == tiles {
            return false;
        }
        let mut snap: Snapshot = l.colour().tiles.keys().map(|k| (*k, None)).collect();
        snap.extend(tiles.into_iter().map(|(k, v)| (k, Some(v))));
        self.push_step(Edit::Batch(vec![
            Edit::Tiles {
                layer: e.layer,
                snap,
                mask: false,
                drawing: 0,
            },
            Edit::Props {
                layer: e.layer,
                props,
            },
        ]));
        true
    }

    /// Drop the shape previewed: the layer as it was.
    pub fn shape_cancel(&mut self) {
        let Some(e) = self.shape_editing.take() else {
            return;
        };
        let Some(idx) = self.index_of(e.layer) else {
            return;
        };
        let (tiles, props) = e.before;
        let l = &mut self.layers[idx];
        let s = l.colour_mut();
        let old = std::mem::replace(&mut s.tiles, tiles);
        let keys: Vec<TileKey> = old.keys().chain(s.tiles.keys()).copied().collect();
        s.dirty.extend(keys);
        l.props = props;
        self.mark_layer(idx);
    }

    /// Turn a shape layer into a plain one (one undo step). False if it isn't one.
    pub fn rasterize_shape(&mut self, id: u32) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.shape.is_empty() {
            return false;
        }
        let before = self.layers[idx].props.clone();
        self.layers[idx].props.shape.clear();
        self.push_step(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// Set a layer's shape without an undo step (opening a project).
    pub fn set_shape_silent(&mut self, id: u32, spec: &str) -> bool {
        match self.layer_mut(id) {
            Some(l) if l.props.adjust.is_none() => {
                l.props.shape = spec.to_string();
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_shape_is_made_changed_in_one_step_and_cancelled() {
        let mut p = Painter::new(100, 100);
        let sq = [255u8, 0, 0, 255].repeat(10 * 10);
        let id = p.add_shape_layer("", "a", 10, 10, 10, 10, &sq);
        assert_ne!(id, 0);
        assert!(alpha(&p, id, 15, 15) > 32000);
        let wide = [0u8, 0, 255, 255].repeat(30 * 10);
        assert!(p.shape_preview(id, "b", 10, 10, 30, 10, &wide));
        assert!(p.shape_preview(id, "c", 10, 10, 30, 10, &wide));
        assert_eq!(p.shape_layer(), id);
        assert!(p.shape_commit());
        assert!(alpha(&p, id, 35, 15) > 32000);
        assert!(p.undo());
        assert_eq!(alpha(&p, id, 35, 15), 0);
        assert_eq!(p.layers[p.index_of(id).unwrap()].props.shape, "a");
        assert!(p.shape_preview(id, "d", 10, 10, 30, 10, &wide));
        p.shape_cancel();
        assert_eq!(p.layers[p.index_of(id).unwrap()].props.shape, "a");
        assert!(p.rasterize_shape(id));
        assert!(!p.shape_preview(id, "e", 10, 10, 30, 10, &wide));
        assert!(p.undo());
        assert_eq!(p.layers[p.index_of(id).unwrap()].props.shape, "a");
    }
}
