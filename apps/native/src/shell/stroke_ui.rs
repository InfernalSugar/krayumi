//! The Stroke window (selection menu › Stroke…): a line along the selection's edge, its
//! width, where it goes (inside, centred, outside) and what draws it (a hard line, or the
//! current brush with its pressure and tapered ends), shown live on the canvas. Done keeps
//! it; Cancel takes it back. (The engine works it out: [`crate::shell::engine::sel_stroke`].)

use brush::EdgeAt;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use super::style_ui::{ROW, slide};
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

const SIZE: (f32, f32) = (500.0, 380.0);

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
    let inner = kit::modal_content(win, SIZE);
    kit::modal(
        f,
        "dialog/stroke",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Stroke selection",
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let top = Rect::new(inner.x, inner.y, inner.w, inner.h - 56.0);
            let mut y = top.y;
            slide(
                f,
                &mut y,
                top,
                "stroke/width",
                "Width",
                &mut w.width,
                1.0,
                100.0,
                px,
            );
            let t = f.theme();
            let row = |y: f32| Rect::new(top.x + 130.0, y, top.w - 142.0, ROW);
            kit::put_line(f, "Where", top.x, y + 12.0, 13.0, t.ink, 600, None);
            kit::choices(
                f,
                "stroke/at",
                row(y),
                &["Inside", "Centre", "Outside"],
                &mut w.at,
            );
            y += ROW;
            kit::put_line(f, "Draw with", top.x, y + 12.0, 13.0, t.ink, 600, None);
            kit::choices(
                f,
                "stroke/kind",
                row(y),
                &["Hard line", "Your brush"],
                &mut w.kind,
            );
            y += ROW;
            if w.kind == 1 {
                slide(
                    f,
                    &mut y,
                    top,
                    "stroke/pressure",
                    "Pressure",
                    &mut w.pressure,
                    0.05,
                    1.0,
                    pct,
                );
                kit::put_line(f, "Taper the ends", top.x, y + 12.0, 13.0, t.ink, 600, None);
                kit::switch(f, "stroke/taper", row(y), &mut w.taper);
            }
            let row = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "stroke/done",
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
                "stroke/cancel",
                Rect::new(row.right() - dw - 8.0 - cw, row.y, cw, 44.0),
                "Cancel",
                Kind::Ghost,
                true,
            ) {
                done = Some(false);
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
