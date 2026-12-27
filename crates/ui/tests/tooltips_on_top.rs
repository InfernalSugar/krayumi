//! Tooltips (#1147): drawn over everything, even a card's rows drawn after them; a press
//! puts a button's tooltip away until the pointer leaves it. No GPU needed.

use krayumi_gpu::{NoAtlas, Quad};
use krayumi_ui::theme::Theme;
use krayumi_ui::ui::{Frame, Rect, Ui, id};

const BUTTON: Rect = Rect {
    x: 40.0,
    y: 40.0,
    w: 80.0,
    h: 30.0,
};
/// a row of the card drawn after the tooltip, right where the tooltip goes (under the
/// button)
const LATER_ROW: Rect = Rect {
    x: 20.0,
    y: 72.0,
    w: 260.0,
    h: 40.0,
};
const ROW_FILL: [f32; 4] = [0.2, 0.6, 0.3, 1.0];

fn build(f: &mut Frame) {
    f.overlay(|f| {
        f.block(Rect::new(10.0, 10.0, 300.0, 300.0));
        f.interact(id("card/button"), BUTTON);
        f.tooltip(id("card/button"), "A button's tooltip", BUTTON);
        f.put(Quad::rect(
            LATER_ROW.x,
            LATER_ROW.y,
            LATER_ROW.w,
            LATER_ROW.h,
            ROW_FILL,
        ));
    });
}

fn pass(ui: &mut Ui) -> Vec<Quad> {
    let mut atlas = NoAtlas;
    ui.pass(&mut atlas, 600.0, 500.0, build).unwrap_or_default()
}

fn hover_till_due(ui: &mut Ui) -> Vec<Quad> {
    ui.pointer_moved(BUTTON.x + 10.0, BUTTON.y + 10.0);
    pass(ui);
    pass(ui);
    std::thread::sleep(krayumi_ui::ui::TOOLTIP_DELAY + std::time::Duration::from_millis(30));
    // (what's on screen, a few passes on: a slow machine's clock or a pass with nothing
    // new to draw mustn't miss it)
    let ink = Theme::default().ink;
    for _ in 0..10 {
        pass(ui);
        let shown = ui.shown().to_vec();
        if tooltip_at(&shown, ink).is_some() {
            return shown;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    ui.shown().to_vec()
}

fn tooltip_at(quads: &[Quad], ink: [f32; 4]) -> Option<usize> {
    quads.iter().position(|q| {
        let c = q.fill_rgba();
        // (its back, in the ink: under the button, or beside the card it's in, #1147)
        (c[0] - ink[0]).abs() < 0.01 && (c[1] - ink[1]).abs() < 0.01 && q.rect_xywh()[3] > 10.0
    })
}

#[test]
fn a_tooltip_is_drawn_over_the_cards_later_rows() {
    let mut ui = Ui::new(1.0);
    let ink = Theme::default().ink;
    let quads = hover_till_due(&mut ui);
    let tip = tooltip_at(&quads, ink).expect("the tooltip shows");
    let row = quads
        .iter()
        .position(|q| q.fill_rgba() == ROW_FILL)
        .expect("the later row is drawn");
    assert!(
        tip > row,
        "the tooltip is drawn after (over) the row: {tip} vs {row}"
    );
}

#[test]
fn a_press_puts_the_tooltip_away_till_the_pointer_leaves() {
    let mut ui = Ui::new(1.0);
    let ink = Theme::default().ink;
    assert!(tooltip_at(&hover_till_due(&mut ui), ink).is_some());
    // (every pass checked, a redrawn one or not: a pass with nothing new returns None)
    ui.pointer_button(true);
    let pressed = {
        let mut atlas = NoAtlas;
        ui.pass(&mut atlas, 600.0, 500.0, build)
    };
    let pressed = pressed.expect("the press takes the tooltip away: a new picture");
    assert!(tooltip_at(&pressed, ink).is_none(), "pressed: no tooltip");
    ui.pointer_button(false);
    let released = pass(&mut ui);
    assert!(tooltip_at(&released, ink).is_none(), "let go: still none");
    std::thread::sleep(krayumi_ui::ui::TOOLTIP_DELAY + std::time::Duration::from_millis(30));
    let later = pass(&mut ui);
    assert!(
        tooltip_at(&later, ink).is_none(),
        "still over it, later: none"
    );
    // away and back: it shows again
    ui.pointer_moved(400.0, 400.0);
    pass(&mut ui);
    assert!(
        tooltip_at(&hover_till_due(&mut ui), ink).is_some(),
        "back: it shows"
    );
}
