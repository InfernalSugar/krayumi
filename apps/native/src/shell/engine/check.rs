//! Check my drawing (S15-T01): a button (Help › Check my drawing, Ctrl+Shift+K) that critiques the
//! drawing you made, with no reference to compare against. Two ways, each switched on in
//! Settings › Drawing checks (both off at first):
//!
//! - **With maths:** the app's own rules ([`critique`]): tangents, wobbly and feathered
//!   lines, values, the eye pulled to the edge, perspective against the guides, colours
//!   outside the gamut mask. Free, offline, the same answer every time.
//! - **With AI:** the person's own ChatGPT (through the Codex app) or API key
//!   ([`crate::ai`]), asked on another thread.
//!
//! Results show in a card beside the canvas, ranked, with praise; their marks are drawn
//! over the canvas, never on the picture.

use std::sync::mpsc;

use super::Engine;
use super::tools::lines_tool;
use crate::ai::{self, AiReport, AiSettings};
use crate::state::State;

/// The Check card and what it shows (in [`State::check`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CheckUi {
    pub open: bool,
    pub maths: Option<critique::Report>,
    /// the AI's answer, or why there's none
    pub ai: Option<Result<AiReport, String>>,
    pub ai_busy: bool,
    /// the maths checks running (on another thread)
    pub maths_busy: bool,
    /// who's asked (for the card's heading)
    pub ai_name: String,
    /// marks shown over the canvas
    pub marks: bool,
    /// checks run (for practice)
    pub runs: u32,
    /// Settings › Drawing checks: the AI settings as being edited (loaded once), the key
    /// typed (not shown back), the Codex app's state
    pub ai_settings: Option<AiSettings>,
    pub key_typed: String,
    pub codex: Option<(bool, String)>,
    pub codex_asked: bool,
    /// Proportions (S20-T15): the style (in `Style::ALL`; None: Teen), a figure rather than
    /// a face, marks being tapped on the canvas and those tapped, what they found (fixes,
    /// praise), and how often it was done (for practice)
    pub prop_style: Option<usize>,
    pub prop_body: bool,
    pub marking: bool,
    pub taps: Vec<(f32, f32)>,
    pub prop: Option<(Vec<critique::Finding>, Vec<String>)>,
    pub prop_runs: u32,
    /// a figure's view (#1140): None works it out (the perspective guide's horizon, or
    /// straight on), else `View::ALL`'s; and whether it's sitting, crouching or bending
    pub prop_view: Option<usize>,
    pub prop_posed: bool,
}

/// The Proportions actions.
pub const PROP_STYLE: &str = "Check: proportions style ";
/// A figure's view: "auto", or its index in `View::ALL`; and the pose switched.
pub const PROP_VIEW: &str = "Check: proportions view ";
pub const PROP_POSED: &str = "Check: proportions posed";
pub const PROP_FACE: &str = "Check: proportions face";
pub const PROP_BODY: &str = "Check: proportions body";
pub const PROP_MARK: &str = "Check: proportions mark";
pub const PROP_STOP: &str = "Check: proportions stop";
/// A tap at document (x, y) (the canvas's, and the Help's preview).
pub const PROP_TAP: &str = "Check: proportions tap ";

impl CheckUi {
    pub fn style(&self) -> critique::proportions::Style {
        critique::proportions::Style::ALL[self.prop_style.unwrap_or(2).min(3)]
    }
    /// What to tap, in order.
    pub fn steps(&self) -> &'static [&'static str] {
        if self.prop_body {
            &critique::proportions::BODY_STEPS
        } else {
            &critique::proportions::FACE_STEPS
        }
    }
}

/// The perspective guide's horizon (document y), when one is on: through its first two
/// vanishing points (one-point: its point's).
pub fn horizon(s: &State) -> Option<f32> {
    let g = &s.tooling.guides.perspective;
    let vps: Vec<_> = g.vps.iter().take((g.points as usize).min(2)).collect();
    (!vps.is_empty()).then(|| vps.iter().map(|p| p[1]).sum::<f32>() / vps.len() as f32)
}

/// Measured again (the style, the view or the pose changed), when all its marks are in.
fn remeasure(e: &Engine, s: &mut State) {
    if !s.check.marking && s.check.taps.len() == s.check.steps().len() {
        s.check.marking = true;
        if let Some(p) = s.check.taps.pop() {
            tap(e, s, p);
        }
    }
}

