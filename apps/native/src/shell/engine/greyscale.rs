//! Greyscale projects (S14-T19): paint the values in grey, then colour them (grisaille).
//!
//! A project's setting. While it's on:
//!
//! - the Colour tab shows a **value strip** (0–100 % lightness, with a number to type) and
//!   value swatches (5 or 9 steps) in place of the field or wheel;
//! - **every colour that comes in is its grey**: picked, eyedropped, from a palette or the
//!   mixer, the second colour, a brush's own colour changes, a pasted or imported picture.
//!   The grey is as light as the colour *looks*: its luminance (the same CIE L*), not the
//!   RGB average, so a green comes out far lighter than a blue;
//! - a **Greyscale** badge by the project's name says so.
//!
//! Kept with the project (`extra.greyscale` in `.ppstudio`) and in Live collaboration's timeline,
//! so everyone paints in greys. Pixels stay RGBA: no new pixel format.
//!
//! Turning it on for a project with colour asks first: convert the picture to greys (one
//! undo step), or keep it and paint grey from now on. Turning it off lets new paint be
//! coloured; what was painted stays grey.
//!
//! **Start colouring** is the grisaille's second half: the mode goes off and a **Colour**
//! layer (Color blend) goes on top. Color blend keeps the lightness under it and only adds
//! hue and saturation, so the Grayscale view (Ctrl+Y, which shows the same lightness)
//! looks the same before and after. A start can come with a **colour map**: a gradient map
//! over the values whose colours are each exactly as light as the grey they replace, so the
//! whole study takes colour in one step and its values stay right.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Engine;
use crate::state::State;

/// The project's greyscale setting.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Greyscale {
    pub on: bool,
    /// the value swatches: 5 or 9 steps from black to white
    pub steps: u8,
}

impl Default for Greyscale {
    fn default() -> Self {
        Greyscale {
            on: false,
            steps: 9,
        }
    }
}

/// The switch turned on: on at once for a grey picture; for one with colour, Project
/// settings asks first (convert it, or keep it).
pub const TURN_ON: &str = "Greyscale: turn on";
/// Turned on, the picture kept as it is (grey from now on).
pub const ON: &str = "Greyscale: on";
/// Turned on, the picture made grey first (one undo step).
pub const CONVERT: &str = "Greyscale: convert the picture";
pub const OFF: &str = "Greyscale: off";
/// `Greyscale: steps <5|9>`
pub const STEPS: &str = "Greyscale: steps ";
/// Greyscale off, a Colour layer over the values.
pub const START: &str = "Start colouring";
/// `Start colouring: <map id>`: the same, with a colour map under the Colour layer.
pub const START_WITH: &str = "Start colouring: ";
/// What the colour layer and the colour map are called.
pub const COLOUR_LAYER: &str = "Colour";
pub const MAP_LAYER: &str = "Colour map";

/// The colour maps "Start colouring" offers (id, name, its colours from dark to light).
/// Each is made as light as the values it replaces ([`map_stops`]), so only the hue is
/// theirs.
pub const MAPS: [(&str, &str, &[&str]); 4] = [
    (
        "warm-cool",
        "Warm light, cool shadow",
        &["#1d2a6b", "#3d5a9e", "#9a8f86", "#e0a060", "#ffd9a0"],
    ),
    (
        "skin",
        "Skin",
        &["#4a1f1a", "#8a4636", "#c47a5e", "#e8a888", "#ffe0cc"],
    ),
    (
        "foliage",
        "Foliage",
        &["#0e2a22", "#1f5a3a", "#4f8a3a", "#a6c060", "#f0f0b0"],
    ),
    (
        "sunset",
        "Sunset",
        &["#2a1240", "#7a2a6a", "#d0504a", "#f09a40", "#ffe08a"],
    ),
];
/// The map made from the project's palette (its colours, darkest to lightest).
pub const PALETTE_MAP: &str = "palette";

fn to_linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// A colour's (sRGB, 0–1) grey: as light as it looks (its luminance, so its CIE L*).
pub fn grey_of(c: [f32; 3]) -> f32 {
    let y = 0.2126 * to_linear(c[0]) + 0.7152 * to_linear(c[1]) + 0.0722 * to_linear(c[2]);
    to_srgb(y)
}

/// A colour (sRGB, 0–1, with its alpha) as its grey.
pub fn grey(c: [f32; 4]) -> [f32; 4] {
    if c[0] == c[1] && c[1] == c[2] {
        return c;
    }
    let g = grey_of([c[0], c[1], c[2]]);
    [g, g, g, c[3]]
}

