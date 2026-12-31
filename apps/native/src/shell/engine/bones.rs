//! Bones for drawings (S15-T09): bend a drawn arm with a skeleton instead of redrawing it
//! for every small move, as Toon Boom's deformers, Spine and Live2D do.
//!
//! - **A rig** belongs to a cel layer: bones drawn over one of its drawings (the rest
//!   drawing), each from its head to its tail, a bone starting at another's tail its child.
//! - **Poses** are keys at frames: each bone's turn from its rest, the children turning
//!   with their parents; between keys the turns are eased as motion keys are.
//! - **Make the frames** draws every frame from the first key to the last (on ones, twos
//!   or threes) as a real drawing: the rest drawing bent by the bones. Each point of it
//!   follows the bones near it (automatic weights: the nearer a bone, the more), through a
//!   mesh of small triangles, so a joint bends smoothly. Being drawings, they play and
//!   export exactly the same, and can be touched up by hand.
//! - **Pins (cut-out):** another layer pinned to a bone turns and moves with it (its motion
//!   keys are written from the bone's), so pieces on their own layers rotate at the
//!   joints; with the drawing library's part swaps, a cut-out character walks.
//!
//! Reaching, planting, stretching, shapes on sliders and wind are [`super::limbs`]'s.

use super::limbs::{
    Plant, SliderDriver, SliderShape, StretchKey, Wind, deform_in, driven_turns, lengths_at,
    planted, value_in, wind_push,
};

/// A bone: its head and tail on the rest drawing (canvas pixels), its parent (a bone it
/// starts from, turning with it).
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub head: (f32, f32),
    pub tail: (f32, f32),
    pub parent: Option<usize>,
}

/// Each bone's place in a pose: where its head is, how far it's turned in all (radians,
/// screen y down: positive turns clockwise on screen), and the head at rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub head: (f32, f32),
    pub turn: f32,
    pub rest_head: (f32, f32),
    /// how long it is (as many times its own length; it's as much thinner), and the way it
    /// points at rest (a unit vector)
    pub stretch: f32,
    pub axis: (f32, f32),
}

impl Placed {
    /// Where a point of the rest drawing goes with this bone.
    pub fn apply(&self, p: (f32, f32)) -> (f32, f32) {
        let (s, c) = self.turn.sin_cos();
        let (mut dx, mut dy) = (p.0 - self.rest_head.0, p.1 - self.rest_head.1);
        if self.stretch != 1.0 {
            // longer along the bone, thinner across it: the area stays
            let (ax, ay) = self.axis;
            let along = (dx * ax + dy * ay) * self.stretch;
            let across = (dy * ax - dx * ay) / self.stretch;
            (dx, dy) = (along * ax - across * ay, along * ay + across * ax);
        }
        (self.head.0 + dx * c - dy * s, self.head.1 + dx * s + dy * c)
    }
}

/// The way a bone points at rest (a unit vector).
fn axis_of(b: &Bone) -> (f32, f32) {
    let (dx, dy) = (b.tail.0 - b.head.0, b.tail.1 - b.head.1);
    let l = dx.hypot(dy);
    if l > 1e-6 {
        (dx / l, dy / l)
    } else {
        (1.0, 0.0)
    }
}

/// The bones posed: `turns` is each bone's own turn from its rest (radians), parents
/// before children (a bone's parent always comes earlier).
pub fn pose(bones: &[Bone], turns: &[f32]) -> Vec<Placed> {
    pose_full(bones, turns, &[], (0.0, 0.0))
}

/// The bones posed, the bones that start nowhere (the root) moved by `shift` first.
pub fn pose_at(bones: &[Bone], turns: &[f32], shift: (f32, f32)) -> Vec<Placed> {
    pose_full(bones, turns, &[], shift)
}

/// As [`pose_at`], each bone as long as `lengths` says (as many times its own; missing: 1).
pub fn pose_full(bones: &[Bone], turns: &[f32], lengths: &[f32], shift: (f32, f32)) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::with_capacity(bones.len());
    for (i, b) in bones.iter().enumerate() {
        let own = turns.get(i).copied().unwrap_or(0.0);
        // (a child's head comes from its parent, already moved)
        let (head, turn) = match b.parent.and_then(|p| out.get(p)) {
            Some(p) => (p.apply(b.head), p.turn + own),
            None => ((b.head.0 + shift.0, b.head.1 + shift.1), own),
        };
        out.push(Placed {
            head,
            turn,
            rest_head: b.head,
            stretch: lengths.get(i).copied().unwrap_or(1.0),
            axis: axis_of(b),
        });
    }
    out
}

/// A posed bone's tail.
pub fn tail(b: &Bone, p: &Placed) -> (f32, f32) {
    p.apply(b.tail)
}

/// A painted weight: an area (centre, radius, canvas pixels) that follows one bone, fully
/// in the middle, fading to its edge.
pub type Dab = (usize, f32, f32, f32);

/// How much each bone moves point `p` (summing to 1): the nearer the bone, the more,
/// falling off steeply so a limb stays stiff and only the joint bends; where weights were
/// painted, the painted bone takes over as strongly as the paint is there.
pub fn weights(bones: &[Bone], paint: &[Dab], p: (f32, f32)) -> Vec<f32> {
    let mut w = auto_weights(bones, p);
    // the strongest paint here, and its bone
    let mut best: Option<(usize, f32)> = None;
    for &(b, x, y, r) in paint {
        if b >= bones.len() || r <= 0.0 {
            continue;
        }
        let t = (1.0 - (p.0 - x).hypot(p.1 - y) / r).clamp(0.0, 1.0);
        let k = t * t * (3.0 - 2.0 * t);
        if k > 0.0 && best.is_none_or(|(_, v)| k > v) {
            best = Some((b, k));
        }
    }
    if let Some((b, k)) = best {
        for (i, v) in w.iter_mut().enumerate() {
            *v = *v * (1.0 - k) + if i == b { k } else { 0.0 };
        }
    }
    w
}

/// The automatic weights alone.
fn auto_weights(bones: &[Bone], p: (f32, f32)) -> Vec<f32> {
    let d: Vec<f32> = bones
        .iter()
        .map(|b| segment_distance(p, b.head, b.tail))
        .collect();
    let scale = bones
        .iter()
        .map(|b| (b.tail.0 - b.head.0).hypot(b.tail.1 - b.head.1))
        .fold(0.0f32, f32::max)
        .max(1.0);
    let soft = scale * 0.08;
    let mut w: Vec<f32> = d.iter().map(|d| 1.0 / (d + soft).powi(4)).collect();
    let sum: f32 = w.iter().sum();
    if sum > 0.0 {
        for v in &mut w {
            *v /= sum;
        }
    }
    w
}

/// Where point `p` of the rest drawing goes in a pose.
pub fn bend(bones: &[Bone], paint: &[Dab], placed: &[Placed], p: (f32, f32)) -> (f32, f32) {
    if bones.is_empty() {
        return p;
    }
    let w = weights(bones, paint, p);
    let mut out = (0.0, 0.0);
    for (wi, pl) in w.iter().zip(placed) {
        let q = pl.apply(p);
        out.0 += wi * q.0;
        out.1 += wi * q.1;
    }
    out
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = (dx * dx + dy * dy).max(1e-9);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// The rest drawing (straight RGBA8, `w` × `h`) bent into a pose: a mesh of small
/// triangles over its paint, each corner moved as the bones say, each triangle's pixels
/// drawn where it lands (read back through the triangle, between pixels).
pub fn bend_picture(
    rgba: &[u8],
    wh: (u32, u32),
    bones: &[Bone],
    paint: &[Dab],
    placed: &[Placed],
) -> Vec<u8> {
    bend_picture_with(rgba, wh, bones, paint, placed, &|p| p)
}

/// As [`bend_picture`], each point moved by `pre` first (the deformers, S23-T07), then by
/// the bones.
pub fn bend_picture_with(
    rgba: &[u8],
    (w, h): (u32, u32),
    bones: &[Bone],
    paint: &[Dab],
    placed: &[Placed],
    pre: &dyn Fn((f32, f32)) -> (f32, f32),
) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; w * h * 4];
    if rgba.len() < w * h * 4 {
        return out;
    }
    // the paint's box, a little wider
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            if rgba[(y * w + x) * 4 + 3] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x0 == usize::MAX {
        return out;
    }
    let cell = 8usize;
    let gx0 = x0.saturating_sub(cell) as f32;
    let gy0 = y0.saturating_sub(cell) as f32;
    let cols = ((x1 + cell - x0.saturating_sub(cell)) / cell + 2).max(2);
    let rows = ((y1 + cell - y0.saturating_sub(cell)) / cell + 2).max(2);
    let src = |i: usize, j: usize| (gx0 + (i * cell) as f32, gy0 + (j * cell) as f32);
    let moved: Vec<(f32, f32)> = (0..=rows)
        .flat_map(|j| (0..=cols).map(move |i| (i, j)))
        .map(|(i, j)| bend(bones, paint, placed, pre(src(i, j))))
        .collect();
    let at = |i: usize, j: usize| moved[j * (cols + 1) + i];
    let sample = |x: f32, y: f32| -> [f32; 4] {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (ix, iy) = (fx.floor(), fy.floor());
        let (ax, ay) = (fx - ix, fy - iy);
        let get = |x: f32, y: f32| -> [f32; 4] {
            if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
                return [0.0; 4];
            }
            let i = (y as usize * w + x as usize) * 4;
            let a = rgba[i + 3] as f32;
            // (premultiplied, so see-through edges don't darken)
            [
                rgba[i] as f32 * a,
                rgba[i + 1] as f32 * a,
                rgba[i + 2] as f32 * a,
                a,
            ]
        };
        let (a, b, c, d) = (
            get(ix, iy),
            get(ix + 1.0, iy),
            get(ix, iy + 1.0),
            get(ix + 1.0, iy + 1.0),
        );
        let mut v = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * ax;
            let bot = c[k] + (d[k] - c[k]) * ax;
            v[k] = top + (bot - top) * ay;
        }
        v
    };
    let mut tri = |s: [(f32, f32); 3], d: [(f32, f32); 3]| {
        let bx0 = d
            .iter()
            .map(|p| p.0)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let by0 = d
            .iter()
            .map(|p| p.1)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let bx1 = (d.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as usize).min(w);
        let by1 = (d.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as usize).min(h);
        let den = (d[1].1 - d[2].1) * (d[0].0 - d[2].0) + (d[2].0 - d[1].0) * (d[0].1 - d[2].1);
        if den.abs() < 1e-6 {
            return;
        }
        for y in by0..by1 {
            for x in bx0..bx1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let l0 =
                    ((d[1].1 - d[2].1) * (px - d[2].0) + (d[2].0 - d[1].0) * (py - d[2].1)) / den;
                let l1 =
                    ((d[2].1 - d[0].1) * (px - d[2].0) + (d[0].0 - d[2].0) * (py - d[2].1)) / den;
                let l2 = 1.0 - l0 - l1;
                let e = -1e-4;
                if l0 < e || l1 < e || l2 < e {
                    continue;
                }
                let sx = l0 * s[0].0 + l1 * s[1].0 + l2 * s[2].0;
                let sy = l0 * s[0].1 + l1 * s[1].1 + l2 * s[2].1;
                let v = sample(sx, sy);
                let o = (y * w + x) * 4;
                // where triangles overlap (a bend folding in), the more opaque stays
                if v[3] > out[o + 3] as f32 {
                    let a = v[3].max(1e-6);
                    out[o] = (v[0] / a).round().clamp(0.0, 255.0) as u8;
                    out[o + 1] = (v[1] / a).round().clamp(0.0, 255.0) as u8;
                    out[o + 2] = (v[2] / a).round().clamp(0.0, 255.0) as u8;
                    out[o + 3] = v[3].round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    };
    for j in 0..rows {
        for i in 0..cols {
            let (a, b, c, d) = (src(i, j), src(i + 1, j), src(i, j + 1), src(i + 1, j + 1));
            let (ma, mb, mc, md) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
            tri([a, b, c], [ma, mb, mc]);
            tri([b, d, c], [mb, md, mc]);
        }
    }
    out
}

/// A pose key: on `frame`, each bone's own turn (radians), eased to the next key.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseKey {
    pub frame: u32,
    pub turns: Vec<f32>,
    pub ease: String,
}

/// The turns at `frame` from the keys (sorted by frame), eased as motion keys are.
pub fn turns_at(keys: &[PoseKey], frame: u32, n: usize) -> Vec<f32> {
    turns_at_f(keys, frame as f32, n)
}

/// The turns at a moment between frames (the springs step between them).
pub fn turns_at_f(keys: &[PoseKey], frame: f32, n: usize) -> Vec<f32> {
    let get = |k: &PoseKey| -> Vec<f32> {
        (0..n)
            .map(|i| k.turns.get(i).copied().unwrap_or(0.0))
            .collect()
    };
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return vec![0.0; n];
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
    let (ta, tb) = (get(a), get(b));
    ta.iter().zip(&tb).map(|(p, q)| p + (q - p) * t).collect()
}

pub use ppstudio::{RigSlider as PoseSlider, SliderKey, SliderPose, SliderSwap};

/// An ease as motion keys have it, on `t` from 0 to 1.
pub(super) fn eased(ease: &str, t: f32) -> f32 {
    match ease {
        "in" => t * t,
        "out" => 1.0 - (1.0 - t) * (1.0 - t),
        "inout" => t * t * (3.0 - 2.0 * t),
        "hold" => 0.0,
        // a timing chart (S8-T01): through its ticks
        e => super::spacing::eased(e, t).unwrap_or(t),
    }
}

/// Where a slider rests with no keys: a slider at 0 (no pose added), a pad in its middle.
pub fn slider_rest(_sl: &PoseSlider) -> (f32, f32) {
    (0.0, 0.0)
}

/// A slider's value on a frame (between frames too), from its keys.
pub fn slider_value(sl: &PoseSlider, frame: f32) -> (f32, f32) {
    let keys = &sl.keys;
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return slider_rest(sl);
    };
    let at = |k: &SliderKey| (k.at[0], k.at[1]);
    if frame <= first.frame as f32 {
        return at(first);
    }
    if frame >= last.frame as f32 {
        return at(last);
    }
    let i = keys
        .iter()
        .rposition(|k| k.frame as f32 <= frame)
        .unwrap_or(0)
        .min(keys.len() - 2);
    let (a, b) = (&keys[i], &keys[i + 1]);
    let t = ((frame - a.frame as f32) / (b.frame - a.frame).max(1) as f32).clamp(0.0, 1.0);
    let t = eased(&a.ease, t);
    (
        a.at[0] + (b.at[0] - a.at[0]) * t,
        a.at[1] + (b.at[1] - a.at[1]) * t,
    )
}

/// Where a pose saved on a pad sits on its 3 × 3 grid (each way 0, 1 or 2).
pub fn pad_cell(at: (f32, f32)) -> (usize, usize) {
    let c = |v: f32| (v.clamp(-1.0, 1.0).round() + 1.0) as usize;
    (c(at.0), c(at.1))
}

/// The turns a slider adds at `at` (each bone's, radians): its saved poses blended.
///
/// A slider: straight between the poses either side (no pose at 0: nothing added there),
/// held past the ends. A pad: a 3 × 3 grid (no pose in the middle: nothing added there;
/// none on an edge: as the middle; none in a corner: its two edges' added together, so
/// left + up makes left-and-up), blended between the four round the point.
pub fn slider_turns(sl: &PoseSlider, at: (f32, f32), n: usize) -> Vec<f32> {
    let get = |p: &SliderPose| -> Vec<f32> {
        (0..n)
            .map(|i| p.turns.get(i).copied().unwrap_or(0.0))
            .collect()
    };
    let zero = vec![0.0; n];
    if sl.pad {
        let mut grid: [[Option<Vec<f32>>; 3]; 3] = Default::default();
        for p in &sl.poses {
            let (i, j) = pad_cell((p.at[0], p.at[1]));
            grid[j][i] = Some(get(p));
        }
        let mid = grid[1][1].clone().unwrap_or_else(|| zero.clone());
        for (i, j) in [(0, 1), (2, 1), (1, 0), (1, 2)] {
            if grid[j][i].is_none() {
                grid[j][i] = Some(mid.clone());
            }
        }
        for (i, j) in [(0, 0), (2, 0), (0, 2), (2, 2)] {
            if grid[j][i].is_none() {
                let (a, b) = (
                    grid[1][i].clone().unwrap_or_default(),
                    grid[j][1].clone().unwrap_or_default(),
                );
                grid[j][i] = Some((0..n).map(|k| a[k] + b[k] - mid[k]).collect());
            }
        }
        let x = at.0.clamp(-1.0, 1.0) + 1.0;
        let y = at.1.clamp(-1.0, 1.0) + 1.0;
        let (i, j) = ((x.floor() as usize).min(1), (y.floor() as usize).min(1));
        let (u, v) = (x - i as f32, y - j as f32);
        let g = |i: usize, j: usize| grid[j][i].clone().unwrap_or_else(|| zero.clone());
        let (a, b, c, d) = (g(i, j), g(i + 1, j), g(i, j + 1), g(i + 1, j + 1));
        return (0..n)
            .map(|k| {
                let top = a[k] + (b[k] - a[k]) * u;
                let bot = c[k] + (d[k] - c[k]) * u;
                top + (bot - top) * v
            })
            .collect();
    }
    let mut pts: Vec<(f32, Vec<f32>)> = sl.poses.iter().map(|p| (p.at[0], get(p))).collect();
    if !pts.iter().any(|p| p.0.abs() < 1e-4) {
        pts.push((0.0, zero.clone()));
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let x = at.0;
    let (Some(first), Some(last)) = (pts.first(), pts.last()) else {
        return zero;
    };
    if x <= first.0 {
        return first.1.clone();
    }
    if x >= last.0 {
        return last.1.clone();
    }
    let i = pts
        .iter()
        .rposition(|p| p.0 <= x)
        .unwrap_or(0)
        .min(pts.len() - 2);
    let (a, b) = (&pts[i], &pts[i + 1]);
    let t = ((x - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
    (0..n).map(|k| a.1[k] + (b.1[k] - a.1[k]) * t).collect()
}

/// The root's move keyed on a frame (S23-T05): the whole rig moved by as much (canvas
/// pixels), on a smooth curve through the keys: a hip bobbing, a body travelling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RootKey {
    pub frame: u32,
    pub at: (f32, f32),
}

/// The root's move at a moment, from its keys (none: not moved).
pub fn shift_at(keys: &[RootKey], frame: f32) -> (f32, f32) {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return (0.0, 0.0);
    };
    if frame <= first.frame as f32 {
        return first.at;
    }
    if frame >= last.frame as f32 {
        return last.at;
    }
    let i = keys
        .iter()
        .rposition(|k| k.frame as f32 <= frame)
        .unwrap_or(0)
        .min(keys.len() - 2);
    let (a, b) = (&keys[i], &keys[i + 1]);
    let t = ((frame - a.frame as f32) / (b.frame - a.frame).max(1) as f32).clamp(0.0, 1.0);
    // a smooth curve through the keys (S23-T06: a breakdown's dip is an arc, not a corner)
    let p0 = keys.get(i.wrapping_sub(1)).map_or(a.at, |k| k.at);
    let p3 = keys.get(i + 2).map_or(b.at, |k| k.at);
    let cr = |p0: f32, p1: f32, p2: f32, p3: f32| {
        let (t2, t3) = (t * t, t * t * t);
        0.5 * (2.0 * p1
            + (p2 - p0) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3)
    };
    (
        cr(p0.0, a.at.0, b.at.0, p3.0),
        cr(p0.1, a.at.1, b.at.1, p3.1),
    )
}

/// What poses a rig on a frame: its pose keys, with the sliders' poses added on top, and
/// the root's moves.
#[derive(Debug, Clone, Copy)]
pub struct Drive<'a> {
    pub keys: &'a [PoseKey],
    pub sliders: &'a [PoseSlider],
    pub root: &'a [RootKey],
    pub deformers: &'a [super::deform::Deformer],
    /// the bones (what's planted is solved over them)
    pub bones: &'a [Bone],
    pub stretch: &'a [StretchKey],
    pub plants: &'a [Plant],
    pub wind: Option<Wind>,
}

impl<'a> Drive<'a> {
    /// The pose keys alone.
    pub fn keys(keys: &'a [PoseKey]) -> Self {
        Drive {
            keys,
            sliders: &[],
            root: &[],
            deformers: &[],
            bones: &[],
            stretch: &[],
            plants: &[],
            wind: None,
        }
    }

    /// The root's move at a moment.
    pub fn shift(&self, frame: f32) -> (f32, f32) {
        shift_at(self.root, frame)
    }

    /// Each bone's length at a moment (as many times its own).
    pub fn lengths(&self, frame: f32, n: usize) -> Vec<f32> {
        lengths_at(self.stretch, frame, n)
    }

    /// Each bone's own turn at a moment (between frames too): the keys', plus the sliders',
    /// what's planted held where it is.
    pub fn at(&self, frame: f32, n: usize) -> Vec<f32> {
        let mut t = turns_at_f(self.keys, frame, n);
        for (k, v) in self.sliders_at(frame, n, None).into_iter().enumerate() {
            t[k] += v;
        }
        self.settle(t, frame, n)
    }

