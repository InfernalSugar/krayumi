//! The endless daily challenge in the app (S17-T21, [`crate::prompts`]):
//!
//! - **Drills › Pictures › Drawing prompt** ([`block`]): today's prompt and how it went, the
//!   streak; a subscriber can draw more prompts after it, and sees the whole history and the
//!   streak's stats. Everyone gets the day's own prompt.
//! - **Drawing it**: a new tab with a blank page, and a card over the canvas ([`card`]) with
//!   the prompt and the time left. *I'm done* (or the time running out) runs Check my
//!   drawing, and its report becomes the score, kept with the prompt.

use std::time::Instant;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::prompts::{self, Done, History, Prompt};
use crate::shell::kit;
use crate::state::{Action, State};

pub const START: &str = "Prompts: start";
pub const DONE: &str = "Prompts: done";
pub const QUIT: &str = "Prompts: give up";
pub const CLOSE: &str = "Prompts: close";
/// A prompt's page.
const PAGE: (u32, u32) = (1600, 1200);
/// XP for a prompt drawn and scored.
pub const PROMPT_XP: u32 = 30;
/// History rows shown without the subscription.
const FREE_ROWS: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Drawing,
    /// Check my drawing asked (its runs count when asked)
    Checking(u32),
    Scored(f32),
}

