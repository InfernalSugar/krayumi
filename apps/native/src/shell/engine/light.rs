//! Shadows from a light direction (S23-T32): the first pass of cel shading made for every
//! frame at once. Set where the light comes from (and key it, so it can swing round over the
//! cut); Krayumi proposes the shadow side and the highlight side of every flat colour area,
//! on every frame, as plain paint on the Shadow and Highlight layers (their own tones), so
//! each can still be painted over, rubbed out or redrawn.
//!
//! - **The areas** are those the line art closes off, where the colour layer is painted
//!   (the Fill's own shapes: lines thickened a pixel).
//! - **The shadow** of an area is the part of it facing away from the light: the area moved
//!   towards the light by `depth` of its own length along the light leaves it uncovered. The
//!   **highlight** is the same towards the light, thinner. Both are tucked under the lines,
//!   so no gap shows between them and the ink.
//! - **The light** is an angle (0° from the right, 90° from above), keyed on cut frames and
//!   eased between keys the short way round; with no keys, the one angle for all of it.
//! - **Apply** writes the Shadow and Highlight drawings of the frames picked (or the whole
//!   cut), each held as long as its line drawing (their own drawing each: one shared with
//!   other line drawings is copied first). What was on them on those frames is replaced. One
//!   undo step. Without Shadow and Highlight layers over the colour, they're made (as Add
//!   shadow layer does).
//!
//! Actions: `Light and shadow…`, `Light: close`, `Light: angle <degrees>`, `Light: key`
//! (the angle keyed on the frame on show), `Light: unkey <frame>`, `Light: depth <0.05–0.9>`,
//! `Light: highlights on|off`, `Light: apply`.

use std::collections::HashSet;

use super::Engine;
use super::frames;
use super::tools::colour::{colour_for, regions, walls};
use crate::state::State;

pub const OPEN: &str = "Light and shadow…";
pub const CLOSE: &str = "Light: close";
pub const PREFIX: &str = "Light: ";
/// (spelt out: practice checks look for them)
pub const APPLY: &str = "Light: apply";
pub const ANGLE: &str = "Light: angle ";
pub const KEY: &str = "Light: key";
/// Areas smaller than this (px) get no shadow.
pub const LEAST_AREA: usize = 48;
/// The highlight's depth, as a share of the shadow's.
pub const LIGHT_SHARE: f32 = 0.4;

/// The card's state ([`State::light`]).
#[derive(Debug, Clone, PartialEq)]
pub struct LightUi {
    /// the vector layer and the colour layer (the painter's ids)
    pub lines: u32,
    pub colour: u32,
    /// the frames shaded (cut frames, both in)
    pub from: u32,
    pub to: u32,
    /// where the light comes from (degrees: 0 the right, 90 above), when there are no keys
    pub angle: f32,
    /// the light keyed: (cut frame, degrees), in frame order
    pub keys: Vec<(u32, f32)>,
    /// how deep the shadow reaches into an area (a share of its length along the light)
    pub depth: f32,
    pub highlights: bool,
    /// a drag on the dial under way
    pub dragging: bool,
    pub note: String,
}

impl Default for LightUi {
    fn default() -> Self {
        LightUi {
            lines: 0,
            colour: 0,
            from: 0,
            to: 0,
            angle: 135.0,
            keys: Vec::new(),
            depth: 0.35,
            highlights: true,
            dragging: false,
            note: String::new(),
        }
    }
}

impl LightUi {
    /// The light's angle on cut frame `f` (degrees, 0–360).
    pub fn angle_at(&self, f: u32) -> f32 {
        angle_at(&self.keys, self.angle, f)
    }
}

/// An angle into 0–360.
pub fn wrap(a: f32) -> f32 {
    a.rem_euclid(360.0)
}

/// The light's angle on frame `f`: keyed, eased the short way round between keys (held
/// before the first and after the last); with none, `angle`.
pub fn angle_at(keys: &[(u32, f32)], angle: f32, f: u32) -> f32 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return wrap(angle);
    };
    if f <= first.0 {
        return wrap(first.1);
    }
    if f >= last.0 {
        return wrap(last.1);
    }
    let i = keys.iter().position(|k| k.0 > f).unwrap_or(keys.len() - 1);
    let (a, b) = (keys[i - 1], keys[i]);
    let t = (f - a.0) as f32 / (b.0 - a.0).max(1) as f32;
    // (the short way round)
    let mut d = wrap(b.1 - a.1);
    if d > 180.0 {
        d -= 360.0;
    }
    wrap(a.1 + d * t)
}

