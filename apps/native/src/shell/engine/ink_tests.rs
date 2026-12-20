//! Snap to ink, Shift+click lines and Close and fill where they meet the rest: editable
//! strokes and vector layers, symmetry, the grid, undo, a full history, a new document.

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
    s.settings.hold_to_pick = false;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    (e, s)
}

/// The same with a vector layer made and active.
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
    assert!(is_line, "after undo it's a vector layer again");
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

/// A stroke pressed at `from`, wobbling across for a while (up to 25 px off), then with
/// Shift pressed going on across to `to_x` (at `from`'s height + 6); lifted; Shift let go.
/// With `rest`, the pen rests at the end first (Snap shapes).
fn wobble_then_shift(e: &mut Engine, s: &mut State, from: (f32, f32), to_x: f32, rest: bool) {
    s.tooling.shift = false;
    at(e, s, Phase::Down, from, 0);
    let mut ms = 0;
    for i in 1..=20 {
        ms += 8;
        let p = (
            from.0 + i as f32 * 4.0,
            from.1 + 25.0 * (i as f32 / 3.0).sin(),
        );
        at(e, s, Phase::Move, p, ms);
    }
    s.tooling.shift = true;
    let x0 = from.0 + 84.0;
    let n = ((to_x - x0) / 4.0) as u32;
    for i in 1..=n {
        ms += 8;
        at(e, s, Phase::Move, (x0 + i as f32 * 4.0, from.1 + 6.0), ms);
    }
    if rest {
        e.tick(s, Instant::now() + std::time::Duration::from_millis(700));
    }
    at(e, s, Phase::Up, (to_x, from.1 + 6.0), ms + 8);
    s.tooling.shift = false;
    e.tick(s, Instant::now());
    e.painter.flush();
}

/// How much ink is where the wobble went before Shift (from 12 px off the line).
fn wobble_ink(e: &Engine, l: u32, from: (f32, f32)) -> u32 {
    let (x0, y0) = (from.0 as i32, from.1 as i32);
    (x0..x0 + 84)
        .flat_map(|x| (12..30).flat_map(move |d| [(x, y0 + d), (x, y0 - d)]))
        .map(|(x, y)| alpha(e, l, x, y) as u32)
        .sum()
}

/// Shift pressed during a stroke on a vector layer: one line stroke, straight across from where
/// it began (every point of it on that row), one step; undo takes it.
#[test]
fn shift_during_a_stroke_on_a_line_layer_is_one_straight_line() {
    let (mut e, mut s, l) = line_layer();
    let before = steps(&e);
    wobble_then_shift(&mut e, &mut s, (20.0, 150.0), 340.0, false);
    let st = lines_tool::strokes_of(&mut e, l);
    assert_eq!(st.len(), 1, "one stroke");
    let ys: Vec<f32> = st[0].pts.chunks(6).map(|p| p[1]).collect();
    assert!(
        ys.iter().all(|y| (y - 150.0).abs() < 1.0),
        "straight across from its start: {ys:?}"
    );
    assert!(end_of(&st[0]).0 > 330.0, "on to the pen");
    assert_eq!(wobble_ink(&e, l, (20.0, 150.0)), 0, "no wobble left");
    assert_eq!(steps(&e), before + 1, "one step");
    assert!(e.apply(&mut s, &Action::Undo));
    assert!(
        lines_tool::strokes_of(&mut e, l).is_empty(),
        "undo takes it"
    );
}

/// The same with strokes kept editable on a plain layer.
#[test]
fn shift_during_an_editable_stroke_is_one_straight_stroke() {
    let (mut e, mut s) = sheet();
    let l = e.painter.active_layer();
    s.settings.editable_strokes = 200;
    let before = steps(&e);
    wobble_then_shift(&mut e, &mut s, (20.0, 150.0), 340.0, false);
    let st = lines_tool::strokes_of(&mut e, l);
    assert_eq!(st.len(), 1, "one stroke");
    assert!(st[0].pts.chunks(6).all(|p| (p[1] - 150.0).abs() < 1.0));
    assert!(alpha(&e, l, 200, 150) > 100);
    assert_eq!(wobble_ink(&e, l, (20.0, 150.0)), 0, "no wobble left");
    assert_eq!(steps(&e), before + 1, "one step");
}

/// The Eraser: what the wobble went over before Shift isn't erased; the straight line is.
#[test]
fn shift_during_an_eraser_stroke_erases_straight() {
    let (mut e, mut s) = sheet();
    let l = e.painter.active_layer();
    s.set_brush_px(70.0);
    stroke(&mut e, &mut s, &run((0.0, 150.0), (400.0, 150.0)));
    assert!(alpha(&e, l, 59, 174) > 200, "the band");
    s.tool = Tool::Eraser;
    s.set_brush_px(6.0);
    let before = steps(&e);
    wobble_then_shift(&mut e, &mut s, (40.0, 150.0), 360.0, false);
    assert!(alpha(&e, l, 200, 150) < 30, "erased along the line");
    assert!(alpha(&e, l, 59, 174) > 200, "the wobble's part not erased");
    assert!(alpha(&e, l, 60, 126) > 200, "nor the other way");
    assert_eq!(steps(&e), before + 1, "one step");
    assert!(e.apply(&mut s, &Action::Undo));
    e.painter.flush();
    assert!(alpha(&e, l, 200, 150) > 200, "undo: back");
}

/// Smudge too: one step, the stroke over.
#[test]
fn shift_during_a_smudge_stroke() {
    let (mut e, mut s) = sheet();
    s.set_brush_px(70.0);
    stroke(&mut e, &mut s, &run((0.0, 150.0), (400.0, 150.0)));
    s.tool = Tool::Smudge;
    s.set_brush_px(10.0);
    let before = steps(&e);
    wobble_then_shift(&mut e, &mut s, (40.0, 120.0), 360.0, false);
    assert!(!e.is_stroking());
    assert_eq!(steps(&e), before + 1, "one step");
}

/// Snap shapes on: Shift pressed during the stroke, then the pen resting: a straight line (at
/// a 15° step), nothing of the wobble.
#[test]
fn shift_during_a_stroke_then_resting_snaps_to_a_straight_line() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let before = steps(&e);
    wobble_then_shift(&mut e, &mut s, (20.0, 150.0), 340.0, true);
    let st = lines_tool::strokes_of(&mut e, l);
    assert_eq!(st.len(), 1, "one stroke");
    assert!(st[0].shape.is_some(), "snapped");
    assert!(st[0].pts.chunks(6).all(|p| (p[1] - 150.0).abs() < 1.5));
    assert_eq!(wobble_ink(&e, l, (20.0, 150.0)), 0, "no wobble left");
    // (two steps: the stroke as drawn, then made its shape; undo gives the drawn one back)
    assert_eq!(steps(&e), before + 2, "the stroke, then its shape");
}

