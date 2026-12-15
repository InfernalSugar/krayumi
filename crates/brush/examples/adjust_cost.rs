//! How long an Adjust or filter preview takes on a full 4K layer (the whole layer painted),
//! each recomputed from the original as a slider moves.
//!   cargo run --release -p krayumi-brush --example adjust_cost
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::time::Instant;

use brush::Painter;
use brush::adjust::ColourAdjust;
use brush::filters::Filter;

fn main() {
    let mut p = Painter::new(3840, 2160);
    // the whole layer painted
    let rgba: Vec<u8> = (0..3840 * 2160)
        .flat_map(|i| {
            let (x, y) = (i % 3840, i / 3840);
            [(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255]
        })
        .collect();
    let id = p.add_image_layer("Picture", &rgba);
    p.set_active_layer(id);
    let none = ColourAdjust {
        hue: 0.0,
        saturation: 0.0,
        brightness: 0.0,
        contrast: 0.0,
        blur: 0.0,
        recolour: None,
        tone: None,
        map: None,
        balance: None,
    };
    type Case = (&'static str, Box<dyn Fn(&mut Painter)>);
    let cases: Vec<Case> = vec![
        (
            "hue+sat+bright+contrast",
            Box::new(move |p| {
                p.adjust_preview(ColourAdjust {
                    hue: 30.0,
                    saturation: 0.3,
                    brightness: 0.1,
                    contrast: 0.2,
                    ..none
                })
            }),
        ),
        (
            "blur 8",
            Box::new(move |p| p.adjust_preview(ColourAdjust { blur: 8.0, ..none })),
        ),
        (
            "blur 40",
            Box::new(move |p| p.adjust_preview(ColourAdjust { blur: 40.0, ..none })),
        ),
        (
            "curves",
            Box::new(move |p| {
                p.adjust_preview(ColourAdjust {
                    tone: Some([[128u8; 256]; 3]),
                    ..none
                })
            }),
        ),
        (
            "sharpen",
            Box::new(|p| {
                p.filter_preview(Filter::Sharpen {
                    amount: 1.0,
                    radius: 2.0,
                })
            }),
        ),
        (
            "motion blur 30",
            Box::new(|p| {
                p.filter_preview(Filter::MotionBlur {
                    angle: 20.0,
                    distance: 30.0,
                })
            }),
        ),
        (
            "noise",
            Box::new(|p| {
                p.filter_preview(Filter::Noise {
                    amount: 0.3,
                    mono: true,
                    seed: 1,
                })
            }),
        ),
        (
            "halftone",
            Box::new(|p| {
                p.filter_preview(Filter::Halftone {
                    size: 8.0,
                    mono: false,
                })
            }),
        ),
        (
            "chromatic",
            Box::new(|p| p.filter_preview(Filter::Chromatic { amount: 6.0 })),
        ),
        (
            "gaussian 4",
            Box::new(|p| p.filter_preview(Filter::Gaussian { radius: 2.5 })),
        ),
        (
            "gaussian 40",
            Box::new(|p| p.filter_preview(Filter::Gaussian { radius: 40.0 })),
        ),
        (
            "box 20",
            Box::new(|p| p.filter_preview(Filter::BoxBlur { radius: 20.0 })),
        ),
        (
            "zoom",
            Box::new(|p| {
                p.filter_preview(Filter::Zoom {
                    amount: 0.3,
                    cx: 0.5,
                    cy: 0.5,
                })
            }),
        ),
        (
            "spin",
            Box::new(|p| {
                p.filter_preview(Filter::Spin {
                    angle: 20.0,
                    cx: 0.5,
                    cy: 0.5,
                })
            }),
        ),
        (
            "perspective",
            Box::new(|p| {
                p.filter_preview(Filter::Perspective {
                    amount: 0.3,
                    cx: 0.5,
                    cy: 0.5,
                    angle: Some(30.0),
                })
            }),
        ),
        (
            "surface 8",
            Box::new(|p| {
                p.filter_preview(Filter::Surface {
                    radius: 8.0,
                    threshold: 0.1,
                })
            }),
        ),
        (
            "bloom",
            Box::new(|p| {
                p.filter_preview(Filter::Bloom {
                    threshold: 0.6,
                    size: 20.0,
                    strength: 1.0,
                })
            }),
        ),
        (
            "glitch",
            Box::new(|p| {
                p.filter_preview(Filter::Glitch {
                    amount: 0.5,
                    block: 16.0,
                    seed: 3,
                })
            }),
        ),
    ];
    let mut cases = cases;
    // the newer filters, by name and numbers as the apps pass them
    for (kind, parts) in [
        ("lens", [6.0, 0.5, 0.0, 0.0]),
        ("lens", [40.0, 0.5, 6.0, 0.0]),
        ("unsharp", [1.0, 3.0, 0.05, 0.0]),
        ("median", [3.0, 0.0, 0.0, 0.0]),
        ("posterize", [6.0, 0.0, 0.0, 0.0]),
        ("threshold", [0.5, 0.0, 0.0, 0.0]),
        ("invert", [1.0, 0.0, 0.0, 0.0]),
        ("emboss", [45.0, 3.0, 2.0, 0.0]),
        ("pixelate", [16.0, 0.0, 0.0, 0.0]),
        ("oil", [6.0, 0.0, 0.0, 0.0]),
        ("edges", [1.0, 0.0, 0.0, 0.0]),
        ("highpass", [6.0, 0.0, 0.0, 0.0]),
        ("clouds", [200.0, 6.0, 0.0, 0.0]),
        ("displace", [20.0, 80.0, 0.0, 0.0]),
        ("lens-distort", [0.4, 0.5, 0.5, 0.0]),
        ("vignette", [0.6, 0.4, 0.5, 0.0]),
        ("remove-white", [0.0, 0.0, 0.0, 0.0]),
    ] {
        let f = Filter::from_parts(kind, parts, false, 1).unwrap();
        let name: &'static str = Box::leak(format!("{kind} {}", parts[0]).into_boxed_str());
        cases.push((name, Box::new(move |p: &mut Painter| p.filter_preview(f))));
    }
    for (name, f) in cases {
        assert!(p.adjust_begin());
        let mut times = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            f(&mut p);
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
        // (a fingerprint of what it made: the same before and after a speed-up)
        p.flush();
        let px = p.layer_rgba(id);
        let mut hash: u64 = 0xcbf29ce484222325;
        for b in &px {
            hash = (hash ^ *b as u64).wrapping_mul(0x100000001b3);
        }
        p.adjust_cancel();
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "{name:26} median {:7.1} ms  max {:7.1} ms  {hash:016x}",
            times[2], times[4]
        );
    }
}
