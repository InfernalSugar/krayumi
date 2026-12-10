//! Greyscale projects (S14-T19) through the engine: what's painted, pasted, converted,
//! saved, and coloured afterwards.

use std::time::Instant;

use super::greyscale::{self as gs, Greyscale};
use super::{Engine, Phase, Sample};
use crate::state::{Action, State, Tool};

fn engine() -> (Engine, State) {
    let mut s = State::demo();
    s.workspace = crate::state::Workspace::Draw;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    // (a blank canvas: the demo's drawings have colour)
    super::files::new_sized(&mut e, &mut s, 400, 300);
    e.tick(&mut s, Instant::now());
    (e, s)
}

fn at(x: f32, y: f32) -> Sample {
    Sample {
        x,
        y,
        pressure: 1.0,
        tilt: (0.0, 0.0),
        ms: 0,
    }
}

/// A fat stroke across (x0, y) → (x1, y) with the Brush in `colour`.
fn paint(e: &mut Engine, s: &mut State, colour: [f32; 4], y: f32) {
    s.colour = colour;
    s.tool = Tool::Brush;
    s.set_brush_px(40.0);
    e.tick(s, Instant::now());
    e.pointer(s, Phase::Down, at(60.0, y));
    for i in 1..=12 {
        e.pointer(s, Phase::Move, at(60.0 + i as f32 * 15.0, y));
    }
    e.pointer(s, Phase::Up, at(240.0, y));
    e.painter.flush();
    e.tick(s, Instant::now());
}

fn other(e: &mut Engine, s: &mut State, name: &str) {
    e.apply(s, &Action::Other(name.into()));
    e.tick(s, Instant::now());
}

/// The picture's pixel (flushed).
fn px(e: &mut Engine, x: u32, y: u32) -> [u8; 4] {
    e.painter.flush();
    let w = e.painter.width();
    let i = ((y * w + x) * 4) as usize;
    e.painter.rgba()[i..i + 4].try_into().unwrap()
}

fn is_grey(p: [u8; 4]) -> bool {
    p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1
}

/// The lightness the Color blend keeps and the Grayscale view shows, 0–255.
fn view_lum(p: [u8; 4]) -> f32 {
    0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32
}

#[test]
fn a_greyscale_project_only_paints_greys() {
    let (mut e, mut s) = engine();
    // nothing painted yet: on at once, nothing asked
    other(&mut e, &mut s, gs::TURN_ON);
    assert!(s.grey.on && !s.dialogs.project.grey_ask);
    // red, green, blue: each paints as its grey, green lighter than blue
    paint(&mut e, &mut s, [1.0, 0.0, 0.0, 1.0], 60.0);
    paint(&mut e, &mut s, [0.0, 0.8, 0.0, 1.0], 140.0);
    paint(&mut e, &mut s, [0.0, 0.0, 1.0, 1.0], 220.0);
    let (r, g, b) = (
        px(&mut e, 150, 60),
        px(&mut e, 150, 140),
        px(&mut e, 150, 220),
    );
    for p in [r, g, b] {
        assert!(is_grey(p) && p[3] == 255, "{p:?}");
    }
    assert!(
        g[0] > r[0] && r[0] > b[0],
        "as light as they look: {r:?} {g:?} {b:?}"
    );
    // the colour picked since is shown as its grey too (the panel, the eyedropper…)
    s.colour = [0.2, 0.5, 0.9, 1.0];
    e.tick(&mut s, Instant::now());
    assert_eq!(s.colour[0], s.colour[1]);
    // a picture imported comes in grey
    let red = [230u8, 20, 20, 255].repeat(16 * 16);
    super::tools::import_picture(&mut e, &mut s, "red", 16, 16, red);
    let f = e.float.as_ref().expect("floating");
    assert!(
        f.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2])
    );
    other(&mut e, &mut s, "Transform: commit");
    // (the pasted pixels are selected: paint goes anywhere again)
    other(&mut e, &mut s, "Deselect");
    // turned off: new paint can be coloured again, and what was painted stays grey
    other(&mut e, &mut s, gs::OFF);
    paint(&mut e, &mut s, [1.0, 0.0, 0.0, 1.0], 100.0);
    let p = px(&mut e, 150, 100);
    assert!(p[0] > p[1] + 80 && p[1] == p[2], "red again: {p:?}");
    assert!(is_grey(px(&mut e, 150, 220)));
}

#[test]
fn turning_it_on_for_a_coloured_picture_asks_and_converting_is_one_step() {
    let (mut e, mut s) = engine();
    paint(&mut e, &mut s, [0.9, 0.1, 0.1, 1.0], 100.0);
    let before = px(&mut e, 150, 100);
    assert!(!is_grey(before));
    other(&mut e, &mut s, gs::TURN_ON);
    assert!(!s.grey.on && s.dialogs.project.grey_ask, "asks first");
    // keep it: on, the picture as it was
    other(&mut e, &mut s, gs::ON);
    assert!(s.grey.on && !s.dialogs.project.grey_ask);
    assert!(!is_grey(px(&mut e, 150, 100)));
    // convert it: grey, in one step that undo takes back
    other(&mut e, &mut s, gs::OFF);
    other(&mut e, &mut s, gs::CONVERT);
    assert!(s.grey.on);
    assert!(is_grey(px(&mut e, 150, 100)));
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(
        px(&mut e, 150, 100),
        before,
        "one undo brings the colour back"
    );
}

