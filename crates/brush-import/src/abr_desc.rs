//! Photoshop brush presets (an `.abr`'s "desc" section: an action descriptor, typed values by
//! key): each preset's name, tip, size, spacing and dynamics (S18-T12).
//!
//! The descriptor reader is ported from ProCraft (github.com/bearcraft-studios/procraft,
//! `crates/engine/src/abr.rs`: Copyright (c) 2026 ArtCraft Team and the ProCraft
//! contributors, MIT OR Apache-2.0); the mapping onto Krayumi's settings is Krayumi's own.

#![allow(dead_code)] // (ported whole: not every reader is used yet)

use serde_json::{Map, Value as Json, json};

/// The deepest objects nest.
const MOST_NESTED: u32 = 32;

/// A preset, as Krayumi takes it in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preset {
    pub name: String,
    /// the sample its tip is (none: a computed round tip)
    pub sample: Option<String>,
    /// the brush creator's settings (`mine::apply_tweaks`)
    pub tweaks: Map<String, Json>,
}

/// The presets of a "desc" section, in order (what's read before a damaged part kept).
pub fn presets(desc: &[u8]) -> Vec<Preset> {
    let mut objs = Vec::new();
    let _ = presets_into(&mut Reader::new(desc), &mut objs);
    objs.iter().filter_map(preset).collect()
}

fn preset(p: &Object) -> Option<Preset> {
    let tip = p.object("Brsh")?;
    let mut t = Map::new();
    let mut put = |k: &str, v: f64| {
        if v.is_finite() {
            t.insert(k.into(), json!((v * 1e4).round() / 1e4));
        }
    };
    if let Some(d) = tip.number("Dmtr").filter(|d| *d > 0.0) {
        put("size", d.clamp(0.5, 120.0));
    }
    // spacing: a share of the diameter between stamps → dabs per radius
    if let Some(s) = tip.percent("Spcn").filter(|s| *s > 0.0) {
        put("spacing", (0.5 / s.max(0.01) as f64).clamp(0.5, 10.0));
    }
    if tip.text("sampledData").is_none()
        && let Some(h) = tip.percent("Hrdn")
    {
        put("hardness", h.clamp(0.0, 1.0) as f64);
    }
    // shape dynamics: size by pressure (control 2) down to its least, size jitter
    if p.flag("useTipDynamics") {
        let (control, jitter, _) = varied(p, "szVr");
        if control == BY_PRESSURE {
            let least = p.percent("minimumDiameter").unwrap_or(0.0).clamp(0.0, 1.0);
            put("pressureSize", (1.0 - least) as f64);
        }
        if jitter > 0.0 {
            put("sizeRandom", jitter.clamp(0.0, 1.0) as f64);
        }
    }
    // scattering: how far from the stroke, a share of the diameter (its radius twice)
    if p.flag("useScatter") {
        let amount = p
            .at(&["scatterDynamics"])
            .and_then(|v| v.percent("jitter"))
            .unwrap_or(0.0);
        put("jitter", (amount as f64 * 2.0).clamp(0.0, 1.5));
    }
    // transfer: opacity by pressure
    if p.flag("usePaintDynamics") {
        let (control, _, least) = varied(p, "opVr");
        if control == BY_PRESSURE {
            put("pressureOpacity", (1.0 - least).clamp(0.0, 1.0) as f64);
        }
    }
    if let Some(o) = p.object("toolOptions").and_then(|o| o.number("Opct")) {
        put("opacity", (o / 100.0).clamp(0.0, 1.0));
    }
    if p.flag("useColorDynamics") {
        let per_tip = p
            .get("colorDynamicsPerTip")
            .is_none_or(|v| matches!(v, Value::Bool(true)));
        let hue = p.percent("H   ").unwrap_or(0.0).clamp(0.0, 1.0) as f64 * 0.5;
        let shade = p.percent("Brgh").unwrap_or(0.0).clamp(0.0, 1.0) as f64 * 0.5;
        let (h, s) = if per_tip {
            ("hueJitter", "shadeJitter")
        } else {
            ("strokeHueJitter", "strokeShadeJitter")
        };
        if hue > 0.0 {
            put(h, hue);
        }
        if shade > 0.0 {
            put(s, shade);
        }
    }
    Some(Preset {
        name: p
            .text("Nm  ")
            .unwrap_or_default()
            .trim()
            .chars()
            .take(40)
            .collect(),
        sample: tip.text("sampledData").map(str::to_owned),
        tweaks: t,
    })
}

/// The control that is the pen's pressure.
const BY_PRESSURE: i32 = 2;

/// A dynamic setting's control (`bVTy`), jitter and least (each 0 to 1).
fn varied(p: &Object, key: &str) -> (i32, f32, f32) {
    let Some(v) = p.object(key) else {
        return (0, 0.0, 0.0);
    };
    let share = |k: &str| v.percent(k).map_or(0.0, |x| x.clamp(0.0, 1.0));
    (
        v.number("bVTy").map_or(0, |c| c as i32),
        share("jitter"),
        share("Mnm "),
    )
}

