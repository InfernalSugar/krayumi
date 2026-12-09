//! The anime drills' targets (`apps/web/src/lib/drill/anime.ts`).

use std::f64::consts::PI;

use super::m8a::stroke;
use crate::Target;
use crate::js::{Rng, n, round, show};
use crate::svg::*;

fn dash7() -> String {
    format!(r#"fill="none" stroke="{GUIDE}" stroke-width="2" stroke-dasharray="7 6""#)
}
fn sk(w: f64) -> String {
    stroke(w, INK)
}
fn closed(pts: &[Pt], attrs: &str) -> String {
    format!(r#"<path d="{}" {attrs}/>"#, smooth_path(pts))
}
/// An open smooth curve through the points (Catmull–Rom as Béziers).
fn open(pts: &[Pt], attrs: &str) -> String {
    let at = |i: isize| pts[i.clamp(0, pts.len() as isize - 1) as usize];
    let mut d = format!("M{} {}", n(pts[0].x), n(pts[0].y));
    for i in 0..pts.len().saturating_sub(1) {
        let i = i as isize;
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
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
    format!(r#"<path d="{d}" {attrs}/>"#)
}
fn poly(pts: &[Pt], attrs: &str) -> String {
    format!(
        r#"<path d="M{}" {attrs}/>"#,
        pts.iter()
            .map(|p| format!("{} {}", n(p.x), n(p.y)))
            .collect::<Vec<_>>()
            .join(" L")
    )
}
fn circle(c: Pt, r: f64, attrs: &str) -> String {
    format!(
        r#"<circle cx="{}" cy="{}" r="{}" {attrs}/>"#,
        n(c.x),
        n(c.y),
        n(r)
    )
}
fn ell(c: Pt, rx: f64, ry: f64, attrs: &str) -> String {
    format!(
        r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" {attrs}/>"#,
        n(c.x),
        n(c.y),
        n(rx.max(0.5)),
        n(ry.max(0.5))
    )
}
fn tag(w: f64, h: f64, text: &str) -> String {
    format!(
        r#"<text x="{}" y="{}" fill="{GUIDE}" font-size="22" font-family="sans-serif">{text}</text>"#,
        n(w * 0.05),
        n(h * 0.1)
    )
}

/// An anime eye at `c`, `ew` wide, in a style; `side` mirrors it, `squash` narrows it.
fn eye(c: Pt, ew: f64, style: &str, side: f64, squash: f64) -> String {
    let w = ew * squash;
    let (sh, tilt, lid) = match style {
        "sharp" => (0.75, -10.0, 0.35),
        "droopy" => (0.95, 9.0, 0.45),
        "chibi" => (1.45, 0.0, 0.7),
        _ => (1.25, 0.0, 0.55),
    };
    let eh = ew * sh;
    let p = |dx: f64, dy: f64| rotate(pt(c.x + dx * w * side, c.y + dy * eh), tilt * side, c);
    let lid_pts = [
        p(-0.52, -0.2),
        p(-0.3, -0.48),
        p(0.05, -0.58),
        p(0.4, -0.48),
        p(0.56, -0.28),
    ];
    let lash = open(&lid_pts, &sk(3f64.max(eh * 0.09)))
        + &open(
            &[p(0.05, -0.58), p(0.4, -0.5), p(0.6, -0.3)],
            &sk(4f64.max(eh * 0.14)),
        )
        + &open(&[p(0.56, -0.3), p(0.72, -0.4)], &sk(2f64.max(eh * 0.05)));
    let iris = ell(
        p(0.04, -0.06),
        w * 0.36,
        eh * 0.46,
        &format!(r#"fill="{INK}""#),
    );
    let shine = circle(
        p(-0.1, -0.18),
        w * (if style == "chibi" { 0.13 } else { 0.09 }),
        r##"fill="#fff""##,
    );
    let lower = poly(
        &[
            p(-0.3, 0.44 + (lid - 0.55) * 0.3),
            p(0.25, 0.46 + (lid - 0.55) * 0.3),
        ],
        &sk(2.0),
    );
    iris + &shine + &lash + &lower
}

pub fn anime_face_turn(rng: &mut Rng, w: f64, h: f64) -> Target {
    let view = rng.pick(&["front", "three-quarter", "three-quarter", "side"]);
    let yaw = match view {
        "front" => 0.0,
        "three-quarter" => rng.between(30.0, 42.0),
        _ => 85.0,
    };
    let dir = if rng.float() < 0.5 { -1.0 } else { 1.0 };
    let t = (yaw * PI / 180.0).sin() * dir;
    let r_ = 0.4;
    let eye_y = rng.between(0.54, 0.6);
    let f = fitter(&[pt(-0.6, -0.02), pt(0.6, 1.04)], w, h, 0.88);
    let k = f.k;
    let m = |p: Pt| f.map(p);
    let c0 = pt(0.0, 0.42);
    let cx = |y: f64| {
        let dy = (y - c0.y) / r_;
        t * r_ * (1.0 - (dy * dy).min(1.0)).max(0.0).sqrt()
    };
    let centre: Vec<Pt> = [0.02, 0.2, 0.42, 0.62, 0.76]
        .iter()
        .map(|&y| m(pt(cx(y), y)))
        .collect();
    let chin = m(pt(t * r_ * 0.85, 1.0));
    let near = pt(-dir * r_ * (if view == "side" { 0.35 } else { 0.98 }), 0.52);
    let far = pt(dir * r_ * 0.98, 0.52);
    let jaw = [
        m(near),
        m(pt(near.x * 0.85 + t * 0.05, 0.76)),
        chin,
        m(pt(far.x * (1.0 - t.abs() * 0.6) + t * 0.12, 0.76)),
        m(pt(far.x * (1.0 - t.abs() * 0.25), 0.52)),
    ];
    let cranium = circle(m(c0), r_ * k, &sk(0.009 * k));
    let ew = 0.2 * k;
    let mut eyes = String::new();
    let near_eye = m(pt(cx(eye_y) - dir * (0.11 + 0.02 * t.abs()), eye_y));
    eyes += &eye(near_eye, ew, "round", -1.0, 1.0 - t.abs() * 0.1);
    if view != "side" {
        let far_eye = m(pt(cx(eye_y) + dir * 0.11 * (1.0 - t.abs() * 0.7), eye_y));
        eyes += &eye(far_eye, ew, "round", 1.0, 1.0 - t.abs() * 0.55);
    }
    let nose = poly(
        &[
            m(pt(cx(0.74) + t * 0.05, 0.72)),
            m(pt(cx(0.76) + t * 0.08, 0.76)),
        ],
        &sk(0.007 * k),
    );
    let mouth = poly(
        &[
            m(pt(cx(0.86) - 0.03 * (1.0 - t.abs()), 0.86)),
            m(pt(cx(0.86) + 0.03 + t * 0.03, 0.86)),
        ],
        &sk(0.007 * k),
    );
    let face = open(&jaw, &sk(0.009 * k)) + &eyes + &nose + &mouth;
    let guides = open(&centre, &dash7())
        + &poly(
            &[m(pt(-r_ * 1.05, eye_y)), m(pt(r_ * 1.05, eye_y))],
            &dash7(),
        );
    Target {
        prompt: svg_doc(w, h, &format!("{cranium}{guides}{face}"), true),
        answer: svg_doc(w, h, &format!("{cranium}{face}"), true),
        guide: Some(svg_doc(w, h, &circle(m(c0), r_ * k, &dash7()), false)),
        ..Target::default()
    }
}

pub fn anime_eye_shapes(rng: &mut Rng, w: f64, h: f64) -> Target {
    let style = rng.pick(&["round", "sharp", "droopy", "chibi"]);
    let side = if rng.float() < 0.5 { -1.0 } else { 1.0 };
    let c = pt(w / 2.0 + rng.between(-0.05, 0.05) * w, h / 2.0);
    let ew = w.min(h) * 0.5;
    let drawn = eye(c, ew, style, side, 1.0);
    let guide = poly(
        &[pt(c.x - ew * 0.75, c.y), pt(c.x + ew * 0.75, c.y)],
        &dash7(),
    );
    let label = tag(w, h, &format!("{style} eye"));
    Target {
        prompt: svg_doc(w, h, &format!("{guide}{drawn}{label}"), true),
        answer: svg_doc(w, h, &drawn, true),
        guide: Some(svg_doc(w, h, &guide, false)),
        ..Target::default()
    }
}

pub fn anime_hair_clumps(rng: &mut Rng, w: f64, h: f64) -> Target {
    let f = fitter(&[pt(-0.62, -0.1), pt(0.62, 1.05)], w, h, 0.88);
    let k = f.k;
    let r_ = 0.4;
    let c0 = pt(0.0, 0.42);
    let part = pt(rng.between(-0.15, 0.15), c0.y - r_ * 1.18);
    let count = round(rng.between(5.0, 8.0));
    let length = rng.between(0.45, 0.62);
    let mut clumps = String::new();
    let hh = r_ * 1.1;
    let on = |ang: f64, r: f64| pt(c0.x + ang.cos() * r, c0.y + ang.sin() * r);
    let from = PI * 0.95;
    let to = PI * 0.05;
    let step = (from - to) / count;
    let mut i = 0.0;
    while i < count {
        let a0 = -(from - i * step);
        let a1 = -(from - (i + 1.0) * step);
        let am = (a0 + a1) / 2.0;
        let out = pt(am.cos(), am.sin());
        let side = am.cos().abs();
        let fall = length * (0.35 + 0.65 * side) + rng.between(-0.04, 0.04);
        let r0 = on(a0, hh);
        let r1 = on(a1, hh);
        let tip = pt(
            c0.x + out.x * hh * (0.75 + 0.35 * side) + rng.between(-0.04, 0.04),
            r0.y.max(r1.y) + fall,
        );
        let swing = (tip.x - (r0.x + r1.x) / 2.0) * 0.3;
        let lock = [
            r0,
            pt(
                (r0.x * 2.0 + tip.x) / 3.0 - swing,
                (r0.y * 2.0 + tip.y) / 3.0,
            ),
            tip,
            pt(
                (r1.x * 2.0 + tip.x) / 3.0 - swing,
                (r1.y * 2.0 + tip.y) / 3.0,
            ),
            r1,
        ];
        let lm: Vec<Pt> = lock.iter().map(|&p| f.map(p)).collect();
        clumps += &open(&lm, &sk(0.008 * k));
        i += 1.0;
    }
    let cap = [
        on(-from, hh),
        on((-from - PI / 2.0) / 2.0, hh * 1.04),
        pt(part.x, c0.y - hh * 1.08),
        on((-to - PI / 2.0) / 2.0, hh * 1.04),
        on(-to, hh),
    ];
    let cm: Vec<Pt> = cap.iter().map(|&p| f.map(p)).collect();
    clumps += &open(&cm, &sk(0.008 * k));
    let head = circle(f.map(c0), r_ * k, &stroke(0.007 * k, GUIDE));
    let part_dot = circle(f.map(part), 6.0, &format!(r#"fill="{GUIDE}""#));
    Target {
        prompt: svg_doc(w, h, &format!("{head}{part_dot}{clumps}"), true),
        answer: svg_doc(w, h, &clumps, true),
        guide: Some(svg_doc(w, h, &format!("{head}{part_dot}"), false)),
        ..Target::default()
    }
}

/// How much bigger than a grown-up's a head is drawn at `units` heads tall.
pub fn head_size(units: f64) -> f64 {
    1.0 + (5.0 - units).clamp(0.0, 3.0) * 0.2
}

pub fn anime_heads_tall(rng: &mut Rng, w: f64, h: f64) -> Target {
    let units = rng.pick(&[2.0, 2.5, 3.0, 4.0, 5.0, 6.5, 7.5, 8.0]);
    let height = h * 0.86;
    let u = height / units;
    let top = (h - height) / 2.0;
    let cx = w / 2.0 + rng.between(-0.04, 0.04) * w;
    let at = |k: f64| top + k * u;
    let big = head_size(units);
    let head_w = u * 0.38 * (1.0 + (big - 1.0) * 0.6);
    let head = ell(pt(cx, at(0.5)), head_w, u * 0.5, &sk(4.0));
    let body = height - u;
    let b = |f: f64| at(1.0) + f * body;
    let shoulder = u * 0.95 * (body / (7.0 * u)).sqrt();
    let hip = shoulder * 0.65;
    let torso = poly(
        &[
            pt(cx - shoulder, b(0.06)),
            pt(cx + shoulder, b(0.06)),
            pt(cx + hip, b(0.45)),
            pt(cx - hip, b(0.45)),
            pt(cx - shoulder, b(0.06)),
        ],
        &sk(4.0),
    );
    let neck = poly(&[pt(cx, at(1.0)), pt(cx, b(0.06))], &sk(4.0));
    let arm_a = rng.between(6.0, 28.0);
    let leg_a = rng.between(2.0, 10.0);
    let limb = |a: Pt, len: f64, deg: f64| {
        pt(
            a.x + (deg * PI / 180.0).sin() * len,
            a.y + (deg * PI / 180.0).cos() * len,
        )
    };
    let arms: String = [-1.0, 1.0]
        .iter()
        .map(|&s| {
            let sh = pt(cx + s * shoulder, b(0.08));
            let el = limb(sh, body * 0.23, s * arm_a);
            let wr = limb(el, body * 0.2, s * arm_a * 0.6);
            poly(&[sh, el, wr], &sk(4.0)) + &circle(wr, 4f64.max(u * 0.1), &sk(3.0))
        })
        .collect();
    let legs: String = [-1.0, 1.0]
        .iter()
        .map(|&s| {
            let hp = pt(cx + s * hip * 0.6, b(0.45));
            let kn = limb(hp, body * 0.27, s * leg_a);
            let an = pt(kn.x + s * 2.0, b(0.99));
            poly(&[hp, kn, an], &sk(4.0)) + &poly(&[an, pt(an.x + s * u * 0.25, an.y)], &sk(4.0))
        })
        .collect();
    let tick_attr = format!(r#"stroke="{GUIDE}" stroke-width="3""#);
    let tick = |y: f64| {
        poly(
            &[pt(cx + head_w * 2.6, y), pt(cx + head_w * 3.2, y)],
            &tick_attr,
        )
    };
    let mut ticks: String = (0..=units.floor() as usize)
        .map(|i| tick(at(i as f64)))
        .collect();
    if units % 1.0 != 0.0 {
        ticks += &tick(at(units));
    }
    let label = format!(
        r#"<text x="{}" y="{}" fill="{GUIDE}" font-size="18" font-family="sans-serif">{} heads</text>"#,
        n(cx + head_w * 3.4),
        n(at(0.5) + 6.0),
        show(units)
    );
    let figure = format!("{head}{neck}{torso}{arms}{legs}");
    Target {
        prompt: svg_doc(w, h, &format!("{ticks}{label}{figure}"), true),
        answer: svg_doc(w, h, &figure, true),
        guide: Some(svg_doc(w, h, &format!("{ticks}{label}"), false)),
        ..Target::default()
    }
}

/// (name, brow inner and outer raise, eyes open, mouth curve, mouth open)
const EXPRESSIONS: [(&str, [f64; 2], f64, f64, f64); 5] = [
    ("happy", [0.02, 0.0], 0.25, 0.06, 0.03),
    ("sad", [0.05, -0.03], 0.8, -0.04, 0.0),
    ("angry", [-0.05, 0.03], 0.7, -0.03, 0.02),
    ("surprised", [0.06, 0.06], 1.1, 0.0, 0.07),
    ("smug", [0.0, 0.02], 0.45, 0.03, 0.0),
];

pub fn anime_expressions(rng: &mut Rng, w: f64, h: f64) -> Target {
    let (name, brow0, open_, curve0, gape0) = EXPRESSIONS[rng.pick(&[0usize, 1, 2, 3, 4])];
    let strength = rng.between(0.75, 1.25);
    let brow = [brow0[0] * strength, brow0[1] * strength];
    let curve = curve0 * strength;
    let gape = gape0 * strength;
    let fit = fitter(&[pt(-0.6, -0.02), pt(0.6, 1.04)], w, h, 0.88);
    let tilt = rng.between(-7.0, 7.0);
    let k = fit.k;
    let pivot = fit.map(pt(0.0, 0.5));
    let map = |p: Pt| rotate(fit.map(p), tilt, pivot);
    let ms = |ps: &[Pt]| ps.iter().map(|&p| map(p)).collect::<Vec<_>>();
    let r_ = 0.4;
    let eye_y = rng.between(0.55, 0.61);
    let cranium = circle(map(pt(0.0, 0.42)), r_ * k, &stroke(0.007 * k, GUIDE));
    let jaw = open(
        &ms(&[
            pt(-r_ * 0.98, 0.52),
            pt(-0.3, 0.78),
            pt(0.0, 1.0),
            pt(0.3, 0.78),
            pt(r_ * 0.98, 0.52),
        ]),
        &stroke(0.007 * k, GUIDE),
    );
    let mut feats = String::new();
    for s in [-1.0, 1.0] {
        let ec = pt(s * 0.15, eye_y);
        let inner = pt(s * 0.06, eye_y - 0.13 - brow[0]);
        let outer = pt(s * 0.25, eye_y - 0.12 - brow[1]);
        feats += &open(
            &ms(&[
                inner,
                pt(s * 0.15, (inner.y + outer.y) / 2.0 - 0.015),
                outer,
            ]),
            &sk(0.012 * k),
        );
        let top = eye_y - 0.06 * open_;
        let bot = eye_y + 0.05 * open_.min(1.0);
        if open_ < 0.35 {
            feats += &open(
                &ms(&[
                    pt(s * 0.07, eye_y),
                    pt(s * 0.15, eye_y - 0.05),
                    pt(s * 0.23, eye_y),
                ]),
                &sk(0.012 * k),
            );
        } else {
            feats += &open(
                &ms(&[
                    pt(s * 0.06, eye_y),
                    pt(s * 0.15, top),
                    pt(s * 0.24, eye_y - 0.01),
                ]),
                &sk(0.014 * k),
            );
            feats += &ell(
                map(pt(ec.x, (top + bot) / 2.0 + 0.005)),
                0.045 * k,
                ((bot - top) / 2.0) * 0.9 * k,
                &format!(r#"fill="{INK}""#),
            );
        }
    }
    let my = 0.86;
    feats += &open(
        &ms(&[pt(-0.07, my), pt(0.0, my + curve), pt(0.07, my)]),
        &sk(0.01 * k),
    );
    if gape > 0.0 {
        feats += &open(
            &ms(&[
                pt(-0.06, my + 0.005),
                pt(0.0, my + curve + gape),
                pt(0.06, my + 0.005),
            ]),
            &sk(0.01 * k),
        );
    }
    let label = tag(w, h, name);
    Target {
        prompt: svg_doc(w, h, &format!("{cranium}{jaw}{label}{feats}"), true),
        answer: svg_doc(w, h, &feats, true),
        guide: Some(svg_doc(w, h, &format!("{cranium}{jaw}{label}"), false)),
        ..Target::default()
    }
}

pub fn anime_hands(rng: &mut Rng, w: f64, h: f64) -> Target {
    let pose = rng.pick(&["open", "point", "peace", "relaxed"]);
    let f = fitter(&[pt(-0.55, -0.15), pt(0.55, 1.05)], w, h, 0.86);
    let k = f.k;
    let turn = rng.between(-15.0, 15.0);
    let tt = |p: Pt| f.map(rotate(p, turn, pt(0.0, 0.7)));
    let ts = |ps: &[Pt]| ps.iter().map(|&p| tt(p)).collect::<Vec<_>>();
    let palm = [
        pt(-0.2, 1.0),
        pt(-0.24, 0.62),
        pt(-0.2, 0.45),
        pt(0.2, 0.43),
        pt(0.25, 0.6),
        pt(0.2, 1.0),
    ];
    let lens = [0.36, 0.42, 0.39, 0.3];
    let bases = [-0.15, -0.05, 0.05, 0.15];
    let up = match pose {
        "point" => [true, false, false, false],
        "peace" => [true, true, false, false],
        _ => [true; 4],
    };
    let fingers: String = bases
        .iter()
        .enumerate()
        .map(|(i, &bx)| {
            let fi = i as f64;
            let spread = (fi - 1.5)
                * (if pose == "open" {
                    9.0
                } else if pose == "peace" && i < 2 {
                    12.0
                } else {
                    3.0
                });
            let curl = if pose == "relaxed" {
                18.0 + fi * 6.0
            } else {
                0.0
            };
            let base = pt(bx, 0.45);
            if !up[i] {
                let knuckle = ts(&[base, pt(bx, 0.37), pt(bx + 0.01, 0.45)]);
                return open(&knuckle, &sk(0.06 * k)) + &open(&knuckle, &stroke(0.035 * k, "#fff"));
            }
            let len = lens[i];
            let dir = spread * PI / 180.0;
            let mid = pt(bx + dir.sin() * len * 0.55, 0.45 - dir.cos() * len * 0.55);
            let tip = rotate(pt(bx + dir.sin() * len, 0.45 - dir.cos() * len), curl, mid);
            let pts = ts(&[base, mid, tip]);
            open(&pts, &sk(0.06 * k)) + &open(&pts, &stroke(0.035 * k, "#fff"))
        })
        .collect();
    let thumb_tip = if pose == "point" || pose == "peace" {
        pt(0.02, 0.55)
    } else {
        pt(-0.42, 0.45)
    };
    let tp = ts(&[pt(-0.22, 0.8), pt(-0.32, 0.62), thumb_tip]);
    let thumb = open(&tp, &sk(0.065 * k)) + &open(&tp, &stroke(0.04 * k, "#fff"));
    let palm_shape = closed(&ts(&palm), &sk(0.012 * k));
    let bx = poly(
        &ts(&[
            pt(-0.25, 1.0),
            pt(-0.25, 0.43),
            pt(0.25, 0.43),
            pt(0.25, 1.0),
            pt(-0.25, 1.0),
        ]),
        &dash7(),
    );
    let label = tag(w, h, pose);
    let hand = format!("{fingers}{thumb}{palm_shape}");
    Target {
        prompt: svg_doc(w, h, &format!("{bx}{label}{hand}"), true),
        answer: svg_doc(w, h, &hand, true),
        guide: Some(svg_doc(w, h, &format!("{bx}{label}"), false)),
        ..Target::default()
    }
}
