//! Speed lines and focus lines (S20-T06), manga's and anime's: a fill layer's kind
//! ([`crate::fill::Fill::Lines`]), kept editable. Parallel speed lines cross the canvas
//! along one direction; focus lines close in on a point, stopping at an empty ellipse
//! round it.
//!
//! The lines are tapered shapes (convex polygons, [`SpeedLines::shapes`]) filled with
//! exact, smooth-edged coverage ([`lines_tiles`]), not brush strokes. They come from the
//! settings and a seed alone: a small fixed random sequence ([`unit`], integer arithmetic,
//! the same everywhere), so the same seed gives the same lines on every machine and to
//! everyone drawing together. They are drawn at the canvas's own resolution, so a canvas
//! made bigger draws them again, sharp, at its new size.

use std::collections::HashMap;
use std::f32::consts::TAU;

use hokusai::tile::empty_tile;
use hokusai::{TILE_SIZE, fix15};

use crate::{TileKey, TileMap};

/// The most lines a layer draws.
pub const MAX_COUNT: u32 = 1000;
/// A line's width (px), its least and most.
pub const WIDTH: (f32, f32) = (0.5, 200.0);
/// An outline's width (px), its least and most.
pub const EDGE: (f32, f32) = (0.5, 20.0);

/// Which lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeedKind {
    /// parallel speed lines across the canvas, along [`SpeedLines::angle`]
    Parallel,
    /// focus lines, closing in on [`SpeedLines::centre`]
    #[default]
    Focus,
}

/// Speed or focus lines' settings. Positions and sizes are canvas px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedLines {
    pub kind: SpeedKind,
    /// the random sequence the lines are placed by
    pub seed: u32,
    /// how many lines (1–[`MAX_COUNT`])
    pub count: u32,
    /// a line's width at its widest (px)
    pub width: f32,
    /// 0–1: how much a line narrows to its ends (1: to a point); a parallel line narrows to
    /// both ends, a focus line to its inner end
    pub taper: f32,
    /// 0–1: how much the lines' lengths vary (parallel: shorter; focus: their inner ends
    /// further out)
    pub length_jitter: f32,
    /// parallel: the lines' direction, degrees (0 = left to right, 90 = bottom to top)
    pub angle: f32,
    /// parallel: 0–1, how unevenly the lines are spaced (1: by up to half a gap)
    pub spacing_jitter: f32,
    /// focus: the point the lines close in on, the empty ellipse's centre
    pub centre: [f32; 2],
    /// focus: the empty ellipse's radii (px) and turn (degrees, anticlockwise)
    pub rx: f32,
    pub ry: f32,
    pub turn: f32,
    /// focus: 0–1, how unevenly the lines go round (1: by up to half a gap)
    pub angle_jitter: f32,
    /// focus: filled wedges (true) or their outlines only, [`Self::edge`] wide
    pub filled: bool,
    pub edge: f32,
}

impl Default for SpeedLines {
    fn default() -> Self {
        SpeedLines {
            kind: SpeedKind::Focus,
            seed: 1,
            count: 120,
            width: 12.0,
            taper: 1.0,
            length_jitter: 0.5,
            angle: 0.0,
            spacing_jitter: 0.6,
            centre: [0.0, 0.0],
            rx: 100.0,
            ry: 80.0,
            turn: 0.0,
            angle_jitter: 0.5,
            filled: true,
            edge: 2.0,
        }
    }
}

/// SplitMix64's finaliser.
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Line `line`'s `k`th random number for `seed`, 0 ≤ n < 1: integer arithmetic only, so it
/// is the same on every machine. (Each line has its own, so changing how much the lines
/// vary moves them smoothly, never shuffles them.)
pub fn unit(seed: u32, line: u32, k: u32) -> f32 {
    let z = mix((((seed as u64) << 32) | line as u64) ^ mix(k as u64 + 0x9E37_79B9_7F4A_7C15));
    (z >> 40) as f32 / (1u64 << 24) as f32
}

