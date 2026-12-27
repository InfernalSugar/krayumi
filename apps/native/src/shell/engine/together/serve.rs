//! The canvas's answers to the session's thread ([`super::port`]), on the window's thread
//! between frames: each is quick (layers made, moved, drawings swapped in, tiles patched,
//! the timeline put in); anything heavy was done on the other thread.
//!
//! - **The timeline:** every scene and cut is the app's own ([`State::cuts`]: the open cut
//!   the sheet's), edited here in any cut and put in from the session whole; what the session
//!   has besides (mouth charts, stages, palettes, a clip's own id) is kept as it came
//!   ([`Window::full_tl`]), so what this app doesn't edit goes round unchanged.
//! - **Looks:** a layer's look as the session set it is kept, and given back with only what
//!   can change here (its eye, opacity, blend where this app has it), so a blend mode or
//!   style this app doesn't have is never rewritten.
//! - **Tiles:** others' tiles are kept exactly as they came for saving and passing on
//!   ([`super::super::frames::store::Store::exact`]); a drawing not in the painter is kept
//!   compressed as it came.

use std::collections::HashMap;
use std::sync::Arc;

use krayumi_together::timeline::{AudioClip, Camera, Cut, Exposure, Marker, Scene};
use krayumi_together::{GroupSettings, LayerPatch, Look, PortGroup, PortLayer, Timeline};

use super::super::Engine;
use super::super::frames::store::Kept;
use super::super::tools::colour::{tone_hex, tone_of_hex};
use super::port::{Pixels, Req, Resp};
use crate::state::State;

/// The window's side of the canvas the session sees.
#[derive(Default)]
pub struct Window {
    /// the drawing others last drew on
    pub last_put: Option<u32>,
    /// the session's timeline as it was last put in (all of it)
    pub full_tl: Option<Timeline>,
    /// each layer's look as the session set it
    looks: HashMap<u32, Look>,
    /// adjustment layers made for the session (their settings, kept as they came)
    adjusts: HashMap<u32, String>,
    /// masks as the session put them (packed RGBA)
    masks: HashMap<u32, Vec<u8>>,
    /// the sheet as it was after the last timeline put in or sent (to tell a change here)
    pub sheet_sig: u64,
    /// each cut's tracks as the session last had them, as far as this app knows (the last
    /// timeline put in from it, not what this app has sent since: an older one may still
    /// come first): a timeline from the session keeps the tracks changed here since (see
    /// `put_timeline`)
    pub base: Option<TrackBase>,
    /// sound files the session has sent (to save with the project)
    sounds: HashMap<String, Arc<Vec<u8>>>,
    /// colour labels and titles have been said in this session (S23-T31, T18): from then
    /// on they always are, so taking the last one off reaches everyone
    pub labels_said: bool,
    pub titles_said: bool,
}

impl Window {
    pub fn sounds(&self) -> impl Iterator<Item = (&String, &Arc<Vec<u8>>)> {
        self.sounds.iter()
    }

    pub fn is_adjust(&self, id: u32) -> bool {
        self.adjusts.contains_key(&id)
    }
}

/// A sign of the sheet's tracks (the layers' exposures and marks): it changes when the
/// timeline does.
pub fn sheet_sig(e: &Engine, s: &State) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (s.cuts.rev, s.cuts.scene, s.cuts.cut).hash(&mut h);
    // (a layer's stage is the timeline's too, and its colorize masks)
    s.stages.hash(&mut h);
    s.tones.hash(&mut h);
    // (colour labels and titles: S23-T31, T18)
    (&s.labels, &s.group_labels, &s.label_names).hash(&mut h);
    for t in &s.title_anims {
        (
            t.layer, t.cut, t.start, t.per, t.fade, t.hold, t.out_len, &t.text,
        )
            .hash(&mut h);
        (t.enter as u8, t.exit as u8).hash(&mut h);
    }
    s.grey.on.hash(&mut h);
    for (k, c) in &s.colorize {
        (k, c.lines, c.flats, c.gap.to_bits()).hash(&mut h);
    }
    for (l, keys) in &s.motion {
        l.hash(&mut h);
        for k in keys {
            (k.frame, k.opacity.to_bits(), k.x.to_bits(), k.y.to_bits()).hash(&mut h);
            (k.scale.to_bits(), k.angle.to_bits(), &k.ease).hash(&mut h);
        }
    }
    for t in &s.sheet.tracks {
        if e.frames.previews.contains(&t.layer) {
            continue;
        }
        (t.layer, t.kind).hash(&mut h);
        // (an edit of the scenes and cuts, going to another: the timeline changed too)
        for c in &t.cels {
            (c.drawing, c.hold, c.mark as u8).hash(&mut h);
        }
    }
    h.finish()
}

fn mark_name(m: super::super::frames::Mark) -> Option<&'static str> {
    use super::super::frames::Mark;
    match m {
        Mark::None => None,
        Mark::Key => Some("key"),
        Mark::Breakdown => Some("breakdown"),
        Mark::InBetween => Some("inbetween"),
    }
}

fn mark_of(k: &str) -> super::super::frames::Mark {
    use super::super::frames::Mark;
    match k {
        "key" => Mark::Key,
        "breakdown" => Mark::Breakdown,
        "inbetween" => Mark::InBetween,
        _ => Mark::None,
    }
}

/// Hosting a project from its file: what the session's timeline has besides its scenes
/// (mouth charts, stages, palettes) from the file, in this app's ids.
fn ensure_full(e: &mut Engine, s: &State) {
    if e.together.win.full_tl.is_none()
        && let Some(tl) = from_file(e, s)
    {
        e.together.win.full_tl = Some(tl);
    }
}

