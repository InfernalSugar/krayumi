//! A filter plugin (#970) on the machine's GPU: the sample (sepia) and a filter reading its
//! neighbours, against the same arithmetic on the CPU. Skips (passes) where there's no
//! Vulkan.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use krayumi_gpu::{Error, Gpu, PluginFilter};

fn gpu() -> Option<Gpu> {
    match Gpu::new() {
        Ok(g) => Some(g),
        Err(e @ (Error::NoLoader(_) | Error::NoDevice(_))) => {
            eprintln!("skipped: no GPU ({e})");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn run(gpu: &Gpu, code: &str, w: u32, h: u32, p: [f32; 4], px: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let words = krayumi_plugins::compile_filter(code).unwrap();
    let entry = std::ffi::CString::new(krayumi_plugins::ENTRY).unwrap();
    let mut f = PluginFilter::new(gpu, &words, &entry).unwrap();
    f.run(gpu, w, h, p, px).unwrap()
}

#[test]
fn the_sample_tones_the_layer_as_the_cpu_does() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (16u32, 8u32);
    let px: Vec<[f32; 4]> = (0..w * h)
        .map(|i| {
            [
                (i % 7) as f32 / 6.0,
                (i % 5) as f32 / 4.0,
                (i % 3) as f32 / 2.0,
                0.5,
            ]
        })
        .collect();
    // strength 1, no dark edge: plain sepia, alpha kept
    let out = run(
        &gpu,
        krayumi_plugins::SAMPLE_CODE,
        w,
        h,
        [1.0, 0.0, 0.0, 0.0],
        &px,
    );
    for (a, b) in px.iter().zip(&out) {
        let r = (0.393 * a[0] + 0.769 * a[1] + 0.189 * a[2]).min(1.0);
        let g = (0.349 * a[0] + 0.686 * a[1] + 0.168 * a[2]).min(1.0);
        let bl = (0.272 * a[0] + 0.534 * a[1] + 0.131 * a[2]).min(1.0);
        for (x, y) in [r, g, bl, a[3]].iter().zip(b) {
            assert!((x - y).abs() < 1e-4, "{a:?} → {b:?}");
        }
    }
    // the dark edge darkens the corners, not the middle
    let out = run(
        &gpu,
        krayumi_plugins::SAMPLE_CODE,
        w,
        h,
        [0.0, 1.0, 0.0, 0.0],
        &vec![[1.0; 4]; (w * h) as usize],
    );
    assert!(out[0][0] < 0.5, "a corner: {:?}", out[0]);
    let mid = (h / 2 * w + w / 2) as usize;
    assert!(out[mid][0] > 0.95, "the middle: {:?}", out[mid]);
}

#[test]
fn a_filter_reads_its_neighbours_clamped_at_the_edges() {
    let Some(gpu) = gpu() else { return };
    // each pixel takes its left neighbour's colour (the first column keeps its own)
    let code = "fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { return px(at.x - 1, at.y) * p.x; }";
    let px: Vec<[f32; 4]> = (0..4).map(|i| [i as f32 / 4.0, 0.0, 0.0, 1.0]).collect();
    let out = run(&gpu, code, 4, 1, [1.0, 0.0, 0.0, 0.0], &px);
    let reds: Vec<f32> = out.iter().map(|p| p[0]).collect();
    assert_eq!(reds, [0.0, 0.0, 0.25, 0.5]);
    // and what it returns is clamped to 0–1
    let out = run(&gpu, code, 4, 1, [9.0, 0.0, 0.0, 0.0], &px);
    assert!(
        out.iter()
            .all(|p| p.iter().all(|v| (0.0..=1.0).contains(v)))
    );
}
