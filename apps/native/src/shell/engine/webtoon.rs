//! Webtoon strips (S19-T17): a tall canvas exported as numbered pictures a chosen height
//! each (1280 px is what the big webtoon sites take), cut in the gutters between panels
//! where it can, so no panel is cut through.
//!
//! - **Gutters:** a row of the picture that's one colour all across (the paper between
//!   panels) is a place to cut. Each strip ends in the last gutter that fits under the
//!   height chosen; only where there's no gutter below its first quarter is it cut at the height
//!   itself (said in the card, with how many).
//! - **The preview:** the whole canvas, small, with the cut lines across it (coral where a
//!   cut goes through a panel).
//! - **The files:** `<project>-001.png`, `-002.png`… (or JPEG) in the folder chosen, the
//!   frame shown, flattened over white as webtoon sites want.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::Engine;
use crate::state::State;

/// The Export window's button (spelt out: practice checks look for it).
pub const OPEN: &str = "Webtoon strips…";
/// "Webtoon: height <px>|gutters on|off|jpeg on|off|export <folder>|close".
pub const PREFIX: &str = "Webtoon: ";
pub const CLOSE: &str = "Webtoon: close";
pub const EXPORT: &str = "Webtoon: export ";
/// The heights offered (px).
pub const HEIGHTS: [u32; 4] = [800, 1280, 1600, 2000];
/// The preview's width (px).
pub const PREVIEW_W: u32 = 120;

/// A row is paper (a gutter) when every pixel in it is within this of its first.
const SAME: u8 = 6;

/// The Webtoon strips card (in [`State::webtoon`]).
#[derive(Debug, Clone)]
pub struct WebtoonUi {
    pub height: u32,
    pub gutters: bool,
    pub jpeg: bool,
    /// where the strips are cut (the canvas's rows: 0 first, its height last)
    pub cuts: Vec<u32>,
    /// cuts made through a panel (no gutter fitted)
    pub forced: Vec<u32>,
    /// the canvas small, with its size
    pub preview: Arc<Vec<u8>>,
    pub preview_size: (u32, u32),
    pub canvas: (u32, u32),
    pub note: String,
    /// strips written (for practice)
    pub written: u32,
}

impl Default for WebtoonUi {
    fn default() -> Self {
        WebtoonUi {
            height: 1280,
            gutters: true,
            jpeg: false,
            cuts: Vec::new(),
            forced: Vec::new(),
            preview: Arc::default(),
            preview_size: (0, 0),
            canvas: (0, 0),
            note: String::new(),
            written: 0,
        }
    }
}

