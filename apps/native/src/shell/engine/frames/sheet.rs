//! The exposure sheet: each layer's cels (a drawing held for some frames, with its mark),
//! as the interface shows it and the engine plays it. Plain data and the edits on it; the
//! engine ([`super`]) keeps the painter's layers and drawings in step.
//!
//! A track's cels follow each other from frame 1 with no gaps: an empty exposure is a cel
//! with drawing 0 (a blank frame). Frames after a track's last cel show nothing on it. The
//! cut is as long as its longest cel layer; a static layer shows its first drawing all cut long
//! (its other exposures kept, as the current app keeps them).

use std::collections::BTreeMap;

use crate::state::{ColourStatus, State};

/// How a drawing is marked in the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mark {
    #[default]
    None,
    Key,
    Breakdown,
    InBetween,
}

/// A drawing exposed for `hold` frames (drawing 0: a blank frame).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cel {
    pub drawing: u32,
    pub hold: u32,
    pub mark: Mark,
}

impl Cel {
    pub const fn new(drawing: u32, hold: u32, mark: Mark) -> Cel {
        Cel {
            drawing,
            hold,
            mark,
        }
    }
}

/// A range of frames, both ends in (as chosen: `from` may be after `to`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRange {
    pub from: u32,
    pub to: u32,
}

impl FrameRange {
    /// The same frames, first to last.
    pub fn clean(self) -> FrameRange {
        FrameRange {
            from: self.from.min(self.to),
            to: self.from.max(self.to),
        }
    }

    pub fn contains(self, f: u32) -> bool {
        let r = self.clean();
        f >= r.from && f <= r.to
    }

    /// How many frames (never 0: both ends are in).
    #[allow(clippy::len_without_is_empty)]
    pub fn len(self) -> u32 {
        let r = self.clean();
        r.to - r.from + 1
    }
}

/// One layer's exposures.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// the painter's layer (0 until the engine has made it)
    pub layer: u32,
    /// 'C': a drawing per exposure; 'S': one drawing all cut long
    pub kind: char,
    /// 0–1, as the panel's slider sets it
    pub opacity: f32,
    pub cels: Vec<Cel>,
}

impl Track {
    pub fn new(layer: u32, kind: char) -> Track {
        Track {
            layer,
            kind,
            opacity: 1.0,
            cels: Vec::new(),
        }
    }

    /// Where the last cel ends (a frame count).
    pub fn end(&self) -> u32 {
        self.cels.iter().map(|c| c.hold).sum()
    }

    /// Each cel with its first frame (0-based).
    pub fn spans(&self) -> Vec<(u32, Cel)> {
        let mut at = 0;
        self.cels
            .iter()
            .map(|c| {
                let s = (at, *c);
                at += c.hold;
                s
            })
            .collect()
    }

    pub fn start_of(&self, i: usize) -> u32 {
        self.cels[..i.min(self.cels.len())]
            .iter()
            .map(|c| c.hold)
            .sum()
    }

    /// The cel exposed on `frame` and its first frame.
    pub fn at(&self, frame: u32) -> Option<(usize, u32)> {
        let mut at = 0;
        for (i, c) in self.cels.iter().enumerate() {
            if frame < at + c.hold {
                return Some((i, at));
            }
            at += c.hold;
        }
        None
    }

    /// The drawing exposed on `frame` (0: none). A static layer shows its first drawing all
    /// cut long (`staticDrawing`: its other exposures are kept, as the current app keeps them).
    pub fn drawing_at(&self, frame: u32) -> u32 {
        if self.kind == 'S' {
            return self.static_drawing();
        }
        self.at(frame).map_or(0, |(i, _)| self.cels[i].drawing)
    }

    /// A static layer's drawing: its first (0: none yet).
    pub fn static_drawing(&self) -> u32 {
        self.cels
            .iter()
            .find(|c| c.drawing != 0)
            .map_or(0, |c| c.drawing)
    }

    /// Gives a static layer its drawing for the cut, in place of its first one (none yet: on
    /// the exposure of frame 0), as the current app's `setStaticDrawing`.
    pub fn set_static_drawing(&mut self, d: u32) {
        if let Some(c) = self.cels.iter_mut().find(|c| c.drawing != 0) {
            c.drawing = d;
        } else if let Some(c) = self.cels.first_mut() {
            c.drawing = d;
        } else {
            self.cels.push(Cel::new(d, 1, Mark::None));
        }
    }

    /// The drawings in the order they first show (no blanks, each once).
    pub fn drawings(&self) -> Vec<u32> {
        // (a set alongside: a track of hundreds of drawings stays linear)
        let mut seen = std::collections::HashSet::with_capacity(self.cels.len());
        let mut v: Vec<u32> = Vec::new();
        for c in &self.cels {
            if c.drawing != 0 && seen.insert(c.drawing) {
                v.push(c.drawing);
            }
        }
        v
    }

    /// Each drawing's number on the track (1, 2… in the order they first show): one pass,
    /// for labelling every cel.
    pub fn drawing_numbers(&self) -> std::collections::HashMap<u32, usize> {
        self.drawings()
            .into_iter()
            .enumerate()
            .map(|(i, d)| (d, i + 1))
            .collect()
    }

