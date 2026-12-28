//! The Drills window (Help › Drills and lessons…): the website's fundamentals drills by
//! skill, with the anime drills under their own heading and your last score for each; and
//! the card beside the canvas while one is played (`engine::drills`).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::drills::{
    self as dr, AGAIN, CLOSE, DISCARD, DONE, KEEP_IT, NEXT, PROMPT_H, PROMPT_W, Phase, START, STOP,
    WARM, WARM_LENGTH, WARM_TOGGLE, WARM_WEAK,
};
use crate::shell::engine::pictures;
use crate::shell::engine::warmup;
use crate::shell::kit;
use crate::state::{Action, State};

/// A line of text laid out in `w` at (`x`, `y`): its height.
#[allow(clippy::too_many_arguments)]
pub(crate) fn para(
    f: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    text: &str,
    size: f32,
    c: [f32; 4],
    weight: u16,
) -> f32 {
    let l = f.lay_out(text, &Style::body(size, c).weight(weight), Some(w));
    f.put_text(&l, x, y);
    l.height
}

/// A lesson's title from its id ("anime-eyes" → "Anime eyes").
pub fn lesson_title(id: &str) -> String {
    let t = id.replace('-', " ");
    let mut c = t.chars();
    c.next()
        .map_or(t.clone(), |f| f.to_uppercase().chain(c).collect())
}

fn card(f: &mut Frame, r: Rect) {
    f.block(r);
    kit::card_seen(r);
    kit::glass(f, r, kit::WINDOW_RADIUS);
}

/// The groups, in the website's order: each skill, then Anime.
fn groups() -> Vec<(&'static str, Vec<&'static drills::Drill>)> {
    let mut out: Vec<(&str, Vec<&drills::Drill>)> = Vec::new();
    for d in drills::drills() {
        let name = if d.category.as_deref() == Some("anime") {
            "Anime"
        } else if d.category.as_deref() == Some("warm-up") {
            "Warm-up"
        } else {
            drills::SKILL_NAMES
                .iter()
                .find(|(k, _)| *k == d.skill)
                .map_or("Other", |(_, n)| *n)
        };
        match out.iter_mut().find(|g| g.0 == name) {
            Some(g) => g.1.push(d),
            None => out.push((name, vec![d])),
        }
    }
    out
}

/// Offered once a run of the app (Settings › General › Offer a warm-up when I start).
static OFFERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn build(f: &mut Frame, win: Rect, card_rect: Rect, s: &mut State) {
    offer(f, win, s);
    if s.drills.open {
        list(f, win, s);
    }
    if s.drills.session.is_some() && !s.home.shown {
        show_where(f, card_rect, s);
        session(f, card_rect, s);
    }
}

/// The warm-up offered on the start page when the app opens, if Settings ask for it (and
/// after the first-run tour's offer).
fn offer(f: &mut Frame, win: Rect, s: &mut State) {
    use std::sync::atomic::Ordering;
    if !s.settings.warmup_offer
        || !s.settings.tour_offered
        || !s.home.shown
        || s.drills.session.is_some()
        || OFFERED.load(Ordering::Relaxed)
    {
        return;
    }
    let text = format!(
        "{} minutes of short, scored rounds (lines, ellipses, angles) before you draw. In a tab of its own: nothing is kept unless you choose.",
        s.settings.warmup_minutes
    );
    let pressed = crate::shell::spotlight::light(
        f,
        win,
        None,
        None,
        "Warm up first?",
        &text,
        None,
        &[
            ("warmup/offer-yes", "Warm up", Kind::Primary),
            ("warmup/offer-no", "Skip", Kind::Ghost),
        ],
    );
    match pressed {
        Some(0) => {
            OFFERED.store(true, Ordering::Relaxed);
            s.actions.push(Action::Other(WARM.into()));
        }
        Some(_) => OFFERED.store(true, Ordering::Relaxed),
        None => {}
    }
}

/// A lesson diagram drawn: its size and pixels.
type Pic = Option<(u32, u32, std::sync::Arc<Vec<u8>>)>;

