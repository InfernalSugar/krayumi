//! Stroke a selection (Photoshop's Edit › Stroke, S14-T03): a line along the selection's
//! edge, inside it, on it (centred) or outside it, `width` pixels wide, either a hard line
//! (worked out from the distance to the edge, so corners stay clean and the line's edge is
//! smooth) or the current brush run along the edge (its texture and pressure). The
//! selection doesn't clip it; alpha lock and the layer's mask work as for any paint. One
//! undo step.

use hokusai::Brush;

use crate::Painter;

/// Where the line goes against the selection's edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeAt {
    Inside,
    Centre,
    Outside,
}

impl EdgeAt {
    /// The band of signed distances (outside positive) a `width` line covers.
    fn band(self, width: f32) -> (f32, f32) {
        match self {
            EdgeAt::Inside => (-width, 0.0),
            EdgeAt::Centre => (-width / 2.0, width / 2.0),
            EdgeAt::Outside => (0.0, width),
        }
    }

    /// The word for it in actions ("inside", "centre", "outside").
    pub fn word(self) -> &'static str {
        match self {
            EdgeAt::Inside => "inside",
            EdgeAt::Centre => "centre",
            EdgeAt::Outside => "outside",
        }
    }

    pub fn from_word(w: &str) -> Option<EdgeAt> {
        match w {
            "inside" => Some(EdgeAt::Inside),
            "centre" | "center" => Some(EdgeAt::Centre),
            "outside" => Some(EdgeAt::Outside),
            _ => None,
        }
    }
}

