//! The mannequin's figures (our own, made here from simple shapes: licence-clean): a body
//! (man, woman or child) and a hand, each a tree of joints with sensible limits, posed by
//! three angles a joint: **bend** (forward and back), **twist** (round the bone) and
//! **side** (out to the side). The right side's twist and side are mirrored, so the same
//! numbers on both sides make a symmetric pose.
//!
//! Units: the head's height is 1. Y is up, the figure faces +Z, its left is +X.

use serde::{Deserialize, Serialize};

pub type V3 = [f32; 3];
/// Rows.
pub type M3 = [[f32; 3]; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mul(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
pub fn unit(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-9 {
        [0.0, 1.0, 0.0]
    } else {
        mul(a, 1.0 / l)
    }
}
pub const ID: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
pub fn mm(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for (i, row) in o.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    o
}
pub fn mv(m: &M3, v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
pub fn transpose(m: &M3) -> M3 {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}
fn rx(d: f32) -> M3 {
    let (s, c) = d.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}
fn ry(d: f32) -> M3 {
    let (s, c) = d.to_radians().sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}
fn rz(d: f32) -> M3 {
    let (s, c) = d.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}
/// A turn of `deg` about `axis` (unit).
pub fn axis_angle(axis: V3, deg: f32) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    let [x, y, z] = axis;
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}
/// Ry(a) Rx(b) Rz(c), degrees.
fn euler(a: f32, b: f32, c: f32) -> M3 {
    mm(&ry(a), &mm(&rx(b), &rz(c)))
}
/// [`euler`]'s angles back from a turn.
fn euler_of(m: &M3) -> (f32, f32, f32) {
    let b = (-m[1][2]).clamp(-1.0, 1.0).asin();
    let a = m[0][2].atan2(m[2][2]);
    let c = m[1][0].atan2(m[1][1]);
    (a.to_degrees(), b.to_degrees(), c.to_degrees())
}

/// The figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Figure {
    #[default]
    Man,
    Woman,
    Child,
    Hand,
}

impl Figure {
    pub const ALL: [Figure; 4] = [Figure::Man, Figure::Woman, Figure::Child, Figure::Hand];

    pub fn name(self) -> &'static str {
        match self {
            Figure::Man => "Man",
            Figure::Woman => "Woman",
            Figure::Child => "Child",
            Figure::Hand => "Hand",
        }
    }

    /// Heads tall as it starts.
    pub fn heads(self) -> f32 {
        match self {
            Figure::Man => 7.5,
            Figure::Woman => 7.25,
            Figure::Child => 5.0,
            Figure::Hand => 7.5,
        }
    }

    pub fn is_hand(self) -> bool {
        self == Figure::Hand
    }
}

/// The fewest and most heads tall a body can be (2 is chibi).
pub const HEADS_MIN: f32 = 2.0;
pub const HEADS_MAX: f32 = 9.0;

/// Anime proportions, one click each on the Figure tab: name, heads tall.
pub const PROPORTIONS: [(&str, f32); 3] =
    [("Chibi", 2.5), ("Anime teen", 6.5), ("Anime adult", 7.5)];

/// How big the head is drawn at `heads` tall, against a grown-up's: the same from 5
/// heads up, growing to 1.6 times at 2 heads, so a chibi's head is big for its body
/// rather than its body being a tiny grown-up's.
pub fn head_size(heads: f32) -> f32 {
    1.0 + (5.0 - heads).clamp(0.0, 3.0) * 0.2
}

/// A joint's limits, `k` times as wide.
fn scaled(l: [[f32; 2]; 3], k: f32) -> [[f32; 2]; 3] {
    l.map(|[a, b]| [a * k, b * k])
}

/// How heavily built: slim, average, heavy.
pub const BUILDS: [(&str, f32); 3] = [("Slim", 0.82), ("Average", 1.0), ("Heavy", 1.3)];

/// One joint: the bone it turns (its name as the window shows it), its parent, where it
/// sits in the rest pose, and each angle's limits (degrees: bend, twist, side) with the
/// signs that put them on its axes.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    pub name: &'static str,
    pub parent: Option<usize>,
    pub at: V3,
    pub limits: [[f32; 2]; 3],
    signs: [f32; 3],
    /// a handle shows on it (an end point turns its parent: a hand's tip turns the wrist)
    pub handle: bool,
    /// the axes its angles turn about, at rest (the world's, except a body's fingers: their
    /// bend curls towards the palm however the hand hangs)
    frame: M3,
}

/// One shape of the figure: an ellipsoid that moves with a joint, at `centre` in the rest
/// pose, its three half-axes as vectors.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub joint: usize,
    pub centre: V3,
    pub axes: [V3; 3],
    /// drawn as this piece of the wooden mannequin ([`super::wood`]), filling the
    /// ellipsoid's box, instead of the ellipsoid
    pub piece: Option<u8>,
}

/// A figure ready to pose: its joints (parents first) and shapes.
#[derive(Debug, Clone, PartialEq)]
pub struct Rig {
    pub joints: Vec<Joint>,
    pub shapes: Vec<Shape>,
}

const FREE: [f32; 2] = [-180.0, 180.0];
const LOCK: [f32; 2] = [0.0, 0.0];

/// Body joint numbers.
pub mod body {
    pub const PELVIS: usize = 0;
    pub const WAIST: usize = 1;
    pub const CHEST: usize = 2;
    pub const NECK: usize = 3;
    pub const HEAD: usize = 4;
    pub const HEAD_TOP: usize = 5;
    pub const L_SHOULDER: usize = 6;
    pub const L_ELBOW: usize = 7;
    pub const L_WRIST: usize = 8;
    pub const L_HAND: usize = 9;
    pub const R_SHOULDER: usize = 10;
    pub const R_ELBOW: usize = 11;
    pub const R_WRIST: usize = 12;
    pub const R_HAND: usize = 13;
    pub const L_HIP: usize = 14;
    pub const L_KNEE: usize = 15;
    pub const L_ANKLE: usize = 16;
    pub const L_TOE: usize = 17;
    pub const R_HIP: usize = 18;
    pub const R_KNEE: usize = 19;
    pub const R_ANKLE: usize = 20;
    pub const R_TOE: usize = 21;
    /// the fingers follow: each hand's 5 × 4 (as [`super::hand`]'s, without its wrist)
    pub const FINGERS: usize = 22;
    pub const COUNT: usize = FINGERS + 2 * 20;
    /// side 0 left, 1 right; finger `f` (0 thumb … 4 little); its `k`th joint (0 base … 3
    /// the end)
    pub fn finger(side: usize, f: usize, k: usize) -> usize {
        FINGERS + side * 20 + f * 4 + k
    }
    /// The side whose hand joint `j` is in (its wrist, the hand's tip or a finger).
    pub fn hand_side(j: usize) -> Option<usize> {
        match j {
            L_WRIST | L_HAND => Some(0),
            R_WRIST | R_HAND => Some(1),
            j if (FINGERS..FINGERS + 20).contains(&j) => Some(0),
            j if (FINGERS + 20..COUNT).contains(&j) => Some(1),
            _ => None,
        }
    }
}

