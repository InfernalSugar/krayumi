//! My brushes: brushes made, adjusted or imported here, kept in the config folder
//! (`my-brushes.json`, in the shape the current app keeps them: `pp.myBrushes`), with their
//! pictures (picture tips and grains: `brush-textures/`) and each brush's texture settings
//! (`brush-texture-settings.json`).
//!
//! Each is a brush file (a bundled brush, `base`, or an imported brush's own, `source`) plus
//! changes (`tweaks`) put into its settings before the engine loads it, as the current app's
//! `applyTweaks` does.
//!
//! Read once, the first time a brush here is asked for; written off the window's thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Texture;

/// One of My brushes (the current app's `CustomBrush`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Custom {
    pub id: String,
    pub name: String,
    /// the bundled brush it starts from (others drawing together see this one)
    pub base: String,
    /// changes to its settings (the current app's `BrushTweaks`, by name)
    #[serde(default)]
    pub tweaks: Map<String, Value>,
    /// an imported brush file's own settings (used instead of `base`'s)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A grey picture (255 = paint): a picture tip or a grain.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub id: String,
    pub name: String,
    /// "tip" or "grain"
    pub kind: String,
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PictureEntry {
    id: String,
    name: String,
    kind: String,
    w: u32,
    h: u32,
}

#[derive(Default)]
struct Store {
    brushes: Vec<Custom>,
    pictures: Vec<Arc<Picture>>,
    textures: HashMap<String, Texture>,
}

/// What a new brush starts from: a plain round brush (the current app's `NEW_BRUSH_BASE`).
pub const NEW_BRUSH_BASE: &str = "experimental-basic";

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Goes up whenever My brushes change (parsed brushes and pictures made from them are
/// made again).
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

fn dir() -> PathBuf {
    crate::paths::config_dir()
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(read()))
}

