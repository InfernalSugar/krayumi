//! QuickShape (as in Procreate; the current app's `quickshape.ts`): hold still at the end of
//! a stroke and it becomes the clean shape it was trying to be: a line, polyline, curve,
//! triangle, rectangle, circle or ellipse. Plain geometry: path simplification and an
//! ellipse fit. (An open stroke that bends smoothly is a curve through its simplified
//! points, not a polyline of straight pieces; a loop drawn on past its start is a loop.)

pub type Pt = (f32, f32);

/// What a stroke snapped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Line,
    Polyline,
    /// an open stroke bending smoothly: a smooth curve through `points`
    Curve,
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

/// How far the points of `raw` are from the path `path`, on average.
fn mean_dist(raw: &[Pt], path: &[Pt]) -> f32 {
    raw.iter()
        .map(|p| {
            path.windows(2)
                .map(|w| seg_dist(*p, w[0], w[1]))
                .fold(f32::MAX, f32::min)
        })
        .sum::<f32>()
        / raw.len() as f32
}

/// Points for a smooth curve along a stroke: `pieces` + 1 of them, evenly along it, the
/// hand's wobble smoothed out (its ends where it ends).
fn curve_points(raw: &[Pt], pieces: usize) -> Vec<Pt> {
    let fine = resample(raw, (path_length(raw) / 200.0).max(0.5));
    let m = fine.len();
    let w = (m / 40).max(1);
    let at = |i: usize| -> Pt {
        if i == 0 || i == m - 1 {
            return fine[i];
        }
        // (as far each way, so the ends aren't pulled in)
        let w = w.min(i).min(m - 1 - i);
        let s = &fine[i - w..=i + w];
        let n = s.len() as f32;
        (
            s.iter().map(|p| p.0).sum::<f32>() / n,
            s.iter().map(|p| p.1).sum::<f32>() / n,
        )
    };
    (0..=pieces)
        .map(|k| at(((k * (m - 1)) as f32 / pieces as f32).round() as usize))
        .collect()
}

