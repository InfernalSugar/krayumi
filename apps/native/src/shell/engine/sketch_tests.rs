//! The sketchbook (S15-T14) through the engine: made new, painted anywhere (far away and
//! at negative places), shown through its own view, panned and zoomed by the canvas's
//! gestures, undone, saved with only its drawn tiles and opened again, framed, exported
//! and sent to a project.

use std::time::Instant;

use super::*;
use super::{Phase, Sample};
use crate::state::{State, Tool};

const W: u32 = 400;
const H: u32 = 300;

fn sketchbook() -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    let mut e = Engine::new(1920, 1080);
    e.tick(&mut s, Instant::now());
    e.apply(&mut s, &Action::File(sketch::NEW.into()));
    e.tick(&mut s, Instant::now());
    assert!(e.sketch.is_some() && s.sketch.on, "a sketchbook");
    s.tool = Tool::Brush;
    s.settings.quick_shape = false;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = false;
    s.settings.editable_strokes = 0;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    // (the card's size: the view knows it from the first picture)
    let _ = sketch::picture(&mut e, &mut s, W, H);
    (e, s)
}

/// A stroke through card-picture points (the view turns them into sketchbook points).
fn stroke(e: &mut Engine, s: &mut State, a: (f32, f32), b: (f32, f32)) {
    let n = 40;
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
    at(e, s, Phase::Down, a, 0);
    for i in 1..=n {
        let k = i as f32 / n as f32;
        at(
            e,
            s,
            Phase::Move,
            (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k),
            i * 8,
        );
    }
    at(e, s, Phase::Up, b, n * 8 + 8);
    e.tick(s, Instant::now());
}

/// The card's picture now (None: unchanged), as a Vec.
fn pic(e: &mut Engine, s: &mut State) -> Option<Vec<u8>> {
    sketch::picture(e, s, W, H).map(<[u8]>::to_vec)
}

fn inked(px: &[u8]) -> usize {
    px.chunks(4).filter(|p| p[0] < 128).count()
}

#[test]
fn a_new_sketchbook_paints_anywhere_and_shows_it() {
    let (mut e, mut s) = sketchbook();
    assert_eq!(s.project.name, "Untitled sketchbook");
    let blank = pic(&mut e, &mut s).unwrap_or_else(|| vec![255; (W * H * 4) as usize]);
    assert_eq!(inked(&blank), 0);
    // across the middle of the card: the page's (0, 0) is there
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    let p = pic(&mut e, &mut s).expect("changed");
    assert!(inked(&p) > 300, "the stroke shows: {}", inked(&p));
    // it's at negative places: the left half of the card is x < 0
    assert!(e.painter.painted_keys().iter().any(|k| k.0 < 0));
    // nothing changed: nothing to send up again
    assert!(pic(&mut e, &mut s).is_none());
    // undo takes it away
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(inked(&pic(&mut e, &mut s).unwrap()), 0);
}

#[test]
fn the_canvas_gestures_pan_and_zoom_the_page() {
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (150.0, 150.0), (250.0, 150.0));
    // the canvas's view zoomed 2× about the card's middle, then panned (as the wheel and
    // the hand do): taken into the sketchbook's view, the canvas's back to 1:1
    s.view.zoom = 2.0;
    let _ = pic(&mut e, &mut s);
    assert!((s.sketch.zoom - 2.0).abs() < 1e-4, "{}", s.sketch.zoom);
    assert_eq!(s.view.zoom, 1.0);
    s.view.pan = (100.0, 0.0);
    let _ = pic(&mut e, &mut s);
    assert!((s.sketch.cx - -50.0).abs() < 1e-3, "{}", s.sketch.cx);
    assert_eq!(s.view.pan, (0.0, 0.0));
    // painting now lands where the pen is on the zoomed, panned page
    stroke(&mut e, &mut s, (200.0, 250.0), (210.0, 250.0));
    let far = e
        .painter
        .painted_keys()
        .into_iter()
        .map(|k| k.1)
        .max()
        .unwrap();
    assert!(far >= 0, "under the first stroke");
    // fit all, then 100 %
    e.apply(&mut s, &Action::Other("Sketch: fit".into()));
    let _ = pic(&mut e, &mut s);
    assert!(s.sketch.zoom > 1.0);
    e.apply(&mut s, &Action::Other("Sketch: 100".into()));
    let _ = pic(&mut e, &mut s);
    assert!((s.sketch.zoom - 1.0).abs() < 1e-4);
}