/// What a tab's body draws, gathered before the window's closure (which can't hold `s`).
enum Body {
    Drills(Vec<(String, Option<f64>)>),
    Lessons,
    Reader(&'static drills::lessons::Lesson, Vec<Pic>),
    Progress(
        Vec<(&'static str, &'static str, Option<f64>)>,
        Vec<dr::DrillResult>,
    ),
    Pictures(PicsTab),
    /// courses (S17-T13): drawn from the state itself
    Courses,
}

/// The Pictures tab's: today's score (if done) and the daily streak, the choices.
struct PicsTab {
    today: Option<f64>,
    streak: u32,
    category: &'static str,
    timed: u32,
    count: u32,
    secs: u32,
}

/// The tabs as shown: their index (`drills::TAB`'s) and name.
const TABS: [(usize, &str); 5] = [
    (0, "Drills"),
    (3, "Pictures"),
    (1, "Lessons"),
    (4, "Courses"),
    (2, "Progress"),
];

/// The tabs' icons, in [`TABS`]'s order.
const TAB_ICONS: [&str; 5] = [
    "M4 12h14 M12 5l7 7-7 7",
    "M4 4h16v16H4z M4 15l5-5 5 5 3-3 3 3",
    "M6 4h12v16H6z M9 8h6 M9 12h6",
    "M3 7l9-4 9 4-9 4z M7 9v5c3 3 7 3 10 0V9",
    "M4 19v-9 M9 19V5 M14 19v-6 M19 19V8",
];

/// A result's name in lists.
fn result_name(id: &str) -> String {
    if id == warmup::ID {
        return "Warm-up".into();
    }
    pictures::result_name(id)
        .or_else(|| drills::drill(id).map(|d| d.name.clone()))
        .unwrap_or_else(|| id.to_string())
}

fn list(f: &mut Frame, win: Rect, s: &mut State) {
    let w = (win.w - 64.0).clamp(420.0, 780.0);
    let h = (win.h - 96.0).clamp(360.0, 860.0).min(kit::card_room(f));
    let r = Rect::new(
        win.x + (win.w - w) / 2.0,
        kit::card_centre_y(f, win, h),
        w,
        h,
    );
    let mut acts: Vec<Action> = Vec::new();
    let tab = s.drills.tab.min(dr::TABS - 1);
    let reading = (tab == 1)
        .then(|| s.drills.lesson.clone())
        .flatten()
        .and_then(|id| drills::lessons::lesson(&id));
    let pic_w = (w - 44.0 - 14.0).min(560.0) as u32;
    let body = match (tab, reading) {
        (0, _) => Body::Drills(
            drills::drills()
                .iter()
                .map(|d| (d.id.clone(), dr::last(&mut s.drills, &d.id)))
                .collect(),
        ),
        (1, Some(l)) => {
            let pics = l
                .steps
                .iter()
                .flat_map(|st| &st.blocks)
                .filter_map(|b| match b {
                    drills::lessons::Block::Diagram { svg, .. } => Some(svg),
                    _ => None,
                })
                .map(|svg| dr::diagram(&mut s.drills, svg, pic_w))
                .collect();
            Body::Reader(l, pics)
        }
        (1, None) => Body::Lessons,
        (3, _) => {
            let day = pictures::today();
            let res = dr::results(&mut s.drills).clone();
            let ids: Vec<&str> = res.iter().map(|r| r.id.as_str()).collect();
            let today_id = format!("{}{day}", pictures::DAILY_PREFIX);
            Body::Pictures(PicsTab {
                today: res.iter().rev().find(|r| r.id == today_id).map(|r| r.avg),
                streak: pictures::daily_streak(&ids, &day),
                category: s.drills.category(),
                timed: s.drills.timed(),
                count: s.drills.count(),
                secs: s.drills.secs(),
            })
        }
        (4, _) => Body::Courses,
        _ => Body::Progress(
            dr::skill_scores(&mut s.drills),
            dr::results(&mut s.drills).clone(),
        ),
    };
    let gs = groups();
    let warm = (
        s.settings.warmup_minutes,
        s.settings.warmup_weak,
        s.settings.warmup_drills.clone(),
        s.settings.drill_timer,
    );
    f.overlay(|f| {
        let t = f.theme();
        card(f, r);
        f.name_rect("window/Drills", r);
        let (inner, shut) = crate::shell::panel::window_head(f, r, "Drills and lessons", "drills/close");
        if shut || kit::esc(f) {
            acts.push(Action::Other(CLOSE.into()));
        }
        f.describe("drills/close", krayumi_ui::a11y::Role::Button, "Close the drills");
        // the tabs: icon tiles in a well (the approved pop-up design)
        let ty = inner.y;
        let well = Rect::new(inner.x, ty, inner.w, 74.0);
        f.put(
            Quad::rect(well.x, well.y, well.w, well.h, kit::well()).radius(16.0),
        );
        let tw = (well.w - 10.0 - 6.0 * (TABS.len() as f32 - 1.0)) / TABS.len() as f32;
        for (k, &(i, name)) in TABS.iter().enumerate() {
            let tr = Rect::new(well.x + 5.0 + k as f32 * (tw + 6.0), well.y + 5.0, tw, 64.0);
            let id_name = format!("drills/tab/{i}");
            let res = f.interact(krayumi_ui::ui::id(&id_name), tr);
            f.describe(&id_name, krayumi_ui::a11y::Role::Tab, name);
            let on = i == tab;
            let fg = if on { t.on_ink } else { t.label };
            if on {
                f.put(Quad::rect(tr.x, tr.y, tr.w, tr.h, t.ink).radius(12.0));
            } else if res.hovered {
                f.put(Quad::rect(tr.x, tr.y, tr.w, tr.h, alpha(t.ink, 0.06)).radius(12.0));
            }
            let l = f.lay_out(name, &Style::body(12.0, fg).weight(600), None);
            let top = tr.y + (tr.h - 28.0 - l.height) / 2.0;
            f.icon(TAB_ICONS[k], tr.x + (tr.w - 22.0) / 2.0, top, 22.0, fg);
            f.put_text(&l, tr.x + (tr.w - l.width) / 2.0, top + 28.0);
            if res.clicked {
                acts.push(Action::Other(format!("{}{i}", dr::TAB)));
                acts.push(Action::Other(dr::LESSONS_BACK.into()));
            }
        }
        let y0 = ty + 74.0 + 14.0;
        let body_r = Rect::new(inner.x, y0, inner.w, inner.bottom() - y0);
        let key = format!("drills/body/{tab}/{}", matches!(body, Body::Reader(..)));
        let content = f.value(&key, body_r.h).max(body_r.h);
        let mut measured = content;
        f.column_in(body_r, 0.0, |f| {
            f.scroll_area(&format!("drills/scroll/{tab}"), body_r.h, content, |f| {
                let top = f.alloc(0.0, 0.0).y;
                let x = body_r.x;
                let rw = body_r.w - 14.0;
                let mut y = top;
                match &body {
                    Body::Drills(lasts) => {
                        let sub = format!(
                            "{} short, scored exercises, the same as on the website: a fresh target every round, drawn with your own brush.",
                            drills::drills().len()
                        );
                        y += para(f, x, y, rw, &sub, 13.0, kit::subtle(), 500) + 14.0;
                        y += warm_block(f, x, y, rw, &warm, &mut acts);
                        for (name, list) in &gs {
                            y += para(f, x, y, rw, name, 16.0, t.ink, 800) + 6.0;
                            for d in list {
                                let last = lasts.iter().find(|l| l.0 == d.id).and_then(|l| l.1);
                                let meta = format!(
                                    "{}  ·  {} rounds{}{}",
                                    d.blurb,
                                    d.rounds,
                                    d.seconds_per_round.map_or(String::new(), |s| format!(", {s} s each")),
                                    last.map_or(String::new(), |v| format!("  ·  last {v:.1}"))
                                );
                                y += row(f, x, y, rw, &d.name, &meta, "Start", &format!("drills/start/{}", d.id), &format!("Start {}", d.name), &mut || {
                                    acts.push(Action::Other(format!("{START}{}", d.id)))
                                });
                            }
                            y += 8.0;
                        }
                    }
                    Body::Lessons => {
                        y += para(f, x, y, rw, "Short illustrated lessons, each with a drill to practise it.", 13.0, kit::subtle(), 500) + 14.0;
                        for (sid, sname) in drills::lessons::SKILLS {
                            let ls: Vec<_> = drills::lessons::lessons().iter().filter(|l| l.skill == sid).collect();
                            if ls.is_empty() {
                                continue;
                            }
                            y += para(f, x, y, rw, sname, 16.0, t.ink, 800) + 6.0;
                            for l in ls {
                                let meta = format!("{}  ·  {} min", l.summary, l.minutes);
                                y += row(f, x, y, rw, &l.title, &meta, "Read", &format!("drills/lesson/{}", l.id), &format!("Read {}", l.title), &mut || {
                                    acts.push(Action::Other(format!("{}{}", dr::LESSON, l.id)))
                                });
                            }
                            y += 8.0;
                        }
                    }
                    Body::Reader(l, pics) => {
                        let bw = kit::pill_width(f, "‹ All lessons");
                        if kit::pill(f, "drills/lessons-back", Rect::new(x, y, bw, 32.0), "‹ All lessons", Kind::Ghost, true) {
                            acts.push(Action::Other(dr::LESSONS_BACK.into()));
                        }
                        y += 42.0;
                        y += para(f, x, y, rw, &l.title, 22.0, t.ink, 800) + 4.0;
                        y += para(f, x, y, rw, &format!("{} min  ·  {}", l.minutes, l.summary), 13.0, kit::subtle(), 500) + 10.0;
                        y += para(f, x, y, rw, "You'll learn", 14.0, t.ink, 700) + 4.0;
                        for item in &l.learn {
                            y += para(f, x + 10.0, y, rw - 10.0, &format!("• {item}"), 13.0, t.ink, 500) + 3.0;
                        }
                        y += 12.0;
                        let mut k = 0;
                        for (i, st) in l.steps.iter().enumerate() {
                            y += para(f, x, y, rw, &format!("{}. {}", i + 1, st.title), 17.0, t.ink, 800) + 6.0;
                            for b in &st.blocks {
                                match b {
                                    drills::lessons::Block::Para(p) => {
                                        y += para(f, x, y, rw, p, 14.0, t.ink, 500) + 8.0;
                                    }
                                    drills::lessons::Block::List(items, numbered) => {
                                        for (j, it) in items.iter().enumerate() {
                                            let mark = if *numbered { format!("{}.", j + 1) } else { "•".into() };
                                            y += para(f, x + 10.0, y, rw - 10.0, &format!("{mark} {it}"), 14.0, t.ink, 500) + 4.0;
                                        }
                                        y += 4.0;
                                    }
                                    drills::lessons::Block::Diagram { label, .. } => {
                                        if let Some(Some((pw, ph, px))) = pics.get(k) {
                                            let r = Rect::new(x, y, *pw as f32, *ph as f32);
                                            f.put(Quad::rect(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0, t.paper).radius(16.0));
                                            f.picture(&format!("drills/lesson/{}/{k}", l.id), *pw, *ph, px, r);
                                            f.describe(&format!("drills/lesson/{}/{k}", l.id), krayumi_ui::a11y::Role::Image, label);
                                            y += *ph as f32 + 24.0;
                                        }
                                        k += 1;
                                    }
                                    // a plate or photo to learn from, always with its credit
                                    drills::lessons::Block::Photo { src, credit, alt, .. } => {
                                        match crate::shell::lesson_photos::get(src) {
                                            crate::shell::lesson_photos::Shown::Ready(p) => {
                                                let w = (p.0 as f32).min(rw).min(520.0);
                                                let h = w * p.1 as f32 / p.0.max(1) as f32;
                                                let r = Rect::new(x, y, w, h);
                                                f.put(Quad::rect(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0, t.paper).radius(16.0));
                                                f.picture(&format!("drills/lesson/photo/{src}"), p.0, p.1, &p.2, r);
                                                f.describe_area(&format!("drills/lesson/photo/{src}"), krayumi_ui::a11y::Role::Image, alt, r);
                                                y += h + 12.0;
                                            }
                                            crate::shell::lesson_photos::Shown::Loading => {
                                                f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(120));
                                                y += para(f, x, y, rw, "Loading the picture…", 13.0, kit::subtle(), 500) + 8.0;
                                            }
                                            crate::shell::lesson_photos::Shown::Unavailable => {
                                                y += para(f, x, y, rw, &format!("(A picture to learn from shows here when you're online: {alt})"), 13.0, kit::subtle(), 500) + 6.0;
                                            }
                                        }
                                        y += para(f, x, y, rw, credit, 11.5, kit::subtle(), 500) + 14.0;
                                    }
                                    // draw from references: Find references opened on the topic
                                    drills::lessons::Block::References { query, category, text } => {
                                        let (q, c) = (query.clone(), category.clone());
                                        y += row(f, x, y, rw, "Study from references", text, "Find references", &format!("drills/lesson-refs/{}/{q}", l.id), &format!("Find references for {q}"), &mut || {
                                            acts.push(Action::Other(format!("{}{c}|{q}", dr::LESSON_REFS)))
                                        });
                                    }
                                }
                            }
                            y += 6.0;
                        }
                        // practise it, then the next lesson
                        if let Some(d) = drills::drill(&l.drill) {
                            y += para(f, x, y, rw, "Practise it", 16.0, t.ink, 800) + 6.0;
                            y += row(f, x, y, rw, &d.name, &d.blurb, "Start", &format!("drills/lesson-start/{}", d.id), &format!("Start {}", d.name), &mut || {
                                acts.push(Action::Other(format!("{START}{}", d.id)))
                            });
                        }
                        if let Some(n) = drills::lessons::lesson(&l.next) {
                            y += row(f, x, y, rw, &format!("Next: {}", n.title), &n.summary, "Read", "drills/next-lesson", &format!("Read {}", n.title), &mut || {
                                acts.push(Action::Other(format!("{}{}", dr::LESSON, n.id)))
                            });
                        }
                    }
                    Body::Progress(skills, res) => {
                        y += para(f, x, y, rw, "Your drills by skill: each skill's score is the average of its drills' latest results.", 13.0, kit::subtle(), 500) + 10.0;
                        let size = rw.min(360.0);
                        radar(f, Rect::new(x + (rw - size) / 2.0, y, size, size), skills);
                        y += size + 14.0;
                        y += para(f, x, y, rw, "Lately", 16.0, t.ink, 800) + 6.0;
                        if res.is_empty() {
                            y += para(f, x, y, rw, "No drills played yet: start one in the Drills tab.", 13.0, kit::subtle(), 500) + 6.0;
                        }
                        for r in res.iter().rev().take(10) {
                            let name = result_name(&r.id);
                            y += para(f, x, y, rw, &format!("{name}: {:.1}", r.avg), 13.0, t.ink, 600) + 4.0;
                        }
                        // the monthly report (S17-T14)
                        y += crate::shell::reports_ui::block(f, x, y, rw, s, &mut acts);
                    }
                    Body::Pictures(p) => {
                        y += pictures_tab(f, x, y, rw, p, &mut acts);
                        // the endless daily challenge's prompt (S17-T21)
                        y += crate::shell::prompts_ui::block(f, x, y, rw, s, &mut acts);
                    }
                    Body::Courses => {
                        y += crate::shell::courses_ui::tab(f, x, y, rw, s, &mut acts);
                    }
                }
                let _ = f.alloc(0.0, (y - top).max(0.0));
                measured = y - top + 12.0;
            });
        });
        f.set_value(&key, measured);
    });
    s.actions.extend(acts);
}

