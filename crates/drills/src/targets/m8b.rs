//! The M8 drills' targets, part two (`apps/web/src/lib/drill/targets.ts`): perspective,
//! light and shadow.

use std::f64::consts::PI;

use super::m8a::{add, dot, polar, stroke};
use crate::Target;
use crate::js::{Rng, n};
use crate::svg::*;

type Seg = (Pt, Pt);

fn segs(list: &[Seg], attrs: &str) -> String {
    list.iter().map(|&(a, b)| line(a, b, attrs)).collect()
}

fn horizon_marks(w: f64, y: f64, vps: &[Pt]) -> String {
    line(
        pt(0.0, y),
        pt(w, y),
        &format!(r#"stroke="{GUIDE}" stroke-width="2""#),
    ) + &label(pt(12.0, y - 10.0), "horizon", "start", 20.0, GUIDE)
        + &vps
            .iter()
            .map(|&v| dot(v, 9.0, DOT) + &label(pt(v.x, v.y + 32.0), "VP", "middle", 20.0, DOT))
            .collect::<String>()
}

fn inside(pts: &[Pt], w: f64, h: f64, m: f64) -> bool {
    pts.iter()
        .all(|p| p.x > m && p.x < w - m && p.y > m && p.y < h - m)
}

const RAY: &str = r##"stroke="#d9d5cc" stroke-width="2" stroke-dasharray="4 8""##;
const HIDDEN: &str = r##"stroke="#a9a49a" stroke-width="2" stroke-dasharray="6 6""##;

pub fn cube_perspective(rng: &mut Rng, w: f64, h: f64) -> Target {
    let mut vp = pt(0.0, 0.0);
    let mut f = Box4 {
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: 0.0,
    };
    let mut back = f;
    for _ in 0..40 {
        vp = pt(rng.between(0.2, 0.8) * w, rng.between(0.25, 0.7) * h);
        let s = rng.between(0.2, 0.3) * h;
        let dx = rng.pick(&[-1.0, 1.0]) * rng.between(0.05, 0.32) * w;
        let above = rng.float() < 0.5;
        let gap_y = rng.between(0.05, 0.2) * h;
        let x0 = vp.x + dx - s / 2.0;
        let y0 = if above {
            vp.y - gap_y - s
        } else {
            vp.y + gap_y
        };
        f = Box4 {
            x0,
            y0,
            x1: x0 + s,
            y1: y0 + s,
        };
        let kd = rng.between(0.6, 0.74);
        let to = |x: f64, y: f64| pt(vp.x + (x - vp.x) * kd, vp.y + (y - vp.y) * kd);
        let b0 = to(f.x0, f.y0);
        let b1 = to(f.x1, f.y1);
        back = Box4 {
            x0: b0.x,
            y0: b0.y,
            x1: b1.x,
            y1: b1.y,
        };
        if inside(&[pt(f.x0, f.y0), pt(f.x1, f.y1)], w, h, 30.0) {
            break;
        }
    }
    let tl = (pt(f.x0, f.y0), pt(back.x0, back.y0));
    let tr = (pt(f.x1, f.y0), pt(back.x1, back.y0));
    let bl = (pt(f.x0, f.y1), pt(back.x0, back.y1));
    let br = (pt(f.x1, f.y1), pt(back.x1, back.y1));
    let top = vp.y < f.y0;
    let bottom = vp.y > f.y1;
    let left = vp.x < f.x0;
    let right = vp.x > f.x1;
    let mut visible: Vec<Seg> = vec![(tl.0, tr.0), (tr.0, br.0), (br.0, bl.0), (bl.0, tl.0)];
    let mut hidden: Vec<Seg> = Vec::new();
    let mut edge = |seg: Seg, show: bool| {
        if show {
            visible.push(seg)
        } else {
            hidden.push(seg)
        }
    };
    edge((tl.1, tr.1), top);
    edge((bl.1, br.1), bottom);
    edge((tl.1, bl.1), left);
    edge((tr.1, br.1), right);
    edge(tl, top || left);
    edge(tr, top || right);
    edge(bl, bottom || left);
    edge(br, bottom || right);
    let rays: String = [tl, tr, bl, br]
        .iter()
        .map(|&(c, _)| line(c, vp, RAY))
        .collect();
    let marks = horizon_marks(w, vp.y, &[vp]);
    let st = stroke_attrs();
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!(
                "{marks}{rays}{}{}",
                segs(&hidden, HIDDEN),
                segs(&visible, &st)
            ),
            true,
        ),
        answer: svg_doc(w, h, &segs(&visible, &st), true),
        guide: Some(svg_doc(w, h, &marks, false)),
        ..Target::default()
    }
}

