//! Drills in the app (M6-T06, #626): the website's fundamentals drills, played on the
//! canvas with your own brush and scored by the same grader (`crates/drills`: the same
//! target for the same seed, the same score).
//!
//! A drill opens in a tab of its own (an 800 × 600 canvas, as the website's): a locked
//! **Drill guide** layer on top (the marks the website shows over its canvas, never graded)
//! and **Your drawing** under it. Each round has a fresh target, shown in the drill's card
//! beside the canvas; Done scores it (the drawing layer only, on white) with the grader's
//! tips and the lessons they link to; after the last round the average is kept with your
//! results (config `drills.json`, the last 200), for the Drills window's "last" scores.

use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::Engine;
use super::pictures;
use super::tools::colour;
use super::warmup;
use crate::state::{Action, State, Tool};

/// The Help menu's item.
pub const OPEN: &str = "Drills and lessons…";
/// Actions: start a drill (then its id), score the round, the next round, play it again,
/// stop, close the list.
pub const START: &str = "Drills: start ";
pub const DONE: &str = "Drills: done";
pub const NEXT: &str = "Drills: next";
pub const AGAIN: &str = "Drills: again";
pub const STOP: &str = "Drills: stop";
pub const CLOSE: &str = "Drills: close";
/// The window's tab (then 0–2), a lesson to read (then its id), back to the list.
pub const TAB: &str = "Drills: tab ";
pub const LESSON: &str = "Drills: lesson ";
/// A lesson's Study from references: Find references opened on `<category>|<query>`.
pub const LESSON_REFS: &str = "Drills: lesson references ";
pub const LESSONS_BACK: &str = "Drills: lessons";
/// The warm-up (`engine::warmup`): start one as Settings choose; its length (then the
/// minutes), weak spots first or not, a drill in or out (then its id); at its end, keep the
/// tab (Save as…) or close it, nothing kept.
pub const WARM: &str = "Drills: warm up";
pub const WARM_LENGTH: &str = "Drills: warm length ";
pub const WARM_WEAK: &str = "Drills: warm weak";
/// Rounds with a time limit, or none (drills and warm-ups).
pub const TIMER: &str = "Drills: timer";
pub const WARM_TOGGLE: &str = "Drills: warm drill ";
pub const KEEP_IT: &str = "Drills: keep";
pub const DISCARD: &str = "Drills: discard";
/// From pictures (`engine::pictures`): today's picture; a timed drawing or a gesture
/// session as the Pictures tab has them set; the tab's choices (then the value).
pub const DAILY: &str = "Drills: daily";
pub const TIMED: &str = "Drills: timed";
pub const GESTURE: &str = "Drills: gesture";
pub const PIC_CATEGORY: &str = "Drills: picture category ";
pub const PIC_TIME: &str = "Drills: timed time ";
pub const PIC_COUNT: &str = "Drills: gesture count ";
pub const PIC_SECS: &str = "Drills: gesture time ";
/// The Drills window's tabs: 0 drills, 1 lessons, 2 progress, 3 pictures.
pub const TABS: usize = 5;
/// The drills' canvas (the website's).
pub const W: u32 = 800;
pub const H: u32 = 600;
/// The target as the card shows it.
pub const PROMPT_W: u32 = 400;
pub const PROMPT_H: u32 = 300;
/// Results kept.
const KEEP: usize = 200;

pub const GUIDE_NAME: &str = "Drill guide";
pub const DRAW_NAME: &str = "Your drawing";

/// The three brushes the drills use (the website's drill toolbar): id, size in px.
pub fn brush_of(kind: &str) -> (&'static str, f32) {
    match kind {
        "pencil" => ("deevad-2b-pencil", 5.0),
        "marker" => ("classic-marker-fat", 24.0),
        _ => ("ramon-thin-pen", 4.0),
    }
}

/// One finished session, as the website keeps it (`pp.drills`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrillResult {
    pub id: String,
    /// ms since the epoch
    pub at: u64,
    /// mean round score, 1–10
    pub avg: f64,
    pub rounds: Vec<f64>,
    /// the scale it's scored on ([`SCALE`]); kept without one: the first
    #[serde(default = "first_scale")]
    pub scale: u8,
}

/// The scale drills are scored on now: 2, how many px off (2026-12-28). On the first, most
/// drills gave nearly everything a 9 or more, so the two aren't compared or averaged.
pub const SCALE: u8 = 2;

fn first_scale() -> u8 {
    1
}

/// A tip after a round: title, text, the lesson it links to.
#[derive(Debug, Clone, PartialEq)]
pub struct Tip {
    pub title: String,
    pub text: String,
    pub lesson: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// waiting for this round's picture (`engine::pictures`)
    Loading,
    Drawing,
    /// the round scored, its result showing
    Scored,
    /// every round played
    Done,
}

/// A drill being played.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub seed: u32,
    /// 0-based
    pub round: u32,
    pub phase: Phase,
    pub scores: Vec<f64>,
    pub target: drills::Target,
    /// the target as the card shows it (straight RGBA8, PROMPT_W × PROMPT_H)
    pub prompt: Arc<Vec<u8>>,
    pub guide_layer: u32,
    pub draw_layer: u32,
    /// the stroke log's length when the round began (its strokes come after)
    pub log_from: usize,
    pub started: Instant,
    /// the last round's tips, and praise
    pub tips: Vec<Tip>,
    pub praise: Option<String>,
    /// the canvas to be fitted beside the card (a new round)
    pub fit: bool,
    /// its rounds have a time limit (Settings; a picture session's own time always counts)
    pub timer: bool,
    /// a warm-up: its rounds' drills, and its summary once done
    pub warmup: Option<WarmRun>,
    /// played on real pictures: a picture plan, or a drill meant for one
    pub pics: Option<PicRun>,
    /// this round's picture (None: the drill's drawn target)
    pub pic: Option<pictures::Pic>,
}

/// Rounds on real pictures: the plan (None: a drill of kind `reference`, which falls back to
/// its drawn subject without them), the pictures being fetched, the day it began.
#[derive(Debug, Clone)]
pub struct PicRun {
    pub plan: Option<pictures::Plan>,
    pub fetch: pictures::Fetching,
    pub day: String,
}

impl PicRun {
    /// The pictures in so far, whether the fetch is over, why it failed.
    pub fn state(&self) -> (Vec<pictures::Pic>, bool, Option<String>) {
        self.fetch
            .lock()
            .map(|f| (f.got.clone(), f.done, f.error.clone()))
            .unwrap_or_default()
    }

    pub fn count(&self) -> (usize, u32) {
        self.fetch.lock().map_or((0, 0), |f| (f.got.len(), f.want))
    }

