//! Reaching (S22-T04): a hand or a foot dragged to a point, the arm or leg following. The
//! shoulder and elbow (or hip and knee) angles are found by damped least squares, a few
//! small steps from the pose as it is, each kept in the joints' limits: the elbow keeps
//! bending the way it did, and a point out of reach gets the nearest the limb can do. The
//! hand (or foot) keeps its turn in the world, so a foot stays flat as the knee bends.

use super::rig::{self, M3, Rig, V3, body, len, sub};

/// The ends that reach (wrists and ankles) and the two joints that move them.
pub const ENDS: [(usize, usize, usize); 4] = [
    (body::L_WRIST, body::L_SHOULDER, body::L_ELBOW),
    (body::R_WRIST, body::R_SHOULDER, body::R_ELBOW),
    (body::L_ANKLE, body::L_HIP, body::L_KNEE),
    (body::R_ANKLE, body::R_HIP, body::R_KNEE),
];

/// The joints that move end `end` (upper, lower), if it's one that reaches.
pub fn chain(end: usize) -> Option<(usize, usize)> {
    ENDS.iter().find(|e| e.0 == end).map(|e| (e.1, e.2))
}

/// The end whose limb joint `j` is in (a body's wrist or ankle).
pub fn end_of(j: usize) -> Option<usize> {
    ENDS.iter()
        .find(|e| j == e.0 || j == e.1 || j == e.2 || j == e.0 + 1)
        .map(|e| e.0)
}

/// Whether end `end` is a foot.
pub fn is_foot(end: usize) -> bool {
    end == body::L_ANKLE || end == body::R_ANKLE
}

/// Moves `end`'s limb so `end` comes as near `target` as it can (`pose` changed in place).
/// How far it's left from the target.
pub fn reach(rig: &Rig, pose: &mut [V3], end: usize, target: V3) -> f32 {
    let Some((upper, lower)) = chain(end) else {
        return f32::MAX;
    };
    if end >= pose.len() || end >= rig.joints.len() {
        return f32::MAX;
    }
    let posed = rig.pose(pose);
    // (the end's turn in the world, kept)
    let end_turn: M3 = posed[end].0;
    let size = len(sub(posed[lower].1, posed[upper].1)) + len(sub(posed[end].1, posed[lower].1));
    // the angles that can move: the two joints' unlocked ones
    let vars: Vec<(usize, usize)> = [upper, lower]
        .iter()
        .flat_map(|&j| (0..3).map(move |k| (j, k)))
        .filter(|&(j, k)| {
            let l = rig.joints[j].limits[k];
            l[0] != l[1]
        })
        .collect();
    // (a straight elbow or knee can't start to bend: nudged a little into its bend first)
    let l = rig.joints[lower].limits[0];
    if l[0] != l[1] {
        let b = pose[lower][0];
        if (b - l[0]).abs() < 3.0 {
            pose[lower][0] = (l[0] + 6.0).min(l[1]);
        } else if (b - l[1]).abs() < 3.0 {
            pose[lower][0] = (l[1] - 6.0).max(l[0]);
        }
    }
    let at = |p: &[V3]| rig.pose(p)[end].1;
    let mut miss = sub(target, at(pose));
    const STEP: f32 = 0.5; // degrees, for the slopes
    // damping in the limb's size: more when a step overshoots, less when it works
    let mut lambda = size * 0.02;
    for _ in 0..80 {
        let err = len(miss);
        if err < size * 1e-4 {
            break;
        }
        // the slopes: how the end moves per degree of each angle
        let here = at(pose);
        let cols: Vec<V3> = vars
            .iter()
            .map(|&(j, k)| {
                let mut q = pose.to_vec();
                q[j][k] += STEP;
                q[j] = rig.clamp(j, q[j]);
                let moved = sub(at(&q), here);
                let d = q[j][k] - pose[j][k];
                if d.abs() < 1e-6 {
                    [0.0; 3]
                } else {
                    rig::mul(moved, 1.0 / d)
                }
            })
            .collect();
        // damped least squares: Δ = Jᵀ (J Jᵀ + λ² I)⁻¹ e
        let mut a = [[0.0f32; 3]; 3];
        for c in &cols {
            for r in 0..3 {
                for s in 0..3 {
                    a[r][s] += c[r] * c[s];
                }
            }
        }
        for (r, row) in a.iter_mut().enumerate() {
            row[r] += lambda * lambda;
        }
        let Some(inv) = inverse(&a) else {
            break;
        };
        let y = rig::mv(&inv, miss);
        let mut next = pose.to_vec();
        for (c, &(j, k)) in cols.iter().zip(&vars) {
            // (no step bigger than 20°: it settles over the steps)
            let d = rig::dot(*c, y).clamp(-20.0, 20.0);
            next[j][k] += d;
        }
        for &j in &[upper, lower] {
            next[j] = rig.clamp(j, next[j]);
        }
        let m2 = sub(target, at(&next));
        if len(m2) >= err - size * 1e-6 {
            lambda *= 3.0;
            if lambda > size * 10.0 {
                break;
            }
            continue;
        }
        lambda = (lambda * 0.5).max(size * 0.002);
        pose.copy_from_slice(&next);
        miss = m2;
    }
    // the end keeps its turn in the world, as near as its limits let it
    let posed = rig.pose(pose);
    pose[end] = rig.angles_for(end, &posed[lower].0, &end_turn);
    keep_turn(rig, pose, end, lower, &end_turn);
    len(sub(target, rig.pose(pose)[end].1))
}