/// A prompt being drawn.
#[derive(Debug, Clone)]
pub struct Run {
    pub prompt: Prompt,
    pub started: Instant,
    pub phase: Phase,
    /// presses on the canvas since it began (none: nothing to score)
    pub strokes: u32,
    pub note: String,
    /// a course's final project (S17-T13): the course's id (scored for it, not kept as a prompt)
    pub course: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PromptsUi {
    history: Option<History>,
    /// a prompt asked for, its page still to make (in the new tab)
    pub asked: Option<Prompt>,
    /// …and the course it's the final project of
    pub asked_course: Option<String>,
    pub run: Option<Run>,
    /// what the Pictures tab says after a press (needs the subscription…)
    pub note: String,
}

impl PromptsUi {
    pub fn history(&mut self) -> &mut History {
        self.history.get_or_insert_with(|| {
            if cfg!(test) {
                History::default()
            } else {
                prompts::load()
            }
        })
    }
}

/// The day (UTC, as the daily picture: the same prompt for everyone).
fn today() -> String {
    crate::shell::engine::pictures::today()
}

/// Today's idea as the next press of Draw it would give it (the first of the day without
/// the subscription; with it, the next one).
pub fn todays(s: &mut State) -> Prompt {
    let day = today();
    let n = s.prompts.history().next_n(&day);
    let n = if crate::looks::subscriber() { n } else { 0 };
    prompts::generate(&day, n)
}

/// The prompts' actions; whether `name` was one.
pub fn act(s: &mut State, name: &str) -> bool {
    match name {
        START => start(s),
        DONE => finish(s, false),
        QUIT => {
            s.prompts.run = None;
        }
        CLOSE => {
            s.prompts.run = None;
        }
        _ => return false,
    }
    true
}

/// A course's final project (S17-T13): drawn as a prompt is, in a tab of its own, scored for
/// the course.
pub fn start_final(s: &mut State, course: &str, f: &packs::FinalProject) {
    s.prompts.note.clear();
    s.prompts.asked = Some(Prompt {
        day: today(),
        n: 0,
        subject: f.prompt.clone(),
        setting: String::new(),
        style: "Final project".into(),
        how: if f.how.is_empty() {
            format!("reach {:.1} with Check my drawing", f.bar)
        } else {
            format!("{} (reach {:.1})", f.how, f.bar)
        },
        minutes: f.minutes,
    });
    s.prompts.asked_course = Some(course.to_string());
    s.drills.open = false;
    if !s.home.shown {
        s.tabs.ask = Some(crate::shell::tabs_ui::TabAsk::New);
    }
}

/// The next prompt: the day's, or (with the subscription) one more after it.
fn start(s: &mut State) {
    let day = today();
    let n = s.prompts.history().next_n(&day);
    if n > 0 && !crate::looks::subscriber() {
        s.prompts.note =
            "You've drawn today's prompt. More prompts each day come with the subscription; a new one comes at midnight (UTC).".into();
        return;
    }
    s.prompts.note.clear();
    s.prompts.asked = Some(prompts::generate(&day, n));
    s.drills.open = false;
    crate::shell::tour::did(s, "prompts:start");
    // (on the start page: a new page here; in a project: a tab of its own)
    if !s.home.shown {
        s.tabs.ask = Some(crate::shell::tabs_ui::TabAsk::New);
    }
}

/// Each pass: the asked prompt's page made (once the new tab shows), the time watched, the
/// check's report turned into the score.
pub fn tick(f: &mut Frame, s: &mut State) {
    // (a tab about to open: the prompt goes with it, and its page is made there)
    if s.tabs.ask.is_none()
        && let Some(p) = s.prompts.asked.take()
    {
        s.actions.push(Action::File(format!(
            "{}{}x{}@12",
            crate::shell::engine::files::NEW_SIZED,
            PAGE.0,
            PAGE.1
        )));
        s.home.shown = false;
        s.prompts.run = Some(Run {
            prompt: p,
            started: Instant::now(),
            phase: Phase::Drawing,
            strokes: 0,
            note: String::new(),
            course: s.prompts.asked_course.take(),
        });
    }
    let Some(run) = s.prompts.run.as_ref() else {
        return;
    };
    let now = Instant::now();
    match run.phase.clone() {
        Phase::Drawing => {
            let left =
                (run.prompt.minutes as u64 * 60).saturating_sub(run.started.elapsed().as_secs());
            if left == 0 {
                finish(s, true);
            } else {
                // (the clock on the card, once a second)
                f.again_at(now + std::time::Duration::from_secs(1));
            }
        }
        Phase::Checking(runs) => {
            if s.check.maths_busy {
                f.again_at(now + std::time::Duration::from_millis(300));
                return;
            }
            let report = (s.check.runs >= runs)
                .then(|| s.check.maths.clone())
                .flatten();
            let Some(run) = s.prompts.run.as_mut() else {
                return;
            };
            let Some(report) = report else {
                // (the check didn't run, or ended without a report: ask again)
                run.phase = Phase::Drawing;
                run.note = "Check my drawing couldn't look at it: press I'm done again.".into();
                return;
            };
            let score = prompts::score_of(&report);
            run.phase = Phase::Scored(score);
            // (a course's final project: scored for the course)
            if let Some(course) = run.course.clone() {
                let passed = crate::shell::courses_ui::final_scored(s, &course, score);
                if let Some(run) = s.prompts.run.as_mut() {
                    run.note = if passed {
                        "Passed: the course is finished. Your certificate is on its way.".into()
                    } else {
                        "Not quite the course's bar yet: Check my drawing says what to work on. Try again when you're ready.".into()
                    };
                }
                return;
            }
            let secs = run.started.elapsed().as_secs().min(u32::MAX as u64) as u32;
            let p = run.prompt.clone();
            let (day, n, what) = (p.day.clone(), p.n, p.what());
            let h = s.prompts.history();
            h.add(Done {
                prompt: p,
                score,
                secs,
                at: crate::subscription::now_ms(),
            });
            if !cfg!(test) {
                prompts::save(h);
            }
            crate::xp::earn(
                crate::xp::Source::Challenge,
                PROMPT_XP,
                &what,
                Some(&format!("prompt:{day}:{n}")),
            );
        }
        Phase::Scored(_) => {}
    }
}

/// I'm done (or the time ran out): Check my drawing looks at it.
fn finish(s: &mut State, timed_out: bool) {
    let runs = s.check.runs;
    let Some(run) = s.prompts.run.as_mut() else {
        return;
    };
    if run.phase != Phase::Drawing {
        return;
    }
    if run.strokes == 0 {
        if timed_out {
            run.note = "Time's up, and nothing was drawn: there's nothing to score.".into();
            run.phase = Phase::Scored(0.0);
        } else {
            run.note = "Draw something first: the prompt is scored by Check my drawing.".into();
        }
        return;
    }
    run.note.clear();
    run.phase = Phase::Checking(runs + 1);
    s.actions.push(Action::Other("Check: run maths".into()));
}

fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// The card over the canvas while a prompt is drawn.
pub fn card(f: &mut Frame, win: Rect, s: &mut State) {
    if s.home.shown {
        return;
    }
    let Some(run) = s.prompts.run.clone() else {
        return;
    };
    let t = f.theme();
    let w = 380.0f32.min(win.w - 32.0);
    let r = Rect::new(win.right() - w - 20.0, win.y + 76.0, w, 150.0);
    s.canvas_ui.push(r);
    let _ = f.interact(krayumi_ui::ui::id("prompts/card"), r);
    f.describe(
        "prompts/card",
        krayumi_ui::a11y::Role::Generic,
        "Drawing prompt",
    );
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, t.card)
            .radius(18.0)
            .border(1.0, alpha(t.ink, 0.15)),
    );
    let inner = r.inset(16.0);
    let fit = crate::shell::header::fit;
    let head = if run.course.is_some() {
        "Final project".to_string()
    } else if run.prompt.n == 0 {
        "Today's prompt".to_string()
    } else {
        format!("Prompt {}", run.prompt.n + 1)
    };
    let (right, right_c) = match run.phase {
        Phase::Drawing => {
            let left =
                (run.prompt.minutes as u64 * 60).saturating_sub(run.started.elapsed().as_secs());
            (format!("{} left", clock(left)), t.ink)
        }
        Phase::Checking(_) => ("Checking…".to_string(), kit::subtle()),
        Phase::Scored(v) if v > 0.0 => (format!("{v:.1} / 10"), t.coral),
        Phase::Scored(_) => ("No score".to_string(), kit::subtle()),
    };
    let rl = f.lay_out(&right, &Style::body(14.0, right_c).weight(800), None);
    f.put_text(&rl, inner.right() - rl.width, inner.y);
    let hl = fit(
        f,
        &head,
        &Style::body(12.0, kit::subtle()).weight(700),
        inner.w - rl.width - 8.0,
    );
    f.put_text(&hl, inner.x, inner.y + 2.0);
    let what = fit(
        f,
        &run.prompt.what(),
        &Style::display(16.0, t.ink).weight(800),
        inner.w,
    );
    f.put_text(&what, inner.x, inner.y + 22.0);
    let note = if run.note.is_empty() {
        format!("{}: {}", run.prompt.style, run.prompt.how)
    } else {
        run.note.clone()
    };
    let nl = fit(
        f,
        &note,
        &Style::body(12.5, kit::subtle()).weight(500),
        inner.w,
    );
    f.put_text(&nl, inner.x, inner.y + 48.0);
    // the buttons
    let by = inner.bottom() - 36.0;
    let mut x = inner.x;
    let mut button = |f: &mut Frame,
                      name: &str,
                      label: &str,
                      kind: Kind,
                      action: &str,
                      acts: &mut Vec<Action>| {
        let bw = kit::pill_width(f, label);
        if kit::pill(f, name, Rect::new(x, by, bw, 36.0), label, kind, true) {
            acts.push(Action::Other(action.into()));
        }
        f.describe(name, krayumi_ui::a11y::Role::Button, label);
        x += bw + 8.0;
    };
    let mut acts = Vec::new();
    match run.phase {
        Phase::Drawing => {
            button(
                f,
                "prompts/done",
                "I'm done",
                Kind::Primary,
                DONE,
                &mut acts,
            );
            button(f, "prompts/quit", "Give up", Kind::Ghost, QUIT, &mut acts);
        }
        Phase::Checking(_) => {}
        Phase::Scored(_) => {
            if crate::looks::subscriber() && run.course.is_none() {
                button(
                    f,
                    "prompts/another",
                    "Another prompt",
                    Kind::Primary,
                    START,
                    &mut acts,
                );
            }
            button(f, "prompts/close", "Close", Kind::Ghost, CLOSE, &mut acts);
        }
    }
    s.actions.extend(acts);
}

