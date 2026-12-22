//! The Replay window: the replay's picture, the creator's credit, a scrubber over its
//! strokes, step back / play / step on, the last stroke's details (brush, size, opacity,
//! colour, speed, layer), one layer shown alone, Draw along, Close. Drawing along, a small
//! card stays (the score, Skip, Stop) and the next stroke shows as a ghost on the canvas.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::replay::{ALONG, CLOSE, LAYER, PLAY, SKIP, TO};
use crate::shell::kit;
use crate::state::{Action, State};

/// The ghost's colour.
const GHOST: [f32; 4] = [0.22, 0.47, 0.93, 1.0];

pub fn build(f: &mut Frame, win: Rect, canvas: Rect, s: &mut State) {
    let Some(r) = s.replay.clone() else {
        return;
    };
    if r.along {
        along(f, canvas, s, &r);
        return;
    }
    if r.total == 0 && r.picture.is_none() {
        start(f, win, s);
        return;
    }
    let w = (win.w * 0.86).min(1500.0);
    let h = (win.h * 0.86).min(1000.0);
    let rect = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Replay", rect);
        crate::shell::kit::card_seen(rect);
        f.put(Quad::rect(rect.x, rect.y + 8.0, rect.w, rect.h, t.shadow(0.16)).radius(28.0).shadow(18.0));
        f.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card).radius(28.0).border(1.0, t.line));
        let inner = rect.inset(20.0);
        let side = 300.0;
        let title = f.lay_out(&format!("Replay · {}", r.title), &Style::display(20.0, t.ink).weight(800), Some(inner.w - side));
        f.put_text(&title, inner.x, inner.y);
        let by = f.lay_out(&format!("By {}", r.creator), &Style::body(13.0, kit::subtle()).weight(600), None);
        f.put_text(&by, inner.x, inner.y + title.height + 4.0);
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::close_button(f, "replay/close", cr) || crate::shell::kit::esc(f) {
            acts.push(CLOSE.into());
        }
        f.describe("replay/close", Role::Button, "Close the replay");
        // the picture
        let top = inner.y + title.height + by.height + 16.0;
        let pic = Rect::new(inner.x, top, inner.w - side - 20.0, inner.bottom() - top - 70.0);
        f.put(Quad::rect(pic.x, pic.y, pic.w, pic.h, alpha(t.ink, 0.06)).radius(12.0));
        if let Some((pw, ph, px, v)) = &r.picture {
            let k = (pic.w / *pw as f32).min(pic.h / *ph as f32);
            let (dw, dh) = (*pw as f32 * k, *ph as f32 * k);
            f.picture(&format!("replay/picture/{v}"), *pw, *ph, px, Rect::new(pic.x + (pic.w - dw) / 2.0, pic.y + (pic.h - dh) / 2.0, dw, dh));
        }
        // the scrubber, and the buttons under it
        let mut at = r.target as f32;
        f.column_in(Rect::new(inner.x, pic.bottom() + 12.0, pic.w, 28.0), 0.0, |f| {
            if f.slider("replay/scrub", &mut at, 0.0, r.total.max(1) as f32, pic.w).changed {
                acts.push(format!("{TO}{}", at.round() as usize));
            }
        });
        let by_ = pic.bottom() + 44.0;
        let mut x = inner.x;
        let mut button = |f: &mut Frame, name: &str, text: &str, kind: Kind| -> bool {
            let bw = kit::pill_width(f, text);
            let hit = kit::pill(f, name, Rect::new(x, by_, bw, 34.0), text, kind, true);
            x += bw + 8.0;
            hit
        };
        if button(f, "replay/back", "◀ Stroke", Kind::Secondary) {
            acts.push(format!("{TO}{}", r.target.saturating_sub(1)));
        }
        if button(f, "replay/play", if r.playing { "Pause" } else { "Play" }, Kind::Primary) {
            acts.push(PLAY.into());
        }
        if button(f, "replay/next", "Stroke ▶", Kind::Secondary) {
            acts.push(format!("{TO}{}", (r.target + 1).min(r.total)));
        }
        let shown = match r.only {
            Some(i) => format!("Layer: {} ›", r.layers.get(i).cloned().unwrap_or_default()),
            None => "Layer: all ›".to_string(),
        };
        if button(f, "replay/layer", &shown, Kind::Ghost) {
            let next = match r.only {
                None if !r.layers.is_empty() => "0".to_string(),
                Some(i) if i + 1 < r.layers.len() => (i + 1).to_string(),
                _ => "all".into(),
            };
            acts.push(format!("{LAYER}{next}"));
        }
        if button(f, "replay/along", "Draw along", Kind::Primary) {
            acts.push(ALONG.into());
        }
        // the side: where it is, the stroke's details
        let sx = inner.right() - side;
        let mut y = top;
        let line = |f: &mut Frame, y: &mut f32, text: &str, size: f32, c: [f32; 4], weight: u16| {
            let l = f.lay_out(text, &Style::body(size, c).weight(weight), Some(side));
            f.put_text(&l, sx, *y);
            *y += l.height + 6.0;
        };
        line(f, &mut y, &format!("Stroke {} of {}", r.at, r.total), 16.0, t.ink, 800);
        if r.at != r.target {
            line(f, &mut y, "Drawing…", 12.0, kit::subtle(), 600);
        }
        if let Some(i) = &r.info {
            line(f, &mut y, &format!("{}{}", i.brush, if i.eraser { " (eraser)" } else { "" }), 14.0, t.ink, 700);
            line(f, &mut y, &format!("Size {:.1} px · opacity {:.0}%", i.px, i.opacity * 100.0), 13.0, t.ink, 500);
            line(f, &mut y, &format!("On “{}”", i.layer), 13.0, t.ink, 500);
            line(f, &mut y, &format!("{:.0} px a second, over {:.1} s", i.speed, i.secs), 13.0, t.ink, 500);
            let n = u32::from_str_radix(i.colour.trim_start_matches('#'), 16).unwrap_or(0);
            let c = [((n >> 16) & 255) as f32 / 255.0, ((n >> 8) & 255) as f32 / 255.0, (n & 255) as f32 / 255.0, 1.0];
            f.put(Quad::rect(sx, y, 36.0, 24.0, c).radius(6.0).border(1.0, t.line));
            let l = f.lay_out(&i.colour, &Style::body(13.0, t.ink).weight(600), None);
            f.put_text(&l, sx + 44.0, y + 4.0);
            y += 34.0;
        }
        line(f, &mut y, "Draw along: the next stroke shows over your canvas; draw it on your own layer and see how close you came.", 12.0, kit::subtle(), 500);
    });
    s.actions.extend(acts.into_iter().map(Action::Other));
}

