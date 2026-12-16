//! Scenes and cuts: every scene and cut of the project in memory, as the current app's
//! timeline has them (`apps/studio/src/lib/timeline.ts`: scenes → cuts → each layer's
//! exposures, a camera, a transition into the next cut, notes; a scene's sound and
//! markers).
//!
//! - **The open cut is the sheet's** ([`super::Sheet`]): the interface, playback and the
//!   drawings follow it as before. The model keeps every other cut; its slot for the open cut
//!   is out of date until [`Cuts::park`] writes the sheet back (going to another cut, saving,
//!   the session asking).
//! - **Going to another cut** parks the sheet and puts the other cut in it
//!   ([`Cuts::unpark`]): the drawings are already kept (compressed, [`super::store`]), so
//!   it's only cels changing hands; the picture follows the next frame as scrubbing does.
//! - **Edits** (a new cut or scene, renamed, duplicated, deleted, moved, a camera, a
//!   transition, a cut's length) go through [`Cuts::edit`], which counts them ([`Cuts::rev`])
//!   so the timeline's undo ([`super::history`]) makes each a step; the scenes are shared
//!   (copied on write), so an undo step keeps them for the price of a pointer.
//! - [`apply`] carries out the interface's named actions ([`ops`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::Engine;
use super::sheet::{Cel, Mark, Sheet};
use crate::shell::engine::sound::SoundClip;
use crate::state::State;

/// A rectangle of the canvas (canvas pixels): the part a cut shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Camera {
    /// The whole canvas.
    pub fn whole(cw: u32, ch: u32) -> Camera {
        Camera {
            x: 0.0,
            y: 0.0,
            w: cw as f64,
            h: ch as f64,
        }
    }

    /// A cut's camera (the whole canvas when it has none), rounded and kept on the canvas
    /// (`cameraOf`).
    pub fn of(c: Option<Camera>, cw: u32, ch: u32) -> Camera {
        let Some(c) = c else {
            return Camera::whole(cw, ch);
        };
        let (cw, ch) = (cw as f64, ch as f64);
        let w = c.w.round().min(cw).max(1.0);
        let h = c.h.round().min(ch).max(1.0);
        Camera {
            x: c.x.round().min(cw - w).max(0.0),
            y: c.y.round().min(ch - h).max(0.0),
            w,
            h,
        }
    }

    /// The biggest frame of an aspect ratio (width / height) that fits the canvas, centred
    /// (`fitCamera`).
    pub fn fit(aspect: f64, cw: u32, ch: u32) -> Camera {
        let (cwf, chf) = (cw as f64, ch as f64);
        let mut w = cwf;
        let mut h = (w / aspect).round();
        if h > chf {
            h = chf;
            w = (h * aspect).round();
        }
        Camera {
            x: ((cwf - w) / 2.0).round(),
            y: ((chf - h) / 2.0).round(),
            w,
            h,
        }
    }

    /// Shrunk about its centre (the safe areas: action 90 %, title 80 %).
    pub fn inset(self, share: f64) -> Camera {
        let (w, h) = (self.w * share, self.h * share);
        Camera {
            x: self.x + (self.w - w) / 2.0,
            y: self.y + (self.h - h) / 2.0,
            w,
            h,
        }
    }

    /// Zoomed about its centre by `k` (below 1: in, a smaller frame), keeping its shape and
    /// staying on the canvas (`zoomCamera`).
    pub fn zoom(self, k: f64, cw: u32, ch: u32) -> Camera {
        let width = (self.w * k).min(cw as f64);
        let height = (ch as f64).min(width * self.h / self.w);
        let w = height * self.w / self.h;
        Camera::of(
            Some(Camera {
                x: self.x + (self.w - w) / 2.0,
                y: self.y + (self.h - height) / 2.0,
                w,
                h: height,
            }),
            cw,
            ch,
        )
    }

    /// Fitted inside `out` (its size), centred: where it lands (x, y, w, h) and its scale
    /// (`placeCamera`: a cut framed another shape gets bars).
    pub fn place(self, out: (f64, f64)) -> ([f64; 4], f64) {
        let k = (out.0 / self.w).min(out.1 / self.h);
        let (w, h) = (self.w * k, self.h * k);
        ([(out.0 - w) / 2.0, (out.1 - h) / 2.0, w, h], k)
    }
}

/// The camera shapes offered (the current app's), and Whole canvas besides.
pub const ASPECTS: [(&str, f64); 5] = [
    ("16:9", 16.0 / 9.0),
    ("4:3", 4.0 / 3.0),
    ("1:1", 1.0),
    ("2.39:1", 2.39),
    ("9:16", 9.0 / 16.0),
];

/// How a cut goes into the next (`exporting.ts` `TRANSITIONS`, and S23-T13's): its id in the
/// file ("" a hard cut), its name, what it does.
pub const TRANSITIONS: [(&str, &str, &str); 7] = [
    ("", "Cut", "A hard cut"),
    (
        "flash",
        "White flash",
        "The shot darkens over 3 frames, one white frame, the next settles in over 2",
    ),
    (
        "dissolve",
        "Dissolve",
        "The shot blends into the next (half a second, or the length you give it)",
    ),
    (
        "fade-black",
        "Fade through black",
        "The shot fades out to black and the next fades in from it",
    ),
    (
        "fade-white",
        "Fade through white",
        "The shot fades out to white and the next fades in from it",
    ),
    (
        "wipe",
        "Wipe",
        "The next shot slides in over this one from the left, edge first",
    ),
    (
        "iris",
        "Iris",
        "The next shot opens in a circle from the middle",
    ),
];
/// The flash: the outgoing shot's brightness on its last 3 frames, then white landing on the
/// next.
pub const FLASH_DIM: [f32; 3] = [0.88, 0.76, 0.65];
pub const FLASH_WHITE: [f32; 3] = [1.0, 0.55, 0.2];
/// The longest a transition may be (frames).
pub const TRANSITION_MOST: u32 = 240;

