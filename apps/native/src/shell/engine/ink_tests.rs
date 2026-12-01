//! Snap to ink, Shift+click lines and Close and fill where they meet the rest: editable
//! strokes and line layers, symmetry, the grid, undo, a full history, a new document.

use std::time::Instant;

use super::tools::lines_tool;
use super::*;
use super::{Phase, Sample};
use crate::state::{State, Tool};

/// A sheet's engine (drawings, so strokes can be kept editable), the Brush picked.
fn sheet() -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    s.workspace = crate::state::Workspace::Draw;
    let mut e = Engine::new(400, 300);
    e.tick(&mut s, Instant::now());
    s.tool = Tool::Brush;
    s.view.zoom = 1.0;
    s.settings.editable_strokes = 0;
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    (e, s)
}

/// The same with a line layer made and active.
fn line_layer() -> (Engine, State, u32) {
    let (mut e, mut s) = sheet();
    e.apply(&mut s, &Action::NewLayer);
    let line = e.painter.active_layer();
    assert!(e.painter.set_lines_silent(line, true));
    e.tick(&mut s, Instant::now());
    (e, s, line)
}

fn at(e: &mut Engine, s: &mut State, phase: Phase, (x, y): (f32, f32), ms: u32) {
    let p = Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(s, phase, p);
}

/// A stroke through `pts` (pressed at the first, lifted at the last), then a loop's tick.
fn stroke(e: &mut Engine, s: &mut State, pts: &[(f32, f32)]) {
    at(e, s, Phase::Down, pts[0], 0);
    for (i, &p) in pts.iter().enumerate().skip(1) {
        at(e, s, Phase::Move, p, i as u32 * 8);
    }
    at(e, s, Phase::Up, *pts.last().unwrap(), pts.len() as u32 * 8);
    e.tick(s, Instant::now());
    e.painter.flush();
}

