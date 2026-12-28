//! Layers, drawings and their exposures on the timeline, onion skin, playback, and the
//! picture the canvas shows.
//!
//! - [`sheet`]: the exposure sheet (each layer's cels), as the interface sees it in
//!   [`State::sheet`], and its edits;
//! - this file: the painter kept in step with it. The painter's layers are the layers
//!   (the interface's eye, lock and opacity go to them, their undo comes back); going to a
//!   frame shows each layer's drawing exposed there (`show_drawings`), so strokes land on
//!   it; painting a blank frame starts a drawing there; playback moves the frame on time;
//!   the onion skin is laid under the picture.
//! - [`thumbs`]: the drawings' small pictures for the strips; [`demo`]: the demo's drawings;
//! - [`store`]: drawings not showing, kept compressed out of the painter ([`load_drawings`]
//!   brings them back, [`trim`] puts away what isn't wanted);
//! - [`gpu`]: the picture composited on the GPU (each drawing's tiles kept there), the
//!   painter's own picture ([`picture`]) where the GPU can't.

pub mod cuts;
mod demo;
pub mod fast;
pub mod gpu;
mod held;
pub mod history;
pub mod onion;
pub mod rate;
pub mod retime;
pub mod sheet;
pub mod store;
mod thumbs;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use sheet::{Cel, FrameRange, Mark, Sheet, Thumb, Track, derive};

use super::Engine;
use crate::state::{Action, Layer, State};

/// The actions this file carries out that the interface asks for by name
/// ([`Action::Other`]).
pub mod ops {
    pub const DUPLICATE_DRAWING: &str = "Duplicate drawing";
    pub const BLANK_FRAME: &str = "Blank frame";
    pub const HOLD: [&str; 3] = ["Hold on 1s", "Hold on 2s", "Hold on 3s"];
    pub const KEY: &str = "Key";
    pub const BREAKDOWN: &str = "Breakdown";
    pub const IN_BETWEEN: &str = "In-between";
    pub const CLEAR_MARK: &str = "Clear mark";
    pub const INSERT_FRAME: &str = "Insert frame";
    /// F6: a key here, a copy of the drawing held here (as Animate's Insert Keyframe)
    pub const INSERT_KEY: &str = "Insert keyframe";
    /// F7: a key here, a new empty drawing
    pub const INSERT_BLANK_KEY: &str = "Insert blank keyframe";
    /// F5: one more frame of what's held here; past the end, the last drawing reaches it
    pub const EXTEND_FRAME: &str = "Extend frame";
    /// Shift+F6: the key here taken away (the drawing before holds over it)
    pub const CLEAR_KEY: &str = "Remove keyframe";
    pub const REMOVE_FRAME: &str = "Remove frame";
    pub const EXTEND_HOLD: &str = "Extend hold";
    pub const REVERSE: &str = "Reverse frames";
    pub const REMOVE_DRAWING: &str = "Remove drawing";
    /// "Delete drawing <id>": every exposure of that drawing on the active layer taken out
    /// (the drawings strip's right-click "Delete frame")
    pub const DELETE_DRAWING: &str = "Delete drawing ";
    pub const HOLD_LONGER: &str = "Hold longer";
    pub const HOLD_SHORTER: &str = "Hold shorter";
    pub const COPY_FRAMES: &str = "Copy frames";
    pub const PASTE_FRAMES: &str = "Paste frames";
    /// the picked frames (or the cel under the playhead) again right after, as new drawings
    pub const DUPLICATE_FRAMES: &str = "Duplicate frames";
    /// the picked frames repeated (the same drawings) once, twice or three times more
    pub const CYCLE: [&str; 3] = ["Cycle ×1", "Cycle ×2", "Cycle ×3"];
    /// the picked frames back and forth once more (A B C B A B C)
    pub const CYCLE_BACK: &str = "Back and forth";
    /// (a drag) the active layer's cel `i` held `n` frames: this, then "i n"
    pub const SET_HOLD: &str = "Set hold: ";
    /// (a drag) the active layer's cel `i` moved to place `to`: this, then "i to"
    pub const MOVE_CEL: &str = "Move cel: ";
    /// (picked cels) the active layer's cels held as given: this, then "i:h i:h …"
    pub const SET_HOLDS: &str = "Set holds: ";
    /// (picked cels, dragged) moved together to place `to`: this, then "to i j k…"
    pub const MOVE_CELS: &str = "Move cels: ";
    /// + frames dragged, then the cels: moved that far, past the end on the very frame (`Track::move_cels_by`)
    pub const MOVE_CELS_BY: &str = "Move cels by: ";
    /// R held: the drawings around this frame roll by; Shift+R: the keys and breakdowns
    pub const FLIP: &str = "Flip";
    pub const FLIP_KEYS: &str = "Flip keys";
    /// R let go: back to where the flip started
    pub const FLIP_END: &str = "Flip end";
    /// this frame pinned to the light table (its drawings in blue under everything), or off
    pub const PIN: &str = "Pin this frame";
    /// the active layer's production stage: this, then one of `ppstudio::STAGES` (or
    /// "none")
    pub const SET_STAGE: &str = "Stage: ";
    /// every layer with no stage put in one from its name (the current app's `guessStage`)
    pub const SORT_STAGES: &str = "Sort layers into stages";
    /// a layer in the next stage just above the active one, its drawings empty and timed as
    /// the active one's in every cut (the current app's `traceLayer`)
    pub const TRACE: &str = "New layer from this: ";
    pub const UNPIN: &str = "Unpin this frame";
    pub const UNPIN_ALL: &str = "Unpin all";
    /// a sync marker on this frame of the scene, or off it again (Shift+M; the ruler's
    /// menu says which)
    pub const MARKER: &str = "Add a marker";
    pub const MARKER_OFF: &str = "Remove the marker";
    /// the list of this cut's markers, to go to one
    pub const MARKERS: &str = "Markers…";
    /// (while playing: tapping to the sound only adds)
    pub const MARKER_ADD: &str = "Add a marker now";
    /// the playhead to a marker: this, then its scene frame
    pub const MARKER_GO: &str = "Go to marker: ";
    /// (the exposure sheet) on the active layer, from frame `f`, drawing number `n` (the
    /// layer's numbering; one more than it has: a new drawing) or `x` (an empty cel):
    /// this, then "f n"
    pub const SET_KEY: &str = "Set key: ";
    /// (the exposure sheet) a note on frame `f` of this cut: this, then "action f text" or
    /// "dialogue f text" (no text: none)
    pub const SET_NOTE: &str = "Set note: ";
    pub const BOIL: &str = "Boil…";
    pub const ALL_ON: [&str; 3] = ["All on ones", "All on twos", "All on threes"];
    pub const DELETE_LAYER: &str = "Delete layer";
    /// (layers picked together) these layers deleted: this, then their ids (never every one)
    pub const DELETE_LAYERS: &str = "Delete layers: ";
    pub const DUPLICATE_LAYER: &str = "Duplicate layer";
    /// (layers picked together) merged into the lowest, put in a new group, duplicated:
    /// this, then their ids; each one undo step
    pub const MERGE_LAYERS: &str = "Merge layers: ";
    pub const GROUP_LAYERS: &str = "Group layers: ";
    pub const DUPLICATE_LAYERS: &str = "Duplicate layers: ";
    /// every layer into one (the hidden ones let go of)
    pub const FLATTEN: &str = "Flatten";
    /// the active layer and the one below it, into a new group
    pub const COMBINE_DOWN: &str = "Combine down";
    pub const LAYER_UP: &str = "Move layer up";
    pub const LAYER_DOWN: &str = "Move layer down";
    pub const LOOP_FROM: &str = "Loop from here";
    pub const LOOP_TO: &str = "Loop to here";
    pub const CLEAR_LOOP: &str = "Clear the loop range";
    /// (the ruler's in and out handles, dragged) the loop range: this, then "a b"; the whole
    /// cut: none
    pub const SET_LOOP: &str = "Loop range: ";
    // the active layer (the layers panel)
    pub const MERGE_DOWN: &str = "Merge down";
    pub const ADD_MASK: &str = "Add mask";
    /// paint on the mask, or on the colour again (a toggle)
    pub const EDIT_MASK: &str = "Edit mask";
    pub const APPLY_MASK: &str = "Apply mask";
    pub const DELETE_MASK: &str = "Delete mask";
    pub const NEW_GROUP: &str = "New group";
    pub const LEAVE_GROUP: &str = "Leave group";
    /// a group's: this, then the group's id
    pub const UNGROUP: &str = "Ungroup: ";
    pub const MERGE_GROUP: &str = "Merge group: ";
    pub const DELETE_GROUP: &str = "Delete group: ";
    /// a group's own blend mode: this, then "<group id> <mode>" ("pass": pass-through)
    pub const GROUP_BLEND: &str = "Group blend: ";
    pub const GROUP_UP: &str = "Move group up: ";
    pub const GROUP_DOWN: &str = "Move group down: ";
    /// a layer dragged in the list: this, then "<layer id> <index from the bottom> <group>"
    pub const MOVE_LAYER_TO: &str = "Move layer to: ";

    /// A named action for group `gid` (`op` one of the group ops above).
    pub fn group_op(op: &str, gid: u32) -> String {
        format!("{op}{gid}")
    }
}

/// Onion skin's colours (before, after) and the nearest one's opacity.
const ONION_BEFORE: u32 = 0xE0453A;
/// the light table's pinned frames (the current app's `PIN_COLOUR`)
const PIN_COLOUR: u32 = 0x3D6BFF;

/// The frames pinned to the light table in the open cut (none in another cut's).
pub fn light_table(s: &State) -> &[u32] {
    if s.pins_in == (s.cuts.scene, s.cuts.cut) {
        &s.pins
    } else {
        &[]
    }
}

/// Whether the onion skin or a light table shows anything over the canvas.
pub fn overlays_on(s: &State) -> bool {
    (s.onion || !light_table(s).is_empty() || !table_layers(s).is_empty()) && !s.playing
}

/// Non-photo blue: the pencil colour a camera (or a scanner) doesn't see.
pub const NON_PHOTO_BLUE: u32 = 0xA4DDED;

/// An onion entry's colour that means "the drawing's own colours" (not a tint).
pub const OWN_COLOURS: u32 = 1 << 24;

/// The layers the stage light table shows (top first): the paint layers in its stage whose
/// eye is open, but not ones the view shows already (the current app's `lightTableLayers`).
pub fn table_layers(s: &State) -> Vec<usize> {
    let Some(st) = &s.table_stage else {
        return Vec::new();
    };
    let left_out = view_hidden_layers(s);
    (0..s.sheet.tracks.len())
        .filter(|&i| {
            let id = s.sheet.tracks[i].layer;
            s.layers.get(i).is_some_and(|l| l.visible && !l.adjust)
                && s.stages.get(&id) == Some(st)
                && left_out.contains(&id)
        })
        .collect()
}
const ONION_AFTER: u32 = 0x22A05A;
/// An opacity drag is one undo step: it's recorded once the slider rests this long.
const OPACITY_SETTLES: Duration = Duration::from_millis(300);

/// Playback: from when and which frame, at what rate, and how many frames on.
#[derive(Debug, Clone)]
struct Play {
    t0: Instant,
    from: u32,
    fps: u32,
    n: u64,
    /// the frame showing at Play is outside the loop range: the range's first frame, shown
    /// once the clock starts (the frame showing holds till then, as it does for the sound)
    jump: Option<u32>,
    /// playing the whole scene: its output frames (cut after cut, with the transitions);
    /// `from` and the position are indices into them
    scene: Option<Arc<Vec<cuts::OutFrame>>>,
}

/// Flipping, as animators flip paper: while R is held the drawings around the frame roll
/// by, back and forth (Shift+R: the cut's keys and breakdowns); let go, it's back.
#[derive(Debug, Clone)]
struct Flip {
    /// where it started (and goes back to)
    origin: u32,
    frames: Vec<u32>,
    step: usize,
    next: Instant,
}

/// Frames a second while flipping (the current app's `FLIP_FPS`).
const FLIP_FPS: u64 = 8;

/// Which of `n` frames shows at step `i` of a flip: back and forth (0 1 2 1 0 1 …).
fn flip_index(i: usize, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let period = 2 * (n - 1);
    let k = i % period;
    if k < n { k } else { period - k }
}

