//! The Animate title card (S23-T18): over the canvas's corner while it's open. A preset
//! (Title card, Credits, Sign), how the text comes in (typed on, letters fading, words
//! fading, all fading) and when, how long it's held, how it goes out (fading, sliding off a
//! side) and how long that takes. Apply lays it on the text layer's timeline (one undo
//! step); Remove takes the title off (its frames stay as drawn).

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::titles::{CLOSE, INS, In, MOST, OUTS, Out, PREFIX, PRESETS};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 420.0;
const H: f32 = 600.0;

/// A "−  value  +" row: pushes `Title: <key> <value>` for a change.
fn stepper(
    f: &mut Frame,
    acts: &mut Vec<String>,
    key: &str,
    label: &str,
    v: u32,
    min: u32,
    unit: &str,
) {
    let t = f.theme();
    f.row(36.0, |f| {
        let l = f.alloc(120.0, 36.0);
        let lay = f.lay_out(
            label,
            &krayumi_ui::text::Style::body(13.0, t.ink).weight(700),
            None,
        );
        f.put_text(&lay, l.x, l.y + (36.0 - lay.height) / 2.0);
        if f.button(&format!("title/{key}-less"), "−", Kind::Secondary)
            .clicked
            && v > min
        {
            acts.push(format!("{PREFIX}{key} {}", v - 1));
        }
        let n = f.alloc(70.0, 36.0);
        let lay = f.lay_out(
            &format!("{v} {unit}"),
            &krayumi_ui::text::Style::body(13.0, t.ink).weight(600),
            None,
        );
        f.put_text(
            &lay,
            n.x + (70.0 - lay.width) / 2.0,
            n.y + (36.0 - lay.height) / 2.0,
        );
        if f.button(&format!("title/{key}-more"), "+", Kind::Secondary)
            .clicked
            && v < MOST
        {
            acts.push(format!("{PREFIX}{key} {}", v + 1));
        }
    });
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(card) = s.title_card.clone() else {
        return;
    };
    let a = card.anim.clone();
    let name = s
        .layers
        .iter()
        .zip(&s.sheet.tracks)
        .find(|(_, t)| t.layer == a.layer)
        .map_or(String::new(), |(l, _)| l.name.clone());
    let len = a.total(&card.text);
    let fps = s.fps.max(1);
    let r = Rect::new(
        canvas.right() - W - 16.0,
        crate::shell::kit::card_top(f, canvas),
        W,
        H.min(crate::shell::kit::card_room(f)).max(240.0),
    );
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Animate title", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(r.inset(18.0), 8.0, |f| {
            f.heading("Animate title");
            kit::text(f, &format!("Text layer · {name}"), 12.0, kit::subtle(), 600);
            f.row(36.0, |f| {
                for (id, name) in PRESETS {
                    if f.button(&format!("title/preset-{id}"), name, Kind::Secondary)
                        .clicked
                    {
                        acts.push(format!("{PREFIX}preset {id}"));
                    }
                }
            });
            kit::text(f, "Comes in", 13.0, t.ink, 700);
            let names: Vec<&str> = INS.iter().map(|x| x.2).collect();
            let mut i = INS.iter().position(|x| x.0 == a.enter).unwrap_or(0);
            if f.tabs("title/in", &names, &mut i).changed {
                acts.push(format!("{PREFIX}in {}", INS[i].1));
            }
            f.row(36.0, |f| {
                if f.button("title/start-here", "Start on this frame", Kind::Secondary)
                    .clicked
                {
                    acts.push(format!("{PREFIX}start here"));
                }
            });
            stepper(f, &mut acts, "start", "Starts on frame", a.start + 1, 1, "");
            if matches!(a.enter, In::TypeOn | In::LetterFade | In::WordFade) {
                let what = if a.enter == In::WordFade {
                    "A word every"
                } else {
                    "A letter every"
                };
                stepper(f, &mut acts, "per", what, a.per, 1, "fr");
            }
            if matches!(a.enter, In::LetterFade | In::WordFade | In::Fade) {
                stepper(f, &mut acts, "fade", "Each fades over", a.fade, 1, "fr");
            }
            stepper(f, &mut acts, "hold", "Held for", a.hold, 0, "fr");
            kit::text(f, "Goes out", 13.0, t.ink, 700);
            let names: Vec<&str> = OUTS.iter().map(|x| x.2).collect();
            let mut o = OUTS.iter().position(|x| x.0 == a.exit).unwrap_or(0);
            if f.tabs("title/out", &names, &mut o).changed {
                acts.push(format!("{PREFIX}out {}", OUTS[o].1));
            }
            if a.exit != Out::None {
                stepper(f, &mut acts, "out-len", "Over", a.out_len, 1, "fr");
            }
            kit::text(
                f,
                &format!(
                    "About {len} frames ({:.1} s). Coming in is drawn on the layer's frames; going out is two motion keys you can move.",
                    len as f32 / fps as f32
                ),
                12.0,
                kit::subtle(),
                500,
            );
            f.row(36.0, |f| {
                if f.button("title/apply", "Apply", Kind::Primary).clicked {
                    acts.push(crate::shell::engine::titles::APPLY.into());
                }
                if card.had
                    && f.button("title/remove", "Remove", Kind::Secondary).clicked
                {
                    acts.push(format!("{PREFIX}remove"));
                }
                if f.button("title/close", "Close", Kind::Secondary).clicked {
                    acts.push(CLOSE.into());
                }
            });
        });
    });
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for x in acts {
        // (frame numbers shown from 1)
        let x = match x.strip_prefix(&format!("{PREFIX}start ")) {
            Some(v) if v != "here" => {
                format!(
                    "{PREFIX}start {}",
                    v.parse::<u32>().unwrap_or(1).saturating_sub(1)
                )
            }
            _ => x,
        };
        s.actions.push(Action::Other(x));
    }
}
