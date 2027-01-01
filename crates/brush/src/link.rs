//! Linked pictures (Photoshop's linked smart objects, Krita's file layers): a picture
//! placed from a file, kept linked to it. The app describes the link (`LayerProps::link`:
//! the file, when it was last read, where it's placed), reads the file again when it
//! changes and hands the engine its pixels. Painting on its colour any other way (or
//! moving it) makes it a plain picture (undo brings the link back), as for text.

use crate::{Edit, Layer, LayerProps, Painter, Snapshot, TileKey};

impl Painter {
    /// A new layer above the active one holding `rgba` (straight-alpha sRGB, `w`×`h`)
    /// placed at (`x`, `y`), linked as `spec` says (one undo step). Returns its id (0:
    /// busy, no room, or the pixels the wrong size).
    #[allow(clippy::too_many_arguments)]
    pub fn add_linked_picture(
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
            format!("Linked {id}")
        } else {
            name.chars().take(60).collect()
        });
        props.link = spec.to_string();
        // (a layer of a layered file is one to animate, not a backdrop)
        props.imported = !spec.contains("\"layer\":");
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

    /// Linked picture `id` drawn again from its file as read now: its pixels become `rgba`
    /// placed at (`x`, `y`), its link `spec` (one undo step). Locked or hidden layers too.
    /// False if busy, the wrong size, or it isn't linked.
    #[allow(clippy::too_many_arguments)]
    pub fn link_redraw(
        &mut self,
        id: u32,
        spec: &str,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> bool {
        if !self.idle() || rgba.len() != (w * h * 4) as usize {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.link.is_empty() {
            return false;
        }
        let tiles = self.placed_tiles(x, y, w as usize, h as usize, rgba);
        let before = self.layers[idx].props.clone();
        let s = self.layers[idx].colour_mut();
        let mut snap: Snapshot = tiles.keys().map(|k| (*k, None)).collect();
        let old = std::mem::replace(&mut s.tiles, tiles);
        let keys: Vec<TileKey> = old.keys().chain(s.tiles.keys()).copied().collect();
        s.dirty.extend(keys);
        snap.extend(old.into_iter().map(|(k, v)| (k, Some(v))));
        self.layers[idx].props.link = spec.to_string();
        self.push_step(Edit::Batch(vec![
            Edit::Tiles {
                layer: id,
                snap,
                mask: false,
                drawing: 0,
            },
            Edit::Props {
                layer: id,
                props: before,
            },
        ]));
        self.mark_layer(idx);
        true
    }

    /// A linked layered file's layers read again: each `(layer, drawing, link, rgba)` has
    /// that drawing's pixels become `rgba` (canvas size, straight sRGB; `None`: as they
    /// are) and its link `link`, whether the drawing's on show or not. One undo step for
    /// all of them. False (nothing done) if busy, or none is a linked layer.
    pub fn link_redraw_layers(&mut self, all: Vec<(u32, u32, String, Option<Vec<u8>>)>) -> bool {
        if !self.idle() {
            return false;
        }
        let mut undo: Vec<Edit> = Vec::new();
        for (id, drawing, spec, rgba) in all {
            let Some(idx) = self.index_of(id) else {
                continue;
            };
            if self.layers[idx].props.link.is_empty() {
                continue;
            }
            let props = self.layers[idx].props.clone();
            if let Some(new) = rgba.and_then(|px| self.picture_tiles(&px)) {
                let mut snap: Snapshot = self
                    .drawing_tiles(drawing)
                    .map(|t| t.keys().map(|k| (*k, None)).collect())
                    .unwrap_or_default();
                snap.extend(new.into_iter().map(|(k, v)| (k, Some(v))));
                let back = self.apply(Edit::Tiles {
                    layer: id,
                    snap,
                    mask: false,
                    drawing,
                });
                undo.push(back);
                self.mark_layer(idx);
            }
            self.layers[idx].props.link = spec;
            undo.push(Edit::Props { layer: id, props });
        }
        if undo.is_empty() {
            return false;
        }
        undo.reverse();
        self.push_step(Edit::Batch(undo));
        true
    }

    /// Keep a linked picture as it is, no longer linked (one undo step). False if it
    /// isn't linked.
    pub fn unlink_picture(&mut self, id: u32) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.link.is_empty() {
            return false;
        }
        let before = self.layers[idx].props.clone();
        self.layers[idx].props.link.clear();
        self.push_step(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// Set a layer's link without an undo step (opening a project).
    pub fn set_link_silent(&mut self, id: u32, spec: &str) -> bool {
        match self.layer_mut(id) {
            Some(l) if l.props.adjust.is_none() => {
                l.props.link = spec.to_string();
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
    fn a_layered_files_layers_are_redrawn_together_on_show_or_not() {
        let mut p = Painter::new(100, 100);
        let red = [255u8, 0, 0, 255].repeat(100 * 100);
        let blue = [0u8, 0, 255, 255].repeat(100 * 100);
        let a = p.add_linked_picture("A", "{\"layer\":\"A\"}", 0, 0, 100, 100, &red);
        let b = p.add_linked_picture("B", "{\"layer\":\"B\"}", 0, 0, 100, 100, &red);
        let (da, db) = (p.layer_drawing(a), p.layer_drawing(b));
        // B shows another frame's drawing now
        let other = p.new_drawing();
        assert!(p.show_drawings(&[b, other]));
        let at = |p: &Painter, d: u32| p.drawing_rgba(d)[..4].to_vec();
        assert!(p.link_redraw_layers(vec![
            (
                a,
                da,
                "{\"layer\":\"A\",\"v\":2}".into(),
                Some(blue.clone())
            ),
            (b, db, "{\"layer\":\"B\",\"v\":2}".into(), Some(blue)),
        ]));
        assert_eq!(
            (at(&p, da), at(&p, db)),
            (vec![0, 0, 255, 255], vec![0, 0, 255, 255])
        );
        assert!(p.drawing_empty(other), "the frame on show isn't touched");
        assert!(p.undo(), "one step");
        assert_eq!(
            (at(&p, da), at(&p, db)),
            (vec![255, 0, 0, 255], vec![255, 0, 0, 255])
        );
        assert_eq!(
            p.layers[p.index_of(a).unwrap()].props.link,
            "{\"layer\":\"A\"}"
        );
        assert!(p.redo());
        assert_eq!(at(&p, db), vec![0, 0, 255, 255]);
        assert!(!p.link_redraw_layers(vec![(999, 1, String::new(), None)]));
    }

    #[test]
    fn a_linked_picture_is_placed_redrawn_and_unlinked() {
        let mut p = Painter::new(200, 200);
        let red = [255u8, 0, 0, 255].repeat(20 * 10);
        let id = p.add_linked_picture("Sky", "{\"path\":\"a.png\"}", 40, 50, 20, 10, &red);
        assert_ne!(id, 0);
        assert!(alpha(&p, id, 45, 55) > 32000);
        assert_eq!(alpha(&p, id, 45, 65), 0);
        // the file changed: taller, read again
        let tall = [0u8, 0, 255, 255].repeat(20 * 30);
        assert!(p.link_redraw(id, "{\"path\":\"a.png\",\"v\":2}", 40, 50, 20, 30, &tall));
        assert!(alpha(&p, id, 45, 75) > 32000);
        assert!(p.undo(), "one undo step");
        assert_eq!(alpha(&p, id, 45, 75), 0);
        assert_eq!(
            p.layers[p.index_of(id).unwrap()].props.link,
            "{\"path\":\"a.png\"}"
        );
        assert!(p.unlink_picture(id));
        assert!(
            !p.link_redraw(id, "x", 0, 0, 1, 1, &[0; 4]),
            "not linked any more"
        );
        assert!(p.undo());
        assert!(!p.layers[p.index_of(id).unwrap()].props.link.is_empty());
        assert!(
            !p.link_redraw(id, "x", 0, 0, 2, 2, &[0; 4]),
            "the wrong size"
        );
    }
}
