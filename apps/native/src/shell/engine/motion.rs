//! Keyframed layer properties, as the current app's `motion.ts`: a layer's opacity,
//! position, size and turn on keys at frames (within the cut), eased between them. The
//! painter shows each layer moved as its keys say at the frame on show
//! (`Painter::set_layer_motion`); exports render each frame with its motions.
//!
//! S23-T01: a key's ease can be its own timing curve (a cubic Bézier, as CSS's
//! `cubic-bezier`; the five eases are curves too, so any of them is a starting point), and
//! the layer's path between two keys can bend: each key has handles towards the keys
//! either side. The layer travels along the bent path at an even speed for an even ease
//! (by distance along it, not by the curve's own parameter), so the spacing on the path is
//! the timing curve's alone.

use brush::style::Motion;
use ppstudio::MotionKey;

use super::Engine;
use crate::state::State;

/// The eases (id, name), as the current app's `EASES`, and the own curve.
pub const EASES: [(&str, &str); 6] = [
    ("linear", "Even"),
    ("in", "Ease in"),
    ("out", "Ease out"),
    ("inout", "Ease in and out"),
    ("hold", "Hold"),
    ("curve", "Own curve"),
];

/// Each ease as a timing curve (x1, y1, x2, y2): exactly the same shape (`t`, `t²`,
/// `1 − (1 − t)²` and smoothstep are cubic Béziers with their handles at thirds).
pub const PRESET_CURVES: [(&str, [f32; 4]); 4] = [
    ("linear", [1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0]),
    ("in", [1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0 / 3.0]),
    ("out", [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0]),
    ("inout", [1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0]),
];

/// More starting points for an own curve (name, curve): slow in and a fast finish, a
/// snap, a wind-up before it goes, an overshoot that settles back.
pub const MORE_CURVES: [(&str, [f32; 4]); 4] = [
    ("Slow in, fast out", [0.7, 0.0, 0.9, 0.6]),
    ("Snap", [0.1, 0.9, 0.2, 1.0]),
    ("Wind-up", [0.4, -0.35, 0.6, 1.0]),
    ("Overshoot", [0.3, 0.0, 0.25, 1.35]),
];

/// A key's timing curve to the next key (None: it holds).
pub fn curve_of(k: &MotionKey) -> Option<[f32; 4]> {
    match k.ease.as_str() {
        "hold" => None,
        "curve" => Some(k.curve.unwrap_or(PRESET_CURVES[0].1)),
        e => Some(
            PRESET_CURVES
                .iter()
                .find(|(id, _)| *id == e)
                .map_or(PRESET_CURVES[0].1, |c| c.1),
        ),
    }
}

/// A timing curve's y at time `x` (0–1): the curve's x solved for its parameter (Newton's
/// steps, then halving if they wander), then its y there.
pub fn curve_y(c: [f32; 4], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let cubic = |p1: f32, p2: f32, u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
    };
    let slope = |p1: f32, p2: f32, u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * p1 + 6.0 * v * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
    };
    let mut u = x;
    let mut solved = false;
    for _ in 0..8 {
        let err = cubic(c[0], c[2], u) - x;
        if err.abs() < 1e-6 {
            solved = true;
            break;
        }
        let d = slope(c[0], c[2], u);
        if d.abs() < 1e-6 {
            break;
        }
        u -= err / d;
        if !(0.0..=1.0).contains(&u) {
            break;
        }
    }
    if !solved {
        // (x(u) only climbs for handles within 0–1: halving always finds it)
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        u = x;
        for _ in 0..40 {
            let v = cubic(c[0], c[2], u);
            if (v - x).abs() < 1e-6 {
                break;
            }
            if v < x {
                lo = u;
            } else {
                hi = u;
            }
            u = (lo + hi) / 2.0;
        }
    }
    cubic(c[1], c[3], u)
}

/// How far along (0–1, past them for an overshoot) a key's ease has got at time `t`.
pub fn progress(k: &MotionKey, t: f32) -> f32 {
    shape(k, t)
}

fn shape(k: &MotionKey, t: f32) -> f32 {
    match k.ease.as_str() {
        "in" => t * t,
        "out" => 1.0 - (1.0 - t) * (1.0 - t),
        "inout" => t * t * (3.0 - 2.0 * t),
        "hold" => 0.0,
        "curve" => curve_y(k.curve.unwrap_or(PRESET_CURVES[0].1), t),
        _ => t,
    }
}

