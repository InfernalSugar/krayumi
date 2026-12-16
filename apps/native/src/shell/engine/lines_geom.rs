//! The geometry of editable line strokes, as the current app's (`lines.ts`): their boxes and
//! tiles, picking them, the whole-line eraser, moving, scaling and turning them, dragging a
//! point of one, the marks over the moving ones going along, copies to paste.

use krayumi_together::lines::{EditShape, LineStroke};

pub const STRIDE: usize = 6;
/// The tiles the engine redraws in.
pub const TILE: f32 = 64.0;

/// A box (canvas px): x0, y0, x1, y1; empty when x0 > x1.
pub type Box4 = [f32; 4];
/// An affine map [a, b, c, d, e, f]: (x, y) → (a x + c y + e, b x + d y + f).
pub type Affine = [f32; 6];
pub type Pt = (f32, f32);

pub const NONE: Box4 = [
    f32::INFINITY,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NEG_INFINITY,
];

pub fn point_count(s: &LineStroke) -> usize {
    s.pts.len() / STRIDE
}

/// The points a stroke shows (`from`..`to`): a cut piece's span, else all.
pub fn span_of(s: &LineStroke) -> (usize, usize) {
    let n = point_count(s);
    match s.span {
        None => (0, n),
        Some((a, b)) => {
            let to = (b as usize).min(n);
            ((a as usize).min(to), to)
        }
    }
}

/// How far paint may reach past the path.
pub fn reach(s: &LineStroke) -> f32 {
    (s.radius * s.reach.unwrap_or(0.0).max(2.5)) as f32 + 3.0
}

/// The area a stroke's paint can cover.
pub fn bounds(s: &LineStroke) -> Box4 {
    let mut b = NONE;
    for p in s.pts.as_chunks::<STRIDE>().0 {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    if b[0] > b[2] {
        return b;
    }
    let m = reach(s);
    [b[0] - m, b[1] - m, b[2] + m, b[3] + m]
}

pub fn touches(a: Box4, b: Box4) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// The paths' own box (no brush width), None for no points.
pub fn path_box<'a>(strokes: impl IntoIterator<Item = &'a LineStroke>) -> Option<Box4> {
    let mut b = NONE;
    for s in strokes {
        let (from, to) = span_of(s);
        for p in s.pts[from * STRIDE..to * STRIDE].as_chunks::<STRIDE>().0 {
            b = [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ];
        }
    }
    (b[0] <= b[2]).then_some(b)
}

/// The tiles (and the ring just outside the canvas) the boxes cover, as (tx, ty) pairs. A
/// canvas of 0 × 0 has no edges (a sketchbook's page): every tile the boxes cover.
pub fn tiles_of(boxes: &[Box4], w: u32, h: u32) -> Vec<i32> {
    let (lo, hi_x, hi_y) = if w == 0 || h == 0 {
        (i32::MIN, i32::MAX, i32::MAX)
    } else {
        (
            -1,
            (w as f32 / TILE).ceil() as i32,
            (h as f32 / TILE).ceil() as i32,
        )
    };
    let mut keys = std::collections::BTreeSet::new();
    for b in boxes {
        if b[0] > b[2] {
            continue;
        }
        let tx0 = ((b[0] / TILE).floor() as i32).max(lo);
        let ty0 = ((b[1] / TILE).floor() as i32).max(lo);
        let tx1 = ((b[2] / TILE).floor() as i32).min(hi_x);
        let ty1 = ((b[3] / TILE).floor() as i32).min(hi_y);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                keys.insert((ty, tx));
            }
        }
    }
    keys.into_iter().flat_map(|(ty, tx)| [tx, ty]).collect()
}

/// The strokes (bottom → top) whose paint reaches any of the tiles.
pub fn on_tiles<'a>(strokes: &'a [LineStroke], tiles: &[i32]) -> Vec<&'a LineStroke> {
    let set: std::collections::HashSet<(i32, i32)> = tiles
        .as_chunks::<2>()
        .0
        .iter()
        .map(|t| (t[0], t[1]))
        .collect();
    strokes
        .iter()
        .filter(|s| {
            let b = bounds(s);
            if b[0] > b[2] {
                return false;
            }
            let (tx0, ty0) = ((b[0] / TILE).floor() as i32, (b[1] / TILE).floor() as i32);
            let (tx1, ty1) = ((b[2] / TILE).floor() as i32, (b[3] / TILE).floor() as i32);
            (ty0..=ty1).any(|ty| (tx0..=tx1).any(|tx| set.contains(&(tx, ty))))
        })
        .collect()
}