/// How far apart two turns are (degrees).
pub fn turn_between(a: &M3, b: &M3) -> f32 {
    let t: f32 = (0..3).map(|i| rig::dot(a[i], b[i])).sum();
    ((t - 1.0) / 2.0).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Turns `end` (and the forearm's twist, which turns the hand without moving the wrist) to
/// come as near the world turn `want` as the limits let it: small steps, each kept if it
/// comes nearer.
fn keep_turn(rig: &Rig, pose: &mut [V3], end: usize, lower: usize, want: &M3) {
    let mut vars: Vec<(usize, usize)> = (0..3)
        .filter(|&k| {
            let l = rig.joints[end].limits[k];
            l[0] != l[1]
        })
        .map(|k| (end, k))
        .collect();
    let lt = rig.joints[lower].limits[1];
    if lt[0] != lt[1] {
        vars.push((lower, 1));
    }
    let off = |p: &[V3]| turn_between(&rig.pose(p)[end].0, want);
    let place = rig.pose(pose)[end].1;
    let mut best = off(pose);
    for step in [16.0, 8.0, 4.0, 2.0, 1.0, 0.5] {
        let mut better = true;
        while better && best > 0.1 {
            better = false;
            for &(j, k) in &vars {
                for d in [step, -step] {
                    let mut q = pose.to_vec();
                    q[j][k] += d;
                    q[j] = rig.clamp(j, q[j]);
                    // (only turns that leave the end where it reached)
                    if j != end && len(sub(rig.pose(&q)[end].1, place)) > 1e-3 {
                        continue;
                    }
                    let e = off(&q);
                    if e < best - 1e-3 {
                        pose.copy_from_slice(&q);
                        best = e;
                        better = true;
                    }
                }
            }
        }
    }
}

/// A 3×3 inverse, if it has one.
fn inverse(m: &M3) -> Option<M3> {
    let [[a, b, c], [d, e, f], [g, h, i]] = *m;
    let co = [
        [e * i - f * h, -(b * i - c * h), b * f - c * e],
        [-(d * i - f * g), a * i - c * g, -(a * f - c * d)],
        [d * h - e * g, -(a * h - b * g), a * e - b * d],
    ];
    let det = a * co[0][0] + b * co[1][0] + c * co[2][0];
    if det.abs() < 1e-12 {
        return None;
    }
    Some(co.map(|row| row.map(|v| v / det)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::mannequin::rig::{Figure, add, body_rig, ready};

    #[test]
    fn a_hand_reaches_a_point_in_reach_and_keeps_its_turn() {
        let rig = body_rig(Figure::Man, 7.5, 1.0);
        let mut pose = ready(Figure::Man, 0);
        let before = rig.pose(&pose);
        // forward and up, well in reach
        let target = add(before[body::L_SHOULDER].1, [0.6, 0.9, 1.6]);
        let miss = reach(&rig, &mut pose, body::L_WRIST, target);
        assert!(miss < 0.02, "missed by {miss}");
        let after = rig.pose(&pose);
        // the hand turned far less than the forearm did (it keeps its turn as far as the
        // wrist's limits let it)
        let hand = turn_between(&before[body::L_WRIST].0, &after[body::L_WRIST].0);
        let fore = turn_between(&before[body::L_ELBOW].0, &after[body::L_ELBOW].0);
        assert!(
            hand < fore * 0.6,
            "the hand turned {hand}°, the forearm {fore}°"
        );
        // every angle in its limits
        for (i, p) in pose.iter().enumerate() {
            assert_eq!(rig.clamp(i, *p), *p, "joint {i}");
        }
        // the other side and the body didn't move
        assert_eq!(after[body::R_WRIST].1, before[body::R_WRIST].1);
        assert_eq!(after[body::HEAD].1, before[body::HEAD].1);
    }

    #[test]
    fn out_of_reach_it_stretches_towards_it_and_a_foot_stays_flat() {
        let rig = body_rig(Figure::Woman, 7.0, 1.0);
        let mut pose = ready(Figure::Woman, 0);
        let s = rig.pose(&pose)[body::R_SHOULDER].1;
        let far = add(s, [-20.0, 0.0, 0.0]);
        let miss = reach(&rig, &mut pose, body::R_WRIST, far);
        let w = rig.pose(&pose)[body::R_WRIST].1;
        // (pointing at it: the hand as far out as the arm goes)
        assert!(w[0] < s[0] - 1.5, "{w:?} from {s:?}");
        assert!(miss > 10.0);
        // a knee bends forwards when the ankle comes up, and the foot keeps level
        let mut pose = ready(Figure::Woman, 0);
        let before = rig.pose(&pose);
        let ankle = before[body::L_ANKLE].1;
        let miss = reach(&rig, &mut pose, body::L_ANKLE, add(ankle, [0.0, 0.8, 0.0]));
        assert!(miss < 0.05, "missed by {miss}");
        let after = rig.pose(&pose);
        assert!(
            after[body::L_KNEE].1[2] > before[body::L_KNEE].1[2] + 0.2,
            "the knee went forward"
        );
        // (as level as the ankle can keep it: it tilts far less than the shin)
        let foot = turn_between(&before[body::L_ANKLE].0, &after[body::L_ANKLE].0);
        let shin = turn_between(&before[body::L_KNEE].0, &after[body::L_KNEE].0);
        assert!(
            foot < shin * 0.5,
            "the foot tilted {foot}°, the shin {shin}°"
        );
    }

    #[test]
    fn ends_and_chains() {
        assert_eq!(
            chain(body::L_WRIST),
            Some((body::L_SHOULDER, body::L_ELBOW))
        );
        assert_eq!(chain(body::HEAD), None);
        assert_eq!(end_of(body::R_KNEE), Some(body::R_ANKLE));
        assert_eq!(end_of(body::L_HAND), Some(body::L_WRIST));
        assert_eq!(end_of(body::CHEST), None);
        assert!(is_foot(body::R_ANKLE) && !is_foot(body::R_WRIST));
    }
}
