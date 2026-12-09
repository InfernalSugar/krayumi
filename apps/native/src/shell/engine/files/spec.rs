//! What the project file keeps as the current app's own JSON, read as that app reads it:
//! an adjustment layer's settings (`tone.ts` `parseSpec`, `toneTables`, `mapTable`) and a
//! layer style (`layer-style.ts` `readStyle`, `styleNumbers`), so a project opened here
//! looks as it does there (the same numbers reach the same engine).

use brush::adjust::ColourAdjust;
use brush::style::LayerStyle;
use serde_json::Value;

type Pt = (f64, f64);

const LINE: [Pt; 2] = [(0.0, 0.0), (1.0, 1.0)];

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// JavaScript's `Math.round` (halves up).
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A curve's points as the file has them (`[[x, y], …]`); none when it isn't one.
fn points(v: &Value) -> Option<Vec<Pt>> {
    v.as_array()?
        .iter()
        .map(|p| {
            let a = p.as_array()?;
            Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
        })
        .collect()
}

/// `cleanCurve`: sorted, inside 0–1, no two at the same input.
fn clean_curve(pts: &[Pt]) -> Vec<Pt> {
    let mut p: Vec<Pt> = pts.iter().map(|&(x, y)| (clamp01(x), clamp01(y))).collect();
    p.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let out: Vec<Pt> = p
        .iter()
        .enumerate()
        .filter(|(i, q)| *i == 0 || q.0 - p[i - 1].0 > 1e-3)
        .map(|(_, q)| *q)
        .collect();
    if out.len() >= 2 { out } else { LINE.to_vec() }
}

/// `curveTable`: a monotone cubic through the points, as 256 values.
pub(crate) fn curve_table(pts: &[Pt]) -> [u8; 256] {
    let p = clean_curve(pts);
    let n = p.len();
    let mut dx = Vec::new();
    let mut m = Vec::new();
    for i in 0..n - 1 {
        dx.push(p[i + 1].0 - p[i].0);
        m.push((p[i + 1].1 - p[i].1) / dx[i]);
    }
    let mut t = vec![m[0]];
    for i in 1..n - 1 {
        t.push(if m[i - 1] * m[i] <= 0.0 {
            0.0
        } else {
            (m[i - 1] + m[i]) / 2.0
        });
    }
    t.push(m[n - 2]);
    for i in 0..n - 1 {
        if m[i] == 0.0 {
            t[i] = 0.0;
            t[i + 1] = 0.0;
            continue;
        }
        let a = t[i] / m[i];
        let b = t[i + 1] / m[i];
        let h = a * a + b * b;
        if h > 9.0 {
            let k = 3.0 / h.sqrt();
            t[i] = k * a * m[i];
            t[i + 1] = k * b * m[i];
        }
    }
    let mut out = [0u8; 256];
    let mut seg = 0;
    for (i, o) in out.iter_mut().enumerate() {
        let x = i as f64 / 255.0;
        let y = if x <= p[0].0 {
            p[0].1
        } else if x >= p[n - 1].0 {
            p[n - 1].1
        } else {
            while seg < n - 2 && x > p[seg + 1].0 {
                seg += 1;
            }
            let h = dx[seg];
            let s = (x - p[seg].0) / h;
            let s2 = s * s;
            let s3 = s2 * s;
            (2.0 * s3 - 3.0 * s2 + 1.0) * p[seg].1
                + (s3 - 2.0 * s2 + s) * h * t[seg]
                + (-2.0 * s3 + 3.0 * s2) * p[seg + 1].1
                + (s3 - s2) * h * t[seg + 1]
        };
        *o = js_round(clamp01(y) * 255.0) as u8;
    }
    out
}

/// Levels: input black / white, gamma, output black / white.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Levels {
    in_black: f64,
    in_white: f64,
    gamma: f64,
    out_black: f64,
    out_white: f64,
}

const NO_LEVELS: Levels = Levels {
    in_black: 0.0,
    in_white: 1.0,
    gamma: 1.0,
    out_black: 0.0,
    out_white: 1.0,
};

fn levels_of(v: &Value) -> Option<Levels> {
    let o = v.as_object()?;
    let f = |k: &str, d: f64| o.get(k).and_then(Value::as_f64).unwrap_or(d);
    Some(Levels {
        in_black: f("inBlack", 0.0),
        in_white: f("inWhite", 1.0),
        gamma: f("gamma", 1.0),
        out_black: f("outBlack", 0.0),
        out_white: f("outWhite", 1.0),
    })
}

fn levels_table(l: Levels) -> [u8; 256] {
    let mut out = [0u8; 256];
    let lo = clamp01(l.in_black);
    let hi = (lo + 1.0 / 255.0).max(clamp01(l.in_white));
    let g = l.gamma.clamp(0.1, 9.99);
    for (i, o) in out.iter_mut().enumerate() {
        let v = clamp01((i as f64 / 255.0 - lo) / (hi - lo)).powf(1.0 / g);
        *o = js_round(clamp01(l.out_black + v * (l.out_white - l.out_black)) * 255.0) as u8;
    }
    out
}

