//! Change the past (S15-T05): the Strokes tab's list, its changes (one undo step each,
//! later strokes kept exactly), strokes made plain pixels, and its speed on a 4K layer.

use std::time::Instant;

use super::tools::lines_tool;
use super::*;
use super::{Phase, Sample};
use crate::state::{State, Tool};

fn sheet(w: u32, h: u32) -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    s.workspace = crate::state::Workspace::Draw;
    let mut e = Engine::new(w, h);
    e.tick(&mut s, Instant::now());
    s.tool = Tool::Brush;
    s.view.zoom = 1.0;
    s.settings.editable_strokes = 2000;
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    s.tooling.history_tab = 1;
    (e, s)
}

fn at(e: &mut Engine, s: &mut State, phase: Phase, (x, y): (f32, f32), ms: u32) {
    e.pointer(
        s,
        phase,
        Sample {
            x,
            y,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms,
        },
    );
}

fn stroke(e: &mut Engine, s: &mut State, a: (f32, f32), b: (f32, f32)) {
    let n = ((b.0 - a.0).hypot(b.1 - a.1) / 3.0).ceil().max(1.0) as usize;
    let pts: Vec<(f32, f32)> = (0..=n)
        .map(|i| {
            let f = i as f32 / n as f32;
            (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
        })
        .collect();
    at(e, s, Phase::Down, pts[0], 0);
    for (i, &p) in pts.iter().enumerate().skip(1) {
        at(e, s, Phase::Move, p, i as u32 * 8);
    }
    at(e, s, Phase::Up, *pts.last().unwrap(), pts.len() as u32 * 8);
    e.tick(s, Instant::now());
    e.painter.flush();
}

fn act(e: &mut Engine, s: &mut State, name: &str) {
    e.apply(s, &Action::Other(name.into()));
    e.tick(s, Instant::now());
    e.painter.flush();
}

fn rgba(e: &Engine) -> Vec<u8> {
    let l = e.painter.active_layer();
    e.painter.drawing_rgba(e.painter.layer_drawing(l))
}

fn px(e: &Engine, x: usize, y: usize) -> [u8; 4] {
    let w = e.painter.width() as usize;
    let v = rgba(e);
    let i = (y * w + x) * 4;
    [v[i], v[i + 1], v[i + 2], v[i + 3]]
}

fn steps(e: &Engine) -> usize {
    e.painter.history_steps().0.len()
}

/// Three strokes: a horizontal one, then two crossing it.
fn three() -> (Engine, State) {
    let (mut e, mut s) = sheet(400, 300);
    stroke(&mut e, &mut s, (40.0, 150.0), (360.0, 150.0));
    stroke(&mut e, &mut s, (100.0, 40.0), (100.0, 260.0));
    stroke(&mut e, &mut s, (300.0, 40.0), (300.0, 260.0));
    (e, s)
}

#[test]
fn the_strokes_tab_lists_the_layers_strokes_oldest_first() {
    let (e, s) = three();
    let v = &s.tooling.past;
    assert_eq!(v.why_not, None);
    assert_eq!(v.rows.len(), 3);
    assert!(
        v.rows[0].path.iter().all(|p| (p.1 - 0.5).abs() < 0.02),
        "flat"
    );
    assert!(
        v.rows[1].path.iter().all(|p| (p.0 - 0.5).abs() < 0.02),
        "upright"
    );
    assert_eq!(v.rows[0].opacity, 1.0);
    assert_eq!(v.baked, 0);
    let _ = e;
}

#[test]
fn recolouring_an_old_stroke_keeps_the_later_ones_on_top() {
    let (mut e, mut s) = three();
    let first = s.tooling.past.rows[0].id.clone();
    let before = rgba(&e);
    let n = steps(&e);
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    assert_eq!(s.tooling.past.picked.as_deref(), Some(first.as_str()));
    assert!(s.tooling.line_sel.is_some(), "the canvas marks it");
    s.colour = [1.0, 0.0, 0.0, 1.0];
    act(&mut e, &mut s, "Past: colour");
    assert_eq!(steps(&e), n + 1, "one step");
    let p = px(&e, 200, 150);
    assert!(
        p[0] > 200 && p[1] < 40 && p[3] > 200,
        "the first stroke is red: {p:?}"
    );
    let x = px(&e, 100, 150);
    assert!(
        x[0] < 40 && x[3] > 200,
        "the later stroke still crosses over it: {x:?}"
    );
    assert_eq!(
        px(&e, 100, 60),
        [0, 0, 0, px(&e, 100, 60)[3]],
        "the later stroke as it was"
    );
    // undo puts every pixel back
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    e.painter.flush();
    assert!(rgba(&e) == before, "undone exactly");
}

#[test]
fn a_change_and_its_undoing_give_the_same_pixels_back() {
    let (mut e, mut s) = three();
    let before = rgba(&e);
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    s.colour = [0.0, 0.4, 1.0, 1.0];
    act(&mut e, &mut s, "Past: colour");
    assert!(rgba(&e) != before);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    act(&mut e, &mut s, "Past: colour");
    assert!(rgba(&e) == before, "drawn again exactly as it was painted");
}

#[test]
fn slider_moves_are_one_step_and_size_opacity_and_pressure_change() {
    let (mut e, mut s) = three();
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    let n = steps(&e);
    let w0 = s.tooling.past.rows[0].px;
    for v in [1.5, 2.0, 3.0] {
        act(&mut e, &mut s, &format!("Past: size {v}"));
    }
    assert_eq!(steps(&e), n + 1, "a drag is one step");
    assert!(s.tooling.past.rows[0].px > w0 * 1.5, "bigger");
    assert!(
        px(&e, 200, 150 + (w0 as usize)).max_alpha() > 0,
        "wider on the canvas"
    );
    act(&mut e, &mut s, "Past: opacity 0.5");
    assert_eq!(s.tooling.past.rows[0].opacity, 0.5);
    assert_eq!(steps(&e), n + 2, "another kind: another step");
    let a = px(&e, 200, 150)[3];
    act(&mut e, &mut s, "Past: pressure 3");
    assert!((s.tooling.past.pressure - 3.0).abs() < 1e-3);
    assert!(px(&e, 200, 150)[3] <= a, "lighter");
    // (pressure is changed from the stroke as drawn, not from its last move)
    act(&mut e, &mut s, "Past: pressure 1");
    let l = e.painter.active_layer();
    let list = lines_tool::strokes_of(&mut e, l);
    assert!(
        (list[0].pts[2] - 0.8).abs() < 0.05,
        "back to as drawn: {}",
        list[0].pts[2]
    );
}

trait MaxAlpha {
    fn max_alpha(&self) -> u8;
}
impl MaxAlpha for [u8; 4] {
    fn max_alpha(&self) -> u8 {
        self[3]
    }
}

#[test]
fn deleting_an_old_stroke_leaves_the_others() {
    let (mut e, mut s) = three();
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    act(&mut e, &mut s, "Past: delete");
    assert_eq!(px(&e, 200, 150)[3], 0, "gone");
    assert!(px(&e, 100, 150)[3] > 200, "the crossing stroke still there");
    assert_eq!(s.tooling.past.rows.len(), 2);
    assert_eq!(s.tooling.past.picked, None);
}

/// The layer made lighter (Adjust the layer › Colour, applied): a filter over its strokes.
fn filtered(e: &mut Engine, s: &mut State) {
    act(e, s, super::adjust::OPEN);
    if let Some(a) = s.adjust.as_mut() {
        a.kind = 0;
        a.brightness = 0.4;
    }
    act(e, s, super::adjust::APPLY);
}

#[test]
fn a_filter_over_strokes_makes_them_plain_pixels_and_says_so() {
    let (mut e, mut s) = three();
    // (a filter changes the strokes' own pixels: they can't stay editable)
    filtered(&mut e, &mut s);
    let v = &s.tooling.past;
    let n = v.baked;
    assert!(n >= 1, "said: {n}");
    assert!(
        v.rows.len() + n == 3,
        "the rest still listed: {} + {n}",
        v.rows.len()
    );
    // undone, they're editable again
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.tooling.past.baked, 0);
    assert_eq!(s.tooling.past.rows.len(), 3);
}

