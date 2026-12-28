//! The warm-up's own drills (the native app's; not on the website): loose, quick marks to
//! get the hand going before a drawing. Squares from different angles, circles in one go,
//! C and S curves, quick hatching and scribbled values. Each shows what to draw, marks where
//! (dots and boxes, never the lines themselves), and is graded against the shape it shows.

use super::m8a::{add, dot, polar, rect_svg, stroke};
use crate::Target;
use crate::js::{Rng, n};
use crate::svg::*;

/// Where lines `p`→`q` and `r`→`s` cross (parallel: `p`).
fn meet(p: Pt, q: Pt, r: Pt, s: Pt) -> Pt {
    let d = (p.x - q.x) * (r.y - s.y) - (p.y - q.y) * (r.x - s.x);
    if d.abs() < 1e-9 {
        return p;
    }
    let a = p.x * q.y - p.y * q.x;
    let b = r.x * s.y - r.y * s.x;
    pt(
        (a * (r.x - s.x) - (p.x - q.x) * b) / d,
        (a * (r.y - s.y) - (p.y - q.y) * b) / d,
    )
}

/// The point on line `a`→`b` straight above or below `x`.
fn at_x(a: Pt, b: Pt, x: f64) -> Pt {
    let t = if (b.x - a.x).abs() < 1e-9 {
        0.0
    } else {
        (x - a.x) / (b.x - a.x)
    };
    lerp(a, b, t)
}

