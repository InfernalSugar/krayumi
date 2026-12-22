//! The Stroke window (selection menu › Stroke…): a line along the selection's edge, its
//! width, where it goes (inside, centred, outside) and what draws it (a hard line, or the
//! current brush with its pressure and tapered ends), shown live on the canvas. Done keeps
//! it; Cancel takes it back. (The engine works it out: [`crate::shell::engine::sel_stroke`].)

use brush::EdgeAt;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use crate::shell::engine::sel_stroke::How;
use crate::state::State;

/// The window's own state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeWin {
    pub open: bool,
    was: bool,
    /// px
    pub width: f32,
    /// 0 inside, 1 centre, 2 outside
    pub at: usize,
    /// 0 a hard line, 1 the brush
    pub kind: usize,
    /// 0–1
    pub pressure: f32,
    pub taper: bool,
    /// the settings last stroked
    pub shown: Option<How>,
    /// the stroke shown now: the painter's edit count just after it (to take it back)
    pub live: Option<u64>,
    /// opened (the selection checked); cleared when the engine has dealt with its closing
    pub checked: bool,
    /// closed with Cancel: the stroke goes
    pub cancelled: bool,
}

impl Default for StrokeWin {
    fn default() -> Self {
        let d = How::default();
        StrokeWin {
            open: false,
            was: false,
            width: d.width,
            at: 2,
            kind: 0,
            pressure: d.pressure,
            taper: d.taper,
            shown: None,
            live: None,
            checked: false,
            cancelled: false,
        }
    }
}

const AT: [EdgeAt; 3] = [EdgeAt::Inside, EdgeAt::Centre, EdgeAt::Outside];

impl StrokeWin {
    /// Opens it, keeping the settings used last.
    pub fn show(&mut self) {
        self.open = true;
        self.was = false;
        self.shown = None;
        self.live = None;
        self.checked = false;
        self.cancelled = false;
    }

    /// The settings, as the engine takes them.
    pub fn how(&self) -> How {
        How {
            width: self.width.max(1.0),
            at: AT[self.at.min(2)],
            brush: self.kind == 1,
            pressure: self.pressure,
            taper: self.taper,
        }
    }
}

/// The design's width; as tall as what it shows (#1161).
const SIZE: (f32, f32) = (520.0, 0.0);

fn px(v: f32) -> String {
    format!("{} px", v.round())
}

fn pct(v: f32) -> String {
    format!("{}%", (v * 100.0).round())
}

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.stroke.open;
    let mut was = s.dialogs.stroke.was;
    let mut done: Option<bool> = None;
    let w = &mut s.dialogs.stroke;
    kit::modal(
        f,
        "dialog/stroke",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Stroke selection",
        |f| {
            let label = px(w.width);
            kit::labelled_slider(f, "stroke/width", "Width", &label, &mut w.width, 1.0, 100.0);
            kit::labelled_choices(
                f,
                "stroke/at",
                "Where",
                &["Inside", "Centre", "Outside"],
                &mut w.at,
            );
            kit::labelled_choices(
                f,
                "stroke/kind",
                "Draw with",
                &["Hard line", "Your brush"],
                &mut w.kind,
            );
            if w.kind == 1 {
                let label = pct(w.pressure);
                kit::labelled_slider(
                    f,
                    "stroke/pressure",
                    "Pressure",
                    &label,
                    &mut w.pressure,
                    0.05,
                    1.0,
                );
                f.toggle_hint("stroke/taper", "Taper the ends", "", &mut w.taper);
            }
            match kit::footer(
                f,
                &[
                    ("stroke/cancel", "Cancel", Kind::Secondary),
                    ("stroke/done", "Done", Kind::Primary),
                ],
            ) {
                Some(0) => done = Some(false),
                Some(_) => done = Some(true),
                None => {}
            }
        },
    );
    let w = &mut s.dialogs.stroke;
    // (closed some other way, e.g. Escape: as Cancel)
    if !open && w.open && done.is_none() {
        w.cancelled = true;
    }
    if let Some(keep) = done {
        open = false;
        was = false;
        w.cancelled = !keep;
        f.close();
    }
    w.open = open;
    w.was = was;
}