#[test]
fn says_why_when_strokes_arent_kept() {
    let (mut e, mut s) = sheet(300, 200);
    s.settings.editable_strokes = 0;
    stroke(&mut e, &mut s, (20.0, 100.0), (280.0, 100.0));
    let why = s.tooling.past.why_not.clone().expect("a reason");
    assert!(why.contains("Settings"), "{why}");
    s.tooling.history_tab = 0;
    e.tick(&mut s, Instant::now());
}

/// The issue's bar: recolouring a stroke drawn 200 strokes ago on a 4K layer updates in
/// under a second, every later stroke exactly as drawn.
#[test]
fn recolouring_a_stroke_200_strokes_back_on_a_4k_layer_is_quick() {
    let (mut e, mut s) = sheet(3840, 2160);
    s.tooling.history_tab = 0;
    // a long first stroke across the picture, then 200 short ones, many over it
    stroke(&mut e, &mut s, (100.0, 1080.0), (3700.0, 1080.0));
    for i in 0..200 {
        let x = 120.0 + (i as f32 * 17.3) % 3600.0;
        let y = 900.0 + (i as f32 * 37.1) % 360.0;
        stroke(&mut e, &mut s, (x, y), (x + 40.0, y + 120.0));
    }
    s.tooling.history_tab = 1;
    e.tick(&mut s, Instant::now());
    assert_eq!(s.tooling.past.rows.len(), 201);
    let before = rgba(&e);
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    s.colour = [1.0, 0.0, 0.0, 1.0];
    let t = Instant::now();
    e.apply(&mut s, &Action::Other("Past: colour".into()));
    e.painter.flush();
    let took = t.elapsed();
    let bar = if cfg!(debug_assertions) { 20.0 } else { 1.0 };
    assert!(took.as_secs_f64() < bar, "took {took:?}");
    eprintln!("recolour 200 back on 4K: {took:?}");
    s.colour = [0.0, 0.0, 0.0, 1.0];
    e.apply(&mut s, &Action::Other("Past: colour".into()));
    e.painter.flush();
    assert!(rgba(&e) == before, "the later strokes exactly as drawn");
}

