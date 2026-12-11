//! Animated clips (S23-T17): frames of a layer (a blink, a fire loop, a flag) turned into a
//! clip that's placed on other layers as one item, each place with its own timing: when it
//! starts, how far into the clip, how fast, and whether it loops, plays once or holds its
//! last drawing. Fixing a drawing of the clip fixes every place it's used.
//!
//! The drawing library (S15-T08) links single drawings on their own layer; a clip is a
//! timed run of them, placed anywhere. Each place is a layer of its own (so motion keys,
//! parents, opacity and blend apply to it as to any layer): its frames are copies of the
//! clip's drawings, laid out by the place's timing, and made again whenever the clip's
//! frames change (a drawing painted on, or the clip's own timing on its layer). Drawings
//! show on one layer at a time, which is why the places hold copies.
//!
//! A clip and its places are in one cut (the cut they were made in).
//!
//! Actions:
//! - `Clips: make <from> <to> <name>`: the active layer's frames `from`–`to` (0-based) as a
//!   clip
//! - `Clips: place <clip> <start>`: on a new layer, from cut frame `start`, as long as the clip
//! - `Clips: set <place> start|length|offset|speed|mode <value>` (mode: loop, once, hold)
//! - `Clips: unlink <place>` (its layer stays, with its drawings, no longer following)
//! - `Clips: delete <clip>` (its places are unlinked)

use std::collections::{BTreeSet, HashMap};

use super::Engine;
use super::frames::{self, Mark};
use crate::state::State;

pub const OPEN: &str = "Animated clips…";
pub const CLOSE: &str = "Clips: close";
pub const PREFIX: &str = "Clips: ";
/// (spelt out: practice checks look for them)
pub const MAKE: &str = "Clips: make ";
pub const PLACE: &str = "Clips: place ";
pub const SET: &str = "Clips: set ";
/// The longest a place may be (frames).
pub const MOST: u32 = 5000;

/// How a place plays past the clip's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Loop,
    Once,
    /// the last drawing stays
    Hold,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Loop, Mode::Once, Mode::Hold];

    pub fn id(self) -> &'static str {
        match self {
            Mode::Loop => "loop",
            Mode::Once => "once",
            Mode::Hold => "hold",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Loop => "Loop",
            Mode::Once => "Once",
            Mode::Hold => "Hold last",
        }
    }

    pub fn from_id(v: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.id() == v)
    }
}

/// A clip: frames `from`–`to` of a layer (the painter's id) in a cut.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimClip {
    pub id: u32,
    pub name: String,
    pub layer: u32,
    pub from: u32,
    pub to: u32,
    /// the cut it's in (its scene's id, its id: they stay when cuts are moved)
    pub cut: (u32, u32),
}

impl AnimClip {
    pub fn len(&self) -> u32 {
        self.to - self.from + 1
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

/// A place a clip is used: its own layer and timing.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipUse {
    pub clip: u32,
    /// its layer (the painter's id)
    pub layer: u32,
    /// the cut frame it starts on, and for how many frames it shows
    pub start: u32,
    pub len: u32,
    /// how far into the clip it starts (frames)
    pub offset: u32,
    /// 0.25–4 (1: as drawn)
    pub speed: f32,
    pub mode: Mode,
    /// the cut it's placed in (scene id, cut id)
    pub cut: (u32, u32),
}

impl ClipUse {
    /// The clip's frame shown on the place's frame `k` (0 = its start), for a clip `n`
    /// frames long (None: nothing, after a clip played once).
    pub fn clip_frame(&self, k: u32, n: u32) -> Option<u32> {
        if n == 0 {
            return None;
        }
        let local = self.offset as u64 + (k as f64 * self.speed as f64).floor() as u64;
        let n = n as u64;
        match self.mode {
            Mode::Loop => Some((local % n) as u32),
            Mode::Once => (local < n).then_some(local as u32),
            Mode::Hold => Some(local.min(n - 1) as u32),
        }
    }
}

/// A place as last laid out: the clip's drawing → its copy, the clip's frames, its timing.
pub type Made = (HashMap<u32, u32>, Vec<u32>, ClipUse);

/// The engine's side: each place's copies (the clip's drawing → its copy) and the clip's
/// frames they were made from.
#[derive(Debug, Default)]
pub struct ClipCopies {
    pub made: HashMap<u32, Made>,
    /// clip drawings painted on while a place's cut wasn't open (by the place's layer): its
    /// copies of them are made again when its cut opens
    pub pending: HashMap<u32, BTreeSet<u32>>,
}

/// The card's state ([`State::clips_card`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClipsCard {
    /// the clip picked in the list
    pub pick: Option<u32>,
    /// a new clip's name, as typed
    pub name: String,
}

