//! The pose mannequin (S14-T17; canvas menu › Pose mannequin…): a 3D figure (a man, a
//! woman, a child, or a hand) posed by dragging its joints, within sensible limits, with
//! body proportions (heads tall, build), a camera (round, up and down, the lens: wide to
//! long, for foreshortening) and a light. Ready-made poses, and your own saved
//! (`poses.json` in the config folder).
//!
//! - **Place as guide:** a faint, locked layer of the figure to draw over. The pose stays
//!   with the layer (`extra.mannequins`): the layer's menu › Pose the mannequin… changes it.
//! - **Use as reference:** the figure, white behind, in the Reference panel.
//! - **Gesture practice:** a random pose from a random angle in the Reference panel every
//!   30 s, 1 or 2 minutes, until stopped.
//!
//! Drawn on the processor ([`render`]); the figure is our own, made from simple shapes
//! ([`rig`]).

pub mod ik;
pub mod model;
pub mod render;
pub mod rig;
pub mod wood;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use self::render::{Close, GUIDE, View, WOOD};
use self::rig::{Figure, Rig, V3};
use super::Engine;
use crate::state::State;

/// Whether the 3D anime figures (the built-in ones and your own VRoid characters) are
/// offered. Off: only the wooden mannequin is (user's choice, 2026-12-18). Everything for
/// them stays, so a project posed with one still opens and shows it; true brings them back.
pub const THREE_D_FIGURES: bool = false;

/// The actions (`Action::Other`).
pub const GUIDE_OP: &str = "Mannequin: guide";
pub const REFERENCE_OP: &str = "Mannequin: reference";
pub const GESTURE_OP: &str = "Mannequin: gesture ";
pub const GESTURE_STOP: &str = "Mannequin: gesture stop";
pub const SAVE_OP: &str = "Mannequin: save ";
pub const FORGET_OP: &str = "Mannequin: forget ";
pub const LOAD_OP: &str = "Mannequin: load ";
/// A joint's angles: `<joint> <bend> <twist> <side>` (the Help's previews).
pub const JOINT_OP: &str = "Mannequin: joint ";
/// The pose's own undo and redo, the mirror, a limb copied to the other side, a joint
/// reset.
pub const UNDO_OP: &str = "Mannequin: undo";
pub const REDO_OP: &str = "Mannequin: redo";
pub const MIRROR_OP: &str = "Mannequin: mirror";
/// `<joint>`: its arm or leg copied to the other side
pub const COPY_SIDE_OP: &str = "Mannequin: copy side ";
/// `<id>`: the 3D figure posed (empty: the simple mannequin)
pub const FIGURE_OP: &str = "Mannequin: figure ";
/// `<id>`: a 3D figure taken out of your figures
pub const FORGET_FIGURE_OP: &str = "Mannequin: forget figure ";
/// a 3D figure in its own colours, or the guide's blue
pub const OWN_COLOURS_OP: &str = "Mannequin: own colours";
pub const GUIDE_COLOURS_OP: &str = "Mannequin: guide colours";
/// `<name> <0–1>`: a 3D figure's expression set (0 takes it off; the five moods and the
/// five mouth shapes each replace the others of their kind)
pub const FACE_OP: &str = "Mannequin: face ";
/// `<x> <y>`: where a 3D figure's eyes look (−1–1)
pub const GAZE_OP: &str = "Mannequin: gaze ";
/// Expressions one at a time of: the moods, the mouth's shapes.
pub const MOODS: [&str; 5] = ["happy", "angry", "sad", "relaxed", "surprised"];
pub const MOUTHS: [&str; 5] = ["aa", "ih", "ou", "ee", "oh"];
/// `<side> <i>`: a body's hand (0 left, 1 right) in the hand figure's ready-made pose `i`
pub const HAND_OP: &str = "Mannequin: hand ";
/// `<side> <0–1>`: a body's hand curled from open to a fist
pub const CURL_OP: &str = "Mannequin: curl ";
/// `<wrist or ankle>`: pinned where it is, or let go
pub const PIN_OP: &str = "Mannequin: pin ";
/// `<heads>`: the hips lowered (raised if less than 0), the feet planted
pub const CROUCH_OP: &str = "Mannequin: crouch ";
/// `<wrist or ankle> <x> <y> <z>`: reached to there
pub const REACH_OP: &str = "Mannequin: reach ";
/// `<joint>`
pub const RESET_JOINT_OP: &str = "Mannequin: reset joint ";
/// Move, size or turn a guide on the canvas ("… <layer id>", else the active guide layer,
/// or the one posed): the Transform tool's box round it, as a selection has.
pub const ADJUST_OP: &str = "Mannequin: move guide";
/// The most steps the pose's undo keeps.
pub const HISTORY_MAX: usize = 100;
/// Heads tall for the figure on the card (the Anime presets, and the Help's preview).
pub const HEADS_OP: &str = "Mannequin: heads ";

/// How faint a guide layer is.
pub const GUIDE_OPACITY: f32 = 0.4;
/// The gesture practice's times (seconds).
pub const GESTURE_TIMES: [u64; 3] = [30, 60, 120];
/// The reference picture's longest side.
const REF_SIZE: u32 = 900;
/// The most poses kept as yours.
pub const MINE_MAX: usize = 60;

/// A figure posed and seen: everything that makes its picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Spec {
    pub figure: Figure,
    pub heads: f32,
    /// in [`rig::BUILDS`]
    pub build: usize,
    /// each joint's bend, twist and side (degrees)
    pub pose: Vec<V3>,
    pub view: View,
    /// hands and feet pinned where they are (a body's): they stay as the rest moves
    pub pins: Vec<Pin>,
    /// a 3D figure (its id in your figures, [`model`]) posed in place of the simple
    /// mannequin; empty: none
    pub model: String,
    /// in its own colours (the standard mannequin's wood, a 3D figure's), else the
    /// guide's blue
    pub own_colours: bool,
    /// a 3D figure's expressions on (name, how much)
    pub faces: Vec<(String, f32)>,
    /// where a 3D figure's eyes look: −1–1 to its left, and up (0, 0: ahead)
    pub gaze: [f32; 2],
}

/// A hand or foot pinned: the wrist or ankle, and where it's held (the figure's units, as
/// [`rig::Rig::pose`] places it).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub end: usize,
    pub at: V3,
}

impl Default for Spec {
    fn default() -> Self {
        Spec::of(Figure::Man)
    }
}

impl Spec {
    /// A figure as it starts: standing, seen from a little to the side.
    pub fn of(figure: Figure) -> Spec {
        Spec {
            figure,
            heads: figure.heads(),
            build: 1,
            pose: rig::ready(figure, 0),
            view: View::default(),
            pins: Vec::new(),
            model: String::new(),
            own_colours: true,
            faces: Vec::new(),
            gaze: [0.0; 2],
        }
    }

    /// Whether the figure and pose are the same (how it's seen aside: the pose's undo
    /// leaves the camera alone).
    pub fn same_pose(&self, o: &Spec) -> bool {
        self.figure == o.figure
            && self.heads == o.heads
            && self.build == o.build
            && self.pose == o.pose
            && self.pins == o.pins
            && self.faces == o.faces
            && self.gaze == o.gaze
    }

    /// Expression `name` at `w` (0 takes it off); a mood or mouth shape replaces the others
    /// of its kind.
    pub fn set_face(&mut self, name: &str, w: f32) {
        let kind: &[&str] = if MOODS.contains(&name) {
            &MOODS
        } else if MOUTHS.contains(&name) {
            &MOUTHS
        } else {
            &[]
        };
        self.faces
            .retain(|(n, _)| n != name && !kind.contains(&n.as_str()));
        if w > 0.0 && w.is_finite() && !name.is_empty() {
            self.faces.push((name.to_string(), w.min(1.0)));
        }
    }

    /// How much expression `name` is on.
    pub fn face(&self, name: &str) -> f32 {
        self.faces
            .iter()
            .find(|(n, _)| n == name)
            .map_or(0.0, |f| f.1)
    }

    /// Whether `end` (a wrist or ankle) is pinned.
    pub fn pinned_at(&self, end: usize) -> Option<V3> {
        self.pins.iter().find(|p| p.end == end).map(|p| p.at)
    }

    /// `end` pinned where it is now, or let go.
    pub fn pin_toggled(&self, end: usize) -> Spec {
        let mut out = self.clone();
        if out.pins.iter().any(|p| p.end == end) {
            out.pins.retain(|p| p.end != end);
        } else if !self.figure.is_hand() && ik::chain(end).is_some() {
            let at = self.rig().pose(&self.pose)[end].1;
            out.pins.push(Pin { end, at });
        }
        out
    }

    /// The pins kept after a change from `prev`: a pinned limb moved itself takes its pin
    /// along; one that didn't reaches back to its pin (as the body under it moved).
    pub fn keep_pins(&self, prev: &Spec) -> Spec {
        let mut out = self.clone();
        if out.pins.is_empty() || out.figure.is_hand() {
            return out;
        }
        let rig = out.rig();
        let resized =
            prev.figure != out.figure || prev.heads != out.heads || prev.build != out.build;
        for i in 0..out.pins.len() {
            let Pin { end, at } = out.pins[i];
            let Some((u, l)) = ik::chain(end) else {
                continue;
            };
            let own = [u, l, end]
                .iter()
                .any(|&j| prev.pose.get(j) != out.pose.get(j));
            if own || resized {
                out.pins[i].at = rig.pose(&out.pose)[end].1;
            } else {
                ik::reach(&rig, &mut out.pose, end, at);
            }
        }
        out
    }

    /// The body moved by `by` (the figure's units) with `planted` hands and feet staying
    /// where they are (the pins among them move with the world, which is the same).
    pub fn body_moved(&self, planted: &[(usize, V3)], by: V3) -> Spec {
        let mut out = self.clone();
        if out.figure.is_hand() {
            return out;
        }
        let rig = out.rig();
        for &(end, at) in planted {
            let target = rig::sub(at, by);
            ik::reach(&rig, &mut out.pose, end, target);
            if let Some(p) = out.pins.iter_mut().find(|p| p.end == end) {
                p.at = target;
            }
        }
        out
    }