/// The tiles a redraw must take in for strokes that smudge to come out as painted: all
/// that each smudging stroke there reaches (and its twins), again and again.
pub fn smudge_area(strokes: &[LineStroke], tiles: Vec<i32>, w: u32, h: u32) -> Vec<i32> {
    if !strokes.iter().any(|s| s.smudge) {
        return tiles;
    }
    let mut now = tiles;
    loop {
        let on = on_tiles(strokes, &now);
        let groups: std::collections::HashSet<&str> = on
            .iter()
            .filter(|s| s.smudge)
            .filter_map(|s| s.link.as_ref().map(|l| l.g.as_str()))
            .collect();
        let reached: Vec<Box4> = on
            .iter()
            .filter(|s| s.smudge)
            .map(|s| bounds(s))
            .chain(
                strokes
                    .iter()
                    .filter(|s| {
                        s.link
                            .as_ref()
                            .is_some_and(|l| groups.contains(l.g.as_str()))
                    })
                    .map(bounds),
            )
            .collect();
        if reached.is_empty() {
            return now;
        }
        let mut keys: std::collections::BTreeSet<(i32, i32)> = now
            .as_chunks::<2>()
            .0
            .iter()
            .map(|t| (t[0], t[1]))
            .collect();
        let n = keys.len();
        for t in tiles_of(&reached, w, h).as_chunks::<2>().0 {
            keys.insert((t[0], t[1]));
        }
        if keys.len() == n {
            return now;
        }
        now = keys.into_iter().flat_map(|(x, y)| [x, y]).collect();
    }
}

/// Replay groups: strokes made together (one link, one after another) share a number.
pub fn replay_groups(strokes: &[&LineStroke]) -> Vec<u32> {
    let mut n = 0;
    (0..strokes.len())
        .map(|i| {
            let s = strokes[i];
            let Some(l) = &s.link else { return 0 };
            if !s.clip.is_empty() {
                return 0;
            }
            if i > 0 {
                let p = strokes[i - 1];
                if p.clip.is_empty() && p.link.as_ref().is_some_and(|q| q.g == l.g) {
                    return n;
                }
            }
            n += 1;
            n
        })
        .collect()
}

// ---- hit tests ----

pub(crate) fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - ax - t * dx).hypot(py - ay - t * dy)
}

/// Distance from (x, y) to a stroke's path.
pub fn dist_to(s: &LineStroke, x: f32, y: f32) -> f32 {
    let p = &s.pts;
    let (from, to) = span_of(s);
    match to.saturating_sub(from) {
        0 => f32::INFINITY,
        1 => (x - p[from * STRIDE]).hypot(y - p[from * STRIDE + 1]),
        _ => (from + 1..to)
            .map(|i| {
                let (a, b) = ((i - 1) * STRIDE, i * STRIDE);
                seg_dist(x, y, p[a], p[a + 1], p[b], p[b + 1])
            })
            .fold(f32::INFINITY, f32::min),
    }
}

fn cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let o = |p: Pt, q: Pt, r: Pt| ((q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)).signum();
    o(a, b, c) * o(a, b, d) < 0.0 && o(c, d, a) * o(c, d, b) < 0.0
}

/// Distance between segment ab and a stroke's path (0 when they cross).
fn dist_to_seg(s: &LineStroke, a: Pt, b: Pt) -> f32 {
    let p = &s.pts;
    let (from, to) = span_of(s);
    let mut best = f32::INFINITY;
    for i in from..to {
        let q = (p[i * STRIDE], p[i * STRIDE + 1]);
        best = best.min(seg_dist(q.0, q.1, a.0, a.1, b.0, b.1));
        if i > from {
            let c = (p[(i - 1) * STRIDE], p[(i - 1) * STRIDE + 1]);
            if cross(a, b, c, q) {
                return 0.0;
            }
            best = best
                .min(seg_dist(a.0, a.1, c.0, c.1, q.0, q.1))
                .min(seg_dist(b.0, b.1, c.0, c.1, q.0, q.1));
        }
    }
    best
}

/// The stroke under (x, y): the topmost whose path passes within its half width (wins at
/// once), else the nearest within its half width plus `tol`. Its index.
pub fn hit_test(strokes: &[LineStroke], x: f32, y: f32, tol: f32) -> Option<usize> {
    let mut near = None;
    let mut near_d = f32::INFINITY;
    for (i, s) in strokes.iter().enumerate().rev() {
        if s.erase {
            continue;
        }
        let half = (s.radius as f32).max(1.5);
        let r = half + tol;
        let b = bounds(s);
        if x < b[0] - r || x > b[2] + r || y < b[1] - r || y > b[3] + r {
            continue;
        }
        let d = dist_to(s, x, y);
        if d <= half {
            return Some(i);
        }
        if d <= r && d - r < near_d {
            near = Some(i);
            near_d = d - r;
        }
    }
    near
}

/// The strokes with part of their path inside the box.
pub fn in_box(strokes: &[LineStroke], b: Box4) -> Vec<usize> {
    (0..strokes.len())
        .filter(|&i| {
            let s = &strokes[i];
            let (from, to) = span_of(s);
            !s.erase
                && s.pts[from * STRIDE..to * STRIDE]
                    .as_chunks::<STRIDE>()
                    .0
                    .iter()
                    .any(|p| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3])
        })
        .collect()
}

/// The whole-line eraser: the strokes it touches moving from a to b with radius `r`.
pub fn erase_whole(strokes: &[LineStroke], a: Pt, b: Pt, r: f32) -> Vec<usize> {
    let bx = [
        a.0.min(b.0) - r,
        a.1.min(b.1) - r,
        a.0.max(b.0) + r,
        a.1.max(b.1) + r,
    ];
    (0..strokes.len())
        .filter(|&i| {
            let s = &strokes[i];
            !s.erase && touches(bounds(s), bx) && dist_to_seg(s, a, b) <= r + s.radius as f32 * 0.5
        })
        .collect()
}

