//! Smear and motion-blur frames for fast actions (S8-T04), made from the drawings
//! themselves: on the frame on show, how its drawing moved since the drawing before
//! (each line matched to its partner, as the in-betweens match them, `super::inbetween`),
//! drawn behind it on a layer of its own ("Smears (…)", under the drawing's layer):
//!
//! - **Smear:** each line stretched back along the way it came, thinning towards where it
//!   was (a hand that whips across leaves a smear of itself).
//! - **Multiples:** fading copies of the drawing back along the move (the drawing's own
//!   colours).
//! - **Motion blur:** the drawing streaked back along the move, soft.
//!
//! How far back is the strength (all the way to the drawing before, or part of it). Each
//! frame's smear is its own drawing on the smear layer, held as long as the frame's
//! drawing; making it again replaces it. One undo step.

#![allow(clippy::needless_range_loop)]

use super::Engine;
use super::frames::{self, Mark};
use super::inbetween::{self, Line, Plan};
use crate::state::State;

pub const OPEN: &str = "Smear and motion blur…";
pub const CLOSE: &str = "Smear: close";
/// "Smear: style smear|multiples|blur|strength <0–1>|copies <n>|make"
pub const PREFIX: &str = "Smear: ";
/// (spelt out: practice checks look for it)
pub const MAKE: &str = "Smear: make";

/// The styles (id, name, what it does).
pub const STYLES: [(&str, &str, &str); 3] = [
    (
        "smear",
        "Smear",
        "Each line stretched back the way it came, thinning out",
    ),
    (
        "multiples",
        "Multiples",
        "Fading copies of the drawing back along the move",
    ),
    (
        "blur",
        "Motion blur",
        "The drawing streaked back along the move",
    ),
];

/// The card ([`State::smear`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SmearUi {
    pub style: String,
    /// how far back towards the drawing before (0–1)
    pub strength: f32,
    /// multiples: how many copies
    pub copies: u32,
    pub note: String,
    /// smears made (for the practice lessons)
    pub made: u32,
}

impl Default for SmearUi {
    fn default() -> Self {
        SmearUi {
            style: "smear".into(),
            strength: 0.8,
            copies: 3,
            note: String::new(),
            made: 0,
        }
    }
}

/// The ink's middle (weighted by how opaque), or None with no ink.
pub fn centroid(rgba: &[u8], w: u32) -> Option<(f32, f32)> {
    let (mut sx, mut sy, mut n) = (0.0f64, 0.0f64, 0.0f64);
    for (i, p) in rgba.chunks(4).enumerate() {
        if p[3] > 32 {
            let a = p[3] as f64;
            sx += (i as u32 % w) as f64 * a;
            sy += (i as u32 / w) as f64 * a;
            n += a;
        }
    }
    (n > 0.0).then_some(((sx / n) as f32, (sy / n) as f32))
}