/// The grey with lightness `l` (CIE L*, 0–1 for 0–100): what the value strip picks.
pub fn grey_at_lightness(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0) * 100.0;
    let fy = (l + 16.0) / 116.0;
    let y = if l > 8.0 { fy * fy * fy } else { l / 903.3 };
    to_srgb(y)
}

/// A grey's (sRGB, 0–1) lightness (CIE L*, 0–1 for 0–100): what the value strip shows.
pub fn lightness_of(g: f32) -> f32 {
    let y = to_linear(g);
    let l = if y > 0.008_856 {
        116.0 * y.cbrt() - 16.0
    } else {
        903.3 * y
    };
    (l / 100.0).clamp(0.0, 1.0)
}

/// Straight RGBA8 pixels (a paste, an import) made grey, in place.
pub fn grey_rgba8(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        if p[0] == p[1] && p[1] == p[2] {
            continue;
        }
        let g = grey_of([p[0], p[1], p[2]].map(|v| v as f32 / 255.0));
        let b = (g * 255.0).round() as u8;
        p[..3].copy_from_slice(&[b, b, b]);
    }
}

/// A colour (sRGB, 8 bits) as its grey.
pub fn grey_rgb8(c: [u8; 3]) -> [u8; 3] {
    let mut p = [c[0], c[1], c[2], 255];
    grey_rgba8(&mut p);
    [p[0], p[1], p[2]]
}

/// The value swatches: `steps` greys, evenly apart in lightness, black to white.
pub fn value_steps(steps: u8) -> Vec<f32> {
    let n = steps.max(2) as usize;
    (0..n)
        .map(|i| grey_at_lightness(i as f32 / (n - 1) as f32))
        .collect()
}

/// While it's on, the colours painted with are greys (whatever set them since: a pick, the
/// eyedropper, a palette, the mixer). Returns whether one changed.
pub fn enforce(s: &mut State) -> bool {
    if !s.grey.on {
        return false;
    }
    let mut changed = false;
    // (colorize's background hint is a marker, not a colour painted with)
    let hint = brush::colorize::BACKGROUND_HINT.map(|v| v as f32 / 255.0);
    if s.colour[..3] == hint[..] {
        return false;
    }
    let g = grey(s.colour);
    if g != s.colour {
        s.colour = g;
        s.colour_name = crate::shell::panel::hex_name(g);
        changed = true;
    }
    let g2 = grey(s.colour2);
    if g2 != s.colour2 {
        s.colour2 = g2;
        changed = true;
    }
    changed
}

/// The lightness the Color blend keeps (and the Grayscale view shows): sRGB-weighted, as
/// the blend modes' spec has it.
fn blend_lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

/// `c` made exactly as light as `l` (by [`blend_lum`]), its hue kept as far as it goes (the
/// blend modes' SetLum and ClipColor).
pub fn with_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - blend_lum(c);
    let c = c.map(|v| v + d);
    let l = blend_lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut c = c;
    if n < 0.0 && l - n > 1e-6 {
        c = c.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 && x - l > 1e-6 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    c.map(|v| v.clamp(0.0, 1.0))
}

/// A colour map's stops (where 0–1, `#rrggbb`): `colours` (dark to light) spread along it,
/// each made as light as the grey at its place, so the map changes the hue and never the
/// value. Nine stops: the map in between is a straight blend, as light as its place too.
pub fn map_stops(colours: &[[f32; 3]]) -> Vec<(f32, String)> {
    let n = 9;
    (0..n)
        .map(|i| {
            let at = i as f32 / (n - 1) as f32;
            let c = match colours.len() {
                0 => [at; 3],
                1 => colours[0],
                k => {
                    let f = at * (k - 1) as f32;
                    let j = (f.floor() as usize).min(k - 2);
                    let t = f - j as f32;
                    let (a, b) = (colours[j], colours[j + 1]);
                    [0, 1, 2].map(|q| a[q] + (b[q] - a[q]) * t)
                }
            };
            let c = with_lum(c, at);
            (at, crate::shell::panel::hex_name([c[0], c[1], c[2], 1.0]))
        })
        .collect()
}

/// The colours of the map `id` (of [`MAPS`], or [`PALETTE_MAP`]: the palette's, darkest
/// first), if it's one.
pub fn map_colours(s: &State, id: &str) -> Option<Vec<[f32; 3]>> {
    if id == PALETTE_MAP {
        let mut c: Vec<[f32; 3]> = s.palette.iter().map(|(_, c)| [c[0], c[1], c[2]]).collect();
        if c.is_empty() {
            return None;
        }
        c.sort_by(|a, b| blend_lum(*a).total_cmp(&blend_lum(*b)));
        return Some(c);
    }
    let (_, _, hexes) = MAPS.iter().find(|m| m.0 == id)?;
    Some(
        hexes
            .iter()
            .filter_map(|h| crate::settings::parse_hex(h))
            .collect(),
    )
}

