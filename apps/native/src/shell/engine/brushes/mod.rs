//! The brush library: every brush the current app ships (`assets/brushes`, listed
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

pub use krayumi_brush_import::gimp_krita;
pub mod import;
pub mod mine;
pub mod preview;
pub use krayumi_brush_import::procreate;
pub mod sets;
pub mod stabilizer;
pub mod steady;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use brush::Painter;
use hokusai::BrushSetting;

/// A brush that comes with the app (or with a subscription pack, S17-T02).
#[derive(Debug, Clone, Copy)]
pub struct Bundled {
    /// its file's name (the current app's id: in project files and drawing together)
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    /// one of [`categories`]' ids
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

// ---- the live library: the built-in brushes, and subscription packs (S17-T02) ----

/// One of Krayumi's own brush packs, installed for a subscriber
/// ([`crate::subscription_brushes`]): its category, brushes, textures and pictures.
#[derive(Debug, Clone, Default)]
pub struct ExtraPack {
    pub id: String,
    pub name: String,
    /// (id, name, author, the `.myb`'s text)
    pub brushes: Vec<(String, String, String, String)>,
    /// each brush's texture settings, as its manifest entry gives them
    pub textures: Vec<(String, serde_json::Map<String, serde_json::Value>)>,
    /// (picture id, kind, w, h, its file)
    pub pictures: Vec<(String, String, u32, u32, std::path::PathBuf)>,
}

/// The library as it is now. Built-in brushes alone until subscription packs are added;
/// swapped whole when they change ([`set_extra_packs`]), so a reader never sees half of it.
pub struct Live {
    /// bumped at every change (caches keyed on a brush's parse use it)
    pub generation: u64,
    pub brushes: &'static [Bundled],
    pub categories: &'static [(&'static str, &'static str)],
    by_id: HashMap<&'static str, usize>,
    textures: HashMap<String, Texture>,
    pictures: HashMap<String, (String, u32, u32, std::path::PathBuf)>,
}

fn live_cell() -> &'static std::sync::RwLock<std::sync::Arc<Live>> {
    static LIVE: OnceLock<std::sync::RwLock<std::sync::Arc<Live>>> = OnceLock::new();
    LIVE.get_or_init(|| std::sync::RwLock::new(std::sync::Arc::new(build_live(0, &[]))))
}

/// The library now.
pub fn live() -> std::sync::Arc<Live> {
    live_cell()
        .read()
        .map_or_else(|e| e.into_inner().clone(), |l| l.clone())
}

/// Every brush in the library, built-in ones first, in the library's order.
pub fn brushes() -> &'static [Bundled] {
    live().brushes
}

/// The library's categories (id, name): the built-in ones, then each subscription pack's.
pub fn categories() -> &'static [(&'static str, &'static str)] {
    live().categories
}

/// Strings for the library's lifetime: kept once per text, so adding the same pack again
/// (a check, an update with the same files) costs nothing more.
fn keep(text: &str) -> &'static str {
    static KEPT: OnceLock<Mutex<std::collections::HashSet<&'static str>>> = OnceLock::new();
    let mut kept = KEPT
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(k) = kept.get(text) {
        return k;
    }
    let k: &'static str = Box::leak(text.to_string().into_boxed_str());
    kept.insert(k);
    k
}

fn build_live(generation: u64, extra: &[ExtraPack]) -> Live {
    let mut brushes: Vec<Bundled> = BUILT_BRUSHES.to_vec();
    let mut categories: Vec<(&'static str, &'static str)> = BUILT_CATEGORIES.to_vec();
    let mut textures = HashMap::new();
    let mut pictures = HashMap::new();
    for p in extra {
        // (a pack's brushes never take the place of a built-in one)
        let fresh: Vec<_> = p
            .brushes
            .iter()
            .filter(|(id, ..)| !BUILT_BRUSHES.iter().any(|b| b.id == id))
            .collect();
        if fresh.is_empty() {
            continue;
        }
        let cat = keep(&p.id);
        if !categories.iter().any(|c| c.0 == cat) {
            categories.push((cat, keep(&p.name)));
        }
        for (id, name, author, myb) in fresh {
            brushes.push(Bundled {
                id: keep(id),
                name: keep(name),
                author: keep(author),
                category: cat,
                myb: keep(myb),
            });
        }
        for (id, t) in &p.textures {
            textures.insert(id.clone(), texture_of_json(t));
        }
        for (id, kind, w, h, file) in &p.pictures {
            pictures.insert(id.clone(), (kind.clone(), *w, *h, file.clone()));
        }
    }
    let brushes: &'static [Bundled] = if brushes.len() == BUILT_BRUSHES.len() {
        BUILT_BRUSHES
    } else {
        Box::leak(brushes.into_boxed_slice())
    };
    let categories: &'static [(&'static str, &'static str)] =
        if categories.len() == BUILT_CATEGORIES.len() {
            BUILT_CATEGORIES
        } else {
            Box::leak(categories.into_boxed_slice())
        };
    Live {
        generation,
        by_id: brushes.iter().enumerate().map(|(i, b)| (b.id, i)).collect(),
        brushes,
        categories,
        textures,
        pictures,
    }
}