    /// A pose with the sliders its bones move added, and what's planted held. (The sliders
    /// are read off the pose as planted; what they add is planted again.)
    pub fn settle(&self, t: Vec<f32>, frame: f32, n: usize) -> Vec<f32> {
        let hold = |t: Vec<f32>| {
            if self.plants.is_empty() || self.bones.len() != n {
                return t;
            }
            planted(
                self.bones,
                self.plants,
                frame,
                t,
                &self.lengths(frame, n),
                self.shift(frame),
            )
        };
        if !self.sliders.iter().any(|sl| sl.driver.is_some()) {
            return hold(t);
        }
        let add = driven_turns(self.sliders, &hold(t.clone()), n);
        hold(t.iter().zip(&add).map(|(a, b)| a + b).collect())
    }

    /// The sliders' turns added at a moment (but slider `skip`'s).
    pub fn sliders_at(&self, frame: f32, n: usize, skip: Option<usize>) -> Vec<f32> {
        let mut t = vec![0.0; n];
        for (i, sl) in self.sliders.iter().enumerate() {
            // (one a bone moves follows the pose: see `settle`)
            if Some(i) == skip || sl.poses.is_empty() || (sl.driver.is_some() && !sl.pad) {
                continue;
            }
            for (k, v) in slider_turns(sl, slider_value(sl, frame), n)
                .into_iter()
                .enumerate()
            {
                t[k] += v;
            }
        }
        t
    }

    /// The first and last keyed frames (pose keys and slider keys).
    pub fn span(&self) -> Option<(u32, u32)> {
        let frames = self
            .keys
            .iter()
            .map(|k| k.frame)
            .chain(
                self.sliders
                    .iter()
                    .flat_map(|s| s.keys.iter().map(|k| k.frame)),
            )
            .chain(self.root.iter().map(|k| k.frame))
            .chain(
                self.deformers
                    .iter()
                    .flat_map(|d| d.keys.iter().map(|k| k.frame)),
            )
            .chain(self.stretch.iter().map(|k| k.frame));
        let keyed = frames.fold(None, |acc, f| match acc {
            None => Some((f, f)),
            Some((a, b)) => Some((a.min(f), b.max(f))),
        });
        // (wind: to the last frame it blows on; alone, from the start)
        match (keyed, self.wind) {
            (Some((a, b)), Some(w)) => Some((a, b.max(w.last))),
            (None, Some(w)) => Some((0, w.last)),
            (k, None) => k,
        }
    }
}

/// A springy bone (S23-T03): it isn't posed by hand but lags behind the bones it hangs
/// from, swings and settles, like hair, a tail or a scarf. Each setting runs 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// how hard it pulls back to its pose: 0 floppy and slow, 1 stiff and quick
    pub stiff: f32,
    /// how fast a swing dies down: 0 swings on and on, 1 settles at once
    pub damp: f32,
    /// how much it droops (pulled straight down the screen)
    pub gravity: f32,
}

impl Default for Spring {
    fn default() -> Self {
        Spring {
            stiff: 0.2,
            damp: 0.25,
            gravity: 0.0,
        }
    }
}

impl Spring {
    /// Its natural swing (radians a second) and its damping ratio.
    fn omega_zeta(&self) -> (f32, f32) {
        let hz = 0.2 + 5.8 * self.stiff.clamp(0.0, 1.0).powi(2);
        let zeta = 0.04 + 0.96 * self.damp.clamp(0.0, 1.0);
        (std::f32::consts::TAU * hz, zeta)
    }
}

/// Steps the springs take between two frames.
const SUBSTEPS: u32 = 8;
/// The longest the springs keep going after the last key to settle (seconds).
pub const SETTLE_MAX_S: f32 = 3.0;
/// How long the wind has blown before the first frame (seconds): what it moves is moving.
const WIND_BEFORE_S: f32 = 2.0;

/// A springy bone's moving end: where it is and how fast it goes (canvas pixels).
#[derive(Debug, Clone, Copy)]
struct Tip {
    p: (f32, f32),
    v: (f32, f32),
}

/// The springy bones' ends as they swing, kept from one moment to the next while a
/// character's live ([`SpringRun::resume`]).
pub struct Tips(Vec<Option<Tip>>);

/// Springs running over the keys' poses, a frame at a time.
pub struct SpringRun<'a> {
    bones: &'a [Bone],
    drive: Drive<'a>,
    springs: &'a std::collections::BTreeMap<usize, Spring>,
    fps: f32,
    frame: u32,
    tips: Vec<Option<Tip>>,
    placed: Vec<Placed>,
}

fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

impl<'a> SpringRun<'a> {
    /// Starts at `frame`, each springy bone at rest in the keys' pose there.
    pub fn new(
        bones: &'a [Bone],
        drive: Drive<'a>,
        springs: &'a std::collections::BTreeMap<usize, Spring>,
        frame: u32,
        fps: u32,
    ) -> Self {
        let n = bones.len();
        let at = frame as f32;
        let placed = pose_full(
            bones,
            &drive.at(at, n),
            &drive.lengths(at, n),
            drive.shift(at),
        );
        let tips = (0..n)
            .map(|i| {
                springs.contains_key(&i).then(|| Tip {
                    p: tail(&bones[i], &placed[i]),
                    v: (0.0, 0.0),
                })
            })
            .collect();
        let mut run = SpringRun {
            bones,
            drive,
            springs,
            fps: fps.max(1) as f32,
            frame,
            tips,
            placed,
        };
        // wind: already blowing when it starts (the pose held, two seconds of it)
        if drive.wind.is_some() && !springs.is_empty() {
            let steps = (WIND_BEFORE_S * run.fps * SUBSTEPS as f32) as u32;
            let dt = 1.0 / (run.fps * SUBSTEPS as f32);
            for k in 0..steps {
                let when = at / run.fps - WIND_BEFORE_S + k as f32 * dt;
                run.part(at, when, dt);
            }
        }
        run
    }

    /// On from where the springy bones were (`tips`; none: started afresh), over the pose
    /// on `frame`.
    pub fn resume(
        bones: &'a [Bone],
        drive: Drive<'a>,
        springs: &'a std::collections::BTreeMap<usize, Spring>,
        frame: u32,
        fps: u32,
        tips: Option<Tips>,
    ) -> Self {
        // (the wind doesn't have to blow for a while first when it's been blowing)
        let calm = Drive {
            wind: drive.wind.filter(|_| tips.is_none()),
            ..drive
        };
        let mut run = SpringRun::new(bones, calm, springs, frame, fps);
        run.drive = drive;
        if let Some(t) = tips
            && t.0.len() == bones.len()
        {
            for (own, was) in run.tips.iter_mut().zip(t.0) {
                if own.is_some() && was.is_some() {
                    *own = was;
                }
            }
        }
        run
    }

    /// `secs` on with the keys' pose held as it is on this frame, the wind as at `when`
    /// (seconds).
    pub fn carry(&mut self, secs: f32, when: f32) {
        let n = ((secs * 192.0).ceil() as u32).clamp(1, 96);
        let dt = secs.max(1e-3) / n as f32;
        for k in 0..n {
            self.part(self.frame as f32, when + k as f32 * dt, dt);
        }
    }

    pub fn into_tips(self) -> Tips {
        Tips(self.tips)
    }

    /// The frame it's on.
    pub fn frame(&self) -> u32 {
        self.frame
    }

    /// The bones placed on this frame, springs and all.
    pub fn placed(&self) -> &[Placed] {
        &self.placed
    }

    /// Each bone's own turn on this frame (as a pose key holds them).
    pub fn turns(&self) -> Vec<f32> {
        self.bones
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let parent = b
                    .parent
                    .and_then(|p| self.placed.get(p))
                    .map_or(0.0, |p| p.turn);
                self.placed[i].turn - parent
            })
            .collect()
    }

    /// Whether every spring is barely moving now (a swing's turning point too, for an
    /// instant: see [`last_frame`]).
    pub fn still(&self) -> bool {
        self.tips.iter().enumerate().all(|(i, t)| {
            let Some(t) = t else { return true };
            let len = (self.bones[i].tail.0 - self.bones[i].head.0)
                .hypot(self.bones[i].tail.1 - self.bones[i].head.1);
            t.v.0.hypot(t.v.1) < (len * 0.03).max(1.5)
        })
    }

    /// One frame on.
    pub fn step(&mut self) {
        let dt = 1.0 / (self.fps * SUBSTEPS as f32);
        for k in 1..=SUBSTEPS {
            let t = self.frame as f32 + k as f32 / SUBSTEPS as f32;
            self.part(t, t / self.fps, dt);
        }
        self.frame += 1;
    }

    /// `dt` seconds on, the keys' pose as at moment `t` (frames), the wind as at `when`
    /// (seconds).
    fn part(&mut self, t: f32, when: f32, dt: f32) {
        let n = self.bones.len();
        let own = self.drive.at(t, n);
        let lengths = self.drive.lengths(t, n);
        let sh = self.drive.shift(t);
        let mut placed: Vec<Placed> = Vec::with_capacity(n);
        for (i, b) in self.bones.iter().enumerate() {
            let parent = b.parent.and_then(|p| placed.get(p).copied());
            // (the root moved; a child's head comes from its parent, already moved)
            let head = parent.map_or((b.head.0 + sh.0, b.head.1 + sh.1), |p| p.apply(b.head));
            let keyed_turn = parent.map_or(0.0, |p| p.turn) + own.get(i).copied().unwrap_or(0.0);
            let turn = match (self.tips[i].as_mut(), self.springs.get(&i)) {
                (Some(tip), Some(sp)) => {
                    let rest = (b.tail.1 - b.head.1).atan2(b.tail.0 - b.head.0);
                    let len = (b.tail.0 - b.head.0).hypot(b.tail.1 - b.head.1) * lengths[i];
                    let len = len.max(1.0);
                    let want_dir = rest + keyed_turn;
                    let want = (head.0 + len * want_dir.cos(), head.1 + len * want_dir.sin());
                    let (w, z) = sp.omega_zeta();
                    let g = sp.gravity.clamp(0.0, 1.0) * len * 60.0;
                    let push = self
                        .drive
                        .wind
                        .map_or((0.0, 0.0), |wd| wind_push(&wd, when, head, len));
                    let a = (
                        w * w * (want.0 - tip.p.0) - 2.0 * z * w * tip.v.0 + push.0,
                        w * w * (want.1 - tip.p.1) - 2.0 * z * w * tip.v.1 + g + push.1,
                    );
                    tip.v.0 += a.0 * dt;
                    tip.v.1 += a.1 * dt;
                    let moved = (tip.p.0 + tip.v.0 * dt, tip.p.1 + tip.v.1 * dt);
                    // the bone keeps its length: the end on a circle round the head
                    let (dx, dy) = (moved.0 - head.0, moved.1 - head.1);
                    let d = dx.hypot(dy);
                    let dir = if d > 1e-4 {
                        (dx / d, dy / d)
                    } else {
                        (want_dir.cos(), want_dir.sin())
                    };
                    let p = (head.0 + dir.0 * len, head.1 + dir.1 * len);
                    // its speed: how far it really went (the head carries it along)
                    tip.v = ((p.0 - tip.p.0) / dt, (p.1 - tip.p.1) / dt);
                    tip.p = p;
                    let ang = dir.1.atan2(dir.0);
                    keyed_turn + wrap_angle(ang - rest - keyed_turn)
                }
                _ => keyed_turn,
            };
            placed.push(Placed {
                head,
                turn,
                rest_head: b.head,
                stretch: lengths[i],
                axis: axis_of(b),
            });
        }
        self.placed = placed;
    }
}

/// Each bone's own turns on frames `from` to `to` (inclusive), the springy bones lagging
/// and swinging as the springs say, run from the first key. Without springs: the keys'.
pub fn turns_with_springs(
    bones: &[Bone],
    drive: Drive,
    springs: &std::collections::BTreeMap<usize, Spring>,
    fps: u32,
    from: u32,
    to: u32,
) -> Vec<Vec<f32>> {
    let n = bones.len();
    let start = drive.span().map_or(from, |s| s.0);
    if springs.is_empty() || from <= start && to < start {
        return (from..=to).map(|f| drive.at(f as f32, n)).collect();
    }
    let mut out = Vec::new();
    // (before the first key: as it is there)
    for _ in from..start.min(to + 1) {
        out.push(drive.at(start as f32, n));
    }
    let mut run = SpringRun::new(bones, drive, springs, start, fps);
    while run.frame() <= to {
        if run.frame() >= from {
            out.push(run.turns());
        }
        run.step();
    }
    out
}

/// The last frame to make: the last key's, or, with springs, the frame they've settled by
/// (at most [`SETTLE_MAX_S`] later).
pub fn last_frame(
    bones: &[Bone],
    drive: Drive,
    springs: &std::collections::BTreeMap<usize, Spring>,
    fps: u32,
) -> Option<u32> {
    let (first, last) = drive.span()?;
    // (in the wind they never settle: to the last frame it blows on)
    if springs.is_empty() || drive.wind.is_some() {
        return Some(last);
    }
    let mut run = SpringRun::new(bones, drive, springs, first, fps);
    while run.frame() < last {
        run.step();
    }
    let cap = last + (SETTLE_MAX_S * fps.max(1) as f32) as u32;
    // (still for a few frames running: not just the top of a swing)
    let mut calm: u32 = 0;
    while run.frame() < cap && calm < 4 {
        run.step();
        calm = if run.still() { calm + 1 } else { 0 };
    }
    // (the still frames but the first aren't needed)
    Some(run.frame().saturating_sub(calm.saturating_sub(1)).max(last))
}

