//! Find perspective (S15-T15): set the perspective guides from a photo or a picture.
//!
//! The picture's straight edges are found (a small line-segment detector: pixels whose
//! edges run the same way are grown into regions, each fitted with a line), grouped by
//! the point they run to (every pair of the longest edges proposes a vanishing point, the
//! one most edges agree with wins, and it's then fitted to all of them by least squares),
//! and up to three such points become the 1-, 2- or 3-point guides. Edges that are
//! parallel in the picture (a point far away: the verticals of a 2-point view, the
//! horizontals of a 1-point one) are taken out but don't make a point.
//!
//! Positions are canvas pixels, as the guides keep them.

use super::guides::Pt;

/// How big the picture is looked at: a larger picture is scaled down to this (longest side).
const WORK: usize = 1024;
/// How strong an edge must be (0–1: how much lighter one side is than the other).
const STRONG: f32 = 0.08;
/// How far a pixel's edge may turn from its region's and still join it.
const BEND: f32 = 22.5 * std::f32::consts::PI / 180.0;
/// How far an edge may point away from a vanishing point and still run to it.
const AGREE: f64 = 1.5 * std::f64::consts::PI / 180.0;
/// How many of the longest edges propose vanishing points (every pair of them).
const PROPOSERS: usize = 90;
/// How many edges must run to a point for it to count (a drawn line has two sides, so
/// three lines at least: any two lines meet somewhere).
const MIN_EDGES: usize = 5;
/// A point this many canvas diagonals away is "at infinity": parallel edges.
const FAR: f64 = 8.0;

/// A straight edge in the picture: its two ends (canvas pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub a: Pt,
    pub b: Pt,
}

impl Edge {
    pub fn length(&self) -> f32 {
        (self.b[0] - self.a[0]).hypot(self.b[1] - self.a[1])
    }
}

/// What was found: the guides' points (1, 2 or 3) and their places (the first `points` of
/// `vps` are used; the rest are the ones passed in, kept), with how many edges agree.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub points: u8,
    pub vps: Vec<Pt>,
    pub edges: usize,
}

/// The straight edges of a picture (straight RGBA8, `w` × `h`), longest first. Clear pixels
/// count as white paper.
pub fn edges(rgba: &[u8], w: usize, h: usize) -> Vec<Edge> {
    if w < 8 || h < 8 || rgba.len() < w * h * 4 {
        return Vec::new();
    }
    let (g, gw, gh, k) = grey(rgba, w, h);
    let g = blur(&g, gw, gh);
    let (mag, ang) = gradient(&g, gw, gh);
    let mut out = grow(&mag, &ang, gw, gh)
        .into_iter()
        .map(|e| Edge {
            a: [e.a[0] * k, e.a[1] * k],
            b: [e.b[0] * k, e.b[1] * k],
        })
        .collect::<Vec<_>>();
    out.sort_by(|a, b| b.length().total_cmp(&a.length()));
    out
}

/// The perspective of a picture (straight RGBA8, `w` × `h`): None when it has no clear
/// vanishing point. `keep` are the guides' current points, kept for those not found.
pub fn find(rgba: &[u8], w: usize, h: usize, keep: &[Pt]) -> Option<Found> {
    from_edges(&edges(rgba, w, h), w as f32, h as f32, keep)
}

