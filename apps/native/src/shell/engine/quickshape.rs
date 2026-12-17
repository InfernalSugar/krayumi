//! QuickShape (as in Procreate): hold still at the end of a stroke and it becomes the clean
//! shape it was trying to be: a line, polyline, arc, curve, triangle, quadrilateral,
//! rectangle, polygon, star or ellipse (the circle and the square are their perfect forms,
//! picked with Shift or on the bar).
//!
//! An open stroke is a line when it's straight, an arc of the ellipse nearest its points when
//! it bends evenly (or that ellipse, left open where the stroke stopped, when it went half way
//! round or more), and straight pieces or a smooth curve when it has corners or bends more
//! than once. A closed one is the ellipse nearest it, unless a polygon through its corners
//! fits clearly better. A flick as the pen lifts is left off first.
//!
//! The fitting (the direct ellipse fit, the arc a stroke swept, closed strokes' corners, the
//! rectangle along them, the hook at a stroke's end, the open-stroke decision) is ported from
//! ProCraft (github.com/bearcraft-studios/procraft, `crates/engine/src/quickshape.rs`),
//! Copyright (c) 2026 ArtCraft Team and the ProCraft contributors, MIT OR Apache-2.0; see
//! `apps/native/licences/third-party.txt`.

use std::f32::consts::{PI, TAU};

pub type Pt = (f32, f32);

/// What a stroke snapped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Line,
    Polyline,
    /// an open stroke bending more than once, smoothly: a smooth curve through its bends
    Curve,
    /// a stretch of an ellipse (less than a whole turn), bending evenly end to end
    Arc,
    Triangle,
    /// four corners, not at right angles
    Quad,
    Rectangle,
    /// five or more straight sides (a pentagon, hexagon…), or a star (points in and out)
    Polygon,
    Circle,
    Ellipse,
}

impl Kind {
    /// Its name on the Edit shape bar.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Line => "Line",
            Kind::Polyline => "Corners",
            Kind::Curve => "Curve",
            Kind::Arc => "Arc",
            Kind::Triangle => "Triangle",
            Kind::Quad => "Quad",
            Kind::Rectangle => "Rectangle",
            Kind::Polygon => "Polygon",
            Kind::Circle => "Circle",
            Kind::Ellipse => "Ellipse",
        }
    }
    /// The bar's action for it ("Shape: as quad"…).
    pub fn action(self) -> &'static str {
        match self {
            Kind::Line => "Shape: as line",
            Kind::Polyline => "Shape: as corners",
            Kind::Curve => "Shape: as curve",
            Kind::Arc => "Shape: as arc",
            Kind::Triangle => "Shape: as triangle",
            Kind::Quad => "Shape: as quad",
            Kind::Rectangle => "Shape: as rectangle",
            Kind::Polygon => "Shape: as polygon",
            Kind::Circle => "Shape: as circle",
            Kind::Ellipse => "Shape: as ellipse",
        }
    }
    pub fn from_word(w: &str) -> Option<Kind> {
        [
            Kind::Line,
            Kind::Polyline,
            Kind::Curve,
            Kind::Arc,
            Kind::Triangle,
            Kind::Quad,
            Kind::Rectangle,
            Kind::Polygon,
            Kind::Circle,
            Kind::Ellipse,
        ]
        .into_iter()
        .find(|k| k.action()[10..] == *w)
    }
}

/// What kind an editable shape is.
pub fn kind_of(s: &EditShape) -> Kind {
    match s {
        EditShape::Ellipse { circle: true, .. } if s.is_whole() => Kind::Circle,
        EditShape::Ellipse { .. } if s.is_whole() => Kind::Ellipse,
        EditShape::Ellipse { .. } => Kind::Arc,
        EditShape::Curve { .. } => Kind::Curve,
        EditShape::Poly {
            pts,
            closed,
            smooth,
            rect,
            ..
        } => match (*closed, pts.len()) {
            (false, 2) => Kind::Line,
            (false, _) if *smooth => Kind::Curve,
            (false, _) => Kind::Polyline,
            (true, 3) => Kind::Triangle,
            (true, 4) if *rect => Kind::Rectangle,
            (true, 4) => Kind::Quad,
            _ => Kind::Polygon,
        },
    }
}

/// The clean shape: its kind, the path it's drawn along (from where the stroke began; closed
/// shapes end where they start) and its editable form.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub points: Vec<Pt>,
    pub edit: EditShape,
}

impl Shape {
    fn of(kind: Kind, edit: EditShape) -> Shape {
        Shape {
            kind,
            points: shape_path(&edit),
            edit,
        }
    }
}

/// How straight a stroke must be (its widest gap from the chord, as a share of the chord) to
/// be a line.
const STRAIGHT: f32 = 0.06;
/// A stroke whose ends are this close (a share of its length) is closed.
const CLOSED: f32 = 0.18;
/// An open stroke that goes at least this far round the ellipse it fits (a share of a whole
/// turn) is that ellipse, left open where it stopped; less far, an arc of it.
const ROUND_COVERS: f32 = 0.5;
/// Simplifying a stroke into corners keeps points this far off (a share of its size).
const CORNER_TOLERANCE: f32 = 0.08;
/// The action that snaps the last stroke to its shape after the fact (no hold).
pub const SNAP_LAST: &str = "Snap the last stroke to a shape";
/// A snapped shape picked again with the Brush: its Edit shape bar back (the practice
/// task waits for it).
pub const REOPENED: &str = "Edit shape bar opened again";
/// How far a hook at a stroke's end is looked for, at most: screen pixels.
pub const END_HOOK_PX: f32 = 30.0;

// ---- small geometry on (x, y) ----

fn dist(a: Pt, b: Pt) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn sub(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}
fn add(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}
fn mul(a: Pt, k: f32) -> Pt {
    (a.0 * k, a.1 * k)
}
fn dot(a: Pt, b: Pt) -> f32 {
    a.0 * b.0 + a.1 * b.1
}
fn cross(a: Pt, b: Pt) -> f32 {
    a.0 * b.1 - a.1 * b.0
}
fn len(a: Pt) -> f32 {
    a.0.hypot(a.1)
}
fn lerp(a: Pt, b: Pt, t: f32) -> Pt {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 1e-9 {
        (a.0 / l, a.1 / l)
    } else {
        (0.0, 0.0)
    }
}
fn finite(a: Pt) -> bool {
    a.0.is_finite() && a.1.is_finite()
}

/// Distance from `p` to the segment `a`–`b`.
fn seg_dist(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// Ramer–Douglas–Peucker: the corners that keep the path within `eps`, ends included.
pub fn simplify(pts: &[Pt], eps: f32) -> Vec<Pt> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (mut far, mut idx) = (0.0, 0);
    let last = pts[pts.len() - 1];
    for (i, p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
        let d = seg_dist(*p, pts[0], last);
        if d > far {
            (far, idx) = (d, i);
        }
    }
    if far <= eps {
        return vec![pts[0], last];
    }
    let mut a = simplify(&pts[..=idx], eps);
    a.pop();
    a.extend(simplify(&pts[idx..], eps));
    a
}

/// Points at equal spacing along a path.
pub fn resample(pts: &[Pt], step: f32) -> Vec<Pt> {
    let Some(&first) = pts.first() else {
        return Vec::new();
    };
    let mut out = vec![first];
    let mut carry = 0.0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = dist(a, b);
        let mut d = step - carry;
        while d <= len {
            let t = d / len;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            d += step;
        }
        carry = len - (d - step);
    }
    let last = pts[pts.len() - 1];
    if out.last().is_some_and(|&end| dist(end, last) > 0.5) {
        out.push(last);
    }
    out
}