/// A layer pinned to a bone, as a motion key at a pose (canvas `w` × `h`): the layer turned
/// with the bone about its head and moved with it. (A motion turns about the canvas's
/// middle, anticlockwise in degrees.)
pub fn pin_key(p: &Placed, frame: u32, ease: &str, (w, h): (u32, u32)) -> ppstudio::MotionKey {
    let c = (w as f32 / 2.0, h as f32 / 2.0);
    // the motion: q → c + d + M (q − c), M the bone's turn; the head at rest lands on the
    // head posed
    let m = |v: (f32, f32)| {
        let (s, co) = p.turn.sin_cos();
        (v.0 * co - v.1 * s, v.0 * s + v.1 * co)
    };
    let r = m((p.rest_head.0 - c.0, p.rest_head.1 - c.1));
    ppstudio::MotionKey {
        frame,
        opacity: 1.0,
        x: p.head.0 - c.0 - r.0,
        y: p.head.1 - c.1 - r.1,
        scale: 1.0,
        // (a clockwise turn on screen is an anticlockwise one of minus as much)
        angle: -p.turn.to_degrees(),
        ease: ease.to_string(),
        curve: None,
        path_in: None,
        path_out: None,
        blur: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    pub(super) fn arm_pub() -> Vec<Bone> {
        arm()
    }

    /// An arm: the upper arm from the shoulder (100, 100) to the elbow (200, 100), the
    /// forearm on to the wrist (300, 100).
    fn arm() -> Vec<Bone> {
        vec![
            Bone {
                head: (100.0, 100.0),
                tail: (200.0, 100.0),
                parent: None,
            },
            Bone {
                head: (200.0, 100.0),
                tail: (300.0, 100.0),
                parent: Some(0),
            },
        ]
    }

    /// A head turning on its neck (bone 0) and a ponytail hanging from it (bone 1): the
    /// head keyed straight on frame 1 and turned on frame 13, the ponytail never keyed.
    fn head_and_ponytail() -> (Vec<Bone>, Vec<PoseKey>) {
        let bones = vec![
            Bone {
                head: (200.0, 200.0),
                tail: (200.0, 120.0),
                parent: None,
            },
            Bone {
                head: (200.0, 120.0),
                tail: (240.0, 180.0),
                parent: Some(0),
            },
        ];
        let keys = vec![
            PoseKey {
                frame: 0,
                turns: vec![0.0, 0.0],
                ease: "inout".into(),
            },
            PoseKey {
                frame: 12,
                turns: vec![0.6, 0.0],
                ease: "inout".into(),
            },
        ];
        (bones, keys)
    }

    #[test]
    fn a_ponytail_swings_and_settles_with_no_keys_of_its_own() {
        let (bones, keys) = head_and_ponytail();
        let springs: std::collections::BTreeMap<usize, Spring> =
            [(1usize, Spring::default())].into();
        // without springs it's stuck to the head
        let stiff = turns_with_springs(&bones, Drive::keys(&keys), &Default::default(), 24, 0, 30);
        assert!(stiff.iter().all(|t| t[1] == 0.0));
        let end = last_frame(&bones, Drive::keys(&keys), &springs, 24).unwrap();
        assert!(end > 12 && end <= 12 + 72, "settled on frame {end}");
        let t = turns_with_springs(&bones, Drive::keys(&keys), &springs, 24, 0, end);
        assert_eq!(t.len() as u32, end + 1);
        // the head is the keys' alone
        for (f, tf) in t.iter().enumerate() {
            assert!((tf[0] - turns_at(&keys, f as u32, 2)[0]).abs() < 1e-5);
        }
        // at rest on the first frame
        assert!(t[0][1].abs() < 1e-4, "{}", t[0][1]);
        // while the head turns (clockwise on screen), the ponytail drags behind
        assert!(t[6][1] < -0.02, "lags: {}", t[6][1]);
        let most = t.iter().map(|x| x[1]).fold(0.0f32, f32::min);
        assert!(most < -0.1, "lags most: {most}");
        // once the head stops, it swings past and back
        let past = t[12..].iter().map(|x| x[1]).fold(f32::MIN, f32::max);
        assert!(past > 0.01, "swings past: {past}");
        // and settles where it hangs on the head
        assert!(
            t[end as usize][1].abs() < 0.03,
            "settled: {}",
            t[end as usize][1]
        );
        // the same frames asked for one at a time give the same
        let one = turns_with_springs(&bones, Drive::keys(&keys), &springs, 24, 6, 6);
        assert!((one[0][1] - t[6][1]).abs() < 1e-6);
        // keeps its length: the ponytail's end on its circle round its head
        let pl = pose(&bones, &t[8]);
        let len = (pl[1].head.0 - tail(&bones[1], &pl[1]).0)
            .hypot(pl[1].head.1 - tail(&bones[1], &pl[1]).1);
        assert!((len - 72.111).abs() < 0.05, "{len}");
    }

    #[test]
    fn spring_settings_change_the_swing() {
        let (bones, keys) = head_and_ponytail();
        let run = |sp: Spring| {
            let m: std::collections::BTreeMap<usize, Spring> = [(1usize, sp)].into();
            turns_with_springs(&bones, Drive::keys(&keys), &m, 24, 0, 60)
        };
        let lag = |t: &Vec<Vec<f32>>| t[6][1].abs();
        let soft = run(Spring {
            stiff: 0.1,
            ..Spring::default()
        });
        let hard = run(Spring {
            stiff: 0.9,
            ..Spring::default()
        });
        assert!(
            lag(&soft) > lag(&hard) * 2.0,
            "{} {}",
            lag(&soft),
            lag(&hard)
        );
        // more damping: a smaller swing past where it hangs, after the stop
        let swing = |t: &Vec<Vec<f32>>| t[12..].iter().map(|x| x[1]).fold(0.0, f32::max);
        let loose = run(Spring {
            damp: 0.05,
            ..Spring::default()
        });
        let damped = run(Spring {
            damp: 0.9,
            ..Spring::default()
        });
        assert!(swing(&loose) > swing(&damped) * 2.0);
        // gravity: a ponytail held still droops (towards straight down: a turn the
        // positive way here)
        let still: Vec<PoseKey> = keys
            .iter()
            .map(|k| PoseKey {
                turns: vec![0.0, 0.0],
                ..k.clone()
            })
            .collect();
        let heavy: std::collections::BTreeMap<usize, Spring> = [(
            1usize,
            Spring {
                gravity: 1.0,
                ..Spring::default()
            },
        )]
        .into();
        let t = turns_with_springs(&bones, Drive::keys(&still), &heavy, 24, 0, 60);
        assert!(t[60][1] > 0.05 && t[60][1] < 0.6, "{}", t[60][1]);
        // nothing blows up, even at the ends of the sliders
        for sp in [
            Spring {
                stiff: 1.0,
                damp: 0.0,
                gravity: 1.0,
            },
            Spring {
                stiff: 0.0,
                damp: 1.0,
                gravity: 1.0,
            },
        ] {
            assert!(
                run(sp)
                    .iter()
                    .flatten()
                    .all(|x| x.is_finite() && x.abs() < 7.0)
            );
        }
    }

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 0.5
    }

    #[test]
    fn children_turn_with_their_parents() {
        let bones = arm();
        // the elbow bent a quarter turn (clockwise on screen: the forearm points down)
        let p = pose(&bones, &[0.0, FRAC_PI_2]);
        assert!(near(tail(&bones[1], &p[1]), (200.0, 200.0)));
        // the shoulder turned a quarter too: the elbow goes down, the forearm points left
        let p = pose(&bones, &[FRAC_PI_2, FRAC_PI_2]);
        assert!(near(p[1].head, (100.0, 200.0)));
        assert!(near(tail(&bones[1], &p[1]), (0.0, 200.0)));
    }

    #[test]
    fn a_limb_stays_stiff_and_the_joint_bends() {
        let bones = arm();
        let p = pose(&bones, &[0.0, FRAC_PI_2]);
        // the middle of the upper arm doesn't move; the middle of the forearm turns
        assert!(near(bend(&bones, &[], &p, (150.0, 100.0)), (150.0, 100.0)));
        let q = bend(&bones, &[], &p, (250.0, 100.0));
        assert!(
            (q.0 - 200.0).abs() < 3.0 && (q.1 - 150.0).abs() < 3.0,
            "{q:?}"
        );
        // weights sum to one
        let w = weights(&bones, &[], (210.0, 120.0));
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_drawn_arm_bends_at_the_elbow_without_tearing() {
        let (w, h) = (400u32, 320u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // the arm: a bar 16 px thick from x 100 to 300 at y 100
        for y in 92..108 {
            for x in 100..300 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
            }
        }
        let bones = arm();
        let p = pose(&bones, &[0.0, FRAC_PI_2]);
        let out = bend_picture(&rgba, (w, h), &bones, &[], &p);
        let ink = |x: u32, y: u32| out[((y * w + x) * 4 + 3) as usize] > 128;
        // the upper arm where it was, the forearm hanging down from the elbow
        assert!(ink(150, 100));
        assert!(ink(200, 170), "the forearm points down");
        assert!(!ink(280, 100), "nothing left where the forearm was");
        // no gap at the elbow: a path of ink from the upper arm down the forearm
        let column_has_ink = |y: u32| (180..225).any(|x| ink(x, y));
        assert!((100..195).all(column_has_ink), "torn at the elbow");
        // as much paint (about): the bend doesn't lose or double the arm
        let count = |v: &[u8]| v.chunks(4).filter(|p| p[3] > 128).count() as f32;
        let (a, b) = (count(&rgba), count(&out));
        assert!((b / a - 1.0).abs() < 0.15, "{a} → {b}");
    }

    #[test]
    fn keys_ease_between_poses() {
        let keys = vec![
            PoseKey {
                frame: 0,
                turns: vec![0.0, 0.0],
                ease: "linear".into(),
            },
            PoseKey {
                frame: 24,
                turns: vec![0.0, FRAC_PI_2],
                ease: "linear".into(),
            },
        ];
        assert_eq!(turns_at(&keys, 12, 2)[1], FRAC_PI_2 / 2.0);
        assert_eq!(turns_at(&keys, 30, 2)[1], FRAC_PI_2);
        assert_eq!(turns_at(&[], 3, 2), vec![0.0, 0.0]);
    }

    #[test]
    fn a_pinned_layer_turns_at_the_joint() {
        // a forearm piece on its own layer, pinned to the forearm bone
        let bones = arm();
        let p = pose(&bones, &[0.0, FRAC_PI_2]);
        let k = pin_key(&p[1], 24, "linear", (400, 320));
        // the motion as the painter applies it: q → c + d + M(q − c), M anticlockwise by
        // the key's angle
        let c = (200.0f32, 160.0f32);
        let (s, co) = k.angle.to_radians().sin_cos();
        let moved = |q: (f32, f32)| {
            let (ux, uy) = (q.0 - c.0, q.1 - c.1);
            (c.0 + k.x + ux * co + uy * s, c.1 + k.y - ux * s + uy * co)
        };
        assert!(
            near(moved((200.0, 100.0)), (200.0, 100.0)),
            "the elbow stays"
        );
        assert!(
            near(moved((300.0, 100.0)), (200.0, 200.0)),
            "the wrist swings down"
        );
    }
}

// ---- in the app ----

use super::Engine;
use super::frames::{self, Mark};
use crate::state::State;

pub const OPEN: &str = "Bones…";
pub const CLOSE: &str = "Bones: close";
/// a bone from (x0, y0) to (x1, y1): this, then "x0 y0 x1 y1"
pub const ADD: &str = "Bones: add ";
pub const UNDO_BONE: &str = "Bones: remove last";
/// the pose on the frame shown: this, then each bone's turn (radians)
pub const KEY: &str = "Bones: key ";
pub const UNKEY: &str = "Bones: unkey";
/// on ones, twos or threes: this, then 1–3
pub const STEP: &str = "Bones: step ";
/// a layer pinned to a bone (or not): this, then "layer bone" or "layer none"
pub const PIN: &str = "Bones: pin ";
pub const MAKE: &str = "Bones: make";
/// weights painted for a bone: this, then "bone x y r x y r …"
pub const PAINT: &str = "Bones: paint ";
pub const UNPAINT: &str = "Bones: unpaint";
/// a bone made springy (or not): this, then "bone stiff damp gravity" or "bone off"
pub const SPRING: &str = "Bones: spring ";
/// the springs' swings written as pose keys (and the springs taken off)
pub const BAKE: &str = "Bones: bake springs";
/// a new deformer (S23-T07): this, then "envelope", "mesh", "squash" (over the rest
/// drawing's paint) or "curve x y x y …" (its points)
pub const DEFORM_NEW: &str = "Bones: deform new ";
/// a deformer's points keyed on the frame shown: this, then "i x y x y …" (a squash:
/// "i amount angle")
pub const DEFORM_KEY: &str = "Bones: deform key ";
/// this, then the deformer's number
pub const DEFORM_UNKEY: &str = "Bones: deform unkey ";
pub const DEFORM_REMOVE: &str = "Bones: deform remove ";
/// how far a curve bends the drawing each side: this, then "i pixels"
pub const DEFORM_REACH: &str = "Bones: deform reach ";
/// the breakdown proposed keyed on the frame shown (S23-T06): this, then "favour arc"
pub const BREAKDOWN: &str = "Bones: breakdown ";
/// the root's move keyed on the frame shown (S23-T05): this, then "x y"
pub const ROOT: &str = "Bones: root ";
/// a bone named (S23-T05): this, then "bone name"
pub const NAME: &str = "Bones: name ";
/// the rig's animation saved to reuse (S23-T05): this, then its name
pub const CYCLE_SAVE: &str = "Bones: cycle save ";
/// a saved animation put on the rig from the frame shown: this, then "cycle times feet"
/// (feet 1: kept on the floor), then optionally "map" and, for each bone, the saved
/// animation's bone it follows (-1: none)
pub const CYCLE_USE: &str = "Bones: cycle use ";
/// this, then the saved animation's number
pub const CYCLE_DELETE: &str = "Bones: cycle delete ";
/// this, then "cycle name"
pub const CYCLE_NAME: &str = "Bones: cycle name ";
/// a new pose slider (S23-T04): this, then "slider" or "pad"
pub const SLIDER_NEW: &str = "Bones: slider new ";
/// this, then the slider's number
pub const SLIDER_REMOVE: &str = "Bones: slider remove ";
/// this, then "i name"
pub const SLIDER_NAME: &str = "Bones: slider name ";
/// the pose shown saved on a slider: this, then "i x y" and each bone's turn (the whole
/// pose: what's kept is how it differs from the keys and the other sliders here)
pub const SLIDER_POSE: &str = "Bones: slider pose ";
/// this, then "i x y"
pub const SLIDER_UNPOSE: &str = "Bones: slider unpose ";
/// a slider's value keyed on the frame shown: this, then "i x y"
pub const SLIDER_KEY: &str = "Bones: slider key ";
/// this, then the slider's number
pub const SLIDER_UNKEY: &str = "Bones: slider unkey ";
/// a drawing swapped in at a spot (S23-T04 follow-up): this, then "i x y layer drawing"
/// (the drawing's painter id; "none": no swap for that layer there)
pub const SLIDER_SWAP: &str = "Bones: slider swap ";
/// a shape saved on a slider: this, then "slider spot deformer dx dy dx dy …" (how far each
/// of the deformer's points moves)
pub const SLIDER_SHAPE: &str = "Bones: slider shape ";
/// the shapes at a spot taken off: this, then "slider spot"
pub const SLIDER_UNSHAPE: &str = "Bones: slider unshape ";
/// the bone that moves a slider: this, then "slider bone from to" (radians) or "slider none"
pub const SLIDER_DRIVE: &str = "Bones: slider drive ";
/// a joint's shape corrected as it bends: this, then the bone (a patch over its joint, a
/// slider the bone moves, and the Bend tab open to reshape it)
pub const FIX_JOINT: &str = "Bones: fix-joint ";
/// a bone's length keyed on the frame shown: this, then "bone length" (1: its own)
pub const STRETCH: &str = "Bones: stretch ";
/// a bone's end planted where it is from the frame shown to the cut's end: this, then the
/// bone; let go after the frame shown; moved to a spot ("bone x y")
pub const PLANT: &str = "Bones: plant ";
pub const UNPLANT: &str = "Bones: unplant ";
pub const PLANT_AT: &str = "Bones: plant-at ";
/// wind on the springy bones: this, then "angle strength gust" (degrees, 0–1, 0–1) or "off"
pub const WIND: &str = "Bones: wind ";

/// The live ghost's longer side at most (pixels): small, so it follows a drag.
const GHOST_MAX: u32 = 512;

/// A layer's rig (in [`State::rigs`], by the painter's layer id).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rig {
    pub bones: Vec<Bone>,
    /// the drawing the bones bend
    pub rest: u32,
    pub keys: Vec<PoseKey>,
    /// frames each made drawing holds
    pub step: u32,
    /// layers pinned to a bone: layer (painter id) → bone
    pub pins: std::collections::BTreeMap<u32, usize>,
    /// weights painted by hand (which bone an area follows)
    pub paint: Vec<Dab>,
    /// springy bones (S23-T03): bone → its spring
    pub springs: std::collections::BTreeMap<usize, Spring>,
    /// pose sliders and pads (S23-T04)
    pub sliders: Vec<PoseSlider>,
    /// each bone's name ("" or missing: none) (S23-T05)
    pub names: Vec<String>,
    /// the root's moves (S23-T05)
    pub root: Vec<RootKey>,
    /// deformers (S23-T07): the rest drawing bent before the bones bend it
    pub deformers: Vec<super::deform::Deformer>,
    /// bones made longer or shorter on frames
    pub stretch: Vec<StretchKey>,
    /// bones' ends held at a spot (a foot on the floor)
    pub plants: Vec<Plant>,
    /// wind on the springy bones
    pub wind: Option<Wind>,
    /// what its sliders follow when it's performed live ([`super::perform`])
    pub live: Vec<ppstudio::LiveWire>,
}

impl Rig {
    /// What poses it: the keys, the sliders and the root's moves.
    pub fn drive(&self) -> Drive<'_> {
        Drive {
            keys: &self.keys,
            sliders: &self.sliders,
            root: &self.root,
            deformers: &self.deformers,
            bones: &self.bones,
            stretch: &self.stretch,
            plants: &self.plants,
            wind: self.wind,
        }
    }

    /// The bones placed on frame `f` in the pose `turns`: moved with the root, as long as
    /// the stretch keys say.
    pub fn place(&self, turns: &[f32], f: u32) -> Vec<Placed> {
        let lengths = self.drive().lengths(f as f32, self.bones.len());
        pose_full(&self.bones, turns, &lengths, self.shift_on(f))
    }

    /// The deformers' points on frame `f` in the pose `turns`: keyed, and as the sliders'
    /// shapes move them.
    pub fn deform_on(&self, f: u32, turns: &[f32]) -> Vec<Vec<(f32, f32)>> {
        deform_in(&self.deformers, &self.sliders, f as f32, turns, &|_| None)
    }

    /// What to key so that the pose shown on frame `f` is `turns`: without what the sliders
    /// add, those a bone moves too.
    pub fn unslid(&self, f: u32, turns: &[f32]) -> Vec<f32> {
        let n = self.bones.len();
        let get = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
        let extra = self.slider_turns_on(f, None);
        let base: Vec<f32> = (0..n).map(|i| get(turns, i) - extra[i]).collect();
        // (a slider's value depends on the pose without it: found in a few goes)
        let mut out = base.clone();
        if self.sliders.iter().any(|sl| sl.driver.is_some()) {
            for _ in 0..4 {
                let now: Vec<f32> = (0..n).map(|i| out[i] + extra[i]).collect();
                let add = driven_turns(&self.sliders, &now, n);
                out = (0..n).map(|i| base[i] - add[i]).collect();
            }
        }
        out
    }

    /// The root's move on frame `f`.
    pub fn shift_on(&self, f: u32) -> (f32, f32) {
        shift_at(&self.root, f as f32)
    }

    /// Bone `i`'s name as shown.
    pub fn bone_name(&self, i: usize) -> String {
        match self.names.get(i).map(|s| s.trim()) {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => format!("Bone {}", i + 1),
        }
    }

    /// The sliders' turns added on frame `f` (but slider `skip`'s).
    pub fn slider_turns_on(&self, f: u32, skip: Option<usize>) -> Vec<f32> {
        self.drive().sliders_at(f as f32, self.bones.len(), skip)
    }

    /// Each bone's own turns on frame `f`: the keys', the springy bones swinging.
    pub fn turns_on(&self, f: u32, fps: u32) -> Vec<f32> {
        turns_with_springs(&self.bones, self.drive(), &self.springs, fps, f, f)
            .pop()
            .unwrap_or_default()
    }
}

/// A drag on the canvas: drawing a bone from a point, or turning bone i.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoneDrag {
    Draw((f32, f32)),
    Turn(usize),
    /// painting weights for the bone picked
    Paint,
    /// moving the whole rig (S23-T05): the root's move when grabbed, and where
    Move((f32, f32), (f32, f32)),
    /// a deformer's handle (S23-T07)
    Handle(usize),
    /// making bone i longer or shorter
    Stretch(usize),
}

/// What dragging a bone's end does when posing ([`BonesUi::drag_mode`]).
pub const DRAG_MODES: [&str; 4] = ["One bone", "Limb", "Chain", "Stretch"];

/// The Bones card (in [`State::bones_ui`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BonesUi {
    pub open: bool,
    /// the rigged layer (painter id)
    pub layer: u32,
    /// 0: drawing bones; 1: posing them
    pub mode: usize,
    /// a drag going on, and the pose it's making
    pub drag: Option<BoneDrag>,
    pub turns: Vec<f32>,
    /// painting weights: the bone, the brush's radius (canvas pixels), the dabs of the
    /// stroke going on
    pub bone: usize,
    pub radius: f32,
    pub dabs: Vec<(f32, f32)>,
    /// posing: the drawing bent as the bones are now, small (w, h, RGBA, what it's of)
    pub ghost: Option<(u32, u32, std::sync::Arc<Vec<u8>>, u64)>,
    /// a spring's sliders being dragged: the bone and the values so far (set when let go)
    pub spring_draft: Option<(usize, Spring)>,
    /// the pose slider picked (S23-T04)
    pub slider: usize,
    /// its value while it's dragged, or the spot poses are being made for
    pub slider_at: Option<(f32, f32)>,
    /// making the slider's poses (the bones dragged aren't keyed)
    pub slider_edit: bool,
    /// the pose being made for the slider
    pub slider_pose: Option<Vec<f32>>,
    /// the saved animation picked (S23-T05)
    pub cycle: usize,
    /// which of its bones each of the rig's follows, as picked (None: matched by name)
    pub cycle_map: Option<Vec<Option<usize>>>,
    /// how many times over it goes on (0: once)
    pub cycle_times: u32,
    /// the feet not kept on the floor
    pub cycle_feet_off: bool,
    /// the deformer picked (S23-T07), its points while a handle is dragged (or its squash
    /// as [amount, angle]), and a curve's points being placed
    pub deform: usize,
    pub deform_draft: Option<Vec<(f32, f32)>>,
    pub placing: Option<Vec<(f32, f32)>>,
    /// a curve's reach while its slider is dragged
    pub reach_draft: Option<f32>,
    /// the breakdown (S23-T06): which key it favours (None: halfway), its arc (-1 rise to
    /// 1 dip), whether the ghost shows it, and on which frame
    pub bd_favour: Option<f32>,
    pub bd_arc: f32,
    pub bd_show: bool,
    pub bd_frame: u32,
    /// what dragging a bone's end does: one of [`DRAG_MODES`]
    pub drag_mode: usize,
    /// while a bone's stretched: the lengths; while the rig's moved: where to
    pub lengths: Option<Vec<f32>>,
    pub live_shift: Option<(f32, f32)>,
    /// reshaping the drawing for a slider (Bend): which, and at what spot along it
    pub shaping: Option<(usize, f32)>,
    /// the wind's sliders while dragged: angle, strength, gusts (set when let go)
    pub wind_draft: Option<[f32; 3]>,
}

/// Every deformer's points shown on the frame shown, in the pose `turns`: the one being
/// dragged as it is; reshaping for a slider, that slider at its spot.
pub fn shown_deform(s: &State, r: &Rig, turns: &[f32]) -> Vec<Vec<(f32, f32)>> {
    let ui = &s.bones_ui;
    let shaping = ui.shaping.filter(|_| ui.mode == 5);
    let held = |si: usize| match shaping {
        Some((i, at)) if i == si => Some(at),
        // (a slider being moved: as it is)
        None if ui.mode == 4 && si == ui.slider => ui.slider_at.map(|a| a.0),
        _ => None,
    };
    let mut now = if ui.mode == 5 && shaping.is_none() {
        // (bending works on the deformers' own keys)
        super::deform::at_frame(&r.deformers, s.frame as f32)
    } else {
        deform_in(&r.deformers, &r.sliders, s.frame as f32, turns, &held)
    };
    if ui.mode == 5
        && let Some(d) = ui.deform_draft.as_ref()
        && let Some(slot) = now.get_mut(ui.deform)
        && slot.len() == d.len()
    {
        *slot = d.clone();
    }
    now
}

/// How long each bone's shown on the frame shown: one being stretched as it is.
pub fn shown_lengths(s: &State, r: &Rig) -> Vec<f32> {
    let n = r.bones.len();
    match &s.bones_ui.lengths {
        Some(l) if l.len() == n => l.clone(),
        _ if s.bones_ui.mode == 5 && s.bones_ui.shaping.is_none() => vec![1.0; n],
        _ => r.drive().lengths(s.frame as f32, n),
    }
}

/// The root's move shown on the frame shown: being dragged, a breakdown's proposed, else
/// the keys'.
pub fn shown_shift(s: &State) -> (f32, f32) {
    let Some(r) = s.rigs.get(&s.bones_ui.layer) else {
        return (0.0, 0.0);
    };
    let ui = &s.bones_ui;
    if let Some(d) = ui.live_shift {
        return d;
    }
    if ui.mode == 5 && ui.shaping.is_none() {
        return (0.0, 0.0);
    }
    if ui.mode == 1
        && ui.bd_show
        && ui.bd_frame == s.frame
        && let Some((_, sh)) = breakdown_on(r, s.frame, ui.bd_favour.unwrap_or(0.5), ui.bd_arc)
    {
        return sh;
    }
    r.shift_on(s.frame)
}

/// A pose being dragged with what's planted held (but bone `except`'s end, the one
/// dragged), the root moved by `shift`.
pub fn hold_planted(
    r: &Rig,
    f: u32,
    turns: Vec<f32>,
    lengths: &[f32],
    shift: (f32, f32),
    except: Option<usize>,
) -> Vec<f32> {
    let plants: Vec<Plant> = r
        .plants
        .iter()
        .filter(|p| Some(p.bone as usize) != except)
        .cloned()
        .collect();
    planted(&r.bones, &plants, f as f32, turns, lengths, shift)
}

/// The plant holding bone `b`'s end on frame `f`.
pub fn plant_on(r: &Rig, b: usize, f: u32) -> Option<usize> {
    r.plants
        .iter()
        .position(|p| p.bone as usize == b && (p.from..=p.to).contains(&f))
}

/// The pose shown on the frame shown: a bone being dragged, a slider's pose being made or
/// its value being dragged, else the keys and sliders (springs and all).
pub fn shown_turns(s: &State) -> Vec<f32> {
    let Some(r) = s.rigs.get(&s.bones_ui.layer) else {
        return Vec::new();
    };
    let ui = &s.bones_ui;
    let n = r.bones.len();
    if matches!(
        ui.drag,
        Some(BoneDrag::Turn(_) | BoneDrag::Move(..) | BoneDrag::Stretch(_))
    ) && ui.turns.len() == n
    {
        return ui.turns.clone();
    }
    if let (5, Some((si, at))) = (ui.mode, ui.shaping) {
        // (reshaping for a slider: in the pose it's for)
        let mut t = r.drive().at(s.frame as f32, n);
        if let Some(d) = r.sliders.get(si).and_then(|sl| sl.driver.as_ref())
            && let Some(v) = t.get_mut(d.bone as usize)
        {
            *v = d.from + (d.to - d.from) * at;
        }
        return t;
    }
    if ui.mode == 5 {
        // (bending works on the drawing at rest)
        return vec![0.0; n];
    }
    if ui.mode == 1
        && ui.bd_show
        && ui.bd_frame == s.frame
        && let Some((t, _)) = breakdown_on(r, s.frame, ui.bd_favour.unwrap_or(0.5), ui.bd_arc)
    {
        // (keys are without the sliders: they're added on top)
        let extra = r.slider_turns_on(s.frame, None);
        return t.iter().zip(&extra).map(|(a, b)| a + b).collect();
    }
    if ui.mode == 4 {
        if let Some(p) = ui.slider_pose.as_ref().filter(|p| p.len() == n) {
            return p.clone();
        }
        if let (Some(at), Some(sl)) = (ui.slider_at, r.sliders.get(ui.slider)) {
            let mut t = turns_at(&r.keys, s.frame, n);
            let others = r.slider_turns_on(s.frame, Some(ui.slider));
            let mine = slider_turns(sl, at, n);
            for k in 0..n {
                t[k] += others[k] + mine[k];
            }
            return t;
        }
    }
    r.turns_on(s.frame, s.fps)
}

/// The engine's side: the rest drawing made small for the ghost (rest, painter edits, w,
/// h, RGBA, scale).
#[derive(Default)]
pub struct BonesCache {
    small: Option<(u32, u64, u32, u32, Vec<u8>, f32)>,
}

