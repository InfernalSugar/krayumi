//! The M8 drills' targets, part three (`apps/web/src/lib/drill/targets.ts`): value
//! techniques, composition, line weight, exaggeration.

use std::f64::consts::PI;

use super::m8a::{add, dot, ellipse_u, polar, rect_svg, stroke};
use crate::Target;
use crate::js::{Rng, n, show, u};
use crate::svg::*;

pub fn hatching_patches(rng: &mut Rng, w: f64, h: f64) -> Target {
    let count = rng.pick(&[4usize, 5]);
    let gap = 18.0;
    let cf = count as f64;
    let pw = (w * 0.88 - gap * (cf - 1.0)) / cf;
    let ph = (h * rng.between(0.4, 0.6)).min(pw * 1.8);
    let x0 = (w - (pw * cf + gap * (cf - 1.0))) / 2.0;
    let y0 = (h - ph) / 2.0;
    let a = rng.pick(&[1.0, -1.0]) * rng.between(25.0, 65.0);
    let cross_a = a + rng.pick(&[1.0, -1.0]) * rng.between(70.0, 100.0);
    let levels: [Vec<(f64, f64)>; 5] = [
        vec![(a, 26.0)],
        vec![(a, 13.0)],
        vec![(a, 13.0), (cross_a, 13.0)],
        vec![(a, 9.0), (cross_a, 9.0)],
        vec![(a, 7.0), (cross_a, 7.0), ((a + cross_a) / 2.0 + 90.0, 9.0)],
    ];
    let used: &[usize] = if count == 5 {
        &[0, 1, 2, 3, 4]
    } else {
        &[0, 1, 3, 4]
    };
    let (mut ink, mut boxes, mut guide) = (String::new(), String::new(), String::new());
    for (i, &lvl) in used.iter().enumerate() {
        let i = i as f64;
        let r = Box4 {
            x0: x0 + i * (pw + gap),
            y0,
            x1: x0 + i * (pw + gap) + pw,
            y1: y0 + ph,
        };
        let c = pt((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
        let reach = pw.hypot(ph) / 2.0 + 4.0;
        for &(deg, spacing) in &levels[lvl] {
            let d = polar(1.0, deg);
            let nrm = pt(-d.y, d.x);
            let mut o = -reach;
            while o <= reach {
                let j = (rng.float() - 0.5) * spacing * 0.3;
                let p = add(c, pt(nrm.x * (o + j), nrm.y * (o + j)));
                if let Some((s0, s1)) = clip_segment(
                    add(p, pt(-d.x * reach, -d.y * reach)),
                    add(p, pt(d.x * reach, d.y * reach)),
                    Box4 {
                        x0: r.x0 + 3.0,
                        y0: r.y0 + 3.0,
                        x1: r.x1 - 3.0,
                        y1: r.y1 - 3.0,
                    },
                ) {
                    ink += &line(s0, s1, &format!(r#"stroke="{INK}" stroke-width="2.4""#));
                }
                o += spacing;
            }
        }
        boxes += &rect_svg(
            r.x0,
            r.y0,
            pw,
            ph,
            &format!(r#"fill="none" stroke="{INK}" stroke-width="1.5""#),
        );
        guide += &rect_svg(r.x0, r.y0, pw, ph, &dashed());
    }
    Target {
        prompt: svg_doc(w, h, &(ink.clone() + &boxes), true),
        answer: svg_doc(w, h, &ink, true),
        guide: Some(svg_doc(w, h, &guide, false)),
        ..Target::default()
    }
}

pub fn soft_blend(rng: &mut Rng, w: f64, h: f64) -> Target {
    let dir = rng.pick(&["right", "left", "down", "up"]);
    let horiz = dir == "right" || dir == "left";
    let bw = if horiz {
        w * rng.between(0.7, 0.86)
    } else {
        w * rng.between(0.3, 0.45)
    };
    let bh = if horiz {
        h * rng.between(0.25, 0.4)
    } else {
        h * rng.between(0.72, 0.84)
    };
    let x = (w - bw) / 2.0;
    let y = (h - bh) / 2.0;
    let id = uid(rng, "blend");
    let v = match dir {
        "right" => [0, 0, 1, 0],
        "left" => [1, 0, 0, 0],
        "down" => [0, 0, 0, 1],
        _ => [0, 1, 0, 0],
    };
    let gamma = rng.between(0.8, 1.25);
    let dark = rng.between(25.0, 50.0);
    let stops: String = [0.0, 0.25, 0.5, 0.75, 1.0]
        .iter()
        .map(|&t: &f64| {
            format!(
                r#"<stop offset="{}" stop-color="{}"/>"#,
                show(t),
                grey(dark + (250.0 - dark) * t.powf(gamma))
            )
        })
        .collect();
    let grad = format!(
        r#"<defs><linearGradient id="{id}" x1="{}" y1="{}" x2="{}" y2="{}">{stops}</linearGradient></defs>"#,
        v[0], v[1], v[2], v[3]
    );
    let fill = rect_svg(x, y, bw, bh, &format!(r#"fill="url(#{id})""#));
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!(
                "{grad}{fill}{}",
                rect_svg(
                    x,
                    y,
                    bw,
                    bh,
                    &format!(r#"fill="none" stroke="{INK}" stroke-width="2""#)
                )
            ),
            true,
        ),
        answer: svg_doc(w, h, &format!("{grad}{fill}"), true),
        guide: Some(svg_doc(w, h, &rect_svg(x, y, bw, bh, &dashed()), false)),
        ..Target::default()
    }
}

pub fn thirds_thumbnail(rng: &mut Rng, w: f64, h: f64) -> Target {
    let aspect = rng.pick(&[4.0 / 3.0, 16.0 / 9.0, 1.0, 3.0 / 4.0]);
    let fw = (w * 0.86).min(h * 0.86 * aspect);
    let fh = fw / aspect;
    let fx = (w - fw) / 2.0;
    let fy = (h - fh) / 2.0;
    let xx = |t: f64| fx + fw * t;
    let yy = |t: f64| fy + fh * t;
    let third = (if rng.float() < 0.5 { 1.0 } else { 2.0 }) / 3.0;
    let focus_x = (if rng.float() < 0.5 { 1.0 } else { 2.0 }) / 3.0 + rng.between(-0.03, 0.03);
    let scene = rng.pick(&["tree", "island", "figure"]);
    let mid = grey(150.0);
    let dark = grey(38.0);
    let mut body = String::new();
    if scene == "tree" {
        let hy = yy(third);
        let mut pts = Vec::new();
        for i in 0..=20 {
            let i = i as f64;
            pts.push(pt(
                xx(i / 20.0),
                hy + (i / 3.0 + rng.float()).sin() * fh * 0.015,
            ));
        }
        pts.extend([pt(xx(1.0), yy(1.0)), pt(xx(0.0), yy(1.0))]);
        body += &format!(r#"<path d="{} Z" fill="{mid}"/>"#, open_path(&pts));
        let th = fh * rng.between(0.35, 0.5);
        let base = pt(xx(focus_x), yy(0.95).min(hy + fh * 0.18));
        body += &rect_svg(
            base.x - fw * 0.012,
            base.y - th * 0.55,
            fw * 0.024,
            th * 0.55,
            &format!(r#"fill="{dark}""#),
        );
        let blob = blob_points(rng, pt(base.x, base.y - th * 0.7), fw * 0.09, th * 0.3, 40);
        body += &format!(r#"<path d="{}" fill="{dark}"/>"#, smooth_path(&blob));
    } else if scene == "island" {
        let hy = yy(third);
        body += &rect_svg(xx(0.0), hy, fw, yy(1.0) - hy, &format!(r#"fill="{mid}""#));
        let iw = fw * rng.between(0.14, 0.24);
        let ih = fh * rng.between(0.1, 0.2);
        let cx = xx(focus_x);
        body += &format!(
            r#"<path d="M{} {} Q{} {} {} {} Q{} {} {} {} Z" fill="{dark}"/>"#,
            n(cx - iw),
            n(hy + 2.0),
            n(cx - iw * 0.4),
            n(hy - ih * 1.4),
            n(cx + iw * 0.1),
            n(hy - ih),
            n(cx + iw * 0.7),
            n(hy - ih * 0.6),
            n(cx + iw),
            n(hy + 2.0)
        );
        let ccx = xx(1.0 - focus_x);
        let ccy = yy(third * rng.between(0.35, 0.55));
        let cw = fw * rng.between(0.08, 0.12);
        for (dx, dy, r) in [(-0.9, 0.15, 0.55), (0.0, -0.15, 0.75), (0.9, 0.15, 0.5)] {
            body += &ellipse(
                pt(ccx + dx * cw, ccy + dy * cw),
                r * cw * 1.3,
                r * cw * 0.8,
                0.0,
                &format!(r#"fill="{mid}""#),
            );
        }
    } else {
        let top = yy(rng.between(0.55, 0.7));
        let peak_x = xx(focus_x);
        body += &format!(
            r#"<path d="M{} {} Q{} {} {} {} L{} {} L{} {} Z" fill="{mid}"/>"#,
            n(xx(0.0)),
            n(yy(0.95)),
            n(peak_x),
            n(top - fh * 0.25),
            n(xx(1.0)),
            n(yy(0.85)),
            n(xx(1.0)),
            n(yy(1.0)),
            n(xx(0.0)),
            n(yy(1.0))
        );
        let fhgt = fh * 0.16;
        let q = |t: f64, a: f64, b: f64, c: f64| {
            (1.0 - t).powi(2) * a + 2.0 * (1.0 - t) * t * b + t * t * c
        };
        let mut t_best = 0.0;
        for s in 0..=200 {
            let t = s as f64 / 200.0;
            if (q(t, xx(0.0), peak_x, xx(1.0)) - peak_x).abs()
                < (q(t_best, xx(0.0), peak_x, xx(1.0)) - peak_x).abs()
            {
                t_best = t;
            }
        }
        let fyb = q(t_best, yy(0.95), top - fh * 0.25, yy(0.85)) + 2.0;
        body += &ellipse(
            pt(peak_x, fyb - fhgt),
            fhgt * 0.15,
            fhgt * 0.15,
            0.0,
            &format!(r#"fill="{dark}""#),
        );
        body += &format!(
            r#"<path d="M{} {} L{} {} L{} {} L{} {} Z" fill="{dark}"/>"#,
            n(peak_x - fhgt * 0.2),
            n(fyb + 4.0),
            n(peak_x - fhgt * 0.12),
            n(fyb - fhgt * 0.82),
            n(peak_x + fhgt * 0.12),
            n(fyb - fhgt * 0.82),
            n(peak_x + fhgt * 0.2),
            n(fyb + 4.0)
        );
    }
    let id = uid(rng, "thirds");
    let clipped = format!(
        r#"<defs><clipPath id="{id}">{}</clipPath></defs><g clip-path="url(#{id})">{body}</g>"#,
        rect_svg(fx, fy, fw, fh, "")
    );
    let thirds = |attrs: &str| {
        [1.0 / 3.0, 2.0 / 3.0]
            .iter()
            .map(|&t| {
                line(pt(xx(t), fy), pt(xx(t), fy + fh), attrs)
                    + &line(pt(fx, yy(t)), pt(fx + fw, yy(t)), attrs)
            })
            .collect::<String>()
    };
    let ta = format!(r#"stroke="{GUIDE}" stroke-width="1.5" stroke-dasharray="5 7""#);
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!(
                "{clipped}{}{}",
                thirds(&ta),
                rect_svg(
                    fx,
                    fy,
                    fw,
                    fh,
                    &format!(r#"fill="none" stroke="{INK}" stroke-width="2""#)
                )
            ),
            true,
        ),
        answer: svg_doc(w, h, &clipped, true),
        guide: Some(svg_doc(
            w,
            h,
            &(rect_svg(fx, fy, fw, fh, &dashed()) + &thirds(&ta)),
            false,
        )),
        ..Target::default()
    }
}

pub fn atmospheric_layers(rng: &mut Rng, w: f64, h: f64) -> Target {
    let fw = w * 0.88;
    let fh = h * 0.84;
    let fx = (w - fw) / 2.0;
    let fy = (h - fh) / 2.0;
    let values: Vec<f64> = [212.0, 168.0, 116.0, 46.0]
        .iter()
        .map(|v| v + rng.between(-8.0, 8.0))
        .collect();
    let mut body = String::new();
    for (i, value) in values.iter().enumerate() {
        let fi = i as f64;
        let base_y = fy + fh * (0.3 + fi * 0.16 + rng.between(-0.03, 0.03));
        let amp = fh * (0.035 + fi * 0.03);
        let waves: Vec<(f64, f64, f64)> = [1.0, 2.0, 4.0]
            .iter()
            .map(|&f| {
                let ff = f * rng.between(0.8, 1.3);
                let a = rng.between(0.4, 1.0) / f;
                let p = rng.float() * 6.28;
                (ff, a, p)
            })
            .collect();
        let mut pts: Vec<Pt> = (0..=40)
            .map(|s| {
                let t = s as f64 / 40.0;
                let y = base_y
                    - amp
                        * waves.iter().fold(0.0, |acc, wv| {
                            acc + wv.1 * (t * wv.0 * PI * 2.0 + wv.2).sin()
                        });
                pt(fx + fw * t, (fy + 6.0).max(y))
            })
            .collect();
        pts.extend([pt(fx + fw, fy + fh), pt(fx, fy + fh)]);
        body += &format!(
            r#"<path d="{} Z" fill="{}"/>"#,
            open_path(&pts),
            grey(*value)
        );
    }
    let frame = |attrs: &str| rect_svg(fx, fy, fw, fh, attrs);
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!(
                "{body}{}",
                frame(&format!(r#"fill="none" stroke="{INK}" stroke-width="2""#))
            ),
            true,
        ),
        answer: svg_doc(w, h, &body, true),
        guide: Some(svg_doc(w, h, &frame(&dashed()), false)),
        ..Target::default()
    }
}

pub fn tapered_line(rng: &mut Rng, w: f64, h: f64) -> Target {
    let m = 80.0;
    let (mut a, mut b);
    loop {
        a = pt(rng.between(m, w - m), rng.between(m, h - m));
        b = pt(rng.between(m, w - m), rng.between(m, h - m));
        if (b.x - a.x).hypot(b.y - a.y) >= w.min(h) * 0.6 {
            break;
        }
    }
    let w0 = rng.between(16.0, 26.0);
    let p = rng.between(0.8, 1.6);
    let len = (b.x - a.x).hypot(b.y - a.y);
    let d = pt((b.x - a.x) / len, (b.y - a.y) / len);
    let nrm = pt(-d.y, d.x);
    let mut left = Vec::new();
    let mut right = Vec::new();
    for i in 0..=24 {
        let t = i as f64 / 24.0;
        let half = (w0 * (1.0 - t).powf(p) + 1.5) / 2.0;
        let c = lerp(a, b, t);
        left.push(pt(c.x + nrm.x * half, c.y + nrm.y * half));
        right.push(pt(c.x - nrm.x * half, c.y - nrm.y * half));
    }
    right.reverse();
    left.extend(right);
    let shape =
        format!(r#"<path d="{}" fill="{INK}"/>"#, poly_path(&left)) + &dot(a, w0 / 2.0, INK);
    let marks = dot(a, 11.0, DOT)
        + &format!(
            r#"<circle cx="{}" cy="{}" r="5" fill="none" stroke="{DOT}" stroke-width="2.5"/>"#,
            n(b.x),
            n(b.y)
        );
    Target {
        prompt: svg_doc(w, h, &(shape.clone() + &marks), true),
        answer: svg_doc(w, h, &shape, true),
        guide: Some(svg_doc(w, h, &marks, false)),
        taper: Some((a, b)),
        ..Target::default()
    }
}

#[derive(Clone, Copy)]
struct Part {
    w: f64,
    h: f64,
}

/// (text, top's width and height factors, bottom's)
const PUSHES: [(&str, [f64; 2], [f64; 2]); 4] = [
    ("Push it: much taller and thinner", [0.7, 1.7], [0.7, 1.7]),
    ("Squash it: short and wide", [1.6, 0.6], [1.6, 0.6]),
    ("Push it: huge top, tiny bottom", [1.7, 1.6], [0.55, 0.6]),
    ("Push it: tiny top, huge bottom", [0.5, 0.55], [1.7, 1.6]),
];

fn two_part_shape(kind: &str, top: Part, bot: Part) -> String {
    let r = |x: f64, y: f64, w: f64, h: f64, rr: f64| {
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}"/>"#,
            u(x),
            u(y),
            u(w),
            u(h),
            u(rr)
        )
    };
    match kind {
        "mushroom" => {
            r(-bot.w / 2.0, -bot.h, bot.w, bot.h, bot.w * 0.25)
                + &format!(
                    r#"<path d="M{} {} Q{} {} 0 {} Q{} {} {} {} Z"/>"#,
                    u(-top.w / 2.0),
                    u(-bot.h),
                    u(-top.w / 2.0),
                    u(-bot.h - top.h * 1.3),
                    u(-bot.h - top.h),
                    u(top.w / 2.0),
                    u(-bot.h - top.h * 1.3),
                    u(top.w / 2.0),
                    u(-bot.h)
                )
        }
        "bottle" => {
            r(-bot.w / 2.0, -bot.h, bot.w, bot.h, bot.w * 0.2)
                + &r(
                    -top.w / 2.0,
                    -bot.h - top.h,
                    top.w,
                    top.h + 0.02,
                    top.w * 0.2,
                )
        }
        "critter" => {
            ellipse_u(pt(0.0, -bot.h / 2.0), bot.w / 2.0, bot.h / 2.0, "")
                + &ellipse_u(
                    pt(0.0, -bot.h - top.h / 2.0 + bot.h * 0.08),
                    top.w / 2.0,
                    top.h / 2.0,
                    "",
                )
        }
        _ => {
            r(-bot.w / 2.0, -bot.h, bot.w, bot.h, 0.0)
                + &format!(
                    r#"<path d="M{} {} L0 {} L{} {} Z"/>"#,
                    u(-top.w / 2.0),
                    u(-bot.h),
                    u(-bot.h - top.h),
                    u(top.w / 2.0),
                    u(-bot.h)
                )
        }
    }
}

pub fn exaggerate_shapes(rng: &mut Rng, w: f64, h: f64) -> Target {
    let kind = rng.pick(&["mushroom", "bottle", "critter", "house"]);
    let push = PUSHES[rng.pick(&[0usize, 1, 2, 3])];
    // (every kind's sizes are drawn, in this order, as the website's object literal does)
    let mut j = || rng.between(0.85, 1.15);
    let mut pair = |tw: f64, th: f64, bw: f64, bh: f64| {
        let t = Part {
            w: tw * j(),
            h: th * j(),
        };
        let b = Part {
            w: bw * j(),
            h: bh * j(),
        };
        (t, b)
    };
    let sizes = [
        ("mushroom", pair(1.0, 0.45, 0.32, 0.55)),
        ("bottle", pair(0.22, 0.4, 0.55, 0.75)),
        ("critter", pair(0.5, 0.45, 0.62, 0.6)),
        ("house", pair(0.95, 0.45, 0.75, 0.6)),
    ];
    let (top, bot) = sizes.iter().find(|s| s.0 == kind).map(|s| s.1).unwrap();
    let scale = |p: Part, f: [f64; 2]| Part {
        w: p.w * f[0],
        h: p.h * f[1],
    };
    let p_top = scale(top, push.1);
    let p_bot = scale(bot, push.2);
    let bx = |t: Part, b: Part| {
        (
            t.w.max(b.w),
            t.h * (if kind == "mushroom" { 1.15 } else { 1.0 }) + b.h,
        )
    };
    let place = |t: Part, b: Part, cx: f64, base: f64, k: f64, attrs: &str| {
        format!(
            r#"<g transform="translate({} {}) scale({})" {attrs}>{}</g>"#,
            n(cx),
            n(base),
            n(k),
            two_part_shape(kind, t, b)
        )
    };
    let outline = |k: f64| {
        format!(
            r#"fill="none" stroke="{INK}" stroke-width="{}" stroke-linejoin="round""#,
            u(4.0 / k)
        )
    };
    let ob = bx(top, bot);
    let ko = ((w * 0.36) / ob.0).min((h * 0.62) / ob.1);
    let prompt = label(pt(w / 2.0, 52.0), push.0, "middle", 30.0, INK)
        + &place(
            top,
            bot,
            w * 0.27,
            h * 0.86,
            ko,
            &format!(r#"fill="{PALE}""#),
        )
        + &place(top, bot, w * 0.27, h * 0.86, ko, &outline(ko))
        + &format!(
            r#"<path d="M{} {} L{} {} M{} {} L{} {} L{} {}" {}/>"#,
            n(w * 0.53),
            n(h * 0.55),
            n(w * 0.68),
            n(h * 0.55),
            n(w * 0.65),
            n(h * 0.5),
            n(w * 0.69),
            n(h * 0.55),
            n(w * 0.65),
            n(h * 0.6),
            stroke(6.0, DOT)
        )
        + &label(pt(w * 0.83, h * 0.56), "your", "middle", 26.0, GUIDE)
        + &label(pt(w * 0.83, h * 0.62), "version", "middle", 26.0, GUIDE);
    let pb = bx(p_top, p_bot);
    let kp = ((w * 0.8) / pb.0).min((h * 0.8) / pb.1);
    let answer = place(
        p_top,
        p_bot,
        w / 2.0,
        h / 2.0 + (pb.1 * kp) / 2.0,
        kp,
        &outline(kp),
    );
    Target {
        prompt: svg_doc(w, h, &prompt, true),
        answer: svg_doc(w, h, &answer, true),
        ..Target::default()
    }
}