/// The session's whole timeline as this app has it now (for saving), when in or after one.
pub fn session_timeline(e: &Engine, s: &State) -> Option<Timeline> {
    e.together.win.full_tl.as_ref()?;
    Some(timeline_built(e, s))
}

fn timeline_of(e: &mut Engine, s: &State) -> Timeline {
    ensure_full(e, s);
    let tl = timeline_built(e, s);
    e.together.win.labels_said |= tl.labels.is_some();
    e.together.win.titles_said |= tl.titles.is_some();
    tl
}

/// Whether the session's clips are the model's (then they're given back as they came: ids,
/// fractions of a frame).
fn same_clips(a: &[AudioClip], b: &[crate::shell::engine::sound::SoundClip]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.name == y.name
                && x.file == y.file
                && x.start.round() as i64 == y.start
                && (x.gain as f32 - y.gain).abs() < 1e-6
                && x.muted == y.muted
        })
}

/// The timeline as the session sees this app's: every scene and cut (the open one the
/// sheet's), with what the session has besides kept as it came.
fn timeline_built(e: &Engine, s: &State) -> Timeline {
    let mut tl = e.together.win.full_tl.clone().unwrap_or_default();
    let model = s.cuts.with_sheet(&s.sheet);
    let previews = &e.frames.previews;
    let was = std::mem::take(&mut tl.scenes);
    for (si, sc) in model.iter().enumerate() {
        let prev = was.get(si);
        let clips = if si == s.cuts.scene {
            &s.sound.clips
        } else {
            &sc.audio
        };
        let audio = match prev {
            Some(p) if same_clips(&p.audio, clips) => p.audio.clone(),
            _ => clips
                .iter()
                .enumerate()
                .map(|(k, c)| AudioClip {
                    id: k as u32 + 1,
                    name: c.name.clone(),
                    file: c.file.clone(),
                    start: c.start as f64,
                    gain: c.gain as f64,
                    muted: c.muted,
                })
                .collect(),
        };
        let mut scene = Scene {
            id: sc.id,
            name: sc.name.clone(),
            cuts: Vec::new(),
            audio,
            markers: sc
                .markers
                .iter()
                .map(|m| Marker {
                    frame: m.frame,
                    label: m.label.clone(),
                })
                .collect(),
        };
        for (ci, c) in sc.cuts.iter().enumerate() {
            let pc = prev.and_then(|p| p.cuts.get(ci));
            let mut cut = Cut {
                id: c.id,
                name: c.name.clone(),
                camera: c.camera.map(|k| Camera {
                    x: k.x,
                    y: k.y,
                    width: k.w,
                    height: k.h,
                }),
                action: c.action.clone(),
                dialogue: c.dialogue.clone(),
                transition: c.transition.clone(),
                transition_frames: c.transition.as_ref().and(c.transition_len),
                shake: c
                    .shake
                    .iter()
                    .map(|k| [k.frame as f64, k.x, k.y, k.zoom])
                    .collect(),
                status: c.status.clone(),
                shot_note: c.shot_note.clone(),
                assignee: c.assignee.clone(),
                due: c.due.clone(),
                shot_log: c
                    .shot_log
                    .iter()
                    .map(|l| (l.at, l.status.clone(), l.who.clone()))
                    .collect(),
                ..Default::default()
            };
            for (p, cels) in &c.tracks {
                if previews.contains(p) {
                    continue;
                }
                let ex: Vec<Exposure> = cels
                    .iter()
                    .map(|c| Exposure {
                        drawing: c.drawing,
                        length: c.hold.max(1),
                    })
                    .collect();
                let had = pc.and_then(|pc| pc.tracks.get(p));
                // (nothing on it, and the session has no track for it: none)
                if ex.is_empty() && had.is_none() {
                    continue;
                }
                cut.tracks.insert(*p, ex);
            }
            scene.cuts.push(cut);
        }
        tl.scenes.push(scene);
    }
    for t in &s.sheet.tracks {
        if t.layer == 0 || previews.contains(&t.layer) {
            continue;
        }
        let st = tl.statics.contains(&t.layer);
        if t.kind == 'S' && !st {
            tl.statics.push(t.layer);
        } else if t.kind != 'S' && st {
            tl.statics.retain(|l| *l != t.layer);
        }
        // its production stage, as this app has it
        match s.stages.get(&t.layer) {
            Some(st) => {
                tl.stages.insert(t.layer, st.clone());
            }
            None => {
                tl.stages.remove(&t.layer);
            }
        }
        // and its tone
        match s.tones.get(&t.layer) {
            Some(c) => {
                tl.tones.insert(t.layer, tone_hex(*c));
            }
            None => {
                tl.tones.remove(&t.layer);
            }
        }
    }
    // a greyscale project (everyone paints in greys)
    tl.greyscale = Some(s.grey.on);
    // colour labels and titles (S23-T31, T18): said once the project has had any (then
    // always, so taking the last one off reaches everyone)
    let had = e.together.win.full_tl.as_ref();
    if !s.labels.is_empty()
        || !s.group_labels.is_empty()
        || !s.label_names.is_empty()
        || had.is_some_and(|t| t.labels.is_some())
        || e.together.win.labels_said
    {
        tl.labels = Some(s.labels.clone());
        tl.group_labels = s.group_labels.clone();
        tl.label_names = Some(s.label_names.clone());
    }
    if !s.title_anims.is_empty()
        || had.is_some_and(|t| t.titles.is_some())
        || e.together.win.titles_said
    {
        tl.titles = Some(
            crate::shell::engine::titles::to_json(s, Some)
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default(),
        );
    }
    // keyframes, as this app has them
    tl.motion = s
        .motion
        .iter()
        .map(|(l, keys)| {
            (
                *l,
                keys.iter()
                    .filter_map(|k| serde_json::to_value(k).ok())
                    .collect(),
            )
        })
        .collect();
    // the drawing library's sets, as this app has them
    tl.library = s
        .library
        .iter()
        .map(|set| krayumi_together::timeline::LibrarySet {
            name: set.name.clone(),
            layer: set.layer,
            items: set.items.clone(),
        })
        .collect();
    // colorize masks, as this app has them
    tl.colorize = s
        .colorize
        .iter()
        .map(|(h, c)| (*h, (c.lines, c.flats, c.gap)))
        .collect();
    for c in model.iter().flat_map(|sc| &sc.cuts) {
        for (p, cels) in &c.tracks {
            if previews.contains(p) {
                continue;
            }
            for c in cels.iter().filter(|c| c.drawing != 0) {
                match mark_name(c.mark) {
                    Some(k) => {
                        tl.kinds.insert(c.drawing, k.to_string());
                    }
                    None => {
                        tl.kinds.remove(&c.drawing);
                    }
                }
            }
        }
    }
    tl
}

