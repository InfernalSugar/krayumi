//! One uploaded brush file → a Krayumi brush pack (S21-T04, ADR-0018).
//!
//! Nothing the uploader sent is kept: every brush is read by the app's own importer
//! (`krayumi-brush-import`) and written out fresh by us:
//!
//! - `pack.json`: the pack's brushes, by name, with only the settings Krayumi uses;
//! - `brush-NN.myb`: a brush's MyPaint settings (only `version` and `settings`);
//! - `brush-NN-tip.png`, `brush-NN-grain.png`, `brush-NN-pK.png`: grey pictures, at most
//!   1024 px a side, freshly encoded (no metadata, nothing appended).
//!
//! The server runs this in its own locked-down process ([`sandbox`], `main.rs`).

pub mod sandbox;
pub mod scan;

include!(concat!(env!("OUT_DIR"), "/library.rs"));

use base64::Engine;
use krayumi_brush_import::import::{self, Grey, Imported};
use serde_json::{Map, Value, json};

/// Largest picture side in a pack.
pub const MAX_PICTURE: u32 = 1024;
/// Largest picture side read from a Krayumi brush set.
const MAX_SET_PICTURE: u64 = 4096;
/// A .myb's settings, at most.
pub const MAX_MYB: usize = 64_000;
const MAX_NAME: usize = 60;

/// A file of the pack.
#[derive(Debug, Clone, PartialEq)]
pub struct PackFile {
    pub path: String,
    /// "json", "myb" or "png" (the website's `FILE_KINDS`)
    pub kind: &'static str,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub names: Vec<String>,
    pub files: Vec<PackFile>,
    /// for the safety checks only, never published ([`scan`])
    pub scan: scan::Scan,
}

impl Pack {
    /// The answer the website reads (stdout).
    pub fn to_json(&self) -> Value {
        let b64 = base64::engine::general_purpose::STANDARD;
        json!({
            "ok": true,
            "brushes": self.names.len(),
            "names": self.names,
            "files": self.files.iter().map(|f| json!({
                "path": f.path, "kind": f.kind, "data": b64.encode(&f.bytes)
            })).collect::<Vec<_>>(),
            "scan": {
                "inner": self.scan.inner.iter().map(|i| json!({
                    "name": i.name, "size": i.size, "md5": i.md5, "sha1": i.sha1, "sha256": i.sha256
                })).collect::<Vec<_>>(),
                "pictures": self.scan.pictures.iter().map(|p| b64.encode(p)).collect::<Vec<_>>(),
            },
        })
    }
}

/// The side of a brush's stroke picture, in pixels: the app's brush picker's.
pub const PREVIEW_SIDE: u32 = krayumi_brush_look::preview::SIDE;

/// Each brush's stroke picture (#757), as the app's brush picker draws it once the pack is
/// installed: a PNG (ink on white, [`PREVIEW_SIDE`] square), or None where it can't be drawn
/// (e.g. a brush made from a library brush the website doesn't have).
pub fn previews(pack: &Pack) -> Vec<Option<Vec<u8>>> {
    let file = |path: &str| pack.files.iter().find(|f| f.path == path);
    let Some(manifest) = file("pack.json").and_then(|f| serde_json::from_slice(&f.bytes).ok())
    else {
        return Vec::new();
    };
    let text = |p: &str| file(p).and_then(|f| String::from_utf8(f.bytes.clone()).ok());
    let library = |id: &str| {
        LIBRARY
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, m)| m.to_string())
    };
    krayumi_brush_look::pack::brushes(&manifest, &text, &library)
        .into_iter()
        .map(|b| {
            let b = b?;
            let mut picture = |p: &str| file(p).and_then(|f| grey_of_png(&f.bytes));
            let px = krayumi_brush_look::preview::draw(
                &b.myb,
                &b.texture,
                PREVIEW_SIDE,
                PREVIEW_SIDE,
                &mut picture,
            );
            rgb_png(&px, PREVIEW_SIDE, PREVIEW_SIDE)
        })
        .collect()
}

/// A pack's grey picture (made by [`grey_png`]).
fn grey_of_png(bytes: &[u8]) -> Option<krayumi_brush_look::Grey> {
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let info = r.info();
    if info.color_type != png::ColorType::Grayscale || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > MAX_PICTURE || h > MAX_PICTURE {
        return None;
    }
    let mut px = vec![0; r.output_buffer_size()?];
    r.next_frame(&mut px).ok()?;
    px.truncate((w * h) as usize);
    Some(krayumi_brush_look::Grey { w, h, px })
}

/// Straight RGBA on white → an RGB PNG.
fn rgb_png(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u32;
            let on_white = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            [on_white(p[0]), on_white(p[1]), on_white(p[2])]
        })
        .collect();
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::High);
        e.write_header().ok()?.write_image_data(&rgb).ok()?;
    }
    Some(out)
}

