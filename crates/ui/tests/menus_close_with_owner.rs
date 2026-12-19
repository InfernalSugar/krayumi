//! A menu closes with what opened it (#1156): once nothing draws it (its card put away),
//! it's closed, not left open and invisible over the canvas; and pressing the button that
//! opened it again closes it (#1110). No GPU needed.

use krayumi_gpu::NoAtlas;
use krayumi_ui::ui::{Frame, Rect, Ui, id};

struct App {
    card: bool,
}

const BUTTON: Rect = Rect {
    x: 20.0,
    y: 20.0,
    w: 80.0,
    h: 30.0,
};

fn build(f: &mut Frame, app: &mut App) {
    if !app.card {
        return;
    }
    f.overlay(|f| {
        f.block(Rect::new(10.0, 10.0, 300.0, 300.0));
        if f.interact(id("card/plus"), BUTTON).clicked {
            f.open("card/new", BUTTON.x, BUTTON.bottom());
        }
        let _ = f.menu("card/new", |m| {
            m.item("Layer", "");
            m.item("Group", "");
        });
    });
}

fn click(ui: &mut Ui, app: &mut App, x: f32, y: f32) {
    let mut atlas = NoAtlas;
    ui.pointer_moved(x, y);
    ui.pass(&mut atlas, 600.0, 500.0, |f| build(f, app));
    ui.pointer_button(true);
    ui.pass(&mut atlas, 600.0, 500.0, |f| build(f, app));
    ui.pointer_button(false);
    ui.pass(&mut atlas, 600.0, 500.0, |f| build(f, app));
}

fn pass(ui: &mut Ui, app: &mut App) {
    let mut atlas = NoAtlas;
    ui.pass(&mut atlas, 600.0, 500.0, |f| build(f, app));
}

#[test]
fn a_menu_closes_when_its_card_goes() {
    let mut ui = Ui::new(1.0);
    ui.text.wait_for_fonts();
    let mut app = App { card: true };
    pass(&mut ui, &mut app);
    click(&mut ui, &mut app, 40.0, 35.0);
    assert!(ui.overlay_open(), "the + opens its menu");
    // the card put away (another card opened in its place): its menu goes with it
    app.card = false;
    pass(&mut ui, &mut app);
    pass(&mut ui, &mut app);
    assert!(!ui.overlay_open(), "no menu left open, unseen");
    // the card back: its menu doesn't come back with it
    app.card = true;
    pass(&mut ui, &mut app);
    assert!(!ui.overlay_open(), "the menu stays closed");
}

#[test]
fn pressing_the_button_again_closes_its_menu() {
    let mut ui = Ui::new(1.0);
    ui.text.wait_for_fonts();
    let mut app = App { card: true };
    pass(&mut ui, &mut app);
    click(&mut ui, &mut app, 40.0, 35.0);
    assert!(ui.overlay_open(), "opened");
    click(&mut ui, &mut app, 40.0, 35.0);
    assert!(!ui.overlay_open(), "the same button closes it");
    click(&mut ui, &mut app, 40.0, 35.0);
    assert!(ui.overlay_open(), "and opens it again");
}
