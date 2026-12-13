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
pub const LESSONS_BACK: &str = "Drills: lessons";
/// The warm-up (`engine::warmup`): start one as Settings choose; its length (then the
/// minutes), weak spots first or not, a drill in or out (then its id); at its end, keep the
/// tab (Save as…) or close it, nothing kept.
pub const WARM: &str = "Drills: warm up";
pub const WARM_LENGTH: &str = "Drills: warm length ";
pub const WARM_WEAK: &str = "Drills: warm weak";
pub const WARM_TOGGLE: &str = "Drills: warm drill ";
pub const KEEP_IT: &str = "Drills: keep";
pub const DISCARD: &str = "Drills: discard";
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
    /// when the last round was scored (a warm-up moves on by itself)
    pub scored_at: Option<Instant>,
    /// a warm-up: its rounds' drills, and its summary once done
    pub warmup: Option<WarmRun>,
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
        match &self.warmup {
            Some(w) => w.plan.len() as u32,
            None => drills::drill(&self.id).map_or(1, |d| d.rounds),
        }
    }

    /// This round's time limit in seconds (None: untimed).
    pub fn limit(&self) -> Option<u32> {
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
    drills::SKILL_NAMES
        .iter()
        .map(|&(id, name)| {
            let lasts: Vec<f64> = drills::drills()
                .iter()
                .filter(|dr| dr.skill == id)
                .filter_map(|dr| res.iter().rev().find(|r| r.id == dr.id).map(|r| r.avg))
                .collect();
            let v = (!lasts.is_empty()).then(|| lasts.iter().sum::<f64>() / lasts.len() as f64);
            (id, name, v)
        })
        .collect()
}

