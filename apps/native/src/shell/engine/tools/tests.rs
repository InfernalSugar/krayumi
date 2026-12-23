//! The tools through the engine and the painter's pixels.

use super::*;
use crate::shell::engine::{Engine, Phase, Sample};
use crate::state::{State, Tool};

fn at(x: f32, y: f32) -> Sample {
    Sample {
        x,
        y,
        pressure: 0.5,
        tilt: (0.0, 0.0),
        ms: 0,
    }
}

fn drag(e: &mut Engine, s: &mut State, from: (f32, f32), to: (f32, f32)) {
    e.pointer(s, Phase::Down, at(from.0, from.1));
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        e.pointer(
            s,
            Phase::Move,
            at(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t),
        );
    }
    e.pointer(s, Phase::Up, at(to.0, to.1));
}

fn click(e: &mut Engine, s: &mut State, p: (f32, f32)) {
    e.pointer(s, Phase::Down, at(p.0, p.1));
    e.pointer(s, Phase::Up, at(p.0, p.1));
}

fn other(e: &mut Engine, s: &mut State, name: &str) -> bool {
    e.apply(s, &Action::Other(name.into()))
}

/// The composite's pixel (flushed).
fn px(e: &mut Engine, x: u32, y: u32) -> [u8; 4] {
    e.painter.flush();
    let w = e.painter.width();
    let i = ((y * w + x) * 4) as usize;
    e.painter.rgba()[i..i + 4].try_into().unwrap()
}

/// The active layer's painted pixels (alpha > 128) inside (x0, y0)–(x1, y1).
fn painted(e: &Engine, r: [u32; 4]) -> usize {
    let w = e.painter.width();
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let mut n = 0;
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            if l[((y * w + x) * 4 + 3) as usize] > 128 {
                n += 1;
            }
        }
    }
    n
}

/// A solid block painted with the Liner (an opaque ink) on a fresh engine.
fn block(e: &mut Engine, s: &mut State, r: [f32; 4]) {
    let tool = s.tool;
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into(); // Liner
    s.set_brush_px(10.0);
    let mut y = r[1] + 4.0;
    while y < r[3] - 3.0 {
        e.down(s, r[0] + 4.0, y, 1.0, (0.0, 0.0), 0);
        let mut x = r[0] + 4.0;
        let mut ms = 0;
        while x < r[2] - 4.0 {
            x += 4.0;
            ms += 8;
            e.moved(x.min(r[2] - 4.0), y, 1.0, (0.0, 0.0), ms);
        }
        e.up();
        y += 4.0;
    }
    e.painter.flush();
    s.tool = tool;
}

/// A closed ring (a square outline) painted with the Liner.
fn ring(e: &mut Engine, s: &mut State, r: [f32; 4]) {
    let tool = s.tool;
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    let c = [
        (r[0], r[1]),
        (r[2], r[1]),
        (r[2], r[3]),
        (r[0], r[3]),
        (r[0], r[1]),
    ];
    e.down(s, c[0].0, c[0].1, 1.0, (0.0, 0.0), 0);
    let mut ms = 0;
    for w in c.windows(2) {
        for i in 1..=40 {
            let t = i as f32 / 40.0;
            ms += 8;
            e.moved(
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
                1.0,
                (0.0, 0.0),
                ms,
            );
        }
    }
    e.up();
    e.painter.flush();
    s.tool = tool;
}

fn engine() -> (Engine, State) {
    let mut s = State::demo();
    s.workspace = crate::state::Workspace::Draw;
    (Engine::new(400, 300), s)
}

#[test]
fn fill_fills_a_closed_shape_and_undo_takes_it_away() {
    let (mut e, mut s) = engine();
    ring(&mut e, &mut s, [100.0, 80.0, 220.0, 200.0]);
    s.tool = Tool::Fill;
    s.colour = krayumi_ui::theme::hex(0x3D6BFF);
    let before = painted(&e, [90, 70, 230, 210]);
    click(&mut e, &mut s, (160.0, 140.0));
    let inside = painted(&e, [110, 90, 210, 190]);
    assert!(inside > 9500, "the inside is filled: {inside} of 10000 px");
    // not outside the ring
    assert_eq!(painted(&e, [250, 0, 400, 300]), 0, "nothing outside");
    let p = px(&mut e, 160, 140);
    assert!(p[2] > 200 && p[0] < 100, "blue inside: {p:?}");
    assert!(e.painter.undo());
    assert_eq!(
        painted(&e, [90, 70, 230, 210]),
        before,
        "undo took the fill away"
    );
}

#[test]
fn fill_closes_small_gaps() {
    let (mut e, mut s) = engine();
    ring(&mut e, &mut s, [100.0, 80.0, 220.0, 200.0]);
    // a 3 px gap in the ring's top edge
    let w = 400;
    let mut cut = vec![0u8; 400 * 300];
    for y in 70..95 {
        for x in 158..161 {
            cut[y * w + x] = 255;
        }
    }
    e.painter.erase_mask(&cut);
    s.tool = Tool::Fill;
    s.panel.close_gaps = false;
    click(&mut e, &mut s, (160.0, 140.0));
    let leaked = painted(&e, [0, 0, 400, 60]);
    assert!(
        leaked > 1000,
        "without closing gaps the fill leaks out ({leaked})"
    );
    e.painter.undo();
    s.panel.close_gaps = true;
    click(&mut e, &mut s, (160.0, 140.0));
    assert_eq!(painted(&e, [0, 0, 400, 60]), 0, "closing gaps keeps it in");
    assert!(painted(&e, [110, 100, 210, 190]) > 8500);
}

/// A box in perspective, its lines drawn with a real brush and its sides filled with the
/// settings the app starts with: no white is left in the sharp corners, and nothing leaks.
#[test]
fn fill_leaves_no_white_in_the_corners_of_a_box_in_perspective() {
    let mut s = State::demo();
    s.workspace = crate::state::Workspace::Draw;
    s.settings = crate::settings::Settings::default();
    let (w, h) = (1000u32, 700u32);
    let mut e = Engine::new(w, h);
    let p = [
        (500.0, 90.0),
        (900.0, 200.0),
        (520.0, 330.0),
        (90.0, 190.0),
        (170.0, 470.0),
        (525.0, 640.0),
        (840.0, 480.0),
    ];
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(5.0);
    let lines = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (3, 4),
        (4, 5),
        (5, 6),
        (6, 1),
        (2, 5),
    ];
    for (a, b) in lines {
        let (a, b): ((f32, f32), (f32, f32)) = (p[a], p[b]);
        s.tool = Tool::Brush;
        e.down(&mut s, a.0, a.1, 1.0, (0.0, 0.0), 0);
        for i in 1..=60 {
            let t = i as f32 / 60.0;
            let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            e.moved(x, y, 1.0, (0.0, 0.0), i * 8);
        }
        e.up();
    }
    s.tool = Tool::Fill;
    s.colour = krayumi_ui::theme::hex(0x3D6BFF);
    let faces = [[0, 1, 2, 3], [3, 2, 5, 4], [2, 1, 6, 5]];
    for f in faces {
        let c = f
            .iter()
            .fold((0.0, 0.0), |c, &i| (c.0 + p[i].0 / 4.0, c.1 + p[i].1 / 4.0));
        click(&mut e, &mut s, c);
    }
    e.painter.flush();
    let px = e.painter.rgba().to_vec();
    if let Ok(to) = std::env::var("KRAYUMI_FILL_PNG") {
        std::fs::write(to, crate::shell::png_bytes(&px, w, h).unwrap()).unwrap();
    }
    let white = |x: f32, y: f32| {
        let i = ((y as u32 * w + x as u32) * 4) as usize;
        px[i..i + 3].iter().all(|v| *v > 200)
    };
    // white inside a side (right of each of its edges, going round it)
    let mut left = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let q = (x as f32 + 0.5, y as f32 + 0.5);
            let inside = |f: &[usize; 4]| {
                (0..4).all(|k| {
                    let (a, b) = (p[f[k]], p[f[(k + 1) % 4]]);
                    (b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0) > 0.0
                })
            };
            if faces.iter().any(inside) && white(q.0, q.1) {
                left.push((x, y));
            }
        }
    }
    assert!(
        left.is_empty(),
        "{} px left white: {:?}",
        left.len(),
        &left[..left.len().min(12)]
    );
    assert!(white(20.0, 20.0) && white(980.0, 680.0), "nothing outside");
}

#[test]
fn the_eyedropper_picks_the_painted_colour() {
    let (mut e, mut s) = engine();
    s.colour = krayumi_ui::theme::hex(0xE8492F);
    block(&mut e, &mut s, [50.0, 50.0, 150.0, 150.0]);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    s.tool = Tool::Eyedropper;
    click(&mut e, &mut s, (100.0, 100.0));
    let got = s.colour.map(|c| (c * 255.0).round() as i32);
    assert!(
        (got[0] - 0xE8).abs() <= 3 && (got[1] - 0x49).abs() <= 3 && (got[2] - 0x2F).abs() <= 3,
        "picked {got:?}"
    );
    assert_eq!(s.colour_name, "Picked");
    // the paper
    click(&mut e, &mut s, (300.0, 250.0));
    assert!(s.colour[0] > 0.95 && s.colour[2] > 0.9, "{:?}", s.colour);
}

/// S18-T28: while a colour is picked (the Eyedropper, or Alt with the Brush) the loupe
/// shows the colour under the pen and the one painted with; the colour is set on release,
/// and Escape lets the pick go.
#[test]
fn the_loupe_shows_while_picking_and_the_colour_is_set_on_release() {
    use super::LOUPE_CELLS;
    let (mut e, mut s) = engine();
    s.colour = krayumi_ui::theme::hex(0xE8492F);
    block(&mut e, &mut s, [50.0, 50.0, 150.0, 150.0]);
    let black = [0.0, 0.0, 0.0, 1.0];
    for alt in [false, true] {
        s.colour = black;
        if alt {
            s.tool = Tool::Brush;
            s.tooling.alt = true;
        } else {
            s.tool = Tool::Eyedropper;
        }
        e.pointer(&mut s, Phase::Down, at(300.0, 250.0));
        e.pointer(&mut s, Phase::Move, at(100.0, 100.0));
        let l = s.tooling.loupe.clone().expect("the loupe shows");
        assert_eq!(l.old, black, "the colour painted with");
        assert!(
            l.new[0] > 0.85 && l.new[2] < 0.3,
            "the colour under the pen: {:?}",
            l.new
        );
        assert_eq!(l.cells.len(), LOUPE_CELLS * LOUPE_CELLS);
        assert_eq!(s.colour, black, "not set until the pen lifts");
        e.pointer(&mut s, Phase::Up, at(100.0, 100.0));
        assert!(s.tooling.loupe.is_none());
        assert!(s.colour[0] > 0.85, "set on release: {:?}", s.colour);
    }
    // Escape: the pick let go, the colour as it was
    s.tooling.alt = false;
    s.tool = Tool::Eyedropper;
    s.colour = black;
    e.pointer(&mut s, Phase::Down, at(100.0, 100.0));
    assert!(s.tooling.loupe.is_some());
    other(&mut e, &mut s, "Escape");
    e.pointer(&mut s, Phase::Up, at(100.0, 100.0));
    assert!(s.tooling.loupe.is_none());
    assert_eq!(s.colour, black, "Escape keeps the colour");
}

#[test]
fn select_and_lasso_make_selections_shift_adds_alt_takes_away() {
    let (mut e, mut s) = engine();
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (20.0, 30.0), (120.0, 90.0));
    let n = |e: &Engine| {
        e.painter
            .selection_mask()
            .iter()
            .filter(|&&v| v > 0)
            .count()
    };
    assert_eq!(n(&e), 100 * 60);
    assert_eq!(s.tooling.selection, Some([20.0, 30.0, 120.0, 90.0]));
    assert_eq!(s.tooling.outline.len(), 1);
    // Shift adds
    s.tooling.shift = true;
    drag(&mut e, &mut s, (200.0, 200.0), (210.0, 210.0));
    s.tooling.shift = false;
    assert_eq!(n(&e), 6000 + 100);
    assert_eq!(s.tooling.outline.len(), 2);
    // Alt takes away
    s.tooling.alt = true;
    drag(&mut e, &mut s, (20.0, 30.0), (70.0, 90.0));
    s.tooling.alt = false;
    assert_eq!(n(&e), 3000 + 100);
    // the lasso: a triangle
    s.tool = Tool::Lasso;
    e.pointer(&mut s, Phase::Down, at(100.0, 100.0));
    for p in [(200.0, 100.0), (100.0, 200.0)] {
        e.pointer(&mut s, Phase::Move, at(p.0, p.1));
    }
    e.pointer(&mut s, Phase::Up, at(100.0, 200.0));
    let t = n(&e);
    assert!((4800..=5200).contains(&t), "a triangle's pixels: {t}");
    assert!(
        s.tooling.lasso.is_empty(),
        "the lasso's path goes when it's done"
    );
    // a click deselects; Escape too
    s.tool = Tool::Select;
    click(&mut e, &mut s, (5.0, 5.0));
    assert!(!e.painter.has_selection() && s.tooling.outline.is_empty());
    other(&mut e, &mut s, "Select all");
    assert!(e.painter.has_selection());
    other(&mut e, &mut s, "Escape");
    assert!(!e.painter.has_selection() && s.tooling.selection.is_none());
}

#[test]
fn the_colour_workspaces_lasso_fills() {
    let (mut e, mut s) = engine();
    s.workspace = crate::state::Workspace::Colour;
    s.tool = Tool::Lasso;
    e.pointer(&mut s, Phase::Down, at(50.0, 50.0));
    for p in [(150.0, 50.0), (150.0, 150.0), (50.0, 150.0)] {
        e.pointer(&mut s, Phase::Move, at(p.0, p.1));
    }
    e.pointer(&mut s, Phase::Up, at(50.0, 150.0));
    let n = painted(&e, [40, 40, 160, 160]);
    assert!((9500..=10100).contains(&n), "{n}");
    assert!(!e.painter.has_selection());
}

/// The painted pixels' box on the active layer.
fn ink_box(e: &Engine) -> Option<[u32; 4]> {
    let (w, h) = (e.painter.width(), e.painter.height());
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let mut b = [u32::MAX, u32::MAX, 0, 0];
    for y in 0..h {
        for x in 0..w {
            if l[((y * w + x) * 4 + 3) as usize] > 128 {
                b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    (b[0] != u32::MAX).then_some(b)
}

#[test]
fn transform_moves_scales_and_turns_the_selection() {
    let (mut e, mut s) = engine();
    block(&mut e, &mut s, [40.0, 40.0, 120.0, 100.0]);
    let b0 = ink_box(&e).unwrap();
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (30.0, 30.0), (130.0, 110.0));
    // picking Transform shows its box around the paint at once (nothing lifted yet);
    // pressing in it lifts, and dragging moves it (the GPU shows it moving)
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    let shown = s.tooling.transform.expect("the box shows on picking");
    assert!(e.float.is_none() && !e.painter.transforming());
    drag(&mut e, &mut s, (80.0, 70.0), (180.0, 120.0));
    assert!(e.float.is_some());
    assert_eq!(
        s.tooling.transform.unwrap().rect,
        shown.rect,
        "the box shown on picking is the box lifted (around the paint, {b0:?})"
    );
    let m = s.tooling.transform.unwrap().m;
    assert_eq!(e.float.as_ref().unwrap().m, m);
    assert!(
        (m[4] - 100.0).abs() < 1e-3 && (m[5] - 50.0).abs() < 1e-3,
        "{m:?}"
    );
    // Enter keeps it (one undo step)
    other(&mut e, &mut s, "Transform: commit");
    assert!(e.float.is_none() && s.tooling.transform.is_none());
    let b1 = ink_box(&e).unwrap();
    assert_eq!(
        [b1[0] - b0[0], b1[1] - b0[1], b1[2] - b0[2], b1[3] - b0[3]],
        [100, 50, 100, 50],
        "moved by (100, 50): {b0:?} → {b1:?}"
    );
    // the selection went with it
    assert_eq!(s.tooling.selection, Some([130.0, 80.0, 230.0, 160.0]));
    // (the app's undo: the editable strokes that moved along go back too)
    assert!(crate::shell::engine::frames::history::undo(&mut e, &mut s));
    assert_eq!(ink_box(&e).unwrap(), b0, "undo puts it back");

    // a corner handle scales it, from the opposite corner
    other(&mut e, &mut s, "Deselect");
    assert!(other(&mut e, &mut s, "Transform"));
    let bx = s.tooling.transform.unwrap();
    let br = bx.point(1, 1);
    let tl = bx.point(-1, -1);
    s.view.zoom = 1.0;
    drag(
        &mut e,
        &mut s,
        br,
        (tl.0 + (br.0 - tl.0) * 2.0, tl.1 + (br.1 - tl.1) * 2.0),
    );
    other(&mut e, &mut s, "Transform: commit");
    let b2 = ink_box(&e).unwrap();
    let (w0, h0) = ((b0[2] - b0[0]) as i32, (b0[3] - b0[1]) as i32);
    let (w2, h2) = ((b2[2] - b2[0]) as i32, (b2[3] - b2[1]) as i32);
    assert!(
        (w2 - 2 * w0).abs() <= 2 && (h2 - 2 * h0).abs() <= 2,
        "{b0:?} → {b2:?}"
    );
    assert!(
        (b2[0] as i32 - b0[0] as i32).abs() <= 1,
        "the far corner stayed"
    );
    crate::shell::engine::frames::history::undo(&mut e, &mut s);

    // the turning handle: a quarter turn (Shift: 15° steps)
    assert!(other(&mut e, &mut s, "Transform"));
    let bx = s.tooling.transform.unwrap();
    let knob = bx.rotate_handle(ROTATE_ARM);
    let c = bx.point(0, 0);
    let r = (knob.1 - c.1).abs();
    s.tooling.shift = true;
    drag(&mut e, &mut s, knob, (c.0 + r, c.1 + 3.0));
    s.tooling.shift = false;
    other(&mut e, &mut s, "Transform: commit");
    let b3 = ink_box(&e).unwrap();
    let (w3, h3) = ((b3[2] - b3[0]) as i32, (b3[3] - b3[1]) as i32);
    assert!(
        (w3 - h0).abs() <= 2 && (h3 - w0).abs() <= 2,
        "turned a quarter: {b3:?}"
    );

    // Escape puts it back as it was
    let before = ink_box(&e);
    assert!(other(&mut e, &mut s, "Transform"));
    drag(&mut e, &mut s, c, (c.0 + 30.0, c.1));
    other(&mut e, &mut s, "Escape");
    assert!(e.float.is_none());
    assert_eq!(ink_box(&e), before);
}

#[test]
fn a_transform_drag_of_a_large_area_does_no_painting_per_step() {
    // the owner's freeze: moving a big painted area. Each pointer move now only moves the
    // GPU's picture; the painter draws once, when it's kept.
    let mut s = State::demo();
    let mut e = Engine::new(1920, 1080);
    block(&mut e, &mut s, [360.0, 140.0, 1560.0, 940.0]);
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (360.0, 140.0), (1560.0, 940.0));
    s.tool = Tool::Transform;
    let t = std::time::Instant::now();
    other(&mut e, &mut s, "Transform");
    let lift = t.elapsed();
    e.pointer(&mut s, Phase::Down, at(900.0, 500.0));
    let mut worst = std::time::Duration::ZERO;
    let t = std::time::Instant::now();
    for k in 1..=200 {
        let s0 = std::time::Instant::now();
        e.pointer(
            &mut s,
            Phase::Move,
            at(900.0 + k as f32 * 0.7, 500.0 + k as f32 * 0.3),
        );
        worst = worst.max(s0.elapsed());
    }
    let per = t.elapsed() / 200;
    e.pointer(&mut s, Phase::Up, at(1040.0, 560.0));
    let t = std::time::Instant::now();
    other(&mut e, &mut s, "Transform: commit");
    let keep = t.elapsed();
    eprintln!(
        "transform of 1200×800: lift {lift:?}, per pointer move {per:?} (worst {worst:?}), keep {keep:?}"
    );
    assert!(
        worst < std::time::Duration::from_millis(2),
        "{worst:?} per move"
    );
}

#[test]
fn flips_cut_copy_paste_clear_and_fill_selection() {
    let (mut e, mut s) = engine();
    // a block with a mark at its left
    block(&mut e, &mut s, [40.0, 40.0, 120.0, 100.0]);
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (30.0, 30.0), (130.0, 110.0));
    let b0 = ink_box(&e).unwrap();
    // flips stay in place for a symmetric block (its box) and take one undo step
    other(&mut e, &mut s, "Flip horizontally");
    assert_eq!(ink_box(&e).unwrap(), b0);
    assert!(e.painter.can_undo());
    // copy, clear, paste in place
    other(&mut e, &mut s, "Copy");
    assert!(s.tooling.has_clip);
    other(&mut e, &mut s, "Clear");
    assert!(ink_box(&e).is_none(), "cleared");
    other(&mut e, &mut s, "Paste in place");
    assert_eq!(ink_box(&e).unwrap(), b0, "pasted where it was");
    assert!(
        s.tooling.selection.is_some(),
        "the pasted pixels are selected"
    );
    // cut takes it away; Paste brings it back, ready to move
    other(&mut e, &mut s, "Cut");
    assert!(ink_box(&e).is_none());
    other(&mut e, &mut s, "Paste");
    assert_eq!(s.tool, Tool::Transform);
    assert!(s.tooling.transform.is_some() && e.float.is_some());
    assert!(ink_box(&e).is_none(), "floating: not on the layer yet");
    other(&mut e, &mut s, "Transform: commit");
    assert_eq!(ink_box(&e).unwrap(), b0);
    // fill selection
    other(&mut e, &mut s, "Deselect");
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (200.0, 200.0), (240.0, 230.0));
    other(&mut e, &mut s, "Fill selection");
    assert_eq!(painted(&e, [190, 190, 250, 240]), 40 * 30);
    // undo goes back step by step
    assert!(e.painter.undo());
    assert_eq!(painted(&e, [190, 190, 250, 240]), 0);
}

#[test]
fn shapes_draw_with_the_brush() {
    let (mut e, mut s) = engine();
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    s.tool = Tool::Shape;
    drag(&mut e, &mut s, (40.0, 50.0), (300.0, 50.0));
    let line = painted(&e, [0, 40, 400, 60]);
    assert!(line > 250 * 3, "a line: {line}");
    assert_eq!(painted(&e, [0, 70, 400, 300]), 0);
    assert!(s.tooling.shape.is_none());
    s.tooling.shape_kind = ShapeKind::Rectangle;
    drag(&mut e, &mut s, (100.0, 100.0), (200.0, 200.0));
    // its edges, not its inside
    assert!(painted(&e, [95, 95, 205, 105]) > 300);
    assert!(painted(&e, [195, 95, 205, 205]) > 300);
    assert_eq!(painted(&e, [110, 110, 190, 190]), 0);
    s.tooling.shape_kind = ShapeKind::Ellipse;
    drag(&mut e, &mut s, (220.0, 100.0), (380.0, 260.0));
    assert!(painted(&e, [295, 95, 305, 106]) > 10, "its top");
    assert_eq!(painted(&e, [280, 160, 320, 200]), 0, "its middle");
    // one undo step each
    assert!(e.painter.undo());
    assert_eq!(painted(&e, [295, 95, 305, 106]), 0);
}

#[test]
fn text_types_onto_its_layer_and_keeps_as_one_step() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Text;
    click(&mut e, &mut s, (40.0, 60.0));
    let layer = s.tooling.text.as_ref().unwrap().layer;
    s.tooling.text.as_mut().unwrap().text = "Hi there".into();
    other(&mut e, &mut s, "Text: changed");
    let ink = |e: &Engine| {
        e.painter
            .layer_rgba(layer)
            .chunks(4)
            .filter(|p| p[3] > 128)
            .count()
    };
    let typed = ink(&e);
    assert!(typed > 400, "the text shows while typing: {typed}");
    let t = s.tooling.text.clone().unwrap();
    assert!(
        t.caret.0 > 100.0,
        "the caret is after the text: {:?}",
        t.caret
    );
    // click away: kept (a new text starts there, on a layer of its own)
    click(&mut e, &mut s, (300.0, 250.0));
    assert_eq!(ink(&e), typed);
    other(&mut e, &mut s, "Text: commit");
    assert!(e.painter.undo());
    assert!(
        !e.painter.layers().iter().any(|l| l.id == layer),
        "one undo step"
    );
    // Escape drops what's typed (and the layer made for it)
    let n = e.painter.layers().len();
    click(&mut e, &mut s, (40.0, 60.0));
    s.tooling.text.as_mut().unwrap().text = "Gone".into();
    other(&mut e, &mut s, "Text: changed");
    other(&mut e, &mut s, "Escape");
    assert_eq!(e.painter.layers().len(), n);
}

#[test]
fn canvas_menu_settings_symmetry_and_hints() {
    let (mut e, mut s) = engine();
    assert_eq!(s.tooling.menu_hint("Symmetry").unwrap(), "Off ›");
    other(&mut e, &mut s, "Symmetry");
    assert_eq!(s.tooling.symmetry(), Sym::Vertical);
    // a stroke on the left is mirrored on the right
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0);
    e.down(&s, 40.0, 150.0, 1.0, (0.0, 0.0), 0);
    for i in 1..20 {
        e.moved(40.0 + i as f32 * 3.0, 150.0, 1.0, (0.0, 0.0), i * 8);
    }
    e.up();
    assert!(painted(&e, [300, 140, 370, 160]) > 100, "mirrored");
    other(&mut e, &mut s, "Symmetry: Off");
    assert_eq!(s.tooling.symmetry(), Sym::Off);
    for item in ["Grid", "Snap to guides", "Record timelapse"] {
        let before = s.tooling.menu_hint(item);
        assert!(other(&mut e, &mut s, item));
        assert_ne!(s.tooling.menu_hint(item), before, "{item}");
    }
    // (the timelapse records by default, as the current app always records it: toggled off)
    assert!(s.tooling.grid() && !s.tooling.snap && !s.tooling.timelapse);
    // snapping to the grid (64 px here; the current app's default is an eighth of the
    // canvas's shorter side)
    s.tooling.snap = true;
    s.tooling.guides.grid.size = 64.0;
    s.view.zoom = 1.0;
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (62.0, 66.0), (125.0, 131.0));
    assert_eq!(s.tooling.selection, Some([64.0, 64.0, 128.0, 128.0]));
    assert!(!other(&mut e, &mut s, "Something else"));
}

#[test]
fn brush_settings_change_what_the_brush_paints() {
    let mut s = State::demo();
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(10.0);
    let paint = |s: &State| {
        let mut e = Engine::new(240, 80);
        let mut b = Engine::brush(s).unwrap();
        tune_brush(&mut b, s);
        e.painter.begin_stroke();
        for i in 0..60 {
            // a wobbly line
            let y = 40.0 + if i % 2 == 0 { 6.0 } else { -6.0 };
            e.painter
                .stroke_to(&b, 20.0 + i as f32 * 3.0, y, 0.3, 0.0, 0.0, 0.008);
        }
        e.painter.end_stroke(&b);
        e.painter.flush();
        let px = e.painter.rgba().to_vec();
        let dark: u64 = px.chunks(4).map(|p| 255 - p[0] as u64).sum();
        // how far the line strays from the middle
        let mut spread = 0u64;
        for (i, p) in px.chunks(4).enumerate() {
            let y = (i / 240) as i64;
            spread += (255 - p[0] as u64) * (y - 40).unsigned_abs();
        }
        (dark, spread as f64 / dark.max(1) as f64)
    };
    s.settings.smoothing.brush = 0.0;
    let (full, wobbly) = paint(&s);
    // the slider scales the brush's own opacity (brush::set_opacity, both apps). This liner's
    // dabs overlap a lot, so 40 % comes out nearer 90 % here (crates/brush/tests/opacity.rs
    // has every brush); it's still lighter
    s.panel.opacity = 40.0;
    let (light, _) = paint(&s);
    assert!(light < full, "opacity 40 %: {light} vs {full}");
    s.panel.opacity = 100.0;
    // (steady lines pull the pen's points before they reach the brush, as the current app's
    // stabilizer: brushes/stabilizer.rs's tests; this check paints the brush directly)
    let _ = wobbly;
    s.settings.smoothing.brush = 0.0;
    // pressure changes size (the 2B pencil's does): at a light pressure, off paints wider
    s.brush_id = "deevad-2b-pencil".into();
    let (thin, _) = paint(&s);
    s.tools.pressure_size.retain(|t| *t != Tool::Brush);
    let (wide, _) = paint(&s);
    assert!(
        wide > thin,
        "pressure off: full size at light pressure ({wide} vs {thin})"
    );
}

