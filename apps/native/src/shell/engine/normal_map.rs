//! Normal-map painting (S14-T13): light flat art in game engines (Godot's and Unity's 2D
//! lights, Sprite Lamp style).
//!
//! - A **normal-map layer** is a layer whose colours are surface directions (OpenGL style,
//!   green up, as Godot and Unity read them: `brush::normal`). It's left out of the
//!   picture's exports and goes out as its own PNG beside them (`<name>_normal.png`), and
//!   as a second sprite sheet beside a sprite sheet.
//! - On one, the **Brush paints normals**: the pen's tilt (where the pen tilts, the
//!   surface faces), or the stroke's direction (a mouse), or flat. Each dab turns the
//!   normals under it towards its own and keeps them unit length.
//! - **Make from** the picture: its lightness as height, or its shape and shading (a
//!   rounded "pillow" from its outline, with the shading on top). **Normalise** puts
//!   painted normals right again.
//! - The **lit preview** (Normal map window) shows the picture lit through the normal map;
//!   move the pointer over it to move the light.
//!
//! Kept with the project (`extra.normalMaps`).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use brush::normal::{self as nm, NormalDab};

use super::{Engine, Phase, Sample};
use crate::state::{State, Tool};

/// How the Brush picks the normal it paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// the pen's tilt, when it tilts; else the stroke's direction
    #[default]
    Auto,
    Direction,
    /// facing the viewer: smooths bumps away
    Flat,
}

pub const MODES: [(Mode, &str); 3] = [
    (Mode::Auto, "Tilt or direction"),
    (Mode::Direction, "Direction"),
    (Mode::Flat, "Flat"),
];

/// The project's normal maps and their settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NormalMaps {
    /// the normal-map layers (painter ids; the file keeps its own)
    #[serde(skip)]
    pub layers: Vec<u32>,
    pub mode: Mode,
    /// how far a dab turns the normals under it, 0–1
    pub strength: f32,
    /// how steep the brush's normals lean, degrees from facing the viewer
    pub lean: f32,
    /// how bumpy Make from makes it (1: as the picture's lightness says)
    pub depth: f32,
    /// the preview's light: across and down the picture (0–1), and how high (0–1 of its
    /// longer side)
    pub light: [f32; 3],
}

impl Default for NormalMaps {
    fn default() -> Self {
        NormalMaps {
            layers: Vec::new(),
            mode: Mode::Auto,
            strength: 0.6,
            lean: 45.0,
            depth: 1.0,
            light: [0.25, 0.25, 0.35],
        }
    }
}

/// The Normal map window (open): the picture and its normals, small, for the lit preview.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NormalUi {
    pub w: u32,
    pub h: u32,
    /// the picture without its normal maps (straight RGBA8)
    pub colour: Vec<u8>,
    /// the normal maps (straight RGBA8; see-through: no normal map there)
    pub normal: Vec<u8>,
    /// the painter's undo depth these were made at (made again when it changes)
    pub at: usize,
    pub note: String,
    /// the window was shown last pass (Escape closes it)
    pub was: bool,
}

/// Actions.
pub const OPEN: &str = "Normal map…";
pub const CLOSE: &str = "Normal map: close";
/// a new normal-map layer over the active one, flat where the picture is painted
pub const NEW: &str = "Normal map: new layer";
/// the active layer made a normal-map layer, or made a plain one again
pub const MARK: &str = "Normal map: this layer";
pub const UNMARK: &str = "Normal map: plain layer";
pub const NORMALISE: &str = "Normal map: normalise";
pub const FROM_HEIGHT: &str = "Normal map: from height";
pub const FROM_SHAPE: &str = "Normal map: from shape and shading";
/// `Normal map: mode <auto|direction|flat>`
pub const MODE: &str = "Normal map: mode ";
/// `Normal map: strength <0–1>`, `…lean <deg>`, `…depth <k>`, `…light <x> <y> <z>`
pub const STRENGTH: &str = "Normal map: strength ";
pub const LEAN: &str = "Normal map: lean ";
pub const DEPTH: &str = "Normal map: depth ";
pub const LIGHT: &str = "Normal map: light ";
/// File: save the normal map as a PNG (asks where)
pub const EXPORT: &str = "Export the normal map…";

