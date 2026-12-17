//! The break reminder (S15-T18): after Settings' minutes of drawing, a small card in the
//! canvas's corner, shown when the pen lifts and never in the way of a stroke: rest your
//! hand and your eyes. Taking a break starts the count again (so does a pause of five
//! minutes); Remind me later puts it off ten minutes of drawing.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::kit;
use crate::state::State;

const W: f32 = 340.0;
const H: f32 = 148.0;

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    if !s.breaks.showing {
        return;
    }
    let r = Rect::new(
        area.x + 16.0,
        area.bottom() - H - 16.0,
        W.min(area.w - 32.0),
        H,
    );
    let minutes = (s.breaks.drawn / 60.0).round().max(1.0) as u32;
    let (mut rested, mut later) = (false, false);
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Break reminder", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 6.0, r.w, r.h, alpha(t.ink, 0.12))
                .radius(18.0)
                .shadow(14.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(18.0)
                .border(1.0, t.line),
        );
        let x = r.x + 16.0;
        let iw = r.w - 32.0;
        kit::put_line(
            f,
            &format!("{minutes} minutes of drawing"),
            x,
            r.y + 14.0,
            15.0,
            t.ink,
            800,
            Some(iw),
        );
        let l = f.lay_out(
            "Time for a short break: let go of the pen, stretch your hand and look at something far away.",
            &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(500),
            Some(iw),
        );
        f.put_text(&l, x, r.y + 40.0);
        let fy = r.bottom() - 14.0 - 34.0;
        if kit::pill(
            f,
            "break/rested",
            Rect::new(x, fy, 150.0, 34.0),
            "Taking a break",
            Kind::Primary,
            true,
        ) {
            rested = true;
        }
        if kit::pill(
            f,
            "break/later",
            Rect::new(r.right() - 16.0 - 150.0, fy, 150.0, 34.0),
            "Remind me later",
            Kind::Secondary,
            true,
        ) {
            later = true;
        }
    });
    if rested {
        s.breaks.rested();
    } else if later {
        s.breaks.snooze();
    }
}