#[test]
fn drawings_far_apart_and_the_zoom_range() {
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (180.0, 140.0), (220.0, 160.0));
    // 30,000 px away (at 1 % that's 300 screen px: inside the 400 px card)
    if let Some(sk) = e.sketch.as_mut() {
        sk.view.cx = 30_000.0;
        sk.view.cy = -10_000.0;
    }
    stroke(&mut e, &mut s, (180.0, 140.0), (220.0, 160.0));
    let keys = e.painter.painted_keys();
    assert!(keys.iter().any(|k| k.0 > 400) && keys.iter().any(|k| k.0 < 10));
    // fit all shows both, far out
    e.apply(&mut s, &Action::Other("Sketch: fit".into()));
    let p = pic(&mut e, &mut s).unwrap();
    assert!(s.sketch.zoom < 0.02, "{}", s.sketch.zoom);
    let specks = p.chunks(4).filter(|q| q[..3] != [255, 255, 255]).count();
    assert!(specks >= 2, "both show as specks: {specks}");
    // the zoom stops at 1 % and 6400 %
    for _ in 0..30 {
        e.apply(&mut s, &Action::Other("Sketch: out".into()));
    }
    let _ = pic(&mut e, &mut s);
    assert!((s.sketch.zoom - viewport::ZOOM_MIN).abs() < 1e-6);
    for _ in 0..40 {
        e.apply(&mut s, &Action::Other("Sketch: in".into()));
    }
    let _ = pic(&mut e, &mut s);
    assert!((s.sketch.zoom - viewport::ZOOM_MAX).abs() < 1e-6);
}

#[test]
fn hiding_a_layer_shows_everywhere() {
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    let _ = pic(&mut e, &mut s);
    let id = e.painter.active_layer();
    let mut props = e.painter.layers()[0].props.clone();
    props.visible = false;
    e.painter.set_layer_props(id, props, false);
    assert_eq!(inked(&pic(&mut e, &mut s).unwrap()), 0);
}

#[test]
fn tools_that_need_edges_say_so() {
    let (mut e, mut s) = sketchbook();
    s.tool = Tool::Fill;
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    assert!(e.painter.painted_keys().is_empty());
    assert!(s.project.note.contains("sketchbook"), "{}", s.project.note);
}

/// The issue's bar: saving costs only the drawn tiles.
#[test]
fn saved_with_only_its_drawn_tiles_and_opened_again() {
    let d = crate::paths::test_root().join("sketch-save");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("ideas.krsketch");
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (180.0, 140.0), (220.0, 160.0));
    e.apply(&mut s, &Action::NewLayer);
    if let Some(sk) = e.sketch.as_mut() {
        sk.view.cx = -400_000.0;
        sk.view.cy = 250_000.0;
    }
    stroke(&mut e, &mut s, (180.0, 140.0), (220.0, 160.0));
    let tiles = e.painter.painted_keys().len();
    files::start_save(&mut e, &mut s, &path, None);
    assert!(!s.project.unsaved, "{}", s.project.note);
    assert_eq!(s.project.path.as_deref(), Some(path.as_path()));
    let bytes = std::fs::metadata(&path).unwrap().len();
    // a handful of tiles, 800,000 px apart: a small file (its tiles, nothing between)
    assert!(tiles < 20, "{tiles}");
    assert!(bytes < 200_000, "{bytes} bytes for {tiles} tiles");
    let before = pic(&mut e, &mut s).unwrap_or_default();
    let painted = {
        let mut k = e.painter.painted_keys();
        k.sort();
        k
    };
    // opened in another engine: the same layers, tiles, view
    let mut s2 = State::demo();
    s2.sheet.demo = false;
    let mut e2 = Engine::new(1920, 1080);
    e2.tick(&mut s2, Instant::now());
    assert!(
        files::open_path(&mut e2, &mut s2, &path),
        "{}",
        s2.project.note
    );
    e2.tick(&mut s2, Instant::now());
    assert!(e2.sketch.is_some() && s2.sketch.on);
    assert_eq!(e2.painter.layers().len(), 2);
    let mut k2 = e2.painter.painted_keys();
    k2.sort();
    assert_eq!(k2, painted);
    assert_eq!(s2.project.name, "ideas");
    assert!(!s2.project.unsaved);
    let after = pic(&mut e2, &mut s2).unwrap();
    if !before.is_empty() {
        assert_eq!(inked(&after), inked(&before), "the same view");
    }
}