#[test]
fn moving_the_whole_layer_keeps_its_pixels_intact() {
    let (mut e, mut s) = engine();
    ring(&mut e, &mut s, [40.0, 40.0, 140.0, 120.0]);
    block(&mut e, &mut s, [60.0, 60.0, 90.0, 80.0]);
    let before = e.painter.layer_rgba(e.painter.active_layer());
    // (after a copy, clear and paste in place, as the keys do)
    for a in ["Select all", "Copy", "Clear", "Paste in place", "Escape"] {
        other(&mut e, &mut s, a);
    }
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    drag(&mut e, &mut s, (90.0, 80.0), (190.0, 130.0));
    other(&mut e, &mut s, "Transform: commit");
    let after = e.painter.layer_rgba(e.painter.active_layer());
    let w = 400usize;
    let mut wrong = 0;
    for y in 0..250usize {
        for x in 0..300usize {
            let a = before[(y * w + x) * 4 + 3];
            let b = after[((y + 50) * w + x + 100) * 4 + 3];
            if (a as i32 - b as i32).abs() > 8 {
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 0, "every pixel moved by (100, 50)");
}

/// The picture shown (the composite) agrees with the layer: every pixel the layer has
/// solid is dark on screen, every one it hasn't is paper.
fn picture_matches_layer(e: &mut Engine) -> usize {
    e.painter.flush();
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let c = e.painter.rgba();
    l.chunks(4)
        .zip(c.chunks(4))
        .filter(|(l, c)| (l[3] > 200 && c[0] > 100) || (l[3] == 0 && c[0] < 200))
        .count()
}

#[test]
fn the_picture_follows_transforms_clears_and_undos() {
    let mut s = State::demo();
    let mut e = Engine::new(1920, 1080);
    block(&mut e, &mut s, [300.0, 200.0, 700.0, 500.0]);
    e.painter.flush();
    for a in ["Select all", "Copy", "Clear"] {
        other(&mut e, &mut s, a);
    }
    assert_eq!(picture_matches_layer(&mut e), 0, "after clear");
    e.painter.undo();
    assert_eq!(picture_matches_layer(&mut e), 0, "after undoing the clear");
    other(&mut e, &mut s, "Escape");
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    e.painter.flush();
    drag(&mut e, &mut s, (500.0, 350.0), (800.0, 450.0));
    other(&mut e, &mut s, "Transform: commit");
    assert_eq!(picture_matches_layer(&mut e), 0, "after a transform");
}

#[test]
fn clear_then_undo_and_paste_restore_the_exact_layer() {
    let mut s = State::demo();
    let mut e = Engine::new(1920, 1080);
    block(&mut e, &mut s, [300.0, 200.0, 700.0, 500.0]);
    let l0 = e.painter.layer_rgba(e.painter.active_layer());
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (200.0, 100.0), (800.0, 600.0));
    other(&mut e, &mut s, "Clear");
    e.painter.undo();
    let l1 = e.painter.layer_rgba(e.painter.active_layer());
    let diff = |a: &[u8], b: &[u8]| {
        a.chunks(4)
            .zip(b.chunks(4))
            .filter(|(a, b)| (a[3] as i32 - b[3] as i32).abs() > 2)
            .count()
    };
    assert_eq!(diff(&l0, &l1), 0, "undoing a clear");
    for a in ["Copy", "Clear", "Paste in place"] {
        other(&mut e, &mut s, a);
    }
    let l2 = e.painter.layer_rgba(e.painter.active_layer());
    assert_eq!(diff(&l0, &l2), 0, "pasting in place");
}

#[test]
fn a_pasted_copy_moves_on_its_own_and_undo_takes_only_it() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    block(&mut e, &mut s, [40.0, 40.0, 120.0, 100.0]);
    let original = e.painter.layer_rgba(e.painter.active_layer());
    let source = painted(&e, [40, 40, 120, 100]);
    let all = painted(&e, [0, 0, 400, 300]);
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (30.0, 30.0), (130.0, 110.0));
    other(&mut e, &mut s, "Copy");
    let base = e.painter.active_layer();
    other(&mut e, &mut s, "Paste");
    // (as the current app's: on a new layer of its own)
    let pasted = e.painter.active_layer();
    assert_ne!(pasted, base);
    // the copy moves; the original layer stays as it was
    drag(&mut e, &mut s, (80.0, 70.0), (280.0, 170.0));
    other(&mut e, &mut s, "Transform: commit");
    let differ = |a: &[u8], b: &[u8]| {
        a.chunks(4)
            .zip(b.chunks(4))
            .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 2))
            .count()
    };
    let changed = differ(&e.painter.layer_rgba(base), &original);
    assert_eq!(changed, 0, "the original layer stays");
    let copy = painted(&e, [240, 140, 320, 200]);
    assert!(
        (copy as i64 - source as i64).abs() <= source as i64 / 50,
        "{copy} vs {source}"
    );
    assert_eq!(
        painted(&e, [40, 40, 120, 100]),
        0,
        "moved off its first place"
    );
    // undo takes only the pasted copy (its layer stays, empty)
    assert!(e.painter.undo());
    assert_eq!(e.painter.active_layer(), pasted);
    assert_eq!(painted(&e, [0, 0, 400, 300]), 0);
    assert_eq!(differ(&e.painter.layer_rgba(base), &original), 0);
    let _ = all;
    // Escape lets go of the paste's move: it's put down where it was pasted, on its own
    // layer (the current app's pasted layer has the pixels from the start)
    other(&mut e, &mut s, "Paste");
    other(&mut e, &mut s, "Escape");
    assert!(e.float.is_none() && s.tooling.transform.is_none());
    let back = painted(&e, [40, 40, 120, 100]);
    assert!(
        (back as i64 - source as i64).abs() <= source as i64 / 50,
        "{back} vs {source}"
    );
    // and a brush stroke while it floats puts it down first (the engine's rule)
    other(&mut e, &mut s, "Paste");
    s.tool = Tool::Brush;
    e.pointer(&mut s, Phase::Down, at(300.0, 250.0));
    e.pointer(&mut s, Phase::Up, at(310.0, 250.0));
    assert!(e.float.is_none());
    assert!(painted(&e, [40, 40, 120, 100]) >= source);
}

fn selected(e: &Engine) -> usize {
    e.painter
        .selection_mask()
        .iter()
        .filter(|&&v| v > 127)
        .count()
}

#[test]
fn ellipses_intersect_and_shift_keeps_a_new_box_square() {
    let (mut e, mut s) = engine();
    s.tool = Tool::Select;
    // an ellipse: about π·a·b, its box's corners left out
    s.tooling.ellipse = true;
    drag(&mut e, &mut s, (100.0, 50.0), (300.0, 150.0));
    let n = selected(&e);
    let want = std::f32::consts::PI * 100.0 * 50.0;
    assert!((n as f32 - want).abs() < want * 0.02, "{n} vs {want}");
    let m = e.painter.selection_mask();
    assert_eq!(m[(52 * 400 + 102) as usize], 0, "a corner isn't selected");
    // Shift with no selection: a square box (the longer side)
    other(&mut e, &mut s, "Deselect");
    s.tooling.ellipse = false;
    s.tooling.shift = true;
    drag(&mut e, &mut s, (10.0, 10.0), (110.0, 50.0));
    s.tooling.shift = false;
    assert_eq!(s.tooling.selection, Some([10.0, 10.0, 110.0, 110.0]));
    assert_eq!(selected(&e), 100 * 100);
    // Shift+Alt intersects; so does the Intersect mode
    s.tooling.shift = true;
    s.tooling.alt = true;
    drag(&mut e, &mut s, (60.0, 60.0), (200.0, 200.0));
    s.tooling.shift = false;
    s.tooling.alt = false;
    assert_eq!(selected(&e), 50 * 50);
    s.tooling.select_mode = 3;
    drag(&mut e, &mut s, (60.0, 60.0), (85.0, 200.0));
    assert_eq!(selected(&e), 25 * 50);
    // the mode New again: a fresh one
    s.tooling.select_mode = 0;
    drag(&mut e, &mut s, (0.0, 0.0), (10.0, 10.0));
    assert_eq!(selected(&e), 100);
}

#[test]
fn the_magic_wand_selects_an_area_or_every_similar_colour() {
    let (mut e, mut s) = engine();
    s.colour = [0.9, 0.1, 0.1, 1.0];
    block(&mut e, &mut s, [20.0, 20.0, 80.0, 80.0]);
    block(&mut e, &mut s, [200.0, 150.0, 260.0, 210.0]);
    s.tool = Tool::Wand;
    s.tooling.wand_all_layers = false;
    click(&mut e, &mut s, (50.0, 50.0));
    let one = selected(&e);
    assert!(one > 2500 && one < 4000, "one block: {one}");
    let m = e.painter.selection_mask();
    assert_eq!(m[(180 * 400 + 230) as usize], 0, "not the other block");
    // Colour range: both blocks, joined up or not
    s.tooling.wand_contiguous = false;
    click(&mut e, &mut s, (50.0, 50.0));
    let both = selected(&e);
    assert!(both > one * 2 - 200, "both blocks: {both} vs {one}");
    // the pill says so
    let (title, line, button) = crate::shell::canvas::pill_of(&s);
    assert_eq!(
        (title.as_str(), line.as_str(), button),
        (
            "Magic wand",
            "New · 15% · colour range",
            "Selection settings"
        )
    );
}

#[test]
fn feather_grow_shrink_invert_layer_contents_and_colour() {
    let (mut e, mut s) = engine();
    s.colour = [0.1, 0.2, 0.9, 1.0];
    block(&mut e, &mut s, [100.0, 100.0, 160.0, 160.0]);
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (50.0, 50.0), (150.0, 150.0));
    assert_eq!(selected(&e), 10000);
    // grow by 4 (all round), shrink back
    other(&mut e, &mut s, "Grow selection");
    let g = selected(&e);
    assert!(
        (10000 + 4 * 400..10000 + 4 * 400 + 200).contains(&g),
        "grown: {g}"
    );
    other(&mut e, &mut s, "Shrink selection");
    let back = selected(&e) as i64;
    assert!((back - 10000).abs() < 150, "shrunk back: {back}");
    // feathered: soft at the edge, the middle still selected
    other(&mut e, &mut s, "Feather selection");
    let m = e.painter.selection_mask();
    let edge = m[(100 * 400 + 50) as usize];
    assert!(edge > 0 && edge < 255, "soft edge: {edge}");
    assert_eq!(m[(100 * 400 + 100) as usize], 255);
    // inverted: the rest
    other(&mut e, &mut s, "Select all");
    other(&mut e, &mut s, "Invert selection");
    assert!(!e.painter.has_selection() || selected(&e) == 0);
    // the layer's contents; the colour wherever it is
    other(&mut e, &mut s, "Deselect");
    other(&mut e, &mut s, "Select layer contents");
    let lc = selected(&e);
    assert!(
        lc > 3400 && lc < 4000,
        "the block (60 × 60, soft edges): {lc}"
    );
    other(&mut e, &mut s, "Deselect");
    other(&mut e, &mut s, "Select colour");
    let c = selected(&e) as i64;
    assert!((c - lc as i64).abs() < 400, "the colour: {c} vs {lc}");
    // (each an undo step's worth? selections aren't undone here, as in the current app)
}

#[test]
fn the_lasso_goes_point_by_point_after_a_click() {
    let (mut e, mut s) = engine();
    s.tool = Tool::Lasso;
    click(&mut e, &mut s, (100.0, 100.0));
    assert!(s.tooling.poly, "a click starts the point-by-point lasso");
    click(&mut e, &mut s, (200.0, 100.0));
    click(&mut e, &mut s, (100.0, 200.0));
    assert_eq!(s.tooling.lasso.len(), 3);
    assert!(!e.painter.has_selection());
    // the first point again closes it: a triangle
    click(&mut e, &mut s, (102.0, 101.0));
    assert!(!s.tooling.poly);
    let t = selected(&e);
    assert!((4800..=5200).contains(&t), "a triangle: {t}");
    // Enter closes too; Escape lets it go without touching the selection
    click(&mut e, &mut s, (10.0, 10.0));
    click(&mut e, &mut s, (60.0, 10.0));
    click(&mut e, &mut s, (10.0, 60.0));
    other(&mut e, &mut s, "Lasso: close");
    assert!(selected(&e) < 1400 && selected(&e) > 1100);
    click(&mut e, &mut s, (300.0, 200.0));
    click(&mut e, &mut s, (350.0, 200.0));
    other(&mut e, &mut s, "Escape");
    assert!(!s.tooling.poly && s.tooling.lasso.is_empty());
    assert!(e.painter.has_selection(), "the selection stays");
}

/// The active layer's painted box (alpha > 128): x0, y0, x1, y1 (exclusive).
fn ink_on(e: &Engine) -> Option<[u32; 4]> {
    let w = e.painter.width();
    let h = e.painter.height();
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if l[((y * w + x) * 4 + 3) as usize] > 128 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x0 != u32::MAX).then_some([x0, y0, x1, y1])
}

#[test]
fn paste_and_copy_to_a_new_layer_make_pasted_layers() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    block(&mut e, &mut s, [40.0, 40.0, 100.0, 80.0]);
    let base = e.painter.active_layer();
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (30.0, 30.0), (110.0, 90.0));
    other(&mut e, &mut s, "Copy");
    let n = e.painter.layers().len();
    other(&mut e, &mut s, "Paste");
    assert_eq!(e.painter.layers().len(), n + 1, "a new layer");
    let pasted = e.painter.active_layer();
    assert_ne!(pasted, base);
    assert_eq!(
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == pasted)
            .unwrap()
            .props
            .name,
        "Pasted"
    );
    assert_eq!(s.tool, Tool::Transform);
    other(&mut e, &mut s, "Transform: commit");
    let b = ink_on(&e).unwrap();
    assert!(b[0] <= 42 && b[2] >= 98, "where it was copied from: {b:?}");
    // Ctrl+J: the base layer's selection to another new layer
    e.painter.set_active_layer(base);
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (30.0, 30.0), (110.0, 90.0));
    other(&mut e, &mut s, "Copy to a new layer");
    assert_eq!(e.painter.layers().len(), n + 2);
    other(&mut e, &mut s, "Transform: commit");
    assert!(ink_on(&e).is_some());
}

#[test]
fn turn_reset_distort_and_warp() {
    let (mut e, mut s) = engine();
    block(&mut e, &mut s, [100.0, 100.0, 180.0, 140.0]);
    let before = ink_on(&e).unwrap();
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (90.0, 90.0), (190.0, 150.0));
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    // a quarter turn: the 80 × 40 block stands 40 × 80
    other(&mut e, &mut s, "Transform: turn 90");
    other(&mut e, &mut s, "Transform: commit");
    let b = ink_on(&e).unwrap();
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    assert!(w < h, "turned: {b:?} (was {before:?})");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(ink_on(&e).unwrap(), before, "one undo step");
    // reset: back where it was
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (90.0, 90.0), (190.0, 150.0));
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    other(&mut e, &mut s, "Transform: turn 90");
    other(&mut e, &mut s, "Transform: reset");
    other(&mut e, &mut s, "Transform: commit");
    assert_eq!(ink_on(&e).unwrap(), before);
    // distort: the box's right side squeezed to half its height
    let ink_before = painted(&e, [0, 0, 400, 300]);
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (90.0, 90.0), (190.0, 150.0));
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    other(&mut e, &mut s, "Transform: distort");
    let Some(xb) = s.tooling.transform else {
        panic!("a box")
    };
    let crate::shell::view::MoveShape::Distort(q) = xb.shape else {
        panic!("{:?}", xb.shape)
    };
    let mid = (q[1].1 + q[2].1) / 2.0;
    let q2 = [q[0], (q[1].0, mid - 10.0), (q[2].0, mid + 10.0), q[3]];
    e.float.as_mut().unwrap().shape = crate::shell::view::MoveShape::Distort(q2);
    s.tooling.transform.as_mut().unwrap().shape = crate::shell::view::MoveShape::Distort(q2);
    other(&mut e, &mut s, "Transform: commit");
    let ink_after = painted(&e, [0, 0, 400, 300]);
    assert!(
        ink_after < ink_before * 9 / 10 && ink_after > ink_before / 2,
        "a trapezoid's ink: {ink_after} of {ink_before}"
    );
    assert!(s.tooling.transform.is_none() && e.float.is_none());
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(ink_on(&e).unwrap(), before, "one undo step");
    // warp, an even grid: the same picture; a point moved: not
    let layer = e.painter.layer_rgba(e.painter.active_layer());
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (90.0, 90.0), (190.0, 150.0));
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    other(&mut e, &mut s, "Transform: warp");
    other(&mut e, &mut s, "Transform: commit");
    let same = e.painter.layer_rgba(e.painter.active_layer());
    let differ = layer
        .chunks(4)
        .zip(same.chunks(4))
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count();
    assert!(
        differ < 60,
        "an even warp keeps the picture: {differ} pixels differ"
    );
}

#[test]
fn a_pasted_picture_distorted_comes_off_in_one_undo() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let rgba = vec![200u8; 40 * 30 * 4];
    super::import_picture(&mut e, &mut s, "Pasted picture", 40, 30, rgba);
    let layer = e.painter.active_layer();
    other(&mut e, &mut s, "Transform: distort");
    other(&mut e, &mut s, "Transform: commit");
    assert!(ink_on(&e).is_some(), "it went down");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(e.painter.active_layer(), layer);
    assert!(
        ink_on(&e).is_none(),
        "one undo takes the picture off its layer"
    );
}

#[test]
fn liquify_pushes_the_pixels_in_one_undo_step() {
    let (mut e, mut s) = engine();
    block(&mut e, &mut s, [100.0, 100.0, 160.0, 160.0]);
    let before = e.painter.layer_rgba(e.painter.active_layer());
    s.tool = Tool::Liquify;
    s.tooling.liquify_size = 30.0;
    drag(&mut e, &mut s, (130.0, 130.0), (190.0, 130.0));
    let after = e.painter.layer_rgba(e.painter.active_layer());
    let moved = before
        .chunks(4)
        .zip(after.chunks(4))
        .filter(|(a, b)| a[3].abs_diff(b[3]) > 40)
        .count();
    assert!(moved > 200, "pushed: {moved} pixels changed");
    // paint pushed out past the block's right edge
    let w = e.painter.width();
    let a = |x: u32, y: u32| after[((y * w + x) * 4 + 3) as usize];
    assert!(a(170, 130) > 100, "pushed to the right");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), before);
}

/// A stroke with the current tool along `pts` (through the engine's pointer, as the shell
/// sends one).
fn stroke_along(e: &mut Engine, s: &mut State, pts: &[(f32, f32)]) {
    e.pointer(s, Phase::Down, at(pts[0].0, pts[0].1));
    for w in pts.windows(2) {
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            e.pointer(
                s,
                Phase::Move,
                Sample {
                    ms: i * 8,
                    pressure: 0.8,
                    ..at(
                        w[0].0 + (w[1].0 - w[0].0) * t,
                        w[0].1 + (w[1].1 - w[0].1) * t,
                    )
                },
            );
        }
    }
    let l = pts[pts.len() - 1];
    e.pointer(s, Phase::Up, at(l.0, l.1));
    e.painter.flush();
}

#[test]
fn smudge_pushes_the_paint_without_laying_colour() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.colour = [0.9, 0.1, 0.1, 1.0];
    block(&mut e, &mut s, [100.0, 100.0, 160.0, 160.0]);
    s.colour = [0.1, 0.2, 0.9, 1.0];
    block(&mut e, &mut s, [160.0, 100.0, 220.0, 160.0]);
    // (the colour picked is green: a smudge lays none of it)
    s.colour = [0.1, 0.9, 0.1, 1.0];
    let before = e.painter.layer_rgba(e.painter.active_layer());
    s.tool = Tool::Smudge;
    s.set_brush_px(20.0);
    stroke_along(&mut e, &mut s, &[(120.0, 130.0), (200.0, 130.0)]);
    let after = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    let px = |l: &[u8], x: usize, y: usize| {
        let i = (y * w + x) * 4;
        [l[i], l[i + 1], l[i + 2]]
    };
    let (b0, b1) = (px(&before, 175, 130), px(&after, 175, 130));
    assert!(
        b1[0] > b0[0] + 30,
        "red dragged into the blue: {b0:?} → {b1:?}"
    );
    let green = after
        .chunks(4)
        .filter(|p| p[3] > 100 && p[1] > 150 && p[0] < 100 && p[2] < 100)
        .count();
    assert_eq!(green, 0, "no green laid down");
    assert!(e.painter.undo());
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), before);
}

/// #1122: a big smudge drags the colours along as they are, rather than painting one muddy
/// colour over them. (Its speed: the GPU's, measured by hand in `smudge_sizes`.)
#[test]
fn a_big_smudge_drags_the_colours_along() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let cols = [[230u8, 60, 50], [250, 200, 40], [50, 90, 220]];
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let c = cols[(x / 30) % 3];
            px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    crate::shell::engine::frames::take_layer(&mut e, &mut s, "Stripes", &px);
    s.tool = Tool::Smudge;
    s.set_brush_px(160.0);
    assert!(s.brush_px() >= crate::shell::engine::brushes::SMEAR_FROM);
    stroke_along(&mut e, &mut s, &[(40.0, 150.0), (360.0, 150.0)]);
    let after = e.painter.layer_rgba(e.painter.active_layer());
    // along the stroke, the stripes' colours are still there, pulled into each other (a
    // muddy blob is one colour all the way)
    let row: Vec<[u8; 3]> = (120..330)
        .map(|x| {
            let i = (150 * w + x) * 4;
            [after[i], after[i + 1], after[i + 2]]
        })
        .collect();
    let spread = |c: usize| {
        let v: Vec<u8> = row.iter().map(|p| p[c]).collect();
        v.iter().max().unwrap() - v.iter().min().unwrap()
    };
    assert!(
        spread(0) > 60 && spread(2) > 60,
        "colours kept: red {} blue {}",
        spread(0),
        spread(2)
    );
    // and moved: the row is no longer the stripes as they were
    let moved = (120..330)
        .filter(|&x| {
            let i = (150 * w + x) * 4;
            after[i..i + 3] != px[i..i + 3]
        })
        .count();
    assert!(moved > 100, "the paint moved ({moved} px)");
    // nothing laid in the picked colour, and one undo puts it back
    assert!(e.painter.undo());
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), px);
}

#[test]
fn clone_copies_from_its_source_aligned_or_not() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.colour = [0.9, 0.5, 0.1, 1.0];
    block(&mut e, &mut s, [60.0, 60.0, 120.0, 120.0]);
    s.tool = Tool::Clone;
    s.set_brush_px(16.0);
    // no source yet: nothing painted
    let before = e.painter.layer_rgba(e.painter.active_layer());
    stroke_along(&mut e, &mut s, &[(250.0, 90.0), (290.0, 90.0)]);
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), before);
    // Alt+click sets it; a stroke 180 px to the right copies the block's paint there
    s.tooling.alt = true;
    click(&mut e, &mut s, (70.0, 90.0));
    s.tooling.alt = false;
    assert_eq!(s.tooling.clone_from, Some((70.0, 90.0)));
    stroke_along(&mut e, &mut s, &[(250.0, 90.0), (290.0, 90.0)]);
    let after = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    let i = (90 * w + 270) * 4;
    assert!(
        after[i + 3] > 200 && after[i] > 180 && after[i + 2] < 80,
        "copied: {:?}",
        &after[i..i + 4]
    );
    // aligned: the next stroke keeps the offset (copies from 180 px left of it)
    assert_eq!(e.clone_kept, Some((-180.0, 0.0)));
    s.tooling.clone_aligned = false;
    stroke_along(&mut e, &mut s, &[(250.0, 200.0), (260.0, 200.0)]);
    assert_eq!(
        e.clone_kept, None,
        "not aligned: each stroke starts at the source"
    );
}

/// Clone straight after the first stroke on an empty cel (the stroke starts its drawing),
/// with no frame drawn between: it copies that stroke's paint, not an empty layer (#341,
/// seen in the old app, where the stroke was still being put on the timeline).
#[test]
fn clone_right_after_the_first_stroke_on_an_empty_cel_copies_its_paint() {
    for all_layers in [false, true] {
        let (mut e, mut s) = sheet_engine();
        e.apply(&mut s, &Action::NewLayer);
        let layer = e.painter.active_layer();
        assert_eq!(e.painter.layer_drawing(layer), 0, "an empty cel");
        assert!(e.painter.layer_rgba(layer).chunks(4).all(|p| p[3] == 0));
        s.tool = Tool::Brush;
        s.brush_id = "deevad-liner".into();
        s.set_brush_px(14.0);
        s.colour = [0.1, 0.1, 0.8, 1.0];
        stroke_along(&mut e, &mut s, &[(40.0, 80.0), (160.0, 80.0)]);
        assert_ne!(
            e.painter.layer_drawing(layer),
            0,
            "the stroke started a drawing"
        );
        let ink = |e: &Engine| {
            e.painter
                .layer_rgba(layer)
                .chunks(4)
                .filter(|p| p[3] > 128)
                .count()
        };
        let first = ink(&e);
        assert!(first > 500, "the first stroke: {first} px");
        // at once: the Clone tool, Alt+click on the stroke, a stroke 120 px below it
        s.tool = Tool::Clone;
        s.tooling.clone_all_layers = all_layers;
        s.set_brush_px(20.0);
        s.tooling.alt = true;
        click(&mut e, &mut s, (40.0, 80.0));
        s.tooling.alt = false;
        stroke_along(&mut e, &mut s, &[(40.0, 200.0), (160.0, 200.0)]);
        let copied = e
            .painter
            .layer_rgba(layer)
            .chunks(4)
            .enumerate()
            .filter(|(i, p)| i / 400 >= 150 && p[3] > 128)
            .count();
        assert!(
            copied * 2 > first,
            "all layers {all_layers}: copied {copied} px of the first stroke's {first}"
        );
        // and undo takes only the copy
        assert!(e.apply(&mut s, &Action::Undo));
        assert_eq!(ink(&e), first);
    }
}

#[test]
fn a_gradient_drag_lays_one_undo_step() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.colour = [0.0, 0.0, 0.0, 1.0];
    s.tool = Tool::Gradient;
    let before = e.painter.layer_rgba(e.painter.active_layer());
    drag(&mut e, &mut s, (0.0, 150.0), (400.0, 150.0));
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    let a = |x: usize| l[(150 * w + x) * 4 + 3];
    // to see-through: solid at the start, fading out along the drag
    assert!(
        a(5) > 240 && a(200) > 90 && a(200) < 170 && a(395) < 15,
        "{} {} {}",
        a(5),
        a(200),
        a(395)
    );
    // radial, to a colour: the end colour at the far end
    assert!(e.painter.undo());
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), before);
    s.tooling.gradient_shape = brush::gradient::Shape::Radial;
    s.tooling.gradient_end = Some([0.0, 0.0, 1.0]);
    drag(&mut e, &mut s, (200.0, 150.0), (300.0, 150.0));
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let i = (150 * w + 390) * 4;
    assert!(
        l[i + 2] > 200 && l[i] < 40 && l[i + 3] > 240,
        "{:?}",
        &l[i..i + 4]
    );
    // a click (no drag) lays nothing
    let now = e.painter.layer_rgba(e.painter.active_layer());
    click(&mut e, &mut s, (50.0, 50.0));
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), now);
}

#[test]
fn the_pen_draws_a_path_strokes_and_fills_it() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Pen;
    s.colour = [0.1, 0.1, 0.1, 1.0];
    // (the demo's drawing is on the layer: changes are counted from it)
    let base = e.painter.layer_rgba(e.painter.active_layer());
    let changed = |e: &Engine| {
        e.painter
            .layer_rgba(e.painter.active_layer())
            .chunks(4)
            .zip(base.chunks(4))
            .filter(|(a, b)| a[3].abs_diff(b[3]) > 128)
            .count()
    };
    // three corners, the first again closes it
    for p in [
        (100.0, 100.0),
        (300.0, 100.0),
        (200.0, 250.0),
        (100.0, 100.0),
    ] {
        click(&mut e, &mut s, p);
    }
    assert_eq!(s.tooling.pen.anchors.len(), 3);
    assert!(s.tooling.pen.closed);
    other(&mut e, &mut s, "Pen: fill");
    let filled = changed(&e);
    let tri = 200.0 * 150.0 / 2.0;
    assert!(
        (filled as f32 - tri).abs() < tri * 0.08,
        "{filled} vs {tri}"
    );
    assert!(
        s.tooling.pen.anchors.is_empty(),
        "the path goes when it's used"
    );
    assert!(e.painter.undo());
    assert_eq!(changed(&e), 0, "the fill undone");
    // a curve: drag out of the first point, then stroke it (one undo step)
    drag(&mut e, &mut s, (50.0, 30.0), (50.0, 100.0));
    click(&mut e, &mut s, (350.0, 30.0));
    assert_ne!(s.tooling.pen.anchors[0].hout, s.tooling.pen.anchors[0].p);
    other(&mut e, &mut s, "Pen: back");
    assert_eq!(s.tooling.pen.anchors.len(), 1, "a point taken back");
    click(&mut e, &mut s, (350.0, 30.0));
    s.set_brush_px(6.0);
    other(&mut e, &mut s, "Pen: stroke");
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    // it bends: below the straight line between its ends
    let below = (55..120)
        .filter(|&y| {
            (100..300).any(|x| l[(y * w + x) * 4 + 3] > 128 && base[(y * w + x) * 4 + 3] < 128)
        })
        .count();
    assert!(
        below >= 4,
        "the curve dips (about 30 px for a 70 px handle): {below} rows"
    );
    assert!(e.painter.undo());
    assert_eq!(changed(&e), 0, "one undo step");
}

#[test]
fn measure_reads_length_and_angle() {
    let (mut e, mut s) = engine();
    s.tool = Tool::Measure;
    drag(&mut e, &mut s, (100.0, 200.0), (130.0, 160.0));
    assert_eq!(s.tooling.measure, Some([(100.0, 200.0), (130.0, 160.0)]));
    // 30, 40: 50 px, up and to the right at 53°
    assert_eq!(
        super::measure_text(s.tooling.measure.unwrap()),
        "50 px · 53°"
    );
    assert_eq!(
        super::measure_text([(0.0, 0.0), (-10.0, 0.0)]),
        "10 px · 0°"
    );
    assert_eq!(
        super::measure_text([(0.0, 0.0), (0.0, 10.0)]),
        "10 px · 90°"
    );
    // Shift: 15° steps
    s.tooling.shift = true;
    drag(&mut e, &mut s, (100.0, 200.0), (200.0, 195.0));
    s.tooling.shift = false;
    let m = s.tooling.measure.unwrap();
    assert!((m[1].1 - 200.0).abs() < 0.01, "flat: {m:?}");
    let (t, ..) = crate::shell::canvas::pill_of(&s);
    assert_eq!(t, "Measure");
}