fn is_line(c: &[Pt]) -> bool {
    c.len() == 2 && c[0] == (0.0, 0.0) && c[1] == (1.0, 1.0)
}

/// `toneTables`: levels, then the master curve, then each channel's; none when they change
/// nothing.
fn tone_tables(curves: Option<[Vec<Pt>; 4]>, levels: Option<Levels>) -> Option<[[u8; 256]; 3]> {
    let curves_on = curves
        .as_ref()
        .is_some_and(|c| c.iter().any(|x| !is_line(x)));
    let levels_on = levels.is_some_and(|l| l != NO_LEVELS);
    if !curves_on && !levels_on {
        return None;
    }
    let lv = levels.filter(|_| levels_on).map(levels_table);
    let c = curves.filter(|_| curves_on);
    let master = c.as_ref().map(|c| curve_table(&c[0]));
    let mut out = [[0u8; 256]; 3];
    for (k, row) in out.iter_mut().enumerate() {
        let own = c.as_ref().map(|c| curve_table(&c[k + 1]));
        for (i, o) in row.iter_mut().enumerate() {
            let mut v = lv.map_or(i as u8, |t| t[i]);
            if let Some(m) = &master {
                v = m[v as usize];
            }
            if let Some(m) = &own {
                v = m[v as usize];
            }
            *o = v;
        }
    }
    Some(out)
}

/// A `#rrggbb` colour's bytes.
fn hex_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// `mapTable`: a gradient map as 256 colours, dark to light; none for none.
fn map_table(v: &Value) -> Option<[[u8; 3]; 256]> {
    let stops = v.as_array()?;
    let mut s: Vec<(f64, [u8; 3])> = stops
        .iter()
        .filter_map(|x| {
            let rgb = hex_rgb(x.get("color")?.as_str()?)?;
            Some((
                clamp01(x.get("at").and_then(Value::as_f64).unwrap_or(0.0)),
                rgb,
            ))
        })
        .collect();
    if s.is_empty() {
        return None;
    }
    s.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = [[0u8; 3]; 256];
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f64 / 255.0;
        let mut k = 0;
        while k < s.len() - 1 && t > s[k + 1].0 {
            k += 1;
        }
        let a = s[k];
        let b = s[(k + 1).min(s.len() - 1)];
        let f = if t <= a.0 {
            0.0
        } else if t >= b.0 || b.0 == a.0 {
            1.0
        } else {
            (t - a.0) / (b.0 - a.0)
        };
        for c in 0..3 {
            let (x, y) = (a.1[c] as f64, b.1[c] as f64);
            o[c] = js_round(x + (y - x) * f) as u8;
        }
    }
    Some(out)
}

/// An adjustment layer's settings (the file's `adjust`) as the engine takes them.
pub fn colour_adjust(spec: &str) -> ColourAdjust {
    let v: Value = serde_json::from_str(spec).unwrap_or(Value::Null);
    let num = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let curves = v.get("curves").filter(|c| c.is_object()).map(|c| {
        ["rgb", "r", "g", "b"].map(|k| c.get(k).and_then(points).unwrap_or(LINE.to_vec()))
    });
    let levels = v.get("levels").and_then(levels_of);
    ColourAdjust {
        hue: num("hue"),
        saturation: num("saturation"),
        brightness: num("brightness"),
        contrast: num("contrast"),
        tone: tone_tables(curves, levels),
        map: v.get("map").and_then(map_table),
        balance: v.get("balance").and_then(balance_of).and_then(|(b, keep)| {
            (!b.is_none()).then(|| (brush::adjust::balance_tables(&b), keep))
        }),
        ..Default::default()
    }
}

/// Colour balance's settings in an AdjustSpec (`{"shadows": [r, g, b], "midtones": …,
/// "highlights": …, "keepLight": true}`, each −1…1, kept in range) and whether the
/// lightness is kept (yes unless it says not).
pub fn balance_of(v: &Value) -> Option<(brush::adjust::Balance, bool)> {
    let o = v.as_object()?;
    let three = |k: &str| -> [f32; 3] {
        let a = o.get(k).and_then(Value::as_array);
        std::array::from_fn(|i| {
            a.and_then(|a| a.get(i))
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite())
                .map_or(0.0, |x| x.clamp(-1.0, 1.0) as f32)
        })
    };
    Some((
        brush::adjust::Balance {
            shadows: three("shadows"),
            midtones: three("midtones"),
            highlights: three("highlights"),
        },
        o.get("keepLight").and_then(Value::as_bool).unwrap_or(true),
    ))
}