/// What a project's file has besides its scenes (they're the model's: [`timeline_built`]),
/// in this app's ids: mouth charts (their drawings not in any cut given ids here and kept as
/// the file has them, to go to joiners as they are), stages, palettes. None when the
/// project has no file.
fn from_file(e: &mut Engine, s: &State) -> Option<Timeline> {
    use krayumi_together::timeline::{MouthChart, Palette, PaletteColour};
    let m = e.files.doc.base.clone()?;
    // file layer → painter layer
    let pl: HashMap<u32, u32> = e
        .files
        .doc
        .layer_ids
        .iter()
        .map(|(p, f)| (*f, *p))
        .collect();
    let mut ids = e.files.doc.drawing_ids.clone();
    let mut need: Vec<String> = Vec::new();
    let mut id_for = |e: &mut Engine, fl: u32, name: &str| -> u32 {
        if let Some(d) = ids.get(&(fl, name.to_string())) {
            return *d;
        }
        let Some(dr) = m.drawings.get(name) else {
            return 0;
        };
        let d = e.painter.new_drawing();
        e.painter.forget_drawing(d);
        let refs: Vec<(i32, i32, String)> = dr
            .tiles
            .iter()
            .map(|r| (r.x as i32, r.y as i32, r.hash.clone()))
            .collect();
        need.extend(refs.iter().map(|r| r.2.clone()));
        e.frames
            .store
            .drawings
            .insert(d, Arc::new(Kept::File(refs)));
        ids.insert((fl, name.to_string()), d);
        d
    };
    let statics = m
        .timeline
        .static_layers
        .iter()
        .filter_map(|f| pl.get(f).copied())
        .collect();
    let mut tl = Timeline {
        statics,
        ..Default::default()
    };
    tl.library = m
        .timeline
        .library
        .iter()
        .filter_map(|set| {
            let p = *pl.get(&set.layer)?;
            let items = set
                .items
                .iter()
                .map(|it| (it.label.clone(), id_for(e, set.layer, &it.drawing)))
                .filter(|(_, d)| *d != 0)
                .collect();
            Some(krayumi_together::timeline::LibrarySet {
                name: set.name.clone(),
                layer: p,
                items,
            })
        })
        .collect();
    tl.mouths = m
        .timeline
        .mouth_charts
        .iter()
        .filter_map(|c| {
            let p = *pl.get(&c.layer)?;
            let shapes = c
                .shapes
                .iter()
                .map(|(k, n)| (k.clone(), id_for(e, c.layer, n)))
                .filter(|(_, d)| *d != 0)
                .collect();
            Some(MouthChart { layer: p, shapes })
        })
        .collect();
    for ((_, name), d) in &ids {
        if let Some(k) = m.timeline.drawing_kinds.get(name) {
            tl.kinds.insert(*d, k.clone());
        }
    }
    for (f, st) in &m.timeline.layer_stages {
        if let Some(p) = f.parse::<u32>().ok().and_then(|f| pl.get(&f)) {
            tl.stages.insert(*p, st.clone());
        }
    }
    for (f, hex) in &m.timeline.layer_tones {
        if let Some(p) = f.parse::<u32>().ok().and_then(|f| pl.get(&f)) {
            tl.tones.insert(*p, hex.clone());
        }
    }
    for (l, keys) in &m.timeline.motion {
        if let Some(p) = l.parse::<u32>().ok().and_then(|f| pl.get(&f)) {
            tl.motion.insert(
                *p,
                keys.iter()
                    .filter_map(|k| serde_json::to_value(k).ok())
                    .collect(),
            );
        }
    }
    for (h, c) in &m.timeline.colorize {
        let p = |f: u32| pl.get(&f).copied();
        if let (Some(h), Some(l), Some(f)) =
            (h.parse::<u32>().ok().and_then(p), p(c.lines), p(c.flats))
        {
            tl.colorize.insert(h, (l, f, c.gap));
        }
    }
    tl.palettes = m
        .timeline
        .palettes
        .iter()
        .map(|p| Palette {
            name: p.name.clone(),
            colours: p
                .colours
                .iter()
                .map(|c| PaletteColour {
                    name: c.name.clone(),
                    hex: c.hex.clone(),
                })
                .collect(),
        })
        .collect();
    // the tiles of the drawings just kept, read from the file (once)
    need.sort_unstable();
    need.dedup();
    need.retain(|h| !e.frames.store.file.contains_key(h));
    if !need.is_empty()
        && let Some(path) = &s.project.path
        && let Ok(bytes) = std::fs::read(path)
        && let Ok(o) = ppstudio::Opened::read(std::io::Cursor::new(bytes))
    {
        let mut t = o.tiles();
        for h in need {
            if let Ok((deflated, b)) = t.tile_stored(&h) {
                e.frames.store.file.insert(
                    h,
                    Arc::new(super::super::frames::store::FileTile {
                        deflated,
                        bytes: b.into(),
                    }),
                );
            }
        }
    }
    Some(tl)
}

