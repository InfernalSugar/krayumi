//! Normal maps (S14-T13) through the engine: a layer made, painted, made from the
//! picture, left out of the picture's exports and saved beside them, kept with the project.

use std::time::Instant;

use brush::normal as bn;

use super::normal_map as nm;
use super::{Engine, Phase, Sample};
use crate::state::{Action, State, Tool};

fn engine() -> (Engine, State) {
    let mut s = State::demo();
    s.workspace = crate::state::Workspace::Draw;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    super::files::new_sized(&mut e, &mut s, 200, 160);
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

fn other(e: &mut Engine, s: &mut State, name: &str) {
    e.apply(s, &Action::Other(name.into()));
    e.tick(s, Instant::now());
}

/// A red disc on the first layer (solid pixels), r 50 round (100, 80).
fn disc(e: &mut Engine, s: &mut State) {
    let pts: Vec<(i32, i32)> = (0..160)
        .flat_map(|y| (0..200).map(move |x| (x, y)))
        .filter(|&(x, y)| ((x - 100) * (x - 100) + (y - 80) * (y - 80)) <= 50 * 50)
        .collect();
    assert!(
        e.painter
            .set_pixels(&pts, 1, brush::pixel::PixelPaint::Colour([210, 40, 40]))
    );
    e.tick(s, Instant::now());
}

fn normal_at(e: &Engine, id: u32, x: usize, y: usize) -> ([f32; 3], u8) {
    let w = e.painter.width() as usize;
    let l = e.painter.layer_rgba(id);
    let i = (y * w + x) * 4;
    (bn::decode([l[i], l[i + 1], l[i + 2]]), l[i + 3])
}

#[test]
fn a_new_normal_map_layer_is_flat_where_the_picture_is_painted_in_one_step() {
    let (mut e, mut s) = engine();
    disc(&mut e, &mut s);
    let depth = e.painter.undo_depth();
    other(&mut e, &mut s, nm::NEW);
    let id = e.painter.active_layer();
    assert_eq!(s.normals.layers, vec![id]);
    assert_eq!(e.painter.undo_depth(), depth + 1, "one step");
    let (n, a) = normal_at(&e, id, 100, 80);
    assert_eq!(a, 255);
    assert!(n[2] > 0.99, "flat: {n:?}");
    assert_eq!(normal_at(&e, id, 5, 5).1, 0, "nothing outside the picture");
}

#[test]
fn the_brush_paints_normals_on_a_normal_map_layer() {
    let (mut e, mut s) = engine();
    disc(&mut e, &mut s);
    other(&mut e, &mut s, nm::NEW);
    let id = e.painter.active_layer();
    other(&mut e, &mut s, &format!("{}direction", nm::MODE));
    other(&mut e, &mut s, &format!("{}1", nm::STRENGTH));
    s.tool = Tool::Brush;
    s.set_brush_px(24.0);
    e.tick(&mut s, Instant::now());
    // drawn to the right: faces right
    e.pointer(&mut s, Phase::Down, at(70.0, 60.0));
    for i in 1..=12 {
        e.pointer(&mut s, Phase::Move, at(70.0 + i as f32 * 5.0, 60.0));
    }
    e.pointer(&mut s, Phase::Up, at(130.0, 60.0));
    let (n, _) = normal_at(&e, id, 110, 60);
    assert!(n[0] > 0.4 && n[1].abs() < 0.15, "faces right: {n:?}");
    // drawn up the screen: faces up (green up)
    e.pointer(&mut s, Phase::Down, at(100.0, 120.0));
    for i in 1..=10 {
        e.pointer(&mut s, Phase::Move, at(100.0, 120.0 - i as f32 * 4.0));
    }
    e.pointer(&mut s, Phase::Up, at(100.0, 80.0));
    let (n, _) = normal_at(&e, id, 100, 100);
    assert!(n[1] > 0.4, "faces up: {n:?}");
    // one undo takes the last stroke back, not the first
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert!(normal_at(&e, id, 100, 100).0[2] > 0.99);
    assert!(normal_at(&e, id, 110, 60).0[0] > 0.4);
    // a plain layer: the Brush paints colour as ever
    assert!(!nm::takes(&e, &{
        let mut t = s.clone();
        t.tool = Tool::Eraser;
        t
    }));
}

#[test]
fn made_from_the_shape_the_disc_faces_out_and_normalise_tidies() {
    let (mut e, mut s) = engine();
    disc(&mut e, &mut s);
    other(&mut e, &mut s, nm::NEW);
    let id = e.painter.active_layer();
    let depth = e.painter.undo_depth();
    other(&mut e, &mut s, nm::FROM_SHAPE);
    assert_eq!(e.painter.undo_depth(), depth + 1);
    assert!(
        normal_at(&e, id, 146, 80).0[0] > 0.15,
        "right edge faces right"
    );
    assert!(
        normal_at(&e, id, 54, 80).0[0] < -0.15,
        "left edge faces left"
    );
    assert!(normal_at(&e, id, 100, 34).0[1] > 0.15, "top edge faces up");
    other(&mut e, &mut s, nm::FROM_HEIGHT);
    // normalise: after a from-scratch map, nothing much to do; still one step if any
    let before = e.painter.undo_depth();
    other(&mut e, &mut s, nm::NORMALISE);
    assert!(e.painter.undo_depth() <= before + 1);
}

#[test]
fn exports_leave_it_out_of_the_picture_and_save_it_beside() {
    let d = crate::paths::test_root().join("normal-map");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (mut e, mut s) = engine();
    disc(&mut e, &mut s);
    other(&mut e, &mut s, nm::NEW);
    let id = e.painter.active_layer();
    other(&mut e, &mut s, nm::FROM_SHAPE);
    assert!(super::export::hidden_for(&s, 0, None).contains(&id));
    // the picture without it: red; the normal map alone: blue-ish normals
    let (colour, normal) = nm::pictures(&mut e, &s, 1);
    let i = (80 * 200 + 100) * 4;
    assert!(
        colour[i] > 180 && colour[i + 2] < 80,
        "{:?}",
        &colour[i..i + 4]
    );
    assert!(normal[i + 2] > 200 && normal[i + 3] == 255);
    let out = nm::beside(&d.join("hero.png"));
    nm::save_png(&mut e, &s, &out).unwrap();
    let img = image::open(&out).unwrap().to_rgba8();
    assert_eq!(img.dimensions(), (200, 160));
    assert!(img.get_pixel(100, 80)[2] > 200);
    // a sprite sheet: its normal sheet beside it
    let sheet = d.join("hero sheet.png");
    super::pixel_art::sprite_sheet(&mut e, &s, &sheet, 1).unwrap();
    assert!(nm::beside(&sheet).exists());
    let a = image::open(&sheet).unwrap().to_rgba8();
    let b = image::open(nm::beside(&sheet)).unwrap().to_rgba8();
    assert_eq!(a.dimensions(), b.dimensions());
    assert!(a.get_pixel(100, 80)[0] > 180, "the sheet is the picture");
    assert!(b.get_pixel(100, 80)[2] > 200, "the normal sheet is normals");
}

#[test]
fn the_layers_and_settings_are_kept_with_the_project() {
    let d = crate::paths::test_root().join("normal-map-save");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (mut e, mut s) = engine();
    disc(&mut e, &mut s);
    other(&mut e, &mut s, nm::NEW);
    other(&mut e, &mut s, &format!("{}flat", nm::MODE));
    let out = d.join("lit.ppstudio");
    assert!(
        super::files::save_to(&mut e, &mut s, &out),
        "{}",
        s.project.note
    );
    let (mut e2, mut s2) = engine();
    assert!(super::files::open_path(&mut e2, &mut s2, &out));
    assert_eq!(s2.normals.layers.len(), 1);
    assert_eq!(s2.normals.mode, nm::Mode::Flat);
    let id = s2.normals.layers[0];
    assert_eq!(
        e2.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .name,
        "Normal map"
    );
    // the window opens on it with its pictures
    other(&mut e2, &mut s2, nm::OPEN);
    let ui = s2.normal_ui.as_ref().unwrap();
    assert!(ui.w > 0 && ui.colour.len() == (ui.w * ui.h * 4) as usize);
    other(&mut e2, &mut s2, nm::CLOSE);
    assert!(s2.normal_ui.is_none());
}