/// A layer style from the file (`readStyle`, every field checked and kept in range, then
/// the numbers the engine reads); the default (nothing on) when there's none.
pub fn layer_style(v: Option<&Value>) -> LayerStyle {
    let Some(o) = v.and_then(Value::as_object) else {
        return LayerStyle::default();
    };
    let empty = serde_json::Map::new();
    let part = |k: &str| o.get(k).and_then(Value::as_object).unwrap_or(&empty);
    let (k, d, g) = (part("stroke"), part("shadow"), part("glow"));
    let num = |p: &serde_json::Map<String, Value>, key: &str, lo: f64, hi: f64, dflt: f64| {
        p.get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map_or(dflt, |v| v.clamp(lo, hi))
    };
    let on = |p: &serde_json::Map<String, Value>| p.get("on") == Some(&Value::Bool(true));
    let colour = |p: &serde_json::Map<String, Value>, dflt: [u8; 3]| {
        p.get("colour")
            .and_then(Value::as_str)
            .and_then(hex_rgb)
            .unwrap_or(dflt)
            .map(|c| (c as f64 / 255.0) as f32)
    };
    let position = match k.get("position").and_then(Value::as_str) {
        Some("inside") => 1.0,
        Some("centre") => 2.0,
        _ => 0.0,
    };
    let angle = num(d, "angle", -1e6, 1e6, 120.0);
    let angle = ((angle % 360.0) + 360.0) % 360.0;
    let b = |v: bool| if v { 1.0 } else { 0.0 };
    let sc = colour(k, [0, 0, 0]);
    let dc = colour(d, [0, 0, 0]);
    let gc = colour(g, [0xff, 0xed, 0x87]);
    let n: [f32; brush::style::NUMBERS_OUTER] = [
        b(on(k)),
        num(k, "size", 1.0, 100.0, 4.0) as f32,
        sc[0],
        sc[1],
        sc[2],
        position,
        num(k, "opacity", 0.0, 1.0, 1.0) as f32,
        b(on(d)),
        dc[0],
        dc[1],
        dc[2],
        num(d, "opacity", 0.0, 1.0, 0.5) as f32,
        angle as f32,
        num(d, "distance", 0.0, 200.0, 10.0) as f32,
        num(d, "blur", 0.0, 100.0, 8.0) as f32,
        b(on(g)),
        gc[0],
        gc[1],
        gc[2],
        num(g, "size", 1.0, 100.0, 12.0) as f32,
        num(g, "opacity", 0.0, 1.0, 0.75) as f32,
    ];
    // the effects inside the paint and the smart filters, while there are any
    let mut n = n.to_vec();
    if let Some(v) = v {
        n.extend(krayumi_together::style_extra_numbers(v));
    }
    let mut s = LayerStyle::from_numbers(&n).unwrap_or_default();
    // a screentone (its settings' text)
    s.tone = o
        .get("tone")
        .and_then(Value::as_str)
        .and_then(brush::tone::Tone::parse);
    s
}