/// The session's timeline put in: every scene and cut into the model (this app's own layers
/// keep their tracks where the session has none), the cut open here (still there) into the
/// sheet; the rest kept whole as it came.
fn put_timeline(e: &mut Engine, s: &mut State, tl: Timeline) {
    use super::super::frames::cuts::{Camera as Cam, CutData, SceneData};
    use super::super::frames::{Cel, Mark};
    use crate::shell::engine::sound::SoundClip;
    super::super::frames::catch_up(e, s);
    let shared: std::collections::HashSet<u32> =
        e.together.view.ids.iter().map(|(_, v)| *v).collect();
    let old = s.cuts.with_sheet(&s.sheet);
    let mark = |d: u32| tl.kinds.get(&d).map_or(Mark::None, |k| mark_of(k));
    let mut scenes: Vec<SceneData> = Vec::new();
    for (si, sc) in tl.scenes.iter().enumerate() {
        let mut cuts = Vec::new();
        for (ci, c) in sc.cuts.iter().enumerate() {
            let mut tracks: std::collections::BTreeMap<u32, Vec<Cel>> = c
                .tracks
                .iter()
                .map(|(p, ex)| {
                    let cels = ex
                        .iter()
                        .take(5000)
                        .map(|x| Cel::new(x.drawing, x.length.clamp(1, 999), mark(x.drawing)))
                        .collect();
                    (*p, cels)
                })
                .collect();
            // (this app's own layers keep theirs)
            if let Some(oc) = old.get(si).and_then(|o| o.cuts.get(ci)) {
                for (p, cels) in &oc.tracks {
                    if !shared.contains(p) && !tracks.contains_key(p) {
                        tracks.insert(*p, cels.clone());
                    }
                }
            }
            cuts.push(CutData {
                id: c.id,
                name: c.name.clone(),
                tracks,
                camera: c.camera.map(|k| Cam {
                    x: k.x,
                    y: k.y,
                    w: k.width,
                    h: k.height,
                }),
                transition: c.transition.clone(),
                transition_len: c.transition.as_ref().and(c.transition_frames),
                // (not shared: this app's own, kept from the same cut)
                camera_move: old
                    .get(si)
                    .and_then(|o| o.cuts.iter().find(|x| x.id == c.id))
                    .and_then(|x| x.camera_move.clone()),
                action: c.action.clone(),
                dialogue: c.dialogue.clone(),
                shake: c
                    .shake
                    .iter()
                    .map(|k| super::super::frames::cuts::ShakeKey {
                        frame: k[0] as u32,
                        x: k[1],
                        y: k[2],
                        zoom: k[3],
                    })
                    .collect(),
                // (camera moves and finishing aren't shared yet: this app's own, kept
                // from the same cut)
                camera_keys: old
                    .get(si)
                    .and_then(|o| o.cuts.iter().find(|x| x.id == c.id))
                    .map(|x| x.camera_keys.clone())
                    .unwrap_or_default(),
                lens: old
                    .get(si)
                    .and_then(|o| o.cuts.iter().find(|x| x.id == c.id))
                    .is_some_and(|x| x.lens),
                finish: old
                    .get(si)
                    .and_then(|o| o.cuts.iter().find(|x| x.id == c.id))
                    .and_then(|x| x.finish.clone()),
                status: c.status.clone(),
                shot_note: c.shot_note.clone(),
                assignee: c.assignee.clone(),
                due: c.due.clone(),
                shot_log: c
                    .shot_log
                    .iter()
                    .map(|(at, status, who)| ppstudio::ShotLog {
                        at: *at,
                        status: status.clone(),
                        who: who.clone(),
                    })
                    .collect(),
            });
        }
        if cuts.is_empty() {
            cuts.push(CutData {
                id: 1,
                name: "Cut 1".into(),
                ..Default::default()
            });
        }
        // the clips (their waveforms, made already, kept)
        let have: Vec<&SoundClip> = s
            .sound
            .clips
            .iter()
            .chain(old.iter().flat_map(|o| o.audio.iter()))
            .collect();
        let audio = sc
            .audio
            .iter()
            .map(|a| {
                let mut c = SoundClip {
                    name: a.name.clone(),
                    file: a.file.clone(),
                    start: a.start.round() as i64,
                    gain: (a.gain as f32).clamp(0.0, 16.0),
                    muted: a.muted,
                    frames: 0,
                    peaks: Default::default(),
                    failed: None,
                    mix: Default::default(),
                };
                if let Some(h) = have.iter().find(|h| h.file == c.file) {
                    // (the session doesn't carry the mixing yet: this app's is kept)
                    c.mix = h.mix.clone();
                    c.frames = h.frames;
                    c.peaks = h.peaks.clone();
                    c.failed = h.failed.clone();
                }
                c
            })
            .collect();
        scenes.push(SceneData {
            id: sc.id,
            name: sc.name.clone(),
            cuts,
            audio,
            markers: sc
                .markers
                .iter()
                .map(|m| ppstudio::Marker {
                    frame: m.frame,
                    label: m.label.clone(),
                    // (a session keeps a marker's frame and label: a found beat's strength
                    // stays where this app had the same marker)
                    strength: old
                        .iter()
                        .find(|o| o.id == sc.id)
                        .and_then(|o| {
                            o.markers
                                .iter()
                                .find(|x| x.frame == m.frame && x.label == m.label)
                        })
                        .and_then(|x| x.strength),
                })
                .collect(),
        });
    }
    if scenes.is_empty() {
        // (a session's timeline always has a scene: one with none keeps this app's)
        scenes = old.clone();
    }
    let was_scene = s.cuts.scene;
    if e.together.win.full_tl.is_none() {
        // (the first timeline of a session this app didn't start from its file: its first
        // cut open)
        s.cuts.scene = 0;
        s.cuts.cut = 0;
    }
    // (a three-way merge, track by track: one changed here since the session last had it
    // (a stroke's new drawing on its frame, not passed on yet) stays as it is here, and goes
    // to the session next; the rest are the session's. The whole timeline is last-writer-
    // wins otherwise, and a timeline numbered before this app's change would take it away)
    let incoming = tracks_of(&scenes);
    let mut kept = false;
    // (the tracks kept from here: (scene, cut), layer)
    let mut kept_tracks: Vec<((u32, u32), u32)> = Vec::new();
    if let Some(base) = &e.together.win.base {
        let local = tracks_of(&old);
        for sc in scenes.iter_mut() {
            for c in sc.cuts.iter_mut() {
                let key = (sc.id, c.id);
                let (Some(l), Some(b)) = (local.get(&key), base.get(&key)) else {
                    continue;
                };
                let layers: std::collections::BTreeSet<u32> =
                    l.keys().chain(b.keys()).copied().collect();
                for p in layers {
                    if l.get(&p) == b.get(&p) {
                        continue;
                    }
                    match l.get(&p) {
                        Some(t) => c.tracks.insert(p, t.clone()),
                        None => c.tracks.remove(&p),
                    };
                    kept = true;
                    kept_tracks.push((key, p));
                }
            }
        }
    }
    s.cuts.scenes = Arc::new(scenes);
    s.cuts.rev += 1;
    s.cuts.clamp();
    if s.sound.from_file || !s.cuts.open_scene().audio.is_empty() || was_scene != s.cuts.scene {
        s.sound.clips = s.cuts.open_scene().audio.clone();
        s.sound.from_file = true;
        super::super::sound::scene_changed(e, s);
    }
    let cuts = s.cuts.clone();
    cuts.unpark(&mut s.sheet);
    for t in s.sheet.tracks.iter_mut() {
        if shared.contains(&t.layer) || tl.statics.contains(&t.layer) {
            t.kind = if tl.statics.contains(&t.layer) {
                'S'
            } else {
                'C'
            };
        }
    }
    for (i, t) in s.sheet.tracks.iter().enumerate() {
        if let Some(l) = s.layers.get_mut(i) {
            l.kind = t.kind;
        }
    }
    // the drawing library, as the session has it
    s.library = tl
        .library
        .iter()
        .map(|set| crate::shell::engine::library::LibSet {
            name: set.name.clone(),
            layer: set.layer,
            items: set.items.clone(),
        })
        .collect();
    // the layers' stages, as the session has them
    s.stages = tl
        .stages
        .iter()
        .filter(|(_, st)| ppstudio::STAGES.contains(&st.as_str()))
        .map(|(l, st)| (*l, st.clone()))
        .collect();
    // colour labels and titles, as the session has them (S23-T31, T18)
    if let Some(l) = &tl.labels {
        s.labels = l
            .iter()
            .filter(|(_, n)| (1..=crate::shell::engine::labels::COUNT).contains(*n))
            .map(|(l, n)| (*l, *n))
            .collect();
        s.group_labels = tl.group_labels.clone();
        crate::shell::engine::labels::keep_active_shown(s);
    }
    if let Some(n) = &tl.label_names {
        s.label_names = if n.iter().all(|x| x.trim().is_empty()) {
            Vec::new()
        } else {
            n.clone()
        };
    }
    if let Some(t) = &tl.titles {
        s.title_anims = crate::shell::engine::titles::from_json(
            Some(&serde_json::Value::Array(t.clone())),
            Some,
        );
    }
    // a greyscale project, as the session has it
    if let Some(g) = tl.greyscale {
        s.grey.on = g;
        e.greyscale = g;
    }
    // and its tones
    s.tones = tl
        .tones
        .iter()
        .filter_map(|(l, hex)| Some((*l, tone_of_hex(hex)?)))
        .collect();
    // and its keyframes
    s.motion = tl
        .motion
        .iter()
        .map(|(l, keys)| {
            (
                *l,
                keys.iter()
                    .filter_map(|k| serde_json::from_value(k.clone()).ok())
                    .collect(),
            )
        })
        .collect();
    // and its colorize masks
    s.colorize = tl
        .colorize
        .iter()
        .map(|(h, &(lines, flats, gap))| (*h, crate::state::ColorizeMask { lines, flats, gap }))
        .collect();
    e.together.win.full_tl = Some(tl);
    let n = super::super::frames::cuts::cut_len(
        s.cuts.open_cut(),
        &super::super::frames::cuts::statics(s),
    );
    s.frames = n;
    super::super::frames::derive(s);
    super::super::frames::cuts::refresh(s);
    super::super::frames::sheet_changed(e, s);
    e.together.win.sheet_sig = sheet_sig(e, s);
    // the base: the tracks as the session sent them (not as the sheet has them now: putting
    // them in syncs the sheet with the painter, which may bring back a drawing made here)
    e.together.win.base = Some(incoming.clone());
    // a drawing on the sheet now that the session's timeline doesn't have at all (a stroke's
    // new drawing, made as this came): changed here, to go to the session next. (Once the
    // others have it, it's in their timelines: this settles, no timelines back and forth.)
    let theirs: std::collections::HashSet<u32> = incoming
        .values()
        .flat_map(|t| t.values().flatten())
        .map(|c| c.drawing)
        .collect();
    let fresh = tracks_now(s)
        .values()
        .flat_map(|t| t.values().flatten())
        .any(|c| c.drawing != 0 && !theirs.contains(&c.drawing));
    if kept || fresh {
        // (what was kept here goes to the session with the next changes)
        e.together.win.sheet_sig = e.together.win.sheet_sig.wrapping_add(1);
    }
}