    fn cancel(&self) {
        if let Ok(f) = self.fetch.lock() {
            f.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// A warm-up being played: each round's drill, the summary at the end.
#[derive(Debug, Clone, Default)]
pub struct WarmRun {
    pub plan: Vec<String>,
    pub summary: Option<warmup::Summary>,
}

impl Session {
    /// The rounds in all: the warm-up's, or the drill's.
    pub fn total(&self) -> u32 {
        if let Some(p) = self.plan() {
            // (a gesture session with fewer pictures than asked for: as many as there are)
            let (got, done, _) = self.pics.as_ref().map(PicRun::state).unwrap_or_default();
            return if done {
                p.rounds().min(got.len().max(1) as u32)
            } else {
                p.rounds()
            };
        }
        match &self.warmup {
            Some(w) => w.plan.len() as u32,
            None => drills::drill(&self.id).map_or(1, |d| d.rounds),
        }
    }

    /// A picture plan's (None: a drill).
    pub fn plan(&self) -> Option<&pictures::Plan> {
        self.pics.as_ref()?.plan.as_ref()
    }

    /// This round's time limit in seconds (None: untimed).
    pub fn limit(&self) -> Option<u32> {
        if let Some(p) = self.plan() {
            return p.limit();
        }
        if !self.timer {
            return None;
        }
        let d = drills::drill(&self.id)?;
        match self.warmup {
            Some(_) => Some(warmup::round_secs(d)),
            None => d.seconds_per_round,
        }
    }
}

/// The Drills window and the drill under way (in [`State::drills`]).
#[derive(Debug, Clone, Default)]
pub struct DrillsUi {
    pub open: bool,
    /// a drill to start once its tab's canvas is ready
    pub pending: Option<String>,
    pub asked_new: bool,
    pub session: Option<Session>,
    /// your results, read once
    pub results: Option<Vec<DrillResult>>,
    /// rounds scored (for practice)
    pub rounds_done: u32,
    /// the window's tab: 0 drills, 1 lessons, 2 progress
    pub tab: usize,
    /// the lesson being read (its id)
    pub lesson: Option<String>,
    /// lessons opened (for practice)
    pub lessons_read: u32,
    /// warm-ups finished (for practice)
    pub warmups_done: u32,
    /// lesson diagrams drawn: key → (w, h, straight RGBA8)
    pub pictures: std::collections::HashMap<String, (u32, u32, Arc<Vec<u8>>)>,
    /// rounds drawn from real pictures and scored (for practice)
    pub picture_rounds: u32,
    /// the Pictures tab's choices: the category (`pictures::CATEGORIES`' index), timed
    /// drawing's limit, the gesture session's count and time (0: the default)
    pub pic_category: usize,
    pub timed_secs: Option<u32>,
    pub gesture_count: u32,
    pub gesture_secs: u32,
}

impl DrillsUi {
    pub fn category(&self) -> &'static str {
        pictures::CATEGORIES[self.pic_category.min(pictures::CATEGORIES.len() - 1)].0
    }

    pub fn timed(&self) -> u32 {
        self.timed_secs.unwrap_or(300)
    }

    pub fn count(&self) -> u32 {
        if self.gesture_count == 0 {
            10
        } else {
            self.gesture_count
        }
    }

    pub fn secs(&self) -> u32 {
        if self.gesture_secs == 0 {
            60
        } else {
            self.gesture_secs
        }
    }
}

fn results_path() -> std::path::PathBuf {
    crate::paths::config_dir().join("drills.json")
}

/// Your results, read once.
pub fn results(d: &mut DrillsUi) -> &mut Vec<DrillResult> {
    d.results.get_or_insert_with(|| {
        if cfg!(test) {
            return Vec::new();
        }
        std::fs::read(results_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    })
}

/// The latest average for a drill.
pub fn last(d: &mut DrillsUi, id: &str) -> Option<f64> {
    results(d).iter().rev().find(|r| r.id == id).map(|r| r.avg)
}

fn save_result(d: &mut DrillsUi, r: DrillResult) {
    // (a drill finished earns XP by how it went, S17-T22)
    crate::xp::earn(
        crate::xp::Source::Drill,
        crate::xp::drill_xp(r.avg as f32),
        &r.id,
        None,
    );
    crate::xp::note(crate::challenges::Event::Drill(r.avg as f32));
    crate::courses::note(crate::courses::Event::Drill(r.id.clone(), r.avg as f32));
    let list = results(d);
    list.push(r);
    let n = list.len();
    if n > KEEP {
        list.drain(..n - KEEP);
    }
    if cfg!(test) {
        return;
    }
    if let Ok(b) = serde_json::to_vec_pretty(list) {
        let p = results_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = p.with_extension("json.new");
        let _ = std::fs::write(&tmp, b).is_ok() && std::fs::rename(&tmp, &p).is_ok();
    }
}

fn now_seed() -> u32 {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_millis() as u64);
    (ms % 2_147_483_647).max(1) as u32
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A lesson diagram drawn `w` px wide (kept): its size and pixels.
pub fn diagram(d: &mut DrillsUi, svg: &str, w: u32) -> Option<(u32, u32, Arc<Vec<u8>>)> {
    let key = format!(
        "{w}:{}",
        svg.len() as u64
            ^ (svg
                .as_bytes()
                .iter()
                .fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(*b as u64)))
    );
    if let Some(p) = d.pictures.get(&key) {
        return Some(p.clone());
    }
    // its viewBox's shape
    let vb: Vec<f32> = svg
        .split("viewBox=\"")
        .nth(1)?
        .split('"')
        .next()?
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let (vw, vh) = (*vb.get(2)?, *vb.get(3)?);
    let h = ((w as f32) * vh / vw.max(1.0)).round().max(1.0) as u32;
    let px = drills::render::rasterize(svg, w, h)?;
    let v = (w, h, Arc::new(px));
    d.pictures.insert(key, v.clone());
    Some(v)
}

/// Each skill's score, 0–10: the mean of its drills' latest averages (None: none played).
pub fn skill_scores(d: &mut DrillsUi) -> Vec<(&'static str, &'static str, Option<f64>)> {
    let res = results(d).clone();
    // (on today's scale, once there's any for the skill)
    let last = |id: &str, scale: u8| {
        res.iter()
            .rev()
            .find(|r| r.id == id && r.scale == scale)
            .map(|r| r.avg)
    };
    drills::SKILL_NAMES
        .iter()
        .map(|&(id, name)| {
            let on = |scale: u8| -> Vec<f64> {
                drills::drills()
                    .iter()
                    .filter(|dr| dr.skill == id)
                    .filter_map(|dr| last(&dr.id, scale))
                    .collect()
            };
            let mut lasts = on(SCALE);
            if lasts.is_empty() {
                lasts = on(1);
            }
            let v = (!lasts.is_empty()).then(|| lasts.iter().sum::<f64>() / lasts.len() as f64);
            (id, name, v)
        })
        .collect()
}

/// Asks for a drill: in a new tab (or here, on the start page), its canvas made, then the
/// first round.
pub fn ask(s: &mut State, id: &str) {
    if drills::drill(id).is_none() && warmup::decode(id).is_none() && pictures::decode(id).is_none()
    {
        return;
    }
    s.drills.open = false;
    if s.home.shown {
        s.drills.pending = Some(id.to_string());
        s.drills.asked_new = false;
    } else {
        s.tabs.drill_after = Some(id.to_string());
        s.tabs.ask = Some(crate::shell::tabs_ui::TabAsk::New);
    }
}

/// Each loop: a drill asked for in this tab is started once its canvas is there; a timed
/// round ends when its time is up.
pub fn tick(e: &mut Engine, s: &mut State) {
    if let Some(id) = s.tabs.drill_after.take() {
        s.drills.pending = Some(id);
        s.drills.asked_new = false;
    }
    if let Some(id) = s.drills.pending.clone() {
        let ready = !s.home.shown && (e.painter.width(), e.painter.height()) == (W, H);
        if ready && s.drills.asked_new {
            s.drills.pending = None;
            begin(e, s, &id, now_seed());
        } else if !s.drills.asked_new {
            s.drills.asked_new = true;
            s.actions.push(Action::File(format!(
                "{}{W}x{H}@12",
                super::files::NEW_SIZED
            )));
        }
    }
    let timed = s.drills.session.as_ref().and_then(|ss| {
        (ss.phase == Phase::Drawing)
            .then_some(ss.limit()?)
            .map(|secs| ss.started.elapsed().as_secs() >= secs as u64)
    });
    if timed == Some(true) {
        done(e, s);
    }
    // (a scored round stays until Next is pressed: there's time to read it)
    // waiting for a picture: this round's is in, or there won't be one
    let waiting = s.drills.session.as_ref().and_then(|ss| {
        let run = ss.pics.as_ref().filter(|_| ss.phase == Phase::Loading)?;
        let (got, done, _) = run.state();
        Some((
            got.len() > ss.round as usize,
            done,
            ss.round,
            run.plan.is_some(),
        ))
    });
    match waiting {
        Some((true, _, _, _)) => setup_round(e, s),
        // a drill without its picture: its drawn subject
        Some((false, true, _, false)) => setup_round(e, s),
        // a picture session run out of pictures part way: its end
        Some((false, true, round, true)) if round > 0 => {
            if let Some(ss) = s.drills.session.as_mut() {
                ss.round -= 1;
                ss.phase = Phase::Scored;
            }
            next(e, s);
        }
        _ => {}
    }
}

/// Seconds left in a timed round (None: not timed).
pub fn seconds_left(s: &State) -> Option<u64> {
    let ss = s.drills.session.as_ref()?;
    let secs = ss.limit()? as u64;
    Some(secs.saturating_sub(ss.started.elapsed().as_secs()))
}

/// The drill begins on this tab's canvas: its two layers, its brush, round one.
pub fn begin(e: &mut Engine, s: &mut State, id: &str, seed: u32) {
    let pic_plan = pictures::decode(id);
    let plan = warmup::decode(id);
    let id = plan.as_ref().map_or(id, |p| p[0].as_str());
    let d = drills::drill(id);
    if d.is_none() && pic_plan.is_none() {
        return;
    }
    // real pictures: a picture plan's, or a drill's meant for one (not in a warm-up: its
    // rounds are too quick to wait for downloads)
    let pics = match (&pic_plan, d) {
        (Some(p), _) => Some(PicRun {
            plan: Some(p.clone()),
            fetch: pictures::start(want_for(p, seed)),
            day: pictures::today(),
        }),
        (None, Some(d)) if d.kind == "reference" && plan.is_none() => Some(PicRun {
            plan: None,
            fetch: pictures::start(pictures::Want::ForDrill {
                n: d.rounds,
                seed: seed as u64,
            }),
            day: pictures::today(),
        }),
        _ => None,
    };
    let draw = e.painter.active_layer();
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == draw) {
        let mut p = l.props.clone();
        p.name = DRAW_NAME.into();
        e.painter.set_layer_props(draw, p, false);
    }
    let guide = e.painter.add_layer(GUIDE_NAME);
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == guide) {
        let mut p = l.props.clone();
        p.opacity = 0.8;
        p.locked = true;
        e.painter.set_layer_props(guide, p, false);
    }
    super::frames::sync(e, s);
    colour::activate(e, s, draw);
    match (d, &pic_plan) {
        (_, Some(p)) => use_brush_of(s, p.brush()),
        (Some(d), None) => use_brush(s, d),
        _ => {}
    }
    s.colour = [0.086, 0.086, 0.1, 1.0];
    s.drills.session = Some(Session {
        id: id.to_string(),
        seed,
        round: 0,
        phase: Phase::Drawing,
        scores: Vec::new(),
        target: drills::Target::default(),
        prompt: Arc::new(Vec::new()),
        guide_layer: guide,
        draw_layer: draw,
        log_from: 0,
        started: Instant::now(),
        tips: Vec::new(),
        praise: None,
        fit: true,
        timer: s.settings.drill_timer,
        warmup: plan.map(|plan| WarmRun {
            plan,
            summary: None,
        }),
        pics,
        pic: None,
    });
    s.project.unsaved = false;
    setup_round(e, s);
}