/// Shift pressed while the pen rests on a snapped shape (no move after it): it goes perfect
/// at once, as the current app's: a rectangle a square.
#[test]
fn shift_pressed_while_holding_a_snapped_shape_makes_it_perfect() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let before = steps(&e);
    let corners = [
        (100.0, 60.0),
        (300.0, 60.0),
        (300.0, 180.0),
        (100.0, 180.0),
        (100.0, 62.0),
    ];
    at(&mut e, &mut s, Phase::Down, corners[0], 0);
    let mut ms = 0;
    for w in corners.windows(2) {
        for p in run(w[0], w[1]).into_iter().skip(1) {
            ms += 8;
            at(&mut e, &mut s, Phase::Move, p, ms);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    s.tooling.shift = true;
    assert!(e.shift_changed(&mut s), "painted again");
    assert!(!e.shift_changed(&mut s), "perfect already");
    at(&mut e, &mut s, Phase::Up, (100.0, 62.0), ms + 8);
    s.tooling.shift = false;
    e.tick(&mut s, Instant::now());
    let h = s.tooling.shape_handles.clone();
    assert_eq!(h.len(), 8, "its corners and its sides' middles");
    let side = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
    let (a, b) = (side(h[0], h[1]), side(h[1], h[2]));
    assert!((a - b).abs() < 1.0, "a square: {a} × {b}");
    let st = lines_tool::strokes_of(&mut e, l);
    assert_eq!(st.len(), 1);
    // (two steps: the stroke as drawn, then made its shape; undo gives the drawn one back)
    assert_eq!(steps(&e), before + 2, "the stroke, then its shape");
}

/// The user's report: a curve held still at its end came out as straight pieces. One even
/// bend is an arc now, its curvature even end to end (S18-T01).
#[test]
fn an_arc_held_still_snaps_to_a_curve() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let arc: Vec<(f32, f32)> = (0..=60)
        .map(|i| {
            let t = std::f32::consts::PI * (1.0 + i as f32 / 60.0);
            let w = (i as f32 * 1.7).sin() * 1.5;
            (200.0 + (110.0 + w) * t.cos(), 220.0 + (110.0 + w) * t.sin())
        })
        .collect();
    at(&mut e, &mut s, Phase::Down, arc[0], 0);
    for (i, p) in arc.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, arc[60], 600);
    e.tick(&mut s, Instant::now());
    let st = lines_tool::strokes_of(&mut e, l);
    // one even bend: an arc of the circle it was drawn round, kept with the stroke (its
    // start, middle and end drag it), half way round as drawn
    let Some(quickshape::EditShape::Ellipse { c, a, b, sweep, .. }) = st[0].shape.clone() else {
        panic!("an arc: {:?}", st[0].shape)
    };
    assert!(!st[0].shape.as_ref().unwrap().is_whole(), "left open");
    assert!(
        (c[0] - 200.0).abs() < 4.0 && (c[1] - 220.0).abs() < 4.0,
        "{c:?}"
    );
    assert!(
        (a - 110.0).abs() < 4.0 && (b - 110.0).abs() < 4.0,
        "{a} × {b}"
    );
    assert!((sweep.abs() - std::f64::consts::PI).abs() < 0.15, "{sweep}");
    assert_eq!(s.tooling.shape_handles.len(), 3, "start, middle, end");
}

/// Settings' Curved shapes: a zig-zag (corners) comes out as a curve through its corners too.
#[test]
fn curved_shapes_curves_shapes_with_corners() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    s.settings.shape_curve = true;
    let mut pts = run((20.0, 40.0), (150.0, 200.0));
    pts.extend(run((150.0, 200.0), (300.0, 40.0)).into_iter().skip(1));
    at(&mut e, &mut s, Phase::Down, pts[0], 0);
    for (i, p) in pts.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, *pts.last().unwrap(), 2000);
    e.tick(&mut s, Instant::now());
    let st = lines_tool::strokes_of(&mut e, l);
    // (a curve through its bend, that keeps the corner a corner)
    assert!(
        matches!(&st[0].shape, Some(quickshape::EditShape::Curve { anchors, .. }) if anchors.contains(&2)),
        "{:?}",
        st[0].shape
    );
}

/// Procreate's QuickShape: still holding after the snap, the pen drags the shape round its
/// start (a line) and makes it longer or shorter; where the pen lets go is where it stays.
#[test]
fn a_snapped_line_still_held_turns_and_grows_with_the_pen() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let (a, b) = ((100.0, 200.0), (300.0, 200.0));
    at(&mut e, &mut s, Phase::Down, a, 0);
    let mut ms = 0;
    for p in run(a, b).into_iter().skip(1) {
        ms += 8;
        at(&mut e, &mut s, Phase::Move, p, ms);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    // held on: the pen goes round to straight below the start, twice as far
    let to = (100.0, 600.0);
    for k in 1..=10 {
        let t = k as f32 / 10.0;
        let ang = t * std::f32::consts::FRAC_PI_2;
        let r = 200.0 + 200.0 * t;
        ms += 8;
        at(
            &mut e,
            &mut s,
            Phase::Move,
            (100.0 + r * ang.cos(), 200.0 + r * ang.sin()),
            ms,
        );
    }
    at(&mut e, &mut s, Phase::Up, to, ms + 8);
    e.tick(&mut s, Instant::now());
    let st = lines_tool::strokes_of(&mut e, l);
    assert_eq!(st.len(), 1, "one stroke");
    let Some(quickshape::EditShape::Poly { pts, .. }) = &st[0].shape else {
        panic!("a line: {:?}", st[0].shape)
    };
    assert!(
        (pts[0][0] - 100.0).abs() < 1.0 && (pts[0][1] - 200.0).abs() < 1.0,
        "its start stays"
    );
    assert!(
        (pts[1][0] - 100.0).abs() < 3.0 && (pts[1][1] - 600.0).abs() < 3.0,
        "its end where the pen let go: {pts:?}"
    );
}

/// The user's report: on a snapped curve, Straight did nothing. Straight makes it one
/// straight line end to end; Curved brings the curve back.
#[test]
fn the_edit_shape_bars_straight_makes_a_curve_a_line_and_curved_brings_it_back() {
    use crate::shell::engine::quickshape::EditShape;
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    // (an S: a curve through its bends; one even bend is an arc, see below)
    let arc: Vec<(f32, f32)> = (0..=60)
        .map(|i| {
            let u = i as f32 / 60.0;
            (
                60.0 + 300.0 * u,
                220.0 + 60.0 * (u * std::f32::consts::TAU).sin(),
            )
        })
        .collect();
    at(&mut e, &mut s, Phase::Down, arc[0], 0);
    for (i, p) in arc.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, arc[60], 600);
    e.tick(&mut s, Instant::now());
    let names = |s: &State| {
        quickshape::bar_choices(
            s.tooling.shape_now.as_ref().unwrap(),
            s.tooling.shape_kept.as_ref(),
            s.tooling.shape_solid,
        )
        .into_iter()
        .map(|c| (c.0, c.2))
        .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&s),
        [("Straight", false), ("Corners", false), ("Curved", true)]
    );
    e.apply(&mut s, &crate::state::Action::Other("Shape: line".into()));
    let st = lines_tool::strokes_of(&mut e, l);
    let Some(EditShape::Poly { pts, .. }) = &st[0].shape else {
        panic!()
    };
    assert_eq!(pts.len(), 2, "one straight line");
    assert!(names(&s).contains(&("Straight", true)));
    e.apply(&mut s, &crate::state::Action::Other("Shape: curved".into()));
    let st = lines_tool::strokes_of(&mut e, l);
    assert!(
        matches!(&st[0].shape, Some(EditShape::Curve { nodes, .. }) if nodes.len() >= 7),
        "the curve again: {:?}",
        st[0].shape
    );
    // and straight pieces between its bends
    e.apply(
        &mut s,
        &crate::state::Action::Other("Shape: straight".into()),
    );
    let st = lines_tool::strokes_of(&mut e, l);
    assert!(
        matches!(&st[0].shape, Some(EditShape::Poly { smooth: false, pts, .. }) if pts.len() >= 3),
        "corners: {:?}",
        st[0].shape
    );
}

