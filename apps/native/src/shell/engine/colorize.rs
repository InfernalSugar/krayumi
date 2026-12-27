//! Colorize mask (Krita's), as the current app's: rough colour hints on a layer of their
//! own over a vector layer flood each region of the lines with flat colour, on a flats
//! layer under them. The flats follow the hints and the lines live (a moment after they
//! change); a background hint (`BACKGROUND`) keeps a part clear; hints carry to the next
//! drawing of a cut so it colours with a few fixes.
//!
//! The flats are made again from the hints whenever they change, so making them isn't an
//! undo step of its own: undoing a hint stroke makes the flats again without it.

use std::time::{Duration, Instant};

use brush::colorize::{BACKGROUND_HINT, carry_hints, colorize};

use super::Engine;
use crate::state::{ColorizeMask, State, Tool};

/// Make a colorize mask for the active (line) layer.
pub const MAKE: &str = "Colorize mask";
/// Make the flats again now.
pub const UPDATE: &str = "Colorize: update";
/// Show the hints and paint them (the hints layer picked, at its working opacity).
pub const EDIT: &str = "Colorize: edit hints";
/// Hide the hints (the flats as they are).
pub const DONE: &str = "Colorize: done";
/// The brush paints background hints (parts kept clear).
pub const BACKGROUND: &str = "Colorize: background hint";
/// The hints for the vector layer's next drawing, from this one's flats.
pub const CARRY: &str = "Colorize: carry to next drawing";
/// The hints carried on from drawing to drawing to the cut's end (S9-T01: fill once,
/// colour the cut), as Carry to next drawing again and again: it ends on the last one.
pub const CARRY_ALL: &str = "Colorize: colour the whole cut";
/// Take the mask away (the hints layer goes; the flats stay as they are).
pub const REMOVE: &str = "Colorize: remove";

/// The gap width a new mask starts with (px).
pub const GAP: f32 = 6.0;
/// How long after the hints or lines change the flats are made again.
const SETTLE: Duration = Duration::from_millis(120);
/// How often the hints and lines are checked for changes.
const CHECK: Duration = Duration::from_millis(100);
/// The hints layer's opacity while it's being painted on.
const HINT_OPACITY: f32 = 0.6;

/// The live state: when each mask's layers were last checked, what they were, and a
/// change waiting to settle.
#[derive(Default)]
pub struct Colorizing {
    checked: Option<Instant>,
    /// per mask (hints layer): its hints' and lines' signatures as the flats were made
    made: std::collections::HashMap<u32, (u64, u64)>,
    /// a change seen, to make the flats again at this time
    due: Option<Instant>,
    /// a check put off (too soon after the last): one is owed
    owed: bool,
}

/// The colorize mask the active layer belongs to (its hints, lines or flats layer): the
/// hints layer's id and the mask.
pub fn mask_of_active(e: &Engine, s: &State) -> Option<(u32, ColorizeMask)> {
    let a = e.painter.active_layer();
    s.colorize
        .iter()
        .find(|(h, c)| **h == a || c.lines == a || c.flats == a)
        .map(|(h, c)| (*h, *c))
}

/// The actions here; true if it was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        MAKE => {
            make(e, s);
        }
        UPDATE => {
            if let Some((h, c)) = mask_of_active(e, s) {
                refresh(e, s, h, c);
            }
        }
        EDIT => {
            if let Some((h, _)) = mask_of_active(e, s) {
                show_hints(e, s, h, true);
                super::tools::colour::activate(e, s, h);
                s.tool = Tool::Brush;
            }
        }
        DONE => {
            if let Some((h, c)) = mask_of_active(e, s) {
                refresh(e, s, h, c);
                show_hints(e, s, h, false);
                super::tools::colour::activate(e, s, c.lines);
            }
        }
        BACKGROUND => {
            s.colour = [
                BACKGROUND_HINT[0] as f32 / 255.0,
                BACKGROUND_HINT[1] as f32 / 255.0,
                BACKGROUND_HINT[2] as f32 / 255.0,
                1.0,
            ];
            s.colour_name = "Background hint".into();
        }
        CARRY => carry(e, s),
        CARRY_ALL => {
            let mut n = 0u32;
            // (each drawing's hints from the one before's flats, to the last)
            while n < 10_000 {
                let at = s.frame;
                carry(e, s);
                if s.frame <= at {
                    break;
                }
                n += 1;
            }
            s.project.note = match n {
                0 => "There's no next drawing on the vector layer.".into(),
                1 => "Coloured 1 more drawing from these hints.".into(),
                n => format!("Coloured {n} more drawings from these hints."),
            };
        }
        REMOVE => {
            if let Some((h, c)) = mask_of_active(e, s) {
                s.colorize.remove(&h);
                e.colorizing.made.remove(&h);
                super::tools::colour::activate(e, s, h);
                super::frames::apply(e, s, &crate::state::Action::Other("Delete layer".into()));
                super::tools::colour::activate(e, s, c.lines);
            }
        }
        n if n.starts_with("Colorize: gap ") => {
            let Some(g) = n["Colorize: gap ".len()..].parse::<f32>().ok() else {
                return true;
            };
            if let Some((h, mut c)) = mask_of_active(e, s) {
                c.gap = g.clamp(0.0, ppstudio::COLORIZE_GAP_MAX);
                s.colorize.insert(h, c);
                refresh(e, s, h, c);
            }
        }
        _ => return false,
    }
    true
}