fn path_length(pts: &[Pt]) -> f32 {
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

fn bounds(pts: &[Pt]) -> (Pt, Pt) {
    pts.iter().fold(
        ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    )
}

/// The stroke's box, across.
fn size(pts: &[Pt]) -> f32 {
    let (lo, hi) = bounds(pts);
    dist(lo, hi).max(1.0)
}

fn centroid(pts: &[Pt]) -> Pt {
    let n = pts.len().max(1) as f32;
    let s = pts.iter().fold((0.0, 0.0), |a, p| add(a, *p));
    (s.0 / n, s.1 / n)
}

/// How far the points of `raw` are from the path `path`, on average.
fn mean_dist(raw: &[Pt], path: &[Pt]) -> f32 {
    raw.iter()
        .map(|p| {
            path.windows(2)
                .map(|w| seg_dist(*p, w[0], w[1]))
                .fold(f32::MAX, f32::min)
        })
        .sum::<f32>()
        / raw.len().max(1) as f32
}

/// How far the stroke strays from an outline, on average, as a share of the stroke's size.
fn outline_error(outline: &[Pt], pts: &[Pt]) -> f32 {
    mean_dist(pts, outline) / size(pts)
}

// ---- the hook at a stroke's end ----

/// `stroke` as a shape is fitted to, without a hook at its end: over its last stretch, from
/// the last point farther than `reach` from its end, the line should only come closer to that
/// end; where it first turns away again (a flick as the pen lifts), the rest is left off.
pub fn without_end_hook(stroke: &[Pt], reach: f32) -> &[Pt] {
    let n = stroke.len();
    let Some(&end) = stroke.last() else {
        return stroke;
    };
    if n < 4 || !reach.is_finite() {
        return stroke;
    }
    let away = |i: usize| stroke.get(i).map_or(0.0, |p| dist(*p, end));
    // the last point out of reach (at least the third)
    let from = (3..n).rev().find(|&i| away(i) > reach).unwrap_or(2);
    let mut before = away(from);
    for (i, p) in stroke.iter().enumerate().skip(from + 1) {
        let now = dist(*p, end);
        if now > before {
            return stroke.get(..i).unwrap_or(stroke);
        }
        before = now;
    }
    stroke
}

/// How near its end a stroke's hook is looked for: a quarter of the stroke's box across, and
/// no more than `most` (document pixels).
pub fn end_hook_reach(stroke: &[Pt], most: f32) -> f32 {
    let (lo, hi) = bounds(stroke);
    (dist(lo, hi) / 4.0).min(most)
}

// ---- the ellipse nearest a stroke ----

/// An ellipse: its centre and two conjugate half-axes, which trace it as `a cos t + b sin t`.
#[derive(Debug, Clone, Copy)]
struct Oval {
    centre: Pt,
    a: Pt,
    b: Pt,
}

impl Oval {
    /// How far `d` goes along each half-axis.
    fn parts(self, d: Pt) -> (f32, f32) {
        let whole = cross(self.a, self.b);
        (cross(d, self.b) / whole, cross(self.a, d) / whole)
    }
    /// The turn (in its own frame) of the point `p`.
    fn turn(self, p: Pt) -> f32 {
        let (s, t) = self.parts(sub(p, self.centre));
        t.atan2(s)
    }
}

type Rows = [[f64; 3]; 3];

fn dot3([a, b, c]: [f64; 3], [x, y, z]: [f64; 3]) -> f64 {
    a * x + b * y + c * z
}
fn cross3([a, b, c]: [f64; 3], [x, y, z]: [f64; 3]) -> [f64; 3] {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}
fn transposed([[a, b, c], [d, e, f], [g, h, i]]: Rows) -> Rows {
    [[a, d, g], [b, e, h], [c, f, i]]
}
fn product(m: Rows, n: Rows) -> Rows {
    let columns = transposed(n);
    m.map(|row| columns.map(|column| dot3(row, column)))
}
fn inverse([r, s, t]: Rows) -> Option<Rows> {
    let det = dot3(r, cross3(s, t));
    if det.abs() < 1e-12 {
        return None;
    }
    Some(transposed(
        [cross3(s, t), cross3(t, r), cross3(r, s)].map(|row| row.map(|x| x / det)),
    ))
}
/// The eigenvalues of `m`, whose are all real.
fn eigenvalues(m: Rows) -> [f64; 3] {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let trace = a + e + i;
    let minors = a * e - b * d + a * i - c * g + e * i - f * h;
    let det = dot3([a, b, c], cross3([d, e, f], [g, h, i]));
    // the characteristic cubic as t^3 + p t + q, at t = the eigenvalue less a third of the trace
    let p = minors - trace * trace / 3.0;
    let q = -2.0 * trace.powi(3) / 27.0 + trace * minors / 3.0 - det;
    if p >= 0.0 {
        return [trace / 3.0; 3];
    }
    let r = 2.0 * (-p / 3.0).sqrt();
    let turn = (3.0 * q / (p * r)).clamp(-1.0, 1.0).acos() / 3.0;
    [0.0, 1.0, 2.0].map(|k: f64| trace / 3.0 + r * (turn - k * std::f64::consts::TAU / 3.0).cos())
}
/// The direction `m` only scales by `value`.
fn eigenvector(m: Rows, value: f64) -> [f64; 3] {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let (r, s, t) = ([a - value, b, c], [d, e - value, f], [g, h, i - value]);
    [cross3(r, s), cross3(s, t), cross3(t, r)]
        .into_iter()
        .fold([0.0; 3], |best, v| {
            if dot3(v, v) > dot3(best, best) {
                v
            } else {
                best
            }
        })
}

/// The ellipse nearest `pts`: the least squares of a conic, held to being an ellipse (the
/// direct fit of Fitzgibbon, Pilu and Fisher, in Halir and Flusser's steadier form). It works
/// in the stroke's box, so a thin stroke fits as well as a round one, and holds for part of an
/// ellipse.
fn fit_oval(pts: &[Pt]) -> Option<Oval> {
    let (lo, hi) = bounds(pts);
    let (hx, hy) = (f64::from(hi.0 - lo.0) / 2.0, f64::from(hi.1 - lo.1) / 2.0);
    if pts.len() < 5 || hx.min(hy) < 0.001 {
        return None;
    }
    let count = pts.len() as f64;
    let mx = pts.iter().map(|p| f64::from(p.0)).sum::<f64>() / count;
    let my = pts.iter().map(|p| f64::from(p.1)).sum::<f64>() / count;
    let add3 = |sum: &mut Rows, u: [f64; 3], v: [f64; 3]| {
        for (row, a) in sum.iter_mut().zip(u) {
            for (cell, b) in row.iter_mut().zip(v) {
                *cell += a * b;
            }
        }
    };
    let (mut high, mut both, mut low) = ([[0.0; 3]; 3], [[0.0; 3]; 3], [[0.0; 3]; 3]);
    for p in pts {
        let (x, y) = ((f64::from(p.0) - mx) / hx, (f64::from(p.1) - my) / hy);
        let (second, first) = ([x * x, x * y, y * y], [x, y, 1.0]);
        add3(&mut high, second, second);
        add3(&mut both, second, first);
        add3(&mut low, first, first);
    }
    // the conic's first-order part follows from its second-order part: three terms are left
    let to_low = product(inverse(low)?, transposed(both)).map(|row| row.map(|x| -x));
    let mut left = high;
    for (row, taken) in left.iter_mut().zip(product(both, to_low)) {
        for (cell, x) in row.iter_mut().zip(taken) {
            *cell += x;
        }
    }
    let [r, s, t] = left;
    let m = [t.map(|x| x / 2.0), s.map(|x| -x), r.map(|x| x / 2.0)];
    // of its three solutions, the one ellipse
    let roundness = |[a, b, c]: [f64; 3]| (4.0 * a * c - b * b) / (a * a + b * b + c * c);
    let conic = eigenvalues(m)
        .map(|value| eigenvector(m, value))
        .into_iter()
        .filter(|&v| roundness(v).is_finite())
        .max_by(|&u, &v| roundness(u).total_cmp(&roundness(v)))
        .filter(|&v| roundness(v) > 0.0)?;
    let [a, b, c] = conic;
    let [d, e, f] = to_low.map(|row| dot3(row, conic));
    // its centre and axes in the box; stretched back out of that, the axes stay conjugate
    let det = 4.0 * a * c - b * b;
    let (cx, cy) = ((b * e - 2.0 * c * d) / det, (b * d - 2.0 * a * e) / det);
    let level = -(f + (d * cx + e * cy) / 2.0);
    let (sin, cos) = (0.5 * b.atan2(a - c)).sin_cos();
    let along = a * cos * cos + b * sin * cos + c * sin * sin;
    let across = a * sin * sin - b * sin * cos + c * cos * cos;
    let (ra, rb) = ((level / along).sqrt(), (level / across).sqrt());
    let out = |x: f64, y: f64| ((hx * x) as f32, (hy * y) as f32);
    let oval = Oval {
        centre: ((mx + hx * cx) as f32, (my + hy * cy) as f32),
        a: out(cos * ra, sin * ra),
        b: out(-sin * rb, cos * rb),
    };
    (finite(oval.centre) && finite(oval.a) && finite(oval.b) && cross(oval.a, oval.b).abs() > 1e-3)
        .then_some(oval)
}

/// The circle nearest `pts` (least squares of the distance to it): an algebraic fit (Kåsa's),
/// then Gauss–Newton on the distances. None for points in a line.
fn fit_circle(pts: &[Pt]) -> Option<Oval> {
    if pts.len() < 3 {
        return None;
    }
    let m = centroid(pts);
    // Kåsa: x² + y² + D x + E y + F = 0, in least squares (about the middle, for steadiness)
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz, mut sz) =
        (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    for p in pts {
        let (x, y) = ((p.0 - m.0) as f64, (p.1 - m.1) as f64);
        let z = x * x + y * y;
        (sxx, sxy, syy) = (sxx + x * x, sxy + x * y, syy + y * y);
        (sxz, syz, sz) = (sxz + x * z, syz + y * z, sz + z);
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() < 1e-9 {
        return None;
    }
    let d = -(sxz * syy - syz * sxy) / det;
    let e = -(syz * sxx - sxz * sxy) / det;
    let n = pts.len() as f64;
    let f = -sz / n;
    let (mut cx, mut cy) = (-d / 2.0, -e / 2.0);
    let mut r = (cx * cx + cy * cy - f).max(1e-6).sqrt();
    // Gauss–Newton on the distances
    for _ in 0..12 {
        let (mut jtj, mut jtr) = ([[0f64; 3]; 3], [0f64; 3]);
        for p in pts {
            let (x, y) = ((p.0 - m.0) as f64, (p.1 - m.1) as f64);
            let dd = (x - cx).hypot(y - cy).max(1e-9);
            let res = dd - r;
            let j = [-(x - cx) / dd, -(y - cy) / dd, -1.0];
            for a in 0..3 {
                jtr[a] += j[a] * res;
                for b in 0..3 {
                    jtj[a][b] += j[a] * j[b];
                }
            }
        }
        let Some(inv) = inverse(jtj) else { break };
        let step = inv.map(|row| dot3(row, jtr));
        (cx, cy, r) = (cx - step[0], cy - step[1], r - step[2]);
        if step.iter().map(|v| v.abs()).fold(0.0, f64::max) < 1e-4 {
            break;
        }
    }
    let r = r.abs() as f32;
    let centre = (m.0 + cx as f32, m.1 + cy as f32);
    (finite(centre) && r.is_finite() && r > 0.5).then_some(Oval {
        centre,
        a: (r, 0.0),
        b: (0.0, r),
    })
}

/// The ellipse with the stroke's centre and spread (points evenly round an ellipse spread half
/// its axis squared along it): for when no ellipse fits.
fn spread_oval(pts: &[Pt]) -> Oval {
    let (c, weight) = pts.windows(2).fold(((0.0, 0.0), 0.0f32), |(sum, w), p| {
        let l = dist(p[0], p[1]);
        (add(sum, mul(lerp(p[0], p[1], 0.5), l)), w + l)
    });
    let c = if weight > 0.0 {
        mul(c, 1.0 / weight)
    } else {
        pts.first().copied().unwrap_or((0.0, 0.0))
    };
    let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
    for p in pts.windows(2) {
        let l = dist(p[0], p[1]);
        let d = sub(lerp(p[0], p[1], 0.5), c);
        xx += d.0 * d.0 * l;
        xy += d.0 * d.1 * l;
        yy += d.1 * d.1 * l;
    }
    let w = weight.max(1e-6);
    let (xx, xy, yy) = (xx / w, xy / w, yy / w);
    let mean = (xx + yy) * 0.5;
    let gap = (((xx - yy) * 0.5).powi(2) + xy * xy).sqrt();
    let (l1, l2) = (mean + gap, (mean - gap).max(0.0));
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
    let u = (angle.cos(), angle.sin());
    let v = (-u.1, u.0);
    Oval {
        centre: c,
        a: mul(u, (2.0 * l1).sqrt()),
        b: mul(v, (2.0 * l2).sqrt().max(0.5)),
    }
}

/// How far round `oval` the stroke went about its centre, the way it went: the turn it began
/// at, and the signed turn from there to where it ended; and the least and most it got to.
fn swept(oval: Oval, pts: &[Pt]) -> Option<(f32, f32, f32, f32)> {
    let first = oval.turn(*pts.first()?);
    let (mut was, mut gone, mut least, mut most) = (first, 0.0f32, 0.0f32, 0.0f32);
    for &p in pts {
        let now = oval.turn(p);
        gone += (now - was + PI).rem_euclid(TAU) - PI;
        least = least.min(gone);
        most = most.max(gone);
        was = now;
    }
    (most - least > 1e-4).then_some((first, gone, least, most))
}

/// `oval` as an editable ellipse drawn from the turn `from` round by `sweep` (both in the
/// oval's own conjugate frame; turned into its axes' frame here).
fn oval_shape(oval: Oval, from: f32, sweep: f32) -> EditShape {
    let (a, b, theta, start, sweep) = principal(oval.a, oval.b, from, sweep);
    EditShape::Ellipse {
        c: [oval.centre.0 as f64, oval.centre.1 as f64],
        a: a as f64,
        b: b as f64,
        theta: theta as f64,
        circle: false,
        pressure: 1.0,
        start: start as f64,
        sweep: sweep as f64,
        solid: None,
    }
}

/// An ellipse given by two conjugate half-axes `u` and `v` (`c + u cos t + v sin t`) in its
/// axes' frame: its half-axes `a` ≥ `b`, the long one's turn, and the stretch from `start` by
/// `sweep` in the conjugate frame as the same stretch in that one.
pub fn principal(u: Pt, v: Pt, start: f32, sweep: f32) -> (f32, f32, f32, f32, f32) {
    let (xx, xy, yy) = (
        u.0 * u.0 + v.0 * v.0,
        u.0 * u.1 + v.0 * v.1,
        u.1 * u.1 + v.1 * v.1,
    );
    let mean = (xx + yy) * 0.5;
    let gap = (((xx - yy) * 0.5).powi(2) + xy * xy).sqrt();
    let theta = 0.5 * (2.0 * xy).atan2(xx - yy);
    let (a, b) = ((mean + gap).sqrt(), (mean - gap).max(0.0).sqrt().max(1e-3));
    let (ua, va) = ((theta.cos(), theta.sin()), (-theta.sin(), theta.cos()));
    // the turn in the axes' frame of the conjugate frame's turn t
    let at = |t: f32| {
        let d = add(mul(u, t.cos()), mul(v, t.sin()));
        (dot(d, va) / b).atan2(dot(d, ua) / a)
    };
    let way = if cross(u, v) >= 0.0 { 1.0 } else { -1.0 };
    (a, b, theta, at(start), sweep * way)
}

// ---- closed strokes' corners, rectangles ----

/// A closed stroke's corners: simplified from the point farthest from its start (so the start
/// isn't taken for a corner when it isn't one), nearly straight ones dropped, in drawing order
/// from the corner nearest the start.
fn closed_corners(pts: &[Pt]) -> Vec<Pt> {
    let tolerance = CORNER_TOLERANCE * size(pts);
    let Some(&start) = pts.first() else {
        return Vec::new();
    };
    let far = pts.iter().enumerate().fold((0, 0.0f32), |best, (i, p)| {
        let d = dist(*p, start);
        if d > best.1 { (i, d) } else { best }
    });
    let mut ring: Vec<Pt> = pts[far.0..].to_vec();
    ring.extend(&pts[..=far.0]);
    let mut corners = simplify(&ring, tolerance);
    corners.dedup();
    // the far point opens and closes the ring
    corners.pop();
    let n = corners.len();
    let kept: Vec<Pt> = (0..n)
        .filter_map(|i| {
            let (prev, p, next) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            let turn = dot(unit(sub(p, prev)), unit(sub(next, p)));
            (turn < 0.9).then_some(p)
        })
        .collect();
    from_nearest(kept, start)
}

/// A closed stroke once round: up to where it comes back nearest its start over the second
/// half of its way (what runs on past there lies over the start).
fn once_round(pts: &[Pt]) -> Vec<Pt> {
    let Some(&start) = pts.first() else {
        return Vec::new();
    };
    let whole = path_length(pts);
    let (mut gone, mut best) = (0.0, (pts.len() - 1, f32::MAX));
    for (i, w) in pts.windows(2).enumerate() {
        gone += dist(w[0], w[1]);
        let d = dist(w[1], start);
        if gone >= whole / 2.0 && d < best.1 {
            best = (i + 1, d);
        }
    }
    // (only where it really comes back over its start: one stopped short is whole)
    let cut = if best.1 <= 0.05 * size(pts) {
        best.0.max(3).min(pts.len() - 1)
    } else {
        pts.len() - 1
    };
    let mut ring = pts[..=cut].to_vec();
    // (a loop stopped short of its start: closed across the gap, which runs on along its side
    // rather than making corners of its two ends)
    if let Some(&end) = ring.last()
        && dist(end, start) > 0.5
    {
        ring.push(start);
    }
    ring
}

/// A closed stroke's corners with those that are no real corner taken out: one whose
/// leaving out keeps the straight sides about as near the stroke (a kink where the ends of
/// a loop meet, or a side drawn in two goes), down to three.
fn fewest_corners(pts: &[Pt], mut corners: Vec<Pt>) -> Vec<Pt> {
    let closed = |c: &[Pt]| {
        let mut v = c.to_vec();
        v.push(c[0]);
        v
    };
    while corners.len() > 3 {
        let now = outline_error(&closed(&corners), pts);
        let best = (0..corners.len())
            .map(|i| {
                let mut c = corners.clone();
                c.remove(i);
                let c = refined(pts, &c);
                let e = outline_error(&closed(&c), pts);
                (c, e)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((c, e)) if e <= (now * 1.35).max(now + 0.004) && e < 0.03 => corners = c,
            _ => break,
        }
    }
    corners
}

/// A closed polygon's corners put where its sides' lines meet: each side the straight line
/// nearest the stroke's points along it (their spread's long axis), so a corner a hand
/// rounded or a tremor split is where the sides say it is. As they were when a side has too
/// few points, or two sides are nearly in line.
fn refined(pts: &[Pt], corners: &[Pt]) -> Vec<Pt> {
    let n = corners.len();
    if n < 3 {
        return corners.to_vec();
    }
    // the stroke's points by nearest side, the corners' ends left out (a fifth of the side
    // each end), so the rounding at a corner doesn't lean the side
    let mut sides: Vec<Vec<Pt>> = vec![Vec::new(); n];
    for &p in pts {
        let (k, _) = (0..n)
            .map(|k| (k, seg_dist(p, corners[k], corners[(k + 1) % n])))
            .fold((0, f32::MAX), |b, x| if x.1 < b.1 { x } else { b });
        let (a, b) = (corners[k], corners[(k + 1) % n]);
        let l2 = dot(sub(b, a), sub(b, a)).max(1e-9);
        let t = dot(sub(p, a), sub(b, a)) / l2;
        if (0.2..=0.8).contains(&t) {
            sides[k].push(p);
        }
    }
    let lines: Vec<Option<(Pt, Pt)>> = sides
        .iter()
        .map(|s| {
            if s.len() < 4 {
                return None;
            }
            let c = centroid(s);
            let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
            for p in s {
                let d = sub(*p, c);
                (xx, xy, yy) = (xx + d.0 * d.0, xy + d.0 * d.1, yy + d.1 * d.1);
            }
            let a = 0.5 * (2.0 * xy).atan2(xx - yy);
            Some((c, (a.cos(), a.sin())))
        })
        .collect();
    (0..n)
        .map(|i| {
            // corner i: where side i-1 and side i meet
            let (Some((p, u)), Some((q, v))) = (lines[(i + n - 1) % n], lines[i]) else {
                return corners[i];
            };
            let den = cross(u, v);
            if den.abs() < 0.2 {
                return corners[i];
            }
            let t = cross(sub(q, p), v) / den;
            let x = add(p, mul(u, t));
            // (not far from where it was found: a wild meeting is no corner)
            if dist(x, corners[i]) > 0.25 * size(pts) {
                corners[i]
            } else {
                x
            }
        })
        .collect()
}

/// `nodes` taken round from the one nearest `start`.
fn from_nearest(nodes: Vec<Pt>, start: Pt) -> Vec<Pt> {
    let Some(first) =
        (0..nodes.len()).min_by(|&i, &j| dist(nodes[i], start).total_cmp(&dist(nodes[j], start)))
    else {
        return nodes;
    };
    let mut out = nodes[first..].to_vec();
    out.extend(&nodes[..first]);
    out
}

/// The rectangle along a closed stroke's corners (or its spread), turned with its sides.
fn fit_rect(pts: &[Pt]) -> Vec<Pt> {
    let corners = closed_corners(pts);
    // the sides' mean direction (folded into a quarter turn) sets the rectangle's turn
    let angle = if corners.len() >= 3 {
        let n = corners.len();
        let (s, c) = (0..n).fold((0.0f32, 0.0f32), |(s, c), i| {
            let d = sub(corners[(i + 1) % n], corners[i]);
            let t = d.1.atan2(d.0) * 4.0;
            let w = len(d);
            (s + t.sin() * w, c + t.cos() * w)
        });
        s.atan2(c) / 4.0
    } else {
        0.0
    };
    let u = (angle.cos(), angle.sin());
    let v = (-u.1, u.0);
    let source = if corners.len() >= 3 {
        corners
    } else {
        pts.to_vec()
    };
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &source {
        let (x, y) = (dot(*p, u), dot(*p, v));
        (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
    }
    let at = |x: f32, y: f32| add(mul(u, x), mul(v, y));
    let nodes = vec![at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)];
    from_nearest(nodes, pts.first().copied().unwrap_or((0.0, 0.0)))
}

/// Whether the stroke turns sharply at any of the corners it simplifies to: its direction just
/// before a corner and just after differ by more than about forty degrees.
fn sharp_corner(pts: &[Pt], corners: &[Pt]) -> bool {
    let reach = path_length(pts) * 0.05;
    corners
        .iter()
        .skip(1)
        .take(corners.len().saturating_sub(2))
        .any(|&c| {
            let Some(at) = pts.iter().position(|&p| p == c) else {
                return false;
            };
            let walk = |forward: bool| {
                let mut gone = 0.0;
                let mut i = at;
                loop {
                    let next = if forward { i + 1 } else { i.wrapping_sub(1) };
                    let (Some(&a), Some(&b)) = (pts.get(i), pts.get(next)) else {
                        return pts.get(i).copied();
                    };
                    gone += dist(a, b);
                    i = next;
                    if gone >= reach {
                        return Some(b);
                    }
                }
            };
            let (Some(before), Some(after)) = (walk(false), walk(true)) else {
                return false;
            };
            dot(unit(sub(c, before)), unit(sub(after, c))) < 0.77
        })
}

// ---- recognising ----

fn poly(pts: Vec<Pt>, closed: bool, smooth: bool, rect: bool) -> EditShape {
    EditShape::Poly {
        pts: pts.iter().map(|q| [q.0 as f64, q.1 as f64]).collect(),
        closed,
        pressure: 1.0,
        smooth,
        rect,
        solid: None,
    }
}

fn line_of(pts: &[Pt]) -> Shape {
    let first = pts[0];
    let last = pts.last().copied().unwrap_or(first);
    Shape::of(Kind::Line, poly(vec![first, last], false, false, false))
}

/// The clean shape a stroke was trying to be (the best of [`candidates`]), or None if it
/// isn't clear. `hook`: how far from its end a flick as the pen lifts is looked for
/// (document pixels; see [`END_HOOK_PX`]).
pub fn recognise(raw: &[Pt], hook: f32) -> Option<Shape> {
    candidates(raw, hook).into_iter().next()
}

/// The shapes a held stroke could be, best first (the bar offers the others as choices);
/// empty if it's too small or unclear.
pub fn candidates(raw: &[Pt], hook: f32) -> Vec<Shape> {
    candidates_with(raw, hook, false)
}

/// As [`candidates`]; `curved` (Settings' Curved shapes): a stroke with corners comes out as
/// a curve too (its corners kept as corners of the curve), not only one bending smoothly.
pub fn candidates_with(raw: &[Pt], hook: f32, curved: bool) -> Vec<Shape> {
    fitted(raw, hook, curved)
}

fn fitted(raw: &[Pt], hook: f32, curved: bool) -> Vec<Shape> {
    let all: Vec<Pt> = raw.iter().copied().filter(|p| finite(*p)).collect();
    if all.len() < 4 {
        return Vec::new();
    }
    let pts = without_end_hook(&all, end_hook_reach(&all, hook)).to_vec();
    let length = path_length(&pts);
    let diag = size(&pts);
    if length < 20.0 || diag < 12.0 {
        return Vec::new();
    }
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    let chord = dist(first, last);
    let widest = pts
        .iter()
        .map(|&p| seg_dist(p, first, last))
        .fold(0.0f32, f32::max);
    if widest <= STRAIGHT * chord.max(1.0) {
        return vec![line_of(&pts)];
    }
    let mut found = if chord > CLOSED * length {
        open_shapes(&pts)
    } else {
        closed_shapes(&pts)
    };
    // (a scribble is nothing: the best plain shape still strays far from it)
    if found
        .first()
        .is_none_or(|best| outline_error(&best.points, &pts) > 0.06)
    {
        return Vec::new();
    }
    // a curve through the stroke's bends, when it bends more than once (ProCraft's QuickShape
    // curves): first when it bends smoothly (or, `curved`, with corners too), else a choice
    if let Some(best) = found.first()
        && !matches!(best.kind, Kind::Line)
        && let Some(curve) = curve_of(&pts, Some(best.kind))
    {
        let smooth = !has_corners(&curve.edit);
        // (bending smoothly: when the curve fits clearly better than straight pieces; a
        // stroke with real corners fits them as well as any curve does)
        let better = outline_error(&curve.points, &pts) < 0.7 * outline_error(&best.points, &pts);
        let closes = matches!(curve.edit, EditShape::Curve { closed: true, .. });
        let lead = match best.kind {
            Kind::Polyline => (smooth && better) || curved,
            // (a loop bending in and out, a cloud: the curve with Curved shapes on, else the
            // ellipse, a wobbly hand's circle staying one; a spiral or a loop left open,
            // which no ellipse is, the open curve)
            Kind::Ellipse | Kind::Circle => !closes || curved,
            // (an S taken for an arc)
            _ => true,
        };
        if lead {
            found.insert(0, curve);
        } else {
            found.insert(1, curve);
        }
    }
    found
}

/// The curve through a stroke's bends (see [`super::shape_curves::offer`]): `found`, what
/// QuickShape made of it first (None: asked for by name).
fn curve_of(pts: &[Pt], found: Option<Kind>) -> Option<Shape> {
    let nodes = super::shape_curves::offer(pts, found)?;
    let closed = nodes.first() == nodes.last() && nodes.len() >= 7;
    let n: Vec<[f64; 2]> = nodes.iter().map(|q| [q.0 as f64, q.1 as f64]).collect();
    let count = (n.len() - 1) / 3 + 1;
    let mut edit = EditShape::Curve {
        anchors: vec![0; count],
        nodes: n,
        closed,
        pressure: 1.0,
    };
    // (an anchor its controls don't leave in line: a corner, its controls its own)
    let corners: Vec<u8> = (0..count)
        .map(|k| if corner_at(&edit, k) { 2 } else { 0 })
        .collect();
    if let EditShape::Curve { anchors, .. } = &mut edit {
        *anchors = corners;
    }
    Some(Shape::of(Kind::Curve, edit))
}

/// Whether a curve's anchor `k` is a corner: the controls either side of it don't line up
/// (more than about 10° off).
fn corner_at(s: &EditShape, k: usize) -> bool {
    let EditShape::Curve { nodes, closed, .. } = s else {
        return false;
    };
    let last = nodes.len() - 1;
    let i = 3 * k;
    let before = if i > 0 {
        Some(i - 1)
    } else if *closed {
        Some(last - 1)
    } else {
        None
    };
    let after = if i < last {
        Some(i + 1)
    } else if *closed {
        Some(1)
    } else {
        None
    };
    let (Some(b), Some(a)) = (before, after) else {
        return false;
    };
    let (into, out) = (
        sub(pt(nodes[i]), pt(nodes[b])),
        sub(pt(nodes[a]), pt(nodes[i])),
    );
    len(into) > 1e-3 && len(out) > 1e-3 && dot(unit(into), unit(out)) < 0.985
}

/// Whether a curve has a corner anywhere (its fit kept a hard turn).
fn has_corners(s: &EditShape) -> bool {
    match s {
        EditShape::Curve { anchors, .. } => anchors.contains(&2),
        _ => false,
    }
}

/// An open stroke: an even bend an arc (or the ellipse it's a stretch of, open where the
/// stroke stopped, when it went half way round that or more); corners straight pieces; more
/// than one smooth bend a curve.
fn open_shapes(pts: &[Pt]) -> Vec<Shape> {
    let diag = size(pts);
    let corners = simplify(pts, CORNER_TOLERANCE * diag);
    let polyline = Shape::of(Kind::Polyline, poly(corners.clone(), false, false, false));
    // (an even bend: the circle's arc when it fits about as well as the ellipse's, which a
    // hand's wobble along a shallow bend can lean every which way)
    let ellipse = fit_oval(pts);
    let circle = fit_circle(pts);
    let err_of = |o: Oval| {
        let (from, gone, ..) = swept(o, pts)?;
        let path = shape_path(&oval_shape(o, from, gone));
        Some(outline_error(&path, pts))
    };
    let oval = match (ellipse, circle) {
        (Some(e), Some(c)) => match (err_of(e), err_of(c)) {
            (Some(ee), Some(ce)) if ce <= ee * 1.25 + 0.0005 => Some(c),
            (None, Some(_)) => Some(c),
            _ => Some(e),
        },
        (e, c) => e.or(c),
    };
    let arc = oval.and_then(|oval| {
        let (first, gone, least, most) = swept(oval, pts)?;
        // an arc: from the least to the most of the way round it got, the way it went (a
        // stroke that wandered back over itself a little still ends at its farthest); its
        // ellipse open, when half way round or more: from where it began, as far as it went
        let covers = (most - least) / TAU;
        let (from, sweep) = if covers >= ROUND_COVERS {
            (first, gone)
        } else if gone < 0.0 {
            (first + most, least - most)
        } else {
            (first + least, most - least)
        };
        let edit = oval_shape(oval, from, sweep.clamp(-2.0 * TAU, 2.0 * TAU));
        let s = Shape::of(kind_of(&edit), edit);
        Some((outline_error(&s.points, pts), s))
    });
    let arc_error = arc.as_ref().map_or(f32::MAX, |(e, _)| *e);
    // a sharp corner counts only where the corners fit clearly better than an even bend: a
    // hand's wobble along an arc can turn as sharply between a few points, but is no corner
    let cornered =
        sharp_corner(pts, &corners) && arc_error > 2.0 * outline_error(&polyline.points, pts);
    if corners.len() >= 3 && (arc_error > 0.04 || cornered) {
        return vec![polyline, line_of(pts)];
    }
    match arc {
        Some((_, a)) => vec![a, line_of(pts)],
        None => vec![polyline, line_of(pts)],
    }
}

/// A closed stroke: the ellipse nearest it, against the polygon its corners make (a polygon
/// wins only when it fits clearly better). Drawn as far round as the stroke went (a closed
/// one at least once round).
fn closed_shapes(pts: &[Pt]) -> Vec<Shape> {
    let ellipse = closed_ellipse(pts);
    // (corners and the fit of straight sides: over once round, what ran on past the start
    // left off, so the overrun is no side of its own)
    let pts = &once_round(pts)[..];
    let ellipse_error = outline_error(&ellipse.points, pts);
    let corners = fewest_corners(pts, closed_corners(pts));
    let closed = |c: &[Pt]| {
        let mut v = c.to_vec();
        v.push(c[0]);
        v
    };
    let mut out = Vec::new();
    match corners.len() {
        3 | 4 => {
            let n = corners.len();
            let shape = if n == 3 {
                Shape::of(Kind::Triangle, poly(corners.clone(), true, false, false))
            } else {
                Shape::of(Kind::Quad, poly(corners.clone(), true, false, false))
            };
            let rect = (n == 4)
                .then(|| Shape::of(Kind::Rectangle, poly(fit_rect(pts), true, false, true)));
            let fits = outline_error(&closed(&corners), pts) < ellipse_error * 0.8;
            if fits {
                // a box drawn by hand: its rectangle when that fits about as well as its
                // corners do (within 1% of its size)
                match rect {
                    Some(r)
                        if outline_error(&r.points, pts)
                            <= outline_error(&closed(&corners), pts) + 0.01 =>
                    {
                        out.push(r);
                        out.push(shape);
                    }
                    Some(r) => {
                        out.push(shape);
                        out.push(r);
                    }
                    None => out.push(shape),
                }
                out.push(ellipse);
            } else {
                out.push(ellipse);
                out.push(shape);
                out.extend(rect);
            }
        }
        n => {
            // five or more corners: a polygon or a star where straight sides fit clearly
            // better than the ellipse
            let path = closed(&corners);
            if (5..=16).contains(&n)
                && let Some(p) = polygon(pts, &corners, size(pts))
                && outline_error(&p, pts) < ellipse_error * 0.8
            {
                out.push(Shape::of(
                    Kind::Polygon,
                    poly(corners.clone(), true, false, false),
                ));
                out.push(ellipse);
            } else {
                out.push(ellipse);
                if (5..=16).contains(&n) && outline_error(&path, pts) < 0.035 {
                    out.push(Shape::of(Kind::Polygon, poly(corners, true, false, false)));
                }
            }
        }
    }
    out
}

/// The ellipse a closed stroke is taken onto (the one nearest its points; the one with its
/// spread where none fits), drawn from where the stroke began, at least once round and on over
/// its start as far as the stroke went on.
fn closed_ellipse(pts: &[Pt]) -> Shape {
    let oval = fit_oval(pts).unwrap_or_else(|| spread_oval(pts));
    let (from, gone) = match swept(oval, pts) {
        Some((first, gone, _, _)) => (first, gone),
        None => (0.0, TAU),
    };
    // (as far round as it went: a loop that stopped short stays open, one run on past its
    // start lies over it, up to twice round)
    // (a hair short of once round, as a hand closing a loop leaves it: closed)
    let gone = if gone.abs() >= 0.97 * TAU && gone.abs() < TAU {
        gone.signum() * TAU
    } else {
        gone
    };
    let sweep = gone.clamp(-2.0 * TAU, 2.0 * TAU);
    let edit = oval_shape(oval, from, sweep);
    Shape::of(kind_of(&edit), edit)
}

/// A closed stroke's corners `lp` (5 or more) as a convex polygon or a star (in and out by
/// turns), its path closed; None when they aren't one.
fn polygon(raw: &[Pt], lp: &[Pt], diag: f32) -> Option<Vec<Pt>> {
    let n = lp.len();
    let mut path = lp.to_vec();
    path.push(lp[0]);
    if mean_dist(raw, &path) > 0.035 * diag {
        return None;
    }
    let c = centroid(lp);
    let r: Vec<f32> = lp.iter().map(|p| dist(*p, c)).collect();
    // a star: in and out by turns, each inner corner well inside the outer ones beside it
    let star = n.is_multiple_of(2)
        && (10..=16).contains(&n)
        && [0, 1].into_iter().any(|o| {
            (0..n / 2).all(|k| {
                let i = 2 * k + o;
                r[i] < 0.8 * r[(i + n - 1) % n].min(r[(i + 1) % n])
            })
        });
    if star {
        return Some(path);
    }
    if !(5..=8).contains(&n) {
        return None;
    }
    // (every corner turning the same way: convex)
    let turn = |i: usize| cross(sub(lp[i], lp[(i + n - 1) % n]), sub(lp[(i + 1) % n], lp[i]));
    let sign = turn(0).signum();
    (0..n).all(|i| turn(i).signum() == sign).then_some(path)
}

/// The shape as the bar's kind `kind`, fitted again to the stroke as drawn (`stroke`): an
/// ellipse, an arc, a rectangle, a quadrilateral, a triangle, a line or straight pieces. None
/// when the stroke doesn't make one.
pub fn as_kind(kind: Kind, stroke: &[Pt]) -> Option<Shape> {
    let pts: Vec<Pt> = stroke.iter().copied().filter(|p| finite(*p)).collect();
    if pts.len() < 2 {
        return None;
    }
    match kind {
        Kind::Line => Some(line_of(&pts)),
        Kind::Polyline => Some(Shape::of(
            Kind::Polyline,
            poly(
                simplify(&pts, CORNER_TOLERANCE * size(&pts)),
                false,
                false,
                false,
            ),
        )),
        Kind::Ellipse | Kind::Circle => Some(closed_ellipse(&pts)),
        Kind::Rectangle => Some(Shape::of(
            Kind::Rectangle,
            poly(fit_rect(&pts), true, false, true),
        )),
        Kind::Quad | Kind::Triangle => {
            let c = closed_corners(&pts);
            let n = if kind == Kind::Quad { 4 } else { 3 };
            (c.len() == n).then(|| Shape::of(kind, poly(c, true, false, false)))
        }
        Kind::Arc => open_shapes(&pts)
            .into_iter()
            .find(|s| matches!(s.edit, EditShape::Ellipse { .. })),
        Kind::Curve => curve_of(&pts, None),
        Kind::Polygon => None,
    }
}

// ---- the pen along a stroke, for the shape it's redrawn as (ProCraft's `StrokeAlong`) ----

/// A stroke's input point: where, how hard, the pen's lean (x, y), when (ms).
pub type PenSample = (f32, f32, f32, (f32, f32), u32);
/// A point the shape is drawn through: where, how hard, the lean, and the time since the point
/// before it (seconds).
pub type PenPoint = (f32, f32, f32, (f32, f32), f64);

/// The outline is redrawn with points this far apart (document px).
const SAMPLE_STEP: f32 = 2.0;
/// How fast a stroke goes when that isn't known (px a ms).
const SAMPLE_PACE: f32 = 1.0;
/// A stroke counts as moving between two points this far apart (px), and a step takes no
/// longer than this (ms): a pause, or the hold that snaps it, is no part of how fast it went.
const PACE_MOVED: f32 = 0.5;
const PACE_MOST_MS: f32 = 50.0;
/// A step goes no slower or faster than this many times the stroke's usual pace.
const PACE_MOST_OFF: f32 = 8.0;

/// The pen at a point of a stroke.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PenThere {
    /// how far through the stroke, 0..1
    way: f32,
    pressure: f32,
    tilt: (f32, f32),
    /// how fast it was going (px a ms)
    pace: f32,
}

impl PenThere {
    fn towards(self, next: PenThere, part: f32) -> PenThere {
        let mix = |a: f32, b: f32| a + (b - a) * part;
        PenThere {
            way: mix(self.way, next.way),
            pressure: mix(self.pressure, next.pressure),
            tilt: (mix(self.tilt.0, next.tilt.0), mix(self.tilt.1, next.tilt.1)),
            pace: mix(self.pace, next.pace),
        }
    }
}

/// What the pen did along a stroke, for the shape it's redrawn as to do the same: the shape
/// keeps the stroke's pressure and lean where it had them, and the pace its tapers go by.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Along {
    points: Vec<PenThere>,
}

impl Along {
    /// From the stroke's input (in order).
    pub fn of(samples: &[PenSample]) -> Along {
        // its usual pace: the way it went over the time it spent moving
        let (mut way, mut took) = (0.0f32, 0.0f32);
        for w in samples.windows(2) {
            let step = dist((w[0].0, w[0].1), (w[1].0, w[1].1));
            let t = (w[1].4.wrapping_sub(w[0].4) as f32).min(PACE_MOST_MS);
            if step >= PACE_MOVED && t > 0.0 {
                (way, took) = (way + step, took + t);
            }
        }
        let usual = if took > 0.0 && way / took > 1e-3 {
            way / took
        } else {
            SAMPLE_PACE
        };
        let mut points: Vec<PenThere> = Vec::with_capacity(samples.len());
        let (mut gone, mut pace) = (0.0f32, usual);
        let mut last: Option<PenSample> = None;
        for s in samples.iter().filter(|s| finite((s.0, s.1))) {
            if let Some(b) = last {
                let step = dist((b.0, b.1), (s.0, s.1));
                gone += step;
                let t = (s.4.wrapping_sub(b.4) as f32).min(PACE_MOST_MS);
                if step >= PACE_MOVED && t > 0.0 {
                    pace = (step / t).clamp(usual / PACE_MOST_OFF, usual * PACE_MOST_OFF);
                }
            }
            points.push(PenThere {
                way: gone,
                pressure: s.2.clamp(0.0, 1.0),
                tilt: s.3,
                pace,
            });
            last = Some(*s);
        }
        if gone > 0.0 {
            for p in &mut points {
                p.way /= gone;
            }
        }
        Along { points }
    }

    /// The pen `way` through the stroke (0..1), looking on from point `from` (the way only
    /// grows).
    fn at(&self, way: f32, from: &mut usize) -> Option<PenThere> {
        while self.points.get(*from + 1).is_some_and(|n| n.way < way) {
            *from += 1;
        }
        let here = *self.points.get(*from)?;
        let Some(&next) = self.points.get(*from + 1) else {
            return Some(here);
        };
        let span = next.way - here.way;
        Some(here.towards(
            next,
            if span > 0.0 {
                ((way - here.way) / span).clamp(0.0, 1.0)
            } else {
                0.0
            },
        ))
    }
}

/// Points 2 px apart along `outline`, each with the pen as it was at that share of the way
/// along its stroke (`pressure` throughout when there's none): where, how hard, the lean, and
/// the time since the point before (seconds), taking as long as the stroke did there.
pub fn along_outline(outline: &[Pt], along: &Along, pressure: f32) -> Vec<PenPoint> {
    let Some(&first) = outline.first() else {
        return Vec::new();
    };
    let whole = path_length(outline).max(1e-6);
    let plain = PenThere {
        way: 0.0,
        pressure,
        tilt: (0.0, 0.0),
        pace: SAMPLE_PACE,
    };
    let mut from = 0;
    let p0 = along.at(0.0, &mut from).unwrap_or(plain);
    let mut out = vec![(first.0, first.1, p0.pressure, p0.tilt, 0.0)];
    let mut gone = 0.0f32;
    for w in outline.windows(2) {
        let (a, b) = (w[0], w[1]);
        let step = dist(a, b);
        let n = (step / SAMPLE_STEP).ceil().max(1.0) as usize;
        for k in 1..=n {
            let part = k as f32 / n as f32;
            let pen = along
                .at((gone + step * part) / whole, &mut from)
                .unwrap_or(plain);
            let dt = f64::from(step / n as f32 / pen.pace.max(1e-3)) / 1000.0;
            let q = lerp(a, b, part);
            out.push((q.0, q.1, pen.pressure, pen.tilt, dt));
        }
        gone += step;
    }
    out
}

// ---- Edit Shape: a snapped shape's corners or axes, dragged ----

pub use krayumi_together::lines::EditShape;

/// The editable form of a snapped shape, at the stroke's pressure.
pub fn editable(s: &Shape, pressure: f32) -> EditShape {
    let mut e = s.edit.clone();
    match &mut e {
        EditShape::Poly { pressure: p, .. }
        | EditShape::Ellipse { pressure: p, .. }
        | EditShape::Curve { pressure: p, .. } => *p = pressure as f64,
    }
    e
}

fn pt(q: [f64; 2]) -> Pt {
    (q[0] as f32, q[1] as f32)
}

/// A smooth curve through the points (centripetal Catmull–Rom), `per` points a piece.
fn curve_through(pts: &[Pt], closed: bool, per: usize) -> Vec<Pt> {
    let n = pts.len();
    if n < 3 {
        let mut v = pts.to_vec();
        if closed && n > 0 {
            v.push(pts[0]);
        }
        return v;
    }
    let mirror = |end: Pt, next: Pt| (2.0 * end.0 - next.0, 2.0 * end.1 - next.1);
    let at = |i: isize| -> Pt {
        if closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else if i < 0 {
            mirror(pts[0], pts[1])
        } else if i as usize >= n {
            mirror(pts[n - 1], pts[n - 2])
        } else {
            pts[i as usize]
        }
    };
    let knot = |a: Pt, b: Pt| dist(a, b).sqrt().max(1e-6);
    let lerp = |a: Pt, b: Pt, ta: f32, tb: f32, t: f32| {
        let u = (t - ta) / (tb - ta);
        (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u)
    };
    let mut out = Vec::new();
    let pieces = if closed { n } else { n - 1 };
    for i in 0..pieces as isize {
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let t0 = 0.0;
        let t1 = t0 + knot(p0, p1);
        let t2 = t1 + knot(p1, p2);
        let t3 = t2 + knot(p2, p3);
        for k in 0..per {
            let t = t1 + (t2 - t1) * k as f32 / per as f32;
            let a1 = lerp(p0, p1, t0, t1, t);
            let a2 = lerp(p1, p2, t1, t2, t);
            let a3 = lerp(p2, p3, t2, t3, t);
            let b1 = lerp(a1, a2, t0, t2, t);
            let b2 = lerp(a2, a3, t1, t3, t);
            out.push(lerp(b1, b2, t1, t2, t));
        }
    }
    out.push(if closed { pts[0] } else { pts[n - 1] });
    out
}

/// The points a shape is drawn along.
pub fn shape_path(s: &EditShape) -> Vec<Pt> {
    match s {
        EditShape::Poly {
            pts,
            closed,
            smooth,
            ..
        } => {
            let v: Vec<Pt> = pts.iter().map(|q| pt(*q)).collect();
            if *smooth && v.len() >= 3 {
                return curve_through(&v, *closed, 16);
            }
            let mut v = v;
            if *closed && !v.is_empty() {
                v.push(v[0]);
            }
            v
        }
        EditShape::Ellipse {
            a, b, start, sweep, ..
        } => {
            // (128 a turn, and no piece longer than about 4 px)
            let turns = sweep.abs() / std::f64::consts::TAU;
            let along = std::f64::consts::PI * (a + b) * turns;
            let steps = (turns * 128.0).max(along / 4.0).ceil().clamp(8.0, 4096.0) as usize;
            (0..=steps)
                .map(|i| ellipse_at(s, start + sweep * i as f64 / steps as f64))
                .collect()
        }
        EditShape::Curve { nodes, .. } => curve_path(nodes),
    }
}

/// The point at the turn `t` of an ellipse (in its axes' frame).
fn ellipse_at(s: &EditShape, t: f64) -> Pt {
    let EditShape::Ellipse { c, a, b, theta, .. } = s else {
        return (0.0, 0.0);
    };
    let (cs, sn) = (theta.cos(), theta.sin());
    let (u, v) = (a * t.cos(), b * t.sin());
    (
        (c[0] + u * cs - v * sn) as f32,
        (c[1] + u * sn + v * cs) as f32,
    )
}

/// A chain of cubics as points: each span halved until its pieces lie within about half a
/// pixel of it and none is longer than 24 px (ProCraft's `curve_points`).
fn curve_path(nodes: &[[f64; 2]]) -> Vec<Pt> {
    fn cubic(a: Pt, b: Pt, c: Pt, d: Pt, depth: usize, out: &mut Vec<Pt>) {
        let flat = seg_dist(b, a, d).max(seg_dist(c, a, d)) <= 0.55;
        if depth >= 10 || (flat && dist(a, d) <= 24.0) {
            out.push(d);
            return;
        }
        let (ab, bc, cd) = (lerp(a, b, 0.5), lerp(b, c, 0.5), lerp(c, d, 0.5));
        let (abc, bcd) = (lerp(ab, bc, 0.5), lerp(bc, cd, 0.5));
        let mid = lerp(abc, bcd, 0.5);
        cubic(a, ab, abc, mid, depth + 1, out);
        cubic(mid, bcd, cd, d, depth + 1, out);
    }
    let n: Vec<Pt> = nodes.iter().map(|q| pt(*q)).collect();
    let mut out = Vec::new();
    for k in 0..n.len().saturating_sub(1) / 3 {
        let i = 3 * k;
        if out.is_empty() {
            out.push(n[i]);
        }
        cubic(n[i], n[i + 1], n[i + 2], n[i + 3], 0, &mut out);
    }
    if out.is_empty() {
        out.extend(n.first());
    }
    out
}

/// Where its drag handles sit.
pub fn handles(s: &EditShape) -> Vec<Pt> {
    match s {
        // its corners, then (a closed one with straight sides) the middle of each side
        EditShape::Poly {
            pts,
            closed: true,
            smooth: false,
            ..
        } if pts.len() >= 3 => {
            let n = pts.len();
            let mut h: Vec<Pt> = pts.iter().map(|q| pt(*q)).collect();
            h.extend((0..n).map(|i| lerp(pt(pts[i]), pt(pts[(i + 1) % n]), 0.5)));
            h
        }
        EditShape::Poly { pts, .. } => pts.iter().map(|q| pt(*q)).collect(),
        EditShape::Ellipse {
            c,
            a,
            b,
            theta,
            start,
            sweep,
            ..
        } => {
            if !s.is_whole() {
                // an arc: its start, its middle (bends it) and its end (turns and sizes it)
                return vec![
                    ellipse_at(s, *start),
                    ellipse_at(s, start + sweep / 2.0),
                    ellipse_at(s, start + sweep),
                ];
            }
            // its centre (moves it), then the ends of its axes, round from the first's
            let (cs, sn) = (theta.cos(), theta.sin());
            vec![
                pt(*c),
                pt([c[0] + a * cs, c[1] + a * sn]),
                pt([c[0] - b * sn, c[1] + b * cs]),
                pt([c[0] - a * cs, c[1] - a * sn]),
                pt([c[0] + b * sn, c[1] - b * cs]),
            ]
        }
        EditShape::Curve { nodes, .. } => nodes.iter().map(|q| pt(*q)).collect(),
    }
}

/// The ellipse `s` taken through the affine map `f` (its centre, its axes, and the stretch it's
/// drawn along going with them); anything else as it is.
pub fn ellipse_mapped(s: &EditShape, f: impl Fn(Pt) -> Pt) -> EditShape {
    let EditShape::Ellipse {
        c,
        a,
        b,
        theta,
        circle,
        pressure,
        start,
        sweep,
        solid,
    } = s
    else {
        return s.clone();
    };
    let (cs, sn) = (theta.cos() as f32, theta.sin() as f32);
    let c0 = pt(*c);
    let c1 = f(c0);
    let u = sub(f(add(c0, mul((cs, sn), *a as f32))), c1);
    let v = sub(f(add(c0, mul((-sn, cs), *b as f32))), c1);
    let (na, nb, nt, ns, nw) = principal(u, v, *start as f32, *sweep as f32);
    EditShape::Ellipse {
        c: [c1.0 as f64, c1.1 as f64],
        a: na as f64,
        b: nb as f64,
        theta: nt as f64,
        circle: *circle && (na - nb).abs() < 0.01 * na.max(nb).max(1.0),
        pressure: *pressure,
        start: ns as f64,
        sweep: nw as f64,
        solid: *solid,
    }
}

/// A point turned in 15° steps about `from`.
fn snap_angle(from: Pt, p: Pt) -> Pt {
    let (dx, dy) = (p.0 - from.0, p.1 - from.1);
    let len = dx.hypot(dy);
    let step = std::f32::consts::PI / 12.0;
    let a = (dy.atan2(dx) / step).round() * step;
    (from.0 + len * a.cos(), from.1 + len * a.sin())
}

/// The shape with handle `i` dragged to `p`. With `shift`: a rectangle's corner keeps its
/// proportions, a line's point turns in 15° steps from the point before it, an ellipse
/// keeps its proportions and turns in 15° steps.
pub fn move_handle(s: &EditShape, i: usize, p: Pt, shift: bool) -> EditShape {
    let out = moved_handle(s, i, p, shift);
    // (a curve's corners point their controls at the anchors either side, wherever those are)
    match &out {
        EditShape::Curve { anchors, .. } => {
            let corners: Vec<usize> = (0..anchors.len()).filter(|&k| anchors[k] == 2).collect();
            corners.into_iter().fold(out, |o, k| set_anchor(&o, k, 2))
        }
        _ => out,
    }
}

fn moved_handle(s: &EditShape, i: usize, p: Pt, shift: bool) -> EditShape {
    let q = [p.0 as f64, p.1 as f64];
    if !s.is_whole() && matches!(s, EditShape::Ellipse { .. }) {
        return move_arc_handle(s, i, p);
    }
    let mut out = s.clone();
    match &mut out {
        EditShape::Poly {
            pts,
            closed,
            rect,
            smooth,
            ..
        } => {
            let n = pts.len();
            // a side's middle: the side moves (a rectangle's straight out or in, so it stays one)
            if *closed && !*smooth && n >= 3 && (n..2 * n).contains(&i) {
                let side = i - n;
                let (a, b) = (pts[side], pts[(side + 1) % n]);
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let mut by = [q[0] - mid[0], q[1] - mid[1]];
                if *rect && n == 4 {
                    // (along the side's normal only)
                    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                    let l = ex.hypot(ey).max(1e-9);
                    let (nx, ny) = (-ey / l, ex / l);
                    let k = by[0] * nx + by[1] * ny;
                    by = [nx * k, ny * k];
                }
                for k in [side, (side + 1) % n] {
                    pts[k] = [pts[k][0] + by[0], pts[k][1] + by[1]];
                }
                return out;
            }
            if i >= n {
                return out;
            }
            if shift && *closed && n == 4 {
                // the same proportions: scaled about the opposite corner, along its diagonal
                let o = pts[(i + 2) % 4];
                let (dx, dy) = (pts[i][0] - o[0], pts[i][1] - o[1]);
                let l2 = dx * dx + dy * dy;
                if l2 < 1e-9 {
                    return out;
                }
                let k = ((q[0] - o[0]) * dx + (q[1] - o[1]) * dy) / l2;
                if k.abs() < 0.02 {
                    return out;
                }
                for v in pts.iter_mut() {
                    *v = [o[0] + (v[0] - o[0]) * k, o[1] + (v[1] - o[1]) * k];
                }
                return out;
            }
            let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            if *closed && n == 4 && *rect {
                // a rectangle stays one: the opposite corner stays put, the corners either
                // side slide along their sides; a square stays square (grows along its
                // diagonal)
                let o = pts[(i + 2) % 4];
                let (na, nb) = (pts[(i + 1) % 4], pts[(i + 3) % 4]);
                let (la, lb) = (d(na, o), d(nb, o));
                if la < 1e-6 || lb < 1e-6 {
                    return out;
                }
                let ua = [(na[0] - o[0]) / la, (na[1] - o[1]) / la];
                let ub = [(nb[0] - o[0]) / lb, (nb[1] - o[1]) / lb];
                let dv = [q[0] - o[0], q[1] - o[1]];
                let (mut sa, mut sb) =
                    (dv[0] * ua[0] + dv[1] * ua[1], dv[0] * ub[0] + dv[1] * ub[1]);
                let square = (la - lb).abs() <= 0.01 * la.max(lb);
                if square {
                    let m = (sa.abs() + sb.abs()) / 2.0;
                    (sa, sb) = (m.copysign(sa), m.copysign(sb));
                }
                if sa.abs() < 2.0 || sb.abs() < 2.0 {
                    return out;
                }
                let a2 = [o[0] + ua[0] * sa, o[1] + ua[1] * sa];
                let b2 = [o[0] + ub[0] * sb, o[1] + ub[1] * sb];
                pts[(i + 1) % 4] = a2;
                pts[(i + 3) % 4] = b2;
                pts[i] = [a2[0] + b2[0] - o[0], a2[1] + b2[1] - o[1]];
                return out;
            }
            if *closed && (n == 3 || n >= 5) {
                // an even triangle, a regular polygon or an even star stays even: it turns
                // and grows about its middle as the corner follows the pen
                if is_perfect(s) {
                    let c = centre(pts);
                    let r0 = d(pts[i], c);
                    let r1 = d(q, c);
                    if r0 < 1e-6 || r1 < 2.0 {
                        return out;
                    }
                    let k = r1 / r0;
                    let rot = (q[1] - c[1]).atan2(q[0] - c[0])
                        - (pts[i][1] - c[1]).atan2(pts[i][0] - c[0]);
                    let (sn, cs) = (rot.sin(), rot.cos());
                    for v in pts.iter_mut() {
                        let (x, y) = ((v[0] - c[0]) * k, (v[1] - c[1]) * k);
                        *v = [c[0] + x * cs - y * sn, c[1] + x * sn + y * cs];
                    }
                    return out;
                }
            }
            let to = if shift && n > 1 {
                let prev = pts[if i > 0 {
                    i - 1
                } else if *closed {
                    n - 1
                } else {
                    1
                }];
                let r = snap_angle(pt(prev), p);
                [r.0 as f64, r.1 as f64]
            } else {
                q
            };
            pts[i] = to;
        }
        EditShape::Ellipse {
            c,
            a,
            b,
            theta,
            circle,
            ..
        } => {
            if i == 0 {
                *c = q;
                return out;
            }
            if i > 4 {
                return out;
            }
            // an axis's end (ProCraft's): the opposite end stays, the centre half way between
            // them, the other axis keeping its length at a right angle (a circle so dragged is
            // an ellipse; with Shift it keeps its proportions, and turns in 15° steps)
            let h = handles(s);
            let fixed = h[1 + (i + 1) % 4];
            let to = if shift { snap_angle(fixed, p) } else { p };
            let axis = mul(sub(to, fixed), 0.5);
            let r = len(axis) as f64;
            if r < 0.5 {
                return out;
            }
            let centre = add(fixed, axis);
            *c = [centre.0 as f64, centre.1 as f64];
            let dir = unit(axis);
            if i % 2 == 1 {
                // (the first axis: its ends are 1 and 3, 3 pointing back)
                let d = if i == 1 { dir } else { mul(dir, -1.0) };
                *theta = (d.1 as f64).atan2(d.0 as f64);
                let old = *a;
                *a = r;
                if shift {
                    *b *= r / old.max(1e-6);
                }
            } else {
                // (the second: 2 and 4; it lies a quarter turn on from the first)
                let d = if i == 2 { dir } else { mul(dir, -1.0) };
                *theta = (-(d.0 as f64)).atan2(d.1 as f64);
                let old = *b;
                *b = r;
                if shift {
                    *a *= r / old.max(1e-6);
                }
            }
            *circle = *circle && shift;
        }
        EditShape::Curve {
            nodes,
            anchors,
            closed,
            ..
        } => {
            let n = nodes.len();
            if i >= n {
                return out;
            }
            let old = nodes[i];
            let last = n - 1;
            if i.is_multiple_of(3) {
                // an anchor takes its controls along (a closed curve's first is its last too)
                let by = [q[0] - old[0], q[1] - old[1]];
                let mut moved: Vec<usize> = vec![i];
                if i > 0 {
                    moved.push(i - 1);
                }
                if i < last {
                    moved.push(i + 1);
                }
                if *closed && (i == 0 || i == last) {
                    moved = vec![0, 1, last - 1, last];
                }
                for k in moved {
                    nodes[k] = [nodes[k][0] + by[0], nodes[k][1] + by[1]];
                }
                return out;
            }
            nodes[i] = q;
            // a control of a smooth anchor takes the one the other side with it, mirrored
            let anchor = if i % 3 == 1 { i - 1 } else { i + 1 };
            let pair = if i % 3 == 1 {
                i.checked_sub(2).or((*closed).then(|| last - 1))
            } else {
                Some(i + 2)
                    .filter(|&k| k <= last)
                    .or((*closed).then_some(1))
            };
            let smooth = anchors.get(anchor / 3).is_none_or(|a| *a == 0);
            if smooth && let Some(k) = pair {
                let c = nodes[anchor];
                nodes[k] = [2.0 * c[0] - q[0], 2.0 * c[1] - q[1]];
            }
        }
    }
    out
}

/// A curve's anchor `k` in another of its ways (ProCraft's `set_anchor`), its controls
/// following: broken leaves them where they are; a corner turns each along its own span, a
/// third of the way to the next anchor; smooth sets them mirrored either side again, along the
/// way through.
pub fn set_anchor(s: &EditShape, k: usize, way: u8) -> EditShape {
    let mut out = s.clone();
    let EditShape::Curve {
        nodes,
        anchors,
        closed,
        ..
    } = &mut out
    else {
        return out;
    };
    let last = nodes.len() - 1;
    let count = anchors.len();
    let k = if *closed && k == count - 1 { 0 } else { k };
    if k >= count {
        return out;
    }
    let at = 3 * k;
    let (before_at, back_at) = if *closed && at == 0 {
        (last.checked_sub(3), last.checked_sub(1))
    } else {
        (at.checked_sub(3), at.checked_sub(1))
    };
    let here = pt(nodes[at]);
    let before = before_at.map_or(here, |i| pt(nodes[i]));
    let after = nodes.get(at + 3).map_or(here, |q| pt(*q));
    anchors[k] = way;
    if *closed && k == 0 {
        anchors[count - 1] = way;
    }
    let (back, ahead) = match way {
        1 => return out,
        2 => (
            add(here, mul(unit(sub(before, here)), dist(here, before) / 3.0)),
            add(here, mul(unit(sub(after, here)), dist(here, after) / 3.0)),
        ),
        _ => {
            let was_back = back_at.map_or(here, |i| pt(nodes[i]));
            let was_ahead = nodes.get(at + 1).map_or(here, |q| pt(*q));
            let mut way = unit(add(unit(sub(was_ahead, here)), unit(sub(here, was_back))));
            let mut reach = (dist(here, was_ahead) + dist(here, was_back)) * 0.5;
            if len(way) <= 0.5 || reach <= 0.5 {
                // folded onto the anchor: along the anchors either side instead
                way = unit(sub(after, before));
                reach = dist(here, after).max(dist(here, before)) / 3.0;
            }
            if len(way) <= 0.5 || reach <= 0.5 {
                return out;
            }
            (sub(here, mul(way, reach)), add(here, mul(way, reach)))
        }
    };
    let q = |p: Pt| [p.0 as f64, p.1 as f64];
    if let Some(i) = back_at {
        nodes[i] = q(back);
    }
    if at < last {
        nodes[at + 1] = q(ahead);
    }
    out
}

/// A tap on a curve's anchor (node `i`): its way goes round, smooth → broken → corner →
/// smooth. None for a node that's no anchor.
pub fn cycle_anchor(s: &EditShape, i: usize) -> Option<EditShape> {
    let EditShape::Curve {
        anchors, closed, ..
    } = s
    else {
        return None;
    };
    if !i.is_multiple_of(3) {
        return None;
    }
    let k = i / 3;
    let k = if *closed && k == anchors.len() - 1 {
        0
    } else {
        k
    };
    let now = *anchors.get(k)?;
    Some(set_anchor(s, k, (now + 1) % 3))
}

/// An arc's handle dragged (ProCraft's): its start or end takes the whole arc with it, turned
/// and sized about the other end; its middle bends it, its ends staying put.
fn move_arc_handle(s: &EditShape, i: usize, p: Pt) -> EditShape {
    let h = handles(s);
    let (start, middle, end) = (h[0], h[1], h[2]);
    if i != 1 {
        let (moving, other) = if i == 0 { (start, end) } else { (end, start) };
        if dist(p, other) < 1.0 {
            return s.clone();
        }
        let (k, r) = follow(other, moving, p, false);
        return transform(s, other, k, r);
    }
    // every point goes by as much as it stands off the line between the ends, which leaves an
    // ellipse an ellipse; a middle on that line would flatten it for good
    let across = unit((start.1 - end.1, end.0 - start.0));
    let (was, now) = (dot(sub(middle, start), across), dot(sub(p, start), across));
    if was.abs() < 1e-3 || now.abs() < 1.0 {
        return s.clone();
    }
    let by = sub(p, middle);
    ellipse_mapped(s, |q| add(q, mul(by, dot(sub(q, start), across) / was)))
}

/// The middle of a closed shape's corners.
fn centre(pts: &[[f64; 2]]) -> [f64; 2] {
    let n = pts.len().max(1) as f64;
    [
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    ]
}

/// A star's corners (in and out by turns, 10 or more): which of the first two is an outer
/// point (0 or 1); None for any other shape.
pub fn star_of(pts: &[[f64; 2]]) -> Option<usize> {
    let n = pts.len();
    if n < 10 || !n.is_multiple_of(2) {
        return None;
    }
    let c = centre(pts);
    let r: Vec<f64> = pts
        .iter()
        .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
        .collect();
    [0usize, 1].into_iter().find(|&o| {
        (0..n / 2).all(|k| {
            let i = 2 * k + 1 - o;
            r[i] < 0.8 * r[(i + n - 1) % n].min(r[(i + 1) % n])
        })
    })
}

/// Whether a shape is in its perfect form already (a circle, a square, an even triangle, a
/// regular polygon, an even star, a line at 15°).
pub fn is_perfect(s: &EditShape) -> bool {
    if let EditShape::Ellipse { circle: true, .. } = s {
        return true;
    }
    let (a, b) = (handles(s), handles(&perfect(s)));
    a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| dist(*p, *q) < 0.75)
}

