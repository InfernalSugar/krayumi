//! The picture composited on the GPU ([`krayumi_gpu::Compositor`]): each layer's drawing
//! for the frame, its mask and the onion skin's drawings kept there as tiles, so going to
//! another frame mostly points the shader at other tiles instead of compositing on the CPU
//! and sending the whole picture up.
//!
//! - **What goes up:** a drawing once (all its tiles) when first shown; after that only
//!   tiles the painter says changed ([`brush::Painter::take_changes`]), each checked
//!   against what's there (a hash) so unchanged ones stay.
//! - **When a kept copy is out of date:** a drawing changed while not showing (undo on
//!   another frame, a new drawing in its place) is forgotten where the thumbnails and the
//!   onion skin learn of it ([`super::Frames::mark`]), and so is a drawing a layer stopped
//!   showing with changes not yet taken.
//! - **Adjustment layers** are the shader's too (their change, its tables, through their
//!   mask and opacity, as the brush engine's `colour_op`).
//! - **A mask being painted** shows as any mask does (strokes on it are painted on the
//!   GPU's copy of it, [`stroke_source`]).
//! - **A styled layer** shows its styled pixels, made by the painter; a stroke on it is
//!   painted on the GPU's copy of its own pixels, put there when the stroke begins
//!   ([`hold_stroke_source`]) and kept up to date from then on.
//! - **What stays on the CPU:** more layers than the GPU
//!   takes (128; 32 on a canvas past about 5800 × 5800, `krayumi_gpu::max_gpu_layers_for`):
//!   the painter composites, as before ([`super::picture`]). Exports and PNGs are always
//!   the CPU's.

use krayumi_gpu::{Compositor, Gpu, GpuLayer, OnionLayer};

use super::{Engine, load_drawings, onion_entries, setup, show};
use crate::state::State;

/// The GPU's share of [`super::Frames`].
#[derive(Debug, Default)]
pub struct GpuFrames {
    /// the GPU makes the picture now
    pub on: bool,
    /// the painter's history count when last composited
    edits: u64,
    /// the document it's for (`State::doc_id`)
    doc: u32,
    /// each layer's source (and mask's) last composited
    last: Vec<(u64, Option<u64>)>,
    /// drawings that changed (thumbnails made again): forgotten before the next frame unless
    /// a layer shows them (then their changes come tile by tile)
    pub(super) forget: Vec<u64>,
    /// sources to forget before the next frame whatever shows (changes not taken)
    forget_now: Vec<u64>,
    /// tiles changed some other way since the last frame (`Changes::other`)
    other: Vec<(i32, i32)>,
    /// drawings going up ahead
    pub warm: Warm,
    /// the frame's (layer, drawing) pairs as the GPU shows them, when the painter doesn't
    /// show them yet ([`super::catch_up`]), and since when
    pub view: Option<Vec<u32>>,
    pub view_at: Option<std::time::Instant>,
    /// the painter is catching up (it shows the drawings, whatever the GPU has)
    pub catching_up: bool,
    /// the GPU couldn't make a frame: the CPU does until then
    cpu_until: Option<std::time::Instant>,
    /// the GPU hadn't room for this document's layers as they were (see [`room_sig`]): the
    /// CPU makes its frames until they change (trying again every few seconds would
    /// cost a whole catch-up of the painter's picture each time)
    no_room: Option<RoomSig>,
    /// when the pen or mouse last reached the canvas, or a key went to another frame
    /// (catching up waits for a pause)
    pub input_at: Option<std::time::Instant>,
    /// tiles of the painter's own picture composited a tick while it catches up: as many as
    /// take about [`CATCH_UP_MS`] (a tile of many layers with adjustments costs more)
    pub catch_up_tiles: usize,
    /// styled layers: the style each was last composited with, the styled sources made for
    /// it (forgotten when its style or mask changes), and what styling another of its
    /// drawings takes
    styles: std::collections::HashMap<u32, brush::style::LayerStyle>,
    styled: std::collections::HashMap<u32, std::collections::HashSet<u64>>,
    jobs: std::collections::HashMap<u32, brush::StyleJob>,
}

impl GpuFrames {
    /// Drawings not wanted on the GPU any more (a cut the whole scene's play has left): let
    /// go before the next frame, so only the cuts around the one playing are held.
    pub fn let_go(&mut self, drawings: impl Iterator<Item = u32>) {
        for d in drawings {
            self.forget_now.push(drawing_source(d));
            self.forget_now.push(styled_source(d));
        }
        self.warm.done = None;
    }

    /// A layer's mask changed from outside (drawing together): the GPU's copy goes up again.
    pub fn forget_mask(&mut self, layer: u32) {
        self.forget_now.push(mask_source(layer));
    }
}

/// How long the pen rests before the painter's own picture catches up (it takes the
/// window's thread a few milliseconds a tick: not between strokes).
pub const INPUT_QUIET: std::time::Duration = std::time::Duration::from_millis(400);

/// How long the CPU composites after the GPU couldn't (no room for a frame's tiles).
const BACK_OFF: std::time::Duration = std::time::Duration::from_secs(3);

/// Tiles of the painter's own picture composited a tick while it catches up (about 0.8 ms
/// of the window's thread: a press landing behind it waits no longer than that).
pub const CATCH_UP_TILES: usize = 32;

/// What a tick of the painter's catching up may take of the window's thread.
pub const CATCH_UP_MS: f64 = 0.8;