/// Whether row `y` is all one colour (paper between panels).
fn gutter_row(px: &[u8], w: u32, y: u32) -> bool {
    let row = &px[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
    let first = [row[0], row[1], row[2]];
    row.chunks(4)
        .all(|p| (0..3).all(|k| p[k].abs_diff(first[k]) <= SAME))
}

/// Where a picture `w` × `h` (RGBA, opaque) is cut into strips at most `strip` high: the
/// boundaries (0 first, `h` last), and those that had to go through a panel. With
/// `gutters`, each cut is the middle of the last gutter (a run of one-colour rows) that fits
/// in the strip below its first quarter; else, or with none, at the height itself.
pub fn cut_rows(px: &[u8], w: u32, h: u32, strip: u32, gutters: bool) -> (Vec<u32>, Vec<u32>) {
    let strip = strip.max(16);
    let mut cuts = vec![0u32];
    let mut forced = Vec::new();
    let mut at = 0u32;
    let blank: Vec<bool> = if gutters {
        (0..h).map(|y| gutter_row(px, w, y)).collect()
    } else {
        Vec::new()
    };
    while h - at > strip {
        let target = at + strip;
        let mut cut = None;
        if gutters {
            // the last gutter run that fits in the strip (below its first quarter: no slivers),
            // cut in its middle
            // (or as low as fits)
            let lo = at + strip / 4;
            let mut y = target;
            while y > lo {
                // (row y-1 is the strip's last if cut at y)
                if blank[(y - 1) as usize] {
                    let end = y;
                    let mut start = y - 1;
                    while start > at && blank[(start - 1) as usize] {
                        start -= 1;
                    }
                    // (the run may go on below the target: its middle, kept within)
                    let mut run_end = end;
                    while (run_end as usize) < blank.len() && blank[run_end as usize] {
                        run_end += 1;
                    }
                    let mid = (start + run_end) / 2;
                    cut = Some(mid.clamp(start.max(lo).max(at + 1), end));
                    break;
                }
                y -= 1;
            }
        }
        let c = cut.unwrap_or_else(|| {
            forced.push(target);
            target
        });
        cuts.push(c);
        at = c;
    }
    cuts.push(h);
    (cuts, forced)
}

/// The frame shown, flattened over white (straight RGBA, opaque): the canvas's size.
pub fn picture(e: &mut Engine, s: &State) -> (u32, u32, Vec<u8>) {
    use super::{export, frames};
    let (w, h) = (e.painter.width(), e.painter.height());
    let pairs = frames::cuts::pairs_at(s, (s.cuts.scene, s.cuts.cut, s.frame));
    let ds: Vec<u32> = pairs.chunks(2).filter_map(|c| c.get(1).copied()).collect();
    frames::load_drawings(e, &ds);
    let hidden = export::hidden_for(s, 0, None);
    let mut px = e.painter.render_frame_alpha(&pairs, 1, &hidden);
    if px.len() != (w * h * 4) as usize {
        px = vec![255u8; (w * h * 4) as usize];
    }
    for p in px.chunks_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    (w, h, px)
}

/// The strips written to `dir` as `<stem>-001.png`…: the files.
pub fn write(
    dir: &Path,
    stem: &str,
    px: &[u8],
    w: u32,
    cuts: &[u32],
    jpeg: bool,
) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let digits = (cuts.len().saturating_sub(1)).to_string().len().max(3);
    for (i, pair) in cuts.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        if b <= a {
            continue;
        }
        let part = &px[(a * w * 4) as usize..(b * w * 4) as usize];
        let name = format!(
            "{stem}-{:0digits$}.{}",
            i + 1,
            if jpeg { "jpg" } else { "png" }
        );
        let path = dir.join(name);
        if jpeg {
            let rgb: Vec<u8> = part.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            let img = image::RgbImage::from_raw(w, b - a, rgb).ok_or("a strip couldn't be made")?;
            let mut f =
                std::io::BufWriter::new(std::fs::File::create(&path).map_err(|e| e.to_string())?);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 92)
                .encode_image(&img)
                .map_err(|e| e.to_string())?;
        } else {
            image::save_buffer(&path, part, w, b - a, image::ColorType::Rgba8)
                .map_err(|e| e.to_string())?;
        }
        out.push(path);
    }
    Ok(out)
}

/// The cuts and the preview made again (opened, or a setting changed).
fn remake(e: &mut Engine, s: &mut State) {
    let (w, h, px) = picture(e, s);
    let Some(ui) = s.webtoon.as_mut() else {
        return;
    };
    let (cuts, forced) = cut_rows(&px, w, h, ui.height, ui.gutters);
    ui.cuts = cuts;
    ui.forced = forced;
    ui.canvas = (w, h);
    let pw = PREVIEW_W.min(w).max(1);
    let ph = ((h as f64 * pw as f64 / w.max(1) as f64).round() as u32).max(1);
    let small = image::imageops::resize(
        &image::RgbaImage::from_raw(w, h, px).unwrap_or_default(),
        pw,
        ph,
        image::imageops::FilterType::Triangle,
    );
    ui.preview = Arc::new(small.into_raw());
    ui.preview_size = (pw, ph);
}