/// A colorize mask on the active layer: a "Colour hints" layer over it (picked, the
/// Brush ready) and a "Flats" layer under it. One undo step.
fn make(e: &mut Engine, s: &mut State) {
    let lines = e.painter.active_layer();
    let Some(ll) = e.painter.layers().iter().find(|l| l.id == lines) else {
        return;
    };
    if ll.props.adjust.is_some() || s.colorize.values().any(|c| c.lines == lines) {
        return;
    }
    let name = ll.props.name.clone();
    let depth = e.painter.undo_depth();
    let flats = super::tools::colour::layer_above(e, s, lines, &format!("Flats ({name})"));
    if flats == 0 {
        return;
    }
    // (under the lines)
    let at = e
        .painter
        .layers()
        .iter()
        .position(|l| l.id == lines)
        .unwrap_or(0);
    e.painter.move_layer(flats, at);
    super::frames::sync(e, s);
    let hints = super::tools::colour::layer_above(e, s, lines, &format!("Colour hints ({name})"));
    if hints == 0 {
        return;
    }
    s.stages.insert(flats, "flats".into());
    s.colorize.insert(
        hints,
        ColorizeMask {
            lines,
            flats,
            gap: GAP,
        },
    );
    show_hints(e, s, hints, true);
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    super::tools::colour::activate(e, s, hints);
    s.tool = Tool::Brush;
    s.project.note = "Scribble a little colour in each part of the drawing on Colour hints: the flats follow. Background hint keeps a part clear. Done hides the hints.".into();
}

/// Show (at the working opacity) or hide the hints layer. Not an undo step.
fn show_hints(e: &mut Engine, s: &mut State, hints: u32, on: bool) {
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == hints) {
        let mut p = l.props.clone();
        p.visible = on;
        p.opacity = HINT_OPACITY;
        e.painter.set_layer_props(hints, p, false);
    }
    super::frames::sync(e, s);
}

/// Make a mask's flats again from its hints and lines (this frame's drawings).
fn refresh(e: &mut Engine, s: &mut State, hints: u32, c: ColorizeMask) {
    let (w, h) = (e.painter.width(), e.painter.height());
    let lines = e.painter.layer_rgba(c.lines);
    let hint = e.painter.layer_rgba(hints);
    if lines.is_empty() || hint.is_empty() {
        return;
    }
    let flats = colorize(&lines, &hint, w, h, c.gap);
    if e.painter.replace_layer_rgba(c.flats, &flats, false) {
        super::frames::sync(e, s);
        // (a drawing the flats needed on a blank cel isn't a step either)
        super::frames::history::rebase(e, s);
    }
    e.colorizing.made.insert(
        hints,
        (
            e.painter.layer_signature(hints),
            e.painter.layer_signature(c.lines),
        ),
    );
}

/// Live: a moment after a mask's hints or lines change, its flats are made again.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    if s.colorize.is_empty() || e.is_stroking() {
        return false;
    }
    // (a mask whose layers aren't all there sleeps: an undo took one away, a redo brings
    // it back; saving leaves it out)
    let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
    if e.colorizing.checked.is_some_and(|t| now < t + CHECK) && e.colorizing.due.is_none() {
        e.colorizing.owed = true;
        return false;
    }
    e.colorizing.checked = Some(now);
    e.colorizing.owed = false;
    let stale: Vec<(u32, ColorizeMask)> = s
        .colorize
        .iter()
        .filter(|(h, c)| ids.contains(h) && ids.contains(&c.lines) && ids.contains(&c.flats))
        .filter(|(h, c)| {
            let sig = (
                e.painter.layer_signature(**h),
                e.painter.layer_signature(c.lines),
            );
            e.colorizing.made.get(h) != Some(&sig)
        })
        .map(|(h, c)| (*h, *c))
        .collect();
    if stale.is_empty() {
        e.colorizing.due = None;
        return false;
    }
    match e.colorizing.due {
        None => {
            e.colorizing.due = Some(now + SETTLE);
            false
        }
        Some(t) if now < t => false,
        Some(_) => {
            e.colorizing.due = None;
            for (h, c) in stale {
                refresh(e, s, h, c);
            }
            true
        }
    }
}

