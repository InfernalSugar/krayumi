//! Shift & trace's card (the current app's, in its onion skin settings): over the canvas's
//! corner while it's open, it moves the onion skin's drawings before or after (only how they
//! show) to line a drawing up with them: Before / After, a pad to drag them by, turns either
//! way (Shift: further), Put back. Going to another frame puts them back.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use super::kit;
use crate::state::State;

/// The card's size.
const W: f32 = 300.0;
const H: f32 = 196.0;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    if !s.shift.open || !crate::shell::engine::frames::overlays_on(s) {
        s.shift.drag = None;
        return;
    }
    let t = f.theme();
    // (the canvas-first interface: in the room its corners leave, never over the timeline)
    let room = crate::shell::corners::clear_of(canvas);
    let card = Rect::new(
        room.x + 16.0,
        crate::shell::kit::card_y(f, room, H, 16.0),
        W,
        H,
    );
    f.overlay(|f| {
        f.block(card);
        f.name_rect("window/Shift", card);
        f.put(
            Quad::rect(card.x, card.y + 4.0, card.w, card.h, t.shadow(0.16))
                .radius(18.0)
                .shadow(14.0),
        );
        f.put(Quad::rect(card.x, card.y, card.w, card.h, t.card).radius(18.0));
        let inner = card.inset(14.0);
        let l = f.lay_out(
            "Shift & trace",
            &Style::display(16.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, inner.x, inner.y);
        // close
        let x = Rect::new(inner.right() - 28.0, inner.y - 4.0, 28.0, 28.0);
        let res = f.interact(id("shift/close"), x);
        if res.hovered {
            f.put(Quad::rect(x.x, x.y, x.w, x.h, t.line).radius(14.0));
        }
        f.icon("M6 6l12 12M18 6 6 18", x.x + 6.0, x.y + 6.0, 16.0, t.ink);
        if res.clicked {
            s.shift.open = false;
        }
        // which side moves
        let mut side = s.shift.after_side as usize;
        let row = Rect::new(inner.x, inner.y + 30.0, inner.w, 36.0);
        f.row_in(row, 0.0, |f| {
            if f.tabs("shift/side", &["Before", "After"], &mut side)
                .changed
            {
                s.shift.after_side = side == 1;
            }
        });
        // the pad: a drag moves them (twice as far as the pointer, as the current app's)
        let pad = Rect::new(
            inner.x,
            row.bottom() + 10.0,
            150.0,
            inner.bottom() - row.bottom() - 10.0,
        );
        let pres = f.interact(id("shift/pad"), pad);
        f.put(
            Quad::rect(
                pad.x,
                pad.y,
                pad.w,
                pad.h,
                if pres.held {
                    alpha(t.coral, 0.16)
                } else {
                    kit::well()
                },
            )
            .radius(12.0),
        );
        let p = f.pointer();
        if pres.held && p.down {
            if let Some((lx, ly)) = s.shift.drag {
                let sd = s.shift.side();
                sd[0] += ((p.x - lx) * 2.0).round();
                sd[1] += ((p.y - ly) * 2.0).round();
            }
            s.shift.drag = Some((p.x, p.y));
        } else {
            s.shift.drag = None;
        }
        let sd = *s.shift.side();
        let text = format!("{}, {} px · {}°", sd[0], sd[1], sd[2]);
        let l = f.lay_out(
            &text,
            &Style::body(13.0, t.ink).weight(700),
            Some(pad.w - 12.0),
        );
        f.put_text(
            &l,
            pad.x + (pad.w - l.width) / 2.0,
            pad.y + (pad.h - l.height) / 2.0 - 8.0,
        );
        let hint = f.lay_out("Drag to move them", &Style::body(11.0, kit::subtle()), None);
        f.put_text(
            &hint,
            pad.x + (pad.w - hint.width) / 2.0,
            pad.bottom() - hint.height - 8.0,
        );
        // turn, and put back
        let shift_held = f.keys().iter().any(|k| k.shift);
        let bx = pad.right() + 10.0;
        let bw = inner.right() - bx;
        let half = (bw - 6.0) / 2.0;
        if kit::pill(
            f,
            "shift/left",
            Rect::new(bx, pad.y, half, 36.0),
            "↺",
            Kind::Secondary,
            true,
        ) {
            s.shift.nudge(0.0, 0.0, -1.0, shift_held);
        }
        if kit::pill(
            f,
            "shift/right",
            Rect::new(bx + half + 6.0, pad.y, half, 36.0),
            "↻",
            Kind::Secondary,
            true,
        ) {
            s.shift.nudge(0.0, 0.0, 1.0, shift_held);
        }
        if kit::pill(
            f,
            "shift/back",
            Rect::new(bx, pad.y + 42.0, bw, 36.0),
            "Put back",
            Kind::Ghost,
            s.shift.on(),
        ) {
            s.shift.put_back();
        }
    });
}
