//! Light sources (Guides › Light sources…): shading put on the drawing from one light, the
//! way an artist shades flat colours.
//!
//! - **The areas** ([`regions`]) are read from the drawing as it shows: each run of one
//!   flat colour is an area, and the line art splits areas of one colour into shapes of
//!   their own (or, with Line art off, is ignored: the colour each side runs through it).
//!   An area touching three sides of the canvas is the background: left alone. Specks
//!   (and the lines between areas) join the area beside them, so the shading runs under
//!   the lines with no gaps.
//! - **The light** is a ball (placed: each place lit from where it is, places further away
//!   in more shadow) or the sun (one direction everywhere, from the canvas's middle towards
//!   it). Its handle on the canvas drags it; its strength makes the shadows smaller and the
//!   highlight bigger.
//! - **The shading** ([`field`]): in each area, how far a place is from the area's edge,
//!   looking away from the light (the shadow side) and towards it (the highlight side), as
//!   a share of the area's own thickness. So every area, big or small, gets a shadow along
//!   its far edge in proportion: a crescent on a ball, a band down an arm.
//!   - **Smooth**: one shadow, its edge as soft as asked, and a highlight.
//!   - **Cel**: up to four hard-edged tones, each its own size, colour and strength, and a
//!     hard highlight.
//!   - A tint over everything (evening, night), and Reverse (shadow towards the light:
//!     backlight looks).
//! - **Presets** ([`presets`]): ready looks, and your own (saved in the settings).
//! - **The preview** ([`shade`]) is a light map multiplied into the canvas on screen only.
//! - **Build** paints it in as layers to paint over, on top: Light: tint (Multiply), one
//!   Light: shadow layer a tone (Multiply, each tone's strength as the layer's opacity) and
//!   Light: highlight (Screen), for the frame on show. One undo step.
//! - **The pose mannequin** is lit by the same lights ([`camera_lamps`]).
//!
//! Actions (`Action::Other`): [`OPEN`], `Light sources: close`, `… show on|off`,
//! `… move <i> <x> <y>`, `… colour [<i>] #rrggbb` (the light's, and the highlight's),
//! `… strength [<i>] <0–2>`, `… light ball|sun`, `… style smooth|cel`,
//! `… tone <k> size|opacity <0–1>`, `… tone <k> colour #rrggbb`, `… tone add`,
//! `… tone remove <k>`, `… blur <0–1>`, `… highlight <0–1>`, `… highlight-opacity <0–1>`,
//! `… tint #rrggbb|none`, `… tint-amount <0–1>`, `… lines on|off`, `… line-strength <0–1>`,
//! `… reverse on|off`, `… preset <name>`, `… save`, `… forget <name>`, `… preview <0–1>`,
//! `… edit tone <k>|light|tint`, `… tab <0–2>`, `… build`.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use rayon::prelude::*;

use super::Engine;
use super::mannequin::render::LampLight;
use super::tools::guides::{LightPreset, Lighting, MOST_TONES, new_lamp, tone};
use crate::state::State;

pub const OPEN: &str = "Light sources…";
pub const PREFIX: &str = "Light sources: ";
pub const CLOSE: &str = "Light sources: close";
/// (spelt out: practice checks look for them)
pub const BUILD: &str = "Light sources: build";
pub const SAVE: &str = "Light sources: save";
/// The built layers' names (the second tone's shadow is "Light: shadow 2", and so on).
pub const SHADOW_LAYER: &str = "Light: shadow";
pub const HIGHLIGHT_LAYER: &str = "Light: highlight";
pub const TINT_LAYER: &str = "Light: tint";
/// The light map's longer side (px): the areas are read and shaded at this size for the
/// preview (enlarged smoothly on screen).
pub const MAP_SIDE: u32 = 1024;
/// Build's: finer, and enlarged to the canvas with the edges worked out again there.
pub const WORK_SIDE: u32 = 1280;
/// How long the pen must rest before the areas are read again after a change.
const SETTLE: Duration = Duration::from_millis(350);

/// Which colour the card's swatches change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Editing {
    /// a shadow tone's
    Tone(usize),
    /// the light's (and the highlight's)
    #[default]
    Light,
    /// the tint's
    Tint,
}

/// The card's state ([`State::light_guide`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LightGuideUi {
    /// the tab shown: 0 Light, 1 Shadows, 2 More
    pub tab: usize,
    pub editing: Editing,
    pub note: String,
}

/// The light map over the canvas ([`State::light_map`]): straight RGBA, `w` × `h`, the
/// canvas's shape. Each colour is how much light falls there, halved (128: as it is,
/// darker below, brighter above); alpha: where the drawing's areas are.
#[derive(Debug, Clone, PartialEq)]
pub struct LightMap {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// The drawing's areas, read at a smaller size.
#[derive(Debug, Clone, Default)]
pub struct Regions {
    pub w: usize,
    pub h: usize,
    /// canvas pixels per pixel here
    pub scale: f32,
    /// each pixel's area (0: none, the background or nothing drawn)
    pub label: Vec<u32>,
    /// each area's thickness: the furthest any of its pixels is from its edge (pixels here)
    pub thick: Vec<f32>,
}

/// How far each place is from its area's edge, looking away from the light (`away`) and
/// towards it (`toward`), as a share of the area's thickness, the light's strength and
/// distance taken in: the shadow tones and the highlight are thresholds on these.
#[derive(Debug, Clone, Default)]
pub struct Field {
    pub away: Vec<f32>,
    pub toward: Vec<f32>,
}

/// Away from every area: never shaded.
const FAR: f32 = 9.0;

/// What the areas were read for: the painter's edits, the frame, the canvas's size, how
/// many layers show, and the line art settings.
type Key = (u64, u64, u32, u32, u64, bool, u32);

/// The engine's side: the areas read, the key they were read for, a read under way.
#[derive(Default)]
pub struct Cache {
    regions: Option<Arc<Regions>>,
    key: Option<Key>,
    reading: Option<Receiver<Regions>>,
    /// the key being read, and when it was asked
    asked: Option<(Key, Instant)>,
    /// what the map was last shaded with
    shaded: Option<(Lighting, usize)>,
    read_n: usize,
}

/// A colour "#rrggbb" as 0–1 numbers (white if it isn't one).
pub fn rgb(hex: &str) -> [f32; 3] {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return [1.0; 3];
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map_or(1.0, |v| v as f32 / 255.0);
    [c(0), c(2), c(4)]
}

/// 0–1 numbers as "#rrggbb".
pub fn hex(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// Whether `c` is a colour "#rrggbb".
fn is_hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|d| d.is_ascii_hexdigit())
}

/// Ready-made light colours: (name, colour).
pub const COLOURS: [(&str, &str); 8] = [
    ("Daylight", "#ffffff"),
    ("Warm sun", "#fff2d6"),
    ("Sunset", "#ffb36b"),
    ("Candle", "#ff8a3d"),
    ("Sky", "#9cc8ff"),
    ("Moon", "#b9c3ff"),
    ("Neon pink", "#ff4fd2"),
    ("Toxic green", "#7dff6a"),
];

/// Ready-made shadow (and tint) colours: (name, colour). Shadows are rarely grey: cool
/// violets and blues, or warm browns under warm light.
pub const SHADOW_COLOURS: [(&str, &str); 8] = [
    ("Violet", "#6a5a8c"),
    ("Dusk blue", "#4f5f96"),
    ("Night", "#26305e"),
    ("Warm brown", "#8a5f55"),
    ("Rose", "#9a5a78"),
    ("Teal", "#3f6f78"),
    ("Grey", "#7a7a80"),
    ("Ink", "#1b1622"),
];

/// A ready look: its name, what it's for, the look, the light's colour.
pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub look: Lighting,
    pub light: &'static str,
}

#[allow(clippy::too_many_arguments)]
fn look(
    cel: bool,
    tones: &[(f32, &str, f32)],
    blur: f32,
    highlight: f32,
    highlight_opacity: f32,
    tint: &str,
    tint_amount: f32,
) -> Lighting {
    Lighting {
        cel,
        tones: tones.iter().map(|(s, c, o)| tone(*s, c, *o)).collect(),
        blur,
        highlight,
        highlight_opacity,
        tint: tint.into(),
        tint_amount,
        ..Lighting::default()
    }
}