/// The squared distance (in pixels) from each cell of a line to the nearest cell whose value
/// is 0 (Felzenszwalb and Huttenlocher's lower envelope of parabolas), in place.
fn edt_1d(f: &mut [f64], v: &mut [usize], z: &mut [f64], out: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let qq = (q * q) as f64;
        let mut s;
        loop {
            let p = v[k];
            s = ((f[q] + qq) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
            // (z[0] is -inf: k never goes below 0)
            if s <= z[k] {
                k -= 1;
            } else {
                break;
            }
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        let d = q as f64 - p as f64;
        *o = d * d + f[p];
    }
    f.copy_from_slice(out);
}

/// The distance from each pixel to the nearest pixel where `to` is true (0 there), on a
/// `w`×`h` grid (far, past the grid, where there's none).
fn distance_to(to: &[bool], w: usize, h: usize) -> Vec<f32> {
    // (far, but small enough that adding a squared index still counts)
    let far = 4.0 * ((w + h) as f64).powi(2) + 1.0;
    let mut g: Vec<f64> = to.iter().map(|&t| if t { 0.0 } else { far }).collect();
    let n = w.max(h);
    let (mut f, mut v, mut z, mut out) = (
        vec![0f64; n],
        vec![0usize; n],
        vec![0f64; n + 1],
        vec![0f64; n],
    );
    // columns, then rows
    for x in 0..w {
        for y in 0..h {
            f[y] = g[y * w + x];
        }
        edt_1d(&mut f[..h], &mut v[..h], &mut z[..h + 1], &mut out[..h]);
        for y in 0..h {
            g[y * w + x] = f[y];
        }
    }
    for y in 0..h {
        f[..w].copy_from_slice(&g[y * w..(y + 1) * w]);
        edt_1d(&mut f[..w], &mut v[..w], &mut z[..w + 1], &mut out[..w]);
        g[y * w..(y + 1) * w].copy_from_slice(&f[..w]);
    }
    g.iter().map(|d| d.sqrt() as f32).collect()
}

/// The selection's signed distance field around its edge, worked out in a box: each pixel
/// centre's distance to the edge (outside positive), within `reach` of the selection.
struct Field {
    /// the box on the canvas: x, y (may be off the canvas by a pixel) and size
    x: i64,
    y: i64,
    w: usize,
    h: usize,
    d: Vec<f32>,
}

impl Field {
    fn of(sel: &[u8], cw: usize, ch: usize, reach: f32) -> Option<Field> {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for (i, &v) in sel.iter().enumerate() {
            if v >= 128 {
                let (x, y) = (i % cw, i / cw);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        if x0 > x1 {
            return None;
        }
        // (a pixel more than it reaches, so the edge of the canvas is an edge too)
        let m = reach.ceil() as i64 + 2;
        let (bx, by) = (x0 as i64 - m, y0 as i64 - m);
        let (bw, bh) = ((x1 - x0) as i64 + 1 + 2 * m, (y1 - y0) as i64 + 1 + 2 * m);
        let (bw, bh) = (bw as usize, bh as usize);
        let inside: Vec<bool> = (0..bw * bh)
            .map(|i| {
                let (x, y) = (bx + (i % bw) as i64, by + (i / bw) as i64);
                x >= 0
                    && y >= 0
                    && (x as usize) < cw
                    && (y as usize) < ch
                    && sel[y as usize * cw + x as usize] >= 128
            })
            .collect();
        let outside: Vec<bool> = inside.iter().map(|&b| !b).collect();
        let to_in = distance_to(&inside, bw, bh);
        let to_out = distance_to(&outside, bw, bh);
        let d = inside
            .iter()
            .enumerate()
            .map(|(i, &is_in)| {
                if is_in {
                    -(to_out[i] - 0.5)
                } else {
                    to_in[i] - 0.5
                }
            })
            .collect();
        Some(Field {
            x: bx,
            y: by,
            w: bw,
            h: bh,
            d,
        })
    }

    /// The lines where the field is `level`, as canvas points (marching squares between
    /// pixel centres): closed loops end where they start.
    fn contours(&self, level: f32) -> Vec<Vec<(f32, f32)>> {
        use std::collections::HashMap;
        let (w, h) = (self.w, self.h);
        let at = |x: usize, y: usize| self.d[y * w + x] - level;
        // the crossing on an edge: the edge's id and the point
        let cross = |x0: usize, y0: usize, x1: usize, y1: usize| {
            let (a, b) = (at(x0, y0), at(x1, y1));
            let t = if (a - b).abs() < 1e-6 {
                0.5
            } else {
                a / (a - b)
            };
            let id = if y0 == y1 {
                2 * (y0 * w + x0.min(x1))
            } else {
                2 * (y0.min(y1) * w + x0) + 1
            };
            let px = x0 as f32 + (x1 as f32 - x0 as f32) * t;
            let py = y0 as f32 + (y1 as f32 - y0 as f32) * t;
            (id, (px, py))
        };
        let mut segs: Vec<[(usize, (f32, f32)); 2]> = Vec::new();
        for y in 0..h.saturating_sub(1) {
            for x in 0..w.saturating_sub(1) {
                let c = [at(x, y), at(x + 1, y), at(x + 1, y + 1), at(x, y + 1)];
                let idx = c
                    .iter()
                    .enumerate()
                    .fold(0, |m, (k, &v)| if v < 0.0 { m | (1 << k) } else { m });
                if idx == 0 || idx == 15 {
                    continue;
                }
                let top = || cross(x, y, x + 1, y);
                let right = || cross(x + 1, y, x + 1, y + 1);
                let bottom = || cross(x, y + 1, x + 1, y + 1);
                let left = || cross(x, y, x, y + 1);
                let centre_in = (c.iter().sum::<f32>() / 4.0) < 0.0;
                let pairs: Vec<[(usize, (f32, f32)); 2]> = match idx {
                    1 | 14 => vec![[left(), top()]],
                    2 | 13 => vec![[top(), right()]],
                    3 | 12 => vec![[left(), right()]],
                    4 | 11 => vec![[right(), bottom()]],
                    6 | 9 => vec![[top(), bottom()]],
                    7 | 8 => vec![[left(), bottom()]],
                    // the two saddles: joined the way the centre says
                    5 if centre_in => vec![[left(), bottom()], [top(), right()]],
                    5 => vec![[left(), top()], [right(), bottom()]],
                    10 if centre_in => vec![[left(), top()], [right(), bottom()]],
                    _ => vec![[left(), bottom()], [top(), right()]],
                };
                segs.extend(pairs);
            }
        }
        let mut by_edge: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, s) in segs.iter().enumerate() {
            by_edge.entry(s[0].0).or_default().push(i);
            by_edge.entry(s[1].0).or_default().push(i);
        }
        let mut used = vec![false; segs.len()];
        let mut out = Vec::new();
        let (ox, oy) = (self.x as f32 + 0.5, self.y as f32 + 0.5);
        for start in 0..segs.len() {
            if used[start] {
                continue;
            }
            used[start] = true;
            let mut line = vec![segs[start][0].1, segs[start][1].1];
            // forwards from its end, then backwards from its start
            for dir in 0..2 {
                let mut edge = if dir == 0 {
                    segs[start][1].0
                } else {
                    segs[start][0].0
                };
                while let Some(&next) = by_edge
                    .get(&edge)
                    .and_then(|v| v.iter().find(|&&j| !used[j]))
                {
                    used[next] = true;
                    let s = segs[next];
                    let (far_edge, far_pt) = if s[0].0 == edge { s[1] } else { s[0] };
                    if dir == 0 {
                        line.push(far_pt);
                    } else {
                        line.insert(0, far_pt);
                    }
                    edge = far_edge;
                }
            }
            out.push(line.into_iter().map(|(x, y)| (x + ox, y + oy)).collect());
        }
        out
    }
}

/// `pts` with points closer than `min` to the last kept one left out (the ends kept).
fn thinned(pts: &[(f32, f32)], min: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
    for (i, &p) in pts.iter().enumerate() {
        let last = i + 1 == pts.len();
        if out
            .last()
            .is_none_or(|q| (p.0 - q.0).hypot(p.1 - q.1) >= min || last)
        {
            out.push(p);
        }
    }
    out
}

impl Painter {
    /// The hard line's coverage of each canvas pixel (0–255) for the selection now. None
    /// without a selection.
    fn edge_coverage(&self, width: f32, at: EdgeAt) -> Option<Vec<u8>> {
        let sel = self.selection.as_ref()?;
        let (cw, ch) = (self.width as usize, self.height as usize);
        let width = width.clamp(0.5, 500.0);
        let f = Field::of(sel, cw, ch, width)?;
        let (lo, hi) = at.band(width);
        let mut cov = vec![0u8; cw * ch];
        for by in 0..f.h {
            let y = f.y + by as i64;
            if y < 0 || y as usize >= ch {
                continue;
            }
            for bx in 0..f.w {
                let x = f.x + bx as i64;
                if x < 0 || x as usize >= cw {
                    continue;
                }
                let d = f.d[by * f.w + bx];
                // how much of the pixel (as a span of distance) is in the band
                let c = ((hi.min(d + 0.5) - lo.max(d - 0.5)).clamp(0.0, 1.0) * 255.0).round();
                cov[y as usize * cw + x as usize] = c as u8;
            }
        }
        Some(cov)
    }

    /// Stroke the selection's edge with a hard line `width` px wide (`at` it: inside, on or
    /// outside), in `rgb` at `opacity`, on the active layer: one undo step. The selection
    /// stays, and doesn't clip the line. False without a selection, or if nothing changed.
    pub fn stroke_selection_line(
        &mut self,
        width: f32,
        at: EdgeAt,
        rgb: [u8; 3],
        opacity: f32,
    ) -> bool {
        let Some(cov) = self.edge_coverage(width, at) else {
            return false;
        };
        let sel = self.selection.take();
        let ok = self.fill_mask(&cov, rgb, opacity);
        self.selection = sel;
        ok
    }

    /// The paths a brush runs along to stroke the selection's edge for a `width` px line
    /// (`at` it): the selection's outline, moved in or out by half the width. Canvas pixels;
    /// closed loops end where they start.
    pub fn selection_paths(&self, width: f32, at: EdgeAt) -> Vec<Vec<(f32, f32)>> {
        let Some(sel) = self.selection.as_ref() else {
            return Vec::new();
        };
        let width = width.clamp(0.5, 500.0);
        let (lo, hi) = at.band(width);
        let (cw, ch) = (self.width as usize, self.height as usize);
        let Some(f) = Field::of(sel, cw, ch, width) else {
            return Vec::new();
        };
        f.contours((lo + hi) / 2.0)
            .iter()
            .map(|l| thinned(l, 1.5))
            .filter(|l| l.len() >= 2)
            .collect()
    }

    /// Stroke the selection's edge with `brush` (its size set by the caller): it runs along
    /// [`Painter::selection_paths`] at `pressure` (0–1); `taper` thins each run to nothing at
    /// its ends. One undo step; the selection stays and doesn't clip it (nor does symmetry
    /// or wrap-around copy it). False without a selection, or if nothing was painted.
    pub fn stroke_selection_brush(
        &mut self,
        brush: &Brush,
        width: f32,
        at: EdgeAt,
        pressure: f32,
        taper: bool,
    ) -> bool {
        if !self.idle() {
            return false;
        }
        let paths = self.selection_paths(width, at);
        if paths.is_empty() {
            return false;
        }
        let sel = self.selection.take();
        let sym = self.symmetry.take();
        let wrap = std::mem::replace(&mut self.wrap, false);
        let gpu = std::mem::replace(&mut self.gpu_strokes, false);
        let before = self.undo.len();
        let mut steps = 0;
        let pressure = pressure.clamp(0.05, 1.0);
        for path in &paths {
            let total: f32 = path
                .windows(2)
                .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
                .sum::<f32>()
                .max(1.0);
            let ramp = (total * 0.15).max(1.0);
            let mut along = 0.0f32;
            let mut prev = path[0];
            for &p in path {
                let step = (p.0 - prev.0).hypot(p.1 - prev.1);
                along += step;
                prev = p;
                let k = if taper {
                    (along / ramp).min((total - along) / ramp).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                // (about a pixel a millisecond: a steady hand)
                let dt = (step as f64 / 1000.0).max(0.001);
                self.stroke_to(brush, p.0, p.1, pressure * k.max(0.02), 0.0, 0.0, dt);
            }
            self.end_stroke(brush);
            if self.undo.len() > before + steps {
                steps += 1;
            }
        }
        // one step for every run
        for _ in 1..steps {
            self.join_last_edits();
        }
        self.selection = sel;
        self.symmetry = sym;
        self.wrap = wrap;
        self.gpu_strokes = gpu;
        steps > 0
    }

    /// Take the last step back without leaving it to redo (a live preview replaced), if
    /// it's still the latest change: `edits` is [`Painter::edits`] just after it was made.
    pub fn take_back(&mut self, edits: u64) -> bool {
        if self.edits != edits || !self.idle() {
            return false;
        }
        let Some(e) = self.undo.pop() else {
            return false;
        };
        let inv = self.apply(e);
        self.note_edited(&inv);
        self.edits += 1;
        // the step it pushed out of the history has room again
        if let Some(d) = self.dropped.take() {
            self.undo.insert(0, d);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(p: &mut Painter, x: usize, y: usize) -> [u8; 4] {
        p.flush();
        let w = p.width() as usize;
        let i = (y * w + x) * 4;
        let rgba = p.rgba();
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    /// A 40×40 square selected at (30, 30) on a 100×100 canvas.
    fn square() -> Painter {
        let mut p = Painter::new(100, 100);
        let mut m = vec![0u8; 100 * 100];
        for y in 30..70 {
            for x in 30..70 {
                m[y * 100 + x] = 255;
            }
        }
        p.restore_selection(&m);
        p
    }

    fn red(c: [u8; 4]) -> bool {
        c[0] > 200 && c[1] < 60
    }

    #[test]
    fn distances_are_euclidean() {
        let mut to = vec![false; 9 * 9];
        to[4 * 9 + 4] = true;
        let d = distance_to(&to, 9, 9);
        assert_eq!(d[4 * 9 + 4], 0.0);
        assert!((d[4 * 9 + 7] - 3.0).abs() < 1e-4);
        assert!((d[0] - (32f32).sqrt()).abs() < 1e-4);
    }

    #[test]
    fn an_outside_line_is_as_wide_as_asked_with_clean_corners() {
        let mut p = square();
        assert!(p.stroke_selection_line(4.0, EdgeAt::Outside, [220, 20, 20], 1.0));
        // left edge: x 26..30 painted, 25 and 30 not
        for x in 26..30 {
            assert!(red(px(&mut p, x, 50)), "x {x} is the line");
        }
        assert!(!red(px(&mut p, 25, 50)));
        assert!(!red(px(&mut p, 30, 50)), "inside stays");
        // a corner: filled round it, no gap
        assert!(red(px(&mut p, 28, 28)));
        assert!(
            !red(px(&mut p, 24, 24)),
            "corners are rounded off, not squared"
        );
        // the selection is still there; one undo takes it all
        assert!(p.has_selection());
        assert!(p.undo());
        assert!(!red(px(&mut p, 27, 50)));
    }

    #[test]
    fn inside_and_centre_lines_sit_where_asked() {
        let mut p = square();
        assert!(p.stroke_selection_line(4.0, EdgeAt::Inside, [220, 20, 20], 1.0));
        assert!(red(px(&mut p, 31, 50)) && red(px(&mut p, 33, 50)));
        assert!(!red(px(&mut p, 29, 50)) && !red(px(&mut p, 35, 50)));
        let mut p = square();
        assert!(p.stroke_selection_line(4.0, EdgeAt::Centre, [220, 20, 20], 1.0));
        assert!(red(px(&mut p, 28, 50)) && red(px(&mut p, 31, 50)));
        assert!(!red(px(&mut p, 26, 50)) && !red(px(&mut p, 33, 50)));
        // no selection: nothing
        let mut p = Painter::new(50, 50);
        assert!(!p.stroke_selection_line(4.0, EdgeAt::Inside, [0, 0, 0], 1.0));
    }

    #[test]
    fn paths_follow_the_edge_moved_by_half_the_width() {
        let p = square();
        let paths = p.selection_paths(4.0, EdgeAt::Outside);
        assert_eq!(paths.len(), 1, "one loop");
        let l = &paths[0];
        let (a, b) = (l[0], l[l.len() - 1]);
        assert!((a.0 - b.0).hypot(a.1 - b.1) < 2.0, "closed");
        // every point 2 px outside the square's edge (30..70)
        for &(x, y) in l {
            let dx = (30.0 - x).max(x - 70.0).max(0.0);
            let dy = (30.0 - y).max(y - 70.0).max(0.0);
            let d = dx.hypot(dy);
            assert!((d - 2.0).abs() < 0.8, "({x}, {y}) is {d} out");
        }
    }

    #[test]
    fn a_brush_run_paints_along_the_edge_in_one_step() {
        let mut p = square();
        let mut b = Brush::new();
        b.get_mut(hokusai::BrushSetting::Radius).base_value = 2.0f32.ln();
        b.get_mut(hokusai::BrushSetting::Opaque).base_value = 1.0;
        b.get_mut(hokusai::BrushSetting::DabsPerActualRadius)
            .base_value = 2.0;
        b.get_mut(hokusai::BrushSetting::Hardness).base_value = 1.0;
        crate::set_brush_rgb(&mut b, 220, 20, 20);
        let steps = p.history_steps().0.len();
        assert!(p.stroke_selection_brush(&b, 4.0, EdgeAt::Outside, 1.0, false));
        assert_eq!(p.history_steps().0.len(), steps + 1, "one step");
        assert!(
            px(&mut p, 28, 50)[3] > 0 && px(&mut p, 28, 50)[0] > 150,
            "on the path"
        );
        assert_eq!(
            px(&mut p, 50, 50),
            [255, 255, 255, 255],
            "the middle untouched"
        );
        assert!(p.has_selection());
        // taken back: nothing left, nothing to redo
        let e = p.edits();
        assert!(p.take_back(e));
        assert_eq!(px(&mut p, 28, 50), [255, 255, 255, 255]);
        assert!(!p.redo());
    }
}
