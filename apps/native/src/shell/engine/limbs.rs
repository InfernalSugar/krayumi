//! A rig's limbs and shapes, over the bones ([`super::bones`]):
//!
//! - **Reaching:** a bone's end dragged and the bones it hangs from turn to follow (a hand
//!   and its arm). Two bones are solved exactly from the triangle they make (the law of
//!   cosines); a longer chain a joint at a time from the tip, over and over (cyclic
//!   coordinate descent, Wang & Chen 1991). Only angles change: out of reach, the limb
//!   straightens towards the point and stops there. (Stretching is a bone's own setting,
//!   never part of reaching.)
//! - **Planting:** a bone's end held at a spot from one frame to another while the body
//!   moves over it (a foot on the floor), its limb solved as when it's dragged.
//! - **Shapes on sliders:** a slider also moves deformers' points, by as much as was saved
//!   at the spots either side of its value, straight between them.
//! - **Sliders moved by a bone:** a slider's value read off a bone's own turn, so a bent
//!   elbow brings its corrected shape with it (driven keys; pose space deformation, Lewis,
//!   Cordner and Fong 2000, in one dimension).
//! - **Wind** pushes the springy bones one way, stronger and weaker in gusts that travel
//!   along with it.

pub use ppstudio::{Plant, SliderDriver, SliderShape, StretchKey, Wind};

use super::bones::{Bone, Placed, PoseSlider, pose_full, slider_value, tail};

type P = (f32, f32);

/// The shortest and longest a bone goes (as many times its own length).
pub const STRETCH_MIN: f32 = 0.25;
pub const STRETCH_MAX: f32 = 4.0;
/// The frames a planted end takes to come free after it's let go, so it doesn't jump.
pub const LET_GO: f32 = 4.0;