/// A transition's shape: where the next shot shows over this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// from the left edge across
    Wipe,
    /// a circle from the middle
    Iris,
}

/// How long a transition is (frames): its own length, else the default (half a second); a
/// flash is always 5 frames.
pub fn transition_frames(kind: &str, len: Option<u32>, fps: u32) -> u32 {
    if kind == "flash" {
        return (FLASH_DIM.len() + FLASH_WHITE.len() - 1) as u32;
    }
    len.unwrap_or(((DISSOLVE_SECONDS * fps as f64).round() as u32).max(2))
        .clamp(2, TRANSITION_MOST)
}

/// Whether `t` is a transition the app knows.
pub fn known_transition(t: &str) -> bool {
    TRANSITIONS.iter().any(|x| !x.0.is_empty() && x.0 == t)
}

/// The dissolve's length (seconds).
pub const DISSOLVE_SECONDS: f64 = 0.5;

/// One cut: each layer's cels (by the painter's layer id), its camera, how it goes into the
/// next, its exposure-sheet notes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CutData {
    /// the current app's id (kept for drawing together; new cuts get the next free one)
    pub id: u32,
    pub name: String,
    pub tracks: BTreeMap<u32, Vec<Cel>>,
    pub camera: Option<Camera>,
    /// one of [`TRANSITIONS`] (None: a hard cut)
    pub transition: Option<String>,
    /// how long it is, in frames (None: its default, [`transition_frames`])
    pub transition_len: Option<u32>,
    /// the storyboard's camera move (`board::MOVES`; None: still)
    pub camera_move: Option<String>,
    pub action: BTreeMap<u32, String>,
    pub dialogue: BTreeMap<u32, String>,
    /// camera shake keys (S23-T25), in frame order ([`camera_at`])
    pub shake: Vec<ShakeKey>,
    /// camera moves (S9-T05): the camera's frame on key frames, moving between them (in
    /// frame order, [`camera_at`]); none: still
    pub camera_keys: Vec<CameraKey>,
    /// zooms between the keys are a lens's (every plane grows alike); off: the camera moves
    /// in (a truck: near planes grow faster than far ones, [`crate::shell::engine::motion`])
    pub lens: bool,
    /// finishing (S9-T04): glow, gradient, film grain, vignette, a soft background, light on
    /// the cels ([`crate::shell::engine::finish`]); none: as drawn
    pub finish: Option<ppstudio::Finish>,
    /// the shot board (S23-T20): its status (one of `ppstudio::SHOT_STATUSES`; None:
    /// storyboard), a note and who's on it
    pub status: Option<String>,
    pub shot_note: String,
    pub assignee: String,
    /// production tracking (S15-T13): when it's due ("YYYY-MM-DD"; empty: no date) and its
    /// status changes, oldest first
    pub due: String,
    pub shot_log: Vec<ppstudio::ShotLog>,
}

/// A camera move key (S9-T05): the camera's frame on cut frame `frame`, and how it gets to
/// the next key (`motion::EASES`' ids: linear, in, out, inout, hold).
#[derive(Debug, Clone, PartialEq)]
pub struct CameraKey {
    pub frame: u32,
    pub cam: Camera,
    pub ease: String,
}

/// Camera keys kept sensible: in frame order, one a frame, each a frame of some size,
/// known eases (others: even), at most [`CAMERA_KEYS_MAX`].
pub fn camera_keys(keys: impl Iterator<Item = CameraKey>) -> Vec<CameraKey> {
    let mut out: Vec<CameraKey> = keys
        .filter(|k| {
            [k.cam.x, k.cam.y, k.cam.w, k.cam.h]
                .iter()
                .all(|v| v.is_finite())
                && k.cam.w >= 1.0
                && k.cam.h >= 1.0
        })
        .map(|mut k| {
            if !CAMERA_EASES.contains(&k.ease.as_str()) {
                k.ease = "linear".into();
            }
            k
        })
        .collect();
    out.sort_by_key(|k| k.frame);
    out.dedup_by_key(|k| k.frame);
    out.truncate(CAMERA_KEYS_MAX);
    out
}

/// The most camera keys a cut has.
pub const CAMERA_KEYS_MAX: usize = 500;
/// The eases a camera key may have (`motion::EASES`' ids, but an own curve).
pub const CAMERA_EASES: [&str; 5] = ["linear", "in", "out", "inout", "hold"];

/// How far along (0–1) ease `ease` has got at time `t` (0–1).
pub fn eased(ease: &str, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if ease == "hold" {
        return 0.0;
    }
    match crate::shell::engine::motion::PRESET_CURVES
        .iter()
        .find(|(id, _)| *id == ease)
    {
        Some((_, c)) => crate::shell::engine::motion::curve_y(*c, t as f32) as f64,
        None => t,
    }
}

/// The camera keys' frame at time `f` (frames, between frames too): each key's frame, and
/// between two keys its centre moving with the first's ease and its size changing evenly
/// for the eye (by ratio, so a zoom doesn't rush at the end). Before the first key and
/// after the last: held. None: no keys.
pub fn keyed_camera(keys: &[CameraKey], f: f64) -> Option<Camera> {
    let (first, last) = (keys.first()?, keys.last()?);
    if f <= first.frame as f64 {
        return Some(first.cam);
    }
    if f >= last.frame as f64 {
        return Some(last.cam);
    }
    let i = keys.iter().rposition(|k| k.frame as f64 <= f)?;
    let (a, b) = (&keys[i], keys.get(i + 1)?);
    let span = (b.frame - a.frame).max(1) as f64;
    let t = eased(&a.ease, (f - a.frame as f64) / span);
    let mix = |p: f64, q: f64| p + (q - p) * t;
    let ratio = |p: f64, q: f64| p * (q / p.max(1e-6)).max(1e-6).powf(t);
    let (w, h) = (ratio(a.cam.w, b.cam.w), ratio(a.cam.h, b.cam.h));
    let cx = mix(a.cam.x + a.cam.w / 2.0, b.cam.x + b.cam.w / 2.0);
    let cy = mix(a.cam.y + a.cam.h / 2.0, b.cam.y + b.cam.h / 2.0);
    Some(Camera {
        x: cx - w / 2.0,
        y: cy - h / 2.0,
        w,
        h,
    })
}

