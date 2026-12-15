//! Geometry for the tools: affine maps, polygons filled into masks, and a mask's outline
//! traced into loops (for the selection's dashed edge).

use std::collections::HashMap;

/// An affine map as the painter takes it: `(a·x + c·y + e, b·x + d·y + f)`.
pub type Affine = [f32; 6];

pub const IDENTITY: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

pub fn apply(m: Affine, x: f32, y: f32) -> (f32, f32) {
    let [a, b, c, d, e, f] = m;
    (a * x + c * y + e, b * x + d * y + f)
}

/// `p ∘ q`: q first, then p.
pub fn compose(p: Affine, q: Affine) -> Affine {
    let [a1, b1, c1, d1, e1, f1] = p;
    let [a2, b2, c2, d2, e2, f2] = q;
    [
        a1 * a2 + c1 * b2,
        b1 * a2 + d1 * b2,
        a1 * c2 + c1 * d2,
        b1 * c2 + d1 * d2,
        a1 * e2 + c1 * f2 + e1,
        b1 * e2 + d1 * f2 + f1,
    ]
}

pub fn invert(m: Affine) -> Option<Affine> {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    if det.abs() < 1e-9 {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)])
}

pub fn translate(dx: f32, dy: f32) -> Affine {
    [1.0, 0.0, 0.0, 1.0, dx, dy]
}

/// Scale by (sx, sy) about (cx, cy).
pub fn scale_about(cx: f32, cy: f32, sx: f32, sy: f32) -> Affine {
    [sx, 0.0, 0.0, sy, cx - sx * cx, cy - sy * cy]
}

/// Turn by `angle` radians (clockwise on screen, y down) about (cx, cy).
pub fn rotate_about(cx: f32, cy: f32, angle: f32) -> Affine {
    let (s, c) = angle.sin_cos();
    [c, s, -s, c, cx - c * cx + s * cy, cy - s * cx - c * cy]
}