/// A row of choice pills: (value, label); the chosen one filled. Its height.
#[allow(clippy::too_many_arguments)]
fn choices(
    f: &mut Frame,
    x: f32,
    y: f32,
    rw: f32,
    key: &str,
    what: &str,
    items: &[(String, String)],
    chosen: &str,
    action: &str,
    acts: &mut Vec<Action>,
) -> f32 {
    let mut bx = x;
    let mut y1 = y;
    for (value, label) in items {
        let bw = kit::pill_width(f, label);
        if bx + bw > x + rw {
            bx = x;
            y1 += 38.0;
        }
        let id = format!("drills/pictures/{key}/{value}");
        if kit::pill(
            f,
            &id,
            Rect::new(bx, y1, bw, 32.0),
            label,
            if value == chosen {
                Kind::Primary
            } else {
                Kind::Ghost
            },
            true,
        ) {
            acts.push(Action::Other(format!("{action}{value}")));
        }
        f.describe(
            &id,
            krayumi_ui::a11y::Role::Button,
            &format!("{what}: {label}"),
        );
        bx += bw + 6.0;
    }
    y1 + 40.0 - y
}

/// The Pictures tab: the daily challenge, timed drawing, gesture sessions. Its height.
fn pictures_tab(
    f: &mut Frame,
    x: f32,
    y0: f32,
    rw: f32,
    p: &PicsTab,
    acts: &mut Vec<Action>,
) -> f32 {
    let t = f.theme();
    let mut y = y0;
    y += para(
        f,
        x,
        y,
        rw,
        "Draw from real photos and master paintings, scored by the same grader as the website. The pictures come from museums, libraries, NASA, national parks and Wikimedia Commons, free to use, with their credit under them. Each one opens in a tab of its own.",
        13.0,
        kit::subtle(),
        500,
    ) + 14.0;
    // the daily challenge
    y += para(f, x, y, rw, "Daily challenge", 16.0, t.ink, 800) + 4.0;
    let status = match (p.today, p.streak) {
        (Some(v), n) => format!(
            "Done today: {v:.1} / 10. {} A new picture comes at midnight (UTC).",
            if n > 1 { format!("{n} days in a row.") } else { String::new() }
        ),
        (None, 0) => "One picture a day, the same for everyone. Draw it once, as well as you can: no time limit.".into(),
        (None, n) => format!("One picture a day, the same for everyone. {n} days in a row so far: keep it going."),
    };
    y += para(f, x, y, rw, &status, 12.0, kit::subtle(), 500) + 8.0;
    let label = if p.today.is_some() {
        "Draw it again"
    } else {
        "Draw today's picture"
    };
    let bw = kit::pill_width(f, label);
    if kit::pill(
        f,
        "drills/pictures/daily",
        Rect::new(x, y, bw, 36.0),
        label,
        Kind::Primary,
        true,
    ) {
        acts.push(Action::Other(dr::DAILY.into()));
    }
    f.describe(
        "drills/pictures/daily",
        krayumi_ui::a11y::Role::Button,
        "Draw today's picture",
    );
    y += 36.0 + 22.0;
    // the category, for both
    y += para(f, x, y, rw, "Pictures of", 14.0, t.ink, 700) + 6.0;
    let cats: Vec<(String, String)> = pictures::CATEGORIES
        .iter()
        .map(|c| (c.0.to_string(), c.1.to_string()))
        .collect();
    y += choices(
        f,
        x,
        y,
        rw,
        "category",
        "Pictures of",
        &cats,
        p.category,
        dr::PIC_CATEGORY,
        acts,
    ) + 10.0;
    // timed drawing
    y += para(f, x, y, rw, "Timed drawing", 16.0, t.ink, 800) + 4.0;
    y += para(
        f,
        x,
        y,
        rw,
        "One picture with a time limit: a careful study, or a quick one.",
        12.0,
        kit::subtle(),
        500,
    ) + 8.0;
    let times: Vec<(String, String)> = pictures::TIME_LIMITS
        .iter()
        .map(|s| (s.to_string(), pictures::time_label(*s)))
        .collect();
    y += choices(
        f,
        x,
        y,
        rw,
        "time",
        "Time limit",
        &times,
        &p.timed.to_string(),
        dr::PIC_TIME,
        acts,
    );
    let bw = kit::pill_width(f, "Start drawing");
    if kit::pill(
        f,
        "drills/pictures/timed",
        Rect::new(x, y, bw, 36.0),
        "Start drawing",
        Kind::Primary,
        true,
    ) {
        acts.push(Action::Other(dr::TIMED.into()));
    }
    f.describe(
        "drills/pictures/timed",
        krayumi_ui::a11y::Role::Button,
        "Start a timed drawing",
    );
    y += 36.0 + 22.0;
    // gesture sessions
    y += para(f, x, y, rw, "Gesture session", 16.0, t.ink, 800) + 4.0;
    y += para(
        f,
        x,
        y,
        rw,
        "A run of pictures, a short time each, like a life-drawing class: catch the pose and the big shapes, then press Next for the next one. Scored as quick sketches, with a summary at the end.",
        12.0,
        kit::subtle(),
        500,
    ) + 8.0;
    let counts: Vec<(String, String)> = pictures::GESTURE_COUNTS
        .iter()
        .map(|n| (n.to_string(), format!("{n} pictures")))
        .collect();
    y += choices(
        f,
        x,
        y,
        rw,
        "count",
        "How many",
        &counts,
        &p.count.to_string(),
        dr::PIC_COUNT,
        acts,
    );
    let secs: Vec<(String, String)> = pictures::GESTURE_TIMES
        .iter()
        .map(|s| (s.to_string(), format!("{} each", pictures::time_label(*s))))
        .collect();
    y += choices(
        f,
        x,
        y,
        rw,
        "secs",
        "Time each",
        &secs,
        &p.secs.to_string(),
        dr::PIC_SECS,
        acts,
    );
    let bw = kit::pill_width(f, "Start the session");
    if kit::pill(
        f,
        "drills/pictures/gesture",
        Rect::new(x, y, bw, 36.0),
        "Start the session",
        Kind::Primary,
        true,
    ) {
        acts.push(Action::Other(dr::GESTURE.into()));
    }
    f.describe(
        "drills/pictures/gesture",
        krayumi_ui::a11y::Role::Button,
        "Start a gesture session",
    );
    y += 36.0 + 16.0;
    y - y0
}

