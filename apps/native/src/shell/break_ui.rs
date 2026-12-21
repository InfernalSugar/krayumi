//! The break reminder (S15-T18): after Settings' minutes of drawing, a small card in the
//! canvas's corner, shown when the pen lifts and never in the way of a stroke: rest your
//! hand and your eyes. OK (taking the break) starts the count again (so does a pause of five
//! minutes); Remind me later puts it off ten minutes of drawing.

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::kit;
use crate::state::State;

const W: f32 = 420.0;
const H: f32 = 232.0;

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
            Quad::rect(r.x, r.y + 8.0, r.w, r.h, t.shadow(0.4))
                .radius(28.0)
                .shadow(24.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(28.0)
                .border(1.0, t.line),
        );
        // the design's window (#1161): title and ×, the words, then the footer
        let x = r.x + 28.0;
        let iw = r.w - 56.0;
        let l = f.lay_out(
            "Taking a break",
            &krayumi_ui::text::Style::display(24.0, t.ink).weight(800),
            Some(iw - 44.0),
        );
        f.put_text(&l, x, r.y + 24.0 + (36.0 - l.height) / 2.0);
        if kit::close_button(f, "break/close", Rect::new(r.right() - 28.0 - 36.0, r.y + 24.0, 36.0, 36.0)) {
            later = true;
        }
        let l = f.lay_out(
            &format!(
                "You\u{2019}ve been drawing for {minutes} minutes. Let go of the pen, stretch your hand and look at something far away."
            ),
            &krayumi_ui::text::Style::body(15.0, kit::subtle()).weight(500),
            Some(iw),
        );
        f.put_text(&l, x, r.y + 76.0);
        let fy = r.bottom() - 20.0 - 44.0;
        f.put(Quad::rect(r.x, fy - 18.0, r.w, 1.0, t.line));
        let bw = (iw - 10.0) / 2.0;
        if kit::pill(
            f,
            "break/later",
            Rect::new(x, fy, bw, 44.0),
            "Remind me later",
            Kind::Secondary,
            true,
        ) {
            later = true;
        }
        if kit::pill(
            f,
            "break/rested",
            Rect::new(x + bw + 10.0, fy, bw, 44.0),
            "OK",
            Kind::Primary,
            true,
        ) {
            rested = true;
        }
    });
    if rested {
        s.breaks.rested();
    } else if later {
        s.breaks.snooze();
    }
}