/// Each cut's tracks (scene id, cut id → layer → cels).
pub type TrackBase =
    HashMap<(u32, u32), std::collections::BTreeMap<u32, Vec<super::super::frames::Cel>>>;

fn tracks_of(scenes: &[super::super::frames::cuts::SceneData]) -> TrackBase {
    scenes
        .iter()
        .flat_map(|sc| {
            sc.cuts
                .iter()
                .map(move |c| ((sc.id, c.id), c.tracks.clone()))
        })
        .collect()
}

/// The tracks as they are here now (see [`Window::base`]).
pub fn tracks_now(s: &State) -> TrackBase {
    tracks_of(&s.cuts.with_sheet(&s.sheet))
}

/// A layer's look: as the session set it, with what can change here.
fn look_of(e: &Engine, id: u32) -> Option<Look> {
    let l = e.painter.layers().iter().find(|l| l.id == id)?;
    let p = &l.props;
    let mut look = e.together.win.looks.get(&id).cloned().unwrap_or(Look {
        visible: true,
        opacity: 1.0,
        blend: "normal".into(),
        alpha_lock: false,
        clip: false,
        style: None,
    });
    look.visible = p.visible;
    if (look.opacity - p.opacity as f64).abs() > 1e-3 {
        look.opacity = p.opacity as f64;
    }
    look.alpha_lock = p.alpha_lock;
    look.clip = p.clip;
    // (a blend mode this app hasn't stays as it came)
    if brush::Blend::parse(&look.blend).is_some() {
        look.blend = p.blend.as_str().into();
    }
    Some(look)
}

