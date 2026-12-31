//! Undo for the timeline: each change to the exposures (holds, marks, frames put in or taken
//! out, static layers, new and removed drawings, the loop range, the sound clips) is a step
//! in the painter's own history, in order with the strokes, as the current app keeps them.
//!
//! The painter holds a note for each step ([`brush::Painter::push_note`]); this keeps what
//! the timeline was before and after it. A change is found by comparing the timeline with
//! how it was at the last step, after each action and each tick (so edits the interface
//! makes itself, a static layer or a muted clip, are found too), and not while a stroke or a
//! clip's drag is going on. A change that comes with a painter step of its own (a stroke
//! that started a drawing on a blank frame, a duplicated layer's copy of its exposures) is
//! the same step. Undo and redo put the timeline back as it was; the frame stays where it
//! is (as in the current app).

use std::collections::BTreeMap;

use super::super::Engine;
use super::{Cel, derive, show, sync};
use crate::shell::engine::sound::SoundClip;
use crate::state::State;

/// The most steps kept (the painter's history is shorter: older notes are let go).
const MOST: usize = 2000;

/// The timeline as an undo step keeps it.
#[derive(Debug, Clone)]
pub struct Snap {
    /// each layer's kind and cels by the painter's layer id (layers gone too: an undo may
    /// bring them back); a cel layer with no cels isn't kept
    tracks: BTreeMap<u32, (char, Vec<Cel>)>,
    loop_range: Option<(u32, u32)>,
    clips: Vec<SoundClip>,
    /// each layer's production stage
    stages: BTreeMap<u32, String>,
    /// colour labels (layers', groups') and their names (S23-T31)
    labels: BTreeMap<u32, u8>,
    group_labels: BTreeMap<u32, u8>,
    label_names: Vec<String>,
    /// the project's frame rate (S23-T24: changing it keeping the timing is one step), and
    /// what it re-times besides the timeline: animated clips and their places
    fps: u32,
    anim_clips: Vec<crate::shell::engine::clips::AnimClip>,
    clip_uses: Vec<crate::shell::engine::clips::ClipUse>,
    /// each shading layer's tone
    tones: BTreeMap<u32, [u8; 3]>,
    /// the mouth charts (lip-sync's, kept in the timeline)
    mouths: std::collections::BTreeMap<u32, crate::shell::engine::lipsync::Chart>,
    /// the drawing library
    library: Vec<crate::shell::engine::library::LibSet>,
    /// the bones' rigs
    rigs: std::collections::BTreeMap<u32, crate::shell::engine::bones::Rig>,
    /// the saved rig animations
    cycles: Vec<ppstudio::RigCycle>,
    /// the motion keys (their curves and paths too)
    motion: BTreeMap<u32, Vec<ppstudio::MotionKey>>,
    /// parent layers and pivots (S23-T08)
    parents: BTreeMap<u32, u32>,
    pivots: BTreeMap<u32, (f32, f32)>,
    /// the palettes (kept in the timeline, as the current app's)
    palettes: Vec<crate::shell::palettes::NamedPalette>,
    /// the palette shown (not a change of its own: it comes back with a step's, as a
    /// drawing switched to a variant)
    palette_at: usize,
    /// every scene and cut (the open one's slot out of date: `tracks` are its), which was
    /// open, and the model's edits then
    scenes: std::sync::Arc<Vec<super::cuts::SceneData>>,
    at: (usize, usize),
    rev: u64,
}

impl Snap {
    /// The same timeline (a clip's waveform arriving isn't a change).
    fn same(&self, o: &Snap) -> bool {
        self.tracks == o.tracks
            && self.stages == o.stages
            && self.labels == o.labels
            && self.group_labels == o.group_labels
            && self.label_names == o.label_names
            && self.fps == o.fps
            && self.anim_clips == o.anim_clips
            && self.clip_uses == o.clip_uses
            && self.tones == o.tones
            && self.palettes == o.palettes
            && self.mouths == o.mouths
            && self.library == o.library
            && self.rigs == o.rigs
            && self.cycles == o.cycles
            && self.motion == o.motion
            && self.parents == o.parents
            && self.pivots == o.pivots
            && self.rev == o.rev
            && self.loop_range == o.loop_range
            && self.clips.len() == o.clips.len()
            && self
                .clips
                .iter()
                .zip(&o.clips)
                .all(|(a, b)| a.key() == b.key())
    }
}

