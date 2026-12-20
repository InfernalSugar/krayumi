//! Interactive replays (S15-T03). A timelapse is a video; Krayumi records every stroke, so a
//! replay can be explored: each stroke's brush, size, opacity, colour and speed, step by
//! step, and you can try drawing it yourself.
//!
//! - **Help › Replays… › Share this frame…** writes the strokes of the frame showing, on visible layers
//!   only, to a `.krreplay` file (a zip of `replay.json`) with the creator's name, which
//!   stays on it. Hidden layers are never in it, and while drawing together nothing is
//!   shared (the strokes there aren't only yours).
//! - **Help › Replays… › Open a replay…** shows it in the Replay window: scrub, step stroke by stroke,
//!   play, see each stroke's details, show one layer only.
//! - **Draw along:** the next stroke shows as a ghost over your canvas; draw it on your own
//!   layer and the replay scores how close you came, then shows the next.
//!
//! The replay is painted in a painter of its own, a few strokes a frame; every
//! [`CHECKPOINT`] strokes its layers are kept, so scrubbing back starts from the nearest.

use std::collections::HashMap;
use std::sync::Arc;

use brush::DrawingCopy;
use serde::{Deserialize, Serialize};

use super::Engine;
use super::strokelog::{self, Logged};
use crate::state::State;

/// Help menu's item: the Replay window (to share one, or open one)
pub const ITEM: &str = "Replays…";
pub const SHARE: &str = "Share a replay…";
pub const OPEN: &str = "Open a replay…";
/// the replay at stroke n (n strokes drawn): this, then n
pub const TO: &str = "Replay: to ";
pub const PLAY: &str = "Replay: play";
pub const CLOSE: &str = "Replay: close";
/// one layer shown (its index in the replay), or all: this, then the index or "all"
pub const LAYER: &str = "Replay: layer ";
pub const ALONG: &str = "Replay: draw along";
pub const SKIP: &str = "Replay: skip";

/// Strokes between kept states.
const CHECKPOINT: usize = 48;
/// Time a frame spends painting the replay.
const BUDGET: std::time::Duration = std::time::Duration::from_millis(12);
/// The replay's picture's long side, as the window shows it.
const SHOWN_MAX: u32 = 1280;
/// The most a replay file may be (bytes, unpacked) and its strokes.
const FILE_MAX: u64 = 256 << 20;
const STROKES_MAX: usize = 200_000;

/// A replay file's contents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayFile {
    pub version: u32,
    pub title: String,
    pub creator: String,
    /// when it was made (ms since 1970)
    pub created: u64,
    pub width: u32,
    pub height: u32,
    /// the layers, bottom first: (id in the strokes, name)
    pub layers: Vec<(u32, String)>,
    /// the strokes, in the order drawn (the current app's stroke JSON)
    pub strokes: Vec<serde_json::Value>,
}

/// One stroke's details, as the window shows them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StrokeInfo {
    pub n: usize,
    pub brush: String,
    pub px: f32,
    pub opacity: f32,
    pub colour: String,
    pub layer: String,
    /// pixels a second, and how long it took (s)
    pub speed: f32,
    pub secs: f32,
    pub eraser: bool,
}

/// The Replay window (in [`State::replay`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayUi {
    pub title: String,
    pub creator: String,
    pub total: usize,
    /// strokes drawn now, and wanted (the scrubber)
    pub at: usize,
    pub target: usize,
    pub playing: bool,
    /// the layers' names; the one shown alone
    pub layers: Vec<String>,
    pub only: Option<usize>,
    /// the last stroke drawn
    pub info: Option<StrokeInfo>,
    /// the picture (w, h, RGBA, changes when the picture does)
    pub picture: Option<(u32, u32, Arc<Vec<u8>>, u64)>,
    /// drawing along: the ghost stroke over your canvas (your canvas's pixels), your
    /// strokes scored (stroke n, out of 10)
    pub along: bool,
    pub ghost: Vec<(f32, f32)>,
    pub scores: Vec<(usize, f32)>,
}

/// The engine's side of an open replay.
pub struct Viewer {
    strokes: Vec<Logged>,
    brushes: Vec<Option<hokusai::Brush>>,
    painter: brush::Painter,
    /// replay layer index → the painter's layer id
    ids: Vec<u32>,
    layer_of: HashMap<u32, usize>,
    drawn: usize,
    /// (strokes drawn, each layer's drawing then)
    checkpoints: Vec<(usize, Vec<Option<DrawingCopy>>)>,
    version: u64,
    /// your strokes when drawing along began / last scored
    yours: usize,
    last_play: Option<std::time::Instant>,
}

