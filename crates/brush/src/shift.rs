//! Moving whole layers by whole pixels, several at once, as one undo step (Align and
//! distribute, S14-T02): each layer's drawing showing now, its mask, the pixels under its
//! editable strokes (a line layer's base) and a smart layer's placement go along; a text
//! or shape layer's description is given by the app, moved to match. The strokes of a line
//! layer are the app's to move (they're its notes in the history, joined to this step).

use crate::{Edit, LayerProps, Painter, Snapshot, TileMap, lines, shift_tiles, smart};

/// A layer to move, `dx`, `dy` pixels, and (for a text or shape layer) its description
/// moved to match: the app's [`LayerProps`] with `text` / `shape` changed.
#[derive(Debug, Clone)]
pub struct LayerShift {
    pub layer: u32,
    pub dx: i32,
    pub dy: i32,
    pub props: Option<LayerProps>,
}

/// What a whole tile map's change is, as a snapshot of the tiles it changes to (`None`:
/// gone).
fn change_to(before: &TileMap, after: TileMap) -> Snapshot {
    let mut snap = Snapshot::new();
    for k in before.keys() {
        if !after.contains_key(k) {
            snap.insert(*k, None);
        }
    }
    for (k, t) in after {
        if before.get(&k) != Some(&t) {
            snap.insert(k, Some(t));
        }
    }
    snap
}

impl Painter {
    /// The box of layer `id`'s painted pixels on the drawing showing, `[x0, y0, x1, y1)`
    /// (the selection doesn't matter). None: nothing painted, or no such layer.
    pub fn layer_box(&self, id: u32) -> Option<[i64; 4]> {
        let l = self.layers.iter().find(|l| l.id == id)?;
        // (while its mask is being painted, the colour is the one put aside)
        let tiles = if l.editing_mask {
            &l.mask.as_ref()?.tiles
        } else {
            &l.surface.tiles
        };
        let (x0, y0, x1, y1) = smart::tiles_box(tiles)?;
        Some([x0, y0, x1 + 1, y1 + 1])
    }

    /// Whether layer `id` can be moved by [`Painter::shift_layers`]: there, not locked, not
    /// an adjustment, a fill (it fills the canvas), a live copy (it follows its source) or
    /// a linked picture (it's drawn from its file).
    pub fn can_shift(&self, id: u32) -> bool {
        self.layers.iter().any(|l| {
            l.id == id
                && !l.props.locked
                && l.props.adjust.is_none()
                && l.props.fill.is_empty()
                && l.props.copy_of == 0
                && l.props.link.is_empty()
        })
    }