/// A camera shake key: the camera moved by (`x`, `y`) canvas pixels and zoomed in by `zoom`
/// about its centre, on cut frame `frame` (`ppstudio::ShakeKey`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShakeKey {
    pub frame: u32,
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

/// Shake keys as read from a file: finite, zoom 1–4, in frame order, one a frame.
pub fn shake_keys(keys: impl Iterator<Item = (u32, f64, f64, f64)>) -> Vec<ShakeKey> {
    let mut v: Vec<ShakeKey> = keys
        .filter(|(_, x, y, _)| x.is_finite() && y.is_finite())
        .take(5000)
        .map(|(frame, x, y, z)| ShakeKey {
            frame,
            x: x.clamp(-100_000.0, 100_000.0),
            y: y.clamp(-100_000.0, 100_000.0),
            zoom: if z.is_finite() {
                z.clamp(1.0, 4.0)
            } else {
                1.0
            },
        })
        .collect();
    v.sort_by_key(|k| k.frame);
    v.dedup_by_key(|k| k.frame);
    v
}

/// The shake on frame `f` of `keys` (in frame order): (x, y, zoom), in a straight line
/// between keys, held before the first and after the last; none: (0, 0, 1).
pub fn shake_at(keys: &[ShakeKey], f: u32) -> (f64, f64, f64) {
    let (Some(a), Some(b)) = (keys.first(), keys.last()) else {
        return (0.0, 0.0, 1.0);
    };
    if f <= a.frame {
        return (a.x, a.y, a.zoom);
    }
    if f >= b.frame {
        return (b.x, b.y, b.zoom);
    }
    let i = keys.partition_point(|k| k.frame <= f);
    let (p, q) = (keys[i - 1], keys[i]);
    let t = (f - p.frame) as f64 / (q.frame - p.frame).max(1) as f64;
    (
        p.x + (q.x - p.x) * t,
        p.y + (q.y - p.y) * t,
        p.zoom + (q.zoom - p.zoom) * t,
    )
}

/// A camera shaken: zoomed in by `zoom` about its centre, then moved by (`x`, `y`) (not
/// kept on the canvas: a shake that's too strong shows past the edge, as it would on set).
pub fn shaken(c: Camera, (x, y, zoom): (f64, f64, f64)) -> Camera {
    let z = zoom.clamp(1.0, 4.0);
    let (w, h) = (c.w / z, c.h / z);
    Camera {
        x: c.x + (c.w - w) / 2.0 + x,
        y: c.y + (c.h - h) / 2.0 + y,
        w,
        h,
    }
}

/// One scene: its cuts one after another, its sound clips and markers on scene frames.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneData {
    pub id: u32,
    pub name: String,
    pub cuts: Vec<CutData>,
    /// the clips (the open scene's are [`State::sound`]'s while it's open)
    pub audio: Vec<SoundClip>,
    pub markers: Vec<ppstudio::Marker>,
}

/// Every scene and cut (in [`State::cuts`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Cuts {
    pub scenes: Arc<Vec<SceneData>>,
    /// the open scene and cut
    pub scene: usize,
    pub cut: usize,
    /// edits so far (going to another cut isn't one)
    pub rev: u64,
    /// the camera frame drawn over the canvas, and its safe areas (as the current app keeps
    /// them: the view's, not the project's)
    pub show_camera: bool,
    pub safe_areas: bool,
    /// the whole scene playing: what the canvas shows over the frame
    pub fx: Option<PlayFx>,
    /// playing fast (S23-T27): the frame's picture, and the badge's counts
    pub fast: Option<super::fast::FastShow>,
}

impl Default for Cuts {
    fn default() -> Self {
        Cuts::one("Scene 1", "Cut 1")
    }
}

impl Cuts {
    /// One scene with one cut (its tracks the sheet's).
    pub fn one(scene: &str, cut: &str) -> Cuts {
        Cuts {
            scenes: Arc::new(vec![SceneData {
                id: 1,
                name: scene.into(),
                cuts: vec![CutData {
                    id: 1,
                    name: cut.into(),
                    ..Default::default()
                }],
                ..Default::default()
            }]),
            scene: 0,
            cut: 0,
            rev: 0,
            show_camera: true,
            safe_areas: false,
            fx: None,
            fast: None,
        }
    }

    /// The design's example: Scene 1 with an empty Cut 1, and Cut 2 open (the demo's
    /// sheet).
    pub fn demo() -> Cuts {
        let mut c = Cuts::one("Scene 1", "Cut 1");
        let sc = &mut Arc::make_mut(&mut c.scenes)[0];
        sc.cuts.push(CutData {
            id: 2,
            name: "Cut 2".into(),
            ..Default::default()
        });
        c.cut = 1;
        c
    }

    pub fn open_scene(&self) -> &SceneData {
        &self.scenes[self.scene]
    }

    pub fn open_cut(&self) -> &CutData {
        &self.scenes[self.scene].cuts[self.cut]
    }

    /// The scenes to change: an edit (counted).
    pub fn edit(&mut self) -> &mut Vec<SceneData> {
        self.rev += 1;
        Arc::make_mut(&mut self.scenes)
    }

    /// The scenes to change without it being an edit (the sheet parked, clips kept).
    fn keep(&mut self) -> &mut Vec<SceneData> {
        Arc::make_mut(&mut self.scenes)
    }

    /// The open scene and cut within what's there.
    pub fn clamp(&mut self) {
        self.scene = self.scene.min(self.scenes.len().saturating_sub(1));
        self.cut = self
            .cut
            .min(self.scenes[self.scene].cuts.len().saturating_sub(1));
    }

