//! Deformers (S23-T07): ways to bend a drawing that bones can't, as Toon Boom's deformers
//! do. Each moves the points of a rig's rest drawing; the bones then bend the result, so
//! they mix (a curve bends a limb, the bones swing it).
//!
//! - **Curve:** a bendy line through a limb (a smooth curve through its points). Each point
//!   of the drawing near it keeps its place along the line and its distance across it, so
//!   bending the line bends a rubber-hose arm smoothly, keeping its thickness.
//! - **Envelope:** handles round an outline. A point inside is a blend of the handles (mean
//!   value coordinates), so pulling one swells or squeezes the shape smoothly.
//! - **Mesh:** a free grid. A point inside a cell follows its four corners.
//! - **Squash and stretch:** squashed along one way and stretched across it by as much,
//!   towards a point (a ball's bottom), so the area stays the same.
//!
//! Each is keyed on frames (its points moved), eased between keys as pose keys are.

pub use ppstudio::{DeformKey, Deformer};

type P = (f32, f32);

/// An ease as pose keys have it, on `t` from 0 to 1.
fn eased(ease: &str, t: f32) -> f32 {
    match ease {
        "in" => t * t,
        "out" => 1.0 - (1.0 - t) * (1.0 - t),
        "inout" => t * t * (3.0 - 2.0 * t),
        "hold" => 0.0,
        _ => t,
    }
}

/// The points a deformer starts from with no keys: its rest points (a squash: no squash).
pub fn rest_points(d: &Deformer) -> Vec<P> {
    if d.kind == "squash" {
        return vec![(0.0, 90.0)];
    }
    d.rest.iter().map(|p| (p[0], p[1])).collect()
}

/// A deformer's points on a frame (between frames too), from its keys.
pub fn points_at(d: &Deformer, frame: f32) -> Vec<P> {
    let keys = &d.keys;
    let get = |k: &DeformKey| -> Vec<P> { k.pts.iter().map(|p| (p[0], p[1])).collect() };
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return rest_points(d);
    };
    if frame <= first.frame as f32 {
        return get(first);
    }
    if frame >= last.frame as f32 {
        return get(last);
    }
    let i = keys
        .iter()
        .rposition(|k| k.frame as f32 <= frame)
        .unwrap_or(0)
        .min(keys.len() - 2);
    let (a, b) = (&keys[i], &keys[i + 1]);
    let t = ((frame - a.frame as f32) / (b.frame - a.frame).max(1) as f32).clamp(0.0, 1.0);
    let t = eased(&a.ease, t);
    get(a)
        .into_iter()
        .zip(get(b))
        .map(|(p, q)| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t))
        .collect()
}