/// Changes a layer's settings (not an undo step).
fn set_props(e: &mut Engine, id: u32, f: impl FnOnce(&mut brush::LayerProps)) {
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        f(&mut p);
        if p != l.props {
            e.painter.set_layer_props(id, p, false);
        }
    }
}

/// The layers following the painter now (a layer made, moved or gone).
fn layers_changed(e: &mut Engine, s: &mut State) {
    e.painter.clear_history();
    super::super::frames::sheet_changed(e, s);
    e.together.ui_dirty = true;
}

/// Answers one of the session thread's questions.
pub fn serve(e: &mut Engine, s: &mut State, r: Req) -> Resp {
    match r {
        Req::AddLayer(name, adjust) => {
            let id = e.painter.add_layer_silent(&name);
            if id != 0 {
                if let Some(a) = adjust {
                    e.together.win.adjusts.insert(id, a);
                }
                layers_changed(e, s);
            }
            Resp::U32(id)
        }
        Req::SetAdjust(id, spec) => {
            e.together.win.adjusts.insert(id, spec);
            Resp::Bool(true)
        }
        Req::MaskPacked(id) => Resp::Bytes(
            e.together
                .win
                .masks
                .get(&id)
                .cloned()
                .unwrap_or_else(|| e.painter.mask_tiles_packed(id)),
        ),
        Req::PutMask(id, packed) => {
            let ok = e.painter.put_mask_tiles(id, &packed);
            if ok {
                e.frames.gpu.forget_mask(id);
                if packed.is_empty() {
                    e.together.win.masks.remove(&id);
                } else {
                    e.together.win.masks.insert(id, packed);
                }
            }
            Resp::Bool(ok)
        }
        Req::SetLayer(id, patch) => {
            set_layer(e, id, patch);
            // (the interface's layers follow)
            super::super::frames::sheet_changed(e, s);
            e.together.ui_dirty = true;
            Resp::Unit
        }
        Req::DrawingOf(id) => {
            super::super::frames::catch_up(e, s);
            Resp::U32(e.painter.layer_drawing(id))
        }
        Req::NewDrawing => Resp::U32(e.painter.new_drawing()),
        Req::LayerOfDrawing(d) => Resp::OptU32(layer_of_drawing(e, s, d)),
        Req::Packed(d) => {
            // (the drawing whole: a GPU stroke's last tiles in)
            e.gpu_late_now();
            let exact: Vec<((i32, i32), Arc<_>)> = e
                .frames
                .store
                .exact
                .get(&d)
                .map(|m| m.iter().map(|(k, t)| (*k, t.clone())).collect())
                .unwrap_or_default();
            // (kept compressed, unchanged since: as kept, nothing rounded)
            let px = if let Some(job) = e.frames.store.job(d) {
                Pixels::Kept(job)
            } else if e.painter.has_drawing(d) {
                let keys = e.painter.drawing_tile_keys(d);
                let mut spare = brush::TileBuffers::default();
                Pixels::Painter(
                    e.painter
                        .drawing_copy_tiles(d, &keys, &mut spare)
                        .into_decoded(),
                )
            } else {
                Pixels::None
            };
            Resp::Pixels(px, exact)
        }
        Req::Put {
            d,
            set,
            clear,
            stamp,
        } => Resp::Bool(put(e, s, d, set, clear, stamp)),
        Req::Select(id) => {
            super::super::frames::catch_up(e, s);
            e.painter.set_active_layer(id);
            super::super::frames::sheet_changed(e, s);
            if let Some(i) = s.sheet.tracks.iter().position(|t| t.layer == id) {
                s.active_layer = i;
            }
            Resp::Unit
        }
        Req::RemoveLayer(id) => {
            super::super::frames::catch_up(e, s);
            let ok = e.painter.remove_layer_silent(id);
            if ok {
                layers_changed(e, s);
            }
            Resp::Bool(ok)
        }
        Req::Place(id, reference, above, group) => {
            Resp::Bool(place(e, s, id, reference, above, group))
        }
        Req::AddGroup(layer) => {
            if e.is_stroking() {
                return Resp::U32(0);
            }
            let g = e.painter.add_group(layer);
            if g != 0 {
                layers_changed(e, s);
            }
            Resp::U32(g)
        }
        Req::SetGroup(id, g) => {
            e.painter.set_group(
                id,
                &g.name,
                g.visible,
                g.opacity.clamp(0.0, 1.0) as f32,
                false,
            );
            // (its blend: from someone else's copy, kept as theirs)
            let blend = g.blend.as_deref().and_then(brush::Blend::parse);
            if e.painter
                .groups()
                .iter()
                .any(|x| x.id == id && x.blend != blend)
            {
                e.painter.set_group_blend(id, blend);
            }
            Resp::Unit
        }
        Req::SetGroupParent(id, parent) => {
            if !e.is_stroking() && e.painter.set_group_parent(id, parent) {
                layers_changed(e, s);
            }
            Resp::Unit
        }
        Req::Ungroup(id) => {
            let ok = e.painter.ungroup(id);
            if ok {
                layers_changed(e, s);
            }
            Resp::Bool(ok)
        }
        Req::MergeDown(id) => {
            super::super::frames::catch_up(e, s);
            let ok = !e.is_stroking() && e.painter.merge_down(id);
            if ok {
                layers_changed(e, s);
            }
            Resp::Bool(ok)
        }
        Req::MergeGroup(id) => {
            super::super::frames::catch_up(e, s);
            let l = if e.is_stroking() {
                0
            } else {
                e.painter.merge_group(id)
            };
            if l != 0 {
                layers_changed(e, s);
            }
            Resp::U32(l)
        }
        Req::Groups => Resp::Groups(
            e.painter
                .groups()
                .iter()
                .map(|g| PortGroup {
                    id: g.id,
                    settings: GroupSettings {
                        name: g.name.clone(),
                        visible: g.visible,
                        opacity: g.opacity as f64,
                        blend: g.blend.map(|b| b.as_str().to_string()),
                        parent: None,
                    },
                    parent: g.parent,
                })
                .collect(),
        ),
        Req::Layers => Resp::Layers(
            e.painter
                .layers()
                .iter()
                .filter(|l| !e.frames.previews.contains(&l.id))
                .map(|l| PortLayer {
                    id: l.id,
                    name: l.props.name.clone(),
                    look: look_of(e, l.id),
                    adjust: e.together.win.adjusts.get(&l.id).cloned().or_else(|| {
                        (l.props.adjust.is_some() && !l.props.adjust_spec.is_empty())
                            .then(|| l.props.adjust_spec.clone())
                    }),
                    group: l.group(),
                })
                .collect(),
        ),
        Req::Timeline => Resp::Timeline(Box::new(timeline_of(e, s))),
        Req::SetTimeline(tl) => {
            put_timeline(e, s, tl);
            Resp::Unit
        }
        Req::DrawingsOfLayer(id) => {
            ensure_full(e, s);
            let mut v: Vec<u32> = s
                .sheet
                .tracks
                .iter()
                .filter(|t| t.layer == id)
                .flat_map(|t| t.drawings())
                .collect();
            for c in s.cuts.scenes.iter().flat_map(|sc| &sc.cuts) {
                for x in c.tracks.get(&id).into_iter().flatten() {
                    if x.drawing != 0 {
                        v.push(x.drawing);
                    }
                }
            }
            if let Some(tl) = &e.together.win.full_tl {
                for m in tl.mouths.iter().filter(|m| m.layer == id) {
                    v.extend(m.shapes.values().copied().filter(|d| *d != 0));
                }
                for set in tl.library.iter().filter(|x| x.layer == id) {
                    v.extend(set.items.iter().map(|x| x.1).filter(|d| *d != 0));
                }
            }
            v.sort_unstable();
            v.dedup();
            Resp::Ids(v)
        }
        Req::NewDoc(size) => {
            let (w, h) = size.unwrap_or((e.painter.width(), e.painter.height()));
            super::super::files::new_sized(e, s, w, h);
            e.painter.track_edits(true);
            e.frames.previews.clear();
            e.together.win = Window::default();
            // (the empty layer it opens with is put aside: the shared ones are the project)
            let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
            for id in ids {
                set_props(e, id, |p| {
                    p.visible = false;
                    p.locked = true;
                });
            }
            super::super::frames::sheet_changed(e, s);
            e.together.win.sheet_sig = sheet_sig(e, s);
            Resp::Unit
        }
        Req::Doc => Resp::Doc(e.painter.width(), e.painter.height(), s.frame),
        Req::Sound(file) => {
            // the project's own sound file (as its file keeps it), with its clip's name
            let name = s
                .sound
                .clips
                .iter()
                .chain(s.cuts.scenes.iter().flat_map(|sc| sc.audio.iter()))
                .find(|c| c.file == file)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "Sound".into());
            let bytes = e.together.win.sounds.get(&file).cloned().or_else(|| {
                let entry = format!("audio/{file}");
                let src = e.files.doc.source.as_mut()?;
                if !src.has(&entry) {
                    return None;
                }
                src.entry(&entry, ppstudio::AUDIO_MAX).ok().map(Arc::new)
            });
            Resp::Sound(bytes.map(|b| (b, name)))
        }
        Req::PutSound(file, bytes) => {
            e.together.win.sounds.insert(file, bytes);
            Resp::Unit
        }
    }
}