/// The subscription packs in the library now: these, in this order (none: the built-in
/// brushes alone). Pictures already drawn are kept; brushes whose pack left show as missing.
pub fn set_extra_packs(extra: &[ExtraPack]) {
    let mut cell = live_cell()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let next = build_live(cell.generation + 1, extra);
    *cell = std::sync::Arc::new(next);
}

/// A library picture by id, as grey (the current app's `greyOf`: each pixel's red), decoded
/// the first time it's wanted and kept.
pub fn library_picture(id: &str) -> Option<std::sync::Arc<mine::Picture>> {
    type Kept = Mutex<HashMap<String, (u64, Option<std::sync::Arc<mine::Picture>>)>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let built = PICTURES.iter().find(|p| p.id == id);
    // (a subscription pack's picture: read from its file; it may come or go, S17-T02)
    let l = live();
    let generation = if built.is_some() { 0 } else { l.generation };
    if let Some((g, p)) = kept.lock().ok()?.get(id)
        && *g == generation
    {
        return p.clone();
    }
    let pic = match built {
        Some(e) => grey_picture(e.png, id, e.kind, e.w, e.h),
        None => l.pictures.get(id).and_then(|(kind, w, h, file)| {
            grey_picture(&std::fs::read(file).ok()?, id, kind, *w, *h)
        }),
    };
    kept.lock()
        .ok()?
        .insert(id.to_string(), (generation, pic.clone()));
    pic
}

/// A library picture's PNG as grey, when it's the size the library says.
fn grey_picture(
    png: &[u8],
    id: &str,
    kind: &str,
    want_w: u32,
    want_h: u32,
) -> Option<std::sync::Arc<mine::Picture>> {
    let rgba = image::load_from_memory(png).ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    ((w, h) == (want_w, want_h)).then(|| {
        std::sync::Arc::new(mine::Picture {
            id: id.into(),
            name: id.into(),
            kind: kind.into(),
            w,
            h,
            // (a clear pixel reads as 0, as the canvas gives it)
            px: rgba
                .pixels()
                .map(|p| if p[3] == 0 { 0 } else { p[0] })
                .collect(),
        })
    })
}

/// A picture by id: one of My pictures, or the library's.
pub fn picture(id: &str) -> Option<std::sync::Arc<mine::Picture>> {
    mine::picture(id)
        .or_else(|| library_picture(id))
        .or_else(|| pack_paper(id))
}

/// A content pack's paper texture's picture id (S17-T04): `paper-<pack id>-<n>`.
pub fn pack_paper_id(pack: &str, n: usize) -> String {
    format!("paper-{pack}-{n}")
}

/// The paper textures in the content packs this person can use: (picture id, name).
pub fn pack_papers() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in crate::packs::usable(packs::Kind::Papers) {
        if let packs::Items::Papers(list) = &p.items {
            for (n, it) in list.iter().enumerate() {
                out.push((pack_paper_id(&p.id, n), format!("{} · {}", it.name, p.name)));
            }
        }
    }
    out
}

/// A content pack's paper texture as a grain picture (greys: each pixel's red), read the
/// first time it's wanted and kept. None: not one, or the pack isn't usable (any more).
pub fn pack_paper(id: &str) -> Option<std::sync::Arc<mine::Picture>> {
    type Kept = Mutex<HashMap<String, std::sync::Arc<mine::Picture>>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let rest = id.strip_prefix("paper-")?;
    // (asked for while painting: read once)
    let kept = KEPT.get_or_init(Default::default);
    if let Some(pic) = kept.lock().ok()?.get(id) {
        return Some(pic.clone());
    }
    let (pack, n) = rest.rsplit_once('-')?;
    let n: usize = n.parse().ok()?;
    let p = crate::packs::usable(packs::Kind::Papers)
        .into_iter()
        .find(|p| p.id == pack)?;
    let packs::Items::Papers(list) = &p.items else {
        return None;
    };
    let it = list.get(n)?;
    // (a paper texture as big as a grain may be: the brush tiles it)
    let img = image::open(&it.file).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let pic = std::sync::Arc::new(mine::Picture {
        id: id.into(),
        name: it.name.clone(),
        kind: "grain".into(),
        w,
        h,
        px: img
            .pixels()
            .map(|p| if p[3] == 0 { 0 } else { p[0] })
            .collect(),
    });
    kept.lock().ok()?.insert(id.to_string(), pic.clone());
    Some(pic)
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
/// The largest-size choices Settings offers (8×, never the old 6.06× top, which the settings
/// file moves to the new top on loading: picked, it never stuck).
pub const SIZE_TOPS: [f32; 7] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, SIZE_TOP];
/// The opacity slider's lowest value (the current app's 5 %).
pub const OPACITY_MIN: f32 = 0.05;
/// A brush that paints strands until changed (the current app's `BRUSH_DEFAULTS`).
const HAIR: &str = "pencilpilot-hair-strands";