fn wrap(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

fn angle(a: P, b: P) -> f32 {
    (b.1 - a.1).atan2(b.0 - a.0)
}

fn dist(a: P, b: P) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

fn cross(a: P, b: P) -> f32 {
    a.0 * b.1 - a.1 * b.0
}

/// The bones that turn when bone `end`'s end is dragged: itself first, then those it hangs
/// from, `most` at most, up to one that `stop` says isn't posed by hand (a springy bone).
pub fn chain(bones: &[Bone], end: usize, most: usize, stop: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = Some(end);
    while let Some(i) = at {
        if i >= bones.len() || out.len() >= most || stop(i) {
            break;
        }
        out.push(i);
        at = bones[i].parent;
    }
    out
}

/// The turns that bring the end of `chain`'s first bone to `target` (as near as it
/// reaches), from the pose `turns`: the limb keeps bending the way it does.
pub fn reach(
    bones: &[Bone],
    turns: &[f32],
    lengths: &[f32],
    shift: P,
    chain: &[usize],
    target: P,
) -> Vec<f32> {
    let mut t: Vec<f32> = (0..bones.len())
        .map(|i| turns.get(i).copied().unwrap_or(0.0))
        .collect();
    let Some(&end) = chain.first().filter(|i| **i < bones.len()) else {
        return t;
    };
    let placed = |t: &[f32]| pose_full(bones, t, lengths, shift);
    if let [i, p] = *chain {
        let pl = placed(&t);
        let (s, e, q) = (pl[p].head, pl[i].head, tail(&bones[i], &pl[i]));
        let (l1, l2) = (dist(s, e), dist(e, q));
        if l1 > 1e-3 && l2 > 1e-3 {
            // which way the joint bends: as it does now, else as it was drawn
            let bend = |s: P, e: P, q: P| {
                cross((e.0 - s.0, e.1 - s.1), (q.0 - e.0, q.1 - e.1)) / (l1 * l2)
            };
            let now = bend(s, e, q);
            let way = if now.abs() > 0.02 {
                now
            } else {
                bend(bones[p].head, bones[i].head, bones[i].tail)
            };
            let side = if way < 0.0 { -1.0 } else { 1.0 };
            let d = dist(s, target).clamp((l1 - l2).abs() + 1e-3, (l1 + l2 - 1e-3).max(1e-3));
            // the angle at the shoulder between the bone and the line to the point
            let cos = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
            let to = if dist(s, target) > 1e-3 {
                angle(s, target)
            } else {
                angle(s, q)
            };
            let upper = to - side * cos.acos();
            let elbow = (s.0 + l1 * upper.cos(), s.1 + l1 * upper.sin());
            let hand = (s.0 + d * to.cos(), s.1 + d * to.sin());
            let dp = wrap(upper - angle(s, e));
            let di = wrap(angle(elbow, hand) - angle(e, q));
            t[p] += dp;
            t[i] += wrap(di - dp);
            return t;
        }
    }
    // one bone, or a chain: each joint in turn, from the tip, points the end at the target
    let rounds = if chain.len() == 1 { 1 } else { 40 };
    for _ in 0..rounds {
        for &j in chain {
            let pl = placed(&t);
            let (h, q) = (pl[j].head, tail(&bones[end], &pl[end]));
            if dist(h, q) < 1e-3 || dist(h, target) < 1e-3 {
                continue;
            }
            t[j] += wrap(angle(h, target) - angle(h, q));
        }
        let pl = placed(&t);
        if dist(tail(&bones[end], &pl[end]), target) < 0.05 {
            break;
        }
    }
    t
}

/// The pose with every planted end held where it's planted at a moment (`frame`, between
/// frames too): its limb turned to reach the spot, and what hangs from it (a foot on a
/// planted ankle) kept facing as it was.
pub fn planted(
    bones: &[Bone],
    plants: &[Plant],
    frame: f32,
    turns: Vec<f32>,
    lengths: &[f32],
    shift: P,
) -> Vec<f32> {
    let mut t = turns;
    for pl in plants {
        let i = pl.bone as usize;
        if i >= bones.len() || frame < pl.from as f32 {
            continue;
        }
        // (let go: free again over a few frames)
        let past = frame - pl.to as f32;
        let k = 1.0 - (past / LET_GO).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        if k <= 0.0 {
            continue;
        }
        let limb = chain(bones, i, 2, &|_| false);
        let was = pose_full(bones, &t, lengths, shift)[i].turn;
        let to = reach(bones, &t, lengths, shift, &limb, (pl.at[0], pl.at[1]));
        for &j in &limb {
            t[j] += wrap(to[j] - t[j]) * k;
        }
        let now = pose_full(bones, &t, lengths, shift)[i].turn;
        for (c, b) in bones.iter().enumerate() {
            if b.parent == Some(i) {
                t[c] -= wrap(now - was);
            }
        }
    }
    t
}

/// Each bone's length at a moment (as many times its own), from the stretch keys: straight
/// between two keys, eased.
pub fn lengths_at(keys: &[StretchKey], frame: f32, n: usize) -> Vec<f32> {
    let get = |k: &StretchKey, i: usize| {
        k.lengths
            .get(i)
            .copied()
            .unwrap_or(1.0)
            .clamp(STRETCH_MIN, STRETCH_MAX)
    };
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return vec![1.0; n];
    };
    if frame <= first.frame as f32 {
        return (0..n).map(|i| get(first, i)).collect();
    }
    if frame >= last.frame as f32 {
        return (0..n).map(|i| get(last, i)).collect();
    }
    let i = keys
        .iter()
        .rposition(|k| k.frame as f32 <= frame)
        .unwrap_or(0)
        .min(keys.len() - 2);
    let (a, b) = (&keys[i], &keys[i + 1]);
    let t = ((frame - a.frame as f32) / (b.frame - a.frame).max(1) as f32).clamp(0.0, 1.0);
    let t = super::bones::eased(&a.ease, t);
    (0..n)
        .map(|k| get(a, k) + (get(b, k) - get(a, k)) * t)
        .collect()
}

/// A slider's value read off the bone that moves it.
pub fn driven_value(d: &SliderDriver, turns: &[f32]) -> f32 {
    let turn = turns.get(d.bone as usize).copied().unwrap_or(0.0);
    let span = d.to - d.from;
    if span.abs() < 1e-4 {
        return 0.0;
    }
    ((turn - d.from) / span).clamp(0.0, 1.0)
}

/// A slider's value (along it) on a frame in the pose `turns`.
pub fn value_in(sl: &PoseSlider, frame: f32, turns: &[f32]) -> P {
    match &sl.driver {
        Some(d) if !sl.pad => (driven_value(d, turns), 0.0),
        _ => slider_value(sl, frame),
    }
}

/// What the sliders moved by bones add to the pose `turns` (each bone's turn): never to the
/// bone that moves the slider.
pub fn driven_turns(sliders: &[PoseSlider], turns: &[f32], n: usize) -> Vec<f32> {
    let mut out = vec![0.0; n];
    for sl in sliders {
        let Some(d) = sl.driver.as_ref().filter(|_| !sl.pad) else {
            continue;
        };
        if sl.poses.is_empty() {
            continue;
        }
        let add = super::bones::slider_turns(sl, (driven_value(d, turns), 0.0), n);
        for (i, v) in add.into_iter().enumerate() {
            if i != d.bone as usize {
                out[i] += v;
            }
        }
    }
    out
}