/// A snapped shape put down (another stroke drawn), then picked again by holding the Brush on
/// it: its Edit shape bar comes back (the choices that need only the shape). Each change is a
/// step of its own: undo takes them back one by one, to the shape as it was picked, and
/// never past it into the stroke drawn before.
#[test]
fn a_snapped_shape_picked_again_gets_its_edit_shape_bar_back() {
    use crate::shell::engine::quickshape::EditShape;
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let wave: Vec<(f32, f32)> = (0..=60)
        .map(|i| {
            let u = i as f32 / 60.0;
            (
                60.0 + 300.0 * u,
                150.0 + 60.0 * (u * std::f32::consts::TAU).sin(),
            )
        })
        .collect();
    at(&mut e, &mut s, Phase::Down, wave[0], 0);
    for (i, p) in wave.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, wave[60], 600);
    e.tick(&mut s, Instant::now());
    // another stroke: the shape is put down, its bar gone
    stroke(&mut e, &mut s, &run((40.0, 280.0), (200.0, 280.0)));
    assert!(s.tooling.shape_now.is_none(), "the bar gone");
    let before = lines_tool::strokes_of(&mut e, l);
    assert_eq!(before.len(), 2);
    assert!(matches!(before[0].shape, Some(EditShape::Curve { .. })));
    let depth = steps(&e);
    // held still on the curve, then let go: picked, and the bar is back
    s.settings.hold_to_move = true;
    let on = (before[0].pts[30 * 6], before[0].pts[30 * 6 + 1]);
    let t0 = Instant::now();
    at(&mut e, &mut s, Phase::Down, on, 5000);
    e.tick(&mut s, t0 + std::time::Duration::from_millis(600));
    at(&mut e, &mut s, Phase::Up, on, 5600);
    e.tick(&mut s, Instant::now());
    assert!(
        s.tooling.line_sel.is_some(),
        "still picked: its box moves it"
    );
    let names = |s: &State| {
        quickshape::bar_choices(
            s.tooling.shape_now.as_ref().expect("the bar back"),
            s.tooling.shape_kept.as_ref(),
            s.tooling.shape_solid,
        )
        .into_iter()
        .map(|c| (c.0, c.2))
        .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&s),
        [("Straight", false), ("Corners", false), ("Curved", true)]
    );
    assert!(!s.tooling.shape_handles.is_empty(), "its handles");
    let picked = lines_tool::strokes_of(&mut e, l);
    assert_eq!(picked, before, "picking it changed nothing");
    let picked_depth = steps(&e);
    // Line, then Curved back: two steps
    e.apply(&mut s, &crate::state::Action::Other("Shape: line".into()));
    let lined = lines_tool::strokes_of(&mut e, l);
    let Some(EditShape::Poly { pts, .. }) = &lined[0].shape else {
        panic!("a line: {:?}", lined[0].shape)
    };
    assert_eq!(pts.len(), 2, "one straight line");
    assert_eq!(lined[1], before[1], "the other stroke untouched");
    e.apply(&mut s, &crate::state::Action::Other("Shape: curved".into()));
    let curved = lines_tool::strokes_of(&mut e, l);
    assert!(matches!(curved[0].shape, Some(EditShape::Curve { .. })));
    assert_eq!(steps(&e), picked_depth + 2, "two steps");
    // put down (a press elsewhere lets it go), then another stroke: its changes stay steps
    // of their own
    stroke(&mut e, &mut s, &run((40.0, 20.0), (200.0, 20.0)));
    assert!(
        s.tooling.shape_now.is_none() && s.tooling.line_sel.is_none(),
        "let go"
    );
    stroke(&mut e, &mut s, &run((40.0, 20.0), (200.0, 20.0)));
    assert_eq!(steps(&e), picked_depth + 3);
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(lines_tool::strokes_of(&mut e, l), curved, "the curve again");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(lines_tool::strokes_of(&mut e, l), lined, "the line");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(
        lines_tool::strokes_of(&mut e, l),
        before,
        "as it was picked"
    );
    // (picking it up made no step of its own)
    assert_eq!(steps(&e), depth);
    // and on: the stroke drawn before, then the shape's own snap
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(lines_tool::strokes_of(&mut e, l).len(), 1);
    // redo all the way: the latest again
    for _ in 0..4 {
        e.apply(&mut s, &crate::state::Action::Redo);
    }
    assert_eq!(lines_tool::strokes_of(&mut e, l).len(), 3);
    assert_eq!(lines_tool::strokes_of(&mut e, l)[..2], curved[..2]);
}

/// A circle drawn and held: the bar's Ellipse makes it an ellipse (it did nothing: a circle
/// is an ellipse with both radii equal), and Circle then Ellipse brings the ellipse back.
#[test]
fn the_edit_shape_bars_ellipse_works_on_a_circle() {
    // (on a painting layer, and on a vector layer)
    for lines in [false, true] {
        ellipse_on_a_circle(lines);
    }
}

fn ellipse_on_a_circle(lines: bool) {
    use crate::shell::engine::quickshape::EditShape;
    let (mut e, mut s) = if lines {
        let (e, s, _) = line_layer();
        (e, s)
    } else {
        sheet()
    };
    s.settings.quick_shape = true;
    // (as the app has it: strokes editable, so the bar shows on a painting layer too)
    s.settings.editable_strokes = 200;
    let ring: Vec<(f32, f32)> = (0..=72)
        .map(|i| {
            let t = std::f32::consts::TAU * i as f32 / 72.0;
            (300.0 + 100.0 * t.cos(), 260.0 + 100.0 * t.sin())
        })
        .collect();
    at(&mut e, &mut s, Phase::Down, ring[0], 0);
    for (i, p) in ring.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, ring[72], 700);
    e.tick(&mut s, Instant::now());
    let picked = |s: &State| {
        quickshape::bar_choices(
            s.tooling.shape_now.as_ref().expect("a snapped shape"),
            s.tooling.shape_kept.as_ref(),
            s.tooling.shape_solid,
        )
        .into_iter()
        .find(|c| c.2)
        .map(|c| c.0)
    };
    assert_eq!(picked(&s), Some("Circle"), "{:?}", s.tooling.shape_now);
    e.apply(&mut s, &crate::state::Action::Other("Shape: free".into()));
    let Some(EditShape::Ellipse { a, b, circle, .. }) = s.tooling.shape_now.clone() else {
        panic!("an ellipse: {:?}", s.tooling.shape_now)
    };
    assert!(!circle && (a - b).abs() > 10.0, "an ellipse: {a} {b}");
    assert_eq!(picked(&s), Some("Ellipse"));
    // Circle, then Ellipse: the same ellipse back
    e.apply(
        &mut s,
        &crate::state::Action::Other("Shape: perfect".into()),
    );
    assert_eq!(picked(&s), Some("Circle"));
    e.apply(&mut s, &crate::state::Action::Other("Shape: free".into()));
    let Some(EditShape::Ellipse { a: a2, b: b2, .. }) = s.tooling.shape_now.clone() else {
        panic!()
    };
    assert!(((a2 / b2) - (a / b)).abs() < 1e-3, "{a2}/{b2} vs {a}/{b}");
}

