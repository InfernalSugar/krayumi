//! Finish It: the same squiggle on everyone's page, to make something of. The rest is
//! Battle's ([`super::battle`]): out of the others' sight, then a vote.

use drills::svg::{Pt, pt};

/// The squiggle's width, canvas px.
const THICK: f64 = 9.0;

/// The squiggle `seed` stands for, on a page `w` × `h`: one bending line, near the middle.
pub fn squiggle(seed: u32, w: f64, h: f64) -> Vec<Pt> {
    let mut n = seed as u64;
    let mut random = || {
        n = n.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = n;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % 10_000) as f64 / 10_000.0
    };
    let mut at = pt(0.0, 0.0);
    let mut way = random() * std::f64::consts::TAU;
    let mut p = vec![at];
    for _ in 0..4 + (random() * 3.0) as usize {
        let far = 0.6 + random() * 0.8;
        at = pt(at.x + far * way.cos(), at.y + far * way.sin());
        p.push(at);
        // (a bend one way or the other, never straight on or straight back)
        let turn = 0.5 + random() * 1.5;
        way += if random() < 0.5 { turn } else { -turn };
    }
    let line = super::memory::smooth(&p);
    // (as big as fills half the page's height or width, whichever comes first)
    let span = |f: fn(&Pt) -> f64| {
        let v = line.iter().map(f);
        let (a, b) = v.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        (a, b - a)
    };
    let ((x, lw), (y, lh)) = (span(|p| p.x), span(|p| p.y));
    let k = (w * 0.45 / lw.max(0.01)).min(h * 0.45 / lh.max(0.01));
    let off = |room: f64, r: f64| room / 2.0 + (r - 0.5) * room * 0.3;
    let (cx, cy) = (off(w, random()), off(h, random()));
    line.iter()
        .map(|p| pt(cx + (p.x - x - lw / 2.0) * k, cy + (p.y - y - lh / 2.0) * k))
        .collect()
}

/// A line as pixels (straight RGBA, clear around it) on a page `w` × `h`.
pub fn ink(line: &[Pt], w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    let r = THICK / 2.0;
    for s in line.windows(2) {
        let (dx, dy) = (s[1].x - s[0].x, s[1].y - s[0].y);
        let long = (dx * dx + dy * dy).max(1e-9);
        let clip = |v: f64, most: u32| v.clamp(0.0, most as f64) as u32;
        let (x0, x1) = (s[0].x.min(s[1].x) - r - 1.0, s[0].x.max(s[1].x) + r + 2.0);
        let (y0, y1) = (s[0].y.min(s[1].y) - r - 1.0, s[0].y.max(s[1].y) + r + 2.0);
        for y in clip(y0, h)..clip(y1, h) {
            for x in clip(x0, w)..clip(x1, w) {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let t = (((px - s[0].x) * dx + (py - s[0].y) * dy) / long).clamp(0.0, 1.0);
                let far = (px - s[0].x - t * dx).hypot(py - s[0].y - t * dy);
                let a = ((r + 0.5 - far).clamp(0.0, 1.0) * 255.0).round() as u8;
                let i = ((y * w + x) * 4) as usize;
                if a > out[i + 3] {
                    out[i..i + 4].copy_from_slice(&[24, 24, 28, a]);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_squiggle_is_on_the_page_and_leaves_room() {
        let mut each = std::collections::HashSet::new();
        for seed in 0..300 {
            let l = squiggle(seed, 1280.0, 800.0);
            assert_eq!(l.len(), squiggle(seed, 1280.0, 800.0).len());
            for p in &l {
                assert!((60.0..1220.0).contains(&p.x) && (40.0..760.0).contains(&p.y));
            }
            each.insert(format!("{:.0} {:.0}", l[9].x, l[9].y));
        }
        assert!(each.len() > 290, "all different: {}", each.len());
        let px = ink(&squiggle(3, 1280.0, 800.0), 1280, 800);
        let on = px.chunks(4).filter(|p| p[3] > 128).count();
        assert!((2_000..40_000).contains(&on), "a line, not a blot: {on}");
    }
}