/// A picture (straight RGBA8) made at most `max` on its longer side: each pixel the average
/// of the ones it covers (premultiplied, so see-through edges don't darken).
pub fn shrink_rgba(px: &[u8], w: u32, h: u32, max: u32) -> (Vec<u8>, u32, u32) {
    let k = w.max(h).div_ceil(max).max(1);
    if k == 1 {
        return (px.to_vec(), w, h);
    }
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    let mut out = vec![0u8; (sw * sh * 4) as usize];
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0f32; 4];
            let mut n = 0f32;
            for yy in y * k..((y + 1) * k).min(h) {
                for xx in x * k..((x + 1) * k).min(w) {
                    let i = ((yy * w + xx) * 4) as usize;
                    let a = px[i + 3] as f32;
                    acc[0] += px[i] as f32 * a;
                    acc[1] += px[i + 1] as f32 * a;
                    acc[2] += px[i + 2] as f32 * a;
                    acc[3] += a;
                    n += 1.0;
                }
            }
            let o = ((y * sw + x) * 4) as usize;
            if acc[3] > 0.0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / acc[3]).round().clamp(0.0, 255.0) as u8;
                }
            }
            out[o + 3] = (acc[3] / n.max(1.0)).round().clamp(0.0, 255.0) as u8;
        }
    }
    (out, sw, sh)
}

/// Each frame, posing: the ghost made again when the pose changed. Whether it did.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    if !s.bones_ui.open || !matches!(s.bones_ui.mode, 1 | 4 | 5) {
        if s.bones_ui.ghost.is_some() {
            s.bones_ui.ghost = None;
            return true;
        }
        return false;
    }
    let Some(r) = s.rigs.get(&s.bones_ui.layer).cloned() else {
        return false;
    };
    let n = r.bones.len();
    if n == 0 || r.rest == 0 {
        return false;
    }
    let turns = shown_turns(s);
    let edits = e.painter.edits();
    // what the ghost is of: the pose, the bones, the paint, the drawing
    let key = {
        let mut h = blake3::Hasher::new();
        for t in &turns {
            h.update(&t.to_le_bytes());
        }
        for v in shown_lengths(s, &r) {
            h.update(&v.to_le_bytes());
        }
        for v in shown_deform(s, &r, &turns).iter().flatten() {
            h.update(&v.0.to_le_bytes());
            h.update(&v.1.to_le_bytes());
        }
        for d in &r.deformers {
            for p in &d.rest {
                h.update(&p[0].to_le_bytes());
                h.update(&p[1].to_le_bytes());
            }
            h.update(&d.reach.to_le_bytes());
        }
        let sh = shown_shift(s);
        h.update(&sh.0.to_le_bytes());
        h.update(&sh.1.to_le_bytes());
        for b in &r.bones {
            for v in [b.head.0, b.head.1, b.tail.0, b.tail.1] {
                h.update(&v.to_le_bytes());
            }
        }
        h.update(&(r.paint.len() as u64).to_le_bytes());
        h.update(&r.rest.to_le_bytes());
        h.update(&edits.to_le_bytes());
        u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().unwrap_or([0; 8]))
    };
    if s.bones_ui.ghost.as_ref().is_some_and(|g| g.3 == key) {
        return false;
    }
    // the rest drawing, small (made again when it changed)
    let fresh = e
        .bones
        .small
        .as_ref()
        .is_some_and(|c| c.0 == r.rest && c.1 == edits);
    if !fresh {
        frames::load_drawings(e, &[r.rest]);
        let (w, h) = (e.painter.width(), e.painter.height());
        let rgba = e.painter.drawing_rgba(r.rest);
        let (px, sw, sh) = shrink_rgba(&rgba, w, h, GHOST_MAX);
        let k = sw as f32 / w as f32;
        e.bones.small = Some((r.rest, edits, sw, sh, px, k));
    }
    let Some((_, _, sw, sh, small, k)) = e.bones.small.as_ref() else {
        return false;
    };
    // the bones and paint at the small size
    let scale = |p: (f32, f32)| (p.0 * k, p.1 * k);
    let bones: Vec<Bone> = r
        .bones
        .iter()
        .map(|b| Bone {
            head: scale(b.head),
            tail: scale(b.tail),
            parent: b.parent,
        })
        .collect();
    let paint: Vec<Dab> = r
        .paint
        .iter()
        .map(|d| (d.0, d.1 * k, d.2 * k, d.3 * k))
        .collect();
    let moved = shown_shift(s);
    let lengths = shown_lengths(s, &r);
    let placed = pose_full(&bones, &turns, &lengths, (moved.0 * k, moved.1 * k));
    // the deformers at the small size (the one being dragged as it is)
    let now = shown_deform(s, &r, &turns);
    let ds = &r.deformers;
    let mut px = bend_picture_with(small, (*sw, *sh), &bones, &paint, &placed, &|p| {
        let q = super::deform::map_all(ds, &now, (p.0 / k, p.1 / k));
        (q.0 * k, q.1 * k)
    });
    // tinted the bones' orange, a little see-through: a ghost over the drawing
    for p in px.chunks_mut(4) {
        if p[3] > 0 {
            p[0] = 242;
            p[1] = 140;
            p[2] = 31;
            p[3] = (p[3] as f32 * 0.8) as u8;
        }
    }
    s.bones_ui.ghost = Some((*sw, *sh, std::sync::Arc::new(px), key));
    true
}

/// The actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(s);
        return true;
    }
    if name == CLOSE {
        s.bones_ui.open = false;
        return true;
    }
    let layer = s.bones_ui.layer;
    let nums =
        |rest: &str| -> Vec<f32> { rest.split(' ').filter_map(|x| x.parse().ok()).collect() };
    if let Some(rest) = name.strip_prefix(ADD) {
        let v = nums(rest);
        if let (Some(r), &[x0, y0, x1, y1]) = (s.rigs.get_mut(&layer), &v[..]) {
            // starting at a bone's tail: that bone's child
            let parent = r
                .bones
                .iter()
                .enumerate()
                .filter(|(_, b)| (b.tail.0 - x0).hypot(b.tail.1 - y0) < 14.0)
                .min_by(|a, b| {
                    let da = (a.1.tail.0 - x0).hypot(a.1.tail.1 - y0);
                    let db = (b.1.tail.0 - x0).hypot(b.1.tail.1 - y0);
                    da.total_cmp(&db)
                })
                .map(|(i, _)| i);
            let head = parent.map_or((x0, y0), |p| r.bones[p].tail);
            if (x1 - head.0).hypot(y1 - head.1) >= 4.0 && r.bones.len() < 64 {
                r.bones.push(Bone {
                    head,
                    tail: (x1, y1),
                    parent,
                });
                for k in &mut r.keys {
                    k.turns.push(0.0);
                }
                for p in r.sliders.iter_mut().flat_map(|sl| sl.poses.iter_mut()) {
                    p.turns.push(0.0);
                }
                let n = r.bones.len();
                for k in &mut r.stretch {
                    k.lengths.resize(n, 1.0);
                }
                r.names.resize(r.bones.len(), String::new());
            }
        }
    } else if name == UNDO_BONE {
        if let Some(r) = s.rigs.get_mut(&layer)
            && r.bones.pop().is_some()
        {
            let n = r.bones.len();
            for k in &mut r.keys {
                k.turns.truncate(n);
            }
            for p in r.sliders.iter_mut().flat_map(|sl| sl.poses.iter_mut()) {
                p.turns.truncate(n);
            }
            r.names.truncate(n);
            r.pins.retain(|_, b| *b < n);
            r.paint.retain(|d| d.0 < n);
            r.springs.retain(|b, _| *b < n);
            for k in &mut r.stretch {
                k.lengths.truncate(n);
            }
            r.plants.retain(|p| (p.bone as usize) < n);
            for sl in &mut r.sliders {
                sl.driver = sl.driver.filter(|d| (d.bone as usize) < n);
            }
        }
    } else if let Some(rest) = name.strip_prefix(KEY) {
        let turns = nums(rest);
        let f = s.frame;
        if let Some(r) = s.rigs.get_mut(&layer) {
            // (the pose shown has the sliders' added: the key is without them)
            let turns = r.unslid(f, &turns);
            match r.keys.iter_mut().find(|k| k.frame == f) {
                Some(k) => k.turns = turns,
                None => {
                    r.keys.push(PoseKey {
                        frame: f,
                        turns,
                        ease: "inout".into(),
                    });
                    r.keys.sort_by_key(|k| k.frame);
                }
            }
        }
    } else if let Some(rest) = name.strip_prefix(PAINT) {
        let v = nums(rest);
        if let Some(r) = s.rigs.get_mut(&layer)
            && let Some((&b, dabs)) = v.split_first()
            && (b as usize) < r.bones.len()
        {
            for d in dabs.as_chunks::<3>().0 {
                if r.paint.len() < ppstudio::RIG_PAINT_MAX && d[2] > 0.0 {
                    r.paint.push((b as usize, d[0], d[1], d[2]));
                }
            }
        }
    } else if name == UNPAINT {
        if let Some(r) = s.rigs.get_mut(&layer) {
            r.paint.clear();
        }
    } else if name == UNKEY {
        let f = s.frame;
        if let Some(r) = s.rigs.get_mut(&layer) {
            r.keys.retain(|k| k.frame != f);
            r.root.retain(|k| k.frame != f);
            r.stretch.retain(|k| k.frame != f);
        }
    } else if let Some(rest) = name.strip_prefix("Bones: deform ") {
        return deform_action(e, s, rest);
    } else if let Some(rest) = name.strip_prefix(BREAKDOWN) {
        let v = nums(rest);
        let f = s.frame;
        if let (Some(r), &[favour, arc]) = (s.rigs.get_mut(&layer), &v[..]) {
            match breakdown_on(r, f, favour, arc) {
                Some((turns, shift)) => {
                    let ease = r
                        .keys
                        .iter()
                        .rfind(|k| k.frame < f)
                        .map_or("inout".to_string(), |k| k.ease.clone());
                    r.keys.push(PoseKey {
                        frame: f,
                        turns,
                        ease,
                    });
                    r.keys.sort_by_key(|k| k.frame);
                    if shift != r.shift_on(f) || !r.root.is_empty() {
                        r.root.retain(|k| k.frame != f);
                        r.root.push(RootKey {
                            frame: f,
                            at: shift,
                        });
                        r.root.sort_by_key(|k| k.frame);
                    }
                    s.bones_ui.bd_show = false;
                }
                None => {
                    s.project.note =
                        "A breakdown goes between two keys: go to a frame between them.".into()
                }
            }
        }
    } else if let Some(rest) = name.strip_prefix(ROOT) {
        let v = nums(rest);
        let f = s.frame;
        if let (Some(r), &[x, y]) = (s.rigs.get_mut(&layer), &v[..])
            && x.is_finite()
            && y.is_finite()
        {
            r.root.retain(|k| k.frame != f);
            if r.root.len() < ppstudio::RIG_KEYS_MAX {
                r.root.push(RootKey {
                    frame: f,
                    at: (x, y),
                });
                r.root.sort_by_key(|k| k.frame);
            }
        }
    } else if let Some(rest) = name.strip_prefix(STEP) {
        if let (Some(r), Ok(n)) = (s.rigs.get_mut(&layer), rest.parse::<u32>()) {
            r.step = n.clamp(1, 3);
        }
    } else if let Some(rest) = name.strip_prefix(PIN) {
        let w: Vec<&str> = rest.split(' ').collect();
        if let (Some(r), [l, b]) = (s.rigs.get_mut(&layer), &w[..])
            && let Ok(l) = l.parse::<u32>()
        {
            match b.parse::<usize>() {
                Ok(b) if b < r.bones.len() && l != layer => {
                    r.pins.insert(l, b);
                }
                _ => {
                    r.pins.remove(&l);
                }
            }
        }
    } else if let Some(rest) = name.strip_prefix(SPRING) {
        let w: Vec<&str> = rest.split(' ').collect();
        if let Some(r) = s.rigs.get_mut(&layer)
            && let Some(Ok(b)) = w.first().map(|b| b.parse::<usize>())
            && b < r.bones.len()
        {
            let v: Vec<f32> = w[1..].iter().filter_map(|x| x.parse().ok()).collect();
            match v[..] {
                [stiff, damp, gravity] => {
                    r.springs.insert(
                        b,
                        Spring {
                            stiff: stiff.clamp(0.0, 1.0),
                            damp: damp.clamp(0.0, 1.0),
                            gravity: gravity.clamp(0.0, 1.0),
                        },
                    );
                }
                _ => {
                    r.springs.remove(&b);
                }
            }
        }
    } else if let Some(rest) = name.strip_prefix("Bones: slider ") {
        return slider_action(s, rest);
    } else if let Some(rest) = name.strip_prefix(NAME) {
        if let Some((i, nm)) = rest.split_once(' ')
            && let Ok(i) = i.parse::<usize>()
            && let Some(r) = s.rigs.get_mut(&layer)
            && i < r.bones.len()
        {
            r.names.resize(r.bones.len(), String::new());
            r.names[i] = nm.trim().chars().take(60).collect();
        }
    } else if let Some(rest) = name.strip_prefix("Bones: cycle ") {
        return cycle_action(s, rest);
    } else if let Some(rest) = name.strip_prefix(STRETCH) {
        let v = nums(rest);
        let f = s.frame;
        if let (Some(r), &[b, k]) = (s.rigs.get_mut(&layer), &v[..])
            && (b as usize) < r.bones.len()
            && k.is_finite()
        {
            let mut lengths = r.drive().lengths(f as f32, r.bones.len());
            lengths[b as usize] = k.clamp(super::limbs::STRETCH_MIN, super::limbs::STRETCH_MAX);
            let room = r.stretch.len() < ppstudio::RIG_KEYS_MAX;
            match r.stretch.iter_mut().find(|k| k.frame == f) {
                Some(k) => k.lengths = lengths,
                None if room => {
                    r.stretch.push(StretchKey {
                        frame: f,
                        lengths,
                        ease: "inout".into(),
                    });
                    r.stretch.sort_by_key(|k| k.frame);
                }
                None => {}
            }
        }
    } else if let Some(rest) = name.strip_prefix(PLANT) {
        plant(s, rest.parse().ok());
    } else if let Some(rest) = name.strip_prefix(UNPLANT) {
        let f = s.frame;
        if let (Some(r), Ok(b)) = (s.rigs.get_mut(&layer), rest.parse::<usize>())
            && let Some(i) = plant_on(r, b, f)
        {
            // (let go after this frame; on its first frame, gone)
            if r.plants[i].from == f {
                r.plants.remove(i);
            } else {
                r.plants[i].to = f;
            }
        }
    } else if let Some(rest) = name.strip_prefix(PLANT_AT) {
        let v = nums(rest);
        let f = s.frame;
        if let (Some(r), &[b, x, y]) = (s.rigs.get_mut(&layer), &v[..])
            && x.is_finite()
            && y.is_finite()
            && let Some(i) = plant_on(r, b as usize, f)
        {
            r.plants[i].at = [x, y];
        }
    } else if let Some(rest) = name.strip_prefix(WIND) {
        let v = nums(rest);
        let last = s.frames.saturating_sub(1);
        if let Some(r) = s.rigs.get_mut(&layer) {
            r.wind = match v[..] {
                [angle, strength, gust] if v.iter().all(|x| x.is_finite()) => Some(Wind {
                    angle: angle.rem_euclid(360.0),
                    strength: strength.clamp(0.0, 1.0),
                    gust: gust.clamp(0.0, 1.0),
                    last,
                }),
                _ => None,
            };
        }
    } else if let Some(rest) = name.strip_prefix(FIX_JOINT) {
        fix_joint(s, rest.parse().ok());
    } else if name == BAKE {
        bake(s);
    } else if name == MAKE {
        make(e, s);
    } else {
        return false;
    }
    true
}

/// Bone `b`'s end planted where it's shown, from the frame shown to the cut's end (or to
/// where it's planted again).
fn plant(s: &mut State, b: Option<usize>) {
    let f = s.frame;
    let last = s.frames.saturating_sub(1).max(f);
    let turns = shown_turns(s);
    let Some(r) = s.rigs.get_mut(&s.bones_ui.layer) else {
        return;
    };
    let Some(b) = b.filter(|b| *b < r.bones.len()) else {
        return;
    };
    if r.springs.contains_key(&b) {
        s.project.note = "A springy bone swings on its own: it can't be planted.".into();
        return;
    }
    if plant_on(r, b, f).is_some() || r.plants.len() >= ppstudio::PLANTS_MAX {
        return;
    }
    let at = tail(&r.bones[b], &r.place(&turns, f)[b]);
    let to = r
        .plants
        .iter()
        .filter(|p| p.bone as usize == b && p.from > f)
        .map(|p| p.from - 1)
        .min()
        .unwrap_or(last);
    r.plants.push(Plant {
        bone: b as u32,
        from: f,
        to,
        at: [at.0, at.1],
    });
    r.plants.sort_by_key(|p| (p.from, p.bone));
}

/// Bone `b`'s joint, bent on the frame shown, made ready to reshape: a mesh over the joint,
/// a slider that bone moves (nothing at rest, full as it's bent now), and the Bend tab open
/// on it. A joint made ready before is opened again.
fn fix_joint(s: &mut State, b: Option<usize>) {
    let turns = shown_turns(s);
    let Some(r) = s.rigs.get_mut(&s.bones_ui.layer) else {
        return;
    };
    let Some(b) = b.filter(|b| *b < r.bones.len()) else {
        return;
    };
    let turn = turns.get(b).copied().unwrap_or(0.0);
    if turn.abs() < 0.15 {
        s.project.note = "Bend that joint first: its shape is corrected as it's bent.".into();
        return;
    }
    let there = r.sliders.iter().position(|sl| {
        sl.driver
            .is_some_and(|d| d.bone as usize == b && (d.to - d.from) * turn > 0.0)
    });
    let (si, at) = match there {
        Some(i) => {
            let d = r.sliders[i].driver.unwrap_or_default();
            // (the spot it's bent to; right by a spot already there: that one)
            (i, super::limbs::driven_value(&d, &turns).max(0.1))
        }
        None => {
            if r.sliders.len() >= ppstudio::RIG_SLIDERS_MAX {
                s.project.note = "A rig can have 32 sliders.".into();
                return;
            }
            r.sliders.push(PoseSlider {
                name: format!("{} bent", r.bone_name(b)),
                driver: Some(SliderDriver {
                    bone: b as u32,
                    from: 0.0,
                    to: turn,
                }),
                ..PoseSlider::default()
            });
            (r.sliders.len() - 1, 1.0)
        }
    };
    let di = match r.sliders[si].shapes.first() {
        Some(h) => h.deformer as usize,
        None => {
            if r.deformers.len() >= ppstudio::DEFORMERS_MAX {
                s.project.note = "A rig can have 16 deformers.".into();
                return;
            }
            let len = |b: &Bone| (b.tail.0 - b.head.0).hypot(b.tail.1 - b.head.1);
            let bone = &r.bones[b];
            let near = bone.parent.map_or(len(bone), |p| len(&r.bones[p]));
            let half = (len(bone).min(near) * 0.6).max(12.0);
            r.deformers.push(super::deform::over_joint(bone.head, half));
            r.deformers.len() - 1
        }
    };
    let ui = &mut s.bones_ui;
    ui.mode = 5;
    ui.slider = si;
    ui.deform = di;
    ui.deform_draft = None;
    ui.placing = None;
    ui.shaping = Some((si, at));
}