#[test]
fn the_plain_pixels_note_stays_after_later_steps() {
    let (mut e, mut s) = three();
    filtered(&mut e, &mut s);
    let n = s.tooling.past.baked;
    assert!(n >= 1);
    s.tool = Tool::Brush;
    s.colour = [0.0, 0.0, 0.0, 1.0];
    stroke(&mut e, &mut s, (20.0, 280.0), (380.0, 280.0));
    assert_eq!(
        s.tooling.past.baked, n,
        "still counted after another stroke"
    );
}

#[test]
fn pressure_keeps_a_move_made_since_the_pick() {
    let (mut e, mut s) = three();
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    // moved with Select line's arrow-key nudge after it was picked
    act(&mut e, &mut s, "Lines: nudge 0 20");
    let l = e.painter.active_layer();
    let y0 = lines_tool::strokes_of(&mut e, l)
        .into_iter()
        .find(|x| x.id == first)
        .unwrap()
        .pts[1];
    act(&mut e, &mut s, "Past: pressure 2");
    let x = lines_tool::strokes_of(&mut e, l)
        .into_iter()
        .find(|x| x.id == first)
        .unwrap();
    assert_eq!(x.pts[1], y0, "still where it was moved to");
    assert!((x.pts[2] - 0.8f32.powf(2.0)).abs() < 0.05, "{}", x.pts[2]);
}

#[test]
fn after_undo_a_slider_move_is_a_step_of_its_own() {
    let (mut e, mut s) = three();
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    let n = steps(&e);
    act(&mut e, &mut s, "Past: size 2");
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(steps(&e), n);
    act(&mut e, &mut s, "Past: size 3");
    assert_eq!(steps(&e), n + 1, "not joined into the step before");
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(steps(&e), n, "the third stroke is still there");
    assert_eq!(s.tooling.past.rows.len(), 3);
}