fn pick(k: &MotionKey) -> Motion {
    Motion {
        opacity: k.opacity,
        dx: k.x,
        dy: k.y,
        scale: k.scale,
        angle: k.angle,
    }
}

/// The path from key `a` to key `b` as a cubic Bézier's four points (offsets, px), when
/// either has a handle that way (None: a straight line).
pub fn bend(a: &MotionKey, b: &MotionKey) -> Option<[(f32, f32); 4]> {
    if a.path_out.is_none() && b.path_in.is_none() {
        return None;
    }
    let o = a.path_out.unwrap_or([0.0, 0.0]);
    let i = b.path_in.unwrap_or([0.0, 0.0]);
    Some([
        (a.x, a.y),
        (a.x + o[0], a.y + o[1]),
        (b.x + i[0], b.y + i[1]),
        (b.x, b.y),
    ])
}

/// A point on a cubic Bézier at parameter `u`.
pub fn bezier(p: &[(f32, f32); 4], u: f32) -> (f32, f32) {
    let v = 1.0 - u;
    let (a, b, c, d) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
    (
        a * p[0].0 + b * p[1].0 + c * p[2].0 + d * p[3].0,
        a * p[0].1 + b * p[1].1 + c * p[2].1 + d * p[3].1,
    )
}

/// Steps along a bent path when measuring it.
const MEASURE: usize = 48;

/// The point `f` of the way along a bent path by distance (past its ends: on along the
/// end's direction, for an overshoot).
pub fn along(p: &[(f32, f32); 4], f: f32) -> (f32, f32) {
    let pts: Vec<(f32, f32)> = (0..=MEASURE)
        .map(|i| bezier(p, i as f32 / MEASURE as f32))
        .collect();
    let mut acc = vec![0.0f32; pts.len()];
    for i in 1..pts.len() {
        let d = ((pts[i].0 - pts[i - 1].0).powi(2) + (pts[i].1 - pts[i - 1].1).powi(2)).sqrt();
        acc[i] = acc[i - 1] + d;
    }
    let total = acc[MEASURE];
    if total < 1e-4 {
        return p[0];
    }
    let beyond = |from: (f32, f32), to: (f32, f32), d: f32| {
        let len = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2))
            .sqrt()
            .max(1e-6);
        (
            to.0 + (to.0 - from.0) / len * d,
            to.1 + (to.1 - from.1) / len * d,
        )
    };
    if f >= 1.0 {
        return beyond(pts[MEASURE - 1], pts[MEASURE], (f - 1.0) * total);
    }
    if f <= 0.0 {
        return beyond(pts[1], pts[0], -f * total);
    }
    let want = f * total;
    let i = acc.partition_point(|&a| a < want).clamp(1, MEASURE);
    let span = (acc[i] - acc[i - 1]).max(1e-6);
    let k = (want - acc[i - 1]) / span;
    (
        pts[i - 1].0 + (pts[i].0 - pts[i - 1].0) * k,
        pts[i - 1].1 + (pts[i].1 - pts[i - 1].1) * k,
    )
}

/// A layer's look at `frame` from its keys (sorted by frame), as `motionAt`.
pub fn motion_at(keys: &[MotionKey], frame: u32) -> Motion {
    motion_at_time(keys, frame as f32)
}

/// A layer's look at a time between frames (the path's ticks and the curve editor's).
pub fn motion_at_time(keys: &[MotionKey], time: f32) -> Motion {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return Motion::NONE;
    };
    if time <= first.frame as f32 {
        return pick(first);
    }
    if time >= last.frame as f32 {
        return pick(last);
    }
    let i = keys
        .iter()
        .rposition(|k| k.frame as f32 <= time)
        .unwrap_or(0);
    let (a, b) = (&keys[i], &keys[i + 1]);
    let t = shape(a, (time - a.frame as f32) / (b.frame - a.frame) as f32);
    let mix = |p: f32, q: f32| p + (q - p) * t;
    let (dx, dy) = match bend(a, b) {
        Some(p) => along(&p, t),
        None => (mix(a.x, b.x), mix(a.y, b.y)),
    };
    Motion {
        opacity: mix(a.opacity, b.opacity).clamp(0.0, 1.0),
        dx,
        dy,
        scale: mix(a.scale, b.scale).max(0.01),
        angle: mix(a.angle, b.angle),
    }
}

