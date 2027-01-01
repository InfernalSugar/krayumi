//! Re-time a range (S23-T14): frames `a`–`b` of one layer or of every layer stretched or
//! squeezed to a new length. The drawings keep their order and are spaced evenly over the
//! new length; motion keys, bone poses, sync markers and the exposure sheet's notes in the
//! range move with them, and everything after the range moves along by the difference.
//! One undo step.
//!
//! "Keep keys on their frames": the drawings marked Key stay on the frames they're on (as
//! long as they still fit), and only the drawings between them are spaced out again.

use super::{Cel, Mark, Track};
use crate::shell::engine::Engine;
use crate::state::State;

/// Opens the card for the picked frames (else the cel under the playhead).
pub const OPEN: &str = "Re-time…";
/// "Re-time: <from> <to> <new length> <layer|all> <even|keys>" (frames 0-based, both ends in).
pub const PREFIX: &str = "Re-time: ";
/// (not "Re-time: …": closing isn't re-timing, for the practice task's check)
pub const CLOSE: &str = "Re-time close";
/// The longest a range may become (frames).
pub const MOST: u32 = 2000;

/// The card's state ([`State::retime`]).
#[derive(Debug, Clone, PartialEq)]
pub struct RetimeUi {
    /// the range as picked (0-based, both ends in)
    pub from: u32,
    pub to: u32,
    /// the new length, as typed
    pub len: String,
    /// every layer (else only the active one)
    pub all: bool,
    /// keys stay on their frames
    pub keep_keys: bool,
    /// why the last try changed nothing ("": none)
    pub error: String,
}

impl RetimeUi {
    pub fn old_len(&self) -> u32 {
        self.to - self.from + 1
    }

    /// The new length typed, if it's one (1 to [`MOST`]).
    pub fn new_len(&self) -> Option<u32> {
        self.len
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=MOST).contains(n))
    }

    /// The action that re-times as the card says.
    pub fn action(&self) -> Option<String> {
        let n = self.new_len()?;
        Some(format!(
            "{PREFIX}{} {} {n} {} {}",
            self.from,
            self.to,
            if self.all { "all" } else { "layer" },
            if self.keep_keys { "keys" } else { "even" }
        ))
    }
}

/// Where frame `f` goes when `a`–`b` (both in, `old` = b − a + 1 frames) becomes `new`
/// frames long: before the range it stays; inside it's scaled (or stays, with `keep`, as far
/// as it fits); after it, it moves along by the difference.
pub fn map_frame(f: u32, a: u32, old: u32, new: u32, keep: bool) -> u32 {
    if f < a {
        return f;
    }
    let b = a + old - 1;
    if f > b {
        return (f as i64 + new as i64 - old as i64).max(a as i64) as u32;
    }
    let off = f - a;
    let to = if keep {
        off
    } else {
        ((off as f64) * new as f64 / old as f64).round() as u32
    };
    a + to.min(new - 1)
}