#[test]
fn a_frame_exports_and_goes_to_a_project_with_its_layers() {
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (150.0, 150.0), (250.0, 150.0));
    e.apply(&mut s, &Action::NewLayer);
    stroke(&mut e, &mut s, (200.0, 100.0), (200.0, 200.0));
    // framing: a drag over the card picks the area (not paint)
    e.apply(&mut s, &Action::Other("Sketch: frame".into()));
    assert!(s.sketch.framing);
    let before = e.painter.painted_keys().len();
    stroke(&mut e, &mut s, (140.0, 90.0), (260.0, 210.0));
    assert_eq!(e.painter.painted_keys().len(), before, "no paint");
    let f = s.sketch.frame.expect("a frame");
    assert!(
        (f.2 - f.0 - 120.0).abs() < 1.0 && (f.3 - f.1 - 120.0).abs() < 1.0,
        "{f:?}"
    );
    let (w, h, px) = sketch::compose_area(&e, f).unwrap();
    assert_eq!((w, h), (120, 120));
    assert!(inked(&px) > 100);
    let d = crate::paths::test_root().join("sketch-frame");
    std::fs::create_dir_all(&d).unwrap();
    let png = d.join("frame.png");
    sketch::export_png(&e, f, &png).unwrap();
    assert_eq!(image::image_dimensions(&png).unwrap(), (120, 120));
    let p = sketch::send_to_project(&e, &s, f).unwrap();
    let proj = ppstudio::Project::open(&p).unwrap();
    assert_eq!(proj.manifest.layers.len(), 2, "its layers kept");
    assert_eq!(
        (proj.manifest.canvas.width, proj.manifest.canvas.height),
        (120, 120)
    );
    // Send asks for a new tab that opens it
    e.apply(&mut s, &Action::Other("Sketch: send".into()));
    assert!(s.tabs.open_after.is_some());
    assert_eq!(s.tabs.ask, Some(crate::shell::tabs_ui::TabAsk::New));
    // and that tab opens it as an untitled project
    let mut s3 = State::demo();
    s3.sheet.demo = false;
    s3.tabs.open_after = s.tabs.open_after.clone();
    let mut e3 = Engine::new(1920, 1080);
    e3.tick(&mut s3, Instant::now());
    assert!(e3.sketch.is_none());
    assert_eq!(e3.painter.width(), 120);
    assert!(s3.project.path.is_none() && s3.project.unsaved);
    let _ = std::fs::remove_file(p);
}

#[test]
fn a_new_ordinary_project_is_no_sketchbook() {
    let (mut e, mut s) = sketchbook();
    e.apply(&mut s, &crate::shell::home::new_action(800, 600, 24));
    e.tick(&mut s, Instant::now());
    assert!(e.sketch.is_none() && !s.sketch.on);
}

#[test]
fn a_full_tab_bar_never_replaces_the_sketchbook() {
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    s.tabs.names = vec![Default::default(); crate::shell::tabs_ui::MAX_TABS];
    s.sketch.frame = Some((-50.0, -50.0, 50.0, 50.0));
    e.apply(&mut s, &Action::Other("Sketch: send".into()));
    assert!(
        s.tabs.open_after.is_none() && s.tabs.ask.is_none(),
        "refused"
    );
    assert!(s.project.note.contains("tabs"), "{}", s.project.note);
    // and a file to open, left over here, is never opened over it
    s.tabs.open_after = Some("/nowhere.ppstudio".into());
    e.tick(&mut s, Instant::now());
    assert!(e.sketch.is_some() && !e.painter.painted_keys().is_empty());
}

#[test]
fn an_unsaved_sketchbook_is_kept_as_a_recovery_copy_and_comes_back() {
    let home = crate::paths::test_root().join("sketch-recovery");
    let _ = std::fs::remove_dir_all(&home);
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    let painted = {
        let mut k = e.painter.painted_keys();
        k.sort();
        k
    };
    // "ask to save" off: New keeps the sketchbook as a recovery copy (a sketchbook file)
    s.settings.ask_to_save = false;
    e.apply(&mut s, &crate::shell::home::new_action(800, 600, 24));
    e.tick(&mut s, Instant::now());
    assert!(e.sketch.is_none(), "the new project");
    let copies = files::recovery::list_in(&files::recovery::dir());
    let copy = copies
        .iter()
        .find(|c| sketch::is_sketchbook(&c.path))
        .expect("a sketchbook recovery copy");
    assert!(copy.thumb.is_some(), "with its picture for the start page");
    // recovered: the sketchbook again, its paint, unsaved
    let path = copy.path.clone();
    e.apply(
        &mut s,
        &Action::File(format!(
            "{}{}",
            files::RECOVER_OPEN_PATH,
            path.to_string_lossy()
        )),
    );
    e.tick(&mut s, Instant::now());
    assert!(e.sketch.is_some() && s.sketch.on, "{}", s.project.note);
    let mut k = e.painter.painted_keys();
    k.sort();
    assert_eq!(k, painted);
    assert!(s.project.unsaved);
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
}