/// The replay's file for the frame showing (visible layers' strokes).
pub fn make(e: &mut Engine, s: &State) -> Result<ReplayFile, String> {
    if e.together.live() {
        return Err("not while drawing together: those strokes aren't only yours".into());
    }
    let strokes = super::film::frame_strokes(e, s);
    if strokes.is_empty() {
        return Err("this frame has no strokes to replay".into());
    }
    // the layers, bottom first, as the painter has them (visible ones only)
    let layers: Vec<(u32, String)> = s
        .sheet
        .tracks
        .iter()
        .zip(&s.layers)
        .filter(|(_, l)| l.visible)
        .map(|(t, l)| (t.layer, l.name.clone()))
        .rev()
        .collect();
    let keep: std::collections::HashSet<u32> = layers.iter().map(|l| l.0).collect();
    let strokes: Vec<serde_json::Value> = strokes
        .iter()
        .filter(|st| keep.contains(&st.layer) && st.clone.is_none())
        .map(|st| strokelog::to_json(st, st.layer))
        .collect();
    let creator = if s.settings.share_name.trim().is_empty() {
        "Someone".to_string()
    } else {
        s.settings.share_name.trim().to_string()
    };
    Ok(ReplayFile {
        version: 1,
        title: s.project.name.clone(),
        creator,
        created: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64),
        width: e.painter.width(),
        height: e.painter.height(),
        layers,
        strokes,
    })
}

pub fn write(path: &std::path::Path, r: &ReplayFile) -> Result<(), String> {
    use std::io::Write;
    let f = std::fs::File::create(path).map_err(|x| x.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    z.start_file("replay.json", opt)
        .map_err(|x| x.to_string())?;
    z.write_all(&serde_json::to_vec(r).map_err(|x| x.to_string())?)
        .map_err(|x| x.to_string())?;
    z.finish().map_err(|x| x.to_string())?;
    Ok(())
}

pub fn read(path: &std::path::Path) -> Result<ReplayFile, String> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|x| x.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|x| x.to_string())?;
    let mut b = Vec::new();
    z.by_name("replay.json")
        .map_err(|_| "not a replay (no replay.json)".to_string())?
        .take(FILE_MAX)
        .read_to_end(&mut b)
        .map_err(|x| x.to_string())?;
    let r: ReplayFile = serde_json::from_slice(&b).map_err(|x| format!("replay.json: {x}"))?;
    if r.width == 0
        || r.height == 0
        || r.width.max(r.height) > super::canvas_size::most()
        || r.strokes.len() > STROKES_MAX
        || r.layers.len() > 1000
    {
        return Err("this replay's canvas or strokes are out of range".into());
    }
    Ok(r)
}

/// Opens a replay in the window.
pub fn open_file(e: &mut Engine, s: &mut State, r: ReplayFile) {
    let strokes: Vec<Logged> = r.strokes.iter().filter_map(strokelog::from_json).collect();
    let mut painter = brush::Painter::new(r.width, r.height);
    let first = painter.layers()[0].id;
    let mut ids = Vec::new();
    let mut layer_of = HashMap::new();
    for (i, (id, name)) in r.layers.iter().enumerate() {
        let pid = if i == 0 {
            first
        } else {
            painter.add_layer_silent(name)
        };
        ids.push(pid);
        layer_of.insert(*id, i);
    }
    if ids.is_empty() {
        ids.push(first);
    }
    let brushes = strokes.iter().map(brush_of).collect();
    let mut v = Viewer {
        strokes,
        brushes,
        painter,
        ids,
        layer_of,
        drawn: 0,
        checkpoints: Vec::new(),
        version: 0,
        yours: 0,
        last_play: None,
    };
    v.checkpoints
        .push((0, v.ids.iter().map(|_| None).collect()));
    let total = v.strokes.len();
    s.replay = Some(ReplayUi {
        title: r.title.chars().take(200).collect(),
        creator: r.creator.chars().take(100).collect(),
        total,
        at: 0,
        target: total,
        layers: r
            .layers
            .iter()
            .map(|l| l.1.chars().take(100).collect())
            .collect(),
        ..ReplayUi::default()
    });
    e.replay = Some(v);
}

