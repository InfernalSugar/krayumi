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
    // (a timing chart: the curve nearest it, for exports that take only a curve)
    if let Some(c) = super::spacing::decode(&k.ease) {
        return Some(super::spacing::nearest_curve(&c));
    }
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
        // a timing chart (S8-T01): through its ticks
        e => super::spacing::eased(e, t).unwrap_or(t),
    }
}

fn pick(k: &MotionKey) -> Motion {
    Motion {
        opacity: k.opacity,
        dx: k.x,
        dy: k.y,
        scale: k.scale,
        angle: k.angle,
        blur: k.blur,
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
        blur: mix(a.blur, b.blur).max(0.0),
    }
}

/// Every moving layer's look at `frame` (painter ids): its keys, about its pivot, carried
/// by its parents (S23-T08), and moved by the multiplane as the open cut's camera moves
/// (S9-T05).
pub fn motions_at(s: &State, frame: u32) -> Vec<(u32, Motion)> {
    motions_in(s, (s.cuts.scene, s.cuts.cut), frame)
}

/// [`motions_at`] on a frame of cut (scene, cut): the multiplane follows that cut's camera.
pub fn motions_in(s: &State, cut: (usize, usize), frame: u32) -> Vec<(u32, Motion)> {
    let mut ids: Vec<u32> = s.motion.keys().copied().collect();
    ids.extend(s.parents.keys().copied());
    ids.extend(s.depths.keys().copied());
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .filter(|l| moves_in(s, cut, *l))
        .map(|l| (l, world_motion_in(s, cut, l, frame as f32)))
        .collect()
}

// ---- the multiplane (S9-T05) ----

/// A layer's depth on the multiplane (1: as drawn).
pub fn depth_of(s: &State, layer: u32) -> f32 {
    s.depths
        .get(&layer)
        .copied()
        .filter(|d| d.is_finite())
        .map_or(1.0, |d| d.clamp(ppstudio::DEPTH_MIN, ppstudio::DEPTH_MAX))
}

/// Whether a layer is moved by the multiplane on cut (scene, cut): it's off the drawing's
/// plane and the cut's camera moves.
pub fn parallax_moves(s: &State, cut: (usize, usize), layer: u32) -> bool {
    (depth_of(s, layer) - 1.0).abs() > 1e-3 && super::frames::cuts::camera_moves(s, cut.0, cut.1)
}

/// How the multiplane moves a layer at `time` on cut (scene, cut): as the camera moves from
/// its first key, a layer `d` times as far as the drawing moves `1 / d` as much on screen;
/// the camera moving in (a truck, not a lens's zoom) grows each layer by how near it is
/// (`d / (z (d − 1) + 1)` for a zoom of `z`). As a motion of the layer on the canvas: the
/// camera's frame then shows it so. None: it doesn't move.
pub fn parallax(s: &State, cut: (usize, usize), layer: u32, time: f32) -> Option<Motion> {
    if !parallax_moves(s, cut, layer) {
        return None;
    }
    let c = s.cuts.scenes.get(cut.0)?.cuts.get(cut.1)?;
    let (dw, dh) = (s.view.doc_w, s.view.doc_h);
    let r = super::frames::cuts::Camera::of(Some(c.camera_keys.first()?.cam), dw, dh);
    let now = super::frames::cuts::moved_camera(s, cut.0, cut.1, time as f64);
    let d = depth_of(s, layer) as f64;
    let (rx, ry) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (mx, my) = (now.x + now.w / 2.0 - rx, now.y + now.h / 2.0 - ry);
    let z = r.w / now.w.max(1.0);
    // (g: how much of the camera's move the layer seems to make; k: its size on the canvas)
    let (g, k) = if c.lens {
        (1.0 / d, 1.0)
    } else {
        let den = (z * (d - 1.0) + 1.0).max(0.1);
        (1.0 / den, d / den)
    };
    // where the canvas's point p shows: c + Δ + k (p − c − Δ g), as a motion about the
    // canvas's middle
    let (cx, cy) = (dw as f64 / 2.0, dh as f64 / 2.0);
    let dx = rx + mx - k * (rx + mx * g) - cx + k * cx;
    let dy = ry + my - k * (ry + my * g) - cy + k * cy;
    let m = Motion {
        opacity: 1.0,
        dx: dx as f32,
        dy: dy as f32,
        scale: k as f32,
        angle: 0.0,
        blur: 0.0,
    };
    (!m.is_none()).then_some(m)
}

/// A live take (#405, as Procreate Dreams' performance recording): while the cut plays,
/// the pen held on the canvas moves the layer, and every frame it passes gets a key where
/// the pen has it. Moving the pen is the timing: no keys to place by hand. Holding Shift
/// sizes it instead (up: bigger) and Alt turns it (right: clockwise); a change of key
/// mid-take carries on from where the layer is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Live {
    pub layer: u32,
    /// where the pen was when this part of the take began, and where it is now (canvas px)
    pub from: (f32, f32),
    pub at: (f32, f32),
    /// the layer's place, size and turn when this part began
    pub base: Look,
    /// what the pen does now
    pub does: LiveDoes,
}