    /// The first frame a drawing shows on.
    pub fn first_frame_of(&self, drawing: u32) -> Option<u32> {
        self.spans()
            .into_iter()
            .find(|(_, c)| c.drawing == drawing)
            .map(|(a, _)| a)
    }

    /// A blank cel so the track reaches `frame`.
    fn pad_to(&mut self, frame: u32) {
        let end = self.end();
        if frame > end {
            match self.cels.last_mut() {
                Some(c) if c.drawing == 0 => c.hold += frame - end,
                _ => self.cels.push(Cel::new(0, frame - end, Mark::None)),
            }
        }
    }

    /// Put `cel` in after the exposure on `frame`, the later ones moving along; on a blank
    /// frame it goes on that frame, into the blank (the later cels keep their frames while
    /// the blank lasts). Returns its first frame.
    pub fn insert_after(&mut self, frame: u32, cel: Cel) -> u32 {
        let cel = Cel {
            hold: cel.hold.max(1),
            ..cel
        };
        match self.at(frame) {
            Some((i, start)) if self.cels[i].drawing == 0 => {
                let blank = self.cels[i];
                let before = frame - start;
                let hold = cel.hold.min(blank.hold - before);
                let after = blank.hold - before - hold;
                let mut put = Vec::new();
                if before > 0 {
                    put.push(Cel::new(0, before, Mark::None));
                }
                put.push(Cel { hold, ..cel });
                if after > 0 {
                    put.push(Cel::new(0, after, Mark::None));
                }
                self.cels.splice(i..=i, put);
                frame
            }
            Some((i, start)) => {
                self.cels.insert(i + 1, cel);
                start + self.cels[i].hold
            }
            None => {
                self.pad_to(frame);
                self.cels.push(cel);
                frame
            }
        }
    }

    /// The exposure on `frame` held `hold` frames (the later ones move). False if there is
    /// none there.
    pub fn set_hold(&mut self, frame: u32, hold: u32) -> bool {
        let Some((i, _)) = self.at(frame) else {
            return false;
        };
        self.cels[i].hold = hold.max(1);
        true
    }

    /// One more frame on `frame`: its exposure is held one longer; past the end, blank
    /// frames up to it.
    pub fn insert_frame(&mut self, frame: u32) {
        match self.at(frame) {
            Some((i, _)) => self.cels[i].hold += 1,
            None => self.pad_to(frame + 1),
        }
    }

    /// One more frame of what's held at `frame` (F5); past the end, the last drawing is held
    /// up to it (as Animate's Insert Frame).
    pub fn extend_frame(&mut self, frame: u32) {
        let end = self.end();
        match (self.at(frame), self.cels.last_mut()) {
            (Some((i, _)), _) => {
                self.cels[i].hold = (self.cels[i].hold + 1).min(Track::HOLD_MAX);
            }
            (None, Some(last)) => last.hold = (last.hold + frame + 1 - end).min(Track::HOLD_MAX),
            (None, None) => self.pad_to(frame + 1),
        }
    }

    /// A new key at `frame` (F6, F7): the exposure there split, its second part showing the
    /// drawing `make` gives (made from the one held there; 0 for none). On a key already it
    /// goes in on the next frame, as Animate's: a held key is split there, a one-frame key
    /// gets a new frame after it. Past the end, the last drawing is held up to it. Returns
    /// the frame the new key starts on.
    pub fn insert_key(&mut self, frame: u32, mut make: impl FnMut(u32) -> u32) -> u32 {
        let end = self.end();
        if frame >= end {
            let from = self.cels.last().map_or(0, |c| c.drawing);
            match self.cels.last_mut() {
                Some(last) if frame > end => {
                    last.hold = (last.hold + frame - end).min(Track::HOLD_MAX)
                }
                None if frame > 0 => self.cels.push(Cel::new(0, frame, Mark::None)),
                _ => {}
            }
            self.cels.push(Cel::new(make(from), 1, Mark::Key));
            return self.end() - 1;
        }
        let Some((i, start)) = self.at(frame) else {
            return frame;
        };
        let c = self.cels[i];
        if start == frame {
            // on a key: the next frame
            let rest = c.hold - 1;
            self.cels[i].hold = 1;
            let hold = rest.max(1);
            self.cels
                .insert(i + 1, Cel::new(make(c.drawing), hold, Mark::Key));
            return frame + 1;
        }
        let rest = c.hold - (frame - start);
        self.cels[i].hold = frame - start;
        self.cels
            .insert(i + 1, Cel::new(make(c.drawing), rest, Mark::Key));
        frame
    }

    /// The key at `frame` taken away (Shift+F6): the drawing before it holds on over its
    /// frames (the first one: an empty cel). False when no drawing starts here, or the hold
    /// would be longer than the longest.
    pub fn clear_key(&mut self, frame: u32) -> bool {
        let Some((i, start)) = self.at(frame) else {
            return false;
        };
        if start != frame || self.cels[i].drawing == 0 {
            return false;
        }
        if i == 0 {
            self.cels[0].drawing = 0;
            self.cels[0].mark = Mark::None;
            return true;
        }
        if self.cels[i - 1].hold + self.cels[i].hold > Track::HOLD_MAX {
            return false;
        }
        self.cels[i - 1].hold += self.cels[i].hold;
        self.cels.remove(i);
        true
    }

