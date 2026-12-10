//! Pixel art (S14-T10): whole pixels, no smoothing.
//!
//! - [`line_pixels`]: the pixels of a straight line (Bresenham), so a fast drag leaves no
//!   gaps;
//! - [`pixel_perfect`]: the "doubled corners" taken out of a path (an L of three pixels
//!   where a diagonal step was meant), as pixel artists clean their lines by hand and
//!   Aseprite's pixel-perfect pencil does;
//! - [`bayer`]: the 4 × 4 ordered-dither pattern, for dithering brushes and fills;
//! - [`Painter::set_pixels`]: square pixels of a colour (or dithered between two, or erased)
//!   at points of the active layer, exactly: one undo step;
//! - [`Painter::set_nearest`]: transforms of lifted pixels take the nearest pixel, not a
//!   blend, so scaled and turned pixel art stays crisp.

use std::collections::{HashMap, HashSet};

use hokusai::TILE_SIZE;
use hokusai::tile::empty_tile;

use super::{Edit, Painter, Snapshot, TileKey};
use crate::layers::premul_fix15;

/// The pixels from `a` to `b` (both ends in), each touching the last by a side or a
/// corner.
pub fn line_pixels(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x, mut y) = a;
    let dx = (b.0 - a.0).abs();
    let dy = -(b.1 - a.1).abs();
    let sx = if a.0 < b.0 { 1 } else { -1 };
    let sy = if a.1 < b.1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut out = Vec::with_capacity((dx - dy + 1) as usize);
    loop {
        out.push((x, y));
        if (x, y) == b {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    out
}

/// A path through pixels (each touching the last) with its doubled corners taken out: a
/// pixel between two that touch each other diagonally, and touching each by a side, goes.
/// Repeated pixels go too.
pub fn pixel_perfect(path: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(path.len());
    for &p in path {
        if out.last() == Some(&p) {
            continue;
        }
        out.push(p);
        let n = out.len();
        if n >= 3 {
            let (a, b, c) = (out[n - 3], out[n - 2], out[n - 1]);
            let side = |p: (i32, i32), q: (i32, i32)| (p.0 - q.0).abs() + (p.1 - q.1).abs() == 1;
            let corner = (a.0 - c.0).abs() == 1 && (a.1 - c.1).abs() == 1;
            if corner && side(a, b) && side(b, c) {
                out.remove(n - 2);
            }
        }
    }
    out
}

/// The 4 × 4 Bayer matrix's level (0–15) at a pixel: a pixel is "on" at dither level `k`
/// (0–16) when its level is under `k`.
pub fn bayer(x: i32, y: i32) -> u8 {
    const M: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    M[y.rem_euclid(4) as usize][x.rem_euclid(4) as usize]
}

/// What [`Painter::set_pixels`] puts down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PixelPaint {
    Colour([u8; 3]),
    /// clear
    Erase,
    /// `a` where the Bayer pattern is under `level` (0–16), else `b` (None: left as it is)
    Dither {
        a: [u8; 3],
        b: Option<[u8; 3]>,
        level: u8,
    },
}

impl Painter {
    /// Transforms of lifted pixels (and the like) take the nearest pixel (`true`: pixel
    /// art) or blend between them.
    pub fn set_nearest(&mut self, on: bool) {
        self.nearest = on;
    }

    pub fn nearest(&self) -> bool {
        self.nearest
    }

