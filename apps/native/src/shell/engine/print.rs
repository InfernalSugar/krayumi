//! Print (S19-T16, #645): File › Print… lays the drawing out on paper and hands it to the
//! system's print dialog (the desktop portal's on Linux, Windows' own on Windows; elsewhere
//! the PDF opens in the system's viewer to print from there).
//!
//! - **Paper:** A4, Letter, A3, A5 or Legal, portrait or landscape.
//! - **Scale:** fitted to the page, or 100 % at the project's print resolution (Project
//!   settings: its DPI), centred; a drawing bigger than the page at 100 % is cut to it (the
//!   card says so).
//! - **What:** the frame shown, the selection's box, or every frame of the cut as a contact
//!   sheet (numbered).
//! - **Colours:** as they are, or soft-proofed through a press's CMYK (as the print will
//!   look).
//! - **Crop marks:** short lines at the picture's corners, outside it.
//!
//! The pages are made at 300 pixels an inch, kept as pictures (Windows prints them) and as
//! one PDF (the portal prints that, and Save as PDF… writes it).

use std::path::Path;
use std::sync::Arc;

use super::Engine;
use crate::state::State;

/// The File menu's item (Ctrl+P).
pub const OPEN: &str = "Print…";
/// "Print: paper <i>|landscape on|off|fit on|off|what <i>|proof <i>|marks on|off|go|pdf <path>|close".
pub const PREFIX: &str = "Print: ";
pub const CLOSE: &str = "Print: close";
pub const GO: &str = "Print: go";
pub const PDF: &str = "Print: pdf ";

/// The papers: name, width and height in millimetres (portrait).
pub const PAPERS: [(&str, f64, f64); 5] = [
    ("A4", 210.0, 297.0),
    ("Letter", 215.9, 279.4),
    ("A3", 297.0, 420.0),
    ("A5", 148.0, 210.0),
    ("Legal", 215.9, 355.6),
];

/// What's printed.
pub const WHAT: [&str; 3] = ["This frame", "The selection", "Every frame"];
pub const FRAME: usize = 0;
pub const SELECTION: usize = 1;
pub const SHEET: usize = 2;

/// The pages' resolution, pixels an inch.
pub const PAGE_DPI: f64 = 300.0;
/// The margin round the page a printer can't reach (inches).
const MARGIN: f64 = 0.4;
/// The crop marks: their length and the gap between them and the picture (inches).
const MARK: f64 = 0.2;
const MARK_GAP: f64 = 0.06;
/// The contact sheet's room under each frame for its number (inches).
const LABEL: f64 = 0.28;
/// The preview's width (px).
pub const PREVIEW_W: u32 = 220;

/// How the print is set up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Job {
    /// [`PAPERS`]' index
    pub paper: usize,
    pub landscape: bool,
    /// fitted to the page (else 100 % at the project's DPI)
    pub fit: bool,
    /// [`WHAT`]'s index
    pub what: usize,
    /// soft-proofed through a press: 0 none, else `Press::ALL[proof - 1]`
    pub proof: usize,
    pub marks: bool,
}

impl Default for Job {
    fn default() -> Self {
        Job {
            paper: 0,
            landscape: false,
            fit: true,
            what: FRAME,
            proof: 0,
            marks: false,
        }
    }
}

impl Job {
    /// The page's size in pixels at [`PAGE_DPI`].
    pub fn page_px(&self) -> (u32, u32) {
        let (_, w, h) = PAPERS[self.paper.min(PAPERS.len() - 1)];
        let px = |mm: f64| (mm / 25.4 * PAGE_DPI).round() as u32;
        if self.landscape {
            (px(h), px(w))
        } else {
            (px(w), px(h))
        }
    }

    /// The page's size in points (a PDF's).
    pub fn points(&self) -> (f64, f64) {
        let (_, w, h) = PAPERS[self.paper.min(PAPERS.len() - 1)];
        let pt = |mm: f64| mm / 25.4 * 72.0;
        if self.landscape {
            (pt(h), pt(w))
        } else {
            (pt(w), pt(h))
        }
    }
}