/// Whether anything painted has colour (so turning greyscale on asks first): the drawings
/// shown, a pixel in 64 (enough to see a coloured picture; a grey one says no).
pub fn has_colour(e: &Engine) -> bool {
    let tol = 4u8;
    e.painter.layers().iter().any(|l| {
        if l.props.adjust.is_some() {
            return false;
        }
        let px = e.painter.layer_rgba(l.id);
        // (not the faint edges of strokes: their colour is noise)
        px.as_chunks::<4>()
            .0
            .iter()
            .step_by(64)
            .any(|p| p[3] >= 32 && (p[0].abs_diff(p[1]) > tol || p[1].abs_diff(p[2]) > tol))
    })
}

/// The project's actions. Returns whether it was one of them.
pub fn apply(e: &mut Engine, s: &mut State, a: &str) -> bool {
    match a {
        TURN_ON => {
            if s.grey.on {
                return true;
            }
            if has_colour(e) {
                s.dialogs.project.grey_ask = true;
                return true;
            }
            return apply(e, s, ON);
        }
        ON => {
            s.dialogs.project.grey_ask = false;
            if !s.grey.on {
                s.grey.on = true;
                s.project.unsaved = true;
            }
            enforce(s);
            s.project.note = "Greyscale: you paint in greys from now on.".into();
        }
        CONVERT => {
            s.dialogs.project.grey_ask = false;
            let kept: Vec<u32> = e.frames.store.drawings.keys().copied().collect();
            super::frames::load_drawings(e, &kept);
            let n = e.painter.grey_all();
            if n > 0 {
                super::frames::history::record(e, s, true);
                s.tooling.history_done += 1;
            }
            s.grey.on = true;
            s.project.unsaved = true;
            enforce(s);
            s.project.note = match n {
                0 => "Greyscale: the picture was grey already.".into(),
                _ => {
                    "Greyscale: the picture is in greys now (Undo brings its colours back).".into()
                }
            };
        }
        OFF => {
            if s.grey.on {
                s.grey.on = false;
                s.project.unsaved = true;
                s.project.note = "Greyscale off: new paint can be coloured again.".into();
            }
        }
        x if x.starts_with(STEPS) => {
            let k: u8 = x[STEPS.len()..].trim().parse().unwrap_or(9);
            let k = if k <= 5 { 5 } else { 9 };
            if s.grey.steps != k {
                s.grey.steps = k;
                s.project.unsaved = true;
            }
        }
        START => start_colouring(e, s, None),
        x if x.starts_with(START_WITH) => {
            let id = x[START_WITH.len()..].trim();
            let Some(cols) = map_colours(s, id) else {
                return true;
            };
            start_colouring(e, s, Some(cols));
        }
        _ => return false,
    }
    true
}

/// Greyscale off, and over the values (above every layer): a colour map if one's given,
/// then the Colour layer (Color blend), made the one painted on. One undo step.
fn start_colouring(e: &mut Engine, s: &mut State, map: Option<Vec<[f32; 3]>>) {
    use super::tools::colour;
    super::tools::apply(
        e,
        s,
        &crate::state::Action::Other("Transform: commit".into()),
    );
    let depth = e.painter.undo_depth();
    if let Some(top) = e.painter.layers().last().map(|l| l.id) {
        colour::activate(e, s, top);
    }
    if let Some(cols) = map {
        let stops = map_stops(&cols);
        let spec = serde_json::json!({
            "hue": 0.0, "saturation": 0.0, "brightness": 0.0, "contrast": 0.0,
            "map": stops.iter().map(|(at, c)| serde_json::json!({"at": at, "color": c}))
                .collect::<Vec<_>>(),
        })
        .to_string();
        let adj = super::files::spec::colour_adjust(&spec);
        let id = e.painter.add_adjustment_layer(MAP_LAYER, adj, &spec);
        if id == 0 {
            s.project.note = "No more layers can be added.".into();
            return;
        }
        super::frames::sync(e, s);
        // (the Colour layer goes over it)
        colour::activate(e, s, id);
    }
    let n = e.painter.layers().len() + 1;
    let id = e.painter.add_layer(&format!("Layer {n}"));
    if id == 0 {
        s.project.note = "No more layers can be added.".into();
        return;
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.name = COLOUR_LAYER.into();
        p.blend = brush::Blend::Color;
        e.painter.set_layer_props(id, p, true);
    }
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    super::frames::sync(e, s);
    colour::activate(e, s, id);
    s.grey.on = false;
    s.project.unsaved = true;
    s.tooling.history_done += 1;
    s.project.note =
        "Colour layer added: paint any colour on it, the values underneath stay as they are."
            .into();
}