/// The folder last read (tests each use their own: the store is read again for another).
fn read() -> Store {
    let d = dir();
    let brushes: Vec<Custom> = std::fs::read_to_string(d.join("my-brushes.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Custom>(v).ok())
        .filter(|b| super::is_custom(&b.id) && !b.base.is_empty())
        .collect();
    let entries: Vec<PictureEntry> =
        std::fs::read_to_string(d.join("brush-textures").join("index.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
    let pictures = entries
        .into_iter()
        .filter_map(|e| {
            let px = read_grey(&d.join("brush-textures").join(format!("{}.png", e.id)))?;
            (px.len() == (e.w * e.h) as usize).then(|| {
                Arc::new(Picture {
                    id: e.id,
                    name: e.name,
                    kind: e.kind,
                    w: e.w,
                    h: e.h,
                    px,
                })
            })
        })
        .collect();
    let textures = std::fs::read_to_string(d.join("brush-texture-settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<HashMap<String, Value>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(k, v)| Some((k, serde_json::from_value::<Texture>(v).ok()?)))
        .collect();
    Store {
        brushes,
        pictures,
        textures,
    }
}

fn read_grey(path: &std::path::Path) -> Option<Vec<u8>> {
    let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    (info.color_type == png::ColorType::Grayscale && info.bit_depth == png::BitDepth::Eight)
        .then(|| buf[..info.buffer_size()].to_vec())
}

fn grey_png(w: u32, h: u32, px: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Eight);
        if let Ok(mut wr) = e.write_header() {
            let _ = wr.write_image_data(px);
        }
    }
    out
}

/// Writes what changed, on another thread.
fn keep(files: Vec<(PathBuf, Vec<u8>)>) {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    // (in tests, at once: the next test reads them back)
    #[cfg(test)]
    for (p, b) in files {
        let _ = crate::paths::write_atomic(&p, &b);
    }
    #[cfg(not(test))]
    std::thread::spawn(move || {
        for (p, b) in files {
            if let Err(e) = crate::paths::write_atomic(&p, &b) {
                eprintln!("krayumi: My brushes not kept ({e})");
            }
        }
    });
}

fn brushes_file(s: &Store) -> (PathBuf, Vec<u8>) {
    (
        dir().join("my-brushes.json"),
        serde_json::to_vec_pretty(&s.brushes).unwrap_or_default(),
    )
}

fn textures_file(s: &Store) -> (PathBuf, Vec<u8>) {
    (
        dir().join("brush-texture-settings.json"),
        serde_json::to_vec_pretty(&s.textures).unwrap_or_default(),
    )
}

fn pictures_file(s: &Store) -> (PathBuf, Vec<u8>) {
    let list: Vec<PictureEntry> = s
        .pictures
        .iter()
        .map(|p| PictureEntry {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: p.kind.clone(),
            w: p.w,
            h: p.h,
        })
        .collect();
    (
        dir().join("brush-textures").join("index.json"),
        serde_json::to_vec_pretty(&list).unwrap_or_default(),
    )
}

/// Every one of My brushes, in their order.
pub fn list() -> Vec<Custom> {
    store()
        .lock()
        .map(|s| s.brushes.clone())
        .unwrap_or_default()
}

pub fn get(id: &str) -> Option<Custom> {
    store()
        .lock()
        .ok()?
        .brushes
        .iter()
        .find(|b| b.id == id)
        .cloned()
}

/// A new id (several can be made in the same millisecond when importing a set).
fn new_id(taken: &[Custom]) -> String {
    static MADE: AtomicU64 = AtomicU64::new(0);
    loop {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let n = MADE.fetch_add(1, Ordering::Relaxed) % 1296;
        let id = format!("my-{}{}", base36(t), base36(n));
        if !taken.iter().any(|b| b.id == id) {
            return id;
        }
    }
}

fn base36(mut v: u64) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(D[(v % 36) as usize]);
        v /= 36;
        if v == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A name as kept: trimmed, at most 40 characters, never empty.
fn tidy_name(n: &str) -> String {
    let n: String = n.trim().chars().take(40).collect();
    if n.is_empty() { "My brush".into() } else { n }
}

/// Keeps a new brush (`id` empty) or changes the one with its id. Returns it as kept.
pub fn save(mut b: Custom) -> Custom {
    let Ok(mut s) = store().lock() else { return b };
    if !super::is_custom(&b.id) || !s.brushes.iter().any(|x| x.id == b.id) {
        b.id = new_id(&s.brushes);
    }
    b.name = tidy_name(&b.name);
    match s.brushes.iter().position(|x| x.id == b.id) {
        // (an edited brush keeps its place)
        Some(i) => s.brushes[i] = b.clone(),
        None => s.brushes.push(b.clone()),
    }
    keep(vec![brushes_file(&s)]);
    b
}

/// A copy of brush `id` (bundled or one of mine) as a new one of My brushes, named
/// "<name> copy", with its texture settings. Returns it.
pub fn duplicate(id: &str) -> Option<Custom> {
    let copy = match get(id) {
        Some(c) => Custom {
            id: String::new(),
            name: format!("{} copy", c.name),
            ..c
        },
        None => {
            let b = super::bundled(id)?;
            Custom {
                id: String::new(),
                name: format!("{} copy", b.name),
                base: b.id.into(),
                tweaks: Map::new(),
                source: None,
            }
        }
    };
    let t = texture_of(id).filter(|_| is_mine(id));
    let kept = save(copy);
    if let Some(t) = t {
        set_texture_of(&kept.id, Some(t));
    }
    Some(kept)
}

fn is_mine(id: &str) -> bool {
    super::is_custom(id)
}

pub fn rename(id: &str, name: &str) -> bool {
    let Some(mut b) = get(id) else { return false };
    b.name = name.to_string();
    save(b);
    true
}

/// Takes brush `id` out of My brushes (and its texture settings; its pictures stay, as
/// the current app keeps them).
pub fn delete(id: &str) -> bool {
    let Ok(mut s) = store().lock() else {
        return false;
    };
    let n = s.brushes.len();
    s.brushes.retain(|b| b.id != id);
    if s.brushes.len() == n {
        return false;
    }
    s.textures.remove(id);
    keep(vec![brushes_file(&s), textures_file(&s)]);
    true
}

/// One of My brushes' texture settings (none: it has its own, plain).
pub fn texture_of(id: &str) -> Option<Texture> {
    store().lock().ok()?.textures.get(id).cloned()
}

/// Keeps `t` as brush `id`'s texture settings (None: back to its own).
pub fn set_texture_of(id: &str, t: Option<Texture>) {
    let Ok(mut s) = store().lock() else { return };
    match t {
        Some(t) => s.textures.insert(id.to_string(), t),
        None => s.textures.remove(id),
    };
    keep(vec![textures_file(&s)]);
}

/// Every kept picture (tips and grains), oldest first.
pub fn pictures() -> Vec<Arc<Picture>> {
    store()
        .lock()
        .map(|s| s.pictures.clone())
        .unwrap_or_default()
}

/// A kept picture by its id.
pub fn picture(id: &str) -> Option<Arc<Picture>> {
    store()
        .lock()
        .ok()?
        .pictures
        .iter()
        .find(|p| p.id == id)
        .cloned()
}

/// Keeps a grey picture as a tip or grain. Returns its id.
pub fn save_picture(name: &str, kind: &str, w: u32, h: u32, px: Vec<u8>) -> Option<String> {
    if w == 0 || h == 0 || px.len() != (w * h) as usize {
        return None;
    }
    let Ok(mut s) = store().lock() else {
        return None;
    };
    static MADE: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let id = format!(
        "img-{}-{}",
        base36(t),
        base36(MADE.fetch_add(1, Ordering::Relaxed) % 46656)
    );
    let png = grey_png(w, h, &px);
    s.pictures.push(Arc::new(Picture {
        id: id.clone(),
        name: name.chars().take(40).collect(),
        kind: kind.into(),
        w,
        h,
        px,
    }));
    keep(vec![
        (dir().join("brush-textures").join(format!("{id}.png")), png),
        pictures_file(&s),
    ]);
    Some(id)
}

// ---- the current app's `applyTweaks` ----

/// A piecewise-linear brush curve at `x`, as the engine reads it (the current app's `at`).
fn curve_at(pts: Option<&Vec<(f64, f64)>>, x: f64) -> f64 {
    let Some(pts) = pts.filter(|p| !p.is_empty()) else {
        return 0.0;
    };
    if pts.len() == 1 {
        return pts[0].1;
    }
    let (mut x0, mut y0) = pts[0];
    let (mut x1, mut y1) = pts[1];
    let mut i = 2;
    while i < pts.len() && x > x1 {
        (x0, y0) = (x1, y1);
        (x1, y1) = pts[i];
        i += 1;
    }
    if x0 == x1 || y0 == y1 {
        return y0;
    }
    (y1 * (x - x0) + y0 * (x1 - x)) / (x1 - x0)
}

fn span(pts: Option<&Vec<(f64, f64)>>) -> f64 {
    match pts {
        Some(p) if !p.is_empty() => {
            let max = p.iter().map(|q| q.1).fold(f64::MIN, f64::max);
            let min = p.iter().map(|q| q.1).fold(f64::MAX, f64::min);
            max - min
        }
        _ => 0.0,
    }
}

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}

/// A brush file's settings as numbers: `(base, inputs)` by setting name.
type Settings = HashMap<String, (f64, HashMap<String, Vec<(f64, f64)>>)>;

fn settings_of(doc: &Value) -> Settings {
    let mut out = Settings::new();
    let Some(s) = doc.get("settings").and_then(Value::as_object) else {
        return out;
    };
    for (k, v) in s {
        let base = v.get("base_value").and_then(Value::as_f64).unwrap_or(0.0);
        let mut inputs = HashMap::new();
        if let Some(i) = v.get("inputs").and_then(Value::as_object) {
            for (name, pts) in i {
                let pts: Vec<(f64, f64)> = pts
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)))
                            .collect()
                    })
                    .unwrap_or_default();
                inputs.insert(name.clone(), pts);
            }
        }
        out.insert(k.clone(), (base, inputs));
    }
    out
}