/// Edges as ink, and their ends as dots to aim for.
fn edges_target(w: f64, h: f64, edges: &[(Pt, Pt)]) -> Target {
    let ink: String = edges
        .iter()
        .map(|&(a, b)| line(a, b, &format!(r#"stroke="{INK}" stroke-width="4""#)))
        .collect();
    let mut ends: Vec<Pt> = Vec::new();
    for &(a, b) in edges {
        for p in [a, b] {
            if !ends.iter().any(|q| (q.x - p.x).hypot(q.y - p.y) < 2.0) {
                ends.push(p);
            }
        }
    }
    let dots: String = ends.iter().map(|&p| dot(p, 5.0, DOT)).collect();
    Target {
        prompt: svg_doc(w, h, &(ink.clone() + &dots), true),
        answer: svg_doc(w, h, &ink, true),
        guide: Some(svg_doc(w, h, &dots, false)),
        ..Target::default()
    }
}

/// A square from a different angle each round: turned on the page, lying flat in
/// perspective, or a box seen from above or below with two vanishing points. Its corners
/// are marked; join them with straight, confident edges.
pub fn squares_angles(rng: &mut Rng, w: f64, h: f64) -> Target {
    let c = pt(w * 0.5, h * 0.52);
    let s = w.min(h) * rng.between(0.34, 0.44);
    let mode = rng.pick(&[0u8, 1, 2, 2]);
    let edges: Vec<(Pt, Pt)> = match mode {
        0 => {
            // a square turned on the page
            let a = rng.between(8.0, 82.0);
            let q: Vec<Pt> = (0..4)
                .map(|i| add(c, polar(s * 0.7071, a + 45.0 + 90.0 * i as f64)))
                .collect();
            (0..4).map(|i| (q[i], q[(i + 1) % 4])).collect()
        }
        1 => {
            // a square lying flat, seen in perspective (one vanishing point)
            let vp = pt(w * rng.between(0.15, 0.85), h * rng.between(-0.1, 0.08));
            let near = c.y + s * 0.38;
            let x0 = c.x - s * 0.5 + rng.between(-0.1, 0.1) * w;
            let (bl, br) = (pt(x0, near), pt(x0 + s, near));
            let depth = rng.between(0.3, 0.5);
            let (tl, tr) = (lerp(bl, vp, depth), lerp(br, vp, depth));
            vec![(bl, br), (br, tr), (tr, tl), (tl, bl)]
        }
        _ => {
            // a box turned, two vanishing points, seen from above or below
            let above = rng.pick(&[true, false]);
            let hy = if above {
                h * rng.between(0.02, 0.14)
            } else {
                h * rng.between(0.86, 0.98)
            };
            let vl = pt(-w * rng.between(0.15, 0.6), hy);
            let vr = pt(w * (1.0 + rng.between(0.15, 0.6)), hy);
            let x = c.x + rng.between(-0.08, 0.08) * w;
            let (ft, fb) = (pt(x, c.y - s * 0.42), pt(x, c.y + s * 0.42));
            let lt = lerp(ft, vl, rng.between(0.18, 0.3));
            let rt = lerp(ft, vr, rng.between(0.18, 0.3));
            let lb = at_x(fb, vl, lt.x);
            let rb = at_x(fb, vr, rt.x);
            let mut e = vec![
                (ft, fb),
                (lt, lb),
                (rt, rb),
                (ft, lt),
                (ft, rt),
                (fb, lb),
                (fb, rb),
            ];
            // (the horizon above the box: its top shows; below it, its bottom)
            if hy < ft.y {
                let back = meet(lt, vr, rt, vl);
                e.extend([(lt, back), (rt, back)]);
            } else {
                let back = meet(lb, vr, rb, vl);
                e.extend([(lb, back), (rb, back)]);
            }
            e
        }
    };
    edges_target(w, h, &edges)
}

/// Two or three circles, each drawn in one go: its middle and four points on it marked.
pub fn circles(rng: &mut Rng, w: f64, h: f64) -> Target {
    let count = rng.pick(&[2usize, 3]);
    let cell = w / count as f64;
    let (mut ink, mut guide) = (String::new(), String::new());
    for i in 0..count {
        let r = (cell * 0.5).min(h * 0.4) * rng.between(0.45, 0.85);
        let c = pt(
            cell * (i as f64 + 0.5) + rng.between(-0.08, 0.08) * cell,
            h * rng.between(0.4, 0.6),
        );
        ink += &format!(
            r#"<circle cx="{}" cy="{}" r="{}" {}/>"#,
            n(c.x),
            n(c.y),
            n(r),
            stroke(4.0, INK)
        );
        guide += &dot(c, 3.5, GUIDE);
        for k in 0..4 {
            guide += &dot(add(c, polar(r, 90.0 * k as f64)), 4.5, DOT);
        }
    }
    Target {
        prompt: svg_doc(w, h, &(ink.clone() + &guide), true),
        answer: svg_doc(w, h, &ink, true),
        guide: Some(svg_doc(w, h, &guide, false)),
        ..Target::default()
    }
}

/// Three long curves, C or S shaped, each through three dots: one smooth stroke each.
pub fn flow_curves(rng: &mut Rng, w: f64, h: f64) -> Target {
    let (mut ink, mut guide) = (String::new(), String::new());
    let band = h / 3.0;
    for i in 0..3 {
        let y = band * (i as f64 + 0.5);
        let x0 = w * rng.between(0.08, 0.18);
        let x1 = w * rng.between(0.82, 0.92);
        let p0 = pt(x0, y + rng.between(-0.15, 0.15) * band);
        let p3 = pt(x1, y + rng.between(-0.15, 0.15) * band);
        let bend = band * rng.between(0.35, 0.6) * rng.pick(&[1.0, -1.0]);
        let s_shape = rng.pick(&[true, false]);
        let p1 = pt(lerp(p0, p3, 0.33).x, y - bend);
        let p2 = pt(
            lerp(p0, p3, 0.66).x,
            if s_shape { y + bend } else { y - bend },
        );
        let pts: Vec<Pt> = (0..=40)
            .map(|k| cubic(p0, p1, p2, p3, k as f64 / 40.0))
            .collect();
        ink += &format!(r#"<path d="{}" {}/>"#, open_path(&pts), stroke(4.0, INK));
        for t in [0.0, 0.5, 1.0] {
            guide += &dot(cubic(p0, p1, p2, p3, t), 5.0, DOT);
        }
    }
    Target {
        prompt: svg_doc(w, h, &(ink.clone() + &guide), true),
        answer: svg_doc(w, h, &ink, true),
        guide: Some(svg_doc(w, h, &guide, false)),
        ..Target::default()
    }
}

/// Three boxes to fill with quick parallel strokes, each at its own angle (one may be
/// cross-hatched): even spacing, every stroke edge to edge.
pub fn quick_hatching(rng: &mut Rng, w: f64, h: f64) -> Target {
    let gap = 28.0;
    let bw = (w * 0.86 - 2.0 * gap) / 3.0;
    let bh = (h * rng.between(0.4, 0.55)).min(bw * 1.4);
    let x0 = (w - (3.0 * bw + 2.0 * gap)) / 2.0;
    let y0 = (h - bh) / 2.0;
    let mut angles = [45.0, -45.0, rng.pick(&[0.0, 90.0])];
    // (in a shuffled order)
    for i in (1..3).rev() {
        let j = (rng.float() * (i + 1) as f64) as usize % (i + 1);
        angles.swap(i, j);
    }
    let cross = (rng.float() * 3.0) as usize % 3;
    let spacing = rng.between(11.0, 15.0);
    let (mut ink, mut boxes, mut guide) = (String::new(), String::new(), String::new());
    for (i, &a) in angles.iter().enumerate() {
        let r = Box4 {
            x0: x0 + i as f64 * (bw + gap),
            y0,
            x1: x0 + i as f64 * (bw + gap) + bw,
            y1: y0 + bh,
        };
        let mid = pt((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
        let reach = bw.hypot(bh) / 2.0 + 4.0;
        let sets: Vec<f64> = if i == cross {
            vec![a, a + 90.0]
        } else {
            vec![a]
        };
        for deg in sets {
            let d = polar(1.0, deg);
            let nrm = pt(-d.y, d.x);
            let mut o = -reach;
            while o <= reach {
                let p = add(mid, pt(nrm.x * o, nrm.y * o));
                let inner = Box4 {
                    x0: r.x0 + 3.0,
                    y0: r.y0 + 3.0,
                    x1: r.x1 - 3.0,
                    y1: r.y1 - 3.0,
                };
                if let Some((s0, s1)) = clip_segment(
                    add(p, pt(-d.x * reach, -d.y * reach)),
                    add(p, pt(d.x * reach, d.y * reach)),
                    inner,
                ) {
                    ink += &line(s0, s1, &format!(r#"stroke="{INK}" stroke-width="2.4""#));
                }
                o += spacing;
            }
        }
        boxes += &rect_svg(
            r.x0,
            r.y0,
            bw,
            bh,
            &format!(r#"fill="none" stroke="{INK}" stroke-width="1.5""#),
        );
        guide += &rect_svg(r.x0, r.y0, bw, bh, &dashed());
    }
    Target {
        prompt: svg_doc(w, h, &(ink.clone() + &boxes), true),
        answer: svg_doc(w, h, &ink, true),
        guide: Some(svg_doc(w, h, &guide, false)),
        ..Target::default()
    }
}

/// A strip of four cells, light to dark (or dark to light): fill each with small, loose
/// scribbles, packed tighter for the darker ones.
pub fn scribble_values(rng: &mut Rng, w: f64, h: f64) -> Target {
    let cells = 4;
    let sw = w * rng.between(0.72, 0.86);
    let ch = h * rng.between(0.26, 0.36);
    let cw = sw / cells as f64;
    let x0 = (w - sw) / 2.0;
    let y0 = (h - ch) / 2.0;
    let dark_first = rng.pick(&[false, true]);
    let (mut ink, mut guide) = (String::new(), String::new());
    for i in 0..cells {
        let k = if dark_first { cells - 1 - i } else { i };
        // (from a light grey to near black)
        let v = 255.0 * (0.82 - 0.24 * k as f64);
        ink += &rect_svg(
            x0 + i as f64 * cw,
            y0,
            cw,
            ch,
            &format!(r#"fill="{}""#, grey(v)),
        );
        guide += &rect_svg(x0 + i as f64 * cw, y0, cw, ch, &dashed());
    }
    let outline = rect_svg(
        x0,
        y0,
        sw,
        ch,
        &format!(r#"fill="none" stroke="{INK}" stroke-width="1.5""#),
    );
    Target {
        prompt: svg_doc(w, h, &(ink.clone() + &outline), true),
        answer: svg_doc(w, h, &ink, true),
        guide: Some(svg_doc(w, h, &guide, false)),
        ..Target::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every warm-up drill makes a target for any seed: a prompt, an answer and marks.
    #[test]
    fn every_warm_up_target_draws() {
        for g in [
            squares_angles,
            circles,
            flow_curves,
            quick_hatching,
            scribble_values,
        ] {
            for seed in 1..40 {
                let t = g(&mut Rng::new(seed), 800.0, 600.0);
                assert!(t.prompt.starts_with("<svg") && t.answer.starts_with("<svg"));
                assert!(t.guide.is_some());
                assert!(!t.answer.contains("NaN") && !t.answer.contains("inf"));
            }
        }
    }

    /// Squares come from more than one angle: turned flat, in perspective, as boxes.
    #[test]
    fn squares_come_from_different_angles() {
        let edges: std::collections::BTreeSet<usize> = (1..60)
            .map(|seed| {
                squares_angles(&mut Rng::new(seed), 800.0, 600.0)
                    .answer
                    .matches("<line")
                    .count()
            })
            .collect();
        assert!(edges.contains(&4) && edges.contains(&9), "{edges:?}");
    }
}