/// The way to the light (a unit vector, y down) from an angle.
pub fn towards(angle: f32) -> (f32, f32) {
    let r = angle.to_radians();
    (r.cos(), -r.sin())
}

/// The shadow and highlight of one frame: from its line art and its flats (straight RGBA,
/// `w` wide), the light's way and the depth. Two masks (one byte a pixel: 255 in).
pub fn shade(
    line: &[u8],
    flats: &[u8],
    w: usize,
    to_light: (f32, f32),
    depth: f32,
    highlights: bool,
) -> (Vec<u8>, Vec<u8>) {
    let h = line.len() / 4 / w.max(1);
    let wall = walls(line, w, h, 96, 1);
    let (labels, sizes) = regions(&wall, w);
    let mut outside: HashSet<u32> = HashSet::new();
    for x in 0..w {
        outside.insert(labels[x]);
        outside.insert(labels[(h - 1) * w + x]);
    }
    for y in 0..h {
        outside.insert(labels[y * w]);
        outside.insert(labels[y * w + w - 1]);
    }
    // each area's pixels, painted ones counted
    let mut pixels: Vec<Vec<u32>> = vec![Vec::new(); sizes.len()];
    let mut painted = vec![0u32; sizes.len()];
    for (i, &l) in labels.iter().enumerate() {
        if l == 0 || outside.contains(&l) {
            continue;
        }
        pixels[l as usize].push(i as u32);
        if flats[i * 4 + 3] >= 128 {
            painted[l as usize] += 1;
        }
    }
    let (lx, ly) = to_light;
    let mut shadow = vec![0u8; w * h];
    let mut light = vec![0u8; w * h];
    let inside = |p: (i64, i64), l: u32| {
        p.0 >= 0
            && p.1 >= 0
            && (p.0 as usize) < w
            && (p.1 as usize) < h
            && labels[p.1 as usize * w + p.0 as usize] == l
    };
    for (l, px) in pixels.iter().enumerate() {
        if px.len() < LEAST_AREA || (painted[l] as usize) * 2 < px.len() {
            continue;
        }
        // the area's length along the light
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for &i in px {
            let v = (i as usize % w) as f32 * lx + (i as usize / w) as f32 * ly;
            lo = lo.min(v);
            hi = hi.max(v);
        }
        let len = (hi - lo).max(1.0);
        let d = depth * len;
        let dl = depth * LIGHT_SHARE * len;
        for &i in px {
            let (x, y) = ((i as usize % w) as f32, (i as usize / w) as f32);
            // in shadow: the area moved towards the light doesn't cover it
            let back = ((x - d * lx).round() as i64, (y - d * ly).round() as i64);
            if !inside(back, l as u32) {
                shadow[i as usize] = 255;
            } else if highlights {
                let fore = ((x + dl * lx).round() as i64, (y + dl * ly).round() as i64);
                if !inside(fore, l as u32) {
                    light[i as usize] = 255;
                }
            }
        }
    }
    // tucked under the lines: grown 2 px over the walls (never into another area)
    let tuck = |m: &mut Vec<u8>| {
        let src = m.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if src[i] != 0 || labels[i] != 0 {
                    continue;
                }
                let near = (y.saturating_sub(2)..=(y + 2).min(h - 1)).any(|yy| {
                    (x.saturating_sub(2)..=(x + 2).min(w - 1)).any(|xx| src[yy * w + xx] != 0)
                });
                if near {
                    m[i] = 255;
                }
            }
        }
    };
    tuck(&mut shadow);
    tuck(&mut light);
    (shadow, light)
}

fn track_of(s: &State, layer: u32) -> Option<usize> {
    s.sheet.tracks.iter().position(|t| t.layer == layer)
}

/// The Shadow (Multiply) and Highlight layers clipped over `colour`: the shading layers
/// with a tone right above it.
pub fn shading_layers(e: &Engine, s: &State, colour: u32) -> (Option<u32>, Option<u32>) {
    let ls = e.painter.layers();
    let Some(at) = ls.iter().position(|l| l.id == colour) else {
        return (None, None);
    };
    let (mut dark, mut light) = (None, None);
    for l in ls[at + 1..].iter().take_while(|l| l.props.clip) {
        if !s.tones.contains_key(&l.id) {
            continue;
        }
        if l.props.blend == brush::Blend::Multiply {
            dark = dark.or(Some(l.id));
        } else {
            light = light.or(Some(l.id));
        }
    }
    (dark, light)
}

