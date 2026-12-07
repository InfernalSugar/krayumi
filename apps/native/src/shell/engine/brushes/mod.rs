//! The brush library: every brush the current app ships (`apps/web/static/brushes`, listed
//! by its `manifest.json`, compiled in by `build.rs`), My brushes ([`mine`]: made, adjusted
//! or imported), and how a brush is set up to paint, exactly as the current app sets one up
//! (`PaintCanvas.svelte` `apply()`: the same engine, so the same pixels).
//!
//! - [`stabilizer`]: steady lines (the current app's pulled string), one amount per tool;
//! - [`preview`]: each brush's picture, a stroke drawn by the engine off the window's thread
//!   and kept (in memory and on disk);
//! - [`import`]: brush files from other apps (`.myb`, `.abr`, `.brush`, `.brushset`, a
//!   picture);
//! - [`mine`]: My brushes and their pictures (tips and grains), kept in the config folder.
//!
//! Nothing is read or parsed at start: a brush file is parsed the first time it paints or is
//! drawn as a picture (then kept parsed).

pub mod import;
pub mod mine;
pub mod preview;
pub mod stabilizer;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use brush::{Painter, set_brush_rgb};
use hokusai::BrushSetting;

/// A brush that comes with the app.
#[derive(Debug)]
pub struct Bundled {
    /// its file's name (the current app's id: in project files and drawing together)
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    /// one of [`CATEGORIES`]' ids
    pub category: &'static str,
    /// the `.myb` file
    pub myb: &'static str,
}

/// A picture of the library (a stamp, a tip, a grain), as compiled in.
#[derive(Debug)]
pub struct LibPicture {
    pub id: &'static str,
    /// "tip" or "grain"
    pub kind: &'static str,
    pub w: u32,
    pub h: u32,
    pub png: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/brush_library.rs"));

/// A library picture by id, as grey (the current app's `greyOf`: each pixel's red), decoded
/// the first time it's wanted and kept.
pub fn library_picture(id: &str) -> Option<std::sync::Arc<mine::Picture>> {
    static KEPT: OnceLock<Mutex<HashMap<String, Option<std::sync::Arc<mine::Picture>>>>> =
        OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some(p) = kept.lock().ok()?.get(id) {
        return p.clone();
    }
    let e = PICTURES.iter().find(|p| p.id == id)?;
    let pic = image::load_from_memory(e.png).ok().and_then(|img| {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        ((w, h) == (e.w, e.h)).then(|| {
            std::sync::Arc::new(mine::Picture {
                id: e.id.into(),
                name: e.id.into(),
                kind: e.kind.into(),
                w,
                h,
                // (a clear pixel reads as 0, as the canvas gives it)
                px: rgba
                    .pixels()
                    .map(|p| if p[3] == 0 { 0 } else { p[0] })
                    .collect(),
            })
        })
    });
    kept.lock().ok()?.insert(id.to_string(), pic.clone());
    pic
}

/// A picture by id: one of My pictures, or the library's.
pub fn picture(id: &str) -> Option<std::sync::Arc<mine::Picture>> {
    mine::picture(id).or_else(|| library_picture(id))
}

/// The brush a new start paints with (the current app's `DEFAULT_BRUSH`).
pub const DEFAULT_BRUSH: &str = "deevad-2b-pencil";

/// The brush a new project starts with when Settings doesn't choose one: the round nib (the
/// owner's choice, 2026-12-07).
pub const STARTING_BRUSH: &str = "aotz-006-ink-maru";
/// The Eraser tool's brush until another is picked for it: solid, so it erases cleanly.
pub const DEFAULT_ERASER: &str = "deevad-large-hard-eraser";
/// The size, as a multiple of the brush's own (the current app's slider: ¼× to 64×,
/// "25 %" to "6400 %").
pub const SIZE_MIN: f32 = 0.25;
pub const SIZE_TOP: f32 = 64.0;
/// The largest-size choices Settings offers (the current app's).
pub const SIZE_TOPS: [f32; 7] = [1.0, 2.0, 4.0, 6.06, 16.0, 32.0, SIZE_TOP];
/// The opacity slider's lowest value (the current app's 5 %).
pub const OPACITY_MIN: f32 = 0.05;
/// A brush that paints strands until changed (the current app's `BRUSH_DEFAULTS`).
const HAIR: &str = "pencilpilot-hair-strands";

/// A bundled brush by its id.
pub fn bundled(id: &str) -> Option<&'static Bundled> {
    static BY_ID: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let map = BY_ID.get_or_init(|| BRUSHES.iter().enumerate().map(|(i, b)| (b.id, i)).collect());
    map.get(id).map(|&i| &BRUSHES[i])
}

