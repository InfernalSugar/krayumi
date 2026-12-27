//! No keyboard (#1163): a number field's value changes by dragging across it, and a focused
//! one shows a number pad; a text field doesn't. No GPU.

use std::cell::RefCell;

use krayumi_gpu::NoAtlas;
use krayumi_ui::ui::{Frame, Rect, Ui};

thread_local! {
    static NUM: RefCell<String> = RefCell::new("12".into());
    static TEXT: RefCell<String> = RefCell::new("Fox".into());
}

fn build(f: &mut Frame) {
    f.column_in(Rect::new(40.0, 40.0, 300.0, 200.0), 10.0, |f| {
        NUM.with(|n| {
            f.text_field("test/num", &mut n.borrow_mut(), "", 120.0);
        });
        TEXT.with(|n| {
            f.text_field("test/text", &mut n.borrow_mut(), "", 120.0);
        });
    });
}

fn pass(ui: &mut Ui) {
    let mut atlas = NoAtlas;
    ui.pass(&mut atlas, 800.0, 600.0, build);
}

fn ui() -> Ui {
    let mut ui = Ui::new(1.0);
    ui.text.wait_for_fonts();
    ui.no_keys = true;
    pass(&mut ui);
    pass(&mut ui);
    ui
}

fn click_at(ui: &mut Ui, r: Rect) {
    ui.pointer_moved(r.x + r.w / 2.0, r.y + r.h / 2.0);
    pass(ui);
    ui.pointer_button(true);
    pass(ui);
    ui.pointer_button(false);
    pass(ui);
    pass(ui);
}

#[test]
fn a_number_is_dragged_and_typed_on_a_pad() {
    let mut ui = ui();
    let r = ui.rect_of("test/num").expect("the field");
    // dragged 30 px right: 5 more
    ui.pointer_moved(r.x + 20.0, r.y + r.h / 2.0);
    pass(&mut ui);
    ui.pointer_button(true);
    pass(&mut ui);
    ui.pointer_moved(r.x + 50.0, r.y + r.h / 2.0);
    pass(&mut ui);
    ui.pointer_button(false);
    pass(&mut ui);
    pass(&mut ui);
    assert_eq!(NUM.with(|n| n.borrow().clone()), "17");
    // the pad under it: ⌫ ⌫ 4 0 ✓
    let pad = ui.rect_of("test/num/pad").expect("a number pad");
    assert!(pad.y >= r.bottom(), "{pad:?} under the field {r:?}");
    for k in ["⌫", "⌫", "4", "0"] {
        let b = ui.rect_of(&format!("test/num/pad/{k}")).expect(k);
        click_at(&mut ui, b);
    }
    assert_eq!(NUM.with(|n| n.borrow().clone()), "40");
    let done = ui.rect_of("test/num/pad/✓").unwrap();
    click_at(&mut ui, done);
    assert!(ui.rect_of("test/num/pad").is_none(), "✓ put it away");
}

#[test]
fn a_text_field_gets_no_pad() {
    let mut ui = ui();
    let r = ui.rect_of("test/text").expect("the field");
    click_at(&mut ui, r);
    assert!(ui.rect_of("test/text/pad").is_none());
    assert_eq!(TEXT.with(|n| n.borrow().clone()), "Fox");
}
