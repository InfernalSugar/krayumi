//! Character palettes, as the current app's (`palettes.ts`, `PalettePanel.svelte`): a
//! project's named palettes of named colours (up to 32 × 64), each change an undo step (the
//! timeline's: they're kept in it); a palette from a model sheet's flat colours; and colour
//! harmonies (`harmony.ts`) for the colour panel, and shading tints (S20-T02).

use crate::state::State;

pub const MAX_PALETTES: usize = 32;
pub const MAX_COLOURS: usize = 64;
const NAME_MAX: usize = 40;

/// A palette: its name and its named colours.
pub type NamedPalette = (String, Vec<(String, [f32; 4])>);

fn clean(name: &str, fallback: &str) -> String {
    let n: String = name.trim().chars().take(NAME_MAX).collect();
    if n.is_empty() {
        fallback.to_string()
    } else {
        n
    }
}

/// The palette shown (`s.palette`, `s.palette_name`) is the one picked of `s.palettes`.
pub fn show(s: &mut State) {
    if s.palettes.is_empty() {
        s.palettes.push((s.palette_name.clone(), s.palette.clone()));
    }
    s.palette_at = s.palette_at.min(s.palettes.len() - 1);
    let (n, c) = s.palettes[s.palette_at].clone();
    s.palette_name = n;
    s.palette = c;
}

fn opaque(c: [f32; 4]) -> [f32; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    [q(c[0]), q(c[1]), q(c[2]), 1.0]
}

/// A palette action (the panel's, an `Action::Other` name). Whether `name` was one.
pub fn apply(s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Palette: ") else {
        return false;
    };
    if s.palettes.is_empty() {
        show(s);
    }
    let i = s.palette_at.min(s.palettes.len() - 1);
    let (cmd, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let j: usize = arg
        .split(' ')
        .next()
        .and_then(|a| a.parse().ok())
        .unwrap_or(usize::MAX);
    match cmd {
        // the colour painted with, added ("Colour n")
        "add" => {
            let p = &mut s.palettes[i].1;
            // (a colour that's already a swatch: that one picked, no copy, #1118)
            if let Some((name, _)) = p.iter().find(|x| x.1 == opaque(s.colour)) {
                s.colour_name = name.clone();
            } else if p.len() < MAX_COLOURS {
                let n = format!("Colour {}", p.len() + 1);
                p.push((n.clone(), opaque(s.colour)));
                s.colour_name = n;
            }
        }
        // the colour's shading tints, each named after it ("Skin shadow"), those not there
        "shades" => {
            let base = shade_base(&s.colour_name);
            let tints = shades(s);
            let p = &mut s.palettes[i].1;
            for (kind, c) in tints {
                if p.len() < MAX_COLOURS && !p.iter().any(|x| x.1 == opaque(c)) {
                    p.push((clean(&format!("{base} {kind}"), kind), opaque(c)));
                }
            }
        }
        // a colour made the one painted with
        "set" => {
            if let Some(c) = s.palettes[i].1.get_mut(j) {
                c.1 = opaque(s.colour);
                s.colour_name = c.0.clone();
            }
        }
        "remove" => {
            if j < s.palettes[i].1.len() {
                s.palettes[i].1.remove(j);
            }
        }
        // "rename j name"
        "rename" => {
            let new = arg.split_once(' ').map_or("", |x| x.1);
            if let Some(c) = s.palettes[i].1.get_mut(j) {
                let was = c.0.clone();
                c.0 = clean(new, &c.0);
                if s.colour_name == was {
                    s.colour_name = c.0.clone();
                }
            }
        }
        // a copy with the same colour names, to change into another lighting ("Night"):
        // shown, to change its colours (linked colours, S23-T02)
        "variant" => {
            if s.palettes.len() < MAX_PALETTES {
                let (n, c) = s.palettes[i].clone();
                let name = clean(&format!("{n} (variant)"), "Variant");
                s.palettes.push((name, c));
                s.palette_at = s.palettes.len() - 1;
            }
        }
        "rename-palette" => {
            let p = &mut s.palettes[i];
            p.0 = clean(arg, &p.0);
        }
        "new" => {
            if s.palettes.len() < MAX_PALETTES {
                let n = s.palettes.len() + 1;
                s.palettes
                    .push((clean(arg, &format!("Character {n}")), Vec::new()));
                s.palette_at = s.palettes.len() - 1;
            }
        }
        "delete" => {
            // (the last one goes empty rather than away: there's always one to show)
            if s.palettes.len() > 1 {
                s.palettes.remove(i);
                s.palette_at = i.saturating_sub(1);
            } else {
                s.palettes[0].1.clear();
            }
        }
        // a content pack's palette ("pack <id> <k>")
        "pack" => {
            if !add_pack(s, arg) {
                return true;
            }
        }
        // the palette shown, kept with the app's (every project has it)
        "to-app" => {
            let (n, c) = s.palettes[i].clone();
            if !add_app(
                s,
                &n,
                c.iter().map(|(cn, col)| (cn.clone(), rgb8(*col))).collect(),
            ) {
                return true;
            }
        }
        // an app palette copied into this project ("app-use k")
        "app-use" => {
            let Some((n, cols)) = s.settings.app_palettes.get(j).cloned() else {
                return true;
            };
            if s.palettes.len() >= MAX_PALETTES {
                return true;
            }
            let cs = cols
                .iter()
                .filter_map(|(cn, h)| {
                    crate::settings::parse_hex(h)
                        .map(|c| (clean(cn, "Colour"), [c[0], c[1], c[2], 1.0]))
                })
                .collect();
            s.palettes.push((clean(&n, "Palette"), cs));
            s.palette_at = s.palettes.len() - 1;
        }
        "app-remove" => {
            if j < s.settings.app_palettes.len() {
                s.settings.app_palettes.remove(j);
            }
            return true;
        }
        // another palette picked straight away (the Colour panel's earlier ones)
        "pick" => {
            if j < s.palettes.len() {
                s.palette_at = j;
            }
        }
        "next" | "previous" => {
            let n = s.palettes.len();
            s.palette_at = if cmd == "next" {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            };
        }
        _ => return false,
    }
    show(s);
    true
}