/// A rectangle drawn and held: Box makes it 3D (a second stroke, `<id>.3d`, for what shows
/// of the rest), the depth handle sets how deep, Square keeps it a box, Flat takes the
/// back away again.
#[test]
fn a_snapped_rectangle_becomes_a_box_and_flat_again() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let corners = [
        (100.0, 120.0),
        (300.0, 120.0),
        (300.0, 220.0),
        (100.0, 220.0),
    ];
    let mut path = Vec::new();
    for i in 0..=4 {
        let (a, b) = (corners[i % 4], corners[(i + 1) % 4]);
        for k in 0..10 {
            if i == 4 && k > 0 {
                break;
            }
            let t = k as f32 / 10.0;
            path.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    at(&mut e, &mut s, Phase::Down, path[0], 0);
    for (i, p) in path.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, *path.last().unwrap(), 700);
    e.tick(&mut s, Instant::now());
    let names = |s: &State| {
        quickshape::bar_choices(
            s.tooling.shape_now.as_ref().expect("a snapped shape"),
            s.tooling.shape_kept.as_ref(),
            s.tooling.shape_solid,
        )
        .into_iter()
        .map(|c| (c.0, c.2))
        .collect::<Vec<_>>()
    };
    assert!(names(&s).contains(&("Box", false)), "{:?}", names(&s));
    let handles = s.tooling.shape_handles.len();
    e.apply(&mut s, &crate::state::Action::Other("Shape: solid".into()));
    let st = lines_tool::strokes_of(&mut e, l);
    assert_eq!(st.len(), 2, "the front and its back");
    let id = st[0].id.clone();
    assert_eq!(st[1].id, lines_tool::back_id(&id));
    assert!(st[1].shape.is_none(), "the back isn't a shape of its own");
    assert!(names(&s).contains(&("Box", true)) && names(&s).contains(&("Flat", false)));
    assert_eq!(s.tooling.shape_handles.len(), handles + 1, "a depth handle");
    // the depth handle (the far face's middle) dragged farther out: deeper
    let h = *s.tooling.shape_handles.last().unwrap();
    let depth = |e: &mut Engine| {
        lines_tool::strokes_of(e, l)[0]
            .shape
            .as_ref()
            .and_then(|x| x.solid())
            .unwrap()
            .depth
    };
    let before = depth(&mut e);
    let mid =
        quickshape::solid_origin(&lines_tool::strokes_of(&mut e, l)[0].shape.clone().unwrap());
    let out = (mid.0 + (h.0 - mid.0) * 1.5, mid.1 + (h.1 - mid.1) * 1.5);
    at(&mut e, &mut s, Phase::Down, h, 2000);
    at(&mut e, &mut s, Phase::Move, out, 2010);
    at(&mut e, &mut s, Phase::Up, out, 2020);
    e.tick(&mut s, Instant::now());
    let after = depth(&mut e);
    assert!((after / before - 1.5).abs() < 0.1, "{before} → {after}");
    // Square: still a box
    e.apply(
        &mut s,
        &crate::state::Action::Other("Shape: perfect".into()),
    );
    assert_eq!(lines_tool::strokes_of(&mut e, l).len(), 2);
    assert!(names(&s).contains(&("Square", true)));
    // Flat: the back goes
    e.apply(&mut s, &crate::state::Action::Other("Shape: flat".into()));
    let st = lines_tool::strokes_of(&mut e, l);
    assert_eq!(st.len(), 1, "flat again");
    assert!(names(&s).contains(&("Box", false)));
    // undo: a box again
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(
        lines_tool::strokes_of(&mut e, l).len(),
        2,
        "undone: the box"
    );
}

/// S18-T02: a snapped shape is drawn with the stroke's own pressure along it (a line pressed
/// harder and harder keeps its swell), the hold that snapped it leaves nothing at the end
/// (pressed hard while held: no blob), and the shaped stroke is drawn exactly along its shape.
#[test]
fn a_snapped_shape_keeps_its_strokes_pressure_and_the_hold_leaves_no_blob() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let pen = |x: f32, y: f32, pressure: f32, ms: u32| Sample {
        x,
        y,
        pressure,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, pen(60.0, 120.0, 0.1, 0));
    for i in 1..=60 {
        let u = i as f32 / 60.0;
        e.pointer(
            &mut s,
            Phase::Move,
            pen(
                60.0 + 300.0 * u,
                120.0 + 2.0 * (u * 9.0).sin(),
                0.1 + 0.7 * u,
                i * 8,
            ),
        );
    }
    // held still, pressed right down
    for k in 1..=10 {
        e.pointer(&mut s, Phase::Move, pen(360.0, 120.0, 1.0, 480 + k * 8));
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    e.pointer(&mut s, Phase::Up, pen(360.0, 120.0, 1.0, 700));
    e.tick(&mut s, Instant::now());
    let st = lines_tool::strokes_of(&mut e, l);
    assert!(
        matches!(&st[0].shape, Some(quickshape::EditShape::Poly { pts, .. }) if pts.len() == 2),
        "a line: {:?}",
        st[0].shape
    );
    let p: Vec<f32> = st[0].pts.chunks(6).map(|c| c[2]).collect();
    let (first, last) = (p[0], p[p.len() - 1]);
    assert!(first < 0.2, "light where it began: {first}");
    assert!(
        (0.7..0.9).contains(&last),
        "as hard as the stroke ended, not the hold: {last}"
    );
    assert!(
        p.windows(2).all(|w| w[1] >= w[0] - 0.02),
        "swelling along it"
    );
    // (each point's time as the stroke went: not a fixed 8 ms)
    let dts: Vec<f32> = st[0].pts.chunks(6).skip(1).map(|c| c[5]).collect();
    assert!(dts.iter().all(|d| (0.0..0.01).contains(d)), "{dts:?}");
}

/// S18-T03: a held S snaps to a chain of Béziers through its bends; dragging a control of a
/// smooth anchor takes the one the other side with it (mirrored), and a tap on the anchor
/// goes round its ways (broken: the controls free; corner: each along its own span).
#[test]
fn an_s_snaps_to_a_curve_whose_anchors_can_be_edited() {
    use crate::shell::engine::quickshape::EditShape;
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let wave: Vec<(f32, f32)> = (0..=80)
        .map(|i| {
            let u = i as f32 / 80.0;
            (
                60.0 + 320.0 * u,
                200.0 + 70.0 * (u * std::f32::consts::TAU).sin(),
            )
        })
        .collect();
    at(&mut e, &mut s, Phase::Down, wave[0], 0);
    for (i, p) in wave.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, wave[80], 700);
    e.tick(&mut s, Instant::now());
    let st = lines_tool::strokes_of(&mut e, l);
    let Some(EditShape::Curve { nodes, anchors, .. }) = st[0].shape.clone() else {
        panic!("a curve: {:?}", st[0].shape)
    };
    assert!(nodes.len() >= 7 && (nodes.len() - 1) % 3 == 0, "{nodes:?}");
    assert!(
        anchors.iter().all(|a| *a == 0),
        "smooth throughout: {anchors:?}"
    );
    let h = s.tooling.shape_handles.clone();
    assert_eq!(h.len(), nodes.len(), "every anchor and control");
    // drag the control after anchor 1 (node 4): the one before it (node 2) mirrors it
    let (c, a) = (h[4], h[3]);
    let to = (c.0 + 20.0, c.1 - 15.0);
    at(&mut e, &mut s, Phase::Down, c, 800);
    for k in 1..=5 {
        let t = k as f32 / 5.0;
        at(
            &mut e,
            &mut s,
            Phase::Move,
            (c.0 + 20.0 * t, c.1 - 15.0 * t),
            800 + k * 8,
        );
    }
    at(&mut e, &mut s, Phase::Up, to, 860);
    e.tick(&mut s, Instant::now());
    let h = s.tooling.shape_handles.clone();
    let mirrored = (2.0 * a.0 - to.0, 2.0 * a.1 - to.1);
    assert!((h[4].0 - to.0).hypot(h[4].1 - to.1) < 0.5, "{:?}", h[4]);
    assert!(
        (h[2].0 - mirrored.0).hypot(h[2].1 - mirrored.1) < 0.5,
        "{:?} {mirrored:?}",
        h[2]
    );
    // a tap on anchor 1: broken; again: a corner
    for want in [1u8, 2] {
        let a = s.tooling.shape_handles[3];
        at(&mut e, &mut s, Phase::Down, a, 900);
        at(&mut e, &mut s, Phase::Up, a, 910);
        e.tick(&mut s, Instant::now());
        let st = lines_tool::strokes_of(&mut e, l);
        let Some(EditShape::Curve { anchors, .. }) = &st[0].shape else {
            panic!()
        };
        assert_eq!(anchors[1], want);
    }
    // a corner's controls point along their own spans, at the anchors either side
    let h = s.tooling.shape_handles.clone();
    let along = |from: (f32, f32), c: (f32, f32), to: (f32, f32)| {
        let (u, v) = ((c.0 - from.0, c.1 - from.1), (to.0 - from.0, to.1 - from.1));
        (u.0 * v.1 - u.1 * v.0).abs() / (u.0.hypot(u.1) * v.0.hypot(v.1)).max(1e-6)
    };
    assert!(along(h[3], h[2], h[0]) < 1e-3 && along(h[3], h[4], h[6]) < 1e-3);
}