/// A wobbly brush stroke from `a` to `b` (through the engine, as the pen sends one).
fn wobbly(e: &mut Engine, s: &mut State, a: (f32, f32), b: (f32, f32)) {
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    e.pointer(s, Phase::Down, at(a.0, a.1));
    for i in 1..=40 {
        let t = i as f32 / 40.0;
        let wob = (t * 20.0).sin() * 8.0;
        e.pointer(
            s,
            Phase::Move,
            Sample {
                ms: i * 8,
                pressure: 0.9,
                ..at(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t + wob)
            },
        );
    }
    e.pointer(s, Phase::Up, at(b.0, b.1));
    e.painter.flush();
}

#[test]
fn guides_hold_strokes_radial_symmetry_and_a_moved_centre() {
    let (mut e, mut s) = engine();
    s.tooling.guides_for = (e.painter.width(), e.painter.height());
    let blank = e.painter.layer_rgba(e.painter.active_layer());
    let ink_rows = |e: &Engine, x0: u32, x1: u32| {
        let w = e.painter.width();
        let l = e.painter.layer_rgba(e.painter.active_layer());
        (0..e.painter.height())
            .filter(|&y| (x0..x1).any(|x| l[((y * w + x) * 4 + 3) as usize] > 128))
            .count()
    };
    // the ruler: a wobbly stroke started by it runs straight along it
    let g = &mut s.tooling.guides;
    g.ruler = super::guides::Ruler {
        on: true,
        a: [50.0, 100.0],
        b: [350.0, 100.0],
    };
    s.view.zoom = 1.0;
    wobbly(&mut e, &mut s, (80.0, 104.0), (300.0, 104.0));
    let rows = ink_rows(&e, 100, 280);
    assert!(rows <= 10, "straight along the ruler: {rows} rows");
    assert!(e.painter.undo());
    s.tooling.guides.ruler.on = false;
    // drawing assist on a layer with a square grid: the stroke keeps across
    s.tooling.guides.grid.on = true;
    s.tooling.assist.push(e.painter.active_layer());
    wobbly(&mut e, &mut s, (80.0, 200.0), (300.0, 206.0));
    let rows = ink_rows(&e, 120, 280);
    assert!(rows <= 10, "kept across: {rows} rows");
    assert!(e.painter.undo());
    s.tooling.assist.clear();
    s.tooling.guides.grid.on = false;
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), blank);
    // radial symmetry, 4 copies round (200, 150): a stroke right of the centre shows above,
    // left and below it too
    s.tooling.guides.symmetry = super::guides::Symmetry {
        mode: "radial".into(),
        n: 4.0,
        c: [200.0, 150.0],
        mirror: false,
        rotational: false,
        angle: 0.0,
    };
    let l0 = e.painter.layer_rgba(e.painter.active_layer());
    s.tool = Tool::Brush;
    e.pointer(&mut s, Phase::Down, at(240.0, 150.0));
    for i in 1..=10 {
        e.pointer(
            &mut s,
            Phase::Move,
            Sample {
                ms: i * 8,
                ..at(240.0 + i as f32 * 3.0, 150.0)
            },
        );
    }
    e.pointer(&mut s, Phase::Up, at(270.0, 150.0));
    e.painter.flush();
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    let a = |x: usize, y: usize| l[(y * w + x) * 4 + 3];
    assert!(a(255, 150) > 100 && a(145, 150) > 100, "right and left");
    assert!(a(200, 95) > 100 && a(200, 205) > 100, "above and below");
    assert!(e.painter.undo());
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), l0);
    // a vertical mirror about a moved centre (x = 100)
    s.tooling.guides.symmetry = super::guides::Symmetry {
        mode: "vertical".into(),
        n: 6.0,
        c: [100.0, 150.0],
        mirror: false,
        rotational: false,
        angle: 0.0,
    };
    wobbly(&mut e, &mut s, (130.0, 250.0), (170.0, 250.0));
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let mirrored = (40..60).any(|x| (240..262).any(|y| l[(y * w + x) * 4 + 3] > 128));
    assert!(mirrored, "mirrored about x = 100");
}

#[test]
fn move_guides_drags_their_points() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.view.zoom = 1.0;
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    // (the guides fitted to this document first, as opening it does)
    super::sync_guides(&mut e, &mut s);
    s.tooling.guides = super::guides::with_perspective(&s.tooling.guides, 1, w, h);
    let vp = s.tooling.guides.perspective.vps[0];
    let before = e.painter.layer_rgba(e.painter.active_layer());
    s.tooling.move_guides = true;
    s.tool = Tool::Brush;
    drag(&mut e, &mut s, (vp[0], vp[1]), (vp[0] + 50.0, vp[1] - 30.0));
    assert_eq!(
        s.tooling.guides.perspective.vps[0],
        [vp[0] + 50.0, vp[1] - 30.0]
    );
    assert_eq!(
        e.painter.layer_rgba(e.painter.active_layer()),
        before,
        "nothing painted"
    );
    // off: the brush paints there
    s.tooling.move_guides = false;
    s.set_brush_px(10.0);
    drag(
        &mut e,
        &mut s,
        (vp[0] + 50.0, vp[1] - 30.0),
        (vp[0] + 90.0, vp[1] - 30.0),
    );
    assert_ne!(e.painter.layer_rgba(e.painter.active_layer()), before);
}

/// Ticks until the Adjust panel's preview has caught up with its settings.
fn adjust_settle(e: &mut Engine, s: &mut State) {
    let t = std::time::Instant::now();
    loop {
        e.tick(s, std::time::Instant::now());
        if !crate::shell::engine::adjust::busy(e) {
            e.tick(s, std::time::Instant::now());
            if !crate::shell::engine::adjust::busy(e) {
                break;
            }
        }
        assert!(t.elapsed().as_secs() < 20, "the preview never came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn adjust_previews_off_the_thread_applies_and_cancels() {
    use crate::shell::engine::adjust::{APPLY, CANCEL, OPEN};
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.colour = [0.9, 0.1, 0.1, 1.0];
    block(&mut e, &mut s, [50.0, 50.0, 150.0, 150.0]);
    let id = e.painter.active_layer();
    let before = e.painter.layer_rgba(id);
    let w = e.painter.width() as usize;
    let at = |l: &[u8]| {
        let i = (100 * w + 100) * 4;
        [l[i], l[i + 1], l[i + 2]]
    };
    // a hue turn: red goes towards green, previewed on the layer
    other(&mut e, &mut s, OPEN);
    assert!(s.adjust.is_some());
    s.adjust.as_mut().unwrap().hue = 120.0;
    adjust_settle(&mut e, &mut s);
    let shown = e.painter.layer_rgba(id);
    assert!(
        at(&shown)[1] > at(&shown)[0],
        "turned towards green: {:?}",
        at(&shown)
    );
    // the same as the painter's own preview
    let (mut e2, mut s2) = engine();
    e2.tick(&mut s2, std::time::Instant::now());
    s2.colour = [0.9, 0.1, 0.1, 1.0];
    block(&mut e2, &mut s2, [50.0, 50.0, 150.0, 150.0]);
    assert!(e2.painter.adjust_begin());
    e2.painter.adjust_preview(brush::adjust::ColourAdjust {
        hue: 120.0,
        ..Default::default()
    });
    assert_eq!(e2.painter.layer_rgba(e2.painter.active_layer()), shown);
    // Apply: one undo step
    other(&mut e, &mut s, APPLY);
    assert!(s.adjust.is_none());
    assert_eq!(e.painter.layer_rgba(id), shown);
    assert!(e.painter.undo());
    assert_eq!(e.painter.layer_rgba(id), before);
    // Cancel puts it back
    other(&mut e, &mut s, OPEN);
    s.adjust.as_mut().unwrap().brightness = -0.8;
    adjust_settle(&mut e, &mut s);
    assert_ne!(e.painter.layer_rgba(id), before);
    other(&mut e, &mut s, CANCEL);
    assert_eq!(e.painter.layer_rgba(id), before);
    // a filter, and curves (a darkening curve)
    other(&mut e, &mut s, OPEN);
    {
        let ui = s.adjust.as_mut().unwrap();
        ui.kind = crate::shell::engine::adjust::FILTER_KIND;
        ui.filter = super::super::adjust::FILTERS
            .iter()
            .position(|(id, _)| *id == "motion")
            .unwrap();
        ui.fa = [0.0, 30.0, 0.0, 0.0];
    }
    adjust_settle(&mut e, &mut s);
    let smeared = e.painter.layer_rgba(id);
    let edge = |l: &[u8]| l[(100 * w + 160) * 4 + 3];
    assert!(
        edge(&smeared) > edge(&before),
        "the motion blur smeared past the edge"
    );
    {
        let ui = s.adjust.as_mut().unwrap();
        ui.kind = 1;
        ui.curves[0] = vec![(0.0, 0.0), (1.0, 0.4)];
    }
    adjust_settle(&mut e, &mut s);
    let dark = e.painter.layer_rgba(id);
    assert!(at(&dark)[0] < at(&before)[0], "darker: {:?}", at(&dark));
    other(&mut e, &mut s, APPLY);
    assert_eq!(e.painter.layer_rgba(id), dark, "kept as previewed");
    // a locked layer can't be adjusted
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .props
        .clone();
    p.locked = true;
    e.painter.set_layer_props(id, p, false);
    other(&mut e, &mut s, OPEN);
    assert!(s.adjust.is_none());
    assert!(s.project.note.contains("can't be adjusted"));
}

// ---- batch 7: the fill's options, the lasso fill's, colour fill, colour flow ----

/// The demo's sheet with its drawings empty (Clean: drawings on frames 1–6, 7–12…).
fn sheet_engine() -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    s.workspace = crate::state::Workspace::Colour;
    let mut e = Engine::new(400, 300);
    e.tick(&mut s, std::time::Instant::now());
    (e, s)
}

fn go_to(e: &mut Engine, s: &mut State, f: u32) {
    assert!(e.apply(s, &Action::GoToFrame(f)));
    crate::shell::engine::frames::picture(e, s);
}

fn layer_alpha(e: &Engine, id: u32, x: u32, y: u32) -> u8 {
    let w = e.painter.width();
    e.painter.layer_rgba(id)[((y * w + x) * 4 + 3) as usize]
}

#[test]
fn fill_tolerance_and_this_layer_only() {
    let (mut e, mut s) = sheet_engine();
    // a ring on the lines' layer, then a new layer to colour on
    ring(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    let lines = e.painter.active_layer();
    e.apply(&mut s, &Action::NewLayer);
    let col = e.painter.active_layer();
    assert_ne!(col, lines);
    s.tool = Tool::Fill;
    // this layer only: it's empty, so the whole layer fills
    s.tooling.fill_all_layers = false;
    click(&mut e, &mut s, (150.0, 150.0));
    assert!(layer_alpha(&e, col, 20, 20) > 200, "everything filled");
    assert!(e.painter.undo());
    // what you see: only inside the ring
    s.tooling.fill_all_layers = true;
    click(&mut e, &mut s, (150.0, 150.0));
    assert!(layer_alpha(&e, col, 150, 150) > 200);
    assert_eq!(layer_alpha(&e, col, 20, 20), 0);
    assert!(e.painter.undo());
    // the lines from the reference layer, with what you see ignored (a block over it all on
    // another layer doesn't stop it)
    s.tooling.fill_ref = lines;
    e.apply(&mut s, &Action::NewLayer);
    block(&mut e, &mut s, [0.0, 0.0, 60.0, 300.0]);
    colour::activate(&mut e, &mut s, col);
    s.tool = Tool::Fill;
    s.tooling.fill_across = false;
    click(&mut e, &mut s, (150.0, 150.0));
    assert!(layer_alpha(&e, col, 150, 150) > 200);
    assert_eq!(
        layer_alpha(&e, col, 20, 20),
        0,
        "inside the reference's lines"
    );
}

#[test]
fn lasso_fill_erases_smooths_and_places_corners() {
    let (mut e, mut s) = engine();
    s.workspace = crate::state::Workspace::Colour;
    block(&mut e, &mut s, [40.0, 40.0, 200.0, 200.0]);
    let id = e.painter.active_layer();
    s.tool = Tool::Lasso;
    // Erase mode cuts the shape out
    s.tooling.lasso_erase = true;
    drag(&mut e, &mut s, (60.0, 60.0), (120.0, 60.0));
    e.pointer(&mut s, Phase::Down, at(60.0, 60.0));
    for p in [(120.0, 60.0), (120.0, 120.0), (60.0, 120.0)] {
        e.pointer(&mut s, Phase::Move, at(p.0, p.1));
    }
    e.pointer(&mut s, Phase::Up, at(60.0, 120.0));
    assert_eq!(layer_alpha(&e, id, 90, 90), 0, "cut out");
    assert!(layer_alpha(&e, id, 150, 150) > 200);
    // Alt as it ends flips it back to a fill
    s.tooling.alt = true;
    e.pointer(&mut s, Phase::Down, at(70.0, 70.0));
    for p in [(110.0, 70.0), (110.0, 110.0), (70.0, 110.0)] {
        e.pointer(&mut s, Phase::Move, at(p.0, p.1));
    }
    e.pointer(&mut s, Phase::Up, at(70.0, 110.0));
    s.tooling.alt = false;
    assert!(layer_alpha(&e, id, 90, 90) > 200, "filled again");
    // point by point: a click starts it, clicks place corners, Backspace takes one back,
    // Enter closes; the edges soft unless Hard edges
    s.tooling.lasso_erase = false;
    let (mut e, mut s) = engine();
    s.workspace = crate::state::Workspace::Colour;
    s.tool = Tool::Lasso;
    let id = e.painter.active_layer();
    let before = e.painter.layer_rgba(id);
    let mut ms = 0;
    let mut tap = |e: &mut Engine, s: &mut State, p: (f32, f32)| {
        ms += 1000;
        let mut a = at(p.0, p.1);
        a.ms = ms;
        e.pointer(s, Phase::Down, a);
        e.pointer(s, Phase::Up, a);
    };
    tap(&mut e, &mut s, (250.5, 50.5));
    assert!(s.tooling.poly);
    for p in [(350.5, 50.5), (300.0, 280.0), (350.5, 150.5)] {
        tap(&mut e, &mut s, p);
    }
    other(&mut e, &mut s, "Lasso: back");
    assert_eq!(s.tooling.lasso.len(), 3);
    tap(&mut e, &mut s, (250.5, 150.5));
    other(&mut e, &mut s, "Lasso: close");
    let l = e.painter.layer_rgba(id);
    let a = |l: &[u8], x: usize, y: usize| l[(y * 400 + x) * 4 + 3];
    assert!(a(&l, 300, 100) > 200 && a(&l, 380, 200) == a(&before, 380, 200));
    // a soft edge on the slanted side (the square's edges sit on pixel middles)
    assert!(
        a(&l, 250, 100) > 0 && a(&l, 250, 100) < 255,
        "{}",
        a(&l, 250, 100)
    );
}

#[test]
fn colour_fill_fills_each_selection_and_follows_the_colour() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let id = e.painter.active_layer();
    s.tool = Tool::Select;
    s.tooling.select_fill = true;
    s.colour = [1.0, 0.0, 0.0, 1.0];
    drag(&mut e, &mut s, (300.0, 200.0), (380.0, 280.0));
    let rgba = |e: &Engine| {
        let l = e.painter.layer_rgba(id);
        let i = (240 * 400 + 340) * 4;
        [l[i], l[i + 1], l[i + 2], l[i + 3]]
    };
    assert_eq!(rgba(&e), [255, 0, 0, 255]);
    // another colour: the fill changes, still one step
    s.colour = [0.0, 0.0, 1.0, 1.0];
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(rgba(&e), [0, 0, 255, 255]);
    assert!(e.painter.undo());
    assert_eq!(rgba(&e)[3], 0, "one undo takes it all");
    // Alt+click with the brush picks the colour
    assert!(e.painter.redo());
    s.tool = Tool::Brush;
    s.colour = [0.0, 1.0, 0.0, 1.0];
    s.tooling.alt = true;
    click(&mut e, &mut s, (340.0, 240.0));
    s.tooling.alt = false;
    assert!(s.colour[2] > 0.9 && s.colour[1] < 0.1, "{:?}", s.colour);
}

#[test]
fn a_fill_on_a_line_layer_goes_under_it_and_colour_layers_set_up() {
    let (mut e, mut s) = sheet_engine();
    e.apply(&mut s, &Action::NewLayer);
    let line = e.painter.active_layer();
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == line)
        .unwrap()
        .props
        .clone();
    p.name = "Ink".into();
    e.painter.set_layer_props(line, p, false);
    assert!(e.painter.set_lines_silent(line, true));
    // (the ring painted on the vector layer as pixels: the fill reads them)
    ring(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    e.tick(&mut s, std::time::Instant::now());
    let n = e.painter.layers().len();
    s.tool = Tool::Fill;
    // a plain layer right under the lines: the colour goes there
    let below = {
        let ls = e.painter.layers();
        ls[ls.iter().position(|l| l.id == line).unwrap() - 1].id
    };
    click(&mut e, &mut s, (150.0, 150.0));
    assert_eq!(e.painter.layers().len(), n);
    assert!(layer_alpha(&e, below, 150, 150) > 200);
    assert_eq!(layer_alpha(&e, line, 150, 150), 0);
    assert!(e.painter.undo());
    // locked: a new Colour layer under the lines takes it
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == below)
        .unwrap()
        .props
        .clone();
    p.locked = true;
    e.painter.set_layer_props(below, p, false);
    e.tick(&mut s, std::time::Instant::now());
    colour::activate(&mut e, &mut s, line);
    let edits = e.painter.edits();
    click(&mut e, &mut s, (150.0, 150.0));
    let ls = e.painter.layers();
    assert_eq!(ls.len(), n + 1, "a Colour layer made");
    let at = ls.iter().position(|l| l.id == line).unwrap();
    let colour = ls[at - 1].id;
    assert_eq!(ls[at - 1].props.name, "Colour");
    assert_eq!(
        e.painter.active_layer(),
        line,
        "the lines stay the ones drawn on"
    );
    assert!(layer_alpha(&e, colour, 150, 150) > 200);
    assert_eq!(layer_alpha(&e, colour, 20, 20), 0);
    let _ = edits;
    assert!(e.painter.undo());
    assert_eq!(
        e.painter.layers().len(),
        n,
        "one undo takes the layer and its fill"
    );
    // Set up colour layers on the lines
    let n = e.painter.layers().len();
    other(&mut e, &mut s, "Set up colour layers");
    let ls = e.painter.layers();
    assert_eq!(ls.len(), n + 4);
    let names: Vec<&str> = ls.iter().map(|l| l.props.name.as_str()).collect();
    let i = names.iter().position(|n| *n == "Ink").unwrap();
    assert_eq!(
        names[i - 3..=i + 1],
        [
            "Colour (Ink)",
            "Shadow (Ink)",
            "Highlight (Ink)",
            "Ink",
            "Tone lines (Ink)"
        ]
    );
    assert!(ls[i - 2].props.clip && ls[i - 2].props.blend == brush::Blend::Multiply);
    assert!(ls[i - 1].props.clip && ls[i - 1].props.blend == brush::Blend::Screen);
    assert_eq!(
        s.stages.get(&ls[i - 3].id).map(String::as_str),
        Some("flats")
    );
    assert_eq!(
        s.stages.get(&ls[i + 1].id).map(String::as_str),
        Some("tone")
    );
    assert_eq!(s.stages.get(&line).map(String::as_str), Some("clean"));
    assert_eq!(e.painter.active_layer(), ls[i - 3].id);
    assert_eq!((s.tool, s.tooling.fill_ref), (Tool::Fill, line));
    // one undo takes it all
    e.tick(&mut s, std::time::Instant::now());
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(e.painter.layers().len(), n);
}

/// The layer's straight RGB at (x, y).
fn layer_rgb(e: &Engine, id: u32, x: u32, y: u32) -> [u8; 3] {
    let w = e.painter.width();
    let i = ((y * w + x) * 4) as usize;
    let l = e.painter.layer_rgba(id);
    [l[i], l[i + 1], l[i + 2]]
}

/// S20-T01: the shading layers keep their tones; picking one paints in it.
#[test]
fn colour_layers_have_tones_and_picking_one_paints_in_it() {
    let (mut e, mut s) = sheet_engine();
    let line = e.painter.active_layer();
    ring(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    e.tick(&mut s, std::time::Instant::now());
    // the defaults: a cool violet on Multiply, a warm gold on Screen
    assert_eq!(s.tooling.shade_tone, colour::SHADOW_TONES[0].1);
    assert_eq!(colour::SHADOW_TONES[0].0, "Cool violet");
    assert_eq!(colour::HIGHLIGHT_TONES[0].0, "Warm gold");
    s.tooling.light_add = true;
    s.tooling.shade_tone = [0x9d, 0xb0, 0xe0];
    other(&mut e, &mut s, "Set up colour layers");
    e.tick(&mut s, std::time::Instant::now());
    let ls = e.painter.layers();
    let find = |n: &str| ls.iter().find(|l| l.props.name.starts_with(n)).unwrap();
    let (shadow, light) = (find("Shadow"), find("Highlight"));
    assert_eq!(shadow.props.blend, brush::Blend::Multiply);
    assert_eq!(light.props.blend, brush::Blend::Add, "Add, as chosen");
    let (shadow, light) = (shadow.id, light.id);
    assert_eq!(s.tones.get(&shadow), Some(&[0x9d, 0xb0, 0xe0]));
    assert_eq!(s.tones.get(&light), Some(&colour::HIGHLIGHT_TONES[0].1));
    // the Colour layer has none: its colour stays as it was
    s.colour = [0.9, 0.7, 0.6, 1.0];
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(s.colour, [0.9, 0.7, 0.6, 1.0]);
    // Shadow picked: the brush is in its tone, and a stroke there lays it
    colour::activate(&mut e, &mut s, shadow);
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(colour::tone_of(s.colour), [0x9d, 0xb0, 0xe0]);
    let strokes = s.tone_strokes;
    // (a flat under it first: the shadow is clipped to it)
    s.tool = Tool::Brush;
    drag(&mut e, &mut s, (130.0, 150.0), (170.0, 150.0));
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(s.tone_strokes, strokes + 1, "a stroke in its tone");
    let c = layer_rgb(&e, shadow, 150, 150);
    assert!(layer_alpha(&e, shadow, 150, 150) > 0);
    assert!(
        c.iter()
            .zip([0x9d, 0xb0, 0xe0])
            .all(|(a, b)| a.abs_diff(b) <= 3),
        "{c:?}"
    );
    // another colour picked on it: painted with that, the layer keeps its tone
    s.colour = [1.0, 0.0, 0.0, 1.0];
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(s.colour, [1.0, 0.0, 0.0, 1.0]);
    // Highlight picked: its tone
    colour::activate(&mut e, &mut s, light);
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(colour::tone_of(s.colour), colour::HIGHLIGHT_TONES[0].1);
    // undone: the layers and their tones go in one step
    let _ = line;
    while e.painter.layers().iter().any(|l| l.id == shadow) {
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, std::time::Instant::now());
    }
    assert!(s.tones.is_empty());
}

#[test]
fn add_shadow_and_highlight_layers_on_any_layer() {
    let (mut e, mut s) = sheet_engine();
    block(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    let base = e.painter.active_layer();
    e.tick(&mut s, std::time::Instant::now());
    let (n, depth) = (e.painter.layers().len(), e.painter.undo_depth());
    other(&mut e, &mut s, "Add shadow layer");
    e.tick(&mut s, std::time::Instant::now());
    let ls = e.painter.layers();
    assert_eq!(ls.len(), n + 1);
    let at = ls.iter().position(|l| l.id == base).unwrap();
    let sh = &ls[at + 1];
    assert!(sh.props.clip && sh.props.blend == brush::Blend::Multiply);
    assert!(sh.props.name.starts_with("Shadow"));
    assert_eq!(e.painter.active_layer(), sh.id, "picked");
    assert_eq!(s.tones.get(&sh.id), Some(&colour::SHADOW_TONES[0].1));
    assert_eq!(colour::tone_of(s.colour), colour::SHADOW_TONES[0].1);
    assert_eq!(e.painter.undo_depth(), depth + 1, "one step");
    // a highlight on the base too: Screen by default
    colour::activate(&mut e, &mut s, base);
    other(&mut e, &mut s, "Add highlight layer");
    e.tick(&mut s, std::time::Instant::now());
    let hl = e.painter.active_layer();
    let p = &e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == hl)
        .unwrap()
        .props;
    assert!(p.clip && p.blend == brush::Blend::Screen && p.name.starts_with("Highlight"));
    assert_eq!(s.tones.get(&hl), Some(&colour::HIGHLIGHT_TONES[0].1));
    // the choices cycle: the presets, then the colour painted with
    let list = colour::SHADOW_TONES;
    let mut t = list[0].1;
    for k in 1..list.len() {
        t = colour::next_tone(list, t, [1, 2, 3]);
        assert_eq!(t, list[k].1);
    }
    t = colour::next_tone(list, t, [1, 2, 3]);
    assert_eq!(t, [1, 2, 3]);
    assert_eq!(colour::tone_name(list, t), "Your colour");
    assert_eq!(colour::next_tone(list, t, [1, 2, 3]), list[0].1);
    assert_eq!(
        colour::tone_of_hex(&colour::tone_hex([0xa8, 0x9b, 0xd9])),
        Some([0xa8, 0x9b, 0xd9])
    );
    assert_eq!(colour::tone_of_hex("#zz0000"), None);
}

/// Ink bars (x0, y0, x1, y1) on the active layer, black.
fn ink_bars(e: &mut Engine, bars: &[[u32; 4]]) {
    let (w, h) = (e.painter.width(), e.painter.height());
    let mut cov = vec![0u8; (w * h) as usize];
    for b in bars {
        for y in b[1]..b[3] {
            for x in b[0]..b[2] {
                cov[(y * w + x) as usize] = 255;
            }
        }
    }
    assert!(e.painter.fill_mask(&cov, [0, 0, 0], 1.0));
}

/// A box (40–360 × 40–260) cut in four by a cross, with a 2 px gap in its upright.
fn four_rooms(e: &mut Engine) {
    ink_bars(
        e,
        &[
            [40, 40, 360, 43],
            [40, 257, 360, 260],
            [40, 40, 43, 260],
            [357, 40, 360, 260],
            [199, 43, 202, 99],
            [199, 101, 202, 257],
            [43, 149, 357, 152],
        ],
    );
}

/// S20-T03: every closed area flatted at once, each its own colour, one undo step.
#[test]
fn fill_all_regions_flats_every_area_under_the_lines() {
    let (mut e, mut s) = sheet_engine();
    let line = e.painter.active_layer();
    four_rooms(&mut e);
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Fill;
    s.panel.close_gaps = true;
    s.settings.fill_gap = 0;
    let (n, depth) = (e.painter.layers().len(), e.painter.undo_depth());
    other(&mut e, &mut s, "Fill all regions");
    e.tick(&mut s, std::time::Instant::now());
    // the plain layer under the lines takes them, picked, its lines from the line art
    let ls = e.painter.layers();
    assert_eq!(ls.len(), n);
    let at = ls.iter().position(|l| l.id == line).unwrap();
    let col = ls[at - 1].id;
    assert_eq!(e.painter.active_layer(), col);
    assert_eq!(s.tooling.fill_ref, line);
    assert!(
        s.project.note.starts_with("Filled 4 areas"),
        "{}",
        s.project.note
    );
    assert_eq!(e.painter.undo_depth(), depth + 1, "one step");
    let rooms = [(100, 100), (300, 100), (100, 200), (300, 200)];
    let cs: Vec<[u8; 3]> = rooms
        .iter()
        .map(|&(x, y)| layer_rgb(&e, col, x, y))
        .collect();
    for (i, &(x, y)) in rooms.iter().enumerate() {
        assert_eq!(layer_alpha(&e, col, x, y), 255);
        // the colours are the flats' (deterministic), each its own
        let want = ::colour::shade::flat_colour(i).map(|v| (v * 255.0).round() as u8);
        assert!(
            cs[i].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1),
            "{i}: {:?}",
            cs[i]
        );
        assert!(cs[..i].iter().all(|c| *c != cs[i]));
    }
    // left out: the outside and the lines' own middle (tucked only 2 px under them)
    assert_eq!(layer_alpha(&e, col, 10, 10), 0);
    assert_eq!(layer_alpha(&e, col, 380, 280), 0);
    assert_eq!(layer_alpha(&e, line, 100, 100), 0, "the lines untouched");
    // a click with the Fill recolours one area
    s.colour = [0.2, 0.4, 0.9, 1.0];
    click(&mut e, &mut s, (100.0, 100.0));
    assert_eq!(layer_rgb(&e, col, 100, 100), [51, 102, 230]);
    assert_eq!(layer_rgb(&e, col, 300, 100), cs[1]);
    // one undo takes the recolour, the next the flats
    assert!(e.painter.undo());
    assert_eq!(layer_rgb(&e, col, 100, 100), cs[0]);
    assert!(e.painter.undo());
    assert_eq!(layer_alpha(&e, col, 100, 100), 0);
    // no gaps closed: the gap joins the two top rooms
    s.panel.close_gaps = false;
    colour::activate(&mut e, &mut s, line);
    s.tooling.fill_ref = 0;
    assert_eq!(colour::fill_all(&mut e, &mut s), 3);
    // nothing plain under the lines: a new Colour layer made there, with the flats one step
    assert!(e.painter.undo());
    let mut p = e.painter.layers()[at - 1].props.clone();
    p.locked = true;
    e.painter.set_layer_props(col, p, false);
    colour::activate(&mut e, &mut s, line);
    let depth = e.painter.undo_depth();
    assert_eq!(colour::fill_all(&mut e, &mut s), 3);
    let ls = e.painter.layers();
    assert_eq!(ls.len(), n + 1);
    let at = ls.iter().position(|l| l.id == line).unwrap();
    assert_eq!(ls[at - 1].props.name, "Colour");
    assert_eq!(e.painter.active_layer(), ls[at - 1].id);
    assert_eq!(e.painter.undo_depth(), depth + 1);
    assert!(e.painter.undo());
    assert_eq!(e.painter.layers().len(), n);
}