    /// One frame less on `frame`: its exposure is held one shorter (gone at 0).
    pub fn remove_frame(&mut self, frame: u32) -> bool {
        let Some((i, _)) = self.at(frame) else {
            return false;
        };
        if self.cels[i].hold > 1 {
            self.cels[i].hold -= 1;
        } else {
            self.cels.remove(i);
        }
        true
    }

    /// The exposure on `frame` held over the blank after it, or to the cut's end when it's
    /// the last; else one frame longer.
    pub fn extend_hold(&mut self, frame: u32, cut: u32) -> bool {
        let Some((i, start)) = self.at(frame) else {
            return false;
        };
        if i + 1 < self.cels.len() && self.cels[i + 1].drawing == 0 {
            let blank = self.cels.remove(i + 1);
            self.cels[i].hold += blank.hold;
        } else if i + 1 == self.cels.len() && start + self.cels[i].hold < cut {
            self.cels[i].hold = cut - start;
        } else {
            self.cels[i].hold += 1;
        }
        true
    }

    // ---- frame tools on a range (the current app's `frametools.ts`) ----
    //
    // They work frame by frame (the track spelled out as the drawing on each frame, with its
    // mark) and write the track back as exposures, so a range can start or end in the
    // middle of a held drawing. Paste and cycles reuse the same drawings; duplicate makes
    // new ones.

    /// The drawing and mark on each frame (drawing 0: blank), at least `len` frames.
    pub fn spell(&self, len: u32) -> Vec<(u32, Mark)> {
        let mut out = Vec::new();
        for c in &self.cels {
            for _ in 0..c.hold {
                out.push((c.drawing, c.mark));
            }
        }
        while (out.len() as u32) < len {
            out.push((0, Mark::None));
        }
        out
    }

    /// Frames back into exposures (a drawing on frames in a row is one exposure, with the
    /// first frame's mark); trailing blanks dropped.
    pub fn unspell(&mut self, frames: &[(u32, Mark)]) {
        let mut cels: Vec<Cel> = Vec::new();
        for &(d, m) in frames {
            match cels.last_mut() {
                Some(last) if last.drawing == d => last.hold += 1,
                _ => cels.push(Cel::new(d, 1, if d == 0 { Mark::None } else { m })),
            }
        }
        while cels.last().is_some_and(|c| c.drawing == 0) {
            cels.pop();
        }
        self.cels = cels;
    }

    /// The drawings on frames `r` (a clip to paste).
    pub fn copy_frames(&self, r: FrameRange) -> Vec<(u32, Mark)> {
        let r = r.clean();
        self.spell(r.to + 1)[r.from as usize..=r.to as usize].to_vec()
    }

    /// `clip` put in before frame `at` (the later frames move along).
    pub fn paste_frames(&mut self, at: u32, clip: &[(u32, Mark)]) {
        if clip.is_empty() {
            return;
        }
        let mut f = self.spell(at);
        let at = at as usize;
        f.splice(at..at, clip.iter().copied());
        self.unspell(&f);
    }

    /// Frames `r` again right after them as new drawings (`copy` makes one from a drawing,
    /// 0 if it can't: the drawing is reused; one drawing twice in the range is copied once).
    /// Returns where the copy starts.
    pub fn duplicate_frames(&mut self, r: FrameRange, mut copy: impl FnMut(u32) -> u32) -> u32 {
        let r = r.clean();
        let mut made = std::collections::HashMap::new();
        let clip: Vec<(u32, Mark)> = self
            .copy_frames(r)
            .into_iter()
            .map(|(d, m)| {
                if d == 0 {
                    return (0, m);
                }
                let n = *made.entry(d).or_insert_with(|| match copy(d) {
                    0 => d,
                    n => n,
                });
                (n, m)
            })
            .collect();
        self.paste_frames(r.to + 1, &clip);
        r.to + 1
    }

    /// Frames `r` played backwards.
    pub fn reverse_frames(&mut self, r: FrameRange) {
        let r = r.clean();
        let mut f = self.spell(r.to + 1);
        f[r.from as usize..=r.to as usize].reverse();
        self.unspell(&f);
    }

    /// Frames `r` repeated `times` more times right after them, the same drawings: a loop
    /// (A B C A B C) or back and forth (A B C B A B C), each drawing held as it was.
    pub fn cycle_frames(&mut self, r: FrameRange, times: u32, back_and_forth: bool) {
        let r = r.clean();
        let once = self.copy_frames(r);
        if times < 1 || once.iter().all(|&(d, _)| d == 0) {
            return;
        }
        let unit: Vec<(u32, Mark)> = if back_and_forth {
            // the exposures between the ends, backwards, then all of them again
            let mut ex: Vec<((u32, Mark), u32)> = Vec::new();
            for &f in &once {
                match ex.last_mut() {
                    Some((g, n)) if g.0 == f.0 => *n += 1,
                    _ => ex.push((f, 1)),
                }
            }
            let mid: Vec<_> = if ex.len() > 2 {
                ex[1..ex.len() - 1].iter().rev().cloned().collect()
            } else {
                Vec::new()
            };
            mid.iter()
                .chain(ex.iter())
                .flat_map(|&(f, n)| std::iter::repeat_n(f, n as usize))
                .collect()
        } else {
            once
        };
        let more: Vec<(u32, Mark)> = (0..times.min(99)).flat_map(|_| unit.clone()).collect();
        self.paste_frames(r.to + 1, &more);
    }

