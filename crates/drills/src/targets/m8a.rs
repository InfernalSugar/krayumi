//! The M8 drills' targets, part one (`apps/web/src/lib/drill/targets.ts`): gesture,
//! negative space, faces, eyes, hands, animals.

use crate::Target;
use crate::js::{Rng, n, u};
use crate::svg::*;

/// Stroke attributes `width` wide in `colour`.
pub fn stroke(width: f64, colour: &str) -> String {
    format!(
        r#"fill="none" stroke="{colour}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round""#,
        n(width)
    )
}
pub fn sk(width: f64) -> String {
    stroke(width, INK)
}
pub fn dot(p: Pt, r: f64, fill: &str) -> String {
    format!(
        r#"<circle cx="{}" cy="{}" r="{}" fill="{fill}"/>"#,
        n(p.x),
        n(p.y),
        n(r)
    )
}
pub fn rect_u(x: f64, y: f64, w: f64, h: f64, attrs: &str) -> String {
    format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" {attrs}/>"#,
        u(x),
        u(y),
        u(w),
        u(h)
    )
}
pub fn poly_u(pts: &[Pt]) -> String {
    format!(
        "M{} Z",
        pts.iter()
            .map(|p| format!("{} {}", u(p.x), u(p.y)))
            .collect::<Vec<_>>()
            .join(" L")
    )
}
pub fn ellipse_u(c: Pt, rx: f64, ry: f64, attrs: &str) -> String {
    format!(
        r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" {attrs}/>"#,
        u(c.x),
        u(c.y),
        u(rx),
        u(ry)
    )
}
pub fn rect_svg(x: f64, y: f64, w: f64, h: f64, attrs: &str) -> String {
    format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" {attrs}/>"#,
        n(x),
        n(y),
        n(w),
        n(h)
    )
}
pub fn add(a: Pt, b: Pt) -> Pt {
    pt(a.x + b.x, a.y + b.y)
}
pub fn polar(len: f64, deg: f64) -> Pt {
    let r = deg * std::f64::consts::PI / 180.0;
    pt(r.cos() * len, r.sin() * len)
}
/// `"x y"` of a point.
pub fn xy(p: Pt) -> String {
    format!("{} {}", n(p.x), n(p.y))
}

// ---- gesture

pub fn gesture_figure(rng: &mut Rng, w: f64, h: f64) -> Target {
    let head = pt(0.0, 0.0);
    let foot = pt(rng.between(-0.25, 0.25), 1.0);
    let s = rng.pick(&[-1.0, 1.0]);
    let s_curve = rng.float() < 0.45;
    let c1 = pt(s * rng.between(0.15, 0.35), 0.3);
    let c2 = pt(
        foot.x + (if s_curve { -s } else { s }) * rng.between(0.1, 0.3),
        0.7,
    );
    let at = |t: f64| cubic(head, c1, c2, foot, t);
    let shoulder = at(0.2);
    let hip = at(0.5);
    let swing = rng.pick(&[-1.0, 1.0]);
    let knee = add(hip, polar(0.27, 90.0 - swing * rng.between(15.0, 55.0)));
    let foot2 = add(knee, polar(0.27, 90.0 + swing * rng.between(-25.0, 30.0)));
    let arm = |deg: f64, bend: f64| {
        let elbow = add(shoulder, polar(0.2, deg));
        (elbow, add(elbow, polar(0.19, deg + bend)))
    };
    let d1 = rng.pick(&[-1.0, 1.0]) * rng.between(100.0, 175.0);
    let b1 = rng.between(-50.0, 50.0);
    let (e1, h1) = arm(d1, b1);
    let d2 = rng.pick(&[-1.0, 1.0]) * rng.between(5.0, 75.0);
    let b2 = rng.between(-50.0, 50.0);
    let (e2, h2) = arm(d2, b2);
    let pts = [
        head,
        foot,
        shoulder,
        hip,
        knee,
        foot2,
        e1,
        h1,
        e2,
        h2,
        c1,
        c2,
        pt(-0.09, -0.1),
        pt(0.09, -0.1),
    ];
    let f = fitter(&pts, w, h, 0.8);
    let k = f.k;
    let p = |q: Pt| xy(f.map(q));
    let action = format!(
        r#"<path d="M{} C{} {} {}" {}/>"#,
        p(head),
        p(c1),
        p(c2),
        p(foot),
        sk(0.022 * k)
    );
    let s14 = sk(0.014 * k);
    let limbs = format!(
        r#"<path d="M{} L{} L{}" {s14}/><path d="M{} L{} L{}" {s14}/><path d="M{} L{}" {s14}/><path d="M{} L{}" {s14}/>"#,
        p(hip),
        p(knee),
        p(foot2),
        p(e1),
        p(shoulder),
        p(e2),
        p(e1),
        p(h1),
        p(e2),
        p(h2)
    );
    let head_shape = ellipse(
        f.map(pt(0.0, -0.04)),
        0.065 * k,
        0.08 * k,
        0.0,
        &sk(0.012 * k),
    );
    let highlight = format!(
        r#"<path d="M{} C{} {} {}" {}/>"#,
        p(head),
        p(c1),
        p(c2),
        p(foot),
        stroke(0.055 * k, "#f7b8a8")
    );
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!("{highlight}{action}{limbs}{head_shape}"),
            true,
        ),
        answer: svg_doc(w, h, &format!("{action}{limbs}{head_shape}"), true),
        ..Target::default()
    }
}