/// The open cut (its scene's id, its id).
pub fn open_cut(s: &State) -> (u32, u32) {
    (
        s.cuts.scenes.get(s.cuts.scene).map_or(0, |sc| sc.id),
        s.cuts.open_cut().id,
    )
}

/// A layer's cels in a cut: the timeline's for the open cut, else as the cut keeps them.
fn cels_in(s: &State, cut: (u32, u32), layer: u32) -> Option<Vec<frames::Cel>> {
    if cut == open_cut(s) {
        return s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .map(|t| t.cels.clone());
    }
    let sc = s.cuts.scenes.iter().find(|sc| sc.id == cut.0)?;
    let c = sc.cuts.iter().find(|c| c.id == cut.1)?;
    c.tracks.get(&layer).cloned()
}

/// A clip's drawings, one a frame (0: no drawing on that frame), from its layer in its cut
/// (any cut: the open one's timeline, or as another cut keeps it). None: its layer or cut is
/// gone.
pub fn clip_frames(s: &State, c: &AnimClip) -> Option<Vec<u32>> {
    let mut t = frames::Track::new(c.layer, 'C');
    t.cels = cels_in(s, c.cut, c.layer)?;
    let spelt = t.spell(c.to + 1);
    Some(
        spelt[c.from as usize..=c.to as usize]
            .iter()
            .map(|x| x.0)
            .collect(),
    )
}

/// A place's frames on its layer: copies of the clip's drawings by its timing, nothing
/// before its start (or after it ends).
fn place_frames(u: &ClipUse, src: &[u32], copies: &HashMap<u32, u32>) -> Vec<(u32, Mark)> {
    let n = src.len() as u32;
    let mut v = vec![(0u32, Mark::None); (u.start + u.len) as usize];
    for k in 0..u.len {
        let d = u
            .clip_frame(k, n)
            .map(|i| src[i as usize])
            .and_then(|d| copies.get(&d).copied())
            .unwrap_or(0);
        v[(u.start + k) as usize] = (d, Mark::None);
    }
    v
}

/// A copy of drawing `d` (wherever it's kept).
fn copy_of(e: &mut Engine, d: u32) -> u32 {
    frames::load_drawings(e, &[d]);
    let c = e.painter.copy_drawing(d);
    e.frames.mark_changed(c);
    c
}

/// Lays a place's frames out again: copies of the clip's drawings that changed (or that it
/// has none of yet), then its track. Returns whether its track changed.
fn remake(e: &mut Engine, s: &mut State, u: &ClipUse, src: &[u32], edited: &BTreeSet<u32>) -> bool {
    let Some(ti) = s.sheet.tracks.iter().position(|t| t.layer == u.layer) else {
        return false;
    };
    let mut copies = e
        .clips
        .made
        .get(&u.layer)
        .map(|m| m.0.clone())
        .unwrap_or_default();
    copies.retain(|d, _| src.contains(d) && !edited.contains(d));
    for &d in src {
        if d != 0 && !copies.contains_key(&d) {
            let c = copy_of(e, d);
            copies.insert(d, c);
        }
    }
    let t = &mut s.sheet.tracks[ti];
    let before = t.cels.clone();
    t.cels.clear();
    t.unspell(&place_frames(u, src, &copies));
    let changed = t.cels != before;
    e.clips
        .made
        .insert(u.layer, (copies, src.to_vec(), u.clone()));
    changed
}