fn set_layer(e: &mut Engine, id: u32, patch: LayerPatch) {
    if let Some(look) = &patch.look {
        // (kept as it came: given back so, but for what changes here)
        let mut keep = look.clone();
        if let Some(was) = e.together.win.looks.get(&id)
            && keep.style.is_none()
        {
            keep.style = was.style.clone();
        }
        e.together.win.looks.insert(id, keep);
    }
    set_props(e, id, |p| {
        if let Some(n) = &patch.name {
            p.name = n.chars().take(60).collect();
        }
        if let Some(l) = patch.locked {
            p.locked = l;
        }
        if let Some(v) = patch.visible {
            p.visible = v;
        }
        if let Some(look) = &patch.look {
            p.visible = look.visible;
            p.opacity = look.opacity.clamp(0.0, 1.0) as f32;
            if let Some(b) = brush::Blend::parse(&look.blend) {
                p.blend = b;
            }
            p.alpha_lock = look.alpha_lock;
            p.clip = look.clip;
        }
    });
}

fn layer_of_drawing(e: &Engine, s: &State, d: u32) -> Option<u32> {
    if d == 0 {
        return None;
    }
    if let Some(l) = e
        .painter
        .layers()
        .iter()
        .find(|l| e.painter.layer_drawing(l.id) == d)
    {
        return Some(l.id);
    }
    if let Some(t) = s
        .sheet
        .tracks
        .iter()
        .find(|t| t.cels.iter().any(|c| c.drawing == d))
    {
        return Some(t.layer);
    }
    s.cuts
        .scenes
        .iter()
        .flat_map(|sc| &sc.cuts)
        .find_map(|c| {
            c.tracks
                .iter()
                .find(|(_, ex)| ex.iter().any(|x| x.drawing == d))
                .map(|(l, _)| *l)
        })
        .or_else(|| {
            let tl = e.together.win.full_tl.as_ref()?;
            tl.mouths
                .iter()
                .find(|m| m.shapes.values().any(|x| *x == d))
                .map(|m| m.layer)
                .or_else(|| {
                    tl.library
                        .iter()
                        .find(|set| set.items.iter().any(|x| x.1 == d))
                        .map(|set| set.layer)
                })
        })
}

