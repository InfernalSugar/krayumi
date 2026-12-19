//! The animation coach on screen (S15-T02): the card beside the canvas (what's followed,
//! the timing, a spacing chart for each part of the path, the volume of each drawing, the
//! notes, praise), and its marks over the canvas: the path through the drawings, the smooth
//! arcs fitted to it, and a numbered ring on each note's drawing. The engine does the
//! looking ([`crate::shell::engine::coach`]).

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use super::kit;
use crate::shell::engine::coach::{CLOSE, GO, MARKS, RUN};
use crate::state::{Action, State};

/// The arcs' colour (the notes' are coral).
const ARC: [f32; 4] = [0.18, 0.62, 0.55, 1.0];

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if s.home.shown || !s.coach.open {
        return;
    }
    if s.coach.marks {
        marks(f, card, s);
    }
    panel(f, card, s);
}

/// The path, its arcs and the notes over the canvas.
fn marks(f: &mut Frame, card: Rect, s: &State) {
    let Some(r) = &s.coach.report else {
        return;
    };
    let t = f.theme();
    let to = |x: f32, y: f32| s.view.to_screen(card, x, y);
    for arc in &r.arcs {
        for w in arc.windows(2) {
            f.put(Quad::segment(
                to(w[0].0, w[0].1),
                to(w[1].0, w[1].1),
                2.5,
                alpha(ARC, 0.85),
            ));
        }
    }
    for w in r.poses.windows(2) {
        f.put(Quad::segment(
            to(w[0].x, w[0].y),
            to(w[1].x, w[1].y),
            1.0,
            alpha(t.ink, 0.35),
        ));
    }
    for p in &r.poses {
        let (x, y) = to(p.x, p.y);
        let here = s.frame >= p.frame && s.frame < p.frame + p.hold;
        let d = if here { 12.0 } else { 8.0 };
        f.put(
            Quad::rect(
                x - d / 2.0,
                y - d / 2.0,
                d,
                d,
                if here { t.ink } else { t.card },
            )
            .radius(d / 2.0)
            .border(2.0, t.ink),
        );
    }
    for (i, n) in r.notes.iter().enumerate() {
        let (x, y) = to(n.at.0, n.at.1);
        let rr = 18.0;
        f.put(
            Quad::rect(x - rr, y - rr, rr * 2.0, rr * 2.0, alpha(t.coral, 0.08))
                .radius(rr)
                .border(2.5, t.coral),
        );
        let b = 20.0;
        let (bx, by) = (x + rr * 0.7 - b / 2.0, y - rr * 0.7 - b / 2.0);
        f.put(Quad::rect(bx, by, b, b, t.coral).radius(b / 2.0));
        let l = f.lay_out(
            &(i + 1).to_string(),
            &Style::body(12.0, t.on_ink).weight(800),
            None,
        );
        f.put_text(&l, bx + (b - l.width) / 2.0, by + (b - l.height) / 2.0);
    }
}

/// The coach's tabs: Spacing, Volume, Notes.
const COACH_TABS: [(&str, &str); 3] = [
    ("M4 12h.01 M8 12h.01 M13 12h.01 M19 12h.01", "Spacing"),
    ("M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z", "Volume"),
    ("M6 4h12v16H6z M9 8h6 M9 12h6", "Notes"),
];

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

