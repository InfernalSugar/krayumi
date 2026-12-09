//! PDF pages read and drawn as pictures (hayro, a PDF renderer in Rust: MIT OR Apache-2.0),
//! for bringing a page into a project as a layer or as a new project.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;

/// The longest side a drawn page may have (pixels).
pub const MOST_SIDE: f32 = 8192.0;

fn open(bytes: Vec<u8>) -> Result<Pdf, String> {
    Pdf::new(bytes).map_err(|e| match e {
        hayro::hayro_syntax::LoadPdfError::Decryption(_) => {
            "it's protected with a password, which isn't supported".to_string()
        }
        _ => "it isn't a PDF that can be read".to_string(),
    })
}

/// Each page's size in points (1/72 inch), as it shows (a turned page's sides swapped).
pub fn page_sizes(bytes: Vec<u8>) -> Result<Vec<(f32, f32)>, String> {
    let pdf = open(bytes)?;
    let sizes: Vec<(f32, f32)> = pdf.pages().iter().map(|p| p.render_dimensions()).collect();
    if sizes.is_empty() {
        return Err("it has no pages".into());
    }
    if sizes.iter().any(|s| !ok_size(*s)) {
        return Err("a page has no size".into());
    }
    Ok(sizes)
}

/// A page size that can be drawn (finite, at least a point each way).
fn ok_size((w, h): (f32, f32)) -> bool {
    w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0
}

/// The resolution a page `(w, h)` points is really drawn at for `dpi` asked (less when its
/// longer side would pass [`MOST_SIDE`]).
pub fn drawn_dpi((w, h): (f32, f32), dpi: f32) -> f32 {
    dpi.min(MOST_SIDE / w.max(h).max(1.0) * 72.0)
}

/// The size page `(w, h)` points is drawn at, `dpi` pixels an inch (its longer side within
/// [`MOST_SIDE`]).
pub fn drawn_size((w, h): (f32, f32), dpi: f32) -> (u32, u32) {
    let scale = (dpi / 72.0).min(MOST_SIDE / w.max(h).max(1.0));
    (
        ((w * scale).round() as u32).max(1),
        ((h * scale).round() as u32).max(1),
    )
}

/// Page `index` (from 0) drawn at `dpi` on white: its size and straight RGBA pixels.
pub fn render_page(bytes: Vec<u8>, index: usize, dpi: f32) -> Result<(u32, u32, Vec<u8>), String> {
    let pdf = open(bytes)?;
    let pages = pdf.pages();
    let page = pages
        .get(index)
        .ok_or_else(|| format!("it has no page {}", index + 1))?;
    let (pw, ph) = page.render_dimensions();
    if !ok_size((pw, ph)) {
        return Err("the page has no size".into());
    }
    let (w, h) = drawn_size((pw, ph), dpi);
    let pix = hayro::render(
        page,
        &hayro::RenderCache::new(),
        &InterpreterSettings::default(),
        &hayro::RenderSettings::default(),
        &hayro::PixmapSettings {
            // (a quarter pixel over: hayro cuts its size down to whole pixels)
            x_scale: (w as f32 + 0.25) / pw.max(1.0),
            y_scale: (h as f32 + 0.25) / ph.max(1.0),
            bg_color: WHITE,
        },
    );
    let (rw, rh) = (pix.width() as u32, pix.height() as u32);
    let rgba = pix.take_rgba8(hayro::vello_cpu::peniko::ImageAlphaType::Alpha);
    Ok((rw, rh, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-page PDF (A6 portrait) with a black square at its top left, written by hand.
    pub(crate) fn tiny_pdf(pages: usize) -> Vec<u8> {
        let mut objs: Vec<String> = Vec::new();
        let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
        objs.push("<< /Type /Catalog /Pages 2 0 R >>".into());
        objs.push(format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        ));
        for i in 0..pages {
            let content = "0 0 0 rg 0 320 100 100 re f";
            objs.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 298 420] /Contents {} 0 R >>",
                4 + i * 2
            ));
            objs.push(format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ));
        }
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        for a in at {
            out.extend(format!("{a:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .bytes(),
        );
        out
    }

    #[test]
    fn a_page_is_listed_and_drawn_at_the_resolution_asked() {
        let pdf = tiny_pdf(3);
        let sizes = page_sizes(pdf.clone()).unwrap();
        assert_eq!(sizes.len(), 3);
        assert_eq!(sizes[0], (298.0, 420.0));
        // 150 ppi: 298 pt = 620.8 px
        let (w, h, px) = render_page(pdf.clone(), 1, 150.0).unwrap();
        assert_eq!((w, h), drawn_size((298.0, 420.0), 150.0));
        assert_eq!(px.len(), (w * h * 4) as usize);
        // the square at the top left is black, the rest white and opaque
        let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..][..4];
        assert_eq!(at(20, 20), [0, 0, 0, 255]);
        assert_eq!(at(w - 20, h - 20), [255, 255, 255, 255]);
        assert!(render_page(pdf.clone(), 3, 72.0).is_err(), "no page 4");
        // the longest side stays within reach
        assert_eq!(drawn_size((5000.0, 100.0), 600.0).0, MOST_SIDE as u32);
        // an A3 at 600 ppi is drawn at about 509 ppi (its long side 8192 px), and says so
        let a3 = (842.0, 1191.0);
        let d = drawn_dpi(a3, 600.0);
        assert!((d - 495.2).abs() < 1.0, "{d}");
        assert_eq!(drawn_dpi((298.0, 420.0), 300.0), 300.0);
        assert!(page_sizes(b"not a pdf".to_vec()).is_err());
    }
}