/// The palettes in the content packs this person can use: (action, menu label, pack's
/// name), in the packs' order. The action adds it to the project; the label is "Add
/// “name”", with the pack's name too when another pack has a palette of that name.
pub fn from_packs() -> Vec<(String, String, String)> {
    let mut all = Vec::new();
    for p in crate::packs::usable(packs::Kind::Palettes) {
        if let packs::Items::Palettes(list) = &p.items {
            for (k, pal) in list.iter().enumerate() {
                all.push((
                    format!("Palette: pack {} {k}", p.id),
                    pal.name.clone(),
                    p.name.clone(),
                ));
            }
        }
    }
    let twice = |n: &str| all.iter().filter(|x| x.1 == n).count() > 1;
    all.iter()
        .map(|(act, name, pack)| {
            let label = if twice(name) {
                format!("Add “{name}” ({pack})")
            } else {
                format!("Add “{name}”")
            };
            (act.clone(), label, pack.clone())
        })
        .collect()
}

/// A pack's palette added to the project, with its colours' names ("Palette: pack id k").
fn add_pack(s: &mut State, arg: &str) -> bool {
    let (id, k) = arg.rsplit_once(' ').unwrap_or((arg, ""));
    let Ok(k) = k.parse::<usize>() else {
        return false;
    };
    let Some(pack) = crate::packs::usable(packs::Kind::Palettes)
        .into_iter()
        .find(|p| p.id == id)
    else {
        return false;
    };
    let packs::Items::Palettes(list) = &pack.items else {
        return false;
    };
    let Some(pal) = list.get(k) else {
        return false;
    };
    if s.palettes.len() >= MAX_PALETTES {
        return false;
    }
    let cs = pal
        .colours
        .iter()
        .take(MAX_COLOURS)
        .map(|(n, c)| {
            let f = |v: u8| v as f32 / 255.0;
            (clean(n, "Colour"), [f(c[0]), f(c[1]), f(c[2]), 1.0])
        })
        .collect();
    s.palettes.push((clean(&pal.name, "Palette"), cs));
    s.palette_at = s.palettes.len() - 1;
    true
}