/// Converts `bytes` (a file named `name`) into a pack of at most `max` brushes.
pub fn convert(name: &str, bytes: &[u8], max: usize) -> Result<Pack, String> {
    let ext = name
        .rsplit('.')
        .next()
        .filter(|_| name.contains('.'))
        .unwrap_or("")
        .to_lowercase();
    let scan = scan::scan(name, bytes)?;
    let mut pack = Builder::default();
    if ext == "krayumibrushes" {
        convert_set(bytes, max, &mut pack)?;
    } else {
        for b in import::read_file(name, bytes, max)? {
            pack.add_imported(b)?;
        }
    }
    let mut pack = pack.finish()?;
    pack.scan = scan;
    Ok(pack)
}

#[derive(Default)]
struct Builder {
    names: Vec<String>,
    entries: Vec<Value>,
    files: Vec<PackFile>,
}

impl Builder {
    fn next(&self) -> String {
        format!("brush-{:02}", self.entries.len() + 1)
    }

    fn png(&mut self, path: String, g: Grey) -> Result<String, String> {
        let g = import::shrink(g, MAX_PICTURE);
        self.files.push(PackFile {
            path: path.clone(),
            kind: "png",
            bytes: grey_png(&g)?,
        });
        Ok(path)
    }

    fn myb(&mut self, path: String, text: &str) -> Result<String, String> {
        let bytes = clean_myb(text)?;
        self.files.push(PackFile {
            path: path.clone(),
            kind: "myb",
            bytes,
        });
        Ok(path)
    }

    fn add_imported(&mut self, b: Imported) -> Result<(), String> {
        let id = self.next();
        let name = clean_name(&b.name);
        let mut e = Map::new();
        e.insert("name".into(), json!(name));
        e.insert("from".into(), json!("import"));
        if let Some(m) = &b.myb {
            e.insert("myb".into(), json!(self.myb(format!("{id}.myb"), m)?));
        }
        if let Some(g) = b.tip {
            e.insert("tip".into(), json!(self.png(format!("{id}-tip.png"), g)?));
        }
        if let Some(g) = b.grain {
            e.insert(
                "grain".into(),
                json!(self.png(format!("{id}-grain.png"), g)?),
            );
        }
        if let Some(s) = &b.settings {
            e.insert(
                "settings".into(),
                json!({
                    "tweaks": clean_value(&Value::Object(s.tweaks.clone()), 0),
                    "grainScale": s.grain_scale.filter(|v| v.is_finite()),
                    "grainStrength": s.grain_strength.filter(|v| v.is_finite()),
                    "grainMotion": serde_json::to_value(s.grain_motion).map(|v| clean_value(&v, 0)).unwrap_or(Value::Null),
                    "taper": if s.taper.is_finite() { s.taper } else { 0.0 },
                    "glaze": s.glaze,
                }),
            );
        }
        self.names.push(name);
        self.entries.push(Value::Object(e));
        Ok(())
    }

    fn finish(mut self) -> Result<Pack, String> {
        if self.entries.is_empty() {
            return Err("no brushes inside".into());
        }
        let manifest = json!({ "krayumiPack": 1, "brushes": self.entries });
        self.files.insert(
            0,
            PackFile {
                path: "pack.json".into(),
                kind: "json",
                bytes: serde_json::to_vec(&manifest).map_err(|e| e.to_string())?,
            },
        );
        Ok(Pack {
            names: self.names,
            files: self.files,
            scan: scan::Scan::default(),
        })
    }
}

/// Texture settings a Krayumi brush may carry (the app's `Texture`); anything else is dropped.
const TEXTURE_KEYS: [&str; 14] = [
    "grain",
    "grainScale",
    "grainStrength",
    "tip",
    "dual",
    "dualSize",
    "dualScatter",
    "dualCount",
    "strands",
    "wash",
    "stamp",
    "heading",
    "grainMotion",
    "dualBrush",
];
const PICTURE_KEYS: [&str; 3] = ["grain", "tip", "dual"];