/// What playback and the drawings keep between frames.
#[derive(Debug, Default)]
pub struct Frames {
    /// each drawing's revision: counted up when it changes ([`Frames::mark`])
    pub revs: HashMap<u32, u64>,
    /// fast playback's pictures (S23-T27)
    pub fast: fast::Fast,
    /// a flip going on (R held)
    flip: Option<Flip>,
    pub(crate) ready: bool,
    /// the painter's layers made at the start (top first), until the state has their ids
    boot: Vec<u32>,
    /// the layers as the interface had them after the last sync (and each opacity)
    last: Vec<(Layer, f32)>,
    /// tracks of layers that are gone (an undo may bring them back)
    graveyard: HashMap<u32, Track>,
    /// (layer, drawing) pairs last shown
    asked: Vec<u32>,
    /// the last `show` changed the drawings (the next flush is a frame change, not paint)
    showed: bool,
    /// the onion skin: its drawings, its picture, the picture with it underneath
    onion_key: Vec<u32>,
    /// and each one's shift (shift & trace) then
    onion_shifts: Vec<[f32; 3]>,
    onion: onion::Onion,
    out: Vec<u8>,
    onion_shown: bool,
    /// the whole picture must go up next
    pub(in crate::shell::engine) full: bool,
    play: Option<Play>,
    /// an opacity change not recorded yet: the layer, its settings before, when last moved
    opacity: Option<(u32, brush::LayerProps, Instant)>,
    /// the groups as the interface had them after the last sync, and a group's opacity
    /// drag not recorded yet (the group as it was, when last moved)
    last_groups: Vec<crate::state::Group>,
    group_opacity: Option<(crate::state::Group, Instant)>,
    /// the painter's history count when the masks' thumbnails were last made
    masks_seen: Option<(u64, usize)>,
    /// drawings whose thumbnails are out of date
    stale: BTreeSet<u32>,
    /// drawings changed since animated clips last looked (S23-T17)
    edited: BTreeSet<u32>,
    /// a thumbnail being made on another thread (a drawing kept out of the painter): which,
    /// from what, and where it comes
    thumb_going: Option<(
        u32,
        Arc<store::Kept>,
        std::sync::mpsc::Receiver<Option<Thumb>>,
    )>,
    /// the painter's history as last seen (undo / redo change drawings)
    history: (bool, bool, u32, u32),
    /// copied cels and the layer they're from
    /// frames copied (the drawing and mark on each) and the layer they're from
    clipboard: Option<(u32, Vec<(u32, Mark)>)>,
    /// a drawing painted on since the last tick
    painted: Option<u32>,
    /// what the last tick saw (when it's all the same and nothing is due, a tick does
    /// nothing): the frame, the active layer, the layers' count
    seen: (u32, usize, usize),
    /// drawings not showing, kept compressed ([`store`])
    pub store: store::Store,
    /// the painter's history count when last seen (an edit: that drawing's kept copy is
    /// out of date)
    edits_seen: u64,
    /// the next and previous frames' drawings, being decoded on another thread
    prefetch: Option<(Vec<u32>, std::sync::mpsc::Receiver<Prefetched>)>,
    /// when to put away drawings not wanted any more
    trim_at: Option<Instant>,
    /// drawings around the frame are to be asked for ahead (next tick)
    ahead_due: bool,
    /// the picture made on the GPU ([`gpu`])
    pub gpu: gpu::GpuFrames,
    /// layers that show others' strokes as they draw them (drawing together): no
    /// drawings, no exposures, left as they are when frames change
    pub previews: std::collections::HashSet<u32>,
    /// the timeline's undo steps ([`history`])
    pub undo: history::History,
    /// the pictures a dissolve holds while the whole scene plays, by the frame they are, and
    /// those being made
    pub held: HashMap<cuts::Source, Arc<cuts::HeldPic>>,
    held_making: Option<held::Making>,
    /// the second view's own frame being made, and what it was made from
    split_making: Option<held::Making>,
    split_key: Option<(usize, usize, u32, u64)>,
}

/// Drawings decoded ahead (on another thread).
type Prefetched = Vec<(u32, Vec<((i32, i32), brush::DecodedTile)>)>;

impl Frames {
    /// Playback's clock, for the sound (`engine/sound`): when frame `from` shows (on the
    /// shown frames' time: ticks run that far ahead), `from`, and the rate; None while not
    /// playing (or before the first tick of a play).
    pub fn play_clock(&self) -> Option<(Instant, u32, u32)> {
        self.play.as_ref().map(|p| (p.t0, p.from, p.fps))
    }

    /// Playback starts again at the next tick (its cuts changed under it).
    pub fn restart_play(&mut self) {
        self.play = None;
    }

    /// Playing the whole scene: its length in frames (the clock counts scene frames then).
    pub fn scene_play_len(&self) -> Option<u32> {
        let sc = self.play.as_ref()?.scene.as_ref()?;
        Some(sc.len() as u32)
    }

    /// A play that hasn't moved on yet starts its clock at `t0` instead, when that's later
    /// (the sound's output can only be heard from then: its first frame holds until it is).
    pub fn hold_play_until(&mut self, t0: Instant) {
        if let Some(p) = &mut self.play
            && p.n == 0
            && t0 > p.t0
        {
            p.t0 = t0;
        }
    }

    /// The drawings changed since the last call (animated clips follow them).
    pub(crate) fn take_edited(&mut self) -> BTreeSet<u32> {
        std::mem::take(&mut self.edited)
    }

    /// [`Self::mark`], for the engine's other parts (a linked picture read again).
    pub(crate) fn mark_changed(&mut self, drawing: u32) {
        self.mark(drawing);
    }

    /// A drawing changed: its thumbnail and onion skin are made again.
    pub(crate) fn mark(&mut self, drawing: u32) {
        // (its revision: pictures made of it, the shot board's, fast playback's, are made
        // again)
        *self.revs.entry(drawing).or_default() += 1;
        self.stale.insert(drawing);
        self.edited.insert(drawing);
        self.onion.forget(drawing);
        self.gpu.forget.push(drawing as u64);
        self.gpu.warm.done = None;
        // (the onion skin showing it is made again too)
        if self.onion_key.chunks(3).any(|e| e[0] == drawing) {
            self.onion_key.clear();
        }
    }

    /// A drawing changed from outside (someone else's tiles, drawing together): its
    /// thumbnail and onion skin are made again, and its GPU copy (unless a layer shows it:
    /// its changed tiles go up then).
    pub fn remote_changed(&mut self, drawing: u32) {
        self.mark(drawing);
    }

    /// A sign of the revisions of the drawings in `pairs` (layer, drawing, …): it changes
    /// when any of them is painted on.
    pub fn revs_sig(&self, pairs: &[u32]) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in pairs.chunks(2) {
            if let Some(d) = p.get(1).filter(|d| **d != 0) {
                (d, self.revs.get(d).copied().unwrap_or(0)).hash(&mut h);
            }
        }
        h.finish()
    }

    /// The painter's id for the interface's layer `i`.
    fn id(&self, s: &State, i: usize) -> u32 {
        match s.sheet.tracks.get(i) {
            Some(t) if t.layer != 0 => t.layer,
            _ => self.boot.get(i).copied().unwrap_or(0),
        }
    }
}

/// The painter's layers and drawings made from the state's (the demo's drawings painted).
fn setup(e: &mut Engine, s: &State) {
    let mut st = s.clone();
    derive(&mut st);
    let n = st.layers.len();
    let mut ids = vec![0u32; n];
    // bottom first: each new layer goes above the one before
    for (k, i) in (0..n).rev().enumerate() {
        let name = st.layers[i].name.clone();
        ids[i] = if k == 0 {
            let first = e.painter.layers()[0].id;
            let mut p = e.painter.layers()[0].props.clone();
            p.name = name;
            e.painter.set_layer_props(first, p, false);
            e.painter.set_active_layer(first);
            first
        } else {
            e.painter.add_layer(&name)
        };
    }
    for (t, id) in st.sheet.tracks.iter_mut().zip(&ids) {
        t.layer = *id;
    }
    e.painter.reserve_drawings(st.sheet.max_drawing());
    if st.sheet.demo {
        demo::paint(e, &st, &st.sheet.tracks);
    }
    for (i, l) in st.layers.iter().enumerate() {
        let Some(pl) = e.painter.layers().iter().find(|p| p.id == ids[i]) else {
            continue;
        };
        let mut p = pl.props.clone();
        p.visible = l.visible;
        p.locked = l.locked;
        p.opacity = st.sheet.tracks[i].opacity;
        e.painter.set_layer_props(ids[i], p, false);
    }
    e.painter.clear_history();
    if let Some(&a) = ids.get(st.active_layer) {
        e.painter.set_active_layer(a);
    }
    let h = history(e);
    let f = &mut e.frames;
    f.stale = st.sheet.tracks.iter().flat_map(|t| t.drawings()).collect();
    f.boot = ids;
    f.ready = true;
    f.full = true;
    f.history = h;
    show(e, &st);
}

fn ensure(e: &mut Engine, s: &mut State) {
    if !e.frames.ready {
        setup(e, s);
        if std::env::var_os("KRAYUMI_PLAY").is_some() {
            // (for checks: play from the start, on a headless display; the whole scene with
            // KRAYUMI_PLAY_SCENE)
            s.playing = true;
            if std::env::var_os("KRAYUMI_PLAY_SCENE").is_some() {
                s.strips.play_range = 1;
            }
        }
    }
    sync(e, s);
}

fn history(e: &Engine) -> (bool, bool, u32, u32) {
    let p = &e.painter;
    (
        p.can_undo(),
        p.can_redo(),
        p.undo_drawing(),
        p.redo_drawing(),
    )
}

/// The interface's layer changes go to the painter, then the painter's layers (as undo
/// leaves them) come back to the interface, and drawings started on blank frames join the
/// sheet.
pub(crate) fn sync(e: &mut Engine, s: &mut State) {
    for (i, t) in s.sheet.tracks.iter_mut().enumerate() {
        if t.layer == 0
            && let Some(&id) = e.frames.boot.get(i)
        {
            t.layer = id;
        }
    }
    derive(s);
    // the light table's pins are the open cut's: another scene or cut lets them go (as the
    // current app's; coming back doesn't bring them back)
    let here = (s.cuts.scene, s.cuts.cut);
    if s.pins_in != here {
        s.pins.clear();
        s.pins_in = here;
    }
    // the stage view: the layers it leaves out (a view: the document doesn't change)
    e.painter.set_view_hidden(&view_hidden_layers(s));
    let now = Instant::now();
    // 1. what the interface changed
    if e.frames.last.len() == s.layers.len() {
        for i in 0..s.layers.len() {
            let id = s.sheet.tracks[i].layer;
            let Some(pl) = e.painter.layers().iter().find(|p| p.id == id) else {
                continue;
            };
            let mut p = pl.props.clone();
            let (was, was_opacity) = &e.frames.last[i];
            let l = &s.layers[i];
            if l.visible != was.visible
                || l.locked != was.locked
                || l.name != was.name
                || l.blend != was.blend
                || l.clip != was.clip
                || l.alpha_lock != was.alpha_lock
            {
                p.visible = l.visible;
                p.locked = l.locked;
                p.name = l.name.clone();
                p.blend = l.blend;
                p.clip = l.clip;
                p.alpha_lock = l.alpha_lock;
                e.painter.set_layer_props(id, p.clone(), true);
            }
            let o = s.sheet.tracks[i].opacity.clamp(0.0, 1.0);
            if (o - was_opacity).abs() > 1e-4 {
                let before = match e.frames.opacity.take() {
                    Some((pid, before, _)) if pid == id => before,
                    Some((pid, before, _)) => {
                        e.painter.commit_layer_props(pid, before);
                        p.clone()
                    }
                    None => p.clone(),
                };
                p.opacity = o;
                e.painter.set_layer_props(id, p, false);
                e.frames.opacity = Some((id, before, now));
            }
        }
    }
    // the groups: a name or eye is one undo step; an opacity drag one once it rests
    if e.frames.last_groups.len() == s.groups.len() {
        for (g, was) in s.groups.iter().zip(&e.frames.last_groups) {
            if g == was || g.id != was.id {
                continue;
            }
            if g.name != was.name || g.visible != was.visible {
                e.painter
                    .set_group(g.id, &g.name, g.visible, was.opacity, true);
            }
            if (g.opacity - was.opacity).abs() > 1e-4 {
                let before = match e.frames.group_opacity.take() {
                    Some((b, _)) if b.id == g.id => b,
                    Some((b, _)) => {
                        e.painter.commit_group(b.id, &b.name, b.visible, b.opacity);
                        was.clone()
                    }
                    None => was.clone(),
                };
                e.painter
                    .set_group(g.id, &g.name, g.visible, g.opacity, false);
                e.frames.group_opacity = Some((before, now));
            }
        }
    }
    // 2. the painter's layers, top first
    let active_id = s.sheet.tracks.get(s.active_layer).map(|t| t.layer);
    let mut old: HashMap<u32, Track> = s.sheet.tracks.drain(..).map(|t| (t.layer, t)).collect();
    let mut tracks = Vec::new();
    let mut layers = Vec::new();
    let editing = e
        .painter
        .is_editing_mask()
        .then(|| e.painter.active_layer());
    for pl in e.painter.layers().iter().rev() {
        let mut t = old
            .remove(&pl.id)
            .or_else(|| e.frames.graveyard.remove(&pl.id))
            .unwrap_or_else(|| {
                // (a fill layer, a live copy or a linked picture is one drawing all cut long)
                let still = !pl.props.fill.is_empty()
                    || pl.props.copy_of != 0
                    || !pl.props.link.is_empty()
                    || !pl.props.shape.is_empty();
                Track::new(pl.id, if still { 'S' } else { 'C' })
            });
        t.opacity = pl.props.opacity;
        layers.push(Layer {
            name: pl.props.name.clone(),
            visible: pl.props.visible,
            locked: pl.props.locked,
            kind: t.kind,
            blend: pl.props.blend,
            clip: pl.props.clip,
            alpha_lock: pl.props.alpha_lock,
            mask: pl.has_mask(),
            editing_mask: editing == Some(pl.id),
            group: pl.group(),
            adjust: pl.props.adjust.is_some(),
            styled: pl.props.style.any(),
            toned: pl.props.style.tone.is_some(),
            text: !pl.props.text.is_empty(),
            lines: pl.props.lines,
            fill: !pl.props.fill.is_empty(),
            speed_lines: super::fill::is_lines(&pl.props.fill),
            smart: pl.props.smart.is_some(),
            live_copy: pl.props.copy_of != 0,
            linked: !pl.props.link.is_empty(),
            shape: !pl.props.shape.is_empty(),
        });
        tracks.push(t);
    }
    e.frames
        .graveyard
        .extend(old.into_iter().filter(|(id, _)| *id != 0));
    s.sheet.tracks = tracks;
    s.layers = layers;
    s.groups = e
        .painter
        .groups()
        .iter()
        .map(|g| crate::state::Group {
            id: g.id,
            name: g.name.clone(),
            visible: g.visible,
            opacity: g.opacity,
            parent: g.parent,
            blend: g.blend,
        })
        .collect();
    s.active_layer = active_id
        .and_then(|a| s.sheet.tracks.iter().position(|t| t.layer == a))
        .unwrap_or(s.active_layer.min(s.layers.len().saturating_sub(1)));
    if let Some(t) = s.sheet.tracks.get(s.active_layer)
        && e.painter.active_layer() != t.layer
    {
        e.painter.set_active_layer(t.layer);
    }
    // 3. drawings the painter started on blank frames (painting where nothing was)
    if !e.is_stroking() {
        let hold = s.strips.picked[3] as u32 + 1;
        for t in &mut s.sheet.tracks {
            // (a layer that isn't the project's: others' strokes, the quick mask)
            if e.frames.previews.contains(&t.layer) {
                continue;
            }
            let asked_blank = e.frames.asked.chunks(2).any(|p| p == [t.layer, 0]);
            let d = e.painter.layer_drawing(t.layer);
            if asked_blank && d != 0 && t.drawing_at(s.frame) == 0 {
                let hold = if s.frame < s.frames {
                    hold.min(s.frames - s.frame)
                } else {
                    hold
                };
                if t.kind == 'S' {
                    // (a static layer's drawing, in place of its first)
                    t.set_static_drawing(d);
                } else {
                    t.insert_after(s.frame, Cel::new(d, hold, Mark::None));
                }
                // (one undo step with the stroke that made the drawing)
                e.frames.undo.join = true;
                for p in e.frames.asked.chunks_mut(2) {
                    if p[0] == t.layer {
                        p[1] = d;
                    }
                }
                e.frames.mark(d);
            }
        }
    }
    derive(s);
    e.frames.last = s
        .layers
        .iter()
        .cloned()
        .zip(s.sheet.tracks.iter().map(|t| t.opacity))
        .collect();
    e.frames.last_groups = s.groups.clone();
}