/// One of My brushes (made, adjusted or imported here).
pub fn is_custom(id: &str) -> bool {
    id.starts_with("my-")
}

/// Whether there's a brush by this id (bundled or one of My brushes).
pub fn exists(id: &str) -> bool {
    bundled(id).is_some() || (is_custom(id) && mine::get(id).is_some())
}

/// A brush's name as the picker shows it.
pub fn name(id: &str) -> String {
    match bundled(id) {
        Some(b) => b.name.to_string(),
        None => mine::get(id).map_or_else(|| "Brush".into(), |b| b.name),
    }
}

/// A brush's `.myb` (one of My brushes: its base's or its own, with its changes).
pub fn source(id: &str) -> Option<String> {
    if let Some(b) = bundled(id) {
        return Some(b.myb.to_string());
    }
    let c = mine::get(id)?;
    let base = match &c.source {
        Some(s) => s.clone(),
        None => bundled(&c.base)?.myb.to_string(),
    };
    Some(mine::apply_tweaks(&base, &c.tweaks))
}

/// A brush, parsed (once: parsing takes milliseconds, not at every stroke's start). An id
/// that isn't a brush here: None.
pub fn parsed(id: &str) -> Option<hokusai::Brush> {
    type Cache = Mutex<HashMap<String, (u64, hokusai::Brush)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    // (one of My brushes may have changed since)
    let gen_ = if is_custom(id) { mine::generation() } else { 0 };
    let cache = CACHE.get_or_init(Default::default);
    if let Some((g, b)) = cache.lock().ok()?.get(id)
        && *g == gen_
    {
        return Some(b.clone());
    }
    let b = hokusai::myb::from_str(&source(id)?).ok()?;
    cache.lock().ok()?.insert(id.to_string(), (gen_, b.clone()));
    Some(b)
}

/// A brush to paint with, as the current app sets it up (`PaintBrush`'s `setSizeScale`,
/// `setOpacity`, `setColor`, `setEraser`): `scale` its size against its own, `opacity` 0–1
/// (on `opaque_multiply`, which the slider sets), `rgb` its colour.
pub fn setup(
    src: &hokusai::Brush,
    scale: f32,
    opacity: f32,
    rgb: [u8; 3],
    eraser: bool,
) -> hokusai::Brush {
    let mut b = src.clone();
    let natural = b.get(BrushSetting::Radius).base_value;
    b.get_mut(BrushSetting::Radius).base_value = natural + scale.max(0.05).log2();
    brush::set_opacity(&mut b, src.get(BrushSetting::Opaque), opacity);
    set_brush_rgb(&mut b, rgb[0], rgb[1], rgb[2]);
    b.get_mut(BrushSetting::Eraser).base_value = if eraser { 1.0 } else { 0.0 };
    b
}

/// A set-up brush's radius in document pixels (`PaintBrush::radius`: for the outline, the
/// size shown; pressure and other inputs still vary a dab).
pub fn radius(b: &hokusai::Brush) -> f32 {
    b.get(BrushSetting::Radius)
        .base_value
        .exp()
        .clamp(0.2, 1000.0)
}

/// Brush `id`'s own radius (its file's log radius), kept once known: asked every frame (the
/// size shown, the outline), without parsing or copying the brush.
pub fn natural_radius(id: &str) -> Option<f32> {
    type Cache = Mutex<HashMap<String, (u64, f32)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let gen_ = if is_custom(id) { mine::generation() } else { 0 };
    let cache = CACHE.get_or_init(Default::default);
    if let Some(&(g, r)) = cache.lock().ok()?.get(id)
        && g == gen_
    {
        return Some(r);
    }
    let r = parsed(id)?.get(BrushSetting::Radius).base_value;
    cache.lock().ok()?.insert(id.to_string(), (gen_, r));
    Some(r)
}