    /// The sheet's tracks written into the open cut's slot (static layers' one cel too).
    pub fn park(&mut self, sheet: &Sheet) {
        let had = &self.scenes[self.scene].cuts[self.cut].tracks;
        let tracks = sheet_tracks(sheet, had);
        let (sc, c) = (self.scene, self.cut);
        if self.scenes[sc].cuts[c].tracks != tracks {
            self.keep()[sc].cuts[c].tracks = tracks;
        }
    }

    /// The open cut's cels put in the sheet (a layer the cut has no track for: none).
    pub fn unpark(&self, sheet: &mut Sheet) {
        let cut = self.open_cut();
        for t in &mut sheet.tracks {
            t.cels = cut.tracks.get(&t.layer).cloned().unwrap_or_default();
        }
    }

    /// The scenes as they are with the sheet parked (for saving and the session): the open
    /// cut's tracks the sheet's.
    pub fn with_sheet(&self, sheet: &Sheet) -> Vec<SceneData> {
        let mut v = (*self.scenes).clone();
        let had = &self.scenes[self.scene].cuts[self.cut].tracks;
        v[self.scene].cuts[self.cut].tracks = sheet_tracks(sheet, had);
        v
    }

    /// The next free id among `ids`.
    fn next_id(ids: impl Iterator<Item = u32>) -> u32 {
        ids.max().unwrap_or(0) + 1
    }
}

/// The sheet's tracks by layer: those with cels, and those the cut had (emptied); a layer
/// the cut had no track for and that has nothing on it gets none (as the current app makes a
/// track only when something's put on it).
fn sheet_tracks(sheet: &Sheet, had: &BTreeMap<u32, Vec<Cel>>) -> BTreeMap<u32, Vec<Cel>> {
    sheet
        .tracks
        .iter()
        .filter(|t| t.layer != 0 && (!t.cels.is_empty() || had.contains_key(&t.layer)))
        .map(|t| (t.layer, t.cels.clone()))
        .collect()
}

/// A cut's length: its longest cel layer (static ones aside), at least a frame (`cutLength`).
pub fn cut_len(cut: &CutData, is_static: &dyn Fn(u32) -> bool) -> u32 {
    cut.tracks
        .iter()
        .filter(|(l, _)| !is_static(**l))
        .map(|(_, t)| t.iter().map(|c| c.hold).sum::<u32>())
        .max()
        .unwrap_or(0)
        .max(1)
}

/// Whether a layer is static (one drawing all cut long), as the sheet has it.
pub fn statics(s: &State) -> impl Fn(u32) -> bool + '_ {
    move |l| s.sheet.tracks.iter().any(|t| t.layer == l && t.kind == 'S')
}

/// The length of cut `ci` of scene `si` (the open one's is the sheet's).
pub fn len_of(s: &State, si: usize, ci: usize) -> u32 {
    if (si, ci) == (s.cuts.scene, s.cuts.cut) {
        return s.frames.max(1);
    }
    s.cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .map_or(1, |c| cut_len(c, &statics(s)))
}

/// The scene frame cut `ci` starts on (its cuts one after another: `cutStart`).
pub fn cut_start(s: &State, si: usize, ci: usize) -> i64 {
    (0..ci).map(|i| len_of(s, si, i) as i64).sum()
}

/// A scene's length (its cuts one after another).
pub fn scene_len(s: &State, si: usize) -> u32 {
    let n = s.cuts.scenes.get(si).map_or(0, |sc| sc.cuts.len());
    (0..n).map(|i| len_of(s, si, i)).sum::<u32>().max(1)
}

/// A cut's camera on this canvas (the whole canvas when it has none).
pub fn camera_of(s: &State, si: usize, ci: usize) -> Camera {
    let c = s
        .cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .and_then(|c| c.camera);
    Camera::of(c, s.view.doc_w, s.view.doc_h)
}

/// A cut's camera on frame `f` of the cut: its camera moved by its camera keys (S9-T05),
/// then shaken by its shake keys (S23-T25).
pub fn camera_at(s: &State, si: usize, ci: usize, f: u32) -> Camera {
    let c = moved_camera(s, si, ci, f as f64);
    match s.cuts.scenes.get(si).and_then(|sc| sc.cuts.get(ci)) {
        Some(cut) if !cut.shake.is_empty() => shaken(c, shake_at(&cut.shake, f)),
        _ => c,
    }
}

/// A cut's camera at time `f` (frames) as its camera keys move it (S9-T05), not shaken:
/// its own camera when it has no keys. Kept on the canvas.
pub fn moved_camera(s: &State, si: usize, ci: usize, f: f64) -> Camera {
    let keys = s
        .cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .map_or(&[][..], |c| &c.camera_keys[..]);
    match keyed_camera(keys, f) {
        Some(c) => Camera::of(Some(c), s.view.doc_w, s.view.doc_h),
        None => camera_of(s, si, ci),
    }
}

/// Whether a cut's camera moves (two camera keys or more).
pub fn camera_moves(s: &State, si: usize, ci: usize) -> bool {
    s.cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .is_some_and(|c| c.camera_keys.len() >= 2)
}

// ---- the whole scene, cut after cut, with the transitions (`exporting.ts`) ----

/// A frame of a cut: (scene, cut, frame).
pub type Source = (usize, usize, u32);

/// What an output frame shows: its cut's frame, perhaps darkened, whitened, or with another
/// frame laid over it (`OutFrame`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutFrame {
    pub src: Source,
    /// brightness (1: as drawn)
    pub dim: Option<f32>,
    /// white over it (0–1)
    pub white: Option<f32>,
    /// another frame over it, at an opacity
    pub over: Option<(Source, f32)>,
    /// (a dissolve after its cut: `src` is the outgoing cut's last frame, held, and `over`
    /// the incoming cut playing)
    pub held_under: bool,
    /// the frame over it shows only inside this shape, grown to `over`'s amount (a wipe, an
    /// iris: `over` is then always the incoming cut)
    pub shape: Option<Shape>,
}