impl SpeedLines {
    /// The settings kept in range (numbers that aren't: the defaults').
    pub fn checked(mut self) -> SpeedLines {
        let d = SpeedLines::default();
        let fix = |v: f32, lo: f32, hi: f32, or: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { or }
        };
        self.count = self.count.clamp(1, MAX_COUNT);
        self.width = fix(self.width, WIDTH.0, WIDTH.1, d.width);
        self.taper = fix(self.taper, 0.0, 1.0, d.taper);
        self.length_jitter = fix(self.length_jitter, 0.0, 1.0, d.length_jitter);
        self.angle = if self.angle.is_finite() {
            self.angle.rem_euclid(360.0)
        } else {
            0.0
        };
        self.spacing_jitter = fix(self.spacing_jitter, 0.0, 1.0, d.spacing_jitter);
        self.centre = self.centre.map(|v| fix(v, -1.0e6, 1.0e6, 0.0));
        self.rx = fix(self.rx, 0.0, 1.0e6, d.rx);
        self.ry = fix(self.ry, 0.0, 1.0e6, d.ry);
        self.turn = if self.turn.is_finite() {
            self.turn.rem_euclid(360.0)
        } else {
            0.0
        };
        self.angle_jitter = fix(self.angle_jitter, 0.0, 1.0, d.angle_jitter);
        self.edge = fix(self.edge, EDGE.0, EDGE.1, d.edge);
        self
    }

    /// The empty ellipse's axes on the canvas: its own x and y, as unit vectors (screen y
    /// down, so turning anticlockwise is up from the right).
    pub fn axes(&self) -> ([f32; 2], [f32; 2]) {
        let t = self.turn.to_radians();
        ([t.cos(), -t.sin()], [t.sin(), t.cos()])
    }

    /// How far from the centre the empty ellipse's edge is, along unit vector `u`.
    fn ellipse_reach(&self, u: [f32; 2]) -> f32 {
        let (ex, ey) = self.axes();
        let lx = (u[0] * ex[0] + u[1] * ex[1]) / self.rx.max(0.01);
        let ly = (u[0] * ey[0] + u[1] * ey[1]) / self.ry.max(0.01);
        let k = (lx * lx + ly * ly).sqrt();
        if k <= 1e-9 { f32::MAX } else { 1.0 / k }
    }

    /// The lines over a `w`×`h` canvas, as convex polygons (canvas px; a line's outline is
    /// several).
    pub fn shapes(&self, w: f32, h: f32) -> Vec<Vec<[f32; 2]>> {
        let s = self.checked();
        match s.kind {
            SpeedKind::Parallel => s.parallel(w, h),
            SpeedKind::Focus => s.focus(w, h),
        }
    }

    fn parallel(&self, w: f32, h: f32) -> Vec<Vec<[f32; 2]>> {
        let a = self.angle.to_radians();
        let d = [a.cos(), -a.sin()];
        let n = [-d[1], d[0]];
        let corners = [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]];
        let along = |p: [f32; 2], v: [f32; 2]| p[0] * v[0] + p[1] * v[1];
        let range = |v: [f32; 2]| {
            corners.iter().fold((f32::MAX, f32::MIN), |(lo, hi), c| {
                let t = along(*c, v);
                (lo.min(t), hi.max(t))
            })
        };
        let (dmin, dmax) = range(d);
        let (nmin, nmax) = range(n);
        // (past the canvas by a line's width, so full-length lines end off it)
        let margin = self.width + 2.0;
        let full = dmax - dmin + 2.0 * margin;
        let step = (nmax - nmin) / self.count as f32;
        let hw = self.width / 2.0;
        let he = hw * (1.0 - self.taper);
        let at = |s: f32, o: f32, k: f32| [d[0] * s + n[0] * (o + k), d[1] * s + n[1] * (o + k)];
        (0..self.count)
            .map(|i| {
                let r = |k| unit(self.seed, i, k);
                let off = nmin + (i as f32 + 0.5 + self.spacing_jitter * (r(0) - 0.5)) * step;
                let len = full * (1.0 - 0.85 * self.length_jitter * r(1));
                let s0 = dmin - margin + r(2) * (full - len);
                let (s1, sm) = (s0 + len, s0 + len / 2.0);
                vec![
                    at(s0, off, he),
                    at(sm, off, hw),
                    at(s1, off, he),
                    at(s1, off, -he),
                    at(sm, off, -hw),
                    at(s0, off, -he),
                ]
            })
            .collect()
    }

    fn focus(&self, w: f32, h: f32) -> Vec<Vec<[f32; 2]>> {
        let c = self.centre;
        let far = [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]]
            .iter()
            .map(|q: &[f32; 2]| (q[0] - c[0]).hypot(q[1] - c[1]))
            .fold(0.0f32, f32::max)
            + self.width
            + 2.0;
        let gap = TAU / self.count as f32;
        let phase = unit(self.seed, u32::MAX, 0) * gap;
        let (ho, hi) = (self.width / 2.0, self.width / 2.0 * (1.0 - self.taper));
        let mut out = Vec::new();
        for i in 0..self.count {
            let r = |k| unit(self.seed, i, k);
            let th = phase + gap * (i as f32 + self.angle_jitter * (r(0) - 0.5));
            let u = [th.cos(), th.sin()];
            let p = [-u[1], u[0]];
            let reach = self.ellipse_reach(u);
            if reach >= far {
                continue;
            }
            let inner = reach + 0.5 * self.length_jitter * r(1) * (far - reach);
            let at = |d: f32, k: f32| [c[0] + u[0] * d + p[0] * k, c[1] + u[1] * d + p[1] * k];
            let wedge = [at(inner, hi), at(far, ho), at(far, -ho), at(inner, -hi)];
            if self.filled {
                out.push(wedge.to_vec());
            } else {
                // its outline: each side a strip `edge` wide (a side of no length goes)
                for k in 0..4 {
                    if let Some(s) = strip(wedge[k], wedge[(k + 1) % 4], self.edge) {
                        out.push(s);
                    }
                }
            }
        }
        out
    }
}