/// S18-T07: undo after a snap. While the shape is open each edit is a step of its own; once
/// it's put down (the next stroke), the snap and all its edits undo as one, and the next undo
/// gives back the stroke as it was drawn. Redo brings them back in order.
#[test]
fn undo_gives_back_the_stroke_as_drawn_after_the_snap_and_its_edits() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    // a wobbly box, held still at its end
    let corners = [
        (100.0, 60.0),
        (300.0, 60.0),
        (300.0, 180.0),
        (100.0, 180.0),
        (100.0, 62.0),
    ];
    at(&mut e, &mut s, Phase::Down, corners[0], 0);
    let mut ms = 0;
    for w in corners.windows(2) {
        for (k, p) in run(w[0], w[1]).into_iter().skip(1).enumerate() {
            ms += 8;
            let wob = (k as f32 * 1.3).sin() * 2.0;
            at(&mut e, &mut s, Phase::Move, (p.0 + wob, p.1 - wob), ms);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, (100.0, 62.0), ms + 8);
    e.tick(&mut s, Instant::now());
    let snapped = lines_tool::strokes_of(&mut e, l);
    assert!(snapped[0].shape.is_some(), "snapped");
    // two edits: a corner dragged, then Square
    let c = s.tooling.shape_handles[2];
    at(&mut e, &mut s, Phase::Down, c, 2000);
    at(&mut e, &mut s, Phase::Move, (c.0 + 30.0, c.1 + 20.0), 2010);
    at(&mut e, &mut s, Phase::Up, (c.0 + 30.0, c.1 + 20.0), 2020);
    e.apply(
        &mut s,
        &crate::state::Action::Other("Shape: perfect".into()),
    );
    let squared = lines_tool::strokes_of(&mut e, l);
    // the next stroke, elsewhere: the shape is put down
    stroke(&mut e, &mut s, &run((40.0, 300.0), (200.0, 300.0)));
    assert_eq!(lines_tool::strokes_of(&mut e, l).len(), 2);
    // undo: the next stroke; undo: the snap and its edits; undo: the stroke as drawn
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(lines_tool::strokes_of(&mut e, l), squared, "the square");
    e.apply(&mut s, &crate::state::Action::Undo);
    let drawn = lines_tool::strokes_of(&mut e, l);
    assert_eq!(drawn.len(), 1);
    assert!(drawn[0].shape.is_none(), "the stroke as drawn, no shape");
    let wobbly = drawn[0]
        .pts
        .chunks(6)
        .filter(|p| {
            (p[1] - 60.0).abs() > 0.8
                && (p[1] - 180.0).abs() > 0.8
                && (p[0] - 100.0).abs() > 0.8
                && (p[0] - 300.0).abs() > 0.8
        })
        .count();
    assert!(wobbly > 10, "its wobble: {wobbly} points off the box");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert!(lines_tool::strokes_of(&mut e, l).is_empty(), "nothing");
    // redo: the drawn stroke, then the square with its edits
    e.apply(&mut s, &crate::state::Action::Redo);
    assert_eq!(lines_tool::strokes_of(&mut e, l), drawn);
    e.apply(&mut s, &crate::state::Action::Redo);
    assert_eq!(lines_tool::strokes_of(&mut e, l), squared);
}

/// S18-T08: draw a rough circle, lift without holding, then "Snap the last stroke to a
/// shape" (Shift+Q): it becomes the ellipse, open to edit; undo gives the stroke back.
#[test]
fn the_last_stroke_snaps_after_the_fact() {
    use crate::shell::engine::quickshape::{self, EditShape};
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let ring: Vec<(f32, f32)> = (0..=72)
        .map(|i| {
            let t = std::f32::consts::TAU * i as f32 / 72.0;
            let r = 90.0 + 4.0 * (t * 5.0).sin();
            (220.0 + r * t.cos(), 180.0 + 0.7 * r * t.sin())
        })
        .collect();
    stroke(&mut e, &mut s, &ring);
    let drawn = lines_tool::strokes_of(&mut e, l);
    assert!(drawn[0].shape.is_none(), "no hold: as drawn");
    let before = steps(&e);
    assert!(e.apply(
        &mut s,
        &crate::state::Action::Other(quickshape::SNAP_LAST.into())
    ));
    let st = lines_tool::strokes_of(&mut e, l);
    assert!(
        matches!(&st[0].shape, Some(EditShape::Ellipse { .. })),
        "{:?}",
        st[0].shape
    );
    assert_eq!(st.len(), 1, "the same stroke, made its shape");
    assert_eq!(steps(&e), before + 1, "one step");
    assert!(!s.tooling.shape_handles.is_empty(), "open to edit");
    // nothing more to snap: it has its shape
    assert!(!e.apply(
        &mut s,
        &crate::state::Action::Other(quickshape::SNAP_LAST.into())
    ));
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(
        lines_tool::strokes_of(&mut e, l),
        drawn,
        "the stroke as drawn"
    );
}