/// The Drills tab's warm-up: its length, weak spots first, its drills, Start. Its height.
fn warm_block(
    f: &mut Frame,
    x: f32,
    y0: f32,
    rw: f32,
    warm: &(u32, bool, Vec<String>, bool),
    acts: &mut Vec<Action>,
) -> f32 {
    let t = f.theme();
    let (minutes, weak, chosen, timer) = warm;
    let mut y = y0;
    y += para(f, x, y, rw, "Warm-up", 16.0, t.ink, 800) + 4.0;
    y += para(
        f,
        x,
        y,
        rw,
        "A few rounds from the warm-up drills, one after another. Take your time: press Done to score a round, and Next when you've read it. In a tab of its own, thrown away unless you keep it.",
        12.0,
        kit::subtle(),
        500,
    ) + 8.0;
    // the length
    let mut bx = x;
    for m in warmup::LENGTHS {
        let label = format!("{m} min");
        let bw = kit::pill_width(f, &label);
        let id = format!("drills/warm/length/{m}");
        if kit::pill(
            f,
            &id,
            Rect::new(bx, y, bw, 32.0),
            &label,
            if *minutes == m {
                Kind::Primary
            } else {
                Kind::Ghost
            },
            true,
        ) {
            acts.push(Action::Other(format!("{WARM_LENGTH}{m}")));
        }
        f.describe(
            &id,
            krayumi_ui::a11y::Role::Button,
            &format!("Warm up for {m} minutes"),
        );
        bx += bw + 6.0;
    }
    let wl = if *weak {
        "✓ Weak spots first"
    } else {
        "Weak spots first"
    };
    let ww = kit::pill_width(f, wl);
    if kit::pill(
        f,
        "drills/warm/weak",
        Rect::new(bx + 8.0, y, ww, 32.0),
        wl,
        if *weak { Kind::Secondary } else { Kind::Ghost },
        true,
    ) {
        acts.push(Action::Other(WARM_WEAK.into()));
    }
    f.describe(
        "drills/warm/weak",
        krayumi_ui::a11y::Role::Button,
        "Favour the drills with your lowest recent scores",
    );
    bx += 8.0 + ww + 6.0;
    let tl = if *timer {
        "✓ Timed rounds"
    } else {
        "Timed rounds"
    };
    let tw = kit::pill_width(f, tl);
    if bx + tw > x + rw {
        bx = x;
        y += 38.0;
    }
    if kit::pill(
        f,
        "drills/warm/timer",
        Rect::new(bx, y, tw, 32.0),
        tl,
        if *timer { Kind::Secondary } else { Kind::Ghost },
        true,
    ) {
        acts.push(Action::Other(dr::TIMER.into()));
    }
    f.describe(
        "drills/warm/timer",
        krayumi_ui::a11y::Role::Button,
        "A time limit for each round of drills and warm-ups",
    );
    y += 40.0;
    // the drills in it
    let mut bx = x;
    for id in warmup::POOL {
        let Some(d) = drills::drill(id) else {
            continue;
        };
        let on = chosen.iter().any(|c| c == id);
        let label = if on {
            format!("✓ {}", d.name)
        } else {
            d.name.clone()
        };
        let bw = kit::pill_width(f, &label);
        if bx + bw > x + rw {
            bx = x;
            y += 38.0;
        }
        let pid = format!("drills/warm/drill/{id}");
        if kit::pill(
            f,
            &pid,
            Rect::new(bx, y, bw, 32.0),
            &label,
            if on { Kind::Secondary } else { Kind::Ghost },
            true,
        ) {
            acts.push(Action::Other(format!("{WARM_TOGGLE}{id}")));
        }
        f.describe(
            &pid,
            krayumi_ui::a11y::Role::Button,
            &format!("{} in the warm-up", d.name),
        );
        bx += bw + 6.0;
    }
    y += 42.0;
    let sw = kit::pill_width(f, "Start the warm-up");
    if kit::pill(
        f,
        "drills/warm/start",
        Rect::new(x, y, sw, 36.0),
        "Start the warm-up",
        Kind::Primary,
        true,
    ) {
        acts.push(Action::Other(WARM.into()));
    }
    f.describe(
        "drills/warm/start",
        krayumi_ui::a11y::Role::Button,
        "Start the warm-up",
    );
    y += 36.0 + 22.0;
    y - y0
}