/// Hand joint numbers: the wrist, then each finger's three (thumb, index … little), then
/// the tips.
pub mod hand {
    pub const WRIST: usize = 0;
    pub const COUNT: usize = 1 + 5 * 4;
    /// finger `f` (0 thumb … 4 little), its `k`th joint (0 base, 1, 2, 3 tip)
    pub fn joint(f: usize, k: usize) -> usize {
        1 + f * 4 + k
    }
}

fn j(
    name: &'static str,
    parent: Option<usize>,
    at: V3,
    limits: [[f32; 2]; 3],
    signs: [f32; 3],
) -> Joint {
    Joint {
        name,
        parent,
        at,
        limits,
        signs,
        handle: true,
        frame: ID,
    }
}

/// An ellipsoid along a bone from `a` to `b`, `r` thick (a little past each end).
fn seg(joint: usize, a: V3, b: V3, r: f32, depth: f32) -> Shape {
    let d = sub(b, a);
    let l = len(d) / 2.0 + r * 0.35;
    let ax = unit(d);
    let side = unit(cross(
        ax,
        if ax[2].abs() > 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        },
    ));
    let fwd = unit(cross(side, ax));
    Shape {
        joint,
        centre: mul(add(a, b), 0.5),
        axes: [mul(ax, l), mul(side, r), mul(fwd, r * depth)],
        piece: None,
    }
}

/// `s` drawn as the wooden mannequin's `piece`.
fn wood(mut s: Shape, piece: u8) -> Shape {
    s.piece = Some(piece);
    s
}

/// `s` drawn as the wooden mannequin's `piece` if `yes`.
fn wood_if(yes: bool, s: Shape, piece: u8) -> Shape {
    if yes { wood(s, piece) } else { s }
}

fn blob(joint: usize, centre: V3, r: V3) -> Shape {
    Shape {
        joint,
        centre,
        axes: [[r[0], 0.0, 0.0], [0.0, r[1], 0.0], [0.0, 0.0, r[2]]],
        piece: None,
    }
}

/// How a body's hand sits (side 0 left, 1 right): the hand figure's (a right hand,
/// fingers up, palm to the viewer) turned to hang with the palm inward and the thumb
/// forward, as a place (the left mirrored) and as its joints' turning axes.
fn hand_turn(side: usize) -> (M3, M3) {
    // the right hand: thumb side forward, fingers down, palm towards the middle (+x)
    let right: M3 = [[0.0, 0.0, 1.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]];
    if side == 1 {
        return (right, right);
    }
    let sx: M3 = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    (mm(&sx, &right), mm(&sx, &mm(&right, &sx)))
}

/// The body's finger joints' names, left then right (as [`body::finger`] numbers them).
const FINGER_NAMES: [[&str; 20]; 2] = [
    [
        "Left thumb base",
        "Left thumb middle",
        "Left thumb tip",
        "Left thumb end",
        "Left index base",
        "Left index middle",
        "Left index tip",
        "Left index end",
        "Left middle base",
        "Left middle middle",
        "Left middle tip",
        "Left middle end",
        "Left ring base",
        "Left ring middle",
        "Left ring tip",
        "Left ring end",
        "Left little base",
        "Left little middle",
        "Left little tip",
        "Left little end",
    ],
    [
        "Right thumb base",
        "Right thumb middle",
        "Right thumb tip",
        "Right thumb end",
        "Right index base",
        "Right index middle",
        "Right index tip",
        "Right index end",
        "Right middle base",
        "Right middle middle",
        "Right middle tip",
        "Right middle end",
        "Right ring base",
        "Right ring middle",
        "Right ring tip",
        "Right ring end",
        "Right little base",
        "Right little middle",
        "Right little tip",
        "Right little end",
    ],
];