#[test]
fn autosave_writes_the_copy_off_the_window_thread() {
    let home = crate::paths::test_root().join("sketch-autosave");
    let _ = std::fs::remove_dir_all(&home);
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    let p = sketch::prepare(&mut e, 7);
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("a.krsketch");
    std::thread::spawn(move || p.write(&path))
        .join()
        .unwrap()
        .unwrap();
    let (layers, thumb) = sketch::peek(&home.join("a.krsketch")).unwrap();
    assert_eq!(layers, 1);
    assert!(thumb.is_some());
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
}

#[test]
fn the_eyedropper_picks_from_the_page() {
    let (mut e, mut s) = sketchbook();
    s.colour = [1.0, 0.0, 0.0, 1.0];
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    s.colour = [0.0, 0.0, 1.0, 1.0];
    // (an Alt+click on the red line, well outside the painter's own small canvas)
    let (wx, wy) = sketch::to_world(&e, 120.0, 150.0);
    assert!(wx < 0.0);
    tools::pick_at(&mut e, &mut s, (wx, wy));
    assert!(s.colour[0] > 0.6 && s.colour[2] < 0.4, "{:?}", s.colour);
    // and the Eyedropper tool itself works on the page
    s.colour = [0.0, 0.0, 1.0, 1.0];
    s.tool = Tool::Eyedropper;
    stroke(&mut e, &mut s, (120.0, 150.0), (121.0, 150.0));
    assert!(s.colour[0] > 0.6 && s.colour[2] < 0.4, "{:?}", s.colour);
}

#[test]
fn put_back_follows_where_each_layer_came_from() {
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    e.apply(&mut s, &Action::NewLayer);
    let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
    let (bottom, top) = (ids[0], ids[1]);
    let red: Vec<u8> = [230u8, 20, 20, 255].repeat(64 * 64);
    let blue: Vec<u8> = [20u8, 20, 230, 255].repeat(64 * 64);
    // renamed in the frame's project, and both called the same: still each to its own
    let layers = vec![
        ("Same".to_string(), red.clone(), Some(bottom)),
        ("Same".to_string(), blue.clone(), Some(top)),
    ];
    let n = sketch::put_back(&mut e, &mut s, 0, 0, 64, 64, &layers);
    assert_eq!(n, 2);
    let px = |e: &Engine, id: u32| {
        let d = e.painter.layer_drawing(id);
        let mut t = vec![0u8; 64 * 64 * 4];
        assert!(e.painter.drawing_tile_rgba(d, (0, 0), &mut t));
        [t[0], t[1], t[2]]
    };
    assert!(
        px(&e, bottom)[0] > 200,
        "red went to the layer it came from"
    );
    assert!(px(&e, top)[2] > 200, "blue to the other");
    // a layer that came from nowhere (made in the project) is a new one
    let before = e.painter.layers().len();
    sketch::put_back(&mut e, &mut s, 0, 0, 64, 64, &[("Glow".into(), red, None)]);
    assert_eq!(e.painter.layers().len(), before + 1);
    // and clearing an area takes its tiles away (not kept empty)
    let clear = vec![0u8; 64 * 64 * 4];
    sketch::put_back(
        &mut e,
        &mut s,
        0,
        0,
        64,
        64,
        &[("x".into(), clear, Some(top))],
    );
    let d = e.painter.layer_drawing(top);
    assert!(!e.painter.drawing_tile_keys(d).contains(&(0, 0)));
}

#[test]
fn a_copy_that_cant_be_written_keeps_the_question() {
    let home = crate::paths::test_root().join("sketch-nowrite");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
    // (where the recovery folder would go is a file: nothing can be written there)
    let rec = files::recovery::dir();
    if let Some(p) = rec.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    let _ = std::fs::remove_dir_all(&rec);
    std::fs::write(&rec, b"not a folder").unwrap();
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    e.tick(&mut s, Instant::now());
    s.settings.ask_to_save = false;
    e.apply(&mut s, &crate::shell::home::new_action(800, 600, 24));
    assert!(e.sketch.is_some(), "the sketchbook stays");
    assert!(s.project.asking.is_some(), "Save first? is asked instead");
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
}

