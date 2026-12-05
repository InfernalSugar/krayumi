//! The Align window (a layer's menu › Align and distribute…, or Align in the bar shown while
//! layers are picked together): what to line them up against (each other, the selection,
//! the canvas, the cut's camera), then a button for each way to line them up or spread
//! them out. Each press is one undo step, done at once; the window stays for the next.
//! (The engine works it out: [`crate::shell::engine::align`].)

use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use crate::shell::engine::align::{self, Against, How};
use crate::state::{Action, State};

/// The window's own state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AlignWin {
    pub open: bool,
    was: bool,
    /// 0 each other, 1 the selection, 2 the canvas, 3 the camera
    pub against: usize,
}

impl AlignWin {
    /// Opens it: against each other with layers picked together, else the canvas.
    pub fn show(&mut self, picked: bool) {
        self.open = true;
        self.was = false;
        self.against = if picked { 0 } else { 2 };
    }
}

const AGAINST: [Against; 4] = [
    Against::Each,
    Against::Selection,
    Against::Canvas,
    Against::Camera,
];

/// The buttons: their label and what they do, row by row.
pub const LINE_UP: [(&str, How); 6] = [
    ("Left", How::Left),
    ("Centre", How::Centre),
    ("Right", How::Right),
    ("Top", How::Top),
    ("Middle", How::Middle),
    ("Bottom", How::Bottom),
];
pub const SPREAD: [(&str, How); 4] = [
    ("Middles across", How::SpreadX),
    ("Middles down", How::SpreadY),
    ("Gaps across", How::GapsX),
    ("Gaps down", How::GapsY),
];

const SIZE: (f32, f32) = (560.0, 480.0);

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.align.open;
    let mut was = s.dialogs.align.was;
    let mut close = false;
    let mut pressed: Option<How> = None;
    let n = align::targets(s).len();
    let what = if n > 1 {
        format!("{n} layers picked together")
    } else {
        s.layers
            .get(s.active_layer)
            .map_or_else(String::new, |l| format!("The layer “{}”", l.name))
    };
    let note = s.project.note.clone();
    let w = &mut s.dialogs.align;
    let inner = kit::modal_content(win, SIZE);
    kit::modal(
        f,
        "dialog/align",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Align and distribute",
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let t = f.theme();
            let mut y = inner.y;
            kit::put_line(f, &what, inner.x, y, 13.0, kit::subtle(), 600, None);
            y += 26.0;
            kit::put_line(f, "Against", inner.x, y + 12.0, 13.0, t.ink, 600, None);
            kit::choices(
                f,
                "align/against",
                Rect::new(inner.x + 110.0, y, inner.w - 110.0, 44.0),
                &["Each other", "Selection", "Canvas", "Camera"],
                &mut w.against,
            );
            y += 56.0;
            // a row of pills, as wide as the window shares out
            let mut row = |f: &mut Frame, y: f32, label: &str, items: &[(&str, How)], key: &str| {
                kit::put_line(f, label, inner.x, y + 12.0, 13.0, t.ink, 600, None);
                let x0 = inner.x + 110.0;
                let per = 3usize.min(items.len()).max(2);
                let gap = 8.0;
                let bw = (inner.right() - x0 - gap * (per as f32 - 1.0)) / per as f32;
                for (k, (text, how)) in items.iter().enumerate() {
                    let (col, line) = (k % per, k / per);
                    let r = Rect::new(
                        x0 + col as f32 * (bw + gap),
                        y + line as f32 * 48.0,
                        bw,
                        40.0,
                    );
                    if kit::pill(
                        f,
                        &format!("align/{key}/{k}"),
                        r,
                        text,
                        Kind::Secondary,
                        true,
                    ) {
                        pressed = Some(*how);
                    }
                }
            };
            row(f, y, "Line up", &LINE_UP, "line");
            y += 2.0 * 48.0 + 12.0;
            row(f, y, "Spread out", &SPREAD[..2], "spread");
            y += 48.0;
            row(f, y, "", &SPREAD[2..], "gaps");
            y += 48.0 + 8.0;
            if !note.is_empty() {
                kit::put_line(
                    f,
                    &note,
                    inner.x,
                    y,
                    12.0,
                    kit::subtle(),
                    500,
                    Some(inner.w),
                );
            }
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "align/done",
                Rect::new(inner.right() - dw, inner.bottom() - 44.0, dw, 44.0),
                "Done",
                Kind::Primary,
                true,
            ) {
                close = true;
            }
        },
    );
    let w = &mut s.dialogs.align;
    if let Some(how) = pressed {
        let to = AGAINST[w.against.min(3)];
        s.actions.push(Action::Other(align::action(how, to)));
    }
    let w = &mut s.dialogs.align;
    if close {
        open = false;
        was = false;
        f.close();
    }
    w.open = open;
    w.was = was;
}
