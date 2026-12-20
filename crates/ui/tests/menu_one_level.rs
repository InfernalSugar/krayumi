//! Menus are one level (#1109): a submenu's choices are a section in the menu itself, and a
//! few short choices sit in a row as chips; each picks "Item › Choice" as before. No GPU.

use std::cell::RefCell;

use krayumi_gpu::NoAtlas;
use krayumi_ui::ui::{Frame, Ui};

const MENU: &str = "test/menu";

thread_local! {
    static PICKED: RefCell<Option<String>> = const { RefCell::new(None) };
    static TO_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn build(f: &mut Frame) {
    if TO_OPEN.with(|o| o.replace(false)) {
        f.open(MENU, 100.0, 100.0);
    }
    if let Some(p) = f.menu(MENU, |m| {
        m.item("Paste", "Ctrl+V");
        m.sub(
            "Notan view",
            "2 tones",
            &[("Off", ""), ("2 tones", ""), ("3 tones", "")],
        );
        m.head("Symmetry");
        m.chips(&[
            ("Off", "Symmetry › Off", true),
            ("Vertical", "Symmetry › Vertical", false),
        ]);
        m.separator();
    }) {
        PICKED.with(|x| *x.borrow_mut() = Some(p));
    }
}

fn pass(ui: &mut Ui) {
    let mut atlas = NoAtlas;
    ui.pass(&mut atlas, 800.0, 600.0, build);
}

fn click(ui: &mut Ui, name: &str) {
    let r = ui.rect_of(name).unwrap_or_else(|| panic!("no {name}"));
    ui.pointer_moved(r.x + r.w / 2.0, r.y + r.h / 2.0);
    pass(ui);
    ui.pointer_button(true);
    pass(ui);
    ui.pointer_button(false);
    pass(ui);
}

fn opened() -> Ui {
    let mut ui = Ui::new(1.0);
    ui.text.wait_for_fonts();
    TO_OPEN.with(|o| o.set(true));
    pass(&mut ui);
    pass(&mut ui);
    ui
}

#[test]
fn a_submenu_is_a_section_in_the_menu() {
    let mut ui = opened();
    for c in ["Off", "2 tones", "3 tones"] {
        assert!(
            ui.rect_of(&format!("{MENU}/text/Notan view › {c}"))
                .is_some(),
            "{c} in the menu itself"
        );
    }
    assert!(ui.submenu_shown().is_none(), "nothing beside it");
    click(&mut ui, &format!("{MENU}/text/Notan view › 3 tones"));
    assert_eq!(
        PICKED.with(|x| x.borrow_mut().take()).as_deref(),
        Some("Notan view › 3 tones")
    );
    assert!(!ui.overlay_open(), "a choice closes it");
}

#[test]
fn chips_sit_in_a_row_and_pick_their_value() {
    let mut ui = opened();
    let off = ui
        .rect_of(&format!("{MENU}/text/Symmetry › Off"))
        .expect("Off");
    let vert = ui
        .rect_of(&format!("{MENU}/text/Symmetry › Vertical"))
        .expect("Vertical");
    assert!(
        (off.y - vert.y).abs() < 0.5 && vert.x > off.right(),
        "one row"
    );
    click(&mut ui, &format!("{MENU}/text/Symmetry › Vertical"));
    assert_eq!(
        PICKED.with(|x| x.borrow_mut().take()).as_deref(),
        Some("Symmetry › Vertical")
    );
}
