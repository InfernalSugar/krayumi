//! The report after changing the frame rate keeping the timing (S23-T24): the rates, how
//! many drawings had to be held a frame longer or were left out, and where.

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::frames::rate::CLOSE;
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 420.0;
/// The places listed at most (then "and N more").
const LISTED: usize = 8;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(r) = s.rate_report.clone() else {
        return;
    };
    let h = kit::card_h(f, "window/Frame rate changed", 300.0);
    let area = Rect::new(canvas.x + 16.0, kit::card_y(f, canvas, h, 16.0), W, h);
    let mut close = false;
    let x = kit::card(
        f,
        "window/Frame rate changed",
        area,
        "Frame rate changed",
        |f| {
            let t = f.theme();
            kit::text(
                f,
                &format!(
                    "{} → {} fps. Everything happens at the same second: drawings, motion keys, sound, markers and notes.",
                    r.from, r.to
                ),
                14.0,
                kit::subtle(),
                500,
            );
            let summary = match (r.doubled, r.dropped) {
                (0, 0) => "Every drawing kept its share of time.".to_string(),
                (d, 0) => format!(
                    "{d} drawing{} held a frame longer, to fill the extra frames.",
                    if d == 1 { "" } else { "s" }
                ),
                (0, x) => format!(
                    "{x} drawing{} left out: too short for a frame of their own.",
                    if x == 1 { "" } else { "s" }
                ),
                (d, x) => format!("{d} held a frame longer, {x} left out."),
            };
            kit::text(f, &summary, 15.0, t.ink, 700);
            for l in r.lines.iter().take(LISTED) {
                kit::text(f, l, 13.0, kit::subtle(), 500);
            }
            if r.lines.len() > LISTED {
                kit::text(
                    f,
                    &format!("and {} more", r.lines.len() - LISTED),
                    13.0,
                    kit::subtle(),
                    500,
                );
            }
            if kit::footer(f, &[("rate/close", "Done", Kind::Primary)]).is_some() {
                close = true;
            }
        },
    );
    close |= x;
    if f.escape_pressed() {
        close = true;
    }
    if close {
        s.actions.push(Action::Other(CLOSE.into()));
    }
}