/// A layer the painter made with its drawing already in it (a fill layer): that drawing
/// goes on its track (all cut long on a static track, else on this frame), so showing
/// another frame doesn't put it away as a blank.
pub(crate) fn adopt(e: &mut Engine, s: &mut State, layer: u32) {
    let d = e.painter.layer_drawing(layer);
    let Some(t) = s.sheet.tracks.iter_mut().find(|t| t.layer == layer) else {
        return;
    };
    if d == 0 || t.drawing_at(s.frame) == d {
        return;
    }
    if t.kind == 'S' {
        t.set_static_drawing(d);
    } else {
        let hold = s.frames.saturating_sub(s.frame).max(1);
        t.insert_after(s.frame, Cel::new(d, hold, Mark::None));
    }
    e.frames.mark(d);
}

/// Each layer shows its drawing exposed on the current frame. Whether the painter changed.
pub(crate) fn show(e: &mut Engine, s: &State) -> bool {
    e.frames.showed = false;
    if e.is_stroking() {
        return false;
    }
    let mut pairs = Vec::new();
    for (i, t) in s.sheet.tracks.iter().enumerate() {
        let id = e.frames.id(s, i);
        if e.frames.previews.contains(&id) {
            continue;
        }
        // (the pose test, while playing: the last key's drawing, S23-T26)
        let mut d = fast::pose_drawing(&t.cels, t.kind, s.frame, fast::pose_mode(s))
            .unwrap_or_else(|| t.drawing_at(s.frame));
        // a drawing just started on a blank frame stays until the sheet takes it
        let shows = e.painter.layer_drawing(id);
        if d == 0 && shows != 0 && e.frames.asked.chunks(2).any(|p| p == [id, 0]) {
            d = shows;
        }
        pairs.extend([id, d]);
    }
    let need = pairs
        .chunks(2)
        .any(|p| e.painter.layer_drawing(p[0]) != p[1]);
    // (another frame: painting on a mask ends, as the painter shows other drawings only
    // then)
    if need && e.painter.is_editing_mask() {
        let a = e.painter.active_layer();
        e.painter.set_mask_editing(a, false);
    }
    if !need {
        e.frames.asked = pairs;
        // (back on what the painter shows: the GPU's own view of the frame goes)
        let was = e.frames.gpu.view.take().is_some();
        e.frames.showed = was;
        return was;
    }
    // composited on the GPU: the painter shows these drawings later, once the frame rests
    // or something is to be done on it (`catch_up`); the GPU shows them now
    if gpu::lazy(e) {
        if e.frames.gpu.view.as_ref() == Some(&pairs) {
            return false;
        }
        e.frames.gpu.view = Some(pairs);
        e.frames.gpu.view_at = Some(Instant::now());
        e.frames.showed = true;
        return true;
    }
    e.frames.gpu.view = None;
    let wanted: Vec<u32> = pairs.chunks(2).map(|p| p[1]).collect();
    load_drawings(e, &wanted);
    gpu::before_show(e);
    if e.painter.show_drawings(&pairs) {
        gpu::after_show(e);
        e.frames.asked = pairs;
        e.frames.showed = true;
        // (putting away waits for a pause: frame changes stay quick while scrubbing; unless
        // too much is held meanwhile)
        if held_tiles(e) > HELD_TILES || s.playing {
            trim(e, s);
        } else {
            e.frames.trim_at = Some(Instant::now() + TRIM_AFTER);
        }
        return true;
    }
    false
}

/// The exposures changed from outside (drawing together: someone's timeline): each layer
/// shows its drawing for the frame again.
pub fn sheet_changed(e: &mut Engine, s: &mut State) -> bool {
    sync(e, s);
    let shown = show(e, s);
    // (not an undo step: the next one starts from here)
    history::rebase(e, s);
    shown
}

/// The painter shows the frame's drawings now (the GPU may have shown them without it, while
/// scrubbing or playing): before anything is done on the frame.
pub fn catch_up(e: &mut Engine, s: &State) {
    if e.frames.gpu.view.is_none() {
        return;
    }
    e.frames.gpu.catching_up = true;
    show(e, s);
    e.frames.gpu.catching_up = false;
}

/// Drawings brought back into the painter from the store (those it hasn't), decoded on
/// every core.
pub fn load_drawings(e: &mut Engine, drawings: &[u32]) {
    use rayon::prelude::*;
    let mut missing: Vec<u32> = drawings
        .iter()
        .copied()
        .filter(|&d| {
            d != 0 && !e.painter.has_drawing(d) && e.frames.store.drawings.contains_key(&d)
        })
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if missing.is_empty() {
        return;
    }
    let st = &e.frames.store;
    let back: Prefetched = store::pool().install(|| {
        missing
            .par_iter()
            .filter_map(|&d| Some((d, st.decode(d)?)))
            .collect()
    });
    for (d, tiles) in back {
        e.painter.put_drawing_decoded(d, tiles);
    }
}

impl Engine {
    /// A drawing's pixels (straight RGBA8, document size), wherever it is: brought back into
    /// the painter if it was put away ([`store`]). For anything reading drawings not
    /// showing (exporting, checks).
    pub fn drawing_rgba(&mut self, d: u32) -> Vec<u8> {
        load_drawings(self, &[d]);
        self.painter.drawing_rgba(d)
    }

    /// Whether a drawing has no paint, wherever it is.
    pub fn drawing_empty(&mut self, d: u32) -> bool {
        load_drawings(self, &[d]);
        self.painter.drawing_empty(d)
    }
}

/// The drawings the painter must hold now: those showing, the onion skin's, and those its
/// undo history changes (an undo on another frame changes them in place).
fn wanted(e: &Engine, s: &State) -> std::collections::HashSet<u32> {
    let mut keep: std::collections::HashSet<u32> =
        e.painter.history_drawings().into_iter().collect();
    keep.extend(e.frames.asked.chunks(2).map(|p| p[1]));
    if overlays_on(s) {
        keep.extend(onion_entries(s).chunks(3).map(|e| e[0]));
    }
    keep.extend(neighbours(e, s));
    keep
}

/// Tiles of drawings brought in ahead, at most (64 MB in the painter).
const AHEAD_TILES: usize = 2048;
/// Drawings not wanted any more are put away this long after the last frame change, or at
/// once past this many tiles held that the store has too.
const TRIM_AFTER: Duration = Duration::from_millis(30);
const HELD_TILES: usize = 2 * AHEAD_TILES;

/// Tiles the painter holds of drawings not showing that the store has too.
fn held_tiles(e: &Engine) -> usize {
    e.painter
        .kept_drawings()
        .iter()
        .map(|d| e.frames.store.tiles_of(*d))
        .sum()
}

/// The drawings of the frames around this one, nearest first (ahead only while playing):
/// brought in ahead, on other threads, so going there needn't wait. The next and previous
/// frames' always; farther ones while they fit in [`AHEAD_TILES`].
fn neighbours(e: &Engine, s: &State) -> Vec<u32> {
    let n = s.frames.max(1);
    let steps: Vec<i64> = if s.playing {
        (1..=8).collect()
    } else {
        vec![1, -1, 2, -2, 3, -3, 4, 5]
    };
    let mut v: Vec<u32> = Vec::new();
    let mut tiles = 0;
    for (i, k) in steps.into_iter().enumerate() {
        let f = (s.frame as i64 + k).rem_euclid(n as i64) as u32;
        let here: Vec<u32> = s
            .sheet
            .tracks
            .iter()
            .map(|t| t.drawing_at(f))
            .filter(|d| *d != 0 && !v.contains(d))
            .collect();
        let cost: usize = here.iter().map(|d| e.frames.store.tiles_of(*d)).sum();
        if i >= 2 && tiles + cost > AHEAD_TILES {
            break;
        }
        tiles += cost;
        v.extend(here);
    }
    v
}