/// The ready looks.
pub fn presets() -> Vec<Preset> {
    let p = |name, about, look, light| Preset {
        name,
        about,
        look,
        light,
    };
    vec![
        p(
            "Standard",
            "Soft daylight from one side: a good start for most drawings.",
            look(false, &[(0.38, "#6a5a8c", 0.55)], 0.25, 0.12, 0.5, "", 0.0),
            "#fff2d6",
        ),
        p(
            "Soft",
            "Overcast light: gentle, wide shadows and little highlight.",
            look(false, &[(0.5, "#7c6f96", 0.35)], 0.6, 0.08, 0.3, "", 0.0),
            "#ffffff",
        ),
        p(
            "Cel",
            "Anime cel shading: one hard-edged shadow and a crisp highlight.",
            look(true, &[(0.4, "#6a5a8c", 0.5)], 0.0, 0.1, 0.6, "", 0.0),
            "#fff2d6",
        ),
        p(
            "Two tones",
            "Cel shading with a darker core shadow inside the first.",
            look(
                true,
                &[(0.45, "#7a6a9a", 0.4), (0.2, "#4b3d6e", 0.45)],
                0.0,
                0.1,
                0.6,
                "",
                0.0,
            ),
            "#fff2d6",
        ),
        p(
            "Morning",
            "Cool blue shadows, pale warm light and a faint warm glow.",
            look(
                false,
                &[(0.32, "#5f73a6", 0.45)],
                0.3,
                0.18,
                0.55,
                "#ffeccc",
                0.12,
            ),
            "#fff1c9",
        ),
        p(
            "Evening",
            "Low orange sun: deep violet shadows, everything warmed.",
            look(
                false,
                &[(0.45, "#5b3f78", 0.6)],
                0.25,
                0.2,
                0.6,
                "#ffb07a",
                0.25,
            ),
            "#ffb36b",
        ),
        p(
            "Night",
            "Moonlight: big blue shadows, everything darker and bluer.",
            look(
                false,
                &[(0.55, "#26305e", 0.65)],
                0.2,
                0.1,
                0.45,
                "#34468c",
                0.45,
            ),
            "#9cc8ff",
        ),
        p(
            "Backlight",
            "The light behind: nearly all in shadow, a bright rim towards it.",
            look(false, &[(0.8, "#4a3d66", 0.6)], 0.15, 0.08, 0.85, "", 0.0),
            "#fff6e0",
        ),
        p(
            "Faint backlight",
            "A gentler backlight: half in shadow, a soft rim.",
            look(false, &[(0.6, "#5a4e78", 0.4)], 0.2, 0.07, 0.6, "", 0.0),
            "#fff6e0",
        ),
        p(
            "Stage light",
            "A spotlight in the dark: hard deep shadows, a dark tint.",
            look(
                true,
                &[(0.6, "#1e1a2e", 0.7)],
                0.0,
                0.15,
                0.65,
                "#2a2140",
                0.3,
            ),
            "#fff6e0",
        ),
        p(
            "Coloured light",
            "Neon: a pink light and cool shadows.",
            look(
                false,
                &[(0.4, "#2f5f8f", 0.5)],
                0.25,
                0.25,
                0.6,
                "#ff9be6",
                0.15,
            ),
            "#ff4fd2",
        ),
        p(
            "High contrast",
            "Graphic: near-black hard shadows and a strong highlight.",
            look(true, &[(0.45, "#1b1622", 0.8)], 0.0, 0.12, 0.8, "", 0.0),
            "#ffffff",
        ),
    ]
}

/// The map's size for a `w` × `h` canvas (its longer side `side` at most).
pub fn sized(w: u32, h: u32, side: u32) -> (usize, usize) {
    let k = (side as f32 / w.max(h).max(1) as f32).min(1.0);
    (
        ((w as f32 * k).round() as usize).max(1),
        ((h as f32 * k).round() as usize).max(1),
    )
}

/// The preview map's size for a `w` × `h` canvas.
pub fn map_size(w: u32, h: u32) -> (usize, usize) {
    sized(w, h, MAP_SIDE)
}

/// How dark a pixel must be to count as line art: 0 (only near-black lines) to 1 (any
/// darkish line).
pub fn ink_below(strength: f32) -> u32 {
    (40.0 + 120.0 * strength.clamp(0.0, 1.0)).round() as u32
}

/// The picture (straight RGBA, `w` × `h`) made `sw` × `sh` by averaging (colour weighted
/// by how opaque it is); a block with line art in it (darker than `below`) keeps that ink,
/// whole, so thin lines still close off the areas they draw.
pub fn shrink(rgba: &[u8], w: usize, h: usize, sw: usize, sh: usize, below: u32) -> Vec<u8> {
    let mut out = vec![0u8; sw * sh * 4];
    out.par_chunks_mut(sw * 4).enumerate().for_each(|(y, row)| {
        let y0 = y * h / sh;
        let y1 = ((y + 1) * h / sh).max(y0 + 1).min(h);
        for x in 0..sw {
            let x0 = x * w / sw;
            let x1 = ((x + 1) * w / sw).max(x0 + 1).min(w);
            let mut acc = [0f32; 4];
            // (the darkest ink in the block, if any)
            let mut inked: Option<[u8; 4]> = None;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let p = &rgba[(yy * w + xx) * 4..(yy * w + xx) * 4 + 4];
                    if ink(p, below) && inked.is_none_or(|q| luma(p) < luma(&q)) {
                        inked = Some([p[0], p[1], p[2], 255]);
                    }
                    let a = p[3] as f32;
                    for c in 0..3 {
                        acc[c] += p[c] as f32 * a;
                    }
                    acc[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            let o = &mut row[x * 4..x * 4 + 4];
            if let Some(q) = inked {
                o.copy_from_slice(&q);
            } else if acc[3] > 0.0 {
                for c in 0..3 {
                    o[c] = (acc[c] / acc[3]).round() as u8;
                }
                o[3] = (acc[3] / n).round() as u8;
            }
        }
    });
    out
}

/// Whether a pixel is drawn on: opaque enough, and not the paper (pure white: colour white
/// things a touch off-white to have them shaded).
fn solid(p: &[u8]) -> bool {
    p[3] > 96 && p[..3].iter().any(|&c| c < 248)
}

/// Whether a pixel could be line art: darker than `below`, and nearly grey (a red or a
/// navy fill isn't ink). Whether it is depends on it being thin, too ([`regions`]).
fn ink(p: &[u8], below: u32) -> bool {
    let (hi, lo) = (
        p[..3].iter().max().unwrap_or(&0),
        p[..3].iter().min().unwrap_or(&0),
    );
    p[3] > 128 && luma(p) < below && hi - lo < 64
}

/// A pixel's lightness (0–255).
fn luma(p: &[u8]) -> u32 {
    (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) / 256
}

/// Two colours close enough to be one flat colour (anti-aliasing and paper grain aside).
fn same_colour(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 26)
}

/// The 4 neighbours of `i` in a `w` × `h` picture.
fn around(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [
        (x > 0).then(|| i - 1),
        (x + 1 < w).then(|| i + 1),
        (y > 0).then(|| i - w),
        (y + 1 < h).then(|| i + w),
    ]
    .into_iter()
    .flatten()
}

/// The runs of `keep` pixels where `join(seed, j)` lets a neighbour join the run started
/// at `seed` (against the run's first pixel, not the neighbour: a soft edge's gentle steps
/// never chain one colour into the next): a label each (0: none), and their sizes.
fn flood(
    keep: &[bool],
    w: usize,
    h: usize,
    join: impl Fn(usize, usize) -> bool,
) -> (Vec<u32>, Vec<usize>) {
    let n = keep.len();
    let mut label = vec![0u32; n];
    let mut sizes = vec![0usize];
    let mut stack = Vec::new();
    for start in 0..n {
        if !keep[start] || label[start] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        let mut count = 0;
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            count += 1;
            for j in around(i, w, h) {
                if keep[j] && label[j] == 0 && join(start, j) {
                    label[j] = id;
                    stack.push(j);
                }
            }
        }
        sizes.push(count);
    }
    (label, sizes)
}