/// A straight strip `width` wide along `a`→`b` (None: too short to show).
fn strip(a: [f32; 2], b: [f32; 2], width: f32) -> Option<Vec<[f32; 2]>> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len < 1e-3 {
        return None;
    }
    // (a half width further at each end, so the sides meet at the corners)
    let h = width / 2.0;
    let (ux, uy) = (dx / len * h, dy / len * h);
    let (nx, ny) = (-uy, ux);
    Some(vec![
        [a[0] - ux + nx, a[1] - uy + ny],
        [b[0] + ux + nx, b[1] + uy + ny],
        [b[0] + ux - nx, b[1] + uy - ny],
        [a[0] - ux - nx, a[1] - uy - ny],
    ])
}

/// Twice a polygon's signed area.
fn area2(p: &[[f32; 2]]) -> f32 {
    let mut s = 0.0;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s
}

/// The part of `p` on one side of an axis-aligned line: `axis` 0 is x, 1 is y; `keep_below`
/// keeps where that coordinate is ≤ `v`, otherwise ≥ (Sutherland–Hodgman).
fn clip(p: &[[f32; 2]], axis: usize, v: f32, keep_below: bool) -> Vec<[f32; 2]> {
    let inside = |q: [f32; 2]| {
        if keep_below {
            q[axis] <= v
        } else {
            q[axis] >= v
        }
    };
    let mut out = Vec::with_capacity(p.len() + 2);
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let (ia, ib) = (inside(a), inside(b));
        if ia {
            out.push(a);
        }
        if ia != ib {
            let t = (v - a[axis]) / (b[axis] - a[axis]);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

/// How much of each canvas pixel the shapes cover (0–1), by tile, in one band of rows.
struct Cover {
    w: i32,
    /// the rows covered here: `rows.0` up to (not with) `rows.1`
    rows: (i32, i32),
    tiles: HashMap<TileKey, Vec<f32>>,
}

impl Cover {
    fn add(&mut self, x: i32, y: i32, c: f32) {
        let ts = TILE_SIZE as i32;
        let t = self
            .tiles
            .entry((x.div_euclid(ts), y.div_euclid(ts)))
            .or_insert_with(|| vec![0.0; TILE_SIZE * TILE_SIZE]);
        let a = &mut t[(y.rem_euclid(ts) * ts + x.rem_euclid(ts)) as usize];
        // (shapes overlapping cover as paint over paint does: never past all)
        *a += c * (1.0 - *a);
    }

    /// Covers a convex polygon (its rows in this band), `y` its top and bottom: each pixel
    /// by the exact area of it inside the pixel.
    fn convex(&mut self, poly: &[[f32; 2]], (y0, y1): (f32, f32)) {
        let a2 = area2(poly);
        if poly.len() < 3 || a2.abs() < 1e-6 {
            return;
        }
        let sign = a2.signum();
        // a point inside every edge (on an edge counts)
        let inside = |x: f32, y: f32| {
            (0..poly.len()).all(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) * sign >= 0.0
            })
        };
        let ya = (y0.floor() as i32).max(self.rows.0);
        let yb = (y1.ceil() as i32).min(self.rows.1);
        for y in ya..yb {
            let yf = y as f32;
            let band = clip(&clip(poly, 1, yf, false), 1, yf + 1.0, true);
            if band.len() < 3 {
                continue;
            }
            let (mut x0, mut x1) = (f32::MAX, f32::MIN);
            for q in &band {
                x0 = x0.min(q[0]);
                x1 = x1.max(q[0]);
            }
            let xa = (x0.floor() as i32).max(0);
            let xb = (x1.ceil() as i32).min(self.w);
            for x in xa..xb {
                let xf = x as f32;
                let c = if inside(xf, yf)
                    && inside(xf + 1.0, yf)
                    && inside(xf, yf + 1.0)
                    && inside(xf + 1.0, yf + 1.0)
                {
                    1.0
                } else {
                    let px = clip(&clip(&band, 0, xf, false), 0, xf + 1.0, true);
                    if px.len() < 3 {
                        continue;
                    }
                    (area2(&px).abs() / 2.0).min(1.0)
                };
                if c > 0.0 {
                    self.add(x, y, c);
                }
            }
        }
    }
}

