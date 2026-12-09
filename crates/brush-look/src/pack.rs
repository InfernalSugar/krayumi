//! A community brush pack's brushes (its `pack.json`, made by the website's converter), each
//! as the app would paint with it once installed: its brush file with its changes applied, and
//! its texture, its pictures named by their files in the pack.
//!
//! The same rules as the app's `community::install` (and `brushes::import::keep` for imported
//! brushes); the app's tests check the two agree.

use serde_json::{Map, Value};

use super::{NEW_BRUSH_BASE, Texture, tweaks::apply_tweaks};

/// One brush of a pack, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Brush {
    pub name: String,
    /// its `.myb`, with its changes applied
    pub myb: String,
    /// pictures by their file in the pack
    pub texture: Texture,
}

fn f32_of(v: &Value) -> Option<f32> {
    v.as_f64().filter(|f| f.is_finite()).map(|f| f as f32)
}

/// A brush file of the pack, checked as the app checks it: the engine must read it.
fn myb_of(text: &str) -> Option<String> {
    let doc: Value = serde_json::from_str(text).ok()?;
    doc.get("settings").filter(|s| s.is_object())?;
    let myb = serde_json::to_string(&doc).ok()?;
    hokusai::myb::from_str(&myb).ok()?;
    Some(myb)
}

/// Each brush of `manifest` (a `pack.json`), in order: None where it can't be drawn (a file
/// it names is missing or damaged, or its base brush isn't in `library`). `file` reads a pack
/// file as text; `library` gives a library brush's `.myb` by id.
pub fn brushes(
    manifest: &Value,
    file: &dyn Fn(&str) -> Option<String>,
    library: &dyn Fn(&str) -> Option<String>,
) -> Vec<Option<Brush>> {
    if manifest["krayumiPack"].as_i64() != Some(1) {
        return Vec::new();
    }
    manifest["brushes"]
        .as_array()
        .into_iter()
        .flatten()
        .take(100)
        .map(|b| brush(b, file, library))
        .collect()
}

fn brush(
    b: &Value,
    file: &dyn Fn(&str) -> Option<String>,
    library: &dyn Fn(&str) -> Option<String>,
) -> Option<Brush> {
    let name = b["name"].as_str().unwrap_or("Brush").to_string();
    let source = match b["myb"].as_str() {
        Some(p) => Some(myb_of(&file(p)?)?),
        None => None,
    };
    let (base, tweaks, texture) = if b["from"] == "krayumi" {
        // one of someone's own Krayumi brushes
        let base = b["base"]
            .as_str()
            .filter(|b| !b.is_empty())
            .unwrap_or(NEW_BRUSH_BASE)
            .to_string();
        let tweaks = b["tweaks"].as_object().cloned().unwrap_or_default();
        let texture = b["texture"]
            .as_object()
            .and_then(|t| serde_json::from_value::<Texture>(Value::Object(t.clone())).ok())
            .unwrap_or_default();
        (base, tweaks, texture)
    } else {
        // imported from another app's file
        let s = b["settings"].as_object();
        let mut tweaks = Map::new();
        // a picture tip stamps its own edges: a hard dab keeps them crisp
        if source.is_none() {
            tweaks.insert("hardness".into(), 1.into());
        }
        if let Some(t) = s.and_then(|s| s.get("tweaks")).and_then(Value::as_object) {
            tweaks.extend(t.clone());
        }
        let tip = b["tip"].as_str().map(String::from);
        let grain = b["grain"].as_str().map(String::from);
        let d = Texture::default();
        let num = |k: &str| s.and_then(|s| s.get(k)).and_then(f32_of);
        let texture = if tip.is_some() || grain.is_some() {
            Texture {
                grain_strength: match (&grain, num("grainStrength")) {
                    (Some(_), Some(k)) => k,
                    (Some(_), None) => 0.8,
                    _ => d.grain_strength,
                },
                grain_scale: num("grainScale").unwrap_or(d.grain_scale),
                grain_motion: match (&grain, s.and_then(|s| s.get("grainMotion"))) {
                    (Some(_), Some(g)) => serde_json::from_value(g.clone()).unwrap_or_default(),
                    _ => d.grain_motion,
                },
                tip,
                grain,
                ..d
            }
        } else {
            d
        };
        (NEW_BRUSH_BASE.to_string(), tweaks, texture)
    };
    let from = match source {
        Some(s) => s,
        None => library(&base)?,
    };
    Some(Brush {
        name,
        myb: apply_tweaks(&from, &tweaks),
        texture,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MYB: &str = r#"{"version":3,"settings":{"radius_logarithmic":{"base_value":1.5,"inputs":{}},"opaque":{"base_value":0.9,"inputs":{}}}}"#;

    fn lib(id: &str) -> Option<String> {
        (id == NEW_BRUSH_BASE).then(|| MYB.to_string())
    }

    #[test]
    fn imported_and_own_brushes_as_the_app_installs_them() {
        let m = json!({"krayumiPack": 1, "brushes": [
            {"name": "Stamp", "from": "import", "tip": "brush-01-tip.png",
             "settings": {"tweaks": {}, "grainScale": 2.0}},
            {"name": "Ink", "from": "import", "myb": "brush-02.myb"},
            {"name": "Mine", "from": "krayumi", "base": "", "tweaks": {"size": 3},
             "texture": {"grain": "brush-03-p1.png", "grainStrength": 0.5}},
            {"name": "Lost", "from": "krayumi", "base": "not-in-the-library"},
            {"name": "Broken", "from": "import", "myb": "missing.myb"},
        ]});
        let files = |p: &str| (p == "brush-02.myb").then(|| MYB.to_string());
        let out = brushes(&m, &files, &lib);
        assert_eq!(out.len(), 5);
        let stamp = out[0].as_ref().unwrap();
        assert_eq!(stamp.texture.tip.as_deref(), Some("brush-01-tip.png"));
        assert_eq!(stamp.texture.grain, None);
        // (a picture tip's dabs made hard; the file's grain scale kept, as the app keeps it)
        assert_eq!(
            stamp.myb,
            apply_tweaks(MYB, json!({"hardness": 1}).as_object().unwrap())
        );
        assert_eq!(stamp.texture.grain_scale, 2.0);
        // (its own file, read as the app reads it)
        assert_eq!(
            out[1].as_ref().unwrap().myb,
            apply_tweaks(&myb_of(MYB).unwrap(), &Map::new())
        );
        let mine = out[2].as_ref().unwrap();
        assert_eq!(mine.texture.grain.as_deref(), Some("brush-03-p1.png"));
        assert_eq!(mine.texture.grain_strength, 0.5);
        assert_eq!(
            mine.myb,
            apply_tweaks(MYB, json!({"size": 3}).as_object().unwrap())
        );
        assert_eq!(out[3], None);
        assert_eq!(out[4], None);
        assert!(brushes(&json!({"krayumiPack": 2}), &files, &lib).is_empty());
    }
}