/// How far a slider at `x` moves deformer `di`'s `n` points: straight between the shapes
/// saved either side (none at 0: not moved there), held past the last.
pub fn shape_moves(sl: &PoseSlider, x: f32, di: usize, n: usize) -> Vec<P> {
    let zero = vec![(0.0, 0.0); n];
    if sl.pad {
        return zero;
    }
    let mut spots: Vec<(f32, Vec<P>)> = sl
        .shapes
        .iter()
        .filter(|h| h.deformer as usize == di && h.moves.len() == n)
        .map(|h| (h.at, h.moves.iter().map(|m| (m[0], m[1])).collect()))
        .collect();
    if spots.is_empty() {
        return zero;
    }
    if !spots.iter().any(|s| s.0.abs() < 1e-4) {
        spots.push((0.0, zero));
    }
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    let last = spots.len() - 1;
    if x <= spots[0].0 {
        return spots[0].1.clone();
    }
    if x >= spots[last].0 {
        return spots[last].1.clone();
    }
    let i = spots
        .iter()
        .rposition(|s| s.0 <= x)
        .unwrap_or(0)
        .min(last.saturating_sub(1));
    let (a, b) = (&spots[i], &spots[i + 1]);
    let t = ((x - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
    a.1.iter()
        .zip(&b.1)
        .map(|(p, q)| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t))
        .collect()
}

/// The deformers' points on a frame in the pose `turns`: their keys', moved as the sliders'
/// shapes say (`at`: slider → a value to use instead of its own, while it's dragged).
pub fn deform_in(
    deformers: &[super::deform::Deformer],
    sliders: &[PoseSlider],
    frame: f32,
    turns: &[f32],
    at: &dyn Fn(usize) -> Option<f32>,
) -> Vec<Vec<P>> {
    let mut now = super::deform::at_frame(deformers, frame);
    for (si, sl) in sliders.iter().enumerate() {
        if sl.shapes.is_empty() || sl.pad {
            continue;
        }
        let x = at(si).unwrap_or_else(|| value_in(sl, frame, turns).0);
        for (di, pts) in now.iter_mut().enumerate() {
            let n = pts.len();
            for (p, m) in pts.iter_mut().zip(shape_moves(sl, x, di, n)) {
                p.0 += m.0;
                p.1 += m.1;
            }
        }
    }
    now
}

/// Where on the rest drawing the point is that the posed bones take to `want`, looked for
/// from `start` (a handle dragged on the bent drawing).
pub fn unbend(
    bones: &[Bone],
    paint: &[super::bones::Dab],
    placed: &[Placed],
    want: P,
    start: P,
) -> P {
    let go = |p: P| super::bones::bend(bones, paint, placed, p);
    let miss = |p: P| dist(go(p), want);
    let mut p = start;
    for _ in 0..24 {
        let q = go(p);
        let r = (want.0 - q.0, want.1 - q.1);
        if r.0.hypot(r.1) < 0.01 {
            break;
        }
        // the way the bend turns small moves here, turned back
        let h = 0.5;
        let (a, b) = (go((p.0 + h, p.1)), go((p.0, p.1 + h)));
        let j = (
            (a.0 - q.0) / h,
            (b.0 - q.0) / h,
            (a.1 - q.1) / h,
            (b.1 - q.1) / h,
        );
        let det = j.0 * j.3 - j.1 * j.2;
        let step = if det.abs() > 0.05 {
            ((r.0 * j.3 - r.1 * j.1) / det, (r.1 * j.0 - r.0 * j.2) / det)
        } else {
            r
        };
        // (never further off than before: a shorter step)
        let mut k = 1.0;
        let was = miss(p);
        while k > 0.05 && miss((p.0 + step.0 * k, p.1 + step.1 * k)) > was {
            k *= 0.5;
        }
        if k <= 0.05 {
            break;
        }
        p = (p.0 + step.0 * k, p.1 + step.1 * k);
    }
    p
}

/// The wind's push at `at` (canvas pixels) and time `t` (seconds) on a bone `len` long:
/// pixels a second, a second.
pub fn wind_push(w: &Wind, t: f32, at: P, len: f32) -> P {
    let (s, c) = w.angle.to_radians().sin_cos();
    // gusts: a few slow waves over each other, passing over the drawing with the wind
    let u = t - (at.0 * c + at.1 * s) / 900.0;
    let gust = 0.55 * (u * 1.9).sin() + 0.3 * (u * 4.3 + 1.3).sin() + 0.15 * (u * 9.1 + 0.4).sin();
    // (no harder: stronger, a bone would only point downwind and never sway)
    let k = w.strength.clamp(0.0, 1.0) * (1.0 + w.gust.clamp(0.0, 1.0) * 1.2 * gust) * len * 24.0;
    (c * k, s * k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::bones::pose_at;

    fn bone(head: P, tail: P, parent: Option<usize>) -> Bone {
        Bone { head, tail, parent }
    }

    /// A leg: hip (100, 100), a knee bent a little forwards, ankle (100, 300), a foot.
    fn leg() -> Vec<Bone> {
        vec![
            bone((100.0, 100.0), (110.0, 200.0), None),
            bone((110.0, 200.0), (100.0, 300.0), Some(0)),
            bone((100.0, 300.0), (140.0, 300.0), Some(1)),
        ]
    }

    #[test]
    fn a_hand_dragged_takes_the_arm_with_it_and_bends_the_same_way() {
        let b = leg();
        let limb = chain(&b, 1, 2, &|_| false);
        assert_eq!(limb, vec![1, 0]);
        for target in [
            (150.0, 260.0),
            (60.0, 230.0),
            (180.0, 180.0),
            (100.0, 150.0),
        ] {
            let t = reach(&b, &[0.0; 3], &[], (0.0, 0.0), &limb, target);
            let pl = pose_at(&b, &t, (0.0, 0.0));
            let q = tail(&b[1], &pl[1]);
            assert!(dist(q, target) < 0.5, "{q:?} not at {target:?}");
            // the hip stays, and the knee keeps to its side
            assert_eq!(pl[0].head, (100.0, 100.0));
            let (s, e) = (pl[0].head, pl[1].head);
            let c = cross((e.0 - s.0, e.1 - s.1), (q.0 - e.0, q.1 - e.1));
            assert!(c > 0.0, "the knee flipped at {target:?}");
        }
    }

    #[test]
    fn out_of_reach_it_straightens_and_never_stretches() {
        let b = leg();
        let t = reach(&b, &[0.0; 3], &[], (0.0, 0.0), &[1, 0], (900.0, 100.0));
        let pl = pose_at(&b, &t, (0.0, 0.0));
        let (s, e, q) = (pl[0].head, pl[1].head, tail(&b[1], &pl[1]));
        let own = dist((100.0, 100.0), (110.0, 200.0));
        assert!((dist(s, e) - own).abs() < 0.01 && (dist(e, q) - own).abs() < 0.01);
        assert!((dist(s, q) - 2.0 * own).abs() < 0.5 && (q.1 - 100.0).abs() < 1.0);
        // pushed right into the hip: folded, still sound
        let t = reach(&b, &[0.0; 3], &[], (0.0, 0.0), &[1, 0], (100.0, 100.0));
        assert!(t.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn a_long_chain_reaches_too() {
        let b: Vec<Bone> = (0..6)
            .map(|i| {
                let x = 50.0 * i as f32;
                bone(
                    (x, 10.0 * (i % 2) as f32),
                    (x + 50.0, 10.0 * ((i + 1) % 2) as f32),
                    (i > 0).then(|| i as usize - 1),
                )
            })
            .collect();
        let all = chain(&b, 5, 99, &|_| false);
        assert_eq!(all.len(), 6);
        let t = reach(&b, &[0.0; 6], &[], (0.0, 0.0), &all, (120.0, 160.0));
        let pl = pose_at(&b, &t, (0.0, 0.0));
        assert!(dist(tail(&b[5], &pl[5]), (120.0, 160.0)) < 2.0);
        // a springy bone on the way: the chain stops there
        assert_eq!(chain(&b, 5, 99, &|i| i == 3), vec![5, 4]);
    }

    #[test]
    fn a_planted_foot_stays_while_the_body_moves_and_lets_go_softly() {
        let b = leg();
        let plants = [Plant {
            bone: 1,
            from: 0,
            to: 10,
            at: [100.0, 300.0],
        }];
        let ankle = |f: f32, shift: P| {
            let t = planted(&b, &plants, f, vec![0.0; 3], &[], shift);
            let pl = pose_at(&b, &t, shift);
            (tail(&b[1], &pl[1]), pl[2].turn)
        };
        for (f, sh) in [
            (0.0, (0.0, 0.0)),
            (4.0, (20.0, 15.0)),
            (10.0, (-25.0, 30.0)),
        ] {
            let (q, foot) = ankle(f, sh);
            assert!(dist(q, (100.0, 300.0)) < 0.5, "frame {f}: {q:?}");
            assert!(foot.abs() < 1e-3, "the foot stays flat: {foot}");
        }
        // let go: moving off a little at a time, free after a few frames
        let sh = (-25.0, 30.0);
        let off = |f: f32| dist(ankle(f, sh).0, (100.0, 300.0));
        assert!(off(11.0) > 0.5 && off(11.0) < off(12.0) && off(12.0) < off(13.0));
        assert!((off(14.0) - 25.0f32.hypot(30.0)).abs() < 0.5);
    }

    #[test]
    fn a_stretched_bone_gets_longer_and_thinner_and_carries_what_hangs_from_it() {
        let b = leg();
        let pl = pose_full(&b, &[0.0; 3], &[2.0, 1.0, 1.0], (0.0, 0.0));
        // the knee twice as far, the shin its own length
        assert!(dist(pl[1].head, (120.0, 300.0)) < 0.01);
        let shin = dist(pl[1].head, tail(&b[1], &pl[1]));
        assert!((shin - dist((110.0, 200.0), (100.0, 300.0))).abs() < 0.01);
        // across the thigh, half as wide: the area stays
        let flat = [bone((0.0, 0.0), (100.0, 0.0), None)];
        let p = pose_full(&flat, &[0.0], &[2.0], (0.0, 0.0))[0];
        let q = p.apply((50.0, 10.0));
        assert!(dist(q, (100.0, 5.0)) < 1e-3, "{q:?}");
        // keys ease between lengths
        let key = |frame, k: f32| StretchKey {
            frame,
            lengths: vec![k],
            ease: "linear".into(),
        };
        let v = lengths_at(&[key(0, 1.0), key(10, 2.0)], 5.0, 2);
        assert_eq!(v, vec![1.5, 1.0]);
    }

    #[test]
    fn a_bent_elbow_brings_its_shape_with_it() {
        let sl = PoseSlider {
            driver: Some(SliderDriver {
                bone: 1,
                from: 0.0,
                to: 1.0,
            }),
            shapes: vec![SliderShape {
                at: 1.0,
                deformer: 0,
                moves: vec![[0.0, 0.0], [8.0, -4.0]],
            }],
            ..PoseSlider::default()
        };
        assert_eq!(value_in(&sl, 0.0, &[0.0, 0.5]).0, 0.5);
        assert_eq!(value_in(&sl, 0.0, &[0.0, 3.0]).0, 1.0);
        assert_eq!(value_in(&sl, 0.0, &[0.0, -1.0]).0, 0.0);
        assert_eq!(shape_moves(&sl, 0.5, 0, 2), vec![(0.0, 0.0), (4.0, -2.0)]);
        assert_eq!(shape_moves(&sl, 0.0, 0, 2), vec![(0.0, 0.0); 2]);
        // bending the other way: a span that runs down
        let back = SliderDriver {
            bone: 0,
            from: 0.0,
            to: -2.0,
        };
        assert_eq!(driven_value(&back, &[-1.0]), 0.5);
    }

    #[test]
    fn a_handle_dragged_on_the_bent_drawing_lands_where_its_put() {
        let b = leg();
        let pl = pose_at(&b, &[0.3, -1.1, 0.0], (12.0, -5.0));
        for start in [(112.0, 190.0), (95.0, 215.0), (105.0, 150.0)] {
            let q = super::super::bones::bend(&b, &[], &pl, start);
            let want = (q.0 + 9.0, q.1 - 6.0);
            let p = unbend(&b, &[], &pl, want, start);
            let got = super::super::bones::bend(&b, &[], &pl, p);
            assert!(dist(got, want) < 0.6, "{got:?} for {want:?}");
        }
    }

    #[test]
    fn wind_blows_its_way_and_gusts_come_and_go() {
        let w = Wind {
            angle: 0.0,
            strength: 0.5,
            gust: 1.0,
            last: 48,
        };
        let v: Vec<f32> = (0..200)
            .map(|k| wind_push(&w, k as f32 * 0.05, (0.0, 0.0), 100.0).0)
            .collect();
        let (lo, hi) = v
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        assert!(hi > lo * 2.0 && v.iter().sum::<f32>() > 0.0);
        let still = Wind { gust: 0.0, ..w };
        assert_eq!(
            wind_push(&still, 0.0, (0.0, 0.0), 100.0),
            wind_push(&still, 9.0, (50.0, 9.0), 100.0)
        );
    }
}
