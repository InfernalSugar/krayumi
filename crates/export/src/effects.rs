//! Photoshop's layer effects (a descriptor, see [`super::descriptor`]) as the app's layer
//! style: the JSON both apps keep (`packages/paint/src/layer-style.ts`'s `LayerStyle`).
//! Each effect's main settings come across; what the app's styles don't have (effect
//! blend modes, contours, noise, gradient or pattern strokes…) is said in notes.

use serde_json::{Value, json};

use super::descriptor::{Desc, Reader, Val};

/// The effects Photoshop keeps, and where they go here.
const KEYS: [&str; 11] = [
    "DrSh",
    "OrGl",
    "FrFX",
    "IrSh",
    "IrGl",
    "ebbl",
    "ChFX",
    "SoFi",
    "GrFl",
    "patternFill",
    "masterFXSwitch",
];

/// A colour descriptor as `#rrggbb` (RGB, grey, HSB, CMYK or Lab; anything else black).
fn colour(d: Option<&Desc>) -> String {
    let Some(d) = d else {
        return "#000000".into();
    };
    let n = |k: &str| d.num(k).unwrap_or(0.0);
    let rgb: [f64; 3] = match d.class.as_str() {
        "RGBC" if d.get("redFloat").is_some() => [
            n("redFloat") * 255.0,
            n("greenFloat") * 255.0,
            n("blueFloat") * 255.0,
        ],
        "RGBC" => [n("Rd  "), n("Grn "), n("Bl  ")],
        "Grsc" => [255.0 * (1.0 - n("Gry ") / 100.0); 3],
        "HSBC" => {
            let (h, s, v) = (
                n("H   ").rem_euclid(360.0) / 60.0,
                n("Strt") / 100.0,
                n("Brgh") / 100.0,
            );
            let c = v * s;
            let x = c * (1.0 - (h % 2.0 - 1.0).abs());
            let (r, g, b) = match h as u32 {
                0 => (c, x, 0.0),
                1 => (x, c, 0.0),
                2 => (0.0, c, x),
                3 => (0.0, x, c),
                4 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            [r, g, b].map(|t| (t + v - c) * 255.0)
        }
        "CMYC" => {
            let k = 1.0 - n("Blck") / 100.0;
            [n("Cyn "), n("Mgnt"), n("Ylw ")].map(|v| 255.0 * (1.0 - v / 100.0) * k)
        }
        "LbCl" => {
            let to = |v: f64| (v.clamp(-128.0, 127.0) + 128.0).round() as u8;
            let [r, g, b] = super::psd_read::lab_to_srgb(
                (n("Lmnc") * 2.55).round() as u8,
                to(n("A   ")),
                to(n("B   ")),
            );
            [r as f64, g as f64, b as f64]
        }
        _ => [0.0; 3],
    };
    let [r, g, b] = rgb.map(|v| v.round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The effect `key`: on its own, or the first one switched on in its list (`…Multi`).
fn effect<'a>(root: &'a Desc, key: &str, notes: &mut Vec<String>, name: &str) -> Option<&'a Desc> {
    let multi = match key {
        "DrSh" => "dropShadowMulti",
        "IrSh" => "innerShadowMulti",
        "SoFi" => "solidFillMulti",
        "GrFl" => "gradientFillMulti",
        "FrFX" => "frameFXMulti",
        _ => "",
    };
    if let Some(list) = root.list(multi) {
        let on: Vec<&Desc> = list
            .iter()
            .filter_map(|v| match v {
                Val::Desc(d) if d.flag("enab") != Some(false) => Some(d),
                _ => None,
            })
            .collect();
        if on.len() > 1 {
            notes.push(format!("Only the first {name} of several came in."));
        }
        if let Some(d) = on.first() {
            return Some(d);
        }
    }
    root.desc(key)
}

fn on(d: Option<&Desc>) -> bool {
    d.is_some_and(|d| d.flag("enab") != Some(false))
}

/// Photoshop's angles go from −180 to 180; the app's from 0 to 360.
fn angle(v: f64) -> f64 {
    let a = v.rem_euclid(360.0);
    if a.is_finite() { a.round() } else { 120.0 }
}

/// 0–100 % → 0–1
fn opacity(d: &Desc, dflt: f64) -> f64 {
    d.num("Opct").map_or(dflt, |v| (v / 100.0).clamp(0.0, 1.0))
}

/// A layer's effects (`lfx2` / `lmfx`: a version, then a descriptor's version and the
/// descriptor) as a style, with notes for what didn't come across. None: no effect on.
pub fn from_lfx2(bytes: &[u8], global_angle: f64) -> Result<(Option<Value>, Vec<String>), String> {
    let mut r = Reader::new(bytes);
    r.u32()?; // object effects version
    r.u32()?; // descriptor version (16)
    let d = r.descriptor()?;
    Ok(from_descriptor(&d, global_angle))
}

/// The style in a descriptor holding effects (`lfx2`'s, or an .asl style's), found
/// wherever it sits inside `d`.
pub fn from_descriptor(d: &Desc, global_angle: f64) -> (Option<Value>, Vec<String>) {
    let mut all = Vec::new();
    super::descriptor::walk(d, &mut all);
    let Some(root) = all.into_iter().find(|d| {
        d.items
            .iter()
            .any(|(k, _)| KEYS.contains(&k.as_str()) || k.ends_with("Multi"))
    }) else {
        return (None, Vec::new());
    };
    let mut notes = Vec::new();
    if root.flag("masterFXSwitch") == Some(false) {
        return (None, notes);
    }
    // effects drawn at a scale (Photoshop's "Scale Effects")
    let scale = root
        .num("Scl ")
        .map_or(1.0, |v| (v / 100.0).clamp(0.01, 10.0));
    let px = |d: &Desc, k: &str, dflt: f64, lo: f64, hi: f64| {
        (d.num(k).map_or(dflt, |v| v * scale)).clamp(lo, hi)
    };
    let light = |d: &Desc, dflt: f64| {
        if d.flag("uglg") == Some(true) {
            angle(global_angle)
        } else {
            d.num("lagl").map_or(dflt, angle)
        }
    };
    let mut any = false;

    let mut style = json!({
        "stroke": { "on": false, "size": 4, "colour": "#000000", "position": "outside", "opacity": 1 },
        "shadow": { "on": false, "colour": "#000000", "opacity": 0.5, "angle": 120, "distance": 10, "blur": 8 },
        "glow": { "on": false, "colour": "#ffed87", "size": 12, "opacity": 0.75 }
    });

    if let Some(d) = effect(root, "DrSh", &mut notes, "drop shadow").filter(|d| on(Some(d))) {
        any = true;
        style["shadow"] = json!({
            "on": true,
            "colour": colour(d.desc("Clr ")),
            "opacity": opacity(d, 0.75),
            "angle": light(d, 120.0),
            "distance": px(d, "Dstn", 5.0, 0.0, 200.0),
            "blur": px(d, "blur", 5.0, 0.0, 100.0),
        });
    }
    if let Some(d) = effect(root, "OrGl", &mut notes, "outer glow").filter(|d| on(Some(d))) {
        any = true;
        if d.get("Grad").is_some() {
            notes.push("A gradient glow became one colour.".into());
        }
        style["glow"] = json!({
            "on": true,
            "colour": colour(d.desc("Clr ")),
            "size": px(d, "blur", 5.0, 1.0, 100.0),
            "opacity": opacity(d, 0.75),
        });
    }
    if let Some(d) = effect(root, "FrFX", &mut notes, "stroke").filter(|d| on(Some(d))) {
        any = true;
        if d.word("PntT").is_some_and(|t| t != "SClr") {
            notes.push("A gradient or pattern stroke became one colour.".into());
        }
        let position = match d.word("Styl") {
            Some("InsF") => "inside",
            Some("CtrF") => "centre",
            _ => "outside",
        };
        style["stroke"] = json!({
            "on": true,
            "size": px(d, "Sz  ", 3.0, 1.0, 100.0),
            "colour": colour(d.desc("Clr ")),
            "position": position,
            "opacity": opacity(d, 1.0),
        });
    }

    // the effects inside the paint: all of them kept once one is on (as the app does)
    let mut inner = serde_json::Map::new();
    inner.insert("innerShadow".into(), json!({ "on": false, "colour": "#000000", "opacity": 0.5, "angle": 120, "distance": 5, "blur": 5 }));
    inner.insert(
        "innerGlow".into(),
        json!({ "on": false, "colour": "#ffed87", "size": 10, "opacity": 0.75 }),
    );
    inner.insert(
        "bevel".into(),
        json!({ "on": false, "size": 6, "angle": 120, "opacity": 0.75, "depth": 1 }),
    );
    inner.insert("satin".into(), json!({ "on": false, "colour": "#000000", "opacity": 0.5, "angle": 19, "distance": 11, "size": 14 }));
    inner.insert(
        "colourOverlay".into(),
        json!({ "on": false, "colour": "#ff0000", "opacity": 1 }),
    );
    inner.insert(
        "gradientOverlay".into(),
        json!({ "on": false, "from": "#000000", "to": "#ffffff", "angle": 90, "opacity": 1 }),
    );
    inner.insert(
        "patternOverlay".into(),
        json!({ "on": false, "kind": "dots", "scale": 12, "colour": "#000000", "opacity": 0.5 }),
    );
    let mut any_inner = false;

    if let Some(d) = effect(root, "IrSh", &mut notes, "inner shadow").filter(|d| on(Some(d))) {
        any_inner = true;
        inner.insert(
            "innerShadow".into(),
            json!({
                "on": true,
                "colour": colour(d.desc("Clr ")),
                "opacity": opacity(d, 0.75),
                "angle": light(d, 120.0),
                "distance": px(d, "Dstn", 5.0, 0.0, 200.0),
                "blur": px(d, "blur", 5.0, 0.0, 100.0),
            }),
        );
    }
    if let Some(d) = effect(root, "IrGl", &mut notes, "inner glow").filter(|d| on(Some(d))) {
        any_inner = true;
        if d.get("Grad").is_some() {
            notes.push("A gradient glow became one colour.".into());
        }
        inner.insert(
            "innerGlow".into(),
            json!({
                "on": true,
                "colour": colour(d.desc("Clr ")),
                "size": px(d, "blur", 5.0, 1.0, 100.0),
                "opacity": opacity(d, 0.75),
            }),
        );
    }
    if let Some(d) = effect(root, "ebbl", &mut notes, "bevel").filter(|d| on(Some(d))) {
        any_inner = true;
        if d.word("bvlS").is_some_and(|s| s != "InrB") {
            notes.push("Bevels other than Inner Bevel came in as an inner bevel.".into());
        }
        let hi = d.num("hglO").unwrap_or(75.0);
        let lo = d.num("sdwO").unwrap_or(75.0);
        inner.insert(
            "bevel".into(),
            json!({
                "on": true,
                "size": px(d, "blur", 5.0, 1.0, 50.0),
                "angle": light(d, 120.0),
                "opacity": (hi.max(lo) / 100.0).clamp(0.0, 1.0),
                "depth": (d.num("srgR").unwrap_or(100.0) / 100.0).clamp(0.1, 5.0),
            }),
        );
    }
    if let Some(d) = effect(root, "ChFX", &mut notes, "satin").filter(|d| on(Some(d))) {
        any_inner = true;
        inner.insert(
            "satin".into(),
            json!({
                "on": true,
                "colour": colour(d.desc("Clr ")),
                "opacity": opacity(d, 0.5),
                "angle": d.num("lagl").map_or(19.0, angle),
                "distance": px(d, "Dstn", 11.0, 0.0, 100.0),
                "size": px(d, "blur", 14.0, 0.0, 100.0),
            }),
        );
    }
    if let Some(d) = effect(root, "SoFi", &mut notes, "colour overlay").filter(|d| on(Some(d))) {
        any_inner = true;
        inner.insert(
            "colourOverlay".into(),
            json!({
                "on": true,
                "colour": colour(d.desc("Clr ")),
                "opacity": opacity(d, 1.0),
            }),
        );
    }
    if let Some(d) = effect(root, "GrFl", &mut notes, "gradient overlay").filter(|d| on(Some(d))) {
        any_inner = true;
        let stops: Vec<&Desc> = d
            .desc("Grad")
            .and_then(|g| g.list("Clrs"))
            .unwrap_or(&[])
            .iter()
            .filter_map(|v| match v {
                Val::Desc(s) => Some(s),
                _ => None,
            })
            .collect();
        if stops.len() > 2 {
            notes.push("A gradient with more than two colours kept its first and last.".into());
        }
        if d.word("Type").is_some_and(|t| t != "Lnr ") {
            notes.push("A gradient overlay that isn't straight (linear) came in straight.".into());
        }
        let mut from = stops
            .first()
            .map_or("#000000".into(), |s| colour(s.desc("Clr ")));
        let mut to = stops
            .last()
            .map_or("#ffffff".into(), |s| colour(s.desc("Clr ")));
        if d.flag("Rvrs") == Some(true) {
            std::mem::swap(&mut from, &mut to);
        }
        inner.insert(
            "gradientOverlay".into(),
            json!({
                "on": true,
                "from": from,
                "to": to,
                "angle": d.num("Angl").map_or(90.0, angle),
                "opacity": opacity(d, 1.0),
            }),
        );
    }
    if let Some(d) =
        effect(root, "patternFill", &mut notes, "pattern overlay").filter(|d| on(Some(d)))
    {
        any_inner = true;
        notes.push(
            "A pattern overlay uses the app's dots (Photoshop's patterns aren't kept).".into(),
        );
        inner.insert(
            "patternOverlay".into(),
            json!({
                "on": true,
                "kind": "dots",
                "scale": (d.num("Scl ").unwrap_or(100.0) / 100.0 * 12.0).clamp(2.0, 200.0),
                "colour": "#000000",
                "opacity": opacity(d, 1.0),
            }),
        );
    }
    if any_inner {
        for (k, v) in inner {
            style[k] = v;
        }
    }
    if !(any || any_inner) {
        return (None, notes);
    }
    (Some(style), notes)
}

/// The styles in an .asl file (as Krita keeps a document's in `layerstyles.asl`): each
/// style's id (Krita's `layerstyle` attribute, with braces) and its descriptor.
pub fn asl_styles(bytes: &[u8]) -> Result<Vec<(String, Desc)>, String> {
    let mut r = Reader::new(bytes);
    r.u16()?; // version (2)
    if r.tag()? != "8BSL" {
        return Err("not a style file".into());
    }
    r.u16()?; // (3)
    let patterns = r.u32()? as usize;
    r.p =
        r.p.checked_add(patterns)
            .filter(|&e| e <= bytes.len())
            .ok_or("a style file ends too soon")?;
    let n = r.u32()? as usize;
    let mut out = Vec::new();
    for _ in 0..n.min(10_000) {
        let size = r.u32()? as usize;
        let start = r.p;
        let end = start
            .checked_add(size)
            .filter(|&e| e <= bytes.len())
            .ok_or("a style file ends too soon")?;
        r.u32()?; // descriptor version
        let head = r.descriptor()?;
        r.u32()?;
        let style = r.descriptor()?;
        let id = head.text("Idnt").unwrap_or_default().to_string();
        out.push((id, style));
        // (each style padded to four bytes)
        r.p = end + (4 - size % 4) % 4;
        r.p = r.p.min(bytes.len());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::tests::W;

    #[test]
    fn photoshops_effects_become_the_apps_style() {
        let mut w = W::new();
        w.0.extend(0u32.to_be_bytes());
        w.0.extend(16u32.to_be_bytes());
        w.begin("null", 7);
        w.unit("Scl ", "#Prc", 200.0);
        w.flag("masterFXSwitch", true);
        w.obj("DrSh", "DrSh", 7);
        w.flag("enab", true);
        w.rgb("Clr ", [255.0, 0.0, 0.0]);
        w.unit("Opct", "#Prc", 60.0);
        w.flag("uglg", true);
        w.unit("lagl", "#Ang", 45.0);
        w.unit("Dstn", "#Pxl", 4.0);
        w.unit("blur", "#Pxl", 3.0);
        w.obj("FrFX", "FrFX", 5);
        w.flag("enab", true);
        w.word("Styl", "FStl", "InsF");
        w.word("PntT", "FrFl", "GrFl");
        w.unit("Sz  ", "#Pxl", 2.0);
        w.rgb("Clr ", [0.0, 0.0, 255.0]);
        w.obj("OrGl", "OrGl", 1);
        w.flag("enab", false);
        w.obj("IrGl", "IrGl", 3);
        w.flag("enab", true);
        w.rgb("Clr ", [255.0, 255.0, 0.0]);
        w.unit("blur", "#Pxl", 6.0);
        w.obj("ebbl", "ebbl", 6);
        w.flag("enab", true);
        w.word("bvlS", "BESl", "Embs");
        w.flag("uglg", false);
        w.unit("lagl", "#Ang", -90.0);
        w.unit("srgR", "#Prc", 250.0);
        w.unit("blur", "#Pxl", 4.0);
        let (s, notes) = from_lfx2(&w.0, 30.0).unwrap();
        let s = s.unwrap();
        // the shadow follows the global light (30°), sizes twice as big (Scale 200 %)
        assert_eq!(s["shadow"]["on"], true);
        assert_eq!(s["shadow"]["colour"], "#ff0000");
        assert_eq!(s["shadow"]["angle"], 30.0);
        assert_eq!(s["shadow"]["distance"], 8.0);
        assert_eq!(s["shadow"]["blur"], 6.0);
        assert!((s["shadow"]["opacity"].as_f64().unwrap() - 0.6).abs() < 1e-9);
        assert_eq!(s["stroke"]["position"], "inside");
        assert_eq!(s["stroke"]["size"], 4.0);
        assert_eq!(s["stroke"]["colour"], "#0000ff");
        assert_eq!(s["glow"]["on"], false, "switched off in the file");
        assert_eq!(s["innerGlow"]["on"], true);
        assert_eq!(s["innerGlow"]["colour"], "#ffff00");
        assert_eq!(s["bevel"]["angle"], 270.0);
        assert_eq!(s["bevel"]["depth"], 2.5);
        assert_eq!(s["satin"]["on"], false, "the other inner effects, off");
        assert!(notes.iter().any(|n| n.contains("stroke became one colour")));
        assert!(notes.iter().any(|n| n.contains("inner bevel")));
        // all effects switched off: no style
        let mut off = W::new();
        off.0.extend([0u8; 4]);
        off.0.extend(16u32.to_be_bytes());
        off.begin("null", 2);
        off.flag("masterFXSwitch", false);
        off.obj("DrSh", "DrSh", 1);
        off.flag("enab", true);
        assert_eq!(from_lfx2(&off.0, 120.0).unwrap().0, None);
    }

    #[test]
    fn colours_in_other_models() {
        let d = |class: &str, items: Vec<(&str, f64)>| Desc {
            class: class.into(),
            items: items
                .into_iter()
                .map(|(k, v)| (k.to_string(), Val::Double(v)))
                .collect(),
        };
        assert_eq!(colour(Some(&d("Grsc", vec![("Gry ", 100.0)]))), "#000000");
        assert_eq!(
            colour(Some(&d(
                "HSBC",
                vec![("H   ", 120.0), ("Strt", 100.0), ("Brgh", 100.0)]
            ))),
            "#00ff00"
        );
        assert_eq!(
            colour(Some(&d(
                "CMYC",
                vec![
                    ("Cyn ", 0.0),
                    ("Mgnt", 100.0),
                    ("Ylw ", 100.0),
                    ("Blck", 0.0)
                ]
            ))),
            "#ff0000"
        );
        assert_eq!(colour(None), "#000000");
    }
}
