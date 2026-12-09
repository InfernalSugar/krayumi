//! The picture of a stroke drawn with a brush, as the app's brush picker shows each brush
//! (moved from the app's `brushes/preview.rs`, #757; the website's converter draws community
//! brushes' sample strokes with it).

use std::collections::HashMap;

use super::{Grey, Texture};

/// The picker's picture side in pixels (shown 56 across, sharp up to twice that).
pub const SIDE: u32 = 112;

/// The picture of brush file `myb` with `texture`, `w` × `h` (straight RGBA8): the current
/// app's `BrushPreview` with `fit` (a big brush shrunk to show all of it).
/// `picture` gives the texture's pictures by id.
pub fn draw(
    myb: &str,
    texture: &Texture,
    w: u32,
    h: u32,
    picture: &mut dyn FnMut(&str) -> Option<Grey>,
) -> Vec<u8> {
    let Ok(src) = hokusai::myb::from_str(myb) else {
        return vec![255; (w * h * 4) as usize];
    };
    let ink = [0x16, 0x16, 0x1a];
    let (wf, hf) = (w as f64, h as f64);
    let b1 = super::setup(&src, 1.0, 1.0, ink, false);
    // (strands paint a bundle: half its width each side, as a multiple of the radius)
    let s = texture.strands.filter(|s| s.count >= 2);
    let wide = s.map_or(1.0, |s| {
        1.0 + s.spread as f64 * (0.5 + 0.3 * s.wobble as f64)
    });
    let r1 = super::radius(&b1) as f64;
    let scale = ((hf * 0.12) / (r1 * wide)).min(1.0) as f32;
    let mut b = super::setup(&src, scale, 1.0, ink, false);
    // (the eraser setting as the file has it: the current app doesn't change it here)
    let er = src.get(hokusai::BrushSetting::Eraser).base_value;
    b.get_mut(hokusai::BrushSetting::Eraser).base_value = er;
    let radius = super::radius(&b) as f64;
    let mut p = brush::Painter::new(w, h);
    super::style(&mut p, texture, &mut HashMap::new(), picture);
    p.begin_stroke();
    let steps = (wf / 3.5).round() as usize;
    // keep big brushes inside the picture
    let r = (hf * 0.3).min(radius * 1.5 * wide);
    let amp = (hf / 2.0 - r - 6.0).max(4.0);
    let m = (20f64).min(wf * 0.1) + r;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = m + t * (wf - 2.0 * m);
        let y = hf / 2.0 + (t * std::f64::consts::PI * 2.0).sin() * amp * 0.75;
        // light → firm → light
        let pressure = 0.08 + 0.92 * (t * std::f64::consts::PI).sin();
        p.stroke_to(&b, x as f32, y as f32, pressure as f32, 0.0, 0.0, 0.012);
    }
    p.end_stroke(&b);
    p.flush();
    p.rgba().to_vec()
}
