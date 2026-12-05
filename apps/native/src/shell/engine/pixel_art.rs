//! Pixel-art mode (S14-T10), a project's setting: with it on,
//!
//! - the **Brush and Eraser** set whole pixels (the brush's size in pixels, square), with
//!   **pixel-perfect** lines (no doubled corners) and an optional **dither** (the 4 × 4
//!   ordered pattern at a level);
//! - **Fill** fills exactly the pixels of one colour that touch (no smoothing, no gap
//!   closing), dithered too if a dither is on;
//! - **Limit to the palette**: what's painted is the palette's colour nearest the one
//!   picked;
//! - transforms take the nearest pixel (crisp when scaled or turned), the canvas shows its
//!   pixels as squares, and a **pixel grid** shows when zoomed in;
//! - **Swap a colour**: a palette colour changed everywhere it's used, in one step.
//!
//! Kept with the project (`extra.pixelArt`). The painter's own stroke engine is left out of
//! it entirely: no brush dabs, no pressure, no smoothing.

use brush::pixel::{PixelPaint, line_pixels, pixel_perfect};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Engine, Phase, Sample};
use crate::state::{State, Tool};

/// The project's pixel-art settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PixelArt {
    pub on: bool,
    /// lines lose their doubled corners
    pub perfect: bool,
    /// the dither level (0: solid, 1–15 of 16 pixels, 16: solid as well)
    pub dither: u8,
    /// the pixel grid shows when zoomed in this far or more (0: never)
    pub grid_from: f32,
    /// what's painted is the nearest palette colour
    pub limit_palette: bool,
    /// the pixel pencil's and eraser's size, whole pixels ([ and ] change it)
    pub size: u32,
}

impl Default for PixelArt {
    fn default() -> Self {
        PixelArt {
            on: false,
            perfect: true,
            dither: 0,
            grid_from: 8.0,
            limit_palette: false,
            size: 1,
        }
    }
}

/// The menu items and actions.
pub const ON: &str = "Pixel art: on";
pub const OFF: &str = "Pixel art: off";
pub const PERFECT: &str = "Pixel art: pixel-perfect";
pub const LIMIT: &str = "Pixel art: limit to the palette";
/// `Pixel art: dither <0–16>`
pub const DITHER: &str = "Pixel art: dither ";
/// `Pixel art: swap #rrggbb #rrggbb`
pub const SWAP: &str = "Pixel art: swap ";

/// A pixel stroke in progress: its pixels so far, and the painter's step showing it.
#[derive(Debug, Clone, Default)]
pub struct PixelStroke {
    pts: Vec<(i32, i32)>,
    shown: Option<u64>,
}

/// Whether the press goes to the pixel pencil (pixel art on, Brush or Eraser).
pub fn takes(s: &State) -> bool {
    s.pixel.on && matches!(s.tool, Tool::Brush | Tool::Eraser)
}

/// The pixel pencil's size in whole pixels.
pub fn size(s: &State) -> u32 {
    s.pixel.size.clamp(1, 64)
}

/// [ and ]: the pixel pencil a pixel smaller or bigger.
pub fn step_size(s: &mut State, bigger: bool) {
    let n = size(s);
    s.pixel.size = if bigger { n + 1 } else { n.saturating_sub(1) }.clamp(1, 64);
    s.project.unsaved = true;
}

/// The colour painted with: the palette's nearest, when limited to it.
pub fn colour(s: &State) -> [u8; 3] {
    let rgb = super::tools::rgb(s);
    if !s.pixel.limit_palette || s.palette.is_empty() {
        return rgb;
    }
    let d = |c: [f32; 4]| -> i32 {
        (0..3)
            .map(|k| {
                let v = (c[k].clamp(0.0, 1.0) * 255.0).round() as i32 - rgb[k] as i32;
                v * v
            })
            .sum()
    };
    match s.palette.iter().min_by_key(|(_, c)| d(*c)) {
        Some((_, c)) => {
            let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            [b[0], b[1], b[2]]
        }
        None => rgb,
    }
}

fn paint(s: &State) -> PixelPaint {
    if s.tool == Tool::Eraser {
        return PixelPaint::Erase;
    }
    let c = colour(s);
    match s.pixel.dither {
        1..=15 => PixelPaint::Dither {
            a: c,
            b: None,
            level: s.pixel.dither,
        },
        _ => PixelPaint::Colour(c),
    }
}

