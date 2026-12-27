//! Pen calibration (#1131): on a pen display the tip and where the app thinks it is can sit
//! a few pixels apart (parallax, or a driver's mapping a little off). Five targets over the
//! window, one at a time: a tap on each with the pen, and the average of where the taps
//! landed against the targets is the offset every pen reading is moved by from then on
//! (Settings › Pen and canvas keeps it; Reset puts it back to none).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Rect};

use crate::state::State;

/// What practice sees when the pen's been calibrated (`act:` it).
pub const CALIBRATED: &str = "pen-calibrated";

/// The targets, as shares of the window (across, down): the corners' insides, the middle.
pub const TARGETS: [(f32, f32); 5] = [
    (0.15, 0.15),
    (0.85, 0.15),
    (0.5, 0.5),
    (0.15, 0.85),
    (0.85, 0.85),
];

/// A calibration under way: where each tap landed against its target (window px, the old
/// offset taken off).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Calibration {
    pub misses: Vec<(f32, f32)>,
}

/// Target `k` in `win`.
pub fn target(win: Rect, k: usize) -> (f32, f32) {
    let (u, v) = TARGETS[k.min(TARGETS.len() - 1)];
    (win.x + win.w * u, win.y + win.h * v)
}

/// The offset the taps say (added to every pen reading): the targets less where the taps
/// landed, averaged; a tap far off (over 80 px: a slip) left out.
pub fn offset_of(misses: &[(f32, f32)]) -> Option<(f32, f32)> {
    let kept: Vec<_> = misses.iter().filter(|m| m.0.hypot(m.1) <= 80.0).collect();
    (!kept.is_empty()).then(|| {
        let n = kept.len() as f32;
        (
            -kept.iter().map(|m| m.0).sum::<f32>() / n,
            -kept.iter().map(|m| m.1).sum::<f32>() / n,
        )
    })
}

/// A pen tap at (x, y) (window px, as the pen gave it, before any offset) while
/// calibrating: kept against its target; with the last, the offset is kept in Settings.
/// True when it was the calibration's (the canvas never sees it).
pub fn tap(s: &mut State, win: Rect, x: f32, y: f32) -> bool {
    let Some(c) = s.pen_calibrate.as_mut() else {
        return false;
    };
    let (tx, ty) = target(win, c.misses.len());
    c.misses.push((x - tx, y - ty));
    if c.misses.len() >= TARGETS.len() {
        let misses = std::mem::take(&mut c.misses);
        s.pen_calibrate = None;
        match offset_of(&misses) {
            Some(o) => {
                s.settings.pen_offset = [o.0, o.1];
                crate::shell::tour::did(s, format!("act:{CALIBRATED}"));
                s.project.note = format!(
                    "The pen is calibrated: its readings move {:.0}, {:.0} px.",
                    o.0, o.1
                );
            }
            None => s.project.note = "The taps were too far off the targets: try again.".into(),
        }
    }
    true
}

/// The calibration's screen over the whole window: the target to tap, what to do, Cancel.
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(c) = &s.pen_calibrate else {
        return;
    };
    let k = c.misses.len();
    let t = f.theme();
    let mut cancel = false;
    f.overlay(|f| {
        f.block(win);
        f.put(Quad::rect(
            win.x,
            win.y,
            win.w,
            win.h,
            krayumi_ui::theme::alpha(t.paper, 0.96),
        ));
        let (tx, ty) = target(win, k);
        // the target: a ring and a cross, its middle the place to tap
        for r in [18.0f32, 4.0] {
            f.put(
                Quad::rect(tx - r, ty - r, 2.0 * r, 2.0 * r, [0.0; 4])
                    .radius(r)
                    .border(2.0, t.coral),
            );
        }
        f.put(Quad::rect(tx - 28.0, ty - 1.0, 56.0, 2.0, t.ink));
        f.put(Quad::rect(tx - 1.0, ty - 28.0, 2.0, 56.0, t.ink));
        let words = format!(
            "Calibrate the pen: tap the middle of each target with the pen tip ({} of {}).",
            k + 1,
            TARGETS.len()
        );
        let l = f.lay_out(
            &words,
            &Style::body(16.0, t.ink).weight(700),
            Some(win.w - 80.0),
        );
        let ly = if ty < win.y + win.h / 2.0 {
            ty + 60.0
        } else {
            ty - 60.0 - l.height
        };
        f.put_text(&l, win.x + (win.w - l.width) / 2.0, ly);
        let bw = crate::shell::kit::pill_width(f, "Cancel");
        if crate::shell::kit::pill(
            f,
            "pen-calibrate/cancel",
            Rect::new(win.right() - bw - 24.0, win.y + 24.0, bw, 40.0),
            "Cancel",
            krayumi_ui::ui::Kind::Ghost,
            true,
        ) {
            cancel = true;
        }
    });
    if cancel || f.take_key("Escape", false) {
        s.pen_calibrate = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Taps that land 6 px right and 4 px down of every target: the pen moves 6 left and 4
    /// up from then on; a slip far off is left out.
    #[test]
    fn the_offset_is_the_taps_average_miss_less_slips() {
        let mut misses = vec![(6.0, 4.0); 4];
        misses.push((200.0, -150.0));
        assert_eq!(offset_of(&misses), Some((-6.0, -4.0)));
        assert_eq!(offset_of(&[(300.0, 0.0)]), None, "all slips: no offset");
    }

    /// The five taps of a calibration keep the offset in Settings and end it.
    #[test]
    fn five_taps_calibrate_the_pen() {
        let mut s = State::demo();
        let win = Rect::new(0.0, 0.0, 1000.0, 800.0);
        s.pen_calibrate = Some(Calibration::default());
        for k in 0..TARGETS.len() {
            let (tx, ty) = target(win, k);
            assert!(tap(&mut s, win, tx + 5.0, ty - 3.0));
        }
        assert!(s.pen_calibrate.is_none(), "done");
        assert_eq!(s.settings.pen_offset, [-5.0, 3.0]);
        assert!(!tap(&mut s, win, 1.0, 1.0), "not calibrating: the canvas's");
    }
}