/// After opening a project: each place's copies found again from its track (so nothing is
/// made again until the clip changes).
pub fn adopt(e: &mut Engine, s: &State) {
    e.clips.made.clear();
    for u in &s.clip_uses {
        let Some(c) = s.anim_clips.iter().find(|c| c.id == u.clip) else {
            continue;
        };
        let (Some(src), Some(cels)) = (clip_frames(s, c), cels_in(s, u.cut, u.layer)) else {
            continue;
        };
        let mut t = frames::Track::new(u.layer, 'C');
        t.cels = cels;
        let spelt = t.spell(u.start + u.len);
        let mut copies = HashMap::new();
        for k in 0..u.len {
            if let Some(i) = u.clip_frame(k, src.len() as u32) {
                let (d, copy) = (src[i as usize], spelt[(u.start + k) as usize].0);
                if d != 0 && copy != 0 {
                    copies.entry(d).or_insert(copy);
                }
            }
        }
        e.clips.made.insert(u.layer, (copies, src, u.clone()));
    }
}

/// Keeps every place in step with its clip: a drawing of the clip painted on, or the clip's
/// frames changed, or the place's timing changed, lays the place out again (in the same
/// undo step as the change). Returns whether the timeline changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let edited = e.frames.take_edited();
    if s.clip_uses.is_empty() {
        return false;
    }
    let here = open_cut(s);
    let mut changed = false;
    for u in s.clip_uses.clone() {
        let Some(c) = s.anim_clips.iter().find(|c| c.id == u.clip).cloned() else {
            continue;
        };
        let Some(src) = clip_frames(s, &c) else {
            continue;
        };
        let touched: BTreeSet<u32> = src.iter().copied().filter(|d| edited.contains(d)).collect();
        if u.cut != here {
            // (laid out when its cut opens; what was painted on meanwhile is remembered)
            if !touched.is_empty() {
                e.clips.pending.entry(u.layer).or_default().extend(touched);
            }
            continue;
        }
        let mut redo = e.clips.pending.remove(&u.layer).unwrap_or_default();
        redo.extend(touched);
        let due = match e.clips.made.get(&u.layer) {
            None => true,
            Some((_, seen, was)) => *seen != src || *was != u || !redo.is_empty(),
        };
        if due {
            changed |= remake(e, s, &u, &src, &redo);
        }
    }
    if changed {
        e.frames.undo.join = true;
        frames::sync(e, s);
    }
    changed
}

fn next_id(s: &State) -> u32 {
    s.anim_clips.iter().map(|c| c.id).max().unwrap_or(0) + 1
}