/// The perspective the edges run to, on a `w` × `h` canvas.
pub fn from_edges(edges: &[Edge], w: f32, h: f32, keep: &[Pt]) -> Option<Found> {
    let frame = Frame::new(w, h);
    let lines: Vec<Line> = edges.iter().filter_map(|e| frame.line(e)).collect();
    if lines.len() < 2 {
        return None;
    }
    let total: f64 = lines.iter().map(|l| l.len).sum();
    let mut left: Vec<usize> = (0..lines.len()).collect();
    // (point in canvas pixels, or None at infinity; its score; its edges)
    let mut points: Vec<(Option<Pt>, f64, usize)> = Vec::new();
    for _ in 0..5 {
        let Some((v, score, agree)) = best_point(&lines, &left) else {
            break;
        };
        if agree.len() < MIN_EDGES || score < 0.05 * total {
            break;
        }
        left.retain(|i| !agree.contains(i));
        points.push((frame.canvas_point(v), score, agree.len()));
        if left.len() < 2 {
            break;
        }
    }
    let strongest = points
        .iter()
        .filter(|p| p.0.is_some())
        .map(|p| p.1)
        .fold(0.0, f64::max);
    // weak points (a few stray edges) don't count
    let finite: Vec<(Pt, usize)> = points
        .iter()
        .filter(|p| p.1 >= 0.15 * strongest)
        .filter_map(|p| p.0.map(|v| (v, p.2)))
        .collect();
    let (vertical, horizon): (Vec<_>, Vec<_>) =
        finite.into_iter().partition(|(v, _)| is_vertical(*v, w, h));
    let mut vps: Vec<Pt> = keep.to_vec();
    vps.resize(3, [w / 2.0, h / 2.0]);
    let mut on_horizon: Vec<(Pt, usize)> = horizon.into_iter().take(2).collect();
    let (points, edges) = match on_horizon.len() {
        0 => return None,
        1 => {
            vps[0] = on_horizon[0].0;
            (1, on_horizon[0].1)
        }
        _ => {
            // left to right along the horizon
            on_horizon.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
            vps[0] = on_horizon[0].0;
            vps[1] = on_horizon[1].0;
            let both = on_horizon[0].1 + on_horizon[1].1;
            match vertical.first() {
                Some((v, n)) => {
                    vps[2] = *v;
                    (3, both + n)
                }
                None => (2, both),
            }
        }
    };
    Some(Found { points, vps, edges })
}

/// A point straight above or below the picture, off it: the verticals' (3-point).
fn is_vertical(v: Pt, w: f32, h: f32) -> bool {
    let (dx, dy) = (v[0] - w / 2.0, v[1] - h / 2.0);
    dy.abs() > 1.5 * dx.abs() && !(0.0..=h).contains(&v[1])
}

/// An edge as a line in the frame's own units (the canvas centred, half its diagonal 1),
/// with its middle, direction and length.
#[derive(Debug, Clone, Copy)]
struct Line {
    /// the line ax + by + c = 0, with a² + b² = 1
    l: [f64; 3],
    mid: [f64; 2],
    dir: [f64; 2],
    len: f64,
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    c: [f64; 2],
    s: f64,
}

