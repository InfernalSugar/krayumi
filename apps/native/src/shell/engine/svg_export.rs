//! The picture as one SVG (#403, File › Export as SVG…): every layer that shows, bottom
//! first, each as what it is: a shape layer as its vector shape, a vector layer as its
//! strokes (vector paths, round ends), and any other layer as a picture of its paint
//! (cropped to it, a PNG inside the file). Each keeps its name (`id`), opacity and blend
//! mode (CSS's `mix-blend-mode` where SVG has one). Adjustment layers can't be drawn in
//! SVG and are left out.

use base64::Engine as _;

use super::Engine;
use super::shapes::ShapeSpec;

/// SVG's name for a blend mode (None: drawn as normal).
fn css_blend(b: brush::Blend) -> Option<&'static str> {
    use brush::Blend::*;
    Some(match b {
        Multiply => "multiply",
        Screen => "screen",
        Overlay => "overlay",
        Darken => "darken",
        Lighten => "lighten",
        ColorDodge => "color-dodge",
        ColorBurn => "color-burn",
        HardLight => "hard-light",
        SoftLight => "soft-light",
        Difference => "difference",
        Exclusion => "exclusion",
        Hue => "hue",
        Saturation => "saturation",
        Color => "color",
        Luminosity => "luminosity",
        Add => "plus-lighter",
        _ => return None,
    })
}