/// What a live take's pen does to the layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveDoes {
    Move,
    Size,
    Turn,
}

/// The properties a live take records: across, down, size, turn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub angle: f32,
}

/// Pen px up for the layer to double in size in a live take.
const LIVE_DOUBLE_PX: f32 = 150.0;
/// Degrees a live take turns the layer for each pen px across.
const LIVE_DEG_PER_PX: f32 = 0.5;

impl Live {
    /// The look where the pen has the layer now.
    pub fn look(&self) -> Look {
        let (dx, dy) = (self.at.0 - self.from.0, self.at.1 - self.from.1);
        let b = self.base;
        match self.does {
            LiveDoes::Move => Look {
                x: b.x + dx,
                y: b.y + dy,
                ..b
            },
            LiveDoes::Size => Look {
                scale: (b.scale * 2f32.powf(-dy / LIVE_DOUBLE_PX)).clamp(0.1, 4.0),
                ..b
            },
            LiveDoes::Turn => Look {
                angle: b.angle - dx * LIVE_DEG_PER_PX,
                ..b
            },
        }
    }

    /// The pen now does `does`: from here on, from where the layer is.
    pub fn switch(&mut self, does: LiveDoes) {
        if does != self.does {
            self.base = self.look();
            self.from = self.at;
            self.does = does;
        }
    }
}

/// What the keys held say a live take's pen does: Shift sizes, Alt turns, else it moves.
fn live_does(s: &State) -> LiveDoes {
    if s.tooling.shift {
        LiveDoes::Size
    } else if s.tooling.alt {
        LiveDoes::Turn
    } else {
        LiveDoes::Move
    }
}

/// The frame on show keyed where the pen has the layer in a live take: its place, size and
/// turn as the pen has them, its opacity and blur as its keys have them there, an even ease
/// to the next (the next frame's key gives the timing).
pub fn live_key(s: &mut State, l: &Live) {
    let frame = s.frame;
    let look = l.look();
    let keys = s.motion.entry(l.layer).or_default();
    let m = motion_at(keys, frame);
    let mut k = keys
        .iter()
        .find(|k| k.frame == frame)
        .cloned()
        .unwrap_or_else(|| {
            let mut k = MotionKey::plain(frame, m.opacity, (look.x, look.y), 1.0, 0.0, "linear");
            k.blur = m.blur;
            k
        });
    (k.x, k.y, k.scale, k.angle) = (look.x, look.y, look.scale, look.angle);
    k.ease = "linear".into();
    k.curve = None;
    k.path_in = None;
    k.path_out = None;
    k.fix_shape();
    set_key(keys, k);
}

/// A take ends: its keys are one undo step, counted for practice.
fn live_end(e: &mut Engine, s: &mut State) {
    if let Some(l) = e.motion_live.take() {
        live_key(s, &l);
        s.motion_recording = false;
        s.motion_held = false;
        s.motion_live_takes += 1;
    }
}

