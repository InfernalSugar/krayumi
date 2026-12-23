//! Krayumi painting engine.
//!
//! Wraps [hokusai](https://github.com/reearth/hokusai), a pure-Rust port of
//! libmypaint (the brush engine Krita also ships), and adds what a drawing
//! app needs on top:
//!
//! - **Layers** with opacity, blend modes, lock and alpha lock (see [`layers`]).
//! - **Undo / redo** of strokes and layer changes; strokes store only the tiles
//!   they touched.
//! - **Eraser mode** for any brush.
//! - **Dirty-rect flattening**: only changed tiles are converted to RGBA8, and
//!   the caller gets the rectangle to repaint.
//!
//! The engine is plain Rust ([`Painter`]), unit-tested natively. The app uses
//! it directly; the `krayumi-brush-wasm` crate exposes it to JavaScript for
//! the website.

use std::collections::{HashMap, HashSet};

use hokusai::tile::empty_tile;
use hokusai::{Brush, BrushSetting, BrushState, TILE_SIZE, TilePixels, TiledSurface};

pub mod adjust;
pub mod canvas_map;
mod clone;
pub mod colorize;
pub mod engines;
pub mod fill;
pub mod filters;
pub mod gpu_dabs;
pub mod gradient;
pub mod inpaint;
pub mod layers;
mod lines;
mod link;
pub mod live;
mod live_copy;
pub mod normal;
/// Pixel art: whole pixels, pixel-perfect lines, dithering (S14-T10).
pub mod pixel;
mod quick_mask;
mod relink;
mod sel_stroke;
mod select;
mod shape;
pub use sel_stroke::EdgeAt;
pub mod shift;
pub mod smart;
pub mod speed_lines;
pub mod strands;
pub mod style;
mod text;
pub mod texture;
pub mod tone;
pub mod vectorise;
pub mod warp;
pub mod wash;

pub use layers::{Blend, LayerProps, srgb_table};
use layers::{
    TileSource, composite_pixel_on, json_str, mask_value, merge_pixel, premul_fix15, unpremul_srgb,
};
#[cfg(not(target_arch = "wasm32"))]
pub use lines::{GpuRedraw, gpu_redraws};
pub use lines::{paint_reach, set_opacity, smudge_reach};
pub use strands::Feel;

pub(crate) type TileKey = (i32, i32);
pub(crate) type TileMap = HashMap<TileKey, Box<TilePixels>>;

/// A copy of a layer's tiles: on every core natively (a 1080p layer is 16 MB).
fn copy_tiles(tiles: &TileMap) -> TileMap {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        tiles.par_iter().map(|(k, t)| (*k, t.clone())).collect()
    }
    #[cfg(target_arch = "wasm32")]
    tiles.clone()
}

/// An adjust session's original (shared), for working out its preview on another thread.
#[derive(Clone)]
pub struct AdjustSource {
    orig: std::sync::Arc<TileMap>,
    width: u32,
    height: u32,
    selection: Option<std::sync::Arc<Vec<u8>>>,
    keep_alpha: bool,
    session: u64,
}

/// A preview worked out on another thread, for [`Painter::adjust_show_tiles`].
pub struct AdjustTiles {
    tiles: TileMap,
    session: u64,
}

impl AdjustTiles {
    /// One pixel of the preview (premultiplied linear fix15; none: transparent).
    pub fn pixel(&self, x: i64, y: i64) -> [u16; 4] {
        let ts = hokusai::TILE_SIZE as i64;
        self.tiles
            .get(&(x.div_euclid(ts) as i32, y.div_euclid(ts) as i32))
            .map_or([0; 4], |t| {
                t[y.rem_euclid(ts) as usize][x.rem_euclid(ts) as usize]
            })
    }
}

impl AdjustSource {
    fn area(&self) -> adjust::Area<'_> {
        adjust::Area {
            width: self.width,
            height: self.height,
            selection: self.selection.as_deref().map(|v| v.as_slice()),
            keep_alpha: self.keep_alpha,
        }
    }

    /// The layer with these colour adjustments.
    pub fn colour(&self, a: &adjust::ColourAdjust) -> AdjustTiles {
        AdjustTiles {
            tiles: adjust::adjust_tiles(&self.orig, a, &self.area()),
            session: self.session,
        }
    }

    /// The layer's whole canvas as one picture (premultiplied linear fix15, rows packed), for
    /// working a colour adjustment out elsewhere (the GPU): see [`AdjustSource::from_canvas`].
    pub fn canvas_pixels(&self) -> Vec<[u16; 4]> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut px = vec![[0f32; 4]; w * h];
        adjust::load_rows(&self.orig, 0, 0, w, &mut px);
        px.into_iter().map(|p| p.map(|v| v as u16)).collect()
    }

    /// What tells this layer's pixels from another adjust session's (for a copy of
    /// [`AdjustSource::canvas_pixels`] kept elsewhere).
    pub fn key(&self) -> u64 {
        self.session ^ ((std::sync::Arc::as_ptr(&self.orig) as u64) << 16)
    }

    /// A colour adjustment worked out elsewhere over [`AdjustSource::canvas_pixels`] (blurred
    /// and coloured as [`adjust::adjust_tiles`] does), made the preview: kept to the
    /// selection, the transparency kept under alpha lock, as here.
    pub fn from_canvas(&self, px: &[[u16; 4]]) -> AdjustTiles {
        AdjustTiles {
            tiles: adjust::from_canvas(&self.orig, px, &self.area()),
            session: self.session,
        }
    }

    /// The layer with a filter.
    pub fn filter(&self, f: &filters::Filter) -> AdjustTiles {
        AdjustTiles {
            tiles: filters::filter_tiles(&self.orig, f, &self.area()),
            session: self.session,
        }
    }
}

/// A drawing's tiles copied out of a painter ([`Painter::drawing_copy`]), for another.
pub struct DrawingCopy(TileMap);

impl DrawingCopy {
    /// No paint.
    pub fn empty() -> DrawingCopy {
        DrawingCopy(TileMap::new())
    }

    /// A picture's pixels (straight-alpha sRGB RGBA8, `w`×`h`) as a drawing's tiles, made
    /// anywhere (off the window's thread, on every core): for [`Painter::put_drawing_copy`].
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<DrawingCopy> {
        rgba_tiles(w as usize, h as usize, rgba).map(DrawingCopy)
    }

    /// A drawing's decoded tiles (as a frame store decodes them) as a copy.
    pub fn from_decoded(tiles: Vec<((i32, i32), DecodedTile)>) -> DrawingCopy {
        DrawingCopy(tiles.into_iter().map(|(k, t)| (k, t.0)).collect())
    }

    /// Another part of the same drawing's tiles (see [`Painter::drawing_copy_tiles`]).
    pub fn absorb(&mut self, other: DrawingCopy) {
        self.0.extend(other.0);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Bytes its tiles' pixels take.
    pub fn bytes(&self) -> usize {
        self.0.len() * std::mem::size_of::<TilePixels>()
    }

    /// `over` laid on this one with `opacity` and `blend`, as merging a layer down does
    /// (layers that always show the same drawings, merged once for an export). Its tiles
    /// are taken where nothing's under them (a bottom layer costs nothing).
    pub fn merge(&mut self, over: DrawingCopy, opacity: f32, blend: Blend) -> TileBuffers {
        let plain = opacity >= 1.0 && blend == Blend::Normal;
        let mut laid = Vec::new();
        for (k, t) in over.0 {
            match self.0.get(&k) {
                None if plain => {
                    self.0.insert(k, t);
                }
                _ => laid.push((k, t)),
            }
        }
        for (k, _) in &laid {
            self.0.entry(*k).or_insert_with(empty_tile);
        }
        let over: HashMap<TileKey, Box<TilePixels>> = laid.into_iter().collect();
        let lay = |k: &TileKey, t: &mut Box<TilePixels>| {
            let Some(o) = over.get(k) else { return };
            for (row, orow) in t.iter_mut().zip(o.iter()) {
                for (px, op) in row.iter_mut().zip(orow.iter()) {
                    if op[3] != 0 {
                        *px = merge_pixel(*px, *op, opacity, blend);
                    }
                }
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            self.0.par_iter_mut().for_each(|(k, t)| lay(k, t));
        }
        #[cfg(target_arch = "wasm32")]
        self.0.iter_mut().for_each(|(k, t)| lay(k, t));
        // (the tiles laid on others are free for more copies)
        TileBuffers(over.into_values().collect())
    }

    /// Its tiles, as decoded tiles (to encode on another thread, say).
    pub fn into_decoded(self) -> Vec<((i32, i32), DecodedTile)> {
        self.0
            .into_iter()
            .map(|(k, t)| (k, DecodedTile(t)))
            .collect()
    }

    /// Its tiles' memory, for more copies.
    pub fn into_buffers(self) -> TileBuffers {
        TileBuffers(self.0.into_values().collect())
    }
}

/// Tiles' memory to copy drawings into ([`Painter::drawing_copy_tiles`]): made, and touched,
/// on one thread so that copying into it on another (the window's) costs no page faults
/// (with the whole process allocating, a fault can wait milliseconds).
#[derive(Default)]
pub struct TileBuffers(Vec<Box<TilePixels>>);

impl TileBuffers {
    /// `n` tiles, every page of them touched now.
    pub fn allocate(n: usize) -> TileBuffers {
        TileBuffers(
            (0..n)
                .map(|_| {
                    let mut t = empty_tile();
                    let p = t.as_mut_ptr() as *mut u8;
                    for off in (0..std::mem::size_of::<TilePixels>()).step_by(4096) {
                        // SAFETY: inside the tile's own allocation
                        unsafe { std::ptr::write_volatile(p.add(off), 0) };
                    }
                    t
                })
                .collect(),
        )
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn append(&mut self, mut other: TileBuffers) {
        self.0.append(&mut other.0);
    }

    /// At most `n` of them kept (the rest let go).
    pub fn truncate(&mut self, n: usize) {
        self.0.truncate(n);
    }
}

/// Tiles as they were before an edit. `None` = the tile did not exist.
type Snapshot = HashMap<TileKey, Option<Box<TilePixels>>>;

/// Undo steps kept unless the app asks for another number (see [`Painter::set_undo_limit`]).
pub const UNDO_LIMIT: usize = 60;
/// The fewest and most undo steps the app may ask for.
/// A step in the history: what kind it is, and the app's note on it.
pub type Step = (&'static str, u32);

pub const UNDO_LIMIT_RANGE: std::ops::RangeInclusive<usize> = 10..=500;

/// Tile surface that can snapshot the tiles a stroke touches.
#[derive(Default)]
pub struct UndoSurface {
    tiles: TileMap,
    /// dabs are drawn only on these tiles (none: everywhere; see `TiledSurface::wants_tile`)
    wanted: Option<HashSet<TileKey>>,
    /// `Some` while a stroke is recording.
    recording: Option<Snapshot>,
    dirty: HashSet<TileKey>,
    /// tiles painted since the last `touched.clear()` (for clipping to a selection)
    touched: HashSet<TileKey>,
    /// grain / tip / dual brush for the stroke being painted (see [`texture`])
    style: Option<std::sync::Arc<texture::DabStyle>>,
    /// a clone stroke: where its dabs copy from (see [`clone`])
    clone: Option<std::sync::Arc<clone::CloneSource>>,
    /// redrawing line strokes: only dabs touching these tiles are drawn (see [`lines`])
    only: Option<Box<lines::Area>>,
    /// line strokes and their redraws: smudge sampling starts its random sparse pattern
    /// afresh each time, so a replay samples exactly as the stroke did (see [`lines`])
    fixed_sampling: bool,
    /// replaying a piece of a stroke (see `lines_span`): only its dabs `from..to` (in
    /// the order the stroke paints them) are drawn; `dab_no` counts them
    span: Option<(u32, u32)>,
    dab_no: u32,
    /// where a stroke's dabs fall, not drawn (see `lines_dabs`): x, y, radius each
    probe: Option<Vec<f32>>,
    /// a strand tapering (see [`strands`]): its dabs drawn smaller and lighter
    taper: Option<strands::Taper>,
    /// a textured dab's pixels before it (kept to save allocating one a dab)
    dab_before: Vec<[u16; 4]>,
    /// where the pen drawing these dabs is heading (radians; see `DabStyle::heading`)
    heading: Option<f32>,
    /// the pen's pressure now (a grain's depth can follow it: `GrainMore`)
    pub(crate) pressure: f32,
    /// the dabs that would be drawn, kept and not drawn (see `lines`: a redraw's strokes
    /// worked out on every core, then laid down in their order)
    pub(crate) record: Option<Vec<Recorded>>,
    /// a stroke the GPU paints: its dabs, kept and not drawn (see [`gpu_dabs`]), and how many
    /// have been handed out
    pub(crate) gpu: Option<Vec<Recorded>>,
    gpu_sent: usize,
    /// tiles of the GPU stroke read back and put here while it's drawn (a styled layer's,
    /// so its look follows the stroke): painted again here, they're put back as they were
    /// first ([`Painter::gpu_land_live`])
    gpu_landed: HashMap<TileKey, u32>,
    /// tiles a GPU stroke changed whose GPU copy is as they are already (read back from
    /// there): changed for the painter's own picture and the next save, not sent up again
    gpu_kept: HashSet<TileKey>,
    /// the GPU stroke's batches handed out so far, and the batch that last reached each tile
    /// (tiles not reached for a while are read back as it goes: [`Painter::gpu_settled`])
    gpu_sends: u32,
    gpu_touch: HashMap<TileKey, u32>,
    /// a blend stroke on the GPU: the tiles whose before-the-stroke pixels have gone up
    gpu_before_sent: HashSet<TileKey>,
    /// the next dab recorded for the GPU reads the paint under it (bristle smear)
    pub(crate) pick_next: Option<engines::Pick>,
    /// which of the stroke's pens draws now (its smudge bucket, on the GPU)
    pub(crate) pen: u32,
    /// a stroke painted in a blend mode (see [`Painter::set_paint_blend`])
    blend: Option<Box<BlendStroke>>,
}

/// A stroke painted in a blend mode: its dabs land on a buffer of their own (the stroke
/// alone, on nothing), and the layer's tiles it reaches are the layer as it was before the
/// stroke with the buffer laid over it in the mode, as Photoshop's and Procreate's brush
/// modes do. The tile maps trade places while dabs are drawn (`blend_paint_begin` /
/// `blend_paint_end`), so every way of painting (textures, stamps, strands, symmetry)
/// paints the buffer without knowing.
struct BlendStroke {
    mode: Blend,
    /// the buffer is laid at this opacity (a glaze's; 1 for a blend mode's)
    cap: f32,
    /// the layer keeps its alpha (alpha lock): the mode recolours, adds no paint
    keep_alpha: bool,
    /// the buffer between dabs; the layer's tiles while dabs are drawn
    held: TileMap,
    /// the dabs are being drawn: `held` is the layer, the surface's tiles the buffer
    out: bool,
    /// the buffer's tiles as last laid over the layer: only pixels that changed since are
    /// worked out again (a big brush reaches many tiles, but changes few pixels a sample)
    laid: TileMap,
    /// a dual brush's second stroke: the buffer is laid where it combines with it
    dual: Option<Box<DualStroke>>,
}

/// How a dual brush's second brush combines with the first (S18-T24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DualMode {
    /// paint only where both paint (the second's strength scales the first)
    #[default]
    Multiply,
    /// the second brush cuts the first away
    Subtract,
    /// paint where the second is above a threshold: hard-edged texture
    Hard,
}

impl DualMode {
    /// How much of the first brush's paint the second brush's coverage `m` (0–1) lets
    /// through.
    fn through(self, m: f32) -> f32 {
        match self {
            DualMode::Multiply => m,
            DualMode::Subtract => 1.0 - m,
            DualMode::Hard => ((m - 0.2) / 0.2).clamp(0.0, 1.0),
        }
    }
}

/// A dual brush's second stroke: a whole brush with its own spacing and dynamics, painted
/// along the same points onto a mask of its own.
struct DualStroke {
    brush: Brush,
    state: BrushState,
    mode: DualMode,
    mask: UndoSurface,
}

/// What may have changed since a save last asked ([`Painter::take_since_save`]): tiles of
/// drawings showing (drawing, tile), and drawings kept that changed in any way.
pub type SinceSave = (HashSet<(u32, (i32, i32))>, HashSet<u32>);

/// A dab as a surface would draw it (tapered, its texture and heading with it).
pub(crate) struct Recorded {
    pub(crate) dab: hokusai::Dab,
    pub(crate) style: Option<std::sync::Arc<texture::DabStyle>>,
    pub(crate) heading: Option<f32>,
    /// the pen's pressure as it was drawn (its grain's depth)
    pub(crate) pressure: f32,
    /// a smudging dab whose smudging the GPU does (see [`gpu_dabs`])
    pub(crate) smudge: Option<Box<Smudged>>,
    /// a clone stroke's dab: what the GPU copies with it
    pub(crate) clone: Option<Box<clone::Cloned>>,
    /// a bristle dab whose colour the paint under it changes (smear), read as it's painted
    pub(crate) pick: Option<Box<engines::Pick>>,
    /// not a dab: a step of Deform (the paint around it moved), in the stroke's order
    pub(crate) warp: Option<Box<engines::Warp>>,
}

/// A smudging dab's smudging, the pen that drew it (each keeps its own bucket: symmetry's
/// copies, strands), and whether it paints (a strand's tip, or a piece of a stroke, smudges
/// without painting).
pub(crate) struct Smudged {
    pub(crate) op: hokusai::surface::SmudgeOp,
    pub(crate) pen: u32,
    pub(crate) paints: bool,
}

impl UndoSurface {
    /// A dab recorded ([`Recorded`]) drawn as it would have been: where it reaches this
    /// surface's tiles (`only`).
    pub(crate) fn lay(&mut self, r: &Recorded) -> bool {
        if let Some(only) = &self.only
            && !only.touches(&r.dab)
        {
            return false;
        }
        self.style = r.style.clone();
        self.heading = r.heading;
        self.pressure = r.pressure;
        self.paint(&r.dab)
    }

    fn remember(&mut self, key: TileKey) {
        // (a blend stroke's dabs: the layer's tiles are held aside, the buffer is out)
        let layer = match &self.blend {
            Some(b) if b.painting() => &b.held,
            _ => &self.tiles,
        };
        if let Some(rec) = self.recording.as_mut() {
            rec.entry(key).or_insert_with(|| layer.get(&key).cloned());
        }
    }

    /// A blend stroke's dabs are about to be drawn: the buffer takes the layer's place.
    fn blend_paint_begin(&mut self) {
        if let Some(b) = self.blend.as_mut()
            && !b.out
        {
            std::mem::swap(&mut self.tiles, &mut b.held);
            b.out = true;
        }
    }

    /// The dabs are drawn: the layer back in place, and each tile they reached made again
    /// from the layer before the stroke and the buffer, in the stroke's mode.
    fn blend_paint_end(&mut self) {
        let Some(b) = self.blend.as_mut() else {
            return;
        };
        if !b.out {
            return;
        }
        std::mem::swap(&mut self.tiles, &mut b.held);
        b.out = false;
        let (mode, keep_alpha, cap) = (b.mode, b.keep_alpha, b.cap);
        // (the second brush's mask: what it painted, by tile)
        let dual = b.dual.as_ref().map(|d| (d.mode, &d.mask.tiles));
        // each tile the dabs reached, taken out of its map to be worked on (side by side
        // natively), then put back
        let mut work: Vec<(TileKey, Box<TilePixels>, Box<TilePixels>)> = self
            .touched
            .iter()
            .filter(|k| b.held.contains_key(k))
            .map(|&k| {
                let out = self.tiles.remove(&k).unwrap_or_else(empty_tile);
                let laid = b.laid.remove(&k).unwrap_or_else(empty_tile);
                (k, out, laid)
            })
            .collect();
        let (held, recording) = (&b.held, self.recording.as_ref());
        let lay = |(key, out, laid): &mut (TileKey, Box<TilePixels>, Box<TilePixels>)| {
            let Some(buf) = held.get(key) else { return };
            // the layer before the stroke (recorded as the dabs reached it)
            let before = recording
                .and_then(|r| r.get(key))
                .and_then(|t| t.as_deref());
            for y in 0..TILE_SIZE {
                for x in 0..TILE_SIZE {
                    let mut s = buf[y][x];
                    if let Some((dm, mask)) = dual {
                        let m = mask.get(key).map_or(0.0, |t| t[y][x][3] as f32 / 32768.0);
                        let k = dm.through(m.min(1.0));
                        s = s.map(|c| (c as f32 * k).round() as u16);
                    }
                    if s == laid[y][x] {
                        continue;
                    }
                    laid[y][x] = s;
                    let o = before.map_or([0; 4], |t| t[y][x]);
                    out[y][x] = if s[3] == 0 {
                        o
                    } else {
                        let m = merge_pixel(o, s, cap, mode);
                        if keep_alpha { with_alpha(m, o[3]) } else { m }
                    };
                }
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            work.par_iter_mut().for_each(lay);
        }
        #[cfg(target_arch = "wasm32")]
        work.iter_mut().for_each(lay);
        for (k, out, laid) in work {
            self.tiles.insert(k, out);
            b.laid.insert(k, laid);
            self.dirty.insert(k);
        }
    }
}

impl BlendStroke {
    fn painting(&self) -> bool {
        self.out
    }
}

/// A premultiplied pixel at another alpha, its colour kept (alpha lock).
fn with_alpha(p: [u16; 4], a: u16) -> [u16; 4] {
    if a == 0 || p[3] == 0 {
        return [0; 4];
    }
    let k = a as f32 / p[3] as f32;
    let c = |v: u16| ((v as f32 * k).round() as u16).min(a);
    [c(p[0]), c(p[1]), c(p[2]), a]
}

impl UndoSurface {
    /// Swap the current tiles for `snap`, returning what was replaced.
    fn swap_in(&mut self, snap: Snapshot) -> Snapshot {
        let mut previous = Snapshot::with_capacity(snap.len());
        for (key, tile) in snap {
            let old = match tile {
                Some(t) => self.tiles.insert(key, t),
                None => self.tiles.remove(&key),
            };
            previous.insert(key, old);
            self.dirty.insert(key);
        }
        previous
    }
}

impl TiledSurface for UndoSurface {
    fn tile_request_start(&mut self, tx: i32, ty: i32) -> &mut TilePixels {
        self.remember((tx, ty));
        self.dirty.insert((tx, ty));
        self.touched.insert((tx, ty));
        self.tiles.entry((tx, ty)).or_insert_with(empty_tile)
    }

    fn tile_request_end(&mut self, _tx: i32, _ty: i32) {}

    fn tiles_request_many(&mut self, keys: &[(i32, i32)]) -> Option<Vec<&mut TilePixels>> {
        for &k in keys {
            self.remember(k);
            self.dirty.insert(k);
            self.touched.insert(k);
            self.tiles.entry(k).or_insert_with(empty_tile);
        }
        // every tile is boxed and the keys are distinct: one `&mut` to each, none moved or
        // removed while they're held (the surface stays borrowed)
        let mut seen = HashSet::with_capacity(keys.len());
        if !keys.iter().all(|k| seen.insert(*k)) {
            return None;
        }
        let ptrs: Vec<*mut TilePixels> = keys
            .iter()
            .map(|k| self.tiles.get_mut(k).map(|t| &mut **t as *mut TilePixels))
            .collect::<Option<_>>()?;
        // SAFETY: distinct keys → distinct boxes; `self` is mutably borrowed for the
        // returned references' lifetime, so the map can't change under them.
        Some(ptrs.into_iter().map(|p| unsafe { &mut *p }).collect())
    }

    fn tile_lookup(&self, tx: i32, ty: i32) -> Option<&TilePixels> {
        self.tiles.get(&(tx, ty)).map(|b| &**b)
    }

    fn wants_tile(&self, tx: i32, ty: i32) -> bool {
        self.wanted.as_ref().is_none_or(|w| w.contains(&(tx, ty)))
    }

    fn get_color(&self, x: f32, y: f32, radius: f32) -> hokusai::color::RgbaF32 {
        if self.fixed_sampling {
            hokusai::brushmodes::reset_get_color_rng();
        }
        hokusai::brushmodes::get_color_default(self, x, y, radius)
    }

    fn get_color_pigment(
        &self,
        x: f32,
        y: f32,
        radius: f32,
        paint: f32,
    ) -> hokusai::color::RgbaF32 {
        if paint < 0.0 {
            return self.get_color(x, y, radius);
        }
        if self.fixed_sampling {
            hokusai::brushmodes::reset_get_color_rng();
        }
        hokusai::brushmodes::get_color_pigment_default(self, x, y, radius, paint)
    }

    /// libmypaint's dab, then (with a texture) each pixel's change scaled by
    /// how much the grain / tip / dual brush lets through there.
    fn draw_dab(&mut self, dab: &hokusai::Dab) -> bool {
        self.take_dab(dab, None)
    }

    /// The GPU paints this stroke: it does the smudging too.
    fn defers_smudge(&self) -> bool {
        self.gpu.is_some()
    }

    fn draw_smudged_dab(&mut self, dab: &hokusai::Dab, op: hokusai::surface::SmudgeOp) -> bool {
        self.take_dab(dab, Some(op))
    }

    fn pigment_positions(
        &self,
        x: f32,
        y: f32,
        radius: f32,
    ) -> Vec<hokusai::brushmodes::PigmentSample> {
        if self.fixed_sampling {
            hokusai::brushmodes::reset_get_color_rng();
        }
        hokusai::brushmodes::pigment_positions(x, y, radius)
    }
}

impl UndoSurface {
    /// A dab (tapered, a piece of a stroke, a redraw's area: see the fields), drawn, kept,
    /// or (a GPU stroke) recorded. A smudging dab the GPU smudges is recorded even when it
    /// paints nothing: its smudging still happens.
    fn take_dab(&mut self, dab: &hokusai::Dab, smudge: Option<hokusai::surface::SmudgeOp>) -> bool {
        let pen = self.pen;
        let mut paints = true;
        let tapered;
        let dab = match self.taper {
            Some(t) => {
                let k = t.at(dab.x, dab.y);
                // (the very tips: nothing, and not counted as a dab)
                if k < 0.03 {
                    paints = false;
                    dab
                } else {
                    tapered = hokusai::Dab {
                        radius: dab.radius * k,
                        opaque: dab.opaque * (0.4 + 0.6 * k),
                        ..*dab
                    };
                    &tapered
                }
            }
            None => dab,
        };
        if paints {
            if let Some(p) = self.probe.as_mut() {
                p.extend([dab.x, dab.y, dab.radius]);
                return false;
            }
            if let Some((from, to)) = self.span {
                let k = self.dab_no;
                self.dab_no += 1;
                if k < from || k >= to {
                    paints = false;
                }
            }
        }
        if paints
            && let Some(only) = &self.only
            && !only.touches(dab)
        {
            paints = false;
        }
        // (a clone dab copies: it doesn't smudge)
        let smudge = smudge
            .filter(|_| self.gpu.is_some() && self.clone.is_none())
            .map(|op| Box::new(Smudged { op, pen, paints }));
        if !paints && smudge.is_none() {
            return false;
        }
        if smudge.is_none()
            && let Some(rec) = self.record.as_mut()
        {
            rec.push(Recorded {
                dab: *dab,
                style: self.style.clone(),
                heading: self.heading,
                pressure: self.pressure,
                smudge: None,
                clone: None,
                pick: None,
                warp: None,
            });
            return true;
        }
        if self.gpu.is_some() {
            let clone = self
                .clone
                .clone()
                .map(|src| Box::new(src.gpu_dab(self, dab)));
            let pick = self.pick_next.take().map(Box::new);
            if let Some(rec) = self.gpu.as_mut() {
                rec.push(Recorded {
                    dab: *dab,
                    style: self.style.clone(),
                    heading: self.heading,
                    pressure: self.pressure,
                    smudge,
                    clone,
                    pick,
                    warp: None,
                });
            }
            return true;
        }
        paints && self.paint(dab)
    }
}

impl UndoSurface {
    /// A step of Deform kept for the GPU, in the stroke's order (its dab covers what it
    /// moves, for the tiles it reaches; it paints nothing itself).
    pub(crate) fn record_warp(&mut self, w: engines::Warp) {
        let style = self.style.clone();
        let (heading, pressure) = (self.heading, self.pressure);
        if let Some(rec) = self.gpu.as_mut() {
            let dab = hokusai::Dab {
                x: w.c[0],
                y: w.c[1],
                radius: w.reach.max(1.0) + w.margin() as f32,
                color: hokusai::color::RgbaF32::new(0.0, 0.0, 0.0, 0.0),
                opaque: 0.0,
                hardness: 1.0,
                alpha_eraser: 1.0,
                aspect_ratio: 1.0,
                angle: 0.0,
                lock_alpha: 0.0,
                colorize: 0.0,
                posterize: 0.0,
                posterize_num: 0.0,
                paint: 0.0,
                anti_aliasing: 1.0,
            };
            rec.push(Recorded {
                dab,
                style,
                heading,
                pressure,
                smudge: None,
                clone: None,
                pick: None,
                warp: Some(Box::new(w)),
            });
        }
    }

    /// A dab drawn (past the checks of `draw_dab`): a clone stroke's copy, or libmypaint's
    /// dab with the texture's say.
    fn paint(&mut self, dab: &hokusai::Dab) -> bool {
        if let Some(src) = self.clone.clone() {
            return clone::clone_dab(self, dab, &src);
        }
        let Some(style) = self.style.clone() else {
            return hokusai::brushmodes::draw_dab_default(self, dab);
        };
        let r = dab.radius + 2.0;
        let (x0, y0) = ((dab.x - r).floor() as i64, (dab.y - r).floor() as i64);
        let (x1, y1) = ((dab.x + r).ceil() as i64, (dab.y + r).ceil() as i64);
        let w = (x1 - x0) as usize;
        let ts = TILE_SIZE as i64;
        // the tiles the dab covers, each looked up once (not once a pixel): the pixels
        // under the dab before it, then its change at each scaled by the texture
        let (tx0, ty0) = (x0.div_euclid(ts), y0.div_euclid(ts));
        let (tx1, ty1) = ((x1 - 1).div_euclid(ts), (y1 - 1).div_euclid(ts));
        let mut before = std::mem::take(&mut self.dab_before);
        before.clear();
        before.resize(w * (y1 - y0) as usize, [0; 4]);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let Some(t) = self.tiles.get(&(tx as i32, ty as i32)) else {
                    continue;
                };
                let (ya, yb) = ((ty * ts).max(y0), ((ty + 1) * ts).min(y1));
                let (xa, xb) = ((tx * ts).max(x0), ((tx + 1) * ts).min(x1));
                for y in ya..yb {
                    let row = &t[(y - ty * ts) as usize];
                    let at = (y - y0) as usize * w;
                    before[at + (xa - x0) as usize..at + (xb - x0) as usize]
                        .copy_from_slice(&row[(xa - tx * ts) as usize..(xb - tx * ts) as usize]);
                }
            }
        }
        if !hokusai::brushmodes::draw_dab_default(self, dab) {
            self.dab_before = before;
            return false;
        }
        let stamps = style.stamps(dab);
        let grain = style.grain_at(dab, self.heading, self.pressure);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let Some(tile) = self.tiles.get_mut(&(tx as i32, ty as i32)) else {
                    continue;
                };
                let (ya, yb) = ((ty * ts).max(y0), ((ty + 1) * ts).min(y1));
                let (xa, xb) = ((tx * ts).max(x0), ((tx + 1) * ts).min(x1));
                for y in ya..yb {
                    let row = &mut tile[(y - ty * ts) as usize];
                    let at = (y - y0) as usize * w;
                    for x in xa..xb {
                        let p = &mut row[(x - tx * ts) as usize];
                        let b = before[at + (x - x0) as usize];
                        if *p == b {
                            continue;
                        }
                        let f = style.factor(
                            dab,
                            &stamps,
                            self.heading,
                            grain.as_ref(),
                            x as f32 + 0.5,
                            y as f32 + 0.5,
                        );
                        if f < 0.999 {
                            *p = lerp_px(b, *p, f);
                        }
                    }
                }
            }
        }
        self.dab_before = before;
        true
    }
}

/// A composited tile: its area on the canvas and its pixels (sRGB, row by row).
/// Bottom layers kept composited from one frame to the next ([`Painter::render_frame_kept`]).
#[derive(Debug, Default)]
pub struct FrameKeep {
    /// each layer's look on the frame before, bottom first, and how many frames in a row
    /// it has looked the same
    last: Vec<LayerLook>,
    still: Vec<u32>,
    /// the backdrop: how many bottom layers it holds, how they looked, each tile's pixels
    k: usize,
    looks: Vec<LayerLook>,
    tiles: HashMap<TileKey, Vec<[f32; 3]>>,
    size: (u32, u32),
    /// frames made on a kept backdrop (for checks)
    pub reused: u64,
    /// each call's decision, for tests: (layers alike, kept, rebuilt)
    #[cfg(test)]
    pub steps: Vec<(usize, usize, bool)>,
}

impl FrameKeep {
    pub fn new() -> FrameKeep {
        FrameKeep::default()
    }

    /// Nothing kept: the next frame composites every layer.
    pub fn clear(&mut self) {
        let reused = self.reused;
        *self = FrameKeep {
            reused,
            ..FrameKeep::default()
        };
    }

    /// Drawing `d`'s pixels changed (put again under its id): a backdrop showing it goes.
    pub fn forget_drawing(&mut self, d: u32) {
        if self.looks.iter().chain(&self.last).any(|l| l.drawing == d) {
            self.clear();
        }
    }

    /// How many bottom layers the last frame kept.
    pub fn kept(&self) -> usize {
        self.k
    }
}

/// How a layer looks on a frame, as far as keeping it goes.
#[derive(Debug, Clone, PartialEq)]
struct LayerLook {
    id: u32,
    drawing: u32,
    props: LayerProps,
    groups: Vec<(u32, bool, u32)>,
    hidden: bool,
    moved: bool,
}

/// At least this many bottom layers alike before they're kept (fewer aren't worth it).
const KEEP_MIN: usize = 2;
/// A layer is kept once it has looked the same this many frames in a row (a drawing held
/// on twos changes every other frame: never kept, so the backdrop isn't made again and
/// again).
const STILL_MIN: u32 = 2;

struct ComposedTile {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    px: Vec<[u8; 3]>,
    /// the same at 16 bits a channel (only when asked for: 16-bit pictures)
    px16: Vec<[u16; 3]>,
}

/// A rectangle in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// What changed in the painter since it last said ([`Painter::take_changes`]).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Changes {
    /// per layer (id): tiles whose colour pixels changed
    pub colour: Vec<(u32, Vec<(i32, i32)>)>,
    /// per layer: tiles whose mask changed
    pub mask: Vec<(u32, Vec<(i32, i32)>)>,
    /// tiles changed some other way: any layer's pixels may have changed there
    pub other: Vec<(i32, i32)>,
    /// per styled layer: tiles of its styled pixels made again (or gone)
    pub styled: Vec<(u32, Vec<(i32, i32)>)>,
    /// per layer: tiles a GPU stroke changed that the GPU has as they are already (its
    /// colour, or its mask while that's painted)
    pub kept: Vec<(u32, Vec<(i32, i32)>)>,
}

/// What a compositor of the app's own combines, in order ([`Painter::composite_plan`]):
/// layers, and where a group with a blend mode of its own starts and ends (its layers put
/// together onto transparency on their own, then laid as one layer).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Composite {
    /// a layer, its opacity and eye as they count in the group it's put together in (or on
    /// the canvas)
    Layer(LayerComposite),
    /// a group (its id) starts
    GroupStart(u32),
    /// it ends: laid with its blend, opacity and eye (those of the groups between it and
    /// the one it's put together in, too)
    GroupEnd {
        id: u32,
        blend: Blend,
        opacity: f32,
        visible: bool,
    },
}

/// A layer as the compositor combines it ([`Painter::composite_layers`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerComposite {
    pub id: u32,
    /// the drawing it shows (0: none yet; its pixels are the layer's own)
    pub drawing: u32,
    /// its own opacity times its group's
    pub opacity: f32,
    pub blend: Blend,
    /// shown: its eye, its group's, not left out by the view, opacity above 0
    pub visible: bool,
    pub clip: bool,
    pub has_mask: bool,
    /// no adjustment, no style, its mask not being painted: just its pixels (through
    /// its mask), its opacity and its blend mode
    pub plain: bool,
}

/// The largest side a canvas can have (16K; the app may allow less: the graphics card).
pub const SIDE_LIMIT: u32 = 16384;

/// Most layers a drawing can ever have (a file with this many still opens whole); new
/// layers stop sooner, at [`Painter::layer_cap`]: what the memory budget holds.
pub const MAX_LAYERS: usize = 1000;
/// New layers are always allowed up to this many, whatever the budget.
pub const MIN_LAYER_CAP: usize = 32;
/// The memory budget when the app gives none (bytes).
pub const DEFAULT_MEMORY_BUDGET: u64 = 4 << 30;

static BUDGET: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(DEFAULT_MEMORY_BUDGET);

/// The memory budget every painter made from now on starts with (the app's share of the
/// computer's memory), bytes.
pub fn set_default_memory_budget(bytes: u64) {
    BUDGET.store(bytes.max(1 << 28), std::sync::atomic::Ordering::Relaxed);
}

/// How many layers a `width` × `height` drawing may have in `budget` bytes: each layer
/// counted as a quarter painted (tiles nobody painted cost nothing), from
/// [`MIN_LAYER_CAP`] to [`MAX_LAYERS`].
pub fn layer_cap_for(width: u32, height: u32, budget: u64) -> usize {
    // (a painted pixel is 8 bytes: 15-bit linear RGBA)
    let per = (width as u64 * height as u64 * 8 / 4).max(1);
    ((budget / per) as usize).clamp(MIN_LAYER_CAP, MAX_LAYERS)
}

/// One layer: its id, its properties and its pixels.
#[derive(Clone)]
pub struct Layer {
    pub id: u32,
    pub props: LayerProps,
    /// the pixels tools paint on: the colour, or the mask while editing it
    surface: UndoSurface,
    /// layer mask (white shows, black hides): holds the colour while editing the mask
    mask: Option<UndoSurface>,
    /// `surface` and `mask` are swapped: tools paint on the mask
    editing_mask: bool,
    /// the group this layer is in (0 = none); a group's layers are always next to each other
    group: u32,
    /// the drawing (animation cel) showing on this layer; 0 = none yet (the first
    /// change gives it one). Other drawings wait in [`Painter::cels`].
    drawing: u32,
    /// the layer as it shows with its style, kept up to date by `Painter::flush`
    styled: Option<Box<Styled>>,
}

/// A layer's pixels with its style drawn in (see [`style`]), and the style they're for.
#[derive(Clone)]
struct Styled {
    style: style::LayerStyle,
    tiles: TileMap,
    /// the drawing they're for
    drawing: u32,
    /// not styled whole here ([`Painter::set_defer_restyle`]): only what changed since is
    /// in `tiles`
    pending: bool,
}

/// Styling drawings as a layer styles its own ([`Painter::style_job`]), anywhere.
#[derive(Clone)]
pub struct StyleJob {
    pub style: style::LayerStyle,
    mask: Option<std::sync::Arc<TileMap>>,
    width: u32,
    height: u32,
}

impl std::fmt::Debug for StyleJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StyleJob")
            .field("style", &self.style)
            .field("masked", &self.mask.is_some())
            .finish()
    }
}

impl StyleJob {
    /// A drawing's tiles (as decoded, or the painter's) styled: what the layer shows for it.
    pub fn run<'a>(
        &self,
        tiles: impl IntoIterator<Item = ((i32, i32), &'a TilePixels)>,
    ) -> Vec<((i32, i32), Box<TilePixels>)> {
        let colour: TileMap = tiles.into_iter().map(|(k, t)| (k, Box::new(*t))).collect();
        style::render_all(
            &colour,
            self.mask.as_deref(),
            &self.style,
            self.width,
            self.height,
        )
        .into_iter()
        .collect()
    }
}

/// A layer group. Pass-through (no `blend`): its visibility and opacity apply to each of
/// its layers, which blend with what's under the group as they would outside it. With a
/// blend mode, its layers are put together on their own first, and that blends with
/// what's under it at the group's opacity (S18-T39). Groups nest: `parent` is the group
/// it's in (0: none).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub parent: u32,
    pub blend: Option<Blend>,
}

impl Layer {
    /// The group it's in (0: none).
    pub fn group(&self) -> u32 {
        self.group
    }

    fn new(id: u32, props: LayerProps) -> Self {
        Self {
            id,
            props,
            surface: UndoSurface::default(),
            mask: None,
            editing_mask: false,
            group: 0,
            drawing: 0,
            styled: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.colour().tiles.is_empty()
    }

    pub fn has_mask(&self) -> bool {
        self.mask.is_some()
    }

    fn colour(&self) -> &UndoSurface {
        match (&self.mask, self.editing_mask) {
            (Some(m), true) => m,
            _ => &self.surface,
        }
    }

    fn colour_mut(&mut self) -> &mut UndoSurface {
        match (&mut self.mask, self.editing_mask) {
            (Some(m), true) => m,
            _ => &mut self.surface,
        }
    }

    fn mask_surface(&self) -> Option<&UndoSurface> {
        if self.editing_mask {
            Some(&self.surface)
        } else {
            self.mask.as_ref()
        }
    }

    /// Point the tools at the mask (or back at the colour).
    fn set_editing(&mut self, on: bool) {
        if on != self.editing_mask
            && let Some(m) = self.mask.as_mut()
        {
            std::mem::swap(&mut self.surface, m);
            self.editing_mask = on;
        }
    }
}

/// Colour tiles with a mask applied (premultiplied, so every channel scales).
pub(crate) fn bake(colour: &TileMap, mask: Option<&TileMap>) -> TileMap {
    let Some(mask) = mask else {
        return colour.clone();
    };
    colour
        .iter()
        .map(|(k, t)| {
            let mut t = t.clone();
            if let Some(m) = mask.get(k) {
                for (row, mrow) in t.iter_mut().zip(m.iter()) {
                    for (p, mp) in row.iter_mut().zip(mrow.iter()) {
                        let v = mask_value(*mp);
                        for c in p.iter_mut() {
                            *c = (*c as f32 * v).round() as u16;
                        }
                    }
                }
            }
            (*k, t)
        })
        .collect()
}

impl Clone for UndoSurface {
    fn clone(&self) -> Self {
        Self {
            tiles: self.tiles.clone(),
            wanted: None,
            recording: None,
            dirty: HashSet::new(),
            touched: HashSet::new(),
            style: None,
            clone: None,
            only: None,
            fixed_sampling: false,
            span: None,
            dab_no: 0,
            probe: None,
            taper: None,
            dab_before: Vec::new(),
            heading: None,
            pressure: 0.5,
            record: None,
            gpu: None,
            gpu_sent: 0,
            gpu_landed: HashMap::new(),
            gpu_kept: HashSet::new(),
            gpu_sends: 0,
            gpu_touch: HashMap::new(),
            gpu_before_sent: HashSet::new(),
            pick_next: None,
            pen: 0,
            blend: None,
        }
    }
}

/// A transform in progress: the lifted pixels float above the rest of the layer.
struct TransformSession {
    layer: u32,
    /// the layer's tiles before the transform (for cancel / undo)
    original: TileMap,
    /// the layer without the lifted pixels
    base: TileMap,
    /// the lifted pixels (premultiplied), `fw`×`fh` from canvas (fx0, fy0)
    float: Vec<[u16; 4]>,
    fx0: i64,
    fy0: i64,
    fw: usize,
    fh: usize,
    /// destination box drawn by the last preview (to repaint it next time)
    last: Option<(i64, i64, i64, i64)>,
    /// current projective matrix, row-major: dest = (h0 x + h1 y + h2, h3 x + h4 y + h5) / (h6 x + h7 y + h8)
    m: [f32; 9],
    /// after a warp: the box (inclusive) and which of its pixels the lifted paint
    /// now covers, row by row (the selection follows it)
    cover: Option<(PixelBox, Vec<bool>)>,
    /// lifted strokes (see `lines_lift_begin`): `original` and `base` stay empty and
    /// each tile is kept here as it was the first time the float reaches it (None:
    /// there was none), so only the tiles a drag passes over are copied
    under: Option<HashMap<TileKey, Option<Box<TilePixels>>>>,
}

/// A box of canvas pixels: (x0, y0, x1, y1), inclusive.
type PixelBox = (i64, i64, i64, i64);

/// Part of a transform drawn with one projective map (see `render_float`).
#[derive(Clone)]
struct Piece {
    /// destination → source
    inv: [f32; 9],
    /// destination box it may draw in (canvas px, inclusive)
    bbox: (i64, i64, i64, i64),
    /// source rectangle it owns (canvas px)
    src: (f32, f32, f32, f32),
}

/// Mirror / rotation copies of every stroke, about (cx, cy).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SymmetryMode {
    Vertical,
    Horizontal,
    Quadrant,
    /// `n` parts round the centre (2–32; even when mirrored)
    Radial(u32),
}

/// The most parts radial symmetry makes.
pub const MOST_RADIAL: u32 = 32;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Symmetry {
    pub mode: SymmetryMode,
    pub cx: f32,
    pub cy: f32,
    /// the axis turned by this much (radians, clockwise on the canvas)
    pub angle: f32,
    /// copies turned round the centre instead of mirrored (radial: no mirrored parts in
    /// between, as a kaleidoscope has; vertical / horizontal: turned half round)
    pub rotational: bool,
}

impl Symmetry {
    /// Plain mirrors or turns about (cx, cy), the axis upright.
    pub fn new(mode: SymmetryMode, cx: f32, cy: f32) -> Symmetry {
        Symmetry {
            mode,
            cx,
            cy,
            angle: 0.0,
            rotational: matches!(mode, SymmetryMode::Radial(_)),
        }
    }

    /// How many parts radial symmetry makes (even when mirrored: each turned part has its
    /// mirror beside it).
    pub fn radial_parts(n: u32, rotational: bool) -> u32 {
        let n = n.clamp(2, MOST_RADIAL);
        if rotational {
            n
        } else {
            (n + n % 2).min(MOST_RADIAL)
        }
    }

    /// Where the copies of point (x, y) go (not including (x, y) itself).
    ///
    /// After ProCraft's `Guide::copies` (github.com/bearcraft-studios/procraft,
    /// `crates/engine/src/guide.rs`, MIT OR Apache-2.0, © the ProCraft authors).
    pub fn copies(&self, x: f32, y: f32) -> Vec<(f32, f32)> {
        use std::f32::consts::{PI, TAU};
        let (cx, cy) = (self.cx, self.cy);
        let turn = |a: f32| {
            let (dx, dy) = (x - cx, y - cy);
            (
                cx + dx * a.cos() - dy * a.sin(),
                cy + dx * a.sin() + dy * a.cos(),
            )
        };
        // mirrored across the line through the centre at angle `a`
        let mirror = |a: f32| {
            let (dx, dy) = (x - cx, y - cy);
            let (s, c) = ((2.0 * a).sin(), (2.0 * a).cos());
            (cx + dx * c + dy * s, cy + dx * s - dy * c)
        };
        // (the plain mirrors, upright: exactly as they always were, in the same order, so
        // strokes saved with them replay the same)
        if self.angle == 0.0 {
            match (self.mode, self.rotational) {
                (SymmetryMode::Vertical, false) => return vec![(2.0 * cx - x, y)],
                (SymmetryMode::Horizontal, false) => return vec![(x, 2.0 * cy - y)],
                (SymmetryMode::Quadrant, false) => {
                    return vec![
                        (2.0 * cx - x, y),
                        (x, 2.0 * cy - y),
                        (2.0 * cx - x, 2.0 * cy - y),
                    ];
                }
                _ => {}
            }
        }
        let base = self.angle;
        let (count, axis) = match self.mode {
            SymmetryMode::Vertical => (2, base + PI / 2.0),
            SymmetryMode::Horizontal => (2, base),
            SymmetryMode::Quadrant => (4, base),
            // (radial's lines start pointing up, as its spokes are drawn: the first mirror
            // line of a 2-part kaleidoscope is upright)
            SymmetryMode::Radial(n) => (
                Self::radial_parts(n, self.rotational) as usize,
                base - PI / 2.0,
            ),
        };
        if self.rotational || count > 2 {
            // turned copies; mirrored ones in between (a kaleidoscope) unless only turning
            let step = TAU / count as f32;
            return (1..count)
                .map(|k| {
                    // (k·τ/n, as turned copies always were: the same to the last bit)
                    let a = k as f32 * TAU / count as f32;
                    if self.rotational || k % 2 == 0 {
                        turn(a)
                    } else {
                        // the kth part round is the stroke's mirror across the line
                        // (k + 1) / 2 parts round
                        mirror(axis + (a + step) / 2.0)
                    }
                })
                .collect();
        }
        vec![mirror(axis)]
    }
}

/// One undoable change. Applying an edit returns its inverse.
// (a layer's settings, with its style's inner effects, are the biggest; the history is a
// few hundred of these at most)
#[allow(clippy::large_enum_variant)]
enum Edit {
    /// Swap tiles of one layer (strokes, clearing, merging).
    Tiles {
        layer: u32,
        snap: Snapshot,
        /// the tiles are the layer's mask, not its colour
        mask: bool,
        /// the drawing (animation cel) the colour tiles belong to; 0 = not tagged yet
        /// ([`Painter::push_undo`] tags it with the layer's drawing)
        drawing: u32,
    },
    /// Replace the whole group list (add / remove / change a group).
    Groups(Vec<Group>),
    /// Put a layer in a group (0 = none).
    Member {
        layer: u32,
        group: u32,
    },
    /// Swap a layer's mask (add / delete one).
    SetMask {
        layer: u32,
        mask: Option<Box<UndoSurface>>,
    },
    Insert {
        index: usize,
        layer: Box<Layer>,
    },
    Remove {
        index: usize,
    },
    Move {
        from: usize,
        to: usize,
    },
    Props {
        layer: u32,
        props: LayerProps,
    },
    /// A new canvas size: every drawing's tiles (by drawing id, wherever it is: showing
    /// on a layer or kept), every layer's mask (by layer id) and text layers'
    /// descriptions (their boxes move with the canvas).
    Canvas {
        width: u32,
        height: u32,
        drawings: Vec<(u32, TileMap)>,
        masks: Vec<(u32, TileMap)>,
        texts: Vec<(u32, String)>,
        /// editable strokes' bases (see [`lines`]), by drawing
        bases: Vec<(u32, lines::Base)>,
        /// drawings kept as they were outside the engine (the app's frame store): each
        /// drawing and the id its other size is kept under. Undo and redo swap the two
        /// (the app swaps them in the store; here, the copies the engine holds).
        swaps: Vec<(u32, u32)>,
        /// a change of colour space (the same size, every colour converted), not of size:
        /// the space it goes from and to (each way its own, so a space said in between with
        /// [`Painter::set_space`] doesn't confuse undo)
        colours: Option<(colour::Space, colour::Space)>,
    },
    /// Swap entries of a drawing's base (the pixels under its editable strokes; see
    /// [`lines`]): `None` = the entry wasn't there.
    Base {
        drawing: u32,
        snap: lines::BaseSnap,
    },
    Batch(Vec<Edit>),
    /// A step of the app's own (the animation timeline changed): no pixels, just its
    /// place in the history, so undo and redo come back to the app in order.
    Note(u32),
    /// Swap the selection (packed: none = nothing selected). Every change of the selection
    /// is one ([`Painter::note_selection`]).
    Selection(Option<PackedMask>),
}

/// What a liquify stroke does (Procreate's Liquify modes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LiquifyMode {
    /// pushes the paint the way the pen moves
    #[default]
    Push,
    /// turns the paint round the pen, anticlockwise
    TwirlLeft,
    /// turns it clockwise
    TwirlRight,
    /// draws the paint in toward the pen
    Pinch,
    /// pushes it out from the pen
    Expand,
    /// breaks it into jagged shards
    Crystals,
    /// draws it in toward the line the pen moves along
    Edge,
    /// paints back toward the layer as liquify first found it
    Reconstruct,
}

impl LiquifyMode {
    /// A mode by its name as the apps pass it ("push", "twirl-left", …).
    pub fn from_name(name: &str) -> Option<LiquifyMode> {
        Some(match name {
            "push" => LiquifyMode::Push,
            "twirl-left" => LiquifyMode::TwirlLeft,
            "twirl-right" => LiquifyMode::TwirlRight,
            "pinch" => LiquifyMode::Pinch,
            "expand" => LiquifyMode::Expand,
            "crystals" => LiquifyMode::Crystals,
            "edge" => LiquifyMode::Edge,
            "reconstruct" => LiquifyMode::Reconstruct,
            _ => return None,
        })
    }
}

/// 0–1 from two numbers and a seed (the same in, the same out): crystals' shards.
fn liquify_hash(a: u32, b: u32, seed: u32) -> f32 {
    let mut h = a
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(b.wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h as f32 / u32::MAX as f32
}

/// The canvas: a stack of layers (bottom → top) over white paper, the
/// in-flight stroke, history, and an RGBA8 (sRGB) output buffer.
pub struct Painter {
    /// the colour space the pixels' numbers are in (the project's; a "Colours" step
    /// changes it, and undo changes it back)
    space: colour::Space,
    layers: Vec<Layer>,
    active: u32,
    next_id: u32,
    groups: Vec<Group>,
    next_group: u32,
    state: BrushState,
    /// strokes from other people (shared canvases), drawn alongside the local
    /// one: key → (layer id, brush state). Never in the undo history.
    remote: HashMap<u32, (u32, BrushState)>,
    /// drawings' tiles changed by recorded edits (strokes, fills, undo…) since last taken,
    /// when asked to keep track ([`Painter::track_edits`]): what drawing together sends
    edited: Option<HashMap<u32, HashSet<TileKey>>>,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// undo steps kept (the oldest go past it)
    undo_limit: usize,
    /// the memory the layers may take (bytes): what [`Painter::layer_cap`] goes by
    memory_budget: u64,
    /// The oldest step the last one pushed out (kept back in if those two are joined, so a
    /// step done in two parts doesn't cost one more).
    dropped: Option<Edit>,
    /// counts changes to the history (new edits, undo, redo)
    edits: u64,
    /// the last selection fill, while it's still the latest edit (`edits` then)
    sel_fill_at: Option<u64>,
    /// drawings (animation cels) that aren't showing on their layer right now
    cels: Cels,
    /// tiles that may have changed since a save last asked ([`Painter::take_since_save`]):
    /// those of drawings showing, by drawing
    since_save: HashSet<(u32, TileKey)>,
    next_drawing: u32,
    /// the layer the current stroke paints on
    stroking: Option<u32>,
    /// alpha-locked strokes paint with a copy of the brush that has lock_alpha on
    stroke_brush: Option<Brush>,
    alpha_lock_stroke: bool,
    /// tiles to recomposite (structural changes); strokes use each surface's own set
    dirty: HashSet<TileKey>,
    /// styled layers' styled tiles made again since the last `take_changes`
    styled_changes: Vec<(u32, Vec<TileKey>)>,
    /// a layer showing another drawing isn't styled whole here: the app does it elsewhere
    defer_restyle: bool,
    /// tiles a compositor of the app's own took ([`Painter::take_changes`]) that this
    /// picture (`rgba`) hasn't been composited for yet: `flush` does them too
    stale: HashSet<TileKey>,
    /// layers the view leaves out (an app's "show one stage"): not part of the document,
    /// never an undo step; they show and take paint as hidden layers do
    view_hidden: HashSet<u32>,
    /// the selection: 255 = selected, per canvas pixel (None = no selection)
    selection: Option<Vec<u8>>,
    /// the selection as the history last has it ([`Painter::note_selection`]), and the
    /// last one let go of (Reselect)
    sel_mark: Option<Vec<u8>>,
    last_selection: Option<Vec<u8>>,
    /// an adjustment / gradient being previewed: (layer, its tiles before)
    adjusting: Option<(u32, TileMap)>,
    /// which adjust session this is (a preview made for another is left), and its original
    /// shared with other threads ([`Painter::adjust_source`])
    adjust_session: u64,
    adjust_src: Option<AdjustSource>,
    /// a transform in progress (see `transform_begin`)
    transform: Option<Box<TransformSession>>,
    /// the other layers a transform carries along (picked together, or a group's): each
    /// lifted the same way and moved by the same map ([`Painter::transform_begin_layers`])
    transform_more: Vec<TransformSession>,
    /// a liquify stroke in progress: (layer, its tiles before the stroke)
    liquify: Option<(u32, TileMap)>,
    /// the liquify mode and its distortion and momentum (see `set_liquify_mode`)
    liquify_mode: (LiquifyMode, f32, f32),
    /// the layer as liquify first found it (Reconstruct paints back toward it): (layer,
    /// tiles), until `liquify_reset_base`
    liquify_base: Option<(u32, TileMap)>,
    /// the stroke's last dab (x, y, dx, dy, radius, strength), for momentum
    liquify_last: Option<[f32; 6]>,
    /// symmetry: every stroke is also drawn mirrored / rotated (see `set_symmetry`)
    symmetry: Option<Symmetry>,
    /// wrap-around (Krita's W): paint that goes off one edge comes in at the other, so the
    /// canvas tiles seamlessly (see `set_wrap`)
    wrap: bool,
    /// transforms take the nearest pixel (pixel art: `pixel::set_nearest`)
    nearest: bool,
    /// brush states for the mirrored copies of the current stroke
    sym_states: Vec<BrushState>,
    /// how the next strokes are split into strands (see `set_strands`; None: they aren't)
    strands: Option<strands::Strands>,
    /// the next dab style's grain movement (`set_grain_more`)
    grain_more: texture::GrainMore,
    /// the current stroke in strands: the stroke, then its symmetry copies (empty: plain)
    strand_pens: Vec<strands::StrandPen>,
    /// how the next strokes settle as watercolour (see `set_wash`; None: they don't)
    wash: Option<wash::Wash>,
    /// the blend mode the next strokes paint in (see `set_paint_blend`)
    paint_blend: Blend,
    /// the next strokes glaze: painted whole into a buffer of their own, then laid over
    /// the layer at this opacity (so a stroke doesn't build up where it crosses itself);
    /// for the next stroke only: it's back to None when a stroke ends or is cancelled
    glaze: Option<f32>,
    /// the next stroke's dual brush: a second brush and how it combines (next stroke only)
    dual_next: Option<(Brush, DualMode)>,
    /// how the pen meets the brush beyond its points (zoom, twist, a second colour)
    feel: Feel,
    /// the current stroke paints in a blend mode (decided at its first sample)
    blend_stroke: bool,
    /// the next strokes are stamps (see `set_stamp`)
    stamp: bool,
    /// the GPU stroke ending now has its last tiles from the GPU later
    /// ([`Painter::set_gpu_end_later`])
    gpu_end_later: bool,
    /// the GPU stroke that ended with its last tiles to come: its layer, and whether it was
    /// on the layer's mask ([`Painter::gpu_land_late`] puts them there whatever is edited
    /// by then), and the drawing it showed (its colour tiles go to that drawing, wherever
    /// it is by then)
    gpu_late: Option<(u32, bool, u32)>,
    /// GPU strokes' paint off the canvas, being painted aside ([`Painter::land_off_canvas`]):
    /// the layer, whether on its mask, the work
    #[allow(clippy::type_complexity)]
    off_late: Vec<(
        u32,
        bool,
        std::thread::JoinHandle<Vec<(TileKey, Option<Box<TilePixels>>)>>,
    )>,
    /// tips turn with the pen's heading, this many degrees off it (see `set_tip_heading`)
    tip_heading: Option<f32>,
    /// the current stroke's last point, per pen (the stroke, then its symmetry copies)
    pen_last: Vec<PenLast>,
    /// the current stamp stroke's first point
    stamp_from: Option<(f32, f32)>,
    /// where the current stamp stroke's pen is now (the stamp goes down once, at the end:
    /// redrawing a big textured dab at every pen sample froze the app)
    stamp_to: Option<(f32, f32)>,
    /// grain / tip pictures by id (see `set_texture`)
    textures: HashMap<u32, std::sync::Arc<texture::Gray>>,
    /// how the next strokes are textured (see `set_dab_style`)
    style: Option<std::sync::Arc<texture::DabStyle>>,
    /// an adjustment layer being changed live: (layer, its settings before)
    adjust_layer_before: Option<(u32, LayerProps)>,
    /// text being typed on a text layer (see `text_begin`)
    text_editing: Option<text::TextEdit>,
    /// a quick mask under way (see [`quick_mask`])
    quick_mask: Option<quick_mask::QuickMask>,
    /// a fill layer's settings being changed live
    fill_editing: Option<fill::FillEdit>,
    /// a shape layer being changed live
    shape_editing: Option<shape::ShapeEdit>,
    /// the current stroke is a line stroke (see `begin_line_stroke`)
    line_stroke: bool,
    /// line strokes being redrawn into a scratch surface (see `lines_begin`)
    line_redraw: Option<Box<lines::Redraw>>,
    /// a line edit not in the history yet: (layer, its tiles before; see `lines_commit`)
    line_pending: Option<lines::Pending>,
    /// the last transform kept, for its editable strokes to follow (see `lines`)
    xf_stash: Option<Box<lines::XfStash>>,
    /// strokes lifted to slide as pixels while they're dragged (see `lines_lift_begin`)
    line_lift: Option<Box<TransformSession>>,
    /// editable strokes on plain layers: per drawing, the pixels under them (see [`lines`])
    bases: HashMap<u32, lines::Base>,
    /// base tiles other paint changed (their strokes must become plain pixels): the app
    /// takes them with `take_tainted`
    tainted: Vec<(u32, Vec<TileKey>)>,
    /// a fill going on: paint landing on editable strokes' bases goes into the base (the
    /// strokes stay editable) instead of making them plain pixels
    fold_into_base: bool,
    /// base tiles changed since the app last asked (drawing together sends them)
    base_changed: HashMap<u32, HashSet<TileKey>>,
    /// strokes the GPU can paint are left to it (see [`gpu_dabs`]); whether this stroke's
    /// been looked at for that yet
    gpu_strokes: bool,
    gpu_decided: bool,
    /// why the stroke in progress (or the last) is painted here, not on the GPU (#960):
    /// None, the GPU's (or not looked at yet)
    cpu_why: Option<&'static str>,
    /// "Colour inside the lines": the shape the stroke started in, from the reference
    /// layers' lines (255 inside, plus a ring grown under the lines); paint outside it is
    /// taken back as a selection's is. Only for the stroke it was set for.
    stroke_inside: Option<Vec<u8>>,
    /// a stroke held in a feathered selection: whether it is (worked out once a stroke),
    /// the stroke painted whole where it reached (None: nothing there), and, while a stretch
    /// is painted over that, the held-in tiles set aside ([`Painter::clip_to_selection`])
    feathered: Option<bool>,
    whole: HashMap<TileKey, Option<Box<TilePixels>>>,
    held_aside: Vec<(TileKey, Option<Box<TilePixels>>)>,
    /// the GPU smudges too
    gpu_smudge: bool,
    /// a sketchbook (no edges): tiles anywhere are composited on asking
    /// ([`Painter::tile_picture`]), and every tile changed is noted for the app
    /// ([`Painter::take_changed_keys`]); the painter's own picture only covers its canvas
    unbounded: bool,
    /// the GPU makes the styled look of the layer the GPU stroke in progress is on (its
    /// stroke, shadow and glow): its tiles aren't read back batch by batch for the painter
    /// to restyle ([`Painter::set_gpu_styling`])
    gpu_styling: bool,
    changed_keys: HashSet<TileKey>,
}

impl Painter {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            space: colour::Space::Srgb,
            layers: vec![Layer::new(1, LayerProps::named("Layer 1"))],
            active: 1,
            next_id: 2,
            groups: Vec::new(),
            next_group: 1,
            state: BrushState::default(),
            remote: HashMap::new(),
            edited: None,
            width,
            height,
            rgba: vec![255; (width * height * 4) as usize],
            undo: Vec::new(),
            redo: Vec::new(),
            undo_limit: UNDO_LIMIT,
            memory_budget: BUDGET.load(std::sync::atomic::Ordering::Relaxed),
            dropped: None,
            edits: 0,
            sel_fill_at: None,
            cels: Cels::default(),
            since_save: HashSet::new(),
            next_drawing: 1,
            stroking: None,
            stroke_brush: None,
            alpha_lock_stroke: false,
            dirty: HashSet::new(),
            styled_changes: Vec::new(),
            defer_restyle: false,
            stale: HashSet::new(),
            view_hidden: HashSet::new(),
            selection: None,
            sel_mark: None,
            last_selection: None,
            adjusting: None,
            adjust_session: 0,
            adjust_src: None,
            transform: None,
            transform_more: Vec::new(),
            liquify: None,
            liquify_mode: (LiquifyMode::Push, 0.0, 0.0),
            liquify_base: None,
            liquify_last: None,
            symmetry: None,
            wrap: false,
            nearest: false,
            sym_states: Vec::new(),
            strands: None,
            grain_more: texture::GrainMore::default(),
            strand_pens: Vec::new(),
            wash: None,
            paint_blend: Blend::Normal,
            glaze: None,
            dual_next: None,
            feel: Feel::default(),
            blend_stroke: false,
            stamp: false,
            stamp_from: None,
            gpu_end_later: false,
            gpu_late: None,
            off_late: Vec::new(),
            stamp_to: None,
            tip_heading: None,
            pen_last: Vec::new(),
            textures: HashMap::new(),
            style: None,
            adjust_layer_before: None,
            text_editing: None,
            quick_mask: None,
            fill_editing: None,
            shape_editing: None,
            line_stroke: false,
            line_redraw: None,
            line_pending: None,
            xf_stash: None,
            line_lift: None,
            bases: HashMap::new(),
            tainted: Vec::new(),
            fold_into_base: false,
            base_changed: HashMap::new(),
            gpu_strokes: false,
            gpu_decided: false,
            cpu_why: None,
            stroke_inside: None,
            feathered: None,
            whole: HashMap::new(),
            held_aside: Vec::new(),
            gpu_smudge: true,
            unbounded: false,
            gpu_styling: false,
            changed_keys: HashSet::new(),
        }
    }

    // ---- a sketchbook: no edges --------------------------------------------------

    /// A sketchbook's painter: it paints anywhere (its canvas is only where its own picture
    /// is kept) and notes every tile that changes, for the app's own picture of the whole.
    pub fn set_unbounded(&mut self, on: bool) {
        self.unbounded = on;
        self.changed_keys.clear();
    }

    pub fn unbounded(&self) -> bool {
        self.unbounded
    }

    /// The tiles changed (any layer, any place) since last asked; [`Painter::flush`] finds
    /// them, so call it first.
    pub fn take_changed_keys(&mut self) -> Vec<(i32, i32)> {
        self.changed_keys.drain().collect()
    }

    /// Layer `id`'s pixels replaced by `tiles` wherever they are (a sketchbook's layer taken
    /// from another branch): every tile it had that isn't among them goes. One undo step.
    /// False if nothing changed, or the layer isn't there or is locked.
    pub fn replace_layer_tiles(&mut self, id: u32, tiles: Vec<((i32, i32), DecodedTile)>) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(li) = self.index_of(id) else {
            return false;
        };
        if self.layers[li].props.locked {
            return false;
        }
        let now = &self.layers[li].surface.tiles;
        let mut snap = Snapshot::new();
        let new: HashMap<TileKey, Box<TilePixels>> =
            tiles.into_iter().map(|(k, t)| (k, t.0)).collect();
        for (k, t) in &new {
            if now.get(k) != Some(t) {
                snap.insert(*k, Some(t.clone()));
            }
        }
        for k in now.keys() {
            if !new.contains_key(k) {
                snap.insert(*k, None);
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: id,
            mask: false,
            snap,
        });
        true
    }

    /// Pixels laid on layer `id` anywhere (a sketchbook's area put back): straight sRGB RGBA8,
    /// `w` × `h`, with its top left at document place (`x0`, `y0`), in place of what's there
    /// (see-through pixels clear it); everything outside the area stays. One undo step.
    /// False if nothing changed, the layer isn't there or is locked, or the size is wrong.
    pub fn put_area(&mut self, id: u32, x0: i64, y0: i64, w: u32, h: u32, rgba: &[u8]) -> bool {
        if rgba.len() != (w as usize) * (h as usize) * 4 || w == 0 || h == 0 || !self.idle() {
            return false;
        }
        let Some(li) = self.index_of(id) else {
            return false;
        };
        if self.layers[li].props.locked {
            return false;
        }
        let ts = TILE_SIZE as i64;
        let (tx0, ty0) = (x0.div_euclid(ts), y0.div_euclid(ts));
        let (tx1, ty1) = (
            (x0 + w as i64 - 1).div_euclid(ts),
            (y0 + h as i64 - 1).div_euclid(ts),
        );
        let mut snap = Snapshot::new();
        let l = &self.layers[li];
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let key = (tx as i32, ty as i32);
                let mut tile = l
                    .surface
                    .tiles
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(empty_tile);
                let mut changed = false;
                for py in 0..ts {
                    let y = ty * ts + py - y0;
                    if y < 0 || y >= h as i64 {
                        continue;
                    }
                    for px in 0..ts {
                        let x = tx * ts + px - x0;
                        if x < 0 || x >= w as i64 {
                            continue;
                        }
                        let i = ((y * w as i64 + x) * 4) as usize;
                        let a = rgba[i + 3] as f32 / 255.0;
                        let out = if rgba[i + 3] == 0 {
                            [0; 4]
                        } else {
                            premul_fix15(
                                [
                                    rgba[i] as f32 / 255.0,
                                    rgba[i + 1] as f32 / 255.0,
                                    rgba[i + 2] as f32 / 255.0,
                                ],
                                a,
                            )
                        };
                        let d = &mut tile[py as usize][px as usize];
                        if *d != out {
                            *d = out;
                            changed = true;
                        }
                    }
                }
                if changed {
                    // (cleared whole: no tile kept there at all)
                    let empty = tile.iter().all(|row| row.iter().all(|p| p[3] == 0));
                    snap.insert(key, (!empty).then_some(tile));
                }
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: id,
            mask: false,
            snap,
        });
        true
    }

    /// Every place where some layer has paint (a sketchbook's whole picture).
    pub fn painted_keys(&self) -> Vec<(i32, i32)> {
        let mut all: HashSet<TileKey> = HashSet::new();
        for l in &self.layers {
            all.extend(l.colour().tiles.keys().copied());
        }
        all.into_iter().collect()
    }

    /// The tile at `key` as every layer composes it (blend modes, masks, groups, styles as
    /// the canvas shows them) over white paper, straight RGBA8, wherever it is; None: no
    /// layer has paint there.
    pub fn tile_picture(&self, key: (i32, i32)) -> Option<Vec<u8>> {
        if !self
            .layers
            .iter()
            .any(|l| l.colour().tiles.contains_key(&key))
        {
            return None;
        }
        let t =
            self.composite_tile_on(key, None, None, [1.0; 3], &self.view_hidden, false, None)?;
        let mut out = vec![255u8; TILE_SIZE * TILE_SIZE * 4];
        let tw = (t.x1 - t.x0) as usize;
        for (row, y) in (t.y0..t.y1).enumerate() {
            for (i, px) in t.px[row * tw..(row + 1) * tw].iter().enumerate() {
                let (lx, ly) = (
                    (t.x0 - key.0 * TILE_SIZE as i32) as usize + i,
                    (y - key.1 * TILE_SIZE as i32) as usize,
                );
                let o = (ly * TILE_SIZE + lx) * 4;
                out[o..o + 3].copy_from_slice(px);
            }
        }
        Some(out)
    }

    // ---- brush textures -------------------------------------------------

    /// Store a grey picture (255 = paint) as texture `id` for grain, tips and
    /// dual brushes. An empty picture removes it.
    pub fn set_texture(&mut self, id: u32, w: u32, h: u32, px: Vec<u8>) -> bool {
        match texture::Gray::new(w, h, px) {
            Some(g) => {
                self.textures.insert(id, std::sync::Arc::new(g));
                true
            }
            None => {
                self.textures.remove(&id);
                false
            }
        }
    }

    /// Texture the next strokes: grain (texture id, canvas px per texel,
    /// strength 0–1), tip picture, and dual brush (tip, size and scatter as
    /// fractions of the brush radius, stamps per dab). Id 0 = none.
    #[allow(clippy::too_many_arguments)]
    pub fn set_dab_style(
        &mut self,
        grain: u32,
        grain_scale: f32,
        grain_strength: f32,
        tip: u32,
        dual: u32,
        dual_size: f32,
        dual_scatter: f32,
        dual_count: u32,
    ) {
        let tex = |id: u32| self.textures.get(&id).cloned();
        let style = texture::DabStyle {
            grain: tex(grain)
                .filter(|_| grain_strength > 0.0)
                .map(|t| texture::Grain {
                    tex: t,
                    scale: grain_scale,
                    strength: grain_strength,
                    more: self.grain_more,
                }),
            tip: tex(tip),
            dual: tex(dual).map(|t| texture::Dual {
                tip: t,
                size: dual_size.clamp(0.05, 2.0),
                scatter: dual_scatter.clamp(0.0, 2.0),
                count: dual_count.clamp(1, 12),
            }),
            stamp: false,
            heading: None,
        };
        self.style = (!style.is_plain()).then(|| std::sync::Arc::new(style));
    }

    /// How the next `set_dab_style`'s grain moves and varies (S18-T18): set before it.
    pub fn set_grain_more(&mut self, more: texture::GrainMore) {
        self.grain_more = more;
    }

    /// Paint the next strokes as `count` strands (fewer than 2: plain strokes): see
    /// [`strands`]. `spread` is the bundle's width as a multiple of the brush's radius,
    /// `wobble` and `taper` 0–1.
    pub fn set_strands(&mut self, count: u32, spread: f32, wobble: f32, taper: f32) {
        self.strands = strands::Strands::new(count, spread, wobble, taper);
    }

    /// Paint the next strokes with another engine (see [`engines`]; None: as the strand
    /// settings say). Set after [`Painter::set_strands`], which it takes the place of.
    pub fn set_engine(&mut self, engine: Option<engines::Engine>) {
        if let Some(e) = engine {
            self.strands = Some(strands::Strands::engine(e));
        } else if self.strands.is_some_and(|s| s.engine.is_some()) {
            self.strands = None;
        }
    }

    /// Settle the next strokes as watercolour (see [`wash`]): wet edge, bleed and
    /// granulation, each 0–1 (all 0: plain strokes). Line strokes don't settle (their
    /// redraws couldn't do it the same way).
    pub fn set_wash(&mut self, edge: f32, bleed: f32, granulation: f32) {
        self.wash = wash::Wash::new(edge, bleed, granulation);
        if self.wash.is_some() {
            wash::warm();
        }
    }

    /// Paint the next strokes in a blend mode (Photoshop's and Procreate's brush modes):
    /// each stroke is laid over the layer as it was before it, in the mode, as a layer in
    /// that mode would be (a Color stroke recolours what's there; on empty pixels it's
    /// plain paint). The stroke's own dabs build up as usual. Normal paints as ever. Not
    /// for the eraser, watercolour, clone or editable line strokes, nor a mask (they paint
    /// as Normal), and such a stroke is painted on the CPU.
    pub fn set_paint_blend(&mut self, blend: Blend) {
        self.paint_blend = blend;
    }

    /// The next strokes glaze at `cap` opacity (0–1), or build up (None): a glaze is
    /// painted whole into a buffer of its own and laid over the layer at `cap`, so it stays
    /// one even opacity where it crosses itself.
    pub fn set_glaze(&mut self, cap: Option<f32>) {
        self.glaze = cap.map(|c| c.clamp(0.0, 1.0));
    }

    /// The next stroke is a dual brush: `second` (a whole brush, with its own spacing and
    /// dynamics) is painted along the same points, and the stroke lands only as `mode`
    /// combines them. For the next stroke only (None: a plain stroke).
    pub fn set_dual_brush(&mut self, second: Option<(Brush, DualMode)>) {
        self.dual_next = second;
    }

    /// The opacity the next strokes glaze at (None: they build up).
    pub fn glaze(&self) -> Option<f32> {
        self.glaze
    }
    /// How the pen meets the brush from the next point on: the view's zoom (speeds on
    /// screen), the pen's twist, a second colour to blend towards.
    pub fn set_feel(&mut self, feel: Feel) {
        self.feel = feel;
    }

    /// The blend mode the next strokes paint in.
    pub fn paint_blend(&self) -> Blend {
        self.paint_blend
    }

    /// The wash the next strokes settle with (None: they don't).
    pub fn wash(&self) -> Option<wash::Wash> {
        self.wash
    }

    /// Paint the next strokes as stamps: a stroke puts down one dab (the brush's tip
    /// picture, whole) where it starts, at the brush's size; dragging sizes it (to the
    /// drag's length) and turns it (to the drag's direction). Not for line strokes.
    pub fn set_stamp(&mut self, on: bool) {
        self.stamp = on;
    }

    pub fn stamp(&self) -> bool {
        self.stamp
    }

    /// The stamp the current stroke puts down when the pen lifts, for showing it while the
    /// drag sizes and turns it: (x, y, radius, angle in degrees) for it and each of its
    /// symmetry copies; empty when not stamping. `radius` is the brush's own for a tap.
    pub fn stamp_preview(&self, brush: &Brush) -> Vec<[f32; 4]> {
        let (Some(from), Some(to)) = (self.stamp_from, self.stamp_to) else {
            return Vec::new();
        };
        let b = self.stroke_brush.as_ref().unwrap_or(brush);
        let r0 = b
            .get(BrushSetting::Radius)
            .base_value
            .exp()
            .clamp(0.2, 1000.0);
        std::iter::once((from, to))
            .chain(self.stamp_copies(from, to))
            .map(|(f, t)| {
                let (r, a) = stamp_geometry(f, t, r0);
                [f.0, f.1, r, a]
            })
            .collect()
    }

    fn stamp_copies(&self, from: (f32, f32), to: (f32, f32)) -> Vec<StampDrag> {
        self.copy_points(from.0, from.1)
            .into_iter()
            .zip(self.copy_points(to.0, to.1))
            .collect()
    }

    /// Turn the next strokes' tip pictures with the pen's heading, all the way round
    /// (`offset` degrees off it: 0 lays the picture's left–right along the stroke), so
    /// a picture that points one way keeps pointing ahead. None: as the dab's angle.
    pub fn set_tip_heading(&mut self, offset: Option<f32>) {
        self.tip_heading = offset.filter(|o| o.is_finite());
    }

    /// The strands the next strokes are painted in (None: plain strokes).
    pub fn strands(&self) -> Option<strands::Strands> {
        self.strands
    }

    /// Start the current stroke's strand pens (none without strands): the stroke's
    /// seeded `seed`, symmetry copy k `seed + k + 1`, as their brush states are.
    fn begin_strands(&mut self, seed: u32) {
        let copies = self.sym_states.len() as u32;
        self.strand_pens = match self.strands {
            Some(cfg) => (0..=copies)
                .map(|k| {
                    let s = if k == 0 { seed } else { seed.wrapping_add(k) };
                    strands::StrandPen::new(cfg, s)
                })
                .collect(),
            None => Vec::new(),
        };
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    // ---- layers -------------------------------------------------------

    /// Layers bottom → top.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    fn index_of(&self, id: u32) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    fn layer_mut(&mut self, id: u32) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    pub fn active_layer(&self) -> u32 {
        self.active
    }

    pub fn set_active_layer(&mut self, id: u32) -> bool {
        if self.stroking.is_some() || self.index_of(id).is_none() {
            return false;
        }
        if id != self.active && self.idle() {
            self.stop_mask_editing();
        }
        self.active = id;
        true
    }

    fn mark_layer(&mut self, idx: usize) {
        if self.layers[idx].props.adjust.is_some() {
            self.mark_all();
            return;
        }
        let l = &self.layers[idx];
        let mut keys: Vec<TileKey> = l.surface.tiles.keys().copied().collect();
        if let Some(m) = &l.mask {
            keys.extend(m.tiles.keys().copied());
        }
        // a style reaches beyond the paint
        if let Some(st) = &l.styled {
            keys.extend(st.tiles.keys().copied());
        }
        self.dirty.extend(keys);
    }

    /// Forget a layer's styled pixels (its mask or paint changed without the tiles
    /// saying so): `flush` draws them again.
    fn unstyle(&mut self, idx: usize) {
        if let Some(st) = self.layers[idx].styled.take() {
            self.dirty.extend(st.tiles.keys().copied());
        }
    }

    /// Bring every layer's styled pixels up to date: around the tiles that changed, or
    /// all of a layer whose style changed (or that has none kept yet).
    fn restyle(&mut self) {
        let last = (
            self.width.div_ceil(TILE_SIZE as u32) as i32 - 1,
            self.height.div_ceil(TILE_SIZE as u32) as i32 - 1,
        );
        // a transform or liquify changes its layer's tiles directly
        let busy = self
            .transform
            .as_ref()
            .map(|t| t.layer)
            .or(self.liquify.as_ref().map(|l| l.0));
        for i in 0..self.layers.len() {
            let l = &self.layers[i];
            let style = l.props.style;
            if !style.any() || l.props.adjust.is_some() {
                self.unstyle(i);
                continue;
            }
            let colour = &l.colour().tiles;
            let mask = l.mask_surface().map(|m| &m.tiles);
            let same_style = l.styled.as_ref().is_some_and(|st| st.style == style);
            let kept = same_style && l.styled.as_ref().is_some_and(|st| st.drawing == l.drawing);
            // another drawing showing, styled elsewhere (on other threads): left to the app
            if same_style && !kept && self.defer_restyle {
                let drawing = l.drawing;
                self.unstyle(i);
                self.layers[i].styled = Some(Box::new(Styled {
                    style,
                    tiles: TileMap::new(),
                    drawing,
                    pending: true,
                }));
                continue;
            }
            let mut changed: Vec<TileKey> = l.surface.dirty.iter().copied().collect();
            if let Some(m) = &l.mask {
                changed.extend(m.dirty.iter().copied());
            }
            if busy == Some(l.id) {
                changed.extend(self.dirty.iter().copied());
            }
            if kept && changed.is_empty() {
                continue;
            }
            let around: Vec<TileKey> = if kept {
                changed
            } else {
                colour.keys().copied().collect()
            };
            let r = style.reach_tiles();
            let span = around
                .iter()
                .fold(None, |b: Option<(i32, i32, i32, i32)>, &(x, y)| {
                    Some(b.map_or((x, y, x, y), |b| {
                        (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
                    }))
                });
            let span = span.map(|b| {
                (
                    (b.0 - r).max(0),
                    (b.1 - r).max(0),
                    (b.2 + r).min(last.0),
                    (b.3 + r).min(last.1),
                )
            });
            let fresh = span.map_or_else(TileMap::new, |b| {
                style::render(colour, mask, &style, b, (self.width, self.height))
            });
            if !kept {
                self.unstyle(i);
            }
            let drawing = self.layers[i].drawing;
            let id = self.layers[i].id;
            let st = self.layers[i].styled.get_or_insert_with(|| {
                Box::new(Styled {
                    style,
                    tiles: TileMap::new(),
                    drawing,
                    pending: false,
                })
            });
            st.drawing = drawing;
            let mut made: Vec<TileKey> = Vec::new();
            if let Some((x0, y0, x1, y1)) = span {
                let inside = |&(x, y): &TileKey| x >= x0 && x <= x1 && y >= y0 && y <= y1;
                let gone: Vec<TileKey> = st.tiles.keys().filter(|k| inside(k)).copied().collect();
                for k in gone {
                    st.tiles.remove(&k);
                    made.push(k);
                }
            }
            made.extend(fresh.keys().copied());
            // (an app compositing styled pixels of its own takes them from `Changes::styled`;
            // this picture composites them later)
            if self.defer_restyle {
                self.stale.extend(made.iter().copied());
            } else {
                self.dirty.extend(made.iter().copied());
            }
            st.tiles.extend(fresh);
            self.styled_changes.push((id, made));
        }
    }

    /// Recomposite every tile of the canvas.
    fn mark_all(&mut self) {
        let ts = TILE_SIZE as u32;
        let (tw, th) = (
            self.width.div_ceil(ts) as i32,
            self.height.div_ceil(ts) as i32,
        );
        for ty in 0..th {
            for tx in 0..tw {
                self.dirty.insert((tx, ty));
            }
        }
    }

    /// A layer's group's (visible, opacity); (true, 1) outside a group.
    fn group_of(&self, l: &Layer) -> (bool, f32) {
        self.chain(l.group)
            .iter()
            .fold((true, 1.0), |(v, o), g| (v && g.visible, o * g.opacity))
    }

    /// Group `gid` and the groups it's in, innermost first (a loop in a damaged file stops).
    fn chain(&self, gid: u32) -> Vec<&Group> {
        let mut out: Vec<&Group> = Vec::new();
        let mut at = gid;
        while at != 0 && out.len() < 64 {
            let Some(g) = self.groups.iter().find(|g| g.id == at) else {
                break;
            };
            if out.iter().any(|x| x.id == g.id) {
                break;
            }
            out.push(g);
            at = g.parent;
        }
        out
    }

    /// Whether any group puts its layers together on its own (a blend mode of its own): the
    /// GPU's compositor doesn't, so the painter composites then.
    pub fn has_isolated_groups(&self) -> bool {
        self.groups.iter().any(|g| g.blend.is_some())
    }

    /// Whether `gid` is `inside` or one of the groups in it.
    fn within(&self, gid: u32, inside: u32) -> bool {
        self.chain(gid).iter().any(|g| g.id == inside)
    }

    /// Give a group a blend mode of its own (`None`: pass-through again). One undo step.
    pub fn set_group_blend(&mut self, gid: u32, blend: Option<Blend>) -> bool {
        let Some(i) = self.groups.iter().position(|g| g.id == gid) else {
            return false;
        };
        if !self.idle() || self.groups[i].blend == blend {
            return false;
        }
        let mut list = self.groups.clone();
        list[i].blend = blend;
        self.perform(Edit::Groups(list));
        self.mark_all();
        true
    }

    /// Put group `gid` inside group `parent` (0: in no group): one undo step. Not into
    /// itself or a group within it.
    pub fn set_group_parent(&mut self, gid: u32, parent: u32) -> bool {
        let Some(i) = self.groups.iter().position(|g| g.id == gid) else {
            return false;
        };
        if !self.idle()
            || self.groups[i].parent == parent
            || (parent != 0
                && (!self.groups.iter().any(|g| g.id == parent) || self.within(parent, gid)))
        {
            return false;
        }
        let mut list = self.groups.clone();
        list[i].parent = parent;
        self.perform(Edit::Groups(list));
        self.mark_all();
        true
    }

    /// Shown on the canvas (its own eye, its group's, and the view's).
    fn shown(&self, idx: usize) -> bool {
        let l = &self.layers[idx];
        l.props.visible && self.group_of(l).0 && !self.view_hidden.contains(&l.id)
    }

    /// Leave these layers out of the view (a stage's view, say): they show and take
    /// paint as hidden layers do, but their own eye, the document and the undo history
    /// don't change. Whether the view changed (its tiles are recomposited on `flush`).
    pub fn set_view_hidden(&mut self, ids: &[u32]) -> bool {
        let now: HashSet<u32> = ids.iter().copied().collect();
        if now == self.view_hidden {
            return false;
        }
        let changed: HashSet<u32> = now
            .symmetric_difference(&self.view_hidden)
            .copied()
            .collect();
        self.view_hidden = now;
        // (an adjustment layer changes everything under it)
        if self
            .layers
            .iter()
            .any(|l| changed.contains(&l.id) && l.props.adjust.is_some())
        {
            self.mark_all();
            return true;
        }
        let mut keys: Vec<TileKey> = Vec::new();
        for l in self.layers.iter().filter(|l| changed.contains(&l.id)) {
            keys.extend(l.colour().tiles.keys().copied());
            if let Some(st) = &l.styled {
                keys.extend(st.tiles.keys().copied());
            }
        }
        self.dirty.extend(keys);
        true
    }

    /// The layers the view leaves out.
    pub fn view_hidden(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.view_hidden.iter().copied().collect();
        v.sort_unstable();
        v
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Indices of a group's layers (bottom → top, next to each other).
    fn members(&self, gid: u32) -> Vec<usize> {
        (0..self.layers.len())
            .filter(|&i| gid != 0 && self.within(self.layers[i].group, gid))
            .collect()
    }

    /// The groups inside `gid` (any depth), and `gid`.
    fn and_inside(&self, gid: u32) -> Vec<u32> {
        self.groups
            .iter()
            .filter(|g| self.within(g.id, gid))
            .map(|g| g.id)
            .collect()
    }

    /// Put layer `id` in a new group. Returns the group's id (0 = couldn't).
    pub fn add_group(&mut self, id: u32) -> u32 {
        if !self.idle() || self.index_of(id).is_none() {
            return 0;
        }
        let gid = self.next_group;
        self.next_group += 1;
        let mut list = self.groups.clone();
        // (inside the group the layer's in: groups nest)
        let parent = self.index_of(id).map_or(0, |i| self.layers[i].group);
        list.push(Group {
            id: gid,
            name: format!("Group {gid}"),
            visible: true,
            opacity: 1.0,
            parent,
            blend: None,
        });
        self.perform(Edit::Batch(vec![
            Edit::Groups(list),
            Edit::Member {
                layer: id,
                group: gid,
            },
        ]));
        gid
    }

    /// Change a group's name, visibility or opacity. `record` = false previews
    /// (a slider drag); finish with `commit_group` and the values from before.
    pub fn set_group(
        &mut self,
        gid: u32,
        name: &str,
        visible: bool,
        opacity: f32,
        record: bool,
    ) -> bool {
        let Some(i) = self.groups.iter().position(|g| g.id == gid) else {
            return false;
        };
        let mut list = self.groups.clone();
        let name: String = name.chars().take(60).collect();
        if !name.trim().is_empty() {
            list[i].name = name;
        }
        list[i].visible = visible;
        list[i].opacity = opacity.clamp(0.0, 1.0);
        if list == self.groups {
            return false;
        }
        if record {
            self.perform(Edit::Groups(list));
        } else {
            self.apply(Edit::Groups(list));
        }
        true
    }

    /// One undo step for a previewed change: `before` values are what it was.
    pub fn commit_group(&mut self, gid: u32, name: &str, visible: bool, opacity: f32) -> bool {
        let Some(i) = self.groups.iter().position(|g| g.id == gid) else {
            return false;
        };
        let mut before = self.groups.clone();
        before[i].name = name.chars().take(60).collect();
        before[i].visible = visible;
        before[i].opacity = opacity;
        if before == self.groups {
            return false;
        }
        self.push_undo(Edit::Groups(before));
        true
    }

    /// Take the layers out of a group and remove it.
    pub fn ungroup(&mut self, gid: u32) -> bool {
        if !self.idle() || !self.groups.iter().any(|g| g.id == gid) {
            return false;
        }
        // its layers and groups go to the group it was in
        let parent = self
            .groups
            .iter()
            .find(|g| g.id == gid)
            .map_or(0, |g| g.parent);
        let mut edits: Vec<Edit> = self
            .layers
            .iter()
            .filter(|l| l.group == gid)
            .map(|l| Edit::Member {
                layer: l.id,
                group: parent,
            })
            .collect();
        edits.push(Edit::Groups(
            self.groups
                .iter()
                .filter(|g| g.id != gid)
                .cloned()
                .map(|mut g| {
                    if g.parent == gid {
                        g.parent = parent;
                    }
                    g
                })
                .collect(),
        ));
        self.perform(Edit::Batch(edits));
        true
    }

    /// Delete a group and its layers (not if that would leave no layers).
    pub fn delete_group(&mut self, gid: u32) -> bool {
        let m = self.members(gid);
        if !self.idle() || m.len() >= self.layers.len() || !self.groups.iter().any(|g| g.id == gid)
        {
            return false;
        }
        self.stop_mask_editing();
        let mut edits: Vec<Edit> = m
            .iter()
            .rev()
            .map(|&index| Edit::Remove { index })
            .collect();
        let gone = self.and_inside(gid);
        edits.push(Edit::Groups(
            self.groups
                .iter()
                .filter(|g| !gone.contains(&g.id))
                .cloned()
                .collect(),
        ));
        self.perform(Edit::Batch(edits));
        if self.index_of(self.active).is_none() {
            self.active = self.layers[m[0].saturating_sub(1).min(self.layers.len() - 1)].id;
        }
        true
    }

    /// Flatten a group's visible layers into one layer (named after the group,
    /// with the group's opacity). One undo step. Returns the layer's id.
    pub fn merge_group(&mut self, gid: u32) -> u32 {
        let m = self.members(gid);
        let Some(g) = self.groups.iter().find(|g| g.id == gid).cloned() else {
            return 0;
        };
        if !self.idle() || m.is_empty() {
            return 0;
        }
        self.stop_mask_editing();
        // its layers (and the groups in it) put together onto transparency, as the canvas
        // shows them, tile by tile
        let mut keys: HashSet<TileKey> = HashSet::new();
        for &i in &m {
            let l = &self.layers[i];
            keys.extend(l.surface.tiles.keys().copied());
            if let Some(st) = &l.styled {
                keys.extend(st.tiles.keys().copied());
            }
        }
        let mut out: TileMap = TileMap::new();
        let none = HashSet::new();
        for k in keys {
            if let Some(tile) = self.scope_tile(gid, k, None, None, &none) {
                out.insert(k, tile);
            }
        }
        let bottom = &self.layers[m[0]];
        let bottom_id = bottom.id;
        let mut snap: Snapshot = bottom.surface.tiles.keys().map(|k| (*k, None)).collect();
        for (k, t) in out {
            snap.insert(k, Some(t));
        }
        let mut props = LayerProps::named(g.name.clone());
        props.opacity = g.opacity;
        props.visible = g.visible;
        props.blend = g.blend.unwrap_or(Blend::Normal);
        props.imported = m.iter().any(|&i| self.layers[i].props.imported);
        let mut edits = vec![Edit::Tiles {
            drawing: 0,
            layer: bottom_id,
            snap,
            mask: false,
        }];
        if bottom.mask.is_some() {
            edits.push(Edit::SetMask {
                layer: bottom_id,
                mask: None,
            });
        }
        edits.push(Edit::Props {
            layer: bottom_id,
            props,
        });
        edits.push(Edit::Member {
            layer: bottom_id,
            group: g.parent,
        });
        edits.extend(m[1..].iter().rev().map(|&index| Edit::Remove { index }));
        let gone = self.and_inside(gid);
        edits.push(Edit::Groups(
            self.groups
                .iter()
                .filter(|x| !gone.contains(&x.id))
                .cloned()
                .collect(),
        ));
        self.perform(Edit::Batch(edits));
        self.active = bottom_id;
        bottom_id
    }

    /// Move a group's layers together past the next layer (or whole group) above / below.
    pub fn move_group(&mut self, gid: u32, up: bool) -> bool {
        let m = self.members(gid);
        if !self.idle() || m.is_empty() {
            return false;
        }
        let (Some(&a), Some(&b)) = (m.first(), m.last()) else {
            return false;
        };
        let n = self.layers.len();
        let mut edits = Vec::new();
        if up {
            if b + 1 >= n {
                return false;
            }
            let h = self.layers[b + 1].group;
            let mut c = b + 1;
            while h != 0 && c + 1 < n && self.layers[c + 1].group == h {
                c += 1;
            }
            for k in 0..(c - b) {
                edits.push(Edit::Move {
                    from: b + 1 + k,
                    to: a + k,
                });
            }
        } else {
            if a == 0 {
                return false;
            }
            let h = self.layers[a - 1].group;
            let mut d = a - 1;
            while h != 0 && d > 0 && self.layers[d - 1].group == h {
                d -= 1;
            }
            for _ in 0..(a - d) {
                edits.push(Edit::Move { from: d, to: b });
            }
        }
        self.perform(Edit::Batch(edits));
        true
    }

    /// Starts gathering edits into one undo step ([`Self::end_batch`] joins them).
    pub fn begin_batch(&mut self) -> BatchMark {
        let m = BatchMark {
            len: self.undo.len(),
            limit: self.undo_limit,
        };
        // (nothing let go of meanwhile: the steps since `len` are the batch's)
        self.undo_limit = usize::MAX;
        m
    }

    /// The edits since [`Self::begin_batch`] as one undo step. Whether there were any.
    pub fn end_batch(&mut self, m: BatchMark) -> bool {
        self.undo_limit = m.limit;
        let n = self.undo.len().saturating_sub(m.len);
        if n >= 2 {
            let tail: Vec<Edit> = self.undo.drain(m.len..).rev().collect();
            self.undo.push(Edit::Batch(tail));
        }
        while self.undo.len() > self.undo_limit {
            self.undo.remove(0);
        }
        n > 0
    }

    /// Layer `id` moved to just above `anchor`, into `group`.
    fn place_above(&mut self, id: u32, anchor: u32, group: u32) -> bool {
        let (Some(from), Some(b)) = (self.index_of(id), self.index_of(anchor)) else {
            return false;
        };
        let to = if from > b { b + 1 } else { b };
        self.move_layer_to(id, to, group) || (from == to)
    }

    /// Layer `id` moved to just below `anchor`, into `group`.
    fn place_below(&mut self, id: u32, anchor: u32, group: u32) -> bool {
        let (Some(from), Some(b)) = (self.index_of(id), self.index_of(anchor)) else {
            return false;
        };
        let to = if from > b { b } else { b.saturating_sub(1) };
        self.move_layer_to(id, to, group) || (from == to)
    }

    /// The layers `ids` merged into the lowest of them, in their order (those between them
    /// stay as they are, above): one undo step. Returns the merged layer's id (0: couldn't).
    pub fn merge_layers(&mut self, ids: &[u32]) -> u32 {
        let _probe = krayumi_probe::span("painter.merge_layers");
        let mut at: Vec<(usize, u32)> = ids
            .iter()
            .filter_map(|&id| self.index_of(id).map(|i| (i, id)))
            .collect();
        at.sort();
        at.dedup();
        if at.len() < 2 || !self.idle() {
            return 0;
        }
        let base = at[0].1;
        let group = self.layers[at[0].0].group;
        let m = self.begin_batch();
        for &(_, id) in &at[1..] {
            if self.place_above(id, base, group) {
                self.merge_down(id);
            }
        }
        self.end_batch(m);
        base
    }

    /// The layers `ids` put in a new group, together where the top one of them is: one
    /// undo step. Returns the group's id (0: couldn't).
    pub fn group_layers(&mut self, ids: &[u32]) -> u32 {
        let mut at: Vec<(usize, u32)> = ids
            .iter()
            .filter_map(|&id| self.index_of(id).map(|i| (i, id)))
            .collect();
        at.sort();
        at.dedup();
        if at.is_empty() || !self.idle() {
            return 0;
        }
        let m = self.begin_batch();
        let Some(&(_, top)) = at.last() else {
            return 0;
        };
        let gid = self.add_group(top);
        let mut lowest = top;
        for &(_, id) in at.iter().rev().skip(1) {
            if gid != 0 && self.place_below(id, lowest, gid) {
                lowest = id;
            }
        }
        self.end_batch(m);
        gid
    }

    /// Every layer flattened into one: the hidden ones let go of, groups merged, then each
    /// layer merged down into the bottom one. One undo step. Returns the layer's id.
    pub fn flatten(&mut self) -> u32 {
        let _probe = krayumi_probe::span("painter.flatten");
        if !self.idle() || self.layers.is_empty() {
            return 0;
        }
        let m = self.begin_batch();
        // hidden layers and groups go (as Photoshop's Flatten Image), one always stays
        let hidden: Vec<u32> = self
            .layers
            .iter()
            .filter(|l| !l.props.visible)
            .map(|l| l.id)
            .collect();
        for id in hidden {
            if self.layers.len() > 1 {
                self.delete_layer(id);
            }
        }
        let groups: Vec<u32> = self.groups.iter().map(|g| g.id).collect();
        for g in groups {
            if !self.members(g).is_empty() {
                self.merge_group(g);
            }
        }
        while self.layers.len() > 1 {
            let top = self.layers[self.layers.len() - 1].id;
            if !self.merge_down(top) {
                break;
            }
        }
        self.end_batch(m);
        self.layers.first().map_or(0, |l| l.id)
    }

    /// How many layers new ones can be added up to: what the memory budget holds for this
    /// canvas ([`layer_cap_for`]).
    pub fn layer_cap(&self) -> usize {
        layer_cap_for(self.width, self.height, self.memory_budget)
    }

    /// The memory the layers may take (the app's share of the computer's), bytes.
    pub fn set_memory_budget(&mut self, bytes: u64) {
        self.memory_budget = bytes.max(1 << 28);
    }

    /// Move a layer to `to` (0 = bottom) and into `group` (0 = none), as one step.
    pub fn move_layer_to(&mut self, id: u32, to: usize, group: u32) -> bool {
        let Some(from) = self.index_of(id) else {
            return false;
        };
        let to = to.min(self.layers.len() - 1);
        let group = if self.groups.iter().any(|g| g.id == group) {
            group
        } else {
            0
        };
        let same_group = self.layers[from].group == group;
        if self.stroking.is_some() || (from == to && same_group) {
            return false;
        }
        let mut edits = Vec::new();
        if from != to {
            edits.push(Edit::Move { from, to });
        }
        if !same_group {
            edits.push(Edit::Member { layer: id, group });
        }
        self.perform(Edit::Batch(edits));
        true
    }

    /// The groups as JSON (for the layers panel).
    pub fn groups_json(&self) -> String {
        let items: Vec<String> = self
            .groups
            .iter()
            .map(|g| {
                format!(
                    r#"{{"id":{},"name":{},"visible":{},"opacity":{}}}"#,
                    g.id,
                    json_str(&g.name),
                    g.visible,
                    (g.opacity * 1000.0).round() / 1000.0
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    }

    fn editing_mask(&self, id: u32) -> bool {
        self.layers.iter().any(|l| l.id == id && l.editing_mask)
    }

    /// No tool is busy with pixels (so surfaces can be swapped).
    fn idle(&self) -> bool {
        self.stroking.is_none()
            && self.transform.is_none()
            && self.liquify.is_none()
            && self.adjusting.is_none()
            && self.text_editing.is_none()
            && self.fill_editing.is_none()
            && self.shape_editing.is_none()
            && self.line_redraw.is_none()
            && self.line_lift.is_none()
    }

    fn stop_mask_editing(&mut self) {
        for l in &mut self.layers {
            l.set_editing(false);
        }
    }

    // ---- layer masks ----

    /// Give a layer an empty mask (everything shown). Undoable.
    pub fn add_mask(&mut self, id: u32) -> bool {
        if !self.idle() || self.layers.iter().any(|l| l.id == id && l.mask.is_some()) {
            return false;
        }
        if self.index_of(id).is_none() {
            return false;
        }
        self.perform(Edit::SetMask {
            layer: id,
            mask: Some(Box::default()),
        });
        true
    }

    /// Remove a layer's mask (everything shown again). Undoable.
    pub fn delete_mask(&mut self, id: u32) -> bool {
        if !self.idle() || !self.layers.iter().any(|l| l.id == id && l.mask.is_some()) {
            return false;
        }
        self.perform(Edit::SetMask {
            layer: id,
            mask: None,
        });
        true
    }

    /// Bake the mask into the layer's pixels and remove it. Undoable, one step.
    pub fn apply_mask(&mut self, id: u32) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        self.layers[idx].set_editing(false);
        let l = &self.layers[idx];
        let Some(m) = &l.mask else {
            return false;
        };
        let baked = bake(&l.surface.tiles, Some(&m.tiles));
        let snap: Snapshot = baked.into_iter().map(|(k, t)| (k, Some(t))).collect();
        self.perform(Edit::Batch(vec![
            Edit::Tiles {
                drawing: 0,
                layer: id,
                snap,
                mask: false,
            },
            Edit::SetMask {
                layer: id,
                mask: None,
            },
        ]));
        true
    }

    /// Paint on the layer's mask (`true`) or its colour. Makes the layer active.
    pub fn set_mask_editing(&mut self, id: u32, on: bool) -> bool {
        if !self.idle() || self.index_of(id).is_none() {
            return false;
        }
        for l in &mut self.layers {
            l.set_editing(on && l.id == id);
        }
        self.active = id;
        self.layers
            .iter()
            .any(|l| l.id == id && l.editing_mask == on)
    }

    pub fn is_editing_mask(&self) -> bool {
        self.editing_mask(self.active)
    }

    /// Apply an edit and return its inverse.
    fn apply(&mut self, e: Edit) -> Edit {
        // (a stroke's paint off the canvas in before its step is taken back or put again)
        self.land_off_canvas(true);
        match e {
            Edit::Selection(p) => {
                let n = (self.width * self.height) as usize;
                let now = self.selection.take().map(|m| PackedMask::pack(&m));
                self.selection = p.and_then(|p| p.unpack(n));
                self.sel_mark = self.selection.clone();
                Edit::Selection(now)
            }
            Edit::Tiles {
                layer,
                snap,
                mask,
                drawing,
            } => {
                // a drawing that isn't showing (another frame): change it where it's kept
                let shown = self.layer_mut(layer).map(|l| l.drawing);
                if !mask && drawing != 0 && shown != Some(drawing) {
                    let tiles = self.cels.entry(drawing).or_default();
                    let replaced = swap_tiles(tiles, snap);
                    return Edit::Tiles {
                        layer,
                        snap: replaced,
                        mask,
                        drawing,
                    };
                }
                let Some(l) = self.layer_mut(layer) else {
                    return Edit::Batch(Vec::new());
                };
                let target = if mask == l.editing_mask {
                    Some(&mut l.surface)
                } else {
                    l.mask.as_mut()
                };
                let Some(target) = target else {
                    return Edit::Batch(Vec::new());
                };
                let replaced = target.swap_in(snap);
                Edit::Tiles {
                    drawing,
                    layer,
                    snap: replaced,
                    mask,
                }
            }
            Edit::Groups(list) => {
                let old = std::mem::replace(&mut self.groups, list);
                for i in 0..self.layers.len() {
                    self.mark_layer(i);
                }
                Edit::Groups(old)
            }
            Edit::Member { layer, group } => {
                let Some(idx) = self.index_of(layer) else {
                    return Edit::Batch(Vec::new());
                };
                let old = std::mem::replace(&mut self.layers[idx].group, group);
                self.mark_layer(idx);
                Edit::Member { layer, group: old }
            }
            Edit::SetMask { layer, mask } => {
                let Some(idx) = self.index_of(layer) else {
                    return Edit::Batch(Vec::new());
                };
                self.mark_layer(idx);
                let l = &mut self.layers[idx];
                l.set_editing(false);
                let old = std::mem::replace(&mut l.mask, mask.map(|b| *b));
                self.unstyle(idx);
                self.mark_layer(idx);
                Edit::SetMask {
                    layer,
                    mask: old.map(Box::new),
                }
            }
            Edit::Insert { index, layer } => {
                let index = index.min(self.layers.len());
                self.layers.insert(index, *layer);
                self.mark_layer(index);
                Edit::Remove { index }
            }
            Edit::Remove { index } => {
                self.mark_layer(index);
                let layer = self.layers.remove(index);
                if layer.id == self.active {
                    let i = index
                        .saturating_sub(1)
                        .min(self.layers.len().saturating_sub(1));
                    self.active = self.layers.get(i).map_or(0, |l| l.id);
                }
                Edit::Insert {
                    index,
                    layer: Box::new(layer),
                }
            }
            Edit::Move { from, to } => {
                let l = self.layers.remove(from);
                self.layers.insert(to, l);
                self.mark_layer(to);
                Edit::Move { from: to, to: from }
            }
            Edit::Props { layer, props } => {
                let Some(idx) = self.index_of(layer) else {
                    return Edit::Batch(Vec::new());
                };
                let old = std::mem::replace(&mut self.layers[idx].props, props);
                // (a live copy again, undone: made again from its source)
                if self.layers[idx].props.copy_of != 0 && old.copy_of == 0 {
                    self.resync_copy(idx);
                }
                self.mark_layer(idx);
                Edit::Props { layer, props: old }
            }
            Edit::Canvas {
                width,
                height,
                drawings,
                masks,
                texts,
                bases,
                swaps,
                colours,
            } => {
                self.stop_mask_editing();
                for &(d, other) in &swaps {
                    self.swap_kept(d, other);
                }
                let bases = bases
                    .into_iter()
                    .map(|(d, b)| {
                        self.base_changed.entry(d).or_default().extend(
                            b.keys()
                                .chain(self.bases.get(&d).into_iter().flat_map(|o| o.keys())),
                        );
                        let old = if b.is_empty() {
                            self.bases.remove(&d)
                        } else {
                            self.bases.insert(d, b)
                        };
                        (d, old.unwrap_or_default())
                    })
                    .collect();
                let drawings = drawings
                    .into_iter()
                    .map(|(d, t)| (d, self.swap_drawing(d, t)))
                    .collect();
                let mut old_masks = Vec::with_capacity(masks.len());
                for (id, t) in masks {
                    if let Some(m) = self
                        .layers
                        .iter_mut()
                        .find(|l| l.id == id)
                        .and_then(|l| l.mask.as_mut())
                    {
                        old_masks.push((id, std::mem::replace(&mut m.tiles, t)));
                    }
                }
                let mut old_texts = Vec::with_capacity(texts.len());
                for (id, spec) in texts {
                    if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
                        old_texts.push((id, std::mem::replace(&mut l.props.text, spec)));
                    }
                }
                let (ow, oh) = (self.width, self.height);
                self.width = width;
                self.height = height;
                self.rgba = vec![255; (width * height * 4) as usize];
                self.selection = None;
                // (a selection of the old size can't come back)
                self.sel_mark = None;
                self.last_selection = None;
                for l in &mut self.layers {
                    l.styled = None;
                }
                self.mark_all();
                let colours = colours.map(|(from, to)| {
                    self.space = to;
                    (to, from)
                });
                Edit::Canvas {
                    width: ow,
                    height: oh,
                    drawings,
                    masks: old_masks,
                    texts: old_texts,
                    bases,
                    swaps,
                    colours,
                }
            }
            Edit::Base { drawing, snap } => Edit::Base {
                drawing,
                snap: self.base_swap(drawing, snap),
            },
            Edit::Note(id) => Edit::Note(id),
            Edit::Batch(edits) => {
                let mut inv: Vec<Edit> = edits.into_iter().map(|e| self.apply(e)).collect();
                inv.reverse();
                Edit::Batch(inv)
            }
        }
    }

    fn perform(&mut self, e: Edit) {
        let inv = self.apply(e);
        self.push_undo(inv);
    }

    /// Add an empty layer above the active one and make it active. Returns its id (0 = limit reached).
    pub fn add_layer(&mut self, name: &str) -> u32 {
        if self.stroking.is_some() || self.layers.len() >= self.layer_cap() {
            return 0;
        }
        let id = self.next_id;
        self.next_id += 1;
        let index = self
            .index_of(self.active)
            .map_or(self.layers.len(), |i| i + 1);
        let name = if name.trim().is_empty() {
            format!("Layer {id}")
        } else {
            name.chars().take(60).collect()
        };
        let mut layer = Layer::new(id, LayerProps::named(name));
        // a new layer goes into the selected layer's group
        layer.group = index
            .checked_sub(1)
            .and_then(|i| self.layers.get(i))
            .map_or(0, |l| l.group);
        self.perform(Edit::Insert {
            index,
            layer: Box::new(layer),
        });
        self.active = id;
        id
    }

    /// Copy a layer (pixels and settings) just above it. Returns the copy's id.
    pub fn duplicate_layer(&mut self, id: u32) -> u32 {
        if self.stroking.is_some() || self.layers.len() >= self.layer_cap() {
            return 0;
        }
        let Some(idx) = self.index_of(id) else {
            return 0;
        };
        let new_id = self.next_id;
        self.next_id += 1;
        let mut copy = self.layers[idx].clone();
        copy.set_editing(false);
        copy.id = new_id;
        // its own drawing (a copy of the pixels, not the same cel)
        copy.drawing = if copy.is_empty() {
            0
        } else {
            self.new_drawing()
        };
        let from = self.layers[idx].drawing;
        if copy.drawing != 0 {
            self.copy_base(from, copy.drawing);
        }
        copy.props.name = format!("{} copy", copy.props.name)
            .chars()
            .take(60)
            .collect();
        self.perform(Edit::Insert {
            index: idx + 1,
            layer: Box::new(copy),
        });
        self.active = new_id;
        new_id
    }

    /// Delete a layer (never the last one).
    pub fn delete_layer(&mut self, id: u32) -> bool {
        if self.stroking.is_some() || self.layers.len() <= 1 {
            return false;
        }
        let Some(index) = self.index_of(id) else {
            return false;
        };
        self.perform(Edit::Remove { index });
        true
    }

    /// Move a layer to `to` (0 = bottom).
    pub fn move_layer(&mut self, id: u32, to: usize) -> bool {
        let Some(from) = self.index_of(id) else {
            return false;
        };
        let to = to.min(self.layers.len() - 1);
        if self.stroking.is_some() || from == to {
            return false;
        }
        self.perform(Edit::Move { from, to });
        true
    }

    /// Change a layer's settings. `record` = false previews (e.g. while dragging
    /// an opacity slider); finish with `record` = true and the value from
    /// before the drag in `before`, so one undo step covers the whole drag.
    pub fn set_layer_props(&mut self, id: u32, props: LayerProps, record: bool) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        let mut props = props;
        props.imported = self.layers[idx].props.imported; // not the caller's to change
        props.adjust = self.layers[idx].props.adjust.clone();
        props.adjust_spec = self.layers[idx].props.adjust_spec.clone();
        if props.adjust.is_some() {
            props.style = Default::default();
        }
        props.text = self.layers[idx].props.text.clone();
        props.lines = self.layers[idx].props.lines;
        props.fill = self.layers[idx].props.fill.clone();
        props.smart = self.layers[idx].props.smart.clone();
        props.copy_of = self.layers[idx].props.copy_of;
        props.link = self.layers[idx].props.link.clone();
        props.shape = self.layers[idx].props.shape.clone();
        props.opacity = props.opacity.clamp(0.0, 1.0);
        props.name = props.name.chars().take(60).collect();
        if props.name.trim().is_empty() {
            props.name = self.layers[idx].props.name.clone();
        }
        if self.layers[idx].props == props {
            return false;
        }
        let inv = self.apply(Edit::Props { layer: id, props });
        if record {
            self.push_undo(inv);
        }
        true
    }

    /// Record a finished live change: `before` is the value from before the preview.
    pub fn commit_layer_props(&mut self, id: u32, before: LayerProps) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        let mut before = before;
        before.imported = self.layers[idx].props.imported;
        before.adjust = self.layers[idx].props.adjust.clone();
        before.adjust_spec = self.layers[idx].props.adjust_spec.clone();
        if before.adjust.is_some() {
            before.style = Default::default();
        }
        before.text = self.layers[idx].props.text.clone();
        before.lines = self.layers[idx].props.lines;
        before.fill = self.layers[idx].props.fill.clone();
        before.smart = self.layers[idx].props.smart.clone();
        before.copy_of = self.layers[idx].props.copy_of;
        before.link = self.layers[idx].props.link.clone();
        before.shape = self.layers[idx].props.shape.clone();
        if self.layers[idx].props == before {
            return false;
        }
        self.push_undo(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// Merge a layer into the one below it (using its opacity and blend mode).
    pub fn merge_down(&mut self, id: u32) -> bool {
        let _probe = krayumi_probe::span("painter.merge_down");
        if self.stroking.is_some() {
            return false;
        }
        let Some(upper_idx) = self.index_of(id) else {
            return false;
        };
        if upper_idx == 0 || !self.idle() {
            return false;
        }
        self.stop_mask_editing();
        let (lower, upper) = (&self.layers[upper_idx - 1], &self.layers[upper_idx]);
        if lower.props.adjust.is_some() {
            return false;
        }
        if let Some(adj) = upper.props.adjust.as_deref() {
            let lower_id = lower.id;
            let adjusted = Self::adjusted(
                &lower.surface.tiles,
                adj,
                upper.props.opacity,
                upper.mask.as_ref().map(|m| &m.tiles),
            );
            let snap: Snapshot = adjusted.into_iter().map(|(k, t)| (k, Some(t))).collect();
            self.perform(Edit::Batch(vec![
                Edit::Tiles {
                    drawing: 0,
                    layer: lower_id,
                    mask: false,
                    snap,
                },
                Edit::Remove { index: upper_idx },
            ]));
            self.active = lower_id;
            return true;
        }
        let (opacity, blend, clipped) = (upper.props.opacity, upper.props.blend, upper.props.clip);
        // masks and styles are baked in: the merged layer looks the same and has neither
        let upper_tiles = self.styled_tiles(upper, &upper.surface.tiles);
        let lower_styled = lower.props.style.any();
        let lower_baked = (lower.mask.is_some() || lower_styled)
            .then(|| self.styled_tiles(lower, &lower.surface.tiles));
        let lower_tiles = lower_baked.as_ref().unwrap_or(&lower.surface.tiles);
        let mut merged = Snapshot::new();
        if lower_baked.is_some() {
            for (k, t) in lower_tiles {
                merged.insert(*k, Some(t.clone()));
            }
        }
        for (key, src) in &upper_tiles {
            let mut out = lower_tiles.get(key).cloned().unwrap_or_else(empty_tile);
            for (orow, srow) in out.iter_mut().zip(src.iter()) {
                for (o, s) in orow.iter_mut().zip(srow.iter()) {
                    // a clipped layer only lands where the layer below has paint
                    let k = if clipped { o[3] as f32 / 32768.0 } else { 1.0 };
                    *o = merge_pixel(*o, *s, opacity * k, blend);
                }
            }
            merged.insert(*key, Some(out));
        }
        let lower_id = lower.id;
        let lower_masked = lower.mask.is_some();
        let taint = upper.props.imported && !lower.props.imported;
        let lower_props = LayerProps {
            imported: lower.props.imported || upper.props.imported,
            style: style::LayerStyle::default(),
            ..lower.props.clone()
        };
        let mut edits = vec![Edit::Tiles {
            drawing: 0,
            layer: lower_id,
            mask: self.editing_mask(lower_id),
            snap: merged,
        }];
        if lower_masked {
            edits.push(Edit::SetMask {
                layer: lower_id,
                mask: None,
            });
        }
        if taint || lower_styled {
            edits.push(Edit::Props {
                layer: lower_id,
                props: lower_props,
            });
        }
        edits.push(Edit::Remove { index: upper_idx });
        self.perform(Edit::Batch(edits));
        self.active = lower_id;
        true
    }

    // ---- painting -----------------------------------------------------

    /// Start a stroke on the active layer. Returns false (and paints nothing)
    /// if that layer is locked or hidden.
    pub fn begin_stroke(&mut self) -> bool {
        let _probe = krayumi_probe::span("painter.begin_stroke");
        if self.transform.is_some() || self.adjusting.is_some() {
            return false;
        }
        let Some(idx) = self.index_of(self.active) else {
            return false;
        };
        if self.layers[idx].props.locked || !self.shown(idx) {
            return false;
        }
        // an adjustment layer is painted on through its mask only
        if self.layers[idx].props.adjust.is_some() && !self.layers[idx].editing_mask {
            return false;
        }
        self.stroke_inside = None;
        self.feathered = None;
        self.whole.clear();
        self.held_aside.clear();
        let l = &mut self.layers[idx];
        l.surface.recording = Some(Snapshot::new());
        l.surface.style = match self.tip_heading {
            Some(off) => {
                let mut st = self.style.as_deref().cloned().unwrap_or_default();
                st.heading = Some(off);
                Some(std::sync::Arc::new(st))
            }
            None => self.style.clone(),
        };
        l.surface.heading = None;
        self.pen_last.clear();
        let (id, alpha_lock) = (l.id, l.props.alpha_lock);
        self.state.reset();
        let copies = self.copy_points(0.0, 0.0).len();
        self.sym_states = (0..copies).map(|_| BrushState::default()).collect();
        self.begin_strands(0);
        self.stroking = Some(id);
        self.stroke_brush = None;
        self.alpha_lock_stroke = alpha_lock;
        self.stamp_from = None;
        self.stamp_to = None;
        self.gpu_decided = false;
        self.cpu_why = None;
        true
    }

    /// Start a stroke that stays inside the lines (Procreate's reference layer, for the
    /// brush): the shape under (x, y) on the `reference` layers, its small gaps closed
    /// (`gap` px), with a ring of `grow` px under the lines so no halo shows between the
    /// colour and the line's soft edge. Begun on a line itself, or with no reference layer
    /// left, the stroke isn't held in. False as `begin_stroke` is.
    pub fn begin_stroke_inside(
        &mut self,
        x: f32,
        y: f32,
        reference: &[u32],
        gap: u32,
        grow: u32,
    ) -> bool {
        if !self.begin_stroke() {
            return false;
        }
        self.stroke_inside = self.inside_lines(x, y, reference, gap, grow);
        true
    }

    /// The shape under (x, y) on the `reference` layers (see `begin_stroke_inside`), as
    /// coverage (255 inside); None on a line, outside the canvas or with no reference.
    fn inside_lines(
        &mut self,
        x: f32,
        y: f32,
        reference: &[u32],
        gap: u32,
        grow: u32,
    ) -> Option<Vec<u8>> {
        let (w, h) = (self.width as usize, self.height as usize);
        if x < 0.0 || y < 0.0 || x as usize >= w || y as usize >= h {
            return None;
        }
        let mut refs: Vec<usize> = reference
            .iter()
            .filter_map(|&id| self.index_of(id))
            .collect();
        refs.sort_unstable();
        refs.dedup();
        let (&first, rest) = refs.split_first()?;
        let mut source = self.sample_source(first, false);
        for &ri in rest {
            let top = self.sample_source(ri, false);
            for (o, t) in source.iter_mut().zip(&top) {
                *o = over_rgba8(*t, *o);
            }
        }
        let (cx, cy) = (x as usize, y as usize);
        // begun on the line itself: nothing to stay inside
        if source[cy * w + cx][3] >= 128 {
            return None;
        }
        // (the fill's tolerance: a line's faint antialiased edge is still inside)
        let flood = flood_closed(&source, w, h, cx, cy, 30, gap as usize, self.wrap);
        let mask = grow_mask(&flood, w, h, grow as usize);
        Some(mask.iter().map(|&m| if m { 255 } else { 0 }).collect())
    }

    /// Whether the stroke starting on layer `id` with `brush` paints in the blend mode set
    /// (`set_paint_blend`): not Normal, and not the eraser, watercolour, a clone, a stamp,
    /// an editable line stroke, a brush that locks alpha itself, or a mask.
    fn blend_applies(&self, id: u32, brush: &Brush) -> bool {
        if (self.paint_blend == Blend::Normal && self.glaze.is_none() && self.dual_next.is_none())
            || self.line_stroke
            || self.wash.is_some()
            || brush.get(BrushSetting::Eraser).base_value >= 0.5
            || brush.get(BrushSetting::LockAlpha).base_value > 0.5
            || self.editing_mask(id)
        {
            return false;
        }
        self.layers
            .iter()
            .find(|l| l.id == id)
            .is_some_and(|l| l.props.adjust.is_none() && l.surface.clone.is_none())
    }

    /// For alpha-locked layers: a copy of `brush` with lock_alpha on, made once per stroke.
    fn locked_copy(&mut self, brush: &Brush) {
        // (a blend stroke paints a buffer of its own, empty: the lock is kept as it's laid
        // over the layer)
        if self.alpha_lock_stroke && !self.blend_stroke && self.stroke_brush.is_none() {
            let mut b = brush.clone();
            b.get_mut(BrushSetting::LockAlpha).base_value = 1.0;
            self.stroke_brush = Some(b);
        }
    }

    /// Feed one pointer sample. `pressure` 0–1, tilt −1–1, `dtime` seconds.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_to(
        &mut self,
        brush: &Brush,
        x: f32,
        y: f32,
        pressure: f32,
        xtilt: f32,
        ytilt: f32,
        dtime: f64,
    ) {
        let _probe = krayumi_probe::span("painter.stroke_to");
        if self.stroking.is_none() && !self.begin_stroke() {
            return;
        }
        let id = self.stroking.unwrap_or(0);
        if !self.gpu_decided {
            self.blend_stroke = self.blend_applies(id, brush);
            if self.blend_stroke
                && let Some(l) = self.layers.iter_mut().find(|l| l.id == id)
            {
                l.surface.blend = Some(Box::new(BlendStroke {
                    mode: self.paint_blend,
                    cap: self.glaze.unwrap_or(1.0),
                    keep_alpha: self.alpha_lock_stroke,
                    held: TileMap::new(),
                    out: false,
                    laid: TileMap::new(),
                    dual: self.dual_next.take().map(|(brush, mode)| {
                        Box::new(DualStroke {
                            brush,
                            state: BrushState::default(),
                            mode,
                            mask: UndoSurface::default(),
                        })
                    }),
                }));
            }
        }
        self.locked_copy(brush);
        if !self.gpu_decided {
            self.gpu_decided = true;
            let b = self.stroke_brush.as_ref().unwrap_or(brush);
            // (a blend stroke's dabs go into a buffer the GPU lays over the layer; a smudging
            // one smudges that buffer, as the painter's does; with a dual brush too, its mask's
            // dabs painted apart from the buffer's smudging, #960)
            let why = self.gpu_why_not(id, b);
            self.cpu_why = why;
            // (the painter paints this one, off the canvas too: the last stroke's paint there
            // in first; a GPU stroke doesn't reach those tiles before it ends)
            if why.is_some() {
                self.land_off_canvas(true);
            }
            if why.is_none()
                && let Some(l) = self.layers.iter_mut().find(|l| l.id == id)
            {
                l.surface.gpu = Some(Vec::new());
                l.surface.gpu_sent = 0;
                l.surface.gpu_landed.clear();
                l.surface.gpu_sends = 0;
                l.surface.gpu_touch.clear();
                l.surface.gpu_before_sent.clear();
                // (a dual brush's second brush: its dabs recorded too, for its mask)
                if let Some(d) = l.surface.blend.as_mut().and_then(|b| b.dual.as_mut()) {
                    d.mask.gpu = Some(Vec::new());
                    d.mask.gpu_sent = 0;
                }
            }
        }
        // (a feathered selection's stroke: painted on whole, held in after: not a stamp,
        // which is put down when the pen lifts)
        if !(self.stamp && !self.line_stroke) {
            self.whole_in(id);
        }
        let b = self.stroke_brush.as_ref().unwrap_or(brush);
        if self.stamp && !self.line_stroke {
            // (only where it goes: it's put down once, when the pen lifts; meanwhile
            // `stamp_preview` says where, for the canvas to show)
            let first = self.stamp_from.is_none();
            self.stamp_from.get_or_insert((x, y));
            self.stamp_to = Some((x, y));
            if first && let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
                l.surface.touched.clear();
                let mut st = self.style.as_deref().cloned().unwrap_or_default();
                st.stamp = true;
                l.surface.style = Some(std::sync::Arc::new(st));
            }
            return;
        }
        // (symmetry's and wrap-around's copies of this point)
        let copies_here = if self.copying() {
            self.copy_points(x, y)
        } else {
            Vec::new()
        };
        let feel = self.feel;
        feel.put(&mut self.state);
        for st in &mut self.sym_states {
            feel.put(st);
        }
        for pen in &mut self.strand_pens {
            pen.feel(&feel);
        }
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
            l.surface.touched.clear();
            l.surface.pressure = pressure;
            l.surface.blend_paint_begin();
            let turns = self.tip_heading.is_some();
            if turns {
                l.surface.heading = pen_heading(&mut self.pen_last, 0, x, y);
            }
            if !self.strand_pens.is_empty() {
                let copies = copies_here.clone();
                let mut pens = self.strand_pens.iter_mut();
                if let Some(pen) = pens.next() {
                    let p = [x, y, pressure, xtilt, ytilt, dtime as f32];
                    l.surface.pen = 0;
                    pen.stroke_to(b, &mut l.surface, &p);
                }
                for (k, (pen, (mx, my))) in pens.zip(copies).enumerate() {
                    if turns {
                        l.surface.heading = pen_heading(&mut self.pen_last, k + 1, mx, my);
                    }
                    let p = [mx, my, pressure, 0.0, 0.0, dtime as f32];
                    l.surface.pen = (k + 1) as u32 * STRAND_PENS;
                    pen.stroke_to(b, &mut l.surface, &p);
                }
            } else {
                l.surface.pen = 0;
                b.stroke_to(
                    &mut self.state,
                    &mut l.surface,
                    x,
                    y,
                    pressure,
                    xtilt,
                    ytilt,
                    dtime,
                );
            }
            if !copies_here.is_empty() && self.strand_pens.is_empty() {
                for (k, (st, (mx, my))) in self.sym_states.iter_mut().zip(copies_here).enumerate() {
                    if turns {
                        l.surface.heading = pen_heading(&mut self.pen_last, k + 1, mx, my);
                    }
                    l.surface.pen = (k + 1) as u32 * STRAND_PENS;
                    b.stroke_to(st, &mut l.surface, mx, my, pressure, 0.0, 0.0, dtime);
                }
            }
            // a dual brush: its second brush along the same point, onto its mask
            if let Some(d) = l.surface.blend.as_mut().and_then(|b| b.dual.as_mut()) {
                let d = &mut **d;
                d.mask.touched.clear();
                feel.put(&mut d.state);
                d.brush.stroke_to(
                    &mut d.state,
                    &mut d.mask,
                    x,
                    y,
                    pressure,
                    xtilt,
                    ytilt,
                    dtime,
                );
                let reached: Vec<TileKey> = d.mask.touched.iter().copied().collect();
                l.surface.touched.extend(reached);
            }
            l.surface.blend_paint_end();
        }
        self.drop_off_canvas(id);
        // (the selection doesn't clip line strokes: their redraws couldn't follow it)
        if !self.line_stroke {
            self.clip_to_selection(id);
        }
    }

    /// What the stroke being painted is held inside (see `clip_of`), for the GPU to hold
    /// its dabs in as it paints them; None for a line stroke (the selection doesn't clip
    /// those) or with nothing holding it.
    pub fn stroke_clip(&self) -> Option<std::borrow::Cow<'_, [u8]>> {
        if self.line_stroke {
            return None;
        }
        clip_of(self.selection.as_deref(), self.stroke_inside.as_deref())
    }

    /// Whether the stroke in progress is held in a feathered selection (some of it partly
    /// selected): such a stroke is held in whole, not a stretch at a time (see
    /// [`Painter::clip_to_selection`]). Worked out once a stroke.
    fn feathered_stroke(&mut self) -> bool {
        if self.line_stroke {
            return false;
        }
        if let Some(f) = self.feathered {
            return f;
        }
        let f = self
            .stroke_clip()
            .is_some_and(|m| m.iter().any(|&v| v != 0 && v != 255));
        self.feathered = Some(f);
        f
    }

    /// A feathered selection's stroke, about to be painted on: the stroke as painted whole
    /// so far put back where it reached, the held-in tiles set aside (they come back, held
    /// in again, in [`Painter::clip_to_selection`]). Not a stroke the GPU paints (it holds
    /// it in itself).
    fn whole_in(&mut self, layer: u32) {
        if !self.feathered_stroke() {
            return;
        }
        let whole = std::mem::take(&mut self.whole);
        let Some(l) = self.layers.iter_mut().find(|l| l.id == layer) else {
            return;
        };
        if l.surface.gpu.is_some() {
            self.whole = whole;
            return;
        }
        for (k, w) in whole {
            let held = match w {
                Some(t) => l.surface.tiles.insert(k, t),
                None => l.surface.tiles.remove(&k),
            };
            self.held_aside.push((k, held));
        }
    }

    /// Hold the paint just laid in what the stroke is held inside (a selection, the shape it
    /// began in): outside it, the tiles as they were before the stroke (its own snapshot);
    /// inside, the paint. A feathered edge takes part of the paint, of the stroke **whole**
    /// over the layer as it began: the stroke's painted on as it is unheld
    /// ([`Painter::whole_in`]), then held in, so a partly selected pixel gets that part of
    /// the stroke however long it goes on, as other paint apps hold it (a stretch at a time,
    /// paint near the edge faded again with each stretch that reached its tile). A stroke
    /// the GPU paints is held in by the GPU.
    fn clip_to_selection(&mut self, layer: u32) {
        let feathered = self.feathered_stroke();
        let Some(sel) = clip_of(self.selection.as_deref(), self.stroke_inside.as_deref()) else {
            return;
        };
        let (w, h) = (self.width as usize, self.height as usize);
        let ts = TILE_SIZE;
        let Some(l) = self.layers.iter_mut().find(|l| l.id == layer) else {
            return;
        };
        if l.surface.gpu.is_some() {
            l.surface.touched.clear();
            return;
        }
        let weight_at = |key: TileKey, px: usize, py: usize| -> u8 {
            let (cx, cy) = (
                key.0 as i64 * ts as i64 + px as i64,
                key.1 as i64 * ts as i64 + py as i64,
            );
            if cx >= 0 && cy >= 0 && (cx as usize) < w && (cy as usize) < h {
                sel[cy as usize * w + cx as usize]
            } else {
                0
            }
        };
        let touched: Vec<TileKey> = l.surface.touched.drain().collect();
        if feathered {
            let mut aside: HashMap<TileKey, Option<Box<TilePixels>>> =
                std::mem::take(&mut self.held_aside).into_iter().collect();
            let mut keys: Vec<TileKey> = touched.clone();
            keys.extend(aside.keys().copied().filter(|k| !touched.contains(k)));
            for key in keys {
                // (the stroke whole, as it is now)
                let whole = l.surface.tiles.remove(&key);
                if !touched.contains(&key) {
                    // (not painted on this time: held in as it was)
                    if let Some(Some(held)) = aside.remove(&key) {
                        l.surface.tiles.insert(key, held);
                    }
                    self.whole.insert(key, whole);
                    continue;
                }
                let orig = l
                    .surface
                    .recording
                    .as_ref()
                    .and_then(|r| r.get(&key))
                    .cloned();
                let mut held: Box<TilePixels> = match &whole {
                    Some(t) => t.clone(),
                    None => Box::new([[[0; 4]; TILE_SIZE]; TILE_SIZE]),
                };
                for (py, row) in held.iter_mut().enumerate() {
                    for (px, p) in row.iter_mut().enumerate() {
                        let weight = weight_at(key, px, py);
                        if weight < 255 {
                            let before = match &orig {
                                Some(Some(o)) => o[py][px],
                                _ => [0; 4],
                            };
                            *p = lerp_px(before, *p, weight as f32 / 255.0);
                        }
                    }
                }
                l.surface.tiles.insert(key, held);
                self.whole.insert(key, whole);
            }
            return;
        }
        for key in touched {
            let orig = l
                .surface
                .recording
                .as_ref()
                .and_then(|r| r.get(&key))
                .cloned();
            let Some(tile) = l.surface.tiles.get_mut(&key) else {
                continue;
            };
            for (py, row) in tile.iter_mut().enumerate() {
                for (px, p) in row.iter_mut().enumerate() {
                    let weight = weight_at(key, px, py);
                    if weight < 255 {
                        // outside: as before
                        let before = match &orig {
                            Some(Some(o)) => o[py][px],
                            _ => [0; 4],
                        };
                        *p = lerp_px(before, *p, weight as f32 / 255.0);
                    }
                }
            }
        }
    }

    /// Finish the stroke (flushes slow-tracking lag) and record it for undo.
    pub fn end_stroke(&mut self, brush: &Brush) {
        let _probe = krayumi_probe::span("painter.end_stroke");
        self.end_stroke_gpu(brush, |_, _| None);
    }

    /// Finish the stroke, as [`Painter::end_stroke`]; a stroke the GPU painted gets its tiles
    /// from `read`, given the dabs not handed out yet and every tile the stroke's dabs reach
    /// (it paints the dabs and reads those tiles back: None where nothing's there). If `read`
    /// can't (None), the dabs are painted here.
    pub fn end_stroke_gpu(
        &mut self,
        brush: &Brush,
        read: impl FnOnce(gpu_dabs::GpuDabs, Vec<TileKey>) -> Option<GpuTiles>,
    ) {
        let _probe = krayumi_probe::span("painter.end_stroke_gpu");
        // (the last stroke's paint off the canvas in before this one's lands there)
        self.land_off_canvas(true);
        let Some(id) = self.stroking.take() else {
            return;
        };
        self.locked_copy(brush);
        let b = self.stroke_brush.take();
        let b = b.as_ref().unwrap_or(brush);
        let stamp = self.stamp_from.take().zip(self.stamp_to.take());
        let stamped = stamp.is_some();
        let stamp_copies = stamp
            .map(|(f, t)| self.stamp_copies(f, t))
            .unwrap_or_default();
        let wash = self.wash.filter(|_| {
            !self.line_stroke && !stamped && b.get(BrushSetting::Eraser).base_value < 0.5
        });
        let keep_alpha = self.alpha_lock_stroke || b.get(BrushSetting::LockAlpha).base_value > 0.5;
        // (the GPU painted the stroke and held it in as it went: not held in again here)
        let mut gpu_held = false;
        let wrapping = self.wrap;
        let on = self.on_canvas();
        // (a styled layer's look and a sketchbook's picture are made from its tiles: they're
        // marked changed as ever; otherwise what's read back is the GPU's copy already)
        let live = self.unbounded
            || (!self.gpu_styling
                && self
                    .layers
                    .iter()
                    .any(|l| l.id == id && l.props.style.any() && l.props.adjust.is_none()));
        self.whole_in(id);
        // (held in a selection or the shape it began in: it's held in on the canvas, so
        // nothing of it stays off the canvas, and nothing's painted there)
        let held_in = !self.line_stroke
            && clip_of(self.selection.as_deref(), self.stroke_inside.as_deref()).is_some();
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
            l.surface.touched.clear();
            l.surface.blend_paint_begin();
            if let Some((from, to)) = stamp {
                // the stamp, put down once (the drag sized and turned it)
                stamp_dabs(&mut l.surface, b, from, to, &stamp_copies);
            } else if self.strand_pens.is_empty() {
                l.surface.pen = 0;
                b.finish_stroke(&mut self.state, &mut l.surface);
                for (k, st) in self.sym_states.iter_mut().enumerate() {
                    l.surface.pen = (k + 1) as u32 * STRAND_PENS;
                    b.finish_stroke(st, &mut l.surface);
                }
            }
            for (k, pen) in self.strand_pens.iter_mut().enumerate() {
                l.surface.pen = k as u32 * STRAND_PENS;
                pen.finish(b, &mut l.surface);
            }
            l.surface.pen = 0;
            // a dual brush's second brush finished too
            if let Some(d) = l.surface.blend.as_mut().and_then(|b| b.dual.as_mut()) {
                let d = &mut **d;
                d.mask.touched.clear();
                d.brush.finish_stroke(&mut d.state, &mut d.mask);
                let reached: Vec<TileKey> = d.mask.touched.iter().copied().collect();
                l.surface.touched.extend(reached);
            }
            l.surface.blend_paint_end();
            if let Some(all) = l.surface.gpu.take() {
                let sent = l.surface.gpu_sent.min(all.len());
                l.surface.gpu_sent = 0;
                // (a blend stroke's last dabs with what laying them takes)
                let mut rest = gpu_dabs::batch(id, &all[sent..]);
                let mut rest_keys = gpu_keys(&all[sent..]);
                rest.blend = gpu_blend_batch(&mut l.surface, id, &rest_keys);
                if let Some(bl) = &rest.blend {
                    rest_keys = bl.keys.clone();
                }
                // (tiles read back as it was drawn, and not reached since, are in already)
                let last = l.surface.gpu_sends + 1;
                for k in rest_keys {
                    l.surface.gpu_touch.insert(k, last);
                }
                let s = &l.surface;
                let keys: Vec<TileKey> = gpu_keys(&all)
                    .into_iter()
                    .filter(|k| {
                        let reached = s.gpu_touch.get(k).copied().unwrap_or(last);
                        s.gpu_landed.get(k).is_none_or(|at| *at < reached)
                    })
                    .collect();
                let tiles = read(rest, keys.clone());
                gpu_held = tiles.is_some();
                if self.gpu_end_later && tiles.is_some() {
                    // (the GPU's tiles come after: [`Painter::gpu_land_late`])
                    self.gpu_late = Some((id, l.editing_mask, l.drawing));
                    let off = gpu_land(
                        &mut l.surface,
                        &all,
                        &keys,
                        Some(Vec::new()),
                        &on,
                        true,
                        wrapping,
                    );
                    // (what it laid off the canvas, the painter's to paint, painted aside
                    // and put in after too: a big scattering brush there took seconds)
                    if let Some(off) = off.filter(|_| !held_in) {
                        let editing = l.editing_mask;
                        // (no thread to paint it on: painted now, as before)
                        let work = std::sync::Arc::new(std::sync::Mutex::new(Some((off, all))));
                        let theirs = work.clone();
                        let job = std::thread::Builder::new().name("off-canvas".into()).spawn(
                            move || {
                                let taken = theirs.lock().ok().and_then(|mut w| w.take());
                                taken.map(|(off, all)| off.paint(&all)).unwrap_or_default()
                            },
                        );
                        if let Ok(j) = job {
                            self.off_late.push((id, editing, j));
                        } else if let Some((off, all)) = work.lock().ok().and_then(|mut w| w.take())
                        {
                            let t = off.paint(&all);
                            put_off_canvas(&mut l.surface, t);
                        }
                    }
                    let s = &mut l.surface;
                    for &k in keys.iter().filter(|k| on(k)) {
                        s.remember(k);
                        s.gpu_kept.insert(k);
                        s.touched.insert(k);
                    }
                } else {
                    if let Some(off) =
                        gpu_land(&mut l.surface, &all, &keys, tiles, &on, !live, wrapping)
                            .filter(|_| !held_in)
                    {
                        let t = off.paint(&all);
                        put_off_canvas(&mut l.surface, t);
                    }
                }
            }
            l.surface.blend = None;
            if let Some(w) = wash {
                let radius = b
                    .get(BrushSetting::Radius)
                    .base_value
                    .exp()
                    .clamp(0.2, 1000.0);
                wash::settle(&mut l.surface, w, radius, keep_alpha);
            }
        }
        self.sym_states.clear();
        self.strand_pens.clear();
        let line = std::mem::take(&mut self.line_stroke);
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
            l.surface.fixed_sampling = false;
        }
        if gpu_held {
            // (on the canvas; off it, the paint goes as the painter's does)
            if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
                l.surface.touched.retain(|k| !on(k));
            }
        }
        // (wrapping: whatever the GPU's stroke, or the painter's in its place, laid off the
        // canvas is let go, as each point's is when the painter paints the stroke)
        self.drop_off_canvas(id);
        if !line {
            self.clip_to_selection(id);
        }
        self.stroke_inside = None;
        self.feathered = None;
        self.whole.clear();
        self.held_aside.clear();
        let snap = self.layers.iter_mut().find(|l| l.id == id).and_then(|l| {
            l.surface.style = None;
            l.surface.clone = None;
            l.surface.recording.take()
        });
        self.state.reset();
        self.gpu_end_later = false;
        self.alpha_lock_stroke = false;
        self.blend_stroke = false;
        self.glaze = None;
        self.dual_next = None;
        self.feel = Feel::default();
        let mask = self.editing_mask(id);
        // an editable stroke on a plain layer: the pixels it went over join the base
        let under = if line && !mask {
            self.base_candidates(id, snap.as_ref())
        } else {
            None
        };
        // Always record a history step, even if no pixels changed, so the
        // web app's history and this undo stack stay one-to-one.
        let e = Edit::Tiles {
            drawing: 0,
            layer: id,
            mask,
            snap: snap.unwrap_or_default(),
        };
        if line {
            // (a line layer stays one)
            self.push_line_step(e);
            if let Some(under) = under {
                self.base_add(id, under);
            }
        } else {
            self.push_undo(e);
        }
    }

    /// Abandon the stroke in progress (e.g. a second finger turned it into a
    /// pinch): its pixels are restored and nothing goes into the history.
    pub fn cancel_stroke(&mut self) {
        self.stroke_inside = None;
        self.feathered = None;
        self.whole.clear();
        self.held_aside.clear();
        let Some(id) = self.stroking.take() else {
            return;
        };
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
            l.surface.style = None;
            l.surface.clone = None;
            l.surface.blend = None;
            // (what the GPU painted goes up again as it was)
            if let Some(all) = l.surface.gpu.take() {
                l.surface.dirty.extend(gpu_keys(&all));
            }
            l.surface.gpu_sent = 0;
            // (tiles read back as it was drawn are put back with the rest)
            l.surface
                .dirty
                .extend(l.surface.gpu_landed.drain().map(|(k, _)| k));
            l.surface.gpu_touch.clear();
            if let Some(snap) = l.surface.recording.take() {
                l.surface.swap_in(snap);
            }
        }
        self.state.reset();
        self.strand_pens.clear();
        self.stamp_from = None;
        self.stamp_to = None;
        self.stroke_brush = None;
        self.alpha_lock_stroke = false;
        self.blend_stroke = false;
        self.glaze = None;
        self.dual_next = None;
        self.feel = Feel::default();
        self.line_stroke = false;
        for l in &mut self.layers {
            l.surface.fixed_sampling = false;
        }
    }

    // ---- strokes the GPU paints (see [`gpu_dabs`]) ----------------------

    /// Whether strokes the GPU can paint are left to it: their dabs are worked out here and
    /// handed out ([`Painter::take_gpu_dabs`]), not painted; the tiles they painted come back
    /// when the stroke ends ([`Painter::end_stroke_gpu`]).
    pub fn set_gpu_strokes(&mut self, on: bool) {
        self.gpu_strokes = on;
    }

    /// Whether strokes that smudge can be the GPU's (its smudging pass needs big
    /// workgroups).
    pub fn set_gpu_smudge(&mut self, on: bool) {
        self.gpu_smudge = on;
    }

    /// The tiles the GPU stroke in progress has painted so far (none: no stroke, or not the
    /// GPU's).
    pub fn gpu_stroke_keys(&self) -> Vec<(i32, i32)> {
        let Some(id) = self.stroking else {
            return Vec::new();
        };
        self.layers
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| l.surface.gpu.as_deref())
            .map(gpu_keys)
            .unwrap_or_default()
    }

    /// Layer `id`'s tiles at `keys` no longer marked changed: a dropped GPU stroke's, which
    /// the painter never painted (its tiles are as they were) and which were put back on the
    /// GPU already; marked, the next frame would send them up again over what the GPU paints
    /// there next (a shape a held stroke snapped to).
    pub fn unmark_changed(&mut self, id: u32, keys: &[(i32, i32)]) {
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
            for k in keys {
                l.surface.dirty.remove(k);
            }
        }
    }

    /// Whether the stroke in progress is the GPU's.
    /// The radius of the last dab the stroke in progress laid, px (0: none yet): what a
    /// preview drawn ahead of the pen is as thick as.
    pub fn stroke_radius(&self) -> f32 {
        self.state.actual_radius
    }

    pub fn stroke_on_gpu(&self) -> bool {
        self.stroking.is_some_and(|id| {
            self.layers
                .iter()
                .any(|l| l.id == id && l.surface.gpu.is_some())
        })
    }

    /// Whether a stroke on layer `id` with `brush` can be the GPU's: its dabs need nothing
    /// of the pixels under them (no cloning) and land as they're painted (a feathered
    /// selection's edge is held against the layer as the stroke began, which the GPU keeps a
    /// copy of: not for a clone stroke, whose source takes that place). A mask being painted (an adjustment layer's too) is
    /// painted on the GPU's copy of the mask; a styled layer's stroke is read back as it's
    /// drawn, for its look to be made here ([`Painter::gpu_stroke_live`]). (A line stroke
    /// can: it's painted as any stroke is; its redraws are the painter's.)
    fn gpu_why_not(&self, id: u32, brush: &Brush) -> Option<&'static str> {
        // (wrapping: a stroke's copies are dabs as symmetry's are; what lands off the canvas
        // isn't the GPU's, and is let go as the stroke ends)
        // (a stroke held in a selection or the reference's lines is held in by the GPU as
        // it paints, `stroke_clip`; a feathered edge against the layer as the stroke began,
        // which the GPU keeps a copy of where the stroke reaches)
        if !self.gpu_strokes {
            return Some("GPU strokes off for it");
        }
        let Some(l) = self.layers.iter().find(|l| l.id == id) else {
            return Some("no layer");
        };
        // (a clone stroke in a feathered selection too, #960: the clone source has its own
        // table on the GPU, the layer as the stroke began its own copy)
        let smudge = brush.get(BrushSetting::Smudge);
        let smudges = smudge.base_value != 0.0 || !smudge.inputs.is_empty();
        // (a clone stroke copies from the picture as it began: the GPU has a copy of it,
        // `gpu_clone_source`; it doesn't smudge)
        // (however big the brush, the brush engine reads at most 1000 px about a dab, which
        // the GPU's wide passes take, so no read is too wide for it)
        if smudges && l.surface.clone.is_none() && !self.gpu_smudge {
            return Some("a smudging brush where the GPU doesn't smudge (a sketchbook)");
        }
        // (an engine that moves the paint there reads it as it goes: the GPU does that
        // in its one-dab-at-a-time pass, where it has one)
        if !self.gpu_smudge
            && self
                .strands
                .and_then(|s| s.engine)
                .is_some_and(|e| e.reads_paint())
        {
            return Some("an engine that moves the paint where the GPU doesn't smudge");
        }
        // (an adjustment layer is only ever painted through its mask)
        if l.props.adjust.is_some() && !l.editing_mask {
            return Some("an adjustment layer's own pixels");
        }
        None
    }

    /// Why the stroke in progress (or the last one) is painted here, not on the GPU (#960);
    /// None: the GPU's, or not decided yet. [`Painter::gpu_stroke_to_cpu`] says so too.
    pub fn cpu_why(&self) -> Option<&'static str> {
        self.cpu_why
    }

    /// The picture the clone stroke in progress copies from, as tiles (premultiplied: the
    /// layer as it was when the stroke began, or what you see), for the GPU to copy from
    /// (None: not a clone stroke).
    pub fn gpu_clone_source(&self) -> Option<CloneTiles> {
        let id = self.stroking?;
        let l = self.layers.iter().find(|l| l.id == id)?;
        let src = l.surface.clone.as_ref()?;
        Some(src.tiles(&l.surface))
    }

    /// Whether the GPU stroke in progress is a blend stroke (its dabs go into a buffer laid
    /// over the layer: see [`gpu_dabs::GpuBlend`]).
    pub fn gpu_blends(&self) -> bool {
        self.stroking.is_some_and(|id| {
            self.layers
                .iter()
                .any(|l| l.id == id && l.surface.gpu.is_some() && l.surface.blend.is_some())
        })
    }

    /// Whether the GPU stroke in progress is read back as it's drawn: its layer is styled
    /// (its look is made here, from its pixels and its mask), or it's a sketchbook's, so the tiles the GPU paints
    /// come back to the painter batch by batch ([`Painter::gpu_land_live`]).
    pub fn gpu_stroke_live(&self) -> bool {
        // (an unbounded painter's picture, a sketchbook's, is made from its tiles too)
        self.stroking.is_some_and(|id| {
            self.layers.iter().any(|l| {
                l.id == id
                    && l.surface.gpu.is_some()
                    && (self.unbounded
                        || (l.props.style.any() && l.props.adjust.is_none() && !self.gpu_styling))
            })
        })
    }

    /// Layer `id`'s tiles at `keys` marked changed (its styled look made again around them).
    pub fn mark_changed(&mut self, id: u32, keys: &[(i32, i32)]) {
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
            l.surface.dirty.extend(keys.iter().copied());
        }
    }

    /// Whether the GPU makes the styled look of the next GPU strokes' layer (it's styled with
    /// what the GPU makes: see `style::LayerStyle::gpu`): their tiles aren't read back as
    /// they're drawn, and the GPU's styled tiles are taken when they end
    /// ([`Painter::adopt_styled`]).
    pub fn set_gpu_styling(&mut self, on: bool) {
        self.gpu_styling = on;
    }

    /// Layer `id`'s styled tiles at their keys as made elsewhere (the GPU, for a stroke it
    /// painted and styled): kept as the painter's own (None: nothing there). False where the
    /// painter has no styled pixels kept for it as it's styled now (it makes them itself).
    pub fn adopt_styled(&mut self, id: u32, tiles: GpuTiles) -> bool {
        let Some(l) = self.layers.iter_mut().find(|l| l.id == id) else {
            return false;
        };
        let (style, drawing) = (l.props.style, l.drawing);
        let Some(st) = l.styled.as_mut() else {
            return false;
        };
        if st.style != style || st.drawing != drawing || st.pending {
            return false;
        }
        for (k, px) in tiles {
            match px {
                Some(px) => {
                    st.tiles.insert(k, px);
                }
                None => {
                    st.tiles.remove(&k);
                }
            }
        }
        true
    }

    /// Tiles of the GPU stroke in progress, read back as it's drawn, put in its layer (each
    /// remembered for undo first, and marked changed, so a styled layer's look is made again
    /// around them). Off the canvas: left to the stroke's end. The stroke still ends as a GPU
    /// stroke does ([`Painter::end_stroke_gpu`] reads every tile again).
    ///
    /// `show`: marked changed now (the painter's look or picture is made from them: a
    /// styled layer, a sketchbook). Otherwise they're marked when the stroke ends: the GPU
    /// has them already, and a blank one marked now would be let go there while dabs still
    /// waiting to be painted on it.
    ///
    /// `at`: the batch of dabs ([`Painter::gpu_batches`]) the tiles are known to have at least
    /// (read after it was sent; a tile a later batch reached is read again at the end).
    /// Whether the GPU stroke in progress may end with its last tiles from the GPU later
    /// ([`Painter::set_gpu_end_later`]): nothing at its end is made here from them (no wash
    /// settling, no stamp put down).
    pub fn gpu_end_can_wait(&self) -> bool {
        self.wash.is_none() && !self.stamp
    }

    /// The GPU stroke about to end ([`Painter::end_stroke_gpu`]) has its last tiles from the
    /// GPU later, not now (#959: the pen's lift doesn't wait for the GPU): what `read` gives
    /// back then (an empty list) stands for them; the stroke is recorded for undo now (its
    /// snapshot is of the tiles as they were), and the tiles go in with
    /// [`Painter::gpu_land_late`]. Until then the painter's own pixels there are behind the
    /// GPU's: whatever reads them lands them first.
    pub fn set_gpu_end_later(&mut self, later: bool) {
        self.gpu_end_later = later;
    }

    /// Whether a GPU stroke's paint off the canvas is still being painted aside.
    pub fn off_canvas_pending(&self) -> bool {
        !self.off_late.is_empty()
    }

    /// A GPU stroke's paint off the canvas, painted aside as it ended, put in: what's done
    /// (`wait`: all of it, waiting for what isn't). Whether there's any still to come.
    pub fn land_off_canvas(&mut self, wait: bool) -> bool {
        let mut i = 0;
        while i < self.off_late.len() {
            if !wait && !self.off_late[i].2.is_finished() {
                i += 1;
                continue;
            }
            let (id, mask, job) = self.off_late.remove(i);
            // (a painting that failed: the tiles stay as they were)
            let Ok(tiles) = job.join() else {
                continue;
            };
            if let Some(l) = self.layers.iter_mut().find(|l| l.id == id) {
                // (on the surface the stroke was on: the mask, or the colour)
                let s = match (l.editing_mask == mask, l.mask.as_mut()) {
                    (true, _) | (false, None) => &mut l.surface,
                    (false, Some(m)) => m,
                };
                put_off_canvas(s, tiles);
            }
        }
        !self.off_late.is_empty()
    }

    /// A GPU stroke that ended with its tiles to come ([`Painter::set_gpu_end_later`]): they
    /// go in now (None: nothing there), as the GPU has them, on the layer and surface (its
    /// colour or its mask) the stroke was on.
    pub fn gpu_land_late(&mut self, tiles: GpuTiles) {
        let on = self.on_canvas();
        let Some((layer, mask, drawing)) = self.gpu_late.take() else {
            return;
        };
        let Some(l) = self.layers.iter_mut().find(|l| l.id == layer) else {
            return;
        };
        // (another drawing showing on the layer by now, a frame further: the stroke's colour
        // tiles go to the drawing it was drawn on, kept, #1145)
        if !mask && drawing != 0 && l.drawing != drawing {
            if let Some(kept) = self.cels.get_mut(&drawing) {
                for (k, px) in tiles.into_iter().filter(|t| on(&t.0)) {
                    match px {
                        Some(px) => {
                            kept.insert(k, px);
                        }
                        None => {
                            kept.remove(&k);
                        }
                    }
                }
            }
            return;
        }
        // (the surface the stroke was on: the mask, or the colour, whichever is edited now)
        let s = if mask == l.editing_mask {
            &mut l.surface
        } else if let Some(m) = l.mask.as_mut() {
            m
        } else {
            return;
        };
        for (k, px) in tiles.into_iter().filter(|t| on(&t.0)) {
            s.dirty.insert(k);
            match px {
                Some(px) => {
                    s.tiles.insert(k, px);
                }
                None => {
                    s.tiles.remove(&k);
                }
            }
        }
    }

    /// A check found these tiles of `layer`'s colour different on the GPU, where they show
    /// as drawn: the painter's put right from there (the drawing it shows), and noted as
    /// changed (they go to others drawing together, and to the file). Not an undo step:
    /// undoing the stroke still takes it all back. Whether any changed.
    pub fn mend_from_gpu(&mut self, layer: u32, tiles: GpuTiles) -> bool {
        let on = self.on_canvas();
        let Some(i) = self.index_of(layer) else {
            return false;
        };
        let drawing = self.layers[i].drawing;
        let s = self.layers[i].colour_mut();
        let mut keys = Vec::new();
        for (k, px) in tiles.into_iter().filter(|t| on(&t.0)) {
            s.dirty.insert(k);
            match px {
                Some(px) => {
                    s.tiles.insert(k, px);
                }
                None => {
                    s.tiles.remove(&k);
                }
            }
            keys.push(k);
        }
        if keys.is_empty() {
            return false;
        }
        self.mark_layer(i);
        if let Some(m) = &mut self.edited {
            m.entry(drawing).or_default().extend(keys);
        }
        true
    }

    /// The tiles a GPU stroke left to come ([`Painter::set_gpu_end_later`]) won't: the
    /// painter's own stand.
    pub fn gpu_late_lost(&mut self) {
        self.gpu_late = None;
    }

    pub fn gpu_land_live(&mut self, tiles: GpuTiles, show: bool, at: u32) {
        let Some(id) = self.stroking else {
            return;
        };
        let on = self.on_canvas();
        let Some(l) = self
            .layers
            .iter_mut()
            .find(|l| l.id == id && l.surface.gpu.is_some())
        else {
            return;
        };
        let s = &mut l.surface;
        for (k, px) in tiles.into_iter().filter(|t| on(&t.0)) {
            s.remember(k);
            if show {
                s.dirty.insert(k);
            }
            s.gpu_landed.insert(k, at.min(s.gpu_sends));
            match px {
                Some(px) => {
                    s.tiles.insert(k, px);
                }
                None => {
                    s.tiles.remove(&k);
                }
            }
        }
    }

    /// Whether a tile is on the canvas (an unbounded painter's: every one).
    fn on_canvas(&self) -> impl Fn(&TileKey) -> bool + use<> {
        let (tw, th) = (
            self.width.div_ceil(TILE_SIZE as u32) as i32,
            self.height.div_ceil(TILE_SIZE as u32) as i32,
        );
        let all = self.unbounded;
        move |&(x, y): &TileKey| all || (x >= 0 && y >= 0 && x < tw && y < th)
    }

    /// Layer `id`'s tile at `key` as strokes paint it: its colour, or its mask while that's
    /// painted.
    pub fn painted_tile(&self, id: u32, key: (i32, i32)) -> Option<&TilePixels> {
        let l = self.layers.iter().find(|l| l.id == id)?;
        l.surface.tiles.get(&key).map(|t| &**t)
    }

    /// Every tile of layer `id` as strokes paint it (see [`Painter::painted_tile`]).
    pub fn painted_tiles(&self, id: u32) -> Vec<((i32, i32), &TilePixels)> {
        self.layers
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.surface.tiles.iter().map(|(k, t)| (*k, &**t)).collect())
            .unwrap_or_default()
    }

    /// The stroke in progress painted here from now on, not by the GPU (which couldn't take
    /// its dabs): what it had so far is painted now, so the stroke shows as it's drawn, not
    /// only when it ends. False: no GPU stroke.
    pub fn gpu_stroke_to_cpu(&mut self) -> bool {
        self.land_off_canvas(true);
        let Some(id) = self.stroking else {
            return false;
        };
        let Some(l) = self.layers.iter_mut().find(|l| l.id == id) else {
            return false;
        };
        let Some(all) = l.surface.gpu.take() else {
            return false;
        };
        l.surface.gpu_sent = 0;
        unland(&mut l.surface);
        lay_all_blended(&mut l.surface, &all);
        // (every tile the GPU painted goes up again: what's here now)
        l.surface.dirty.extend(gpu_keys(&all));
        true
    }

    /// The GPU stroke's dabs worked out since the last call (None: no GPU stroke, or none).
    pub fn take_gpu_dabs(&mut self) -> Option<gpu_dabs::GpuDabs> {
        let id = self.stroking?;
        let l = self.layers.iter_mut().find(|l| l.id == id)?;
        let all = l.surface.gpu.as_ref()?;
        let sent = l.surface.gpu_sent;
        if sent >= all.len() {
            return None;
        }
        let mut b = gpu_dabs::batch(id, &all[sent..]);
        let mut reached: Vec<TileKey> = gpu_keys(&all[sent..]);
        l.surface.gpu_sent = all.len();
        b.blend = gpu_blend_batch(&mut l.surface, id, &reached);
        if let Some(bl) = &b.blend {
            reached = bl.keys.clone();
        }
        l.surface.gpu_sends += 1;
        let n = l.surface.gpu_sends;
        l.surface
            .gpu_touch
            .extend(reached.into_iter().map(|k| (k, n)));
        Some(b)
    }

    /// How many batches of the GPU stroke in progress have been handed out
    /// ([`Painter::take_gpu_dabs`]): tiles read after now have at least those
    /// ([`Painter::gpu_land_live`]). 0: no GPU stroke.
    pub fn gpu_batches(&self) -> u32 {
        self.stroking
            .and_then(|id| self.layers.iter().find(|l| l.id == id))
            .filter(|l| l.surface.gpu.is_some())
            .map_or(0, |l| l.surface.gpu_sends)
    }

    /// Tiles of the GPU stroke in progress the brush has left (no batch has reached them for
    /// a few batches) and that haven't been read back since it last did, at most `most`, the
    /// longest left first: read back as it goes ([`Painter::gpu_land_live`]), the pen's lift
    /// has only the rest to read.
    pub fn gpu_settled(&self, most: usize) -> Vec<(i32, i32)> {
        const LEFT_FOR: u32 = 3;
        let Some(id) = self.stroking else {
            return Vec::new();
        };
        let on = self.on_canvas();
        let Some(l) = self
            .layers
            .iter()
            .find(|l| l.id == id && l.surface.gpu.is_some())
        else {
            return Vec::new();
        };
        let s = &l.surface;
        let mut keys: Vec<(u32, TileKey)> = s
            .gpu_touch
            .iter()
            .filter(|(k, last)| {
                **last + LEFT_FOR <= s.gpu_sends
                    && on(k)
                    && s.gpu_landed.get(*k).is_none_or(|at| at < *last)
            })
            .map(|(k, last)| (*last, *k))
            .collect();
        keys.sort_unstable();
        keys.into_iter().take(most).map(|(_, k)| k).collect()
    }

    fn push_undo(&mut self, mut e: Edit) {
        // paint on a text or line layer makes it a plain one (undo brings it back)
        self.rasterize_painted(&mut e, true);
        // and paint over editable strokes makes them plain pixels (see `lines`)
        self.taint(&mut e);
        self.push_step(e);
    }

    /// [`Self::push_undo`] for line edits: text still becomes plain, line layers stay.
    fn push_line_step(&mut self, mut e: Edit) {
        self.rasterize_painted(&mut e, false);
        self.push_step(e);
    }

    /// [`Self::push_undo`] without that (the text tool's own steps).
    fn push_step(&mut self, mut e: Edit) {
        self.edits += 1;
        self.tag_drawings(&mut e);
        self.note_edited(&e);
        self.undo.push(e);
        self.dropped = (self.undo.len() > self.undo_limit).then(|| self.undo.remove(0));
        self.redo.clear();
    }

    /// Erase the active layer (undoable). Returns false if it was already empty.
    pub fn clear(&mut self) -> bool {
        let active = self.active;
        let Some(l) = self.layer_mut(active) else {
            return false;
        };
        if l.surface.tiles.is_empty() || l.props.locked {
            return false;
        }
        if let Some(sel) = self.selection.clone() {
            // clear only what's selected
            let (w, h) = (self.width as usize, self.height as usize);
            let ts = TILE_SIZE;
            let Some(l) = self.layers.iter().find(|l| l.id == active) else {
                return false;
            };
            let mut snap = Snapshot::new();
            for (&key, tile) in &l.surface.tiles {
                let mut t = tile.clone();
                let mut changed = false;
                for (py, row) in t.iter_mut().enumerate() {
                    for (px, p) in row.iter_mut().enumerate() {
                        let (cx, cy) = (
                            key.0 as i64 * ts as i64 + px as i64,
                            key.1 as i64 * ts as i64 + py as i64,
                        );
                        if cx >= 0
                            && cy >= 0
                            && (cx as usize) < w
                            && (cy as usize) < h
                            && sel[cy as usize * w + cx as usize] > 0
                            && p[3] > 0
                        {
                            // a feathered edge clears only partly
                            let k = sel[cy as usize * w + cx as usize] as f32 / 255.0;
                            *p = lerp_px(*p, [0; 4], k);
                            changed = true;
                        }
                    }
                }
                if changed {
                    snap.insert(key, Some(t));
                }
            }
            if snap.is_empty() {
                return false;
            }
            self.perform(Edit::Tiles {
                drawing: 0,
                layer: active,
                mask: self.editing_mask(active),
                snap,
            });
            return true;
        }
        let Some(l) = self.layers.iter_mut().find(|l| l.id == active) else {
            return false;
        };
        let snap: Snapshot = l.surface.tiles.drain().map(|(k, t)| (k, Some(t))).collect();
        l.surface.dirty.extend(snap.keys().copied());
        self.push_undo(Edit::Tiles {
            drawing: 0,
            layer: active,
            mask: self.editing_mask(active),
            snap,
        });
        true
    }

    // ---- fill ----

    /// Flood-fill the active layer from canvas point (x, y) with sRGB colour
    /// `rgb` at `opacity`. The region is every connected pixel within
    /// `tolerance` (0–1, per channel) of the clicked colour, sampled from what
    /// you see (`all_layers`) or the active layer alone; it then grows by
    /// `grow` px so it tucks under soft line edges. Paint goes *behind* what
    /// the layer already has, so lines stay on top. One undo step; false if
    /// nothing changed (or the layer is locked/hidden).
    // pixel loops index tiles by (row, col) and map them to canvas coordinates
    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    pub fn fill(
        &mut self,
        x: u32,
        y: u32,
        rgb: [u8; 3],
        opacity: f32,
        tolerance: f32,
        all_layers: bool,
        grow: u32,
        gap: u32,
    ) -> bool {
        self.fill_from(x, y, rgb, opacity, tolerance, all_layers, grow, gap, &[])
    }

    /// While on, paint landing on a drawing's editable strokes goes into its base, under
    /// them, and they stay editable (a fill: Redraw at a higher resolution can still draw
    /// them again); off (as for filters and transforms, which change the strokes' own
    /// pixels), they become plain pixels.
    pub fn set_fold_into_base(&mut self, on: bool) {
        self.fold_into_base = on;
    }

    /// `fill`, but the region comes from the `reference` layers' own pixels (a
    /// line-art layer, as a reference layer; with its tone lines, several, seen
    /// together as stacked) while the paint still goes on the active layer. None,
    /// or only missing layers, falls back to `fill`.
    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    pub fn fill_from(
        &mut self,
        x: u32,
        y: u32,
        rgb: [u8; 3],
        opacity: f32,
        tolerance: f32,
        all_layers: bool,
        grow: u32,
        gap: u32,
        reference: &[u32],
    ) -> bool {
        // (what it paints over editable strokes goes under them: see `set_fold_into_base`)
        let was = self.fold_into_base;
        self.fold_into_base = true;
        let r = self.fill_from_inner(
            x, y, rgb, opacity, tolerance, all_layers, grow, gap, reference,
        );
        self.fold_into_base = was;
        r
    }

    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    fn fill_from_inner(
        &mut self,
        x: u32,
        y: u32,
        rgb: [u8; 3],
        opacity: f32,
        tolerance: f32,
        all_layers: bool,
        grow: u32,
        gap: u32,
        reference: &[u32],
    ) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        if self.stroking.is_some() || x as usize >= w || y as usize >= h {
            return false;
        }
        let active = self.active;
        let Some(li) = self.index_of(active) else {
            return false;
        };
        if self.layers[li].props.locked || !self.shown(li) {
            return false;
        }
        let source = self.lines_source(li, all_layers, reference);
        let tol = (tolerance.clamp(0.0, 1.0) * 255.0) as i32;
        let flood = flood_closed(
            &source,
            w,
            h,
            x as usize,
            y as usize,
            tol,
            gap as usize,
            self.wrap,
        );
        let mut mask = grow_mask(&flood, w, h, grow as usize);
        // (filling under the lines: on under their soft edges and tapered tips too, so no
        // light halo or sliver is left between the fill and a line, #1125)
        if grow > 0 {
            let seed = source[y as usize * w + x as usize];
            soak_edges(&mut mask, &source, w, h, seed, tol, SOAK_REACH);
        }
        if let Some(sel) = &self.selection {
            for (m, &s) in mask.iter_mut().zip(sel) {
                *m &= s > 0;
            }
        }
        // 2. paint behind the layer's pixels, tile by tile
        let fill = premul_fix15(
            [
                rgb[0] as f32 / 255.0,
                rgb[1] as f32 / 255.0,
                rgb[2] as f32 / 255.0,
            ],
            opacity.clamp(0.0, 1.0),
        );
        let alpha_lock = self.layers[li].props.alpha_lock;
        let soft = self.selection.clone();
        let ts = TILE_SIZE;
        let mut keys: HashSet<TileKey> = HashSet::new();
        for (i, &m) in mask.iter().enumerate() {
            if m {
                keys.insert(((i % w / ts) as i32, (i / w / ts) as i32));
            }
        }
        let mut snap = Snapshot::new();
        let l = &mut self.layers[li];
        for key in keys {
            let mut tile = l
                .surface
                .tiles
                .get(&key)
                .cloned()
                .unwrap_or_else(empty_tile);
            let mut changed = false;
            for py in 0..ts {
                for px in 0..ts {
                    let (cx, cy) = (key.0 as usize * ts + px, key.1 as usize * ts + py);
                    if cx >= w || cy >= h || !mask[cy * w + cx] {
                        continue;
                    }
                    let d = tile[py][px];
                    if alpha_lock && d[3] == 0 {
                        continue;
                    }
                    // the area clicked takes the fill (a filled area filled again changes
                    // colour); the ring grown round it goes behind, so lines' soft edges
                    // stay on top ("destination over")
                    let out = if alpha_lock {
                        let (_, a) = unpremul_srgb(d);
                        let c = unpremul_srgb(fill).0;
                        premul_fix15(c, a)
                    } else if flood[cy * w + cx] {
                        merge_pixel(d, fill, 1.0, Blend::Normal)
                    } else {
                        merge_pixel(fill, d, 1.0, Blend::Normal)
                    };
                    // a feathered selection edge gets part of the fill
                    let out = soft
                        .as_ref()
                        .map_or(out, |s| lerp_px(d, out, s[cy * w + cx] as f32 / 255.0));
                    if out != d {
                        tile[py][px] = out;
                        changed = true;
                    }
                }
            }
            if changed {
                snap.insert(key, Some(tile));
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: active,
            mask: self.editing_mask(active),
            snap,
        });
        true
    }

    /// What a fill's region is found in: the `reference` layers' own pixels (several seen
    /// together, bottom to top, each over what's under it), or with none of them there,
    /// layer `li`'s (what you see with `all_layers`).
    fn lines_source(&mut self, li: usize, all_layers: bool, reference: &[u32]) -> Vec<[u8; 4]> {
        let mut refs: Vec<usize> = reference
            .iter()
            .filter_map(|&id| self.index_of(id))
            .collect();
        refs.sort_unstable();
        refs.dedup();
        match refs.as_slice() {
            [] => self.sample_source(li, all_layers),
            [ri] => self.sample_source(*ri, false),
            many => {
                let mut out = self.sample_source(many[0], false);
                for &ri in &many[1..] {
                    let top = self.sample_source(ri, false);
                    for (o, t) in out.iter_mut().zip(&top) {
                        *o = over_rgba8(*t, *o);
                    }
                }
                out
            }
        }
    }

    /// Every closed area of the lines filled at once on the active layer, each in its own
    /// colour (`colour(k)` for the `k`th, top to bottom, left to right), as a fill clicked
    /// in each would be: its lines from the `reference` layers (none: the active layer's
    /// own pixels), gaps up to `gap` px closed, the colour grown `grow` px under the lines.
    /// Left out: the lines themselves, the area round the drawing (any area touching the
    /// canvas's edge) and specks under `min` px. Opaque, within the selection. One undo
    /// step; how many areas were filled (0: nothing changed).
    // pixel loops index tiles by (row, col) and map them to canvas coordinates
    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    pub fn fill_regions(
        &mut self,
        tolerance: f32,
        grow: u32,
        gap: u32,
        min: u32,
        reference: &[u32],
        colour: &dyn Fn(usize) -> [u8; 3],
    ) -> usize {
        let (w, h) = (self.width as usize, self.height as usize);
        if self.stroking.is_some() || w == 0 || h == 0 {
            return 0;
        }
        let active = self.active;
        let Some(li) = self.index_of(active) else {
            return 0;
        };
        if self.layers[li].props.locked || !self.shown(li) {
            return 0;
        }
        let source = self.lines_source(li, false, reference);
        // 1. the lines: what a click on an empty spot wouldn't take, thickened by the gap
        let tol = (tolerance.clamp(0.0, 1.0) * 255.0) as i32;
        let line: Vec<bool> = source
            .iter()
            .map(|p| p.iter().any(|&v| v as i32 > tol))
            .collect();
        let wall = grow_mask(&line, w, h, gap as usize);
        // 2. the areas between them
        let (mut labels, sizes) = label_areas(&wall, w);
        // the ones kept, numbered in the order found (0: not filled)
        let mut outside = vec![false; sizes.len()];
        for x in 0..w {
            outside[labels[x] as usize] = true;
            outside[labels[(h - 1) * w + x] as usize] = true;
        }
        for y in 0..h {
            outside[labels[y * w] as usize] = true;
            outside[labels[y * w + w - 1] as usize] = true;
        }
        let mut index = vec![0u32; sizes.len()];
        let mut fills: Vec<[u16; 4]> = vec![[0; 4]];
        for l in 1..sizes.len() {
            if !outside[l] && sizes[l] >= min {
                let c = colour(fills.len() - 1);
                index[l] = fills.len() as u32;
                fills.push(premul_fix15(
                    [
                        c[0] as f32 / 255.0,
                        c[1] as f32 / 255.0,
                        c[2] as f32 / 255.0,
                    ],
                    1.0,
                ));
            }
        }
        if fills.len() == 1 {
            return 0;
        }
        // (specks aren't areas: whichever area they're in the corner of takes them)
        if gap > 0 {
            for l in &mut labels {
                if !outside[*l as usize] && sizes[*l as usize] < min {
                    *l = 0;
                }
            }
        }
        // 3. each area grown back to its lines (by the gap) and under them (by `grow`), the
        // nearest area taking each pixel (as far as squares go, as `grow_mask`); `reach` is
        // how far it grew (0 inside)
        // (first back to their lines, into the sharp corners too, then under the lines)
        let gap16 = gap.min(u16::MAX as u32 / 2) as u16;
        let mut reach = grow_labels(&mut labels, w, h, gap16);
        if gap > 0 {
            into_corners(&mut labels, &line, w, h, gap as usize);
            for (r, &l) in reach.iter_mut().zip(&labels) {
                if l != 0 {
                    *r = (*r).min(gap16);
                }
            }
        }
        let under = grow_labels(&mut labels, w, h, grow.min(u16::MAX as u32 / 2) as u16);
        for (r, u) in reach.iter_mut().zip(under) {
            if u > 0 {
                *r = gap16.saturating_add(u);
            }
        }
        let soft = self.selection.clone();
        let alpha_lock = self.layers[li].props.alpha_lock;
        let ts = TILE_SIZE;
        let mut snap = Snapshot::new();
        let l = &mut self.layers[li];
        for ty in 0..h.div_ceil(ts) {
            for tx in 0..w.div_ceil(ts) {
                let key = (tx as i32, ty as i32);
                let mut tile: Option<Box<TilePixels>> = None;
                for py in 0..ts {
                    let cy = ty * ts + py;
                    if cy >= h {
                        break;
                    }
                    for px in 0..ts {
                        let cx = tx * ts + px;
                        if cx >= w {
                            break;
                        }
                        let i = cy * w + cx;
                        let k = index[labels[i] as usize];
                        if k == 0 || soft.as_ref().is_some_and(|s| s[i] == 0) {
                            continue;
                        }
                        let t = tile.get_or_insert_with(|| {
                            l.surface
                                .tiles
                                .get(&key)
                                .cloned()
                                .unwrap_or_else(empty_tile)
                        });
                        let d = t[py][px];
                        if alpha_lock && d[3] == 0 {
                            continue;
                        }
                        let fill = fills[k as usize];
                        // inside and up to the lines the fill takes it; under them it goes
                        // behind, as `fill_from`
                        let out = if alpha_lock {
                            premul_fix15(unpremul_srgb(fill).0, unpremul_srgb(d).1)
                        } else if reach[i] as u32 <= gap {
                            merge_pixel(d, fill, 1.0, Blend::Normal)
                        } else {
                            merge_pixel(fill, d, 1.0, Blend::Normal)
                        };
                        let out = soft
                            .as_ref()
                            .map_or(out, |s| lerp_px(d, out, s[i] as f32 / 255.0));
                        t[py][px] = out;
                    }
                }
                if let Some(t) = tile
                    && l.surface.tiles.get(&key).is_none_or(|was| **was != *t)
                {
                    snap.insert(key, Some(t));
                }
            }
        }
        if snap.is_empty() {
            return 0;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: active,
            mask: self.editing_mask(active),
            snap,
        });
        fills.len() - 1
    }

    /// Paint `rgb` at `opacity` over the active layer wherever `coverage`
    /// (one byte per canvas pixel, 0–255, anti-aliased edges allowed) says so:
    /// the lasso fill. Normal blending, on top of what's there; respects the
    /// selection and alpha lock. One undo step; false if nothing changed.
    // pixel loops index tiles by (row, col) and map them to canvas coordinates
    #[allow(clippy::needless_range_loop)]
    pub fn fill_mask(&mut self, coverage: &[u8], rgb: [u8; 3], opacity: f32) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        if self.stroking.is_some() || coverage.len() != w * h || !self.idle() {
            return false;
        }
        let active = self.active;
        let Some(li) = self.index_of(active) else {
            return false;
        };
        if self.layers[li].props.locked || !self.shown(li) {
            return false;
        }
        let color = [
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
        ];
        let opacity = opacity.clamp(0.0, 1.0);
        let alpha_lock = self.layers[li].props.alpha_lock;
        let sel = self.selection.clone();
        let ts = TILE_SIZE;
        let mut keys: HashSet<TileKey> = HashSet::new();
        for (i, &c) in coverage.iter().enumerate() {
            if c > 0 && sel.as_ref().is_none_or(|s| s[i] > 0) {
                keys.insert(((i % w / ts) as i32, (i / w / ts) as i32));
            }
        }
        let mut snap = Snapshot::new();
        let l = &mut self.layers[li];
        for key in keys {
            let mut tile = l
                .surface
                .tiles
                .get(&key)
                .cloned()
                .unwrap_or_else(empty_tile);
            let mut changed = false;
            for py in 0..ts {
                for px in 0..ts {
                    let (cx, cy) = (key.0 as usize * ts + px, key.1 as usize * ts + py);
                    if cx >= w || cy >= h {
                        continue;
                    }
                    let i = cy * w + cx;
                    if coverage[i] == 0 || sel.as_ref().is_some_and(|s| s[i] == 0) {
                        continue;
                    }
                    let d = tile[py][px];
                    if alpha_lock && d[3] == 0 {
                        continue;
                    }
                    let a = opacity * coverage[i] as f32 / 255.0
                        * sel.as_ref().map_or(1.0, |s| s[i] as f32 / 255.0);
                    let src = premul_fix15(color, a);
                    let mut out = merge_pixel(d, src, 1.0, Blend::Normal);
                    if alpha_lock {
                        // keep the layer's own transparency: only the colour changes
                        let (c, _) = unpremul_srgb(out);
                        out = premul_fix15(c, unpremul_srgb(d).1);
                    }
                    if out != d {
                        tile[py][px] = out;
                        changed = true;
                    }
                }
            }
            if changed {
                snap.insert(key, Some(tile));
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: active,
            mask: self.editing_mask(active),
            snap,
        });
        true
    }

    /// Cut the shape `coverage` (one byte per canvas pixel, 0–255, anti-aliased
    /// edges allowed) out of the active layer: the lasso fill's erase mode. Partly
    /// covered pixels lose part of their paint; respects the selection. Nothing on
    /// an alpha-locked layer (its transparency can't change). One undo step; false
    /// if nothing changed.
    pub fn erase_mask(&mut self, coverage: &[u8]) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        if self.stroking.is_some() || coverage.len() != w * h || !self.idle() {
            return false;
        }
        let active = self.active;
        let Some(li) = self.index_of(active) else {
            return false;
        };
        let props = &self.layers[li].props;
        if props.locked || props.alpha_lock || !self.shown(li) {
            return false;
        }
        let sel = self.selection.clone();
        let ts = TILE_SIZE;
        let mut snap = Snapshot::new();
        for (&key, tile) in &self.layers[li].surface.tiles {
            let mut t = tile.clone();
            let mut changed = false;
            for (py, row) in t.iter_mut().enumerate() {
                for (px, p) in row.iter_mut().enumerate() {
                    let (cx, cy) = (
                        key.0 as i64 * ts as i64 + px as i64,
                        key.1 as i64 * ts as i64 + py as i64,
                    );
                    if p[3] == 0 || cx < 0 || cy < 0 || cx as usize >= w || cy as usize >= h {
                        continue;
                    }
                    let i = cy as usize * w + cx as usize;
                    let k = coverage[i] as f32 / 255.0
                        * sel.as_ref().map_or(1.0, |s| s[i] as f32 / 255.0);
                    if k <= 0.0 {
                        continue;
                    }
                    let out = lerp_px(*p, [0; 4], k);
                    if out != *p {
                        *p = out;
                        changed = true;
                    }
                }
            }
            if changed {
                snap.insert(key, Some(t));
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.perform(Edit::Tiles {
            drawing: 0,
            layer: active,
            mask: self.editing_mask(active),
            snap,
        });
        true
    }

    /// Fill the selection with `rgb` at `opacity` on the active layer (soft edges
    /// partly): one undo step. False if there's no selection or nothing changed.
    pub fn fill_selection(&mut self, rgb: [u8; 3], opacity: f32) -> bool {
        if self.selection.is_none() {
            return false;
        }
        let n = (self.width * self.height) as usize;
        let ok = self.fill_mask(&vec![255; n], rgb, opacity);
        if ok {
            self.sel_fill_at = Some(self.edits);
        }
        ok
    }

    /// Join the last two undo steps into one (a stroke and the fill that closed it).
    /// Put a step of the app's own in the history (see [`Edit::Note`]); `id` > 0.
    pub fn push_note(&mut self, id: u32) -> bool {
        if id == 0 || self.stroking.is_some() {
            return false;
        }
        self.push_undo(Edit::Note(id));
        true
    }

    /// Every note of the step the next undo / redo goes back over (steps joined together
    /// can hold several).
    pub fn undo_notes(&self) -> Vec<u32> {
        self.undo.last().map_or_else(Vec::new, edit_notes)
    }
    pub fn redo_notes(&self) -> Vec<u32> {
        self.redo.last().map_or_else(Vec::new, edit_notes)
    }

    /// The history, for a History panel: each step undo goes back over (oldest first), then
    /// each redo goes forward over (the next first): what kind of change it is, and the app's
    /// note on it (0: none).
    pub fn history_steps(&self) -> (Vec<Step>, Vec<Step>) {
        let one = |e: &Edit| (edit_kind(e), edit_note(e));
        (
            self.undo.iter().map(one).collect(),
            self.redo.iter().rev().map(one).collect(),
        )
    }

    /// The app's step the next undo / redo goes back over (0: none).
    pub fn undo_note(&self) -> u32 {
        self.undo.last().map_or(0, edit_note)
    }
    pub fn redo_note(&self) -> u32 {
        self.redo.last().map_or(0, edit_note)
    }

    pub fn join_last_edits(&mut self) -> bool {
        if self.undo.len() < 2 || self.stroking.is_some() {
            return false;
        }
        let (Some(newer), Some(older)) = (self.undo.pop(), self.undo.pop()) else {
            return false;
        };
        // undoing: the newer one first
        self.undo.push(Edit::Batch(vec![newer, older]));
        // the step the newer one pushed out has room again
        if let Some(d) = self.dropped.take() {
            self.undo.insert(0, d);
        }
        self.edits += 1;
        true
    }

    /// Whether the last selection fill is still the latest edit (so it can be
    /// filled again with another colour or the selection as it is now).
    pub fn selection_fill_live(&self) -> bool {
        self.sel_fill_at == Some(self.edits) && self.stroking.is_none()
    }

    /// Fill again, in place of the last selection fill (Procreate's Color Fill: a new
    /// colour, or shapes added to the selection, change the fill): still one undo
    /// step. False (and nothing done) if it isn't the latest edit any more.
    pub fn refill_selection(&mut self, rgb: [u8; 3], opacity: f32) -> bool {
        if !self.selection_fill_live() || !self.idle() {
            return false;
        }
        let Some(e) = self.undo.pop() else {
            return false;
        };
        // put the pixels back as they were before it (no redo for it)
        self.apply(e);
        self.edits += 1;
        self.sel_fill_at = None;
        self.fill_selection(rgb, opacity);
        true
    }

    /// Straight RGBA of every canvas pixel: what you see, or one layer's own pixels.
    // pixel loops index tiles by (row, col) and map them to canvas coordinates
    #[allow(clippy::needless_range_loop)]
    fn sample_source(&mut self, li: usize, all_layers: bool) -> Vec<[u8; 4]> {
        let (w, h) = (self.width as usize, self.height as usize);
        if all_layers {
            self.flush();
            self.rgba.as_chunks::<4>().0.to_vec()
        } else {
            let l = &self.layers[li];
            let ts = TILE_SIZE;
            let mut v = vec![[0u8; 4]; w * h];
            for (&(tx, ty), tile) in &l.surface.tiles {
                for py in 0..ts {
                    for px in 0..ts {
                        let (cx, cy) = (tx * ts as i32 + px as i32, ty * ts as i32 + py as i32);
                        if cx < 0 || cy < 0 || cx as usize >= w || cy as usize >= h {
                            continue;
                        }
                        let (c, a) = unpremul_srgb(tile[py][px]);
                        v[cy as usize * w + cx as usize] = [
                            (c[0] * 255.0) as u8,
                            (c[1] * 255.0) as u8,
                            (c[2] * 255.0) as u8,
                            (a * 255.0) as u8,
                        ];
                    }
                }
            }
            v
        }
    }

    // ---- selection ----

    /// Combine `new` (per canvas pixel) into the selection: 0 replace, 1 add,
    /// 2 subtract, 3 intersect. An empty result means no selection.
    fn combine_selection(&mut self, new: Vec<bool>, op: u8) -> bool {
        let n = (self.width * self.height) as usize;
        if new.len() != n {
            return false;
        }
        let cur = self.selection.take().unwrap_or_else(|| vec![0; n]);
        let out: Vec<u8> = cur
            .iter()
            .zip(&new)
            .map(|(&c, &m)| {
                let c = c > 0;
                let v = match op {
                    1 => c || m,
                    2 => c && !m,
                    3 => c && m,
                    _ => m,
                };
                if v { 255 } else { 0 }
            })
            .collect();
        if out.iter().any(|&v| v > 0) {
            self.selection = Some(out);
        }
        true
    }

    /// Set the selection from a mask (any byte > 127 = selected), combined by `op`.
    pub fn set_selection(&mut self, mask: &[u8], op: u8) -> bool {
        self.combine_selection(mask.iter().map(|&v| v > 127).collect(), op)
    }

    /// Magic wand: select the connected area of similar colour at (x, y).
    pub fn select_wand(
        &mut self,
        x: u32,
        y: u32,
        tolerance: f32,
        all_layers: bool,
        op: u8,
    ) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        let Some(li) = self.index_of(self.active) else {
            return false;
        };
        if x as usize >= w || y as usize >= h {
            return false;
        }
        let src = self.sample_source(li, all_layers);
        let tol = (tolerance.clamp(0.0, 1.0) * 255.0) as i32;
        // the same gap closing as fill, so grainy pencil outlines hold the selection in
        let m = flood_closed(&src, w, h, x as usize, y as usize, tol, 3, self.wrap);
        self.combine_selection(m, op)
    }

    /// The magic wand with its lines from the `reference` layers (a line-art layer and its
    /// tone lines, as the Fill takes them): the area they close round (x, y), gaps up to
    /// `gap` px closed, up to the lines. None of them there: as [`Self::select_wand`].
    #[allow(clippy::too_many_arguments)]
    pub fn select_wand_from(
        &mut self,
        x: u32,
        y: u32,
        tolerance: f32,
        gap: u32,
        reference: &[u32],
        op: u8,
    ) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        let Some(li) = self.index_of(self.active) else {
            return false;
        };
        if x as usize >= w || y as usize >= h {
            return false;
        }
        let src = self.lines_source(li, true, reference);
        let tol = (tolerance.clamp(0.0, 1.0) * 255.0) as i32;
        let m = flood_closed(
            &src,
            w,
            h,
            x as usize,
            y as usize,
            tol,
            gap as usize,
            self.wrap,
        );
        self.combine_selection(m, op)
    }

    /// Select every pixel of a similar colour to the one at (x, y), joined up
    /// or not (Photoshop's Color Range, Procreate's non-contiguous wand).
    pub fn select_colour_range(
        &mut self,
        x: u32,
        y: u32,
        tolerance: f32,
        all_layers: bool,
        op: u8,
    ) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        let Some(li) = self.index_of(self.active) else {
            return false;
        };
        if x as usize >= w || y as usize >= h {
            return false;
        }
        let src = self.sample_source(li, all_layers);
        let tol = (tolerance.clamp(0.0, 1.0) * 255.0) as i32;
        let seed = src[y as usize * w + x as usize];
        let m = src
            .iter()
            .map(|p| (0..4).all(|i| (p[i] as i32 - seed[i] as i32).abs() <= tol))
            .collect();
        self.combine_selection(m, op)
    }

    // ---- canvas size ----------------------------------------------------

    /// Change the canvas size (one undo step). Without `scale`, the drawing
    /// keeps its size and moves by (`dx`, `dy`): a crop, or more room; paint
    /// off the new canvas is dropped. With `scale`, the drawing is resized to
    /// fill the new canvas (`dx`, `dy` ignored). Every drawing changes (an
    /// animation's other frames too, the ones kept here) and every mask; text
    /// layers get the descriptions in `texts` (by layer id: the app moves their boxes).
    pub fn resize_canvas(
        &mut self,
        width: u32,
        height: u32,
        dx: i32,
        dy: i32,
        scale: bool,
        texts: &[(u32, String)],
    ) -> bool {
        self.resize_canvas_swapping(width, height, dx, dy, scale, texts, &[])
    }

    /// [`Painter::resize_canvas`] for an animation whose drawings live in the app's frame
    /// store, so its undo step doesn't hold every frame: each pair in `swaps` is a
    /// drawing and the id its resized copy was made under ([`Painter::resize_drawing_into`]).
    /// The step swaps the two here (the copies the engine holds: for a drawing showing,
    /// both must be here); the app swaps them in its store, so the drawing becomes the
    /// resized one, and the old one waits under the other id for undo. Undo and redo
    /// swap them back and forth: nothing is copied. Other drawings are resized here.
    #[allow(clippy::too_many_arguments)]
    pub fn resize_canvas_swapping(
        &mut self,
        width: u32,
        height: u32,
        dx: i32,
        dy: i32,
        scale: bool,
        texts: &[(u32, String)],
        swaps: &[(u32, u32)],
    ) -> bool {
        let swapped: HashSet<u32> = swaps.iter().flat_map(|&(a, b)| [a, b]).collect();
        if swaps.iter().any(|&(a, b)| a == 0 || b == 0 || a == b)
            || swapped.len() != swaps.len() * 2
        {
            return false;
        }
        if !self.idle() || width == 0 || height == 0 || width > SIDE_LIMIT || height > SIDE_LIMIT {
            return false;
        }
        if width == self.width && height == self.height && (scale || (dx == 0 && dy == 0)) {
            return false;
        }
        self.stop_mask_editing();
        // every layer's paint gets a drawing, so each one is resized by its drawing
        self.ensure_drawings();
        let (ow, oh) = (self.width, self.height);
        let redo = |t: &TileMap| {
            if scale {
                scale_tiles(t, ow, oh, width, height)
            } else {
                shift_tiles(t, dx, dy, width, height)
            }
        };
        // an animation's every drawing: the ones showing, and the other frames' kept here
        // (but not the ones swapped: they were resized one by one)
        let drawings = self
            .layers
            .iter()
            .filter(|l| l.drawing != 0)
            .map(|l| (l.drawing, &l.surface.tiles))
            .chain(self.cels.iter().map(|(&d, t)| (d, t)))
            .filter(|(d, _)| !swapped.contains(d))
            .map(|(d, t)| (d, redo(t)))
            .collect();
        let masks = self
            .layers
            .iter()
            .filter_map(|l| l.mask.as_ref().map(|m| (l.id, redo(&m.tiles))))
            .collect();
        let bases = self
            .bases
            .iter()
            .map(|(&d, b)| {
                (
                    d,
                    lines::transform_base(
                        b,
                        |t| redo(t),
                        |k| lines::moved_keys(k, ow, oh, width, height, dx, dy, scale),
                    ),
                )
            })
            .collect();
        let known: HashSet<u32> = self.layers.iter().map(|l| l.id).collect();
        let texts = texts
            .iter()
            .filter(|(id, _)| known.contains(id))
            .cloned()
            .collect();
        self.perform(Edit::Canvas {
            width,
            height,
            drawings,
            masks,
            texts,
            bases,
            swaps: swaps.to_vec(),
            colours: None,
        });
        true
    }

    /// Every colour of every drawing (on layers and kept: an animation's every frame) from
    /// the pixels' colour space ([`Painter::space`]) into `to`, keeping how the picture looks
    /// (`crates/colour`'s matrix, on linear light as tiles hold it). Colours the new space
    /// can't hold are clipped. One undo step ("Colours"); masks and text are left as they are.
    pub fn convert_colours(&mut self, to: colour::Space) -> bool {
        self.convert_colours_swapping(to, &[], &[])
    }

    /// The colour space the pixels are in.
    pub fn space(&self) -> colour::Space {
        self.space
    }

    /// Say which colour space the pixels are in, as a project file says (not an undo step;
    /// nothing is converted).
    pub fn set_space(&mut self, space: colour::Space) {
        self.space = space;
    }

    /// The matrix [`Painter::convert_colours`] takes from one colour space to another.
    pub fn space_matrix(from: colour::Space, to: colour::Space) -> [[f32; 3]; 3] {
        colour::matrix(from, to).map(|r| r.map(|v| v as f32))
    }

    /// [`Painter::convert_colours`] for an animation whose drawings live in the app's frame
    /// store: each pair in `swaps` is a drawing and the id its converted copy was made under
    /// ([`Painter::convert_drawing_into`]), swapped as [`Painter::resize_canvas_swapping`]
    /// swaps them. Text layers `texts` get these descriptions (their colours converted by
    /// the app) in the same step.
    pub fn convert_colours_swapping(
        &mut self,
        to: colour::Space,
        swaps: &[(u32, u32)],
        texts: &[(u32, String)],
    ) -> bool {
        let swapped: HashSet<u32> = swaps.iter().flat_map(|&(a, b)| [a, b]).collect();
        if swaps.iter().any(|&(a, b)| a == 0 || b == 0 || a == b)
            || swapped.len() != swaps.len() * 2
            || to == self.space
        {
            return false;
        }
        let m = Self::space_matrix(self.space, to);
        if !self.idle() {
            return false;
        }
        self.stop_mask_editing();
        self.ensure_drawings();
        let drawings = self
            .layers
            .iter()
            .filter(|l| l.drawing != 0)
            .map(|l| (l.drawing, &l.surface.tiles))
            .chain(self.cels.iter().map(|(&d, t)| (d, t)))
            .filter(|(d, _)| !swapped.contains(d))
            .map(|(d, t)| (d, convert_tiles(t, &m)))
            .collect();
        let bases = self
            .bases
            .iter()
            .map(|(&d, b)| {
                (
                    d,
                    lines::transform_base(b, |t| convert_tiles(t, &m), |k| vec![k]),
                )
            })
            .collect();
        let known: HashSet<u32> = self.layers.iter().map(|l| l.id).collect();
        let texts = texts
            .iter()
            .filter(|(id, _)| known.contains(id))
            .cloned()
            .collect();
        self.perform(Edit::Canvas {
            width: self.width,
            height: self.height,
            drawings,
            masks: Vec::new(),
            texts,
            bases,
            swaps: swaps.to_vec(),
            colours: Some((self.space, to)),
        });
        true
    }

    /// Make kept drawing `to` a copy of drawing `from` with its colours through `m` (as
    /// [`Painter::convert_colours`] converts them). Not an undo step: as
    /// [`Painter::resize_drawing_into`], for the frame store.
    pub fn convert_drawing_into(&mut self, from: u32, to: u32, m: [[f32; 3]; 3]) -> bool {
        if to == 0 || to == from || self.layers.iter().any(|l| l.drawing == to) {
            return false;
        }
        let Some(t) = self.drawing_tiles(from) else {
            return false;
        };
        let out = convert_tiles(t, &m);
        self.cels.insert(to, out);
        self.next_drawing = self.next_drawing.max(to + 1);
        true
    }

    /// Make kept drawing `to` a copy of drawing `from` resized for a canvas size change
    /// (as [`Painter::resize_canvas`] would resize it from the canvas size now). Not an
    /// undo step: the app sends it to its frame store, then swaps the two with
    /// [`Painter::resize_canvas_swapping`]. False if `from` isn't here (or `to` is
    /// showing, or a bad id).
    #[allow(clippy::too_many_arguments)]
    pub fn resize_drawing_into(
        &mut self,
        from: u32,
        to: u32,
        width: u32,
        height: u32,
        dx: i32,
        dy: i32,
        scale: bool,
    ) -> bool {
        if to == 0
            || to == from
            || width == 0
            || height == 0
            || width > SIDE_LIMIT
            || height > SIDE_LIMIT
        {
            return false;
        }
        if self.layers.iter().any(|l| l.drawing == to) {
            return false;
        }
        let Some(t) = self.drawing_tiles(from) else {
            return false;
        };
        let out = if scale {
            scale_tiles(t, self.width, self.height, width, height)
        } else {
            shift_tiles(t, dx, dy, width, height)
        };
        self.cels.insert(to, out);
        self.next_drawing = self.next_drawing.max(to + 1);
        true
    }

    /// The engine's copies of `a` and `b` trade places (a canvas size step swapping a
    /// drawing with its other size). One without the other here is out of date once the
    /// app swaps them in its store, so a kept one is let go (it comes back from there).
    fn swap_kept(&mut self, a: u32, b: u32) {
        let showing = |p: &Self, d: u32| p.layers.iter().any(|l| l.drawing == d);
        let (ha, hb) = (self.has_drawing(a), self.has_drawing(b));
        if ha && hb {
            if showing(self, b) {
                let ta = self.cels.remove(&a).unwrap_or_default();
                let tb = self.swap_drawing(b, ta);
                self.cels.insert(a, tb);
            } else {
                let tb = self.cels.remove(&b).unwrap_or_default();
                let ta = self.swap_drawing(a, tb);
                self.cels.insert(b, ta);
            }
        } else {
            self.cels.remove(&a);
            self.cels.remove(&b);
        }
    }

    /// The (drawing, other size's id) pairs the next undo (or redo) of a canvas size
    /// swaps (see [`Painter::resize_canvas_swapping`]); none for other steps.
    pub fn canvas_step_swaps(&self, redo: bool) -> Vec<(u32, u32)> {
        fn find(e: &Edit, out: &mut Vec<(u32, u32)>) {
            match e {
                Edit::Canvas { swaps, .. } => out.extend(swaps.iter().copied()),
                Edit::Batch(list) => list.iter().for_each(|e| find(e, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        let step = if redo {
            self.redo.last()
        } else {
            self.undo.last()
        };
        if let Some(e) = step {
            find(e, &mut out);
        }
        out
    }

    /// Put `tiles` in place as a drawing's pixels, wherever it is (showing on a layer,
    /// or kept), and return what it had (nothing, for a drawing not here).
    fn swap_drawing(&mut self, drawing: u32, tiles: TileMap) -> TileMap {
        if let Some(l) = self.layers.iter_mut().find(|l| l.drawing == drawing) {
            let keys: Vec<TileKey> = l
                .surface
                .tiles
                .keys()
                .chain(tiles.keys())
                .copied()
                .collect();
            let old = std::mem::replace(&mut l.surface.tiles, tiles);
            l.surface.dirty.extend(keys);
            return old;
        }
        self.cels.insert(drawing, tiles).unwrap_or_default()
    }

    /// How many tiles of paint the engine holds: every layer's colour and mask, and the
    /// drawings kept (what a canvas size change copies).
    pub fn tile_count(&self) -> usize {
        self.layers
            .iter()
            .map(|l| l.surface.tiles.len() + l.mask.as_ref().map_or(0, |m| m.tiles.len()))
            .sum::<usize>()
            + self.cels.values().map(|t| t.len()).sum::<usize>()
    }

    /// The drawings the next undo (or redo) of a canvas size changes: they must all be
    /// here first (none: the next step isn't one).
    pub fn canvas_step_drawings(&self, redo: bool) -> Vec<u32> {
        fn find(e: &Edit, out: &mut Vec<u32>) {
            match e {
                Edit::Canvas { drawings, .. } => out.extend(drawings.iter().map(|(d, _)| *d)),
                Edit::Batch(list) => list.iter().for_each(|e| find(e, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        let step = if redo {
            self.redo.last()
        } else {
            self.undo.last()
        };
        if let Some(e) = step {
            find(e, &mut out);
        }
        out
    }

    pub fn select_all(&mut self) {
        self.selection = Some(vec![255; (self.width * self.height) as usize]);
    }

    pub fn deselect(&mut self) {
        self.selection = None;
    }

    /// Put back a selection exactly as [`Self::selection_mask`] gave it (soft edges
    /// too): a byte per canvas pixel. All zero: no selection. False if it's for another
    /// canvas size.
    pub fn restore_selection(&mut self, mask: &[u8]) -> bool {
        if mask.len() != (self.width * self.height) as usize {
            return false;
        }
        self.selection = mask.iter().any(|&v| v > 0).then(|| mask.to_vec());
        true
    }

    pub fn invert_selection(&mut self) {
        self.selection = match self.selection.take() {
            None => Some(vec![255; (self.width * self.height) as usize]),
            Some(s) => {
                let inv: Vec<u8> = s.iter().map(|&v| 255 - v).collect();
                inv.iter().any(|&v| v > 0).then_some(inv)
            }
        };
    }

    /// Soften the selection's edge over about `radius` px (a feathered
    /// selection): paint, fills and adjustments then fade out across it.
    pub fn feather_selection(&mut self, radius: f32) -> bool {
        let Some(sel) = self.selection.as_ref() else {
            return false;
        };
        let (w, h) = (self.width as usize, self.height as usize);
        // three box blurs ≈ a gaussian; each pass has a third of the radius
        let r = (radius / 3.0).round().max(1.0) as usize;
        let mut v: Vec<f32> = sel.iter().map(|&b| b as f32).collect();
        let mut tmp = vec![0f32; w * h];
        for _ in 0..3 {
            box_blur_line(&v, &mut tmp, w, h, r, true);
            box_blur_line(&tmp, &mut v, w, h, r, false);
        }
        let out: Vec<u8> = v
            .iter()
            .map(|x| x.round().clamp(0.0, 255.0) as u8)
            .collect();
        if out.iter().all(|&b| b == 0) {
            return false;
        }
        self.selection = Some(out);
        true
    }

    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    /// The selection as bytes (empty when there is none).
    pub fn selection_mask(&self) -> Vec<u8> {
        self.selection.clone().unwrap_or_default()
    }

    // ---- transform ----

    /// Lift the selected pixels of the active layer (or all of it, with no
    /// selection) so they can be moved, scaled, rotated and flipped. Returns
    /// the lifted box `[x0, y0, x1, y1]` (empty if there's nothing to lift).
    pub fn transform_begin(&mut self) -> Vec<f32> {
        self.transform_lift(true)
    }

    /// Several layers transformed as one (S18-T38): each of `ids`' paint (whole layers: the
    /// selection isn't used) lifted, the active one first if it's among them. Every preview
    /// moves them all by the same map, and committing them is one undo step. Returns the
    /// box round all of them (x0, y0, x1, y1), empty when there's nothing to lift.
    pub fn transform_begin_layers(&mut self, ids: &[u32]) -> Vec<f32> {
        if self.transform.is_some() || ids.is_empty() {
            return Vec::new();
        }
        let was = self.active;
        let sel = self.selection.take();
        let mut order: Vec<u32> = ids.to_vec();
        if let Some(k) = order.iter().position(|&i| i == was) {
            order.swap(0, k);
        }
        let mut lifted: Vec<TransformSession> = Vec::new();
        let mut boxes: Vec<[f32; 4]> = Vec::new();
        for id in order {
            self.active = id;
            let b = self.transform_lift(true);
            if b.len() == 4
                && let Some(t) = self.transform.take()
            {
                lifted.push(*t);
                boxes.push([b[0], b[1], b[2], b[3]]);
            }
        }
        self.active = was;
        self.selection = sel;
        if lifted.is_empty() {
            return Vec::new();
        }
        let main = lifted.remove(0);
        self.transform = Some(Box::new(main));
        self.transform_more = lifted;
        let u = boxes
            .iter()
            .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            });
        u.to_vec()
    }

    /// How many layers the transform carries (0: none going on).
    pub fn transform_layer_count(&self) -> usize {
        self.transform
            .as_ref()
            .map_or(0, |_| 1 + self.transform_more.len())
    }

    /// The box round a layer's paint (x0, y0, x1, y1, exclusive), whole (the selection
    /// left out of it): what snapping lines up with. None when it's empty.
    pub fn layer_bounds(&self, id: u32) -> Option<[f32; 4]> {
        let li = self.index_of(id)?;
        let ts = TILE_SIZE as i64;
        let l = &self.layers[li];
        let mut b = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
        for (&(tx, ty), tile) in &l.surface.tiles {
            for (py, row) in tile.iter().enumerate() {
                for (px, p) in row.iter().enumerate() {
                    if p[3] > 0 {
                        let (x, y) = (tx as i64 * ts + px as i64, ty as i64 * ts + py as i64);
                        b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
                    }
                }
            }
        }
        (b[0] <= b[2]).then(|| b.map(|v| v as f32))
    }

    /// `transform_begin` for pixels shown moving elsewhere (on the GPU): the layer shows
    /// without them, and they're not drawn back in until `transform_preview` (at commit).
    /// Much quicker for a large area.
    pub fn transform_begin_lifted(&mut self) -> Vec<f32> {
        self.transform_lift(false)
    }

    fn transform_lift(&mut self, preview: bool) -> Vec<f32> {
        if self.transform.is_some() || self.stroking.is_some() || self.adjusting.is_some() {
            return Vec::new();
        }
        self.xf_stash = None;
        let (w, h) = (self.width as i64, self.height as i64);
        let active = self.active;
        let Some(li) = self.index_of(active) else {
            return Vec::new();
        };
        if self.layers[li].props.locked || !self.shown(li) {
            return Vec::new();
        }
        let sel = self.selection.clone();
        let ts = TILE_SIZE as i64;
        let picked = |cx: i64, cy: i64| match &sel {
            None => true,
            Some(s) => cx >= 0 && cy >= 0 && cx < w && cy < h && s[(cy * w + cx) as usize] > 0,
        };
        let l = &self.layers[li];
        let Some((x0, y0, x1, y1)) = self.paint_box(li) else {
            return Vec::new();
        };
        let (fw, fh) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
        let mut float = vec![[0u16; 4]; fw * fh];
        let original = copy_tiles(&l.surface.tiles);
        let mut base = copy_tiles(&original);
        for (&(tx, ty), tile) in base.iter_mut() {
            for (py, row) in tile.iter_mut().enumerate() {
                for (px, p) in row.iter_mut().enumerate() {
                    let (cx, cy) = (tx as i64 * ts + px as i64, ty as i64 * ts + py as i64);
                    if p[3] > 0 && picked(cx, cy) && cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1 {
                        float[((cy - y0) as usize) * fw + (cx - x0) as usize] = *p;
                        *p = [0; 4];
                    }
                }
            }
        }
        self.transform = Some(Box::new(TransformSession {
            layer: active,
            original,
            base,
            float,
            fx0: x0,
            fy0: y0,
            fw,
            fh,
            last: None,
            m: H_IDENTITY,
            cover: None,
            under: None,
        }));
        if preview {
            self.transform_preview_h(H_IDENTITY);
        } else {
            self.transform_show_base();
        }
        vec![x0 as f32, y0 as f32, (x1 + 1) as f32, (y1 + 1) as f32]
    }

    pub fn transforming(&self) -> bool {
        self.transform.is_some()
    }

    /// The box (x0, y0, x1, y1, inclusive) of the active layer's paint inside the selection
    /// (all of it without one): what a transform would lift. None when there's nothing to
    /// lift (nothing painted there, or the layer locked or hidden).
    pub fn lift_bounds(&self) -> Option<[f32; 4]> {
        let li = self.index_of(self.active)?;
        if self.layers[li].props.locked || !self.shown(li) {
            return None;
        }
        let (x0, y0, x1, y1) = self.paint_box(li)?;
        Some([x0 as f32, y0 as f32, (x1 + 1) as f32, (y1 + 1) as f32])
    }

    /// The box of layer `li`'s paint inside the selection, inclusive (tiles on every core
    /// natively).
    fn paint_box(&self, li: usize) -> Option<(i64, i64, i64, i64)> {
        let (w, h) = (self.width as i64, self.height as i64);
        let ts = TILE_SIZE as i64;
        let sel = self.selection.as_deref();
        let tile_box = |(&(tx, ty), tile): (&TileKey, &TilePixels)| {
            let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
            for (py, row) in tile.iter().enumerate() {
                for (px, p) in row.iter().enumerate() {
                    let (cx, cy) = (tx as i64 * ts + px as i64, ty as i64 * ts + py as i64);
                    let picked = match sel {
                        None => true,
                        Some(s) => {
                            cx >= 0 && cy >= 0 && cx < w && cy < h && s[(cy * w + cx) as usize] > 0
                        }
                    };
                    if p[3] > 0 && picked {
                        x0 = x0.min(cx);
                        y0 = y0.min(cy);
                        x1 = x1.max(cx);
                        y1 = y1.max(cy);
                    }
                }
            }
            (x0, y0, x1, y1)
        };
        let join = |a: (i64, i64, i64, i64), b: (i64, i64, i64, i64)| {
            (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
        };
        let none = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        let tiles = &self.layers[li].surface.tiles;
        #[cfg(not(target_arch = "wasm32"))]
        let b = {
            use rayon::prelude::*;
            tiles
                .par_iter()
                .map(|(k, t)| tile_box((k, &**t)))
                .reduce(|| none, join)
        };
        #[cfg(target_arch = "wasm32")]
        let b = tiles
            .iter()
            .map(|(k, t)| tile_box((k, &**t)))
            .fold(none, join);
        (b.0 <= b.2).then_some(b)
    }

    /// A transform's lifted pixels as straight-alpha sRGB RGBA8, `w`×`h` from canvas (x, y):
    /// for showing them moving (on the GPU) without redrawing the layer at every step.
    pub fn transform_float(&self) -> Option<(Vec<u8>, i64, i64, usize, usize)> {
        let t = self.transform.as_ref()?;
        if t.fw == 0 || t.fh == 0 || t.float.len() != t.fw * t.fh {
            return None;
        }
        let mut out = vec![0u8; t.fw * t.fh * 4];
        let row = |(y, o): (usize, &mut [u8])| {
            for (x, p) in t.float[y * t.fw..(y + 1) * t.fw].iter().enumerate() {
                if p[3] == 0 {
                    continue;
                }
                let (c, a) = unpremul_srgb(*p);
                o[x * 4] = (c[0] * 255.0).round() as u8;
                o[x * 4 + 1] = (c[1] * 255.0).round() as u8;
                o[x * 4 + 2] = (c[2] * 255.0).round() as u8;
                o[x * 4 + 3] = (a * 255.0).round() as u8;
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            out.par_chunks_mut(t.fw * 4).enumerate().for_each(row);
        }
        #[cfg(target_arch = "wasm32")]
        out.chunks_mut(t.fw * 4).enumerate().for_each(row);
        Some((out, t.fx0, t.fy0, t.fw, t.fh))
    }

    /// While a transform's lifted pixels are shown elsewhere: the layer without them (the
    /// next `transform_preview` draws them in again).
    pub fn transform_show_base(&mut self) -> bool {
        let Some(t) = self.transform.as_mut() else {
            return false;
        };
        let Some(li) = self.layers.iter().position(|l| l.id == t.layer) else {
            return false;
        };
        let tiles = &mut self.layers[li].surface.tiles;
        // only the lifted box's tiles change
        let ts = TILE_SIZE as i64;
        let (tx0, ty0) = (t.fx0.div_euclid(ts), t.fy0.div_euclid(ts));
        let (tx1, ty1) = (
            (t.fx0 + t.fw as i64 - 1).div_euclid(ts),
            (t.fy0 + t.fh as i64 - 1).div_euclid(ts),
        );
        let in_box = |&(x, y): &TileKey| {
            (x as i64) >= tx0 && (x as i64) <= tx1 && (y as i64) >= ty0 && (y as i64) <= ty1
        };
        self.dirty.extend(tiles.keys().copied().filter(in_box));
        *tiles = copy_tiles(&t.base);
        self.dirty.extend(tiles.keys().copied().filter(in_box));
        t.last = None;
        true
    }

    // pixel loops index tiles by (row, col) and map them to canvas coordinates
    #[allow(clippy::needless_range_loop)]
    /// Show the lifted pixels under matrix `m` (dest = a·x + c·y + e, b·x + d·y + f).
    pub fn transform_preview(&mut self, m: [f32; 6]) -> bool {
        let [a, b, c, d, e, f] = m;
        self.transform_preview_h([a, c, e, b, d, f, 0.0, 0.0, 1.0])
    }

    /// Show the lifted pixels under a projective matrix `h` (row-major 3×3,
    /// see `TransformSession::m`): distort and perspective. The lifted box must
    /// stay in front of the "camera" (no corner may flip through infinity).
    // pixel loops index tiles by (row, col) and map them to canvas coordinates
    #[allow(clippy::needless_range_loop)]
    pub fn transform_preview_h(&mut self, hm: [f32; 9]) -> bool {
        let Some(mut t) = self.transform.take() else {
            return false;
        };
        let ok = self.preview_float(&mut t, hm);
        self.transform = Some(t);
        // (the layers carried along: the same map)
        let mut more = std::mem::take(&mut self.transform_more);
        for x in &mut more {
            self.preview_float(x, hm);
        }
        self.transform_more = more;
        ok
    }

    /// `transform_preview_h` on a session `t` (a transform's, or lifted strokes').
    pub(crate) fn preview_float(&mut self, t: &mut TransformSession, hm: [f32; 9]) -> bool {
        // a move alone (no scale, turn or distortion) goes by whole pixels: resampled at a
        // fraction of a pixel each frame, thin lines shimmered and changed width as they
        // moved, and the move put them down softened (#1134)
        let hm = whole_pixel_move(hm);
        let Some(inv) = h_invert(hm) else {
            return false;
        };
        let (fx0, fy0) = (t.fx0 as f32, t.fy0 as f32);
        let (fx1, fy1) = (fx0 + t.fw as f32, fy0 + t.fh as f32);
        let mut quad = [(0.0f32, 0.0f32); 4];
        for (k, (x, y)) in [(fx0, fy0), (fx1, fy0), (fx1, fy1), (fx0, fy1)]
            .into_iter()
            .enumerate()
        {
            let Some(q) = h_apply(hm, x, y) else {
                return false;
            };
            quad[k] = q;
        }
        t.m = hm;
        t.cover = None;
        // the whole float is one piece (samples outside it are transparent anyway)
        let piece = Piece {
            inv,
            bbox: quad_bbox(&quad),
            src: (fx0 - 1.0, fy0 - 1.0, fx1 + 1.0, fy1 + 1.0),
        };
        self.render_float(t, vec![piece], false)
    }

    /// Warp: the lifted box is cut into a `cols`×`rows` grid whose
    /// (cols+1)×(rows+1) corner points land at `nodes` (x, y pairs, row by row,
    /// in canvas px). Each cell is drawn with its own projective map, so a fine
    /// grid gives a smooth bend.
    pub fn transform_preview_mesh(&mut self, nodes: &[f32], cols: usize, rows: usize) -> bool {
        let Some(mut t) = self.transform.take() else {
            return false;
        };
        let ok = self.preview_mesh(&mut t, nodes, cols, rows);
        self.transform = Some(t);
        ok
    }

    fn preview_mesh(
        &mut self,
        t: &mut TransformSession,
        nodes: &[f32],
        cols: usize,
        rows: usize,
    ) -> bool {
        if cols == 0 || rows == 0 || nodes.len() != 2 * (cols + 1) * (rows + 1) {
            return false;
        }
        let (fx0, fy0) = (t.fx0 as f32, t.fy0 as f32);
        let (cw, ch) = (t.fw as f32 / cols as f32, t.fh as f32 / rows as f32);
        let node = |c: usize, r: usize| {
            let i = 2 * (r * (cols + 1) + c);
            (nodes[i], nodes[i + 1])
        };
        let mut pieces = Vec::with_capacity(cols * rows);
        for r in 0..rows {
            for c in 0..cols {
                let quad = [
                    node(c, r),
                    node(c + 1, r),
                    node(c + 1, r + 1),
                    node(c, r + 1),
                ];
                let src = (
                    fx0 + c as f32 * cw,
                    fy0 + r as f32 * ch,
                    fx0 + (c + 1) as f32 * cw,
                    fy0 + (r + 1) as f32 * ch,
                );
                // a folded cell is skipped rather than drawn inside out
                let Some(inv) = rect_to_quad(src, quad).and_then(h_invert) else {
                    continue;
                };
                // cells meet edge to edge: let each reach half a pixel over
                pieces.push(Piece {
                    inv,
                    bbox: quad_bbox(&quad),
                    src: (
                        src.0 - if c == 0 { 1.0 } else { 0.5 },
                        src.1 - if r == 0 { 1.0 } else { 0.5 },
                        src.2 + if c + 1 == cols { 1.0 } else { 0.5 },
                        src.3 + if r + 1 == rows { 1.0 } else { 0.5 },
                    ),
                });
            }
        }
        if pieces.is_empty() {
            return false;
        }
        self.render_float(t, pieces, true)
    }

    /// A warp's fine grid (S19-T01: mesh, perspective and puppet warps): every layer the
    /// transform carries drawn through it, each cell with its own projective map, the cells
    /// in the grid's order (the first drawn in front where the paint folds over itself).
    /// The grid's box is in canvas pixels, so layers lifted from different boxes bend alike.
    pub fn transform_preview_grid(&mut self, g: &warp::Grid) -> bool {
        let Some(mut t) = self.transform.take() else {
            return false;
        };
        let pieces = grid_pieces(g);
        if pieces.is_empty() {
            self.transform = Some(t);
            return false;
        }
        let ok = self.render_float(&mut t, pieces.clone(), true);
        self.transform = Some(t);
        let mut more = std::mem::take(&mut self.transform_more);
        for x in &mut more {
            self.render_float(x, pieces.clone(), false);
        }
        self.transform_more = more;
        ok
    }

    /// Repaint the transform's old and new areas: the layer without the lifted
    /// pixels, then the lifted pixels through each piece's map (a pixel is drawn
    /// by the first piece that covers it). `track` remembers which pixels got
    /// paint, for the selection to follow a warp.
    // pixel loops index tiles by (row, col) and map them to canvas coordinates
    #[allow(clippy::needless_range_loop)]
    fn render_float(&mut self, t: &mut TransformSession, pieces: Vec<Piece>, track: bool) -> bool {
        let (w, h) = (self.width as i64, self.height as i64);
        let ts = TILE_SIZE as i64;
        let clip =
            |b: (i64, i64, i64, i64)| (b.0.max(0), b.1.max(0), b.2.min(w - 1), b.3.min(h - 1));
        let mut now = clip(pieces[0].bbox);
        for p in &pieces[1..] {
            let b = clip(p.bbox);
            now = (
                now.0.min(b.0),
                now.1.min(b.1),
                now.2.max(b.2),
                now.3.max(b.3),
            );
        }
        let mut region = now;
        if let Some(o) = t.last {
            region = (
                region.0.min(o.0),
                region.1.min(o.1),
                region.2.max(o.2),
                region.3.max(o.3),
            );
        }
        t.last = Some(now);
        let (fx0, fy0) = (t.fx0 as f32, t.fy0 as f32);
        let float = &t.float;
        let (fw, fh) = (t.fw, t.fh);
        let nearest = self.nearest;
        let sample = |sx: f32, sy: f32| -> [u16; 4] {
            // pixel art: the nearest pixel, no blend
            if nearest {
                let (xi, yi) = ((sx - fx0).floor() as i64, (sy - fy0).floor() as i64);
                if xi < 0 || yi < 0 || xi >= fw as i64 || yi >= fh as i64 {
                    return [0; 4];
                }
                return float[yi as usize * fw + xi as usize];
            }
            // bilinear, premultiplied; outside the float is transparent
            let (x, y) = (sx - fx0 - 0.5, sy - fy0 - 0.5);
            let (x0, y0) = (x.floor(), y.floor());
            let (tx, ty) = (x - x0, y - y0);
            let get = |xi: i64, yi: i64| -> [f32; 4] {
                if xi < 0 || yi < 0 || xi >= fw as i64 || yi >= fh as i64 {
                    return [0.0; 4];
                }
                float[yi as usize * fw + xi as usize].map(|v| v as f32)
            };
            let (x0, y0) = (x0 as i64, y0 as i64);
            // (moved by whole pixels: the pixel itself)
            if tx == 0.0 && ty == 0.0 {
                return get(x0, y0).map(|v| v as u16);
            }
            let (p00, p10, p01, p11) = (
                get(x0, y0),
                get(x0 + 1, y0),
                get(x0, y0 + 1),
                get(x0 + 1, y0 + 1),
            );
            let mut out = [0u16; 4];
            for k in 0..4 {
                let v = p00[k] * (1.0 - tx) * (1.0 - ty)
                    + p10[k] * tx * (1.0 - ty)
                    + p01[k] * (1.0 - tx) * ty
                    + p11[k] * tx * ty;
                out[k] = v.round().clamp(0.0, 32768.0) as u16;
            }
            out
        };
        // what each piece draws, per canvas pixel of the new area (first piece wins)
        let (nw, nh) = ((now.2 - now.0 + 1) as usize, (now.3 - now.1 + 1) as usize);
        let mut drawn: Vec<Option<[u16; 4]>> = vec![None; nw * nh];
        {
            // rows are independent: on every core natively (the browser build: one by one)
            let fill_row = |(ry, row): (usize, &mut [Option<[u16; 4]>])| {
                let cy = now.1 + ry as i64;
                for p in &pieces {
                    let b = clip(p.bbox);
                    if cy < b.1 || cy > b.3 {
                        continue;
                    }
                    for cx in b.0..=b.2 {
                        let i = (cx - now.0) as usize;
                        if row[i].is_some() {
                            continue;
                        }
                        let Some((sx, sy)) = h_apply(p.inv, cx as f32 + 0.5, cy as f32 + 0.5)
                        else {
                            continue;
                        };
                        if sx < p.src.0 || sy < p.src.1 || sx > p.src.2 || sy > p.src.3 {
                            continue;
                        }
                        row[i] = Some(sample(sx, sy));
                    }
                }
            };
            #[cfg(not(target_arch = "wasm32"))]
            {
                use rayon::prelude::*;
                drawn.par_chunks_mut(nw).enumerate().for_each(fill_row);
            }
            #[cfg(target_arch = "wasm32")]
            drawn.chunks_mut(nw).enumerate().for_each(fill_row);
        }
        t.cover = track.then(|| {
            (
                now,
                drawn.iter().map(|d| d.is_some_and(|s| s[3] > 0)).collect(),
            )
        });
        let Some(li) = self.index_of(t.layer) else {
            return false;
        };
        let tiles = &mut self.layers[li].surface.tiles;
        for ty in region.1.div_euclid(ts)..=region.3.div_euclid(ts) {
            for tx in region.0.div_euclid(ts)..=region.2.div_euclid(ts) {
                let key = (tx as i32, ty as i32);
                let under = match t.under.as_mut() {
                    // (lifted strokes: the tile as it was before the float first reached it)
                    Some(u) => u
                        .entry(key)
                        .or_insert_with(|| tiles.get(&key).cloned())
                        .as_ref(),
                    None => t.base.get(&key),
                };
                let mut tile = under.cloned().unwrap_or_else(empty_tile);
                for py in 0..TILE_SIZE {
                    for px in 0..TILE_SIZE {
                        let (cx, cy) = (tx * ts + px as i64, ty * ts + py as i64);
                        if cx < now.0 || cx > now.2 || cy < now.1 || cy > now.3 {
                            continue;
                        }
                        let i = (cy - now.1) as usize * nw + (cx - now.0) as usize;
                        if let Some(s) = drawn[i]
                            && s[3] > 0
                        {
                            tile[py][px] = merge_pixel(tile[py][px], s, 1.0, Blend::Normal);
                        }
                    }
                }
                if tile.iter().flatten().any(|p| p[3] > 0) {
                    tiles.insert(key, tile);
                } else {
                    tiles.remove(&key);
                }
                self.dirty.insert(key);
            }
        }
        true
    }

    /// Keep the transform (one undo step); the selection follows the pixels.
    pub fn transform_commit(&mut self) -> bool {
        self.transform_commit_keeping(false)
    }

    /// `transform_commit`; `lines`: a line layer stays one (its strokes are moved along
    /// by the app, see `lines`). Either way, what the transform did is kept for the
    /// editable strokes to follow (`xf_*`).
    pub fn transform_commit_keeping(&mut self, lines: bool) -> bool {
        // several layers: each kept, all one step
        if !self.transform_more.is_empty() {
            let more = std::mem::take(&mut self.transform_more);
            let m = self.begin_batch();
            let mut any = self.transform_commit_keeping(false);
            for t in more {
                self.transform = Some(Box::new(t));
                any |= self.transform_commit_keeping(false);
            }
            self.end_batch(m);
            return any;
        }
        let Some(t) = self.transform.take() else {
            return false;
        };
        let Some(li) = self.index_of(t.layer) else {
            return false;
        };
        let stash_sel = self.selection.clone();
        // a smart layer moved whole: drawn again from its source
        if !lines && stash_sel.is_none() && self.smart_commit(&t, true) {
            self.xf_stash = None;
            return true;
        }
        let now = &self.layers[li].surface.tiles;
        let mut snap = Snapshot::new();
        for key in t.original.keys().chain(now.keys()) {
            let before = t.original.get(key);
            let after = now.get(key);
            let same = match (before, after) {
                (Some(x), Some(y)) => x == y,
                (None, None) => true,
                _ => false,
            };
            if !same {
                snap.insert(*key, before.cloned());
            }
        }
        if let Some((b, cover)) = t.cover.as_ref().filter(|_| self.selection.is_some()) {
            let w = self.width as usize;
            let bw = (b.2 - b.0 + 1) as usize;
            let mut out = vec![0u8; w * self.height as usize];
            for (i, _) in cover.iter().enumerate().filter(|(_, c)| **c) {
                let (x, y) = (b.0 as usize + i % bw, b.1 as usize + i / bw);
                out[y * w + x] = 255;
            }
            self.selection = cover.iter().any(|&c| c).then_some(out);
        } else if let Some(sel) = self.selection.take() {
            let (w, h) = (self.width as usize, self.height as usize);
            let inv = h_invert(t.m).unwrap_or(H_IDENTITY);
            let mut out = vec![0u8; w * h];
            for y in 0..h {
                for x in 0..w {
                    let Some((sx, sy)) = h_apply(inv, x as f32 + 0.5, y as f32 + 0.5) else {
                        continue;
                    };
                    let (sx, sy) = (sx.floor(), sy.floor());
                    if sx >= 0.0 && sy >= 0.0 && (sx as usize) < w && (sy as usize) < h {
                        out[y * w + x] = sel[sy as usize * w + sx as usize];
                    }
                }
            }
            if out.iter().any(|&v| v > 0) {
                self.selection = Some(out);
            }
        }
        if snap.is_empty() {
            return false;
        }
        let drawing = self.layers[li].drawing;
        let layer = t.layer;
        let mask = self.editing_mask(layer);
        let t = *t;
        self.xf_stash = (!mask).then(|| {
            Box::new(lines::XfStash {
                layer,
                drawing,
                base: self.bases.get(&drawing).cloned().unwrap_or_default(),
                m: t.m,
                lifted: (t.fx0, t.fy0, t.fw, t.fh),
                sel: stash_sel,
                original: t.original,
                without: TileMap::new(),
            })
        });
        let e = Edit::Tiles {
            drawing: 0,
            layer,
            mask,
            snap,
        };
        if lines {
            self.push_line_step(e);
        } else {
            self.push_undo(e);
        }
        true
    }

    /// Put everything back as it was before `transform_begin`.
    pub fn transform_cancel(&mut self) {
        for t in std::mem::take(&mut self.transform_more) {
            if let Some(li) = self.index_of(t.layer) {
                let tiles = &mut self.layers[li].surface.tiles;
                self.dirty.extend(tiles.keys().copied());
                *tiles = t.original;
                self.dirty.extend(tiles.keys().copied());
            }
        }
        let Some(t) = self.transform.take() else {
            return;
        };
        if let Some(li) = self.index_of(t.layer) {
            let tiles = &mut self.layers[li].surface.tiles;
            self.dirty.extend(tiles.keys().copied());
            *tiles = t.original;
            self.dirty.extend(tiles.keys().copied());
        }
    }

    // ---- symmetry ----

    /// Draw every stroke mirrored / rotated about (cx, cy) (`None` = off).
    /// Wrap-around on or off (Krita's W): every stroke is also drawn a canvas across and
    /// down in each direction, so paint off one edge comes in at the other, and what goes
    /// off the canvas is dropped. With symmetry, its copies wrap too.
    pub fn set_wrap(&mut self, on: bool) {
        if self.stroking.is_none() {
            self.wrap = on;
        }
    }

    pub fn wrap(&self) -> bool {
        self.wrap
    }

    /// Where a stroke's copies go for a point at (x, y): symmetry's, then (wrapping) each
    /// of the point and those shifted a canvas each way. Always as many for a stroke.
    fn copy_points(&self, x: f32, y: f32) -> Vec<(f32, f32)> {
        let mut out = self.symmetry.map(|s| s.copies(x, y)).unwrap_or_default();
        if self.wrap {
            let (w, h) = (self.width as f32, self.height as f32);
            let base: Vec<(f32, f32)> =
                std::iter::once((x, y)).chain(out.iter().copied()).collect();
            for (bx, by) in base {
                for (dx, dy) in [
                    (-w, -h),
                    (0.0, -h),
                    (w, -h),
                    (-w, 0.0),
                    (w, 0.0),
                    (-w, h),
                    (0.0, h),
                    (w, h),
                ] {
                    out.push((bx + dx, by + dy));
                }
            }
        }
        out
    }

    /// Whether strokes have copies (symmetry or wrap-around).
    fn copying(&self) -> bool {
        self.symmetry.is_some() || self.wrap
    }

    /// Wrapping: paint the point just laid off the canvas dropped (the tiles it touched
    /// that lie wholly outside it; their copies landed inside).
    fn drop_off_canvas(&mut self, layer: u32) {
        if !self.wrap {
            return;
        }
        let ts = TILE_SIZE as i32;
        let (cols, rows) = (
            (self.width as i32 + ts - 1) / ts,
            (self.height as i32 + ts - 1) / ts,
        );
        let Some(l) = self.layers.iter_mut().find(|l| l.id == layer) else {
            return;
        };
        let out: Vec<TileKey> = l
            .surface
            .touched
            .iter()
            .copied()
            .filter(|&(x, y)| x < 0 || y < 0 || x >= cols || y >= rows)
            .collect();
        for k in out {
            l.surface.tiles.remove(&k);
            l.surface.touched.remove(&k);
        }
    }

    pub fn set_symmetry(&mut self, sym: Option<Symmetry>) {
        if self.stroking.is_none() {
            self.symmetry = sym;
        }
    }

    // ---- liquify: push pixels around like wet paint ----

    /// Start a liquify stroke on the active layer (false if locked/hidden/busy).
    pub fn liquify_begin(&mut self) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(li) = self.index_of(self.active) else {
            return false;
        };
        if self.layers[li].props.locked || !self.shown(li) {
            return false;
        }
        let l = &self.layers[li];
        if self.liquify_base.as_ref().is_none_or(|b| b.0 != l.id) {
            self.liquify_base = Some((l.id, l.surface.tiles.clone()));
        }
        self.liquify = Some((l.id, l.surface.tiles.clone()));
        self.liquify_last = None;
        true
    }

    /// The liquify mode for the strokes from now on, with its distortion (0–1: crystals'
    /// jaggedness, how hard twirl, pinch, expand and edge pull) and momentum (0–1: how far
    /// a stroke carries on after the pen lifts).
    pub fn set_liquify_mode(&mut self, mode: LiquifyMode, distortion: f32, momentum: f32) {
        self.liquify_mode = (mode, distortion.clamp(0.0, 1.0), momentum.clamp(0.0, 1.0));
    }

    /// Forget the picture Reconstruct paints back toward (the liquify tool was put down):
    /// the next liquify stroke takes the layer as it is then.
    pub fn liquify_reset_base(&mut self) {
        self.liquify_base = None;
    }

    /// Push the pixels around (x, y) by (dx, dy): a forward warp, strongest in
    /// the middle and fading to nothing at `radius`. Only selected pixels move.
    pub fn liquify_push(&mut self, x: f32, y: f32, dx: f32, dy: f32, radius: f32, strength: f32) {
        self.liquify_last = Some([x, y, dx, dy, radius, strength]);
        self.liquify_dab(x, y, dx, dy, radius, strength);
    }

    /// One dab of the liquify mode at (x, y), the pen moving (dx, dy).
    fn liquify_dab(&mut self, x: f32, y: f32, dx: f32, dy: f32, radius: f32, strength: f32) {
        let Some((layer, _)) = &self.liquify else {
            return;
        };
        let layer = *layer;
        let Some(li) = self.index_of(layer) else {
            return;
        };
        let (mode, distortion, _) = self.liquify_mode;
        let (w, h) = (self.width as i64, self.height as i64);
        let r = radius.max(2.0);
        // how far a pixel may be pulled from: the move for push, a share of the radius
        // for the rest
        let reach = r
            + 2.0
            + match mode {
                LiquifyMode::Push => dx.abs().max(dy.abs()),
                LiquifyMode::Reconstruct => 0.0,
                _ => r,
            };
        let (x0, y0) = (
            ((x - reach).floor() as i64).max(0),
            ((y - reach).floor() as i64).max(0),
        );
        let (x1, y1) = (
            ((x + reach).ceil() as i64).min(w - 1),
            ((y + reach).ceil() as i64).min(h - 1),
        );
        if x0 > x1 || y0 > y1 {
            return;
        }
        let ts = TILE_SIZE as i64;
        // (the tiles changed go to the layer's own changes, as a stroke's do: a GPU copy of
        // the layer takes just them, not the whole layer again)
        let mut changed: Vec<TileKey> = Vec::new();
        let tiles = &mut self.layers[li].surface.tiles;
        // read the area first, so every pixel samples the same (old) picture
        let (bw, bh) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
        let get = |tiles: &TileMap, cx: i64, cy: i64| -> [u16; 4] {
            let key = (cx.div_euclid(ts) as i32, cy.div_euclid(ts) as i32);
            tiles.get(&key).map_or([0; 4], |t| {
                t[cy.rem_euclid(ts) as usize][cx.rem_euclid(ts) as usize]
            })
        };
        let mut old = vec![[0u16; 4]; bw * bh];
        for yy in 0..bh {
            for xx in 0..bw {
                old[yy * bw + xx] = get(tiles, x0 + xx as i64, y0 + yy as i64);
            }
        }
        let sample = |sx: f32, sy: f32| -> [u16; 4] {
            let (fx, fy) = (sx - x0 as f32 - 0.5, sy - y0 as f32 - 0.5);
            let (ix, iy) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - ix, fy - iy);
            let at = |xi: i64, yi: i64| -> [f32; 4] {
                if xi < 0 || yi < 0 || xi >= bw as i64 || yi >= bh as i64 {
                    return [0.0; 4];
                }
                old[yi as usize * bw + xi as usize].map(|v| v as f32)
            };
            let (ix, iy) = (ix as i64, iy as i64);
            let (a, b, c, d) = (
                at(ix, iy),
                at(ix + 1, iy),
                at(ix, iy + 1),
                at(ix + 1, iy + 1),
            );
            let mut o = [0u16; 4];
            for k in 0..4 {
                o[k] = (a[k] * (1.0 - tx) * (1.0 - ty)
                    + b[k] * tx * (1.0 - ty)
                    + c[k] * (1.0 - tx) * ty
                    + d[k] * tx * ty)
                    .round()
                    .clamp(0.0, 32768.0) as u16;
            }
            o
        };
        let sel = self.selection.as_ref();
        let s = strength.clamp(0.0, 1.0);
        // how hard twirl, pinch, expand and edge pull (a little each dab: they build up)
        let k = 0.04 + 0.16 * distortion;
        let base = self
            .liquify_base
            .as_ref()
            .filter(|b| b.0 == layer)
            .map(|b| &b.1);
        let (nx, ny) = {
            let l = (dx * dx + dy * dy).sqrt();
            // edge: across the way the pen moves
            if l > 1e-3 {
                (-dy / l, dx / l)
            } else {
                (0.0, 1.0)
            }
        };
        for yy in 0..bh {
            for xx in 0..bw {
                let (cx, cy) = (x0 + xx as i64, y0 + yy as i64);
                if sel.is_some_and(|m| m[(cy * w + cx) as usize] == 0) {
                    continue;
                }
                let (px, py) = (cx as f32 + 0.5, cy as f32 + 0.5);
                let d2 = ((px - x).powi(2) + (py - y).powi(2)) / (r * r);
                if d2 >= 1.0 {
                    continue;
                }
                let fall = (1.0 - d2).powi(2) * s;
                let (vx, vy) = (px - x, py - y);
                let v = match mode {
                    LiquifyMode::Push => sample(px - dx * fall, py - dy * fall),
                    LiquifyMode::TwirlLeft | LiquifyMode::TwirlRight => {
                        // turned about the pen: each dab a few degrees, most in the middle
                        let turn = if mode == LiquifyMode::TwirlLeft {
                            -1.0
                        } else {
                            1.0
                        };
                        let (sn, cs) = (-turn * fall * k * 2.5).sin_cos();
                        sample(x + vx * cs - vy * sn, y + vx * sn + vy * cs)
                    }
                    // pinch draws the picture in (from farther out), expand pushes it out
                    LiquifyMode::Pinch => {
                        let f = 1.0 + fall * k;
                        sample(x + vx * f, y + vy * f)
                    }
                    LiquifyMode::Expand => {
                        let f = 1.0 - fall * k;
                        sample(x + vx * f, y + vy * f)
                    }
                    LiquifyMode::Crystals => {
                        // shards: each 3 px cell pulled its own random way
                        let (gx, gy) = ((cx / 3) as u32, (cy / 3) as u32);
                        let h1 = crate::liquify_hash(gx, gy, 1);
                        let h2 = crate::liquify_hash(gx, gy, 2);
                        let amt = fall * r * (0.05 + 0.25 * distortion);
                        sample(px + (h1 - 0.5) * 2.0 * amt, py + (h2 - 0.5) * 2.0 * amt)
                    }
                    LiquifyMode::Edge => {
                        // drawn in toward the line the pen moves along
                        let across = vx * nx + vy * ny;
                        let f = fall * k * 2.0;
                        sample(px + nx * across * f, py + ny * across * f)
                    }
                    LiquifyMode::Reconstruct => {
                        let was = base.map_or([0; 4], |b| get(b, cx, cy));
                        lerp_px(old[yy * bw + xx], was, (fall * 0.5).min(1.0))
                    }
                };
                // a feathered selection edge moves only partly
                let v = sel.map_or(v, |m| {
                    lerp_px(
                        old[yy * bw + xx],
                        v,
                        m[(cy * w + cx) as usize] as f32 / 255.0,
                    )
                });
                if v == old[yy * bw + xx] {
                    continue;
                }
                let key = (cx.div_euclid(ts) as i32, cy.div_euclid(ts) as i32);
                let t = tiles.entry(key).or_insert_with(empty_tile);
                t[cy.rem_euclid(ts) as usize][cx.rem_euclid(ts) as usize] = v;
                if changed.last() != Some(&key) {
                    changed.push(key);
                }
            }
        }
        self.layers[li].surface.dirty.extend(changed);
    }

    /// Finish the liquify stroke: one undo step (false if nothing changed).
    pub fn liquify_end(&mut self) -> bool {
        // momentum: the stroke carries on the way it was going, fading out
        let momentum = self.liquify_mode.2;
        if let Some([mut x, mut y, dx, dy, r, mut st]) = self.liquify_last.take()
            && momentum > 0.0
            && self.liquify.is_some()
        {
            for _ in 0..(momentum * 24.0).round() as usize {
                x += dx;
                y += dy;
                st *= 0.6 + 0.35 * momentum;
                if st < 0.01 {
                    break;
                }
                self.liquify_dab(x, y, dx, dy, r, st);
            }
        }
        let Some((layer, original)) = self.liquify.take() else {
            return false;
        };
        let Some(li) = self.index_of(layer) else {
            return false;
        };
        let now = &self.layers[li].surface.tiles;
        let mut snap = Snapshot::new();
        for key in original.keys().chain(now.keys()) {
            if original.get(key) != now.get(key) {
                snap.insert(*key, original.get(key).cloned());
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.push_undo(Edit::Tiles {
            drawing: 0,
            layer,
            mask: self.editing_mask(layer),
            snap,
        });
        true
    }

    // ---- imported pictures ----

    /// Tiles for a canvas-size straight-alpha sRGB RGBA8 picture (None: wrong size).
    #[allow(clippy::needless_range_loop)]
    fn picture_tiles(&self, rgba: &[u8]) -> Option<TileMap> {
        rgba_tiles(self.width as usize, self.height as usize, rgba)
    }

    fn add_pixels_layer(&mut self, name: String, rgba: &[u8], imported: bool) -> u32 {
        if !self.idle() || self.layers.len() >= self.layer_cap() {
            return 0;
        }
        let Some(tiles) = self.picture_tiles(rgba) else {
            return 0;
        };
        let id = self.next_id;
        self.next_id += 1;
        let index = self
            .index_of(self.active)
            .map_or(self.layers.len(), |i| i + 1);
        let mut props = LayerProps::named(if name.trim().is_empty() {
            format!("Layer {id}")
        } else {
            name.chars().take(60).collect()
        });
        props.imported = imported;
        let mut layer = Layer::new(id, props);
        layer.group = index
            .checked_sub(1)
            .and_then(|i| self.layers.get(i))
            .map_or(0, |l| l.group);
        layer.surface.tiles = tiles;
        self.perform(Edit::Insert {
            index,
            layer: Box::new(layer),
        });
        self.active = id;
        id
    }

    /// Add a layer holding a picture (straight-alpha sRGB RGBA8, canvas size),
    /// above the active layer and in its group. One undo step. Returns its id (0 = couldn't).
    pub fn add_image_layer(&mut self, name: &str, rgba: &[u8]) -> u32 {
        let name = if name.trim().is_empty() {
            format!("Picture {}", self.next_id)
        } else {
            name.to_string()
        };
        self.add_pixels_layer(name, rgba, true)
    }

    /// A number that changes whenever a layer's pixels do (the same pixels, the same
    /// number): a quick check for "did this layer change", e.g. a colorize mask's hints
    /// and lines. 0 if the layer isn't there.
    pub fn layer_signature(&self, id: u32) -> u64 {
        let Some(idx) = self.index_of(id) else {
            return 0;
        };
        let l = &self.layers[idx];
        let tiles = if l.editing_mask {
            l.mask.as_ref().map_or(&l.surface.tiles, |m| &m.tiles)
        } else {
            &l.surface.tiles
        };
        let mut keys: Vec<&TileKey> = tiles.keys().collect();
        keys.sort_unstable();
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ l.drawing as u64;
        let mut mix = |v: u64| {
            h = (h ^ v).wrapping_mul(0x100_0000_01b3).rotate_left(29);
        };
        for k in keys {
            mix(((k.0 as u32 as u64) << 32) | k.1 as u32 as u64);
            for row in tiles[k].iter() {
                for p in row.iter() {
                    mix((p[0] as u64)
                        | (p[1] as u64) << 16
                        | (p[2] as u64) << 32
                        | (p[3] as u64) << 48);
                }
            }
        }
        h
    }

    /// Put a picture (straight-alpha sRGB RGBA8, canvas size) in place of a layer's
    /// pixels: one undo step if `undo`, else not one (a colorize mask's flats, made again
    /// from its hints whenever they change: undoing a hint makes them again). False if
    /// the layer isn't there, is locked, the picture is the wrong size, or nothing changed.
    pub fn replace_layer_rgba(&mut self, id: u32, rgba: &[u8], undo: bool) -> bool {
        let _probe = krayumi_probe::span("painter.replace_layer_rgba");
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.locked {
            return false;
        }
        let Some(tiles) = self.picture_tiles(rgba) else {
            return false;
        };
        let now = &self.layers[idx].surface.tiles;
        let mut snap = Snapshot::new();
        for key in now.keys().chain(tiles.keys()) {
            if now.get(key) != tiles.get(key) {
                snap.insert(*key, now.get(key).cloned());
            }
        }
        if snap.is_empty() {
            return false;
        }
        let keys: Vec<TileKey> = snap.keys().copied().collect();
        let l = &mut self.layers[idx];
        l.surface.tiles = tiles;
        l.surface.dirty.extend(keys);
        self.unstyle(idx);
        self.mark_layer(idx);
        if undo {
            self.push_undo(Edit::Tiles {
                drawing: 0,
                layer: id,
                mask: false,
                snap,
            });
        }
        true
    }

    /// Put a picture (straight-alpha sRGB RGBA8, `w` × `h`) in place of a layer's pixels in
    /// the box from (`x0`, `y0`), clipped to the canvas: one undo step if `undo`. False if
    /// the layer isn't there or is locked, the picture is the wrong size, or nothing
    /// changed. (Live watercolour writes the wet area many times a second this way.)
    #[allow(clippy::needless_range_loop, clippy::too_many_arguments)]
    pub fn replace_layer_box(
        &mut self,
        id: u32,
        x0: i32,
        y0: i32,
        w: usize,
        h: usize,
        rgba: &[u8],
        undo: bool,
    ) -> bool {
        if !self.idle() || rgba.len() != w * h * 4 {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.locked {
            return false;
        }
        let ts = TILE_SIZE as i32;
        let (cw, ch) = (self.width as i32, self.height as i32);
        let (bx0, by0) = (x0.max(0), y0.max(0));
        let (bx1, by1) = ((x0 + w as i32).min(cw), (y0 + h as i32).min(ch));
        if bx1 <= bx0 || by1 <= by0 {
            return false;
        }
        let mut snap = Snapshot::new();
        let mut keys = Vec::new();
        let l = &mut self.layers[idx];
        for ty in by0.div_euclid(ts)..=(by1 - 1).div_euclid(ts) {
            for tx in bx0.div_euclid(ts)..=(bx1 - 1).div_euclid(ts) {
                let key = (tx, ty);
                let old = l.surface.tiles.get(&key).cloned();
                let mut t = old.clone().unwrap_or_else(empty_tile);
                for py in 0..TILE_SIZE {
                    let y = ty * ts + py as i32;
                    if y < by0 || y >= by1 {
                        continue;
                    }
                    for px in 0..TILE_SIZE {
                        let x = tx * ts + px as i32;
                        if x < bx0 || x >= bx1 {
                            continue;
                        }
                        let i = (((y - y0) as usize) * w + (x - x0) as usize) * 4;
                        t[py][px] = if rgba[i + 3] == 0 {
                            [0; 4]
                        } else {
                            let c = [rgba[i], rgba[i + 1], rgba[i + 2]].map(|v| v as f32 / 255.0);
                            premul_fix15(c, rgba[i + 3] as f32 / 255.0)
                        };
                    }
                }
                let empty = t.iter().all(|r| r.iter().all(|p| p[3] == 0));
                let new = (!empty).then_some(t);
                if new != old {
                    snap.insert(key, old);
                    match new {
                        Some(t) => {
                            l.surface.tiles.insert(key, t);
                        }
                        None => {
                            l.surface.tiles.remove(&key);
                        }
                    }
                    keys.push(key);
                }
            }
        }
        if keys.is_empty() {
            return false;
        }
        l.surface.dirty.extend(keys);
        self.unstyle(idx);
        self.mark_layer(idx);
        if undo {
            self.push_undo(Edit::Tiles {
                drawing: 0,
                layer: id,
                mask: false,
                snap,
            });
        }
        true
    }

    /// Bring back a saved layer's pixels (the drawing history). `imported` keeps a
    /// layer that held an imported picture marked as such.
    pub fn restore_layer(&mut self, name: &str, rgba: &[u8], imported: bool) -> u32 {
        self.add_pixels_layer(name.to_string(), rgba, imported)
    }

    /// Give a layer a mask from a saved greyscale picture (one byte per canvas
    /// pixel, 255 = shown). Not an undo step: for restoring a drawing.
    pub fn restore_mask(&mut self, id: u32, gray: &[u8]) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        if !self.idle() || gray.len() != w * h {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        // a mask pixel of grey g is black paint with alpha 1 - g (white = nothing painted)
        let rgba: Vec<u8> = gray.iter().flat_map(|&g| [0, 0, 0, 255 - g]).collect();
        let Some(tiles) = self.picture_tiles(&rgba) else {
            return false;
        };
        let l = &mut self.layers[idx];
        l.set_editing(false);
        l.mask = Some(UndoSurface {
            tiles,
            ..UndoSurface::default()
        });
        self.unstyle(idx);
        self.mark_layer(idx);
        true
    }

    // ---- adjustments and gradients: previewed live, one undo step ----

    /// Start adjusting the active layer (or painting a gradient on it).
    pub fn adjust_begin(&mut self) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(li) = self.index_of(self.active) else {
            return false;
        };
        if self.layers[li].props.locked || !self.shown(li) || self.layers[li].props.adjust.is_some()
        {
            return false;
        }
        let l = &self.layers[li];
        // (the layer's tiles copied on every core natively: a 4K layer is 130 MB)
        self.adjusting = Some((l.id, copy_tiles(&l.surface.tiles)));
        self.adjust_session += 1;
        self.adjust_src = None;
        true
    }

    /// What the adjust session's preview is made from, to work it out on another thread
    /// (the layer's original, the selection, alpha lock), shared: made once a session.
    /// None when not adjusting.
    pub fn adjust_source(&mut self) -> Option<AdjustSource> {
        if let Some(src) = &self.adjust_src {
            return Some(src.clone());
        }
        let (layer, original) = self.adjusting.as_ref()?;
        let li = self.index_of(*layer)?;
        let src = AdjustSource {
            orig: std::sync::Arc::new(copy_tiles(original)),
            width: self.width,
            height: self.height,
            selection: self.selection.clone().map(std::sync::Arc::new),
            keep_alpha: self.layers[li].props.alpha_lock,
            session: self.adjust_session,
        };
        self.adjust_src = Some(src.clone());
        Some(src)
    }

    /// Show a preview worked out from [`Painter::adjust_source`] (one for an adjust session
    /// that's over is left).
    pub fn adjust_show_tiles(&mut self, t: AdjustTiles) {
        if t.session != self.adjust_session {
            return;
        }
        let Some((layer, _)) = &self.adjusting else {
            return;
        };
        let Some(li) = self.index_of(*layer) else {
            return;
        };
        let s = &mut self.layers[li].surface;
        let keys: Vec<TileKey> = s.tiles.keys().chain(t.tiles.keys()).copied().collect();
        s.dirty.extend(keys);
        s.tiles = t.tiles;
    }

    /// Paint an adjustment on: the layer shows `adjusted` (a preview worked out from
    /// [`Painter::adjust_source`]) only where `mask`'s active layer is painted, as much as it
    /// is (its alpha), the original elsewhere; only the tiles `keys` (None: all). Kept, like
    /// any preview, as one step by [`Painter::adjust_commit`].
    pub fn adjust_reveal(
        &mut self,
        adjusted: &AdjustTiles,
        mask: &Painter,
        keys: Option<&[TileKey]>,
    ) {
        if adjusted.session != self.adjust_session {
            return;
        }
        let Some((layer, original)) = &self.adjusting else {
            return;
        };
        let Some(li) = self.index_of(*layer) else {
            return;
        };
        let m = mask
            .index_of(mask.active)
            .map(|i| &mask.layers[i].surface.tiles);
        let all: Vec<TileKey>;
        let keys = match keys {
            Some(k) => k,
            None => {
                all = original
                    .keys()
                    .chain(adjusted.tiles.keys())
                    .copied()
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect();
                &all
            }
        };
        const ONE: f32 = (1u32 << 15) as f32;
        let clear = empty_tile();
        let s = &mut self.layers[li].surface;
        for k in keys {
            let o = original.get(k).map_or(&*clear, |t| &**t);
            let a = adjusted.tiles.get(k).map_or(&*clear, |t| &**t);
            let mt = m.and_then(|m| m.get(k));
            let out = match mt {
                // (nothing painted here: the original)
                None => original.get(k).cloned(),
                Some(mt) => {
                    let mut t = empty_tile();
                    for (r, row) in t.iter_mut().enumerate() {
                        for (c, p) in row.iter_mut().enumerate() {
                            let w = (mt[r][c][3] as f32 / ONE).clamp(0.0, 1.0);
                            let (x, y) = (o[r][c], a[r][c]);
                            *p = [0, 1, 2, 3].map(|i| {
                                (x[i] as f32 + (y[i] as f32 - x[i] as f32) * w).round() as u16
                            });
                        }
                    }
                    Some(t)
                }
            };
            match out {
                Some(t) => {
                    s.tiles.insert(*k, t);
                }
                None => {
                    s.tiles.remove(k);
                }
            }
            s.dirty.insert(*k);
        }
    }

    // ---- adjustment layers ----------------------------------------------

    /// Add an adjustment layer above the active one (with a mask, which tools
    /// then paint on). `spec` is the app's own description, kept as given.
    /// Returns its id (0 = limit reached).
    pub fn add_adjustment_layer(
        &mut self,
        name: &str,
        adj: adjust::ColourAdjust,
        spec: &str,
    ) -> u32 {
        if !self.idle() || self.layers.len() >= self.layer_cap() {
            return 0;
        }
        self.stop_mask_editing();
        let id = self.next_id;
        self.next_id += 1;
        let index = self
            .index_of(self.active)
            .map_or(self.layers.len(), |i| i + 1);
        let mut props = LayerProps::named(name.chars().take(60).collect::<String>());
        props.adjust = Some(Box::new(adj));
        props.adjust_spec = spec.into();
        let mut layer = Layer::new(id, props);
        layer.group = index
            .checked_sub(1)
            .and_then(|i| self.layers.get(i))
            .map_or(0, |l| l.group);
        layer.mask = Some(UndoSurface::default());
        layer.set_editing(true);
        self.perform(Edit::Insert {
            index,
            layer: Box::new(layer),
        });
        self.active = id;
        id
    }

    /// Change an adjustment layer's settings live (no undo step yet: see
    /// [`Self::adjustment_commit`]).
    pub fn adjustment_preview(&mut self, id: u32, adj: adjust::ColourAdjust, spec: &str) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.adjust.is_none() {
            return false;
        }
        if self
            .adjust_layer_before
            .as_ref()
            .is_none_or(|(l, _)| *l != id)
        {
            self.adjustment_commit();
            self.adjust_layer_before = Some((id, self.layers[idx].props.clone()));
        }
        let mut props = self.layers[idx].props.clone();
        props.adjust = Some(Box::new(adj));
        props.adjust_spec = spec.into();
        self.apply(Edit::Props { layer: id, props });
        true
    }

    /// Record the previewed adjustment-layer change as one undo step.
    pub fn adjustment_commit(&mut self) -> bool {
        let Some((id, before)) = self.adjust_layer_before.take() else {
            return false;
        };
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props == before {
            return false;
        }
        self.push_undo(Edit::Props {
            layer: id,
            props: before,
        });
        true
    }

    /// `tiles` with an adjustment applied (through `mask`, at `opacity`).
    fn adjusted(
        tiles: &TileMap,
        adj: &adjust::ColourAdjust,
        opacity: f32,
        mask: Option<&TileMap>,
    ) -> TileMap {
        tiles
            .iter()
            .map(|(k, t)| {
                let mut t = t.clone();
                let m = mask.and_then(|m| m.get(k));
                for (r, row) in t.iter_mut().enumerate() {
                    for (c, p) in row.iter_mut().enumerate() {
                        if p[3] == 0 {
                            continue;
                        }
                        let w = opacity * m.map_or(1.0, |m| mask_value(m[r][c]));
                        if w <= 0.0 {
                            continue;
                        }
                        let (col, a) = unpremul_srgb(*p);
                        let to = adjust::colour_op(adj, col);
                        let mix = [0, 1, 2].map(|i| col[i] + (to[i] - col[i]) * w);
                        *p = premul_fix15(mix, a);
                    }
                }
                (*k, t)
            })
            .collect()
    }

    pub fn is_adjusting(&self) -> bool {
        self.adjusting.is_some()
    }

    fn adjust_show(&mut self, make: impl FnOnce(&TileMap, &adjust::Area<'_>) -> TileMap) {
        let Some((layer, original)) = &self.adjusting else {
            return;
        };
        let Some(li) = self.index_of(*layer) else {
            return;
        };
        let area = adjust::Area {
            width: self.width,
            height: self.height,
            selection: self.selection.as_deref(),
            keep_alpha: self.layers[li].props.alpha_lock,
        };
        let next = make(original, &area);
        let s = &mut self.layers[li].surface;
        let keys: Vec<TileKey> = s.tiles.keys().chain(next.keys()).copied().collect();
        s.dirty.extend(keys);
        s.tiles = next;
    }

    /// Show the layer with these colour adjustments (from the original each time).
    pub fn adjust_preview(&mut self, a: adjust::ColourAdjust) {
        self.adjust_show(|o, area| adjust::adjust_tiles(o, &a, area));
    }

    /// Show the layer with a filter applied (from the original each time).
    pub fn filter_preview(&mut self, f: filters::Filter) {
        self.adjust_show(|o, area| filters::filter_tiles(o, &f, area));
    }

    /// Show the layer with this gradient painted over it.
    pub fn gradient_preview(&mut self, g: adjust::Gradient) {
        self.adjust_show(|o, area| adjust::gradient_tiles(o, &g, area));
    }

    /// Keep what's previewed as one undo step. False if nothing changed.
    pub fn adjust_commit(&mut self) -> bool {
        self.adjust_src = None;
        let Some((layer, original)) = self.adjusting.take() else {
            return false;
        };
        let Some(li) = self.index_of(layer) else {
            return false;
        };
        let now = &self.layers[li].surface.tiles;
        let mut snap = Snapshot::new();
        for key in original.keys().chain(now.keys()) {
            if original.get(key) != now.get(key) {
                snap.insert(*key, original.get(key).cloned());
            }
        }
        if snap.is_empty() {
            return false;
        }
        self.push_undo(Edit::Tiles {
            drawing: 0,
            layer,
            mask: self.editing_mask(layer),
            snap,
        });
        true
    }

    /// Put the layer back as it was.
    pub fn adjust_cancel(&mut self) {
        self.adjust_src = None;
        let Some((layer, original)) = self.adjusting.take() else {
            return;
        };
        if let Some(li) = self.index_of(layer) {
            let s = &mut self.layers[li].surface;
            let keys: Vec<TileKey> = s.tiles.keys().chain(original.keys()).copied().collect();
            s.dirty.extend(keys);
            s.tiles = original;
        }
    }

    // ---- shared canvases: other people's strokes ----

    /// Keep track of which drawings' tiles recorded edits change (strokes, fills,
    /// transforms, undo and redo), for [`Painter::take_edited`]; off forgets them.
    pub fn track_edits(&mut self, on: bool) {
        self.edited = on.then(HashMap::new);
    }

    /// The drawings whose colour tiles recorded edits changed since the last call (with
    /// [`Painter::track_edits`] on), and those tiles. A layer showing no drawing counts
    /// as drawing 0 (its own pixels).
    pub fn take_edited(&mut self) -> Vec<(u32, Vec<(i32, i32)>)> {
        let Some(m) = &mut self.edited else {
            return Vec::new();
        };
        m.drain()
            .map(|(d, k)| (d, k.into_iter().collect()))
            .collect()
    }

    fn note_edited(&mut self, e: &Edit) {
        if self.edited.is_none() {
            return;
        }
        match e {
            Edit::Tiles {
                layer,
                snap,
                mask: false,
                drawing,
            } => {
                let d = if *drawing != 0 {
                    *drawing
                } else {
                    self.layers
                        .iter()
                        .find(|l| l.id == *layer)
                        .map_or(0, |l| l.drawing)
                };
                if let Some(m) = &mut self.edited {
                    m.entry(d).or_default().extend(snap.keys().copied());
                }
            }
            Edit::Batch(list) => {
                for e in list {
                    self.note_edited(e);
                }
            }
            _ => {}
        }
    }

    /// Put tiles decoded ahead into a drawing (others' changes; not an undo step): `set`
    /// replaces those tiles, `clear` empties those. The drawing may be showing (the layer's
    /// changed tiles are marked for the picture) or kept. False when it's the drawing the
    /// local stroke is painting (try again once it ends).
    pub fn patch_drawing(
        &mut self,
        drawing: u32,
        set: Vec<((i32, i32), DecodedTile)>,
        clear: &[(i32, i32)],
    ) -> bool {
        if drawing == 0 {
            return false;
        }
        if let Some(idx) = self.layers.iter().position(|l| l.drawing == drawing) {
            if !self.idle() && self.layers[idx].id == self.active {
                return false;
            }
            let l = &mut self.layers[idx];
            for k in clear {
                if l.surface.tiles.remove(k).is_some() {
                    l.surface.dirty.insert(*k);
                }
            }
            for (k, t) in set {
                l.surface.tiles.insert(k, t.0);
                l.surface.dirty.insert(k);
            }
            self.unstyle(idx);
            return true;
        }
        let Some(tiles) = self.cels.get_mut(&drawing) else {
            // (a drawing new here: its tiles; nothing to clear in one that has none)
            if !set.is_empty() {
                self.next_drawing = self.next_drawing.max(drawing + 1);
                self.cels
                    .insert(drawing, set.into_iter().map(|(k, t)| (k, t.0)).collect());
            }
            return true;
        };
        for k in clear {
            tiles.remove(k);
        }
        for (k, t) in set {
            tiles.insert(k, t.0);
        }
        true
    }

    /// Add a layer without an undo step (e.g. a layer for another person). Returns its id.
    pub fn add_layer_silent(&mut self, name: &str) -> u32 {
        // (opening a file: every layer, up to the ceiling, whatever the budget)
        if self.layers.len() >= MAX_LAYERS {
            return 0;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.layers.push(Layer::new(
            id,
            LayerProps::named(name.chars().take(60).collect::<String>()),
        ));
        id
    }

    /// Move a layer to `to` (0 = bottom) without an undo step (someone else moved a shared
    /// layer). The history's steps that place layers by position would point at the wrong
    /// layers afterwards: the caller clears the history (`clear_history`).
    pub fn move_layer_silent(&mut self, id: u32, to: usize) -> bool {
        let Some(from) = self.index_of(id) else {
            return false;
        };
        let to = to.min(self.layers.len() - 1);
        if !self.idle() || from == to {
            return false;
        }
        let l = self.layers.remove(from);
        self.layers.insert(to, l);
        self.mark_all();
        true
    }

    /// Remove a layer without an undo step (someone else deleted a shared layer). As with
    /// [`Painter::move_layer_silent`], the caller clears the history.
    pub fn remove_layer_silent(&mut self, id: u32) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        if !self.idle() || self.layers.len() <= 1 {
            return false;
        }
        self.mark_layer(index);
        let layer = self.layers.remove(index);
        if layer.id == self.active {
            let i = index
                .saturating_sub(1)
                .min(self.layers.len().saturating_sub(1));
            self.active = self.layers.get(i).map_or(0, |l| l.id);
        }
        self.mark_all();
        true
    }

    /// Erase a layer without an undo step (before redrawing someone's strokes).
    pub fn clear_layer_silent(&mut self, id: u32) {
        if let Some(idx) = self.index_of(id) {
            self.mark_layer(idx);
            self.unstyle(idx);
            // (the tiles emptied are changes too: the GPU's copy is told, or it went on
            // showing them, someone's live stroke left on screen after its preview went)
            let c = self.layers[idx].colour_mut();
            let gone: Vec<TileKey> = c.tiles.keys().copied().collect();
            c.dirty.extend(gone);
            c.tiles.clear();
        }
    }

    /// Start another person's stroke `key` on `layer` (any number at once,
    /// alongside the local stroke; never undoable here).
    pub fn remote_begin(&mut self, key: u32, layer: u32) -> bool {
        if self.index_of(layer).is_none() {
            return false;
        }
        self.remote.insert(key, (layer, BrushState::default()));
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn remote_to(
        &mut self,
        key: u32,
        brush: &Brush,
        x: f32,
        y: f32,
        pressure: f32,
        dtime: f64,
    ) {
        let Some((layer, state)) = self.remote.get_mut(&key) else {
            return;
        };
        let layer = *layer;
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == layer) {
            // a remote stroke must not land in the local stroke's undo snapshot
            let c = l.colour_mut();
            let rec = c.recording.take();
            brush.stroke_to(state, c, x, y, pressure, 0.0, 0.0, dtime);
            c.recording = rec;
        }
    }

    pub fn remote_end(&mut self, key: u32, brush: &Brush) {
        let Some((layer, mut state)) = self.remote.remove(&key) else {
            return;
        };
        if let Some(l) = self.layers.iter_mut().find(|l| l.id == layer) {
            let c = l.colour_mut();
            let rec = c.recording.take();
            brush.finish_stroke(&mut state, c);
            c.recording = rec;
        }
    }

    /// How many undo steps are kept (clamped to [`UNDO_LIMIT_RANGE`]); fewer than the
    /// history holds now drops the oldest.
    pub fn set_undo_limit(&mut self, n: usize) {
        self.undo_limit = n.clamp(*UNDO_LIMIT_RANGE.start(), *UNDO_LIMIT_RANGE.end());
        let over = self.undo.len().saturating_sub(self.undo_limit);
        self.undo.drain(..over);
        self.dropped = None;
    }

    pub fn undo_limit(&self) -> usize {
        self.undo_limit
    }

    /// Forget the undo/redo history (e.g. after setting up starter layers,
    /// so the first undo doesn't take the setup apart).
    pub fn clear_history(&mut self) {
        self.dropped = None;
        self.undo.clear();
        self.redo.clear();
    }

    // ---- drawings (animation cels) ---------------------------------------
    //
    // Each layer shows one drawing at a time; the others wait in `cels`. Moving to
    // another frame swaps them (`show_drawings`): nothing is copied. Undo steps
    // remember their drawing, so undoing a stroke from another frame changes that
    // drawing, not the one showing ([`Painter::undo_drawing`] says which it is).

    /// Give tile edits that don't know their drawing the one their layer shows (a
    /// layer showing none gets a new drawing: drawing on an empty cel starts one).
    fn tag_drawings(&mut self, e: &mut Edit) {
        match e {
            Edit::Tiles {
                layer,
                mask: false,
                drawing,
                ..
            } if *drawing == 0 => {
                let next = self.next_drawing;
                if let Some(l) = self.layer_mut(*layer) {
                    if l.drawing == 0 {
                        l.drawing = next;
                        self.next_drawing += 1;
                    }
                    *drawing = self.layer_mut(*layer).map_or(0, |l| l.drawing);
                }
            }
            Edit::Batch(list) => {
                for e in list {
                    self.tag_drawings(e);
                }
            }
            _ => {}
        }
    }

    /// Give every layer that has paint but no drawing yet (an imported or pasted
    /// picture, a restored layer) a drawing of its own.
    pub fn ensure_drawings(&mut self) {
        for i in 0..self.layers.len() {
            if self.layers[i].drawing == 0 && !self.layers[i].surface.tiles.is_empty() {
                let id = self.new_drawing();
                self.layers[i].drawing = id;
            }
        }
    }

    /// The drawing a layer shows (0 = none yet).
    pub fn layer_drawing(&self, id: u32) -> u32 {
        self.layers
            .iter()
            .find(|l| l.id == id)
            .map_or(0, |l| l.drawing)
    }

    /// Show other drawings: `pairs` is (layer id, drawing id) flattened; drawing 0
    /// shows an empty cel. Not an undo step. False if busy (a stroke, transform,
    /// adjustment or mask being edited) or a layer is missing; nothing changes then.
    pub fn show_drawings(&mut self, pairs: &[u32]) -> bool {
        if !self.idle()
            || self.layers.iter().any(|l| l.editing_mask)
            || !pairs.len().is_multiple_of(2)
        {
            return false;
        }
        let pairs: Vec<(u32, u32)> = pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| (c[0], c[1]))
            .collect();
        if pairs.iter().any(|&(l, _)| self.index_of(l).is_none()) {
            return false;
        }
        // a drawing can show on one layer only
        for (i, &(_, d)) in pairs.iter().enumerate() {
            if d != 0 && pairs[i + 1..].iter().any(|&(_, e)| e == d) {
                return false;
            }
        }
        self.ensure_drawings();
        for &(id, drawing) in &pairs {
            let Some(idx) = self.index_of(id) else {
                continue;
            };
            let l = &mut self.layers[idx];
            if l.drawing == drawing {
                continue;
            }
            let old = std::mem::take(&mut l.surface.tiles);
            // a layer's dirty tiles: everywhere either drawing has paint
            let mut keys: HashSet<TileKey> = old.keys().copied().collect();
            // (moved, not changed: a save needn't read them again for this)
            if l.drawing != 0 {
                self.cels.put_back(l.drawing, old);
            }
            let new = if drawing == 0 {
                TileMap::new()
            } else {
                self.cels.take_out(drawing).unwrap_or_default()
            };
            keys.extend(new.keys().copied());
            let l = &mut self.layers[idx];
            l.surface.tiles = new;
            l.drawing = drawing;
            l.surface.dirty.extend(keys);
            self.next_drawing = self.next_drawing.max(drawing + 1);
        }
        true
    }

    /// Drawings up to `id` exist elsewhere (the app's frame store, a project opened into
    /// it): new drawings get ids past it.
    pub fn reserve_drawings(&mut self, id: u32) {
        self.next_drawing = self.next_drawing.max(id.saturating_add(1));
    }

    /// A new, empty drawing's id (it shows nowhere until `show_drawings`).
    pub fn new_drawing(&mut self) -> u32 {
        let id = self.next_drawing;
        self.next_drawing += 1;
        id
    }

    /// The tiles of a drawing, wherever it is (showing on a layer, or kept).
    pub(crate) fn drawing_tiles(&self, drawing: u32) -> Option<&TileMap> {
        if drawing == 0 {
            return None;
        }
        self.layers
            .iter()
            .find(|l| l.drawing == drawing)
            .map(|l| &l.surface.tiles)
            .or_else(|| self.cels.get(&drawing))
    }

    /// A copy of a drawing (for a duplicated frame); returns the copy's id.
    pub fn copy_drawing(&mut self, drawing: u32) -> u32 {
        let tiles = self.drawing_tiles(drawing).cloned().unwrap_or_default();
        let id = self.new_drawing();
        self.cels.insert(id, tiles);
        self.copy_base(drawing, id);
        id
    }

    /// A "boiled" copy of a drawing: the same lines nudged by a smooth wobble of up to
    /// `amount` pixels, different for each `seed`, as if traced again by hand. Held
    /// frames alternating between a drawing and its boils look alive. Returns the
    /// copy's id (0: no such drawing, or busy).
    pub fn boil_drawing(&mut self, drawing: u32, amount: f32, seed: u32) -> u32 {
        if !self.idle() {
            return 0;
        }
        let Some(tiles) = self.drawing_tiles(drawing) else {
            return 0;
        };
        let (w, h) = (self.width as usize, self.height as usize);
        let src = self.tiles_rgba(tiles);
        // where there's paint (in tiles), and a margin it can move into
        let ts = TILE_SIZE as i64;
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for &(tx, ty) in tiles.keys() {
            x0 = x0.min(tx as i64 * ts);
            y0 = y0.min(ty as i64 * ts);
            x1 = x1.max((tx as i64 + 1) * ts);
            y1 = y1.max((ty as i64 + 1) * ts);
        }
        let amount = amount.clamp(0.0, 16.0);
        let pad = amount.ceil() as i64 + 1;
        let clampx = |v: i64| v.clamp(0, w as i64) as usize;
        let clampy = |v: i64| v.clamp(0, h as i64) as usize;
        let (x0, x1) = (clampx(x0 - pad), clampx(x1 + pad));
        let (y0, y1) = (clampy(y0 - pad), clampy(y1 + pad));
        let mut out = vec![0u8; w * h * 4];
        // the wobble: smooth noise, a cell every ~40 px (about a stroke's curve)
        let cell = 40.0f32;
        let noise = |x: f32, y: f32, k: u32| -> f32 {
            let hash = |ix: i32, iy: i32| -> f32 {
                let mut v = (ix as u32)
                    .wrapping_mul(0x9e37_79b1)
                    .wrapping_add((iy as u32).wrapping_mul(0x85eb_ca77))
                    .wrapping_add(seed.wrapping_mul(0xc2b2_ae3d))
                    .wrapping_add(k.wrapping_mul(0x27d4_eb2f));
                v ^= v >> 15;
                v = v.wrapping_mul(0x2c1b_3c6d);
                v ^= v >> 12;
                v = v.wrapping_mul(0x297a_2d39);
                v ^= v >> 15;
                v as f32 / u32::MAX as f32 * 2.0 - 1.0
            };
            let (gx, gy) = (x / cell, y / cell);
            let (ix, iy) = (gx.floor() as i32, gy.floor() as i32);
            let (fx, fy) = (gx - ix as f32, gy - iy as f32);
            let s = |t: f32| t * t * (3.0 - 2.0 * t);
            let (sx, sy) = (s(fx), s(fy));
            let a = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * sx;
            let b = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * sx;
            a + (b - a) * sy
        };
        // sample the original, premultiplied (so edges don't pick up dark fringes)
        let at = |x: i64, y: i64| -> [f32; 4] {
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                return [0.0; 4];
            }
            let i = (y as usize * w + x as usize) * 4;
            let a = src[i + 3] as f32 / 255.0;
            [
                src[i] as f32 * a,
                src[i + 1] as f32 * a,
                src[i + 2] as f32 * a,
                a,
            ]
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32, y as f32);
                let sx = fx + noise(fx, fy, 1) * amount;
                let sy = fy + noise(fx, fy, 2) * amount;
                let (ix, iy) = (sx.floor() as i64, sy.floor() as i64);
                let (tx, ty) = (sx - ix as f32, sy - iy as f32);
                let (p00, p10, p01, p11) = (
                    at(ix, iy),
                    at(ix + 1, iy),
                    at(ix, iy + 1),
                    at(ix + 1, iy + 1),
                );
                let mut c = [0.0f32; 4];
                for k in 0..4 {
                    let top = p00[k] + (p10[k] - p00[k]) * tx;
                    let bot = p01[k] + (p11[k] - p01[k]) * tx;
                    c[k] = top + (bot - top) * ty;
                }
                if c[3] <= 0.5 / 255.0 {
                    continue;
                }
                let i = (y * w + x) * 4;
                out[i] = (c[0] / c[3]).round().clamp(0.0, 255.0) as u8;
                out[i + 1] = (c[1] / c[3]).round().clamp(0.0, 255.0) as u8;
                out[i + 2] = (c[2] / c[3]).round().clamp(0.0, 255.0) as u8;
                out[i + 3] = (c[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        let Some(boiled) = self.picture_tiles(&out) else {
            return 0;
        };
        let id = self.new_drawing();
        self.cels.insert(id, boiled);
        id
    }

    /// A drawing's pixels at full size (straight-alpha sRGB RGBA8); transparent if
    /// it's empty or unknown.
    pub fn drawing_rgba(&self, drawing: u32) -> Vec<u8> {
        match self.drawing_tiles(drawing) {
            Some(t) => self.tiles_rgba(t),
            None => vec![0; (self.width * self.height * 4) as usize],
        }
    }

    /// A copy of a drawing's tiles as they are (no conversion: a memory copy, on every
    /// core natively), to hand to another painter on another thread (an export renders
    /// with its own). `None` for an empty or unknown drawing.
    pub fn drawing_copy(&self, drawing: u32) -> Option<DrawingCopy> {
        self.drawing_tiles(drawing)
            .filter(|t| !t.is_empty())
            .map(|t| DrawingCopy(copy_tiles(t)))
    }

    /// Where a drawing has tiles (column, row), sorted; none for an unknown drawing. To
    /// copy a big drawing a part at a time ([`Painter::drawing_copy_tiles`]), or with
    /// [`Painter::drawing_tile_rgba`] to read one a tile at a time (on many threads at once).
    pub fn drawing_tile_keys(&self, drawing: u32) -> Vec<(i32, i32)> {
        let mut k: Vec<(i32, i32)> = self
            .drawing_tiles(drawing)
            .map(|t| t.keys().copied().collect())
            .unwrap_or_default();
        k.sort_unstable();
        k
    }

    /// A copy of some of a drawing's tiles (those it has of `keys`), as
    /// [`Painter::drawing_copy`] copies them all.
    /// The copies go into `spare`'s memory while it lasts.
    pub fn drawing_copy_tiles(
        &self,
        drawing: u32,
        keys: &[(i32, i32)],
        spare: &mut TileBuffers,
    ) -> DrawingCopy {
        let Some(tiles) = self.drawing_tiles(drawing) else {
            return DrawingCopy::empty();
        };
        // (on this thread alone: a part is small, and other threads may be busy)
        DrawingCopy(
            keys.iter()
                .filter_map(|k| {
                    let t = tiles.get(k)?;
                    let copy = match spare.0.pop() {
                        Some(mut b) => {
                            *b = **t;
                            b
                        }
                        None => t.clone(),
                    };
                    Some((*k, copy))
                })
                .collect(),
        )
    }

    /// A kept drawing taken out (not showing; the export's own painter lets go of what it's
    /// done with this way, to reuse the memory).
    pub fn take_drawing_copy(&mut self, drawing: u32) -> Option<DrawingCopy> {
        self.cels.remove(&drawing).map(DrawingCopy)
    }

    /// Counts changes to the history (new edits, undo, redo): a drawing copied a part at a
    /// time is copied again if it moved meanwhile.
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// Keep a copied drawing here (as one not showing), replacing one with that id. Not
    /// an undo step; [`Painter::forget_drawing`] lets go of it.
    pub fn put_drawing_copy(&mut self, drawing: u32, copy: DrawingCopy) {
        if drawing == 0 {
            return;
        }
        self.next_drawing = self.next_drawing.max(drawing + 1);
        self.cels.insert(drawing, copy.0);
    }

    /// Whether a drawing has no paint.
    pub fn drawing_empty(&self, drawing: u32) -> bool {
        self.drawing_tiles(drawing).is_none_or(|t| t.is_empty())
    }

    /// Load a drawing's pixels (straight-alpha sRGB RGBA8, canvas size), replacing
    /// it if it exists. Not an undo step: for opening a project.
    pub fn put_drawing(&mut self, drawing: u32, rgba: &[u8]) -> bool {
        if drawing == 0 || !self.idle() {
            return false;
        }
        let Some(tiles) = self.picture_tiles(rgba) else {
            return false;
        };
        self.next_drawing = self.next_drawing.max(drawing + 1);
        if let Some(idx) = self.layers.iter().position(|l| l.drawing == drawing) {
            let l = &mut self.layers[idx];
            let keys: Vec<TileKey> = l
                .surface
                .tiles
                .keys()
                .chain(tiles.keys())
                .copied()
                .collect();
            l.surface.tiles = tiles;
            l.surface.dirty.extend(keys);
        } else {
            self.cels.insert(drawing, tiles);
        }
        true
    }

    /// Forget kept drawings that aren't in `keep` (frames deleted for good). Drawings
    /// still in the undo history are kept too.
    pub fn drop_drawings_except(&mut self, keep: &[u32]) {
        let mut used: HashSet<u32> = keep.iter().copied().collect();
        fn collect(e: &Edit, used: &mut HashSet<u32>) {
            match e {
                Edit::Tiles { drawing, .. } => {
                    used.insert(*drawing);
                }
                Edit::Canvas {
                    drawings, swaps, ..
                } => {
                    used.extend(drawings.iter().map(|(d, _)| *d));
                    used.extend(swaps.iter().flat_map(|&(a, b)| [a, b]));
                }
                Edit::Batch(list) => list.iter().for_each(|e| collect(e, used)),
                _ => {}
            }
        }
        for e in self.undo.iter().chain(&self.redo) {
            collect(e, &mut used);
        }
        self.cels.retain(|d, _| used.contains(d));
    }

    /// A drawing's tiles packed for the frame store: `u32` count, then per tile `i32`
    /// x, `i32` y and 64×64 straight-alpha sRGB RGBA8 (the project file's tiles). Only
    /// tiles with paint; empty for an unknown drawing.
    pub fn drawing_tiles_packed(&self, drawing: u32) -> Vec<u8> {
        pack_tiles(self.drawing_tiles(drawing))
    }

    /// [`Painter::drawing_tiles_packed`] at 16 bits a channel (the count has
    /// [`DEEP_TILES`] set): for a 16-bit project's frame store.
    pub fn drawing_tiles_packed16(&self, drawing: u32) -> Vec<u8> {
        pack_tiles16(self.drawing_tiles(drawing))
    }

    /// A copy of a layer's mask as it is (a memory copy; None: it has none), for another
    /// painter ([`Painter::put_mask_copy`]).
    pub fn mask_copy(&self, id: u32) -> Option<DrawingCopy> {
        self.index_of(id)
            .and_then(|i| self.layers[i].mask_surface())
            .map(|m| DrawingCopy(copy_tiles(&m.tiles)))
    }

    /// Give a layer a copied mask, without an undo step. False if busy or no such layer.
    pub fn put_mask_copy(&mut self, id: u32, mask: DrawingCopy) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        self.mark_layer(idx);
        let l = &mut self.layers[idx];
        l.set_editing(false);
        l.mask = Some(UndoSurface {
            tiles: mask.0,
            ..UndoSurface::default()
        });
        self.unstyle(idx);
        self.mark_layer(idx);
        true
    }

    /// A layer's mask as packed tiles (as [`Painter::drawing_tiles_packed`]); empty when the
    /// layer has no mask (a mask that shows everything is a count of 0).
    pub fn mask_tiles_packed(&self, id: u32) -> Vec<u8> {
        self.index_of(id)
            .and_then(|i| self.layers[i].mask_surface())
            .map_or_else(Vec::new, |m| pack_tiles(Some(&m.tiles)))
    }

    /// Put a layer's mask from packed tiles without an undo step (a shared layer's mask
    /// changed elsewhere); empty bytes remove the mask. False if busy or the bytes don't
    /// add up.
    pub fn put_mask_tiles(&mut self, id: u32, packed: &[u8]) -> bool {
        if !self.idle() {
            return false;
        }
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if packed.is_empty() {
            self.mark_layer(idx);
            let l = &mut self.layers[idx];
            l.set_editing(false);
            l.mask = None;
            self.unstyle(idx);
            self.mark_layer(idx);
            return true;
        }
        let Some(tiles) = unpack_tiles(packed) else {
            return false;
        };
        self.mark_layer(idx);
        let l = &mut self.layers[idx];
        l.set_editing(false);
        l.mask = Some(UndoSurface {
            tiles,
            ..UndoSurface::default()
        });
        self.unstyle(idx);
        self.mark_layer(idx);
        true
    }

    /// Add an adjustment layer on top without an undo step (a shared one). Its id (0: no
    /// room, or busy).
    pub fn add_adjustment_layer_silent(
        &mut self,
        name: &str,
        adj: adjust::ColourAdjust,
        spec: &str,
    ) -> u32 {
        if !self.idle() || self.layers.len() >= self.layer_cap() {
            return 0;
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut props = LayerProps::named(name.chars().take(60).collect::<String>());
        props.adjust = Some(Box::new(adj));
        props.adjust_spec = spec.into();
        let mut layer = Layer::new(id, props);
        layer.mask = Some(UndoSurface::default());
        self.layers.push(layer);
        self.mark_all();
        id
    }

    /// Change an adjustment layer's settings without an undo step (changed elsewhere).
    pub fn set_adjustment_silent(
        &mut self,
        id: u32,
        adj: adjust::ColourAdjust,
        spec: &str,
    ) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        if self.layers[idx].props.adjust.is_none() || !self.idle() {
            return false;
        }
        let props = &mut self.layers[idx].props;
        props.adjust = Some(Box::new(adj));
        props.adjust_spec = spec.into();
        self.mark_all();
        true
    }

    /// Load a drawing from packed tiles (as [`Painter::drawing_tiles_packed`] makes them),
    /// replacing it if it exists. Not an undo step. False if busy or the bytes don't
    /// add up.
    pub fn put_drawing_tiles(&mut self, drawing: u32, packed: &[u8]) -> bool {
        if drawing == 0 || !self.idle() {
            return false;
        }
        let Some(tiles) = unpack_tiles(packed) else {
            return false;
        };
        self.next_drawing = self.next_drawing.max(drawing + 1);
        if let Some(idx) = self.layers.iter().position(|l| l.drawing == drawing) {
            let l = &mut self.layers[idx];
            let keys = changed_tiles(&l.surface.tiles, &tiles);
            l.surface.tiles = tiles;
            l.surface.dirty.extend(keys);
        } else {
            self.cels.insert(drawing, tiles);
        }
        true
    }

    /// Load a drawing from tiles decoded ahead of time ([`decode_tile`], on any thread),
    /// replacing it if it exists. Not an undo step. False if busy.
    pub fn put_drawing_decoded(
        &mut self,
        drawing: u32,
        tiles: Vec<((i32, i32), DecodedTile)>,
    ) -> bool {
        if drawing == 0 || !self.idle() {
            return false;
        }
        let tiles: TileMap = tiles.into_iter().map(|(k, t)| (k, t.0)).collect();
        self.next_drawing = self.next_drawing.max(drawing + 1);
        if let Some(idx) = self.layers.iter().position(|l| l.drawing == drawing) {
            let l = &mut self.layers[idx];
            let keys = changed_tiles(&l.surface.tiles, &tiles);
            l.surface.tiles = tiles;
            l.surface.dirty.extend(keys);
        } else {
            self.cels.insert(drawing, tiles);
        }
        true
    }

    /// One of a drawing's tiles as straight-alpha sRGB RGBA8 (64×64, 16 384 bytes) into
    /// `out`. False if there's no such tile or nothing in it.
    /// A fingerprint of a drawing's tile as it is (128 bits of its raw pixels, about a
    /// tenth of reading it out with [`Painter::drawing_tile_rgba`]): unchanged, a save may
    /// keep what it made of the tile last time.
    pub fn tile_fingerprint(&self, drawing: u32, key: (i32, i32)) -> Option<u128> {
        let px = self.drawing_tiles(drawing)?.get(&key)?;
        Some(fingerprint_words(
            px.iter().flat_map(|line| line.iter()).map(|p| {
                u64::from(p[0])
                    | u64::from(p[1]) << 16
                    | u64::from(p[2]) << 32
                    | u64::from(p[3]) << 48
            }),
        ))
    }

    /// [`Painter::drawing_tile_rgba`] at 16 bits a channel: straight-alpha sRGB RGBA16 as
    /// little-endian bytes (32 768 into `out`), for 16-bit project files.
    pub fn drawing_tile_rgba16(&self, drawing: u32, key: (i32, i32), out: &mut [u8]) -> bool {
        let Some(px) = self.drawing_tiles(drawing).and_then(|t| t.get(&key)) else {
            return false;
        };
        if out.len() != TILE_SIZE * TILE_SIZE * 8 {
            return false;
        }
        encode_tile16(&DecodedTile(px.clone()), out)
    }

    /// A drawing's pixels at full size as straight-alpha sRGB RGBA16 (little-endian bytes,
    /// 8 a pixel); transparent if it's empty or unknown.
    pub fn drawing_rgba16(&self, drawing: u32) -> Vec<u8> {
        match self.drawing_tiles(drawing) {
            Some(t) => self.tiles_rgba16(t),
            None => vec![0u8; (self.width * self.height * 8) as usize],
        }
    }

    /// A layer's own pixels at 16 bits a channel (as [`Painter::layer_rgba`]).
    pub fn layer_rgba16(&self, id: u32) -> Vec<u8> {
        let Some(l) = self.layers.iter().find(|l| l.id == id) else {
            return Vec::new();
        };
        self.tiles_rgba16(&l.colour().tiles)
    }

    fn tiles_rgba16(&self, tiles: &TileMap) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let ts = TILE_SIZE;
        let mut out = vec![0u8; w * h * 8];
        let mut t = vec![0u8; ts * ts * 8];
        for (&(tx, ty), px) in tiles {
            if tx < 0 || ty < 0 {
                continue;
            }
            let (x0, y0) = (tx as usize * ts, ty as usize * ts);
            if x0 >= w || y0 >= h {
                continue;
            }
            encode_tile16(&DecodedTile(px.clone()), &mut t);
            let n = ts.min(w - x0);
            for row in 0..ts.min(h - y0) {
                let dst = ((y0 + row) * w + x0) * 8;
                out[dst..dst + n * 8].copy_from_slice(&t[row * ts * 8..(row * ts + n) * 8]);
            }
        }
        out
    }

    pub fn drawing_tile_rgba(&self, drawing: u32, key: (i32, i32), out: &mut [u8]) -> bool {
        let ts = TILE_SIZE;
        let Some(px) = self.drawing_tiles(drawing).and_then(|t| t.get(&key)) else {
            return false;
        };
        if out.len() != ts * ts * 4 {
            return false;
        }
        let mut any = false;
        for (row, line) in px.iter().enumerate() {
            for (col, p) in line.iter().enumerate() {
                let i = (row * ts + col) * 4;
                if p[3] == 0 {
                    out[i..i + 4].fill(0);
                    continue;
                }
                any = true;
                let (c, a) = unpremul_srgb(*p);
                out[i] = (c[0] * 255.0).round() as u8;
                out[i + 1] = (c[1] * 255.0).round() as u8;
                out[i + 2] = (c[2] * 255.0).round() as u8;
                out[i + 3] = (a * 255.0).round() as u8;
            }
        }
        any
    }

    /// Take a kept drawing (one not showing on any layer) out of the painter, its tiles
    /// as they are (to keep elsewhere, and put back with [`Painter::put_drawing_decoded`]).
    /// None if it's showing or unknown.
    pub fn take_drawing(&mut self, drawing: u32) -> Option<Vec<((i32, i32), DecodedTile)>> {
        let tiles = self.cels.remove(&drawing)?;
        Some(
            tiles
                .into_iter()
                .map(|(k, t)| (k, DecodedTile(t)))
                .collect(),
        )
    }

    /// Changes to the history so far (new edits, undo, redo): a different number, the
    /// layers or drawings may have changed.
    pub fn history_changes(&self) -> u64 {
        self.edits
    }

    /// Whether the engine holds a drawing's pixels (showing or kept).
    pub fn has_drawing(&self, drawing: u32) -> bool {
        drawing != 0
            && (self.cels.contains_key(&drawing)
                || self.layers.iter().any(|l| l.drawing == drawing))
    }

    /// Drawings kept here that aren't showing.
    pub fn kept_drawings(&self) -> Vec<u32> {
        self.cels.keys().copied().collect()
    }

    /// Drawings the undo / redo history changes (they must stay here to be undone).
    pub fn history_drawings(&self) -> Vec<u32> {
        let mut used = HashSet::new();
        fn collect(e: &Edit, used: &mut HashSet<u32>) {
            match e {
                Edit::Tiles { drawing, .. } if *drawing != 0 => {
                    used.insert(*drawing);
                }
                Edit::Canvas {
                    drawings, swaps, ..
                } => {
                    used.extend(drawings.iter().map(|(d, _)| *d));
                    used.extend(swaps.iter().flat_map(|&(a, b)| [a, b]));
                }
                Edit::Batch(list) => list.iter().for_each(|e| collect(e, used)),
                _ => {}
            }
        }
        for e in self.undo.iter().chain(&self.redo) {
            collect(e, &mut used);
        }
        used.into_iter().collect()
    }

    /// Let go of a kept drawing (the frame store has it). False if it isn't kept here
    /// (showing, or unknown). If the history still changes it, it must be back
    /// ([`Painter::put_drawing_tiles`]) before that undo / redo: see
    /// [`Painter::undo_drawing`].
    pub fn forget_drawing(&mut self, drawing: u32) -> bool {
        self.cels.remove(&drawing).is_some()
    }

    /// The drawing the next undo changes (0: none, or not a drawing's pixels).
    pub fn undo_drawing(&self) -> u32 {
        self.undo.last().map_or(0, edit_drawing)
    }

    /// The drawing the next redo changes (0: none, or not a drawing's pixels).
    pub fn redo_drawing(&self) -> u32 {
        self.redo.last().map_or(0, edit_drawing)
    }

    /// How many steps undo can go back over (for joining an action's steps into one).
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let _probe = krayumi_probe::span("painter.undo");
        self.dropped = None;
        self.adjust_cancel();
        if self.line_redraw.is_some() || self.line_pending.is_some() {
            // undo while moving lines just cancels the move
            self.line_redraw = None;
            self.lines_cancel();
            return false;
        }
        if self.text_editing.is_some() {
            // undo while typing drops the change
            self.text_cancel();
            return false;
        }
        if self.fill_editing.is_some() {
            // as undo while changing a fill
            self.fill_cancel();
            return false;
        }
        if self.shape_editing.is_some() {
            self.shape_cancel();
            return false;
        }
        if self.stroking.is_some() {
            return false;
        }
        if self.transform.is_some() {
            // undo during a transform just cancels it
            self.transform_cancel();
            return false;
        }
        let Some(e) = self.undo.pop() else {
            return false;
        };
        self.edits += 1;
        let inv = self.apply(e);
        self.note_edited(&inv);
        self.redo.push(inv);
        self.sel_mark = self.selection.clone();
        true
    }

    pub fn redo(&mut self) -> bool {
        self.dropped = None;
        self.adjust_cancel();
        if self.text_editing.is_some()
            || self.fill_editing.is_some()
            || self.shape_editing.is_some()
            || self.line_redraw.is_some()
            || self.line_pending.is_some()
        {
            return false;
        }
        if self.stroking.is_some() {
            return false;
        }
        let Some(e) = self.redo.pop() else {
            return false;
        };
        self.edits += 1;
        let inv = self.apply(e);
        self.note_edited(&inv);
        self.undo.push(inv);
        self.sel_mark = self.selection.clone();
        true
    }

    /// Makes a change of the selection since the last one noted an undo step (the app calls
    /// it once each action or stroke has finished: a drag is one step). Not while the quick
    /// mask is on (its strokes aren't steps; leaving it is). Returns whether it made one.
    pub fn note_selection(&mut self) -> bool {
        if self.quick_mask.is_some() || self.stroking.is_some() || self.selection == self.sel_mark {
            return false;
        }
        let n = (self.width * self.height) as usize;
        let before = std::mem::replace(&mut self.sel_mark, self.selection.clone());
        // (let go of: Reselect brings it back)
        if self.selection.is_none()
            && let Some(b) = &before
            && b.len() == n
        {
            self.last_selection = before.clone();
        }
        let packed = before
            .filter(|b| b.len() == n)
            .map(|b| PackedMask::pack(&b));
        if self.selection_fill_live() {
            // (a colour fill made with it is still the latest edit, following the colour:
            // the selection's step goes under it, and the fill stays live)
            let at = self.undo.len().saturating_sub(1);
            self.undo.insert(at, Edit::Selection(packed));
            self.redo.clear();
        } else {
            self.push_step(Edit::Selection(packed));
        }
        true
    }

    /// Reselect: the last selection let go of, back (an undo step). False if there's a
    /// selection now, or none to bring back.
    pub fn reselect(&mut self) -> bool {
        let n = (self.width * self.height) as usize;
        if self.selection.is_some() {
            return false;
        }
        let Some(last) = self.last_selection.clone().filter(|m| m.len() == n) else {
            return false;
        };
        self.selection = Some(last);
        self.note_selection()
    }

    /// Whether Reselect has a selection to bring back.
    pub fn can_reselect(&self) -> bool {
        self.selection.is_none() && self.last_selection.is_some()
    }

    /// Whether nothing visible is painted (hidden or fully transparent layers don't count).
    pub fn is_blank(&self) -> bool {
        !(0..self.layers.len()).any(|i| {
            let l = &self.layers[i];
            self.shown(i) && l.props.opacity * self.group_of(l).1 > 0.0 && !l.is_empty()
        })
    }

    /// Recomposite changed tiles into the RGBA buffer. Returns the area that
    /// changed, or `None` if nothing did.
    /// One tile of the picture, composited (None if it's off the canvas).
    fn composite_tile(&self, key: TileKey) -> Option<ComposedTile> {
        self.composite_tile_with(key, None)
    }

    /// One tile composited, with some layers showing other drawings (`over`: layer id →
    /// that drawing's tiles; none = an empty cel).
    fn composite_tile_with(
        &self,
        key: TileKey,
        over: Option<&HashMap<u32, Option<&TileMap>>>,
    ) -> Option<ComposedTile> {
        self.composite_tile_on(key, over, None, [1.0; 3], &self.view_hidden, false, None)
    }

    /// One tile composited over a paper of colour `paper` (white for the canvas).
    /// `restyled`: styled pixels for layers showing other drawings (layer id → them).
    /// `hidden`: layers left out (as if their eye were off).
    /// One layer as a tile's source (its eye and opacity as given: its groups' applied).
    #[allow(clippy::too_many_arguments)]
    fn layer_source<'a>(
        &'a self,
        l: &'a Layer,
        key: TileKey,
        over: Option<&HashMap<u32, Option<&'a TileMap>>>,
        restyled: Option<&'a HashMap<u32, TileMap>>,
        opacity: f32,
        visible: bool,
        clipping: bool,
    ) -> Option<TileSource<'a>> {
        let adjust = l.props.adjust.as_deref();
        // a styled layer shows its styled pixels (its mask is in them)
        let styled = if adjust.is_some() || !l.props.style.any() {
            None
        } else {
            restyled
                .and_then(|r| r.get(&l.id))
                .or(l.styled.as_ref().map(|st| &st.tiles))
        };
        let tile = if adjust.is_some() {
            None
        } else if let Some(st) = styled {
            st.get(&key)
        } else {
            match over.and_then(|o| o.get(&l.id)) {
                Some(tiles) => tiles.and_then(|t| t.get(&key)),
                None => l.colour().tiles.get(&key),
            }
        };
        (clipping || (visible && (tile.is_some() || adjust.is_some()))).then(|| TileSource {
            adjust,
            tile: tile.map(|t| &**t),
            opacity,
            blend: l.props.blend,
            visible,
            clip: l.props.clip,
            mask: if styled.is_some() {
                None
            } else {
                l.mask_surface().map(|m| m.tiles.get(&key).map(|t| &**t))
            },
        })
    }

    /// The sources of one tile at `scope` (0: the canvas; a group's id: inside it), bottom
    /// first. Pass-through groups' layers come one by one, their groups' eyes and opacities
    /// applied; a group with a blend mode of its own comes as one source, its layers put
    /// together already (in `made`).
    #[allow(clippy::too_many_arguments)]
    fn scope_sources<'a>(
        &'a self,
        scope: u32,
        key: TileKey,
        over: Option<&HashMap<u32, Option<&'a TileMap>>>,
        restyled: Option<&'a HashMap<u32, TileMap>>,
        hidden: &HashSet<u32>,
        made: &'a HashMap<u32, Box<TilePixels>>,
        clipping: bool,
    ) -> Vec<TileSource<'a>> {
        let mut out = Vec::new();
        let mut done: HashSet<u32> = HashSet::new();
        for l in &self.layers {
            // the groups between the layer and the scope, innermost first
            let chain = self.chain(l.group);
            let path: Vec<&Group> = if scope == 0 {
                chain
            } else {
                match chain.iter().position(|g| g.id == scope) {
                    Some(p) => chain[..p].to_vec(),
                    None => continue,
                }
            };
            // inside a group with its own blend (the outermost such below the scope): it
            // comes as one, where its first layer is
            if let Some(k) = path.iter().rposition(|g| g.blend.is_some()) {
                let x = path[k];
                if !done.insert(x.id) {
                    continue;
                }
                let outer = &path[k + 1..];
                let visible = x.visible && outer.iter().all(|g| g.visible);
                let opacity = x.opacity * outer.iter().map(|g| g.opacity).product::<f32>();
                let tile = made.get(&x.id).map(|t| &**t);
                if clipping || (visible && tile.is_some()) {
                    out.push(TileSource {
                        tile,
                        opacity,
                        blend: x.blend.unwrap_or_default(),
                        visible: visible && opacity > 0.0,
                        clip: false,
                        mask: None,
                        adjust: None,
                    });
                }
                continue;
            }
            let gv = path.iter().all(|g| g.visible);
            let go: f32 = path.iter().map(|g| g.opacity).product();
            let opacity = l.props.opacity * go;
            let visible = l.props.visible && gv && opacity > 0.0 && !hidden.contains(&l.id);
            if let Some(s) = self.layer_source(l, key, over, restyled, opacity, visible, clipping) {
                out.push(s);
            }
        }
        out
    }

    /// The groups with a blend of their own inside `scope` (0: every one), each put
    /// together in tile `key` onto transparency: the innermost first, so each finds the
    /// ones inside it made.
    fn make_isolated(
        &self,
        scope: u32,
        key: TileKey,
        over: Option<&HashMap<u32, Option<&TileMap>>>,
        restyled: Option<&HashMap<u32, TileMap>>,
        hidden: &HashSet<u32>,
    ) -> HashMap<u32, Box<TilePixels>> {
        let clipping = self.layers.iter().any(|l| l.props.clip);
        let mut inside: Vec<(usize, u32)> = self
            .groups
            .iter()
            .filter(|g| {
                g.blend.is_some() && g.id != scope && (scope == 0 || self.within(g.id, scope))
            })
            .map(|g| (self.chain(g.id).len(), g.id))
            .collect();
        inside.sort_by(|a, b| b.cmp(a));
        let mut made: HashMap<u32, Box<TilePixels>> = HashMap::new();
        for (_, gid) in inside {
            let tile = {
                let sources = self.scope_sources(gid, key, over, restyled, hidden, &made, clipping);
                composite_tile_alpha(&sources)
            };
            if let Some(t) = tile {
                made.insert(gid, t);
            }
        }
        made
    }

    /// Group `gid`'s layers (and the groups in it) put together in tile `key` onto
    /// transparency, as the canvas would show them (none: nothing there).
    fn scope_tile(
        &self,
        gid: u32,
        key: TileKey,
        over: Option<&HashMap<u32, Option<&TileMap>>>,
        restyled: Option<&HashMap<u32, TileMap>>,
        hidden: &HashSet<u32>,
    ) -> Option<Box<TilePixels>> {
        let clipping = self.layers.iter().any(|l| l.props.clip);
        let made = self.make_isolated(gid, key, over, restyled, hidden);
        let sources = self.scope_sources(gid, key, over, restyled, hidden, &made, clipping);
        composite_tile_alpha(&sources)
    }

    #[allow(clippy::too_many_arguments)]
    fn composite_tile_on(
        &self,
        (tx, ty): TileKey,
        over: Option<&HashMap<u32, Option<&TileMap>>>,
        restyled: Option<&HashMap<u32, TileMap>>,
        paper_rgb: [f32; 3],
        hidden: &HashSet<u32>,
        deep: bool,
        backdrop: Option<&[[f32; 3]]>,
    ) -> Option<ComposedTile> {
        let ts = TILE_SIZE as i32;
        let (w, h) = (self.width as i32, self.height as i32);
        let (px0, py0) = (tx * ts, ty * ts);
        // (a sketchbook has no edges: the whole tile, wherever it is)
        let (px1, py1, cx0, cy0) = if self.unbounded {
            (px0 + ts, py0 + ts, px0, py0)
        } else {
            ((px0 + ts).min(w), (py0 + ts).min(h), px0.max(0), py0.max(0))
        };
        if cx0 >= px1 || cy0 >= py1 {
            return None; // tile entirely off-canvas
        }
        // with clipping masks every layer matters (a hidden or empty base hides
        // what's clipped to it); otherwise only visible layers with paint here
        let clipping = self.layers.iter().any(|l| l.props.clip);
        // groups with a blend mode of their own: put together first, innermost first
        let made = if self.has_isolated_groups() {
            self.make_isolated(0, (tx, ty), over, restyled, hidden)
        } else {
            HashMap::new()
        };
        let sources: Vec<TileSource<'_>> =
            self.scope_sources(0, (tx, ty), over, restyled, hidden, &made, clipping);
        let paper = sources
            .iter()
            .all(|s| s.tile.is_none() && s.adjust.is_none());
        let mut px = Vec::with_capacity(((px1 - cx0) * (py1 - cy0)) as usize);
        let paper8 = paper_rgb.map(|v| (v * 255.0).round() as u8);
        // (bottom layers kept from the frame before: each pixel's own paper)
        let rw = (px1 - cx0) as usize;
        let back = |y: i32, x: i32| -> [f32; 3] {
            backdrop.map_or(paper_rgb, |b| {
                b[(y - cy0) as usize * rw + (x - cx0) as usize]
            })
        };
        if deep {
            let to16 = |c: [f32; 3]| c.map(|v| (v * 65535.0).round() as u16);
            let mut px16 = Vec::with_capacity(((px1 - cx0) * (py1 - cy0)) as usize);
            for y in cy0..py1 {
                let row = (y - py0) as usize;
                for x in cx0..px1 {
                    let under = back(y, x);
                    px16.push(if paper {
                        to16(under.map(|v| v.clamp(0.0, 1.0)))
                    } else {
                        to16(layers::composite_pixel_f(
                            &sources,
                            row,
                            (x - px0) as usize,
                            under,
                        ))
                    });
                }
            }
            return Some(ComposedTile {
                x0: cx0,
                y0: cy0,
                x1: px1,
                y1: py1,
                px,
                px16,
            });
        }
        // the usual case while drawing: one plain layer over the paper (what
        // `composite_pixel_on` does for it, without its per-pixel generality)
        let plain = match sources.as_slice() {
            [s] if s.adjust.is_none()
                && s.mask.is_none()
                && !s.clip
                && s.visible
                && s.blend == Blend::Normal =>
            {
                s.tile.map(|t| (t, s.opacity))
            }
            _ => None,
        };
        for y in cy0..py1 {
            let row = (y - py0) as usize;
            if backdrop.is_some() {
                for x in cx0..px1 {
                    let under = back(y, x);
                    px.push(if paper {
                        under.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
                    } else {
                        composite_pixel_on(&sources, row, (x - px0) as usize, under)
                    });
                }
                continue;
            }
            if let Some((t, op)) = plain {
                for x in cx0..px1 {
                    let p = t[row][(x - px0) as usize];
                    px.push(if p[3] == 0 {
                        paper8
                    } else {
                        let (c, a) = unpremul_srgb(p);
                        let a = a * op;
                        let mut o = [0u8; 3];
                        for i in 0..3 {
                            let v = paper_rgb[i] + (c[i] - paper_rgb[i]) * a;
                            o[i] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                        }
                        o
                    });
                }
                continue;
            }
            for x in cx0..px1 {
                px.push(if paper {
                    paper8
                } else {
                    composite_pixel_on(&sources, row, (x - px0) as usize, paper_rgb)
                });
            }
        }
        Some(ComposedTile {
            x0: cx0,
            y0: cy0,
            x1: px1,
            y1: py1,
            px,
            px16: Vec::new(),
        })
    }

    pub fn flush(&mut self) -> Option<Rect> {
        self.sync_copies();
        self.finish_styles();
        self.restyle();
        self.styled_changes.clear();
        self.dirty.extend(self.stale.drain());
        self.note_since_save();
        for l in &mut self.layers {
            self.dirty.extend(l.surface.gpu_kept.drain());
            self.dirty.extend(l.surface.dirty.drain());
            if let Some(m) = l.mask.as_mut() {
                self.dirty.extend(m.dirty.drain());
            }
        }
        if self.dirty.is_empty() {
            return None;
        }
        let w = self.width as i32;
        let dirty: Vec<TileKey> = self.dirty.drain().collect();
        if self.unbounded {
            self.changed_keys.extend(dirty.iter().copied());
            // (its own picture: only the tiles on its small canvas)
            let (tw, th) = (
                self.width.div_ceil(TILE_SIZE as u32) as i32,
                self.height.div_ceil(TILE_SIZE as u32) as i32,
            );
            let inside: Vec<TileKey> = dirty
                .iter()
                .copied()
                .filter(|k| (0..tw).contains(&k.0) && (0..th).contains(&k.1))
                .collect();
            let unbounded = std::mem::replace(&mut self.unbounded, false);
            let done: Vec<ComposedTile> = inside
                .iter()
                .filter_map(|&k| self.composite_tile(k))
                .collect();
            self.unbounded = unbounded;
            for t in done {
                let tw = (t.x1 - t.x0) as usize;
                for (row, y) in (t.y0..t.y1).enumerate() {
                    let dst = ((y * w + t.x0) * 4) as usize;
                    for (i, px) in t.px[row * tw..(row + 1) * tw].iter().enumerate() {
                        self.rgba[dst + i * 4..dst + i * 4 + 3].copy_from_slice(px);
                        self.rgba[dst + i * 4 + 3] = 255;
                    }
                }
            }
            return (!dirty.is_empty()).then_some(Rect {
                x: 0,
                y: 0,
                w: self.width,
                h: self.height,
            });
        }
        // each tile on its own (on every core natively), then copied into the picture
        #[cfg(not(target_arch = "wasm32"))]
        let done: Vec<ComposedTile> = {
            use rayon::prelude::*;
            dirty
                .par_iter()
                .filter_map(|&k| self.composite_tile(k))
                .collect()
        };
        #[cfg(target_arch = "wasm32")]
        let done: Vec<ComposedTile> = dirty
            .iter()
            .filter_map(|&k| self.composite_tile(k))
            .collect();
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for t in done {
            let tw = (t.x1 - t.x0) as usize;
            for (row, y) in (t.y0..t.y1).enumerate() {
                let dst = ((y * w + t.x0) * 4) as usize;
                for (i, px) in t.px[row * tw..(row + 1) * tw].iter().enumerate() {
                    self.rgba[dst + i * 4..dst + i * 4 + 3].copy_from_slice(px);
                    self.rgba[dst + i * 4 + 3] = 255;
                }
            }
            x0 = x0.min(t.x0);
            y0 = y0.min(t.y0);
            x1 = x1.max(t.x1);
            y1 = y1.max(t.y1);
        }
        (x0 < x1).then(|| Rect {
            x: x0 as u32,
            y: y0 as u32,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        })
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    // ---- for a compositor of the app's own (the GPU) ----------------------------------

    /// What changed since the last call (or `flush`), for a compositor of the app's own:
    /// per layer, the tiles whose colour or mask pixels changed; and tiles changed some
    /// other way (a layer's settings, the order, a transform writing straight into a
    /// layer's tiles), where any layer's pixels may have changed. This picture (`rgba`)
    /// is composited for all of them at the next `flush`.
    pub fn take_changes(&mut self) -> Changes {
        self.sync_copies();
        self.restyle();
        self.note_since_save();
        let mut ch = Changes::default();
        for l in self.layers.iter_mut() {
            let kept: Vec<TileKey> = l.surface.gpu_kept.drain().collect();
            self.stale.extend(kept.iter().copied());
            if !kept.is_empty() {
                ch.kept.push((l.id, kept));
            }
            let surface: Vec<TileKey> = l.surface.dirty.drain().collect();
            let mask: Vec<TileKey> = l
                .mask
                .as_mut()
                .map(|m| m.dirty.drain().collect())
                .unwrap_or_default();
            // (editing the mask, the surface holds the mask)
            let (colour, mask) = if l.editing_mask {
                (mask, surface)
            } else {
                (surface, mask)
            };
            self.stale.extend(colour.iter().chain(&mask).copied());
            if !colour.is_empty() {
                ch.colour.push((l.id, colour));
            }
            if !mask.is_empty() {
                ch.mask.push((l.id, mask));
            }
        }
        ch.other = self.dirty.drain().collect();
        self.stale.extend(ch.other.iter().copied());
        ch.styled = std::mem::take(&mut self.styled_changes);
        ch
    }

    /// The tiles marked changed now, noted for the next save: each layer's on the drawing it
    /// shows, and those changed some other way on every layer's.
    fn note_since_save(&mut self) {
        for l in &self.layers {
            self.since_save
                .extend(l.surface.dirty.iter().map(|k| (l.drawing, *k)));
            self.since_save
                .extend(l.surface.gpu_kept.iter().map(|k| (l.drawing, *k)));
            self.since_save
                .extend(self.dirty.iter().map(|k| (l.drawing, *k)));
        }
    }

    /// What may have changed since the last call, for a save that keeps what it made of each
    /// tile: tiles of drawings showing (drawing, tile), and drawings kept that changed in any
    /// way. Anything else is as the last call found it.
    pub fn take_since_save(&mut self) -> SinceSave {
        self.note_since_save();
        (
            std::mem::take(&mut self.since_save),
            std::mem::take(&mut self.cels.changed),
        )
    }

    /// Up to `most` of the tiles that may have changed since a save last asked, those in
    /// `skip` aside (a kept drawing changed in any way counts as each of its tiles): for
    /// work that settles them
    /// before the save comes ([`Painter::since_save_settled`]).
    pub fn since_save_some(
        &mut self,
        most: usize,
        skip: &HashSet<(u32, (i32, i32))>,
    ) -> Vec<(u32, (i32, i32))> {
        // (the marks taken so far: the layers' marks not taken yet come with the next
        // `take_changes`, and a save takes them all itself)
        for d in std::mem::take(&mut self.cels.changed) {
            let keys = self.drawing_tile_keys(d);
            self.since_save.extend(keys.into_iter().map(|k| (d, k)));
        }
        self.since_save
            .iter()
            .filter(|k| !skip.contains(*k))
            .take(most)
            .copied()
            .collect()
    }

    /// How many tiles may have changed since a save last asked (kept drawings changed
    /// counted as one each).
    pub fn since_save_count(&self) -> usize {
        self.since_save.len() + self.cels.changed.len()
    }

    /// These tiles are as the next save will find them out (settled by the app, from what
    /// they are now): not changed since, as far as it's concerned. Changed again later,
    /// they're marked again.
    pub fn since_save_settled(&mut self, done: &[(u32, (i32, i32))]) {
        for k in done {
            self.since_save.remove(k);
        }
    }

    /// Tiles of this picture (`rgba`) not composited yet since a compositor of the app's own
    /// took their changes ([`Painter::take_changes`]).
    pub fn stale_tiles(&self) -> usize {
        self.stale.len()
    }

    /// Composite up to `most` of those tiles into this picture (on every core natively): it
    /// catches up a little at a time, while nothing else happens.
    pub fn flush_some(&mut self, most: usize) {
        // (its styled layers are being styled elsewhere: their pixels come first)
        if self.styles_pending() {
            return;
        }
        let keys: Vec<TileKey> = self.stale.iter().copied().take(most).collect();
        for k in &keys {
            self.stale.remove(k);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let done: Vec<ComposedTile> = {
            use rayon::prelude::*;
            keys.par_iter()
                .filter_map(|&k| self.composite_tile(k))
                .collect()
        };
        #[cfg(target_arch = "wasm32")]
        let done: Vec<ComposedTile> = keys
            .iter()
            .filter_map(|&k| self.composite_tile(k))
            .collect();
        let w = self.width as i32;
        for t in done {
            let tw = (t.x1 - t.x0) as usize;
            for (row, y) in (t.y0..t.y1).enumerate() {
                let dst = ((y * w + t.x0) * 4) as usize;
                for (i, px) in t.px[row * tw..(row + 1) * tw].iter().enumerate() {
                    self.rgba[dst + i * 4..dst + i * 4 + 3].copy_from_slice(px);
                    self.rgba[dst + i * 4 + 3] = 255;
                }
            }
        }
    }

    /// Each layer as the compositor combines it, bottom first: its group's eye and
    /// opacity and the view's hidden layers applied, as `flush` does.
    pub fn composite_layers(&self) -> Vec<LayerComposite> {
        self.layers
            .iter()
            .map(|l| {
                let (gv, go) = self.group_of(l);
                let opacity = l.props.opacity * go;
                LayerComposite {
                    id: l.id,
                    drawing: l.drawing,
                    opacity,
                    blend: l.props.blend,
                    visible: l.props.visible
                        && gv
                        && opacity > 0.0
                        && !self.view_hidden.contains(&l.id),
                    clip: l.props.clip,
                    has_mask: l.mask.is_some(),
                    plain: l.props.adjust.is_none() && !l.props.style.any() && !l.editing_mask,
                }
            })
            .collect()
    }

    /// The layers in order with where each group with a blend of its own starts and ends,
    /// as the painter's own compositing puts them together (see [`Composite`]); None where
    /// that can't be said in order (a group's layers apart from each other) or they nest
    /// deeper than `most_depth`.
    pub fn composite_plan(&self, most_depth: usize) -> Option<Vec<Composite>> {
        let by_id: HashMap<u32, LayerComposite> = self
            .composite_layers()
            .into_iter()
            .map(|c| (c.id, c))
            .collect();
        let mut out = Vec::new();
        // the groups with a blend of their own open now, outermost first; those closed
        let mut open: Vec<u32> = Vec::new();
        let mut closed: HashSet<u32> = HashSet::new();
        let end = |out: &mut Vec<Composite>, open: &[u32], gid: u32| {
            // its opacity and eye: its own and those of the groups up to the one it's in
            let parent = open.iter().rev().nth(1).copied().unwrap_or(0);
            let chain = self.chain(gid);
            let upto: Vec<&Group> = match chain.iter().position(|g| g.id == parent) {
                Some(p) => chain[..p].to_vec(),
                None => chain,
            };
            let g = upto[0];
            let opacity: f32 = upto.iter().map(|g| g.opacity).product();
            let visible = upto.iter().all(|g| g.visible) && opacity > 0.0;
            out.push(Composite::GroupEnd {
                id: gid,
                blend: g.blend.unwrap_or_default(),
                opacity,
                visible,
            });
        };
        for l in &self.layers {
            let chain = self.chain(l.group);
            let iso: Vec<u32> = chain
                .iter()
                .rev()
                .filter(|g| g.blend.is_some())
                .map(|g| g.id)
                .collect();
            let common = open.iter().zip(&iso).take_while(|(a, b)| a == b).count();
            while open.len() > common {
                let Some(&gid) = open.last() else {
                    break;
                };
                end(&mut out, &open, gid);
                open.pop();
                closed.insert(gid);
            }
            for &gid in &iso[common..] {
                if closed.contains(&gid) || iso.len() > most_depth {
                    return None;
                }
                out.push(Composite::GroupStart(gid));
                open.push(gid);
            }
            // its opacity and eye in the group it's put together in
            let scope = open.last().copied().unwrap_or(0);
            let path: Vec<&Group> = match chain.iter().position(|g| g.id == scope) {
                Some(p) => chain[..p].to_vec(),
                None => chain,
            };
            let mut c = *by_id.get(&l.id)?;
            c.opacity = l.props.opacity * path.iter().map(|g| g.opacity).product::<f32>();
            c.visible = l.props.visible
                && path.iter().all(|g| g.visible)
                && c.opacity > 0.0
                && !self.view_hidden.contains(&l.id);
            out.push(Composite::Layer(c));
        }
        while let Some(&gid) = open.last() {
            end(&mut out, &open, gid);
            open.pop();
        }
        Some(out)
    }

    /// One of a layer's colour tiles as it composites (premultiplied linear fix15).
    pub fn layer_tile(&self, id: u32, key: (i32, i32)) -> Option<&TilePixels> {
        let l = &self.layers[self.index_of(id)?];
        l.colour().tiles.get(&key).map(|t| &**t)
    }

    /// A layer's colour tiles.
    pub fn layer_tiles(&self, id: u32) -> Vec<((i32, i32), &TilePixels)> {
        self.index_of(id).map_or_else(Vec::new, |i| {
            self.layers[i]
                .colour()
                .tiles
                .iter()
                .map(|(k, t)| (*k, &**t))
                .collect()
        })
    }

    /// One of a layer's mask tiles (None: no mask, or nothing painted there).
    pub fn mask_tile(&self, id: u32, key: (i32, i32)) -> Option<&TilePixels> {
        let l = &self.layers[self.index_of(id)?];
        l.mask_surface()?.tiles.get(&key).map(|t| &**t)
    }

    /// A layer's mask tiles.
    pub fn mask_tiles(&self, id: u32) -> Vec<((i32, i32), &TilePixels)> {
        self.index_of(id)
            .and_then(|i| self.layers[i].mask_surface())
            .map_or_else(Vec::new, |m| {
                m.tiles.iter().map(|(k, t)| (*k, &**t)).collect()
            })
    }

    /// One of a drawing's tiles, wherever it is here (showing or kept).
    pub fn drawing_tile(&self, drawing: u32, key: (i32, i32)) -> Option<&TilePixels> {
        self.drawing_tiles(drawing)?.get(&key).map(|t| &**t)
    }

    /// A drawing's tiles, wherever it is here (showing or kept).
    pub fn drawing_tiles_px(&self, drawing: u32) -> Vec<((i32, i32), &TilePixels)> {
        self.drawing_tiles(drawing)
            .map_or_else(Vec::new, |m| m.iter().map(|(k, t)| (*k, &**t)).collect())
    }

    /// The layer's kept styled pixels match it (nothing changed since `flush`).
    fn style_fresh(&self, l: &Layer) -> bool {
        l.styled
            .as_ref()
            .is_some_and(|st| st.style == l.props.style && !st.pending)
            && l.surface.dirty.is_empty()
            && l.mask.as_ref().is_none_or(|m| m.dirty.is_empty())
            && self.transform.is_none()
            && self.liquify.is_none()
    }

    /// A layer's pixels with its style (and mask) drawn in.
    fn styled_tiles(&self, l: &Layer, tiles: &TileMap) -> TileMap {
        let mask = l.mask_surface().map(|m| &m.tiles);
        if l.props.style.any() && l.props.adjust.is_none() {
            style::render_all(tiles, mask, &l.props.style, self.width, self.height)
        } else {
            bake(tiles, mask)
        }
    }

    /// A styled layer's pixels as it shows them (its style and mask drawn in), for a
    /// compositor of the app's own: brought up to date by [`Painter::take_changes`] (the
    /// tiles they changed in come as changed some other way). Empty for a layer without a
    /// style.
    pub fn layer_styled_tiles(&self, id: u32) -> Vec<((i32, i32), &TilePixels)> {
        self.index_of(id)
            .and_then(|i| self.layers[i].styled.as_ref())
            .filter(|st| !st.pending)
            .filter(|_| self.index_of(id).is_some_and(|i| self.style_kept(i)))
            .map_or_else(Vec::new, |st| {
                st.tiles.iter().map(|(k, t)| (*k, &**t)).collect()
            })
    }

    /// One of [`Painter::layer_styled_tiles`].
    pub fn layer_styled_tile(&self, id: u32, key: (i32, i32)) -> Option<&TilePixels> {
        let i = self.index_of(id)?;
        if !self.style_kept(i) {
            return None;
        }
        self.layers[i]
            .styled
            .as_ref()?
            .tiles
            .get(&key)
            .map(|t| &**t)
    }

    /// Whether a layer's kept styled pixels are for its style as it is.
    fn style_kept(&self, i: usize) -> bool {
        let l = &self.layers[i];
        l.props.style.any()
            && l.props.adjust.is_none()
            && l.styled
                .as_ref()
                .is_some_and(|st| st.style == l.props.style)
    }

    /// Don't style a layer whole here when it shows another drawing: an app compositing
    /// with styled pixels of its own (made ahead on other threads, [`Painter::style_job`])
    /// needs only what changes after, which is styled here as before (and said in
    /// [`Changes::styled`]). This picture (`rgba`) is behind for those layers until `flush`,
    /// which styles them whole first ([`Painter::flush_some`] waits for that). Off: styled
    /// here, at once.
    pub fn set_defer_restyle(&mut self, on: bool) {
        self.defer_restyle = on;
        if !on {
            self.finish_styles();
        }
    }

    /// Whether a layer's styled pixels are left to the app now
    /// ([`Painter::set_defer_restyle`]).
    pub fn style_pending(&self, id: u32) -> bool {
        self.index_of(id)
            .and_then(|i| self.layers[i].styled.as_ref())
            .is_some_and(|st| st.pending)
    }

    /// Whether any is.
    pub fn styles_pending(&self) -> bool {
        self.layers
            .iter()
            .any(|l| l.styled.as_ref().is_some_and(|st| st.pending))
    }

    /// Style here, now, whatever is left to the app.
    fn finish_styles(&mut self) {
        for i in 0..self.layers.len() {
            let l = &self.layers[i];
            if !l.styled.as_ref().is_some_and(|st| st.pending) {
                continue;
            }
            let fresh = self.styled_tiles(l, &l.colour().tiles);
            let keys: Vec<TileKey> = fresh.keys().copied().collect();
            let id = l.id;
            if let Some(st) = self.layers[i].styled.as_mut() {
                st.tiles = fresh;
                st.pending = false;
            }
            self.dirty.extend(keys.iter().copied());
            self.styled_changes.push((id, keys));
        }
    }

    /// What styling another drawing as layer `id` styles its own takes (its style, a copy
    /// of its mask): for styling drawings ahead, on another thread. None for a layer
    /// without a style.
    pub fn style_job(&self, id: u32) -> Option<StyleJob> {
        let l = &self.layers[self.index_of(id)?];
        if !l.props.style.any() || l.props.adjust.is_some() {
            return None;
        }
        Some(StyleJob {
            style: l.props.style,
            mask: l
                .mask_surface()
                .map(|m| std::sync::Arc::new(m.tiles.clone())),
            width: self.width,
            height: self.height,
        })
    }

    /// A layer as it shows, at full size (straight-alpha sRGB RGBA8): its mask and
    /// style baked in. With `drawing` (not 0), that drawing on the layer instead. For
    /// exporting to files that can't keep the style.
    pub fn layer_styled_rgba(&self, id: u32, drawing: u32) -> Vec<u8> {
        let Some(l) = self.layers.iter().find(|l| l.id == id) else {
            return Vec::new();
        };
        let empty = TileMap::new();
        let tiles = if drawing == 0 {
            &l.colour().tiles
        } else {
            self.drawing_tiles(drawing).unwrap_or(&empty)
        };
        self.tiles_rgba(&self.styled_tiles(l, tiles))
    }

    /// Onion skin: drawings as tinted lines over each other, on transparency, for showing
    /// over the canvas. `entries` are (drawing, colour 0xRRGGBB, opacity 0–255) triples,
    /// farthest first (each is laid over the ones before). Made `shrink` times smaller
    /// ([`Painter::frame_size`]); thin lines keep their strength when shrunk. Straight-alpha
    /// RGBA8. Drawings must be here; a missing one is skipped.
    pub fn onion_rgba(&self, entries: &[u32], shrink: u32) -> Vec<u8> {
        let k = shrink.max(1) as usize;
        let ts = TILE_SIZE;
        let (w, h) = (self.width as usize, self.height as usize);
        let (ow, oh) = (w.div_ceil(k), h.div_ceil(k));
        // straight-alpha colour and alpha, laid one over another
        let mut rgb = vec![[0f32; 3]; ow * oh];
        let mut alpha = vec![0f32; ow * oh];
        let mut cover = vec![0f32; ow * oh];
        let per = 1.0 / (k * k) as f32;
        for e in entries.as_chunks::<3>().0 {
            let [drawing, colour, opacity] = *e;
            let Some(tiles) = self.drawing_tiles(drawing) else {
                continue;
            };
            let tint = [
                ((colour >> 16) & 255) as f32 / 255.0,
                ((colour >> 8) & 255) as f32 / 255.0,
                (colour & 255) as f32 / 255.0,
            ];
            let op = (opacity.min(255)) as f32 / 255.0;
            cover.iter_mut().for_each(|c| *c = 0.0);
            let mut touched = Vec::new();
            for (&(tx, ty), px) in tiles {
                for (py, row) in px.iter().enumerate() {
                    let y = ty as i64 * ts as i64 + py as i64;
                    if y < 0 || y >= h as i64 {
                        continue;
                    }
                    for (pxi, p) in row.iter().enumerate() {
                        if p[3] == 0 {
                            continue;
                        }
                        let x = tx as i64 * ts as i64 + pxi as i64;
                        if x < 0 || x >= w as i64 {
                            continue;
                        }
                        let o = (y as usize / k) * ow + x as usize / k;
                        if cover[o] == 0.0 {
                            touched.push(o);
                        }
                        cover[o] += p[3] as f32 / 32768.0 * per;
                    }
                }
            }
            for o in touched {
                // shrunk lines get a boost (a 1 px line in a 4×4 square is still a line)
                let a = (cover[o] * k as f32).min(1.0) * op;
                let keep = alpha[o] * (1.0 - a);
                let out = a + keep;
                for c in 0..3 {
                    rgb[o][c] = (tint[c] * a + rgb[o][c] * keep) / out.max(1e-6);
                }
                alpha[o] = out;
            }
        }
        let mut img = vec![0u8; ow * oh * 4];
        for (i, px) in img.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if alpha[i] > 0.0 {
                for c in 0..3 {
                    px[c] = (rgb[i][c] * 255.0).round() as u8;
                }
                px[3] = (alpha[i] * 255.0).round() as u8;
            }
        }
        img
    }

    /// Size of a [`Painter::render_frame`] picture made `shrink` times smaller.
    pub fn frame_size(&self, shrink: u32) -> (u32, u32) {
        let k = shrink.max(1);
        (self.width.div_ceil(k), self.height.div_ceil(k))
    }

    /// The whole picture as it would look with other drawings showing (an animation
    /// frame), without changing anything: `pairs` is (layer id, drawing id) flattened
    /// (drawing 0 = an empty cel; layers not named show what they show). Made `shrink`
    /// times smaller (each pixel the average of its square), as RGBA8 over the paper.
    /// Drawings must be here (showing or kept); a missing one shows as empty.
    /// `hidden`: layers left out (as if their eye were off; the view's aren't used, so
    /// a frame is the same whatever the canvas shows).
    pub fn render_frame(&self, pairs: &[u32], shrink: u32, hidden: &[u32]) -> Vec<u8> {
        self.render_frame_on(pairs, shrink, [1.0; 3], hidden, &[])
    }

    /// [`Painter::render_frame`] with layers moved as `motions` say (layer, its keyframed
    /// motion on this frame), whatever motion they show now.
    pub fn render_frame_moved(
        &self,
        pairs: &[u32],
        shrink: u32,
        hidden: &[u32],
        motions: &[(u32, style::Motion)],
    ) -> Vec<u8> {
        self.render_frame_on(pairs, shrink, [1.0; 3], hidden, motions)
    }

    /// Keyframed motion for a layer as it shows now (None: as it is). Not an undo step,
    /// never saved: the apps set it from the layer's keys as each frame shows.
    pub fn set_layer_motion(&mut self, id: u32, m: Option<style::Motion>) -> bool {
        let Some(idx) = self.index_of(id) else {
            return false;
        };
        let m = m.filter(|m| !m.is_none());
        if self.layers[idx].props.style.motion == m {
            return false;
        }
        // (where it was shows again, and where it goes)
        self.mark_layer(idx);
        self.layers[idx].props.style.motion = m;
        self.unstyle(idx);
        self.mark_layer(idx);
        true
    }

    /// A frame as `render_frame` makes it, but on transparency (straight-alpha RGBA8):
    /// for exports with an alpha channel. It's composited over white and over black,
    /// and the difference gives each pixel's alpha (exact for normal layers; blend
    /// modes that need the paper show as they would over black).
    pub fn render_frame_alpha(&self, pairs: &[u32], shrink: u32, hidden: &[u32]) -> Vec<u8> {
        self.render_frame_alpha_moved(pairs, shrink, hidden, &[])
    }

    /// [`Painter::render_frame_alpha`] with layers moved as `motions` say.
    pub fn render_frame_alpha_moved(
        &self,
        pairs: &[u32],
        shrink: u32,
        hidden: &[u32],
        motions: &[(u32, style::Motion)],
    ) -> Vec<u8> {
        let white = self.render_frame_on(pairs, shrink, [1.0; 3], hidden, motions);
        let mut out = self.render_frame_on(pairs, shrink, [0.0; 3], hidden, motions);
        for (b, w) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(white.as_chunks::<4>().0)
        {
            // over white w = c·a + (1 − a), over black b = c·a: so a = 1 − (w − b)
            let diff = (0..3)
                .map(|i| w[i] as i32 - b[i] as i32)
                .sum::<i32>()
                .clamp(0, 765);
            let a = 255 - (diff + 1) / 3;
            if a <= 0 {
                *b = [0; 4];
                continue;
            }
            for v in &mut b[..3] {
                *v = ((*v as i32 * 255 + a / 2) / a).min(255) as u8;
            }
            b[3] = a as u8;
        }
        out
    }

    /// A frame at full size as 16-bit RGBA over white paper (little-endian bytes, 8 a
    /// pixel, opaque): for 16-bit exports. As [`Painter::render_frame_moved`] otherwise.
    pub fn render_frame16(
        &self,
        pairs: &[u32],
        hidden: &[u32],
        motions: &[(u32, style::Motion)],
    ) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = vec![0xffu8; w * h * 8];
        for t in self.composed_frame(pairs, [1.0; 3], hidden, motions, true, None) {
            let tw = (t.x1 - t.x0) as usize;
            for (row, y) in (t.y0..t.y1).enumerate() {
                let o = (y as usize * w + t.x0 as usize) * 8;
                for (i, px) in t.px16[row * tw..(row + 1) * tw].iter().enumerate() {
                    let d = &mut out[o + i * 8..o + i * 8 + 6];
                    for c in 0..3 {
                        d[c * 2..c * 2 + 2].copy_from_slice(&px[c].to_le_bytes());
                    }
                }
            }
        }
        out
    }

    fn render_frame_on(
        &self,
        pairs: &[u32],
        shrink: u32,
        paper: [f32; 3],
        hidden: &[u32],
        motions: &[(u32, style::Motion)],
    ) -> Vec<u8> {
        let k = shrink.max(1) as usize;
        let done = self.composed_frame(pairs, paper, hidden, motions, false, None);
        self.assemble_frame(done, k)
    }

    /// [`Painter::render_frame_moved`] for frame after frame (playback, exports): the bottom
    /// layers that look the same as on the frame before (the same drawing, settings and
    /// groups, not moved, styled or clipped into from above) are composited once and kept
    /// in `keep`, and each frame composites only the layers over them. The picture is the
    /// same as `render_frame_moved`'s to the byte. `keep` is the caller's: clear it
    /// ([`FrameKeep::clear`], [`FrameKeep::forget_drawing`]) when a drawing's pixels may
    /// have changed without its id changing.
    pub fn render_frame_kept(
        &self,
        keep: &mut FrameKeep,
        pairs: &[u32],
        shrink: u32,
        hidden: &[u32],
        motions: &[(u32, style::Motion)],
    ) -> Vec<u8> {
        let paper = [1.0f32; 3];
        let hid: HashSet<u32> = hidden.iter().copied().collect();
        let shows = |l: &Layer| {
            pairs
                .as_chunks::<2>()
                .0
                .iter()
                .find(|p| p[0] == l.id)
                .map_or(l.drawing, |p| p[1])
        };
        let looks: Vec<LayerLook> = self
            .layers
            .iter()
            .map(|l| LayerLook {
                id: l.id,
                drawing: shows(l),
                props: l.props.clone(),
                groups: self
                    .chain(l.group)
                    .iter()
                    .map(|g| (g.id, g.visible, g.opacity.to_bits()))
                    .collect(),
                hidden: hid.contains(&l.id),
                moved: motions.iter().any(|(id, m)| *id == l.id && !m.is_none()),
            })
            .collect();
        // (the size changed, or a group with its own blend: nothing kept)
        let size = (self.width, self.height);
        if keep.size != size {
            keep.clear();
            keep.size = size;
        }
        // how many frames in a row each layer has looked the same
        let still: Vec<u32> = looks
            .iter()
            .enumerate()
            .map(|(i, l)| match (keep.last.get(i), keep.still.get(i)) {
                (Some(was), Some(n)) if was == l => n + 1,
                _ => 0,
            })
            .collect();
        keep.still = still;
        let mut k = if self.unbounded || self.has_isolated_groups() {
            0
        } else {
            keep.still.iter().take_while(|n| **n >= STILL_MIN).count()
        };
        #[cfg(test)]
        let alike = k;
        // (only plain layers: not moved, styled or a mask being painted)
        k = (0..k)
            .take_while(|&i| {
                let l = &self.layers[i];
                !looks[i].moved
                    && !l.props.style.any()
                    && l.props.style.motion.is_none()
                    && !l.editing_mask
            })
            .count();
        // (a layer clipped to one in the backdrop needs it composited again)
        while k > 0 && self.layers.get(k).is_some_and(|l| l.props.clip) {
            k -= 1;
        }
        if k < KEEP_MIN {
            k = 0;
        }
        keep.last = looks.clone();
        if k == 0 {
            #[cfg(test)]
            keep.steps.push((alike, 0, false));
            keep.k = 0;
            keep.tiles.clear();
            return self.render_frame_on(pairs, shrink, paper, hidden, motions);
        }
        let rebuild = keep.k != k || keep.looks.as_slice() != &looks[..k];
        #[cfg(test)]
        keep.steps.push((alike, k, rebuild));
        #[cfg(test)]
        let _ = &looks;
        if rebuild {
            keep.tiles = self.backdrop(pairs, k, &hid, paper);
            keep.k = k;
            keep.looks = looks[..k].to_vec();
        } else {
            keep.reused += 1;
        }
        // the frame: the layers over the backdrop (the backdrop's are hidden here)
        let mut over_hidden: Vec<u32> = hidden.to_vec();
        over_hidden.extend(self.layers[..k].iter().map(|l| l.id));
        let done = self.composed_frame(
            pairs,
            paper,
            &over_hidden,
            motions,
            false,
            Some(&keep.tiles),
        );
        self.assemble_frame(done, shrink.max(1) as usize)
    }

    /// The bottom `k` layers composited over `paper`, each tile's pixels unclamped (see
    /// [`layers::composite_pixel_raw`]).
    fn backdrop(
        &self,
        pairs: &[u32],
        k: usize,
        hidden: &HashSet<u32>,
        paper: [f32; 3],
    ) -> HashMap<TileKey, Vec<[f32; 3]>> {
        let over: HashMap<u32, Option<&TileMap>> = pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[l, d]| (l, self.drawing_tiles(d)))
            .collect();
        let mut hid = hidden.clone();
        hid.extend(self.layers[k..].iter().map(|l| l.id));
        let none_restyled: HashMap<u32, TileMap> = HashMap::new();
        let made: HashMap<u32, Box<TilePixels>> = HashMap::new();
        let clipping = self.layers.iter().any(|l| l.props.clip);
        let ts = TILE_SIZE as i32;
        let (w, h) = (self.width as i32, self.height as i32);
        let keys: Vec<TileKey> = (0..(h + ts - 1) / ts)
            .flat_map(|ty| (0..(w + ts - 1) / ts).map(move |tx| (tx, ty)))
            .collect();
        let one = |&(tx, ty): &TileKey| -> (TileKey, Vec<[f32; 3]>) {
            let (px0, py0) = (tx * ts, ty * ts);
            let (px1, py1) = ((px0 + ts).min(w), (py0 + ts).min(h));
            let sources = self.scope_sources(
                0,
                (tx, ty),
                Some(&over),
                Some(&none_restyled),
                &hid,
                &made,
                clipping,
            );
            let mut px = Vec::with_capacity(((px1 - px0) * (py1 - py0)) as usize);
            for y in py0..py1 {
                for x in px0..px1 {
                    px.push(layers::composite_pixel_raw(
                        &sources,
                        (y - py0) as usize,
                        (x - px0) as usize,
                        paper,
                    ));
                }
            }
            ((tx, ty), px)
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            keys.par_iter().map(one).collect()
        }
        #[cfg(target_arch = "wasm32")]
        {
            keys.iter().map(one).collect()
        }
    }

    /// Every tile of a frame composited (see [`Painter::render_frame_on`]); with `deep`,
    /// at 16 bits a channel.
    fn composed_frame(
        &self,
        pairs: &[u32],
        paper: [f32; 3],
        hidden: &[u32],
        motions: &[(u32, style::Motion)],
        deep: bool,
        backdrop: Option<&HashMap<TileKey, Vec<[f32; 3]>>>,
    ) -> Vec<ComposedTile> {
        // each layer's style on this frame: its motion as given, none if not given (the
        // motion on show is the frame on show's, not this one's)
        let style_of = |l: &Layer| -> style::LayerStyle {
            let mut st = l.props.style;
            st.motion = motions
                .iter()
                .find(|(id, _)| *id == l.id)
                .map(|(_, m)| *m)
                .filter(|m| !m.is_none());
            st
        };
        let hidden: HashSet<u32> = hidden.iter().copied().collect();
        let over: HashMap<u32, Option<&TileMap>> = pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[l, d]| (l, self.drawing_tiles(d)))
            .collect();
        // styled layers showing another drawing (or not drawn yet) are styled for this frame
        let restyled: HashMap<u32, TileMap> = self
            .layers
            .iter()
            // (and a layer moved on show but still on this frame: drawn unmoved here)
            .filter(|l| {
                let st = style_of(l);
                (st.any() || st != l.props.style) && l.props.adjust.is_none()
            })
            .filter_map(|l| {
                let st = style_of(l);
                let shows = pairs
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .find(|p| p[0] == l.id)
                    .map(|p| p[1]);
                let tiles = match shows {
                    Some(d) if d == 0 || d != l.drawing => self.drawing_tiles(d),
                    _ if st == l.props.style && self.style_fresh(l) => return None,
                    _ => Some(&l.colour().tiles),
                };
                let mask = l.mask_surface().map(|m| &m.tiles);
                Some((
                    l.id,
                    tiles.map_or_else(TileMap::new, |t| {
                        if st.any() {
                            style::render_all(t, mask, &st, self.width, self.height)
                        } else {
                            bake(t, mask)
                        }
                    }),
                ))
            })
            .collect();
        let ts = TILE_SIZE;
        let (w, h) = (self.width as usize, self.height as usize);
        let keys: Vec<TileKey> = (0..h.div_ceil(ts))
            .flat_map(|ty| (0..w.div_ceil(ts)).map(move |tx| (tx as i32, ty as i32)))
            .collect();
        #[cfg(not(target_arch = "wasm32"))]
        let done: Vec<ComposedTile> = {
            use rayon::prelude::*;
            keys.par_iter()
                .filter_map(|&key| {
                    let b = backdrop.and_then(|b| b.get(&key)).map(Vec::as_slice);
                    self.composite_tile_on(
                        key,
                        Some(&over),
                        Some(&restyled),
                        paper,
                        &hidden,
                        deep,
                        b,
                    )
                })
                .collect()
        };
        #[cfg(target_arch = "wasm32")]
        let done: Vec<ComposedTile> = keys
            .iter()
            .filter_map(|&key| {
                let b = backdrop.and_then(|b| b.get(&key)).map(Vec::as_slice);
                self.composite_tile_on(key, Some(&over), Some(&restyled), paper, &hidden, deep, b)
            })
            .collect();
        done
    }

    fn assemble_frame(&self, done: Vec<ComposedTile>, k: usize) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let (ow, oh) = (w.div_ceil(k), h.div_ceil(k));
        if k == 1 {
            // full size: the tiles straight in (no sums: a 4K frame's would be 130 MB)
            let mut out = vec![255u8; w * h * 4];
            for t in done {
                let tw = (t.x1 - t.x0) as usize;
                for (row, y) in (t.y0..t.y1).enumerate() {
                    let o = (y as usize * w + t.x0 as usize) * 4;
                    let dst = &mut out[o..o + tw * 4];
                    for (d, px) in dst
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(&t.px[row * tw..(row + 1) * tw])
                    {
                        d[..3].copy_from_slice(px);
                    }
                }
            }
            return out;
        }
        let mut sum = vec![[0u32; 4]; ow * oh];
        for t in done {
            let tw = (t.x1 - t.x0) as usize;
            for (row, y) in (t.y0..t.y1).enumerate() {
                let o = (y as usize / k) * ow;
                for (i, px) in t.px[row * tw..(row + 1) * tw].iter().enumerate() {
                    let s = &mut sum[o + (t.x0 as usize + i) / k];
                    s[0] += px[0] as u32;
                    s[1] += px[1] as u32;
                    s[2] += px[2] as u32;
                    s[3] += 1;
                }
            }
        }
        let mut out = vec![255u8; ow * oh * 4];
        for (px, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(&sum) {
            for c in 0..3 {
                if let Some(v) = (s[c] + s[3] / 2).checked_div(s[3]) {
                    px[c] = v as u8;
                }
            }
        }
        out
    }

    /// A small preview of one layer on its own (straight-alpha sRGB RGBA8,
    /// transparent where the layer is empty), `tw`×`th`. Each preview pixel
    /// averages its area (thin pencil lines would vanish with point sampling),
    /// with coverage boosted so faint lines still show. Only painted tiles are
    /// visited, so cost follows the painted area.
    pub fn layer_thumbnail(&self, id: u32, tw: u32, th: u32) -> Vec<u8> {
        let n = (tw * th) as usize;
        let mut out = vec![0u8; n * 4];
        let Some(l) = self.layers.iter().find(|l| l.id == id) else {
            return out;
        };
        if tw == 0 || th == 0 {
            return out;
        }
        // sum of alpha, and of alpha-weighted colour, per preview pixel
        let mut sa = vec![0f32; n];
        let mut sc = vec![[0f32; 3]; n];
        let ts = TILE_SIZE as u32;
        let step = ((self.width / tw).max(1) / 4).max(1);
        for (&(kx, ky), tile) in &l.colour().tiles {
            if kx < 0 || ky < 0 {
                continue;
            }
            let (x0, y0) = (kx as u32 * ts, ky as u32 * ts);
            for py in (0..ts).step_by(step as usize) {
                let y = y0 + py;
                if y >= self.height {
                    break;
                }
                let row = ((y * th) / self.height) as usize * tw as usize;
                for px in (0..ts).step_by(step as usize) {
                    let x = x0 + px;
                    if x >= self.width {
                        break;
                    }
                    let (c, a) = unpremul_srgb(tile[py as usize][px as usize]);
                    if a <= 0.0 {
                        continue;
                    }
                    let i = row + ((x * tw) / self.width) as usize;
                    sa[i] += a;
                    for k in 0..3 {
                        sc[i][k] += c[k] * a;
                    }
                }
            }
        }
        // samples per preview pixel
        let per = ((self.width as f32 / tw as f32) / step as f32).max(1.0)
            * ((self.height as f32 / th as f32) / step as f32).max(1.0);
        for i in 0..n {
            if sa[i] <= 0.0 {
                continue;
            }
            let o = i * 4;
            for k in 0..3 {
                out[o + k] = ((sc[i][k] / sa[i]) * 255.0).round() as u8;
            }
            out[o + 3] = ((sa[i] / per * 6.0).min(1.0) * 255.0).round() as u8;
        }
        out
    }

    /// A layer's own pixels at full size (straight-alpha sRGB RGBA8, no mask
    /// applied); empty if there's no such layer. For exporting with layers.
    pub fn layer_rgba(&self, id: u32) -> Vec<u8> {
        let Some(l) = self.layers.iter().find(|l| l.id == id) else {
            return Vec::new();
        };
        self.tiles_rgba(&l.colour().tiles)
    }

    /// A layer's coverage (0–255 a pixel) in the box `x0..x1` × `y0..y1` (canvas pixels,
    /// row by row), as it was before the stroke in progress: the tiles the stroke has
    /// touched are read from its undo copy. Outside the canvas reads 0. For Snap to ink:
    /// a few hundred pixels, never the whole layer.
    pub fn alpha_before_stroke(&self, id: u32, x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<u8> {
        let (w, h) = ((x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
        let mut out = vec![0u8; w * h];
        let Some(l) = self.layers.iter().find(|l| l.id == id) else {
            return out;
        };
        let s = l.colour();
        let ts = TILE_SIZE as i32;
        let one = hokusai::fix15::FIX15_ONE as f32;
        let (cx0, cy0) = (x0.max(0), y0.max(0));
        let (cx1, cy1) = (x1.min(self.width as i32), y1.min(self.height as i32));
        if cx0 >= cx1 || cy0 >= cy1 {
            return out;
        }
        // (a tile at a time: one lookup each, not one a pixel, as the box can be large
        // zoomed far out)
        for ty in cy0.div_euclid(ts)..=(cy1 - 1).div_euclid(ts) {
            for tx in cx0.div_euclid(ts)..=(cx1 - 1).div_euclid(ts) {
                let key = (tx, ty);
                let tile = match s.recording.as_ref().and_then(|r| r.get(&key)) {
                    Some(before) => before.as_deref(),
                    None => s.tiles.get(&key).map(|t| &**t),
                };
                let Some(t) = tile else { continue };
                for y in cy0.max(ty * ts)..cy1.min((ty + 1) * ts) {
                    let row = &t[(y - ty * ts) as usize];
                    for x in cx0.max(tx * ts)..cx1.min((tx + 1) * ts) {
                        let a = row[(x - tx * ts) as usize][3] as f32;
                        out[(y - y0) as usize * w + (x - x0) as usize] =
                            ((a / one).min(1.0) * 255.0).round() as u8;
                    }
                }
            }
        }
        out
    }

    /// Tiles at full canvas size (straight-alpha sRGB RGBA8).
    /// A layer's own pixels in the box `x0..x1` × `y0..y1` (canvas pixels, row by row,
    /// straight-alpha sRGB RGBA8 as [`Painter::layer_rgba`]); outside the canvas reads 0.
    /// Only the tiles under the box are read: a part of a big canvas, never all of it.
    pub fn layer_rgba_box(&self, id: u32, x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<u8> {
        self.layer_rgba_box_over(id, x0, y0, x1, y1, &HashMap::new())
    }

    /// [`Painter::layer_rgba_box`] with some of its tiles as `over` has them (the GPU's,
    /// read back while it paints a stroke the painter hasn't).
    pub fn layer_rgba_box_over(
        &self,
        id: u32,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        over: &HashMap<(i32, i32), &TilePixels>,
    ) -> Vec<u8> {
        let tiles = self
            .layers
            .iter()
            .find(|l| l.id == id)
            .map(|l| &l.colour().tiles);
        self.rgba_box_of(tiles, x0, y0, x1, y1, over)
    }

    /// [`Painter::layer_rgba_box_over`] of what strokes paint (as [`Painter::painted_tile`]):
    /// the layer's mask while it's being edited, else its colour (a mask's greys as RGBA).
    pub fn painted_rgba_box_over(
        &self,
        id: u32,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        over: &HashMap<(i32, i32), &TilePixels>,
    ) -> Vec<u8> {
        let tiles = self
            .layers
            .iter()
            .find(|l| l.id == id)
            .map(|l| &l.surface.tiles);
        self.rgba_box_of(tiles, x0, y0, x1, y1, over)
    }

    /// [`Painter::painted_rgba_box_over`] with nothing over.
    pub fn painted_rgba_box(&self, id: u32, x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<u8> {
        self.painted_rgba_box_over(id, x0, y0, x1, y1, &HashMap::new())
    }

    /// The tiles the stroke under way has changed so far, on what it paints (the painter's
    /// own: none while it's the GPU's, see [`Painter::gpu_stroke_keys`]).
    pub fn stroke_keys(&self) -> Vec<(i32, i32)> {
        let Some(id) = self.stroking else {
            return Vec::new();
        };
        self.layers
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| l.surface.recording.as_ref())
            .map(|r| r.keys().copied().collect())
            .unwrap_or_default()
    }

    /// `tiles`' pixels in the box (see [`Painter::layer_rgba_box_over`]); a sketchbook's
    /// painter has no edges, so only the box bounds what's read there.
    fn rgba_box_of(
        &self,
        tiles: Option<&TileMap>,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        over: &HashMap<(i32, i32), &TilePixels>,
    ) -> Vec<u8> {
        let (bw, bh) = ((x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
        let mut out = vec![0u8; bw * bh * 4];
        let Some(tiles) = tiles else {
            return out;
        };
        let ts = TILE_SIZE as i32;
        let (cx0, cy0, cx1, cy1) = if self.unbounded {
            (x0, y0, x1, y1)
        } else {
            (
                x0.max(0),
                y0.max(0),
                x1.min(self.width as i32),
                y1.min(self.height as i32),
            )
        };
        if cx0 >= cx1 || cy0 >= cy1 {
            return out;
        }
        for ty in cy0.div_euclid(ts)..=(cy1 - 1).div_euclid(ts) {
            for tx in cx0.div_euclid(ts)..=(cx1 - 1).div_euclid(ts) {
                let Some(tile) = over
                    .get(&(tx, ty))
                    .copied()
                    .or_else(|| tiles.get(&(tx, ty)).map(|t| &**t))
                else {
                    continue;
                };
                let (ya, yb) = ((ty * ts).max(cy0), ((ty + 1) * ts).min(cy1));
                let (xa, xb) = ((tx * ts).max(cx0), ((tx + 1) * ts).min(cx1));
                for y in ya..yb {
                    let row = &tile[(y - ty * ts) as usize];
                    for x in xa..xb {
                        let p = row[(x - tx * ts) as usize];
                        if p[3] == 0 {
                            continue;
                        }
                        let (c, a) = unpremul_srgb(p);
                        let i = (((y - y0) as usize) * bw + (x - x0) as usize) * 4;
                        out[i] = (c[0] * 255.0).round() as u8;
                        out[i + 1] = (c[1] * 255.0).round() as u8;
                        out[i + 2] = (c[2] * 255.0).round() as u8;
                        out[i + 3] = (a * 255.0).round() as u8;
                    }
                }
            }
        }
        out
    }

    fn tiles_rgba(&self, tiles: &TileMap) -> Vec<u8> {
        let (w, h) = (self.width as i64, self.height as i64);
        let ts = TILE_SIZE as i64;
        let mut out = vec![0u8; (w * h * 4) as usize];
        for (&(tx, ty), tile) in tiles {
            for (py, row) in tile.iter().enumerate() {
                let y = ty as i64 * ts + py as i64;
                if y < 0 || y >= h {
                    continue;
                }
                for (px, p) in row.iter().enumerate() {
                    let x = tx as i64 * ts + px as i64;
                    if x < 0 || x >= w || p[3] == 0 {
                        continue;
                    }
                    let (c, a) = unpremul_srgb(*p);
                    let i = ((y * w + x) * 4) as usize;
                    out[i] = (c[0] * 255.0).round() as u8;
                    out[i + 1] = (c[1] * 255.0).round() as u8;
                    out[i + 2] = (c[2] * 255.0).round() as u8;
                    out[i + 3] = (a * 255.0).round() as u8;
                }
            }
        }
        out
    }

    /// A small greyscale preview of a layer's mask (RGBA, `tw`×`th`; empty if it has none).
    pub fn mask_thumbnail(&self, id: u32, tw: u32, th: u32) -> Vec<u8> {
        let Some(m) = self
            .layers
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| l.mask_surface())
        else {
            return Vec::new();
        };
        let ts = TILE_SIZE as u32;
        let mut out = Vec::with_capacity((tw * th * 4) as usize);
        for j in 0..th {
            for i in 0..tw {
                let x = (i * self.width + self.width / (2 * tw.max(1))) / tw.max(1);
                let y = (j * self.height + self.height / (2 * th.max(1))) / th.max(1);
                let key = ((x / ts) as i32, (y / ts) as i32);
                let v = m
                    .tiles
                    .get(&key)
                    .map_or(1.0, |t| mask_value(t[(y % ts) as usize][(x % ts) as usize]));
                let g = (v * 255.0).round() as u8;
                out.extend_from_slice(&[g, g, g, 255]);
            }
        }
        out
    }

    /// The layer list as JSON, bottom → top (for the web app's layers panel).
    pub fn layers_json(&self) -> String {
        let items: Vec<String> = self
            .layers
            .iter()
            .map(|l| {
                let p = &l.props;
                format!(
                    r#"{{"id":{},"name":{},"visible":{},"opacity":{},"blend":"{}","locked":{},"alphaLock":{},"clip":{},"mask":{},"editingMask":{},"group":{},"imported":{},"empty":{},"drawing":{},"adjust":{},"style":{},"text":{},"lines":{}}}"#,
                    l.id,
                    json_str(&p.name),
                    p.visible,
                    (p.opacity * 1000.0).round() / 1000.0,
                    p.blend.as_str(),
                    p.locked,
                    p.alpha_lock,
                    p.clip,
                    l.mask.is_some(),
                    l.editing_mask,
                    l.group,
                    p.imported,
                    l.is_empty(),
                    l.drawing,
                    if p.adjust.is_some() {
                        json_str(&p.adjust_spec)
                    } else {
                        "null".into()
                    },
                    if p.style == style::LayerStyle::default() {
                        "null".into()
                    } else {
                        p.style.json()
                    },
                    if p.text.is_empty() {
                        "null".into()
                    } else {
                        json_str(&p.text)
                    },
                    p.lines
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    }
}

/// Swap tiles in a kept drawing, returning what was replaced (as [`UndoSurface::swap_in`]).
fn swap_tiles(tiles: &mut TileMap, snap: Snapshot) -> Snapshot {
    snap.into_iter()
        .map(|(key, tile)| {
            let old = match tile {
                Some(t) => tiles.insert(key, t),
                None => tiles.remove(&key),
            };
            (key, old)
        })
        .collect()
}

/// The drawing an undo step changes (the first one, for a batch; 0 for none).
/// A selection mask kept small for the history: runs of the same value.
#[derive(Debug, Clone, PartialEq)]
pub struct PackedMask(Vec<(u8, u32)>);

impl PackedMask {
    pub fn pack(m: &[u8]) -> PackedMask {
        let mut runs: Vec<(u8, u32)> = Vec::new();
        for &v in m {
            match runs.last_mut() {
                Some((x, n)) if *x == v && *n < u32::MAX => *n += 1,
                _ => runs.push((v, 1)),
            }
        }
        PackedMask(runs)
    }
    /// The mask, if it's `n` long (a canvas of another size: none).
    pub fn unpack(&self, n: usize) -> Option<Vec<u8>> {
        let total: usize = self.0.iter().map(|r| r.1 as usize).sum();
        if total != n {
            return None;
        }
        let mut m = Vec::with_capacity(n);
        for &(v, k) in &self.0 {
            m.extend(std::iter::repeat_n(v, k as usize));
        }
        m.iter().any(|&v| v > 0).then_some(m)
    }
}

/// Where a batch of edits began ([`Painter::begin_batch`]).
#[derive(Debug, Clone, Copy)]
pub struct BatchMark {
    len: usize,
    limit: usize,
}

/// Sources put together onto transparency (premultiplied), a whole tile; none when
/// nothing shows.
fn composite_tile_alpha(sources: &[TileSource<'_>]) -> Option<Box<TilePixels>> {
    if sources.iter().all(|s| s.tile.is_none()) {
        return None;
    }
    let mut out = empty_tile();
    let mut any = false;
    for (r, row) in out.iter_mut().enumerate() {
        for (c, p) in row.iter_mut().enumerate() {
            *p = layers::composite_pixel_alpha(sources, r, c);
            any |= p[3] > 0;
        }
    }
    any.then_some(out)
}

fn edit_notes(e: &Edit) -> Vec<u32> {
    match e {
        Edit::Note(id) => vec![*id],
        Edit::Batch(list) => list.iter().flat_map(edit_notes).collect(),
        _ => Vec::new(),
    }
}

/// What kind of change an undo step is (the most telling part of a batch).
fn edit_kind(e: &Edit) -> &'static str {
    match e {
        Edit::Tiles { mask: true, .. } | Edit::SetMask { .. } => "Mask",
        Edit::Tiles { .. } => "Paint",
        Edit::Groups(_) | Edit::Member { .. } => "Group",
        Edit::Insert { .. } => "New layer",
        Edit::Remove { .. } => "Delete layer",
        Edit::Move { .. } => "Move layer",
        Edit::Props { .. } => "Layer settings",
        Edit::Canvas {
            colours: Some(_), ..
        } => "Colours",
        Edit::Canvas { .. } => "Canvas size",
        Edit::Base { .. } => "Editable strokes",
        Edit::Note(_) => "Timeline",
        Edit::Selection(_) => "Selection",
        Edit::Batch(list) => {
            const ORDER: [&str; 11] = [
                "Canvas size",
                "Delete layer",
                "New layer",
                "Move layer",
                "Group",
                "Mask",
                "Paint",
                "Layer settings",
                "Editable strokes",
                "Timeline",
                "Selection",
            ];
            let kinds: Vec<&'static str> = list.iter().map(edit_kind).collect();
            ORDER
                .iter()
                .find(|k| kinds.contains(k))
                .copied()
                .unwrap_or("Change")
        }
    }
}

fn edit_note(e: &Edit) -> u32 {
    match e {
        Edit::Note(id) => *id,
        Edit::Batch(list) => list.iter().map(edit_note).find(|&d| d != 0).unwrap_or(0),
        _ => 0,
    }
}

fn edit_drawing(e: &Edit) -> u32 {
    match e {
        Edit::Tiles {
            drawing,
            mask: false,
            ..
        } => *drawing,
        Edit::Batch(list) => list.iter().map(edit_drawing).find(|&d| d != 0).unwrap_or(0),
        _ => 0,
    }
}

/// `t` moved by (dx, dy) pixels, keeping only what's on a `w`×`h` canvas.
fn shift_tiles(t: &TileMap, dx: i32, dy: i32, w: u32, h: u32) -> TileMap {
    let ts = TILE_SIZE as i64;
    let mut out = TileMap::new();
    for (&(tx, ty), tile) in t {
        for (py, row) in tile.iter().enumerate() {
            for (px, p) in row.iter().enumerate() {
                if p[3] == 0 {
                    continue;
                }
                let x = tx as i64 * ts + px as i64 + dx as i64;
                let y = ty as i64 * ts + py as i64 + dy as i64;
                if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                    continue;
                }
                let o = out
                    .entry(((x / ts) as i32, (y / ts) as i32))
                    .or_insert_with(empty_tile);
                o[(y % ts) as usize][(x % ts) as usize] = *p;
            }
        }
    }
    out
}

/// `t` (on an `ow`×`oh` canvas) resized to fill `w`×`h`: each new pixel
/// averages a few samples over its footprint (premultiplied, so edges stay clean).
/// Each new tile reads the old pixels it needs into a flat window first (a canvas
/// size change scales every frame of an animation: looking up tiles per sample was
/// most of the time).
/// Every pixel's colour through `m` (on linear light, as tiles hold it: premultiplied, so
/// the matrix works on them as they are), kept between none and its alpha.
fn convert_tiles(t: &TileMap, m: &[[f32; 3]; 3]) -> TileMap {
    t.iter()
        .map(|(k, px)| {
            let mut o = px.clone();
            for p in o.iter_mut().flatten() {
                let a = p[3] as f32;
                if a == 0.0 {
                    continue;
                }
                let c = [p[0] as f32, p[1] as f32, p[2] as f32];
                for (i, row) in m.iter().enumerate() {
                    let v = row[0] * c[0] + row[1] * c[1] + row[2] * c[2];
                    p[i] = v.round().clamp(0.0, a) as u16;
                }
            }
            (*k, o)
        })
        .collect()
}

fn scale_tiles(t: &TileMap, ow: u32, oh: u32, w: u32, h: u32) -> TileMap {
    let ts = TILE_SIZE as i64;
    let (sx, sy) = (ow as f32 / w as f32, oh as f32 / h as f32);
    let (nx, ny) = (
        (sx.ceil() as usize).clamp(1, 4),
        (sy.ceil() as usize).clamp(1, 4),
    );
    let mut out = TileMap::new();
    let mut win: Vec<[u16; 4]> = Vec::new();
    for (kx, ky) in scaled_keys(t, sx, sy, w, h) {
        // the old pixels this tile's samples read (a pixel of slack all round)
        let (wx0, wy0) = (
            ((kx as i64 * ts) as f32 * sx).floor() as i64 - 2,
            ((ky as i64 * ts) as f32 * sy).floor() as i64 - 2,
        );
        let (wx1, wy1) = (
            (((kx as i64 + 1) * ts) as f32 * sx).ceil() as i64 + 2,
            (((ky as i64 + 1) * ts) as f32 * sy).ceil() as i64 + 2,
        );
        let (ww, wh) = ((wx1 - wx0) as usize, (wy1 - wy0) as usize);
        win.clear();
        win.resize(ww * wh, [0; 4]);
        let mut any_src = false;
        for ty in wy0.div_euclid(ts)..=(wy1 - 1).div_euclid(ts) {
            for tx in wx0.div_euclid(ts)..=(wx1 - 1).div_euclid(ts) {
                let Some(tile) = t.get(&(tx as i32, ty as i32)) else {
                    continue;
                };
                any_src = true;
                let (x0, y0) = (tx * ts, ty * ts);
                for (py, row) in tile.iter().enumerate() {
                    let y = y0 + py as i64;
                    if y < wy0 || y >= wy1 || y >= oh as i64 {
                        continue;
                    }
                    let base = (y - wy0) as usize * ww;
                    for (px, v) in row.iter().enumerate() {
                        let x = x0 + px as i64;
                        if x >= wx0 && x < wx1 && x < ow as i64 {
                            win[base + (x - wx0) as usize] = *v;
                        }
                    }
                }
            }
        }
        if !any_src {
            continue;
        }
        // where each sample falls, per column and per row (the same for the whole tile):
        // the window's pixel left of / above it, and how far towards the next
        let taps = |k: i64, n: usize, scale: f32, w0: i64| -> Vec<(usize, f32)> {
            (0..TILE_SIZE as i64)
                .flat_map(|p| {
                    (0..n).map(move |i| {
                        let f = (((k * ts + p) as f32 + (i as f32 + 0.5) / n as f32) * scale) - 0.5;
                        let f0 = f.floor();
                        ((f0 as i64 - w0) as usize, f - f0)
                    })
                })
                .collect()
        };
        let (cols, rows) = (taps(kx as i64, nx, sx, wx0), taps(ky as i64, ny, sy, wy0));
        let px_at = |i: usize| -> [f32; 4] { win.get(i).map_or([0.0; 4], |v| v.map(|c| c as f32)) };
        let mut tile = empty_tile();
        let mut any = false;
        let n = (nx * ny) as f32;
        for (py, row) in tile.iter_mut().enumerate() {
            if ky as i64 * ts + py as i64 >= h as i64 {
                break;
            }
            for (px, p) in row.iter_mut().enumerate() {
                if kx as i64 * ts + px as i64 >= w as i64 {
                    break;
                }
                let mut acc = [0.0f32; 4];
                for &(y0, ay) in &rows[py * ny..(py + 1) * ny] {
                    for &(x0, ax) in &cols[px * nx..(px + 1) * nx] {
                        // bilinear between the four pixels around the sample
                        let i = y0 * ww + x0;
                        let at = |i: usize| win.get(i).copied().unwrap_or_default();
                        if at(i) == [0; 4]
                            && at(i + 1) == [0; 4]
                            && at(i + ww) == [0; 4]
                            && at(i + ww + 1) == [0; 4]
                        {
                            continue;
                        }
                        let (a, b, c, d) =
                            (px_at(i), px_at(i + 1), px_at(i + ww), px_at(i + ww + 1));
                        for k in 0..4 {
                            acc[k] += (a[k] * (1.0 - ax) + b[k] * ax) * (1.0 - ay)
                                + (c[k] * (1.0 - ax) + d[k] * ax) * ay;
                        }
                    }
                }
                *p = acc.map(|v| (v / n).round().clamp(0.0, 32768.0) as u16);
                any |= p[3] > 0;
            }
        }
        if any {
            out.insert((kx, ky), tile);
        }
    }
    out
}

/// The new tiles that can have paint when `t` is scaled by 1/`sx`, 1/`sy` onto `w`×`h`:
/// each old tile's area, scaled.
fn scaled_keys(t: &TileMap, sx: f32, sy: f32, w: u32, h: u32) -> HashSet<TileKey> {
    let ts = TILE_SIZE as i64;
    let mut keys = HashSet::new();
    for &(tx, ty) in t.keys() {
        let (x0, y0) = ((tx as i64 * ts) as f32 / sx, (ty as i64 * ts) as f32 / sy);
        let (x1, y1) = (
            ((tx as i64 + 1) * ts) as f32 / sx,
            ((ty as i64 + 1) * ts) as f32 / sy,
        );
        let k0 = (
            ((x0 - 2.0).max(0.0) as i64) / ts,
            ((y0 - 2.0).max(0.0) as i64) / ts,
        );
        let k1 = (
            ((x1 + 2.0).min(w as f32 - 1.0) as i64) / ts,
            ((y1 + 2.0).min(h as f32 - 1.0) as i64) / ts,
        );
        for ky in k0.1..=k1.1 {
            for kx in k0.0..=k1.0 {
                keys.insert((kx as i32, ky as i32));
            }
        }
    }
    keys
}

/// Pixels connected to (x, y) whose colour is within `tol` (per channel, 0–255)
/// of the seed pixel (scanline flood fill).
/// A projective map that only moves (its linear part the identity, no perspective) with
/// its move rounded to whole pixels; any other map as it is.
fn whole_pixel_move(hm: [f32; 9]) -> [f32; 9] {
    let near = |v: f32, to: f32| (v - to).abs() < 1e-4;
    let [a, b, e, c, d, f, g, h, i] = hm;
    if near(a, 1.0)
        && near(b, 0.0)
        && near(c, 0.0)
        && near(d, 1.0)
        && near(g, 0.0)
        && near(h, 0.0)
        && near(i, 1.0)
    {
        [1.0, 0.0, e.round(), 0.0, 1.0, f.round(), 0.0, 0.0, 1.0]
    } else {
        hm
    }
}

/// How far a fill under the lines reaches into their soft edges ([`soak_edges`]), px.
const SOAK_REACH: usize = 8;
/// A line pixel this far from the fill's seed colour (a channel, 0–255) is its solid core:
/// the fill stops there.
const SOAK_SOLID: i32 = 240;

/// The fill `mask` carried on under the lines' soft edges: into pixels that aren't the
/// filled area's colour (they're a line's) but aren't a line's solid core either, up to
/// `reach` px, never into another area's open pixels (so it can't go past a line).
fn soak_edges(
    mask: &mut [bool],
    src: &[[u8; 4]],
    w: usize,
    h: usize,
    seed: [u8; 4],
    tol: i32,
    reach: usize,
) {
    let far = |p: [u8; 4]| {
        (0..4)
            .map(|k| (p[k] as i32 - seed[k] as i32).abs())
            .max()
            .unwrap_or(0)
    };
    let soft = |i: usize| {
        let d = far(src[i]);
        d > tol && d < SOAK_SOLID
    };
    let mut front: Vec<usize> = (0..w * h).filter(|&i| mask[i]).collect();
    for _ in 0..reach {
        let mut next = Vec::new();
        for &i in &front {
            let (x, y) = (i % w, i / w);
            let mut go = |j: usize| {
                if !mask[j] && soft(j) {
                    mask[j] = true;
                    next.push(j);
                }
            };
            if x > 0 {
                go(i - 1);
            }
            if x + 1 < w {
                go(i + 1);
            }
            if y > 0 {
                go(i - w);
            }
            if y + 1 < h {
                go(i + w);
            }
        }
        if next.is_empty() {
            break;
        }
        front = next;
    }
}

fn flood(src: &[[u8; 4]], w: usize, h: usize, x: usize, y: usize, tol: i32) -> Vec<bool> {
    let seed = src[y * w + x];
    let near = |p: [u8; 4]| (0..4).all(|k| (p[k] as i32 - seed[k] as i32).abs() <= tol);
    let mut mask = vec![false; w * h];
    let mut stack = vec![(x, y)];
    while let Some((sx, sy)) = stack.pop() {
        let row = sy * w;
        if mask[row + sx] || !near(src[row + sx]) {
            continue;
        }
        let (mut l, mut r) = (sx, sx);
        while l > 0 && !mask[row + l - 1] && near(src[row + l - 1]) {
            l -= 1;
        }
        while r + 1 < w && !mask[row + r + 1] && near(src[row + r + 1]) {
            r += 1;
        }
        for i in l..=r {
            mask[row + i] = true;
        }
        for ny in [sy.wrapping_sub(1), sy + 1] {
            if ny >= h {
                continue;
            }
            let nrow = ny * w;
            let mut i = l;
            while i <= r {
                if !mask[nrow + i] && near(src[nrow + i]) {
                    stack.push((i, ny));
                    // skip the rest of this run; it's reached from the pushed seed
                    while i <= r && near(src[nrow + i]) {
                        i += 1;
                    }
                }
                i += 1;
            }
        }
    }
    mask
}

/// Flood fill with gap closing: lines count as `gap` px thicker while
/// flooding, so small gaps in grainy pencil lines don't let it leak; the
/// region then grows back by `gap` to meet the lines. (`gap` 0 = plain flood.)
/// The identity projective matrix (row-major 3×3).
const H_IDENTITY: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// `h` applied to (x, y); None behind the camera (w ≤ 0) or at infinity.
pub(crate) fn h_apply(h: [f32; 9], x: f32, y: f32) -> Option<(f32, f32)> {
    let w = h[6] * x + h[7] * y + h[8];
    if w <= 1e-6 {
        return None;
    }
    Some((
        (h[0] * x + h[1] * y + h[2]) / w,
        (h[3] * x + h[4] * y + h[5]) / w,
    ))
}

/// Bounding box (inclusive, padded by a pixel) of four points.
/// A warp grid's cells as pieces, in its order (a folded cell is skipped rather than drawn
/// inside out; cells reach half a pixel over so they meet edge to edge).
fn grid_pieces(g: &warp::Grid) -> Vec<Piece> {
    g.cells_in_order()
        .into_iter()
        .filter(|&i| i < g.cols * g.rows)
        .filter_map(|i| {
            let (c, r) = (i % g.cols, i / g.cols);
            let ([x0, y0, x1, y1], quad) = g.cell(i);
            let inv = rect_to_quad((x0, y0, x1, y1), quad).and_then(h_invert)?;
            Some(Piece {
                inv,
                bbox: quad_bbox(&quad),
                src: (
                    x0 - if c == 0 { 1.0 } else { 0.5 },
                    y0 - if r == 0 { 1.0 } else { 0.5 },
                    x1 + if c + 1 == g.cols { 1.0 } else { 0.5 },
                    y1 + if r + 1 == g.rows { 1.0 } else { 0.5 },
                ),
            })
        })
        .collect()
}

fn quad_bbox(q: &[(f32, f32); 4]) -> (i64, i64, i64, i64) {
    let xs = q.map(|p| p.0);
    let ys = q.map(|p| p.1);
    (
        xs.iter().copied().fold(f32::MAX, f32::min).floor() as i64 - 1,
        ys.iter().copied().fold(f32::MAX, f32::min).floor() as i64 - 1,
        xs.iter().copied().fold(f32::MIN, f32::max).ceil() as i64 + 1,
        ys.iter().copied().fold(f32::MIN, f32::max).ceil() as i64 + 1,
    )
}

/// The projective map taking rectangle (x0, y0, x1, y1)'s corners (top-left,
/// top-right, bottom-right, bottom-left) to `q` (Heckbert's square-to-quad).
fn rect_to_quad(r: (f32, f32, f32, f32), q: [(f32, f32); 4]) -> Option<[f32; 9]> {
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = q.map(|(x, y)| (x as f64, y as f64));
    let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
    let sq: [f64; 9] = if sx.abs() < 1e-9 && sy.abs() < 1e-9 {
        [x1 - x0, x3 - x0, x0, y1 - y0, y3 - y0, y0, 0.0, 0.0, 1.0]
    } else {
        let (dx1, dx2, dy1, dy2) = (x1 - x2, x3 - x2, y1 - y2, y3 - y2);
        let den = dx1 * dy2 - dx2 * dy1;
        if den.abs() < 1e-12 {
            return None;
        }
        let g = (sx * dy2 - dx2 * sy) / den;
        let h = (dx1 * sy - sx * dy1) / den;
        [
            x1 - x0 + g * x1,
            x3 - x0 + h * x3,
            x0,
            y1 - y0 + g * y1,
            y3 - y0 + h * y3,
            y0,
            g,
            h,
            1.0,
        ]
    };
    let (rw, rh) = ((r.2 - r.0) as f64, (r.3 - r.1) as f64);
    if rw <= 0.0 || rh <= 0.0 {
        return None;
    }
    // unit square ← rectangle: u = (x - x0) / w, v = (y - y0) / h
    let s = [
        1.0 / rw,
        0.0,
        -r.0 as f64 / rw,
        0.0,
        1.0 / rh,
        -r.1 as f64 / rh,
        0.0,
        0.0,
        1.0,
    ];
    let mut m = [0.0f32; 9];
    for i in 0..3 {
        for j in 0..3 {
            m[i * 3 + j] = (0..3).map(|k| sq[i * 3 + k] * s[k * 3 + j]).sum::<f64>() as f32;
        }
    }
    Some(m)
}

/// One box-blur pass along rows (`horizontal`) or columns, radius `r`; edges clamp.
fn box_blur_line(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    let (n, lines) = if horizontal { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| {
        if horizontal {
            line * w + i
        } else {
            i * w + line
        }
    };
    let k = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let get = |i: isize| src[at(line, i.clamp(0, n as isize - 1) as usize)];
        let mut acc: f32 = (-(r as isize)..=r as isize).map(get).sum();
        for i in 0..n {
            dst[at(line, i)] = acc * k;
            acc += get(i as isize + r as isize + 1) - get(i as isize - r as isize);
        }
    }
}

/// Premultiplied blend from `a` (t = 0) to `b` (t = 1): soft selections.
/// Pens a strand stroke may have (each strand its own, numbered from its symmetry copy's
/// `k * STRAND_PENS`).
pub(crate) const STRAND_PENS: u32 = 64;

/// Tiles a GPU stroke painted, read back: each position and its pixels (None: nothing).
pub type GpuTiles = Vec<((i32, i32), Option<Box<TilePixels>>)>;

/// A clone stroke's source picture as tiles (see [`Painter::gpu_clone_source`]).
pub type CloneTiles = Vec<((i32, i32), Box<TilePixels>)>;

/// The tiles dabs reach (as `draw_dab_default` finds them).
fn dab_keys(d: &hokusai::Dab) -> (i32, i32, i32, i32) {
    let r = d.radius + 1.0;
    let ts = TILE_SIZE as i32;
    (
        ((d.x - r).floor() as i32).div_euclid(ts),
        ((d.y - r).floor() as i32).div_euclid(ts),
        ((d.x + r).floor() as i32).div_euclid(ts),
        ((d.y + r).floor() as i32).div_euclid(ts),
    )
}

/// Every tile a GPU stroke's dabs reach, in the order first reached.
fn gpu_keys(all: &[Recorded]) -> Vec<TileKey> {
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    for r in all {
        let (x0, y0, x1, y1) = dab_keys(&r.dab);
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                if seen.insert((tx, ty)) {
                    keys.push((tx, ty));
                }
            }
        }
    }
    keys
}

/// A GPU stroke's pixels into the surface (each tile remembered for undo first): the tiles
/// read back, and those off the canvas (the GPU has none) painted here from the dabs that
/// reach them. With nothing read back, every dab is painted here.
/// What a stroke is held inside, a byte a canvas pixel (255 in, 0 out, between on a
/// feathered edge): the selection, and the reference's lines it began inside
/// (`begin_stroke_inside`), both at once where there are both. None: nothing holds it.
fn clip_of<'a>(
    selection: Option<&'a [u8]>,
    inside: Option<&'a [u8]>,
) -> Option<std::borrow::Cow<'a, [u8]>> {
    use std::borrow::Cow;
    match (selection, inside) {
        (None, None) => None,
        (Some(s), None) | (None, Some(s)) => Some(Cow::Borrowed(s)),
        (Some(a), Some(b)) => Some(Cow::Owned(
            a.iter()
                .zip(b)
                .map(|(&a, &b)| ((a as u16 * b as u16 + 127) / 255) as u8)
                .collect(),
        )),
    }
}

/// `kept`: the GPU's copy is what's read back (not sent up again: see `gpu_kept`); a styled
/// layer's or a sketchbook's are marked changed as ever (their look is made from them).
fn gpu_land(
    s: &mut UndoSurface,
    all: &[Recorded],
    keys: &[TileKey],
    tiles: Option<GpuTiles>,
    on: &dyn Fn(&TileKey) -> bool,
    kept: bool,
    wrapping: bool,
) -> Option<OffCanvas> {
    let Some(tiles) = tiles else {
        unland(s);
        lay_all_blended(s, all);
        return None;
    };
    // (tiles read back as it was drawn are the stroke's too, changed now)
    let landed: Vec<TileKey> = s.gpu_landed.drain().map(|(k, _)| k).collect();
    if kept {
        s.gpu_kept.extend(landed.iter().copied());
    } else {
        s.dirty.extend(landed.iter().copied());
    }
    s.touched.extend(landed);
    s.gpu_touch.clear();
    for (k, px) in tiles.into_iter().filter(|t| on(&t.0)) {
        s.remember(k);
        if kept {
            s.gpu_kept.insert(k);
        } else {
            s.dirty.insert(k);
        }
        s.touched.insert(k);
        match px {
            Some(px) => {
                s.tiles.insert(k, px);
            }
            None => {
                s.tiles.remove(&k);
            }
        }
    }
    // (wrapping: what lands off the canvas is let go, its copies landed inside)
    let off: HashSet<TileKey> = keys.iter().copied().filter(|k| !on(k)).collect();
    if off.is_empty() || wrapping {
        return None;
    }
    // (a smudging stroke's dabs take their colour from the canvas the GPU has, which is the
    // canvas only: off it, nothing is painted)
    // (nor a clone stroke's: it copies from the canvas)
    // (nor a stroke whose dabs read the paint as they go: smear, Deform)
    if all
        .iter()
        .any(|r| r.smudge.is_some() || r.clone.is_some() || r.pick.is_some() || r.warp.is_some())
    {
        return None;
    }
    // (the tiles as they were, in the stroke's step; changed now, their paint to come)
    for &k in &off {
        s.remember(k);
        s.dirty.insert(k);
        s.touched.insert(k);
    }
    let scratch = UndoSurface {
        tiles: off
            .iter()
            .filter_map(|k| s.tiles.get(k).map(|t| (*k, t.clone())))
            .collect(),
        ..UndoSurface::default()
    };
    Some(OffCanvas { off, scratch })
}

/// What a GPU stroke laid off the canvas, which the painter paints itself (the GPU holds
/// the canvas only): the tiles there, as they were, to lay the stroke's dabs on.
struct OffCanvas {
    off: HashSet<TileKey>,
    scratch: UndoSurface,
}

impl OffCanvas {
    /// The dabs of `all` that reach off the canvas laid: the tiles there as they are now.
    fn paint(mut self, all: &[Recorded]) -> Vec<(TileKey, Option<Box<TilePixels>>)> {
        // (only there: the dabs' paint on the canvas is the GPU's, and painting it here too
        // took seconds for a big scattering brush)
        self.scratch.wanted = Some(self.off.clone());
        for r in all {
            let (x0, y0, x1, y1) = dab_keys(&r.dab);
            if (y0..=y1).any(|y| (x0..=x1).any(|x| self.off.contains(&(x, y)))) {
                self.scratch.lay(r);
            }
        }
        self.off
            .into_iter()
            .map(|k| (k, self.scratch.tiles.remove(&k)))
            .collect()
    }
}

/// Off-canvas tiles painted, put in (see [`OffCanvas`]).
fn put_off_canvas(s: &mut UndoSurface, tiles: Vec<(TileKey, Option<Box<TilePixels>>)>) {
    for (k, t) in tiles {
        s.dirty.insert(k);
        match t {
            Some(t) => {
                s.tiles.insert(k, t);
            }
            None => {
                s.tiles.remove(&k);
            }
        }
    }
}

/// A blend stroke's batch's blend part (None: not a blend stroke): how the buffer is laid,
/// the dual brush's dabs since the last batch, the layer as it was where `reached` (the
/// batch's tiles) is first reached, and whether it's the stroke's first batch.
fn gpu_blend_batch(
    s: &mut UndoSurface,
    layer: u32,
    reached: &[TileKey],
) -> Option<Box<gpu_dabs::GpuBlend>> {
    let b = s.blend.as_mut()?;
    // (tiles the second brush reaches are laid again too: its mask thins the buffer there)
    let mut reached: Vec<TileKey> = reached.to_vec();
    let dual = b.dual.as_mut().and_then(|d| {
        let all = d.mask.gpu.as_ref()?;
        let from = d.mask.gpu_sent.min(all.len());
        let dabs = gpu_dabs::batch(layer, &all[from..]);
        for k in gpu_keys(&all[from..]) {
            if !reached.contains(&k) {
                reached.push(k);
            }
        }
        d.mask.gpu_sent = all.len();
        let mode = match d.mode {
            DualMode::Multiply => 1,
            DualMode::Subtract => 2,
            DualMode::Hard => 3,
        };
        Some((mode, dabs))
    });
    let (mode, cap, keep_alpha) = (b.mode.index(), b.cap, b.keep_alpha);
    // (the layer as the stroke found it: what it's recorded with, or the layer itself)
    let mut before = Vec::new();
    for &k in &reached {
        if !s.gpu_before_sent.insert(k) {
            continue;
        }
        let was = match s.recording.as_ref().and_then(|r| r.get(&k)) {
            Some(t) => t.clone(),
            None => s.tiles.get(&k).cloned(),
        };
        before.push((k, was));
    }
    Some(Box::new(gpu_dabs::GpuBlend {
        mode,
        cap,
        keep_alpha,
        dual,
        before,
        first: s.gpu_sends == 0,
        keys: reached,
    }))
}

/// A GPU stroke's dabs painted here instead ([`lay_all`]); a blend stroke's into its buffer,
/// its dual brush's onto its mask, then laid over the layer as the painter lays them.
fn lay_all_blended(s: &mut UndoSurface, all: &[Recorded]) {
    if s.blend.is_none() {
        lay_all(s, all);
        return;
    }
    // (the second brush's dabs onto its mask, from here on painted here)
    if let Some(d) = s.blend.as_mut().and_then(|b| b.dual.as_mut())
        && let Some(dual) = d.mask.gpu.take()
    {
        d.mask.gpu_sent = 0;
        for r in &dual {
            d.mask.lay(r);
        }
    }
    s.blend_paint_begin();
    lay_all(s, all);
    s.touched.extend(gpu_keys(all));
    s.blend_paint_end();
}

/// Tiles of a GPU stroke read back as it was drawn ([`Painter::gpu_land_live`]) put back as
/// they were before it (its dabs are about to be painted here instead).
fn unland(s: &mut UndoSurface) {
    let landed: Vec<TileKey> = s.gpu_landed.drain().map(|(k, _)| k).collect();
    s.gpu_touch.clear();
    let Some(rec) = s.recording.as_ref() else {
        return;
    };
    let before: Vec<(TileKey, Option<Box<TilePixels>>)> = landed
        .into_iter()
        .filter_map(|k| rec.get(&k).map(|t| (k, t.clone())))
        .collect();
    for (k, t) in before {
        s.dirty.insert(k);
        match t {
            Some(t) => {
                s.tiles.insert(k, t);
            }
            None => {
                s.tiles.remove(&k);
            }
        }
    }
}

/// A GPU stroke's dabs painted here instead, in order: a smudging one smudges as the GPU
/// would (its pen's bucket, the canvas read here).
fn lay_all(s: &mut UndoSurface, all: &[Recorded]) {
    let mut buckets: HashMap<u32, gpu_dabs::Bucket> = HashMap::new();
    for r in all {
        // (a Deform step: the paint moved here; a smear dab: its colour read here, now)
        if let Some(w) = &r.warp {
            w.apply(s);
            continue;
        }
        if let Some(p) = &r.pick {
            let c = p.colour_on(s);
            let mut dab = r.dab;
            dab.color.r = c[0];
            dab.color.g = c[1];
            dab.color.b = c[2];
            s.lay(&Recorded {
                dab,
                style: r.style.clone(),
                heading: r.heading,
                pressure: r.pressure,
                smudge: None,
                clone: None,
                pick: None,
                warp: None,
            });
            continue;
        }
        let Some(sm) = &r.smudge else {
            s.lay(r);
            continue;
        };
        let op = &sm.op;
        let b = buckets.entry(sm.pen).or_default();
        let read = || {
            if op.sample_paint > 0.0 {
                let px: Vec<([u16; 4], u32)> = op
                    .pigment
                    .iter()
                    .map(|&(tx, ty, lx, ly, m)| {
                        let p = s
                            .tiles
                            .get(&(tx, ty))
                            .map_or([0; 4], |t| t[ly as usize][lx as usize]);
                        (p, m)
                    })
                    .collect();
                hokusai::brushmodes::pigment_mix(&px, op.sample_paint)
            } else {
                hokusai::brushmodes::get_color_default(s, op.at.0, op.at.1, op.radius)
            }
        };
        let res = gpu_dabs::smudge_colour(b, op, read);
        let Some((rgb, alpha_eraser)) = res else {
            continue;
        };
        if !sm.paints {
            continue;
        }
        let dab = hokusai::Dab {
            color: hokusai::color::RgbaF32::new(rgb[0], rgb[1], rgb[2], 1.0),
            alpha_eraser,
            ..r.dab
        };
        s.style = r.style.clone();
        s.heading = r.heading;
        s.paint(&dab);
    }
}

pub(crate) fn lerp_px(a: [u16; 4], b: [u16; 4], t: f32) -> [u16; 4] {
    if t >= 1.0 {
        return b;
    }
    if t <= 0.0 {
        return a;
    }
    let mut o = [0u16; 4];
    for k in 0..4 {
        o[k] = (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t)
            .round()
            .clamp(0.0, 32768.0) as u16;
    }
    o
}

/// Inverse of a 3×3 matrix; None if singular.
pub(crate) fn h_invert(m: [f32; 9]) -> Option<[f32; 9]> {
    let m = m.map(|v| v as f64);
    let c0 = m[4] * m[8] - m[5] * m[7];
    let c1 = m[5] * m[6] - m[3] * m[8];
    let c2 = m[3] * m[7] - m[4] * m[6];
    let det = m[0] * c0 + m[1] * c1 + m[2] * c2;
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = [
        c0,
        m[2] * m[7] - m[1] * m[8],
        m[1] * m[5] - m[2] * m[4],
        c1,
        m[0] * m[8] - m[2] * m[6],
        m[2] * m[3] - m[0] * m[5],
        c2,
        m[1] * m[6] - m[0] * m[7],
        m[0] * m[4] - m[1] * m[3],
    ]
    // the exact inverse: a point in front of the camera maps back with w > 0
    .map(|v| (v / det) as f32);
    Some(inv)
}

/// [`flood`] on a canvas that wraps round (each edge's pixels touch the other edge's).
fn flood_wrap(src: &[[u8; 4]], w: usize, h: usize, x: usize, y: usize, tol: i32) -> Vec<bool> {
    let seed = src[y * w + x];
    let near = |p: [u8; 4]| (0..4).all(|k| (p[k] as i32 - seed[k] as i32).abs() <= tol);
    let mut mask = vec![false; w * h];
    let mut stack = vec![y * w + x];
    mask[y * w + x] = true;
    while let Some(i) = stack.pop() {
        let (px, py) = (i % w, i / w);
        for j in [
            py * w + (px + w - 1) % w,
            py * w + (px + 1) % w,
            ((py + h - 1) % h) * w + px,
            ((py + 1) % h) * w + px,
        ] {
            if !mask[j] && near(src[j]) {
                mask[j] = true;
                stack.push(j);
            }
        }
    }
    mask
}

#[allow(clippy::too_many_arguments)]
fn flood_closed(
    src: &[[u8; 4]],
    w: usize,
    h: usize,
    x: usize,
    y: usize,
    tol: i32,
    gap: usize,
    wrap: bool,
) -> Vec<bool> {
    let flood = |src: &[[u8; 4]], x, y, tol| {
        if wrap {
            flood_wrap(src, w, h, x, y, tol)
        } else {
            flood(src, w, h, x, y, tol)
        }
    };
    if gap == 0 {
        return flood(src, x, y, tol);
    }
    let seed = src[y * w + x];
    let near = |p: [u8; 4]| (0..4).all(|k| (p[k] as i32 - seed[k] as i32).abs() <= tol);
    let line: Vec<bool> = src.iter().map(|&p| !near(p)).collect();
    let wall = grow_mask(&line, w, h, gap);
    if wall[y * w + x] {
        // clicked right by a line
        return flood(src, x, y, tol);
    }
    let open: Vec<[u8; 4]> = wall
        .iter()
        .map(|&b| if b { [0, 0, 0, 0] } else { [255; 4] })
        .collect();
    let ours = flood(&open, x, y, 0);
    let mut others: Vec<bool> = wall.iter().zip(&ours).map(|(&w, &o)| !w && !o).collect();
    // (pockets hardly wider than the gap aren't areas of their own: a thin tip breaks up into
    // them. Only one with room for more, once its rim's gone, keeps what's its own)
    let room: Vec<bool> = others.iter().map(|&o| !o).collect();
    let core = grow_mask(&room, w, h, 1);
    let (labels, sizes) = label_areas(&room, w);
    let mut roomy = vec![false; sizes.len()];
    for (&l, &c) in labels.iter().zip(&core) {
        if !c {
            roomy[l as usize] = true;
        }
    }
    for (o, &l) in others.iter_mut().zip(&labels) {
        *o &= roomy[l as usize];
    }
    // (1: the area; 2: the others, which keep what's theirs)
    let mut areas: Vec<u32> = grow_mask(&others, w, h, gap)
        .into_iter()
        .map(|o| if o { 2 } else { 0 })
        .collect();
    for (a, o) in areas.iter_mut().zip(grow_mask(&ours, w, h, gap)) {
        if o {
            *a = 1;
        }
    }
    into_corners(&mut areas, &line, w, h, gap);
    areas.into_iter().map(|a| a == 1).collect()
}

/// An area found with its lines thickened by `gap` stops short of its sharp corners: the
/// lines there meet before their corner does, and growing back by `gap` doesn't reach it.
/// Each of `areas` (a number a pixel, 0: nobody's yet) goes on into them, as far as the lines
/// go.
///
/// A corner only narrows on the way in; a gap in a line narrows, then opens out into what's
/// beyond, which is another area's, or wider. So an area spreads over what's nobody's and
/// isn't `line`, by the widest way first, to places no further from the lines than the
/// narrowest it came through (a pixel's slack for lines at an angle): never through a gap.
fn into_corners(areas: &mut [u32], line: &[bool], w: usize, h: usize, gap: usize) {
    // how far each pixel is from a line (in squares, as `grow_mask`), up to just past `gap`
    let far = (gap + 2).min(u16::MAX as usize) as u16;
    let mut dist: Vec<u16> = line.iter().map(|&l| if l { 0 } else { far }).collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut d = dist[i];
            if x > 0 {
                d = d.min(dist[i - 1] + 1);
            }
            if y > 0 {
                d = d.min(dist[i - w] + 1);
                if x > 0 {
                    d = d.min(dist[i - w - 1] + 1);
                }
                if x + 1 < w {
                    d = d.min(dist[i - w + 1] + 1);
                }
            }
            dist[i] = d;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut d = dist[i];
            if x + 1 < w {
                d = d.min(dist[i + 1] + 1);
            }
            if y + 1 < h {
                d = d.min(dist[i + w] + 1);
                if x > 0 {
                    d = d.min(dist[i + w - 1] + 1);
                }
                if x + 1 < w {
                    d = d.min(dist[i + w + 1] + 1);
                }
            }
            dist[i] = d;
        }
    }
    // the widest way first: a queue for each width (the narrowest point so far)
    let mut by_width: Vec<Vec<usize>> = vec![Vec::new(); far as usize + 1];
    for i in 0..w * h {
        if areas[i] != 0 && !line[i] {
            by_width[dist[i].min(gap as u16 + 1) as usize].push(i);
        }
    }
    let mut width = far as usize;
    loop {
        let Some(i) = by_width[width].pop() else {
            if width == 0 {
                return;
            }
            width -= 1;
            continue;
        };
        let (x, y) = (i % w, i / w);
        let area = areas[i];
        let mut go = |j: usize| {
            if areas[j] == 0 && !line[j] && dist[j] as usize <= width + 1 {
                areas[j] = area;
                by_width[(dist[j] as usize).min(width)].push(j);
            }
        };
        if x > 0 {
            go(i - 1);
        }
        if x + 1 < w {
            go(i + 1);
        }
        if y > 0 {
            go(i - w);
        }
        if y + 1 < h {
            go(i + w);
        }
    }
}

/// The areas between the walls (4-connected): each pixel's area (0: a wall), numbered in
/// the order they're met (top to bottom, left to right), and each area's size.
fn label_areas(wall: &[bool], w: usize) -> (Vec<u32>, Vec<u32>) {
    let n = wall.len();
    let mut labels = vec![0u32; n];
    let mut sizes = vec![0u32];
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..n {
        if wall[start] || labels[start] != 0 {
            continue;
        }
        let next = sizes.len() as u32;
        labels[start] = next;
        stack.push(start);
        let mut count = 0;
        while let Some(i) = stack.pop() {
            count += 1;
            let x = i % w;
            let mut visit = |j: usize| {
                if !wall[j] && labels[j] == 0 {
                    labels[j] = next;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if i >= w {
                visit(i - w);
            }
            if i + w < n {
                visit(i + w);
            }
        }
        sizes.push(count);
    }
    (labels, sizes)
}

/// The areas grown `r` px over the walls (square steps, as [`grow_mask`]), the first to
/// reach a pixel taking it. How far each pixel is from its area (0: in it; `u16::MAX`:
/// out of reach).
fn grow_labels(labels: &mut [u32], w: usize, h: usize, r: u16) -> Vec<u16> {
    let n = w * h;
    let mut reach: Vec<u16> = labels
        .iter()
        .map(|&l| if l != 0 { 0 } else { u16::MAX })
        .collect();
    let neighbours = |i: usize, out: &mut [usize; 8]| -> usize {
        let (x, y) = (i % w, i / w);
        let mut k = 0;
        for dy in [-1i64, 0, 1] {
            for dx in [-1i64, 0, 1] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if (dx, dy) != (0, 0)
                    && nx >= 0
                    && ny >= 0
                    && (nx as usize) < w
                    && (ny as usize) < h
                {
                    out[k] = ny as usize * w + nx as usize;
                    k += 1;
                }
            }
        }
        k
    };
    let mut near = [0usize; 8];
    // (only an area's edge can grow)
    let mut front: Vec<usize> = (0..n)
        .filter(|&i| {
            labels[i] != 0 && {
                let k = neighbours(i, &mut near);
                near[..k].iter().any(|&j| labels[j] == 0)
            }
        })
        .collect();
    let mut next = Vec::new();
    for d in 1..=r {
        if front.is_empty() {
            break;
        }
        for &i in &front {
            let k = neighbours(i, &mut near);
            for &j in &near[..k] {
                if reach[j] == u16::MAX {
                    reach[j] = d;
                    labels[j] = labels[i];
                    next.push(j);
                }
            }
        }
        std::mem::swap(&mut front, &mut next);
        next.clear();
    }
    reach
}

/// Grow a mask by `r` pixels (square neighbourhood, two separable passes; each a running
/// count, so a wide `r` costs no more than a narrow one).
fn grow_mask(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    if r == 0 {
        return m.to_vec();
    }
    // (how many set in [0, i) along a row or column: any set in [x0, x1] is a difference)
    let mut a = vec![false; w * h];
    let mut run = vec![0u32; w.max(h) + 1];
    for y in 0..h {
        for x in 0..w {
            run[x + 1] = run[x] + m[y * w + x] as u32;
        }
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r).min(w - 1));
            a[y * w + x] = run[x1 + 1] > run[x0];
        }
    }
    let mut b = vec![false; w * h];
    for x in 0..w {
        for y in 0..h {
            run[y + 1] = run[y] + a[y * w + x] as u32;
        }
        for y in 0..h {
            let (y0, y1) = (y.saturating_sub(r), (y + r).min(h - 1));
            b[y * w + x] = run[y1 + 1] > run[y0];
        }
    }
    b
}

/// A pen's last point and heading (see `pen_heading`).
type PenLast = Option<(f32, f32, Option<f32>)>;

/// Pen `k`'s heading after moving to (x, y): the direction from its last point, once
/// it has moved far enough to tell (before that, the heading it had).
fn pen_heading(pens: &mut Vec<PenLast>, k: usize, x: f32, y: f32) -> Option<f32> {
    if pens.len() <= k {
        pens.resize(k + 1, None);
    }
    match pens[k] {
        None => {
            pens[k] = Some((x, y, None));
            None
        }
        Some((px, py, h)) => {
            if (x - px).hypot(y - py) < 0.75 {
                return h;
            }
            let h = Some((y - py).atan2(x - px));
            pens[k] = Some((x, y, h));
            h
        }
    }
}

/// A stamp's first point and where the drag is now.
type StampDrag = ((f32, f32), (f32, f32));

/// The biggest a dragged stamp gets (radius, px): it's painted in one go when the pen
/// lifts, and a textured dab this size takes about 70 ms there (the lift budget is 100).
pub const STAMP_MAX_RADIUS: f32 = 500.0;

/// A stamp's radius and angle (degrees) from its drag: the drag's length (at most
/// [`STAMP_MAX_RADIUS`]) and its direction, the picture's top pointing the way the drag
/// goes (dragged up it stands upright, as a tap does; the guide line from its middle to
/// its top follows the pen); a tap, or a pen that wobbled a little, the brush's own size
/// (`r0`), upright.
fn stamp_geometry(from: (f32, f32), to: (f32, f32), r0: f32) -> (f32, f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let drag = dx.hypot(dy);
    if drag > (r0 * 0.3).max(4.0) {
        // (0° is upright: the drag's angle, measured from straight up)
        let a = (dy.atan2(dx).to_degrees() + 90.0 + 180.0).rem_euclid(360.0) - 180.0;
        (drag.min(STAMP_MAX_RADIUS), a)
    } else {
        (r0, 0.0)
    }
}

/// A stamp stroke so far: the stroke's pixels as they were, then one dab of `brush`
/// from `from` (sized and turned by the drag to `to`), and one for each symmetry copy.
fn stamp_dabs(
    s: &mut UndoSurface,
    brush: &Brush,
    from: (f32, f32),
    to: (f32, f32),
    copies: &[StampDrag],
) {
    if let Some(rec) = s.recording.clone() {
        s.swap_in(rec);
    }
    let get = |k: BrushSetting| brush.get(k).base_value;
    let r0 = get(BrushSetting::Radius).exp().clamp(0.2, 1000.0);
    let color = hokusai::color::hsv_to_rgb(hokusai::color::Hsv {
        h: get(BrushSetting::ColorH),
        s: get(BrushSetting::ColorS),
        v: get(BrushSetting::ColorV),
    });
    let dab_at = |from: (f32, f32), to: (f32, f32)| {
        let (radius, angle) = stamp_geometry(from, to, r0);
        hokusai::Dab {
            x: from.0,
            y: from.1,
            radius,
            color,
            opaque: get(BrushSetting::Opaque).clamp(0.0, 1.0),
            hardness: 1.0,
            alpha_eraser: 1.0 - get(BrushSetting::Eraser).clamp(0.0, 1.0),
            aspect_ratio: 1.0,
            angle,
            lock_alpha: get(BrushSetting::LockAlpha).clamp(0.0, 1.0),
            colorize: 0.0,
            posterize: 0.0,
            posterize_num: 1.0,
            paint: 0.0,
            anti_aliasing: 1.0,
        }
    };
    s.draw_dab(&dab_at(from, to));
    for &(f, t) in copies {
        s.draw_dab(&dab_at(f, t));
    }
}

/// Set a brush's base colour from sRGB 0–255 (converted to HSV, as MyPaint stores it).
///
/// Layers hold linear light and show it as sRGB, so the colour goes in linear: what
/// is painted shows as the colour picked (not lighter).
pub fn set_brush_rgb(brush: &mut Brush, r: u8, g: u8, b: u8) {
    let lin = |c: u8| hokusai::color::srgb_to_linear(c as f32 / 255.0);
    let (h, s, v) = rgb_to_hsv(lin(r), lin(g), lin(b));
    brush.get_mut(BrushSetting::ColorH).base_value = h;
    brush.get_mut(BrushSetting::ColorS).base_value = s;
    brush.get_mut(BrushSetting::ColorV).base_value = v;
}

/// Straight-alpha RGBA8 `top` over `under` (the fill's view of stacked reference layers).
fn over_rgba8(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let (ta, ua) = (top[3] as f32 / 255.0, under[3] as f32 / 255.0);
    let a = ta + ua * (1.0 - ta);
    if a <= 0.0 {
        return [0; 4];
    }
    let mix = |t: u8, u: u8| ((t as f32 * ta + u as f32 * ua * (1.0 - ta)) / a).round() as u8;
    [
        mix(top[0], under[0]),
        mix(top[1], under[1]),
        mix(top[2], under[2]),
        (a * 255.0).round() as u8,
    ]
}

fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

/// In a packed drawing's tile count: its tiles are 16-bit (RGBA16, little-endian, 32 768
/// bytes each) rather than 8-bit.
pub const DEEP_TILES: u32 = 1 << 31;

/// [`pack_tiles`] at 16 bits a channel: the count has [`DEEP_TILES`] set, each tile is
/// RGBA16 (a 16-bit project's frames keep what 8 bits would round away).
pub(crate) fn pack_tiles16(tiles: Option<&TileMap>) -> Vec<u8> {
    let ts = TILE_SIZE;
    let tb = ts * ts * 8;
    let list: Vec<(&TileKey, &Box<TilePixels>)> = tiles
        .map(|t| {
            t.iter()
                .filter(|(_, px)| px.iter().flatten().any(|p| p[3] > 0))
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::with_capacity(4 + list.len() * (8 + tb));
    out.extend_from_slice(&(list.len() as u32 | DEEP_TILES).to_le_bytes());
    let mut t = vec![0u8; tb];
    for (&(tx, ty), px) in list {
        out.extend_from_slice(&tx.to_le_bytes());
        out.extend_from_slice(&ty.to_le_bytes());
        encode_tile16(&DecodedTile(px.clone()), &mut t);
        out.extend_from_slice(&t);
    }
    out
}

/// Tiles as the file packs them: u32 count; per tile i32 x, i32 y, 64×64 straight RGBA8.
pub(crate) fn pack_tiles(tiles: Option<&TileMap>) -> Vec<u8> {
    let ts = TILE_SIZE;
    let list: Vec<(&TileKey, &Box<TilePixels>)> = tiles
        .map(|t| {
            t.iter()
                .filter(|(_, px)| px.iter().flatten().any(|p| p[3] > 0))
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::with_capacity(4 + list.len() * (8 + ts * ts * 4));
    out.extend_from_slice(&(list.len() as u32).to_le_bytes());
    for (&(tx, ty), px) in list {
        out.extend_from_slice(&tx.to_le_bytes());
        out.extend_from_slice(&ty.to_le_bytes());
        for row in px.iter() {
            for p in row {
                if p[3] == 0 {
                    out.extend_from_slice(&[0; 4]);
                    continue;
                }
                let (c, a) = unpremul_srgb(*p);
                out.extend_from_slice(&[
                    (c[0] * 255.0).round() as u8,
                    (c[1] * 255.0).round() as u8,
                    (c[2] * 255.0).round() as u8,
                    (a * 255.0).round() as u8,
                ]);
            }
        }
    }
    out
}

/// The tiles a drawing's new pixels change (gone, new, or different): only those are
/// drawn again. (Someone's stroke arrives as their whole drawing: drawing all of it again
/// held up the current app's page longer with each stroke, and the next stroke's live
/// start with it.)
fn changed_tiles(old: &TileMap, new: &TileMap) -> Vec<TileKey> {
    old.keys()
        .filter(|k| !new.contains_key(k))
        .chain(
            new.iter()
                .filter(|(k, px)| old.get(k).is_none_or(|o| o != *px))
                .map(|(k, _)| k),
        )
        .copied()
        .collect()
}

/// A tile ready for the painter ([`Painter::put_drawing_decoded`]).
#[derive(Clone)]
pub struct DecodedTile(Box<TilePixels>);

impl DecodedTile {
    /// Bytes in [`DecodedTile::to_bytes`].
    pub const BYTES: usize = TILE_SIZE * TILE_SIZE * 8;

    /// Its pixels, as the painter keeps them (premultiplied linear fix15).
    pub fn pixels(&self) -> &TilePixels {
        &self.0
    }

    /// The painter's own pixels, as bytes (premultiplied 15-bit, little-endian): kept
    /// elsewhere and put back with [`DecodedTile::from_bytes`], nothing changes (no
    /// rounding, unlike going through RGBA8).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(Self::BYTES);
        for row in self.0.iter() {
            for p in row {
                for c in p {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }
        }
        out
    }

    /// Back from [`DecodedTile::to_bytes`] (None: the wrong size).
    pub fn from_bytes(b: &[u8]) -> Option<DecodedTile> {
        if b.len() != Self::BYTES {
            return None;
        }
        let mut t = empty_tile();
        let ts = TILE_SIZE;
        for (k, px) in b.as_chunks::<8>().0.iter().enumerate() {
            t[k / ts][k % ts] = [
                u16::from_le_bytes([px[0], px[1]]),
                u16::from_le_bytes([px[2], px[3]]),
                u16::from_le_bytes([px[4], px[5]]),
                u16::from_le_bytes([px[6], px[7]]),
            ];
        }
        Some(DecodedTile(t))
    }
}

/// A 64×64 tile of straight-alpha sRGB RGBA8 (16 384 bytes, as the project file keeps
/// them) made ready for the painter: the slow part of loading a drawing, done on any
/// thread. None if it's the wrong size or has nothing in it.
pub fn decode_tile(rgba: &[u8]) -> Option<DecodedTile> {
    let ts = TILE_SIZE;
    if rgba.len() != ts * ts * 4 {
        return None;
    }
    let (t, any) = premul_tile(rgba);
    any.then_some(DecodedTile(t))
}

/// Straight-alpha sRGB RGBA8 (a whole tile) as the painter keeps it, and whether anything
/// is in it. (The sRGB curve of each 8-bit value, looked up: the same numbers
/// [`premul_fix15`] makes, without three `powf` a pixel.)
fn premul_tile(rgba: &[u8]) -> (Box<TilePixels>, bool) {
    let ts = TILE_SIZE;
    static LINEAR: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    let lin = LINEAR.get_or_init(|| {
        std::array::from_fn(|v| hokusai::color::srgb_to_linear((v as f32 / 255.0).clamp(0.0, 1.0)))
    });
    let one = hokusai::fix15::FIX15_ONE as f32;
    let mut t = empty_tile();
    let mut any = false;
    for (k, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if px[3] == 0 {
            continue;
        }
        any = true;
        let a = (px[3] as f32 / 255.0).clamp(0.0, 1.0);
        let f = |v: u8| (lin[v as usize] * a * one).round() as u16;
        t[k / ts][k % ts] = [f(px[0]), f(px[1]), f(px[2]), (a * one).round() as u16];
    }
    (t, any)
}

/// [`decode_tile`] for a 16-bit tile: straight-alpha sRGB RGBA16, little-endian (32 768
/// bytes, as a 16-bit project file keeps them). None if it's the wrong size or empty.
pub fn decode_tile16(rgba16: &[u8]) -> Option<DecodedTile> {
    let ts = TILE_SIZE;
    if rgba16.len() != ts * ts * 8 {
        return None;
    }
    let one = hokusai::fix15::FIX15_ONE as f32;
    let mut t = empty_tile();
    let mut any = false;
    for (k, px) in rgba16.as_chunks::<8>().0.iter().enumerate() {
        let v = |i: usize| u16::from_le_bytes([px[i], px[i + 1]]) as f32 / 65535.0;
        let a = v(6);
        if a <= 0.0 {
            continue;
        }
        any = true;
        let f = |c: f32| (hokusai::color::srgb_to_linear(c) * a * one).round() as u16;
        t[k / ts][k % ts] = [f(v(0)), f(v(2)), f(v(4)), (a * one).round() as u16];
    }
    any.then_some(DecodedTile(t))
}

/// A decoded tile as straight-alpha sRGB RGBA16, little-endian (32 768 bytes into
/// `out`). Returns whether anything is in it.
pub fn encode_tile16(t: &DecodedTile, out: &mut [u8]) -> bool {
    let ts = TILE_SIZE;
    let mut any = false;
    for (row, line) in t.0.iter().enumerate() {
        for (col, p) in line.iter().enumerate() {
            let i = (row * ts + col) * 8;
            if p[3] == 0 {
                out[i..i + 8].fill(0);
                continue;
            }
            any = true;
            let a = p[3] as f32 / hokusai::fix15::FIX15_ONE as f32;
            // (the exact curve, not the 8-bit table: these keep what 8 bits lose)
            let ch = |c: u16| {
                let lin = (c as f32 / p[3] as f32).min(1.0);
                (hokusai::color::linear_to_srgb(lin) * 65535.0).round() as u16
            };
            for (k, v) in [ch(p[0]), ch(p[1]), ch(p[2]), (a * 65535.0).round() as u16]
                .into_iter()
                .enumerate()
            {
                out[i + k * 2..i + k * 2 + 2].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    any
}

/// A decoded tile back as straight-alpha sRGB RGBA8 (16 384 bytes into `out`), as the
/// painter would give it ([`Painter::drawing_tile_rgba`]): what a tile looks like after a
/// trip through the painter.
pub fn encode_tile(t: &DecodedTile, out: &mut [u8]) {
    let ts = TILE_SIZE;
    for (row, line) in t.0.iter().enumerate() {
        for (col, p) in line.iter().enumerate() {
            let i = (row * ts + col) * 4;
            if p[3] == 0 {
                out[i..i + 4].fill(0);
                continue;
            }
            let (c, a) = unpremul_srgb(*p);
            out[i] = (c[0] * 255.0).round() as u8;
            out[i + 1] = (c[1] * 255.0).round() as u8;
            out[i + 2] = (c[2] * 255.0).round() as u8;
            out[i + 3] = (a * 255.0).round() as u8;
        }
    }
}

/// Tiles packed as [`pack_tiles`] makes them, back (None if the bytes don't add up).
pub(crate) fn unpack_tiles(packed: &[u8]) -> Option<TileMap> {
    let ts = TILE_SIZE;
    if packed.len() < 4 {
        return None;
    }
    let count = u32::from_le_bytes(packed[..4].try_into().ok()?);
    // (16-bit tiles: their count says so, [`DEEP_TILES`])
    let deep = count & DEEP_TILES != 0;
    let n = (count & !DEEP_TILES) as usize;
    let tile_bytes = ts * ts * if deep { 8 } else { 4 };
    if packed.len() != 4 + n * (8 + tile_bytes) {
        return None;
    }
    let mut tiles = TileMap::new();
    for i in 0..n {
        let at = 4 + i * (8 + tile_bytes);
        let tx = i32::from_le_bytes(packed[at..at + 4].try_into().ok()?);
        let ty = i32::from_le_bytes(packed[at + 4..at + 8].try_into().ok()?);
        let src = &packed[at + 8..at + 8 + tile_bytes];
        if deep {
            if let Some(t) = decode_tile16(src) {
                tiles.insert((tx, ty), t.0);
            }
            continue;
        }
        // (the same numbers premul_fix15 makes: see decode_tile_matches_premul_fix15)
        tiles.insert((tx, ty), premul_tile(src).0);
    }
    Some(tiles)
}

#[cfg(test)]
mod decode_tile_tests {
    use super::*;

    /// The quick decoding gives what premul_fix15 gives, for every value and alpha.
    #[test]
    fn decode_tile_matches_premul_fix15() {
        let mut px = vec![0u8; TILE_SIZE * TILE_SIZE * 4];
        for a in 0..=255u32 {
            for (k, p) in px.chunks_mut(4).enumerate() {
                let v = ((k as u32 * 7 + a) % 256) as u8;
                p.copy_from_slice(&[v, 255 - v, v / 2, a as u8]);
            }
            let Some(t) = decode_tile(&px) else {
                assert_eq!(a, 0);
                continue;
            };
            for (k, p) in px.chunks(4).enumerate() {
                let c = [p[0], p[1], p[2]].map(|v| v as f32 / 255.0);
                let want = premul_fix15(c, p[3] as f32 / 255.0);
                assert_eq!(t.0[k / TILE_SIZE][k % TILE_SIZE], want, "{p:?}");
            }
        }
    }

    /// Packed tiles (drawing together's, a frame store's) go in as premul_fix15 makes them,
    /// every value and alpha, empty tiles kept.
    #[test]
    fn unpack_tiles_matches_premul_fix15() {
        let mut packed = Vec::new();
        packed.extend_from_slice(&256u32.to_le_bytes());
        for a in 0..=255u32 {
            packed.extend_from_slice(&(a as i32).to_le_bytes());
            packed.extend_from_slice(&(-(a as i32)).to_le_bytes());
            for k in 0..TILE_SIZE * TILE_SIZE {
                let v = ((k as u32 * 7 + a) % 256) as u8;
                packed.extend_from_slice(&[v, 255 - v, v / 2, a as u8]);
            }
        }
        let tiles = unpack_tiles(&packed).unwrap();
        assert_eq!(tiles.len(), 256);
        for a in 0..=255u32 {
            let t = &tiles[&(a as i32, -(a as i32))];
            for k in 0..TILE_SIZE * TILE_SIZE {
                let v = ((k as u32 * 7 + a) % 256) as u8;
                let c = [v, 255 - v, v / 2].map(|x| x as f32 / 255.0);
                let want = if a == 0 {
                    [0; 4]
                } else {
                    premul_fix15(c, a as f32 / 255.0)
                };
                assert_eq!(t[k / TILE_SIZE][k % TILE_SIZE], want, "{v} {a}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A smudging brush whose settings make its read wider than 4096 px still paints on the
    /// GPU: the brush engine reads at most 1000 px about a dab (the painter took such strokes
    /// for a read that never happens).
    #[test]
    fn a_huge_smudging_brush_can_be_the_gpus() {
        let mut p = Painter::new(256, 256);
        p.set_gpu_strokes(true);
        let mut b = Brush::new();
        b.get_mut(BrushSetting::Radius).base_value = 6000f32.ln();
        b.get_mut(BrushSetting::SmudgeRadiusLog).base_value = 1.0;
        b.get_mut(BrushSetting::Smudge).base_value = 1.0;
        let id = p.active_layer();
        assert_eq!(p.gpu_why_not(id, &b), None);
    }

    fn pen() -> Brush {
        let mut b = Brush::new();
        b.get_mut(BrushSetting::Radius).base_value = 2.0; // log2 → 4 px
        b.get_mut(BrushSetting::Opaque).base_value = 1.0;
        b.get_mut(BrushSetting::Hardness).base_value = 1.0;
        b.get_mut(BrushSetting::DabsPerActualRadius).base_value = 2.0;
        set_brush_rgb(&mut b, 0, 0, 0);
        b
    }

    fn line(p: &mut Painter, b: &Brush, y: f32) {
        p.begin_stroke();
        for i in 0..=40 {
            p.stroke_to(b, 20.0 + i as f32 * 4.0, y, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(b);
    }

    /// A sketchbook's painter paints anywhere, far off its canvas and at negative places:
    /// the tiles are noted, composed on asking, and its own small picture is untouched.
    #[test]
    fn an_unbounded_painter_paints_anywhere() {
        let mut p = Painter::new(64, 64);
        p.set_unbounded(true);
        let mut b = pen();
        set_brush_rgb(&mut b, 200, 30, 30);
        p.begin_stroke();
        for i in 0..=40 {
            p.stroke_to(
                &b,
                -50_000.0 + i as f32 * 3.0,
                -20_000.0,
                1.0,
                0.0,
                0.0,
                0.01,
            );
        }
        p.end_stroke(&b);
        p.flush();
        let keys = p.take_changed_keys();
        assert!(!keys.is_empty());
        assert!(keys.iter().all(|k| k.0 < -700 && k.1 < -300), "{keys:?}");
        let k = keys[0];
        let pic = p.tile_picture(k).expect("paint there");
        assert!(pic.chunks(4).any(|q| q[0] > 150 && q[1] < 100), "red paint");
        assert!(p.tile_picture((5, 5)).is_none(), "nothing there");
        assert!(p.painted_keys().contains(&k));
        assert!(p.take_changed_keys().is_empty(), "taken once");
        // undo takes it away, and says where
        assert!(p.undo());
        p.flush();
        assert!(!p.take_changed_keys().is_empty());
        assert!(
            p.painted_keys().is_empty()
                || p.tile_picture(k)
                    .is_none_or(|t| t.chunks(4).all(|q| q[..3] == [255, 255, 255]))
        );
        assert!(
            p.rgba().chunks(4).all(|q| q[..3] == [255, 255, 255]),
            "its own picture untouched"
        );
    }

    /// A wide red band across the layer, under the strokes of the brush-blend tests.
    fn red_band(p: &mut Painter) {
        let mut wide = pen();
        wide.get_mut(BrushSetting::Radius).base_value = 4.0; // 16 px
        set_brush_rgb(&mut wide, 220, 40, 30);
        line(p, &wide, 50.0);
    }

    /// A blue stroke across the band (and off it, onto empty pixels).
    fn blue_stroke(p: &mut Painter) {
        let mut b = pen();
        set_brush_rgb(&mut b, 40, 90, 230);
        p.begin_stroke();
        for i in 0..=30 {
            p.stroke_to(&b, 100.0, 5.0 + i as f32 * 3.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&b);
    }

    fn tiles_of(p: &Painter) -> TileMap {
        p.layers[0].surface.tiles.clone()
    }

    /// A stroke in a blend mode is the stroke alone laid over the layer as it was, in the
    /// mode: the same, pixel for pixel, as painting it on its own layer and merging down.
    #[test]
    fn a_brush_blend_mode_lays_the_stroke_over_the_layer_in_the_mode() {
        for mode in [
            Blend::Multiply,
            Blend::Color,
            Blend::Screen,
            Blend::Difference,
        ] {
            let mut under = Painter::new(200, 100);
            red_band(&mut under);
            let mut alone = Painter::new(200, 100);
            blue_stroke(&mut alone);
            let mut p = Painter::new(200, 100);
            red_band(&mut p);
            p.set_paint_blend(mode);
            assert_eq!(p.paint_blend(), mode);
            blue_stroke(&mut p);
            let (u, a, got) = (tiles_of(&under), tiles_of(&alone), tiles_of(&p));
            let mut keys: Vec<_> = u.keys().chain(a.keys()).copied().collect();
            keys.sort();
            keys.dedup();
            let mut changed = 0;
            for k in keys {
                let ut = u.get(&k).cloned().unwrap_or_else(empty_tile);
                let at = a.get(&k).cloned().unwrap_or_else(empty_tile);
                let gt = got.get(&k).cloned().unwrap_or_else(empty_tile);
                for y in 0..TILE_SIZE {
                    for x in 0..TILE_SIZE {
                        let want = if at[y][x][3] == 0 {
                            ut[y][x]
                        } else {
                            merge_pixel(ut[y][x], at[y][x], 1.0, mode)
                        };
                        assert_eq!(gt[y][x], want, "{mode:?} at tile {k:?} ({x}, {y})");
                        changed += (want != ut[y][x]) as u32;
                    }
                }
            }
            assert!(changed > 100, "{mode:?} changed the layer");
        }
    }

    /// Color on a red band: the band turns blue-ish but stays as light as it was; off the
    /// band (nothing under it) it's plain paint. One undo step takes it all back.
    #[test]
    fn a_color_stroke_recolours_and_undoes_in_one_step() {
        let mut p = Painter::new(200, 100);
        red_band(&mut p);
        let before = p.layer_rgba(p.layers[0].id);
        p.set_paint_blend(Blend::Color);
        blue_stroke(&mut p);
        let id = p.layers[0].id;
        let now = p.layer_rgba(id);
        let px = |v: &[u8], x: usize, y: usize| {
            let i = (y * 200 + x) * 4;
            [v[i], v[i + 1], v[i + 2], v[i + 3]]
        };
        let on = px(&now, 100, 50);
        assert!(on[2] > on[0], "blue now: {on:?}");
        assert_eq!(on[3], 255);
        let off = px(&now, 100, 10);
        assert!(
            off[3] > 200 && off[2] > 200,
            "plain paint off the band: {off:?}"
        );
        assert!(p.undo());
        assert_eq!(p.layer_rgba(id), before, "one undo step");
    }

    /// S18-T13: a glaze at 50% stays an even 50% where the stroke crosses itself (it's
    /// painted whole, then laid over at its opacity); a build-up stroke darkens there.
    #[test]
    fn a_glaze_stays_even_where_it_crosses_itself() {
        let cross = |glaze: Option<f32>| {
            let mut p = Painter::new(120, 120);
            let id = p.layers[0].id;
            p.set_glaze(glaze);
            let mut b = pen();
            if glaze.is_none() {
                b.get_mut(BrushSetting::Opaque).base_value = 0.5;
            }
            p.begin_stroke();
            // across, back down, then across again over the first pass
            for i in 0..=40 {
                p.stroke_to(&b, 20.0 + i as f32 * 2.0, 60.0, 1.0, 0.0, 0.0, 0.01);
            }
            for i in 0..=20 {
                p.stroke_to(
                    &b,
                    100.0 - i as f32 * 2.0,
                    60.0 + i as f32 * 2.0,
                    1.0,
                    0.0,
                    0.0,
                    0.01,
                );
            }
            for i in 0..=40 {
                p.stroke_to(&b, 60.0, 100.0 - i as f32 * 2.0, 1.0, 0.0, 0.0, 0.01);
            }
            p.end_stroke(&b);
            let v = p.layer_rgba(id);
            let a = |x: usize, y: usize| v[(y * 120 + x) * 4 + 3];
            (a(30, 60), a(60, 60))
        };
        let (once, crossed) = cross(Some(0.5));
        assert!((120..=135).contains(&once), "half: {once}");
        assert_eq!(once, crossed, "no darker where it crosses");
        let (b_once, b_crossed) = cross(None);
        assert!(
            b_crossed > crossed + 30 && b_crossed >= b_once,
            "build-up darkens: {b_once} → {b_crossed}"
        );
    }

    /// S18-T22: speed is measured on screen: the same hand speed at 4× zoom (a quarter as
    /// fast across the canvas) paints as it does at 1×; a speed → opacity brush fades fast.
    #[test]
    fn speed_is_measured_on_screen() {
        use hokusai::{BrushInput, InputMapping};
        let mut b = pen();
        b.get_mut(BrushSetting::Opaque).inputs = vec![InputMapping {
            input: BrushInput::Speed1,
            points: vec![(0.0, 0.0), (1.5, -1.0)],
        }];
        let run = |zoom: f32, step: f32| {
            let mut p = Painter::new(400, 100);
            let id = p.layers[0].id;
            p.set_feel(Feel {
                view_zoom: zoom,
                ..Feel::default()
            });
            p.begin_stroke();
            for i in 0..=60 {
                p.stroke_to(&b, 20.0 + i as f32 * step, 50.0, 1.0, 0.0, 0.0, 0.01);
            }
            p.end_stroke(&b);
            let v = p.layer_rgba(id);
            let x = (20.0 + 40.0 * step) as usize;
            v[(50 * 400 + x) * 4 + 3]
        };
        let slow = run(1.0, 0.5);
        let fast = run(1.0, 5.0);
        assert!(
            fast as i32 + 60 < slow as i32,
            "faster is lighter: {slow} / {fast}"
        );
        // a quarter as fast on the canvas at 4× is the same on screen
        let zoomed = run(4.0, 1.25);
        assert!(
            zoomed.abs_diff(fast) <= 12,
            "same screen speed: {fast} / {zoomed}"
        );
        // (and not as it would be at 1×, that slow on the canvas)
        let unzoomed = run(1.0, 1.25);
        assert!(
            unzoomed as i32 > zoomed as i32 + 60,
            "{unzoomed} / {zoomed}"
        );
    }

    /// S18-T21: the pen's twist turns a flat tip.
    #[test]
    fn the_pen_twist_turns_a_flat_tip() {
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 3.0; // 20 px
        b.get_mut(BrushSetting::EllipticalDabRatio).base_value = 6.0;
        b.get_mut(BrushSetting::EllipticalDabAngle).base_value = 0.0;
        let spread = |barrel: f32| {
            let mut p = Painter::new(120, 120);
            let id = p.layers[0].id;
            p.set_feel(Feel {
                barrel,
                ..Feel::default()
            });
            // (a short stroke across: the tip's height is the line's)
            p.begin_stroke();
            for i in 0..=20 {
                p.stroke_to(&b, 40.0 + i as f32 * 2.0, 60.0, 1.0, 0.0, 0.0, 0.01);
            }
            p.end_stroke(&b);
            let v = p.layer_rgba(id);
            (0..120).filter(|&y| v[(y * 120 + 60) * 4 + 3] > 60).count()
        };
        let (flat, upright) = (spread(0.0), spread(90.0));
        assert!(
            flat > 0 && upright > 3 * flat,
            "twisted upright: {flat} → {upright}"
        );
    }

    /// S18-T19: pressure blends the dabs to the second colour.
    #[test]
    fn pressure_blends_to_the_second_colour() {
        let mut b = pen();
        set_brush_rgb(&mut b, 230, 30, 30);
        let mut p = Painter::new(300, 60);
        let id = p.layers[0].id;
        p.set_feel(Feel {
            mix_to: Some([0.1, 0.2, 0.95]),
            mix_by_pressure: 1.0,
            ..Feel::default()
        });
        p.begin_stroke();
        for i in 0..=50 {
            p.stroke_to(
                &b,
                20.0 + i as f32 * 5.0,
                30.0,
                i as f32 / 50.0,
                0.0,
                0.0,
                0.01,
            );
        }
        p.end_stroke(&b);
        let v = p.layer_rgba(id);
        let px = |x: usize| {
            let i = (30 * 300 + x) * 4;
            [v[i], v[i + 1], v[i + 2]]
        };
        let (light, hard) = (px(40), px(260));
        assert!(light[0] > light[2], "light: the colour: {light:?}");
        assert!(hard[2] > hard[0] + 100, "hard: the second colour: {hard:?}");
    }

    /// S18-T24: a dual brush paints a whole second brush (its own spacing and size) along
    /// the same points and lands only where they combine: multiplied, the stroke shows the
    /// second brush's gaps; subtracted, the second brush cuts it away.
    #[test]
    fn a_dual_brush_combines_a_second_brush_along_the_stroke() {
        let main = {
            let mut b = pen();
            b.get_mut(BrushSetting::Radius).base_value = 2.5; // 12 px
            b
        };
        // the second: small dabs, far apart (its own spacing)
        let second = {
            let mut b = pen();
            b.get_mut(BrushSetting::Radius).base_value = 1.0;
            b.get_mut(BrushSetting::DabsPerActualRadius).base_value = 0.15;
            b.get_mut(BrushSetting::DabsPerBasicRadius).base_value = 0.0;
            b
        };
        let run = |dual: Option<DualMode>| {
            let mut p = Painter::new(300, 60);
            let id = p.layers[0].id;
            p.set_dual_brush(dual.map(|m| (second.clone(), m)));
            p.begin_stroke();
            for i in 0..=100 {
                p.stroke_to(&main, 30.0 + i as f32 * 2.4, 30.0, 1.0, 0.0, 0.0, 0.01);
            }
            p.end_stroke(&main);
            let v = p.layer_rgba(id);
            (40..260)
                .filter(|&x| v[(30 * 300 + x) * 4 + 3] > 128)
                .count()
        };
        let whole = run(None);
        let multiplied = run(Some(DualMode::Multiply));
        let cut = run(Some(DualMode::Subtract));
        assert!(whole > 200, "a plain stroke: {whole}");
        assert!(
            multiplied > 10 && multiplied < whole / 2,
            "the second's gaps: {multiplied}"
        );
        assert!(cut > whole / 2 && cut < whole, "cut away: {cut}");
    }

    /// Alpha lock: the mode recolours the band and paints nothing off it.
    #[test]
    fn a_blend_stroke_on_an_alpha_locked_layer_keeps_its_alpha() {
        let mut p = Painter::new(200, 100);
        red_band(&mut p);
        let id = p.layers[0].id;
        let before = p.layer_rgba(id);
        let mut props = p.layers[0].props.clone();
        props.alpha_lock = true;
        p.set_layer_props(id, props, false);
        p.set_paint_blend(Blend::Multiply);
        blue_stroke(&mut p);
        let now = p.layer_rgba(id);
        let mut darker = 0;
        for i in (0..now.len()).step_by(4) {
            assert_eq!(now[i + 3], before[i + 3], "alpha kept at {}", i / 4);
            darker += (now[i] < before[i]) as u32;
        }
        assert!(darker > 50, "multiplied on the band");
    }

    /// Cancelling a blend stroke (a pinch) leaves the layer as it was; Normal, the eraser
    /// and a mask paint as ever.
    #[test]
    fn a_blend_stroke_cancels_and_is_left_out_where_it_doesnt_apply() {
        let mut p = Painter::new(200, 100);
        red_band(&mut p);
        let id = p.layers[0].id;
        let before = p.layer_rgba(id);
        p.set_paint_blend(Blend::Hue);
        let mut b = pen();
        set_brush_rgb(&mut b, 40, 90, 230);
        p.begin_stroke();
        for i in 0..=10 {
            p.stroke_to(&b, 100.0, 30.0 + i as f32 * 4.0, 1.0, 0.0, 0.0, 0.01);
        }
        assert_ne!(p.layer_rgba(id), before, "shown while drawn");
        p.cancel_stroke();
        assert_eq!(p.layer_rgba(id), before);
        assert!(p.layers[0].surface.blend.is_none());
        // the eraser erases, mode or not
        let mut e = pen();
        e.get_mut(BrushSetting::Eraser).base_value = 1.0;
        line(&mut p, &e, 50.0);
        let now = p.layer_rgba(id);
        assert_eq!(now[(50 * 200 + 60) * 4 + 3], 0, "erased");
        assert!(!p.blend_stroke);
    }

    #[test]
    fn masks_and_adjustment_layers_travel_without_undo_steps() {
        let mut p = Painter::new(200, 100);
        let a = p.layers[0].id;
        assert!(p.mask_tiles_packed(a).is_empty(), "no mask yet");
        // a mask with a painted tile, from elsewhere
        let mut other = Painter::new(200, 100);
        let b = other.layers[0].id;
        other.add_mask(b);
        other.set_active_layer(b);
        other.set_mask_editing(b, true);
        let mut pen = pen();
        line(&mut other, &pen, 50.0);
        let packed = other.mask_tiles_packed(b);
        assert!(packed.len() > 4, "the mask has tiles");
        let undo = p.undo.len();
        assert!(p.put_mask_tiles(a, &packed));
        // (tiles come out in any order: compare them by place)
        let by_place = |b: &[u8]| {
            let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
            let mut m: Vec<&[u8]> = (0..n)
                .map(|i| &b[4 + i * (8 + 64 * 64 * 4)..4 + (i + 1) * (8 + 64 * 64 * 4)])
                .collect();
            m.sort();
            m.concat()
        };
        assert_eq!(
            by_place(&p.mask_tiles_packed(a)),
            by_place(&packed),
            "the same mask here"
        );
        assert_eq!(p.undo.len(), undo, "no undo step");
        assert!(p.put_mask_tiles(a, &[]));
        assert!(p.mask_tiles_packed(a).is_empty(), "gone again");
        assert!(
            !p.put_mask_tiles(a, &[1, 2, 3, 4, 5]),
            "bytes that don't add up"
        );

        let id = p.add_adjustment_layer_silent("Warm", adjust::ColourAdjust::default(), "{}");
        assert!(id > 0);
        assert_eq!(p.layers.last().unwrap().id, id, "on top");
        assert_eq!(p.undo.len(), undo, "no undo step");
        assert!(p.set_adjustment_silent(id, adjust::ColourAdjust::default(), r#"{"hue":10}"#));
        assert_eq!(p.layers.last().unwrap().props.adjust_spec, r#"{"hue":10}"#);
        assert!(
            !p.set_adjustment_silent(a, adjust::ColourAdjust::default(), "{}"),
            "not one"
        );
        pen.get_mut(BrushSetting::Radius).base_value = 1.0;
    }

    /// Snap to ink's read of a layer: its coverage in a box (across tiles, off the canvas
    /// too), and during a stroke the layer as it was before it.
    #[test]
    fn coverage_before_the_stroke_in_a_box() {
        let mut p = Painter::new(200, 100);
        let b = pen();
        let id = p.layers[0].id;
        line(&mut p, &b, 50.0);
        let rgba = p.layer_rgba(id);
        let a = |x: i32, y: i32| rgba[(y as usize * 200 + x as usize) * 4 + 3];
        // a box over the tile edge at x = 64 and off the canvas's top and left
        let (x0, y0, x1, y1) = (-5, -3, 140, 60);
        let w = (x1 - x0) as usize;
        let got = p.alpha_before_stroke(id, x0, y0, x1, y1);
        assert_eq!(got.len(), w * (y1 - y0) as usize);
        for y in y0..y1 {
            for x in x0..x1 {
                let g = got[(y - y0) as usize * w + (x - x0) as usize];
                if x < 0 || y < 0 {
                    assert_eq!(g, 0, "off the canvas at ({x}, {y})");
                } else {
                    assert!(g.abs_diff(a(x, y)) <= 1, "({x}, {y}): {g} vs {}", a(x, y));
                }
            }
        }
        assert!(got.iter().any(|&g| g > 200), "the line is in it");
        // a box wholly off the canvas, and an empty one
        assert!(
            p.alpha_before_stroke(id, 300, 300, 310, 310)
                .iter()
                .all(|&g| g == 0)
        );
        assert!(p.alpha_before_stroke(id, 10, 10, 5, 5).is_empty());
        // a stroke under way across the line: read as it was before it
        p.begin_stroke();
        for i in 0..=20 {
            p.stroke_to(&b, 100.0, 20.0 + i as f32 * 3.0, 1.0, 0.0, 0.0, 0.01);
        }
        assert!(
            p.layer_rgba(id)[(30 * 200 + 100) * 4 + 3] > 200,
            "it paints"
        );
        // (the line is about 15 px thick: y 43 to 57)
        let mid = p.alpha_before_stroke(id, 95, 25, 105, 38);
        assert!(mid.iter().all(|&g| g == 0), "not the stroke's own paint");
        let on = p.alpha_before_stroke(id, 95, 48, 105, 53);
        assert!(on.iter().any(|&g| g > 200), "the line under it still");
        p.end_stroke(&b);
        assert!(
            p.alpha_before_stroke(id, 95, 25, 105, 38)
                .iter()
                .any(|&g| g > 200)
        );
        assert!(
            p.alpha_before_stroke(999, 0, 0, 4, 4)
                .iter()
                .all(|&g| g == 0),
            "no layer"
        );
    }

    #[test]
    fn shared_layers_move_and_go_without_undo_steps() {
        let mut p = Painter::new(200, 100);
        let b = pen();
        let first = p.layers[0].id;
        let a = p.add_layer("A");
        let c = p.add_layer("C");
        line(&mut p, &b, 50.0);
        let undo_before = p.undo.len();
        assert!(p.move_layer_silent(c, 0));
        assert_eq!(p.layers[0].id, c);
        assert_eq!(p.undo.len(), undo_before, "no undo step");
        assert!(!p.move_layer_silent(c, 0), "already there");
        p.set_active_layer(a);
        assert!(p.remove_layer_silent(a));
        assert!(p.index_of(a).is_none());
        assert_ne!(p.active, a, "another layer is active");
        assert!(p.index_of(first).is_some());
        // the last layer can't go
        assert!(p.remove_layer_silent(first));
        assert!(!p.remove_layer_silent(c));
    }

    /// a fat line for texture tests (radius ≈ 12 px)
    fn fat_line(p: &mut Painter, y: f32) {
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 2.5;
        line(p, &b, y);
    }

    #[test]
    fn grain_leaves_gaps_in_the_paint() {
        let mut plain = Painter::new(256, 128);
        fat_line(&mut plain, 60.0);
        plain.flush();
        let mut grainy = Painter::new(256, 128);
        // stripes: 2 px painted, 2 px bare
        let tex: Vec<u8> = (0..16).map(|i| if i % 4 < 2 { 255 } else { 0 }).collect();
        assert!(grainy.set_texture(7, 4, 4, tex));
        grainy.set_dab_style(7, 1.0, 1.0, 0, 0, 0.0, 0.0, 1);
        fat_line(&mut grainy, 60.0);
        grainy.flush();
        let (a, b) = (dark_pixels(&plain), dark_pixels(&grainy));
        assert!(b * 10 < a * 7 && b > 0, "grain thins the line: {a} → {b}");
        // the bare columns stay paper-white in the middle of the line
        assert!(px(&grainy, 102, 60)[0] > 200 || px(&grainy, 103, 60)[0] > 200);
        // the style is per stroke: undo and the plain style again paint solid
        grainy.set_dab_style(0, 1.0, 0.0, 0, 0, 0.0, 0.0, 1);
        grainy.undo();
        fat_line(&mut grainy, 60.0);
        grainy.flush();
        assert_eq!(dark_pixels(&grainy), a);
    }

    #[test]
    fn a_tip_picture_shapes_each_dab() {
        let mut p = Painter::new(128, 128);
        // the top half of the tip is painted, the bottom half bare
        let n = 16;
        let tex: Vec<u8> = (0..n * n)
            .map(|i| if i / n < 8 { 255 } else { 0 })
            .collect();
        p.set_texture(1, n as u32, n as u32, tex);
        p.set_dab_style(0, 1.0, 0.0, 1, 0, 0.0, 0.0, 1);
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 2.5;
        p.begin_stroke();
        for i in 0..=20 {
            p.stroke_to(&b, 20.0 + i as f32 * 4.0, 64.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&b);
        p.flush();
        assert!(px(&p, 60, 58)[0] < 100, "above the line: painted");
        assert!(px(&p, 60, 70)[0] > 200, "below: bare");
    }

    #[test]
    fn adjustment_layers_change_whats_below_and_undo_in_one_step() {
        let mut p = Painter::new(128, 64);
        let mut red = pen();
        set_brush_rgb(&mut red, 220, 0, 0);
        line(&mut p, &red, 30.0);
        p.flush();
        assert!(px(&p, 60, 30)[0] > 150);
        let id = p.add_adjustment_layer(
            "Hue",
            adjust::ColourAdjust {
                hue: 120.0,
                ..Default::default()
            },
            "{}",
        );
        assert!(id > 0);
        p.flush();
        let c = px(&p, 60, 30);
        assert!(c[1] > c[0] + 60, "red looks green: {c:?}");
        assert!(p.layers_json().contains(r#""adjust":"{}""#));
        // live changes, then one undo step back to the first setting
        for h in [60.0, 240.0] {
            p.adjustment_preview(
                id,
                adjust::ColourAdjust {
                    hue: h,
                    ..Default::default()
                },
                "{\"h\":1}",
            );
        }
        assert!(p.adjustment_commit());
        p.flush();
        let c = px(&p, 60, 30);
        assert!(c[2] > c[0] + 60, "blue now: {c:?}");
        p.undo();
        p.flush();
        let c = px(&p, 60, 30);
        assert!(c[1] > c[0] + 60, "green again: {c:?}");
        // no painting on it except on its mask
        assert!(p.begin_stroke(), "paints on the mask");
        p.cancel_stroke();
        // merging it down bakes the change into the layer below
        assert!(p.merge_down(id));
        p.flush();
        let c = px(&p, 60, 30);
        assert!(c[1] > c[0] + 60, "still green, now in the pixels: {c:?}");
        assert_eq!(p.layers().len(), 1);
        p.undo();
        p.flush();
        assert_eq!(p.layers().len(), 2);
    }

    #[test]
    fn canvas_crop_extend_and_scale_are_undoable() {
        let mut p = Painter::new(200, 100);
        line(&mut p, &pen(), 50.0); // x 20 … 180
        p.flush();
        let dark = dark_pixels(&p);
        // crop the left 100 px off
        assert!(p.resize_canvas(100, 100, -100, 0, false, &[]));
        p.flush();
        assert_eq!((p.width(), p.height()), (100, 100));
        assert_eq!(p.rgba().len(), 100 * 100 * 4);
        assert!(
            px(&p, 50, 50)[0] < 100,
            "the line's right part is still there"
        );
        assert!(dark_pixels(&p) < dark);
        p.undo();
        p.flush();
        assert_eq!((p.width(), p.height()), (200, 100));
        assert_eq!(dark_pixels(&p), dark);
        p.redo();
        p.undo();
        // scale to half size: about half the ink
        assert!(p.resize_canvas(100, 50, 0, 0, true, &[]));
        p.flush();
        assert!(px(&p, 50, 25)[0] < 160, "{:?}", px(&p, 50, 25));
        let half = dark_pixels(&p);
        assert!(half > 0 && half < dark, "{half} vs {dark}");
        // more room: moves the drawing over
        p.undo();
        assert!(p.resize_canvas(300, 100, 50, 0, false, &[]));
        p.flush();
        assert!(px(&p, 120, 50)[0] < 100 && px(&p, 30, 50)[0] > 200);
    }

    #[test]
    fn colour_range_selects_unconnected_areas() {
        let mut p = Painter::new(200, 100);
        line(&mut p, &pen(), 20.0);
        line(&mut p, &pen(), 80.0);
        p.flush();
        assert!(p.select_colour_range(60, 20, 0.2, true, 0));
        let m = p.selection_mask();
        assert!(m[80 * 200 + 60] > 0, "the other line too");
        assert_eq!(m[50 * 200 + 60], 0, "not the paper");
        p.deselect();
        assert!(p.select_wand(60, 20, 0.2, true, 0));
        assert_eq!(
            p.selection_mask()[80 * 200 + 60],
            0,
            "the wand only takes what's joined"
        );
    }

    fn dark_pixels(p: &Painter) -> usize {
        p.rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 128)
            .count()
    }

    #[test]
    fn stroke_paints_and_flush_reports_rect() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 50.0);
        let r = p.flush().expect("something changed");
        assert!(r.w > 0 && r.h > 0 && r.x + r.w <= 256 && r.y + r.h <= 128);
        assert!(dark_pixels(&p) > 100, "the line should be visible");
        assert!(p.flush().is_none(), "second flush has nothing new");
    }

    #[test]
    fn undo_redo_round_trip() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 30.0);
        p.flush();
        let one = dark_pixels(&p);
        line(&mut p, &b, 90.0);
        p.flush();
        let two = dark_pixels(&p);
        assert!(two > one);

        assert!(p.undo());
        p.flush();
        assert_eq!(dark_pixels(&p), one);
        assert!(p.redo());
        p.flush();
        assert_eq!(dark_pixels(&p), two);
        assert!(p.undo() && p.undo());
        p.flush();
        assert_eq!(dark_pixels(&p), 0);
        assert!(!p.can_undo());
    }

    #[test]
    fn clear_is_undoable_and_new_stroke_drops_redo() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 60.0);
        p.flush();
        let before = dark_pixels(&p);
        p.clear();
        p.flush();
        assert!(p.is_blank());
        assert_eq!(dark_pixels(&p), 0);
        p.undo();
        p.flush();
        assert_eq!(dark_pixels(&p), before);
        p.undo();
        assert!(p.can_redo());
        line(&mut p, &b, 20.0);
        assert!(!p.can_redo());
    }

    #[test]
    fn eraser_removes_paint() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 60.0);
        p.flush();
        let before = dark_pixels(&p);
        let mut e = pen();
        e.get_mut(BrushSetting::Eraser).base_value = 1.0;
        e.get_mut(BrushSetting::Radius).base_value = 3.0;
        line(&mut p, &e, 60.0);
        p.flush();
        assert!(dark_pixels(&p) < before / 4);
    }

    #[test]
    fn undo_limit_is_respected() {
        let mut p = Painter::new(128, 64);
        let b = pen();
        for i in 0..(UNDO_LIMIT + 5) {
            line(&mut p, &b, (i % 50) as f32 + 5.0);
        }
        let mut n = 0;
        while p.undo() {
            n += 1;
        }
        assert_eq!(n, UNDO_LIMIT);
    }

    #[test]
    fn undo_limit_can_be_changed() {
        let mut p = Painter::new(128, 64);
        let b = pen();
        p.set_undo_limit(12);
        for i in 0..20 {
            line(&mut p, &b, i as f32 + 5.0);
        }
        // fewer: the oldest go now
        p.set_undo_limit(10);
        let mut n = 0;
        while p.undo() {
            n += 1;
        }
        assert_eq!(n, 10);
        // out of range: clamped
        p.set_undo_limit(1);
        assert_eq!(p.undo_limit(), 10);
        p.set_undo_limit(100_000);
        assert_eq!(p.undo_limit(), 500);
    }

    // ---- drawings (animation cels) ----

    /// dark pixels in rows y0..y1
    fn dark_rows(p: &Painter, y0: u32, y1: u32) -> usize {
        let w = p.width() as usize;
        p.rgba()[y0 as usize * w * 4..y1 as usize * w * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 128)
            .count()
    }

    #[test]
    fn frames_swap_drawings_without_losing_them() {
        let mut p = Painter::new(256, 128);
        let layer = p.active_layer();
        let b = pen();
        line(&mut p, &b, 30.0); // frame 1: a line at the top
        let first = p.layer_drawing(layer);
        assert_ne!(first, 0, "drawing on an empty cel starts a drawing");
        p.flush();
        let top = dark_rows(&p, 20, 40);
        assert!(top > 50);
        // frame 2: an empty cel, then a line at the bottom
        assert!(p.show_drawings(&[layer, 0]));
        p.flush();
        assert_eq!(dark_pixels(&p), 0);
        line(&mut p, &b, 100.0);
        let second = p.layer_drawing(layer);
        assert!(second != 0 && second != first);
        p.flush();
        assert_eq!(dark_rows(&p, 20, 40), 0);
        // back to frame 1: its line, not frame 2's
        assert!(p.show_drawings(&[layer, first]));
        p.flush();
        assert_eq!(dark_rows(&p, 20, 40), top);
        assert_eq!(dark_rows(&p, 90, 110), 0);
        assert!(p.drawing_rgba(second).chunks(4).any(|px| px[3] > 0));
        assert!(!p.drawing_empty(second) && p.drawing_empty(999));
    }

    #[test]
    fn undo_changes_the_drawing_it_was_made_on() {
        let mut p = Painter::new(256, 128);
        let layer = p.active_layer();
        let b = pen();
        line(&mut p, &b, 30.0);
        let first = p.layer_drawing(layer);
        p.show_drawings(&[layer, 0]);
        line(&mut p, &b, 100.0);
        let second = p.layer_drawing(layer);
        assert_eq!(p.undo_drawing(), second);
        p.undo();
        assert_eq!(p.undo_drawing(), first, "the next undo is frame 1's stroke");
        // undoing it while frame 2 shows: frame 2 stays as it is, frame 1 loses its line
        p.undo();
        assert!(p.drawing_empty(first));
        assert_eq!(p.redo_drawing(), first);
        p.redo();
        assert!(!p.drawing_empty(first));
        p.show_drawings(&[layer, first]);
        p.flush();
        assert!(dark_rows(&p, 20, 40) > 50);
    }

    /// the rows (y) a drawing has paint on, wherever it is
    fn ink_rows(p: &Painter, drawing: u32) -> Option<(u32, u32)> {
        let w = p.width() as usize;
        let rgba = p.drawing_rgba(drawing);
        let rows: Vec<u32> = rgba
            .chunks(w * 4)
            .enumerate()
            .filter(|(_, r)| r.chunks(4).any(|px| px[3] > 100))
            .map(|(y, _)| y as u32)
            .collect();
        Some((*rows.first()?, *rows.last()?))
    }

    #[test]
    fn a_16_bit_frame_is_the_8_bit_one_unrounded() {
        let mut p = Painter::new(130, 70);
        let rgba: Vec<u8> = (0..130 * 70)
            .flat_map(|i| {
                [
                    (i % 130 * 2) as u8,
                    40,
                    200,
                    if i % 7 == 0 { 128 } else { 255 },
                ]
            })
            .collect();
        p.add_image_layer("Ramp", &rgba);
        p.flush();
        let pairs: Vec<u32> = p
            .layers()
            .iter()
            .flat_map(|l| [l.id, p.layer_drawing(l.id)])
            .collect();
        let eight = p.render_frame(&pairs, 1, &[]);
        let sixteen = p.render_frame16(&pairs, &[], &[]);
        assert_eq!(sixteen.len(), eight.len() * 2);
        for (a, b) in eight
            .as_chunks::<4>()
            .0
            .iter()
            .zip(sixteen.as_chunks::<8>().0)
        {
            for c in 0..4 {
                let v = u16::from_le_bytes([b[c * 2], b[c * 2 + 1]]);
                let r = ((v as u32 * 255 + 32767) / 65535) as u8;
                assert!(r.abs_diff(a[c]) <= 1, "{a:?} {v}");
            }
        }
    }

    #[test]
    fn sixteen_bit_tiles_keep_what_eight_bits_lose() {
        let ts = TILE_SIZE;
        // a dark, smooth ramp: 8 bits make steps of it, 16 don't
        let mut src = vec![0u8; ts * ts * 8];
        for (k, px) in src.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let v = (k as u32 * 3) as u16 + 500;
            for (c, x) in [v, v, v, 65535].into_iter().enumerate() {
                px[c * 2..c * 2 + 2].copy_from_slice(&x.to_le_bytes());
            }
        }
        let t = decode_tile16(&src).unwrap();
        let mut back = vec![0u8; ts * ts * 8];
        assert!(encode_tile16(&t, &mut back));
        let mut worst = 0u16;
        let mut levels = std::collections::BTreeSet::new();
        for (a, b) in src.as_chunks::<8>().0.iter().zip(back.as_chunks::<8>().0) {
            let (a, b) = (
                u16::from_le_bytes([a[0], a[1]]),
                u16::from_le_bytes([b[0], b[1]]),
            );
            worst = worst.max(a.abs_diff(b));
            levels.insert(b);
        }
        // within the engine's own precision in the darks (15-bit light)
        assert!(worst <= 40, "{worst}");
        // many more distinct levels than 8 bits would keep (the ramp spans ~48 of them)
        assert!(levels.len() > 1000, "{}", levels.len());
        let mut eight = vec![0u8; ts * ts * 4];
        encode_tile(&t, &mut eight);
        let e: std::collections::BTreeSet<u8> = eight.chunks(4).map(|p| p[0]).collect();
        assert!(e.len() < 60, "{}", e.len());
        // a painter gives the same 16-bit pixels for a drawing as its tiles
        assert!(decode_tile16(&[0u8; 8]).is_none());
        assert!(decode_tile16(&vec![0u8; ts * ts * 8]).is_none());
    }

    #[test]
    fn filling_a_filled_area_again_changes_its_colour() {
        let mut p = Painter::new(64, 64);
        let at = |p: &mut Painter| {
            p.flush();
            let i = (32 * 64 + 32) * 4;
            [p.rgba()[i], p.rgba()[i + 1], p.rgba()[i + 2]]
        };
        assert!(p.fill(32, 32, [200, 30, 20], 1.0, 0.12, false, 2, 3));
        assert_eq!(at(&mut p), [200, 30, 20]);
        assert!(p.fill(32, 32, [20, 30, 200], 1.0, 0.12, false, 2, 3));
        assert_eq!(at(&mut p), [20, 30, 200]);
    }

    #[test]
    fn colours_convert_every_frame_keep_the_look_and_undo_in_one_step() {
        use colour::{Converter, Space};
        let mut p = Painter::new(128, 64);
        // a picture layer of one saturated colour (sRGB numbers), and a second frame
        let rgba = [200u8, 40, 30, 255].repeat(128 * 64);
        let layer = p.add_image_layer("Red", &rgba);
        assert_ne!(layer, 0);
        let at = |p: &mut Painter| {
            p.flush();
            let i = (32 * 128 + 64) * 4;
            [p.rgba()[i], p.rgba()[i + 1], p.rgba()[i + 2]]
        };
        let before = at(&mut p);
        assert!(p.convert_colours(Space::DisplayP3));
        assert_eq!(p.space(), Space::DisplayP3);
        assert!(!p.convert_colours(Space::DisplayP3));
        let now = at(&mut p);
        let want = Converter::new(Space::Srgb, Space::DisplayP3).rgb8(before);
        assert!(
            now.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1),
            "{now:?} {want:?}"
        );
        assert_eq!(p.history_steps().0.last().unwrap().0, "Colours");
        let first = p.layer_drawing(layer);
        assert_ne!(first, 0);
        // back: the same colour again (to within a level)
        assert!(p.convert_colours(Space::Srgb));
        let back = at(&mut p);
        assert!(
            back.iter().zip(before).all(|(a, b)| a.abs_diff(b) <= 1),
            "{back:?}"
        );
        p.undo();
        assert_eq!(p.space(), Space::DisplayP3);
        p.undo();
        assert_eq!(p.space(), Space::Srgb);
        assert_eq!(at(&mut p), before);
        p.redo();
        assert_eq!(p.space(), Space::DisplayP3);
        // a space said in between (not a step) doesn't confuse undo and redo
        p.set_space(Space::Srgb);
        p.undo();
        assert_eq!(p.space(), Space::Srgb);
        p.set_space(Space::DisplayP3);
        p.redo();
        assert_eq!(p.space(), Space::DisplayP3);
        p.undo();
        // a copy for a frame store, not an undo step
        let steps = p.history_steps().0.len();
        assert!(p.convert_drawing_into(
            first,
            999,
            Painter::space_matrix(Space::Srgb, Space::DisplayP3)
        ));
        assert_eq!(p.history_steps().0.len(), steps);
        assert!(!p.convert_drawing_into(first, first, [[1.0, 0.0, 0.0]; 3]));
    }

    #[test]
    fn canvas_size_changes_every_frame_and_undoes_in_one_step() {
        let mut p = Painter::new(256, 128);
        let layer = p.active_layer();
        let b = pen();
        line(&mut p, &b, 30.0);
        let first = p.layer_drawing(layer);
        p.show_drawings(&[layer, 0]);
        line(&mut p, &b, 100.0);
        let second = p.layer_drawing(layer);
        let (a0, b0) = (ink_rows(&p, first).unwrap(), ink_rows(&p, second).unwrap());
        // more room, 64 px on every side: both frames move down and right by 64
        assert!(p.canvas_step_drawings(false).is_empty());
        assert!(p.resize_canvas(384, 256, 64, 64, false, &[]));
        assert_eq!((p.width(), p.height()), (384, 256));
        let mut step = p.canvas_step_drawings(false);
        step.sort();
        assert_eq!(step, vec![first, second]);
        assert_eq!(ink_rows(&p, first), Some((a0.0 + 64, a0.1 + 64)));
        assert_eq!(ink_rows(&p, second), Some((b0.0 + 64, b0.1 + 64)));
        // another frame shows before the undo: the drawings still go back by id
        p.show_drawings(&[layer, first]);
        p.undo();
        assert_eq!((p.width(), p.height()), (256, 128));
        assert_eq!(ink_rows(&p, first), Some(a0));
        assert_eq!(ink_rows(&p, second), Some(b0));
        assert_eq!(p.canvas_step_drawings(true).len(), 2);
        p.redo();
        assert_eq!(ink_rows(&p, second), Some((b0.0 + 64, b0.1 + 64)));
        p.undo();
        // scaled to half: the ink at half the height
        assert!(p.resize_canvas(128, 64, 0, 0, true, &[]));
        let (s0, s1) = ink_rows(&p, second).unwrap();
        assert!(s0.abs_diff(b0.0 / 2) <= 2 && s1.abs_diff(b0.1 / 2) <= 2);
        p.undo();
        assert_eq!(ink_rows(&p, second), Some(b0));
    }

    /// (the old way, sample by sample through the tile map: the reference)
    /// `t` (on an `ow`×`oh` canvas) resized to fill `w`×`h`: each new pixel
    /// averages a few samples over its footprint (premultiplied, so edges stay clean).
    fn scale_tiles_by_lookup(t: &TileMap, ow: u32, oh: u32, w: u32, h: u32) -> TileMap {
        let ts = TILE_SIZE as i64;
        let (sx, sy) = (ow as f32 / w as f32, oh as f32 / h as f32);
        let get = |x: i64, y: i64| -> [f32; 4] {
            if x < 0 || y < 0 || x >= ow as i64 || y >= oh as i64 {
                return [0.0; 4];
            }
            t.get(&((x / ts) as i32, (y / ts) as i32))
                .map_or([0.0; 4], |tile| {
                    tile[(y % ts) as usize][(x % ts) as usize].map(|v| v as f32)
                })
        };
        // bilinear at a source point (pixel centres at .5)
        let bil = |x: f32, y: f32| -> [f32; 4] {
            let (fx, fy) = (x - 0.5, y - 0.5);
            let (x0, y0) = (fx.floor(), fy.floor());
            let (ax, ay) = (fx - x0, fy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let (a, b, c, d) = (
                get(x0, y0),
                get(x0 + 1, y0),
                get(x0, y0 + 1),
                get(x0 + 1, y0 + 1),
            );
            [0, 1, 2, 3].map(|i| {
                (a[i] * (1.0 - ax) + b[i] * ax) * (1.0 - ay) + (c[i] * (1.0 - ax) + d[i] * ax) * ay
            })
        };
        let (nx, ny) = (
            (sx.ceil() as usize).clamp(1, 4),
            (sy.ceil() as usize).clamp(1, 4),
        );
        // the new tiles that can have paint: each old tile's area, scaled
        let mut keys = HashSet::new();
        for &(tx, ty) in t.keys() {
            let (x0, y0) = ((tx as i64 * ts) as f32 / sx, (ty as i64 * ts) as f32 / sy);
            let (x1, y1) = (
                ((tx as i64 + 1) * ts) as f32 / sx,
                ((ty as i64 + 1) * ts) as f32 / sy,
            );
            let k0 = (
                ((x0 - 2.0).max(0.0) as i64) / ts,
                ((y0 - 2.0).max(0.0) as i64) / ts,
            );
            let k1 = (
                ((x1 + 2.0).min(w as f32 - 1.0) as i64) / ts,
                ((y1 + 2.0).min(h as f32 - 1.0) as i64) / ts,
            );
            for ky in k0.1..=k1.1 {
                for kx in k0.0..=k1.0 {
                    keys.insert((kx as i32, ky as i32));
                }
            }
        }
        let mut out = TileMap::new();
        for (kx, ky) in keys {
            let mut tile = empty_tile();
            let mut any = false;
            for (py, row) in tile.iter_mut().enumerate() {
                for (px, p) in row.iter_mut().enumerate() {
                    let (x, y) = (kx as i64 * ts + px as i64, ky as i64 * ts + py as i64);
                    if x >= w as i64 || y >= h as i64 {
                        continue;
                    }
                    let mut acc = [0.0f32; 4];
                    for j in 0..ny {
                        for i in 0..nx {
                            let s = bil(
                                (x as f32 + (i as f32 + 0.5) / nx as f32) * sx,
                                (y as f32 + (j as f32 + 0.5) / ny as f32) * sy,
                            );
                            for c in 0..4 {
                                acc[c] += s[c];
                            }
                        }
                    }
                    let n = (nx * ny) as f32;
                    *p = acc.map(|v| (v / n).round().clamp(0.0, 32768.0) as u16);
                    any |= p[3] > 0;
                }
            }
            if any {
                out.insert((kx, ky), tile);
            }
        }
        out
    }

    #[test]
    fn scaling_tiles_through_a_window_matches_sampling_each_pixel() {
        // a few strokes across tile edges, on a canvas that isn't a whole number of tiles
        let mut p = Painter::new(300, 170);
        let b = pen();
        for y in [20.0, 63.0, 130.0] {
            line(&mut p, &b, y);
        }
        let d = p.layer_drawing(p.active_layer());
        let t = p.drawing_tiles(d).unwrap().clone();
        for (w, h) in [(150, 85), (450, 255), (97, 300), (300, 170), (611, 31)] {
            let a = scale_tiles(&t, 300, 170, w, h);
            let r = scale_tiles_by_lookup(&t, 300, 170, w, h);
            assert_eq!(a.len(), r.len(), "{w}×{h}");
            for (k, tile) in &r {
                assert!(a.get(k) == Some(tile), "{w}×{h} tile {k:?}");
            }
        }
    }

    #[test]
    fn putting_a_drawing_again_draws_only_the_tiles_it_changes() {
        let mut p = Painter::new(256, 640);
        let layer = p.active_layer();
        let b = pen();
        line(&mut p, &b, 30.0);
        let d = p.layer_drawing(layer);
        let one = p.drawing_tiles_packed(d);
        line(&mut p, &b, 500.0);
        let two = p.drawing_tiles_packed(d);
        let rows = ink_rows(&p, d);
        p.flush();
        // the same pixels again: nothing to draw
        assert!(p.put_drawing_tiles(d, &two));
        assert_eq!(p.flush(), None);
        // the second line gone: only its tiles
        assert!(p.put_drawing_tiles(d, &one));
        let r = p.flush().expect("the line's tiles");
        assert!(r.y >= 448, "{r:?}");
        // and back (as someone's next stroke comes: their whole drawing, one line more)
        assert!(p.put_drawing_tiles(d, &two));
        let r = p.flush().expect("the line's tiles");
        assert!(r.y >= 448, "the first line isn't drawn again: {r:?}");
        assert_eq!(ink_rows(&p, d), rows);
    }

    #[test]
    fn new_drawings_come_after_the_ones_kept_elsewhere() {
        let mut p = Painter::new(64, 64);
        let a = p.new_drawing();
        p.reserve_drawings(40);
        assert_eq!(p.new_drawing(), 41);
        p.reserve_drawings(a);
        assert_eq!(p.new_drawing(), 42);
    }

    #[test]
    fn canvas_size_through_a_frame_store_swaps_instead_of_copying() {
        // the app's frame store: drawing id → packed tiles
        let mut store: HashMap<u32, Vec<u8>> = HashMap::new();
        let mut p = Painter::new(256, 128);
        let layer = p.active_layer();
        let b = pen();
        line(&mut p, &b, 30.0);
        let first = p.layer_drawing(layer);
        p.show_drawings(&[layer, 0]);
        line(&mut p, &b, 100.0);
        let second = p.layer_drawing(layer);
        let (a0, b0) = (ink_rows(&p, first).unwrap(), ink_rows(&p, second).unwrap());
        // frame 2 shows; frame 1 lives in the store only
        for d in [first, second] {
            store.insert(d, p.drawing_tiles_packed(d));
        }
        assert!(p.forget_drawing(first));
        // each drawing resized one at a time into a new id, sent to the store
        let mut pairs = Vec::new();
        for d in [first, second] {
            if !p.has_drawing(d) {
                assert!(p.put_drawing_tiles(d, &store[&d]));
            }
            let other = p.new_drawing();
            assert!(p.resize_drawing_into(d, other, 384, 256, 64, 64, false));
            store.insert(other, p.drawing_tiles_packed(other));
            if d != second {
                // (not showing: neither stays here)
                p.forget_drawing(d);
                p.forget_drawing(other);
            }
            pairs.push((d, other));
        }
        assert_eq!(
            p.kept_drawings().len(),
            1,
            "only the showing one's new size"
        );
        let swap = |store: &mut HashMap<u32, Vec<u8>>, pairs: &[(u32, u32)]| {
            for &(a, b) in pairs {
                let (x, y) = (store.remove(&a), store.remove(&b));
                if let Some(y) = y {
                    store.insert(a, y);
                }
                if let Some(x) = x {
                    store.insert(b, x);
                }
            }
        };
        assert!(p.resize_canvas_swapping(384, 256, 64, 64, false, &[], &pairs));
        swap(&mut store, &pairs);
        // the step holds no frames: only which ids to swap
        assert!(p.canvas_step_drawings(false).is_empty());
        assert_eq!(p.canvas_step_swaps(false), pairs);
        assert!(p.history_drawings().contains(&pairs[0].1));
        assert_eq!((p.width(), p.height()), (384, 256));
        assert_eq!(ink_rows(&p, second), Some((b0.0 + 64, b0.1 + 64)));
        // the old size waits in the store; the engine lets it go
        p.forget_drawing(pairs[1].1);
        assert!(p.put_drawing_tiles(first, &store[&first]));
        assert_eq!(ink_rows(&p, first), Some((a0.0 + 64, a0.1 + 64)));
        p.forget_drawing(first);
        // undo: the showing drawing's other size comes back first, then the swap
        assert_eq!(p.canvas_step_swaps(false), pairs);
        assert!(p.put_drawing_tiles(pairs[1].1, &store[&pairs[1].1]));
        p.undo();
        swap(&mut store, &pairs);
        assert_eq!((p.width(), p.height()), (256, 128));
        assert_eq!(ink_rows(&p, second), Some(b0));
        assert!(p.put_drawing_tiles(first, &store[&first]));
        assert_eq!(ink_rows(&p, first), Some(a0));
        // redo (frame 1 is here this time, its other size isn't: it's let go, and comes
        // back from the store)
        assert_eq!(p.canvas_step_swaps(true), pairs);
        assert!(p.put_drawing_tiles(pairs[1].1, &store[&pairs[1].1]));
        p.redo();
        swap(&mut store, &pairs);
        assert!(!p.has_drawing(first));
        assert_eq!(ink_rows(&p, second), Some((b0.0 + 64, b0.1 + 64)));
        assert!(p.put_drawing_tiles(first, &store[&first]));
        assert_eq!(ink_rows(&p, first), Some((a0.0 + 64, a0.1 + 64)));
        // a bad pairing is refused
        assert!(!p.resize_canvas_swapping(500, 300, 0, 0, false, &[], &[(first, first)]));
    }

    #[test]
    fn canvas_size_moves_text_boxes_and_undoes_them() {
        let mut p = Painter::new(128, 64);
        let id = p.active_layer();
        assert!(p.set_text_silent(id, "{\"x\":1}"));
        assert!(p.resize_canvas(256, 64, 10, 0, false, &[(id, "{\"x\":11}".into())]));
        assert_eq!(props(&p, id).text, "{\"x\":11}");
        p.undo();
        assert_eq!(props(&p, id).text, "{\"x\":1}");
        p.redo();
        assert_eq!(props(&p, id).text, "{\"x\":11}");
    }

    #[test]
    fn drawings_copy_load_and_stay_with_their_layer() {
        let mut p = Painter::new(128, 64);
        let layer = p.active_layer();
        line(&mut p, &pen(), 30.0);
        let first = p.layer_drawing(layer);
        let copy = p.copy_drawing(first);
        assert_eq!(p.drawing_rgba(copy), p.drawing_rgba(first));
        // loading a drawing (opening a project)
        let mut rgba = vec![0u8; 128 * 64 * 4];
        rgba[..4].copy_from_slice(&[255, 0, 0, 255]);
        assert!(p.put_drawing(40, &rgba));
        assert_eq!(&p.drawing_rgba(40)[..4], &[255, 0, 0, 255]);
        assert!(p.new_drawing() > 40);
        // one drawing can't show on two layers at once
        let other = p.add_layer("B");
        assert!(!p.show_drawings(&[layer, 40, other, 40]));
        assert!(p.show_drawings(&[other, 40]));
        // a duplicated layer gets its own drawing
        let dup = p.duplicate_layer(layer);
        assert!(p.layer_drawing(dup) != 0 && p.layer_drawing(dup) != first);
        // forgetting unused drawings keeps what's showing and what undo needs
        p.drop_drawings_except(&[]);
        assert!(!p.drawing_empty(first) && !p.drawing_empty(40));
    }

    #[test]
    fn a_pasted_picture_gets_a_drawing_before_frames_change() {
        let mut p = Painter::new(64, 64);
        let rgba = vec![200u8; 64 * 64 * 4];
        let id = p.add_image_layer("Picture", &rgba);
        assert_eq!(p.layer_drawing(id), 0);
        assert!(p.show_drawings(&[id, 0]));
        // its pixels were kept as a drawing of their own
        let kept = p.layers().iter().find(|l| l.id == id).unwrap();
        assert!(kept.is_empty());
        assert_eq!(p.cels.len(), 1);
        let d = *p.cels.keys().next().unwrap();
        assert!(p.show_drawings(&[id, d]));
        assert!(!p.layers().iter().find(|l| l.id == id).unwrap().is_empty());
    }

    #[test]
    fn drawings_pack_into_file_tiles_and_back() {
        let mut p = Painter::new(200, 100);
        let layer = p.active_layer();
        line(&mut p, &pen(), 40.0);
        let d = p.layer_drawing(layer);
        let packed = p.drawing_tiles_packed(d);
        let n = u32::from_le_bytes(packed[..4].try_into().unwrap()) as usize;
        assert!(n > 0 && packed.len() == 4 + n * (8 + 64 * 64 * 4));
        // the same pixels, under another id
        assert!(p.put_drawing_tiles(50, &packed));
        assert_eq!(p.drawing_rgba(50), p.drawing_rgba(d));
        assert!(!p.put_drawing_tiles(51, &packed[..packed.len() - 1]));
        assert_eq!(p.drawing_tiles_packed(999), 0u32.to_le_bytes());
        // a kept drawing can go (the store has it), unless undo needs it
        p.show_drawings(&[layer, 0]);
        assert!(p.has_drawing(50) && p.kept_drawings().contains(&50));
        assert!(p.forget_drawing(50));
        assert!(!p.has_drawing(50));
        assert!(p.history_drawings().contains(&d));
        // one the history needs can go too, if it's back before its undo
        let back = p.drawing_tiles_packed(d);
        assert!(p.forget_drawing(d) && !p.has_drawing(d));
        assert_eq!(p.undo_drawing(), d);
        assert!(p.put_drawing_tiles(d, &back));
        p.undo();
        assert!(p.drawing_empty(d));
    }

    #[test]
    fn frames_render_without_changing_the_canvas() {
        let mut p = Painter::new(256, 128);
        let layer = p.active_layer();
        line(&mut p, &pen(), 30.0);
        let first = p.layer_drawing(layer);
        p.show_drawings(&[layer, 0]);
        line(&mut p, &pen(), 100.0);
        p.flush();
        let before = p.rgba().to_vec();
        // frame 1 at full size: the top line, not the bottom one
        let f1 = p.render_frame(&[layer, first], 1, &[]);
        let dark = |img: &[u8], w: usize, y0: usize, y1: usize| {
            img[y0 * w * 4..y1 * w * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[0] < 128)
                .count()
        };
        assert!(dark(&f1, 256, 20, 40) > 50);
        assert_eq!(dark(&f1, 256, 90, 110), 0);
        // what shows now, at a quarter of the size (each side): about the same ink area
        let small = p.render_frame(&[], 4, &[]);
        assert_eq!(p.frame_size(4), (64, 32));
        assert_eq!(small.len(), 64 * 32 * 4);
        let grey = small
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 230)
            .count();
        assert!(grey > 5, "{grey}");
        // an empty cel, and the canvas untouched by any of it
        let blank = p.render_frame(&[layer, 0], 2, &[]);
        assert!(blank.iter().all(|&v| v == 255));
        assert_eq!(p.rgba(), &before[..]);
    }

    #[test]
    fn onion_skins_tint_drawings_over_each_other() {
        let mut p = Painter::new(256, 128);
        let layer = p.active_layer();
        line(&mut p, &pen(), 30.0);
        let before = p.layer_drawing(layer);
        p.show_drawings(&[layer, 0]);
        line(&mut p, &pen(), 100.0);
        let after = p.layer_drawing(layer);
        let img = p.onion_rgba(&[before, 0xff0000, 128, after, 0x00ff00, 255], 1);
        let at = |x: usize, y: usize| {
            let i = (y * 256 + x) * 4;
            [img[i], img[i + 1], img[i + 2], img[i + 3]]
        };
        // red, half see-through, where the earlier line is; green where the later one is
        let r = at(100, 30);
        assert!(
            r[0] > 200 && r[1] < 50 && (100..=140).contains(&r[3]),
            "{r:?}"
        );
        let g = at(100, 100);
        assert!(g[1] > 200 && g[0] < 50 && g[3] > 240, "{g:?}");
        assert_eq!(at(100, 70)[3], 0, "clear between them");
        // shrunk: the lines are still there
        let small = p.onion_rgba(&[before, 0xff0000, 255], 4);
        assert_eq!(small.len(), 64 * 32 * 4);
        assert!(
            small
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[3] > 128)
                .count()
                > 10
        );
        // an unknown drawing is skipped
        assert!(p.onion_rgba(&[999, 0, 255], 1).iter().all(|&v| v == 0));
    }

    #[test]
    fn frames_render_on_transparency() {
        let mut p = Painter::new(64, 64);
        let layer = p.active_layer();
        line(&mut p, &pen(), 32.0);
        let d = p.layer_drawing(layer);
        let img = p.render_frame_alpha(&[layer, d], 1, &[]);
        let at = |x: usize, y: usize| {
            let i = (y * 64 + x) * 4;
            [img[i], img[i + 1], img[i + 2], img[i + 3]]
        };
        // the line is there and opaque-ish and dark; elsewhere is see-through
        assert_eq!(at(32, 5)[3], 0, "no paper");
        let on = at(32, 32);
        assert!(on[3] > 200 && on[0] < 80, "{on:?}");
        // half-transparent paint keeps its colour and gets half alpha
        let mut q = Painter::new(16, 16);
        let mut sel = vec![0u8; 256];
        sel.iter_mut().for_each(|v| *v = 255);
        q.set_selection(&sel, 0);
        q.fill_selection([200, 40, 40], 0.5);
        let l = q.active_layer();
        let im = q.render_frame_alpha(&[l, q.layer_drawing(l)], 1, &[]);
        let px = [im[0], im[1], im[2], im[3]];
        assert!((px[3] as i32 - 128).abs() <= 3, "{px:?}");
        assert!(
            (px[0] as i32 - 200).abs() <= 4 && (px[1] as i32 - 40).abs() <= 4,
            "{px:?}"
        );
    }

    #[test]
    fn two_edits_join_into_one_undo_step() {
        let mut p = Painter::new(64, 64);
        line(&mut p, &pen(), 20.0);
        line(&mut p, &pen(), 40.0);
        p.flush();
        let one = p.rgba().to_vec();
        assert!(p.join_last_edits());
        assert!(p.undo());
        p.flush();
        assert!(!p.can_undo(), "both went in one step");
        assert!(p.redo());
        p.flush();
        assert_eq!(p.rgba(), &one[..]);
        assert!(!p.join_last_edits(), "only one step left to join");
    }

    #[test]
    fn the_apps_steps_take_their_place_in_the_history() {
        let mut p = Painter::new(64, 64);
        line(&mut p, &pen(), 20.0);
        assert!(p.push_note(7));
        assert!(!p.push_note(0));
        assert_eq!(p.undo_note(), 7);
        assert_eq!(p.undo_drawing(), 0, "a note changes no drawing");
        p.flush();
        let drawn = p.rgba().to_vec();
        // undoing the note changes no pixels, and comes back on redo
        assert!(p.undo());
        p.flush();
        assert_eq!(p.rgba(), &drawn[..]);
        assert_eq!(p.redo_note(), 7);
        assert_eq!(p.undo_note(), 0);
        assert!(p.redo());
        // joined with the stroke before it: one step that names both
        line(&mut p, &pen(), 40.0);
        assert!(p.push_note(8));
        assert!(p.join_last_edits());
        assert_eq!(p.undo_note(), 8);
        assert_ne!(p.undo_drawing(), 0);
        assert!(p.undo());
        assert_eq!(p.redo_note(), 8);
        assert_eq!(p.undo_note(), 7);
    }

    #[test]
    fn colour_fill_selections_can_be_filled_again() {
        let mut p = Painter::new(128, 128);
        let mut mask = vec![0u8; 128 * 128];
        for y in 10..40 {
            for x in 10..40 {
                mask[y * 128 + x] = 255;
            }
        }
        assert!(!p.fill_selection([255, 0, 0], 1.0), "no selection, no fill");
        p.set_selection(&mask, 0);
        assert!(p.fill_selection([255, 0, 0], 1.0));
        assert!(p.selection_fill_live());
        p.flush();
        assert_eq!(px(&p, 20, 20), [255, 0, 0]);
        // another colour, and a second square added: one fill, one undo step
        assert!(p.refill_selection([0, 0, 255], 1.0));
        let mut more = vec![0u8; 128 * 128];
        for y in 60..90 {
            for x in 60..90 {
                more[y * 128 + x] = 255;
            }
        }
        p.set_selection(&more, 1);
        assert!(p.refill_selection([0, 0, 255], 1.0));
        p.flush();
        assert_eq!(px(&p, 20, 20), [0, 0, 255]);
        assert_eq!(px(&p, 70, 70), [0, 0, 255]);
        assert!(p.undo());
        p.flush();
        assert_eq!(px(&p, 20, 20), [255, 255, 255]);
        assert_eq!(px(&p, 70, 70), [255, 255, 255]);
        assert!(!p.can_undo());
        // after another edit, the fill stays as it is
        assert!(p.redo());
        assert!(!p.selection_fill_live());
        assert!(!p.refill_selection([0, 255, 0], 1.0));
    }

    #[test]
    fn boiled_drawings_wobble_a_little() {
        let mut p = Painter::new(256, 128);
        let layer = p.active_layer();
        line(&mut p, &pen(), 64.0);
        let d = p.layer_drawing(layer);
        let rgba = p.drawing_rgba(d);
        let ink = |v: &[u8]| v.as_chunks::<4>().0.iter().filter(|px| px[3] > 128).count();
        let b1 = p.boil_drawing(d, 1.5, 1);
        let b2 = p.boil_drawing(d, 1.5, 2);
        assert!(b1 != 0 && b2 != 0 && b1 != b2 && b1 != d);
        let (r1, r2) = (p.drawing_rgba(b1), p.drawing_rgba(b2));
        // about as much ink, in different places, never far from the line
        for r in [&r1, &r2] {
            let (a, b) = (ink(&rgba) as f32, ink(r) as f32);
            assert!((b - a).abs() / a < 0.25, "{a} vs {b}");
            assert_ne!(r, &rgba);
            for y in 0..128usize {
                for x in 0..256usize {
                    if r[(y * 256 + x) * 4 + 3] > 128 {
                        assert!((y as f32 - 64.0).abs() < 12.0, "ink at {x},{y}");
                    }
                }
            }
        }
        assert_ne!(r1, r2);
        // the same seed boils the same way; the original is untouched
        let again = p.boil_drawing(d, 1.5, 1);
        assert_eq!(p.drawing_rgba(again), r1);
        assert_eq!(p.drawing_rgba(d), rgba);
        // nothing to boil
        assert_eq!(p.boil_drawing(999, 1.0, 1), 0);
    }

    fn px(p: &Painter, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * p.width() + x) * 4) as usize;
        [p.rgba()[i], p.rgba()[i + 1], p.rgba()[i + 2]]
    }

    fn props(p: &Painter, id: u32) -> LayerProps {
        p.layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .clone()
    }

    #[test]
    fn layers_stack_hide_and_undo() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        let first = p.active_layer();
        line(&mut p, &b, 30.0);
        let second = p.add_layer("Ink");
        assert_ne!(second, first);
        assert_eq!(p.active_layer(), second);
        line(&mut p, &b, 90.0);
        p.flush();
        let both = dark_pixels(&p);

        let mut hidden = props(&p, second);
        hidden.visible = false;
        assert!(p.set_layer_props(second, hidden, true));
        p.flush();
        let one = dark_pixels(&p);
        assert!(one < both && one > 0);
        // hidden layers can't be painted on
        assert!(!p.begin_stroke());

        assert!(p.undo()); // show again
        p.flush();
        assert_eq!(dark_pixels(&p), both);
        assert!(p.undo()); // second stroke
        assert!(p.undo()); // add layer
        assert_eq!(p.layers().len(), 1);
        assert_eq!(p.active_layer(), first);
        p.redo();
        p.redo();
        p.flush();
        assert_eq!(p.layers().len(), 2);
        assert_eq!(dark_pixels(&p), both);
    }

    #[test]
    fn a_brush_paints_the_colour_picked() {
        // (it painted them lighter: the sRGB colour went into the linear layer as is)
        for rgb in [[22u8, 22, 26], [128, 128, 128], [30, 90, 200], [220, 0, 0]] {
            let mut p = Painter::new(200, 64);
            let mut b = pen();
            set_brush_rgb(&mut b, rgb[0], rgb[1], rgb[2]);
            b.get_mut(BrushSetting::Radius).base_value = 2.5;
            for _ in 0..4 {
                line(&mut p, &b, 32.0);
            }
            p.flush();
            let got = px(&p, 100, 32);
            for c in 0..3 {
                assert!(
                    (got[c] as i32 - rgb[c] as i32).abs() <= 2,
                    "{rgb:?} painted as {got:?}"
                );
            }
        }
    }

    #[test]
    fn opacity_and_blend_modes_change_the_mix() {
        let mut p = Painter::new(128, 64);
        let mut grey = pen();
        set_brush_rgb(&mut grey, 128, 128, 128);
        grey.get_mut(BrushSetting::Radius).base_value = 4.0;
        line(&mut p, &grey, 32.0);
        let top = p.add_layer("");
        line(&mut p, &grey, 32.0);
        p.flush();
        let normal = px(&p, 60, 32)[0];

        let mut m = props(&p, top);
        m.blend = Blend::Multiply;
        p.set_layer_props(top, m.clone(), true);
        p.flush();
        let multiply = px(&p, 60, 32)[0];
        assert!(
            multiply < normal,
            "multiply {multiply} should be darker than {normal}"
        );

        m.blend = Blend::Screen;
        p.set_layer_props(top, m.clone(), true);
        p.flush();
        assert!(px(&p, 60, 32)[0] > normal);

        m.blend = Blend::Normal;
        m.opacity = 0.0;
        p.set_layer_props(top, m, true);
        p.flush();
        // only the bottom grey line is left: same as a single layer of it
        assert_eq!(px(&p, 60, 32)[0], normal);
    }

    #[test]
    fn locked_layers_refuse_paint_and_alpha_lock_keeps_the_shape() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        let id = p.active_layer();
        line(&mut p, &b, 60.0);
        p.flush();
        let before = dark_pixels(&p);

        let mut lock = props(&p, id);
        lock.locked = true;
        p.set_layer_props(id, lock.clone(), true);
        let steps = p.undo.len();
        assert!(!p.begin_stroke());
        assert!(!p.clear());
        assert_eq!(p.undo.len(), steps, "nothing recorded on a locked layer");

        lock.locked = false;
        lock.alpha_lock = true;
        p.set_layer_props(id, lock, true);
        // a vertical red stroke across the black line: only the overlap may change
        let mut red = pen();
        set_brush_rgb(&mut red, 220, 0, 0);
        p.begin_stroke();
        for i in 0..=30 {
            p.stroke_to(&red, 100.0, 20.0 + i as f32 * 3.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&red);
        p.flush();
        let painted = p
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|c| c[0] < 250 || c[1] < 250)
            .count();
        assert!(painted <= before + before / 10, "{painted} vs {before}");
        assert!(px(&p, 100, 30)[1] > 240, "no paint above the line");
        let on_line = px(&p, 100, 60);
        assert!(
            on_line[0] > on_line[1] + 40,
            "the line turned red: {on_line:?}"
        );
    }

    #[test]
    fn delete_duplicate_move_and_merge() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        let bottom = p.active_layer();
        line(&mut p, &b, 30.0);
        let top = p.add_layer("Top");
        line(&mut p, &b, 90.0);
        p.flush();
        let image = p.rgba().to_vec();

        let copy = p.duplicate_layer(top);
        assert_eq!(p.layers().len(), 3);
        assert_eq!(props(&p, copy).name, "Top copy");
        assert!(p.delete_layer(copy));
        assert_eq!(p.layers().len(), 2);
        assert!(p.undo());
        assert_eq!(p.layers().len(), 3);
        assert!(p.undo()); // duplicate
        assert_eq!(p.layers().len(), 2);

        assert!(p.move_layer(top, 0));
        assert_eq!(p.layers()[0].id, top);
        assert!(p.undo());
        assert_eq!(p.layers()[1].id, top);

        // merging keeps the picture identical
        assert!(p.merge_down(top));
        assert_eq!(p.layers().len(), 1);
        assert_eq!(p.active_layer(), bottom);
        p.flush();
        let diff = p
            .rgba()
            .iter()
            .zip(&image)
            .filter(|(a, b)| a.abs_diff(**b) > 2)
            .count();
        assert_eq!(diff, 0, "merged image differs in {diff} channels");
        assert!(p.undo());
        assert_eq!(p.layers().len(), 2);
        assert!(!p.layers()[0].is_empty() && !p.layers()[1].is_empty());

        // the last layer can't be deleted
        assert!(p.delete_layer(top));
        assert!(!p.delete_layer(bottom));
    }

    #[test]
    fn live_props_commit_as_one_step() {
        let mut p = Painter::new(64, 64);
        let id = p.active_layer();
        let before = props(&p, id);
        for o in [0.9, 0.7, 0.5] {
            let mut q = before.clone();
            q.opacity = o;
            p.set_layer_props(id, q, false);
        }
        assert!(!p.can_undo());
        assert!(p.commit_layer_props(id, before.clone()));
        assert_eq!(props(&p, id).opacity, 0.5);
        p.undo();
        assert_eq!(props(&p, id), before);
    }

    #[test]
    fn json_and_thumbnails() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 60.0);
        p.add_layer("say \"hi\"");
        let j = p.layers_json();
        assert!(j.starts_with(r#"[{"id":1,"name":"Layer 1""#), "{j}");
        assert!(j.contains(r#""name":"say \"hi\"""#), "{j}");
        let t = p.layer_thumbnail(1, 32, 16);
        assert_eq!(t.len(), 32 * 16 * 4);
        assert!(
            t.chunks(4).any(|c| c[3] > 200),
            "the line shows in the thumbnail"
        );
        // a 1-px hairline on a big canvas still shows at preview size
        let mut big = Painter::new(800, 600);
        let mut hair = pen();
        hair.get_mut(BrushSetting::Radius).base_value = 0.0; // 1 px
        big.begin_stroke();
        for i in 0..=60 {
            big.stroke_to(&hair, 100.0 + i as f32 * 10.0, 300.0, 1.0, 0.0, 0.0, 0.01);
        }
        big.end_stroke(&hair);
        let t = big.layer_thumbnail(1, 48, 36);
        assert!(
            t.chunks(4).filter(|c| c[3] > 60).count() >= 20,
            "hairline visible"
        );
        assert!(p.layer_thumbnail(2, 8, 8).iter().all(|&v| v == 0));
    }

    #[test]
    fn cancelled_strokes_leave_no_trace() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 30.0);
        p.flush();
        let before = p.rgba().to_vec();
        p.begin_stroke();
        for i in 0..=20 {
            p.stroke_to(&b, 20.0 + i as f32 * 8.0, 90.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.cancel_stroke();
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
        assert!(
            p.undo() && !p.can_undo(),
            "only the first stroke is in the history"
        );
    }

    #[test]
    fn remote_strokes_paint_alongside_the_local_one() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        let theirs = p.add_layer_silent("Sam");
        assert!(!p.can_undo(), "a layer for someone else isn't an undo step");
        // local stroke on layer 1 and a remote stroke on Sam's layer, interleaved
        p.begin_stroke();
        assert!(p.remote_begin(7, theirs));
        for i in 0..=30 {
            p.stroke_to(&b, 20.0 + i as f32 * 6.0, 30.0, 1.0, 0.0, 0.0, 0.01);
            p.remote_to(7, &b, 20.0 + i as f32 * 6.0, 90.0, 1.0, 0.01);
        }
        p.remote_end(7, &b);
        p.end_stroke(&b);
        p.flush();
        assert!(
            px(&p, 100, 30)[0] < 100 && px(&p, 100, 90)[0] < 100,
            "both lines show"
        );
        // undo removes only the local line
        p.undo();
        p.flush();
        assert!(px(&p, 100, 30)[0] > 240 && px(&p, 100, 90)[0] < 100);
        p.clear_layer_silent(theirs);
        p.flush();
        assert!(px(&p, 100, 90)[0] > 240);
        assert!(!p.can_undo());
    }

    /// A closed square outline from (40,20) to (120,100).
    fn dense_square(p: &mut Painter) {
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 1.0;
        let corners = [
            (40.0f32, 20.0f32),
            (120.0, 20.0),
            (120.0, 100.0),
            (40.0, 100.0),
            (40.0, 20.0),
        ];
        p.begin_stroke();
        for w in corners.windows(2) {
            for k in 0..=40 {
                let t = k as f32 / 40.0;
                let (x, y) = (
                    w[0].0 + (w[1].0 - w[0].0) * t,
                    w[0].1 + (w[1].1 - w[0].1) * t,
                );
                p.stroke_to(&b, x, y, 1.0, 0.0, 0.0, 0.002);
            }
        }
        p.end_stroke(&b);
    }

    #[test]
    fn fill_stays_inside_lines_and_tucks_under_them() {
        let mut p = Painter::new(256, 128);
        dense_square(&mut p);
        p.flush();
        assert!(p.fill(80, 60, [220, 0, 0], 1.0, 0.1, true, 2, 0));
        p.flush();
        let inside = px(&p, 80, 60);
        assert!(
            inside[0] > 200 && inside[1] < 40,
            "inside is red: {inside:?}"
        );
        assert!(px(&p, 200, 60)[1] > 240, "outside untouched");
        // the line is still dark on top
        assert!(px(&p, 40, 60)[0] < 90, "line on top: {:?}", px(&p, 40, 60));
        assert!(p.undo());
        p.flush();
        assert!(px(&p, 80, 60)[1] > 240);
        // clicking outside fills the outside, not the inside
        assert!(p.fill(200, 60, [0, 0, 220], 1.0, 0.1, true, 0, 0));
        p.flush();
        assert!(
            px(&p, 80, 60)[2] > 240 && px(&p, 80, 60)[0] > 240,
            "inside stays white"
        );
        assert!(px(&p, 200, 60)[0] < 40);
    }

    /// A picture of black lines (a pixel or two thick) on nothing: for the fill's own tests.
    fn drawn(w: usize, h: usize, lines: &[[f32; 4]]) -> Vec<[u8; 4]> {
        let mut px = vec![[0u8; 4]; w * h];
        for [x0, y0, x1, y1] in lines {
            let n = ((x1 - x0).hypot(y1 - y0) * 3.0) as usize + 1;
            for k in 0..=n {
                let t = k as f32 / n as f32;
                let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
                for (dx, dy) in [(0.0, 0.0), (0.6, 0.0), (0.0, 0.6)] {
                    let (cx, cy) = ((x + dx) as usize, (y + dy) as usize);
                    if cx < w && cy < h {
                        px[cy * w + cx] = [0, 0, 0, 255];
                    }
                }
            }
        }
        px
    }

    /// With gaps closed, a fill still reaches right into sharp corners (it used to leave
    /// them white: a box in perspective had a white triangle in each), and still never
    /// leaves by a gap: not a pixel outside, along the line either.
    #[test]
    fn a_fill_reaches_into_sharp_corners_and_not_out_of_gaps() {
        let (w, h) = (300usize, 200usize);
        // a slanted box side, sharp at two corners, and a thin wedge
        let quad = [[20.0, 90.0], [150.0, 20.0], [280.0, 80.0], [165.0, 170.0]];
        let wedge = [[10.0, 20.0], [290.0, 60.0], [290.0, 100.0]];
        for (what, pts) in [("box", quad.to_vec()), ("wedge", wedge.to_vec())] {
            let n = pts.len();
            let sides: Vec<[f32; 4]> = (0..n)
                .map(|i| {
                    let (a, b) = (pts[i], pts[(i + 1) % n]);
                    [a[0], a[1], b[0], b[1]]
                })
                .collect();
            let px = drawn(w, h, &sides);
            let c = (
                pts.iter().map(|p| p[0]).sum::<f32>() / n as f32,
                pts.iter().map(|p| p[1]).sum::<f32>() / n as f32,
            );
            let (cx, cy) = (c.0 as usize, c.1 as usize);
            // (what a fill with no gap closing takes is the whole of it)
            let whole = flood_closed(&px, w, h, cx, cy, 10, 0, false);
            assert!(!whole[0], "{what}: closed");
            for gap in [1, 3, 5, 10] {
                let got = flood_closed(&px, w, h, cx, cy, 10, gap, false);
                let missed = whole.iter().zip(&got).filter(|(a, b)| **a && !**b).count();
                let out = whole.iter().zip(&got).filter(|(a, b)| !**a && **b).count();
                assert_eq!((missed, out), (0, 0), "{what}, gap {gap}");
            }
            // a gap in the middle of a side: held, and the corners are still reached
            let [x0, y0, x1, y1] = sides[1];
            let l = (x1 - x0).hypot(y1 - y0);
            let cut = |t: f32| [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t];
            let (p, q) = (cut(0.5 - 2.0 / l), cut(0.5 + 2.0 / l));
            let mut open = sides.clone();
            open[1] = [x0, y0, p[0], p[1]];
            open.push([q[0], q[1], x1, y1]);
            let px = drawn(w, h, &open);
            assert!(flood_closed(&px, w, h, cx, cy, 10, 0, false)[0], "it leaks");
            let got = flood_closed(&px, w, h, cx, cy, 10, 4, false);
            let missed = whole.iter().zip(&got).filter(|(a, b)| **a && !**b).count();
            let out = whole.iter().zip(&got).filter(|(a, b)| !**a && **b).count();
            assert!(missed < 6 && out < 30, "{what}: {missed} missed, {out} out");
            assert!(!got[0]);
        }
    }

    #[test]
    fn gap_closing_stops_leaks_through_small_gaps() {
        let mut p = Painter::new(256, 128);
        dense_square(&mut p);
        // cut a 3 px gap in the left side of the square
        let mut e = pen();
        e.get_mut(BrushSetting::Eraser).base_value = 1.0;
        e.get_mut(BrushSetting::Radius).base_value = 0.6;
        p.begin_stroke();
        for k in 0..=6 {
            p.stroke_to(&e, 34.0 + k as f32 * 2.0, 60.0, 1.0, 0.0, 0.0, 0.002);
        }
        p.end_stroke(&e);
        p.flush();
        // without gap closing the fill escapes through the gap
        assert!(p.fill(80, 60, [220, 0, 0], 1.0, 0.1, true, 1, 0));
        p.flush();
        assert!(
            px(&p, 200, 60)[1] < 60,
            "leaked (as expected without gap closing)"
        );
        p.undo();
        // with it, the outside stays white and the inside is filled
        assert!(p.fill(80, 60, [220, 0, 0], 1.0, 0.1, true, 1, 3));
        p.flush();
        assert!(px(&p, 200, 60)[1] > 240, "no leak");
        assert!(px(&p, 80, 60)[1] < 60, "inside filled");
        assert!(
            px(&p, 44, 40)[1] < 90,
            "fill reaches the lines: {:?}",
            px(&p, 44, 40)
        );
    }

    #[test]
    fn fill_from_lines_and_tone_lines_stops_at_both() {
        let mut p = Painter::new(256, 128);
        dense_square(&mut p);
        let lines = p.active_layer();
        // a tone line across the square's middle, on a layer of its own
        let tone = p.add_layer("Tone lines");
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 1.0;
        set_brush_rgb(&mut b, 220, 0, 0);
        p.begin_stroke();
        for i in 0..=60 {
            p.stroke_to(&b, 80.0, i as f32 * 2.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&b);
        // (drawn, as the app has it by the time anyone fills)
        p.flush();
        let shadow = p.add_layer("Shadow");
        // the lines alone: the whole square
        assert!(p.fill_from(60, 60, [0, 0, 200], 1.0, 0.1, false, 0, 0, &[lines]));
        p.flush();
        assert!(
            px(&p, 100, 60)[0] < 60,
            "both halves: {:?}",
            px(&p, 100, 60)
        );
        p.undo();
        // the lines and the tone lines: only the side clicked (blue there, paper past it)
        assert!(p.fill_from(60, 60, [0, 0, 200], 1.0, 0.1, false, 0, 0, &[tone, lines]));
        assert_eq!(p.active_layer(), shadow, "painted on the active layer");
        p.flush();
        assert!(
            px(&p, 60, 60)[0] < 60,
            "the side clicked: {:?}",
            px(&p, 60, 60)
        );
        assert!(
            px(&p, 100, 60)[0] > 200,
            "not past the tone line: {:?}",
            px(&p, 100, 60)
        );
    }

    #[test]
    fn fill_respects_lock_and_layer_sampling() {
        let mut p = Painter::new(256, 128);
        dense_square(&mut p);
        let top = p.add_layer("Colour");
        // sampling only the empty top layer: everything is one region
        assert!(p.fill(80, 60, [0, 200, 0], 1.0, 0.1, false, 0, 0));
        p.flush();
        assert!(px(&p, 200, 60)[1] > 150 && px(&p, 200, 60)[0] < 60);
        p.undo();
        let mut lock = props(&p, top);
        lock.locked = true;
        p.set_layer_props(top, lock, true);
        assert!(!p.fill(80, 60, [0, 200, 0], 1.0, 0.1, true, 0, 0));
    }

    #[test]
    fn fill_from_a_reference_layer() {
        let mut p = Painter::new(256, 128);
        dense_square(&mut p);
        let lines = p.active_layer();
        let colour = p.add_layer("Colour");
        // hide the lines: a normal fill sampling what you see can't find the square
        let mut hidden = props(&p, lines);
        hidden.visible = false;
        p.set_layer_props(lines, hidden, true);
        assert!(p.fill_from(80, 60, [0, 200, 0], 1.0, 0.1, true, 0, 0, &[lines]));
        assert_eq!(p.active_layer(), colour, "painted on the active layer");
        let mut shown = props(&p, lines);
        shown.visible = true;
        p.set_layer_props(lines, shown, true);
        p.flush();
        assert!(
            px(&p, 80, 60)[1] > 150,
            "inside the reference's square is filled"
        );
        assert!(px(&p, 200, 60)[0] > 240, "outside it is not");
        // a reference that doesn't exist falls back to the usual sampling (what you see)
        assert!(p.fill_from(200, 60, [200, 0, 0], 1.0, 0.1, true, 0, 0, &[999]));
        p.flush();
        assert!(
            px(&p, 200, 60)[1] < 60,
            "the outside is filled: {:?}",
            px(&p, 200, 60)
        );
        assert!(px(&p, 80, 60)[1] > 150, "the inside keeps its green");
    }

    /// Lines drawn as solid bars (x0, y0, x1, y1) on the active layer, in black.
    fn bars(p: &mut Painter, bars: &[(u32, u32, u32, u32)]) {
        let (w, h) = (p.width(), p.height());
        let mut cov = vec![0u8; (w * h) as usize];
        for &(x0, y0, x1, y1) in bars {
            for y in y0..y1 {
                for x in x0..x1 {
                    cov[(y * w + x) as usize] = 255;
                }
            }
        }
        assert!(p.fill_mask(&cov, [0, 0, 0], 1.0));
    }

    /// A box split in two by a wall down its middle, with a 2 px gap in the wall.
    fn split_box(p: &mut Painter) {
        bars(
            p,
            &[
                (20, 20, 180, 23),
                (20, 97, 180, 100),
                (20, 20, 23, 100),
                (177, 20, 180, 100),
                (99, 20, 102, 58),
                (99, 60, 102, 100),
            ],
        );
    }

    fn alpha_at(p: &Painter, id: u32, x: u32, y: u32) -> u8 {
        p.layer_rgba(id)[((y * p.width() + x) * 4 + 3) as usize]
    }

    fn rgb_at(p: &Painter, id: u32, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * p.width() + x) * 4) as usize;
        let l = p.layer_rgba(id);
        [l[i], l[i + 1], l[i + 2]]
    }

    #[test]
    fn fill_regions_fills_each_closed_area_its_own_colour() {
        let mut p = Painter::new(200, 120);
        split_box(&mut p);
        let lines = p.active_layer();
        let colour = p.add_layer("Colour");
        let pick = |k: usize| [[200, 40, 40], [40, 200, 40], [40, 40, 200]][k % 3];
        // no gap closing: the gap joins the two halves, one area
        let depth = p.undo_depth();
        assert_eq!(p.fill_regions(0.1, 2, 0, 4, &[lines], &pick), 1);
        assert_eq!(p.undo_depth(), depth + 1, "one undo step");
        assert_eq!(rgb_at(&p, colour, 60, 60), rgb_at(&p, colour, 140, 60));
        assert!(p.undo());
        // the gap closed: two areas, two colours, the outside left out
        assert_eq!(p.fill_regions(0.1, 2, 2, 4, &[lines], &pick), 2);
        assert_eq!(rgb_at(&p, colour, 60, 60), [200, 40, 40]);
        assert_eq!(rgb_at(&p, colour, 140, 60), [40, 200, 40]);
        assert_eq!(alpha_at(&p, colour, 10, 10), 0, "the outside isn't filled");
        assert_eq!(alpha_at(&p, colour, 190, 110), 0);
        // up to the lines and tucked 2 px under them, but not through a thick line
        assert!(alpha_at(&p, colour, 24, 60) > 250 && alpha_at(&p, colour, 22, 60) > 250);
        assert_eq!(alpha_at(&p, colour, 19, 60), 0, "not past the outline");
        // each pixel under the wall goes to one side only
        assert_ne!(rgb_at(&p, colour, 99, 40), rgb_at(&p, colour, 101, 40));
        // the lines layer is untouched
        assert_eq!(alpha_at(&p, lines, 60, 60), 0);
        // filled again over what's there: it takes the new colours
        let other = |_: usize| [9, 9, 9];
        assert_eq!(p.fill_regions(0.1, 2, 2, 4, &[lines], &other), 2);
        assert_eq!(rgb_at(&p, colour, 60, 60), [9, 9, 9]);
        // nothing closed: nothing filled, no step
        let mut q = Painter::new(64, 64);
        let l = q.active_layer();
        q.add_layer("Colour");
        let d = q.undo_depth();
        assert_eq!(q.fill_regions(0.1, 2, 2, 4, &[l], &pick), 0);
        assert_eq!(q.undo_depth(), d);
    }

    #[test]
    fn fill_regions_keeps_to_the_selection_and_the_lines_layer_itself() {
        let mut p = Painter::new(200, 120);
        split_box(&mut p);
        // no reference: the active layer's own lines, painted behind them
        assert_eq!(p.fill_regions(0.1, 2, 2, 4, &[], &|_| [0, 0, 250]), 2);
        let l = p.active_layer();
        assert_eq!(rgb_at(&p, l, 60, 60), [0, 0, 250]);
        assert_eq!(rgb_at(&p, l, 21, 60), [0, 0, 0], "the lines stay on top");
        assert!(p.undo());
        // a selection over the left half only
        let colour = p.add_layer("Colour");
        p.set_selection(&rect_mask(&p, 0, 0, 100, 120), 0);
        assert_eq!(p.fill_regions(0.1, 2, 2, 4, &[l], &|_| [0, 0, 250]), 2);
        assert!(alpha_at(&p, colour, 60, 60) > 250);
        assert_eq!(alpha_at(&p, colour, 140, 60), 0);
    }

    #[test]
    fn the_wand_takes_its_lines_from_a_reference_and_closes_gaps() {
        let mut p = Painter::new(200, 120);
        split_box(&mut p);
        let lines = p.active_layer();
        let colour = p.add_layer("Colour");
        // the colour layer has colour all over: by itself, the wand would take it all
        assert!(p.fill_mask(&vec![255; 200 * 120], [250, 250, 0], 1.0));
        assert_eq!(p.active_layer(), colour);
        assert!(p.select_wand_from(60, 60, 0.1, 2, &[lines], 0));
        let sel = p.selection_mask();
        assert_eq!(sel[60 * 200 + 60], 255);
        assert_eq!(sel[60 * 200 + 140], 0, "the gap is closed: one area only");
        assert_eq!(sel[10 * 200 + 10], 0);
        // no gap closing: it leaks through to the other half
        assert!(p.select_wand_from(60, 60, 0.1, 0, &[lines], 0));
        assert_eq!(p.selection_mask()[60 * 200 + 140], 255);
    }

    /// A 1080p page of about 40 closed areas, flatted at once: the time it takes. Run in
    /// a release build: `cargo test -p krayumi-brush --release fill_regions_at_1080p --
    /// --ignored --nocapture` (S20-T03 asks under a second).
    #[test]
    #[ignore = "a timing: run in release"]
    fn fill_regions_at_1080p() {
        let (w, h) = (1920u32, 1080u32);
        let mut p = Painter::new(w, h);
        // a frame, and a 8 × 5 grid of cells inside it, each line 3 px with a 2 px gap
        let mut b = vec![(100, 100, 1820, 104), (100, 976, 1820, 980)];
        b.extend([(100, 100, 104, 980), (1816, 100, 1820, 980)]);
        for k in 1..8 {
            let x = 100 + k * 215;
            b.extend([(x, 104, x + 3, 500), (x, 502, x + 3, 976)]);
        }
        for k in 1..5 {
            let y = 100 + k * 175;
            b.extend([(104, y, 900, y + 3), (902, y, 1816, y + 3)]);
        }
        bars(&mut p, &b);
        let lines = p.active_layer();
        p.add_layer("Colour");
        let t = std::time::Instant::now();
        let n = p.fill_regions(0.12, 2, 2, 8, &[lines], &|k| [k as u8, 100, 200]);
        let took = t.elapsed();
        println!("Fill all regions, 1920 × 1080, {n} areas: {took:?}");
        assert_eq!(n, 40);
        if !cfg!(debug_assertions) {
            assert!(took.as_secs_f64() < 1.0, "{took:?}");
        }
    }

    #[test]
    fn fill_mask_paints_the_lasso_shape_with_soft_edges() {
        let mut p = Painter::new(256, 128);
        let mut cov = rect_mask(&p, 40, 30, 120, 90);
        cov[(60 * 256 + 120) as usize] = 128; // a half-covered edge pixel
        assert!(p.fill_mask(&cov, [0, 0, 220], 1.0));
        p.flush();
        assert!(
            px(&p, 80, 60)[2] > 200 && px(&p, 80, 60)[0] < 40,
            "inside is blue"
        );
        assert!(px(&p, 200, 60)[0] > 240, "outside untouched");
        let edge = px(&p, 120, 60);
        assert!(edge[0] > 60 && edge[0] < 200, "edge is half way: {edge:?}");
        assert!(p.undo());
        p.flush();
        assert!(px(&p, 80, 60)[0] > 240);
        // the selection limits it
        p.set_selection(&rect_mask(&p, 0, 0, 80, 128), 0);
        assert!(p.fill_mask(&rect_mask(&p, 40, 30, 120, 90), [0, 0, 220], 1.0));
        p.flush();
        assert!(px(&p, 60, 60)[0] < 40 && px(&p, 100, 60)[0] > 240);
        // nothing to paint: no undo step
        assert!(!p.fill_mask(&vec![0; 256 * 128], [0, 0, 220], 1.0));
    }

    #[test]
    fn erase_mask_cuts_the_lasso_shape_out() {
        let mut p = Painter::new(256, 128);
        assert!(p.fill_mask(&vec![255; 256 * 128], [0, 0, 220], 1.0));
        let mut cov = rect_mask(&p, 40, 30, 120, 90);
        cov[(60 * 256 + 120) as usize] = 128; // a half-covered edge pixel
        assert!(p.erase_mask(&cov));
        p.flush();
        assert!(
            px(&p, 80, 60)[0] > 240,
            "the inside is cut out (white paper)"
        );
        assert!(
            px(&p, 200, 60)[2] > 200 && px(&p, 200, 60)[0] < 40,
            "outside stays"
        );
        let edge = px(&p, 120, 60);
        assert!(edge[0] > 60 && edge[0] < 200, "edge is half way: {edge:?}");
        // one undo step brings it back
        assert!(p.undo());
        p.flush();
        assert!(px(&p, 80, 60)[0] < 40);
        // the selection limits it
        p.set_selection(&rect_mask(&p, 0, 0, 80, 128), 0);
        assert!(p.erase_mask(&rect_mask(&p, 40, 30, 120, 90)));
        p.flush();
        assert!(px(&p, 60, 60)[0] > 240 && px(&p, 100, 60)[0] < 40);
        // nothing to cut: no undo step
        assert!(!p.erase_mask(&vec![0; 256 * 128]));
    }

    #[test]
    fn projective_transform_distorts_and_undoes() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 30.0);
        p.flush();
        let before = p.rgba().to_vec();
        assert_eq!(p.transform_begin().len(), 4);
        // a matrix scaled by 2 is the same move: down 50
        assert!(p.transform_preview_h([2.0, 0.0, 0.0, 0.0, 2.0, 100.0, 0.0, 0.0, 2.0]));
        p.flush();
        assert!(px(&p, 100, 30)[0] > 240 && px(&p, 100, 80)[0] < 100);
        // real perspective: the right end shrinks towards the middle row
        assert!(p.transform_preview_h([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.004, 0.0, 1.0]));
        p.flush();
        // x' = x / (1 + 0.004 x): the line's right end (x = 180) lands near x = 105
        assert!(px(&p, 60, 22)[0] < 120, "left part stays");
        assert!(px(&p, 160, 18)[0] > 240, "right end pulled in");
        // a corner behind the camera is refused (and the last good preview stays)
        assert!(!p.transform_preview_h([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -0.02, 0.0, 1.0]));
        assert!(p.transform_commit());
        assert!(p.undo());
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
    }

    #[test]
    fn warp_mesh_bends_and_the_selection_follows() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 60.0);
        p.flush();
        let before = p.rgba().to_vec();
        p.set_selection(&rect_mask(&p, 0, 0, 256, 128), 0);
        let bbox = p.transform_begin();
        let (x0, y0, x1, y1) = (bbox[0], bbox[1], bbox[2], bbox[3]);
        // a 2×1 mesh: lift the middle column of points by 30 px (a tent)
        let grid = |lift: f32| {
            let mut n = Vec::new();
            for r in 0..2 {
                for c in 0..3 {
                    let x = x0 + (x1 - x0) * c as f32 / 2.0;
                    let y = if r == 0 { y0 } else { y1 };
                    n.extend([x, y - if c == 1 { lift } else { 0.0 }]);
                }
            }
            n
        };
        // the identity mesh changes nothing
        assert!(p.transform_preview_mesh(&grid(0.0), 2, 1));
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
        assert!(p.transform_preview_mesh(&grid(30.0), 2, 1));
        p.flush();
        let mid = ((x0 + x1) / 2.0) as u32;
        assert!(
            px(&p, mid, 30)[0] < 120,
            "the middle rose: {:?}",
            px(&p, mid, 30)
        );
        assert!(px(&p, mid, 60)[0] > 240, "and left its old place");
        assert!(px(&p, 24, 60)[0] < 120, "the ends stay put");
        // a bad mesh is refused
        assert!(!p.transform_preview_mesh(&[1.0, 2.0], 2, 1));
        assert!(p.transform_commit());
        let sel = p.selection_mask();
        assert!(
            sel[30 * 256 + mid as usize] > 0,
            "the selection followed the paint"
        );
        assert!(p.undo());
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
    }

    #[test]
    fn feathered_selection_paints_partly_at_its_edge() {
        let mut p = Painter::new(256, 128);
        assert!(!p.feather_selection(10.0), "nothing to feather");
        p.set_selection(&rect_mask(&p, 0, 0, 128, 128), 0);
        assert!(p.feather_selection(12.0));
        let sel = p.selection_mask();
        let at = |x: usize| sel[64 * 256 + x];
        assert_eq!(at(40), 255, "deep inside: fully selected");
        assert_eq!(at(220), 0, "far outside: not selected");
        assert!(
            at(128) > 60 && at(128) < 200,
            "the edge is soft: {}",
            at(128)
        );
        // a lasso fill across the edge fades out over it
        assert!(p.fill_mask(&vec![255; 256 * 128], [0, 0, 0], 1.0));
        p.flush();
        let (inside, edge, outside) = (px(&p, 40, 64)[0], px(&p, 128, 64)[0], px(&p, 220, 64)[0]);
        assert!(inside < 20 && outside > 240, "{inside} {outside}");
        assert!(edge > 40 && edge < 220, "half painted at the edge: {edge}");
        // strokes too
        p.undo();
        let b = pen();
        line(&mut p, &b, 64.0);
        p.flush();
        assert!(px(&p, 40, 64)[0] < 60);
        assert!(px(&p, 160, 64)[0] > 240);
    }

    /// A feathered selection holds a stroke in whole (#960): a half-selected pixel gets half
    /// of the stroke, however many times the stroke goes over it, as other paint apps hold
    /// it (a stretch at a time, a see-through brush's paint there faded with each stretch).
    #[test]
    fn a_feathered_selection_holds_the_stroke_in_whole() {
        let run = |half: bool, passes: usize| {
            let mut p = Painter::new(200, 128);
            if half {
                assert!(p.restore_selection(&vec![128u8; 200 * 128]));
            }
            let mut b = pen();
            b.get_mut(BrushSetting::Opaque).base_value = 0.3;
            b.get_mut(BrushSetting::Radius).base_value = 3.0;
            p.begin_stroke();
            for k in 0..passes {
                for i in 0..=40 {
                    let x = if k % 2 == 0 { i } else { 40 - i } as f32;
                    p.stroke_to(&b, 20.0 + x * 4.0, 64.0, 1.0, 0.0, 0.0, 0.01);
                }
            }
            p.end_stroke(&b);
            p.flush();
            px(&p, 100, 64)[0] as f32
        };
        for passes in [1, 6] {
            let (full, held) = (run(false, passes), run(true, passes));
            // (on white: the paint's half of the way from white)
            let want = 255.0 + (full - 255.0) * (128.0 / 255.0);
            assert!(
                (held - want).abs() <= 3.0,
                "{passes} passes: {held} at half, want {want} (whole {full})"
            );
        }
    }

    #[test]
    fn h_invert_round_trips() {
        let h = [1.2, 0.1, 5.0, -0.2, 0.9, 3.0, 0.001, 0.002, 1.0];
        let inv = h_invert(h).unwrap();
        let (x, y) = h_apply(h, 40.0, 70.0).unwrap();
        let (bx, by) = h_apply(inv, x, y).unwrap();
        assert!((bx - 40.0).abs() < 1e-2 && (by - 70.0).abs() < 1e-2);
        assert!(h_invert([0.0; 9]).is_none());
    }

    /// a selection mask for the rectangle x0..x1, y0..y1
    fn rect_mask(p: &Painter, x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<u8> {
        let (w, h) = (p.width(), p.height());
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                if x >= x0 && x < x1 && y >= y0 && y < y1 {
                    255
                } else {
                    0
                }
            })
            .collect()
    }

    #[test]
    fn strokes_stay_inside_the_selection_and_undo_cleanly() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        let m = rect_mask(&p, 0, 0, 128, 128);
        assert!(p.set_selection(&m, 0));
        line(&mut p, &b, 60.0); // from x 20 to 180
        p.flush();
        assert!(px(&p, 60, 60)[0] < 100, "inside painted");
        assert!(px(&p, 160, 60)[0] > 240, "outside untouched");
        p.undo();
        p.flush();
        assert_eq!(dark_pixels(&p), 0);
        // with no selection, the whole line paints
        p.deselect();
        line(&mut p, &b, 60.0);
        p.flush();
        assert!(px(&p, 160, 60)[0] < 100);
    }

    #[test]
    fn a_stroke_begun_inside_the_lines_stays_inside_them() {
        let mut p = Painter::new(256, 128);
        let lines = p.active_layer();
        let b = pen();
        // a wall of line art down the middle
        p.begin_stroke();
        for i in 0..=40 {
            p.stroke_to(&b, 128.0, i as f32 * 4.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&b);
        let colour = p.add_layer("Colour");
        assert!(p.set_active_layer(colour));
        let mut red = pen();
        set_brush_rgb(&mut red, 220, 0, 0);
        assert!(p.begin_stroke_inside(20.0, 60.0, &[lines], 3, 2));
        for i in 0..=40 {
            p.stroke_to(&red, 20.0 + i as f32 * 4.0, 60.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&red);
        p.flush();
        assert!(px(&p, 60, 60)[1] < 60, "inside painted");
        assert!(px(&p, 170, 60)[1] > 240, "past the line untouched");
        // the next plain stroke isn't held in
        p.begin_stroke();
        for i in 0..=40 {
            p.stroke_to(&red, 20.0 + i as f32 * 4.0, 90.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&red);
        p.flush();
        assert!(px(&p, 170, 90)[1] < 60);
        // begun on the line: not held in
        assert!(p.begin_stroke_inside(128.0, 30.0, &[lines], 3, 2));
        for i in 0..=10 {
            p.stroke_to(&red, 128.0 + i as f32 * 4.0, 30.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&red);
        p.flush();
        assert!(px(&p, 160, 30)[1] < 60);
    }

    #[test]
    fn selection_ops_wand_fill_and_clear() {
        let mut p = Painter::new(256, 128);
        dense_square(&mut p);
        // magic wand inside the square selects its inside only
        assert!(p.select_wand(80, 60, 0.1, true, 0));
        let sel = p.selection_mask();
        assert!(sel[60 * 256 + 80] > 0 && sel[60 * 256 + 200] == 0);
        // subtract the left half of the canvas
        let left = rect_mask(&p, 0, 0, 80, 128);
        p.set_selection(&left, 2);
        assert!(p.selection_mask()[60 * 256 + 60] == 0 && p.selection_mask()[60 * 256 + 100] > 0);
        // fill only paints selected pixels
        assert!(p.fill(100, 60, [220, 0, 0], 1.0, 0.1, true, 2, 0));
        p.flush();
        assert!(px(&p, 100, 60)[1] < 60 && px(&p, 60, 60)[1] > 240);
        // invert, then clear: only the unselected... i.e. now-selected outside clears the line
        p.invert_selection();
        assert!(p.clear());
        p.flush();
        assert!(
            px(&p, 40, 60)[0] > 240,
            "the left edge of the square was cleared"
        );
        assert!(
            px(&p, 100, 60)[1] < 60,
            "the red inside (not selected now) stays"
        );
        p.undo();
        p.flush();
        assert!(px(&p, 40, 60)[0] < 100);
        // select all / deselect
        p.select_all();
        assert!(p.has_selection());
        p.deselect();
        assert!(!p.has_selection() && p.selection_mask().is_empty());
        // subtracting everything leaves no selection
        p.select_all();
        p.set_selection(&rect_mask(&p, 0, 0, 256, 128), 2);
        assert!(!p.has_selection());
    }

    #[test]
    fn transform_moves_and_undoes() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 30.0);
        p.flush();
        let before = p.rgba().to_vec();
        let bbox = p.transform_begin();
        assert_eq!(bbox.len(), 4);
        assert!(bbox[1] < 30.0 && bbox[3] > 30.0);
        assert!(p.transform_preview([1.0, 0.0, 0.0, 1.0, 0.0, 50.0]));
        p.flush();
        assert!(
            px(&p, 100, 30)[0] > 240 && px(&p, 100, 80)[0] < 100,
            "moved down 50"
        );
        assert!(!p.begin_stroke(), "no painting mid-transform");
        assert!(p.transform_commit());
        assert!(p.undo());
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
        assert!(p.redo());
        p.flush();
        assert!(px(&p, 100, 80)[0] < 100);
    }

    /// #1134: a move by a fraction of a pixel shows (and puts down) the lifted pixels
    /// exactly as they were, a whole pixel on: never resampled, so thin lines don't
    /// shimmer as they move.
    #[test]
    fn a_move_goes_by_whole_pixels() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 30.0);
        p.flush();
        let before = p.rgba().to_vec();
        p.transform_begin();
        let row = |p: &Painter, y: u32| -> Vec<[u8; 3]> { (0..256).map(|x| px(p, x, y)).collect() };
        for (dy, at) in [(10.4f32, 10u32), (10.6, 11), (20.5, 21)] {
            assert!(p.transform_preview([1.0, 0.0, 0.0, 1.0, 0.0, dy]));
            p.flush();
            for y in 20..40u32 {
                let was: Vec<[u8; 3]> = (0..256)
                    .map(|x| {
                        let i = ((y * 256 + x) * 4) as usize;
                        [before[i], before[i + 1], before[i + 2]]
                    })
                    .collect();
                assert_eq!(
                    row(&p, y + at),
                    was,
                    "moved {dy}: row {y} as it was, {at} px on"
                );
            }
        }
        assert!(p.transform_commit());
        p.flush();
        let i = |x: u32, y: u32| ((y * 256 + x) * 4) as usize;
        assert_eq!(
            p.rgba()[i(100, 51)..i(100, 51) + 4],
            before[i(100, 30)..i(100, 30) + 4]
        );
    }

    #[test]
    fn transform_lifts_only_the_selection_and_cancel_restores() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 60.0); // x 20..180
        p.flush();
        let before = p.rgba().to_vec();
        p.set_selection(&rect_mask(&p, 0, 0, 100, 128), 0);
        assert!(!p.transform_begin().is_empty());
        p.transform_preview([1.0, 0.0, 0.0, 1.0, 0.0, -40.0]);
        p.flush();
        assert!(px(&p, 60, 20)[0] < 100, "left part moved up");
        assert!(px(&p, 60, 60)[0] > 240, "and left its old place");
        assert!(px(&p, 150, 60)[0] < 100, "right part stayed");
        p.transform_cancel();
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
        // flip horizontally about x = 128: the line's left end (x 20) lands near x 236
        p.deselect();
        p.transform_begin();
        p.transform_preview([-1.0, 0.0, 0.0, 1.0, 256.0, 0.0]);
        assert!(p.transform_commit());
        p.flush();
        assert!(px(&p, 230, 60)[0] < 100 && px(&p, 30, 60)[0] > 240);
        // the selection follows the pixels
        let mut q = Painter::new(256, 128);
        line(&mut q, &b, 60.0);
        q.set_selection(&rect_mask(&q, 0, 0, 50, 128), 0);
        q.transform_begin();
        q.transform_preview([1.0, 0.0, 0.0, 1.0, 100.0, 0.0]);
        q.transform_commit();
        let sel = q.selection_mask();
        assert!(sel[60 * 256 + 120] > 0 && sel[60 * 256 + 20] == 0);
        // a locked layer can't be transformed
        let id = q.active_layer();
        let mut lock = props(&q, id);
        lock.locked = true;
        q.set_layer_props(id, lock, true);
        assert!(q.transform_begin().is_empty());
    }

    #[test]
    fn replace_layer_rgba_is_one_undo_step() {
        let mut p = Painter::new(128, 64);
        let id = p.active_layer();
        let red: Vec<u8> = (0..128 * 64).flat_map(|_| [200, 10, 10, 255]).collect();
        assert!(p.replace_layer_rgba(id, &red, true));
        assert_eq!(&p.layer_rgba(id)[..4], &[200, 10, 10, 255]);
        assert!(!p.replace_layer_rgba(id, &red, true), "nothing changed");
        assert!(!p.replace_layer_rgba(id, &red[..8], true), "wrong size");
        assert!(p.undo());
        assert_eq!(p.layer_rgba(id)[3], 0);
        assert!(!p.replace_layer_rgba(999, &red, true));
        // the signature follows the pixels
        assert!(p.redo());
        let sig = p.layer_signature(id);
        assert!(p.undo());
        assert_ne!(p.layer_signature(id), sig);
        assert!(p.redo());
        assert_eq!(p.layer_signature(id), sig);
        assert_eq!(p.layer_signature(999), 0);
        // not an undo step
        assert!(p.undo());
        let depth = p.undo_depth();
        assert!(p.replace_layer_rgba(id, &red, false));
        assert_eq!(p.undo_depth(), depth);
    }

    #[test]
    fn liquify_pushes_paint_and_undoes() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 60.0); // horizontal at y 60
        p.flush();
        let before = p.rgba().to_vec();
        assert!(p.liquify_begin());
        for _ in 0..10 {
            p.liquify_push(100.0, 60.0, 0.0, 3.0, 25.0, 1.0); // push down at x 100
        }
        assert!(p.liquify_end());
        p.flush();
        assert!(
            px(&p, 100, 60)[0] > 200,
            "the line moved away from y 60 at x 100"
        );
        let moved = (61..=100).any(|y| px(&p, 100, y)[0] < 120);
        assert!(moved, "…to somewhere below");
        assert!(px(&p, 30, 60)[0] < 120, "far away it didn't move");
        assert!(p.undo());
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
        // nothing to push: no undo step
        assert!(p.liquify_begin());
        p.liquify_push(200.0, 10.0, 3.0, 0.0, 10.0, 1.0);
        assert!(!p.liquify_end());
    }

    /// Paint rows changed against `before` (how many pixels differ).
    fn changed(p: &Painter, before: &[u8]) -> usize {
        p.rgba()
            .chunks(4)
            .zip(before.chunks(4))
            .filter(|(a, b)| a != b)
            .count()
    }

    #[test]
    fn liquify_modes_each_change_the_paint_and_undo() {
        for name in [
            "twirl-left",
            "twirl-right",
            "pinch",
            "expand",
            "crystals",
            "edge",
        ] {
            let mut p = Painter::new(256, 128);
            let b = pen();
            line(&mut p, &b, 60.0);
            p.flush();
            let before = p.rgba().to_vec();
            p.set_liquify_mode(LiquifyMode::from_name(name).unwrap(), 0.5, 0.0);
            assert!(p.liquify_begin());
            for i in 0..12 {
                p.liquify_push(100.0 + i as f32, 66.0, 1.0, 0.0, 30.0, 1.0);
            }
            assert!(p.liquify_end(), "{name}");
            p.flush();
            assert!(changed(&p, &before) > 20, "{name} changed the line");
            assert!(px(&p, 20, 60)[0] < 120, "{name}: far away it didn't move");
            assert!(p.undo());
            p.flush();
            assert_eq!(p.rgba(), &before[..], "{name} undoes");
        }
        assert_eq!(LiquifyMode::from_name("nope"), None);
    }

    #[test]
    fn pinch_draws_in_and_expand_pushes_out() {
        // a thick line below the pen: pinch draws it in (up, toward the pen), expand
        // pushes it away (down)
        let run = |mode: Option<LiquifyMode>| {
            let mut p = Painter::new(256, 128);
            line(&mut p, &pen(), 70.0);
            if let Some(mode) = mode {
                p.set_liquify_mode(mode, 1.0, 0.0);
                assert!(p.liquify_begin());
                for _ in 0..3 {
                    p.liquify_push(100.0, 60.0, 0.0, 0.0, 30.0, 1.0);
                }
                p.liquify_end();
            }
            p.flush();
            // the line's middle, straight below the pen (weighted by how dark)
            let (mut sum, mut weight) = (0.0, 0.0);
            for y in 40..110 {
                let ink = 255.0 - px(&p, 100, y)[0] as f32;
                sum += ink * y as f32;
                weight += ink;
            }
            sum / weight
        };
        let (was, pinched, expanded) = (
            run(None),
            run(Some(LiquifyMode::Pinch)),
            run(Some(LiquifyMode::Expand)),
        );
        assert!(pinched < was - 1.0, "pinch: {pinched} vs {was}");
        assert!(expanded > was + 1.0, "expand: {expanded} vs {was}");
    }

    #[test]
    fn reconstruct_paints_back_to_the_start() {
        let mut p = Painter::new(256, 128);
        line(&mut p, &pen(), 60.0);
        p.flush();
        let start = p.rgba().to_vec();
        assert!(p.liquify_begin());
        for _ in 0..10 {
            p.liquify_push(100.0, 60.0, 0.0, 3.0, 25.0, 1.0);
        }
        p.liquify_end();
        p.flush();
        let pushed = changed(&p, &start);
        assert!(pushed > 0);
        p.set_liquify_mode(LiquifyMode::Reconstruct, 0.0, 0.0);
        assert!(p.liquify_begin());
        for _ in 0..40 {
            p.liquify_push(100.0, 60.0, 0.0, 0.0, 40.0, 1.0);
        }
        p.liquify_end();
        p.flush();
        assert!(changed(&p, &start) < pushed / 4, "mostly back as it was");
        // once the tool is put down, the next liquify starts from what's there now
        p.liquify_reset_base();
        let now = p.rgba().to_vec();
        assert!(p.liquify_begin());
        p.liquify_push(100.0, 60.0, 0.0, 0.0, 40.0, 1.0);
        assert!(!p.liquify_end(), "nothing to put back");
        assert_eq!(p.rgba(), &now[..]);
    }

    #[test]
    fn momentum_carries_a_push_on() {
        let run = |momentum| {
            let mut p = Painter::new(256, 128);
            line(&mut p, &pen(), 60.0);
            p.flush();
            let before = p.rgba().to_vec();
            p.set_liquify_mode(LiquifyMode::Push, 0.0, momentum);
            assert!(p.liquify_begin());
            p.liquify_push(60.0, 60.0, 4.0, 2.0, 20.0, 1.0);
            p.liquify_end();
            p.flush();
            // paint moved far along the push's way (x past 100)
            p.rgba()
                .chunks(4)
                .zip(before.chunks(4))
                .enumerate()
                .filter(|(i, (a, b))| a != b && i % 256 > 100)
                .count()
        };
        assert_eq!(run(0.0), 0);
        assert!(run(1.0) > 0);
    }

    #[test]
    fn wrap_around_brings_paint_off_one_edge_in_at_the_other() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        p.set_wrap(true);
        assert!(p.wrap());
        p.begin_stroke();
        // from x 230 off the right edge to 290 (= 34 across, wrapped)
        for i in 0..=30 {
            p.stroke_to(&b, 230.0 + i as f32 * 2.0, 60.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&b);
        p.flush();
        assert!(px(&p, 240, 60)[0] < 100, "where it was drawn");
        assert!(
            px(&p, 20, 60)[0] < 100,
            "came in at the left: {:?}",
            px(&p, 20, 60)
        );
        assert!(px(&p, 128, 60)[0] > 240, "nothing in the middle");
        let l = &p.layers[p.index_of(p.active).unwrap()];
        let (cols, rows) = (4, 2);
        assert!(
            l.surface
                .tiles
                .keys()
                .all(|&(x, y)| x >= 0 && y >= 0 && x < cols && y < rows),
            "nothing kept off the canvas"
        );
        assert!(p.undo());
        p.flush();
        assert_eq!(dark_pixels(&p), 0, "one step");
        // with symmetry: its copy wraps too (a mirror about x = 128 of a stroke off the top)
        p.set_symmetry(Some(Symmetry {
            mode: SymmetryMode::Vertical,
            cx: 128.0,
            angle: 0.0,
            rotational: false,
            cy: 64.0,
        }));
        p.begin_stroke();
        for i in 0..=20 {
            p.stroke_to(&b, 40.0, 10.0 - i as f32 * 2.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&b);
        p.flush();
        assert!(px(&p, 40, 120)[0] < 100, "wrapped to the bottom");
        assert!(px(&p, 216, 120)[0] < 100, "its mirror wrapped too");
        p.set_symmetry(None);
        p.set_wrap(false);
    }

    #[test]
    fn a_flood_wraps_round_the_edges_when_wrapping() {
        // a band of black down the middle; the white either side is one area wrapping round
        let (w, h) = (20, 10);
        let mut src = vec![[255u8; 4]; w * h];
        for y in 0..h {
            src[y * w + 10] = [0, 0, 0, 255];
        }
        let plain = flood(&src, w, h, 2, 2, 10);
        assert!(!plain[2 * w + 15], "the far side not reached");
        let wrapped = flood_wrap(&src, w, h, 2, 2, 10);
        assert!(wrapped[2 * w + 15], "reached round the edge");
        assert!(!wrapped[2 * w + 10], "the band stays out");
        assert_eq!(wrapped.iter().filter(|&&m| m).count(), (w - 1) * h);
    }

    #[test]
    fn symmetry_mirrors_strokes_in_one_undo_step() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        p.set_symmetry(Some(Symmetry {
            mode: SymmetryMode::Vertical,
            cx: 128.0,
            angle: 0.0,
            rotational: false,
            cy: 64.0,
        }));
        p.begin_stroke();
        for i in 0..=20 {
            p.stroke_to(&b, 20.0 + i as f32 * 2.0, 30.0, 1.0, 0.0, 0.0, 0.01); // x 20..60
        }
        p.end_stroke(&b);
        p.flush();
        assert!(px(&p, 40, 30)[0] < 100, "original");
        assert!(px(&p, 216, 30)[0] < 100, "mirror at 256 - 40");
        assert!(px(&p, 128, 30)[0] > 240);
        assert!(p.undo());
        p.flush();
        assert_eq!(dark_pixels(&p), 0, "one step removes both");
        // radial: 4 copies of a short line right of centre land around it
        p.set_symmetry(Some(Symmetry {
            mode: SymmetryMode::Radial(4),
            cx: 128.0,
            angle: 0.0,
            rotational: true,
            cy: 64.0,
        }));
        p.begin_stroke();
        for i in 0..=8 {
            p.stroke_to(&b, 160.0 + i as f32 * 2.0, 64.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&b);
        p.flush();
        for (x, y) in [(168, 64), (128, 104), (88, 64), (128, 24)] {
            assert!(
                px(&p, x, y)[0] < 160,
                "copy at ({x},{y}): {:?}",
                px(&p, x, y)
            );
        }
        p.set_symmetry(None);
        assert_eq!(
            Symmetry {
                mode: SymmetryMode::Quadrant,
                cx: 10.0,
                angle: 0.0,
                rotational: false,
                cy: 10.0
            }
            .copies(0.0, 0.0),
            vec![(20.0, 0.0), (0.0, 20.0), (20.0, 20.0)]
        );
    }

    #[test]
    fn clipping_masks_show_only_over_the_layer_below() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 60.0); // base: a line at y 60
        let top = p.add_layer("Colour");
        let mut red = pen();
        set_brush_rgb(&mut red, 220, 0, 0);
        red.get_mut(BrushSetting::Radius).base_value = 4.0;
        line(&mut p, &red, 60.0); // a fat red line over it
        p.flush();
        assert!(
            px(&p, 100, 68)[0] > 200 && px(&p, 100, 68)[1] < 60,
            "red spills past the base"
        );
        let mut c = props(&p, top);
        c.clip = true;
        p.set_layer_props(top, c.clone(), true);
        p.flush();
        assert!(
            px(&p, 100, 68)[1] > 240,
            "clipped: nothing outside the base line"
        );
        let on = px(&p, 100, 60);
        assert!(on[0] > on[1] + 60, "red on the base line: {on:?}");
        // hiding the base hides what's clipped to it
        let base = p.layers()[0].id;
        let mut hb = props(&p, base);
        hb.visible = false;
        p.set_layer_props(base, hb.clone(), true);
        p.flush();
        assert_eq!(dark_pixels(&p), 0);
        assert!(px(&p, 100, 60)[1] > 240);
        hb.visible = true;
        p.set_layer_props(base, hb, true);
        p.flush();
        let image = p.rgba().to_vec();
        // merging keeps it clipped
        assert!(p.merge_down(top));
        p.flush();
        let diff = p
            .rgba()
            .iter()
            .zip(&image)
            .filter(|(a, b)| a.abs_diff(**b) > 3)
            .count();
        assert!(diff < 40, "merged picture differs in {diff} channels");
        assert!(p.layers_json().contains(r#""clip":false"#));
    }

    #[test]
    fn the_view_leaves_layers_out_without_touching_the_document() {
        let mut p = Painter::new(256, 128);
        let rough = p.active_layer();
        line(&mut p, &pen(), 30.0); // the rough: a line at the top
        let clean = p.add_layer("Clean");
        line(&mut p, &pen(), 100.0); // the clean-up: a line at the bottom
        p.flush();
        let all = p.rgba().to_vec();
        let dark = |img: &[u8], y0: usize, y1: usize| {
            img[y0 * 256 * 4..y1 * 256 * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[0] < 128)
                .count()
        };
        let (undo, edits) = (p.can_undo(), p.edits);
        let json = p.layers_json();
        // show the clean-up only: the rough is gone from the canvas
        assert!(p.set_view_hidden(&[rough]));
        assert!(!p.set_view_hidden(&[rough]), "no change, nothing to do");
        p.flush();
        assert_eq!(dark(p.rgba(), 20, 40), 0);
        assert!(dark(p.rgba(), 90, 110) > 50);
        assert_eq!(p.view_hidden(), vec![rough]);
        // not a change to the document: no undo step, its eye still open
        assert_eq!((p.can_undo(), p.edits), (undo, edits));
        assert_eq!(p.layers_json(), json);
        assert!(p.layers().iter().all(|l| l.props.visible));
        // left out of the view, it takes no paint (as a hidden layer)
        p.set_active_layer(rough);
        assert!(!p.begin_stroke());
        // undo still undoes the last stroke, not the view
        assert!(p.undo());
        p.flush();
        assert_eq!(dark(p.rgba(), 90, 110), 0);
        assert!(p.redo());
        // a frame renders with the layers it's told to leave out, not the view's
        let f = p.render_frame(&[], 1, &[]);
        assert!(dark(&f, 20, 40) > 50 && dark(&f, 90, 110) > 50);
        let f = p.render_frame(&[], 1, &[clean]);
        assert!(dark(&f, 20, 40) > 50);
        assert_eq!(dark(&f, 90, 110), 0);
        // the same as a hidden layer
        let (left_out, left_out_alpha) = (
            p.render_frame(&[], 1, &[clean]),
            p.render_frame_alpha(&[], 1, &[clean]),
        );
        let mut hc = props(&p, clean);
        hc.visible = false;
        p.set_layer_props(clean, hc.clone(), true);
        assert_eq!(p.render_frame(&[], 1, &[]), left_out);
        assert_eq!(p.render_frame_alpha(&[], 1, &[]), left_out_alpha);
        hc.visible = true;
        p.set_layer_props(clean, hc, true);
        // everything again
        assert!(p.set_view_hidden(&[]));
        p.flush();
        assert_eq!(p.rgba(), &all[..]);
    }

    #[test]
    fn the_view_hides_what_is_clipped_to_a_base_it_leaves_out() {
        let mut p = Painter::new(256, 128);
        line(&mut p, &pen(), 60.0);
        let base = p.active_layer();
        let top = p.add_layer("Shade");
        let mut red = pen();
        set_brush_rgb(&mut red, 220, 0, 0);
        line(&mut p, &red, 60.0);
        let mut c = props(&p, top);
        c.clip = true;
        p.set_layer_props(top, c, true);
        p.flush();
        let on = px(&p, 100, 60);
        assert!(on[0] > on[1] + 60, "red on the base line: {on:?}");
        p.set_view_hidden(&[base]);
        p.flush();
        assert_eq!(dark_pixels(&p), 0);
        assert!(px(&p, 100, 60)[1] > 240, "nothing clipped shows");
        let f = p.render_frame(&[], 1, &[base]);
        assert!(f.as_chunks::<4>().0.iter().all(|px| px[1] > 240));
    }

    #[test]
    fn layer_masks_hide_and_show_and_undo() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        let mut fat = pen();
        fat.get_mut(BrushSetting::Radius).base_value = 1.6; // logarithmic: ~5 px
        line(&mut p, &fat, 60.0); // a fat line across the middle
        p.flush();
        let id = p.active_layer();
        let full = dark_pixels(&p);
        assert!(p.add_mask(id));
        assert!(p.layers_json().contains(r#""mask":true"#));
        p.flush();
        assert_eq!(dark_pixels(&p), full, "an empty mask shows everything");
        // paint black on the mask over the left half: hidden there
        assert!(p.set_mask_editing(id, true));
        assert!(p.is_editing_mask());
        let mut wide = pen();
        wide.get_mut(BrushSetting::Radius).base_value = 3.0; // ~20 px
        p.begin_stroke();
        for i in 0..=20 {
            p.stroke_to(&wide, 10.0 + i as f32 * 5.0, 60.0, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(&wide);
        p.flush();
        assert!(px(&p, 60, 60)[0] > 240, "hidden under black mask paint");
        assert!(px(&p, 160, 60)[0] < 120, "still shown on the right");
        // the colour wasn't touched
        assert_eq!(p.layer_thumbnail(id, 16, 8), {
            let mut q = Painter::new(256, 128);
            line(&mut q, &fat, 60.0);
            q.layer_thumbnail(q.active_layer(), 16, 8)
        });
        // undo the mask stroke after leaving mask editing still hits the mask
        assert!(p.set_mask_editing(id, false));
        assert!(p.undo());
        p.flush();
        assert_eq!(dark_pixels(&p), full);
        assert!(p.redo());
        p.flush();
        assert!(px(&p, 60, 60)[0] > 240);
        let masked = p.rgba().to_vec();
        // apply: same picture, no mask; undo brings the mask back
        assert!(p.apply_mask(id));
        p.flush();
        assert_eq!(p.rgba(), &masked[..]);
        assert!(p.layers_json().contains(r#""mask":false"#));
        assert!(p.undo());
        assert!(p.layers_json().contains(r#""mask":true"#));
        // merge down bakes the mask in
        let top = p.add_layer("top");
        line(&mut p, &b, 20.0);
        p.flush();
        let before = p.rgba().to_vec();
        assert!(p.merge_down(top));
        p.flush();
        let diff = p
            .rgba()
            .iter()
            .zip(&before)
            .filter(|(a, b)| a.abs_diff(**b) > 3)
            .count();
        assert!(diff < 40, "merge changed {diff} channels");
        assert!(p.layers_json().contains(r#""mask":false"#));
        // delete: everything shows again
        assert!(p.undo());
        assert!(p.delete_mask(id));
        p.flush();
        assert!(px(&p, 60, 60)[0] < 120);
    }

    #[test]
    fn layer_groups_hide_fade_move_merge_and_undo() {
        let mut p = Painter::new(256, 128);
        let b = pen();
        line(&mut p, &b, 20.0); // layer 1 (bottom)
        let l2 = p.add_layer("two");
        line(&mut p, &b, 60.0);
        let l3 = p.add_layer("three");
        line(&mut p, &b, 100.0);
        p.flush();
        let gid = p.add_group(l2);
        assert!(gid > 0);
        assert!(p.layers_json().contains(&format!(r#""group":{gid}"#)));
        // a layer added above a grouped layer joins it
        p.set_active_layer(l2);
        let l4 = p.add_layer("four");
        assert_eq!(p.members(gid).len(), 2);
        // hiding the group hides its layers; painting in it is refused
        assert!(p.set_group(gid, "Head", false, 1.0, true));
        p.flush();
        assert!(px(&p, 100, 60)[0] > 240);
        assert!(px(&p, 100, 100)[0] < 120);
        p.set_active_layer(l4);
        assert!(!p.begin_stroke());
        assert!(p.undo());
        p.flush();
        assert!(px(&p, 100, 60)[0] < 120);
        // group opacity fades its layers
        let solid = px(&p, 100, 60)[0];
        p.set_group(gid, "Head", true, 0.3, true);
        p.flush();
        assert!(px(&p, 100, 60)[0] > solid + 60);
        // move the group up past layer three: order is 1, three, two, four
        assert!(p.move_group(gid, true));
        let order: Vec<u32> = p.layers().iter().map(|l| l.id).collect();
        assert_eq!(order, vec![1, l3, l2, l4]);
        assert!(p.move_group(gid, false));
        assert!(!p.move_group(gid, false) || p.layers()[0].group == gid);
        p.undo();
        // move a layer out of the group with move_layer_to
        assert!(p.move_layer_to(l4, 3, 0));
        assert_eq!(p.members(gid).len(), 1);
        p.undo();
        assert_eq!(p.members(gid).len(), 2);
        // merge: one layer named after the group, same picture
        p.flush();
        let before = p.rgba().to_vec();
        let merged = p.merge_group(gid);
        assert!(merged > 0);
        p.flush();
        let diff = p
            .rgba()
            .iter()
            .zip(&before)
            .filter(|(a, b)| a.abs_diff(**b) > 4)
            .count();
        assert!(diff < 60, "merge changed {diff} channels");
        assert!(p.groups().is_empty());
        assert!(p.layers_json().contains(r#""name":"Head""#));
        assert_eq!(p.layers().len(), 3);
        assert!(p.undo());
        assert_eq!(p.layers().len(), 4);
        assert_eq!(p.groups().len(), 1);
        // ungroup keeps the layers; delete removes them
        assert!(p.ungroup(gid));
        assert!(p.groups().is_empty() && p.layers().len() == 4);
        p.undo();
        assert!(p.delete_group(gid));
        assert_eq!(p.layers().len(), 2);
        p.undo();
        assert_eq!(p.layers().len(), 4);
    }

    /// a red outline, `size` px
    fn outline(p: &mut Painter, id: u32, size: f32) {
        let before = props(p, id);
        let mut st = before.clone();
        st.style.stroke.on = true;
        st.style.stroke.size = size;
        st.style.stroke.colour = [1.0, 0.0, 0.0];
        assert!(p.set_layer_props(id, st, false));
        assert!(p.commit_layer_props(id, before));
    }

    #[test]
    fn a_colour_overlay_shows_on_the_canvas() {
        let mut p = Painter::new(256, 128);
        let id = p.active_layer();
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 2.5;
        line(&mut p, &b, 40.0);
        p.flush();
        let before = props(&p, id);
        let mut st = before.clone();
        st.style.inner.colour.on = true;
        st.style.inner.colour.colour = [0.0, 1.0, 0.0];
        assert!(p.set_layer_props(id, st, false));
        assert!(p.commit_layer_props(id, before));
        p.flush();
        let c = px(&p, 100, 40);
        assert!(c[1] > 200 && c[0] < 60, "green line: {c:?}");
        assert!(p.layers_json().contains("colourOverlay"));
    }

    #[test]
    fn keyframed_motion_moves_and_fades_a_layer_as_it_shows() {
        use crate::style::Motion;
        let mut p = Painter::new(256, 128);
        let id = p.active_layer();
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 2.5;
        line(&mut p, &b, 40.0);
        p.flush();
        let still = p.layer_rgba(id);
        assert!(px(&p, 100, 40)[0] < 60, "the line at y 40");
        // 30 px down, half faded
        let m = Motion {
            opacity: 0.5,
            dy: 30.0,
            ..Motion::NONE
        };
        assert!(p.set_layer_motion(id, Some(m)));
        assert!(!p.set_layer_motion(id, Some(m)), "the same: no change");
        p.flush();
        assert!(px(&p, 100, 40)[0] > 200, "gone from y 40");
        let c = px(&p, 100, 70)[0];
        assert!(c > 90 && c < 170, "half faded at y 70: {c}");
        assert_eq!(p.layer_rgba(id), still, "the paint itself the same");
        assert_eq!(p.undo_depth(), 1, "not an undo step");
        assert!(!p.layers_json().contains("motion"), "never saved");
        // a frame rendered with another motion; none: as painted
        let pairs = [id, p.layer_drawing(id)];
        let f = p.render_frame_moved(
            &pairs,
            1,
            &[],
            &[(
                id,
                Motion {
                    dx: 0.0,
                    dy: -20.0,
                    ..Motion::NONE
                },
            )],
        );
        let at = |f: &[u8], x: usize, y: usize| f[(y * 256 + x) * 4];
        assert!(at(&f, 100, 20) < 60 && at(&f, 100, 40) > 200);
        // a frame rendered while another motion shows: as its own (none: as drawn)
        for f in [
            p.render_frame(&pairs, 1, &[]),
            p.render_frame_moved(&pairs, 1, &[], &[]),
            p.render_frame_moved(&pairs, 1, &[], &[(id, Motion::NONE)]),
        ] {
            assert!(at(&f, 100, 40) < 60 && at(&f, 100, 70) > 200);
        }
        assert!(p.set_layer_motion(id, None));
        p.flush();
        assert!(px(&p, 100, 40)[0] < 60);
        // turned a quarter about the middle (128, 64): the line stands upright
        p.set_layer_motion(
            id,
            Some(Motion {
                angle: 90.0,
                ..Motion::NONE
            }),
        );
        p.flush();
        assert!(px(&p, 128 - 24, 64)[0] < 80 || px(&p, 128 + 24, 64)[0] < 80);
    }

    #[test]
    fn layer_styles_show_follow_the_paint_and_undo() {
        let mut p = Painter::new(256, 128);
        let id = p.active_layer();
        let b = pen();
        line(&mut p, &b, 40.0);
        let first = p.layer_drawing(id);
        p.flush();
        let plain = p.rgba().to_vec();
        outline(&mut p, id, 6.0);
        p.flush();
        let c = px(&p, 100, 30);
        assert!(c[0] > 200 && c[1] < 60, "red above the line: {c:?}");
        assert!(px(&p, 100, 40)[0] < 40, "the line stays black");
        assert!(
            p.layers_json()
                .contains(r#""style":{"stroke":{"on":true,"size":6"#)
        );
        // more paint: the outline follows it
        line(&mut p, &b, 90.0);
        p.flush();
        assert!(px(&p, 100, 80)[0] > 200);
        // ...just as styling it all from scratch would
        let live = p.rgba().to_vec();
        p.layers[0].styled = None;
        p.mark_all();
        p.flush();
        assert_eq!(p.rgba(), &live[..]);
        // another frame: its own drawing, outlined
        assert!(p.show_drawings(&[id, 0]));
        line(&mut p, &b, 60.0);
        p.flush();
        assert!(px(&p, 100, 50)[0] > 200 && px(&p, 100, 30)[0] == 255);
        let f = p.render_frame(&[id, first], 1, &[]);
        let at = |x: usize, y: usize| &f[(y * 256 + x) * 4..(y * 256 + x) * 4 + 3];
        assert!(
            at(100, 30)[0] > 200 && at(100, 30)[1] < 60,
            "{:?}",
            at(100, 30)
        );
        assert_eq!(at(100, 65), &[255, 255, 255], "not frame 2's line");
        assert!(p.show_drawings(&[id, first]));
        // undo: both strokes, then the style
        assert!(p.undo() && p.undo() && p.undo());
        p.flush();
        assert_eq!(p.rgba(), &plain[..]);
        assert!(p.layers_json().contains(r#""style":null"#));
        assert!(p.redo());
        p.flush();
        assert!(px(&p, 100, 30)[0] > 200);
    }

    #[test]
    fn merging_bakes_layer_styles() {
        let mut p = Painter::new(256, 128);
        let lower = p.active_layer();
        let b = pen();
        line(&mut p, &b, 30.0);
        let upper = p.add_layer("Ink");
        line(&mut p, &b, 90.0);
        outline(&mut p, upper, 4.0);
        outline(&mut p, lower, 3.0);
        p.flush();
        let shown = p.rgba().to_vec();
        assert!(px(&p, 100, 81)[0] > 200 && px(&p, 100, 21)[0] > 200);
        assert!(p.merge_down(upper));
        p.flush();
        assert_eq!(props(&p, lower).style, style::LayerStyle::default());
        let near = p
            .rgba()
            .iter()
            .zip(&shown)
            .all(|(a, b)| a.abs_diff(*b) <= 2);
        assert!(near, "looks the same after merging");
        // the outline is paint now: layer_rgba has it
        let rgba = p.layer_rgba(lower);
        let i = (81 * 256 + 100) * 4;
        assert!(rgba[i] > 200 && rgba[i + 3] == 255);
        // undo brings both layers and their styles back
        assert!(p.undo());
        assert!(props(&p, lower).style.stroke.on && props(&p, upper).style.stroke.on);
        // exporting bakes the style in
        let rgba = p.layer_styled_rgba(upper, 0);
        assert!(rgba[i] > 200 && rgba[i + 3] == 255);
        assert_eq!(p.layer_rgba(upper)[i + 3], 0);
    }

    #[test]
    fn adjustments_preview_commit_cancel_and_undo() {
        let mut p = Painter::new(256, 128);
        let mut fat = pen();
        fat.get_mut(BrushSetting::Radius).base_value = 2.5;
        set_brush_rgb(&mut fat, 200, 30, 30);
        line(&mut p, &fat, 60.0);
        p.flush();
        let before = p.rgba().to_vec();
        assert!(p.adjust_begin());
        assert!(!p.begin_stroke(), "no painting while adjusting");
        p.adjust_preview(adjust::ColourAdjust {
            hue: 120.0,
            ..Default::default()
        });
        p.flush();
        let c = px(&p, 100, 60);
        assert!(c[1] > c[0] + 60, "red turned green: {c:?}");
        p.adjust_cancel();
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
        // commit is one undo step
        assert!(p.adjust_begin());
        p.adjust_preview(adjust::ColourAdjust {
            saturation: -1.0,
            ..Default::default()
        });
        assert!(p.adjust_commit());
        p.flush();
        let c = px(&p, 100, 60);
        assert!(c[0].abs_diff(c[1]) < 8, "grey: {c:?}");
        assert!(p.undo());
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
        // gradient
        assert!(p.adjust_begin());
        p.gradient_preview(adjust::Gradient::two(
            false,
            (0.0, 0.0),
            (256.0, 0.0),
            [0.0, 0.0, 1.0],
            1.0,
            [0.0, 0.0, 1.0],
            0.0,
        ));
        assert!(p.adjust_commit());
        p.flush();
        assert!(px(&p, 4, 10)[2] > 200 && px(&p, 4, 10)[0] < 40);
        assert!(px(&p, 250, 10)[0] > 240);
        assert!(!p.adjust_commit());
    }

    #[test]
    fn filters_preview_and_undo_in_one_step() {
        let mut p = Painter::new(256, 128);
        let mut fat = pen();
        fat.get_mut(BrushSetting::Radius).base_value = 2.5;
        line(&mut p, &fat, 60.0);
        p.flush();
        let before = p.rgba().to_vec();
        assert!(p.adjust_begin());
        p.filter_preview(filters::Filter::MotionBlur {
            angle: 90.0,
            distance: 30.0,
        });
        p.filter_preview(filters::Filter::Glitch {
            amount: 0.8,
            block: 6.0,
            seed: 1,
        });
        assert!(p.adjust_commit());
        p.flush();
        assert_ne!(p.rgba(), &before[..]);
        assert!(p.undo());
        p.flush();
        assert_eq!(p.rgba(), &before[..]);
    }

    #[test]
    fn imported_pictures_are_marked_and_stay_marked() {
        let mut p = Painter::new(100, 70);
        let b = pen();
        line(&mut p, &b, 20.0);
        let mut rgba = vec![0u8; 100 * 70 * 4];
        for y in 30..60 {
            for x in 10..90 {
                let i = (y * 100 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[0, 0, 255, 255]);
            }
        }
        assert_eq!(p.add_image_layer("photo", &rgba[..10]), 0, "wrong size");
        let id = p.add_image_layer("photo", &rgba);
        assert!(id > 0);
        p.flush();
        assert_eq!(px(&p, 50, 45), [0, 0, 255]);
        assert!(p.layers_json().contains(r#""name":"photo""#));
        assert!(p.layers_json().contains(r#""imported":true"#));
        // settings can't clear the mark
        let mut pr = props(&p, id);
        pr.imported = false;
        pr.opacity = 0.5;
        p.set_layer_props(id, pr, true);
        assert!(p.layers_json().contains(r#""imported":true"#));
        // merging it down passes the mark on; undo takes it back
        assert!(p.merge_down(id));
        assert!(p.layers_json().contains(r#""imported":true"#));
        assert!(p.undo());
        assert!(p.undo());
        assert!(p.undo());
        assert!(!p.layers_json().contains(r#""imported":true"#));
        p.flush();
        assert_eq!(px(&p, 50, 45), [255, 255, 255]);
    }

    #[test]
    fn layer_rgba_is_full_size_and_straight() {
        let mut p = Painter::new(100, 70);
        let mut rgba = vec![0u8; 100 * 70 * 4];
        let i = (35 * 100 + 50) * 4;
        rgba[i..i + 4].copy_from_slice(&[200, 100, 50, 128]);
        let id = p.add_image_layer("x", &rgba);
        let out = p.layer_rgba(id);
        assert_eq!(out.len(), rgba.len());
        for k in 0..4 {
            assert!(
                out[i + k].abs_diff(rgba[i + k]) <= 2,
                "{:?}",
                &out[i..i + 4]
            );
        }
        assert_eq!(out[0..4], [0, 0, 0, 0]);
        assert!(p.layer_rgba(999).is_empty());
    }

    #[test]
    fn restored_layers_and_masks_come_back_as_saved() {
        let mut p = Painter::new(100, 70);
        let mut rgba = vec![0u8; 100 * 70 * 4];
        let i = (35 * 100 + 50) * 4;
        rgba[i..i + 4].copy_from_slice(&[200, 100, 50, 255]);
        let id = p.restore_layer("Ink", &rgba, false);
        assert!(id > 0);
        assert!(p.layers_json().contains(r#""name":"Ink""#));
        assert!(!p.layers_json().contains(r#""imported":true"#));
        let back = p.layer_rgba(id);
        assert!(back[i].abs_diff(200) <= 2 && back[i + 3] == 255);
        // a mask: left half hidden (0), right half shown (255), a grey in the middle
        let mut gray = vec![255u8; 100 * 70];
        for y in 0..70 {
            for x in 0..50 {
                gray[y * 100 + x] = 0;
            }
        }
        gray[35 * 100 + 50] = 128;
        assert!(p.restore_mask(id, &gray));
        assert!(p.layers_json().contains(r#""mask":true"#));
        let m = p.mask_thumbnail(id, 100, 70);
        assert!(m[(10 * 100 + 10) * 4] < 5, "hidden");
        assert!(m[(10 * 100 + 90) * 4] > 250, "shown");
        assert!(m[(35 * 100 + 50) * 4].abs_diff(128) <= 3, "grey");
        assert!(!p.restore_mask(id, &gray[..10]));
    }

    #[test]
    fn hsv_conversion() {
        let (h, s, v) = rgb_to_hsv(1.0, 0.0, 0.0);
        assert_eq!((h, s, v), (0.0, 1.0, 1.0));
        let (h, _, _) = rgb_to_hsv(0.0, 0.0, 1.0);
        assert!((h - 2.0 / 3.0).abs() < 1e-6);
    }

    /// With restyling left to the app, a styled layer showing another drawing isn't styled
    /// whole here; what changes after is (and said); `flush` styles the rest first, and the
    /// picture is the one styled at once.
    #[test]
    fn deferred_restyling_ends_as_styling_at_once() {
        let make = |defer: bool| {
            let mut p = Painter::new(256, 128);
            let id = p.layers()[0].id;
            let mut fat = pen();
            fat.get_mut(BrushSetting::Radius).base_value = 2.5;
            line(&mut p, &fat, 40.0);
            let first = p.layer_drawing(id);
            let mut props = p.layers()[0].props.clone();
            props.style.stroke.on = true;
            props.style.stroke.size = 3.0;
            p.set_layer_props(id, props, false);
            let _ = p.take_changes();
            let second = p.new_drawing();
            assert!(p.show_drawings(&[id, second]));
            line(&mut p, &fat, 90.0);
            let _ = p.take_changes();
            p.set_defer_restyle(defer);
            assert!(p.show_drawings(&[id, first]));
            let ch = p.take_changes();
            (p, id, ch)
        };
        let (mut p, id, ch) = make(true);
        assert!(p.style_pending(id));
        assert!(
            ch.styled.iter().all(|(_, k)| k.is_empty()),
            "nothing styled whole"
        );
        assert!(p.layer_styled_tiles(id).is_empty());
        // a stroke after: styled around it, and said
        let mut fat = pen();
        fat.get_mut(BrushSetting::Radius).base_value = 2.5;
        line(&mut p, &fat, 100.0);
        let ch = p.take_changes();
        assert!(ch.styled.iter().any(|(l, k)| *l == id && !k.is_empty()));
        assert!(p.layer_styled_tile(id, (1, 1)).is_some());
        p.flush();
        assert!(!p.style_pending(id));
        let (mut q, _, _) = make(false);
        line(&mut q, &fat, 100.0);
        q.flush();
        assert_eq!(p.rgba(), q.rgba());
    }
}

/// A whole 16-bit picture (straight RGBA16, little-endian) cut into tiles at its depth.
fn rgba16_tiles(w: usize, h: usize, rgba16: &[u8]) -> TileMap {
    let ts = TILE_SIZE;
    let mut out = TileMap::new();
    let mut t = vec![0u8; ts * ts * 8];
    for ty in 0..h.div_ceil(ts) {
        for tx in 0..w.div_ceil(ts) {
            t.fill(0);
            for row in 0..ts {
                let y = ty * ts + row;
                if y >= h {
                    break;
                }
                let x0 = tx * ts;
                let n = ts.min(w - x0);
                let src = (y * w + x0) * 8;
                t[row * ts * 8..(row * ts + n) * 8].copy_from_slice(&rgba16[src..src + n * 8]);
            }
            if let Some(d) = decode_tile16(&t) {
                out.insert((tx as i32, ty as i32), d.0);
            }
        }
    }
    out
}

/// A picture's pixels (straight-alpha sRGB RGBA8, `w`×`h`; or RGBA16, 8 bytes a pixel) as
/// tiles (those with paint), a row of tiles on each core natively.
fn rgba_tiles(w: usize, h: usize, rgba: &[u8]) -> Option<TileMap> {
    // (a 16-bit picture: RGBA16, little-endian, 8 bytes a pixel)
    if rgba.len() == w * h * 8 {
        return Some(rgba16_tiles(w, h, rgba));
    }
    if rgba.len() != w * h * 4 {
        return None;
    }
    let ts = TILE_SIZE;
    let row = |ty: usize| -> Vec<(TileKey, Box<TilePixels>)> {
        let mut out = Vec::new();
        for tx in 0..w.div_ceil(ts) {
            let mut t = empty_tile();
            let mut any = false;
            for (py, trow) in t.iter_mut().enumerate() {
                let y = ty * ts + py;
                if y >= h {
                    break;
                }
                for (px, out) in trow.iter_mut().enumerate() {
                    let x = tx * ts + px;
                    if x >= w {
                        break;
                    }
                    let i = (y * w + x) * 4;
                    if rgba[i + 3] == 0 {
                        continue;
                    }
                    let c = [rgba[i], rgba[i + 1], rgba[i + 2]].map(|v| v as f32 / 255.0);
                    *out = premul_fix15(c, rgba[i + 3] as f32 / 255.0);
                    any = true;
                }
            }
            if any {
                out.push(((tx as i32, ty as i32), t));
            }
        }
        out
    };
    #[cfg(not(target_arch = "wasm32"))]
    let rows: Vec<Vec<(TileKey, Box<TilePixels>)>> = {
        use rayon::prelude::*;
        (0..h.div_ceil(ts)).into_par_iter().map(row).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let rows: Vec<Vec<(TileKey, Box<TilePixels>)>> = (0..h.div_ceil(ts)).map(row).collect();
    Some(rows.into_iter().flatten().collect())
}

/// 128 bits from a run of words: two multiply-rotate lanes with their own constants, and
/// the count (not for keeping secrets: for telling a changed tile from an unchanged one).
pub fn fingerprint_words(words: impl Iterator<Item = u64>) -> u128 {
    let (mut a, mut b, mut n) = (0x9E37_79B9_7F4A_7C15u64, 0xC2B2_AE3D_27D4_EB4Fu64, 0u64);
    for w in words {
        a = (a ^ w).wrapping_mul(0xFF51_AFD7_ED55_8CCD).rotate_left(31);
        b = (b ^ w.rotate_left(29))
            .wrapping_mul(0xC4CE_B9FE_1A85_EC53)
            .rotate_left(27);
        n += 1;
    }
    a ^= n;
    b ^= a.rotate_left(17);
    (u128::from(a) << 64) | u128::from(b)
}

/// [`fingerprint_words`] of bytes (eight at a time, the last ones padded).
pub fn fingerprint_bytes(b: &[u8]) -> u128 {
    let (words, rest) = b.as_chunks::<8>();
    let mut last = [0u8; 8];
    last[..rest.len()].copy_from_slice(rest);
    fingerprint_words(
        words
            .iter()
            .map(|w| u64::from_le_bytes(*w))
            .chain(std::iter::once(
                u64::from_le_bytes(last) ^ (rest.len() as u64) << 56,
            )),
    )
}

/// The drawings kept (not showing), and which of them changed since a save last asked: read
/// through as a map; every change to one goes through here and is noted.
#[derive(Default)]
struct Cels {
    map: HashMap<u32, TileMap>,
    changed: HashSet<u32>,
}

impl std::ops::Deref for Cels {
    type Target = HashMap<u32, TileMap>;
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl Cels {
    fn insert(&mut self, d: u32, t: TileMap) -> Option<TileMap> {
        self.changed.insert(d);
        self.map.insert(d, t)
    }

    fn remove(&mut self, d: &u32) -> Option<TileMap> {
        self.changed.insert(*d);
        self.map.remove(d)
    }

    fn get_mut(&mut self, d: &u32) -> Option<&mut TileMap> {
        self.changed.insert(*d);
        self.map.get_mut(d)
    }

    fn entry(&mut self, d: u32) -> std::collections::hash_map::Entry<'_, u32, TileMap> {
        self.changed.insert(d);
        self.map.entry(d)
    }

    fn retain(&mut self, mut keep: impl FnMut(&u32, &mut TileMap) -> bool) {
        let changed = &mut self.changed;
        self.map.retain(|d, t| {
            let k = keep(d, t);
            if !k {
                changed.insert(*d);
            }
            k
        });
    }

    /// A drawing going to show on a layer, as it is.
    fn take_out(&mut self, d: u32) -> Option<TileMap> {
        self.map.remove(&d)
    }

    /// A drawing no longer showing, as it was.
    fn put_back(&mut self, d: u32, t: TileMap) {
        self.map.insert(d, t);
    }
}

#[cfg(test)]
mod symmetry_tests {
    use super::{Symmetry, SymmetryMode};

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    /// S18-T46: radial up to 32 parts, mirrored (a kaleidoscope) or turned; the axis turns.
    #[test]
    fn radial_mirrors_or_turns_up_to_32_and_the_axis_turns() {
        let at = |mode, angle: f32, rotational| Symmetry {
            mode,
            cx: 100.0,
            cy: 100.0,
            angle,
            rotational,
        };
        // 32 turned parts: 31 copies, all as far from the centre
        let c = at(SymmetryMode::Radial(32), 0.0, true).copies(150.0, 100.0);
        assert_eq!(c.len(), 31);
        assert!(
            c.iter()
                .all(|p| ((p.0 - 100.0).hypot(p.1 - 100.0) - 50.0).abs() < 1e-3)
        );
        // (more than 32 is 32)
        assert_eq!(
            at(SymmetryMode::Radial(60), 0.0, true)
                .copies(150.0, 100.0)
                .len(),
            31
        );
        // mirrored: an odd count is made even; every other copy is the stroke mirrored
        let m = at(SymmetryMode::Radial(5), 0.0, false).copies(150.0, 110.0);
        assert_eq!(m.len(), 5);
        // the first copy is the stroke mirrored across the line a part round from upright
        // (−90° + 60° = −30°): from 0° to −60°
        let k = at(SymmetryMode::Radial(6), 0.0, false);
        let a = (-30f32).to_radians();
        let mirrored = k.copies(150.0, 100.0)[0];
        assert!(near(
            mirrored,
            (
                100.0 + 50.0 * (2.0 * a).cos(),
                100.0 + 50.0 * (2.0 * a).sin()
            )
        ));
        // the plain mirror, its axis upright; turned 90°, it mirrors top to bottom
        let v = at(SymmetryMode::Vertical, 0.0, false).copies(130.0, 70.0);
        assert!(near(v[0], (70.0, 70.0)), "{v:?}");
        let turned = at(SymmetryMode::Vertical, 90f32.to_radians(), false).copies(130.0, 70.0);
        assert!(near(turned[0], (130.0, 130.0)), "{turned:?}");
        // turning instead of mirroring: half round
        let r = at(SymmetryMode::Vertical, 0.0, true).copies(130.0, 70.0);
        assert!(near(r[0], (70.0, 130.0)), "{r:?}");
        // the quadrant: both mirrors and the turn half round
        let q = at(SymmetryMode::Quadrant, 0.0, false).copies(130.0, 70.0);
        assert_eq!(q.len(), 3);
        for want in [(70.0, 70.0), (130.0, 130.0), (70.0, 130.0)] {
            assert!(q.iter().any(|p| near(*p, want)), "{want:?} in {q:?}");
        }
        // as before for the plain kinds
        assert_eq!(
            Symmetry::new(SymmetryMode::Radial(4), 0.0, 0.0)
                .copies(10.0, 0.0)
                .len(),
            3
        );
    }
}

#[cfg(test)]
mod warp_commit_timing {
    use super::*;

    /// Drawing a 4K layer through a warp grid (what Done does; release, --ignored).
    #[test]
    #[ignore = "timing"]
    fn warp_commit_timing() {
        let (w, h) = (3840u32, 2160u32);
        let mut p = Painter::new(w, h);
        let id = p.add_layer("L");
        p.set_active_layer(id);
        p.replace_layer_rgba(id, &vec![200u8; (w * h * 4) as usize], false);
        let b = p.transform_begin();
        assert_eq!(b.len(), 4);
        let mut g = warp::Puppet::new([b[0], b[1], b[2], b[3]]);
        g.add_pin((100.0, 1000.0));
        let i = g.add_pin((3700.0, 1000.0));
        g.pins[i].at.1 -= 300.0;
        g.solve(8);
        let t = std::time::Instant::now();
        assert!(p.transform_preview_grid(&g.grid()));
        println!("commit draw: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        p.transform_commit();
    }
}

#[cfg(test)]
mod keep_tests {
    use super::*;

    /// A layer's picture: a band of `c`, `a` opaque, rows `y0..y1`.
    fn band(w: u32, h: u32, y0: u32, y1: u32, c: [u8; 3], a: u8) -> Vec<u8> {
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in y0..y1.min(h) {
            for x in 0..w {
                let o = ((y * w + x) * 4) as usize;
                px[o..o + 3].copy_from_slice(&c);
                px[o + 3] = if (x + y) % 7 == 0 { a / 2 } else { a };
            }
        }
        px
    }

    #[test]
    fn kept_frames_are_the_same_as_made_whole() {
        let (w, h) = (150, 90);
        let mut p = Painter::new(w, h);
        let mut ids = Vec::new();
        for i in 0..8u32 {
            let id = p.add_layer(&format!("L{i}"));
            assert!(p.replace_layer_rgba(
                id,
                &band(
                    w,
                    h,
                    i * 9,
                    i * 9 + 30,
                    [(40 * i) as u8, 200, (255 - 30 * i) as u8],
                    200
                ),
                false
            ));
            ids.push(id);
        }
        p.ensure_drawings();
        // blend modes in the backdrop, a clipped layer above it, a hidden one
        for (i, b) in [
            (1, Blend::Multiply),
            (3, Blend::Screen),
            (5, Blend::Overlay),
        ] {
            let mut pr = p
                .layers()
                .iter()
                .find(|l| l.id == ids[i])
                .unwrap()
                .props
                .clone();
            pr.blend = b;
            pr.opacity = 0.8;
            p.set_layer_props(ids[i], pr, false);
        }
        let mut pr = p
            .layers()
            .iter()
            .find(|l| l.id == ids[7])
            .unwrap()
            .props
            .clone();
        pr.clip = true;
        p.set_layer_props(ids[7], pr, false);
        // the top two animate: two drawings each, alternating
        let top = [ids[6], ids[7]];
        let first: Vec<u32> = top.iter().map(|l| p.layer_drawing(*l)).collect();
        let second: Vec<u32> = first.iter().map(|d| p.copy_drawing(*d)).collect();
        let mut keep = FrameKeep::new();
        let mut seen = Vec::new();
        for f in 0..6 {
            let pairs: Vec<u32> = top
                .iter()
                .zip(if f % 2 == 0 { &first } else { &second })
                .flat_map(|(l, d)| [*l, *d])
                .collect();
            let hidden = if f == 4 { vec![ids[2]] } else { vec![] };
            let whole = p.render_frame_moved(&pairs, 1, &hidden, &[]);
            let kept = p.render_frame_kept(&mut keep, &pairs, 1, &hidden, &[]);
            assert_eq!(whole, kept, "frame {f}");
            let half = p.render_frame_moved(&pairs, 2, &hidden, &[]);
            let kept_half = p.render_frame_kept(&mut keep, &pairs, 2, &hidden, &[]);
            assert_eq!(half, kept_half, "frame {f} at half size");
            seen.push((keep.kept(), keep.reused));
        }
        // the bottom layers were kept (the clipped top one stopped it below its base)
        let drawings: Vec<u32> = p.layers().iter().map(|l| l.drawing).collect();
        assert!(
            keep.reused > 0,
            "the backdrop was used again: (kept, reused) after each frame {seen:?}; steps (alike, kept, rebuilt) {:?}; layers' drawings {drawings:?}; first {first:?}, second {second:?}",
            keep.steps
        );
        assert!(keep.kept() >= KEEP_MIN);
    }

    #[test]
    fn a_layer_held_on_twos_is_never_kept() {
        let (w, h) = (64, 64);
        let mut p = Painter::new(w, h);
        let mut ids = Vec::new();
        for i in 0..4u32 {
            let id = p.add_layer(&format!("L{i}"));
            p.replace_layer_rgba(id, &band(w, h, i * 8, 40, [90, 120, 200], 255), false);
            ids.push(id);
        }
        p.ensure_drawings();
        let top = ids[3];
        let a = p.layer_drawing(top);
        let b = p.copy_drawing(a);
        let mut keep = FrameKeep::new();
        let mut rebuilt = 0;
        for f in 0..12 {
            let d = if (f / 2) % 2 == 0 { a } else { b };
            let pairs = [top, d];
            assert_eq!(
                p.render_frame_kept(&mut keep, &pairs, 1, &[], &[]),
                p.render_frame_moved(&pairs, 1, &[], &[]),
                "frame {f}"
            );
            rebuilt += keep.steps.last().is_some_and(|s| s.2) as u32;
        }
        // (the bottom layers made once; the top one never in the backdrop)
        assert!(
            keep.kept() >= KEEP_MIN && keep.kept() < 5,
            "{:?}",
            keep.steps
        );
        assert!(rebuilt <= 1, "made again {rebuilt} times: {:?}", keep.steps);
    }

    #[test]
    fn a_changed_drawing_is_forgotten() {
        let (w, h) = (64, 64);
        let mut p = Painter::new(w, h);
        let a = p.add_layer("a");
        let b = p.add_layer("b");
        let c = p.add_layer("c");
        for (i, id) in [a, b, c].into_iter().enumerate() {
            p.replace_layer_rgba(
                id,
                &band(w, h, i as u32 * 10, 40, [200, 50, 20], 255),
                false,
            );
        }
        p.ensure_drawings();
        let mut keep = FrameKeep::new();
        for _ in 0..3 {
            let _ = p.render_frame_kept(&mut keep, &[], 1, &[], &[]);
        }
        assert!(keep.kept() >= KEEP_MIN);
        // the bottom layer painted over (same drawing id): forgotten, and right again
        p.replace_layer_rgba(a, &band(w, h, 0, 64, [0, 0, 255], 255), false);
        keep.forget_drawing(p.layer_drawing(a));
        assert_eq!(keep.kept(), 0);
        assert_eq!(
            p.render_frame_kept(&mut keep, &[], 1, &[], &[]),
            p.render_frame(&[], 1, &[])
        );
    }
}