/// What a picture plan fetches.
fn want_for(p: &pictures::Plan, seed: u32) -> pictures::Want {
    match p {
        pictures::Plan::Daily => pictures::Want::Daily(pictures::today()),
        pictures::Plan::Timed { category, .. } | pictures::Plan::Gesture { category, .. } => {
            pictures::Want::Some {
                category: category.clone(),
                n: p.rounds(),
                seed: seed as u64,
            }
        }
    }
}

/// The drill's own brush (the website's drill toolbar).
fn use_brush(s: &mut State, d: &drills::Drill) {
    use_brush_of(s, &d.brush);
}

fn use_brush_of(s: &mut State, kind: &str) {
    s.tool = Tool::Brush;
    let (brush, px) = brush_of(kind);
    if crate::shell::engine::brushes::parsed(brush).is_some() {
        s.brush_id = brush.into();
    }
    s.set_brush_px(px);
}

/// The layer's pixels put in place without an undo step (unlocking it for a moment).
fn put(e: &mut Engine, id: u32, rgba: &[u8]) {
    let Some(l) = e.painter.layers().iter().find(|l| l.id == id) else {
        return;
    };
    let was = l.props.clone();
    if was.locked {
        let mut p = was.clone();
        p.locked = false;
        e.painter.set_layer_props(id, p, false);
    }
    e.painter.replace_layer_rgba(id, rgba, false);
    if was.locked {
        e.painter.set_layer_props(id, was, false);
    }
}

fn set_hidden(e: &mut Engine, id: u32, hidden: bool) {
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.opacity = if hidden { 0.0 } else { 1.0 };
        e.painter.set_layer_props(id, p, false);
    }
}

/// This round's target: the guide drawn, the drawing cleared, the card's picture.
fn setup_round(e: &mut Engine, s: &mut State) {
    let Some(ss) = s.drills.session.as_mut() else {
        return;
    };
    // this round's picture: in, or waited for (a drill without one: its drawn subject)
    let mut pic = None;
    if let Some(run) = &ss.pics {
        let (got, done, _) = run.state();
        match got.get(ss.round as usize) {
            Some(p) => pic = Some(p.clone()),
            None if !done || run.plan.is_some() => {
                ss.phase = Phase::Loading;
                ss.pic = None;
                return;
            }
            None => {}
        }
    }
    let d = drills::drill(&ss.id);
    if d.is_none() && ss.plan().is_none() {
        return;
    }
    let seed = ss.seed.wrapping_add(ss.round.wrapping_mul(7919));
    let t = match (d, &pic) {
        (Some(_), None) => drills::target(&ss.id, seed, W as f64, H as f64).unwrap_or_default(),
        _ => drills::Target::default(),
    };
    let n = (W * H * 4) as usize;
    let guide = t
        .guide
        .as_deref()
        .and_then(|g| drills::render::rasterize(g, W, H))
        .unwrap_or_else(|| vec![0; n]);
    let prompt = match &pic {
        Some(p) => (*p.prompt).clone(),
        None => drills::render::rasterize(&t.prompt, PROMPT_W, PROMPT_H).unwrap_or_default(),
    };
    let (gl, dl) = (ss.guide_layer, ss.draw_layer);
    ss.target = t;
    ss.prompt = Arc::new(prompt);
    ss.pic = pic;
    ss.phase = Phase::Drawing;
    ss.tips.clear();
    ss.praise = None;
    ss.fit = true;
    ss.started = Instant::now();
    ss.log_from = e.strokelog.strokes().count();
    let blind = d.is_some_and(|d| d.blind);
    // the last round's pen and snapped shape let go: a shape left editable is drawn again
    // by undoing its stroke, which would bring the last round's pixels back over this one
    if e.is_stroking() {
        e.abandon_stroke();
    }
    e.forget_shape(s);
    e.painter.flush();
    // (the guide too on a layer of its own each round: its last marks' pixels, replaced on the
    // same layer, could stay on the screen, dots of another drill among this one's)
    fresh_guide_layer(e, s, gl, &guide);
    // (each round on a drawing of its own: a fresh layer, the last one dropped, so no
    // stroke of an earlier round or drill comes back, kept editable or on the GPU)
    let dl = fresh_draw_layer(e, s, dl, n);
    // (each round's undo is its own: undo never reaches back into the last round)
    e.painter.clear_history();
    // a blind drill: the ink stays hidden until the round ends
    set_hidden(e, dl, blind);
    colour::activate(e, s, dl);
    s.tool = Tool::Brush;
}

/// A new guide layer with `rgba` in place of `old`, on top, locked and see-through as it was
/// (the session told so); `old` drawn over instead if there's no room for one more layer.
fn fresh_guide_layer(e: &mut Engine, s: &mut State, old: u32, rgba: &[u8]) {
    let props = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == old)
        .map(|l| l.props.clone());
    e.painter.set_active_layer(old);
    let id = e.painter.add_layer(GUIDE_NAME);
    let (Some(props), true) = (props, id != 0) else {
        put(e, old, rgba);
        return;
    };
    e.painter.replace_layer_rgba(id, rgba, false);
    e.painter.set_layer_props(id, props, false);
    e.painter.delete_layer(old);
    super::frames::sync(e, s);
    if let Some(ss) = s.drills.session.as_mut() {
        ss.guide_layer = id;
    }
}

/// A new, empty drawing layer in place of `old` (the session told so); `old` cleared
/// instead if there's no room for one more layer.
fn fresh_draw_layer(e: &mut Engine, s: &mut State, old: u32, n: usize) -> u32 {
    // (right over the old one: under the guide)
    e.painter.set_active_layer(old);
    let id = e.painter.add_layer(DRAW_NAME);
    if id == 0 {
        put(e, old, &vec![0; n]);
        return old;
    }
    e.painter.delete_layer(old);
    super::frames::sync(e, s);
    if let Some(ss) = s.drills.session.as_mut() {
        ss.draw_layer = id;
    }
    id
}

/// This round's strokes on the drawing layer, as the grader takes them.
fn round_strokes(e: &Engine, ss: &Session) -> Vec<grader::Stroke> {
    e.strokelog
        .strokes()
        .skip(ss.log_from)
        .filter(|l| l.layer == ss.draw_layer)
        .map(|l| grader::Stroke {
            brush_id: l.brush.clone(),
            eraser: l.eraser,
            points: l
                .points
                .iter()
                .map(|&(x, y, pressure, t)| grader::StrokePoint { x, y, pressure, t })
                .collect(),
        })
        .collect()
}