/// Whether an erase mark's paint can reach a stroke's (within both reaches).
pub fn mark_reaches(m: &LineStroke, s: &LineStroke) -> bool {
    if !touches(bounds(m), bounds(s)) {
        return false;
    }
    let r = reach(m) + reach(s);
    let path = |x: &LineStroke| -> Vec<Pt> {
        let (from, to) = span_of(x);
        (from.saturating_sub(1)..to)
            .map(|i| (x.pts[i * STRIDE], x.pts[i * STRIDE + 1]))
            .collect()
    };
    let segs = |p: Vec<Pt>| -> Vec<(Pt, Pt)> {
        if p.len() == 1 {
            vec![(p[0], p[0])]
        } else {
            p.windows(2).map(|w| (w[0], w[1])).collect()
        }
    };
    let (sa, sb) = (segs(path(m)), segs(path(s)));
    sa.iter().any(|&(p, q)| {
        sb.iter().any(|&(u, v)| {
            cross(p, q, u, v)
                || seg_dist(p.0, p.1, u.0, u.1, v.0, v.1) <= r
                || seg_dist(q.0, q.1, u.0, u.1, v.0, v.1) <= r
                || seg_dist(u.0, u.1, p.0, p.1, q.0, q.1) <= r
                || seg_dist(v.0, v.1, p.0, p.1, q.0, q.1) <= r
        })
    })
}

/// Strokes `ids` about to move: the erase marks over each come along as its own (`keep`:
/// not taken, only stepped over), and it moves up past them in the list.
pub fn detach(
    list: &[LineStroke],
    ids: &std::collections::HashSet<String>,
    keep: bool,
) -> Vec<LineStroke> {
    let mut after: std::collections::HashMap<String, Vec<LineStroke>> = Default::default();
    let mut lifted = std::collections::HashSet::new();
    for (i, s) in list.iter().enumerate() {
        if !ids.contains(&s.id) || s.erase {
            continue;
        }
        let over: Vec<usize> = (i + 1..list.len())
            .filter(|&j| list[j].erase && mark_reaches(&list[j], s))
            .collect();
        let Some(&last) = over.last() else { continue };
        lifted.insert(i);
        let mut moved = s.clone();
        if !keep {
            for &j in &over {
                if !moved.clip.iter().any(|c| c.id == list[j].id) {
                    moved.clip.push(list[j].clone());
                }
            }
        }
        after.entry(list[last].id.clone()).or_default().push(moved);
    }
    if lifted.is_empty() {
        return list.to_vec();
    }
    let mut out = Vec::with_capacity(list.len());
    for (i, s) in list.iter().enumerate() {
        if !lifted.contains(&i) {
            out.push(s.clone());
        }
        if let Some(more) = after.remove(&s.id) {
            out.extend(more);
        }
    }
    out
}

// ---- edits ----

fn map_pt(m: Affine, p: [f64; 2]) -> [f64; 2] {
    let m = m.map(|v| v as f64);
    [
        m[0] * p[0] + m[2] * p[1] + m[4],
        m[1] * p[0] + m[3] * p[1] + m[5],
    ]
}

fn transform_shape(sh: &EditShape, m: Affine) -> EditShape {
    match sh {
        EditShape::Poly {
            pts,
            closed,
            pressure,
            smooth,
            rect,
            solid,
        } => EditShape::Poly {
            pts: pts.iter().map(|p| map_pt(m, *p)).collect(),
            closed: *closed,
            pressure: *pressure,
            smooth: *smooth,
            // (a rectangle sheared is no rectangle)
            rect: *rect && {
                let mm = m.map(|v| v as f64);
                (mm[0] * mm[2] + mm[1] * mm[3]).abs()
                    < 1e-6 * (mm[0].hypot(mm[1]) * mm[2].hypot(mm[3])).max(1e-12)
            },
            solid: *solid,
        },
        EditShape::Curve {
            nodes,
            anchors,
            closed,
            pressure,
        } => EditShape::Curve {
            nodes: nodes.iter().map(|p| map_pt(m, *p)).collect(),
            anchors: anchors.clone(),
            closed: *closed,
            pressure: *pressure,
        },
        // (an arc: the stretch it's drawn along goes with its axes)
        EditShape::Ellipse { .. } if !sh.is_whole() => {
            crate::shell::engine::quickshape::ellipse_mapped(sh, |p| {
                let q = map_pt(m, [p.0 as f64, p.1 as f64]);
                (q[0] as f32, q[1] as f32)
            })
        }
        EditShape::Ellipse {
            c,
            a,
            b,
            theta,
            circle,
            pressure,
            start,
            sweep,
            solid,
        } => {
            let mm = m.map(|v| v as f64);
            let (cs, sn) = (theta.cos(), theta.sin());
            let u = [
                mm[0] * a * cs + mm[2] * a * sn,
                mm[1] * a * cs + mm[3] * a * sn,
            ];
            let v = [
                -mm[0] * b * sn + mm[2] * b * cs,
                -mm[1] * b * sn + mm[3] * b * cs,
            ];
            // u, v are conjugate half-axes of the new ellipse, perpendicular
            // only under a similarity: its real axes come from [u v]·[u v]ᵀ
            let (na, nb, nt) = principal_axes(u, v);
            EditShape::Ellipse {
                c: map_pt(m, *c),
                a: na,
                b: nb,
                theta: nt,
                circle: *circle && (na - nb).abs() < 0.01 * na.max(nb).max(1.0),
                pressure: *pressure,
                start: *start,
                sweep: *sweep,
                solid: *solid,
            }
        }
    }
}