    /// What stays planted as the body moves: the feet (pinned or not) and the pinned hands.
    pub fn planted(&self) -> Vec<(usize, V3)> {
        if self.figure.is_hand() {
            return Vec::new();
        }
        let posed = self.rig().pose(&self.pose);
        let mut out: Vec<(usize, V3)> = self.pins.iter().map(|p| (p.end, p.at)).collect();
        for foot in [rig::body::L_ANKLE, rig::body::R_ANKLE] {
            if !out.iter().any(|(e, _)| *e == foot) {
                out.push((foot, posed[foot].1));
            }
        }
        out
    }

    /// The pose mirrored, left for right (a body; a hand stays as it is).
    pub fn mirrored(&self) -> Spec {
        let mut out = self.clone();
        if self.figure.is_hand() {
            return out;
        }
        for (l, r) in LIMBS_LEFT.iter().zip(LIMBS_RIGHT.iter()) {
            for (a, b) in l.clone().zip(r.clone()) {
                if a < out.pose.len() && b < out.pose.len() {
                    out.pose.swap(a, b);
                }
            }
        }
        // (the middle: twist and side turn the other way, bend stays)
        for i in 0..rig::body::L_SHOULDER.min(out.pose.len()) {
            out.pose[i][1] = -out.pose[i][1];
            out.pose[i][2] = -out.pose[i][2];
        }
        out.fixed()
    }

    /// Joint `j`'s arm or leg copied onto the other side (a body's limb joint), else None.
    pub fn limb_copied(&self, j: usize) -> Option<Spec> {
        let (from, to) = other_side(self.figure, j)?;
        let mut out = self.clone();
        for (a, b) in from.zip(to) {
            if a < out.pose.len() && b < out.pose.len() {
                out.pose[b] = out.pose[a];
            }
        }
        Some(out.fixed())
    }

    /// Joint `j` as it starts (the figure's first ready-made pose).
    pub fn joint_reset(&self, j: usize) -> Spec {
        let mut out = self.clone();
        let start = rig::ready(self.figure, 0);
        if let (Some(p), Some(v)) = (out.pose.get_mut(j), start.get(j)) {
            *p = *v;
        }
        out.fixed()
    }

    pub fn rig(&self) -> Rig {
        if let Some(m) = self.figure_model() {
            return m.rig.clone();
        }
        Rig::of(
            self.figure,
            self.heads,
            rig::BUILDS[self.build.min(rig::BUILDS.len() - 1)].1,
        )
    }

    /// Kept to what its figure can do (a pose from a file or another figure).
    pub fn fixed(mut self) -> Spec {
        // (a built-in 3D figure no longer shipped: the one that took its place)
        self.model = model::current_id(&self.model).to_string();
        self.heads = if self.heads.is_finite() {
            self.heads.clamp(rig::HEADS_MIN, rig::HEADS_MAX)
        } else {
            self.figure.heads()
        };
        // (after the heads: a chibi's neck turns less far)
        let rig = self.rig();
        // (a pose from before the body had fingers: relaxed hands)
        if self.pose.len() < rig.joints.len() {
            let start = rig::ready(self.figure, 0);
            let n = self.pose.len();
            self.pose
                .extend((n..rig.joints.len()).map(|i| start.get(i).copied().unwrap_or_default()));
        }
        self.pose.truncate(rig.joints.len());
        self.pose = self
            .pose
            .iter()
            .enumerate()
            .map(|(i, a)| rig.clamp(i, *a))
            .collect();
        let hand = self.figure.is_hand();
        self.pins
            .retain(|p| !hand && ik::chain(p.end).is_some() && p.at.iter().all(|v| v.is_finite()));
        self.pins.dedup_by_key(|p| p.end);
        let v = &mut self.view;
        let fin = |x: f32, d: f32| if x.is_finite() { x } else { d };
        v.lens = fin(v.lens, 50.0).clamp(10.0, 300.0);
        v.zoom = fin(v.zoom, 1.0).clamp(0.2, 5.0);
        v.pitch = fin(v.pitch, 0.0).clamp(-85.0, 85.0);
        v.yaw = fin(v.yaw, 0.0);
        v.light = fin(v.light, -40.0);
        v.light_up = fin(v.light_up, 40.0).clamp(-89.0, 89.0);
        self
    }

    /// Its 3D figure, if it has one and it's here (a project from elsewhere may name one
    /// this computer hasn't got: the simple mannequin stands in, in the same pose).
    pub fn figure_model(&self) -> Option<Arc<model::Model>> {
        if self.model.is_empty() || self.figure.is_hand() {
            return None;
        }
        model::get(&self.model)
    }

    /// A 3D figure's picture in `colours`.
    #[allow(clippy::too_many_arguments)]
    fn draw_model(
        &self,
        m: &model::Model,
        w: u32,
        h: u32,
        colours: model::Colours,
        close: Close,
        fast: bool,
        held: Option<render::Camera>,
    ) -> render::Drawn {
        let (eyes, looks) = m.eyes_for(self.gaze);
        let mut faces = self.faces.clone();
        faces.extend(looks);
        m.draw(
            &self.pose, &faces, eyes, &self.view, w, h, colours, close, fast, held,
        )
    }

    /// How a 3D figure shows as a guide: its colours, or the guide's blue.
    fn guide_colours(&self) -> model::Colours {
        if self.own_colours {
            model::Colours::Own
        } else {
            model::Colours::Guide(GUIDE)
        }
    }

    /// The picture on screen: seen `close`r, rougher while `fast`.
    pub fn draw_close(
        &self,
        w: u32,
        h: u32,
        close: Close,
        fast: bool,
        held: Option<render::Camera>,
    ) -> render::Drawn {
        self.draw_close_lit(w, h, close, fast, held, None)
    }

    /// [`Spec::draw_close`] lit by the light sources' `lamps` (None: its own light).
    pub fn draw_close_lit(
        &self,
        w: u32,
        h: u32,
        close: Close,
        fast: bool,
        held: Option<render::Camera>,
        lamps: Option<&render::Lamps>,
    ) -> render::Drawn {
        if let Some(m) = self.figure_model() {
            return self.draw_model(&m, w, h, self.guide_colours(), close, fast, held);
        }
        render::draw_lit(
            &self.rig(),
            &self.pose,
            &self.view,
            w,
            h,
            self.look(),
            close,
            fast,
            held,
            lamps,
        )
    }

    /// The picture, `w`×`h`, in the guide's colours or a wooden mannequin's.
    pub fn draw(&self, w: u32, h: u32, wood: bool) -> render::Drawn {
        self.draw_lit(w, h, wood, None)
    }

    /// [`Spec::draw`] lit by the light sources' `lamps` (None: its own light).
    pub fn draw_lit(
        &self,
        w: u32,
        h: u32,
        wood: bool,
        lamps: Option<&render::Lamps>,
    ) -> render::Drawn {
        if let Some(m) = self.figure_model() {
            // (a reference shows its own colours; a guide as chosen)
            let c = if wood {
                model::Colours::Own
            } else {
                self.guide_colours()
            };
            return self.draw_model(&m, w, h, c, Close::default(), false, None);
        }
        render::draw_lit(
            &self.rig(),
            &self.pose,
            &self.view,
            w,
            h,
            if wood { &WOOD } else { self.look() },
            Close::default(),
            false,
            None,
            lamps,
        )
    }

    /// The standard (wooden) mannequin's colours: its wood, or the guide's blue.
    fn look(&self) -> &'static render::Look {
        if self.own_colours { &WOOD } else { &GUIDE }
    }
}

/// The body's limbs, left and right: the arms, the legs, the hands' fingers (joint numbers).
const LIMBS_LEFT: [std::ops::RangeInclusive<usize>; 3] = [
    rig::body::L_SHOULDER..=rig::body::L_HAND,
    rig::body::L_HIP..=rig::body::L_TOE,
    rig::body::FINGERS..=rig::body::FINGERS + 19,
];
const LIMBS_RIGHT: [std::ops::RangeInclusive<usize>; 3] = [
    rig::body::R_SHOULDER..=rig::body::R_HAND,
    rig::body::R_HIP..=rig::body::R_TOE,
    rig::body::FINGERS + 20..=rig::body::FINGERS + 39,
];

/// Joint `j`'s limb and the same limb on the other side, for a body.
fn other_side(
    figure: Figure,
    j: usize,
) -> Option<(
    std::ops::RangeInclusive<usize>,
    std::ops::RangeInclusive<usize>,
)> {
    if figure.is_hand() {
        return None;
    }
    for (l, r) in LIMBS_LEFT.iter().zip(LIMBS_RIGHT.iter()) {
        if l.contains(&j) {
            return Some((l.clone(), r.clone()));
        }
        if r.contains(&j) {
            return Some((r.clone(), l.clone()));
        }
    }
    None
}

/// What the copy to the other side says for joint `j` ("Copy to the right arm"), if its
/// limb can be copied.
pub fn copy_side_name(figure: Figure, j: usize) -> Option<&'static str> {
    let (from, _) = other_side(figure, j)?;
    let left = LIMBS_LEFT.contains(&from);
    let (i, _) = LIMBS_LEFT
        .iter()
        .zip(LIMBS_RIGHT.iter())
        .enumerate()
        .find(|(_, (l, r))| **l == from || **r == from)?;
    Some(match (i, left) {
        (0, true) => "Copy to the right arm",
        (0, false) => "Copy to the left arm",
        (1, true) => "Copy to the right leg",
        (1, false) => "Copy to the left leg",
        (_, true) => "Copy to the right hand",
        (_, false) => "Copy to the left hand",
    })
}

/// Camera angles to start from, one click each: (name, round, up, lens).
pub const ANGLES: [(&str, f32, f32, f32); 5] = [
    ("Eye level", 25.0, 5.0, 50.0),
    ("Low", 20.0, -30.0, 28.0),
    ("Worm's eye", 15.0, -60.0, 18.0),
    ("High", 30.0, 35.0, 35.0),
    ("Bird's eye", 10.0, 70.0, 24.0),
];