/// The painter's own picture catches up a little: about [`CATCH_UP_MS`] of tiles, the count
/// following what the last took.
pub fn catch_up_some(e: &mut Engine) {
    let g = &mut e.frames.gpu;
    if g.catch_up_tiles == 0 {
        g.catch_up_tiles = CATCH_UP_TILES;
    }
    let n = g.catch_up_tiles;
    let t = std::time::Instant::now();
    e.painter.flush_some(n);
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let g = &mut e.frames.gpu;
    if ms > CATCH_UP_MS * 1.5 {
        g.catch_up_tiles = (n / 2).max(1);
    } else if ms < CATCH_UP_MS / 2.0 {
        g.catch_up_tiles = (n * 2).min(4 * CATCH_UP_TILES);
    }
}

/// Whether the painter's own picture is to catch up now: the GPU makes the picture, the
/// frame rests (not playing, not scrubbing, no stroke) and tiles are left.
pub fn painter_behind(e: &Engine, s: &State) -> bool {
    e.frames.gpu.on
        && !s.playing
        && e.frames.gpu.view.is_none()
        && !e.is_stroking()
        && e.painter.stale_tiles() > 0
        && !e.painter.styles_pending()
        && e.frames
            .gpu
            .input_at
            .is_none_or(|t| t.elapsed() >= INPUT_QUIET)
}

/// Whether the pen or mouse has rested on the canvas long enough for work that would take
/// the window's thread between strokes.
pub fn pen_quiet(e: &Engine) -> bool {
    e.frames
        .gpu
        .input_at
        .is_none_or(|t| t.elapsed() >= INPUT_QUIET)
}

/// When the pen will have rested long enough ([`pen_quiet`]).
pub fn quiet_at(e: &Engine) -> std::time::Instant {
    let now = std::time::Instant::now();
    e.frames
        .gpu
        .input_at
        .map_or(now, |t| (t + INPUT_QUIET).max(now))
}

/// When the painter's own picture is next to catch up (see [`painter_behind`]).
pub fn catch_up_at(e: &Engine, s: &State) -> Option<std::time::Instant> {
    let g = &e.frames.gpu;
    let waiting = g.on
        && !s.playing
        && g.view.is_none()
        && !e.is_stroking()
        && e.painter.stale_tiles() > 0
        && !e.painter.styles_pending();
    let now = std::time::Instant::now();
    waiting.then(|| {
        (now + std::time::Duration::from_millis(8)).max(g.input_at.map_or(now, |t| t + INPUT_QUIET))
    })
}

/// How long a frame rests before the painter shows its drawings too.
pub const REST: std::time::Duration = std::time::Duration::from_millis(80);

/// Whether a frame change may be shown by the GPU alone for now (the painter catching up
/// later).
pub fn lazy(e: &Engine) -> bool {
    e.frames.gpu.on && !e.frames.gpu.catching_up && can(e) && !e.painter.transforming()
}

