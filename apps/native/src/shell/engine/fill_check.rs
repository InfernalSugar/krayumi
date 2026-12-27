//! The missed-fill checker (S23-T28): before export, a cut's colour is scanned for the
//! mistakes that flash on screen when it plays: an area inside the line art left unpainted,
//! a tiny stray speck, an area whose colour differs from the same area on the frames either
//! side.
//!
//! - **What's read:** a vector layer and the colour layer under it (the Fill's "Lines from"
//!   pair when one is set up; both can be changed in the card), over the picked frames or the
//!   whole cut. Each line drawing is read once (a held drawing isn't read again).
//! - **The areas** are the shapes the line art closes off (the Fill's own: its lines thickened
//!   a pixel so hairline gaps count as closed); the area round the drawing (touching the
//!   canvas edge) is left out.
//! - **A hole:** an area mostly unpainted while the same area on a frame next to it is
//!   painted, or one painted only in part (a fill that stopped short).
//! - **A speck:** a little island of paint (a few pixels) on either layer with nothing at
//!   that place on the frames either side (a dot drawn on purpose, held from frame to frame,
//!   isn't one).
//! - **A wrong colour:** an area whose colour differs from the same area on the frames
//!   before and after it, where those two agree.
//! - **Fixes** where it's clear: a hole is filled with the colour the area has next door (or
//!   its own, for a fill that stopped short), tucked under the lines; a speck is wiped; a
//!   wrong colour is made the neighbours'. Each fix is one undo step; Fix all is one.
//!
//! The scan runs a few drawings a frame (the window is drawn between), so a long cut doesn't
//! hold the app up.
//!
//! Actions: `Check fills…`, `Fill check: close`, `Fill check: run`, `Fill check: lines <layer
//! id>`, `Fill check: colour <layer id>`, `Fill check: go <n>`, `Fill check: fix <n>`,
//! `Fill check: fix all`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::Engine;
use super::frames;
use super::tools::colour::{best_match, regions, walls};
use crate::state::State;

pub const OPEN: &str = "Check fills…";
pub const CLOSE: &str = "Fill check: close";
pub const PREFIX: &str = "Fill check: ";
/// (spelt out: practice checks look for them)
pub const RUN: &str = "Fill check: run";
pub const FIX: &str = "Fill check: fix ";
pub const FIX_ALL: &str = "Fill check: fix all";

/// Areas smaller than this (px) aren't read (the gaps between close lines).
pub const LEAST_AREA: u32 = 16;
/// An island of paint this small or smaller (px) is a speck.
pub const SPECK: usize = 6;
/// How far apart two colours may be (largest channel difference) and still be the same.
pub const SAME: u8 = 10;
/// Drawings read a frame.
const A_TICK: usize = 2;
/// The most mistakes listed.
pub const MOST: usize = 400;

/// What's wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Hole,
    Speck,
    WrongColour,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Hole => "Unpainted area",
            Kind::Speck => "Stray speck",
            Kind::WrongColour => "Wrong colour",
        }
    }
}

/// One mistake found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub kind: Kind,
    /// the frame it's on (the first frame its drawing shows)
    pub frame: u32,
    /// the layer it's on (the painter's id)
    pub layer: u32,
    /// its middle, and how big it is (px)
    pub at: (u32, u32),
    pub size: u32,
    /// the area's colour now, and the colour a fix gives it (None: no fix is clear)
    pub now: Option<[u8; 3]>,
    pub fix: Option<[u8; 3]>,
    /// its pixels (indices into the canvas)
    pub pixels: Arc<Vec<u32>>,
    pub fixed: bool,
}

impl Found {
    pub fn said(&self) -> String {
        let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        match (self.kind, self.now, self.fix) {
            (Kind::WrongColour, Some(a), Some(b)) => {
                format!("{} instead of {}", hex(a), hex(b))
            }
            (Kind::Hole, _, Some(b)) => format!("{} px, {} next door", self.size, hex(b)),
            _ => format!("{} px", self.size),
        }
    }
}