/// What keeping and importing are called (practice checks them).
pub const KEPT: &str = "Palette saved to the app";
pub const IMPORTED: &str = "Palette imported";

/// How many palettes the app keeps for every project.
pub const MAX_APP_PALETTES: usize = 32;

fn rgb8(c: [f32; 4]) -> [u8; 3] {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [b(c[0]), b(c[1]), b(c[2])]
}

/// A palette kept with the app (every project shows it); one of the same name is replaced.
/// False when there are too many.
pub fn add_app(s: &mut State, name: &str, colours: Vec<(String, [u8; 3])>) -> bool {
    let name = clean(name, "Palette");
    let cols: Vec<(String, String)> = colours
        .into_iter()
        .take(MAX_COLOURS)
        .map(|(n, c)| {
            (
                clean(&n, "Colour"),
                format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]),
            )
        })
        .collect();
    let app = &mut s.settings.app_palettes;
    if let Some(p) = app.iter_mut().find(|p| p.0 == name) {
        p.1 = cols;
        return true;
    }
    if app.len() >= MAX_APP_PALETTES {
        return false;
    }
    app.push((name, cols));
    true
}

/// The palette shown, as a file palette (for export).
pub fn shown_as_file(s: &State) -> crate::shell::palette_files::FilePalette {
    crate::shell::palette_files::FilePalette {
        name: s.palette_name.clone(),
        colours: s
            .palette
            .iter()
            .map(|(n, c)| (n.clone(), rgb8(*c)))
            .collect(),
    }
}

/// Palette files read into the app palettes: what to say.
pub fn import_files(s: &mut State, paths: &[std::path::PathBuf]) -> String {
    let mut names = Vec::new();
    let mut why = String::new();
    for p in paths {
        match crate::shell::palette_files::read(p) {
            Ok(list) => {
                for fp in list {
                    if add_app(s, &fp.name, fp.colours) {
                        names.push(clean(&fp.name, "Palette"));
                    } else {
                        why = format!("there are already {MAX_APP_PALETTES} app palettes");
                    }
                }
            }
            Err(e) => {
                why = format!(
                    "{}: {e}",
                    p.file_name().unwrap_or_default().to_string_lossy()
                )
            }
        }
    }
    match (names.len(), why.is_empty()) {
        (0, _) => format!("Couldn’t import the palette: {why}"),
        (1, true) => format!(
            "Imported “{}” into your app palettes: every project has it.",
            names[0]
        ),
        (n, true) => {
            format!("Imported {n} palettes into your app palettes: every project has them.")
        }
        (n, false) => format!("Imported {n} palettes; one couldn’t be: {why}"),
    }
}

/// A new palette of these colours (from a model sheet).
pub fn add_from(s: &mut State, name: &str, colours: &[[u8; 3]]) -> bool {
    if s.palettes.is_empty() {
        show(s);
    }
    if s.palettes.len() >= MAX_PALETTES || colours.is_empty() {
        return false;
    }
    let cs = colours
        .iter()
        .take(MAX_COLOURS)
        .enumerate()
        .map(|(k, c)| {
            (
                format!("Colour {}", k + 1),
                [
                    c[0] as f32 / 255.0,
                    c[1] as f32 / 255.0,
                    c[2] as f32 / 255.0,
                    1.0,
                ],
            )
        })
        .collect();
    s.palettes.push((clean(name, "Model sheet"), cs));
    s.palette_at = s.palettes.len() - 1;
    show(s);
    true
}