/// The card's actions. Whether it was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        let was = s.webtoon.take().unwrap_or_default();
        s.webtoon = Some(WebtoonUi {
            note: String::new(),
            ..was
        });
        remake(e, s);
        return true;
    }
    let Some(op) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.webtoon.is_none() {
        return true;
    }
    if op == "close" {
        s.webtoon = None;
        return true;
    }
    if let Some(dir) = op.strip_prefix("export ") {
        let (w, _, px) = picture(e, s);
        let Some(ui) = s.webtoon.clone() else {
            return true;
        };
        let stem: String = {
            let n = s.project.name.trim();
            let n = if n.is_empty() { "webtoon" } else { n };
            n.chars()
                .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
                .collect()
        };
        let res = write(Path::new(dir), &stem, &px, w, &ui.cuts, ui.jpeg);
        if let Some(u) = s.webtoon.as_mut() {
            match res {
                Ok(files) => {
                    u.written += files.len() as u32;
                    u.note = format!("Wrote {} strips to {dir}.", files.len());
                }
                Err(why) => u.note = format!("Couldn't write the strips: {why}"),
            }
        }
        return true;
    }
    let (k, v) = op.split_once(' ').unwrap_or((op, ""));
    if let Some(u) = s.webtoon.as_mut() {
        match k {
            "height" => {
                if let Ok(px) = v.trim().parse::<u32>() {
                    u.height = px.clamp(200, 20_000);
                }
            }
            "gutters" => u.gutters = v == "on",
            "jpeg" => u.jpeg = v == "on",
            _ => {}
        }
    }
    remake(e, s);
    true
}