/// The setting as the file keeps it (`extra.greyscale`); None when off and as usual.
pub fn to_json(g: &Greyscale) -> Option<Value> {
    (*g != Greyscale::default())
        .then(|| serde_json::to_value(g).ok())
        .flatten()
}

pub fn from_json(v: Option<&Value>) -> Greyscale {
    let mut g: Greyscale = v
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    g.steps = if g.steps <= 5 { 5 } else { 9 };
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greys_are_as_light_as_the_colours_look() {
        // pure green looks far lighter than pure blue: not the average (both 1/3)
        let g = grey_of([0.0, 1.0, 0.0]);
        let b = grey_of([0.0, 0.0, 1.0]);
        assert!(g > 0.85 && b < 0.4, "{g} {b}");
        // a grey stays itself, and black and white
        assert_eq!(grey([0.4, 0.4, 0.4, 1.0]), [0.4, 0.4, 0.4, 1.0]);
        assert!((grey_of([1.0; 3]) - 1.0).abs() < 1e-5);
        // L* 50 is middle grey (#777777), and back
        let mid = grey_at_lightness(0.5);
        assert!((mid * 255.0 - 119.0).abs() < 1.5, "{}", mid * 255.0);
        assert!((lightness_of(mid) - 0.5).abs() < 1e-3);
        // its CIE L* is the colour's
        let c = [0.8, 0.3, 0.1];
        let l = lightness_of(grey_of(c));
        let y = 0.2126 * to_linear(c[0]) + 0.7152 * to_linear(c[1]) + 0.0722 * to_linear(c[2]);
        assert!((l * 100.0 - (116.0 * y.cbrt() - 16.0)).abs() < 0.05);
    }

    #[test]
    fn pasted_pixels_go_grey_and_keep_their_see_through() {
        let mut px = vec![255, 0, 0, 128, 10, 10, 10, 255];
        grey_rgba8(&mut px);
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
        assert_eq!(px[3], 128);
        assert_eq!(&px[4..], &[10, 10, 10, 255]);
    }

    #[test]
    fn value_steps_go_black_to_white_evenly_in_lightness() {
        let v = value_steps(5);
        assert_eq!(v.len(), 5);
        assert!(v[0] < 1e-4 && (v[4] - 1.0).abs() < 1e-4);
        for (i, g) in v.iter().enumerate() {
            assert!((lightness_of(*g) - i as f32 / 4.0).abs() < 1e-3);
        }
        assert_eq!(value_steps(9).len(), 9);
    }

    #[test]
    fn a_colour_map_changes_the_hue_and_never_the_value() {
        for (id, _, _) in MAPS {
            let mut s = State::demo();
            s.grey.on = true;
            let cols = map_colours(&s, id).unwrap();
            for (at, hex) in map_stops(&cols) {
                let c = crate::settings::parse_hex(&hex).unwrap();
                // as light as the grey it replaces (a grey's lum is itself), to 8 bits
                assert!((blend_lum(c) - at).abs() < 1.5 / 255.0, "{id} {at} {hex}");
            }
        }
        // and the Color blend's SetLum keeps a colour's lum
        let c = with_lum([0.9, 0.2, 0.1], 0.35);
        assert!((blend_lum(c) - 0.35).abs() < 1e-4);
        let c = with_lum([0.1, 0.9, 0.9], 0.95);
        assert!((blend_lum(c) - 0.95).abs() < 1e-4);
    }

    #[test]
    fn the_flag_is_kept_only_when_set() {
        assert_eq!(to_json(&Greyscale::default()), None);
        let g = Greyscale { on: true, steps: 5 };
        assert_eq!(from_json(to_json(&g).as_ref()), g);
        assert_eq!(
            from_json(Some(&serde_json::json!({"on": true, "steps": 7}))).steps,
            9
        );
    }

    #[test]
    fn colours_coming_in_are_made_grey_only_while_it_is_on() {
        let mut s = State::demo();
        s.colour = [1.0, 0.0, 0.0, 1.0];
        assert!(!enforce(&mut s));
        assert_eq!(s.colour, [1.0, 0.0, 0.0, 1.0]);
        s.grey.on = true;
        s.colour2 = [0.0, 0.0, 1.0, 1.0];
        assert!(enforce(&mut s));
        assert_eq!(s.colour[0], s.colour[1]);
        assert_eq!(s.colour2[1], s.colour2[2]);
        assert_eq!(s.colour_name, crate::shell::panel::hex_name(s.colour));
    }
}