impl OutFrame {
    pub fn plain(src: Source) -> OutFrame {
        OutFrame {
            src,
            dim: None,
            white: None,
            over: None,
            held_under: false,
            shape: None,
        }
    }
}

/// A frame a dissolve holds while the whole scene plays: composited small (straight RGBA8,
/// `w` × `h`, the whole canvas), with its cut's camera.
#[derive(Debug)]
pub struct HeldPic {
    /// which picture (a new one: another key)
    pub key: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub camera: Camera,
}

impl PartialEq for HeldPic {
    fn eq(&self, o: &HeldPic) -> bool {
        self.key == o.key
    }
}

/// What the canvas shows over the frame while the whole scene plays: the cut's camera (only
/// what's inside it shows), a flash's darkening and white, a dissolve's held picture.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayFx {
    /// the output frame (an index into the scene's)
    pub index: u32,
    pub camera: Camera,
    pub dim: Option<f32>,
    pub white: Option<f32>,
    /// the held picture and its opacity
    pub held: Option<(Arc<HeldPic>, f32)>,
    /// a wipe or an iris: its shape, how far it's got (0–1), and whether the held picture is
    /// the incoming cut (shown inside the shape; else the outgoing one, shown outside it)
    pub shape: Option<(Shape, f32, bool)>,
}

/// Smooth in and out (0 → 1).
fn s_curve(x: f64) -> f64 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Every output frame of `cuts` (scene, cut, first and last frame), at the project's rate,
/// with the transitions between cuts laid over them in place (the film keeps its length:
/// `outputFrames`). `transition` says how a cut goes into the next.
pub fn out_frames(
    cuts: &[(usize, usize, u32, u32)],
    transition: &dyn Fn(usize, usize) -> Option<(String, Option<u32>)>,
    fps: u32,
) -> Vec<OutFrame> {
    let mut out: Vec<OutFrame> = Vec::new();
    let mut starts = Vec::new();
    for (k, &(si, ci, a, b)) in cuts.iter().enumerate() {
        if k > 0 && !out.is_empty() {
            starts.push(out.len());
        }
        for f in a..=b {
            out.push(OutFrame::plain((si, ci, f)));
        }
    }
    for b in starts {
        let (si, ci, _) = out[b - 1].src;
        let Some((kind, len)) = transition(si, ci) else {
            continue;
        };
        if kind == "flash" {
            for (k, d) in FLASH_DIM.iter().enumerate() {
                if let Some(i) = (b + k).checked_sub(FLASH_DIM.len()) {
                    out[i].dim = Some(*d);
                }
            }
            for (k, w) in FLASH_WHITE.iter().enumerate() {
                if let Some(f) = out.get_mut(b + k) {
                    f.white = Some(*w);
                }
            }
            continue;
        }
        if !known_transition(&kind) {
            continue;
        }
        // (centred on the cut: half on the outgoing shot, half on the incoming one)
        let n = transition_frames(&kind, len, fps) as usize;
        let from = b as i64 - (n / 2) as i64;
        let last_a = out[b - 1].src;
        let first_b = out[b].src;
        let lo = from.max(0) as usize;
        let hi = ((from + n as i64) as usize).min(out.len());
        for (t, o) in out.iter_mut().enumerate().take(hi).skip(lo) {
            // how far through it is (0–1), at the frame's middle
            let x = (t as f64 - from as f64 + 0.5) / n as f64;
            match kind.as_str() {
                "fade-black" | "fade-white" => {
                    // out to the colour by the cut, in from it after
                    let k = s_curve((1.0 - (2.0 * x - 1.0).abs()).clamp(0.0, 1.0)) as f32;
                    if kind == "fade-black" {
                        o.dim = Some(1.0 - k);
                    } else {
                        o.white = Some(k);
                    }
                }
                _ => {
                    let shape = match kind.as_str() {
                        "wipe" => Some(Shape::Wipe),
                        "iris" => Some(Shape::Iris),
                        _ => None,
                    };
                    // (a wipe or an iris all the way across on its last frame)
                    let alpha = if shape.is_some() {
                        ((t as f64 - from as f64 + 1.0) / n as f64).clamp(0.0, 1.0) as f32
                    } else {
                        s_curve(x) as f32
                    };
                    let (under, over) = if t < b {
                        (o.src, first_b)
                    } else {
                        (last_a, o.src)
                    };
                    *o = OutFrame {
                        src: under,
                        dim: None,
                        white: None,
                        over: Some((over, alpha)),
                        held_under: t >= b,
                        shape,
                    };
                }
            }
        }
    }
    out
}

/// The cuts of a scene, each whole: (scene, cut, 0, last frame).
pub fn scene_cuts(s: &State, si: usize) -> Vec<(usize, usize, u32, u32)> {
    let n = s.cuts.scenes.get(si).map_or(0, |sc| sc.cuts.len());
    (0..n)
        .map(|ci| (si, ci, 0, len_of(s, si, ci) - 1))
        .collect()
}

/// How cut `ci` of scene `si` goes into the next, and its own length (frames) if it has one.
pub fn transition_of(s: &State, si: usize, ci: usize) -> Option<(String, Option<u32>)> {
    s.cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .and_then(|c| Some((c.transition.clone()?, c.transition_len)))
}