/// A list row: title, what it is, a button on the right. Its height.
#[allow(clippy::too_many_arguments)]
pub(crate) fn row(
    f: &mut Frame,
    x: f32,
    y: f32,
    rw: f32,
    title: &str,
    meta: &str,
    button: &str,
    id: &str,
    name: &str,
    on: &mut dyn FnMut(),
) -> f32 {
    let t = f.theme();
    let bw = kit::pill_width(f, button);
    let tw = rw - bw - 12.0;
    let h1 = para(f, x, y, tw, title, 14.0, t.ink, 700);
    let h2 = para(f, x, y + h1 + 2.0, tw, meta, 12.0, kit::subtle(), 500);
    let rh = (h1 + h2 + 2.0).max(34.0);
    if kit::pill(
        f,
        id,
        Rect::new(x + rw - bw, y + (rh - 34.0) / 2.0, bw, 34.0),
        button,
        Kind::Secondary,
        true,
    ) {
        on();
    }
    f.describe(id, krayumi_ui::a11y::Role::Button, name);
    rh + 12.0
}

/// The skill radar: one spoke a skill, its score (0–10) out along it.
fn radar(f: &mut Frame, r: Rect, skills: &[(&str, &str, Option<f64>)]) {
    let t = f.theme();
    let c = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let rad = r.w.min(r.h) / 2.0 - 56.0;
    let n = skills.len().max(3);
    let at = |i: usize, k: f32| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / n as f32 * std::f32::consts::TAU;
        (c.0 + a.cos() * rad * k, c.1 + a.sin() * rad * k)
    };
    for ring in [0.25, 0.5, 0.75, 1.0] {
        for i in 0..n {
            f.put(Quad::segment(
                at(i, ring),
                at((i + 1) % n, ring),
                1.0,
                t.line,
            ));
        }
    }
    for (i, (_, name, v)) in skills.iter().enumerate() {
        f.put(Quad::segment(c, at(i, 1.0), 1.0, t.line));
        let (lx, ly) = at(i, 1.18);
        let text = format!("{name}{}", v.map_or(String::new(), |v| format!(" {v:.1}")));
        let l = f.lay_out(&text, &Style::body(11.0, t.ink).weight(600), Some(110.0));
        f.put_text(&l, lx - l.width / 2.0, ly - l.height / 2.0);
    }
    let pts: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            at(
                i,
                (skills.get(i).and_then(|s| s.2).unwrap_or(0.0) / 10.0) as f32,
            )
        })
        .collect();
    for i in 0..n {
        f.put(Quad::segment(pts[i], pts[(i + 1) % n], 3.0, t.coral));
    }
    for p in &pts {
        f.put(Quad::rect(p.0 - 4.0, p.1 - 4.0, 8.0, 8.0, t.coral).radius(4.0));
    }
    f.describe("drills/radar", krayumi_ui::a11y::Role::Image, "Your skills");
}

