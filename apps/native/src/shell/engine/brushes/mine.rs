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
use serde_json::{Map, Value};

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
pub use krayumi_brush_look::NEW_BRUSH_BASE;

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
                crate::applog::warn(format!("My brushes not kept ({e})"));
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

// ---- settings sync (S17-T18) ----

/// The largest picture sync carries (its PNG as base64, under the website's item limit).
const SYNC_PICTURE_MAX: usize = 1_900_000;

/// My brushes and their pictures as sync items ([`crate::settings_sync`]): `brush/<id>` (the
/// brush, its texture settings) and `picture/<id>` (its PNG, as base64; made once each).
pub fn sync_items() -> Vec<(String, Value)> {
    type Made = Mutex<HashMap<String, Option<String>>>;
    static PNGS: OnceLock<Made> = OnceLock::new();
    let Ok(s) = store().lock() else {
        return Vec::new();
    };
    let mut out: Vec<(String, Value)> = s
        .brushes
        .iter()
        .map(|b| {
            (
                format!("brush/{}", b.id),
                serde_json::json!({
                    "brush": b,
                    "texture": s.textures.get(&b.id),
                }),
            )
        })
        .collect();
    let pngs = PNGS.get_or_init(Default::default);
    for p in &s.pictures {
        let b64 = pngs.lock().ok().and_then(|mut m| {
            m.entry(p.id.clone())
                .or_insert_with(|| {
                    use base64::Engine as _;
                    let b =
                        base64::engine::general_purpose::STANDARD.encode(grey_png(p.w, p.h, &p.px));
                    (b.len() <= SYNC_PICTURE_MAX).then_some(b)
                })
                .clone()
        });
        if let Some(png) = b64 {
            out.push((
                format!("picture/{}", p.id),
                serde_json::json!({
                    "name": p.name, "kind": p.kind, "w": p.w, "h": p.h, "png": png
                }),
            ));
        }
    }
    out
}

/// Puts in brushes and pictures that came from another computer (`None`: deleted there), and
/// keeps them.
pub fn take_synced(items: &[(String, Option<Value>)]) {
    let Ok(mut s) = store().lock() else { return };
    let mut files = Vec::new();
    let (mut brushes, mut pictures) = (false, false);
    for (key, v) in items {
        if let Some(id) = key.strip_prefix("brush/") {
            if !is_mine(id) {
                continue;
            }
            brushes = true;
            let got = v
                .as_ref()
                .and_then(|v| serde_json::from_value::<Custom>(v["brush"].clone()).ok())
                .filter(|b| b.id == id && !b.base.is_empty());
            match got {
                Some(b) => {
                    match v
                        .as_ref()
                        .and_then(|v| serde_json::from_value::<Texture>(v["texture"].clone()).ok())
                    {
                        Some(t) => s.textures.insert(id.to_string(), t),
                        None => s.textures.remove(id),
                    };
                    match s.brushes.iter().position(|x| x.id == id) {
                        Some(i) => s.brushes[i] = b,
                        None => s.brushes.push(b),
                    }
                }
                None => {
                    s.brushes.retain(|x| x.id != id);
                    s.textures.remove(id);
                }
            }
        } else if let Some(id) = key.strip_prefix("picture/") {
            if !id.starts_with("img-") || id.contains(['/', '\\', '.']) {
                continue;
            }
            pictures = true;
            let got = v.as_ref().and_then(|v| {
                use base64::Engine as _;
                let png = base64::engine::general_purpose::STANDARD
                    .decode(v["png"].as_str()?)
                    .ok()?;
                let d = png::Decoder::new(std::io::Cursor::new(png.clone()));
                let mut r = d.read_info().ok()?;
                let mut buf = vec![0; r.output_buffer_size()?];
                let info = r.next_frame(&mut buf).ok()?;
                let ok = info.color_type == png::ColorType::Grayscale
                    && info.bit_depth == png::BitDepth::Eight
                    && info.width <= 4096
                    && info.height <= 4096;
                ok.then(|| {
                    (
                        Picture {
                            id: id.to_string(),
                            name: v["name"]
                                .as_str()
                                .unwrap_or("Picture")
                                .chars()
                                .take(40)
                                .collect(),
                            kind: if v["kind"] == "grain" { "grain" } else { "tip" }.into(),
                            w: info.width,
                            h: info.height,
                            px: buf[..info.buffer_size()].to_vec(),
                        },
                        png,
                    )
                })
            });
            s.pictures.retain(|p| p.id != id);
            match got {
                Some((p, png)) => {
                    files.push((dir().join("brush-textures").join(format!("{id}.png")), png));
                    s.pictures.push(Arc::new(p));
                }
                None => {
                    let _ = std::fs::remove_file(
                        dir().join("brush-textures").join(format!("{id}.png")),
                    );
                }
            }
        }
    }
    if brushes {
        files.push(brushes_file(&s));
        files.push(textures_file(&s));
    }
    if pictures {
        files.push(pictures_file(&s));
    }
    if !files.is_empty() {
        keep(files);
    }
}

pub use krayumi_brush_look::tweaks::{apply_tweaks, clean_setting, tweaks_of};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