/// Scores the round: the drawing layer on white against the target's answer.
pub fn done(e: &mut Engine, s: &mut State) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let Some(ss) = s.drills.session.as_ref() else {
        return;
    };
    if ss.phase != Phase::Drawing {
        return;
    }
    if let (Some(p), Some(pic)) = (ss.plan(), &ss.pic) {
        let rgba = e.painter.layer_rgba(ss.draw_layer);
        let drawing = drills::score::to_gray(&rgba);
        let strokes = round_strokes(e, ss);
        let graded = pictures::grade(
            &drawing,
            pic,
            strokes,
            p.sketch(),
            ss.seed.wrapping_add(ss.round),
        );
        let (score, tips, praise) = match graded {
            Some((score, f)) => {
                let (tips, praise) = tips_of(f);
                (score, tips, praise)
            }
            None => (1.0, nothing_drawn(), None),
        };
        let Some(ss) = s.drills.session.as_mut() else {
            return;
        };
        ss.scores.push(score);
        ss.tips = tips;
        ss.praise = praise;
        ss.phase = Phase::Scored;
        s.drills.rounds_done += 1;
        s.drills.picture_rounds += 1;
        crate::xp::note(crate::challenges::Event::Picture);
        return;
    }
    let Some(d) = drills::drill(&ss.id) else {
        return;
    };
    let rgba = e.painter.layer_rgba(ss.draw_layer);
    let drawing = drills::score::to_gray(&rgba);
    // (a drill on a real picture: graded against the picture, as the website's)
    let answer = match &ss.pic {
        Some(p) => (*p.gray).clone(),
        None => drills::render::gray(&ss.target.answer, W, H).unwrap_or_default(),
    };
    let on_picture = ss.pic.is_some();
    let strokes = round_strokes(e, ss);
    let r = drills::score::grade_round(
        d, W as usize, H as usize, &drawing, &answer, &strokes, &ss.target,
    );
    // (a line drill: tips about the line itself, never the picture-matching ones about
    // proportions or missing parts, which mean nothing for one stroke)
    let line_tips = r
        .line
        .as_ref()
        .filter(|_| r.grade.is_some())
        .map(|l| line_feedback(l, ss.target.taper.is_some()));
    let line_tips = line_tips.or_else(|| r.edges.as_ref().map(edge_feedback));
    let (tips, praise) = match (&r.grade, line_tips) {
        (_, Some(t)) => t,
        (Some(g), None) => {
            let pairs: Vec<(String, f32)> = g
                .measurements
                .iter()
                .map(|m| (m.name.clone(), m.value))
                .collect();
            let f = feedback::feedback_for(
                feedback::Library::builtin(),
                &pairs,
                "fundamentals",
                "finished",
                ss.seed.wrapping_add(ss.round),
            );
            tips_of(f)
        }
        (None, None) => (nothing_drawn(), None),
    };
    let dl = ss.draw_layer;
    let blind = d.blind;
    let Some(ss) = s.drills.session.as_mut() else {
        return;
    };
    ss.scores.push(r.score);
    ss.tips = tips;
    ss.praise = praise;
    ss.phase = Phase::Scored;
    s.drills.rounds_done += 1;
    if on_picture {
        s.drills.picture_rounds += 1;
        crate::xp::note(crate::challenges::Event::Picture);
    }
    if blind {
        set_hidden(e, dl, false);
    }
}

/// The feedback's fixes as tips, and its praise.
fn tips_of(f: feedback::Feedback) -> (Vec<Tip>, Option<String>) {
    (
        f.fixes
            .into_iter()
            .map(|i| Tip {
                title: i.title,
                text: i.text,
                lesson: i.lesson,
            })
            .collect(),
        f.praise.map(|p| p.text),
    )
}

fn nothing_drawn() -> Vec<Tip> {
    vec![Tip {
        title: "Nothing drawn yet".into(),
        text: "Draw on the canvas, then press Done.".into(),
        lesson: None,
    }]
}

/// A line drill's tips, from its line's measures: how straight, whether it landed on the
/// dots, its angle, its taper (`tapered`: a line-weight round). The two that matter most,
/// and praise when it's clean.
pub(crate) fn line_feedback(
    l: &drills::score::LineMetrics,
    tapered: bool,
) -> (Vec<Tip>, Option<String>) {
    let mut tips: Vec<(f64, Tip)> = Vec::new();
    let tip = |title: &str, text: String, lesson: &str| Tip {
        title: title.into(),
        text,
        lesson: Some(lesson.into()),
    };
    // (how far off each is, 0 good to 1 bad: the worst first)
    let bad = |v: f64, good: f64, worst: f64| ((v - good) / (worst - good)).clamp(0.0, 1.0);
    let wobble = bad(l.straightness, 0.015, 0.08);
    if wobble > 0.0 {
        tips.push((
            wobble,
            tip(
                "Not quite straight",
                format!(
                    "The line bends away from straight by about {}% of its length. Ghost the \
                     motion a few times over the paper, then draw in one quick stroke from \
                     the shoulder: slow lines wobble.",
                    (l.straightness * 100.0).round().max(1.0)
                ),
                "one-confident-stroke",
            ),
        ));
    }
    if let Some(e) = l.endpoint_error {
        let off = bad(e, 0.03, 0.22);
        if off > 0.0 {
            tips.push((
                off,
                tip(
                    "Missed the dots",
                    format!(
                        "Your ends landed about {}% of the line's length from the dots. Start \
                         with the pen right on the first dot and keep your eye on the second \
                         while you draw, not on the pen.",
                        (e * 100.0).round().max(1.0)
                    ),
                    "one-confident-stroke",
                ),
            ));
        }
    }
    if let Some(a) = l.angle_error {
        let off = bad(a, 2.0, 20.0);
        if off > 0.0 {
            tips.push((
                off,
                tip(
                    "The angle is off",
                    format!(
                        "About {}° away from the reference's angle. Compare the line with a \
                         true vertical or horizontal first, say how far it leans, then copy \
                         that lean.",
                        a.round().max(1.0)
                    ),
                    "measuring-with-units",
                ),
            ));
        }
    }
    if tapered {
        match l.taper {
            None => tips.push((
                0.5,
                tip(
                    "No pen pressure read",
                    "Line weight comes from pressing harder and lighter, which only a pen \
                     with pressure can do. With a mouse only how straight the line is and \
                     where it lands count."
                        .into(),
                    "line-weight",
                ),
            )),
            Some(t) => {
                let flat = bad(-t.drop, -0.6, -0.05);
                if flat > 0.0 {
                    tips.push((
                        flat,
                        tip(
                            "Not much taper",
                            "The line is nearly as thick at the end as at the start. Press \
                             firmly on the big dot, then lift off steadily as you travel so \
                             it ends thin at the small ring."
                                .into(),
                            "line-weight",
                        ),
                    ));
                }
                let shaky = (1.0 - t.steadiness).clamp(0.0, 1.0);
                if shaky > 0.35 {
                    tips.push((
                        shaky * 0.8,
                        tip(
                            "The thickness jumps",
                            "The weight goes thick and thin again along the way. Ease off \
                             in one smooth movement instead of in steps."
                                .into(),
                            "line-weight",
                        ),
                    ));
                }
            }
        }
    }
    tips.sort_by(|a, b| b.0.total_cmp(&a.0));
    let praise = if tips.is_empty() {
        Some(if tapered {
            "Clean line: straight, on the dots, and tapering nicely.".to_string()
        } else {
            "Clean line: straight and on target.".to_string()
        })
    } else if wobble == 0.0 {
        Some("Lovely straight line.".to_string())
    } else {
        None
    };
    (tips.into_iter().take(2).map(|t| t.1).collect(), praise)
}

/// The tips for a drawing of several lines (squares, boxes, circles, curves): what cost it
/// the most, the two worst; praise when they're clean.
pub(crate) fn edge_feedback(m: &drills::edges::EdgeMetrics) -> (Vec<Tip>, Option<String>) {
    let tip = |title: &str, text: String, lesson: &str| Tip {
        title: title.into(),
        text,
        lesson: Some(lesson.into()),
    };
    let mut tips: Vec<(f64, Tip)> = Vec::new();
    let missing = 1.0 - m.coverage;
    if missing > 0.12 {
        tips.push((
            missing * 1.5,
            tip(
                "Some of it isn't there",
                format!(
                    "About {}% of the lines are missing, or too far off to tell. Check your \
                     drawing against the target line by line before you press Done.",
                    (missing * 100.0).round()
                ),
                "measuring-with-units",
            ),
        ));
    }
    if m.extra > 0.12 {
        tips.push((
            m.extra,
            tip(
                "Lines that don't belong",
                "Some of what you drew is nowhere near the target. Ghost each line first, \
                 then draw it once, instead of searching for it on the paper."
                    .into(),
                "one-confident-stroke",
            ),
        ));
    }
    if m.doubled > 0.2 {
        tips.push((
            m.doubled,
            tip(
                "Drawn more than once",
                "You went over some lines again. One line, even a wrong one, teaches your arm \
                 more than three beside each other: ghost it, draw it once, leave it."
                    .into(),
                "one-confident-stroke",
            ),
        ));
    }
    if m.steadiness < 0.75 {
        tips.push((
            1.0 - m.steadiness,
            tip(
                "Shaky lines",
                "The lines wobble along the way. Ghost each one a few times over the paper, \
                 then draw it in one quick stroke from the shoulder: slow lines shake."
                    .into(),
                "one-confident-stroke",
            ),
        ));
    }
    if m.accuracy < 0.75 {
        tips.push((
            1.0 - m.accuracy,
            tip(
                "Off the mark",
                format!(
                    "Your lines are about {} px from where they should be, on average. Aim \
                     for the next corner with your eyes, not at the tip of the pen.",
                    m.off_px.round().max(1.0)
                ),
                "measuring-with-units",
            ),
        ));
    }
    if m.ends < 0.75 {
        tips.push((
            (1.0 - m.ends) * 0.8,
            tip(
                "Open corners",
                "Some lines stop short of their corners, or miss them. Start right on one dot \
                 and don't lift until you're on the next."
                    .into(),
                "one-confident-stroke",
            ),
        ));
    }
    tips.sort_by(|a, b| b.0.total_cmp(&a.0));
    let praise = if tips.is_empty() {
        Some("Clean, steady lines, right where they should be.".to_string())
    } else if m.steadiness >= 0.85 {
        Some("Steady, confident lines.".to_string())
    } else if m.accuracy >= 0.85 {
        Some("Everything's in the right place.".to_string())
    } else {
        None
    };
    (tips.into_iter().take(2).map(|t| t.1).collect(), praise)
}