    /// Square pixels `size` wide (centred on each point; even sizes lean up and left) of
    /// `paint` on the active layer, exactly (no blending, no soft edges). The selection,
    /// alpha lock and a locked layer apply; wrap-around wraps them. One undo step; false if
    /// nothing changed.
    pub fn set_pixels(&mut self, pts: &[(i32, i32)], size: u32, paint: PixelPaint) -> bool {
        let (w, h) = (self.width as i32, self.height as i32);
        if self.stroking.is_some() || !self.idle() || pts.is_empty() {
            return false;
        }
        let active = self.active;
        let Some(li) = self.index_of(active) else {
            return false;
        };
        if self.layers[li].props.locked || !self.shown(li) {
            return false;
        }
        let alpha_lock = self.layers[li].props.alpha_lock;
        if alpha_lock && paint == PixelPaint::Erase {
            return false;
        }
        let size = size.clamp(1, 256) as i32;
        let lo = -(size - 1) / 2 - (size - 1) % 2;
        let wrap = self.wrap;
        let mut cells: HashSet<(i32, i32)> = HashSet::new();
        for &(px, py) in pts {
            for dy in 0..size {
                for dx in 0..size {
                    let (mut x, mut y) = (px + lo + dx, py + lo + dy);
                    if wrap {
                        x = x.rem_euclid(w);
                        y = y.rem_euclid(h);
                    }
                    if x >= 0 && y >= 0 && x < w && y < h {
                        cells.insert((x, y));
                    }
                }
            }
        }
        let sel = self.selection.as_ref();
        let ts = TILE_SIZE as i32;
        let mut by_tile: HashMap<TileKey, Vec<(i32, i32)>> = HashMap::new();
        for (x, y) in cells {
            if sel.is_some_and(|s| s[(y * w + x) as usize] < 128) {
                continue;
            }
            by_tile.entry((x / ts, y / ts)).or_default().push((x, y));
        }
        let colour = |rgb: [u8; 3]| premul_fix15(rgb.map(|v| v as f32 / 255.0), 1.0);
        let mut snap = Snapshot::new();
        let l = &self.layers[li];
        for (key, list) in by_tile {
            let mut tile = l
                .surface
                .tiles
                .get(&key)
                .cloned()
                .unwrap_or_else(empty_tile);
            let mut changed = false;
            for (x, y) in list {
                let (tx, ty) = ((x - key.0 * ts) as usize, (y - key.1 * ts) as usize);
                let d = tile[ty][tx];
                let out = match paint {
                    PixelPaint::Colour(c) => colour(c),
                    PixelPaint::Erase => [0; 4],
                    PixelPaint::Dither { a, b, level } => {
                        if bayer(x, y) < level {
                            colour(a)
                        } else {
                            match b {
                                Some(b) => colour(b),
                                None => continue,
                            }
                        }
                    }
                };
                // (alpha lock: only where there's paint already)
                if alpha_lock && d[3] == 0 {
                    continue;
                }
                if out != d {
                    tile[ty][tx] = out;
                    changed = true;
                }
            }
            if changed {
                snap.insert(key, Some(tile));
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: active,
            mask: self.editing_mask(active),
            snap,
        });
        true
    }

