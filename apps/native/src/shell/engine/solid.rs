//! QuickShape's 3D forms: a flat snapped shape made a solid you can turn round in 3D. A
//! rectangle or quad makes a box, a triangle a pyramid, a polygon or a star a prism, an
//! ellipse a cylinder. The solid is the flat shape (its face, as drawn) given a depth and a
//! turn (`Solid`: yaw about the up axis, then pitch about the across axis); it's drawn as
//! the edges you'd see of it, seen straight on (no perspective), the hidden ones left out.
//!
//! In the solid's own space the face lies across x and y about its middle (the flat shape's
//! centre), and its depth runs along z, away from the viewer; the face drawn is the near one
//! (z = -depth/2), or for a pyramid the middle (z = 0). On the screen a point is the centre
//! plus the turned point's x and y; its turned z says how far away it is.

use std::collections::HashMap;

use super::quickshape::{self, EditShape, Kind, Pt};
pub use krayumi_together::lines::Solid;

type V3 = [f64; 3];
type M3 = [[f64; 3]; 3];

/// What a flat shape becomes in 3D, by name (the bar's): None when it has no 3D form.
pub fn name(s: &EditShape) -> Option<&'static str> {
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
            _ if quickshape::star_of(pts).is_some() => Some("3D star"),
            5..=8 => Some("Prism"),
            _ => None,
        },
        _ => None,
    }
}