    /// Move each layer of `moves` by its `dx`, `dy` (whole pixels; what goes off the canvas
    /// is cut, as a canvas size change cuts it): one undo step. Layers that can't be moved
    /// ([`Painter::can_shift`]) and moves of nothing are left out. False when nothing moved
    /// (or the painter is busy).
    pub fn shift_layers(&mut self, moves: &[LayerShift]) -> bool {
        if !self.idle() {
            return false;
        }
        let moves: Vec<&LayerShift> = moves
            .iter()
            .filter(|m| (m.dx, m.dy) != (0, 0) && self.can_shift(m.layer))
            .collect();
        if moves.is_empty() {
            return false;
        }
        self.stop_mask_editing();
        self.ensure_drawings();
        let (w, h) = (self.width, self.height);
        let mut edits = Vec::new();
        for m in moves {
            let Some(li) = self.index_of(m.layer) else {
                continue;
            };
            let l = &self.layers[li];
            let (dx, dy) = (m.dx, m.dy);
            let colour = change_to(
                &l.surface.tiles,
                shift_tiles(&l.surface.tiles, dx, dy, w, h),
            );
            if !colour.is_empty() {
                edits.push(Edit::Tiles {
                    layer: l.id,
                    snap: colour,
                    mask: false,
                    drawing: l.drawing,
                });
            }
            if let Some(mask) = &l.mask {
                let snap = change_to(&mask.tiles, shift_tiles(&mask.tiles, dx, dy, w, h));
                if !snap.is_empty() {
                    edits.push(Edit::Tiles {
                        layer: l.id,
                        snap,
                        mask: true,
                        drawing: l.drawing,
                    });
                }
            }
            // the pixels under its editable strokes go with them
            if let Some(b) = self.bases.get(&l.drawing) {
                let moved = lines::transform_base(
                    b,
                    |t| shift_tiles(t, dx, dy, w, h),
                    |k| lines::moved_keys(k, w, h, w, h, dx, dy, false),
                );
                let mut snap: lines::BaseSnap = b.keys().map(|k| (*k, None)).collect();
                snap.extend(moved.into_iter().map(|(k, t)| (k, Some(t))));
                edits.push(Edit::Base {
                    drawing: l.drawing,
                    snap,
                });
            }
            // the description (text, shape), and a smart layer's placement
            let mut props = m.props.clone().unwrap_or_else(|| l.props.clone());
            if let Some(sm) = &l.props.smart {
                props.smart = Some(smart::SmartRef(std::sync::Arc::new(
                    sm.0.translated(dx as f32, dy as f32),
                )));
            }
            if props != l.props {
                edits.push(Edit::Props { layer: l.id, props });
            }
        }
        if edits.is_empty() {
            return false;
        }
        // (the step the text and line tools take: a moved text stays text, moved strokes
        // stay editable)
        let inv = self.apply(Edit::Batch(edits));
        self.push_step(inv);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted(p: &mut Painter, x0: usize, y0: usize, x1: usize, y1: usize) {
        let (w, h) = (p.width() as usize, p.height() as usize);
        let mut cov = vec![0u8; w * h];
        for y in y0..y1 {
            for x in x0..x1 {
                cov[y * w + x] = 255;
            }
        }
        assert!(p.fill_mask(&cov, [200, 30, 30], 1.0));
    }

    fn mv(layer: u32, dx: i32, dy: i32) -> LayerShift {
        LayerShift {
            layer,
            dx,
            dy,
            props: None,
        }
    }

    #[test]
    fn layers_move_together_in_one_step() {
        let mut p = Painter::new(200, 100);
        let a = p.active_layer();
        painted(&mut p, 10, 10, 30, 30);
        let b = p.add_layer("B");
        painted(&mut p, 100, 50, 120, 60);
        assert_eq!(p.layer_box(a), Some([10, 10, 30, 30]));
        assert_eq!(p.layer_box(b), Some([100, 50, 120, 60]));
        assert!(p.shift_layers(&[mv(a, 5, 20), mv(b, -40, 0)]));
        assert_eq!(p.layer_box(a), Some([15, 30, 35, 50]));
        assert_eq!(p.layer_box(b), Some([60, 50, 80, 60]));
        // one undo puts both back
        assert!(p.undo());
        assert_eq!(p.layer_box(a), Some([10, 10, 30, 30]));
        assert_eq!(p.layer_box(b), Some([100, 50, 120, 60]));
        assert!(p.redo());
        assert_eq!(p.layer_box(a), Some([15, 30, 35, 50]));
        // nothing to move: no step
        assert!(!p.shift_layers(&[mv(a, 0, 0)]));
    }

    #[test]
    fn the_selection_stays_and_locked_layers_stay_put() {
        let mut p = Painter::new(100, 100);
        let a = p.active_layer();
        painted(&mut p, 10, 10, 20, 20);
        let mut sel = vec![0u8; 100 * 100];
        sel[50 * 100 + 50] = 255;
        p.restore_selection(&sel);
        assert!(p.shift_layers(&[mv(a, 10, 0)]));
        assert_eq!(p.selection_mask(), sel, "the selection isn't touched");
        let mut props = p.layers()[0].props.clone();
        props.locked = true;
        p.set_layer_props(a, props, true);
        assert!(!p.can_shift(a));
        assert!(!p.shift_layers(&[mv(a, 10, 0)]));
    }
}