/// The mannequin card, the poses kept, the guide layers and the gesture practice.
#[derive(Debug, Clone, Default)]
pub struct Mannequin {
    pub open: bool,
    pub spec: Spec,
    /// the light sources' lights (Guides › Light sources) while they show: the figure is
    /// lit by them on screen, as a guide and as a reference
    pub lamps: Option<render::Lamps>,
    /// the joint picked (its angles show)
    pub picked: Option<usize>,
    /// the card's tab: Pose, Figure, Camera
    pub tab: usize,
    /// a drag on the figure under way: the joint pulled (None: turning the view), and where
    /// the pointer was
    pub drag: Option<(Option<usize>, f32, f32)>,
    /// the guide layer being posed again (its painter id), if any
    pub guide: Option<u32>,
    /// guide layers and their poses (painter ids; kept with the project)
    pub guides: Vec<(u32, Spec)>,
    /// your poses (read from the config folder when first wanted)
    pub mine: Option<Vec<(String, Spec)>>,
    /// the name a pose is saved as
    pub save_name: String,
    /// the gesture practice running: every how long, when the next pose comes, how many
    pub gesture: Option<Gesture>,
    /// the card's picture: for which spec, size, close look and whether drawn fast
    pub shown: Option<Shown>,
    /// popped out: the pose room, filling the window
    pub popped: bool,
    /// the pose room's in its own window (the main window shows a note); asked for it
    pub in_window: bool,
    pub wants_window: bool,
    /// the main window asks its pose window to come back
    pub bring_back: bool,
    /// pose windows opened (for the practice lessons)
    pub windowed: u32,
    /// the closer look on screen (zoom and pan; not the guide's)
    pub close: Close,
    /// a pan of the closer look under way: where the pointer was
    pub panning: Option<(f32, f32)>,
    /// a rotation ring being dragged
    pub ring: Option<RingDrag>,
    /// dragging a hand or foot moves the whole arm or leg (and the hips crouch, the feet
    /// planted)
    pub ik: bool,
    /// a hand, foot or the hips being dragged that way
    pub ik_drag: Option<IkDrag>,
    /// the camera held still while a drag is under way
    pub held: Option<render::Camera>,
    /// hands and feet moved by dragging them (for the practice lessons)
    pub reached: u32,
    /// a body's hands posed or curled (for the practice lessons)
    pub hands_posed: u32,
    /// a 3D figure's expressions or eyes set (for the practice lessons)
    pub faced: u32,
    /// the eyes' pad being dragged
    pub gaze_held: bool,
    /// gesture poses shown (for the practice lessons)
    pub gesture_poses: u32,
    /// guides placed (for the practice lessons)
    pub placed: u32,
    /// joints posed in the pose room up close (for the practice lessons)
    pub close_posed: u32,
    /// the pose's own undo: earlier poses, and those undone (newest last)
    pub past: Vec<Spec>,
    pub undone: Vec<Spec>,
    /// the pose as last settled (a change from it is a step, when no drag is under way)
    pub settled: Option<Spec>,
    /// angles turned with a ring (for the practice lessons)
    pub ringed: u32,
    /// poses mirrored or limbs copied across (for the practice lessons)
    pub sided: u32,
    /// your 3D figures (id, title), read when first wanted
    pub figures: Option<Vec<(String, String)>>,
    /// a figure being chosen (the file dialog) or read (on a thread)
    pub asking: Waiting<crate::shell::dialog::Asked>,
    pub reading: Waiting<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// the mannequin has the keyboard's Ctrl+Z (popped out, or clicked last)
    pub keys: bool,
    /// where the card's picture is on screen (x, y, w, h; set as it's drawn)
    pub area: [f32; 4],
    /// a guide on the canvas being moved, sized or turned with the Transform tool's box
    /// (as a selection is), unlocked meanwhile and locked again when it's kept
    pub adjusting: Option<Adjusting>,
    /// where each guide was moved to on the canvas (painter ids): posing it again keeps
    /// the new pose there
    pub places: std::collections::BTreeMap<u32, [f32; 6]>,
    /// guides moved on the canvas (for the practice lessons)
    pub moved: u32,
}

/// A guide being moved on the canvas: its layer, its paint's box when it started (a box
/// that changed: the move was kept, not cancelled), and the box's map as last seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adjusting {
    pub layer: u32,
    pub bounds: Option<[f32; 4]>,
    pub m: [f32; 6],
}

/// Something under way that a copy of the state doesn't take along (a dialog's answer, a
/// thread's result).
pub struct Waiting<T>(pub Option<T>);

impl<T> Default for Waiting<T> {
    fn default() -> Self {
        Waiting(None)
    }
}

impl<T> Clone for Waiting<T> {
    fn clone(&self) -> Self {
        Waiting(None)
    }
}

impl<T> std::fmt::Debug for Waiting<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Waiting(…)"
        } else {
            "Waiting(none)"
        })
    }
}

/// A ring being dragged: the joint, which angle (bend, twist, side), the angle as the drag
/// began and how far it's turned since (degrees), where on the ring it's held (radians)
/// and where the pointer was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingDrag {
    pub joint: usize,
    pub k: usize,
    pub start: f32,
    pub turned: f32,
    pub at: f32,
    pub last: (f32, f32),
}

/// A hand, foot (its wrist or ankle) or the hips (0) being dragged: how deep it is from the
/// camera, where it was grabbed in the world, and what stays planted (the hips).
#[derive(Debug, Clone, PartialEq)]
pub struct IkDrag {
    pub end: usize,
    pub depth: f32,
    pub grabbed: V3,
    pub planted: Vec<(usize, V3)>,
}

/// The picture on screen and what it was drawn for.
#[derive(Debug, Clone)]
pub struct Shown {
    pub spec: Spec,
    pub w: u32,
    pub h: u32,
    pub close: Close,
    pub fast: bool,
    /// the light sources it was lit by
    pub lamps: Option<render::Lamps>,
    pub drawn: Arc<render::Drawn>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gesture {
    pub every: Duration,
    pub next: Instant,
    pub count: u32,
    /// the random numbers' state
    seed: u64,
}

impl Gesture {
    pub fn left(&self, now: Instant) -> Duration {
        self.next.saturating_duration_since(now)
    }
}

/// A small random number generator (xorshift): the same seed, the same poses.
fn next(seed: &mut u64) -> f32 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// A random pose for `figure`: two ready-made ones mixed, varied a little, seen from a
/// random angle.
pub fn random_spec(figure: Figure, heads: f32, build: usize, seed: &mut u64) -> Spec {
    let names = rig::ready_names(figure);
    let pick = |s: &mut u64| ((next(s) * names.len() as f32) as usize).min(names.len() - 1);
    let (a, b) = (pick(seed), pick(seed));
    let t = next(seed) * 0.6;
    let mut pose = rig::mix(&rig::ready(figure, a), &rig::ready(figure, b), t);
    for p in pose.iter_mut() {
        for v in p.iter_mut() {
            *v += (next(seed) - 0.5) * 24.0;
        }
    }
    let lens = render::LENSES
        [((next(seed) * render::LENSES.len() as f32) as usize).min(render::LENSES.len() - 1)];
    Spec {
        figure,
        heads,
        build,
        pose,
        view: View {
            yaw: next(seed) * 360.0 - 180.0,
            pitch: next(seed) * 70.0 - 30.0,
            lens,
            ..View::default()
        },
        pins: Vec::new(),
        model: String::new(),
        own_colours: true,
        faces: Vec::new(),
        gaze: [0.0; 2],
    }
    .fixed()
}

/// A picture as PNG bytes (straight RGBA8 over white).
fn png_over_white(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let flat: Vec<u8> = rgba
        .chunks(4)
        .flat_map(|p| {
            let a = p[3] as u32;
            let c = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
            [c(p[0]), c(p[1]), c(p[2]), 255]
        })
        .collect();
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut wr) = enc.write_header() {
            let _ = wr.write_image_data(&flat);
        }
    }
    out
}

/// The reference picture's size: the canvas's shape, its longest side [`REF_SIZE`].
fn ref_size(e: &Engine) -> (u32, u32) {
    let (w, h) = (e.painter.width().max(1), e.painter.height().max(1));
    let k = REF_SIZE as f32 / w.max(h) as f32;
    (
        ((w as f32 * k).round() as u32).max(64),
        ((h as f32 * k).round() as u32).max(64),
    )
}

/// The spec as a reference picture, named `name`, shown in the Reference panel.
fn to_reference(e: &Engine, s: &mut State, spec: &Spec, name: &str) -> bool {
    let (w, h) = ref_size(e);
    let lamps = s.mannequin.lamps.clone();
    let d = spec.draw_lit(w, h, true, lamps.as_ref());
    let bytes = png_over_white(&d.rgba, w, h);
    match s.tooling.refs.add(name, bytes) {
        Ok(()) => {
            s.tooling.refs.showing = true;
            true
        }
        Err(why) => {
            s.project.note = why;
            false
        }
    }
}

/// The spec as a guide layer: a new faint, locked layer above the active one (or in place
/// of the guide being posed again). Its painter id.
fn place_guide(e: &mut Engine, s: &mut State) -> Option<u32> {
    let spec = s.mannequin.spec.clone();
    let (w, h) = (e.painter.width(), e.painter.height());
    let lamps = s.mannequin.lamps.clone();
    let rgba = guide_pixels(&spec, w, h, lamps.as_ref());
    // (a guide being moved: kept where it's been put first)
    if s.mannequin.adjusting.is_some() {
        e.apply(s, &crate::state::Action::Other("Transform: commit".into()));
        adjust_tick(e, s);
    }
    let old = s
        .mannequin
        .guide
        .filter(|id| e.painter.layers().iter().any(|l| l.id == *id));
    if let Some(id) = old {
        e.painter.set_active_layer(id);
    }
    let place = old.and_then(|id| s.mannequin.places.get(&id).copied());
    let name = match spec.figure {
        Figure::Hand => "Hand guide",
        _ => "Pose guide",
    };
    let id = e.painter.add_layer(name);
    if id == 0 {
        s.project.note = "No more layers can be added.".into();
        return None;
    }
    // (the whole canvas, whatever's selected: the selection is put back after)
    let sel = e
        .painter
        .has_selection()
        .then(|| e.painter.selection_mask());
    e.painter.deselect();
    let painted = e.painter.paint_image(0, 0, w, h, &rgba, 1.0);
    if let Some(m) = &sel {
        e.painter.restore_selection(m);
    }
    if !painted {
        // (nothing drawn: the new layer goes, the old guide stays)
        e.painter.delete_layer(id);
        if let Some(old) = old {
            e.painter.set_active_layer(old);
        }
        s.project.note = "The guide couldn't be drawn just now: try again.".into();
        super::frames::sync(e, s);
        return None;
    }
    // (a guide moved on the canvas: the new pose goes where the old one was put)
    if let Some(m) = place {
        let depth = e.painter.undo_depth();
        if e.painter.transform_begin_layers(&[id]).len() == 4 {
            e.painter.transform_preview(m);
            e.painter.transform_commit();
            s.mannequin.places.insert(id, m);
        }
        while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.opacity = GUIDE_OPACITY;
        p.locked = true;
        e.painter.set_layer_props(id, p, true);
    }
    // (the old guide's pose stays listed: Undo brings that layer back, posable again)
    if let Some(old) = old {
        e.painter.delete_layer(old);
    }
    s.mannequin.guides.push((id, spec));
    s.mannequin.guide = Some(id);
    s.mannequin.placed += 1;
    super::frames::sync(e, s);
    super::frames::adopt(e, s, id);
    Some(id)
}