/// A Krayumi brush set (`.krayumibrushes`): its own brushes, each rebuilt from the fields
/// Krayumi uses. Library brushes it names are everyone's already, so they're left out.
fn convert_set(bytes: &[u8], max: usize, pack: &mut Builder) -> Result<(), String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| "not a brush set file".to_string())?;
    if v["krayumiBrushSet"].as_i64() != Some(1) {
        return Err("not a brush set file".into());
    }
    let b64 = base64::engine::general_purpose::STANDARD;
    for b in v["brushes"].as_array().into_iter().flatten() {
        if pack.entries.len() >= max {
            break;
        }
        let Some(mine) = b["mine"].as_object() else {
            continue; // a library brush
        };
        let id = pack.next();
        let name = clean_name(mine.get("name").and_then(Value::as_str).unwrap_or("Brush"));
        let base: String = mine
            .get("base")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(80)
            .collect();
        let mut e = Map::new();
        e.insert("name".into(), json!(name));
        e.insert("from".into(), json!("krayumi"));
        e.insert("base".into(), json!(base));
        if let Some(t) = mine.get("tweaks").filter(|t| t.is_object()) {
            e.insert("tweaks".into(), clean_value(t, 0));
        }
        if let Some(src) = mine.get("source").and_then(Value::as_str) {
            import::parse_myb(src, &name)?;
            e.insert("myb".into(), json!(pack.myb(format!("{id}.myb"), src)?));
        }
        // its pictures, re-made; the texture names them by their new files
        let mut renamed: Map<String, Value> = Map::new();
        // (only pictures its texture uses)
        let wanted: Vec<&str> = PICTURE_KEYS
            .iter()
            .filter_map(|k| b["texture"][*k].as_str())
            .collect();
        for (k, p) in b["pictures"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["id"].as_str().is_some_and(|id| wanted.contains(&id)))
            .enumerate()
        {
            let (Some(pid), Some(w), Some(h), Some(px)) = (
                p["id"].as_str(),
                p["w"].as_u64(),
                p["h"].as_u64(),
                p["px"].as_str(),
            ) else {
                continue;
            };
            if w == 0 || h == 0 || w > MAX_SET_PICTURE || h > MAX_SET_PICTURE {
                return Err("a picture in the set is too big or empty".into());
            }
            let px = b64
                .decode(px)
                .map_err(|_| "a picture in the set is damaged".to_string())?;
            if px.len() as u64 != w * h {
                return Err("a picture in the set is damaged".into());
            }
            let g = Grey {
                w: w as u32,
                h: h as u32,
                px,
            };
            let path = pack.png(format!("{id}-p{}.png", k + 1), g)?;
            renamed.insert(pid.to_string(), json!(path));
        }
        if let Some(t) = b["texture"].as_object() {
            let mut out = Map::new();
            for k in TEXTURE_KEYS {
                let Some(v) = t.get(k) else { continue };
                if PICTURE_KEYS.contains(&k) {
                    if let Some(path) = v.as_str().and_then(|id| renamed.get(id)) {
                        out.insert(k.into(), path.clone());
                    }
                } else {
                    out.insert(k.into(), clean_value(v, 0));
                }
            }
            e.insert("texture".into(), Value::Object(out));
        }
        if let Some(t) = b["taper"].as_f64().filter(|t| t.is_finite()) {
            e.insert("taper".into(), json!(t.clamp(0.0, 10_000.0)));
        }
        e.insert("glaze".into(), json!(b["glaze"].as_bool().unwrap_or(false)));
        pack.names.push(name);
        pack.entries.push(Value::Object(e));
    }
    if pack.entries.is_empty() {
        return Err(
            "this set only names Krayumi's own brushes: there's nothing new in it to share".into(),
        );
    }
    Ok(())
}

/// A name shown on the website: plain characters, at most 60.
pub fn clean_name(s: &str) -> String {
    let n: String = s
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NAME)
        .collect();
    if n.is_empty() { "Brush".into() } else { n }
}

/// JSON kept to plain settings: finite numbers, booleans, short strings, small objects and
/// lists, three levels at most.
pub fn clean_value(v: &Value, depth: usize) -> Value {
    clean_to(v, depth, 3)
}

/// [`clean_value`] with its own depth limit (a .myb's input curves sit five levels down).
fn clean_to(v: &Value, depth: usize, most: usize) -> Value {
    match v {
        Value::Null | Value::Bool(_) => v.clone(),
        Value::Number(n) => n
            .as_f64()
            .filter(|f| f.is_finite())
            .map_or(Value::Null, |_| v.clone()),
        Value::String(s) => {
            Value::String(s.chars().filter(|c| !c.is_control()).take(200).collect())
        }
        Value::Array(a) if depth < most => Value::Array(
            a.iter()
                .take(64)
                .map(|x| clean_to(x, depth + 1, most))
                .collect(),
        ),
        Value::Object(o) if depth < most => Value::Object(
            o.iter()
                .filter(|(k, _)| k.len() <= 64 && !k.chars().any(char::is_control))
                .take(200)
                .map(|(k, x)| (k.clone(), clean_to(x, depth + 1, most)))
                .collect(),
        ),
        _ => Value::Null,
    }
}

/// A .myb with only what the engine reads (`version`, `settings`), checked by the engine.
fn clean_myb(text: &str) -> Result<Vec<u8>, String> {
    let doc: Value = serde_json::from_str(text).map_err(|_| "a damaged .myb".to_string())?;
    let settings = doc
        .get("settings")
        .filter(|s| s.is_object())
        .ok_or("a .myb without settings")?;
    let out = json!({
        "version": doc.get("version").and_then(Value::as_i64).unwrap_or(3),
        "settings": clean_to(settings, 0, 6),
    });
    let text = serde_json::to_string(&out).map_err(|e| e.to_string())?;
    if text.len() > MAX_MYB {
        return Err(format!("a brush's settings are over {} KB", MAX_MYB / 1000));
    }
    // (the engine must still read it)
    import::parse_myb(&text, "brush")?;
    Ok(text.into_bytes())
}

/// A grey picture as an 8-bit greyscale PNG, nothing else in it.
pub fn grey_png(g: &Grey) -> Result<Vec<u8>, String> {
    if g.w == 0 || g.h == 0 || g.px.len() != (g.w * g.h) as usize {
        return Err("an empty or damaged picture".into());
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, g.w, g.h);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&g.px).map_err(|e| e.to_string())?;
    }
    Ok(out)
}