/// The pixels (one byte each, 255 inside) whose centres are inside the polygon (even-odd),
/// `w` × `h`; and whether any is.
pub fn fill_polygon(pts: &[(f32, f32)], w: usize, h: usize) -> (Vec<u8>, bool) {
    let mut out = vec![0u8; w * h];
    let mut any = false;
    if pts.len() < 3 {
        return (out, false);
    }
    let y0 = pts
        .iter()
        .map(|p| p.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let y1 = (pts
        .iter()
        .map(|p| p.1)
        .fold(f32::MIN, f32::max)
        .ceil()
        .max(0.0) as usize)
        .min(h);
    let mut xs: Vec<f32> = Vec::new();
    for y in y0..y1 {
        let cy = y as f32 + 0.5;
        xs.clear();
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if (a.1 <= cy) != (b.1 <= cy) {
                xs.push(a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            // pixels whose centre x + 0.5 lies in [x0, x1)
            let from = (pair[0] - 0.5).ceil().max(0.0) as usize;
            let to = ((pair[1] - 0.5).ceil().max(0.0) as usize).min(w);
            if from < to {
                out[y * w + from..y * w + to].fill(255);
                any = true;
            }
        }
    }
    (out, any)
}

/// The rectangle `[x0, y0, x1, y1]` (in pixels, any corner order) as a mask.
pub fn fill_rect(r: [f32; 4], w: usize, h: usize) -> (Vec<u8>, bool) {
    let (x0, x1) = (r[0].min(r[2]), r[0].max(r[2]));
    let (y0, y1) = (r[1].min(r[3]), r[1].max(r[3]));
    fill_polygon(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], w, h)
}

/// The selected area's (`mask` > 127) edge as closed loops of points (pixel corners),
/// simplified to within half a pixel. A ragged mask with very many edges gets its
/// bounding box instead (the outline is only a guide).
pub fn outline(mask: &[u8], w: usize, h: usize) -> Vec<Vec<(f32, f32)>> {
    const MAX_EDGES: usize = 400_000;
    let on = |x: i64, y: i64| {
        x >= 0
            && y >= 0
            && (x as usize) < w
            && (y as usize) < h
            && mask[y as usize * w + x as usize] > 127
    };
    // directed unit edges, the selection on their right (y down): start → end
    let mut next: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
    let mut edges = 0usize;
    let (mut bx0, mut by0, mut bx1, mut by1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..h {
        let row = &mask[y * w..(y + 1) * w];
        if !row.iter().any(|&v| v > 127)
            && (y == 0 || !mask[(y - 1) * w..y * w].iter().any(|&v| v > 127))
        {
            continue;
        }
        for (x, &v) in row.iter().enumerate() {
            let here = v > 127;
            if here {
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x + 1);
                by1 = by1.max(y + 1);
            }
            let (xi, yi) = (x as i64, y as i64);
            let (xu, yu) = (x as u32, y as u32);
            if here != on(xi, yi - 1) {
                // a horizontal edge along the top of (x, y)
                edges += 1;
                if here {
                    next.entry((xu, yu)).or_default().push((xu + 1, yu));
                } else {
                    next.entry((xu + 1, yu)).or_default().push((xu, yu));
                }
            }
            if here != on(xi - 1, yi) {
                edges += 1;
                if here {
                    next.entry((xu, yu + 1)).or_default().push((xu, yu));
                } else {
                    next.entry((xu, yu)).or_default().push((xu, yu + 1));
                }
            }
            if here && x + 1 == w {
                edges += 1;
                next.entry((xu + 1, yu)).or_default().push((xu + 1, yu + 1));
            }
            if here && y + 1 == h {
                edges += 1;
                next.entry((xu + 1, yu + 1)).or_default().push((xu, yu + 1));
            }
        }
        if edges > MAX_EDGES {
            break;
        }
    }
    if bx0 == usize::MAX {
        return Vec::new();
    }
    if edges > MAX_EDGES {
        let (x0, y0, x1, y1) = (bx0 as f32, by0 as f32, bx1 as f32, by1 as f32);
        return vec![vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]];
    }
    let mut loops = Vec::new();
    let mut starts: Vec<(u32, u32)> = next.keys().copied().collect();
    starts.sort_unstable();
    for s in starts {
        while let Some(first) = next.get_mut(&s).and_then(|v| v.pop()) {
            let mut pts = vec![s];
            let mut at = first;
            let mut prev = s;
            while at != s {
                pts.push(at);
                let Some(v) = next.get_mut(&at) else { break };
                if v.is_empty() {
                    break;
                }
                // at a corner where two loops touch, turn the same way each time
                let i = if v.len() > 1 {
                    let (dx, dy) = (at.0 as i64 - prev.0 as i64, at.1 as i64 - prev.1 as i64);
                    // turn right first: (dx, dy) → (−dy, dx)
                    v.iter()
                        .position(|n| {
                            (n.0 as i64 - at.0 as i64, n.1 as i64 - at.1 as i64) == (-dy, dx)
                        })
                        .unwrap_or(v.len() - 1)
                } else {
                    0
                };
                let n = v.swap_remove(i);
                prev = at;
                at = n;
            }
            let pts: Vec<(f32, f32)> = pts.iter().map(|p| (p.0 as f32, p.1 as f32)).collect();
            loops.push(simplify_loop(&pts, 0.6));
        }
    }
    loops
}

/// Ramer–Douglas–Peucker on a closed loop.
fn simplify_loop(pts: &[(f32, f32)], tol: f32) -> Vec<(f32, f32)> {
    if pts.len() <= 4 {
        return pts.to_vec();
    }
    // split at the point farthest from the first, simplify both halves
    let far = (1..pts.len())
        .max_by(|&a, &b| {
            let da = (pts[a].0 - pts[0].0).hypot(pts[a].1 - pts[0].1);
            let db = (pts[b].0 - pts[0].0).hypot(pts[b].1 - pts[0].1);
            da.total_cmp(&db)
        })
        .unwrap_or(0);
    let mut a = rdp(&pts[..=far], tol);
    let mut closing: Vec<(f32, f32)> = pts[far..].to_vec();
    closing.push(pts[0]);
    let b = rdp(&closing, tol);
    a.pop();
    a.extend(&b[..b.len() - 1]);
    a
}