/// How wide brush `id` paints at `scale` (document pixels; 0 for no such brush).
pub fn diameter(id: &str, scale: f32) -> f32 {
    natural_radius(id).map_or(0.0, |natural| {
        2.0 * (natural + scale.max(0.05).log2()).exp().clamp(0.2, 1000.0)
    })
}

/// A size as the current app shows it: pixels across, a decimal under 10.
pub fn size_text(px: f32) -> String {
    if px < 10.0 {
        let v = (px * 10.0).round() / 10.0;
        if v.fract() == 0.0 {
            format!("{v:.0} px")
        } else {
            format!("{v:.1} px")
        }
    } else {
        format!("{} px", px.round())
    }
}

/// The scale `k` steps of the size keys from `scale` (`]` bigger ×1.25, `[` smaller, as the
/// current app: kept to two decimals, ¼× to `top`).
pub fn size_step(scale: f32, bigger: bool, top: f32) -> f32 {
    let v = if bigger { scale * 1.25 } else { scale / 1.25 };
    let v = (v * 100.0).round() / 100.0;
    if bigger { v.min(top) } else { v.max(SIZE_MIN) }
}

/// The scale a drag to resize gives: `from` and how far right the pointer went (screen
/// pixels; left is smaller), as the current app's `sizeDrag`.
pub fn size_dragged(from: f32, dx: f32, top: f32) -> f32 {
    let s = from * (dx / 120.0).exp();
    (s.clamp(SIZE_MIN, top) * 100.0).round() / 100.0
}

/// The pressure the brush gets for the pen's (0–1): Pen feel's curve (the current app's
/// `applyCurve`). `firmness` below 1 makes a light touch draw strong lines.
pub fn pressure_curve(raw: f32, firmness: f32) -> f32 {
    // (in f64, the firmness to the slider's hundredths, as the current app works it out)
    let f = (firmness as f64 * 100.0).round() / 100.0;
    (raw.clamp(0.0, 1.0) as f64).powf(f) as f32
}

/// Pen feel's presets (the current app's `PRESSURE_PRESETS`) and its slider's range.
pub const PEN_FEELS: [(&str, f32); 3] =
    [("Light touch", 0.55), ("Normal", 1.0), ("Heavy hand", 1.8)];
pub const FIRMNESS: (f32, f32) = (0.3, 3.0);

/// Strands: one stroke paints a bundle of thin lines (the engine's `strands`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Strands {
    pub count: u32,
    pub spread: f32,
    pub wobble: f32,
    pub taper: f32,
}

/// A brush's texture settings (the current app's `BrushTexture`): a grain over the paper, a
/// picture tip, a dual brush, strands. Pictures by id ([`mine`]'s, or none).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Texture {
    pub grain: Option<String>,
    pub grain_scale: f32,
    pub grain_strength: f32,
    pub tip: Option<String>,
    pub dual: Option<String>,
    pub dual_size: f32,
    pub dual_scatter: f32,
    pub dual_count: u32,
    pub strands: Option<Strands>,
    /// strokes settle as watercolour when the pen lifts
    pub wash: Option<Wash>,
    /// each stroke puts the tip down once, sized and turned by the drag
    pub stamp: bool,
    /// the tip turns with the pen's heading, this many degrees off it
    pub heading: Option<f32>,
}

/// Watercolour (the engine's `wash`), each 0–1: how much paler the middle dries than the
/// rim, how far paint bleeds past it, how speckled the pigment settles.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wash {
    pub edge: f32,
    pub bleed: f32,
    pub granulation: f32,
}

impl Default for Texture {
    fn default() -> Self {
        Texture {
            grain: None,
            grain_scale: 1.0,
            grain_strength: 0.7,
            tip: None,
            dual: None,
            dual_size: 0.35,
            dual_scatter: 0.8,
            dual_count: 3,
            strands: None,
            wash: None,
            stamp: false,
            heading: None,
        }
    }
}