/// The pose sliders' actions (S23-T04), `rest` after "Bones: slider ".
fn slider_action(s: &mut State, rest: &str) -> bool {
    let layer = s.bones_ui.layer;
    let f = s.frame;
    let Some(r) = s.rigs.get_mut(&layer) else {
        return true;
    };
    let n = r.bones.len();
    let (word, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let nums: Vec<f32> = args.split(' ').filter_map(|x| x.parse().ok()).collect();
    let pick = nums
        .first()
        .map(|i| *i as usize)
        .filter(|i| *i < r.sliders.len());
    // a point on the slider: a pad's on its grid
    let spot = |sl: &PoseSlider, x: f32, y: f32| -> [f32; 2] {
        if sl.pad {
            let (i, j) = pad_cell((x, y));
            [i as f32 - 1.0, j as f32 - 1.0]
        } else {
            [x.clamp(0.0, 1.0), 0.0]
        }
    };
    let same = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.04 && (a[1] - b[1]).abs() < 0.04;
    match word {
        "new" => {
            if r.sliders.len() < ppstudio::RIG_SLIDERS_MAX {
                let pad = args.trim() == "pad";
                let kind = if pad { "Pad" } else { "Slider" };
                let k = r.sliders.iter().filter(|x| x.pad == pad).count() + 1;
                r.sliders.push(PoseSlider {
                    name: format!("{kind} {k}"),
                    pad,
                    ..PoseSlider::default()
                });
                s.bones_ui.slider = r.sliders.len() - 1;
                s.bones_ui.slider_at = None;
                s.bones_ui.slider_pose = None;
            }
        }
        "remove" => {
            if let Some(i) = pick {
                r.sliders.remove(i);
                r.live.retain(|w| w.slider as usize != i);
                for w in &mut r.live {
                    w.slider -= u32::from(w.slider as usize > i);
                }
                s.bones_ui.slider = s.bones_ui.slider.min(r.sliders.len().saturating_sub(1));
                s.bones_ui.shaping = None;
                s.bones_ui.slider_at = None;
                s.bones_ui.slider_pose = None;
            }
        }
        "name" => {
            if let Some((i, name)) = args.split_once(' ')
                && let Ok(i) = i.parse::<usize>()
                && let Some(sl) = r.sliders.get_mut(i)
            {
                let name: String = name.trim().chars().take(60).collect();
                if !name.is_empty() {
                    sl.name = name;
                }
            }
        }
        "pose" => {
            if let (Some(i), [_, x, y, turns @ ..]) = (pick, &nums[..]) {
                // what this slider adds here: the pose less the keys and the other sliders
                let mut base = turns_at(&r.keys, f, n);
                for (k, v) in r.slider_turns_on(f, Some(i)).into_iter().enumerate() {
                    base[k] += v;
                }
                let add: Vec<f32> = (0..n)
                    .map(|k| turns.get(k).copied().unwrap_or(base[k]) - base[k])
                    .collect();
                let sl = &mut r.sliders[i];
                let at = spot(sl, *x, *y);
                sl.poses.retain(|p| !same(p.at, at));
                if sl.poses.len() < ppstudio::SLIDER_POSES_MAX {
                    sl.poses.push(SliderPose { at, turns: add });
                    sl.poses.sort_by(|a, b| {
                        (a.at[1], a.at[0])
                            .partial_cmp(&(b.at[1], b.at[0]))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                }
                s.bones_ui.slider_pose = None;
            }
        }
        "unpose" => {
            if let (Some(i), [_, x, y]) = (pick, &nums[..]) {
                let sl = &mut r.sliders[i];
                let at = spot(sl, *x, *y);
                sl.poses.retain(|p| !same(p.at, at));
                s.bones_ui.slider_pose = None;
            }
        }
        "key" => {
            if let (Some(i), [_, x, y]) = (pick, &nums[..]) {
                let sl = &mut r.sliders[i];
                let at = if sl.pad {
                    [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)]
                } else {
                    [x.clamp(0.0, 1.0), 0.0]
                };
                if let Some(k) = sl.keys.iter_mut().find(|k| k.frame == f) {
                    k.at = at;
                } else if sl.keys.len() < ppstudio::RIG_KEYS_MAX {
                    sl.keys.push(SliderKey {
                        frame: f,
                        at,
                        ease: "inout".into(),
                    });
                    sl.keys.sort_by_key(|k| k.frame);
                }
            }
        }
        "unkey" => {
            if let Some(i) = pick {
                r.sliders[i].keys.retain(|k| k.frame != f);
            }
        }
        "shape" => {
            if let (Some(i), [_, x, di, moves @ ..]) = (pick, &nums[..])
                && !r.sliders[i].pad
                && let Some(d) = r.deformers.get(*di as usize)
            {
                let want = if d.kind == "squash" { 1 } else { d.rest.len() };
                let moves: Vec<[f32; 2]> = moves
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .filter(|m| m.iter().all(|v| v.is_finite()))
                    .collect();
                let sl = &mut r.sliders[i];
                let at = x.clamp(0.0, 1.0);
                if moves.len() == want {
                    sl.shapes
                        .retain(|h| !((h.at - at).abs() < 0.04 && h.deformer == *di as u32));
                    if sl.shapes.len() < ppstudio::SLIDER_SHAPES_MAX {
                        sl.shapes.push(SliderShape {
                            at,
                            deformer: *di as u32,
                            moves,
                        });
                        sl.shapes.sort_by(|a, b| a.at.total_cmp(&b.at));
                    }
                }
            }
            s.bones_ui.deform_draft = None;
        }
        "unshape" => {
            if let (Some(i), [_, x]) = (pick, &nums[..]) {
                r.sliders[i].shapes.retain(|h| (h.at - x).abs() >= 0.04);
            }
        }
        "drive" => {
            if let Some(i) = pick.filter(|i| !r.sliders[*i].pad) {
                r.sliders[i].driver = match nums[..] {
                    [_, b, from, to]
                        if (b as usize) < n
                            && from.is_finite()
                            && to.is_finite()
                            && (to - from).abs() > 0.02 =>
                    {
                        Some(SliderDriver {
                            bone: b as u32,
                            from,
                            to,
                        })
                    }
                    _ => None,
                };
            }
        }
        "swap" => {
            let w: Vec<&str> = args.split(' ').collect();
            if let (Some(i), [_, _, _, layer, d]) = (pick, &w[..])
                && let (Some(x), Some(y)) = (nums.get(1), nums.get(2))
                && let Ok(layer) = layer.parse::<u32>()
            {
                let sl = &mut r.sliders[i];
                let at = spot(sl, *x, *y);
                sl.swaps.retain(|s| !(same(s.at, at) && s.layer == layer));
                if let Ok(d) = d.parse::<u32>()
                    && d != 0
                    && sl.swaps.len() < ppstudio::SLIDER_SWAPS_MAX
                {
                    sl.swaps.push(SliderSwap {
                        at,
                        layer,
                        drawing: format!("D{d}"),
                    });
                }
            }
        }
        _ => return false,
    }
    true
}

/// Opens the card on the active layer (a new rig on the drawing shown, if it has none).
pub fn open(s: &mut State) {
    let Some(t) = s.sheet.tracks.get(s.active_layer).filter(|t| t.kind == 'C') else {
        s.project.note = "Bones go on a cel layer's drawing: pick one on the timeline.".into();
        return;
    };
    let layer = t.layer;
    let d = t.drawing_at(s.frame);
    if d == 0 && !s.rigs.contains_key(&layer) {
        s.project.note = "Draw something on this frame first: the bones bend that drawing.".into();
        return;
    }
    s.rigs.entry(layer).or_insert_with(|| Rig {
        rest: d,
        step: 2,
        ..Rig::default()
    });
    s.bones_ui = BonesUi {
        open: true,
        layer,
        drag_mode: s.bones_ui.drag_mode,
        ..BonesUi::default()
    };
}

/// The springs' swings written as pose keys, one on each frame made (on ones, twos or
/// threes), from the first key until they've settled, and the springs taken off: now
/// they're keys, any frame can be tweaked by hand.
pub fn bake(s: &mut State) {
    let layer = s.bones_ui.layer;
    let Some(r) = s.rigs.get(&layer).cloned() else {
        return;
    };
    if r.springs.is_empty() {
        s.project.note = "No springy bones to bake: make a bone springy first.".into();
        return;
    }
    let Some((a, _)) = r.drive().span().filter(|(a, b)| b > a) else {
        s.project.note = "Pose the bones on two frames or more first (a key on each).".into();
        return;
    };
    let b = last_frame(&r.bones, r.drive(), &r.springs, s.fps).unwrap_or(a);
    let mut all = turns_with_springs(&r.bones, r.drive(), &r.springs, s.fps, a, b);
    // (the keys are without the sliders: they're added on top)
    for (i, t) in all.iter_mut().enumerate() {
        *t = r.unslid(a + i as u32, t);
    }
    let step = r.step.max(1);
    let mut keys: Vec<PoseKey> = Vec::new();
    let mut f = a;
    while f <= b && keys.len() < ppstudio::RIG_KEYS_MAX {
        keys.push(PoseKey {
            frame: f,
            turns: all[(f - a) as usize].clone(),
            ease: "linear".into(),
        });
        f += step;
    }
    // (the last frame always a key: where it settled)
    if keys.last().is_some_and(|k| k.frame != b) && keys.len() < ppstudio::RIG_KEYS_MAX {
        keys.push(PoseKey {
            frame: b,
            turns: all[(b - a) as usize].clone(),
            ease: "linear".into(),
        });
    }
    // (keys after the stretch baked stay as they were)
    keys.extend(r.keys.iter().filter(|k| k.frame > b).cloned());
    let n = keys.len();
    if let Some(r) = s.rigs.get_mut(&layer) {
        r.keys = keys;
        r.springs.clear();
    }
    s.project.note = format!(
        "Baked the springs into {n} keys, frames {} to {}: tweak any of them by posing.",
        a + 1,
        b + 1
    );
}

/// Draws every frame from the first key to the last as the rest drawing bent, on the
/// rigged layer, and the pinned layers' motion keys: one undo step.
pub fn make(e: &mut Engine, s: &mut State) {
    let layer = s.bones_ui.layer;
    let Some(r) = s.rigs.get(&layer).cloned() else {
        return;
    };
    let Some((a, _)) = r.drive().span() else {
        s.project.note = "Pose the bones on two frames or more first (a key on each).".into();
        return;
    };
    let Some(li) = s.sheet.tracks.iter().position(|t| t.layer == layer) else {
        return;
    };
    frames::catch_up(e, s);
    frames::load_drawings(e, &[r.rest]);
    let (w, h) = (e.painter.width(), e.painter.height());
    let rest = e.painter.drawing_rgba(r.rest);
    // (springs: on until they've settled)
    let b = last_frame(&r.bones, r.drive(), &r.springs, s.fps).unwrap_or(a);
    let step = r.step.max(1);
    let all = turns_with_springs(&r.bones, r.drive(), &r.springs, s.fps, a, b);
    let turns_of = |f: u32| all[(f - a) as usize].clone();
    let mut made: Vec<(u32, u32)> = Vec::new();
    let mut f = a;
    while f <= b {
        let placed = r.place(&turns_of(f), f);
        let now = r.deform_on(f, &turns_of(f));
        let px = bend_picture_with(&rest, (w, h), &r.bones, &r.paint, &placed, &|p| {
            super::deform::map_all(&r.deformers, &now, p)
        });
        let d = e.painter.new_drawing();
        e.painter.put_drawing(d, &px);
        e.frames.mark_changed(d);
        made.push((f, d));
        f += step;
    }
    let t = &mut s.sheet.tracks[li];
    let mut spelt = t.spell(b + 1);
    for (i, &(f, d)) in made.iter().enumerate() {
        let end = made.get(i + 1).map_or(b + 1, |x| x.0);
        for k in f..end {
            spelt[k as usize] = (d, Mark::None);
        }
    }
    t.unspell(&spelt);
    // drawings the sliders swap in (S23-T04 follow-up): each made frame's, on its layer
    let mut by_layer: std::collections::BTreeMap<u32, Vec<(usize, u32)>> = Default::default();
    for (i, &(f, _)) in made.iter().enumerate() {
        for (layer, d) in slider_swaps_in(&r, f, &turns_of(f)) {
            by_layer.entry(layer).or_default().push((i, d));
        }
    }
    for (layer, swaps) in by_layer {
        let Some(t) = s
            .sheet
            .tracks
            .iter_mut()
            .find(|t| t.layer == layer && t.kind == 'C')
        else {
            continue;
        };
        let mut spelt = t.spell(b + 1);
        for (i, d) in swaps {
            let end = made.get(i + 1).map_or(b + 1, |x| x.0);
            for k in made[i].0..end {
                spelt[k as usize] = (d, Mark::None);
            }
            e.frames.mark_changed(d);
        }
        t.unspell(&spelt);
    }
    // pinned layers follow their bones: a motion key on each made frame
    for (pl, bone) in &r.pins {
        let keys: Vec<ppstudio::MotionKey> = made
            .iter()
            .map(|(f, _)| {
                let placed = r.place(&turns_of(*f), *f);
                pin_key(&placed[*bone], *f, "linear", (w, h))
            })
            .collect();
        s.motion.insert(*pl, keys);
    }
    frames::sync(e, s);
    s.project.note = format!(
        "Made {} drawing{} from frame {} to {}.",
        made.len(),
        if made.len() == 1 { "" } else { "s" },
        a + 1,
        b + 1
    );
}

#[cfg(test)]
mod app_tests {
    use super::*;
    use crate::state::Action;
    use std::f32::consts::FRAC_PI_2;
    use std::time::Instant;

    #[test]
    fn an_arm_bends_over_24_frames_and_a_pinned_piece_follows() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let layer = s.sheet.tracks[li].layer;
        // the arm drawn on the layer's first drawing
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 92..108 {
            for x in 100..300 {
                let i = (y * 400 + x) * 4;
                px[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
            }
        }
        crate::shell::engine::frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        act(&mut e, &mut s, OPEN.into());
        assert!(s.bones_ui.open);
        act(&mut e, &mut s, format!("{ADD}100 100 200 100"));
        // starting at the first bone's end: its child
        act(&mut e, &mut s, format!("{ADD}202 101 300 100"));
        let r = &s.rigs[&layer];
        assert_eq!(r.bones.len(), 2);
        assert_eq!(r.bones[1].parent, Some(0));
        assert_eq!(r.bones[1].head, (200.0, 100.0));
        // keys: at rest on frame 1, the elbow bent on frame 24
        s.frame = 0;
        act(&mut e, &mut s, format!("{KEY}0 0"));
        s.frame = 23;
        act(&mut e, &mut s, format!("{KEY}0 {FRAC_PI_2}"));
        act(&mut e, &mut s, format!("{STEP}1"));
        // another layer, pinned to the forearm
        let other = s
            .sheet
            .tracks
            .iter()
            .enumerate()
            .find(|(i, t)| *i != li && t.kind == 'C')
            .map(|(_, t)| t.layer)
            .unwrap();
        act(&mut e, &mut s, format!("{PIN}{other} 1"));
        let before = s.sheet.tracks[li].drawing_at(23);
        act(&mut e, &mut s, MAKE.into());
        // 24 drawings, one a frame, the last one the arm bent
        let t = &s.sheet.tracks[li];
        let ds: Vec<u32> = (0..24).map(|f| t.drawing_at(f)).collect();
        let mut uniq = ds.clone();
        uniq.dedup();
        assert_eq!(uniq.len(), 24, "{ds:?}");
        crate::shell::engine::frames::load_drawings(&mut e, &[ds[23]]);
        let last = e.painter.drawing_rgba(ds[23]);
        let ink = |x: usize, y: usize| last[(y * 400 + x) * 4 + 3] > 128;
        assert!(ink(150, 100) && ink(200, 170) && !ink(280, 100));
        // halfway, the forearm halfway down
        crate::shell::engine::frames::load_drawings(&mut e, &[ds[12]]);
        let mid = e.painter.drawing_rgba(ds[12]);
        let mink = |x: usize, y: usize| mid[(y * 400 + x) * 4 + 3] > 128;
        assert!(!mink(290, 100), "not at rest halfway");
        // the pinned layer: a motion key on every frame, the last turning a quarter
        let keys = &s.motion[&other];
        assert_eq!(keys.len(), 24);
        assert!((keys[23].angle + 90.0).abs() < 0.01, "{}", keys[23].angle);
        // one undo takes the frames back
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sheet.tracks[li].drawing_at(23), before);
    }

    /// An arm drawn on the first cel layer and rigged with two bones, on ones.
    fn rigged_arm() -> (Engine, State, u32) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.fps = 24;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let layer = s.sheet.tracks[li].layer;
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 85..115 {
            for x in 100..300 {
                let i = (y * 400 + x) * 4;
                px[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
            }
        }
        crate::shell::engine::frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        for a in [
            OPEN.to_string(),
            format!("{ADD}100 100 200 100"),
            format!("{ADD}200 100 300 100"),
            format!("{STEP}1"),
        ] {
            go(&mut e, &mut s, a);
        }
        s.bones_ui.mode = 1;
        (e, s, layer)
    }

    fn go(e: &mut Engine, s: &mut State, n: String) {
        assert!(e.apply(s, &Action::Other(n)));
        e.tick(s, Instant::now());
    }

    /// The made drawing on frame `f`: whether there's paint at a point.
    fn ink(e: &mut Engine, s: &State, f: u32) -> impl Fn(usize, usize) -> bool + use<> {
        let d = s.sheet.tracks[s.active_layer].drawing_at(f);
        crate::shell::engine::frames::load_drawings(e, &[d]);
        let px = e.painter.drawing_rgba(d);
        move |x, y| px[(y * 400 + x) * 4 + 3] > 128
    }

    #[test]
    fn a_joint_corrected_once_is_right_whenever_it_bends() {
        let (mut e, mut s, layer) = rigged_arm();
        go(&mut e, &mut s, format!("{KEY}0 0"));
        // straight: nothing to correct yet
        go(&mut e, &mut s, format!("{FIX_JOINT}1"));
        assert!(s.rigs[&layer].sliders.is_empty() && !s.project.note.is_empty());
        s.frame = 12;
        go(&mut e, &mut s, format!("{KEY}0 {FRAC_PI_2}"));
        let keys = s.rigs[&layer].keys.clone();
        go(&mut e, &mut s, format!("{FIX_JOINT}1"));
        let r = s.rigs[&layer].clone();
        assert_eq!((s.bones_ui.mode, s.bones_ui.shaping), (5, Some((0, 1.0))));
        let d = r.sliders[0].driver.unwrap();
        assert!(d.bone == 1 && (d.to - FRAC_PI_2).abs() < 1e-4);
        assert!(r.deformers[0].fixed_edge && r.deformers[0].rest.len() == 25);
        // the middle point pushed out towards the elbow's corner
        let mut moves = vec!["0 0".to_string(); 25];
        for k in [6, 7, 8, 12, 13] {
            moves[k] = "14 -14".into();
        }
        go(
            &mut e,
            &mut s,
            format!("{SLIDER_SHAPE}0 1 0 {}", moves.join(" ")),
        );
        let r = s.rigs[&layer].clone();
        assert_eq!(r.keys, keys, "the pose's keys aren't touched");
        // nothing at rest, half on the way, all of it bent
        let moved = |f: u32| {
            let t = r.turns_on(f, 24);
            r.deform_on(f, &t)[0][12].0 - r.deformers[0].rest[12][0]
        };
        assert_eq!(moved(0), 0.0);
        assert!((moved(6) - 7.0).abs() < 0.1 && (moved(12) - 14.0).abs() < 0.01);
        // made without it and with it: the drawing's changed only where it bends
        s.bones_ui.mode = 1;
        s.bones_ui.shaping = None;
        go(&mut e, &mut s, MAKE.into());
        let count = |e: &mut Engine, s: &State, f: u32| {
            let i = ink(e, s, f);
            (0..320)
                .flat_map(|y| (0..400).map(move |x| (x, y)))
                .filter(|(x, y)| i(*x, *y))
                .count()
        };
        let (flat, bent) = (count(&mut e, &s, 0), count(&mut e, &s, 12));
        go(&mut e, &mut s, format!("{SLIDER_UNSHAPE}0 1"));
        go(&mut e, &mut s, MAKE.into());
        assert_eq!(count(&mut e, &s, 0), flat);
        assert!(count(&mut e, &s, 12) + 40 < bent, "more elbow than before");
        // the slider follows the bone: posing again keys just the pose
        s.frame = 6;
        go(&mut e, &mut s, format!("{KEY}0.2 0.7"));
        assert!((s.rigs[&layer].turns_on(6, 24)[1] - 0.7).abs() < 1e-4);
    }

    #[test]
    fn a_slider_a_bone_moves_turns_others_and_keys_stay_true() {
        let (mut e, mut s, layer) = rigged_arm();
        go(&mut e, &mut s, format!("{KEY}0 0"));
        go(&mut e, &mut s, format!("{SLIDER_NEW}slider"));
        go(&mut e, &mut s, format!("{SLIDER_POSE}0 1 0 0.4 0"));
        // the forearm's bend lifts the upper arm
        go(&mut e, &mut s, format!("{SLIDER_DRIVE}0 1 0 1"));
        s.frame = 10;
        go(&mut e, &mut s, format!("{KEY}0.5 0.5"));
        let r = &s.rigs[&layer];
        // shown as it was posed; keyed without what the slider adds (half of 0.4)
        let t = r.turns_on(10, 24);
        assert!(
            (t[0] - 0.5).abs() < 1e-3 && (t[1] - 0.5).abs() < 1e-3,
            "{t:?}"
        );
        assert!((r.keys[1].turns[0] - 0.3).abs() < 1e-3);
        // a bone that isn't there is turned away, and "none" frees it
        go(&mut e, &mut s, format!("{SLIDER_DRIVE}0 7 0 1"));
        assert!(s.rigs[&layer].sliders[0].driver.is_none());
    }

    #[test]
    fn a_stretch_is_keyed_made_and_taken_off() {
        let (mut e, mut s, layer) = rigged_arm();
        go(&mut e, &mut s, format!("{KEY}0 0"));
        go(&mut e, &mut s, format!("{STRETCH}1 1"));
        s.frame = 8;
        go(&mut e, &mut s, format!("{STRETCH}1 0.5"));
        assert_eq!(s.rigs[&layer].drive().lengths(4.0, 2), vec![1.0, 0.75]);
        go(&mut e, &mut s, MAKE.into());
        let (a, b) = (ink(&mut e, &s, 0), ink(&mut e, &s, 8));
        assert!(a(290, 100) && !b(290, 100) && b(240, 100), "half as long");
        assert!(!a(230, 122) && b(235, 122), "and fatter");
        go(&mut e, &mut s, UNKEY.into());
        assert_eq!(s.rigs[&layer].stretch.len(), 1);
        // wild values are held to what a bone can do
        go(&mut e, &mut s, format!("{STRETCH}1 900"));
        assert_eq!(s.rigs[&layer].stretch[1].lengths[1], 4.0);
    }

    #[test]
    fn a_planted_end_holds_over_the_made_frames_and_undoes() {
        let (mut e, mut s, layer) = rigged_arm();
        go(&mut e, &mut s, format!("{KEY}0.3 0.6"));
        go(&mut e, &mut s, format!("{PLANT}1"));
        let r = s.rigs[&layer].clone();
        let at = r.plants[0].at;
        assert_eq!((r.plants[0].from, r.plants[0].to), (0, s.frames - 1));
        // twice is once
        go(&mut e, &mut s, format!("{PLANT}1"));
        assert_eq!(s.rigs[&layer].plants.len(), 1);
        s.frame = 10;
        go(&mut e, &mut s, format!("{ROOT}15 -20"));
        for f in 0..=10 {
            let r = &s.rigs[&layer];
            let p = r.place(&r.turns_on(f, 24), f);
            let q = tail(&r.bones[1], &p[1]);
            assert!((q.0 - at[0]).hypot(q.1 - at[1]) < 0.6, "frame {f}: {q:?}");
        }
        go(
            &mut e,
            &mut s,
            format!("{PLANT_AT}1 {} {}", at[0] - 10.0, at[1]),
        );
        assert_eq!(s.rigs[&layer].plants[0].at[0], at[0] - 10.0);
        go(&mut e, &mut s, format!("{UNPLANT}1"));
        assert_eq!(s.rigs[&layer].plants[0].to, 10);
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.rigs[&layer].plants[0].to, s.frames - 1);
    }

    #[test]
    fn wind_sways_a_springy_bone_with_nothing_keyed() {
        let (mut e, mut s, layer) = rigged_arm();
        go(&mut e, &mut s, format!("{SPRING}1 0.4 0.2 0"));
        assert!(s.rigs[&layer].drive().span().is_none());
        go(&mut e, &mut s, format!("{WIND}90 0.4 0.8"));
        let r = s.rigs[&layer].clone();
        let last = r.wind.unwrap().last;
        assert_eq!(last, s.frames - 1);
        let t = turns_with_springs(&r.bones, r.drive(), &r.springs, 24, 0, last);
        let v: Vec<f32> = t.iter().map(|t| t[1]).collect();
        // blown down the screen from the first frame, and swaying
        assert!(v[0] > 0.05, "already blowing: {}", v[0]);
        let (lo, hi) = v
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        assert!(hi - lo > 0.05, "{lo} to {hi}");
        assert!(t.iter().all(|t| t[0] == 0.0), "only the springy bone");
        // the same each time it's made, whichever frame it's asked from
        let again = turns_with_springs(&r.bones, r.drive(), &r.springs, 24, 20, 20);
        assert!((again[0][1] - v[20]).abs() < 1e-4);
        go(&mut e, &mut s, MAKE.into());
        assert_ne!(s.sheet.tracks[s.active_layer].drawing_at(last), 0);
        go(&mut e, &mut s, format!("{WIND}off"));
        assert!(s.rigs[&layer].wind.is_none());
    }

    #[test]
    fn a_springy_ponytail_is_made_and_baked_into_keys_to_tweak() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.fps = 24;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let layer = s.sheet.tracks[li].layer;
        // a head and a ponytail
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 120..200 {
            for x in 190..210 {
                let i = (y * 400 + x) * 4;
                px[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
            }
        }
        for k in 0..60 {
            let (x, y) = (200 + k * 2 / 3, 120 + k);
            for dx in 0..6 {
                let i = ((y * 400 + x + dx) * 4) as usize;
                px[i..i + 4].copy_from_slice(&[200, 120, 40, 255]);
            }
        }
        crate::shell::engine::frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        act(&mut e, &mut s, OPEN.into());
        act(&mut e, &mut s, format!("{ADD}200 200 200 120"));
        act(&mut e, &mut s, format!("{ADD}200 120 240 180"));
        assert_eq!(s.rigs[&layer].bones[1].parent, Some(0));
        s.frame = 0;
        act(&mut e, &mut s, format!("{KEY}0 0"));
        s.frame = 12;
        act(&mut e, &mut s, format!("{KEY}0.6 0"));
        act(&mut e, &mut s, format!("{STEP}1"));
        act(&mut e, &mut s, format!("{SPRING}1 0.4 0.3 0"));
        assert_eq!(s.rigs[&layer].springs.len(), 1);
        // a bone that isn't there, or values outside 0 to 1, aren't taken as they are
        act(&mut e, &mut s, format!("{SPRING}5 0.4 0.3 0"));
        act(&mut e, &mut s, format!("{SPRING}1 3 -1 0.5"));
        let sp = s.rigs[&layer].springs[&1];
        assert_eq!((sp.stiff, sp.damp, sp.gravity), (1.0, 0.0, 0.5));
        act(&mut e, &mut s, format!("{SPRING}1 0.4 0.3 0"));
        // Make the frames: on past the last key until the ponytail settles
        act(&mut e, &mut s, MAKE.into());
        let r = s.rigs[&layer].clone();
        let end = last_frame(&r.bones, r.drive(), &r.springs, 24).unwrap();
        assert!(end > 12);
        let t = &s.sheet.tracks[li];
        assert_ne!(t.drawing_at(end), 0, "made up to frame {}", end + 1);
        assert_ne!(t.drawing_at(end), t.drawing_at(12));
        assert!(s.frames > end, "the cut grew to {}", s.frames);
        // bake: a key on every frame, the springs gone, the same swing
        let before = turns_with_springs(&r.bones, r.drive(), &r.springs, 24, 0, end);
        act(&mut e, &mut s, BAKE.into());
        let r2 = s.rigs[&layer].clone();
        assert!(r2.springs.is_empty());
        assert_eq!(r2.keys.len() as u32, end + 1);
        for f in 0..=end {
            let now = turns_at(&r2.keys, f, 2);
            assert!((now[1] - before[f as usize][1]).abs() < 1e-5, "frame {f}");
        }
        // tweak one: pose frame 8 by hand
        s.frame = 8;
        act(&mut e, &mut s, format!("{KEY}{} 0.3", before[8][0]));
        assert!((turns_at(&s.rigs[&layer].keys, 8, 2)[1] - 0.3).abs() < 1e-6);
        // undo takes the tweak back, then the bake
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert!((turns_at(&s.rigs[&layer].keys, 8, 2)[1] - before[8][1]).abs() < 1e-5);
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.rigs[&layer].springs.len(), 1);
        assert_eq!(s.rigs[&layer].keys.len(), 2);
    }

    /// A face: a neck (0), the head on it (1), two mouth corners on the head (2, 3).
    fn face(s: &mut State, e: &mut Engine) -> u32 {
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 60..260 {
            for x in 150..250 {
                let i = (y * 400 + x) * 4;
                px[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
            }
        }
        crate::shell::engine::frames::load_drawings(e, &[d]);
        e.painter.put_drawing(d, &px);
        let layer = s.sheet.tracks[li].layer;
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        act(e, s, OPEN.into());
        act(e, s, format!("{ADD}200 260 200 180"));
        act(e, s, format!("{ADD}200 180 200 100"));
        act(e, s, format!("{ADD}200 100 170 130"));
        act(e, s, format!("{ADD}200 100 230 130"));
        let r = &s.rigs[&layer];
        assert_eq!(r.bones.len(), 4);
        assert_eq!(r.bones[2].parent, Some(1));
        layer
    }

    #[test]
    fn a_smile_slider_and_a_head_turn_pad_drive_a_face_over_the_body_keys() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.fps = 24;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let layer = face(&mut s, &mut e);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        // the body's own keys: a lean over the shot
        s.frame = 0;
        act(&mut e, &mut s, format!("{KEY}0 0 0 0"));
        s.frame = 23;
        act(&mut e, &mut s, format!("{KEY}0.3 0 0 0"));
        let body_keys = s.rigs[&layer].keys.clone();
        s.bones_ui.mode = 4;
        // a smile slider: the mouth corners up, saved at its far end (frame 24: posed over
        // the lean, which is taken off)
        act(&mut e, &mut s, format!("{SLIDER_NEW}slider"));
        act(&mut e, &mut s, format!("{SLIDER_NAME}0 Smile"));
        act(&mut e, &mut s, format!("{SLIDER_POSE}0 1 0 0.3 0 0.5 -0.5"));
        // a head-turn pad: right and up saved, the corner between them never posed
        act(&mut e, &mut s, format!("{SLIDER_NEW}pad"));
        act(&mut e, &mut s, format!("{SLIDER_POSE}1 1 0 0.3 0.4 0 0"));
        act(&mut e, &mut s, format!("{SLIDER_POSE}1 0 -1 0.3 -0.3 0 0"));
        let r = s.rigs[&layer].clone();
        assert_eq!(r.sliders[0].name, "Smile");
        assert_eq!(r.sliders[0].poses[0].turns, vec![0.0, 0.0, 0.5, -0.5]);
        assert!(r.sliders[1].pad && r.sliders[1].poses.len() == 2);
        // saving poses changed no keys
        assert_eq!(r.keys, body_keys);
        // keyed over the shot: no smile, then a full one; the head from the middle to
        // up-right
        s.frame = 0;
        act(&mut e, &mut s, format!("{SLIDER_KEY}0 0 0"));
        act(&mut e, &mut s, format!("{SLIDER_KEY}1 0 0"));
        s.frame = 12;
        act(&mut e, &mut s, format!("{SLIDER_KEY}0 1 0"));
        s.frame = 23;
        act(&mut e, &mut s, format!("{SLIDER_KEY}1 1 -1"));
        let r = s.rigs[&layer].clone();
        assert_eq!(r.keys, body_keys, "the body's keys are never touched");
        let at = |f: u32| r.turns_on(f, 24);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        // frame 1: the keys alone
        assert_eq!(at(0), vec![0.0; 4]);
        // halfway to the smile (eased in and out: half at the middle)
        assert!(near(at(6)[2], 0.25) && near(at(6)[3], -0.25), "{:?}", at(6));
        // frame 24: the lean, the full smile, the head up-right (right + up: 0.4 − 0.3)
        let end = at(23);
        assert!(near(end[0], 0.3), "{end:?}");
        assert!(near(end[1], 0.1), "{end:?}");
        assert!(near(end[2], 0.5) && near(end[3], -0.5), "{end:?}");
        // the pose drawn: the head's tip is up and right of the keys' alone
        let keyed = pose(&r.bones, &turns_at(&r.keys, 23, 4));
        let full = pose(&r.bones, &end);
        assert_ne!(tail(&r.bones[2], &keyed[2]), tail(&r.bones[2], &full[2]));
        // a bone posed by hand on a frame with sliders: the key is without them
        s.frame = 12;
        s.bones_ui.mode = 1;
        let shown = s.rigs[&layer].turns_on(12, 24);
        let mut v = shown.clone();
        v[0] += 0.1;
        act(
            &mut e,
            &mut s,
            format!("{KEY}{} {} {} {}", v[0], v[1], v[2], v[3]),
        );
        let r = s.rigs[&layer].clone();
        let k = r.keys.iter().find(|k| k.frame == 12).unwrap();
        assert!(
            near(k.turns[2], 0.0),
            "no smile baked into the key: {:?}",
            k.turns
        );
        assert!(near(r.turns_on(12, 24)[0], v[0]));
        // Make the frames covers the slider keys too
        act(&mut e, &mut s, UNKEY.into());
        act(&mut e, &mut s, format!("{STEP}1"));
        let li = s.active_layer;
        act(&mut e, &mut s, MAKE.into());
        let t = &s.sheet.tracks[li];
        let mut ds: Vec<u32> = (0..24).map(|f| t.drawing_at(f)).collect();
        ds.dedup();
        assert_eq!(ds.len(), 24);
        // undo, unkey, unpose, remove
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        s.frame = 23;
        act(&mut e, &mut s, format!("{SLIDER_UNKEY}1"));
        assert_eq!(s.rigs[&layer].sliders[1].keys.len(), 1);
        act(&mut e, &mut s, format!("{SLIDER_UNPOSE}1 1 0"));
        assert_eq!(s.rigs[&layer].sliders[1].poses.len(), 1);
        act(&mut e, &mut s, format!("{SLIDER_REMOVE}0"));
        assert_eq!(s.rigs[&layer].sliders.len(), 1);
        assert!(s.rigs[&layer].sliders[0].pad);
        // a bone added: the poses get a turn for it; the last removed: back again
        act(&mut e, &mut s, format!("{ADD}200 260 260 300"));
        assert_eq!(s.rigs[&layer].sliders[0].poses[0].turns.len(), 5);
        act(&mut e, &mut s, UNDO_BONE.into());
        assert_eq!(s.rigs[&layer].sliders[0].poses[0].turns.len(), 4);
    }

    /// Legs: a pelvis (its tail the hip), each leg a thigh and a shin from the hip.
    fn legs(hip: (f32, f32), top: f32, thigh: f32, shin: f32, spread: f32) -> Vec<Bone> {
        let knee = |d: f32| (hip.0 + d * spread, hip.1 + thigh);
        let foot = |d: f32| (hip.0 + d * spread, hip.1 + thigh + shin);
        vec![
            Bone {
                head: (hip.0, top),
                tail: hip,
                parent: None,
            },
            Bone {
                head: hip,
                tail: knee(-1.0),
                parent: Some(0),
            },
            Bone {
                head: knee(-1.0),
                tail: foot(-1.0),
                parent: Some(1),
            },
            Bone {
                head: hip,
                tail: knee(1.0),
                parent: Some(0),
            },
            Bone {
                head: knee(1.0),
                tail: foot(1.0),
                parent: Some(3),
            },
        ]
    }

    #[test]
    fn a_walk_made_on_one_character_walks_another_with_its_feet_on_the_floor() {
        use std::f32::consts::TAU;
        // a tall character, straight legs: its walk on ones, 16 frames a step pair, the
        // hip bobbing so a foot is always on the floor, travelling 3 px a frame
        let tall = legs((200.0, 200.0), 150.0, 60.0, 60.0, 0.0);
        let floor_a = 320.0;
        let walk = |f: u32| -> Vec<f32> {
            let p = (f as f32 / 16.0) * TAU;
            let swing = 0.45 * p.sin();
            vec![
                0.0,
                swing,
                0.6 * (-p.sin()).max(0.0),
                -swing,
                0.6 * p.sin().max(0.0),
            ]
        };
        let mut a = Rig {
            bones: tall.clone(),
            names: ["pelvis", "thigh L", "shin L", "thigh R", "shin R"]
                .map(String::from)
                .to_vec(),
            step: 1,
            ..Rig::default()
        };
        for f in 0..=16u32 {
            let t = walk(f);
            let low = lowest(&tall, &pose(&tall, &t));
            a.keys.push(PoseKey {
                frame: f,
                turns: t,
                ease: "linear".into(),
            });
            a.root.push(RootKey {
                frame: f,
                at: (3.0 * f as f32, floor_a - low),
            });
        }
        // (its own feet: on the floor every frame)
        for f in 0..=16 {
            let p = pose_at(&tall, &a.turns_on(f, 24), a.shift_on(f));
            assert!((lowest(&tall, &p) - floor_a).abs() < 0.01);
        }
        let c = cycle_of(&a, 24, "Walk").unwrap();
        assert_eq!(c.frames.len(), 17);
        assert_eq!(c.bones[1].name, "thigh L");
        // a short character, legs apart, its bones in another order (right leg first)
        let mut short = legs((500.0, 130.0), 100.0, 30.0, 30.0, 12.0);
        short.swap(1, 3);
        short.swap(2, 4);
        short[2].parent = Some(1);
        short[4].parent = Some(3);
        let floor_b = 190.0;
        let mut b = Rig {
            bones: short.clone(),
            names: ["Pelvis", "thigh R", "shin R", "thigh L", "shin L"]
                .map(String::from)
                .to_vec(),
            step: 1,
            ..Rig::default()
        };
        assert!((lowest(&short, &pose(&short, &[0.0; 5])) - floor_b).abs() < 0.01);
        // matched by name, whatever the order
        let map = auto_map(&c, &b);
        assert_eq!(map, vec![Some(0), Some(3), Some(4), Some(1), Some(2)]);
        use_cycle(&mut b, &c, 4, 2, &map, true);
        // two steps on from frame 5: keys on every frame 5–37
        assert_eq!(b.keys.first().unwrap().frame, 4);
        assert_eq!(b.keys.last().unwrap().frame, 36);
        let k = rig_height(&short) / rig_height(&tall);
        for f in 4..=36u32 {
            let src = walk((f - 4) % 16);
            let t = b.turns_on(f, 24);
            // the same leg turns the same
            assert!((t[3] - src[1]).abs() < 1e-5 && (t[1] - src[3]).abs() < 1e-5);
            // its feet on its own floor: never through it, always touching
            let p = pose_at(&short, &t, b.shift_on(f));
            let low = lowest(&short, &p);
            assert!((low - floor_b).abs() < 0.05, "frame {f}: feet at {low}");
        }
        // it walked twice as far as one step, made to its size
        let went = b.shift_on(36).0 - b.shift_on(4).0;
        assert!((went - 2.0 * 48.0 * k).abs() < 0.05, "{went}");
        // without keeping the feet on the floor, the shorter legs apart go through it
        let mut loose = Rig {
            bones: short.clone(),
            names: b.names.clone(),
            step: 1,
            ..Rig::default()
        };
        use_cycle(&mut loose, &c, 4, 1, &map, false);
        let worst = (4..=20u32)
            .map(|f| {
                let p = pose_at(&short, &loose.turns_on(f, 24), loose.shift_on(f));
                (lowest(&short, &p) - floor_b).abs()
            })
            .fold(0.0f32, f32::max);
        assert!(worst > 1.0, "feet off the floor by {worst}");
        // on twos: keys every other frame, and the last
        let mut twos = Rig {
            bones: short.clone(),
            step: 2,
            ..Rig::default()
        };
        use_cycle(&mut twos, &c, 0, 1, &map, true);
        let frames: Vec<u32> = twos.keys.iter().map(|k| k.frame).collect();
        assert_eq!(frames, (0..=16).step_by(2).collect::<Vec<u32>>());
    }

    #[test]
    fn unnamed_bones_match_by_place() {
        let c = ppstudio::RigCycle {
            name: "c".into(),
            bones: legs((0.0, 50.0), 0.0, 20.0, 20.0, 0.0)
                .iter()
                .map(|b| ppstudio::RigBone {
                    head: [b.head.0, b.head.1],
                    tail: [b.tail.0, b.tail.1],
                    parent: b.parent.map(|p| p as u32),
                    spring: None,
                    name: String::new(),
                })
                .collect(),
            frames: vec![],
        };
        let mut r = Rig {
            bones: legs((0.0, 80.0), 0.0, 40.0, 40.0, 5.0),
            ..Rig::default()
        };
        assert_eq!(
            auto_map(&c, &r),
            vec![Some(0), Some(1), Some(2), Some(3), Some(4)]
        );
        // a rig with more bones: the extra one follows nothing
        r.bones.push(Bone {
            head: (0.0, 0.0),
            tail: (0.0, -20.0),
            parent: Some(0),
        });
        assert_eq!(auto_map(&c, &r)[5], None);
    }

    #[test]
    fn a_head_turns_breakdown_dips_on_an_arc_in_two_clicks_and_the_coach_is_happy() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.fps = 24;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let layer = s.sheet.tracks[li].layer;
        // a head (a disc) on a neck
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 0..320i32 {
            for x in 0..400i32 {
                let inside = (x - 80).pow(2) + (y - 130).pow(2) < 22 * 22
                    || ((76..84).contains(&x) && (150..200).contains(&y));
                if inside {
                    let i = ((y * 400 + x) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
                }
            }
        }
        crate::shell::engine::frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        act(&mut e, &mut s, OPEN.into());
        act(&mut e, &mut s, format!("{ADD}80 200 80 150"));
        act(&mut e, &mut s, format!("{ADD}80 150 80 108"));
        act(&mut e, &mut s, format!("{STEP}2"));
        // the turn: the head across the screen, turning a little as it goes
        s.frame = 0;
        act(&mut e, &mut s, format!("{KEY}0 0"));
        act(&mut e, &mut s, format!("{ROOT}0 0"));
        s.frame = 16;
        act(&mut e, &mut s, format!("{KEY}0 0.3"));
        act(&mut e, &mut s, format!("{ROOT}220 0"));
        s.sheet.loop_range = Some((0, 16));
        let coach = |e: &mut Engine, s: &mut State| {
            act(e, s, MAKE.into());
            act(e, s, crate::shell::engine::coach::RUN.into());
            s.coach
                .report
                .clone()
                .unwrap_or_else(|| panic!("a report: {}", s.coach.error))
        };
        let before = coach(&mut e, &mut s);
        assert!(
            before.notes.iter().any(|n| n.title.contains("straight")),
            "a straight in-between is flagged: {:#?}",
            before.notes
        );
        // two clicks on the middle frame: Dip, then Key the breakdown here
        s.frame = 8;
        s.bones_ui.mode = 1;
        act(&mut e, &mut s, format!("{BREAKDOWN}0.5 0.5"));
        let r = s.rigs[&layer].clone();
        assert_eq!(r.keys.len(), 3);
        assert_eq!(r.keys[1].frame, 8);
        // it dips: the root halfway across and lower
        let mid = r.shift_on(8);
        assert!((mid.0 - 110.0).abs() < 1.0, "{mid:?}");
        assert!(mid.1 > 20.0, "dips: {mid:?}");
        // the frames either side are on a smooth curve, not a corner
        let (a, b, c) = (r.shift_on(6), r.shift_on(8), r.shift_on(10));
        assert!(
            a.1 > 10.0 && c.1 > 10.0 && a.1 < b.1 && c.1 < b.1,
            "{a:?} {b:?} {c:?}"
        );
        let after = coach(&mut e, &mut s);
        assert!(
            !after
                .notes
                .iter()
                .any(|n| n.kind == critique::motion::Kind::Arc),
            "on an arc now: {:#?}",
            after.notes
        );
    }

    #[test]
    fn a_breakdown_favours_a_key_and_bends_the_parent_joint() {
        // an arm swinging at the shoulder (the upper arm still, the forearm turning)
        let bones = super::tests::arm_pub();
        let a: Vec<f32> = vec![0.0, 0.0];
        let b: Vec<f32> = vec![0.0, 1.2];
        // no arc: straight between, as the favour says
        let (t, sh) = breakdown(&bones, (&a, (0.0, 0.0)), (&b, (0.0, 0.0)), 0.25, 0.0);
        assert!((t[1] - 0.3).abs() < 1e-6 && sh == (0.0, 0.0));
        // a dip: the forearm (moving most) carried down by its parent, the upper arm
        let (t, sh) = breakdown(&bones, (&a, (0.0, 0.0)), (&b, (0.0, 0.0)), 0.5, 1.0);
        assert_eq!(sh, (0.0, 0.0));
        assert!(t[0].abs() > 0.01, "the shoulder turns: {t:?}");
        let straight = pose(&bones, &[0.0, 0.6]);
        let dipped = pose(&bones, &t);
        assert!(tail(&bones[1], &dipped[1]).1 > tail(&bones[1], &straight[1]).1 + 5.0);
        // a rise goes the other way
        let (t2, _) = breakdown(&bones, (&a, (0.0, 0.0)), (&b, (0.0, 0.0)), 0.5, -1.0);
        assert!(t2[0] * t[0] < 0.0);
        // the arcs shown: one path per moving joint, through the breakdown
        let mut r = Rig {
            bones: bones.clone(),
            keys: vec![
                PoseKey {
                    frame: 0,
                    turns: a.clone(),
                    ease: "linear".into(),
                },
                PoseKey {
                    frame: 10,
                    turns: b.clone(),
                    ease: "linear".into(),
                },
            ],
            ..Rig::default()
        };
        let paths = joint_arcs(&r, 5, 0.5, 1.0, 8);
        // (the elbow moves too: the shoulder turns for the dip)
        assert_eq!(paths.len(), 2);
        let (turns, _) = breakdown_on(&r, 5, 0.5, 1.0).unwrap();
        let m = tail(&bones[1], &pose(&bones, &turns)[1]);
        assert!((paths[1][4].0 - m.0).abs() < 0.01 && (paths[1][4].1 - m.1).abs() < 0.01);
        // with no arc, the elbow stays put: one path
        assert_eq!(joint_arcs(&r, 5, 0.5, 0.0, 8).len(), 1);
        // on a key: no breakdown
        assert!(breakdown_on(&r, 10, 0.5, 1.0).is_none());
        r.keys.clear();
        assert!(joint_arcs(&r, 5, 0.5, 1.0, 8).is_empty());
    }

    #[test]
    fn a_rubber_hose_arm_bends_with_one_curve_and_a_ball_squashes_keeping_its_area() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.fps = 24;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let layer = s.sheet.tracks[li].layer;
        let d = s.sheet.tracks[li].drawing_at(0);
        // the arm: a bar 16 px thick from x 100 to 300 at y 100
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 92..108 {
            for x in 100..300 {
                let i = (y * 400 + x) * 4;
                px[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
            }
        }
        crate::shell::engine::frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        act(&mut e, &mut s, OPEN.into());
        s.bones_ui.mode = 5;
        // one curve along it, no bones at all
        act(
            &mut e,
            &mut s,
            format!("{DEFORM_NEW}curve 100 100 200 100 300 100"),
        );
        act(&mut e, &mut s, format!("{DEFORM_REACH}0 20"));
        assert_eq!(s.rigs[&layer].deformers.len(), 1);
        s.frame = 0;
        act(
            &mut e,
            &mut s,
            format!("{DEFORM_KEY}0 100 100 200 100 300 100"),
        );
        s.frame = 23;
        // bent down in a smooth hook
        act(
            &mut e,
            &mut s,
            format!("{DEFORM_KEY}0 100 100 190 130 170 220"),
        );
        act(&mut e, &mut s, format!("{STEP}1"));
        act(&mut e, &mut s, MAKE.into());
        let t = &s.sheet.tracks[li];
        let last = t.drawing_at(23);
        let first = t.drawing_at(0);
        assert_ne!(last, first);
        crate::shell::engine::frames::load_drawings(&mut e, &[last, first]);
        let out = e.painter.drawing_rgba(last);
        let ink = |x: f32, y: f32| {
            let (x, y) = (x.round() as usize, y.round() as usize);
            x < 400 && y < 320 && out[(y * 400 + x) * 4 + 3] > 128
        };
        // ink all along the bent line (smooth, no tears), none where the hand was
        let bent = crate::shell::engine::deform::spline(
            &[(100.0, 100.0), (190.0, 130.0), (170.0, 220.0)],
            20,
        );
        for q in bent.iter().take(bent.len() - 2) {
            assert!(ink(q.0, q.1), "a gap at {q:?}");
        }
        assert!(!ink(290.0, 100.0), "the hand moved away");
        // as much paint, about: bending keeps the arm's thickness
        let count = |v: &[u8]| v.chunks(4).filter(|p| p[3] > 128).count() as f32;
        let (a, b) = (count(&px), count(&out));
        assert!((b / a - 1.0).abs() < 0.15, "{a} → {b}");
        // frame 1 is as drawn
        assert!((count(&e.painter.drawing_rgba(first)) / a - 1.0).abs() < 0.02);
    }

    #[test]
    fn a_bouncing_ball_squashes_and_stretches_keeping_its_area() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.fps = 24;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let layer = s.sheet.tracks[li].layer;
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut ball = vec![0u8; 400 * 320 * 4];
        for y in 0..320i32 {
            for x in 0..400i32 {
                if (x - 200).pow(2) + (y - 150).pow(2) < 30 * 30 {
                    let i = ((y * 400 + x) * 4) as usize;
                    ball[i..i + 4].copy_from_slice(&[200, 60, 40, 255]);
                }
            }
        }
        crate::shell::engine::frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &ball);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        let count = |v: &[u8]| v.chunks(4).filter(|p| p[3] > 128).count() as f32;
        act(&mut e, &mut s, OPEN.into());
        act(&mut e, &mut s, format!("{STEP}1"));
        s.bones_ui.mode = 5;
        act(&mut e, &mut s, format!("{DEFORM_NEW}squash"));
        let sq = s.rigs[&layer].deformers[0].clone();
        assert_eq!(sq.kind, "squash");
        assert!(
            (sq.rest[0][1] - 180.0).abs() < 1.5,
            "the bottom: {:?}",
            sq.rest
        );
        for (f, amount) in [(0u32, 0.0f32), (6, 0.5), (12, -0.4), (18, 0.0)] {
            s.frame = f;
            act(&mut e, &mut s, format!("{DEFORM_KEY}0 {amount} 90"));
        }
        act(&mut e, &mut s, MAKE.into());
        let area = count(&ball);
        let t = &s.sheet.tracks[li];
        let ds: Vec<u32> = (0..=18).map(|f| t.drawing_at(f)).collect();
        crate::shell::engine::frames::load_drawings(&mut e, &ds);
        for (f, d) in ds.iter().enumerate() {
            let a2 = count(&e.painter.drawing_rgba(*d));
            assert!(
                (a2 / area - 1.0).abs() < 0.04,
                "frame {}: {a2} vs {area}",
                f + 1
            );
        }
        // stretched on frame 7: taller than wide; squashed on 13: wider than tall, on the floor
        let size = |d: u32| {
            let v = e.painter.drawing_rgba(d);
            let (mut x0, mut y0, mut x1, mut y1) = (400, 320, 0, 0);
            for y in 0..320 {
                for x in 0..400 {
                    if v[(y * 400 + x) * 4 + 3] > 128 {
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                    }
                }
            }
            (x1 - x0, y1 - y0, y1)
        };
        let (w6, h6, _) = size(ds[6]);
        let (w12, h12, bottom) = size(ds[12]);
        assert!(h6 > w6 + 20, "stretched: {w6} × {h6}");
        assert!(w12 > h12 + 20, "squashed: {w12} × {h12}");
        assert!((bottom as i32 - 179).abs() <= 2, "on the floor: {bottom}");
    }

    #[test]
    fn a_smile_slider_swaps_the_mouth_drawing_too() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.fps = 24;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let layer = face(&mut s, &mut e);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        // a mouth layer with two mouths in a library set
        let mi = s
            .sheet
            .tracks
            .iter()
            .position(|t| t.kind == 'C' && t.layer != layer)
            .unwrap();
        let mouth = s.sheet.tracks[mi].layer;
        let (flat, smile) = (e.painter.new_drawing(), e.painter.new_drawing());
        s.library.push(crate::shell::engine::library::LibSet {
            name: "Mouths".into(),
            layer: mouth,
            items: vec![("flat".into(), flat), ("smile".into(), smile)],
        });
        s.frame = 0;
        act(&mut e, &mut s, format!("{KEY}0 0 0 0"));
        s.frame = 23;
        act(&mut e, &mut s, format!("{KEY}0.3 0 0 0"));
        s.bones_ui.mode = 4;
        act(&mut e, &mut s, format!("{SLIDER_NEW}slider"));
        act(&mut e, &mut s, format!("{SLIDER_POSE}0 1 0 0.3 0 0.5 -0.5"));
        // the flat mouth at 0 %, the smile at 100 %
        act(&mut e, &mut s, format!("{SLIDER_SWAP}0 0 0 {mouth} {flat}"));
        act(
            &mut e,
            &mut s,
            format!("{SLIDER_SWAP}0 1 0 {mouth} {smile}"),
        );
        assert_eq!(s.rigs[&layer].sliders[0].swaps.len(), 2);
        s.frame = 0;
        act(&mut e, &mut s, format!("{SLIDER_KEY}0 0 0"));
        s.frame = 12;
        act(&mut e, &mut s, format!("{SLIDER_KEY}0 1 0"));
        act(&mut e, &mut s, format!("{STEP}1"));
        act(&mut e, &mut s, MAKE.into());
        let t = s.sheet.tracks.iter().find(|t| t.layer == mouth).unwrap();
        // the nearest spot's mouth on each frame: flat while under halfway, then the smile
        assert_eq!(t.drawing_at(0), flat);
        assert_eq!(t.drawing_at(4), flat);
        assert_eq!(t.drawing_at(8), smile);
        assert_eq!(t.drawing_at(23), smile);
        // the rule alone
        let r = s.rigs[&layer].clone();
        assert_eq!(slider_swaps_at(&r, 0), vec![(mouth, flat)]);
        assert_eq!(slider_swaps_at(&r, 20), vec![(mouth, smile)]);
        // "none" takes a swap off; undo brings it back
        act(&mut e, &mut s, format!("{SLIDER_SWAP}0 1 0 {mouth} none"));
        assert_eq!(s.rigs[&layer].sliders[0].swaps.len(), 1);
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.rigs[&layer].sliders[0].swaps.len(), 2);
    }

    #[test]
    fn a_saved_animation_goes_to_a_file_and_into_another_project() {
        let c = ppstudio::RigCycle {
            name: "Walk".into(),
            bones: vec![ppstudio::RigBone {
                head: [0.0, 0.0],
                tail: [0.0, 40.0],
                parent: None,
                spring: None,
                name: "leg".into(),
            }],
            frames: vec![
                ppstudio::CycleFrame {
                    turns: vec![0.0],
                    shift: [0.0, 0.0],
                },
                ppstudio::CycleFrame {
                    turns: vec![0.4],
                    shift: [3.0, -1.0],
                },
            ],
        };
        let dir = std::env::temp_dir().join(format!("krmove-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("walk.krmove");
        write_move(&c, &p).unwrap();
        assert_eq!(read_move(&p).unwrap(), c);
        // another project: added, a second copy numbered
        let mut s = State::demo();
        assert!(add_cycle(&mut s, read_move(&p).unwrap()).contains("Walk"));
        add_cycle(&mut s, read_move(&p).unwrap());
        assert_eq!(s.cycles.len(), 2);
        assert_eq!(s.cycles[1].name, "Walk (2)");
        // not an animation, or a broken one: refused
        std::fs::write(dir.join("junk.krmove"), "{\"hello\": 1}").unwrap();
        assert!(read_move(&dir.join("junk.krmove")).is_err());
        let mut bad = c.clone();
        bad.frames[1].turns = vec![f32::NAN];
        let mut f = serde_json::to_value(MoveFile {
            krayumi: "animation".into(),
            version: 1,
            animation: c.clone(),
        })
        .unwrap();
        f["animation"]["bones"][0]["parent"] = serde_json::json!(5);
        std::fs::write(dir.join("bad.krmove"), f.to_string()).unwrap();
        assert!(read_move(&dir.join("bad.krmove")).is_err());
        assert!(!cycle_ok(&bad));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sliders_and_pads_blend_their_poses() {
        let sl = PoseSlider {
            name: "s".into(),
            pad: false,
            poses: vec![SliderPose {
                at: [1.0, 0.0],
                turns: vec![1.0],
            }],
            keys: vec![],
            ..PoseSlider::default()
        };
        // nothing at 0, all at 1, straight between, held past the ends
        assert_eq!(slider_turns(&sl, (0.0, 0.0), 1), vec![0.0]);
        assert_eq!(slider_turns(&sl, (0.25, 0.0), 1), vec![0.25]);
        assert_eq!(slider_turns(&sl, (2.0, 0.0), 1), vec![1.0]);
        // a pose in the middle too: a curve through it
        let mut two = sl.clone();
        two.poses.push(SliderPose {
            at: [0.5, 0.0],
            turns: vec![-1.0],
        });
        assert_eq!(slider_turns(&two, (0.5, 0.0), 1), vec![-1.0]);
        assert_eq!(slider_turns(&two, (0.75, 0.0), 1), vec![0.0]);
        // a pad: left 1, down 10; the corner down-left is both; halfway in, the four round it blended
        let pad = PoseSlider {
            name: "p".into(),
            pad: true,
            poses: vec![
                SliderPose {
                    at: [-1.0, 0.0],
                    turns: vec![1.0],
                },
                SliderPose {
                    at: [0.0, 1.0],
                    turns: vec![10.0],
                },
            ],
            keys: vec![],
            ..PoseSlider::default()
        };
        assert_eq!(slider_turns(&pad, (0.0, 0.0), 1), vec![0.0]);
        assert_eq!(slider_turns(&pad, (-1.0, 1.0), 1), vec![11.0]);
        assert_eq!(slider_turns(&pad, (-0.5, 0.5), 1), vec![5.5]);
        // the right side never posed: as the middle
        assert_eq!(slider_turns(&pad, (1.0, 0.0), 1), vec![0.0]);
        // its value between keys, eased
        let mut keyed = pad.clone();
        keyed.keys = vec![
            SliderKey {
                frame: 0,
                at: [0.0, 0.0],
                ease: "linear".into(),
            },
            SliderKey {
                frame: 10,
                at: [-1.0, 1.0],
                ease: "linear".into(),
            },
        ];
        assert_eq!(slider_value(&keyed, 5.0), (-0.5, 0.5));
        assert_eq!(slider_value(&keyed, 50.0), (-1.0, 1.0));
    }

    #[test]
    fn painted_weights_hold_a_spot_to_the_bone_painted() {
        let bones = super::tests::arm_pub();
        let p = pose(&bones, &[0.0, FRAC_PI_2]);
        // a point on the forearm near the elbow bends with it…
        let q = (215.0, 100.0);
        let moved = bend(&bones, &[], &p, q);
        assert!((moved.0 - q.0).hypot(moved.1 - q.1) > 5.0);
        // …painted to the upper arm, it stays
        let paint = vec![(0usize, 215.0, 100.0, 20.0)];
        assert!((bend(&bones, &paint, &p, q).0 - q.0).abs() < 0.01);
        let w = weights(&bones, &paint, q);
        assert!((w[0] - 1.0).abs() < 1e-5 && w.iter().sum::<f32>() > 0.999);
        // and the paint fades out at its edge
        let edge = weights(&bones, &paint, (234.0, 100.0));
        assert!(edge[1] > 0.5, "{edge:?}");
    }

    #[test]
    fn posing_shows_a_ghost_that_follows_the_pose() {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 92..108 {
            for x in 100..300 {
                let i = (y * 400 + x) * 4;
                px[i..i + 4].copy_from_slice(&[30, 30, 30, 255]);
            }
        }
        crate::shell::engine::frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        act(&mut e, &mut s, OPEN.into());
        act(&mut e, &mut s, format!("{ADD}100 100 200 100"));
        act(&mut e, &mut s, format!("{ADD}200 100 300 100"));
        // drawing bones: no ghost
        assert!(s.bones_ui.ghost.is_none());
        s.bones_ui.mode = 1;
        act(&mut e, &mut s, format!("{KEY}0 0"));
        let rest = s.bones_ui.ghost.clone().expect("a ghost when posing");
        assert!(rest.0 <= GHOST_MAX && rest.1 <= GHOST_MAX);
        act(&mut e, &mut s, format!("{KEY}0 {FRAC_PI_2}"));
        let bent = s.bones_ui.ghost.clone().unwrap();
        assert_ne!(rest.3, bent.3);
        // the ghost's forearm hangs down: ink below the elbow (scaled to the ghost's size)
        let k = bent.0 as f32 / 400.0;
        let at = |x: f32, y: f32| {
            bent.2[(((y * k) as u32 * bent.0 + (x * k) as u32) * 4 + 3) as usize] > 0
        };
        assert!(at(200.0, 170.0) && !at(280.0, 100.0));
        // painted weights: the paint action adds them, and Remove the last bone keeps them in range
        act(&mut e, &mut s, format!("{PAINT}1 250 100 20 260 100 20"));
        let layer = s.bones_ui.layer;
        assert_eq!(s.rigs[&layer].paint.len(), 2);
        act(&mut e, &mut s, UNDO_BONE.into());
        assert!(s.rigs[&layer].paint.is_empty());
    }
}

// ---- an animation reused on another character (S23-T05) ----

/// The bones of a saved animation, as the app has them.
pub fn cycle_bones(c: &ppstudio::RigCycle) -> Vec<Bone> {
    c.bones
        .iter()
        .map(|b| Bone {
            head: (b.head[0], b.head[1]),
            tail: (b.tail[0], b.tail[1]),
            parent: b.parent.map(|p| p as usize),
        })
        .collect()
}

/// A rig's size: how tall its bones are at rest (at least a pixel).
pub fn rig_height(bones: &[Bone]) -> f32 {
    let ys = bones.iter().flat_map(|b| [b.head.1, b.tail.1]);
    let (lo, hi) = ys.fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
    if lo > hi { 1.0 } else { (hi - lo).max(1.0) }
}

/// The lowest point of the bones posed (the most down the screen): where its feet are.
pub fn lowest(bones: &[Bone], placed: &[Placed]) -> f32 {
    bones
        .iter()
        .zip(placed)
        .flat_map(|(b, p)| [p.head.1, tail(b, p).1])
        .fold(f32::MIN, f32::max)
}

/// Which of a saved animation's bones each of a rig's bones follows: the one of the same
/// name; else, unnamed, the one in the same place (same number, its parent following
/// this one's parent).
pub fn auto_map(c: &ppstudio::RigCycle, r: &Rig) -> Vec<Option<usize>> {
    let norm = |s: &str| s.trim().to_lowercase();
    let mut used = vec![false; c.bones.len()];
    let mut map: Vec<Option<usize>> = vec![None; r.bones.len()];
    for (i, m) in map.iter_mut().enumerate() {
        let name = norm(r.names.get(i).map_or("", |s| s.as_str()));
        if name.is_empty() {
            continue;
        }
        if let Some(j) = c
            .bones
            .iter()
            .position(|b| !b.name.trim().is_empty() && norm(&b.name) == name)
            && !used[j]
        {
            *m = Some(j);
            used[j] = true;
        }
    }
    for i in 0..map.len() {
        if map[i].is_some() || i >= c.bones.len() || used[i] {
            continue;
        }
        let named = !r.names.get(i).is_none_or(|n| n.trim().is_empty());
        if named && !c.bones[i].name.trim().is_empty() {
            // (both named, the names differ: not the same bone)
            continue;
        }
        let parent_ok = match (r.bones[i].parent, c.bones[i].parent) {
            (None, None) => true,
            (Some(p), Some(q)) => map.get(p).copied().flatten() == Some(q as usize),
            _ => false,
        };
        if parent_ok {
            map[i] = Some(i);
            used[i] = true;
        }
    }
    map
}

/// A saved animation on a rig's bones, frame by frame: each bone's own turn (the bone it
/// follows), the root's move made to the rig's size, and, with `feet`, the root moved up
/// or down so the feet touch the floor as the saved animation's did (the floor where the
/// rig's lowest point is at rest).
pub fn retarget(
    c: &ppstudio::RigCycle,
    bones: &[Bone],
    map: &[Option<usize>],
    feet: bool,
) -> Vec<(Vec<f32>, (f32, f32))> {
    let src = cycle_bones(c);
    let k = rig_height(bones) / rig_height(&src);
    let zero_src = vec![0.0; src.len()];
    let zero = vec![0.0; bones.len()];
    let src_floor = lowest(&src, &pose(&src, &zero_src));
    let floor = lowest(bones, &pose(bones, &zero));
    c.frames
        .iter()
        .map(|f| {
            let turns: Vec<f32> = (0..bones.len())
                .map(|i| {
                    map.get(i)
                        .copied()
                        .flatten()
                        .and_then(|j| f.turns.get(j))
                        .copied()
                        .unwrap_or(0.0)
                })
                .collect();
            let mut shift = (f.shift[0] * k, f.shift[1] * k);
            if feet && !bones.is_empty() {
                let src_turns: Vec<f32> = (0..src.len())
                    .map(|j| f.turns.get(j).copied().unwrap_or(0.0))
                    .collect();
                let src_low = lowest(&src, &pose_at(&src, &src_turns, (f.shift[0], f.shift[1])));
                let want = floor + (src_low - src_floor) * k;
                let got = lowest(bones, &pose_at(bones, &turns, shift));
                shift.1 += want - got;
            }
            (turns, shift)
        })
        .collect()
}

/// A rig's animation saved to reuse: each frame from its first key to its last (springs
/// and sliders and all). None: fewer than two keyed frames.
pub fn cycle_of(r: &Rig, fps: u32, name: &str) -> Option<ppstudio::RigCycle> {
    let (a, b) = r.drive().span()?;
    if b <= a || r.bones.is_empty() {
        return None;
    }
    let b = b.min(a + ppstudio::CYCLE_FRAMES_MAX as u32 - 1);
    let all = turns_with_springs(&r.bones, r.drive(), &r.springs, fps, a, b);
    Some(ppstudio::RigCycle {
        name: name.to_string(),
        bones: r
            .bones
            .iter()
            .enumerate()
            .map(|(i, bn)| ppstudio::RigBone {
                head: [bn.head.0, bn.head.1],
                tail: [bn.tail.0, bn.tail.1],
                parent: bn.parent.map(|p| p as u32),
                spring: None,
                name: r.names.get(i).cloned().unwrap_or_default(),
            })
            .collect(),
        frames: all
            .into_iter()
            .enumerate()
            .map(|(i, turns)| {
                let sh = r.shift_on(a + i as u32);
                ppstudio::CycleFrame {
                    turns,
                    shift: [sh.0, sh.1],
                }
            })
            .collect(),
    })
}

/// A saved animation put on a rig from frame `from`, `times` over (the root carrying on
/// from where each time ended, so a walk walks on): pose keys and root moves on its frames
/// (on the rig's ones, twos or threes), replacing the ones there.
pub fn use_cycle(
    r: &mut Rig,
    c: &ppstudio::RigCycle,
    from: u32,
    times: u32,
    map: &[Option<usize>],
    feet: bool,
) {
    let poses = retarget(c, &r.bones, map, feet);
    let Some(first) = poses.first() else {
        return;
    };
    let len = (poses.len() - 1) as u32;
    let times = times.clamp(1, 16);
    let end = from + len * times;
    let travel = {
        let last = poses[poses.len() - 1].1;
        (last.0 - first.1.0, last.1 - first.1.1)
    };
    r.keys.retain(|k| k.frame < from || k.frame > end);
    r.root.retain(|k| k.frame < from || k.frame > end);
    let step = r.step.max(1);
    let mut keys: std::collections::BTreeMap<u32, (Vec<f32>, (f32, f32))> = Default::default();
    for rep in 0..times {
        for (k, (turns, sh)) in poses.iter().enumerate() {
            let k = k as u32;
            if !k.is_multiple_of(step) && k != len {
                continue;
            }
            let at = (sh.0 + travel.0 * rep as f32, sh.1 + travel.1 * rep as f32);
            keys.insert(from + rep * len + k, (turns.clone(), at));
        }
    }
    for (f, (turns, at)) in keys {
        if r.keys.len() >= ppstudio::RIG_KEYS_MAX {
            break;
        }
        r.keys.push(PoseKey {
            frame: f,
            turns,
            ease: "linear".into(),
        });
        r.root.push(RootKey { frame: f, at });
    }
    r.keys.sort_by_key(|k| k.frame);
    r.root.sort_by_key(|k| k.frame);
}

/// The saved animations' actions (S23-T05), `rest` after "Bones: cycle ".
fn cycle_action(s: &mut State, rest: &str) -> bool {
    let layer = s.bones_ui.layer;
    let (word, args) = rest.split_once(' ').unwrap_or((rest, ""));
    match word {
        "save" => {
            let Some(r) = s.rigs.get(&layer) else {
                return true;
            };
            if s.cycles.len() >= ppstudio::CYCLES_MAX {
                s.project.note = "The project has as many saved animations as it can keep.".into();
                return true;
            }
            let name = match args.trim() {
                "" => format!("Animation {}", s.cycles.len() + 1),
                n => n.chars().take(60).collect(),
            };
            match cycle_of(r, s.fps, &name) {
                Some(c) => {
                    s.project.note = format!(
                        "Saved \"{name}\" ({} frames) in the drawing library: put it on any rig with the same bones.",
                        c.frames.len()
                    );
                    s.cycles.push(c);
                    s.bones_ui.cycle = s.cycles.len() - 1;
                    s.bones_ui.cycle_map = None;
                }
                None => {
                    s.project.note =
                        "Pose the bones on two frames or more first (a key on each).".into()
                }
            }
        }
        "use" => {
            let v: Vec<&str> = args.split(' ').collect();
            let num = |i: usize| v.get(i).and_then(|x| x.parse::<i64>().ok());
            let (Some(ci), Some(times), Some(feet)) = (num(0), num(1), num(2)) else {
                return true;
            };
            let Some(c) = s.cycles.get(ci.max(0) as usize).cloned() else {
                return true;
            };
            let f = s.frame;
            let Some(r) = s.rigs.get_mut(&layer) else {
                return true;
            };
            let map: Vec<Option<usize>> = if v.get(3) == Some(&"map") {
                (0..r.bones.len())
                    .map(|i| {
                        num(4 + i)
                            .filter(|j| *j >= 0 && (*j as usize) < c.bones.len())
                            .map(|j| j as usize)
                    })
                    .collect()
            } else {
                auto_map(&c, r)
            };
            if map.iter().all(Option::is_none) {
                s.project.note = format!(
                    "None of this rig's bones match \"{}\": name them the same, or pick which follows which.",
                    c.name
                );
                return true;
            }
            use_cycle(r, &c, f, times.max(1) as u32, &map, feet != 0);
            let len = c.frames.len().saturating_sub(1) as u32 * times.clamp(1, 16) as u32;
            s.project.note = format!(
                "\"{}\" put on frames {} to {}: Make the frames to draw it.",
                c.name,
                f + 1,
                f + len + 1
            );
        }
        "delete" => {
            if let Ok(i) = args.trim().parse::<usize>()
                && i < s.cycles.len()
            {
                s.cycles.remove(i);
                s.bones_ui.cycle = s.bones_ui.cycle.min(s.cycles.len().saturating_sub(1));
                s.bones_ui.cycle_map = None;
            }
        }
        "name" => {
            if let Some((i, nm)) = args.split_once(' ')
                && let Ok(i) = i.parse::<usize>()
                && let Some(c) = s.cycles.get_mut(i)
            {
                let nm: String = nm.trim().chars().take(60).collect();
                if !nm.is_empty() {
                    c.name = nm;
                }
            }
        }
        _ => return false,
    }
    true
}

// ---- the breakdown assistant (S23-T06) ----

/// The keys either side of frame `f` (not on a key): their indices.
pub fn keys_around(keys: &[PoseKey], f: u32) -> Option<(usize, usize)> {
    let a = keys.iter().rposition(|k| k.frame < f)?;
    let b = keys.iter().position(|k| k.frame > f)?;
    (b == a + 1).then_some((a, b))
}

/// A breakdown between two keys: each bone's own turn and the root's move. `favour` runs
/// from the first key's pose (0) to the second's (1); `arc` bends the path of the part
/// that moves most off the straight line between the keys, by up to a quarter of how far
/// it goes: down the screen (a dip) for more than 0, up (a rise) for less. The part's
/// parent joint turns to carry it there, or, with no parent (or the whole rig moving),
/// the whole rig moves.
pub fn breakdown(
    bones: &[Bone],
    a: (&[f32], (f32, f32)),
    b: (&[f32], (f32, f32)),
    favour: f32,
    arc: f32,
) -> (Vec<f32>, (f32, f32)) {
    let n = bones.len();
    let t = favour.clamp(0.0, 1.0);
    let get = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
    let mut turns: Vec<f32> = (0..n)
        .map(|i| get(a.0, i) + (get(b.0, i) - get(a.0, i)) * t)
        .collect();
    let mut shift = (a.1.0 + (b.1.0 - a.1.0) * t, a.1.1 + (b.1.1 - a.1.1) * t);
    let arc = arc.clamp(-1.0, 1.0);
    if n == 0 || arc.abs() < 1e-4 {
        return (turns, shift);
    }
    // the part that moves most: its end, at each key
    let (pa, pb) = (pose_at(bones, a.0, a.1), pose_at(bones, b.0, b.1));
    let Some((m, chord)) = (0..n)
        .map(|i| {
            let (ta, tb) = (tail(&bones[i], &pa[i]), tail(&bones[i], &pb[i]));
            (i, (tb.0 - ta.0, tb.1 - ta.1))
        })
        .max_by(|x, y| x.1.0.hypot(x.1.1).total_cmp(&y.1.0.hypot(y.1.1)))
    else {
        return (turns, shift);
    };
    let len = chord.0.hypot(chord.1);
    if len < 1.0 {
        return (turns, shift);
    }
    // across the line, the way that's down the screen (sideways for an up-down move: right)
    let mut perp = (-chord.1 / len, chord.0 / len);
    if perp.1 < -1e-3 || (perp.1.abs() <= 1e-3 && perp.0 < 0.0) {
        perp = (-perp.0, -perp.1);
    }
    let d = arc * 0.25 * len;
    let rig_moves = (b.1.0 - a.1.0).hypot(b.1.1 - a.1.1) > 0.5;
    let joint = bones[m].parent.filter(|_| !rig_moves);
    if let Some(p) = joint {
        // the parent turned a little: how far the end goes across the line
        let tip = |turns: &[f32]| tail(&bones[m], &pose_at(bones, turns, shift)[m]);
        let base = tip(&turns);
        let mut nudged = turns.clone();
        nudged[p] += 0.01;
        let q = tip(&nudged);
        let rate = ((q.0 - base.0) * perp.0 + (q.1 - base.1) * perp.1) / 0.01;
        if rate.abs() > 1e-3 {
            turns[p] += (d / rate).clamp(-0.8, 0.8);
            return (turns, shift);
        }
    }
    shift.0 += perp.0 * d;
    shift.1 += perp.1 * d;
    (turns, shift)
}

/// The breakdown proposed on frame `f` (between two keys), with the root's move there.
pub fn breakdown_on(r: &Rig, f: u32, favour: f32, arc: f32) -> Option<(Vec<f32>, (f32, f32))> {
    let (ia, ib) = keys_around(&r.keys, f)?;
    let (ka, kb) = (&r.keys[ia], &r.keys[ib]);
    Some(breakdown(
        &r.bones,
        (&ka.turns, r.shift_on(ka.frame)),
        (&kb.turns, r.shift_on(kb.frame)),
        favour,
        arc,
    ))
}

/// The path each joint's end takes through a breakdown: from the first key, through the
/// breakdown, to the second (a smooth curve, `steps` + 1 points), for the joints that move.
pub fn joint_arcs(r: &Rig, f: u32, favour: f32, arc: f32, steps: usize) -> Vec<Vec<(f32, f32)>> {
    let Some((ia, ib)) = keys_around(&r.keys, f) else {
        return Vec::new();
    };
    let Some((turns, shift)) = breakdown_on(r, f, favour, arc) else {
        return Vec::new();
    };
    let (ka, kb) = (&r.keys[ia], &r.keys[ib]);
    let pa = pose_at(&r.bones, &ka.turns, r.shift_on(ka.frame));
    let pb = pose_at(&r.bones, &kb.turns, r.shift_on(kb.frame));
    let pm = pose_at(&r.bones, &turns, shift);
    let t = favour.clamp(0.05, 0.95);
    (0..r.bones.len())
        .filter_map(|i| {
            let (a, m, b) = (
                tail(&r.bones[i], &pa[i]),
                tail(&r.bones[i], &pm[i]),
                tail(&r.bones[i], &pb[i]),
            );
            if (b.0 - a.0).hypot(b.1 - a.1) < 3.0 && (m.0 - a.0).hypot(m.1 - a.1) < 3.0 {
                return None;
            }
            // a curve through a (u 0), m (u t), b (u 1)
            let at = |u: f32| {
                let l0 = (u - t) * (u - 1.0) / (t * 1.0);
                let l1 = u * (u - 1.0) / (t * (t - 1.0));
                let l2 = u * (u - t) / (1.0 - t);
                (
                    a.0 * l0 + m.0 * l1 + b.0 * l2,
                    a.1 * l0 + m.1 * l1 + b.1 * l2,
                )
            };
            Some((0..=steps).map(|k| at(k as f32 / steps as f32)).collect())
        })
        .collect()
}

/// The paint's box in a drawing (straight RGBA8): x0 y0 x1 y1, or None if it's empty.
fn paint_box(px: &[u8], w: u32, h: u32) -> Option<(f32, f32, f32, f32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if px[((y * w + x) * 4 + 3) as usize] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0 != u32::MAX).then_some((x0 as f32, y0 as f32, x1 as f32 + 1.0, y1 as f32 + 1.0))
}

/// The deformers' actions (S23-T07), `rest` after "Bones: deform ".
fn deform_action(e: &mut Engine, s: &mut State, rest: &str) -> bool {
    use super::deform::{self, DeformKey};
    let layer = s.bones_ui.layer;
    let f = s.frame;
    let (word, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let nums: Vec<f32> = args
        .split(' ')
        .filter_map(|x| x.parse().ok())
        .filter(|x: &f32| x.is_finite())
        .collect();
    let Some(rest_drawing) = s.rigs.get(&layer).map(|r| r.rest) else {
        return true;
    };
    if word == "new" {
        let (kind, pts) = args.split_once(' ').unwrap_or((args.trim(), ""));
        let made = if kind == "curve" {
            let v: Vec<f32> = pts.split(' ').filter_map(|x| x.parse().ok()).collect();
            let rest: Vec<[f32; 2]> = v
                .as_chunks::<2>()
                .0
                .iter()
                .take(ppstudio::DEFORM_POINTS_MAX)
                .map(|c| [c[0], c[1]])
                .collect();
            (rest.len() >= 2).then(|| deform::Deformer {
                kind: "curve".into(),
                rest,
                cols: 0,
                reach: 24.0,
                ..Default::default()
            })
        } else {
            frames::load_drawings(e, &[rest_drawing]);
            let (w, h) = (e.painter.width(), e.painter.height());
            let px = e.painter.drawing_rgba(rest_drawing);
            paint_box(&px, w, h).and_then(|b| deform::new_over(kind, b))
        };
        let Some(r) = s.rigs.get_mut(&layer) else {
            return true;
        };
        match made {
            Some(d) if r.deformers.len() < ppstudio::DEFORMERS_MAX => {
                r.deformers.push(d);
                s.bones_ui.deform = r.deformers.len() - 1;
                s.bones_ui.deform_draft = None;
                s.bones_ui.placing = None;
            }
            Some(_) => s.project.note = "A rig can have 16 deformers.".into(),
            None => s.project.note = "Nothing to bend: draw on the rigged drawing first.".into(),
        }
        return true;
    }
    let Some(r) = s.rigs.get_mut(&layer) else {
        return true;
    };
    let Some(i) = nums
        .first()
        .map(|i| *i as usize)
        .filter(|i| *i < r.deformers.len())
    else {
        return true;
    };
    let d = &mut r.deformers[i];
    match word {
        "key" => {
            let want = if d.kind == "squash" { 1 } else { d.rest.len() };
            let pts: Vec<[f32; 2]> = nums[1..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| [c[0], c[1]])
                .collect();
            if pts.len() == want {
                let pts = if d.kind == "squash" {
                    vec![[pts[0][0].clamp(-0.9, 3.0), pts[0][1]]]
                } else {
                    pts
                };
                if let Some(k) = d.keys.iter_mut().find(|k| k.frame == f) {
                    k.pts = pts;
                } else if d.keys.len() < ppstudio::RIG_KEYS_MAX {
                    d.keys.push(DeformKey {
                        frame: f,
                        pts,
                        ease: "inout".into(),
                    });
                    d.keys.sort_by_key(|k| k.frame);
                }
            }
            s.bones_ui.deform_draft = None;
        }
        "unkey" => d.keys.retain(|k| k.frame != f),
        "remove" => {
            r.deformers.remove(i);
            for sl in &mut r.sliders {
                sl.shapes.retain(|h| h.deformer as usize != i);
                for h in &mut sl.shapes {
                    h.deformer -= u32::from(h.deformer as usize > i);
                }
            }
            s.bones_ui.deform = s.bones_ui.deform.min(r.deformers.len().saturating_sub(1));
            s.bones_ui.deform_draft = None;
        }
        "reach" => {
            if let Some(v) = nums.get(1) {
                d.reach = v.clamp(1.0, 2000.0);
            }
        }
        _ => return false,
    }
    true
}

// ---- saved animations between projects (S23-T05 follow-up) ----

/// What a `.krmove` file holds: a saved rig animation, marked as one.
#[derive(serde::Serialize, serde::Deserialize)]
struct MoveFile {
    krayumi: String,
    version: u32,
    animation: ppstudio::RigCycle,
}

/// Whether a saved animation read in is sound (the project file's checks).
pub fn cycle_ok(c: &ppstudio::RigCycle) -> bool {
    let n = c.bones.len();
    !c.bones.is_empty()
        && c.name.chars().count() <= 200
        && n <= ppstudio::RIG_BONES_MAX
        && !c.frames.is_empty()
        && c.frames.len() <= ppstudio::CYCLE_FRAMES_MAX
        && c.bones.iter().enumerate().all(|(i, b)| {
            b.parent.is_none_or(|p| (p as usize) < i)
                && b.name.chars().count() <= 100
                && b.head.iter().chain(&b.tail).all(|x| x.is_finite())
        })
        && c.frames
            .iter()
            .all(|f| f.turns.len() <= n && f.turns.iter().chain(&f.shift).all(|x| x.is_finite()))
}

/// A saved animation written to a file.
pub fn write_move(c: &ppstudio::RigCycle, path: &std::path::Path) -> Result<(), String> {
    let f = MoveFile {
        krayumi: "animation".into(),
        version: 1,
        animation: c.clone(),
    };
    let text = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// A saved animation read from a file.
pub fn read_move(path: &std::path::Path) -> Result<ppstudio::RigCycle, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > 64 << 20 {
        return Err("the file is too big to be an animation".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let f: MoveFile =
        serde_json::from_str(&text).map_err(|_| "it isn't a Krayumi animation".to_string())?;
    if f.krayumi != "animation" || f.version != 1 || !cycle_ok(&f.animation) {
        return Err("it isn't a Krayumi animation this version can read".into());
    }
    Ok(f.animation)
}

/// A saved animation read in added to the project's (a name already there gets a
/// number); what to tell.
pub fn add_cycle(s: &mut State, mut c: ppstudio::RigCycle) -> String {
    if s.cycles.len() >= ppstudio::CYCLES_MAX {
        return "The project has as many saved animations as it can keep.".into();
    }
    let base = c.name.clone();
    let mut k = 2;
    while s.cycles.iter().any(|x| x.name == c.name) {
        c.name = format!("{base} ({k})");
        k += 1;
    }
    let msg = format!(
        "Added “{}” ({} frames): put it on a rig in Bones › Pose.",
        c.name,
        c.frames.len()
    );
    s.cycles.push(c);
    msg
}

/// The drawings the sliders swap in on frame `f` (S23-T04 follow-up): for each layer a
/// slider swaps, the drawing of the nearest spot to the slider's value there (a saved
/// pose or its rest with no swap for that layer: left as it is).
pub fn slider_swaps_at(r: &Rig, f: u32) -> Vec<(u32, u32)> {
    let turns = r.drive().at(f as f32, r.bones.len());
    slider_swaps_in(r, f, &turns)
}

/// As [`slider_swaps_at`], in the pose `turns` (a slider a bone moves is read off it).
pub fn slider_swaps_in(r: &Rig, f: u32, turns: &[f32]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for sl in &r.sliders {
        if sl.swaps.is_empty() {
            continue;
        }
        let v = value_in(sl, f as f32, turns);
        let dist = |a: [f32; 2]| (a[0] - v.0).hypot(a[1] - v.1);
        let mut layers: Vec<u32> = sl.swaps.iter().map(|w| w.layer).collect();
        layers.sort_unstable();
        layers.dedup();
        for layer in layers {
            // the spots: each swap for this layer, and every other spot (no swap)
            let rest = slider_rest(sl);
            let mut best: Option<(f32, Option<u32>)> = Some((dist([rest.0, rest.1]), None));
            let mut take = |d: f32, what: Option<u32>| {
                if best.is_none_or(|b| d < b.0 - 1e-6) {
                    best = Some((d, what));
                }
            };
            for p in &sl.poses {
                take(dist(p.at), None);
            }
            for w in sl.swaps.iter().filter(|w| w.layer == layer) {
                let d = w
                    .drawing
                    .strip_prefix('D')
                    .and_then(|x| x.parse::<u32>().ok());
                // (a swap on a spot wins over the same spot's pose)
                let dd = dist(w.at) - 1e-4;
                take(dd, d);
            }
            if let Some((_, Some(d))) = best {
                out.retain(|(l, _)| *l != layer);
                out.push((layer, d));
            }
        }
    }
    out
}