fn rdp(pts: &[(f32, f32)], tol: f32) -> Vec<(f32, f32)> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        let (a, b) = (pts[i], pts[j]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy).max(1e-6);
        let (mut best, mut at) = (0.0f32, 0usize);
        for (k, p) in pts.iter().enumerate().take(j).skip(i + 1) {
            let d = ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len;
            if d > best {
                best = d;
                at = k;
            }
        }
        if best > tol {
            keep[at] = true;
            stack.push((i, at));
            stack.push((at, j));
        }
    }
    pts.iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(p, _)| *p)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn maps_compose_and_invert() {
        let m = compose(
            translate(5.0, -3.0),
            compose(
                rotate_about(10.0, 10.0, 0.4),
                scale_about(2.0, 3.0, 1.5, 0.5),
            ),
        );
        let inv = invert(m).unwrap();
        for p in [(0.0, 0.0), (17.0, -4.0), (100.0, 50.0)] {
            let q = apply(m, p.0, p.1);
            assert!(near(apply(inv, q.0, q.1), p));
        }
        // the pivots stay
        assert!(near(
            apply(rotate_about(10.0, 10.0, 1.0), 10.0, 10.0),
            (10.0, 10.0)
        ));
        assert!(near(
            apply(scale_about(2.0, 3.0, 4.0, 4.0), 2.0, 3.0),
            (2.0, 3.0)
        ));
        // a quarter turn clockwise on screen: right goes down
        assert!(near(
            apply(
                rotate_about(0.0, 0.0, std::f32::consts::FRAC_PI_2),
                1.0,
                0.0
            ),
            (0.0, 1.0)
        ));
    }

    #[test]
    fn polygons_fill_their_pixels() {
        let (m, any) = fill_rect([2.0, 3.0, 12.0, 8.0], 20, 10);
        assert!(any);
        assert_eq!(m.iter().filter(|&&v| v > 0).count(), 10 * 5);
        assert_eq!(m[3 * 20 + 2], 255);
        assert_eq!(m[3 * 20 + 12], 0);
        // a triangle: about half its box
        let (t, _) = fill_polygon(&[(0.0, 0.0), (100.0, 0.0), (0.0, 100.0)], 100, 100);
        let n = t.iter().filter(|&&v| v > 0).count();
        assert!((4800..=5200).contains(&n), "{n}");
    }

    #[test]
    fn outlines_trace_loops() {
        let (w, h) = (40, 30);
        let (mut m, _) = fill_rect([5.0, 5.0, 15.0, 12.0], w, h);
        let loops = outline(&m, w, h);
        assert_eq!(loops.len(), 1);
        assert_eq!(
            loops[0].len(),
            4,
            "a rectangle simplifies to its corners: {loops:?}"
        );
        for c in [(5.0, 5.0), (15.0, 5.0), (15.0, 12.0), (5.0, 12.0)] {
            assert!(loops[0].iter().any(|p| near(*p, c)), "{c:?} in {loops:?}");
        }
        // a second area, and a hole
        let (b, _) = fill_rect([20.0, 2.0, 38.0, 28.0], w, h);
        let (hole, _) = fill_rect([25.0, 10.0, 30.0, 15.0], w, h);
        for i in 0..w * h {
            m[i] = if (b[i] > 0 && hole[i] == 0) || m[i] > 0 {
                255
            } else {
                0
            };
        }
        assert_eq!(outline(&m, w, h).len(), 3);
        // touching the canvas's edges
        let all = vec![255u8; w * h];
        let l = outline(&all, w, h);
        assert_eq!(l.len(), 1);
        assert!(l[0].iter().any(|p| near(*p, (40.0, 30.0))));
        assert!(outline(&vec![0u8; w * h], w, h).is_empty());
    }
}

// ---- projective maps (Distort) and the warp patch (Warp), as the current app's
// `homography.ts` and `warp.ts` ----

/// Row-major 3×3: dest = (h0·x + h1·y + h2, h3·x + h4·y + h5) / (h6·x + h7·y + h8).
pub type H = [f32; 9];

pub fn h_mul(a: H, b: H) -> H {
    let mut o = [0.0f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            for k in 0..3 {
                o[r * 3 + c] += a[r * 3 + k] * b[k * 3 + c];
            }
        }
    }
    o
}

/// `h` applied to (x, y); None behind the "camera" (w ≤ 0).
pub fn h_apply(h: H, x: f32, y: f32) -> Option<(f32, f32)> {
    let w = h[6] * x + h[7] * y + h[8];
    if w <= 1e-9 {
        return None;
    }
    Some((
        (h[0] * x + h[1] * y + h[2]) / w,
        (h[3] * x + h[4] * y + h[5]) / w,
    ))
}