/// The Drawing prompt part of Drills › Pictures, at `y`; its height.
pub fn block(f: &mut Frame, x: f32, y: f32, rw: f32, s: &mut State, acts: &mut Vec<Action>) -> f32 {
    let t = f.theme();
    let day = today();
    let sub = crate::looks::subscriber();
    let note = s.prompts.note.clone();
    let h = s.prompts.history().clone();
    let today_p = prompts::generate(&day, 0);
    let done_today = h.on(&day);
    let mut yy = y;
    let text = |f: &mut Frame, yy: &mut f32, s: &str, size: f32, c: [f32; 4], wgt: u16| {
        let l = f.lay_out(s, &Style::body(size, c).weight(wgt), Some(rw));
        f.put_text(&l, x, *yy);
        *yy += l.height;
    };
    text(f, &mut yy, "Drawing prompt", 16.0, t.ink, 800);
    yy += 4.0;
    text(f, &mut yy, &today_p.what(), 14.0, t.ink, 700);
    yy += 2.0;
    text(f, &mut yy, &today_p.rules(), 12.5, kit::subtle(), 500);
    yy += 4.0;
    let streak = h.streak(&day);
    let status = match done_today.iter().find(|d| d.prompt.n == 0) {
        Some(d) => format!(
            "Done today: {:.1} / 10.{} A new prompt comes at midnight (UTC).",
            d.score,
            if streak > 1 { format!(" {streak} days in a row.") } else { String::new() }
        ),
        None if streak > 0 => format!("The same prompt for everyone today, scored by Check my drawing. {streak} days in a row so far."),
        None => "The same prompt for everyone today, drawn from your imagination and scored by Check my drawing.".into(),
    };
    text(f, &mut yy, &status, 12.0, kit::subtle(), 500);
    yy += 8.0;
    let label = if done_today.is_empty() {
        "Draw today's prompt"
    } else if sub {
        "Draw another prompt"
    } else {
        "More prompts"
    };
    let bw = kit::pill_width(f, label);
    if kit::pill(
        f,
        "drills/prompts/start",
        Rect::new(x, yy, bw, 36.0),
        label,
        Kind::Primary,
        true,
    ) {
        acts.push(Action::Other(START.into()));
    }
    f.describe(
        "drills/prompts/start",
        krayumi_ui::a11y::Role::Button,
        label,
    );
    yy += 36.0 + 8.0;
    if !note.is_empty() {
        text(f, &mut yy, &note, 12.0, t.coral, 600);
        yy += 6.0;
    }
    // the history: the last few for everyone, all of it and the stats with the subscription
    if !h.done.is_empty() {
        yy += 6.0;
        text(f, &mut yy, "Your prompts", 14.0, t.ink, 700);
        yy += 4.0;
        if sub {
            let (avg, n) = h.average();
            text(
                f,
                &mut yy,
                &format!(
                    "{n} drawn · average {avg:.1} / 10 · best streak {} {}",
                    h.best_streak(),
                    if h.best_streak() == 1 { "day" } else { "days" }
                ),
                12.0,
                kit::subtle(),
                600,
            );
            yy += 4.0;
        }
        let rows = if sub { 30 } else { FREE_ROWS };
        for d in h.done.iter().rev().take(rows) {
            let line = format!("{} · {} · {:.1}", d.prompt.day, d.prompt.what(), d.score);
            text(f, &mut yy, &line, 12.5, t.ink, 500);
            yy += 2.0;
        }
        if !sub && h.done.len() > FREE_ROWS {
            text(
                f,
                &mut yy,
                "Your whole history and streak stats come with the subscription.",
                12.0,
                kit::subtle(),
                500,
            );
        }
    }
    yy - y + 18.0
}