/// The timeline's undo steps ([`super::Frames::undo`]).
#[derive(Debug, Default)]
pub struct History {
    /// the timeline as of its last step (None: not known yet)
    base: Option<Snap>,
    /// the document it's for (`State::doc_id`)
    doc: u32,
    /// note id → the timeline before and after it
    notes: BTreeMap<u32, (Snap, Snap)>,
    next: u32,
    /// the next change goes with the painter's last step
    pub join: bool,
    /// the next step keeps which palette is shown, though nothing else of the timeline
    /// changed (a drawing switched to a palette variant)
    pub palette_step: bool,
}

fn snap(e: &Engine, s: &State) -> Snap {
    let keep = |kind: char, cels: &[Cel]| kind == 'S' || !cels.is_empty();
    let mut tracks = BTreeMap::new();
    for (id, t) in &e.frames.graveyard {
        if keep(t.kind, &t.cels) {
            tracks.insert(*id, (t.kind, t.cels.clone()));
        }
    }
    for t in &s.sheet.tracks {
        tracks.remove(&t.layer);
        if keep(t.kind, &t.cels) {
            tracks.insert(t.layer, (t.kind, t.cels.clone()));
        }
    }
    Snap {
        tracks,
        loop_range: s.sheet.loop_range,
        clips: s.sound.clips.clone(),
        stages: s.stages.clone(),
        labels: s.labels.clone(),
        group_labels: s.group_labels.clone(),
        label_names: s.label_names.clone(),
        fps: s.fps,
        anim_clips: s.anim_clips.clone(),
        clip_uses: s.clip_uses.clone(),
        tones: s.tones.clone(),
        mouths: s.mouths.clone(),
        library: s.library.clone(),
        rigs: s.rigs.clone(),
        cycles: s.cycles.clone(),
        motion: s.motion.clone(),
        parents: s.parents.clone(),
        pivots: s.pivots.clone(),
        // (none yet: the one shown)
        palettes: if s.palettes.is_empty() {
            vec![(s.palette_name.clone(), s.palette.clone())]
        } else {
            s.palettes.clone()
        },
        palette_at: s.palette_at,
        scenes: s.cuts.scenes.clone(),
        at: (s.cuts.scene, s.cuts.cut),
        rev: s.cuts.rev,
    }
}

/// Whether the timeline can be read now: set up, no stroke, no clip being dragged.
fn settled(e: &Engine, s: &State) -> bool {
    e.frames.ready
        && !e.is_stroking()
        && !s.strips.dragging_sound()
        && !s.sound_mixer.as_ref().is_some_and(|m| m.held)
        && !s.strips.dragging_cel()
        && e.motion_drag.is_none()
        && !s.motion_held
        && s.sheet.tracks.iter().all(|t| t.layer != 0)
}

/// If the timeline changed since its last step, the change becomes a step (with the
/// painter's last step when `join`, or when one is due to join).
pub fn record(e: &mut Engine, s: &State, join: bool) {
    if !settled(e, s) {
        return;
    }
    let now = snap(e, s);
    let h = &mut e.frames.undo;
    let join = std::mem::take(&mut h.join) || join;
    if h.doc != s.doc_id || h.base.is_none() {
        // another document: its timeline is where its history starts
        h.doc = s.doc_id;
        h.notes.clear();
        h.base = Some(now);
        return;
    }
    let Some(base) = h.base.as_mut() else {
        return;
    };
    let shown = std::mem::take(&mut h.palette_step) && base.palette_at != now.palette_at;
    if base.same(&now) && !shown {
        // (another palette shown since: the step to come starts from it)
        base.palette_at = now.palette_at;
        return;
    }
    h.next += 1;
    let id = h.next;
    if !e.painter.push_note(id) {
        // (the painter takes no step now: tried again later)
        e.frames.undo.next -= 1;
        return;
    }
    if join {
        e.painter.join_last_edits();
    }
    let h = &mut e.frames.undo;
    let Some(before) = h.base.replace(now.clone()) else {
        return;
    };
    h.notes.insert(id, (before, now));
    while h.notes.len() > MOST {
        h.notes.pop_first();
    }
}

