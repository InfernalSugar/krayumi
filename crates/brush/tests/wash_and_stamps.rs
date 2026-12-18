//! Watercolour washes and stamps, through the Painter as the app uses them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use brush::{Painter, set_brush_rgb};
use hokusai::{Brush, BrushSetting};

const W: u32 = 200;
const H: u32 = 120;

/// a hard round brush of radius `r` px, black
fn round(r: f32, opaque: f32) -> Brush {
    let mut b = Brush::new();
    b.get_mut(BrushSetting::Radius).base_value = r.ln();
    b.get_mut(BrushSetting::Opaque).base_value = opaque;
    b.get_mut(BrushSetting::Hardness).base_value = 0.9;
    b.get_mut(BrushSetting::DabsPerActualRadius).base_value = 3.0;
    set_brush_rgb(&mut b, 20, 40, 160);
    b
}

/// a horizontal stroke across the middle
fn stroke(p: &mut Painter, b: &Brush) {
    p.begin_stroke();
    for i in 0..=60 {
        p.stroke_to(b, 30.0 + i as f32 * 2.3, 60.0, 1.0, 0.0, 0.0, 0.01);
    }
    p.end_stroke(b);
}

fn alpha(p: &Painter, x: u32, y: u32) -> u8 {
    let id = p.layers()[0].id;
    p.layer_rgba(id)[((y * W + x) * 4 + 3) as usize]
}

#[test]
fn a_wet_edge_leaves_the_rim_darker_than_the_middle() {
    let b = round(16.0, 0.8);
    let mut plain = Painter::new(W, H);
    stroke(&mut plain, &b);
    let mut wet = Painter::new(W, H);
    wet.set_wash(0.7, 0.0, 0.0);
    stroke(&mut wet, &b);
    let (mid, rim) = ((100, 60), (100, 60 - 14));
    let plain_mid = alpha(&plain, mid.0, mid.1);
    assert!(plain_mid > 150, "the plain stroke is strong: {plain_mid}");
    let (m, r) = (alpha(&wet, mid.0, mid.1), alpha(&wet, rim.0, rim.1));
    assert!(
        (m as u32) < plain_mid as u32 * 3 / 4,
        "the middle dries paler: {m} vs {plain_mid}"
    );
    assert!(r > m, "the rim stays darker than the middle: {r} vs {m}");
    assert_eq!(alpha(&wet, 100, 5), 0, "nothing far away");
}

#[test]
fn bleeding_paint_creeps_past_the_stroke_and_undoes_in_one_step() {
    let b = round(10.0, 0.9);
    let mut plain = Painter::new(W, H);
    stroke(&mut plain, &b);
    let mut wet = Painter::new(W, H);
    wet.set_wash(0.0, 1.0, 0.0);
    stroke(&mut wet, &b);
    // a little past the plain stroke's edge (radius 10)
    let mut plain_out = 0u32;
    let mut wet_out = 0u32;
    for x in 40..170 {
        for y in [60 - 14, 60 + 14] {
            plain_out += alpha(&plain, x, y) as u32;
            wet_out += alpha(&wet, x, y) as u32;
        }
    }
    assert!(
        wet_out > plain_out + 500,
        "paint bled out: {wet_out} vs {plain_out}"
    );
    assert!(wet.undo());
    assert!(wet.is_blank(), "one undo step takes all of it away");
}

#[test]
fn granulation_speckles_an_even_wash() {
    let b = round(16.0, 1.0);
    let mut p = Painter::new(W, H);
    p.set_wash(0.0, 0.0, 1.0);
    stroke(&mut p, &b);
    let row: Vec<u8> = (60..140).map(|x| alpha(&p, x, 60)).collect();
    let (lo, hi) = (*row.iter().min().unwrap(), *row.iter().max().unwrap());
    assert!(hi as i32 - lo as i32 > 40, "speckled: {lo}..{hi}");
}

#[test]
fn erasers_and_plain_strokes_do_not_settle() {
    let b = round(12.0, 1.0);
    let mut a = Painter::new(W, H);
    stroke(&mut a, &b);
    let mut c = Painter::new(W, H);
    c.set_wash(0.0, 0.0, 0.0);
    assert!(c.wash().is_none());
    stroke(&mut c, &b);
    let id = a.layers()[0].id;
    assert_eq!(a.layer_rgba(id), c.layer_rgba(c.layers()[0].id));
}