/// Opens the card for the picked frames (else the whole cut), on the active layer's lines
/// and colour (as the fill check picks them).
pub fn open(e: &mut Engine, s: &mut State) {
    let Some((lines, colour)) = super::fill_check::layers_for(e, s) else {
        s.project.note = "Pick the vector layer (with its colour layer under it) to shade.".into();
        return;
    };
    let (from, to) = s
        .strips
        .range
        .map(|(_, r)| r.clean())
        .map_or((0, s.frames.saturating_sub(1)), |r| (r.from, r.to));
    let was = s.light.take().unwrap_or_default();
    s.light = Some(LightUi {
        lines,
        colour,
        from,
        to,
        note: String::new(),
        dragging: false,
        ..was
    });
}

/// The frames where a new line drawing starts, from `from` to `to`.
fn starts(s: &State, lines: u32, (from, to): (u32, u32)) -> Vec<u32> {
    let Some(li) = track_of(s, lines) else {
        return Vec::new();
    };
    let t = &s.sheet.tracks[li];
    let mut v = Vec::new();
    let mut last = None;
    for f in from..=to {
        let d = t.drawing_at(f);
        if d != 0 && Some(d) != last {
            v.push(f);
        }
        last = Some(d);
    }
    v
}

/// Shades every line drawing of the range on the Shadow (and Highlight) layer. One undo
/// step; how many drawings.
fn apply_light(e: &mut Engine, s: &mut State) -> usize {
    let Some(ui) = s.light.clone() else {
        return 0;
    };
    frames::catch_up(e, s);
    let (Some(li), Some(_)) = (track_of(s, ui.lines), track_of(s, ui.colour)) else {
        return 0;
    };
    let depth0 = e.painter.undo_depth();
    // the shading layers (made where missing)
    let (mut dark, mut light) = shading_layers(e, s, ui.colour);
    if dark.is_none() {
        super::tools::colour::activate(e, s, ui.colour);
        super::tools::colour::add_shade(e, s, false);
        dark = shading_layers(e, s, ui.colour).0;
    }
    if ui.highlights && light.is_none() {
        let above = dark.unwrap_or(ui.colour);
        super::tools::colour::activate(e, s, above);
        super::tools::colour::add_shade(e, s, true);
        light = shading_layers(e, s, ui.colour).1;
    }
    let Some(dark) = dark else {
        return 0;
    };
    let line = s.sheet.tracks[li].clone();
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let mut done = 0;
    for f in starts(s, ui.lines, (ui.from, ui.to)) {
        let (Some(ci), ld) = (track_of(s, ui.colour), line.drawing_at(f)) else {
            continue;
        };
        let cd = s.sheet.tracks[ci].drawing_at(f);
        let lpx = e.drawing_rgba(ld);
        let cpx = if cd == 0 {
            vec![0u8; w * h * 4]
        } else {
            e.drawing_rgba(cd)
        };
        let (sm, lm) = shade(
            &lpx,
            &cpx,
            w,
            towards(ui.angle_at(f)),
            ui.depth,
            ui.highlights,
        );
        let mut targets = vec![(dark, sm)];
        if let Some(l) = light.filter(|_| ui.highlights) {
            targets.push((l, lm));
        }
        for (layer, mask) in targets {
            let Some(ti) = track_of(s, layer) else {
                continue;
            };
            let tone = s.tones.get(&layer).copied().unwrap_or([0x80, 0x80, 0x80]);
            let mut make = |from: u32| {
                if from != 0 {
                    frames::load_drawings(e, &[from]);
                    e.painter.copy_drawing(from)
                } else {
                    e.painter.new_drawing()
                }
            };
            let d = colour_for(&mut s.sheet.tracks[ti], &line, f, &mut make);
            if d == 0 {
                continue;
            }
            let px: Vec<u8> = mask
                .iter()
                .flat_map(|&m| {
                    if m != 0 {
                        [tone[0], tone[1], tone[2], 255]
                    } else {
                        [0, 0, 0, 0]
                    }
                })
                .collect();
            frames::load_drawings(e, &[d]);
            e.painter.show_drawings(&[layer, d]);
            if e.painter.replace_layer_rgba(layer, &px, true) {
                done += 1;
            }
        }
    }
    // all of it one step (the layers made, every drawing, the timeline's changes)
    while e.painter.undo_depth() > depth0 + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    frames::sync(e, s);
    frames::show(e, s);
    if let Some(ui) = s.light.as_mut() {
        ui.note = if done == 0 {
            "Nothing to shade: are the areas closed and painted?".into()
        } else {
            format!(
                "Shaded {done} drawing{} (one undo step).",
                if done == 1 { "" } else { "s" }
            )
        };
    }
    s.project.unsaved = true;
    done
}

