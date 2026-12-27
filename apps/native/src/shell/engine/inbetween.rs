//! Line-art in-betweens (S8-T02) and their review strip (S8-T05).
//!
//! **Making them.** Between the drawing on show (key A) and the active layer's next drawing
//! (key B), each key's ink is traced into centrelines (`brush::vectorise`), and the strokes
//! of A are matched to those of B (by how close they lie, either way round). A matched pair
//! is blended point by point along its length; a stroke only one key has is carried by a
//! thin-plate spline fitted to the matched strokes (the drawing's own local warp: an arm
//! that turns takes its loose lines with it) and fades in or out. Where each in-between
//! lies between the keys comes from key A's timing chart (S8-T01), or an ease chosen here.
//! They're drawn as **guides** on a layer of their own ("In-betweens (…)"), a drawing on
//! each in-between frame (on ones or twos), faint and blue: one undo step.
//!
//! **Reviewing them** (the strip): each in-between's picture, where it lies (% of the way),
//! and **Accept** (it joins the layer as an in-between drawing, in the keys' ink colour,
//! marked as one), **earlier / later** (re-time: drawn again nearer one key), **Redo** (back
//! to where the chart puts it). **Check with the coach** runs the animation coach on the
//! layer, for the clean-up: arcs, spacing, volume.

#![allow(clippy::needless_range_loop)]

use std::sync::Arc;

use brush::vectorise::{VStroke, vectorise};

use super::Engine;
use super::frames::{self, Mark};
use crate::state::State;

pub const OPEN: &str = "In-betweens…";
pub const CLOSE: &str = "In-betweens: close";
/// "In-betweens: count <n>|twos on|off|ease <id>|make|accept <i>|accept all|later <i>|
/// earlier <i>|redo <i>|go <i>|coach"
pub const PREFIX: &str = "In-betweens: ";
/// (spelt out: practice checks look for them)
pub const MAKE: &str = "In-betweens: make";
pub const ACCEPT: &str = "In-betweens: accept ";

/// The guides' colour.
pub const GUIDE: [f32; 3] = [0.23, 0.51, 0.96];
/// The guide layer's opacity.
pub const GUIDE_OPACITY: f32 = 0.75;
/// Points a stroke is blended by (at most).
const POINTS: usize = 64;
/// Control points a thin-plate spline is fitted to (at most).
const TPS_POINTS: usize = 48;

/// A line: its points (x, y, width), canvas px.
pub type Line = Vec<[f32; 3]>;

/// A centreline as a line.
pub fn line_of(v: &VStroke) -> Line {
    v.iter().map(|p| [p.x, p.y, p.width.max(0.5)]).collect()
}

fn length(l: &Line) -> f32 {
    l.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// A line with `n` points, evenly along its length (a dot: the same point `n` times).
pub fn resample(l: &Line, n: usize) -> Line {
    let n = n.max(2);
    if l.len() < 2 {
        return vec![l.first().copied().unwrap_or([0.0, 0.0, 1.0]); n];
    }
    let total = length(l).max(1e-6);
    let mut out = Vec::with_capacity(n);
    let mut seg = 0usize;
    let mut done = 0.0f32;
    for k in 0..n {
        let want = total * k as f32 / (n - 1) as f32;
        loop {
            let a = l[seg];
            let b = l[(seg + 1).min(l.len() - 1)];
            let d = (b[0] - a[0]).hypot(b[1] - a[1]);
            if done + d >= want || seg + 2 >= l.len() {
                let u = if d > 1e-6 {
                    ((want - done) / d).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                out.push([
                    a[0] + (b[0] - a[0]) * u,
                    a[1] + (b[1] - a[1]) * u,
                    a[2] + (b[2] - a[2]) * u,
                ]);
                break;
            }
            done += d;
            seg += 1;
        }
    }
    out
}

fn mean_gap(a: &Line, b: &Line) -> f32 {
    a.iter()
        .zip(b)
        .map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]))
        .sum::<f32>()
        / a.len().max(1) as f32
}

/// A matched pair of strokes, both with the same number of points, B's turned to run the
/// way A's does.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub a: Line,
    pub b: Line,
}

/// The strokes of two drawings matched: the pairs, and those only A or only B has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Matched {
    pub pairs: Vec<Pair>,
    pub only_a: Vec<Line>,
    pub only_b: Vec<Line>,
}