/// A track's cels with frames `a`–`b` re-timed to `new` frames (`keep`: its keys stay put).
/// A range past the track's end only re-times what the track has there.
pub fn retime_cels(cels: &[Cel], a: u32, b: u32, new: u32, keep: bool) -> Vec<Cel> {
    let end: u32 = cels.iter().map(|c| c.hold).sum();
    let old = b - a + 1;
    if a >= end || new == 0 {
        return cels.to_vec();
    }
    // this track's part of the range, and its share of the new length
    let b_here = b.min(end - 1);
    let old_here = b_here - a + 1;
    let new_here = if b_here == b {
        new
    } else {
        (((old_here as f64) * new as f64 / old as f64).round() as u32).max(1)
    };
    // the cels split at a and b + 1: before, inside (with their first frame within), after;
    // a split cel's pieces are joined again afterwards
    let mut before: Vec<Cel> = Vec::new();
    let mut inside: Vec<(u32, Cel)> = Vec::new();
    let mut after: Vec<Cel> = Vec::new();
    let mut at = 0u32;
    for c in cels {
        let (s, e) = (at, at + c.hold);
        at = e;
        let lo = s.max(a);
        let hi = e.min(b_here + 1);
        if s < a {
            before.push(Cel::new(c.drawing, a.min(e) - s, c.mark));
        }
        if lo < hi {
            // (a piece split off a cel that started before keeps no mark of its own)
            let mark = if s < a { Mark::None } else { c.mark };
            inside.push((lo - a, Cel::new(c.drawing, hi - lo, mark)));
        }
        if e > b_here + 1 {
            let from = s.max(b_here + 1);
            let mark = if s <= b_here { Mark::None } else { c.mark };
            after.push(Cel::new(c.drawing, e - from, mark));
        }
    }
    let starts = new_starts(&inside, old_here, new_here, keep);
    let mut mid: Vec<Cel> = Vec::new();
    for (k, (i, st)) in starts.iter().enumerate() {
        let next = starts.get(k + 1).map_or(new_here, |x| x.1);
        let c = inside[*i].1;
        mid.push(Cel::new(c.drawing, next - st, c.mark));
    }
    mid.retain(|c| c.hold > 0);
    let mut out = before;
    let joins = [out.len(), out.len() + mid.len()];
    out.extend(mid);
    out.extend(after);
    cap_holds(join_pieces(out, joins))
}

/// Holds longer than a cel may be ([`Track::HOLD_MAX`]) split into several of the same
/// drawing (the mark on the first).
fn cap_holds(cels: Vec<Cel>) -> Vec<Cel> {
    let mut out = Vec::with_capacity(cels.len());
    for c in cels {
        let mut left = c.hold;
        let mut first = true;
        while left > 0 {
            let h = left.min(Track::HOLD_MAX);
            out.push(Cel::new(
                c.drawing,
                h,
                if first { c.mark } else { Mark::None },
            ));
            left -= h;
            first = false;
        }
    }
    out
}

/// The new first frame of each cel kept (index into `inside`, frame within the range),
/// first to last, each at least a frame after the one before. Too many cels for the frames:
/// some in-betweens are left out (keys and breakdowns last).
fn new_starts(inside: &[(u32, Cel)], old: u32, new: u32, keep: bool) -> Vec<(usize, u32)> {
    if inside.is_empty() {
        return Vec::new();
    }
    let scale = |p: u32| ((p as f64) * new as f64 / old as f64).round() as u32;
    // anchors: (index, new start) — the first cel, and with `keep` each key that still fits
    let mut anchors: Vec<(usize, u32)> = vec![(0, 0)];
    if keep {
        for (i, (p, c)) in inside.iter().enumerate().skip(1) {
            if c.mark == Mark::Key && *p < new {
                anchors.push((i, *p));
            }
        }
    }
    let mut starts: Vec<(usize, u32)> = Vec::new();
    for (k, &(i0, s0)) in anchors.iter().enumerate() {
        let (i1, s1) = anchors.get(k + 1).copied().unwrap_or((inside.len(), new));
        let n = (i1 - i0) as u32;
        if keep {
            // the drawings between two keys spaced evenly between them
            for j in 0..n {
                let st = s0 + ((j as f64) * (s1 - s0) as f64 / n as f64).round() as u32;
                starts.push((i0 + j as usize, st.min(new - 1)));
            }
        } else {
            for (i, (p, _)) in inside.iter().enumerate().take(i1).skip(i0) {
                starts.push((i, scale(*p).min(new - 1)));
            }
        }
    }
    // each one at least a frame after the one before: where two land together, the one that
    // matters more stays (a key over a breakdown over the rest; else the first)
    let rank = |m: Mark| match m {
        Mark::Key => 3,
        Mark::Breakdown => 2,
        Mark::None => 1,
        Mark::InBetween => 0,
    };
    let mut kept: Vec<(usize, u32)> = Vec::new();
    for (i, st) in starts {
        let n = kept.len();
        match kept.last_mut() {
            // (the range's first drawing always stays first)
            Some(last) if st <= last.1 => {
                if n > 1 && rank(inside[i].1.mark) > rank(inside[last.0].1.mark) {
                    last.0 = i;
                }
            }
            _ => kept.push((i, st)),
        }
    }
    kept
}

