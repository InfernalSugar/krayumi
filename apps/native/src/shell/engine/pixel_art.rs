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
    /// a numbered (indexed) palette: pixels belong to the palette's colours, so a palette
    /// colour changed changes every pixel of it, in every drawing (the colours as numbered
    /// are `State::pixel_slots`)
    pub indexed: bool,
    /// colour cycling
    pub cycle: Cycle,
}

/// Colour cycling: palette colours `from` to `to` (their places in the palette) go round,
/// `speed` steps a second, on the canvas while `on`, and in exports.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cycle {
    pub on: bool,
    pub from: u32,
    pub to: u32,
    pub speed: f32,
}

impl Default for Cycle {
    fn default() -> Self {
        Cycle {
            on: false,
            from: 0,
            to: 3,
            speed: 6.0,
        }
    }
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
            indexed: false,
            cycle: Cycle::default(),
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
/// A numbered palette on (the drawing snapped to the palette first) or off.
pub const INDEXED_ON: &str = "Pixel art: numbered palette on";
pub const INDEXED_OFF: &str = "Pixel art: numbered palette off";
/// `Pixel art: cycle <from> <to> <speed>` (palette places, steps a second); off.
pub const CYCLE: &str = "Pixel art: cycle ";
pub const CYCLE_OFF: &str = "Pixel art: cycle off";

fn byte(c: [f32; 4]) -> [u8; 3] {
    let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    [b[0], b[1], b[2]]
}

/// The palette as numbered colours (RGB8, in its order).
pub fn palette_bytes(s: &State) -> Vec<[u8; 3]> {
    s.palette.iter().map(|(_, c)| byte(*c)).collect()
}

/// The palette's colour nearest `c`.
fn nearest(pal: &[[u8; 3]], c: [u8; 3]) -> [u8; 3] {
    *pal.iter()
        .min_by_key(|p| {
            (0..3)
                .map(|k| (p[k] as i32 - c[k] as i32).pow(2))
                .sum::<i32>()
        })
        .unwrap_or(&c)
}

/// The colours that go round (the palette's, from `from` to `to`), if cycling is set up.
pub fn cycle_colours(s: &State) -> Vec<[u8; 3]> {
    let pal = palette_bytes(s);
    let c = s.pixel.cycle;
    let (a, b) = (c.from.min(c.to) as usize, c.from.max(c.to) as usize);
    if pal.is_empty() || a >= pal.len() {
        return Vec::new();
    }
    pal[a..=b.min(pal.len() - 1)].to_vec()
}

/// What the canvas shows now: the cycle's colours and how far round (by the clock), and
/// when the next step comes. None: not cycling.
pub fn cycle_now(s: &State) -> Option<(Vec<[u8; 3]>, u32, std::time::Instant)> {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    if !s.pixel.on || !s.pixel.cycle.on {
        return None;
    }
    let cols = cycle_colours(s);
    if cols.len() < 2 {
        return None;
    }
    let start = *START.get_or_init(std::time::Instant::now);
    let speed = s.pixel.cycle.speed.clamp(0.1, 60.0);
    #[cfg(test)]
    if let Some(k) = FIXED_STEP.get() {
        return Some((
            cols,
            k,
            std::time::Instant::now() + std::time::Duration::from_secs(60),
        ));
    }
    let t = start.elapsed().as_secs_f32() * speed;
    let next = start + std::time::Duration::from_secs_f32((t.floor() + 1.0) / speed);
    Some((cols, t.floor() as u32, next))
}

#[cfg(test)]
thread_local! {
    /// Tests: the cycle's step, not the clock's.
    pub static FIXED_STEP: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Pixels (straight RGBA8) with each of `cols` shown as the one `shift` further round.
pub fn cycle_pixels(px: &mut [u8], cols: &[[u8; 3]], shift: u32) {
    let n = cols.len();
    if n < 2 {
        return;
    }
    for p in px.as_chunks_mut::<4>().0 {
        if p[3] == 0 {
            continue;
        }
        if let Some(k) = cols
            .iter()
            .position(|c| (0..3).all(|i| c[i].abs_diff(p[i]) <= 1))
        {
            let to = cols[(k + shift as usize) % n];
            p[..3].copy_from_slice(&to);
        }
    }
}

/// What an export cycles: the colours and steps a second (None: not cycling).
pub fn export_cycle(s: &State) -> Option<(Vec<[u8; 3]>, f32)> {
    (s.pixel.on && s.pixel.cycle.on)
        .then(|| (cycle_colours(s), s.pixel.cycle.speed.clamp(0.1, 60.0)))
        .filter(|(c, _)| c.len() > 1)
}

/// A numbered palette: a palette colour changed (the same palette, a colour of it
/// different) changes every pixel of the old colour to the new one, in every drawing, as
/// one step. A palette made longer, shorter or put in another order is taken as it is.
pub fn tick(e: &mut Engine, s: &mut State) {
    if !s.pixel.on || !s.pixel.indexed {
        return;
    }
    // a recolouring undone (or redone): the palette colour goes back (or on) with it
    let done = e.painter.undo_count();
    let mut moved = false;
    for r in s.pixel_recolours.iter_mut().rev() {
        if !r.undone && done < r.at {
            set_palette(&mut s.palette, &r.old);
            r.undone = true;
            moved = true;
        }
    }
    for r in s.pixel_recolours.iter_mut() {
        if r.undone && done >= r.at {
            set_palette(&mut s.palette, &r.new);
            r.undone = false;
            moved = true;
        }
    }
    if moved {
        s.pixel_slots = palette_bytes(s);
        return;
    }
    let now = palette_bytes(s);
    if now == s.pixel_slots {
        return;
    }
    if now.len() == s.pixel_slots.len() && !e.is_stroking() {
        let pairs: Vec<([u8; 3], [u8; 3])> = s
            .pixel_slots
            .iter()
            .zip(&now)
            .filter(|(a, b)| a != b)
            .map(|(a, b)| (*a, *b))
            .collect();
        let kept: Vec<u32> = e.frames.store.drawings.keys().copied().collect();
        super::frames::load_drawings(e, &kept);
        if e.painter.recolour_all(&pairs) > 0 {
            super::frames::history::record(e, s, true);
            s.tooling.history_done += 1;
            s.project.unsaved = true;
            // (kept for undo and redo: steps undone before this can't come back)
            s.pixel_recolours.retain(|r| !r.undone);
            s.pixel_recolours.push(Recolour {
                at: e.painter.undo_count(),
                old: s.pixel_slots.clone(),
                new: now.clone(),
                undone: false,
            });
            if s.pixel_recolours.len() > 64 {
                s.pixel_recolours.remove(0);
            }
        }
    }
    s.pixel_slots = now;
}

/// A numbered palette's colour changed, as undo and redo know it: the undo steps there
/// were after it, the palette before and after.
#[derive(Debug, Clone, PartialEq)]
pub struct Recolour {
    pub at: usize,
    pub old: Vec<[u8; 3]>,
    pub new: Vec<[u8; 3]>,
    pub undone: bool,
}

/// The palette's colours set to `cols` (the same palette: as many colours).
fn set_palette(pal: &mut [(String, [f32; 4])], cols: &[[u8; 3]]) {
    if pal.len() != cols.len() {
        return;
    }
    for ((_, c), n) in pal.iter_mut().zip(cols) {
        let a = c[3];
        *c = [
            n[0] as f32 / 255.0,
            n[1] as f32 / 255.0,
            n[2] as f32 / 255.0,
            a,
        ];
    }
}

/// Turns the numbered palette on: every colour in the project snapped to the palette's
/// nearest (one step), the palette numbered as it is now.
fn index(e: &mut Engine, s: &mut State) -> Result<usize, String> {
    let pal = palette_bytes(s);
    if pal.is_empty() {
        return Err("the palette is empty".into());
    }
    let kept: Vec<u32> = e.frames.store.drawings.keys().copied().collect();
    super::frames::load_drawings(e, &kept);
    let used = e
        .painter
        .colours_used(65_536)
        .ok_or("the drawing has too many colours")?;
    let pairs: Vec<([u8; 3], [u8; 3])> = used.into_iter().map(|c| (c, nearest(&pal, c))).collect();
    let n = e.painter.recolour_all(&pairs);
    if n > 0 {
        super::frames::history::record(e, s, true);
        s.tooling.history_done += 1;
    }
    s.pixel_slots = pal;
    Ok(n)
}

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
    // (a tilemap layer, placing tiles: the tile goes in the cell, S19-T15)
    if s.sprite.placing
        && super::sprite::map_of(s, e.painter.active_layer()).is_some()
        && super::sprite::place(e, s, phase, p.x, p.y)
    {
        return;
    }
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
        // (a tilemap layer: the tiles painted on learn it, and every use of them changes,
        // all one step)
        let layer = e.painter.active_layer();
        let tiled = super::sprite::map_of(s, layer).is_some();
        if tiled && let Some(edits) = st.shown {
            let r = (size(s) as i32 + 1) / 2;
            let xs = pts.iter().map(|p| p.0);
            let ys = pts.iter().map(|p| p.1);
            let bounds = [
                xs.clone().min().unwrap_or(0) - r,
                ys.clone().min().unwrap_or(0) - r,
                xs.max().unwrap_or(0) + r,
                ys.max().unwrap_or(0) + r,
            ];
            if let Some(px) = super::sprite::after_stroke(e, s, bounds) {
                e.painter.take_back(edits);
                if !e.painter.replace_layer_rgba(layer, &px, true) {
                    st.shown = None;
                }
            }
        }
        if st.shown.is_some() {
            s.tooling.history_done += 1;
            s.project.unsaved = true;
            if tiled {
                super::frames::adopt(e, s, layer);
                super::sprite::stroke_done(s);
            }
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
        INDEXED_ON => {
            if !s.pixel.indexed {
                match index(e, s) {
                    Ok(n) => {
                        s.pixel.indexed = true;
                        s.pixel.limit_palette = true;
                        s.project.unsaved = true;
                        s.project.note = match n {
                            0 => "Numbered palette: every colour is the palette's already.".into(),
                            n => format!(
                                "Numbered palette: {n} pixels snapped to the palette's colours."
                            ),
                        };
                    }
                    Err(why) => s.project.note = format!("Couldn't number the palette: {why}"),
                }
            }
        }
        INDEXED_OFF => {
            s.pixel.indexed = false;
            s.project.unsaved = true;
        }
        CYCLE_OFF => {
            s.pixel.cycle.on = false;
            s.project.unsaved = true;
        }
        x if x.starts_with(CYCLE) => {
            let v: Vec<f32> = x[CYCLE.len()..]
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            if let [from, to, speed] = v[..] {
                let n = s.palette.len().max(1) as u32;
                s.pixel.cycle = Cycle {
                    on: true,
                    from: (from.max(0.0) as u32).min(n - 1),
                    to: (to.max(0.0) as u32).min(n - 1),
                    speed: if speed.is_finite() {
                        speed.clamp(0.1, 60.0)
                    } else {
                        6.0
                    },
                };
                s.project.unsaved = true;
            }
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
    // (colour cycling: a still becomes a frame a step round; frames cycle by their time)
    let cycle = export_cycle(s);
    let still_cycle = s.frames <= 1 && cycle.is_some();
    let n = if still_cycle {
        cycle.as_ref().map_or(1, |c| c.0.len() as u32)
    } else {
        s.frames.max(1)
    };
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
    // normal maps: a sheet of their own beside it, frame for frame (S14-T13)
    let only_normals: Vec<u32> = e
        .painter
        .layers()
        .iter()
        .map(|l| l.id)
        .filter(|id| !s.normals.layers.contains(id))
        .collect();
    let mut normal_sheet = (!s.normals.layers.is_empty()).then(|| sheet.clone());
    let ms = match &cycle {
        Some((_, speed)) if still_cycle => (1000.0 / *speed as f64).round() as u32,
        _ => (1000.0 / s.fps.max(1) as f64).round() as u32,
    };
    let stem = png
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|| "sprite".into());
    let mut frames_json = serde_json::Map::new();
    for f in 0..n {
        let at = if still_cycle { 0 } else { f };
        let pairs = frames::cuts::pairs_at(s, (s.cuts.scene, s.cuts.cut, at));
        let ds: Vec<u32> = pairs.chunks(2).filter_map(|c| c.get(1).copied()).collect();
        frames::load_drawings(e, &ds);
        let mut px = e.painter.render_frame_alpha(&pairs, 1, &hidden);
        if px.len() != (w * h * 4) as usize {
            return Err("a frame couldn't be made".into());
        }
        if let Some((cols, speed)) = &cycle {
            let shift = if still_cycle {
                f
            } else {
                (f as f32 / s.fps.max(1) as f32 * speed).floor() as u32
            };
            cycle_pixels(&mut px, cols, shift);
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
        if let Some(ns) = normal_sheet.as_mut() {
            let mut np = e.painter.render_frame_alpha(&pairs, 1, &only_normals);
            if np.len() == (w * h * 4) as usize {
                if k > 1 {
                    np = export::resize::grow(&np, w, h, k);
                }
                for y in 0..fh {
                    let src = (y * fw * 4) as usize;
                    let dst = (((cy + y) * sw + cx) * 4) as usize;
                    ns[dst..dst + (fw * 4) as usize]
                        .copy_from_slice(&np[src..src + (fw * 4) as usize]);
                }
            }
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
    // a numbered palette: an indexed PNG (its palette, each pixel a number), as game
    // engines and pixel tools take
    if s.pixel.indexed && !s.palette.is_empty() {
        save_indexed(png, &sheet, sw, sh, &palette_bytes(s))?;
    } else {
        image::save_buffer(png, &sheet, sw, sh, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
    }
    if let Some(ns) = &normal_sheet {
        image::save_buffer(
            super::normal_map::beside(png),
            ns,
            sw,
            sh,
            image::ColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    }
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
            "frameTags": super::sprite::frame_tags(&s.sprite, &stem, n),
            "slices": super::sprite::slices_json(&s.sprite, k),
        },
    });
    std::fs::write(
        png.with_extension("json"),
        serde_json::to_string_pretty(&json).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())?;
    // tilemap layers: each tileset's picture and a Tiled map beside the sheet (S19-T15)
    let names: Vec<(u32, String)> = e
        .painter
        .layers()
        .iter()
        .map(|l| (l.id, l.props.name.clone()))
        .collect();
    super::sprite::write_tilemaps(&s.sprite, png, |id| {
        names
            .iter()
            .find(|(l, _)| *l == id)
            .map_or_else(|| "Tilemap".to_string(), |(_, n)| n.clone())
    })?;
    Ok(n as usize)
}

/// Straight RGBA8 written as an indexed PNG: `pal` (at most 255 colours) as its palette,
/// number 0 see-through, each other pixel the palette's nearest colour.
pub fn save_indexed(
    path: &std::path::Path,
    px: &[u8],
    w: u32,
    h: u32,
    pal: &[[u8; 3]],
) -> Result<(), String> {
    let pal: Vec<[u8; 3]> = pal.iter().take(255).copied().collect();
    let mut plte = vec![0u8, 0, 0];
    let mut trns = vec![0u8];
    for c in &pal {
        plte.extend_from_slice(c);
        trns.push(255);
    }
    let mut cache: std::collections::HashMap<[u8; 3], u8> = std::collections::HashMap::new();
    let idx: Vec<u8> = px
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            if p[3] < 128 {
                return 0;
            }
            let c = [p[0], p[1], p[2]];
            *cache.entry(c).or_insert_with(|| {
                let near = nearest(&pal, c);
                pal.iter()
                    .position(|x| *x == near)
                    .map_or(0, |i| i as u8 + 1)
            })
        })
        .collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Indexed);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_palette(plte);
    enc.set_trns(trns);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&idx).map_err(|e| e.to_string())
}
