//! Playing heavy scenes in real time (S23-T27), and the pose test (S23-T26).
//!
//! **Fast playback.** At half or quarter quality, Play composites each frame small, off the
//! window's thread ([`super::held`]: a painter of its own, two threads, below the window),
//! in the order it plays, and keeps the pictures: playback shows a frame's picture once it's
//! made, so it doesn't composite every layer of a big canvas on time. The pictures are kept
//! by what they show (each layer's drawing and its revision, the layers' looks, the motion
//! keys): a frame nothing changed on is played from the picture made last time (on twos,
//! the two frames of a drawing share one), and a drawing painted on makes the frames that
//! show it again. Exports always composite in full; this is only how Play shows the frames.
//!
//! **The pose test.** Play can show only the keys (or keys and breakdowns): each layer holds
//! its last key (or breakdown) until the next, so the poses play at their real timing. A
//! layer with no keys marked plays as it is (a background), and a blank frame stays blank.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::super::Engine;
use super::cuts::{self, HeldPic, Source};
use super::held;
use super::sheet::{Cel, Mark};
use crate::state::State;

/// The playback qualities, and how much smaller each composites (Full: not at all, live).
pub const QUALITIES: [&str; 3] = ["Full quality", "Half quality", "Quarter quality"];
pub const SHRINK: [u32; 3] = [1, 2, 4];
/// The pose tests: everything, keys and breakdowns, keys only.
pub const POSES: [&str; 3] = ["Every frame", "Keys and breakdowns", "Keys only"];

/// "Play poses: <0–2>", "Play quality: <0–2>" (named actions: demos and practice see them).
pub const POSE_ACT: &str = "Play poses: ";
pub const QUALITY_ACT: &str = "Play quality: ";
/// (spelt out: practice checks look for them)
pub const KEYS_ONLY: &str = "Play poses: 2";
pub const HALF: &str = "Play quality: 1";

/// Carries out those. A change while playing starts the play again from here (the pictures
/// it needs are made for it).
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let (poses, v) = if let Some(v) = name.strip_prefix(POSE_ACT) {
        (true, v)
    } else if let Some(v) = name.strip_prefix(QUALITY_ACT) {
        (false, v)
    } else {
        return false;
    };
    let Ok(i) = v.trim().parse::<usize>() else {
        return true;
    };
    let i = i.min(2);
    if poses {
        s.strips.play_poses = i;
    } else {
        s.strips.play_quality = i;
    }
    if s.playing {
        e.frames.restart_play();
    }
    true
}

/// The quality playback composites at: as chosen, but a cut with finishing (S9-T04) plays
/// its finished pictures, made ahead (at half quality when Full is chosen).
pub fn play_quality(s: &State) -> usize {
    let q = s.strips.play_quality.min(2);
    if q == 0 && crate::shell::engine::finish::shows_playing(s) {
        1
    } else {
        q
    }
}

/// The most memory the pictures may take (bytes): an eighth of the computer's, at most
/// 1.5 GB, at least 256 MB.
pub fn budget() -> usize {
    let total = crate::sysmem::total().unwrap_or(8 << 30);
    (total / 8).clamp(256 << 20, 1536 << 20) as usize
}

/// The drawing a track shows on frame `f` in a pose test (`mode` 1: keys and breakdowns, 2:
/// keys): its last key at or before `f` (a blank frame: blank). None: as it is (no pose
/// test, a static layer, or no keys marked on it).
pub fn pose_drawing(cels: &[Cel], kind: char, f: u32, mode: usize) -> Option<u32> {
    if mode == 0 || kind == 'S' {
        return None;
    }
    let keeps = |m: Mark| match mode {
        2 => m == Mark::Key,
        _ => matches!(m, Mark::Key | Mark::Breakdown),
    };
    if !cels.iter().any(|c| keeps(c.mark)) {
        return None;
    }
    let mut at = 0;
    let mut i = None;
    for (k, c) in cels.iter().enumerate() {
        if f < at + c.hold {
            i = Some(k);
            break;
        }
        at += c.hold;
    }
    let i = i?;
    cels[..=i]
        .iter()
        .rev()
        .find(|c| c.drawing == 0 || keeps(c.mark))
        .map(|c| c.drawing)
        // (before the first key: as it is)
        .or(Some(cels[i].drawing))
}

/// The pose test playing now (0: none): only while playing.
pub fn pose_mode(s: &State) -> usize {
    if s.playing || s.strips.pose_demo {
        s.strips.play_poses
    } else {
        0
    }
}