/// Asks for a drill: in a new tab (or here, on the start page), its canvas made, then the
/// first round.
pub fn ask(s: &mut State, id: &str) {
    if drills::drill(id).is_none() && warmup::decode(id).is_none() {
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
    // a warm-up's scored round shows for a moment, then the next comes
    let move_on = s.drills.session.as_ref().is_some_and(|ss| {
        ss.warmup.is_some()
            && ss.phase == Phase::Scored
            && ss
                .scored_at
                .is_some_and(|t| t.elapsed().as_millis() >= warmup::SHOW_MS)
    });
    if move_on {
        next(e, s);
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
    let plan = warmup::decode(id);
    let id = plan.as_ref().map_or(id, |p| p[0].as_str());
    let Some(d) = drills::drill(id) else {
        return;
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
    use_brush(s, d);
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
        scored_at: None,
        warmup: plan.map(|plan| WarmRun {
            plan,
            summary: None,
        }),
    });
    s.project.unsaved = false;
    setup_round(e, s);
}

/// The drill's own brush (the website's drill toolbar).
fn use_brush(s: &mut State, d: &drills::Drill) {
    s.tool = Tool::Brush;
    let (brush, px) = brush_of(&d.brush);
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
    let Some(d) = drills::drill(&ss.id) else {
        return;
    };
    let seed = ss.seed.wrapping_add(ss.round.wrapping_mul(7919));
    let t = drills::target(&ss.id, seed, W as f64, H as f64).unwrap_or_default();
    let n = (W * H * 4) as usize;
    let guide = t
        .guide
        .as_deref()
        .and_then(|g| drills::render::rasterize(g, W, H))
        .unwrap_or_else(|| vec![0; n]);
    let prompt = drills::render::rasterize(&t.prompt, PROMPT_W, PROMPT_H).unwrap_or_default();
    let (gl, dl) = (ss.guide_layer, ss.draw_layer);
    ss.target = t;
    ss.prompt = Arc::new(prompt);
    ss.phase = Phase::Drawing;
    ss.tips.clear();
    ss.praise = None;
    ss.fit = true;
    ss.started = Instant::now();
    ss.log_from = e.strokelog.strokes().count();
    let blind = d.blind;
    // the last round's pen and snapped shape let go: a shape left editable is drawn again
    // by undoing its stroke, which would bring the last round's pixels back over this one
    if e.is_stroking() {
        e.abandon_stroke();
    }
    e.shape_edit = None;
    e.shape_due = None;
    s.tooling.shape_handles.clear();
    s.tooling.shape_now = None;
    s.tooling.shape_kept = None;
    s.tooling.shape_alts.clear();
    s.tooling.shape_moving = false;
    e.painter.flush();
    put(e, gl, &guide);
    put(e, dl, &vec![0; n]);
    // (each round's undo is its own: undo never reaches back into the last round)
    e.painter.clear_history();
    // a blind drill: the ink stays hidden until the round ends
    set_hidden(e, dl, blind);
    colour::activate(e, s, dl);
    s.tool = Tool::Brush;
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
    let Some(d) = drills::drill(&ss.id) else {
        return;
    };
    let rgba = e.painter.layer_rgba(ss.draw_layer);
    let drawing = drills::score::to_gray(&rgba);
    let answer = drills::render::gray(&ss.target.answer, W, H).unwrap_or_default();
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
        (None, None) => (
            vec![Tip {
                title: "Nothing drawn yet".into(),
                text: "Draw on the canvas, then press Done.".into(),
                lesson: None,
            }],
            None,
        ),
    };
    let dl = ss.draw_layer;
    let blind = d.blind;
    let ss = s.drills.session.as_mut().unwrap();
    ss.scores.push(r.score);
    ss.tips = tips;
    ss.praise = praise;
    ss.phase = Phase::Scored;
    ss.scored_at = Some(Instant::now());
    s.drills.rounds_done += 1;
    if blind {
        set_hidden(e, dl, false);
    }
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
        let r = DrillResult {
            id: ss.id.clone(),
            at: now_ms(),
            avg: (avg * 10.0).round() / 10.0,
            rounds: ss.scores.clone(),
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
                s.drills.tab = t.min(2);
                s.drills.open = true;
            }
        }
        n if n.starts_with(LESSON) => {
            let id = n[LESSON.len()..].trim();
            if drills::lessons::lesson(id).is_some() {
                s.drills.open = true;
                s.drills.tab = 1;
                s.drills.lesson = Some(id.to_string());
                s.drills.lessons_read += 1;
            }
        }
        DONE => done(e, s),
        NEXT => next(e, s),
        AGAIN => {
            if let Some(ss) = s.drills.session.as_mut() {
                ss.seed = ss.seed.wrapping_add(104_729);
                ss.round = 0;
                ss.scores.clear();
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
        let dl = s.drills.session.as_ref().unwrap().draw_layer;
        let ink = |e: &Engine| {
            e.painter
                .layer_rgba(dl)
                .chunks(4)
                .filter(|p| p[3] > 0)
                .count()
        };
        draw(&mut e, &mut s, &line((100.0, 100.0), (400.0, 250.0)));
        assert!(ink(&e) > 0, "drawn in the first round");
        done(&mut e, &mut s);
        next(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        assert!(
            e.shape_edit.is_none() && s.tooling.shape_now.is_none(),
            "no shape to edit"
        );
        assert_eq!(s.drills.session.as_ref().unwrap().round, 1);
        assert_eq!(ink(&e), 0, "the new round starts clear");
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(ink(&e), 0, "undo doesn't bring the last round back");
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
        assert_eq!(
            ss.limit(),
            Some(warmup::ROUND_SECS),
            "warm-up rounds are timed"
        );
        for (i, id) in plan.iter().enumerate() {
            assert_eq!(&s.drills.session.as_ref().unwrap().id, id, "round {i}");
            draw(&mut e, &mut s, &line((200.0, 300.0), (600.0, 300.0)));
            // the time runs out: scored by itself
            s.drills.session.as_mut().unwrap().started =
                Instant::now() - std::time::Duration::from_secs(60);
            tick(&mut e, &mut s);
            assert_eq!(s.drills.session.as_ref().unwrap().phase, Phase::Scored);
            // a moment later, the next round (or the end) comes by itself
            tick(&mut e, &mut s);
            assert_eq!(
                s.drills.session.as_ref().unwrap().phase,
                Phase::Scored,
                "not at once"
            );
            s.drills.session.as_mut().unwrap().scored_at =
                Some(Instant::now() - std::time::Duration::from_secs(5));
            tick(&mut e, &mut s);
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