/// The Print card (in [`State::print`]).
#[derive(Debug, Clone, Default)]
pub struct PrintUi {
    pub job: Job,
    /// the first page, small
    pub preview: Arc<Vec<u8>>,
    pub preview_size: (u32, u32),
    pub pages: usize,
    /// at 100 %, the drawing is bigger than the page: cut to it
    pub cut: bool,
    /// there's a selection to print
    pub has_selection: bool,
    /// the project's print resolution (shown)
    pub dpi: f64,
    pub note: String,
    /// print jobs sent and PDFs written (for practice)
    pub printed: u32,
}

/// Where a picture `pic` (px) goes on a page `page` (px), as (x, y, w, h) in page pixels:
/// fitted inside the margins, or at 100 % (`dpi` pixels an inch on paper) centred; and
/// whether it's bigger than the room (cut to it).
pub fn place(page: (u32, u32), pic: (u32, u32), fit: bool, dpi: f64) -> ([f64; 4], bool) {
    let m = MARGIN * PAGE_DPI;
    let (aw, ah) = (page.0 as f64 - 2.0 * m, page.1 as f64 - 2.0 * m);
    let (pw, ph) = (pic.0.max(1) as f64, pic.1.max(1) as f64);
    let k = if fit {
        (aw / pw).min(ah / ph)
    } else {
        PAGE_DPI / dpi.max(1.0)
    };
    let (w, h) = (pw * k, ph * k);
    let cut = w > aw + 0.5 || h > ah + 0.5;
    (
        [(page.0 as f64 - w) / 2.0, (page.1 as f64 - h) / 2.0, w, h],
        cut,
    )
}

/// `pic` (RGBA, `size`) drawn on `page` (RGBA, `pw` wide) in `at` (page px), only inside
/// `clip` (x0, y0, x1, y1).
fn blit(page: &mut [u8], pw: u32, pic: &[u8], size: (u32, u32), at: [f64; 4], clip: [f64; 4]) {
    let (w, h) = (
        (at[2].round() as u32).clamp(1, 20_000),
        (at[3].round() as u32).clamp(1, 20_000),
    );
    let Some(img) = image::RgbaImage::from_raw(size.0, size.1, pic.to_vec()) else {
        return;
    };
    let scaled = if (w, h) == size {
        img
    } else {
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle)
    };
    let ph = page.len() as u32 / 4 / pw.max(1);
    let (x0, y0) = (at[0].round() as i64, at[1].round() as i64);
    for y in 0..h as i64 {
        let py = y0 + y;
        if py < clip[1].max(0.0) as i64 || py >= (clip[3] as i64).min(ph as i64) {
            continue;
        }
        for x in 0..w as i64 {
            let px = x0 + x;
            if px < clip[0].max(0.0) as i64 || px >= (clip[2] as i64).min(pw as i64) {
                continue;
            }
            let s = scaled.get_pixel(x as u32, y as u32).0;
            let o = ((py as u32 * pw + px as u32) * 4) as usize;
            let a = s[3] as u32;
            for k in 0..3 {
                page[o + k] = ((s[k] as u32 * a + page[o + k] as u32 * (255 - a)) / 255) as u8;
            }
            page[o + 3] = 255;
        }
    }
}