// ---- negative space

type Paint = Box<dyn Fn(&str) -> String>;

fn negative_subject(rng: &mut Rng) -> (Paint, [Pt; 2]) {
    let kind = rng.pick(&["chair", "table", "mug"]);
    if kind == "chair" {
        let d = rng.between(0.38, 0.52);
        let seat = rng.between(0.45, 0.56);
        let top = rng.between(0.0, 0.08);
        let pw = rng.between(0.04, 0.06);
        let tilt = rng.between(0.03, 0.1);
        let rail = rng.between(0.74, 0.86);
        let back = move |y: f64| -tilt * (1.0 - (y - top) / (seat - top));
        let paint: Paint = Box::new(move |f: &str| {
            format!(
                r#"<path d="M{} {} L{} {} L{} {} L{} 1 L0 1 L0 {} Z" fill="{f}"/>"#,
                u(back(top)),
                u(top),
                u(back(top) + pw),
                u(top),
                u(pw),
                u(seat),
                u(pw),
                u(seat)
            ) + &rect_u(0.0, seat, d, 0.05, &format!(r#"fill="{f}""#))
                + &rect_u(d - pw, seat, pw, 1.0 - seat, &format!(r#"fill="{f}""#))
                + &rect_u(0.0, rail, d, 0.03, &format!(r#"fill="{f}""#))
        });
        return (paint, [pt(-tilt, top), pt(d, 1.0)]);
    }
    if kind == "table" {
        let tw = rng.between(0.8, 1.2);
        let ty = rng.between(0.3, 0.5);
        let splay = rng.between(0.0, 0.08);
        let lw = rng.between(0.05, 0.08);
        let rail = rng.between(0.68, 0.82);
        let inset = rng.between(0.06, 0.14);
        let leg = move |x: f64, dir: f64| {
            format!(
                r#"<path d="{}""#,
                poly_u(&[
                    pt(x, ty),
                    pt(x + dir * lw, ty),
                    pt(x + dir * lw - dir * splay, 1.0),
                    pt(x - dir * splay, 1.0),
                ])
            )
        };
        let paint: Paint = Box::new(move |f: &str| {
            rect_u(0.0, ty, tw, 0.06, &format!(r#"rx="0.01" fill="{f}""#))
                + &format!(
                    r#"{} fill="{f}"/>{} fill="{f}"/>"#,
                    leg(inset, 1.0),
                    leg(tw - inset, -1.0)
                )
                + &rect_u(
                    inset,
                    rail,
                    tw - 2.0 * inset,
                    0.03,
                    &format!(r#"fill="{f}""#),
                )
        });
        return (paint, [pt(-splay, ty), pt(tw + splay, 1.0)]);
    }
    let bw = rng.between(0.45, 0.65);
    let top = rng.between(0.2, 0.4);
    let hr = rng.between(0.13, 0.2);
    let paint: Paint = Box::new(move |f: &str| {
        ellipse_u(
            pt(bw, (top + 1.0) / 2.0 + 0.02),
            hr,
            (1.0 - top) * 0.3,
            &format!(r#"fill="none" stroke="{f}" stroke-width="0.07""#),
        ) + &rect_u(0.0, top, bw, 1.0 - top, &format!(r#"rx="0.06" fill="{f}""#))
    });
    (paint, [pt(0.0, top), pt(bw + hr + 0.04, 1.0)])
}

pub fn negative_space(rng: &mut Rng, w: f64, h: f64) -> Target {
    let (paint, pts) = negative_subject(rng);
    let m = rng.between(0.08, 0.16);
    let b = bbox(&pts);
    let frame = Box4 {
        x0: b.x0 - m,
        y0: b.y0 - m,
        x1: b.x1 + m,
        y1: 1.0 + m * 0.4,
    };
    let f = fitter(
        &[pt(frame.x0, frame.y0), pt(frame.x1, frame.y1)],
        w,
        h,
        0.86,
    );
    let k = f.k;
    let flip = rng.float() < 0.5;
    let o = f.map(pt(frame.x0, frame.y0));
    let fw = (frame.x1 - frame.x0) * k;
    let fh = (frame.y1 - frame.y0) * k;
    let tf = if flip {
        format!(
            "translate({} {}) scale({} {}) translate({} {})",
            n(o.x + fw),
            n(o.y),
            n(-k),
            n(k),
            n(-frame.x0),
            n(-frame.y0)
        )
    } else {
        format!(
            "translate({} {}) scale({}) translate({} {})",
            n(o.x),
            n(o.y),
            n(k),
            n(-frame.x0),
            n(-frame.y0)
        )
    };
    let subject = |c: &str| format!(r#"<g transform="{tf}">{}</g>"#, paint(c));
    let frame_rect = |attrs: &str| rect_svg(o.x, o.y, fw, fh, attrs);
    let id = uid(rng, "neg");
    let gaps = format!(
        r#"<defs><mask id="{id}">{}{}</mask></defs>{}"#,
        frame_rect(r##"fill="#fff""##),
        subject("#000"),
        frame_rect(&format!(r#"fill="{INK}" mask="url(#{id})""#))
    );
    Target {
        prompt: svg_doc(
            w,
            h,
            &(frame_rect(r##"fill="#e4dcfb""##)
                + &subject("#b9b4a9")
                + &frame_rect(&format!(r#"fill="none" stroke="{INK}" stroke-width="3""#))),
            true,
        ),
        answer: svg_doc(w, h, &gaps, true),
        guide: Some(svg_doc(w, h, &frame_rect(&dashed()), false)),
        ..Target::default()
    }
}

// ---- faces

pub fn face_proportions(rng: &mut Rng, w: f64, h: f64) -> Target {
    let ww = rng.between(0.64, 0.76);
    let jw = ww * rng.between(0.62, 0.78);
    let hair = rng.between(0.12, 0.18);
    let third = (1.0 - hair) / 3.0;
    let brow = hair + third;
    let nose = hair + 2.0 * third;
    let eye = rng.between(0.48, 0.52);
    let mouth = nose + (1.0 - nose) * rng.between(0.32, 0.42);
    let ew = ww / 5.0;
    let tilt = rng.between(-6.0, 6.0);
    let half = ww / 2.0;
    let outline = [
        pt(0.0, 0.0),
        pt(half * 0.72, 0.07),
        pt(half, 0.36),
        pt(half * 0.95, 0.6),
        pt(jw / 2.0, 0.82),
        pt(jw * 0.18, 0.98),
        pt(0.0, 1.0),
        pt(-jw * 0.18, 0.98),
        pt(-jw / 2.0, 0.82),
        pt(-half * 0.95, 0.6),
        pt(-half, 0.36),
        pt(-half * 0.72, 0.07),
    ];
    let f = fitter(&[pt(-half - 0.3, -0.05), pt(half + 0.3, 1.05)], w, h, 0.9);
    let k = f.k;
    let c = f.map(pt(0.0, 0.5));
    let mm = |p: Pt| rotate(f.map(p), tilt, c);
    let p = |q: Pt| xy(mm(q));
    let sw = |v: f64| sk(v * k);
    let eye_h = ew * rng.between(0.32, 0.42);
    let eye_shape = |cx: f64| {
        format!(
            r#"<path d="M{} Q{} {} Q{} {} Z" {}/>"#,
            p(pt(cx - ew / 2.0, eye)),
            p(pt(cx, eye - eye_h)),
            p(pt(cx + ew / 2.0, eye)),
            p(pt(cx, eye + eye_h * 0.8)),
            p(pt(cx - ew / 2.0, eye)),
            sw(0.008)
        ) + &format!(
            r#"<circle cx="{}" cy="{}" r="{}" fill="{INK}"/>"#,
            n(mm(pt(cx, eye)).x),
            n(mm(pt(cx, eye)).y),
            n(eye_h * 0.42 * k)
        )
    };
    let brow_shape = |cx: f64| {
        format!(
            r#"<path d="M{} Q{} {}" {}/>"#,
            p(pt(cx - ew * 0.6, brow + 0.01)),
            p(pt(cx, brow - 0.035)),
            p(pt(cx + ew * 0.6, brow)),
            sw(0.009)
        )
    };
    let ear = |s: f64| {
        format!(
            r#"<path d="M{} C{} {} {}" {}/>"#,
            p(pt(s * half * 0.98, brow)),
            p(pt(s * (half + 0.09), brow - 0.02)),
            p(pt(s * (half + 0.08), nose)),
            p(pt(s * half * 0.95, nose)),
            sw(0.008)
        )
    };
    let nw = ew * rng.between(0.45, 0.55);
    let nose_shape = format!(
        r#"<path d="M{} Q{} {} Q{} {}" {}/>"#,
        p(pt(-nw, nose - 0.025)),
        p(pt(-nw * 0.6, nose + 0.01)),
        p(pt(0.0, nose + 0.005)),
        p(pt(nw * 0.6, nose + 0.01)),
        p(pt(nw, nose - 0.025)),
        sw(0.008)
    );
    let mw = ew * rng.between(0.65, 0.85);
    let smile = rng.between(-0.01, 0.025);
    let mouth_shape = format!(
        r#"<path d="M{} Q{} {}" {}/>"#,
        p(pt(-mw, mouth)),
        p(pt(0.0, mouth + smile)),
        p(pt(mw, mouth)),
        sw(0.009)
    );
    let neck = |s: f64| {
        format!(
            r#"<path d="M{} L{}" {}/>"#,
            p(pt(s * jw * 0.36, 0.86)),
            p(pt(s * jw * 0.4, 1.04)),
            sw(0.008)
        )
    };
    let outline_m: Vec<Pt> = outline.iter().map(|&q| mm(q)).collect();
    let face = format!(r#"<path d="{}" {}/>"#, smooth_path(&outline_m), sw(0.01))
        + &eye_shape(-ew)
        + &eye_shape(ew)
        + &brow_shape(-ew)
        + &brow_shape(ew)
        + &ear(-1.0)
        + &ear(1.0)
        + &nose_shape
        + &mouth_shape
        + &neck(-1.0)
        + &neck(1.0);
    let gattr = format!(r#"stroke="{GUIDE}" stroke-width="2" stroke-dasharray="7 6""#);
    let guide_line = |y: f64| line(mm(pt(-half - 0.06, y)), mm(pt(half + 0.06, y)), &gattr);
    let names = [
        (hair, "hairline"),
        (brow, "brow"),
        (eye, "eyes ½"),
        (nose, "nose"),
        (mouth, "mouth"),
    ];
    let guides = line(mm(pt(0.0, -0.04)), mm(pt(0.0, 1.04)), &gattr)
        + &names
            .iter()
            .map(|&(y, t)| {
                guide_line(y)
                    + &label(
                        add(mm(pt(half + 0.08, y)), pt(0.0, 5.0)),
                        t,
                        "start",
                        16.0,
                        GUIDE,
                    )
            })
            .collect::<String>();
    let tick = format!(r#"stroke="{GUIDE}" stroke-width="3""#);
    let ticks = line(mm(pt(-0.08, 0.0)), mm(pt(0.08, 0.0)), &tick)
        + &line(mm(pt(-0.08, 1.0)), mm(pt(0.08, 1.0)), &tick);
    Target {
        prompt: svg_doc(w, h, &(guides + &face), true),
        answer: svg_doc(w, h, &face, true),
        guide: Some(svg_doc(w, h, &ticks, false)),
        ..Target::default()
    }
}

pub fn anime_eyes(rng: &mut Rng, w: f64, h: f64) -> Target {
    let r_ = 0.4;
    let cheek_w = r_ * rng.between(0.7, 0.85);
    let eye_y = rng.between(0.54, 0.64);
    let ew = rng.between(0.17, 0.23);
    let eh = ew * rng.between(1.0, 1.35);
    let gap = ew * rng.between(0.8, 1.15);
    let slant = rng.between(-8.0, 4.0);
    let tilt = rng.between(-7.0, 7.0);
    let f = fitter(&[pt(-0.62, -0.04), pt(0.62, 1.06)], w, h, 0.9);
    let k = f.k;
    let c = f.map(pt(0.0, 0.5));
    let mm = |p: Pt| rotate(f.map(p), tilt, c);
    let p = |q: Pt| xy(mm(q));
    let head = format!(
        r#"<path d="M{} A{} {} 0 1 1 {} Q{} {} L{} Q{} {} L{} Q{} {}" {}/>"#,
        p(pt(-r_ * 0.97, 0.52)),
        n(r_ * k),
        n(r_ * k),
        p(pt(r_ * 0.97, 0.52)),
        p(pt(r_ * 0.95, 0.7)),
        p(pt(cheek_w, 0.76)),
        p(pt(0.03, 0.98)),
        p(pt(0.0, 1.0)),
        p(pt(-0.03, 0.98)),
        p(pt(-cheek_w, 0.76)),
        p(pt(-r_ * 0.95, 0.7)),
        p(pt(-r_ * 0.97, 0.52)),
        sk(0.01 * k)
    );
    let ears: String = [-1.0, 1.0]
        .iter()
        .map(|&s| {
            format!(
                r#"<path d="M{} q{} {} {} {}" {}/>"#,
                p(pt(s * r_ * 0.97, eye_y - 0.02)),
                n(s * 0.06 * k),
                n(0.02 * k),
                n(s * 0.02 * k),
                n(0.13 * k),
                sk(0.008 * k)
            )
        })
        .collect();
    let extras = line(mm(pt(0.012, 0.79)), mm(pt(-0.006, 0.8)), &sk(0.008 * k))
        + &format!(
            r#"<path d="M{} Q{} {}" {}/>"#,
            p(pt(-0.035, 0.88)),
            p(pt(0.0, 0.895)),
            p(pt(0.035, 0.88)),
            sk(0.008 * k)
        );
    let g = |attrs: &str| {
        line(mm(pt(0.0, -0.02)), mm(pt(0.0, 1.02)), attrs)
            + &line(mm(pt(-0.5, eye_y)), mm(pt(0.5, eye_y)), attrs)
    };
    let guide_lines = g(&format!(
        r#"stroke="{GUIDE}" stroke-width="2" stroke-dasharray="7 6""#
    ));
    let one_eye = |s: f64| {
        let cx = s * (gap / 2.0 + ew / 2.0);
        let e = |dx: f64, dy: f64| {
            let r = rotate(pt(dx * s, dy), s * slant, pt(0.0, 0.0));
            p(pt(cx + r.x, eye_y + r.y))
        };
        let lash = format!(
            r#"<path d="M{} Q{} {} L{} Q{} {} Z" fill="{INK}" stroke="{INK}" stroke-width="{}" stroke-linejoin="round"/>"#,
            e(-ew * 0.55, -eh * 0.18),
            e(-ew * 0.1, -eh * 0.68),
            e(ew * 0.55, -eh * 0.38),
            e(ew * 0.52, -eh * 0.28),
            e(-ew * 0.1, -eh * 0.55),
            e(-ew * 0.5, -eh * 0.1),
            n(0.006 * k)
        );
        let ic = mm(pt(cx + s * ew * 0.03, eye_y + eh * 0.02));
        let iris = ellipse(
            ic,
            ew * 0.3 * k,
            eh * 0.4 * k,
            tilt,
            &format!(r#"fill="{INK}""#),
        );
        let shine = format!(
            r##"<circle cx="{}" cy="{}" r="{}" fill="#fff"/>"##,
            n(ic.x - ew * 0.1 * k),
            n(ic.y - eh * 0.16 * k),
            n(ew * 0.09 * k)
        );
        let lower = format!(
            r#"<path d="M{} L{}" {}/>"#,
            e(-ew * 0.25, eh * 0.42),
            e(ew * 0.2, eh * 0.44),
            sk(0.008 * k)
        );
        lash + &iris + &shine + &lower
    };
    let eyes = one_eye(-1.0) + &one_eye(1.0);
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!("{guide_lines}{head}{ears}{extras}{eyes}"),
            true,
        ),
        answer: svg_doc(w, h, &eyes, true),
        guide: Some(svg_doc(
            w,
            h,
            &(format!(
                r#"<g stroke-opacity="0.9">{}{}</g>"#,
                head.replace(INK, GUIDE),
                ears.replace(INK, GUIDE)
            ) + &guide_lines),
            false,
        )),
        ..Target::default()
    }
}

// ---- hands

pub fn hand_mitten(rng: &mut Rng, w: f64, h: f64) -> Target {
    let pw = 0.4;
    let ph = rng.between(0.38, 0.46);
    let fh = ph * rng.between(0.85, 1.05);
    let bend = rng.between(-18.0, 12.0);
    let fan = rng.between(0.0, 0.08);
    let thumb_deg = rng.between(195.0, 240.0);
    let kn = 1.0 - ph;
    let palm = [
        pt(-pw * 0.42, 1.0),
        pt(-pw / 2.0, kn),
        pt(pw / 2.0, kn),
        pt(pw * 0.42, 1.0),
    ];
    let km = pt(0.0, kn);
    let ff = |q: Pt| rotate(add(km, q), bend, km);
    let lt = ff(pt(-pw / 2.0 - fan, -fh * 0.8));
    let rt = ff(pt(pw / 2.0 + fan, -fh * 0.72));
    let peak = ff(pt(-pw * 0.08, -fh * 1.04));
    let mitten = [ff(pt(-pw / 2.0, 0.0)), lt, peak, rt, ff(pt(pw / 2.0, 0.0))];
    let tips = [-fh * 0.86, -fh * 0.98, -fh * 0.92, -fh * 0.76];
    let splits: Vec<(Pt, Pt)> = [-pw / 4.0, 0.0, pw / 4.0]
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            (
                ff(pt(x, -0.01)),
                ff(pt(x * (1.0 + fan * 3.0), tips[i].max(tips[i + 1]) * 0.88)),
            )
        })
        .collect();
    let t_root = pt(-pw * 0.45, kn + ph * 0.62);
    let t_joint = add(t_root, polar(ph * 0.55, thumb_deg));
    let t_tip = add(
        t_joint,
        polar(ph * 0.4, thumb_deg + rng.between(10.0, 35.0)),
    );
    let p_low = pt(-pw * 0.44, kn + ph * 0.92);
    let p_high = pt(-pw * 0.5, kn + ph * 0.22);
    let side = |c: Pt, from: Pt, to: Pt, half: f64, near: Pt| {
        let mut len = (to.x - from.x).hypot(to.y - from.y);
        if len == 0.0 {
            len = 1.0;
        }
        let nv = pt(-(to.y - from.y) / len * half, (to.x - from.x) / len * half);
        let a = add(c, nv);
        let b = add(c, pt(-nv.x, -nv.y));
        let d = |q: Pt| (q.x - near.x).hypot(q.y - near.y);
        if d(a) < d(b) { (a, b) } else { (b, a) }
    };
    let (j_low, j_high) = side(t_joint, t_root, t_joint, 0.05, p_low);
    let (t_low, t_high) = side(t_tip, t_joint, t_tip, 0.038, j_low);
    let t_end = add(t_tip, polar(0.07, thumb_deg + 20.0));
    let wrist = [
        (pt(-pw * 0.38, 1.0), pt(-pw * 0.36, 1.14)),
        (pt(pw * 0.38, 1.0), pt(pw * 0.36, 1.14)),
    ];
    let mut all: Vec<Pt> = palm.to_vec();
    all.extend(mitten);
    all.extend([j_low, j_high, t_low, t_high, t_end]);
    for (a, b) in wrist {
        all.extend([a, b]);
    }
    let flip = if rng.float() < 0.5 { -1.0 } else { 1.0 };
    let turn = rng.between(-30.0, 30.0);
    let model: Vec<Pt> = all
        .iter()
        .map(|q| rotate(pt(q.x * flip, q.y), turn, pt(0.0, 0.0)))
        .collect();
    let f = fitter(&model, w, h, 0.84);
    let k = f.k;
    let mm = |q: Pt| f.map(rotate(pt(q.x * flip, q.y), turn, pt(0.0, 0.0)));
    let p = |q: Pt| xy(mm(q));
    let [a, l, pk, r, b] = mitten;
    let s11 = sk(0.011 * k);
    let mitten_path = format!(
        r#"<path d="M{} L{} C{} {} {} C{} {} {} L{}" {s11}/>"#,
        p(a),
        p(l),
        p(add(l, pt(0.0, -fh * 0.25))),
        p(add(pk, pt(-pw * 0.3, 0.0))),
        p(pk),
        p(add(pk, pt(pw * 0.3, 0.0))),
        p(add(r, pt(0.0, -fh * 0.2))),
        p(r),
        p(b)
    );
    let palm_m: Vec<Pt> = palm.iter().map(|&q| mm(q)).collect();
    let palm_path = format!(r#"<path d="{}" {s11}/>"#, poly_path(&palm_m));
    let tubes: String = splits
        .iter()
        .map(|&(s, e)| line(mm(s), mm(e), &sk(0.006 * k)))
        .collect();
    let thumb = format!(
        r#"<path d="M{} Q{} {} L{} Q{} {} L{} Q{} {}" {s11}/>"#,
        p(p_low),
        p(lerp(p_low, j_low, 0.5)),
        p(j_low),
        p(t_low),
        p(t_end),
        p(t_high),
        p(j_high),
        p(add(lerp(j_high, p_high, 0.5), pt(0.02, 0.0))),
        p(p_high)
    ) + &line(mm(j_low), mm(j_high), &sk(0.006 * k));
    let wr: String = wrist
        .iter()
        .map(|&(s, e)| line(mm(s), mm(e), &sk(0.009 * k)))
        .collect();
    let pic = svg_doc(
        w,
        h,
        &format!("{palm_path}{mitten_path}{tubes}{thumb}{wr}"),
        true,
    );
    Target {
        prompt: pic.clone(),
        answer: pic,
        ..Target::default()
    }
}

// ---- animals

struct Animal {
    body: f64,
    chest: f64,
    hip: f64,
    leg: f64,
    neck: f64,
    neck_deg: f64,
    head: f64,
    muzzle: f64,
    tri_ears: bool,
    tail: f64,
}

const ANIMALS: [Animal; 4] = [
    Animal {
        body: 0.9,
        chest: 0.24,
        hip: 0.2,
        leg: 0.5,
        neck: 0.25,
        neck_deg: -55.0,
        head: 0.15,
        muzzle: 0.14,
        tri_ears: true,
        tail: 0.3,
    },
    Animal {
        body: 0.85,
        chest: 0.2,
        hip: 0.2,
        leg: 0.42,
        neck: 0.15,
        neck_deg: -50.0,
        head: 0.14,
        muzzle: 0.05,
        tri_ears: true,
        tail: 0.5,
    },
    Animal {
        body: 1.05,
        chest: 0.28,
        hip: 0.27,
        leg: 0.75,
        neck: 0.42,
        neck_deg: -60.0,
        head: 0.12,
        muzzle: 0.26,
        tri_ears: true,
        tail: 0.4,
    },
    Animal {
        body: 1.0,
        chest: 0.32,
        hip: 0.3,
        leg: 0.4,
        neck: 0.12,
        neck_deg: -20.0,
        head: 0.17,
        muzzle: 0.1,
        tri_ears: false,
        tail: 0.06,
    },
];

pub fn animal_beans(rng: &mut Rng, w: f64, h: f64) -> Target {
    let base = &ANIMALS[rng.pick(&[0usize, 1, 2, 3])];
    let mut j = || rng.between(0.88, 1.12);
    let l_ = base.body * j();
    let rc = base.chest * j();
    let rh = base.hip * j();
    let leg = base.leg * j();
    let chest = pt(l_ / 2.0, 0.0);
    let hip = pt(-l_ / 2.0, -0.02);
    let neck_len = rc * 0.6 + base.neck * j();
    let neck_end = add(
        chest,
        polar(neck_len, base.neck_deg + rng.between(-15.0, 15.0)),
    );
    let hr = base.head * rng.between(0.88, 1.12);
    let head_c = add(neck_end, pt(hr * 0.4, -hr * 0.2));
    let muzzle_deg = rng.between(10.0, 45.0);
    let muzzle_c = add(head_c, polar(hr * 0.8 + base.muzzle * 0.5, muzzle_deg));
    let phase = rng.between(-1.0, 1.0);
    let floor = rc + leg;
    let front_leg = |sw: f64| {
        let s = add(chest, pt(0.0, rc * 0.4));
        let e = add(s, pt(-0.02 + sw * 0.08, leg * 0.4));
        let wr = add(e, pt(sw * 0.07, leg * 0.42));
        vec![s, e, wr, pt(wr.x + 0.05, floor)]
    };
    let hind_leg = |sw: f64| {
        let s = add(hip, pt(0.02, rh * 0.3));
        let kn = add(s, pt(0.1 + sw * 0.06, leg * 0.38));
        let hock = add(kn, pt(-0.12 + sw * 0.06, leg * 0.34));
        vec![s, kn, hock, pt(hock.x + 0.04, floor)]
    };
    let shift = |lg: Vec<Pt>, dx: f64| {
        lg.into_iter()
            .map(|q| pt(q.x + dx, q.y))
            .collect::<Vec<_>>()
    };
    let legs = [
        shift(front_leg(-phase * 0.7), -0.05),
        front_leg(phase),
        shift(hind_leg(phase * 0.6), -0.05),
        hind_leg(-phase),
    ];
    let tail_base = add(hip, pt(-rh * 0.9, -rh * 0.5));
    let tail_deg = rng.between(150.0, 230.0);
    let tail_end = add(
        tail_base,
        polar(base.tail * rng.between(0.88, 1.12), tail_deg),
    );
    let bean = [
        add(hip, pt(-rh, 0.0)),
        add(hip, pt(-rh * 0.4, -rh * 0.95)),
        pt(0.0, -rc.min(rh) * 0.8),
        add(chest, pt(rc * 0.2, -rc * 0.98)),
        add(chest, pt(rc, 0.0)),
        add(chest, pt(rc * 0.1, rc * 0.98)),
        pt(0.0, rc.min(rh) * 0.65),
        add(hip, pt(-rh * 0.1, rh * 0.9)),
    ];
    let ear_pts = |s: f64| {
        if base.tri_ears {
            vec![
                add(head_c, polar(hr * 0.9, -120.0 + s * 25.0)),
                add(head_c, polar(hr * 1.7, -100.0 + s * 15.0)),
                add(head_c, polar(hr * 0.95, -80.0 + s * 25.0)),
            ]
        } else {
            Vec::new()
        }
    };
    let flip = if rng.float() < 0.5 { -1.0 } else { 1.0 };
    let mut all: Vec<Pt> = bean.to_vec();
    for lg in &legs {
        all.extend(lg.iter().copied());
    }
    all.extend([
        neck_end,
        tail_end,
        add(head_c, pt(0.0, -hr * 1.8)),
        add(muzzle_c, pt(base.muzzle, 0.0)),
    ]);
    let flipped: Vec<Pt> = all.iter().map(|q| pt(q.x * flip, q.y)).collect();
    let f = fitter(&flipped, w, h, 0.84);
    let k = f.k;
    let mm = |q: Pt| f.map(pt(q.x * flip, q.y));
    let p = |q: Pt| xy(mm(q));
    let thin = sk(0.008 * k);
    let thick = sk(0.012 * k);
    let circle = |c: Pt, r: f64, attrs: &str| {
        format!(
            r#"<circle cx="{}" cy="{}" r="{}" {attrs}/>"#,
            n(mm(c).x),
            n(mm(c).y),
            n(r * k)
        )
    };
    let bean_m: Vec<Pt> = bean.iter().map(|&q| mm(q)).collect();
    let mut s = format!(r#"<path d="{}" {thick}/>"#, smooth_path(&bean_m));
    s += &(circle(chest, rc, &thin) + &circle(hip, rh, &thin) + &circle(head_c, hr, &thick));
    s += &ellipse(
        mm(muzzle_c),
        (base.muzzle * 0.5 + hr * 0.25) * k,
        hr * 0.42 * k,
        flip * muzzle_deg,
        &thick,
    );
    let neck_side = |d: f64| {
        line(
            mm(add(chest, polar(rc * 0.8, base.neck_deg + d))),
            mm(add(
                head_c,
                polar(hr * 0.8, base.neck_deg + 180.0 - d * 0.6),
            )),
            &thick,
        )
    };
    s += &(neck_side(-55.0) + &neck_side(55.0));
    for (i, lg) in legs.iter().enumerate() {
        let far = i % 2 == 0;
        let lm: Vec<Pt> = lg.iter().map(|&q| mm(q)).collect();
        s += &format!(
            r#"<path d="{}" {}/>"#,
            open_path(&lm),
            stroke(
                if far { 0.04 } else { 0.056 } * k,
                if far { "#5b5852" } else { INK }
            )
        );
        s += &format!(
            r#"<path d="{}" {}/>"#,
            open_path(&lm),
            stroke(if far { 0.028 } else { 0.04 } * k, "#fff")
        );
        s += &(circle(lg[1], 0.032, &thin) + &circle(lg[2], 0.026, &thin));
        s += &ellipse(
            mm(add(lg[3], pt(0.03, -0.015))),
            0.05 * k,
            0.022 * k,
            0.0,
            &thin,
        );
    }
    for sd in [-1.0, 1.0] {
        let e = ear_pts(sd);
        if !e.is_empty() {
            let em: Vec<Pt> = e.iter().map(|&q| mm(q)).collect();
            s += &format!(r#"<path d="{}" {thick}/>"#, poly_path(&em));
        } else {
            s += &circle(
                add(head_c, polar(hr * 0.95, -90.0 + sd * 40.0)),
                hr * 0.32,
                &thick,
            );
        }
    }
    s += &format!(
        r#"<path d="M{} Q{} {}" {thick}/>"#,
        p(tail_base),
        p(add(lerp(tail_base, tail_end, 0.5), pt(0.0, -0.08))),
        p(tail_end)
    );
    let pic = svg_doc(w, h, &s, true);
    Target {
        prompt: pic.clone(),
        answer: pic,
        ..Target::default()
    }
}
