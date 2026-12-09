//! The first drills' targets (`apps/web/src/lib/drills.ts`).

use std::f64::consts::PI;

use crate::Target;
use crate::js::{Rng, n, show};
use crate::svg::*;

/// Random non-convex polygon (a "star-ish" shape), clockwise.
fn random_polygon(rng: &mut Rng, c: Pt, r: f64, sides: usize) -> Vec<Pt> {
    let ph = rng.float() * 6.283;
    (0..sides)
        .map(|i| {
            let t = ph + (i as f64 / sides as f64) * PI * 2.0 + rng.between(-0.2, 0.2);
            let rr = r * rng.between(0.45, 1.0);
            pt(c.x + t.cos() * rr, c.y + t.sin() * rr * 0.85)
        })
        .collect()
}

/// Hull reduced to `max` corners by dropping the corner that adds the least area.
fn envelope(points: &[Pt], max: usize) -> Vec<Pt> {
    let mut h = convex_hull(points);
    while h.len() > max {
        let (mut best, mut best_area) = (0, f64::INFINITY);
        for i in 0..h.len() {
            let a = cross(h[(i + h.len() - 1) % h.len()], h[i], h[(i + 1) % h.len()]).abs();
            if a < best_area {
                best = i;
                best_area = a;
            }
        }
        h.remove(best);
    }
    h
}

/// A blob of random size and proportions, somewhere near the middle of the canvas.
fn random_blob(rng: &mut Rng, w: f64, h: f64, scale: f64) -> Vec<Pt> {
    let rx = rng.between(0.18, 0.34) * w * scale;
    let ry = rng.between(0.2, 0.36) * h * scale;
    let cx = w / 2.0 + rng.between(-0.06, 0.06) * w;
    let cy = h / 2.0 + rng.between(-0.05, 0.05) * h;
    blob_points(rng, pt(cx, cy), rx, ry, 40)
}