pub fn h_invert(m: H) -> Option<H> {
    let [a, b, c, d, e, f, g, h, i] = m.map(f64::from);
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = [
        (e * i - f * h) / det,
        (c * h - b * i) / det,
        (b * f - c * e) / det,
        (f * g - d * i) / det,
        (a * i - c * g) / det,
        (c * d - a * f) / det,
        (d * h - e * g) / det,
        (b * g - a * h) / det,
        (a * e - b * d) / det,
    ];
    Some(inv.map(|v| v as f32))
}

/// The affine map `[a, b, c, d, e, f]` as a 3×3.
pub fn h_of(m: Affine) -> H {
    let [a, b, c, d, e, f] = m;
    [a, c, e, b, d, f, 0.0, 0.0, 1.0]
}

/// The map taking the box `[x0, y0, x1, y1]`'s corners (top left, top right, bottom right,
/// bottom left) to `q`, in that order (Heckbert's square-to-quad).
pub fn box_to_quad(rect: [f32; 4], q: [(f32, f32); 4]) -> H {
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = q.map(|(x, y)| (x as f64, y as f64));
    let sx = x0 - x1 + x2 - x3;
    let sy = y0 - y1 + y2 - y3;
    let sq: [f64; 9] = if sx.abs() < 1e-9 && sy.abs() < 1e-9 {
        [x1 - x0, x3 - x0, x0, y1 - y0, y3 - y0, y0, 0.0, 0.0, 1.0]
    } else {
        let (dx1, dx2, dy1, dy2) = (x1 - x2, x3 - x2, y1 - y2, y3 - y2);
        let den = dx1 * dy2 - dx2 * dy1;
        let g = (sx * dy2 - dx2 * sy) / den;
        let h = (dx1 * sy - sx * dy1) / den;
        [
            x1 - x0 + g * x1,
            x3 - x0 + h * x3,
            x0,
            y1 - y0 + g * y1,
            y3 - y0 + h * y3,
            y0,
            g,
            h,
            1.0,
        ]
    };
    let [bx0, by0, bx1, by1] = rect.map(f64::from);
    let (w, ht) = ((bx1 - bx0).max(1e-9), (by1 - by0).max(1e-9));
    let unit = [
        1.0 / w,
        0.0,
        -bx0 / w,
        0.0,
        1.0 / ht,
        -by0 / ht,
        0.0,
        0.0,
        1.0,
    ];
    let mut o = [0.0f64; 9];
    for r in 0..3 {
        for c in 0..3 {
            for k in 0..3 {
                o[r * 3 + c] += sq[r * 3 + k] * unit[k * 3 + c];
            }
        }
    }
    o.map(|v| v as f32)
}

/// A quad the transform can show: convex, not folded over, with some area.
pub fn usable_quad(q: &[(f32, f32); 4]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b, c) = (q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
        let cross = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
        if cross.abs() < 1e-6 {
            return false;
        }
        let s = cross.signum();
        if sign != 0.0 && s != sign {
            return false;
        }
        sign = s;
    }
    true
}

/// How many cells across and down a warp is drawn with (the current app's `WARP_N`).
pub const WARP_N: usize = 12;

/// The warp patch's point at (u, v) ∈ 0–1 for its 16 control points, row by row (a bicubic
/// Bézier patch, the current app's `patchPoint`).
pub fn patch_point(ctrl: &[(f32, f32); 16], u: f32, v: f32) -> (f32, f32) {
    let bern = |t: f32| {
        let s = 1.0 - t;
        [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
    };
    let (bu, bv) = (bern(u), bern(v));
    let (mut x, mut y) = (0.0, 0.0);
    for r in 0..4 {
        for c in 0..4 {
            let k = bv[r] * bu[c];
            x += ctrl[r * 4 + c].0 * k;
            y += ctrl[r * 4 + c].1 * k;
        }
    }
    (x, y)
}

/// The (n+1)×(n+1) mesh corner points, row by row (the current app's `meshNodes`).
pub fn mesh_nodes(ctrl: &[(f32, f32); 16], n: usize) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity((n + 1) * (n + 1));
    for r in 0..=n {
        for c in 0..=n {
            out.push(patch_point(ctrl, c as f32 / n as f32, r as f32 / n as f32));
        }
    }
    out
}

