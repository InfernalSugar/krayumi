//! A Procreate `.brush`'s settings (its `Brush.archive`, a keyed archive) onto Krayumi's:
//! the brush creator's settings (size, spacing, StreamLine, pressure and speed, jitter,
//! colour dynamics, wet mix), its grain's movement, its taper and whether it glazes (S18-T12).
//!
//! The file's keys and how they're kept follow ProCraft's reader
//! (github.com/bearcraft-studios/procraft, `crates/engine/src/brushfile.rs`: Copyright (c)
//! 2026 ArtCraft Team and the ProCraft contributors, MIT OR Apache-2.0); the mapping onto
//! MyPaint's settings is Krayumi's own.

use serde_json::{Map, Value, json};

use crate::GrainMotion;
use crate::keyed::{Archive, Object};

/// Canvas pixels a stamp is across at the most size, for each 1 of the file's `maxSize`.
const PIXELS_PER_SIZE: f64 = 256.0;

/// What a `.brush` says, as Krayumi keeps it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    pub name: Option<String>,
    /// the brush creator's settings (`mine::apply_tweaks`)
    pub tweaks: Map<String, Value>,
    pub grain_scale: Option<f32>,
    pub grain_strength: Option<f32>,
    pub grain_motion: GrainMotion,
    /// its taper, on screen (px; 0: none)
    pub taper: f32,
    /// it glazes (Procreate's glaze rendering modes) rather than building up
    pub glaze: bool,
    /// its shape and grain pictures are inverted (white paints)
    pub shape_inverted: bool,
    pub grain_inverted: bool,
}

struct Fields<'a>(Object<'a>);

impl Fields<'_> {
    fn num(&self, key: &str) -> Option<f64> {
        self.0
            .real(key)
            .or_else(|| self.0.bool(key).map(|b| if b { 1.0 } else { 0.0 }))
            .filter(|v| v.is_finite())
    }
    fn flag(&self, key: &str) -> bool {
        self.num(key).is_some_and(|v| v >= 0.5)
    }
    fn text(&self, key: &str) -> Option<String> {
        self.0
            .string(key)
            .filter(|s| s != "$null" && !s.trim().is_empty())
    }
}