/// A bundled brush by its id.
pub fn bundled(id: &str) -> Option<&'static Bundled> {
    let l = live();
    l.by_id.get(id).map(|&i| &l.brushes[i])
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
    // (or a subscription pack updated: S17-T02)
    let gen_ = if is_custom(id) {
        mine::generation()
    } else {
        live().generation
    };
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

pub use krayumi_brush_look::{radius, setup};
/// Brush `id`'s own radius (its file's log radius), kept once known: asked every frame (the
/// size shown, the outline), without parsing or copying the brush.
pub fn natural_radius(id: &str) -> Option<f32> {
    type Cache = Mutex<HashMap<String, (u64, f32)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let gen_ = if is_custom(id) {
        mine::generation()
    } else {
        live().generation
    };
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

/// The pressure the brush gets for the pen's (0–1) through Pen feel's curve: its points
/// when it has them (a smooth curve through them that never turns back down: monotone cubic,
/// Fritsch–Carlson), else the firmness.
pub fn pressure_of(raw: f32, s: &crate::settings::Settings) -> f32 {
    if s.pressure_points.len() >= 2 {
        through(&s.pressure_points, raw)
    } else {
        pressure_curve(raw, s.pressure_firmness)
    }
}

/// A monotone cubic through `pts` (sorted across, 0 to 1) at `x`.
pub fn through(pts: &[[f32; 2]], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let n = pts.len();
    if n == 0 {
        return x;
    }
    if n == 1 {
        return pts[0][1];
    }
    // the slopes: between the points, then at them (Fritsch–Carlson keeps it from
    // overshooting, so a curve that only rises never dips)
    let d: Vec<f32> = (0..n - 1)
        .map(|i| (pts[i + 1][1] - pts[i][1]) / (pts[i + 1][0] - pts[i][0]).max(1e-6))
        .collect();
    let mut m = vec![0.0f32; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 {
            0.0
        } else {
            (d[i - 1] + d[i]) / 2.0
        };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                m[i] = t * a * d[i];
                m[i + 1] = t * b * d[i];
            }
        }
    }
    let k = (0..n - 1).find(|&i| x <= pts[i + 1][0]).unwrap_or(n - 2);
    let (x0, x1) = (pts[k][0], pts[k + 1][0]);
    let h = (x1 - x0).max(1e-6);
    let t = ((x - x0) / h).clamp(0.0, 1.0);
    let (t2, t3) = (t * t, t * t * t);
    let y = (2.0 * t3 - 3.0 * t2 + 1.0) * pts[k][1]
        + (t3 - 2.0 * t2 + t) * h * m[k]
        + (-2.0 * t3 + 3.0 * t2) * pts[k + 1][1]
        + (t3 - t2) * h * m[k + 1];
    y.clamp(0.0, 1.0)
}

/// A curve's points made sound: within 0–1, sorted across, one at 0 and one at 1 across, at
/// most 8, none on top of another. (Fewer than two: none, the firmness's curve.)
pub fn clean_points(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut p: Vec<[f32; 2]> = pts
        .iter()
        .filter(|q| q[0].is_finite() && q[1].is_finite())
        .map(|q| [q[0].clamp(0.0, 1.0), q[1].clamp(0.0, 1.0)])
        .collect();
    if p.len() < 2 {
        return Vec::new();
    }
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 0.02);
    let n = p.len();
    p[0][0] = 0.0;
    if n >= 2 {
        p[n - 1][0] = 1.0;
    }
    p.truncate(8);
    if p.len() < 2 {
        return Vec::new();
    }
    let n = p.len();
    p[n - 1][0] = 1.0;
    p
}

/// The firmness's curve as points (a preset to start bending from).
pub fn firmness_points(firmness: f32) -> Vec<[f32; 2]> {
    (0..=4)
        .map(|i| {
            let x = i as f32 / 4.0;
            [x, pressure_curve(x, firmness)]
        })
        .collect()
}

/// The pen's last pressure as it came (0–1; NaN: none yet): Pen feel's curve shows where
/// the pen is on it.
pub static LAST_PEN_PRESSURE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0x7fc0_0000);

/// Pen feel's presets (the current app's `PRESSURE_PRESETS`) and its slider's range.
pub const PEN_FEELS: [(&str, f32); 3] =
    [("Light touch", 0.55), ("Normal", 1.0), ("Heavy hand", 1.8)];
pub const FIRMNESS: (f32, f32) = (0.3, 3.0);

pub use krayumi_brush_look::{DualBrush, Strands, Texture};