/// What each layer shows on a frame of any cut: (painter layer, drawing) pairs flattened,
/// in the sheet's layer order (a static layer: its one drawing).
pub fn pairs_at(s: &State, (si, ci, f): Source) -> Vec<u32> {
    let open = (si, ci) == (s.cuts.scene, s.cuts.cut);
    let cut = s.cuts.scenes.get(si).and_then(|sc| sc.cuts.get(ci));
    s.sheet
        .tracks
        .iter()
        .filter(|t| t.layer != 0)
        .flat_map(|t| {
            let d = if open {
                t.drawing_at(f)
            } else {
                let cels = cut.and_then(|c| c.tracks.get(&t.layer));
                match cels {
                    None => 0,
                    Some(cels) if t.kind == 'S' => cels
                        .iter()
                        .find(|c| c.drawing != 0)
                        .map_or(0, |c| c.drawing),
                    Some(cels) => {
                        let mut at = 0;
                        let mut d = 0;
                        for c in cels {
                            if f < at + c.hold {
                                d = c.drawing;
                                break;
                            }
                            at += c.hold;
                        }
                        d
                    }
                }
            };
            [t.layer, d]
        })
        .collect()
}

// ---- the interface's actions ----

/// The named actions ([`crate::state::Action::Other`]): `"Cut op: <op> <scene> <cut>[ <arg>]"`.
pub mod ops {
    pub const PREFIX: &str = "Cut op: ";
    pub const GO: &str = "go";
    pub const NEW_CUT: &str = "new-cut";
    pub const NEW_SCENE: &str = "new-scene";
    pub const DUPLICATE: &str = "duplicate";
    pub const DUPLICATE_SCENE: &str = "duplicate-scene";
    pub const DELETE: &str = "delete";
    pub const DELETE_SCENE: &str = "delete-scene";
    /// arg: "-1" earlier, "1" later
    pub const MOVE: &str = "move";
    pub const MOVE_SCENE: &str = "move-scene";
    /// arg: the name
    pub const RENAME: &str = "rename";
    pub const RENAME_SCENE: &str = "rename-scene";
    /// arg: frames
    pub const LENGTH: &str = "length";
    /// arg: "flash", "dissolve" or "" (a hard cut)
    /// arg: one of [`super::TRANSITIONS`]' ids, as in "Cut op: transition 0 1 dissolve"
    pub const TRANSITION: &str = "transition";
    /// arg: the transition's length in frames (0: its default)
    pub const TRANSITION_LEN: &str = "transition-length";
    /// arg: "x y w h", or "" (the whole canvas)
    pub const CAMERA: &str = "camera";

    /// The action's name.
    pub fn name(op: &str, scene: usize, cut: usize, arg: &str) -> String {
        if arg.is_empty() {
            format!("{PREFIX}{op} {scene} {cut}")
        } else {
            format!("{PREFIX}{op} {scene} {cut} {arg}")
        }
    }

    /// (op, scene, cut, arg) from an action's name.
    pub fn parse(name: &str) -> Option<(&str, usize, usize, &str)> {
        let rest = name.strip_prefix(PREFIX)?;
        let mut it = rest.splitn(4, ' ');
        let op = it.next()?;
        let sc = it.next()?.parse().ok()?;
        let c = it.next()?.parse().ok()?;
        Some((op, sc, c, it.next().unwrap_or("")))
    }
}

/// After any change to the model: the names, the sound's place in the scene, the open cut
/// within what's there.
pub fn refresh(s: &mut State) {
    s.cuts.clamp();
    s.cut_name = s.cuts.open_cut().name.clone();
    s.project.scene = s.cuts.open_scene().name.clone();
    s.sound.cut_start = cut_start(s, s.cuts.scene, s.cuts.cut);
}

/// Goes to cut `ci` of scene `si` (frame 0, as the current app's pickers do, unless
/// `frame` says), the sheet parked and the other cut put in it. Not an undo step. Whether
/// it went.
pub fn go(e: &mut Engine, s: &mut State, si: usize, ci: usize, frame: u32) -> bool {
    if si >= s.cuts.scenes.len() || ci >= s.cuts.scenes[si].cuts.len() {
        return false;
    }
    if (si, ci) == (s.cuts.scene, s.cuts.cut) {
        s.frame = frame.min(s.frames.saturating_sub(1));
        return true;
    }
    // (what was changed before is its own step, in this cut; not while playing the scene
    // through: nothing's edited, and the painter needn't show each frame)
    if !s.playing {
        super::history::record(e, s, false);
        super::catch_up(e, s);
    }
    let was_saved = super::super::files::is_clean(e, s);
    s.cuts.park(&s.sheet);
    let scene_changes = si != s.cuts.scene;
    stash_sound(s);
    s.cuts.scene = si;
    s.cuts.cut = ci;
    let cuts = s.cuts.clone();
    cuts.unpark(&mut s.sheet);
    // (the cut's drawings get their small pictures, those not made yet)
    for t in &s.sheet.tracks {
        for c in &t.cels {
            if c.drawing != 0 && !s.sheet.thumbs.contains_key(&c.drawing) {
                e.frames.stale.insert(c.drawing);
            }
        }
    }
    if scene_changes {
        load_sound(e, s);
    }
    // the cut's length from its tracks (an empty cut: one frame)
    let n = cut_len(s.cuts.open_cut(), &statics(s));
    s.frames = n;
    s.frame = frame;
    super::derive(s);
    refresh(s);
    super::sheet_changed(e, s);
    if was_saved {
        super::super::files::mark_clean(e, s);
    }
    true
}