/// Every keyed layer's look at `frame` (painter ids).
pub fn motions_at(s: &State, frame: u32) -> Vec<(u32, Motion)> {
    s.motion
        .iter()
        .filter(|(_, keys)| !keys.is_empty())
        .map(|(l, keys)| (*l, motion_at(keys, frame)))
        .collect()
}

/// The painter shows each layer moved as its keys say at the frame on show (and layers
/// whose keys went, as they are).
pub fn show(e: &mut Engine, s: &mut State) {
    follow_card(e, s);
    let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
    for id in ids {
        let m = s.motion.get(&id).filter(|k| !k.is_empty());
        e.painter
            .set_layer_motion(id, m.map(|keys| motion_at(keys, s.frame)));
    }
}

/// The keys with one set at its frame (replacing a key there), sorted.
pub fn set_key(keys: &mut Vec<MotionKey>, key: MotionKey) {
    keys.retain(|k| k.frame != key.frame);
    keys.push(key);
    keys.sort_by_key(|k| k.frame);
    keys.truncate(ppstudio::MOTION_KEYS_MAX);
}

/// What a press on the motion path took hold of: a key's point, one of its handles (in:
/// towards the key before, out: towards the key after), or the path between key `i` and
/// the next, at the Bézier's parameter `u` (bending it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grab {
    Key(usize),
    In(usize),
    Out(usize),
    Bend(usize, f32),
}

/// A drag on the motion path going on: the layer, what it holds, where the pen was last,
/// whether it has moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub layer: u32,
    pub grab: Grab,
    pub last: (f32, f32),
    pub moved: bool,
}

/// A key's handles on the canvas: its index, its point, the in handle's end, the out's.
pub type Handles = (usize, (f32, f32), Option<(f32, f32)>, Option<(f32, f32)>);

/// The motion path as the canvas shows it (canvas px): each frame's point from the first
/// key to the last (the spacing at a glance), the keys' points, and each key's handles
/// (key, in, out) where the path bends.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PathView {
    pub ticks: Vec<(f32, f32)>,
    /// (frame, point)
    pub keys: Vec<(u32, (f32, f32))>,
    /// each key with handles: (its index, its point, the in handle's end, the out's)
    pub handles: Vec<Handles>,
    /// the line itself, finely (for drawing)
    pub line: Vec<(f32, f32)>,
}

/// The layer's path, its middle at rest being `anchor` (canvas px).
pub fn path_view(keys: &[MotionKey], anchor: (f32, f32)) -> PathView {
    let at = |m: Motion| (anchor.0 + m.dx, anchor.1 + m.dy);
    let mut v = PathView::default();
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return v;
    };
    for f in first.frame..=last.frame {
        v.ticks.push(at(motion_at(keys, f)));
    }
    for (i, k) in keys.iter().enumerate() {
        let p = (anchor.0 + k.x, anchor.1 + k.y);
        v.keys.push((k.frame, p));
        let end = |h: Option<[f32; 2]>| h.map(|h| (p.0 + h[0], p.1 + h[1]));
        let has_in = i > 0 && bend(&keys[i - 1], k).is_some();
        let has_out = i + 1 < keys.len() && bend(k, &keys[i + 1]).is_some();
        if has_in || has_out {
            v.handles.push((
                i,
                p,
                end(k.path_in).filter(|_| has_in),
                end(k.path_out).filter(|_| has_out),
            ));
        }
    }
    // (the line by the path's own shape, so a held stretch still shows where it goes)
    for w in keys.windows(2) {
        match bend(&w[0], &w[1]) {
            Some(p) => {
                for j in 0..=24 {
                    let q = bezier(&p, j as f32 / 24.0);
                    v.line.push((anchor.0 + q.0, anchor.1 + q.1));
                }
            }
            None => {
                v.line.push((anchor.0 + w[0].x, anchor.1 + w[0].y));
                v.line.push((anchor.0 + w[1].x, anchor.1 + w[1].y));
            }
        }
    }
    v
}