/// The picture: made on the GPU (whether anything is to be composited), or the painter's
/// (as [`super::picture`] gives it).
pub enum Pic<'a> {
    Gpu(bool),
    Cpu(Option<(&'a [u8], [u32; 4])>),
}

/// A drawing's id as a source; a layer showing no drawing yet, and a layer's mask, have ids
/// of their own.
fn drawing_source(d: u32) -> u64 {
    d as u64
}
fn layer_source(layer: u32) -> u64 {
    1 << 32 | layer as u64
}
pub(crate) fn mask_source(layer: u32) -> u64 {
    2 << 32 | layer as u64
}
/// A drawing as a styled layer shows it (its style and mask drawn in), and a styled layer
/// showing no drawing yet.
fn styled_source(d: u32) -> u64 {
    3 << 32 | d as u64
}
fn styled_layer_source(layer: u32) -> u64 {
    4 << 32 | layer as u64
}
pub(crate) fn styled_of(drawing: u32, layer: u32) -> u64 {
    if drawing != 0 {
        styled_source(drawing)
    } else {
        styled_layer_source(layer)
    }
}

/// What styling another drawing as layer `layer` does takes (kept while its style and mask
/// stay as they are).
fn job_for(e: &mut Engine, layer: u32) -> Option<brush::StyleJob> {
    if let Some(j) = e.frames.gpu.jobs.get(&layer) {
        return Some(j.clone());
    }
    let j = e.painter.style_job(layer)?;
    e.frames.gpu.jobs.insert(layer, j.clone());
    Some(j)
}

fn is_styled_in(p: &brush::Painter, id: u32) -> bool {
    p.layers()
        .iter()
        .any(|l| l.id == id && l.props.style.any() && l.props.adjust.is_none())
}

/// An empty cel (the GPU's view of a frame where a layer shows nothing).
const NOTHING: u64 = u64::MAX;

pub(crate) fn source_of(drawing: u32, layer: u32) -> u64 {
    if drawing != 0 {
        drawing_source(drawing)
    } else {
        layer_source(layer)
    }
}

/// What a stroke on layer `layer` paints on the GPU: the drawing it shows, or its mask while
/// that's painted.
pub(crate) fn stroke_source(p: &brush::Painter, layer: u32) -> u64 {
    if p.is_editing_mask() && p.active_layer() == layer {
        mask_source(layer)
    } else {
        source_of(p.layer_drawing(layer), layer)
    }
}

/// What a stroke on layer `layer` paints ([`stroke_source`]) put on the GPU if it isn't
/// there (a styled layer's own pixels, or its mask, aren't what the frame shows): all its
/// tiles, as the painter has them. Whether it's there.
pub(crate) fn hold_stroke_source(
    p: &brush::Painter,
    gpu: &Gpu,
    comp: &mut Compositor,
    layer: u32,
) -> bool {
    let src = stroke_source(p, layer);
    // (moved off the GPU with the bottom layers: up again now, from the painter, for the
    // stroke to be the GPU's)
    if comp.is_parked(src) {
        comp.forget(src);
    }
    if comp.holds(src) {
        return true;
    }
    let tiles = p.painted_tiles(layer);
    if !comp.room(tiles.len()) {
        return false;
    }
    comp.start(src);
    for (k, px) in tiles {
        if comp.put_tile(gpu, src, k, Some(px)).is_err() {
            comp.forget(src);
            return false;
        }
    }
    true
}

/// What the GPU styles a stroke on styled layer `layer` from, put there if it isn't: the
/// layer's own pixels and its mask (the frame shows only its styled pixels). Whether they're
/// there.
pub(crate) fn hold_style_sources(
    p: &brush::Painter,
    gpu: &Gpu,
    comp: &mut Compositor,
    layer: u32,
) -> bool {
    let up = |comp: &mut Compositor, src: u64, tiles: Vec<((i32, i32), &krayumi_gpu::TilePx)>| {
        // (moved off with the bottom layers: up again now)
        if comp.is_parked(src) {
            comp.forget(src);
        }
        if comp.holds(src) {
            return true;
        }
        if !comp.room(tiles.len()) {
            return false;
        }
        comp.start(src);
        let ok = tiles
            .into_iter()
            .all(|(k, px)| comp.put_tile(gpu, src, k, Some(px)).is_ok());
        if !ok {
            comp.forget(src);
        }
        ok
    };
    let raw = source_of(p.layer_drawing(layer), layer);
    let has_mask = p.layers().iter().any(|l| l.id == layer && l.has_mask());
    up(comp, raw, p.layer_tiles(layer))
        && (!has_mask || up(comp, mask_source(layer), p.mask_tiles(layer)))
}

/// Before the painter shows other drawings: the changes not taken yet belong to the
/// drawings showing now, which stop showing, so their GPU copies are forgotten.
pub(super) fn before_show(e: &mut Engine) {
    if !e.frames.gpu.on {
        return;
    }
    let ch = e.painter.take_changes();
    if ch.colour.is_empty() && ch.mask.is_empty() && ch.other.is_empty() {
        return;
    }
    let active = e.painter.active_layer();
    let layers = e.painter.composite_layers();
    let src = |id: u32| {
        layers
            .iter()
            .find(|l| l.id == id)
            .map(|l| source_of(l.drawing, l.id))
    };
    let g = &mut e.frames.gpu;
    let styled_src = |id: u32| {
        layers
            .iter()
            .find(|l| l.id == id)
            .map(|l| styled_of(l.drawing, l.id))
    };
    for (id, _) in &ch.colour {
        g.forget_now.extend(src(*id));
        g.forget_now.extend(styled_src(*id));
    }
    for (id, _) in &ch.mask {
        g.forget_now.push(mask_source(*id));
        g.forget_now.extend(styled_src(*id));
    }
    if !ch.other.is_empty() {
        g.forget_now.extend(src(active));
        g.forget_now.push(mask_source(active));
        // (and its styled pixels; other styled layers' are only restyled, their drawings'
        // pixels unchanged)
        g.forget_now.extend(styled_src(active));
        g.other.extend(ch.other);
    }
}

/// After the painter showed other drawings: what it marked is only where they are (the
/// compositor finds that itself).
pub(super) fn after_show(e: &mut Engine) {
    if e.frames.gpu.on {
        let _ = e.painter.take_changes();
    }
}

/// Whether the GPU can composite the painter's layers as they are.
fn can(e: &Engine) -> bool {
    let layers = e.painter.composite_layers();
    // (adjustment layers are the shader's too; a styled layer shows its styled pixels; a
    // mask being painted shows as a mask does)
    let editing = e
        .painter
        .is_editing_mask()
        .then(|| e.painter.active_layer());
    let shown = |l: &brush::LayerComposite| {
        e.painter.layers().iter().any(|p| {
            p.id == l.id
                && (p.props.adjust.is_some() || p.props.style.any() || editing == Some(l.id))
        })
    };
    // (groups with a blend of their own are put together on the GPU too, where the painter
    // can say in order where each starts and ends: `Painter::composite_plan`)
    let entries = if e.painter.has_isolated_groups() {
        e.painter
            .composite_plan(krayumi_gpu::MAX_GROUP_DEPTH)
            .map_or(usize::MAX, |p| p.len())
    } else {
        layers.len()
    };
    entries <= krayumi_gpu::max_gpu_layers_for(e.painter.width(), e.painter.height())
        && layers.iter().all(|l| l.plain || shown(l))
        && std::env::var_os("KRAYUMI_CPU_LAYERS").is_none()
}

/// The canvas's picture, composited on the GPU into `comp` where it can be (see the
/// module's notes), the painter's otherwise.
pub fn picture<'a>(e: &'a mut Engine, s: &State, gpu: &Gpu, comp: &mut Compositor) -> Pic<'a> {
    // (the GPU stroke's tiles the last frame read back, landed; the next read with this one)
    e.gpu_reads_land_with(gpu, comp);
    if !e.frames.ready {
        setup(e, s);
    }
    show(e, s);
    let resting = e
        .frames
        .gpu
        .cpu_until
        .is_some_and(|t| std::time::Instant::now() < t);
    let no_room = e.frames.gpu.no_room.is_some_and(|r| r == room_sig(e, s));
    if resting
        || no_room
        || !can(e)
        || (comp.width, comp.height) != (e.painter.width(), e.painter.height())
    {
        return cpu(e, s);
    }
    match compose(e, s, gpu, comp) {
        Ok(changed) => Pic::Gpu(changed),
        Err(krayumi_gpu::Error::Missing(what)) if what.starts_with("room") => {
            comp.forget_all();
            e.frames.gpu.no_room = Some(room_sig(e, s));
            cpu(e, s)
        }
        // (no room for this frame's tiles, or the GPU failed: the CPU makes it, for a while,
        // so a frame too big for the GPU isn't sent up again and again)
        Err(_) => {
            comp.forget_all();
            e.frames.gpu.cpu_until = Some(std::time::Instant::now() + BACK_OFF);
            cpu(e, s)
        }
    }
}

