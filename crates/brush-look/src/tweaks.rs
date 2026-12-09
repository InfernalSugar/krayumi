//! A brush's changes ("tweaks"): the current app's `applyTweaks`, its file's settings
//! changed by the brush creator's sliders, and back (moved from the app's `mine.rs`, #757).

use std::collections::HashMap;

use serde_json::{Map, Value, json};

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