/// The card's state ([`State::fill_check`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FillCheckUi {
    /// the vector layer and the colour layer (the painter's ids)
    pub lines: u32,
    pub colour: u32,
    /// the frames read (cut frames, both in)
    pub from: u32,
    pub to: u32,
    pub found: Vec<Found>,
    /// the scan's progress: drawings read, of how many (None: not running)
    pub running: Option<(usize, usize)>,
    /// a scan has finished since the card opened or a layer changed
    pub done: bool,
    /// the mistake picked in the list
    pub picked: Option<usize>,
    /// the first row shown
    pub row: usize,
    pub note: String,
}

impl FillCheckUi {
    pub fn left(&self) -> usize {
        self.found.iter().filter(|f| !f.fixed).count()
    }
}

/// An area of one frame: its pixels, how much of it is painted, its colour.
#[derive(Debug, Clone)]
struct Area {
    pixels: Vec<u32>,
    unpainted: Vec<u32>,
    colour: Option<[u8; 3]>,
}

impl Area {
    fn share(&self) -> f32 {
        1.0 - self.unpainted.len() as f32 / self.pixels.len().max(1) as f32
    }
}

/// One drawing pair read: its areas (by shape label), the labels, and where there's paint.
#[derive(Debug, Clone)]
struct Read {
    frame: u32,
    labels: Vec<u32>,
    sizes: Vec<u32>,
    areas: HashMap<u32, Area>,
    /// each island of paint small enough to be a speck: whether it's on the lines, its pixels
    islands: Vec<(bool, Vec<u32>)>,
    line_a: Vec<u8>,
    colour_a: Vec<u8>,
}

/// The scan under way ([`Engine::fill_check`]).
#[derive(Debug, Default)]
pub struct Job {
    /// the frames still to read (each the first frame of a new pair of drawings)
    todo: std::collections::VecDeque<u32>,
    total: usize,
    /// the last two read: the one before, and the one waiting for the one after it
    before: Option<Read>,
    waiting: Option<Read>,
    lines: u32,
    colour: u32,
}

/// The largest channel difference between two colours.
pub fn apart(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0)
}

/// The colour most of the painted pixels have (exactly: flats are one colour each).
fn main_colour(rgba: &[u8], pixels: &[u32]) -> Option<[u8; 3]> {
    let mut count: HashMap<[u8; 3], u32> = HashMap::new();
    for &i in pixels {
        let o = i as usize * 4;
        if rgba[o + 3] >= 200 {
            *count
                .entry([rgba[o], rgba[o + 1], rgba[o + 2]])
                .or_default() += 1;
        }
    }
    count
        .into_iter()
        .max_by_key(|(c, n)| (*n, *c))
        .map(|(c, _)| c)
}