fn brush_of(st: &Logged) -> Option<hokusai::Brush> {
    let src = super::brush_by_id(&st.brush)?;
    let n = u32::from_str_radix(st.color.trim_start_matches('#'), 16).ok()?;
    let mut b = super::lines::replay_brush(
        &src,
        st.size,
        st.opacity,
        [(n >> 16) as u8, (n >> 8) as u8, n as u8],
    );
    if st.eraser {
        b.get_mut(hokusai::BrushSetting::Eraser).base_value = 1.0;
    }
    Some(b)
}

impl Viewer {
    fn layer_index(&self, st: &Logged) -> usize {
        self.layer_of.get(&st.layer).copied().unwrap_or(0)
    }

    /// Paints stroke `i` whole.
    fn paint(&mut self, i: usize) {
        let st = &self.strokes[i];
        let Some(b) = &self.brushes[i] else { return };
        let id = self.ids[self.layer_of.get(&st.layer).copied().unwrap_or(0)];
        self.painter.set_active_layer(id);
        if !self.painter.begin_stroke() {
            return;
        }
        let mut last = st.points.first().map_or(0.0, |p| p.3);
        for &(x, y, p, t) in &st.points {
            self.painter
                .stroke_to(b, x, y, p, 0.0, 0.0, ((t - last) / 1000.0).max(0.0));
            last = t;
        }
        self.painter.end_stroke(b);
    }

    /// The layers as they are now (for a checkpoint).
    fn keep(&mut self) {
        let copies = self
            .ids
            .iter()
            .map(|id| {
                let d = self.painter.layer_drawing(*id);
                self.painter.drawing_copy(d)
            })
            .collect();
        self.checkpoints.push((self.drawn, copies));
    }

    /// Back to the nearest kept state at or before `n`.
    fn restore(&mut self, n: usize) {
        let Some(k) = self.checkpoints.iter().rposition(|c| c.0 <= n) else {
            return;
        };
        self.checkpoints.truncate(k + 1);
        let Some((at, copies)) = self.checkpoints.pop() else {
            return;
        };
        let mut again = Vec::new();
        for (id, copy) in self.ids.clone().into_iter().zip(copies) {
            let old = self.painter.layer_drawing(id);
            let d = self.painter.new_drawing();
            self.painter
                .put_drawing_copy(d, copy.unwrap_or_else(DrawingCopy::empty));
            self.painter.show_drawings(&[id, d]);
            // (the drawing shown before isn't needed)
            let _ = self.painter.take_drawing_copy(old);
            again.push(self.painter.drawing_copy(d));
        }
        self.checkpoints.push((at, again));
        self.drawn = at;
    }

    /// Paints towards `target` for at most a frame's budget. Whether the picture changed.
    fn step(&mut self, target: usize) -> bool {
        let target = target.min(self.strokes.len());
        if target == self.drawn {
            return false;
        }
        if target < self.drawn {
            self.restore(target);
        }
        let t0 = std::time::Instant::now();
        while self.drawn < target && t0.elapsed() < BUDGET {
            self.paint(self.drawn);
            self.drawn += 1;
            if self.drawn.is_multiple_of(CHECKPOINT)
                && self.checkpoints.last().is_none_or(|c| c.0 < self.drawn)
            {
                self.painter.flush();
                self.keep();
            }
        }
        self.version += 1;
        true
    }

    fn info(&self, i: usize, names: &[String]) -> Option<StrokeInfo> {
        let st = self.strokes.get(i)?;
        let len: f32 = st
            .points
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum();
        let secs = match (st.points.first(), st.points.last()) {
            (Some(a), Some(b)) => ((b.3 - a.3) / 1000.0).max(0.0) as f32,
            _ => 0.0,
        };
        Some(StrokeInfo {
            n: i + 1,
            brush: super::brushes::name(&st.brush),
            px: super::brushes::diameter(&st.brush, st.size),
            opacity: st.opacity,
            colour: st.color.clone(),
            layer: names.get(self.layer_index(st)).cloned().unwrap_or_default(),
            speed: if secs > 0.0 { len / secs } else { 0.0 },
            secs,
            eraser: st.eraser,
        })
    }

    /// The next stroke from `from` on (the layer shown alone, if one is).
    fn next_from(&self, from: usize, only: Option<usize>) -> usize {
        (from..self.strokes.len())
            .find(|&i| only.is_none_or(|l| self.layer_index(&self.strokes[i]) == l))
            .unwrap_or(self.strokes.len())
    }
}