    /// The frames the exposure on `frame` covers (none past the end).
    pub fn exposure_range(&self, frame: u32) -> Option<FrameRange> {
        self.at(frame).map(|(i, start)| FrameRange {
            from: start,
            to: start + self.cels[i].hold - 1,
        })
    }

    /// `drawing` (0: an empty cel) exposed from `frame`, as the exposure sheet writes it (the
    /// current app's `setKey`): over the rest of the exposure that was there; past the
    /// end, blank frames up to it and the drawing for one frame.
    pub fn set_key(&mut self, frame: u32, drawing: u32) {
        let mut f = self.spell(0);
        let fi = frame as usize;
        if fi >= f.len() {
            f.resize(fi, (0, Mark::None));
            f.push((drawing, Mark::None));
        } else {
            let old = f[fi].0;
            let end = self
                .at(frame)
                .map_or(fi + 1, |(i, start)| (start + self.cels[i].hold) as usize);
            let mark = f[fi].1;
            let mut k = fi;
            while k < end && f[k].0 == old {
                f[k] = (drawing, if drawing == old { mark } else { Mark::None });
                k += 1;
            }
        }
        self.unspell(&f);
    }

    /// The longest hold (the current app's `HOLD_MAX`).
    pub const HOLD_MAX: u32 = 999;

    /// Cel `i` moved to place `to` in the order (dragged), blanks side by side made one.
    pub fn move_cel(&mut self, i: usize, to: usize) {
        if i == to || i >= self.cels.len() {
            return;
        }
        let c = self.cels.remove(i);
        self.cels.insert(to.min(self.cels.len()), c);
        let mut k = self.cels.len();
        while k > 1 {
            k -= 1;
            if self.cels[k].drawing == 0 && self.cels[k - 1].drawing == 0 {
                let h = self.cels[k].hold;
                self.cels[k - 1].hold += h;
                self.cels.remove(k);
            }
        }
        // (and none left at the end, as the current app's `merge`)
        while self.cels.last().is_some_and(|c| c.drawing == 0) {
            self.cels.pop();
        }
    }

    /// Where cel `i` dragged `by` frames lands in the order, as the current app drops it:
    /// before or after the exposure the frame it reached is in, by which half.
    /// Several exposures (`picked`, any order) moved together, in their order, the first of
    /// them to place `to` among the others (an index once they're taken out). Returns
    /// their places after.
    pub fn move_cels(&mut self, picked: &[usize], to: usize) -> Vec<usize> {
        let mut idx: Vec<usize> = picked
            .iter()
            .copied()
            .filter(|&i| i < self.cels.len())
            .collect();
        idx.sort_unstable();
        idx.dedup();
        if idx.is_empty() {
            return Vec::new();
        }
        let moving: Vec<Cel> = idx.iter().map(|&i| self.cels[i]).collect();
        for &i in idx.iter().rev() {
            self.cels.remove(i);
        }
        let at = to.min(self.cels.len());
        self.cels.splice(at..at, moving.iter().copied());
        (at..at + moving.len()).collect()
    }

    /// Where exposures (`picked`) dragged `by` frames land: past the others' end, on the very
    /// frame reached, with an empty stretch (`pad` frames) before them; otherwise the place
    /// among the others nearest ([`Track::drop_place_of`]), no pad. (Let go far along a row,
    /// a drawing stays there: it used to go back to the row's start, 12-21.)
    pub fn drop_at(&self, picked: &[usize], by: i64) -> (usize, u32) {
        let Some(&first) = picked.iter().filter(|&&i| i < self.cels.len()).min() else {
            return (0, 0);
        };
        let target = (self.start_of(first) as i64 + by).max(0) as u32;
        let (others, end) = self
            .cels
            .iter()
            .enumerate()
            .filter(|(i, _)| !picked.contains(i))
            .fold((0usize, 0u32), |(n, e), (_, c)| (n + 1, e + c.hold));
        if target >= end {
            return (others, target - end);
        }
        (self.drop_place_of(picked, by), 0)
    }

    /// [`Track::move_cels`] to where [`Track::drop_at`] lands them, the empty stretch put
    /// before them (or added to an empty one there), empties side by side made one. Returns
    /// their places after.
    pub fn move_cels_by(&mut self, picked: &[usize], by: i64) -> Vec<usize> {
        let (to, pad) = self.drop_at(picked, by);
        let mut now = self.move_cels(picked, to);
        let Some(&at) = now.first() else {
            return now;
        };
        if pad > 0 {
            if at > 0 && self.cels[at - 1].drawing == 0 {
                self.cels[at - 1].hold += pad;
            } else {
                self.cels.insert(at, Cel::new(0, pad, Mark::None));
                for i in &mut now {
                    *i += 1;
                }
            }
        }
        // (empties left side by side where the block was: one; none at the end)
        let mut k = self.cels.len();
        while k > 1 {
            k -= 1;
            if self.cels[k].drawing == 0 && self.cels[k - 1].drawing == 0 {
                let h = self.cels[k].hold;
                self.cels[k - 1].hold += h;
                self.cels.remove(k);
                for i in &mut now {
                    if *i > k {
                        *i -= 1;
                    }
                }
            }
        }
        while self.cels.last().is_some_and(|c| c.drawing == 0) {
            self.cels.pop();
        }
        now
    }

