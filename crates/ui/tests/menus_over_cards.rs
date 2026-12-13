//! A menu opened from inside a card (drawn in the overlay too, as the canvas-first
//! interface's floating cards are) shows over the rest of that card, and the card's own
//! controls under it don't take the click (the audit of 2026-12-13: the Brushes card's
//! category list was drawn under the card's buttons and sliders). No GPU needed.

use krayumi_gpu::{NoAtlas, Quad};
use krayumi_ui::ui::{Frame, Rect, Ui, id};

#[derive(Default)]
struct App {
    open: bool,
    under: u32,
    picked: Option<String>,
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

fn under_rect() -> Rect {
    Rect::new(60.0, 100.0, 200.0, 40.0)
}

fn build(f: &mut Frame, app: &mut App) {
    let card = Rect::new(40.0, 40.0, 300.0, 400.0);
    if std::mem::take(&mut app.open) {
        f.open("card/menu", 60.0, 90.0);
    }
    f.overlay(|f| {
        f.block(card);
        // the menu, opened part way through drawing the card
        if let Some(p) = f.menu("card/menu", |m| {
            m.item("Pick me", "");
            m.item("Or me", "");
        }) {
            app.picked = Some(p);
        }
        // the card's own control, drawn after the menu, where the menu shows
        let r = under_rect();
        f.put(Quad::rect(r.x, r.y, r.w, r.h, RED));
        if f.interact(id("card/under"), r).clicked {
            app.under += 1;
        }
    });
}

#[test]
fn a_menu_opened_in_a_card_shows_over_it_and_takes_the_click() {
    let mut atlas = NoAtlas;
    let mut ui = Ui::new(1.0);
    ui.text.wait_for_fonts();
    let mut app = App {
        open: true,
        ..App::default()
    };
    let (w, h) = (600.0, 500.0);
    let mut last: Vec<Quad> = Vec::new();
    let mut pass = |ui: &mut Ui, app: &mut App, last: &mut Vec<Quad>| {
        if let Some(q) = ui.pass(&mut atlas, w, h, |f| build(f, app)) {
            *last = q;
        }
    };
    pass(&mut ui, &mut app, &mut last);
    pass(&mut ui, &mut app, &mut last);
    assert!(ui.overlay_open(), "the menu is open");
    let red = Quad::rect(
        under_rect().x,
        under_rect().y,
        under_rect().w,
        under_rect().h,
        RED,
    );
    assert!(last.contains(&red), "the card's control is drawn");
    assert_ne!(
        last.last(),
        Some(&red),
        "the menu is drawn after (over) the card's control drawn after it"
    );
    // "Pick me": 6 in, 32 tall, from y 90; right over the card's control
    let (x, y) = (100.0, 90.0 + 6.0 + 16.0);
    ui.pointer_moved(x, y);
    pass(&mut ui, &mut app, &mut last);
    ui.pointer_button(true);
    pass(&mut ui, &mut app, &mut last);
    ui.pointer_button(false);
    pass(&mut ui, &mut app, &mut last);
    assert_eq!(app.picked.as_deref(), Some("Pick me"));
    assert_eq!(
        app.under, 0,
        "the card's control under the menu wasn't clicked"
    );
}

#[derive(Default)]
struct Two {
    card: u32,
    window: u32,
}

/// A card, then a window drawn over part of it (both in the overlay, the window later).
fn card_and_window(f: &mut Frame, app: &mut Two) {
    let card = Rect::new(40.0, 40.0, 300.0, 300.0);
    f.overlay(|f| {
        f.block(card);
        if f.interact(id("card/control"), Rect::new(60.0, 60.0, 200.0, 60.0))
            .clicked
        {
            app.card += 1;
        }
    });
    let window = Rect::new(100.0, 50.0, 300.0, 200.0);
    f.overlay(|f| {
        f.block(window);
        if f.interact(id("window/control"), Rect::new(120.0, 60.0, 200.0, 60.0))
            .clicked
        {
            app.window += 1;
        }
    });
}

#[test]
fn a_window_over_a_card_takes_the_click_not_the_card_under_it() {
    let mut atlas = NoAtlas;
    let mut ui = Ui::new(1.0);
    let mut app = Two::default();
    let (w, h) = (600.0, 500.0);
    let mut pass = |ui: &mut Ui, app: &mut Two| {
        ui.pass(&mut atlas, w, h, |f| card_and_window(f, app));
    };
    pass(&mut ui, &mut app);
    pass(&mut ui, &mut app);
    // where both controls are: the window's
    ui.pointer_moved(200.0, 90.0);
    pass(&mut ui, &mut app);
    ui.pointer_button(true);
    pass(&mut ui, &mut app);
    ui.pointer_button(false);
    pass(&mut ui, &mut app);
    assert_eq!(
        (app.window, app.card),
        (1, 0),
        "only the window on top took it"
    );
    // where only the card is: the card's
    ui.pointer_moved(70.0, 90.0);
    pass(&mut ui, &mut app);
    ui.pointer_button(true);
    pass(&mut ui, &mut app);
    ui.pointer_button(false);
    pass(&mut ui, &mut app);
    assert_eq!((app.window, app.card), (1, 1));
}
