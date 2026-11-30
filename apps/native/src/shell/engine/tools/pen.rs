//! The Pen path (P), as the current app's `pen-path.ts`: click for a corner, drag out of a
//! new point for smooth handles, click the first point to close; the path stays editable
//! until it's stroked with the brush or filled.

pub type Pt = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub p: Pt,
    /// handle towards the previous anchor (= p for a corner)
    pub hin: Pt,
    /// handle towards the next anchor
    pub hout: Pt,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PenPath {
    pub anchors: Vec<Anchor>,
    pub closed: bool,
}

/// Which part of an anchor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    P,
    In,
    Out,
}

pub fn corner(p: Pt) -> Anchor {
    Anchor { p, hin: p, hout: p }
}

/// Point at t (0–1) on the cubic from a to b.
fn cubic(a: &Anchor, b: &Anchor, t: f32) -> Pt {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    (
        k[0] * a.p.0 + k[1] * a.hout.0 + k[2] * b.hin.0 + k[3] * b.p.0,
        k[0] * a.p.1 + k[1] * a.hout.1 + k[2] * b.hin.1 + k[3] * b.p.1,
    )
}

/// The path's segments as anchor pairs (with the closing one when closed).
fn segments(path: &PenPath) -> Vec<(Anchor, Anchor)> {
    let a = &path.anchors;
    let mut out: Vec<(Anchor, Anchor)> = a.windows(2).map(|w| (w[0], w[1])).collect();
    if path.closed && a.len() > 2 {
        out.push((a[a.len() - 1], a[0]));
    }
    out
}

/// Points along the path about `step` px apart (for stroking and filling).
pub fn sample_path(path: &PenPath, step: f32) -> Vec<Pt> {
    let segs = segments(path);
    if segs.is_empty() {
        return path.anchors.first().map(|a| vec![a.p]).unwrap_or_default();
    }
    let mut out = vec![segs[0].0.p];
    for (a, b) in &segs {
        // a fine polyline first, then even spacing along it
        let fine: Vec<Pt> = (0..=64).map(|i| cubic(a, b, i as f32 / 64.0)).collect();
        let mut carry = 0.0;
        for w in fine.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let len = (x1 - x0).hypot(y1 - y0);
            let mut d = step - carry;
            while d <= len {
                let t = d / len;
                out.push((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t));
                d += step;
            }
            carry = len - (d - step);
        }
        out.push(b.p);
    }
    out
}

/// What's under the pointer: an anchor, one of its handles, or nothing.
pub fn hit_path(path: &PenPath, p: Pt, r: f32) -> Option<(usize, Part)> {
    let near = |q: Pt| (q.0 - p.0).hypot(q.1 - p.1) <= r;
    for (i, a) in path.anchors.iter().enumerate().rev() {
        if near(a.p) {
            return Some((i, Part::P));
        }
        if a.hout != a.p && near(a.hout) {
            return Some((i, Part::Out));
        }
        if a.hin != a.p && near(a.hin) {
            return Some((i, Part::In));
        }
    }
    None
}

/// Drag part of an anchor to `to`. Moving the point carries its handles along; moving a
/// handle mirrors the other one (a smooth point) unless `broken`.
pub fn drag_part(path: &mut PenPath, index: usize, part: Part, to: Pt, broken: bool) {
    let Some(a) = path.anchors.get_mut(index) else {
        return;
    };
    match part {
        Part::P => {
            let (dx, dy) = (to.0 - a.p.0, to.1 - a.p.1);
            a.p = to;
            a.hin = (a.hin.0 + dx, a.hin.1 + dy);
            a.hout = (a.hout.0 + dx, a.hout.1 + dy);
        }
        Part::Out | Part::In => {
            let mirror = (2.0 * a.p.0 - to.0, 2.0 * a.p.1 - to.1);
            if part == Part::Out {
                a.hout = to;
                if !broken {
                    a.hin = mirror;
                }
            } else {
                a.hin = to;
                if !broken {
                    a.hout = mirror;
                }
            }
        }
    }
}

/// A light touch at the ends, like a hand-drawn line (an open path, tapered), as the
/// current app's `penStroke`.
pub fn pressure_at(i: usize, n: usize, taper: bool, closed: bool) -> f32 {
    let k = i as f32 / (n.max(2) - 1) as f32;
    if taper && !closed {
        0.25 + 0.6 * (std::f32::consts::PI * k).sin()
    } else {
        0.7
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // (the current app's pen-path.test.ts)
    fn line() -> PenPath {
        PenPath {
            anchors: vec![corner((0.0, 0.0)), corner((100.0, 0.0))],
            closed: false,
        }
    }

    #[test]
    fn a_straight_segment_is_sampled_evenly_from_end_to_end() {
        let pts = sample_path(&line(), 10.0);
        assert_eq!(pts[0], (0.0, 0.0));
        assert_eq!(*pts.last().unwrap(), (100.0, 0.0));
        assert!(pts.len() >= 10);
        for i in 1..pts.len() - 1 {
            let d = (pts[i].0 - pts[i - 1].0).hypot(pts[i].1 - pts[i - 1].1);
            assert!((d - 10.0).abs() < 0.5, "{d}");
        }
    }

    #[test]
    fn dragging_out_a_handle_bends_the_curve_mirrored_and_moving_a_point_carries_them() {
        let mut bent = line();
        drag_part(&mut bent, 0, Part::Out, (0.0, 60.0), false);
        assert_eq!(bent.anchors[0].hin, (0.0, -60.0));
        let ys: Vec<f32> = sample_path(&bent, 5.0).iter().map(|p| p.1).collect();
        assert!(ys.iter().cloned().fold(f32::MIN, f32::max) > 10.0);
        drag_part(&mut bent, 0, Part::P, (10.0, 10.0), false);
        assert_eq!(bent.anchors[0].hout, (10.0, 70.0));
    }

    #[test]
    fn closing_adds_the_last_segment_and_points_are_found() {
        let tri = PenPath {
            anchors: vec![
                corner((0.0, 0.0)),
                corner((100.0, 0.0)),
                corner((50.0, 80.0)),
            ],
            closed: true,
        };
        assert_eq!(*sample_path(&tri, 5.0).last().unwrap(), (0.0, 0.0));
        let mut bent = line();
        drag_part(&mut bent, 1, Part::Out, (140.0, 0.0), false);
        assert_eq!(hit_path(&bent, (101.0, 1.0), 4.0), Some((1, Part::P)));
        assert_eq!(hit_path(&bent, (139.0, 0.0), 4.0), Some((1, Part::Out)));
        assert_eq!(hit_path(&bent, (50.0, 50.0), 4.0), None);
    }
}