fn presets_into(r: &mut Reader<'_>, out: &mut Vec<Object>) -> Option<()> {
    r.u32()?;
    r.unicode()?;
    r.key()?;
    for _ in 0..r.u32()? {
        if r.key()? != "Brsh" {
            value(r, 0)?;
            continue;
        }
        if r.take(4)? != b"VlLs" {
            return None;
        }
        for _ in 0..r.u32()? {
            match value(r, 1)? {
                Value::Object(o) if o.class == "brushPreset" => out.push(o),
                _ => {}
            }
        }
    }
    Some(())
}

/// A descriptor's value, as far as presets need them.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Object(Object),
    /// A double, a whole number, or a unit's value (its unit left out: "#Prc" percent, "#Pxl"
    /// pixels, "#Ang" degrees).
    Number(f64),
    Text(String),
    /// An enumerated value's own name.
    Enum(String),
    Bool(bool),
    /// What a preset's own settings don't use: a list, a reference, a class, raw data, units.
    Other,
}

/// A descriptor's object: its class and its values by key, in order.
#[derive(Clone, Debug, Default, PartialEq)]
struct Object {
    class: String,
    items: Vec<(String, Value)>,
}

impl Object {
    fn get(&self, key: &str) -> Option<&Value> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn object(&self, key: &str) -> Option<&Object> {
        match self.get(key)? {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }

    /// The object down the path of keys.
    fn at(&self, path: &[&str]) -> Option<&Object> {
        path.iter().try_fold(self, |o, k| o.object(k))
    }

    fn number(&self, key: &str) -> Option<f64> {
        match self.get(key)? {
            Value::Number(v) if v.is_finite() => Some(*v),
            _ => None,
        }
    }

    /// A percent's value as a share (100% is 1).
    fn percent(&self, key: &str) -> Option<f32> {
        self.number(key)
            .map(|v| (v / 100.0) as f32)
            .filter(|v| v.is_finite())
    }

    fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    fn enumerated(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Enum(s) => Some(s),
            _ => None,
        }
    }

    /// Whether the switch `key` is on (none is off).
    fn flag(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Value::Bool(true)))
    }
}

/// An object: its name (unused), class and values, each a key and a typed value.
fn object(r: &mut Reader<'_>, nested: u32) -> Option<Object> {
    if nested > MOST_NESTED {
        return None;
    }
    r.unicode()?;
    let class = r.key()?;
    let mut items = Vec::new();
    for _ in 0..r.u32()? {
        let key = r.key()?;
        items.push((key, value(r, nested)?));
    }
    Some(Object { class, items })
}

/// A typed value: its four-letter type, then the value as that type keeps it.
fn value(r: &mut Reader<'_>, nested: u32) -> Option<Value> {
    if nested > MOST_NESTED {
        return None;
    }
    Some(match r.take(4)? {
        b"Objc" | b"GlbO" => Value::Object(object(r, nested + 1)?),
        b"VlLs" => {
            for _ in 0..r.u32()? {
                value(r, nested + 1)?;
            }
            Value::Other
        }
        b"doub" => Value::Number(r.f64()?),
        b"UntF" => {
            r.take(4)?;
            Value::Number(r.f64()?)
        }
        b"UnFl" => {
            r.take(4)?;
            let n = r.u32()? as usize;
            r.take(n.checked_mul(8)?)?;
            Value::Other
        }
        b"long" => Value::Number(f64::from(r.i32()?)),
        b"comp" => Value::Number(i64::from_be_bytes(r.take(8)?.try_into().ok()?) as f64),
        b"bool" => Value::Bool(r.u8()? != 0),
        b"TEXT" => Value::Text(r.unicode()?),
        b"enum" => {
            r.key()?;
            Value::Enum(r.key()?)
        }
        b"type" | b"GlbC" => {
            r.unicode()?;
            r.key()?;
            Value::Other
        }
        b"alis" | b"tdta" | b"Pth " => {
            let n = r.u32()? as usize;
            r.take(n)?;
            Value::Other
        }
        b"obj " => {
            reference(r)?;
            Value::Other
        }
        _ => return None,
    })
}