/// A smooth curve through points (Catmull–Rom), `per` samples a span.
pub fn spline(pts: &[P], per: usize) -> Vec<P> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity((pts.len() - 1) * per + 1);
    for i in 0..pts.len() - 1 {
        let p0 = pts[i.saturating_sub(1)];
        let (p1, p2) = (pts[i], pts[i + 1]);
        let p3 = pts[(i + 2).min(pts.len() - 1)];
        for k in 0..per {
            let t = k as f32 / per as f32;
            let (t2, t3) = (t * t, t * t * t);
            let cr = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            out.push((cr(p0.0, p1.0, p2.0, p3.0), cr(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// A curve's samples measured: each one's distance along it from the start.
fn lengths(s: &[P]) -> Vec<f32> {
    let mut acc = 0.0;
    let mut out = vec![0.0];
    for w in s.windows(2) {
        acc += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        out.push(acc);
    }
    out
}

/// The point at `u` (0 to 1 of the way along by length) of a curve's samples, and its
/// direction there (a unit vector).
fn along(s: &[P], len: &[f32], u: f32) -> (P, P) {
    let total = *len.last().unwrap_or(&0.0);
    if s.len() < 2 || total <= 0.0 {
        return (s.first().copied().unwrap_or((0.0, 0.0)), (1.0, 0.0));
    }
    let want = u.clamp(0.0, 1.0) * total;
    let i = len.partition_point(|l| *l < want).clamp(1, s.len() - 1);
    let (a, b) = (s[i - 1], s[i]);
    let seg = (len[i] - len[i - 1]).max(1e-6);
    let t = ((want - len[i - 1]) / seg).clamp(0.0, 1.0);
    let d = ((b.0 - a.0) / seg, (b.1 - a.1) / seg);
    ((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), d)
}

/// A curve deformer: where `p` goes when the line through `rest` bends to `now`. Points
/// within `reach` of the line follow it fully, fading out to twice as far.
pub fn curve_map(rest: &[P], now: &[P], reach: f32, p: P) -> P {
    if rest.len() < 2 || now.len() != rest.len() {
        return p;
    }
    let (rs, ns) = (spline(rest, 24), spline(now, 24));
    let (rl, nl) = (lengths(&rs), lengths(&ns));
    let total = *rl.last().unwrap_or(&0.0);
    if total <= 0.0 {
        return p;
    }
    // the nearest place on the line at rest: how far along, how far across
    let mut best = (f32::MAX, 0.0f32, 0.0f32, 0.0f32);
    for i in 0..rs.len() - 1 {
        let (a, b) = (rs[i], rs[i + 1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = (dx * dx + dy * dy).max(1e-9);
        let raw = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2;
        let t = raw.clamp(0.0, 1.0);
        let q = (a.0 + dx * t, a.1 + dy * t);
        let dist = (p.0 - q.0).hypot(p.1 - q.1);
        if dist < best.0 {
            let l = l2.sqrt();
            // past the ends: along the end's direction
            let beyond = if (i == 0 && raw < 0.0) || (i == rs.len() - 2 && raw > 1.0) {
                (raw - t) * l
            } else {
                0.0
            };
            let across = ((p.0 - a.0) * -dy + (p.1 - a.1) * dx) / l;
            best = (dist, (rl[i] + t * l) / total, across, beyond);
        }
    }
    let (dist, u, across, beyond) = best;
    let k = {
        let r = reach.max(1.0);
        let x = ((dist - r) / r).clamp(0.0, 1.0);
        1.0 - x * x * (3.0 - 2.0 * x)
    };
    if k <= 0.0 {
        return p;
    }
    let (q, d) = along(&ns, &nl, u);
    // (the line's length changes: across stays, along scales with it)
    let n = (-d.1, d.0);
    let moved = (
        q.0 + n.0 * across + d.0 * beyond,
        q.1 + n.1 * across + d.1 * beyond,
    );
    (p.0 + (moved.0 - p.0) * k, p.1 + (moved.1 - p.1) * k)
}

/// Whether `p` is inside the outline.
fn inside(poly: &[P], p: P) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

/// An envelope: where `p` goes when the outline's handles move from `rest` to `now` (a
/// point outside the outline stays).
pub fn envelope_map(rest: &[P], now: &[P], p: P) -> P {
    let n = rest.len();
    if n < 3 || now.len() != n || !inside(rest, p) {
        return p;
    }
    // mean value coordinates
    let mut w = vec![0.0f32; n];
    let v: Vec<P> = rest.iter().map(|q| (q.0 - p.0, q.1 - p.1)).collect();
    let r: Vec<f32> = v.iter().map(|q| q.0.hypot(q.1)).collect();
    for (i, ri) in r.iter().enumerate() {
        if *ri < 1e-4 {
            return now[i];
        }
    }
    let tan_half = |i: usize| {
        let j = (i + 1) % n;
        let cross = v[i].0 * v[j].1 - v[i].1 * v[j].0;
        let dot = v[i].0 * v[j].0 + v[i].1 * v[j].1;
        let a = cross.atan2(dot);
        (a / 2.0).tan()
    };
    let t: Vec<f32> = (0..n).map(tan_half).collect();
    for i in 0..n {
        w[i] = (t[(i + n - 1) % n] + t[i]) / r[i];
    }
    let sum: f32 = w.iter().sum();
    if sum.abs() < 1e-9 {
        return p;
    }
    let mut out = (0.0, 0.0);
    for i in 0..n {
        out.0 += w[i] / sum * now[i].0;
        out.1 += w[i] / sum * now[i].1;
    }
    out
}

/// A mesh: where `p` goes when the grid (`cols` a row, at rest an even grid) moves to `now`.
pub fn mesh_map(rest: &[P], now: &[P], cols: usize, p: P) -> P {
    if cols < 2
        || rest.len() < cols * 2
        || now.len() != rest.len()
        || !rest.len().is_multiple_of(cols)
    {
        return p;
    }
    let rows = rest.len() / cols;
    let (a, b) = (rest[0], rest[rest.len() - 1]);
    let (w, h) = (b.0 - a.0, b.1 - a.1);
    if w.abs() < 1e-3 || h.abs() < 1e-3 {
        return p;
    }
    let fx = (p.0 - a.0) / w * (cols - 1) as f32;
    let fy = (p.1 - a.1) / h * (rows - 1) as f32;
    if fx < 0.0 || fy < 0.0 || fx > (cols - 1) as f32 || fy > (rows - 1) as f32 {
        return p;
    }
    let (i, j) = (
        (fx.floor() as usize).min(cols - 2),
        (fy.floor() as usize).min(rows - 2),
    );
    let (u, v) = (fx - i as f32, fy - j as f32);
    let at = |i: usize, j: usize| now[j * cols + i];
    let (c00, c10, c01, c11) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
    let top = (c00.0 + (c10.0 - c00.0) * u, c00.1 + (c10.1 - c00.1) * u);
    let bot = (c01.0 + (c11.0 - c01.0) * u, c01.1 + (c11.1 - c01.1) * u);
    (top.0 + (bot.0 - top.0) * v, top.1 + (bot.1 - top.1) * v)
}

/// Squash and stretch: `amount` stretches along `angle` (degrees, screen y down) by 1 +
/// amount and squeezes across by as much, about `pivot`: the area stays the same.
pub fn squash_map(pivot: P, amount: f32, angle: f32, p: P) -> P {
    let k = (1.0 + amount).clamp(0.1, 4.0);
    let (s, c) = angle.to_radians().sin_cos();
    let (dx, dy) = (p.0 - pivot.0, p.1 - pivot.1);
    // along and across the axis
    let a = dx * c + dy * s;
    let b = -dx * s + dy * c;
    let (a, b) = (a * k, b / k);
    (pivot.0 + a * c - b * s, pivot.1 + a * s + b * c)
}

/// Where point `p` of the rest drawing goes with one deformer, its points `now`.
pub fn map_one(d: &Deformer, now: &[P], p: P) -> P {
    let rest: Vec<P> = d.rest.iter().map(|q| (q[0], q[1])).collect();
    match d.kind.as_str() {
        "curve" => curve_map(&rest, now, d.reach, p),
        "envelope" => envelope_map(&rest, now, p),
        "mesh" => mesh_map(&rest, now, d.cols as usize, p),
        "squash" => match (rest.first(), now.first()) {
            (Some(pivot), Some(v)) => squash_map(*pivot, v.0, v.1, p),
            _ => p,
        },
        _ => p,
    }
}

/// The deformers on a frame: each one's points (as `points_at`), ready to map points.
pub fn at_frame(ds: &[Deformer], frame: f32) -> Vec<Vec<P>> {
    ds.iter().map(|d| points_at(d, frame)).collect()
}

/// Where point `p` of the rest drawing goes with every deformer, in turn.
pub fn map_all(ds: &[Deformer], now: &[Vec<P>], p: P) -> P {
    ds.iter().zip(now).fold(p, |q, (d, pts)| map_one(d, pts, q))
}

/// A 5 × 5 mesh over a joint at `c`, `half` to each side, its outside points staying put (it
/// meets the rest of the drawing).
pub fn over_joint(c: P, half: f32) -> Deformer {
    Deformer {
        kind: "mesh".into(),
        rest: (0..25)
            .map(|k| {
                let (i, j) = (k % 5, k / 5);
                [
                    c.0 + half * (i as f32 / 2.0 - 1.0),
                    c.1 + half * (j as f32 / 2.0 - 1.0),
                ]
            })
            .collect(),
        cols: 5,
        fixed_edge: true,
        ..Deformer::default()
    }
}

/// Whether point `k` of a deformer can be dragged (a mesh over a joint: not its edge).
pub fn free_point(d: &Deformer, k: usize) -> bool {
    if !d.fixed_edge || d.cols < 2 {
        return true;
    }
    let cols = d.cols as usize;
    let (i, j, rows) = (k % cols, k / cols, d.rest.len() / cols);
    i > 0 && i + 1 < cols && j > 0 && j + 1 < rows
}

/// A new deformer of `kind` over a drawing's paint (its box `x0 y0 x1 y1`): an envelope of
/// eight handles round it, a 4 × 4 mesh over it, a squash towards its bottom middle. (A
/// curve's points are given.)
pub fn new_over(kind: &str, b: (f32, f32, f32, f32)) -> Option<Deformer> {
    let (x0, y0, x1, y1) = b;
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (rx, ry) = ((x1 - x0) / 2.0 + 12.0, (y1 - y0) / 2.0 + 12.0);
    let rest: Vec<[f32; 2]> = match kind {
        "envelope" => (0..8)
            .map(|k| {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                // (a little outside the paint's ellipse, round its corners)
                [cx + rx * 1.42 * a.cos(), cy + ry * 1.42 * a.sin()]
            })
            .collect(),
        "mesh" => (0..4)
            .flat_map(|j| {
                (0..4).map(move |i| {
                    [
                        x0 - 12.0 + (x1 - x0 + 24.0) * i as f32 / 3.0,
                        y0 - 12.0 + (y1 - y0 + 24.0) * j as f32 / 3.0,
                    ]
                })
            })
            .collect(),
        "squash" => vec![[cx, y1]],
        _ => return None,
    };
    Some(Deformer {
        kind: kind.to_string(),
        rest,
        cols: if kind == "mesh" { 4 } else { 0 },
        reach: 0.0,
        keys: Vec::new(),
        fixed_edge: false,
    })
}

/// A deformer's name as shown.
pub fn name_of(d: &Deformer, i: usize) -> String {
    let k = match d.kind.as_str() {
        "curve" => "Curve",
        "envelope" => "Envelope",
        "mesh" => "Mesh",
        _ => "Squash & stretch",
    };
    format!("{k} {}", i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: P, b: P, tol: f32) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < tol
    }

    #[test]
    fn a_curve_left_alone_moves_nothing_and_bent_carries_the_limb() {
        let rest = [(100.0, 100.0), (200.0, 100.0), (300.0, 100.0)];
        for p in [(150.0, 105.0), (290.0, 94.0), (100.0, 100.0)] {
            assert!(near(curve_map(&rest, &rest, 20.0, p), p, 0.05));
        }
        // bent down at a right angle round the middle
        let now = [(100.0, 100.0), (200.0, 100.0), (200.0, 200.0)];
        let end = curve_map(&rest, &now, 20.0, (300.0, 100.0));
        assert!(near(end, (200.0, 200.0), 4.0), "{end:?}");
        // a point 8 px across the line stays 8 px across it
        let q = curve_map(&rest, &now, 20.0, (300.0, 108.0));
        assert!(near(q, (192.0, 200.0), 4.0), "{q:?}");
        // far away: left alone
        assert_eq!(curve_map(&rest, &now, 20.0, (200.0, 300.0)), (200.0, 300.0));
    }

    #[test]
    fn an_envelope_blends_its_handles_inside_only() {
        let rest = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        assert!(near(
            envelope_map(&rest, &rest, (30.0, 60.0)),
            (30.0, 60.0),
            0.01
        ));
        // the right side pulled out 50: the middle goes half as far
        let now = [(0.0, 0.0), (150.0, 0.0), (150.0, 100.0), (0.0, 100.0)];
        let m = envelope_map(&rest, &now, (50.0, 50.0));
        assert!(near(m, (75.0, 50.0), 0.5), "{m:?}");
        assert_eq!(envelope_map(&rest, &now, (200.0, 50.0)), (200.0, 50.0));
    }

    #[test]
    fn a_mesh_follows_its_corners() {
        let rest: Vec<P> = (0..3)
            .flat_map(|j| (0..3).map(move |i| (i as f32 * 50.0, j as f32 * 50.0)))
            .collect();
        assert!(near(
            mesh_map(&rest, &rest, 3, (30.0, 70.0)),
            (30.0, 70.0),
            0.01
        ));
        let mut now = rest.clone();
        now[4] = (50.0, 30.0); // the middle point up 20
        assert!(near(
            mesh_map(&rest, &now, 3, (50.0, 50.0)),
            (50.0, 30.0),
            0.01
        ));
        assert!(near(
            mesh_map(&rest, &now, 3, (25.0, 25.0)),
            (25.0, 20.0),
            0.01
        ));
        assert_eq!(mesh_map(&rest, &now, 3, (150.0, 50.0)), (150.0, 50.0));
    }

    #[test]
    fn squash_and_stretch_keeps_the_area() {
        // a unit square's corners about a pivot: the stretched shape's area is the same
        let sq = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        for (amount, angle) in [(0.5, 90.0), (-0.4, 90.0), (0.8, 30.0)] {
            let m: Vec<P> = sq
                .iter()
                .map(|p| squash_map((5.0, 10.0), amount, angle, *p))
                .collect();
            let area = (0..4)
                .map(|i| {
                    let (a, b) = (m[i], m[(i + 1) % 4]);
                    a.0 * b.1 - b.0 * a.1
                })
                .sum::<f32>()
                .abs()
                / 2.0;
            assert!((area - 100.0).abs() < 0.01, "{amount} {angle}: {area}");
        }
        // stretched up: taller, thinner, the pivot stays
        let top = squash_map((5.0, 10.0), 0.5, 90.0, (5.0, 0.0));
        assert!(near(top, (5.0, -5.0), 0.01), "{top:?}");
        assert_eq!(squash_map((5.0, 10.0), 0.5, 90.0, (5.0, 10.0)), (5.0, 10.0));
    }

    #[test]
    fn keys_ease_the_points() {
        let d = Deformer {
            kind: "mesh".into(),
            rest: vec![[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [10.0, 10.0]],
            cols: 2,
            reach: 0.0,
            keys: vec![
                DeformKey {
                    frame: 0,
                    pts: vec![[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [10.0, 10.0]],
                    ease: "linear".into(),
                },
                DeformKey {
                    frame: 10,
                    pts: vec![[0.0, 0.0], [20.0, 0.0], [0.0, 10.0], [10.0, 10.0]],
                    ease: "linear".into(),
                },
            ],
            fixed_edge: false,
        };
        assert_eq!(points_at(&d, 5.0)[1], (15.0, 0.0));
        assert_eq!(points_at(&d, 50.0)[1], (20.0, 0.0));
        let none = Deformer {
            keys: vec![],
            ..d.clone()
        };
        assert_eq!(points_at(&none, 3.0)[1], (10.0, 0.0));
    }
}
