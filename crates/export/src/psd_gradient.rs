//! Photoshop's gradient fill layers (the `GdFl` block) and the app's gradient fill
//! description (ppstudio FORMAT.md, "Fill layers": `{"kind": "gradient", "stops": […],
//! "alphas": […], "shape", "angle", "dither"}`), both ways.
//!
//! Photoshop keeps a stop's place as 0–4096 and its midpoint (0–100) on the stop AFTER the
//! midpoint (the first stop's is unused); the app keeps the midpoint on the stop before it.
//! Its colours here are RGB, grey, HSB, CMYK or Lab (another model: not read); a stop in the foreground or
//! background colour reads as black or white.

use serde_json::{Value, json};

use crate::descriptor::{Desc, Reader, Val, write::W};

/// The shapes, as the app names them and as Photoshop does (`GrdT`).
const SHAPES: [(&str, &str); 5] = [
    ("linear", "Lnr "),
    ("radial", "Rdl "),
    ("angle", "Angl"),
    ("reflected", "Rflc"),
    ("diamond", "Dmnd"),
];

fn hex(c: [f64; 3]) -> String {
    let [r, g, b] = c.map(|v| v.round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn rgb_of(h: &str) -> Option<[f64; 3]> {
    let h = h.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(f64::from);
    Some([p(0)?, p(2)?, p(4)?])
}

/// (at 0–1, value, mid 0–1) of a description's list `key` (`color` or `alpha` values).
fn stops(v: &Value, key: &str, val: &str) -> Vec<(f64, Value, f64)> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    Some((
                        s.get("at")?.as_f64()?.clamp(0.0, 1.0),
                        s.get(val)?.clone(),
                        s.get("mid").and_then(Value::as_f64).unwrap_or(0.5),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A gradient fill description as Photoshop's `GdFl` block (None: not a gradient).
pub fn write_gdfl(fill: &Value) -> Option<Vec<u8>> {
    if fill.get("kind")?.as_str()? != "gradient" {
        return None;
    }
    let mut colours = stops(fill, "stops", "color");
    if colours.is_empty() {
        // (an older two-colour description)
        colours = vec![
            (0.0, fill.get("from")?.clone(), 0.5),
            (1.0, fill.get("to")?.clone(), 0.5),
        ];
    }
    let mut alphas = stops(fill, "alphas", "alpha");
    if alphas.is_empty() {
        alphas = vec![(0.0, json!(1.0), 0.5), (1.0, json!(1.0), 0.5)];
    }
    let shape = fill
        .get("shape")
        .and_then(Value::as_str)
        .or_else(|| (fill.get("radial").and_then(Value::as_bool) == Some(true)).then_some("radial"))
        .unwrap_or("linear");
    let ps_shape = SHAPES
        .iter()
        .find(|(a, _)| *a == shape)
        .map_or("Lnr ", |(_, p)| *p);
    let loc = |at: f64| (at * 4096.0).round() as i32;
    let mid = |list: &[(f64, Value, f64)], k: usize| {
        if k == 0 {
            50
        } else {
            (list[k - 1].2.clamp(0.05, 0.95) * 100.0).round() as i32
        }
    };
    let mut w = W::new();
    w.0.extend(16u32.to_be_bytes());
    w.begin("null", 8);
    w.unit(
        "Angl",
        "#Ang",
        fill.get("angle").and_then(Value::as_f64).unwrap_or(0.0),
    );
    w.word("Type", "GrdT", ps_shape);
    w.flag("Rvrs", false);
    w.flag(
        "Dthr",
        fill.get("dither").and_then(Value::as_bool).unwrap_or(false),
    );
    w.flag("Algn", true);
    w.unit("Scl ", "#Prc", 100.0);
    w.obj("Ofst", "Pnt ", 2);
    w.unit("Hrzn", "#Prc", 0.0);
    w.unit("Vrtc", "#Prc", 0.0);
    w.obj("Grad", "Grdn", 5);
    w.text("Nm  ", "Krayumi gradient");
    w.word("GrdF", "GrdF", "CstS");
    w.double("Intr", 4096.0);
    w.list("Clrs", colours.len() as u32);
    for (k, (at, c, _)) in colours.iter().enumerate() {
        w.item("Clrt", 4);
        w.rgb("Clr ", c.as_str().and_then(rgb_of).unwrap_or([0.0; 3]));
        w.word("Type", "Clry", "UsrS");
        w.long("Lctn", loc(*at));
        w.long("Mdpn", mid(&colours, k));
    }
    w.list("Trns", alphas.len() as u32);
    for (k, (at, a, _)) in alphas.iter().enumerate() {
        w.item("TrnS", 3);
        w.unit(
            "Opct",
            "#Prc",
            (a.as_f64().unwrap_or(1.0).clamp(0.0, 1.0) * 100.0).round(),
        );
        w.long("Lctn", loc(*at));
        w.long("Mdpn", mid(&alphas, k));
    }
    Some(w.0)
}

/// A `GdFl` block as the app's gradient fill description (None: it doesn't read).
pub fn read_gdfl(b: &[u8]) -> Option<Value> {
    let mut r = Reader::new(b);
    let _version = r.u32().ok()?;
    let d = r.descriptor().ok()?;
    let grad = d.desc("Grad")?;
    let n = |d: &Desc, k: &str| match d.get(k)? {
        Val::Long(v) => Some(*v as f64),
        Val::Double(v) | Val::Unit(_, v) => Some(*v),
        _ => None,
    };
    let list = |k: &str| -> Vec<&Desc> {
        grad.list(k)
            .map(|l| {
                l.iter()
                    .filter_map(|v| match v {
                        Val::Desc(d) => Some(d),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let at = |d: &Desc| (n(d, "Lctn").unwrap_or(0.0) / 4096.0).clamp(0.0, 1.0);
    // (Photoshop's midpoint is on the stop after it: the app's on the stop before)
    let mids = |ds: &[&Desc]| -> Vec<f64> {
        (0..ds.len())
            .map(|k| {
                ds.get(k + 1)
                    .and_then(|d| n(d, "Mdpn"))
                    .map_or(0.5, |m| (m / 100.0).clamp(0.05, 0.95))
            })
            .collect()
    };
    let cs = list("Clrs");
    let cm = mids(&cs);
    // (a colour model it can't read: the layer isn't read, so the import says so rather
    // than showing it black)
    let mut colours: Vec<(f64, String, f64)> = Vec::with_capacity(cs.len());
    for (c, m) in cs.iter().zip(&cm) {
        let rgb = match c.desc("Clr ") {
            // (the foreground or background colour: black or white)
            None if c.word("Type") == Some("BckC") => [255.0; 3],
            None => [0.0; 3],
            Some(k) => colour_of(k, &n)?,
        };
        colours.push((at(c), hex(rgb), *m));
    }
    if colours.is_empty() {
        return None;
    }
    let ts = list("Trns");
    let tm = mids(&ts);
    let mut alphas: Vec<(f64, f64, f64)> = ts
        .iter()
        .zip(&tm)
        .map(|(t, m)| {
            (
                at(t),
                (n(t, "Opct").unwrap_or(100.0) / 100.0).clamp(0.0, 1.0),
                *m,
            )
        })
        .collect();
    // turned round: the other way, each midpoint towards the stop that's now next
    if d.flag("Rvrs") == Some(true) {
        let flip = |v: &mut Vec<(f64, f64, f64)>| {
            let mids: Vec<f64> = v.iter().map(|s| s.2).collect();
            for (k, s) in v.iter_mut().enumerate() {
                s.0 = 1.0 - s.0;
                s.2 = if k > 0 { 1.0 - mids[k - 1] } else { 0.5 };
            }
            v.reverse();
        };
        let mut c2: Vec<(f64, f64, f64)> = colours.iter().map(|c| (c.0, 0.0, c.2)).collect();
        let names: Vec<String> = colours.iter().rev().map(|c| c.1.clone()).collect();
        flip(&mut c2);
        colours = c2
            .into_iter()
            .zip(names)
            .map(|((a, _, m), h)| (a, h, m))
            .collect();
        flip(&mut alphas);
    }
    let shape = match d.get("Type") {
        Some(Val::Enum(_, v)) => SHAPES
            .iter()
            .find(|(_, p)| p == v)
            .map_or("linear", |(a, _)| *a),
        _ => "linear",
    };
    let k3 = |v: f64| (v * 1000.0).round() / 1000.0;
    let stop_json = |at: f64, key: &str, val: Value, mid: f64| {
        let mut s = json!({"at": k3(at)});
        s[key] = val;
        if (mid - 0.5).abs() > 1e-3 {
            s["mid"] = json!(k3(mid));
        }
        s
    };
    let first = colours[0].1.clone();
    let last = colours[colours.len() - 1].1.clone();
    Some(json!({
        "kind": "gradient",
        "from": first,
        "to": last,
        "angle": d.num("Angl").unwrap_or(90.0).rem_euclid(360.0).round(),
        "radial": shape == "radial",
        "shape": shape,
        "dither": d.flag("Dthr").unwrap_or(false),
        "stops": colours.iter().map(|(a, h, m)| stop_json(*a, "color", json!(h), *m)).collect::<Vec<_>>(),
        "alphas": alphas.iter().map(|(a, o, m)| stop_json(*a, "alpha", json!(k3(*o)), *m)).collect::<Vec<_>>(),
    }))
}

/// A descriptor colour as RGB 0–255: RGB (`RGBC`), grey (`Grsc`, % of black), HSB
/// (`HSBC`), CMYK (`CMYC`, plain ink sums, no profile) or Lab (`LbCl`, D50 to sRGB); None
/// for any other.
fn colour_of(k: &Desc, n: &impl Fn(&Desc, &str) -> Option<f64>) -> Option<[f64; 3]> {
    let v = |key: &str| n(k, key).unwrap_or(0.0);
    Some(match k.class.as_str() {
        "RGBC" => [v("Rd  "), v("Grn "), v("Bl  ")],
        "Grsc" => [255.0 - v("Gry ") * 2.55; 3],
        "HSBC" => {
            let (h, s, b) = (
                v("H   ").rem_euclid(360.0) / 60.0,
                v("Strt") / 100.0,
                v("Brgh") / 100.0,
            );
            let c = b * s;
            let x = c * (1.0 - (h % 2.0 - 1.0).abs());
            let (r, g, bl) = match h as u32 {
                0 => (c, x, 0.0),
                1 => (x, c, 0.0),
                2 => (0.0, c, x),
                3 => (0.0, x, c),
                4 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            let m = b - c;
            [(r + m) * 255.0, (g + m) * 255.0, (bl + m) * 255.0]
        }
        "CMYC" => {
            let k = v("Blck") / 100.0;
            ["Cyn ", "Mgnt", "Ylw "].map(|key| 255.0 * (1.0 - v(key) / 100.0) * (1.0 - k))
        }
        "LbCl" => {
            let (l, a, b) = (v("Lmnc"), v("A   "), v("B   "));
            let fy = (l + 16.0) / 116.0;
            let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
            let f = |t: f64| {
                if t > 6.0 / 29.0 {
                    t * t * t
                } else {
                    3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0)
                }
            };
            // (D50 white, then Bradford-adapted to sRGB's D65 primaries)
            let (x, y, z) = (0.9642 * f(fx), f(fy), 0.8251 * f(fz));
            let lin = [
                3.1339 * x - 1.6169 * y - 0.4906 * z,
                -0.9785 * x + 1.9160 * y + 0.0334 * z,
                0.0720 * x - 0.2290 * y + 1.4057 * z,
            ];
            lin.map(|c| {
                let c = c.clamp(0.0, 1.0);
                255.0
                    * if c <= 0.003_130_8 {
                        12.92 * c
                    } else {
                        1.055 * c.powf(1.0 / 2.4) - 0.055
                    }
            })
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gradient_fill_goes_to_photoshop_and_back() {
        let fill = json!({
            "kind": "gradient",
            "from": "#ff0000",
            "to": "#0000ff",
            "angle": 30.0,
            "radial": false,
            "shape": "diamond",
            "dither": true,
            "stops": [
                {"at": 0.0, "color": "#ff0000", "mid": 0.25},
                {"at": 0.5, "color": "#00ff00"},
                {"at": 1.0, "color": "#0000ff"},
            ],
            "alphas": [
                {"at": 0.0, "alpha": 1.0},
                {"at": 0.4, "alpha": 0.5, "mid": 0.7},
                {"at": 1.0, "alpha": 1.0},
            ],
        });
        let b = write_gdfl(&fill).unwrap();
        let back = read_gdfl(&b).unwrap();
        assert_eq!(back, fill);
    }

    #[test]
    fn hsb_cmyk_and_lab_stops_read_as_their_colours() {
        let desc = |class: &str, items: &[(&str, f64)]| Desc {
            class: class.into(),
            items: items
                .iter()
                .map(|(k, v)| (k.to_string(), Val::Double(*v)))
                .collect(),
        };
        let n = |d: &Desc, k: &str| match d.get(k)? {
            Val::Double(v) => Some(*v),
            _ => None,
        };
        let rgb = |d: Desc| colour_of(&d, &n).map(hex);
        assert_eq!(
            rgb(desc(
                "HSBC",
                &[("H   ", 120.0), ("Strt", 100.0), ("Brgh", 100.0)]
            ))
            .unwrap(),
            "#00ff00"
        );
        assert_eq!(
            rgb(desc(
                "CMYC",
                &[("Cyn ", 100.0), ("Mgnt", 0.0), ("Ylw ", 0.0), ("Blck", 0.0)]
            ))
            .unwrap(),
            "#00ffff"
        );
        assert_eq!(
            rgb(desc(
                "LbCl",
                &[("Lmnc", 100.0), ("A   ", 0.0), ("B   ", 0.0)]
            ))
            .unwrap(),
            "#ffffff"
        );
        assert_eq!(
            rgb(desc("LbCl", &[("Lmnc", 0.0), ("A   ", 0.0), ("B   ", 0.0)])).unwrap(),
            "#000000"
        );
        assert!(rgb(desc("BkCl", &[])).is_none(), "a model it can't read");
    }

    #[test]
    fn an_older_two_colour_radial_and_photoshops_reversed() {
        let fill = json!({"kind": "gradient", "from": "#000000", "to": "#ffffff", "radial": true, "angle": 0});
        let back = read_gdfl(&write_gdfl(&fill).unwrap()).unwrap();
        assert_eq!(back["shape"], "radial");
        assert_eq!(back["stops"][1]["color"], "#ffffff");
        // (Rvrs: the stops the other way round)
        let mut b = write_gdfl(&json!({
            "kind": "gradient", "shape": "linear", "angle": 0,
            "stops": [{"at": 0.0, "color": "#ff0000", "mid": 0.2}, {"at": 1.0, "color": "#0000ff"}],
        }))
        .unwrap();
        let at = b.windows(8).position(|w| w == b"Rvrsbool").unwrap();
        b[at + 8] = 1;
        let r = read_gdfl(&b).unwrap();
        assert_eq!(r["stops"][0]["color"], "#0000ff");
        assert_eq!(r["stops"][0]["mid"], 0.8);
        assert_eq!(r["stops"][1]["color"], "#ff0000");
        assert!(write_gdfl(&json!({"kind": "colour"})).is_none());
    }
}