/// The perfect form (Procreate: tap with another finger while holding; here Shift): an
/// ellipse becomes a circle, a rectangle a square, a triangle an even one, a line goes to
/// the nearest 15°. Centres stay where they are.
pub fn perfect(s: &EditShape) -> EditShape {
    let mut out = s.clone();
    match &mut out {
        EditShape::Ellipse { a, b, circle, .. } => {
            let r = (*a + *b) / 2.0;
            (*a, *b, *circle) = (r, r, true);
        }
        EditShape::Curve { .. } => {}
        EditShape::Poly {
            pts, closed, rect, ..
        } => {
            let n = pts.len();
            if !*closed && n == 2 {
                let r = snap_angle(pt(pts[0]), pt(pts[1]));
                pts[1] = [r.0 as f64, r.1 as f64];
            } else if *closed && n == 4 {
                *rect = true;
                // a square the rectangle's way round: its first side's direction, the
                // sides' mean length, about the same middle
                let c = [
                    pts.iter().map(|p| p[0]).sum::<f64>() / 4.0,
                    pts.iter().map(|p| p[1]).sum::<f64>() / 4.0,
                ];
                let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
                let side =
                    (d(pts[0], pts[1]) + d(pts[1], pts[2]) + d(pts[2], pts[3]) + d(pts[3], pts[0]))
                        / 4.0;
                let ang = (pts[1][1] - pts[0][1]).atan2(pts[1][0] - pts[0][0]);
                let (u, v) = ([ang.cos(), ang.sin()], [-ang.sin(), ang.cos()]);
                // (turning the same way as drawn)
                let cross = (pts[1][0] - pts[0][0]) * (pts[2][1] - pts[1][1])
                    - (pts[1][1] - pts[0][1]) * (pts[2][0] - pts[1][0]);
                let sv = if cross >= 0.0 { 1.0 } else { -1.0 };
                let h = side / 2.0;
                for (k, (a, b)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .iter()
                    .enumerate()
                {
                    let (a, b) = (a * h, b * h * sv);
                    pts[k] = [c[0] + a * u[0] + b * v[0], c[1] + a * u[1] + b * v[1]];
                }
            } else if *closed && (n == 3 || n >= 5) {
                // an even triangle, a regular polygon, or an even star (its outer points on
                // one circle, its inner ones on another, evenly round): about the middle,
                // from the first corner's direction, the way round it was drawn
                let c = centre(pts);
                let rad = |p: &[f64; 2]| (p[0] - c[0]).hypot(p[1] - c[1]);
                let a0 = (pts[0][1] - c[1]).atan2(pts[0][0] - c[0]);
                let a1 = (pts[1][1] - c[1]).atan2(pts[1][0] - c[0]);
                let way = if (a1 - a0).sin() >= 0.0 { 1.0 } else { -1.0 };
                let radii: Vec<f64> = match star_of(pts) {
                    Some(first_out) => {
                        let mean = |o: usize| {
                            pts.iter().skip(o).step_by(2).map(rad).sum::<f64>() / (n / 2) as f64
                        };
                        let (outer, inner) = (mean(first_out), mean(1 - first_out));
                        (0..n)
                            .map(|k| if k % 2 == first_out { outer } else { inner })
                            .collect()
                    }
                    None => vec![pts.iter().map(rad).sum::<f64>() / n as f64; n],
                };
                for (k, v) in pts.iter_mut().enumerate() {
                    let a = a0 + way * k as f64 * std::f64::consts::TAU / n as f64;
                    *v = [c[0] + radii[k] * a.cos(), c[1] + radii[k] * a.sin()];
                }
            }
        }
    }
    out
}

/// Where a held snapped shape turns and grows from (Procreate: keep holding after the
/// snap and drag): a line's or curve's start, a closed shape's middle.
pub fn pivot(s: &EditShape) -> Pt {
    match s {
        EditShape::Ellipse { start, .. } if !s.is_whole() => ellipse_at(s, *start),
        EditShape::Ellipse { c, .. } => (c[0] as f32, c[1] as f32),
        EditShape::Curve { nodes, .. } => nodes.first().map_or((0.0, 0.0), |p| pt(*p)),
        EditShape::Poly { pts, closed, .. } => {
            if *closed {
                let n = pts.len().max(1) as f64;
                (
                    (pts.iter().map(|p| p[0]).sum::<f64>() / n) as f32,
                    (pts.iter().map(|p| p[1]).sum::<f64>() / n) as f32,
                )
            } else {
                pts.first()
                    .map_or((0.0, 0.0), |p| (p[0] as f32, p[1] as f32))
            }
        }
    }
}

/// The shape grown by `scale` and turned by `rot` (radians) about `pivot`.
pub fn transform(s: &EditShape, pivot: Pt, scale: f32, rot: f32) -> EditShape {
    let (c, k) = ((pivot.0 as f64, pivot.1 as f64), scale.max(0.02) as f64);
    let (sn, cs) = ((rot as f64).sin(), (rot as f64).cos());
    let map = |p: [f64; 2]| {
        let (dx, dy) = ((p[0] - c.0) * k, (p[1] - c.1) * k);
        [c.0 + dx * cs - dy * sn, c.1 + dx * sn + dy * cs]
    };
    let mut out = s.clone();
    match &mut out {
        EditShape::Ellipse {
            c: cc, a, b, theta, ..
        } => {
            *cc = map(*cc);
            *a *= k;
            *b *= k;
            *theta += rot as f64;
        }
        EditShape::Poly { pts, .. } | EditShape::Curve { nodes: pts, .. } => {
            for p in pts.iter_mut() {
                *p = map(*p);
            }
        }
    }
    out
}

/// The shape moved by (`dx`, `dy`).
pub fn translated(s: &EditShape, dx: f32, dy: f32) -> EditShape {
    let (dx, dy) = (dx as f64, dy as f64);
    let mut out = s.clone();
    match &mut out {
        EditShape::Ellipse { c, .. } => *c = [c[0] + dx, c[1] + dy],
        EditShape::Poly { pts, .. } | EditShape::Curve { nodes: pts, .. } => {
            for p in pts.iter_mut() {
                *p = [p[0] + dx, p[1] + dy];
            }
        }
    }
    out
}

/// Whether `p` is within `r` of the shape's outline.
pub fn on_outline(s: &EditShape, p: Pt, r: f32) -> bool {
    shape_path(s)
        .windows(2)
        .any(|w| seg_dist(p, w[0], w[1]) <= r)
}

/// Whether a drag on its outline turns and sizes it (Edit's way); a line and straight pieces
/// only move.
pub fn turns_from_outline(s: &EditShape) -> bool {
    !matches!(kind_of(s), Kind::Line | Kind::Polyline)
}

/// How a held snapped shape follows the pen: from where the pen was at the snap to where it
/// is now, the scale and turn about `pivot` (`steps`: the turn in 15° steps).
pub fn follow(pivot: Pt, from: Pt, to: Pt, steps: bool) -> (f32, f32) {
    let d0 = dist(pivot, from);
    if d0 < 2.0 {
        return (1.0, 0.0);
    }
    let scale = dist(pivot, to) / d0;
    let mut rot =
        (to.1 - pivot.1).atan2(to.0 - pivot.0) - (from.1 - pivot.1).atan2(from.0 - pivot.0);
    if steps {
        let st = 15f32.to_radians();
        rot = (rot / st).round() * st;
    }
    (scale, rot)
}

/// The Edit shape bar's choices for a shape (the current app's): Straight / Curved for one
/// with corners, and its loose and perfect forms (Ellipse / Circle, Rectangle / Square,
/// Triangle / Even triangle, Line / Line at 15°). Each: its name, the action it asks for,
/// whether it's the one now.
/// The bar's other kinds for a shape (`alts`, as it snapped: a quadrilateral's rectangle and
/// ellipse, an arc's line…), each fitted again to the stroke when picked. An open stroke's
/// line, corners and curve are on the bar already (Straight / Corners / Curved).
pub fn kind_choices(s: &EditShape, alts: &[Kind]) -> Vec<(&'static str, &'static str, bool)> {
    let open_poly = matches!(s, EditShape::Poly { closed: false, .. });
    let now = kind_of(s);
    alts.iter()
        .filter(|k| {
            **k != now && !(open_poly && matches!(k, Kind::Line | Kind::Polyline | Kind::Curve))
        })
        .map(|k| (k.label(), k.action(), false))
        .collect()
}

/// Everything on the Edit shape bar, in order: the other kinds ([`kind_choices`]), then
/// [`bar_choices`]; and how many of the first are kinds.
pub fn all_bar_choices(
    s: &EditShape,
    kept: Option<&EditShape>,
    solid: bool,
    alts: &[Kind],
) -> (Vec<(&'static str, &'static str, bool)>, usize) {
    let mut v = kind_choices(s, alts);
    let n = v.len();
    v.extend(bar_choices(s, kept, solid));
    (v, n)
}

pub fn bar_choices(
    s: &EditShape,
    kept: Option<&EditShape>,
    solid: bool,
) -> Vec<(&'static str, &'static str, bool)> {
    let mut v = Vec::new();
    let is_perfect = is_perfect(s);
    match s {
        EditShape::Ellipse { circle, .. } => {
            let (loose, round) = if s.is_whole() {
                ("Ellipse", "Circle")
            } else {
                ("Arc", "Round arc")
            };
            v.push((loose, "Shape: free", !*circle && !is_perfect));
            v.push((round, "Shape: perfect", *circle || is_perfect));
        }
        // a curve: one straight line, straight between its bends, or the curve
        EditShape::Curve { closed: false, .. } => {
            v.push(("Straight", "Shape: line", false));
            v.push(("Corners", "Shape: straight", false));
            v.push(("Curved", "Shape: curved", true));
        }
        EditShape::Curve { .. } => {}
        EditShape::Poly {
            pts,
            closed,
            smooth,
            rect,
            ..
        } => {
            let n = pts.len();
            if !*closed && n >= 3 {
                // an open stroke: one straight line end to end, straight between its
                // corners, or a smooth curve through them
                v.push(("Straight", "Shape: line", false));
                v.push(("Corners", "Shape: straight", !*smooth));
                v.push(("Curved", "Shape: curved", *smooth));
            } else if !*closed && n == 2 && kept.is_some() {
                // (made straight from a curve: back to it, either way)
                v.push(("Straight", "Shape: line", true));
                v.push(("Corners", "Shape: straight", false));
                v.push(("Curved", "Shape: curved", false));
            } else if n >= 3 {
                v.push(("Straight", "Shape: straight", !*smooth));
                v.push(("Curved", "Shape: curved", *smooth));
            }
            let pair = match (*closed, n) {
                (false, 2) => Some(("Line", "Line at 15°")),
                (true, 3) => Some(("Triangle", "Even triangle")),
                (true, 4) if *rect => Some(("Rectangle", "Square")),
                (true, 4) => Some(("Quad", "Square")),
                (true, _) if star_of(pts).is_some() => Some(("Star", "Even star")),
                (true, 5) => Some(("Pentagon", "Even pentagon")),
                (true, 6) => Some(("Hexagon", "Even hexagon")),
                (true, 7) => Some(("Heptagon", "Even heptagon")),
                (true, 8) => Some(("Octagon", "Even octagon")),
                _ => None,
            };
            if let Some((a, b)) = pair {
                v.push((a, "Shape: free", !is_perfect));
                v.push((b, "Shape: perfect", is_perfect));
            }
        }
    }
    // its 3D form (Box, Pyramid, Cylinder, Prism), and Flat to go back
    if let Some(name) = super::solid::name(s) {
        if solid {
            v.push(("Flat", "Shape: flat", false));
        }
        v.push((name, "Shape: solid", solid));
    }
    v
}

/// "Straight" on an open stroke: one straight line from its first point to its last.
pub fn as_line(s: &EditShape) -> Option<EditShape> {
    match s {
        EditShape::Curve {
            nodes,
            closed: false,
            pressure,
            ..
        } if nodes.len() >= 4 => Some(EditShape::Poly {
            pts: vec![nodes[0], nodes[nodes.len() - 1]],
            closed: false,
            smooth: false,
            pressure: *pressure,
            rect: false,
            solid: None,
        }),
        EditShape::Poly {
            pts,
            closed: false,
            pressure,
            ..
        } if pts.len() >= 3 => Some(EditShape::Poly {
            pts: vec![pts[0], pts[pts.len() - 1]],
            closed: false,
            smooth: false,
            pressure: *pressure,
            rect: false,
            solid: None,
        }),
        _ => None,
    }
}

/// A bar choice applied (`what`: "straight", "curved", "free", "perfect"); None when it
/// changes nothing. ("free" can only loosen an ellipse: a perfect square stays one until
/// its corners are dragged.)
pub fn bar_apply(s: &EditShape, what: &str) -> Option<EditShape> {
    let mut out = s.clone();
    match (what, &mut out) {
        ("straight", EditShape::Poly { smooth, .. }) => *smooth = false,
        ("curved", EditShape::Poly { smooth, pts, .. }) if pts.len() >= 3 => *smooth = true,
        ("perfect", _) => out = perfect(s),
        ("free", EditShape::Ellipse { circle, .. }) => *circle = false,
        _ => return None,
    }
    (out != *s).then_some(out)
}

/// The bar's loose choice (Ellipse, Rectangle, Triangle, Star, Line…) on a shape in its
/// perfect form: with `kept` (the shape as it was before its perfect form was picked) its
/// proportions come back where the shape is now (moved, turned, resized since); without, it's
/// stretched a quarter one way and squeezed the other (a line turned 7°), so the change shows.
/// None when it's loose already.
pub fn loosen(s: &EditShape, kept: Option<&EditShape>) -> Option<EditShape> {
    if let EditShape::Ellipse {
        c,
        a,
        b,
        theta,
        pressure,
        circle,
        start,
        sweep,
        solid,
    } = *s
    {
        // (an ellipse already: only its circle mark goes)
        if (a - b).abs() > 0.01 * a.max(b) {
            return circle.then(|| bar_apply(s, "free")).flatten();
        }
        let r = (a + b) / 2.0;
        // (the kept ellipse's axes, as much bigger or smaller as the circle is now than the
        // one it made: exactly it again when the circle hasn't changed size)
        let (na, nb) = match kept {
            Some(EditShape::Ellipse { a: ka, b: kb, .. }) if *ka > 0.0 && *kb > 0.0 => {
                let k = r / ((ka + kb) / 2.0);
                (ka * k, kb * k)
            }
            _ => (r * 1.25, r / 1.25),
        };
        return Some(EditShape::Ellipse {
            c,
            a: na,
            b: nb,
            theta,
            circle: false,
            pressure,
            start,
            sweep,
            solid,
        });
    }
    let EditShape::Poly { pts, closed, .. } = s else {
        return None;
    };
    if !is_perfect(s) {
        return None;
    }
    let n = pts.len();
    let mut out = s.clone();
    let EditShape::Poly { pts: to, .. } = &mut out else {
        return None;
    };
    match kept {
        // the kept shape, put where this one is (the best fit of turn, size and place)
        Some(EditShape::Poly {
            pts: kp,
            closed: kc,
            ..
        }) if *kc == *closed && kp.len() == n && kept.is_some_and(|k| !is_perfect(k)) => {
            let Some(EditShape::Poly { pts: pp, .. }) = kept.map(perfect) else {
                return None;
            };
            let (zc, wc) = (centre(&pp), centre(pts));
            let (mut re, mut im, mut nn) = (0.0, 0.0, 0.0);
            for (z, w) in pp.iter().zip(pts.iter()) {
                let (zx, zy) = (z[0] - zc[0], z[1] - zc[1]);
                let (wx, wy) = (w[0] - wc[0], w[1] - wc[1]);
                // w · conj(z)
                re += wx * zx + wy * zy;
                im += wy * zx - wx * zy;
                nn += zx * zx + zy * zy;
            }
            if nn < 1e-9 {
                return None;
            }
            let (ar, ai) = (re / nn, im / nn);
            for (v, k) in to.iter_mut().zip(kp.iter()) {
                let (x, y) = (k[0] - zc[0], k[1] - zc[1]);
                *v = [wc[0] + ar * x - ai * y, wc[1] + ai * x + ar * y];
            }
        }
        _ if !*closed && n == 2 => {
            // a line: turned 7° about its start
            let (sn, cs) = (7f64.to_radians().sin(), 7f64.to_radians().cos());
            let (dx, dy) = (pts[1][0] - pts[0][0], pts[1][1] - pts[0][1]);
            to[1] = [pts[0][0] + dx * cs - dy * sn, pts[0][1] + dx * sn + dy * cs];
        }
        _ if *closed => {
            // stretched along its first side (a rectangle) or its first corner's direction
            let c = centre(pts);
            let (ux, uy) = if n == 4 {
                (pts[1][0] - pts[0][0], pts[1][1] - pts[0][1])
            } else {
                (pts[0][0] - c[0], pts[0][1] - c[1])
            };
            let l = ux.hypot(uy);
            if l < 1e-9 {
                return None;
            }
            let (ux, uy) = (ux / l, uy / l);
            for v in to.iter_mut() {
                let (x, y) = (v[0] - c[0], v[1] - c[1]);
                let (along, across) = (x * ux + y * uy, -x * uy + y * ux);
                let (along, across) = (along * 1.25, across * 0.8);
                *v = [
                    c[0] + along * ux - across * uy,
                    c[1] + along * uy + across * ux,
                ];
            }
        }
        _ => return None,
    }
    (out != *s).then_some(out)
}

/// Its pressure.
pub fn pressure(s: &EditShape) -> f32 {
    s.pressure() as f32
}

// ---- 3D forms from a flat shape: its front face, and one more stroke for what shows of the
// rest (the back edges and the sides), drawn from `depth`, the back's offset ----

/// What a flat shape becomes in 3D on the bar (a box, a prism, a pyramid, a cylinder); None
/// for one with no 3D form.
pub fn solid_name(s: &EditShape) -> Option<&'static str> {
    match s {
        EditShape::Ellipse { .. } if s.is_whole() => Some("Cylinder"),
        EditShape::Poly {
            pts,
            closed: true,
            smooth: false,
            ..
        } => match pts.len() {
            3 => Some("Pyramid"),
            4 => Some("Box"),
            5..=8 if star_of(pts).is_none() => Some("Prism"),
            _ => None,
        },
        _ => None,
    }
}

