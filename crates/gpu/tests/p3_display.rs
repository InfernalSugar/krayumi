//! A Display P3 document is shown converted to sRGB, the screen's space, by the compositor
//! as crates/colour converts it (the layers are untouched). Skipped without a GPU.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use krayumi_gpu::{Compositor, Gpu, GpuLayer, TilePx};

fn encode(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}
fn decode(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// what a 64 × 64 canvas of one opaque colour (bytes) composites to (RGB bytes)
fn shown(gpu: &Gpu, rgb: [u8; 3], p3: bool) -> [u8; 3] {
    let lut: Vec<f32> = (0..=32768)
        .map(|i| encode(i as f64 / 32768.0) as f32)
        .collect();
    let mut c = Compositor::new(gpu, 64, 64, &lut, 64 << 20).unwrap();
    let v = rgb.map(|b| (decode(b as f64 / 255.0) * 32768.0).round() as u16);
    let px: Box<TilePx> = Box::new([[[v[0], v[1], v[2], 32768]; 64]; 64]);
    c.put_tile(gpu, 1, (0, 0), Some(&px)).unwrap();
    c.set_p3_display(p3);
    c.set_frame(
        gpu,
        &[GpuLayer {
            source: 1,
            mask: None,
            opacity: 1.0,
            blend: 0,
            visible: true,
            clip: false,
            adjust: None,
            group: 0,
        }],
        &[],
    );
    c.composite_all(gpu).unwrap();
    let out = c.read_back(gpu).unwrap();
    let p = &out[(32 * 64 + 32) * 4..][..4];
    [p[0], p[1], p[2]]
}

#[test]
fn p3_pixels_are_shown_as_srgb() {
    let Ok(gpu) = Gpu::new() else {
        eprintln!("skipped: no GPU");
        return;
    };
    let to_srgb = colour::Converter::new(colour::Space::DisplayP3, colour::Space::Srgb);
    for rgb in [
        [128u8, 200, 64],
        [255, 0, 0],
        [30, 90, 220],
        [200, 200, 200],
    ] {
        let plain = shown(&gpu, rgb, false);
        assert!(
            plain.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 1),
            "{rgb:?}: {plain:?}"
        );
        let got = shown(&gpu, rgb, true);
        let want = to_srgb.rgb8(rgb);
        assert!(
            got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1),
            "{rgb:?}: {got:?}, want {want:?}"
        );
    }
}
