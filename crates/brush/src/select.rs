//! More ways to make and change the selection: grow / shrink it (Photoshop's
//! Select > Modify > Expand / Contract), select a colour wherever it is
//! (Color Range with a chosen colour) and select a layer's contents (Ctrl+click
//! a layer's thumbnail). Each change is an undo step once noted ([`Painter::note_selection`]).

use crate::Painter;

impl Painter {
    /// Combine a soft mask (0–255 per canvas pixel) into the selection: 0 replace,
    /// 1 add, 2 subtract, 3 intersect. Soft edges stay soft. An empty result
    /// means no selection.
    pub(crate) fn combine_selection_soft(&mut self, new: Vec<u8>, op: u8) -> bool {
        let n = (self.width * self.height) as usize;
        if new.len() != n {
            return false;
        }
        let out: Vec<u8> = match (op, self.selection.take()) {
            (1, Some(cur)) => cur.iter().zip(&new).map(|(&c, &m)| c.max(m)).collect(),
            (2, Some(cur)) => cur
                .iter()
                .zip(&new)
                .map(|(&c, &m)| c.min(255 - m))
                .collect(),
            (3, Some(cur)) => cur.iter().zip(&new).map(|(&c, &m)| c.min(m)).collect(),
            // nothing selected yet: subtracting or crossing leaves nothing
            (2 | 3, None) => Vec::new(),
            _ => new,
        };
        if out.iter().any(|&v| v > 0) {
            self.selection = Some(out);
        }
        true
    }