impl Texture {
    pub fn strands_on(&self) -> bool {
        self.strands.is_some_and(|s| s.count >= 2)
    }

    /// Whether its strokes must stay plain pixels (the current app's `paintsPixelsOnly`): a
    /// wash settles over the whole stroke and a stamp is one picture, which redrawing a few
    /// tiles of a stroke couldn't repeat.
    pub fn pixels_only(&self) -> bool {
        // (and a tip that turns with the pen: a line stroke's record has no place for it)
        self.wash.is_some() || self.stamp || self.heading.is_some()
    }

    /// As a line stroke keeps it (None: plain dabs).
    pub fn for_line(&self) -> Option<krayumi_together::lines::BrushTexture> {
        if !self.on() {
            return None;
        }
        Some(krayumi_together::lines::BrushTexture {
            grain: self.grain.clone(),
            grain_scale: self.grain_scale as f64,
            grain_strength: self.grain_strength as f64,
            tip: self.tip.clone(),
            dual: self.dual.clone(),
            dual_size: self.dual_size as f64,
            dual_scatter: self.dual_scatter as f64,
            dual_count: self.dual_count as f64,
            strands: self.strands.filter(|s| s.count >= 2).map(|s| {
                krayumi_together::lines::BrushStrands {
                    count: s.count as f64,
                    spread: s.spread as f64,
                    wobble: s.wobble as f64,
                    taper: s.taper as f64,
                }
            }),
        })
    }

    /// A line stroke's texture as it was painted with (none: plain dabs).
    pub fn of_line(t: Option<&krayumi_together::lines::BrushTexture>) -> Texture {
        let Some(t) = t else {
            return Texture::default();
        };
        Texture {
            grain: t.grain.clone(),
            grain_scale: t.grain_scale as f32,
            grain_strength: t.grain_strength as f32,
            tip: t.tip.clone(),
            dual: t.dual.clone(),
            dual_size: t.dual_size as f32,
            dual_scatter: t.dual_scatter as f32,
            dual_count: t.dual_count.max(1.0) as u32,
            strands: t.strands.as_ref().map(|s| Strands {
                count: s.count as u32,
                spread: s.spread as f32,
                wobble: s.wobble as f32,
                taper: s.taper as f32,
            }),
            ..Texture::default()
        }
    }

    /// Whether it changes how strokes look at all.
    pub fn on(&self) -> bool {
        (self.grain.is_some() && self.grain_strength > 0.0)
            || self.tip.is_some()
            || self.dual.is_some()
            || self.strands_on()
    }
}

/// A bundled brush's own texture settings from the manifest (the current app's
/// `addBrushDefaults`: each checked and clamped).
fn manifest_texture(id: &str) -> Option<Texture> {
    static ALL: OnceLock<HashMap<String, Texture>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap_or_default();
        let mut out = HashMap::new();
        for b in m["brushes"].as_array().into_iter().flatten() {
            let (Some(id), Some(t)) = (b["id"].as_str(), b["texture"].as_object()) else {
                continue;
            };
            let pic = |k: &str| {
                t.get(k)
                    .and_then(|v| v.as_str())
                    .filter(|v| v.len() <= 120)
                    .map(String::from)
            };
            let num = |k: &str, lo: f32, hi: f32| {
                t.get(k)
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite())
                    .map(|v| (v as f32).clamp(lo, hi))
            };
            let d = Texture::default();
            let strands = t.get("strands").and_then(|s| {
                let n = |k: &str, lo: f32, hi: f32, dflt: f32| {
                    s[k].as_f64()
                        .filter(|v| v.is_finite())
                        .map_or(dflt, |v| (v as f32).clamp(lo, hi))
                };
                let count = n("count", 0.0, 24.0, 0.0).round() as u32;
                (count >= 2).then(|| Strands {
                    count,
                    spread: n("spread", 1.0, 30.0, 10.0),
                    wobble: n("wobble", 0.0, 1.0, 0.35),
                    taper: n("taper", 0.0, 1.0, 0.6),
                })
            });
            let wash = t.get("wash").and_then(|w| {
                let n = |k: &str| {
                    w[k].as_f64()
                        .filter(|v| v.is_finite())
                        .map_or(0.0, |v| (v as f32).clamp(0.0, 1.0))
                };
                let w = Wash {
                    edge: n("edge"),
                    bleed: n("bleed"),
                    granulation: n("granulation"),
                };
                (w.edge >= 0.01 || w.bleed >= 0.01 || w.granulation >= 0.01).then_some(w)
            });
            out.insert(
                id.to_string(),
                Texture {
                    grain: pic("grain"),
                    grain_scale: num("grainScale", 0.05, 8.0).unwrap_or(d.grain_scale),
                    grain_strength: num("grainStrength", 0.0, 1.0).unwrap_or(d.grain_strength),
                    tip: pic("tip"),
                    dual: pic("dual"),
                    dual_size: num("dualSize", 0.05, 2.0).unwrap_or(d.dual_size),
                    dual_scatter: num("dualScatter", 0.0, 2.0).unwrap_or(d.dual_scatter),
                    dual_count: num("dualCount", 1.0, 12.0).map_or(d.dual_count, |v| v as u32),
                    strands,
                    wash,
                    stamp: t.get("stamp").and_then(|v| v.as_bool()) == Some(true),
                    heading: num("heading", -360.0, 360.0),
                },
            );
        }
        out
    });
    all.get(id).cloned()
}