/// Pieces of one cel split at the range's ends joined again (where they still touch).
fn join_pieces(cels: Vec<Cel>, at: [usize; 2]) -> Vec<Cel> {
    let mut out: Vec<Cel> = Vec::with_capacity(cels.len());
    for (i, c) in cels.into_iter().enumerate() {
        if at.contains(&i)
            && i > 0
            && let Some(last) = out.last_mut()
            && last.drawing == c.drawing
            && c.mark == Mark::None
        {
            last.hold += c.hold;
            continue;
        }
        out.push(c);
    }
    out
}

/// Frames (as given, with their values) re-timed: each frame mapped, two landing on one
/// frame keep the first.
fn retime_keyed<T>(v: &mut Vec<T>, frame: impl Fn(&mut T) -> &mut u32, map: &dyn Fn(u32) -> u32) {
    for k in v.iter_mut() {
        let f = frame(k);
        *f = map(*f);
    }
    let mut seen = std::collections::BTreeSet::new();
    v.retain_mut(|k| seen.insert(*frame(k)));
}

/// Carries out "Re-time: …". Whether it changed anything.
pub fn apply(_e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == CLOSE {
        s.retime = None;
        return true;
    }
    if name == OPEN {
        open(s);
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let parts: Vec<&str> = rest.split_whitespace().collect();
    let num = |i: usize| parts.get(i).and_then(|x| x.parse::<u32>().ok());
    let (Some(a), Some(b), Some(new)) = (num(0), num(1), num(2)) else {
        return false;
    };
    let all = parts.get(3) == Some(&"all");
    let keep = parts.get(4) == Some(&"keys");
    let (a, b) = (a.min(b), a.max(b));
    if new == 0 || new > MOST {
        return false;
    }
    let done = retime(s, a, b, new, all, keep);
    if done {
        s.retime = None;
    } else if let Some(r) = &mut s.retime {
        r.error = "Nothing to change there: try another length, or Every layer.".into();
    }
    done
}

/// Opens the card on the picked frames of the active layer, else its cel under the playhead.
pub fn open(s: &mut State) {
    let li = s.active_layer;
    let picked = s
        .strips
        .range
        .filter(|(l, _)| *l == li)
        .map(|(_, r)| r.clean());
    let r = picked.or_else(|| {
        s.sheet
            .tracks
            .get(li)
            .and_then(|t| t.exposure_range(s.frame))
    });
    let (from, to) = r.map_or((s.frame, s.frame), |r| (r.from, r.to));
    s.retime = Some(RetimeUi {
        from,
        to,
        len: (to - from + 1).to_string(),
        all: false,
        keep_keys: false,
        error: String::new(),
    });
}

/// Re-times frames `a`–`b` (0-based, both in) to `new` frames on the active layer (`all`:
/// every cel layer). Whether anything changed.
pub fn retime(s: &mut State, a: u32, b: u32, new: u32, all: bool, keep: bool) -> bool {
    let old = b - a + 1;
    let li = s.active_layer;
    let layers: Vec<usize> = s
        .sheet
        .tracks
        .iter()
        .enumerate()
        .filter(|(i, t)| t.kind != 'S' && (all || *i == li))
        .map(|(i, _)| i)
        .collect();
    if layers.is_empty() {
        return false;
    }
    let mut changed = false;
    let mut ids = Vec::new();
    for i in layers {
        let t: &mut Track = &mut s.sheet.tracks[i];
        let now = retime_cels(&t.cels, a, b, new, keep);
        if now != t.cels {
            t.cels = now;
            changed = true;
        }
        ids.push(t.layer);
    }
    let map = move |f: u32| map_frame(f, a, old, new, keep);
    // motion keys and bone poses on those layers
    for id in &ids {
        if let Some(keys) = s.motion.get_mut(id) {
            let was = keys.clone();
            retime_keyed(keys, |k| &mut k.frame, &map);
            changed |= *keys != was;
        }
        if let Some(rig) = s.rigs.get_mut(id) {
            let was = rig.clone();
            retime_keyed(&mut rig.keys, |k| &mut k.frame, &map);
            retime_keyed(&mut rig.root, |k| &mut k.frame, &map);
            retime_keyed(&mut rig.stretch, |k| &mut k.frame, &map);
            for sl in &mut rig.sliders {
                retime_keyed(&mut sl.keys, |k| &mut k.frame, &map);
            }
            for d in &mut rig.deformers {
                retime_keyed(&mut d.keys, |k| &mut k.frame, &map);
            }
            for p in &mut rig.plants {
                p.from = map(p.from);
                p.to = map(p.to).max(p.from);
            }
            if let Some(w) = &mut rig.wind {
                w.last = map(w.last);
            }
            changed |= *rig != was;
        }
    }
    if all {
        // the cut's notes and the scene's sync markers on its frames
        let (si, ci) = (s.cuts.scene, s.cuts.cut);
        let start = super::cuts::cut_start(s, si, ci);
        let frames = s.frames;
        let cut = &s.cuts.scenes[si].cuts[ci];
        let remap = |m: &std::collections::BTreeMap<u32, String>| {
            let mut out = std::collections::BTreeMap::new();
            for (f, t) in m {
                out.entry(map(*f)).or_insert_with(|| t.clone());
            }
            out
        };
        let (action, dialogue) = (remap(&cut.action), remap(&cut.dialogue));
        let markers: Vec<ppstudio::Marker> = s.cuts.scenes[si]
            .markers
            .iter()
            .map(|m| {
                let f = m.frame as i64 - start;
                let mut m = m.clone();
                // (markers in later cuts move along with the cut's new length)
                if f >= frames as i64 && f >= 0 {
                    m.frame = (m.frame as i64 + new as i64 - old as i64).max(0) as u32;
                } else if f >= 0 {
                    m.frame = (start + map(f as u32) as i64) as u32;
                }
                m
            })
            .collect();
        let cut = &s.cuts.scenes[si].cuts[ci];
        if action != cut.action || dialogue != cut.dialogue || markers != s.cuts.scenes[si].markers
        {
            let sc = &mut s.cuts.edit()[si];
            sc.cuts[ci].action = action;
            sc.cuts[ci].dialogue = dialogue;
            sc.markers = markers;
            changed = true;
        }
    }
    if changed {
        super::derive(s);
        // the range picked is the new one
        if s.strips.range.is_some() {
            s.strips.range = Some((
                li,
                super::FrameRange {
                    from: a,
                    to: a + new - 1,
                },
            ));
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(d: u32, h: u32) -> Cel {
        Cel::new(d, h, Mark::None)
    }
    fn k(d: u32, h: u32) -> Cel {
        Cel::new(d, h, Mark::Key)
    }
    fn holds(v: &[Cel]) -> Vec<(u32, u32)> {
        v.iter().map(|c| (c.drawing, c.hold)).collect()
    }

    #[test]
    fn twelve_frames_on_twos_stretched_to_sixteen_space_evenly() {
        let cels: Vec<Cel> = (1..=6).map(|d| c(d, 2)).collect();
        let out = retime_cels(&cels, 0, 11, 16, false);
        assert_eq!(out.iter().map(|c| c.hold).sum::<u32>(), 16);
        assert_eq!(
            out.iter().map(|c| c.drawing).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5, 6]
        );
        // even: every hold 2 or 3
        assert!(out.iter().all(|c| (2..=3).contains(&c.hold)), "{out:?}");
    }

    #[test]
    fn squeezing_keeps_order_and_drops_in_betweens_first() {
        let cels = vec![
            k(1, 2),
            Cel::new(2, 2, Mark::InBetween),
            Cel::new(3, 2, Mark::Breakdown),
            Cel::new(4, 2, Mark::InBetween),
            k(5, 2),
        ];
        let out = retime_cels(&cels, 0, 9, 3, false);
        assert_eq!(out.iter().map(|c| c.hold).sum::<u32>(), 3);
        let ds: Vec<u32> = out.iter().map(|c| c.drawing).collect();
        assert!(ds.contains(&1) && ds.contains(&5), "{ds:?}");
        assert!(ds.windows(2).all(|w| w[0] < w[1]), "in order: {ds:?}");
    }

    #[test]
    fn frames_after_the_range_move_along_and_before_stay() {
        let cels = vec![c(1, 4), c(2, 2), c(3, 2), c(4, 4)];
        // frames 4–7 (drawings 2 and 3) to 8 frames
        let out = retime_cels(&cels, 4, 7, 8, false);
        assert_eq!(holds(&out), vec![(1, 4), (2, 4), (3, 4), (4, 4)]);
    }

    #[test]
    fn a_hold_split_by_the_range_is_joined_again() {
        let cels = vec![c(1, 6), c(2, 6)];
        // frames 3–8 to 12: drawing 1's last three frames and drawing 2's first three
        let out = retime_cels(&cels, 3, 8, 12, false);
        assert_eq!(holds(&out), vec![(1, 9), (2, 9)]);
    }

    #[test]
    fn keys_stay_on_their_frames_and_in_betweens_are_respaced() {
        let cels = vec![k(1, 1), c(2, 1), c(3, 4), k(4, 2), c(5, 2), c(6, 2)];
        // 12 frames to 16, keys on frames 0 and 6
        let out = retime_cels(&cels, 0, 11, 16, true);
        let starts: Vec<(u32, u32)> = {
            let mut at = 0;
            out.iter()
                .map(|c| {
                    let s = (c.drawing, at);
                    at += c.hold;
                    s
                })
                .collect()
        };
        assert_eq!(starts[0], (1, 0));
        assert!(starts.contains(&(4, 6)), "{starts:?}");
        // between the keys: 3 drawings evenly over 6 frames
        assert_eq!(&starts[..3], &[(1, 0), (2, 2), (3, 4)]);
        assert_eq!(out.iter().map(|c| c.hold).sum::<u32>(), 16);
    }

    #[test]
    fn kept_keys_squeezed_never_make_empty_cels_and_long_holds_split() {
        for (cels, a, b, n) in [
            (
                vec![k(1, 2), c(2, 2), k(3, 2), c(4, 2), k(5, 2), c(6, 2)],
                0,
                11,
                6,
            ),
            (
                vec![k(1, 2), c(2, 2), k(3, 2), c(4, 2), k(5, 2), c(6, 2)],
                0,
                11,
                1,
            ),
            (vec![k(1, 1), k(2, 1), k(3, 1), k(4, 1)], 0, 3, 2),
        ] {
            let out = retime_cels(&cels, a, b, n, true);
            assert!(out.iter().all(|c| c.hold > 0), "{out:?}");
            assert_eq!(out.iter().map(|c| c.hold).sum::<u32>(), n);
        }
        let out = retime_cels(&[c(1, 500)], 0, 499, 2000, false);
        assert!(out.iter().all(|c| c.hold <= Track::HOLD_MAX));
        assert_eq!(out.iter().map(|c| c.hold).sum::<u32>(), 2000);
    }

    #[test]
    fn frames_map_inside_and_after() {
        assert_eq!(map_frame(2, 4, 12, 16, false), 2);
        assert_eq!(map_frame(4, 4, 12, 16, false), 4);
        assert_eq!(map_frame(10, 4, 12, 16, false), 12);
        assert_eq!(map_frame(15, 4, 12, 16, false), 19);
        assert_eq!(map_frame(20, 4, 12, 16, false), 24);
        assert_eq!(map_frame(20, 4, 12, 8, false), 16);
        // kept: as far as it fits
        assert_eq!(map_frame(14, 4, 12, 8, true), 11);
    }
}