/// The actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        ITEM => {
            if s.replay.is_none() {
                s.replay = Some(ReplayUi::default());
            }
        }
        SHARE | OPEN => super::files::ask_replay(e, s, name == SHARE),
        CLOSE => {
            e.replay = None;
            s.replay = None;
        }
        PLAY => {
            if let Some(r) = &mut s.replay {
                r.playing = !r.playing;
                if r.playing && r.at >= r.total {
                    r.target = 0;
                }
            }
        }
        ALONG => {
            let yours = e.strokelog.done.len();
            if let (Some(r), Some(v)) = (&mut s.replay, &mut e.replay) {
                r.along = !r.along;
                r.playing = false;
                if r.along {
                    v.yours = yours;
                    r.target = v.next_from(r.at, r.only);
                    r.scores.clear();
                }
            }
        }
        SKIP => {
            if let (Some(r), Some(v)) = (&mut s.replay, &e.replay) {
                r.target = v.next_from(r.target, r.only) + 1;
                r.target = v.next_from(r.target, r.only).min(r.total);
            }
        }
        n if n.starts_with(TO) => {
            if let (Some(r), Ok(k)) = (&mut s.replay, n[TO.len()..].parse::<usize>()) {
                r.target = k.min(r.total);
                r.playing = false;
            }
        }
        n if n.starts_with(LAYER) => {
            let w = &n[LAYER.len()..];
            if let (Some(r), Some(v)) = (&mut s.replay, &mut e.replay) {
                r.only = w.parse::<usize>().ok().filter(|i| *i < v.ids.len());
                for (i, id) in v.ids.clone().into_iter().enumerate() {
                    if let Some(l) = v.painter.layers().iter().find(|l| l.id == id) {
                        let mut p = l.props.clone();
                        p.visible = r.only.is_none_or(|o| o == i);
                        v.painter.set_layer_props(id, p, false);
                    }
                }
                v.version += 1;
                r.picture = None;
            }
        }
        _ => return false,
    }
    true
}

/// Each frame: the replay painted towards the scrubber, played, the picture for the
/// window; drawing along, your new stroke scored. Whether anything changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let (Some(r), Some(v)) = (s.replay.as_mut(), e.replay.as_mut()) else {
        return false;
    };
    let mut changed = false;
    // playing: a stroke every 1/12 s
    if r.playing {
        let now = std::time::Instant::now();
        if v.last_play
            .is_none_or(|t| now.duration_since(t).as_millis() >= 80)
        {
            v.last_play = Some(now);
            if r.target >= r.total {
                r.playing = false;
            } else {
                r.target = (v.next_from(r.target, r.only) + 1).min(r.total);
            }
            changed = true;
        }
    }
    if v.step(r.target) || r.picture.as_ref().is_none_or(|p| p.3 != v.version) {
        v.painter.flush();
        let (px, w, h) = super::timelapse::shrink(
            v.painter.rgba(),
            v.painter.width(),
            v.painter.height(),
            SHOWN_MAX,
        );
        r.picture = Some((w, h, Arc::new(px), v.version));
        r.at = v.drawn;
        r.info = r.at.checked_sub(1).and_then(|i| v.info(i, &r.layers));
        changed = true;
    }
    // drawing along: the next stroke as a ghost on this canvas; a stroke of yours, scored
    if r.along {
        let (cw, ch) = (e.painter.width() as f32, e.painter.height() as f32);
        let (rw, rh) = (v.painter.width() as f32, v.painter.height() as f32);
        let k = (cw / rw).min(ch / rh);
        let (ox, oy) = ((cw - rw * k) / 2.0, (ch - rh * k) / 2.0);
        let next = v.next_from(r.at, r.only);
        let ghost: Vec<(f32, f32)> = v
            .strokes
            .get(next)
            .map(|st| {
                st.points
                    .iter()
                    .map(|p| (ox + p.0 * k, oy + p.1 * k))
                    .collect()
            })
            .unwrap_or_default();
        if ghost != r.ghost {
            r.ghost = ghost;
            changed = true;
        }
        let done = e.strokelog.done.len();
        if done > v.yours {
            v.yours = done;
            if let Some((mine, _, true)) = e.strokelog.done.last()
                && !r.ghost.is_empty()
            {
                let yours: Vec<(f32, f32)> = mine.points.iter().map(|p| (p.0, p.1)).collect();
                r.scores.push((next + 1, score(&r.ghost, &yours)));
                // the stroke drawn in the replay too, and on to the next
                r.target = (next + 1).min(r.total);
            }
            changed = true;
        }
    }
    changed
}

