//! The Actions card (File → Actions…), as the current app's: record the filters and
//! adjustments applied, then play an action back on the layer or on each of its drawings
//! through the cut; delete one.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::actions::{DELETE, PLAY, PLAY_EACH, RECORD, STOP};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 360.0;
const PAD: f32 = 16.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.actions_ui {
        return;
    }
    let n = s.settings.actions.len();
    let h = 150.0 + n as f32 * 84.0;
    let win = f.window();
    let y = (card.y + 70.0).min(win.bottom() - h - 8.0).max(win.y + 8.0);
    let rect = Rect::new(card.right() - W - 16.0, y, W, h);
    let mut push: Vec<String> = Vec::new();
    let mut close = false;
    let recording = s.actions_rec.as_ref().map(Vec::len);
    let names: Vec<(String, usize)> = s
        .settings
        .actions
        .iter()
        .map(|a| (a.name.clone(), a.steps.len()))
        .collect();
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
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
        f.column_in(rect.inset(PAD), 8.0, |f| {
            f.heading("Actions");
            let note = match recording {
                Some(k) => format!(
                    "Recording: {k} step{} so far",
                    if k == 1 { "" } else { "s" }
                ),
                None => "Record the filters and adjustments you apply, then play them back.".into(),
            };
            let l = f.lay_out(
                &note,
                &Style::body(13.0, kit::subtle()),
                Some(W - 2.0 * PAD),
            );
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            f.row(36.0, |f| {
                if recording.is_some() {
                    if f.button("actions/stop", "Stop and keep", Kind::Primary)
                        .clicked
                    {
                        push.push(STOP.into());
                    }
                } else if f.button("actions/record", "Record", Kind::Primary).clicked {
                    push.push(RECORD.into());
                }
                if f.button("actions/close", "Close", Kind::Secondary).clicked
                    || crate::shell::kit::esc(f)
                {
                    close = true;
                }
            });
            for (i, (name, steps)) in names.iter().enumerate() {
                let l = f.lay_out(
                    &format!(
                        "{name} · {steps} step{}",
                        if *steps == 1 { "" } else { "s" }
                    ),
                    &Style::body(13.0, t.ink).weight(700),
                    None,
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                f.row(34.0, |f| {
                    if f.button(&format!("actions/play-{i}"), "Play", Kind::Secondary)
                        .clicked
                    {
                        push.push(format!("{PLAY}{i}"));
                    }
                    if f.button(
                        &format!("actions/each-{i}"),
                        "On every drawing",
                        Kind::Secondary,
                    )
                    .clicked
                    {
                        push.push(format!("{PLAY_EACH}{i}"));
                    }
                    if f.button(&format!("actions/delete-{i}"), "Delete", Kind::Ghost)
                        .clicked
                    {
                        push.push(format!("{DELETE}{i}"));
                    }
                });
            }
        });
    });
    s.actions.extend(push.into_iter().map(Action::Other));
    if close {
        s.actions_ui = false;
    }
}
