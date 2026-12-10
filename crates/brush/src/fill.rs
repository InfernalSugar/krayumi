//! Fill layers: a solid colour, a gradient, a pattern, or speed or focus lines
//! ([`crate::speed_lines`]) over the whole canvas, kept editable. The app describes the fill (`LayerProps::fill`, kept as given) and hands the
//! engine its numbers ([`Fill`]); the engine draws the layer's pixels from them. The
//! layer has a mask, which tools paint on, so the fill can be shown in places only.
//! Painting on its colour any other way turns it into a plain layer (undo brings the fill
//! back), as for text.

use hokusai::TILE_SIZE;
use hokusai::tile::empty_tile;

use crate::gradient::{Ramp, Shape, dithered};
use crate::layers::premul_fix15;
use crate::speed_lines::{SpeedLines, lines_tiles};
use crate::style::PatternKind;
use crate::{Edit, Layer, LayerProps, Painter, Snapshot, TileKey, TileMap, UndoSurface};

/// What a fill layer fills with. Colours are the project's (sRGB or Display P3), 0–1.
// (a gradient's stops are kept in place, ~0.5 KB, so a fill stays a plain copy)
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// one colour all over
    Colour([f32; 3]),
    /// a gradient's colours and opacities: across the canvas along `angle` (degrees,
    /// 0 = left to right, 90 = bottom to top) for Linear; out from the middle for the
    /// others (Radial to the corners; Reflected, Diamond to the edges along `angle`; Angle
    /// round it, starting at `angle`); dithered or not
    Gradient {
        ramp: Ramp,
        angle: f32,
        shape: Shape,
        dither: bool,
    },
    /// `colour` in a pattern of `scale` px cells, over `back` (None: see-through)
    Pattern {
        kind: PatternKind,
        scale: f32,
        colour: [f32; 3],
        back: Option<[f32; 3]>,
    },
    /// speed or focus lines in `colour`, see-through between them
    Lines { lines: SpeedLines, colour: [f32; 3] },
}

impl Fill {
    /// Canvas pixel (x, y)'s colour and alpha (0–1).
    fn at(&self, x: f32, y: f32, w: f32, h: f32) -> ([f32; 3], f32) {
        match *self {
            Fill::Colour(c) => (c, 1.0),
            Fill::Gradient {
                ramp,
                angle,
                shape,
                dither,
            } => {
                let (cx, cy) = (w / 2.0, h / 2.0);
                let a = angle.to_radians();
                let (dx, dy) = (a.cos(), -a.sin());
                // (half the canvas along the angle; the corners for a circle)
                let span = (dx.abs() * w + dy.abs() * h).max(1.0) / 2.0;
                let (from, to) = match shape {
                    Shape::Linear => (
                        (cx - dx * span, cy - dy * span),
                        (cx + dx * span, cy + dy * span),
                    ),
                    Shape::Radial => {
                        let r = (cx * cx + cy * cy).sqrt().max(1.0);
                        ((cx, cy), (cx + dx * r, cy + dy * r))
                    }
                    _ => ((cx, cy), (cx + dx * span, cy + dy * span)),
                };
                let (c, al) = ramp.sample(shape.t_at(from, to, x, y));
                let c = if dither {
                    dithered(c, x.floor() as i64, y.floor() as i64)
                } else {
                    c
                };
                (c, al)
            }
            Fill::Pattern {
                kind,
                scale,
                colour,
                back,
            } => {
                let k = kind.cover(x, y, scale.clamp(2.0, 400.0));
                match back {
                    Some(b) => ([0, 1, 2].map(|i| b[i] + (colour[i] - b[i]) * k), 1.0),
                    None => (colour, k),
                }
            }
            // (drawn as shapes: `fill_tiles`)
            Fill::Lines { colour, .. } => (colour, 0.0),
        }
    }
}

