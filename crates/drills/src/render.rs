//! A target's SVG drawn into pixels (straight RGBA8), with its text in the system's
//! sans-serif, as the browser draws it on the website.

use resvg::{tiny_skia, usvg};

fn options() -> &'static usvg::Options<'static> {
    static OPTS: std::sync::OnceLock<usvg::Options<'static>> = std::sync::OnceLock::new();
    OPTS.get_or_init(|| {
        let mut o = usvg::Options::default();
        o.fontdb_mut().load_system_fonts();
        o
    })
}

/// `svg` drawn `w` × `h` (its viewBox stretched to fit), straight RGBA8. None if it
/// doesn't parse.
pub fn rasterize(svg: &str, w: u32, h: u32) -> Option<Vec<u8>> {
    let tree = usvg::Tree::from_str(&tidy(svg), options()).ok()?;
    let mut pix = tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
    let size = tree.size();
    let t = tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    resvg::render(&tree, t, &mut pix.as_mut());
    // premultiplied → straight
    let mut out = pix.take();
    for p in out.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some(out)
}

/// The SVG with any attribute repeated in a tag left out after its first (a browser keeps
/// the first and carries on; an XML parser refuses the file). A few targets repeat
/// `stroke-linecap` where a line's own attributes already have it.
pub fn tidy(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=gt];
        rest = &rest[gt + 1..];
        if tag.starts_with("</") || tag.starts_with("<!") || tag.starts_with("<?") {
            out.push_str(tag);
            continue;
        }
        // name="value" pairs, in order; text between them kept
        let mut seen: Vec<&str> = Vec::new();
        let mut t = tag;
        while let Some(eq) = t.find("=\"") {
            let start = t[..eq]
                .rfind(|c: char| c.is_whitespace())
                .map_or(0, |i| i + 1);
            let name = &t[start..eq];
            let Some(end) = t[eq + 2..].find('"') else {
                break;
            };
            let after = eq + 2 + end + 1;
            if seen.contains(&name) {
                // (its leading space goes too)
                let cut = out_len_trim(&t[..start]);
                out.push_str(&t[..cut]);
            } else {
                seen.push(name);
                out.push_str(&t[..after]);
            }
            t = &t[after..];
        }
        out.push_str(t);
    }
    out.push_str(rest);
    out
}

fn out_len_trim(s: &str) -> usize {
    s.trim_end().len()
}

/// `svg` drawn on white and read as grey, as the website reads its answer.
pub fn gray(svg: &str, w: u32, h: u32) -> Option<Vec<u8>> {
    let rgba = rasterize(svg, w, h)?;
    // (on white: an answer's background is white already)
    let on_white: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as f64 / 255.0;
            let c = |v: u8| (v as f64 * a + 255.0 * (1.0 - a)).round() as u8;
            [c(p[0]), c(p[1]), c(p[2]), 255]
        })
        .collect();
    Some(crate::score::to_gray(&on_white))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_attribute_is_left_out() {
        assert_eq!(
            tidy(r#"<svg a="1"><line b="2" c="3" b="4"/>x</svg>"#),
            r#"<svg a="1"><line b="2" c="3"/>x</svg>"#
        );
    }

    #[test]
    fn every_target_draws() {
        for d in crate::drills() {
            let t = crate::target(&d.id, 3, 400.0, 300.0).unwrap();
            let p = rasterize(&t.prompt, 400, 300).expect(&d.id);
            assert_eq!(p.len(), 400 * 300 * 4);
            let g = gray(&t.answer, 400, 300).unwrap();
            assert!(g.iter().any(|&v| v < 200), "{}: the answer has ink", d.id);
            if let Some(gd) = &t.guide {
                assert!(rasterize(gd, 400, 300).is_some(), "{}", d.id);
            }
        }
    }
}
#[test]
#[ignore]
fn sheet() {
    let dir = std::env::var("PP_SAVE").unwrap();
    for d in crate::drills() {
        let t = crate::target(&d.id, 5, 400.0, 300.0).unwrap();
        let p = rasterize(&t.prompt, 400, 300).unwrap();
        std::fs::write(format!("{dir}/{}.rgba", d.id), p).unwrap();
    }
}
#[test]
#[ignore]
fn lesson_sheet() {
    let dir = std::env::var("PP_SAVE").unwrap();
    let mut n = 0;
    for l in crate::lessons::lessons() {
        for s in &l.steps {
            for b in &s.blocks {
                if let crate::lessons::Block::Diagram { svg, .. } = b {
                    let p = rasterize(svg, 480, 300).unwrap_or_else(|| panic!("{}", l.id));
                    std::fs::write(format!("{dir}/{n:03}-{}.rgba", l.id), p).unwrap();
                    n += 1;
                }
            }
        }
    }
}
