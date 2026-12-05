//! Stroke a selection (S14-T03; selection menu › Stroke…): a line along the selection's
//! edge in the current colour, inside, centred on or outside it, `width` px wide: a hard
//! line, or the current brush run along the edge (at a set pressure, or tapering at the
//! ends). The window shows it live (each change takes the last one back and strokes again);
//! Done keeps it as one undo step, Cancel takes it back. (The painter does the work:
//! `Painter::stroke_selection_line` / `stroke_selection_brush`.)
//!
//! The action (for a keyboard-free run, demos and tests):
//! `Stroke selection: <width> <inside|centre|outside> <line|brush> [pressure] [taper]`.

use brush::EdgeAt;
use hokusai::BrushSetting;

use super::Engine;
use crate::state::State;

pub const ACTION: &str = "Stroke selection: ";

/// How to stroke it (the window's settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct How {
    /// px
    pub width: f32,
    pub at: EdgeAt,
    /// the current brush run along the edge (else a hard line)
    pub brush: bool,
    /// the brush's pressure, 0–1
    pub pressure: f32,
    /// the brush thins to nothing at each run's ends
    pub taper: bool,
}

impl Default for How {
    fn default() -> Self {
        How {
            width: 4.0,
            at: EdgeAt::Outside,
            brush: false,
            pressure: 1.0,
            taper: false,
        }
    }
}

impl How {
    /// The action that strokes it so.
    pub fn action(&self) -> String {
        format!(
            "{ACTION}{} {} {} {}{}",
            self.width.round(),
            self.at.word(),
            if self.brush { "brush" } else { "line" },
            (self.pressure * 100.0).round() / 100.0,
            if self.taper { " taper" } else { "" }
        )
    }

    pub fn parse(rest: &str) -> Option<How> {
        let mut w = rest.split_whitespace();
        let width: f32 = w.next()?.parse().ok()?;
        let at = EdgeAt::from_word(w.next().unwrap_or("outside"))?;
        let brush = w.next() == Some("brush");
        let mut how = How {
            width: width.clamp(1.0, 200.0),
            at,
            brush,
            ..How::default()
        };
        for x in w {
            if x == "taper" {
                how.taper = true;
            } else if let Ok(p) = x.parse::<f32>() {
                how.pressure = p.clamp(0.05, 1.0);
            }
        }
        Some(how)
    }
}

/// Strokes the selection `how` says on the active layer: one undo step. False when there's
/// nothing to stroke (no selection, a locked or hidden layer…).
pub fn stroke(e: &mut Engine, s: &State, how: &How) -> bool {
    if !how.brush {
        return e.painter.stroke_selection_line(
            how.width,
            how.at,
            super::tools::rgb(s),
            super::tools::opacity(s),
        );
    }
    let Some(mut b) = Engine::brush(s) else {
        return false;
    };
    // the width is the brush's size (its own texture and shape kept)
    b.get_mut(BrushSetting::Radius).base_value = (how.width / 2.0).max(0.5).ln();
    e.painter
        .stroke_selection_brush(&b, how.width, how.at, how.pressure, how.taper)
}

/// Carries out a `Stroke selection: …` action; false if `name` isn't one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(ACTION) else {
        return false;
    };
    let Some(how) = How::parse(rest) else {
        return true;
    };
    if s.tooling.selection.is_none() {
        s.project.note = "Select something first.".into();
    } else if stroke(e, s, &how) {
        s.sel_strokes += 1;
        s.project.unsaved = true;
    } else {
        s.project.note = "Nothing to stroke on this layer (is it locked or hidden?).".into();
    }
    true
}

/// The Stroke window, each tick: the stroke as the settings are now, in place of the last
/// one shown; Done keeps it, Cancel takes it back.
pub fn tick(e: &mut Engine, s: &mut State) {
    let w = &mut s.dialogs.stroke;
    if w.open {
        if !w.checked {
            w.checked = true;
            if s.tooling.selection.is_none() {
                w.open = false;
                s.project.note = "Select something first.".into();
                return;
            }
        }
        let now = w.how();
        if w.shown == Some(now) || e.is_stroking() {
            return;
        }
        w.shown = Some(now);
        if let Some(at) = w.live.take() {
            e.painter.take_back(at);
        }
        if stroke(e, s, &now) {
            s.dialogs.stroke.live = Some(e.painter.edits());
        }
        return;
    }
    if !std::mem::take(&mut w.checked) {
        return;
    }
    w.shown = None;
    let live = w.live.take();
    if std::mem::take(&mut w.cancelled) {
        if let Some(at) = live {
            e.painter.take_back(at);
        }
    } else if live.is_some() {
        s.sel_strokes += 1;
        s.project.unsaved = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_read_back() {
        let h = How {
            width: 6.0,
            at: EdgeAt::Inside,
            brush: true,
            pressure: 0.5,
            taper: true,
        };
        assert_eq!(
            How::parse(h.action().strip_prefix(ACTION).unwrap()),
            Some(h)
        );
        let d = How::default();
        assert_eq!(
            How::parse(d.action().strip_prefix(ACTION).unwrap()),
            Some(d)
        );
        assert_eq!(
            How::parse("4 outside line").map(|h| (h.width, h.at, h.brush)),
            Some((4.0, EdgeAt::Outside, false))
        );
        assert!(How::parse("wide").is_none());
    }
}