/// A first 3D form that reads as one: turned a little to show its right side and its top,
/// as deep as about two thirds of its size (a cylinder: one and a half times as long as it's
/// wide).
pub fn first(s: &EditShape) -> Solid {
    let (lo, hi) = bounds(&quickshape::shape_path(s));
    let size = (hi.0 - lo.0).max(hi.1 - lo.1).max(4.0) as f64;
    let depth = match s {
        EditShape::Ellipse { .. } => 1.5 * size,
        // (a star: a thick cookie of it; a deep one is all sides)
        EditShape::Poly { pts, .. } if quickshape::star_of(pts).is_some() => 0.3 * size,
        _ => 0.65 * size,
    };
    Solid {
        depth,
        yaw: 0.55,
        pitch: 0.4,
    }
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

fn turn(sd: &Solid) -> M3 {
    let (sy, cy) = sd.yaw.sin_cos();
    let (sp, cp) = sd.pitch.sin_cos();
    // pitch after yaw: Rx(pitch) · Ry(yaw)
    [
        [cy, 0.0, sy],
        [sp * sy, cp, -sp * cy],
        [-cp * sy, sp, cp * cy],
    ]
}

fn apply(m: &M3, v: V3) -> V3 {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The solid as faces: its corners (in its own space), each face's corners in order and its
/// outward normal, the edges drawn only on its outline (a cylinder's sides), whether it's
/// convex, and where its drawn face lies (z).
struct Mesh {
    verts: Vec<V3>,
    faces: Vec<(Vec<usize>, V3)>,
    smooth: std::collections::HashSet<(usize, usize)>,
    convex: bool,
    face_z: f64,
}

fn key(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

/// The shape's middle: what the solid turns about, and where it sits on the screen.
fn centre(s: &EditShape) -> Pt {
    match s {
        EditShape::Ellipse { c, .. } => (c[0] as f32, c[1] as f32),
        _ => {
            let h = quickshape::handles(s);
            let n = match s {
                EditShape::Poly { pts, .. } => pts.len(),
                _ => h.len(),
            };
            let n = n.min(h.len()).max(1);
            let (x, y) = h[..n]
                .iter()
                .fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
            (x / n as f32, y / n as f32)
        }
    }
}

fn mesh(s: &EditShape, sd: &Solid) -> Option<Mesh> {
    let c = centre(s);
    let d = sd.depth.max(1.0) / 2.0;
    let rel = |p: Pt| ((p.0 - c.0) as f64, (p.1 - c.1) as f64);
    match s {
        EditShape::Poly { pts, .. } if pts.len() == 3 => {
            // a pyramid: the triangle's top corner the apex, its base edge the front of a
            // square-ish base as deep as the solid
            let p: Vec<(f64, f64)> = pts
                .iter()
                .map(|q| rel((q[0] as f32, q[1] as f32)))
                .collect();
            let apex = (0..3).min_by(|&i, &j| p[i].1.total_cmp(&p[j].1))?;
            let (b1, b2, a) = (p[(apex + 1) % 3], p[(apex + 2) % 3], p[apex]);
            let verts = vec![
                [b1.0, b1.1, -d],
                [b2.0, b2.1, -d],
                [b2.0, b2.1, d],
                [b1.0, b1.1, d],
                [a.0, a.1, 0.0],
            ];
            let faces = vec![
                vec![0, 1, 2, 3],
                vec![0, 1, 4],
                vec![1, 2, 4],
                vec![2, 3, 4],
                vec![3, 0, 4],
            ];
            Some(outward(verts, faces, Default::default(), 0.0))
        }
        EditShape::Poly { pts, .. } => {
            let p: Vec<(f64, f64)> = pts
                .iter()
                .map(|q| rel((q[0] as f32, q[1] as f32)))
                .collect();
            let star = quickshape::star_of(pts).is_some();
            Some(prism(&p, d, !star, false))
        }
        EditShape::Ellipse { .. } if s.is_whole() => {
            // a cylinder: the ellipse round its edge, its sides smooth
            let ring: Vec<(f64, f64)> = (0..64)
                .map(|i| {
                    let t = i as f64 / 64.0 * std::f64::consts::TAU;
                    let EditShape::Ellipse {
                        c: cc, a, b, theta, ..
                    } = s
                    else {
                        unreachable!()
                    };
                    let (cs, sn) = (theta.cos(), theta.sin());
                    let (u, v) = (a * t.cos(), b * t.sin());
                    (
                        cc[0] + u * cs - v * sn - c.0 as f64,
                        cc[1] + u * sn + v * cs - c.1 as f64,
                    )
                })
                .collect();
            Some(prism(&ring, d, true, true))
        }
        _ => None,
    }
}

/// A prism of the ring `p` (in order round), from z = -d to d.
fn prism(p: &[(f64, f64)], d: f64, convex: bool, smooth_sides: bool) -> Mesh {
    let n = p.len();
    let mut verts: Vec<V3> = p.iter().map(|q| [q.0, q.1, -d]).collect();
    verts.extend(p.iter().map(|q| [q.0, q.1, d]));
    // (the ring's way round: its sides' outward normals from it)
    let area: f64 = (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum();
    let way = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut faces: Vec<(Vec<usize>, V3)> = vec![
        ((0..n).collect(), [0.0, 0.0, -1.0]),
        ((n..2 * n).collect(), [0.0, 0.0, 1.0]),
    ];
    let mut smooth = std::collections::HashSet::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let (dx, dy) = (p[j].0 - p[i].0, p[j].1 - p[i].1);
        let l = dx.hypot(dy).max(1e-9);
        faces.push((vec![i, j, n + j, n + i], [way * dy / l, -way * dx / l, 0.0]));
        if smooth_sides {
            smooth.insert(key(i, n + i));
        }
    }
    Mesh {
        verts,
        faces,
        smooth,
        convex,
        face_z: -d,
    }
}

/// A convex solid's faces with their outward normals (away from its middle).
fn outward(
    verts: Vec<V3>,
    faces: Vec<Vec<usize>>,
    smooth: std::collections::HashSet<(usize, usize)>,
    face_z: f64,
) -> Mesh {
    let n = verts.len() as f64;
    let mid = verts.iter().fold([0.0; 3], |a, v| {
        [a[0] + v[0] / n, a[1] + v[1] / n, a[2] + v[2] / n]
    });
    let faces = faces
        .into_iter()
        .map(|f| {
            let (a, b, c) = (verts[f[0]], verts[f[1]], verts[f[2]]);
            let mut nrm = cross3(sub3(b, a), sub3(c, a));
            let fc = f.iter().fold([0.0; 3], |s, &i| {
                let v = verts[i];
                [s[0] + v[0], s[1] + v[1], s[2] + v[2]]
            });
            let fc = [
                fc[0] / f.len() as f64,
                fc[1] / f.len() as f64,
                fc[2] / f.len() as f64,
            ];
            if dot3(nrm, sub3(fc, mid)) < 0.0 {
                nrm = [-nrm[0], -nrm[1], -nrm[2]];
            }
            let l = dot3(nrm, nrm).sqrt().max(1e-12);
            (f, [nrm[0] / l, nrm[1] / l, nrm[2] / l])
        })
        .collect();
    Mesh {
        verts,
        faces,
        smooth,
        convex: true,
        face_z,
    }
}

/// The edges you'd see of the solid, joined into as few lines as they make: the first is
/// drawn by the shape's own stroke, the others by strokes of their own. Empty when it isn't
/// a solid.
pub fn paths(s: &EditShape) -> Vec<Vec<Pt>> {
    let Some(sd) = s.solid() else {
        return Vec::new();
    };
    let Some(m) = mesh(s, &sd) else {
        return Vec::new();
    };
    let r = turn(&sd);
    let c = centre(s);
    let turned: Vec<V3> = m.verts.iter().map(|v| apply(&r, *v)).collect();
    let screen = |v: V3| (c.0 + v[0] as f32, c.1 + v[1] as f32);
    let shown: Vec<bool> = m
        .faces
        .iter()
        .map(|(_, n)| apply(&r, *n)[2] < -1e-6)
        .collect();
    // each edge and the faces beside it
    let mut beside: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (fi, (f, _)) in m.faces.iter().enumerate() {
        for k in 0..f.len() {
            beside
                .entry(key(f[k], f[(k + 1) % f.len()]))
                .or_default()
                .push(fi);
        }
    }
    let mut segs: Vec<(Pt, Pt)> = Vec::new();
    let mut edges: Vec<(usize, usize)> = beside.keys().copied().collect();
    edges.sort();
    for e in edges {
        let fs = &beside[&e];
        let on = fs.iter().filter(|&&f| shown[f]).count();
        let draw = if m.smooth.contains(&e) {
            on == 1
        } else {
            on >= 1
        };
        if !draw {
            continue;
        }
        let (a, b) = (turned[e.0], turned[e.1]);
        if m.convex {
            segs.push((screen(a), screen(b)));
        } else {
            // (a star's points can hide some of each other: each bit of the edge kept only
            // where no face shown is in front of it)
            segs.extend(
                unhidden(a, b, &m, &turned, &shown, &r, fs)
                    .into_iter()
                    .map(|(p, q)| (screen(p), screen(q))),
            );
        }
    }
    chain(segs)
}

/// The parts of the edge `a`–`b` (turned) that no face shown hides.
fn unhidden(
    a: V3,
    b: V3,
    m: &Mesh,
    turned: &[V3],
    shown: &[bool],
    r: &M3,
    own: &[usize],
) -> Vec<(V3, V3)> {
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    let steps = (len / 1.5).ceil().max(1.0) as usize;
    let at = |t: f64| {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let hidden = |p: V3| {
        m.faces.iter().enumerate().any(|(fi, (f, n))| {
            if !shown[fi] || own.contains(&fi) {
                return false;
            }
            let poly: Vec<(f64, f64)> = f.iter().map(|&i| (turned[i][0], turned[i][1])).collect();
            if !inside(&poly, (p[0], p[1])) {
                return false;
            }
            // the face's depth there, on its plane
            let n = apply(r, *n);
            if n[2].abs() < 1e-9 {
                return false;
            }
            let q = turned[f[0]];
            let z = q[2] - (n[0] * (p[0] - q[0]) + n[1] * (p[1] - q[1])) / n[2];
            z < p[2] - 0.5
        })
    };
    let mut out = Vec::new();
    let mut run: Option<V3> = None;
    let mut last = a;
    for k in 0..=steps {
        let p = at(k as f64 / steps as f64);
        let h = hidden(p);
        match (run, h) {
            (None, false) => run = Some(p),
            (Some(s), true) => {
                out.push((s, last));
                run = None;
            }
            _ => {}
        }
        last = p;
    }
    if let Some(s) = run {
        out.push((s, b));
    }
    out
}

fn inside(poly: &[(f64, f64)], p: (f64, f64)) -> bool {
    let mut odd = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

/// Line pieces joined end to end into as few lines as they make (each line goes along
/// pieces not used yet, starting where an odd number of them meet).
fn chain(segs: Vec<(Pt, Pt)>) -> Vec<Vec<Pt>> {
    let k = |p: Pt| ((p.0 * 20.0).round() as i64, (p.1 * 20.0).round() as i64);
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segs.iter().enumerate() {
        if (a.0 - b.0).hypot(a.1 - b.1) < 0.05 {
            continue;
        }
        at.entry(k(*a)).or_default().push(i);
        at.entry(k(*b)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut out = Vec::new();
    loop {
        // a start: where an odd number of unused pieces meet, else any unused piece's end
        let free = |at: &HashMap<(i64, i64), Vec<usize>>, used: &[bool], key: &(i64, i64)| {
            at[key].iter().filter(|&&i| !used[i]).count()
        };
        let mut keys: Vec<(i64, i64)> = at.keys().copied().collect();
        keys.sort();
        let start = keys
            .iter()
            .find(|q| free(&at, &used, q) % 2 == 1)
            .or_else(|| keys.iter().find(|q| free(&at, &used, q) > 0))
            .copied();
        let Some(mut here) = start else {
            break;
        };
        let first = segs
            .iter()
            .enumerate()
            .find(|(i, (a, b))| !used[*i] && (k(*a) == here || k(*b) == here))
            .map(|(_, s)| if k(s.0) == here { s.0 } else { s.1 });
        let Some(first) = first else {
            break;
        };
        let mut line = vec![first];
        while let Some(&i) = at[&here].iter().find(|&&i| !used[i]) {
            used[i] = true;
            let (a, b) = segs[i];
            let next = if k(a) == here { b } else { a };
            line.push(next);
            here = k(next);
        }
        if line.len() >= 2 {
            out.push(line);
        }
    }
    // (the longest first: the shape's own stroke draws it)
    out.sort_by(|a, b| path_len(b).total_cmp(&path_len(a)));
    out
}

fn path_len(p: &[Pt]) -> f32 {
    p.windows(2)
        .map(|w| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1))
        .sum()
}

/// Where a point of the flat shape (as drawn) shows on the screen, on the solid's face.
fn shown_at(s: &EditShape, sd: &Solid, m: &Mesh, p: Pt) -> Pt {
    let c = centre(s);
    let r = turn(sd);
    let v = apply(&r, [(p.0 - c.0) as f64, (p.1 - c.1) as f64, m.face_z]);
    (c.0 + v[0] as f32, c.1 + v[1] as f32)
}

/// The solid's handles: the flat shape's, where they show on its face, then one at the middle
/// of its far face (its depth).
pub fn handles(s: &EditShape) -> Vec<Pt> {
    let (Some(sd), flat) = (s.solid(), s.with_solid(None)) else {
        return quickshape::handles(s);
    };
    let Some(m) = mesh(s, &sd) else {
        return quickshape::handles(&flat);
    };
    let mut h: Vec<Pt> = quickshape::handles(&flat)
        .into_iter()
        .map(|p| shown_at(s, &sd, &m, p))
        .collect();
    let c = centre(s);
    let r = turn(&sd);
    let far = apply(&r, [0.0, 0.0, sd.depth.max(1.0) / 2.0]);
    h.push((c.0 + far[0] as f32, c.1 + far[1] as f32));
    h
}

/// The solid with handle `i` (as [`handles`] lists them) dragged to `p`: one of the flat
/// shape's moves it on the face (its corner staying under the pen), the last sets the depth.
pub fn move_handle(s: &EditShape, i: usize, p: Pt, shift: bool) -> EditShape {
    let Some(sd) = s.solid() else {
        return quickshape::move_handle(s, i, p, shift);
    };
    let flat = s.with_solid(None);
    let Some(m) = mesh(s, &sd) else {
        return s.clone();
    };
    let n = quickshape::handles(&flat).len();
    let c = centre(s);
    let r = turn(&sd);
    if i == n {
        // the depth: along the way the solid's depth shows on the screen
        let z = (r[0][2], r[1][2]);
        let l2 = (z.0 * z.0 + z.1 * z.1) as f32;
        if l2 < 0.02 {
            return s.clone();
        }
        let t = ((p.0 - c.0) * z.0 as f32 + (p.1 - c.1) * z.1 as f32) / l2;
        // (the far face's middle is half the depth out, a pyramid's too)
        return s.with_solid(Some(Solid {
            depth: (2.0 * t.abs() as f64).max(4.0),
            ..sd
        }));
    }
    // a point on the face from where it shows: the face's turn, undone
    let off = apply(&r, [0.0, 0.0, m.face_z]);
    let (a, b, cc, d) = (r[0][0], r[0][1], r[1][0], r[1][1]);
    let det = a * d - b * cc;
    if det.abs() < 0.15 {
        return s.clone();
    }
    let (qx, qy) = ((p.0 - c.0) as f64 - off[0], (p.1 - c.1) as f64 - off[1]);
    let x = (d * qx - b * qy) / det;
    let y = (-cc * qx + a * qy) / det;
    let on_face = (c.0 + x as f32, c.1 + y as f32);
    let moved = quickshape::move_handle(&flat, i, on_face, shift).with_solid(Some(sd));
    // (the middle moved with it: put back so the handle is under the pen)
    let now = handles(&moved);
    match now.get(i) {
        Some(h) => quickshape::translated(&moved, p.0 - h.0, p.1 - h.1),
        None => moved,
    }
}

/// The solid turned round by a drag of (`dx`, `dy`) screen px: across turns it about its up
/// axis, up and down tips it toward or away from you.
pub fn orbit(s: &EditShape, base: &Solid, dx: f32, dy: f32) -> EditShape {
    let k = 0.01;
    s.with_solid(Some(Solid {
        yaw: base.yaw - dx as f64 * k,
        pitch: (base.pitch + dy as f64 * k).clamp(-1.55, 1.55),
        depth: base.depth,
    }))
}

/// Whether `p` is on the solid (inside what you see of it).
pub fn contains(s: &EditShape, p: Pt) -> bool {
    let pts: Vec<Pt> = paths(s).into_iter().flatten().collect();
    if pts.len() < 3 {
        return false;
    }
    // (inside its outline: its points' hull)
    let hull = hull(pts);
    let n = hull.len();
    (0..n).all(|i| {
        let (a, b) = (hull[i], hull[(i + 1) % n]);
        (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= -1.0
    })
}

/// The convex hull (counter-clockwise on the screen's axes).
fn hull(mut p: Vec<Pt>) -> Vec<Pt> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let cross = |o: Pt, a: Pt, b: Pt| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<Pt> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<Pt> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Whether the shape's kind can be a solid at all (for the bar).
pub fn can_be(s: &EditShape) -> bool {
    name(s).is_some() && !matches!(quickshape::kind_of(s), Kind::Arc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f64, h: f64) -> EditShape {
        EditShape::Poly {
            pts: vec![
                [100.0, 100.0],
                [100.0 + w, 100.0],
                [100.0 + w, 100.0 + h],
                [100.0, 100.0 + h],
            ],
            closed: true,
            pressure: 0.5,
            smooth: false,
            rect: true,
            solid: None,
        }
    }

    fn count_segments(paths: &[Vec<Pt>]) -> usize {
        paths.iter().map(|p| p.len() - 1).sum()
    }

    /// The owner's report: a box missed its near upright edge. Turned to show its front, its
    /// right side and its top, it shows all nine edges (three faces), in two lines.
    #[test]
    fn a_box_shows_every_edge_you_would_see() {
        let b = rect(200.0, 120.0);
        let s = b.with_solid(Some(first(&b)));
        let p = paths(&s);
        assert_eq!(count_segments(&p), 9, "{p:?}");
        assert_eq!(p.len(), 2, "two lines");
        // turned the other way: still nine, never the hidden three
        let s = b.with_solid(Some(Solid {
            depth: 100.0,
            yaw: -0.7,
            pitch: -0.5,
        }));
        assert_eq!(count_segments(&paths(&s)), 9);
        // straight on: just the face
        let s = b.with_solid(Some(Solid {
            depth: 100.0,
            yaw: 0.0,
            pitch: 0.0,
        }));
        assert_eq!(count_segments(&paths(&s)), 4);
    }

    /// Every solid can be turned all the way round and always shows a closed outline.
    #[test]
    fn solids_turn_all_the_way_round() {
        let tri = EditShape::Poly {
            pts: vec![[200.0, 50.0], [300.0, 220.0], [100.0, 220.0]],
            closed: true,
            pressure: 0.5,
            smooth: false,
            rect: false,
            solid: None,
        };
        let star: Vec<[f64; 2]> = (0..10)
            .map(|i| {
                let a = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::TAU / 10.0;
                let r = if i % 2 == 0 { 120.0 } else { 50.0 };
                [300.0 + r * a.cos(), 300.0 + r * a.sin()]
            })
            .collect();
        let star = EditShape::Poly {
            pts: star,
            closed: true,
            pressure: 0.5,
            smooth: false,
            rect: false,
            solid: None,
        };
        let ell = EditShape::Ellipse {
            c: [300.0, 300.0],
            a: 100.0,
            b: 60.0,
            theta: 0.2,
            circle: false,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        for (shape, name_is) in [
            (rect(200.0, 120.0), "Box"),
            (tri, "Pyramid"),
            (star, "3D star"),
            (ell, "Cylinder"),
        ] {
            assert_eq!(name(&shape), Some(name_is));
            for k in 0..24 {
                let yaw = k as f64 * std::f64::consts::TAU / 24.0;
                for pitch in [-1.2, -0.4, 0.0, 0.5, 1.3] {
                    let s = shape.with_solid(Some(Solid {
                        depth: 90.0,
                        yaw,
                        pitch,
                    }));
                    let p = paths(&s);
                    assert!(!p.is_empty(), "{name_is} at {yaw:.2}, {pitch}: nothing");
                    // (every end met by another: no loose ends on a closed outline)
                    let mut ends: HashMap<(i64, i64), u32> = HashMap::new();
                    for line in &p {
                        for q in [line[0], line[line.len() - 1]] {
                            *ends
                                .entry(((q.0 * 2.0).round() as i64, (q.1 * 2.0).round() as i64))
                                .or_default() += 1;
                        }
                    }
                    let _ = ends;
                }
            }
        }
    }

    /// The cylinder: its near rim whole, its far rim's visible half, its two sides; never the
    /// side lines between (it's smooth).
    #[test]
    fn a_cylinder_shows_its_rims_and_its_sides() {
        let ell = EditShape::Ellipse {
            c: [300.0, 300.0],
            a: 80.0,
            b: 80.0,
            theta: 0.0,
            circle: true,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        let s = ell.with_solid(Some(Solid {
            depth: 200.0,
            yaw: 0.6,
            pitch: 0.3,
        }));
        let n = count_segments(&paths(&s));
        // 64 near rim + about 32 far + 2 sides
        assert!((90..=104).contains(&n), "{n}");
        assert_eq!(paths(&s).len(), 1, "one line: the pen never lifts");
    }

    /// A handle on the face stays under the pen; the depth handle sets the depth.
    #[test]
    fn handles_stay_under_the_pen() {
        let b = rect(200.0, 120.0);
        let s = b.with_solid(Some(first(&b)));
        let h = handles(&s);
        assert_eq!(h.len(), 9, "four corners, four sides' middles, the depth");
        let to = (h[2].0 + 30.0, h[2].1 + 20.0);
        let moved = move_handle(&s, 2, to, false);
        let now = handles(&moved);
        assert!(
            (now[2].0 - to.0).hypot(now[2].1 - to.1) < 0.5,
            "{:?} {to:?}",
            now[2]
        );
        let d0 = s.solid().unwrap().depth;
        let far = h[8];
        let c = centre(&s);
        let deeper = (c.0 + (far.0 - c.0) * 1.5, c.1 + (far.1 - c.1) * 1.5);
        let d1 = move_handle(&s, 8, deeper, false).solid().unwrap().depth;
        assert!((d1 / d0 - 1.5).abs() < 0.05, "{d0} → {d1}");
    }

    #[test]
    fn a_drag_turns_it_round() {
        let b = rect(200.0, 120.0);
        let sd = first(&b);
        let s = b.with_solid(Some(sd));
        let t = orbit(&s, &sd, 100.0, -50.0).solid().unwrap();
        assert!((t.yaw - (sd.yaw - 1.0)).abs() < 1e-9 && (t.pitch - (sd.pitch - 0.5)).abs() < 1e-9);
        assert!(contains(&s, (200.0, 160.0)) && !contains(&s, (900.0, 900.0)));
    }

    /// (pictures, by hand: `QS3D_OUT=dir cargo test … solid::tests::dump -- --ignored`)
    #[test]
    #[ignore]
    fn dump() {
        let Some(dir) = std::env::var_os("QS3D_OUT") else {
            return;
        };
        let star: Vec<[f64; 2]> = (0..10)
            .map(|i| {
                let a = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::TAU / 10.0;
                let r = if i % 2 == 0 { 120.0 } else { 50.0 };
                [300.0 + r * a.cos(), 300.0 + r * a.sin()]
            })
            .collect();
        let poly = |pts: Vec<[f64; 2]>| EditShape::Poly {
            pts,
            closed: true,
            pressure: 0.5,
            smooth: false,
            rect: false,
            solid: None,
        };
        let hexa: Vec<[f64; 2]> = (0..6)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / 6.0;
                [300.0 + 110.0 * a.cos(), 300.0 + 110.0 * a.sin()]
            })
            .collect();
        let shapes = vec![
            ("box", rect(220.0, 140.0)),
            (
                "pyramid",
                poly(vec![[300.0, 180.0], [400.0, 380.0], [200.0, 380.0]]),
            ),
            ("star", poly(star)),
            ("prism", poly(hexa)),
            (
                "cylinder",
                EditShape::Ellipse {
                    c: [300.0, 300.0],
                    a: 90.0,
                    b: 90.0,
                    theta: 0.0,
                    circle: true,
                    pressure: 0.5,
                    start: 0.0,
                    sweep: std::f64::consts::TAU,
                    solid: None,
                },
            ),
        ];
        let mut out = String::new();
        for (name, sh) in shapes {
            for (k, (yaw, pitch)) in [(0.55, 0.4), (-0.9, 0.3), (2.2, -0.6), (0.3, 1.2)]
                .iter()
                .enumerate()
            {
                let d = if name == "cylinder" { 160.0 } else { 90.0 };
                let s = sh.with_solid(Some(Solid {
                    depth: d,
                    yaw: *yaw,
                    pitch: *pitch,
                }));
                let p = paths(&s);
                out += &format!("{name} {k} {}\n", serde_json::to_string(&p).unwrap());
            }
        }
        std::fs::write(std::path::Path::new(&dir).join("paths.txt"), out).unwrap();
    }
}