/// A tap while marking: kept; with the last one, the proportions measured.
pub fn tap(e: &Engine, s: &mut State, at: (f32, f32)) {
    let c = &mut s.check;
    if !c.marking {
        return;
    }
    c.taps.push(at);
    if c.taps.len() < c.steps().len() {
        return;
    }
    c.marking = false;
    let size = (e.painter.width() as f32, e.painter.height() as f32);
    let style = c.style();
    let (top, chin, feet) = (c.taps[0], c.taps[1], c.taps[2]);
    let picked_view = c.prop_view;
    let view = match picked_view {
        Some(i) => critique::proportions::View::ALL[i.min(2)],
        None => horizon(s)
            .map(|y| critique::proportions::view_from_horizon(y, top, chin, feet))
            .unwrap_or_default(),
    };
    let c = &mut s.check;
    c.prop = Some(if c.prop_body {
        critique::proportions::body_seen(top, chin, feet, style, size, view, !c.prop_posed)
    } else {
        critique::proportions::FaceMarks::of(&c.taps)
            .map(|m| critique::proportions::face(&m, style, size))
            .unwrap_or_default()
    });
    c.prop_runs += 1;
    c.marks = true;
}

/// The engine's side: the AI being asked.
#[derive(Default)]
pub struct Check {
    job: Option<mpsc::Receiver<Result<AiReport, String>>>,
    maths: Option<mpsc::Receiver<critique::Report>>,
    codex: Option<mpsc::Receiver<(bool, String)>>,
}

impl std::fmt::Debug for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Check")
            .field("asking", &self.job.is_some())
            .finish()
    }
}

/// The maths checks' input: the picture as it shows, every stroke the app knows (editable
/// ones, and those logged), the perspective guide's points and the gamut mask.
pub fn input(e: &mut Engine, s: &mut State) -> critique::Input {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let (w, h) = (e.painter.width(), e.painter.height());
    let mut strokes = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<(u32, bool)> = e
        .painter
        .layers()
        .iter()
        .map(|l| (l.id, l.props.visible))
        .collect();
    for (id, visible) in ids {
        if !visible {
            continue;
        }
        let d = e.painter.layer_drawing(id);
        if d == 0 {
            continue;
        }
        let list = lines_tool::strokes_of_drawing(e, d);
        if !list.is_empty() {
            seen.insert(d);
        }
        for x in list.iter().filter(|x| !x.erase) {
            strokes.push(critique::Stroke {
                pts: x.pts.chunks(6).map(|p| (p[0], p[1], p[2])).collect(),
                width: (x.radius * 2.0) as f32,
            });
        }
    }
    let showing: std::collections::HashSet<u32> = e
        .painter
        .layers()
        .iter()
        .filter(|l| l.props.visible)
        .map(|l| e.painter.layer_drawing(l.id))
        .collect();
    for st in e.strokelog.strokes() {
        let Some(d) = st.drawing else { continue };
        if st.eraser || seen.contains(&d) || !showing.contains(&d) {
            continue;
        }
        strokes.push(critique::Stroke {
            pts: st.points.iter().map(|p| (p.0, p.1, p.2)).collect(),
            width: super::brushes::diameter(&st.brush, st.size),
        });
    }
    let g = &s.tooling.guides;
    let vanishing = g
        .perspective
        .vps
        .iter()
        .take(g.perspective.points as usize)
        .map(|p| (p[0], p[1]))
        .collect();
    let gamut = s.gamut.clone().map(|m| {
        let f: std::sync::Arc<dyn Fn(f32, f32) -> bool + Send + Sync> =
            std::sync::Arc::new(move |hue: f32, sat: f32| {
                // (the wheel: red at the top, clockwise; saturation out from the middle)
                let a = hue.to_radians();
                m.contains([sat * a.sin(), -sat * a.cos()])
            });
        f
    });
    critique::Input {
        doc_w: w as f32,
        doc_h: h as f32,
        w,
        h,
        rgba: e.painter.rgba().to_vec(),
        strokes,
        vanishing,
        gamut,
        off: s.settings.check_off.clone(),
    }
}

/// What the AI is told about the drawing besides the picture: numbers only (names from a
/// project, possibly someone else's, could carry instructions).
fn context(e: &Engine) -> String {
    let layers = e
        .painter
        .layers()
        .iter()
        .filter(|l| l.props.visible)
        .count();
    format!(
        "{} × {} px, {layers} visible layer(s).",
        e.painter.width(),
        e.painter.height()
    )
}