/// The flat colours of a picture (a model sheet), most used first: the paper (near white),
/// the lines (near black) and edges (unlike their neighbours) left out; close colours count
/// as one; colours covering less than `min_share` of the rest dropped. At most `max`.
pub fn flat_colours(rgba: &[u8], w: usize, h: usize, max: usize, min_share: f64) -> Vec<[u8; 3]> {
    let at = |x: usize, y: usize| (y * w + x) * 4;
    let near = |i: usize, j: usize| {
        (rgba[i] as i32 - rgba[j] as i32).abs()
            + (rgba[i + 1] as i32 - rgba[j + 1] as i32).abs()
            + (rgba[i + 2] as i32 - rgba[j + 2] as i32).abs()
            <= 24
    };
    // (in the order first seen, as a JS Map keeps them)
    let mut order: Vec<u32> = Vec::new();
    let mut sums: std::collections::HashMap<u32, [f64; 4]> = Default::default();
    let mut kept = 0u64;
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = at(x, y);
            if rgba[i + 3] < 128 {
                continue;
            }
            let (r, g, b) = (rgba[i], rgba[i + 1], rgba[i + 2]);
            let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
            if lo > 235 || hi < 45 {
                continue;
            }
            let like = [at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)]
                .iter()
                .filter(|&&j| near(i, j))
                .count();
            if like < 4 {
                continue;
            }
            let key = ((r as u32 >> 3) << 10) | ((g as u32 >> 3) << 5) | (b as u32 >> 3);
            let s = sums.entry(key).or_insert_with(|| {
                order.push(key);
                [0.0; 4]
            });
            s[0] += r as f64;
            s[1] += g as f64;
            s[2] += b as f64;
            s[3] += 1.0;
            kept += 1;
        }
    }
    if kept == 0 {
        return Vec::new();
    }
    let mut buckets: Vec<[f64; 4]> = order.iter().map(|k| sums[k]).collect();
    // (a stable sort, biggest first, as JS sorts)
    buckets.sort_by(|a, b| b[3].total_cmp(&a[3]));
    let mut used = vec![false; buckets.len()];
    let mut out: Vec<([u8; 3], f64)> = Vec::new();
    for a in 0..buckets.len() {
        if out.len() >= max {
            break;
        }
        if used[a] {
            continue;
        }
        let [r0, g0, b0, n0] = buckets[a];
        let c0 = [r0 / n0, g0 / n0, b0 / n0];
        let mut sum = [r0, g0, b0];
        let mut n = n0;
        for b in a + 1..buckets.len() {
            if used[b] {
                continue;
            }
            let [r, g, bl, k] = buckets[b];
            let d = ((r / k - c0[0]).powi(2) + (g / k - c0[1]).powi(2) + (bl / k - c0[2]).powi(2))
                .sqrt();
            if d > 28.0 {
                continue;
            }
            used[b] = true;
            sum[0] += r;
            sum[1] += g;
            sum[2] += bl;
            n += k;
        }
        if n / (kept as f64) < min_share {
            continue;
        }
        // (JS Math.round: halves up)
        let round = |v: f64| (v + 0.5).floor().clamp(0.0, 255.0) as u8;
        out.push(([round(sum[0] / n), round(sum[1] / n), round(sum[2] / n)], n));
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.into_iter().map(|c| c.0).collect()
}

/// How strong the Colour panel's shading tints are: (name, amount for `colour::shade`).
pub const SHADINGS: [(&str, f64); 3] = [("Soft", 0.6), ("Medium", 1.0), ("Strong", 1.4)];