/// `src` laid over `dst` at offset (dx, dy) and opacity `k` (straight RGBA, `w` × `h`).
fn lay_shifted(dst: &mut [u8], src: &[u8], (w, h): (u32, u32), (dx, dy): (f32, f32), k: f32) {
    let (ox, oy) = (dx.round() as i64, dy.round() as i64);
    for y in 0..h as i64 {
        let sy = y - oy;
        if sy < 0 || sy >= h as i64 {
            continue;
        }
        for x in 0..w as i64 {
            let sx = x - ox;
            if sx < 0 || sx >= w as i64 {
                continue;
            }
            let si = ((sy as u32 * w + sx as u32) * 4) as usize;
            let a = src[si + 3] as f32 / 255.0 * k;
            if a <= 0.002 {
                continue;
            }
            let di = ((y as u32 * w + x as u32) * 4) as usize;
            let da = dst[di + 3] as f32 / 255.0;
            let na = a + da * (1.0 - a);
            for c in 0..3 {
                let v =
                    (src[si + c] as f32 * a + dst[di + c] as f32 * da * (1.0 - a)) / na.max(1e-6);
                dst[di + c] = v.round().clamp(0.0, 255.0) as u8;
            }
            dst[di + 3] = (na * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Multiples: `copies` fading copies of `cur` back along `v` (how far it moved), the
/// furthest faintest.
pub fn multiples(
    cur: &[u8],
    size: (u32, u32),
    v: (f32, f32),
    strength: f32,
    copies: u32,
) -> Vec<u8> {
    let mut out = vec![0u8; cur.len()];
    let n = copies.clamp(1, 8);
    for k in (1..=n).rev() {
        let u = strength.clamp(0.0, 1.0) * k as f32 / n as f32;
        let fade = 0.7 * (1.0 - (k - 1) as f32 / n as f32);
        lay_shifted(&mut out, cur, size, (-v.0 * u, -v.1 * u), fade);
    }
    out
}

/// Motion blur: `cur` streaked back along `v`, softly (many faint copies, an even trail).
pub fn blur(cur: &[u8], size: (u32, u32), v: (f32, f32), strength: f32) -> Vec<u8> {
    let mut out = vec![0u8; cur.len()];
    let reach = (v.0.hypot(v.1) * strength.clamp(0.0, 1.0)).max(1.0);
    let steps = (reach / 1.5).ceil().clamp(2.0, 48.0) as u32;
    for k in 1..=steps {
        let u = strength.clamp(0.0, 1.0) * k as f32 / steps as f32;
        // (fainter further back; together about as dark as the drawing)
        let fade = (2.2 / steps as f32) * (1.0 - 0.6 * k as f32 / steps as f32);
        lay_shifted(&mut out, cur, size, (-v.0 * u, -v.1 * u), fade.min(1.0));
    }
    out
}

/// Smear: each matched line swept from where it was (`1 − strength` of the way from the
/// drawing before) to where it is, thinning towards where it was; in `colour`.
pub fn smear(plan: &Plan, size: (u32, u32), strength: f32, colour: [f32; 3]) -> Vec<u8> {
    let from = (1.0 - strength.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    // (enough steps that the copies touch: about one a pixel of the longest move)
    let most = plan
        .m
        .pairs
        .iter()
        .flat_map(|p| {
            p.a.iter()
                .zip(&p.b)
                .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
        })
        .fold(0.0f32, f32::max);
    let steps = ((most * (1.0 - from)).ceil() as usize).clamp(2, 160);
    let mut lines: Vec<(Line, f32)> = Vec::new();
    for k in 0..=steps {
        let t = from + (1.0 - from) * k as f32 / steps as f32;
        // thin where it was, full where it is
        let thin = 0.3 + 0.7 * (k as f32 / steps as f32);
        for p in &plan.m.pairs {
            let l: Line =
                p.a.iter()
                    .zip(&p.b)
                    .map(|(a, b)| {
                        [
                            a[0] + (b[0] - a[0]) * t,
                            a[1] + (b[1] - a[1]) * t,
                            (a[2] + (b[2] - a[2]) * t) * thin,
                        ]
                    })
                    .collect();
            lines.push((l, 1.0));
        }
    }
    inbetween::draw(&lines, size, colour)
}

/// The drawing before the frame on show on the active layer (a different one), and the
/// drawing on show: (first frame, drawing) each.
pub fn drawings_here(s: &State) -> Option<((u32, u32), (u32, u32))> {
    let t = s.sheet.tracks.get(s.active_layer)?;
    let spans = t.spans();
    let i = spans
        .iter()
        .rposition(|(at, c)| *at <= s.frame && c.drawing != 0)?;
    let cur = (spans[i].0, spans[i].1.drawing);
    let prev = spans[..i]
        .iter()
        .rev()
        .find(|(_, c)| c.drawing != 0 && c.drawing != cur.1)
        .map(|(at, c)| (*at, c.drawing))?;
    Some((prev, cur))
}

/// The smear layer of a layer: the one right under it named for it, if there is one.
fn smear_layer_of(e: &Engine, layer: u32) -> Option<u32> {
    let ls = e.painter.layers();
    let i = ls.iter().position(|l| l.id == layer)?;
    let name = format!("Smears ({})", ls[i].props.name);
    (i > 0 && ls[i - 1].props.name == name).then(|| ls[i - 1].id)
}

/// Makes the smear for the frame on show. One undo step. Whether it was made.
pub fn make(e: &mut Engine, s: &mut State) -> bool {
    let ui = s.smear.clone().unwrap_or_default();
    frames::catch_up(e, s);
    let Some(((_, pd), (c0, cd))) = drawings_here(s) else {
        if let Some(u) = s.smear.as_mut() {
            u.note = "Show a drawing that has another drawing before it on this layer.".into();
        }
        return false;
    };
    let layer = s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer);
    let size = (e.painter.width(), e.painter.height());
    let (prev, cur) = (e.drawing_rgba(pd), e.drawing_rgba(cd));
    let (Some(p0), Some(p1)) = (centroid(&prev, size.0), centroid(&cur, size.0)) else {
        if let Some(u) = s.smear.as_mut() {
            u.note = "Both drawings need ink.".into();
        }
        return false;
    };
    let v = (p1.0 - p0.0, p1.1 - p0.1);
    let px = match ui.style.as_str() {
        "multiples" => multiples(&cur, size, v, ui.strength, ui.copies),
        "blur" => blur(&cur, size, v, ui.strength),
        _ => {
            let plan = Plan::new(
                &inbetween::strokes_of(&prev, size),
                &inbetween::strokes_of(&cur, size),
                size,
            );
            if plan.m.pairs.is_empty() {
                if let Some(u) = s.smear.as_mut() {
                    u.note =
                        "No line of this drawing matches one before it: try Motion blur.".into();
                }
                return false;
            }
            smear(&plan, size, ui.strength, inbetween::ink_colour(&cur))
        }
    };
    // the smear layer (made under the drawing's layer the first time)
    let depth = e.painter.undo_depth();
    let smears = match smear_layer_of(e, layer) {
        Some(id) => id,
        None => {
            let name = format!(
                "Smears ({})",
                e.painter
                    .layers()
                    .iter()
                    .find(|l| l.id == layer)
                    .map_or(String::new(), |l| l.props.name.clone())
            );
            super::tools::colour::activate(e, s, layer);
            super::tools::new_named_layer(e, s, &name);
            let id = e.painter.active_layer();
            if id == layer {
                return false;
            }
            let at = e
                .painter
                .layers()
                .iter()
                .position(|l| l.id == layer)
                .unwrap_or(0);
            e.painter.move_layer(id, at);
            frames::sync(e, s);
            id
        }
    };
    let Some(ti) = s.sheet.tracks.iter().position(|t| t.layer == smears) else {
        return false;
    };
    s.sheet.tracks[ti].kind = 'C';
    // this frame's drawing, held as long as the drawing on show
    let hold = s
        .sheet
        .tracks
        .get(
            s.sheet
                .tracks
                .iter()
                .position(|t| t.layer == layer)
                .unwrap_or(0),
        )
        .and_then(|t| t.at(c0).map(|(i, _)| t.cels[i].hold))
        .unwrap_or(1)
        .max(1);
    let end = (c0 + hold).max(s.frames);
    let mut spelt = s.sheet.tracks[ti].spell(end);
    let d = e.painter.new_drawing();
    for x in c0..c0 + hold {
        if let Some(c) = spelt.get_mut(x as usize) {
            *c = (d, Mark::None);
        }
    }
    s.sheet.tracks[ti].unspell(&spelt);
    frames::load_drawings(e, &[d]);
    e.painter.show_drawings(&[smears, d]);
    e.painter.replace_layer_rgba(smears, &px, true);
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    super::tools::colour::activate(e, s, layer);
    frames::sync(e, s);
    frames::show(e, s);
    s.project.unsaved = true;
    let name = STYLES
        .iter()
        .find(|x| x.0 == ui.style)
        .map_or("Smear", |x| x.1);
    let u = s.smear.get_or_insert_with(SmearUi::default);
    u.made += 1;
    u.note = format!("{name} made behind frame {}.", c0 + 1);
    true
}

pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.smear = Some(s.smear.take().unwrap_or_default());
        return true;
    }
    if name == CLOSE {
        s.smear = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.trim();
    match word {
        "make" => {
            make(e, s);
        }
        "style" => {
            if STYLES.iter().any(|x| x.0 == arg) {
                s.smear.get_or_insert_with(SmearUi::default).style = arg.to_string();
            }
        }
        "strength" => {
            if let Ok(v) = arg.parse::<f32>()
                && v.is_finite()
            {
                s.smear.get_or_insert_with(SmearUi::default).strength = v.clamp(0.1, 1.0);
            }
        }
        "copies" => {
            if let Ok(n) = arg.parse::<u32>() {
                s.smear.get_or_insert_with(SmearUi::default).copies = n.clamp(1, 8);
            }
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;
    use std::time::Instant;

    fn dot(w: u32, h: u32, cx: f32, cy: f32, r: f32) -> Vec<u8> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                if (x - cx).hypot(y - cy) < r {
                    [200, 40, 40, 255]
                } else {
                    [0; 4]
                }
            })
            .collect()
    }

    fn ink_at(px: &[u8], w: u32, x: u32, y: u32) -> u8 {
        px[((y * w + x) * 4 + 3) as usize]
    }

    #[test]
    fn multiples_and_blur_trail_back_along_the_move() {
        let (w, h) = (200u32, 60u32);
        let cur = dot(w, h, 150.0, 30.0, 8.0);
        let v = (100.0, 0.0);
        let m = multiples(&cur, (w, h), v, 1.0, 3);
        // copies at 150 − 33, − 67, − 100, fainter further back; none ahead
        let (a, b, c) = (
            ink_at(&m, w, 117, 30),
            ink_at(&m, w, 83, 30),
            ink_at(&m, w, 50, 30),
        );
        assert!(a > b && b > c && c > 0, "{a} {b} {c}");
        assert_eq!(ink_at(&m, w, 190, 30), 0);
        // the colours are the drawing's
        assert_eq!(m[((30 * w + 117) * 4) as usize], 200);
        // blur: a trail all the way, half way with half the strength
        let bl = blur(&cur, (w, h), v, 1.0);
        assert!(ink_at(&bl, w, 100, 30) > 0 && ink_at(&bl, w, 60, 30) > 0);
        let half = blur(&cur, (w, h), v, 0.5);
        assert!(ink_at(&half, w, 120, 30) > 0);
        assert_eq!(ink_at(&half, w, 80, 30), 0);
    }

    #[test]
    fn a_smear_sweeps_each_line_from_where_it_was() {
        let line = |x: f32| -> Line { (0..=8).map(|k| [x, 10.0 + k as f32 * 5.0, 4.0]).collect() };
        let plan = Plan::new(&[line(20.0)], &[line(120.0)], (300, 120));
        assert_eq!(plan.m.pairs.len(), 1);
        let px = smear(&plan, (160, 60), 1.0, [0.0; 3]);
        // ink all the way across, thinner nearer where it was
        for x in [25u32, 70, 115] {
            assert!(ink_at(&px, 160, x, 30) > 0, "x {x}");
        }
        let thick = |x: u32| (0..60).filter(|&y| ink_at(&px, 160, x, y) > 128).count();
        assert!(thick(110) >= thick(30));
        // half the strength: from half way
        let half = smear(&plan, (160, 60), 0.5, [0.0; 3]);
        assert_eq!(ink_at(&half, 160, 40, 30), 0);
        assert!(ink_at(&half, 160, 90, 30) > 0);
    }

    fn ring(w: u32, h: u32, cx: f32, cy: f32) -> Vec<u8> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                if ((x - cx).hypot(y - cy) - 10.0).abs() < 1.5 {
                    [30, 30, 40, 255]
                } else {
                    [0; 4]
                }
            })
            .collect()
    }

    /// Done when: on a fast move, a smear (or multiples, or blur) frame is made behind the
    /// drawing on its own layer, one undo step, and making it again replaces it.
    #[test]
    fn a_smear_is_made_behind_the_frame_in_one_step() {
        let mut e = Engine::new(200, 80);
        let mut s = State::demo();
        e.tick(&mut s, Instant::now());
        let layer = e.painter.active_layer();
        let (w, h) = (200u32, 80u32);
        assert!(
            e.painter
                .replace_layer_rgba(layer, &ring(w, h, 30.0, 40.0), true)
        );
        e.tick(&mut s, Instant::now());
        // the demo's first layer: drawing 2 from frame 7
        e.apply(&mut s, &Action::GoToFrame(6));
        e.tick(&mut s, Instant::now());
        assert!(
            e.painter
                .replace_layer_rgba(layer, &ring(w, h, 120.0, 40.0), true)
        );
        e.tick(&mut s, Instant::now());
        assert!(drawings_here(&s).is_some());
        let layers = e.painter.layers().len();
        let depth = e.painter.undo_depth();
        assert!(apply(&mut e, &mut s, OPEN));
        assert!(apply(&mut e, &mut s, "Smear: style multiples"));
        assert!(apply(&mut e, &mut s, MAKE));
        assert_eq!(
            e.painter.layers().len(),
            layers + 1,
            "{}",
            s.smear.as_ref().unwrap().note
        );
        let smears = smear_layer_of(&e, layer).expect("under the drawing's layer");
        // behind the drawing, trailing back towards where it was
        let t = s.sheet.tracks.iter().find(|t| t.layer == smears).unwrap();
        let d = t.drawing_at(6);
        assert_ne!(d, 0);
        let px = e.drawing_rgba(d);
        // (the nearest copy: 0.8 × 90 / 3 back, its ring's top)
        assert!(ink_at(&px, w, 96, 30) > 0);
        assert_eq!(
            e.painter.active_layer(),
            layer,
            "the drawing's layer picked again"
        );
        // one step
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers);
        assert_eq!(e.painter.undo_depth(), depth);
        // a smear, then again: the same layer, the frame's drawing replaced
        assert!(apply(&mut e, &mut s, "Smear: style smear"));
        assert!(
            apply(&mut e, &mut s, MAKE),
            "{}",
            s.smear.as_ref().unwrap().note
        );
        assert!(apply(&mut e, &mut s, "Smear: style blur"));
        assert!(apply(&mut e, &mut s, MAKE));
        assert_eq!(e.painter.layers().len(), layers + 1, "the same smear layer");
    }
}
