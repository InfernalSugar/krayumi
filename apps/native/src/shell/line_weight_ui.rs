//! The Line weight window (beside the canvas, so the lines show as they change): Outer
//! contour, Shadow side (and where the light comes from), Overlaps, Taper ends, the Weight
//! slider, Before (the lines as they were, held to compare), Apply and Cancel.

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::line_weight::{APPLY, CANCEL, LIGHTS, UPDATE};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 360.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    let Some(mut ui) = s.line_weight.clone() else {
        return;
    };
    let h: f32 = if ui.error.is_empty() { 470.0 } else { 220.0 };
    let r = Rect::new(
        card.right() - W - 16.0,
        crate::shell::kit::card_top(f, card),
        W,
        h.min(crate::shell::kit::card_room(f)),
    );
    let was = ui.clone();
    let mut act: Option<&str> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Line weight", r);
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
        f.column_in(r.inset(18.0), 10.0, |f| {
            f.heading("Line weight");
            if !ui.error.is_empty() {
                kit::text(f, &ui.error, 13.0, t.coral, 600);
                if f.button("weight/close", "Close", Kind::Secondary).clicked
                    || crate::shell::kit::esc(f)
                {
                    act = Some(CANCEL);
                }
                return;
            }
            kit::text(
                f,
                &format!(
                    "{} line{} on “{}”. Only widths change: every line stays a line.",
                    ui.lines,
                    if ui.lines == 1 { "" } else { "s" },
                    ui.layer
                ),
                12.0,
                kit::subtle(),
                500,
            );
            f.toggle("weight/outer", "Thicker outer contour", &mut ui.opts.outer);
            f.toggle(
                "weight/shadow",
                "Thicker on the shadow side",
                &mut ui.opts.shadow,
            );
            if ui.opts.shadow {
                let (name, _) = LIGHTS[ui.opts.light % LIGHTS.len()];
                if f.button(
                    "weight/light",
                    &format!("Light from the {name} ›"),
                    Kind::Secondary,
                )
                .clicked
                {
                    ui.opts.light = (ui.opts.light + 1) % LIGHTS.len();
                }
            }
            f.toggle(
                "weight/overlaps",
                "Thicker where a line passes in front",
                &mut ui.opts.overlaps,
            );
            f.toggle("weight/taper", "Taper the ends", &mut ui.opts.taper);
            kit::text(
                f,
                &format!("Weight: {:.0}%", ui.opts.weight * 100.0),
                13.0,
                t.ink,
                600,
            );
            f.slider("weight/weight", &mut ui.opts.weight, 0.0, 2.0, W - 36.0);
            let label = if ui.before {
                "Showing before: click for after"
            } else {
                "Compare with before"
            };
            if f.button("weight/before", label, Kind::Ghost).clicked {
                ui.before = !ui.before;
            }
            f.row(36.0, |f| {
                if f.button("weight/apply", "Apply", Kind::Primary).clicked {
                    act = Some(APPLY);
                }
                if f.button("weight/cancel", "Cancel", Kind::Secondary).clicked
                    || crate::shell::kit::esc(f)
                {
                    act = Some(CANCEL);
                }
            });
        });
    });
    let changed = ui.opts != was.opts || ui.before != was.before;
    if s.line_weight.is_some() {
        s.line_weight = Some(ui);
    }
    if changed && act.is_none() {
        s.actions.push(Action::Other(UPDATE.into()));
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}