impl Frame {
    fn new(w: f32, h: f32) -> Frame {
        Frame {
            c: [w as f64 / 2.0, h as f64 / 2.0],
            s: ((w as f64).hypot(h as f64) / 2.0).max(1.0),
        }
    }
    fn at(&self, p: Pt) -> [f64; 2] {
        [
            (p[0] as f64 - self.c[0]) / self.s,
            (p[1] as f64 - self.c[1]) / self.s,
        ]
    }
    fn line(&self, e: &Edge) -> Option<Line> {
        let (p, q) = (self.at(e.a), self.at(e.b));
        let d = [q[0] - p[0], q[1] - p[1]];
        let len = d[0].hypot(d[1]);
        if len < 1e-9 {
            return None;
        }
        let l = cross([p[0], p[1], 1.0], [q[0], q[1], 1.0]);
        let n = l[0].hypot(l[1]);
        Some(Line {
            l: [l[0] / n, l[1] / n, l[2] / n],
            mid: [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0],
            dir: [d[0] / len, d[1] / len],
            len,
        })
    }
    /// A vanishing point (homogeneous, frame units) in canvas pixels; None at infinity.
    fn canvas_point(&self, v: [f64; 3]) -> Option<Pt> {
        if v[2].abs() < 1e-12 {
            return None;
        }
        let (x, y) = (v[0] / v[2], v[1] / v[2]);
        if x.hypot(y) > 2.0 * FAR {
            return None;
        }
        Some([
            (x * self.s + self.c[0]) as f32,
            (y * self.s + self.c[1]) as f32,
        ])
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit3(v: [f64; 3]) -> Option<[f64; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n > 1e-12).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

/// Whether a line runs to the point `v` (homogeneous): the way from its middle to the
/// point is within [`AGREE`] of its own direction (either way along it).
fn agrees(line: &Line, v: [f64; 3]) -> bool {
    let to = [v[0] - line.mid[0] * v[2], v[1] - line.mid[1] * v[2]];
    let n = to[0].hypot(to[1]);
    if n < 1e-12 {
        return false;
    }
    let sin = (line.dir[0] * to[1] - line.dir[1] * to[0]).abs() / n;
    sin < AGREE.sin()
}

/// The point most of `left`'s length runs to: proposed by pairs of the longest lines,
/// then fitted to the lines that agree (twice, as the fit can bring in more). Its score
/// (the length that agrees) and which lines agree.
fn best_point(lines: &[Line], left: &[usize]) -> Option<([f64; 3], f64, Vec<usize>)> {
    let mut long: Vec<usize> = left.to_vec();
    long.sort_by(|a, b| lines[*b].len.total_cmp(&lines[*a].len));
    long.truncate(PROPOSERS);
    let score = |v: [f64; 3]| -> f64 {
        left.iter()
            .filter(|i| agrees(&lines[**i], v))
            .map(|i| lines[*i].len)
            .sum()
    };
    let mut best: Option<([f64; 3], f64)> = None;
    for (n, &i) in long.iter().enumerate() {
        for &j in &long[n + 1..] {
            let Some(v) = unit3(cross(lines[i].l, lines[j].l)) else {
                continue;
            };
            let s = score(v);
            if best.is_none_or(|b| s > b.1) {
                best = Some((v, s));
            }
        }
    }
    let (mut v, _) = best?;
    for _ in 0..3 {
        let agree: Vec<usize> = left
            .iter()
            .copied()
            .filter(|i| agrees(&lines[*i], v))
            .collect();
        if agree.len() < 2 {
            break;
        }
        match fit(lines, &agree) {
            Some(f) => v = f,
            None => break,
        }
    }
    let agree: Vec<usize> = left
        .iter()
        .copied()
        .filter(|i| agrees(&lines[*i], v))
        .collect();
    let s = agree.iter().map(|i| lines[*i].len).sum();
    Some((v, s, agree))
}

/// The point closest to every line (least squares, each weighted by its length): the
/// smallest eigenvector of Σ w·l·lᵀ.
fn fit(lines: &[Line], which: &[usize]) -> Option<[f64; 3]> {
    let mut m = [[0.0f64; 3]; 3];
    for &i in which {
        let (l, w) = (lines[i].l, lines[i].len);
        for (r, row) in m.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell += w * l[r] * l[c];
            }
        }
    }
    unit3(smallest_eigenvector(m))
}

/// The eigenvector of a symmetric 3 × 3 matrix with the smallest eigenvalue (Jacobi).
fn smallest_eigenvector(m: [[f64; 3]; 3]) -> [f64; 3] {
    let mut a = m;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let (mut p, mut q) = (0, 1);
        for (pp, qq) in [(0, 2), (1, 2)] {
            if a[pp][qq].abs() > a[p][q].abs() {
                (p, q) = (pp, qq);
            }
        }
        if a[p][q].abs() < 1e-18 {
            break;
        }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        for row in a.iter_mut() {
            let (kp, kq) = (row[p], row[q]);
            row[p] = c * kp - s * kq;
            row[q] = s * kp + c * kq;
        }
        for k in 0..3 {
            let (pk, qk) = (a[p][k], a[q][k]);
            a[p][k] = c * pk - s * qk;
            a[q][k] = s * pk + c * qk;
        }
        for row in v.iter_mut() {
            let (kp, kq) = (row[p], row[q]);
            row[p] = c * kp - s * kq;
            row[q] = s * kp + c * kq;
        }
    }
    let i = (0..3)
        .min_by(|x, y| a[*x][*x].total_cmp(&a[*y][*y]))
        .unwrap_or(2);
    [v[0][i], v[1][i], v[2][i]]
}