/// The keys of a layer's tiles (by name), sorted.
fn tiles_of(e: &Engine, name: &str) -> Vec<(i32, i32)> {
    let l = e
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == name)
        .unwrap_or_else(|| panic!("no layer {name}"));
    let mut k = e.painter.drawing_tile_keys(e.painter.layer_drawing(l.id));
    k.sort();
    k
}

fn name_layer(e: &mut Engine, name: &str) {
    let id = e.painter.active_layer();
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .props
        .clone();
    p.name = name.into();
    e.painter.set_layer_props(id, p, false);
}

#[test]
fn branches_in_a_sketchbook_switch_compare_take_and_merge() {
    let (mut e, mut s) = sketchbook();
    name_layer(&mut e, "Ink");
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    let main_ink = tiles_of(&e, "Ink");
    assert!(act_ok(&mut e, &mut s, "Branches: new Far"));
    assert_eq!(s.branches.current, "Far");
    // on the branch: paint far away (a new place no other branch has)
    if let Some(sk) = e.sketch.as_mut() {
        sk.view.cx = 20_000.0;
        sk.view.cy = -9_000.0;
    }
    stroke(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    let far_ink = tiles_of(&e, "Ink");
    assert!(far_ink.len() > main_ink.len());
    // back to Main: its Ink as it was, still a sketchbook
    let main_id = s.branches.others[0].0.clone();
    assert!(act_ok(
        &mut e,
        &mut s,
        &format!("Branches: switch {main_id}")
    ));
    assert!(e.sketch.is_some() && s.sketch.on, "still a sketchbook");
    assert_eq!(tiles_of(&e, "Ink"), main_ink);
    // compare: pictures of both, Ink changed only over there
    let far_id = s.branches.others[0].0.clone();
    assert!(act_ok(
        &mut e,
        &mut s,
        &format!("Branches: compare {far_id}")
    ));
    let c = s.branches.compare.clone().expect("compared");
    assert!(c.here.is_some() && c.there.is_some());
    assert!(c.layers.contains(&(
        "Ink".into(),
        crate::shell::engine::branches::Stands::Changed
    )));
    assert_eq!(c.merge, vec!["Ink".to_string()]);
    // take it: all its tiles, far ones too, in one undo step
    let n = e.painter.history_steps().0.len();
    assert!(act_ok(&mut e, &mut s, "Branches: take Ink"));
    assert_eq!(e.painter.history_steps().0.len(), n + 1);
    assert_eq!(tiles_of(&e, "Ink"), far_ink);
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(tiles_of(&e, "Ink"), main_ink, "undone");
    // merge brings the same
    assert!(act_ok(
        &mut e,
        &mut s,
        &format!("Branches: compare {far_id}")
    ));
    assert!(act_ok(&mut e, &mut s, "Branches: merge"));
    assert_eq!(tiles_of(&e, "Ink"), far_ink);
}

fn act_ok(e: &mut Engine, s: &mut State, n: &str) -> bool {
    let ok = e.apply(s, &Action::Other(n.into()));
    e.tick(s, Instant::now());
    ok
}

#[test]
fn a_sketchbooks_branches_are_saved_in_its_file_and_open_again() {
    let d = crate::paths::test_root().join("sketch-branches-save");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (one, two) = (d.join("one.krsketch"), d.join("two.krsketch"));
    let (mut e, mut s) = sketchbook();
    name_layer(&mut e, "Ink");
    for i in 0..6 {
        let y = 40.0 + i as f32 * 40.0;
        stroke(&mut e, &mut s, (40.0, y), (360.0, y + 10.0));
    }
    files::start_save(&mut e, &mut s, &one, None);
    assert!(!s.project.unsaved, "{}", s.project.note);
    assert!(act_ok(&mut e, &mut s, "Branches: new Alt"));
    stroke(&mut e, &mut s, (200.0, 20.0), (200.0, 60.0));
    let alt = tiles_of(&e, "Ink");
    files::start_save(&mut e, &mut s, &two, None);
    assert!(!s.project.unsaved, "{}", s.project.note);
    let (a, b) = (
        std::fs::metadata(&one).unwrap().len(),
        std::fs::metadata(&two).unwrap().len(),
    );
    // (the branch shares its tiles with the page: a little more, not twice)
    assert!(b < a + a / 2, "{b} vs {a}");
    // opened in another engine: on Alt, Main kept as a branch, both whole
    let mut s2 = State::demo();
    s2.sheet.demo = false;
    let mut e2 = Engine::new(1920, 1080);
    e2.tick(&mut s2, Instant::now());
    assert!(
        files::open_path(&mut e2, &mut s2, &two),
        "{}",
        s2.project.note
    );
    e2.tick(&mut s2, Instant::now());
    assert!(e2.sketch.is_some());
    assert_eq!(s2.branches.current, "Alt");
    assert_eq!(s2.branches.others.len(), 1);
    assert_eq!(tiles_of(&e2, "Ink"), alt);
    assert!(!s2.project.unsaved);
    let main_id = s2.branches.others[0].0.clone();
    assert!(act_ok(
        &mut e2,
        &mut s2,
        &format!("Branches: switch {main_id}")
    ));
    assert!(e2.sketch.is_some());
    assert!(tiles_of(&e2, "Ink").len() < alt.len() + 1);
    assert_eq!(
        s2.project.path.as_deref(),
        Some(two.as_path()),
        "still the same file"
    );
}

#[test]
fn a_damaged_branch_doesnt_stop_the_sketchbook_saving() {
    let d = crate::paths::test_root().join("sketch-branches-damaged");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let one = d.join("one.krsketch");
    let (mut e, mut s) = sketchbook();
    name_layer(&mut e, "Ink");
    stroke(&mut e, &mut s, (40.0, 40.0), (360.0, 50.0));
    assert!(act_ok(&mut e, &mut s, "Branches: new Alt"));
    stroke(&mut e, &mut s, (200.0, 20.0), (200.0, 60.0));
    // (Main's parked file lost)
    let (_, p) = e.branches.parked[0].clone();
    std::fs::write(&p, b"not a zip").unwrap();
    files::start_save(&mut e, &mut s, &one, None);
    assert!(!s.project.unsaved, "{}", s.project.note);
    let mut s2 = State::demo();
    s2.sheet.demo = false;
    let mut e2 = Engine::new(1920, 1080);
    e2.tick(&mut s2, Instant::now());
    assert!(
        files::open_path(&mut e2, &mut s2, &one),
        "{}",
        s2.project.note
    );
    e2.tick(&mut s2, Instant::now());
    assert_eq!(s2.branches.current, "Alt");
    assert!(s2.branches.others.is_empty(), "the damaged one left out");
}

#[test]
fn branch_ids_from_a_file_are_made_safe() {
    use super::branches::{Index, Info, sanitize};
    let info = |id: &str| Info {
        id: id.into(),
        name: id.into(),
        made: 0,
        base: Default::default(),
    };
    let mut ix = Index {
        current: info("../../evil"),
        others: vec![info("b1"), info("b1"), info("../x"), info("b2")],
    };
    let dropped = sanitize(&mut ix);
    assert!(ppstudio::branch_id_ok(&ix.current.id));
    let ids: Vec<&str> = ix.others.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ix.current.id, "b3");
    assert_eq!(ids, ["b1", "b2"]);
    assert_eq!(dropped, 2);
}

