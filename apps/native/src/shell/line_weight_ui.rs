//! The Line weight window (beside the canvas, so the lines show as they change): Outer
//! contour, Shadow side (and where the light comes from), Overlaps, Taper ends, the Weight
//! slider, Before (the lines as they were, held to compare), Apply and Cancel.

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::line_weight::{APPLY, CANCEL, LIGHTS, UPDATE};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 360.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    let Some(mut ui) = s.line_weight.clone() else {
        return;
    };
    let h = kit::card_h(f, "window/Line weight", 470.0);
    let r = Rect::new(
        card.right() - W - 16.0,
        crate::shell::kit::card_top(f, card),
        W,
        h.min(crate::shell::kit::card_room(f)),
    );
    let was = ui.clone();
    let mut act: Option<&str> = None;
    let card_closed = kit::card(f, "window/Line weight", r, "Line weight", |f| {
        let t = f.theme();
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
            14.0,
            kit::subtle(),
            500,
        );
        f.toggle_hint(
            "weight/outer",
            "Thicker outer contour",
            "",
            &mut ui.opts.outer,
        );
        f.toggle_hint(
            "weight/shadow",
            "Thicker on the shadow side",
            "",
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
        f.toggle_hint(
            "weight/overlaps",
            "Thicker where a line passes in front",
            "",
            &mut ui.opts.overlaps,
        );
        f.toggle_hint("weight/taper", "Taper the ends", "", &mut ui.opts.taper);
        let v = format!("{:.0}%", ui.opts.weight * 100.0);
        kit::labelled_slider(
            f,
            "weight/weight",
            "Weight",
            &v,
            &mut ui.opts.weight,
            0.0,
            2.0,
        );
        let label = if ui.before {
            "Showing before: click for after"
        } else {
            "Compare with before"
        };
        if f.button("weight/before", label, Kind::Ghost).clicked {
            ui.before = !ui.before;
        }
        match kit::footer(
            f,
            &[
                ("weight/cancel", "Cancel", Kind::Secondary),
                ("weight/apply", "Apply", Kind::Primary),
            ],
        ) {
            Some(0) => act = Some(CANCEL),
            Some(_) => act = Some(APPLY),
            None => {}
        }
        if kit::esc(f) {
            act = Some(CANCEL);
        }
    });
    if card_closed {
        act = Some(CANCEL);
    }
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