/// The body: `heads` tall, `build` (1 average) heavy.
pub fn body_rig(figure: Figure, heads: f32, build: f32) -> Rig {
    use body::*;
    let heads = heads.clamp(HEADS_MIN, HEADS_MAX);
    // the head, bigger than a grown-up's below 5 heads (chibi)
    let hs = head_size(heads);
    let chin = (heads - 1.0) * hs;
    // the 8-head figure's places below the chin, stretched to this many heads
    let k = chin / 7.0;
    // hands and feet keep a 4-head figure's size at most, so short limbs stay stubby
    let limb = (k * 7.0 / 3.0).min(1.0);
    let y = |v: f32| v * k;
    let (shoulder, hip, chest_w) = match figure {
        Figure::Woman => (0.82, 0.55, 0.68),
        Figure::Child => (0.72, 0.42, 0.62),
        _ => (0.98, 0.46, 0.8),
    };
    let wide = |v: f32| v * k.sqrt();
    let at = [
        [0.0, y(4.15), 0.0],                                 // pelvis
        [0.0, y(4.85), -0.02],                               // waist
        [0.0, y(5.55), 0.0],                                 // chest
        [0.0, chin - 0.3, -0.04],                            // neck
        [0.0, chin + 0.02, 0.0],                             // head (the skull's base)
        [0.0, chin + hs, 0.0],                               // the top of the head
        [wide(shoulder), y(6.5), -0.05],                     // left shoulder
        [wide(shoulder) + 0.06, y(5.05), -0.08],             // elbow
        [wide(shoulder) + 0.1, y(3.9), 0.0],                 // wrist
        [wide(shoulder) + 0.12, y(3.9) - 0.75 * limb, 0.04], // the hand's tip
        [-wide(shoulder), y(6.5), -0.05],
        [-wide(shoulder) - 0.06, y(5.05), -0.08],
        [-wide(shoulder) - 0.1, y(3.9), 0.0],
        [-wide(shoulder) - 0.12, y(3.9) - 0.75 * limb, 0.04],
        [wide(hip), y(4.1), 0.0],              // left hip
        [wide(hip) - 0.03, y(2.15), 0.02],     // knee
        [wide(hip) - 0.05, y(0.28), -0.05],    // ankle
        [wide(hip) - 0.05, 0.05, 0.78 * limb], // toe
        [-wide(hip), y(4.1), 0.0],
        [-wide(hip) + 0.03, y(2.15), 0.02],
        [-wide(hip) + 0.05, y(0.28), -0.05],
        [-wide(hip) + 0.05, 0.05, 0.78 * limb],
    ];
    // (bend, twist, side) limits; signs put bend forward and side outward
    let up = [1.0, 1.0, 1.0];
    let (dl, dr) = ([-1.0, 1.0, 1.0], [-1.0, -1.0, -1.0]);
    let mut joints = vec![
        j("Body", None, at[PELVIS], [FREE, FREE, FREE], up),
        j(
            "Waist",
            Some(PELVIS),
            at[WAIST],
            [[-30.0, 50.0], [-40.0, 40.0], [-35.0, 35.0]],
            up,
        ),
        j(
            "Chest",
            Some(WAIST),
            at[CHEST],
            [[-25.0, 35.0], [-30.0, 30.0], [-25.0, 25.0]],
            up,
        ),
        j(
            "Neck",
            Some(CHEST),
            at[NECK],
            // a big chibi head can't nod as far before it meets the chest
            scaled([[-40.0, 50.0], [-50.0, 50.0], [-30.0, 30.0]], 1.0 / hs),
            up,
        ),
        j(
            "Head",
            Some(NECK),
            at[HEAD],
            scaled([[-35.0, 35.0], [-40.0, 40.0], [-25.0, 25.0]], 1.0 / hs),
            up,
        ),
        j("Head top", Some(HEAD), at[HEAD_TOP], [LOCK, LOCK, LOCK], up),
        j(
            "Left upper arm",
            Some(CHEST),
            at[L_SHOULDER],
            [[-60.0, 180.0], [-90.0, 90.0], [-15.0, 170.0]],
            dl,
        ),
        j(
            "Left forearm",
            Some(L_SHOULDER),
            at[L_ELBOW],
            [[0.0, 150.0], [-90.0, 90.0], LOCK],
            dl,
        ),
        j(
            "Left hand",
            Some(L_ELBOW),
            at[L_WRIST],
            [[-70.0, 80.0], LOCK, [-25.0, 35.0]],
            dl,
        ),
        j(
            "Left hand tip",
            Some(L_WRIST),
            at[L_HAND],
            [LOCK, LOCK, LOCK],
            dl,
        ),
        j(
            "Right upper arm",
            Some(CHEST),
            at[R_SHOULDER],
            [[-60.0, 180.0], [-90.0, 90.0], [-15.0, 170.0]],
            dr,
        ),
        j(
            "Right forearm",
            Some(R_SHOULDER),
            at[R_ELBOW],
            [[0.0, 150.0], [-90.0, 90.0], LOCK],
            dr,
        ),
        j(
            "Right hand",
            Some(R_ELBOW),
            at[R_WRIST],
            [[-70.0, 80.0], LOCK, [-25.0, 35.0]],
            dr,
        ),
        j(
            "Right hand tip",
            Some(R_WRIST),
            at[R_HAND],
            [LOCK, LOCK, LOCK],
            dr,
        ),
        j(
            "Left thigh",
            Some(PELVIS),
            at[L_HIP],
            [[-30.0, 125.0], [-45.0, 45.0], [-20.0, 70.0]],
            dl,
        ),
        j(
            "Left shin",
            Some(L_HIP),
            at[L_KNEE],
            [[-150.0, 0.0], LOCK, LOCK],
            dl,
        ),
        j(
            "Left foot",
            Some(L_KNEE),
            at[L_ANKLE],
            [[-45.0, 30.0], LOCK, [-20.0, 20.0]],
            dl,
        ),
        j("Left toe", Some(L_ANKLE), at[L_TOE], [LOCK, LOCK, LOCK], dl),
        j(
            "Right thigh",
            Some(PELVIS),
            at[R_HIP],
            [[-30.0, 125.0], [-45.0, 45.0], [-20.0, 70.0]],
            dr,
        ),
        j(
            "Right shin",
            Some(R_HIP),
            at[R_KNEE],
            [[-150.0, 0.0], LOCK, LOCK],
            dr,
        ),
        j(
            "Right foot",
            Some(R_KNEE),
            at[R_ANKLE],
            [[-45.0, 30.0], LOCK, [-20.0, 20.0]],
            dr,
        ),
        j(
            "Right toe",
            Some(R_ANKLE),
            at[R_TOE],
            [LOCK, LOCK, LOCK],
            dr,
        ),
    ];
    // (the pelvis is moved by dragging the chest's or a thigh's handle; its own handle
    // turns the view)
    joints[PELVIS].handle = false;
    let b = build;
    let female = figure == Figure::Woman;
    use super::wood::piece as wp;
    let mut shapes = vec![
        // the hips, belly and ribcage
        wood(
            blob(
                PELVIS,
                add(at[PELVIS], [0.0, 0.02, 0.0]),
                [wide(hip + 0.32) * b, 0.42 * k.sqrt(), 0.42 * b],
            ),
            wp::PELVIS,
        ),
        wood(
            blob(
                WAIST,
                add(at[WAIST], [0.0, 0.05, 0.02]),
                [wide(0.55) * b, 0.5 * k.sqrt(), 0.38 * b],
            ),
            wp::WAIST,
        ),
        wood(
            blob(
                CHEST,
                add(at[CHEST], [0.0, 0.42 * k.sqrt(), 0.0]),
                [wide(chest_w) * b, 0.7 * k.sqrt(), 0.47 * b],
            ),
            wp::CHEST,
        ),
        wood(seg(NECK, at[NECK], at[HEAD], 0.2 * b.sqrt(), 1.0), wp::NECK),
        // the head, egg-shaped, its face flat in front: which way it faces (a big chibi
        // head round: the wooden one stretched that wide turns into a bell)
        wood_if(
            hs < 1.15,
            blob(
                HEAD,
                add(at[HEAD], mul([0.0, 0.48, 0.04], hs)),
                // (a chibi's head is rounder too: wider and deeper as it grows)
                {
                    let round = 1.0 + (hs - 1.0) * 0.6;
                    [0.36 * hs * round, 0.52 * hs, 0.44 * hs * round]
                },
            ),
            wp::HEAD,
        ),
    ];
    if female {
        shapes.push(blob(
            CHEST,
            add(at[CHEST], [0.22, 0.25 * k.sqrt(), 0.36 * b]),
            [0.18 * b, 0.17 * b, 0.15 * b],
        ));
        shapes.push(blob(
            CHEST,
            add(at[CHEST], [-0.22, 0.25 * k.sqrt(), 0.36 * b]),
            [0.18 * b, 0.17 * b, 0.15 * b],
        ));
    }
    for (sh, el, wr, upper, fore) in [
        (L_SHOULDER, L_ELBOW, L_WRIST, wp::UPPER_ARM_L, wp::FOREARM_L),
        (R_SHOULDER, R_ELBOW, R_WRIST, wp::UPPER_ARM_R, wp::FOREARM_R),
    ] {
        shapes.push(blob(sh, at[sh], [0.23 * b; 3]));
        shapes.push(wood(seg(sh, at[sh], at[el], 0.19 * b, 1.0), upper));
        shapes.push(blob(el, at[el], [0.15 * b; 3]));
        shapes.push(wood(seg(el, at[el], at[wr], 0.15 * b, 0.85), fore));
    }
    // the hands: the hand figure's palm and fingers, smaller, hanging, palms inward
    for (side, wr, tip) in [(0, L_WRIST, L_HAND), (1, R_WRIST, R_HAND)] {
        let hand = hand_rig(b.sqrt());
        let (place, frame) = hand_turn(side);
        let scale = 0.38 * limb;
        let put = |v: V3| add(at[wr], mv(&place, mul(v, scale)));
        // (the hand's tip handle at the knuckles: it turns the wrist)
        joints[tip].at = put([0.05, 1.12, 0.0]);
        for sh in &hand.shapes {
            shapes.push(Shape {
                joint: if sh.joint == 0 {
                    wr
                } else {
                    finger(side, 0, 0) + sh.joint - 1
                },
                centre: put(sh.centre),
                axes: sh.axes.map(|a| mv(&place, mul(a, scale))),
                piece: sh.piece,
            });
        }
        for (i, hj) in hand.joints.iter().enumerate().skip(1) {
            let parent = match hj.parent {
                Some(0) | None => wr,
                Some(q) => finger(side, 0, 0) + q - 1,
            };
            let sg = hj.signs;
            let mut jt = j(
                FINGER_NAMES[side][i - 1],
                Some(parent),
                put(hj.at),
                hj.limits,
                if side == 0 {
                    [sg[0], -sg[1], -sg[2]]
                } else {
                    sg
                },
            );
            jt.frame = frame;
            joints.push(jt);
        }
    }
    for (hp, kn, an, toe, [thigh, shin, foot]) in [
        (
            L_HIP,
            L_KNEE,
            L_ANKLE,
            L_TOE,
            [wp::THIGH_L, wp::SHIN_L, wp::FOOT_L],
        ),
        (
            R_HIP,
            R_KNEE,
            R_ANKLE,
            R_TOE,
            [wp::THIGH_R, wp::SHIN_R, wp::FOOT_R],
        ),
    ] {
        shapes.push(wood(seg(hp, at[hp], at[kn], 0.29 * b, 1.0), thigh));
        shapes.push(blob(kn, at[kn], [0.19 * b; 3]));
        shapes.push(wood(seg(kn, at[kn], at[an], 0.2 * b, 1.0), shin));
        shapes.push(wood(
            seg(
                an,
                add(at[an], mul([0.0, -0.12, -0.12], limb)),
                at[toe],
                0.15 * limb,
                0.75,
            ),
            foot,
        ));
    }
    Rig { joints, shapes }
}