/// What's under `p` on the path (within `reach` px): handles first, then keys, then the
/// path between them.
pub fn grab_at(keys: &[MotionKey], anchor: (f32, f32), p: (f32, f32), reach: f32) -> Option<Grab> {
    let near = |q: (f32, f32)| ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt() <= reach;
    let v = path_view(keys, anchor);
    for (i, _, hin, hout) in &v.handles {
        if hout.is_some_and(near) {
            return Some(Grab::Out(*i));
        }
        if hin.is_some_and(near) {
            return Some(Grab::In(*i));
        }
    }
    if let Some(i) = v.keys.iter().position(|(_, q)| near(*q)) {
        return Some(Grab::Key(i));
    }
    // the path: the nearest point of each stretch, by its parameter
    let mut best: Option<(f32, Grab)> = None;
    for (i, w) in keys.windows(2).enumerate() {
        let pts = bend(&w[0], &w[1]).unwrap_or([
            (w[0].x, w[0].y),
            (
                w[0].x + (w[1].x - w[0].x) / 3.0,
                w[0].y + (w[1].y - w[0].y) / 3.0,
            ),
            (
                w[0].x + (w[1].x - w[0].x) * 2.0 / 3.0,
                w[0].y + (w[1].y - w[0].y) * 2.0 / 3.0,
            ),
            (w[1].x, w[1].y),
        ]);
        for j in 1..64 {
            let u = j as f32 / 64.0;
            let q = bezier(&pts, u);
            let d = ((anchor.0 + q.0 - p.0).powi(2) + (anchor.1 + q.1 - p.1).powi(2)).sqrt();
            if d <= reach && best.is_none_or(|b| d < b.0) {
                best = Some((d, Grab::Bend(i, u)));
            }
        }
    }
    best.map(|b| b.1)
}

/// The keys after a drag of `by` px on what `grab` holds. A key moves; a handle moves and
/// (`smooth`) the key's other handle turns to stay opposite it, keeping its length; the
/// path between two keys bends so the point held follows the pen.
pub fn drag(keys: &mut [MotionKey], grab: Grab, to: (f32, f32), by: (f32, f32), smooth: bool) {
    let n = keys.len();
    match grab {
        Grab::Key(i) if i < n => {
            keys[i].x += by.0;
            keys[i].y += by.1;
        }
        Grab::Out(i) | Grab::In(i) if i < n => {
            let k = &mut keys[i];
            let h = (to.0 - k.x, to.1 - k.y);
            let out = matches!(grab, Grab::Out(_));
            let (mine, other) = if out {
                (&mut k.path_out, &mut k.path_in)
            } else {
                (&mut k.path_in, &mut k.path_out)
            };
            *mine = Some([h.0, h.1]);
            let other_side = if out { i > 0 } else { i + 1 < n };
            if smooth && other_side {
                let len = (h.0 * h.0 + h.1 * h.1).sqrt();
                if len > 1e-3 {
                    let keep = other.map_or(len, |o| (o[0] * o[0] + o[1] * o[1]).sqrt());
                    *other = Some([-h.0 / len * keep, -h.1 / len * keep]);
                }
            }
        }
        Grab::Bend(i, u) if i + 1 < n => {
            // (a straight stretch: handles at its thirds first, the same line)
            let (a, b) = ((keys[i].x, keys[i].y), (keys[i + 1].x, keys[i + 1].y));
            let third = ((b.0 - a.0) / 3.0, (b.1 - a.1) / 3.0);
            let o = keys[i].path_out.unwrap_or([third.0, third.1]);
            let inn = keys[i + 1].path_in.unwrap_or([-third.0, -third.1]);
            // moving the handles by (1 − u)·w·by and u·w·by moves the point at u by `by`
            let u = u.clamp(0.15, 0.85);
            let w = 1.0 / (3.0 * u * (1.0 - u) * ((1.0 - u).powi(2) + u * u));
            keys[i].path_out = Some([o[0] + by.0 * (1.0 - u) * w, o[1] + by.1 * (1.0 - u) * w]);
            keys[i + 1].path_in = Some([inn[0] + by.0 * u * w, inn[1] + by.1 * u * w]);
        }
        _ => {}
    }
    for k in keys.iter_mut() {
        k.fix_shape();
    }
}

/// The path from key `i` to the next made straight again.
pub fn straighten(keys: &mut [MotionKey], i: usize) {
    if let Some(k) = keys.get_mut(i) {
        k.path_out = None;
    }
    if let Some(k) = keys.get_mut(i + 1) {
        k.path_in = None;
    }
}