/// Where its 3D form's depth starts: the front's middle (the depth handle sits `depth` from
/// it).
pub fn solid_origin(s: &EditShape) -> Pt {
    match s {
        EditShape::Ellipse { c, .. } => pt(*c),
        EditShape::Poly { pts, .. } | EditShape::Curve { nodes: pts, .. } => pt(centre(pts)),
    }
}

/// A first depth that reads as 3D: up and to the right, about a third of its size (a
/// cylinder: along its short axis, down, one and a half times as long as it's wide).
pub fn solid_depth(s: &EditShape) -> (f64, f64) {
    match s {
        EditShape::Ellipse { a, b, theta, .. } => {
            // (the short axis; a circle: straight down)
            let (dx, dy) = if (a - b).abs() <= 0.05 * a.max(*b) {
                (0.0, 1.0)
            } else if a > b {
                (-theta.sin(), theta.cos())
            } else {
                (theta.cos(), theta.sin())
            };
            let (dx, dy) = if dy < 0.0 { (-dx, -dy) } else { (dx, dy) };
            let len = 1.5 * a.max(*b);
            (dx * len, dy * len)
        }
        EditShape::Poly { pts, .. } | EditShape::Curve { nodes: pts, .. } => {
            let c = centre(pts);
            let r = pts
                .iter()
                .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
                .fold(0.0, f64::max);
            (0.55 * r, -0.4 * r)
        }
    }
}