/// Drawings decoded ahead arrive; more are asked for. Whether some arrived.
fn prefetch(e: &mut Engine, s: &State, more: bool) -> bool {
    let mut arrived = false;
    if let Some((_, rx)) = &e.frames.prefetch {
        match rx.try_recv() {
            Ok(done) => {
                for (d, tiles) in done {
                    // (still wanted, still as kept: not changed meanwhile)
                    if !e.painter.has_drawing(d) && e.frames.store.drawings.contains_key(&d) {
                        e.painter.put_drawing_decoded(d, tiles);
                        arrived = true;
                    }
                }
                e.frames.prefetch = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => e.frames.prefetch = None,
        }
    }
    // (playing on the GPU, the painter needn't have the drawings: they go up ahead instead)
    if e.is_stroking() || !more || (s.playing && e.frames.gpu.on) {
        e.frames.ahead_due = !more;
        return arrived;
    }
    e.frames.ahead_due = false;
    let jobs: Vec<store::Job> = neighbours(e, s)
        .into_iter()
        .filter(|d| !e.painter.has_drawing(*d))
        .filter_map(|d| e.frames.store.job(d))
        .collect();
    if !jobs.is_empty() {
        let ds = jobs.iter().map(|j| j.d).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        store::ahead_pool().spawn(move || {
            let done: Prefetched = jobs.iter().map(|j| (j.d, j.decode())).collect();
            let _ = tx.send(done);
        });
        e.frames.prefetch = Some((ds, rx));
    }
    arrived
}

/// Drawings the painter holds but nothing wants now go to the store (compressed; those
/// already kept there, unchanged, are just let go).
pub fn trim(e: &mut Engine, s: &State) {
    use rayon::prelude::*;
    if e.is_stroking() || e.painter.transforming() || e.float.is_some() {
        return;
    }
    // (changed since they were kept: the painter's is the one)
    for d in e.painter.history_drawings() {
        e.frames.store.drawings.remove(&d);
    }
    let keep = wanted(e, s);
    let mut pack = Vec::new();
    for d in e.painter.kept_drawings() {
        if keep.contains(&d) {
            continue;
        }
        if e.frames.store.drawings.contains_key(&d) {
            e.painter.forget_drawing(d);
        } else if let Some(t) = e.painter.take_drawing(d) {
            pack.push((d, t));
        }
    }
    let packed: Vec<(u32, std::sync::Arc<store::Kept>)> = store::pool().install(|| {
        pack.into_par_iter()
            .map(|(d, t)| (d, std::sync::Arc::new(store::Store::pack(t))))
            .collect()
    });
    let any = !packed.is_empty();
    e.frames.store.drawings.extend(packed);
    // past Settings' memory for frames, drawings go to disk (those wanted soon last)
    if any {
        let limit = s.settings.frame_memory_mb as usize * (1 << 20);
        let folder = s.settings.frames_folder.trim();
        let dir = if folder.is_empty() {
            crate::paths::cache_dir().join("frames")
        } else {
            std::path::PathBuf::from(folder)
        };
        let keep: Vec<u32> = keep.into_iter().collect();
        e.frames.store.spill(limit, &dir, &keep);
    }
}

/// Where playback is `n` frames after `from` in `a..=b`, and whether it stopped there.
fn play_position(from: u32, n: u64, a: u32, b: u32, mode: usize) -> (u32, bool) {
    let len = (b - a + 1) as u64;
    let off = (from.clamp(a, b) - a) as u64 + n;
    match mode {
        0 if off >= len => (b, true),
        0 => (a + off as u32, false),
        2 if len > 1 => {
            let period = 2 * (len - 1);
            let m = off % period;
            let f = if m < len { m } else { period - m };
            (a + f as u32, false)
        }
        _ => (a + (off % len) as u32, false),
    }
}

/// The frames playback goes over: the loop range, else the cut.
pub fn play_range(s: &State) -> (u32, u32) {
    let last = s.frames.saturating_sub(1);
    match s.sheet.loop_range {
        Some((a, b)) if a.min(last) <= b.min(last) => (a.min(last), b.min(last)),
        _ => (0, last),
    }
}

/// The drawings before and after the current one, for the onion skin, as the current app's
/// `onionEntries` picks them (Settings' onion: how many, how faint, which colours, the active
/// layer's or every visible layer's, keys and breakdowns only): (drawing, colour, opacity
/// 0–255) triples, farthest first, never a drawing that's showing.
pub fn onion_entries(s: &State) -> Vec<u32> {
    use crate::settings::Onion;
    let o = &s.settings.onion;
    let (before, after) = (o.before as usize, o.after as usize);
    let colours = (
        Onion::rgb(&o.before_colour, ONION_BEFORE),
        Onion::rgb(&o.after_colour, ONION_AFTER),
    );
    // the layers in the view (a stage view's: their eyes don't count, as the current app's
    // `viewLayerIds`), bottom first, static layers left out (the same drawing on every
    // frame: nothing to onion)
    let left_out = view_hidden_layers(s);
    let which: Vec<usize> = (0..s.sheet.tracks.len())
        .rev()
        .filter(|&i| {
            s.sheet.tracks[i].kind == 'C'
                && !left_out.contains(&s.sheet.tracks[i].layer)
                && (o.all_layers()
                    || i == s.active_layer
                    // (drawing together: the others' layers too, when asked for)
                    || s.together.everyones
                        && s.together.live()
                        && s.together
                            .access
                            .get(i)
                            .is_some_and(|a| a.as_ref().is_some_and(|a| !a.mine)))
        })
        .collect();
    let showing: Vec<u32> = which
        .iter()
        .filter_map(|&i| s.sheet.tracks.get(i))
        .map(|t| t.drawing_at(s.frame))
        .collect();
    let fade = |i: usize, n: usize| {
        ((o.opacity * (1.0 - 0.5 * i as f32 / n.max(1) as f32)) * 255.0).round() as u32
    };
    let keep = |c: &Cel| !o.keys_only || matches!(c.mark, Mark::Key | Mark::Breakdown);
    let mut out = Vec::new();
    let mut seen: Vec<u32> = Vec::new();
    // the light table underneath everything: the pinned frames' drawings, in blue
    for &pf in light_table(s) {
        for &li in &which {
            if let Some(t) = s.sheet.tracks.get(li) {
                let d = t.drawing_at(pf);
                if d != 0 && !showing.contains(&d) && !seen.contains(&d) {
                    seen.push(d);
                    out.extend([d, PIN_COLOUR, (o.opacity * 255.0).round() as u32]);
                }
            }
        }
    }
    // the stage light table, over the pinned frames: its layers' drawings on this frame
    for li in table_layers(s) {
        let d = s.sheet.tracks[li].drawing_at(s.frame);
        if d != 0 && !seen.contains(&d) {
            seen.push(d);
            out.extend([
                d,
                s.table_tint.unwrap_or(OWN_COLOURS),
                (s.table_opacity.clamp(0.05, 1.0) * 255.0).round() as u32,
            ]);
        }
    }
    if !s.onion {
        return out;
    }
    for &li in &which {
        let Some(t) = s.sheet.tracks.get(li) else {
            continue;
        };
        let here = t.at(s.frame).map_or(t.cels.len(), |(i, _)| i);
        let pick = |it: &mut dyn Iterator<Item = usize>, n: usize| -> Vec<u32> {
            let mut v: Vec<u32> = Vec::new();
            for i in it {
                if v.len() == n {
                    break;
                }
                // (a drawing seen again counts too, as the current app's `neighbours`)
                let c = &t.cels[i];
                if c.drawing != 0 && keep(c) {
                    v.push(c.drawing);
                }
            }
            v
        };
        let prev = pick(&mut (0..here).rev(), before);
        let next = pick(&mut (here + 1..t.cels.len()), after);
        for i in (0..prev.len().max(next.len())).rev() {
            for (d, colour, n) in [
                (prev.get(i), colours.0, before),
                (next.get(i), colours.1, after),
            ] {
                if let Some(&d) = d
                    && !showing.contains(&d)
                    && !seen.contains(&d)
                {
                    seen.push(d);
                    out.extend([d, colour, fade(i, n)]);
                }
            }
        }
    }
    out
}

/// An action about layers, drawings or frames. Returns whether it was one and the picture
/// may have changed.
pub fn apply(e: &mut Engine, s: &mut State, a: &Action) -> bool {
    ensure(e, s);
    if let Action::Other(name) = a
        && let Some(done) = cuts::apply(e, s, name)
    {
        return done;
    }
    let frame = s.frame;
    let li = s.active_layer;
    let id = s.sheet.tracks.get(li).map_or(0, |t| t.layer);
    // a layer to make active once the layers follow the painter
    let mut activate: Option<u32> = None;
    let handled = match a {
        Action::NewDrawing => {
            let d = e.painter.new_drawing();
            new_cel(s, Cel::new(d, new_hold(s), Mark::None))
        }
        Action::Play => {
            let (a0, b) = play_range(s);
            if s.strips.play_mode == 0 && s.frame >= b && s.strips.play_range == 0 {
                s.frame = a0;
            }
            s.playing = true;
            e.frames.play = None;
            true
        }
        Action::Stop => {
            s.playing = false;
            e.frames.play = None;
            true
        }
        Action::PreviousFrame => {
            s.frame = if frame == 0 { s.frames - 1 } else { frame - 1 };
            true
        }
        Action::NextFrame => {
            s.frame = if frame + 1 >= s.frames { 0 } else { frame + 1 };
            true
        }
        Action::GoToFrame(f) => {
            s.frame = (*f).min(s.frames - 1);
            true
        }
        Action::PreviousDrawing | Action::NextDrawing => {
            let Some(t) = s.sheet.tracks.get(li) else {
                return false;
            };
            let here = t.at(frame).map(|(_, a)| a).unwrap_or(t.end());
            let starts: Vec<u32> = t
                .spans()
                .into_iter()
                .filter(|(_, c)| c.drawing != 0)
                .map(|(a, _)| a)
                .collect();
            let to = if *a == Action::PreviousDrawing {
                starts.iter().rev().find(|a| **a < here).copied()
            } else {
                starts.iter().find(|a| **a > here).copied()
            };
            if let Some(f) = to {
                s.frame = f;
            }
            true
        }
        Action::NewLayer => {
            let n = e.painter.layers().len() + 1;
            let new = e.painter.add_layer(&format!("Layer {n}"));
            if new != 0 {
                activate = Some(new);
                // (a view of one stage: the new layer is in it, as the current app makes it)
                if let Some(st) = single_stage(s) {
                    s.stages.insert(new, st);
                }
            }
            true
        }
        Action::Other(name) if name == ops::FLIP || name == ops::FLIP_KEYS => {
            start_flip(e, s, name == ops::FLIP_KEYS);
            true
        }
        Action::Other(name) if name.starts_with(ops::SET_STAGE) => {
            let st = name.strip_prefix(ops::SET_STAGE).unwrap_or("");
            let Some(id) = s.sheet.tracks.get(s.active_layer).map(|t| t.layer) else {
                return false;
            };
            if ppstudio::STAGES.contains(&st) {
                s.stages.insert(id, st.to_string());
            } else {
                s.stages.remove(&id);
            }
            true
        }
        Action::Other(name) if name == ops::SORT_STAGES => {
            for (i, t) in s.sheet.tracks.iter().enumerate() {
                if s.stages.contains_key(&t.layer) {
                    continue;
                }
                let Some(l) = s.layers.get(i) else {
                    continue;
                };
                let lines = e
                    .painter
                    .layers()
                    .iter()
                    .find(|p| p.id == t.layer)
                    .is_some_and(|p| p.props.lines);
                if let Some(st) = guess_stage(&l.name, lines, l.adjust, t.kind == 'S') {
                    s.stages.insert(t.layer, st.to_string());
                }
            }
            true
        }
        Action::Other(name) if name == ops::PIN || name == ops::UNPIN || name == ops::UNPIN_ALL => {
            let here = (s.cuts.scene, s.cuts.cut);
            if s.pins_in != here {
                s.pins.clear();
                s.pins_in = here;
            }
            if name == ops::UNPIN_ALL {
                s.pins.clear();
            } else if let Some(i) = s.pins.iter().position(|&f| f == s.frame) {
                s.pins.remove(i);
            } else {
                s.pins.push(s.frame);
            }
            true
        }
        Action::Other(name)
            if name == ops::MARKER || name == ops::MARKER_OFF || name == ops::MARKER_ADD =>
        {
            toggle_marker(s, s.frame, name == ops::MARKER_ADD);
            true
        }
        Action::Other(name) if name.starts_with(ops::MARKER_GO) => {
            let Some(at) = name
                .strip_prefix(ops::MARKER_GO)
                .and_then(|x| x.parse::<i64>().ok())
            else {
                return false;
            };
            let start = cuts::cut_start(s, s.cuts.scene, s.cuts.cut);
            let f = (at - start).clamp(0, s.frames.saturating_sub(1) as i64);
            s.frame = f as u32;
            derive(s);
            true
        }
        Action::Other(name) if name.starts_with(ops::SET_NOTE) => {
            let rest = name.strip_prefix(ops::SET_NOTE).unwrap_or("");
            let mut it = rest.splitn(3, ' ');
            let (Some(col), Some(f)) = (it.next(), it.next().and_then(|x| x.parse::<u32>().ok()))
            else {
                return false;
            };
            let text = it.next().unwrap_or("").trim().to_string();
            let (si, ci) = (s.cuts.scene, s.cuts.cut);
            let scenes = s.cuts.edit();
            let Some(c) = scenes.get_mut(si).and_then(|sc| sc.cuts.get_mut(ci)) else {
                return false;
            };
            let map = if col == "dialogue" {
                &mut c.dialogue
            } else {
                &mut c.action
            };
            if text.is_empty() {
                map.remove(&f);
            } else {
                map.insert(f, text);
            }
            true
        }
        Action::Other(name) if name == ops::FLIP_END => {
            if let Some(f) = e.frames.flip.take() {
                s.frame = f.origin;
                derive(s);
            }
            true
        }
        Action::Other(name) => match other(e, s, name, id) {
            Some(new) => {
                activate = new;
                true
            }
            None => false,
        },
        _ => false,
    };
    if !handled {
        return false;
    }
    sync(e, s);
    if let Some(new) = activate
        && let Some(i) = s.sheet.tracks.iter().position(|t| t.layer == new)
    {
        s.active_layer = i;
        e.painter.set_active_layer(new);
        derive(s);
    }
    show(e, s);
    true
}

/// The stages, in order, with their names (the current app's `STAGE_LABELS`).
pub const STAGE_NAMES: [(&str, &str); 8] = [
    ("board", "Storyboard"),
    ("rough", "Rough"),
    ("tiedown", "Tie-down"),
    ("clean", "Clean-up"),
    ("tone", "Tone lines"),
    ("flats", "Colour"),
    ("shade", "Shading"),
    ("comp", "Compositing"),
];

/// The stage views (the current app's `VIEW_PRESETS`): id, name, the stages shown (None:
/// every layer). Tone lines show while colouring and shading, never in the final picture.
pub const VIEW_PRESETS: [(&str, &str, Option<&[&str]>); 8] = [
    ("all", "All", None),
    ("board", "Storyboard", Some(&["board"])),
    ("rough", "Rough", Some(&["rough"])),
    ("tiedown", "Tie-down", Some(&["tiedown"])),
    ("clean", "Clean-up", Some(&["clean"])),
    ("colour", "Colour", Some(&["clean", "tone", "flats"])),
    (
        "shading",
        "Shading",
        Some(&["clean", "tone", "flats", "shade"]),
    ),
    ("final", "Final", Some(&["clean", "flats", "shade", "comp"])),
];

/// The stages the view shows (None: every layer).
pub fn view_stages(s: &State) -> Option<Vec<String>> {
    if s.stage_view == "custom" {
        return Some(
            ppstudio::STAGES
                .iter()
                .filter(|st| s.view_custom.iter().any(|c| c == *st))
                .map(|st| st.to_string())
                .collect(),
        );
    }
    VIEW_PRESETS
        .iter()
        .find(|(id, ..)| *id == s.stage_view)
        .and_then(|(_, _, st)| *st)
        .map(|st| st.iter().map(|x| x.to_string()).collect())
}

/// The view's name ("Custom" for picked stages).
pub fn view_name(s: &State) -> &'static str {
    if s.stage_view == "custom" {
        return "Custom";
    }
    VIEW_PRESETS
        .iter()
        .find(|(id, ..)| *id == s.stage_view)
        .map_or("All", |(_, n, _)| n)
}

/// The one stage the view shows (a new layer goes in it), if it shows one.
pub fn single_stage(s: &State) -> Option<String> {
    view_stages(s)
        .filter(|v| v.len() == 1)
        .map(|mut v| v.remove(0))
}

/// The layers the view leaves out (the painter's ids), as the current app's
/// `layersInView`: a layer with no stage always shows; a shown layer clipped to one left out
/// brings that one in (or what's clipped to it wouldn't show).
pub fn view_hidden_layers(s: &State) -> Vec<u32> {
    match view_stages(s) {
        Some(want) => hidden_by_stages(s, &want),
        None => Vec::new(),
    }
}

/// The layers a view of these stages leaves out (as [`view_hidden_layers`]).
pub fn hidden_by_stages(s: &State, want: &[String]) -> Vec<u32> {
    let ids: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
    // (top first: a layer's clip base is the nearest unclipped layer under it, after it)
    let mut show: Vec<bool> = ids
        .iter()
        .map(|id| s.stages.get(id).is_none_or(|st| want.contains(st)))
        .collect();
    for i in 0..ids.len() {
        if !show[i] || !s.layers.get(i).is_some_and(|l| l.clip) {
            continue;
        }
        let mut b = i + 1;
        while b < ids.len() && s.layers.get(b).is_some_and(|l| l.clip) {
            b += 1;
        }
        if b < ids.len() {
            show[b] = true;
        }
    }
    ids.iter()
        .zip(&show)
        .filter(|(id, on)| !**on && **id != 0)
        .map(|(id, _)| *id)
        .collect()
}

/// The stages drawn over the one before, in order.
const TRACED: [&str; 3] = ["rough", "tiedown", "clean"];

/// The stages a layer traced over one in `stage` can go in: those after it (none counts as
/// a rough; a storyboard's: all of them), as the current app's `traceStages`.
pub fn trace_stages(stage: Option<&str>) -> Vec<&'static str> {
    let at = |x: &str| ppstudio::STAGES.iter().position(|s| *s == x).unwrap_or(0);
    let from = at(stage.unwrap_or("rough"));
    TRACED.into_iter().filter(|s| at(s) > from).collect()
}

