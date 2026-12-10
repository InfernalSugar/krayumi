//! Gradients in the app (S19-T03): a gradient's stops as files keep them (FORMAT.md,
//! "Gradients"), the built-in presets, the saved ones (Settings' `gradientPresets`) and one
//! made from a palette. The Gradient tool, fill layers and the gradient map all use these.

use brush::gradient::{AlphaStop, ColourStop, Ramp};
use serde_json::{Value, json};

use super::files::load::{colour_hex, hex_colour};

/// The gradient as a file keeps it: `{"stops": [{"at", "color", "mid"}…], "alphas": [{"at",
/// "alpha", "mid"}…]}` (numbers to a thousandth; a midpoint of ½ left out).
pub fn to_json(r: &Ramp) -> Value {
    let k = |v: f32| (v as f64 * 1000.0).round() / 1000.0;
    let stops: Vec<Value> = r
        .colours()
        .iter()
        .map(|c| {
            let mut v = json!({"at": k(c.at), "color": colour_hex([c.colour[0], c.colour[1], c.colour[2], 1.0])});
            if (c.mid - 0.5).abs() > 1e-3 {
                v["mid"] = json!(k(c.mid));
            }
            v
        })
        .collect();
    let alphas: Vec<Value> = r
        .alphas()
        .iter()
        .map(|a| {
            let mut v = json!({"at": k(a.at), "alpha": k(a.alpha)});
            if (a.mid - 0.5).abs() > 1e-3 {
                v["mid"] = json!(k(a.mid));
            }
            v
        })
        .collect();
    json!({"stops": stops, "alphas": alphas})
}

/// A gradient from what [`to_json`] writes (None: it has no colour stops). Opacity stops
/// left out: opaque.
pub fn from_json(v: &Value) -> Option<Ramp> {
    let num = |o: &Value, k: &str, or: f32| {
        o.get(k)
            .and_then(Value::as_f64)
            .filter(|x| x.is_finite())
            .map_or(or, |x| x as f32)
    };
    let stops: Vec<ColourStop> = v
        .get("stops")?
        .as_array()?
        .iter()
        .filter_map(|s| {
            let c = hex_colour(s.get("color")?.as_str()?)?;
            Some(ColourStop {
                at: num(s, "at", 0.0),
                colour: [c[0], c[1], c[2]],
                mid: num(s, "mid", 0.5),
            })
        })
        .collect();
    if stops.is_empty() {
        return None;
    }
    let alphas: Vec<AlphaStop> = v
        .get("alphas")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|s| AlphaStop {
                    at: num(s, "at", 0.0),
                    alpha: num(s, "alpha", 1.0),
                    mid: num(s, "mid", 0.5),
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Ramp::new(&stops, &alphas))
}

/// The built-in gradients (name, colour stops: at, colour), the gradient maps' first.
pub const PRESETS: &[(&str, &[(f32, &str)])] = &[
    ("Black to white", &[(0.0, "#000000"), (1.0, "#ffffff")]),
    (
        "Sunset",
        &[
            (0.0, "#2b1055"),
            (0.45, "#d53369"),
            (0.75, "#f6893b"),
            (1.0, "#ffd77a"),
        ],
    ),
    (
        "Sky",
        &[(0.0, "#2f6fd6"), (0.6, "#8cc4f5"), (1.0, "#f4f1e6")],
    ),
    (
        "Ocean",
        &[(0.0, "#05264c"), (0.5, "#1c7c9c"), (1.0, "#9fe3d6")],
    ),
    (
        "Fire",
        &[
            (0.0, "#3a0000"),
            (0.35, "#c11f00"),
            (0.7, "#ff9a00"),
            (1.0, "#fff3a0"),
        ],
    ),
    (
        "Night",
        &[(0.0, "#05040f"), (0.55, "#1d1f4f"), (1.0, "#5b4b8a")],
    ),
    (
        "Skin shading",
        &[(0.0, "#7a3b33"), (0.5, "#d9897a"), (1.0, "#ffe1d2")],
    ),
    (
        "Metal",
        &[
            (0.0, "#3b3f45"),
            (0.3, "#c9ced6"),
            (0.5, "#6e737b"),
            (0.75, "#f2f4f7"),
            (1.0, "#8d9299"),
        ],
    ),
    (
        "Rainbow",
        &[
            (0.0, "#ff3b30"),
            (0.17, "#ff9500"),
            (0.33, "#ffcc00"),
            (0.5, "#34c759"),
            (0.67, "#32ade6"),
            (0.83, "#5856d6"),
            (1.0, "#af52de"),
        ],
    ),
];