/// What a frame of a cut shows (layer, drawing, …, as [`cuts::pairs_at`]), in the pose test
/// `mode`.
pub fn pairs_in(s: &State, (si, ci, f): Source, mode: usize) -> Vec<u32> {
    let mut pairs = cuts::pairs_at(s, (si, ci, f));
    if mode == 0 {
        return pairs;
    }
    let open = (si, ci) == (s.cuts.scene, s.cuts.cut);
    let cut = s.cuts.scenes.get(si).and_then(|sc| sc.cuts.get(ci));
    for (p, t) in pairs
        .chunks_mut(2)
        .zip(s.sheet.tracks.iter().filter(|t| t.layer != 0))
    {
        let cels: &[Cel] = if open {
            &t.cels
        } else {
            match cut.and_then(|c| c.tracks.get(&t.layer)) {
                Some(c) => c,
                None => continue,
            }
        };
        if let Some(d) = pose_drawing(cels, t.kind, f, mode) {
            p[1] = d;
        }
    }
    pairs
}

/// Fast playback's pictures ([`super::Frames::fast`]).
#[derive(Debug, Default)]
pub struct Fast {
    /// the pictures, by what they show
    pics: HashMap<u64, Arc<HeldPic>>,
    /// the frames playing, each with what it shows
    plan: HashMap<Source, u64>,
    /// how many different pictures the play needs
    pub total: usize,
    making: Option<held::Making>,
    /// the layers' looks, the canvas and the quality the pictures are of
    look: u64,
    bytes: usize,
}

impl Fast {
    /// The picture of a frame playing, if it's made.
    pub fn pic(&self, src: Source) -> Option<Arc<HeldPic>> {
        self.pics.get(self.plan.get(&src)?).cloned()
    }

    /// How many of the play's pictures are made.
    pub fn ready(&self) -> usize {
        let want: HashSet<&u64> = self.plan.values().collect();
        want.iter().filter(|k| self.pics.contains_key(**k)).count()
    }

    /// Pictures made meanwhile come in.
    pub fn take(&mut self) {
        let Some(m) = &self.making else {
            return;
        };
        loop {
            match m.rx.try_recv() {
                Ok((_, pic)) => {
                    self.bytes += pic.rgba.len();
                    self.pics.insert(pic.key, pic);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.making = None;
                    break;
                }
            }
        }
    }

    /// Stopped: nothing more is made (the pictures are kept for the next play).
    pub fn stop(&mut self) {
        self.making = None;
        self.plan.clear();
        self.total = 0;
    }

    /// Everything let go (another project).
    pub fn clear(&mut self) {
        *self = Fast::default();
    }
}