/// Good second brushes for a dual brush, offered in the creator (any brush can be one:
/// the library's Combine).
pub const SECOND_BRUSHES: [&str; 4] = [
    "studio-spatter",
    "studio-stipple",
    "classic-charcoal",
    "studio-hatching-shader",
];

pub use krayumi_brush_import::GrainMotion;
pub use krayumi_brush_look::{GrainMotionEngine, Wash};

/// A texture as a line stroke keeps it (drawing together's records).
pub trait LineTexture: Sized {
    fn for_line(&self) -> Option<krayumi_together::lines::BrushTexture>;
    fn of_line(t: Option<&krayumi_together::lines::BrushTexture>) -> Self;
}

impl LineTexture for Texture {
    /// As a line stroke keeps it (None: plain dabs).
    fn for_line(&self) -> Option<krayumi_together::lines::BrushTexture> {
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
            engine: self.engine().map(|e| e.spec()),
            grain_motion: (!self.grain_motion.plain()).then(|| {
                let g = self.grain_motion;
                krayumi_together::lines::GrainMotion {
                    moving: g.moving,
                    rotation: g.rotation as f64,
                    depth_jitter: g.depth_jitter as f64,
                    offset_jitter: g.offset_jitter as f64,
                    subtract: g.subtract,
                    pressure: g.pressure as f64,
                }
            }),
        })
    }

    /// A line stroke's texture as it was painted with (none: plain dabs).
    fn of_line(t: Option<&krayumi_together::lines::BrushTexture>) -> Texture {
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
            grain_motion: t
                .grain_motion
                .map_or(GrainMotion::default(), |g| GrainMotion {
                    moving: g.moving,
                    rotation: g.rotation as f32,
                    depth_jitter: g.depth_jitter as f32,
                    offset_jitter: g.offset_jitter as f32,
                    subtract: g.subtract,
                    pressure: g.pressure as f32,
                }),
            // (another engine: the stroke is redrawn by it, as a peer's is)
            engine: t.engine.clone(),
            ..Texture::default()
        }
    }
}

/// A bundled brush's own texture settings from the manifest (the current app's
/// `addBrushDefaults`: each checked and clamped); a subscription pack's brushes' too.
fn manifest_texture(id: &str) -> Option<Texture> {
    static ALL: OnceLock<HashMap<String, Texture>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap_or_default();
        let mut out = HashMap::new();
        for b in m["brushes"].as_array().into_iter().flatten() {
            if let (Some(id), Some(t)) = (b["id"].as_str(), b["texture"].as_object()) {
                out.insert(id.to_string(), texture_of_json(t));
            }
        }
        out
    });
    all.get(id)
        .cloned()
        .or_else(|| live().textures.get(id).cloned())
}

/// A brush's texture settings as a manifest gives them, each checked and clamped.
pub fn texture_of_json(t: &serde_json::Map<String, serde_json::Value>) -> Texture {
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
        grain_motion: GrainMotion {
            moving: t.get("grainMoving").and_then(|v| v.as_bool()) == Some(true),
            rotation: num("grainRotation", -360.0, 360.0).unwrap_or(0.0),
            depth_jitter: num("grainDepthJitter", 0.0, 1.0).unwrap_or(0.0),
            offset_jitter: num("grainOffsetJitter", 0.0, 1.0).unwrap_or(0.0),
            subtract: t.get("grainMode").and_then(|v| v.as_str()) == Some("subtract"),
            pressure: num("grainPressure", 0.0, 1.0).unwrap_or(0.0),
        },
        dual_brush: t.get("dualBrush").and_then(|d| {
            let id = d["id"].as_str().filter(|v| v.len() <= 120)?.to_string();
            let mode = d["mode"].as_str().unwrap_or("multiply");
            Some(DualBrush {
                id,
                mode: if DualBrush::MODES.contains(&mode) {
                    mode.into()
                } else {
                    "multiply".into()
                },
                size: d["size"]
                    .as_f64()
                    .map_or(1.0, |v| (v as f32).clamp(0.1, 4.0)),
            })
        }),
        engine: t
            .get("engine")
            .and_then(|v| v.as_str())
            .and_then(brush::engines::Engine::parse)
            .map(|e| e.spec()),
        live: t
            .get("live")
            .and_then(|l| serde_json::from_value::<krayumi_brush_look::Live>(l.clone()).ok()),
    }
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

/// The texture the current brush paints with now: its own, with the engine Help's live
/// previews try on it (`Tooling::engine_try`; never saved to the brush).
pub fn texture_now(s: &crate::state::State) -> Texture {
    let mut t = texture(s.paint_brush());
    if let Some(e) = s.tooling.engine_try.as_deref() {
        t.engine = brush::engines::Engine::parse(e).map(|e| e.spec());
    } else if s.tool == crate::state::Tool::Smudge && s.brush_px() >= SMEAR_FROM {
        t.engine = Some(smudge_engine(s).spec());
    }
    t
}