#[test]
fn a_stamp_is_one_dab_where_the_stroke_starts() {
    let b = round(12.0, 1.0);
    let mut p = Painter::new(W, H);
    p.set_stamp(true);
    // a tap that wobbles a pixel or two: the brush's own size, at the first point
    p.begin_stroke();
    for (x, y) in [(60.0, 60.0), (61.0, 60.5), (61.5, 61.0)] {
        p.stroke_to(&b, x, y, 1.0, 0.0, 0.0, 0.01);
    }
    p.end_stroke(&b);
    assert!(alpha(&p, 60, 60) > 200, "the stamp is down");
    assert!(alpha(&p, 60, 60 + 10) > 100, "brush-sized");
    assert_eq!(alpha(&p, 60, 60 + 20), 0, "no bigger");
    assert_eq!(alpha(&p, 90, 60), 0, "and not a line");
}

#[test]
fn dragging_a_stamp_sizes_it_and_only_the_last_size_stays() {
    let b = round(6.0, 1.0);
    let mut p = Painter::new(W, H);
    p.set_stamp(true);
    p.begin_stroke();
    for i in 0..=40 {
        p.stroke_to(&b, 100.0 + i as f32, 60.0, 1.0, 0.0, 0.0, 0.01);
    }
    p.end_stroke(&b);
    // dragged 40 px: a dab of radius 40 around the first point
    assert!(alpha(&p, 100, 60 - 30) > 100, "as big as the drag");
    assert!(alpha(&p, 100 - 30, 60) > 100, "around the first point");
    assert_eq!(alpha(&p, 100, 60 - 50), 0, "no bigger");
    assert!(p.undo());
    assert!(p.is_blank());
}

/// A stamp goes down once, when the pen lifts: the drag paints nothing (a big textured dab
/// at every pen sample froze the app), and the preview says where it will go meanwhile.
#[test]
fn a_dragged_stamp_paints_nothing_until_the_pen_lifts_and_previews_meanwhile() {
    let b = round(6.0, 1.0);
    let mut p = Painter::new(W, H);
    p.set_stamp(true);
    assert!(p.stamp_preview(&b).is_empty(), "no stroke: nothing to show");
    p.begin_stroke();
    for i in 0..=40 {
        p.stroke_to(&b, 100.0, 60.0 + i as f32, 1.0, 0.0, 0.0, 0.01);
        assert!(p.is_blank(), "nothing painted mid-drag ({i})");
    }
    let pv = p.stamp_preview(&b);
    assert_eq!(pv.len(), 1);
    let [x, y, r, a] = pv[0];
    assert_eq!((x, y), (100.0, 60.0), "at the first point");
    assert!((r - 40.0).abs() < 0.01, "the drag's length: {r}");
    // (its top points the way the drag goes: dragged down, upside down)
    assert!((a.abs() - 180.0).abs() < 0.01, "turned down the drag: {a}");
    p.end_stroke(&b);
    assert!(p.stamp_preview(&b).is_empty(), "down: no preview");
    assert!(alpha(&p, 100 - 30, 60) > 100, "down, as big as the drag");
    // dragged up: upright, as a tap; dragged right: its top to the right
    for (to, want) in [((100.0, 20.0), 0.0f32), ((140.0, 100.0), 90.0)] {
        p.begin_stroke();
        p.stroke_to(&b, 100.0, 100.0, 1.0, 0.0, 0.0, 0.01);
        p.stroke_to(&b, to.0, to.1, 1.0, 0.0, 0.0, 0.01);
        let [_, _, _, a] = p.stamp_preview(&b)[0];
        assert!((a - want).abs() < 0.01, "to {to:?}: {a}");
        p.end_stroke(&b);
    }
    // a tap: the brush's own size, at once on lifting
    p.begin_stroke();
    p.stroke_to(&b, 40.0, 40.0, 1.0, 0.0, 0.0, 0.01);
    let [_, _, r, a] = p.stamp_preview(&b)[0];
    assert!(
        (r - 6.0).abs() < 0.5 && a == 0.0,
        "a tap: brush-sized, upright ({r}, {a})"
    );
    p.end_stroke(&b);
    assert!(alpha(&p, 40, 40) > 200);
}