/// When [`tick`] next has something to do.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<std::time::Instant> {
    let (r, v) = (s.replay.as_ref()?, e.replay.as_ref()?);
    let busy = r.playing || r.target != v.drawn || r.along;
    busy.then(|| std::time::Instant::now() + std::time::Duration::from_millis(16))
}

/// How close a stroke drawn is to the one wanted, out of 10: the two paths compared at
/// evenly spaced points along each (either way round), against the stroke's size.
pub fn score(want: &[(f32, f32)], got: &[(f32, f32)]) -> f32 {
    if want.len() < 2 || got.len() < 2 {
        return 0.0;
    }
    let even = |p: &[(f32, f32)]| -> Vec<(f32, f32)> {
        let mut along = vec![0f32];
        for w in p.windows(2) {
            let so_far = along.last().copied().unwrap_or(0.0);
            along.push(so_far + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
        }
        let len = along.last().copied().unwrap_or(0.0).max(1e-3);
        let mut j = 0;
        (0..32)
            .map(|k| {
                let t = len * k as f32 / 31.0;
                while j + 1 < p.len() - 1 && along[j + 1] < t {
                    j += 1;
                }
                let seg = (along[j + 1] - along[j]).max(1e-6);
                let f = ((t - along[j]) / seg).clamp(0.0, 1.0);
                (
                    p[j].0 + (p[j + 1].0 - p[j].0) * f,
                    p[j].1 + (p[j + 1].1 - p[j].1) * f,
                )
            })
            .collect()
    };
    let a = even(want);
    let b = even(got);
    let miss = |b: &[(f32, f32)]| -> f32 {
        a.iter()
            .zip(b)
            .map(|(p, q)| (p.0 - q.0).hypot(p.1 - q.1))
            .sum::<f32>()
            / a.len() as f32
    };
    let rev: Vec<(f32, f32)> = b.iter().rev().copied().collect();
    let d = miss(&b).min(miss(&rev));
    let (x0, x1) = a
        .iter()
        .fold((f32::MAX, f32::MIN), |m, p| (m.0.min(p.0), m.1.max(p.0)));
    let (y0, y1) = a
        .iter()
        .fold((f32::MAX, f32::MIN), |m, p| (m.0.min(p.1), m.1.max(p.1)));
    let size = (x1 - x0).hypot(y1 - y0).max(20.0);
    (10.0 * (1.0 - d / (size * 0.35))).clamp(0.0, 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::{Phase, Sample};
    use crate::state::{Action, Tool};
    use std::time::Instant;

    fn sheet(w: u32, h: u32) -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        s.tool = Tool::Brush;
        s.view.zoom = 1.0;
        s.settings.quick_shape = false;
        s.settings.hold_to_move = false;
        s.settings.hold_to_pick = false;
        s.settings.share_name = "Ana".into();
        s.brush_id = "deevad-liner".into();
        s.set_brush_px(4.0);
        s.colour = [0.1, 0.2, 0.6, 1.0];
        (e, s)
    }

    fn line(e: &mut Engine, s: &mut State, a: (f32, f32), b: (f32, f32)) {
        let n = 12;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let phase = match i {
                0 => Phase::Down,
                _ if i == n => Phase::Up,
                _ => Phase::Move,
            };
            e.pointer(
                s,
                phase,
                Sample {
                    x: a.0 + (b.0 - a.0) * t,
                    y: a.1 + (b.1 - a.1) * t,
                    pressure: 0.6,
                    tilt: (0.0, 0.0),
                    ms: i * 10,
                },
            );
        }
        e.tick(s, Instant::now());
    }

    fn settle(e: &mut Engine, s: &mut State) {
        for _ in 0..400 {
            e.tick(s, Instant::now());
            if s.replay.as_ref().is_some_and(|r| r.at == r.target) {
                break;
            }
        }
    }

    #[test]
    fn scores_close_strokes_high_either_way_round() {
        let want: Vec<(f32, f32)> = (0..20).map(|i| (10.0 + i as f32 * 5.0, 50.0)).collect();
        assert!(score(&want, &want) > 9.9);
        let back: Vec<(f32, f32)> = want.iter().rev().copied().collect();
        assert!(score(&want, &back) > 9.9);
        let near: Vec<(f32, f32)> = want.iter().map(|p| (p.0, p.1 + 4.0)).collect();
        let s_near = score(&want, &near);
        assert!(s_near > 7.0 && s_near < 9.9, "{s_near}");
        let far: Vec<(f32, f32)> = want.iter().map(|p| (p.0, p.1 + 80.0)).collect();
        assert!(score(&want, &far) < 1.0);
    }

    #[test]
    fn a_shared_replay_opens_elsewhere_scrubs_and_can_be_drawn_along() {
        let (mut e, mut s) = sheet(200, 150);
        // more strokes than a checkpoint holds
        let n = CHECKPOINT * 2 + 7;
        for i in 0..n {
            let y = 5.0 + (i % 28) as f32 * 5.0;
            let x = 5.0 + (i / 28) as f32 * 40.0;
            line(&mut e, &mut s, (x, y), (x + 30.0, y + 3.0));
        }
        let r = make(&mut e, &s).expect("a replay");
        assert_eq!(r.strokes.len(), n);
        assert_eq!(r.creator, "Ana");
        let dir = crate::paths::test_root().join("replay");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("lines.krreplay");
        write(&path, &r).unwrap();
        // another computer: another project, another canvas
        let (mut e2, mut s2) = sheet(300, 300);
        open_file(&mut e2, &mut s2, read(&path).unwrap());
        settle(&mut e2, &mut s2);
        let ui = s2.replay.clone().unwrap();
        assert_eq!((ui.at, ui.total), (n, n));
        assert_eq!(ui.creator, "Ana");
        let info = ui.info.clone().expect("the last stroke's details");
        assert!(info.px > 2.0 && info.speed > 0.0, "{info:?}");
        // the whole replay matches the drawing
        let v = e2.replay.as_mut().unwrap();
        v.painter.flush();
        let end = v.painter.rgba().to_vec();
        e.painter.flush();
        let ink = |p: &[u8]| p.chunks(4).filter(|c| c[0] < 200).count();
        assert!(ink(&end) > 0 && ink(&end).abs_diff(ink(e.painter.rgba())) * 20 < ink(&end));
        // scrubbed back: from the nearest checkpoint, never all of it again
        e2.apply(&mut s2, &Action::Other(format!("{TO}{}", CHECKPOINT + 5)));
        e2.tick(&mut s2, Instant::now());
        let v = e2.replay.as_ref().unwrap();
        assert!(
            v.drawn >= CHECKPOINT,
            "started from a checkpoint ({})",
            v.drawn
        );
        settle(&mut e2, &mut s2);
        // the same picture as painting that far from the start
        let at_k = {
            let v = e2.replay.as_mut().unwrap();
            v.painter.flush();
            v.painter.rgba().to_vec()
        };
        let (mut e3, mut s3) = sheet(300, 300);
        open_file(&mut e3, &mut s3, read(&path).unwrap());
        e3.apply(&mut s3, &Action::Other(format!("{TO}{}", CHECKPOINT + 5)));
        settle(&mut e3, &mut s3);
        let fresh = {
            let v = e3.replay.as_mut().unwrap();
            v.painter.flush();
            v.painter.rgba().to_vec()
        };
        assert!(at_k == fresh, "scrubbing back paints the same picture");
        // drawing along: the next stroke as a ghost; drawn on it, a high score
        e2.apply(&mut s2, &Action::Other(ALONG.into()));
        e2.tick(&mut s2, Instant::now());
        let ghost = s2.replay.as_ref().unwrap().ghost.clone();
        assert!(ghost.len() > 2);
        let (a, b) = (ghost[0], *ghost.last().unwrap());
        s2.tool = Tool::Brush;
        line(&mut e2, &mut s2, a, b);
        e2.tick(&mut s2, Instant::now());
        let ui = s2.replay.as_ref().unwrap();
        assert_eq!(ui.scores.len(), 1);
        assert!(ui.scores[0].1 > 8.0, "{:?}", ui.scores);
    }

    #[test]
    fn hidden_layers_and_empty_frames_are_never_shared() {
        let (mut e, mut s) = sheet(120, 90);
        line(&mut e, &mut s, (10.0, 10.0), (100.0, 20.0));
        let li = s.active_layer;
        s.layers[li].visible = false;
        assert!(make(&mut e, &s).is_err() || make(&mut e, &s).unwrap().strokes.is_empty());
        s.layers[li].visible = true;
        assert_eq!(make(&mut e, &s).unwrap().strokes.len(), 1);
        // not a replay
        let dir = crate::paths::test_root().join("replay");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("junk.krreplay"), b"no").unwrap();
        assert!(read(&dir.join("junk.krreplay")).is_err());
    }
}