/// The drawing's areas from its picture at a smaller size (`w` × `h`, straight RGBA,
/// `scale` canvas pixels a pixel): see the module's notes. `lines`: the line art (darker
/// than [`ink_below`] `strength`) splits areas; off, the colours run through it.
pub fn regions(
    small: &[u8],
    w: usize,
    h: usize,
    scale: f32,
    lines: bool,
    strength: f32,
) -> Regions {
    let n = w * h;
    if n == 0 || small.len() != n * 4 {
        return Regions::default();
    }
    let below = ink_below(strength);
    let px = |i: usize| &small[i * 4..i * 4 + 4];
    let drawn: Vec<bool> = (0..n).map(|i| solid(px(i))).collect();
    // line art: ink that's thin. A thick dark mass (black hair, a dark coat) is a fill,
    // only its rim a line.
    let dark: Vec<bool> = (0..n).map(|i| ink(px(i), below)).collect();
    let thin = (w.max(h) as f32 / 300.0).max(2.5);
    let mut wall: Vec<bool> = distance_in(&dark, w, h)
        .into_iter()
        .map(|d| d > 0.0 && d <= thin)
        .collect();
    let mut col: Vec<[u8; 3]> = (0..n).map(|i| [px(i)[0], px(i)[1], px(i)[2]]).collect();
    if !lines {
        // the colours each side grown into the lines, so a line splits nothing (a thick
        // line's middle, out of reach, stays between them)
        for _ in 0..6 {
            let (was, cols) = (wall.clone(), col.clone());
            for i in 0..n {
                if !was[i] {
                    continue;
                }
                if let Some(j) = around(i, w, h).find(|&j| !was[j] && drawn[j]) {
                    col[i] = cols[j];
                    wall[i] = false;
                }
            }
        }
    }
    let keep: Vec<bool> = (0..n).map(|i| drawn[i] && !wall[i]).collect();
    let (mut label, sizes) = flood(&keep, w, h, |i, j| same_colour(col[i], col[j]));
    // the background: an area touching three or more of the canvas's sides
    let mut sides = vec![0u8; sizes.len()];
    for x in 0..w {
        sides[label[x] as usize] |= 1;
        sides[label[(h - 1) * w + x] as usize] |= 2;
    }
    for y in 0..h {
        sides[label[y * w] as usize] |= 4;
        sides[label[y * w + w - 1] as usize] |= 8;
    }
    let background: Vec<bool> = sides
        .iter()
        .enumerate()
        .map(|(k, s)| k != 0 && s.count_ones() >= 3)
        .collect();
    // specks (anti-aliasing, grain) and the lines join the area beside them
    let speck = (n / 3000).max(12);
    let mut fill = vec![false; n];
    for i in 0..n {
        let k = label[i] as usize;
        if background[k] {
            label[i] = 0;
        } else if drawn[i] && (k == 0 || sizes[k] < speck) {
            label[i] = 0;
            fill[i] = true;
        }
    }
    for _ in 0..12 {
        let was = label.clone();
        let mut any = false;
        for i in 0..n {
            if !fill[i] || was[i] != 0 {
                continue;
            }
            if let Some(j) = around(i, w, h).find(|&j| was[j] != 0) {
                label[i] = was[j];
                any = true;
            }
        }
        if !any {
            break;
        }
    }
    let thick = thickness(&label, w, h, sizes.len());
    Regions {
        w,
        h,
        scale,
        label,
        thick,
    }
}

/// How far each `inside` pixel is from the nearest one that isn't (a chamfer distance;
/// 0 outside; the canvas's edge counts as outside).
fn distance_in(inside: &[bool], w: usize, h: usize) -> Vec<f32> {
    let label: Vec<u32> = inside.iter().map(|&b| b as u32).collect();
    chamfer(&label, w, h, true)
}

/// Each area's thickness: how far its furthest pixel is from its edge (a chamfer distance;
/// the canvas's edge isn't an edge: an area running off it is cut there).
fn thickness(label: &[u32], w: usize, h: usize, areas: usize) -> Vec<f32> {
    let d = chamfer(label, w, h, false);
    let mut thick = vec![0f32; areas];
    for (i, &k) in label.iter().enumerate() {
        if k != 0 && d[i] < f32::MAX {
            thick[k as usize] = thick[k as usize].max(d[i]);
        }
    }
    thick
}

/// For each labelled pixel, how far it is from a pixel of another label (two chamfer
/// passes; 1 next to one). `edge`: the canvas's edge counts as another label.
fn chamfer(label: &[u32], w: usize, h: usize, edge: bool) -> Vec<f32> {
    let n = label.len();
    let mut d = vec![0f32; n];
    for i in 0..n {
        if label[i] == 0 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let at_edge = edge && (x == 0 || y == 0 || x + 1 == w || y + 1 == h);
        d[i] = if at_edge || around(i, w, h).any(|j| label[j] != label[i]) {
            1.0
        } else {
            f32::MAX
        };
    }
    const D: f32 = std::f32::consts::SQRT_2;
    let mut pass = |order: &mut dyn Iterator<Item = usize>, steps: [(i64, i64, f32); 4]| {
        for i in order {
            if label[i] == 0 {
                continue;
            }
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            for (dx, dy, k) in steps {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if label[j] == label[i] && d[j] + k < d[i] {
                    d[i] = d[j] + k;
                }
            }
        }
    };
    pass(
        &mut (0..n),
        [(-1, 0, 1.0), (-1, -1, D), (0, -1, 1.0), (1, -1, D)],
    );
    pass(
        &mut (0..n).rev(),
        [(1, 0, 1.0), (1, 1, D), (0, 1, 1.0), (-1, 1, D)],
    );
    d
}

fn unit2(v: [f32; 2]) -> Option<[f32; 2]> {
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt();
    (l > 1e-4).then(|| [v[0] / l, v[1] / l])
}

/// The light on the areas `r` (a canvas `cw` × `ch`): see [`Field`].
pub fn field(r: &Regions, l: &Lighting, cw: f32, ch: f32) -> Field {
    let n = r.w * r.h;
    let Some(lamp) = l.lit().next() else {
        return Field {
            away: vec![FAR; n],
            toward: vec![FAR; n],
        };
    };
    let s = r.scale.max(1e-4);
    let at = [lamp.at[0] / s, lamp.at[1] / s];
    let mid = [cw / 2.0 / s, ch / 2.0 / s];
    let long = r.w.max(r.h) as f32;
    let strength = lamp.strength.clamp(0.05, 2.0);
    let sun_dir = unit2([at[0] - mid[0], at[1] - mid[1]]).unwrap_or([0.0, -1.0]);
    let (w, h) = (r.w as i64, r.h as i64);
    let pairs: Vec<(f32, f32)> = (0..n)
        .into_par_iter()
        .map(|i| {
            let k = r.label[i];
            if k == 0 {
                return (FAR, FAR);
            }
            let p = [(i % r.w) as f32 + 0.5, (i / r.w) as f32 + 0.5];
            let mut d = if lamp.sun {
                sun_dir
            } else {
                unit2([at[0] - p[0], at[1] - p[1]]).unwrap_or([0.0, -1.0])
            };
            if l.reverse {
                d = [-d[0], -d[1]];
            }
            let t = r.thick[k as usize].max(1.0);
            let cap = t * 1.05 + 1.0;
            // how far, stepping along `dir`, until the area ends (the canvas's edge doesn't
            // end it)
            let reach = |dir: [f32; 2]| -> f32 {
                let mut s = 0.0;
                loop {
                    s += 1.0;
                    if s >= cap {
                        return cap;
                    }
                    let (x, y) = (
                        (p[0] + dir[0] * s).floor() as i64,
                        (p[1] + dir[1] * s).floor() as i64,
                    );
                    if x < 0 || y < 0 || x >= w || y >= h {
                        return cap;
                    }
                    if r.label[y as usize * r.w + x as usize] != k {
                        return s - 0.5;
                    }
                }
            };
            // a ball light: further away, more in shadow
            let fall = if lamp.sun {
                1.0
            } else {
                let dist = ((at[0] - p[0]).powi(2) + (at[1] - p[1]).powi(2)).sqrt();
                (0.8 + 0.6 * dist / long).clamp(0.7, 1.6)
            };
            let away = reach([-d[0], -d[1]]) / t * strength / fall;
            let toward = reach(d) / t / strength * fall;
            (away, toward)
        })
        .collect();
    let (away, toward): (Vec<f32>, Vec<f32>) = pairs.into_iter().unzip();
    Field {
        away: smooth_in(&away, &r.label, r.w, r.h),
        toward: smooth_in(&toward, &r.label, r.w, r.h),
    }
}

