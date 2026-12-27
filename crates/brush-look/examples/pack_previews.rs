//! The packs page's brush pictures: every brush of the built private packs drawn exactly as the
//! app's brush list draws it (`preview::draw` at the wide size, 300 × 68: an S stroke in ink on
//! white), saved as `<out>/<pack id>/<n>.png` (n: the brush's place in its pack).
//!
//!   cargo run -p krayumi-brush-look --release --example pack_previews -- \
//!     <built packs folder> assets/brushes <out>
use krayumi_brush_look::{Grey, Texture};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

/// The app's wide picture (`WIDE_W` × `WIDE_H` in the app's `brushes/preview.rs`).
const W: u32 = 300;
const H: u32 = 68;

fn grey(path: &Path) -> Option<Grey> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let px = img
        .pixels()
        .map(|p| if p[3] == 0 { 0 } else { p[0] })
        .collect();
    Some(Grey { w, h, px })
}

/// `preview::draw`'s stroke, the same, painted over `under` (a light wash: what an eraser
/// rubs out or a blender smears, which white paper can't show).
fn draw_over(
    myb: &str,
    texture: &Texture,
    w: u32,
    h: u32,
    under: &[u8],
    picture: &mut dyn FnMut(&str) -> Option<Grey>,
) -> Vec<u8> {
    let Ok(src) = hokusai::myb::from_str(myb) else {
        return under.to_vec();
    };
    let ink = [0x16, 0x16, 0x1a];
    let (wf, hf) = (w as f64, h as f64);
    let b1 = krayumi_brush_look::setup(&src, 1.0, 1.0, ink, false);
    let s = texture.strands.filter(|s| s.count >= 2);
    let wide = s.map_or(1.0, |s| {
        1.0 + s.spread as f64 * (0.5 + 0.3 * s.wobble as f64)
    });
    let r1 = krayumi_brush_look::radius(&b1) as f64;
    let scale = ((hf * 0.12) / (r1 * wide)).min(1.0) as f32;
    let mut b = krayumi_brush_look::setup(&src, scale, 1.0, ink, false);
    let er = src.get(hokusai::BrushSetting::Eraser).base_value;
    b.get_mut(hokusai::BrushSetting::Eraser).base_value = er;
    let radius = krayumi_brush_look::radius(&b) as f64;
    let mut p = brush::Painter::new(w, h);
    let id = p.active_layer();
    p.replace_layer_rgba(id, under, false);
    krayumi_brush_look::style(
        &mut p,
        texture,
        &mut std::collections::HashMap::new(),
        picture,
    );
    p.begin_stroke();
    let steps = (wf / 3.5).round() as usize;
    let r = (hf * 0.3).min(radius * 1.5 * wide);
    let amp = (hf / 2.0 - r - 6.0).max(4.0);
    let m = (20f64).min(wf * 0.1) + r;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = m + t * (wf - 2.0 * m);
        let y = hf / 2.0 + (t * std::f64::consts::PI * 2.0).sin() * amp * 0.75;
        let pressure = 0.08 + 0.92 * (t * std::f64::consts::PI).sin();
        p.stroke_to(&b, x as f32, y as f32, pressure as f32, 0.0, 0.0, 0.012);
    }
    p.end_stroke(&b);
    p.flush();
    p.rgba().to_vec()
}

/// A wash for erasers and blenders: soft grey to soft colour, left to right.
fn wash(w: u32, h: u32) -> Vec<u8> {
    let (a, b) = ([0xb8u8, 0xbc, 0xc8], [0xe2u8, 0xb8, 0xa4]);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..h {
        for x in 0..w {
            let t = x as f32 / (w - 1) as f32;
            for c in 0..3 {
                out.push((a[c] as f32 * (1.0 - t) + b[c] as f32 * t) as u8);
            }
            out.push(255);
        }
    }
    out
}

/// Whether ink reaches the picture's edges (a stroke bigger than the strip).
fn spills(px: &[u8], w: u32, h: u32) -> bool {
    let dark = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        px[i] < 200
    };
    (0..w).any(|x| dark(x, 0) || dark(x, h - 1)) || (0..h).any(|y| dark(0, y) || dark(w - 1, y))
}

fn shrink(px: Vec<u8>, w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_raw(w, h, px).unwrap();
    image::imageops::resize(&img, W, H, image::imageops::FilterType::Lanczos3).into_raw()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("pack_previews <built packs folder> <assets/brushes> <out>");
        std::process::exit(2);
    }
    let packs = PathBuf::from(&args[1]); // manifest.json, *.myb, gen/
    let library = PathBuf::from(&args[2]); // gen/, textures/
    let out = PathBuf::from(&args[3]);
    let m: serde_json::Value =
        serde_json::from_slice(&std::fs::read(packs.join("manifest.json")).unwrap()).unwrap();
    let brushes = m["brushes"].as_array().unwrap();
    let mut jobs = Vec::new();
    for p in m["packs"].as_array().unwrap() {
        let id = p["id"].as_str().unwrap();
        for (n, b) in brushes.iter().filter(|b| b["pack"] == id).enumerate() {
            jobs.push((id.to_string(), n, b.clone()));
        }
    }
    let done: usize = jobs
        .par_iter()
        .map(|(pack, n, b)| {
            let bid = b["id"].as_str().unwrap();
            let Ok(myb) = std::fs::read_to_string(packs.join(format!("{bid}.myb"))) else {
                return 0;
            };
            let tex: Texture = serde_json::from_value(b["texture"].clone()).unwrap_or_default();
            let mut picture = |id: &str| {
                if let Some(f) = id.strip_prefix("pic-") {
                    grey(&library.join("textures").join(format!("{f}.png")))
                } else {
                    grey(&packs.join("gen").join(format!("{id}.png")))
                        .or_else(|| grey(&library.join("gen").join(format!("{id}.png"))))
                }
            };
            // the app's picture; a stamp bigger than the strip: drawn on a bigger one, shrunk
            let mut px = krayumi_brush_look::preview::draw(&myb, &tex, W, H, &mut picture);
            if spills(&px, W, H) {
                for k in [2, 3, 4, 6, 8, 12] {
                    let big =
                        krayumi_brush_look::preview::draw(&myb, &tex, W * k, H * k, &mut picture);
                    if !spills(&big, W * k, H * k) || k == 12 {
                        px = shrink(big, W * k, H * k);
                        break;
                    }
                }
            }
            // nothing on white: an eraser, a blender: drawn over a wash
            let inked = px.chunks(4).filter(|p| p[0] < 235).count() as f32 / (W * H) as f32;
            if inked < 0.003 {
                px = draw_over(&myb, &tex, W, H, &wash(W, H), &mut picture);
            }
            let dir = out.join(pack);
            std::fs::create_dir_all(&dir).unwrap();
            image::RgbaImage::from_raw(W, H, px)
                .unwrap()
                .save(dir.join(format!("{n}.png")))
                .unwrap();
            1
        })
        .sum();
    println!("drew {done} of {}", jobs.len());
}