/// Wet mix (S18-T25): full dilution leaves this share of the opacity off; a full paint
/// load runs out over `CHARGE_LONG` of the brush's radii, the least over `CHARGE_SHORT`.
const DILUTE: f64 = 0.8;
const CHARGE_LONG: f64 = 400.0;
const CHARGE_SHORT: f64 = 15.0;
/// Full dilution evens out the dabs' overlap this much (MyPaint's `opaque_linearize`).
const DILUTE_EVEN: f64 = 0.9;

/// A brush file's own `opaque_linearize`, before dilution changed it.
fn own_linearize(myb: &str) -> f64 {
    let v: Value = serde_json::from_str(myb).unwrap_or(Value::Null);
    v["krayumi"]["ownLinearize"]
        .as_f64()
        .or_else(|| v["settings"]["opaque_linearize"]["base_value"].as_f64())
        .unwrap_or(0.0)
        .clamp(0.0, 2.0)
}

/// The brush editor's settings for a brush file (the current app's `tweaksOf`): what the
/// brush really draws with.
pub fn tweaks_of(myb: &str) -> Map<String, Value> {
    let doc: Value = serde_json::from_str(myb).unwrap_or(Value::Null);
    let s = settings_of(&doc);
    let base = |k: &str, d: f64| s.get(k).map_or(d, |v| v.0);
    let input = |k: &str, i: &str| s.get(k).and_then(|v| v.1.get(i));
    let opaque = base("opaque", 1.0);
    let op = input("opaque", "pressure");
    let full = clamp(opaque + curve_at(op, 1.0), 0.0, 1.0);
    let light = clamp(opaque + curve_at(op, 0.0), 0.0, 1.0);
    let speed = input("radius_logarithmic", "speed1");
    let speed_op = input("opaque", "speed1");
    let charge = input("opaque", "stroke");
    // (wet mix: dilution thins the paint, kept as a factor on the opacity)
    let dilution = clamp(
        doc["krayumi"]["wetDilution"].as_f64().unwrap_or(0.0),
        0.0,
        1.0,
    );
    let thinned = 1.0 - DILUTE * dilution;
    // (Krayumi's own: the colour dynamics, kept under "krayumi")
    let own = |k: &str, hi: f64| clamp(doc["krayumi"][k].as_f64().unwrap_or(0.0), 0.0, hi);
    let tilt = input("radius_logarithmic", "tilt_declination");
    let some = |p: Option<&Vec<(f64, f64)>>| p.is_some_and(|p| !p.is_empty());
    let v = json!({
        "size": clamp(base("radius_logarithmic", 2.0).exp(), 0.5, 120.0),
        "sizeRandom": clamp(base("radius_by_random", 0.0), 0.0, 1.0),
        "hardness": clamp(base("hardness", 0.8), 0.0, 1.0),
        "roundness": clamp(base("elliptical_dab_ratio", 1.0), 1.0, 10.0),
        "angle": clamp(base("elliptical_dab_angle", 90.0), 0.0, 180.0),
        "followDirection": span(input("elliptical_dab_angle", "direction")) > 0.0,
        "spacing": clamp(base("dabs_per_actual_radius", 2.0) + base("dabs_per_basic_radius", 0.0), 0.5, 10.0),
        "smoothing": clamp(base("slow_tracking", 0.0), 0.0, 10.0),
        "jitter": clamp(base("offset_by_random", 0.0), 0.0, 1.5),
        "shake": clamp(base("tracking_noise", 0.0), 0.0, 2.0),
        "pressureSize": (span(input("radius_logarithmic", "pressure")) / 1.6).min(1.0),
        "pressureOpacity": if full > 0.0 { clamp((full - light) / full, 0.0, 1.0) } else { 0.0 },
        "speedSize": if some(speed) { clamp((curve_at(speed, 4.0) - curve_at(speed, 0.0)) / 2.0, -1.0, 1.0) } else { 0.0 },
        "tiltSize": if some(tilt) { clamp((curve_at(tilt, 0.0) - curve_at(tilt, 90.0)) / 1.2, 0.0, 1.0) } else { 0.0 },
        "opacity": clamp(full / thinned, 0.0, 1.0),
        "wetDilution": dilution,
        "wetCharge": if some(charge) { clamp((CHARGE_LONG.ln() - base("stroke_duration_logarithmic", 4.0)) / (CHARGE_LONG.ln() - CHARGE_SHORT.ln()), 0.0, 1.0) } else { 0.0 },
        "speedOpacity": if some(speed_op) && full > 0.0 { clamp(-curve_at(speed_op, 4.0) / full, 0.0, 1.0) } else { 0.0 },
        "pressureColour": own("pressureColour", 1.0),
        "tiltColour": own("tiltColour", 1.0),
        "strokeHueJitter": own("strokeHueJitter", 0.5),
        "strokeShadeJitter": own("strokeShadeJitter", 0.5),
        "smudge": clamp(base("smudge", 0.0) + curve_at(input("smudge", "pressure"), 1.0), 0.0, 1.0),
        "smudgeLength": clamp(base("smudge_length", 0.5), 0.0, 1.0),
        "hueJitter": clamp(span(input("change_color_h", "random")) / 2.0, 0.0, 0.5),
        "shadeJitter": clamp(span(input("change_color_v", "random")) / 2.0, 0.0, 0.5),
    });
    match v {
        Value::Object(mut m) => {
            if let Some(adv) = doc["krayumi"]["advanced"]
                .as_object()
                .filter(|a| !a.is_empty())
            {
                m.insert("advanced".into(), Value::Object(adv.clone()));
            }
            m
        }
        _ => Map::new(),
    }
}