/// A style as the file keeps it: none when nothing is on and nothing changed (as the
/// current app writes it).
pub fn style_json(s: &LayerStyle) -> Option<Value> {
    if *s == LayerStyle::default() {
        return None;
    }
    serde_json::from_str(&s.json()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_levels_and_maps_as_the_current_app_makes_them() {
        // a plain line: nothing
        let a = colour_adjust(
            r#"{"curves":{"rgb":[[0,0],[1,1]],"r":[[0,0],[1,1]],"g":[[0,0],[1,1]],"b":[[0,0],[1,1]]}}"#,
        );
        assert!(a.tone.is_none());
        // an S-curve on the master: monotone, ends where the points are
        let a = colour_adjust(
            r#"{"curves":{"rgb":[[0,0],[0.25,0.15],[0.75,0.85],[1,1]],"r":[[0,0],[1,1]],"g":[[0,0],[1,1]],"b":[[0,0],[1,1]]}}"#,
        );
        let t = a.tone.expect("tone");
        assert_eq!((t[0][0], t[0][255]), (0, 255));
        assert!(t[0].windows(2).all(|w| w[0] <= w[1]));
        assert!(t[0][64] < 64 && t[0][192] > 192);
        assert_eq!(t[0], t[1]);
        // levels: black point at a quarter
        let a = colour_adjust(
            r#"{"levels":{"inBlack":0.25,"inWhite":1,"gamma":1,"outBlack":0,"outWhite":1}}"#,
        );
        let t = a.tone.expect("levels");
        assert_eq!(t[0][63], 0);
        assert_eq!(t[0][255], 255);
        // (the value the current app's levelsTable gives at 128: (128/255-.25)/.75 → 86)
        assert_eq!(t[0][128], 86);
        // a gradient map black → white is the identity of lightness
        let a =
            colour_adjust(r##"{"map":[{"at":0,"color":"#000000"},{"at":1,"color":"#ffffff"}]}"##);
        let m = a.map.expect("map");
        assert_eq!(m[0], [0, 0, 0]);
        assert_eq!(m[128], [128, 128, 128]);
        assert_eq!(m[255], [255, 255, 255]);
        // hue and the rest as numbers; nonsense as nothing
        let a = colour_adjust(r#"{"hue":30,"saturation":-0.5,"brightness":0.1,"contrast":0.2}"#);
        assert_eq!((a.hue, a.saturation), (30.0, -0.5));
        assert!(!colour_adjust("not json").recolours());
    }

    #[test]
    fn a_screentone_reads_and_writes_back() {
        let v: Value =
            serde_json::from_str(r##"{"tone":"lines 85 30 350 #3366ff crisp"}"##).unwrap();
        let s = layer_style(Some(&v));
        let t = s.tone.unwrap();
        assert_eq!(t.kind, brush::tone::ToneKind::Lines);
        assert_eq!(
            (t.lpi, t.angle, t.dpi, t.smooth),
            (85.0, 30.0, 350.0, false)
        );
        let back = style_json(&s).unwrap();
        assert_eq!(back["tone"], "lines 85 30 350 #3366ff crisp");
        assert_eq!(layer_style(Some(&back)), s);
        // nonsense: no tone
        let v: Value = serde_json::from_str(r#"{"tone":"stars"}"#).unwrap();
        assert_eq!(layer_style(Some(&v)).tone, None);
    }

    #[test]
    fn styles_read_and_write_back() {
        assert_eq!(layer_style(None), LayerStyle::default());
        let v: Value = serde_json::from_str(
            r##"{"stroke":{"on":true,"size":6,"colour":"#ff0000","position":"inside","opacity":0.8},"shadow":{"on":true,"colour":"#000000","opacity":0.5,"angle":-30,"distance":12,"blur":4},"glow":{"on":false,"colour":"#ffed87","size":12,"opacity":0.75}}"##,
        )
        .unwrap();
        let s = layer_style(Some(&v));
        assert!(s.stroke.on && s.shadow.on && !s.glow.on);
        assert_eq!(s.stroke.size, 6.0);
        assert_eq!(s.stroke.colour, [1.0, 0.0, 0.0]);
        assert_eq!(s.shadow.angle, 330.0);
        assert_eq!(s.stroke.position, brush::style::StrokePosition::Inside);
        // written back, read again: the same
        assert_eq!(layer_style(style_json(&s).as_ref()), s);
        assert_eq!(style_json(&LayerStyle::default()), None);
        // out of range: kept in range
        let v: Value = serde_json::from_str(r#"{"stroke":{"on":true,"size":900}}"#).unwrap();
        assert_eq!(layer_style(Some(&v)).stroke.size, 100.0);
    }

    /// A style with inner effects from the file reads into the engine and back out.
    #[test]
    fn inner_effects_round_trip_through_the_file() {
        let v: Value = serde_json::from_str(
            r##"{"stroke":{"on":false},"colourOverlay":{"on":true,"colour":"#00ff00","opacity":0.5},"bevel":{"on":true,"size":9,"angle":45}}"##,
        )
        .unwrap();
        let s = layer_style(Some(&v));
        assert!(s.inner.colour.on && (s.inner.colour.opacity - 0.5).abs() < 1e-6);
        assert_eq!(s.inner.colour.colour, [0.0, 1.0, 0.0]);
        assert!(s.inner.bevel.on && s.inner.bevel.size == 9.0 && s.inner.bevel.angle == 45.0);
        let back = style_json(&s).unwrap();
        assert_eq!(back["colourOverlay"]["on"], true);
        assert_eq!(layer_style(Some(&back)), s);
        // none on: as a style always read
        let plain: Value = serde_json::from_str(r#"{"bevel":{"on":false,"size":9}}"#).unwrap();
        assert_eq!(layer_style(Some(&plain)), LayerStyle::default());
    }

    /// Smart filters from the file read into the engine and back out.
    #[test]
    fn smart_filters_round_trip_through_the_file() {
        let v: Value = serde_json::from_str(
            r#"{"filters":[{"on":true,"kind":"motion","a":30,"b":20,"c":0,"d":0,"mono":false,"seed":1}]}"#,
        )
        .unwrap();
        let s = layer_style(Some(&v));
        let f = s.filters[0].expect("a smart filter");
        assert!(f.on && f.parts[0] == 30.0 && f.parts[1] == 20.0);
        assert_eq!(brush::filters::KINDS[f.kind], "motion");
        assert!(!s.inner.any() && s.filtered());
        let back = style_json(&s).unwrap();
        assert_eq!(back["filters"][0]["kind"], "motion");
        assert_eq!(layer_style(Some(&back)), s);
    }
}