/// The Check actions (`Check: …`). Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        "Check: run" => {
            let ai = s.settings.check_ai
                && crate::shell::features::on(&s.settings, crate::shell::features::AI);
            run(e, s, s.settings.check_maths, ai)
        }
        // (Help's preview: the maths checks whatever Settings say)
        "Check: run maths" => run(e, s, true, false),
        "Check: close" => {
            s.check.open = false;
            e.check.job = None;
            e.check.maths = None;
            s.check.ai_busy = false;
            s.check.maths_busy = false;
        }
        "Check: marks" => s.check.marks = !s.check.marks,
        PROP_FACE | PROP_BODY => {
            s.check.prop_body = name == PROP_BODY;
            s.check.marking = false;
            s.check.taps.clear();
        }
        PROP_MARK => {
            s.check.open = true;
            s.check.marking = true;
            s.check.taps.clear();
            s.check.prop = None;
        }
        PROP_STOP => {
            s.check.marking = false;
            s.check.taps.clear();
        }
        PROP_POSED => {
            s.check.prop_posed = !s.check.prop_posed;
            remeasure(e, s);
        }
        n if n.starts_with(PROP_VIEW) => {
            let v = n[PROP_VIEW.len()..].trim();
            s.check.prop_view = v.parse::<usize>().ok().map(|i| i.min(2));
            remeasure(e, s);
        }
        n if n.starts_with(PROP_STYLE) => {
            if let Ok(i) = n[PROP_STYLE.len()..].trim().parse::<usize>() {
                s.check.prop_style = Some(i.min(3));
                // (marks already tapped: measured again for this style)
                if !s.check.marking && s.check.taps.len() == s.check.steps().len() {
                    s.check.marking = true;
                    let last = s.check.taps.pop();
                    if let Some(p) = last {
                        tap(e, s, p);
                    }
                }
            }
        }
        n if n.starts_with(PROP_TAP) => {
            let v: Vec<f32> = n[PROP_TAP.len()..]
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if v.len() == 2 {
                tap(e, s, (v[0], v[1]));
            }
        }
        "Check: codex status" => {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(ai::codex_status());
            });
            e.check.codex = Some(rx);
            s.check.codex = None;
        }
        _ => return false,
    }
    true
}

fn run(e: &mut Engine, s: &mut State, maths: bool, with_ai: bool) {
    // (one check at a time: a second press while one is asked would pay twice)
    if s.check.ai_busy || s.check.maths_busy {
        s.check.open = true;
        return;
    }
    s.check.open = true;
    s.check.marks = true;
    s.check.maths = None;
    s.check.ai = None;
    s.check.ai_busy = false;
    e.check.job = None;
    e.check.maths = None;
    if !maths && !with_ai {
        return;
    }
    s.check.runs += 1;
    let need_pic = maths || with_ai;
    let inp = if need_pic { Some(input(e, s)) } else { None };
    // (the maths on another thread: a drawing of thousands of strokes never holds the
    // window up)
    if maths && let Some(i) = &inp {
        let i = i.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(critique::check(&i));
        });
        e.check.maths = Some(rx);
        s.check.maths_busy = true;
    }
    if with_ai {
        let a = s.check.ai_settings.clone().unwrap_or_else(ai::load);
        s.check.ai_name = match a.provider {
            ai::Provider::Codex => "ChatGPT".into(),
            ai::Provider::OpenAi => "OpenAI".into(),
            ai::Provider::Claude => "Claude".into(),
        };
        if !a.ready() {
            s.check.ai = Some(Err(
                "Add your API key in Settings › Drawing checks to ask the AI.".into(),
            ));
            return;
        }
        let Some(i) = inp else { return };
        let ctx = context(e);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = ai::png_of(i.w, i.h, &i.rgba).and_then(|png| ai::critique(&a, &png, &ctx));
            let _ = tx.send(r);
        });
        e.check.job = Some(rx);
        s.check.ai_busy = true;
    }
}

/// Once a loop: the AI's answer, when it comes; the Codex app's state. Whether the
/// interface changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let mut changed = false;
    if s.check.ai_settings.is_none() && s.dialogs.settings.open {
        s.check.ai_settings = Some(ai::load());
        changed = true;
    }
    if let Some(rx) = &e.check.job {
        match rx.try_recv() {
            Ok(r) => {
                s.check.ai = Some(r);
                s.check.ai_busy = false;
                e.check.job = None;
                changed = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                s.check.ai = Some(Err("the AI's answer was lost".into()));
                s.check.ai_busy = false;
                e.check.job = None;
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if let Some(rx) = &e.check.maths {
        match rx.try_recv() {
            Ok(r) => {
                // (what it found, for the monthly report: S17-T14)
                crate::shell::reports_ui::note_check(&r);
                s.check.maths = Some(r);
                // (a drawing checked: a daily challenge, S17-T24)
                crate::xp::note(crate::challenges::Event::Check);
                s.check.maths_busy = false;
                e.check.maths = None;
                changed = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                s.check.maths_busy = false;
                e.check.maths = None;
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if let Some(rx) = &e.check.codex
        && let Ok(st) = rx.try_recv()
    {
        s.check.codex = Some(st);
        e.check.codex = None;
        changed = true;
    }
    changed
}

/// Waits for the maths checks running (for checks and the help preview).
pub fn wait_for_maths(e: &mut Engine, s: &mut State) {
    if let Some(rx) = e.check.maths.take() {
        if let Ok(r) = rx.recv_timeout(std::time::Duration::from_secs(60)) {
            s.check.maths = Some(r);
        }
        s.check.maths_busy = false;
    }
}

/// Whether the AI is being waited for (the window wakes to look).
pub fn waiting(e: &Engine) -> bool {
    e.check.job.is_some() || e.check.codex.is_some() || e.check.maths.is_some()
}