/// The 16 control points of an even grid over a box placed by `m` (a warp that changes
/// nothing yet).
pub fn even_grid(rect: [f32; 4], m: Affine) -> [(f32, f32); 16] {
    let [x0, y0, x1, y1] = rect;
    let mut g = [(0.0, 0.0); 16];
    for r in 0..4 {
        for c in 0..4 {
            let (x, y) = (
                x0 + (x1 - x0) * c as f32 / 3.0,
                y0 + (y1 - y0) * r as f32 / 3.0,
            );
            g[r * 4 + c] = apply(m, x, y);
        }
    }
    g
}

/// A piece of a distort or warp: its part of the box, and where its corners land.
pub type Cell = ([f32; 4], [(f32, f32); 4]);

/// The pieces a distort or warp is drawn in: each a part of the box (`src`, x0 y0 x1 y1 in
/// the box's own pixels) and where its corners land (top left, top right, bottom right,
/// bottom left).
pub fn warp_cells(rect: [f32; 4], nodes: &[(f32, f32)], n: usize) -> Vec<Cell> {
    let [x0, y0, x1, y1] = rect;
    let (cw, ch) = ((x1 - x0) / n as f32, (y1 - y0) / n as f32);
    let at = |r: usize, c: usize| nodes[r * (n + 1) + c];
    let mut out = Vec::with_capacity(n * n);
    for r in 0..n {
        for c in 0..n {
            let src = [
                x0 + c as f32 * cw,
                y0 + r as f32 * ch,
                x0 + (c + 1) as f32 * cw,
                y0 + (r + 1) as f32 * ch,
            ];
            out.push((
                src,
                [at(r, c), at(r, c + 1), at(r + 1, c + 1), at(r + 1, c)],
            ));
        }
    }
    out
}

#[cfg(test)]
mod projective_tests {
    use super::*;

    #[test]
    fn a_box_goes_to_its_quad_and_back() {
        let rect = [10.0, 20.0, 110.0, 70.0];
        let q = [(0.0, 0.0), (200.0, 30.0), (180.0, 160.0), (-20.0, 120.0)];
        let h = box_to_quad(rect, q);
        for (p, want) in [(10.0, 20.0), (110.0, 20.0), (110.0, 70.0), (10.0, 70.0)]
            .into_iter()
            .zip(q)
        {
            let got = h_apply(h, p.0, p.1).unwrap();
            assert!(
                (got.0 - want.0).abs() < 1e-2 && (got.1 - want.1).abs() < 1e-2,
                "{got:?}"
            );
        }
        let inv = h_invert(h).unwrap();
        let back = h_apply(inv, 180.0, 160.0).unwrap();
        assert!((back.0 - 110.0).abs() < 1e-2 && (back.1 - 70.0).abs() < 1e-2);
        // a parallelogram is affine
        let par = box_to_quad(
            rect,
            [(0.0, 0.0), (100.0, 0.0), (120.0, 50.0), (20.0, 50.0)],
        );
        assert!(par[6].abs() < 1e-6 && par[7].abs() < 1e-6);
        assert!(usable_quad(&q));
        assert!(
            !usable_quad(&[(0.0, 0.0), (100.0, 0.0), (0.0, 100.0), (100.0, 100.0)]),
            "folded"
        );
    }

    #[test]
    fn an_even_grid_is_the_plain_box() {
        let rect = [0.0, 0.0, 120.0, 60.0];
        let g = even_grid(rect, IDENTITY);
        // (the current app's warp.test.ts: an even grid is the plain box)
        for (u, v) in [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.25, 0.75)] {
            let p = patch_point(&g, u, v);
            assert!(
                (p.0 - 120.0 * u).abs() < 1e-3 && (p.1 - 60.0 * v).abs() < 1e-3,
                "{p:?}"
            );
        }
        let nodes = mesh_nodes(&g, WARP_N);
        assert_eq!(nodes.len(), 13 * 13);
        let cells = warp_cells(rect, &nodes, WARP_N);
        assert_eq!(cells.len(), 144);
        assert_eq!(cells[0].0, [0.0, 0.0, 10.0, 5.0]);
        assert!((cells[143].1[2].0 - 120.0).abs() < 1e-3);
    }
}

// ---- the lasso fill's outline and coverage (the current app's `lasso-path.ts`) ----