/// Matches A's strokes to B's: cheapest first (how far apart they lie, point by point,
/// either way round, and how different their lengths are), each used once, none further
/// apart than `reach` px.
pub fn match_strokes(a: &[Line], b: &[Line], reach: f32) -> Matched {
    const PROBE: usize = 16;
    let pa: Vec<Line> = a.iter().map(|l| resample(l, PROBE)).collect();
    let pb: Vec<Line> = b.iter().map(|l| resample(l, PROBE)).collect();
    let mut costs: Vec<(f32, usize, usize, bool)> = Vec::new();
    for (i, x) in pa.iter().enumerate() {
        for (j, y) in pb.iter().enumerate() {
            let fwd = mean_gap(x, y);
            let rev: Line = y.iter().rev().copied().collect();
            let back = mean_gap(x, &rev);
            let (gap, flip) = if back < fwd {
                (back, true)
            } else {
                (fwd, false)
            };
            let cost = gap + 0.25 * (length(&a[i]) - length(&b[j])).abs();
            if gap <= reach {
                costs.push((cost, i, j, flip));
            }
        }
    }
    costs.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)).then(p.2.cmp(&q.2)));
    let (mut used_a, mut used_b) = (vec![false; a.len()], vec![false; b.len()]);
    let mut m = Matched::default();
    for (_, i, j, flip) in costs {
        if used_a[i] || used_b[j] {
            continue;
        }
        used_a[i] = true;
        used_b[j] = true;
        let n = ((length(&a[i]).max(length(&b[j])) / 3.0).ceil() as usize).clamp(8, POINTS);
        let mut lb = b[j].clone();
        if flip {
            lb.reverse();
        }
        m.pairs.push(Pair {
            a: resample(&a[i], n),
            b: resample(&lb, n),
        });
    }
    m.only_a = a
        .iter()
        .zip(&used_a)
        .filter(|(_, u)| !**u)
        .map(|(l, _)| l.clone())
        .collect();
    m.only_b = b
        .iter()
        .zip(&used_b)
        .filter(|(_, u)| !**u)
        .map(|(l, _)| l.clone())
        .collect();
    m
}

/// A thin-plate spline: a smooth warp of the plane through control points (as a sheet of
/// rubber pinned there), here the matched strokes' points from one key to the other.
#[derive(Debug, Clone, PartialEq)]
pub struct Tps {
    pts: Vec<[f64; 2]>,
    /// per control point, x and y
    w: Vec<[f64; 2]>,
    /// the affine part: a0 + a1 x + a2 y, for x and y
    a: [[f64; 2]; 3],
}

fn u_of(r2: f64) -> f64 {
    if r2 <= 1e-12 { 0.0 } else { r2 * r2.ln() * 0.5 }
}

/// Solves `m x = v` (Gaussian elimination, partial pivoting); None when it's singular.
fn solve(mut m: Vec<Vec<f64>>, mut v: Vec<[f64; 2]>) -> Option<Vec<[f64; 2]>> {
    let n = v.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs()))?;
        if m[p][c].abs() < 1e-9 {
            return None;
        }
        m.swap(c, p);
        v.swap(c, p);
        for r in c + 1..n {
            let f = m[r][c] / m[c][c];
            if f == 0.0 {
                continue;
            }
            for k in c..n {
                m[r][k] -= f * m[c][k];
            }
            v[r][0] -= f * v[c][0];
            v[r][1] -= f * v[c][1];
        }
    }
    let mut x = vec![[0.0; 2]; n];
    for r in (0..n).rev() {
        let mut acc = v[r];
        for k in r + 1..n {
            acc[0] -= m[r][k] * x[k][0];
            acc[1] -= m[r][k] * x[k][1];
        }
        x[r] = [acc[0] / m[r][r], acc[1] / m[r][r]];
    }
    Some(x)
}

impl Tps {
    /// The spline taking `src` to `dst` (as many points; at most [`TPS_POINTS`] are used,
    /// spread along them), smoothed by `lambda`. None with fewer than three points.
    pub fn fit(src: &[[f32; 2]], dst: &[[f32; 2]], lambda: f64) -> Option<Tps> {
        let n = src.len().min(dst.len());
        if n < 3 {
            return None;
        }
        let step = n.div_ceil(TPS_POINTS).max(1);
        let pick: Vec<usize> = (0..n).step_by(step).collect();
        let pts: Vec<[f64; 2]> = pick
            .iter()
            .map(|&i| [src[i][0] as f64, src[i][1] as f64])
            .collect();
        let to: Vec<[f64; 2]> = pick
            .iter()
            .map(|&i| [dst[i][0] as f64, dst[i][1] as f64])
            .collect();
        let k = pts.len();
        let size = k + 3;
        let mut m = vec![vec![0.0; size]; size];
        for i in 0..k {
            for j in 0..k {
                let (dx, dy) = (pts[i][0] - pts[j][0], pts[i][1] - pts[j][1]);
                m[i][j] = u_of(dx * dx + dy * dy) + if i == j { lambda } else { 0.0 };
            }
            m[i][k] = 1.0;
            m[i][k + 1] = pts[i][0];
            m[i][k + 2] = pts[i][1];
            m[k][i] = 1.0;
            m[k + 1][i] = pts[i][0];
            m[k + 2][i] = pts[i][1];
        }
        let mut v = to;
        v.extend([[0.0; 2]; 3]);
        let x = solve(m, v)?;
        Some(Tps {
            pts,
            w: x[..k].to_vec(),
            a: [x[k], x[k + 1], x[k + 2]],
        })
    }