/// A preset's gradient (opaque).
pub fn preset(stops: &[(f32, &str)]) -> Ramp {
    let cs: Vec<ColourStop> = stops
        .iter()
        .filter_map(|(at, hex)| {
            let c = hex_colour(hex)?;
            Some(ColourStop {
                at: *at,
                colour: [c[0], c[1], c[2]],
                mid: 0.5,
            })
        })
        .collect();
    Ramp::new(&cs, &[])
}

/// A gradient through a palette's colours, evenly spaced (the first [`MAX_STOPS`] of them).
///
/// [`MAX_STOPS`]: brush::gradient::MAX_STOPS
pub fn from_palette(colours: &[[f32; 4]]) -> Option<Ramp> {
    let n = colours.len().min(brush::gradient::MAX_STOPS);
    if n == 0 {
        return None;
    }
    let cs: Vec<ColourStop> = colours[..n]
        .iter()
        .enumerate()
        .map(|(i, c)| ColourStop {
            at: if n == 1 {
                0.0
            } else {
                i as f32 / (n - 1) as f32
            },
            colour: [c[0], c[1], c[2]],
            mid: 0.5,
        })
        .collect();
    Some(Ramp::new(&cs, &[]))
}

/// The Gradient tool's gradient now: its own, or the brush colour to see-through / to its
/// end colour (at the brush's opacity).
pub fn tool_ramp(s: &crate::state::State) -> Ramp {
    let tl = &s.tooling;
    if let Some(r) = tl.gradient_ramp {
        return r;
    }
    let c0 = [s.colour[0], s.colour[1], s.colour[2]];
    let a = super::tools::opacity(s);
    match tl.gradient_end {
        Some(c1) => Ramp::two(c0, a, c1, a),
        None => Ramp::two(c0, a, c0, 0.0),
    }
}

/// A saved gradient (Settings' `gradientPresets`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Saved {
    pub name: String,
    /// as [`to_json`] writes it
    pub gradient: Value,
}

/// The most gradients Settings keeps.
pub const MOST_SAVED: usize = 48;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gradient_reads_back_as_written() {
        let r = Ramp::new(
            &[
                ColourStop {
                    at: 0.0,
                    colour: [1.0, 0.0, 0.0],
                    mid: 0.3,
                },
                ColourStop {
                    at: 0.4,
                    colour: [0.0, 1.0, 0.0],
                    mid: 0.5,
                },
                ColourStop {
                    at: 1.0,
                    colour: [0.0, 0.0, 1.0],
                    mid: 0.5,
                },
            ],
            &[
                AlphaStop {
                    at: 0.0,
                    alpha: 1.0,
                    mid: 0.5,
                },
                AlphaStop {
                    at: 1.0,
                    alpha: 0.25,
                    mid: 0.7,
                },
            ],
        );
        let v = to_json(&r);
        assert!(v["stops"][1].get("mid").is_none(), "½ left out");
        assert_eq!(from_json(&v), Some(r));
        // (as text and back)
        let back: Value = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(from_json(&back), Some(r));
        assert_eq!(from_json(&json!({"stops": []})), None);
    }

    #[test]
    fn presets_and_a_palette_make_gradients() {
        for (name, stops) in PRESETS {
            let r = preset(stops);
            assert_eq!(r.colours().len(), stops.len(), "{name}");
            assert!(r.opaque());
        }
        let r = from_palette(&[
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
        ])
        .unwrap();
        assert_eq!(r.colours()[1].at, 0.5);
        assert_eq!(from_palette(&[]), None);
    }
}