/// Nothing open yet: share this frame's replay, or open one.
fn start(f: &mut Frame, win: Rect, s: &mut State) {
    use crate::shell::engine::replay::{OPEN, SHARE};
    let (w, h) = (460.0, 250.0);
    let rect = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let mut act: Option<&str> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Replay", rect);
        crate::shell::kit::card_seen(rect);
        f.put(Quad::rect(rect.x, rect.y + 4.0, rect.w, rect.h, t.shadow(0.16)).radius(28.0).shadow(18.0));
        f.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card).radius(28.0).border(1.0, t.line));
        f.column_in(rect.inset(20.0), 10.0, |f| {
            f.heading("Replays");
            kit::text(
                f,
                "Share how this frame was drawn, stroke by stroke, or open someone's replay to explore it and draw along.",
                13.0,
                kit::subtle(),
                500,
            );
            f.row(36.0, |f| {
                if f.button("replay/share", "Share this frame…", Kind::Primary).clicked {
                    act = Some(SHARE);
                }
                if f.button("replay/open", "Open a replay…", Kind::Secondary).clicked {
                    act = Some(OPEN);
                }
            });
            if !s.project.note.is_empty() && s.project.note.contains("replay") {
                kit::text(f, &s.project.note, 12.0, t.coral, 600);
            }
            if f.button("replay/cancel", "Close", Kind::Ghost).clicked || crate::shell::kit::esc(f) {
                act = Some(CLOSE);
            }
        });
    });
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}

/// Drawing along: the ghost on the canvas, and a small card.
fn along(f: &mut Frame, canvas: Rect, s: &mut State, r: &crate::shell::engine::replay::ReplayUi) {
    let mut acts: Vec<String> = Vec::new();
    // the ghost: the stroke's path, its start marked
    for w in r.ghost.windows(2) {
        let a = s.view.to_screen(canvas, w[0].0, w[0].1);
        let b = s.view.to_screen(canvas, w[1].0, w[1].1);
        f.put(Quad::segment(a, b, 4.0, alpha(GHOST, 0.45)));
    }
    if let Some(p) = r.ghost.first() {
        let (x, y) = s.view.to_screen(canvas, p.0, p.1);
        f.put(Quad::rect(x - 7.0, y - 7.0, 14.0, 14.0, alpha(GHOST, 0.8)).radius(7.0));
    }
    let w = 320.0;
    let ui = crate::shell::corners::clear_of(canvas);
    let rect = Rect::new(ui.right() - w - 16.0, ui.bottom() - 190.0, w, 174.0);
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Replay", rect);
        crate::shell::kit::card_seen(rect);
        f.put(
            Quad::rect(rect.x, rect.y + 4.0, rect.w, rect.h, t.shadow(0.16))
                .radius(18.0)
                .shadow(14.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(18.0)
                .border(1.0, t.line),
        );
        f.column_in(rect.inset(14.0), 8.0, |f| {
            kit::text(
                f,
                &format!("Draw along · {} by {}", r.title, r.creator),
                13.0,
                t.ink,
                800,
            );
            let msg = if r.ghost.is_empty() {
                "That's every stroke. Well done!".to_string()
            } else {
                format!(
                    "Draw the blue stroke (stroke {} of {}), from the dot.",
                    r.at + 1,
                    r.total
                )
            };
            kit::text(f, &msg, 12.0, kit::subtle(), 500);
            if let Some((n, sc)) = r.scores.last() {
                let avg = r.scores.iter().map(|x| x.1).sum::<f32>() / r.scores.len() as f32;
                kit::text(
                    f,
                    &format!(
                        "Stroke {n}: {sc:.1}/10 · average {avg:.1} over {}",
                        r.scores.len()
                    ),
                    13.0,
                    t.ink,
                    700,
                );
            }
            f.row(32.0, |f| {
                if f.button("replay/skip", "Skip", Kind::Secondary).clicked {
                    acts.push(SKIP.into());
                }
                if f.button("replay/stop", "Back to the replay", Kind::Ghost)
                    .clicked
                {
                    acts.push(ALONG.into());
                }
            });
        });
    });
    s.actions.extend(acts.into_iter().map(Action::Other));
}