/// From this size (px across) the Smudge tool smears (#1122): a smudging brush picks a
/// colour up and lays it down, which at big sizes paints flat blobs of one muddy colour.
/// Below it, the brush's own smudge, its tip and texture showing.
pub const SMEAR_FROM: f32 = 60.0;

/// The Smudge tool's way at big sizes: a smear, each step blending in the paint a step
/// behind, so the colours are dragged along as they are. Its Strength: how far the paint is
/// carried.
pub fn smudge_engine(s: &crate::state::State) -> brush::engines::Engine {
    let k = s.tooling.smudge_strength.clamp(0.0, 1.0);
    brush::engines::Engine::Deform {
        mode: brush::engines::Deform::Smear,
        strength: 0.15 + 0.85 * k,
    }
}

/// The painter's next strokes textured as `t` says (the current app's `styleStrokes`):
/// `ids` keeps which pictures the painter already has (picture id → the painter's).
pub fn style(p: &mut Painter, t: &Texture, ids: &mut HashMap<String, u32>) {
    krayumi_brush_look::style(p, t, ids, &mut |id| {
        picture(id).map(|pic| krayumi_brush_look::Grey {
            w: pic.w,
            h: pic.h,
            px: pic.px.clone(),
        })
    });
}

/// The brushes of a category, in the library's order.
/// The Sketching set (#1159): the brushes most people reach for first, for rough sketches
/// and construction lines, gathered from the material sets (a set lists brushes, it
/// doesn't move them). Its id in the Brushes card.
pub const SKETCHING: &str = "sketching";
pub const SKETCHING_NAME: &str = "Sketching";
pub const SKETCHING_BRUSHES: [&str; 14] = [
    "aotz-001-sketch",
    "deevad-2b-pencil",
    "aotz-002-sketch-b",
    "aotz-003-sketch-6b",
    "aotz-004-sketch-f",
    "deevad-4h-pencil",
    "ramon-sketch-1",
    "kaerhon-v1-sketcher2-sk",
    "dirty-finesketch",
    "dirty-rough-pencil",
    "pencilpilot-rough-pencil",
    "deevad-chalk",
    "dirty-calligraphy-sketch",
    "aotz-040-marker",
];

/// The Sketching set's brushes there are (in its order).
pub fn sketching() -> impl Iterator<Item = &'static Bundled> {
    SKETCHING_BRUSHES.iter().filter_map(|id| bundled(id))
}

pub fn in_category(cat: &str) -> impl Iterator<Item = &'static Bundled> + '_ {
    brushes().iter().filter(move |b| b.category == cat)
}

/// The bundled brushes whose name or author has `q` in it (any case), in the library's order.
pub fn search(q: &str) -> Vec<&'static Bundled> {
    let q = q.trim().to_lowercase();
    brushes()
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
    match s.tool {
        Tool::Eraser => s.eraser_id = id.to_string(),
        Tool::Smudge => s.smudge_id = id.to_string(),
        _ => s.brush_id = id.to_string(),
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

/// How long the picked brush's tapers are (screen px): its own, else a mouse's when the
/// stroke is drawn with one.
pub fn taper_of(s: &State) -> f32 {
    match s.settings.brush_tapers.get(s.paint_brush()) {
        Some(t) => *t,
        None if !s.tooling.pen_input => s.settings.mouse_taper,
        None => 0.0,
    }
}

/// The picked brush's own taper (screen px; 0: none, so a mouse's).
pub fn own_taper(s: &State) -> f32 {
    s.settings
        .brush_tapers
        .get(s.paint_brush())
        .copied()
        .unwrap_or(0.0)
}

pub fn set_taper(s: &mut State, px: f32) {
    let px = px.round().clamp(0.0, 200.0);
    let id = s.paint_brush().to_string();
    if px <= 0.0 {
        s.settings.brush_tapers.remove(&id);
    } else {
        s.settings.brush_tapers.insert(id, px);
    }
}

/// Whether the picked brush glazes (a stroke stays one even opacity where it crosses
/// itself, never past the opacity set) rather than building up: every brush does unless
/// Build up is picked for it (#1142: at 5 % a stroke's dabs built up to almost solid).
pub fn glazes(s: &State) -> bool {
    glaze_of(&s.settings, s.paint_brush())
}

/// Whether brush `id` glazes ([`glazes`]).
pub fn glaze_of(st: &crate::settings::Settings, id: &str) -> bool {
    !st.brush_builds.contains(id)
}

/// Whether the next stroke glazes: the Brush (not the eraser, smudge or clone) with a
/// glazing brush.
pub fn glazes_now(s: &State) -> bool {
    // (at full opacity a glaze is the stroke as it builds up: it stays an editable stroke)
    s.tool == crate::state::Tool::Brush
        && glazes(s)
        && crate::shell::engine::tools::stroke_opacity(s) < 0.995
}

pub fn set_glaze(s: &mut State, on: bool) {
    let id = s.paint_brush().to_string();
    if on {
        s.settings.brush_builds.remove(&id);
        s.settings.brush_glazes.insert(id);
    } else {
        s.settings.brush_glazes.remove(&id);
        s.settings.brush_builds.insert(id);
    }
}

/// How much wider than its own size brush `id` paints at pressure `p` (its pressure →
/// size curve; 1 for a brush whose size doesn't follow pressure).
pub fn pressure_size(id: &str, p: f32) -> f32 {
    let Some(b) = parsed(id) else {
        return 1.0;
    };
    let r = b.get(BrushSetting::Radius);
    let off: f32 = r
        .inputs
        .iter()
        .filter(|m| m.input == hokusai::BrushInput::Pressure)
        .map(|m| m.eval(p.clamp(0.0, 1.0)))
        .sum();
    off.exp().clamp(0.05, 20.0)
}

/// A brush's colour dynamics (S18-T19), kept in its file under "krayumi": how much its
/// dabs blend to the second colour as the pen presses harder or leans over, and how far
/// each stroke's colour strays (hue, shade: 0–0.5), once a stroke.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ColourDyn {
    pub pressure_mix: f32,
    pub tilt_mix: f32,
    pub stroke_hue: f32,
    pub stroke_shade: f32,
}