#[test]
fn start_colouring_colours_the_values_and_keeps_them() {
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, gs::TURN_ON);
    paint(&mut e, &mut s, [0.3, 0.3, 0.3, 1.0], 60.0);
    paint(&mut e, &mut s, [0.75, 0.75, 0.75, 1.0], 160.0);
    let (dark, light) = (px(&mut e, 150, 60), px(&mut e, 150, 160));
    let layers = e.painter.layers().len();
    let depth = e.painter.undo_depth();
    other(&mut e, &mut s, &format!("{}warm-cool", gs::START_WITH));
    assert!(!s.grey.on, "greyscale off");
    // a colour map and the Colour layer on top, the Colour layer the one painted on, in
    // one undo step
    let ls = e.painter.layers();
    assert_eq!(ls.len(), layers + 2);
    let top = ls.last().unwrap();
    assert_eq!(top.props.name, gs::COLOUR_LAYER);
    assert_eq!(top.props.blend, brush::Blend::Color);
    assert_eq!(e.painter.active_layer(), top.id);
    assert_eq!(ls[ls.len() - 2].props.name, gs::MAP_LAYER);
    assert!(ls[ls.len() - 2].props.adjust.is_some());
    assert_eq!(e.painter.undo_depth(), depth + 1);
    // the map coloured the study, and the values stayed as they were
    for (y, was) in [(60, dark), (160, light)] {
        let p = px(&mut e, 150, y);
        assert!(!is_grey(p), "coloured: {p:?}");
        assert!(
            (view_lum(p) - view_lum(was)).abs() <= 2.5,
            "{p:?} was {was:?}"
        );
    }
    // any colour painted on the Colour layer: the Grayscale view is unchanged
    for c in [
        [1.0, 0.0, 0.0, 1.0],
        [0.1, 0.9, 0.2, 1.0],
        [0.2, 0.3, 1.0, 1.0],
    ] {
        paint(&mut e, &mut s, c, 60.0);
        paint(&mut e, &mut s, c, 160.0);
        for (y, was) in [(60, dark), (160, light)] {
            let p = px(&mut e, 150, y);
            assert!(
                (view_lum(p) - view_lum(was)).abs() <= 2.5,
                "{c:?}: {p:?} was {was:?}"
            );
        }
    }
}

#[test]
fn the_setting_is_saved_with_the_project_and_a_new_project_can_start_grey() {
    let d = crate::paths::test_root().join("greyscale");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, gs::TURN_ON);
    other(&mut e, &mut s, &format!("{}5", gs::STEPS));
    let out = d.join("values.ppstudio");
    assert!(
        super::files::save_to(&mut e, &mut s, &out),
        "{}",
        s.project.note
    );
    let (mut e2, mut s2) = engine();
    assert!(super::files::open_path(&mut e2, &mut s2, &out));
    assert_eq!(s2.grey, Greyscale { on: true, steps: 5 });
    assert!(e2.greyscale);
    // a new project: as asked (the Value study template asks for grey)
    let study = crate::shell::home::TEMPLATES
        .iter()
        .find(|t| t.grey)
        .expect("a value study template");
    e2.apply(&mut s2, &crate::shell::home::new_action(320, 200, 12));
    e2.tick(&mut s2, Instant::now());
    assert!(!s2.grey.on, "a new project starts in colour");
    e2.apply(&mut s2, &study.action());
    e2.tick(&mut s2, Instant::now());
    assert!(s2.grey.on, "the value study starts grey");
}

#[test]
fn a_palette_colour_changed_everywhere_goes_down_grey() {
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, gs::TURN_ON);
    // (solid grey pixels: the pencil's paint is never quite solid)
    assert!(e.painter.set_pixels(
        &[(100, 100)],
        8,
        brush::pixel::PixelPaint::Colour([128, 128, 128])
    ));
    // the layer's own colour where the paint is solid
    let layer = |e: &Engine| e.painter.layer_rgba(e.painter.active_layer());
    let solid = |px: &[u8]| -> Option<[u8; 4]> {
        px.as_chunks::<4>().0.iter().find(|p| p[3] == 255).copied()
    };
    let was = solid(&layer(&e)).expect("solid paint");
    let from = [was[0], was[1], was[2]];
    let n = super::linked::relink(&mut e, &mut s, &[(from, [230, 30, 30])]).unwrap();
    assert!(n > 0);
    let now = solid(&layer(&e)).unwrap();
    assert!(is_grey(now) && now != was, "changed, and grey: {now:?}");
}