/// Where a stroke that goes round and on past its start ends as a loop: the point after it
/// has gone round (2 × `diag` along its way) that comes back nearest its start, if within
/// `near` and the stroke doesn't already end closer; otherwise its end (an index past it).
fn loop_end(raw: &[Pt], near: f32, diag: f32) -> usize {
    let first = raw[0];
    let mut way = 0.0;
    let mut best: Option<(usize, f32)> = None;
    for i in 1..raw.len() {
        way += dist(raw[i - 1], raw[i]);
        if way <= 2.0 * diag {
            continue;
        }
        let d = dist(first, raw[i]);
        if d < near && best.is_none_or(|(_, b)| d < b) {
            best = Some((i, d));
        }
    }
    match best {
        Some((i, d)) if d < dist(first, raw[raw.len() - 1]) && i + 1 >= 4 => i + 1,
        _ => raw.len(),
    }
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
    let near = (0.18 * diag).max(12.0);
    // a loop drawn on past where it began: the loop, up to where it came back nearest
    let raw = &raw[..loop_end(raw, near, diag)];
    let len = path_length(raw);
    let (first, last) = (raw[0], raw[raw.len() - 1]);
    // (going round: an ellipse's way round is from 2 (a flat one) to 2.2 (a circle) times
    // its box's diagonal; out and back along the same line is a line)
    let closed = dist(first, last) < near && len > 2.0 * diag;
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
        // (a curve may bend more often than a polyline turns)
        if simple.len() <= 9 {
            let poly = mean_dist(raw, &simple);
            // (bending smoothly: a curve through the corners fits it better than straight
            // pieces between them; with real corners it bulges off them)
            if simple.len() >= 3 {
                let points = curve_points(raw, ((simple.len() - 1) * 2).clamp(3, 8));
                let c = mean_dist(raw, &curve_through(&points, false, 16));
                if c < 0.035 * diag && c < 0.7 * poly {
                    return Some(Shape {
                        kind: Kind::Curve,
                        points,
                    });
                }
            }
            if simple.len() <= 6 && poly < 0.035 * diag {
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
            let smooth = s.kind == Kind::Curve;
            let pts = if closed {
                &s.points[..s.points.len() - 1]
            } else {
                &s.points[..]
            };
            EditShape::Poly {
                pts: pts.iter().map(|q| p(*q)).collect(),
                closed,
                pressure: pressure as f64,
                smooth,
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
            let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            if *closed && n == 4 {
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
            if *closed && n == 3 {
                // an even triangle stays even: it turns and grows about its middle as the
                // corner follows the pen
                let sides = [d(pts[0], pts[1]), d(pts[1], pts[2]), d(pts[2], pts[0])];
                let (mx, mn) = (
                    sides.iter().cloned().fold(0.0, f64::max),
                    sides.iter().cloned().fold(f64::MAX, f64::min),
                );
                if mx - mn <= 0.01 * mx {
                    let c = [
                        (pts[0][0] + pts[1][0] + pts[2][0]) / 3.0,
                        (pts[0][1] + pts[1][1] + pts[2][1]) / 3.0,
                    ];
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
            let r = (q[0] - c[0]).hypot(q[1] - c[1]).max(2.0);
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
            } else if *closed && n == 4 {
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
            } else if *closed && n == 3 {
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

/// Where a held snapped shape turns and grows from (Procreate: keep holding after the
/// snap and drag): a line's or curve's start, a closed shape's middle.
pub fn pivot(s: &EditShape) -> Pt {
    match s {
        EditShape::Ellipse { c, .. } => (c[0] as f32, c[1] as f32),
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
        EditShape::Poly { pts, .. } => {
            for p in pts.iter_mut() {
                *p = map(*p);
            }
        }
    }
    out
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
pub fn bar_choices(
    s: &EditShape,
    kept: Option<&EditShape>,
) -> Vec<(&'static str, &'static str, bool)> {
    let mut v = Vec::new();
    let is_perfect = {
        let (a, b) = (handles(s), handles(&perfect(s)));
        a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| dist(*p, *q) < 0.75)
    };
    match s {
        EditShape::Ellipse { circle, .. } => {
            v.push(("Ellipse", "Shape: free", !*circle && !is_perfect));
            v.push(("Circle", "Shape: perfect", *circle || is_perfect));
        }
        EditShape::Poly {
            pts,
            closed,
            smooth,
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
                (true, 4) => Some(("Rectangle", "Square")),
                _ => None,
            };
            if let Some((a, b)) = pair {
                v.push((a, "Shape: free", !is_perfect));
                v.push((b, "Shape: perfect", is_perfect));
            }
        }
    }
    v
}

/// "Straight" on an open stroke: one straight line from its first point to its last.
pub fn as_line(s: &EditShape) -> Option<EditShape> {
    match s {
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

/// "Ellipse" on a circle: an ellipse again, as wide as the circle is round. With `kept` (the
/// ellipse it was before Circle) its proportions and turn come back about the circle's middle
/// and size (a move or resize since kept); without, it's stretched a quarter one way and
/// squeezed the other, so the change shows. None when it's an ellipse already.
pub fn loosen(s: &EditShape, kept: Option<&EditShape>) -> Option<EditShape> {
    let EditShape::Ellipse {
        c,
        a,
        b,
        theta,
        pressure,
        ..
    } = *s
    else {
        return None;
    };
    // (an ellipse already: only its circle mark goes)
    if (a - b).abs() > 0.01 * a.max(b) {
        return bar_apply(s, "free");
    }
    let r = (a + b) / 2.0;
    let (ratio, theta) = match kept {
        Some(EditShape::Ellipse {
            a: ka,
            b: kb,
            theta: kt,
            ..
        }) if *ka > 0.0 && *kb > 0.0 && (ka - kb).abs() > 0.01 * ka.max(*kb) => (ka / kb, *kt),
        _ => (1.25f64 * 1.25, theta),
    };
    let k = ratio.sqrt();
    Some(EditShape::Ellipse {
        c,
        a: r * k,
        b: r / k,
        theta,
        circle: false,
        pressure,
    })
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
    fn ellipse_on_a_circle_makes_an_ellipse_again() {
        let drawn = EditShape::Ellipse {
            c: [100.0, 100.0],
            a: 80.0,
            b: 40.0,
            theta: 0.3,
            circle: false,
            pressure: 0.5,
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
                    assert_eq!(s.kind, Kind::Curve, "{name} ({amt} px, {seed})");
                    let off = strays(&s, &meant);
                    assert!(off < 12.0, "{name} ({amt} px, {seed}): {off:.1} px off");
                    // (its editable form is smooth: drawn and kept as a curve)
                    assert!(matches!(
                        editable(&s, 1.0),
                        EditShape::Poly { smooth: true, .. }
                    ));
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
                assert_eq!(s.kind, Kind::Circle, "{name}");
                let c = s
                    .points
                    .iter()
                    .fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
                let n = s.points.len() as f32;
                let r = dist((c.0 / n, c.1 / n), s.points[0]);
                assert!((r - 80.0).abs() < 8.0, "{name}: radius {r}");
            }
        }
    }
}