/// S20-T03's target: a 1080p drawing of about 40 areas flatted in under a second, through
/// the app (`cargo test -p krayumi-native --release fill_all_at_1080p -- --ignored
/// --nocapture`).
#[test]
#[ignore = "a timing: run in release"]
fn fill_all_at_1080p() {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.onion = false;
    let mut e = Engine::new(1920, 1080);
    e.tick(&mut s, std::time::Instant::now());
    // a frame and an 8 × 5 grid inside it, each line 3 px, each with a 2 px gap
    let mut b = vec![[100, 100, 1820, 104], [100, 976, 1820, 980]];
    b.extend([[100, 100, 104, 980], [1816, 100, 1820, 980]]);
    for k in 1..8 {
        let x = 100 + k * 215;
        b.extend([[x, 104, x + 3, 500], [x, 502, x + 3, 976]]);
    }
    for k in 1..5 {
        let y = 100 + k * 175;
        b.extend([[104, y, 900, y + 3], [902, y, 1816, y + 3]]);
    }
    ink_bars(&mut e, &b);
    e.tick(&mut s, std::time::Instant::now());
    s.panel.close_gaps = true;
    s.settings.fill_gap = 0;
    let t = std::time::Instant::now();
    let n = colour::fill_all(&mut e, &mut s);
    let took = t.elapsed();
    println!("Fill all regions (the app), 1920 × 1080, {n} areas: {took:?}");
    assert_eq!(n, 40);
    if !cfg!(debug_assertions) {
        assert!(took.as_secs_f64() < 1.0, "{took:?}");
    }
}

#[test]
fn fill_all_regions_from_the_reference_on_the_layer_picked() {
    let (mut e, mut s) = sheet_engine();
    let line = e.painter.active_layer();
    four_rooms(&mut e);
    e.apply(&mut s, &Action::NewLayer);
    let col = e.painter.active_layer();
    e.tick(&mut s, std::time::Instant::now());
    s.tooling.fill_ref = line;
    s.panel.close_gaps = true;
    let n = e.painter.layers().len();
    assert_eq!(colour::fill_all(&mut e, &mut s), 4);
    assert_eq!(e.painter.layers().len(), n, "no layer made");
    assert_eq!(e.painter.active_layer(), col);
    assert_eq!(layer_alpha(&e, col, 300, 200), 255);
    // nothing closed round: nothing filled, no step, a note
    let (mut e, mut s) = sheet_engine();
    e.tick(&mut s, std::time::Instant::now());
    let (n, depth) = (e.painter.layers().len(), e.painter.undo_depth());
    assert_eq!(colour::fill_all(&mut e, &mut s), 0);
    assert_eq!(
        (e.painter.layers().len(), e.painter.undo_depth()),
        (n, depth)
    );
    assert!(s.project.note.starts_with("No closed areas"));
}

/// S20-T03: the wand with its lines from the reference selects exactly one area.
#[test]
fn the_wand_follows_the_reference_lines() {
    let (mut e, mut s) = sheet_engine();
    let line = e.painter.active_layer();
    four_rooms(&mut e);
    e.apply(&mut s, &Action::NewLayer);
    // a flat of one colour over all four rooms: the plain wand would take them all
    let (w, h) = (e.painter.width(), e.painter.height());
    assert!(
        e.painter
            .fill_mask(&vec![255; (w * h) as usize], [250, 200, 0], 1.0)
    );
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Wand;
    s.tooling.wand_all_layers = false;
    s.tooling.wand_lines_ref = true;
    s.tooling.paint_inside = line;
    s.panel.close_gaps = true;
    s.settings.fill_gap = 0;
    click(&mut e, &mut s, (100.0, 100.0));
    let m = e.painter.selection_mask();
    let sel = |x: u32, y: u32| m[(y * w + x) as usize] > 127;
    assert!(sel(100, 100) && sel(195, 145));
    assert!(!sel(300, 100), "the gap closed: not the next room");
    assert!(!sel(100, 200) && !sel(10, 10));
    assert_eq!(s.wand_line_picks, 1);
    // off: the plain wand takes the whole flat
    s.tooling.wand_lines_ref = false;
    click(&mut e, &mut s, (100.0, 100.0));
    assert!(e.painter.selection_mask()[(200 * w + 300) as usize] > 127);
    // on with no reference: the plain wand, and a note
    s.tooling.wand_lines_ref = true;
    s.tooling.paint_inside = 0;
    s.tooling.fill_ref = 0;
    click(&mut e, &mut s, (100.0, 100.0));
    assert!(s.project.note.contains("needs a reference"));
}

#[test]
fn a_fill_carries_through_the_next_frames() {
    let (mut e, mut s) = sheet_engine();
    let clean = s.sheet.tracks[0].layer;
    // the lines: a ring on drawing 1 (frames 1–6), the same ring moved on drawing 2 (7–12)
    colour::activate(&mut e, &mut s, clean);
    ring(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    e.tick(&mut s, std::time::Instant::now());
    go_to(&mut e, &mut s, 6);
    ring(&mut e, &mut s, [120.0, 110.0, 220.0, 210.0]);
    e.tick(&mut s, std::time::Instant::now());
    go_to(&mut e, &mut s, 0);
    // colour on a new layer, its lines from Clean, carried on
    e.apply(&mut s, &Action::NewLayer);
    let col = e.painter.active_layer();
    let ci = s.sheet.tracks.iter().position(|t| t.layer == col).unwrap();
    s.tool = Tool::Fill;
    s.tooling.fill_ref = clean;
    s.tooling.fill_across = true;
    s.colour = [0.2, 0.6, 0.9, 1.0];
    let ls = e.painter.edits();
    click(&mut e, &mut s, (150.0, 150.0));
    // (the next frames one a tick)
    while e.tools.carry.is_some() {
        e.tick(&mut s, std::time::Instant::now());
    }
    e.tick(&mut s, std::time::Instant::now());
    let t = &s.sheet.tracks[ci];
    let (d0, d1) = (t.drawing_at(0), t.drawing_at(6));
    assert!(
        d0 != 0 && d1 != 0 && d0 != d1,
        "a colour drawing for each line drawing"
    );
    assert_eq!(t.drawing_at(5), d0, "held as the lines");
    let a = |e: &mut Engine, d: u32, x: usize, y: usize| e.drawing_rgba(d)[(y * 400 + x) * 4 + 3];
    assert!(a(&mut e, d1, 205, 200) > 200, "the moved ring's inside");
    assert_eq!(a(&mut e, d1, 110, 105), 0, "outside the moved ring");
    assert!(
        s.project.note.starts_with("Filled on"),
        "{}",
        s.project.note
    );
    // one undo: the fills and the colour drawings' timing
    let _ = ls;
    assert!(e.apply(&mut s, &Action::Undo));
    let t = &s.sheet.tracks[ci];
    assert_eq!(t.drawing_at(6), 0, "the timing undone too: {:?}", t.cels);
    assert_eq!(t.drawing_at(0), 0, "{:?}", t.cels);
}

#[test]
fn a_dropped_colour_fills_spreads_and_carries_on() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let id = e.painter.active_layer();
    // a soft grey square on white: a low spread stops at it, a high one goes over it
    e.apply(&mut s, &Action::NewLayer);
    s.colour = [0.85, 0.85, 0.85, 1.0];
    block(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    let _ = id;
    e.apply(&mut s, &Action::NewLayer);
    let col = e.painter.active_layer();
    s.colour = [0.0, 0.0, 0.0, 1.0];
    s.tooling.fill_tolerance = 0.02;
    other(&mut e, &mut s, "Colour drop: 1 0 0 1 20 20");
    assert!(layer_alpha(&e, col, 20, 20) > 200, "filled where dropped");
    assert_eq!(layer_alpha(&e, col, 150, 150), 0, "not over the grey");
    assert_eq!(
        s.colour,
        [0.0, 0.0, 0.0, 1.0],
        "the colour painted with stays"
    );
    assert!(s.tooling.dropped.is_some());
    other(&mut e, &mut s, "Colour drop: spread 0.4");
    assert!(layer_alpha(&e, col, 150, 150) > 200, "spread over the grey");
    assert!(e.painter.undo());
    assert_eq!(
        layer_alpha(&e, col, 20, 20),
        0,
        "the drop and its spread: one step"
    );
    // Continue filling: a press fills with the dropped colour, until Done
    other(&mut e, &mut s, "Colour drop: 0 0 1 1 20 20");
    other(&mut e, &mut s, "Colour drop: continue");
    assert!(s.tooling.drop_continue.is_some() && s.tooling.dropped.is_none());
    s.tool = Tool::Brush;
    s.tooling.drop_continue = s.tooling.drop_continue.map(|(c, _)| (c, Tool::Brush));
    click(&mut e, &mut s, (150.0, 150.0));
    let l = e.painter.layer_rgba(col);
    let i = (150 * 400 + 150) * 4;
    assert_eq!(
        &l[i..i + 4],
        &[0, 0, 255, 255],
        "a press fills, the brush doesn't paint"
    );
    other(&mut e, &mut s, "Colour drop: done");
    assert!(s.tooling.drop_continue.is_none());
}

// ---- vector layers: Vector select, the line eraser ----

/// A vector layer with three horizontal strokes (y = 60, 120, 180) painted on it.
fn line_layer() -> (Engine, State, u32) {
    let (mut e, mut s) = sheet_engine();
    s.workspace = crate::state::Workspace::Draw;
    e.apply(&mut s, &Action::NewLayer);
    let line = e.painter.active_layer();
    assert!(e.painter.set_lines_silent(line, true));
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    for y in [60.0, 120.0, 180.0] {
        e.down(&s, 50.0, y, 1.0, (0.0, 0.0), 0);
        for i in 1..=50 {
            e.moved(50.0 + i as f32 * 4.0, y, 1.0, (0.0, 0.0), i * 8);
        }
        e.up();
    }
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(lines_tool::strokes_of(&mut e, line).len(), 3);
    (e, s, line)
}

#[test]
fn select_line_picks_moves_and_undoes() {
    let (mut e, mut s, line) = line_layer();
    s.tool = Tool::Lines;
    let before = e.painter.layer_rgba(line);
    // a tap picks the stroke under it; a drag moves it, one step
    drag(&mut e, &mut s, (150.0, 120.0), (150.0, 150.0));
    let sel = s.tooling.line_sel.clone().expect("picked");
    assert_eq!(sel.ids.len(), 1);
    e.tick(&mut s, std::time::Instant::now());
    let list = lines_tool::strokes_of(&mut e, line);
    let moved = list.iter().find(|x| x.id == sel.ids[0]).unwrap();
    assert!((moved.pts[1] - 150.0).abs() < 0.5, "{}", moved.pts[1]);
    assert_eq!(layer_alpha(&e, line, 150, 120), 0, "gone from where it was");
    assert!(layer_alpha(&e, line, 150, 150) > 200, "drawn where it went");
    assert!(layer_alpha(&e, line, 150, 60) > 200, "the others stay");
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(e.painter.layer_rgba(line), before, "undo: as it was");
    assert!((lines_tool::strokes_of(&mut e, line)[1].pts[1] - 120.0).abs() < 0.5);
    assert!(e.apply(&mut s, &Action::Redo));
    assert!(layer_alpha(&e, line, 150, 150) > 200);
    // a box picks two; the arrows nudge them, Delete takes them away
    s.tooling.line_sel = None;
    drag(&mut e, &mut s, (20.0, 40.0), (300.0, 160.0));
    assert_eq!(s.tooling.line_sel.as_ref().map(|x| x.ids.len()), Some(2));
    other(&mut e, &mut s, "Lines: nudge 0 10");
    assert!(layer_alpha(&e, line, 150, 70) > 200);
    other(&mut e, &mut s, "Lines: delete");
    assert_eq!(lines_tool::strokes_of(&mut e, line).len(), 1);
    assert_eq!(layer_alpha(&e, line, 150, 70), 0);
    assert!(layer_alpha(&e, line, 150, 180) > 200, "the third stays");
    // copy and paste: the copies a little further on, picked
    drag(&mut e, &mut s, (150.0, 180.0), (150.0, 180.0));
    other(&mut e, &mut s, "Lines: copy");
    other(&mut e, &mut s, "Lines: paste");
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 2);
    assert!(
        (list[1].pts[1] - 192.0).abs() < 0.5,
        "12 px on: {}",
        list[1].pts[1]
    );
    assert_eq!(
        s.tooling.line_sel.as_ref().unwrap().ids,
        [list[1].id.clone()]
    );
}

#[test]
fn picked_lines_take_the_colour_and_scale_from_a_corner() {
    let (mut e, mut s, line) = line_layer();
    s.tool = Tool::Lines;
    click(&mut e, &mut s, (150.0, 60.0));
    e.tick(&mut s, std::time::Instant::now());
    s.colour = [1.0, 0.0, 0.0, 1.0];
    e.tick(&mut s, std::time::Instant::now());
    let l = e.painter.layer_rgba(line);
    let i = (60 * 400 + 150) * 4;
    assert!(l[i] > 200 && l[i + 1] < 40, "red now: {:?}", &l[i..i + 4]);
    assert_eq!(lines_tool::strokes_of(&mut e, line)[0].color, "#ff0000");
    // the corner handle: scaled from the opposite corner (two picked: a box with height)
    s.tooling.line_sel = None;
    drag(&mut e, &mut s, (20.0, 40.0), (300.0, 140.0));
    e.tick(&mut s, std::time::Instant::now());
    let b = lines_tool::sel_box(&mut e, &s).unwrap();
    let h = lines_tool::transform_handles(b, s.view.zoom.max(1e-3));
    drag(&mut e, &mut s, h[2], (h[2].0 - (b[2] - b[0]) / 2.0, h[2].1));
    let x = &lines_tool::strokes_of(&mut e, line)[0];
    let xs: Vec<f32> = x.pts.chunks(6).map(|p| p[0]).collect();
    let w =
        xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min);
    assert!((w - (b[2] - b[0]) / 2.0).abs() < 12.0, "half as wide: {w}");
}

#[test]
fn the_eraser_on_a_line_layer_takes_whole_lines_or_leaves_a_mark() {
    let (mut e, mut s, line) = line_layer();
    s.tool = Tool::Eraser;
    s.eraser_id = "deevad-liner".into();
    s.set_brush_px(10.0);
    // whole lines: the strokes it crosses go, the others come back whole
    s.tooling.line_erase = super::lines_tool::LineErase::Whole;
    e.down(&s, 100.0, 40.0, 1.0, (0.0, 0.0), 0);
    for i in 1..=20 {
        e.moved(100.0, 40.0 + i as f32 * 5.0, 1.0, (0.0, 0.0), i * 8);
    }
    e.up();
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(
        lines_tool::strokes_of(&mut e, line).len(),
        1,
        "two crossed, gone"
    );
    assert_eq!(layer_alpha(&e, line, 200, 60), 0);
    assert!(
        layer_alpha(&e, line, 100, 180) > 200,
        "the one not crossed stays whole"
    );
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(
        lines_tool::strokes_of(&mut e, line).len(),
        3,
        "one undo brings them back"
    );
    assert!(layer_alpha(&e, line, 200, 60) > 200);
    // normal: an erase mark over them; they stay three, the gap stays
    s.tooling.line_erase = super::lines_tool::LineErase::Mark;
    e.down(&s, 100.0, 40.0, 1.0, (0.0, 0.0), 0);
    for i in 1..=20 {
        e.moved(100.0, 40.0 + i as f32 * 5.0, 1.0, (0.0, 0.0), i * 8);
    }
    e.up();
    e.tick(&mut s, std::time::Instant::now());
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 4);
    assert!(list[3].erase);
    assert_eq!(layer_alpha(&e, line, 100, 60), 0, "erased there");
    assert!(layer_alpha(&e, line, 200, 60) > 200);
    // moved, the mark goes with the stroke
    s.tool = Tool::Lines;
    drag(&mut e, &mut s, (200.0, 60.0), (200.0, 90.0));
    assert_eq!(layer_alpha(&e, line, 100, 90), 0, "the gap moved along");
    assert!(layer_alpha(&e, line, 200, 90) > 200);
}

/// S18-T47: the eraser's Cut splits the strokes it crosses into strokes of their own (the
/// same points and pressure, exactly the dabs they had), one undo step; each piece moves
/// on its own.
#[test]
fn the_eraser_cuts_line_strokes_into_pieces() {
    let (mut e, mut s, line) = line_layer();
    s.tool = Tool::Eraser;
    s.eraser_id = "deevad-liner".into();
    s.set_brush_px(10.0);
    s.tooling.line_erase = super::lines_tool::LineErase::Cut;
    let before = lines_tool::strokes_of(&mut e, line);
    e.down(&s, 100.0, 40.0, 1.0, (0.0, 0.0), 0);
    for i in 1..=20 {
        e.moved(100.0, 40.0 + i as f32 * 5.0, 1.0, (0.0, 0.0), i * 8);
    }
    e.up();
    e.tick(&mut s, std::time::Instant::now());
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 5, "two crossed, each in two; the third whole");
    assert!(list.iter().all(|x| !x.erase), "no erase mark kept");
    let pieces: Vec<&krayumi_together::lines::LineStroke> =
        list.iter().filter(|x| x.dabs.is_some()).collect();
    assert_eq!(pieces.len(), 4);
    // the pieces keep the stroke's own points (its pressure with them) and have new ids
    assert!(
        pieces
            .iter()
            .all(|p| p.pts == before[0].pts || p.pts == before[1].pts)
    );
    let ids: std::collections::HashSet<&str> = list.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids.len(), 5);
    assert!(!ids.contains(before[0].id.as_str()));
    // the gap is there and the rest as it was; the layer is exactly its strokes
    assert_eq!(layer_alpha(&e, line, 100, 60), 0, "cut there");
    assert!(layer_alpha(&e, line, 65, 60) > 200);
    assert!(layer_alpha(&e, line, 200, 60) > 200);
    assert!(layer_alpha(&e, line, 100, 180) > 200, "the one not crossed");
    assert_eq!(lines_tool::redraw_diff(&mut e, line), 0);
    // one undo: the whole strokes back
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(lines_tool::strokes_of(&mut e, line).len(), 3);
    assert!(layer_alpha(&e, line, 100, 60) > 200);
    assert!(e.apply(&mut s, &Action::Redo));
    assert_eq!(lines_tool::strokes_of(&mut e, line).len(), 5);
    // the right-hand piece moves on its own: the left one stays
    s.tool = Tool::Lines;
    drag(&mut e, &mut s, (200.0, 60.0), (200.0, 90.0));
    assert!(layer_alpha(&e, line, 200, 90) > 200, "moved");
    assert!(
        layer_alpha(&e, line, 65, 60) > 200,
        "the other piece stayed"
    );
    assert_eq!(layer_alpha(&e, line, 65, 90), 0);
}

/// S18-T47: Smudge with Bend on a vector layer pushes the strokes' points (smoothly, the
/// nearer the more); they stay editable strokes; one undo step.
#[test]
fn smudge_bends_line_strokes() {
    let (mut e, mut s, line) = line_layer();
    s.tool = Tool::Smudge;
    s.smudge_id = "deevad-liner".into();
    s.set_brush_px(24.0);
    s.tooling.line_bend = true;
    let before = lines_tool::strokes_of(&mut e, line);
    let p = |x: f32, y: f32, ms: u32| super::super::Sample {
        x,
        y,
        pressure: 1.0,
        tilt: (0.0, 0.0),
        ms,
    };
    // pushed down at x = 150 on the top line, 25 px
    e.pointer(&mut s, Phase::Down, p(150.0, 60.0, 0));
    for i in 1..=10 {
        e.pointer(&mut s, Phase::Move, p(150.0, 60.0 + i as f32 * 2.5, i * 8));
        e.tick(&mut s, std::time::Instant::now());
    }
    assert!(
        s.tooling.line_view.is_some(),
        "its path shows while bending"
    );
    e.pointer(&mut s, Phase::Up, p(150.0, 85.0, 100));
    e.tick(&mut s, std::time::Instant::now());
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 3, "still three strokes");
    assert!(
        list.iter().all(|x| !x.smudge && !x.erase),
        "no smudge stroke added"
    );
    // the top line dips at the pen, smoothly; its ends and the other lines stay
    let top = &list[0];
    let y_at = |x: f32| {
        top.pts
            .chunks(6)
            .min_by(|a, b| (a[0] - x).abs().total_cmp(&(b[0] - x).abs()))
            .unwrap()[1]
    };
    assert!(y_at(150.0) > 75.0, "pushed: {}", y_at(150.0));
    assert!(y_at(130.0) > 60.5 && y_at(130.0) < y_at(150.0), "eased");
    assert!((y_at(60.0) - 60.0).abs() < 0.5, "the end stays");
    assert_eq!(list[1].pts, before[1].pts, "the next line wasn't reached");
    // pressure kept along the bend
    assert!(top.pts.chunks(6).all(|q| (q[2] - 1.0).abs() < 1e-4));
    assert!(layer_alpha(&e, line, 150, 85) > 200);
    assert_eq!(
        layer_alpha(&e, line, 150, 60),
        0,
        "drawn again where it was"
    );
    assert_eq!(lines_tool::redraw_diff(&mut e, line), 0);
    // one undo
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(lines_tool::strokes_of(&mut e, line)[0].pts, before[0].pts);
    assert!(layer_alpha(&e, line, 150, 60) > 200);
}

/// A bend left half done (another tool picked mid-drag) is let go: no paths left on the
/// canvas, nothing changed; an eraser Cut that only grazes the strokes leaves the layer
/// exactly its strokes.
#[test]
fn a_bend_let_go_and_a_grazing_cut_leave_no_trace() {
    let (mut e, mut s, line) = line_layer();
    let before = lines_tool::strokes_of(&mut e, line);
    s.tool = Tool::Smudge;
    s.smudge_id = "deevad-liner".into();
    s.set_brush_px(24.0);
    s.tooling.line_bend = true;
    let p = |x: f32, y: f32, ms: u32| super::super::Sample {
        x,
        y,
        pressure: 1.0,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, p(150.0, 60.0, 0));
    e.pointer(&mut s, Phase::Move, p(150.0, 75.0, 8));
    e.tick(&mut s, std::time::Instant::now());
    assert!(s.tooling.line_view.is_some());
    s.tool = Tool::Brush;
    e.tick(&mut s, std::time::Instant::now());
    assert!(e.tools.lines.bend.is_none() && s.tooling.line_view.is_none());
    assert_eq!(lines_tool::strokes_of(&mut e, line), before);
    // the eraser's Cut grazing the top line's edge: nothing cut, nothing left out
    s.tool = Tool::Eraser;
    s.eraser_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    s.tooling.line_erase = super::lines_tool::LineErase::Cut;
    e.down(&s, 60.0, 52.0, 1.0, (0.0, 0.0), 0);
    for i in 1..=30 {
        e.moved(60.0 + i as f32 * 5.0, 52.0, 1.0, (0.0, 0.0), i * 8);
    }
    e.up();
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(lines_tool::strokes_of(&mut e, line).len(), 3);
    assert_eq!(
        lines_tool::redraw_diff(&mut e, line),
        0,
        "the layer is its strokes"
    );
}

/// Moving 2,000 picked strokes: each move under a frame at 165 Hz, done within 100 ms
/// of letting go (run in release: `--release -- --ignored lines_drag_timing`).
#[test]
#[ignore]
fn lines_drag_timing() {
    // 1080p, 2,000 strokes of 40 points across it (as batch 7 QA's)
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    (s.view.doc_w, s.view.doc_h) = (1920, 1080);
    let mut e = Engine::new(1920, 1080);
    e.tick(&mut s, std::time::Instant::now());
    e.apply(&mut s, &Action::NewLayer);
    let line = e.painter.active_layer();
    assert!(e.painter.set_lines_silent(line, true));
    e.tick(&mut s, std::time::Instant::now());
    let mut list = Vec::new();
    for k in 0..2000u32 {
        let (x, y) = ((k % 50) as f32 * 37.0 + 20.0, (k / 50) as f32 * 26.0 + 20.0);
        let mut st = crate::shell::engine::lines::new_stroke(
            format!("t{k}"),
            "deevad-liner",
            [0, 0, 0],
            1.0,
            1.0,
            4.0,
            k,
        );
        for i in 0..40 {
            st.pts.extend([
                x + i as f32 * 0.8,
                y + (i as f32 * 0.4).sin() * 6.0,
                0.8,
                0.0,
                0.0,
                0.008,
            ]);
        }
        list.push(st);
    }
    assert!(lines_tool::edit(&mut e, line, list.clone()));
    s.tool = Tool::Lines;
    s.tooling.line_sel = Some(lines_tool::LineSel {
        layer: line,
        drawing: e.painter.layer_drawing(line),
        ids: list.iter().map(|x| x.id.clone()).collect(),
    });
    e.pointer(&mut s, Phase::Down, at(960.0, 540.0));
    let mut times = Vec::new();
    for i in 1..=60 {
        let t0 = std::time::Instant::now();
        // (several pointer moves a frame, as a 500 Hz pen gives)
        for k in 0..3 {
            e.pointer(
                &mut s,
                Phase::Move,
                at(960.0 + i as f32 * 3.0 + k as f32, 540.0 + i as f32),
            );
        }
        e.tick(&mut s, std::time::Instant::now());
        times.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    let t1 = std::time::Instant::now();
    e.pointer(&mut s, Phase::Up, at(1140.0, 600.0));
    let up = t1.elapsed().as_secs_f64() * 1e3;
    let first = times[0];
    let mut rest = times[1..].to_vec();
    rest.sort_by(f64::total_cmp);
    eprintln!(
        "2000 strokes at 1080p: first frame {first:.0} ms, then p50 {:.2} max {:.2} ms a frame, let go {up:.0} ms; load {}",
        rest[rest.len() / 2],
        rest[rest.len() - 1],
        std::fs::read_to_string("/proc/loadavg")
            .unwrap_or_default()
            .trim()
    );
    assert!(lines_tool::strokes_of(&mut e, line)[0].pts[0] > 100.0);
}

#[test]
fn shift_drag_goes_straight_and_held_points_are_drawn() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let id = e.painter.active_layer();
    let base = e.painter.layer_rgba(id);
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(4.0);
    s.tooling.shift = true;
    // wobbling, mostly across: held to the horizontal through where it began
    e.down(&s, 60.0, 250.0, 1.0, (0.0, 0.0), 0);
    for i in 1..=60 {
        let wob = if i % 2 == 0 { 6.0 } else { -6.0 };
        e.moved(
            60.0 + i as f32 * 4.0,
            250.0 + wob + i as f32 * 0.3,
            1.0,
            (0.0, 0.0),
            i * 8,
        );
    }
    e.up();
    s.tooling.shift = false;
    let l = e.painter.layer_rgba(id);
    let changed = |x: usize, y: usize| {
        let i = (y * 400 + x) * 4;
        l[i..i + 4] != base[i..i + 4]
    };
    assert!(
        changed(70, 250),
        "drawn from the start: the held points too"
    );
    assert!(changed(250, 250));
    assert!(!changed(250, 262) && !changed(250, 240), "held straight");
    // a short stroke that never chose a direction: drawn as it went
    let before = e.painter.layer_rgba(id);
    s.tooling.shift = true;
    e.down(&s, 300.0, 100.0, 1.0, (0.0, 0.0), 0);
    for i in 1..=4 {
        e.moved(
            300.0 + i as f32 * 2.0,
            100.0 + i as f32 * 2.0,
            1.0,
            (0.0, 0.0),
            i * 8,
        );
    }
    e.up();
    s.tooling.shift = false;
    assert_ne!(
        e.painter.layer_rgba(id),
        before,
        "the short stroke was drawn"
    );
}

#[test]
fn each_text_is_its_own_layer_opened_again_by_a_click() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let n = e.painter.layers().len();
    s.tool = Tool::Text;
    s.tooling.text_style.size = 40.0;
    s.colour = [0.0, 0.0, 1.0, 1.0];
    click(&mut e, &mut s, (60.0, 80.0));
    let layer = s.tooling.text.as_ref().unwrap().layer;
    assert_eq!(e.painter.layers().len(), n + 1, "a text layer made for it");
    s.tooling.text.as_mut().unwrap().text = "Hello".into();
    other(&mut e, &mut s, "Text: changed");
    other(&mut e, &mut s, "Text: commit");
    let props = |e: &Engine| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == layer)
            .unwrap()
            .props
            .clone()
    };
    let spec = text::parse_text(&props(&e).text).expect("the layer keeps its text");
    assert_eq!(
        (spec.text.as_str(), spec.size, spec.color.as_str()),
        ("Hello", 40.0, "#0000ff")
    );
    assert!(
        (spec.y - (80.0 - 40.0 * 1.2 / 2.0)).abs() < 1.0,
        "{}",
        spec.y
    );
    // a click on it opens it again; a drag on the box moves it
    click(&mut e, &mut s, (spec.x + 10.0, spec.y + 20.0));
    let t = s.tooling.text.clone().expect("opened");
    assert_eq!((t.layer, t.text.as_str(), t.made), (layer, "Hello", false));
    drag(
        &mut e,
        &mut s,
        (spec.x + 10.0, spec.y + 20.0),
        (spec.x + 110.0, spec.y + 70.0),
    );
    s.tooling.text.as_mut().unwrap().spec.rotate = 30.0;
    s.tooling.text.as_mut().unwrap().spec.bold = true;
    other(&mut e, &mut s, "Text: changed");
    other(&mut e, &mut s, "Text: commit");
    let moved = text::parse_text(&props(&e).text).unwrap();
    assert_eq!((moved.x, moved.y), (spec.x + 100.0, spec.y + 50.0));
    assert!(moved.bold && moved.rotate == 30.0);
    // one undo step each: the change, then the text and its layer
    assert!(e.painter.undo());
    assert_eq!(text::parse_text(&props(&e).text).unwrap(), spec);
    assert!(e.painter.undo());
    assert_eq!(e.painter.layers().len(), n);
    // a new text left empty goes again
    click(&mut e, &mut s, (200.0, 200.0));
    assert_eq!(e.painter.layers().len(), n + 1);
    other(&mut e, &mut s, "Text: commit");
    assert_eq!(e.painter.layers().len(), n);
}