/// A traced layer's name, as the current app's `traceName`: "Rough (Bob)" → "Clean-up
/// (Bob)", "Bob" → "Clean-up (Bob)", "Rough" → "Clean-up".
pub fn trace_name(name: &str, stage: &str) -> String {
    let label = STAGE_NAMES
        .iter()
        .find(|(k, _)| *k == stage)
        .map_or(stage, |(_, n)| n);
    // (the current app's STAGE_WORD: one of these, whole)
    let word = |w: &str| {
        const WORDS: [&str; 22] = [
            "storyboard",
            "storyboards",
            "story board",
            "story boards",
            "board",
            "boards",
            "rough",
            "roughs",
            "sketch",
            "sketches",
            "tiedown",
            "tiedowns",
            "tie down",
            "tie downs",
            "tie-down",
            "tie-downs",
            "clean",
            "line",
            "lines",
            "ink",
            "inks",
            "cleanup",
        ];
        let w = w.trim_end().to_ascii_lowercase();
        WORDS.contains(&w.as_str()) || ["clean up", "clean-up", "clean- up"].contains(&w.as_str())
    };
    let n = name.trim();
    if let Some(open) = n.find('(')
        && n.ends_with(')')
        && open + 1 < n.len() - 1
    {
        let (head, inner) = (&n[..open], &n[open + 1..n.len() - 1]);
        if word(head) {
            return format!("{label} ({inner})");
        }
    }
    if n.is_empty() || word(n) {
        return label.to_string();
    }
    format!("{label} ({n})")
}

/// A layer to trace the active one on: in the next stage, just above it, its drawings new
/// and empty, timed as the active layer's in every cut. Its id, or None.
fn trace_layer(e: &mut Engine, s: &mut State, id: u32, stage: &str) -> Option<u32> {
    let li = s.active_layer;
    let src = s.sheet.tracks.get(li)?.clone();
    let stage = *trace_stages_of(s, li).iter().find(|x| **x == stage)?;
    let name = trace_name(&s.layers.get(li)?.name, stage);
    let new = e.painter.add_layer(&name);
    if new == 0 {
        return None;
    }
    // one new drawing for each of the source's (the same one where it's exposed again)
    let mut made: HashMap<u32, u32> = HashMap::new();
    let mut follow = |e: &mut Engine, cels: &[Cel]| -> Vec<Cel> {
        cels.iter()
            .map(|c| {
                let mut c = *c;
                if c.drawing != 0 {
                    c.drawing = *made
                        .entry(c.drawing)
                        .or_insert_with(|| e.painter.new_drawing());
                }
                c
            })
            .collect()
    };
    let mut nt = src.clone();
    nt.cels = follow(e, &src.cels);
    nt.layer = new;
    // every other cut where the source has cels
    let here = (s.cuts.scene, s.cuts.cut);
    let mut others = Vec::new();
    for (si, sc) in s.cuts.scenes.iter().enumerate() {
        for (ci, c) in sc.cuts.iter().enumerate() {
            if (si, ci) != here
                && let Some(cels) = c.tracks.get(&id)
            {
                others.push((si, ci, cels.clone()));
            }
        }
    }
    let mut put = Vec::new();
    for (si, ci, cels) in others {
        put.push((si, ci, follow(e, &cels)));
    }
    if !put.is_empty() {
        let scenes = s.cuts.edit();
        for (si, ci, cels) in put {
            if let Some(c) = scenes.get_mut(si).and_then(|sc| sc.cuts.get_mut(ci)) {
                c.tracks.insert(new, cels);
            }
        }
    }
    e.frames.graveyard.insert(new, nt);
    s.stages.insert(new, stage.to_string());
    // a view that would leave it out: the new layer's stage's view instead (the current
    // app's `oneStageView`), so it isn't drawn on unseen
    if view_stages(s).is_some_and(|w| !w.iter().any(|x| x == stage)) {
        if VIEW_PRESETS.iter().any(|(id, ..)| *id == stage) {
            s.stage_view = stage.to_string();
        } else {
            s.stage_view = "custom".into();
            s.view_custom = vec![stage.to_string()];
        }
    }
    Some(new)
}

/// The stages a layer to trace layer `i` on can go in: after its stage, or the one its
/// name suggests (the current app's `traceStagesOf`); none for an adjustment layer.
pub fn trace_stages_of(s: &State, i: usize) -> Vec<&'static str> {
    let (Some(l), Some(t)) = (s.layers.get(i), s.sheet.tracks.get(i)) else {
        return Vec::new();
    };
    if l.adjust {
        return Vec::new();
    }
    let st = s
        .stages
        .get(&t.layer)
        .map(String::as_str)
        .or_else(|| guess_stage(&l.name, l.lines, l.adjust, t.kind == 'S'));
    trace_stages(st)
}

/// The layer menu's item for a stage traced into ("New Tie-down layer from this").
pub fn trace_item(stage: &str) -> String {
    let n = STAGE_NAMES
        .iter()
        .find(|(k, _)| *k == stage)
        .map_or(stage, |(_, n)| n);
    format!("New {n} layer from this")
}

/// A stage for a layer from its name and kind (the current app's `guessStage`: name
/// patterns in order — a "Shadow (Lines)" layer is shading —, then a vector layer: clean-up,
/// an adjustment or static layer: compositing). None: no good guess.
pub fn guess_stage(name: &str, lines: bool, adjust: bool, is_static: bool) -> Option<&'static str> {
    // each of the current app's patterns spelled out (they're finite), tried as its regexes
    // are: anywhere in the name, between word boundaries as JavaScript's `\b` has them
    let rules: [(&str, &[&str]); 8] = [
        (
            "board",
            &[
                "board",
                "boards",
                "story board",
                "story boards",
                "storyboard",
                "storyboards",
            ],
        ),
        (
            "rough",
            &[
                "rough", "roughs", "sketch", "sketches", "guide", "guides", "picture", "pictures",
            ],
        ),
        (
            "tiedown",
            &[
                "tie",
                "tie down",
                "tie downs",
                "tie-down",
                "tie-downs",
                "tiedown",
                "tiedowns",
            ],
        ),
        (
            "tone",
            &["tone line", "tone lines", "toneline", "tonelines"],
        ),
        (
            "shade",
            &[
                "shadow",
                "shadows",
                "shade",
                "shades",
                "shading",
                "highlight",
                "highlights",
                "rim",
                "tone",
                "tones",
            ],
        ),
        (
            "flats",
            &["color", "colors", "colour", "colours", "flat", "flats"],
        ),
        (
            "comp",
            &["bg", "background", "backgrounds", "comp", "compositing"],
        ),
        (
            "clean",
            &[
                "line",
                "lines",
                "line art",
                "lineart",
                "ink",
                "inks",
                "inking",
                "clean",
                "cleanup",
                "clean up",
                "clean-up",
                "clean- up",
            ],
        ),
    ];
    let name: Vec<char> = name.chars().collect();
    if let Some((st, _)) = rules
        .iter()
        .find(|(_, words)| words.iter().any(|w| has_word(&name, w)))
    {
        return Some(st);
    }
    if lines {
        return Some("clean");
    }
    if adjust || is_static {
        return Some("comp");
    }
    None
}

/// Whether `word` is in `name` between word boundaries, as JavaScript's case-insensitive
/// `\b…\b` finds it (a word character: an ASCII letter or digit, or `_`). A pattern ending
/// in a space or a dash (`tie[ -]?`) needs no boundary after it.
fn has_word(name: &[char], word: &str) -> bool {
    let w: Vec<char> = word.chars().collect();
    let wordy = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (0..name.len()).any(|i| {
        i + w.len() <= name.len()
            && (i == 0 || !wordy(name[i - 1]))
            && name[i..i + w.len()]
                .iter()
                .zip(&w)
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
            && (i + w.len() == name.len() || !wordy(name[i + w.len()]))
    })
}

/// A sync marker on `frame` of this cut (placed by scene frame, as the current app's
/// `toggleMarker`): put there, or taken off if one is (never taken off when `add_only`).
/// Returns whether one is there now.
pub fn toggle_marker(s: &mut State, frame: u32, add_only: bool) -> bool {
    let at = cuts::cut_start(s, s.cuts.scene, s.cuts.cut) + frame as i64;
    let Ok(at) = u32::try_from(at) else {
        return false;
    };
    let si = s.cuts.scene;
    let has = s.cuts.open_scene().markers.iter().any(|m| m.frame == at);
    if has && add_only {
        return true;
    }
    let scenes = s.cuts.edit();
    let Some(sc) = scenes.get_mut(si) else {
        return false;
    };
    if has {
        sc.markers.retain(|m| m.frame != at);
        false
    } else {
        sc.markers.push(ppstudio::Marker {
            frame: at,
            label: String::new(),
            strength: None,
        });
        sc.markers.sort_by_key(|m| m.frame);
        true
    }
}

/// This cut's markers' strengths (a found beat's; none: placed by hand), in the order of
/// [`cut_markers`].
pub fn cut_marker_strengths(s: &State) -> Vec<Option<f32>> {
    let start = cuts::cut_start(s, s.cuts.scene, s.cuts.cut);
    s.cuts
        .open_scene()
        .markers
        .iter()
        .filter(|m| {
            let f = m.frame as i64 - start;
            f >= 0 && f < s.frames as i64
        })
        .map(|m| m.strength)
        .collect()
}

/// This cut's markers: (frame in the cut, label), in order.
pub fn cut_markers(s: &State) -> Vec<(u32, String)> {
    let start = cuts::cut_start(s, s.cuts.scene, s.cuts.cut);
    s.cuts
        .open_scene()
        .markers
        .iter()
        .filter_map(|m| {
            let f = m.frame as i64 - start;
            (f >= 0 && f < s.frames as i64).then(|| (f as u32, m.label.clone()))
        })
        .collect()
}

/// Starts flipping (not while playing): the drawings around this frame on the active layer,
/// two changes before and after it; or the cut's keys and breakdowns on the visible layers.
fn start_flip(e: &mut Engine, s: &mut State, keys: bool) {
    if e.frames.flip.is_some() || s.playing {
        return;
    }
    let starts_of = |t: &Track, want: &dyn Fn(&Cel) -> bool| -> Vec<u32> {
        t.spans()
            .into_iter()
            .filter(|(_, c)| c.drawing != 0 && want(c))
            .map(|(a, _)| a)
            .collect()
    };
    let mut frames: Vec<u32> = if keys {
        let mut all: Vec<u32> = s
            .sheet
            .tracks
            .iter()
            .zip(&s.layers)
            .filter(|(t, l)| t.kind == 'C' && l.visible)
            .flat_map(|(t, _)| {
                starts_of(t, &|c: &Cel| matches!(c.mark, Mark::Key | Mark::Breakdown))
            })
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    } else {
        let starts = s
            .sheet
            .tracks
            .get(s.active_layer)
            .filter(|t| t.kind == 'C')
            .map(|t| starts_of(t, &|_: &Cel| true))
            .unwrap_or_default();
        // the drawings around this frame: two changes before and after it (the current app's
        // `rollFrames`)
        let here = starts.iter().rposition(|&a| a <= s.frame);
        match here {
            None => starts.into_iter().take(3).collect(),
            Some(h) => starts[h.saturating_sub(2)..(h + 3).min(starts.len())].to_vec(),
        }
    };
    frames.retain(|&f| f < s.frames.max(1));
    if frames.len() < 2 {
        s.project.note = if keys {
            "Mark keys or breakdowns first (Shift+K) to flip through them.".into()
        } else {
            "Nothing to flip: draw a drawing or two more.".into()
        };
        return;
    }
    let first = frames[0];
    e.frames.flip = Some(Flip {
        origin: s.frame,
        frames,
        step: 1,
        next: Instant::now() + Duration::from_millis(1000 / FLIP_FPS),
    });
    s.frame = first;
    derive(s);
}

/// How long a new drawing is held, as the web app's New drawing has it: as long as the
/// drawing it follows; past the layer's end, one frame (on a blank, the blank's rest).
fn new_hold(s: &State) -> u32 {
    let Some(t) = s.sheet.tracks.get(s.active_layer) else {
        return 1;
    };
    match t.at(s.frame) {
        Some((i, start)) if t.cels[i].drawing == 0 => t.cels[i].hold - (s.frame - start),
        // (Settings: as long as the drawing it follows, else one frame)
        Some((i, _)) if s.settings.new_follows_hold => t.cels[i].hold,
        _ => 1,
    }
}

/// A cel on the active layer after the exposure on the current frame; the current frame
/// goes to it. (A static layer's one drawing is replaced.)
fn new_cel(s: &mut State, cel: Cel) -> bool {
    let li = s.active_layer;
    let Some(t) = s.sheet.tracks.get_mut(li) else {
        return false;
    };
    if t.kind == 'S' {
        t.set_static_drawing(cel.drawing);
        return true;
    }
    s.frame = t.insert_after(s.frame, cel);
    derive(s);
    true
}

/// Every drawing layer `id`'s track shows (to have them at hand before a merge).
fn drawings_of(s: &State, id: u32) -> Vec<u32> {
    s.sheet
        .tracks
        .iter()
        .find(|t| t.layer == id)
        .map(|t| t.drawings())
        .unwrap_or_default()
}

/// The named actions. None: not one of them; Some(layer): done, and that layer is to be
/// made active (if any).
/// The frame tools that work on the picked frames, layer by layer: with frames boxed on
/// several layers (the timeline's box, 12-21), each of them gets it.
const ON_EACH_BOXED: &[&str] = &[
    ops::REVERSE,
    ops::DUPLICATE_FRAMES,
    ops::CYCLE[0],
    ops::CYCLE[1],
    ops::CYCLE[2],
    ops::CYCLE_BACK,
];