/// A setting as the Advanced page keeps it, checked: `{"base_value": n, "inputs": {input:
/// [[x, y], …]}}` with known inputs, finite numbers and x rising (None: not one).
pub fn clean_setting(v: &Value) -> Option<Value> {
    let base = v.get("base_value")?.as_f64().filter(|x| x.is_finite())?;
    let mut inputs = Map::new();
    if let Some(ins) = v.get("inputs").and_then(Value::as_object) {
        for (name, pts) in ins {
            if hokusai::BrushInput::from_cname(name).is_none() {
                continue;
            }
            let mut ps: Vec<(f64, f64)> = pts
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let a = p.as_array()?;
                    let (x, y) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
                    (x.is_finite() && y.is_finite()).then_some((x, y))
                })
                .collect();
            ps.sort_by(|a, b| a.0.total_cmp(&b.0));
            ps.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
            if ps.len() >= 2 && ps.len() <= 64 {
                inputs.insert(
                    name.clone(),
                    json!(ps.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>()),
                );
            }
        }
    }
    Some(json!({"base_value": base, "inputs": inputs}))
}

/// A brush file with changes put in (the current app's `applyTweaks`: only those given).
pub fn apply_tweaks(myb: &str, t: &Map<String, Value>) -> String {
    if t.is_empty() {
        return myb.to_string();
    }
    let Ok(mut doc) = serde_json::from_str::<Value>(myb) else {
        return myb.to_string();
    };
    let num = |k: &str| t.get(k).and_then(Value::as_f64);
    let was = || tweaks_of(myb);
    let Some(root) = doc.as_object_mut() else {
        return myb.to_string();
    };
    if !root.get("settings").is_some_and(Value::is_object) {
        root.insert("settings".into(), json!({}));
    }
    let s = root["settings"].as_object_mut().expect("an object");
    fn setting<'a>(s: &'a mut Map<String, Value>, k: &str) -> &'a mut Map<String, Value> {
        let v = s
            .entry(k.to_string())
            .or_insert_with(|| json!({"base_value": 0.0, "inputs": {}}));
        if !v.is_object() {
            *v = json!({"base_value": 0.0, "inputs": {}});
        }
        let o = v.as_object_mut().expect("an object");
        if !o.get("inputs").is_some_and(Value::is_object) {
            o.insert("inputs".into(), json!({}));
        }
        o
    }
    let put = |s: &mut Map<String, Value>, k: &str, v: f64| {
        setting(s, k).insert("base_value".into(), json!(v));
    };
    let curve = |s: &mut Map<String, Value>, k: &str, input: &str, pts: Option<Value>| {
        let o = setting(s, k);
        let inputs = o["inputs"].as_object_mut().expect("an object");
        match pts {
            Some(p) => {
                inputs.insert(input.into(), p);
            }
            None => {
                inputs.remove(input);
            }
        }
    };
    if let Some(v) = num("size") {
        put(s, "radius_logarithmic", clamp(v, 0.5, 120.0).ln());
    }
    if let Some(v) = num("sizeRandom") {
        put(s, "radius_by_random", clamp(v, 0.0, 1.0));
    }
    if let Some(v) = num("hardness") {
        put(s, "hardness", clamp(v, 0.0, 1.0));
    }
    if let Some(v) = num("roundness") {
        put(s, "elliptical_dab_ratio", clamp(v, 1.0, 10.0));
    }
    if let Some(v) = num("angle") {
        put(s, "elliptical_dab_angle", clamp(v, 0.0, 180.0));
    }
    if let Some(v) = t.get("followDirection").and_then(Value::as_bool) {
        curve(
            s,
            "elliptical_dab_angle",
            "direction",
            v.then(|| json!([[0, 0], [180, 180]])),
        );
    }
    if let Some(v) = num("spacing") {
        put(s, "dabs_per_actual_radius", clamp(v, 0.5, 10.0));
        put(s, "dabs_per_basic_radius", 0.0);
    }
    if let Some(v) = num("smoothing") {
        put(s, "slow_tracking", clamp(v, 0.0, 10.0));
    }
    if let Some(v) = num("jitter") {
        put(s, "offset_by_random", clamp(v, 0.0, 1.5));
    }
    if let Some(v) = num("shake") {
        put(s, "tracking_noise", clamp(v, 0.0, 2.0));
    }
    if let Some(v) = num("pressureSize") {
        let p = clamp(v, 0.0, 1.0);
        curve(
            s,
            "radius_logarithmic",
            "pressure",
            (p > 0.0).then(|| json!([[0, -1.2 * p], [1, 0.4 * p]])),
        );
    }
    if let Some(v) = num("speedSize") {
        let v = clamp(v, -1.0, 1.0);
        curve(
            s,
            "radius_logarithmic",
            "speed1",
            (v != 0.0).then(|| json!([[0, 0], [4, 2.0 * v]])),
        );
    }
    if let Some(v) = num("tiltSize") {
        let v = clamp(v, 0.0, 1.0);
        curve(
            s,
            "radius_logarithmic",
            "tilt_declination",
            (v > 0.0).then(|| json!([[0, 1.2 * v], [90, 0]])),
        );
    }
    // (dilution thins the opacity: any of the three changed writes it again)
    let wet_keys = ["opacity", "pressureOpacity", "wetDilution", "wetCharge"];
    if wet_keys.iter().any(|k| num(k).is_some()) {
        let w = wet_keys.iter().any(|k| num(k).is_none()).then(was);
        let get = |k: &str| {
            num(k).unwrap_or_else(|| w.as_ref().and_then(|m| m.get(k)?.as_f64()).unwrap_or(0.0))
        };
        let o =
            clamp(get("opacity"), 0.0, 1.0) * (1.0 - DILUTE * clamp(get("wetDilution"), 0.0, 1.0));
        let p = clamp(get("pressureOpacity"), 0.0, 1.0);
        // (dilution: the dabs' overlap evened out, so thinner paint shows thinner; the
        // brush's own evening kept to go back to)
        let d = clamp(get("wetDilution"), 0.0, 1.0);
        let own = own_linearize(myb);
        put(
            s,
            "opaque_linearize",
            own + (DILUTE_EVEN - own).max(0.0) * d,
        );
        // the paint load: it runs out along the stroke (the stroke input, held at the end)
        let c = clamp(get("wetCharge"), 0.0, 1.0);
        if c > 0.0 {
            // (evenly on a log scale: the slider's middle runs out over ~77 radii)
            let ln = CHARGE_LONG.ln() + (CHARGE_SHORT.ln() - CHARGE_LONG.ln()) * c;
            put(s, "stroke_duration_logarithmic", ln);
            put(s, "stroke_holdtime", 10.0);
        }
        curve(
            s,
            "opaque",
            "stroke",
            (c > 0.0).then(|| json!([[0, 0], [1, -o]])),
        );
        put(s, "opaque", o * (1.0 - p));
        curve(
            s,
            "opaque",
            "pressure",
            (p > 0.0).then(|| json!([[0, 0], [1, o * p]])),
        );
        s.insert(
            "opaque_multiply".into(),
            json!({"base_value": 0, "inputs": {}}),
        );
    }
    if let Some(v) = num("smudge") {
        put(s, "smudge", clamp(v, 0.0, 1.0));
        curve(s, "smudge", "pressure", None);
    }
    if let Some(v) = num("smudgeLength") {
        put(s, "smudge_length", clamp(v, 0.0, 1.0));
        curve(s, "smudge_length", "stroke", None);
    }
    if let Some(v) = num("speedOpacity") {
        let v = clamp(v, 0.0, 1.0);
        let dil = num("wetDilution")
            .or_else(|| was().get("wetDilution")?.as_f64())
            .unwrap_or(0.0);
        let o = num("opacity")
            .or_else(|| was().get("opacity")?.as_f64())
            .unwrap_or(1.0)
            * (1.0 - DILUTE * clamp(dil, 0.0, 1.0));
        curve(
            s,
            "opaque",
            "speed1",
            (v > 0.0).then(|| json!([[0, 0], [4, -v * o]])),
        );
    }
    for (k, setting_name) in [
        ("hueJitter", "change_color_h"),
        ("shadeJitter", "change_color_v"),
    ] {
        if let Some(v) = num(k) {
            let v = clamp(v, 0.0, 0.5);
            curve(
                s,
                setting_name,
                "random",
                (v > 0.0).then(|| json!([[0, -v], [1, v]])),
            );
        }
    }
    // the Advanced page's settings, each as a whole (its base and every curve), over all
    // of the above; kept in the file too, so the creator reads them back (S18-T11)
    let advanced = t.get("advanced").and_then(Value::as_object).map(|adv| {
        let mut kept = Map::new();
        for (k, v) in adv {
            if hokusai::BrushSetting::from_cname(k).is_some()
                && let Some(clean) = clean_setting(v)
            {
                s.insert(k.clone(), clean.clone());
                kept.insert(k.clone(), clean);
            }
        }
        kept
    });
    if let Some(kept) = advanced {
        if !root.get("krayumi").is_some_and(Value::is_object) {
            root.insert("krayumi".into(), json!({}));
        }
        let k = root["krayumi"].as_object_mut().expect("an object");
        if kept.is_empty() {
            k.remove("advanced");
        } else {
            k.insert("advanced".into(), Value::Object(kept));
        }
    }
    // (the brush's own evening of overlaps, kept while dilution changes it)
    if let Some(d) = num("wetDilution") {
        if !root.get("krayumi").is_some_and(Value::is_object) {
            root.insert("krayumi".into(), json!({}));
        }
        let own = own_linearize(myb);
        let k = root["krayumi"].as_object_mut().expect("an object");
        if d > 0.0 {
            k.insert("ownLinearize".into(), json!(own));
        } else {
            k.remove("ownLinearize");
        }
    }
    for (k, hi) in [
        ("wetDilution", 1.0),
        ("pressureColour", 1.0),
        ("tiltColour", 1.0),
        ("strokeHueJitter", 0.5),
        ("strokeShadeJitter", 0.5),
    ] {
        if let Some(v) = num(k) {
            if !root.get("krayumi").is_some_and(Value::is_object) {
                root.insert("krayumi".into(), json!({}));
            }
            let own = root["krayumi"].as_object_mut().expect("an object");
            let v = clamp(v, 0.0, hi);
            if v > 0.0 {
                own.insert(k.into(), json!(v));
            } else {
                own.remove(k);
            }
        }
    }
    serde_json::to_string(&doc).unwrap_or_else(|_| myb.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() {
        let d = crate::paths::test_root().join(format!("mine-{:?}", std::thread::current().id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d));
    }

    #[test]
    fn tweaks_change_what_they_say_and_nothing_else() {
        let src = super::super::bundled("deevad-liner").unwrap().myb;
        assert_eq!(apply_tweaks(src, &Map::new()), src);
        let t = json!({"size": 10.0, "hardness": 1.0, "pressureSize": 0.5, "opacity": 0.8, "pressureOpacity": 0.25})
            .as_object()
            .unwrap()
            .clone();
        let out = apply_tweaks(src, &t);
        let b = hokusai::myb::from_str(&out).expect("still a brush");
        use hokusai::BrushSetting as S;
        assert!((b.get(S::Radius).base_value - 10f32.ln()).abs() < 1e-5);
        assert_eq!(b.get(S::Hardness).base_value, 1.0);
        assert!((b.get(S::Opaque).base_value - 0.6).abs() < 1e-6);
        assert_eq!(b.get(S::OpaqueMultiply).base_value, 0.0);
        // read back as the editor's settings: as given
        let back = tweaks_of(&out);
        assert!((back["size"].as_f64().unwrap() - 10.0).abs() < 1e-4);
        // (the current app reads its own curve back: [0, −1.2p] → [1, 0.4p] spans 1.6p)
        assert!(
            (back["pressureSize"].as_f64().unwrap() - 0.5).abs() < 1e-6,
            "{back:?}"
        );
        assert!((back["opacity"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        assert!((back["pressureOpacity"].as_f64().unwrap() - 0.25).abs() < 1e-6);
        // untouched settings as they were
        let a: Value = serde_json::from_str(src).unwrap();
        let o: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(a["settings"]["smudge"], o["settings"]["smudge"]);
    }

    /// S18-T25: a loaded brush paints strongly at first and runs dry along a long stroke;
    /// dilution thins it; both keep in the file and read back.
    #[test]
    fn a_loaded_brush_runs_dry_and_dilution_thins_it() {
        let src = super::super::bundled("deevad-liner").unwrap().myb;
        let draw = |t: Value| {
            let myb = apply_tweaks(src, t.as_object().unwrap());
            let b = hokusai::myb::from_str(&myb).unwrap();
            let b = super::super::setup(&b, 2.0, 1.0, [0, 0, 0], false);
            let mut p = brush::Painter::new(900, 60);
            let id = p.layers()[0].id;
            p.begin_stroke();
            for i in 0..=400 {
                p.stroke_to(&b, 20.0 + i as f32 * 2.0, 30.0, 0.8, 0.0, 0.0, 0.01);
            }
            p.end_stroke(&b);
            let v = p.layer_rgba(id);
            let a = |x: usize| {
                (0..60)
                    .map(|y| v[(y * 900 + x) * 4 + 3] as u32)
                    .max()
                    .unwrap()
            };
            (a(60), a(780), myb)
        };
        let (start, end, myb) = draw(json!({"wetCharge": 0.9}));
        assert!(start > 150 && end < start / 3, "runs dry: {start} → {end}");
        assert!((tweaks_of(&myb)["wetCharge"].as_f64().unwrap() - 0.9).abs() < 0.02);
        let (plain, _, _) = draw(json!({}));
        let (thin, thin_end, myb) = draw(json!({"wetDilution": 0.8}));
        assert!(thin + 40 < plain, "thinner: {plain} → {thin}");
        assert!(thin_end.abs_diff(thin) < 20, "no load: it doesn't run dry");
        assert!((tweaks_of(&myb)["wetDilution"].as_f64().unwrap() - 0.8).abs() < 1e-6);
    }

    /// S18-T19/T22: the creator's speed → opacity and colour dynamics keep in the brush
    /// file (the colour dynamics under "krayumi"), and 0 takes them out again.
    #[test]
    fn speed_opacity_and_colour_dynamics_keep() {
        let src = super::super::bundled("deevad-liner").unwrap().myb;
        let t = json!({"speedOpacity": 0.5, "pressureColour": 0.8, "tiltColour": 0.3,
            "strokeHueJitter": 0.1, "strokeShadeJitter": 0.2})
        .as_object()
        .unwrap()
        .clone();
        let out = apply_tweaks(src, &t);
        let back = tweaks_of(&out);
        for (k, v) in [
            ("speedOpacity", 0.5),
            ("pressureColour", 0.8),
            ("tiltColour", 0.3),
            ("strokeHueJitter", 0.1),
            ("strokeShadeJitter", 0.2),
        ] {
            assert!(
                (back[k].as_f64().unwrap() - v).abs() < 1e-3,
                "{k}: {back:?}"
            );
        }
        let off = json!({"pressureColour": 0.0}).as_object().unwrap().clone();
        let back = tweaks_of(&apply_tweaks(&out, &off));
        assert_eq!(back["pressureColour"].as_f64(), Some(0.0));
        assert!(
            back["tiltColour"].as_f64().unwrap() > 0.2,
            "the others kept"
        );
    }

    #[test]
    fn my_brushes_are_kept_and_read_back() {
        fresh();
        // (read from this test's own folder)
        let kept = save(Custom {
            id: String::new(),
            name: "  Soft liner  ".into(),
            base: "deevad-liner".into(),
            tweaks: json!({"hardness": 0.2}).as_object().unwrap().clone(),
            source: None,
        });
        assert!(kept.id.starts_with("my-"));
        assert_eq!(kept.name, "Soft liner");
        assert_eq!(get(&kept.id).unwrap(), kept);
        let text = std::fs::read_to_string(dir().join("my-brushes.json")).unwrap();
        let back: Vec<Custom> = serde_json::from_str(&text).unwrap();
        assert!(back.contains(&kept));
        assert!(rename(&kept.id, "Softer"));
        assert_eq!(super::super::name(&kept.id), "Softer");
        let copy = duplicate(&kept.id).unwrap();
        assert_eq!(copy.name, "Softer copy");
        assert_ne!(copy.id, kept.id);
        let src = super::super::source(&copy.id).unwrap();
        assert!(src.contains("\"hardness\":{\"base_value\":0.2"), "{src}");
        let pic = save_picture("Speck", "tip", 2, 2, vec![0, 255, 255, 0]).unwrap();
        assert_eq!(picture(&pic).unwrap().px, vec![0, 255, 255, 0]);
        assert_eq!(
            read_grey(&dir().join("brush-textures").join(format!("{pic}.png"))).unwrap(),
            vec![0, 255, 255, 0]
        );
        assert!(delete(&kept.id));
        assert!(get(&kept.id).is_none());
        assert!(!delete(&kept.id));
    }
}
