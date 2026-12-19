//! The colorize mask's card, as the current app's: while a mask's hints, lines or flats
//! layer is picked, a small card over the canvas's right side with what it can do (paint
//! hints or stop, a background hint, the gap width, make the flats now, carry the hints
//! to the next drawing, take the mask away).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::colorize::{BACKGROUND, CARRY, CARRY_ALL, DONE, EDIT, REMOVE, UPDATE};
use crate::shell::kit;
use crate::state::{Action, ColorizeMask, State};

const W: f32 = 300.0;
const PAD: f32 = 16.0;
const H: f32 = 392.0;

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
    let win = f.window();
    let y = (card.bottom() - H - 16.0).max(win.y + 8.0);
    let rect = Rect::new(card.right() - W - 16.0, y, W, H);
    let mut actions: Vec<Action> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Colorize mask", rect);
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
        f.column_in(rect.inset(PAD), 10.0, |f| {
            f.heading("Colorize mask");
            let note = if shown {
                "Scribble colour in each part; the flats follow."
            } else {
                "The flats are made from the hints."
            };
            let l = f.lay_out(note, &Style::body(13.0, kit::subtle()), Some(W - 2.0 * PAD));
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
            if f.slider("colorize/gap", &mut g, 0.0, 32.0, W - 2.0 * PAD)
                .changed
                && g.round() != mask.gap.round()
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
    });
    s.actions.extend(actions);
}
