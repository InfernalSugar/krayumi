//! The colorize mask's card, as the current app's: while a mask's hints, lines or flats
//! layer is picked, a small card over the canvas's right side with what it can do (paint
//! hints or stop, a background hint, the gap width, make the flats now, carry the hints
//! to the next drawing, take the mask away).

use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::colorize::{BACKGROUND, CARRY, CARRY_ALL, DONE, EDIT, REMOVE, UPDATE};
use crate::shell::kit;
use crate::state::{Action, ColorizeMask, State};

const W: f32 = 324.0;
const NAME: &str = "window/Colorize mask";
/// The layer whose card × put away (its id and 1), until its hints are edited or another
/// layer is picked.
const AWAY: &str = "colorize/away";

/// The mask the picked layer belongs to (its hints layer and the mask), and whether its
/// hints are showing.
pub fn picked(s: &State) -> Option<(u32, ColorizeMask, bool)> {
    let a = s.sheet.tracks.get(s.active_layer)?.layer;
    let (h, c) = s
        .colorize
        .iter()
        .find(|(h, c)| **h == a || c.lines == a || c.flats == a)?;
    let shown = s
        .sheet
        .tracks
        .iter()
        .position(|t| t.layer == *h)
        .and_then(|i| s.layers.get(i))
        .is_some_and(|l| l.visible);
    Some((*h, *c, shown))
}

/// The card (none while the Adjust panel is open, or no mask's layer is picked).
pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if s.adjust.is_some() {
        return;
    }
    let Some((_, mask, shown)) = picked(s) else {
        return;
    };
    let layer = s
        .sheet
        .tracks
        .get(s.active_layer)
        .map_or(0.0, |t| t.layer as f32 + 1.0);
    let away = f.value_of(AWAY).unwrap_or(0.0);
    if away > 0.0 {
        if !shown && away == layer {
            return;
        }
        f.set_value(AWAY, 0.0);
    }
    let h = kit::card_h(f, NAME, 520.0);
    let y = kit::card_y(f, card, h, 16.0);
    let rect = Rect::new(card.right() - W - 16.0, y, W, h);
    let mut actions: Vec<Action> = Vec::new();
    // (× as Done; with the hints put away already, it puts the card away)
    let shut = kit::card(f, NAME, rect, "Colorize mask", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let note = if shown {
            "Scribble colour in each part; the flats follow."
        } else {
            "The flats are made from the hints."
        };
        let l = f.lay_out(note, &Style::body(13.0, kit::subtle()), Some(iw));
        let r = f.alloc(0.0, l.height);
        f.put_text(&l, r.x, r.y);
        let mut push = |a: &str| actions.push(Action::Other(a.into()));
        if shown {
            if f.button("colorize/done", "Done", Kind::Primary).clicked {
                push(DONE);
            }
            if f.button("colorize/background", "Background hint", Kind::Secondary)
                .clicked
            {
                push(BACKGROUND);
            }
        } else if f
            .button("colorize/edit", "Edit hints", Kind::Primary)
            .clicked
        {
            push(EDIT);
        }
        let l = f.lay_out(
            &format!("Close gaps up to {} px", mask.gap.round()),
            &Style::body(13.0, t.ink).weight(600),
            None,
        );
        let r = f.alloc(0.0, l.height);
        f.put_text(&l, r.x, r.y);
        let mut g = mask.gap;
        if f.slider("colorize/gap", &mut g, 0.0, 32.0, iw).changed && g.round() != mask.gap.round()
        {
            push(&format!("Colorize: gap {}", g.round()));
        }
        if f.button("colorize/update", "Update", Kind::Secondary)
            .clicked
        {
            push(UPDATE);
        }
        if f.button("colorize/carry", "Carry to next drawing", Kind::Secondary)
            .clicked
        {
            push(CARRY);
        }
        if f.button(
            "colorize/carry-all",
            "Colour the whole cut",
            Kind::Secondary,
        )
        .clicked
        {
            push(CARRY_ALL);
        }
        if f.button("colorize/remove", "Remove mask", Kind::Secondary)
            .clicked
        {
            push(REMOVE);
        }
    });
    if shut {
        if shown {
            actions.push(Action::Other(DONE.into()));
        } else {
            f.set_value(AWAY, layer);
        }
    }
    s.actions.extend(actions);
}