#[test]
fn painting_on_a_text_layer_asks_first_and_line_layers_convert() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Text;
    click(&mut e, &mut s, (60.0, 80.0));
    s.tooling.text.as_mut().unwrap().text = "Title".into();
    other(&mut e, &mut s, "Text: changed");
    other(&mut e, &mut s, "Text: commit");
    let id = e.painter.active_layer();
    let before = e.painter.layer_rgba(id);
    s.tool = Tool::Brush;
    drag(&mut e, &mut s, (50.0, 200.0), (150.0, 200.0));
    assert_eq!(s.tooling.rasterize_ask, Some(id), "asked");
    assert_eq!(e.painter.layer_rgba(id), before, "nothing painted yet");
    other(&mut e, &mut s, "Rasterize: no");
    assert!(s.tooling.rasterize_ask.is_none());
    drag(&mut e, &mut s, (50.0, 200.0), (150.0, 200.0));
    other(&mut e, &mut s, "Rasterize: yes");
    let l = |e: &Engine| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .clone()
    };
    assert!(l(&e).text.is_empty(), "plain pixels now");
    drag(&mut e, &mut s, (50.0, 200.0), (150.0, 200.0));
    assert_ne!(e.painter.layer_rgba(id), before, "painted");
    // a new vector layer; Convert to pixels
    let n = e.painter.layers().len();
    other(&mut e, &mut s, "Layer: new vector layer");
    let line = e.painter.active_layer();
    assert_eq!(e.painter.layers().len(), n + 1);
    assert!(l_lines(&e, line));
    other(&mut e, &mut s, "Layer: to pixels");
    assert!(!l_lines(&e, line));
    assert!(e.painter.undo());
    assert!(l_lines(&e, line), "one undo step");
}

fn l_lines(e: &Engine, id: u32) -> bool {
    e.painter
        .layers()
        .iter()
        .any(|l| l.id == id && l.props.lines)
}

/// A vector layer's redraw on every core lays the same pixels as one pass (the default
/// pencil, the liner and erase marks mixed, many tiles).
#[test]
fn many_lines_redrawn_on_every_core_paint_what_one_pass_paints() {
    let run = || {
        let mut s = State::demo();
        s.sheet.demo = false;
        (s.view.doc_w, s.view.doc_h) = (1920, 1080);
        let mut e = Engine::new(1920, 1080);
        e.tick(&mut s, std::time::Instant::now());
        e.apply(&mut s, &Action::NewLayer);
        let line = e.painter.active_layer();
        assert!(e.painter.set_lines_silent(line, true));
        let brushes = [
            crate::shell::engine::brushes::DEFAULT_BRUSH,
            "deevad-liner",
            crate::shell::engine::brushes::DEFAULT_ERASER,
        ];
        let list: Vec<_> = (0..300u32)
            .map(|k| {
                let (x, y) = ((k % 20) as f32 * 90.0 + 30.0, (k / 20) as f32 * 68.0 + 30.0);
                let id = brushes[(k % 3) as usize];
                let mut st = crate::shell::engine::lines::new_stroke(
                    format!("t{k}"),
                    id,
                    [(k * 40 % 255) as u8, 20, 90],
                    1.0 + (k % 4) as f32,
                    0.9,
                    6.0,
                    k,
                );
                st.erase = k % 3 == 2;
                for i in 0..40 {
                    st.pts.extend([
                        x + i as f32 * 3.0,
                        y + (i as f32 * 0.3).sin() * 20.0,
                        0.7,
                        0.0,
                        0.0,
                        0.008,
                    ]);
                }
                st
            })
            .collect();
        assert!(lines_tool::edit(&mut e, line, list));
        e.painter.layer_rgba(line)
    };
    let many = run();
    let one = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(run);
    assert!(one.chunks(4).filter(|p| p[3] > 0).count() > 10_000);
    let differ = many.iter().zip(&one).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "{differ} bytes differ");
}

#[test]
fn the_brush_can_follow_the_zoom() {
    let mut s = State::demo();
    s.brush_scale = 2.0;
    s.view.fit = 0.5;
    s.view.zoom = 1.0;
    assert_eq!(paint_scale(&s), 2.0, "off: as picked");
    s.settings.brush_follows_zoom = true;
    assert_eq!(
        paint_scale(&s),
        1.0,
        "zoomed in twice past fitting: half on the canvas"
    );
    s.view.zoom = 0.25;
    assert_eq!(paint_scale(&s), 4.0);
}

/// S18-T23: the Brush, the Eraser and Smudge each keep their own brush and size, and the
/// Eraser's and Smudge's come back after a restart; Smudge starts on the Brush's brush.
#[test]
fn brush_eraser_and_smudge_each_keep_their_own_brush_and_size() {
    use crate::shell::engine::brushes as br;
    let mut s = State::blank(crate::settings::Settings::default());
    assert_eq!(
        s.smudge_id, s.brush_id,
        "Smudge starts on the Brush's brush"
    );
    s.tool = Tool::Brush;
    s.sync_tool_brush();
    s.brush_scale = 2.0;
    s.tool = Tool::Smudge;
    s.sync_tool_brush();
    br::pick(&mut s, "deevad-2b-pencil");
    s.brush_scale = 0.5;
    s.tool = Tool::Eraser;
    s.sync_tool_brush();
    s.brush_scale = 4.0;
    s.tool = Tool::Brush;
    s.sync_tool_brush();
    assert_eq!(
        s.paint_brush(),
        br::STARTING_BRUSH,
        "the Brush's brush kept"
    );
    assert_eq!(s.brush_scale, 2.0, "the Brush's size back");
    s.tool = Tool::Smudge;
    s.sync_tool_brush();
    assert_eq!(s.paint_brush(), "deevad-2b-pencil");
    assert_eq!(s.brush_scale, 0.5, "Smudge's size back");
    s.tool = Tool::Eraser;
    s.sync_tool_brush();
    assert_eq!(s.brush_scale, 4.0, "the Eraser's size back");
    // a restart: the brushes and sizes come back from Settings
    let mut again = State::blank(s.settings.clone());
    assert_eq!(again.smudge_id, "deevad-2b-pencil");
    again.tool = Tool::Smudge;
    again.sync_tool_brush();
    assert_eq!(again.brush_scale, 0.5);
}

#[test]
fn a_new_project_starts_with_settings_brush_and_grid() {
    let mut set = crate::settings::Settings::default();
    let other = crate::shell::engine::brushes::brushes()
        .iter()
        .map(|b| b.id)
        .find(|b| {
            *b != crate::shell::engine::brushes::STARTING_BRUSH
                && crate::shell::engine::brushes::parsed(b).is_some()
        })
        .expect("another brush");
    set.default_brush = other.to_string();
    set.grid_size = 50;
    let s = State::blank(set.clone());
    assert_eq!(s.brush_id, other);
    assert_eq!(s.tooling.guides.grid.size, 50.0);
    set.default_brush = "no-such-brush".into();
    set.grid_size = 0;
    let s = State::blank(set);
    // (none, or none there: the round nib)
    assert_eq!(s.brush_id, crate::shell::engine::brushes::STARTING_BRUSH);
    assert_eq!(
        s.tooling.guides.grid.size,
        (s.view.doc_w.min(s.view.doc_h) as f32 / 8.0).round()
    );
}

#[test]
fn the_rulers_ends_drag_while_its_on() {
    let (mut e, mut s) = engine();
    s.tool = Tool::Brush;
    s.view.zoom = 1.0;
    s.tooling.move_guides = false;
    s.tooling.guides_for = (400, 300);
    s.tooling.guides.ruler.on = true;
    s.tooling.guides.ruler.a = [100.0, 150.0];
    s.tooling.guides.ruler.b = [300.0, 150.0];
    let before = painted(&e, [0, 0, 400, 300]);
    // its end dragged (no Move guides): the ruler turns, nothing painted
    drag(&mut e, &mut s, (300.0, 150.0), (300.0, 250.0));
    assert_eq!(s.tooling.guides.ruler.b, [300.0, 250.0]);
    assert_eq!(s.tooling.guides.ruler.a, [100.0, 150.0]);
    e.painter.flush();
    assert_eq!(painted(&e, [0, 0, 400, 300]), before, "nothing painted");
    // a stroke begun near its end (not on its handle) draws, held to the ruler
    let before = painted(&e, [0, 0, 400, 300]);
    drag(&mut e, &mut s, (108.0, 158.0), (200.0, 200.0));
    e.painter.flush();
    assert!(
        painted(&e, [0, 0, 400, 300]) > before,
        "a stroke by the ruler's end paints"
    );
    assert_eq!(s.tooling.guides.ruler.a, [100.0, 150.0], "the ruler stays");
    // the ruler off: a press there paints
    s.tooling.guides.ruler.on = false;
    drag(&mut e, &mut s, (300.0, 250.0), (350.0, 250.0));
    e.painter.flush();
    assert!(painted(&e, [0, 0, 400, 300]) > before, "painted");
}

/// Drag to adjust: with a filter open, a drag across the canvas sets its main setting
/// (right: more, left: less, kept to the slider) and paints nothing.
#[test]
fn a_drag_on_the_canvas_sets_the_filter() {
    use crate::shell::engine::adjust::{CANCEL, DRAG_SPAN, FILTERS, OPEN};
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    block(&mut e, &mut s, [50.0, 50.0, 150.0, 150.0]);
    let id = e.painter.active_layer();
    let before = e.painter.layer_rgba(id);
    other(&mut e, &mut s, OPEN);
    {
        let ui = s.adjust.as_mut().unwrap();
        ui.kind = crate::shell::engine::adjust::FILTER_KIND;
        ui.filter = FILTERS.iter().position(|(k, _)| *k == "gaussian").unwrap();
        ui.fa = [8.0, 0.0, 0.0, 0.0];
    }
    let span = e.painter.width() as f32 * DRAG_SPAN;
    drag(&mut e, &mut s, (100.0, 100.0), (100.0 + span / 2.0, 100.0));
    let r = s.adjust.as_ref().unwrap().fa[0];
    assert!(
        (r - 58.0).abs() < 0.5,
        "half the span: half the range up ({r})"
    );
    drag(&mut e, &mut s, (300.0, 100.0), (300.0 - span * 3.0, 120.0));
    assert_eq!(s.adjust.as_ref().unwrap().fa[0], 0.0, "kept to the slider");
    other(&mut e, &mut s, CANCEL);
    assert_eq!(e.painter.layer_rgba(id), before, "nothing painted");
    // with the panel shut, a drag paints again
    drag(&mut e, &mut s, (10.0, 10.0), (40.0, 10.0));
    assert_ne!(e.painter.layer_rgba(id), before);
}

/// Liquify's modes: a twirl held still keeps turning the paint (dabs from the tick), and
/// Reconstruct paints it back; the tool put down forgets the start.
#[test]
fn liquify_twirl_held_still_and_reconstruct() {
    use crate::shell::engine::tools::{LIQUIFY_HOLD, LIQUIFY_MODES};
    let mode = |n: &str| LIQUIFY_MODES.iter().position(|(k, _)| *k == n).unwrap();
    let (mut e, mut s) = engine();
    // (the first tick puts the drawing's own layer in)
    let mut now = std::time::Instant::now();
    e.tick(&mut s, now);
    block(&mut e, &mut s, [100.0, 100.0, 160.0, 160.0]);
    let id = e.painter.active_layer();
    let before = e.painter.layer_rgba(id);
    s.tool = Tool::Liquify;
    s.tooling.liquify_size = 40.0;
    s.tooling.liquify_mode = mode("twirl-left");
    // held still at the block's corner: only the tick's dabs change it
    e.pointer(&mut s, Phase::Down, at(160.0, 160.0));
    // (the clock from the press on: the dabs go by it)
    now = now.max(std::time::Instant::now());
    for _ in 0..20 {
        now += LIQUIFY_HOLD;
        e.tick(&mut s, now);
    }
    e.pointer(&mut s, Phase::Up, at(160.0, 160.0));
    let twirled = e.painter.layer_rgba(id);
    let diff = |a: &[u8], b: &[u8]| {
        a.chunks(4)
            .zip(b.chunks(4))
            .filter(|(p, q)| p[3].abs_diff(q[3]) > 40)
            .count()
    };
    assert!(diff(&before, &twirled) > 100, "turned while held still");
    // Reconstruct paints it back toward the start
    s.tooling.liquify_mode = mode("reconstruct");
    e.pointer(&mut s, Phase::Down, at(160.0, 160.0));
    now = now.max(std::time::Instant::now());
    for _ in 0..60 {
        now += LIQUIFY_HOLD;
        e.tick(&mut s, now);
    }
    e.pointer(&mut s, Phase::Up, at(160.0, 160.0));
    let back = e.painter.layer_rgba(id);
    assert!(
        diff(&before, &back) < diff(&before, &twirled) / 4,
        "mostly back"
    );
    // push doesn't dab held still
    s.tooling.liquify_mode = mode("push");
    let now_pic = e.painter.layer_rgba(id);
    e.pointer(&mut s, Phase::Down, at(130.0, 130.0));
    now = now.max(std::time::Instant::now());
    for _ in 0..5 {
        now += LIQUIFY_HOLD;
        e.tick(&mut s, now);
    }
    e.pointer(&mut s, Phase::Up, at(130.0, 130.0));
    assert_eq!(e.painter.layer_rgba(id), now_pic);
}

/// Drawing assistants: on a layer with drawing assist, a wobbly stroke started on an
/// ellipse follows it round; one with parallel lines at 0° comes out level.
#[test]
fn strokes_follow_the_assistants() {
    use super::assistants::new_assistant;
    let (mut e, mut s) = engine();
    s.tooling.guides_for = (e.painter.width(), e.painter.height());
    s.view.zoom = 1.0;
    s.tooling.assist.push(e.painter.active_layer());
    let ink_rows = |e: &Engine, x0: u32, x1: u32| {
        let w = e.painter.width();
        let l = e.painter.layer_rgba(e.painter.active_layer());
        (0..e.painter.height())
            .filter(|&y| (x0..x1).any(|x| l[((y * w + x) * 4 + 3) as usize] > 128))
            .count()
    };
    s.tooling.guides.assistants = vec![new_assistant("parallel", 400.0, 300.0)];
    wobbly(&mut e, &mut s, (80.0, 200.0), (300.0, 240.0));
    let rows = ink_rows(&e, 120, 280);
    assert!(rows <= 12, "level: {rows} rows");
    assert!(e.painter.undo());
    // an ellipse round (200, 150), 100 × 50: started on its right end, going down
    let mut el = new_assistant("ellipse", 400.0, 300.0);
    (el.x, el.y, el.rx, el.ry) = (200.0, 150.0, 100.0, 50.0);
    s.tooling.guides.assistants = vec![el];
    s.tool = Tool::Brush;
    e.pointer(&mut s, Phase::Down, at(300.0, 150.0));
    for i in 1..=40 {
        // (a rough quarter circle, wider than the ellipse)
        let t = i as f32 / 40.0 * std::f32::consts::FRAC_PI_2;
        e.pointer(
            &mut s,
            Phase::Move,
            at(200.0 + 105.0 * t.cos(), 150.0 + 80.0 * t.sin()),
        );
    }
    e.pointer(&mut s, Phase::Up, at(200.0, 230.0));
    let w = e.painter.width();
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let a = |x: u32, y: u32| l[((y * w + x) * 4 + 3) as usize];
    // on the ellipse at its bottom (200, 200), not out where the pen went (200, 230)
    assert!((195..206).any(|y| a(200, y) > 128), "on the ellipse");
    assert!(a(200, 228) < 40, "not where the pen went");
}

#[test]
fn the_selection_tools_show_plus_or_minus_by_the_pointer() {
    use crate::shell::canvas::select_badge_quads;
    use krayumi_ui::ui::Rect;
    let mut s = State::demo();
    s.home.shown = false;
    s.workspace = crate::state::Workspace::Draw;
    let card = Rect::new(0.0, 0.0, 400.0, 300.0);
    let at = Some((100.0, 100.0));
    s.tool = Tool::Lasso;
    s.tooling.select_mode = 0;
    // no keys, mode New: nothing; Shift: + (a disc, its rim, two bars); Alt: − (one bar)
    assert!(select_badge_quads(&s, card, at, (false, false), false, 1.0).is_empty());
    assert_eq!(
        select_badge_quads(&s, card, at, (true, false), false, 1.0).len(),
        4
    );
    assert_eq!(
        select_badge_quads(&s, card, at, (false, true), false, 1.0).len(),
        3
    );
    // the mode Add shows + with no key; off the canvas or another tool: nothing
    s.tooling.select_mode = 1;
    assert_eq!(
        select_badge_quads(&s, card, at, (false, false), false, 1.0).len(),
        4
    );
    assert!(select_badge_quads(&s, card, Some((500.0, 5.0)), (true, false), false, 1.0).is_empty());
    s.tool = Tool::Brush;
    assert!(select_badge_quads(&s, card, at, (true, false), false, 1.0).is_empty());
}

/// The magnetic lasso: a rough loop drawn a few pixels outside a dark square comes out on
/// the square's edges; without it, the loop as drawn.
#[test]
fn the_magnetic_lasso_snaps_to_the_edges() {
    let n = |e: &Engine| {
        e.painter
            .selection_mask()
            .iter()
            .filter(|&&v| v > 0)
            .count()
    };
    let lasso = |e: &mut Engine, s: &mut State| {
        s.tool = Tool::Lasso;
        let pts = [
            (144.0, 94.0),
            (256.0, 95.0),
            (255.0, 206.0),
            (145.0, 205.0),
            (144.0, 96.0),
        ];
        e.pointer(s, Phase::Down, at(pts[0].0, pts[0].1));
        for w in pts.windows(2) {
            for i in 1..=30 {
                let t = i as f32 / 30.0;
                e.pointer(
                    s,
                    Phase::Move,
                    at(
                        w[0].0 + (w[1].0 - w[0].0) * t,
                        w[0].1 + (w[1].1 - w[0].1) * t,
                    ),
                );
            }
        }
        e.pointer(s, Phase::Up, at(pts[4].0, pts[4].1));
    };
    let (mut e, mut s) = engine();
    let id = e.painter.active_layer();
    let mut rgba = vec![0u8; 400 * 300 * 4];
    for y in 100..200 {
        for x in 150..250 {
            rgba[(y * 400 + x) * 4..][..4].copy_from_slice(&[20, 20, 20, 255]);
        }
    }
    assert!(e.painter.replace_layer_rgba(id, &rgba, false));
    e.painter.flush();
    lasso(&mut e, &mut s);
    let rough = n(&e);
    assert!(rough > 11_500, "as drawn: {rough}");
    other(&mut e, &mut s, "Deselect");
    s.tooling.lasso_magnet = true;
    lasso(&mut e, &mut s);
    let snapped = n(&e);
    assert!(
        (9_300..=10_700).contains(&snapped),
        "on the square's edges: {snapped} (10 000)"
    );
}

/// Quick mask: the selection becomes a red layer that isn't the project's; a stroke
/// painted on it is selected when Q keeps it, and its steps leave the undo list; Escape
/// leaves the selection as it was.
#[test]
fn quick_mask_paints_the_selection() {
    use super::overlay::QUICK_MASK;
    let (mut e, mut s) = engine();
    let n = |e: &Engine| {
        e.painter
            .selection_mask()
            .iter()
            .filter(|&&v| v > 0)
            .count()
    };
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (20.0, 20.0), (120.0, 120.0));
    // (as the app does after each action: the marquee's step)
    e.painter.note_selection();
    let first = n(&e);
    assert!(first > 9000);
    let layers = e.painter.layers().len();
    let steps = e.painter.history_steps().0.len();
    let first_mask = e.painter.selection_mask();
    other(&mut e, &mut s, QUICK_MASK);
    let q = e.painter.quick_mask_layer();
    assert_ne!(q, 0);
    assert!(e.frames.previews.contains(&q), "not the project's");
    assert_eq!(s.tool, Tool::Brush);
    // a stroke well away from the selection, then Q
    s.brush_scale = 3.0;
    stroke_along(&mut e, &mut s, &[(250.0, 150.0), (350.0, 150.0)]);
    let t = s.sheet.tracks.iter().find(|t| t.layer == q).unwrap();
    assert!(t.cels.is_empty(), "no exposures for it");
    other(&mut e, &mut s, QUICK_MASK);
    assert_eq!(e.painter.quick_mask_layer(), 0);
    assert_eq!(e.painter.layers().len(), layers);
    assert_eq!(s.layers.len(), layers);
    let sel = e.painter.selection_mask();
    assert!(sel[150 * 400 + 300] > 0, "the stroke is selected");
    assert!(sel[50 * 400 + 50] > 0, "and what was before");
    assert!(n(&e) > first);
    // its strokes left the undo list; leaving it is one selection step (S18-T37)
    assert_eq!(
        e.painter.history_steps().0.len(),
        steps + 1,
        "its strokes left the undo list"
    );
    assert_eq!(e.painter.history_steps().0.last().unwrap().0, "Selection");
    let after = e.painter.selection_mask();
    assert!(e.painter.undo());
    assert_eq!(
        e.painter.selection_mask(),
        first_mask,
        "undo: the selection before it"
    );
    assert!(e.painter.redo());
    assert_eq!(e.painter.selection_mask(), after);
    assert!(s.tooling.selection.is_some());
    // Escape: as it was
    let before = e.painter.selection_mask();
    other(&mut e, &mut s, QUICK_MASK);
    stroke_along(&mut e, &mut s, &[(20.0, 250.0), (120.0, 250.0)]);
    other(&mut e, &mut s, "Escape");
    assert_eq!(e.painter.quick_mask_layer(), 0);
    assert_eq!(e.painter.selection_mask(), before);
}

/// Refine edge: the outline follows the settings live; Done keeps them, Cancel puts the
/// selection back.
#[test]
fn refine_edge_changes_the_selection_live_and_cancel_puts_it_back() {
    let (mut e, mut s) = engine();
    let n = |e: &Engine| {
        e.painter
            .selection_mask()
            .iter()
            .filter(|&&v| v > 127)
            .count()
    };
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (50.0, 50.0), (150.0, 150.0));
    let first = n(&e);
    let before = e.painter.selection_mask();
    s.dialogs.refine.show();
    super::refine_tick(&mut e, &mut s);
    s.dialogs.refine.shift = 10.0;
    super::refine_tick(&mut e, &mut s);
    let grown = n(&e);
    assert!(grown > first + 3000, "grown live: {first} → {grown}");
    // a second change starts from the selection as it was, not the grown one
    s.dialogs.refine.shift = 5.0;
    super::refine_tick(&mut e, &mut s);
    assert!(n(&e) < grown);
    s.dialogs.refine.open = false;
    s.dialogs.refine.cancelled = true;
    super::refine_tick(&mut e, &mut s);
    assert_eq!(e.painter.selection_mask(), before);
    // kept
    s.dialogs.refine.show();
    super::refine_tick(&mut e, &mut s);
    s.dialogs.refine.shift = -10.0;
    super::refine_tick(&mut e, &mut s);
    s.dialogs.refine.open = false;
    super::refine_tick(&mut e, &mut s);
    assert!(n(&e) < first);
    assert!(s.tooling.selection.is_some());
}

/// A curve assistant: a stroke started on it follows it, though the pen wanders; its four
/// points are handles that Move guides drags.
#[test]
fn strokes_follow_a_curve_assistant() {
    use super::assistants::new_assistant;
    // (the pen this far off the curve at its middle)
    const OFF: f32 = 15.0;
    let (mut e, mut s) = engine();
    // (no steady-lines string: it cuts across a curve's bend)
    s.settings.smoothing.brush = 0.0;
    s.settings.quick_shape = false;
    s.tooling.guides_for = (e.painter.width(), e.painter.height());
    s.view.zoom = 1.0;
    s.tooling.assist.push(e.painter.active_layer());
    // a gentle arch from (60, 200) to (340, 200), topping out at y = 125
    let mut c = new_assistant("spline", 400.0, 300.0);
    c.pts = vec![60.0, 200.0, 160.0, 100.0, 240.0, 100.0, 340.0, 200.0];
    s.tooling.guides.assistants = vec![c.clone()];
    s.tool = Tool::Brush;
    e.pointer(&mut s, Phase::Down, at(61.0, 199.0));
    for i in 1..=300 {
        // (the pen goes roughly along it, 15 px low: the stroke keeps to the arch)
        let t = i as f32 / 300.0;
        let u = 1.0 - t;
        let x = 60.0 * u * u * u + 480.0 * u * u * t + 720.0 * u * t * t + 340.0 * t * t * t;
        let y = 200.0 * u * u * u + 300.0 * u * u * t + 300.0 * u * t * t + 200.0 * t * t * t;
        e.pointer(
            &mut s,
            Phase::Move,
            at(x, y + OFF * (1.0 - (2.0 * t - 1.0).abs())),
        );
    }
    e.pointer(&mut s, Phase::Up, at(340.0, 200.0));
    // the stroke as drawn (before the brush's own lag): on the arch, not where the pen went
    let st = e.strokelog.strokes().last().expect("a stroke");
    let top: Vec<f32> = st
        .points
        .iter()
        .filter(|p| (p.0 - 200.0).abs() < 3.0)
        .map(|p| p.1)
        .collect();
    assert!(!top.is_empty());
    assert!(
        top.iter().all(|y| (*y - 125.0).abs() < 2.0),
        "on the arch's top: {top:?}"
    );
    let l = e.painter.layer_rgba(e.painter.active_layer());
    assert!(l.chunks(4).any(|p| p[3] > 128), "and painted");
    // its handles: the four points
    let hs = super::guide_handles(&s.tooling.guides, 1.0);
    assert_eq!(hs.len(), 4);
    s.tooling.move_guides = true;
    assert!(super::guide_pointer(
        &mut e,
        &mut s,
        Phase::Down,
        (340.0, 200.0)
    ));
    super::guide_pointer(&mut e, &mut s, Phase::Up, (350.0, 220.0));
    assert_eq!(&s.tooling.guides.assistants[0].pts[6..], &[350.0, 220.0]);
}