fn other(e: &mut Engine, s: &mut State, name: &str, id: u32) -> Option<Option<u32>> {
    if s.strips.boxed.len() > 1 && ON_EACH_BOXED.contains(&name) {
        let boxed = std::mem::take(&mut s.strips.boxed);
        let active = s.active_layer;
        let mut out = Some(None);
        for &(li, r) in &boxed {
            let Some(lid) = s.sheet.tracks.get(li).map(|t| t.layer) else {
                continue;
            };
            s.active_layer = li;
            s.strips.range = Some((li, r));
            out = other(e, s, name, lid).or(out);
        }
        s.active_layer = active;
        s.strips.range = boxed.first().copied();
        s.strips.boxed = boxed;
        return out;
    }
    if let Some(st) = name.strip_prefix(ops::TRACE) {
        return Some(trace_layer(e, s, id, st));
    }
    let ids_of = |list: &str| -> Vec<u32> {
        list.split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect()
    };
    if let Some(list) = name.strip_prefix(ops::MERGE_LAYERS) {
        let ids = ids_of(list);
        for &l in &ids {
            load_drawings(e, &drawings_of(s, l));
        }
        let into = e.painter.merge_layers(&ids);
        if into == 0 {
            return Some(None);
        }
        let d = e.painter.layer_drawing(into);
        if d != 0 {
            e.frames.mark(d);
        }
        derive(s);
        return Some(Some(into));
    }
    if let Some(list) = name.strip_prefix(ops::GROUP_LAYERS) {
        e.painter.group_layers(&ids_of(list));
        derive(s);
        return Some(None);
    }
    if let Some(list) = name.strip_prefix(ops::DUPLICATE_LAYERS) {
        // each as Duplicate layer does it (its own copy of every drawing), one step
        let m = e.painter.begin_batch();
        for id in ids_of(list) {
            let Some(i) = s.sheet.tracks.iter().position(|t| t.layer == id) else {
                continue;
            };
            let was = s.active_layer;
            s.active_layer = i;
            other(e, s, ops::DUPLICATE_LAYER, id);
            s.active_layer = was;
        }
        e.painter.end_batch(m);
        derive(s);
        return Some(None);
    }
    if name == ops::FLATTEN {
        let all: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
        for l in all {
            load_drawings(e, &drawings_of(s, l));
        }
        let one = e.painter.flatten();
        let d = e.painter.layer_drawing(one);
        if d != 0 {
            e.frames.mark(d);
        }
        derive(s);
        return Some((one != 0).then_some(one));
    }
    if name == ops::COMBINE_DOWN {
        let li = s.active_layer;
        let (Some(a), Some(b)) = (
            s.sheet.tracks.get(li).map(|t| t.layer),
            s.sheet.tracks.get(li + 1).map(|t| t.layer),
        ) else {
            return Some(None);
        };
        e.painter.group_layers(&[a, b]);
        derive(s);
        return Some(None);
    }
    if let Some(rest) = name.strip_prefix(ops::GROUP_BLEND) {
        let (gid, mode) = rest.split_once(' ').unwrap_or((rest, "pass"));
        if let Ok(gid) = gid.parse::<u32>() {
            e.painter.set_group_blend(gid, brush::Blend::parse(mode));
        }
        derive(s);
        return Some(None);
    }
    if let Some(ids) = name.strip_prefix(ops::DELETE_LAYERS) {
        let ids: Vec<u32> = ids
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        // (one layer always stays)
        let keep = s.sheet.tracks.len().saturating_sub(1);
        for &l in ids.iter().take(keep) {
            e.painter.delete_layer(l);
        }
        derive(s);
        return Some(None);
    }
    let frame = s.frame;
    let li = s.active_layer;
    let hold = s.strips.picked[3] as u32 + 1;
    let cut = s.frames;
    // the frames the tools work on: those picked on this layer, else the cel under the
    // playhead
    let picked = s
        .strips
        .range
        .filter(|(l, _)| *l == li)
        .map(|(_, r)| r.clean());
    let t = s.sheet.tracks.get_mut(li)?;
    let at = t.at(frame);
    let range = picked.or_else(|| t.exposure_range(frame));
    let cur = t.drawing_at(frame);
    let mark = |t: &mut Track, m| {
        t.set_mark(frame, m);
    };
    match name {
        ops::DUPLICATE_DRAWING => {
            let (d, m) = if cur != 0 {
                let m = at.map_or(Mark::None, |(i, _)| t.cels[i].mark);
                (e.painter.copy_drawing(cur), m)
            } else {
                (e.painter.new_drawing(), Mark::None)
            };
            e.frames.mark(d);
            if let Some(st) = s.sheet.status.get(&cur).copied() {
                s.sheet.status.insert(d, st);
            }
            new_cel(s, Cel::new(d, new_hold(s), m));
        }
        ops::INSERT_KEY | ops::INSERT_BLANK_KEY if t.kind != 'S' => {
            let blank = name == ops::INSERT_BLANK_KEY;
            let mut made = Vec::new();
            s.frame = t.insert_key(frame, |d| {
                let n = if blank || d == 0 {
                    e.painter.new_drawing()
                } else {
                    e.painter.copy_drawing(d)
                };
                made.push(n);
                n
            });
            for d in made {
                e.frames.mark(d);
            }
        }
        ops::EXTEND_FRAME if t.kind != 'S' => t.extend_frame(frame),
        ops::CLEAR_KEY => {
            // (no key here: nothing done, no step)
            if !t.clear_key(frame) {
                return Some(None);
            }
        }
        ops::BLANK_FRAME => {
            if t.kind != 'S' {
                s.frame = t.insert_after(frame, Cel::new(0, hold, Mark::None));
            }
        }
        n if ops::HOLD.contains(&n) => {
            let h = ops::HOLD.iter().position(|x| *x == n).unwrap_or(0) as u32 + 1;
            t.set_hold(frame, h);
        }
        ops::KEY => mark(t, Mark::Key),
        ops::BREAKDOWN => mark(t, Mark::Breakdown),
        ops::IN_BETWEEN => mark(t, Mark::InBetween),
        ops::CLEAR_MARK => mark(t, Mark::None),
        ops::INSERT_FRAME | ops::HOLD_LONGER => t.insert_frame(frame),
        ops::REMOVE_FRAME | ops::HOLD_SHORTER => {
            t.remove_frame(frame);
        }
        ops::EXTEND_HOLD => {
            t.extend_hold(frame, cut);
        }
        // the picked frames, else the whole layer (as before)
        ops::REVERSE => match picked {
            Some(r) => t.reverse_frames(r),
            None => t.reverse(),
        },
        ops::REMOVE_DRAWING => {
            if let Some((i, _)) = at {
                t.cels.remove(i);
            }
        }
        n if n.starts_with(ops::DELETE_DRAWING) => {
            let d: u32 = n.strip_prefix(ops::DELETE_DRAWING)?.trim().parse().ok()?;
            if t.kind == 'S' || d == 0 {
                return Some(None);
            }
            t.cels.retain(|c| c.drawing != d);
            // (the playhead stays unless the cut got shorter than where it was)
            let end = s
                .sheet
                .tracks
                .iter()
                .map(|t| t.cels.iter().map(|c| c.hold).sum::<u32>())
                .max()
                .unwrap_or(1);
            s.frame = s.frame.min(end.saturating_sub(1));
        }
        ops::COPY_FRAMES => {
            let r = range?;
            e.frames.clipboard = Some((id, t.copy_frames(r)));
        }
        ops::PASTE_FRAMES => {
            // in before the playhead's frame, as the current app pastes (the same drawings)
            let (from, mut clip) = e.frames.clipboard.clone()?;
            let ds: Vec<u32> = clip.iter().map(|c| c.0).collect();
            load_drawings(e, &ds);
            if from != id {
                // a drawing shows on one layer only: another layer gets copies (each once)
                let mut made = HashMap::new();
                for c in &mut clip {
                    if c.0 != 0 {
                        c.0 = *made.entry(c.0).or_insert_with(|| {
                            let d = e.painter.copy_drawing(c.0);
                            e.frames.mark(d);
                            d
                        });
                    }
                }
            }
            let t = s.sheet.tracks.get_mut(li)?;
            if t.kind == 'S' {
                return Some(None);
            }
            t.paste_frames(frame, &clip);
            s.strips.range = Some((
                li,
                FrameRange {
                    from: frame,
                    to: frame + clip.len() as u32 - 1,
                },
            ));
        }
        ops::DUPLICATE_FRAMES => {
            let r = range?;
            if t.kind == 'S' {
                return Some(None);
            }
            let ds: Vec<u32> = t.copy_frames(r).iter().map(|c| c.0).collect();
            load_drawings(e, &ds);
            let t = s.sheet.tracks.get_mut(li)?;
            let mut made = Vec::new();
            let at = t.duplicate_frames(r, |d| {
                let n = e.painter.copy_drawing(d);
                if n != 0 {
                    made.push((d, n));
                }
                n
            });
            for (d, n) in made {
                e.frames.mark(n);
                if let Some(st) = s.sheet.status.get(&d).copied() {
                    s.sheet.status.insert(n, st);
                }
            }
            let len = r.len();
            s.strips.range = Some((
                li,
                FrameRange {
                    from: at,
                    to: at + len - 1,
                },
            ));
            s.frame = at;
        }
        n if n.starts_with(ops::SET_KEY) => {
            let rest = n.strip_prefix(ops::SET_KEY)?;
            let mut it = rest.split(' ');
            let f: u32 = it.next()?.parse().ok()?;
            let what = it.next()?;
            let numbers = t.drawing_numbers();
            let drawing = if what.eq_ignore_ascii_case("x") {
                0
            } else {
                let n: usize = what.parse().ok()?;
                match numbers.iter().find(|(_, k)| **k == n) {
                    Some((d, _)) => *d,
                    // the next number: a new, empty drawing
                    None if n == numbers.len() + 1 => {
                        let d = e.painter.new_drawing();
                        if d == 0 {
                            return Some(None);
                        }
                        e.frames.mark(d);
                        d
                    }
                    None => return Some(None),
                }
            };
            let t = s.sheet.tracks.get_mut(li)?;
            if t.kind == 'S' {
                if drawing != 0 {
                    t.set_static_drawing(drawing);
                }
            } else {
                t.set_key(f, drawing);
            }
            s.frame = f;
        }
        n if n.starts_with(ops::SET_HOLDS) => {
            if t.kind == 'S' {
                return Some(None);
            }
            for pair in n[ops::SET_HOLDS.len()..].split_whitespace() {
                let (i, h) = pair.split_once(':')?;
                let (i, h): (usize, u32) = (i.parse().ok()?, h.parse().ok()?);
                if let Some(c) = t.cels.get_mut(i) {
                    c.hold = h.clamp(1, Track::HOLD_MAX);
                }
            }
        }
        n if n.starts_with(ops::MOVE_CELS_BY) => {
            let mut it = n[ops::MOVE_CELS_BY.len()..].split_whitespace();
            let by = it.next()?.parse::<i64>().ok()?;
            let picked: Vec<usize> = it.filter_map(|x| x.parse::<usize>().ok()).collect();
            if t.kind == 'S' || picked.is_empty() {
                return Some(None);
            }
            let now = t.move_cels_by(&picked, by);
            if let Some(&first) = now.first() {
                s.frame = t.start_of(first);
            }
        }
        n if n.starts_with(ops::MOVE_CELS) => {
            let mut it = n[ops::MOVE_CELS.len()..]
                .split_whitespace()
                .filter_map(|x| x.parse::<usize>().ok());
            let to = it.next()?;
            let picked: Vec<usize> = it.collect();
            if t.kind == 'S' || picked.is_empty() {
                return Some(None);
            }
            let now = t.move_cels(&picked, to);
            if let Some(&first) = now.first() {
                s.frame = t.start_of(first);
            }
        }
        n if n.starts_with(ops::SET_HOLD) || n.starts_with(ops::MOVE_CEL) => {
            let set = n.starts_with(ops::SET_HOLD);
            let rest = n.strip_prefix(if set { ops::SET_HOLD } else { ops::MOVE_CEL })?;
            let mut it = rest.split(' ').filter_map(|x| x.parse::<usize>().ok());
            let (i, v) = (it.next()?, it.next()?);
            if t.kind == 'S' || i >= t.cels.len() {
                return Some(None);
            }
            if set {
                t.cels[i].hold = (v as u32).clamp(1, Track::HOLD_MAX);
            } else {
                t.move_cel(i, v);
                s.frame = t.start_of(v.min(t.cels.len().saturating_sub(1)));
            }
        }
        n if ops::CYCLE.contains(&n) || n == ops::CYCLE_BACK => {
            let r = range?;
            if t.kind == 'S' {
                return Some(None);
            }
            let times = ops::CYCLE
                .iter()
                .position(|x| *x == n)
                .map_or(1, |i| i as u32 + 1);
            t.cycle_frames(r, times, n == ops::CYCLE_BACK);
        }
        ops::BOIL => {
            let (i, _) = at?;
            let c = t.cels[i];
            if c.drawing == 0 || c.hold < 2 {
                return Some(None);
            }
            let boils: Vec<u32> = (1..=2)
                .map(|seed| e.painter.boil_drawing(c.drawing, 2.0, seed))
                .collect();
            if boils.contains(&0) {
                return Some(None);
            }
            for b in &boils {
                e.frames.mark(*b);
            }
            // on twos, the drawing and its boils taking turns
            let cycle = [c.drawing, boils[0], boils[1]];
            let mut left = c.hold;
            let mut put = Vec::new();
            let mut k = 0;
            while left > 0 {
                let h = left.min(2);
                let m = if k == 0 { c.mark } else { Mark::None };
                put.push(Cel::new(cycle[k % 3], h, m));
                left -= h;
                k += 1;
            }
            t.cels.splice(i..=i, put);
        }
        n if ops::ALL_ON.contains(&n) => {
            let k = ops::ALL_ON.iter().position(|x| *x == n).unwrap_or(0) as u32 + 1;
            if t.kind != 'S' {
                t.retime(k);
            }
        }
        ops::DELETE_LAYER => {
            e.painter.delete_layer(id);
        }
        ops::DUPLICATE_LAYER => {
            let ds = t.drawings();
            load_drawings(e, &ds);
            let t = s.sheet.tracks.get_mut(li)?;
            let copy = e.painter.duplicate_layer(id);
            if copy == 0 {
                return Some(None);
            }
            // its own copy of every drawing
            let mut map: HashMap<u32, u32> = HashMap::new();
            let mut nt = t.clone();
            for c in &mut nt.cels {
                if c.drawing != 0 {
                    let d = *map
                        .entry(c.drawing)
                        .or_insert_with(|| e.painter.copy_drawing(c.drawing));
                    c.drawing = d;
                }
            }
            nt.layer = copy;
            for (from, to) in &map {
                e.frames.mark(*to);
                if let Some(st) = s.sheet.status.get(from).copied() {
                    s.sheet.status.insert(*to, st);
                }
            }
            e.frames.graveyard.insert(copy, nt);
            return Some(Some(copy));
        }
        ops::LAYER_UP | ops::LAYER_DOWN => {
            // (as the current app: it takes the group of the layer it passes)
            let layers = e.painter.layers();
            let at = layers.iter().position(|l| l.id == id)?;
            let to = if name == ops::LAYER_UP {
                at + 1
            } else {
                at.checked_sub(1)?
            };
            let passed = layers.get(to)?.group();
            e.painter.move_layer_to(id, to, passed);
        }
        ops::MERGE_DOWN => {
            // (the drawing below changes: its thumbnail and GPU copy are made again)
            let at = e.painter.layers().iter().position(|l| l.id == id)?;
            let below = e.painter.layers().get(at.checked_sub(1)?)?.id;
            let d = e.painter.layer_drawing(below);
            if e.painter.merge_down(id) {
                let d = if d != 0 {
                    d
                } else {
                    e.painter.layer_drawing(below)
                };
                if d != 0 {
                    e.frames.mark(d);
                }
                return Some(Some(below));
            }
        }
        ops::ADD_MASK => {
            // (as the current app: the brush goes to the new mask)
            if e.painter.add_mask(id) {
                e.painter.set_mask_editing(id, true);
            }
        }
        ops::EDIT_MASK => {
            let on = !(e.painter.is_editing_mask() && e.painter.active_layer() == id);
            e.painter.set_mask_editing(id, on);
        }
        ops::APPLY_MASK => {
            let d = e.painter.layer_drawing(id);
            if e.painter.apply_mask(id) && d != 0 {
                e.frames.mark(d);
            }
        }
        ops::DELETE_MASK => {
            e.painter.delete_mask(id);
        }
        ops::NEW_GROUP => {
            e.painter.add_group(id);
        }
        ops::LEAVE_GROUP => {
            // it lands just above the group
            let layers = e.painter.layers();
            let at = layers.iter().position(|l| l.id == id)?;
            let g = layers[at].group();
            if g == 0 {
                return Some(None);
            }
            let mut top = at;
            while layers.get(top + 1).is_some_and(|l| l.group() == g) {
                top += 1;
            }
            e.painter.move_layer_to(id, top, 0);
        }
        n if n.starts_with(ops::MOVE_LAYER_TO) => {
            let v: Vec<u32> = n[ops::MOVE_LAYER_TO.len()..]
                .split(' ')
                .filter_map(|x| x.parse().ok())
                .collect();
            let [layer, to, group] = v[..] else {
                return Some(None);
            };
            e.painter.move_layer_to(layer, to as usize, group);
        }
        n if [
            ops::UNGROUP,
            ops::MERGE_GROUP,
            ops::DELETE_GROUP,
            ops::GROUP_UP,
            ops::GROUP_DOWN,
        ]
        .iter()
        .any(|op| n.starts_with(op)) =>
        {
            let (op, gid) = [
                ops::UNGROUP,
                ops::MERGE_GROUP,
                ops::DELETE_GROUP,
                ops::GROUP_UP,
                ops::GROUP_DOWN,
            ]
            .iter()
            .find_map(|op| Some((*op, n.strip_prefix(op)?.parse::<u32>().ok()?)))?;
            match op {
                ops::UNGROUP => {
                    e.painter.ungroup(gid);
                }
                ops::MERGE_GROUP => {
                    let into = e.painter.merge_group(gid);
                    if into != 0 {
                        let d = e.painter.layer_drawing(into);
                        if d != 0 {
                            e.frames.mark(d);
                        }
                        return Some(Some(into));
                    }
                }
                ops::DELETE_GROUP => {
                    e.painter.delete_group(gid);
                }
                _ => {
                    e.painter.move_group(gid, op == ops::GROUP_UP);
                }
            }
        }
        ops::LOOP_FROM => {
            let b = s.sheet.loop_range.map_or(cut - 1, |r| r.1).max(frame);
            s.sheet.loop_range = Some((frame, b));
        }
        ops::LOOP_TO => {
            let a = s.sheet.loop_range.map_or(0, |r| r.0).min(frame);
            s.sheet.loop_range = Some((a, frame));
        }
        ops::CLEAR_LOOP => s.sheet.loop_range = None,
        n if n.starts_with(ops::SET_LOOP) => {
            let mut it = n[ops::SET_LOOP.len()..].split_whitespace();
            let a: u32 = it.next()?.parse().ok()?;
            let b: u32 = it.next()?.parse().ok()?;
            let last = cut.saturating_sub(1);
            let (a, b) = (a.min(last), b.min(last).max(a.min(last)));
            s.sheet.loop_range = (a != 0 || b != last).then_some((a, b));
        }
        _ => return None,
    }
    derive(s);
    Some(None)
}

