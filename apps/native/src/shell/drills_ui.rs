//! The Drills window (Help › Drills and lessons…): the website's fundamentals drills by
//! skill, with the anime drills under their own heading and your last score for each; and
//! the card beside the canvas while one is played (`engine::drills`).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::drills::{
    self as dr, AGAIN, CLOSE, DONE, NEXT, PROMPT_H, PROMPT_W, Phase, START, STOP,
};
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

pub fn build(f: &mut Frame, win: Rect, card_rect: Rect, s: &mut State) {
    if s.drills.open {
        list(f, win, s);
    }
    if s.drills.session.is_some() && !s.home.shown {
        session(f, card_rect, s);
    }
}

fn list(f: &mut Frame, win: Rect, s: &mut State) {
    let w = (win.w - 64.0).clamp(420.0, 760.0);
    let h = (win.h - 96.0).clamp(360.0, 860.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let mut acts: Vec<Action> = Vec::new();
    let lasts: Vec<(String, Option<f64>)> = drills::drills()
        .iter()
        .map(|d| (d.id.clone(), dr::last(&mut s.drills, &d.id)))
        .collect();
    let gs = groups();
    f.overlay(|f| {
        let t = f.theme();
        card(f, r);
        f.name_rect("window/Drills", r);
        let inner = r.inset(22.0);
        let l = f.lay_out("Drills", &Style::display(22.0, t.ink).weight(800), None);
        f.put_text(&l, inner.x, inner.y);
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::pill(f, "drills/close", cr, "×", Kind::Ghost, true) {
            acts.push(Action::Other(CLOSE.into()));
        }
        f.describe("drills/close", krayumi_ui::a11y::Role::Button, "Close the drills");
        let sub = format!(
            "{} short, scored exercises, the same as on the website: a fresh target every round, drawn with your own brush.",
            drills::drills().len()
        );
        let y0 = inner.y + 40.0;
        let sh = para(f, inner.x, y0, inner.w - 40.0, &sub, 13.0, kit::subtle(), 500);
        let body = Rect::new(inner.x, y0 + sh + 14.0, inner.w, inner.bottom() - y0 - sh - 14.0);
        let key = "drills/list/height";
        let content = f.value(key, body.h).max(body.h);
        let mut measured = content;
        f.column_in(body, 0.0, |f| {
            f.scroll_area("drills/list", body.h, content, |f| {
                let top = f.alloc(0.0, 0.0).y;
                let mut y = top;
                let x = body.x;
                let rw = body.w - 14.0;
                for (name, list) in &gs {
                    y += para(f, x, y, rw, name, 16.0, t.ink, 800) + 6.0;
                    for d in list {
                        let last = lasts.iter().find(|l| l.0 == d.id).and_then(|l| l.1);
                        let bw = kit::pill_width(f, "Start");
                        let row_top = y;
                        let tw = rw - bw - 12.0;
                        let h1 = para(f, x, y, tw, &d.name, 14.0, t.ink, 700);
                        let meta = format!(
                            "{}{} rounds{}{}",
                            d.blurb.clone() + "  ·  ",
                            d.rounds,
                            d.seconds_per_round
                                .map_or(String::new(), |s| format!(", {s} s each")),
                            last.map_or(String::new(), |v| format!("  ·  last {v:.1}"))
                        );
                        let h2 = para(f, x, y + h1 + 2.0, tw, &meta, 12.0, kit::subtle(), 500);
                        let rh = (h1 + h2 + 2.0).max(34.0);
                        if kit::pill(
                            f,
                            &format!("drills/start/{}", d.id),
                            Rect::new(x + rw - bw, row_top + (rh - 34.0) / 2.0, bw, 34.0),
                            "Start",
                            Kind::Secondary,
                            true,
                        ) {
                            acts.push(Action::Other(format!("{START}{}", d.id)));
                        }
                        f.describe(
                            &format!("drills/start/{}", d.id),
                            krayumi_ui::a11y::Role::Button,
                            &format!("Start {}", d.name),
                        );
                        y += rh + 12.0;
                    }
                    y += 8.0;
                }
                let _ = f.alloc(0.0, (y - top).max(0.0));
                measured = y - top + 12.0;
            });
        });
        f.set_value(key, measured);
    });
    s.actions.extend(acts);
}

fn session(f: &mut Frame, area: Rect, s: &mut State) {
    let Some(ss) = s.drills.session.clone() else {
        return;
    };
    let Some(d) = drills::drill(&ss.id) else {
        return;
    };
    let w = 360.0;
    let r = Rect::new(
        area.right() - w - 16.0,
        area.y + 16.0,
        w,
        (area.h - 32.0).min(820.0),
    );
    // the canvas fitted in the room left of the card, so nothing of it is under the card
    if ss.fit {
        let room = Rect::new(area.x, area.y, (r.x - 16.0 - area.x).max(200.0), area.h);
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
        y += para(f, x, y, iw - 40.0, &d.name, 18.0, t.ink, 800) + 2.0;
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::pill(f, "drill/stop", cr, "×", Kind::Ghost, true) {
            acts.push(Action::Other(STOP.into()));
        }
        f.describe(
            "drill/stop",
            krayumi_ui::a11y::Role::Button,
            "Stop the drill",
        );
        let status = match ss.phase {
            Phase::Done => format!("All {} rounds done", d.rounds),
            _ => format!(
                "Round {} of {}{}",
                ss.round + 1,
                d.rounds,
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
                let last = ss.scores.len() as u32 >= d.rounds;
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
