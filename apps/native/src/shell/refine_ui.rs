//! The Refine edge window (selection menu → Refine edge…): smooth, shift, feather and
//! contrast for the selection's edge, its outline following live. Done keeps it; Cancel
//! puts the selection back. (The engine works it out:
//! [`crate::shell::engine::tools::refine_tick`].)

use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use super::style_ui::{ROW, slide};
use crate::state::State;

/// The window's own state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RefineWin {
    pub open: bool,
    was: bool,
    /// px
    pub smooth: f32,
    /// px, out (or in, negative)
    pub shift: f32,
    /// px
    pub feather: f32,
    /// 0–1
    pub contrast: f32,
    /// the selection as it was when the window opened (a byte a pixel)
    pub original: Option<Vec<u8>>,
    /// the settings last worked out
    pub shown: Option<[f32; 4]>,
    /// closed with Cancel: the selection goes back
    pub cancelled: bool,
}

impl RefineWin {
    pub fn show(&mut self) {
        *self = RefineWin {
            open: true,
            ..Default::default()
        };
    }

    /// The settings, in the engine's order.
    pub fn settings(&self) -> [f32; 4] {
        [self.smooth, self.shift, self.feather, self.contrast]
    }
}

const SIZE: (f32, f32) = (480.0, 360.0);

fn px(v: f32) -> String {
    format!("{} px", v.round())
}

fn pct(v: f32) -> String {
    format!("{}%", (v * 100.0).round())
}

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.refine.open;
    let mut was = s.dialogs.refine.was;
    let mut done: Option<bool> = None;
    let w = &mut s.dialogs.refine;
    let inner = kit::modal_content(win, SIZE);
    kit::modal(
        f,
        "dialog/refine",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Refine edge",
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let top = Rect::new(inner.x, inner.y, inner.w, inner.h - 56.0);
            let mut y = top.y;
            slide(
                f,
                &mut y,
                top,
                "refine/smooth",
                "Smooth",
                &mut w.smooth,
                0.0,
                40.0,
                px,
            );
            slide(
                f,
                &mut y,
                top,
                "refine/shift",
                "Shift edge",
                &mut w.shift,
                -40.0,
                40.0,
                px,
            );
            slide(
                f,
                &mut y,
                top,
                "refine/feather",
                "Feather",
                &mut w.feather,
                0.0,
                80.0,
                px,
            );
            slide(
                f,
                &mut y,
                top,
                "refine/contrast",
                "Contrast",
                &mut w.contrast,
                0.0,
                1.0,
                pct,
            );
            let _ = (y, ROW);
            let row = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "refine/done",
                Rect::new(row.right() - dw, row.y, dw, 44.0),
                "Done",
                Kind::Primary,
                true,
            ) {
                done = Some(true);
            }
            let cw = kit::pill_width(f, "Cancel");
            if kit::pill(
                f,
                "refine/cancel",
                Rect::new(row.right() - dw - 8.0 - cw, row.y, cw, 44.0),
                "Cancel",
                Kind::Ghost,
                true,
            ) {
                done = Some(false);
            }
        },
    );
    let w = &mut s.dialogs.refine;
    if let Some(keep) = done {
        open = false;
        was = false;
        w.cancelled = !keep;
        f.close();
    }
    w.open = open;
    w.was = was;
}