/// A black rectangle on `page` (x, y, w, h in page px).
fn rect(page: &mut [u8], pw: u32, r: [f64; 4]) {
    let ph = page.len() as u32 / 4 / pw.max(1);
    let x0 = r[0].round().max(0.0) as u32;
    let y0 = r[1].round().max(0.0) as u32;
    let x1 = ((r[0] + r[2]).round().max(0.0) as u32).min(pw);
    let y1 = ((r[1] + r[3]).round().max(0.0) as u32).min(ph);
    for y in y0..y1 {
        for x in x0..x1 {
            let o = ((y * pw + x) * 4) as usize;
            page[o..o + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
}

/// Crop marks round `r` (page px): two short lines at each corner, outside it.
pub fn crop_marks(page: &mut [u8], pw: u32, r: [f64; 4]) {
    let (len, gap, t) = (MARK * PAGE_DPI, MARK_GAP * PAGE_DPI, 2.0);
    let (x0, y0, x1, y1) = (r[0], r[1], r[0] + r[2], r[1] + r[3]);
    for (cx, cy, sx, sy) in [
        (x0, y0, -1.0, -1.0),
        (x1, y0, 1.0, -1.0),
        (x0, y1, -1.0, 1.0),
        (x1, y1, 1.0, 1.0),
    ] {
        // (across: level with the edge, out to the side; down: in line with it)
        let hx = if sx < 0.0 { cx - gap - len } else { cx + gap };
        rect(page, pw, [hx, cy - t / 2.0, len, t]);
        let vy = if sy < 0.0 { cy - gap - len } else { cy + gap };
        rect(page, pw, [cx - t / 2.0, vy, t, len]);
    }
}

/// The picture's part inside `sel` (x0, y0, x1, y1 in its pixels): (its size, its pixels).
pub fn crop(px: &[u8], (w, h): (u32, u32), sel: [f32; 4]) -> ((u32, u32), Vec<u8>) {
    let x0 = (sel[0].min(sel[2]).floor().max(0.0) as u32).min(w.saturating_sub(1));
    let y0 = (sel[1].min(sel[3]).floor().max(0.0) as u32).min(h.saturating_sub(1));
    let x1 = (sel[0].max(sel[2]).ceil().max(0.0) as u32).clamp(x0 + 1, w.max(x0 + 1));
    let y1 = (sel[1].max(sel[3]).ceil().max(0.0) as u32).clamp(y0 + 1, h.max(y0 + 1));
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in y0..y1 {
        let from = ((y * w + x0) * 4) as usize;
        out.extend_from_slice(&px[from..from + (cw * 4) as usize]);
    }
    ((cw, ch), out)
}

/// The contact sheet's grid on a page: columns and rows.
pub fn grid(job: &Job) -> (u32, u32) {
    if job.landscape { (4, 3) } else { (3, 4) }
}

/// The contact sheet's cells on a page `page` (px): each (x, y, w, h) for the picture, the
/// number's room under it.
pub fn cells(job: &Job, page: (u32, u32)) -> Vec<[f64; 4]> {
    let (cols, rows) = grid(job);
    let m = MARGIN * PAGE_DPI;
    let gap = 0.15 * PAGE_DPI;
    let cw = (page.0 as f64 - 2.0 * m - gap * (cols - 1) as f64) / cols as f64;
    let ch = (page.1 as f64 - 2.0 * m - gap * (rows - 1) as f64) / rows as f64;
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            out.push([
                m + c as f64 * (cw + gap),
                m + r as f64 * (ch + gap),
                cw,
                (ch - LABEL * PAGE_DPI).max(1.0),
            ]);
        }
    }
    out
}

/// A page's numbers under the cells (an SVG `w` × `h`, white paper).
fn labels_svg(w: u32, h: u32, cells: &[[f64; 4]], first: usize, n: usize, head: &str) -> String {
    let size = 0.14 * PAGE_DPI;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>"
    );
    let esc = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    svg.push_str(&format!(
        "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{size:.1}\" fill=\"#8c8b92\" font-family=\"sans-serif\">{}</text>",
        MARGIN * PAGE_DPI,
        MARGIN * PAGE_DPI * 0.7,
        esc(head)
    ));
    for (i, c) in cells.iter().enumerate().take(n) {
        svg.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{size:.1}\" fill=\"#16161a\" font-family=\"sans-serif\" text-anchor=\"middle\">{}</text>",
            c[0] + c[2] / 2.0,
            c[1] + c[3] + size * 1.25,
            first + i + 1
        ));
    }
    svg.push_str("</svg>");
    svg
}