    /// Where the spline takes `p`.
    pub fn at(&self, p: [f32; 2]) -> [f32; 2] {
        let (x, y) = (p[0] as f64, p[1] as f64);
        let mut out = [
            self.a[0][0] + self.a[1][0] * x + self.a[2][0] * y,
            self.a[0][1] + self.a[1][1] * x + self.a[2][1] * y,
        ];
        for (c, w) in self.pts.iter().zip(&self.w) {
            let (dx, dy) = (x - c[0], y - c[1]);
            let u = u_of(dx * dx + dy * dy);
            out[0] += w[0] * u;
            out[1] += w[1] * u;
        }
        [out[0] as f32, out[1] as f32]
    }
}

/// Everything an in-between is made from: the matched strokes and the warps each way.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub m: Matched,
    pub ab: Option<Tps>,
    pub ba: Option<Tps>,
}

impl Plan {
    /// From the two keys' strokes, on a `w` × `h` canvas.
    pub fn new(a: &[Line], b: &[Line], (w, h): (u32, u32)) -> Plan {
        // (a fast move crosses much of the frame: only lines further apart than this aren't
        // partners)
        let reach = 0.6 * (w as f32).hypot(h as f32);
        let m = match_strokes(a, b, reach);
        let src: Vec<[f32; 2]> = m
            .pairs
            .iter()
            .flat_map(|p| p.a.iter().map(|q| [q[0], q[1]]))
            .collect();
        let dst: Vec<[f32; 2]> = m
            .pairs
            .iter()
            .flat_map(|p| p.b.iter().map(|q| [q[0], q[1]]))
            .collect();
        Plan {
            ab: Tps::fit(&src, &dst, 1.0),
            ba: Tps::fit(&dst, &src, 1.0),
            m,
        }
    }

    /// The in-between `t` of the way from A (0) to B (1): each line and how opaque.
    pub fn between(&self, t: f32) -> Vec<(Line, f32)> {
        let t = t.clamp(0.0, 1.0);
        let mut out: Vec<(Line, f32)> = self
            .m
            .pairs
            .iter()
            .map(|p| {
                let l =
                    p.a.iter()
                        .zip(&p.b)
                        .map(|(a, b)| {
                            [
                                a[0] + (b[0] - a[0]) * t,
                                a[1] + (b[1] - a[1]) * t,
                                a[2] + (b[2] - a[2]) * t,
                            ]
                        })
                        .collect();
                (l, 1.0)
            })
            .collect();
        // (a line only one key has: carried by the warp part of the way, fading)
        let carry = |l: &Line, tps: &Option<Tps>, k: f32| -> Line {
            l.iter()
                .map(|p| match tps {
                    Some(s) => {
                        let q = s.at([p[0], p[1]]);
                        [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k, p[2]]
                    }
                    None => *p,
                })
                .collect()
        };
        for l in &self.m.only_a {
            out.push((carry(l, &self.ab, t), 1.0 - t));
        }
        for l in &self.m.only_b {
            out.push((carry(l, &self.ba, 1.0 - t), t));
        }
        out
    }
}