/// The half-axes and angle of the ellipse with conjugate half-axes `u`, `v`
/// (the eigenvectors of M·Mᵀ, M = [u v]). Keeps `u`'s side as `a` when the
/// map is a similarity, so a plain move, turn or zoom changes nothing else.
fn principal_axes(u: [f64; 2], v: [f64; 2]) -> (f64, f64, f64) {
    let p = u[0] * u[0] + v[0] * v[0];
    let q = u[0] * u[1] + v[0] * v[1];
    let r = u[1] * u[1] + v[1] * v[1];
    let mid = (p + r) / 2.0;
    let d = (((p - r) / 2.0).powi(2) + q * q).sqrt();
    let (big, small) = ((mid + d).max(0.0).sqrt(), (mid - d).max(0.0).sqrt());
    if d <= 1e-9 * mid.max(1e-12) {
        // a circle: any axes will do, keep u's direction
        return (big, small, u[1].atan2(u[0]));
    }
    let t_big = 0.5 * (2.0 * q).atan2(p - r);
    let ua = u[1].atan2(u[0]);
    let off = |t: f64| {
        let x = (ua - t).rem_euclid(std::f64::consts::PI);
        x.min(std::f64::consts::PI - x)
    };
    // the axis nearer u stays `a`
    if off(t_big) <= off(t_big + std::f64::consts::FRAC_PI_2) {
        let t = if (ua - t_big).cos() < 0.0 {
            t_big + std::f64::consts::PI
        } else {
            t_big
        };
        (big, small, t)
    } else {
        let t2 = t_big + std::f64::consts::FRAC_PI_2;
        let t = if (ua - t2).cos() < 0.0 {
            t2 + std::f64::consts::PI
        } else {
            t2
        };
        (small, big, t)
    }
}

/// A stroke moved, scaled, turned (its brush scales along, its marks too).
pub fn transform(s: &LineStroke, m: Affine) -> LineStroke {
    let [a, b, c, d, e, f] = m;
    let mut out = s.clone();
    for p in out.pts.as_chunks_mut::<STRIDE>().0 {
        let (x, y) = (p[0], p[1]);
        p[0] = a * x + c * y + e;
        p[1] = b * x + d * y + f;
    }
    let k = (a * d - b * c).abs().sqrt();
    let k = if k == 0.0 { 1.0 } else { k as f64 };
    out.size = super::lines::scaled_size(s.size, k);
    out.radius = s.radius * k;
    out.shape = s.shape.as_ref().map(|sh| transform_shape(sh, m));
    out.clip = s.clip.iter().map(|x| transform(x, m)).collect();
    out
}

/// Rotation by `rad` about (cx, cy).
pub fn rotate_about(rad: f32, cx: f32, cy: f32) -> Affine {
    let (c, s) = (rad.cos(), rad.sin());
    [c, s, -s, c, cx - c * cx + s * cy, cy - s * cx - c * cy]
}

fn rdp(p: &[f32], i0: usize, i1: usize, eps: f32, keep: &mut [bool]) {
    let mut far = 0.0;
    let mut idx = None;
    for i in i0 + 1..i1 {
        let d = seg_dist(
            p[i * STRIDE],
            p[i * STRIDE + 1],
            p[i0 * STRIDE],
            p[i0 * STRIDE + 1],
            p[i1 * STRIDE],
            p[i1 * STRIDE + 1],
        );
        if d > far {
            far = d;
            idx = Some(i);
        }
    }
    if let Some(i) = idx
        && far > eps
    {
        keep[i] = true;
        rdp(p, i0, i, eps, keep);
        rdp(p, i, i1, eps, keep);
    }
}

/// The points to drag (point indices): the path's corners, simplified, at most `max`.
pub fn handles(s: &LineStroke, max: usize) -> Vec<usize> {
    let (from, to) = span_of(s);
    let n = to - from;
    if n <= 2 {
        return (from..to).collect();
    }
    let mut eps = (s.radius as f32 * 0.5).max(1.5);
    for _ in 0..12 {
        let mut keep = vec![false; to];
        keep[from] = true;
        keep[to - 1] = true;
        rdp(&s.pts, from, to - 1, eps, &mut keep);
        let out: Vec<usize> = (0..to).filter(|&i| keep[i]).collect();
        if out.len() <= max {
            return out;
        }
        eps *= 1.6;
    }
    vec![from, to - 1]
}