/// S18-T09: Shift while a snapped shape is held goes perfect; let go and pressed again, it
/// goes back to the shape as it snapped (a toggle, as ProCraft's).
#[test]
fn a_second_shift_takes_the_perfect_form_back() {
    use crate::shell::engine::quickshape::{self, EditShape};
    let (mut e, mut s, _l) = line_layer();
    s.settings.quick_shape = true;
    let corners = [
        (100.0, 60.0),
        (300.0, 60.0),
        (300.0, 180.0),
        (100.0, 180.0),
        (100.0, 62.0),
    ];
    at(&mut e, &mut s, Phase::Down, corners[0], 0);
    let mut ms = 0;
    for w in corners.windows(2) {
        for p in run(w[0], w[1]).into_iter().skip(1) {
            ms += 8;
            at(&mut e, &mut s, Phase::Move, p, ms);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    let snapped = e.shape.edit.clone().expect("snapped");
    s.tooling.shift = true;
    assert!(e.shift_changed(&mut s), "perfect");
    assert!(quickshape::is_perfect(e.shape.edit.as_ref().unwrap()));
    s.tooling.shift = false;
    assert!(!e.shift_changed(&mut s), "let go: nothing");
    s.tooling.shift = true;
    assert!(e.shift_changed(&mut s), "pressed again");
    assert_eq!(
        e.shape.edit.as_ref(),
        Some(&snapped),
        "the rectangle as it snapped"
    );
    assert!(matches!(snapped, EditShape::Poly { rect: true, .. }));
}

/// S18-T09: the pen's jitter while resting doesn't start the wait again, and a dab never
/// snaps (a hold counts only after 15 screen px of stroke).
#[test]
fn jitter_neither_cancels_a_hold_nor_a_dab_snaps() {
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    // a line, then resting with a 1 px tremor for 600 ms: it snaps
    let pts = run((60.0, 100.0), (300.0, 100.0));
    at(&mut e, &mut s, Phase::Down, pts[0], 0);
    let mut ms = 0;
    for p in pts.iter().skip(1) {
        ms += 8;
        at(&mut e, &mut s, Phase::Move, *p, ms);
    }
    let t0 = Instant::now();
    for k in 0..75 {
        ms += 8;
        let j = if k % 2 == 0 { 1.0 } else { -1.0 };
        at(&mut e, &mut s, Phase::Move, (300.0 + j, 100.0 - j), ms);
    }
    e.tick(&mut s, t0 + std::time::Duration::from_millis(600));
    at(&mut e, &mut s, Phase::Up, (300.0, 100.0), ms + 8);
    e.tick(&mut s, Instant::now());
    let st = lines_tool::strokes_of(&mut e, l);
    assert!(st[0].shape.is_some(), "snapped through the tremor");
    // a dab of 6 px, held: nothing
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    at(&mut e, &mut s, Phase::Down, (100.0, 100.0), 0);
    for k in 1..=6 {
        at(
            &mut e,
            &mut s,
            Phase::Move,
            (100.0 + k as f32, 100.0),
            k * 8,
        );
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(900),
    );
    at(&mut e, &mut s, Phase::Up, (106.0, 100.0), 900);
    e.tick(&mut s, Instant::now());
    let st = lines_tool::strokes_of(&mut e, l);
    assert!(st.iter().all(|x| x.shape.is_none()), "a dab stays a dab");
}

/// S18-T06 (the owner's choice): the bar's Edit makes drags move and turn the snapped shape
/// instead of drawing: anywhere off the outline moves it, on the outline turns and sizes it
/// about its middle; Edit again (or Escape) and a press draws as before.
#[test]
fn the_bars_edit_moves_and_turns_the_shape() {
    use crate::shell::engine::quickshape::{self, EditShape};
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let corners = [
        (100.0, 60.0),
        (300.0, 60.0),
        (300.0, 180.0),
        (100.0, 180.0),
        (100.0, 62.0),
    ];
    at(&mut e, &mut s, Phase::Down, corners[0], 0);
    let mut ms = 0;
    for w in corners.windows(2) {
        for p in run(w[0], w[1]).into_iter().skip(1) {
            ms += 8;
            at(&mut e, &mut s, Phase::Move, p, ms);
        }
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, (100.0, 62.0), ms + 8);
    e.tick(&mut s, Instant::now());
    e.apply(&mut s, &crate::state::Action::Other("Shape: edit".into()));
    assert!(s.tooling.shape_moving, "Edit on");
    let corner = |e: &mut Engine| {
        let st = lines_tool::strokes_of(e, l);
        let Some(EditShape::Poly { pts, .. }) = &st[0].shape else {
            panic!()
        };
        (pts.clone(), st.len())
    };
    let (was, _) = corner(&mut e);
    // a drag inside (off the outline): it moves
    at(&mut e, &mut s, Phase::Down, (200.0, 120.0), 3000);
    at(&mut e, &mut s, Phase::Move, (240.0, 150.0), 3010);
    at(&mut e, &mut s, Phase::Up, (240.0, 150.0), 3020);
    let (now, n) = corner(&mut e);
    assert_eq!(n, 1, "moved, nothing drawn");
    for (a, b) in was.iter().zip(&now) {
        assert!((b[0] - a[0] - 40.0).abs() < 0.5 && (b[1] - a[1] - 30.0).abs() < 0.5);
    }
    // a drag on its top side, a quarter along (no handle there): it turns about its middle
    let (a, b) = (now[0], now[1]);
    let on = (
        (a[0] * 0.75 + b[0] * 0.25) as f32,
        (a[1] * 0.75 + b[1] * 0.25) as f32,
    );
    let mid = quickshape::pivot(&lines_tool::strokes_of(&mut e, l)[0].shape.clone().unwrap());
    let turned = {
        let (dx, dy) = (on.0 - mid.0, on.1 - mid.1);
        let (c, sn) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
        (mid.0 + dx * c - dy * sn, mid.1 + dx * sn + dy * c)
    };
    at(&mut e, &mut s, Phase::Down, on, 4000);
    at(&mut e, &mut s, Phase::Move, turned, 4010);
    at(&mut e, &mut s, Phase::Up, turned, 4020);
    let (t, _) = corner(&mut e);
    let side = ((t[1][1] - t[0][1]) as f32)
        .atan2((t[1][0] - t[0][0]) as f32)
        .to_degrees();
    assert!((side - 30.0).abs() < 1.0, "turned 30°: {side}");
    // Edit off: a press draws again
    e.apply(&mut s, &crate::state::Action::Other("Shape: edit".into()));
    assert!(!s.tooling.shape_moving);
    stroke(&mut e, &mut s, &run((40.0, 300.0), (200.0, 300.0)));
    assert_eq!(lines_tool::strokes_of(&mut e, l).len(), 2, "a new stroke");
}

/// The owner's report: a held snapped shape followed the pen at about 30 frames a second
/// (painted at most every 30 ms). Now it's painted again as soon as the last one's cost has
/// gone by (at most every 4 ms), and the tick paints where the pen stopped.
#[test]
fn a_held_shape_follows_the_pen_every_few_milliseconds() {
    let (mut e, mut s, _l) = line_layer();
    s.settings.quick_shape = true;
    // (this is about painting again: a paint over 12 ms would make the held shape slide as
    // pixels instead (#719), which a slow test machine's paint can be, #744)
    e.slide_after = std::time::Duration::MAX;
    let pts = run((60.0, 100.0), (300.0, 100.0));
    at(&mut e, &mut s, Phase::Down, pts[0], 0);
    let mut ms = 0;
    for p in pts.iter().skip(1) {
        ms += 8;
        at(&mut e, &mut s, Phase::Move, *p, ms);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    assert!(e.shape.snapped);
    let mut painted = 0;
    let mut was = e.shape.edit.clone();
    // (waits until the next paint is due by the engine's own rule, the last paint's cost but
    // at least HELD_GAP: on a slow machine a paint can cost more than 6 ms, #744)
    let wait_due = |e: &crate::shell::engine::Engine| {
        if let Some((t, cost)) = e.shape.held_painted {
            let due = t + cost.max(crate::shell::engine::HELD_GAP);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
    };
    for k in 1..=10 {
        std::thread::sleep(std::time::Duration::from_millis(6));
        wait_due(&e);
        ms += 6;
        at(
            &mut e,
            &mut s,
            Phase::Move,
            (300.0 + 3.0 * k as f32, 100.0 + 2.0 * k as f32),
            ms,
        );
        if e.shape.edit != was {
            painted += 1;
            was = e.shape.edit.clone();
        }
    }
    // (a debug build on a busy CI machine paints a lot slower: then every other move is
    // still far more than the old freeze's one in many)
    let want = if cfg!(debug_assertions) { 5 } else { 9 };
    assert!(
        painted >= want,
        "painted on {painted} of 10 moves 6 ms apart"
    );
    // moves faster than that: the last one painted by the tick, once due
    at(&mut e, &mut s, Phase::Move, (340.0, 130.0), ms + 1);
    at(&mut e, &mut s, Phase::Move, (345.0, 133.0), ms + 2);
    std::thread::sleep(std::time::Duration::from_millis(8));
    wait_due(&e);
    e.tick(&mut s, Instant::now());
    let end = crate::shell::engine::quickshape::handles(e.shape.edit.as_ref().unwrap());
    let last = end[end.len() - 1];
    assert!(
        (last.0 - 345.0).hypot(last.1 - 133.0) < 1.0,
        "it ends under the pen: {last:?}"
    );
}

/// The owner's report: a box missed an edge and couldn't be turned. A star made 3D is a real
/// solid: with Move on, a drag on it turns it round in 3D (one step), its edges drawn as
/// strokes of their own; it's kept turned when the drawing is saved and read again.
#[test]
fn a_3d_star_turns_round_with_move() {
    use crate::shell::engine::quickshape::EditShape;
    use crate::shell::engine::solid;
    let (mut e, mut s, l) = line_layer();
    s.settings.quick_shape = true;
    let star: Vec<(f32, f32)> = (0..=10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 10.0;
            let r = if i % 2 == 0 { 120.0 } else { 50.0 };
            (300.0 + r * a.cos(), 250.0 + r * a.sin())
        })
        .collect();
    let mut pts = Vec::new();
    for w in star.windows(2) {
        pts.extend(run(w[0], w[1]).into_iter().skip(1));
    }
    at(&mut e, &mut s, Phase::Down, star[0], 0);
    for (i, p) in pts.iter().enumerate() {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    at(&mut e, &mut s, Phase::Up, star[0], 2000);
    e.tick(&mut s, Instant::now());
    let shape = lines_tool::strokes_of(&mut e, l)[0].shape.clone().unwrap();
    assert_eq!(solid::name(&shape), Some("3D star"), "{shape:?}");
    e.apply(&mut s, &crate::state::Action::Other("Shape: solid".into()));
    let st = lines_tool::strokes_of(&mut e, l);
    let sd = st[0].shape.as_ref().and_then(EditShape::solid).expect("3D");
    assert!(
        st.len() >= 2,
        "its edges in more than one stroke: {}",
        st.len()
    );
    // Move on: a drag across its middle turns it round
    e.apply(&mut s, &crate::state::Action::Other("Shape: edit".into()));
    let before = steps(&e);
    at(&mut e, &mut s, Phase::Down, (300.0, 250.0), 3000);
    at(&mut e, &mut s, Phase::Move, (360.0, 270.0), 3010);
    at(&mut e, &mut s, Phase::Up, (360.0, 270.0), 3020);
    let st = lines_tool::strokes_of(&mut e, l);
    let turned = st[0].shape.as_ref().and_then(EditShape::solid).unwrap();
    assert!(
        (turned.yaw - (sd.yaw - 0.6)).abs() < 1e-6,
        "{sd:?} → {turned:?}"
    );
    assert!((turned.pitch - (sd.pitch + 0.2)).abs() < 1e-6);
    assert_eq!(steps(&e), before + 1, "one step");
    // saved and read again: still turned
    let bytes = krayumi_together::lines::encode_lines(&st);
    let back = krayumi_together::lines::decode_lines(&bytes).unwrap();
    assert_eq!(
        back[0].shape.as_ref().and_then(EditShape::solid),
        Some(turned)
    );
}

/// S18-T10: a brush with a taper draws pointed ends, with a mouse (no pressure of its own)
/// as with a pen: its first and last points light, its middle at full pressure; the end
/// tapered as the pen lifts.
#[test]
fn a_tapered_brush_draws_pointed_ends_with_a_mouse() {
    let (mut e, mut s, l) = line_layer();
    crate::shell::engine::brushes::set_taper(&mut s, 40.0);
    s.tooling.pen_input = false;
    stroke(&mut e, &mut s, &run((40.0, 100.0), (340.0, 100.0)));
    let st = lines_tool::strokes_of(&mut e, l);
    let p: Vec<f32> = st[0].pts.chunks(6).map(|c| c[2]).collect();
    let (first, last) = (p[0], p[p.len() - 1]);
    let mid = p[p.len() / 2];
    assert!(first < 0.15 && last < 0.15, "pointed: {first} … {last}");
    assert!((mid - 0.8).abs() < 0.01, "full in the middle: {mid}");
    // eased in and out, no jumps
    assert!(p.windows(2).all(|w| (w[1] - w[0]).abs() < 0.2));
    // no taper: as the mouse gave it
    let (mut e, mut s, l) = line_layer();
    stroke(&mut e, &mut s, &run((40.0, 100.0), (340.0, 100.0)));
    let st = lines_tool::strokes_of(&mut e, l);
    assert!(st[0].pts.chunks(6).all(|c| (c[2] - 0.8).abs() < 1e-4));
}

/// S18-T16: motion filtering takes a shaky line's tremor out, leaves its ends where the pen
/// put them, and is all drawn when the pen lifts (nothing left behind).
#[test]
fn motion_filtering_smooths_without_leaving_the_pen_behind() {
    let shaky: Vec<(f32, f32)> = (0..=120)
        .map(|i| {
            (
                40.0 + i as f32 * 2.5,
                100.0 + if i % 2 == 0 { 3.0 } else { -3.0 },
            )
        })
        .collect();
    let wobble = |filter: f32| {
        let (mut e, mut s, l) = line_layer();
        s.settings.motion_filter = filter;
        stroke(&mut e, &mut s, &shaky);
        let st = lines_tool::strokes_of(&mut e, l);
        let ys: Vec<(f32, f32)> = st[0].pts.chunks(6).map(|c| (c[0], c[1])).collect();
        let inner = &ys[ys.len() / 4..3 * ys.len() / 4];
        let off = inner.iter().map(|q| (q.1 - 100.0).abs()).sum::<f32>() / inner.len() as f32;
        (off, ys)
    };
    let (raw, _) = wobble(0.0);
    let (smooth, ys) = wobble(0.6);
    assert!(smooth < raw * 0.3, "the tremor: {raw} → {smooth}");
    let end = ys[ys.len() - 1];
    assert!(
        (end.0 - 340.0).abs() < 1.0,
        "drawn to where the pen lifted: {end:?}"
    );
}

/// S18-T13: a glazing brush at 50% paints one even opacity where its stroke crosses itself;
/// the same brush building up is darker there.
#[test]
fn a_glazing_brush_stays_even_where_its_stroke_crosses() {
    let cross = |glaze: bool| {
        let (mut e, mut s) = sheet();
        e.apply(&mut s, &Action::NewLayer);
        let l = e.painter.active_layer();
        e.tick(&mut s, Instant::now());
        s.set_brush_px(16.0);
        s.panel.opacity = 50.0;
        crate::shell::engine::brushes::set_glaze(&mut s, glaze);
        let mut pts = run((60.0, 150.0), (300.0, 150.0));
        pts.extend(run((300.0, 150.0), (180.0, 250.0)));
        pts.extend(run((180.0, 250.0), (180.0, 50.0)));
        stroke(&mut e, &mut s, &pts);
        let v = e.painter.layer_rgba(l);
        let a = |x: usize, y: usize| v[(y * 400 + x) * 4 + 3];
        (a(100, 150), a(180, 150))
    };
    let (once, crossed) = cross(true);
    assert!((110..=145).contains(&once), "half: {once}");
    assert!(crossed.abs_diff(once) <= 3, "even: {once} / {crossed}");
    let (_, built) = cross(false);
    assert!(built > crossed + 20, "build-up darker: {built} / {crossed}");
}
/// S18-T21/T22: a line stroke keeps the zoom it was drawn at (speeds are measured on
/// screen) and the pen's twist at each point, so it's drawn again the same; a plain one
/// keeps none.
#[test]
fn a_line_stroke_keeps_its_zoom_and_twist() {
    let (mut e, mut s, l) = line_layer();
    s.view.zoom = 2.0;
    s.tooling.twist = 30.0;
    stroke(&mut e, &mut s, &run((40.0, 100.0), (200.0, 100.0)));
    let st = lines_tool::strokes_of(&mut e, l);
    let f = st[0].feel.as_ref().expect("its feel kept");
    assert_eq!(f.zoom, 2.0);
    assert_eq!(f.twist.len(), st[0].pts.len() / 6);
    assert!(f.twist.iter().all(|t| *t == 30.0));
    assert!(f.mix.is_none());
    // at 1×, untwisted: nothing to keep
    let (mut e, mut s, l) = line_layer();
    stroke(&mut e, &mut s, &run((40.0, 100.0), (200.0, 100.0)));
    assert!(lines_tool::strokes_of(&mut e, l)[0].feel.is_none());
}

/// S18-T24: a brush with a second brush paints only where both paint (the second's own
/// spacing leaves gaps), and its strokes stay pixels.
#[test]
fn a_dual_brush_paints_where_its_second_brush_does() {
    use crate::shell::engine::brushes as br;
    let home = crate::paths::test_root().join(format!("dual-{:?}", std::thread::current().id()));
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home));
    let paint = |second: bool| {
        let (mut e, mut s) = sheet();
        e.apply(&mut s, &Action::NewLayer);
        let l = e.painter.active_layer();
        e.tick(&mut s, Instant::now());
        s.set_brush_px(14.0);
        // (a brush no other check paints with: My brushes' textures are kept app-wide)
        s.brush_id = "tanda-charcoal-04".into();
        s.set_brush_px(14.0);
        let mut t = br::texture("tanda-charcoal-04");
        t.dual_brush = second.then(|| br::DualBrush {
            id: "studio-stipple".into(),
            ..br::DualBrush::default()
        });
        assert_eq!(t.pixels_only(), second);
        br::mine::set_texture_of("tanda-charcoal-04", Some(t));
        stroke(&mut e, &mut s, &run((40.0, 150.0), (360.0, 150.0)));
        let v = e.painter.layer_rgba(l);
        (60..340)
            .filter(|&x| v[(150 * 400 + x) * 4 + 3] > 100)
            .count()
    };
    let plain = paint(false);
    let dual = paint(true);
    br::mine::set_texture_of("tanda-charcoal-04", None);
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    assert!(plain > 120, "plain: {plain}");
    assert!(dual > 5 && dual < plain * 3 / 4, "dual: {dual} of {plain}");
}

/// S20-T07: Line art on the G nib, in one click: a mouse stroke drawn short of a line comes
/// out steadied, tapered and ending on the line.
#[test]
fn line_art_preset_on_the_g_nib_gives_a_steady_tapered_joined_line() {
    let (mut e, mut s, line) = line_layer();
    s.brush_id = "aotz-007-ink-gpen".into();
    s.set_brush_px(6.0);
    s.tooling.pen_input = false;
    stroke(&mut e, &mut s, &run((200.0, 20.0), (200.0, 280.0)));
    // (the G nib swells as it's pressed: where the line's ink starts)
    let edge = (150..200).find(|&x| alpha(&e, line, x, 120) > 100).unwrap() as f32;
    assert!(e.apply(&mut s, &Action::Other("Steady preset: Line art".into())));
    assert!(s.settings.ink_snap && s.settings.smoothing.brush > 0.5);
    assert!(crate::shell::engine::brushes::taper_of(&s) > 0.0);
    // a wobbly mouse line stopping 7 px short of the line
    let wobbly: Vec<(f32, f32)> = run((40.0, 120.0), (edge - 7.0, 120.0))
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| (x, y + if i % 2 == 0 { 1.5 } else { -1.5 }))
        .collect();
    stroke(&mut e, &mut s, &wobbly);
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 2);
    let (x, _) = end_of(&list[1]);
    assert!(
        x >= edge - 1.0,
        "ends on the line: {x}, its ink from {edge}"
    );
    // steadied: the 3 px wobble is mostly gone from the kept points
    let n = list[1].pts.len() / 6;
    let ys: Vec<f32> = (n / 4..3 * n / 4).map(|i| list[1].pts[i * 6 + 1]).collect();
    let spread =
        ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
    assert!(spread < 2.0, "steadied: {spread}");
}