fn cell(p: Sample) -> (i32, i32) {
    (p.x.floor() as i32, p.y.floor() as i32)
}

/// The pen on the canvas with the pixel pencil: the stroke drawn again each move (the
/// last showing taken back), so pixel-perfect can change its mind about the last corner.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, p: Sample) {
    let at = cell(p);
    match phase {
        Phase::Down => {
            e.pixel_stroke = Some(PixelStroke {
                pts: vec![at],
                shown: None,
            });
        }
        Phase::Move | Phase::Up => {
            let Some(st) = e.pixel_stroke.as_mut() else {
                return;
            };
            let last = *st.pts.last().unwrap_or(&at);
            if last != at {
                st.pts.extend(line_pixels(last, at).into_iter().skip(1));
            }
        }
    }
    let Some(mut st) = e.pixel_stroke.take() else {
        return;
    };
    if let Some(edits) = st.shown.take() {
        e.painter.take_back(edits);
    }
    let pts = if s.pixel.perfect && size(s) == 1 {
        pixel_perfect(&st.pts)
    } else {
        st.pts.clone()
    };
    if e.painter.set_pixels(&pts, size(s), paint(s)) {
        st.shown = Some(e.painter.edits());
    }
    if phase == Phase::Up {
        if st.shown.is_some() {
            s.tooling.history_done += 1;
            s.project.unsaved = true;
        }
    } else {
        e.pixel_stroke = Some(st);
    }
}

/// Fill, in pixel art: the pixels of the active layer that touch the one clicked and have
/// exactly its colour (and see-through-ness), set to the colour (dithered, if on). One
/// step; false if nothing changed.
pub fn fill(e: &mut Engine, s: &mut State, at: (f32, f32)) -> bool {
    let (w, h) = (e.painter.width() as i32, e.painter.height() as i32);
    let (x0, y0) = (at.0.floor() as i32, at.1.floor() as i32);
    if x0 < 0 || y0 < 0 || x0 >= w || y0 >= h {
        return false;
    }
    let px = e.painter.layer_rgba(e.painter.active_layer());
    if px.len() != (w * h * 4) as usize {
        return false;
    }
    let get = |x: i32, y: i32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        let p = [px[i], px[i + 1], px[i + 2], px[i + 3]];
        // (every see-through pixel counts as the same)
        if p[3] == 0 { [0; 4] } else { p }
    };
    let want = get(x0, y0);
    let mut seen = vec![false; (w * h) as usize];
    let mut stack = vec![(x0, y0)];
    let mut region = Vec::new();
    while let Some((x, y)) = stack.pop() {
        if x < 0 || y < 0 || x >= w || y >= h {
            continue;
        }
        let i = (y * w + x) as usize;
        if seen[i] || get(x, y) != want {
            continue;
        }
        seen[i] = true;
        region.push((x, y));
        stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
    }
    let paint = match paint(s) {
        // (Fill never erases: it fills)
        PixelPaint::Erase => PixelPaint::Colour(colour(s)),
        p => p,
    };
    let ok = e.painter.set_pixels(&region, 1, paint);
    if ok {
        s.tooling.history_done += 1;
        s.project.unsaved = true;
    }
    ok
}

/// The pixel-art actions. Returns whether `a` was one.
pub fn apply(e: &mut Engine, s: &mut State, a: &str) -> bool {
    match a {
        ON | OFF => {
            let on = a == ON;
            if s.pixel.on != on {
                s.pixel.on = on;
                s.project.unsaved = true;
            }
        }
        PERFECT => {
            s.pixel.perfect = !s.pixel.perfect;
            s.project.unsaved = true;
        }
        LIMIT => {
            s.pixel.limit_palette = !s.pixel.limit_palette;
            s.project.unsaved = true;
        }
        x if x.starts_with(DITHER) => {
            let Ok(k) = x[DITHER.len()..].trim().parse::<u8>() else {
                return true;
            };
            s.pixel.dither = k.min(16);
            s.project.unsaved = true;
        }
        x if x.starts_with(SWAP) => {
            let mut it = x[SWAP.len()..].split_whitespace();
            let (Some(a), Some(b)) = (
                it.next().and_then(crate::settings::parse_hex),
                it.next().and_then(crate::settings::parse_hex),
            ) else {
                return true;
            };
            let byte = |c: [f32; 3]| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            let n = e.painter.swap_colour(byte(a), byte(b));
            s.project.note = match n {
                0 => "That colour isn't used on the drawings shown.".into(),
                1 => "Swapped 1 pixel.".into(),
                n => format!("Swapped {n} pixels."),
            };
            if n > 0 {
                s.tooling.history_done += 1;
                s.project.unsaved = true;
            }
        }
        _ => return false,
    }
    e.painter.set_nearest(s.pixel.on);
    true
}