/// The guide on the canvas ready to move, size or turn, as a selection is: picked,
/// unlocked, the Transform tool's box round its figure. It's locked again when the move is
/// kept or cancelled ([`adjust_tick`]).
fn adjust(e: &mut Engine, s: &mut State, id: u32) -> bool {
    if !e.painter.layers().iter().any(|l| l.id == id) {
        return false;
    }
    if s.mannequin.adjusting.is_some_and(|a| a.layer == id) && s.tooling.transform.is_some() {
        return true;
    }
    super::tools::colour::activate(e, s, id);
    if e.painter.active_layer() != id {
        return false;
    }
    // (the whole figure moves, whatever's selected)
    if e.painter.has_selection() {
        e.painter.deselect();
        super::tools::refresh_selection(e, s);
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.locked = false;
        p.visible = true;
        e.painter.set_layer_props(id, p, false);
    }
    super::frames::sync(e, s);
    s.mannequin.adjusting = Some(Adjusting {
        layer: id,
        bounds: e.painter.layer_bounds(id),
        m: super::tools::geom::IDENTITY,
    });
    e.apply(s, &crate::state::Action::Other("Transform".into()));
    s.project.note = "Drag the guide to move it, its corners to size it, just outside them to turn it. Press Done (or pick another tool) to keep it.".into();
    true
}

/// A guide being moved: the box's map followed; once the move's kept (or cancelled), the
/// guide is locked again and where it went remembered. Whether it ended now.
pub fn adjust_tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(a) = s.mannequin.adjusting else {
        return false;
    };
    let gone = !e.painter.layers().iter().any(|l| l.id == a.layer);
    if !gone
        && e.painter.active_layer() == a.layer
        && let Some(b) = s.tooling.transform
    {
        if b.shape == crate::shell::view::MoveShape::Plain {
            s.mannequin.adjusting = Some(Adjusting { m: b.m, ..a });
        }
        return false;
    }
    s.mannequin.adjusting = None;
    if gone {
        return true;
    }
    // (moved: the box's map on top of where it was before)
    let now = e.painter.layer_bounds(a.layer);
    if now != a.bounds && a.m != super::tools::geom::IDENTITY {
        let before = s
            .mannequin
            .places
            .get(&a.layer)
            .copied()
            .unwrap_or(super::tools::geom::IDENTITY);
        s.mannequin
            .places
            .insert(a.layer, super::tools::geom::compose(a.m, before));
        s.mannequin.moved += 1;
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == a.layer) {
        let mut p = l.props.clone();
        p.locked = true;
        e.painter.set_layer_props(a.layer, p, false);
    }
    super::frames::sync(e, s);
    true
}

/// The guide's pixels at canvas size. A very large canvas gets the figure drawn smaller and
/// scaled up (a faint guide needn't be sharper; drawing it full size would take gigabytes).
fn guide_pixels(spec: &Spec, w: u32, h: u32, lamps: Option<&render::Lamps>) -> Vec<u8> {
    const MAX_SIDE: u32 = 2048;
    if w.max(h) <= MAX_SIDE {
        return spec.draw_lit(w, h, false, lamps).rgba;
    }
    let k = MAX_SIDE as f32 / w.max(h) as f32;
    let (sw, sh) = (
        ((w as f32 * k).round() as u32).max(1),
        ((h as f32 * k).round() as u32).max(1),
    );
    let small = spec.draw_lit(sw, sh, false, lamps).rgba;
    match image::RgbaImage::from_raw(sw, sh, small) {
        Some(img) => {
            image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle).into_raw()
        }
        None => vec![0; (w * h * 4) as usize],
    }
}

/// The poses in the content packs this person can use (S17-T04): (`<pose> · <pack>`, the
/// pose). Ones this version can't read are left out.
pub fn pack_poses() -> Vec<(String, Spec)> {
    let mut out = Vec::new();
    for p in crate::packs::usable(packs::Kind::Poses) {
        if let packs::Items::Poses(list) = &p.items {
            for it in list {
                if let Ok(spec) = serde_json::from_value::<Spec>(it.pose.clone()) {
                    out.push((format!("{} · {}", it.name, p.name), spec.fixed()));
                }
            }
        }
    }
    out
}

/// Where your poses are kept.
fn mine_path() -> std::path::PathBuf {
    crate::paths::config_dir().join("poses.json")
}