/// Opens, closes or changes clips. Returns whether it was theirs.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.clips_card = Some(ClipsCard {
            pick: s.anim_clips.last().map(|c| c.id),
            name: String::new(),
        });
        return true;
    }
    if name == CLOSE {
        s.clips_card = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let w: Vec<&str> = rest.split_whitespace().collect();
    let num = |k: usize| w.get(k).and_then(|v| v.parse::<i64>().ok());
    frames::catch_up(e, s);
    match w.first().copied() {
        Some("make") => {
            let (Some(a), Some(b)) = (num(1), num(2)) else {
                return true;
            };
            let Some(t) = s.sheet.tracks.get(s.active_layer).filter(|t| t.kind == 'C') else {
                s.project.note = "Pick frames on a cel layer to make a clip.".into();
                return true;
            };
            let (from, to) = (a.min(b).max(0) as u32, a.max(b).max(0) as u32);
            let id = next_id(s);
            let named = w[3.min(w.len())..].join(" ");
            let layer_name = s
                .layers
                .get(s.active_layer)
                .map_or("Clip".to_string(), |l| l.name.clone());
            s.anim_clips.push(AnimClip {
                id,
                name: if named.trim().is_empty() {
                    format!("{layer_name} {}–{}", from + 1, to + 1)
                } else {
                    named.trim().chars().take(40).collect()
                },
                layer: t.layer,
                from,
                to,
                cut: open_cut(s),
            });
            if let Some(card) = s.clips_card.as_mut() {
                card.pick = Some(id);
                card.name.clear();
            }
            s.project.unsaved = true;
        }
        Some("place") => {
            let (Some(id), Some(start)) = (num(1), num(2)) else {
                return true;
            };
            let Some(c) = s.anim_clips.iter().find(|c| c.id as i64 == id).cloned() else {
                return true;
            };
            if clip_frames(s, &c).is_none() {
                s.project.note = "This clip's layer or cut is gone.".into();
                return true;
            }
            let n = s.clip_uses.iter().filter(|u| u.clip == c.id).count() + 1;
            let layer = e.painter.add_layer(&format!("{} {n}", c.name));
            if layer == 0 {
                return true;
            }
            frames::sync(e, s);
            s.clip_uses.push(ClipUse {
                clip: c.id,
                layer,
                start: start.clamp(0, MOST as i64) as u32,
                len: c.len(),
                offset: 0,
                speed: 1.0,
                mode: Mode::Loop,
                cut: open_cut(s),
            });
            tick(e, s);
            s.project.unsaved = true;
        }
        Some("set") => {
            let Some(k) = num(1).map(|k| k as usize) else {
                return true;
            };
            let Some(u) = s.clip_uses.get_mut(k) else {
                return true;
            };
            let v = w.get(3).copied().unwrap_or("");
            match w.get(2).copied() {
                Some("start") => {
                    if let Ok(x) = v.parse::<i64>() {
                        u.start = x.clamp(0, MOST as i64) as u32;
                    }
                }
                Some("length") => {
                    if let Ok(x) = v.parse::<i64>() {
                        u.len = x.clamp(1, MOST as i64) as u32;
                    }
                }
                Some("offset") => {
                    if let Ok(x) = v.parse::<i64>() {
                        u.offset = x.clamp(0, MOST as i64) as u32;
                    }
                }
                Some("speed") => {
                    if let Ok(x) = v.parse::<f32>()
                        && x.is_finite()
                    {
                        u.speed = x.clamp(0.25, 4.0);
                    }
                }
                Some("mode") => {
                    if let Some(m) = Mode::from_id(v) {
                        u.mode = m;
                    }
                }
                _ => {}
            }
            tick(e, s);
            s.project.unsaved = true;
        }
        Some("unlink") => {
            if let Some(k) = num(1).map(|k| k as usize)
                && k < s.clip_uses.len()
            {
                let u = s.clip_uses.remove(k);
                e.clips.made.remove(&u.layer);
                s.project.unsaved = true;
            }
        }
        Some("delete") => {
            if let Some(id) = num(1) {
                s.anim_clips.retain(|c| c.id as i64 != id);
                let gone: Vec<u32> = s
                    .clip_uses
                    .iter()
                    .filter(|u| u.clip as i64 == id)
                    .map(|u| u.layer)
                    .collect();
                s.clip_uses.retain(|u| u.clip as i64 != id);
                for l in gone {
                    e.clips.made.remove(&l);
                }
                if let Some(card) = s.clips_card.as_mut()
                    && card.pick.is_some_and(|p| p as i64 == id)
                {
                    card.pick = s.anim_clips.last().map(|c| c.id);
                }
                s.project.unsaved = true;
            }
        }
        _ => {}
    }
    true
}