/// The next round, or the summary after the last.
pub fn next(e: &mut Engine, s: &mut State) {
    let Some(ss) = s.drills.session.as_mut() else {
        return;
    };
    if ss.phase == Phase::Done {
        return;
    }
    if ss.warmup.is_some() {
        if ss.scores.len() as u32 >= ss.total() {
            finish_warmup(s);
            return;
        }
        ss.round += 1;
        if let Some(w) = &ss.warmup {
            ss.id = w.plan[(ss.round as usize).min(w.plan.len() - 1)].clone();
        }
        if let Some(d) = drills::drill(&ss.id) {
            use_brush(s, d);
        }
        setup_round(e, s);
        return;
    }
    if ss.scores.len() as u32 >= ss.total() {
        ss.phase = Phase::Done;
        let avg = ss.scores.iter().sum::<f64>() / ss.scores.len().max(1) as f64;
        let id = match (ss.plan(), &ss.pics) {
            (Some(p), Some(run)) => p.result_id(&run.day),
            _ => ss.id.clone(),
        };
        let r = DrillResult {
            id,
            at: now_ms(),
            avg: (avg * 10.0).round() / 10.0,
            rounds: ss.scores.clone(),
            scale: SCALE,
        };
        save_result(&mut s.drills, r);
        return;
    }
    ss.round += 1;
    setup_round(e, s);
}

/// A warm-up's end: each drill's result and the warm-up's kept, the summary made.
fn finish_warmup(s: &mut State) {
    let Some(ss) = s.drills.session.as_mut() else {
        return;
    };
    let Some(w) = ss.warmup.as_ref() else {
        return;
    };
    ss.phase = Phase::Done;
    let plan = w.plan.clone();
    let scores = ss.scores.clone();
    let at = now_ms();
    let kept = warmup::results_of(&plan, &scores, at);
    let avg = kept.last().map_or(1.0, |r| r.avg);
    let before = results(&mut s.drills).clone();
    let mut summary = warmup::summarise(&before, avg, at);
    // (days drawn count towards the streak too: drawing time's, today included)
    if s.settings.drawing_time {
        let today = crate::shell::engine::drawtime::today();
        let drew = s.drawtime.log().streak(today);
        summary.streak = summary.streak.max(drew);
    }
    for r in kept {
        save_result(&mut s.drills, r);
    }
    if let Some(w) = s.drills.session.as_mut().and_then(|ss| ss.warmup.as_mut()) {
        w.summary = Some(summary);
    }
    s.drills.warmups_done += 1;
}

/// A warm-up as Settings choose it, in a tab of its own.
pub fn warm_up(s: &mut State) {
    let p = warmup::plan(
        &mut s.drills,
        &s.settings.warmup_drills.clone(),
        s.settings.warmup_minutes,
        s.settings.warmup_weak,
        now_seed(),
    );
    ask(s, &warmup::encode(&p));
}