    /// Where a block of exposures (`picked`) dragged `by` frames lands: the place among the
    /// others nearest its first one's new start (each other's middle decides).
    pub fn drop_place_of(&self, picked: &[usize], by: i64) -> usize {
        let Some(&first) = picked.iter().min() else {
            return 0;
        };
        let target = self.start_of(first) as i64 + by;
        let mut to = 0;
        let mut f = 0i64;
        for (i, c) in self.cels.iter().enumerate() {
            if picked.contains(&i) {
                continue;
            }
            if (target as f32) < f as f32 + c.hold as f32 / 2.0 {
                break;
            }
            f += c.hold as i64;
            to += 1;
        }
        to
    }

    pub fn drop_place(&self, i: usize, by: i64) -> usize {
        let n = self.cels.len();
        if n == 0 {
            return 0;
        }
        let target = (self.start_of(i) as i64 + by).max(0) as u32;
        let at = self.at(target);
        let mut to = at.map_or(n - 1, |(k, _)| k);
        if let Some((k, start)) = at {
            let half = start as f32 + self.cels[k].hold as f32 / 2.0;
            if to > i && (target as f32) < half {
                to -= 1;
            }
            if to < i && (target as f32) >= half {
                to += 1;
            }
        }
        to.min(n - 1)
    }

    /// The exposures in the opposite order.
    pub fn reverse(&mut self) {
        self.cels.reverse();
    }

    /// Every exposure held `n` frames.
    pub fn retime(&mut self, n: u32) {
        for c in &mut self.cels {
            c.hold = n.max(1);
        }
    }

    pub fn set_mark(&mut self, frame: u32, mark: Mark) -> bool {
        let Some((i, _)) = self.at(frame) else {
            return false;
        };
        self.cels[i].mark = mark;
        true
    }
}

/// A drawing's small picture for the strips (straight RGBA8, `w` × `h`).
#[derive(Clone, PartialEq)]
pub struct Thumb {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Thumb({}×{})", self.w, self.h)
    }
}

/// The cut's exposure sheet as the interface shows it (in [`State::sheet`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    /// a track per layer, in the order of [`State::layers`] (top first)
    pub tracks: Vec<Track>,
    /// each drawing's state in the Colour workspace
    pub status: BTreeMap<u32, ColourStatus>,
    /// a key drawing's timing chart to the next key (S8-T01, `engine::spacing`): the
    /// in-betweens' places, 0–1 of the way
    pub charts: BTreeMap<u32, Vec<f32>>,
    /// each drawing's small picture (the engine keeps them up to date)
    pub thumbs: BTreeMap<u32, Thumb>,
    /// playback's loop range (first and last frame, 0-based), if one is set
    pub loop_range: Option<(u32, u32)>,
    /// the demo's drawings are painted when the engine starts
    pub demo: bool,
}

impl Sheet {
    /// The design's example cut: Clean, Tie-down, Rough and a static Background (drawings
    /// numbered across the cut, the painter's ids).
    pub fn demo() -> Sheet {
        use Mark::{Breakdown as B, Key as K, None as N};
        let track = |kind: char, cels: &[(u32, u32, Mark)]| Track {
            layer: 0,
            kind,
            opacity: 1.0,
            cels: cels.iter().map(|&(d, h, m)| Cel::new(d, h, m)).collect(),
        };
        let status = [
            ColourStatus::Done,
            ColourStatus::Done,
            ColourStatus::Done,
            ColourStatus::Flatted,
            ColourStatus::Flatted,
        ];
        Sheet {
            tracks: vec![
                track(
                    'C',
                    &[
                        (1, 6, K),
                        (2, 6, N),
                        (3, 6, B),
                        (4, 6, K),
                        (5, 8, N),
                        (6, 16, K),
                    ],
                ),
                track('C', &[(7, 12, K), (8, 12, N), (9, 24, K)]),
                track('C', &[(10, 12, N), (11, 12, N), (12, 12, N), (13, 12, N)]),
                track('S', &[(14, 48, N)]),
            ],
            status: (1..).zip(status).collect(),
            charts: BTreeMap::new(),
            thumbs: BTreeMap::new(),
            loop_range: None,
            demo: true,
        }
    }

    pub fn max_drawing(&self) -> u32 {
        self.tracks
            .iter()
            .flat_map(|t| t.cels.iter().map(|c| c.drawing))
            .max()
            .unwrap_or(0)
    }
}