/// A brush's texture settings: its own (one of My brushes', or a bundled brush's defaults).
pub fn texture(id: &str) -> Texture {
    if let Some(t) = mine::texture_of(id) {
        return t;
    }
    if let Some(t) = manifest_texture(id) {
        return t;
    }
    let mut t = Texture::default();
    if id == HAIR {
        t.strands = Some(Strands {
            count: 6,
            spread: 24.0,
            wobble: 0.3,
            taper: 0.7,
        });
    }
    t
}

/// The painter's next strokes textured as `t` says (the current app's `styleStrokes`):
/// `ids` keeps which pictures the painter already has (picture id → the painter's).
pub fn style(p: &mut Painter, t: &Texture, ids: &mut HashMap<String, u32>) {
    match t.strands.filter(|s| s.count >= 2) {
        Some(s) => p.set_strands(s.count, s.spread, s.wobble, s.taper),
        None => p.set_strands(0, 0.0, 0.0, 0.0),
    }
    // watercolour, stamps, a tip that turns with the pen (the current app's `settleStrokes`)
    let w = t.wash.unwrap_or(Wash {
        edge: 0.0,
        bleed: 0.0,
        granulation: 0.0,
    });
    p.set_wash(w.edge, w.bleed, w.granulation);
    p.set_stamp(t.stamp);
    p.set_tip_heading(t.heading);
    if !t.on() {
        p.set_dab_style(0, 1.0, 0.0, 0, 0, 0.0, 0.0, 1);
        return;
    }
    let mut engine_id = |id: &Option<String>| -> u32 {
        let Some(id) = id else { return 0 };
        if let Some(&n) = ids.get(id) {
            return n;
        }
        let Some(pic) = picture(id) else {
            return 0;
        };
        let n = ids.len() as u32 + 1;
        if !p.set_texture(n, pic.w, pic.h, pic.px.clone()) {
            return 0;
        }
        ids.insert(id.clone(), n);
        n
    };
    let (grain, tip, dual) = (engine_id(&t.grain), engine_id(&t.tip), engine_id(&t.dual));
    p.set_dab_style(
        grain,
        t.grain_scale,
        t.grain_strength,
        tip,
        dual,
        t.dual_size,
        t.dual_scatter,
        t.dual_count,
    );
}

/// The brushes of a category, in the library's order.
pub fn in_category(cat: &str) -> impl Iterator<Item = &'static Bundled> + '_ {
    BRUSHES.iter().filter(move |b| b.category == cat)
}

/// The bundled brushes whose name or author has `q` in it (any case), in the library's order.
pub fn search(q: &str) -> Vec<&'static Bundled> {
    let q = q.trim().to_lowercase();
    BRUSHES
        .iter()
        .filter(|b| b.name.to_lowercase().contains(&q) || b.author.to_lowercase().contains(&q))
        .collect()
}