/// The timeline as it is now is where the next step starts from (it changed from outside:
/// drawing together).
pub fn rebase(e: &mut Engine, s: &State) {
    if settled(e, s) {
        let now = snap(e, s);
        let h = &mut e.frames.undo;
        h.doc = s.doc_id;
        h.base = Some(now);
    }
}

/// Undo: the painter's last step, and the timeline as it was before it if it was one of
/// the timeline's. Whether anything was undone.
pub fn undo(e: &mut Engine, s: &mut State) -> bool {
    step(e, s, false)
}

pub fn redo(e: &mut Engine, s: &mut State) -> bool {
    step(e, s, true)
}

fn step(e: &mut Engine, s: &mut State, redo: bool) -> bool {
    // (a Colours step undone or redone: the current colour's numbers follow the space; the
    // palettes come back with the snapshot)
    let space = e.space();
    let done = step_inner(e, s, redo);
    let now = e.space();
    if now != space {
        let [r, g, b] = colour::convert(
            [s.colour[0], s.colour[1], s.colour[2]].map(|v| v as f64),
            space,
            now,
        )
        .map(|v| v as f32);
        s.colour = [r, g, b, s.colour[3]];
    }
    done
}

fn step_inner(e: &mut Engine, s: &mut State, redo: bool) -> bool {
    // (a change not recorded yet is a step first, as in the current app)
    record(e, s, false);
    let notes = if redo {
        e.painter.redo_notes()
    } else {
        e.painter.undo_notes()
    };
    let done = if redo {
        e.painter.redo()
    } else {
        e.painter.undo()
    };
    if !done {
        return done;
    }
    // line strokes the step held come out of the line data, or go back in
    for &n in notes
        .iter()
        .filter(|n| super::super::lines::Lines::is_note(**n))
    {
        e.lines.set_done(n, redo);
    }
    for &n in notes
        .iter()
        .filter(|n| super::super::strokelog::StrokeLog::is_note(**n))
    {
        e.strokelog.set_done(n, redo);
    }
    // (a step joined from several timeline changes, newest first: undo goes back to before
    // the oldest, redo on to after the newest)
    let found: Vec<(Snap, Snap)> = notes
        .iter()
        .filter_map(|n| e.frames.undo.notes.get(n))
        .cloned()
        .collect();
    let (Some(newest), Some(oldest)) = (found.first(), found.last()) else {
        return done;
    };
    put(e, s, if redo { &newest.1 } else { &oldest.0 });
    true
}