#[test]
fn a_locked_layers_strokes_arent_changed() {
    let (mut e, mut s) = three();
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    let l = e.painter.active_layer();
    let mut props = e
        .painter
        .layers()
        .iter()
        .find(|x| x.id == l)
        .unwrap()
        .props
        .clone();
    props.locked = true;
    e.painter.set_layer_props(l, props, false);
    e.tick(&mut s, Instant::now());
    let n = steps(&e);
    act(&mut e, &mut s, "Past: delete");
    assert_eq!(steps(&e), n, "nothing changed");
    assert!(s.tooling.past.why_not.is_some());
}

#[test]
fn a_fill_goes_under_the_strokes_and_they_stay_editable() {
    let (mut e, mut s) = three();
    s.tool = Tool::Fill;
    s.colour = [0.0, 0.8, 0.0, 1.0];
    at(&mut e, &mut s, Phase::Down, (200.0, 60.0), 0);
    at(&mut e, &mut s, Phase::Up, (200.0, 60.0), 10);
    e.tick(&mut s, Instant::now());
    e.painter.flush();
    assert_eq!(s.tooling.past.baked, 0, "none made plain pixels");
    assert_eq!(s.tooling.past.rows.len(), 3, "all still editable");
    assert!(px(&e, 200, 60)[1] > 150, "filled");
    // a stroke recoloured afterwards: the fill stays, under it
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    s.colour = [1.0, 0.0, 0.0, 1.0];
    act(&mut e, &mut s, "Past: colour");
    assert!(px(&e, 200, 60)[1] > 150, "the fill kept");
}

#[test]
fn moving_the_layer_takes_its_strokes_along_and_they_stay_editable() {
    let (mut e, mut s) = three();
    let layer = e.painter.active_layer();
    let d = e.painter.layer_drawing(layer);
    let before = lines_tool::strokes_of_drawing(&mut e, d);
    // the whole layer moved 30 across, 20 down with the Transform tool
    s.tool = Tool::Transform;
    act(&mut e, &mut s, "Transform");
    at(&mut e, &mut s, Phase::Down, (200.0, 150.0), 0);
    at(&mut e, &mut s, Phase::Move, (215.0, 160.0), 10);
    at(&mut e, &mut s, Phase::Move, (230.0, 170.0), 20);
    at(&mut e, &mut s, Phase::Up, (230.0, 170.0), 30);
    act(&mut e, &mut s, "Transform: commit");
    s.tool = Tool::Brush;
    e.tick(&mut s, Instant::now());
    e.painter.flush();
    // still three editable strokes, none made plain pixels, each moved by (30, 20)
    assert_eq!(s.tooling.past.baked, 0, "none made plain pixels");
    assert_eq!(s.tooling.past.rows.len(), 3);
    let d = e.painter.layer_drawing(layer);
    let after = lines_tool::strokes_of_drawing(&mut e, d);
    assert_eq!(after.len(), 3);
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(a.id, b.id);
        assert!(
            (a.pts[0] - b.pts[0] - 30.0).abs() < 0.5 && (a.pts[1] - b.pts[1] - 20.0).abs() < 0.5
        );
    }
    // the picture moved: the long line now at y 170, nothing left at 150
    assert!(px(&e, 250, 170)[3] > 200);
    assert_eq!(px(&e, 250, 150)[3], 0);
    // and they can still be changed: deleted, the line's gone, the others stay
    let first = s.tooling.past.rows[0].id.clone();
    act(&mut e, &mut s, &format!("Past: pick {first}"));
    act(&mut e, &mut s, "Past: delete");
    assert_eq!(px(&e, 250, 170)[3], 0);
    assert!(
        px(&e, 130, 100)[3] > 200,
        "an upright line, moved, still there"
    );
    // undone twice: back where it was, all editable
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    e.painter.flush();
    assert!(px(&e, 250, 150)[3] > 200, "the move undone");
    assert_eq!(s.tooling.past.rows.len(), 3);
    assert_eq!(lines_tool::strokes_of_drawing(&mut e, d), before);
}