/// The settings of a `Brush.archive`; None if it isn't one.
pub fn read(archive: &[u8]) -> Option<Settings> {
    let a = Archive::read(archive)?;
    let f = Fields(a.root()?);
    let mut out = Settings {
        name: f.text("name").map(|n| n.chars().take(40).collect()),
        ..Default::default()
    };
    let mut put = |k: &str, v: f64| {
        if v.is_finite() {
            out.tweaks.insert(k.into(), json!((v * 1e4).round() / 1e4));
        }
    };
    // its size at the most (the size slider's 100%), in pixels
    if let Some(m) = f.num("maxSize") {
        put("size", (m * PIXELS_PER_SIZE).clamp(0.5, 120.0));
    }
    // spacing: the file's share of the stamp's width between stamps → dabs per radius
    if let Some(s) = f.num("plotSpacing") {
        put("spacing", (0.5 / s.max(0.01)).clamp(0.5, 10.0));
    }
    // StreamLine → MyPaint's smoothing
    if let Some(v) = f.num("plotSmoothing") {
        put("smoothing", (v * 5.0).clamp(0.0, 10.0));
    }
    // jitter (kept as its control to the power 2.2, times 3) → scatter
    if let Some(v) = f.num("plotJitter") {
        put(
            "jitter",
            ((v / 3.0).max(0.0).powf(1.0 / 2.2) * 1.5).clamp(0.0, 1.5),
        );
    }
    // opacity, and how pressure, speed and tilt change it and the size
    let opacity = f.num("maxOpacity").map(|v| v.clamp(0.0, 1.0));
    if let Some(o) = opacity {
        put("opacity", o);
    }
    for (key, tweak, lo, hi) in [
        ("dynamicsPressureSize", "pressureSize", 0.0, 1.0),
        ("dynamicsPressureOpacity", "pressureOpacity", 0.0, 1.0),
        ("dynamicsSpeedSize", "speedSize", -1.0, 1.0),
        ("dynamicsSpeedOpacity", "speedOpacity", 0.0, 1.0),
        ("dynamicsJitterSize", "sizeRandom", 0.0, 1.0),
        ("dynamicsTiltSize", "tiltSize", 0.0, 1.0),
        // colour dynamics (the jitters 0–1 onto ours, 0–0.5)
        ("dynamicsPressureSecondaryColor", "pressureColour", 0.0, 1.0),
        ("dynamicsTiltSecondaryColor", "tiltColour", 0.0, 1.0),
    ] {
        if let Some(v) = f.num(key) {
            put(tweak, v.clamp(lo, hi));
        }
    }
    for (key, tweak) in [
        ("dynamicsJitterHue", "hueJitter"),
        ("dynamicsJitterLightness", "shadeJitter"),
        ("dynamicsJitterStrokeHue", "strokeHueJitter"),
        ("dynamicsJitterStrokeLightness", "strokeShadeJitter"),
    ] {
        if let Some(v) = f.num(key).filter(|v| *v > 0.0) {
            put(tweak, (v * 0.5).clamp(0.0, 0.5));
        }
    }
    // wet mix: dilution, and a load of paint that runs out (only with wet mix on: a file
    // without the key means no wet mix)
    let mix = f.num("dynamicsMix").unwrap_or(0.0).clamp(0.0, 1.0);
    if mix > 0.0 {
        put("wetDilution", mix);
        if let Some(load) = f.num("dynamicsLoad").filter(|l| *l < 0.98) {
            put("wetCharge", (1.0 - load).clamp(0.0, 1.0));
        }
    }
    // the taper: the pen's own, else touch's (lengths 0–1 of the slider) → screen px
    let taper = |pen: &str, touch: &str| f.num(pen).or_else(|| f.num(touch)).unwrap_or(0.0);
    let t = taper("pencilTaperStartLength", "taperStartLength")
        .max(taper("pencilTaperEndLength", "taperEndLength"));
    if t > 0.005 {
        out.taper = ((t * 120.0 / 5.0).round() * 5.0).clamp(5.0, 200.0) as f32;
    }
    // the rendering: Procreate's glazes don't build up within a stroke; its blending modes
    // (recursive mixing) do
    let mode = f
        .num("dynamicsRenderType")
        .or_else(|| f.num("dynamicsGlazeType"));
    out.glaze = match mode.map(|m| m.round() as i64) {
        Some(0..=2) => true,
        Some(_) => false,
        None => !f.flag("renderingRecursiveMixing"),
    };
    // the grain: fixed to the canvas (texturized) or moving with the dabs
    if let Some(s) = f.num("textureScale") {
        let c = (s / 16.0).max(0.0).sqrt();
        out.grain_scale = Some((0.25 + 3.75 * c).clamp(0.3, 4.0) as f32);
    }
    out.grain_strength = Some(f.num("grainDepth").unwrap_or(1.0).clamp(0.0, 1.0) as f32);
    out.grain_motion = GrainMotion {
        moving: f
            .num("textureApplication")
            .is_some_and(|v| v.round() as i64 == 0),
        rotation: (f.num("textureRotation").unwrap_or(0.0) * 180.0).clamp(-360.0, 360.0) as f32,
        depth_jitter: f.num("grainDepthJitter").unwrap_or(0.0).clamp(0.0, 1.0) as f32,
        offset_jitter: if f.num("textureOffsetJitter").unwrap_or(1.0) >= 0.5 {
            1.0
        } else {
            0.0
        },
        subtract: false,
        pressure: 0.0,
    };
    out.shape_inverted = f.flag("shapeInverted");
    out.grain_inverted = f.flag("textureInverted");
    Some(out)
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    use super::*;

    /// A binary plist of a keyed archive whose root holds `fields` (reals, bools, a string).
    pub fn archive(fields: &[(&str, Value)]) -> Vec<u8> {
        // objects: 0 "$null", 1 the root dict, then each string value
        let mut objects: Vec<Vec<u8>> = Vec::new();
        let mut strings: Vec<String> = Vec::new();
        let mut root: Vec<(String, Obj)> = Vec::new();
        enum Obj {
            Real(f64),
            Bool(bool),
            Ref(usize),
        }
        for (k, v) in fields {
            let o = match v {
                Value::Bool(b) => Obj::Bool(*b),
                Value::String(s) => {
                    strings.push(s.clone());
                    Obj::Ref(1 + strings.len())
                }
                v => Obj::Real(v.as_f64().unwrap()),
            };
            root.push((k.to_string(), o));
        }
        // a tiny bplist writer: every object one byte ref
        let mut table: Vec<Vec<u8>> = Vec::new();
        let ascii = |s: &str| {
            let mut b = vec![0x50 | (s.len().min(14) as u8)];
            if s.len() >= 15 {
                b[0] = 0x5F;
                b.extend([0x10, s.len() as u8]);
            }
            b.extend(s.as_bytes());
            b
        };
        // top-level: 0 the top dict {"$top": {"root": uid 2}, "$objects": [...]}
        // layout of objects in the file:
        // 0 top dict, 1 "$top", 2 "$objects", 3 top-inner dict, 4 "root", 5 uid(1),
        // 6 objects array, 7 "$null", 8 root dict, 9.. keys, then values, then strings
        let n_keys = root.len();
        let key_base = 9;
        let val_base = key_base + n_keys;
        let str_base = val_base + n_keys;
        let mut objs: Vec<Vec<u8>> = Vec::new();
        objs.push({
            let mut d = vec![0xD2];
            d.extend([1, 2, 3, 6]);
            d
        });
        objs.push(ascii("$top"));
        objs.push(ascii("$objects"));
        objs.push(vec![0xD1, 4, 5]);
        objs.push(ascii("root"));
        objs.push(vec![0x80, 1]);
        objs.push({
            let total = 2 + strings.len();
            let mut a = vec![0xA0 | total as u8];
            a.push(7);
            a.push(8);
            for i in 0..strings.len() {
                a.push((str_base + i) as u8);
            }
            a
        });
        objs.push(ascii("$null"));
        objs.push({
            let mut d = vec![0xD0 | n_keys as u8];
            for i in 0..n_keys {
                d.push((key_base + i) as u8);
            }
            for i in 0..n_keys {
                d.push((val_base + i) as u8);
            }
            d
        });
        for (k, _) in &root {
            objs.push(ascii(k));
        }
        for (_, v) in &root {
            objs.push(match v {
                Obj::Real(r) => {
                    let mut b = vec![0x23];
                    b.extend(r.to_be_bytes());
                    b
                }
                Obj::Bool(true) => vec![0x09],
                Obj::Bool(false) => vec![0x08],
                Obj::Ref(i) => vec![0x80, (*i) as u8],
            });
        }
        for s in &strings {
            objs.push(ascii(s));
        }
        objects.extend(objs);
        let mut out = b"bplist00".to_vec();
        let mut offsets = Vec::new();
        for o in &objects {
            offsets.push(out.len());
            out.extend(o);
        }
        let table_at = out.len();
        for o in &offsets {
            out.extend((*o as u16).to_be_bytes());
        }
        table.push(Vec::new());
        out.extend([0u8; 6]);
        out.push(2); // offset size
        out.push(1); // ref size
        out.extend((objects.len() as u64).to_be_bytes());
        out.extend(0u64.to_be_bytes());
        out.extend((table_at as u64).to_be_bytes());
        out
    }

    /// S18-T12: an inking brush keeps its size, spacing, StreamLine, pressure size and
    /// opacity, and taper; it glazes, as Procreate's do.
    #[test]
    fn a_procreate_inking_brushes_settings_come_in() {
        let a = archive(&[
            ("name", json!("Studio Pen")),
            ("maxSize", json!(0.1)),
            ("plotSpacing", json!(0.05)),
            ("plotSmoothing", json!(0.4)),
            ("dynamicsPressureSize", json!(0.8)),
            ("dynamicsPressureOpacity", json!(0.25)),
            ("maxOpacity", json!(1.0)),
            ("pencilTaperStartLength", json!(0.2)),
            ("pencilTaperEndLength", json!(0.3)),
            ("renderingRecursiveMixing", json!(false)),
        ]);
        let s = read(&a).expect("a brush archive");
        assert_eq!(s.name.as_deref(), Some("Studio Pen"));
        let n = |k: &str| s.tweaks[k].as_f64().unwrap();
        assert!((n("size") - 25.6).abs() < 0.01, "{:?}", s.tweaks);
        assert!((n("spacing") - 10.0).abs() < 1e-6);
        assert!((n("smoothing") - 2.0).abs() < 1e-6);
        assert!((n("pressureSize") - 0.8).abs() < 1e-6);
        assert!((n("pressureOpacity") - 0.25).abs() < 1e-6);
        assert_eq!(s.taper, 35.0);
        assert!(s.glaze);
        assert!(read(b"not a plist").is_none());
    }
}