/// Where the lines p→q and r→s cross (infinite lines).
fn intersect(p: Pt, q: Pt, r: Pt, s: Pt) -> Pt {
    let d = (q.x - p.x) * (s.y - r.y) - (q.y - p.y) * (s.x - r.x);
    let d = if d == 0.0 || d.is_nan() { 1e-9 } else { d };
    let t = ((r.x - p.x) * (s.y - r.y) - (r.y - p.y) * (s.x - r.x)) / d;
    lerp(p, q, t)
}

pub fn two_point_box(rng: &mut Rng, w: f64, h: f64) -> Target {
    let mut vl = pt(0.0, 0.0);
    let mut vr = pt(0.0, 0.0);
    let mut visible: Vec<Seg> = Vec::new();
    let mut hidden: Vec<Seg> = Vec::new();
    for _ in 0..40 {
        let hy = rng.between(0.3, 0.7) * h;
        vl = pt(rng.between(0.03, 0.14) * w, hy);
        vr = pt(rng.between(0.86, 0.97) * w, hy);
        let x0 = vl.x + (vr.x - vl.x) * rng.between(0.32, 0.68);
        let bh = rng.between(0.18, 0.36) * h;
        let wh = rng.pick(&["above", "below", "below", "across"]);
        let top = if wh == "above" {
            hy - rng.between(0.06, 0.16) * h - bh
        } else if wh == "below" {
            hy + rng.between(0.06, 0.16) * h
        } else {
            hy - bh * rng.between(0.25, 0.75)
        };
        let ft = pt(x0, top);
        let fb = pt(x0, top + bh);
        let side = |vp: Pt, frac: f64| {
            let x = x0 + (vp.x - x0) * frac;
            (
                intersect(ft, vp, pt(x, 0.0), pt(x, 1.0)),
                intersect(fb, vp, pt(x, 0.0), pt(x, 1.0)),
            )
        };
        let (lt, lb) = side(vl, rng.between(0.22, 0.45));
        let (rt, rb) = side(vr, rng.between(0.22, 0.45));
        let bt = intersect(lt, vr, rt, vl);
        let bb = intersect(lb, vr, rb, vl);
        let top_vis = hy < ft.y;
        let bot_vis = hy > fb.y;
        visible = vec![
            (ft, fb),
            (lt, lb),
            (rt, rb),
            (ft, lt),
            (ft, rt),
            (fb, lb),
            (fb, rb),
        ];
        hidden = vec![(bt, bb)];
        if top_vis {
            visible.extend([(lt, bt), (rt, bt)]);
        } else {
            hidden.extend([(lt, bt), (rt, bt)]);
        }
        if bot_vis {
            visible.extend([(lb, bb), (rb, bb)]);
        } else {
            hidden.extend([(lb, bb), (rb, bb)]);
        }
        if inside(&[ft, fb, lt, lb, rt, rb, bt, bb], w, h, 24.0) {
            break;
        }
    }
    let guide_rays: String = visible[3..7]
        .iter()
        .map(|&(a, b)| line(b, if a.x > b.x { vl } else { vr }, RAY))
        .collect();
    let marks = horizon_marks(w, vl.y, &[vl, vr]);
    let st = stroke_attrs();
    Target {
        prompt: svg_doc(
            w,
            h,
            &format!(
                "{marks}{guide_rays}{}{}",
                segs(&hidden, HIDDEN),
                segs(&visible, &st)
            ),
            true,
        ),
        answer: svg_doc(w, h, &segs(&visible, &st), true),
        guide: Some(svg_doc(w, h, &marks, false)),
        ..Target::default()
    }
}