/// The hand: a right hand, fingers up, the palm facing the viewer.
pub fn hand_rig(build: f32) -> Rig {
    let mut joints = vec![j(
        "Wrist",
        None,
        [0.0, 0.0, 0.0],
        [FREE, FREE, FREE],
        [1.0, 1.0, 1.0],
    )];
    joints[0].handle = false;
    let mut shapes = vec![
        Shape {
            joint: 0,
            centre: [0.0, 0.55, 0.0],
            axes: [
                [0.46 * build, 0.0, 0.0],
                [0.0, 0.58, 0.0],
                [0.0, 0.0, 0.16 * build],
            ],
            piece: None,
        },
        blob(0, [0.0, -0.05, 0.0], [0.33 * build, 0.2, 0.16 * build]),
    ];
    // (name, base, segment lengths, thickness, base angles: bend, side)
    let fingers: [(&str, V3, [f32; 3], f32); 5] = [
        ("Thumb", [0.38, 0.28, 0.08], [0.42, 0.33, 0.3], 0.12),
        ("Index", [0.3, 1.1, 0.0], [0.45, 0.27, 0.22], 0.095),
        ("Middle", [0.1, 1.15, 0.0], [0.5, 0.3, 0.23], 0.1),
        ("Ring", [-0.11, 1.12, 0.0], [0.46, 0.28, 0.22], 0.095),
        ("Little", [-0.31, 1.02, 0.0], [0.36, 0.22, 0.2], 0.085),
    ];
    let names = [
        ["Thumb base", "Thumb middle", "Thumb tip", "Thumb end"],
        ["Index base", "Index middle", "Index tip", "Index end"],
        ["Middle base", "Middle middle", "Middle tip", "Middle end"],
        ["Ring base", "Ring middle", "Ring tip", "Ring end"],
        ["Little base", "Little middle", "Little tip", "Little end"],
    ];
    for (f, (_, base, lens, r)) in fingers.iter().enumerate() {
        // the thumb points out and up; the fingers up, spread a little
        let dir = if f == 0 {
            unit([0.75, 0.6, 0.25])
        } else {
            unit([(base[0]) * 0.18, 1.0, 0.0])
        };
        let mut p = *base;
        let mut prev = 0usize;
        for k in 0..4 {
            let idx = hand::joint(f, k);
            let limits = match (f, k) {
                (_, 3) => [LOCK, LOCK, LOCK],
                (0, 0) => [[-20.0, 70.0], [-70.0, 30.0], [-30.0, 50.0]],
                (0, _) => [[-10.0, 90.0], LOCK, LOCK],
                (_, 0) => [[-25.0, 95.0], LOCK, [-20.0, 20.0]],
                (_, 1) => [[0.0, 110.0], LOCK, LOCK],
                _ => [[-5.0, 85.0], LOCK, LOCK],
            };
            joints.push(j(
                names[f][k],
                Some(if k == 0 { 0 } else { prev }),
                p,
                limits,
                [1.0, 1.0, if f == 0 { 1.0 } else { -1.0 }],
            ));
            if k < 3 {
                let q = add(p, mul(dir, lens[k] * build.sqrt()));
                shapes.push(seg(idx, p, q, r * build * (1.0 - 0.1 * k as f32), 0.9));
                shapes.push(blob(idx, p, [r * build * 1.05; 3]));
                p = q;
            }
            prev = idx;
        }
    }
    Rig { joints, shapes }
}

