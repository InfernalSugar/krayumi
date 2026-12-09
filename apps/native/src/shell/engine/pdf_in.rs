//! A PDF brought in (File › Import…, or dropped): its pages listed, one picked and drawn at
//! a resolution, as a new layer (fitted inside the canvas, floating to place) or as a new
//! project of the page's size. Drawn off the window's thread (`krayumi_export::pdf_read`).

use std::path::{Path, PathBuf};

use super::Engine;
use super::files::listing::Pending;
use crate::state::State;

/// The resolutions offered (pixels an inch).
pub const DPIS: [f32; 4] = [72.0, 150.0, 300.0, 600.0];

/// The window's actions.
pub const AS_LAYER: &str = "PDF: as a layer";
pub const AS_PROJECT: &str = "PDF: as a new project";
pub const CANCEL: &str = "PDF: cancel";

/// The page picker.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfUi {
    pub path: PathBuf,
    pub name: String,
    /// each page's size (points)
    pub sizes: Vec<(f32, f32)>,
    /// the page picked (from 0) and the resolution (of [`DPIS`])
    pub page: usize,
    pub dpi: usize,
    /// being drawn
    pub busy: bool,
}

impl PdfUi {
    /// The picked page's size drawn, pixels.
    pub fn pixels(&self) -> (u32, u32) {
        krayumi_export::pdf_read::drawn_size(
            self.sizes[self.page.min(self.sizes.len() - 1)],
            DPIS[self.dpi.min(3)],
        )
    }
}

type Drawn = Result<(String, u32, u32, Vec<u8>, f32, bool), String>;

/// The page being drawn (true: as a project).
#[derive(Default)]
pub struct PdfIn {
    drawing: Option<Pending<Drawn>>,
}

/// A PDF picked: its pages read and the picker shown.
pub fn pick(e: &mut Engine, s: &mut State, path: &Path) {
    let _ = e;
    let name = path
        .file_stem()
        .map_or_else(|| "PDF".to_string(), |n| n.to_string_lossy().into_owned());
    // (a file that breaks the reader is said in words, not a crash)
    let sizes = std::fs::read(path)
        .map_err(|err| err.to_string())
        .and_then(|b| {
            crate::crash::caught(|| krayumi_export::pdf_read::page_sizes(b)).and_then(|r| r)
        });
    match sizes {
        Ok(sizes) => {
            s.pdf = Some(PdfUi {
                path: path.to_path_buf(),
                name,
                sizes,
                page: 0,
                dpi: 2,
                busy: false,
            });
        }
        Err(err) => s.project.note = format!("Couldn’t open {name}: {err}"),
    }
}

/// The window's buttons; a page by number (`PDF: page 3`) and a resolution (`PDF: 150 ppi`).
pub fn apply(e: &mut Engine, s: &mut State, n: &str) -> bool {
    let Some(ui) = s.pdf.as_mut() else {
        return false;
    };
    if let Some(k) = n
        .strip_prefix("PDF: page ")
        .and_then(|k| k.trim().parse::<usize>().ok())
    {
        ui.page = k.clamp(1, ui.sizes.len()) - 1;
        return true;
    }
    if let Some(d) = n
        .strip_prefix("PDF: ")
        .and_then(|d| d.strip_suffix(" ppi"))
        .and_then(|d| d.trim().parse::<f32>().ok())
    {
        if let Some(i) = DPIS.iter().position(|x| *x == d) {
            ui.dpi = i;
        }
        return true;
    }
    match n {
        CANCEL => {
            // (a page being drawn is let go: it isn't placed when it's done)
            s.pdf = None;
            e.pdf_in.drawing = None;
            true
        }
        AS_LAYER | AS_PROJECT if !ui.busy => {
            ui.busy = true;
            let project = n == AS_PROJECT;
            let (path, page, dpi) = (ui.path.clone(), ui.page, DPIS[ui.dpi.min(3)]);
            let name = if ui.sizes.len() > 1 {
                format!("{} p{}", ui.name, page + 1)
            } else {
                ui.name.clone()
            };
            let (cw, ch) = (e.painter.width(), e.painter.height());
            s.project.note = format!("Drawing page {}…", page + 1);
            let size = ui.sizes[page.min(ui.sizes.len() - 1)];
            e.pdf_in.drawing = Some(Pending::start(move || {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let (w, h, rgba) = crate::crash::caught(|| {
                    krayumi_export::pdf_read::render_page(bytes, page, dpi)
                })
                .and_then(|r| r)?;
                if project {
                    // (its print resolution the one it was really drawn at: a page too big
                    // for that is drawn smaller)
                    let dpi = krayumi_export::pdf_read::drawn_dpi(size, dpi);
                    return Ok((name, w, h, rgba, dpi, true));
                }
                // (as a layer: no bigger than the canvas)
                let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("the page drew wrong")?;
                let img = if w > cw || h > ch {
                    image::DynamicImage::ImageRgba8(img)
                        .resize(cw, ch, image::imageops::FilterType::Triangle)
                        .to_rgba8()
                } else {
                    img
                };
                Ok((name, img.width(), img.height(), img.into_raw(), dpi, false))
            }));
            true
        }
        AS_LAYER | AS_PROJECT => true,
        _ => false,
    }
}

/// A page drawn: placed as a layer, or opened as a project ("Save first?" asked as for
/// any open). Whether anything changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(r) = e.pdf_in.drawing.as_ref().and_then(|p| p.take()) else {
        return false;
    };
    e.pdf_in.drawing = None;
    s.pdf = None;
    crate::shell::tour::did(s, "import:pdf");
    match r {
        Ok((name, w, h, rgba, _, false)) => {
            s.project.note.clear();
            super::tools::import_picture(e, s, &name, w, h, rgba);
        }
        Ok((name, w, h, rgba, dpi, true)) => {
            s.project.note.clear();
            e.files.pdf_page = Some((name, w, h, rgba, dpi));
            super::files::first(e, s, super::files::Then::OpenPdfPage);
            // (another question or window open: nothing happened, said so)
            if e.files.pdf_page.is_some()
                && !super::files::waiting_for(e, &super::files::Then::OpenPdfPage)
            {
                e.files.pdf_page = None;
                s.project.note =
                    "Couldn’t open the page as a project: close the window that's open first."
                        .into();
            }
        }
        Err(err) => s.project.note = format!("Couldn’t draw that page: {err}"),
    }
    true
}

/// Soon while a page is being drawn.
pub fn next_tick_at(e: &Engine) -> Option<std::time::Instant> {
    e.pdf_in
        .drawing
        .is_some()
        .then(|| std::time::Instant::now() + std::time::Duration::from_millis(20))
}