/// The pages, each RGBA at [`PAGE_DPI`] (`page` px), for `job`: `pics` are the pictures
/// (one, or every frame for the contact sheet) and their sizes; `dpi` the project's.
/// Returns the pages and whether the picture was cut to the page.
pub fn pages(
    job: &Job,
    pics: &[((u32, u32), Vec<u8>)],
    dpi: f64,
    head: &str,
) -> (Vec<Vec<u8>>, bool) {
    let (pw, ph) = job.page_px();
    let blank = || vec![255u8; (pw * ph * 4) as usize];
    let mut out = Vec::new();
    let mut cut = false;
    if job.what == SHEET {
        let cells = cells(job, (pw, ph));
        let per = cells.len().max(1);
        for (p, chunk) in pics.chunks(per).enumerate() {
            let svg = labels_svg(pw, ph, &cells, p * per, chunk.len(), head);
            let mut page = drills::render::rasterize(&svg, pw, ph).unwrap_or_else(blank);
            for (c, (size, px)) in cells.iter().zip(chunk) {
                // (the frame fills its cell, centred)
                let k = (c[2] / size.0.max(1) as f64).min(c[3] / size.1.max(1) as f64);
                let (w, h) = (size.0 as f64 * k, size.1 as f64 * k);
                let r = [c[0] + (c[2] - w) / 2.0, c[1] + (c[3] - h) / 2.0, w, h];
                blit(
                    &mut page,
                    pw,
                    px,
                    *size,
                    r,
                    [0.0, 0.0, pw as f64, ph as f64],
                );
                // (a hairline round each frame)
                let t = 1.0;
                for side in [
                    [r[0], r[1], r[2], t],
                    [r[0], r[1] + r[3] - t, r[2], t],
                    [r[0], r[1], t, r[3]],
                    [r[0] + r[2] - t, r[1], t, r[3]],
                ] {
                    rect(&mut page, pw, side);
                }
                if job.marks {
                    crop_marks(&mut page, pw, r);
                }
            }
            out.push(page);
        }
        if out.is_empty() {
            out.push(blank());
        }
        return (out, false);
    }
    let Some((size, px)) = pics.first() else {
        return (vec![blank()], false);
    };
    let mut page = blank();
    let (at, c) = place((pw, ph), *size, job.fit, dpi);
    cut |= c;
    let m = MARGIN * PAGE_DPI;
    let clip = [m, m, pw as f64 - m, ph as f64 - m];
    blit(&mut page, pw, px, *size, at, clip);
    if job.marks {
        // (round what's printed: the picture, or the room it was cut to)
        let shown = [
            at[0].max(clip[0]),
            at[1].max(clip[1]),
            (at[0] + at[2]).min(clip[2]) - at[0].max(clip[0]),
            (at[1] + at[3]).min(clip[3]) - at[1].max(clip[1]),
        ];
        crop_marks(&mut page, pw, shown);
    }
    out.push(page);
    (out, cut)
}

/// The pages soft-proofed through press `proof` (1-based; 0: as they are).
pub fn proofed(pages: Vec<Vec<u8>>, proof: usize) -> Vec<Vec<u8>> {
    if proof == 0 {
        return pages;
    }
    let press = colour::print::Press::ALL[(proof - 1).min(colour::print::Press::ALL.len() - 1)];
    let p = colour::print::Print::press(
        press,
        colour::Space::Srgb,
        colour::print::Intent::Perceptual,
    );
    pages.into_iter().map(|pg| p.proof(&pg)).collect()
}

/// The pages as one PDF, each the paper's size.
pub fn pdf(job: &Job, pages: &[Vec<u8>], title: &str) -> Vec<u8> {
    let (pw, ph) = job.page_px();
    let mut doc = krayumi_export::PdfPages::new(pw, ph, colour::Space::Srgb).on_paper(job.points());
    for p in pages {
        doc.add(p);
    }
    doc.finish(&[
        ("Title".to_string(), title.to_string()),
        ("Creator".to_string(), "Krayumi".to_string()),
    ])
}

/// The pictures `job` prints, from the open project: the frame shown (or its selection's
/// box), or every frame of the cut (the camera's view of each).
fn pictures(e: &mut Engine, s: &State, job: &Job) -> Vec<((u32, u32), Vec<u8>)> {
    if job.what == SHEET {
        let (si, ci) = (s.cuts.scene, s.cuts.cut);
        let n = s.frames.max(1);
        // (each frame as big as a cell needs at 300 per inch, at most)
        let cells = cells(job, job.page_px());
        let c = cells.first().copied().unwrap_or([0.0, 0.0, 600.0, 400.0]);
        let size = ((c[2].round() as u32).max(16), (c[3].round() as u32).max(16));
        return (0..n)
            .map(|f| {
                let px = super::board::picture_frame(e, s, (si, ci, f), size, false, true);
                (size, px)
            })
            .collect();
    }
    let (w, h, px) = super::webtoon::picture(e, s);
    if job.what == SELECTION
        && let Some(sel) = s.tooling.selection
    {
        return vec![crop(&px, (w, h), sel)];
    }
    vec![((w, h), px)]
}