/// `v` averaged a little with its neighbours in the same area (a few 3 × 3 passes): the
/// shadow's edge a smooth curve, not stepped by the pixels it was measured on.
fn smooth_in(v: &[f32], label: &[u32], w: usize, h: usize) -> Vec<f32> {
    let mut cur = v.to_vec();
    for _ in 0..3 {
        let was = cur.clone();
        cur.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let k = label[i];
                if k == 0 {
                    continue;
                }
                let (mut acc, mut n) = (0.0, 0.0);
                for yy in y.saturating_sub(1)..(y + 2).min(h) {
                    for xx in x.saturating_sub(1)..(x + 2).min(w) {
                        let j = yy * w + xx;
                        if label[j] == k {
                            acc += was[j];
                            n += 1.0;
                        }
                    }
                }
                *o = acc / n;
            }
        });
    }
    cur
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x < a { 0.0 } else { 1.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much is inside an edge at `size` (1 well inside, 0 outside), the edge `soft` wide.
fn inside(size: f32, soft: f32, u: f32) -> f32 {
    1.0 - smoothstep(size - soft, size + soft, u)
}

/// The tones in use: Smooth, the first; Cel, them all (four at most).
pub fn tones_used(l: &Lighting) -> usize {
    if l.cel {
        l.tones.len().min(MOST_TONES)
    } else {
        l.tones.len().min(1)
    }
}

/// Tone `k`'s shadow at `away` (0–1; its strength not taken in). `aa`: Cel's edge
/// smoothing (in [`Field`] units).
pub fn tone_at(l: &Lighting, k: usize, away: f32, aa: f32) -> f32 {
    let Some(t) = l.tones.get(k) else {
        return 0.0;
    };
    if t.size <= 0.0 {
        return 0.0;
    }
    let soft = if l.cel {
        aa
    } else {
        l.blur.clamp(0.0, 1.0) * 0.5 + aa
    };
    inside(t.size, soft, away)
}

/// The highlight at a place (0–1; its strength not taken in): towards the light, out of
/// the first tone's shadow.
pub fn highlight_at(l: &Lighting, away: f32, toward: f32, aa: f32) -> f32 {
    if l.highlight <= 0.0 {
        return 0.0;
    }
    let soft = if l.cel {
        aa
    } else {
        l.blur.clamp(0.0, 1.0) * 0.3 + aa
    };
    inside(l.highlight, soft, toward) * (1.0 - tone_at(l, 0, away, aa))
}

/// The light's colour (white with no light).
fn light_colour(l: &Lighting) -> [f32; 3] {
    l.lit().next().map_or([1.0; 3], |lamp| rgb(&lamp.colour))
}

/// The light map for the areas `r` lit by `l` (a canvas `cw` × `ch`): see [`LightMap`].
pub fn shade(r: &Regions, l: &Lighting, cw: f32, ch: f32) -> Vec<u8> {
    let f = field(r, l, cw, ch);
    let mut out = vec![0u8; r.w * r.h * 4];
    let used = tones_used(l);
    let tones: Vec<([f32; 3], f32)> = l.tones[..used]
        .iter()
        .map(|t| (rgb(&t.colour), t.opacity.clamp(0.0, 1.0)))
        .collect();
    let tint = (!l.tint.is_empty()).then(|| rgb(&l.tint));
    let tint_k = l.tint_amount.clamp(0.0, 1.0);
    let hl = light_colour(l);
    let hl_k = l.highlight_opacity.clamp(0.0, 1.0);
    out.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
        if r.label[i] == 0 {
            o.copy_from_slice(&[128, 128, 128, 0]);
            return;
        }
        let (u, v) = (f.away[i], f.toward[i]);
        let mut c = [1f32; 3];
        if let Some(t) = tint {
            for j in 0..3 {
                c[j] *= 1.0 - tint_k * (1.0 - t[j]);
            }
        }
        for (k, (tc, op)) in tones.iter().enumerate() {
            let a = tone_at(l, k, u, 0.03) * op;
            for j in 0..3 {
                c[j] *= 1.0 - a * (1.0 - tc[j]);
            }
        }
        // (Screen, roughly: brighter by the highlight's colour)
        let a = highlight_at(l, u, v, 0.03) * hl_k;
        for j in 0..3 {
            c[j] += a * hl[j] * 0.8;
            o[j] = (c[j] / 2.0 * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        o[3] = 255;
    });
    out
}

/// The lights as the pose mannequin takes them: each light's direction in the camera's
/// frame (x right, y up, z towards you), its colour times its strength; and the ambient
/// light. Lamps are taken from the canvas's middle (the figure's place), so near or far
/// only changes how strong they are a little.
pub fn camera_lamps(l: &Lighting, w: f32, h: f32) -> (Vec<LampLight>, f32) {
    let long = w.max(h).max(1.0);
    let lamps = l
        .lit()
        .map(|lamp| {
            let (dx, dy) = (lamp.at[0] - w / 2.0, lamp.at[1] - h / 2.0);
            let z = lamp.height.max(0.01) * long;
            let len = (dx * dx + dy * dy + z * z).sqrt().max(1e-6);
            let dir = [dx / len, -dy / len, z / len];
            let fall = if lamp.sun {
                1.0
            } else {
                let t = len / long;
                (1.0 / (1.0 + 1.6 * t * t)).max(0.35) / (1.0 / (1.0 + 1.6 * 0.16))
            };
            let c = rgb(&lamp.colour);
            let k = lamp.strength.clamp(0.0, 4.0) * fall.min(1.0);
            (dir, [c[0] * k, c[1] * k, c[2] * k])
        })
        .collect();
    (lamps, l.ambient.clamp(0.0, 1.0))
}

/// The lights' state of the open project, for the mannequin: None while the light guide's
/// off (it keeps its own light then).
pub fn mannequin_lights(s: &State) -> Option<(Vec<LampLight>, f32)> {
    let l = &s.tooling.guides.lighting;
    if !l.showing() {
        return None;
    }
    let (w, h) = s.tooling.guides_for;
    Some(camera_lamps(l, w as f32, h as f32))
}

/// Keeps the light map up to date: the areas read again (on a thread of their own) a
/// moment after the drawing changes, the map shaded again when the light or the look
/// changes. Whether the map changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let l = s.tooling.guides.lighting.clone();
    if !l.showing() {
        e.light_guide.shaded = None;
        e.light_guide.asked = None;
        e.light_guide.reading = None;
        if s.light_map.is_some() {
            s.light_map = None;
            return true;
        }
        return false;
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    let mut changed = false;
    // a read finished
    if let Some(rx) = &e.light_guide.reading {
        match rx.try_recv() {
            Ok(r) => {
                e.light_guide.regions = Some(Arc::new(r));
                e.light_guide.read_n += 1;
                e.light_guide.key = e.light_guide.asked.map(|a| a.0);
                e.light_guide.reading = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => e.light_guide.reading = None,
        }
    }
    // the drawing (or how its lines are read) changed: read it again once the pen has
    // rested a moment (at once the first time)
    let key: Key = (
        e.painter.edits(),
        s.frame as u64,
        w,
        h,
        s.layers.iter().filter(|x| x.visible).count() as u64,
        l.lines,
        ink_below(l.line_strength),
    );
    if e.light_guide.key != Some(key) && e.light_guide.reading.is_none() {
        let since = match e.light_guide.asked {
            Some((k, at)) if k == key => at,
            _ => {
                let now = Instant::now();
                e.light_guide.asked = Some((key, now));
                now
            }
        };
        let due = e.light_guide.regions.is_none() || since.elapsed() >= SETTLE;
        if due && !e.is_stroking() && super::frames::gpu::pen_quiet(e) {
            start_read(e, s, key, &l);
        }
    }
    // shaded again when the look or the areas changed
    if let Some(r) = e.light_guide.regions.clone() {
        let now = (l.clone(), e.light_guide.read_n);
        if e.light_guide.shaded.as_ref() != Some(&now) || s.light_map.is_none() {
            let px = shade(&r, &l, w as f32, h as f32);
            s.light_map = Some(LightMap {
                w: r.w as u32,
                h: r.h as u32,
                rgba: Arc::new(px),
            });
            e.light_guide.shaded = Some(now);
            changed = true;
        }
    }
    changed
}

/// When [`tick`] next has something to do: a read under way looked at, a change read once
/// it's settled.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    if !s.tooling.guides.lighting.showing() {
        return None;
    }
    if e.light_guide.reading.is_some() {
        return Some(Instant::now() + Duration::from_millis(40));
    }
    match e.light_guide.asked {
        Some((k, at)) if e.light_guide.key != Some(k) => Some(at + SETTLE),
        _ => None,
    }
}