pub fn ghosted_lines(rng: &mut Rng, w: f64, h: f64) -> Target {
    let m = 70.0;
    let (mut a, mut b);
    loop {
        a = pt(rng.between(m, w - m), rng.between(m, h - m));
        b = pt(rng.between(m, w - m), rng.between(m, h - m));
        if (b.x - a.x).hypot(b.y - a.y) >= w.min(h) * 0.45 {
            break;
        }
    }
    let dots: String = [a, b]
        .iter()
        .map(|p| {
            format!(
                r#"<circle cx="{}" cy="{}" r="8" fill="{DOT}"/>"#,
                n(p.x),
                n(p.y)
            )
        })
        .collect();
    Target {
        prompt: svg_doc(
            w,
            h,
            &(line(
                a,
                b,
                &format!(r#"stroke="{PALE}" stroke-width="3" stroke-dasharray="2 14""#),
            ) + &dots),
            true,
        ),
        answer: svg_doc(w, h, &line(a, b, &ink_line()), true),
        guide: Some(svg_doc(w, h, &dots, false)),
        segment: Some((a, b)),
        ..Target::default()
    }
}

pub fn angle_matching(rng: &mut Rng, w: f64, h: f64) -> Target {
    let angle = rng.pick(&[-1.0, 1.0]) * rng.between(12.0, 78.0);
    let len = (w / 2.0).min(h) * rng.between(0.55, 0.75);
    let rad = angle * PI / 180.0;
    let seg = |cx: f64| {
        let dx = (rad.cos() * len) / 2.0;
        let dy = (rad.sin() * len) / 2.0;
        (pt(cx - dx, h / 2.0 - dy), pt(cx + dx, h / 2.0 + dy))
    };
    let (a, b) = seg(w * 0.25);
    let (c, d) = seg(w * 0.75);
    let slot = format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" rx="24" fill="none" stroke="{GUIDE}" stroke-width="2" stroke-dasharray="10 10"/>"#,
        n(w * 0.53),
        n(h * 0.08),
        n(w * 0.44),
        n(h * 0.84)
    );
    let divider = line(
        pt(w / 2.0, h * 0.1),
        pt(w / 2.0, h * 0.9),
        &format!(r#"stroke="{PALE}" stroke-width="2""#),
    );
    Target {
        prompt: svg_doc(w, h, &(line(a, b, &ink_line()) + &slot), true),
        answer: svg_doc(w, h, &line(c, d, &ink_line()), true),
        guide: Some(svg_doc(
            w,
            h,
            &(line(a, b, r##"stroke="#9b978e" stroke-width="4""##) + &divider + &slot),
            false,
        )),
        angle: Some(((angle % 180.0) + 180.0) % 180.0),
        ..Target::default()
    }
}

pub fn ellipse_pages(rng: &mut Rng, w: f64, h: f64) -> Target {
    let rx = rng.between(0.12, 0.38) * w;
    let ry = rx * rng.between(0.18, 1.0);
    let deg = rng.between(-90.0, 90.0);
    let cx = w / 2.0 + rng.between(-0.05, 0.05) * w;
    let cy = h / 2.0 + rng.between(-0.05, 0.05) * h;
    let c = pt(cx, cy);
    let fit = 1f64.min((h * 0.44) / (rx * (deg * PI / 180.0).sin().abs()).max(ry));
    let shape = ellipse(
        c,
        rx * fit,
        ry * fit,
        deg,
        &format!(r#"fill="none" stroke="{INK}" stroke-width="4""#),
    );
    let r = deg * PI / 180.0;
    let ax = |len: f64, t: f64| {
        line(
            pt(c.x - t.cos() * len, c.y - t.sin() * len),
            pt(c.x + t.cos() * len, c.y + t.sin() * len),
            &format!(r#"stroke="{GUIDE}" stroke-width="2" stroke-dasharray="6 8""#),
        )
    };
    let axes = ax(rx * fit + 24.0, r) + &ax(ry * fit + 24.0, r + PI / 2.0);
    Target {
        prompt: svg_doc(w, h, &(axes + &shape), true),
        answer: svg_doc(w, h, &shape, true),
        ..Target::default()
    }
}

pub fn block_in_boxes(rng: &mut Rng, w: f64, h: f64) -> Target {
    let count = 2 + (rng.float() * 2.0).floor() as usize;
    let total = h * rng.between(0.6, 0.8);
    let parts: Vec<f64> = (0..count).map(|_| rng.between(0.6, 1.4)).collect();
    let sum: f64 = parts.iter().fold(0.0, |s, p| s + p);
    let cx = w / 2.0 + rng.between(-0.05, 0.05) * w;
    let mut y = (h + total) / 2.0;
    let mut boxes = Vec::new();
    for p in &parts {
        let bh = (p / sum) * total;
        let bw = rng.between(0.14, 0.55) * w;
        let off = rng.between(-0.04, 0.04) * w;
        y -= bh;
        boxes.push((cx - bw / 2.0 + off, y, bw, bh));
    }
    let rect = |b: &(f64, f64, f64, f64), attrs: &str| {
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" {attrs}/>"#,
            n(b.0),
            n(b.1),
            n(b.2),
            n(b.3)
        )
    };
    Target {
        prompt: svg_doc(
            w,
            h,
            &boxes
                .iter()
                .map(|b| rect(b, &format!(r#"fill="{PALE}""#)))
                .collect::<String>(),
            true,
        ),
        answer: svg_doc(
            w,
            h,
            &boxes
                .iter()
                .map(|b| {
                    rect(
                        b,
                        &format!(r#"fill="none" stroke="{INK}" stroke-width="4""#),
                    )
                })
                .collect::<String>(),
            true,
        ),
        ..Target::default()
    }
}

pub fn four_corner_marks(rng: &mut Rng, w: f64, h: f64) -> Target {
    let pts = random_blob(rng, w, h, 1.0);
    let Box4 { x0, y0, x1, y1 } = bbox(&pts);
    let arm = (x1 - x0).min(y1 - y0) * 0.18;
    let tick = |x: f64, y: f64, sx: f64, sy: f64| {
        format!(
            r#"<path d="M{} {} L{} {} L{} {}" fill="none" stroke="{INK}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>"#,
            n(x + sx * arm),
            n(y),
            n(x),
            n(y),
            n(x),
            n(y + sy * arm)
        )
    };
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!(r#"<path d="{}" fill="{PALE}"/>"#, smooth_path(&pts)),
            true,
        ),
        answer: svg_doc(
            w,
            h,
            &(tick(x0, y0, 1.0, 1.0)
                + &tick(x1, y0, -1.0, 1.0)
                + &tick(x0, y1, 1.0, -1.0)
                + &tick(x1, y1, -1.0, -1.0)),
            true,
        ),
        ..Target::default()
    }
}

pub fn envelope_shapes(rng: &mut Rng, w: f64, h: f64) -> Target {
    let pts = random_blob(rng, w, h, 1.0);
    let env = envelope(&pts, 5 + (rng.float() * 3.0).floor() as usize);
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!(r#"<path d="{}" fill="{PALE}"/>"#, smooth_path(&pts)),
            true,
        ),
        answer: svg_doc(
            w,
            h,
            &format!(
                r#"<path d="{}" fill="none" stroke="{INK}" stroke-width="4" stroke-linejoin="round"/>"#,
                poly_path(&env)
            ),
            true,
        ),
        ..Target::default()
    }
}

pub fn silhouette_fill(rng: &mut Rng, w: f64, h: f64) -> Target {
    let pts = random_blob(rng, w, h, 0.9);
    let shape = svg_doc(
        w,
        h,
        &format!(r#"<path d="{}" fill="{INK}"/>"#, smooth_path(&pts)),
        true,
    );
    Target {
        prompt: shape.clone(),
        answer: shape,
        ..Target::default()
    }
}

fn grid_lines(w: f64, h: f64, attrs: &str) -> String {
    let mut s = format!(
        r#"<rect x="1" y="1" width="{}" height="{}" fill="none" {attrs}/>"#,
        show(w - 2.0),
        show(h - 2.0)
    );
    for i in 1..3 {
        let i = i as f64;
        s += &line(pt((w * i) / 3.0, 0.0), pt((w * i) / 3.0, h), attrs);
        s += &line(pt(0.0, (h * i) / 3.0), pt(w, (h * i) / 3.0), attrs);
    }
    s
}

pub fn grid_copy(rng: &mut Rng, w: f64, h: f64) -> Target {
    let cx = w / 2.0 + rng.between(-0.08, 0.08) * w;
    let cy = h / 2.0 + rng.between(-0.06, 0.06) * h;
    let r = w.min(h) * 0.42;
    let sides = 6 + (rng.float() * 4.0).floor() as usize;
    let pts = random_polygon(rng, pt(cx, cy), r, sides);
    let shape = format!(
        r#"<path d="{}" fill="none" stroke="{INK}" stroke-width="4" stroke-linejoin="round"/>"#,
        poly_path(&pts)
    );
    let grid = grid_lines(w, h, &format!(r#"stroke="{GUIDE}" stroke-width="2""#));
    Target {
        prompt: svg_doc(w, h, &(grid.clone() + &shape), true),
        answer: svg_doc(w, h, &shape, true),
        guide: Some(svg_doc(w, h, &grid, false)),
        ..Target::default()
    }
}

/// Five-step value scale greys, light to dark (0 = black, 255 = white).
pub const VALUE_STEPS: [f64; 5] = [235.0, 185.0, 135.0, 85.0, 35.0];

pub fn five_step_value_scale(rng: &mut Rng, w: f64, h: f64) -> Target {
    let gap = 14.0;
    let bw = ((w * rng.between(0.78, 0.9) - gap * 4.0) / 5.0).min(150.0);
    let bh = bw * rng.between(1.0, 1.5);
    let x0 = (w - (bw * 5.0 + gap * 4.0)) / 2.0;
    let y0 = (h - bh) / 2.0 + rng.between(-0.05, 0.05) * h;
    let bx = |i: usize, attrs: &str| {
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" {attrs}/>"#,
            n(x0 + i as f64 * (bw + gap)),
            n(y0),
            n(bw),
            n(bh)
        )
    };
    let fills: String = VALUE_STEPS
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let v = show(*v);
            bx(i, &format!(r#"fill="rgb({v},{v},{v})""#))
        })
        .collect();
    let outlines = |attrs: &str| (0..5).map(|i| bx(i, attrs)).collect::<String>();
    Target {
        prompt: svg_doc(
            w,
            h,
            &(fills.clone()
                + &outlines(&format!(r#"fill="none" stroke="{INK}" stroke-width="2""#))),
            true,
        ),
        answer: svg_doc(w, h, &fills, true),
        guide: Some(svg_doc(
            w,
            h,
            &outlines(&format!(
                r#"fill="none" stroke="{GUIDE}" stroke-width="2" stroke-dasharray="8 6""#
            )),
            false,
        )),
        ..Target::default()
    }
}

pub fn three_value_thumbnail(rng: &mut Rng, w: f64, h: f64) -> Target {
    let fw = w * 0.8;
    let fh = h * 0.8;
    let fx = (w - fw) / 2.0;
    let fy = (h - fh) / 2.0;
    let id = format!("pp-frame-{}", show((rng.float() * 1e9).floor()));
    let clip = format!(
        r#"<clipPath id="{id}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath>"#,
        n(fx),
        n(fy),
        n(fw),
        n(fh)
    );
    let c1 = pt(
        fx + fw * rng.between(0.3, 0.7),
        fy + fh * rng.between(0.65, 0.9),
    );
    let (r1x, r1y) = (fw * rng.between(0.45, 0.65), fh * rng.between(0.35, 0.5));
    let mid = blob_points(rng, c1, r1x, r1y, 40);
    let c2 = pt(
        fx + fw * rng.between(0.25, 0.75),
        fy + fh * rng.between(0.35, 0.6),
    );
    let (r2x, r2y) = (fw * rng.between(0.1, 0.18), fh * rng.between(0.14, 0.24));
    let dark = blob_points(rng, c2, r2x, r2y, 40);
    let body = format!(
        r#"<defs>{clip}</defs><g clip-path="url(#{id})"><path d="{}" fill="rgb(150,150,150)"/><path d="{}" fill="rgb(40,40,40)"/></g>"#,
        smooth_path(&mid),
        smooth_path(&dark)
    );
    let frame = |attrs: &str| {
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="none" {attrs}/>"#,
            n(fx),
            n(fy),
            n(fw),
            n(fh)
        )
    };
    Target {
        prompt: svg_doc(
            w,
            h,
            &(body.clone() + &frame(&format!(r#"stroke="{INK}" stroke-width="2""#))),
            true,
        ),
        answer: svg_doc(w, h, &body, true),
        guide: Some(svg_doc(
            w,
            h,
            &frame(&format!(
                r#"stroke="{GUIDE}" stroke-width="2" stroke-dasharray="8 6""#
            )),
            false,
        )),
        ..Target::default()
    }
}

/// A mannequin built from ovals, `units` heads tall, with head-unit marks beside it.
pub fn head_units(rng: &mut Rng, w: f64, h: f64) -> Target {
    let units = rng.pick(&[6.0, 7.0, 7.5, 8.0]);
    let height = h * 0.86;
    let u = height / units;
    let top = (h - height) / 2.0;
    let cx = w / 2.0 + rng.between(-0.04, 0.04) * w;
    let at = |k: f64| top + k * u;
    let hh = |f: f64| top + f * height;
    let shoulder_w = u * rng.between(0.9, 1.1);
    let hip_w = u * rng.between(0.6, 0.8);
    let sh_l = pt(cx - shoulder_w, hh(0.19));
    let sh_r = pt(cx + shoulder_w, hh(0.19));
    let hip_l = pt(cx - hip_w * 0.6, hh(0.52));
    let hip_r = pt(cx + hip_w * 0.6, hh(0.52));
    let limb = |a: Pt, len: f64, deg: f64| {
        pt(
            a.x + (deg * PI / 180.0).sin() * len,
            a.y + (deg * PI / 180.0).cos() * len,
        )
    };
    let arm_l = rng.between(8.0, 40.0);
    let arm_r = rng.between(8.0, 40.0);
    let leg_l = rng.between(2.0, 14.0);
    let leg_r = rng.between(2.0, 14.0);
    let el_l = limb(sh_l, height * 0.19, arm_l);
    let el_r = limb(sh_r, height * 0.19, -arm_r);
    let wr_l = limb(el_l, height * 0.16, arm_l * 0.4);
    let wr_r = limb(el_r, height * 0.16, -arm_r * 0.4);
    let kn_l = limb(hip_l, height * 0.24, leg_l);
    let kn_r = limb(hip_r, height * 0.24, -leg_r);
    let an_l = pt(kn_l.x + (kn_l.x - hip_l.x) * 0.3, top + height - u * 0.08);
    let an_r = pt(kn_r.x + (kn_r.x - hip_r.x) * 0.3, top + height - u * 0.08);
    let stroke = format!(r#"fill="none" stroke="{INK}" stroke-width="4""#);
    let bone = |a: Pt, b: Pt, t: f64| {
        let c = pt((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let len = (b.x - a.x).hypot(b.y - a.y);
        ellipse(
            c,
            len / 2.0,
            t,
            ((b.y - a.y).atan2(b.x - a.x) * 180.0) / PI,
            &stroke,
        )
    };
    let figure = ellipse(pt(cx, at(0.5)), u * 0.36, u * 0.5, 0.0, &stroke)
        + &ellipse(
            pt(cx, hh(0.29)),
            shoulder_w * 0.95,
            (hh(0.42) - hh(0.17)) / 2.0,
            0.0,
            &stroke,
        )
        + &ellipse(pt(cx, hh(0.5)), hip_w, u * 0.42, 0.0, &stroke)
        + &bone(sh_l, el_l, u * 0.16)
        + &bone(el_l, wr_l, u * 0.13)
        + &bone(sh_r, el_r, u * 0.16)
        + &bone(el_r, wr_r, u * 0.13)
        + &bone(hip_l, kn_l, u * 0.22)
        + &bone(kn_l, an_l, u * 0.17)
        + &bone(hip_r, kn_r, u * 0.22)
        + &bone(kn_r, an_r, u * 0.17);
    let mut ruler = String::new();
    let rx = 40f64.max(cx - u * 2.6);
    let guide = format!(r#"stroke="{GUIDE}" stroke-width="2""#);
    let mut k = 0.0;
    while k <= units.ceil() {
        let y = at(k).min(top + height);
        ruler += &line(pt(rx - 10.0, y), pt(rx + 10.0, y), &guide);
        if k < units {
            ruler += &format!(
                r#"<text x="{}" y="{}" font-family="sans-serif" font-size="18" font-weight="700" fill="{GUIDE}" text-anchor="end">{}</text>"#,
                n(rx - 18.0),
                n(at(k + 0.5).min(top + height) + 6.0),
                show(k + 1.0)
            );
        }
        k += 1.0;
    }
    ruler += &line(pt(rx, top), pt(rx, top + height), &guide);
    Target {
        prompt: svg_doc(w, h, &(ruler + &figure), true),
        answer: svg_doc(w, h, &figure, true),
        ..Target::default()
    }
}

/// Fallback subject for the contour drills when no reference picture is available.
pub fn contour_subject(rng: &mut Rng, w: f64, h: f64) -> Target {
    let outer = random_blob(rng, w, h, 1.0);
    let Box4 { x0, y0, x1, y1 } = bbox(&outer);
    let c = pt(
        x0 + (x1 - x0) * rng.between(0.4, 0.6),
        y0 + (y1 - y0) * rng.between(0.35, 0.6),
    );
    let inner = blob_points(rng, c, (x1 - x0) * 0.16, (y1 - y0) * 0.14, 40);
    let attrs = format!(r#"fill="none" stroke="{INK}" stroke-width="4" stroke-linejoin="round""#);
    let pic = svg_doc(
        w,
        h,
        &format!(
            r#"<path d="{}" {attrs}/><path d="{}" {attrs}/>"#,
            smooth_path(&outer),
            smooth_path(&inner)
        ),
        true,
    );
    Target {
        prompt: pic.clone(),
        answer: pic,
        ..Target::default()
    }
}