/// What the interface reads from the sheet, made to follow it: a track per layer, each
/// layer's kind, the cut's length, static layers all cut long, the current frame inside the
/// cut, and the active layer's drawings (`drawings`, `drawing`, `to_colour`).
pub fn derive(s: &mut State) {
    let n = s.layers.len();
    while s.sheet.tracks.len() < n {
        let kind = s.layers[s.sheet.tracks.len()].kind;
        s.sheet.tracks.push(Track::new(0, kind));
    }
    s.sheet.tracks.truncate(n);
    // the cut: its longest cel layer (a cut with none keeps its length); a layer made static
    // keeps its exposures (it shows its first drawing all cut long)
    for (l, t) in s.layers.iter().zip(s.sheet.tracks.iter_mut()) {
        t.kind = l.kind;
    }
    let longest = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind != 'S')
        .map(Track::end)
        .max()
        .unwrap_or(0);
    if longest > 0 {
        s.frames = longest;
    }
    s.frames = s.frames.max(1);
    s.frame = s.frame.min(s.frames - 1);
    s.active_layer = s.active_layer.min(n.saturating_sub(1));
    let Some(t) = s.sheet.tracks.get(s.active_layer) else {
        s.drawings = 0;
        s.drawing = 0;
        s.to_colour.clear();
        return;
    };
    let ds = t.drawings();
    // the drawing on this frame, or the last one before it (a blank frame)
    let here = t.drawing_at(s.frame);
    let shown = if here != 0 {
        here
    } else {
        t.spans()
            .into_iter()
            .filter(|(a, c)| *a <= s.frame && c.drawing != 0)
            .map(|(_, c)| c.drawing)
            .next_back()
            .unwrap_or(0)
    };
    s.drawings = ds.len() as u32;
    s.drawing = ds.iter().position(|d| *d == shown).unwrap_or(0) as u32;
    s.to_colour = ds
        .iter()
        .map(|d| s.sheet.status.get(d).copied().unwrap_or(ColourStatus::ToDo))
        .collect();
}

#[cfg(test)]
mod tests {
    #[test]
    fn picked_cels_move_together_in_order() {
        let mut t = Track::new(1, 'C');
        for d in 1..=5 {
            t.cels.push(Cel::new(d, 1, Mark::None));
        }
        let order = |t: &Track| t.cels.iter().map(|c| c.drawing).collect::<Vec<_>>();
        assert_eq!(t.move_cels(&[3, 1], 0), vec![0, 1]);
        assert_eq!(order(&t), [2, 4, 1, 3, 5]);
        assert_eq!(t.move_cels(&[0, 1], 3), vec![3, 4]);
        assert_eq!(order(&t), [1, 3, 5, 2, 4]);
        // dragged: past the others' middles
        assert_eq!(t.drop_place_of(&[0, 1], 3), 3, "to the end");
        assert_eq!(t.drop_place_of(&[3, 4], -3), 0, "to the start");
        assert_eq!(t.drop_place_of(&[3, 4], 0), 3, "where they are");
    }

    #[test]
    fn f5_f6_f7_and_shift_f6_as_animate_does() {
        let mut t = Track::new(1, 'C');
        t.cels.push(Cel::new(1, 4, Mark::Key));
        let copy = |d: u32| if d == 0 { 0 } else { d + 100 };
        // F6 inside the hold: split there
        assert_eq!(t.insert_key(2, copy), 2);
        assert_eq!(
            t.cels
                .iter()
                .map(|c| (c.drawing, c.hold))
                .collect::<Vec<_>>(),
            [(1, 2), (101, 2)]
        );
        // on a key: the next frame
        assert_eq!(t.insert_key(2, copy), 3);
        assert_eq!(
            t.cels
                .iter()
                .map(|c| (c.drawing, c.hold))
                .collect::<Vec<_>>(),
            [(1, 2), (101, 1), (201, 1)]
        );
        // Shift+F6: the key before holds over it
        assert!(t.clear_key(3));
        assert!(!t.clear_key(3), "no key starts there now");
        assert_eq!(
            t.cels
                .iter()
                .map(|c| (c.drawing, c.hold))
                .collect::<Vec<_>>(),
            [(1, 2), (101, 2)]
        );
        // F5 inside, and past the end (the last drawing reaches it)
        t.extend_frame(0);
        assert_eq!(t.cels[0].hold, 3);
        t.extend_frame(8);
        assert_eq!(t.end(), 9);
        assert_eq!(t.cels[1].hold, 6);
        // F7 past the end: the last drawing held up to it, then a blank key
        assert_eq!(t.insert_key(11, |_| 7), 11);
        assert_eq!(t.cels.last().map(|c| (c.drawing, c.hold)), Some((7, 1)));
        assert_eq!(t.end(), 12);
        // an empty track: an empty cel up to it
        let mut e = Track::new(2, 'C');
        assert_eq!(e.insert_key(3, |_| 9), 3);
        assert_eq!(
            e.cels
                .iter()
                .map(|c| (c.drawing, c.hold))
                .collect::<Vec<_>>(),
            [(0, 3), (9, 1)]
        );
    }

    use super::*;

    // ---- the frame tools, as the current app's frametools.test.ts ----

    /// drawings A=1, B=2, C=3: A×2, B, C×2
    fn abc() -> Track {
        t(&[(1, 2), (2, 1), (3, 2)])
    }

    fn drawings(t: &Track) -> Vec<u32> {
        t.spell(0).into_iter().map(|(d, _)| d).collect()
    }

    fn range(from: u32, to: u32) -> FrameRange {
        FrameRange { from, to }
    }

    #[test]
    fn spelled_out_and_back() {
        assert_eq!(drawings(&abc()), [1, 1, 2, 3, 3]);
        assert_eq!(t(&[]).spell(2).len(), 2);
        let mut u = t(&[]);
        let f: Vec<(u32, Mark)> = [1, 1, 0, 0, 2, 0]
            .iter()
            .map(|&d| (d, Mark::None))
            .collect();
        u.unspell(&f);
        let got: Vec<(u32, u32)> = u.cels.iter().map(|c| (c.drawing, c.hold)).collect();
        assert_eq!(got, [(1, 2), (0, 2), (2, 1)]);
    }