/// The 3D form's second stroke: what shows of it besides the front (one line, the pen never
/// lifting), for the back offset by `depth`. Empty when nothing more shows.
pub fn solid_back(s: &EditShape, depth: (f64, f64)) -> Vec<Pt> {
    let (dx, dy) = depth;
    if dx.hypot(dy) < 1.0 {
        return Vec::new();
    }
    let off = |p: [f64; 2]| (p[0] + dx) as f32;
    let back = |p: [f64; 2]| (off(p), (p[1] + dy) as f32);
    match s {
        EditShape::Curve { .. } => Vec::new(),
        EditShape::Poly { pts, .. } if pts.len() == 3 => {
            // a pyramid: the triangle its front face, its top the apex; a base corner goes
            // back, joined to the apex: the base's back edge and the side face's
            let apex = (0..3)
                .min_by(|&i, &j| pts[i][1].total_cmp(&pts[j][1]))
                .unwrap_or(0);
            let (b1, b2) = (pts[(apex + 1) % 3], pts[(apex + 2) % 3]);
            let mid = [(b1[0] + b2[0]) / 2.0, (b1[1] + b2[1]) / 2.0];
            let toward = |b: [f64; 2]| (b[0] - mid[0]) * dx + (b[1] - mid[1]) * dy;
            let corner = if toward(b1) >= toward(b2) { b1 } else { b2 };
            vec![pt(corner), back(corner), pt(pts[apex])]
        }
        EditShape::Poly { pts, .. } => {
            // a box or a prism: the sides facing the depth's way show; their back edges and
            // the edges going back, round from the first showing side to the last
            let n = pts.len();
            let c = centre(pts);
            let shows = |i: usize| {
                let (a, b) = (pts[i], pts[(i + 1) % n]);
                // (the side's outward normal, from the middle)
                let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                let (mut nx, mut ny) = (ey, -ex);
                let m = [(a[0] + b[0]) / 2.0 - c[0], (a[1] + b[1]) / 2.0 - c[1]];
                if nx * m[0] + ny * m[1] < 0.0 {
                    (nx, ny) = (-nx, -ny);
                }
                nx * dx + ny * dy > 1e-9
            };
            let on: Vec<bool> = (0..n).map(shows).collect();
            let Some(first) = (0..n).find(|&i| on[i] && !on[(i + n - 1) % n]) else {
                return Vec::new();
            };
            let mut path = vec![pt(pts[first]), back(pts[first])];
            let mut i = first;
            while on[i] {
                let j = (i + 1) % n;
                path.push(back(pts[j]));
                i = j;
                if i == first {
                    break;
                }
            }
            path.push(pt(pts[i]));
            path
        }
        EditShape::Ellipse { c, a, b, theta, .. } => {
            // a cylinder: the front cap is the ellipse; the sides run back from where the
            // ellipse turns along the depth, and the back cap's far half joins them
            let (cs, sn) = (theta.cos(), theta.sin());
            let (lx, ly) = (dx * cs + dy * sn, -dx * sn + dy * cs);
            let at = |t: f64| {
                let (u, v) = (a * t.cos(), b * t.sin());
                [c[0] + u * cs - v * sn, c[1] + u * sn + v * cs]
            };
            let t1 = (-b * lx).atan2(a * ly);
            // (the far half: the way round whose middle lies along the depth)
            let mid = t1 + std::f64::consts::FRAC_PI_2;
            let way = if a * mid.cos() * lx + b * mid.sin() * ly >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let mut path = vec![pt(at(t1))];
            for k in 0..=36 {
                let t = t1 + way * std::f64::consts::PI * k as f64 / 36.0;
                path.push(back(at(t)));
            }
            path.push(pt(at(t1 + way * std::f64::consts::PI)));
            path
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape a stroke snaps to, at the usual zoom.
    fn recognise(p: &[Pt]) -> Option<Shape> {
        super::recognise(p, END_HOOK_PX)
    }

    /// A stroke going round `corners` (closed), a few points per side, with a little wobble.
    fn drawn(corners: &[Pt]) -> Vec<Pt> {
        let mut out = Vec::new();
        let n = corners.len();
        for i in 0..=n {
            let (a, b) = (corners[i % n], corners[(i + 1) % n]);
            for k in 0..12 {
                if i == n && k > 0 {
                    break;
                }
                let t = k as f32 / 12.0;
                let w = ((i * 12 + k) as f32 * 1.7).sin() * 1.2;
                out.push((a.0 + (b.0 - a.0) * t + w, a.1 + (b.1 - a.1) * t - w));
            }
        }
        out
    }

    fn regular(n: usize, r: f32, inner: Option<f32>) -> Vec<Pt> {
        let k = if inner.is_some() { 2 * n } else { n };
        (0..k)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / k as f32;
                let rr = match inner {
                    Some(ri) if i % 2 == 1 => ri,
                    _ => r,
                };
                (300.0 + rr * a.cos(), 300.0 + rr * a.sin())
            })
            .collect()
    }

    #[test]
    fn polygons_and_stars_are_recognised_and_circles_stay_circles() {
        for n in 5..=8 {
            let s = recognise(&drawn(&regular(n, 150.0, None))).expect("a shape");
            assert_eq!(s.kind, Kind::Polygon, "{n} sides");
            assert_eq!(s.points.len(), n + 1, "{n} corners, closed");
        }
        let star = recognise(&drawn(&regular(5, 160.0, Some(65.0)))).expect("a star");
        assert_eq!(star.kind, Kind::Polygon);
        assert_eq!(star.points.len(), 11, "ten corners, closed");
        let e = editable(&star, 0.5);
        let EditShape::Poly { pts, .. } = &e else {
            panic!()
        };
        assert!(star_of(pts).is_some());
        // a wobbly circle (many points): still a circle
        let ring: Vec<Pt> = (0..=90)
            .map(|i| {
                let t = i as f32 / 90.0 * std::f32::consts::TAU;
                let r = 120.0 + (t * 7.0).sin() * 2.0;
                (300.0 + r * t.cos(), 300.0 + r * t.sin())
            })
            .collect();
        let c = recognise(&ring).expect("a shape");
        assert!(
            matches!(c.kind, Kind::Circle | Kind::Ellipse),
            "{:?}",
            c.kind
        );
        // flat and long ellipses too, smooth or shaky
        for (a, b, shake) in [(90.0, 35.0, 0.0), (150.0, 40.0, 0.0), (120.0, 60.0, 1.5)] {
            let ring: Vec<Pt> = (0..=48)
                .map(|i| {
                    let t = i as f32 / 48.0 * std::f32::consts::TAU;
                    let w = (i as f32 * 2.3).sin() * shake;
                    (160.0 + a * t.cos() + w, 160.0 + b * t.sin() - w)
                })
                .collect();
            let c = recognise(&ring).expect("a shape");
            assert_eq!(c.kind, Kind::Ellipse, "{a}×{b}");
        }
    }

    #[test]
    fn every_pair_goes_both_ways() {
        let poly = |p: &[Pt], closed: bool| EditShape::Poly {
            pts: p.iter().map(|q| [q.0 as f64, q.1 as f64]).collect(),
            closed,
            smooth: false,
            pressure: 0.5,
            rect: closed && p.len() == 4,
            solid: None,
        };
        // a stretched hexagon, a lopsided star, a rectangle, a triangle, a line
        let mut hex = regular(6, 100.0, None);
        hex.iter_mut()
            .for_each(|p| p.0 = 300.0 + (p.0 - 300.0) * 1.4);
        let mut star = regular(5, 150.0, Some(60.0));
        star[0].1 -= 30.0;
        let shapes = [
            ("Hexagon", poly(&hex, true)),
            ("Star", poly(&star, true)),
            (
                "Rectangle",
                poly(
                    &[(0.0, 0.0), (240.0, 0.0), (240.0, 100.0), (0.0, 100.0)],
                    true,
                ),
            ),
            (
                "Triangle",
                poly(&[(0.0, 0.0), (200.0, 10.0), (60.0, 150.0)], true),
            ),
            ("Line", poly(&[(0.0, 0.0), (200.0, 37.0)], false)),
        ];
        for (name, loose) in shapes {
            // (the pair's choice: not Straight / Curved for its sides)
            let pick = |s: &EditShape| {
                bar_choices(s, None, false)
                    .into_iter()
                    .find(|c| c.2 && c.1 != "Shape: straight" && c.1 != "Shape: curved")
                    .map(|c| c.0)
                    .unwrap_or("")
            };
            assert_eq!(pick(&loose), name);
            let even = perfect(&loose);
            assert!(is_perfect(&even), "{name}: its even form");
            assert_ne!(pick(&even), name, "{name}: the even one picked");
            // back: as it was (moved since: where it is now)
            let moved = transform(&even, pivot(&even), 1.0, 0.0);
            let back = loosen(&moved, Some(&loose)).expect("back");
            let (h0, h1) = (handles(&loose), handles(&back));
            let err = h0
                .iter()
                .zip(&h1)
                .map(|(a, b)| dist(*a, *b))
                .fold(0.0, f32::max);
            assert!(err < 0.5, "{name}: the shape as drawn ({err} px off)");
            assert_eq!(pick(&back), name);
            // drawn even (nothing kept): loosened, so the change shows
            let freed = loosen(&even, None).expect("loosened");
            assert!(!is_perfect(&freed), "{name}: loose");
            assert_eq!(pick(&freed), name);
            // and again: even
            assert!(is_perfect(&perfect(&freed)));
            // a loose one: nothing to loosen
            assert_eq!(loosen(&loose, None), None, "{name}");
        }
    }

    #[test]
    fn an_even_polygon_or_star_stays_even_as_a_corner_is_dragged() {
        for p in [regular(6, 100.0, None), regular(5, 150.0, Some(60.0))] {
            let s = perfect(&EditShape::Poly {
                pts: p.iter().map(|q| [q.0 as f64, q.1 as f64]).collect(),
                closed: true,
                smooth: false,
                pressure: 0.5,
                rect: false,
                solid: None,
            });
            let h = handles(&s)[0];
            let moved = move_handle(&s, 0, (h.0 + 40.0, h.1 - 30.0), false);
            assert!(is_perfect(&moved));
            assert_ne!(moved, s);
        }
    }

    #[test]
    fn flat_shapes_have_their_3d_forms() {
        let poly = |p: &[(f64, f64)]| EditShape::Poly {
            pts: p.iter().map(|q| [q.0, q.1]).collect(),
            closed: true,
            smooth: false,
            pressure: 0.5,
            rect: false,
            solid: None,
        };
        let rect = poly(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]);
        assert_eq!(solid_name(&rect), Some("Box"));
        // up and right: the top and the right side show; their back edges and the edges
        // going back from the top-left, round to the bottom-right
        let d = (60.0, -40.0);
        let b = solid_back(&rect, d);
        let near = |p: Pt, q: (f32, f32)| dist(p, q) < 1e-3;
        assert!(near(b[0], (0.0, 0.0)), "{b:?}");
        assert!(near(b[1], (60.0, -40.0)));
        assert!(near(b[2], (260.0, -40.0)));
        assert!(near(b[3], (260.0, 60.0)));
        assert!(near(b[4], (200.0, 100.0)));
        assert_eq!(b.len(), 5, "one line, the pen never lifting");
        // flat: nothing more
        assert!(solid_back(&rect, (0.0, 0.0)).is_empty());
        // a pyramid: a base corner back, then up to the apex
        let tri = poly(&[(100.0, 0.0), (200.0, 150.0), (0.0, 150.0)]);
        assert_eq!(solid_name(&tri), Some("Pyramid"));
        let p = solid_back(&tri, (70.0, -30.0));
        assert_eq!(p.len(), 3);
        assert!(near(p[0], (200.0, 150.0)), "the right base corner: {p:?}");
        assert!(near(p[1], (270.0, 120.0)));
        assert!(near(p[2], (100.0, 0.0)), "the apex");
        // a cylinder: from one side of the cap back, round the far half, and forward again
        let e = EditShape::Ellipse {
            c: [0.0, 0.0],
            a: 100.0,
            b: 40.0,
            theta: 0.0,
            circle: false,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        assert_eq!(solid_name(&e), Some("Cylinder"));
        let d = solid_depth(&e);
        assert!(d.0.abs() < 1e-9 && d.1 > 0.0, "down its short axis: {d:?}");
        let c = solid_back(&e, d);
        assert!(
            near(c[0], (-100.0, 0.0)) || near(c[0], (100.0, 0.0)),
            "{:?}",
            c[0]
        );
        let last = c[c.len() - 1];
        assert!((last.0 + c[0].0).abs() < 1e-3, "the other side: {last:?}");
        // the far half: below the back cap's middle
        let mid = c[c.len() / 2];
        assert!(mid.1 > d.1 as f32, "{mid:?}");
        // stars and lines: no 3D form; polygons are prisms
        assert_eq!(
            solid_name(&EditShape::Poly {
                pts: vec![[0.0, 0.0], [10.0, 0.0]],
                closed: false,
                smooth: false,
                pressure: 0.5,
                rect: false,
                solid: None,
            }),
            None
        );
        let hex: Vec<(f64, f64)> = (0..6)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / 6.0;
                (100.0 * a.cos(), 100.0 * a.sin())
            })
            .collect();
        assert_eq!(solid_name(&poly(&hex)), Some("Prism"));
        assert!(!solid_back(&poly(&hex), (40.0, -30.0)).is_empty());
    }

    #[test]
    fn ellipse_on_a_circle_makes_an_ellipse_again() {
        let drawn = EditShape::Ellipse {
            c: [100.0, 100.0],
            a: 80.0,
            b: 40.0,
            theta: 0.3,
            circle: false,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        // Circle, then the circle moved; Ellipse: the drawn proportions and turn, where it is
        let EditShape::Ellipse { a, b, .. } = perfect(&drawn) else {
            panic!()
        };
        let moved = EditShape::Ellipse {
            c: [300.0, 200.0],
            a,
            b,
            theta: 0.3,
            circle: true,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        let Some(EditShape::Ellipse {
            c,
            a,
            b,
            theta,
            circle,
            ..
        }) = loosen(&moved, Some(&drawn))
        else {
            panic!("an ellipse")
        };
        assert!(!circle);
        assert_eq!(c, [300.0, 200.0]);
        assert!((a / b - 2.0).abs() < 1e-9, "the drawn 2 : 1, {a} {b}");
        assert!((theta - 0.3).abs() < 1e-9);
        // a circle drawn as one (nothing kept): stretched, so the change shows
        let round = EditShape::Ellipse {
            c: [0.0, 0.0],
            a: 50.0,
            b: 50.0,
            theta: 0.0,
            circle: true,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        let Some(EditShape::Ellipse { a, b, circle, .. }) = loosen(&round, None) else {
            panic!("an ellipse")
        };
        assert!(!circle && a > 55.0 && b < 45.0, "{a} {b}");
        // an ellipse already: unchanged
        let mut free = drawn.clone();
        if let EditShape::Ellipse { circle, .. } = &mut free {
            *circle = false;
        }
        assert_eq!(loosen(&free, None), None);
    }

    #[test]
    fn dragged_corners_keep_a_rectangle_a_rectangle_and_a_square_square() {
        let rect = EditShape::Poly {
            pts: vec![[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]],
            closed: true,
            smooth: false,
            pressure: 0.5,
            rect: true,
            solid: None,
        };
        // corner 2 dragged out: the opposite corner (0) stays, still a rectangle
        let EditShape::Poly { pts, .. } = move_handle(&rect, 2, (260.0, 150.0), false) else {
            panic!()
        };
        assert_eq!(pts[0], [0.0, 0.0]);
        assert_eq!(pts[2], [260.0, 150.0]);
        assert_eq!(pts[1], [260.0, 0.0]);
        assert_eq!(pts[3], [0.0, 150.0]);
        // a square: grows, still square
        let sq = perfect(&rect);
        let EditShape::Poly { pts, .. } = move_handle(&sq, 2, (400.0, 300.0), false) else {
            panic!()
        };
        let side = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(
            (side(pts[0], pts[1]) - side(pts[1], pts[2])).abs() < 1e-6,
            "square"
        );
        // an even triangle stays even
        let tri = perfect(&EditShape::Poly {
            pts: vec![[0.0, 0.0], [100.0, 0.0], [50.0, 80.0]],
            closed: true,
            smooth: false,
            pressure: 0.5,
            rect: false,
            solid: None,
        });
        let EditShape::Poly { pts, .. } = move_handle(&tri, 0, (-80.0, -60.0), false) else {
            panic!()
        };
        let s3 = [
            side(pts[0], pts[1]),
            side(pts[1], pts[2]),
            side(pts[2], pts[0]),
        ];
        assert!(
            (s3[0] - s3[1]).abs() < 1e-6 && (s3[1] - s3[2]).abs() < 1e-6,
            "even"
        );
    }

    #[test]
    fn a_held_shape_grows_and_turns_about_its_start_or_middle() {
        let line = EditShape::Poly {
            pts: vec![[0.0, 0.0], [100.0, 0.0]],
            closed: false,
            smooth: false,
            pressure: 0.5,
            rect: false,
            solid: None,
        };
        let pv = pivot(&line);
        assert_eq!(pv, (0.0, 0.0));
        // the pen from the end straight down to twice as far: twice as long, a quarter turn
        let (k, r) = follow(pv, (100.0, 0.0), (0.0, 200.0), false);
        let t = transform(&line, pv, k, r);
        let EditShape::Poly { pts, .. } = &t else {
            panic!()
        };
        assert!(
            (pts[1][0]).abs() < 1e-3 && (pts[1][1] - 200.0).abs() < 1e-3,
            "{pts:?}"
        );
        // in 15° steps: 20° turns 15°
        let a = 20f32.to_radians();
        let (_, r) = follow(pv, (100.0, 0.0), (100.0 * a.cos(), 100.0 * a.sin()), true);
        assert!((r - 15f32.to_radians()).abs() < 1e-4);
        // an ellipse: about its middle, its axes grow
        let e = EditShape::Ellipse {
            c: [50.0, 50.0],
            a: 20.0,
            b: 10.0,
            theta: 0.0,
            circle: false,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        let t = transform(&e, pivot(&e), 2.0, 0.5);
        let EditShape::Ellipse { c, a, b, theta, .. } = t else {
            panic!()
        };
        assert_eq!(c, [50.0, 50.0]);
        assert!((a - 40.0).abs() < 1e-6 && (b - 20.0).abs() < 1e-6 && (theta - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_wobbly_line_is_a_line_a_round_loop_a_circle_a_box_a_rectangle() {
        let line: Vec<Pt> = (0..40)
            .map(|i| (i as f32 * 5.0, (i as f32 * 0.7).sin() * 2.0))
            .collect();
        assert_eq!(recognise(&line).unwrap().kind, Kind::Line);
        let circle: Vec<Pt> = (0..=60)
            .map(|i| {
                let t = i as f32 / 60.0 * std::f32::consts::TAU;
                let r = 80.0 + (t * 5.0).sin() * 3.0;
                (200.0 + r * t.cos(), 200.0 + r * t.sin())
            })
            .collect();
        // (a round loop is the ellipse it was: Circle is its perfect form, picked)
        let round = recognise(&circle).unwrap();
        assert_eq!(round.kind, Kind::Ellipse);
        let EditShape::Ellipse { a, b, .. } = round.edit else {
            panic!()
        };
        assert!((a / b) < 1.1 && (a - 80.0).abs() < 4.0, "{a} × {b}");
        let mut boxy = Vec::new();
        for (a, b) in [
            ((0.0, 0.0), (200.0, 0.0)),
            ((200.0, 0.0), (200.0, 120.0)),
            ((200.0, 120.0), (0.0, 120.0)),
            ((0.0, 120.0), (0.0, 2.0)),
        ] {
            for k in 0..20 {
                let t = k as f32 / 20.0;
                boxy.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
        }
        assert_eq!(recognise(&boxy).unwrap().kind, Kind::Rectangle);
        // a scribble: nothing
        let scribble: Vec<Pt> = (0..80)
            .map(|i| {
                (
                    (i as f32 * 1.7).sin() * 90.0,
                    (i as f32 * 2.3).cos() * 60.0 + i as f32,
                )
            })
            .collect();
        assert!(recognise(&scribble).is_none());
    }

    /// A hand's wobble on a path: up to `amt` px, varied with `seed`.
    fn wobble(pts: Vec<Pt>, amt: f32, seed: f32) -> Vec<Pt> {
        pts.into_iter()
            .enumerate()
            .map(|(i, (x, y))| {
                let i = i as f32 + seed * 7.0;
                (
                    x + (i * 1.7).sin() * amt * 0.7 + (i * 0.37).sin() * amt * 0.3,
                    y + (i * 2.3).cos() * amt * 0.7 + (i * 0.29).cos() * amt * 0.3,
                )
            })
            .collect()
    }

    fn arc(c: Pt, r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pt> {
        (0..=n)
            .map(|i| {
                let t = a0 + (a1 - a0) * i as f32 / n as f32;
                (c.0 + r * t.cos(), c.1 + r * t.sin())
            })
            .collect()
    }

    /// Straight pieces through `corners`, `n` points each.
    fn path(corners: &[Pt], n: usize) -> Vec<Pt> {
        let mut out = vec![corners[0]];
        for w in corners.windows(2) {
            for k in 1..=n {
                let t = k as f32 / n as f32;
                out.push((
                    w[0].0 + (w[1].0 - w[0].0) * t,
                    w[0].1 + (w[1].1 - w[0].1) * t,
                ));
            }
        }
        out
    }

    /// The most a snapped shape's path strays from where the stroke meant to go.
    fn strays(s: &Shape, meant: &[Pt]) -> f32 {
        let e = editable(s, 1.0);
        let p = shape_path(&e);
        meant
            .iter()
            .map(|q| {
                p.windows(2)
                    .map(|w| seg_dist(*q, w[0], w[1]))
                    .fold(f32::MAX, f32::min)
            })
            .fold(0.0, f32::max)
    }

    /// The user's report: curves held still at their end came out as straight pieces. A
    /// stroke that bends smoothly (an arc, a bow, an S) is a curve through its points; one
    /// with corners stays straight pieces, a wobbly line a line.
    #[test]
    fn curves_snap_to_curves_and_corners_stay_corners() {
        use std::f32::consts::PI;
        for seed in [0.0, 1.0, 2.0] {
            for amt in [1.0, 2.5] {
                let curves: Vec<(&str, Vec<Pt>)> = vec![
                    (
                        "a quarter arc",
                        arc((200.0, 200.0), 120.0, PI, 1.5 * PI, 60),
                    ),
                    ("a half arc", arc((200.0, 200.0), 120.0, PI, 2.0 * PI, 90)),
                    (
                        "three quarters",
                        arc((200.0, 200.0), 120.0, 0.0, 1.5 * PI, 120),
                    ),
                    (
                        "a bow",
                        arc((200.0, 400.0), 300.0, -0.5 * PI - 0.5, -0.5 * PI + 0.5, 80),
                    ),
                    (
                        "an S",
                        (0..=100)
                            .map(|i| {
                                let u = i as f32 / 100.0;
                                (u * 300.0, 150.0 + 50.0 * (u * 2.0 * PI).sin())
                            })
                            .collect(),
                    ),
                ];
                for (name, meant) in curves {
                    let s = recognise(&wobble(meant.clone(), amt, seed))
                        .unwrap_or_else(|| panic!("{name} ({amt} px, {seed}): nothing"));
                    // one even bend: an arc of an ellipse (its curvature even end to end);
                    // more than one: a smooth curve through them
                    let s_bend = name == "an S";
                    let want = if s_bend { Kind::Curve } else { Kind::Arc };
                    assert_eq!(s.kind, want, "{name} ({amt} px, {seed})");
                    let off = strays(&s, &meant);
                    let most = if s_bend { 12.0 } else { 4.0 + amt };
                    assert!(off < most, "{name} ({amt} px, {seed}): {off:.1} px off");
                    if !s_bend {
                        assert!(matches!(editable(&s, 1.0), EditShape::Ellipse { .. }));
                        assert!(!s.edit.is_whole(), "{name}: left open");
                    }
                }
                let zig = wobble(
                    path(&[(10.0, 10.0), (150.0, 120.0), (300.0, 10.0)], 30),
                    amt,
                    seed,
                );
                let s = recognise(&zig).unwrap();
                assert_eq!(s.kind, Kind::Polyline, "a zig-zag ({amt} px, {seed})");
                assert_eq!(s.points.len(), 3);
                let steps = wobble(
                    path(
                        &[(0.0, 0.0), (120.0, 0.0), (120.0, 100.0), (260.0, 100.0)],
                        30,
                    ),
                    amt,
                    seed,
                );
                assert_eq!(recognise(&steps).unwrap().kind, Kind::Polyline, "steps");
                let line: Vec<Pt> = (0..=80)
                    .map(|i| (i as f32 * 4.0, 100.0 + 3.0 * (i as f32 * 0.3).sin()))
                    .collect();
                assert_eq!(
                    recognise(&wobble(line, amt, seed)).unwrap().kind,
                    Kind::Line,
                    "a wobbly line ({amt} px, {seed})"
                );
            }
        }
    }

    /// Closed strokes as before (ellipses, circles), and a circle drawn on past where it
    /// began is still a circle (the bit past the start dropped); one left a little open too.
    #[test]
    fn ellipses_and_loops_drawn_past_their_start() {
        use std::f32::consts::PI;
        for seed in [0.0, 1.0, 2.0] {
            let ell: Vec<Pt> = arc((0.0, 0.0), 1.0, 0.0, 2.0 * PI, 80)
                .into_iter()
                .map(|(x, y)| (200.0 + x * 120.0, 200.0 + y * 60.0))
                .collect();
            let s = recognise(&wobble(ell, 2.0, seed)).unwrap();
            assert_eq!(s.kind, Kind::Ellipse);
            let w = s.points.iter().map(|p| p.0).fold(f32::MIN, f32::max)
                - s.points.iter().map(|p| p.0).fold(f32::MAX, f32::min);
            assert!((220.0..260.0).contains(&w), "about as wide: {w}");
            for (name, turns) in [
                ("past its start", 2.2),
                ("on and on", 2.35),
                ("left open", 1.85),
            ] {
                let s = recognise(&wobble(
                    arc((200.0, 200.0), 80.0, 0.3, 0.3 + turns * PI, 90),
                    2.0,
                    seed,
                ))
                .unwrap_or_else(|| panic!("{name}: nothing"));
                let EditShape::Ellipse { a, b, c, .. } = s.edit else {
                    panic!()
                };
                assert!(
                    (a - 80.0).abs() < 6.0 && (b - 80.0).abs() < 6.0,
                    "{name}: {a} × {b}"
                );
                assert!(dist(pt(c), (200.0, 200.0)) < 5.0, "{name}: centre {c:?}");
                // (as far round as it went: past its start closed, short of it open)
                assert_eq!(s.edit.is_whole(), turns > 2.0, "{name}");
                let began = (200.0 + 80.0 * 0.3f32.cos(), 200.0 + 80.0 * 0.3f32.sin());
                assert!(
                    dist(s.points[0], began) < 8.0,
                    "{name}: starts where the pen did"
                );
            }
        }
    }

    // ---- ported from ProCraft's QuickShape tests (MIT OR Apache-2.0) ----

    /// The farthest the stroke strays from the shape's outline.
    fn stray(s: &Shape, pts: &[Pt]) -> f32 {
        pts.iter()
            .map(|q| {
                s.points
                    .windows(2)
                    .map(|w| seg_dist(*q, w[0], w[1]))
                    .fold(f32::MAX, f32::min)
            })
            .fold(0.0, f32::max)
    }

    fn wobbly_circle(r: f32, squash: f32, n: usize) -> Vec<Pt> {
        (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32 * TAU;
                (
                    200.0 + r * t.cos() + 3.0 * (5.0 * t).sin(),
                    200.0 + r * squash * t.sin(),
                )
            })
            .collect()
    }

    fn polygon_path(corners: &[Pt], per_side: usize) -> Vec<Pt> {
        let mut out = Vec::new();
        for i in 0..corners.len() {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            for k in 0..per_side {
                let q = lerp(a, b, k as f32 / per_side as f32);
                out.push((q.0, q.1 + if k % 2 == 0 { 1.0 } else { -1.0 }));
            }
        }
        out.push(corners[0]);
        out
    }

    /// A bow far flatter than a circle.
    fn flat_bow() -> Vec<Pt> {
        (0..=60)
            .map(|i| {
                let t = 0.4 + i as f32 / 60.0 * 2.3;
                (500.0 + 400.0 * t.cos(), 300.0 + 90.0 * t.sin())
            })
            .collect()
    }

    /// A hand's go round an ellipse about (400, 300) with half-axes 160 and 100, turned a
    /// little: `turns` of the way round from its upper left, a little lumpy and trembling.
    fn hand_round(turns: f32) -> Vec<Pt> {
        let n = (turns * 200.0) as usize;
        let (sin, cos) = 0.3f32.sin_cos();
        (0..=n)
            .map(|i| {
                let a = -2.0 + i as f32 / 200.0 * TAU;
                let lumps = 1.0 + 0.04 * (2.0 * a + 1.3).sin();
                let tremor = 0.4 * (((i * 37 % 11) as f32 / 5.0) - 1.0);
                let (x, y) = (160.0 * lumps * a.cos() + tremor, 100.0 * lumps * a.sin());
                (400.0 + x * cos - y * sin, 300.0 + x * sin + y * cos)
            })
            .collect()
    }

    #[test]
    fn a_nearly_straight_stroke_is_a_line() {
        let pts: Vec<Pt> = (0..40)
            .map(|i| (i as f32 * 8.0, 100.0 + if i % 2 == 0 { 2.0 } else { -2.0 }))
            .collect();
        let found = recognise(&pts).unwrap();
        assert_eq!(found.kind, Kind::Line);
        assert_eq!(found.points, vec![pts[0], pts[39]]);
    }

    /// #577: a nearly round loop stays the ellipse it was (Circle is its perfect form), and
    /// Circle and Ellipse go back and forth exactly; the outline starts where the pen did.
    #[test]
    fn closed_round_strokes_are_ellipses_and_circles() {
        let found = recognise(&wobbly_circle(100.0, 0.6, 80)).unwrap();
        assert_eq!(found.kind, Kind::Ellipse);
        let EditShape::Ellipse { c, a, b, .. } = found.edit else {
            panic!()
        };
        assert!(dist(pt(c), (200.0, 200.0)) < 5.0, "{c:?}");
        assert!(
            (a.max(b) - 100.0).abs() < 8.0 && (a.min(b) - 60.0).abs() < 8.0,
            "{a} {b}"
        );
        // the outline starts where the stroke did
        assert!(
            dist(found.points[0], (303.0, 200.0)) < 12.0,
            "{:?}",
            found.points[0]
        );
        // round: still the ellipse it fits, its Circle one choice away and back
        let round = recognise(&wobbly_circle(100.0, 1.0, 80)).unwrap();
        assert_eq!(round.kind, Kind::Ellipse);
        let e = editable(&round, 0.5);
        assert!(bar_choices(&e, None, false).iter().any(|c| c.0 == "Circle"));
        let circle = bar_apply(&e, "perfect").unwrap();
        assert_eq!(kind_of(&circle), Kind::Circle);
        let back = loosen(&circle, Some(&e)).unwrap();
        let (EditShape::Ellipse { a: a1, b: b1, .. }, EditShape::Ellipse { a: a0, b: b0, .. }) =
            (&back, &e)
        else {
            panic!()
        };
        assert!(
            (a1 - a0).abs() < 1e-6 && (b1 - b0).abs() < 1e-6,
            "back to {a0} × {b0}"
        );
        // (the outline still starts where the pen did, as a circle too: its taper there)
        assert!(dist(shape_path(&circle)[0], shape_path(&e)[0]) < 12.0);
    }

    /// #578: a roughly drawn box snaps to a true rectangle at its own angle; any four-cornered
    /// loop to a quadrilateral (the rectangle and ellipse its other choices); a triangle to
    /// a triangle.
    #[test]
    fn closed_cornered_strokes_are_polygons() {
        let boxy = [
            (100.0, 100.0),
            (400.0, 105.0),
            (395.0, 300.0),
            (105.0, 295.0),
        ];
        let found = candidates(&polygon_path(&boxy, 20), END_HOOK_PX);
        let kinds: Vec<Kind> = found.iter().map(|s| s.kind).collect();
        assert_eq!(kinds[0], Kind::Rectangle, "{kinds:?}");
        assert!(
            kinds.contains(&Kind::Quad) && kinds.contains(&Kind::Ellipse),
            "{kinds:?}"
        );
        // the rectangle at the box's own angle (about 1°), its corners square
        let EditShape::Poly { pts, rect, .. } = &found[0].edit else {
            panic!()
        };
        assert!(*rect);
        let side = sub(pt(pts[1]), pt(pts[0]));
        let turn = side.1.atan2(side.0).to_degrees().rem_euclid(90.0);
        assert!(turn.min(90.0 - turn) < 3.0, "turned {turn}°");
        let corner = dot(
            unit(sub(pt(pts[1]), pt(pts[0]))),
            unit(sub(pt(pts[2]), pt(pts[1]))),
        );
        assert!(corner.abs() < 1e-4, "square corners");
        // a lopsided four-cornered loop: a quadrilateral, its corners as drawn
        let kite = [
            (100.0, 100.0),
            (420.0, 160.0),
            (300.0, 330.0),
            (130.0, 260.0),
        ];
        let found = candidates(&polygon_path(&kite, 20), END_HOOK_PX);
        assert_eq!(found[0].kind, Kind::Quad, "{:?}", found[0].kind);
        let EditShape::Poly { rect, .. } = found[0].edit else {
            panic!()
        };
        assert!(!rect);
        let tri = [(200.0, 50.0), (350.0, 300.0), (50.0, 300.0)];
        let found = recognise(&polygon_path(&tri, 25)).unwrap();
        assert_eq!(found.kind, Kind::Triangle);
        // its even form is a choice on the bar
        let e = editable(&found, 0.5);
        assert!(
            bar_choices(&e, None, false)
                .iter()
                .any(|c| c.0 == "Even triangle")
        );
    }

    /// #578: a rounded triangle that is really a circle is the circle (an ellipse round
    /// enough), not a triangle.
    #[test]
    fn a_round_loop_with_three_soft_corners_is_round() {
        let soft: Vec<Pt> = (0..=90)
            .map(|i| {
                let t = i as f32 / 90.0 * TAU;
                let r = 120.0 + 6.0 * (3.0 * t).cos();
                (300.0 + r * t.cos(), 300.0 + r * t.sin())
            })
            .collect();
        assert_eq!(recognise(&soft).unwrap().kind, Kind::Ellipse);
    }

    #[test]
    fn an_arc_is_the_stretch_of_an_ellipse_the_stroke_swept() {
        let bow = flat_bow();
        let arc = recognise(&bow).unwrap();
        assert_eq!(arc.kind, Kind::Arc);
        let st = stray(&arc, &bow);
        assert!(st < 1.0, "strays {st}");
        let h = handles(&arc.edit);
        assert_eq!(h.len(), 3);
        assert!(
            dist(h[0], bow[0]) < 1.0 && dist(h[2], bow[60]) < 1.0,
            "{h:?}"
        );
        // drawn the other way, it starts from the other end
        let back: Vec<Pt> = bow.iter().rev().copied().collect();
        let h = handles(&recognise(&back).unwrap().edit);
        assert!(
            dist(h[0], bow[60]) < 1.0 && dist(h[2], bow[0]) < 1.0,
            "{h:?}"
        );
        // turned, and with a hand's wobble, it still follows
        let turned: Vec<Pt> = bow
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let w = 2.0 * (((i * 37 % 11) as f32 / 5.0) - 1.0);
                (0.6 * p.0 - 0.8 * p.1, 0.8 * p.0 + 0.6 * p.1 + w)
            })
            .collect();
        let arc = recognise(&turned).unwrap();
        assert_eq!(arc.kind, Kind::Arc);
        let st = stray(&arc, &turned);
        assert!(st < 6.0, "strays {st}");
    }

    /// #574: a quarter circle's arc bends evenly end to end: no elbows, and it leaves its
    /// start the way the stroke did (the Catmull-Rom curve was 10.7° off).
    #[test]
    fn a_quarter_circle_bends_evenly_from_end_to_end() {
        let quarter: Vec<Pt> = (0..=60)
            .map(|i| {
                let t = PI + i as f32 / 60.0 * 0.5 * PI;
                (200.0 + 150.0 * t.cos(), 200.0 + 150.0 * t.sin())
            })
            .collect();
        let arc = recognise(&quarter).unwrap();
        assert_eq!(arc.kind, Kind::Arc);
        // every point of it as far from the centre: the curvature even
        for p in &arc.points {
            assert!((dist(*p, (200.0, 200.0)) - 150.0).abs() < 0.5, "{p:?}");
        }
        let p = &arc.points;
        let way = sub(p[1], p[0]);
        let meant = sub(quarter[1], quarter[0]);
        let off = (cross(way, meant).atan2(dot(way, meant)))
            .to_degrees()
            .abs();
        assert!(off < 2.0, "leaves {off}° off");
    }

    #[test]
    fn a_hook_drawn_by_hand_is_a_curve_not_a_polyline() {
        // a hand's hook: over the top, down the right side and away
        let knots = [
            (270.0, 595.0),
            (285.0, 550.0),
            (330.0, 535.0),
            (380.0, 545.0),
            (400.0, 610.0),
            (385.0, 700.0),
            (340.0, 770.0),
            (275.0, 820.0),
        ];
        let at = |i: usize| knots[i.min(knots.len() - 1)];
        let hook: Vec<Pt> = (0..knots.len() - 1)
            .flat_map(|i| {
                let (a, b, c, d) = (at(i.saturating_sub(1)), at(i), at(i + 1), at(i + 2));
                (0..12).map(move |k| {
                    let t = k as f32 / 12.0;
                    let (t2, t3) = (t * t, t * t * t);
                    let spline = |p: f32, q: f32, r: f32, s: f32| {
                        0.5 * (2.0 * q
                            + (r - p) * t
                            + (2.0 * p - 5.0 * q + 4.0 * r - s) * t2
                            + (3.0 * q - p - 3.0 * r + s) * t3)
                    };
                    (spline(a.0, b.0, c.0, d.0), spline(a.1, b.1, c.1, d.1))
                })
            })
            .collect();
        // more than half way round the ellipse it lies on: that ellipse, open where the hook
        // didn't go; never corners
        let shape = recognise(&hook).unwrap();
        assert_eq!(shape.kind, Kind::Arc);
        let EditShape::Ellipse { sweep, .. } = shape.edit else {
            panic!()
        };
        assert!(sweep.abs() >= std::f64::consts::PI, "{sweep}");
        let st = stray(&shape, &hook);
        assert!(st < 12.0, "strays {st}");
    }

    #[test]
    fn an_arc_goes_with_its_ends_and_bends_by_its_middle() {
        let arc = recognise(&flat_bow()).unwrap().edit;
        let h = handles(&arc);
        let (start, middle, end) = (h[0], h[1], h[2]);
        let to = add(start, (0.0, 500.0));
        let moved = move_handle(&arc, 2, to, false);
        let m = handles(&moved);
        assert!(dist(m[0], start) < 1e-1 && dist(m[2], to) < 1e-1, "{m:?}");
        // turned and sized about its start, its shape the same
        let (k, r) = follow(start, end, to, false);
        let want = shape_path(&transform(&arc, start, k, r));
        for q in shape_path(&moved) {
            let off = want
                .windows(2)
                .map(|w| seg_dist(q, w[0], w[1]))
                .fold(f32::MAX, f32::min);
            assert!(off < 0.5, "{q:?} {off} off");
        }
        let bent = move_handle(
            &arc,
            1,
            add(middle, mul(sub(middle, lerp(start, end, 0.5)), 0.5)),
            false,
        );
        let b = handles(&bent);
        assert!(dist(b[0], start) < 0.1 && dist(b[2], end) < 0.1, "{b:?}");
        let near = shape_path(&bent)
            .windows(2)
            .map(|w| seg_dist(b[1], w[0], w[1]))
            .fold(f32::MAX, f32::min);
        assert!(near < 1.0, "the curve passes {near} from its middle");
        // not flattened for good
        assert_eq!(move_handle(&bent, 1, lerp(start, end, 0.5), false), bent);
    }

    #[test]
    fn a_hook_at_the_end_is_left_off_and_a_clean_end_kept() {
        // a straight line that runs on past where it ends, then comes back as the pen lifts
        let mut line: Vec<Pt> = (0..=50).map(|i| (4.0 * i as f32, 100.0)).collect();
        let clean = line.len();
        line.extend([(204.0, 98.0), (200.0, 95.0), (194.0, 94.0)]);
        let reach = end_hook_reach(&line, 30.0);
        assert_eq!(reach, 30.0);
        let kept = without_end_hook(&line, reach);
        assert!(
            kept.len() <= clean + 1 && kept.len() > clean - 10,
            "{} of {}",
            kept.len(),
            line.len()
        );
        assert_eq!(recognise(&line).unwrap().kind, Kind::Line);
        // a line that comes straight in to its end keeps all of it
        let straight: Vec<Pt> = (0..=50).map(|i| (4.0 * i as f32, 100.0)).collect();
        assert_eq!(without_end_hook(&straight, 30.0).len(), straight.len());
        // a small stroke looks for a hook only near its end
        assert_eq!(end_hook_reach(&straight[..6], 30.0), 5.0);
    }

    #[test]
    fn open_strokes_are_arcs_or_polylines() {
        let arc: Vec<Pt> = (0..=40)
            .map(|i| {
                let t = i as f32 / 40.0 * 2.0;
                (200.0 + 150.0 * t.cos(), 200.0 + 150.0 * t.sin())
            })
            .collect();
        assert_eq!(recognise(&arc).unwrap().kind, Kind::Arc);
        // drawn by an unsteady hand (each point up to 9 off the bend): still an arc
        let wobbly: Vec<Pt> = (0..=60)
            .map(|i| {
                let t = i as f32 / 60.0 * 2.1;
                let r = 300.0 + 9.0 * (((i * 37 % 11) as f32 / 5.0) - 1.0);
                (500.0 + r * t.cos(), 400.0 + r * t.sin())
            })
            .collect();
        assert_eq!(recognise(&wobbly).unwrap().kind, Kind::Arc);
        // a corner of 50 degrees, wobbling the same: straight pieces
        let bent = [
            (0.0, 0.0),
            (200.0, 0.0),
            (200.0 + 200.0 * 0.643, 200.0 * 0.766),
        ];
        let mut path = Vec::new();
        for w in bent.windows(2) {
            for k in 0..30 {
                let p = lerp(w[0], w[1], k as f32 / 30.0);
                path.push((p.0, p.1 + 4.0 * (((k * 37 % 11) as f32 / 5.0) - 1.0)));
            }
        }
        path.push(bent[2]);
        assert_eq!(recognise(&path).unwrap().kind, Kind::Polyline);
        let zig = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (200.0, 100.0)];
        let mut path = Vec::new();
        for w in zig.windows(2) {
            for k in 0..15 {
                path.push(lerp(w[0], w[1], k as f32 / 15.0));
            }
        }
        path.push(zig[3]);
        let found = recognise(&path).unwrap();
        assert_eq!(found.kind, Kind::Polyline);
        assert_eq!(found.points.len(), 4);
    }

    /// #582: no cap on a polyline's corners: a ten-corner zigzag snaps.
    #[test]
    fn a_ten_corner_zigzag_snaps() {
        let corners: Vec<Pt> = (0..=10)
            .map(|i| (i as f32 * 60.0, if i % 2 == 0 { 0.0 } else { 90.0 }))
            .collect();
        let mut path = Vec::new();
        for w in corners.windows(2) {
            for k in 0..12 {
                path.push(lerp(w[0], w[1], k as f32 / 12.0));
            }
        }
        path.push(corners[10]);
        let found = recognise(&path).unwrap();
        assert_eq!(found.kind, Kind::Polyline);
        assert_eq!(found.points.len(), 11);
    }

    /// An open stroke half way round the ellipse it fits or more is that ellipse, left open
    /// where it didn't reach; less far, an arc. Its points cover part of it only.
    #[test]
    fn an_open_stroke_half_way_round_or_more_is_its_ellipse() {
        for turns in [0.55, 0.7, 0.8, 0.88] {
            let stroke = hand_round(turns);
            let found = recognise(&stroke).unwrap();
            assert_eq!(found.kind, Kind::Arc, "{turns} round");
            assert!(!found.edit.is_whole(), "{turns} round: left open");
            let EditShape::Ellipse { c, a, b, sweep, .. } = found.edit else {
                panic!()
            };
            assert!(
                dist(pt(c), (400.0, 300.0)) < 8.0,
                "{turns} round: centre {c:?}"
            );
            assert!(
                (a.max(b) - 160.0).abs() < 10.0 && (a.min(b) - 100.0).abs() < 8.0,
                "{turns}: {a} by {b}"
            );
            // #574: as far round as the stroke went
            let went = sweep.abs() / std::f64::consts::TAU;
            assert!(
                (went - turns as f64).abs() < 0.05,
                "{turns} round: drawn {went} round"
            );
            // it starts where the stroke began
            assert!(
                dist(found.points[0], stroke[0]) < 8.0,
                "{turns}: starts {:?}",
                found.points[0]
            );
        }
        for turns in [0.3, 0.42] {
            let found = recognise(&hand_round(turns)).unwrap();
            assert_eq!(found.kind, Kind::Arc, "{turns} round");
            let EditShape::Ellipse { sweep, .. } = found.edit else {
                panic!()
            };
            assert!(
                sweep.abs() < std::f64::consts::PI,
                "{turns}: an arc, under half round"
            );
        }
    }

    #[test]
    fn an_ellipse_that_runs_past_its_start_is_still_an_ellipse() {
        for turns in [1.03, 1.25, 1.5, 1.8, 2.5] {
            let mut stroke = hand_round(turns);
            for _ in 0..2 {
                let found = recognise(&stroke).unwrap();
                assert_eq!(found.kind, Kind::Ellipse, "{turns} turns");
                assert!(found.edit.is_whole(), "{turns} turns: closed");
                stroke.reverse();
            }
        }
    }

    /// An ellipse goes as far round as its stroke did: one left a little open stays open, one
    /// run on past its start lies over it (up to twice round).
    #[test]
    fn an_ellipse_goes_as_far_round_as_its_stroke_did() {
        for (turns, want) in [(0.95, 0.95), (1.2, 1.2), (2.0, 2.0)] {
            let found = recognise(&hand_round(turns)).unwrap();
            let EditShape::Ellipse { sweep, .. } = found.edit else {
                panic!()
            };
            let went = sweep.abs() / std::f64::consts::TAU;
            assert!(
                (went - want).abs() < 0.05,
                "{turns} turns: drawn {went} round"
            );
        }
    }

    /// A handle of an ellipse or a circle dragged: its opposite stays, the centre half way
    /// between them, the other axis keeping its length at a right angle (a circle becomes an
    /// ellipse).
    #[test]
    fn dragging_an_ellipse_or_circle_handle_keeps_its_opposite_fixed() {
        for circle in [false, true] {
            let shape = EditShape::Ellipse {
                c: [90.0, 70.0],
                a: 40.0,
                b: if circle { 40.0 } else { 20.0 },
                theta: 0.0,
                circle,
                pressure: 0.5,
                start: 0.0,
                sweep: std::f64::consts::TAU,
                solid: None,
            };
            let before = handles(&shape);
            for index in 1..=4 {
                let to = add(before[index], (19.0, 8.0));
                let edited = move_handle(&shape, index, to, false);
                assert_eq!(
                    kind_of(&edited),
                    Kind::Ellipse,
                    "circle {circle}, handle {index}"
                );
                let after = handles(&edited);
                let opposite = 1 + (index + 1) % 4;
                assert!(dist(after[index], to) < 1e-3, "{:?} {to:?}", after[index]);
                assert!(dist(after[opposite], before[opposite]) < 1e-3);
                assert!(dist(after[0], lerp(to, after[opposite], 0.5)) < 1e-3);
                let next = 1 + index % 4;
                let across = dist(before[next], before[0]);
                assert!((dist(after[next], after[0]) - across).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn the_bar_refits_another_kind_to_the_stroke() {
        let boxy = polygon_path(
            &[
                (100.0, 100.0),
                (400.0, 105.0),
                (395.0, 300.0),
                (105.0, 295.0),
            ],
            20,
        );
        let found = candidates(&boxy, END_HOOK_PX);
        let alts: Vec<Kind> = found[1..].iter().map(|s| s.kind).collect();
        let now = editable(&found[0], 0.5);
        let offered = kind_choices(&now, &alts);
        assert!(
            offered.iter().any(|c| c.1 == "Shape: as quad"),
            "{offered:?}"
        );
        assert!(
            offered.iter().any(|c| c.1 == "Shape: as ellipse"),
            "{offered:?}"
        );
        assert_eq!(Kind::from_word("quad"), Some(Kind::Quad));
        let quad = as_kind(Kind::Quad, &boxy).unwrap();
        assert_eq!(quad.kind, Kind::Quad);
        let ell = as_kind(Kind::Ellipse, &boxy).unwrap();
        assert_eq!(kind_of(&ell.edit), Kind::Ellipse);
    }

    // ---- the pen along a stroke (ProCraft's StrokeAlong tests) ----

    /// A line of ten steps of 100 px, each sample as `pen` makes it from its number.
    fn straight(pen: impl Fn(usize, PenSample) -> PenSample) -> Vec<PenSample> {
        (0..=10)
            .map(|i| pen(i, (100.0 * i as f32, 0.0, 1.0, (0.0, 0.0), i as u32 * 20)))
            .collect()
    }

    #[test]
    fn a_shape_carries_the_pressure_and_the_lean_its_stroke_had_along_it() {
        // pressed harder and harder, and leaning more and more
        let stroke = straight(|i, s| {
            (
                s.0,
                s.1,
                0.2 + 0.08 * i as f32,
                (0.05 * i as f32, -0.03 * i as f32),
                s.4,
            )
        });
        let shape: Vec<Pt> = (0..=20).map(|i| (i as f32 * 5.0, 50.0)).collect();
        let pts = along_outline(&shape, &Along::of(&stroke), 0.5);
        let (first, last) = (pts[0], pts[pts.len() - 1]);
        assert!(
            (first.2 - 0.2).abs() < 0.01 && (last.2 - 1.0).abs() < 0.01,
            "{first:?} {last:?}"
        );
        assert!(
            dist(first.3, (0.0, 0.0)) < 0.01 && dist(last.3, (0.5, -0.3)) < 0.01,
            "{first:?} {last:?}"
        );
        // in between, as far through the stroke as through the shape
        let mid = pts[pts.len() / 2];
        assert!((mid.2 - 0.6).abs() < 0.03, "{mid:?}");
        // 2 px apart
        assert!(
            pts.windows(2)
                .all(|w| dist((w[0].0, w[0].1), (w[1].0, w[1].1)) <= 2.01)
        );
    }

    #[test]
    fn a_shape_keeps_the_pace_of_its_stroke_but_no_pause_in_it() {
        // slowly at first, quickly at the end
        let times = |i: usize| {
            if i <= 5 {
                i as u32 * 40
            } else {
                200 + (i as u32 - 5) * 10
            }
        };
        let stroke = straight(|i, s| (s.0, s.1, s.2, s.3, times(i)));
        let shape: Vec<Pt> = (0..=500).map(|i| (i as f32 * 2.0, 0.0)).collect();
        let pts = along_outline(&shape, &Along::of(&stroke), 1.0);
        let at = |k: usize| pts[..=k].iter().map(|p| p.4).sum::<f64>();
        let (half, end) = (at(pts.len() / 2), at(pts.len() - 1));
        assert!(half > 3.0 * (end - half), "{half} of {end}");
        assert!(
            (end - 0.25).abs() < 0.02,
            "as long as the stroke took: {end} s"
        );
        // a long pause and a crawl on from it: no step of the shape stops there
        let stroke = straight(|i, s| {
            let x = if i == 6 { 500.6 } else { s.0 };
            (x, s.1, s.2, s.3, if i >= 6 { s.4 + 900 } else { s.4 })
        });
        let pts = along_outline(&shape, &Along::of(&stroke), 1.0);
        let longest = pts.iter().map(|p| p.4).fold(0.0f64, f64::max);
        assert!(longest < 0.01, "a step of {longest} s");
    }

    /// S18-T06: a closed shape's sides have a handle at their middle: dragged, the side moves
    /// (a rectangle's straight out, so it stays a rectangle).
    #[test]
    fn a_sides_middle_drags_the_side() {
        let rect = EditShape::Poly {
            pts: vec![[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]],
            closed: true,
            smooth: false,
            pressure: 0.5,
            rect: true,
            solid: None,
        };
        let h = handles(&rect);
        assert_eq!(h.len(), 8);
        assert_eq!(h[5], (200.0, 50.0), "the right side's middle");
        // dragged out to the right (and a little up, which a rectangle ignores)
        let EditShape::Poly { pts, .. } = move_handle(&rect, 5, (260.0, 40.0), false) else {
            panic!()
        };
        assert_eq!(
            pts,
            vec![[0.0, 0.0], [260.0, 0.0], [260.0, 100.0], [0.0, 100.0]]
        );
        // a triangle's side goes where it's dragged
        let tri = EditShape::Poly {
            pts: vec![[0.0, 0.0], [200.0, 0.0], [100.0, 150.0]],
            closed: true,
            smooth: false,
            pressure: 0.5,
            rect: false,
            solid: None,
        };
        let EditShape::Poly { pts, .. } = move_handle(&tri, 3, (100.0, -20.0), false) else {
            panic!()
        };
        assert_eq!(pts, vec![[0.0, -20.0], [200.0, -20.0], [100.0, 150.0]]);
    }

    /// A hand's triangle: corners `c`, started part way along a side or at a corner, a
    /// tremor, and its end short of or past where it began.
    fn hand_triangle(c: &[Pt; 3], start: f32, end: f32, shake: f32, seed: u32) -> Vec<Pt> {
        let mut seed = seed.wrapping_mul(2_654_435_761).wrapping_add(7);
        let mut rnd = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        let at = |u: f32| {
            let u = u.rem_euclid(3.0);
            let i = u.floor() as usize % 3;
            lerp(c[i], c[(i + 1) % 3], u - u.floor())
        };
        let n = 150;
        (0..=n)
            .map(|k| {
                let u = start + (3.0 + end) * k as f32 / n as f32;
                let p = at(u);
                (p.0 + rnd() * shake, p.1 + rnd() * shake)
            })
            .collect()
    }

    #[test]
    fn hand_drawn_triangles_snap_to_triangles() {
        let shapes: [[Pt; 3]; 4] = [
            [(200.0, 50.0), (350.0, 300.0), (50.0, 300.0)],
            [(100.0, 100.0), (400.0, 120.0), (180.0, 330.0)],
            [(60.0, 60.0), (300.0, 60.0), (60.0, 260.0)],
            [(200.0, 40.0), (260.0, 320.0), (120.0, 300.0)],
        ];
        let mut wrong = Vec::new();
        let mut total = 0;
        for (t, c) in shapes.iter().enumerate() {
            for start in [0.0, 0.03, 0.5, 1.2, 2.9] {
                for end in [-0.12, -0.05, 0.0, 0.06, 0.15] {
                    for shake in [0.0, 2.0, 4.0] {
                        for seed in 0..3 {
                            total += 1;
                            let s = recognise(&hand_triangle(c, start, end, shake, seed));
                            let k = s.as_ref().map(|s| s.kind);
                            if k != Some(Kind::Triangle) {
                                wrong.push(format!(
                                    "t{t} start {start} end {end} shake {shake}: {k:?}"
                                ));
                            }
                        }
                    }
                }
            }
        }
        // and with its corners rounded off, as a quick hand or Steady lines draws them
        let round = |p: Vec<Pt>, k: usize| {
            let mut p = p;
            for _ in 0..k {
                let w: Vec<Pt> = (0..p.len())
                    .map(|i| {
                        let lo = i.saturating_sub(4);
                        let hi = (i + 4).min(p.len() - 1);
                        centroid(&p[lo..=hi])
                    })
                    .collect();
                p = w;
            }
            p
        };
        for (t, c) in shapes.iter().enumerate() {
            for start in [0.0, 0.5, 1.2] {
                for end in [-0.05, 0.0, 0.06] {
                    for k in [1, 3, 6] {
                        total += 1;
                        let s = recognise(&round(hand_triangle(c, start, end, 2.0, 1), k));
                        let kind = s.as_ref().map(|s| s.kind);
                        if kind != Some(Kind::Triangle) {
                            wrong.push(format!(
                                "t{t} rounded {k} start {start} end {end}: {kind:?}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {total}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(25)]
        );
    }
}