/// The suffix a normal map's file gets beside the picture's.
pub const SUFFIX: &str = "_normal";

/// `path` with `_normal` before its extension (`hero.png` → `hero_normal.png`).
pub fn beside(path: &std::path::Path) -> std::path::PathBuf {
    let stem = path
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|| "picture".into());
    path.with_file_name(format!("{stem}{SUFFIX}.png"))
}

/// The active layer, if it's a normal-map layer.
pub fn active(e: &Engine, s: &State) -> Option<u32> {
    let id = e.painter.active_layer();
    s.normals.layers.contains(&id).then_some(id)
}

/// Whether the press goes to the normal brush (the Brush, on a normal-map layer).
pub fn takes(e: &Engine, s: &State) -> bool {
    s.tool == Tool::Brush && s.hose.is_none() && !s.pixel.on && active(e, s).is_some()
}

/// The normal a dab paints: from the pen's tilt, the stroke's direction (`dir`: on screen,
/// y down), or flat.
pub fn dab_normal(n: &NormalMaps, tilt: (f32, f32), dir: Option<(f32, f32)>) -> [f32; 3] {
    let lean = n.lean.clamp(0.0, 85.0).to_radians();
    let tilted = (tilt.0 * tilt.0 + tilt.1 * tilt.1).sqrt() > 0.05;
    let facing = |dx: f32, dy: f32| {
        let l = (dx * dx + dy * dy).sqrt();
        if l < 1e-6 {
            return [0.0, 0.0, 1.0];
        }
        // (on screen y is down; a normal's y is up)
        [dx / l * lean.sin(), -dy / l * lean.sin(), lean.cos()]
    };
    match n.mode {
        Mode::Flat => [0.0, 0.0, 1.0],
        Mode::Auto if tilted => facing(tilt.0, tilt.1),
        _ => match dir {
            Some((dx, dy)) => facing(dx, dy),
            None => [0.0, 0.0, 1.0],
        },
    }
}

/// A normal stroke in progress: its dabs so far, the painter's step showing them, and where
/// the last dab went.
#[derive(Debug, Clone, Default)]
pub struct NormalStroke {
    dabs: Vec<NormalDab>,
    shown: Option<u64>,
    last: (f32, f32),
    dir: Option<(f32, f32)>,
}

/// The normal brush: dabs a quarter of their size apart along the stroke.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, p: Sample) {
    let radius = (s.brush_px() / 2.0).max(1.0);
    let dab = |n: &NormalMaps, at: (f32, f32), tilt, dir| NormalDab {
        x: at.0,
        y: at.1,
        radius,
        hardness: 0.6,
        normal: dab_normal(n, tilt, dir),
        strength: n.strength * (0.4 + 0.6 * p.pressure.clamp(0.0, 1.0)),
    };
    match phase {
        Phase::Down => {
            let first = dab(&s.normals, (p.x, p.y), p.tilt, None);
            e.normal_stroke = Some(NormalStroke {
                // (direction: not known until it moves)
                dabs: if s.normals.mode == Mode::Direction && first.normal == [0.0, 0.0, 1.0] {
                    Vec::new()
                } else {
                    vec![first]
                },
                shown: None,
                last: (p.x, p.y),
                dir: None,
            });
        }
        Phase::Move | Phase::Up => {
            let Some(st) = e.normal_stroke.as_mut() else {
                return;
            };
            let (dx, dy) = (p.x - st.last.0, p.y - st.last.1);
            let d = (dx * dx + dy * dy).sqrt();
            let step = (radius * 0.25).max(0.75);
            if d >= step {
                // (the direction smoothed a little: a shaky hand doesn't zigzag it)
                let now = (dx / d, dy / d);
                let dir = match st.dir {
                    Some(o) => {
                        let m = (o.0 * 0.5 + now.0 * 0.5, o.1 * 0.5 + now.1 * 0.5);
                        let l = (m.0 * m.0 + m.1 * m.1).sqrt().max(1e-6);
                        (m.0 / l, m.1 / l)
                    }
                    None => now,
                };
                st.dir = Some(dir);
                let n = (d / step).floor() as usize;
                for k in 1..=n {
                    let t = k as f32 * step / d;
                    let at = (st.last.0 + dx * t, st.last.1 + dy * t);
                    st.dabs.push(dab(&s.normals, at, p.tilt, Some(dir)));
                }
                let t = n as f32 * step / d;
                st.last = (st.last.0 + dx * t, st.last.1 + dy * t);
            }
        }
    }
    let Some(mut st) = e.normal_stroke.take() else {
        return;
    };
    if let Some(edits) = st.shown.take() {
        e.painter.take_back(edits);
    }
    if e.painter.normal_dabs(&st.dabs) {
        st.shown = Some(e.painter.edits());
    }
    if phase == Phase::Up {
        if st.shown.is_some() {
            s.tooling.history_done += 1;
            s.project.unsaved = true;
        }
    } else {
        e.normal_stroke = Some(st);
    }
}