/// Points along a polyline every `step` (its ends kept).
pub fn resample(line: &[(f32, f32)], step: f32) -> Vec<(f32, f32)> {
    if line.len() < 2 || step <= 0.0 {
        return line.to_vec();
    }
    let dist = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
    let mut out = vec![line[0]];
    let mut carry = 0.0;
    for i in 1..line.len() {
        let (a, b) = (line[i - 1], line[i]);
        let d = dist(a, b);
        let mut t = step - carry;
        while t <= d {
            out.push((a.0 + (b.0 - a.0) * t / d, a.1 + (b.1 - a.1) * t / d));
            t += step;
        }
        carry = d - (t - step);
    }
    let (Some(&last), Some(&end)) = (line.last(), out.last()) else {
        return out;
    };
    if dist(end, last) > step * 0.25 {
        out.push(last);
    } else {
        if let Some(end) = out.last_mut() {
            *end = last;
        }
    }
    out
}

fn average(r: usize, i: isize, at: impl Fn(isize) -> (f32, f32)) -> (f32, f32) {
    let s = r as f32 / 2.0;
    let (mut x, mut y, mut w) = (0.0, 0.0, 0.0);
    for j in i - r as isize..=i + r as isize {
        let g = (-(((j - i) * (j - i)) as f32) / (2.0 * s * s)).exp();
        let q = at(j);
        x += q.0 * g;
        y += q.1 * g;
        w += g;
    }
    (x / w, y / w)
}

fn smooth_open(pts: &[(f32, f32)], k: usize) -> Vec<(f32, f32)> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let r = k.min(i).min(n - 1 - i);
            if r == 0 {
                pts[i]
            } else {
                average(r, i as isize, |j| pts[j as usize])
            }
        })
        .collect()
}

fn smooth_closed(pts: &[(f32, f32)], k: usize) -> Vec<(f32, f32)> {
    let n = pts.len();
    let r = k.min((n.max(1) - 1) / 2);
    if r == 0 {
        return pts.to_vec();
    }
    let ni = n as isize;
    (0..n)
        .map(|i| average(r, i as isize, |j| pts[(((j % ni) + ni) % ni) as usize]))
        .collect()
}

/// The closed outline to fill: `radius` (document px, 0 = off) smooths the freehand runs;
/// corners (`corner[i]`) and the straight edges between them stay as they are. With no
/// corners at all the whole loop is smoothed, round where it closes too.
pub fn lasso_outline(pts: &[(f32, f32)], corner: &[bool], radius: f32) -> Vec<(f32, f32)> {
    if radius <= 0.0 || pts.len() < 3 {
        return pts.to_vec();
    }
    let step = (radius / 8.0).max(0.5);
    let k = ((radius / step).round() as usize).max(1);
    let is_corner = |i: usize| corner.get(i).copied().unwrap_or(false);
    let Some(first) = (0..pts.len()).find(|&i| is_corner(i)) else {
        let mut ring = pts.to_vec();
        ring.push(pts[0]);
        let mut lp = resample(&ring, step);
        lp.pop();
        return smooth_closed(&lp, k);
    };
    let order: Vec<usize> = (first..pts.len()).chain(0..first).chain([first]).collect();
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..order.len() {
        if !is_corner(order[i]) && i < order.len() - 1 {
            continue;
        }
        let chain: Vec<(f32, f32)> = order[from..=i].iter().map(|&j| pts[j]).collect();
        let part = if chain.len() > 2 {
            smooth_open(&resample(&chain, step), k)
        } else {
            chain
        };
        out.extend_from_slice(&part[..part.len() - 1]);
        from = i;
    }
    out
}

/// Backspace while placing a lasso fill: the last corner goes, or the whole freehand run
/// that led to it.
pub fn lasso_back(pts: &mut Vec<(f32, f32)>, corner: &mut Vec<bool>) {
    pts.pop();
    corner.truncate(pts.len());
    while pts.len() > 1 && !corner.last().copied().unwrap_or(true) {
        pts.pop();
        corner.pop();
    }
}