/// A cut piece made a stroke of its own (its points).
pub fn own_stroke(s: &LineStroke) -> LineStroke {
    if s.dabs.is_none() && s.span.is_none() {
        return s.clone();
    }
    let (from, to) = span_of(s);
    let mut out = s.clone();
    out.pts = s.pts[from * STRIDE..to.max(from + 1) * STRIDE].to_vec();
    out.dabs = None;
    out.span = None;
    out
}

/// The stroke with handle `h` (of `hs`) dragged by (dx, dy): the point all the way, its
/// neighbours less the farther along, nothing past the next handles; no shape any more.
pub fn drag_handle(s: &LineStroke, hs: &[usize], h: usize, dx: f32, dy: f32) -> LineStroke {
    if s.dabs.is_some() || s.span.is_some() {
        let from = span_of(s).0;
        let hs: Vec<usize> = hs.iter().map(|i| i - from).collect();
        return drag_handle(&own_stroke(s), &hs, h, dx, dy);
    }
    let n = point_count(s);
    let at = hs[h];
    let from = if h > 0 { hs[h - 1] } else { at };
    let to = if h + 1 < hs.len() { hs[h + 1] } else { at };
    let mut len = vec![0f64; n];
    for i in 1..n {
        len[i] = len[i - 1]
            + ((s.pts[i * STRIDE] - s.pts[(i - 1) * STRIDE]) as f64)
                .hypot((s.pts[i * STRIDE + 1] - s.pts[(i - 1) * STRIDE + 1]) as f64);
    }
    let ease = |t: f64| 0.5 - 0.5 * (std::f64::consts::PI * t.clamp(0.0, 1.0)).cos();
    let nz = |v: f64| if v == 0.0 { 1.0 } else { v };
    let mut out = s.clone();
    for i in from..=to {
        let w = if i < at {
            ease((len[i] - len[from]) / nz(len[at] - len[from]))
        } else if i > at {
            ease((len[to] - len[i]) / nz(len[to] - len[at]))
        } else {
            1.0
        };
        out.pts[i * STRIDE] += (dx as f64 * w) as f32;
        out.pts[i * STRIDE + 1] += (dy as f64 * w) as f32;
    }
    out.shape = None;
    out
}

/// A new stroke id (random, as the current app's `newId`).
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    // (std's hasher is seeded at random per process; a count makes each call new)
    static N: AtomicU64 = AtomicU64::new(0);
    let r = || -> u32 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(N.fetch_add(1, Ordering::Relaxed));
        h.finish() as u32
    };
    let b36 = |mut v: u32| {
        const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let mut o = Vec::new();
        loop {
            o.push(D[(v % 36) as usize]);
            v /= 36;
            if v == 0 {
                break;
            }
        }
        while o.len() < 7 {
            o.push(b'0');
        }
        o.reverse();
        String::from_utf8(o).unwrap_or_default()
    };
    format!("{}{}", b36(r()), b36(r()))
}

/// Strokes copied, to paste: new ids (linked twins stay linked together), moved.
pub fn paste_copies(strokes: &[LineStroke], dx: f32, dy: f32) -> Vec<LineStroke> {
    let mut groups: std::collections::HashMap<String, String> = Default::default();
    strokes
        .iter()
        .map(|s| {
            let mut out = if dx != 0.0 || dy != 0.0 {
                transform(s, [1.0, 0.0, 0.0, 1.0, dx, dy])
            } else {
                s.clone()
            };
            out.id = new_id();
            if let Some(l) = &s.link {
                let g = groups.entry(l.g.clone()).or_insert_with(new_id).clone();
                let mut nl = l.clone();
                nl.g = g;
                nl.cx += dx as f64;
                nl.cy += dy as f64;
                out.link = Some(nl);
            }
            out
        })
        .collect()
}

/// How far pasted strokes go: where copied from, or `step` px on for each time copies are
/// already there.
pub fn paste_offset(list: &[LineStroke], strokes: &[LineStroke], step: f32) -> f32 {
    let key = |s: &LineStroke, d: f32| {
        let i = span_of(s).0 * STRIDE;
        let at = |v: f32| ((v + d) * 10.0).round() as i64;
        let (x, y) = s.pts.get(i..i + 2).map_or((0.0, 0.0), |p| (p[0], p[1]));
        format!("{}|{}|{},{}", s.brush, point_count(s), at(x), at(y))
    };
    let there: std::collections::HashSet<String> = list.iter().map(|s| key(s, 0.0)).collect();
    (0..200)
        .map(|k| k as f32 * step)
        .find(|&d| !strokes.iter().any(|s| there.contains(&key(s, d))))
        .unwrap_or(0.0)
}

// ---- editable strokes on plain layers: what becomes plain pixels ----
//
// (the current app's `lines.ts`: on a plain layer the engine keeps, per tile, the pixels
// under the editable strokes, its base. When other paint changes tiles, the strokes there
// become plain pixels, "baked"; a tile's base sits under all its editable strokes, so
// baking a stroke bakes every older one sharing a tile with it too; then on each tile
// those reached, either no editable stroke is left (the base forgets the tile) or the
// baked ones are replayed into its base, under the ones left.)