/// Text made safe inside an attribute.
fn attr(t: &str) -> String {
    t.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// A number short, as SVG takes it.
fn num(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// A vector layer's strokes as SVG paths: each its colour, opacity and width (its size at
/// the stroke's mean pressure: an even width a stroke).
pub fn strokes_svg(strokes: &[krayumi_together::lines::LineStroke]) -> String {
    use krayumi_together::lines::STRIDE;
    let mut out = String::new();
    for st in strokes {
        let n = st.pts.len() / STRIDE;
        if n == 0 {
            continue;
        }
        let pt = |i: usize| (st.pts[i * STRIDE], st.pts[i * STRIDE + 1]);
        let mut d = format!("M{} {}", num(pt(0).0), num(pt(0).1));
        if n == 1 {
            d.push_str(&format!(" L{} {}", num(pt(0).0), num(pt(0).1)));
        }
        for i in 1..n {
            d.push_str(&format!(" L{} {}", num(pt(i).0), num(pt(i).1)));
        }
        let pressure: f32 = (0..n).map(|i| st.pts[i * STRIDE + 2]).sum::<f32>() / n as f32;
        let width = (st.size as f32 * pressure.clamp(0.2, 1.0)).max(0.5);
        let colour = if st.color.starts_with('#') && st.color.len() == 7 {
            st.color.clone()
        } else {
            "#000000".into()
        };
        let op = if st.opacity < 1.0 {
            format!(
                r#" stroke-opacity="{}""#,
                num(st.opacity.clamp(0.0, 1.0) as f32)
            )
        } else {
            String::new()
        };
        out.push_str(&format!(
            r#"<path d="{d}" stroke="{colour}" stroke-width="{}"{op}/>"#,
            num(width)
        ));
    }
    out
}

/// A layer's paint as an `<image>` (cropped to its paint; none when it's empty).
fn picture(e: &Engine, id: u32) -> Option<String> {
    let [x0, y0, x1, y1] = e.painter.layer_bounds(id)?;
    let (w, h) = (e.painter.width() as i32, e.painter.height() as i32);
    let (x0, y0) = ((x0.floor() as i32).max(0), (y0.floor() as i32).max(0));
    let (x1, y1) = ((x1.ceil() as i32).min(w), (y1.ceil() as i32).min(h));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let rgba = e.painter.layer_rgba_box(id, x0, y0, x1, y1);
    let (bw, bh) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut png = Vec::new();
    {
        use image::ImageEncoder;
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&rgba, bw, bh, image::ExtendedColorType::Rgba8)
            .ok()?;
    }
    Some(format!(
        r#"<image x="{x0}" y="{y0}" width="{bw}" height="{bh}" href="data:image/png;base64,{}"/>"#,
        base64::engine::general_purpose::STANDARD.encode(&png)
    ))
}

/// The picture as one SVG the canvas's size.
pub fn svg(e: &mut Engine) -> String {
    let (w, h) = (e.painter.width(), e.painter.height());
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    );
    out.push('\n');
    let layers: Vec<(u32, brush::LayerProps)> = e
        .painter
        .layers()
        .iter()
        .map(|l| (l.id, l.props.clone()))
        .collect();
    for (id, p) in layers {
        if !p.visible || p.adjust.is_some() || p.opacity <= 0.0 {
            continue;
        }
        let body = if let Some(sh) = ShapeSpec::parse(&p.shape) {
            Some(sh.svg())
        } else if p.lines {
            let strokes = super::tools::lines_tool::strokes_of(e, id);
            if strokes.is_empty() {
                picture(e, id)
            } else {
                Some(format!(
                    r#"<g fill="none" stroke-linecap="round" stroke-linejoin="round">{}</g>"#,
                    strokes_svg(&strokes)
                ))
            }
        } else {
            picture(e, id)
        };
        let Some(body) = body else {
            continue;
        };
        let mut a = format!(
            r#" id="{}""#,
            attr(&format!("layer-{id} {}", p.name)).replace(' ', "_")
        );
        if p.opacity < 1.0 {
            a.push_str(&format!(r#" opacity="{}""#, num(p.opacity)));
        }
        if let Some(b) = css_blend(p.blend) {
            a.push_str(&format!(r#" style="mix-blend-mode:{b}""#));
        }
        out.push_str(&format!("  <g{a}>{body}</g>\n"));
    }
    out.push_str("</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::State;

    #[test]
    fn the_picture_goes_out_with_its_layers_as_they_are() {
        let mut s = State::demo();
        let mut e = Engine::new(64, 48);
        e.tick(&mut s, std::time::Instant::now());
        // a painted layer, faded and multiplied; a shape layer; a hidden one
        let block = |x0: usize, y0: usize, bw: usize, bh: usize, c: [u8; 4]| {
            let mut px = vec![0u8; 64 * 48 * 4];
            for y in y0..y0 + bh {
                for x in x0..x0 + bw {
                    px[(y * 64 + x) * 4..][..4].copy_from_slice(&c);
                }
            }
            px
        };
        let paint = e
            .painter
            .add_image_layer("Paint", &block(10, 10, 20, 12, [255, 0, 0, 255]));
        let mut p = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == paint)
            .unwrap()
            .props
            .clone();
        p.opacity = 0.5;
        p.blend = brush::Blend::Multiply;
        e.painter.set_layer_props(paint, p, true);
        let sh = ShapeSpec {
            kind: 1,
            a: (5.0, 5.0),
            b: (30.0, 20.0),
            ..ShapeSpec::default()
        };
        super::super::shapes::add_spec(&mut e, &mut s, &sh, "Oval");
        let hidden = e
            .painter
            .add_image_layer("Hidden", &block(0, 0, 8, 8, [0, 0, 255, 255]));
        let mut p = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == hidden)
            .unwrap()
            .props
            .clone();
        p.visible = false;
        e.painter.set_layer_props(hidden, p, true);
        let out = svg(&mut e);
        assert!(out.starts_with("<svg") && out.trim_end().ends_with("</svg>"));
        assert!(out.contains(r#"width="64" height="48""#));
        // the painted layer: a picture of its paint only (20 × 12 at 10, 10), faded, multiplied
        assert!(
            out.contains(
                r#"<image x="10" y="10" width="20" height="12" href="data:image/png;base64,"#
            ),
            "{out}"
        );
        assert!(out.contains(r#"opacity="0.5""#) && out.contains("mix-blend-mode:multiply"));
        // the shape: a vector ellipse
        assert!(out.contains("<ellipse"), "{out}");
        // the hidden layer isn't there
        assert!(!out.contains("Hidden"));
        // bottom first: the painted layer before the shape added after it
        assert!(out.find("Paint").unwrap() < out.find("Oval").unwrap());
    }

    #[test]
    fn line_strokes_go_out_as_paths() {
        use krayumi_together::lines::LineStroke;
        let mut st: LineStroke = super::super::lines::new_stroke(
            "a".into(),
            "pencil",
            [0x11, 0x22, 0x33],
            8.0,
            0.5,
            1.0,
            1,
        );
        st.pts = vec![0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 10.0, 5.0, 0.5, 0.0, 0.0, 0.01];
        st.size = 8.0;
        st.opacity = 0.5;
        let svg = strokes_svg(&[st]);
        assert_eq!(
            svg,
            r##"<path d="M0 0 L10 5" stroke="#112233" stroke-width="6" stroke-opacity="0.5"/>"##
        );
    }
}