/// How good a line is, as it's coloured: in its place, a little off, off.
fn line_colour(worth: f64) -> [f32; 4] {
    krayumi_ui::theme::hex(match worth {
        w if w >= 0.8 => 0x2a9d8f,
        w if w >= 0.45 => 0xef8a17,
        _ => 0xe4572e,
    })
}
const MISSING: u32 = 0x2e86ab;

/// Show me where: a scored round's drawing with its lines in the colour of how good they are,
/// and where the ones that are missing should be; a shaded one's greys, too light or too dark.
fn show_where(f: &mut Frame, area: Rect, s: &State) {
    let Some(ss) = &s.drills.session else { return };
    let Some(w) = ss.shown.as_ref().filter(|_| ss.phase == Phase::Scored) else {
        return;
    };
    if s.drills.hide_where {
        return;
    }
    let card = area.inset(12.0);
    let z = s.view.zoom.max(0.05);
    let start = f.here();
    let dot = |f: &mut Frame, p: drills::svg::Pt, size: f32, c: [f32; 4]| {
        let (x, y) = s.view.to_screen(card, p.x as f32, p.y as f32);
        let k = (size * z).max(size * 0.7);
        f.put(Quad::rect(x - k / 2.0, y - k / 2.0, k, k, c).radius(k / 2.0));
    };
    let cell = drills::precise::Shown::CELL as f32 * z;
    for (p, off) in &w.greys {
        let (x, y) = s.view.to_screen(card, p.x as f32, p.y as f32);
        let c = krayumi_ui::theme::hex(if *off > 0.0 { MISSING } else { 0xe4572e });
        let a = (off.abs() as f32 * 2.2).clamp(0.15, 0.6);
        f.put(Quad::rect(
            x - cell / 2.0,
            y - cell / 2.0,
            cell,
            cell,
            krayumi_ui::theme::alpha(c, a),
        ));
    }
    let blue = krayumi_ui::theme::hex(MISSING);
    for (p, missing) in &w.asked {
        // (all of it faintly, to compare with; what's missing plainly)
        let (size, a) = if *missing { (4.0, 0.9) } else { (2.0, 0.35) };
        dot(f, *p, size, krayumi_ui::theme::alpha(blue, a));
    }
    for (p, worth) in &w.drawn {
        dot(f, *p, 3.4, line_colour(*worth));
    }
    f.clip_from(start, card);
}

/// What the colours mean: only those that show.
fn legend(f: &mut Frame, x: f32, y: f32, w: &drills::precise::Shown) -> f32 {
    let t = f.theme();
    let has = |lo: f64, hi: f64| w.drawn.iter().any(|d| d.1 >= lo && d.1 < hi);
    let blue = krayumi_ui::theme::hex(MISSING);
    let mut rows: Vec<([f32; 4], &str)> = Vec::new();
    for (lo, hi, text) in [
        (0.8, 2.0, "in its place"),
        (0.45, 0.8, "a little off"),
        (0.0, 0.45, "off"),
    ] {
        if has(lo, hi) {
            rows.push((line_colour(lo), text));
        }
    }
    if w.asked.iter().any(|a| a.1) {
        rows.push((blue, "missing"));
    }
    if w.greys.iter().any(|g| g.1 > 0.0) {
        rows.push((blue, "too light"));
    }
    if w.greys.iter().any(|g| g.1 < 0.0) {
        rows.push((line_colour(0.0), "too dark"));
    }
    let mut at = x;
    for (c, text) in &rows {
        f.put(Quad::rect(at, y + 4.0, 9.0, 9.0, *c).radius(4.5));
        at += 14.0;
        at += kit::put_line(f, text, at, y, 12.0, t.ink, 600, None) + 14.0;
    }
    if rows.is_empty() { 0.0 } else { 22.0 }
}

