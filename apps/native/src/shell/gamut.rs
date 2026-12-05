//! Gamut masks (S14-T06): shapes laid over the colour wheel, so only the colours inside
//! them can be picked. A painting made from one mask's colours belongs together, and
//! turning the mask round the wheel changes the whole set at once (Krita's gamut masks;
//! James Gurney's "Color and Light").
//!
//! The wheel: hue round it (red at the top, clockwise, as the quick ring's halo),
//! saturation out from the middle (grey there, the full colour at the rim), all at the
//! value the slider under it sets. A mask's shapes are in the wheel's own coordinates: a
//! circle of radius 1, x right, y down; `turn` (degrees, clockwise) turns them all.
//!
//! Kept: the mask in use with the project (`extra.gamutMask`), your own masks in Settings
//! (`gamut_masks`), and a mask file (`.krayumi-mask`, the same JSON) to share one.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One shape of a mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shape {
    /// a closed polygon (at least 3 points)
    Polygon { pts: Vec<[f32; 2]> },
    /// a circle
    Circle { c: [f32; 2], r: f32 },
}

/// A gamut mask: its shapes (any colour inside one of them can be picked) and how far it's
/// turned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub name: String,
    pub shapes: Vec<Shape>,
    /// degrees, clockwise
    #[serde(default)]
    pub turn: f32,
}

/// The most shapes, and points in a shape, a mask keeps (files are checked).
pub const MAX_SHAPES: usize = 16;
pub const MAX_POINTS: usize = 64;

/// A point on the wheel at `hue` (degrees, red at the top, clockwise) and `sat` (0 the
/// middle, 1 the rim).
pub fn polar(hue: f32, sat: f32) -> [f32; 2] {
    let a = hue.to_radians();
    [a.sin() * sat, -a.cos() * sat]
}

/// A point's hue (0–360) and saturation (its distance from the middle, up to 1).
pub fn hue_sat(p: [f32; 2]) -> (f32, f32) {
    let a = p[0].atan2(-p[1]).to_degrees();
    (
        (a + 360.0) % 360.0,
        (p[0] * p[0] + p[1] * p[1]).sqrt().min(1.0),
    )
}