/// Opens, closes, changes or applies. Returns whether it was its action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    if name == CLOSE {
        s.light = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.light.is_none() {
        return true;
    }
    let frame = s.frame;
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    match word {
        "apply" => {
            apply_light(e, s);
        }
        _ => {
            let Some(ui) = s.light.as_mut() else {
                return true;
            };
            match word {
                "angle" => {
                    if let Ok(a) = arg.trim().parse::<f32>()
                        && a.is_finite()
                    {
                        let a = wrap(a);
                        // (with keys: the key on this frame changes, or one is made)
                        if ui.keys.is_empty() {
                            ui.angle = a;
                        } else {
                            set_key(&mut ui.keys, frame, a);
                        }
                    }
                }
                "key" => {
                    let a = ui.angle_at(frame);
                    set_key(&mut ui.keys, frame, a);
                }
                "unkey" => {
                    if let Ok(f) = arg.trim().parse::<u32>() {
                        let a = ui.angle_at(f);
                        ui.keys.retain(|k| k.0 != f);
                        if ui.keys.is_empty() {
                            ui.angle = a;
                        }
                    }
                }
                "depth" => {
                    if let Ok(d) = arg.trim().parse::<f32>()
                        && d.is_finite()
                    {
                        ui.depth = d.clamp(0.05, 0.9);
                    }
                }
                "highlights" => ui.highlights = arg.trim() != "off",
                _ => {}
            }
        }
    }
    true
}

/// A key on `f` (replacing one there), in frame order.
fn set_key(keys: &mut Vec<(u32, f32)>, f: u32, a: f32) {
    keys.retain(|k| k.0 != f);
    keys.push((f, wrap(a)));
    keys.sort_by_key(|k| k.0);
}