/// A picture of a prompt being drawn, for Help's preview.
pub fn sample_svg(w: u32, h: u32) -> String {
    let p = prompts::generate("2026-12-18", 0);
    let (w, h) = (w as f32, h as f32);
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF7F1'/>\
         <rect x='16' y='16' width='{}' height='132' rx='18' fill='#FFFFFF' stroke='#16161A' stroke-opacity='0.15'/>\
         <text x='32' y='42' font-family='sans-serif' font-size='12' font-weight='700' fill='#6B6670'>Today's prompt</text>\
         <text x='{}' y='42' font-family='sans-serif' font-size='14' font-weight='800' fill='#16161A' text-anchor='end'>12:40 left</text>\
         <text x='32' y='68' font-family='sans-serif' font-size='16' font-weight='800' fill='#16161A'>{}</text>\
         <text x='32' y='92' font-family='sans-serif' font-size='12.5' fill='#6B6670'>{}: {}</text>\
         <rect x='32' y='106' width='92' height='30' rx='15' fill='#F0715A'/>\
         <text x='78' y='126' font-family='sans-serif' font-size='13' font-weight='700' fill='#FFFFFF' text-anchor='middle'>I'm done</text>\
         <text x='32' y='{}' font-family='sans-serif' font-size='22' font-weight='800' fill='#F0715A'>8.5 / 10</text>\
         <text x='32' y='{}' font-family='sans-serif' font-size='12.5' fill='#6B6670'>Scored by Check my drawing · 5 days in a row</text></svg>",
        w - 32.0,
        w - 32.0,
        p.what(),
        p.style,
        p.how,
        h - 46.0,
        h - 24.0
    )
}