/// How much of each pixel the closed shapes cover (0–255, soft at the edges as a canvas
/// fills a path: nonzero winding, 4 rows a pixel and exact across), each shape over the
/// last; hard: every pixel half covered or more is in, the rest out.
pub fn coverage(shapes: &[Vec<(f32, f32)>], w: usize, h: usize, hard: bool) -> (Vec<u8>, bool) {
    let mut out = vec![0u8; w * h];
    let mut any = false;
    let mut row = vec![0f32; w + 1];
    let mut xs: Vec<(f32, i32)> = Vec::new();
    for pts in shapes.iter().filter(|p| p.len() >= 3) {
        let ys = pts.iter().map(|p| p.1);
        let y0 = ys.clone().fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let y1 = (ys.fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(h);
        for y in y0..y1 {
            row.iter_mut().for_each(|v| *v = 0.0);
            let mut touched = false;
            for sub in 0..4 {
                let cy = y as f32 + (sub as f32 + 0.5) / 4.0;
                xs.clear();
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    if (a.1 <= cy) != (b.1 <= cy) {
                        let x = a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0);
                        xs.push((x, if b.1 > a.1 { 1 } else { -1 }));
                    }
                }
                xs.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut wind = 0;
                for i in 0..xs.len() {
                    let was = wind;
                    wind += xs[i].1;
                    if was == 0 && wind != 0 {
                        // a span from here to where the winding is 0 again
                        let x0 = xs[i].0;
                        let mut wd = wind;
                        let mut j = i + 1;
                        while j < xs.len() {
                            wd += xs[j].1;
                            if wd == 0 {
                                break;
                            }
                            j += 1;
                        }
                        let x1 = xs.get(j).map_or(x0, |q| q.0);
                        let (x0, x1) = (x0.max(0.0), x1.min(w as f32));
                        if x1 > x0 {
                            touched = true;
                            let (p0, p1) = (x0.floor() as usize, (x1.ceil() as usize).min(w));
                            for (px, v) in row.iter_mut().enumerate().take(p1).skip(p0) {
                                let c = (x1.min(px as f32 + 1.0) - x0.max(px as f32)).max(0.0);
                                *v += c * 0.25;
                            }
                        }
                    }
                }
            }
            if !touched {
                continue;
            }
            for (x, &c) in row[..w].iter().enumerate() {
                if c <= 0.0 {
                    continue;
                }
                let o = &mut out[y * w + x];
                let a = *o as f32 / 255.0;
                let v = a + c.min(1.0) * (1.0 - a);
                *o = (v * 255.0).round() as u8;
            }
        }
    }
    if hard {
        out.iter_mut()
            .for_each(|v| *v = if *v >= 128 { 255 } else { 0 });
    }
    for v in &out {
        if *v > 0 {
            any = true;
            break;
        }
    }
    (out, any)
}

#[cfg(test)]
mod lasso_tests {
    use super::*;

    #[test]
    fn outline_keeps_corners_and_smooths_runs() {
        // (lasso-path.test.ts) no smoothing: the points as they are
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(lasso_outline(&pts, &[true, true, true], 0.0), pts.to_vec());
        // corners only: straight edges kept exactly
        let sq = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
        assert_eq!(lasso_outline(&sq, &[true; 4], 10.0), sq.to_vec());
        // a freehand zig-zag between two corners comes out smoother, the corners kept
        let mut z = vec![(0.0, 0.0)];
        let mut c = vec![true];
        for i in 1..40 {
            z.push((i as f32 * 2.0, if i % 2 == 0 { 3.0 } else { -3.0 }));
            c.push(false);
        }
        z.push((80.0, 0.0));
        c.push(true);
        z.push((40.0, 50.0));
        c.push(true);
        let out = lasso_outline(&z, &c, 8.0);
        assert!(out.contains(&(0.0, 0.0)) && out.contains(&(80.0, 0.0)));
        let wiggle = out
            .iter()
            .filter(|p| p.0 > 10.0 && p.0 < 70.0 && p.1.abs() < 10.0)
            .map(|p| p.1.abs())
            .fold(0.0, f32::max);
        assert!(wiggle < 1.5, "smoothed: {wiggle}");
    }

    #[test]
    fn back_takes_a_corner_or_a_run() {
        let mut p = vec![(0.0, 0.0), (5.0, 0.0), (6.0, 1.0), (7.0, 2.0)];
        let mut c = vec![true, true, false, false];
        lasso_back(&mut p, &mut c);
        assert_eq!(p, vec![(0.0, 0.0), (5.0, 0.0)]);
        lasso_back(&mut p, &mut c);
        assert_eq!(p, vec![(0.0, 0.0)]);
    }