/// A shape to cover, and its top and bottom.
type Shape = (Vec<[f32; 2]>, (f32, f32));

/// The lines' tiles over a `w`×`h` canvas, in `colour` (the project's, 0–1). (Each row
/// of tiles on its own, natively on every core: the shapes are covered in the same order
/// in each, so the pixels are the same however many cores.)
pub fn lines_tiles(lines: &SpeedLines, colour: [f32; 3], w: u32, h: u32) -> TileMap {
    let shapes: Vec<Shape> = lines
        .shapes(w as f32, h as f32)
        .into_iter()
        .filter(|p| p.iter().all(|q| q[0].is_finite() && q[1].is_finite()))
        .map(|p| {
            let ys = p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), q| {
                (lo.min(q[1]), hi.max(q[1]))
            });
            (p, ys)
        })
        .collect();
    // (as `layers::premul_fix15`, the colour made linear once)
    let one = fix15::FIX15_ONE as f32;
    let lin = colour.map(|v| hokusai::color::srgb_to_linear(v.clamp(0.0, 1.0)));
    let ts = TILE_SIZE as i32;
    let row = |ty: &i32| -> Vec<(TileKey, Box<hokusai::TilePixels>)> {
        let rows = (ty * ts, ((ty + 1) * ts).min(h as i32));
        let mut cover = Cover {
            w: w as i32,
            rows,
            tiles: HashMap::new(),
        };
        for (p, ys) in &shapes {
            if ys.1 > rows.0 as f32 && ys.0 < rows.1 as f32 {
                cover.convex(p, *ys);
            }
        }
        let mut out = Vec::with_capacity(cover.tiles.len());
        for (k, a) in cover.tiles {
            let mut t = empty_tile();
            let mut any = false;
            for (i, &v) in a.iter().enumerate() {
                let v = v.clamp(0.0, 1.0);
                if v <= 0.0 {
                    continue;
                }
                let px = [
                    (lin[0] * v * one).round() as u16,
                    (lin[1] * v * one).round() as u16,
                    (lin[2] * v * one).round() as u16,
                    (v * one).round() as u16,
                ];
                if px[3] != 0 {
                    t[i / TILE_SIZE][i % TILE_SIZE] = px;
                    any = true;
                }
            }
            if any {
                out.push((k, t));
            }
        }
        out
    };
    let rows: Vec<i32> = (0..(h as i32 + ts - 1) / ts).collect();
    #[cfg(not(target_arch = "wasm32"))]
    let bands: Vec<_> = {
        use rayon::prelude::*;
        rows.par_iter().map(row).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let bands: Vec<_> = rows.iter().map(row).collect();
    bands.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers::premul_fix15;

    fn alpha(t: &TileMap, x: i32, y: i32) -> u16 {
        let ts = TILE_SIZE as i32;
        t.get(&(x.div_euclid(ts), y.div_euclid(ts))).map_or(0, |t| {
            t[y.rem_euclid(ts) as usize][x.rem_euclid(ts) as usize][3]
        })
    }

    fn focus() -> SpeedLines {
        SpeedLines {
            centre: [200.0, 150.0],
            rx: 60.0,
            ry: 40.0,
            ..Default::default()
        }
    }

    #[test]
    fn the_random_numbers_are_fixed_and_spread() {
        // (the same numbers whatever the machine: these must never change, or files'
        // lines move)
        assert_eq!(unit(1, 0, 0).to_bits(), 1035299392);
        assert_eq!(unit(42, 7, 3).to_bits(), 1064431537);
        assert_ne!(unit(1, 0, 0), unit(2, 0, 0));
        assert_ne!(unit(1, 0, 0), unit(1, 1, 0));
        assert_ne!(unit(1, 0, 0), unit(1, 0, 1));
        let n: Vec<f32> = (0..2000).map(|i| unit(7, i, 0)).collect();
        assert!(n.iter().all(|v| (0.0..1.0).contains(v)));
        let mean = n.iter().sum::<f32>() / n.len() as f32;
        assert!((mean - 0.5).abs() < 0.03, "{mean}");
        let low = n.iter().filter(|v| **v < 0.1).count();
        assert!((150..250).contains(&low), "{low}");
    }

    #[test]
    fn the_same_seed_gives_the_same_lines_and_another_seed_others() {
        let a = lines_tiles(&focus(), [0.0; 3], 400, 300);
        let b = lines_tiles(&focus(), [0.0; 3], 400, 300);
        assert!(!a.is_empty());
        assert_eq!(a, b);
        let other = SpeedLines { seed: 2, ..focus() };
        assert_ne!(lines_tiles(&other, [0.0; 3], 400, 300), a);
        let p = SpeedLines {
            kind: SpeedKind::Parallel,
            count: 30,
            width: 4.0,
            ..focus()
        };
        assert_eq!(
            lines_tiles(&p, [0.0; 3], 400, 300),
            lines_tiles(&p, [0.0; 3], 400, 300)
        );
    }

    #[test]
    fn focus_lines_leave_the_ellipse_empty_and_reach_the_edges() {
        let t = lines_tiles(&focus(), [0.0; 3], 400, 300);
        // nothing inside the ellipse (its centre, and just inside its ends)
        for (x, y) in [(200, 150), (145, 150), (255, 150), (200, 113), (200, 187)] {
            assert_eq!(alpha(&t, x, y), 0, "{x},{y}");
        }
        // some ink near every edge
        let inked = |pts: Vec<(i32, i32)>| pts.into_iter().any(|(x, y)| alpha(&t, x, y) > 0);
        assert!(inked((0..400).map(|x| (x, 1)).collect()));
        assert!(inked((0..400).map(|x| (x, 298)).collect()));
        assert!(inked((0..300).map(|y| (1, y)).collect()));
        assert!(inked((0..300).map(|y| (398, y)).collect()));
        // nothing past the canvas
        assert!(
            t.keys()
                .all(|&(tx, ty)| tx >= 0 && ty >= 0 && tx < 7 && ty < 5)
        );
    }

    #[test]
    fn edges_are_smooth_and_coverage_is_exact() {
        // one fat horizontal line, no taper: its rows inside are full, its edge rows part
        let s = SpeedLines {
            kind: SpeedKind::Parallel,
            count: 1,
            width: 10.0,
            taper: 0.0,
            length_jitter: 0.0,
            spacing_jitter: 0.0,
            ..Default::default()
        };
        let t = lines_tiles(&s, [0.0; 3], 100, 50);
        // the line's middle is y = 25: covered from 20 to 30
        let one = fix15::FIX15_ONE as u16;
        assert_eq!(alpha(&t, 50, 25), one);
        assert_eq!(alpha(&t, 50, 20), one);
        assert_eq!(alpha(&t, 50, 19), 0);
        assert_eq!(alpha(&t, 50, 30), 0);
        // half a pixel over: half covered
        let s = SpeedLines { width: 9.0, ..s };
        let t = lines_tiles(&s, [0.0; 3], 100, 50);
        let half = alpha(&t, 50, 20) as f32 / one as f32;
        assert!((half - 0.5).abs() < 0.01, "{half}");
        // the colour premultiplied as the rest of the engine does it
        let t = lines_tiles(&s, [0.8, 0.2, 0.1], 100, 50);
        let px = t[&(0, 0)][25][50];
        assert_eq!(px, premul_fix15([0.8, 0.2, 0.1], 1.0));
    }

    #[test]
    fn outlines_are_thinner_than_wedges_and_follow_them() {
        let filled = lines_tiles(&focus(), [0.0; 3], 400, 300);
        let outline = SpeedLines {
            filled: false,
            width: 40.0,
            count: 12,
            ..focus()
        };
        let wide = SpeedLines {
            filled: true,
            ..outline
        };
        let sum = |t: &TileMap| -> u64 {
            t.values()
                .flat_map(|t| t.iter().flatten())
                .map(|p| p[3] as u64)
                .sum()
        };
        let (o, w) = (
            lines_tiles(&outline, [0.0; 3], 400, 300),
            lines_tiles(&wide, [0.0; 3], 400, 300),
        );
        assert!(sum(&o) > 0 && sum(&o) < sum(&w), "{} {}", sum(&o), sum(&w));
        assert!(!filled.is_empty());
    }

    #[test]
    fn parallel_lines_run_along_their_angle() {
        let s = SpeedLines {
            kind: SpeedKind::Parallel,
            count: 8,
            width: 6.0,
            taper: 0.0,
            length_jitter: 0.0,
            spacing_jitter: 0.0,
            angle: 90.0,
            ..Default::default()
        };
        let t = lines_tiles(&s, [0.0; 3], 160, 100);
        // upright lines: each column as inked top to bottom
        for x in 0..160 {
            let top = alpha(&t, x, 0) as i32;
            assert!(
                (0..100).all(|y| (alpha(&t, x, y) as i32 - top).abs() < 64),
                "column {x}"
            );
        }
        assert!((0..160).any(|x| alpha(&t, x, 50) > 0));
    }

    #[test]
    fn settings_out_of_range_are_kept_in_it() {
        let s = SpeedLines {
            count: 0,
            width: f32::NAN,
            taper: 5.0,
            angle: -90.0,
            edge: 100.0,
            ..Default::default()
        }
        .checked();
        assert_eq!(s.count, 1);
        assert_eq!(s.width, SpeedLines::default().width);
        assert_eq!(s.taper, 1.0);
        assert_eq!(s.angle, 270.0);
        assert_eq!(s.edge, EDGE.1);
        let big = SpeedLines {
            count: u32::MAX,
            ..Default::default()
        };
        assert_eq!(big.checked().count, MAX_COUNT);
    }
}
