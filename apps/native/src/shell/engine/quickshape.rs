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