/// What the masks' thumbnails were made from: the painter's history and its layers.
fn masks_key(e: &Engine) -> (u64, usize) {
    (e.painter.history_changes(), e.painter.layers().len())
}

/// Whether the masks' thumbnails are to be made again.
fn masks_due(e: &Engine, s: &State) -> bool {
    e.frames.masks_seen != Some(masks_key(e))
        && (!s.mask_thumbs.is_empty() || e.painter.layers().iter().any(|l| l.has_mask()))
}

/// Playback and the rest that moves with time. Returns whether the interface changed.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    // shift & trace: another frame, and the drawings are back where they belong
    let here = (s.frame, s.cuts.scene, s.cuts.cut);
    if s.shift.at != here {
        s.shift.at = here;
        s.shift.put_back();
    }
    if idle(e, s) {
        return false;
    }
    let before = (
        s.layers.clone(),
        s.sheet.tracks.clone(),
        s.frame,
        s.frames,
        s.active_layer,
        s.playing,
    );
    ensure(e, s);
    let mut changed = false;
    // flipping: the next drawing, every 1/8 s
    if let Some(f) = &mut e.frames.flip
        && now >= f.next
    {
        let to = f.frames[flip_index(f.step, f.frames.len())];
        f.step += 1;
        f.next += Duration::from_millis(1000 / FLIP_FPS);
        if f.next < now {
            f.next = now + Duration::from_millis(1000 / FLIP_FPS);
        }
        s.frame = to;
        derive(s);
    }
    // playback
    if s.playing {
        play_tick(e, s, now);
    } else {
        e.frames.play = None;
        s.cuts.fx = None;
        // (the fast pictures stay for the next play; none are made meanwhile)
        if s.cuts.fast.take().is_some() {
            e.frames.fast.stop();
        }
    }
    // an opacity drag that rested: one undo step
    if let Some((_, _, at)) = &e.frames.opacity
        && now >= *at + OPACITY_SETTLES
        && let Some((id, b, _)) = e.frames.opacity.take()
    {
        e.painter.commit_layer_props(id, b);
    }
    if let Some((_, at)) = &e.frames.group_opacity
        && now >= *at + OPACITY_SETTLES
        && let Some((b, _)) = e.frames.group_opacity.take()
    {
        e.painter.commit_group(b.id, &b.name, b.visible, b.opacity);
    }
    // an edit: the drawing's kept copy is out of date
    let hc = e.painter.history_changes();
    if hc != e.frames.edits_seen {
        e.frames.edits_seen = hc;
        for d in [e.painter.undo_drawing(), e.painter.redo_drawing()] {
            e.frames.store.drawings.remove(&d);
            *e.frames.revs.entry(d).or_default() += 1;
        }
    }
    // thumbnails
    let h = history(e);
    if h != e.frames.history {
        for d in [h.2, h.3, e.frames.history.2, e.frames.history.3] {
            if d != 0 {
                e.frames.mark(d);
            }
        }
        e.frames.history = h;
    }
    if !e.is_stroking() {
        if let Some(d) = e.frames.painted.take() {
            e.frames.mark(d);
        }
        // a thumbnail made on another thread: in, if what it was made from is still kept
        if let Some((d, kept, rx)) = &e.frames.thumb_going {
            let (d, kept) = (*d, kept.clone());
            match rx.try_recv() {
                Ok(t) => {
                    e.frames.thumb_going = None;
                    let same = e
                        .frames
                        .store
                        .drawings
                        .get(&d)
                        .is_some_and(|k| Arc::ptr_eq(k, &kept));
                    match t {
                        Some(t) if same => {
                            if s.sheet.thumbs.get(&d) != Some(&t) {
                                s.sheet.thumbs.insert(d, t);
                                changed = true;
                            }
                        }
                        _ => {
                            e.frames.stale.insert(d);
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => e.frames.thumb_going = None,
            }
        }
        // a drawing kept out of the painter: its thumbnail is made from what's kept, on
        // another thread (decoding a 4K drawing into the painter for it took 4–12 ms of the
        // window's, a pen's press landing behind it)
        if !s.playing
            && e.frames.thumb_going.is_none()
            && let Some(&d) = e.frames.stale.first()
            && !e.painter.has_drawing(d)
            && let Some(job) = e.frames.store.job(d)
            && job.rgba_tiles().is_some()
        {
            e.frames.stale.remove(&d);
            let (tx, rx) = std::sync::mpsc::channel();
            let kept = job.kept().clone();
            let (w, h) = (e.painter.width(), e.painter.height());
            crate::shell::engine::together::port::pool().spawn(move || {
                let _ = tx.send(thumbs::of_job(&job, w, h));
            });
            e.frames.thumb_going = Some((d, kept, rx));
        }
        // one thumbnail a tick (a frame), none while playing, and none until the pen rests (a
        // 4K drawing's takes milliseconds of the window's thread: not between strokes)
        // (and not before a GPU stroke's last tiles are in: made without them, the
        // thumbnail stayed empty, #1114)
        if !s.playing
            && e.frames.thumb_going.is_none()
            && gpu::pen_quiet(e)
            && e.gpu_late.is_none()
            && let Some(d) = e.frames.stale.pop_first()
        {
            load_drawings(e, &[d]);
            let showing = e
                .painter
                .layers()
                .iter()
                .find(|l| e.painter.layer_drawing(l.id) == d)
                .map(|l| l.id);
            let t = thumbs::of(&e.painter, d, showing);
            if s.sheet.thumbs.get(&d) != Some(&t) {
                s.sheet.thumbs.insert(d, t);
                changed = true;
            }
            if showing.is_none() {
                trim(e, s);
            }
        }
    }
    // the masks' small pictures, once the pen rests (each samples the mask: not between
    // strokes)
    if masks_due(e, s) && !s.playing && gpu::pen_quiet(e) {
        e.frames.masks_seen = Some(masks_key(e));
        let masks: std::collections::BTreeMap<u32, Thumb> = e
            .painter
            .layers()
            .iter()
            .filter(|l| l.has_mask() && l.props.adjust.is_none())
            .map(|l| {
                let px = e.painter.mask_thumbnail(l.id, thumbs::TW, thumbs::TH);
                (
                    l.id,
                    Thumb {
                        w: thumbs::TW,
                        h: thumbs::TH,
                        px,
                    },
                )
            })
            .collect();
        if masks != s.mask_thumbs {
            s.mask_thumbs = masks;
            changed = true;
        }
    }
    e.frames.seen = (s.frame, s.active_layer, e.painter.layers().len());
    // the frame rested (not playing): the painter shows its drawings too
    if !s.playing
        && e.frames.gpu.view_at.is_some_and(|t| now >= t + gpu::REST)
        && e.frames.gpu.view.is_some()
    {
        catch_up(e, s);
    }
    // (playing fast: a frame whose picture is made is shown as it, not composited, S23-T27)
    let pictured = fast::show_now(e, s);
    let shown = !pictured && show(e, s);
    if shown || pictured {
        changed = true;
    }
    // the painter's own picture catches up with what the GPU composited, a little at a time
    // once the frame rests (for what reads it: the eyedropper, a fill of what's seen, the
    // file's thumbnail)
    if gpu::painter_behind(e, s) {
        gpu::catch_up_some(e);
    }
    // (more asked for once this frame is drawn, not while: their decoding would slow it)
    if !pictured {
        prefetch(e, s, !shown);
    }
    if e.frames.trim_at.is_some_and(|t| now >= t || s.playing) {
        e.frames.trim_at = None;
        trim(e, s);
    }
    changed
        || before
            != (
                s.layers.clone(),
                s.sheet.tracks.clone(),
                s.frame,
                s.frames,
                s.active_layer,
                s.playing,
            )
}

/// Whether a tick has nothing to do: not playing, nothing pending, the interface's layers
/// and frame as the last tick left them, the painter's history unchanged. (A few
/// comparisons: no scans of the sheet or the drawings.)
fn idle(e: &Engine, s: &State) -> bool {
    let f = &e.frames;
    f.ready
        && f.gpu.view.is_none()
        && gpu::catch_up_at(e, s).is_none_or(|t| t > Instant::now())
        && f.prefetch.is_none()
        && f.trim_at.is_none()
        && !f.ahead_due
        && !s.playing
        && s.cuts.fast.is_none()
        && f.flip.is_none()
        && f.play.is_none()
        && f.opacity.is_none()
        && f.group_opacity.is_none()
        && !masks_due(e, s)
        && f.last_groups == s.groups
        && f.painted.is_none()
        && f.stale.is_empty()
        && f.thumb_going.is_none()
        && f.seen == (s.frame, s.active_layer, e.painter.layers().len())
        && history(e) == f.history
        && f.last.len() == s.layers.len()
        && f.last
            .iter()
            .zip(&s.layers)
            .zip(&s.sheet.tracks)
            .all(|(((l, o), m), t)| l == m && *o == t.opacity)
        && !f
            .asked
            .chunks(2)
            .any(|p| p[1] == 0 && e.painter.layer_drawing(p[0]) != 0)
}

/// Playback moves the frame on time: this cut (or its loop range), or the whole scene cut
/// after cut with the transitions (the timeline follows along, as in the current app).
fn play_tick(e: &mut Engine, s: &mut State, now: Instant) {
    if e.frames.play.is_none() {
        let scene = (s.strips.play_range == 1).then(|| {
            let si = s.cuts.scene;
            Arc::new(cuts::out_frames(
                &cuts::scene_cuts(s, si),
                &|a, b| cuts::transition_of(s, a, b),
                s.fps.max(1),
            ))
        });
        if let Some(sc) = &scene {
            // (from the scene's start, as the current app plays it; the pictures dissolves
            // hold are made meanwhile on another thread)
            prepare_held(e, s, sc);
            let (si, ci, f) = sc[0].src;
            cuts::go(e, s, si, ci, f);
            s.frame = f;
            derive(s);
            // the first frame's drawings in before the clock starts (it shows on time, and
            // the frames after it follow from then)
            let first: Vec<u32> = cuts::pairs_at(s, (si, ci, f))
                .chunks(2)
                .map(|c| c[1])
                .collect();
            load_drawings(e, &first);
            let start = now.max(Instant::now());
            e.frames.play = Some(Play {
                t0: start,
                from: 0,
                fps: s.fps,
                n: 0,
                jump: None,
                scene: scene.clone(),
            });
            scene_fx(e, s, 0);
            // (playing fast: the scene's pictures, in the order it plays)
            if let Some(sc) = &scene {
                let order: Vec<cuts::Source> = sc.iter().map(|o| live_of(o).0).collect();
                fast::begin(e, s, &order);
            }
            return;
        }
        let (a, b) = play_range(s);
        let jump = (!(a..=b).contains(&s.frame)).then_some(a);
        let from = jump.unwrap_or(s.frame);
        e.frames.play = Some(Play {
            t0: now,
            from,
            fps: s.fps,
            n: 0,
            jump,
            scene: None,
        });
        // (playing fast: the cut's pictures, from where it starts, round to the start)
        let (si, ci) = (s.cuts.scene, s.cuts.cut);
        let order: Vec<cuts::Source> = (from..=b).chain(a..from).map(|f| (si, ci, f)).collect();
        fast::begin(e, s, &order);
        return;
    }
    take_held(e);
    let Some(p) = e.frames.play.as_mut() else {
        return;
    };
    if p.fps != s.fps {
        // (another rate: the clock starts again from here)
        let from = match &p.scene {
            Some(_) => play_index(p),
            None => s.frame,
        };
        *p = Play {
            t0: now,
            from,
            fps: s.fps,
            n: 0,
            jump: None,
            scene: p.scene.clone(),
        };
    }
    // (once the clock's start is known: the sound may still move it)
    if p.jump.is_some() && now >= p.t0 && !e.sound.starting() {
        s.frame = p.jump.take().unwrap_or(s.frame);
        derive(s);
    }
    let n =
        (now.saturating_duration_since(p.t0).as_secs_f64() * p.fps.max(1) as f64).floor() as u64;
    // (nothing moves on before the first frame shows)
    if n == p.n || p.jump.is_some() {
        return;
    }
    p.n = n;
    match p.scene.clone() {
        Some(sc) => {
            let last = sc.len() as u32 - 1;
            let (i, stop) = play_position(p.from, n, 0, last, s.strips.play_mode);
            let (live, _) = live_of(&sc[i as usize]);
            let (si, ci, f) = live;
            if (si, ci) != (s.cuts.scene, s.cuts.cut) {
                // (the cut left: its drawings off the GPU, but those the next cut shows; the
                // cuts ahead go up ahead as it plays)
                let left: std::collections::HashSet<u32> =
                    s.sheet.tracks.iter().flat_map(|t| t.drawings()).collect();
                cuts::go(e, s, si, ci, f);
                let now: std::collections::HashSet<u32> =
                    s.sheet.tracks.iter().flat_map(|t| t.drawings()).collect();
                e.frames.gpu.let_go(left.difference(&now).copied());
                // (and out of the painter: what it decoded of the cut left)
                trim(e, s);
            }
            s.frame = f;
            derive(s);
            scene_fx(e, s, i);
            if stop {
                s.playing = false;
                e.frames.play = None;
                s.cuts.fx = None;
            }
        }
        None => {
            let (a, b) = play_range(s);
            let (f, stop) = play_position(p.from, n, a, b, s.strips.play_mode);
            s.frame = f;
            if stop {
                s.playing = false;
                e.frames.play = None;
            }
            derive(s);
        }
    }
}

/// Where a scene's play is now (an index into its frames).
fn play_index(p: &Play) -> u32 {
    let len = p.scene.as_ref().map_or(1, |s| s.len() as u32);
    play_position(p.from, p.n, 0, len.saturating_sub(1), 1).0
}

/// What the canvas shows live for an output frame, and the picture held over it with its
/// opacity: before a dissolve's cut, the outgoing cut live and the next cut's first frame
/// held over it; after, the incoming cut live and the outgoing cut's last frame held over it
/// (fading out: the same blend).
pub fn live_of(o: &cuts::OutFrame) -> (cuts::Source, Option<(cuts::Source, f32)>) {
    match o.over {
        Some((over, a)) if o.held_under => (over, Some((o.src, 1.0 - a))),
        Some((over, a)) => (o.src, Some((over, a))),
        None => (o.src, None),
    }
}

/// The frames the scene's dissolves hold: those not made yet are made off the window's
/// thread, in the order playback needs them ([`held`]); they show once there.
fn prepare_held(e: &mut Engine, s: &State, sc: &[cuts::OutFrame]) {
    let mut want: Vec<cuts::Source> = Vec::new();
    for o in sc {
        if let Some((src, _)) = live_of(o).1
            && !want.contains(&src)
        {
            want.push(src);
        }
    }
    e.frames.held.retain(|k, _| want.contains(k));
    want.retain(|k| !e.frames.held.contains_key(k));
    e.frames.held_making = held::start(e, s, want);
}

/// Held frames made meanwhile come in.
fn take_held(e: &mut Engine) {
    let Some(m) = &e.frames.held_making else {
        return;
    };
    loop {
        match m.rx.try_recv() {
            Ok((src, pic)) => {
                e.frames.held.insert(src, pic);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => break,
            Err(_) => {
                e.frames.held_making = None;
                break;
            }
        }
    }
}

/// The transition's effect on the frame playing (for the canvas card to draw over it).
fn scene_fx(e: &Engine, s: &mut State, i: u32) {
    let Some(sc) = e.frames.play.as_ref().and_then(|p| p.scene.clone()) else {
        s.cuts.fx = None;
        return;
    };
    let o = sc[i as usize];
    let (live, held) = live_of(&o);
    s.cuts.fx = Some(cuts::PlayFx {
        index: i,
        camera: cuts::camera_at(s, live.0, live.1, live.2),
        dim: o.dim,
        white: o.white,
        held: held.and_then(|(src, a)| Some((e.frames.held.get(&src)?.clone(), a))),
        // (a wipe's or an iris's held picture shows whole, inside or outside the shape)
        shape: o
            .shape
            .zip(o.over)
            .map(|(sh, (_, a))| (sh, a, !o.held_under)),
    });
}

/// The frame playback shows, as the clock counts it: the cut's frame, or while the whole
/// scene plays, the scene's.
pub fn play_frame(e: &Engine, s: &State) -> u32 {
    match &s.cuts.fx {
        Some(fx) if e.frames.play.as_ref().is_some_and(|p| p.scene.is_some()) => fx.index,
        _ => s.frame,
    }
}

/// When the frame playback shows now is due, on the timeline [`tick`] is given (when it
/// should be on screen); None when not playing.
pub fn play_due(e: &Engine) -> Option<Instant> {
    let p = e.frames.play.as_ref()?;
    Some(p.t0 + Duration::from_secs_f64(p.n as f64 / p.fps.max(1) as f64))
}

/// When [`tick`] next has something to do.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    let f = &e.frames;
    let now = Instant::now();
    if !f.ready {
        return Some(now);
    }
    let mut at: Vec<Instant> = Vec::new();
    if s.playing {
        at.push(match &f.play {
            Some(p) => p.t0 + Duration::from_secs_f64((p.n + 1) as f64 / p.fps.max(1) as f64),
            None => now,
        });
    }
    if let Some(fl) = &f.flip {
        at.push(fl.next);
    }
    if let Some((_, _, t)) = &f.opacity {
        at.push(*t + OPACITY_SETTLES);
    }
    if let Some((_, t)) = &f.group_opacity {
        at.push(*t + OPACITY_SETTLES);
    }
    if masks_due(e, s) && !s.playing {
        at.push(gpu::quiet_at(e));
    }
    // decoding ahead: its results are picked up at the next tick; while playing that's the next
    // frame's own (no extra wakes between frames), otherwise every few milliseconds
    if (f.prefetch.is_some() || f.ahead_due || f.thumb_going.is_some()) && !s.playing {
        at.push(now + Duration::from_millis(4));
    }
    if let Some(t) = f.trim_at {
        at.push(t);
    }
    // the painter catches up with the GPU's frame once it rests
    if let (Some(_), Some(t), false) = (&f.gpu.view, f.gpu.view_at, s.playing) {
        at.push(t + gpu::REST);
    }
    if let Some(t) = gpu::catch_up_at(e, s) {
        at.push(t);
    }
    // drawings going up to the GPU ahead (between frames while playing)
    if f.gpu.warm.busy() && !s.playing {
        at.push(now + Duration::from_millis(4));
    }
    if !e.is_stroking() {
        let adopt = s.sheet.tracks.iter().any(|t| {
            f.asked.chunks(2).any(|p| p == [t.layer, 0]) && e.painter.layer_drawing(t.layer) != 0
        });
        if !f.stale.is_empty() && !s.playing {
            at.push(gpu::quiet_at(e).max(now));
        }
        if f.painted.is_some() || adopt || history(e) != f.history {
            at.push(now);
        }
    }
    at.into_iter().min()
}

/// The picture the canvas shows and what changed in it: the painter's, with the onion
/// skin laid under it (multiplied, so lines stay on top).
pub fn picture<'a>(e: &'a mut Engine, s: &State) -> Option<(&'a [u8], [u32; 4])> {
    // (the painter's own picture: the last stroke's tiles in first, #959)
    e.gpu_late_now();
    if !e.frames.ready {
        setup(e, s);
    }
    show(e, s);
    let d = e.painter.flush();
    let active = e.painter.layer_drawing(e.painter.active_layer());
    let (w, h) = (e.painter.width(), e.painter.height());
    let f = &mut e.frames;
    if d.is_some() && !f.showed && !s.playing && active != 0 {
        // paint (a stroke, a fill): the active layer's drawing changed (its thumbnail is
        // made again once the stroke ends)
        f.painted = Some(active);
    }
    f.showed = false;
    let whole = [0, 0, w, h];
    let full = std::mem::take(&mut f.full);
    let entries = if overlays_on(s) {
        onion_entries(s)
    } else {
        Vec::new()
    };
    if !entries.is_empty() && entries != f.onion_key {
        let ds: Vec<u32> = entries.chunks(3).map(|x| x[0]).collect();
        load_drawings(e, &ds);
    }
    let f = &mut e.frames;
    if entries.is_empty() {
        f.onion_key.clear();
        let was = std::mem::take(&mut f.onion_shown);
        if was || full {
            return Some((e.painter.rgba(), whole));
        }
        return d.map(|r| (e.painter.rgba(), [r.x, r.y, r.w, r.h]));
    }
    let mut rect = d.map(|r| [r.x, r.y, r.w, r.h]);
    // (shift & trace: where each entry shows is part of what it is)
    let shifts = onion::shifts_of(s, &entries);
    if entries != f.onion_key || f.onion.px.is_empty() || shifts != f.onion_shifts {
        // only where the onion skin was or is now changes (and where the painter did)
        let changed = f.onion.build_shifted(&e.painter, &entries, &shifts);
        f.onion_key = entries;
        f.onion_shifts = shifts;
        rect = onion::union(rect, changed);
    }
    if !f.onion_shown || full || f.out.len() != (w * h * 4) as usize {
        f.out.resize((w * h * 4) as usize, 255);
        rect = Some(whole);
    }
    f.onion_shown = true;
    let r = rect?;
    onion::compose(&mut f.out, e.painter.rgba(), &f.onion.px, w, r);
    Some((&e.frames.out, r))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod layer_tests;

/// The second view's own frame (View › New view, Keep this frame): made off the window's
/// thread once the pen rests, and again when the drawing changed.
pub fn split_frame_tick(e: &mut Engine, s: &mut State) {
    let Some(fr) = s.split.as_ref().and_then(|sp| sp.other_frame) else {
        e.frames.split_making = None;
        e.frames.split_key = None;
        return;
    };
    if let Some(m) = &e.frames.split_making {
        match m.rx.try_recv() {
            Ok((src, pic)) => {
                if let Some(sp) = s.split.as_mut() {
                    sp.pic = Some((src.2, pic));
                }
                e.frames.split_making = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => e.frames.split_making = None,
        }
    }
    if fr == s.frame || s.playing || !gpu::pen_quiet(e) {
        return;
    }
    let key = (s.cuts.scene, s.cuts.cut, fr, e.painter.edits());
    if e.frames.split_key != Some(key) {
        e.frames.split_key = Some(key);
        e.frames.split_making = held::start(e, s, vec![(s.cuts.scene, s.cuts.cut, fr)]);
    }
}

/// A layer holding `rgba` (this canvas's size) put in this project, above the active one:
/// a layer from another tab. Returns its id (0: it couldn't).
pub fn take_layer(e: &mut Engine, s: &mut State, name: &str, rgba: &[u8]) -> u32 {
    let id = e.painter.add_image_layer(name, rgba);
    if id != 0 {
        crate::shell::engine::tools::colour::activate(e, s, id);
        adopt(e, s, id);
        s.project.unsaved = true;
    }
    id
}

/// This engine's project shows again after another's did (tabs): the GPU's copies and the
/// picture are made again from scratch at the next frame.
pub fn shown_again(e: &mut Engine) {
    e.frames.gpu = Default::default();
    e.frames.full = true;
    e.painter.flush();
}