/// The user's report: a line at low opacity stays low, but held still till it snapped to a
/// line it came out at full strength. The stroke begun again for the shape keeps the
/// stroke's glaze (its opacity) and dual brush.
#[test]
fn a_snapped_shape_keeps_the_brushs_opacity() {
    let darkest = |e: &Engine| {
        e.painter
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0])
            .min()
            .unwrap_or(255)
    };
    let pts = run((60.0, 40.0), (80.0, 260.0));
    // drawn and lifted: faint
    let (mut e, mut s) = sheet();
    s.panel.opacity = 20.0;
    stroke(&mut e, &mut s, &pts);
    let drawn = darkest(&e);
    assert!(drawn > 150, "faint as drawn: {drawn}");
    // held still at the end till it snaps, then lifted: as faint
    let (mut e, mut s) = sheet();
    s.panel.opacity = 20.0;
    s.settings.quick_shape = true;
    at(&mut e, &mut s, Phase::Down, pts[0], 0);
    for (i, p) in pts.iter().enumerate().skip(1) {
        at(&mut e, &mut s, Phase::Move, *p, i as u32 * 8);
    }
    e.tick(
        &mut s,
        Instant::now() + std::time::Duration::from_millis(700),
    );
    assert!(e.shape.snapped, "it snapped");
    let last = *pts.last().unwrap();
    at(&mut e, &mut s, Phase::Up, last, pts.len() as u32 * 8 + 700);
    e.tick(&mut s, Instant::now());
    e.painter.flush();
    let snapped = darkest(&e);
    assert!(
        snapped > 150 && snapped.abs_diff(drawn) < 30,
        "as faint snapped: {snapped} (drawn: {drawn})"
    );
}