/// Your poses, read once.
pub fn mine(m: &mut Mannequin) -> &mut Vec<(String, Spec)> {
    m.mine.get_or_insert_with(|| {
        // (each pose on its own: one this version can't read doesn't lose the others)
        std::fs::read(mine_path())
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
            .map(|v| {
                v.into_iter()
                    .filter_map(|p| serde_json::from_value::<(String, Spec)>(p).ok())
                    .map(|(n, s)| (n, s.fixed()))
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// Your poses written (to a new file first, then put in place). Whether it worked.
fn write_mine(m: &Mannequin) -> bool {
    let Some(list) = &m.mine else {
        return false;
    };
    let Ok(b) = serde_json::to_vec_pretty(list) else {
        return false;
    };
    let p = mine_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = p.with_extension("json.new");
    std::fs::write(&tmp, b).is_ok() && std::fs::rename(&tmp, &p).is_ok()
}

/// The first "My pose N" not taken.
pub fn free_name(list: &[(String, Spec)]) -> String {
    (1..)
        .map(|n| format!("My pose {n}"))
        .find(|n| !list.iter().any(|(m, _)| m == n))
        .unwrap_or_default()
}

/// The mannequin's actions. Whether `name` was one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    act_with(Some(e), s, name)
}

/// Whether action `name` needs the drawing (a guide layer, the Reference panel): the pose
/// window sends those to the main window; the rest it does itself ([`act_pose`]).
pub fn needs_drawing(name: &str) -> bool {
    name == GUIDE_OP
        || name == REFERENCE_OP
        || name.starts_with(ADJUST_OP)
        || name == GESTURE_STOP
        || name.starts_with(GESTURE_OP)
}

/// A mannequin action that only changes the pose (no drawing): the pose window's own.
pub fn act_pose(s: &mut State, name: &str) -> bool {
    !needs_drawing(name) && act_with(None, s, name)
}

fn act_with(e: Option<&mut Engine>, s: &mut State, name: &str) -> bool {
    // (a change made on the card and not yet a step becomes one first; an action that
    // changes the pose is then a step of its own)
    let ours = name.starts_with("Mannequin: ");
    let own_history = name == UNDO_OP || name == REDO_OP;
    if ours && !own_history {
        settle(&mut s.mannequin, false);
    }
    let before = s.mannequin.spec.clone();
    let known = act_on(e, s, name);
    if ours && !own_history {
        s.mannequin.spec = s.mannequin.spec.keep_pins(&before);
        settle(&mut s.mannequin, false);
    }
    known
}

fn act_on(e: Option<&mut Engine>, s: &mut State, name: &str) -> bool {
    if needs_drawing(name) {
        let Some(e) = e else {
            return false;
        };
        return act_drawing(e, s, name);
    }
    act_pose_only(s, name)
}

/// The actions that need the drawing.
fn act_drawing(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        GUIDE_OP => {
            place_guide(e, s);
        }
        n if n.starts_with(ADJUST_OP) => {
            // (a guide named, else the active layer when it's a guide, else the one posed)
            let a = e.painter.active_layer();
            let id = n[ADJUST_OP.len()..]
                .trim()
                .parse::<u32>()
                .ok()
                .or_else(|| s.mannequin.guides.iter().any(|(g, _)| *g == a).then_some(a))
                .or(s.mannequin.guide)
                .filter(|id| s.mannequin.guides.iter().any(|(g, _)| g == id));
            if let Some(id) = id {
                adjust(e, s, id);
            }
        }
        REFERENCE_OP => {
            let spec = s.mannequin.spec.clone();
            let n = s.tooling.refs.pics.len() + 1;
            to_reference(e, s, &spec, &format!("Mannequin {n}"));
        }
        GESTURE_STOP => s.mannequin.gesture = None,
        n if n.starts_with(GESTURE_OP) => {
            let secs: u64 = n[GESTURE_OP.len()..]
                .trim()
                .parse()
                .unwrap_or(60)
                .clamp(5, 3600);
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9e37_79b9, |d| d.as_nanos() as u64)
                | 1;
            s.mannequin.gesture = Some(Gesture {
                every: Duration::from_secs(secs),
                next: Instant::now(),
                count: 0,
                seed,
            });
            // (the first pose comes at once)
            tick(e, s, Instant::now());
        }
        _ => return false,
    }
    true
}

/// The actions that only change the pose.
fn act_pose_only(s: &mut State, name: &str) -> bool {
    match name {
        n if n.starts_with(SAVE_OP) => {
            let name = n[SAVE_OP.len()..].trim().to_string();
            if name.is_empty() {
                return true;
            }
            let spec = s.mannequin.spec.clone();
            let list = mine(&mut s.mannequin);
            list.retain(|(n, _)| *n != name);
            list.insert(0, (name.clone(), spec));
            list.truncate(MINE_MAX);
            s.project.note = if write_mine(&s.mannequin) {
                format!("Pose saved as {name}.")
            } else {
                format!("{name} is kept for now, but couldn't be saved to the config folder.")
            };
        }
        n if n.starts_with(HEADS_OP) => {
            if let Ok(h) = n[HEADS_OP.len()..].trim().parse::<f32>()
                && !s.mannequin.spec.figure.is_hand()
            {
                s.mannequin.spec.heads = h;
                s.mannequin.spec = s.mannequin.spec.clone().fixed();
            }
        }
        UNDO_OP | REDO_OP => step(&mut s.mannequin, name == REDO_OP),
        MIRROR_OP => {
            s.mannequin.spec = s.mannequin.spec.mirrored();
            s.mannequin.sided += 1;
        }
        n if n.starts_with(COPY_SIDE_OP) => {
            if let Ok(j) = n[COPY_SIDE_OP.len()..].trim().parse::<usize>()
                && let Some(sp) = s.mannequin.spec.limb_copied(j)
            {
                s.mannequin.spec = sp;
                s.mannequin.sided += 1;
            }
        }
        n if n.starts_with(FACE_OP) => {
            let rest = n[FACE_OP.len()..].trim();
            if let Some((name, w)) = rest.rsplit_once(' ')
                && let Ok(w) = w.trim().parse::<f32>()
            {
                s.mannequin.spec.set_face(name.trim(), w);
                s.mannequin.faced += 1;
            }
        }
        n if n.starts_with(GAZE_OP) => {
            let v: Vec<f32> = n[GAZE_OP.len()..]
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if let [x, y] = v[..] {
                s.mannequin.spec.gaze = [x, y];
                s.mannequin.spec = s.mannequin.spec.clone().fixed();
            }
        }
        OWN_COLOURS_OP => s.mannequin.spec.own_colours = true,
        GUIDE_COLOURS_OP => s.mannequin.spec.own_colours = false,
        n if n.starts_with(FORGET_FIGURE_OP) => {
            let id = n[FORGET_FIGURE_OP.len()..].trim();
            model::forget(id);
            if s.mannequin.spec.model == id {
                s.mannequin.spec.model.clear();
            }
            s.mannequin.figures = None;
        }
        n if n.starts_with(FIGURE_OP) => {
            let id = n[FIGURE_OP.len()..].trim().to_string();
            let sp = &mut s.mannequin.spec;
            if id.is_empty() {
                sp.model.clear();
            } else if model::get(&id).is_some() {
                // (a body figure under it: the hand has no 3D figures)
                if sp.figure.is_hand() {
                    *sp = Spec::of(Figure::Woman);
                }
                sp.model = id;
                sp.pins.clear();
                s.mannequin.picked = None;
            } else {
                s.project.note = "That figure isn't on this computer any more.".into();
            }
        }
        n if n.starts_with(HAND_OP) || n.starts_with(CURL_OP) => {
            let curl = n.starts_with(CURL_OP);
            let v: Vec<f32> = n[HAND_OP.len().min(CURL_OP.len())..]
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if let [side, x] = v[..]
                && (side == 0.0 || side == 1.0)
                && x.is_finite()
                && !s.mannequin.spec.figure.is_hand()
            {
                s.mannequin.hands_posed += 1;
                let pose = &mut s.mannequin.spec.pose;
                if curl {
                    rig::curl_hand(pose, side as usize, x);
                } else if x >= 0.0 && (x as usize) < rig::HAND_POSES.len() {
                    rig::put_hand(pose, side as usize, x as usize);
                }
            }
        }
        n if n.starts_with(PIN_OP) => {
            if let Ok(end) = n[PIN_OP.len()..].trim().parse::<usize>() {
                s.mannequin.spec = s.mannequin.spec.pin_toggled(end);
            }
        }
        n if n.starts_with(CROUCH_OP) => {
            if let Ok(by) = n[CROUCH_OP.len()..].trim().parse::<f32>()
                && by.is_finite()
            {
                let sp = &s.mannequin.spec;
                let planted = sp.planted();
                s.mannequin.spec = sp.body_moved(&planted, [0.0, -by, 0.0]);
            }
        }
        n if n.starts_with(REACH_OP) => {
            let v: Vec<f32> = n[REACH_OP.len()..]
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if let [end, x, y, z] = v[..]
                && end >= 0.0
                && ik::chain(end as usize).is_some()
                && !s.mannequin.spec.figure.is_hand()
            {
                let rig = s.mannequin.spec.rig();
                ik::reach(&rig, &mut s.mannequin.spec.pose, end as usize, [x, y, z]);
            }
        }
        n if n.starts_with(RESET_JOINT_OP) => {
            if let Ok(j) = n[RESET_JOINT_OP.len()..].trim().parse::<usize>() {
                s.mannequin.spec = s.mannequin.spec.joint_reset(j);
            }
        }
        n if n.starts_with(JOINT_OP) => {
            let v: Vec<f32> = n[JOINT_OP.len()..]
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if let [j, b, t, sd] = v[..]
                && (j as usize) < s.mannequin.spec.pose.len()
                && j >= 0.0
            {
                s.mannequin.spec.pose[j as usize] = [b, t, sd];
                s.mannequin.spec = s.mannequin.spec.clone().fixed();
            }
        }
        n if n.starts_with(LOAD_OP) => {
            if let Ok(i) = n[LOAD_OP.len()..].trim().parse::<usize>()
                && let Some((_, spec)) = mine(&mut s.mannequin).get(i).cloned()
            {
                s.mannequin.spec = spec;
                s.mannequin.picked = None;
            }
        }
        n if n.starts_with(FORGET_OP) => {
            if let Ok(i) = n[FORGET_OP.len()..].trim().parse::<usize>() {
                let list = mine(&mut s.mannequin);
                if i < list.len() {
                    list.remove(i);
                    write_mine(&s.mannequin);
                }
            }
        }
        _ => return false,
    }
    true
}

/// Your 3D figures (id, title), read once.
pub fn figures(m: &mut Mannequin) -> &[(String, String)] {
    m.figures.get_or_insert_with(model::library)
}

/// Reads a figure from `path` on a thread; [`take_read`] picks it up.
pub fn start_reading(m: &mut Mannequin, path: std::path::PathBuf) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let r = std::fs::read(&path)
            .map_err(|e| format!("the figure couldn't be read: {e}"))
            .and_then(|b| {
                if b.len() > ppstudio::MODEL_MAX {
                    return Err("the figure's file is too big".into());
                }
                model::add_figure(&b).map(|(id, _)| id)
            });
        let _ = tx.send(r);
    });
    m.reading = Waiting(Some(rx));
}

/// The figure chosen or read, once there is one: its action (posing it), or a note why
/// not. Whether something's still under way.
pub fn take_read(s: &mut State) -> bool {
    let m = &mut s.mannequin;
    if let Some(a) = &m.asking.0
        && let Some(answer) = a.answer()
    {
        m.asking = Waiting(None);
        if let Some(path) = answer {
            start_reading(m, path);
        }
    }
    if let Some(rx) = &m.reading.0 {
        match rx.try_recv() {
            Ok(Ok(id)) => {
                m.reading = Waiting(None);
                m.figures = None;
                s.actions
                    .push(crate::state::Action::Other(format!("{FIGURE_OP}{id}")));
            }
            Ok(Err(why)) => {
                m.reading = Waiting(None);
                s.project.note = why;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => m.reading = Waiting(None),
        }
    }
    s.mannequin.asking.0.is_some() || s.mannequin.reading.0.is_some()
}

/// One step of the pose's undo (or redo): the pose before, the camera as it is.
fn step(m: &mut Mannequin, redo: bool) {
    settle(m, false);
    let (from, to) = if redo {
        (&mut m.undone, &mut m.past)
    } else {
        (&mut m.past, &mut m.undone)
    };
    let Some(mut back) = from.pop() else {
        return;
    };
    to.push(m.spec.clone());
    back.view = m.spec.view;
    if back.figure != m.spec.figure {
        m.picked = None;
    }
    m.spec = back;
    m.settled = Some(m.spec.clone());
}

/// A change to the pose since it last settled becomes an undo step, unless a drag is still
/// `under_way` (a drag is one step, however long).
pub fn settle(m: &mut Mannequin, under_way: bool) {
    let Some(was) = &m.settled else {
        m.settled = Some(m.spec.clone());
        return;
    };
    if under_way || was.same_pose(&m.spec) {
        return;
    }
    m.past.push(was.clone());
    if m.past.len() > HISTORY_MAX {
        m.past.remove(0);
    }
    m.undone.clear();
    m.settled = Some(m.spec.clone());
}

/// Whether the mannequin's open and has the keyboard's undo.
pub fn has_keys(s: &State) -> bool {
    s.mannequin.open
        && !s.home.shown
        && !s.mannequin.in_window
        && (s.mannequin.popped || s.mannequin.keys)
}

/// The gesture practice: the next random pose in the Reference panel when it's due (the
/// last one taken away). Whether one came.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    // the light sources light the figure while they show
    let lamps = super::light_guide::mannequin_lights(s)
        .map(|(list, ambient)| render::Lamps { list, ambient });
    if s.mannequin.lamps != lamps {
        s.mannequin.lamps = lamps;
    }
    let ended = adjust_tick(e, s);
    let Some(g) = s.mannequin.gesture.as_mut() else {
        return ended;
    };
    if now < g.next {
        return false;
    }
    g.next = now + g.every;
    g.count += 1;
    let n = g.count;
    let mut seed = g.seed;
    let base = &s.mannequin.spec;
    let mut spec = random_spec(base.figure, base.heads, base.build, &mut seed);
    // (the same 3D figure, in the same colours)
    spec.model = base.model.clone();
    spec.own_colours = base.own_colours;
    if let Some(g) = s.mannequin.gesture.as_mut() {
        g.seed = seed;
    }
    // (the last gesture pose goes: they'd fill the panel)
    let refs = &mut s.tooling.refs;
    refs.pics.retain(|p| !p.name.starts_with("Gesture pose "));
    refs.at = refs.at.min(refs.pics.len().saturating_sub(1));
    let ok = to_reference(e, s, &spec, &format!("Gesture pose {n}"));
    if ok {
        s.mannequin.gesture_poses += 1;
    } else {
        // (the Reference panel is full: no use trying again each time)
        s.mannequin.gesture = None;
    }
    ok
}