fn session(f: &mut Frame, area: Rect, s: &mut State) {
    let Some(ss) = s.drills.session.clone() else {
        return;
    };
    // what it is: the drill's, or the picture plan's
    let plan = ss.plan().cloned();
    let (name, blurb, how_to) = match (&plan, drills::drill(&ss.id)) {
        (Some(p), _) => (p.name(), p.blurb(), p.how_to()),
        (None, Some(d)) => (d.name.clone(), d.blurb.clone(), d.how_to.clone()),
        _ => return,
    };
    let loading = ss.pics.as_ref().map(|run| {
        let (got, want) = run.count();
        let (_, done, error) = run.state();
        (got, want, done, error)
    });
    let credit = ss.pic.as_ref().map(|p| p.found.credit.line());
    let today = pictures::today();
    let streak = if plan == Some(pictures::Plan::Daily) && ss.phase == Phase::Done {
        let ids: Vec<String> = dr::results(&mut s.drills)
            .iter()
            .map(|r| r.id.clone())
            .collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        pictures::daily_streak(&ids, &today)
    } else {
        0
    };
    let w = 380.0;
    // (the canvas-first interface: in the room its corners leave, never under their
    // controls or over the timeline)
    let free = crate::shell::corners::clear_of(area);
    let r = Rect::new(
        free.right() - w - 16.0,
        free.y + 16.0,
        w,
        (f.window().bottom() - free.y - 24.0).min(820.0),
    );
    let r = crate::shell::corners::clear_of_cards(r, s);
    // the canvas fitted in the room left of the card, so nothing of it is under the card
    if ss.fit {
        let room = Rect::new(free.x, free.y, (r.x - 16.0 - free.x).max(200.0), free.h);
        let v = &mut s.view;
        let (dw, dh) = (v.doc_w as f32, v.doc_h as f32);
        let zoom = ((room.w - 48.0) / dw).min((room.h - 48.0) / dh).max(0.05);
        v.show_part(area, 0.0, 0.0, dw, dh);
        v.zoom = zoom;
        v.pan = (
            (room.x + room.w / 2.0) - (area.x + area.w / 2.0),
            (room.y + room.h / 2.0) - (area.y + area.h / 2.0),
        );
        if let Some(x) = s.drills.session.as_mut() {
            x.fit = false;
        }
    }
    let left = dr::seconds_left(s);
    let hide_where = s.drills.hide_where;
    let mut acts: Vec<Action> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        card(f, r);
        f.name_rect("window/Drill", r);
        let title = if ss.warmup.is_some() {
            format!("Warm-up: {name}")
        } else {
            name.clone()
        };
        let (inner, shut) = crate::shell::panel::window_head(f, r, &title, "drill/stop");
        if shut {
            acts.push(Action::Other(STOP.into()));
        }
        f.describe(
            "drill/stop",
            krayumi_ui::a11y::Role::Button,
            "Stop the drill",
        );
        // (a short window: the rest scrolls)
        let content = f.value("drill/body/height", 0.0);
        let mut measured = 0.0;
        f.column_in(inner, 0.0, |f| {
        f.scroll_area("drill/body", inner.h, content.max(inner.h), |f| {
        let top = f.alloc(0.0, 0.0).y;
        let x = inner.x;
        let iw = if content > inner.h { inner.w - 12.0 } else { inner.w };
        let mut y = top;
        let total = ss.total();
        let status = match ss.phase {
            Phase::Done if total == 1 => "Done".to_string(),
            Phase::Done => format!("All {total} rounds done"),
            _ if total == 1 => left.map_or(String::new(), |l| format!("{l} s left")),
            _ => format!(
                "Round {} of {}{}",
                ss.round + 1,
                total,
                left.map_or(String::new(), |l| format!("  ·  {l} s left"))
            ),
        };
        if !status.is_empty() {
            y += para(f, x, y, iw, &status, 13.0, kit::subtle(), 600);
        }
        y += 10.0;
        if ss.phase == Phase::Loading {
            let (got, want, done, error) = loading.clone().unwrap_or((0, 1, false, None));
            let text = match (&error, done) {
                (Some(why), true) => format!(
                    "Couldn't get a picture ({why}). Check the internet connection, then Again; offline, only pictures seen before can be used."
                ),
                _ if want > 1 => format!("Getting the pictures… {got} of {want} so far: it starts with the first."),
                _ => "Getting the picture…".to_string(),
            };
            y += para(f, x, y, iw, &text, 14.0, t.ink, 600) + 12.0;
            if error.is_some() && done {
                let half = (iw - 8.0) / 2.0;
                if kit::pill(f, "drill/again", Rect::new(x, y, half, 40.0), "Again", Kind::Primary, true) {
                    acts.push(Action::Other(AGAIN.into()));
                }
                if kit::pill(f, "drill/close-pictures", Rect::new(x + half + 8.0, y, half, 40.0), "Close", Kind::Secondary, true) {
                    acts.push(Action::Other(DISCARD.into()));
                }
                f.describe("drill/close-pictures", krayumi_ui::a11y::Role::Button, "Close, nothing kept");
            }
            measured = y + 44.0 - top;
            return;
        }
        if ss.phase != Phase::Done {
            // the target
            let ph = iw * PROMPT_H as f32 / PROMPT_W as f32;
            f.put(
                Quad::rect(x, y, iw, ph, [1.0, 1.0, 1.0, 1.0])
                    .radius(10.0)
                    .border(1.0, t.line),
            );
            if ss.prompt.len() == (PROMPT_W * PROMPT_H * 4) as usize {
                f.picture(
                    &format!("drill/target/{}/{}", ss.seed, ss.round),
                    PROMPT_W,
                    PROMPT_H,
                    &ss.prompt,
                    Rect::new(x, y, iw, ph),
                );
            }
            f.describe(
                "drill/target",
                krayumi_ui::a11y::Role::Image,
                if credit.is_some() { "The picture to draw" } else { "The target to copy" },
            );
            y += ph + 6.0;
            // (the picture's credit, as its licence asks)
            if let Some(c) = &credit {
                y += para(f, x, y, iw, c, 11.0, kit::subtle(), 500);
            }
            y += 6.0;
        }
        match ss.phase {
            Phase::Loading => {}
            Phase::Drawing => {
                // (what this round asks, first: a warm-up changes drill from round to round)
                y += para(f, x, y, iw, &blurb, 14.0, t.ink, 700) + 8.0;
                for (i, step) in how_to.iter().enumerate() {
                    y += para(f, x, y, iw, &format!("{}. {step}", i + 1), 13.0, t.ink, 500) + 6.0;
                }
                y += 6.0;
                if kit::pill(
                    f,
                    "drill/done",
                    Rect::new(x, y, iw, 40.0),
                    "Done: score it",
                    Kind::Primary,
                    true,
                ) {
                    acts.push(Action::Other(DONE.into()));
                }
            }
            Phase::Scored => {
                let score = ss.scores.last().copied().unwrap_or(1.0);
                y += para(f, x, y, iw, &format!("{score:.1} / 10"), 30.0, t.ink, 800) + 6.0;
                // where it's off, on the drawing
                if let Some(w) = ss.shown.as_ref().filter(|w| !(w.drawn.is_empty() && w.greys.is_empty())) {
                    let label = if hide_where { "Show me where" } else { "Hide where" };
                    if !hide_where {
                        y += legend(f, x, y, w);
                    }
                    let bw = kit::pill_width(f, label);
                    if kit::pill(f, "drill/where", Rect::new(x, y, bw, 32.0), label, Kind::Secondary, true) {
                        acts.push(Action::Other(dr::WHERE.into()));
                    }
                    y += 44.0;
                }
                for tip in ss.tips.iter().take(3) {
                    y += para(f, x, y, iw, &tip.title, 14.0, t.ink, 700) + 2.0;
                    y += para(f, x, y, iw, &tip.text, 13.0, kit::subtle(), 500) + 2.0;
                    if let Some(l) = &tip.lesson {
                        let title = lesson_title(l);
                        y += para(f, x, y, iw, &format!("Lesson: {title}"), 12.0, t.coral, 700)
                            + 4.0;
                    }
                    y += 6.0;
                }
                if let Some(p) = &ss.praise {
                    y += para(f, x, y, iw, &format!("✓ {p}"), 13.0, t.ink, 600) + 8.0;
                }
                let last = ss.scores.len() as u32 >= total;
                let label = if last { "See the result" } else { "Next round" };
                if kit::pill(
                    f,
                    "drill/next",
                    Rect::new(x, y, iw, 40.0),
                    label,
                    Kind::Primary,
                    true,
                ) {
                    acts.push(Action::Other(NEXT.into()));
                }
            }
            Phase::Done if ss.warmup.is_some() => {
                let sum = ss
                    .warmup
                    .as_ref()
                    .and_then(|w| w.summary.clone())
                    .unwrap_or_default();
                let avg = ss.scores.iter().sum::<f64>() / ss.scores.len().max(1) as f64;
                y += para(f, x, y, iw, &format!("{avg:.1} / 10"), 26.0, t.ink, 800) + 4.0;
                y += para(f, x, y, iw, &sum.line, 14.0, t.ink, 600) + 8.0;
                let weeks: Vec<String> = sum
                    .weeks
                    .iter()
                    .map(|w| w.map_or("–".into(), |v| format!("{v:.1}")))
                    .collect();
                y += para(
                    f,
                    x,
                    y,
                    iw,
                    &format!("Last four weeks: {}", weeks.join("  ·  ")),
                    13.0,
                    kit::subtle(),
                    600,
                ) + 4.0;
                let days = if sum.streak == 1 {
                    "Practised today".to_string()
                } else {
                    format!("{} days in a row", sum.streak)
                };
                y += para(f, x, y, iw, &days, 13.0, t.coral, 700) + 12.0;
                let half = (iw - 8.0) / 2.0;
                if kit::pill(
                    f,
                    "drill/close-warm",
                    Rect::new(x, y, half, 40.0),
                    "Close",
                    Kind::Primary,
                    true,
                ) {
                    acts.push(Action::Other(DISCARD.into()));
                }
                f.describe(
                    "drill/close-warm",
                    krayumi_ui::a11y::Role::Button,
                    "Close the warm-up, nothing kept",
                );
                if kit::pill(
                    f,
                    "drill/keep",
                    Rect::new(x + half + 8.0, y, half, 40.0),
                    "Keep it",
                    Kind::Secondary,
                    true,
                ) {
                    acts.push(Action::Other(KEEP_IT.into()));
                }
                f.describe(
                    "drill/keep",
                    krayumi_ui::a11y::Role::Button,
                    "Keep the warm-up's drawing as a project",
                );
                y += 48.0;
                if kit::pill(
                    f,
                    "drill/again",
                    Rect::new(x, y, iw, 36.0),
                    "Again",
                    Kind::Ghost,
                    true,
                ) {
                    acts.push(Action::Other(AGAIN.into()));
                }
            }
            Phase::Done if plan.is_some() => {
                let avg = ss.scores.iter().sum::<f64>() / ss.scores.len().max(1) as f64;
                let head = if ss.scores.len() > 1 {
                    format!("{avg:.1} / 10 on average")
                } else {
                    format!("{avg:.1} / 10")
                };
                y += para(f, x, y, iw, &head, 26.0, t.ink, 800) + 6.0;
                if ss.scores.len() > 1 {
                    let list: Vec<String> = ss.scores.iter().map(|v| format!("{v:.1}")).collect();
                    y += para(f, x, y, iw, &format!("Pictures: {}", list.join(", ")), 13.0, kit::subtle(), 600) + 6.0;
                }
                if streak > 0 {
                    let days = if streak == 1 { "Today's done".to_string() } else { format!("{streak} days in a row") };
                    y += para(f, x, y, iw, &days, 13.0, t.coral, 700) + 6.0;
                }
                y += 6.0;
                let half = (iw - 8.0) / 2.0;
                if kit::pill(f, "drill/close-pictures", Rect::new(x, y, half, 40.0), "Close", Kind::Primary, true) {
                    acts.push(Action::Other(DISCARD.into()));
                }
                f.describe("drill/close-pictures", krayumi_ui::a11y::Role::Button, "Close, nothing kept");
                if kit::pill(f, "drill/keep", Rect::new(x + half + 8.0, y, half, 40.0), "Keep it", Kind::Secondary, true) {
                    acts.push(Action::Other(KEEP_IT.into()));
                }
                f.describe("drill/keep", krayumi_ui::a11y::Role::Button, "Keep the drawing as a project");
                y += 48.0;
                let again = if plan == Some(pictures::Plan::Daily) { "Draw it again" } else { "Again, new pictures" };
                if kit::pill(f, "drill/again", Rect::new(x, y, iw, 36.0), again, Kind::Ghost, true) {
                    acts.push(Action::Other(AGAIN.into()));
                }
            }
            Phase::Done => {
                let avg = ss.scores.iter().sum::<f64>() / ss.scores.len().max(1) as f64;
                y += para(
                    f,
                    x,
                    y,
                    iw,
                    &format!("{avg:.1} / 10 on average"),
                    26.0,
                    t.ink,
                    800,
                ) + 6.0;
                let list: Vec<String> = ss.scores.iter().map(|v| format!("{v:.1}")).collect();
                y += para(
                    f,
                    x,
                    y,
                    iw,
                    &format!("Rounds: {}", list.join(", ")),
                    13.0,
                    kit::subtle(),
                    600,
                ) + 12.0;
                let half = (iw - 8.0) / 2.0;
                if kit::pill(
                    f,
                    "drill/again",
                    Rect::new(x, y, half, 40.0),
                    "Again",
                    Kind::Primary,
                    true,
                ) {
                    acts.push(Action::Other(AGAIN.into()));
                }
                if kit::pill(
                    f,
                    "drill/more",
                    Rect::new(x + half + 8.0, y, half, 40.0),
                    "Other drills",
                    Kind::Secondary,
                    true,
                ) {
                    acts.push(Action::Other(STOP.into()));
                    acts.push(Action::Other(dr::OPEN.into()));
                }
            }
        }
        measured = y + 44.0 - top;
        });
        });
        if (measured - content).abs() > 0.5 {
            f.set_value("drill/body/height", measured);
            f.again_at(std::time::Instant::now());
        }
    });
    s.actions.extend(acts);
}