/// The tiles (64 px) a stroke's paint can reach (`strokeTiles`).
pub fn stroke_tiles(s: &LineStroke) -> Vec<(i32, i32)> {
    let b = bounds(s);
    if b[0] > b[2] {
        return Vec::new();
    }
    // (cut to the biggest canvas and the ring round it)
    let most = (brush::SIDE_LIMIT as f32 / TILE).ceil() as i32;
    let at = |v: f32| ((v / TILE).floor() as i32).clamp(-1, most);
    let mut out = Vec::new();
    for ty in at(b[1])..=at(b[3]) {
        for tx in at(b[0])..=at(b[2]) {
            out.push((tx, ty));
        }
    }
    out
}

/// The strokes (indices) whose paint reaches any of `keys` (`strokesOnKeys`).
pub fn strokes_on_keys(
    strokes: &[LineStroke],
    keys: &std::collections::HashSet<(i32, i32)>,
) -> Vec<usize> {
    (0..strokes.len())
        .filter(|&i| stroke_tiles(&strokes[i]).iter().any(|t| keys.contains(t)))
        .collect()
}

/// The strokes that must become plain pixels when `start` do: those, and every older
/// stroke sharing a tile with one of them, again and again (`bakeClosure`).
pub fn bake_closure(
    strokes: &[LineStroke],
    start: impl IntoIterator<Item = usize>,
) -> std::collections::BTreeSet<usize> {
    let tiles: Vec<Vec<(i32, i32)>> = strokes.iter().map(stroke_tiles).collect();
    let mut on: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
    for (i, ts) in tiles.iter().enumerate() {
        for t in ts {
            on.entry(*t).or_default().push(i);
        }
    }
    let mut out = std::collections::BTreeSet::new();
    let mut todo: Vec<usize> = start.into_iter().filter(|&i| i < strokes.len()).collect();
    while let Some(i) = todo.pop() {
        if !out.insert(i) {
            continue;
        }
        for t in &tiles[i] {
            for &j in &on[t] {
                if j < i && !out.contains(&j) {
                    todo.push(j);
                }
            }
        }
    }
    out
}