/// Where the layer's middle is at rest (canvas px): its paint's box's middle, or the
/// canvas's when it has none. Worked out when the card opens on a layer.
fn anchor_of(e: &Engine, layer: u32) -> (f32, f32) {
    e.painter.layer_bounds(layer).map_or(
        (
            e.painter.width() as f32 / 2.0,
            e.painter.height() as f32 / 2.0,
        ),
        |b| ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0),
    )
}

/// The path's anchor for the layer the card is open on (kept until the card moves to
/// another layer or closes).
pub fn follow_card(e: &Engine, s: &mut State) {
    match s.motion_ui {
        Some(l) if s.motion_anchor.is_none_or(|(a, _)| a != l) => {
            s.motion_anchor = Some((l, anchor_of(e, l)));
        }
        None => s.motion_anchor = None,
        _ => {}
    }
}

/// A press on the canvas while the motion card is open: on the path, it drags a key, a
/// handle or the path itself (and a tap on a key goes to its frame). Whether it took it.
pub fn path_pointer(e: &mut Engine, s: &mut State, phase: super::Phase, p: (f32, f32)) -> bool {
    use super::Phase;
    match phase {
        Phase::Down => {
            let (Some(layer), Some((al, anchor))) = (s.motion_ui, s.motion_anchor) else {
                return false;
            };
            if al != layer {
                return false;
            }
            let keys = s.motion.get(&layer).cloned().unwrap_or_default();
            let reach = 10.0 / s.view.zoom.max(0.01);
            let Some(grab) = grab_at(&keys, anchor, p, reach) else {
                return false;
            };
            e.motion_drag = Some(Drag {
                layer,
                grab,
                last: p,
                moved: false,
            });
            true
        }
        Phase::Move => {
            let Some(mut d) = e.motion_drag else {
                return false;
            };
            let anchor = s.motion_anchor.map_or((0.0, 0.0), |a| a.1);
            let by = (p.0 - d.last.0, p.1 - d.last.1);
            if by.0.abs() + by.1.abs() < 1e-4 {
                return true;
            }
            if let Some(keys) = s.motion.get_mut(&d.layer) {
                drag(
                    keys,
                    d.grab,
                    (p.0 - anchor.0, p.1 - anchor.1),
                    by,
                    !s.tooling.alt,
                );
            }
            d.last = p;
            d.moved = true;
            e.motion_drag = Some(d);
            true
        }
        Phase::Up => {
            let Some(d) = e.motion_drag.take() else {
                return false;
            };
            if d.moved {
                s.motion_shaped += 1;
            }
            if !d.moved
                && let Grab::Key(i) = d.grab
                && let Some(k) = s.motion.get(&d.layer).and_then(|k| k.get(i))
            {
                s.actions.push(crate::state::Action::GoToFrame(k.frame));
            }
            true
        }
    }
}