/// The little islands of paint (alpha over 64, 8-connected) of at most [`SPECK`] pixels.
pub fn islands(alpha: &[u8], w: usize) -> Vec<Vec<u32>> {
    let n = alpha.len();
    let h = n / w.max(1);
    let mut seen = vec![false; n];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..n {
        if seen[start] || alpha[start] <= 64 {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut got: Vec<u32> = Vec::new();
        let mut big = false;
        while let Some(i) = stack.pop() {
            if got.len() <= SPECK {
                got.push(i as u32);
            } else {
                big = true;
            }
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if !seen[j] && alpha[j] > 64 {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        if !big && got.len() <= SPECK {
            got.sort_unstable();
            out.push(got);
        }
    }
    out
}

/// Reads one frame's pair of drawings (straight RGBA, canvas size).
fn read_pair(frame: u32, line: &[u8], colour: &[u8], w: usize) -> Read {
    let h = line.len() / 4 / w.max(1);
    let wall = walls(line, w, h, 96, 1);
    let (labels, sizes) = regions(&wall, w);
    // the shapes touching the edge are round the drawing
    let mut outside: HashSet<u32> = HashSet::new();
    for x in 0..w {
        outside.insert(labels[x]);
        outside.insert(labels[(h - 1) * w + x]);
    }
    for y in 0..h {
        outside.insert(labels[y * w]);
        outside.insert(labels[y * w + w - 1]);
    }
    let mut pixels: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, &l) in labels.iter().enumerate() {
        if l != 0 && !outside.contains(&l) && sizes[l as usize] >= LEAST_AREA {
            pixels.entry(l).or_default().push(i as u32);
        }
    }
    let areas = pixels
        .into_iter()
        .map(|(l, px)| {
            let unpainted = px
                .iter()
                .copied()
                .filter(|&i| colour[i as usize * 4 + 3] < 128)
                .collect();
            let c = main_colour(colour, &px);
            (
                l,
                Area {
                    pixels: px,
                    unpainted,
                    colour: c,
                },
            )
        })
        .collect();
    let line_a: Vec<u8> = line.chunks(4).map(|p| p[3]).collect();
    let colour_a: Vec<u8> = colour.chunks(4).map(|p| p[3]).collect();
    let mut isl: Vec<(bool, Vec<u32>)> =
        islands(&line_a, w).into_iter().map(|p| (true, p)).collect();
    isl.extend(islands(&colour_a, w).into_iter().map(|p| (false, p)));
    Read {
        frame,
        labels,
        sizes,
        areas,
        islands: isl,
        line_a,
        colour_a,
    }
}

/// The middle of some pixels.
fn middle(px: &[u32], w: usize) -> (u32, u32) {
    let n = px.len().max(1) as u64;
    let (sx, sy) = px.iter().fold((0u64, 0u64), |a, &i| {
        (a.0 + (i as usize % w) as u64, a.1 + (i as usize / w) as u64)
    });
    ((sx / n) as u32, (sy / n) as u32)
}

/// The same area on another frame: its area, if the shapes match well enough.
fn same_area<'a>(other: &'a Read, px: &[u32]) -> Option<&'a Area> {
    let (l, score) = best_match(&other.labels, &other.sizes, px);
    (score >= 0.5).then(|| other.areas.get(&l)).flatten()
}

/// The mistakes on `cur`, with the frames either side.
fn judge(
    cur: &Read,
    before: Option<&Read>,
    after: Option<&Read>,
    ids: (u32, u32),
    w: usize,
) -> Vec<Found> {
    let mut out = Vec::new();
    let sides: Vec<&Read> = [before, after].into_iter().flatten().collect();
    let mut labels: Vec<&u32> = cur.areas.keys().collect();
    labels.sort_unstable();
    for l in labels {
        let a = &cur.areas[l];
        let next_door: Vec<&Area> = sides
            .iter()
            .filter_map(|r| same_area(r, &a.pixels))
            .collect();
        let share = a.share();
        // a hole: mostly unpainted where a frame next to it is painted; or painted in part
        let painted_next = next_door
            .iter()
            .find(|o| o.share() >= 0.9 && o.colour.is_some());
        let part = (0.3..0.97).contains(&share) && a.unpainted.len() >= 12;
        if (share < 0.5 && painted_next.is_some()) || part {
            let fix = if part {
                a.colour.or(painted_next.and_then(|o| o.colour))
            } else {
                painted_next.and_then(|o| o.colour)
            };
            out.push(Found {
                kind: Kind::Hole,
                frame: cur.frame,
                layer: ids.1,
                at: middle(&a.unpainted, w),
                size: a.unpainted.len() as u32,
                now: None,
                fix,
                pixels: Arc::new(a.pixels.clone()),
                fixed: false,
            });
            continue;
        }
        // a wrong colour: both sides agree, this one doesn't
        if let (Some(c), [x, y]) = (a.colour, next_door.as_slice())
            && share >= 0.9
            && let (Some(cx), Some(cy)) = (x.colour, y.colour)
            && x.share() >= 0.9
            && y.share() >= 0.9
            && apart(cx, cy) <= SAME
            && apart(c, cx) > SAME
        {
            out.push(Found {
                kind: Kind::WrongColour,
                frame: cur.frame,
                layer: ids.1,
                at: middle(&a.pixels, w),
                size: a.pixels.len() as u32,
                now: Some(c),
                fix: Some(cx),
                pixels: Arc::new(a.pixels.clone()),
                fixed: false,
            });
        }
    }
    // specks: nothing at that place either side (on the same layer)
    for (on_line, px) in &cur.islands {
        let (mx, my) = middle(px, w);
        let h = cur.line_a.len() / w.max(1);
        let held = sides.iter().any(|r| {
            let a = if *on_line { &r.line_a } else { &r.colour_a };
            (my.saturating_sub(2)..=(my + 2).min(h as u32 - 1)).any(|y| {
                (mx.saturating_sub(2)..=(mx + 2).min(w as u32 - 1))
                    .any(|x| a[y as usize * w + x as usize] > 64)
            })
        });
        if !held {
            out.push(Found {
                kind: Kind::Speck,
                frame: cur.frame,
                layer: if *on_line { ids.0 } else { ids.1 },
                at: (mx, my),
                size: px.len() as u32,
                now: None,
                fix: None,
                pixels: Arc::new(px.clone()),
                fixed: false,
            });
        }
    }
    out
}