/// The picture in grey (0 dark – 1 light, clear as white), scaled down by a whole number
/// to fit [`WORK`]: the grey, its size and the scale.
fn grey(rgba: &[u8], w: usize, h: usize) -> (Vec<f32>, usize, usize, f32) {
    let k = w.max(h).div_ceil(WORK).max(1);
    let (gw, gh) = (w.div_ceil(k), h.div_ceil(k));
    let mut sum = vec![0.0f32; gw * gh];
    let mut n = vec![0u32; gw * gh];
    for y in 0..h {
        let row = (y / k) * gw;
        for x in 0..w {
            let p = &rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            let a = p[3] as f32 / 255.0;
            let l = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
            let j = row + x / k;
            sum[j] += l * a + (1.0 - a);
            n[j] += 1;
        }
    }
    let g = sum
        .iter()
        .zip(&n)
        .map(|(s, c)| s / (*c).max(1) as f32)
        .collect();
    (g, gw, gh, k as f32)
}

/// A light 3 × 3 blur (1 2 1), so pixel noise doesn't break edges up.
fn blur(g: &[f32], w: usize, h: usize) -> Vec<f32> {
    let at = |x: isize, y: isize| {
        g[y.clamp(0, h as isize - 1) as usize * w + x.clamp(0, w as isize - 1) as usize]
    };
    let mut out = vec![0.0; w * h];
    for y in 0..h as isize {
        for x in 0..w as isize {
            let mut s = 0.0;
            for (dy, wy) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                for (dx, wx) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                    s += wy * wx * at(x + dx, y + dy);
                }
            }
            out[y as usize * w + x as usize] = s / 16.0;
        }
    }
    out
}

/// Each pixel's edge strength (0–1) and the way its edge runs (the level line's angle,
/// radians: dark kept on one side, so the two sides of a line run opposite ways).
fn gradient(g: &[f32], w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
    let mut mag = vec![0.0; w * h];
    let mut ang = vec![0.0; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let p = |dx: isize, dy: isize| {
                g[(y as isize + dy) as usize * w + (x as isize + dx) as usize]
            };
            let gx = (p(1, -1) + 2.0 * p(1, 0) + p(1, 1)) - (p(-1, -1) + 2.0 * p(-1, 0) + p(-1, 1));
            let gy = (p(-1, 1) + 2.0 * p(0, 1) + p(1, 1)) - (p(-1, -1) + 2.0 * p(0, -1) + p(1, -1));
            mag[y * w + x] = gx.hypot(gy) / 4.0;
            ang[y * w + x] = gx.atan2(-gy);
        }
    }
    (mag, ang)
}

fn turn(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(std::f32::consts::TAU);
    d.min(std::f32::consts::TAU - d)
}