/// Every normal of `rgba` (straight RGBA8) made unit length again; how many changed.
pub fn normalise_rgba(rgba: &mut [u8]) -> usize {
    let mut n = 0;
    for p in rgba.as_chunks_mut::<4>().0 {
        if p[3] == 0 {
            continue;
        }
        let c = nm::encode(nm::decode([p[0], p[1], p[2]]));
        if c != [p[0], p[1], p[2]] {
            p[..3].copy_from_slice(&c);
            n += 1;
        }
    }
    n
}

/// Normals from a height field (`h`: 0–1 a pixel, `w` × `ht`), `depth` times as steep,
/// see-through where `alpha` is 0. Green up.
pub fn from_heights(h: &[f32], alpha: &[u8], w: usize, ht: usize, depth: f32) -> Vec<u8> {
    let at = |x: isize, y: isize| -> f32 {
        let x = x.clamp(0, w as isize - 1) as usize;
        let y = y.clamp(0, ht as isize - 1) as usize;
        h[y * w + x]
    };
    // (how steep: a full black-to-white step across a few pixels leans well over)
    let k = depth.max(0.0) * 4.0;
    let mut out = vec![0u8; w * ht * 4];
    for y in 0..ht {
        for x in 0..w {
            let i = y * w + x;
            if alpha[i] == 0 {
                continue;
            }
            let (xi, yi) = (x as isize, y as isize);
            // Sobel: how the height changes across and down
            let dx = (at(xi + 1, yi - 1) + 2.0 * at(xi + 1, yi) + at(xi + 1, yi + 1))
                - (at(xi - 1, yi - 1) + 2.0 * at(xi - 1, yi) + at(xi - 1, yi + 1));
            let dy = (at(xi - 1, yi + 1) + 2.0 * at(xi, yi + 1) + at(xi + 1, yi + 1))
                - (at(xi - 1, yi - 1) + 2.0 * at(xi, yi - 1) + at(xi + 1, yi - 1));
            // the surface faces away from its slope; down the picture is minus y
            let c = nm::encode([-dx * k / 8.0, dy * k / 8.0, 1.0]);
            out[i * 4..i * 4 + 3].copy_from_slice(&c);
            out[i * 4 + 3] = alpha[i];
        }
    }
    out
}

/// A box blur of `v` (`w` × `h`), `r` pixels each way, twice (near a Gaussian).
fn blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return v.to_vec();
    }
    let pass = |src: &[f32], horiz: bool| -> Vec<f32> {
        let mut out = vec![0.0; src.len()];
        let (n, m) = if horiz { (h, w) } else { (w, h) };
        for a in 0..n {
            let idx = |b: usize| if horiz { a * w + b } else { b * w + a };
            let mut sum = 0.0;
            let mut count = 0.0;
            for b in 0..=r.min(m - 1) {
                sum += src[idx(b)];
                count += 1.0;
            }
            for b in 0..m {
                out[idx(b)] = sum / count;
                if b + r + 1 < m {
                    sum += src[idx(b + r + 1)];
                    count += 1.0;
                }
                if b >= r {
                    sum -= src[idx(b - r)];
                    count -= 1.0;
                }
            }
        }
        out
    };
    let mut x = v.to_vec();
    for _ in 0..2 {
        x = pass(&x, true);
        x = pass(&x, false);
    }
    x
}

