//! Brush sets of your own (S18-T20): a set is a name and its brushes in order, kept in
//! Settings. A set goes to another machine as a `.krayumibrushes` file: JSON, a library
//! brush by its id (every Krayumi has it), one of My brushes whole (its settings, its
//! texture, its pictures, its taper and glaze).

use std::collections::HashMap;

use serde_json::{Value, json};

use super::import::Extras;
use super::mine::{self, Custom};
use super::{Texture, exists, is_custom};

/// A set's file's extension.
pub const EXTENSION: &str = "krayumibrushes";

/// One of your sets.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BrushSet {
    pub name: String,
    pub brushes: Vec<String>,
}

/// A set, with a name no other set has ("Set 2" after "Set 1"…).
pub fn new_set(sets: &[BrushSet], name: &str) -> BrushSet {
    let taken = |n: &str| sets.iter().any(|s| s.name == n);
    let mut n = name.to_string();
    let mut k = 2;
    while taken(&n) {
        n = format!("{name} {k}");
        k += 1;
    }
    BrushSet {
        name: n,
        brushes: Vec::new(),
    }
}

/// `set` as a file's bytes (`settings` for its brushes' tapers and glazes).
pub fn export(set: &BrushSet, settings: &crate::settings::Settings) -> Vec<u8> {
    let mut brushes = Vec::new();
    for id in set.brushes.iter().filter(|id| exists(id)) {
        if !is_custom(id) {
            brushes.push(json!({"library": id}));
            continue;
        }
        let Some(c) = mine::get(id) else { continue };
        let tex = mine::texture_of(id);
        let pics: Vec<Value> = tex
            .iter()
            .flat_map(|t| [t.tip.clone(), t.grain.clone(), t.dual.clone()])
            .flatten()
            .filter_map(|pid| {
                let p = mine::picture(&pid)?;
                Some(
                    json!({"id": p.id, "name": p.name, "kind": p.kind, "w": p.w, "h": p.h,
                    "px": base64(&p.px)}),
                )
            })
            .collect();
        brushes.push(json!({
            "mine": c,
            "texture": tex,
            "pictures": pics,
            "taper": settings.brush_tapers.get(id).copied().unwrap_or(0.0),
            "glaze": settings.brush_glazes.contains(id),
        }));
    }
    serde_json::to_vec_pretty(&json!({
        "krayumiBrushSet": 1,
        "name": set.name,
        "brushes": brushes,
    }))
    .unwrap_or_default()
}

/// A set file read: its name, the brushes it added to My brushes (with their tapers and
/// glazes), and every brush of the set in order (library ones by id).
pub type Read = (String, Vec<(Custom, Extras)>, Vec<String>);