/// The painter shows each layer moved as its keys say at the frame on show (and layers
/// whose keys went, as they are). A live take keys each frame it plays through, the pen
/// held still or not.
pub fn show(e: &mut Engine, s: &mut State) {
    if let Some(mut l) = e.motion_live {
        if s.motion_ui == Some(l.layer) && s.motion_live {
            l.switch(live_does(s));
            e.motion_live = Some(l);
            if s.playing {
                live_key(s, &l);
            }
        } else {
            // (the card closed or the take switched off mid-take: it ends there)
            live_end(e, s);
        }
    }
    follow_card(e, s);
    let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
    for id in ids {
        let m = moves(s, id).then(|| world_motion(s, id, s.frame as f32));
        e.painter.set_layer_motion(id, m);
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
    /// the frame whose parents' motion the pen is read back through (a layer carried by
    /// a parent: its path shows where it's carried)
    pub via: Option<u32>,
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
    // a live take: armed in the card and playing, a press anywhere on the canvas moves the
    // layer from where it is
    if let Some(mut l) = e.motion_live {
        l.switch(live_does(s));
        l.at = p;
        e.motion_live = Some(l);
        if phase == Phase::Up {
            live_end(e, s);
        } else {
            live_key(s, &l);
        }
        return true;
    }
    if phase == Phase::Down
        && s.motion_live
        && s.playing
        && let Some(layer) = s.motion_ui
    {
        let m = motion_at(s.motion.get(&layer).map_or(&[][..], |k| &k[..]), s.frame);
        let l = Live {
            layer,
            from: p,
            at: p,
            base: Look {
                x: m.dx,
                y: m.dy,
                scale: m.scale,
                angle: m.angle,
            },
            does: live_does(s),
        };
        // (one undo step when the pen comes up)
        s.motion_held = true;
        s.motion_recording = true;
        e.motion_live = Some(l);
        live_key(s, &l);
        return true;
    }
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
            // (carried by a parent: the pen read back through the parents' motion on the
            // frame of the nearest point of the path as it shows)
            let via = carried_frame(s, layer, &keys, anchor, p);
            let p = to_own(s, layer, via, p);
            let Some(grab) = grab_at(&keys, anchor, p, reach) else {
                return false;
            };
            e.motion_drag = Some(Drag {
                layer,
                grab,
                last: p,
                moved: false,
                via,
            });
            true
        }
        Phase::Move => {
            let Some(mut d) = e.motion_drag else {
                return false;
            };
            let p = to_own(s, d.layer, d.via, p);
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
/// from key number `key` to the next bent by those handles), `Motion: straight <key>`,
/// `Motion: turn <frame> <degrees>`, `Motion: blur <frame> <px>`; and parents and pivots
/// (`parent_action`).
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Motion: ") else {
        return false;
    };
    let w: Vec<&str> = rest.split_whitespace().collect();
    if matches!(w.first().copied(), Some("parent" | "pivot" | "peg")) {
        return parent_action(e, s, &w);
    }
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
        Some("turn") => {
            // a key's turn (S23-T08): `Motion: turn <frame> <degrees>`
            let (Some(f), Some(deg)) = (n(1), n(2)) else {
                return false;
            };
            let frame = (f.max(1.0) as u32) - 1;
            let mut k = keys
                .iter()
                .find(|k| k.frame == frame)
                .cloned()
                .unwrap_or_else(|| MotionKey::plain(frame, 1.0, (0.0, 0.0), 1.0, 0.0, "linear"));
            k.angle = deg;
            set_key(keys, k);
        }
        Some("blur") => {
            // a key's blur (#405): `Motion: blur <frame> <px>`
            let (Some(f), Some(px)) = (n(1), n(2)) else {
                return false;
            };
            let frame = (f.max(1.0) as u32) - 1;
            let mut k = keys
                .iter()
                .find(|k| k.frame == frame)
                .cloned()
                .unwrap_or_else(|| MotionKey::plain(frame, 1.0, (0.0, 0.0), 1.0, 0.0, "linear"));
            k.blur = px.clamp(0.0, brush::style::BLUR_MAX);
            set_key(keys, k);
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

// ---- parents and pivots (S23-T08) ----

/// Where `p` goes with a motion on a `w` × `h` canvas (as the painter moves a layer).
pub fn apply_motion(m: &Motion, (w, h): (f32, f32), p: (f32, f32)) -> (f32, f32) {
    let c = (w / 2.0, h / 2.0);
    let (s, co) = m.angle.to_radians().sin_cos();
    let (ux, uy) = (p.0 - c.0, p.1 - c.1);
    // (anticlockwise on screen, y down)
    (
        c.0 + m.dx + m.scale * (ux * co + uy * s),
        c.1 + m.dy + m.scale * (-ux * s + uy * co),
    )
}

/// Where a point came from before a motion (the motion undone).
pub fn unapply_motion(m: &Motion, (w, h): (f32, f32), q: (f32, f32)) -> (f32, f32) {
    let c = (w / 2.0, h / 2.0);
    let (s, co) = m.angle.to_radians().sin_cos();
    let k = 1.0 / m.scale.max(1e-4);
    let (ux, uy) = (q.0 - c.0 - m.dx, q.1 - c.1 - m.dy);
    (c.0 + k * (ux * co - uy * s), c.1 + k * (ux * s + uy * co))
}

/// A parent's motion, then a child's on top: one motion (a turn, a size and a shift
/// carried by another are still a turn, a size and a shift).
pub fn compose(parent: &Motion, child: &Motion) -> Motion {
    let (s, co) = parent.angle.to_radians().sin_cos();
    let (x, y) = (child.dx, child.dy);
    Motion {
        opacity: (parent.opacity * child.opacity).clamp(0.0, 1.0),
        dx: parent.dx + parent.scale * (x * co + y * s),
        dy: parent.dy + parent.scale * (-x * s + y * co),
        scale: parent.scale * child.scale,
        angle: parent.angle + child.angle,
        // (a blurred parent blurs what it carries: the softer of the two)
        blur: parent.blur.max(child.blur),
    }
}

/// A layer's own motion at a time, turning and sizing about its pivot (none: the canvas's
/// middle, as ever).
pub fn own_motion(s: &State, layer: u32, time: f32) -> Motion {
    let keys = s.motion.get(&layer).map_or(&[][..], |k| &k[..]);
    let m = motion_at_time(keys, time);
    let Some(&p) = s.pivots.get(&layer) else {
        return m;
    };
    // about the pivot: q = p + d + sR(x − p) = c + [d + (p − c) − sR(p − c)] + sR(x − c)
    let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let r = apply_motion(
        &Motion {
            dx: 0.0,
            dy: 0.0,
            ..m
        },
        (w, h),
        p,
    );
    Motion {
        dx: m.dx + p.0 - r.0,
        dy: m.dy + p.1 - r.1,
        ..m
    }
}

/// A layer's parents, nearest first (a loop, or more than 32 deep, stops there).
pub fn ancestors(s: &State, layer: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut at = layer;
    while let Some(&p) = s.parents.get(&at) {
        if p == layer || out.contains(&p) || out.len() >= 32 {
            break;
        }
        out.push(p);
        at = p;
    }
    out
}

/// Whether a layer moves at all: its own keys, or a parent's, or the multiplane as the
/// open cut's camera moves.
pub fn moves(s: &State, layer: u32) -> bool {
    moves_in(s, (s.cuts.scene, s.cuts.cut), layer)
}

/// [`moves`] on cut (scene, cut).
pub fn moves_in(s: &State, cut: (usize, usize), layer: u32) -> bool {
    let has = |l: u32| s.motion.get(&l).is_some_and(|k| !k.is_empty());
    has(layer) || ancestors(s, layer).into_iter().any(has) || parallax_moves(s, cut, layer)
}

/// A layer as it shows at a time: its parents' motions carrying its own, all of it moved
/// by the multiplane as the open cut's camera moves.
pub fn world_motion(s: &State, layer: u32, time: f32) -> Motion {
    world_motion_in(s, (s.cuts.scene, s.cuts.cut), layer, time)
}

/// [`world_motion`] on cut (scene, cut).
pub fn world_motion_in(s: &State, cut: (usize, usize), layer: u32, time: f32) -> Motion {
    let chain = ancestors(s, layer);
    let mut m = Motion::NONE;
    for l in chain.iter().rev() {
        m = compose(&m, &own_motion(s, *l, time));
    }
    let m = compose(&m, &own_motion(s, layer, time));
    match parallax(s, cut, layer, time) {
        Some(p) => compose(&p, &m),
        None => m,
    }
}

/// A layer's keys as an exporter that knows nothing of parents and pivots wants them:
/// its own, or (with a parent or a pivot) one on every frame of the cut, as it shows.
pub fn effective_keys(s: &State, layer: u32) -> Vec<MotionKey> {
    let own = s.motion.get(&layer).cloned().unwrap_or_default();
    if !s.parents.contains_key(&layer) && !s.pivots.contains_key(&layer) {
        return own;
    }
    if !moves(s, layer) {
        return Vec::new();
    }
    (0..s.frames.max(1))
        .take(ppstudio::MOTION_KEYS_MAX)
        .map(|f| {
            let m = world_motion(s, layer, f as f32);
            MotionKey::plain(f, m.opacity, (m.dx, m.dy), m.scale, m.angle, "linear")
        })
        .collect()
}

/// Whether making `parent` the parent of `child` would make a loop.
pub fn would_loop(s: &State, child: u32, parent: u32) -> bool {
    parent == child || ancestors(s, parent).contains(&child)
}

/// The parents' and pivots' actions: `Motion: parent <child> <parent>|none`, `Motion: pivot
/// <layer> <x> <y>|none`, `Motion: peg [<layer>]` (an empty layer to carry it, else the
/// active one).
fn parent_action(e: &mut Engine, s: &mut State, w: &[&str]) -> bool {
    // a layer: its painter id, "active", or "#n" (the n-th on the timeline, as Help's
    // previews and recorded actions name them)
    let active = s.sheet.tracks.get(s.active_layer).map(|t| t.layer);
    let layer_of = |v: &str| -> Option<f32> {
        if v == "active" {
            return active.map(|l| l as f32);
        }
        if let Some(i) = v.strip_prefix('#') {
            return s
                .sheet
                .tracks
                .get(i.parse::<usize>().ok()?)
                .map(|t| t.layer as f32);
        }
        v.parse::<f32>().ok()
    };
    // the layer named at word `i`; the number at word `i`
    let lay = |i: usize| w.get(i).and_then(|v| layer_of(v)).map(|v| v as u32);
    let num = |i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok());
    match w.first().copied() {
        Some("parent") => {
            let Some(child) = lay(1) else {
                return false;
            };
            match lay(2) {
                Some(p) if !would_loop(s, child, p) => {
                    s.parents.insert(child, p);
                }
                Some(_) => {
                    s.project.note =
                        "That layer is carried by this one: it can't carry it too.".into()
                }
                None => {
                    s.parents.remove(&child);
                }
            }
        }
        Some("pivot") => {
            let Some(layer) = lay(1) else {
                return false;
            };
            match (num(2), num(3)) {
                (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
                    s.pivots.insert(layer, (x, y));
                }
                _ => {
                    s.pivots.remove(&layer);
                }
            }
        }
        Some("peg") => {
            // an empty layer, named a peg, carrying the layer given (or the active one)
            let child = lay(1).unwrap_or_else(|| e.painter.active_layer());
            e.apply(s, &crate::state::Action::NewLayer);
            let peg = e.painter.active_layer();
            if peg == child {
                return true;
            }
            let k = s
                .layers
                .iter()
                .filter(|l| l.name.starts_with("Peg"))
                .count()
                + 1;
            if let Some(pl) = e.painter.layers().iter().find(|l| l.id == peg) {
                let mut props = pl.props.clone();
                props.name = format!("Peg {k}");
                e.painter.set_layer_props(peg, props, false);
            }
            if !would_loop(s, child, peg) {
                if let Some(&old) = s.parents.get(&child) {
                    s.parents.insert(peg, old);
                }
                s.parents.insert(child, peg);
            }
            s.motion_ui = Some(peg);
        }
        _ => return false,
    }
    true
}

/// Presses on the canvas for the pivot (the motion card open): placing it, or dragging
/// its mark. Whether it took the press.
pub fn pivot_pointer(e: &mut Engine, s: &mut State, phase: super::Phase, p: (f32, f32)) -> bool {
    use super::Phase;
    let Some(layer) = s.motion_ui else {
        return false;
    };
    let wh = (s.view.doc_w as f32, s.view.doc_h as f32);
    // a point on screen, in the layer's own (unmoved) place
    let own =
        |s: &State, q: (f32, f32)| unapply_motion(&world_motion(s, layer, s.frame as f32), wh, q);
    match phase {
        Phase::Down => {
            if s.pivot_pick {
                let q = own(s, p);
                s.actions.push(crate::state::Action::Other(format!(
                    "Motion: pivot {layer} {:.2} {:.2}",
                    q.0, q.1
                )));
                s.pivot_pick = false;
                return true;
            }
            let Some(&pv) = s.pivots.get(&layer) else {
                return false;
            };
            let shown = apply_motion(&world_motion(s, layer, s.frame as f32), wh, pv);
            let reach = 12.0 / s.view.zoom.max(0.01);
            if (shown.0 - p.0).hypot(shown.1 - p.1) > reach {
                return false;
            }
            e.pivot_drag = Some(layer);
            true
        }
        Phase::Move => {
            if e.pivot_drag != Some(layer) {
                return false;
            }
            // (the layer stays where it shows while its pivot moves under it: the pivot
            // alone moves, so a turn keyed later turns about the new place)
            let q = own(s, p);
            s.pivots.insert(layer, q);
            true
        }
        Phase::Up => e.pivot_drag.take().is_some(),
    }
}

// ---- the motion path where a parent carries it (S23-T08 follow-up) ----

/// What carries a layer at a time: its parents' motion together (None: no parent moves).
pub fn carrier(s: &State, layer: u32, time: f32) -> Option<Motion> {
    let &p = s.parents.get(&layer)?;
    moves(s, p).then(|| world_motion(s, p, time))
}

/// The motion path as it shows: where the parents carry each frame's point, key and
/// handle (no parent: as [`path_view`]).
pub fn path_view_shown(s: &State, layer: u32, keys: &[MotionKey], anchor: (f32, f32)) -> PathView {
    let own = path_view(keys, anchor);
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return own;
    };
    if carrier(s, layer, first.frame as f32).is_none() {
        return own;
    }
    let wh = (s.view.doc_w as f32, s.view.doc_h as f32);
    let carry = |t: f32, q: (f32, f32)| match carrier(s, layer, t) {
        Some(m) => apply_motion(&m, wh, q),
        None => q,
    };
    let at = |t: f32| {
        let m = motion_at_time(keys, t);
        carry(t, (anchor.0 + m.dx, anchor.1 + m.dy))
    };
    let mut v = PathView {
        ticks: (first.frame..=last.frame).map(|f| at(f as f32)).collect(),
        keys: own
            .keys
            .iter()
            .map(|(f, q)| (*f, carry(*f as f32, *q)))
            .collect(),
        ..PathView::default()
    };
    for (i, q, hin, hout) in &own.handles {
        let t = keys[*i].frame as f32;
        v.handles.push((
            *i,
            carry(t, *q),
            hin.map(|h| carry(t, h)),
            hout.map(|h| carry(t, h)),
        ));
    }
    // (the line through where it is a quarter frame at a time: carried, a bent stretch
    // goes where the parent takes it)
    let steps = ((last.frame - first.frame) * 4).clamp(1, 4000);
    v.line = (0..=steps)
        .map(|k| {
            at(first.frame as f32 + (last.frame - first.frame) as f32 * k as f32 / steps as f32)
        })
        .collect();
    v
}

