//! Check my drawing (S15-T01) through the engine: off by default, the maths checks on a
//! drawing made with the pen, the AI asked for without a key.

use std::time::Instant;

use super::*;
use super::{Phase, Sample};
use crate::state::{State, Tool};

fn sheet() -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    s.workspace = crate::state::Workspace::Draw;
    let mut e = Engine::new(800, 600);
    e.tick(&mut s, Instant::now());
    s.tool = Tool::Brush;
    s.view.zoom = 1.0;
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(4.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    (e, s)
}

fn circle(e: &mut Engine, s: &mut State, c: (f32, f32), r: f32) {
    let pt = |i: usize| {
        let a = i as f32 / 120.0 * std::f32::consts::TAU;
        (c.0 + r * a.cos(), c.1 + r * a.sin())
    };
    let at = |e: &mut Engine, s: &mut State, ph, p: (f32, f32), ms| {
        e.pointer(
            s,
            ph,
            Sample {
                x: p.0,
                y: p.1,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms,
            },
        );
    };
    at(e, s, Phase::Down, pt(0), 0);
    for i in 1..=120 {
        at(e, s, Phase::Move, pt(i), i as u32 * 8);
    }
    at(e, s, Phase::Up, pt(120), 970);
    e.tick(s, Instant::now());
}

fn act(e: &mut Engine, s: &mut State, n: &str) {
    e.apply(s, &Action::Other(n.into()));
    e.tick(s, Instant::now());
}

#[test]
fn both_checks_start_off_and_the_card_says_where_to_turn_them_on() {
    let (mut e, mut s) = sheet();
    assert!(!s.settings.check_maths && !s.settings.check_ai);
    act(&mut e, &mut s, "Check: run");
    assert!(s.check.open);
    assert!(s.check.maths.is_none() && s.check.ai.is_none());
    assert_eq!(s.check.runs, 0);
}

#[test]
fn the_maths_checks_find_a_tangent_drawn_with_the_pen() {
    let (mut e, mut s) = sheet();
    s.settings.check_maths = true;
    circle(&mut e, &mut s, (250.0, 300.0), 100.0);
    circle(&mut e, &mut s, (455.0, 300.0), 100.0);
    act(&mut e, &mut s, "Check: run");
    check::wait_for_maths(&mut e, &mut s);
    let m = s.check.maths.clone().expect("checked");
    assert!(
        m.fixes.iter().any(|f| f.check == "tangents"),
        "{:?}",
        m.fixes
    );
    assert_eq!(s.check.runs, 1);
    assert!(s.check.marks);
    // a check switched off stays quiet
    s.settings.check_off = vec!["tangents".into()];
    act(&mut e, &mut s, "Check: run");
    check::wait_for_maths(&mut e, &mut s);
    assert!(
        !s.check
            .maths
            .clone()
            .unwrap()
            .fixes
            .iter()
            .any(|f| f.check == "tangents")
    );
    act(&mut e, &mut s, "Check: close");
    assert!(!s.check.open);
}

#[test]
fn the_ai_without_a_key_says_so() {
    let (mut e, mut s) = sheet();
    s.settings.check_ai = true;
    s.check.ai_settings = Some(crate::ai::AiSettings {
        provider: crate::ai::Provider::Claude,
        ..Default::default()
    });
    act(&mut e, &mut s, "Check: run");
    match &s.check.ai {
        Some(Err(why)) => assert!(why.contains("API key"), "{why}"),
        x => panic!("{x:?}"),
    }
    assert!(!s.check.ai_busy);
}

#[test]
fn the_input_has_the_strokes_the_picture_and_the_perspective_points() {
    let (mut e, mut s) = sheet();
    circle(&mut e, &mut s, (250.0, 300.0), 100.0);
    s.tooling.guides.perspective.points = 1;
    let i = check::input(&mut e, &mut s);
    assert_eq!(i.strokes.len(), 1);
    assert!(i.strokes[0].pts.len() > 50);
    assert_eq!((i.w, i.h), (800, 600));
    assert_eq!(i.rgba.len(), 800 * 600 * 4);
    assert_eq!(i.vanishing.len(), 1);
}