/// A light source is dragged whatever has the canvas: any tool, the Adjust panel open, a
/// crop up, and from its place on the edge while it's off the canvas (#1175).
#[test]
fn a_light_is_dragged_whatever_the_tool() {
    let (mut e, mut s) = engine();
    s.tooling.guides_for = (e.painter.width(), e.painter.height());
    s.view.zoom = 1.0;
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    let lighting = &mut s.tooling.guides.lighting;
    lighting.show = true;
    lighting.lamps = vec![super::guides::new_lamp(0, w, h)];
    lighting.lamps[0].at = [60.0, 60.0];
    let mut from = (60.0, 60.0);
    let drag = |e: &mut Engine, s: &mut State, from: (f32, f32), to: (f32, f32), what: &str| {
        e.pointer(s, Phase::Down, at(from.0, from.1));
        e.pointer(
            s,
            Phase::Move,
            at((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0),
        );
        e.pointer(s, Phase::Up, at(to.0, to.1));
        assert_eq!(
            s.tooling.guides.lighting.lamps[0].at,
            [to.0, to.1],
            "{what}"
        );
        assert!(!e.is_stroking(), "{what}: nothing drawn");
    };
    for (i, tool) in [
        Tool::Brush,
        Tool::Eraser,
        Tool::Smudge,
        Tool::Hand,
        Tool::Transform,
        Tool::Lines,
        Tool::Text,
        Tool::Fill,
        Tool::Liquify,
    ]
    .into_iter()
    .enumerate()
    {
        s.tool = tool;
        let to = (80.0 + 10.0 * i as f32, 90.0);
        drag(&mut e, &mut s, from, to, &format!("{tool:?}"));
        from = to;
    }
    s.tool = Tool::Brush;
    // the Adjust panel open: its press-and-drag doesn't get it
    e.apply(&mut s, &Action::Other("Adjustments".into()));
    assert!(s.adjust.is_some());
    drag(&mut e, &mut s, from, (120.0, 120.0), "Adjust open");
    s.adjust = None;
    // off the canvas: taken by its handle on the edge
    s.tooling.guides.lighting.lamps[0].at = [-500.0, h / 2.0];
    let pin = super::lamp_pin([-500.0, h / 2.0], w, h, 1.0);
    assert!(pin[0] >= 0.0, "{pin:?}");
    drag(
        &mut e,
        &mut s,
        (pin[0], pin[1]),
        (100.0, 100.0),
        "from the edge",
    );
    // hidden, a press there draws
    s.tooling.guides.lighting.show = false;
    e.pointer(&mut s, Phase::Down, at(100.0, 100.0));
    assert!(e.is_stroking(), "hidden: the brush draws");
    e.pointer(&mut s, Phase::Up, at(130.0, 100.0));
}

/// The Pen's path made a selection (Photoshop's path to selection): a square clicked
/// corner by corner selects its inside; the path goes.
#[test]
fn a_pen_path_becomes_the_selection() {
    let (mut e, mut s) = engine();
    s.tool = Tool::Pen;
    for p in [(50.0, 50.0), (150.0, 50.0), (150.0, 150.0), (50.0, 150.0)] {
        click(&mut e, &mut s, p);
    }
    assert!(s.tooling.pen.anchors.len() >= 4);
    other(&mut e, &mut s, "Pen: select");
    let n = e
        .painter
        .selection_mask()
        .iter()
        .filter(|&&v| v > 127)
        .count();
    assert!((9_500..=10_500).contains(&n), "the square's inside: {n}");
    assert!(s.tooling.pen.anchors.is_empty());
    assert!(s.tooling.selection.is_some());
}

/// Guide sets: the guides kept under a name, changed, and put back.
#[test]
fn guide_sets_put_the_guides_back() {
    use crate::shell::engine::guide_sets::{LOAD, SAVE, from_json, to_json};
    let (mut e, mut s) = engine();
    s.tooling.guides.assistants = vec![super::assistants::new_assistant("vanishing", 400.0, 300.0)];
    other(&mut e, &mut s, SAVE);
    assert_eq!(s.guide_sets.len(), 1);
    assert_eq!(s.guide_sets[0].name, "Guides 1");
    s.tooling.guides.assistants.clear();
    other(&mut e, &mut s, &format!("{LOAD}0"));
    assert_eq!(s.tooling.guides.assistants.len(), 1);
    // through the file's form
    let back = from_json(Some(&to_json(&s.guide_sets)));
    assert_eq!(back, s.guide_sets);
    assert!(from_json(Some(&serde_json::json!([{"name": "x"}, 3]))).is_empty());
    other(
        &mut e,
        &mut s,
        &format!("{}0", crate::shell::engine::guide_sets::DELETE),
    );
    assert!(s.guide_sets.is_empty());
}

/// Wrap-around: the canvas menu turns it on (kept with the guides); a stroke off the right
/// edge comes in at the left; the 3 × 3 preview repeats the picture.
#[test]
fn wrap_around_paints_a_seamless_tile() {
    let (mut e, mut s) = engine();
    s.settings.smoothing.brush = 0.0;
    other(&mut e, &mut s, super::WRAP);
    assert!(s.tooling.guides.wrap && e.painter.wrap());
    let (w, _) = (e.painter.width() as f32, e.painter.height() as f32);
    s.tool = Tool::Brush;
    stroke_along(&mut e, &mut s, &[(w - 30.0, 100.0), (w + 30.0, 100.0)]);
    let id = e.painter.active_layer();
    let l = e.painter.layer_rgba(id);
    let a = |x: usize, y: usize| l[(y * w as usize + x) * 4 + 3];
    assert!((95..106).any(|y| a(20, y) > 100), "came in at the left");
    // kept with the guides, read back
    let v = serde_json::to_value(&s.tooling.guides).unwrap();
    assert!(super::guides::read_guides(&v).unwrap().wrap);
    let d = std::env::temp_dir().join(format!("krayumi-tile-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let out = d.join("tiled.png");
    crate::shell::engine::files::save_tile_preview(&e, &out).unwrap();
    let img = image::open(&out).unwrap();
    assert_eq!(img.width(), e.painter.width() * 3);
    let _ = std::fs::remove_dir_all(&d);
    other(&mut e, &mut s, super::WRAP);
    assert!(!e.painter.wrap());
}

/// The box of layer `id`'s paint.
fn bx(e: &Engine, id: u32) -> [i64; 4] {
    e.painter.layer_box(id).expect("painted")
}

/// Align and distribute: the layers picked together line up, spread out with equal gaps,
/// each change one undo step.
#[test]
fn align_and_distribute_move_picked_layers_in_one_step() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    block(&mut e, &mut s, [20.0, 20.0, 60.0, 60.0]);
    let a = e.painter.active_layer();
    e.apply(&mut s, &Action::NewLayer);
    block(&mut e, &mut s, [150.0, 100.0, 210.0, 140.0]);
    let b = e.painter.active_layer();
    e.apply(&mut s, &Action::NewLayer);
    block(&mut e, &mut s, [300.0, 40.0, 330.0, 80.0]);
    let c = e.painter.active_layer();
    e.tick(&mut s, std::time::Instant::now());
    s.panel.layer_picks = vec![a, b, c];
    assert_eq!(crate::shell::engine::align::targets(&s).len(), 3);
    let tops = |e: &Engine| [bx(e, a)[1], bx(e, b)[1], bx(e, c)[1]];
    let before = tops(&e);
    let top = *before.iter().min().unwrap();
    other(&mut e, &mut s, "Align: top each");
    assert_eq!(tops(&e), [top; 3], "all on the top line");
    assert_eq!(s.aligns, 1);
    // equal gaps across the canvas
    other(&mut e, &mut s, "Align: gaps-x canvas");
    let (ba, bb, bc) = (bx(&e, a), bx(&e, b), bx(&e, c));
    assert_eq!(ba[0], 0, "the first at the canvas's left");
    assert_eq!(bc[2], 400, "the last at its right");
    let (g1, g2) = (bb[0] - ba[2], bc[0] - bb[2]);
    assert!((g1 - g2).abs() <= 1, "equal gaps: {g1} {g2}");
    // one undo: back to lined up only
    e.apply(&mut s, &Action::Undo);
    assert_eq!(tops(&e), [top; 3]);
    assert_ne!(bx(&e, a)[0], 0);
    e.apply(&mut s, &Action::Undo);
    assert_eq!(tops(&e), before);
    // two picked can't spread out; one layer lines up with the canvas
    s.panel.layer_picks = vec![a, b];
    other(&mut e, &mut s, "Align: gaps-x each");
    assert!(
        s.project.note.contains("three or more"),
        "{}",
        s.project.note
    );
    s.panel.layer_picks.clear();
    other(&mut e, &mut s, "Align: right canvas");
    assert_eq!(bx(&e, c)[2], 400);
}

/// A text layer lined up stays text, its box moved with it; a vector layer's strokes move
/// with its pixels and stay editable.
#[test]
fn aligned_text_and_line_layers_keep_what_they_are() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Text;
    click(&mut e, &mut s, (140.0, 160.0));
    // (the app ticks while the person types)
    e.tick(&mut s, std::time::Instant::now());
    let t = s.tooling.text.as_ref().unwrap().layer;
    s.tooling.text.as_mut().unwrap().text = "Hello".into();
    other(&mut e, &mut s, "Text: changed");
    e.tick(&mut s, std::time::Instant::now());
    other(&mut e, &mut s, "Text: commit");
    e.tick(&mut s, std::time::Instant::now());
    let spec_x = |e: &Engine| {
        let l = e.painter.layers().iter().find(|l| l.id == t).unwrap();
        let v: serde_json::Value = serde_json::from_str(&l.props.text).unwrap();
        v["x"].as_f64().unwrap()
    };
    let (x0, sx) = (bx(&e, t)[0], spec_x(&e));
    s.tool = Tool::Brush;
    other(&mut e, &mut s, "Align: left canvas");
    assert_eq!(bx(&e, t)[0], 0);
    assert!(
        (spec_x(&e) - (sx - x0 as f64)).abs() < 0.01,
        "the text's box moved as far"
    );
    assert!(
        e.painter
            .layers()
            .iter()
            .any(|l| l.id == t && !l.props.text.is_empty()),
        "still text"
    );
    // a vector layer
    other(&mut e, &mut s, "Layer: new vector layer");
    let l = e.painter.active_layer();
    e.tick(&mut s, std::time::Instant::now());
    block(&mut e, &mut s, [200.0, 100.0, 240.0, 130.0]);
    let d = e.painter.layer_drawing(l);
    let xs = |e: &mut Engine| {
        lines_tool::strokes_of_drawing(e, d)
            .iter()
            .flat_map(|st| {
                st.pts
                    .chunks(krayumi_together::lines::STRIDE)
                    .map(|q| q[0])
                    .collect::<Vec<_>>()
            })
            .fold(f32::MAX, f32::min)
    };
    let (lx, sx) = (bx(&e, l)[0], xs(&mut e));
    assert!(sx < 1e6, "strokes kept");
    other(&mut e, &mut s, "Align: left canvas");
    let dx = -lx as f32;
    assert_eq!(bx(&e, l)[0], 0);
    assert!(
        (xs(&mut e) - (sx + dx)).abs() < 0.01,
        "the strokes moved along"
    );
    assert!(l_lines(&e, l), "still a vector layer");
}

/// Stroke…: the line shows live, a change replaces it, Cancel takes it back (nothing to
/// redo), Done keeps it as one step.
#[test]
fn stroke_selection_shows_live_and_keeps_or_cancels() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (100.0, 100.0), (200.0, 180.0));
    assert!(s.tooling.selection.is_some());
    s.colour = krayumi_ui::theme::hex(0x16161A);
    let before = e.painter.history_steps().0.len();
    s.dialogs.stroke.show();
    s.dialogs.stroke.width = 6.0;
    crate::shell::engine::sel_stroke::tick(&mut e, &mut s);
    // outside: 6 px left of the edge
    assert!(px(&mut e, 96, 140)[0] < 60, "the line outside");
    assert!(px(&mut e, 92, 140)[0] > 200, "6 px wide");
    assert!(px(&mut e, 110, 140)[0] > 200, "inside untouched");
    // wider: the last one taken back, not added to
    s.dialogs.stroke.width = 12.0;
    crate::shell::engine::sel_stroke::tick(&mut e, &mut s);
    assert!(px(&mut e, 90, 140)[0] < 60);
    assert_eq!(e.painter.history_steps().0.len(), before + 1);
    // Cancel
    s.dialogs.stroke.open = false;
    s.dialogs.stroke.cancelled = true;
    crate::shell::engine::sel_stroke::tick(&mut e, &mut s);
    assert!(px(&mut e, 96, 140)[0] > 200, "gone");
    assert_eq!(e.painter.history_steps().0.len(), before);
    assert!(e.painter.history_steps().1.is_empty(), "nothing to redo");
    assert_eq!(s.sel_strokes, 0);
    // Done, inside with the brush
    s.dialogs.stroke.show();
    s.dialogs.stroke.at = 0;
    s.dialogs.stroke.kind = 1;
    crate::shell::engine::sel_stroke::tick(&mut e, &mut s);
    s.dialogs.stroke.open = false;
    crate::shell::engine::sel_stroke::tick(&mut e, &mut s);
    assert!(
        px(&mut e, 103, 140)[0] < 200,
        "the brush ran inside the edge"
    );
    assert!(px(&mut e, 92, 140)[0] > 200, "nothing outside");
    assert_eq!(e.painter.history_steps().0.len(), before + 1);
    assert_eq!(s.sel_strokes, 1);
    assert!(s.tooling.selection.is_some(), "still selected");
    // the action, for demos
    assert!(other(&mut e, &mut s, "Stroke selection: 4 outside line"));
    assert_eq!(s.sel_strokes, 2);
}

/// A colour picked from the screen (answered at once here) is the colour now and a recent
/// one.
#[test]
fn a_colour_picked_from_the_screen_is_the_colour_now() {
    let (mut e, mut s) = engine();
    // SAFETY: (tests in this binary don't read this variable elsewhere)
    unsafe { std::env::set_var("KRAYUMI_PICK_ANSWER", "#3366cc") };
    crate::shell::engine::pick_from_screen(&mut s);
    unsafe { std::env::remove_var("KRAYUMI_PICK_ANSWER") };
    e.tick(&mut s, std::time::Instant::now());
    assert!(s.screen_pick.is_none());
    assert_eq!(
        crate::shell::panel::hex_name(s.colour).to_lowercase(),
        "#3366cc"
    );
    assert_eq!(
        s.settings.recent_colours.first().map(String::as_str),
        Some("#3366cc")
    );
    assert_eq!(s.screen_picks, 1);
}

/// Pixel art (S14-T10): the Brush sets whole pixels in exactly the colour (no soft
/// edges), its diagonal lines pixel-perfect; the Eraser clears whole pixels; Fill fills
/// exactly one colour's touching pixels, dithered when asked; only the palette's colours
/// when limited; a colour swapped everywhere; each one undo step.
#[test]
fn pixel_art_sets_whole_pixels_fills_exactly_and_swaps() {
    use crate::shell::engine::pixel_art as pa;
    let (mut e, mut s) = engine();
    assert!(other(&mut e, &mut s, pa::ON));
    assert!(s.pixel.on && e.painter.nearest());
    assert_eq!(pa::size(&s), 1, "a pixel pencil starts 1 px");
    s.tool = Tool::Brush;
    s.colour = [0.8, 0.1, 0.2, 1.0];
    let base = s.tooling.history_done;
    // a diagonal: one pixel a row
    drag(&mut e, &mut s, (10.5, 10.5), (30.5, 30.5));
    assert_eq!(s.tooling.history_done, base + 1, "one step");
    let lay = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    let mut on = 0;
    for y in 8..34 {
        let row: Vec<usize> = (8..34).filter(|&x| lay[(y * w + x) * 4 + 3] > 0).collect();
        for &x in &row {
            let p = &lay[(y * w + x) * 4..(y * w + x) * 4 + 4];
            assert_eq!(
                p,
                &[204, 26, 51, 255],
                "exact colour, no soft edge at {x},{y}"
            );
        }
        if (10..=30).contains(&y) {
            assert_eq!(row.len(), 1, "row {y}: one pixel, {row:?}");
        }
        on += row.len();
    }
    assert_eq!(on, 21);
    // a hand-drawn staircase with doubled corners (right, down, right, down…): pixel-perfect
    // keeps only the diagonal
    let steps = [
        (40.5, 10.5),
        (41.5, 10.5),
        (41.5, 11.5),
        (42.5, 11.5),
        (42.5, 12.5),
        (43.5, 12.5),
        (43.5, 13.5),
    ];
    e.pointer(&mut s, Phase::Down, at(steps[0].0, steps[0].1));
    for p in &steps[1..] {
        e.pointer(&mut s, Phase::Move, at(p.0, p.1));
    }
    e.pointer(&mut s, Phase::Up, at(43.5, 13.5));
    let lay = e.painter.layer_rgba(e.painter.active_layer());
    let lit: Vec<(usize, usize)> = (9..15)
        .flat_map(|y| (39..45).map(move |x| (x, y)))
        .filter(|&(x, y)| lay[(y * w + x) * 4 + 3] > 0)
        .collect();
    assert_eq!(
        lit,
        vec![(40, 10), (41, 11), (42, 12), (43, 13)],
        "no doubled corners"
    );
    // the eraser takes whole pixels
    s.tool = Tool::Eraser;
    s.pixel.size = 3;
    click(&mut e, &mut s, (20.5, 20.5));
    let lay = e.painter.layer_rgba(e.painter.active_layer());
    assert_eq!(lay[(20 * w + 20) * 4 + 3], 0, "erased");
    e.apply(&mut s, &Action::Undo);
    let lay = e.painter.layer_rgba(e.painter.active_layer());
    assert_eq!(lay[(20 * w + 20) * 4 + 3], 255, "undone in one step");
    // fill: a closed 6×6 box filled inside only
    s.tool = Tool::Brush;
    s.pixel.size = 1;
    s.colour = [0.0, 0.0, 0.0, 1.0];
    for (a, b) in [
        ((50.5, 50.5), (56.5, 50.5)),
        ((56.5, 50.5), (56.5, 56.5)),
        ((56.5, 56.5), (50.5, 56.5)),
        ((50.5, 56.5), (50.5, 50.5)),
    ] {
        drag(&mut e, &mut s, a, b);
    }
    s.tool = Tool::Fill;
    s.colour = [0.0, 0.0, 1.0, 1.0];
    click(&mut e, &mut s, (53.5, 53.5));
    let lay = e.painter.layer_rgba(e.painter.active_layer());
    let at = |x: usize, y: usize| lay[(y * w + x) * 4..(y * w + x) * 4 + 4].to_vec();
    assert_eq!(at(53, 53), vec![0, 0, 255, 255]);
    assert_eq!(at(51, 55), vec![0, 0, 255, 255], "the whole inside");
    assert_eq!(at(50, 53), vec![0, 0, 0, 255], "the box stays");
    assert_eq!(at(58, 53)[3], 0, "outside untouched");
    // dither fill: half the pixels of another box
    s.tool = Tool::Brush;
    s.colour = [0.0, 0.0, 0.0, 1.0];
    for (a, b) in [
        ((70.5, 50.5), (79.5, 50.5)),
        ((79.5, 50.5), (79.5, 59.5)),
        ((79.5, 59.5), (70.5, 59.5)),
        ((70.5, 59.5), (70.5, 50.5)),
    ] {
        drag(&mut e, &mut s, a, b);
    }
    assert!(other(&mut e, &mut s, &format!("{}8", pa::DITHER)));
    s.tool = Tool::Fill;
    s.colour = [1.0, 0.0, 0.0, 1.0];
    click(&mut e, &mut s, (74.5, 54.5));
    let lay = e.painter.layer_rgba(e.painter.active_layer());
    let mut red = 0;
    for y in 51..59usize {
        for x in 71..79usize {
            let i = (y * w + x) * 4;
            if lay[i] == 255 && lay[i + 3] == 255 {
                red += 1;
            }
        }
    }
    assert_eq!(red, 32, "8 × 8 inside, half dithered");
    assert!(other(&mut e, &mut s, &format!("{}0", pa::DITHER)));
    // only the palette's colours
    assert!(other(&mut e, &mut s, pa::LIMIT));
    s.colour = [0.95, 0.05, 0.02, 1.0];
    let want = s
        .palette
        .iter()
        .min_by_key(|(_, c)| {
            let d = |k: usize| ((c[k] - s.colour[k]) * 255.0) as i32;
            d(0) * d(0) + d(1) * d(1) + d(2) * d(2)
        })
        .map(|(_, c)| c.map(|v| (v * 255.0).round() as u8))
        .unwrap();
    assert_eq!(pa::colour(&s), [want[0], want[1], want[2]]);
    assert!(other(&mut e, &mut s, pa::LIMIT));
    // swap black for green everywhere
    assert!(other(
        &mut e,
        &mut s,
        &format!("{}#000000 #00FF00", pa::SWAP)
    ));
    let lay = e.painter.layer_rgba(e.painter.active_layer());
    assert_eq!(
        lay[(50 * w + 50) * 4..(50 * w + 50) * 4 + 4],
        [0, 255, 0, 255]
    );
    assert!(s.project.note.starts_with("Swapped"));
    assert!(other(&mut e, &mut s, pa::OFF));
    assert!(!e.painter.nearest());
}

/// Pixel art's sprite sheet: the cut's frames in a grid with a JSON of where each is; ×2
/// makes each pixel a 2 × 2 square.
#[test]
fn a_sprite_sheet_and_its_json_are_written() {
    use crate::shell::engine::pixel_art as pa;
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, pa::ON);
    s.frames = 3;
    let dir = crate::paths::test_root().join("sprites");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("walk.png");
    assert_eq!(pa::sprite_sheet(&mut e, &s, &png, 2).unwrap(), 3);
    let img = image::open(&png).unwrap().to_rgba8();
    let (w, h) = (e.painter.width() * 2, e.painter.height() * 2);
    assert_eq!(img.dimensions(), (w * 2, h * 2), "2 × 2 grid of ×2 frames");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("walk.json")).unwrap()).unwrap();
    let f2 = &json["frames"]["walk 2"]["frame"];
    assert_eq!(
        (f2["x"].as_u64(), f2["y"].as_u64()),
        (Some(0), Some(h as u64))
    );
    assert_eq!(json["meta"]["image"], "walk.png");
    assert_eq!(json["meta"]["frameTags"][0]["to"], 2);
    // each pixel a square: the sheet's pixels come in identical pairs
    let row: Vec<_> = (0..20).map(|x| *img.get_pixel(x, 10)).collect();
    for k in 0..10 {
        assert_eq!(row[2 * k], row[2 * k + 1]);
    }
}

/// An image hose (S14-T11): Leaves paints varied leaves along a stroke in one step, and
/// the same stroke again puts down the very same leaves; a brush picked goes back to
/// brushing.
#[test]
fn an_image_hose_paints_varied_leaves_and_replays_them() {
    use crate::shell::engine::hose;
    let (mut e, mut s) = engine();
    e.apply(&mut s, &Action::Other(format!("{}Leaves", hose::PICK)));
    assert_eq!(s.hose.as_deref(), Some("Leaves"));
    assert!(hose::takes(&s));
    s.set_brush_px(40.0);
    let base = s.tooling.history_done;
    drag(&mut e, &mut s, (40.0, 150.0), (360.0, 150.0));
    assert_eq!(s.tooling.history_done, base + 1, "one step");
    let first = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    let green = |l: &[u8]| {
        (0..l.len() / 4)
            .filter(|&i| {
                l[i * 4 + 3] > 150 && l[i * 4 + 1] > l[i * 4] && l[i * 4 + 1] > l[i * 4 + 2]
            })
            .count()
    };
    assert!(green(&first) > 2000, "leaves painted: {}", green(&first));
    if let Ok(dir) = std::env::var("PP_SAVE") {
        let h = e.painter.height();
        image::save_buffer(
            format!("{dir}/hose-leaves.png"),
            &first,
            w as u32,
            h,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    // along the stroke, not far off it
    let far = (0..w).filter(|&x| first[(20 * w + x) * 4 + 3] > 0).count();
    assert_eq!(far, 0, "nothing 130 px away");
    // undo, the same stroke again: the same leaves
    e.apply(&mut s, &Action::Undo);
    assert_eq!(green(&e.painter.layer_rgba(e.painter.active_layer())), 0);
    drag(&mut e, &mut s, (40.0, 150.0), (360.0, 150.0));
    assert!(
        e.painter.layer_rgba(e.painter.active_layer()) == first,
        "replayed exactly"
    );
    // a brush picked: the hose is off
    crate::shell::engine::brushes::pick(&mut s, "deevad-liner");
    assert!(s.hose.is_none());
}

/// Thick paint (S14-T12): the layer gets its height (hidden) and its light (Overlay,
/// clipped); oil strokes pile paint at their edges, which the light shows; yellow dragged
/// through wet blue mixes green, after Dry it lies over; one step a stroke on all three.
#[test]
fn thick_paint_ridges_lit_wet_mixing_and_dry() {
    use crate::shell::engine::impasto as im;
    let (mut e, mut s) = engine();
    let base_layers = e.painter.layers().len();
    assert!(other(&mut e, &mut s, im::ON));
    let names: Vec<String> = e
        .painter
        .layers()
        .iter()
        .map(|l| l.props.name.clone())
        .collect();
    assert!(
        names.iter().any(|n| n.ends_with("· paint height")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|n| n.ends_with("· paint light")),
        "{names:?}"
    );
    assert!(e.painter.layers().len() >= base_layers + 2);
    let t = s.thick[0];
    assert_eq!(e.painter.active_layer(), t.colour, "still painting on it");
    let props = |e: &Engine, id: u32| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .clone()
    };
    assert!(!props(&e, t.height).visible && props(&e, t.height).locked);
    assert_eq!(props(&e, t.light).blend, brush::Blend::Overlay);
    assert!(props(&e, t.light).clip);
    assert!(im::takes(&e, &s));
    s.tool = Tool::Brush;
    s.set_brush_px(30.0);
    let w = e.painter.width() as usize;
    let get = |e: &Engine, id: u32, x: usize, y: usize| -> [u8; 4] {
        let l = e.painter.layer_rgba(id);
        l[(y * w + x) * 4..(y * w + x) * 4 + 4].try_into().unwrap()
    };
    // a blue stroke, left to right
    s.colour = [0.1, 0.25, 0.85, 1.0];
    let done = s.tooling.history_done;
    drag(&mut e, &mut s, (60.0, 100.0), (300.0, 100.0));
    assert_eq!(s.tooling.history_done, done + 1);
    let mid = get(&e, t.colour, 180, 100);
    assert!(mid[2] > mid[0] && mid[3] >= 245, "blue, covering: {mid:?}");
    // ridges: thicker near the stroke's edges than in its middle
    let hgt = |e: &Engine, y: usize| get(e, t.height, 180, y)[0];
    let (centre, edge) = (
        hgt(&e, 100),
        (hgt(&e, 89)
            .max(hgt(&e, 90))
            .max(hgt(&e, 111))
            .max(hgt(&e, 110))),
    );
    assert!(edge > centre, "ridges: centre {centre}, edge {edge}");
    // lit: the light isn't flat grey everywhere on the paint
    let lights: Vec<u8> = (84..117).map(|y| get(&e, t.light, 180, y)[0]).collect();
    assert!(
        lights.iter().any(|v| *v > 140) && lights.iter().any(|v| *v < 116),
        "{lights:?}"
    );
    // yellow dragged down through the wet blue: green where they meet
    s.colour = [1.0, 0.88, 0.2, 1.0];
    drag(&mut e, &mut s, (180.0, 60.0), (180.0, 140.0));
    let c = get(&e, t.colour, 180, 100);
    assert!(c[1] > c[0] && c[1] > c[2], "green where wet: {c:?}");
    // dry, then red over the blue lies over it
    assert!(other(&mut e, &mut s, im::DRY));
    s.colour = [0.9, 0.1, 0.1, 1.0];
    drag(&mut e, &mut s, (100.0, 60.0), (100.0, 140.0));
    let r = get(&e, t.colour, 100, 100);
    assert!(r[0] > 180 && r[2] < 90, "laid over, not mixed: {r:?}");
    if let Ok(dir) = std::env::var("PP_SAVE") {
        e.painter.flush();
        let (pw, ph) = (e.painter.width(), e.painter.height());
        image::save_buffer(
            format!("{dir}/thick-paint.png"),
            e.painter.rgba(),
            pw,
            ph,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    // undo: the red stroke gone from colour, height and light together
    let h_before = get(&e, t.height, 100, 100);
    e.apply(&mut s, &Action::Undo);
    let back = get(&e, t.colour, 100, 100);
    assert!(back[2] > back[0], "blue again: {back:?}");
    assert_ne!(
        get(&e, t.height, 100, 100),
        h_before,
        "its thickness undone too"
    );
    // a new light direction lights it again
    let before = get(&e, t.light, 180, 89);
    assert!(other(&mut e, &mut s, &format!("{}45 40 0.8", im::LIGHT)));
    assert_ne!(get(&e, t.light, 180, 89), before, "lit from the other side");
}

/// Thick paint's cost a move on a 4K canvas (run with --release --ignored): the slowest
/// move of a long stroke at 60 px, against the budget of a display frame and 4 ms.
#[test]
#[ignore = "a timing: cargo test --release -- --ignored thick_paint_speed"]
fn thick_paint_speed() {
    use crate::shell::engine::impasto as im;
    let mut s = State::demo();
    s.workspace = crate::state::Workspace::Draw;
    s.view.doc_w = 3840;
    s.view.doc_h = 2160;
    let mut e = Engine::new(3840, 2160);
    e.tick(&mut s, std::time::Instant::now());
    other(&mut e, &mut s, im::ON);
    s.tool = Tool::Brush;
    s.set_brush_px(60.0);
    s.colour = [0.2, 0.4, 0.8, 1.0];
    e.pointer(&mut s, Phase::Down, at(200.0, 1000.0));
    let mut worst = std::time::Duration::ZERO;
    let mut total = std::time::Duration::ZERO;
    let n = 400;
    for i in 1..=n {
        // a pen at 240 Hz moving 8 px a sample
        let t = std::time::Instant::now();
        e.pointer(
            &mut s,
            Phase::Move,
            at(
                200.0 + i as f32 * 8.0,
                1000.0 + (i as f32 * 0.05).sin() * 300.0,
            ),
        );
        let d = t.elapsed();
        worst = worst.max(d);
        total += d;
    }
    e.pointer(&mut s, Phase::Up, at(200.0 + n as f32 * 8.0, 1000.0));
    eprintln!(
        "thick paint: {:?} a move on average, {:?} at worst",
        total / n,
        worst
    );
}

/// Thick paint in animation: the height and light helpers follow the layer's timeline by
/// themselves (a new drawing, a hold changed), each of the layer's drawings with its own
/// helper drawings, so each frame keeps its own relief.
#[test]
fn thick_paint_helpers_follow_the_timeline() {
    use crate::shell::engine::impasto as im;
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, im::ON);
    let t = s.thick[0];
    let tick = |e: &mut Engine, s: &mut State| {
        e.tick(s, std::time::Instant::now());
    };
    tick(&mut e, &mut s);
    let track = |s: &State, l: u32| {
        s.sheet
            .tracks
            .iter()
            .find(|x| x.layer == l)
            .unwrap()
            .clone()
    };
    let same = |s: &State| {
        let c = track(s, t.colour);
        for helper in [t.height, t.light] {
            let h = track(s, helper);
            assert_eq!(h.cels.len(), c.cels.len(), "as many cels");
            for (a, b) in c.cels.iter().zip(&h.cels) {
                assert_eq!((a.hold, a.mark), (b.hold, b.mark), "same holds");
                assert_eq!(a.drawing == 0, b.drawing == 0, "empty where it's empty");
            }
        }
    };
    same(&s);
    // a stroke on the first frame
    s.tool = Tool::Brush;
    s.set_brush_px(30.0);
    s.frame = 0;
    drag(&mut e, &mut s, (60.0, 100.0), (260.0, 100.0));
    // a new drawing later on, and painted
    s.frame = track(&s, t.colour).end();
    e.apply(&mut s, &Action::NewDrawing);
    tick(&mut e, &mut s);
    same(&s);
    let c = track(&s, t.colour);
    assert!(c.cels.len() >= 2);
    let (h0, h1) = (
        track(&s, t.height).cels[0].drawing,
        track(&s, t.height).cels.last().unwrap().drawing,
    );
    assert_ne!(h0, h1, "each drawing its own helper drawing");
    // a hold changed on the layer: the helpers hold as long
    let ci = s
        .sheet
        .tracks
        .iter()
        .position(|x| x.layer == t.colour)
        .unwrap();
    s.sheet.tracks[ci].cels[0].hold += 3;
    tick(&mut e, &mut s);
    same(&s);
    assert_eq!(
        track(&s, t.light).cels[0].hold,
        track(&s, t.colour).cels[0].hold
    );
}

/// Pixel art's numbered palette: turned on, the drawing snaps to the palette; a palette
/// colour changed then changes every pixel of it on every frame (one step, undone in one);
/// colour cycling turns its colours round, and a still's sprite sheet gets a frame a step,
/// as an indexed PNG with the palette.
#[test]
fn a_numbered_palette_recolours_every_frame_and_colours_cycle() {
    use crate::shell::engine::pixel_art as pa;
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, pa::ON);
    s.palette = vec![
        ("A".into(), [1.0, 0.0, 0.0, 1.0]),
        ("B".into(), [0.0, 1.0, 0.0, 1.0]),
        ("C".into(), [0.0, 0.0, 1.0, 1.0]),
    ];
    s.tool = Tool::Brush;
    // frame 1: a nearly-red line (snapped by numbering)
    s.colour = [0.95, 0.05, 0.0, 1.0];
    drag(&mut e, &mut s, (10.5, 10.5), (30.5, 10.5));
    // a later frame with its own drawing, red too
    let end = s.sheet.tracks[s.active_layer].end();
    s.frame = end;
    e.apply(&mut s, &Action::NewDrawing);
    e.tick(&mut s, std::time::Instant::now());
    s.colour = [1.0, 0.0, 0.0, 1.0];
    drag(&mut e, &mut s, (10.5, 20.5), (30.5, 20.5));
    let lay = |e: &Engine, x: usize, y: usize| {
        let w = e.painter.width() as usize;
        let l = e.painter.layer_rgba(e.painter.active_layer());
        [
            l[(y * w + x) * 4],
            l[(y * w + x) * 4 + 1],
            l[(y * w + x) * 4 + 2],
        ]
    };
    // numbered: the first frame's near-red is now the palette's red
    other(&mut e, &mut s, pa::INDEXED_ON);
    assert!(s.pixel.indexed && s.pixel.limit_palette);
    s.frame = 0;
    e.apply(&mut s, &Action::GoToFrame(0));
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(lay(&e, 20, 10), [255, 0, 0], "snapped to the palette");
    // the palette's red made orange: both frames' red pixels follow, in one step
    let done = s.tooling.history_done;
    s.palette[0].1 = [1.0, 0.5, 0.0, 1.0];
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(s.tooling.history_done, done + 1, "one step");
    assert_eq!(lay(&e, 20, 10), [255, 128, 0], "this frame");
    e.apply(&mut s, &Action::GoToFrame(end));
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(lay(&e, 20, 20), [255, 128, 0], "the other frame too");
    // undone: the pixels and the palette's colour back together; redone: on again
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(lay(&e, 20, 20), [255, 0, 0]);
    assert_eq!(s.palette[0].1, [1.0, 0.0, 0.0, 1.0], "the palette too");
    e.apply(&mut s, &Action::Redo);
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(lay(&e, 20, 20), [255, 128, 0]);
    assert_eq!(pa::palette_bytes(&s)[0], [255, 128, 0]);
    // cycling: the colours go round
    let mut px = vec![255, 128, 0, 255, 0, 255, 0, 255, 9, 9, 9, 255];
    let cols = vec![[255, 128, 0], [0, 255, 0], [0, 0, 255]];
    pa::cycle_pixels(&mut px, &cols, 1);
    assert_eq!(px, vec![0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 255]);
    other(&mut e, &mut s, &format!("{}0 2 4", pa::CYCLE));
    assert_eq!(pa::cycle_colours(&s), cols);
    assert!(pa::cycle_now(&s).is_some());
    // a still's sprite sheet: a frame a step round, indexed with the palette
    s.frame = 0;
    e.apply(&mut s, &Action::GoToFrame(0));
    e.tick(&mut s, std::time::Instant::now());
    let dir = crate::paths::test_root().join("cycle-sheet");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let png_path = dir.join("cycle.png");
    s.frames = 1;
    assert_eq!(pa::sprite_sheet(&mut e, &s, &png_path, 1).unwrap(), 3);
    let dec = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&png_path).unwrap(),
    ));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Indexed);
    assert_eq!(
        reader.info().palette.as_ref().unwrap().len(),
        4 * 3,
        "see-through and 3"
    );
    let img = image::open(&png_path).unwrap().to_rgba8();
    let (w, h) = (e.painter.width(), e.painter.height());
    let p = |x: u32, y: u32| {
        let c = img.get_pixel(x, y);
        [c[0], c[1], c[2]]
    };
    assert_eq!(p(20, 10), [255, 128, 0], "step 0");
    assert_eq!(p(w + 20, 10), [0, 255, 0], "step 1");
    assert_eq!(p(20, h + 10), [0, 0, 255], "step 2");
    // off again
    other(&mut e, &mut s, pa::CYCLE_OFF);
    assert!(pa::cycle_now(&s).is_none());
}