/// The settings as the file keeps them (`extra.pixelArt`); None when off and as usual.
pub fn to_json(p: &PixelArt) -> Option<Value> {
    (*p != PixelArt::default())
        .then(|| serde_json::to_value(p).ok())
        .flatten()
}

pub fn from_json(v: Option<&Value>) -> PixelArt {
    let mut p: PixelArt = v
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    p.dither = p.dither.min(16);
    p.size = p.size.clamp(1, 64);
    if !p.grid_from.is_finite() {
        p.grid_from = 8.0;
    }
    p
}

/// Export's "Sprite sheet…": every frame of the open cut in a grid (as square as it goes,
/// left to right, top to bottom), see-through behind, `scale` times bigger with each pixel
/// a square; and beside it a JSON of where each frame is and how long it shows (the
/// Aseprite / TexturePacker "hash" layout game engines' importers read).
pub const SHEET: &str = "Export a sprite sheet…";

/// Writes the sprite sheet to `png` and its JSON beside it (same name, `.json`). Returns how
/// many frames.
pub fn sprite_sheet(
    e: &mut Engine,
    s: &State,
    png: &std::path::Path,
    scale: u32,
) -> Result<usize, String> {
    use crate::shell::engine::{export, frames};
    let n = s.frames.max(1);
    let (w, h) = (e.painter.width(), e.painter.height());
    let k = scale.clamp(1, 8);
    let cols = (n as f64).sqrt().ceil().max(1.0) as u32;
    let rows = n.div_ceil(cols);
    let (fw, fh) = (w * k, h * k);
    let (sw, sh) = (fw * cols, fh * rows);
    if (sw as u64) * (sh as u64) > 16384 * 16384 {
        return Err("the sheet would be too big: export fewer frames or a smaller size".into());
    }
    let hidden = export::hidden_for(s, 0, None);
    let mut sheet = vec![0u8; (sw * sh * 4) as usize];
    let ms = (1000.0 / s.fps.max(1) as f64).round() as u32;
    let stem = png
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|| "sprite".into());
    let mut frames_json = serde_json::Map::new();
    for f in 0..n {
        let pairs = frames::cuts::pairs_at(s, (s.cuts.scene, s.cuts.cut, f));
        let ds: Vec<u32> = pairs.chunks(2).filter_map(|c| c.get(1).copied()).collect();
        frames::load_drawings(e, &ds);
        let mut px = e.painter.render_frame_alpha(&pairs, 1, &hidden);
        if px.len() != (w * h * 4) as usize {
            return Err("a frame couldn't be made".into());
        }
        if k > 1 {
            px = export::resize::grow(&px, w, h, k);
        }
        let (cx, cy) = ((f % cols) * fw, (f / cols) * fh);
        for y in 0..fh {
            let src = (y * fw * 4) as usize;
            let dst = (((cy + y) * sw + cx) * 4) as usize;
            sheet[dst..dst + (fw * 4) as usize].copy_from_slice(&px[src..src + (fw * 4) as usize]);
        }
        frames_json.insert(
            format!("{stem} {f}"),
            serde_json::json!({
                "frame": { "x": cx, "y": cy, "w": fw, "h": fh },
                "rotated": false,
                "trimmed": false,
                "spriteSourceSize": { "x": 0, "y": 0, "w": fw, "h": fh },
                "sourceSize": { "w": fw, "h": fh },
                "duration": ms,
            }),
        );
    }
    image::save_buffer(png, &sheet, sw, sh, image::ColorType::Rgba8).map_err(|e| e.to_string())?;
    let file = png
        .file_name()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_default();
    let json = serde_json::json!({
        "frames": frames_json,
        "meta": {
            "app": "Krayumi",
            "image": file,
            "format": "RGBA8888",
            "size": { "w": sw, "h": sh },
            "scale": "1",
            "frameTags": [{ "name": stem, "from": 0, "to": n - 1, "direction": "forward" }],
        },
    });
    std::fs::write(
        png.with_extension("json"),
        serde_json::to_string_pretty(&json).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())?;
    Ok(n as usize)
}
