//! Every bundled brush paints exactly what the published engine (hokusai-core 0.3.0) paints:
//! Krayumi's copy in `third_party/hokusai-core` is faster, not different.
//! `fixtures/engine_fingerprints.txt` was made with the published crate (see
//! `third_party/hokusai-core/KRAYUMI.md`); each brush is painted twice in a row, in name
//! order, on one thread, as it was then (brushes that sample colour at random paint the two
//! differently, the same way each time).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use brush::Painter;
use std::fs;
use std::path::Path;

fn load(dir: &Path, id: &str) -> hokusai::Brush {
    let mut b = hokusai::myb::from_str(&fs::read_to_string(dir.join(format!("{id}.myb"))).unwrap())
        .unwrap();
    brush::set_brush_rgb(&mut b, 150, 60, 40);
    b
}

fn fingerprint(dir: &Path, id: &str) -> u64 {
    let b = load(dir, id);
    let mut p = Painter::new(320, 200);
    let mut base = load(dir, "deevad-2b-pencil");
    brush::set_brush_rgb(&mut base, 30, 90, 200);
    p.begin_stroke();
    for i in 0..40 {
        p.stroke_to(&base, 20.0 + i as f32 * 7.0, 100.0, 1.0, 0.0, 0.0, 0.01);
    }
    p.end_stroke(&base);
    p.begin_stroke();
    for i in 0..80 {
        let t = i as f32 / 79.0;
        p.stroke_to(
            &b,
            20.0 + t * 280.0,
            100.0 + (t * 7.0).sin() * 50.0,
            0.3 + 0.6 * t,
            0.2,
            0.1,
            0.008,
        );
    }
    p.end_stroke(&b);
    p.flush();
    // FNV-1a: the same on every machine and Rust version
    p.rgba().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: run with --release")]
fn every_brush_paints_what_the_published_engine_paints() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/static/brushes");
    let want = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/engine_fingerprints.txt"),
    )
    .unwrap();
    // (in name order on this one thread: the random brushes depend on what came before)
    let got: String = std::thread::spawn(move || {
        let mut ids: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| {
                let p = e.unwrap().path();
                (p.extension()? == "myb")
                    .then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
            })
            .collect();
        ids.sort();
        ids.iter()
            .map(|id| format!("{id} {} {}\n", fingerprint(&dir, id), fingerprint(&dir, id)))
            .collect()
    })
    .join()
    .unwrap();
    let differ: Vec<&str> = want
        .lines()
        .zip(got.lines())
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.split(' ').next().unwrap())
        .collect();
    assert!(differ.is_empty(), "paint differently: {differ:?}");
    assert_eq!(want.lines().count(), got.lines().count());
}