/// The frame a press on a carried layer's path belongs to: the nearest frame's point, key
/// or handle as it shows (None: not carried).
fn carried_frame(
    s: &State,
    layer: u32,
    keys: &[MotionKey],
    anchor: (f32, f32),
    p: (f32, f32),
) -> Option<u32> {
    let first = keys.first()?;
    carrier(s, layer, first.frame as f32)?;
    let v = path_view_shown(s, layer, keys, anchor);
    let d = |q: (f32, f32)| (q.0 - p.0).hypot(q.1 - p.1);
    let mut best: Option<(f32, u32)> = None;
    let mut take = |dist: f32, f: u32| {
        if best.is_none_or(|b| dist < b.0) {
            best = Some((dist, f));
        }
    };
    for (i, q) in v.ticks.iter().enumerate() {
        take(d(*q), first.frame + i as u32);
    }
    for (i, q, hin, hout) in &v.handles {
        let f = keys[*i].frame;
        take(d(*q), f);
        for h in [hin, hout].into_iter().flatten() {
            take(d(*h), f);
        }
    }
    best.map(|b| b.1)
}

/// A point on screen in a carried layer's own place on frame `via` (not carried: as it is).
fn to_own(s: &State, layer: u32, via: Option<u32>, p: (f32, f32)) -> (f32, f32) {
    let wh = (s.view.doc_w as f32, s.view.doc_h as f32);
    match via.and_then(|f| carrier(s, layer, f as f32)) {
        Some(m) => unapply_motion(&m, wh, p),
        None => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 0.05
    }

    #[test]
    fn a_parent_then_a_child_is_one_motion() {
        let wh = (400.0, 300.0);
        let p = Motion {
            opacity: 0.8,
            dx: 30.0,
            dy: -12.0,
            scale: 1.5,
            angle: 35.0,
            blur: 0.0,
        };
        let c = Motion {
            opacity: 0.5,
            dx: -7.0,
            dy: 21.0,
            scale: 0.7,
            angle: -80.0,
            blur: 0.0,
        };
        let both = compose(&p, &c);
        for q in [(0.0, 0.0), (123.0, 45.0), (390.0, 280.0)] {
            let a = apply_motion(&both, wh, q);
            let b = apply_motion(&p, wh, apply_motion(&c, wh, q));
            assert!(near(a, b), "{a:?} {b:?}");
            assert!(near(unapply_motion(&both, wh, a), q));
        }
        assert!((both.opacity - 0.4).abs() < 1e-6);
        // the painter's own reading of a motion agrees (a point back through it)
        let m = Motion {
            dx: 10.0,
            dy: 0.0,
            angle: 90.0,
            ..Motion::NONE
        };
        // a quarter turn anticlockwise on screen: right of the middle goes up
        assert!(near(apply_motion(&m, wh, (300.0, 150.0)), (210.0, 50.0)));
    }

    #[test]
    fn a_live_take_keys_every_frame_it_plays_through_where_the_pen_has_the_layer() {
        use crate::shell::engine::Phase;
        let mut s = State::demo();
        s.view.doc_w = 400;
        s.view.doc_h = 300;
        s.frames = 25;
        let mut e = Engine::new(400, 300);
        let layer = 903u32;
        s.motion_ui = Some(layer);
        // not armed, or not playing: a press is the path's as ever (nothing here to grab)
        s.playing = true;
        assert!(!path_pointer(&mut e, &mut s, Phase::Down, (100.0, 100.0)));
        s.motion_live = true;
        s.playing = false;
        assert!(!path_pointer(&mut e, &mut s, Phase::Down, (100.0, 100.0)));
        // armed and playing: the press starts a take, keyed on the frame it's on
        s.playing = true;
        s.frame = 2;
        assert!(path_pointer(&mut e, &mut s, Phase::Down, (100.0, 100.0)));
        assert!(s.motion_recording && s.motion_held);
        assert_eq!(s.motion[&layer].len(), 1);
        // the pen moves 30 px right as it plays on: that frame's key is 30 px right
        s.frame = 3;
        assert!(path_pointer(&mut e, &mut s, Phase::Move, (130.0, 100.0)));
        // held still while two more frames play: each still gets its key
        s.frame = 4;
        show(&mut e, &mut s);
        s.frame = 5;
        show(&mut e, &mut s);
        assert!(path_pointer(&mut e, &mut s, Phase::Up, (130.0, 110.0)));
        let keys = &s.motion[&layer];
        let frames: Vec<u32> = keys.iter().map(|k| k.frame).collect();
        assert_eq!(frames, [2, 3, 4, 5]);
        assert!(near((keys[0].x, keys[0].y), (0.0, 0.0)));
        assert!(near((keys[1].x, keys[1].y), (30.0, 0.0)));
        assert!(near((keys[2].x, keys[2].y), (30.0, 0.0)));
        // (let go 10 px lower: the last frame's key is where the pen came up)
        assert!(near((keys[3].x, keys[3].y), (30.0, 10.0)));
        assert!(keys.iter().all(|k| k.ease == "linear"));
        assert!(!s.motion_recording && !s.motion_held);
        assert_eq!(s.motion_live_takes, 1);
        // a second take starts from where the layer is: it adds to it, not jumps back
        s.frame = 5;
        assert!(path_pointer(&mut e, &mut s, Phase::Down, (0.0, 0.0)));
        s.frame = 6;
        assert!(path_pointer(&mut e, &mut s, Phase::Move, (0.0, 20.0)));
        // the card closed mid-take: it ends there
        s.motion_ui = None;
        show(&mut e, &mut s);
        assert!(e.motion_live.is_none() && !s.motion_recording);
        let last = s.motion[&layer].last().unwrap();
        assert_eq!(last.frame, 6);
        assert!(near((last.x, last.y), (30.0, 30.0)));
        assert_eq!(s.motion_live_takes, 2);
        // Shift sizes and Alt turns, each carrying on from where the layer is
        let layer2 = 904u32;
        s.motion_ui = Some(layer2);
        s.frame = 0;
        assert!(path_pointer(&mut e, &mut s, Phase::Down, (50.0, 50.0)));
        s.frame = 1;
        assert!(path_pointer(&mut e, &mut s, Phase::Move, (60.0, 50.0)));
        s.tooling.shift = true;
        s.frame = 2;
        // 150 px up: twice the size; the place stays where the move left it
        assert!(path_pointer(&mut e, &mut s, Phase::Move, (60.0, -100.0)));
        s.tooling.shift = false;
        s.tooling.alt = true;
        s.frame = 3;
        // 20 px right: turned 10° clockwise
        assert!(path_pointer(&mut e, &mut s, Phase::Up, (80.0, -100.0)));
        s.tooling.alt = false;
        let k = &s.motion[&layer2];
        assert!(near((k[1].x, k[1].y), (10.0, 0.0)));
        assert!((k[2].scale - 2.0).abs() < 1e-3 && near((k[2].x, k[2].y), (10.0, 0.0)));
        assert!((k[3].angle + 10.0).abs() < 1e-3 && (k[3].scale - 2.0).abs() < 1e-3);
    }

    #[test]
    fn a_carried_layers_path_shows_and_drags_where_it_is_carried() {
        use crate::shell::engine::Phase;
        let mut s = State::demo();
        s.view.doc_w = 400;
        s.view.doc_h = 300;
        s.frames = 25;
        let mut e = Engine::new(400, 300);
        let (body, hand) = (901u32, 902u32);
        // the body slides 100 px down; the hand, carried, goes 200 px right on its own
        let down = |frame, y| MotionKey {
            y,
            ..key(frame, 0.0, "linear")
        };
        s.motion.insert(body, vec![down(0, 0.0), down(24, 100.0)]);
        s.motion
            .insert(hand, vec![key(0, 0.0, "linear"), key(24, 200.0, "linear")]);
        s.parents.insert(hand, body);
        let anchor = (50.0, 50.0);
        let keys = s.motion[&hand].clone();
        let v = path_view_shown(&s, hand, &keys, anchor);
        // each frame's point where it shows: across by its own keys, down by the body's
        assert!(near(v.ticks[12], (150.0, 100.0)), "{:?}", v.ticks[12]);
        assert!(near(v.keys[1].1, (250.0, 150.0)));
        // the line runs through them (a diagonal, not the flat own path)
        assert!(v.line.iter().any(|q| near(*q, (150.0, 100.0))));
        // without a parent: as ever
        let mut alone = s.clone();
        alone.parents.clear();
        assert!(near(
            path_view_shown(&alone, hand, &keys, anchor).ticks[12],
            (150.0, 50.0)
        ));
        // a press on the last key as it shows grabs it; a drag moves it by as much in its
        // own place (the body doesn't turn: the same)
        s.motion_ui = Some(hand);
        s.motion_anchor = Some((hand, anchor));
        assert!(path_pointer(&mut e, &mut s, Phase::Down, (250.0, 150.0)));
        assert_eq!(e.motion_drag.map(|d| d.grab), Some(Grab::Key(1)));
        assert!(path_pointer(&mut e, &mut s, Phase::Move, (260.0, 170.0)));
        assert!(path_pointer(&mut e, &mut s, Phase::Up, (260.0, 170.0)));
        let k = &s.motion[&hand][1];
        assert!(
            (k.x - 210.0).abs() < 0.01 && (k.y - 20.0).abs() < 0.01,
            "{} {}",
            k.x,
            k.y
        );
        // a turning parent: the pen is read back through its turn
        let turn = |frame, angle| MotionKey {
            angle,
            ..key(frame, 0.0, "linear")
        };
        s.motion.insert(body, vec![turn(0, 0.0), turn(24, 90.0)]);
        let keys = s.motion[&hand].clone();
        let v = path_view_shown(&s, hand, &keys, anchor);
        let shown = v.keys[1].1;
        assert!(path_pointer(&mut e, &mut s, Phase::Down, shown));
        assert_eq!(e.motion_drag.map(|d| d.grab), Some(Grab::Key(1)));
        // (turned a quarter anticlockwise, the body's own "down" points right on screen:
        // a drag right moves the key down in its own place)
        assert!(path_pointer(
            &mut e,
            &mut s,
            Phase::Move,
            (shown.0 + 10.0, shown.1)
        ));
        path_pointer(&mut e, &mut s, Phase::Up, (shown.0 + 10.0, shown.1));
        let k2 = &s.motion[&hand][1];
        assert!(
            (k2.x - 210.0).abs() < 0.01 && (k2.y - 30.0).abs() < 0.01,
            "{} {}",
            k2.x,
            k2.y
        );
    }

    #[test]
    fn a_car_body_carries_its_wheels_which_keep_their_own_turn_keys() {
        let mut s = State::demo();
        s.view.doc_w = 400;
        s.view.doc_h = 300;
        s.frames = 25;
        let (body, wheel) = (901u32, 902u32);
        // the body drives 200 px right over a second; the wheel only turns (two full turns
        // clockwise), about its axle
        s.motion
            .insert(body, vec![key(0, 0.0, "linear"), key(24, 200.0, "linear")]);
        let turn = |frame, angle| MotionKey {
            angle,
            ..key(frame, 0.0, "linear")
        };
        s.motion.insert(wheel, vec![turn(0, 0.0), turn(24, -720.0)]);
        s.parents.insert(wheel, body);
        s.pivots.insert(wheel, (150.0, 200.0));
        let wh = (400.0, 300.0);
        let at = |s: &State, f: u32, p: (f32, f32)| {
            apply_motion(&world_motion(s, wheel, f as f32), wh, p)
        };
        // the axle goes with the body
        assert!(near(at(&s, 12, (150.0, 200.0)), (250.0, 200.0)));
        assert!(near(at(&s, 24, (150.0, 200.0)), (350.0, 200.0)));
        // an eighth of the way: a quarter turn clockwise: the top of the wheel at its right
        assert!(near(at(&s, 3, (150.0, 180.0)), (195.0, 200.0)));
        // a quarter of the way: half a turn: the top of the wheel at the bottom
        assert!(
            near(at(&s, 6, (150.0, 180.0)), (200.0, 220.0)),
            "{:?}",
            at(&s, 6, (150.0, 180.0))
        );
        // the keys: the body's one move, the wheel's turns, untouched
        assert_eq!(s.motion[&wheel][1].x, 0.0);
        assert_eq!(s.motion[&body].len(), 2);
        // a child with no keys of its own goes with its parent too
        let hub = 903u32;
        s.parents.insert(hub, body);
        assert!(moves(&s, hub));
        let all = motions_at(&s, 12);
        let hub_m = all.iter().find(|(l, _)| *l == hub).unwrap().1;
        assert!((hub_m.dx - 100.0).abs() < 1e-3);
        // a loop isn't allowed
        assert!(would_loop(&s, body, wheel));
        assert!(!would_loop(&s, hub, wheel));
        // exporters that know no parents get the wheel as it shows, frame by frame
        let baked = effective_keys(&s, wheel);
        assert_eq!(baked.len(), 25);
        let m = motion_at(&baked, 12);
        let w = world_motion(&s, wheel, 12.0);
        assert!((m.dx - w.dx).abs() < 1e-3 && (m.angle - w.angle).abs() < 1e-3);
        // and the body, with neither, its own keys
        assert_eq!(effective_keys(&s, body), s.motion[&body]);
    }

    #[test]
    fn parents_pivots_and_pegs_from_actions_with_undo() {
        use crate::state::Action;
        use std::time::Instant;
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let ls: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
        let (body, wheel) = (ls[0], ls[1]);
        let act = |e: &mut Engine, s: &mut State, n: String| {
            e.apply(s, &Action::Other(n));
            e.tick(s, Instant::now());
        };
        act(&mut e, &mut s, format!("Motion: parent {wheel} {body}"));
        assert_eq!(s.parents.get(&wheel), Some(&body));
        // the other way round would loop: refused
        act(&mut e, &mut s, format!("Motion: parent {body} {wheel}"));
        assert!(!s.parents.contains_key(&body));
        act(&mut e, &mut s, format!("Motion: pivot {wheel} 150 200"));
        assert_eq!(s.pivots.get(&wheel), Some(&(150.0, 200.0)));
        // a peg: a new empty layer carrying the wheel, itself carried by the body
        let before = s.sheet.tracks.len();
        act(&mut e, &mut s, format!("Motion: peg {wheel}"));
        assert_eq!(s.sheet.tracks.len(), before + 1);
        let peg = s.parents[&wheel];
        assert_ne!(peg, body);
        assert_eq!(s.parents.get(&peg), Some(&body));
        let pi = s.sheet.tracks.iter().position(|t| t.layer == peg).unwrap();
        assert!(
            s.layers[pi].name.starts_with("Peg"),
            "{}",
            s.layers[pi].name
        );
        // undo takes the parent back off, step by step
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.parents.get(&wheel), Some(&body), "the peg undone");
        assert!(!s.pivots.contains_key(&wheel), "the pivot undone");
        act(&mut e, &mut s, format!("Motion: parent {wheel} none"));
        assert!(!s.parents.contains_key(&wheel));
        act(&mut e, &mut s, format!("Motion: pivot {wheel} none"));
        assert!(!s.pivots.contains_key(&wheel));
    }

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
            blur: 0.0,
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