    #[test]
    fn copy_and_paste_frames_even_mid_hold() {
        let mut a = abc();
        let clip = a.copy_frames(range(1, 2)); // A's second frame, B
        assert_eq!(clip.iter().map(|f| f.0).collect::<Vec<_>>(), [1, 2]);
        a.paste_frames(5, &clip);
        assert_eq!(drawings(&a), [1, 1, 2, 3, 3, 1, 2]);
        // past the end: blank frames fill the gap
        let mut u = t(&[]);
        u.paste_frames(2, &[(7, Mark::None)]);
        assert_eq!(drawings(&u), [0, 0, 7]);
    }

    #[test]
    fn duplicated_frames_are_new_drawings_each_copied_once() {
        let mut a = t(&[(1, 1), (2, 1), (1, 1)]);
        let mut next = 10;
        let mut made = Vec::new();
        let at = a.duplicate_frames(range(0, 2), |d| {
            made.push(d);
            next += 1;
            next - 1
        });
        assert_eq!(at, 3);
        assert_eq!(made, [1, 2]);
        assert_eq!(drawings(&a), [1, 2, 1, 10, 11, 10]);
    }

    #[test]
    fn reversed_range_either_way_round() {
        let mut a = abc();
        a.reverse_frames(range(0, 4));
        assert_eq!(drawings(&a), [3, 3, 2, 1, 1]);
        a.reverse_frames(range(3, 2));
        assert_eq!(drawings(&a), [3, 3, 1, 2, 1]);
    }

    #[test]
    fn cycles_loop_and_back_and_forth_keeping_holds() {
        let mut l = abc();
        l.cycle_frames(range(0, 4), 2, false);
        assert_eq!(drawings(&l), [1, 1, 2, 3, 3, 1, 1, 2, 3, 3, 1, 1, 2, 3, 3]);
        let mut p = abc();
        p.cycle_frames(range(0, 4), 1, true);
        assert_eq!(drawings(&p), [1, 1, 2, 3, 3, 2, 1, 1, 2, 3, 3]);
        let mut e = t(&[]);
        e.cycle_frames(range(0, 3), 3, false);
        assert!(e.cels.is_empty());
    }

    #[test]
    fn a_dragged_cel_lands_as_in_the_current_app() {
        // A×2, B, C×2: B dragged 2 frames right lands after C
        let mut a = abc();
        assert_eq!(a.drop_place(1, 2), 2);
        a.move_cel(1, 2);
        assert_eq!(drawings(&a), [1, 1, 3, 3, 2]);
        // A dragged 1 frame right (into B's first half): stays
        let a = abc();
        assert_eq!(a.drop_place(0, 1), 0);
        // C dragged far left lands first
        let mut a = abc();
        a.move_cel(2, a.drop_place(2, -9));
        assert_eq!(drawings(&a), [3, 3, 1, 1, 2]);
        // blanks meeting become one
        let mut b = t(&[(1, 1), (0, 2), (2, 1), (0, 1), (3, 1)]);
        b.move_cel(2, 4);
        let got: Vec<(u32, u32)> = b.cels.iter().map(|c| (c.drawing, c.hold)).collect();
        assert_eq!(got, [(1, 1), (0, 3), (3, 1), (2, 1)]);
    }

    #[test]
    fn the_exposure_sheet_writes_a_key_over_the_rest_of_the_hold() {
        // A×2, B, C×2: 2 written on A's second frame takes the rest of A
        let mut a = abc();
        a.set_key(1, 2);
        assert_eq!(drawings(&a), [1, 2, 2, 3, 3]);
        // an empty cel on C's first frame: C's two frames blank, then trimmed off the end
        a.set_key(3, 0);
        assert_eq!(drawings(&a), [1, 2, 2]);
        // past the end: blanks, then the drawing for one frame
        a.set_key(6, 4);
        assert_eq!(drawings(&a), [1, 2, 2, 0, 0, 0, 4]);
    }

    #[test]
    fn marks_travel_with_their_frames() {
        let mut a = t(&[]);
        a.cels = vec![Cel::new(1, 2, Mark::Key), Cel::new(2, 1, Mark::Breakdown)];
        a.reverse_frames(range(0, 2));
        let got: Vec<(u32, Mark)> = a.cels.iter().map(|c| (c.drawing, c.mark)).collect();
        assert_eq!(got, [(2, Mark::Breakdown), (1, Mark::Key)]);
        assert_eq!(a.exposure_range(2), Some(range(1, 2)));
        assert_eq!(a.exposure_range(9), None);
    }

    fn t(cels: &[(u32, u32)]) -> Track {
        Track {
            layer: 1,
            kind: 'C',
            opacity: 1.0,
            cels: cels
                .iter()
                .map(|&(d, h)| Cel::new(d, h, Mark::None))
                .collect(),
        }
    }
    fn holds(t: &Track) -> Vec<(u32, u32)> {
        t.cels.iter().map(|c| (c.drawing, c.hold)).collect()
    }