/// What baking strokes `start` does (`bakePlan`): the strokes still editable, those
/// becoming plain pixels (in order), the tiles where the baked go into the base under ones
/// still editable, and the tiles no editable stroke reaches any more (the base forgets
/// them); each as (tx, ty) pairs. A stroke that can't be replayed bakes the ones over it.
pub fn bake_plan(
    strokes: &[LineStroke],
    start: &[usize],
    can_replay: impl Fn(&LineStroke) -> bool,
) -> (Vec<LineStroke>, Vec<LineStroke>, Vec<i32>, Vec<i32>) {
    use std::collections::BTreeSet;
    let mut out = bake_closure(strokes, start.iter().copied());
    loop {
        let mut keep_tiles = BTreeSet::new();
        let mut baked_tiles = BTreeSet::new();
        for (i, s) in strokes.iter().enumerate() {
            let set = if out.contains(&i) {
                &mut baked_tiles
            } else {
                &mut keep_tiles
            };
            set.extend(stroke_tiles(s));
        }
        let replay: Vec<(i32, i32)> = baked_tiles.intersection(&keep_tiles).copied().collect();
        let stuck: std::collections::HashSet<(i32, i32)> = replay
            .iter()
            .copied()
            .filter(|t| {
                out.iter()
                    .any(|&i| !can_replay(&strokes[i]) && stroke_tiles(&strokes[i]).contains(t))
            })
            .collect();
        if !stuck.is_empty() {
            let more = strokes_on_keys(strokes, &stuck);
            let before = out.len();
            out = bake_closure(strokes, out.iter().copied().chain(more));
            if out.len() > before {
                continue;
            }
        }
        let pairs = |v: &mut dyn Iterator<Item = (i32, i32)>| v.flat_map(|(x, y)| [x, y]).collect();
        let keep = (0..strokes.len())
            .filter(|i| !out.contains(i))
            .map(|i| strokes[i].clone())
            .collect();
        let baked = out.iter().map(|&i| strokes[i].clone()).collect();
        let drop = pairs(&mut baked_tiles.difference(&keep_tiles).copied());
        return (keep, baked, pairs(&mut replay.into_iter()), drop);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// a straight stroke from (x0, y0) to (x1, y1), a point every 2 px (lines.test.ts)
    pub fn line(x0: f32, y0: f32, x1: f32, y1: f32, id: &str) -> LineStroke {
        let n = (((x1 - x0).hypot(y1 - y0) / 2.0).ceil() as usize + 1).max(2);
        let mut pts = Vec::new();
        for i in 0..n {
            let t = i as f32 / (n - 1) as f32;
            pts.extend([
                x0 + (x1 - x0) * t,
                y0 + (y1 - y0) * t,
                0.5,
                0.1,
                -0.1,
                0.004,
            ]);
        }
        let mut s = crate::shell::engine::lines::new_stroke(
            id.into(),
            "pen",
            [0x11, 0x22, 0x33],
            1.0,
            1.0,
            6.0,
            42,
        );
        s.pts = pts;
        s
    }

    fn mark(x: f32) -> LineStroke {
        let mut m = line(x, 0.0, x, 100.0, &format!("e{x}"));
        m.erase = true;
        m
    }

    #[test]
    fn bounds_tiles_and_hits() {
        let b = bounds(&line(10.0, 20.0, 110.0, 20.0, "a"));
        assert!(b[0] < 7.0 && b[2] > 113.0 && b[1] < 17.0);
        let mut t: Vec<(i32, i32)> = tiles_of(&[[-10.0, 60.0, 70.0, 70.0]], 200, 100)
            .chunks(2)
            .map(|p| (p[0], p[1]))
            .collect();
        t.sort();
        assert_eq!(t, [(-1, 0), (-1, 1), (0, 0), (0, 1), (1, 0), (1, 1)]);
        assert!(tiles_of(&[[500.0, 500.0, 600.0, 600.0]], 200, 100).is_empty());
        // (a sketchbook's page: no edges)
        let mut t: Vec<(i32, i32)> = tiles_of(&[[-200.0, -10.0, -100.0, 70.0]], 0, 0)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|t| (t[0], t[1]))
            .collect();
        t.sort();
        assert_eq!(
            t,
            [
                (-4, -1),
                (-4, 0),
                (-4, 1),
                (-3, -1),
                (-3, 0),
                (-3, 1),
                (-2, -1),
                (-2, 0),
                (-2, 1)
            ]
        );
        let (a, b) = (
            line(5.0, 5.0, 30.0, 5.0, "a"),
            line(150.0, 150.0, 190.0, 190.0, "b"),
        );
        let list = [a, b];
        let t = tiles_of(&[[0.0, 0.0, 10.0, 10.0]], 256, 256);
        assert_eq!(
            on_tiles(&list, &t)
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            ["a"]
        );
        // hit tests
        let list = [
            line(0.0, 50.0, 100.0, 50.0, "a"),
            line(50.0, 0.0, 50.0, 100.0, "b"),
        ];
        assert_eq!(hit_test(&list, 20.0, 52.0, 0.0), Some(0));
        assert_eq!(hit_test(&list, 50.0, 50.0, 0.0), Some(1));
        assert_eq!(hit_test(&list, 20.0, 60.0, 0.0), None);
        assert_eq!(hit_test(&list, 20.0, 60.0, 8.0), Some(0));
        assert_eq!(in_box(&list, [0.0, 40.0, 30.0, 60.0]), [0]);
        assert_eq!(in_box(&list, [40.0, 40.0, 60.0, 60.0]), [0, 1]);
        // the whole-line eraser
        let list = [
            line(0.0, 50.0, 100.0, 50.0, "a"),
            line(0.0, 80.0, 100.0, 80.0, "b"),
        ];
        assert_eq!(erase_whole(&list, (50.0, 40.0), (50.0, 60.0), 2.0), [0]);
        assert_eq!(erase_whole(&list, (50.0, 0.0), (50.0, 100.0), 2.0), [0, 1]);
        assert!(erase_whole(&list, (50.0, 60.0), (50.0, 70.0), 2.0).is_empty());
        // erase marks are never picked, boxed or erased whole
        let list = [line(0.0, 50.0, 200.0, 50.0, "s"), mark(100.0)];
        assert_eq!(hit_test(&list, 100.0, 20.0, 2.0), None);
        assert!(in_box(&list, [90.0, 0.0, 110.0, 30.0]).is_empty());
        assert!(erase_whole(&list, (100.0, 10.0), (100.0, 20.0), 3.0).is_empty());
    }

    #[test]
    fn ellipse_under_any_map() {
        use super::super::quickshape::shape_path;
        let s = EditShape::Ellipse {
            c: [100.0, 80.0],
            a: 40.0,
            b: 20.0,
            theta: std::f64::consts::FRAC_PI_4,
            circle: false,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        };
        let maps: [Affine; 5] = [
            [2.0, 0.0, 0.0, 1.0, 3.0, -4.0],   // off-axis non-uniform scale
            [1.0, 0.0, 0.7, 1.0, 0.0, 0.0],    // shear
            [-1.0, 0.0, 0.0, 1.0, 200.0, 0.0], // mirror
            [0.5, 1.3, -0.9, 0.4, 10.0, 20.0], // anything
            [0.0, -1.0, 1.0, 0.0, 0.0, 0.0],   // a plain turn
        ];
        // distance from p to the nearest point of a dense outline
        let near = |path: &[super::super::quickshape::Pt], p: (f32, f32)| {
            path.windows(2)
                .map(|w| {
                    let (a, b) = (w[0], w[1]);
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9))
                        .clamp(0.0, 1.0);
                    (a.0 + t * dx - p.0).hypot(a.1 + t * dy - p.1)
                })
                .fold(f32::MAX, f32::min)
        };
        for m in maps {
            let got = shape_path(&transform_shape(&s, m));
            let want: Vec<_> = shape_path(&s)
                .into_iter()
                .map(|p| {
                    let q = map_pt(m, [p.0 as f64, p.1 as f64]);
                    (q[0] as f32, q[1] as f32)
                })
                .collect();
            for p in &want {
                assert!(
                    near(&got, *p) < 0.5,
                    "{m:?}: {p:?} is {} off",
                    near(&got, *p)
                );
            }
            for p in &got {
                assert!(
                    near(&want, *p) < 0.5,
                    "{m:?}: {p:?} is {} off",
                    near(&want, *p)
                );
            }
        }
        // a plain turn keeps a as a
        let EditShape::Ellipse { a, b, .. } = transform_shape(&s, maps[4]) else {
            unreachable!()
        };
        assert!((a - 40.0).abs() < 1e-6 && (b - 20.0).abs() < 1e-6);
    }

    #[test]
    fn edits() {
        let mut a = line(10.0, 10.0, 50.0, 10.0, "a");
        a.shape = Some(EditShape::Ellipse {
            c: [30.0, 10.0],
            a: 20.0,
            b: 10.0,
            theta: 0.0,
            circle: false,
            pressure: 0.5,
            start: 0.0,
            sweep: std::f64::consts::TAU,
            solid: None,
        });
        let moved = transform(&a, [1.0, 0.0, 0.0, 1.0, 5.0, 7.0]);
        assert_eq!((moved.pts[0], moved.pts[1]), (15.0, 17.0));
        assert_eq!(a.pts[0], 10.0);
        assert!(matches!(
            moved.shape,
            Some(EditShape::Ellipse {
                c: [35.0, 17.0],
                a: 20.0,
                b: 10.0,
                ..
            })
        ));
        let big = transform(&a, [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
        // twice as wide: the brush's size ×2^ln 2 (its radius is kept as a log)
        assert!(
            (big.size - 2f64.powf(2f64.ln())).abs() < 1e-9,
            "{}",
            big.size
        );
        assert_eq!(big.radius, 6.0);
        let turned = transform(&a, rotate_about(std::f32::consts::FRAC_PI_2, 30.0, 10.0));
        assert!((turned.pts[0] - 30.0).abs() < 1e-3 && (turned.pts[1] + 10.0).abs() < 1e-3);
        assert!((turned.size - 1.0).abs() < 1e-5);
        assert_eq!(turned.pts[2..6], a.pts[2..6]);
        // an L: a corner in the middle
        let mut l = line(0.0, 0.0, 1.0, 1.0, "L");
        l.pts.clear();
        for i in 0..=20 {
            l.pts.extend([i as f32 * 2.0, 0.0, 0.5, 0.0, 0.0, 0.004]);
        }
        for i in 21..=40 {
            l.pts
                .extend([40.0, (i - 20) as f32 * 2.0, 0.5, 0.0, 0.0, 0.004]);
        }
        let hs = handles(&l, 24);
        assert_eq!(hs, [0, 20, 40]);
        let d = drag_handle(&l, &hs, 1, 10.0, -10.0);
        let p = |i: usize| (d.pts[i * 6], d.pts[i * 6 + 1]);
        assert_eq!(p(20), (50.0, -10.0));
        assert_eq!(p(0), (0.0, 0.0));
        assert_eq!(p(40), (40.0, 40.0));
        assert!(p(10).0 > 20.0 && p(10).0 < 30.0);
        // long wiggly strokes: few handles
        let mut w = line(0.0, 0.0, 1.0, 1.0, "w");
        w.pts.clear();
        for i in 0..2000 {
            w.pts.extend([
                i as f32,
                (i as f32 / 5.0).sin() * 30.0,
                0.5,
                0.0,
                0.0,
                0.004,
            ]);
        }
        assert!(handles(&w, 24).len() <= 24);
    }

    #[test]
    fn detach_and_paste() {
        let s = line(0.0, 50.0, 200.0, 50.0, "s");
        let other = line(0.0, 300.0, 200.0, 300.0, "other");
        let m = mark(100.0);
        let later = line(0.0, 70.0, 200.0, 70.0, "later");
        let list = vec![s.clone(), other, m.clone(), later];
        let ids: std::collections::HashSet<String> = ["s".to_string()].into();
        let out = detach(&list, &ids, false);
        assert_eq!(
            out.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["other", "e100", "s", "later"]
        );
        assert_eq!(out[2].clip, vec![m]);
        let t = transform(&out[2], [1.0, 0.0, 0.0, 1.0, 30.0, 0.0]);
        assert!((t.clip[0].pts[0] - 130.0).abs() < 1e-3);
        assert!(detach(&list, &ids, true)[2].clip.is_empty());
        let ids: std::collections::HashSet<String> = ["other".to_string()].into();
        assert_eq!(detach(&list, &ids, false), list);
        // pasting
        let a = line(10.0, 10.0, 50.0, 10.0, "a");
        assert_eq!(paste_offset(&[], std::slice::from_ref(&a), 12.0), 0.0);
        assert_eq!(
            paste_offset(std::slice::from_ref(&a), std::slice::from_ref(&a), 12.0),
            12.0
        );
        let once = paste_copies(std::slice::from_ref(&a), 12.0, 12.0);
        assert_ne!(once[0].id, "a");
        assert!((once[0].pts[0] - 22.0).abs() < 1e-4);
        let both = [a.clone(), once[0].clone()];
        assert_eq!(paste_offset(&both, std::slice::from_ref(&a), 12.0), 24.0);
    }
}