/// The fill's tiles over a `w`×`h` canvas.
pub fn fill_tiles(fill: &Fill, w: u32, h: u32) -> TileMap {
    if let Fill::Lines { lines, colour } = fill {
        return lines_tiles(lines, *colour, w, h);
    }
    let ts = TILE_SIZE as i32;
    let (cols, rows) = ((w as i32 + ts - 1) / ts, (h as i32 + ts - 1) / ts);
    let (fw, fh) = (w as f32, h as f32);
    let mut out = TileMap::new();
    for ty in 0..rows {
        for tx in 0..cols {
            let mut t = empty_tile();
            let mut any = false;
            for (r, row) in t.iter_mut().enumerate() {
                let y = ty * ts + r as i32;
                if y >= h as i32 {
                    break;
                }
                for (c, p) in row.iter_mut().enumerate() {
                    let x = tx * ts + c as i32;
                    if x >= w as i32 {
                        break;
                    }
                    let (col, a) = fill.at(x as f32 + 0.5, y as f32 + 0.5, fw, fh);
                    *p = premul_fix15(col, a);
                    any |= p[3] != 0;
                }
            }
            if any {
                out.insert((tx, ty), t);
            }
        }
    }
    out
}

/// A fill layer's settings being changed live: the layer, and its tiles and settings
/// from before.
pub(crate) struct FillEdit {
    layer: u32,
    before: (TileMap, LayerProps),
}

impl Painter {
    /// Add a fill layer above the active one, with a mask (which tools then paint on).
    /// `spec` is the app's own description of `fill`, kept as given. Returns its id (0:
    /// busy or no room for another layer). One undo step.
    pub fn add_fill_layer(&mut self, name: &str, fill: &Fill, spec: &str) -> u32 {
        if !self.idle() || self.layers.len() >= self.layer_cap() {
            return 0;
        }
        self.stop_mask_editing();
        let id = self.next_id;
        self.next_id += 1;
        let index = self
            .index_of(self.active)
            .map_or(self.layers.len(), |i| i + 1);
        let name = if name.trim().is_empty() {
            format!("Fill {id}")
        } else {
            name.chars().take(60).collect()
        };
        let mut props = LayerProps::named(name);
        props.fill = spec.to_string();
        let mut layer = Layer::new(id, props);
        layer.surface.tiles = fill_tiles(fill, self.width, self.height);
        layer.drawing = self.next_drawing;
        self.next_drawing += 1;
        layer.group = index
            .checked_sub(1)
            .and_then(|i| self.layers.get(i))
            .map_or(0, |l| l.group);
        layer.mask = Some(UndoSurface::default());
        layer.set_editing(true);
        self.perform(Edit::Insert {
            index,
            layer: Box::new(layer),
        });
        self.active = id;
        id
    }

    /// The fill layer whose settings are being changed (0: none).
    pub fn fill_layer(&self) -> u32 {
        self.fill_editing.as_ref().map_or(0, |f| f.layer)
    }