/// The edges, in the scaled-down picture's pixels: strong pixels grown (strongest first)
/// into regions whose edges run the same way, each fitted with a line and kept when it's
/// long and thin.
fn grow(mag: &[f32], ang: &[f32], w: usize, h: usize) -> Vec<Edge> {
    let mut order: Vec<usize> = (0..w * h).filter(|i| mag[*i] > STRONG).collect();
    order.sort_by(|a, b| mag[*b].total_cmp(&mag[*a]));
    let shortest = (w.max(h) as f32 * 0.025).max(12.0);
    let mut used = vec![false; w * h];
    let mut out = Vec::new();
    let mut region: Vec<usize> = Vec::new();
    for seed in order {
        if used[seed] {
            continue;
        }
        used[seed] = true;
        region.clear();
        region.push(seed);
        let (mut sx, mut sy) = (ang[seed].cos(), ang[seed].sin());
        let mut theta = ang[seed];
        let mut i = 0;
        while i < region.len() {
            let p = region[i];
            i += 1;
            let (px, py) = (p % w, p / w);
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    let (nx, ny) = (px as isize + dx, py as isize + dy);
                    if (dx == 0 && dy == 0)
                        || nx < 1
                        || ny < 1
                        || nx >= w as isize - 1
                        || ny >= h as isize - 1
                    {
                        continue;
                    }
                    let q = ny as usize * w + nx as usize;
                    if used[q] || mag[q] <= STRONG || turn(ang[q], theta) > BEND {
                        continue;
                    }
                    used[q] = true;
                    region.push(q);
                    sx += ang[q].cos();
                    sy += ang[q].sin();
                    theta = sy.atan2(sx);
                }
            }
        }
        if region.len() < 10 {
            continue;
        }
        if let Some(e) = fit_region(&region, mag, w, shortest) {
            out.push(e);
        }
    }
    out
}