/// When the gesture practice's next pose is due (for the window loop's wake-up).
pub fn due(s: &State) -> Option<Instant> {
    s.mannequin.gesture.as_ref().map(|g| g.next)
}

/// The guide layers' poses as the file keeps them (`extra.mannequins`, by the file's layer
/// ids).
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<Value> {
    let list: Vec<Value> = s
        .mannequin
        .guides
        .iter()
        .filter_map(|(id, spec)| {
            let mut g = json!({"layer": fid(*id)?, "spec": spec});
            if let Some(m) = s.mannequin.places.get(id) {
                g["place"] = json!(m);
            }
            Some(g)
        })
        .collect();
    (!list.is_empty()).then_some(Value::Array(list))
}

/// The guide layers' poses read from the file (by the painter's ids).
pub fn from_json(v: Option<&Value>, pid: impl Fn(u32) -> Option<u32>) -> Vec<(u32, Spec)> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|g| {
                    let id = pid(u32::try_from(g.get("layer")?.as_u64()?).ok()?)?;
                    let spec: Spec = serde_json::from_value(g.get("spec")?.clone()).ok()?;
                    Some((id, spec.fixed()))
                })
                .take(64)
                .collect()
        })
        .unwrap_or_default()
}

/// Where the guide layers were moved to on the canvas, read from the file (by the
/// painter's ids).
pub fn places_from_json(
    v: Option<&Value>,
    pid: impl Fn(u32) -> Option<u32>,
) -> std::collections::BTreeMap<u32, [f32; 6]> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|g| {
                    let id = pid(u32::try_from(g.get("layer")?.as_u64()?).ok()?)?;
                    let m: [f32; 6] = serde_json::from_value(g.get("place")?.clone()).ok()?;
                    m.iter().all(|v| v.is_finite()).then_some((id, m))
                })
                .take(64)
                .collect()
        })
        .unwrap_or_default()
}

/// Opens the card on a guide layer's pose (its menu's Pose the mannequin…).
pub fn open_on(s: &mut State, layer: u32) {
    let m = &mut s.mannequin;
    if let Some((_, spec)) = m.guides.iter().find(|(id, _)| *id == layer) {
        m.spec = spec.clone();
        m.guide = Some(layer);
        // (another guide's pose: the undo starts again from it)
        m.past.clear();
        m.undone.clear();
        m.settled = Some(m.spec.clone());
    }
    m.open = true;
    m.picked = None;
}

/// The layer menu's item for a guide layer.
pub const LAYER_ITEM: &str = "Pose the mannequin…";
/// And its item to move, size or turn the guide on the canvas.
pub const MOVE_ITEM: &str = "Move the pose guide";

#[cfg(test)]
mod tests {
    use super::*;

    /// How long posing and turning round a 3D figure take, a picture at a time (run by
    /// hand, in release: `cargo test --release -p krayumi-native --lib -- --ignored
    /// posing_a_figure_is_quick --nocapture`).
    #[test]
    #[ignore]
    fn posing_a_figure_is_quick() {
        use std::time::Instant;
        for (id, _, name) in model::BUILTIN {
            let mut spec = Spec::of(Figure::Woman);
            spec.model = id.to_string();
            let m = spec.figure_model().unwrap();
            let _ = spec.draw_close(64, 64, Close::default(), false, None);
            for (w, h) in [(800u32, 520u32), (1600, 1000)] {
                let rest = spec.draw_close(w, h, Close::default(), false, None);
                let cam = rest.camera;
                let time = |f: &mut dyn FnMut(usize)| {
                    let t = Instant::now();
                    for i in 0..10 {
                        f(i);
                    }
                    t.elapsed().as_secs_f64() * 100.0
                };
                let mut sp = spec.clone();
                let drag = time(&mut |i| {
                    sp.pose[rig::body::L_ELBOW][0] = 10.0 + i as f32 * 3.0;
                    let _ = sp.draw_close(w, h, Close::default(), true, Some(cam));
                });
                let mut sp = spec.clone();
                let orbit = time(&mut |i| {
                    sp.view.yaw = 5.0 + i as f32 * 3.0;
                    let _ = sp.draw_close(w, h, Close::default(), true, None);
                });
                let mut sp = spec.clone();
                let sharp = time(&mut |i| {
                    sp.view.yaw = 5.0 + i as f32 * 3.0;
                    let _ = sp.draw_close(w, h, Close::default(), false, None);
                });
                eprintln!(
                    "{name:12} {:>7} tris {w}x{h}: drag {drag:6.1} ms, orbit {orbit:6.1} ms, at rest {sharp:6.1} ms",
                    m.triangles()
                );
            }
        }
    }

    #[test]
    fn specs_go_through_json_and_odd_ones_are_mended() {
        let mut s = Spec::of(Figure::Woman);
        s.pose[rig::body::L_KNEE] = [-60.0, 0.0, 0.0];
        s.view.lens = 24.0;
        let v = serde_json::to_value(&s).unwrap();
        let back: Spec = serde_json::from_value(v).unwrap();
        assert_eq!(back.fixed(), s);
        // a knee bent the wrong way, a short pose, a lens out of range
        let odd: Spec = serde_json::from_value(json!({
            "figure": "child", "heads": 40, "pose": [[0,0,0]], "view": {"lens": 9999}
        }))
        .unwrap();
        let f = odd.fixed();
        assert_eq!(f.heads, 9.0);
        // a chibi keeps its 2.5 heads through a save, and too few comes back as 2
        let mut chibi = Spec::of(Figure::Child);
        chibi.heads = 2.5;
        let v = serde_json::to_value(&chibi).unwrap();
        let back: Spec = serde_json::from_value(v).unwrap();
        assert_eq!(back.fixed().heads, 2.5);
        let tiny: Spec = serde_json::from_value(json!({"figure": "man", "heads": 1})).unwrap();
        assert_eq!(tiny.fixed().heads, 2.0);
        assert_eq!(f.pose.len(), rig::body::COUNT);
        assert_eq!(f.view.lens, 300.0);
    }

    #[test]
    fn a_pose_saved_with_a_retired_built_in_figure_opens_on_its_young_one() {
        // (the grown-up and old man and woman were taken out: the young one of each stands in)
        for (old, now) in [
            ("b0000002", "b0000001"),
            ("b0000003", "b0000001"),
            ("b0000005", "b0000004"),
            ("b0000006", "b0000004"),
        ] {
            let v = json!({"figure": "woman", "model": old, "pose": []});
            let s: Spec = serde_json::from_value(v).unwrap();
            let s = s.fixed();
            assert_eq!(s.model, now);
            let m = s.figure_model().expect("the figure is there");
            assert_eq!(s.pose.len(), m.rig.joints.len());
            assert!(model::is_builtin(old) && model::bytes_of(old).is_some());
        }
        // the figures still shipped, and your own, keep their ids
        for id in ["b0000001", "b0000007", "0123456789abcdef"] {
            let mut s = Spec::of(Figure::Man);
            s.model = id.into();
            assert_eq!(s.fixed().model, id);
        }
    }

    #[test]
    fn random_poses_differ_and_stay_in_limits() {
        let mut seed = 12345;
        let a = random_spec(Figure::Man, 7.5, 1, &mut seed);
        let b = random_spec(Figure::Man, 7.5, 1, &mut seed);
        assert_ne!(a.pose, b.pose);
        let rig = a.rig();
        for (i, p) in a.pose.iter().enumerate() {
            assert_eq!(rig.clamp(i, *p), *p);
        }
        let h = random_spec(Figure::Hand, 7.5, 1, &mut seed);
        assert_eq!(h.pose.len(), rig::hand::COUNT);
    }