/// Lays colour `c` at coverage `a` (0–1) over pixel (x, y), straight alpha.
fn over(px: &mut [u8], (w, h): (u32, u32), x: i32, y: i32, c: [f32; 3], a: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || a <= 0.002 {
        return;
    }
    let o = ((y as u32 * w + x as u32) * 4) as usize;
    // (the strongest coverage wins: overlapping pieces of one line don't darken)
    let na = a.max(px[o + 3] as f32 / 255.0);
    for k in 0..3 {
        px[o + k] = (c[k] * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    px[o + 3] = (na * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// Lines drawn (as round-capped pieces, each point's width) on a clear `w` × `h` picture.
pub fn draw(lines: &[(Line, f32)], (w, h): (u32, u32), c: [f32; 3]) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    for (l, alpha) in lines {
        if *alpha <= 0.01 || l.is_empty() {
            continue;
        }
        let pieces: Vec<([f32; 3], [f32; 3])> = if l.len() == 1 {
            vec![(l[0], l[0])]
        } else {
            l.windows(2).map(|p| (p[0], p[1])).collect()
        };
        for (a, b) in pieces {
            let r = (a[2].max(b[2]) / 2.0).max(0.6);
            let (x0, x1) = (a[0].min(b[0]) - r - 1.0, a[0].max(b[0]) + r + 1.0);
            let (y0, y1) = (a[1].min(b[1]) - r - 1.0, a[1].max(b[1]) + r + 1.0);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = (dx * dx + dy * dy).max(1e-6);
            for y in y0.floor() as i32..=y1.ceil() as i32 {
                for x in x0.floor() as i32..=x1.ceil() as i32 {
                    let (qx, qy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let u = (((qx - a[0]) * dx + (qy - a[1]) * dy) / l2).clamp(0.0, 1.0);
                    let r = ((a[2] + (b[2] - a[2]) * u) / 2.0).max(0.6);
                    let d = (qx - (a[0] + dx * u)).hypot(qy - (a[1] + dy * u));
                    over(
                        &mut px,
                        (w, h),
                        x,
                        y,
                        c,
                        alpha * (r + 0.5 - d).clamp(0.0, 1.0),
                    );
                }
            }
        }
    }
    px
}

/// The strokes of a drawing's ink (straight RGBA8).
pub fn strokes_of(rgba: &[u8], (w, h): (u32, u32)) -> Vec<Line> {
    let alpha: Vec<u8> = rgba.chunks(4).map(|p| p[3]).collect();
    vectorise(&alpha, w as usize, h as usize, 96)
        .iter()
        .filter(|v| !v.is_empty())
        .map(line_of)
        .collect()
}

/// The average colour of a drawing's ink (0–1; black when it has none).
pub fn ink_colour(rgba: &[u8]) -> [f32; 3] {
    let mut sum = [0.0f64; 3];
    let mut n = 0.0f64;
    for p in rgba.chunks(4) {
        if p[3] > 128 {
            for k in 0..3 {
                sum[k] += p[k] as f64;
            }
            n += 1.0;
        }
    }
    if n == 0.0 {
        return [0.0; 3];
    }
    sum.map(|v| (v / n / 255.0) as f32)
}

/// One in-between on the strip.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// its frame (of the cut), and how far from A to B it is
    pub frame: u32,
    pub t: f32,
    /// where the chart puts it (Redo goes back to it)
    pub chart_t: f32,
    /// its guide drawing
    pub drawing: u32,
    /// it's joined the layer
    pub accepted: bool,
    /// a small picture of it for the strip: its size and pixels
    pub thumb: Option<(u32, u32, Arc<Vec<u8>>)>,
}

/// The In-betweens card ([`State::inbetween`]).
#[derive(Debug, Clone, PartialEq)]
pub struct InbetweenUi {
    /// the layer, its keys (first frame, drawing) and the guide layer (0: not made yet)
    pub layer: u32,
    pub a: (u32, u32),
    pub b: (u32, u32),
    pub guides: u32,
    /// how many in-betweens (on ones: every frame between the keys), on twos, the ease
    /// (`spacing::PRESETS`' ids, or "chart": key A's own chart)
    pub twos: bool,
    pub ease: String,
    pub plan: Option<Arc<Plan>>,
    pub ink: [f32; 3],
    pub items: Vec<Item>,
    /// a vector layer: its in-betweens stay guides (its drawings are kept as strokes)
    pub lines: bool,
    pub note: String,
    /// in-betweens made and accepted, and coach checks run (for the practice lessons)
    pub made: u32,
    pub accepted: u32,
}

/// The size of the strip's pictures (longest side).
pub const THUMB: u32 = 96;

/// The keys around the frame on show on the active layer: the drawing on show (A) and the
/// next one (B), each (first frame, drawing).
pub fn keys_here(s: &State) -> Option<((u32, u32), (u32, u32))> {
    let t = s.sheet.tracks.get(s.active_layer)?;
    let spans = t.spans();
    let i = spans
        .iter()
        .rposition(|(at, c)| *at <= s.frame && c.drawing != 0)?;
    let a = (spans[i].0, spans[i].1.drawing);
    let b = spans[i + 1..]
        .iter()
        .find(|(_, c)| c.drawing != 0 && c.drawing != a.1)
        .map(|(at, c)| (*at, c.drawing))?;
    Some((a, b))
}

/// The frames the in-betweens go on between frames `a` and `b` (on ones or twos), and how
/// far along each lies (key A's chart, or the ease).
pub fn frames_between(s: &State, a: (u32, u32), b: u32, twos: bool, ease: &str) -> Vec<(u32, f32)> {
    let n = b.saturating_sub(a.0);
    if n < 2 {
        return Vec::new();
    }
    let ticks = match (ease, s.sheet.charts.get(&a.1)) {
        ("chart", Some(c)) => super::spacing::refit(c, n),
        _ => super::spacing::preset(if ease == "chart" { "even" } else { ease }, n),
    };
    let step = if twos { 2 } else { 1 };
    (1..n)
        .step_by(step)
        .filter_map(|i| Some((a.0 + i, *ticks.get((i - 1) as usize)?)))
        .collect()
}

/// Opens the card on the keys around the frame on show.
pub fn open(e: &mut Engine, s: &mut State) {
    frames::sync(e, s);
    let layer = s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer);
    let lines = e
        .painter
        .layers()
        .iter()
        .any(|l| l.id == layer && l.props.lines);
    let (a, b, note) = match keys_here(s) {
        Some((a, b)) => (
            a,
            b,
            format!(
                "From the drawing on frame {} to the next, on frame {}.",
                a.0 + 1,
                b.0 + 1
            ),
        ),
        None => (
            (0, 0),
            (0, 0),
            "Show a key drawing that has another drawing after it on this layer.".into(),
        ),
    };
    let has_chart = s.sheet.charts.contains_key(&a.1);
    s.inbetween = Some(InbetweenUi {
        layer,
        a,
        b,
        guides: 0,
        twos: false,
        ease: if has_chart { "chart" } else { "inout" }.into(),
        plan: None,
        ink: [0.0; 3],
        items: Vec::new(),
        lines,
        note,
        made: 0,
        accepted: 0,
    });
}

fn thumb(px: &[u8], (w, h): (u32, u32)) -> (u32, u32, Arc<Vec<u8>>) {
    let k = (THUMB as f32 / w.max(h) as f32).min(1.0);
    let (tw, th) = (
        ((w as f32 * k).round() as u32).max(1),
        ((h as f32 * k).round() as u32).max(1),
    );
    let mut out = vec![255u8; (tw * th * 4) as usize];
    for y in 0..th {
        for x in 0..tw {
            // (the darkest ink in the pixels it covers, over white: thin lines stay)
            let (sx0, sy0) = ((x as f32 / k) as u32, (y as f32 / k) as u32);
            let (sx1, sy1) = (
                (((x + 1) as f32 / k) as u32).min(w),
                (((y + 1) as f32 / k) as u32).min(h),
            );
            let mut best = [255u8; 3];
            let mut most = 0u8;
            for sy in sy0..sy1.max(sy0 + 1).min(h) {
                for sx in sx0..sx1.max(sx0 + 1).min(w) {
                    let i = ((sy * w + sx) * 4) as usize;
                    if px[i + 3] > most {
                        most = px[i + 3];
                        best = [px[i], px[i + 1], px[i + 2]];
                    }
                }
            }
            let o = ((y * tw + x) * 4) as usize;
            for c in 0..3 {
                out[o + c] =
                    ((best[c] as u32 * most as u32 + 255 * (255 - most as u32)) / 255) as u8;
            }
        }
    }
    (tw, th, Arc::new(out))
}

/// Draws in-between `i` again (its guide drawing) at its place. Not an undo step of its own
/// (it joins the step it's part of).
fn redraw(e: &mut Engine, s: &mut State, i: usize) -> bool {
    let Some(ui) = s.inbetween.clone() else {
        return false;
    };
    let (Some(plan), Some(item)) = (ui.plan.as_ref(), ui.items.get(i)) else {
        return false;
    };
    let size = (e.painter.width(), e.painter.height());
    let px = draw(&plan.between(item.t), size, GUIDE);
    frames::load_drawings(e, &[item.drawing]);
    e.painter.show_drawings(&[ui.guides, item.drawing]);
    let done = e.painter.replace_layer_rgba(ui.guides, &px, true);
    if let Some(u) = s.inbetween.as_mut() {
        u.items[i].thumb = Some(thumb(&px, size));
    }
    done
}

/// Makes the in-betweens as guides on a new layer above the keys' layer. One undo step. How
/// many.
pub fn make(e: &mut Engine, s: &mut State) -> usize {
    let Some(ui) = s.inbetween.clone() else {
        return 0;
    };
    if ui.a.1 == 0 || ui.b.1 == 0 {
        return 0;
    }
    frames::catch_up(e, s);
    let size = (e.painter.width(), e.painter.height());
    let (ra, rb) = (e.drawing_rgba(ui.a.1), e.drawing_rgba(ui.b.1));
    let (la, lb) = (strokes_of(&ra, size), strokes_of(&rb, size));
    if la.is_empty() || lb.is_empty() {
        if let Some(u) = s.inbetween.as_mut() {
            u.note = "Both keys need lines to in-between.".into();
        }
        return 0;
    }
    let plan = Arc::new(Plan::new(&la, &lb, size));
    let places = frames_between(s, ui.a, ui.b.0, ui.twos, &ui.ease);
    if places.is_empty() {
        if let Some(u) = s.inbetween.as_mut() {
            u.note = "The keys are next to each other: hold the first longer to make room.".into();
        }
        return 0;
    }
    // the guide layer: above the keys' layer, faint
    super::tools::colour::activate(e, s, ui.layer);
    let name = format!(
        "In-betweens ({})",
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == ui.layer)
            .map_or("lines".to_string(), |l| l.props.name.clone())
    );
    super::tools::new_named_layer(e, s, &name);
    let guides = e.painter.active_layer();
    if guides == ui.layer {
        return 0;
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == guides) {
        let mut p = l.props.clone();
        p.opacity = GUIDE_OPACITY;
        e.painter.set_layer_props(guides, p, false);
    }
    frames::sync(e, s);
    let Some(ti) = s.sheet.tracks.iter().position(|t| t.layer == guides) else {
        return 0;
    };
    s.sheet.tracks[ti].kind = 'C';
    s.sheet.tracks[ti].cels.clear();
    let mut spelt = s.sheet.tracks[ti].spell(ui.b.0);
    let mut items = Vec::new();
    for (k, &(f, t)) in places.iter().enumerate() {
        let d = e.painter.new_drawing();
        // (held to the next in-between, or to key B)
        let until = places.get(k + 1).map_or(ui.b.0, |p| p.0);
        for x in f..until {
            spelt[x as usize] = (d, Mark::InBetween);
        }
        items.push(Item {
            frame: f,
            t,
            chart_t: t,
            drawing: d,
            accepted: false,
            thumb: None,
        });
    }
    s.sheet.tracks[ti].unspell(&spelt);
    if let Some(u) = s.inbetween.as_mut() {
        u.guides = guides;
        u.plan = Some(plan);
        u.ink = ink_colour(&ra);
        u.items = items;
    }
    let n = places.len();
    for i in 0..n {
        if redraw(e, s, i) {
            e.painter.join_last_edits();
        }
    }
    // (the new layer and its drawings: one step)
    e.frames.undo.join = true;
    // (the keys' layer picked again: drawing goes on there, over the guides)
    super::tools::colour::activate(e, s, ui.layer);
    frames::sync(e, s);
    frames::show(e, s);
    s.project.unsaved = true;
    if let Some(u) = s.inbetween.as_mut() {
        u.made += 1;
        let m = u.plan.as_ref().map_or(0, |p| p.m.pairs.len());
        u.note = format!(
            "{n} in-between{} as guides ({m} lines matched). Accept each, or move it nearer a key.",
            if n == 1 { "" } else { "s" }
        );
    }
    n
}

/// Accepts in-between `i`: it joins the keys' layer as an in-between drawing on its frames,
/// in the keys' ink. One undo step.
fn accept(e: &mut Engine, s: &mut State, i: usize) -> bool {
    let Some(ui) = s.inbetween.clone() else {
        return false;
    };
    if ui.lines {
        if let Some(u) = s.inbetween.as_mut() {
            u.note = "A vector layer keeps its drawings as strokes: ink over the guide to make this in-between.".into();
        }
        return false;
    }
    let (Some(plan), Some(item)) = (ui.plan.as_ref(), ui.items.get(i)) else {
        return false;
    };
    if item.accepted {
        return false;
    }
    let Some(ti) = s.sheet.tracks.iter().position(|t| t.layer == ui.layer) else {
        return false;
    };
    let size = (e.painter.width(), e.painter.height());
    let px = draw(&plan.between(item.t), size, ui.ink);
    // its frames: to the next in-between (or the next drawing already there)
    let next = ui
        .items
        .iter()
        .map(|x| x.frame)
        .filter(|f| *f > item.frame)
        .min()
        .unwrap_or(ui.b.0)
        .min(ui.b.0);
    let mut spelt = s.sheet.tracks[ti].spell(ui.b.0.max(s.frames));
    let d = e.painter.new_drawing();
    for x in item.frame..next {
        // (only over key A's hold: drawings put there by hand stay)
        if spelt.get(x as usize).is_some_and(|c| c.0 == ui.a.1) {
            spelt[x as usize] = (d, Mark::InBetween);
        }
    }
    s.sheet.tracks[ti].unspell(&spelt);
    frames::load_drawings(e, &[d]);
    e.painter.show_drawings(&[ui.layer, d]);
    e.painter.replace_layer_rgba(ui.layer, &px, true);
    e.frames.undo.join = true;
    frames::sync(e, s);
    frames::show(e, s);
    s.project.unsaved = true;
    if let Some(u) = s.inbetween.as_mut() {
        u.items[i].accepted = true;
        u.accepted += 1;
    }
    true
}

pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    if name == CLOSE {
        s.inbetween = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.inbetween.is_none() {
        open(e, s);
    }
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.trim();
    let idx = |arg: &str| arg.parse::<usize>().ok();
    match word {
        "make" => {
            make(e, s);
        }
        "twos" => {
            if let Some(u) = s.inbetween.as_mut() {
                u.twos = arg == "on";
            }
        }
        "ease" => {
            if let Some(u) = s.inbetween.as_mut()
                && (arg == "chart" || super::spacing::PRESETS.iter().any(|p| p.0 == arg))
            {
                u.ease = arg.to_string();
            }
        }
        "accept" if arg == "all" => {
            let n = s.inbetween.as_ref().map_or(0, |u| u.items.len());
            let depth = e.painter.undo_depth();
            let mut any = false;
            for i in 0..n {
                any |= accept(e, s, i);
            }
            // (all of them: one step)
            if any {
                while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
            }
        }
        "accept" => {
            if let Some(i) = idx(arg) {
                accept(e, s, i);
            }
        }
        "later" | "earlier" | "redo" => {
            let Some(i) = idx(arg) else {
                return true;
            };
            let Some(u) = s.inbetween.as_mut() else {
                return true;
            };
            let Some(it) = u.items.get_mut(i) else {
                return true;
            };
            if it.accepted {
                u.note = "That one's been accepted: undo to change it.".into();
                return true;
            }
            it.t = match word {
                "later" => (it.t + 0.05).min(1.0),
                "earlier" => (it.t - 0.05).max(0.0),
                _ => it.chart_t,
            };
            if redraw(e, s, i) {
                frames::sync(e, s);
                frames::show(e, s);
            }
        }
        "go" => {
            if let Some(f) =
                idx(arg).and_then(|i| s.inbetween.as_ref()?.items.get(i).map(|x| x.frame))
            {
                s.frame = f.min(s.frames.saturating_sub(1));
                frames::derive(s);
            }
        }
        // the clean-up: the animation coach on the keys' layer
        "coach" => {
            if let Some(layer) = s.inbetween.as_ref().map(|u| u.layer) {
                super::tools::colour::activate(e, s, layer);
                super::coach::run(e, s);
            }
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;
    use std::time::Instant;

    fn hline(y: f32, x0: f32, x1: f32) -> Line {
        (0..=10)
            .map(|k| [x0 + (x1 - x0) * k as f32 / 10.0, y, 3.0])
            .collect()
    }

    #[test]
    fn lines_resample_evenly_and_match_either_way_round() {
        let l = vec![[0.0, 0.0, 2.0], [10.0, 0.0, 2.0], [10.0, 10.0, 4.0]];
        let r = resample(&l, 5);
        assert_eq!(r.len(), 5);
        assert!(
            (r[2][0] - 10.0).abs() < 1e-3 && r[2][1].abs() < 1e-3,
            "{r:?}"
        );
        assert!((r[4][2] - 4.0).abs() < 1e-3);
        // A: two lines; B: the same lines moved down, listed the other way, one reversed
        let a = vec![hline(10.0, 0.0, 100.0), hline(50.0, 0.0, 100.0)];
        let mut b0 = hline(70.0, 0.0, 100.0);
        b0.reverse();
        let b = vec![b0, hline(30.0, 0.0, 100.0), hline(150.0, 300.0, 310.0)];
        let m = match_strokes(&a, &b, 100.0);
        assert_eq!(m.pairs.len(), 2);
        assert_eq!(m.only_b.len(), 1, "the short far line has no partner");
        for p in &m.pairs {
            // each runs the same way as its partner, 20 px below it
            assert!((p.b[0][1] - p.a[0][1] - 20.0).abs() < 1e-3, "{p:?}");
            assert!(p.b[0][0] < 1.0);
        }
    }

    #[test]
    fn a_thin_plate_spline_goes_through_its_points_and_moves_what_lies_between() {
        let src: Vec<[f32; 2]> = (0..12)
            .map(|k| [(k % 4) as f32 * 30.0, (k / 4) as f32 * 30.0])
            .collect();
        // turned a little and shifted
        let dst: Vec<[f32; 2]> = src
            .iter()
            .map(|p| [p[0] + 0.2 * p[1] + 5.0, p[1] + 3.0])
            .collect();
        let t = Tps::fit(&src, &dst, 0.0).unwrap();
        for (p, q) in src.iter().zip(&dst) {
            let r = t.at(*p);
            assert!((r[0] - q[0]).abs() < 0.05 && (r[1] - q[1]).abs() < 0.05);
        }
        let mid = t.at([45.0, 45.0]);
        assert!((mid[0] - (45.0 + 9.0 + 5.0)).abs() < 0.5, "{mid:?}");
        assert!(Tps::fit(&src[..2], &dst[..2], 0.0).is_none());
    }

    #[test]
    fn an_in_between_lies_where_its_place_says_and_lone_lines_fade() {
        let a = vec![hline(20.0, 10.0, 110.0), hline(60.0, 10.0, 110.0)];
        let b = vec![
            hline(40.0, 10.0, 110.0),
            hline(80.0, 10.0, 110.0),
            hline(120.0, 10.0, 30.0),
        ];
        let plan = Plan::new(&a, &b, (200, 200));
        let mid = plan.between(0.5);
        let ys: Vec<f32> = mid
            .iter()
            .filter(|(_, o)| *o == 1.0)
            .map(|(l, _)| l[0][1])
            .collect();
        assert!(
            ys.iter().any(|y| (y - 30.0).abs() < 0.5) && ys.iter().any(|y| (y - 70.0).abs() < 0.5),
            "{ys:?}"
        );
        let lone: Vec<f32> = mid
            .iter()
            .filter(|(_, o)| *o < 1.0)
            .map(|(_, o)| *o)
            .collect();
        assert_eq!(lone, vec![0.5]);
        // drawn: ink where the lines are, none elsewhere
        let px = draw(&mid, (200, 200), [0.0; 3]);
        assert!(px[((30 * 200 + 60) * 4 + 3) as usize] > 200);
        assert_eq!(px[((150 * 200 + 150) * 4 + 3) as usize], 0);
    }

    /// A ball drawn as a ring on the active layer at (cx, cy) (straight RGBA).
    fn ring(e: &mut Engine, cx: f32, cy: f32) {
        let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let d = (x - cx).hypot(y - cy);
                if (d - 20.0).abs() < 2.0 {
                    [20, 20, 30, 255]
                } else {
                    [0; 4]
                }
            })
            .collect();
        let id = e.painter.active_layer();
        assert!(e.painter.replace_layer_rgba(id, &rgba, true));
    }

    /// Done when: between two inked keys the in-betweens come out as guides on their own
    /// layer, one undo step, timed by the chart; each can be accepted onto the layer, moved
    /// nearer a key, or put back; and the coach checks the result.
    #[test]
    fn in_betweens_are_made_as_guides_reviewed_and_accepted() {
        let mut e = Engine::new(240, 120);
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Animate;
        e.tick(&mut s, Instant::now());
        // the demo's first layer: drawing 1 on frames 1–6, drawing 2 from frame 7; a ring on
        // each, the second further right
        let layer = e.painter.active_layer();
        ring(&mut e, 40.0, 60.0);
        e.tick(&mut s, Instant::now());
        e.apply(&mut s, &Action::GoToFrame(6));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.active_layer(), layer);
        ring(&mut e, 180.0, 60.0);
        e.tick(&mut s, Instant::now());
        e.apply(&mut s, &Action::GoToFrame(0));
        e.tick(&mut s, Instant::now());
        let (a, b) = keys_here(&s).expect("two keys");
        assert!(b.0 > a.0 + 1);
        assert!(apply(&mut e, &mut s, OPEN));
        assert!(apply(&mut e, &mut s, "In-betweens: ease even"));
        let depth = e.painter.undo_depth();
        let layers = e.painter.layers().len();
        assert!(apply(&mut e, &mut s, MAKE));
        let ui = s.inbetween.clone().unwrap();
        assert_eq!(e.painter.layers().len(), layers + 1, "a guide layer");
        assert_eq!(ui.items.len() as u32, b.0 - a.0 - 1, "on ones");
        assert!(
            !ui.plan.as_ref().unwrap().m.pairs.is_empty(),
            "the rings matched"
        );
        // the middle one lies half way: its ink near x = 110
        let mid = &ui.items[ui.items.len() / 2];
        let gpx = e.drawing_rgba(mid.drawing);
        let w = 240usize;
        let ink_x: Vec<usize> = (0..w).filter(|x| gpx[(60 * w + x) * 4 + 3] > 100).collect();
        let cx = (ink_x.first().unwrap() + ink_x.last().unwrap()) as f32 / 2.0;
        let want = 40.0 + 140.0 * mid.t;
        assert!((cx - want).abs() < 6.0, "{cx} vs {want}");
        assert!(mid.thumb.is_some());
        // one step: undo takes the layer and its drawings away
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers);
        assert_eq!(e.painter.undo_depth(), depth);
        e.apply(&mut s, &Action::Redo);
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers + 1);
        // re-timed: later, then back to the chart's place
        let t0 = s.inbetween.as_ref().unwrap().items[0].t;
        assert!(apply(&mut e, &mut s, "In-betweens: later 0"));
        assert!((s.inbetween.as_ref().unwrap().items[0].t - (t0 + 0.05)).abs() < 1e-4);
        assert!(apply(&mut e, &mut s, "In-betweens: redo 0"));
        assert_eq!(s.inbetween.as_ref().unwrap().items[0].t, t0);
        // accepted: an in-between drawing of the layer on its frame
        let f0 = s.inbetween.as_ref().unwrap().items[0].frame;
        assert!(apply(&mut e, &mut s, &format!("{ACCEPT}0")));
        let tr = s.sheet.tracks.iter().find(|t| t.layer == layer).unwrap();
        let (ci, _) = tr.at(f0).unwrap();
        assert_ne!(tr.cels[ci].drawing, a.1);
        assert_eq!(tr.cels[ci].mark, Mark::InBetween);
        assert!(s.inbetween.as_ref().unwrap().items[0].accepted);
        // the coach looks at the layer
        assert!(apply(&mut e, &mut s, "In-betweens: coach"));
        assert!(s.coach.open);
    }
}