/// Moves a layer right above / below `reference` (0: where it is) and into a group.
fn place(e: &mut Engine, s: &mut State, id: u32, reference: u32, above: bool, group: u32) -> bool {
    if e.is_stroking() {
        return false;
    }
    super::super::frames::catch_up(e, s);
    let pos = |e: &Engine, id: u32| e.painter.layers().iter().position(|l| l.id == id);
    let Some(from) = pos(e, id) else {
        return false;
    };
    let to = match (reference, pos(e, reference)) {
        (0, _) => from,
        (_, Some(r)) => match (above, from > r) {
            (true, true) => r + 1,
            (true, false) => r,
            (false, true) => r,
            (false, false) => r.saturating_sub(1),
        },
        (_, None) => from,
    };
    let in_group = e
        .painter
        .layers()
        .get(from)
        .is_some_and(|l| l.group() == group);
    if to == from && in_group {
        return true;
    }
    let ok = e.painter.move_layer_to(id, to, group);
    if ok {
        layers_changed(e, s);
    }
    ok
}

/// Someone's tiles put in: patched into the drawing in the painter (only those that
/// changed), or into its copy kept as it came; the exact bytes kept either way.
fn put(
    e: &mut Engine,
    s: &mut State,
    d: u32,
    set: Vec<((i32, i32), brush::DecodedTile, super::port::Exact)>,
    clear: Vec<(i32, i32)>,
    stamp: Option<super::port::Stamp>,
) -> bool {
    if d == 0 {
        return false;
    }
    // drawing on that drawing now (granted to two): it goes in once the stroke ends
    if e.is_stroking() && e.painter.layer_drawing(e.painter.active_layer()) == d {
        e.together.stats.deferred += 1;
        return false;
    }
    e.together.win.last_put = Some(d);
    let n = set.len() + clear.len();
    let in_painter = e.painter.has_drawing(d);
    let kept = e.frames.store.drawings.get(&d).cloned();
    match (&kept, in_painter) {
        // kept as it came, not in the painter: changed there
        (Some(k), false) if matches!(**k, Kept::Wire(_)) => {
            let Kept::Wire(tiles) = &**k else {
                unreachable!()
            };
            let mut m: Vec<((i32, i32), super::port::Exact)> = tiles.clone();
            m.retain(|(k, _)| !clear.contains(k) && !set.iter().any(|(s, _, _)| s == k));
            m.extend(set.into_iter().map(|(k, _, x)| (k, x)));
            e.frames.store.drawings.insert(d, Arc::new(Kept::Wire(m)));
        }
        // nowhere yet: kept as it came
        (None, false) => {
            let m: Vec<((i32, i32), super::port::Exact)> =
                set.into_iter().map(|(k, _, x)| (k, x)).collect();
            e.frames.store.drawings.insert(d, Arc::new(Kept::Wire(m)));
        }
        _ => {
            if !in_painter {
                super::super::frames::load_drawings(e, &[d]);
            }
            let exact = e.frames.store.exact.entry(d).or_default();
            for k in &clear {
                exact.remove(k);
            }
            for (k, _, x) in &set {
                exact.insert(*k, x.clone());
            }
            let decoded: Vec<((i32, i32), brush::DecodedTile)> =
                set.into_iter().map(|(k, t, _)| (k, t)).collect();
            if !e.painter.patch_drawing(d, decoded, &clear) {
                return false;
            }
            e.frames.store.drawings.remove(&d);
        }
    }
    e.frames.remote_changed(d);
    let _ = s;
    if e.together.stats_on
        && let Some(st) = stamp
    {
        e.together.stats.edits.push(super::EditStat {
            kind: st.kind,
            from: st.from,
            tiles: n,
            received_ns: st.received_ns,
            applied_ns: krayumi_window::clock::now_ns(),
            sent_ns: st.sent_ns,
        });
    }
    true
}
