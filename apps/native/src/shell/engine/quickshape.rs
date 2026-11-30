//! QuickShape (as in Procreate; the current app's `quickshape.ts`): hold still at the end of
//! a stroke and it becomes the clean shape it was trying to be: a line, polyline, triangle,
//! rectangle, circle or ellipse. Plain geometry: path simplification and an ellipse fit.

pub type Pt = (f32, f32);

/// What a stroke snapped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Line,
    Polyline,
    Triangle,
    Rectangle,
    Circle,
    Ellipse,
}

/// The clean shape: its kind and its path (closed shapes end where they start).
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub points: Vec<Pt>,
}

fn dist(a: Pt, b: Pt) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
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

/// Ramer–Douglas–Peucker.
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
    if dist(*out.last().unwrap(), last) > 0.5 {
        out.push(last);
    }
    out
}

fn path_length(pts: &[Pt]) -> f32 {
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

fn angle_at(a: Pt, b: Pt, c: Pt) -> f32 {
    let v1 = (a.0 - b.0, a.1 - b.1);
    let v2 = (c.0 - b.0, c.1 - b.1);
    let n = v1.0.hypot(v1.1) * v2.0.hypot(v2.1);
    let cos = (v1.0 * v2.0 + v1.1 * v2.1) / if n > 0.0 { n } else { 1.0 };
    cos.clamp(-1.0, 1.0).acos().to_degrees()
}

fn ellipse(pts: &[Pt]) -> Option<Shape> {
    let even = resample(pts, (path_length(pts) / 120.0).max(1.0));
    let n = even.len() as f32;
    let cx = even.iter().map(|p| p.0).sum::<f32>() / n;
    let cy = even.iter().map(|p| p.1).sum::<f32>() / n;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for &(x, y) in &even {
        sxx += (x - cx).powi(2);
        syy += (y - cy).powi(2);
        sxy += (x - cx) * (y - cy);
    }
    (sxx, syy, sxy) = (sxx / n, syy / n, sxy / n);
    let tr = sxx + syy;
    let det = sxx * syy - sxy * sxy;
    let root = (tr * tr / 4.0 - det).max(0.0).sqrt();
    let (l1, l2) = (tr / 2.0 + root, tr / 2.0 - root);
    let theta = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    // (points spread evenly on an ellipse have variance a²/2 along the major axis)
    let mut a = (2.0 * l1).sqrt();
    let mut b = (2.0 * l2.max(1e-6)).sqrt();
    if b < 3.0 {
        return None;
    }
    let (c, s) = (theta.cos(), theta.sin());
    let err: f32 = even
        .iter()
        .map(|&(x, y)| {
            let (u, v) = ((x - cx) * c + (y - cy) * s, -(x - cx) * s + (y - cy) * c);
            ((u / a).hypot(v / b) - 1.0).abs()
        })
        .sum();
    if err / n > 0.16 {
        return None;
    }
    let round = a / b < 1.15;
    if round {
        a = (a + b) / 2.0;
        b = a;
    }
    let points = (0..=72)
        .map(|i| {
            let t = i as f32 / 72.0 * std::f32::consts::TAU;
            let (u, v) = (a * t.cos(), b * t.sin());
            (cx + u * c - v * s, cy + u * s + v * c)
        })
        .collect();
    Some(Shape {
        kind: if round { Kind::Circle } else { Kind::Ellipse },
        points,
    })
}

/// The clean shape a stroke was trying to be, or None if it isn't clear.
pub fn recognise(raw: &[Pt]) -> Option<Shape> {
    if raw.len() < 4 {
        return None;
    }
    let len = path_length(raw);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in raw {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let diag = (x1 - x0).hypot(y1 - y0);
    if len < 20.0 || diag < 12.0 {
        return None;
    }
    let (first, last) = (raw[0], raw[raw.len() - 1]);
    let closed = dist(first, last) < (0.18 * diag).max(12.0) && len > 2.2 * diag;
    let simple = simplify(raw, (0.06 * diag).max(3.0));
    if !closed {
        let dev = raw
            .iter()
            .map(|p| seg_dist(*p, first, last))
            .fold(0.0, f32::max);
        if dev <= 0.07 * dist(first, last) {
            return Some(Shape {
                kind: Kind::Line,
                points: vec![first, last],
            });
        }
        if simple.len() <= 6 {
            let mean = raw
                .iter()
                .map(|p| {
                    simple
                        .windows(2)
                        .map(|w| seg_dist(*p, w[0], w[1]))
                        .fold(f32::MAX, f32::min)
                })
                .sum::<f32>()
                / raw.len() as f32;
            if mean < 0.035 * diag {
                return Some(Shape {
                    kind: Kind::Polyline,
                    points: simple,
                });
            }
        }
        return None;
    }
    // closed: the corners of the simplified loop (the closing duplicate dropped)
    let mut lp = simple.clone();
    if lp.len() > 1 && dist(lp[0], lp[lp.len() - 1]) < (0.18 * diag).max(12.0) {
        lp.pop();
    }
    let n = lp.len();
    let corner = |i: usize| angle_at(lp[(i + n - 1) % n], lp[i], lp[(i + 1) % n]);
    if n == 3 {
        let mut points = lp.clone();
        points.push(lp[0]);
        return Some(Shape {
            kind: Kind::Triangle,
            points,
        });
    }
    if n == 4 && (0..4).all(|i| (corner(i) - 90.0).abs() < 25.0) {
        let mut points = lp.clone();
        points.push(lp[0]);
        return Some(Shape {
            kind: Kind::Rectangle,
            points,
        });
    }
    ellipse(raw)
}

// ---- Edit Shape: a snapped shape's corners or axes, dragged (the current app's
// `shape-edit.ts`) ----

pub use krayumi_together::lines::EditShape;

/// The editable form of a snapped shape.
pub fn editable(s: &Shape, pressure: f32) -> EditShape {
    let p = |q: Pt| [q.0 as f64, q.1 as f64];
    match s.kind {
        Kind::Circle | Kind::Ellipse => {
            // (73 points from t = 0, the end of the first axis, round to 2π)
            let ring = &s.points[..s.points.len() - 1];
            let n = ring.len() as f32;
            let c = (
                ring.iter().map(|q| q.0).sum::<f32>() / n,
                ring.iter().map(|q| q.1).sum::<f32>() / n,
            );
            let p0 = s.points[0];
            let q = s.points[(s.points.len() as f32 / 4.0).round() as usize];
            EditShape::Ellipse {
                c: p(c),
                a: dist(c, p0) as f64,
                b: dist(c, q) as f64,
                theta: ((p0.1 - c.1).atan2(p0.0 - c.0)) as f64,
                circle: s.kind == Kind::Circle,
                pressure: pressure as f64,
            }
        }
        _ => {
            let closed = matches!(s.kind, Kind::Triangle | Kind::Rectangle);
            let pts = if closed {
                &s.points[..s.points.len() - 1]
            } else {
                &s.points[..]
            };
            EditShape::Poly {
                pts: pts.iter().map(|q| p(*q)).collect(),
                closed,
                pressure: pressure as f64,
                smooth: false,
            }
        }
    }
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
        EditShape::Ellipse { c, a, b, theta, .. } => {
            let (cs, sn) = (theta.cos() as f32, theta.sin() as f32);
            (0..=72)
                .map(|i| {
                    let t = i as f32 / 72.0 * std::f32::consts::TAU;
                    let (u, v) = (*a as f32 * t.cos(), *b as f32 * t.sin());
                    (c[0] as f32 + u * cs - v * sn, c[1] as f32 + u * sn + v * cs)
                })
                .collect()
        }
    }
}

/// Where its drag handles sit.
pub fn handles(s: &EditShape) -> Vec<Pt> {
    match s {
        EditShape::Poly { pts, .. } => pts.iter().map(|q| pt(*q)).collect(),
        EditShape::Ellipse { c, a, b, theta, .. } => {
            let (cs, sn) = (theta.cos(), theta.sin());
            vec![
                pt(*c),
                pt([c[0] + a * cs, c[1] + a * sn]),
                pt([c[0] - b * sn, c[1] + b * cs]),
            ]
        }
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
    let q = [p.0 as f64, p.1 as f64];
    let mut out = s.clone();
    match &mut out {
        EditShape::Poly { pts, closed, .. } => {
            let n = pts.len();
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
            let r = (((q[0] - c[0]).hypot(q[1] - c[1])) as f64).max(2.0);
            if i == 1 {
                let p2 = if shift { snap_angle(pt(*c), p) } else { p };
                *theta = ((p2.1 as f64 - c[1]).atan2(p2.0 as f64 - c[0])) as f64;
                let old = *a;
                *a = r;
                if *circle {
                    *b = r;
                } else if shift {
                    *b *= r / old.max(1e-6);
                }
            } else {
                let old = *b;
                *b = r;
                if *circle {
                    *a = r;
                } else if shift {
                    *a *= r / old.max(1e-6);
                }
            }
        }
    }
    out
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
        EditShape::Poly { pts, closed, .. } => {
            let n = pts.len();
            if !*closed && n == 2 {
                let r = snap_angle(pt(pts[0]), pt(pts[1]));
                pts[1] = [r.0 as f64, r.1 as f64];
            } else if *closed && (n == 3 || n == 4) {
                let c = [
                    pts.iter().map(|p| p[0]).sum::<f64>() / n as f64,
                    pts.iter().map(|p| p[1]).sum::<f64>() / n as f64,
                ];
                let r = pts
                    .iter()
                    .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
                    .sum::<f64>()
                    / n as f64;
                let a0 = (pts[0][1] - c[1]).atan2(pts[0][0] - c[0]);
                for (k, v) in pts.iter_mut().enumerate() {
                    let a = a0 + k as f64 * std::f64::consts::TAU / n as f64;
                    *v = [c[0] + r * a.cos(), c[1] + r * a.sin()];
                }
            }
        }
    }
    out
}

/// Its pressure.
pub fn pressure(s: &EditShape) -> f32 {
    match s {
        EditShape::Poly { pressure, .. } | EditShape::Ellipse { pressure, .. } => *pressure as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(recognise(&circle).unwrap().kind, Kind::Circle);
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
}