/// How far each painted pixel is from the picture's edge (see-through), in pixels, up to
/// `cap` (a chamfer distance: close enough to round).
fn edge_distance(alpha: &[u8], w: usize, h: usize, cap: f32) -> Vec<f32> {
    let mut d: Vec<f32> = alpha
        .iter()
        .map(|&a| if a == 0 { 0.0 } else { cap })
        .collect();
    let (a, b) = (1.0f32, std::f32::consts::SQRT_2);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if d[i] == 0.0 {
                continue;
            }
            let mut m = d[i];
            // (the canvas's own edge counts as an edge)
            if x == 0 || y == 0 {
                m = m.min(a);
            }
            if x > 0 {
                m = m.min(d[i - 1] + a);
            }
            if y > 0 {
                m = m.min(d[i - w] + a);
                if x > 0 {
                    m = m.min(d[i - w - 1] + b);
                }
                if x + 1 < w {
                    m = m.min(d[i - w + 1] + b);
                }
            }
            d[i] = m;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if d[i] == 0.0 {
                continue;
            }
            let mut m = d[i];
            if x + 1 == w || y + 1 == h {
                m = m.min(a);
            }
            if x + 1 < w {
                m = m.min(d[i + 1] + a);
            }
            if y + 1 < h {
                m = m.min(d[i + w] + a);
                if x + 1 < w {
                    m = m.min(d[i + w + 1] + b);
                }
                if x > 0 {
                    m = m.min(d[i + w - 1] + b);
                }
            }
            d[i] = m;
        }
    }
    d
}

/// The lightness (0–1, Rec. 709 on the encoded values) and see-through-ness of a picture.
fn lightness(rgba: &[u8]) -> (Vec<f32>, Vec<u8>) {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            (
                (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0,
                p[3],
            )
        })
        .unzip()
}

/// A normal map from a picture's lightness as height (light is high).
pub fn make_from_height(rgba: &[u8], w: usize, h: usize, depth: f32) -> Vec<u8> {
    let (l, a) = lightness(rgba);
    let l = blur(&l, w, h, 1);
    from_heights(&l, &a, w, h, depth)
}

/// A normal map from a picture's shape and shading: a rounded "pillow" from its outline
/// (so a flat-coloured sprite still looks round), with its shading as smaller bumps on top.
pub fn make_from_shape(rgba: &[u8], w: usize, h: usize, depth: f32) -> Vec<u8> {
    let (l, a) = lightness(rgba);
    let cap = ((w.max(h) as f32) * 0.06).clamp(4.0, 64.0);
    let d = edge_distance(&a, w, h, cap);
    let r = (cap / 4.0).round() as usize;
    let pillow: Vec<f32> = d
        .iter()
        .map(|&d| {
            let t = (d / cap).clamp(0.0, 1.0);
            // a quarter circle: steep at the edge, flat on top
            (1.0 - (1.0 - t) * (1.0 - t)).sqrt()
        })
        .collect();
    let pillow = blur(&pillow, w, h, r.max(1));
    let shade = blur(&l, w, h, r.max(1));
    // (the pillow is as tall as the edge is wide: in the same units as the shading)
    let heights: Vec<f32> = pillow
        .iter()
        .zip(&shade)
        .map(|(p, s)| p * cap / 8.0 + s * 0.6)
        .collect();
    from_heights(&heights, &a, w, h, depth)
}