pub fn import(bytes: &[u8]) -> Result<Read, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| "not a brush set file".to_string())?;
    if v["krayumiBrushSet"].as_i64() != Some(1) {
        return Err("not a brush set file".into());
    }
    let name: String = v["name"]
        .as_str()
        .unwrap_or("Brush set")
        .trim()
        .chars()
        .take(40)
        .collect();
    let mut added = Vec::new();
    let mut ids = Vec::new();
    // (its brushes' new ids, for a dual brush that names another of them)
    let mut renamed: HashMap<String, String> = HashMap::new();
    for b in v["brushes"].as_array().into_iter().flatten().take(200) {
        if let Some(id) = b["library"].as_str() {
            if exists(id) && !is_custom(id) {
                ids.push(id.to_string());
            }
            continue;
        }
        let Ok(mut c) = serde_json::from_value::<Custom>(b["mine"].clone()) else {
            continue;
        };
        let old = std::mem::take(&mut c.id);
        // its pictures kept here, under new ids
        let mut pics: HashMap<String, String> = HashMap::new();
        for p in b["pictures"].as_array().into_iter().flatten() {
            let (Some(pid), Some(w), Some(h), Some(px)) = (
                p["id"].as_str(),
                p["w"].as_u64(),
                p["h"].as_u64(),
                p["px"].as_str().and_then(unbase64),
            ) else {
                continue;
            };
            let kind = p["kind"].as_str().unwrap_or("tip");
            let n = p["name"].as_str().unwrap_or(&c.name);
            if let Some(new) = mine::save_picture(n, kind, w as u32, h as u32, px) {
                pics.insert(pid.to_string(), new);
            }
        }
        let kept = mine::save(c);
        if let Ok(mut t) = serde_json::from_value::<Texture>(b["texture"].clone()) {
            let swap = |p: &mut Option<String>| {
                if let Some(id) = p.as_ref().and_then(|id| pics.get(id)) {
                    *p = Some(id.clone());
                }
            };
            swap(&mut t.tip);
            swap(&mut t.grain);
            swap(&mut t.dual);
            mine::set_texture_of(&kept.id, Some(t));
        }
        renamed.insert(old, kept.id.clone());
        ids.push(kept.id.clone());
        added.push((
            kept,
            Extras {
                taper: b["taper"].as_f64().unwrap_or(0.0).clamp(0.0, 200.0) as f32,
                glaze: b["glaze"].as_bool().unwrap_or(false),
            },
        ));
    }
    // a dual brush whose second came in with it: the second's new id
    for (c, _) in &added {
        if let Some(mut t) = mine::texture_of(&c.id)
            && let Some(d) = t.dual_brush.as_mut()
            && let Some(new) = renamed.get(&d.id)
        {
            d.id = new.clone();
            mine::set_texture_of(&c.id, Some(t));
        }
    }
    if ids.is_empty() {
        return Err("no brushes in this set".into());
    }
    Ok((name, added, ids))
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn unbase64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for chunk in s.as_bytes().chunks(4) {
        let mut n = 0u32;
        let mut k = 0;
        for &c in chunk {
            if c == b'=' {
                break;
            }
            n = (n << 6) | val(c)? as u32;
            k += 1;
        }
        n <<= 6 * (4 - k);
        out.extend(&n.to_be_bytes()[1..k.max(1)]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_there_and_back() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0, 255, 128, 7, 9]] {
            assert_eq!(unbase64(&base64(data)).unwrap(), data);
        }
    }

    /// S18-T20: a set made, a brush of mine and a library brush put in it, exported, then
    /// imported (as on another machine): the set comes back with both, mine with its
    /// pictures, taper and glaze.
    #[test]
    fn a_set_exports_and_imports_on_another_machine() {
        let home =
            crate::paths::test_root().join(format!("sets-{:?}", std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        let pic = mine::save_picture("Leaf", "tip", 2, 2, vec![0, 255, 255, 0]).unwrap();
        let c = mine::save(Custom {
            id: String::new(),
            name: "My leaf".into(),
            base: "deevad-liner".into(),
            tweaks: serde_json::Map::new(),
            source: None,
        });
        mine::set_texture_of(
            &c.id,
            Some(Texture {
                tip: Some(pic.clone()),
                ..Texture::default()
            }),
        );
        let mut settings = crate::settings::Settings::default();
        settings.brush_tapers.insert(c.id.clone(), 40.0);
        settings.brush_glazes.insert(c.id.clone());
        let mut set = new_set(&[], "Leaves");
        set.brushes = vec![c.id.clone(), "deevad-2b-pencil".into()];
        let file = export(&set, &settings);
        // another machine: nothing of mine there
        let other =
            crate::paths::test_root().join(format!("sets2-{:?}", std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&other);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(other));
        let (name, added, ids) = import(&file).unwrap();
        assert_eq!(name, "Leaves");
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[1], "deevad-2b-pencil");
        let (k, x) = &added[0];
        assert_eq!(k.name, "My leaf");
        assert_eq!(ids[0], k.id);
        assert_eq!((x.taper, x.glaze), (40.0, true));
        let t = mine::texture_of(&k.id).unwrap();
        let p = mine::picture(t.tip.as_ref().unwrap()).unwrap();
        assert_eq!((p.w, p.h, p.px.clone()), (2, 2, vec![0, 255, 255, 0]));
        assert!(import(b"{}").is_err());
        assert_eq!(new_set(&[set], "Leaves").name, "Leaves 2");
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }
}