/// Reads the drawing's areas on a thread of their own.
fn start_read(e: &mut Engine, s: &mut State, key: Key, l: &Lighting) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let (sw, sh) = map_size(w as u32, h as u32);
    let below = ink_below(l.line_strength);
    let small = shrink(e.painter.rgba(), w, h, sw, sh, below);
    let scale = w as f32 / sw as f32;
    let (lines, strength) = (l.lines, l.line_strength);
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("light-guide".into())
        .spawn(move || {
            crate::priority::lower_this_thread(10);
            let _ = tx.send(regions(&small, sw, sh, scale, lines, strength));
        });
    if spawned.is_ok() {
        e.light_guide.reading = Some(rx);
        e.light_guide.asked = Some((key, Instant::now()));
    }
}

/// The card opened (and the preview shown, with a light if there's none).
pub fn open(s: &mut State) {
    let (w, h) = s.tooling.guides_for;
    let l = &mut s.tooling.guides.lighting;
    l.show = true;
    // one light, switched on (a project from before may keep several, the first off: the
    // first that was on is kept, or else the first, switched on)
    let keep = l
        .lamps
        .iter()
        .position(|x| !x.off)
        .or((!l.lamps.is_empty()).then_some(0));
    match keep {
        Some(i) => {
            let mut lamp = l.lamps.swap_remove(i);
            lamp.off = false;
            l.lamps = vec![lamp];
        }
        None => l.lamps.push(new_lamp(0, w as f32, h as f32)),
    }
    if l.tones.is_empty() {
        l.tones = Lighting::default().tones;
    }
    let kept = s.light_guide.clone().unwrap_or_default();
    s.light_guide = Some(LightGuideUi {
        note: String::new(),
        ..kept
    });
}

/// A preset by name: the ready ones, then the painter's own.
pub fn find_preset(s: &State, name: &str) -> Option<LightPreset> {
    presets()
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .map(|p| LightPreset {
            name: p.name.into(),
            look: p.look,
            light: p.light.into(),
        })
        .or_else(|| {
            s.settings
                .light_presets
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .cloned()
        })
}

/// Opens, closes, changes or builds. Whether `name` was one of its actions.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(s);
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let args: Vec<&str> = arg.split_whitespace().collect();
    let num = |i: usize| {
        args.get(i)
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
    };
    // (the last number: "strength 0 0.8" and "strength 0.8" both work)
    let last = args
        .last()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite());
    let at = |i: usize| args.get(i).and_then(|v| v.parse::<usize>().ok());
    let on = |i: usize| args.get(i).is_some_and(|v| *v == "on");
    let unit = |v: f32| v.clamp(0.0, 1.0);
    // (a change to the look: the preset's name no longer says what it is)
    let mut looks = true;
    let l = &mut s.tooling.guides.lighting;
    match word {
        "close" => {
            s.light_guide = None;
            looks = false;
        }
        "show" => {
            l.show = on(0);
            looks = false;
        }
        "preview" => {
            if let Some(v) = num(0) {
                l.preview = unit(v);
            }
            looks = false;
        }
        "tab" => {
            if let (Some(k), Some(u)) = (at(0), s.light_guide.as_mut()) {
                u.tab = k.min(2);
            }
            return true;
        }
        "edit" => {
            if let Some(u) = s.light_guide.as_mut() {
                u.editing = match args.first() {
                    Some(&"tone") => Editing::Tone(at(1).unwrap_or(0)),
                    Some(&"tint") => Editing::Tint,
                    _ => Editing::Light,
                };
            }
            return true;
        }
        // the light
        "move" => {
            if let (Some(i), Some(x), Some(y)) = (at(0), num(1), num(2))
                && let Some(lamp) = l.lamps.get_mut(i)
            {
                lamp.at = [x, y];
            }
            looks = false;
        }
        "colour" => {
            let (i, c) = match args.as_slice() {
                [i, c] => (i.parse::<usize>().unwrap_or(0), *c),
                [c] => (0, *c),
                _ => return true,
            };
            if let Some(lamp) = l.lamps.get_mut(i)
                && is_hex(c)
            {
                lamp.colour = c.to_lowercase();
            }
        }
        "strength" => {
            let i = if args.len() > 1 {
                at(0).unwrap_or(0)
            } else {
                0
            };
            if let (Some(v), Some(lamp)) = (last, l.lamps.get_mut(i)) {
                lamp.strength = v.clamp(0.05, 2.0);
            }
            looks = false;
        }
        "light" | "sun" => {
            // ("sun <i> on|off", as before, or "light ball|sun")
            let sun = if word == "sun" {
                args.last().is_some_and(|v| *v == "on")
            } else {
                args.first().is_some_and(|v| *v == "sun")
            };
            if let Some(lamp) = l.lamps.first_mut() {
                lamp.sun = sun;
            }
            looks = false;
        }
        // the look
        "style" => {
            l.cel = matches!(args.first(), Some(&"cel") | Some(&"cast"));
        }
        "tone" => match (args.first(), args.get(1)) {
            (Some(&"add"), _) => {
                if l.tones.len() < MOST_TONES {
                    let size = l.tones.last().map_or(0.4, |t| (t.size * 0.55).max(0.05));
                    let colour = l.tones.last().map_or("#6a5a8c".to_string(), |t| {
                        let c = rgb(&t.colour);
                        hex([c[0] * 0.75, c[1] * 0.75, c[2] * 0.8])
                    });
                    l.tones.push(tone(size, &colour, 0.45));
                    l.cel = true;
                } else if let Some(u) = s.light_guide.as_mut() {
                    u.note = format!("{MOST_TONES} tones at most.");
                }
            }
            (Some(&"remove"), _) => {
                if let Some(k) = at(1).filter(|k| *k < l.tones.len())
                    && l.tones.len() > 1
                {
                    l.tones.remove(k);
                    if let Some(u) = s.light_guide.as_mut()
                        && matches!(u.editing, Editing::Tone(j) if j >= l.tones.len())
                    {
                        u.editing = Editing::Tone(0);
                    }
                }
            }
            (Some(k), Some(what)) => {
                let Some(t) = k.parse::<usize>().ok().and_then(|k| l.tones.get_mut(k)) else {
                    return true;
                };
                match *what {
                    "size" => {
                        if let Some(v) = num(2) {
                            t.size = unit(v);
                        }
                    }
                    "opacity" => {
                        if let Some(v) = num(2) {
                            t.opacity = unit(v);
                        }
                    }
                    "colour" => {
                        if let Some(c) = args.get(2).filter(|c| is_hex(c)) {
                            t.colour = c.to_lowercase();
                        }
                    }
                    _ => return true,
                }
            }
            _ => return true,
        },
        "blur" => {
            if let Some(v) = num(0) {
                l.blur = unit(v);
            }
        }
        "highlight" => {
            if let Some(v) = num(0) {
                l.highlight = unit(v);
            }
        }
        "highlight-opacity" => {
            if let Some(v) = num(0) {
                l.highlight_opacity = unit(v);
            }
        }
        "tint" => match args.first() {
            Some(&"none") => l.tint.clear(),
            Some(c) if is_hex(c) => {
                l.tint = c.to_lowercase();
                if l.tint_amount <= 0.0 {
                    l.tint_amount = 0.2;
                }
            }
            _ => return true,
        },
        "tint-amount" => {
            if let Some(v) = num(0) {
                l.tint_amount = unit(v);
            }
        }
        "lines" => l.lines = on(0),
        "line-strength" => {
            if let Some(v) = num(0) {
                l.line_strength = unit(v);
            }
        }
        "reverse" => l.reverse = on(0),
        // presets
        "preset" => {
            let Some(p) = find_preset(s, arg.trim()) else {
                if let Some(u) = s.light_guide.as_mut() {
                    u.note = format!("No preset called {}.", arg.trim());
                }
                return true;
            };
            let l = &mut s.tooling.guides.lighting;
            l.put_look(&p.look);
            if let Some(lamp) = l.lamps.first_mut()
                && is_hex(&p.light)
            {
                lamp.colour = p.light.clone();
            }
            l.preset = p.name.clone();
            s.project.unsaved = true;
            return true;
        }
        "save" => {
            let mine = &s.settings.light_presets;
            let n = (1..)
                .find(|n| !mine.iter().any(|p| p.name == format!("My look {n}")))
                .unwrap_or(1);
            let name = format!("My look {n}");
            let light = l
                .lamps
                .first()
                .map_or("#ffffff".to_string(), |x| x.colour.clone());
            let p = LightPreset {
                name: name.clone(),
                look: l.look(),
                light,
            };
            l.preset = name.clone();
            s.settings.light_presets.push(p);
            if let Some(u) = s.light_guide.as_mut() {
                u.note = format!("Saved as {name}: it's with the presets now.");
            }
            return true;
        }
        "forget" => {
            let n = arg.trim();
            s.settings
                .light_presets
                .retain(|p| !p.name.eq_ignore_ascii_case(n));
            if l.preset.eq_ignore_ascii_case(n) {
                l.preset.clear();
            }
            return true;
        }
        "build" => {
            build(e, s);
            return true;
        }
        _ => return false,
    }
    if looks {
        s.tooling.guides.lighting.preset.clear();
    }
    s.project.unsaved = true;
    true
}