fn track_of(s: &State, layer: u32) -> Option<usize> {
    s.sheet.tracks.iter().position(|t| t.layer == layer)
}

/// The frames where a new pair of drawings starts, from `from` to `to`.
fn starts(s: &State, lines: u32, colour: u32, (from, to): (u32, u32)) -> Vec<u32> {
    let (Some(li), Some(ci)) = (track_of(s, lines), track_of(s, colour)) else {
        return Vec::new();
    };
    let (lt, ct) = (&s.sheet.tracks[li], &s.sheet.tracks[ci]);
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    let mut v = Vec::new();
    let mut last = None;
    for f in from..=to {
        let pair = (lt.drawing_at(f), ct.drawing_at(f));
        if pair.0 == 0 || Some(pair) == last {
            last = Some(pair);
            continue;
        }
        last = Some(pair);
        if seen.insert(pair) {
            v.push(f);
        }
    }
    v
}

/// The line and colour layers to start with: the Fill's pair when the active layer is a
/// colour layer with its lines set; else the active layer's lines and the layer under them.
pub fn layers_for(e: &Engine, s: &State) -> Option<(u32, u32)> {
    let active = s.sheet.tracks.get(s.active_layer)?.layer;
    let r = s.tooling.fill_ref;
    if r != active
        && track_of(s, r).is_some()
        && s.stages.get(&active).map(String::as_str) != Some("clean")
    {
        return Some((r, active));
    }
    // (a layer named for its colour under the lines)
    let li = s.active_layer;
    let under = s.sheet.tracks.get(li + 1).map(|t| t.layer);
    let _ = e;
    under.map(|u| (active, u))
}

/// Opens the card for the picked frames (else the whole cut) and starts the scan.
pub fn open(e: &mut Engine, s: &mut State) {
    let Some((lines, colour)) = layers_for(e, s) else {
        s.project.note = "Pick the vector layer (with its colour layer under it) to check.".into();
        return;
    };
    let (from, to) = s
        .strips
        .range
        .map(|(_, r)| r.clean())
        .map_or((0, s.frames.saturating_sub(1)), |r| (r.from, r.to));
    s.fill_check = Some(FillCheckUi {
        lines,
        colour,
        from,
        to,
        ..Default::default()
    });
    start(e, s);
}

/// Starts (or starts again) the scan.
fn start(e: &mut Engine, s: &mut State) {
    let Some((lines, colour, span)) = s
        .fill_check
        .as_ref()
        .map(|u| (u.lines, u.colour, (u.from, u.to)))
    else {
        return;
    };
    let todo = starts(s, lines, colour, span);
    let Some(ui) = s.fill_check.as_mut() else {
        return;
    };
    ui.found.clear();
    ui.picked = None;
    ui.row = 0;
    ui.done = false;
    ui.note.clear();
    ui.running = Some((0, todo.len()));
    e.fill_check = Job {
        total: todo.len(),
        todo: todo.into(),
        before: None,
        waiting: None,
        lines: ui.lines,
        colour: ui.colour,
    };
}