fn hash_of(v: &impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// Play starts: the frames it plays (`order`, as it plays them) get their pictures, those
/// not made yet made off the window's thread in that order, within [`budget`]. At full
/// quality: none (playback composites live).
pub fn begin(e: &mut Engine, s: &State, order: &[Source]) {
    let q = play_quality(s);
    if q == 0 {
        e.frames.fast.stop();
        return;
    }
    let k = SHRINK[q];
    let p = &e.painter;
    // the looks of the layers (their props as they are), the canvas, the quality
    let look = hash_of(&(
        p.layers()
            .iter()
            .map(|l| format!("{}{:?}", l.id, l.props))
            .collect::<Vec<_>>(),
        p.width(),
        p.height(),
        k,
        s.doc_id,
        // (the finishing and the layers' roles: other pictures)
        crate::shell::engine::finish::shows_playing(s).then(|| {
            format!(
                "{:?}{:?}",
                s.cuts.scenes.get(s.cuts.scene).map(|sc| sc
                    .cuts
                    .iter()
                    .map(|c| c.finish.clone())
                    .collect::<Vec<_>>()),
                s.roles
            )
        }),
    ));
    let mode = s.strips.play_poses;
    let fast = &mut e.frames.fast;
    if fast.look != look {
        fast.pics.clear();
        fast.bytes = 0;
        fast.look = look;
    }
    fast.making = None;
    fast.plan.clear();
    let mut jobs: Vec<(Source, Vec<u32>, Option<u64>)> = Vec::new();
    let mut wanted: HashSet<u64> = HashSet::new();
    for &src in order {
        let pairs = pairs_in(s, src, mode);
        let motion: Vec<String> =
            crate::shell::engine::motion::motions_in(s, (src.0, src.1), src.2)
                .iter()
                .map(|m| format!("{m:?}"))
                .collect();
        let key = hash_of(&(&pairs, e.frames.revs_sig(&pairs), motion, look));
        e.frames.fast.plan.insert(src, key);
        if wanted.insert(key) && !e.frames.fast.pics.contains_key(&key) {
            jobs.push((src, pairs, Some(key)));
        }
    }
    let fast = &mut e.frames.fast;
    fast.total = wanted.len();
    // (pictures this play doesn't show go first when there isn't room)
    let one = (p.width().div_ceil(k) * p.height().div_ceil(k) * 4) as usize;
    let room = budget();
    if fast.bytes + jobs.len() * one > room {
        fast.pics.retain(|key, _| wanted.contains(key));
        fast.bytes = fast.pics.values().map(|p| p.rgba.len()).sum();
    }
    let fits = room.saturating_sub(fast.bytes) / one.max(1);
    jobs.truncate(fits);
    e.frames.fast.making = held::start_with(e, s, jobs, Some(k));
}

/// What the canvas shows while playing fast (the picture of the frame on show, if it's
/// made), and the badge's counts.
#[derive(Debug, Clone, PartialEq)]
pub struct FastShow {
    pub pic: Option<Arc<HeldPic>>,
    /// an index into [`QUALITIES`]
    pub quality: usize,
    pub ready: usize,
    pub total: usize,
}

/// While playing: the pictures made meanwhile in, and what the canvas shows. Whether the
/// frame on show is a picture (the painter needn't show its drawings).
pub fn show_now(e: &mut Engine, s: &mut State) -> bool {
    if !s.playing || play_quality(s) == 0 {
        s.cuts.fast = None;
        return false;
    }
    e.frames.fast.take();
    // (the canvas's second picture is taken by a dissolve's held frame or a second view's
    // own frame: those play live)
    let free = s.cuts.fx.as_ref().is_none_or(|fx| fx.held.is_none())
        && crate::shell::views_ui::own_picture(s).is_none();
    let pic = e
        .frames
        .fast
        .pic((s.cuts.scene, s.cuts.cut, s.frame))
        .filter(|_| free);
    let covered = pic.is_some();
    s.cuts.fast = Some(FastShow {
        pic,
        quality: play_quality(s),
        ready: e.frames.fast.ready(),
        total: e.frames.fast.total,
    });
    covered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cel(d: u32, hold: u32, m: Mark) -> Cel {
        Cel::new(d, hold, m)
    }

    /// Done when (S23-T26): a shot with keys, breakdowns and in-betweens can be played as a
    /// keys-only pose test at the right timing.
    #[test]
    fn a_keys_only_pose_test_holds_each_key_for_its_real_time() {
        // K1 (2) i2 (2) B3 (2) i4 (2) K5 (4), a blank (2), K6 (2)
        let cels = [
            cel(1, 2, Mark::Key),
            cel(2, 2, Mark::None),
            cel(3, 2, Mark::Breakdown),
            cel(4, 2, Mark::None),
            cel(5, 4, Mark::Key),
            cel(0, 2, Mark::None),
            cel(6, 2, Mark::Key),
        ];
        let play = |mode| -> Vec<u32> {
            (0..16)
                .map(|f| pose_drawing(&cels, 'C', f, mode).unwrap_or(99))
                .collect()
        };
        assert_eq!(play(2), [1, 1, 1, 1, 1, 1, 1, 1, 5, 5, 5, 5, 0, 0, 6, 6]);
        assert_eq!(play(1), [1, 1, 1, 1, 3, 3, 3, 3, 5, 5, 5, 5, 0, 0, 6, 6]);
        assert_eq!(play(0), [99; 16], "everything: as it is");
        // a layer without keys plays as it is; a static one too
        let bg = [cel(7, 8, Mark::None), cel(8, 8, Mark::None)];
        assert_eq!(pose_drawing(&bg, 'C', 9, 2), None);
        assert_eq!(pose_drawing(&cels, 'S', 9, 2), None);
        // before the first key: as it is
        let late = [cel(9, 3, Mark::None), cel(10, 3, Mark::Key)];
        assert_eq!(pose_drawing(&late, 'C', 1, 2), Some(9));
        // past the end: nothing
        assert_eq!(pose_drawing(&cels, 'C', 40, 2), None);
    }

    #[test]
    fn the_pose_test_only_shows_while_playing() {
        let mut s = State::demo();
        s.strips.play_poses = 2;
        assert_eq!(pose_mode(&s), 0);
        s.playing = true;
        assert_eq!(pose_mode(&s), 2);
    }
}