impl ColourDyn {
    pub fn mixes(&self) -> bool {
        self.pressure_mix > 0.0 || self.tilt_mix > 0.0
    }
}

pub fn colour_dynamics(id: &str) -> ColourDyn {
    let Some(v) = source(id).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return ColourDyn::default();
    };
    let k = &v["krayumi"];
    let n = |key: &str, hi: f64| k[key].as_f64().unwrap_or(0.0).clamp(0.0, hi) as f32;
    ColourDyn {
        pressure_mix: n("pressureColour", 1.0),
        tilt_mix: n("tiltColour", 1.0),
        stroke_hue: n("strokeHueJitter", 0.5),
        stroke_shade: n("strokeShadeJitter", 0.5),
    }
}

/// The colour a stroke paints in: `c`, strayed once for the stroke as `d` says (`seed`
/// picks how far: the same seed, the same colour).
pub fn stroke_colour(c: [f32; 4], d: &ColourDyn, seed: u32) -> [f32; 4] {
    if d.stroke_hue <= 0.0 && d.stroke_shade <= 0.0 {
        return c;
    }
    let r = |k: u32| {
        let mut x = seed.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 15;
        x = x.wrapping_mul(0x2C1B_3C6D);
        x ^= x >> 12;
        (x % 10_000) as f32 / 10_000.0 * 2.0 - 1.0
    };
    let [h, sat, v] = crate::shell::tools::rgb_to_hsv(c);
    // (hue in degrees: the jitter's a share of the circle)
    let h = (h + r(1) * d.stroke_hue * 360.0).rem_euclid(360.0);
    let v = (v + r(2) * d.stroke_shade).clamp(0.0, 1.0);
    let mut out = crate::shell::tools::hsv_to_rgb(h, sat, v);
    out[3] = c[3];
    out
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

    /// #1159: the Sketching set's brushes are all in the library, the default brush is
    /// one of them, and each stays in its own set too.
    #[test]
    fn the_sketching_set_is_whole_and_holds_the_default_brush() {
        assert_eq!(
            sketching().count(),
            SKETCHING_BRUSHES.len(),
            "every Sketching brush exists"
        );
        assert!(
            SKETCHING_BRUSHES.contains(&DEFAULT_BRUSH),
            "new drawings start on a sketching pencil"
        );
        for b in sketching() {
            assert!(
                in_category(b.category).any(|x| x.id == b.id),
                "{} stays in its set",
                b.id
            );
        }
    }

    /// A brush engine goes with a line stroke and comes back (so it's redrawn, and drawn
    /// by peers, by the engine); Deform's strokes stay pixels; a live preview's engine is
    /// only for the strokes it draws.
    #[test]
    fn a_brush_engine_rides_with_its_strokes() {
        let mut t = Texture {
            engine: Some("sketch reach=20 density=0.5 weight=0.4".into()),
            ..Texture::default()
        };
        assert!(t.on() && !t.pixels_only());
        let line = t.for_line().unwrap();
        assert_eq!(
            line.engine.as_deref(),
            Some("sketch reach=20 density=0.5 weight=0.4")
        );
        assert_eq!(Texture::of_line(Some(&line)).engine(), t.engine());
        t.engine = Some("deform mode=swirl strength=0.6".into());
        assert!(t.pixels_only());
        // a preview's engine on the current brush, never on the brush itself
        let mut s = crate::state::State::demo();
        let before = texture(s.paint_brush());
        s.tooling.engine_try = Some("hatch angle=30".into());
        assert!(matches!(
            texture_now(&s).engine(),
            Some(brush::engines::Engine::Hatch { angle, .. }) if angle == 30.0
        ));
        assert_eq!(texture(s.paint_brush()), before);
    }

    #[test]
    fn the_library_is_the_current_apps() {
        // (as many as the current app's manifest lists: its free brushes and its packs,
        // with the private packs when this build has them)
        let m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
        assert_eq!(BUILT_BRUSHES.len(), m["brushes"].as_array().unwrap().len());
        assert_eq!(
            BUILT_CATEGORIES.len(),
            m["categories"].as_array().unwrap().len()
        );
        assert!(BUILT_BRUSHES.len() >= 312);
        assert_eq!(BUILT_CATEGORIES[0], ("animation", "Animation"));
        // every brush in one of the categories, every category with brushes
        for b in BUILT_BRUSHES {
            assert!(
                BUILT_CATEGORIES.iter().any(|c| c.0 == b.category),
                "{}",
                b.id
            );
        }
        for (c, _) in BUILT_CATEGORIES {
            assert!(in_category(c).count() > 0, "{c}");
        }
        assert_eq!(in_category("fx").count(), 58);
        assert_eq!(bundled(DEFAULT_BRUSH).unwrap().name, "2B pencil");
        assert_eq!(bundled(STARTING_BRUSH).unwrap().name, "Round nib");
        assert_eq!(bundled(DEFAULT_ERASER).unwrap().category, "erasers");
        // ids are unique
        let ids: std::collections::HashSet<_> = BUILT_BRUSHES.iter().map(|b| b.id).collect();
        assert_eq!(ids.len(), BUILT_BRUSHES.len());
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

#[cfg(test)]
mod curve_tests {
    use super::*;

    /// S18-T15: the curve goes through its points, never turns back down, and a flat zone for
    /// light touches stays flat.
    #[test]
    fn a_pressure_curve_goes_through_its_points_and_never_dips() {
        let pts = vec![[0.0, 0.0], [0.3, 0.05], [0.6, 0.7], [1.0, 1.0]];
        for q in &pts {
            assert!((through(&pts, q[0]) - q[1]).abs() < 1e-4, "{q:?}");
        }
        let mut was = 0.0;
        for k in 0..=100 {
            let y = through(&pts, k as f32 / 100.0);
            assert!(y >= was - 1e-5, "dips at {k}: {was} → {y}");
            was = y;
        }
        // a flat zone: light touches barely draw
        let flat = vec![[0.0, 0.0], [0.25, 0.0], [1.0, 1.0]];
        assert!(through(&flat, 0.15) < 0.01);
        // the presets as points give the firmness's curve back
        let p = firmness_points(1.8);
        assert!((through(&p, 0.5) - pressure_curve(0.5, 1.8)).abs() < 0.02);
        // cleaning: sorted, ends at 0 and 1, junk out
        let c = clean_points(&[[0.7, 0.5], [0.1, 0.2], [f32::NAN, 0.1], [0.9, 1.4]]);
        assert_eq!(c.first().unwrap()[0], 0.0);
        assert_eq!(c.last().unwrap(), &[1.0, 1.0]);
    }
}

// ---- the brush cursor's shape (S18-T17) ----

/// How the brush's tip looks for the cursor: round, an ellipse (its long to short ratio and
/// its turn, degrees, as MyPaint's elliptical dab has them), or a picture tip's outline
/// (points round it, within a unit circle).
#[derive(Debug, Clone, PartialEq)]
pub enum TipShape {
    Round,
    Ellipse { ratio: f32, angle: f32 },
    Outline(std::sync::Arc<Vec<(f32, f32)>>),
}

/// The tip's shape for brush `id` (remembered: a picture's outline is traced once).
pub fn tip_shape(id: &str) -> TipShape {
    static KEPT: OnceLock<std::sync::Mutex<HashMap<String, TipShape>>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some(t) = kept.lock().ok().and_then(|k| k.get(id).cloned()) {
        return t;
    }
    let shape = texture(id)
        .tip
        .as_deref()
        .and_then(picture)
        .and_then(|p| tip_outline(&p.px, p.w, p.h))
        .map(|o| TipShape::Outline(std::sync::Arc::new(o)))
        .or_else(|| {
            let b = parsed(id)?;
            let ratio = b.get(BrushSetting::EllipticalDabRatio).base_value;
            let angle = b.get(BrushSetting::EllipticalDabAngle).base_value;
            (ratio > 1.05).then_some(TipShape::Ellipse { ratio, angle })
        })
        .unwrap_or(TipShape::Round);
    if let Ok(mut k) = kept.lock() {
        k.insert(id.to_string(), shape.clone());
    }
    shape
}

/// A picture tip's outline: where its ink (more than a quarter) meets the paper, traced as
/// the longest closed line round it (marching squares, on the picture made at most 64 px
/// across), simplified, centred and fitted in a unit circle. None for a blank picture.
pub fn tip_outline(px: &[u8], w: u32, h: u32) -> Option<Vec<(f32, f32)>> {
    if w == 0 || h == 0 || px.len() < (w * h) as usize {
        return None;
    }
    let step = (w.max(h) as f32 / 64.0).max(1.0);
    let (gw, gh) = (
        (w as f32 / step).ceil() as usize,
        (h as f32 / step).ceil() as usize,
    );
    // (a cell of the grid is inked when the picture under its middle is)
    let ink = |gx: isize, gy: isize| -> bool {
        if gx < 0 || gy < 0 || gx as usize >= gw || gy as usize >= gh {
            return false;
        }
        let x = ((gx as f32 + 0.5) * step) as u32;
        let y = ((gy as f32 + 0.5) * step) as u32;
        px[(y.min(h - 1) * w + x.min(w - 1)) as usize] > 64
    };
    // the boundary's edges between inked and blank cells, as directed pieces (ink on the
    // left), joined into closed lines
    let mut next: HashMap<(isize, isize), Vec<(isize, isize)>> = HashMap::new();
    for gy in -1..=gh as isize {
        for gx in -1..=gw as isize {
            if !ink(gx, gy) {
                continue;
            }
            for (dx, dy, a, b) in [
                (0, -1, (gx, gy), (gx + 1, gy)),
                (1, 0, (gx + 1, gy), (gx + 1, gy + 1)),
                (0, 1, (gx + 1, gy + 1), (gx, gy + 1)),
                (-1, 0, (gx, gy + 1), (gx, gy)),
            ] {
                if !ink(gx + dx, gy + dy) {
                    next.entry(a).or_default().push(b);
                }
            }
        }
    }
    let mut best: Vec<(isize, isize)> = Vec::new();
    while let Some((&start, _)) = next.iter().find(|(_, v)| !v.is_empty()) {
        let mut line = vec![start];
        let mut at = start;
        while let Some(n) = next.get_mut(&at).and_then(|v| v.pop()) {
            at = n;
            if at == start {
                break;
            }
            line.push(at);
        }
        if line.len() > best.len() {
            best = line;
        }
    }
    if best.len() < 3 {
        return None;
    }
    let pts: Vec<(f32, f32)> = best.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
    // centred on the picture's middle, fitted in a unit circle
    let (cx, cy) = (gw as f32 / 2.0, gh as f32 / 2.0);
    let far = pts
        .iter()
        .map(|p| (p.0 - cx).hypot(p.1 - cy))
        .fold(0.0f32, f32::max)
        .max(1e-3);
    let mut ring: Vec<(f32, f32)> = pts
        .iter()
        .map(|p| ((p.0 - cx) / far, (p.1 - cy) / far))
        .collect();
    ring.push(ring[0]);
    let mut out = super::quickshape::simplify(&ring, 0.02);
    out.pop();
    (out.len() >= 3).then_some(out)
}

#[cfg(test)]
mod dynamics_tests {
    use super::*;

    /// S18-T19: a stroke's colour strays once, by its seed: the same seed the same colour,
    /// other seeds others; a brush without the jitter paints the colour as it is.
    #[test]
    fn a_strokes_colour_strays_once_by_its_seed() {
        let c = [0.2, 0.6, 0.3, 1.0];
        assert_eq!(stroke_colour(c, &ColourDyn::default(), 5), c);
        let d = ColourDyn {
            stroke_hue: 0.1,
            stroke_shade: 0.1,
            ..ColourDyn::default()
        };
        assert_eq!(stroke_colour(c, &d, 5), stroke_colour(c, &d, 5));
        let all: Vec<[f32; 4]> = (0..8).map(|k| stroke_colour(c, &d, k * 7919)).collect();
        assert!(all.windows(2).any(|w| w[0] != w[1]), "seeds stray: {all:?}");
        assert!(
            all.iter()
                .all(|x| (0..3).all(|i| (x[i] - c[i]).abs() < 0.4)),
            "near the colour: {all:?}"
        );
    }
}

#[cfg(test)]
mod tip_tests {
    use super::*;

    #[test]
    fn a_picture_tips_outline_is_traced_round_its_ink() {
        // a 40 × 20 bar of ink in a 64 × 64 picture: an outline about twice as wide as tall
        let (w, h) = (64u32, 64u32);
        let px: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                if (12..52).contains(&x) && (22..42).contains(&y) {
                    255
                } else {
                    0
                }
            })
            .collect();
        let o = tip_outline(&px, w, h).expect("an outline");
        let (xs, ys): (Vec<f32>, Vec<f32>) = o.iter().copied().unzip();
        let wide = xs.iter().cloned().fold(f32::MIN, f32::max)
            - xs.iter().cloned().fold(f32::MAX, f32::min);
        let tall = ys.iter().cloned().fold(f32::MIN, f32::max)
            - ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!((wide / tall - 2.0).abs() < 0.2, "{wide} × {tall}");
        assert!(o.len() <= 8, "a bar is a few corners: {}", o.len());
        assert!(tip_outline(&vec![0; 64 * 64], 64, 64).is_none());
    }
}
