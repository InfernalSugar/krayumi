//! The wheel scrolls a list wherever it is: on the page, in a card (the canvas-first
//! interface's floating cards, the card blocked before or after its list is drawn), in a
//! card's pop-up (#1106). No GPU needed.

use krayumi_gpu::NoAtlas;
use krayumi_ui::ui::{Frame, Rect, Ui};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Where {
    Page,
    CardBlockedFirst,
    CardBlockedAfter,
}

const CARD: Rect = Rect {
    x: 40.0,
    y: 40.0,
    w: 300.0,
    h: 300.0,
};

fn list(f: &mut Frame) {
    f.scroll_area("list", 200.0, 2000.0, |f| {
        for i in 0..50 {
            f.label(&format!("Row {i}"));
        }
    });
}

fn build(f: &mut Frame, at: Where, off: &mut f32) {
    match at {
        Where::Page => f.column_in(CARD, 0.0, list),
        Where::CardBlockedFirst => f.overlay(|f| {
            f.block(CARD);
            f.column_in(CARD, 0.0, list);
        }),
        Where::CardBlockedAfter => f.overlay(|f| {
            f.column_in(CARD, 0.0, list);
            f.block(CARD);
        }),
    }
    *off = f.value("list/scroll", 0.0);
}

#[test]
fn the_wheel_scrolls_a_list_in_a_card() {
    for at in [
        Where::Page,
        Where::CardBlockedFirst,
        Where::CardBlockedAfter,
    ] {
        let mut ui = Ui::new(1.0);
        ui.text.wait_for_fonts();
        ui.smooth_scroll = false;
        let mut atlas = NoAtlas;
        let mut off = 0.0f32;
        let mut pass = |ui: &mut Ui, off: &mut f32| {
            ui.pass(&mut atlas, 600.0, 500.0, |f| build(f, at, off));
        };
        pass(&mut ui, &mut off);
        pass(&mut ui, &mut off);
        ui.pointer_moved(150.0, 120.0);
        pass(&mut ui, &mut off);
        ui.scrolled(60.0);
        pass(&mut ui, &mut off);
        pass(&mut ui, &mut off);
        assert!(off > 30.0, "{at:?}: the wheel scrolled the list ({off})");
    }
}
