//! Export for screens (#403, as Photoshop's): the picture saved at several sizes in one go
//! (1×, 2×, 3×, 4×), for apps and web pages that pick the file for the screen's density.
//!
//! - **What:** the whole picture, each artboard (its own files, named after it), or only
//!   the layers picked (the current layer when none are picked).
//! - **Sizes:** the canvas is drawn at one of the sizes ("The canvas is 2×", say): the
//!   others are worked out from it, smaller or larger.
//! - **Names:** `<name>.png` for 1×, `<name>@2x.png` and so on (iOS's and the web's
//!   `srcset` convention); with artboards `<name> <artboard>@2x.png`.
//! - **Formats:** PNG, JPEG (on white) or WebP (lossless), tagged with the project's colour
//!   space.

use std::path::{Path, PathBuf};

use super::Engine;
use crate::state::State;

pub const OPEN: &str = "Export for screens…";
pub const CLOSE: &str = "Screens: close";
/// the export: asks where the files go, then writes them
pub const DO: &str = "Screens: export";

/// The sizes offered, as multiples.
pub const SCALES: [u32; 4] = [1, 2, 3, 4];
/// The formats offered: (name, extension).
pub const FORMATS: [(&str, &str); 3] = [("PNG", "png"), ("JPEG", "jpg"), ("WebP", "webp")];
/// What's exported.
pub const WHAT: [&str; 3] = ["Whole picture", "Each artboard", "Layers picked"];

/// The window (in [`State::screens`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ScreensUi {
    pub open: bool,
    /// which of [`SCALES`] are written
    pub scales: [bool; 4],
    /// which of [`SCALES`] the canvas is drawn at
    pub canvas: usize,
    /// index in [`FORMATS`]
    pub format: usize,
    /// index in [`WHAT`]
    pub what: usize,
    /// what the last export wrote, or why it couldn't
    pub note: String,
}

impl Default for ScreensUi {
    fn default() -> Self {
        ScreensUi {
            open: false,
            scales: [true, true, true, false],
            canvas: 0,
            format: 0,
            what: 0,
            note: String::new(),
        }
    }
}