/// When [`tick`] next has something to do.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    if s.colorize.is_empty() {
        return None;
    }
    // (only when there's something to do: a change settling, or a check put off; the
    // app's own passes after each edit do the checking otherwise)
    e.colorizing.due.or_else(|| {
        e.colorizing.owed.then(|| {
            e.colorizing
                .checked
                .map_or_else(Instant::now, |t| t + CHECK)
        })
    })
}

/// The hints for the vector layer's next drawing (in this cut), matched region by region
/// from this drawing's flats; the frame moves there and its flats are made.
fn carry(e: &mut Engine, s: &mut State) {
    let Some((hints, c)) = mask_of_active(e, s) else {
        return;
    };
    let Some(track) = s.sheet.tracks.iter().find(|t| t.layer == c.lines).cloned() else {
        return;
    };
    let last = s.frames.saturating_sub(1);
    let Some(&next) = super::tools::colour::line_starts_after(&track, s.frame, last).first() else {
        s.project.note = "There's no next drawing on the vector layer.".into();
        return;
    };
    refresh(e, s, hints, c);
    let (w, h) = (e.painter.width(), e.painter.height());
    let lines_a = e.painter.layer_rgba(c.lines);
    let flats_a = e.painter.layer_rgba(c.flats);
    let lines_b = e.drawing_rgba(track.drawing_at(next));
    let hint_b = carry_hints(&lines_a, &flats_a, &lines_b, w, h, c.gap);
    super::frames::apply(e, s, &crate::state::Action::GoToFrame(next));
    super::frames::sync(e, s);
    super::tools::colour::activate(e, s, hints);
    // (over what hints that drawing has: the ones carried win where they're painted)
    let mut mixed = e.painter.layer_rgba(hints);
    for (o, n) in mixed
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(hint_b.as_chunks::<4>().0)
    {
        if n[3] > 0 {
            o.copy_from_slice(n);
        }
    }
    if e.painter.replace_layer_rgba(hints, &mixed, true) {
        super::frames::sync(e, s);
    }
    refresh(e, s, hints, c);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::Phase;
    use crate::state::Action;

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Draw;
        (Engine::new(320, 200), s)
    }

    /// A box with a wall down the middle on the active layer (straight RGBA put in).
    fn box_lines(e: &mut Engine) {
        let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let inside = (40..=280).contains(&x) && (40..=160).contains(&y);
                let edge = inside && (x == 40 || x == 280 || y == 40 || y == 160 || x == 160);
                if edge { [0, 0, 0, 255] } else { [0; 4] }
            })
            .collect();
        let id = e.painter.active_layer();
        assert!(e.painter.replace_layer_rgba(id, &rgba, true));
    }

    fn dot(e: &mut Engine, s: &mut State, at: (f32, f32), colour: [f32; 4]) {
        s.colour = colour;
        e.pointer(s, Phase::Down, sample(at));
        e.pointer(s, Phase::Move, sample((at.0 + 6.0, at.1)));
        e.pointer(s, Phase::Up, sample((at.0 + 6.0, at.1)));
        // (the app's next pass records the stroke as its own step)
        e.tick(s, Instant::now());
    }

    fn sample(at: (f32, f32)) -> super::super::Sample {
        super::super::Sample {
            x: at.0,
            y: at.1,
            pressure: 1.0,
            tilt: (0.0, 0.0),
            ms: 0,
        }
    }

    fn settle(e: &mut Engine, s: &mut State) {
        // (on from the last check: the test's clock runs ahead of the real one)
        let mut now = e
            .colorizing
            .checked
            .unwrap_or(Instant::now())
            .max(Instant::now());
        for _ in 0..10 {
            now += Duration::from_millis(150);
            e.tick(s, now);
        }
    }

    fn px(e: &Engine, id: u32, x: usize, y: usize) -> [u8; 4] {
        let w = e.painter.width() as usize;
        let l = e.painter.layer_rgba(id);
        let i = (y * w + x) * 4;
        [l[i], l[i + 1], l[i + 2], l[i + 3]]
    }

    #[test]
    fn hints_flat_the_lines_live_and_undo_with_them() {
        let (mut e, mut s) = engine();
        e.tick(&mut s, Instant::now());
        box_lines(&mut e);
        let lines = e.painter.active_layer();
        e.apply(&mut s, &Action::Other(MAKE.into()));
        let (hints, c) = mask_of_active(&e, &s).expect("a mask");
        assert_eq!(c.lines, lines);
        assert_eq!(e.painter.active_layer(), hints);
        assert_eq!(s.tool, Tool::Brush);
        // the card shows, hints showing
        let (ch, _, shown) = crate::shell::colorize_ui::picked(&s).expect("the card");
        assert!(ch == hints && shown);
        // the flats under the lines, the hints over them
        let order: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
        let at = |id| order.iter().position(|l| *l == id).unwrap();
        assert!(at(c.flats) < at(lines) && at(lines) < at(hints));
        // a red dot on the left, a blue one on the right: each half its colour
        dot(&mut e, &mut s, (90.0, 100.0), [0.9, 0.1, 0.1, 1.0]);
        dot(&mut e, &mut s, (220.0, 100.0), [0.1, 0.1, 0.9, 1.0]);
        settle(&mut e, &mut s);
        let left = px(&e, c.flats, 60, 60);
        let right = px(&e, c.flats, 260, 140);
        assert!(left[0] > 200 && left[2] < 60, "{left:?}");
        assert!(right[2] > 200 && right[0] < 60, "{right:?}");
        // undo the blue dot: the right half follows the red
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s);
        let right = px(&e, c.flats, 260, 140);
        assert!(right[0] > 200, "{right:?}");
        // Done hides the hints and picks the lines
        e.apply(&mut s, &Action::Other(DONE.into()));
        assert_eq!(e.painter.active_layer(), lines);
        let hl = e.painter.layers().iter().find(|l| l.id == hints).unwrap();
        assert!(!hl.props.visible);
        assert!(
            !crate::shell::colorize_ui::picked(&s).unwrap().2,
            "Edit hints offered"
        );
        // Remove: the hints layer goes, the flats stay
        e.apply(&mut s, &Action::Other(REMOVE.into()));
        assert!(s.colorize.is_empty());
        assert!(e.painter.layers().iter().all(|l| l.id != hints));
        assert!(px(&e, c.flats, 60, 60)[3] > 200);
    }

    #[test]
    fn undoing_and_redoing_the_mask_keeps_it() {
        let (mut e, mut s) = engine();
        e.tick(&mut s, Instant::now());
        box_lines(&mut e);
        e.tick(&mut s, Instant::now());
        e.apply(&mut s, &Action::Other(MAKE.into()));
        e.tick(&mut s, Instant::now());
        let (hints, c) = mask_of_active(&e, &s).unwrap();
        e.apply(&mut s, &Action::Undo);
        settle(&mut e, &mut s);
        assert!(
            e.painter.layers().iter().all(|l| l.id != hints),
            "the layers went"
        );
        assert!(s.colorize.contains_key(&hints), "the mask sleeps");
        e.apply(&mut s, &Action::Redo);
        settle(&mut e, &mut s);
        assert!(e.painter.layers().iter().any(|l| l.id == hints));
        super::super::tools::colour::activate(&mut e, &mut s, hints);
        dot(&mut e, &mut s, (90.0, 100.0), [0.9, 0.1, 0.1, 1.0]);
        settle(&mut e, &mut s);
        assert!(
            px(&e, c.flats, 60, 60)[0] > 200,
            "live again after the redo"
        );
    }

    #[test]
    fn background_hints_stay_clear_and_the_mask_is_saved() {
        let (mut e, mut s) = engine();
        e.tick(&mut s, Instant::now());
        box_lines(&mut e);
        e.apply(&mut s, &Action::Other(MAKE.into()));
        let (_, c) = mask_of_active(&e, &s).unwrap();
        dot(&mut e, &mut s, (90.0, 100.0), [0.9, 0.1, 0.1, 1.0]);
        e.apply(&mut s, &Action::Other(BACKGROUND.into()));
        assert_eq!(s.colour_name, "Background hint");
        let bg = s.colour;
        dot(&mut e, &mut s, (10.0, 10.0), bg);
        settle(&mut e, &mut s);
        assert_eq!(px(&e, c.flats, 5, 190)[3], 0, "outside: clear");
        assert!(px(&e, c.flats, 60, 60)[3] > 200);
        // the gap setting is the mask's
        e.apply(&mut s, &Action::Other("Colorize: gap 12".into()));
        assert_eq!(mask_of_active(&e, &s).unwrap().1.gap, 12.0);
    }

    /// Fill once, colour the cut (S9-T01): the hints carried on through every drawing.
    #[test]
    fn hints_colour_the_whole_cut() {
        let (mut e, mut s) = engine();
        s.frame = 0;
        e.tick(&mut s, Instant::now());
        box_lines(&mut e);
        let lines = e.painter.active_layer();
        e.apply(&mut s, &Action::Other(MAKE.into()));
        let (hints, c) = mask_of_active(&e, &s).unwrap();
        dot(&mut e, &mut s, (90.0, 100.0), [0.9, 0.1, 0.1, 1.0]);
        dot(&mut e, &mut s, (220.0, 100.0), [0.1, 0.1, 0.9, 1.0]);
        settle(&mut e, &mut s);
        // every later drawing on the vector layer the same box (two more made if it has fewer)
        super::super::tools::colour::activate(&mut e, &mut s, lines);
        let starts = |s: &State| {
            let track = s.sheet.tracks.iter().find(|t| t.layer == lines).unwrap();
            super::super::tools::colour::line_starts_after(track, 0, s.frames.saturating_sub(1))
        };
        while starts(&s).len() < 2 {
            let end = s
                .sheet
                .tracks
                .iter()
                .find(|t| t.layer == lines)
                .unwrap()
                .end();
            e.apply(&mut s, &Action::GoToFrame(end));
            e.apply(&mut s, &Action::NewDrawing);
            e.tick(&mut s, Instant::now());
        }
        let made = starts(&s);
        for &n in &made {
            e.apply(&mut s, &Action::GoToFrame(n));
            e.tick(&mut s, Instant::now());
            box_lines(&mut e);
            e.tick(&mut s, Instant::now());
        }
        e.apply(&mut s, &Action::GoToFrame(0));
        e.tick(&mut s, Instant::now());
        super::super::tools::colour::activate(&mut e, &mut s, hints);
        e.apply(&mut s, &Action::Other(CARRY_ALL.into()));
        assert_eq!(s.frame, *made.last().unwrap(), "on the last drawing");
        assert!(
            s.project.note.starts_with("Coloured") && !s.project.note.contains(" 1 more"),
            "{}",
            s.project.note
        );
        // the last drawing is coloured like the first
        let left = px(&e, c.flats, 60, 60);
        let right = px(&e, c.flats, 260, 140);
        assert!(left[0] > 200 && left[2] < 60, "{left:?}");
        assert!(right[2] > 200 && right[0] < 60, "{right:?}");
    }

    #[test]
    fn hints_carry_to_the_next_drawing() {
        let (mut e, mut s) = engine();
        s.frame = 0;
        e.tick(&mut s, Instant::now());
        box_lines(&mut e);
        let lines = e.painter.active_layer();
        e.apply(&mut s, &Action::Other(MAKE.into()));
        let (hints, c) = mask_of_active(&e, &s).unwrap();
        dot(&mut e, &mut s, (90.0, 100.0), [0.9, 0.1, 0.1, 1.0]);
        dot(&mut e, &mut s, (220.0, 100.0), [0.1, 0.1, 0.9, 1.0]);
        e.apply(&mut s, &Action::Other(BACKGROUND.into()));
        let bg = s.colour;
        dot(&mut e, &mut s, (10.0, 10.0), bg);
        settle(&mut e, &mut s);
        // the vector layer's next drawing (or a new one): the same box
        super::super::tools::colour::activate(&mut e, &mut s, lines);
        let track = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == lines)
            .unwrap()
            .clone();
        let starts =
            super::super::tools::colour::line_starts_after(&track, 0, s.frames.saturating_sub(1));
        let next = match starts.first() {
            Some(&n) => {
                e.apply(&mut s, &Action::GoToFrame(n));
                n
            }
            None => {
                e.apply(&mut s, &Action::GoToFrame(track.end()));
                e.apply(&mut s, &Action::NewDrawing);
                s.frame
            }
        };
        e.tick(&mut s, Instant::now());
        box_lines(&mut e);
        e.tick(&mut s, Instant::now());
        assert!(next > 0);
        // back to the first, carried from there
        e.apply(&mut s, &Action::GoToFrame(0));
        e.tick(&mut s, Instant::now());
        super::super::tools::colour::activate(&mut e, &mut s, hints);
        e.apply(&mut s, &Action::Other(CARRY.into()));
        assert_eq!(s.frame, next, "moved to the next drawing");
        let left = px(&e, c.flats, 60, 60);
        let right = px(&e, c.flats, 260, 140);
        assert!(left[0] > 200 && left[2] < 60, "{left:?}");
        assert!(right[2] > 200 && right[0] < 60, "{right:?}");
        assert_eq!(px(&e, c.flats, 5, 190)[3], 0, "background carried");
    }
}
