//! The Living lines card (Boil…): how far the lines wobble, how often they change, how many
//! tracings take turns, over this drawing or the whole layer, and only while it moves.

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::boil::{CLOSE, LEAST, MOST};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 480.0;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut ui) = s.boil else {
        return;
    };
    let h = kit::card_h(f, "window/Living lines", 520.0);
    let r = Rect::new(canvas.x + 16.0, kit::card_y(f, canvas, h, 16.0), W, h);
    let mut acts: Vec<String> = Vec::new();
    let closed = kit::card(f, "window/Living lines", r, "Living lines", |f| {
        kit::text(
            f,
            "The lines wobble as if traced again by hand, so a held drawing feels alive.",
            13.0,
            kit::subtle(),
            500,
        );
        let mut over = usize::from(ui.layer);
        if kit::labelled_choices(
            f,
            "boil/over",
            "Boil",
            &["This drawing", "The whole layer"],
            &mut over,
        ) {
            ui.layer = over == 1;
        }
        let px = format!("{:.1} px", ui.amount);
        kit::labelled_slider(
            f,
            "boil/amount",
            "Strength",
            &px,
            &mut ui.amount,
            LEAST,
            MOST,
        );
        let mut speed = (ui.every.clamp(1, 4) - 1) as usize;
        if kit::labelled_choices(
            f,
            "boil/every",
            "Changes every",
            &["1 frame", "2", "3", "4"],
            &mut speed,
        ) {
            ui.every = speed as u32 + 1;
        }
        let mut n = (ui.tracings.clamp(2, 5) - 2) as usize;
        if kit::labelled_choices(
            f,
            "boil/tracings",
            "Tracings that take turns",
            &["2", "3", "4", "5"],
            &mut n,
        ) {
            ui.tracings = n as u32 + 2;
        }
        f.toggle_hint(
            "boil/moving",
            "Only while it moves",
            "Still frames keep the drawing as it is.",
            &mut ui.moving,
        );
        match kit::footer(
            f,
            &[
                ("boil/close", "Cancel", Kind::Secondary),
                ("boil/apply", "Boil it", Kind::Primary),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(_) => acts.push(ui.action()),
            None => {}
        }
    });
    if closed || f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    s.boil = Some(ui);
    s.actions.extend(acts.into_iter().map(Action::Other));
}
