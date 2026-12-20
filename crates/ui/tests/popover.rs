//! The shared popover (#1139): anchored to its button with an arrow, below it or above it
//! when there's no room, kept in the window, toggled from its button. No GPU needed.

use krayumi_gpu::{NoAtlas, Quad};
use krayumi_ui::ui::{ARROW_H, Frame, POPOVER_GAP, Rect, Ui, id, popover_place};

const WIN: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 800.0,
    h: 600.0,
};

#[test]
fn it_sits_under_its_button_with_the_arrow_at_its_middle() {
    let b = Rect::new(300.0, 40.0, 40.0, 40.0);
    let p = popover_place(WIN, b, 240.0, 200.0);
    assert!(p.below);
    assert_eq!(p.rect.y, b.bottom() + ARROW_H + POPOVER_GAP);
    assert!((p.arrow_x - 320.0).abs() < 0.01, "{p:?}");
    assert!((p.rect.x + p.rect.w / 2.0 - 320.0).abs() < 0.01, "centred");
}

#[test]
fn near_the_bottom_it_opens_above() {
    let b = Rect::new(300.0, 540.0, 40.0, 40.0);
    let p = popover_place(WIN, b, 240.0, 200.0);
    assert!(!p.below, "{p:?}");
    assert_eq!(p.rect.bottom(), b.y - ARROW_H - POPOVER_GAP);
}

#[test]
fn at_an_edge_it_slides_in_and_the_arrow_still_points_at_the_button() {
    let b = Rect::new(750.0, 40.0, 40.0, 40.0);
    let p = popover_place(WIN, b, 300.0, 200.0);
    assert!(p.rect.right() <= WIN.right() - 7.9, "{p:?}");
    assert!(p.arrow_x > 700.0 && p.arrow_x < p.rect.right(), "{p:?}");
    let b = Rect::new(0.0, 40.0, 30.0, 40.0);
    let p = popover_place(WIN, b, 300.0, 200.0);
    assert!(p.rect.x >= 7.9, "{p:?}");
    assert!(p.arrow_x > p.rect.x, "{p:?}");
}

const NAME: &str = "test/popover";
const BUTTON: Rect = Rect {
    x: 380.0,
    y: 40.0,
    w: 40.0,
    h: 40.0,
};

fn build(f: &mut Frame) {
    let res = f.interact(id("test/button"), BUTTON);
    if res.clicked {
        f.toggle_popover(NAME, BUTTON);
    }
    f.overlay(|f| {
        f.popover_at(NAME, BUTTON, 240.0, 160.0, |f| {
            f.name_rect("test/inside", f.window());
        });
    });
}

fn click(ui: &mut Ui, x: f32, y: f32) -> Vec<Quad> {
    let mut atlas = NoAtlas;
    ui.pointer_moved(x, y);
    ui.pass(&mut atlas, WIN.w, WIN.h, build);
    ui.pointer_button(true);
    ui.pass(&mut atlas, WIN.w, WIN.h, build);
    ui.pointer_button(false);
    ui.pass(&mut atlas, WIN.w, WIN.h, build);
    ui.pass(&mut atlas, WIN.w, WIN.h, build);
    ui.shown().to_vec()
}

#[test]
fn its_button_opens_it_with_an_arrow_and_closes_it_again() {
    let mut ui = Ui::new(1.0);
    ui.text.wait_for_fonts();
    let q = click(&mut ui, 400.0, 60.0);
    assert!(ui.overlay_open(), "the button opened it");
    // the arrow: thin rows between the button and the card, centred on the button
    let top = BUTTON.bottom() + POPOVER_GAP;
    let rows: Vec<_> = q
        .iter()
        .map(|q| q.rect_xywh())
        .filter(|r| r[3] <= 2.0 && r[1] >= top - 0.5 && r[1] < top + ARROW_H + 1.0)
        .collect();
    assert!(rows.len() >= ARROW_H as usize, "an arrow: {rows:?}");
    for r in &rows {
        assert!((r[0] + r[2] / 2.0 - 400.0).abs() < 0.6, "centred: {r:?}");
    }
    // a click on the arrow is the popover's, not what's under it
    click(&mut ui, 400.0, top + ARROW_H - 1.0);
    assert!(ui.overlay_open(), "a tap on its arrow closed it");
    // its button again puts it away
    click(&mut ui, 400.0, 60.0);
    assert!(!ui.overlay_open(), "the button again closed it");
}

/// #1151: with frosting on, the popover's back is a frosted panel (the drawing behind
/// shows through it); off (Reduce transparency), solid.
#[test]
fn its_back_is_frosted_unless_transparency_is_reduced() {
    for frosted in [true, false] {
        let mut ui = Ui::new(1.0);
        ui.text.wait_for_fonts();
        ui.frosted = frosted;
        let q = click(&mut ui, 400.0, 60.0);
        assert!(ui.overlay_open());
        assert_eq!(q.iter().any(Quad::is_frosted), frosted, "frosted {frosted}");
    }
}
