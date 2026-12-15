//! Smudging dabs left to the GPU (`Painter::set_gpu_strokes`): the stroke reads no canvas,
//! each dab carries what its smudging does, and whoever paints it reads the canvas and keeps
//! the bucket. Painted here from those (as when the GPU can't), every smudging brush paints
//! exactly what it paints the usual way.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use brush::Painter;

fn load(path: &Path) -> hokusai::Brush {
    let mut b = hokusai::myb::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    brush::set_brush_rgb(&mut b, 150, 60, 40);
    b
}

/// A stroke over another, `gpu`: smudging left to the GPU, which can't (its dabs painted
/// here when the stroke ends).
fn paint(b: &hokusai::Brush, under: &hokusai::Brush, gpu: bool) -> Vec<u8> {
    hokusai::brushmodes::reset_get_color_rng();
    let mut p = Painter::new(320, 200);
    p.begin_stroke();
    for i in 0..40 {
        p.stroke_to(under, 20.0 + i as f32 * 7.0, 100.0, 1.0, 0.0, 0.0, 0.01);
    }
    p.end_stroke(under);
    p.set_gpu_strokes(gpu);
    p.begin_stroke();
    for i in 0..80 {
        let t = i as f32 / 79.0;
        p.stroke_to(
            b,
            20.0 + t * 280.0,
            100.0 + (t * 7.0).sin() * 50.0,
            0.3 + 0.6 * t,
            0.2,
            0.1,
            0.008,
        );
    }
    assert_eq!(p.stroke_on_gpu(), gpu, "the stroke is the GPU's");
    p.end_stroke_gpu(b, |_, _| None);
    p.flush();
    p.rgba().to_vec()
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: run with --release")]
fn smudging_left_to_the_gpu_paints_what_the_painter_paints() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/static/brushes");
    let mut under = load(&root.join("deevad-2b-pencil.myb"));
    brush::set_brush_rgb(&mut under, 30, 90, 200);
    let mut files: Vec<_> = [root.clone(), root.join("packs")]
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "myb"))
        .collect();
    files.sort();
    let (mut n, mut bad) = (0, Vec::new());
    for f in files {
        let b = load(&f);
        let s = b.get(hokusai::BrushSetting::Smudge);
        if s.base_value == 0.0 && s.inputs.is_empty() {
            continue;
        }
        n += 1;
        if paint(&b, &under, false) != paint(&b, &under, true) {
            bad.push(f.file_stem().unwrap().to_string_lossy().into_owned());
        }
    }
    eprintln!("{n} smudging brushes, {} differ", bad.len());
    assert!(n > 100);
    assert!(bad.is_empty(), "{bad:?}");
}