/// A reference, passed over: a count of items, each of its own form.
fn reference(r: &mut Reader<'_>) -> Option<()> {
    for _ in 0..r.u32()? {
        match r.take(4)? {
            b"prop" => {
                r.unicode()?;
                r.key()?;
                r.key()?;
            }
            b"Clss" => {
                r.unicode()?;
                r.key()?;
            }
            b"Enmr" => {
                r.unicode()?;
                r.key()?;
                r.key()?;
                r.key()?;
            }
            b"rele" => {
                r.unicode()?;
                r.key()?;
                r.i32()?;
            }
            b"Idnt" | b"indx" => {
                r.u32()?;
            }
            b"name" => {
                r.unicode()?;
                r.key()?;
                r.unicode()?;
            }
            _ => return None,
        }
    }
    Some(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.at)
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.bytes.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }

    /// A descriptor's key: its length, then that many letters (a length of 0: four).
    fn key(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        let bytes = self.take(if n == 0 { 4 } else { n })?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    /// A count of UTF-16 units, then the units (a trailing nul left off).
    fn unicode(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        let units: Vec<u16> = self
            .take(n.checked_mul(2)?)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| u16::from_be_bytes(b))
            .collect();
        Some(
            String::from_utf16_lossy(&units)
                .trim_end_matches('\0')
                .to_owned(),
        )
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    #[allow(unused_imports)]
    use super::*;

    // (a descriptor writer, as ProCraft's own checks write one)
    fn put32(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_be_bytes());
    }
    fn unicode(out: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        put32(out, units.len() as u32);
        for u in units {
            out.extend_from_slice(&u.to_be_bytes());
        }
    }
    fn key(out: &mut Vec<u8>, k: &str) {
        put32(out, if k.len() == 4 { 0 } else { k.len() as u32 });
        out.extend_from_slice(k.as_bytes());
    }
    pub enum V {
        Obj(&'static str, Vec<(&'static str, V)>),
        List(Vec<V>),
        Unit(&'static str, f64),
        Long(i32),
        Text(String),
        Bool(bool),
    }
    fn put(out: &mut Vec<u8>, v: &V) {
        match v {
            V::Obj(class, items) => {
                out.extend_from_slice(b"Objc");
                object(out, class, items);
            }
            V::List(items) => {
                out.extend_from_slice(b"VlLs");
                put32(out, items.len() as u32);
                for i in items {
                    put(out, i);
                }
            }
            V::Unit(unit, v) => {
                out.extend_from_slice(b"UntF");
                out.extend_from_slice(unit.as_bytes());
                out.extend_from_slice(&v.to_be_bytes());
            }
            V::Long(v) => {
                out.extend_from_slice(b"long");
                out.extend_from_slice(&v.to_be_bytes());
            }
            V::Text(s) => {
                out.extend_from_slice(b"TEXT");
                unicode(out, s);
            }
            V::Bool(on) => {
                out.extend_from_slice(b"bool");
                out.push(u8::from(*on));
            }
        }
    }
    fn object(out: &mut Vec<u8>, class: &str, items: &[(&str, V)]) {
        unicode(out, "");
        key(out, class);
        put32(out, items.len() as u32);
        for (k, v) in items {
            key(out, k);
            put(out, v);
        }
    }

    /// A "desc" section of one preset: a sampled tip `sample`, 30 px, spaced 40%, its size
    /// by pressure down to 20% with 30% jitter, scattered 120%.
    pub fn one_preset(sample: &str) -> Vec<u8> {
        let pct = |v: f64| V::Unit("#Prc", v);
        let varied = |c: i32, j: f64, m: f64| {
            V::Obj(
                "brVr",
                vec![("bVTy", V::Long(c)), ("jitter", pct(j)), ("Mnm ", pct(m))],
            )
        };
        let preset = V::Obj(
            "brushPreset",
            vec![
                ("Nm  ", V::Text("Chalky".into())),
                (
                    "Brsh",
                    V::Obj(
                        "sampledBrush",
                        vec![
                            ("Dmtr", V::Unit("#Pxl", 30.0)),
                            ("Spcn", pct(40.0)),
                            ("sampledData", V::Text(sample.into())),
                        ],
                    ),
                ),
                ("useTipDynamics", V::Bool(true)),
                ("szVr", varied(2, 30.0, 0.0)),
                ("minimumDiameter", pct(20.0)),
                ("useScatter", V::Bool(true)),
                ("scatterDynamics", varied(0, 60.0, 0.0)),
            ],
        );
        let mut out = Vec::new();
        put32(&mut out, 16);
        object(&mut out, "null", &[("Brsh", V::List(vec![preset]))]);
        out
    }

    /// S18-T12: an ABR preset keeps its size, spacing, pressure size, size jitter and
    /// scattering.
    #[test]
    fn an_abr_preset_keeps_its_dynamics() {
        let p = presets(&one_preset("tip-one"));
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].name, "Chalky");
        assert_eq!(p[0].sample.as_deref(), Some("tip-one"));
        let n = |k: &str| p[0].tweaks[k].as_f64().unwrap();
        assert_eq!(n("size"), 30.0);
        assert!((n("spacing") - 1.25).abs() < 1e-4);
        assert!((n("pressureSize") - 0.8).abs() < 1e-4);
        assert!((n("sizeRandom") - 0.3).abs() < 1e-4);
        assert!((n("jitter") - 1.2).abs() < 1e-4);
        assert!(presets(b"junk").is_empty());
    }
}