#[test]
fn a_new_screentone_layer_shows_grey_paint_as_dots_and_cancel_puts_it_back() {
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, crate::shell::tone_ui::NEW_OP);
    let id = e.painter.active_layer();
    assert!(s.dialogs.style.open && s.dialogs.style.tone_mode);
    assert_eq!(s.dialogs.style.layer, id);
    // the window opens with the tone on: 60 lpi dots at 45°, a 600 dpi page
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    let t = s.dialogs.style.style.tone.expect("on as it opens");
    assert_eq!((t.lpi, t.angle, t.dpi), (60.0, 45.0, 600.0));
    s.dialogs.style.open = false;
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    crate::shell::engine::frames::sync(&mut e, &mut s);
    let i = s.sheet.tracks.iter().position(|t| t.layer == id).unwrap();
    assert!(s.layers[i].toned);
    // grey paint: ink or paper, hardly any grey between
    s.colour = [0.5, 0.5, 0.5, 1.0];
    block(&mut e, &mut s, [40.0, 40.0, 200.0, 160.0]);
    let (mut ink, mut paper, mut mid) = (0, 0, 0);
    for y in 60..140 {
        for x in 60..180 {
            let p = px(&mut e, x, y);
            let v = p[0] as u32;
            if v < 64 {
                ink += 1;
            } else if v > 192 {
                paper += 1;
            } else {
                mid += 1;
            }
        }
    }
    // a picture to look at (PP_SAVE=<folder>)
    if let Ok(dir) = std::env::var("PP_SAVE") {
        e.painter.flush();
        let (w, h) = (e.painter.width(), e.painter.height());
        let _ = krayumi_export::write_png(
            &std::path::Path::new(&dir).join("screentone-canvas.png"),
            e.painter.rgba(),
            w,
            h,
            &[],
            Default::default(),
        );
    }
    let all = (ink + paper + mid) as f32;
    assert!(
        (0.35..0.65).contains(&(ink as f32 / all)) && (mid as f32 / all) < 0.3,
        "{ink} ink, {paper} paper, {mid} between"
    );
    // the paint itself stays grey
    let l = e.painter.layer_rgba(id);
    let w = e.painter.width();
    let k = ((100 * w + 100) * 4) as usize;
    assert!(
        (100..160).contains(&l[k]),
        "the layer's own paint: {:?}",
        &l[k..k + 4]
    );
    // opened again and cancelled: the tone stays as it was; switched off and Done: gone
    s.dialogs.style.show_tone(id, "Screentone");
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    s.dialogs.style.style.tone = None;
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    s.dialogs.style.open = false;
    s.dialogs.style.cancelled = true;
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    let props = |e: &Engine| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .clone()
    };
    assert!(props(&e).style.tone.is_some(), "Cancel puts it back");
    s.dialogs.style.show_tone(id, "Screentone");
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    s.dialogs.style.style.tone = None;
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    s.dialogs.style.open = false;
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    assert!(props(&e).style.tone.is_none());
    let p = px(&mut e, 100, 100);
    assert!((100..160).contains(&p[0]), "grey again: {p:?}");
    // undo: the tone back
    e.apply(&mut s, &crate::state::Action::Undo);
    assert!(props(&e).style.tone.is_some());
    // a new screentone layer cancelled: no layer left
    let n = e.painter.layers().len();
    other(&mut e, &mut s, crate::shell::tone_ui::NEW_OP);
    assert_eq!(e.painter.layers().len(), n + 1);
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    s.dialogs.style.open = false;
    s.dialogs.style.cancelled = true;
    crate::shell::engine::layer_style_tick(&mut e, &mut s);
    assert_eq!(e.painter.layers().len(), n);
}

/// S18-T37: a marquee, Grow and Deselect are undo steps, in the same history as painting:
/// Ctrl+Z brings each selection back (with its outline); Reselect brings back the last.
#[test]
fn selection_changes_are_undo_steps_with_painting_and_reselect() {
    let (mut e, mut s) = engine();
    let act = |e: &mut Engine, s: &mut State, n: &str| {
        e.apply(s, &Action::Other(n.into()));
        e.tick(s, std::time::Instant::now());
    };
    s.tool = Tool::Select;
    drag(&mut e, &mut s, (50.0, 50.0), (150.0, 120.0));
    e.tick(&mut s, std::time::Instant::now());
    let first = e.painter.selection_mask();
    assert!(!first.is_empty() && s.tooling.selection.is_some());
    // a stroke inside it (painting stays in the same history)
    s.tool = Tool::Brush;
    drag(&mut e, &mut s, (60.0, 60.0), (140.0, 110.0));
    e.tick(&mut s, std::time::Instant::now());
    s.tooling.grow_px = 6.0;
    act(&mut e, &mut s, "Grow selection");
    let grown = e.painter.selection_mask();
    assert_ne!(grown, first);
    act(&mut e, &mut s, "Deselect");
    assert!(s.tooling.selection.is_none());
    // undo: grown, then the first, then the stroke
    e.apply(&mut s, &Action::Undo);
    assert_eq!(e.painter.selection_mask(), grown);
    assert!(s.tooling.selection.is_some(), "its outline back");
    e.apply(&mut s, &Action::Undo);
    assert_eq!(e.painter.selection_mask(), first);
    let painted_before = e.painter.history_steps().0.len();
    e.apply(&mut s, &Action::Undo);
    assert_eq!(
        e.painter.history_steps().0.len(),
        painted_before - 1,
        "then the stroke"
    );
    assert_eq!(
        e.painter.selection_mask(),
        first,
        "the stroke's undo leaves the selection"
    );
    e.apply(&mut s, &Action::Redo);
    e.apply(&mut s, &Action::Redo);
    e.apply(&mut s, &Action::Redo);
    assert!(s.tooling.selection.is_none(), "redone up to the deselect");
    // Reselect: the grown one back
    act(&mut e, &mut s, super::RESELECT);
    assert_eq!(e.painter.selection_mask(), grown);
    assert!(s.tooling.selection.is_some());
}

/// S18-T45: Copy puts what it took on the system's clipboard as a picture with its
/// transparency, and Copy canvas the whole picture (on transparency).
#[test]
fn copy_and_copy_canvas_hand_a_picture_to_other_apps() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Brush;
    drag(&mut e, &mut s, (60.0, 60.0), (140.0, 110.0));
    other(&mut e, &mut s, "Copy");
    let (px, w, h) = s.copy_picture.take().expect("a picture for the clipboard");
    assert!(
        w > 0 && w < 400 && h > 0 && h < 300,
        "the stroke's box: {w} × {h}"
    );
    assert_eq!(px.len(), (w * h * 4) as usize);
    assert!(px.chunks(4).any(|c| c[3] == 0), "transparency kept");
    assert!(px.chunks(4).any(|c| c[3] > 200));
    other(&mut e, &mut s, COPY_CANVAS);
    let (px, w, h) = s.copy_picture.take().expect("the whole canvas");
    assert_eq!((w, h), (400, 300));
    assert_eq!(
        px[3], 0,
        "no paper under it: transparent where nothing's painted"
    );
    let png = crate::shell::png_bytes(&px, w, h).unwrap();
    let mut d = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut back = vec![0; d.output_buffer_size().unwrap()];
    d.next_frame(&mut back).unwrap();
    assert_eq!(back, px, "the PNG is the picture");
}

/// S18-T38: three picked layers scaled and turned by typed values, kept as one undo step;
/// Fit to canvas; a moved box snaps onto the canvas's middle.
#[test]
fn picked_layers_transform_together_with_typed_values_and_snapping() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    // three layers, a stroke on each
    let mut ids = Vec::new();
    for (k, y) in [60.0f32, 120.0, 180.0].into_iter().enumerate() {
        if k > 0 {
            e.apply(&mut s, &Action::NewLayer);
            e.tick(&mut s, std::time::Instant::now());
        }
        s.tool = Tool::Brush;
        drag(&mut e, &mut s, (100.0, y), (200.0, y));
        e.tick(&mut s, std::time::Instant::now());
        ids.push(e.painter.active_layer());
    }
    s.panel.layer_picks = ids.clone();
    s.tool = Tool::Transform;
    let steps = e.painter.history_steps().0.len();
    let before: Vec<[f32; 4]> = ids
        .iter()
        .map(|&i| e.painter.layer_bounds(i).unwrap())
        .collect();
    other(&mut e, &mut s, &format!("{}{} {}", XF_SIZE, 200, 240));
    assert_eq!(e.painter.transform_layer_count(), 3, "all three lifted");
    other(&mut e, &mut s, &format!("{}{}", XF_ANGLE, 15));
    let b = s.tooling.transform.unwrap();
    let (sx, sy, a) = decompose(b.m);
    assert!(
        (a.to_degrees() - 15.0).abs() < 0.01 && sx > 1.5 && sy > 1.5,
        "{sx} {sy} {a}"
    );
    other(&mut e, &mut s, "Transform: commit");
    assert_eq!(e.painter.transform_layer_count(), 0);
    assert_eq!(
        e.painter.history_steps().0.len(),
        steps + 1,
        "one step for all three"
    );
    for (k, &i) in ids.iter().enumerate() {
        let now = e.painter.layer_bounds(i).unwrap();
        assert_ne!(now, before[k], "layer {k} changed");
    }
    assert!(e.painter.undo());
    for (k, &i) in ids.iter().enumerate() {
        assert_eq!(e.painter.layer_bounds(i).unwrap(), before[k], "back");
    }
    // Fit to canvas: the box fills the canvas's width or height, in its middle
    other(&mut e, &mut s, XF_FIT);
    let b = s.tooling.transform.unwrap();
    let c = b.corners();
    let (x0, x1) = (c[0].0.min(c[3].0), c[1].0.max(c[2].0));
    assert!((x1 - x0 - 400.0).abs() < 1.0 || (c[2].1 - c[0].1 - 300.0).abs() < 1.0);
    let mid = b.point(0, 0);
    assert!((mid.0 - 200.0).abs() < 0.5 && (mid.1 - 150.0).abs() < 0.5);
    other(&mut e, &mut s, "Escape");
    // a move near the middle snaps onto it
    s.tooling.transform = Some(XfBox {
        rect: [10.0, 10.0, 50.0, 30.0],
        m: geom::translate(167.0, 126.0),
        shape: crate::shell::view::MoveShape::Plain,
    });
    s.tooling.snap_boxes.clear();
    (s.view.doc_w, s.view.doc_h, s.view.zoom) = (400, 300, 1.0);
    s.tooling.shift = false;
    let m = snapped(&s, Grab::Move, s.tooling.transform.unwrap().m);
    let b = XfBox {
        m,
        ..s.tooling.transform.unwrap()
    };
    assert_eq!(b.point(0, 0), (200.0, 150.0), "the canvas's middle");
    s.tooling.transform = None;
}

/// S18-T38: Undo while transforming takes back the box's last change (a typed size, a
/// turn, a drag), Redo puts it again; the transform stays up, and Done is still one step.
#[test]
fn undo_while_transforming_steps_back_through_the_box() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let mut ids = Vec::new();
    for (k, y) in [60.0f32, 120.0].into_iter().enumerate() {
        if k > 0 {
            e.apply(&mut s, &Action::NewLayer);
            e.tick(&mut s, std::time::Instant::now());
        }
        s.tool = Tool::Brush;
        drag(&mut e, &mut s, (100.0, y), (200.0, y));
        e.tick(&mut s, std::time::Instant::now());
        ids.push(e.painter.active_layer());
    }
    s.panel.layer_picks = ids.clone();
    s.tool = Tool::Transform;
    let steps = e.painter.history_steps().0.len();
    other(&mut e, &mut s, &format!("{}{} {}", XF_SIZE, 200, 240));
    let sized = s.tooling.transform.unwrap();
    other(&mut e, &mut s, &format!("{}{}", XF_ANGLE, 15));
    let turned = s.tooling.transform.unwrap();
    assert_ne!(sized, turned);
    // a drag moves it
    drag(&mut e, &mut s, sized.point(0, 0), {
        let p = sized.point(0, 0);
        (p.0 + 30.0, p.1 + 20.0)
    });
    let dragged = s.tooling.transform.unwrap();
    assert_ne!(dragged, turned, "moved");
    // (the typed size put the box up: the turn and the drag are its steps)
    assert_eq!(s.tooling.xf_past.len(), 2);
    // Undo: back through the drag, the turn
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(s.tooling.transform, Some(turned), "the drag undone");
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(s.tooling.transform, Some(sized), "the turn undone");
    assert_eq!(e.painter.transform_layer_count(), 2, "still transforming");
    // Redo: the turn again
    assert!(e.apply(&mut s, &Action::Redo));
    assert_eq!(s.tooling.transform, Some(turned));
    // a new change drops what was undone
    other(&mut e, &mut s, &format!("{}{}", XF_ANGLE, 30));
    assert!(s.tooling.xf_next.is_empty());
    other(&mut e, &mut s, "Transform: commit");
    assert_eq!(
        e.painter.history_steps().0.len(),
        steps + 1,
        "Done: one step"
    );
    assert!(s.tooling.xf_past.is_empty(), "its own steps gone with it");
    // and Undo now is the painter's: the whole transform back
    let moved: Vec<_> = ids.iter().map(|&i| e.painter.layer_bounds(i)).collect();
    assert!(e.apply(&mut s, &Action::Undo));
    let back: Vec<_> = ids.iter().map(|&i| e.painter.layer_bounds(i)).collect();
    assert_ne!(moved, back);
}

/// The same with one layer (moved on the GPU): a drag undone puts the box back.
#[test]
fn undo_while_transforming_one_layer() {
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Brush;
    drag(&mut e, &mut s, (100.0, 100.0), (200.0, 140.0));
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Transform;
    other(&mut e, &mut s, "Transform");
    let start = s.tooling.transform.expect("up");
    let c = start.point(0, 0);
    drag(&mut e, &mut s, c, (c.0 + 40.0, c.1 + 10.0));
    let moved = s.tooling.transform.unwrap();
    assert_ne!(moved, start);
    other(&mut e, &mut s, "Transform: distort");
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(s.tooling.transform, Some(moved), "distort undone");
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(s.tooling.transform, Some(start), "the drag undone");
    assert!(
        e.float
            .as_ref()
            .is_some_and(|f| f.m == start.m && f.shape == start.shape)
    );
    other(&mut e, &mut s, "Transform: commit");
}

/// S19-T03: the tool's own gradient (three colours) in a diamond: the start's colour at the
/// start, the middle's halfway, one undo step.
#[test]
fn a_gradient_of_its_own_in_a_diamond() {
    use brush::gradient::{ColourStop, Ramp, Shape};
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Gradient;
    let stop = |at, colour| ColourStop {
        at,
        colour,
        mid: 0.5,
    };
    s.tooling.gradient_ramp = Some(Ramp::new(
        &[
            stop(0.0, [1.0, 0.0, 0.0]),
            stop(0.5, [0.0, 1.0, 0.0]),
            stop(1.0, [0.0, 0.0, 1.0]),
        ],
        &[],
    ));
    s.tooling.gradient_shape = Shape::Diamond;
    let before = e.painter.layer_rgba(e.painter.active_layer());
    drag(&mut e, &mut s, (200.0, 150.0), (300.0, 150.0));
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let w = e.painter.width() as usize;
    let px = |x: usize, y: usize| &l[(y * w + x) * 4..(y * w + x) * 4 + 4];
    assert!(
        px(200, 150)[0] > 230,
        "red at the start: {:?}",
        px(200, 150)
    );
    assert!(px(250, 150)[1] > 200, "green halfway: {:?}", px(250, 150));
    assert!(
        px(225, 175)[1] > 200,
        "a diamond: green halfway across too: {:?}",
        px(225, 175)
    );
    assert!(
        px(330, 150)[2] > 230,
        "blue past the end: {:?}",
        px(330, 150)
    );
    assert!(e.painter.undo());
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), before);
}

/// S19-T01: the puppet, mesh and perspective warps bend the paint, each kept as one undo
/// step (undo puts it back exactly).
#[test]
fn the_three_warps_bend_the_paint_in_one_step() {
    use super::warps::{self, WarpKind};
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Brush;
    s.set_brush_px(14.0);
    drag(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Transform;
    let before = e.painter.layer_rgba(e.painter.active_layer());
    let steps = e.painter.history_steps().0.len();
    let kept = |e: &mut Engine, s: &mut State| {
        other(e, s, "Transform: commit");
        assert!(s.tooling.warp.is_none() && s.tooling.transform.is_none());
        assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
        let now = e.painter.layer_rgba(e.painter.active_layer());
        assert!(e.painter.undo());
        assert_eq!(
            e.painter.layer_rgba(e.painter.active_layer()),
            before,
            "undo: back"
        );
        now
    };
    let ink_at = |l: &[u8], x: u32, y: u32| l[((y * 400 + x) * 4 + 3) as usize] > 100;
    // the puppet: a pin at each end, the right one lifted 60 px
    other(&mut e, &mut s, warps::PUPPET);
    let r = s.tooling.transform.expect("lifted").rect;
    let cy = (r[1] + r[3]) / 2.0;
    click(&mut e, &mut s, (r[0] + 4.0, cy));
    click(&mut e, &mut s, (r[2] - 4.0, cy));
    let Some(WarpKind::Puppet(p)) = s.tooling.warp.as_ref().map(|w| &w.kind) else {
        panic!("a puppet");
    };
    assert_eq!(p.pins.len(), 2);
    drag(&mut e, &mut s, (r[2] - 4.0, cy), (r[2] - 4.0, cy - 60.0));
    let l = kept(&mut e, &mut s);
    let ink_box = |l: &[u8]| {
        let mut b = [u32::MAX, u32::MAX, 0, 0];
        for y in 0..300u32 {
            for x in 0..400u32 {
                if ink_at(l, x, y) {
                    b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
                }
            }
        }
        b
    };
    let was = ink_box(&before);
    let now = ink_box(&l);
    assert!(
        (now[1] as f32) < was[1] as f32 - 30.0,
        "the right end went up: {was:?} {now:?}"
    );
    assert!(
        now[0].abs_diff(was[0]) <= 4,
        "the pinned left side stayed: {was:?} {now:?}"
    );

    // the mesh: its middle point pulled down 40 px
    other(&mut e, &mut s, warps::MESH);
    let Some(WarpKind::Mesh(m)) = s.tooling.warp.as_ref().map(|w| w.kind.clone()) else {
        panic!("a mesh");
    };
    assert_eq!((m.cols, m.rows), (4, 4));
    let mid = m.points[2 * 5 + 2];
    drag(&mut e, &mut s, mid, (mid.0, mid.1 + 40.0));
    let l = kept(&mut e, &mut s);
    let now = ink_box(&l);
    assert!(
        now[3] > was[3] + 10,
        "the middle went down: {was:?} {now:?}"
    );
    assert!(now[0].abs_diff(was[0]) <= 4, "its left side stayed");
    // the perspective warp: pulled (not laid out), the right plane's top right corner up
    other(&mut e, &mut s, warps::PERSPECTIVE);
    if let Some(w) = s.tooling.warp.as_mut()
        && let WarpKind::Perspective(_, laying) = &mut w.kind
    {
        *laying = false;
    }
    other(&mut e, &mut s, warps::CHANGED);
    let corner = (r[2], r[1]);
    drag(&mut e, &mut s, corner, (corner.0, corner.1 - 50.0));
    let Some(WarpKind::Perspective(p, _)) = s.tooling.warp.as_ref().map(|w| &w.kind) else {
        panic!("perspective");
    };
    assert_eq!(p.moved[1][1], (r[2], r[1] - 50.0));
    let l = kept(&mut e, &mut s);
    assert_ne!(l, before, "the right half leans");
    // Cancel puts it back with nothing kept
    other(&mut e, &mut s, warps::MESH);
    let mid = match s.tooling.warp.as_ref().map(|w| &w.kind) {
        Some(WarpKind::Mesh(m)) => m.points[12],
        _ => panic!(),
    };
    drag(&mut e, &mut s, mid, (mid.0, mid.1 + 40.0));
    other(&mut e, &mut s, "Escape");
    assert!(s.tooling.warp.is_none());
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), before);
    assert_eq!(e.painter.history_steps().0.len(), steps);
}

/// S19-T01: picked layers bend together through one puppet, one undo step for all.
#[test]
fn picked_layers_bend_together_in_a_puppet_warp() {
    use super::warps;
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    let mut ids = Vec::new();
    for (k, y) in [130.0f32, 170.0].into_iter().enumerate() {
        if k > 0 {
            e.apply(&mut s, &Action::NewLayer);
            e.tick(&mut s, std::time::Instant::now());
        }
        s.tool = Tool::Brush;
        drag(&mut e, &mut s, (100.0, y), (300.0, y));
        e.tick(&mut s, std::time::Instant::now());
        ids.push(e.painter.active_layer());
    }
    s.panel.layer_picks = ids.clone();
    s.tool = Tool::Transform;
    let before: Vec<Vec<u8>> = ids.iter().map(|&i| e.painter.layer_rgba(i)).collect();
    let steps = e.painter.history_steps().0.len();
    other(&mut e, &mut s, warps::PUPPET);
    assert_eq!(e.painter.transform_layer_count(), 2, "both lifted");
    let r = s.tooling.transform.unwrap().rect;
    click(&mut e, &mut s, (r[0] + 4.0, 150.0));
    click(&mut e, &mut s, (r[2] - 4.0, 150.0));
    drag(&mut e, &mut s, (r[2] - 4.0, 150.0), (r[2] - 4.0, 90.0));
    other(&mut e, &mut s, "Transform: commit");
    assert_eq!(
        e.painter.history_steps().0.len(),
        steps + 1,
        "one step for both"
    );
    for (k, &i) in ids.iter().enumerate() {
        assert_ne!(e.painter.layer_rgba(i), before[k], "layer {k} bent");
    }
    assert!(e.painter.undo());
    for (k, &i) in ids.iter().enumerate() {
        assert_eq!(e.painter.layer_rgba(i), before[k], "layer {k} back");
    }
}

/// S19-T01: a warp on a pasted picture keeps the paste; Ctrl+Z mid-warp puts the whole warp
/// back; a warp changed nothing is put back with no step (switching warps, or Done).
#[test]
fn warps_keep_pastes_undo_whole_and_leave_no_empty_steps() {
    use super::warps;
    let (mut e, mut s) = engine();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Brush;
    s.set_brush_px(14.0);
    drag(&mut e, &mut s, (100.0, 150.0), (300.0, 150.0));
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Transform;
    let steps = e.painter.history_steps().0.len();
    // untouched warps, one after another, then Done: no steps
    for w in [warps::MESH, warps::PUPPET, warps::PERSPECTIVE] {
        other(&mut e, &mut s, w);
        assert!(s.tooling.warp.is_some());
    }
    other(&mut e, &mut s, "Transform: commit");
    assert_eq!(
        e.painter.history_steps().0.len(),
        steps,
        "nothing changed: no steps"
    );
    // Ctrl+Z mid-warp: the warp's gone and the layer as it was
    let before = e.painter.layer_rgba(e.painter.active_layer());
    other(&mut e, &mut s, warps::MESH);
    let p = match s.tooling.warp.as_ref().map(|w| &w.kind) {
        Some(warps::WarpKind::Mesh(m)) => m.points[12],
        _ => panic!("a mesh"),
    };
    drag(&mut e, &mut s, p, (p.0, p.1 + 30.0));
    assert!(e.apply(&mut s, &Action::Undo));
    e.tick(&mut s, std::time::Instant::now());
    assert!(s.tooling.warp.is_none() && s.tooling.transform.is_none());
    assert!(!e.painter.transforming());
    assert_eq!(e.painter.layer_rgba(e.painter.active_layer()), before);
    // a pasted picture warped: Done keeps it, one step for the paste
    let rgba = vec![255u8; 40 * 30 * 4];
    super::import_picture(&mut e, &mut s, "Pasted picture", 40, 30, rgba);
    assert!(e.tools.pasting);
    other(&mut e, &mut s, warps::PUPPET);
    assert!(!e.tools.pasting, "the paste put down first");
    let r = s.tooling.transform.unwrap().rect;
    click(&mut e, &mut s, (r[0] + 2.0, r[1] + 2.0));
    drag(
        &mut e,
        &mut s,
        (r[0] + 2.0, r[1] + 2.0),
        (r[0] + 12.0, r[1] + 12.0),
    );
    other(&mut e, &mut s, "Transform: commit");
    assert!(!e.tools.pasting && s.tooling.warp.is_none());
    let l = e.painter.layer_rgba(e.painter.active_layer());
    assert!(
        l.chunks(4).any(|p| p[3] > 200),
        "the pasted picture is there"
    );
}