/// What the GPU's room depends on: the document, its size, and how many layers it shows.
type RoomSig = (u32, u32, u32, usize);

fn room_sig(e: &Engine, s: &State) -> RoomSig {
    let shown = e
        .painter
        .layers()
        .iter()
        .filter(|l| l.props.visible)
        .count();
    (s.doc_id, e.painter.width(), e.painter.height(), shown)
}

fn cpu<'a>(e: &'a mut Engine, s: &State) -> Pic<'a> {
    e.painter.set_defer_restyle(false);
    if e.frames.gpu.on {
        e.frames.gpu.on = false;
        super::catch_up(e, s);
        // (the painter's picture catches up with everything the GPU did meanwhile)
        e.frames.full = true;
    }
    Pic::Cpu(super::picture(e, s))
}

fn compose(
    e: &mut Engine,
    s: &State,
    gpu: &Gpu,
    comp: &mut Compositor,
) -> krayumi_gpu::Result<bool> {
    let showed = std::mem::take(&mut e.frames.showed);
    if !e.frames.gpu.on || e.frames.gpu.doc != s.doc_id {
        // starting (again): nothing kept is known to be as the painter has it
        comp.forget_all();
        let _ = e.painter.take_changes();
        let g = &mut e.frames.gpu;
        *g = GpuFrames {
            on: true,
            doc: s.doc_id,
            edits: e.painter.edits(),
            ..Default::default()
        };
    }
    comp.begin_frame();
    // (bottom layers moved off the GPU and wanted back go up again below, as any source not
    // there; the GPU getting full: the bottom layers the prefix holds moved off, #964)
    comp.take_unpark();
    // (a styled layer showing another drawing isn't styled whole on this thread: the GPU
    // has it styled ahead, on other threads; the painter's own picture is behind for it
    // until something needs that, which flushes it)
    e.painter.set_defer_restyle(true);
    let ch = e.painter.take_changes();
    let layers = e.painter.composite_layers();
    let active = e.painter.active_layer();
    let active_drawing = e.painter.layer_drawing(active);
    let any =
        !ch.colour.is_empty() || !ch.mask.is_empty() || !ch.other.is_empty() || !ch.kept.is_empty();
    if any && !showed && !s.playing && active_drawing != 0 {
        // paint (a stroke, a fill): the active layer's drawing changed (its thumbnail is made
        // again once the stroke ends)
        e.frames.painted = Some(active_drawing);
    }
    let g = &mut e.frames.gpu;
    // (a drawing a layer shows is kept up to date tile by tile from the painter's changes:
    // its strokes, its undo; only one changed out of sight is sent up again)
    for id in std::mem::take(&mut g.forget) {
        let showing = layers
            .iter()
            .any(|l| l.drawing != 0 && drawing_source(l.drawing) == id);
        if !showing {
            comp.forget(id);
            comp.forget(styled_source(id as u32));
        }
    }
    for id in std::mem::take(&mut g.forget_now) {
        comp.forget(id);
    }
    // a styled layer whose style or mask changed: what was styled the old way goes
    let styled: Vec<bool> = layers
        .iter()
        .map(|l| is_styled_in(&e.painter, l.id))
        .collect();
    for (l, st) in layers.iter().zip(&styled) {
        let style = e
            .painter
            .layers()
            .iter()
            .find(|p| p.id == l.id)
            .map(|p| p.props.style)
            .unwrap_or_default();
        let masked = ch.mask.iter().any(|(id, _)| *id == l.id);
        let g = &mut e.frames.gpu;
        if !*st || g.styles.get(&l.id) != Some(&style) || masked {
            for src in g.styled.remove(&l.id).unwrap_or_default() {
                comp.forget(src);
            }
            g.jobs.remove(&l.id);
            if *st {
                g.styles.insert(l.id, style);
            } else {
                g.styles.remove(&l.id);
            }
        }
    }
    let g = &mut e.frames.gpu;
    // each layer's source: what the painter shows, or the GPU's own view of the frame
    let view = g.view.clone().unwrap_or_default();
    let viewed = |l: &brush::LayerComposite| {
        view.chunks(2)
            .find(|p| p[0] == l.id)
            .map(|p| p[1])
            .filter(|d| *d != l.drawing)
    };
    // (a hidden layer isn't sent up: it shows nothing, and its tiles, if the GPU still has
    // them, are the first to make room (#964); shown again, it goes up from the painter if
    // they were let go. Not one a shown layer is clipped to: its pixels hold that one in)
    let off: Vec<bool> = (0..layers.len())
        .map(|i| {
            !layers[i].visible && !layers[i].clip && !layers.get(i + 1).is_some_and(|n| n.clip)
        })
        .collect();
    let now: Vec<(u64, Option<u64>)> = layers
        .iter()
        .zip(&styled)
        .zip(&off)
        .map(|((l, st), &off)| {
            if off {
                return (NOTHING, None);
            }
            if *st {
                // (its mask is in its styled pixels)
                let src = match viewed(l) {
                    Some(0) => NOTHING,
                    Some(d) => styled_source(d),
                    None => styled_of(l.drawing, l.id),
                };
                return (src, None);
            }
            let src = match viewed(l) {
                Some(0) => NOTHING,
                Some(d) => drawing_source(d),
                None => source_of(l.drawing, l.id),
            };
            (src, l.has_mask.then(|| mask_source(l.id)))
        })
        .collect();
    // the GPU getting full: the bottom layers the prefix holds moved off it (their own
    // pixels and masks; not a styled layer's, made otherwise), #964
    if comp.tight() {
        let plain: std::collections::HashSet<u64> = now
            .iter()
            .zip(&styled)
            .filter(|(_, st)| !**st)
            .flat_map(|((src, mask), _)| [Some(*src), *mask])
            .flatten()
            .filter(|&id| id != NOTHING)
            .collect();
        comp.park_bottom(&|id| plain.contains(&id));
    }
    // an edit and another drawing in one go: what stopped showing may hold it
    let edits = e.painter.edits();
    if edits != g.edits {
        for (was, _) in &g.last {
            if !now.iter().any(|n| n.0 == *was) {
                comp.forget(*was);
            }
        }
        g.edits = edits;
    }
    let mut other = std::mem::take(&mut g.other);
    other.extend(ch.other.iter().copied());
    let p = &e.painter;
    // tiles that changed, on layers showing what they showed
    for (id, keys) in &ch.colour {
        let Some(l) = layers.iter().find(|l| l.id == *id) else {
            continue;
        };
        // (a styled layer shows its styled pixels; its own are here only for strokes the GPU
        // paints on it, kept up to date while they're held)
        let src = source_of(l.drawing, l.id);
        if is_styled_in(p, l.id) {
            if comp.holds(src) {
                for &k in keys {
                    comp.put_tile(gpu, src, k, p.layer_tile(l.id, k))?;
                }
            }
            continue;
        }
        // (a hidden layer's kept in step while the GPU still has it, without counting as
        // wanted in this frame)
        let here = if l.visible {
            comp.has(src)
        } else {
            comp.holds(src)
        };
        if here {
            for &k in keys {
                comp.put_tile(gpu, src, k, p.layer_tile(l.id, k))?;
            }
        }
    }
    for (id, keys) in &ch.mask {
        let src = mask_source(*id);
        if comp.holds(src) {
            for &k in keys {
                comp.put_tile(gpu, src, k, p.mask_tile(*id, k))?;
            }
        }
    }
    // changed some other way: tools writing straight into the active layer (a transform,
    // liquify); anything else there is only a setting
    if !other.is_empty()
        && let Some(l) = layers.iter().find(|l| l.id == active)
    {
        let src = source_of(l.drawing, l.id);
        if comp.has(src) {
            for &k in &other {
                comp.put_tile(gpu, src, k, p.layer_tile(l.id, k))?;
            }
        }
        if l.has_mask && comp.has(mask_source(l.id)) {
            for &k in &other {
                comp.put_tile(gpu, mask_source(l.id), k, p.mask_tile(l.id, k))?;
            }
        }
    }
    // styled layers showing what the painter shows: the styled tiles the painter made again
    // (around a stroke, a mask change)
    for (l, (src, _)) in layers.iter().zip(&now) {
        if !is_styled_in(p, l.id) || viewed(l).is_some() || !comp.has(*src) {
            continue;
        }
        for (_, keys) in ch.styled.iter().filter(|(id, _)| *id == l.id) {
            for &k in keys {
                comp.put_tile(gpu, *src, k, p.layer_styled_tile(l.id, k))?;
            }
        }
    }
    comp.invalidate(&other);
    // every source this frame shows, there (drawings the painter doesn't have brought in)
    let missing: Vec<u32> = layers
        .iter()
        .zip(&now)
        .filter_map(|(l, (src, _))| viewed(l).filter(|_| !comp.has(*src)))
        .filter(|&d| d != 0 && !p.has_drawing(d))
        .collect();
    if !missing.is_empty() {
        load_drawings(e, &missing);
    }
    for (l, (src, _)) in layers.iter().zip(&now) {
        let src = *src;
        if src != NOTHING && !comp.has(src) && is_styled_in(&e.painter, l.id) {
            // a styled layer: its styled pixels (another drawing's styled here, now: going
            // up ahead styles them before they're wanted)
            comp.start(src);
            // (the painter's own styled pixels are left to the threads styling ahead: from
            // them only once they're there)
            let pending = e.painter.style_pending(l.id);
            match viewed(l).or(pending.then_some(l.drawing)) {
                Some(d) => {
                    let job = job_for(e, l.id);
                    let p = &e.painter;
                    let tiles = job
                        .map(|j| j.run(p.drawing_tiles_px(d)))
                        .unwrap_or_default();
                    for (k, px) in &tiles {
                        comp.put_tile(gpu, src, *k, Some(&**px))?;
                    }
                }
                None => {
                    for (k, px) in e.painter.layer_styled_tiles(l.id) {
                        comp.put_tile(gpu, src, k, Some(px))?;
                    }
                }
            }
            e.frames.gpu.styled.entry(l.id).or_default().insert(src);
        }
    }
    let p = &e.painter;
    for (l, (src, _)) in layers.iter().zip(&now) {
        let src = *src;
        if src != NOTHING && !comp.has(src) {
            comp.start(src);
            let tiles = match viewed(l) {
                Some(d) => p.drawing_tiles_px(d),
                None => p.layer_tiles(l.id),
            };
            for (k, px) in tiles {
                comp.put_tile(gpu, src, k, Some(px))?;
            }
        }
        if src != NOTHING && l.has_mask && !comp.has(mask_source(l.id)) {
            comp.start(mask_source(l.id));
            for (k, px) in p.mask_tiles(l.id) {
                comp.put_tile(gpu, mask_source(l.id), k, Some(px))?;
            }
        }
    }
    let entries = if super::overlays_on(s) {
        onion_entries(s)
    } else {
        Vec::new()
    };
    let missing: Vec<u32> = entries
        .chunks(3)
        .map(|x| x[0])
        .filter(|d| !comp.has(drawing_source(*d)))
        .collect();
    if !missing.is_empty() {
        load_drawings(e, &missing);
    }
    let shifts = super::onion::shifts_of(s, &entries);
    let p = &e.painter;
    let mut onion = Vec::new();
    for (x, shift) in entries.chunks(3).zip(shifts) {
        let (d, c, o) = (x[0], x[1], x[2]);
        if !p.has_drawing(d) && !comp.has(drawing_source(d)) {
            continue;
        }
        if !comp.has(drawing_source(d)) {
            comp.start(drawing_source(d));
            for (k, px) in p.drawing_tiles_px(d) {
                comp.put_tile(gpu, drawing_source(d), k, Some(px))?;
            }
        }
        onion.push(OnionLayer {
            source: drawing_source(d),
            tint: super::onion::tint_of(c),
            opacity: o,
            shift,
        });
    }
    // the adjustment layers' changes, numbered in order
    let mut adjusts = Vec::new();
    let adjust_of: Vec<Option<u32>> = e
        .painter
        .layers()
        .iter()
        .map(|pl| {
            pl.props.adjust.as_deref().map(|a| {
                adjusts.push(krayumi_gpu::GpuAdjust {
                    hue: a.hue,
                    saturation: a.saturation,
                    brightness: a.brightness,
                    contrast: a.contrast,
                    recolour: a.recolour,
                    tone: a.tone,
                    map: a.map,
                    balance: a.balance,
                });
                adjusts.len() as u32 - 1
            })
        })
        .collect();
    comp.set_adjusts(&adjusts);
    let layer = |i: usize, l: &brush::LayerComposite| {
        let (src, mask) = now[i];
        GpuLayer {
            adjust: adjust_of.get(i).copied().flatten(),
            source: src,
            mask,
            opacity: l.opacity,
            blend: l.blend.index(),
            visible: l.visible,
            clip: l.clip,
            group: 0,
        }
    };
    // (groups with a blend of their own: where each starts and ends, its layers' opacities
    // and eyes as they count inside it)
    let plan = e
        .painter
        .has_isolated_groups()
        .then(|| e.painter.composite_plan(krayumi_gpu::MAX_GROUP_DEPTH))
        .flatten();
    let frame: Vec<GpuLayer> = match plan {
        None => layers
            .iter()
            .enumerate()
            .map(|(i, l)| layer(i, l))
            .collect(),
        Some(plan) => plan
            .iter()
            .filter_map(|c| match c {
                brush::Composite::Layer(l) => {
                    let i = layers.iter().position(|x| x.id == l.id)?;
                    Some(layer(i, l))
                }
                brush::Composite::GroupStart(_) => Some(GpuLayer {
                    adjust: None,
                    source: NOTHING,
                    mask: None,
                    opacity: 1.0,
                    blend: 0,
                    visible: true,
                    clip: false,
                    group: 1,
                }),
                brush::Composite::GroupEnd {
                    blend,
                    opacity,
                    visible,
                    ..
                } => Some(GpuLayer {
                    adjust: None,
                    source: NOTHING,
                    mask: None,
                    opacity: *opacity,
                    blend: blend.index(),
                    visible: *visible,
                    clip: false,
                    group: 2,
                }),
            })
            .collect(),
    };
    comp.set_frame(gpu, &frame, &onion);
    // (bottom layers moved off the GPU wanted back for this frame: up again now, from the
    // painter, and the frame said again with them, so nothing waits)
    if comp.wants_parked_back() {
        let p = &e.painter;
        for (l, (src, mask)) in layers.iter().zip(&now) {
            if *src != NOTHING && !comp.has(*src) {
                comp.start(*src);
                let tiles = match viewed(l) {
                    Some(d) => p.drawing_tiles_px(d),
                    None => p.layer_tiles(l.id),
                };
                for (k, px) in tiles {
                    comp.put_tile(gpu, *src, k, Some(px))?;
                }
            }
            if let Some(m) = *mask
                && !comp.has(m)
            {
                comp.start(m);
                for (k, px) in p.mask_tiles(l.id) {
                    comp.put_tile(gpu, m, k, Some(px))?;
                }
            }
        }
        comp.set_frame(gpu, &frame, &onion);
    }
    e.frames.gpu.last = now;
    Ok(comp.pending())
}