impl Rig {
    pub fn of(figure: Figure, heads: f32, build: f32) -> Rig {
        if figure.is_hand() {
            hand_rig(build)
        } else {
            body_rig(figure, heads, build)
        }
    }

    /// Each joint's world turn and place for `pose` (bend, twist, side a joint, degrees).
    pub fn pose(&self, pose: &[V3]) -> Vec<(M3, V3)> {
        let mut out: Vec<(M3, V3)> = Vec::with_capacity(self.joints.len());
        for (i, jt) in self.joints.iter().enumerate() {
            let a = pose.get(i).copied().unwrap_or_default();
            let local = self.local(i, a);
            let w = match jt.parent {
                None => (local, jt.at),
                Some(p) => {
                    let (pw, pp) = out[p];
                    (
                        mm(&pw, &local),
                        add(pp, mv(&pw, sub(jt.at, self.joints[p].at))),
                    )
                }
            };
            out.push(w);
        }
        out
    }

    /// A joint's own turn for its angles (kept in its limits).
    fn local(&self, i: usize, a: V3) -> M3 {
        let jt = &self.joints[i];
        let a = self.clamp(i, a);
        let s = jt.signs;
        let e = euler(a[1] * s[1], a[0] * s[0], a[2] * s[2]);
        mm(&jt.frame, &mm(&e, &transpose(&jt.frame)))
    }

    /// Angles kept in the joint's limits.
    pub fn clamp(&self, i: usize, a: V3) -> V3 {
        let l = self.joints[i].limits;
        [0, 1, 2].map(|k| {
            let v = if a[k].is_finite() { a[k] } else { 0.0 };
            if l[k] == FREE {
                (v + 180.0).rem_euclid(360.0) - 180.0
            } else {
                v.clamp(l[k][0], l[k][1])
            }
        })
    }

    /// The angles that give joint `i` the world turn `w` (its parent's as posed), kept in
    /// its limits.
    pub fn angles_for(&self, i: usize, parent_world: &M3, w: &M3) -> V3 {
        let local = mm(&transpose(parent_world), w);
        let f = &self.joints[i].frame;
        let (a, b, c) = euler_of(&mm(&transpose(f), &mm(&local, f)));
        let s = self.joints[i].signs;
        self.clamp(i, [b / s[0], a / s[1], c / s[2]])
    }

    /// The world axes joint `i`'s three angles (bend, twist, side) turn it about, as `posed`
    /// (from [`Rig::pose`]): adding d degrees to angle k turns the joint by d about axis k,
    /// right-handed. An angle's own axis doesn't move as that angle changes (the twist
    /// turns first, then the bend, then the side), so a ring drawn round it holds still
    /// while it's dragged.
    pub fn axes(&self, i: usize, pose: &[V3], posed: &[(M3, V3)]) -> [V3; 3] {
        let jt = &self.joints[i];
        let a = self.clamp(i, pose.get(i).copied().unwrap_or_default());
        let s = jt.signs;
        let pw = mm(&jt.parent.map_or(ID, |q| posed[q].0), &jt.frame);
        let twist = mv(&pw, [0.0, s[1], 0.0]);
        let after_twist = mm(&pw, &ry(a[1] * s[1]));
        let bend = mv(&after_twist, [s[0], 0.0, 0.0]);
        let after_bend = mm(&after_twist, &rx(a[0] * s[0]));
        let side = mv(&after_bend, [0.0, 0.0, s[2]]);
        [unit(bend), unit(twist), unit(side)]
    }

    /// Whether the joint can turn at all (an end point can't).
    pub fn movable(&self, i: usize) -> bool {
        self.joints[i].limits.iter().any(|l| l[0] != l[1])
    }
}

/// A ready-made pose: a name and each changed joint's angles.
pub struct Ready {
    pub name: &'static str,
    pub set: &'static [(usize, V3)],
}