/// S20-T08: Vector select's corrections on a picked stroke: Smooth takes a wobble out with
/// the ends kept, Taper thins the ends; shown live, one undo step when kept.
#[test]
fn line_correction_smooths_and_tapers_the_picked_stroke() {
    let (mut e, mut s, line) = line_layer();
    // a wobbly stroke under the three straight ones
    s.tool = Tool::Brush;
    e.down(&s, 50.0, 240.0, 1.0, (0.0, 0.0), 0);
    for i in 1..=50 {
        let y = 240.0 + if i % 2 == 0 { 4.0 } else { -4.0 };
        e.moved(50.0 + i as f32 * 4.0, y, 1.0, (0.0, 0.0), i * 8);
    }
    e.up();
    e.tick(&mut s, std::time::Instant::now());
    let before = lines_tool::strokes_of(&mut e, line);
    assert_eq!(before.len(), 4);
    s.tool = Tool::Lines;
    click(&mut e, &mut s, (150.0, 240.0));
    let id = s.tooling.line_sel.clone().expect("picked").ids[0].clone();
    let was = before.iter().find(|x| x.id == id).unwrap().clone();
    let wobble = |st: &krayumi_together::lines::LineStroke| {
        let n = st.pts.len() / 6;
        (n / 5..n * 4 / 5)
            .map(|i| (st.pts[i * 6 + 1] - 240.0).abs())
            .fold(0.0f32, f32::max)
    };
    // the sliders moved: shown live
    s.tooling.line_fix.smooth = 0.6;
    s.tooling.line_fix.taper = 0.8;
    assert!(other(&mut e, &mut s, "Lines: fix"));
    e.tick(&mut s, std::time::Instant::now());
    assert!(s.tooling.line_fix.live);
    // let go: kept, the sliders back at 0
    assert!(other(&mut e, &mut s, "Lines: fix keep"));
    e.tick(&mut s, std::time::Instant::now());
    assert!(!s.tooling.line_fix.live && !s.tooling.line_fix.any());
    let list = lines_tool::strokes_of(&mut e, line);
    let now = list.iter().find(|x| x.id == id).expect("still a stroke");
    assert!(
        wobble(now) < wobble(&was) * 0.5,
        "smoothed: {} → {}",
        wobble(&was),
        wobble(now)
    );
    let n = now.pts.len() / 6;
    assert!((now.pts[0] - was.pts[0]).abs() < 0.01 && (now.pts[1] - was.pts[1]).abs() < 0.01);
    let m = was.pts.len() / 6;
    assert!(
        (now.pts[(n - 1) * 6] - was.pts[(m - 1) * 6]).abs() < 0.01,
        "the end kept"
    );
    // tapered: the ends drawn thinner than the middle (pressure lower, or the size shared)
    assert!(
        now.pts[2] < now.pts[(n / 2) * 6 + 2] || now.size != was.size,
        "tapered"
    );
    // the other strokes untouched
    for x in list.iter().filter(|x| x.id != id) {
        assert_eq!(Some(x), before.iter().find(|b| b.id == x.id));
    }
    assert_eq!(lines_tool::redraw_diff(&mut e, line), 0);
    // one undo: as it was
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(lines_tool::strokes_of(&mut e, line), before);
}

/// S20-T08: the line width brush thickens a line only where it's dragged over it; the
/// line stays a stroke; one undo step.
#[test]
fn the_line_width_brush_thickens_only_where_it_passes() {
    let (mut e, mut s, line) = line_layer();
    // an inking pen whose width follows pressure, drawn at middling pressure
    s.brush_id = "pencilpilot-mapping-pen".into();
    s.set_brush_px(8.0);
    e.down(&s, 50.0, 250.0, 0.6, (0.0, 0.0), 0);
    for i in 1..=50 {
        e.moved(50.0 + i as f32 * 4.0, 250.0, 0.6, (0.0, 0.0), i * 8);
    }
    e.up();
    e.tick(&mut s, std::time::Instant::now());
    let before = lines_tool::strokes_of(&mut e, line);
    s.tool = Tool::Lines;
    s.set_brush_px(30.0);
    assert!(other(&mut e, &mut s, "Lines: width thicker"));
    assert_eq!(s.tooling.line_width, super::super::line_fix::Width::Thicker);
    let edge = |e: &Engine, x: u32| {
        (235..=265)
            .filter(|y| layer_alpha(e, line, x, *y) > 100)
            .count()
    };
    let (mid0, end0) = (edge(&e, 150), edge(&e, 70));
    // rubbed back and forth over the middle of the pen line
    e.pointer(&mut s, Phase::Down, at(145.0, 250.0));
    for i in 1..=24 {
        let x = if i % 2 == 0 { 145.0 } else { 155.0 };
        e.pointer(&mut s, Phase::Move, at(x, 250.0));
    }
    e.pointer(&mut s, Phase::Up, at(150.0, 250.0));
    e.tick(&mut s, std::time::Instant::now());
    let list = lines_tool::strokes_of(&mut e, line);
    assert_eq!(list.len(), 4, "still four strokes");
    assert!(
        edge(&e, 150) > mid0,
        "thicker at the brush: {mid0} → {}",
        edge(&e, 150)
    );
    assert_eq!(edge(&e, 70), end0, "the same away from it");
    assert_eq!(list[2], before[2], "the line above wasn't reached");
    assert_eq!(lines_tool::redraw_diff(&mut e, line), 0);
    assert!(e.apply(&mut s, &Action::Undo));
    assert_eq!(lines_tool::strokes_of(&mut e, line), before);
    // Pick again: Vector select picks
    assert!(other(&mut e, &mut s, "Lines: width pick"));
    click(&mut e, &mut s, (150.0, 120.0));
    assert!(s.tooling.line_sel.is_some());
}

/// S20-T05: the cel-shading practice's flow, start to finish, on the drawing it gives:
/// colour layers, flats, a shadow and a highlight in their tones, the lines coloured; each
/// step shows in what the practice checks.
#[test]
fn the_cel_shading_practice_runs_start_to_finish_on_its_drawing() {
    use crate::shell::engine::practice_art;
    let (mut e, mut s) = sheet_engine();
    let n = e.painter.layers().len();
    assert!(other(&mut e, &mut s, practice_art::OPEN));
    e.tick(&mut s, std::time::Instant::now());
    let line = e.painter.active_layer();
    let ls = e.painter.layers();
    assert_eq!(ls.len(), n + 1);
    let l = ls.iter().find(|l| l.id == line).unwrap();
    assert!(l.props.lines && l.props.name == practice_art::NAME);
    assert!(lines_tool::strokes_of(&mut e, line).len() >= 9);
    assert_eq!(
        lines_tool::redraw_diff(&mut e, line),
        0,
        "drawn from its strokes"
    );
    // undo takes the strokes, then the layer; redo brings them back
    let ink = |e: &Engine, l: u32| {
        e.painter
            .layer_rgba(l)
            .chunks(4)
            .filter(|p| p[3] > 100)
            .count()
    };
    let drawn = ink(&e, line);
    assert!(drawn > 1000);
    let mut undos = 0;
    while e.painter.layers().len() > n {
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, std::time::Instant::now());
        undos += 1;
    }
    assert!(undos <= 3, "{undos} undos");
    for _ in 0..undos {
        assert!(e.apply(&mut s, &Action::Redo));
        e.tick(&mut s, std::time::Instant::now());
    }
    let line = e
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == practice_art::NAME)
        .unwrap()
        .id;
    assert_eq!(ink(&e, line), drawn, "redone");
    colour::activate(&mut e, &mut s, line);
    // the colour layers
    other(&mut e, &mut s, "Set up colour layers");
    e.tick(&mut s, std::time::Instant::now());
    // the flats: every closed area (face, hair, fringe, eyes, neck, top…)
    let flatted = s.flatted;
    other(&mut e, &mut s, "Fill all regions");
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(s.flatted, flatted + 1);
    let ls = e.painter.layers();
    let find = |p: &str| ls.iter().find(|l| l.props.name.starts_with(p)).unwrap().id;
    let (flats, shadow, light) = (find("Colour ("), find("Shadow ("), find("Highlight ("));
    // the face's middle and the top's middle are flatted, outside the drawing isn't
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    let side = w.min(h) * 0.92;
    let at = |x: f32, y: f32| {
        (
            ((w - side) / 2.0 + x * side) as u32,
            ((h - side) / 2.0 + y * side) as u32,
        )
    };
    for (x, y, what) in [(0.5, 0.5, "face"), (0.5, 0.88, "top"), (0.5, 0.24, "hair")] {
        let (px, py) = at(x, y);
        assert!(layer_alpha(&e, flats, px, py) > 200, "the {what} flatted");
    }
    let (ox, oy) = at(0.05, 0.05);
    assert_eq!(layer_alpha(&e, flats, ox, oy), 0, "outside stays clear");
    // a shadow on the Shadow layer, in its tone
    colour::activate(&mut e, &mut s, shadow);
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Brush;
    let (a, b) = (at(0.4, 0.55), at(0.6, 0.55));
    drag(
        &mut e,
        &mut s,
        (a.0 as f32, a.1 as f32),
        (b.0 as f32, b.1 as f32),
    );
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!((s.shadow_strokes, s.light_strokes), (1, 0));
    // a highlight on the Highlight layer
    colour::activate(&mut e, &mut s, light);
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Brush;
    let (a, b) = (at(0.4, 0.25), at(0.6, 0.25));
    drag(
        &mut e,
        &mut s,
        (a.0 as f32, a.1 as f32),
        (b.0 as f32, b.1 as f32),
    );
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!((s.shadow_strokes, s.light_strokes), (1, 1));
    // the lines coloured from the flats
    let coloured = s.lines_coloured;
    colour::activate(&mut e, &mut s, line);
    other(&mut e, &mut s, "Colour lines from flats");
    e.tick(&mut s, std::time::Instant::now());
    assert_eq!(s.lines_coloured, coloured + 1);
    let list = lines_tool::strokes_of(&mut e, line);
    assert!(
        list.iter().any(|x| x.color != "#1c1a22"),
        "some lines took their flats' colours"
    );
}

/// Shift snaps angles to 15° in every tool: a line at 20° goes to 15°, a straight stroke
/// picks from twelve directions 15° apart, the Shape tool's line and the ruler's end turn
/// in 15° steps.
#[test]
fn shift_snaps_angles_to_15_degrees_in_every_tool() {
    let at = |deg: f32, len: f32| {
        let a = deg.to_radians();
        (len * a.cos(), len * a.sin())
    };
    let angle = |p: (f32, f32)| p.1.atan2(p.0).to_degrees();
    // the rule
    assert!((angle(snap_angle((0.0, 0.0), at(20.0, 100.0), SNAP_DEG)) - 15.0).abs() < 0.01);
    assert!((angle(snap_angle((0.0, 0.0), at(23.0, 100.0), SNAP_DEG)) - 30.0).abs() < 0.01);
    // the Brush's, Eraser's and Smudge's straight strokes: twelve ways, 15° apart
    let dirs = guides::straight_dirs();
    assert_eq!(dirs.len(), 12);
    for (k, d) in dirs.iter().enumerate() {
        let a = d[1].atan2(d[0]).to_degrees();
        assert!((a - 15.0 * k as f32).abs() < 0.01, "{k}: {a}");
    }
    // a stroke going off at 32°: held along 30°
    let u = guides::closest_direction(&dirs, [at(32.0, 1.0).0, at(32.0, 1.0).1]).unwrap();
    assert!((u[1].atan2(u[0]).to_degrees() - 30.0).abs() < 0.01);
    // the Shape tool's line
    let mut s = State::demo();
    s.tooling.shift = true;
    s.tooling.shape_kind = ShapeKind::Line;
    let end = shape_end(&s, (0.0, 0.0), at(52.0, 80.0));
    assert!((angle(end) - 45.0).abs() < 0.01, "{}", angle(end));
    let end = shape_end(&s, (0.0, 0.0), at(64.0, 80.0));
    assert!((angle(end) - 60.0).abs() < 0.01, "{}", angle(end));
}

/// A stamp stands along its drag (its top the way the pen goes: the guide line from its
/// middle follows the pen): the eye shine oval upright dragged up, lying flat dragged
/// across; and with Shift the drag goes in 15° steps, so a drag at 32° lays it at 30°.
#[test]
fn stamps_stand_along_their_drag_and_snap_to_15_degrees_with_shift() {
    // the long axis of what a stamp painted (degrees, y down; ±90 is upright)
    let stamp = |to: (f32, f32), shift: bool| -> f32 {
        let (mut e, mut s) = engine();
        e.tick(&mut s, std::time::Instant::now());
        let lid = e.painter.active_layer();
        s.tool = Tool::Brush;
        s.brush_id = "studio-manga-eye-oval".into();
        s.set_brush_px(60.0);
        s.tooling.shift = shift;
        e.down(&s, 200.0, 150.0, 1.0, (0.0, 0.0), 0);
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            e.moved(
                200.0 + (to.0 - 200.0) * t,
                150.0 + (to.1 - 150.0) * t,
                1.0,
                (0.0, 0.0),
                i * 8,
            );
        }
        e.up();
        e.painter.flush();
        let px = e.painter.layer_rgba(lid);
        let (mut n, mut sx, mut sy, mut sxx, mut syy, mut sxy) =
            (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
        for y in 0..300 {
            for x in 0..400 {
                if px[(y * 400 + x) * 4 + 3] > 128 {
                    let (xf, yf) = (x as f64, y as f64);
                    n += 1.0;
                    sx += xf;
                    sy += yf;
                    sxx += xf * xf;
                    syy += yf * yf;
                    sxy += xf * yf;
                }
            }
        }
        assert!(n > 500.0, "a stamp painted");
        let (mx, my) = (sx / n, sy / n);
        let (vx, vy, cxy) = (sxx / n - mx * mx, syy / n - my * my, sxy / n - mx * my);
        (0.5 * (2.0 * cxy).atan2(vx - vy)).to_degrees() as f32
    };
    // (an axis: the same either way round)
    let off = |a: f32, want: f32| {
        let d = (a - want).rem_euclid(180.0);
        d.min(180.0 - d)
    };
    let up = stamp((200.0, 60.0), false);
    assert!(
        off(up, 90.0) < 3.0,
        "dragged up: upright, along the line ({up})"
    );
    let across = stamp((290.0, 150.0), false);
    assert!(
        off(across, 0.0) < 3.0,
        "dragged across: lying along it ({across})"
    );
    let r = 32f32.to_radians();
    let snapped = stamp((200.0 + 90.0 * r.cos(), 150.0 + 90.0 * r.sin()), true);
    assert!(
        off(snapped, 30.0) < 3.0,
        "Shift: 32° goes to 30° ({snapped})"
    );
}

/// #1142: the opacity set caps a stroke, as Procreate's does: a big brush at 5 %, a tap
/// held still (its dabs all in one place) and a drag that crosses itself, never come out
/// stronger than about 5 %; Build up picked for the brush, the drag builds up past it.
#[test]
fn a_stroke_at_5_percent_stays_at_5_percent() {
    let most = |e: &mut Engine| -> u8 {
        let id = e.painter.active_layer();
        e.painter
            .layer_rgba(id)
            .chunks(4)
            .map(|p| p[3])
            .max()
            .unwrap_or(0)
    };
    let paint = |e: &mut Engine, s: &mut State| {
        let at = |x: f32, y: f32, ms: u32| Sample {
            x,
            y,
            pressure: 1.0,
            tilt: (0.0, 0.0),
            ms,
        };
        // a tap held for half a second
        e.pointer(s, Phase::Down, at(100.0, 150.0, 0));
        for i in 1..60 {
            e.pointer(s, Phase::Move, at(100.0, 150.0, i * 8));
        }
        e.pointer(s, Phase::Up, at(100.0, 150.0, 480));
        // a drag there and back over itself
        e.pointer(s, Phase::Down, at(220.0, 100.0, 1000));
        for i in 1..80u32 {
            let t = i as f32 / 79.0;
            let x = 220.0 + (t * std::f32::consts::TAU).sin() * 120.0;
            e.pointer(s, Phase::Move, at(x, 100.0 + t * 100.0, 1000 + i * 8));
        }
        e.pointer(s, Phase::Up, at(220.0, 200.0, 1700));
    };
    let (mut e, mut s) = engine();
    s.tool = Tool::Brush;
    s.colour = [0.0, 0.0, 0.0, 1.0];
    s.panel.opacity = 5.0;
    s.brush_scale = 6.0;
    paint(&mut e, &mut s);
    let a = most(&mut e);
    assert!(a > 0, "it painted");
    // (5 % of 255 is 13; a little over for rounding)
    assert!(a <= 16, "at most about 5 %: {a} of 255");
    // Build up: the dabs of one stroke build up past the opacity
    let (mut e, mut s) = engine();
    s.tool = Tool::Brush;
    s.colour = [0.0, 0.0, 0.0, 1.0];
    s.panel.opacity = 5.0;
    s.brush_scale = 6.0;
    crate::shell::engine::brushes::set_glaze(&mut s, false);
    paint(&mut e, &mut s);
    assert!(most(&mut e) > 30, "builds up: {}", most(&mut e));
}

/// #1124: Vector select on an ordinary layer (no vector layer: the canvas-first default),
/// strokes drawn with the pen as anyone draws them: a tap on one picks it, Shift adds
/// another, and the picked one moves.
#[test]
fn select_line_picks_a_stroke_on_an_ordinary_layer() {
    let (mut e, mut s) = sheet_engine();
    s.workspace = crate::state::Workspace::Draw;
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    let layer = e.painter.active_layer();
    for y in [60.0, 120.0] {
        let at = |x: f32, ms: u32| Sample {
            x,
            y,
            pressure: 1.0,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(&mut s, Phase::Down, at(50.0, 0));
        for i in 1..=50 {
            e.pointer(&mut s, Phase::Move, at(50.0 + i as f32 * 4.0, i * 8));
        }
        e.pointer(&mut s, Phase::Up, at(250.0, 420));
        e.tick(&mut s, std::time::Instant::now());
    }
    assert!(
        lines_tool::editable(&e, layer),
        "the layer's strokes are kept editable"
    );
    assert_eq!(lines_tool::strokes_of(&mut e, layer).len(), 2);
    s.tool = Tool::Lines;
    click(&mut e, &mut s, (150.0, 121.0));
    let sel = s
        .tooling
        .line_sel
        .clone()
        .expect("a tap on a stroke picks it");
    assert_eq!(sel.ids.len(), 1);
    s.tooling.shift = true;
    click(&mut e, &mut s, (150.0, 59.0));
    s.tooling.shift = false;
    assert_eq!(s.tooling.line_sel.as_ref().map(|x| x.ids.len()), Some(2));
}

/// #1128: holding the pen still at a stroke's end shows the hold's ring at once, filling
/// as the hold goes on, and it's gone once the stroke has snapped.
#[test]
fn holding_at_a_strokes_end_shows_a_filling_ring_until_it_snaps() {
    let (mut e, mut s) = engine();
    s.tool = Tool::Brush;
    s.settings.quick_shape = true;
    s.settings.shape_hold_ms = 550;
    s.colour = [0.0, 0.0, 0.0, 1.0];
    let at = |x: f32, ms: u32| Sample {
        x,
        y: 120.0,
        pressure: 1.0,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, at(40.0, 0));
    for i in 1..=40 {
        e.pointer(&mut s, Phase::Move, at(40.0 + i as f32 * 5.0, i * 8));
    }
    assert!(e.shape_hold_ring().is_none(), "no ring while the pen moves");
    std::thread::sleep(std::time::Duration::from_millis(300));
    let (_, k) = e.shape_hold_ring().expect("held still: the ring shows");
    // (k < 1 unless this thread slept past the whole hold: a busy test machine)
    assert!(k > 0.0, "filling: {k}");
    std::thread::sleep(std::time::Duration::from_millis(400));
    e.tick(&mut s, std::time::Instant::now());
    assert!(e.shape_hold_ring().is_none(), "snapped: the ring is gone");
    e.pointer(&mut s, Phase::Up, at(240.0, 1200));
}

/// #1138: with the Adjust panel open on the layer, a tap on the canvas applies it and
/// closes the panel, paints nothing, and the layer keeps its drawing.
#[test]
fn a_tap_on_the_canvas_applies_the_adjust_panel_and_closes_it() {
    use crate::shell::engine::adjust;
    let (mut e, mut s) = engine();
    s.tool = Tool::Brush;
    s.colour = [0.0, 0.0, 0.0, 1.0];
    let at = |x: f32, ms: u32| Sample {
        x,
        y: 120.0,
        pressure: 1.0,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, at(60.0, 0));
    for i in 1..=40 {
        e.pointer(&mut s, Phase::Move, at(60.0 + i as f32 * 4.0, i * 8));
    }
    e.pointer(&mut s, Phase::Up, at(220.0, 330));
    e.tick(&mut s, std::time::Instant::now());
    let inked = |e: &mut Engine| {
        e.gpu_late_now();
        let layer = e.painter.active_layer();
        e.painter
            .layer_rgba(layer)
            .chunks(4)
            .filter(|p| p[3] > 0)
            .count()
    };
    let before = inked(&mut e);
    assert!(before > 0, "a stroke to adjust");
    assert!(other(&mut e, &mut s, adjust::OPEN));
    assert!(s.adjust.is_some(), "the panel is open");
    s.actions.clear();
    click(&mut e, &mut s, (40.0, 40.0));
    let acts: Vec<_> = std::mem::take(&mut s.actions);
    assert!(
        acts.iter()
            .any(|a| matches!(a, crate::state::Action::Other(n) if n == adjust::APPLY)),
        "a tap applies: {acts:?}"
    );
    for a in &acts {
        e.apply(&mut s, a);
    }
    assert!(s.adjust.is_none(), "and the panel closes");
    assert!(!e.is_stroking(), "the tap painted nothing");
    assert_eq!(
        inked(&mut e),
        before,
        "the layer keeps its drawing, nothing added"
    );
}

/// #1163: the transform bar's Done and Cancel are actions the engine does (no Enter or
/// Escape needed).
#[test]
fn the_transform_bar_keeps_or_lets_go_without_keys() {
    for (label, action) in crate::shell::corners::TRANSFORM_BAR {
        let (mut e, mut s) = engine();
        s.tool = Tool::Brush;
        s.colour = [0.0, 0.0, 0.0, 1.0];
        click(&mut e, &mut s, (60.0, 60.0));
        assert!(other(&mut e, &mut s, "Transform"), "a transform begun");
        assert!(other(&mut e, &mut s, action), "{label} is the engine's");
        assert!(
            s.tooling.transform.is_none(),
            "{label}: the transform is over"
        );
    }
}

/// #1137: every pill of the selection bar is an action the engine knows, and Deselect
/// (the bar's first, Ctrl+D, or the Select button again) can be undone.
#[test]
fn the_selection_bar_acts_and_deselect_undoes() {
    let (mut e, mut s) = engine();
    other(&mut e, &mut s, "Select all");
    assert!(!s.tooling.outline.is_empty(), "a selection");
    assert_eq!(crate::shell::corners::SELECTION_BAR[0].1, "Deselect");
    other(&mut e, &mut s, "Deselect");
    assert!(s.tooling.outline.is_empty(), "deselected");
    e.apply(&mut s, &crate::state::Action::Undo);
    assert!(
        !s.tooling.outline.is_empty(),
        "Undo brings the selection back"
    );
    for (label, action) in crate::shell::corners::SELECTION_BAR {
        if action == "Transform" {
            continue;
        }
        let (mut e, mut s) = engine();
        other(&mut e, &mut s, "Select all");
        assert!(
            other(&mut e, &mut s, action),
            "the bar's {label} is an action the engine does ({action})"
        );
    }
}

/// #1124: a pen display's tip lands a little off the line: a tap 10 px from a stroke's
/// edge still picks it, and a tap that picks nothing says why instead of doing nothing.
#[test]
fn select_line_forgives_a_near_miss_and_says_why_it_picked_nothing() {
    let (mut e, mut s) = sheet_engine();
    s.workspace = crate::state::Workspace::Draw;
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0);
    s.colour = [0.0, 0.0, 0.0, 1.0];
    let at = |x: f32, ms: u32| Sample {
        x,
        y: 100.0,
        pressure: 1.0,
        tilt: (0.0, 0.0),
        ms,
    };
    e.pointer(&mut s, Phase::Down, at(50.0, 0));
    for i in 1..=50 {
        e.pointer(&mut s, Phase::Move, at(50.0 + i as f32 * 4.0, i * 8));
    }
    e.pointer(&mut s, Phase::Up, at(250.0, 420));
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Lines;
    s.view.zoom = 1.0;
    // well away from the line: nothing picked, and a note says so
    s.project.note.clear();
    click(&mut e, &mut s, (150.0, 300.0));
    assert!(s.tooling.line_sel.is_none(), "nothing there to pick");
    assert!(
        s.project.note.starts_with("No line there"),
        "a missed tap says why: {:?}",
        s.project.note
    );
    // 10 px past the line's edge (it's about 8 px wide): still picks it
    click(&mut e, &mut s, (150.0, 114.0));
    assert!(
        s.tooling
            .line_sel
            .as_ref()
            .is_some_and(|x| x.ids.len() == 1),
        "a near miss picks the line"
    );
}

/// #1125: a fill inside lines drawn with tapered ends (thin, soft tips, a stroke ending
/// inside the shape) leaves no white slivers: every pixel inside is either the line's or
/// the fill's, the soft edges and tips filled under.
#[test]
fn a_fill_leaves_no_slivers_at_tapered_tips() {
    let (mut e, mut s) = sheet_engine();
    s.workspace = crate::state::Workspace::Draw;
    // (no shape made of a stroke held at its end)
    s.settings.quick_shape = false;
    ring(&mut e, &mut s, [100.0, 80.0, 260.0, 220.0]);
    // a tapered stroke inside: pressure falls to nothing at both ends
    s.tool = Tool::Brush;
    // (a G-pen: as wide as the pen presses, so its ends taper to a point)
    s.brush_id = "aotz-007-ink-gpen".into();
    s.set_brush_px(10.0);
    e.down(&s, 120.0, 150.0, 0.05, (0.0, 0.0), 0);
    for i in 1..=60 {
        let t = i as f32 / 60.0;
        let p = (t * std::f32::consts::PI).sin().max(0.02);
        e.moved(
            120.0 + t * 110.0,
            150.0 - (t * 3.0).sin() * 30.0,
            p,
            (0.0, 0.0),
            i * 8,
        );
    }
    e.up();
    e.tick(&mut s, std::time::Instant::now());
    s.tool = Tool::Fill;
    // (the lines on this layer only: the fill's own)
    s.tooling.fill_all_layers = false;
    s.colour = [0.2, 0.4, 1.0, 1.0];
    click(&mut e, &mut s, (180.0, 200.0));
    // inside the ring (clear of its own line): nothing left unfilled
    let w = e.painter.width();
    let l = e.painter.layer_rgba(e.painter.active_layer());
    let mut holes = Vec::new();
    for y in 90..210u32 {
        for x in 110..250u32 {
            let a = l[((y * w + x) * 4 + 3) as usize];
            if a < 230 {
                holes.push((x, y, a));
            }
        }
    }
    if let Ok(dir) = std::env::var("PP_SAVE") {
        let file = std::fs::File::create(format!("{dir}/fill-slivers.png")).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, e.painter.height());
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().write_image_data(&l).unwrap();
    }
    assert!(
        holes.is_empty(),
        "{} pixels inside not filled, e.g. {:?}",
        holes.len(),
        &holes[..holes.len().min(8)]
    );
}

/// #1162: the pen held still on the canvas off any stroke picks the colour there (its
/// first dab dropped, nothing painted); a mouse held still paints as before; a pen moving
/// slowly never picks.
#[test]
fn the_pen_held_still_picks_the_colour_there() {
    let (mut e, mut s) = engine();
    s.colour = krayumi_ui::theme::hex(0x3D6BFF);
    // (a first tick before painting, as the app has had: the frame's drawing is set up then,
    // and later ticks keep what's painted)
    e.tick(&mut s, std::time::Instant::now());
    block(&mut e, &mut s, [100.0, 100.0, 200.0, 200.0]);
    e.tick(&mut s, std::time::Instant::now());
    let blue = px(&mut e, 150, 150);
    s.tool = Tool::Brush;
    s.settings.hold_to_move = false;
    s.settings.hold_to_pick = true;
    s.colour = [1.0, 0.0, 0.0, 1.0];
    let red = s.colour;
    let hold = |e: &mut Engine, s: &mut State, moving: bool| {
        e.pointer(s, Phase::Down, at(150.0, 150.0));
        for k in 1..=7 {
            std::thread::sleep(std::time::Duration::from_millis(90));
            if moving {
                e.pointer(s, Phase::Move, at(150.0 + k as f32 * 6.0, 150.0));
            }
            e.tick(s, std::time::Instant::now());
        }
        e.pointer(s, Phase::Up, at(150.0, 150.0));
        e.painter.flush();
    };
    // the pen, still: the colour picked, nothing painted
    s.tooling.pen_input = true;
    hold(&mut e, &mut s, false);
    let got = s.colour;
    assert!(
        (got[2] - blue[2] as f32 / 255.0).abs() < 0.05 && got[0] < 0.5,
        "the blue picked: {got:?}"
    );
    assert_eq!(px(&mut e, 150, 150), blue, "no dab painted");
    // the pen, moving slowly: a stroke, no pick
    s.colour = red;
    hold(&mut e, &mut s, true);
    assert_eq!(s.colour, red, "a slow stroke picked a colour");
    // the mouse, still: no pick
    s.tooling.pen_input = false;
    hold(&mut e, &mut s, false);
    assert_eq!(s.colour, red, "the mouse picked a colour");
}