/// Carries out a cut or scene action. None: not one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> Option<bool> {
    let (op, si, ci, arg) = ops::parse(name)?;
    if si >= s.cuts.scenes.len() || ci >= s.cuts.scenes[si].cuts.len() {
        return Some(false);
    }
    if op == ops::GO {
        return Some(go(e, s, si, ci, 0));
    }
    if s.playing {
        // (the scene is being played through: its cuts stay as they are meanwhile)
        s.playing = false;
    }
    super::history::record(e, s, false);
    super::catch_up(e, s);
    s.cuts.park(&s.sheet);
    stash_sound(s);
    let (w, h) = (s.view.doc_w, s.view.doc_h);
    let static_layers: Vec<u32> = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind == 'S')
        .map(|t| t.layer)
        .collect();
    // (a cut with nothing on it is lengthened on the active layer, or the first cel layer)
    let blank_on = s
        .sheet
        .tracks
        .get(s.active_layer)
        .filter(|t| t.kind != 'S')
        .or_else(|| s.sheet.tracks.iter().find(|t| t.kind != 'S'))
        .map(|t| t.layer);
    // where to be after it
    let mut to = (s.cuts.scene, s.cuts.cut);
    match op {
        ops::NEW_CUT => {
            let scenes = s.cuts.edit();
            let sc = &mut scenes[si];
            let id = Cuts::next_id(sc.cuts.iter().map(|c| c.id));
            let camera = sc.cuts[ci].camera;
            let n = sc.cuts.len() + 1;
            sc.cuts.insert(
                ci + 1,
                CutData {
                    id,
                    name: format!("Cut {n}"),
                    camera,
                    ..Default::default()
                },
            );
            to = (si, ci + 1);
        }
        ops::NEW_SCENE => {
            let scenes = s.cuts.edit();
            let id = Cuts::next_id(scenes.iter().map(|c| c.id));
            let n = scenes.len() + 1;
            scenes.insert(
                si + 1,
                SceneData {
                    id,
                    name: format!("Scene {n}"),
                    cuts: vec![CutData {
                        id: 1,
                        name: "Cut 1".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            );
            to = (si + 1, 0);
        }
        ops::DUPLICATE => {
            let mut copy = s.cuts.scenes[si].cuts[ci].clone();
            copy_drawings(e, s, &mut copy);
            let scenes = s.cuts.edit();
            let sc = &mut scenes[si];
            copy.id = Cuts::next_id(sc.cuts.iter().map(|c| c.id));
            copy.name = copy_name(&copy.name, sc.cuts.iter().map(|c| c.name.as_str()));
            sc.cuts.insert(ci + 1, copy);
            to = (si, ci + 1);
        }
        ops::DUPLICATE_SCENE => {
            let mut copy = s.cuts.scenes[si].clone();
            for c in &mut copy.cuts {
                copy_drawings(e, s, c);
            }
            let scenes = s.cuts.edit();
            copy.id = Cuts::next_id(scenes.iter().map(|c| c.id));
            copy.name = copy_name(&copy.name, scenes.iter().map(|c| c.name.as_str()));
            scenes.insert(si + 1, copy);
            to = (si + 1, 0);
        }
        ops::DELETE => {
            if s.cuts.scenes[si].cuts.len() < 2 {
                return Some(false);
            }
            s.cuts.edit()[si].cuts.remove(ci);
            to = match (si == s.cuts.scene, s.cuts.cut) {
                (true, c) if c > ci => (si, c - 1),
                (true, c) if c == ci => (si, ci.min(s.cuts.scenes[si].cuts.len() - 1)),
                _ => to,
            };
        }
        ops::DELETE_SCENE => {
            if s.cuts.scenes.len() < 2 {
                return Some(false);
            }
            s.cuts.edit().remove(si);
            to = match s.cuts.scene {
                o if o > si => (o - 1, s.cuts.cut),
                o if o == si => (si.min(s.cuts.scenes.len() - 1), 0),
                _ => to,
            };
        }
        ops::MOVE => {
            let by: i64 = arg.parse().unwrap_or(0);
            let n = s.cuts.scenes[si].cuts.len() as i64;
            let j = ci as i64 + by;
            if !(0..n).contains(&j) || by == 0 {
                return Some(false);
            }
            s.cuts.edit()[si].cuts.swap(ci, j as usize);
            if si == s.cuts.scene {
                if s.cuts.cut == ci {
                    to = (si, j as usize);
                } else if s.cuts.cut == j as usize {
                    to = (si, ci);
                }
            }
        }
        ops::MOVE_SCENE => {
            let by: i64 = arg.parse().unwrap_or(0);
            let n = s.cuts.scenes.len() as i64;
            let j = si as i64 + by;
            if !(0..n).contains(&j) || by == 0 {
                return Some(false);
            }
            if s.cuts.scene == si {
                to = (j as usize, s.cuts.cut);
            } else if s.cuts.scene == j as usize {
                to = (si, s.cuts.cut);
            }
            // (the open scene's clips are the sound's: kept with it)
            s.cuts.edit().swap(si, j as usize);
        }
        ops::RENAME | ops::RENAME_SCENE => {
            let name: String = arg.trim().chars().take(60).collect();
            if name.is_empty() {
                return Some(false);
            }
            let scenes = s.cuts.edit();
            if op == ops::RENAME {
                scenes[si].cuts[ci].name = name;
            } else {
                scenes[si].name = name;
            }
        }
        ops::LENGTH => {
            let Ok(n) = arg.trim().parse::<u32>() else {
                return Some(false);
            };
            let n = n.clamp(1, 99_999);
            let scenes = s.cuts.edit();
            set_length(&mut scenes[si].cuts[ci], n, &static_layers, blank_on);
        }
        ops::TRANSITION => {
            let t = Some(arg.trim().to_string()).filter(|t| known_transition(t));
            s.cuts.edit()[si].cuts[ci].transition = t;
        }
        ops::TRANSITION_LEN => {
            let Ok(n) = arg.trim().parse::<u32>() else {
                return Some(false);
            };
            let len = (n > 0).then(|| n.clamp(2, TRANSITION_MOST));
            if s.cuts.scenes[si].cuts[ci].transition_len == len {
                return Some(false);
            }
            s.cuts.edit()[si].cuts[ci].transition_len = len;
        }
        ops::CAMERA => {
            let v: Vec<f64> = arg
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            let c = match v[..] {
                [x, y, cw, ch] if cw > 0.0 && ch > 0.0 => {
                    Some(Camera::of(Some(Camera { x, y, w: cw, h: ch }), w, h))
                }
                _ => None,
            };
            s.cuts.edit()[si].cuts[ci].camera = c;
            s.cuts.show_camera = true;
        }
        _ => return Some(false),
    }
    // the open cut (perhaps another now) back in the sheet
    let was = (s.cuts.scene, s.cuts.cut);
    s.cuts.scene = to.0.min(s.cuts.scenes.len() - 1);
    s.cuts.cut = to.1.min(s.cuts.scenes[s.cuts.scene].cuts.len() - 1);
    // the sound of the scene open now (every scene's was kept in the model first, so a
    // scene put in or taken out before it doesn't move it)
    load_sound(e, s);
    let cuts = s.cuts.clone();
    cuts.unpark(&mut s.sheet);
    let n = cut_len(s.cuts.open_cut(), &statics(s));
    s.frames = n;
    if was != (s.cuts.scene, s.cuts.cut) {
        s.frame = 0;
    }
    super::derive(s);
    refresh(s);
    super::sync(e, s);
    super::show(e, s);
    // (what the cut left had decoded goes now, and its memory back to the system: a cut's
    // action is rare, and its drawings can be big)
    super::trim(e, s);
    super::held::give_back();
    Some(true)
}

/// The open scene's sound (as the timeline has it: moved, muted) kept in the model, before
/// the scenes change.
pub fn stash_sound(s: &mut State) {
    let sc = s.cuts.scene;
    if s.cuts
        .scenes
        .get(sc)
        .is_some_and(|x| x.audio != s.sound.clips)
    {
        let clips = s.sound.clips.clone();
        s.cuts.keep()[sc].audio = clips;
    }
}

/// The sound becomes the open scene's (from the model), its files decoded if need be.
pub fn load_sound(e: &mut Engine, s: &mut State) {
    let clips = s.cuts.open_scene().audio.clone();
    if clips != s.sound.clips {
        s.sound.clips = clips;
    }
    s.sound.cut_start = cut_start(s, s.cuts.scene, s.cuts.cut);
    super::super::sound::scene_changed(e, s);
}

/// A copy's name: "Cut 1 copy", "Cut 1 copy 2"…
fn copy_name<'a>(name: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: Vec<&str> = taken.collect();
    let base = format!("{name} copy");
    if !taken.contains(&base.as_str()) {
        return base;
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken.contains(&n.as_str()))
        .unwrap_or(base)
}

/// A duplicated cut's own copies of its drawings (changing one doesn't change the other):
/// a drawing kept compressed is shared with its copy until one changes (the store keeps
/// the same bytes for both); one in the painter is copied there.
fn copy_drawings(e: &mut Engine, s: &mut State, cut: &mut CutData) {
    let mut map: BTreeMap<u32, u32> = BTreeMap::new();
    for cels in cut.tracks.values_mut() {
        for c in cels.iter_mut().filter(|c| c.drawing != 0) {
            let d = c.drawing;
            let n = *map.entry(d).or_insert_with(|| copy_drawing(e, d));
            c.drawing = n;
        }
    }
    for (from, to) in map {
        if let Some(st) = s.sheet.status.get(&from).copied() {
            s.sheet.status.insert(to, st);
        }
        if let Some(t) = s.sheet.thumbs.get(&from).cloned() {
            s.sheet.thumbs.insert(to, t);
        }
    }
}

/// A new drawing with `d`'s pixels, kept compressed (never decoded in the painter for it):
/// sharing what the store keeps of `d` (the same bytes until one changes), or, for a drawing
/// changed since it was kept, a copy packed at once.
fn copy_drawing(e: &mut Engine, d: u32) -> u32 {
    if let Some(k) = e.frames.store.drawings.get(&d).cloned() {
        let n = e.painter.new_drawing();
        e.painter.forget_drawing(n);
        e.frames.store.drawings.insert(n, k);
        if let Some(o) = e.frames.store.origin.get(&d).cloned() {
            e.frames.store.origin.insert(n, o);
        }
        return n;
    }
    if !e.painter.has_drawing(d) {
        // (nothing kept of it: an empty drawing)
        return e.painter.new_drawing();
    }
    let c = e.painter.copy_drawing(d);
    if let Some(t) = e.painter.take_drawing(c) {
        let kept = std::sync::Arc::new(super::store::Store::pack(t));
        e.frames.store.drawings.insert(c, kept);
    }
    e.frames.mark(c);
    c
}

/// A cut made `n` frames long: longer, the cels that reach its end are held longer (or a
/// blank goes on the first cel layer when none reaches it); shorter, what's past the end
/// goes.
pub fn set_length(cut: &mut CutData, n: u32, statics: &[u32], blank_on: Option<u32>) {
    let len = cut_len(cut, &|l| statics.contains(&l));
    if n == len {
        return;
    }
    let cel_layers: Vec<u32> = cut
        .tracks
        .keys()
        .copied()
        .filter(|l| !statics.contains(l))
        .collect();
    if n > len {
        let mut grew = false;
        for l in &cel_layers {
            let Some(t) = cut.tracks.get_mut(l) else {
                continue;
            };
            let end: u32 = t.iter().map(|c| c.hold).sum();
            if end == len
                && let Some(c) = t.last_mut()
            {
                c.hold += n - len;
                grew = true;
            }
        }
        if !grew {
            // (a cut with nothing on it: a blank as long as asked, on its first cel layer)
            if let Some(l) = cel_layers.first().copied().or(blank_on) {
                let t = cut.tracks.entry(l).or_default();
                let end: u32 = t.iter().map(|c| c.hold).sum();
                t.push(Cel::new(0, n - end, Mark::None));
            }
        }
    } else {
        for l in &cel_layers {
            let Some(t) = cut.tracks.get_mut(l) else {
                continue;
            };
            let mut at = 0;
            let mut keep = Vec::new();
            for c in t.iter() {
                if at >= n {
                    break;
                }
                keep.push(Cel {
                    hold: c.hold.min(n - at),
                    ..*c
                });
                at += c.hold;
            }
            *t = keep;
        }
    }
}

#[cfg(test)]
mod tests;