// ---- picking, sizing (what the interface changes) ----

use crate::state::{State, Tool};

/// Picks brush `id` for the current tool (the Eraser's own with the Eraser): it goes first
/// in Recent; with "each brush remembers its own size and opacity", the old one's are kept
/// and the new one's come back (the current app's `pp.app.brushSizes`).
pub fn pick(s: &mut State, id: &str) {
    if !exists(id) {
        return;
    }
    // (a brush picked: no image hose any more)
    s.hose = None;
    let was = s.paint_brush().to_string();
    if was != id && s.settings.per_brush_size {
        let kept = crate::settings::BrushSize {
            size: s.brush_scale,
            opacity: s.panel.opacity / 100.0,
        };
        s.settings.brush_sizes.insert(was.clone(), kept);
        if let Some(mine) = s.settings.brush_sizes.get(id).copied() {
            s.brush_scale = mine.size;
            s.panel.opacity = (mine.opacity * 100.0).round();
        }
    }
    if s.tool == Tool::Eraser {
        s.eraser_id = id.to_string();
    } else {
        s.brush_id = id.to_string();
    }
    let r = &mut s.settings.recent_brushes;
    r.retain(|x| x != id);
    r.insert(0, id.to_string());
    r.truncate(crate::settings::RECENT_BRUSHES);
}

/// Whether brush `id` is a favourite; [`toggle_favourite`] makes it one or not.
pub fn is_favourite(s: &State, id: &str) -> bool {
    s.settings.favourite_brushes.iter().any(|f| f == id)
}

pub fn toggle_favourite(s: &mut State, id: &str) {
    let f = &mut s.settings.favourite_brushes;
    match f.iter().position(|x| x == id) {
        Some(i) => {
            f.remove(i);
        }
        None => f.push(id.to_string()),
    }
}

/// The size slider's value: log2 of the size (the current app's, ¼× to the largest).
pub fn slider_of(s: &State) -> f32 {
    s.brush_scale
        .min(s.settings.max_brush_size)
        .max(SIZE_MIN)
        .log2()
}

/// The size from the slider's value (kept to two decimals, as the current app).
pub fn set_from_slider(s: &mut State, v: f32) {
    s.brush_scale =
        ((2f32.powf(v) * 100.0).round() / 100.0).clamp(SIZE_MIN, s.settings.max_brush_size);
}

/// The current tool's steady lines (0–1): the Brush's, or the Eraser's.
pub fn smoothing_of(s: &State) -> f32 {
    match s.tool {
        Tool::Eraser => s.settings.smoothing.eraser,
        _ => s.settings.smoothing.brush,
    }
}

pub fn set_smoothing(s: &mut State, v: f32) {
    let v = ((v * 100.0).round() / 100.0).clamp(0.0, 1.0);
    match s.tool {
        Tool::Eraser => s.settings.smoothing.eraser = v,
        _ => s.settings.smoothing.brush = v,
    }
}