/// The picture lit through its normals (`colour`, `normal`: straight RGBA8, `w` × `h`),
/// the light at `light` (across, down: 0–1 of the picture; height: 0–1 of its longer
/// side). Where there's no normal map the picture shows flat, lit the same.
pub fn lit(colour: &[u8], normal: &[u8], w: u32, h: u32, light: [f32; 3]) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let size = w.max(h) as f32;
    let (lx, ly, lz) = (
        light[0] * w as f32,
        light[1] * h as f32,
        light[2].max(0.02) * size,
    );
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let c = &colour[i..i + 4];
            let nv = &normal[i..i + 4];
            let n = if nv[3] > 0 {
                nm::decode([nv[0], nv[1], nv[2]])
            } else {
                [0.0, 0.0, 1.0]
            };
            // towards the light (y up, as the normals)
            let v = [lx - x as f32, y as f32 - ly, lz];
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
            let diffuse = ((n[0] * v[0] + n[1] * v[1] + n[2] * v[2]) / l).max(0.0);
            let k = 0.22 + 0.95 * diffuse;
            for q in 0..3 {
                out[i + q] = (c[q] as f32 * k).round().clamp(0.0, 255.0) as u8;
            }
            out[i + 3] = c[3];
        }
    }
    out
}

/// The current frame's drawings, as the painter pairs them.
fn pairs_now(s: &State) -> Vec<u32> {
    super::frames::cuts::pairs_at(s, (s.cuts.scene, s.cuts.cut, s.frame))
}

/// The layers that aren't normal maps (left out of a normal map's own picture).
fn others(e: &Engine, s: &State) -> Vec<u32> {
    e.painter
        .layers()
        .iter()
        .map(|l| l.id)
        .filter(|id| !s.normals.layers.contains(id))
        .collect()
}

/// The picture now without its normal maps, and its normal maps alone (straight RGBA8, a
/// `shrink`th of the canvas each way).
pub fn pictures(e: &mut Engine, s: &State, shrink: u32) -> (Vec<u8>, Vec<u8>) {
    let pairs = pairs_now(s);
    let ds: Vec<u32> = pairs.chunks(2).filter_map(|c| c.get(1).copied()).collect();
    super::frames::load_drawings(e, &ds);
    let colour = e
        .painter
        .render_frame_alpha(&pairs, shrink, &s.normals.layers);
    let normal = e.painter.render_frame_alpha(&pairs, shrink, &others(e, s));
    (colour, normal)
}

/// The window's pictures made (again).
fn refresh(e: &mut Engine, s: &mut State) {
    let (w, h) = (e.painter.width(), e.painter.height());
    let shrink = w.max(h).div_ceil(520).max(1);
    let (colour, normal) = pictures(e, s, shrink);
    let (pw, ph) = (w.div_ceil(shrink), h.div_ceil(shrink));
    let ok = colour.len() == (pw * ph * 4) as usize && normal.len() == colour.len();
    let at = e.painter.undo_depth();
    if let Some(ui) = s.normal_ui.as_mut() {
        if ok {
            ui.w = pw;
            ui.h = ph;
            ui.colour = colour;
            ui.normal = normal;
        }
        ui.at = at;
    }
}

/// While the window's open: its pictures follow the drawing.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = s.normal_ui.as_ref() else {
        return false;
    };
    if ui.at == e.painter.undo_depth() && !ui.colour.is_empty() || e.normal_stroke.is_some() {
        return false;
    }
    refresh(e, s);
    true
}