    /// A picture (straight RGBA8, `w` × `h`) laid over the active layer with its top-left at
    /// (`x0`, `y0`), at `opacity`: an image hose's leaves, say. The selection, alpha lock
    /// and a locked layer apply. One undo step; false if nothing changed.
    pub fn paint_image(
        &mut self,
        x0: i32,
        y0: i32,
        w: u32,
        h: u32,
        rgba: &[u8],
        opacity: f32,
    ) -> bool {
        let (cw, ch) = (self.width as i32, self.height as i32);
        if self.stroking.is_some() || !self.idle() || rgba.len() != (w * h * 4) as usize {
            return false;
        }
        let active = self.active;
        let Some(li) = self.index_of(active) else {
            return false;
        };
        if self.layers[li].props.locked || !self.shown(li) {
            return false;
        }
        let alpha_lock = self.layers[li].props.alpha_lock;
        let opacity = opacity.clamp(0.0, 1.0);
        let sel = self.selection.as_ref();
        let ts = TILE_SIZE as i32;
        let mut by_tile: HashMap<TileKey, Vec<(i32, i32, usize)>> = HashMap::new();
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                if rgba[i + 3] == 0 {
                    continue;
                }
                let (cx, cy) = (x0 + x, y0 + y);
                if cx < 0 || cy < 0 || cx >= cw || cy >= ch {
                    continue;
                }
                by_tile
                    .entry((cx / ts, cy / ts))
                    .or_default()
                    .push((cx, cy, i));
            }
        }
        let mut snap = Snapshot::new();
        let l = &self.layers[li];
        for (key, list) in by_tile {
            let mut tile = l
                .surface
                .tiles
                .get(&key)
                .cloned()
                .unwrap_or_else(empty_tile);
            let mut changed = false;
            for (cx, cy, i) in list {
                let s = sel.map_or(1.0, |m| m[(cy * cw + cx) as usize] as f32 / 255.0);
                let a = rgba[i + 3] as f32 / 255.0 * opacity * s;
                if a <= 0.0 {
                    continue;
                }
                let (tx, ty) = ((cx - key.0 * ts) as usize, (cy - key.1 * ts) as usize);
                let d = tile[ty][tx];
                if alpha_lock && d[3] == 0 {
                    continue;
                }
                let c = [rgba[i], rgba[i + 1], rgba[i + 2]].map(|v| v as f32 / 255.0);
                let src = premul_fix15(c, a);
                let mut out = crate::layers::merge_pixel(d, src, 1.0, crate::Blend::Normal);
                if alpha_lock {
                    let (c, _) = crate::layers::unpremul_srgb(out);
                    out = premul_fix15(c, crate::layers::unpremul_srgb(d).1);
                }
                if out != d {
                    tile[ty][tx] = out;
                    changed = true;
                }
            }
            if changed {
                snap.insert(key, Some(tile));
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: active,
            mask: self.editing_mask(active),
            snap,
        });
        true
    }

    /// A region of layer `layer` set to `rgba` (straight RGBA8, `w` × `h`, top-left at
    /// `x0`, `y0`), pixel for pixel (no blending): thick paint's colour, height and light
    /// written back. One undo step; false if nothing changed.
    pub fn replace_region(
        &mut self,
        layer: u32,
        x0: i32,
        y0: i32,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) -> bool {
        let (cw, ch) = (self.width as i32, self.height as i32);
        if self.stroking.is_some() || !self.idle() || rgba.len() != (w * h * 4) as usize {
            return false;
        }
        let Some(li) = self.index_of(layer) else {
            return false;
        };
        let ts = TILE_SIZE as i32;
        let mut by_tile: HashMap<TileKey, Vec<(i32, i32, usize)>> = HashMap::new();
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let (cx, cy) = (x0 + x, y0 + y);
                if cx < 0 || cy < 0 || cx >= cw || cy >= ch {
                    continue;
                }
                by_tile.entry((cx / ts, cy / ts)).or_default().push((
                    cx,
                    cy,
                    ((y as u32 * w + x as u32) * 4) as usize,
                ));
            }
        }
        let mut snap = Snapshot::new();
        let l = &self.layers[li];
        for (key, list) in by_tile {
            let had = l.surface.tiles.get(&key).cloned();
            let mut tile = had.clone().unwrap_or_else(empty_tile);
            let mut changed = false;
            for (cx, cy, i) in list {
                let (tx, ty) = ((cx - key.0 * ts) as usize, (cy - key.1 * ts) as usize);
                let c = [rgba[i], rgba[i + 1], rgba[i + 2]].map(|v| v as f32 / 255.0);
                let out = if rgba[i + 3] == 0 {
                    [0; 4]
                } else {
                    premul_fix15(c, rgba[i + 3] as f32 / 255.0)
                };
                if out != tile[ty][tx] {
                    tile[ty][tx] = out;
                    changed = true;
                }
            }
            if changed {
                snap.insert(key, Some(tile));
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer,
            mask: false,
            snap,
        });
        true
    }

    /// The colours used in every drawing of the project (at most `max`; more: None).
    pub fn colours_used(&mut self, max: usize) -> Option<std::collections::BTreeSet<[u8; 3]>> {
        self.ensure_drawings();
        let mut out = std::collections::BTreeSet::new();
        let tiles = self
            .layers
            .iter()
            .filter(|l| l.drawing != 0)
            .map(|l| &l.surface.tiles)
            .chain(self.cels.values());
        for t in tiles {
            for px in t.values() {
                for p in px.iter().flatten() {
                    if p[3] == 0 {
                        continue;
                    }
                    let (c, _) = crate::layers::unpremul_srgb(*p);
                    out.insert(c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8));
                    if out.len() > max {
                        return None;
                    }
                }
            }
        }
        Some(out)
    }

    /// Every pixel in every drawing of the project (all layers, every frame, kept or
    /// showing) whose colour is one of `pairs`' first made its second, at once (so a swap of
    /// two colours doesn't run one into the other). An indexed palette's colour changed:
    /// one undo step. Returns how many pixels changed.
    pub fn recolour_all(&mut self, pairs: &[([u8; 3], [u8; 3])]) -> usize {
        if pairs.is_empty() || !self.idle() {
            return 0;
        }
        self.stop_mask_editing();
        self.ensure_drawings();
        let map: HashMap<[u8; 3], [u8; 3]> =
            pairs.iter().copied().filter(|(a, b)| a != b).collect();
        if map.is_empty() {
            return 0;
        }
        let mut n = 0usize;
        let mut recolour = |t: &crate::TileMap| -> Option<crate::TileMap> {
            let mut changed = false;
            let out: crate::TileMap = t
                .iter()
                .map(|(k, px)| {
                    let mut o = px.clone();
                    for p in o.iter_mut().flatten() {
                        if p[3] == 0 {
                            continue;
                        }
                        let (c, a) = crate::layers::unpremul_srgb(*p);
                        let key = c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
                        if let Some(to) = map.get(&key) {
                            *p = premul_fix15(to.map(|v| v as f32 / 255.0), a);
                            changed = true;
                            n += 1;
                        }
                    }
                    (*k, o)
                })
                .collect();
            changed.then_some(out)
        };
        let drawings: Vec<(u32, crate::TileMap)> = self
            .layers
            .iter()
            .filter(|l| l.drawing != 0)
            .map(|l| (l.drawing, &l.surface.tiles))
            .chain(self.cels.iter().map(|(&d, t)| (d, t)))
            .filter_map(|(d, t)| recolour(t).map(|t| (d, t)))
            .collect();
        if drawings.is_empty() {
            return 0;
        }
        self.perform(Edit::Canvas {
            width: self.width,
            height: self.height,
            drawings,
            masks: Vec::new(),
            texts: Vec::new(),
            bases: Vec::new(),
            swaps: Vec::new(),
            colours: None,
        });
        n
    }

    /// Every pixel in every drawing of the project (all layers, every frame, kept or
    /// showing) made its grey: the grey as light as the colour looks (its luminance, so the
    /// same CIE L*), the see-through kept. A greyscale project's "Convert the picture to
    /// greys" (S14-T19): one undo step. Returns how many pixels changed.
    pub fn grey_all(&mut self) -> usize {
        if !self.idle() {
            return 0;
        }
        self.stop_mask_editing();
        self.ensure_drawings();
        let mut n = 0usize;
        let mut grey = |t: &crate::TileMap| -> Option<crate::TileMap> {
            let mut changed = false;
            let out: crate::TileMap = t
                .iter()
                .map(|(k, px)| {
                    let mut o = px.clone();
                    for p in o.iter_mut().flatten() {
                        let g = grey_pixel(*p);
                        if g != *p {
                            *p = g;
                            changed = true;
                            n += 1;
                        }
                    }
                    (*k, o)
                })
                .collect();
            changed.then_some(out)
        };
        let drawings: Vec<(u32, crate::TileMap)> = self
            .layers
            .iter()
            .filter(|l| l.drawing != 0 && !l.props.locked && l.props.adjust.is_none())
            .map(|l| (l.drawing, &l.surface.tiles))
            .chain(self.cels.iter().map(|(&d, t)| (d, t)))
            .filter_map(|(d, t)| grey(t).map(|t| (d, t)))
            .collect();
        if drawings.is_empty() {
            return 0;
        }
        self.perform(Edit::Canvas {
            width: self.width,
            height: self.height,
            drawings,
            masks: Vec::new(),
            texts: Vec::new(),
            bases: Vec::new(),
            swaps: Vec::new(),
            colours: None,
        });
        n
    }

    /// How many steps there are to undo now.
    pub fn undo_count(&self) -> usize {
        self.undo.len()
    }

    /// Every pixel of colour `from` on the drawings shown (all layers that can change) made
    /// `to`: a palette colour swapped everywhere. One undo step; how many pixels changed.
    pub fn swap_colour(&mut self, from: [u8; 3], to: [u8; 3]) -> usize {
        if self.stroking.is_some() || !self.idle() {
            return 0;
        }
        let near = |p: [u16; 4]| -> bool {
            if p[3] == 0 {
                return false;
            }
            let (c, _) = crate::layers::unpremul_srgb(p);
            (0..3).all(|k| ((c[k] * 255.0).round() as i32 - from[k] as i32).abs() <= 1)
        };
        let mut n = 0;
        let mut edits = Vec::new();
        for l in &self.layers {
            if l.props.locked || l.props.adjust.is_some() {
                continue;
            }
            let mut snap = Snapshot::new();
            for (&key, tile) in &l.surface.tiles {
                let mut t = tile.clone();
                let mut changed = false;
                for row in t.iter_mut() {
                    for p in row.iter_mut() {
                        if near(*p) {
                            let a = crate::layers::unpremul_srgb(*p).1;
                            *p = premul_fix15(to.map(|v| v as f32 / 255.0), a);
                            changed = true;
                            n += 1;
                        }
                    }
                }
                if changed {
                    snap.insert(key, Some(t));
                }
            }
            if !snap.is_empty() {
                let id = l.id;
                edits.push(Edit::Tiles {
                    drawing: 0,
                    layer: id,
                    mask: false,
                    snap,
                });
            }
        }
        if edits.is_empty() {
            return 0;
        }
        let k = edits.len();
        for e in edits {
            self.perform(e);
        }
        // (one step)
        for _ in 1..k {
            self.join_last_edits();
        }
        n
    }
}