/// A region's line (weighted by edge strength), when it's long and thin enough.
fn fit_region(region: &[usize], mag: &[f32], w: usize, shortest: f32) -> Option<Edge> {
    let (mut sw, mut cx, mut cy) = (0.0f64, 0.0f64, 0.0f64);
    for &p in region {
        let m = mag[p] as f64;
        sw += m;
        cx += m * (p % w) as f64;
        cy += m * (p / w) as f64;
    }
    if sw <= 0.0 {
        return None;
    }
    (cx, cy) = (cx / sw, cy / sw);
    let (mut xx, mut xy, mut yy) = (0.0f64, 0.0f64, 0.0f64);
    for &p in region {
        let m = mag[p] as f64;
        let (dx, dy) = ((p % w) as f64 - cx, (p / w) as f64 - cy);
        xx += m * dx * dx;
        xy += m * dx * dy;
        yy += m * dy * dy;
    }
    let phi = 0.5 * (2.0 * xy).atan2(xx - yy);
    let (ux, uy) = (phi.cos(), phi.sin());
    let (mut t0, mut t1, mut s0, mut s1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for &p in region {
        let (dx, dy) = ((p % w) as f64 - cx, (p / w) as f64 - cy);
        let t = dx * ux + dy * uy;
        let s = -dx * uy + dy * ux;
        (t0, t1) = (t0.min(t), t1.max(t));
        (s0, s1) = (s0.min(s), s1.max(s));
    }
    let len = t1 - t0 + 1.0;
    let width = s1 - s0 + 1.0;
    if len < shortest as f64 || width > (len * 0.2).max(3.0) || (region.len() as f64) < 0.5 * len {
        return None;
    }
    // (pixel centres)
    let end = |t: f64| [(cx + ux * t + 0.5) as f32, (cy + uy * t + 0.5) as f32];
    Some(Edge {
        a: end(t0),
        b: end(t1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 1000;
    const H: usize = 700;

    /// White paper with dark lines 3 px wide (soft edged).
    fn draw(lines: &[[f32; 4]]) -> Vec<u8> {
        let mut px = vec![255u8; W * H * 4];
        for &[x0, y0, x1, y1] in lines {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let l2 = (dx * dx + dy * dy).max(1e-6);
            let (lx, hx) = (x0.min(x1).floor() as i32 - 3, x0.max(x1).ceil() as i32 + 3);
            let (ly, hy) = (y0.min(y1).floor() as i32 - 3, y0.max(y1).ceil() as i32 + 3);
            for y in ly.max(0)..hy.min(H as i32) {
                for x in lx.max(0)..hx.min(W as i32) {
                    let (px_, py_) = (x as f32 + 0.5, y as f32 + 0.5);
                    let t = (((px_ - x0) * dx + (py_ - y0) * dy) / l2).clamp(0.0, 1.0);
                    let d = (px_ - (x0 + dx * t)).hypot(py_ - (y0 + dy * t));
                    let cover = (2.0 - d).clamp(0.0, 1.0);
                    let i = (y as usize * W + x as usize) * 4;
                    let v = (px[i] as f32 * (1.0 - cover) + 20.0 * cover) as u8;
                    px[i..i + 3].copy_from_slice(&[v, v, v]);
                }
            }
        }
        px
    }

    /// A line from `p`, `len` long, toward the point `vp`.
    fn toward(p: Pt, vp: Pt, len: f32) -> [f32; 4] {
        let (dx, dy) = (vp[0] - p[0], vp[1] - p[1]);
        let n = dx.hypot(dy);
        [p[0], p[1], p[0] + dx / n * len, p[1] + dy / n * len]
    }

    /// How far, at the canvas's edge, rays to the found point stray from rays to the true
    /// one (pixels), over points spread across the canvas.
    fn stray(found: Pt, truth: Pt) -> f32 {
        let mut worst = 0.0f32;
        for i in 1..5 {
            for j in 1..5 {
                let p = [W as f32 * i as f32 / 5.0, H as f32 * j as f32 / 5.0];
                let (a, b) = (
                    [truth[0] - p[0], truth[1] - p[1]],
                    [found[0] - p[0], found[1] - p[1]],
                );
                let (na, nb) = (a[0].hypot(a[1]), b[0].hypot(b[1]));
                let sin = ((a[0] * b[1] - a[1] * b[0]) / (na * nb)).abs();
                // as far as the ray runs before it leaves the canvas (or reaches the point)
                let ux = a[0] / na;
                let uy = a[1] / na;
                let tx = if ux > 0.0 {
                    (W as f32 - p[0]) / ux
                } else if ux < 0.0 {
                    -p[0] / ux
                } else {
                    f32::MAX
                };
                let ty = if uy > 0.0 {
                    (H as f32 - p[1]) / uy
                } else if uy < 0.0 {
                    -p[1] / uy
                } else {
                    f32::MAX
                };
                worst = worst.max(sin * tx.min(ty).min(na));
            }
        }
        worst
    }

    fn keep() -> Vec<Pt> {
        vec![[1.0, 1.0], [2.0, 2.0], [3.0, 3.0]]
    }

    #[test]
    fn smallest_eigenvector_of_a_diagonal_and_a_turned_matrix() {
        let v = smallest_eigenvector([[3.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0]]);
        assert!((v[1].abs() - 1.0).abs() < 1e-9, "{v:?}");
        // lines through (2, 1): the point is their common null vector
        let ls = [[1.0, 0.0, -2.0], [0.0, 1.0, -1.0], [1.0, -1.0, -1.0]];
        let mut m = [[0.0; 3]; 3];
        for l in ls {
            for (r, row) in m.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell += l[r] * l[c];
                }
            }
        }
        let v = smallest_eigenvector(m);
        assert!(
            (v[0] / v[2] - 2.0).abs() < 1e-6 && (v[1] / v[2] - 1.0).abs() < 1e-6,
            "{v:?}"
        );
    }

    #[test]
    fn straight_lines_are_found_where_they_were_drawn() {
        let px = draw(&[[100.0, 100.0, 600.0, 300.0], [200.0, 600.0, 900.0, 600.0]]);
        let es = edges(&px, W, H);
        // each line has two sides
        assert!(es.len() >= 2 && es.len() <= 8, "{}", es.len());
        let long = es[0];
        assert!(long.length() > 400.0, "{long:?}");
        // the sides lie within a couple of pixels of the drawn lines
        for e in es.iter().take(4) {
            let on_a = |p: Pt| {
                let (dx, dy) = (500.0f32, 200.0f32);
                ((p[0] - 100.0) * dy - (p[1] - 100.0) * dx).abs() / dx.hypot(dy) < 3.0
            };
            let on_b = |p: Pt| (p[1] - 600.0).abs() < 3.0;
            assert!(
                (on_a(e.a) && on_a(e.b)) || (on_b(e.a) && on_b(e.b)),
                "{e:?}"
            );
        }
    }

    #[test]
    fn a_two_point_building_gives_both_points_on_its_horizon() {
        let (l, r) = ([-600.0, 300.0], [1700.0, 300.0]);
        let mut lines = Vec::new();
        for x in [250.0, 430.0, 610.0, 790.0] {
            // the building's verticals: parallel, so no point of their own
            lines.push([x, 90.0, x, 620.0]);
            for y in [110.0, 200.0, 440.0, 600.0] {
                lines.push(toward([x, y], l, 170.0));
                lines.push(toward([x, y], r, 170.0));
            }
        }
        let px = draw(&lines);
        let f = find(&px, W, H, &keep()).expect("found");
        assert_eq!(f.points, 2, "{f:?}");
        assert!(stray(f.vps[0], l) < 4.0, "{f:?} {}", stray(f.vps[0], l));
        assert!(stray(f.vps[1], r) < 4.0, "{f:?} {}", stray(f.vps[1], r));
        // the third point is kept as it was
        assert_eq!(f.vps[2], [3.0, 3.0]);
        assert!(f.edges >= 16, "{f:?}");
    }

    #[test]
    fn a_corridor_gives_one_point() {
        let vp: Pt = [520.0, 330.0];
        let mut lines: Vec<[f32; 4]> = vec![
            // the far wall and the near frame: flat sides, no point
            [380.0, 240.0, 660.0, 240.0],
            [380.0, 420.0, 660.0, 420.0],
            [380.0, 240.0, 380.0, 420.0],
            [660.0, 240.0, 660.0, 420.0],
        ];
        let starts: [Pt; 8] = [
            [60.0, 40.0],
            [940.0, 40.0],
            [60.0, 660.0],
            [940.0, 660.0],
            [60.0, 330.0],
            [940.0, 330.0],
            [300.0, 40.0],
            [740.0, 660.0],
        ];
        for p in starts {
            let d = (vp[0] - p[0]).hypot(vp[1] - p[1]);
            lines.push(toward(p, vp, d * 0.55));
        }
        let px = draw(&lines);
        let f = find(&px, W, H, &keep()).expect("found");
        assert_eq!(f.points, 1, "{f:?}");
        assert!(stray(f.vps[0], vp) < 4.0, "{f:?}");
        assert_eq!(&f.vps[1..], &[[2.0, 2.0], [3.0, 3.0]]);
    }

    #[test]
    fn a_tower_seen_from_above_gives_three_points() {
        let (l, r, d) = ([-500.0, 220.0], [1500.0, 220.0], [500.0, 2400.0]);
        let mut lines = Vec::new();
        for x in [260.0, 440.0, 600.0, 760.0] {
            lines.push(toward([x, 60.0], d, 560.0));
            for y in [120.0, 300.0, 480.0] {
                lines.push(toward([x, y], l, 160.0));
                lines.push(toward([x, y], r, 160.0));
            }
        }
        let px = draw(&lines);
        let f = find(&px, W, H, &keep()).expect("found");
        assert_eq!(f.points, 3, "{f:?}");
        assert!(stray(f.vps[0], l) < 4.0, "{f:?}");
        assert!(stray(f.vps[1], r) < 4.0, "{f:?}");
        assert!(stray(f.vps[2], d) < 4.0, "{f:?}");
    }

    #[test]
    fn nothing_found_on_a_blank_page_or_a_scribble() {
        let clear: Vec<u8> = std::iter::repeat_n(0u8, W * H * 4).collect();
        let white: Vec<u8> = std::iter::repeat_n(255u8, W * H * 4).collect();
        assert_eq!(find(&clear, W, H, &keep()), None);
        assert_eq!(find(&white, W, H, &keep()), None);
        // a few lines going every which way don't make a perspective
        let px = draw(&[[100.0, 100.0, 400.0, 120.0], [600.0, 500.0, 650.0, 200.0]]);
        assert_eq!(find(&px, W, H, &keep()), None);
    }
}