/// A file name part: characters a file name can't hold left out.
fn clean(name: &str) -> String {
    name.chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// The file for one piece at one size, beside `first` (the name asked for): its stem, the
/// piece's name if any, `@<k>x` past 1×, and the format's extension.
pub fn file_for(first: &Path, piece: Option<&str>, k: u32, ext: &str) -> PathBuf {
    let stem = first.file_stem().map_or_else(
        || "Picture".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    // (a name typed with its own @2x kept off: the sizes add theirs)
    let stem = stem
        .strip_suffix("@1x")
        .or_else(|| stem.strip_suffix("@2x"))
        .or_else(|| stem.strip_suffix("@3x"))
        .or_else(|| stem.strip_suffix("@4x"))
        .unwrap_or(&stem)
        .to_string();
    let mut name = stem;
    if let Some(p) = piece {
        name = format!("{name} {}", clean(p));
    }
    if k > 1 {
        name = format!("{name}@{k}x");
    }
    first.with_file_name(format!("{name}.{ext}"))
}

/// A piece's size at `k`× when the canvas is drawn at `at`× (at least 1 px).
pub fn size_at(w: u32, h: u32, at: u32, k: u32) -> (u32, u32) {
    let at = at.max(1);
    let side = |v: u32| ((v as u64 * k as u64 + at as u64 / 2) / at as u64).max(1) as u32;
    (side(w), side(h))
}

/// Straight RGBA8 at another size: smaller through the export's own resize (alpha
/// weighted), larger smoothly (Catmull-Rom; whole multiples aren't blocky here, as they
/// are for pixel art's ×2).
fn scaled(rgba: &[u8], w: u32, h: u32, dw: u32, dh: u32, pixel_art: bool) -> Vec<u8> {
    if (w, h) == (dw, dh) {
        return rgba.to_vec();
    }
    if dw < w || pixel_art {
        return super::export::resize::resize(rgba, w, h, dw, dh);
    }
    let Some(img) = image::RgbaImage::from_raw(w, h, rgba.to_vec()) else {
        return super::export::resize::resize(rgba, w, h, dw, dh);
    };
    image::imageops::resize(&img, dw, dh, image::imageops::FilterType::CatmullRom).into_raw()
}

/// The layers a "Layers picked" export hides: every layer but the ones picked (or the
/// current one).
fn hidden_but_picked(e: &Engine, s: &State) -> Vec<u32> {
    let mut keep = crate::shell::panel::picked_layers(s);
    if keep.is_empty() {
        keep.push(e.painter.active_layer());
    }
    e.painter
        .layers()
        .iter()
        .map(|l| l.id)
        .filter(|id| !keep.contains(id))
        .collect()
}

/// Writes every piece at every size asked for, named from `first`. Returns the files
/// written, or why not.
pub fn write(e: &Engine, s: &State, first: &Path) -> Result<Vec<PathBuf>, String> {
    let ui = &s.screens;
    let ks: Vec<u32> = SCALES
        .iter()
        .zip(ui.scales)
        .filter(|(_, on)| *on)
        .map(|(k, _)| *k)
        .collect();
    if ks.is_empty() {
        return Err("pick at least one size".into());
    }
    let at = SCALES[ui.canvas.min(SCALES.len() - 1)];
    let (fname, ext) = FORMATS[ui.format.min(FORMATS.len() - 1)];
    let (cw, ch) = (e.painter.width(), e.painter.height());
    let hidden = if ui.what == 2 {
        hidden_but_picked(e, s)
    } else {
        Vec::new()
    };
    let all = e.painter.render_frame(&[], 1, &hidden);
    if all.len() != (cw * ch * 4) as usize {
        return Err("the picture couldn’t be made".into());
    }
    // the pieces: (name, x, y, w, h)
    let pieces: Vec<(Option<String>, u32, u32, u32, u32)> = if ui.what == 1 {
        let v: Vec<_> = s
            .artboards
            .iter()
            .filter_map(|a| {
                a.on_canvas(cw, ch)
                    .map(|(x, y, w, h)| (Some(a.name.clone()), x, y, w, h))
            })
            .collect();
        if v.is_empty() {
            return Err(
                "there are no artboards on the canvas (right-click the canvas › More › Artboards…)"
                    .into(),
            );
        }
        v
    } else {
        vec![(None, 0, 0, cw, ch)]
    };
    let space = e.space();
    let pixel_art = s.pixel.on;
    let mut wrote = Vec::new();
    for (name, x, y, w, h) in pieces {
        let mut cut = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let i = ((row * cw + x) * 4) as usize;
            cut.extend_from_slice(&all[i..i + (w * 4) as usize]);
        }
        for &k in &ks {
            let (dw, dh) = size_at(w, h, at, k);
            if (dw as u64) * (dh as u64) > 400_000_000 {
                return Err(format!("{k}× would be {dw}×{dh}: too big"));
            }
            let px = scaled(&cut, w, h, dw, dh, pixel_art);
            let path = file_for(first, name.as_deref(), k, ext);
            if fname == "PNG" {
                krayumi_export::write_png(&path, &px, dw, dh, &[], space)?;
            } else {
                let f = if fname == "JPEG" {
                    krayumi_export::Format::Jpeg
                } else {
                    krayumi_export::Format::Webp
                };
                let bytes = krayumi_export::encode_still(
                    f,
                    &px,
                    dw,
                    dh,
                    krayumi_export::Quality::Best,
                    space,
                )?;
                std::fs::write(&path, bytes).map_err(|err| err.to_string())?;
            }
            wrote.push(path);
        }
    }
    Ok(wrote)
}

/// The actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OPEN => {
            s.screens.open = true;
            s.screens.note.clear();
            if s.screens.what == 1 && s.artboards.is_empty() {
                s.screens.what = 0;
            }
        }
        CLOSE => s.screens.open = false,
        DO => super::files::ask_screens(e, s),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_named_for_screens_and_sized_from_the_canvas() {
        let p = Path::new("/tmp/Icon.png");
        assert_eq!(file_for(p, None, 1, "png"), PathBuf::from("/tmp/Icon.png"));
        assert_eq!(
            file_for(p, None, 2, "png"),
            PathBuf::from("/tmp/Icon@2x.png")
        );
        assert_eq!(
            file_for(Path::new("/tmp/Icon@3x.webp"), Some("Back/top"), 3, "webp"),
            PathBuf::from("/tmp/Icon Back-top@3x.webp")
        );
        // drawn at 1×: 2× and 3× larger
        assert_eq!(size_at(100, 50, 1, 3), (300, 150));
        // drawn at 3×: 1× a third, rounded
        assert_eq!(size_at(100, 50, 3, 1), (33, 17));
        assert_eq!(size_at(100, 50, 3, 2), (67, 33));
        assert_eq!(size_at(1, 1, 4, 1), (1, 1));
    }

    #[test]
    fn larger_sizes_are_smooth_and_smaller_ones_alpha_weighted() {
        // a hard black/white edge: grown 2× it has greys (not pixel art's squares)
        let mut src = vec![255u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..2 {
                let i = (y * 4 + x) * 4;
                src[i..i + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
        let big = scaled(&src, 4, 4, 8, 8, false);
        assert_eq!(big.len(), 8 * 8 * 4);
        let row: Vec<u8> = (0..8).map(|x| big[(3 * 8 + x) * 4]).collect();
        assert!(row.iter().any(|v| *v > 10 && *v < 245), "{row:?}");
        // pixel art stays squares
        let px = scaled(&src, 4, 4, 8, 8, true);
        let row: Vec<u8> = (0..8).map(|x| px[(3 * 8 + x) * 4]).collect();
        assert!(row.iter().all(|v| *v == 0 || *v == 255), "{row:?}");
        // smaller
        let small = scaled(&src, 4, 4, 2, 2, false);
        assert_eq!(small.len(), 2 * 2 * 4);
    }
}