    /// Show fill layer `id` with these settings (no undo step yet: see
    /// [`Self::fill_commit`]). False if it isn't a fill layer, or busy with another.
    pub fn fill_preview(&mut self, id: u32, fill: &Fill, spec: &str) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.fill.is_empty() {
            return false;
        }
        match &self.fill_editing {
            Some(f) if f.layer != id => return false,
            Some(_) => {}
            None => {
                if !self.idle() {
                    return false;
                }
                let l = &self.layers[idx];
                self.fill_editing = Some(FillEdit {
                    layer: id,
                    before: (l.colour().tiles.clone(), l.props.clone()),
                });
            }
        }
        let tiles = fill_tiles(fill, self.width, self.height);
        let l = &mut self.layers[idx];
        let s = l.colour_mut();
        let old = std::mem::replace(&mut s.tiles, tiles);
        let keys: Vec<TileKey> = old.keys().chain(s.tiles.keys()).copied().collect();
        s.dirty.extend(keys);
        l.props.fill = spec.to_string();
        self.mark_layer(idx);
        true
    }

    /// Keep the settings previewed: one undo step. False if nothing changed.
    pub fn fill_commit(&mut self) -> bool {
        let Some(f) = self.fill_editing.take() else {
            return false;
        };
        let Some(idx) = self.index_of(f.layer) else {
            return false;
        };
        let (tiles, props) = f.before;
        let l = &self.layers[idx];
        if l.props.fill == props.fill && l.colour().tiles == tiles {
            return false;
        }
        let mut snap: Snapshot = l.colour().tiles.keys().map(|k| (*k, None)).collect();
        snap.extend(tiles.into_iter().map(|(k, v)| (k, Some(v))));
        // (`mask: false`: the colour's tiles, wherever they wait while the mask is painted)
        self.push_step(Edit::Batch(vec![
            Edit::Tiles {
                layer: f.layer,
                snap,
                mask: false,
                drawing: 0,
            },
            Edit::Props {
                layer: f.layer,
                props,
            },
        ]));
        true
    }

    /// Drop the settings previewed: the layer goes back to how it was.
    pub fn fill_cancel(&mut self) {
        let Some(f) = self.fill_editing.take() else {
            return;
        };
        let Some(idx) = self.index_of(f.layer) else {
            return;
        };
        let (tiles, props) = f.before;
        let l = &mut self.layers[idx];
        let s = l.colour_mut();
        let old = std::mem::replace(&mut s.tiles, tiles);
        let keys: Vec<TileKey> = old.keys().chain(s.tiles.keys()).copied().collect();
        s.dirty.extend(keys);
        l.props = props;
        self.mark_layer(idx);
    }

    /// Draw fill layer `id` again over the canvas as it is now (after a canvas size), as
    /// one undo step. False if busy, unchanged or not a fill layer.
    pub fn fill_redraw(&mut self, id: u32, fill: &Fill) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if !self.idle() || self.layers[idx].props.fill.is_empty() {
            return false;
        }
        let tiles = fill_tiles(fill, self.width, self.height);
        let s = self.layers[idx].colour_mut();
        if s.tiles == tiles {
            return false;
        }
        let mut snap: Snapshot = tiles.keys().map(|k| (*k, None)).collect();
        let old = std::mem::replace(&mut s.tiles, tiles);
        let keys: Vec<TileKey> = old.keys().chain(s.tiles.keys()).copied().collect();
        s.dirty.extend(keys);
        snap.extend(old.into_iter().map(|(k, v)| (k, Some(v))));
        self.push_step(Edit::Tiles {
            layer: id,
            snap,
            mask: false,
            drawing: 0,
        });
        self.mark_layer(idx);
        true
    }

    /// Turn a fill layer into a plain one (one undo step). False if it isn't one.
    pub fn rasterize_fill(&mut self, id: u32) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.fill.is_empty() {
            return false;
        }
        let before = self.layers[idx].props.clone();
        self.layers[idx].props.fill.clear();
        self.push_step(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// Set a layer's fill description without an undo step (opening a project: its
    /// pixels come from the file).
    pub fn set_fill_silent(&mut self, id: u32, spec: &str) -> bool {
        match self.layer_mut(id) {
            Some(l) if l.props.adjust.is_none() => {
                l.props.fill = spec.to_string();
                true
            }
            _ => false,
        }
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

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02)
    }

    #[test]
    fn a_colour_fill_covers_the_canvas_and_paints_on_its_mask() {
        let mut p = Painter::new(100, 70);
        let id = p.add_fill_layer("", &Fill::Colour([1.0, 0.0, 0.0]), "{\"kind\":\"colour\"}");
        assert_ne!(id, 0);
        let l = &p.layers[p.index_of(id).unwrap()];
        assert!(l.editing_mask, "tools paint on its mask");
        assert_eq!(l.props.fill, "{\"kind\":\"colour\"}");
        for (x, y) in [(0, 0), (99, 69), (50, 35)] {
            let (c, a) = unpremul_srgb(px(&p, id, x, y));
            assert!(close(c, [1.0, 0.0, 0.0]) && a > 0.99, "{x},{y}");
        }
        // nothing past the canvas
        assert_eq!(px(&p, id, 100, 0), [0; 4]);
        // undo takes the layer away
        assert!(p.undo());
        assert!(p.index_of(id).is_none());
    }

    #[test]
    fn gradients_run_along_their_angle_or_out_from_the_middle() {
        let mut p = Painter::new(200, 100);
        let bw = Ramp::two([0.0; 3], 1.0, [1.0; 3], 1.0);
        let g = Fill::Gradient {
            ramp: bw,
            angle: 0.0,
            shape: Shape::Linear,
            dither: false,
        };
        let id = p.add_fill_layer("G", &g, "g");
        let (l, _) = unpremul_srgb(px(&p, id, 2, 50));
        let (r, _) = unpremul_srgb(px(&p, id, 197, 50));
        assert!(l[0] < 0.05 && r[0] > 0.95, "{l:?} {r:?}");
        // 90°: bottom to top (dark at the bottom)
        let up = Fill::Gradient {
            ramp: bw,
            angle: 90.0,
            shape: Shape::Linear,
            dither: false,
        };
        assert!(p.fill_preview(id, &up, "up"));
        assert!(p.fill_commit());
        let (b, _) = unpremul_srgb(px(&p, id, 100, 98));
        let (t, _) = unpremul_srgb(px(&p, id, 100, 1));
        assert!(b[0] < 0.05 && t[0] > 0.95, "{b:?} {t:?}");
        let radial = Fill::Gradient {
            ramp: bw,
            angle: 0.0,
            shape: Shape::Radial,
            dither: false,
        };
        assert!(p.fill_preview(id, &radial, "r"));
        let (m, _) = unpremul_srgb(px(&p, id, 100, 50));
        let (c, _) = unpremul_srgb(px(&p, id, 0, 0));
        assert!(m[0] < 0.05 && c[0] > 0.9, "{m:?} {c:?}");
        // reflected: dark in the middle, light at both sides; diamond and angle from the
        // middle too
        for (shape, mid, edge) in [
            (Shape::Reflected, (100, 51), (1, 50)),
            (Shape::Diamond, (100, 51), (199, 50)),
            // (round the middle from the right: just below it starts, just above it ends)
            (Shape::Angle, (190, 51), (190, 48)),
        ] {
            let f = Fill::Gradient {
                ramp: bw,
                angle: 0.0,
                shape,
                dither: true,
            };
            assert!(p.fill_preview(id, &f, "x"));
            let (m, _) = unpremul_srgb(px(&p, id, mid.0, mid.1));
            let (e, _) = unpremul_srgb(px(&p, id, edge.0, edge.1));
            assert!(e[0] > m[0] + 0.15, "{shape:?}: {m:?} {e:?}");
        }
    }

    #[test]
    fn a_pattern_without_a_back_is_see_through_between() {
        let mut p = Painter::new(64, 64);
        let f = Fill::Pattern {
            kind: PatternKind::Checks,
            scale: 8.0,
            colour: [0.0, 0.0, 1.0],
            back: None,
        };
        let id = p.add_fill_layer("P", &f, "p");
        let a = px(&p, id, 2, 2)[3];
        let b = px(&p, id, 10, 2)[3];
        assert!(a == 0 || b == 0, "one of two neighbouring checks is empty");
        assert_ne!(a, b);
        let backed = Fill::Pattern {
            kind: PatternKind::Checks,
            scale: 8.0,
            colour: [0.0, 0.0, 1.0],
            back: Some([1.0; 3]),
        };
        assert!(p.fill_preview(id, &backed, "pb"));
        assert!(px(&p, id, 2, 2)[3] > 32000 && px(&p, id, 10, 2)[3] > 32000);
    }

    #[test]
    fn changing_the_fill_is_one_undo_step_and_cancel_puts_it_back() {
        let mut p = Painter::new(40, 40);
        let red = Fill::Colour([1.0, 0.0, 0.0]);
        let id = p.add_fill_layer("F", &red, "red");
        let blue = Fill::Colour([0.0, 0.0, 1.0]);
        // previews stay off the undo list
        assert!(p.fill_preview(id, &Fill::Colour([0.0, 1.0, 0.0]), "green"));
        assert!(p.fill_preview(id, &blue, "blue"));
        assert_eq!(p.fill_layer(), id);
        assert!(p.fill_commit());
        assert_eq!(p.fill_layer(), 0);
        let (c, _) = unpremul_srgb(px(&p, id, 5, 5));
        assert!(close(c, [0.0, 0.0, 1.0]));
        assert!(p.undo());
        let (c, _) = unpremul_srgb(px(&p, id, 5, 5));
        assert!(close(c, [1.0, 0.0, 0.0]));
        assert_eq!(p.layers[p.index_of(id).unwrap()].props.fill, "red");
        assert!(p.redo());
        assert_eq!(p.layers[p.index_of(id).unwrap()].props.fill, "blue");
        // cancel
        assert!(p.fill_preview(id, &red, "red"));
        p.fill_cancel();
        let (c, _) = unpremul_srgb(px(&p, id, 5, 5));
        assert!(close(c, [0.0, 0.0, 1.0]));
        assert_eq!(p.layers[p.index_of(id).unwrap()].props.fill, "blue");
        // the same settings again: no step
        assert!(p.fill_preview(id, &blue, "blue"));
        assert!(!p.fill_commit());
    }

    #[test]
    fn a_plain_layer_is_not_a_fill_and_rasterize_keeps_the_pixels() {
        let mut p = Painter::new(40, 40);
        let plain = p.add_layer("plain");
        assert!(!p.fill_preview(plain, &Fill::Colour([1.0; 3]), "x"));
        let id = p.add_fill_layer("F", &Fill::Colour([1.0, 0.0, 0.0]), "red");
        let before = px(&p, id, 3, 3);
        assert!(p.rasterize_fill(id));
        assert!(p.layers[p.index_of(id).unwrap()].props.fill.is_empty());
        assert_eq!(px(&p, id, 3, 3), before);
        assert!(p.undo());
        assert_eq!(p.layers[p.index_of(id).unwrap()].props.fill, "red");
    }

    #[test]
    fn speed_lines_are_drawn_again_as_they_change_and_rasterize_keeps_them() {
        use crate::speed_lines::SpeedLines;
        let tiles = |p: &Painter, id: u32| p.layers[p.index_of(id).unwrap()].colour().tiles.clone();
        let mut p = Painter::new(300, 200);
        let lines = SpeedLines {
            centre: [150.0, 100.0],
            rx: 50.0,
            ry: 30.0,
            count: 60,
            width: 8.0,
            ..Default::default()
        };
        let f = Fill::Lines {
            lines,
            colour: [0.0; 3],
        };
        let id = p.add_fill_layer("Focus", &f, "a");
        // the layer is the lines as drawn on their own, see-through between them
        assert_eq!(tiles(&p, id), fill_tiles(&f, 300, 200));
        assert_eq!(px(&p, id, 150, 100)[3], 0, "the empty middle");
        // a handle dragged: drawn again each move, kept as one step
        let moved = |x: f32| Fill::Lines {
            lines: SpeedLines {
                centre: [x, 100.0],
                ..lines
            },
            colour: [0.0; 3],
        };
        assert!(p.fill_preview(id, &moved(170.0), "b"));
        assert!(p.fill_preview(id, &moved(190.0), "c"));
        assert_eq!(tiles(&p, id), fill_tiles(&moved(190.0), 300, 200));
        assert_ne!(tiles(&p, id), fill_tiles(&f, 300, 200));
        assert!(p.fill_commit());
        assert!(p.undo());
        assert_eq!(tiles(&p, id), fill_tiles(&f, 300, 200));
        assert!(p.redo());
        // made plain pixels: exactly what was shown
        let shown = tiles(&p, id);
        assert!(p.rasterize_fill(id));
        assert!(p.layers[p.index_of(id).unwrap()].props.fill.is_empty());
        assert_eq!(tiles(&p, id), shown);
    }
}