/// The shading tints of the colour painted with: two shadows (light, deep) and two
/// highlights (`colour::shade`, in Oklab), at the panel's strength, each moved inside the
/// gamut mask when one is on. The same colour always gives the same tints.
pub fn shades(s: &State) -> [(&'static str, [f32; 4]); 4] {
    use crate::shell::panel::{hsv_to_rgb, rgb_to_hsv};
    let amount = SHADINGS[s.panel.shading.min(SHADINGS.len() - 1)].1;
    let base = [s.colour[0], s.colour[1], s.colour[2]].map(|v| v.clamp(0.0, 1.0) as f64);
    let [s1, s2] = colour::shade::shadow_tints(base, amount);
    let [h1, h2] = colour::shade::highlight_tints(base, amount);
    let fit = |c: [f64; 3]| {
        let c = [c[0] as f32, c[1] as f32, c[2] as f32, 1.0];
        match &s.gamut {
            Some(m) => {
                let [h, sat, v] = rgb_to_hsv(c);
                let (h, sat) = m.clamp_hs(h, sat);
                hsv_to_rgb(h, sat, v)
            }
            None => c,
        }
    };
    [
        ("deep shadow", fit(s2)),
        ("shadow", fit(s1)),
        ("light", fit(h1)),
        ("highlight", fit(h2)),
    ]
}

/// What a colour's shading tints are named after: its own name, or "Colour" for a code or
/// a picked one.
fn shade_base(name: &str) -> &str {
    let n = name.trim();
    if n.is_empty() || n.starts_with('#') || n == "Picked" {
        "Colour"
    } else {
        n
    }
}

/// The harmonies (id, name, hint), as the current app's `HARMONIES`.
pub const HARMONIES: [(&str, &str, &str); 5] = [
    (
        "complementary",
        "Complementary",
        "the opposite hue: strong contrast",
    ),
    ("analogous", "Analogous", "the neighbours: calm and natural"),
    ("triadic", "Triadic", "three hues evenly spaced: lively"),
    (
        "split",
        "Split",
        "the two hues beside the opposite: contrast, softer",
    ),
    (
        "shades",
        "Shades",
        "the same hue lighter and darker: for shading",
    ),
];

fn to_hsv(c: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let mut h = 0.0;
    if d != 0.0 {
        h = if max == r {
            ((g - b) / d) % 6.0
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
    }
    [
        (h * 60.0 + 360.0) % 360.0,
        if max != 0.0 { d / max } else { 0.0 },
        max,
    ]
}

fn to_rgb(h: f64, s: f64, v: f64) -> [u8; 3] {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [r, g, b].map(|u| ((u + m) * 255.0 + 0.5).floor() as u8)
}

/// The colour first, then the colours that go with it (no repeats).
pub fn harmony(c: [u8; 3], kind: &str) -> Vec<[u8; 3]> {
    let [h, s, v] = to_hsv(c);
    let hue = |dh: f64| to_rgb(h + dh, s, v);
    let more = match kind {
        "complementary" => vec![hue(180.0)],
        "analogous" => vec![hue(-30.0), hue(30.0)],
        "triadic" => vec![hue(120.0), hue(240.0)],
        "split" => vec![hue(150.0), hue(210.0)],
        _ => vec![
            to_rgb(h, s * 0.35, (v + (1.0 - v) * 0.7).min(1.0)),
            to_rgb(h, s * 0.7, (v + (1.0 - v) * 0.35).min(1.0)),
            to_rgb(h, (s * 1.05).min(1.0), v * 0.65),
            to_rgb(h, (s * 1.1).min(1.0), v * 0.35),
        ],
    };
    let mut out = vec![c];
    for m in more {
        if !out.contains(&m) {
            out.push(m);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// S20-T02: a skin tone's shading tints, always the same; kept in the palette named
    /// after it; inside a gamut mask when one is on.
    #[test]
    fn shading_tints_for_the_colour_and_into_the_palette() {
        let mut s = State::demo();
        let skin = [242.0 / 255.0, 201.0 / 255.0, 168.0 / 255.0, 1.0];
        s.colour = skin;
        s.colour_name = "Skin".into();
        let t = shades(&s);
        assert_eq!(t, shades(&s), "the same colour, the same tints");
        let names: Vec<&str> = t.iter().map(|x| x.0).collect();
        assert_eq!(names, ["deep shadow", "shadow", "light", "highlight"]);
        let byte = |c: [f32; 4]| [c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8);
        assert_eq!(byte(t[1].1), [205, 145, 154], "a pinkish shadow, not grey");
        // stronger: darker
        s.panel.shading = 2;
        assert!(byte(shades(&s)[1].1)[1] < 145);
        s.panel.shading = 1;
        // kept in the palette, named after the colour, once
        show(&mut s);
        let n = s.palette.len();
        assert!(apply(&mut s, "Palette: shades"));
        assert_eq!(s.palette.len(), n + 4);
        assert_eq!(s.palette[n + 1].0, "Skin shadow");
        assert!(apply(&mut s, "Palette: shades"));
        assert_eq!(s.palette.len(), n + 4, "not twice");
        // a code's tints are the colour's
        s.colour_name = "#F2C9A8".into();
        assert_eq!(shade_base(&s.colour_name), "Colour");
        // a gamut mask: every tint inside it
        s.gamut = crate::shell::gamut::preset("complementary");
        let m = s.gamut.clone().unwrap();
        for (_, c) in shades(&s) {
            let [h, sat, _] = crate::shell::panel::rgb_to_hsv(c);
            let (h2, s2) = m.clamp_hs(h, sat);
            assert!((h2 - h).abs() < 1.0 && (s2 - sat).abs() < 0.02, "{c:?}");
        }
    }

    #[test]
    fn harmonies_as_the_current_app() {
        // (harmony.test.ts)
        let hx = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let h = |c, k| harmony(c, k).into_iter().map(hx).collect::<Vec<_>>();
        assert_eq!(h([255, 0, 0], "complementary"), ["#ff0000", "#00ffff"]);
        assert_eq!(h([255, 0, 0], "triadic"), ["#ff0000", "#00ff00", "#0000ff"]);
        assert_eq!(
            h([255, 0, 0], "analogous"),
            ["#ff0000", "#ff0080", "#ff8000"]
        );
        assert_eq!(h([128, 128, 128], "complementary"), ["#808080"]);
        assert_eq!(h([255, 0, 0], "shades").len(), 5);
    }

    #[test]
    fn edits_and_limits() {
        let mut s = State::demo();
        s.palettes.clear();
        show(&mut s);
        let n = s.palette.len();
        s.colour = [0.1, 0.2, 0.3, 1.0];
        assert!(apply(&mut s, "Palette: add"));
        assert_eq!(s.palette.len(), n + 1);
        // (again, the same colour: no copy, #1118)
        assert!(apply(&mut s, "Palette: add"));
        assert_eq!(
            s.palette.len(),
            n + 1,
            "a colour already there isn't copied"
        );
        assert_eq!(s.palette[n].0, format!("Colour {}", n + 1));
        assert!(apply(&mut s, &format!("Palette: rename {n} Skin shadow")));
        assert_eq!(s.palette[n].0, "Skin shadow");
        s.colour = [1.0, 0.0, 0.0, 1.0];
        assert!(apply(&mut s, &format!("Palette: set {n}")));
        assert_eq!(s.palette[n].1, [1.0, 0.0, 0.0, 1.0]);
        assert!(apply(&mut s, &format!("Palette: remove {n}")));
        assert_eq!(s.palette.len(), n);
        assert!(apply(&mut s, "Palette: new Hero"));
        assert_eq!(
            (s.palette_name.as_str(), s.palette.len(), s.palette_at),
            ("Hero", 0, 1)
        );
        assert!(apply(&mut s, "Palette: next"));
        assert_eq!(s.palette_at, 0);
        assert!(apply(&mut s, "Palette: previous"));
        assert!(apply(&mut s, "Palette: rename-palette   "));
        assert_eq!(s.palette_name, "Hero", "an empty name changes nothing");
        assert!(apply(&mut s, "Palette: delete"));
        assert_eq!(s.palettes.len(), 1);
        for _ in 0..40 {
            apply(&mut s, "Palette: new");
        }
        assert_eq!(s.palettes.len(), MAX_PALETTES);
        assert!(!apply(&mut s, "Palette: nothing"));
    }

    #[test]
    fn a_content_packs_palette_is_added_with_its_colours_names() {
        let mut s = State::demo();
        show(&mut s);
        let before = s.palettes.len();
        let list = from_packs();
        let (act, name, pack) = list
            .iter()
            .find(|(_, n, p)| n.starts_with("Add “Skin tones”") && p == "Basic palettes")
            .expect("the free Basic palettes pack")
            .clone();
        assert!(apply(&mut s, &act));
        assert_eq!(s.palettes.len(), before + 1);
        assert!(name.starts_with("Add “Skin tones”"));
        assert_eq!(
            (s.palette_name.as_str(), pack.as_str()),
            ("Skin tones", "Basic palettes")
        );
        assert_eq!(s.palette[0].0, "Porcelain");
        assert_eq!(s.palette.len(), 8);
        // a pack or palette that isn't there: nothing added
        assert!(apply(&mut s, "Palette: pack no-such-pack 0"));
        assert!(apply(&mut s, "Palette: pack basic-palettes 99"));
        assert_eq!(s.palettes.len(), before + 1);
    }

    #[test]
    fn flat_colours_leave_out_paper_lines_and_edges() {
        // a 40×20 sheet: white paper, a red half and a blue half, a black line between
        let (w, h) = (40, 20);
        let mut px = vec![255u8; w * h * 4];
        for y in 2..18 {
            for x in 2..38 {
                let c: [u8; 3] = if x < 19 {
                    [200, 40, 40]
                } else if x > 20 {
                    [40, 60, 200]
                } else {
                    [0, 0, 0]
                };
                px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&c);
            }
        }
        let c = flat_colours(&px, w, h, 12, 0.004);
        assert_eq!(c.len(), 2, "{c:?}");
        assert!(c.contains(&[200, 40, 40]) && c.contains(&[40, 60, 200]));
    }
}

#[cfg(test)]
mod app_tests {
    use super::*;

    /// Palette files go into the app palettes (one of the same name replaced); the shown
    /// palette can be kept there, an app palette copied into the project, and taken out.
    #[test]
    fn app_palettes_from_files_and_from_the_project() {
        let d = std::env::temp_dir().join(format!("krayumi-app-palettes-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let gpl = d.join("Sunset.gpl");
        std::fs::write(
            &gpl,
            "GIMP Palette\nName: Sunset\n255 100 0 Orange\n40 0 90 Night\n",
        )
        .unwrap();
        let bad = d.join("notes.gpl");
        std::fs::write(&bad, "hello").unwrap();
        let mut s = State::demo();
        s.settings.app_palettes.clear();
        let said = import_files(&mut s, std::slice::from_ref(&gpl));
        assert!(said.contains("“Sunset”"), "{said}");
        assert_eq!(s.settings.app_palettes.len(), 1);
        assert_eq!(
            s.settings.app_palettes[0].1[0],
            ("Orange".to_string(), "#ff6400".to_string())
        );
        // again: replaced, not doubled
        import_files(&mut s, std::slice::from_ref(&gpl));
        assert_eq!(s.settings.app_palettes.len(), 1);
        assert!(import_files(&mut s, &[bad]).starts_with("Couldn’t import"));
        // the shown palette kept for every project
        let shown = s.palette_name.clone();
        assert!(apply(&mut s, "Palette: to-app"));
        assert_eq!(s.settings.app_palettes.len(), 2);
        assert_eq!(s.settings.app_palettes[1].0, shown);
        // Sunset copied into the project
        let n = s.palettes.len();
        assert!(apply(&mut s, "Palette: app-use 0"));
        assert_eq!(s.palettes.len(), n + 1);
        assert_eq!(s.palette_name, "Sunset");
        assert_eq!(s.palette[1].0, "Night");
        assert!(apply(&mut s, "Palette: app-remove 0"));
        assert_eq!(s.settings.app_palettes.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
