//! The drills' SVG helpers (`apps/web/src/lib/drill/svg.ts`), printing exactly what the
//! website prints.

use std::f64::consts::PI;

use crate::js::{Rng, n, round, show};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

pub const fn pt(x: f64, y: f64) -> Pt {
    Pt { x, y }
}

pub const INK: &str = "#16161a";
pub const PALE: &str = "#d9d5cc";
pub const GUIDE: &str = "#8a7fd0";
pub const DOT: &str = "#e8492f";

pub fn svg_doc(w: f64, h: f64, body: &str, background: bool) -> String {
    let (w, h) = (show(w), show(h));
    let bg = if background {
        format!(r##"<rect width="{w}" height="{h}" fill="#fff"/>"##)
    } else {
        String::new()
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{bg}{body}</svg>"#
    )
}

/// The default line attributes.
pub fn ink_line() -> String {
    format!(r#"stroke="{INK}" stroke-width="4""#)
}

pub fn line(a: Pt, b: Pt, attrs: &str) -> String {
    format!(
        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" {attrs} stroke-linecap="round"/>"#,
        n(a.x),
        n(a.y),
        n(b.x),
        n(b.y)
    )
}

fn pairs(pts: &[Pt]) -> String {
    pts.iter()
        .map(|p| format!("{} {}", n(p.x), n(p.y)))
        .collect::<Vec<_>>()
        .join(" L")
}

pub fn poly_path(pts: &[Pt]) -> String {
    format!("M{} Z", pairs(pts))
}

/// Open polyline path (no Z).
pub fn open_path(pts: &[Pt]) -> String {
    format!("M{}", pairs(pts))
}

/// Closed Catmull-Rom spline through the points, as cubic Béziers.
pub fn smooth_path(pts: &[Pt]) -> String {
    let k = pts.len();
    let mut d = format!("M{} {}", n(pts[0].x), n(pts[0].y));
    for i in 0..k {
        let p0 = pts[(i + k - 1) % k];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % k];
        let p3 = pts[(i + 2) % k];
        let c1 = pt(p1.x + (p2.x - p0.x) / 6.0, p1.y + (p2.y - p0.y) / 6.0);
        let c2 = pt(p2.x - (p3.x - p1.x) / 6.0, p2.y - (p3.y - p1.y) / 6.0);
        d += &format!(
            " C{} {} {} {} {} {}",
            n(c1.x),
            n(c1.y),
            n(c2.x),
            n(c2.y),
            n(p2.x),
            n(p2.y)
        );
    }
    d + " Z"
}

pub fn ellipse(c: Pt, rx: f64, ry: f64, deg: f64, attrs: &str) -> String {
    format!(
        r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" transform="rotate({} {} {})" {attrs}/>"#,
        n(c.x),
        n(c.y),
        n(rx),
        n(ry),
        n(deg),
        n(c.x),
        n(c.y)
    )
}

/// A smooth organic blob: polar radius with a few low-frequency bumps.
pub fn blob_points(rng: &mut Rng, c: Pt, rx: f64, ry: f64, count: usize) -> Vec<Pt> {
    let waves: Vec<(f64, f64, f64)> = [2.0, 3.0, 5.0]
        .iter()
        .map(|&f| {
            let amp = rng.between(0.04, 0.16);
            let ph = rng.float() * 6.283;
            (f, amp, ph)
        })
        .collect();
    let turn = rng.float() * 6.283;
    (0..count)
        .map(|i| {
            let t = (i as f64 / count as f64) * PI * 2.0;
            let r = 1.0
                + waves
                    .iter()
                    .fold(0.0, |s, w| s + w.1 * (w.0 * t + w.2).sin());
            let x = t.cos() * rx * r;
            let y = t.sin() * ry * r;
            pt(
                c.x + x * (turn * 0.15).cos() - y * (turn * 0.15).sin(),
                c.y + x * (turn * 0.15).sin() + y * (turn * 0.15).cos(),
            )
        })
        .collect()
}

pub fn cross(o: Pt, a: Pt, b: Pt) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

/// Convex hull (monotone chain).
pub fn convex_hull(points: &[Pt]) -> Vec<Pt> {
    let mut p = points.to_vec();
    // (JavaScript's sort is stable: equal points keep their order, as here)
    p.sort_by(|a, b| {
        let d = a.x - b.x;
        let d = if d != 0.0 { d } else { a.y - b.y };
        d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    if p.len() < 3 {
        return p;
    }
    let mut lower: Vec<Pt> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<Pt> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box4 {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

pub fn bbox(pts: &[Pt]) -> Box4 {
    pts.iter().fold(
        Box4 {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        },
        |b, p| Box4 {
            x0: b.x0.min(p.x),
            y0: b.y0.min(p.y),
            x1: b.x1.max(p.x),
            y1: b.y1.max(p.y),
        },
    )
}

/// `rgb(v,v,v)` for a grey value 0 (black) – 255 (white).
pub fn grey(v: f64) -> String {
    let k = show(round(v.clamp(0.0, 255.0)));
    format!("rgb({k},{k},{k})")
}

/// A document-unique-enough id for clip paths, masks and gradients.
pub fn uid(rng: &mut Rng, prefix: &str) -> String {
    format!("pp-{prefix}-{}", show((rng.float() * 1e9).floor()))
}

pub fn stroke_attrs() -> String {
    format!(
        r#"fill="none" stroke="{INK}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round""#
    )
}

pub fn dashed() -> String {
    format!(r#"fill="none" stroke="{GUIDE}" stroke-width="2" stroke-dasharray="8 6""#)
}

pub fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    pt(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

pub fn rotate(p: Pt, deg: f64, o: Pt) -> Pt {
    let r = deg * PI / 180.0;
    let (c, s) = (r.cos(), r.sin());
    pt(
        o.x + (p.x - o.x) * c - (p.y - o.y) * s,
        o.y + (p.x - o.x) * s + (p.y - o.y) * c,
    )
}

/// Point on a cubic Bézier.
pub fn cubic(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f64) -> Pt {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    pt(
        a * p0.x + b * p1.x + c * p2.x + d * p3.x,
        a * p0.y + b * p1.y + c * p2.y + d * p3.y,
    )
}

/// Uniform scale + translate that fits the points' bounding box into `frac` of a w×h
/// canvas, centred: the mapping and the scale.
#[derive(Debug, Clone, Copy)]
pub struct Fit {
    pub k: f64,
    ox: f64,
    oy: f64,
}

impl Fit {
    pub fn map(&self, p: Pt) -> Pt {
        pt(self.ox + p.x * self.k, self.oy + p.y * self.k)
    }
}

pub fn fitter(pts: &[Pt], w: f64, h: f64, frac: f64) -> Fit {
    let b = bbox(pts);
    let bw = (b.x1 - b.x0).max(1e-6);
    let bh = (b.y1 - b.y0).max(1e-6);
    let k = ((w * frac) / bw).min((h * frac) / bh);
    Fit {
        k,
        ox: (w - bw * k) / 2.0 - b.x0 * k,
        oy: (h - bh * k) / 2.0 - b.y0 * k,
    }
}

/// Clip the segment a→b to an axis-aligned rectangle (Liang–Barsky); None when it misses.
pub fn clip_segment(a: Pt, b: Pt, r: Box4) -> Option<(Pt, Pt)> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    for (p, q) in [
        (-dx, a.x - r.x0),
        (dx, r.x1 - a.x),
        (-dy, a.y - r.y0),
        (dy, r.y1 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    Some((lerp(a, b, t0), lerp(a, b, t1)))
}

/// Text label in the guide colour (prompt pictures only, never graded).
pub fn label(p: Pt, text: &str, anchor: &str, size: f64, fill: &str) -> String {
    format!(
        r#"<text x="{}" y="{}" font-family="sans-serif" font-size="{}" font-weight="700" fill="{fill}" text-anchor="{anchor}">{text}</text>"#,
        n(p.x),
        n(p.y),
        show(size)
    )
}

/// Small sun icon marking where the light comes from.
pub fn sun(c: Pt, r: f64) -> String {
    let mut rays = String::new();
    for i in 0..8 {
        let t = (i as f64 / 8.0) * PI * 2.0;
        rays += &line(
            pt(c.x + t.cos() * r * 1.45, c.y + t.sin() * r * 1.45),
            pt(c.x + t.cos() * r * 2.0, c.y + t.sin() * r * 2.0),
            r##"stroke="#f2b705" stroke-width="3""##,
        );
    }
    format!(
        r##"<circle cx="{}" cy="{}" r="{}" fill="#ffd23f" stroke="#f2b705" stroke-width="2"/>{rays}"##,
        n(c.x),
        n(c.y),
        n(r)
    )
}