    #[test]
    fn cels_follow_each_other_and_edits_move_the_later_ones() {
        let mut a = t(&[(1, 6), (2, 6), (3, 6)]);
        assert_eq!(a.end(), 18);
        assert_eq!(a.at(7), Some((1, 6)));
        assert_eq!(a.drawing_at(17), 3);
        assert_eq!(a.drawing_at(18), 0, "past the end: nothing");
        // a new drawing after the exposure on frame 8 (drawing 2): it starts at 12
        assert_eq!(a.insert_after(8, Cel::new(4, 2, Mark::None)), 12);
        assert_eq!(holds(&a), [(1, 6), (2, 6), (4, 2), (3, 6)]);
        // holds
        assert!(a.set_hold(0, 3));
        a.insert_frame(3);
        assert!(a.remove_frame(4));
        assert!(a.remove_frame(9)); // drawing 4: 2 → 1
        assert_eq!(holds(&a), [(1, 3), (2, 6), (4, 1), (3, 6)]);
        assert!(a.remove_frame(9), "held 1: the cel goes");
        assert_eq!(holds(&a), [(1, 3), (2, 6), (3, 6)]);
        a.reverse();
        assert_eq!(holds(&a), [(3, 6), (2, 6), (1, 3)]);
        a.retime(2);
        assert_eq!(a.end(), 6);
    }

    #[test]
    fn blanks_fill_in_and_extend() {
        let mut a = t(&[(1, 2), (0, 6), (2, 2)]);
        // into the blank on frame 4: from frame 4, the later cel stays at frame 8
        assert_eq!(a.insert_after(4, Cel::new(5, 2, Mark::None)), 4);
        assert_eq!(holds(&a), [(1, 2), (0, 2), (5, 2), (0, 2), (2, 2)]);
        assert_eq!(a.first_frame_of(2), Some(8));
        // extend hold: over the blank after it
        assert!(a.extend_hold(4, 20));
        assert_eq!(holds(&a), [(1, 2), (0, 2), (5, 4), (2, 2)]);
        // the last one: to the cut's end
        assert!(a.extend_hold(9, 20));
        assert_eq!(a.end(), 20);
        // past the end: padded with a blank
        let mut b = t(&[(1, 2)]);
        assert_eq!(b.insert_after(5, Cel::new(2, 1, Mark::None)), 5);
        assert_eq!(holds(&b), [(1, 2), (0, 3), (2, 1)]);
        assert_eq!(b.drawings(), [1, 2]);
    }

    #[test]
    fn derive_follows_the_sheet() {
        let mut s = State::demo();
        derive(&mut s);
        assert_eq!(s.frames, 48);
        assert_eq!(s.drawings, 6, "Clean's six drawings");
        assert_eq!(s.drawing, 2, "frame 15 is Clean's drawing 3");
        assert_eq!(s.to_colour.len(), 6);
        // a longer Clean makes the cut longer; the static Background's track stays as it is
        s.sheet.tracks[0].set_hold(0, 10);
        derive(&mut s);
        assert_eq!(s.frames, 52);
        assert_eq!(s.sheet.tracks[3].cels[0].hold, 48);
        assert_eq!(s.sheet.tracks[3].drawing_at(51), 14, "shown all cut long");
        // static: its exposures kept, its first drawing shown on every frame
        let was = s.sheet.tracks[1].cels.clone();
        s.layers[1].kind = 'S';
        derive(&mut s);
        assert_eq!(s.sheet.tracks[1].cels, was);
        assert_eq!(s.sheet.tracks[1].drawing_at(40), 7, "its first drawing");
        // made a cel layer again: it animates as it did
        s.layers[1].kind = 'C';
        derive(&mut s);
        assert_eq!(s.sheet.tracks[1].drawing_at(40), 9);
    }

    /// Let go far along the row, a drawing stays where it was let go (12-21: it went back to
    /// the row's start); among the others it still takes its place in the order.
    #[test]
    fn a_drawing_let_go_past_the_end_stays_there() {
        let mut t = Track::new(1, 'C');
        t.cels = vec![Cel::new(1, 11, Mark::Key)];
        // dragged 18 frames on: an empty stretch of 18, then the drawing, on frame 19
        assert_eq!(t.drop_at(&[0], 18), (0, 18));
        assert_eq!(t.move_cels_by(&[0], 18), vec![1]);
        assert_eq!(
            t.cels,
            vec![Cel::new(0, 18, Mark::None), Cel::new(1, 11, Mark::Key)]
        );
        assert_eq!(t.start_of(1), 18);
        // two drawings, the first dragged past the second's end: a gap, then it
        let mut t = Track::new(1, 'C');
        t.cels = vec![Cel::new(1, 4, Mark::Key), Cel::new(2, 4, Mark::Key)];
        let now = t.move_cels_by(&[0], 10);
        assert_eq!(
            t.cels,
            vec![
                Cel::new(2, 4, Mark::Key),
                Cel::new(0, 6, Mark::None),
                Cel::new(1, 4, Mark::Key)
            ]
        );
        assert_eq!(now, vec![2]);
        assert_eq!(t.start_of(2), 10);
        // dragged back into the row: its place in the order, no gap
        let now = t.move_cels_by(&[2], -10);
        assert_eq!(now, vec![0]);
        assert_eq!(
            t.cels,
            vec![Cel::new(1, 4, Mark::Key), Cel::new(2, 4, Mark::Key)]
        );
    }
}