/// Points from `a` to `b` every 2 px.
fn run(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    let n = ((b.0 - a.0).hypot(b.1 - a.1) / 2.0).ceil().max(1.0) as usize;
    (0..=n)
        .map(|i| {
            let f = i as f32 / n as f32;
            (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
        })
        .collect()
}

fn ring(c: (f32, f32), r: f32) -> Vec<(f32, f32)> {
    (0..=60)
        .map(|i| {
            let a = i as f32 / 60.0 * std::f32::consts::TAU;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// A layer's coverage at a pixel (as it shows: no stroke under way).
fn alpha(e: &Engine, layer: u32, x: i32, y: i32) -> u8 {
    e.painter.alpha_before_stroke(layer, x, y, x + 1, y + 1)[0]
}

fn steps(e: &Engine) -> usize {
    e.painter.history_steps().0.len()
}

/// A stroke's last point (x, y).
fn end_of(st: &krayumi_together::lines::LineStroke) -> (f32, f32) {
    let n = st.pts.len() / 6;
    (st.pts[(n - 1) * 6], st.pts[(n - 1) * 6 + 1])
}

#[test]
fn close_and_fill_fills_the_symmetry_copies_too() {
    let (mut e, mut s) = sheet();
    let l = e.painter.active_layer();
    s.settings.close_fill = true;
    s.tooling.guides.symmetry.mode = "vertical".into();
    s.tooling.guides.symmetry.c = [200.0, 150.0];
    let before = steps(&e);
    stroke(&mut e, &mut s, &ring((100.0, 120.0), 40.0));
    assert!(alpha(&e, l, 100, 120) > 200, "filled inside");
    assert!(
        alpha(&e, l, 300, 120) > 200,
        "the mirrored copy filled inside"
    );
    assert_eq!(alpha(&e, l, 200, 120), 0, "not between them");
    assert_eq!(steps(&e), before + 1, "one step");
    assert!(e.apply(&mut s, &Action::Undo));
    e.painter.flush();
    assert_eq!(alpha(&e, l, 100, 120), 0);
    assert_eq!(alpha(&e, l, 300, 120), 0, "undo takes the copy's fill too");
    assert_eq!(alpha(&e, l, 300, 160), 0, "and its outline");
}

#[test]
fn close_and_fill_with_strokes_kept_editable() {
    let (mut e, mut s) = sheet();
    let l = e.painter.active_layer();
    s.settings.editable_strokes = 200;
    s.settings.close_fill = true;
    let before = steps(&e);
    stroke(&mut e, &mut s, &ring((150.0, 150.0), 50.0));
    assert!(alpha(&e, l, 150, 150) > 200, "filled inside");
    assert!(alpha(&e, l, 200, 150) > 100, "the outline");
    assert_eq!(steps(&e), before + 1, "the stroke and its fill: one step");
    assert!(e.apply(&mut s, &Action::Undo));
    e.painter.flush();
    assert_eq!(alpha(&e, l, 150, 150), 0, "undo takes both");
    assert_eq!(alpha(&e, l, 200, 150), 0);
    assert!(e.apply(&mut s, &Action::Redo));
    e.painter.flush();
    assert!(alpha(&e, l, 150, 150) > 200, "redo brings both back");
    assert!(alpha(&e, l, 200, 150) > 100);
}

#[test]
fn close_and_fill_on_a_line_layer() {
    let (mut e, mut s, line) = line_layer();
    s.settings.close_fill = true;
    let before = steps(&e);
    stroke(&mut e, &mut s, &ring((150.0, 150.0), 50.0));
    assert!(alpha(&e, line, 150, 150) > 200, "filled inside");
    assert!(alpha(&e, line, 200, 150) > 100, "the outline");
    assert_eq!(steps(&e), before + 1, "one step");
    assert!(e.apply(&mut s, &Action::Undo));
    e.painter.flush();
    assert_eq!(alpha(&e, line, 150, 150), 0, "undo takes both");
    assert_eq!(alpha(&e, line, 200, 150), 0);
    let is_line = e
        .painter
        .layers()
        .iter()
        .any(|x| x.id == line && x.props.lines);
    assert!(is_line, "after undo it's a line layer again");
}

#[test]
fn snap_to_ink_on_a_line_layer_keeps_one_stroke_ending_on_the_ink() {
    let (mut e, mut s, line) = line_layer();
    // a line down at x = 200
    stroke(&mut e, &mut s, &run((200.0, 20.0), (200.0, 280.0)));
    assert_eq!(lines_tool::strokes_of(&mut e, line).len(), 1);
    s.settings.ink_snap = true;
    let before = steps(&e);
    // one stopping 7 px short of it, and one running 6 px past it
    stroke(&mut e, &mut s, &run((60.0, 120.0), (193.0, 120.0)));
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(
        list.len(),
        2,
        "the stroke drawn again is kept once: {}",
        list.len()
    );
    let (x, y) = end_of(&list[1]);
    assert!(
        (196.0..=200.0).contains(&x) && (y - 120.0).abs() < 1.5,
        "ends on the line: ({x}, {y})"
    );
    assert!(
        (list[1].pts[0] - 60.0).abs() < 0.5,
        "starts where it was drawn"
    );
    assert!(alpha(&e, line, 195, 120) > 100, "it meets the line");
    assert_eq!(steps(&e), before + 1, "one step");
    stroke(&mut e, &mut s, &run((60.0, 200.0), (206.0, 200.0)));
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 3);
    let (x, _) = end_of(&list[2]);
    // (the line is about 6 px wide: its far side's last inked pixel at most)
    assert!(x <= 203.0, "no overshoot past the line: {x}");
    assert_eq!(alpha(&e, line, 212, 200), 0, "nothing past it");
    // undo: the snapped stroke goes, the line stays
    assert!(e.apply(&mut s, &Action::Undo));
    assert!(e.apply(&mut s, &Action::Undo));
    e.painter.flush();
    assert_eq!(lines_tool::strokes_of(&mut e, line).len(), 1);
    assert_eq!(
        alpha(&e, line, 195, 120),
        0,
        "undo takes the snapped stroke"
    );
    assert_eq!(alpha(&e, line, 150, 120), 0);
    assert!(alpha(&e, line, 200, 120) > 100, "the line stays");
}

#[test]
fn snap_to_ink_joins_a_line_s_end_first() {
    let (mut e, mut s, line) = line_layer();
    stroke(&mut e, &mut s, &run((200.0, 100.0), (200.0, 250.0)));
    let first = lines_tool::strokes_of(&mut e, line)[0].clone();
    let top = (first.pts[0], first.pts[1]);
    s.settings.ink_snap = true;
    // ending 6 px right and 4 down of the line's top end: onto the end itself
    stroke(&mut e, &mut s, &run((60.0, 104.0), (206.0, 104.0)));
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(end_of(&list[1]), top, "on the line's end");
    // and one starting near its other end starts there
    let bottom = end_of(&first);
    stroke(&mut e, &mut s, &run((205.0, 254.0), (340.0, 254.0)));
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(
        (list[2].pts[0], list[2].pts[1]),
        bottom,
        "from the line's end"
    );
}

/// The line ends are kept between strokes; with the history full (its length the same
/// after each new step) a new line's ends still count.
#[test]
fn snap_to_ink_sees_new_line_ends_with_the_history_full() {
    let (mut e, mut s, line) = line_layer();
    s.settings.undo_steps = 10;
    e.tick(&mut s, Instant::now());
    for i in 0..12 {
        let y = 20.0 + i as f32 * 8.0;
        stroke(&mut e, &mut s, &run((20.0, y), (80.0, y)));
    }
    assert_eq!(steps(&e), 10, "the history is full");
    s.settings.ink_snap = true;
    // the ends worked out once (nothing near here)
    e.ink_hover(&mut s, Some((300.0, 250.0)));
    assert_eq!(s.tooling.ink_mark, None);
    s.settings.ink_snap = false;
    stroke(&mut e, &mut s, &run((300.3, 150.0), (300.3, 250.3)));
    s.settings.ink_snap = true;
    let end = end_of(lines_tool::strokes_of(&mut e, line).last().unwrap());
    e.ink_hover(&mut s, Some((305.0, 252.0)));
    assert_eq!(s.tooling.ink_mark, Some(end), "the new line's end");
}

#[test]
fn shift_click_on_the_grid_ends_on_a_crossing() {
    let (mut e, mut s) = sheet();
    let l = e.painter.active_layer();
    stroke(&mut e, &mut s, &run((40.0, 50.0), (100.0, 50.0)));
    let from = e.last_end.expect("the stroke's end");
    s.tooling.guides.grid.on = true;
    s.tooling.guides.grid.kind = "square".into();
    s.tooling.guides.grid.size = 50.0;
    s.tooling.shift = true;
    e.ink_hover(&mut s, Some((290.0, 244.0)));
    let l4 = s.tooling.line_hover.expect("the line shown");
    assert_eq!(
        l4,
        [from.x, from.y, 300.0, 250.0],
        "from the last end to the crossing"
    );
    let before = steps(&e);
    stroke(&mut e, &mut s, &[(290.0, 244.0)]);
    s.tooling.shift = false;
    for f in [0.25, 0.5, 0.75] {
        let (x, y) = (from.x + (300.0 - from.x) * f, from.y + (250.0 - from.y) * f);
        assert!(alpha(&e, l, x as i32, y as i32) > 100, "on the line at {f}");
    }
    assert!(alpha(&e, l, 300, 250) > 100, "to the crossing");
    assert_eq!(steps(&e), before + 1, "one step");
    let end = e.last_end.unwrap();
    assert!(
        (end.x - 300.0).abs() < 4.0 && (end.y - 250.0).abs() < 4.0,
        "the next one goes on from there: {end:?}"
    );
}

#[test]
fn shift_click_on_a_line_layer_is_one_stroke_from_the_last_end() {
    let (mut e, mut s, line) = line_layer();
    stroke(&mut e, &mut s, &run((40.0, 50.0), (100.0, 50.0)));
    let from = e.last_end.unwrap();
    s.tooling.shift = true;
    stroke(&mut e, &mut s, &[(300.0, 250.0)]);
    s.tooling.shift = false;
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 2);
    assert_eq!(
        (list[1].pts[0], list[1].pts[1]),
        (from.x, from.y),
        "from the last end"
    );
    assert!(alpha(&e, line, 200, 150) > 100, "the line painted");
}

#[test]
fn a_new_document_or_a_resize_forgets_the_last_end() {
    let (mut e, mut s) = sheet();
    stroke(&mut e, &mut s, &run((40.0, 50.0), (100.0, 50.0)));
    assert!(e.last_end.is_some());
    let p = canvas_size::plan_resize((400, 300), (500, 300), false, (0.0, 0.0));
    canvas_size::apply(&mut e, &mut s, &p).expect("resized");
    assert_eq!(e.last_end, None, "resized: no line from where it was");
    stroke(&mut e, &mut s, &run((40.0, 50.0), (100.0, 50.0)));
    assert!(e.last_end.is_some());
    let painter = brush::Painter::new(400, 300);
    files::replace(&mut e, &mut s, painter);
    assert_eq!(e.last_end, None, "another document: none");
}

/// Zoomed far out the reach is hundreds of pixels: working out the mark stays quick (it's
/// done in the window's loop, on the pen's way).
#[test]
fn the_ink_mark_is_quick_zoomed_out() {
    let (_, mut s) = sheet();
    let mut e = Engine::new(3000, 2000);
    e.tick(&mut s, Instant::now());
    stroke(&mut e, &mut s, &run((100.0, 1000.0), (2900.0, 1000.0)));
    s.settings.ink_snap = true;
    s.view.zoom = crate::shell::view::ZOOM_MIN;
    let t = Instant::now();
    for i in 0..10 {
        e.ink_hover(&mut s, Some((1500.0 + i as f32, 1300.0)));
    }
    let ms = t.elapsed().as_secs_f64() * 1e3 / 10.0;
    eprintln!(
        "the mark at {}% zoom: {ms:.2} ms",
        crate::shell::view::ZOOM_MIN * 100.0
    );
    let m = s.tooling.ink_mark.expect("the line in reach");
    assert!((m.1 - 1000.0).abs() < 8.0, "{m:?}");
}

/// The eraser takes the paint away (the layer see-through again, not white), and the
/// brush paints in its own colour after it, whatever was held.
#[test]
fn the_eraser_erases_and_the_brush_keeps_its_colour() {
    use crate::shell::engine::{Engine, Phase, Sample};
    use crate::state::{State, Tool};
    let mut s = State::demo();
    s.view.zoom = 1.0;
    s.settings.editable_strokes = 0;
    s.settings.quick_shape = false;
    s.tool = Tool::Brush;
    s.colour = [0.8, 0.1, 0.1, 1.0];
    s.set_brush_px(12.0);
    let mut e = Engine::new(300, 200);
    let stroke = |e: &mut Engine, s: &mut State, y: f32| {
        let at = |x: f32, ms: u32| Sample {
            x,
            y,
            pressure: 1.0,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(s, Phase::Down, at(20.0, 0));
        for i in 1..=60 {
            e.pointer(s, Phase::Move, at(20.0 + i as f32 * 4.0, i * 8));
        }
        e.pointer(s, Phase::Up, at(260.0, 500));
        e.painter.flush();
    };
    let layer = e.painter.active_layer();
    let alpha_row = |e: &Engine, y: i32| -> u32 {
        e.painter
            .alpha_before_stroke(layer, 40, y, 240, y + 1)
            .iter()
            .map(|a| *a as u32)
            .sum()
    };
    stroke(&mut e, &mut s, 100.0);
    assert!(alpha_row(&e, 100) > 100 * 200, "painted");
    // the eraser, Alt held (as after Alt+Tab): it still erases, no colour picked
    s.tool = Tool::Eraser;
    s.tooling.alt = true;
    s.set_brush_px(30.0);
    stroke(&mut e, &mut s, 100.0);
    s.tooling.alt = false;
    assert!(
        alpha_row(&e, 100) < 20 * 200,
        "erased: see-through, not white"
    );
    assert_eq!(s.colour, [0.8, 0.1, 0.1, 1.0], "the colour kept");
    let rgba = e.painter.layer_rgba(layer);
    let i = ((100 * 300 + 140) * 4) as usize;
    assert!(
        rgba[i + 3] < 20,
        "the pixel's alpha gone: {:?}",
        &rgba[i..i + 4]
    );
    // back to the brush: its colour, not white
    s.tool = Tool::Brush;
    s.set_brush_px(12.0);
    stroke(&mut e, &mut s, 150.0);
    let j = ((150 * 300 + 140) * 4) as usize;
    let rgba = e.painter.layer_rgba(layer);
    assert!(
        rgba[j] > 150 && rgba[j + 1] < 80,
        "red again: {:?}",
        &rgba[j..j + 4]
    );
}

/// Shift pressed during a stroke (not before it): the stroke goes straight from where it
/// began, the wobble before it gone, in one step.
#[test]
fn shift_pressed_during_a_stroke_straightens_it() {
    use crate::shell::engine::{Engine, Phase, Sample};
    use crate::state::{State, Tool};
    let mut s = State::demo();
    s.view.zoom = 1.0;
    s.settings.editable_strokes = 0;
    s.settings.quick_shape = false;
    s.tool = Tool::Brush;
    s.set_brush_px(6.0);
    let mut e = Engine::new(400, 300);
    let layer = e.painter.active_layer();
    let at = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    let steps = e.painter.history_steps().0.len();
    e.pointer(&mut s, Phase::Down, at(20.0, 150.0, 0));
    // a wobbly start, well off the line
    for i in 1..=20 {
        let x = 20.0 + i as f32 * 4.0;
        e.pointer(
            &mut s,
            Phase::Move,
            at(x, 150.0 + 40.0 * (i as f32 / 3.0).sin(), i * 8),
        );
    }
    // Shift now: straight from (20, 150), across
    s.tooling.shift = true;
    for i in 21..=80 {
        e.pointer(&mut s, Phase::Move, at(20.0 + i as f32 * 4.0, 158.0, i * 8));
    }
    e.pointer(&mut s, Phase::Up, at(340.0, 158.0, 700));
    s.tooling.shift = false;
    e.painter.flush();
    let a = |x: i32, y: i32| e.painter.alpha_before_stroke(layer, x, y, x + 1, y + 1)[0];
    for x in [60, 150, 300] {
        assert!(a(x, 150) > 40, "on the straight line at x {x}");
    }
    // (the wobble went up to 40 px off the line: none of it left)
    let off: u32 = (40..100)
        .map(|x| (170..195).map(|y| a(x, y) as u32).sum::<u32>())
        .sum();
    assert_eq!(off, 0, "the wobble before Shift is gone");
    assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
}
