//! The report after changing the frame rate keeping the timing (S23-T24): the rates, how
//! many drawings had to be held a frame longer or were left out, and where.

use krayumi_gpu::Quad;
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
    let shown = r.lines.len().min(LISTED);
    let h = 190.0 + shown as f32 * 20.0 + if r.lines.len() > LISTED { 20.0 } else { 0.0 };
    let area = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, h, 16.0),
        W,
        h,
    );
    let mut close = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(area);
        f.name_rect("window/Frame rate changed", area);
        f.put(
            Quad::rect(area.x + 2.0, area.y + 8.0, area.w, area.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(area.x, area.y, area.w, area.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(area.inset(18.0), 8.0, |f| {
            f.heading("Frame rate changed");
            kit::text(
                f,
                &format!(
                    "{} → {} fps. Everything happens at the same second: drawings, motion keys, sound, markers and notes.",
                    r.from, r.to
                ),
                12.0,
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
            kit::text(f, &summary, 13.0, t.ink, 700);
            for l in r.lines.iter().take(LISTED) {
                kit::text(f, l, 12.0, kit::subtle(), 500);
            }
            if r.lines.len() > LISTED {
                kit::text(
                    f,
                    &format!("and {} more", r.lines.len() - LISTED),
                    12.0,
                    kit::subtle(),
                    500,
                );
            }
            f.row(36.0, |f| {
                if f.button("rate/close", "Done", Kind::Primary).clicked {
                    close = true;
                }
            });
        });
    });
    if f.escape_pressed() {
        close = true;
    }
    if close {
        s.actions.push(Action::Other(CLOSE.into()));
    }
}