    #[test]
    fn coverage_is_soft_at_the_edges_and_hard_when_asked() {
        // a square from 2.5 to 7.5: the edge pixels half covered
        let sq = vec![(2.5, 2.5), (7.5, 2.5), (7.5, 7.5), (2.5, 7.5)];
        let (c, any) = coverage(std::slice::from_ref(&sq), 10, 10, false);
        assert!(any);
        assert_eq!(c[5 * 10 + 5], 255);
        assert!((120..=136).contains(&c[5 * 10 + 2]), "{}", c[5 * 10 + 2]);
        assert_eq!(c[5 * 10 + 1], 0);
        let (hard, _) = coverage(&[sq], 10, 10, true);
        assert!(hard.iter().all(|&v| v == 0 || v == 255));
        // a figure eight crossing itself: both loops filled (nonzero, as a canvas fills)
        let star = vec![(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)];
        let (c, _) = coverage(&[star], 10, 10, false);
        assert_eq!(c[5 * 10 + 1], 255);
    }
}

/// A picture's brightness, one value a pixel (0–1), for the magnetic lasso to find edges in.
pub fn brightness(rgba: &[u8], w: usize, h: usize) -> Vec<f32> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .take(w * h)
        .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0)
        .collect()
}

/// How strong an edge is at pixel (x, y) of a brightness picture (Sobel), 0 at its border.
fn edge_at(lum: &[f32], w: usize, h: usize, x: usize, y: usize) -> f32 {
    if x == 0 || y == 0 || x + 1 >= w || y + 1 >= h {
        return 0.0;
    }
    let v = |dx: isize, dy: isize| lum[(y as isize + dy) as usize * w + (x as isize + dx) as usize];
    let gx = v(1, -1) + 2.0 * v(1, 0) + v(1, 1) - v(-1, -1) - 2.0 * v(-1, 0) - v(-1, 1);
    let gy = v(-1, 1) + 2.0 * v(0, 1) + v(1, 1) - v(-1, -1) - 2.0 * v(0, -1) - v(1, -1);
    (gx * gx + gy * gy).sqrt()
}

/// The magnetic lasso: `at` moved onto the strongest edge within `reach` px (nearer edges
/// win a close call), or left where it is when there's no clear edge there.
pub fn magnet(lum: &[f32], w: usize, h: usize, at: (f32, f32), reach: f32) -> (f32, f32) {
    if lum.len() != w * h || w < 3 || h < 3 {
        return at;
    }
    let r = reach.max(1.0);
    let (cx, cy) = (at.0.floor() as isize, at.1.floor() as isize);
    let ri = r.ceil() as isize;
    let mut best = (0.0f32, at);
    for y in (cy - ri).max(1)..=(cy + ri).min(h as isize - 2) {
        for x in (cx - ri).max(1)..=(cx + ri).min(w as isize - 2) {
            let d = ((x - cx) as f32).hypot((y - cy) as f32);
            if d > r {
                continue;
            }
            let g = edge_at(lum, w, h, x as usize, y as usize) * (1.0 - 0.4 * d / r);
            if g > best.0 {
                best = (g, (x as f32 + 0.5, y as f32 + 0.5));
            }
        }
    }
    // (a clear edge: a tenth of the strongest step there can be, black to white)
    if best.0 >= 0.4 { best.1 } else { at }
}

#[cfg(test)]
mod magnet_tests {
    use super::*;

    #[test]
    fn the_lasso_snaps_to_an_edge_nearby_and_not_to_flat_paint() {
        // dark left of x = 20, light right of it
        let (w, h) = (40, 30);
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if x < 20 { 30 } else { 220 };
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let lum = brightness(&rgba, w, h);
        let (x, y) = magnet(&lum, w, h, (25.3, 12.0), 8.0);
        assert!((19.0..=21.0).contains(&x), "{x}");
        assert!((y - 12.5).abs() <= 1.0, "{y}");
        // too far from it, or on flat paint: where it was
        assert_eq!(magnet(&lum, w, h, (35.0, 12.0), 5.0), (35.0, 12.0));
        let flat = vec![0.5; w * h];
        assert_eq!(magnet(&flat, w, h, (10.0, 10.0), 8.0), (10.0, 10.0));
    }
}