/// A pixel (premultiplied, linear light, fix15) as its grey: the luminance of its colour
/// (Rec. 709 weights on linear light, so the grey looks as light as the colour: the same
/// CIE L*), its see-through kept.
pub fn grey_pixel(p: [u16; 4]) -> [u16; 4] {
    if p[0] == p[1] && p[1] == p[2] {
        return p;
    }
    let y = (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32)
        .round()
        .min(p[3] as f32) as u16;
    [y, y, y, p[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_no_gaps_and_end_where_asked() {
        let l = line_pixels((0, 0), (7, 3));
        assert_eq!(l.first(), Some(&(0, 0)));
        assert_eq!(l.last(), Some(&(7, 3)));
        for w in l.windows(2) {
            assert!((w[0].0 - w[1].0).abs() <= 1 && (w[0].1 - w[1].1).abs() <= 1);
        }
        assert_eq!(line_pixels((3, 3), (3, 3)), vec![(3, 3)]);
    }

    #[test]
    fn doubled_corners_go() {
        // a staircase drawn with L corners: (0,0) (1,0) (1,1) (2,1) (2,2)
        let path = [(0, 0), (1, 0), (1, 1), (2, 1), (2, 2)];
        let p = pixel_perfect(&path);
        assert_eq!(p, vec![(0, 0), (1, 1), (2, 2)], "a clean diagonal");
        // a straight line keeps every pixel
        let s = [(0, 0), (1, 0), (2, 0), (3, 0)];
        assert_eq!(pixel_perfect(&s), s.to_vec());
        // repeats go
        assert_eq!(
            pixel_perfect(&[(1, 1), (1, 1), (2, 1)]),
            vec![(1, 1), (2, 1)]
        );
    }

    #[test]
    fn bayer_levels_cover_a_share_of_pixels() {
        for k in 0..=16u8 {
            let on = (0..4)
                .flat_map(|y| (0..4).map(move |x| (x, y)))
                .filter(|&(x, y)| bayer(x, y) < k)
                .count();
            assert_eq!(on, k as usize);
        }
    }

    fn px(p: &mut Painter, x: usize, y: usize) -> [u8; 4] {
        p.flush();
        let w = p.width() as usize;
        let i = (y * w + x) * 4;
        let rgba = p.rgba();
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn pixels_are_set_exactly_erased_dithered_and_undone() {
        let mut p = Painter::new(64, 64);
        // a white layer under: paint shows over it
        assert!(p.set_pixels(&[(10, 10)], 1, PixelPaint::Colour([200, 30, 40])));
        assert_eq!(&px(&mut p, 10, 10)[..3], &[200, 30, 40]);
        assert_eq!(px(&mut p, 11, 10)[0], 255, "only that pixel");
        // 3 wide: the pixel and one round it
        assert!(p.set_pixels(&[(20, 20)], 3, PixelPaint::Colour([0, 0, 0])));
        assert_eq!(px(&mut p, 19, 21)[0], 0);
        assert_eq!(px(&mut p, 22, 20)[0], 255);
        // 2 wide leans up and left
        assert!(p.set_pixels(&[(30, 30)], 2, PixelPaint::Colour([0, 0, 0])));
        assert_eq!(px(&mut p, 29, 29)[0], 0);
        assert_eq!(px(&mut p, 31, 30)[0], 255);
        // the same again: nothing changes, no step
        assert!(!p.set_pixels(&[(10, 10)], 1, PixelPaint::Colour([200, 30, 40])));
        // erase
        assert!(p.set_pixels(&[(10, 10)], 1, PixelPaint::Erase));
        assert_eq!(px(&mut p, 10, 10)[0], 255);
        assert!(p.undo());
        assert_eq!(&px(&mut p, 10, 10)[..3], &[200, 30, 40]);
        // dither at level 8: half the pixels of a 4×4 block
        let block: Vec<(i32, i32)> = (40..44)
            .flat_map(|y| (40..44).map(move |x| (x, y)))
            .collect();
        assert!(p.set_pixels(
            &block,
            1,
            PixelPaint::Dither {
                a: [0, 0, 255],
                b: None,
                level: 8
            }
        ));
        let blue = block
            .iter()
            .filter(|&&(x, y)| {
                px(&mut p, x as usize, y as usize)[2] == 255
                    && px(&mut p, x as usize, y as usize)[0] == 0
            })
            .count();
        assert_eq!(blue, 8);
    }

    #[test]
    fn a_colour_is_swapped_everywhere_in_one_step() {
        let mut p = Painter::new(32, 32);
        p.set_pixels(&[(1, 1), (5, 5)], 1, PixelPaint::Colour([10, 200, 10]));
        p.set_pixels(&[(9, 9)], 1, PixelPaint::Colour([200, 10, 10]));
        assert_eq!(p.swap_colour([10, 200, 10], [250, 250, 0]), 2);
        assert_eq!(&px(&mut p, 5, 5)[..3], &[250, 250, 0]);
        assert_eq!(&px(&mut p, 9, 9)[..3], &[200, 10, 10]);
        assert!(p.undo());
        assert_eq!(&px(&mut p, 5, 5)[..3], &[10, 200, 10]);
    }

    #[test]
    fn the_picture_goes_grey_as_light_as_it_looks_in_one_step() {
        let mut p = Painter::new(32, 32);
        p.set_pixels(&[(1, 1)], 1, PixelPaint::Colour([0, 255, 0]));
        p.set_pixels(&[(2, 2)], 1, PixelPaint::Colour([0, 0, 255]));
        p.set_pixels(&[(3, 3)], 1, PixelPaint::Colour([90, 90, 90]));
        let before = p.undo_count();
        assert!(p.grey_all() > 0);
        assert_eq!(p.undo_count(), before + 1, "one step");
        let g = px(&mut p, 1, 1);
        let b = px(&mut p, 2, 2);
        assert!(g[0] == g[1] && g[1] == g[2], "{g:?}");
        assert!(b[0] == b[1] && b[1] == b[2], "{b:?}");
        // green looks far lighter than blue (L* 88 against 32): not the RGB average
        assert!(g[0] > 200 && b[0] < 90, "{g:?} {b:?}");
        assert_eq!(&px(&mut p, 3, 3)[..3], &[90, 90, 90], "a grey stays");
        // nothing left to grey
        assert_eq!(p.grey_all(), 0);
        assert!(p.undo());
        assert_eq!(&px(&mut p, 1, 1)[..3], &[0, 255, 0]);
    }
}