/// Writes the current frame's normal maps as a PNG at `path`.
pub fn save_png(e: &mut Engine, s: &State, path: &std::path::Path) -> Result<(), String> {
    if s.normals.layers.is_empty() {
        return Err("there's no normal-map layer".into());
    }
    let (_, normal) = pictures(e, s, 1);
    let (w, h) = (e.painter.width(), e.painter.height());
    image::save_buffer(path, &normal, w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

/// A new layer above the active one, given `rgba` (or left empty), as a normal map; made
/// the active one. Its id (0: none could be made).
fn new_layer(e: &mut Engine, s: &mut State) -> u32 {
    super::tools::new_named_layer(e, s, "Normal map");
    let id = e.painter.active_layer();
    if !s.normals.layers.contains(&id) {
        s.normals.layers.push(id);
    }
    id
}

/// The active normal-map layer's drawing replaced by `make(picture)` (the picture now,
/// without its normal maps). One undo step.
fn make_from(
    e: &mut Engine,
    s: &mut State,
    id: u32,
    make: impl Fn(&[u8], usize, usize, f32) -> Vec<u8>,
) -> bool {
    let (colour, _) = pictures(e, s, 1);
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    if colour.len() != w * h * 4 {
        return false;
    }
    let rgba = make(&colour, w, h, s.normals.depth);
    e.painter.replace_layer_rgba(id, &rgba, true)
}

/// What the interface asked for. Returns whether it was this part's.
pub fn apply(e: &mut Engine, s: &mut State, a: &str) -> bool {
    let done = |s: &mut State, note: &str| {
        s.tooling.history_done += 1;
        s.project.unsaved = true;
        s.project.note = note.into();
        if let Some(ui) = s.normal_ui.as_mut() {
            ui.note = note.into();
        }
    };
    let say = |s: &mut State, note: &str| {
        s.project.note = note.into();
        if let Some(ui) = s.normal_ui.as_mut() {
            ui.note = note.into();
        }
    };
    match a {
        OPEN => {
            if s.normal_ui.is_none() {
                s.normal_ui = Some(NormalUi::default());
                refresh(e, s);
            }
        }
        CLOSE => s.normal_ui = None,
        NEW => {
            super::tools::apply(
                e,
                s,
                &crate::state::Action::Other("Transform: commit".into()),
            );
            let depth = e.painter.undo_depth();
            let (colour, _) = pictures(e, s, 1);
            let id = new_layer(e, s);
            // flat wherever the picture is painted
            let mut rgba = colour;
            for p in rgba.as_chunks_mut::<4>().0 {
                if p[3] > 0 {
                    p[..3].copy_from_slice(&nm::FLAT);
                    p[3] = 255;
                }
            }
            e.painter.replace_layer_rgba(id, &rgba, true);
            while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
            e.frames.undo.join = true;
            super::frames::sync(e, s);
            done(
                s,
                "Normal-map layer added: paint on it with the Brush, or make it from the picture.",
            );
        }
        MARK => {
            let id = e.painter.active_layer();
            if !s.normals.layers.contains(&id) {
                s.normals.layers.push(id);
                s.project.unsaved = true;
            }
            say(
                s,
                "This layer is a normal map now: the Brush paints normals on it.",
            );
        }
        UNMARK => {
            let id = e.painter.active_layer();
            if s.normals.layers.contains(&id) {
                s.normals.layers.retain(|l| *l != id);
                s.project.unsaved = true;
            }
            say(s, "A plain layer again.");
        }
        NORMALISE | FROM_HEIGHT | FROM_SHAPE => {
            let Some(id) = active(e, s) else {
                say(s, "Pick a normal-map layer first.");
                return true;
            };
            let changed = match a {
                NORMALISE => {
                    let mut px = e.painter.layer_rgba(id);
                    normalise_rgba(&mut px) > 0 && e.painter.replace_layer_rgba(id, &px, true)
                }
                FROM_HEIGHT => make_from(e, s, id, make_from_height),
                _ => make_from(e, s, id, make_from_shape),
            };
            if changed {
                done(
                    s,
                    match a {
                        NORMALISE => "Normalised: every normal is the right length again.",
                        FROM_HEIGHT => "Made from the picture's light and dark, as height.",
                        _ => "Made from the picture's shape and shading.",
                    },
                );
            } else {
                say(s, "Nothing to change.");
            }
        }
        x if x.starts_with(MODE) => {
            let m = match x[MODE.len()..].trim() {
                "direction" => Mode::Direction,
                "flat" => Mode::Flat,
                _ => Mode::Auto,
            };
            if s.normals.mode != m {
                s.normals.mode = m;
                s.project.unsaved = true;
            }
        }
        x if x.starts_with(STRENGTH) || x.starts_with(LEAN) || x.starts_with(DEPTH) => {
            let (key, rest) = x.split_at(x.rfind(' ').map_or(0, |i| i + 1));
            let Ok(v) = rest.parse::<f32>() else {
                return true;
            };
            if !v.is_finite() {
                return true;
            }
            match key.trim_end() {
                k if k == STRENGTH.trim_end() => s.normals.strength = v.clamp(0.05, 1.0),
                k if k == LEAN.trim_end() => s.normals.lean = v.clamp(5.0, 85.0),
                _ => s.normals.depth = v.clamp(0.1, 4.0),
            }
            s.project.unsaved = true;
        }
        x if x.starts_with(LIGHT) => {
            let v: Vec<f32> = x[LIGHT.len()..]
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .filter(|v: &f32| v.is_finite())
                .collect();
            if let [lx, ly, lz] = v[..] {
                s.normals.light = [
                    lx.clamp(-0.5, 1.5),
                    ly.clamp(-0.5, 1.5),
                    lz.clamp(0.02, 2.0),
                ];
            }
        }
        _ => return false,
    }
    true
}

/// The settings and layers as the file keeps them (`extra.normalMaps`, by the file's layer
/// ids); None when there are none and the settings are as usual.
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<Value> {
    let layers: Vec<u32> = s.normals.layers.iter().filter_map(|l| fid(*l)).collect();
    let mut settings = s.normals.clone();
    settings.layers.clear();
    if layers.is_empty() && settings == NormalMaps::default() {
        return None;
    }
    let mut v = serde_json::to_value(&settings).ok()?;
    v["layers"] = json!(layers);
    Some(v)
}

pub fn from_json(v: Option<&Value>, pid: impl Fn(u32) -> Option<u32>) -> NormalMaps {
    let Some(v) = v else {
        return NormalMaps::default();
    };
    let mut n: NormalMaps = serde_json::from_value(v.clone()).unwrap_or_default();
    n.layers = v
        .get("layers")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| pid(u32::try_from(x.as_u64()?).ok()?))
                .collect()
        })
        .unwrap_or_default();
    let d = NormalMaps::default();
    let ok = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
    n.strength = ok(n.strength, 0.05, 1.0, d.strength);
    n.lean = ok(n.lean, 5.0, 85.0, d.lean);
    n.depth = ok(n.depth, 0.1, 4.0, d.depth);
    n.light = [
        ok(n.light[0], -0.5, 1.5, d.light[0]),
        ok(n.light[1], -0.5, 1.5, d.light[1]),
        ok(n.light[2], 0.02, 2.0, d.light[2]),
    ];
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brush_normal_leans_where_the_pen_tilts_or_the_stroke_goes() {
        let n = NormalMaps::default();
        // tilted right: faces right; to the top of the screen (−y): faces up (green up)
        let r = dab_normal(&n, (0.8, 0.0), None);
        assert!(r[0] > 0.6 && r[1].abs() < 1e-4 && r[2] > 0.6);
        let up = dab_normal(&n, (0.0, -0.8), None);
        assert!(up[1] > 0.6, "{up:?}");
        // a mouse: the stroke's direction
        let d = dab_normal(&n, (0.0, 0.0), Some((0.0, 1.0)));
        assert!(d[1] < -0.6, "moving down the screen faces down: {d:?}");
        // direction mode ignores the tilt; flat is flat
        let m = NormalMaps {
            mode: Mode::Direction,
            ..n.clone()
        };
        assert!(dab_normal(&m, (0.8, 0.0), Some((-1.0, 0.0)))[0] < -0.6);
        let f = NormalMaps {
            mode: Mode::Flat,
            ..n
        };
        assert_eq!(
            dab_normal(&f, (0.8, 0.0), Some((1.0, 0.0))),
            [0.0, 0.0, 1.0]
        );
    }

    /// A dome of height (light in the middle) on a 33 × 33 picture.
    fn dome() -> (Vec<u8>, usize) {
        let n = 33;
        let mut px = vec![0u8; n * n * 4];
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f32 - 16.0, y as f32 - 16.0);
                let r = (dx * dx + dy * dy).sqrt() / 16.0;
                if r <= 1.0 {
                    let v = ((1.0 - r * r).sqrt() * 255.0) as u8;
                    px[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
                }
            }
        }
        (px, n)
    }

    #[test]
    fn made_from_height_a_dome_faces_out_from_its_middle_green_up() {
        let (px, n) = dome();
        let out = make_from_height(&px, n, n, 1.0);
        let at = |x: usize, y: usize| {
            let i = (y * n + x) * 4;
            nm::decode([out[i], out[i + 1], out[i + 2]])
        };
        assert!(at(16, 16)[2] > 0.95, "the top faces the viewer");
        assert!(
            at(26, 16)[0] > 0.2,
            "the right side faces right: {:?}",
            at(26, 16)
        );
        assert!(at(6, 16)[0] < -0.2, "the left side faces left");
        // the top of the picture (small y) faces up: green above the middle
        assert!(at(16, 6)[1] > 0.2, "up is green up: {:?}", at(16, 6));
        assert!(at(16, 26)[1] < -0.2);
        // outside the picture: nothing
        assert_eq!(out[3], 0);
    }

    #[test]
    fn made_from_shape_a_flat_disc_still_comes_out_round() {
        let n = 41;
        let mut px = vec![0u8; n * n * 4];
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f32 - 20.0, y as f32 - 20.0);
                if (dx * dx + dy * dy).sqrt() <= 18.0 {
                    px[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&[200, 60, 60, 255]);
                }
            }
        }
        let out = make_from_shape(&px, n, n, 1.0);
        let at = |x: usize, y: usize| {
            let i = (y * n + x) * 4;
            nm::decode([out[i], out[i + 1], out[i + 2]])
        };
        assert!(
            at(36, 20)[0] > 0.15,
            "the right edge faces right: {:?}",
            at(36, 20)
        );
        assert!(at(4, 20)[0] < -0.15);
        assert!(at(20, 4)[1] > 0.15, "the top edge faces up");
        assert!(at(20, 20)[2] > 0.9, "the middle faces the viewer");
    }

    #[test]
    fn a_light_on_the_right_lights_normals_facing_right() {
        let colour = vec![200u8; 2 * 4];
        let mut normal = vec![0u8; 2 * 4];
        normal[..3].copy_from_slice(&nm::encode([0.8, 0.0, 0.6]));
        normal[3] = 255;
        normal[4..7].copy_from_slice(&nm::encode([-0.8, 0.0, 0.6]));
        normal[7] = 255;
        let out = lit(&colour, &normal, 2, 1, [10.0, 0.0, 0.1]);
        assert!(out[0] > out[4] + 60, "right-facing is lit: {out:?}");
        // the light on the left: the other way round
        let out = lit(&colour, &normal, 2, 1, [-10.0, 0.0, 0.1]);
        assert!(out[4] > out[0] + 60);
        // above (top of the picture, small y): normals facing up (green up) are lit
        let mut up = vec![0u8; 8];
        up[..3].copy_from_slice(&nm::encode([0.0, 0.8, 0.6]));
        up[3] = 255;
        up[4..7].copy_from_slice(&nm::encode([0.0, -0.8, 0.6]));
        up[7] = 255;
        let out = lit(&colour, &up, 2, 1, [0.5, -10.0, 0.1]);
        assert!(
            out[0] > out[4] + 60,
            "green up faces the light above: {out:?}"
        );
    }

    #[test]
    fn normalising_puts_lengths_right() {
        let mut px = vec![200, 200, 200, 255, 128, 128, 255, 255, 9, 9, 9, 0];
        assert_eq!(normalise_rgba(&mut px), 1);
        let n = [px[0], px[1], px[2]].map(|v| v as f32 / 255.0 * 2.0 - 1.0);
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((l - 1.0).abs() < 0.02);
        assert_eq!(&px[4..8], &[128, 128, 255, 255], "flat stays");
        assert_eq!(&px[8..], &[9, 9, 9, 0], "see-through is left");
    }

    #[test]
    fn the_file_keeps_the_layers_and_settings() {
        let mut s = State::demo();
        assert!(to_json(&s, Some).is_none());
        s.normals.layers = vec![4, 7];
        s.normals.mode = Mode::Direction;
        s.normals.depth = 2.0;
        let v = to_json(&s, |id| Some(id * 10)).unwrap();
        assert_eq!(v["layers"], json!([40, 70]));
        let back = from_json(Some(&v), |f| Some(f / 10));
        assert_eq!(back.layers, vec![4, 7]);
        assert_eq!(back.mode, Mode::Direction);
        assert_eq!(back.depth, 2.0);
        assert_eq!(
            beside(std::path::Path::new("/a/hero.png")),
            std::path::Path::new("/a/hero_normal.png")
        );
    }
}