/// The actions; whether `name` was one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OPEN => {
            s.drills.open = true;
        }
        CLOSE => s.drills.open = false,
        LESSONS_BACK => s.drills.lesson = None,
        n if n.starts_with(TAB) => {
            if let Ok(t) = n[TAB.len()..].trim().parse::<usize>() {
                s.drills.tab = t.min(TABS - 1);
                s.drills.open = true;
            }
        }
        n if n.starts_with(LESSON_REFS) => {
            // (the studio's Find references card, searched for the lesson's topic; from the
            // start page, the studio comes up first)
            let rest = &n[LESSON_REFS.len()..];
            let (cat, q) = rest.split_once('|').unwrap_or(("Real life", rest));
            s.ref_find.category = crate::shell::engine::ref_find::CATEGORIES
                .iter()
                .position(|c| c.1 == cat)
                .unwrap_or(0);
            s.ref_find.query = q.to_string();
            s.ref_find.open = true;
            s.drills.open = false;
            if s.home.shown {
                s.home.hide();
            }
            crate::shell::find_ui::search(s, q.to_string());
        }
        n if n.starts_with(LESSON) => {
            let id = n[LESSON.len()..].trim();
            if drills::lessons::lesson(id).is_some() {
                s.drills.open = true;
                s.drills.tab = 1;
                s.drills.lesson = Some(id.to_string());
                s.drills.lessons_read += 1;
                // (a course's next step, if it's this lesson: S17-T13)
                crate::courses::note(crate::courses::Event::Lesson(id.to_string()));
            }
        }
        DONE => done(e, s),
        NEXT => next(e, s),
        AGAIN => {
            if let Some(ss) = s.drills.session.as_mut() {
                ss.seed = ss.seed.wrapping_add(104_729);
                ss.round = 0;
                ss.scores.clear();
                // fresh pictures (today's stays today's)
                if let Some(run) = ss.pics.as_mut()
                    && run.plan != Some(pictures::Plan::Daily)
                {
                    run.cancel();
                    run.fetch = match &run.plan {
                        Some(p) => pictures::start(want_for(p, ss.seed)),
                        None => pictures::start(pictures::Want::ForDrill {
                            n: drills::drill(&ss.id).map_or(1, |d| d.rounds),
                            seed: ss.seed as u64,
                        }),
                    };
                }
                if let Some(w) = ss.warmup.as_mut() {
                    w.summary = None;
                    ss.id = w.plan[0].clone();
                }
                if let Some(d) = drills::drill(&ss.id) {
                    use_brush(s, d);
                }
            }
            setup_round(e, s);
        }
        WARM => warm_up(s),
        WARM_WEAK => s.settings.warmup_weak = !s.settings.warmup_weak,
        TIMER => s.settings.drill_timer = !s.settings.drill_timer,
        n if n.starts_with(WARM_LENGTH) => {
            if let Ok(m) = n[WARM_LENGTH.len()..].trim().parse::<u32>()
                && warmup::LENGTHS.contains(&m)
            {
                s.settings.warmup_minutes = m;
            }
        }
        n if n.starts_with(WARM_TOGGLE) => {
            let id = n[WARM_TOGGLE.len()..].trim();
            if warmup::POOL.contains(&id) {
                let list = &mut s.settings.warmup_drills;
                if list.iter().any(|x| x == id) {
                    // (one always stays)
                    if list.len() > 1 {
                        list.retain(|x| x != id);
                    }
                } else {
                    list.push(id.to_string());
                }
            }
        }
        KEEP_IT => {
            // kept: an ordinary project from now on
            s.drills.session = None;
            s.actions.push(Action::File(super::files::SAVE_AS.into()));
        }
        // (stopped part way: as thrown away, never left in its own project with the drill's
        // guide layer and no card to carry on with)
        STOP | DISCARD => {
            // thrown away: nothing of it is saved or recovered (taken as saved as it is:
            // the unsaved mark comes back from the drawing's history each pass, and New then
            // asked to save the practice just thrown away)
            if let Some(run) = s.drills.session.as_ref().and_then(|ss| ss.pics.as_ref()) {
                run.cancel();
            }
            s.drills.session = None;
            super::files::mark_saved(e, s);
            s.project.unsaved = false;
            if let Some(t) = s.tabs.names.get_mut(s.tabs.at) {
                t.unsaved = false;
            }
            if s.tabs.names.len() > 1 {
                s.tabs.ask = Some(crate::shell::tabs_ui::TabAsk::Close(s.tabs.at));
            } else {
                s.home.show();
            }
        }
        n if n.starts_with(START) => ask(s, n[START.len()..].trim()),
        DAILY => ask(s, &pictures::encode(&pictures::Plan::Daily)),
        TIMED => {
            let p = pictures::Plan::Timed {
                category: s.drills.category().into(),
                secs: s.drills.timed(),
            };
            ask(s, &pictures::encode(&p));
        }
        GESTURE => {
            let p = pictures::Plan::Gesture {
                category: s.drills.category().into(),
                count: s.drills.count(),
                secs: s.drills.secs(),
            };
            ask(s, &pictures::encode(&p));
        }
        n if n.starts_with(PIC_CATEGORY) => {
            if let Some(i) = pictures::CATEGORIES
                .iter()
                .position(|c| c.0 == n[PIC_CATEGORY.len()..].trim())
            {
                s.drills.pic_category = i;
            }
        }
        n if n.starts_with(PIC_TIME) => {
            if let Ok(v) = n[PIC_TIME.len()..].trim().parse::<u32>()
                && pictures::TIME_LIMITS.contains(&v)
            {
                s.drills.timed_secs = Some(v);
            }
        }
        n if n.starts_with(PIC_COUNT) => {
            if let Ok(v) = n[PIC_COUNT.len()..].trim().parse::<u32>()
                && pictures::GESTURE_COUNTS.contains(&v)
            {
                s.drills.gesture_count = v;
            }
        }
        n if n.starts_with(PIC_SECS) => {
            if let Ok(v) = n[PIC_SECS.len()..].trim().parse::<u32>()
                && pictures::GESTURE_TIMES.contains(&v)
            {
                s.drills.gesture_secs = v;
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line drill's tips are about the line (straight, on the dots, the taper), never the
    /// picture-matching ones about proportions; a mouse's flat pressure is said so.
    #[test]
    fn a_line_rounds_tips_are_about_the_line() {
        use drills::score::{LineMetrics, Taper};
        let wobbly = LineMetrics {
            straightness: 0.07,
            endpoint_error: Some(0.15),
            angle_error: None,
            taper: None,
            score: 0.3,
        };
        let (tips, praise) = line_feedback(&wobbly, true);
        let titles: Vec<&str> = tips.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(tips.len(), 2, "{titles:?}");
        assert!(titles.contains(&"Not quite straight"), "{titles:?}");
        assert!(praise.is_none());
        // a mouse on a line-weight round: told why the taper can't count
        let mouse = LineMetrics {
            straightness: 0.005,
            endpoint_error: Some(0.01),
            angle_error: None,
            taper: None,
            score: 0.9,
        };
        let (tips, _) = line_feedback(&mouse, true);
        assert_eq!(tips[0].title, "No pen pressure read");
        // a clean tapered line: praise, no tips
        let clean = LineMetrics {
            taper: Some(Taper {
                drop: 0.7,
                steadiness: 0.95,
                score: 0.95,
            }),
            ..mouse
        };
        let (tips, praise) = line_feedback(&clean, true);
        assert!(
            tips.is_empty(),
            "{:?}",
            tips.iter().map(|t| &t.title).collect::<Vec<_>>()
        );
        assert!(praise.is_some_and(|p| p.contains("tapering")));
        // an angle round off by 12°
        let angled = LineMetrics {
            straightness: 0.005,
            endpoint_error: None,
            angle_error: Some(12.0),
            taper: None,
            score: 0.5,
        };
        let (tips, _) = line_feedback(&angled, false);
        assert_eq!(tips[0].title, "The angle is off");
        assert!(tips[0].text.contains("12°"));
    }
    use crate::shell::engine::{Phase as Pen, Sample};

    /// An 800 × 600 tab with a drill begun.
    fn drill(id: &str, seed: u32) -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(W, H);
        e.tick(&mut s, Instant::now());
        s.home.shown = false;
        begin(&mut e, &mut s, id, seed);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    fn draw(e: &mut Engine, s: &mut State, pts: &[(f32, f32)]) {
        let p = |(x, y): (f32, f32), ms| Sample {
            x,
            y,
            pressure: 0.6,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(s, Pen::Down, p(pts[0], 0));
        for (i, &q) in pts.iter().enumerate().skip(1) {
            e.pointer(s, Pen::Move, p(q, i as u32 * 8));
        }
        e.pointer(s, Pen::Up, p(*pts.last().unwrap(), pts.len() as u32 * 8));
        e.tick(s, Instant::now());
    }

    fn line(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
        (0..=60)
            .map(|i| {
                let t = i as f32 / 60.0;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            })
            .collect()
    }

    /// Stopped (×) with something drawn: thrown away, and New doesn't ask to save it.
    #[test]
    fn a_stopped_drill_is_thrown_away_without_asking_to_save() {
        let (mut e, mut s) = drill("ghosted-lines", 3);
        draw(&mut e, &mut s, &line((100.0, 100.0), (300.0, 200.0)));
        e.tick(&mut s, Instant::now());
        assert!(s.project.unsaved, "drawn on");
        assert!(act(&mut e, &mut s, STOP));
        for _ in 0..3 {
            e.tick(&mut s, Instant::now());
        }
        assert!(s.drills.session.is_none());
        assert!(
            !s.project.unsaved,
            "the practice thrown away isn't unsaved work"
        );
    }

    #[test]
    fn from_the_start_page_a_drill_makes_its_canvas_then_begins() {
        let mut s = State::demo();
        let mut e = Engine::new(400, 300);
        e.tick(&mut s, Instant::now());
        s.home.shown = true;
        assert!(act(&mut e, &mut s, &format!("{START}angle-matching")));
        assert_eq!(s.drills.pending.as_deref(), Some("angle-matching"));
        for _ in 0..6 {
            e.tick(&mut s, Instant::now());
            for a in std::mem::take(&mut s.actions) {
                e.apply(&mut s, &a);
            }
        }
        assert_eq!((e.painter.width(), e.painter.height()), (W, H));
        let ss = s.drills.session.as_ref().expect("begun");
        assert_eq!(ss.id, "angle-matching");
        assert!(s.drills.pending.is_none());
        // elsewhere: a new tab is asked for, the drill going with it
        let mut s2 = State::demo();
        s2.home.shown = false;
        ask(&mut s2, "grid-copy");
        assert_eq!(s2.tabs.ask, Some(crate::shell::tabs_ui::TabAsk::New));
        assert_eq!(s2.tabs.drill_after.as_deref(), Some("grid-copy"));
    }

    #[test]
    fn a_drill_sets_up_its_guide_and_drawing_layers() {
        let (e, s) = drill("ghosted-lines", 1234);
        let ss = s.drills.session.as_ref().unwrap();
        // the website's target for the same seed and round
        let want = drills::target("ghosted-lines", 1234, 800.0, 600.0).unwrap();
        assert_eq!(ss.target, want);
        let g = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == ss.guide_layer)
            .unwrap();
        assert!(g.props.locked && g.props.name == GUIDE_NAME);
        assert_eq!(e.painter.active_layer(), ss.draw_layer);
        // the guide shows the two dots
        let (a, _) = want.segment.unwrap();
        let px = e.painter.layer_rgba(ss.guide_layer);
        let i = ((a.y as usize) * 800 + a.x as usize) * 4;
        assert!(px[i + 3] > 200, "a dot on the guide");
        assert_eq!(ss.prompt.len(), (PROMPT_W * PROMPT_H * 4) as usize);
        assert_eq!(s.brush_id, "ramon-thin-pen");
    }

    #[test]
    fn a_good_line_scores_well_and_a_wild_one_badly_with_tips() {
        let (mut e, mut s) = drill("ghosted-lines", 1234);
        let (a, b) = s.drills.session.as_ref().unwrap().target.segment.unwrap();
        draw(
            &mut e,
            &mut s,
            &line((a.x as f32, a.y as f32), (b.x as f32, b.y as f32)),
        );
        done(&mut e, &mut s);
        let good = *s.drills.session.as_ref().unwrap().scores.last().unwrap();
        assert!(good >= 7.0, "on the dots, straight: {good}");
        assert_eq!(s.drills.session.as_ref().unwrap().phase, Phase::Scored);
        // round two: a line nowhere near
        next(&mut e, &mut s);
        let ss = s.drills.session.as_ref().unwrap();
        assert_eq!(ss.round, 1);
        let want = drills::target("ghosted-lines", 1234 + 7919, 800.0, 600.0).unwrap();
        assert_eq!(ss.target, want, "the next round, seeded as the website's");
        assert!(
            e.painter
                .layer_rgba(ss.draw_layer)
                .iter()
                .skip(3)
                .step_by(4)
                .all(|&a| a == 0),
            "the drawing cleared"
        );
        draw(&mut e, &mut s, &line((20.0, 580.0), (60.0, 560.0)));
        done(&mut e, &mut s);
        let ss = s.drills.session.as_ref().unwrap();
        let bad = *ss.scores.last().unwrap();
        assert!(bad < good - 2.0, "{bad} vs {good}");
        assert_eq!(s.drills.rounds_done, 2);
    }

    /// A warm-up's next round starts on a clear canvas: nothing of the last round shows,
    /// undo can't bring it back, and the last round's snapped shape isn't editable any more
    /// (editing it would draw it again by undoing, over the new round).
    #[test]
    fn a_new_round_starts_clear_and_undo_stays_in_it() {
        let id = warmup::encode(&["ghosted-lines".into(), "ellipse-pages".into()]);
        let (mut e, mut s) = drill(&id, 5);
        let first = s.drills.session.as_ref().unwrap().draw_layer;
        let guide = s.drills.session.as_ref().unwrap().guide_layer;
        let layers = e.painter.layers().len();
        // (the drawing layer of the round under way)
        let ink = |e: &Engine, s: &State| {
            let dl = s.drills.session.as_ref().unwrap().draw_layer;
            e.painter
                .layer_rgba(dl)
                .chunks(4)
                .filter(|p| p[3] > 0)
                .count()
        };
        draw(&mut e, &mut s, &line((100.0, 100.0), (400.0, 250.0)));
        assert!(ink(&e, &s) > 0, "drawn in the first round");
        done(&mut e, &mut s);
        next(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        assert!(
            e.shape_edit.is_none() && s.tooling.shape_now.is_none(),
            "no shape to edit"
        );
        assert_eq!(s.drills.session.as_ref().unwrap().round, 1);
        // a canvas of its own: a new drawing layer, the last round's gone
        let now = s.drills.session.as_ref().unwrap().draw_layer;
        assert_ne!(now, first, "a fresh drawing layer");
        assert!(
            e.painter.layers().iter().all(|l| l.id != first),
            "the last round's layer dropped"
        );
        assert_eq!(e.painter.layers().len(), layers, "no layers pile up");
        assert_eq!(
            e.painter.active_layer(),
            now,
            "the pen draws on the new one"
        );
        assert_eq!(ink(&e, &s), 0, "the new round starts clear");
        // the guide's own layer is new too, still over the drawing, locked
        let gl = s.drills.session.as_ref().unwrap().guide_layer;
        assert_ne!(gl, guide, "a fresh guide");
        let at = |id: u32| e.painter.layers().iter().position(|l| l.id == id).unwrap();
        assert!(at(gl) > at(now), "over the drawing");
        assert!(e.painter.layers()[at(gl)].props.locked);
        assert!(
            e.painter.layers().iter().all(|l| e
                .painter
                .layer_rgba(l.id)
                .chunks(4)
                .all(|p| p[3] == 0 || l.props.name != DRAW_NAME)),
            "nothing of the last round on any drawing layer"
        );
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(ink(&e, &s), 0, "undo doesn't bring the last round back");
        assert!(
            e.painter.layers().iter().all(|l| l.id != first),
            "nor its layer"
        );
    }

    /// What the screen shows (the GPU's picture) is the round's own: none of the last drill's
    /// dots or lines, round after round, with strokes the GPU paints between.
    #[test]
    fn nothing_of_the_last_drill_stays_on_screen() {
        let Ok(gpu) = krayumi_gpu::Gpu::new() else {
            return;
        };
        let gpu = std::rc::Rc::new(gpu);
        let plan: Vec<String> = [
            "warm-squares-angles",
            "two-point-boxes",
            "line-weight-pressure",
            "warm-circles",
            "angle-matching",
            "warm-flow-curves",
            "line-weight-pressure",
        ]
        .map(String::from)
        .to_vec();
        let (mut e, mut s) = drill(&warmup::encode(&plan), 77);
        let comp = krayumi_gpu::Compositor::new(&gpu, W, H, brush::srgb_table(), 256 << 20)
            .expect("a compositor");
        let link = super::super::GpuLink {
            gpu: gpu.clone(),
            comp: std::rc::Rc::new(std::cell::RefCell::new(Some(comp))),
        };
        e.gpu_link = Some(link.clone());
        let show = |e: &mut Engine, s: &mut State| {
            e.tick(s, Instant::now());
            e.pen_flush();
            let mut c = link.comp.borrow_mut();
            let _ = e.picture_gpu(s, &link.gpu, c.as_mut().unwrap());
            let _ = c.as_mut().unwrap().composite_pending(&link.gpu);
        };
        for (i, id) in plan.iter().enumerate() {
            for _ in 0..3 {
                show(&mut e, &mut s);
            }
            // (the layers as the painter has them, against what's on the screen)
            let gp = {
                let mut c = link.comp.borrow_mut();
                c.as_mut().unwrap().read_back(&link.gpu).expect("read back")
            };
            e.gpu_late_now();
            e.painter.flush();
            let cp = e.painter.rgba().to_vec();
            let off = gp
                .chunks(4)
                .zip(cp.chunks(4))
                .filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 6))
                .count();
            assert_eq!(off, 0, "round {i} ({id}): {off} pixels aren't this round's");
            for y in [150.0, 300.0, 450.0] {
                let pts = line((120.0, y), (680.0, y + 60.0));
                for (k, &(x, y)) in pts.iter().enumerate() {
                    let at = super::super::Sample {
                        x,
                        y,
                        pressure: 0.7,
                        tilt: (0.0, 0.0),
                        ms: k as u32 * 8,
                    };
                    let ph = match k {
                        0 => super::super::Phase::Down,
                        k if k + 1 == pts.len() => super::super::Phase::Up,
                        _ => super::super::Phase::Move,
                    };
                    e.pointer(&mut s, ph, at);
                    if k % 5 == 0 {
                        show(&mut e, &mut s);
                    }
                }
                show(&mut e, &mut s);
            }
            // (every other round, the next comes with the pen still down, drawing on)
            let pen = |e: &mut Engine, s: &mut State, ph, x: f32, ms| {
                let at = super::super::Sample {
                    x,
                    y: 520.0,
                    pressure: 0.7,
                    tilt: (0.0, 0.0),
                    ms,
                };
                e.pointer(s, ph, at);
            };
            use super::super::Phase as Pen;
            if i % 2 == 0 {
                pen(&mut e, &mut s, Pen::Down, 200.0, 0);
                pen(&mut e, &mut s, Pen::Move, 300.0, 8);
                show(&mut e, &mut s);
            }
            done(&mut e, &mut s);
            show(&mut e, &mut s);
            if i % 2 == 0 {
                pen(&mut e, &mut s, Pen::Move, 420.0, 16);
            }
            next(&mut e, &mut s);
            if i % 2 == 0 {
                pen(&mut e, &mut s, Pen::Up, 430.0, 24);
            }
        }
    }

    /// Opening or making another document ends the drill: its card doesn't follow.
    #[test]
    fn another_document_ends_the_drill() {
        let (mut e, mut s) = drill("ghosted-lines", 3);
        assert!(s.drills.session.is_some());
        crate::shell::engine::files::new_sized(&mut e, &mut s, 640, 480);
        assert!(s.drills.session.is_none());
    }

    #[test]
    fn the_last_round_keeps_the_result() {
        let (mut e, mut s) = drill("silhouette-fill", 7);
        let rounds = drills::drill("silhouette-fill").unwrap().rounds;
        for _ in 0..rounds {
            draw(&mut e, &mut s, &line((300.0, 300.0), (500.0, 300.0)));
            done(&mut e, &mut s);
            next(&mut e, &mut s);
        }
        assert_eq!(s.drills.session.as_ref().unwrap().phase, Phase::Done);
        assert_eq!(results(&mut s.drills).len(), 1);
        assert!(last(&mut s.drills, "silhouette-fill").is_some());
    }

    #[test]
    fn lessons_open_and_skills_average_their_drills() {
        let mut s = State::demo();
        let mut e = Engine::new(64, 64);
        assert!(act(&mut e, &mut s, &format!("{LESSON}anime-eyes")));
        assert_eq!(
            (s.drills.tab, s.drills.lesson.as_deref()),
            (1, Some("anime-eyes"))
        );
        assert_eq!(s.drills.lessons_read, 1);
        assert!(act(&mut e, &mut s, &format!("{LESSON}no-such-lesson")));
        assert_eq!(s.drills.lessons_read, 1, "an unknown lesson isn't opened");
        let r = results(&mut s.drills);
        for (id, avg) in [
            ("ghosted-lines", 8.0),
            ("ellipse-pages", 6.0),
            ("ghosted-lines", 4.0),
        ] {
            r.push(DrillResult {
                id: id.into(),
                at: 0,
                avg,
                rounds: vec![],
                scale: SCALE,
            });
        }
        let sk = skill_scores(&mut s.drills);
        let lc = sk
            .iter()
            .find(|x| x.0 == "line_confidence")
            .unwrap()
            .2
            .unwrap();
        // ghosted lines' latest (4) and ellipse pages (6)
        assert!((lc - 5.0).abs() < 1e-9, "{lc}");
        assert!(sk.iter().find(|x| x.0 == "tone").unwrap().2.is_none());
        // a diagram is drawn once, at its viewBox's shape
        let svg = match &drills::lessons::lesson("anime-eyes").unwrap().steps[0]
            .blocks
            .iter()
            .find(|b| matches!(b, drills::lessons::Block::Diagram { .. }))
            .unwrap()
        {
            drills::lessons::Block::Diagram { svg, .. } => svg.clone(),
            _ => unreachable!(),
        };
        let (w, h, px) = diagram(&mut s.drills, &svg, 320).unwrap();
        assert_eq!((w, h), (320, 190));
        assert_eq!(px.len(), (w * h * 4) as usize);
        assert_eq!(s.drills.pictures.len(), 1);
        diagram(&mut s.drills, &svg, 320).unwrap();
        assert_eq!(s.drills.pictures.len(), 1, "kept");
    }

    #[test]
    fn nothing_drawn_scores_one_and_says_so() {
        let (mut e, mut s) = drill("grid-copy", 3);
        done(&mut e, &mut s);
        let ss = s.drills.session.as_ref().unwrap();
        assert_eq!(ss.scores, vec![1.0]);
        assert_eq!(ss.tips[0].title, "Nothing drawn yet");
    }

    #[test]
    fn a_blind_drill_hides_the_ink_until_the_round_ends() {
        let (mut e, mut s) = drill("blind-contour", 5);
        let dl = s.drills.session.as_ref().unwrap().draw_layer;
        let op = |e: &Engine| {
            e.painter
                .layers()
                .iter()
                .find(|l| l.id == dl)
                .unwrap()
                .props
                .opacity
        };
        assert_eq!(op(&e), 0.0);
        draw(&mut e, &mut s, &line((200.0, 200.0), (500.0, 300.0)));
        assert!(
            e.painter
                .layer_rgba(dl)
                .iter()
                .skip(3)
                .step_by(4)
                .any(|&a| a > 0),
            "it still paints"
        );
        done(&mut e, &mut s);
        assert_eq!(op(&e), 1.0, "shown once scored");
    }

    #[test]
    fn a_warm_up_plays_its_rounds_in_turn_and_sums_up() {
        let plan: Vec<String> = [
            "ghosted-lines",
            "ellipse-pages",
            "angle-matching",
            "ghosted-lines",
        ]
        .iter()
        .map(|x| x.to_string())
        .collect();
        let (mut e, mut s) = drill(&warmup::encode(&plan), 11);
        let ss = s.drills.session.as_ref().unwrap();
        assert_eq!(ss.id, "ghosted-lines");
        assert_eq!(ss.total(), 4);
        assert_eq!(ss.limit(), None, "no hurry unless asked for");
        for (i, id) in plan.iter().enumerate() {
            assert_eq!(&s.drills.session.as_ref().unwrap().id, id, "round {i}");
            draw(&mut e, &mut s, &line((200.0, 300.0), (600.0, 300.0)));
            // however long it takes, it waits for Done, and its score for Next
            let long = std::time::Duration::from_secs(600);
            s.drills.session.as_mut().unwrap().started = Instant::now() - long;
            tick(&mut e, &mut s);
            assert_eq!(s.drills.session.as_ref().unwrap().phase, Phase::Drawing);
            done(&mut e, &mut s);
            tick(&mut e, &mut s);
            assert_eq!(s.drills.session.as_ref().unwrap().phase, Phase::Scored);
            next(&mut e, &mut s);
        }
        let ss = s.drills.session.as_ref().unwrap();
        assert_eq!(ss.phase, Phase::Done);
        assert_eq!(ss.scores.len(), 4);
        let sum = ss
            .warmup
            .as_ref()
            .unwrap()
            .summary
            .clone()
            .expect("summed up");
        assert!(sum.line.starts_with("Your first warm-up"), "{}", sum.line);
        assert_eq!(sum.streak, 1);
        assert_eq!(s.drills.warmups_done, 1);
        // kept: each drill's result, then the warm-up's
        let ids: Vec<String> = results(&mut s.drills)
            .iter()
            .map(|r| r.id.clone())
            .collect();
        assert_eq!(
            ids,
            [
                "ghosted-lines",
                "ellipse-pages",
                "angle-matching",
                warmup::ID
            ]
        );
        assert!(last(&mut s.drills, "ellipse-pages").is_some());
        // Again: the same routine, from its first drill
        assert!(act(&mut e, &mut s, AGAIN));
        let ss = s.drills.session.as_ref().unwrap();
        assert_eq!(
            (ss.id.as_str(), ss.round, ss.phase),
            ("ghosted-lines", 0, Phase::Drawing)
        );
        assert!(ss.warmup.as_ref().unwrap().summary.is_none());
    }

    /// With Timed rounds on, a round is scored when its time is up; its score still waits.
    #[test]
    fn timed_rounds_are_a_choice() {
        let mut s0 = State::demo();
        assert!(!s0.settings.drill_timer, "off unless turned on");
        act(&mut Engine::new(8, 8), &mut s0, TIMER);
        assert!(s0.settings.drill_timer);
        let (mut e, mut s) = drill("silhouette-fill", 4);
        s.drills.session.as_mut().unwrap().timer = true;
        assert_eq!(s.drills.session.as_ref().unwrap().limit(), Some(90));
        s.drills.session.as_mut().unwrap().started =
            Instant::now() - std::time::Duration::from_secs(91);
        tick(&mut e, &mut s);
        for _ in 0..3 {
            tick(&mut e, &mut s);
            assert_eq!(s.drills.session.as_ref().unwrap().phase, Phase::Scored);
        }
    }

    /// The Fill tool's cells count, though it leaves no strokes.
    #[test]
    fn a_filled_drawing_is_scored() {
        let (mut e, mut s) = drill("warm-scribble-values", 5);
        let ss = s.drills.session.clone().unwrap();
        let right = drills::render::rasterize(&ss.target.answer, W, H).unwrap();
        put(&mut e, ss.draw_layer, &right);
        done(&mut e, &mut s);
        let got = s.drills.session.as_ref().unwrap().scores[0];
        assert!(got > 9.0, "the greys asked for: {got}");
    }

    #[test]
    fn closing_a_warm_up_keeps_nothing_and_keep_it_saves() {
        let plan = vec!["ellipse-pages".to_string()];
        let (mut e, mut s) = drill(&warmup::encode(&plan), 2);
        draw(&mut e, &mut s, &line((200.0, 300.0), (600.0, 300.0)));
        s.project.unsaved = true;
        assert!(act(&mut e, &mut s, DISCARD));
        assert!(s.drills.session.is_none());
        assert!(!s.project.unsaved, "nothing to save or recover");
        assert!(s.home.shown, "the only tab: back to the start page");
        let (mut e, mut s) = drill(&warmup::encode(&plan), 2);
        assert!(act(&mut e, &mut s, KEEP_IT));
        assert!(s.drills.session.is_none());
        assert!(
            s.actions
                .iter()
                .any(|a| matches!(a, Action::File(n) if n == super::super::files::SAVE_AS))
        );
    }

    #[test]
    fn the_warm_ups_choices_change_the_settings() {
        let mut s = State::demo();
        let mut e = Engine::new(64, 64);
        assert_eq!(s.settings.warmup_minutes, 5);
        assert!(!s.settings.warmup_offer, "off by default");
        assert!(act(&mut e, &mut s, &format!("{WARM_LENGTH}10")));
        assert_eq!(s.settings.warmup_minutes, 10);
        assert!(act(&mut e, &mut s, &format!("{WARM_LENGTH}7")));
        assert_eq!(s.settings.warmup_minutes, 10, "only 3, 5 or 10");
        assert!(act(&mut e, &mut s, WARM_WEAK));
        assert!(s.settings.warmup_weak);
        assert!(act(&mut e, &mut s, &format!("{WARM_TOGGLE}ghosted-lines")));
        assert!(
            !s.settings
                .warmup_drills
                .iter()
                .any(|x| x == "ghosted-lines")
        );
        for id in warmup::POOL {
            act(&mut e, &mut s, &format!("{WARM_TOGGLE}{id}"));
        }
        assert!(!s.settings.warmup_drills.is_empty(), "one always stays");
        // Warm up asks for a tab with the routine
        s.home.shown = false;
        assert!(act(&mut e, &mut s, WARM));
        let id = s.tabs.drill_after.clone().expect("a tab asked for");
        let p = warmup::decode(&id).expect("a warm-up");
        assert_eq!(p.len(), warmup::rounds_for(10));
        assert!(p.iter().all(|x| s.settings.warmup_drills.contains(x)));
    }
}