/// Reads frame `f`'s pair of drawings.
fn read_frame(e: &mut Engine, s: &State, lines: u32, colour: u32, f: u32) -> Option<Read> {
    let (li, ci) = (track_of(s, lines)?, track_of(s, colour)?);
    let (ld, cd) = (
        s.sheet.tracks[li].drawing_at(f),
        s.sheet.tracks[ci].drawing_at(f),
    );
    let w = e.painter.width() as usize;
    let n = w * e.painter.height() as usize * 4;
    let line = if ld == 0 {
        vec![0u8; n]
    } else {
        e.drawing_rgba(ld)
    };
    let col = if cd == 0 {
        vec![0u8; n]
    } else {
        e.drawing_rgba(cd)
    };
    Some(read_pair(f, &line, &col, w))
}

/// Each frame while scanning: a few more drawings read and judged. Whether more are to come.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    if s.fill_check.as_ref().is_none_or(|u| u.running.is_none()) {
        return false;
    }
    frames::catch_up(e, s);
    let w = e.painter.width() as usize;
    for _ in 0..A_TICK {
        let job = &mut e.fill_check;
        let (lines, colour) = (job.lines, job.colour);
        let next = job.todo.pop_front();
        let read = match next {
            Some(f) => read_frame(e, s, lines, colour, f),
            None => None,
        };
        let job = &mut e.fill_check;
        let mut found = Vec::new();
        if let Some(cur) = job.waiting.take() {
            found = judge(&cur, job.before.as_ref(), read.as_ref(), (lines, colour), w);
            job.before = Some(cur);
        }
        job.waiting = read;
        let left = job.todo.len();
        let total = job.total;
        let finished = next.is_none() && job.waiting.is_none();
        if let Some(ui) = s.fill_check.as_mut() {
            for f in found {
                if ui.found.len() < MOST {
                    ui.found.push(f);
                }
            }
            ui.running = Some((total - left, total));
            if finished {
                ui.running = None;
                ui.done = true;
                ui.found.sort_by_key(|f| (f.frame, f.kind as u8));
                e.fill_check = Job::default();
                return false;
            }
        }
    }
    true
}

/// Each canvas pixel within `r` px of `px`.
fn grown(px: &[u32], w: usize, h: usize, r: i64) -> Vec<u32> {
    let mut on = vec![false; w * h];
    for &i in px {
        let (x, y) = ((i as usize % w) as i64, (i as usize / w) as i64);
        for dy in -r..=r {
            for dx in -r..=r {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < w as i64 && ny < h as i64 {
                    on[ny as usize * w + nx as usize] = true;
                }
            }
        }
    }
    (0..(w * h) as u32).filter(|&i| on[i as usize]).collect()
}