fn panel(f: &mut Frame, card: Rect, s: &mut State) {
    let ui = crate::shell::corners::clear_of(card);
    let w = (ui.w * 0.34).clamp(340.0, 440.0);
    let h = (ui.h - 32.0).clamp(320.0, 820.0);
    let rect = Rect::new(ui.right() - w - 16.0, ui.y + 16.0, w, h);
    let rect = crate::shell::corners::clear_of_cards(rect, s);
    let c = s.coach.clone();
    let mut acts: Vec<Action> = Vec::new();
    let mut learn = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Animation coach", rect);
        f.put(
            Quad::rect(
                rect.x + 2.0,
                rect.y + 8.0,
                rect.w,
                rect.h,
                alpha(t.ink, 0.14),
            )
            .radius(22.0)
            .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let inner = rect.inset(18.0);
        let l = f.lay_out(
            "Animation coach",
            &Style::display(18.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, inner.x, inner.y + 4.0);
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::pill(f, "coach/close", cr, "×", Kind::Ghost, true) || crate::shell::kit::esc(f) {
            acts.push(Action::Other(CLOSE.into()));
        }
        f.describe("coach/close", Role::Button, "Close the animation coach");
        let mut y = inner.y + 40.0;
        y += para(
            f,
            inner.x,
            y,
            inner.w,
            &format!(
                "Layer “{}” · frames {}–{} · follows {}",
                c.layer,
                c.from + 1,
                c.to.max(c.from + 1),
                c.follows
            ),
            12.0,
            kit::subtle(),
            600,
        ) + 10.0;
        let again_w = kit::pill_width(f, "Check again");
        if kit::pill(
            f,
            "coach/again",
            Rect::new(inner.x, y, again_w, 36.0),
            "Check again",
            Kind::Secondary,
            true,
        ) {
            acts.push(Action::Other(RUN.into()));
        }
        let label = if c.marks { "Hide marks" } else { "Show marks" };
        let mw = kit::pill_width(f, "Hide marks");
        if kit::pill(
            f,
            "coach/marks",
            Rect::new(inner.x + again_w + 8.0, y, mw, 36.0),
            label,
            Kind::Ghost,
            true,
        ) {
            acts.push(Action::Other(MARKS.into()));
        }
        let lw = kit::pill_width(f, "Learn");
        if kit::pill(
            f,
            "coach/learn",
            Rect::new(inner.x + again_w + mw + 16.0, y, lw, 36.0),
            "Learn",
            Kind::Ghost,
            true,
        ) {
            learn = true;
        }
        y += 48.0;
        // what the coach found, one part at a time: Spacing, Volume, Notes
        let mut ctab = f.value("coach/tab", 0.0) as usize;
        if kit::icon_choices(
            f,
            "coach/tabs",
            Rect::new(inner.x, y, inner.w, 74.0),
            &COACH_TABS,
            &mut ctab,
        ) {
            f.set_value("coach/tab", ctab as f32);
        }
        y += 84.0;
        let body = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(40.0));
        let key = "coach/body/height";
        let content = f.value(key, body.h).max(body.h);
        let mut measured = content;
        f.column_in(body, 0.0, |f| {
            f.scroll_area("coach/body", body.h, content, |f| {
                let top = f.alloc(0.0, 0.0).y;
                let mut y = top;
                let x = body.x;
                let w = body.w - 12.0;
                if !c.error.is_empty() {
                    y += para(f, x, y, w, &c.error, 14.0, t.coral, 600) + 8.0;
                }
                if let Some(r) = &c.report {
                    y += para(f, x, y, w, &r.timing, 13.0, t.ink, 600) + 10.0;
                    for at in &c.lost {
                        y += para(
                            f,
                            x,
                            y,
                            w,
                            &format!(
                                "Lost the shape at frame {}: it changed too much to follow.",
                                at + 1
                            ),
                            12.0,
                            kit::subtle(),
                            500,
                        ) + 4.0;
                    }
                    if ctab == 0 {
                        // the spacing charts: each part's drawings as ticks along a line, as an
                        // animator's timing chart
                        if !r.parts.is_empty() {
                            y += para(f, x, y, w, "Spacing", 15.0, t.ink, 800) + 6.0;
                        }
                        for (a, b, ease) in &r.parts {
                            let (a, b) = (*a, *b);
                            let pa = r.poses[a];
                            let pb = r.poses[b];
                            y += para(
                                f,
                                x,
                                y,
                                w,
                                &format!("Frames {}–{}: {ease}", pa.frame + 1, pb.frame + 1),
                                12.0,
                                t.ink,
                                600,
                            ) + 6.0;
                            let mut along = vec![0f32];
                            for k in a..b {
                                let d = (r.poses[k + 1].x - r.poses[k].x)
                                    .hypot(r.poses[k + 1].y - r.poses[k].y);
                                along.push(along.last().copied().unwrap_or(0.0) + d);
                            }
                            let total = along.last().copied().unwrap_or(1.0).max(1e-3);
                            let ly = y + 12.0;
                            f.put(Quad::rect(x, ly, w, 2.0, alpha(t.ink, 0.4)));
                            for (k, d) in along.iter().enumerate() {
                                let p = r.poses[a + k];
                                let flagged = r.notes.iter().any(|n| {
                                    n.frame == p.frame && n.kind == critique::motion::Kind::Spacing
                                });
                                let tx = x + w * d / total;
                                let c = if flagged { t.coral } else { t.ink };
                                f.put(Quad::rect(tx - 1.0, ly - 8.0, 2.0, 18.0, c));
                            }
                            y += 30.0;
                        }
                    }
                    if ctab == 1 {
                        // the volume: a bar each drawing, against the middle one
                        if r.poses.len() >= 3 {
                            y += 4.0;
                            y += para(f, x, y, w, "Volume", 15.0, t.ink, 800) + 6.0;
                            let mut areas: Vec<f32> = r.poses.iter().map(|p| p.area).collect();
                            areas.sort_by(f32::total_cmp);
                            let mid = areas[areas.len() / 2].max(1.0);
                            let bw = (w / r.poses.len() as f32).min(16.0);
                            let bh = 36.0;
                            for (k, p) in r.poses.iter().enumerate() {
                                let v = (p.area / mid).clamp(0.0, 1.6) / 1.6;
                                let flagged = r.notes.iter().any(|n| {
                                    n.frame == p.frame && n.kind == critique::motion::Kind::Volume
                                });
                                let c = if flagged { t.coral } else { alpha(t.ink, 0.45) };
                                let hh = bh * v;
                                f.put(
                                    Quad::rect(
                                        x + k as f32 * bw + 1.0,
                                        y + bh - hh,
                                        (bw - 2.0).max(1.0),
                                        hh,
                                        c,
                                    )
                                    .radius(2.0),
                                );
                            }
                            // the middle drawing's size
                            let my = y + bh - bh / 1.6;
                            f.put(Quad::rect(
                                x,
                                my,
                                bw * r.poses.len() as f32,
                                1.0,
                                alpha(ARC, 0.9),
                            ));
                            y += bh + 12.0;
                        }
                    }
                    if ctab == 2 {
                        // the notes
                        if r.notes.is_empty() {
                            y += para(
                                f,
                                x,
                                y,
                                w,
                                "Nothing to fix that the coach can find.",
                                13.0,
                                kit::subtle(),
                                500,
                            ) + 6.0;
                        } else {
                            y += para(f, x, y, w, "Notes", 15.0, t.ink, 800) + 6.0;
                        }
                        for (i, n) in r.notes.iter().enumerate() {
                            let hgt = item(f, x, y, w, i + 1, n.kind.name(), &n.title, &n.tip);
                            let name = format!("coach/note/{i}");
                            let res = f.interact(id(&name), Rect::new(x, y, w, hgt - 8.0));
                            f.describe(
                                &name,
                                Role::Button,
                                &format!("Go to frame {}", n.frame + 1),
                            );
                            if res.hovered {
                                f.put(
                                    Quad::rect(
                                        x - 4.0,
                                        y - 4.0,
                                        w + 8.0,
                                        hgt - 4.0,
                                        alpha(t.ink, 0.05),
                                    )
                                    .radius(10.0),
                                );
                                f.tooltip(
                                    id(&name),
                                    "Go to this frame",
                                    Rect::new(x, y, w, hgt - 8.0),
                                );
                            }
                            if res.clicked {
                                acts.push(Action::Other(format!("{GO}{}", n.frame)));
                            }
                            y += hgt;
                        }
                        for p in &r.praise {
                            y += para(f, x, y, w, &format!("✓ {p}"), 13.0, t.ink, 600) + 6.0;
                        }
                    }
                }
                let _ = f.alloc(0.0, (y - top).max(0.0));
                measured = y - top + 12.0;
            });
        });
        f.set_value(key, measured);
    });
    if learn {
        s.help.open = true;
        s.help.entry = Some("anim.coach".into());
    }
    s.actions.extend(acts);
}

/// A numbered note: its number, its principle, its title, its tip. Its height.
#[allow(clippy::too_many_arguments)]
fn item(
    f: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    n: usize,
    kind: &str,
    title: &str,
    tip: &str,
) -> f32 {
    let t = f.theme();
    let b = 22.0;
    f.put(Quad::rect(x, y, b, b, t.coral).radius(b / 2.0));
    let l = f.lay_out(
        &n.to_string(),
        &Style::body(12.0, t.on_ink).weight(800),
        None,
    );
    f.put_text(&l, x + (b - l.width) / 2.0, y + (b - l.height) / 2.0);
    let tx = x + b + 10.0;
    let tw = w - b - 10.0;
    let h0 = para(f, tx, y + 1.0, tw, kind, 11.0, t.coral, 800);
    let h1 = para(f, tx, y + h0 + 3.0, tw, title, 14.0, t.ink, 700);
    let h2 = para(f, tx, y + h0 + h1 + 7.0, tw, tip, 13.0, kit::subtle(), 500);
    h0 + h1 + h2 + 20.0
}