/// The pages for the open project (proofed as asked), and whether the drawing was cut to
/// the page.
pub fn make(e: &mut Engine, s: &State, job: &Job) -> (Vec<Vec<u8>>, bool) {
    let pics = pictures(e, s, job);
    let head = format!("{} — {}", s.project.name, s.cut_name);
    let (pages, cut) = pages(job, &pics, s.dpi(), head.trim_matches([' ', '—']));
    (proofed(pages, job.proof), cut)
}

/// The preview and the page count made again (opened, or a setting changed).
fn remake(e: &mut Engine, s: &mut State) {
    let Some(job) = s.print.as_ref().map(|u| u.job) else {
        return;
    };
    let has_selection = s.tooling.selection.is_some();
    let job = Job {
        what: if job.what == SELECTION && !has_selection {
            FRAME
        } else {
            job.what
        },
        ..job
    };
    let (pages, cut) = make(e, s, &job);
    let (pw, ph) = job.page_px();
    let small_w = PREVIEW_W;
    let small_h = ((ph as f64 * small_w as f64 / pw.max(1) as f64).round() as u32).max(1);
    let small = pages
        .first()
        .and_then(|p| image::RgbaImage::from_raw(pw, ph, p.clone()))
        .map(|img| {
            image::imageops::resize(
                &img,
                small_w,
                small_h,
                image::imageops::FilterType::Triangle,
            )
            .into_raw()
        })
        .unwrap_or_default();
    let dpi = s.dpi();
    if let Some(u) = s.print.as_mut() {
        u.job = job;
        u.preview = Arc::new(small);
        u.preview_size = (small_w, small_h);
        u.pages = pages.len();
        u.cut = cut;
        u.has_selection = has_selection;
        u.dpi = dpi;
    }
}

/// A file name for the project ("drawing" if it has none).
fn stem(s: &State) -> String {
    let n = s.project.name.trim();
    let n = if n.is_empty() { "drawing" } else { n };
    n.chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect()
}

/// The card's actions. Whether it was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        let was = s.print.take().unwrap_or_default();
        s.print = Some(PrintUi {
            note: String::new(),
            ..was
        });
        remake(e, s);
        return true;
    }
    let Some(op) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.print.is_none() {
        return true;
    }
    if op == "close" {
        s.print = None;
        return true;
    }
    let job = s.print.as_ref().map(|u| u.job).unwrap_or_default();
    if op == "go" || op.starts_with("pdf ") {
        let (pages, _) = make(e, s, &job);
        let title = stem(s);
        let bytes = pdf(&job, &pages, &title);
        let note = if let Some(path) = op.strip_prefix("pdf ") {
            match std::fs::write(path, &bytes) {
                Ok(()) => format!("Saved {} page(s) as {path}.", pages.len()),
                Err(why) => format!("Couldn't save the PDF: {why}"),
            }
        } else {
            let file = crate::paths::scratch_dir().join(format!("{title}-print.pdf"));
            match std::fs::write(&file, &bytes) {
                Ok(()) => {
                    let (pw, ph) = job.page_px();
                    crate::shell::printing::send(
                        &title,
                        &file,
                        Arc::new(pages),
                        (pw, ph),
                        job.points(),
                        job.landscape,
                    );
                    "Sent to the print dialog.".to_string()
                }
                Err(why) => format!("Couldn't make the pages: {why}"),
            }
        };
        if let Some(u) = s.print.as_mut() {
            u.printed += 1;
            u.note = note;
        }
        return true;
    }
    let (k, v) = op.split_once(' ').unwrap_or((op, ""));
    if let Some(u) = s.print.as_mut() {
        let n = v.trim().parse::<usize>().ok();
        match k {
            "paper" => u.job.paper = n.unwrap_or(0).min(PAPERS.len() - 1),
            "landscape" => u.job.landscape = v == "on",
            "fit" => u.job.fit = v == "on",
            "what" => u.job.what = n.unwrap_or(0).min(WHAT.len() - 1),
            "proof" => u.job.proof = n.unwrap_or(0).min(colour::print::Press::ALL.len()),
            "marks" => u.job.marks = v == "on",
            _ => {}
        }
        u.note.clear();
    }
    remake(e, s);
    true
}