/// The timeline put back as `to` has it. The cut open stays open (if it's still there), as
/// in the current app: a step from another cut changes that cut.
fn put(e: &mut Engine, s: &mut State, to: &Snap) {
    let here = (s.cuts.scene, s.cuts.cut);
    let elsewhere = to.at != here || to.rev != s.cuts.rev;
    let mut to = to.clone();
    if elsewhere {
        // the scenes as they were, the step's cut's tracks in its slot; then the cut open
        // here put in the sheet from them
        let mut scenes = (*to.scenes).clone();
        if let Some(c) = scenes
            .get_mut(to.at.0)
            .and_then(|sc| sc.cuts.get_mut(to.at.1))
        {
            c.tracks = to
                .tracks
                .iter()
                .filter(|(_, (k, cels))| *k == 'S' || !cels.is_empty())
                .map(|(l, (_, cels))| (*l, cels.clone()))
                .collect();
        }
        // (the step's clips were its open scene's; every other scene's are in the scenes)
        if let Some(sc) = scenes.get_mut(to.at.0) {
            sc.audio = to.clips.clone();
        }
        s.cuts.scenes = std::sync::Arc::new(scenes);
        s.cuts.rev = to.rev;
        s.cuts.clamp();
        // the scene open now brings its clips
        to.clips = s.cuts.open_scene().audio.clone();
        let open = s.cuts.open_cut().clone();
        for (l, (kind, _)) in to.tracks.clone() {
            to.tracks
                .insert(l, (kind, open.tracks.get(&l).cloned().unwrap_or_default()));
        }
        for (l, cels) in &open.tracks {
            to.tracks.entry(*l).or_insert(('C', cels.clone()));
        }
    }
    let to = &to;
    let set = |t: &mut super::Track| match to.tracks.get(&t.layer) {
        Some((kind, cels)) => {
            t.kind = *kind;
            t.cels = cels.clone();
        }
        None => {
            t.kind = 'C';
            t.cels.clear();
        }
    };
    for t in &mut s.sheet.tracks {
        set(t);
    }
    for (l, t) in s.layers.iter_mut().zip(&s.sheet.tracks) {
        l.kind = t.kind;
    }
    let live: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
    for t in e.frames.graveyard.values_mut() {
        set(t);
    }
    for (id, (kind, cels)) in &to.tracks {
        if !live.contains(id) && !e.frames.graveyard.contains_key(id) {
            let mut t = super::Track::new(*id, *kind);
            t.cels = cels.clone();
            e.frames.graveyard.insert(*id, t);
        }
    }
    s.sheet.loop_range = to.loop_range;
    s.stages = to.stages.clone();
    s.labels = to.labels.clone();
    s.group_labels = to.group_labels.clone();
    s.label_names = to.label_names.clone();
    s.fps = to.fps;
    s.anim_clips = to.anim_clips.clone();
    s.clip_uses = to.clip_uses.clone();
    s.tones = to.tones.clone();
    s.palettes = to.palettes.clone();
    s.palette_at = to.palette_at;
    s.mouths = to.mouths.clone();
    s.library = to.library.clone();
    s.rigs = to.rigs.clone();
    s.cycles = to.cycles.clone();
    s.motion = to.motion.clone();
    s.parents = to.parents.clone();
    s.pivots = to.pivots.clone();
    crate::shell::palettes::show(s);
    // the clips as they were (their waveforms, made since, kept)
    let mut clips = to.clips.clone();
    for c in &mut clips {
        if let Some(now) = s.sound.clips.iter().find(|n| n.file == c.file) {
            c.frames = now.frames;
            c.peaks = now.peaks.clone();
            c.failed = now.failed.clone();
        }
    }
    s.sound.clips = clips;
    if elsewhere {
        let n = super::cuts::cut_len(s.cuts.open_cut(), &super::cuts::statics(s));
        s.frames = n;
        super::super::sound::scene_changed(e, s);
    }
    derive(s);
    super::cuts::refresh(s);
    // each layer shows what the timeline has there now: a drawing a stroke started on a
    // blank frame isn't held for the sheet any more
    let p = &e.painter;
    for pair in e.frames.asked.chunks_mut(2) {
        pair[1] = p.layer_drawing(pair[0]);
    }
    sync(e, s);
    show(e, s);
    if elsewhere {
        // (the scenes changed: what another cut had decoded goes, its memory back)
        super::trim(e, s);
        super::held::give_back();
    }
    e.frames.undo.base = Some(snap(e, s));
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::{Mark, ops};
    use crate::shell::engine::Engine;
    use crate::state::{Action, State, Tool};

    /// The demo's sheet on a small document, its drawings empty (Clean: drawings 1–6 held
    /// 6, 6, 6, 6, 8, 16 frames).
    fn plain() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(256, 128);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    fn act(e: &mut Engine, s: &mut State, a: Action) {
        e.apply(s, &a);
        e.tick(s, Instant::now());
    }

    fn op(e: &mut Engine, s: &mut State, name: &str) {
        act(e, s, Action::Other(name.into()));
    }

    fn undo(e: &mut Engine, s: &mut State) -> bool {
        let done = e.apply(s, &Action::Undo);
        e.tick(s, Instant::now());
        done
    }

    fn redo(e: &mut Engine, s: &mut State) -> bool {
        let done = e.apply(s, &Action::Redo);
        e.tick(s, Instant::now());
        done
    }

    fn stroke(e: &mut Engine, s: &mut State, y: f32) {
        s.tool = Tool::Brush;
        s.set_brush_px(8.0);
        e.down(s, 20.0, y, 0.9, (0.0, 0.0), 0);
        for i in 1..30 {
            e.moved(20.0 + i as f32 * 4.0, y, 0.9, (0.0, 0.0), i * 4);
        }
        e.up();
        e.tick(s, Instant::now());
    }

    fn holds(s: &State, layer: usize) -> Vec<u32> {
        s.sheet.tracks[layer].cels.iter().map(|c| c.hold).collect()
    }

    /// Paint (anything not white) on the active layer's drawing showing.
    fn painted(e: &Engine) -> bool {
        let d = e.painter.layer_drawing(e.painter.active_layer());
        d != 0 && !e.painter.drawing_empty(d)
    }

    #[test]
    fn setting_up_and_moving_about_are_no_steps() {
        let (mut e, mut s) = plain();
        act(&mut e, &mut s, Action::GoToFrame(9));
        act(&mut e, &mut s, Action::NextFrame);
        act(&mut e, &mut s, Action::NewLayer);
        assert_eq!(
            e.painter.undo_note(),
            0,
            "a new layer is the painter's step only"
        );
        assert!(undo(&mut e, &mut s));
        assert!(!e.painter.can_undo(), "nothing else to undo");
    }

    #[test]
    fn holds_and_frames_undo_and_redo() {
        let (mut e, mut s) = plain();
        let start = holds(&s, 0);
        for (name, at) in [
            (ops::HOLD[2], 0),
            (ops::HOLD_LONGER, 0),
            (ops::INSERT_FRAME, 6),
            (ops::REMOVE_FRAME, 6),
            (ops::EXTEND_HOLD, 0),
            (ops::REVERSE, 0),
            (ops::REMOVE_DRAWING, 6),
            (ops::ALL_ON[1], 0),
            (ops::BLANK_FRAME, 0),
        ] {
            act(&mut e, &mut s, Action::GoToFrame(at));
            let before = s.sheet.tracks[0].cels.clone();
            op(&mut e, &mut s, name);
            let after = s.sheet.tracks[0].cels.clone();
            assert_ne!(before, after, "{name} changes the cels");
            assert!(
                e.painter.can_undo() && e.painter.undo_note() != 0,
                "{name} is a step"
            );
            assert!(undo(&mut e, &mut s));
            assert_eq!(s.sheet.tracks[0].cels, before, "{name} undone");
            assert!(redo(&mut e, &mut s));
            assert_eq!(s.sheet.tracks[0].cels, after, "{name} redone");
        }
        // all of them undone, in order
        while e.painter.can_undo() {
            undo(&mut e, &mut s);
        }
        assert_eq!(holds(&s, 0), start);
        assert_eq!(s.frames, 48, "the cut's length follows");
    }

    #[test]
    fn marks_loop_range_and_static_layers() {
        let (mut e, mut s) = plain();
        act(&mut e, &mut s, Action::GoToFrame(6));
        op(&mut e, &mut s, ops::KEY);
        assert_eq!(s.sheet.tracks[0].cels[1].mark, Mark::Key);
        op(&mut e, &mut s, ops::LOOP_FROM);
        act(&mut e, &mut s, Action::GoToFrame(20));
        op(&mut e, &mut s, ops::LOOP_TO);
        assert_eq!(s.sheet.loop_range, Some((6, 20)));
        // the layer menu's static switch is made by the interface itself
        s.layers[1].kind = 'S';
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sheet.tracks[1].kind, 'S');
        let static_cels = s.sheet.tracks[1].cels.clone();
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[1].kind, 'C');
        assert_eq!(s.layers[1].kind, 'C');
        assert_eq!(holds(&s, 1), [12, 12, 24]);
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.loop_range, Some((6, 47)));
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.loop_range, None);
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels[1].mark, Mark::None);
        assert_eq!(s.frame, 20, "the frame stays where it is");
        for _ in 0..4 {
            assert!(redo(&mut e, &mut s));
        }
        assert_eq!(s.sheet.tracks[0].cels[1].mark, Mark::Key);
        assert_eq!(s.sheet.loop_range, Some((6, 20)));
        assert_eq!(s.sheet.tracks[1].cels, static_cels);
        assert_eq!(s.layers[1].kind, 'S');
    }

    #[test]
    fn strokes_and_timeline_steps_undo_in_order() {
        let (mut e, mut s) = plain();
        stroke(&mut e, &mut s, 30.0);
        op(&mut e, &mut s, ops::HOLD[0]);
        stroke(&mut e, &mut s, 90.0);
        let after = holds(&s, 0);
        assert_eq!(after[0], 1);
        // the second stroke first
        assert!(undo(&mut e, &mut s));
        assert!(painted(&e), "the first stroke is still there");
        assert_eq!(holds(&s, 0), after, "the hold isn't undone yet");
        // then the hold
        assert!(undo(&mut e, &mut s));
        assert_eq!(holds(&s, 0)[0], 6);
        assert!(painted(&e));
        // then the first stroke
        assert!(undo(&mut e, &mut s));
        assert!(!painted(&e));
        assert!(!e.painter.can_undo());
        // and all again
        for _ in 0..3 {
            assert!(redo(&mut e, &mut s));
        }
        assert_eq!(holds(&s, 0), after);
        assert!(painted(&e));
    }

    #[test]
    fn a_new_edit_drops_what_was_undone() {
        let (mut e, mut s) = plain();
        op(&mut e, &mut s, ops::HOLD[2]);
        assert!(undo(&mut e, &mut s));
        assert!(e.painter.can_redo());
        op(&mut e, &mut s, ops::BREAKDOWN);
        assert!(!e.painter.can_redo(), "redo is gone");
        assert!(!redo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels[0].mark, Mark::Breakdown);
        assert_eq!(holds(&s, 0)[0], 6);
    }

    #[test]
    fn painting_a_blank_frame_and_its_new_drawing_are_one_step() {
        let (mut e, mut s) = plain();
        op(&mut e, &mut s, ops::BLANK_FRAME);
        let blank = s.sheet.tracks[0].cels.clone();
        let f = s.frame;
        assert_eq!(s.sheet.tracks[0].drawing_at(f), 0, "on the blank");
        stroke(&mut e, &mut s, 30.0);
        let d = s.sheet.tracks[0].drawing_at(f);
        assert_ne!(d, 0, "the stroke started a drawing there");
        assert!(painted(&e));
        // one undo: the stroke and its drawing on the timeline
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels, blank);
        assert!(!painted(&e));
        // a tick doesn't put it back
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sheet.tracks[0].cels, blank);
        // the next undo is the blank frame
        assert!(undo(&mut e, &mut s));
        assert_eq!(holds(&s, 0), [6, 6, 6, 6, 8, 16]);
        // redone, both
        assert!(redo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels, blank);
        assert!(redo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].drawing_at(f), d);
        assert!(painted(&e), "its pixels back with it");
    }

    #[test]
    fn new_duplicated_and_removed_drawings() {
        let (mut e, mut s) = plain();
        let start = s.sheet.tracks[0].cels.clone();
        act(&mut e, &mut s, Action::NewDrawing);
        assert_eq!(s.sheet.tracks[0].cels.len(), 7);
        op(&mut e, &mut s, ops::DUPLICATE_DRAWING);
        assert_eq!(s.sheet.tracks[0].cels.len(), 8);
        op(&mut e, &mut s, ops::REMOVE_DRAWING);
        assert_eq!(s.sheet.tracks[0].cels.len(), 7);
        for n in [8, 7, 6] {
            assert!(undo(&mut e, &mut s));
            assert_eq!(s.sheet.tracks[0].cels.len(), n);
        }
        assert_eq!(s.sheet.tracks[0].cels, start);
    }

    #[test]
    fn a_duplicated_layer_is_one_step_with_its_exposures() {
        let (mut e, mut s) = plain();
        op(&mut e, &mut s, ops::DUPLICATE_LAYER);
        assert_eq!(s.layers.len(), 5);
        assert_eq!(s.sheet.tracks[0].cels.len(), 6, "the copy has the cels");
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.layers.len(), 4);
        assert!(!e.painter.can_undo(), "one step");
        assert!(redo(&mut e, &mut s));
        assert_eq!(s.layers.len(), 5);
        assert_eq!(s.sheet.tracks[0].cels.len(), 6);
        // a deleted layer comes back with its cels
        op(&mut e, &mut s, ops::DELETE_LAYER);
        assert_eq!(s.layers.len(), 4);
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.layers.len(), 5);
        assert_eq!(s.sheet.tracks[0].cels.len(), 6);
    }

    #[test]
    fn sound_clips_moved_muted_and_removed() {
        let (mut e, mut s) = plain();
        assert_eq!(s.sound.clips[0].start, 6);
        // moved, moved again, muted, removed: a step each
        s.sound.clips[0].start = 9;
        e.tick(&mut s, Instant::now());
        s.sound.clips[0].start = 11;
        e.tick(&mut s, Instant::now());
        s.sound.clips[0].muted = true;
        e.tick(&mut s, Instant::now());
        s.sound.clips.remove(0);
        e.tick(&mut s, Instant::now());
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sound.clips.len(), 1, "removed, back");
        assert!(s.sound.clips[0].muted);
        assert!(undo(&mut e, &mut s));
        assert!(!s.sound.clips[0].muted);
        assert_eq!(s.sound.clips[0].start, 11);
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sound.clips[0].start, 9);
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sound.clips[0].start, 6);
        assert!(redo(&mut e, &mut s));
        assert_eq!(s.sound.clips[0].start, 9);
    }

    #[test]
    fn copy_paste_and_boil() {
        let (mut e, mut s) = plain();
        stroke(&mut e, &mut s, 30.0);
        op(&mut e, &mut s, ops::COPY_FRAMES);
        act(&mut e, &mut s, Action::GoToFrame(20));
        let before = s.sheet.tracks[0].cels.clone();
        op(&mut e, &mut s, ops::PASTE_FRAMES);
        // (in before frame 20, as the current app pastes: the hold there is split around it)
        let pasted = s.sheet.tracks[0].cels.clone();
        assert_eq!(pasted.len(), before.len() + 2);
        act(&mut e, &mut s, Action::GoToFrame(0));
        op(
            &mut e,
            &mut s,
            &crate::shell::engine::boil::BoilUi::default().action(),
        );
        let boiled = s.sheet.tracks[0].cels.clone();
        assert!(boiled.len() > pasted.len());
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels, pasted);
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels, before);
        assert!(painted(&e), "the stroke is a step of its own, before them");
        assert!(redo(&mut e, &mut s) && redo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels, boiled);
    }

    #[test]
    fn a_change_from_outside_is_no_step() {
        let (mut e, mut s) = plain();
        // (someone's timeline put in, as drawing together does)
        s.sheet.tracks[0].cels[0].hold = 9;
        super::super::sheet_changed(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        assert!(!e.painter.can_undo());
        assert_eq!(holds(&s, 0)[0], 9);
        // a change of this app's own after it is a step, back to theirs
        op(&mut e, &mut s, ops::HOLD[0]);
        assert!(undo(&mut e, &mut s));
        assert_eq!(holds(&s, 0)[0], 9);
    }

    #[test]
    fn a_range_re_timed_is_one_step_with_its_motion_keys() {
        let (mut e, mut s) = plain();
        let layer = s.sheet.tracks[0].layer;
        let before = s.sheet.tracks[0].cels.clone();
        let end0: u32 = before.iter().map(|c| c.hold).sum();
        s.motion.insert(
            layer,
            vec![
                ppstudio::MotionKey::plain(0, 1.0, (0.0, 0.0), 1.0, 0.0, "linear"),
                ppstudio::MotionKey::plain(6, 1.0, (40.0, 0.0), 1.0, 0.0, "linear"),
                ppstudio::MotionKey::plain(end0 - 1, 1.0, (80.0, 0.0), 1.0, 0.0, "linear"),
            ],
        );
        e.tick(&mut s, Instant::now());
        let motion0 = s.motion.clone();
        s.active_layer = 0;
        // frames 1–12 to 16
        op(&mut e, &mut s, "Re-time: 0 11 16 layer even");
        let after = s.sheet.tracks[0].cels.clone();
        assert_eq!(after.iter().map(|c| c.hold).sum::<u32>(), end0 + 4);
        let ks: Vec<u32> = s.motion[&layer].iter().map(|k| k.frame).collect();
        assert_eq!(ks, vec![0, 8, end0 + 3], "scaled inside, moved along after");
        assert!(undo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels, before, "one step");
        assert_eq!(s.motion, motion0);
        assert!(redo(&mut e, &mut s));
        assert_eq!(s.sheet.tracks[0].cels, after);
    }
}