/// No bar over the page: the view's own controls work the sketchbook (0 and the corner's
/// zoom fit everything drawn, 1 is 100 %, the canvas menu frames a part).
#[test]
fn the_views_own_controls_work_the_page() {
    let (mut e, mut s) = sketchbook();
    stroke(&mut e, &mut s, (200.0, 250.0), (210.0, 250.0));
    let card = krayumi_ui::ui::Rect::new(0.0, 0.0, 1280.0, 800.0);
    let run = |e: &mut Engine, s: &mut State, item: &str| {
        assert!(crate::shell::canvas::view_item(s, card, item), "{item}");
        for a in std::mem::take(&mut s.actions) {
            e.apply(s, &a);
        }
        let _ = pic(e, s);
    };
    run(&mut e, &mut s, "Reset view");
    assert!(
        s.sketch.zoom > 1.0,
        "fitted to the small stroke: {}",
        s.sketch.zoom
    );
    run(&mut e, &mut s, "Actual size");
    assert!((s.sketch.zoom - 1.0).abs() < 1e-4);
    run(&mut e, &mut s, "Zoom out");
    assert!(s.sketch.zoom < 1.0);
    run(&mut e, &mut s, crate::shell::canvas::SKETCH_FRAME);
    assert!(s.sketch.framing, "framing from the canvas menu");
}