/// Motion keys from an action (Help's previews, recorded actions), on the active layer:
/// `Motion: key <frame> <x> <y> <ease> [x1 y1 x2 y2]` (frames counted from 1; the four
/// numbers are an own curve), `Motion: bend <key> <out x> <out y> <in x> <in y>` (the path
/// from key number `key` to the next bent by those handles), `Motion: straight <key>`.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Motion: ") else {
        return false;
    };
    let w: Vec<&str> = rest.split_whitespace().collect();
    let n = |i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok());
    let layer = e.painter.active_layer();
    let keys = s.motion.entry(layer).or_default();
    match w.first().copied() {
        Some("key") => {
            let (Some(f), Some(x), Some(y)) = (n(1), n(2), n(3)) else {
                return false;
            };
            let ease = w.get(4).copied().unwrap_or("linear");
            if !ppstudio::EASES.contains(&ease) {
                return false;
            }
            let frame = (f.max(1.0) as u32) - 1;
            let mut k = keys
                .iter()
                .find(|k| k.frame == frame)
                .cloned()
                .unwrap_or_else(|| MotionKey::plain(frame, 1.0, (x, y), 1.0, 0.0, ease));
            (k.x, k.y) = (x, y);
            k.ease = ease.to_string();
            k.curve = match (n(5), n(6), n(7), n(8)) {
                (Some(a), Some(b), Some(c), Some(d)) => Some([a, b, c, d]),
                _ => k.curve,
            };
            k.fix_shape();
            set_key(keys, k);
        }
        Some("bend") => {
            let (Some(i), Some(ox), Some(oy), Some(ix), Some(iy)) = (n(1), n(2), n(3), n(4), n(5))
            else {
                return false;
            };
            let i = (i.max(1.0) as usize) - 1;
            if i + 1 >= keys.len() {
                return false;
            }
            keys[i].path_out = Some([ox, oy]);
            keys[i + 1].path_in = Some([ix, iy]);
            s.motion_shaped += 1;
        }
        Some("straight") => {
            let Some(i) = n(1) else { return false };
            straighten(keys, (i.max(1.0) as usize) - 1);
        }
        _ => return false,
    }
    if s.motion.get(&layer).is_some_and(|k| k.is_empty()) {
        s.motion.remove(&layer);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(frame: u32, x: f32, ease: &str) -> MotionKey {
        MotionKey {
            frame,
            opacity: 1.0,
            x,
            y: 0.0,
            scale: 1.0,
            angle: 0.0,
            ease: ease.into(),
            curve: None,
            path_in: None,
            path_out: None,
        }
    }

    #[test]
    fn the_same_as_the_current_app() {
        // (motion.test.ts, case for case)
        let keys = [key(4, 0.0, "linear"), key(14, 100.0, "linear")];
        assert_eq!(motion_at(&keys, 0).dx, 0.0);
        assert_eq!(motion_at(&keys, 9).dx, 50.0);
        assert_eq!(motion_at(&keys, 30).dx, 100.0);
        assert!(motion_at(&[], 5).is_none());
        let at =
            |ease: &str, f: u32| motion_at(&[key(0, 0.0, ease), key(10, 100.0, "linear")], f).dx;
        assert_eq!(at("linear", 5), 50.0);
        assert_eq!(at("in", 5), 25.0);
        assert_eq!(at("out", 5), 75.0);
        assert_eq!(at("inout", 5), 50.0);
        assert_eq!(at("hold", 5), 0.0);
        assert!((at("inout", 2) - 10.4).abs() < 1e-3);
        let mut ks = Vec::new();
        set_key(&mut ks, key(10, 1.0, "linear"));
        set_key(&mut ks, key(2, 2.0, "linear"));
        set_key(&mut ks, key(10, 3.0, "linear"));
        assert_eq!(
            ks.iter().map(|k| (k.frame, k.x)).collect::<Vec<_>>(),
            [(2, 2.0), (10, 3.0)]
        );
    }

    #[test]
    fn the_painter_shows_each_frame_as_its_keys_say_and_exports_follow() {
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(320, 200);
        s.frame = 0;
        e.tick(&mut s, std::time::Instant::now());
        let id = e.painter.active_layer();
        s.motion
            .insert(id, vec![key(0, 0.0, "linear"), key(10, 100.0, "linear")]);
        s.frame = 5;
        e.tick(&mut s, std::time::Instant::now());
        let shown = |e: &Engine| {
            e.painter
                .layers()
                .iter()
                .find(|l| l.id == id)
                .and_then(|l| l.props.style.motion)
        };
        assert_eq!(shown(&e).map(|m| m.dx), Some(50.0));
        // the keys gone: as drawn
        s.motion.clear();
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(shown(&e), None);
        // an export's plan: each frame with its motion
        s.motion
            .insert(id, vec![key(0, 0.0, "linear"), key(4, 40.0, "linear")]);
        let plan = crate::shell::engine::export::Plan::new(&s, 0, 4);
        let dx: Vec<f32> = plan
            .frames
            .iter()
            .flat_map(|f| f.motion.iter().filter(|(l, _)| *l == id).map(|(_, m)| m.dx))
            .collect();
        assert_eq!(dx.first(), Some(&0.0));
        assert_eq!(dx.last(), Some(&40.0));
        assert!(dx.len() >= 2, "frames with different motions aren't merged");
    }

    fn ball(curve: Option<[f32; 4]>) -> Vec<MotionKey> {
        let mut a = key(0, 0.0, if curve.is_some() { "curve" } else { "linear" });
        a.curve = curve;
        vec![a, key(20, 200.0, "linear")]
    }

    #[test]
    fn the_eases_are_curves_of_the_same_shape() {
        for (id, c) in PRESET_CURVES {
            let k = key(0, 0.0, id);
            for j in 0..=20 {
                let x = j as f32 / 20.0;
                assert!(
                    (curve_y(c, x) - progress(&k, x)).abs() < 1e-4,
                    "{id} at {x}: {} vs {}",
                    curve_y(c, x),
                    progress(&k, x)
                );
            }
        }
        // an own curve picked from an ease starts as that ease
        let mut k = key(0, 0.0, "inout");
        let c = curve_of(&k);
        k.ease = "curve".into();
        k.curve = c;
        assert!((progress(&k, 0.3) - 0.3f32 * 0.3 * (3.0 - 0.6)).abs() < 1e-4);
        assert_eq!(curve_of(&key(0, 0.0, "hold")), None);
    }

    #[test]
    fn a_ball_slides_in_slowly_and_out_fast_on_its_own_curve() {
        let even = ball(None);
        let shaped = ball(Some([0.7, 0.0, 0.9, 0.6]));
        // slow at the start: well behind the even slide a quarter of the way
        assert!(motion_at(&shaped, 5).dx < motion_at(&even, 5).dx * 0.4);
        // fast at the end: the last frame's step is the biggest
        let steps: Vec<f32> = (1..=20)
            .map(|f| motion_at(&shaped, f).dx - motion_at(&shaped, f - 1).dx)
            .collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0] - 1e-3), "{steps:?}");
        assert_eq!(motion_at(&shaped, 20).dx, 200.0);
        // an overshoot goes past and settles back
        let over = ball(Some([0.3, 0.0, 0.25, 1.35]));
        assert!((14..20).any(|f| motion_at(&over, f).dx > 200.0));
    }

    #[test]
    fn a_bent_path_arcs_and_keeps_its_spacing_by_distance() {
        let mut keys = ball(None);
        keys[0].path_out = Some([60.0, -120.0]);
        keys[1].path_in = Some([-60.0, -120.0]);
        // halfway in time: the top of the arc, halfway across
        let mid = motion_at(&keys, 10);
        assert!((mid.dx - 100.0).abs() < 1.0, "{mid:?}");
        assert!(mid.dy < -80.0, "{mid:?}");
        // an even ease: every frame the same distance along it
        let pts: Vec<(f32, f32)> = (0..=20)
            .map(|f| {
                let m = motion_at(&keys, f);
                (m.dx, m.dy)
            })
            .collect();
        let d: Vec<f32> = pts
            .windows(2)
            .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
            .collect();
        let (lo, hi) = d
            .iter()
            .fold((f32::MAX, 0.0f32), |a, v| (a.0.min(*v), a.1.max(*v)));
        assert!(hi - lo < 0.5, "{d:?}");
        // the keys stay where they are
        assert_eq!((motion_at(&keys, 0).dx, motion_at(&keys, 0).dy), (0.0, 0.0));
        assert_eq!(
            (motion_at(&keys, 20).dx, motion_at(&keys, 20).dy),
            (200.0, 0.0)
        );
        // straightened: a line again
        straighten(&mut keys, 0);
        assert_eq!(motion_at(&keys, 10).dy, 0.0);
    }

    #[test]
    fn dragging_the_path_bends_it_under_the_pen() {
        let mut keys = ball(None);
        let anchor = (50.0, 60.0);
        // a press on the middle of the line takes the path there
        let g = grab_at(&keys, anchor, (150.0, 61.0), 8.0).expect("on the path");
        let Grab::Bend(0, u) = g else { panic!("{g:?}") };
        assert!((u - 0.5).abs() < 0.05);
        drag(&mut keys, g, (100.0, -79.0), (0.0, -80.0), true);
        let p = bend(&keys[0], &keys[1]).expect("bent");
        let held = bezier(&p, u);
        assert!(
            (held.0 - 100.0).abs() < 2.0 && (held.1 + 80.0).abs() < 2.0,
            "{held:?}"
        );
        // its handles now: a press on one drags it; the key's other side has none to turn
        let v = path_view(&keys, anchor);
        let out = v.handles[0].3.expect("out handle");
        assert_eq!(grab_at(&keys, anchor, out, 8.0), Some(Grab::Out(0)));
        // a key: dragged by as much as the pen moves
        assert_eq!(
            grab_at(&keys, anchor, (250.0, 60.0), 8.0),
            Some(Grab::Key(1))
        );
        drag(&mut keys, Grab::Key(1), (0.0, 0.0), (10.0, 5.0), true);
        assert_eq!((keys[1].x, keys[1].y), (210.0, 5.0));
        // a middle key's handles stay opposite (smooth), unless one side alone
        let mut three = vec![
            key(0, 0.0, "linear"),
            key(10, 100.0, "linear"),
            key(20, 200.0, "linear"),
        ];
        three[1].path_in = Some([-30.0, 0.0]);
        drag(&mut three, Grab::Out(1), (100.0, 40.0), (0.0, 0.0), true);
        assert_eq!(three[1].path_out, Some([0.0, 40.0]));
        assert_eq!(three[1].path_in, Some([0.0, -30.0]));
        drag(&mut three, Grab::Out(1), (140.0, 0.0), (0.0, 0.0), false);
        assert_eq!(three[1].path_in, Some([0.0, -30.0]));
    }

    #[test]
    fn curves_and_paths_are_saved_and_older_files_still_load() {
        let mut keys = ball(Some([0.7, 0.0, 0.9, 0.6]));
        keys[0].path_out = Some([10.0, -20.0]);
        let json = serde_json::to_string(&keys).unwrap();
        assert!(json.contains("\"pathOut\":[10.0,-20.0]"), "{json}");
        assert!(!json.contains("pathIn"), "{json}");
        let back: Vec<MotionKey> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, keys);
        let old: MotionKey = serde_json::from_str(
            r#"{"frame":3,"opacity":1,"x":5,"y":0,"scale":1,"angle":0,"ease":"in"}"#,
        )
        .unwrap();
        assert_eq!((old.curve, old.path_in, old.path_out), (None, None, None));
        // out of range: brought back in
        let mut k = keys[0].clone();
        k.curve = Some([1.5, 9.0, f32::NAN, 0.0]);
        k.path_in = Some([f32::INFINITY, 0.0]);
        assert!(!k.shape_ok());
        k.fix_shape();
        assert_eq!((k.curve, k.path_in), (None, None));
    }

    #[test]
    fn curve_and_path_edits_play_export_and_undo_as_one() {
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(320, 200);
        e.tick(&mut s, std::time::Instant::now());
        let id = e.painter.active_layer();
        let mut keys = ball(Some([0.7, 0.0, 0.9, 0.6]));
        keys[0].path_out = Some([60.0, -120.0]);
        s.motion.insert(id, keys.clone());
        e.tick(&mut s, std::time::Instant::now());
        let before = s.motion.clone();
        // the export's frames move as playback does
        let plan = crate::shell::engine::export::Plan::new(&s, 0, 20);
        let mut fr = 0;
        for f in &plan.frames {
            for (l, m) in &f.motion {
                if *l == id {
                    let want = motion_at(&keys, fr);
                    assert!((m.dx - want.dx).abs() < 1e-3 && (m.dy - want.dy).abs() < 1e-3);
                }
            }
            fr += f.repeat;
        }
        assert_eq!(fr, 21);
        // a drag on the canvas path, while the card is open, is one undo step
        s.motion_ui = Some(id);
        e.tick(&mut s, std::time::Instant::now());
        let (_, anchor) = s.motion_anchor.expect("an anchor");
        s.view.zoom = 1.0;
        let key1 = (anchor.0 + 200.0, anchor.1);
        let at = |x: f32, y: f32| crate::shell::engine::Sample {
            x,
            y,
            pressure: 0.5,
            tilt: (0.0, 0.0),
            ms: 0,
        };
        e.pointer(
            &mut s,
            crate::shell::engine::Phase::Down,
            at(key1.0, key1.1),
        );
        e.pointer(
            &mut s,
            crate::shell::engine::Phase::Move,
            at(key1.0 + 20.0, key1.1 + 10.0),
        );
        e.tick(&mut s, std::time::Instant::now());
        e.pointer(
            &mut s,
            crate::shell::engine::Phase::Move,
            at(key1.0 + 40.0, key1.1 + 20.0),
        );
        e.pointer(
            &mut s,
            crate::shell::engine::Phase::Up,
            at(key1.0 + 40.0, key1.1 + 20.0),
        );
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!((s.motion[&id][1].x, s.motion[&id][1].y), (240.0, 20.0));
        e.apply(&mut s, &crate::state::Action::Undo);
        assert_eq!(s.motion, before);
        e.apply(&mut s, &crate::state::Action::Redo);
        assert_eq!(s.motion[&id][1].x, 240.0);
    }
}