/// A drawing decoded for the GPU (on another thread), with what the store had.
type WarmedOne = (u32, std::sync::Arc<super::store::Kept>, Up);

/// A drawing's tiles going up ahead: as decoded, or styled as its layer shows it (for a
/// styled layer, then the source is the styled one).
enum Up {
    Raw(Vec<((i32, i32), brush::DecodedTile)>),
    /// (its layer; styled from the painter's copy: the painter's edit count then)
    Styled(
        u32,
        Option<u64>,
        Vec<((i32, i32), Box<krayumi_gpu::TilePx>)>,
    ),
}

impl Up {
    fn len(&self) -> usize {
        match self {
            Up::Raw(t) => t.len(),
            Up::Styled(_, _, t) => t.len(),
        }
    }
}
type Warmed = Vec<WarmedOne>;

/// Going up ahead: the drawings of the frames around this one (nearest first, the whole cut
/// in the end, as long as the GPU has room) go up between frames and while nothing else
/// happens, decoded from the store on another thread (those the painter has, from it), and
/// let go of on the CPU once up. Showing them later then only points the shader at them.
#[derive(Default)]
pub struct Warm {
    /// drawings being decoded
    job: Option<std::sync::mpsc::Receiver<Warmed>>,
    /// decoded, to go up
    ready: std::collections::VecDeque<WarmedOne>,
    /// the GPU was full, on this frame (it's tried again on another)
    full: Option<u32>,
    /// nothing left to send (for this frame)
    pub(super) done: Option<u32>,
}