    #[test]
    fn guides_go_through_the_file_by_its_ids() {
        let mut s = State::demo();
        s.mannequin.guides = vec![(7, Spec::of(Figure::Hand)), (9, Spec::of(Figure::Child))];
        let v = to_json(&s, |id| (id == 7).then_some(3)).unwrap();
        let back = from_json(Some(&v), |f| (f == 3).then_some(11));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0, 11);
        assert_eq!(back[0].1.figure, Figure::Hand);
    }

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Draw;
        (Engine::new(300, 400), s)
    }

    #[test]
    fn a_guide_is_a_faint_locked_layer_of_the_figure_and_can_be_posed_again() {
        let (mut e, mut s) = engine();
        let n = e.painter.layers().len();
        s.mannequin.spec.view.pitch = -40.0;
        s.mannequin.spec.view.lens = 18.0;
        assert!(act(&mut e, &mut s, GUIDE_OP));
        assert_eq!(e.painter.layers().len(), n + 1);
        let id = s.mannequin.guide.unwrap();
        let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
        assert!(l.props.locked);
        assert!((l.props.opacity - GUIDE_OPACITY).abs() < 1e-6);
        let px = e.painter.layer_rgba(id);
        let drawn = px.chunks(4).filter(|p| p[3] > 0).count();
        assert!(drawn > 300 * 400 / 20, "the figure is on it: {drawn} px");
        assert_eq!(s.mannequin.guides.len(), 1);
        // its menu opens the card on its pose; Update puts a new layer in its place
        s.mannequin.spec = Spec::of(Figure::Hand);
        s.mannequin.guide = None;
        open_on(&mut s, id);
        assert_eq!(s.mannequin.spec.view.lens, 18.0);
        assert_eq!(s.mannequin.guide, Some(id));
        s.mannequin.spec.pose = rig::ready(Figure::Man, 3);
        act(&mut e, &mut s, GUIDE_OP);
        assert_eq!(e.painter.layers().len(), n + 1, "in place of the old one");
        assert_ne!(s.mannequin.guide, Some(id));
        // (the old pose stays listed: Undo brings that layer back, posable again)
        assert_eq!(s.mannequin.guides.len(), 2);
        // a selection doesn't clip the guide, and stays as it was
        e.painter.select_all();
        let mut mask = e.painter.selection_mask();
        for v in mask.iter_mut().skip(300 * 200) {
            *v = 0;
        }
        e.painter.restore_selection(&mask);
        act(&mut e, &mut s, GUIDE_OP);
        let id = s.mannequin.guide.unwrap();
        let px = e.painter.layer_rgba(id);
        let low = px[300 * 200 * 4..].chunks(4).filter(|p| p[3] > 0).count();
        assert!(low > 1000, "the figure's lower half is there: {low}");
        assert_eq!(e.painter.selection_mask(), mask);
    }

    /// A guide on the canvas moves like a selection (the Transform tool's box), is locked
    /// again once kept, and a new pose goes where it was put.
    #[test]
    fn a_placed_guide_moves_like_a_selection_and_keeps_its_place_when_posed_again() {
        use crate::shell::engine::{Phase, Sample};
        let (mut e, mut s) = engine();
        assert!(act(&mut e, &mut s, GUIDE_OP));
        let id = s.mannequin.guide.unwrap();
        let before = e.painter.layer_bounds(id).unwrap();
        assert!(act(&mut e, &mut s, ADJUST_OP));
        assert_eq!(s.tool, crate::state::Tool::Transform);
        assert!(s.tooling.transform.is_some(), "the box round it");
        let locked = |e: &Engine, id: u32| {
            e.painter
                .layers()
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .props
                .locked
        };
        assert!(!locked(&e, id), "unlocked while it moves");
        let c = ((before[0] + before[2]) / 2.0, (before[1] + before[3]) / 2.0);
        let at = |x: f32, y: f32| Sample {
            x,
            y,
            pressure: 1.0,
            tilt: (0.0, 0.0),
            ms: 0,
        };
        e.pointer(&mut s, Phase::Down, at(c.0, c.1));
        e.pointer(&mut s, Phase::Move, at(c.0 + 20.0, c.1 + 30.0));
        e.pointer(&mut s, Phase::Up, at(c.0 + 20.0, c.1 + 30.0));
        assert!(!adjust_tick(&mut e, &mut s), "still moving");
        e.apply(
            &mut s,
            &crate::state::Action::Other("Transform: commit".into()),
        );
        assert!(adjust_tick(&mut e, &mut s), "kept");
        assert!(locked(&e, id), "locked again");
        let after = e.painter.layer_bounds(id).unwrap();
        assert!(
            (after[0] - before[0] - 20.0).abs() <= 2.0
                && (after[1] - before[1] - 30.0).abs() <= 2.0,
            "{before:?} → {after:?}"
        );
        assert_eq!(s.mannequin.moved, 1);
        // posed again: where it was put
        assert!(act(&mut e, &mut s, GUIDE_OP));
        let id2 = s.mannequin.guide.unwrap();
        assert_ne!(id2, id);
        let again = e.painter.layer_bounds(id2).unwrap();
        assert!(
            (again[0] - after[0]).abs() <= 2.0 && (again[1] - after[1]).abs() <= 2.0,
            "{after:?} → {again:?}"
        );
        // and its place is saved with it
        let v = to_json(&s, Some).unwrap();
        let back = places_from_json(Some(&v), Some);
        assert!(back.contains_key(&id2));
    }

    #[test]
    fn the_closer_look_keeps_the_pointer_still_and_never_changes_the_pose() {
        let spec = Spec::of(Figure::Woman);
        let (w, h) = (400u32, 300u32);
        let far = spec.draw_close(w, h, Close::default(), false, None);
        // the left wrist on screen, off the middle
        let at = |d: &render::Drawn| {
            let &(_, x, y) = d
                .joints
                .iter()
                .find(|(j, ..)| *j == rig::body::L_WRIST)
                .unwrap();
            [x - w as f32 / 2.0, y - h as f32 / 2.0]
        };
        let p = at(&far);
        // zoomed 3× towards it: it stays where it was
        let c = Close::default().zoomed(3.0, p);
        let near = spec.draw_close(w, h, c, false, None);
        let q = at(&near);
        assert!(
            (p[0] - q[0]).abs() < 1.0 && (p[1] - q[1]).abs() < 1.0,
            "{p:?} {q:?}"
        );
        // onto it: in the middle
        let c = Close::default().onto(4.0, p);
        let q = at(&spec.draw_close(w, h, c, false, None));
        assert!(q[0].abs() < 1.0 && q[1].abs() < 1.0, "{q:?}");
        // never past the limits
        assert_eq!(
            Close::default().zoomed(1000.0, [0.0, 0.0]).zoom,
            render::CLOSE_MAX
        );
        // fast is rougher, the same size
        let fast = spec.draw_close(w, h, c, true, None);
        assert_eq!(fast.rgba.len(), (w * h * 4) as usize);
    }

    #[test]
    fn a_big_figure_drawn_smaller_during_a_drag_keeps_its_handles_in_place() {
        let mut spec = Spec::of(Figure::Woman);
        spec.model = model::BUILTIN[4].0.to_string();
        let (w, h) = (1500u32, 900u32);
        let rest = spec.draw_close(w, h, Close::default(), false, None);
        // the camera held as the drag began: the same picture's size, the handles where
        // they were
        let fast = spec.draw_close(w, h, Close::default(), true, Some(rest.camera));
        assert_eq!((fast.w, fast.h), (w, h));
        assert_eq!(fast.rgba.len(), (w * h * 4) as usize);
        assert_eq!(fast.camera.size(), (w as f32, h as f32));
        assert_eq!(fast.joints.len(), rest.joints.len());
        for (a, b) in rest.joints.iter().zip(&fast.joints) {
            assert_eq!(a.0, b.0);
            assert!(
                (a.1 - b.1).abs() < 1.5 && (a.2 - b.2).abs() < 1.5,
                "{a:?} {b:?}"
            );
        }
        // and the figure covers about the same pixels
        let covered = |d: &render::Drawn| d.rgba.chunks(4).filter(|p| p[3] > 128).count() as f32;
        let (r, f) = (covered(&rest), covered(&fast));
        assert!((r - f).abs() / r < 0.05, "{r} {f}");
    }

    #[test]
    fn turning_round_the_figure_shows_while_the_drag_is_under_way() {
        // (no camera held: each picture is seen from where the view is now)
        let mut spec = Spec::of(Figure::Woman);
        spec.model = model::BUILTIN[4].0.to_string();
        let a = spec.draw_close(300, 300, Close::default(), true, None);
        spec.view.yaw += 60.0;
        let b = spec.draw_close(300, 300, Close::default(), true, None);
        assert_ne!(a.rgba, b.rgba);
    }

    #[test]
    fn a_joint_can_be_set_by_its_action() {
        let (mut e, mut s) = engine();
        assert!(act(&mut e, &mut s, &format!("{JOINT_OP}7 60 0 0")));
        assert_eq!(s.mannequin.spec.pose[rig::body::L_ELBOW][0], 60.0);
        // out of range: kept within the joint's limits; nonsense: nothing changes
        act(&mut e, &mut s, &format!("{JOINT_OP}7 999 0 0"));
        assert!(s.mannequin.spec.pose[rig::body::L_ELBOW][0] < 999.0);
        let before = s.mannequin.spec.clone();
        act(&mut e, &mut s, &format!("{JOINT_OP}99 1 2 3"));
        act(&mut e, &mut s, &format!("{JOINT_OP}x"));
        assert_eq!(s.mannequin.spec, before);
    }

    #[test]
    fn a_mirrored_pose_is_its_reflection_and_twice_is_the_same() {
        for figure in [Figure::Man, Figure::Woman, Figure::Child] {
            for i in 0..rig::ready_names(figure).len() {
                let mut sp = Spec::of(figure);
                sp.pose = rig::ready(figure, i);
                // (and something lopsided in the middle)
                sp.pose[rig::body::CHEST] = [10.0, 25.0, -12.0];
                sp = sp.fixed();
                let m = sp.mirrored();
                let rig = sp.rig();
                let (a, b) = (rig.pose(&sp.pose), rig.pose(&m.pose));
                // each joint lands where its other side's did, x the other way
                for (j, aj) in a.iter().enumerate() {
                    let o = match other_side(figure, j) {
                        Some((from, to)) => to.start() + (j - from.start()),
                        None => j,
                    };
                    let (p, q) = (aj.1, b[o].1);
                    let d = ((p[0] + q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2))
                        .sqrt();
                    assert!(d < 1e-3, "{figure:?} pose {i} joint {j}: {p:?} vs {q:?}");
                }
                assert_eq!(m.mirrored().pose, sp.pose, "{figure:?} pose {i}");
            }
        }
        // a hand has no other side
        let h = Spec::of(Figure::Hand);
        assert_eq!(h.mirrored(), h);
        assert!(h.limb_copied(3).is_none());
    }

    #[test]
    fn a_limb_copies_to_the_other_side() {
        let mut sp = Spec::of(Figure::Man);
        sp.pose[rig::body::L_ELBOW] = [70.0, 0.0, 0.0];
        sp.pose[rig::body::L_SHOULDER] = [30.0, 10.0, 20.0];
        let c = sp.limb_copied(rig::body::L_ELBOW).unwrap();
        assert_eq!(c.pose[rig::body::R_ELBOW], [70.0, 0.0, 0.0]);
        assert_eq!(
            c.pose[rig::body::R_SHOULDER],
            sp.clone().fixed().pose[rig::body::L_SHOULDER]
        );
        // the legs untouched; the middle has no other side
        assert_eq!(c.pose[rig::body::R_KNEE], sp.pose[rig::body::R_KNEE]);
        assert!(sp.limb_copied(rig::body::CHEST).is_none());
        assert_eq!(
            copy_side_name(Figure::Man, rig::body::R_KNEE),
            Some("Copy to the left leg")
        );
        // reset: as it starts
        let r = c.joint_reset(rig::body::R_ELBOW);
        assert_eq!(
            r.pose[rig::body::R_ELBOW],
            rig::ready(Figure::Man, 0)[rig::body::R_ELBOW]
        );
    }

    #[test]
    fn the_pose_undoes_a_drag_at_a_time_and_leaves_the_camera() {
        let (mut e, mut s) = engine();
        let m = &mut s.mannequin;
        settle(m, false);
        let start = m.spec.clone();
        // a drag: many changes while the button's down, one step
        for k in 1..=5 {
            m.spec.pose[rig::body::L_ELBOW][0] = k as f32 * 10.0;
            settle(m, true);
        }
        settle(m, false);
        assert_eq!(m.past.len(), 1);
        // the camera turned: no step
        m.spec.view.yaw = 120.0;
        settle(m, false);
        assert_eq!(m.past.len(), 1);
        act(&mut e, &mut s, MIRROR_OP);
        settle(&mut s.mannequin, false);
        assert_eq!(s.mannequin.past.len(), 2);
        act(&mut e, &mut s, UNDO_OP);
        act(&mut e, &mut s, UNDO_OP);
        assert!(s.mannequin.spec.same_pose(&start));
        assert_eq!(s.mannequin.spec.view.yaw, 120.0, "the camera stays");
        act(&mut e, &mut s, REDO_OP);
        assert_eq!(s.mannequin.spec.pose[rig::body::L_ELBOW][0], 50.0);
        // a new change drops what was undone
        s.mannequin.spec.pose[rig::body::NECK][0] = 5.0;
        settle(&mut s.mannequin, false);
        assert!(s.mannequin.undone.is_empty());
        // the keys go to it only while it's open, popped out or clicked last
        assert!(!has_keys(&s));
        s.mannequin.open = true;
        s.mannequin.popped = true;
        assert!(has_keys(&s));
    }

    #[test]
    fn crouching_bends_the_knees_and_keeps_the_feet_planted() {
        let (mut e, mut s) = engine();
        let rig = s.mannequin.spec.rig();
        let before = rig.pose(&s.mannequin.spec.pose);
        act(&mut e, &mut s, &format!("{CROUCH_OP}1.2"));
        let after = rig.pose(&s.mannequin.spec.pose);
        // (the body is where it was in the figure's own units: the feet came up to it, by
        // as much as the hips went down)
        for foot in [rig::body::L_ANKLE, rig::body::R_ANKLE] {
            let d = rig::sub(after[foot].1, before[foot].1);
            assert!(
                (d[1] - 1.2).abs() < 0.05 && d[0].abs() < 0.05 && d[2].abs() < 0.05,
                "{foot}: {d:?}"
            );
        }
        assert!(
            s.mannequin.spec.pose[rig::body::L_KNEE][0] < -30.0,
            "the knee bent"
        );
        // one undo step brings it back
        act(&mut e, &mut s, UNDO_OP);
        assert_eq!(s.mannequin.spec.pose, Spec::of(Figure::Man).pose);
    }

    #[test]
    fn a_pinned_hand_stays_as_the_body_turns_and_goes_with_its_own_arm() {
        let (mut e, mut s) = engine();
        let w = rig::body::L_WRIST;
        // reach it somewhere, pin it there
        let rig = s.mannequin.spec.rig();
        let at = rig::add(
            rig.pose(&s.mannequin.spec.pose)[rig::body::L_SHOULDER].1,
            [0.8, -0.6, 1.4],
        );
        act(
            &mut e,
            &mut s,
            &format!("{REACH_OP}{w} {} {} {}", at[0], at[1], at[2]),
        );
        act(&mut e, &mut s, &format!("{PIN_OP}{w}"));
        let pin = s.mannequin.spec.pinned_at(w).unwrap();
        assert!(rig::len(rig::sub(pin, at)) < 0.02);
        // the chest turns: the hand stays where it was pinned
        act(
            &mut e,
            &mut s,
            &format!("{JOINT_OP}{} 15 20 0", rig::body::CHEST),
        );
        let here = rig.pose(&s.mannequin.spec.pose)[w].1;
        assert!(rig::len(rig::sub(here, pin)) < 0.03, "{here:?} vs {pin:?}");
        // the arm moved itself: the pin goes with it
        act(
            &mut e,
            &mut s,
            &format!("{JOINT_OP}{} 60 0 30", rig::body::L_SHOULDER),
        );
        let moved = s.mannequin.spec.pinned_at(w).unwrap();
        let here = rig.pose(&s.mannequin.spec.pose)[w].1;
        assert!(rig::len(rig::sub(moved, pin)) > 0.1 && rig::len(rig::sub(moved, here)) < 1e-4);
        // and it lets go, and the pins survive a save
        let v = serde_json::to_value(&s.mannequin.spec).unwrap();
        let back: Spec = serde_json::from_value(v).unwrap();
        assert_eq!(back.fixed().pins, s.mannequin.spec.pins);
        act(&mut e, &mut s, &format!("{PIN_OP}{w}"));
        assert!(s.mannequin.spec.pins.is_empty());
        // only wrists and ankles of a body pin
        act(&mut e, &mut s, &format!("{PIN_OP}{}", rig::body::HEAD));
        assert!(s.mannequin.spec.pins.is_empty());
    }

    #[test]
    fn a_body_hand_curls_into_its_palm_and_old_poses_get_relaxed_hands() {
        use rig::body;
        let mut sp = Spec::of(Figure::Woman);
        let rig = sp.rig();
        assert_eq!(rig.joints.len(), body::COUNT);
        let tip = |sp: &Spec, side: usize| {
            let posed = rig.pose(&sp.pose);
            (
                posed[body::finger(side, 1, 3)].1,
                posed[body::finger(side, 1, 0)].1,
            )
        };
        for side in 0..2 {
            rig::put_hand(&mut sp.pose, side, 0);
            let (open, base) = tip(&sp, side);
            rig::put_hand(&mut sp.pose, side, 2);
            let (fist, _) = tip(&sp, side);
            // open: the index finger points down from its knuckle; a fist: the tip comes
            // up and in, towards the middle (the palm faces it)
            assert!(
                open[1] < base[1] - 0.15,
                "side {side}: open {open:?} base {base:?}"
            );
            assert!(fist[1] > open[1] + 0.1, "side {side}: curled up {fist:?}");
            let inward = if side == 0 { -1.0 } else { 1.0 };
            assert!(
                (fist[0] - open[0]) * inward > 0.05,
                "side {side}: into the palm"
            );
            assert!((rig::hand_curl(&sp.pose, side) - 1.0).abs() < 0.05);
            rig::curl_hand(&mut sp.pose, side, 0.5);
            assert!((rig::hand_curl(&sp.pose, side) - 0.5).abs() < 0.05);
        }
        // a pose saved before the fingers: relaxed hands, the rest as it was
        let mut old = Spec::of(Figure::Man);
        old.pose.truncate(body::FINGERS);
        old.pose[body::L_ELBOW] = [40.0, 0.0, 0.0];
        let f = old.fixed();
        assert_eq!(f.pose.len(), body::COUNT);
        assert_eq!(f.pose[body::L_ELBOW], [40.0, 0.0, 0.0]);
        assert_eq!(
            f.pose[body::finger(1, 2, 1)],
            rig::ready(Figure::Man, 0)[body::finger(1, 2, 1)]
        );
        assert_ne!(
            f.pose[body::finger(1, 2, 1)],
            [0.0; 3],
            "relaxed, not straight"
        );
        // pictures to look at (PP_SAVE): both hands close, open, relaxed, a fist, pointing
        if let Ok(dir) = std::env::var("PP_SAVE") {
            for (n, i) in [("open", 0), ("relaxed", 1), ("fist", 2), ("point", 3)] {
                let mut sp = Spec::of(Figure::Woman);
                rig::put_hand(&mut sp.pose, 0, i);
                rig::put_hand(&mut sp.pose, 1, i);
                sp.view.yaw = 35.0;
                let far = sp.draw_close(500, 500, Close::default(), false, None);
                let &(_, x, y) = far
                    .joints
                    .iter()
                    .find(|(j, ..)| *j == body::L_HAND)
                    .unwrap();
                let c = Close::default().onto(5.0, [x - 250.0, y - 250.0]);
                let d = sp.draw_close(500, 500, c, false, None);
                let png = png_over_white(&d.rgba, 500, 500);
                std::fs::write(format!("{dir}/body-hand-{n}.png"), png).unwrap();
            }
        }
    }

    #[test]
    fn saved_poses_take_a_free_name() {
        let list = vec![
            ("My pose 2".to_string(), Spec::default()),
            ("My pose 3".to_string(), Spec::default()),
        ];
        assert_eq!(free_name(&list), "My pose 1");
        assert_eq!(free_name(&list[..0]), "My pose 1");
        let list = vec![("My pose 1".to_string(), Spec::default())];
        assert_eq!(free_name(&list), "My pose 2");
    }

    #[test]
    fn references_and_gesture_practice_fill_the_reference_panel() {
        let (mut e, mut s) = engine();
        let before = s.tooling.refs.pics.len();
        act(&mut e, &mut s, REFERENCE_OP);
        assert_eq!(s.tooling.refs.pics.len(), before + 1);
        let p = s.tooling.refs.current().unwrap();
        assert!(p.name.starts_with("Mannequin"));
        assert!(s.tooling.refs.showing);
        // gesture practice: a pose at once, the next when it's due, the last one replaced
        act(&mut e, &mut s, &format!("{GESTURE_OP}30"));
        assert_eq!(s.mannequin.gesture_poses, 1);
        let first = s.tooling.refs.current().unwrap().bytes.clone();
        let g = s.mannequin.gesture.as_ref().unwrap();
        assert_eq!(g.every, Duration::from_secs(30));
        assert!(!tick(&mut e, &mut s, Instant::now()), "not due yet");
        let later = Instant::now() + Duration::from_secs(31);
        assert!(tick(&mut e, &mut s, later));
        let gestures = s
            .tooling
            .refs
            .pics
            .iter()
            .filter(|p| p.name.starts_with("Gesture pose "))
            .count();
        assert_eq!(gestures, 1, "the last one goes");
        assert_ne!(s.tooling.refs.current().unwrap().bytes, first);
        assert_eq!(s.tooling.refs.pics.len(), before + 2);
        act(&mut e, &mut s, GESTURE_STOP);
        assert!(s.mannequin.gesture.is_none() && due(&s).is_none());
    }
}