/// Is `path` a file name a PDF can be saved as?
pub fn pdf_name(path: &Path) -> std::path::PathBuf {
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("pdf"))
    {
        path.to_path_buf()
    } else {
        path.with_extension("pdf")
    }
}

/// Help's preview: a page with a drawing on it at its size, its crop marks, the paper's
/// edge (an SVG `w` × `h`).
pub fn sample_svg(w: u32, h: u32) -> String {
    let (w, h) = (w as f64, h as f64);
    let ph = h * 0.86;
    let pw = ph / 1.414;
    let (x, y) = ((w - pw) / 2.0, (h - ph) / 2.0);
    let (ix, iy, iw, ih) = (x + pw * 0.16, y + ph * 0.2, pw * 0.68, ph * 0.5);
    let (g, l) = (pw * 0.02, pw * 0.07);
    let mut marks = String::new();
    for (cx, cy, sx, sy) in [
        (ix, iy, -1.0, -1.0),
        (ix + iw, iy, 1.0, -1.0),
        (ix, iy + ih, -1.0, 1.0),
        (ix + iw, iy + ih, 1.0, 1.0),
    ] {
        marks.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{cy:.1}\" x2=\"{:.1}\" y2=\"{cy:.1}\"/><line x1=\"{cx:.1}\" y1=\"{:.1}\" x2=\"{cx:.1}\" y2=\"{:.1}\"/>",
            cx + sx * g,
            cx + sx * (g + l),
            cy + sy * g,
            cy + sy * (g + l)
        ));
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\
<rect width=\"{w}\" height=\"{h}\" fill=\"#e9e7f0\"/>\
<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{pw:.1}\" height=\"{ph:.1}\" fill=\"#ffffff\" stroke=\"#c9c6d4\"/>\
<rect x=\"{ix:.1}\" y=\"{iy:.1}\" width=\"{iw:.1}\" height=\"{ih:.1}\" fill=\"#fdf3e7\"/>\
<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.1}\" fill=\"#e8492f\"/>\
<path d=\"M{:.1} {:.1} Q{:.1} {:.1} {:.1} {:.1}\" stroke=\"#16161a\" stroke-width=\"3\" fill=\"none\"/>\
<g stroke=\"#16161a\" stroke-width=\"1.5\">{marks}</g>\
<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{:.1}\" fill=\"#8c8b92\" text-anchor=\"middle\" font-family=\"sans-serif\">A4 · 100 %</text>\
</svg>",
        ix + iw * 0.4,
        iy + ih * 0.45,
        ih * 0.18,
        ix + iw * 0.15,
        iy + ih * 0.8,
        ix + iw * 0.5,
        iy + ih * 0.55,
        ix + iw * 0.85,
        iy + ih * 0.8,
        x + pw / 2.0,
        y + ph * 0.86,
        ph * 0.04
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_at_300_dpi() {
        let j = Job::default();
        assert_eq!(j.page_px(), (2480, 3508));
        let l = Job {
            landscape: true,
            ..j
        };
        assert_eq!(l.page_px(), (3508, 2480));
        let (w, h) = j.points();
        assert!((w - 595.28).abs() < 0.1 && (h - 841.89).abs() < 0.1);
    }

    #[test]
    fn at_100_percent_a_300_dpi_drawing_keeps_its_size() {
        // (a 1200 × 900 drawing at 300 dpi: 4 × 3 inches on paper)
        let (at, cut) = place((2480, 3508), (1200, 900), false, 300.0);
        assert!(!cut);
        assert!((at[2] - 1200.0).abs() < 0.01 && (at[3] - 900.0).abs() < 0.01);
        // centred
        assert!((at[0] - (2480.0 - 1200.0) / 2.0).abs() < 0.01);
        // (at 150 dpi it prints twice as big)
        let (at, _) = place((2480, 3508), (1200, 900), false, 150.0);
        assert!((at[2] - 2400.0).abs() < 0.01);
        // (at 72 dpi it doesn't fit: cut)
        let (_, cut) = place((2480, 3508), (1200, 900), false, 72.0);
        assert!(cut);
    }

    #[test]
    fn fitted_fills_the_room_inside_the_margins() {
        let (at, cut) = place((2480, 3508), (100, 100), true, 300.0);
        assert!(!cut);
        let room = 2480.0 - 2.0 * MARGIN * PAGE_DPI;
        assert!((at[2] - room).abs() < 0.01 && (at[3] - room).abs() < 0.01);
    }

    #[test]
    fn a_page_has_the_picture_and_its_crop_marks() {
        let job = Job {
            fit: false,
            marks: true,
            ..Job::default()
        };
        let red: Vec<u8> = [232u8, 73, 47, 255].repeat(300 * 300);
        let (pages, cut) = pages(&job, &[((300, 300), red)], 300.0, "t");
        assert_eq!(pages.len(), 1);
        assert!(!cut);
        let (pw, ph) = job.page_px();
        let at = |x: u32, y: u32| {
            let o = ((y * pw + x) * 4) as usize;
            [pages[0][o], pages[0][o + 1], pages[0][o + 2]]
        };
        // the middle is the drawing; the corner is paper
        assert_eq!(at(pw / 2, ph / 2), [232, 73, 47]);
        assert_eq!(at(5, 5), [255, 255, 255]);
        // a crop mark left of the top left corner, level with its edge
        let (x0, y0) = ((pw - 300) / 2, (ph - 300) / 2);
        let gap = (MARK_GAP * PAGE_DPI) as u32;
        assert_eq!(at(x0 - gap - 10, y0), [0, 0, 0]);
        // and none inside the gap
        assert_eq!(at(x0 - gap / 2, y0 - gap / 2), [255, 255, 255]);
    }

    #[test]
    fn the_selection_is_its_box() {
        let px: Vec<u8> = (0..(10 * 10)).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        let ((w, h), out) = crop(&px, (10, 10), [2.0, 3.0, 5.0, 7.0]);
        assert_eq!((w, h), (3, 4));
        assert_eq!(out[0], 32); // (2, 3)
        assert_eq!(out.len(), 3 * 4 * 4);
    }

    #[test]
    fn a_contact_sheet_numbers_every_frame_over_pages() {
        let job = Job {
            what: SHEET,
            ..Job::default()
        };
        let per = cells(&job, job.page_px()).len();
        assert_eq!(per, 12);
        let pic = || ((40, 30), [20u8, 20, 20, 255].repeat(40 * 30));
        let pics: Vec<_> = (0..14).map(|_| pic()).collect();
        let (pages, _) = pages(&job, &pics, 300.0, "Ember — cut 1");
        assert_eq!(pages.len(), 2);
    }

    #[test]
    fn soft_proof_changes_saturated_colours_only_a_little() {
        let page = vec![[0u8, 255, 0, 255].repeat(4)];
        let out = proofed(page.clone(), 1);
        assert_eq!(out[0].len(), page[0].len());
        assert_ne!(
            out[0][..3],
            page[0][..3],
            "pure green is out of a press's gamut"
        );
        assert_eq!(proofed(page.clone(), 0), page);
    }

    #[test]
    fn the_pdf_is_the_paper_size() {
        let job = Job::default();
        let (pw, ph) = job.page_px();
        let bytes = pdf(&job, &[vec![255u8; (pw * ph * 4) as usize]], "t");
        assert!(bytes.starts_with(b"%PDF"));
        let sizes = krayumi_export::pdf_read::page_sizes(bytes).expect("reads back");
        assert_eq!(sizes.len(), 1);
        assert!((sizes[0].0 - 595.28).abs() < 1.0, "{:?}", sizes[0]);
    }

    #[test]
    fn pdf_names_end_in_pdf() {
        assert_eq!(pdf_name(Path::new("/t/a")), Path::new("/t/a.pdf"));
        assert_eq!(pdf_name(Path::new("/t/a.PDF")), Path::new("/t/a.PDF"));
    }

    #[test]
    fn the_sample_draws() {
        assert!(drills::render::rasterize(&sample_svg(360, 220), 360, 220).is_some());
    }
}