impl std::fmt::Debug for Warm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Warm")
            .field("decoding", &self.job.is_some())
            .field("ready", &self.ready.len())
            .field("full", &self.full)
            .field("done", &self.done)
            .finish()
    }
}

impl Warm {
    /// Whether it has something to do (a wake is wanted soon).
    pub fn busy(&self) -> bool {
        self.job.is_some() || !self.ready.is_empty()
    }
}

/// Drawings sent up ahead (see [`Warm`]) for at most `budget`. Whether there's more to do.
pub fn ahead(
    e: &mut Engine,
    s: &State,
    gpu: &Gpu,
    comp: &mut Compositor,
    budget: std::time::Duration,
) -> bool {
    if !e.frames.gpu.on || e.is_stroking() || !can(e) {
        return false;
    }
    let until = std::time::Instant::now() + budget;
    let w = &mut e.frames.gpu.warm;
    if let Some(rx) = &w.job {
        match rx.try_recv() {
            Ok(v) => {
                w.ready.extend(v);
                w.job = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => w.job = None,
        }
    }
    // what's decoded goes up (if still as the store has it)
    while let Some((d, kept, tiles)) = e.frames.gpu.warm.ready.pop_front() {
        if std::time::Instant::now() > until {
            e.frames.gpu.warm.ready.push_front((d, kept, tiles));
            return true;
        }
        let src = match &tiles {
            Up::Raw(_) => drawing_source(d),
            Up::Styled(..) => styled_source(d),
        };
        let current = match &tiles {
            Up::Raw(_) => {
                e.frames
                    .store
                    .drawings
                    .get(&d)
                    .is_some_and(|k| std::sync::Arc::ptr_eq(k, &kept))
                    && !e.painter.has_drawing(d)
            }
            // (styled as its layer styles now, from the drawing as it is)
            Up::Styled(layer, edits, _) => {
                e.frames.gpu.styles.get(layer).is_some_and(|st| {
                    e.painter
                        .layers()
                        .iter()
                        .any(|p| p.id == *layer && p.props.style == *st)
                }) && e.frames.gpu.jobs.contains_key(layer)
                    && match edits {
                        Some(n) => e.painter.has_drawing(d) && e.painter.edits() == *n,
                        None => {
                            !e.painter.has_drawing(d)
                                && e.frames
                                    .store
                                    .drawings
                                    .get(&d)
                                    .is_some_and(|k| std::sync::Arc::ptr_eq(k, &kept))
                        }
                    }
            }
        };
        if comp.holds(src) || !current {
            continue;
        }
        if !comp.room(tiles.len()) {
            e.frames.gpu.warm.full = Some(s.frame);
            e.frames.gpu.warm.ready.clear();
            return false;
        }
        comp.start(src);
        let ok = match &tiles {
            Up::Raw(t) => t
                .iter()
                .all(|(k, t)| comp.put_tile(gpu, src, *k, Some(t.pixels())).is_ok()),
            Up::Styled(layer, _, t) => {
                e.frames.gpu.styled.entry(*layer).or_default().insert(src);
                t.iter()
                    .all(|(k, t)| comp.put_tile(gpu, src, *k, Some(&**t)).is_ok())
            }
        };
        if !ok {
            comp.forget(src);
            e.frames.gpu.warm.full = Some(s.frame);
            return false;
        }
    }
    let w = &e.frames.gpu.warm;
    if w.job.is_some() || w.full == Some(s.frame) || w.done == Some(s.frame) {
        return w.job.is_some();
    }
    // the next ones: nearest frames first
    let n = s.frames.max(1);
    let mut want: Vec<u32> = Vec::new();
    // (drawings of styled layers go up styled, with their layer)
    let mut styled_want: Vec<(u32, u32)> = Vec::new();
    let mut tiles = 0;
    // the whole scene playing: the next frames of the scene first, into the next cut too (its
    // drawings up before its first frame is due)
    if let (Some(fx), Some(sc)) = (
        &s.cuts.fx,
        e.frames.play.as_ref().and_then(|p| p.scene.clone()),
    ) {
        let open = (s.cuts.scene, s.cuts.cut);
        // (looping: round to the scene's start)
        let wraps = s.strips.play_mode == 1;
        for k in 1..=24usize {
            let i = fx.index as usize + k;
            let i = if wraps { i % sc.len().max(1) } else { i };
            let Some(o) = sc.get(i) else {
                break;
            };
            let (live, held) = super::live_of(o);
            let _ = held;
            if (live.0, live.1) == open {
                continue;
            }
            let pairs = super::cuts::pairs_at(s, live);
            for (l, d) in pairs.chunks(2).map(|c| (c[0], c[1])) {
                if d == 0 || want.contains(&d) || is_styled_in(&e.painter, l) {
                    continue;
                }
                if comp.holds(drawing_source(d)) {
                    continue;
                }
                want.push(d);
                tiles += e.frames.store.tiles_of(d).max(1);
            }
            if want.len() >= 16 || tiles >= 1024 {
                break;
            }
        }
    }
    'frames: for i in 0..n as i64 {
        for k in [i, -i] {
            if k == -i && i == 0 {
                continue;
            }
            let f = (s.frame as i64 + k).rem_euclid(n as i64) as u32;
            for t in &s.sheet.tracks {
                let d = t.drawing_at(f);
                if d == 0 || want.contains(&d) || styled_want.iter().any(|x| x.0 == d) {
                    continue;
                }
                if is_styled_in(&e.painter, t.layer) {
                    if comp.holds(styled_source(d)) {
                        continue;
                    }
                    styled_want.push((d, t.layer));
                    tiles += e.frames.store.tiles_of(d).max(1) * 2;
                    if want.len() + styled_want.len() >= 16 || tiles >= 1024 {
                        break 'frames;
                    }
                    continue;
                }
                if comp.holds(drawing_source(d)) {
                    continue;
                }
                want.push(d);
                tiles += e.frames.store.tiles_of(d).max(1);
                if want.len() + styled_want.len() >= 16 || tiles >= 1024 {
                    break 'frames;
                }
            }
        }
    }
    if want.is_empty() && styled_want.is_empty() {
        e.frames.gpu.warm.done = Some(s.frame);
        return false;
    }
    if !comp.room(tiles) || comp.reserve(gpu, tiles).is_err() {
        e.frames.gpu.warm.full = Some(s.frame);
        return false;
    }
    let mut jobs = Vec::new();
    for d in want {
        if e.painter.has_drawing(d) {
            // (the painter has it: straight from there)
            let src = drawing_source(d);
            comp.start(src);
            for (k, px) in e.painter.drawing_tiles_px(d) {
                if comp.put_tile(gpu, src, k, Some(px)).is_err() {
                    comp.forget(src);
                    e.frames.gpu.warm.full = Some(s.frame);
                    return false;
                }
            }
        } else if let Some(j) = e.frames.store.job(d) {
            jobs.push(j);
        }
    }
    // styled: from the painter's copy or the store's, styled on the other thread
    type Styling = (
        u32,
        u32,
        brush::StyleJob,
        Option<super::store::Job>,
        Vec<((i32, i32), Box<krayumi_gpu::TilePx>)>,
        u64,
    );
    let mut styling: Vec<Styling> = Vec::new();
    for (d, layer) in styled_want {
        let Some(job) = job_for(e, layer) else {
            continue;
        };
        if e.painter.has_drawing(d) {
            let copy = e
                .painter
                .drawing_tiles_px(d)
                .into_iter()
                .map(|(k, t)| (k, Box::new(*t)))
                .collect();
            styling.push((d, layer, job, None, copy, e.painter.edits()));
        } else if let Some(j) = e.frames.store.job(d) {
            styling.push((d, layer, job, Some(j), Vec::new(), 0));
        }
    }
    if jobs.is_empty() && styling.is_empty() {
        return true;
    }
    let none = std::sync::Arc::new(super::store::Kept::Raw(Vec::new()));
    let (tx, rx) = std::sync::mpsc::channel();
    super::store::ahead_pool().spawn(move || {
        let mut done: Warmed = jobs
            .iter()
            .map(|j| (j.d, j.kept().clone(), Up::Raw(j.decode())))
            .collect();
        for (d, layer, job, from, copy, edits) in styling {
            let (kept, styled, edits) = match from {
                Some(j) => {
                    let t = j.decode();
                    (
                        j.kept().clone(),
                        job.run(t.iter().map(|(k, t)| (*k, t.pixels()))),
                        None,
                    )
                }
                None => (
                    none.clone(),
                    job.run(copy.iter().map(|(k, t)| (*k, &**t))),
                    Some(edits),
                ),
            };
            done.push((d, kept, Up::Styled(layer, edits, styled)));
        }
        let _ = tx.send(done);
    });
    e.frames.gpu.warm.job = Some(rx);
    true
}

#[cfg(test)]
mod tests;