/// A small picture of a ball shaded with the light at `angle` (`n` × `n`, RGBA): the card's
/// preview.
pub fn preview(
    n: u32,
    angle: f32,
    depth: f32,
    highlights: bool,
    tones: ([u8; 3], [u8; 3]),
) -> Vec<u8> {
    let w = n as usize;
    let mut line = vec![0u8; w * w * 4];
    let mut flats = vec![0u8; w * w * 4];
    let c = (w as f32 - 1.0) / 2.0;
    let r = w as f32 * 0.42;
    for y in 0..w {
        for x in 0..w {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            let o = (y * w + x) * 4;
            if (d - r).abs() < 1.2 {
                line[o..o + 4].copy_from_slice(&[0x16, 0x16, 0x1A, 255]);
            } else if d < r {
                flats[o..o + 4].copy_from_slice(&[0xF2, 0xC9, 0xA0, 255]);
            }
        }
    }
    let (sm, lm) = shade(&line, &flats, w, towards(angle), depth, highlights);
    let mut out = vec![0u8; w * w * 4];
    for i in 0..w * w {
        let o = i * 4;
        let mut px = if flats[o + 3] > 0 {
            [0xF2, 0xC9, 0xA0]
        } else {
            [0xFB, 0xF8, 0xF3]
        };
        if sm[i] != 0 && flats[o + 3] > 0 {
            // multiply
            px = [0, 1, 2].map(|k| (px[k] as u32 * tones.0[k] as u32 / 255) as u8);
        } else if lm[i] != 0 && flats[o + 3] > 0 {
            // screen
            px = [0, 1, 2]
                .map(|k| 255 - ((255 - px[k] as u32) * (255 - tones.1[k] as u32) / 255) as u8);
        }
        if line[o + 3] > 0 {
            px = [0x16, 0x16, 0x1A];
        }
        out[o..o + 4].copy_from_slice(&[px[0], px[1], px[2], 255]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::{Cel, Mark};
    use std::time::Instant;

    const W: u32 = 160;
    const H: u32 = 120;

    /// A ball at `cx`, line and flats.
    fn ball(cx: f32) -> (Vec<u8>, Vec<u8>) {
        let mut line = vec![0u8; (W * H * 4) as usize];
        let mut flats = line.clone();
        for y in 0..H {
            for x in 0..W {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - 60.0).powi(2)).sqrt();
                let o = ((y * W + x) * 4) as usize;
                if (d - 30.0).abs() < 1.2 {
                    line[o..o + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
                if d < 31.0 {
                    flats[o..o + 4].copy_from_slice(&[0xF2, 0xC9, 0xA0, 255]);
                }
            }
        }
        (line, flats)
    }

    fn middle(m: &[u8]) -> (f32, f32) {
        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
        for (i, &v) in m.iter().enumerate() {
            if v != 0 {
                sx += (i % W as usize) as f32;
                sy += (i / W as usize) as f32;
                n += 1.0;
            }
        }
        (sx / n, sy / n)
    }

    #[test]
    fn the_shadow_is_on_the_side_away_from_the_light() {
        let (l, f) = ball(80.0);
        // light from the left: shadow on the right, highlight on the left
        let (s, h) = shade(&l, &f, W as usize, towards(180.0), 0.35, true);
        assert!(middle(&s).0 > 88.0, "{:?}", middle(&s));
        assert!(middle(&h).0 < 72.0, "{:?}", middle(&h));
        // from above: shadow below
        let (s, _) = shade(&l, &f, W as usize, towards(90.0), 0.35, false);
        assert!(middle(&s).1 > 70.0);
        // deeper reaches further in
        let n = |m: &[u8]| m.iter().filter(|&&v| v != 0).count();
        let (a, _) = shade(&l, &f, W as usize, towards(0.0), 0.2, false);
        let (b, _) = shade(&l, &f, W as usize, towards(0.0), 0.5, false);
        assert!(n(&b) > n(&a));
    }

    #[test]
    fn keyed_light_eases_the_short_way_round() {
        let keys = vec![(0, 350.0), (10, 10.0)];
        assert!((angle_at(&keys, 0.0, 5) - 0.0).abs() < 1e-3);
        assert_eq!(angle_at(&keys, 0.0, 20), 10.0);
        assert_eq!(angle_at(&[], 400.0, 3), 40.0);
    }

    /// A 24-frame turn: a ball whose drawings move across the canvas (a head turning), its
    /// flats on the colour layer.
    #[test]
    fn a_24_frame_turn_gets_its_shadow_on_one_side_every_frame_and_stays_editable() {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(W, H);
        e.tick(&mut s, Instant::now());
        let (mut ls, mut cs) = (Vec::new(), Vec::new());
        for k in 0..24 {
            let (l, f) = ball(45.0 + 3.0 * k as f32);
            let d = e.painter.new_drawing();
            assert!(e.painter.put_drawing(d, &l));
            ls.push(d);
            let d = e.painter.new_drawing();
            assert!(e.painter.put_drawing(d, &f));
            cs.push(d);
        }
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[1].kind = 'C';
        s.sheet.tracks[0].cels = ls.iter().map(|d| Cel::new(*d, 1, Mark::None)).collect();
        s.sheet.tracks[1].cels = cs.iter().map(|d| Cel::new(*d, 1, Mark::None)).collect();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        let colour = s.sheet.tracks[1].layer;
        s.active_layer = 0;
        s.strips.range = Some((0, frames::FrameRange { from: 0, to: 23 }));
        let layers = e.painter.layers().len();
        assert!(apply(&mut e, &mut s, OPEN));
        assert_eq!(
            (s.light.as_ref().unwrap().from, s.light.as_ref().unwrap().to),
            (0, 23)
        );
        // the light from the upper left
        assert!(apply(&mut e, &mut s, &format!("{ANGLE}135")));
        assert!(apply(&mut e, &mut s, APPLY));
        e.tick(&mut s, Instant::now());
        assert_eq!(
            e.painter.layers().len(),
            layers + 2,
            "Shadow and Highlight made"
        );
        let (dark, light) = shading_layers(&e, &s, colour);
        let (dark, light) = (dark.unwrap(), light.unwrap());
        let dt = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == dark)
            .unwrap()
            .clone();
        let mut seen = HashSet::new();
        for k in 0..24u32 {
            let d = dt.drawing_at(k);
            assert!(
                d != 0 && seen.insert(d),
                "frame {k}: its own shadow drawing"
            );
            let px = e.drawing_rgba(d);
            let m: Vec<u8> = px.chunks(4).map(|p| p[3]).collect();
            let (sx, sy) = middle(&m);
            let cx = 45.0 + 3.0 * k as f32;
            // the shadow side: lower right of the ball, every frame
            assert!(sx > cx + 8.0 && sy > 68.0, "frame {k}: {sx},{sy} vs {cx}");
            // in the shadow's tone
            let o = m.iter().position(|&v| v != 0).unwrap() * 4;
            assert_eq!(&px[o..o + 3], &s.tones[&dark]);
        }
        assert!(
            s.sheet
                .tracks
                .iter()
                .any(|t| t.layer == light && t.drawing_at(5) != 0)
        );
        // each shadow is plain paint on its layer: it can be painted over
        assert!(
            e.painter
                .layers()
                .iter()
                .any(|l| l.id == dark && l.props.clip)
        );
        // one undo takes it all away
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers);
    }
}