/// The body's ready-made poses.
pub const BODY_POSES: &[Ready] = {
    use body::*;
    &[
        Ready {
            name: "Stand",
            set: &[
                (L_SHOULDER, [0.0, 0.0, 8.0]),
                (R_SHOULDER, [0.0, 0.0, 8.0]),
                (L_ELBOW, [12.0, 0.0, 0.0]),
                (R_ELBOW, [12.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Relaxed",
            set: &[
                (PELVIS, [0.0, 0.0, 5.0]),
                (CHEST, [0.0, 0.0, -6.0]),
                (NECK, [0.0, 0.0, 6.0]),
                (L_HIP, [8.0, 0.0, 4.0]),
                (L_KNEE, [-18.0, 0.0, 0.0]),
                (R_HIP, [0.0, 0.0, 6.0]),
                (L_SHOULDER, [5.0, 0.0, 10.0]),
                (R_SHOULDER, [-5.0, 0.0, 6.0]),
                (L_ELBOW, [25.0, 0.0, 0.0]),
                (R_ELBOW, [10.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Walk",
            set: &[
                (WAIST, [0.0, 6.0, 0.0]),
                (L_HIP, [28.0, 0.0, 0.0]),
                (L_KNEE, [-12.0, 0.0, 0.0]),
                (L_ANKLE, [-8.0, 0.0, 0.0]),
                (R_HIP, [-15.0, 0.0, 0.0]),
                (R_KNEE, [-30.0, 0.0, 0.0]),
                (R_ANKLE, [12.0, 0.0, 0.0]),
                (L_SHOULDER, [-22.0, 0.0, 6.0]),
                (R_SHOULDER, [25.0, 0.0, 6.0]),
                (L_ELBOW, [15.0, 0.0, 0.0]),
                (R_ELBOW, [30.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Run",
            set: &[
                (PELVIS, [12.0, 0.0, 0.0]),
                (CHEST, [10.0, -10.0, 0.0]),
                (L_HIP, [70.0, 0.0, 0.0]),
                (L_KNEE, [-85.0, 0.0, 0.0]),
                (R_HIP, [-25.0, 0.0, 0.0]),
                (R_KNEE, [-70.0, 0.0, 0.0]),
                (R_ANKLE, [20.0, 0.0, 0.0]),
                (L_SHOULDER, [-45.0, 0.0, 10.0]),
                (R_SHOULDER, [55.0, 0.0, 10.0]),
                (L_ELBOW, [90.0, 0.0, 0.0]),
                (R_ELBOW, [95.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Sit",
            set: &[
                (L_HIP, [90.0, 0.0, 6.0]),
                (R_HIP, [90.0, 0.0, 6.0]),
                (L_KNEE, [-90.0, 0.0, 0.0]),
                (R_KNEE, [-90.0, 0.0, 0.0]),
                (WAIST, [5.0, 0.0, 0.0]),
                (L_SHOULDER, [30.0, 0.0, 8.0]),
                (R_SHOULDER, [30.0, 0.0, 8.0]),
                (L_ELBOW, [45.0, 0.0, 0.0]),
                (R_ELBOW, [45.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Crouch",
            set: &[
                (PELVIS, [25.0, 0.0, 0.0]),
                (WAIST, [20.0, 0.0, 0.0]),
                (NECK, [-20.0, 0.0, 0.0]),
                (L_HIP, [100.0, 0.0, 12.0]),
                (R_HIP, [100.0, 0.0, 12.0]),
                (L_KNEE, [-140.0, 0.0, 0.0]),
                (R_KNEE, [-140.0, 0.0, 0.0]),
                (L_ANKLE, [25.0, 0.0, 0.0]),
                (R_ANKLE, [25.0, 0.0, 0.0]),
                (L_SHOULDER, [50.0, 0.0, 10.0]),
                (R_SHOULDER, [50.0, 0.0, 10.0]),
                (L_ELBOW, [60.0, 0.0, 0.0]),
                (R_ELBOW, [60.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Reach",
            set: &[
                (WAIST, [0.0, 0.0, -10.0]),
                (CHEST, [-8.0, 0.0, -8.0]),
                (NECK, [-25.0, 0.0, 0.0]),
                (R_SHOULDER, [165.0, 0.0, 10.0]),
                (R_ELBOW, [10.0, 0.0, 0.0]),
                (L_SHOULDER, [0.0, 0.0, 15.0]),
                (L_ELBOW, [20.0, 0.0, 0.0]),
                (L_HIP, [0.0, 0.0, 5.0]),
                (R_HIP, [-5.0, 0.0, 0.0]),
                (R_ANKLE, [-25.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Jump",
            set: &[
                (WAIST, [-10.0, 0.0, 0.0]),
                (NECK, [-15.0, 0.0, 0.0]),
                (L_HIP, [45.0, 0.0, 8.0]),
                (R_HIP, [20.0, 0.0, 8.0]),
                (L_KNEE, [-80.0, 0.0, 0.0]),
                (R_KNEE, [-60.0, 0.0, 0.0]),
                (L_ANKLE, [-30.0, 0.0, 0.0]),
                (R_ANKLE, [-30.0, 0.0, 0.0]),
                (L_SHOULDER, [150.0, 0.0, 25.0]),
                (R_SHOULDER, [150.0, 0.0, 25.0]),
                (L_ELBOW, [15.0, 0.0, 0.0]),
                (R_ELBOW, [15.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Fight",
            set: &[
                (PELVIS, [0.0, -25.0, 0.0]),
                (CHEST, [8.0, 15.0, 0.0]),
                (NECK, [0.0, 10.0, 0.0]),
                (L_HIP, [25.0, 0.0, 15.0]),
                (R_HIP, [-10.0, 0.0, 15.0]),
                (L_KNEE, [-30.0, 0.0, 0.0]),
                (R_KNEE, [-25.0, 0.0, 0.0]),
                (L_SHOULDER, [70.0, 0.0, 20.0]),
                (R_SHOULDER, [55.0, 0.0, 25.0]),
                (L_ELBOW, [120.0, 0.0, 0.0]),
                (R_ELBOW, [135.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Point",
            set: &[
                (CHEST, [0.0, -10.0, 0.0]),
                (NECK, [0.0, -15.0, 0.0]),
                (R_SHOULDER, [90.0, 0.0, 15.0]),
                (R_ELBOW, [5.0, 0.0, 0.0]),
                (L_SHOULDER, [0.0, 0.0, 10.0]),
                (L_ELBOW, [15.0, 0.0, 0.0]),
                (L_HIP, [5.0, 0.0, 6.0]),
                (R_HIP, [0.0, 0.0, 6.0]),
            ],
        },
        Ready {
            name: "Kneel",
            set: &[
                (L_HIP, [90.0, 0.0, 5.0]),
                (L_KNEE, [-90.0, 0.0, 0.0]),
                (R_HIP, [-10.0, 0.0, 5.0]),
                (R_KNEE, [-110.0, 0.0, 0.0]),
                (R_ANKLE, [-30.0, 0.0, 0.0]),
                (L_SHOULDER, [20.0, 0.0, 8.0]),
                (L_ELBOW, [70.0, 0.0, 0.0]),
                (R_SHOULDER, [5.0, 0.0, 8.0]),
                (R_ELBOW, [20.0, 0.0, 0.0]),
            ],
        },
        Ready {
            name: "Lie down",
            set: &[
                (PELVIS, [-90.0, 0.0, 0.0]),
                (NECK, [20.0, 0.0, 0.0]),
                (L_SHOULDER, [20.0, 0.0, 20.0]),
                (R_SHOULDER, [150.0, 0.0, 20.0]),
                (L_ELBOW, [30.0, 0.0, 0.0]),
                (R_ELBOW, [100.0, 0.0, 0.0]),
                (L_HIP, [10.0, 0.0, 5.0]),
                (L_KNEE, [-40.0, 0.0, 0.0]),
            ],
        },
    ]
};

/// The hand's ready-made poses: each finger's three joints (bend), as fractions of a fist,
/// and the thumb's own.
pub struct HandReady {
    pub name: &'static str,
    /// thumb base (bend, twist, side), thumb middle and tip bends
    pub thumb: [f32; 5],
    /// each finger (index … little): base, middle, tip bends; base side
    pub fingers: [[f32; 4]; 4],
}

pub const HAND_POSES: &[HandReady] = &[
    HandReady {
        name: "Open",
        thumb: [0.0, 0.0, 10.0, 5.0, 5.0],
        fingers: [
            [0.0, 0.0, 0.0, 8.0],
            [0.0, 0.0, 0.0, 2.0],
            [0.0, 0.0, 0.0, -4.0],
            [0.0, 0.0, 0.0, -10.0],
        ],
    },
    HandReady {
        name: "Relaxed",
        thumb: [20.0, -10.0, 5.0, 15.0, 10.0],
        fingers: [
            [15.0, 20.0, 10.0, 3.0],
            [20.0, 28.0, 12.0, 0.0],
            [25.0, 35.0, 15.0, -3.0],
            [30.0, 40.0, 20.0, -6.0],
        ],
    },
    HandReady {
        name: "Fist",
        thumb: [45.0, -60.0, 50.0, 60.0, 40.0],
        fingers: [
            [88.0, 100.0, 60.0, 0.0],
            [90.0, 100.0, 60.0, 0.0],
            [90.0, 100.0, 60.0, 0.0],
            [90.0, 100.0, 60.0, 0.0],
        ],
    },
    HandReady {
        name: "Point",
        thumb: [45.0, -60.0, 50.0, 50.0, 30.0],
        fingers: [
            [0.0, 0.0, 0.0, 0.0],
            [90.0, 100.0, 60.0, 0.0],
            [90.0, 100.0, 60.0, 0.0],
            [90.0, 100.0, 60.0, 0.0],
        ],
    },
    HandReady {
        name: "Peace",
        thumb: [45.0, -60.0, 50.0, 50.0, 30.0],
        fingers: [
            [0.0, 0.0, 0.0, 12.0],
            [0.0, 0.0, 0.0, -10.0],
            [90.0, 100.0, 60.0, 0.0],
            [90.0, 100.0, 60.0, 0.0],
        ],
    },
    HandReady {
        name: "Grip",
        thumb: [40.0, -20.0, 20.0, 30.0, 20.0],
        fingers: [
            [45.0, 60.0, 30.0, 0.0],
            [48.0, 62.0, 30.0, 0.0],
            [50.0, 65.0, 32.0, 0.0],
            [52.0, 68.0, 34.0, 0.0],
        ],
    },
    HandReady {
        name: "Pinch",
        thumb: [30.0, -40.0, 30.0, 30.0, 20.0],
        fingers: [
            [50.0, 45.0, 20.0, 0.0],
            [15.0, 20.0, 10.0, 0.0],
            [20.0, 28.0, 12.0, -3.0],
            [25.0, 32.0, 15.0, -6.0],
        ],
    },
];

/// A ready-made pose's angles for every joint of the figure.
/// The hand figure's Relaxed pose (in [`HAND_POSES`]).
pub const HAND_RELAXED: usize = 1;

/// Hand pose `i` (of [`HAND_POSES`]) put on a body's hand (side 0 left, 1 right).
pub fn put_hand(pose: &mut [V3], side: usize, i: usize) {
    let h = ready(Figure::Hand, i);
    for (k, a) in h.iter().enumerate().skip(1) {
        if let Some(p) = pose.get_mut(body::finger(side, 0, 0) + k - 1) {
            *p = *a;
        }
    }
}

/// A body's hand (side) curled `t` of the way from Open (0) to a fist (1).
pub fn curl_hand(pose: &mut [V3], side: usize, t: f32) {
    let open = ready(Figure::Hand, 0);
    let fist = ready(Figure::Hand, 2);
    let t = t.clamp(0.0, 1.0);
    for k in 1..open.len() {
        if let Some(p) = pose.get_mut(body::finger(side, 0, 0) + k - 1) {
            *p = [0, 1, 2].map(|c| open[k][c] + (fist[k][c] - open[k][c]) * t);
        }
    }
}

/// How curled a body's hand is (0 open, 1 a fist): its fingers' middle joints' bend.
pub fn hand_curl(pose: &[V3], side: usize) -> f32 {
    let fist = ready(Figure::Hand, 2);
    let open = ready(Figure::Hand, 0);
    let mut sum = 0.0;
    for f in 1..5 {
        let k = hand::joint(f, 1);
        let v = pose
            .get(body::finger(side, 0, 0) + k - 1)
            .map_or(0.0, |a| a[0]);
        sum += ((v - open[k][0]) / (fist[k][0] - open[k][0]).max(1.0)).clamp(0.0, 1.0);
    }
    sum / 4.0
}

pub fn ready(figure: Figure, i: usize) -> Vec<V3> {
    if figure.is_hand() {
        let mut p = vec![[0.0; 3]; hand::COUNT];
        let Some(h) = HAND_POSES.get(i) else {
            return p;
        };
        p[hand::joint(0, 0)] = [h.thumb[0], h.thumb[1], h.thumb[2]];
        p[hand::joint(0, 1)] = [h.thumb[3], 0.0, 0.0];
        p[hand::joint(0, 2)] = [h.thumb[4], 0.0, 0.0];
        for (f, v) in h.fingers.iter().enumerate() {
            p[hand::joint(f + 1, 0)] = [v[0], 0.0, v[3]];
            p[hand::joint(f + 1, 1)] = [v[1], 0.0, 0.0];
            p[hand::joint(f + 1, 2)] = [v[2], 0.0, 0.0];
        }
        p
    } else {
        let mut p = vec![[0.0; 3]; body::COUNT];
        // (relaxed hands)
        for side in 0..2 {
            put_hand(&mut p, side, HAND_RELAXED);
        }
        if let Some(r) = BODY_POSES.get(i) {
            for &(jt, a) in r.set {
                p[jt] = a;
            }
        }
        p
    }
}

/// The ready-made poses' names for a figure.
pub fn ready_names(figure: Figure) -> Vec<&'static str> {
    if figure.is_hand() {
        HAND_POSES.iter().map(|h| h.name).collect()
    } else {
        BODY_POSES.iter().map(|r| r.name).collect()
    }
}

/// Two poses mixed (`t` 0: `a`, 1: `b`).
pub fn mix(a: &[V3], b: &[V3], t: f32) -> Vec<V3> {
    a.iter()
        .zip(b)
        .map(|(x, y)| [0, 1, 2].map(|k| x[k] + (y[k] - x[k]) * t))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_angle_turns_about_its_own_axis() {
        let rig = body_rig(Figure::Woman, 7.0, 1.0);
        let mut pose = ready(Figure::Woman, 3);
        pose[body::L_SHOULDER] = [30.0, 20.0, 40.0];
        pose[body::R_HIP] = [-20.0, 10.0, 15.0];
        for i in [body::L_SHOULDER, body::R_HIP, body::CHEST, body::NECK] {
            let posed = rig.pose(&pose);
            let axes = rig.axes(i, &pose, &posed);
            // a point the joint carries: its first child
            let child = (0..rig.joints.len())
                .find(|c| rig.joints[*c].parent == Some(i))
                .unwrap();
            for (k, axis) in axes.iter().enumerate() {
                let l = rig.joints[i].limits[k];
                if l[0] == l[1] {
                    continue;
                }
                let d = 0.5_f32;
                let mut q = pose.clone();
                q[i][k] += d;
                let moved = rig.pose(&q);
                let got = sub(moved[child].1, posed[child].1);
                let r = sub(posed[child].1, posed[i].1);
                let want = mul(cross(*axis, r), d.to_radians());
                assert!(
                    len(sub(got, want)) < 0.02 * len(want).max(1e-3) + 1e-4,
                    "joint {i} angle {k}: {got:?} vs {want:?}"
                );
            }
        }
    }

    #[test]
    fn the_rest_pose_stands_where_it_was_made() {
        let r = Rig::of(Figure::Man, 7.5, 1.0);
        let w = r.pose(&vec![[0.0; 3]; body::COUNT]);
        for (i, jt) in r.joints.iter().enumerate() {
            assert!(len(sub(w[i].1, jt.at)) < 1e-4, "{}", jt.name);
        }
        // 7.5 heads tall: the head's top 7.5 above the ground (the feet at about 0)
        assert!((w[body::HEAD_TOP].1[1] - 7.5).abs() < 0.05);
    }

    #[test]
    fn bending_a_hip_brings_the_knee_forward_and_a_knee_takes_the_foot_back() {
        use body::*;
        let r = Rig::of(Figure::Woman, 7.0, 1.0);
        let mut p = vec![[0.0; 3]; COUNT];
        p[L_HIP] = [90.0, 0.0, 0.0];
        let w = r.pose(&p);
        assert!(w[L_KNEE].1[2] > 1.5, "knee forward: {:?}", w[L_KNEE].1);
        let mut p = vec![[0.0; 3]; COUNT];
        p[R_KNEE] = [-90.0, 0.0, 0.0];
        let w = r.pose(&p);
        assert!(w[R_ANKLE].1[2] < -1.0, "foot back: {:?}", w[R_ANKLE].1);
        // raising both arms out to the side: mirrored, the hands at the same height
        let mut p = vec![[0.0; 3]; COUNT];
        p[L_SHOULDER] = [0.0, 0.0, 90.0];
        p[R_SHOULDER] = [0.0, 0.0, 90.0];
        let w = r.pose(&p);
        assert!(w[L_HAND].1[0] > 2.0 && w[R_HAND].1[0] < -2.0);
        assert!((w[L_HAND].1[1] - w[R_HAND].1[1]).abs() < 1e-3);
        // and an elbow bends forward
        let mut p = vec![[0.0; 3]; COUNT];
        p[L_ELBOW] = [90.0, 0.0, 0.0];
        let w = r.pose(&p);
        assert!(w[L_WRIST].1[2] > 0.8, "{:?}", w[L_WRIST].1);
    }

    #[test]
    fn limits_hold_and_angles_come_back_from_turns() {
        use body::*;
        let r = Rig::of(Figure::Man, 7.5, 1.0);
        // a knee can't bend forward
        assert_eq!(r.clamp(L_KNEE, [40.0, 30.0, 10.0]), [0.0, 0.0, 0.0]);
        let mut p = vec![[0.0; 3]; COUNT];
        p[R_SHOULDER] = [40.0, 20.0, 30.0];
        let w = r.pose(&p);
        let back = r.angles_for(R_SHOULDER, &w[CHEST].0, &w[R_SHOULDER].0);
        for k in 0..3 {
            assert!((back[k] - p[R_SHOULDER][k]).abs() < 0.01, "{back:?}");
        }
    }

    #[test]
    fn every_ready_pose_is_inside_its_limits() {
        for fig in Figure::ALL {
            let r = Rig::of(fig, fig.heads(), 1.0);
            for i in 0..ready_names(fig).len() {
                let p = ready(fig, i);
                assert_eq!(p.len(), r.joints.len());
                for (k, a) in p.iter().enumerate() {
                    assert_eq!(
                        r.clamp(k, *a),
                        *a,
                        "{fig:?} {} {}",
                        ready_names(fig)[i],
                        r.joints[k].name
                    );
                }
            }
        }
    }

    #[test]
    fn a_chibi_is_two_and_a_half_big_heads_tall_and_still_poses() {
        use body::*;
        let r = Rig::of(Figure::Child, 2.5, 1.0);
        let rest = r.pose(&vec![[0.0; 3]; COUNT]);
        let hs = head_size(2.5);
        assert!(hs > 1.4, "the head is bigger than a grown-up's");
        // 2.5 of its own heads from the ground to the top of the head
        let top = rest[HEAD_TOP].1[1];
        assert!((top / hs - 2.5).abs() < 0.05, "{top} / {hs}");
        // the head is wider than the shoulders, as chibis are drawn
        assert!(
            0.36 * hs > rest[L_SHOULDER].1[0],
            "{:?}",
            rest[L_SHOULDER].1
        );
        // every ready pose, kept to its limits, keeps the feet under the hips and the
        // head above the chest: no joint folds through the body
        for i in 0..ready_names(Figure::Child).len() {
            let p: Vec<V3> = ready(Figure::Child, i)
                .iter()
                .enumerate()
                .map(|(k, a)| r.clamp(k, *a))
                .collect();
            let w = r.pose(&p);
            for (m, _) in &w {
                assert!(m.iter().flatten().all(|v| v.is_finite()));
            }
            let up = unit(sub(w[HEAD_TOP].1, w[NECK].1));
            let chest_up = unit(sub(w[NECK].1, w[CHEST].1));
            assert!(
                dot(up, chest_up) > 0.4,
                "{}: the head stays on top",
                ready_names(Figure::Child)[i]
            );
        }
        // a nod is gentler than a grown-up's: the big head would meet the chest
        let adult = Rig::of(Figure::Man, 7.5, 1.0);
        assert!(r.clamp(NECK, [90.0, 0.0, 0.0])[0] < adult.clamp(NECK, [90.0, 0.0, 0.0])[0]);
        // and 5 heads up, nothing changed: the head is a grown-up's
        assert_eq!(head_size(5.0), 1.0);
        assert_eq!(head_size(7.5), 1.0);
    }

    #[test]
    fn the_anime_presets_are_inside_the_range() {
        for (name, h) in PROPORTIONS {
            assert!((HEADS_MIN..=HEADS_MAX).contains(&h), "{name}");
            let r = Rig::of(Figure::Woman, h, 1.0);
            let w = r.pose(&vec![[0.0; 3]; body::COUNT]);
            let top = w[body::HEAD_TOP].1[1] / head_size(h);
            assert!((top - h).abs() < 0.05, "{name}: {top}");
        }
    }

    #[test]
    fn a_fist_curls_the_fingers_to_the_palm() {
        let r = Rig::of(Figure::Hand, 0.0, 1.0);
        let open = r.pose(&ready(Figure::Hand, 0));
        let fist = r.pose(&ready(Figure::Hand, 2));
        let tip = hand::joint(2, 3);
        assert!(fist[tip].1[1] < open[tip].1[1] - 0.5, "tip comes down");
        assert!(
            fist[tip].1[2] > 0.2,
            "towards the palm side: {:?}",
            fist[tip].1
        );
    }
}
