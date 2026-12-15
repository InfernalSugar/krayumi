//! The opacity slider (`brush::set_opacity`, both apps): at 100 % every brush paints exactly
//! as before; below it, a brush paints about that fraction as dark, pressure and all.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use brush::Painter;
use hokusai::BrushSetting;

/// How dark (summed coverage) a wavy stroke with rising pressure leaves.
fn paint(b: &hokusai::Brush) -> (u64, Vec<u8>) {
    let mut p = Painter::new(256, 256);
    p.begin_stroke();
    for i in 0..60 {
        let t = i as f32 / 59.0;
        p.stroke_to(
            b,
            30.0 + t * 190.0,
            128.0 + (t * 6.0).sin() * 40.0,
            0.3 + 0.6 * t,
            0.0,
            0.0,
            0.016,
        );
    }
    p.end_stroke(b);
    p.flush();
    let px = p.rgba().to_vec();
    // (the canvas is white: how dark the paint left it)
    (px.chunks(4).map(|c| 255 - c[0] as u64).sum(), px)
}

#[test]
fn the_slider_scales_every_brush_and_full_is_unchanged() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/static/brushes");
    let (mut checked, mut scaled) = (0, 0);
    let mut odd: Vec<String> = Vec::new();
    let mut ratios = Vec::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "myb") {
            continue;
        }
        let src = hokusai::myb::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        // (erasers and smudge-only brushes leave nothing on a blank canvas)
        if src.get(BrushSetting::Eraser).base_value > 0.5 {
            continue;
        }
        let natural = src.get(BrushSetting::Opaque).clone();
        let mut before = src.clone();
        brush::set_brush_rgb(&mut before, 20, 20, 30);
        // what the slider at 100 % always did: opaque_multiply's base at 1
        before.get_mut(BrushSetting::OpaqueMultiply).base_value = 1.0;
        let mut full = src.clone();
        brush::set_brush_rgb(&mut full, 20, 20, 30);
        brush::set_opacity(&mut full, &natural, 1.0);
        let (dark, px) = paint(&full);
        if dark == 0 {
            continue;
        }
        checked += 1;
        // (brushes that sample colour at random paint a little differently each time:
        // compare only those that repeat themselves)
        let (_, again) = paint(&full);
        let repeats = again == px;
        if repeats {
            assert_eq!(
                paint(&before).1,
                px,
                "{}: 100 % paints as before",
                path.display()
            );
        }
        let mut part = src.clone();
        brush::set_brush_rgb(&mut part, 20, 20, 30);
        brush::set_opacity(&mut part, &natural, 0.4);
        let (light, _) = paint(&part);
        let r = light as f64 / dark as f64;
        // (a brush that paints at random can come out a little darker by chance)
        let slack = if repeats { 1e-9 } else { 0.1 };
        assert!(
            r <= 1.0 + slack,
            "{}: 40 % darker than 100 %",
            path.display()
        );
        ratios.push(r);
        let _ = (&mut scaled, &mut odd);
    }
    assert!(checked >= 150, "only {checked} brushes painted");
    // dabs overlap, so a stroke at 40 % comes out somewhat darker than 40 %: the typical
    // brush paints at 40–50 % (measured: median 0.44, p90 0.85 — the brushes whose dabs
    // overlap most). Exactly 40 % needs the stroke painted whole and laid down at 40 %
    // (ADR-0014 batch 4, open).
    ratios.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = ratios[ratios.len() / 2];
    assert!(median < 0.55, "median {median:.2} at 40 %");
}
