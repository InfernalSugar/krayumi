//! Quick mask (Photoshop's Q): the selection shown as a see-through red layer on top, to
//! paint and erase with any brush; leaving it makes the red the selection again (soft
//! where the paint is soft). The layer is the engine's own while it lasts: made and
//! taken away without undo steps, and the strokes on it leave the undo list with it.

use hokusai::TILE_SIZE;
use hokusai::tile::empty_tile;

use crate::layers::premul_fix15;
use crate::{Edit, Layer, LayerProps, MAX_LAYERS, Painter, TileMap};

/// The quick mask under way: its layer, and the layer active before it.
pub(crate) struct QuickMask {
    layer: u32,
    was_active: u32,
    /// the selection set aside meanwhile (it would clip the strokes painting it)
    was_selection: Option<Vec<u8>>,
}

/// Whether an undo step changes layer `id` (its tiles, settings or place).
fn touches(e: &Edit, id: u32) -> bool {
    match e {
        Edit::Tiles { layer, .. } | Edit::Props { layer, .. } | Edit::SetMask { layer, .. } => {
            *layer == id
        }
        Edit::Batch(list) => list.iter().any(|e| touches(e, id)),
        _ => false,
    }
}

impl Painter {
    /// Start a quick mask: a red layer on top, see-through, red where the selection is
    /// (none: empty), made the active one. Returns its id (0: busy, already on, or no
    /// room for another layer).
    pub fn quick_mask_begin(&mut self) -> u32 {
        if !self.idle() || self.quick_mask.is_some() || self.layers.len() >= MAX_LAYERS {
            return 0;
        }
        self.stop_mask_editing();
        let id = self.next_id;
        self.next_id += 1;
        let mut props = LayerProps::named("Quick mask");
        props.opacity = 0.5;
        let mut layer = Layer::new(id, props);
        if let Some(sel) = &self.selection {
            let (w, h) = (self.width as usize, self.height as usize);
            let ts = TILE_SIZE;
            let mut tiles = TileMap::new();
            for ty in 0..h.div_ceil(ts) {
                for tx in 0..w.div_ceil(ts) {
                    let mut t = empty_tile();
                    let mut any = false;
                    for r in 0..ts.min(h - ty * ts) {
                        for c in 0..ts.min(w - tx * ts) {
                            let v = sel[(ty * ts + r) * w + tx * ts + c];
                            if v > 0 {
                                t[r][c] = premul_fix15([1.0, 0.0, 0.0], v as f32 / 255.0);
                                any = true;
                            }
                        }
                    }
                    if any {
                        tiles.insert((tx as i32, ty as i32), t);
                    }
                }
            }
            layer.surface.tiles = tiles;
        }
        self.layers.push(layer);
        self.mark_all();
        self.quick_mask = Some(QuickMask {
            layer: id,
            was_active: self.active,
            was_selection: self.selection.take(),
        });
        self.active = id;
        id
    }

    /// The quick mask's layer (0: none on).
    pub fn quick_mask_layer(&self) -> u32 {
        self.quick_mask.as_ref().map_or(0, |q| q.layer)
    }

    /// Leave the quick mask: `keep`, its paint becomes the selection (none where there's
    /// none); otherwise the selection stays as it was. Its layer and the steps painted on
    /// it go. False if none was on or busy.
    pub fn quick_mask_end(&mut self, keep: bool) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(q) = self.quick_mask.take() else {
            return false;
        };
        if keep && let Some(idx) = self.index_of(q.layer) {
            let (w, h) = (self.width as usize, self.height as usize);
            let ts = TILE_SIZE as i32;
            let mut sel = vec![0u8; w * h];
            for (&(tx, ty), t) in &self.layers[idx].colour().tiles {
                for (r, row) in t.iter().enumerate() {
                    for (c, p) in row.iter().enumerate() {
                        let (x, y) = (tx * ts + c as i32, ty * ts + r as i32);
                        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                            let a = p[3] as f32 / hokusai::fix15::FIX15_ONE as f32;
                            sel[y as usize * w + x as usize] = (a * 255.0).round() as u8;
                        }
                    }
                }
            }
            self.selection = sel.iter().any(|&v| v > 0).then_some(sel);
        } else {
            self.selection = q.was_selection;
        }
        if let Some(idx) = self.index_of(q.layer) {
            self.layers.remove(idx);
        }
        self.undo.retain(|e| !touches(e, q.layer));
        self.redo.retain(|e| !touches(e, q.layer));
        self.active = if self.index_of(q.was_active).is_some() {
            q.was_active
        } else {
            self.layers.last().map_or(0, |l| l.id)
        };
        self.mark_all();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selection_goes_red_and_comes_back_with_what_was_painted() {
        let mut p = Painter::new(100, 80);
        let base = p.add_layer("Art");
        let steps = p.undo.len();
        // a selection of the left half
        let mut sel = vec![0u8; 100 * 80];
        for y in 0..80 {
            for x in 0..50 {
                sel[y * 100 + x] = 255;
            }
        }
        p.restore_selection(&sel);
        let q = p.quick_mask_begin();
        assert_ne!(q, 0);
        assert_eq!(p.active_layer(), q);
        assert_eq!(p.quick_mask_layer(), q);
        assert_eq!(p.quick_mask_begin(), 0, "one at a time");
        assert!(!p.has_selection(), "set aside: it would clip the strokes");
        // red where it was selected
        let l = &p.layers[p.index_of(q).unwrap()];
        assert!(l.colour().tiles.get(&(0, 0)).unwrap()[10][10][3] > 32000);
        // painting on it: the right edge's square too (as a stroke would: an undo step)
        let mut snap = crate::Snapshot::new();
        snap.insert((1, 0), None);
        let mut t = empty_tile();
        for row in t.iter_mut().take(10) {
            for p in &mut row[20..30] {
                *p = premul_fix15([1.0, 0.0, 0.0], 1.0);
            }
        }
        let idx = p.index_of(q).unwrap();
        p.layers[idx].surface.tiles.insert((1, 0), t);
        p.push_undo(Edit::Tiles {
            layer: q,
            snap,
            mask: false,
            drawing: 0,
        });
        assert!(p.quick_mask_end(true));
        assert!(p.index_of(q).is_none(), "its layer goes");
        assert_eq!(p.active_layer(), base);
        assert_eq!(p.undo.len(), steps, "and its strokes leave the undo list");
        let m = p.selection_mask();
        assert_eq!(m[5 * 100 + 10], 255);
        assert_eq!(m[5 * 100 + 64 + 25], 255, "what was painted is selected");
        assert_eq!(m[50 * 100 + 70], 0);
    }

    #[test]
    fn cancelling_keeps_the_selection_and_nothing_painted_means_none() {
        let mut p = Painter::new(64, 64);
        p.add_layer("Art");
        p.select_all();
        let before = p.selection_mask();
        assert_ne!(p.quick_mask_begin(), 0);
        let idx = p.layers.len() - 1;
        p.layers[idx].surface.tiles.clear();
        assert!(p.quick_mask_end(false));
        assert_eq!(p.selection_mask(), before);
        assert_ne!(p.quick_mask_begin(), 0);
        let idx = p.layers.len() - 1;
        p.layers[idx].surface.tiles.clear();
        assert!(p.quick_mask_end(true));
        assert!(!p.has_selection());
        assert!(!p.quick_mask_end(true), "none on");
    }
}