/// A layer Build makes: its name, pixels (straight RGBA, the canvas's size), blend mode
/// and opacity.
pub type Built = (String, Vec<u8>, brush::Blend, f32);

/// The shading painted in as layers on top, for the frame on show: see the module's notes.
/// One undo step; how it went is the card's note.
pub fn build(e: &mut Engine, s: &mut State) {
    let l = s.tooling.guides.lighting.clone();
    let note = |s: &mut State, t: &str| {
        if let Some(u) = s.light_guide.as_mut() {
            u.note = t.into();
        } else {
            s.project.note = t.into();
        }
    };
    if l.lit().next().is_none() {
        note(s, "Switch the light on first.");
        return;
    }
    super::frames::catch_up(e, s);
    e.painter.flush();
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let full = e.painter.rgba().to_vec();
    let layers = build_pixels(&l, &full, w, h);
    if layers.is_empty() {
        note(
            s,
            "Nothing to shade: fill your shapes with flat colour (or close their outlines) first.",
        );
        return;
    }
    let depth = e.painter.undo_depth();
    // (on top of everything: the painter's last layer is the top one)
    if let Some(top) = e.painter.layers().last().map(|l| l.id) {
        super::tools::colour::activate(e, s, top);
    }
    let mut made = Vec::new();
    for (name, px, blend, opacity) in layers {
        let id = super::frames::take_layer(e, s, &name, &px);
        if id == 0 {
            continue;
        }
        if let Some(layer) = e.painter.layers().iter().find(|x| x.id == id) {
            let mut p = layer.props.clone();
            p.blend = blend;
            p.opacity = opacity;
            e.painter.set_layer_props(id, p, true);
        }
        made.push(name);
    }
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    super::frames::sync(e, s);
    super::frames::show(e, s);
    s.project.unsaved = true;
    // (the preview hidden: over the built layers it would shade the drawing twice)
    if !made.is_empty() {
        s.tooling.guides.lighting.show = false;
    }
    let text = if made.is_empty() {
        "Couldn't make the layers.".to_string()
    } else {
        format!(
            "Built {}, on top: paint over them, or change each one's opacity. The preview's hidden now; switch Show on to change the light again.",
            made.join(", ")
        )
    };
    note(s, &text);
}