/// Checks only: `KRAYUMI_BRUSH` (a brush's id) is the brush to paint with, at the size
/// `KRAYUMI_BRUSH_SIZE` (a multiple of its own) when given, whatever the project says.
pub fn check_override(s: &mut State) {
    if let Ok(id) = std::env::var("KRAYUMI_BRUSH")
        && exists(&id)
    {
        s.brush_id = id;
        s.brush_scale = std::env::var("KRAYUMI_BRUSH_SIZE")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(1.0, |v| v.clamp(SIZE_MIN, SIZE_TOP));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_the_current_apps() {
        // (as many as the current app's manifest lists: its free brushes and its packs,
        // with the private packs when this build has them)
        let m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
        assert_eq!(BRUSHES.len(), m["brushes"].as_array().unwrap().len());
        assert_eq!(CATEGORIES.len(), m["categories"].as_array().unwrap().len());
        assert!(BRUSHES.len() >= 312);
        assert_eq!(CATEGORIES[0], ("animation", "Animation"));
        // every brush in one of the categories, every category with brushes
        for b in BRUSHES {
            assert!(CATEGORIES.iter().any(|c| c.0 == b.category), "{}", b.id);
        }
        for (c, _) in CATEGORIES {
            assert!(in_category(c).count() > 0, "{c}");
        }
        assert_eq!(in_category("fx").count(), 58);
        assert_eq!(bundled(DEFAULT_BRUSH).unwrap().name, "2B pencil");
        assert_eq!(bundled(STARTING_BRUSH).unwrap().name, "Round nib");
        assert_eq!(bundled(DEFAULT_ERASER).unwrap().category, "erasers");
        // ids are unique
        let ids: std::collections::HashSet<_> = BRUSHES.iter().map(|b| b.id).collect();
        assert_eq!(ids.len(), BRUSHES.len());
    }

    #[test]
    fn search_finds_names_and_authors() {
        let pencils = search("PENCIL");
        assert!(pencils.iter().any(|b| b.id == DEFAULT_BRUSH));
        assert!(
            pencils
                .iter()
                .all(|b| b.name.to_lowercase().contains("pencil")
                    || b.author.to_lowercase().contains("pencil"))
        );
        assert_eq!(search("Anderson Prado").len(), 43);
        assert!(search("no such brush at all").is_empty());
    }

    #[test]
    fn the_size_works_as_the_current_apps() {
        // one step bigger is ×1.25, kept to two decimals; never past the top or under ¼
        assert_eq!(size_step(1.0, true, SIZE_TOP), 1.25);
        assert_eq!(size_step(1.0, false, SIZE_TOP), 0.8);
        assert_eq!(size_step(60.0, true, SIZE_TOP), SIZE_TOP);
        assert_eq!(size_step(0.26, false, SIZE_TOP), SIZE_MIN);
        assert_eq!(size_step(5.0, true, 6.06), 6.06);
        // a drag: e^(dx / 120)
        assert_eq!(size_dragged(1.0, 0.0, SIZE_TOP), 1.0);
        assert_eq!(size_dragged(1.0, 120.0, SIZE_TOP), 2.72);
        assert_eq!(size_dragged(1.0, -10000.0, SIZE_TOP), SIZE_MIN);
        // the size shown: the radius is the file's log radius plus log2 of the scale
        let natural = parsed(DEFAULT_BRUSH)
            .unwrap()
            .get(BrushSetting::Radius)
            .base_value;
        let d = diameter(DEFAULT_BRUSH, 2.0);
        assert!((d - 2.0 * (natural + 1.0).exp()).abs() < 1e-4, "{d}");
        assert_eq!(size_text(4.04), "4 px");
        assert_eq!(size_text(4.26), "4.3 px");
        assert_eq!(size_text(12.4), "12 px");
    }

    #[test]
    fn pen_feel_is_a_power_curve() {
        assert_eq!(pressure_curve(0.5, 1.0), 0.5);
        assert!((pressure_curve(0.5, 0.55) - 0.5f32.powf(0.55)).abs() < 1e-6);
        assert_eq!(pressure_curve(1.5, 2.0), 1.0);
        assert_eq!(pressure_curve(-1.0, 2.0), 0.0);
    }

    #[test]
    fn setup_is_the_current_apps() {
        let src = parsed("deevad-liner").unwrap();
        let natural = src.get(BrushSetting::Radius).base_value;
        let b = setup(&src, 4.0, 0.5, [10, 20, 30], true);
        assert!((b.get(BrushSetting::Radius).base_value - (natural + 2.0)).abs() < 1e-6);
        // the slider scales the brush's own opacity (brush::set_opacity)
        assert_eq!(b.get(BrushSetting::OpaqueMultiply).base_value, 1.0);
        let o = src.get(BrushSetting::Opaque).base_value;
        assert!((b.get(BrushSetting::Opaque).base_value - 0.5 * o).abs() < 1e-6);
        assert_eq!(b.get(BrushSetting::Eraser).base_value, 1.0);
        // the hair brush paints strands until changed; others don't
        assert!(texture(HAIR).strands_on());
        assert!(!texture(DEFAULT_BRUSH).on());
    }
}