fn turned(p: [f32; 2], deg: f32) -> [f32; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    // (clockwise on screen, y down)
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

fn poly(pts: &[(f32, f32)]) -> Shape {
    Shape::Polygon {
        pts: pts.iter().map(|&(h, s)| polar(h, s)).collect(),
    }
}

/// The ready-made masks: (id, name, what it gives).
pub const PRESETS: [(&str, &str, &str); 7] = [
    (
        "complementary",
        "Complementary",
        "two opposite hues and the greys between them",
    ),
    (
        "triad",
        "Triad",
        "three hues evenly spaced, and their mixes",
    ),
    (
        "split",
        "Split complementary",
        "one hue and the two beside its opposite",
    ),
    (
        "analogous",
        "Analogous",
        "a slice of neighbouring hues: calm",
    ),
    (
        "tetrad",
        "Tetrad",
        "two pairs of opposites: rich but balanced",
    ),
    (
        "warm",
        "Warm mood",
        "warm hues strong, cool ones only greyed",
    ),
    (
        "cool",
        "Cool mood",
        "cool hues strong, warm ones only greyed",
    ),
];

/// A ready-made mask by its id, unturned (its main hue at the top: red).
pub fn preset(id: &str) -> Option<Mask> {
    let (_, name, _) = PRESETS.iter().find(|p| p.0 == id)?;
    let shapes = match id {
        "complementary" => vec![poly(&[
            (0.0, 0.97),
            (22.0, 0.62),
            (90.0, 0.13),
            (158.0, 0.62),
            (180.0, 0.97),
            (202.0, 0.62),
            (270.0, 0.13),
            (338.0, 0.62),
        ])],
        "triad" => vec![poly(&[(0.0, 0.95), (120.0, 0.95), (240.0, 0.95)])],
        "split" => vec![poly(&[(0.0, 0.97), (150.0, 0.9), (210.0, 0.9)])],
        "analogous" => vec![poly(&[
            (0.0, 0.0),
            (-40.0, 0.92),
            (-20.0, 0.99),
            (0.0, 1.0),
            (20.0, 0.99),
            (40.0, 0.92),
        ])],
        "tetrad" => vec![poly(&[
            (-30.0, 0.92),
            (30.0, 0.92),
            (150.0, 0.92),
            (210.0, 0.92),
        ])],
        "warm" => vec![poly(&[
            (330.0, 0.6),
            (10.0, 0.98),
            (50.0, 0.98),
            (100.0, 0.45),
            (210.0, 0.25),
        ])],
        "cool" => vec![poly(&[
            (150.0, 0.6),
            (190.0, 0.98),
            (230.0, 0.98),
            (280.0, 0.45),
            (30.0, 0.25),
        ])],
        _ => return None,
    };
    Some(Mask {
        name: name.to_string(),
        shapes,
        turn: 0.0,
    })
}

/// The ready-made mask that goes with a colour harmony (the colour panel's kind), turned so
/// its main hue is `hue`.
pub fn from_harmony(kind: &str, hue: f32) -> Option<Mask> {
    let id = match kind {
        "complementary" => "complementary",
        "analogous" | "shades" => "analogous",
        "triadic" => "triad",
        "split" => "split",
        _ => return None,
    };
    let mut m = preset(id)?;
    m.turn = hue.rem_euclid(360.0);
    Some(m)
}

fn in_polygon(p: [f32; 2], pts: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    inside
}

fn nearest_on_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l > 0.0 {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    [a[0] + ab[0] * t, a[1] + ab[1] * t]
}

fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn on_wheel(p: [f32; 2]) -> [f32; 2] {
    let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
    if d > 1.0 { [p[0] / d, p[1] / d] } else { p }
}

impl Mask {
    /// Its shapes as they lie now (turned).
    pub fn placed(&self) -> Vec<Shape> {
        self.shapes
            .iter()
            .map(|s| match s {
                Shape::Polygon { pts } => Shape::Polygon {
                    pts: pts.iter().map(|p| turned(*p, self.turn)).collect(),
                },
                Shape::Circle { c, r } => Shape::Circle {
                    c: turned(*c, self.turn),
                    r: *r,
                },
            })
            .collect()
    }

    /// Whether the wheel's point `p` is inside the mask (and on the wheel).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] * p[0] + p[1] * p[1] <= 1.0 + 1e-4 && contains(&self.placed(), p)
    }

    /// The point inside the mask nearest `p` (`p` itself if it's inside): where a pick
    /// outside lands. None: the mask has no shapes.
    pub fn nearest(&self, p: [f32; 2]) -> Option<[f32; 2]> {
        let p = on_wheel(p);
        let placed = self.placed();
        if contains(&placed, p) {
            return Some(p);
        }
        let mut best: Option<([f32; 2], f32)> = None;
        let mut offer = |q: [f32; 2]| {
            // (a shape reaching past the rim: its edge there isn't on the wheel)
            let q = on_wheel(q);
            if !contains(&placed, q) && !near_edge(&placed, q) {
                return;
            }
            let d = dist2(p, q);
            if best.is_none_or(|(_, b)| d < b) {
                best = Some((q, d));
            }
        };
        for s in &placed {
            match s {
                Shape::Polygon { pts } => {
                    for i in 0..pts.len() {
                        offer(nearest_on_segment(p, pts[i], pts[(i + 1) % pts.len()]));
                    }
                }
                Shape::Circle { c, r } => {
                    let d = dist2(p, *c).sqrt();
                    if d > 0.0 {
                        offer([c[0] + (p[0] - c[0]) / d * r, c[1] + (p[1] - c[1]) / d * r]);
                    } else {
                        offer(*c);
                    }
                }
            }
        }
        // (and where the rim crosses a shape: walk the rim near p)
        if best.is_none() {
            for k in 0..720 {
                let q = polar(k as f32 * 0.5, 1.0);
                if contains(&placed, q) {
                    let d = dist2(p, q);
                    if best.is_none_or(|(_, b)| d < b) {
                        best = Some((q, d));
                    }
                }
            }
        }
        best.map(|(q, _)| q)
    }

    /// The colour (hue 0–360, saturation 0–1) nearest `(hue, sat)` that the mask lets
    /// through.
    pub fn clamp_hs(&self, hue: f32, sat: f32) -> (f32, f32) {
        match self.nearest(polar(hue, sat)) {
            Some(q) => {
                let (h, s) = hue_sat(q);
                // (the middle has no hue: keep the one asked for)
                (if s < 1e-4 { hue } else { h }, s)
            }
            None => (hue, sat),
        }
    }

    /// Checked and trimmed (from a file or settings): None if nothing usable is left.
    pub fn sane(mut self) -> Option<Mask> {
        self.name = self.name.chars().take(60).collect();
        if !self.turn.is_finite() {
            self.turn = 0.0;
        }
        self.turn = self.turn.rem_euclid(360.0);
        let ok = |p: &[f32; 2]| p.iter().all(|v| v.is_finite() && v.abs() <= 2.0);
        self.shapes.retain(|s| match s {
            Shape::Polygon { pts } => {
                pts.len() >= 3 && pts.len() <= MAX_POINTS && pts.iter().all(ok)
            }
            Shape::Circle { c, r } => ok(c) && r.is_finite() && *r > 0.0 && *r <= 2.0,
        });
        self.shapes.truncate(MAX_SHAPES);
        (!self.shapes.is_empty()).then_some(self)
    }
}