/// Help's preview: a made-up tall page of panels, cut into strips (shown side by side,
/// numbered, the page beside them with its cut lines), as an SVG `w` × `h`.
pub fn sample_svg(w: u32, h: u32) -> String {
    // the page: 400 wide, panels with 30 px gutters
    let panels = [520u32, 300, 760, 420, 380, 640, 300, 560];
    let (pw, gutter) = (400u32, 30u32);
    let ph: u32 = panels.iter().sum::<u32>() + gutter * (panels.len() as u32 + 1);
    let mut px = vec![255u8; (pw * ph * 4) as usize];
    let mut spans = Vec::new();
    let mut y = gutter;
    for p in panels {
        for yy in y..y + p {
            for x in 16..pw - 16 {
                let o = ((yy * pw + x) * 4) as usize;
                px[o..o + 3].copy_from_slice(&[200, 205, 215]);
            }
        }
        spans.push((y, y + p));
        y += p + gutter;
    }
    let (cuts, _) = cut_rows(&px, pw, ph, 1280, true);
    let (w, h) = (w as f32, h as f32);
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF7F1'/>"
    );
    // the page, small, with its cut lines
    let k = (h - 20.0) / ph as f32;
    let (x0, y0) = (14.0, 10.0);
    o += &format!(
        "<rect x='{x0}' y='{y0}' width='{}' height='{}' fill='#fff' stroke='#ccc'/>",
        pw as f32 * k,
        ph as f32 * k
    );
    for (a, b) in &spans {
        o += &format!(
            "<rect x='{}' y='{}' width='{}' height='{}' fill='#8FA3C8'/>",
            x0 + 16.0 * k,
            y0 + *a as f32 * k,
            (pw - 32) as f32 * k,
            (b - a) as f32 * k
        );
    }
    for c in &cuts[1..cuts.len() - 1] {
        o += &format!(
            "<rect x='{}' y='{}' width='{}' height='1.5' fill='#E8492F'/>",
            x0 - 4.0,
            y0 + *c as f32 * k,
            pw as f32 * k + 8.0
        );
    }
    // the strips, side by side, numbered
    let n = cuts.len() - 1;
    let sx0 = x0 + pw as f32 * k + 24.0;
    let room = w - sx0 - 10.0;
    let tallest = cuts.windows(2).map(|p| p[1] - p[0]).max().unwrap_or(1) as f32;
    // (as wide as fits, and the tallest with its number under it in the picture)
    let sw = ((room - 8.0 * (n as f32 - 1.0)) / n as f32)
        .min(70.0)
        .min((h - 30.0) / tallest * pw as f32);
    let sk = sw / pw as f32;
    for (i, pair) in cuts.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let sx = sx0 + i as f32 * (sw + 8.0);
        o += &format!(
            "<rect x='{sx}' y='{y0}' width='{sw}' height='{}' fill='#fff' stroke='#ccc'/>",
            (b - a) as f32 * sk
        );
        for (pa, pb) in &spans {
            let (ta, tb) = ((*pa).max(a), (*pb).min(b));
            if tb > ta {
                o += &format!(
                    "<rect x='{}' y='{}' width='{}' height='{}' fill='#8FA3C8'/>",
                    sx + 16.0 * sk,
                    y0 + (ta - a) as f32 * sk,
                    (pw - 32) as f32 * sk,
                    (tb - ta) as f32 * sk
                );
            }
        }
        o += &format!(
            "<text x='{}' y='{}' font-family='sans-serif' font-size='11' font-weight='700' fill='#7A746C' text-anchor='middle'>{:03}</text>",
            sx + sw / 2.0,
            y0 + (b - a) as f32 * sk + 14.0,
            i + 1
        );
    }
    o.push_str("</svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tall page: white paper, grey panels of the given heights with 40 px gutters (and a
    /// line drawn across each panel so a panel row is never one colour).
    fn page(w: u32, panels: &[u32]) -> (Vec<u8>, u32, Vec<(u32, u32)>) {
        let gutter = 40;
        let h: u32 = panels.iter().sum::<u32>() + gutter * (panels.len() as u32 + 1);
        let mut px = vec![255u8; (w * h * 4) as usize];
        let mut y = gutter;
        let mut spans = Vec::new();
        for &ph in panels {
            for yy in y..y + ph {
                for x in 20..w - 20 {
                    let o = ((yy * w + x) * 4) as usize;
                    let v = if x == 20 || x == w - 21 { 0 } else { 200 };
                    px[o..o + 3].copy_from_slice(&[v, v, v]);
                }
            }
            spans.push((y, y + ph));
            y += ph + gutter;
        }
        (px, h, spans)
    }

    #[test]
    fn a_20000_px_page_is_cut_in_strips_that_never_go_through_a_panel() {
        let w = 200;
        // panels of all heights, up to just under a strip
        let heights: Vec<u32> = (0..40).map(|i| 200 + (i * 137) % 900).collect();
        let (px, h, spans) = page(w, &heights);
        assert!(h > 20_000, "{h}");
        let (cuts, forced) = cut_rows(&px, w, h, 1280, true);
        assert!(forced.is_empty(), "every cut found a gutter: {forced:?}");
        assert_eq!(cuts[0], 0);
        assert_eq!(*cuts.last().unwrap(), h);
        for pair in cuts.windows(2) {
            assert!(pair[1] > pair[0]);
            assert!(pair[1] - pair[0] <= 1280, "a strip too tall: {pair:?}");
        }
        for &c in &cuts[1..cuts.len() - 1] {
            assert!(
                !spans.iter().any(|(a, b)| c > *a && c < *b),
                "cut {c} goes through a panel"
            );
        }
        // no slivers: every strip but the last at least a quarter of the height
        let n = cuts.len() - 1;
        for pair in cuts.windows(2).take(n - 1) {
            assert!(pair[1] - pair[0] >= 320, "a sliver: {pair:?}");
        }
    }

    #[test]
    fn without_gutters_or_room_it_cuts_at_the_height() {
        let w = 100;
        // one panel taller than a strip: cut through it, and said
        let (px, h, _) = page(w, &[3000]);
        let (cuts, forced) = cut_rows(&px, w, h, 1280, true);
        assert!(!forced.is_empty());
        assert!(cuts.windows(2).all(|p| p[1] - p[0] <= 1280));
        // gutters off: every strip the height exactly, the last what's left
        let (px, h, _) = page(w, &[500, 500, 500]);
        let (cuts, _) = cut_rows(&px, w, h, 600, false);
        assert_eq!(&cuts[..3], &[0, 600, 1200]);
        assert_eq!(*cuts.last().unwrap(), h);
    }

    #[test]
    fn strips_are_written_numbered_and_join_back_into_the_page() {
        let w = 64;
        let (px, h, _) = page(w, &[300, 300, 300, 300]);
        let (cuts, _) = cut_rows(&px, w, h, 500, true);
        let dir = crate::paths::test_root().join("webtoon");
        let files = write(&dir, "Fox", &px, w, &cuts, false).unwrap();
        assert_eq!(files.len(), cuts.len() - 1);
        assert!(files[0].ends_with("Fox-001.png"));
        let mut back: Vec<u8> = Vec::new();
        for f in &files {
            let img = image::open(f).unwrap().to_rgba8();
            assert_eq!(img.width(), w);
            back.extend_from_slice(img.as_raw());
        }
        assert_eq!(back, px, "the strips put together are the page");
        let jpg = write(&dir, "Fox", &px, w, &cuts, true).unwrap();
        assert!(jpg[0].ends_with("Fox-001.jpg"));
        assert!(image::open(&jpg[0]).is_ok());
    }
}