/// The user's report: Shift+click with the mouse draws one straight line from the last
/// stroke's end, but with the pen each line came out with a little hook at its end (the
/// pen's wobble as it lands and lifts, drawn on from the line's end held to 15°). The
/// wobble where the pen pressed paints nothing now; a real move on still carries on.
#[test]
fn a_shift_line_by_pen_has_no_hook_from_the_pens_wobble() {
    let (mut e, mut s) = sheet();
    stroke(&mut e, &mut s, &run((50.0, 150.0), (100.0, 150.0)));
    // pressed 10 px off the straight-across step: the line's end goes onto it, at y 150
    s.tooling.shift = true;
    let ink_below = |e: &Engine| {
        let l = e.painter.active_layer();
        e.painter
            .alpha_before_stroke(l, 240, 156, 262, 172)
            .iter()
            .filter(|&&a| a > 40)
            .count()
    };
    stroke(
        &mut e,
        &mut s,
        &[
            (250.0, 160.0),
            (251.0, 161.0),
            (249.0, 159.0),
            (250.0, 162.0),
            (250.0, 161.0),
        ],
    );
    let l = e.painter.active_layer();
    let line = e
        .painter
        .alpha_before_stroke(l, 150, 146, 200, 154)
        .iter()
        .filter(|&&a| a > 40)
        .count();
    assert!(line > 50, "the line from the last end: {line}");
    assert_eq!(ink_below(&e), 0, "no hook down to where the pen wobbled");
    // pressed and then drawn on, further than a wobble: the stroke carries on
    let mut on = vec![(250.0, 150.0)];
    on.extend(run((250.0, 150.0), (250.0, 200.0)).into_iter().skip(1));
    stroke(&mut e, &mut s, &on);
    assert!(ink_below(&e) > 0, "a real move on still draws");
}