pub fn ellipse_in_box(rng: &mut Rng, w: f64, h: f64) -> Target {
    let wall = rng.float() < 0.3;
    let z0 = rng.between(3.0, 5.0);
    let x0 = rng.between(-1.2, 1.2);
    let th = (if wall {
        rng.pick(&[-1.0, 1.0]) * rng.between(28.0, 58.0)
    } else {
        rng.between(0.0, 90.0)
    }) * (PI / 180.0);
    let cam_h = rng.between(1.4, 3.2);
    let proj = |u: f64, v: f64| {
        let (x, y, z) = if wall {
            (x0 + u * th.cos(), v, z0 + u * th.sin())
        } else {
            (
                x0 + u * th.cos() - v * th.sin(),
                cam_h,
                z0 + u * th.sin() + v * th.cos(),
            )
        };
        pt(x / z, y / z)
    };
    let quad = [
        proj(-1.0, -1.0),
        proj(1.0, -1.0),
        proj(1.0, 1.0),
        proj(-1.0, 1.0),
    ];
    let f = fitter(&quad, w, h, 0.78);
    let q: Vec<Pt> = quad.iter().map(|&p| f.map(p)).collect();
    let circle: Vec<Pt> = (0..48)
        .map(|i| {
            let t = (i as f64 / 48.0) * PI * 2.0;
            f.map(proj(t.cos(), t.sin()))
        })
        .collect();
    let dash = format!(r#"stroke="{GUIDE}" stroke-width="2" stroke-dasharray="6 6""#);
    let pale = format!(r#"stroke="{PALE}" stroke-width="2""#);
    let cross = line(f.map(proj(-1.0, 0.0)), f.map(proj(1.0, 0.0)), &dash)
        + &line(f.map(proj(0.0, -1.0)), f.map(proj(0.0, 1.0)), &dash)
        + &line(q[0], q[2], &pale)
        + &line(q[1], q[3], &pale);
    let bx = format!(
        r#"<path d="{}" {}/>"#,
        poly_path(&q),
        stroke(3.0, "#6b6760")
    );
    let shape = format!(r#"<path d="{}" {}/>"#, smooth_path(&circle), stroke_attrs());
    let guide_box = format!(r#"<path d="{}" {}/>"#, poly_path(&q), stroke(2.5, GUIDE));
    Target {
        prompt: svg_doc(w, h, &format!("{cross}{bx}{shape}"), true),
        answer: svg_doc(w, h, &shape, true),
        guide: Some(svg_doc(w, h, &(cross + &guide_box), false)),
        ..Target::default()
    }
}

pub fn shaded_sphere(rng: &mut Rng, w: f64, h: f64) -> Target {
    let r = rng.between(0.2, 0.27) * h;
    let ground_y = h * rng.between(0.7, 0.8);
    let c = pt(w / 2.0 + rng.between(-0.08, 0.08) * w, ground_y - r);
    let from_left = rng.float() < 0.5;
    let light_deg = if from_left {
        rng.between(200.0, 245.0)
    } else {
        rng.between(295.0, 340.0)
    };
    let kt = rng.between(0.3, 0.45);
    let kc = 0.8f64.min(kt + rng.between(0.2, 0.28));
    let kh = kt - rng.between(0.5, 0.65);
    let band = |a: f64, b: f64| {
        let arc = |x: f64, down: bool| {
            let rx = x.abs() * r;
            let rx = if rx == 0.0 || rx.is_nan() { 0.01 } else { rx };
            format!(
                "A{} {} 0 0 {}",
                n(rx),
                n(r),
                if (x >= 0.0) == down { 1 } else { 0 }
            )
        };
        format!(
            "M0 {} {} 0 {} {} 0 {} Z",
            n(-r),
            arc(a, true),
            n(r),
            arc(b, false),
            n(-r)
        )
    };
    let rot = light_deg - 180.0;
    let g = |body: &str| {
        format!(
            r#"<g transform="translate({} {}) rotate({})">{body}</g>"#,
            n(c.x),
            n(c.y),
            n(rot)
        )
    };
    let sphere = g(&format!(
        r##"<circle r="{}" fill="{}"/><path d="{}" fill="{}"/><path d="{}" fill="{}"/><path d="{}" fill="{}"/><circle cx="{}" cy="0" r="{}" fill="#fff"/>"##,
        n(r),
        grey(228.0),
        band(kh, 1.0),
        grey(178.0),
        band(kt, 1.0),
        grey(120.0),
        band(kt, kc),
        grey(62.0),
        n(-r * 0.52),
        n(r * 0.11)
    ));
    let away = -(light_deg * PI / 180.0).cos();
    let lift = (light_deg * PI / 180.0).sin().abs();
    let cast_len = r * (1.1 + (1.0 - lift) * 1.2);
    let cast = ellipse(
        pt(c.x + away * cast_len * 0.55, ground_y - r * 0.04),
        cast_len,
        r * 0.26,
        0.0,
        &format!(r#"fill="{}""#, grey(40.0)),
    );
    let ground = line(
        pt(w * 0.06, ground_y - r * 0.3),
        pt(w * 0.94, ground_y - r * 0.3),
        &format!(r#"stroke="{PALE}" stroke-width="2""#),
    );
    let sun_at = add(c, polar(r * 1.75, light_deg));
    let sun_mark = sun(
        pt((w - 40.0).min(40f64.max(sun_at.x)), 40f64.max(sun_at.y)),
        14.0,
    );
    Target {
        prompt: svg_doc(w, h, &format!("{ground}{cast}{sphere}{sun_mark}"), true),
        answer: svg_doc(w, h, &format!("{cast}{sphere}"), true),
        guide: Some(svg_doc(w, h, &sun_mark, false)),
        ..Target::default()
    }
}

#[derive(Clone, Copy)]
struct P3 {
    x: f64,
    y: f64,
    z: f64,
}

pub fn cast_shadow_block(rng: &mut Rng, w: f64, h: f64) -> Target {
    let bw = rng.between(0.8, 1.6);
    let bd = rng.between(0.8, 1.4);
    let bh = rng.between(0.7, 1.7);
    let phi = rng.between(20.0, 70.0) * (PI / 180.0);
    let to_viewer = phi.cos().atan2(phi.sin());
    let az = to_viewer + rng.pick(&[-1.0, 1.0]) * rng.between(45.0, 110.0) * (PI / 180.0);
    let el = rng.between(35.0, 55.0) * (PI / 180.0);
    let l = P3 {
        x: el.cos() * az.cos(),
        y: el.sin(),
        z: el.cos() * az.sin(),
    };
    let proj = |x: f64, y: f64, z: f64| {
        pt(
            x * phi.cos() - z * phi.sin(),
            -y + (x * phi.sin() + z * phi.cos()) * 0.45,
        )
    };
    let base = [
        P3 {
            x: -bw / 2.0,
            y: 0.0,
            z: -bd / 2.0,
        },
        P3 {
            x: bw / 2.0,
            y: 0.0,
            z: -bd / 2.0,
        },
        P3 {
            x: bw / 2.0,
            y: 0.0,
            z: bd / 2.0,
        },
        P3 {
            x: -bw / 2.0,
            y: 0.0,
            z: bd / 2.0,
        },
    ];
    let top_c = base.map(|p| P3 { y: bh, ..p });
    let mut shadow_pts: Vec<Pt> = base.iter().map(|p| proj(p.x, 0.0, p.z)).collect();
    shadow_pts.extend(
        top_c
            .iter()
            .map(|p| proj(p.x - (l.x * p.y) / l.y, 0.0, p.z - (l.z * p.y) / l.y)),
    );
    let mut all = shadow_pts.clone();
    all.extend(top_c.iter().map(|p| proj(p.x, p.y, p.z)));
    let f = fitter(&all, w, h, 0.8);
    let s = |p: P3| f.map(proj(p.x, p.y, p.z));
    let view = (phi.sin(), phi.cos());
    let shade = |nx: f64, ny: f64, nz: f64| {
        let d = nx * l.x + ny * l.y + nz * l.z;
        if d <= 0.05 {
            92.0
        } else if d < 0.45 {
            160.0
        } else if d < 0.75 {
            200.0
        } else {
            236.0
        }
    };
    let sides: [(f64, f64, [usize; 2]); 4] = [
        (1.0, 0.0, [1, 2]),
        (-1.0, 0.0, [3, 0]),
        (0.0, 1.0, [2, 3]),
        (0.0, -1.0, [0, 1]),
    ];
    let mut faces = String::new();
    for (nx, nz, [i, j]) in sides {
        if nx * view.0 + nz * view.1 <= 0.0 {
            continue;
        }
        let gr = grey(shade(nx, 0.0, nz));
        faces += &format!(
            r#"<path d="{}" fill="{gr}" stroke="{gr}" stroke-width="1" stroke-linejoin="round"/>"#,
            poly_path(&[s(base[i]), s(base[j]), s(top_c[j]), s(top_c[i])])
        );
    }
    let gt = grey(shade(0.0, 1.0, 0.0));
    let top_m: Vec<Pt> = top_c.iter().map(|&p| s(p)).collect();
    faces += &format!(
        r#"<path d="{}" fill="{gt}" stroke="{gt}" stroke-width="1" stroke-linejoin="round"/>"#,
        poly_path(&top_m)
    );
    let mapped: Vec<Pt> = shadow_pts.iter().map(|&p| f.map(p)).collect();
    let hull = convex_hull(&mapped);
    let shadow = format!(r#"<path d="{}" fill="{}"/>"#, poly_path(&hull), grey(48.0));
    let centre = f.map(proj(0.0, bh / 2.0, 0.0));
    let ldir = proj(l.x, l.y, l.z);
    let mut len = ldir.x.hypot(ldir.y);
    if len == 0.0 {
        len = 1.0;
    }
    let sun_at = pt(
        centre.x + (ldir.x / len) * h * 0.46,
        centre.y + (ldir.y / len) * h * 0.46,
    );
    let sun_mark = sun(
        pt(
            (w - 40.0).min(40f64.max(sun_at.x)),
            (h - 40.0).min(40f64.max(sun_at.y)),
        ),
        14.0,
    );
    Target {
        prompt: svg_doc(w, h, &format!("{shadow}{faces}{sun_mark}"), true),
        answer: svg_doc(w, h, &format!("{shadow}{faces}"), true),
        guide: Some(svg_doc(w, h, &sun_mark, false)),
        ..Target::default()
    }
}
