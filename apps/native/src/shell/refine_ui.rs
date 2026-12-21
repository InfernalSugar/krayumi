//! The Refine edge window (selection menu → Refine edge…): smooth, shift, feather and
//! contrast for the selection's edge, its outline following live. Done keeps it; Cancel
//! puts the selection back. (The engine works it out:
//! [`crate::shell::engine::tools::refine_tick`].)

use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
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

/// The design's width; as tall as what it shows (#1161). (The edge shows live on the
/// canvas, so the window has no picture of its own.)
const SIZE: (f32, f32) = (520.0, 0.0);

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
    kit::modal(
        f,
        "dialog/refine",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Refine edge",
        |f| {
            let v = px(w.smooth);
            kit::labelled_slider(f, "refine/smooth", "Smooth", &v, &mut w.smooth, 0.0, 40.0);
            let v = px(w.feather);
            kit::labelled_slider(
                f,
                "refine/feather",
                "Feather",
                &v,
                &mut w.feather,
                0.0,
                80.0,
            );
            let v = px(w.shift);
            kit::labelled_slider(
                f,
                "refine/shift",
                "Shift edge",
                &v,
                &mut w.shift,
                -40.0,
                40.0,
            );
            let v = pct(w.contrast);
            kit::labelled_slider(
                f,
                "refine/contrast",
                "Contrast",
                &v,
                &mut w.contrast,
                0.0,
                1.0,
            );
            match kit::footer(
                f,
                &[
                    ("refine/cancel", "Cancel", Kind::Secondary),
                    ("refine/done", "Done", Kind::Primary),
                ],
            ) {
                Some(0) => done = Some(false),
                Some(_) => done = Some(true),
                None => {}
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