/// The clips and places as the project keeps them (`extra.animClips`, `extra.clipUses`),
/// by the file's layer ids.
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<serde_json::Value> {
    if s.anim_clips.is_empty() {
        return None;
    }
    let clips: Vec<serde_json::Value> = s
        .anim_clips
        .iter()
        .filter_map(|c| {
            Some(serde_json::json!({
                "id": c.id, "name": c.name, "layer": fid(c.layer)?,
                "from": c.from, "to": c.to, "sceneId": c.cut.0, "cutId": c.cut.1,
            }))
        })
        .collect();
    let uses: Vec<serde_json::Value> = s
        .clip_uses
        .iter()
        .filter_map(|u| {
            Some(serde_json::json!({
                "clip": u.clip, "layer": fid(u.layer)?, "start": u.start, "length": u.len,
                "offset": u.offset, "speed": u.speed, "mode": u.mode.id(),
                "sceneId": u.cut.0, "cutId": u.cut.1,
            }))
        })
        .collect();
    Some(serde_json::json!({ "clips": clips, "uses": uses }))
}

/// Read back (by the painter's ids for the file's).
pub fn from_json(
    v: Option<&serde_json::Value>,
    layer: impl Fn(u64) -> Option<u32>,
) -> (Vec<AnimClip>, Vec<ClipUse>) {
    let Some(v) = v else {
        return Default::default();
    };
    let u32_of =
        |x: &serde_json::Value, k: &str| x.get(k).and_then(|v| v.as_u64()).map(|v| v as u32);
    let clips: Vec<AnimClip> = v
        .get("clips")
        .and_then(|c| c.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let (from, to) = (u32_of(x, "from")?, u32_of(x, "to")?);
                    Some(AnimClip {
                        id: u32_of(x, "id")?,
                        name: x.get("name")?.as_str()?.to_string(),
                        layer: layer(x.get("layer")?.as_u64()?)?,
                        from: from.min(to),
                        to: to.max(from),
                        cut: (
                            u32_of(x, "sceneId").unwrap_or(0),
                            u32_of(x, "cutId").unwrap_or(0),
                        ),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let uses = v
        .get("uses")
        .and_then(|c| c.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let clip = u32_of(x, "clip")?;
                    clips.iter().any(|c| c.id == clip).then_some(())?;
                    Some(ClipUse {
                        clip,
                        layer: layer(x.get("layer")?.as_u64()?)?,
                        start: u32_of(x, "start")?.min(MOST),
                        len: u32_of(x, "length")?.clamp(1, MOST),
                        offset: u32_of(x, "offset").unwrap_or(0).min(MOST),
                        speed: x
                            .get("speed")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(1.0)
                            .clamp(0.25, 4.0) as f32,
                        mode: x
                            .get("mode")
                            .and_then(|v| v.as_str())
                            .and_then(Mode::from_id)
                            .unwrap_or(Mode::Loop),
                        cut: (
                            u32_of(x, "sceneId").unwrap_or(0),
                            u32_of(x, "cutId").unwrap_or(0),
                        ),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (clips, uses)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(start: u32, offset: u32, speed: f32, mode: Mode) -> ClipUse {
        ClipUse {
            clip: 1,
            layer: 9,
            start,
            len: 20,
            offset,
            speed,
            mode,
            cut: (0, 0),
        }
    }

    #[test]
    fn a_place_plays_its_clip_by_its_own_timing() {
        let u = place(0, 0, 1.0, Mode::Loop);
        let f: Vec<_> = (0..8).map(|k| u.clip_frame(k, 6).unwrap()).collect();
        assert_eq!(f, [0, 1, 2, 3, 4, 5, 0, 1]);
        let u = place(0, 2, 1.0, Mode::Loop);
        assert_eq!(u.clip_frame(0, 6), Some(2));
        let u = place(0, 0, 0.5, Mode::Loop);
        let f: Vec<_> = (0..4).map(|k| u.clip_frame(k, 6).unwrap()).collect();
        assert_eq!(f, [0, 0, 1, 1], "half speed: each drawing twice");
        let u = place(0, 0, 1.0, Mode::Once);
        assert_eq!(u.clip_frame(5, 6), Some(5));
        assert_eq!(u.clip_frame(6, 6), None);
        let u = place(0, 0, 2.0, Mode::Hold);
        assert_eq!(u.clip_frame(9, 6), Some(5));
    }

    #[test]
    fn a_places_frames_are_copies_laid_out_from_its_start() {
        let u = ClipUse {
            len: 4,
            ..place(2, 1, 1.0, Mode::Loop)
        };
        let src = [10, 11, 12];
        let copies: HashMap<u32, u32> = [(10, 100), (11, 101), (12, 102)].into();
        let v: Vec<u32> = place_frames(&u, &src, &copies)
            .iter()
            .map(|x| x.0)
            .collect();
        assert_eq!(v, [0, 0, 101, 102, 100, 101]);
    }

    /// A drawing whose only paint is pixel (`k`, 0), opaque: which drawing it is shows there.
    fn marked(w: u32, h: u32, k: u32, red: u8) -> Vec<u8> {
        let mut px = vec![0u8; (w * h * 4) as usize];
        let o = (k * 4) as usize;
        px[o..o + 4].copy_from_slice(&[red, 0, 0, 255]);
        px
    }

    #[test]
    fn a_fire_loop_placed_three_times_plays_out_of_step_and_follows_its_fixes() {
        use crate::shell::engine::frames::Cel;
        use std::time::Instant;
        let (w, h) = (64, 32);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        // six flame drawings on the first layer, on ones
        let src: Vec<u32> = (0..6)
            .map(|k| {
                let d = e.painter.new_drawing();
                assert!(e.painter.put_drawing(d, &marked(w, h, k, 200)));
                d
            })
            .collect();
        s.active_layer = 0;
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[0].cels = src.iter().map(|d| Cel::new(*d, 1, Mark::None)).collect();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        assert!(apply(&mut e, &mut s, &format!("{MAKE}0 5 Fire")));
        let id = s.anim_clips[0].id;
        for (k, off) in [0, 2, 4].into_iter().enumerate() {
            assert!(apply(&mut e, &mut s, &format!("{PLACE}{id} 0")));
            assert!(apply(&mut e, &mut s, &format!("{SET}{k} offset {off}")));
            assert!(apply(&mut e, &mut s, &format!("{SET}{k} length 12")));
        }
        e.tick(&mut s, Instant::now());
        assert_eq!(s.clip_uses.len(), 3);
        // which of the clip's drawings each place shows on a frame (through its copies)
        let shows = |e: &Engine, s: &State, u: &ClipUse, f: u32| -> u32 {
            let t = s.sheet.tracks.iter().find(|t| t.layer == u.layer).unwrap();
            let copy = t.drawing_at(f);
            let (copies, _, _) = &e.clips.made[&u.layer];
            *copies.iter().find(|(_, c)| **c == copy).expect("a copy").0
        };
        for f in 0..12 {
            let seen: Vec<u32> = s.clip_uses.iter().map(|u| shows(&e, &s, u, f)).collect();
            for (k, off) in [0u32, 2, 4].into_iter().enumerate() {
                assert_eq!(
                    seen[k],
                    src[((f + off) % 6) as usize],
                    "place {k} on frame {f}"
                );
            }
            assert!(
                seen[0] != seen[1] && seen[1] != seen[2],
                "out of step on frame {f}"
            );
        }
        // one drawing of the clip fixed: every place shows the fix
        // (as a stroke does: on its frame, painted on its layer, an undo step)
        let fixed = src[3];
        let l0 = s.anim_clips[0].layer;
        s.active_layer = s.sheet.tracks.iter().position(|t| t.layer == l0).unwrap();
        assert!(e.apply(&mut s, &crate::state::Action::GoToFrame(3)));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layer_drawing(l0), fixed);
        assert!(e.painter.replace_layer_rgba(l0, &marked(w, h, 3, 90), true));
        for _ in 0..3 {
            e.tick(&mut s, Instant::now());
        }
        for u in s.clip_uses.clone() {
            let (copies, _, _) = &e.clips.made[&u.layer];
            let c = copies[&fixed];
            let px = e.drawing_rgba(c);
            assert_eq!(
                &px[12..16],
                &[90, 0, 0, 255],
                "place on layer {} follows",
                u.layer
            );
            // and its track shows that copy where the clip's frame 3 falls
            let t = s.sheet.tracks.iter().find(|t| t.layer == u.layer).unwrap();
            let f = (3 + 6 - u.offset) % 6;
            assert_eq!(t.drawing_at(f), c);
        }
        // kept with the project and read back by the file's ids
        let v = to_json(&s, Some).unwrap();
        let (clips, uses) = from_json(Some(&v), |f| Some(f as u32));
        assert_eq!(clips, s.anim_clips);
        assert_eq!(uses, s.clip_uses);
    }

    #[test]
    fn a_clip_is_placed_in_another_cut_and_catches_up_when_its_cut_opens() {
        use crate::shell::engine::frames::Cel;
        use crate::shell::engine::frames::cuts::ops;
        use crate::state::Action;
        use std::time::Instant;
        let (w, h) = (64, 32);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        let src: Vec<u32> = (0..6)
            .map(|k| {
                let d = e.painter.new_drawing();
                assert!(e.painter.put_drawing(d, &marked(w, h, k, 200)));
                d
            })
            .collect();
        s.active_layer = 0;
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[0].cels = src.iter().map(|d| Cel::new(*d, 1, Mark::None)).collect();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        let l0 = s.sheet.tracks[0].layer;
        assert!(apply(&mut e, &mut s, &format!("{MAKE}0 5 Fire")));
        let id = s.anim_clips[0].id;
        let (sc, c0) = (s.cuts.scene, s.cuts.cut);
        // a new cut, and the clip placed there
        let go = |e: &mut Engine, s: &mut State, cut: usize| {
            assert!(e.apply(
                s,
                &Action::Other(format!("{}{} {sc} {cut}", ops::PREFIX, ops::GO))
            ));
            for _ in 0..3 {
                e.tick(s, Instant::now());
            }
        };
        assert!(e.apply(
            &mut s,
            &Action::Other(format!("{}{} {sc} {c0}", ops::PREFIX, ops::NEW_CUT))
        ));
        for _ in 0..3 {
            e.tick(&mut s, Instant::now());
        }
        let c1 = (0..s.cuts.open_scene().cuts.len())
            .find(|c| *c != c0)
            .unwrap();
        go(&mut e, &mut s, c1);
        assert_ne!(open_cut(&s), s.anim_clips[0].cut, "in another cut");
        assert!(apply(&mut e, &mut s, &format!("{PLACE}{id} 0")));
        e.tick(&mut s, Instant::now());
        let u = s.clip_uses[0].clone();
        assert_eq!(u.cut, open_cut(&s));
        let copy3 = e.clips.made[&u.layer].0[&src[3]];
        let shown = |s: &State| {
            s.sheet
                .tracks
                .iter()
                .find(|t| t.layer == u.layer)
                .unwrap()
                .drawing_at(3)
        };
        assert_eq!(shown(&s), copy3, "the clip's frame 4 on frame 4");
        // back in the clip's cut, one of its drawings fixed (as a stroke does)
        go(&mut e, &mut s, c0);
        s.active_layer = s.sheet.tracks.iter().position(|t| t.layer == l0).unwrap();
        assert!(e.apply(&mut s, &Action::GoToFrame(3)));
        e.tick(&mut s, Instant::now());
        assert!(e.painter.replace_layer_rgba(l0, &marked(w, h, 3, 90), true));
        for _ in 0..3 {
            e.tick(&mut s, Instant::now());
        }
        // the place's cut opened again: it caught up
        go(&mut e, &mut s, c1);
        let fresh = e.clips.made[&u.layer].0[&src[3]];
        assert_ne!(fresh, copy3, "made again");
        assert_eq!(shown(&s), fresh);
        assert_eq!(&e.drawing_rgba(fresh)[12..16], &[90, 0, 0, 255]);
    }
}