    /// Grow the selection by `px` pixels, or shrink it with a negative `px`.
    /// The new edge is a smooth round one, half a pixel soft; a feathered edge
    /// keeps its softness on the side that doesn't move. False if there's no
    /// selection or it shrank away to nothing (then there's none).
    pub fn grow_selection(&mut self, px: i32) -> bool {
        let Some(sel) = self.selection.as_ref() else {
            return false;
        };
        if px == 0 {
            return true;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        let r = px.unsigned_abs() as f32;
        // a pixel's distance to the nearest one on the other side of the edge;
        // its own edge is half a pixel nearer than its centre
        let ramp = |t: f32| ((t + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        let out: Vec<u8> = if px > 0 {
            let inside: Vec<bool> = sel.iter().map(|&v| v >= 128).collect();
            let d = distance_to(&inside, w, h);
            sel.iter()
                .zip(&d)
                .map(|(&v, &d)| v.max(ramp(r - (d - 0.5))))
                .collect()
        } else {
            let outside: Vec<bool> = sel.iter().map(|&v| v < 128).collect();
            let d = distance_to(&outside, w, h);
            sel.iter()
                .zip(&d)
                .map(|(&v, &d)| v.min(ramp((d - 0.5) - r)))
                .collect()
        };
        if out.iter().all(|&v| v == 0) {
            self.selection = None;
            return false;
        }
        self.selection = Some(out);
        true
    }

    /// Refine the selection's edge (Photoshop's Select and Mask, Krita's Refine): `smooth`
    /// (px) rounds off jagged edges and small bumps, `shift` (px) moves the edge out (or
    /// in, negative), `feather` (px) softens it and `contrast` (0–1) makes a soft edge
    /// harder, in that order. False if there's no selection or nothing is left (then
    /// there's none).
    pub fn refine_selection(
        &mut self,
        smooth: f32,
        shift: f32,
        feather: f32,
        contrast: f32,
    ) -> bool {
        if self.selection.is_none() {
            return false;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        if smooth >= 1.0 {
            let sel = self.selection.take().unwrap_or_default();
            let r = (smooth / 3.0).round().max(1.0) as usize;
            let mut v: Vec<f32> = sel.iter().map(|&b| b as f32).collect();
            let mut tmp = vec![0f32; w * h];
            for _ in 0..3 {
                crate::box_blur_line(&v, &mut tmp, w, h, r, true);
                crate::box_blur_line(&tmp, &mut v, w, h, r, false);
            }
            // back to an edge where it was half covered, half a pixel soft
            let out: Vec<u8> = v
                .iter()
                .map(|&x| (((x / 255.0 - 0.5) * 2.0 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8)
                .collect();
            self.selection = out.iter().any(|&b| b > 0).then_some(out);
        }
        let px = shift.round() as i32;
        if px != 0 && !self.grow_selection(px) {
            return false;
        }
        if feather >= 1.0 && self.selection.is_some() {
            self.feather_selection(feather);
        }
        if contrast > 0.0
            && let Some(sel) = self.selection.as_mut()
        {
            let k = 1.0 / (1.0 - contrast.clamp(0.0, 1.0) * 0.98);
            for b in sel.iter_mut() {
                let v = ((*b as f32 / 255.0 - 0.5) * k + 0.5).clamp(0.0, 1.0);
                *b = (v * 255.0).round() as u8;
            }
            if sel.iter().all(|&b| b == 0) {
                self.selection = None;
            }
        }
        self.selection.is_some()
    }

    /// Select every pixel of colour `rgb` (sRGB), give or take `tolerance` (0–1,
    /// per channel), wherever it is: on the active layer (soft by its
    /// see-through edges) or in what you see (`all_layers`). Combined by `op`.
    pub fn select_colour(
        &mut self,
        rgb: [u8; 3],
        tolerance: f32,
        all_layers: bool,
        op: u8,
    ) -> bool {
        let Some(li) = self.index_of(self.active) else {
            return false;
        };
        let src = self.sample_source(li, all_layers);
        let tol = (tolerance.clamp(0.0, 1.0) * 255.0) as i32;
        let m = src
            .iter()
            .map(|p| {
                let near = (0..3).all(|i| (p[i] as i32 - rgb[i] as i32).abs() <= tol);
                if near { p[3] } else { 0 }
            })
            .collect();
        self.combine_selection_soft(m, op)
    }

    /// Select what's on layer `id` (soft where it's see-through), combined by
    /// `op`. False if there's no such layer.
    pub fn select_layer(&mut self, id: u32, op: u8) -> bool {
        let Some(li) = self.index_of(id) else {
            return false;
        };
        let m = self.sample_source(li, false).iter().map(|p| p[3]).collect();
        self.combine_selection_soft(m, op)
    }
}

/// Each pixel's distance to the nearest `true` one (0 on them; infinite with
/// none at all): the exact Euclidean distance transform of Felzenszwalb and
/// Huttenlocher, a column pass then a row pass.
pub(crate) fn distance_to(m: &[bool], w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1e20;
    let mut d: Vec<f32> = m.iter().map(|&b| if b { 0.0 } else { FAR }).collect();
    let mut line = vec![0f32; w.max(h)];
    let mut out = vec![0f32; w.max(h)];
    for x in 0..w {
        for y in 0..h {
            line[y] = d[y * w + x];
        }
        squared_1d(&line[..h], &mut out[..h]);
        for y in 0..h {
            d[y * w + x] = out[y];
        }
    }
    for y in 0..h {
        line[..w].copy_from_slice(&d[y * w..(y + 1) * w]);
        squared_1d(&line[..w], &mut out[..w]);
        d[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    d.iter()
        .map(|&v| if v >= FAR { f32::INFINITY } else { v.sqrt() })
        .collect()
}

/// One line of the distance transform: `out[q]` = min over p of `f[p]` + (q − p)².
fn squared_1d(f: &[f32], out: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    // the lower envelope of the parabolas rooted at each p
    let mut v = vec![0usize; n];
    let mut z = vec![0f32; n + 1];
    let mut k = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    let cross = |q: usize, p: usize| {
        let (q2, p2) = ((q * q) as f32, (p * p) as f32);
        ((f[q] + q2) - (f[p] + p2)) / (2.0 * (q as f32 - p as f32))
    };
    for q in 1..n {
        let mut s = cross(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = cross(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dq = q as f32 - v[k] as f32;
        *o = dq * dq + f[v[k]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(p: &mut Painter, x0: usize, y0: usize, x1: usize, y1: usize) {
        let (w, h) = (p.width as usize, p.height as usize);
        let mut m = vec![0u8; w * h];
        for y in y0..y1 {
            for x in x0..x1 {
                m[y * w + x] = 255;
            }
        }
        p.set_selection(&m, 0);
    }

    #[test]
    fn distance_transform_is_euclidean() {
        let (w, h) = (9, 7);
        let mut m = vec![false; w * h];
        m[3 * w + 4] = true;
        let d = distance_to(&m, w, h);
        assert_eq!(d[3 * w + 4], 0.0);
        assert_eq!(d[3 * w + 7], 3.0);
        assert!((d[(3 + 2) * w + 4 + 2] - 8f32.sqrt()).abs() < 1e-4);
        assert!(distance_to(&[false; 4], 2, 2)[0].is_infinite());
    }

    #[test]
    fn selection_grows_and_shrinks() {
        let mut p = Painter::new(100, 80);
        assert!(!p.grow_selection(4), "nothing selected");
        square(&mut p, 40, 30, 60, 50);
        assert!(p.grow_selection(5));
        let m = p.selection_mask();
        assert_eq!(m[40 * 100 + 36], 255, "5 px out to the left");
        assert_eq!(m[40 * 100 + 64], 255, "and to the right");
        assert_eq!(m[40 * 100 + 30], 0, "not 10");
        // the corners round off
        assert_eq!(m[25 * 100 + 35], 0);
        assert!(m[26 * 100 + 36] < 128, "softly");
        assert!(p.grow_selection(-5));
        let m = p.selection_mask();
        assert_eq!(m[40 * 100 + 36], 0, "back in");
        assert_eq!(m[40 * 100 + 41], 255);
        assert_eq!(m[40 * 100 + 50], 255);
        // shrinking past its size leaves no selection
        assert!(!p.grow_selection(-30));
        assert!(!p.has_selection());
    }

    #[test]
    fn colour_and_layer_contents_select_softly_and_combine() {
        let mut p = Painter::new(60, 40);
        let mut rgba = vec![0u8; 60 * 40 * 4];
        let mut put = |x: usize, y: usize, c: [u8; 4]| {
            let i = (y * 60 + x) * 4;
            rgba[i..i + 4].copy_from_slice(&c);
        };
        put(5, 5, [200, 30, 30, 255]);
        put(50, 30, [205, 28, 33, 128]);
        put(20, 20, [30, 30, 200, 255]);
        let id = p.add_image_layer("x", &rgba);
        assert!(p.select_colour([200, 30, 30], 0.05, false, 0));
        let m = p.selection_mask();
        assert_eq!(m[5 * 60 + 5], 255);
        assert!(
            (120..=135).contains(&m[30 * 60 + 50]),
            "half see-through: half selected"
        );
        assert_eq!(m[20 * 60 + 20], 0, "another colour");
        // add the layer's contents: the blue dot joins
        assert!(p.select_layer(id, 1));
        assert_eq!(p.selection_mask()[20 * 60 + 20], 255);
        // take the red away again
        p.select_colour([200, 30, 30], 0.05, false, 2);
        let m = p.selection_mask();
        assert_eq!(m[5 * 60 + 5], 0);
        assert_eq!(m[20 * 60 + 20], 255);
        // a new selection of just the layer
        assert!(p.select_layer(id, 0));
        assert!((120..=135).contains(&p.selection_mask()[30 * 60 + 50]));
        // all layers: the paper is white, so white is everywhere else
        p.deselect();
        p.select_colour([255, 255, 255], 0.02, true, 0);
        let m = p.selection_mask();
        assert_eq!(m[0], 255);
        assert_eq!(m[5 * 60 + 5], 0);
        assert!(!p.select_layer(999, 0));
    }
}

#[cfg(test)]
mod refine_tests {
    use crate::Painter;

    /// A 60×60 square with a jagged (one-pixel staircase) right edge on a 100×100 canvas.
    fn square() -> Painter {
        let mut p = Painter::new(100, 100);
        let mut m = vec![0u8; 100 * 100];
        for y in 20..80 {
            let jag = if y % 2 == 0 { 81 } else { 79 };
            for x in 20..jag {
                m[y * 100 + x] = 255;
            }
        }
        p.restore_selection(&m);
        p
    }

    fn at(p: &Painter, x: usize, y: usize) -> u8 {
        p.selection_mask()[y * 100 + x]
    }

    #[test]
    fn smoothing_rounds_off_the_jags() {
        let mut p = square();
        assert_ne!(at(&p, 80, 20), at(&p, 80, 21));
        assert!(p.refine_selection(4.0, 0.0, 0.0, 0.0));
        let (a, b) = (at(&p, 79, 40) as i32, at(&p, 79, 41) as i32);
        assert!((a - b).abs() < 60, "neighbouring rows alike: {a} {b}");
        assert_eq!(at(&p, 50, 50), 255);
        assert_eq!(at(&p, 5, 5), 0);
    }

    #[test]
    fn shift_moves_the_edge_and_contrast_hardens_a_feather() {
        let mut p = square();
        assert!(p.refine_selection(0.0, 5.0, 0.0, 0.0));
        assert!(at(&p, 16, 50) > 200, "grown by 5");
        let mut p = square();
        assert!(p.refine_selection(0.0, -5.0, 0.0, 0.0));
        assert_eq!(at(&p, 22, 50), 0, "shrunk by 5");
        let mut p = square();
        assert!(p.refine_selection(0.0, 0.0, 12.0, 0.0));
        let soft = at(&p, 22, 50);
        assert!(soft > 20 && soft < 235, "feathered: {soft}");
        let mut q = square();
        assert!(q.refine_selection(0.0, 0.0, 12.0, 0.9));
        let hard = at(&q, 22, 50);
        assert!(
            hard.abs_diff(128) > soft.abs_diff(128),
            "harder: {hard} vs {soft}"
        );
        // shrunk away: none
        let mut p = square();
        assert!(!p.refine_selection(0.0, -40.0, 0.0, 0.0));
        assert!(!p.has_selection());
    }
}

#[cfg(test)]
mod undo_tests {
    use crate::{PackedMask, Painter};

    fn rect(w: u32, h: u32, r: [u32; 4]) -> Vec<u8> {
        let mut m = vec![0u8; (w * h) as usize];
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                m[(y * w + x) as usize] = 255;
            }
        }
        m
    }

    /// Every change of the selection, once noted, is an undo step in the same history as
    /// painting; Reselect brings back the last one let go of.
    #[test]
    fn selection_changes_undo_and_redo_and_reselect() {
        let mut p = Painter::new(64, 48);
        assert!(!p.note_selection(), "nothing changed");
        p.set_selection(&rect(64, 48, [4, 4, 20, 20]), 0);
        assert!(p.note_selection());
        let first = p.selection_mask();
        p.grow_selection(3);
        assert!(p.note_selection());
        let grown = p.selection_mask();
        assert_ne!(first, grown);
        p.deselect();
        assert!(p.note_selection());
        assert!(p.selection_mask().is_empty());
        assert_eq!(p.history_steps().0.last().unwrap().0, "Selection");
        // Ctrl+Z: back to the grown one, then the first
        assert!(p.undo());
        assert_eq!(p.selection_mask(), grown);
        assert!(!p.note_selection(), "an undo isn't a new step");
        assert!(p.undo());
        assert_eq!(p.selection_mask(), first);
        assert!(p.redo());
        assert_eq!(p.selection_mask(), grown);
        // Reselect: after a deselect, the one let go of comes back (a step of its own)
        p.deselect();
        p.note_selection();
        assert!(p.can_reselect());
        assert!(p.reselect());
        assert_eq!(p.selection_mask(), grown);
        assert!(!p.reselect(), "there's a selection already");
        assert!(p.undo());
        assert!(p.selection_mask().is_empty());
    }

    #[test]
    fn a_mask_packs_small_and_back() {
        let m = rect(640, 480, [10, 10, 300, 200]);
        let pk = PackedMask::pack(&m);
        assert!(pk.0.len() < 600, "runs, not pixels: {}", pk.0.len());
        assert_eq!(pk.unpack(m.len()), Some(m.clone()));
        assert_eq!(pk.unpack(m.len() - 1), None, "another size");
        assert_eq!(
            PackedMask::pack(&[0; 10]).unpack(10),
            None,
            "nothing selected"
        );
    }
}

#[cfg(test)]
mod batch_tests {
    use crate::Painter;

    /// A square of `rgb` painted on layer `id` (by filling a selection).
    fn paint(p: &mut Painter, id: u32, r: [usize; 4], rgb: [u8; 3]) {
        let (w, h) = (p.width() as usize, p.height() as usize);
        let mut m = vec![0u8; w * h];
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                m[y * w + x] = 255;
            }
        }
        p.set_active_layer(id);
        p.set_selection(&m, 0);
        assert!(p.fill_selection(rgb, 1.0));
        p.deselect();
    }

    fn ids(p: &Painter) -> Vec<u32> {
        p.layers().iter().map(|l| l.id).collect()
    }

    fn at(p: &Painter, id: u32, x: usize, y: usize) -> u8 {
        p.layer_rgba(id)[(y * p.width() as usize + x) * 4 + 3]
    }

    /// Picked layers merged, grouped, and everything flattened: each one undo step.
    #[test]
    fn merge_group_and_flatten_are_one_step_each() {
        let mut p = Painter::new(40, 30);
        let a = p.layers()[0].id;
        let b = p.add_layer("B");
        let c = p.add_layer("C");
        let d = p.add_layer("D");
        paint(&mut p, a, [0, 0, 5, 5], [255, 0, 0]);
        paint(&mut p, b, [10, 0, 15, 5], [0, 255, 0]);
        paint(&mut p, d, [20, 0, 25, 5], [0, 0, 255]);
        assert_eq!(ids(&p), [a, b, c, d]);
        let steps = p.history_steps().0.len();
        // A and D merged: into A, C stays where it was
        assert_eq!(p.merge_layers(&[d, a]), a);
        assert_eq!(ids(&p), [a, b, c]);
        assert!(at(&p, a, 22, 2) > 0 && at(&p, a, 2, 2) > 0, "both in A");
        assert_eq!(p.history_steps().0.len(), steps + 1, "one step");
        assert!(p.undo());
        assert_eq!(ids(&p), [a, b, c, d], "all back");
        // B and D grouped: together, where D is
        let g = p.group_layers(&[b, d]);
        assert_ne!(g, 0);
        let l = p.layers();
        let (ib, id_) = (
            l.iter().position(|x| x.id == b).unwrap(),
            l.iter().position(|x| x.id == d).unwrap(),
        );
        assert_eq!(id_, ib + 1, "next to each other");
        assert!(l[ib].group() == g && l[id_].group() == g);
        assert_eq!(p.history_steps().0.len(), steps + 1, "one step");
        assert!(p.undo());
        assert!(p.layers().iter().all(|x| x.group() == 0));
        assert_eq!(ids(&p), [a, b, c, d]);
        // Flatten: one layer with everything (C, empty, too)
        let one = p.flatten();
        assert_eq!(ids(&p), [one]);
        assert!(at(&p, one, 2, 2) > 0 && at(&p, one, 12, 2) > 0 && at(&p, one, 22, 2) > 0);
        assert!(p.undo());
        assert_eq!(ids(&p).len(), 4);
    }
}

#[cfg(test)]
mod multi_transform_tests {
    use crate::Painter;

    fn paint(p: &mut Painter, id: u32, r: [usize; 4]) {
        let (w, h) = (p.width() as usize, p.height() as usize);
        let mut m = vec![0u8; w * h];
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                m[y * w + x] = 255;
            }
        }
        p.set_active_layer(id);
        p.set_selection(&m, 0);
        assert!(p.fill_selection([0, 0, 255], 1.0));
        p.deselect();
    }

    fn at(p: &Painter, id: u32, x: usize, y: usize) -> u8 {
        p.layer_rgba(id)[(y * p.width() as usize + x) * 4 + 3]
    }

    /// S18-T38: three layers lifted together, moved by one map, kept as one undo step.
    #[test]
    fn three_layers_move_as_one_step() {
        let mut p = Painter::new(120, 80);
        let a = p.layers()[0].id;
        let b = p.add_layer("B");
        let c = p.add_layer("C");
        paint(&mut p, a, [0, 0, 10, 10]);
        paint(&mut p, b, [20, 0, 30, 10]);
        paint(&mut p, c, [40, 0, 50, 10]);
        // (a selection doesn't limit it: whole layers)
        let w = 120usize;
        let mut sel = vec![0u8; w * 80];
        sel[0] = 255;
        p.set_selection(&sel, 0);
        p.set_active_layer(b);
        let steps = p.history_steps().0.len();
        let bx = p.transform_begin_layers(&[a, b, c]);
        assert_eq!(bx, vec![0.0, 0.0, 50.0, 10.0], "the box round all three");
        assert_eq!(p.transform_layer_count(), 3);
        assert!(p.transform_preview([1.0, 0.0, 0.0, 1.0, 5.0, 40.0]));
        assert!(p.transform_commit());
        assert_eq!(p.transform_layer_count(), 0);
        for (id, x) in [(a, 2usize), (b, 22), (c, 42)] {
            assert_eq!(at(&p, id, x, 2), 0, "moved away");
            assert!(at(&p, id, x + 5, 42) > 0, "moved to");
        }
        assert_eq!(p.history_steps().0.len(), steps + 1, "one step");
        assert!(p.undo());
        for (id, x) in [(a, 2usize), (b, 22), (c, 42)] {
            assert!(at(&p, id, x, 2) > 0, "back");
        }
        assert_eq!(p.layer_bounds(c), Some([40.0, 0.0, 50.0, 10.0]));
        // cancelled: all as they were
        p.transform_begin_layers(&[a, c]);
        p.transform_preview([1.0, 0.0, 0.0, 1.0, 30.0, 30.0]);
        p.transform_cancel();
        assert!(at(&p, a, 2, 2) > 0 && at(&p, c, 42, 2) > 0);
    }
}

#[cfg(test)]
mod group_blend_tests {
    use crate::{Blend, Painter};

    fn fill(p: &mut Painter, id: u32, rgb: [u8; 3]) {
        let (w, h) = (p.width() as usize, p.height() as usize);
        p.set_active_layer(id);
        p.set_selection(&vec![255u8; w * h], 0);
        assert!(p.fill_selection(rgb, 1.0));
        p.deselect();
    }

    fn shown(p: &mut Painter) -> [u8; 3] {
        p.flush();
        let px = p.rgba();
        [px[0], px[1], px[2]]
    }

    /// S18-T39: a group with a blend of its own puts its layers together first (a Multiply
    /// layer inside it has nothing under it there), then blends as one; pass-through, its
    /// layers blend straight onto what's under the group. Groups nest: the outer group's
    /// eye and opacity reach the inner one's layers.
    #[test]
    fn isolated_and_nested_groups_composite_as_photoshop_does() {
        let mut p = Painter::new(64, 64);
        let base = p.layers()[0].id;
        fill(&mut p, base, [255, 0, 0]);
        let top = p.add_layer("Blue");
        fill(&mut p, top, [0, 0, 255]);
        let mut props = p
            .layers()
            .iter()
            .find(|l| l.id == top)
            .unwrap()
            .props
            .clone();
        props.blend = Blend::Multiply;
        assert!(p.set_layer_props(top, props, true));
        // no group: blue multiplied onto red: black
        assert_eq!(shown(&mut p), [0, 0, 0]);
        let g = p.add_group(top);
        // pass-through: the same
        assert_eq!(shown(&mut p), [0, 0, 0]);
        // its own blend (Normal): the Multiply has nothing under it inside: blue shows
        assert!(p.set_group_blend(g, Some(Blend::Normal)));
        assert_eq!(shown(&mut p), [0, 0, 255]);
        // the group itself Multiply: blue multiplied onto red again
        assert!(p.set_group_blend(g, Some(Blend::Multiply)));
        assert_eq!(shown(&mut p), [0, 0, 0]);
        assert!(p.undo());
        assert_eq!(shown(&mut p), [0, 0, 255], "undo: Normal again");
        // nested: an outer group round it; its eye hides the inner group's layers
        let outer = p.add_group(top);
        let gi = p.groups().iter().find(|x| x.id == outer).unwrap().clone();
        assert_eq!(gi.parent, g, "made inside the group the layer was in");
        assert!(p.set_group(g, "Outer", false, 1.0, true));
        assert_eq!(
            shown(&mut p),
            [255, 0, 0],
            "the outer group hidden: only red"
        );
        assert!(p.undo());
        assert_eq!(shown(&mut p), [0, 0, 255]);
        // a group put inside another, as Draw together does; never into itself or one
        // within it
        let solo = p.add_group(base);
        assert!(p.set_group_parent(solo, outer));
        assert_eq!(
            p.groups().iter().find(|x| x.id == solo).unwrap().parent,
            outer
        );
        assert!(!p.set_group_parent(outer, solo), "no loops");
        assert!(!p.set_group_parent(g, g));
        assert!(p.set_group_parent(solo, 0));
        assert!(p.ungroup(solo));
        // merged: it looks the same
        let before = shown(&mut p);
        let m = p.merge_group(g);
        assert_ne!(m, 0);
        assert_eq!(shown(&mut p), before, "merging keeps the look");
        assert!(
            p.groups().is_empty(),
            "the group and the one inside it gone"
        );
    }
}