/// The layers' pixels for the drawing `full` (straight RGBA, `w` × `h`): the areas read
/// and shaded at [`WORK_SIDE`], the shading enlarged smoothly and its edges worked out
/// again at full size. Only the layers with something on them.
pub fn build_pixels(l: &Lighting, full: &[u8], w: usize, h: usize) -> Vec<Built> {
    let (sw, sh) = sized(w as u32, h as u32, WORK_SIDE);
    let below = ink_below(l.line_strength);
    let small = shrink(full, w, h, sw, sh, below);
    let r = regions(
        &small,
        sw,
        sh,
        w as f32 / sw as f32,
        l.lines,
        l.line_strength,
    );
    if !r.label.iter().any(|&k| k != 0) {
        return Vec::new();
    }
    let f = field(&r, l, w as f32, h as f32);
    let (kx, ky) = (sw as f32 / w as f32, sh as f32 / h as f32);
    // (bilinear: the shading's numbers between the work pixels; the area, the nearest)
    let sample = |x: usize, y: usize| -> Option<(f32, f32)> {
        let (fx, fy) = ((x as f32 + 0.5) * kx - 0.5, (y as f32 + 0.5) * ky - 0.5);
        let (nx, ny) = (
            ((fx + 0.5) as usize).min(sw - 1),
            ((fy + 0.5) as usize).min(sh - 1),
        );
        let k = r.label[ny * sw + nx];
        if k == 0 {
            return None;
        }
        let fx = fx.clamp(0.0, (sw - 1) as f32);
        let fy = fy.clamp(0.0, (sh - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let mut u = 0.0;
        let mut v = 0.0;
        for (xx, yy, wt) in [
            (x0, y0, (1.0 - tx) * (1.0 - ty)),
            (x1, y0, tx * (1.0 - ty)),
            (x0, y1, (1.0 - tx) * ty),
            (x1, y1, tx * ty),
        ] {
            let j = yy * sw + xx;
            // (a neighbour in another area: as this pixel's own)
            let same = r.label[j] == k;
            u += wt
                * if same {
                    f.away[j]
                } else {
                    f.away[ny * sw + nx]
                };
            v += wt
                * if same {
                    f.toward[j]
                } else {
                    f.toward[ny * sw + nx]
                };
        }
        Some((u, v))
    };
    let at: Vec<Option<(f32, f32)>> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let p = &full[i * 4..i * 4 + 4];
            if p[3] == 0 {
                return None;
            }
            sample(i % w, i / w)
        })
        .collect();
    // (Cel's edges: a pixel's width at full size, in the field's units, roughly)
    let aa = 0.012;
    let layer = |amount: &(dyn Fn(f32, f32) -> f32 + Sync), c: [f32; 3]| -> Option<Vec<u8>> {
        let rgb8 = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut px = vec![0u8; w * h * 4];
        let any = std::sync::atomic::AtomicBool::new(false);
        px.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
            let Some((u, v)) = at[i] else {
                return;
            };
            let a = (amount(u, v).clamp(0.0, 1.0) * 255.0).round() as u8;
            if a == 0 {
                return;
            }
            o[..3].copy_from_slice(&rgb8);
            o[3] = a;
            any.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        any.into_inner().then_some(px)
    };
    let mut out: Vec<Built> = Vec::new();
    if !l.tint.is_empty()
        && l.tint_amount > 0.0
        && let Some(px) = layer(&|_, _| 1.0, rgb(&l.tint))
    {
        out.push((
            TINT_LAYER.into(),
            px,
            brush::Blend::Multiply,
            l.tint_amount.clamp(0.0, 1.0),
        ));
    }
    for k in 0..tones_used(l) {
        let t = &l.tones[k];
        if let Some(px) = layer(&|u, _| tone_at(l, k, u, aa), rgb(&t.colour)) {
            let name = if k == 0 {
                SHADOW_LAYER.to_string()
            } else {
                format!("{SHADOW_LAYER} {}", k + 1)
            };
            out.push((name, px, brush::Blend::Multiply, t.opacity.clamp(0.0, 1.0)));
        }
    }
    if l.highlight_opacity > 0.0
        && let Some(px) = layer(&|u, v| highlight_at(l, u, v, aa), light_colour(l))
    {
        out.push((
            HIGHLIGHT_LAYER.into(),
            px,
            brush::Blend::Screen,
            l.highlight_opacity.clamp(0.0, 1.0),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::tools::guides::Lamp;

    /// A white canvas `n` × `n` with a filled disc (radius `r`, colour `c`) in its middle.
    fn disc(n: usize, r: f32, c: [u8; 3]) -> Vec<u8> {
        let mut px = vec![255u8; n * n * 4];
        let m = n as f32 / 2.0;
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f32 + 0.5 - m, y as f32 + 0.5 - m);
                if (dx * dx + dy * dy).sqrt() < r {
                    px[(y * n + x) * 4..(y * n + x) * 4 + 3].copy_from_slice(&c);
                }
            }
        }
        px
    }

    fn lit_from(at: [f32; 2], sun: bool) -> Lighting {
        Lighting {
            show: true,
            lamps: vec![Lamp {
                at,
                height: 0.35,
                colour: "#ffffff".into(),
                strength: 1.0,
                sun,
                off: false,
            }],
            ..Lighting::default()
        }
    }

    fn label_at(r: &Regions, x: usize, y: usize) -> u32 {
        r.label[y * r.w + x]
    }

    /// Shrunk for the light, a thin line of ink stays whole (not averaged away to grey):
    /// line art still closes off its areas.
    #[test]
    fn a_thin_ink_line_survives_the_shrink() {
        let (w, h) = (30usize, 30usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            let i = (y * w + 13) * 4;
            px[i..i + 4].copy_from_slice(&[20, 20, 24, 255]);
        }
        let small = shrink(&px, w, h, 10, 10, ink_below(0.5));
        for y in 0..10 {
            let p = &small[(y * 10 + 4) * 4..(y * 10 + 4) * 4 + 4];
            assert!(ink(p, ink_below(0.5)), "row {y}: {p:?}");
        }
    }

    /// Flat colours are areas; the white paper round them is the background, left alone.
    #[test]
    fn flat_colours_are_areas_and_the_paper_isnt() {
        let n = 80;
        let px = disc(n, 25.0, [220, 140, 120]);
        let r = regions(&px, n, n, 1.0, true, 0.5);
        assert_eq!(label_at(&r, 2, 2), 0, "the paper");
        let k = label_at(&r, 40, 40);
        assert_ne!(k, 0, "the disc");
        assert_eq!(label_at(&r, 25, 40), k, "one area");
        // its thickness: about its radius
        let t = r.thick[k as usize];
        assert!((20.0..30.0).contains(&t), "{t}");
    }

    /// A red fill and a big dark navy fill are areas to shade, not line art; a thin black
    /// line is.
    #[test]
    fn dark_and_bright_fills_arent_line_art() {
        let n = 120;
        let mut px = disc(n, 45.0, [232, 76, 48]);
        for y in 10..50 {
            for x in 10..50 {
                px[(y * n + x) * 4..(y * n + x) * 4 + 3].copy_from_slice(&[60, 60, 90]);
            }
        }
        for y in 0..n {
            px[(y * n + 100) * 4..(y * n + 100) * 4 + 3].copy_from_slice(&[15, 15, 18]);
        }
        let r = regions(&px, n, n, 1.0, true, 0.5);
        assert_ne!(label_at(&r, 60, 60), 0, "the red disc");
        assert!(r.thick[label_at(&r, 60, 60) as usize] > 30.0);
        assert_ne!(label_at(&r, 30, 30), 0, "the navy square");
        assert!(r.thick[label_at(&r, 30, 30) as usize] > 12.0);
    }

    /// Pure white closed off by lines (the paper between two legs) is still the paper; an
    /// off-white inside lines is shaded.
    #[test]
    fn a_closed_white_gap_is_paper() {
        let n = 80;
        let mut px = vec![255u8; n * n * 4];
        for y in 20..60 {
            for x in 20..60 {
                let edge = !(23..57).contains(&x) || !(23..57).contains(&y);
                let i = (y * n + x) * 4;
                if edge {
                    px[i..i + 3].copy_from_slice(&[20, 20, 25]);
                } else if x >= 40 {
                    px[i..i + 3].copy_from_slice(&[240, 238, 244]);
                }
            }
        }
        let r = regions(&px, n, n, 1.0, true, 0.5);
        assert_eq!(label_at(&r, 30, 40), 0, "pure white: paper");
        assert_ne!(label_at(&r, 50, 40), 0, "off-white: shaded");
    }

    /// Line art splits one colour into two shapes; with Line art off it's one area, the
    /// colour running through the line.
    #[test]
    fn the_line_art_splits_an_area_only_when_asked() {
        let n = 80;
        let mut px = disc(n, 30.0, [200, 170, 140]);
        for y in 0..n {
            for x in 39..41 {
                let i = (y * n + x) * 4;
                if px[i] != 255 {
                    px[i..i + 3].copy_from_slice(&[20, 20, 25]);
                }
            }
        }
        let split = regions(&px, n, n, 1.0, true, 0.5);
        assert_ne!(label_at(&split, 25, 40), label_at(&split, 55, 40));
        assert_ne!(label_at(&split, 40, 40), 0, "the line joins an area");
        let whole = regions(&px, n, n, 1.0, false, 0.5);
        assert_eq!(label_at(&whole, 25, 40), label_at(&whole, 55, 40));
    }

    /// The light on the left: the shadow along the disc's right edge, the highlight along
    /// its left; the middle neither.
    #[test]
    fn the_shadow_falls_on_the_side_away_from_the_light() {
        let n = 100;
        let px = disc(n, 35.0, [210, 160, 130]);
        let r = regions(&px, n, n, 1.0, true, 0.5);
        let l = lit_from([-200.0, 50.0], true);
        let f = field(&r, &l, n as f32, n as f32);
        let i = |x: usize| 50 * n + x;
        assert!(
            tone_at(&l, 0, f.away[i(82)], 0.0) > 0.9,
            "right edge: shadow"
        );
        assert!(tone_at(&l, 0, f.away[i(18)], 0.0) < 0.1, "left edge: lit");
        assert!(
            highlight_at(&l, f.away[i(18)], f.toward[i(18)], 0.0) > 0.5,
            "left edge: highlight"
        );
        assert!(tone_at(&l, 0, f.away[i(50)], 0.0) < 0.1, "middle: lit");
        // reversed: the other way round
        let mut back = l.clone();
        back.reverse = true;
        let f = field(&r, &back, n as f32, n as f32);
        assert!(tone_at(&back, 0, f.away[i(18)], 0.0) > 0.9);
        assert!(tone_at(&back, 0, f.away[i(82)], 0.0) < 0.1);
    }

    /// Every area gets a shadow in proportion: a thin one's band is as much of it as a fat
    /// one's.
    #[test]
    fn shadows_are_sized_to_each_area() {
        let (w, h) = (200usize, 100usize);
        let mut px = vec![255u8; w * h * 4];
        for y in 20..80 {
            for x in (20..30).chain(80..180) {
                px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[180, 120, 100]);
            }
        }
        let r = regions(&px, w, h, 1.0, true, 0.5);
        let l = lit_from([-500.0, 50.0], true);
        let f = field(&r, &l, w as f32, h as f32);
        let shaded = |x0: usize, x1: usize| {
            (x0..x1)
                .filter(|&x| tone_at(&l, 0, f.away[50 * w + x], 0.0) > 0.5)
                .count() as f32
                / (x1 - x0) as f32
        };
        let (thin, fat) = (shaded(20, 30), shaded(80, 180));
        assert!(thin > 0.0 && fat > 0.0);
        assert!((thin - fat).abs() < 0.25, "thin {thin} vs fat {fat}");
    }

    /// Cel tones nest: the second, smaller tone sits inside the first; a stronger light
    /// gives smaller shadows.
    #[test]
    fn cel_tones_nest_and_a_stronger_light_shrinks_them() {
        let n = 100;
        let px = disc(n, 35.0, [210, 160, 130]);
        let r = regions(&px, n, n, 1.0, true, 0.5);
        let mut l = lit_from([-200.0, 50.0], true);
        l.cel = true;
        l.tones = vec![tone(0.5, "#6a5a8c", 0.5), tone(0.2, "#4b3d6e", 0.5)];
        let count = |l: &Lighting, k: usize| {
            let f = field(&r, l, n as f32, n as f32);
            (0..n * n)
                .filter(|&i| tone_at(l, k, f.away[i], 0.0) > 0.5)
                .count()
        };
        let (a, b) = (count(&l, 0), count(&l, 1));
        assert!(b > 0 && b < a, "{a} {b}");
        let f = field(&r, &l, n as f32, n as f32);
        assert!(
            (0..n * n).all(|i| tone_at(&l, 1, f.away[i], 0.0) <= tone_at(&l, 0, f.away[i], 0.0)),
            "inside the first"
        );
        let mut strong = l.clone();
        strong.lamps[0].strength = 2.0;
        assert!(count(&strong, 0) < a);
    }

    /// A ball light lights each place from where it is: above the disc, the shadow is at
    /// its bottom.
    #[test]
    fn a_ball_light_lights_from_where_it_is() {
        let n = 100;
        let px = disc(n, 35.0, [210, 160, 130]);
        let r = regions(&px, n, n, 1.0, true, 0.5);
        let l = lit_from([50.0, -60.0], false);
        let f = field(&r, &l, n as f32, n as f32);
        assert!(tone_at(&l, 0, f.away[82 * n + 50], 0.0) > 0.9, "bottom");
        assert!(tone_at(&l, 0, f.away[18 * n + 50], 0.0) < 0.1, "top");
    }

    /// The preview: darker in the shadow, brighter in the highlight, nothing on the paper.
    #[test]
    fn the_preview_darkens_the_shadow_and_lights_the_highlight() {
        let n = 100;
        let px = disc(n, 35.0, [210, 160, 130]);
        let r = regions(&px, n, n, 1.0, true, 0.5);
        let l = lit_from([-200.0, 50.0], true);
        let m = shade(&r, &l, n as f32, n as f32);
        let at = |x: usize, y: usize| &m[(y * n + x) * 4..(y * n + x) * 4 + 4];
        assert_eq!(at(2, 2)[3], 0, "paper");
        assert!(at(82, 50)[0] < 120, "shadow {:?}", at(82, 50));
        assert!(at(18, 50)[0] > 128, "highlight {:?}", at(18, 50));
    }

    /// Build: a tint, a shadow layer a tone and a highlight, each only on the areas, with
    /// the tones' strengths as their opacity.
    #[test]
    fn build_makes_a_layer_a_tone_on_the_areas_only() {
        let n = 120;
        let px = disc(n, 40.0, [210, 160, 130]);
        let mut l = lit_from([-300.0, 60.0], true);
        l.cel = true;
        l.tones = vec![tone(0.5, "#6a5a8c", 0.5), tone(0.2, "#4b3d6e", 0.7)];
        l.tint = "#34468c".into();
        l.tint_amount = 0.3;
        let out = build_pixels(&l, &px, n, n);
        let names: Vec<&str> = out.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(
            names,
            [TINT_LAYER, SHADOW_LAYER, "Light: shadow 2", HIGHLIGHT_LAYER]
        );
        assert_eq!(out[2].3, 0.7);
        for (name, px, ..) in &out {
            assert_eq!(px[(2 * n + 2) * 4 + 3], 0, "{name}: nothing on the paper");
        }
        let shadow = &out[1].1;
        assert_eq!(shadow[(60 * n + 95) * 4 + 3], 255, "the far side");
        assert_eq!(shadow[(60 * n + 25) * 4 + 3], 0, "the near side");
        // nothing drawn: nothing built
        assert!(build_pixels(&l, &vec![255u8; n * n * 4], n, n).is_empty());
    }

    /// (By hand: a picture shaded with each preset, built and laid over it, saved to look
    /// at: KR_LIGHT_IN=picture.png KR_LIGHT_OUT=folder [KR_LIGHT_AT=x,y] [KR_LIGHT_BALL=1].)
    #[test]
    #[ignore]
    fn shade_a_picture_with_every_preset() {
        let (Ok(input), Ok(out)) = (std::env::var("KR_LIGHT_IN"), std::env::var("KR_LIGHT_OUT"))
        else {
            return;
        };
        let img = image::open(&input).unwrap().to_rgba8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let px = img.into_raw();
        let at = std::env::var("KR_LIGHT_AT")
            .ok()
            .and_then(|v| {
                let (a, b) = v.split_once(',')?;
                Some([a.parse().ok()?, b.parse().ok()?])
            })
            .unwrap_or([0.0, 0.0]);
        let ball = std::env::var("KR_LIGHT_BALL").is_ok();
        for p in presets() {
            let mut l = lit_from(at, !ball);
            l.put_look(&p.look);
            l.lamps[0].colour = p.light.into();
            let t = std::time::Instant::now();
            let layers = build_pixels(&l, &px, w, h);
            let took = t.elapsed();
            let mut c: Vec<f32> = px.iter().map(|&v| v as f32 / 255.0).collect();
            for (_, lp, blend, op) in &layers {
                for i in 0..w * h {
                    let a = lp[i * 4 + 3] as f32 / 255.0 * op;
                    for j in 0..3 {
                        let (d, s) = (c[i * 4 + j], lp[i * 4 + j] as f32 / 255.0);
                        let m = match blend {
                            brush::Blend::Screen => 1.0 - (1.0 - d) * (1.0 - s),
                            _ => d * s,
                        };
                        c[i * 4 + j] = d + (m - d) * a;
                    }
                }
            }
            let bytes: Vec<u8> = c.iter().map(|v| (v * 255.0).round() as u8).collect();
            let name = p.name.replace(' ', "-").to_lowercase();
            image::save_buffer(
                format!("{out}/{name}.png"),
                &bytes,
                w as u32,
                h as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            eprintln!("{}: {:?}, {} layers", p.name, took, layers.len());
        }
        // the preview's speed at the map's size
        let (sw, sh) = map_size(w as u32, h as u32);
        let small = shrink(&px, w, h, sw, sh, ink_below(0.5));
        let r = regions(&small, sw, sh, w as f32 / sw as f32, true, 0.5);
        let l = lit_from(at, !ball);
        let t = std::time::Instant::now();
        let _ = shade(&r, &l, w as f32, h as f32);
        eprintln!("preview shade {sw}x{sh}: {:?}", t.elapsed());
    }

    /// Opened on a project from before with several lights, the first off: one light is
    /// kept, the first that was on.
    #[test]
    fn opening_keeps_one_light_that_is_on() {
        let mut s = State::blank(Default::default());
        s.tooling.guides_for = (100, 100);
        let mut l = lit_from([1.0, 1.0], false);
        l.lamps[0].off = true;
        l.lamps.push(lit_from([7.0, 8.0], false).lamps[0].clone());
        s.tooling.guides.lighting = l;
        open(&mut s);
        let l = &s.tooling.guides.lighting;
        assert_eq!(l.lamps.len(), 1);
        assert_eq!(l.lamps[0].at, [7.0, 8.0]);
        assert!(!l.lamps[0].off);
    }

    /// A preset puts its look on and keeps the light where it is.
    #[test]
    fn presets_change_the_look_not_the_light() {
        let mut l = lit_from([10.0, 20.0], false);
        let p = presets().into_iter().find(|p| p.name == "Night").unwrap();
        l.put_look(&p.look);
        assert_eq!(l.lamps[0].at, [10.0, 20.0]);
        assert!(l.show);
        assert_eq!(l.tint, "#34468c");
        assert!(presets().iter().all(|p| !p.about.is_empty()));
    }

    #[test]
    fn mannequin_lamps_point_where_the_light_is() {
        let l = lit_from([0.0, 0.0], false);
        let (lamps, amb) = camera_lamps(&l, 100.0, 100.0);
        assert_eq!(lamps.len(), 1);
        let d = lamps[0].0;
        // up and to the left, towards you
        assert!(d[0] < 0.0 && d[1] > 0.0 && d[2] > 0.0);
        assert!((amb - l.ambient).abs() < 1e-6);
    }

    #[test]
    fn colours_read_and_write() {
        assert_eq!(hex(rgb("#ff8a3d")), "#ff8a3d");
        assert_eq!(rgb("nope"), [1.0; 3]);
        assert!(is_hex("#a0B1c2") && !is_hex("#a0b1") && !is_hex("a0b1c2x"));
    }

    #[test]
    fn the_lights_keep_in_the_guides_file_shape() {
        let mut g = crate::shell::engine::tools::guides::default_guides(100.0, 100.0);
        let empty = serde_json::to_value(&g).unwrap();
        assert!(
            empty.get("lighting").is_none(),
            "no lights: nothing written"
        );
        g.lighting = lit_from([10.0, 20.0], false);
        g.lighting.cel = true;
        let v = serde_json::to_value(&g).unwrap();
        let back: crate::shell::engine::tools::guides::Guides = serde_json::from_value(v).unwrap();
        assert_eq!(back.lighting, g.lighting);
        // a file from before (the old styles' fields) still opens
        let old = serde_json::json!({"show": true, "lamps": [], "ambient": 0.3, "gloss": 0.4,
            "cel": true, "cast": true, "tones": 3, "edge": 0.5, "round": 1.0});
        let read: Result<Lighting, _> = serde_json::from_value(old);
        assert!(read.is_ok(), "{read:?}");
    }
}
