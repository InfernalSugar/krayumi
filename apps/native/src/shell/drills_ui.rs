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
use crate::shell::engine::warmup;
use crate::shell::kit;
use crate::state::{Action, State};

/// A line of text laid out in `w` at (`x`, `y`): its height.
#[allow(clippy::too_many_arguments)]
fn para(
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
    let t = f.theme();
    f.block(r);
    f.put(
        Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
            .radius(22.0)
            .shadow(18.0),
    );
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, t.card)
            .radius(22.0)
            .border(1.0, t.line),
    );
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
}

const TABS: [&str; 3] = ["Drills", "Lessons", "Progress"];

fn list(f: &mut Frame, win: Rect, s: &mut State) {
    let w = (win.w - 64.0).clamp(420.0, 780.0);
    let h = (win.h - 96.0).clamp(360.0, 860.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let mut acts: Vec<Action> = Vec::new();
    let tab = s.drills.tab.min(2);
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
    );
    f.overlay(|f| {
        let t = f.theme();
        card(f, r);
        f.name_rect("window/Drills", r);
        let inner = r.inset(22.0);
        let l = f.lay_out("Drills and lessons", &Style::display(22.0, t.ink).weight(800), None);
        f.put_text(&l, inner.x, inner.y);
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::pill(f, "drills/close", cr, "×", Kind::Ghost, true) || crate::shell::kit::esc(f) {
            acts.push(Action::Other(CLOSE.into()));
        }
        f.describe("drills/close", krayumi_ui::a11y::Role::Button, "Close the drills");
        // the tabs
        let mut tx = inner.x;
        let ty = inner.y + 40.0;
        for (i, name) in TABS.iter().enumerate() {
            let bw = kit::pill_width(f, name);
            if kit::pill(
                f,
                &format!("drills/tab/{i}"),
                Rect::new(tx, ty, bw, 34.0),
                name,
                if i == tab { Kind::Primary } else { Kind::Ghost },
                true,
            ) {
                acts.push(Action::Other(format!("{}{i}", dr::TAB)));
                acts.push(Action::Other(dr::LESSONS_BACK.into()));
            }
            tx += bw + 6.0;
        }
        let y0 = ty + 48.0;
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
                            let name = if r.id == warmup::ID {
                                "Warm-up"
                            } else {
                                drills::drill(&r.id).map_or(r.id.as_str(), |d| d.name.as_str())
                            };
                            y += para(f, x, y, rw, &format!("{name}: {:.1}", r.avg), 13.0, t.ink, 600) + 4.0;
                        }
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

/// The Drills tab's warm-up: its length, weak spots first, its drills, Start. Its height.
fn warm_block(
    f: &mut Frame,
    x: f32,
    y0: f32,
    rw: f32,
    warm: &(u32, bool, Vec<String>),
    acts: &mut Vec<Action>,
) -> f32 {
    let t = f.theme();
    let (minutes, weak, chosen) = warm;
    let mut y = y0;
    y += para(f, x, y, rw, "Warm-up", 16.0, t.ink, 800) + 4.0;
    y += para(
        f,
        x,
        y,
        rw,
        "A few timed rounds from the warm-up drills, one after another: each is scored when its time is up and the next comes by itself. In a tab of its own, thrown away unless you keep it.",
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
fn row(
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

fn session(f: &mut Frame, area: Rect, s: &mut State) {
    let Some(ss) = s.drills.session.clone() else {
        return;
    };
    let Some(d) = drills::drill(&ss.id) else {
        return;
    };
    let w = 360.0;
    // (the canvas-first interface: in the room its corners leave, never under their
    // controls or over the timeline)
    let free = crate::shell::corners::clear_of(area);
    let r = Rect::new(
        free.right() - w - 16.0,
        free.y + 16.0,
        w,
        (free.h - 32.0).min(820.0),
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
    let mut acts: Vec<Action> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        card(f, r);
        f.name_rect("window/Drill", r);
        let inner = r.inset(18.0);
        let x = inner.x;
        let iw = inner.w;
        let mut y = inner.y;
        let title = if ss.warmup.is_some() {
            format!("Warm-up: {}", d.name)
        } else {
            d.name.clone()
        };
        y += para(f, x, y, iw - 40.0, &title, 18.0, t.ink, 800) + 2.0;
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::pill(f, "drill/stop", cr, "×", Kind::Ghost, true) {
            acts.push(Action::Other(STOP.into()));
        }
        f.describe(
            "drill/stop",
            krayumi_ui::a11y::Role::Button,
            "Stop the drill",
        );
        let total = ss.total();
        let status = match ss.phase {
            Phase::Done => format!("All {total} rounds done"),
            _ => format!(
                "Round {} of {}{}",
                ss.round + 1,
                total,
                left.map_or(String::new(), |l| format!("  ·  {l} s left"))
            ),
        };
        y += para(f, x, y, iw, &status, 13.0, kit::subtle(), 600) + 10.0;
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
                "The target to copy",
            );
            y += ph + 12.0;
        }
        match ss.phase {
            Phase::Drawing => {
                // (what this round asks, first: a warm-up changes drill from round to round)
                y += para(f, x, y, iw, &d.blurb, 14.0, t.ink, 700) + 8.0;
                for (i, step) in d.how_to.iter().enumerate() {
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
                let label = match (last, ss.warmup.is_some()) {
                    (true, _) => "See the result",
                    (false, true) => "Next round now",
                    (false, false) => "Next round",
                };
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
    });
    s.actions.extend(acts);
}