fn contains(placed: &[Shape], p: [f32; 2]) -> bool {
    placed.iter().any(|s| match s {
        Shape::Polygon { pts } => in_polygon(p, pts),
        Shape::Circle { c, r } => dist2(p, *c) <= r * r,
    })
}

/// On (very near) a shape's edge: a nearest point found on an edge counts as inside.
fn near_edge(placed: &[Shape], q: [f32; 2]) -> bool {
    placed.iter().any(|s| match s {
        Shape::Polygon { pts } => (0..pts.len()).any(|i| {
            let n = nearest_on_segment(q, pts[i], pts[(i + 1) % pts.len()]);
            dist2(n, q) < 1e-8
        }),
        Shape::Circle { c, r } => (dist2(q, *c).sqrt() - r).abs() < 1e-4,
    })
}

/// The wheel's picture, `n` × `n` straight RGBA8: every hue and saturation at `value`, the
/// rim smoothed; with `mask`, the colours outside it faded to the card's grey (`bg`, 0–1)
/// and its edge drawn.
pub fn wheel_picture(n: u32, value: f32, mask: Option<&Mask>, bg: [f32; 3]) -> Vec<u8> {
    let mut out = vec![0u8; (n * n * 4) as usize];
    let half = n as f32 / 2.0;
    let placed = mask.map(Mask::placed);
    let px = 1.0 / half;
    for y in 0..n {
        for x in 0..n {
            let p = [
                (x as f32 + 0.5 - half) / half,
                (y as f32 + 0.5 - half) / half,
            ];
            let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
            let cover = ((1.0 - d) / px + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let (h, s) = hue_sat(p);
            let mut c = crate::shell::tools::hsv_to_rgb(h, s, value);
            if let Some(placed) = &placed {
                // (smoothed edge: inside, by how much of the pixel is)
                let inside = [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)]
                    .iter()
                    .filter(|(dx, dy)| contains(placed, [p[0] + dx * px, p[1] + dy * px]))
                    .count() as f32
                    / 4.0;
                let fade = 0.82 * (1.0 - inside);
                for k in 0..3 {
                    c[k] = c[k] * (1.0 - fade) + bg[k] * fade;
                }
                // its edge, a thin dark line
                if inside > 0.0 && inside < 1.0 {
                    for v in c.iter_mut().take(3) {
                        *v *= 0.55;
                    }
                }
            }
            let i = ((y * n + x) * 4) as usize;
            for k in 0..3 {
                out[i + k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            out[i + 3] = (cover * 255.0).round() as u8;
        }
    }
    out
}

/// The mask as projects, settings and files keep it.
pub fn to_json(m: &Mask) -> Value {
    serde_json::to_value(m).unwrap_or(Value::Null)
}

/// A mask read back (checked); None if damaged or empty.
pub fn from_json(v: Option<&Value>) -> Option<Mask> {
    serde_json::from_value::<Mask>(v?.clone()).ok()?.sane()
}

/// A mask file's text (`.krayumi-mask`).
pub fn to_file(m: &Mask) -> String {
    serde_json::to_string_pretty(&serde_json::json!({ "krayumiGamutMask": 1, "mask": to_json(m) }))
        .unwrap_or_default()
}

/// A mask file read (as [`to_file`] writes, or the bare mask).
pub fn from_file(text: &str) -> Option<Mask> {
    let v: Value = serde_json::from_str(text).ok()?;
    from_json(v.get("mask").or(Some(&v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polar_and_back() {
        for (h, s) in [(0.0, 1.0), (90.0, 0.5), (200.0, 0.8), (359.0, 0.3)] {
            let (h2, s2) = hue_sat(polar(h, s));
            assert!((h2 - h).abs() < 0.01 && (s2 - s).abs() < 1e-4, "{h} {s}");
        }
        // red at the top, yellow-green to the right (clockwise)
        let top = polar(0.0, 1.0);
        assert!(top[1] < -0.99);
        assert!(polar(90.0, 1.0)[0] > 0.99);
    }

    #[test]
    fn every_preset_is_sane_and_takes_its_main_hue() {
        for (id, _, _) in PRESETS {
            let m = preset(id).unwrap().sane().unwrap();
            // its main hue (the top) at fair saturation is inside, unless it's a mood
            if !["warm", "cool", "tetrad"].contains(&id) {
                assert!(m.contains(polar(0.0, 0.6)), "{id}");
            }
            assert_eq!(
                from_file(&to_file(&m)).as_ref(),
                Some(&m),
                "{id} round trip"
            );
        }
    }

    #[test]
    fn a_triad_lets_its_three_hues_through_and_not_the_ones_between() {
        let m = preset("triad").unwrap();
        for h in [0.0, 120.0, 240.0] {
            assert!(m.contains(polar(h, 0.85)), "{h}");
        }
        for h in [60.0, 180.0, 300.0] {
            assert!(!m.contains(polar(h, 0.85)), "{h}");
        }
        // greys (the middle) are in
        assert!(m.contains([0.0, 0.0]));
    }

    #[test]
    fn turning_turns_every_colour_at_once() {
        let mut m = preset("triad").unwrap();
        m.turn = 60.0;
        for h in [60.0, 180.0, 300.0] {
            assert!(m.contains(polar(h, 0.85)), "{h}");
        }
        assert!(!m.contains(polar(0.0, 0.85)));
        let m2 = from_harmony("triadic", 200.0).unwrap();
        assert!(m2.contains(polar(200.0, 0.85)) && m2.contains(polar(320.0, 0.85)));
    }

    #[test]
    fn a_pick_outside_lands_on_the_nearest_colour_inside() {
        let m = preset("triad").unwrap();
        // halfway between red and the next corner, at the rim: pulled in to the edge
        let (h, s) = m.clamp_hs(60.0, 1.0);
        assert!(m.contains(polar(h, s - 1e-3)), "{h} {s}");
        assert!(s < 0.6, "pulled towards the middle: {s}");
        // inside: untouched
        assert_eq!(m.clamp_hs(0.0, 0.5), (0.0, 0.5));
        // a circle mask
        let c = Mask {
            name: "blob".into(),
            shapes: vec![Shape::Circle {
                c: polar(90.0, 0.5),
                r: 0.2,
            }],
            turn: 0.0,
        };
        let (h, s) = c.clamp_hs(270.0, 0.5);
        let q = polar(h, s);
        assert!(dist2(q, polar(90.0, 0.5)).sqrt() <= 0.2 + 1e-3, "{h} {s}");
    }

    #[test]
    fn damaged_masks_are_refused_or_trimmed() {
        assert!(from_file("not json").is_none());
        assert!(from_file(r#"{"name":"x","shapes":[]}"#).is_none());
        let m = from_file(
            r#"{"name":"x","turn":400,"shapes":[{"kind":"polygon","pts":[[0,0],[1,1]]},{"kind":"circle","c":[0,0],"r":0.5}]}"#,
        )
        .unwrap();
        assert_eq!(m.shapes.len(), 1, "a 2-point polygon is dropped");
        assert_eq!(m.turn, 40.0);
    }

    #[test]
    fn the_wheel_fades_what_the_mask_leaves_out() {
        let m = preset("triad").unwrap();
        let n = 101;
        let plain = wheel_picture(n, 1.0, None, [0.9; 3]);
        let masked = wheel_picture(n, 1.0, Some(&m), [0.9; 3]);
        let at = |px: &[u8], p: [f32; 2]| {
            let x = ((p[0] + 1.0) * n as f32 / 2.0) as u32;
            let y = ((p[1] + 1.0) * n as f32 / 2.0) as u32;
            let i = ((y * n + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let inside = polar(0.0, 0.6);
        let outside = polar(180.0, 0.8);
        assert_eq!(at(&plain, inside), at(&masked, inside));
        let (a, b) = (at(&plain, outside), at(&masked, outside));
        let sat = |c: [u8; 4]| c[..3].iter().max().unwrap() - c[..3].iter().min().unwrap();
        assert!(sat(b) * 3 < sat(a), "faded: {a:?} → {b:?}");
        // outside the wheel: clear
        assert_eq!(at(&plain, [0.99, 0.99])[3], 0);
    }
}