/// A mistake fixed on its drawing (one undo step). Whether anything changed.
fn fix_one(e: &mut Engine, s: &mut State, f: &Found) -> bool {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let Some(ti) = track_of(s, f.layer) else {
        return false;
    };
    let mut d = s.sheet.tracks[ti].drawing_at(f.frame);
    let mut timed = false;
    let lines = s.fill_check.as_ref().map_or(0, |u| u.lines);
    if f.layer != lines
        && let Some(li) = track_of(s, lines)
    {
        // the colour drawing is this line drawing's own: held just as long (a new one where
        // there's none; a copy where one is shared with other line drawings, so the fix
        // doesn't land on their frames too)
        let line = s.sheet.tracks[li].clone();
        let before = s.sheet.tracks[ti].clone();
        let mut make = |from: u32| {
            if from != 0 {
                frames::load_drawings(e, &[from]);
                e.painter.copy_drawing(from)
            } else {
                e.painter.new_drawing()
            }
        };
        d = super::tools::colour::colour_for(&mut s.sheet.tracks[ti], &line, f.frame, &mut make);
        timed = s.sheet.tracks[ti] != before;
    }
    if d == 0 {
        return false;
    }
    let mut px = e.drawing_rgba(d);
    let before = px.clone();
    match f.kind {
        Kind::Speck => {
            for i in grown(&f.pixels, w, h, 1) {
                let o = i as usize * 4;
                let core = f.pixels.binary_search(&i).is_ok();
                if core || px[o + 3] <= 64 {
                    px[o..o + 4].copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        Kind::Hole => {
            let Some(c) = f.fix else {
                return false;
            };
            // the area and a little under its lines, where it isn't painted
            for i in grown(&f.pixels, w, h, 2) {
                let o = i as usize * 4;
                if px[o + 3] < 255 {
                    px[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
        Kind::WrongColour => {
            let (Some(old), Some(c)) = (f.now, f.fix) else {
                return false;
            };
            for i in grown(&f.pixels, w, h, 3) {
                let o = i as usize * 4;
                if px[o + 3] > 0 && apart([px[o], px[o + 1], px[o + 2]], old) <= 40 {
                    px[o..o + 3].copy_from_slice(&c);
                }
            }
        }
    }
    if px == before {
        return false;
    }
    frames::load_drawings(e, &[d]);
    e.painter.show_drawings(&[f.layer, d]);
    let done = e.painter.replace_layer_rgba(f.layer, &px, true);
    frames::show(e, s);
    if done && timed {
        // (the colour drawing's timing goes with the step)
        e.frames.undo.join = true;
    }
    done
}

/// Opens, closes, scans or fixes. Returns whether it was its action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    if name == CLOSE {
        s.fill_check = None;
        e.fill_check = Job::default();
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.fill_check.is_none() {
        return true;
    }
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    match word {
        "run" => start(e, s),
        "lines" | "colour" => {
            if let (Ok(l), Some(ui)) = (arg.trim().parse::<u32>(), s.fill_check.as_mut()) {
                if word == "lines" {
                    ui.lines = l;
                } else {
                    ui.colour = l;
                }
                start(e, s);
            }
        }
        "go" => {
            if let Some(f) = arg.trim().parse::<usize>().ok().and_then(|i| {
                let ui = s.fill_check.as_mut()?;
                ui.picked = Some(i);
                ui.found.get(i).map(|f| f.frame)
            }) {
                frames::apply(e, s, &crate::state::Action::GoToFrame(f));
            }
        }
        "fix" => {
            let all = arg.trim() == "all";
            let list: Vec<usize> = match (all, arg.trim().parse::<usize>()) {
                (true, _) => (0..s.fill_check.as_ref().map_or(0, |u| u.found.len())).collect(),
                (false, Ok(i)) => vec![i],
                _ => Vec::new(),
            };
            let mut n = 0;
            for i in list {
                let Some(f) = s
                    .fill_check
                    .as_ref()
                    .and_then(|u| u.found.get(i))
                    .filter(|f| !f.fixed && (f.kind == Kind::Speck || f.fix.is_some()))
                    .cloned()
                else {
                    continue;
                };
                if fix_one(e, s, &f) {
                    if n > 0 {
                        // (Fix all: one undo step)
                        e.painter.join_last_edits();
                    }
                    n += 1;
                    if let Some(x) = s.fill_check.as_mut().and_then(|u| u.found.get_mut(i)) {
                        x.fixed = true;
                    }
                }
            }
            if let Some(ui) = s.fill_check.as_mut() {
                ui.note = match n {
                    0 => "Nothing to fix there: fix it by hand.".into(),
                    1 => "Fixed (one undo step).".into(),
                    n => format!("Fixed {n} (one undo step)."),
                };
            }
            if n > 0 {
                s.project.unsaved = true;
            }
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::{Cel, Mark};
    use std::time::Instant;

    const W: u32 = 160;
    const H: u32 = 120;

    /// A character: a round head over a square shirt, lines in black.
    fn lines() -> Vec<u8> {
        let mut px = vec![0u8; (W * H * 4) as usize];
        let mut dot = |x: i32, y: i32| {
            if x >= 0 && y >= 0 && (x as u32) < W && (y as u32) < H {
                let o = ((y as u32 * W + x as u32) * 4) as usize;
                px[o..o + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        };
        for a in 0..720 {
            let t = a as f32 / 720.0 * std::f32::consts::TAU;
            let (x, y) = (80.0 + 22.0 * t.cos(), 34.0 + 22.0 * t.sin());
            for k in 0..2 {
                dot(x.round() as i32 + k, y.round() as i32);
            }
        }
        for x in 50..=110 {
            for k in 0..2 {
                dot(x, 60 + k);
                dot(x, 104 + k);
            }
        }
        for y in 60..=105 {
            for k in 0..2 {
                dot(50 + k, y);
                dot(109 + k, y);
            }
        }
        px
    }

    const SKIN: [u8; 3] = [0xF2, 0xC9, 0xA0];
    const SHIRT: [u8; 3] = [0x3D, 0x6B, 0xFF];

    /// The flats: the head in skin, the shirt in blue, tucked under the lines.
    fn flats(shirt: [u8; 3], head: bool) -> Vec<u8> {
        let mut px = vec![0u8; (W * H * 4) as usize];
        for y in 0..H {
            for x in 0..W {
                let o = ((y * W + x) * 4) as usize;
                let (dx, dy) = (x as f32 - 80.0, y as f32 - 34.0);
                if head && (dx * dx + dy * dy).sqrt() <= 23.0 {
                    px[o..o + 4].copy_from_slice(&[SKIN[0], SKIN[1], SKIN[2], 255]);
                }
                if (50..=110).contains(&x) && (60..=105).contains(&y) {
                    px[o..o + 4].copy_from_slice(&[shirt[0], shirt[1], shirt[2], 255]);
                }
            }
        }
        px
    }

    /// A five-frame film with three mistakes: the head unpainted on frame 2, a speck on frame
    /// 3's lines, the shirt red on frame 4.
    fn film() -> (Engine, State, u32, u32) {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(W, H);
        e.tick(&mut s, Instant::now());
        let mut put = |px: &[u8]| {
            let d = e.painter.new_drawing();
            assert!(e.painter.put_drawing(d, px));
            d
        };
        let mut line_ds = Vec::new();
        let mut colour_ds = Vec::new();
        for f in 0..5 {
            let mut l = lines();
            if f == 2 {
                // a speck of ink in the air
                for (x, y) in [(20u32, 20u32), (21, 20), (20, 21)] {
                    let o = ((y * W + x) * 4) as usize;
                    l[o..o + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
            }
            line_ds.push(put(&l));
            let shirt = if f == 3 { [0xE0, 0x30, 0x30] } else { SHIRT };
            colour_ds.push(put(&flats(shirt, f != 1)));
        }
        drop(put);
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[1].kind = 'C';
        s.sheet.tracks[0].cels = line_ds
            .iter()
            .map(|d| Cel::new(*d, 1, Mark::None))
            .collect();
        s.sheet.tracks[1].cels = colour_ds
            .iter()
            .map(|d| Cel::new(*d, 1, Mark::None))
            .collect();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        let (l, c) = (s.sheet.tracks[0].layer, s.sheet.tracks[1].layer);
        s.active_layer = 0;
        s.strips.range = Some((0, frames::FrameRange { from: 0, to: 4 }));
        (e, s, l, c)
    }

    fn scan(e: &mut Engine, s: &mut State) {
        let mut n = 0;
        while tick(e, s) {
            n += 1;
            assert!(n < 100);
        }
    }

    #[test]
    fn three_planted_mistakes_are_found_and_fixed() {
        let (mut e, mut s, l, c) = film();
        assert!(apply(&mut e, &mut s, OPEN));
        {
            let ui = s.fill_check.as_ref().unwrap();
            assert_eq!((ui.lines, ui.colour), (l, c));
        }
        scan(&mut e, &mut s);
        let ui = s.fill_check.clone().unwrap();
        assert!(ui.done);
        let kinds: Vec<(Kind, u32)> = ui.found.iter().map(|f| (f.kind, f.frame)).collect();
        assert_eq!(
            kinds,
            vec![(Kind::Hole, 1), (Kind::Speck, 2), (Kind::WrongColour, 3)],
            "{:?}",
            ui.found
        );
        let hole = &ui.found[0];
        assert_eq!(hole.fix, Some(SKIN), "the head's colour next door");
        assert!((60..100).contains(&hole.at.0) && (14..54).contains(&hole.at.1));
        assert_eq!(ui.found[1].layer, l, "the speck is on the lines");
        assert_eq!(ui.found[2].fix, Some(SHIRT));
        // jump to one
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}go 2")));
        assert_eq!(s.frame, 3);
        // fix all: one undo step, and a new scan finds nothing
        assert!(apply(&mut e, &mut s, FIX_ALL));
        assert_eq!(s.fill_check.as_ref().unwrap().left(), 0);
        assert!(apply(&mut e, &mut s, RUN));
        scan(&mut e, &mut s);
        assert!(
            s.fill_check.as_ref().unwrap().found.is_empty(),
            "{:?}",
            s.fill_check.as_ref().unwrap().found
        );
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        e.tick(&mut s, Instant::now());
        assert!(apply(&mut e, &mut s, RUN));
        scan(&mut e, &mut s);
        assert_eq!(s.fill_check.as_ref().unwrap().found.len(), 3, "undone");
    }

    #[test]
    fn a_fix_on_a_held_colour_drawing_leaves_the_other_frames_alone() {
        let (mut e, mut s, _l, _c) = film();
        // frame 2's colour: frame 1's drawing held over it
        let cd0 = s.sheet.tracks[1].drawing_at(0);
        let mut cels = s.sheet.tracks[1].cels.clone();
        cels[0].hold = 2;
        cels.remove(1);
        s.sheet.tracks[1].cels = cels;
        let before0 = e.drawing_rgba(cd0);
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        assert!(apply(&mut e, &mut s, OPEN));
        scan(&mut e, &mut s);
        let found = s.fill_check.as_ref().unwrap().found.clone();
        // the speck and the wrong colour; frame 2's head is painted (held from frame 1)
        assert!(found.iter().all(|f| f.frame != 0), "{found:?}");
        // a wrong colour on frame 4 fixed: frame 1's drawing doesn't change
        let wrong = found
            .iter()
            .position(|f| f.kind == Kind::WrongColour)
            .unwrap();
        assert!(apply(&mut e, &mut s, &format!("{FIX}{wrong}")));
        assert_eq!(e.drawing_rgba(cd0), before0);
        // and a fix on frame 2 (held from frame 1) goes on a copy of its own
        let f = Found {
            kind: Kind::WrongColour,
            frame: 1,
            layer: s.sheet.tracks[1].layer,
            at: (80, 80),
            size: 1,
            now: Some(SHIRT),
            fix: Some([1, 2, 3]),
            pixels: Arc::new(vec![80 * W + 80]),
            fixed: false,
        };
        assert!(fix_one(&mut e, &mut s, &f));
        assert_eq!(e.drawing_rgba(cd0), before0, "frame 1 left alone");
        assert_ne!(s.sheet.tracks[1].drawing_at(1), cd0, "frame 2 has its own");
    }

    #[test]
    fn a_dot_held_from_frame_to_frame_isnt_a_speck() {
        let w = 10;
        let mut a = vec![0u8; 100];
        a[55] = 255;
        a[56] = 255;
        assert_eq!(islands(&a, w).len(), 1);
        // a big shape isn't an island
        let b = vec![255u8; 100];
        assert!(islands(&b, w).is_empty());
        let l = vec![0u8; 400];
        let r1 = read_pair(0, &l, &l, w);
        let mut withdot = l.clone();
        withdot[55 * 4 + 3] = 255;
        let r2 = read_pair(1, &withdot, &l, w);
        let r3 = read_pair(2, &withdot, &l, w);
        // on its own: a speck; held on the next frame too: not one
        assert_eq!(judge(&r2, Some(&r1), None, (1, 2), w).len(), 1);
        assert!(judge(&r2, Some(&r1), Some(&r3), (1, 2), w).is_empty());
    }
}
