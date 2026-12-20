//! The shared motion (#1136): a card grows in from 92 % and fades in over 200 ms, from the
//! top middle of it; Reduce motion shows it at once. No GPU needed.

use krayumi_gpu::{NoAtlas, Quad};
use krayumi_ui::ui::{Frame, Rect, Ui};

const CARD: Rect = Rect {
    x: 100.0,
    y: 100.0,
    w: 200.0,
    h: 120.0,
};

fn build(f: &mut Frame) {
    f.overlay(|f| {
        f.block(CARD);
        f.name_rect("window/Test", CARD);
        f.put(Quad::rect(
            CARD.x,
            CARD.y,
            CARD.w,
            CARD.h,
            [0.2, 0.2, 0.25, 1.0],
        ));
    });
}

/// The card's back: the biggest quad drawn (faded at first, so found by its size).
fn back_width(q: &[Quad]) -> f32 {
    q.iter()
        .map(|q| q.rect_xywh())
        .filter(|r| r[3] > 50.0)
        .map(|r| r[2])
        .fold(0.0, f32::max)
}

#[test]
fn a_card_grows_in_then_stands_at_its_size() {
    let mut ui = Ui::new(1.0);
    ui.motion = true;
    let mut atlas = NoAtlas;
    let first = ui.pass(&mut atlas, 600.0, 400.0, build).unwrap_or_default();
    let w0 = back_width(&first);
    assert!(w0 > 0.0 && w0 < CARD.w - 1.0, "it starts smaller: {w0}");
    std::thread::sleep(std::time::Duration::from_millis(260));
    let later = ui.pass(&mut atlas, 600.0, 400.0, build).unwrap_or_default();
    assert!(
        (back_width(&later) - CARD.w).abs() < 0.5,
        "then its own size"
    );
}

#[test]
fn reduce_motion_shows_it_at_once() {
    let mut ui = Ui::new(1.0);
    ui.motion = true;
    ui.reduce_motion = true;
    let mut atlas = NoAtlas;
    let first = ui.pass(&mut atlas, 600.0, 400.0, build).unwrap_or_default();
    assert!((back_width(&first) - CARD.w).abs() < 0.5, "no growing");
}
