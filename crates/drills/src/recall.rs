//! How much a drawing looks like a line picture it was made after, from memory or by eye:
//! 0 to 100. Read from the paper, so the tool, the line's thickness and the order don't
//! matter.
//!
//! - The drawing is **thinned** to its middle lines, then moved and sized onto the picture
//!   (nobody remembers a picture to the pixel); how far it had to go costs a little.
//! - Each bit of the picture looks for the drawing's nearest bit **going the same way**
//!   (what's *missing*), and each bit of the drawing for the picture's (what's *extra*). A
//!   scribble covers everything but goes every way, so it earns little.
//! - Each of the picture's **parts** counts for itself as well as by its length: a face
//!   without its eyes has lost little ink and a lot of face.
//! - Both have to be good: a tiny perfect corner of the picture, or the picture under a mess,
//!   isn't the picture (their harmonic mean).

use crate::svg::{Pt, pt};

/// Darker than this is ink (a light pencil line counts, a smudge doesn't).
const INK: u8 = 232;
/// The drawing's worked on at about this width.
const WORK: usize = 420;
/// As parts of the picture's size: this near is right, this far is wrong.
const NEAR: f64 = 0.035;
const FAR: f64 = 0.24;
/// Going the same way: within the first as good as the same, past the second not at all (°).
const SAME_WAY: (f64, f64) = (18.0, 55.0);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Recall {
    /// how much of the picture is in the drawing, 0 to 1
    pub there: f64,
    /// how much of the drawing is in the picture, 0 to 1
    pub right: f64,
    /// how near its place and size were as drawn, 0 to 1
    pub placed: f64,
    /// 0 to 100
    pub score: f64,
}

/// A bit of a line: where, and the way it goes (doubled angle: either way along it).
#[derive(Debug, Clone, Copy)]
struct Bit {
    p: Pt,
    way: (f64, f64),
    /// which of the lines it's of
    part: usize,
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

fn fade(v: f64, good: f64, bad: f64) -> f64 {
    (1.0 - (v - good) / (bad - good)).clamp(0.0, 1.0)
}

fn doubled(dx: f64, dy: f64) -> (f64, f64) {
    let a = 2.0 * dy.atan2(dx);
    (a.cos(), a.sin())
}

/// The picture's lines as bits every `step`.
fn bits_of(lines: &[Vec<Pt>], step: f64) -> Vec<Bit> {
    let mut out = Vec::new();
    for (part, l) in lines.iter().enumerate() {
        for w in l.windows(2) {
            let len = dist(w[0], w[1]);
            if len < 1e-6 {
                continue;
            }
            let n = (len / step).ceil().max(1.0) as usize;
            let way = doubled(w[1].x - w[0].x, w[1].y - w[0].y);
            for i in 0..n {
                let t = (i as f64 + 0.5) / n as f64;
                out.push(Bit {
                    p: pt(
                        w[0].x + (w[1].x - w[0].x) * t,
                        w[0].y + (w[1].y - w[0].y) * t,
                    ),
                    way,
                    part,
                });
            }
        }
    }
    // (short pieces count for as much as they're long)
    if out.len() > 4000 {
        let k = out.len().div_ceil(4000);
        out = out.into_iter().step_by(k).collect();
    }
    out
}

/// Small gaps closed: grown by one all round, then shrunk back.
fn close(m: &mut [bool], w: usize, h: usize) {
    let near = |m: &[bool], x: usize, y: usize, want: bool| {
        (y.saturating_sub(1)..=(y + 1).min(h - 1))
            .any(|v| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|u| m[v * w + u] == want))
    };
    let grown: Vec<bool> = (0..w * h).map(|i| near(m, i % w, i / w, true)).collect();
    for (i, v) in m.iter_mut().enumerate() {
        *v |= !near(&grown, i % w, i / w, false);
    }
}

/// Zhang and Suen's thinning: the middle lines of what's drawn.
fn thin(m: &mut [bool], w: usize, h: usize) {
    if w < 3 || h < 3 {
        return;
    }
    loop {
        let mut gone = 0;
        for pass in 0..2 {
            let mut off = Vec::new();
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let i = y * w + x;
                    if !m[i] {
                        continue;
                    }
                    let n = [
                        m[i - w],
                        m[i - w + 1],
                        m[i + 1],
                        m[i + w + 1],
                        m[i + w],
                        m[i + w - 1],
                        m[i - 1],
                        m[i - w - 1],
                    ];
                    let on = n.iter().filter(|b| **b).count();
                    let turns = (0..8).filter(|k| !n[*k] && n[(k + 1) % 8]).count();
                    let (a, b) = if pass == 0 {
                        (n[0] && n[2] && n[4], n[2] && n[4] && n[6])
                    } else {
                        (n[0] && n[2] && n[6], n[0] && n[4] && n[6])
                    };
                    if (2..=6).contains(&on) && turns == 1 && !a && !b {
                        off.push(i);
                    }
                }
            }
            gone += off.len();
            for i in off {
                m[i] = false;
            }
        }
        if gone == 0 {
            return;
        }
    }
}

/// The drawing's middle lines as bits, in its own pixels.
fn drawn(drawing: &[u8], w: usize, h: usize) -> Vec<Bit> {
    let k = w.div_ceil(WORK).max(1);
    // (a pixel round it: thinning leaves the edge alone)
    let (mw, mh) = (w.div_ceil(k) + 2, h.div_ceil(k) + 2);
    let mut m = vec![false; mw * mh];
    for y in 0..h {
        for x in 0..w {
            if drawing[y * w + x] < INK {
                m[(y / k + 1) * mw + x / k + 1] = true;
            }
        }
    }
    // (a pencil's grain leaves holes and gaps in a line: closed first, or its middle would be
    // a string of dots going every way)
    close(&mut m, mw, mh);
    thin(&mut m, mw, mh);
    let mut out = Vec::new();
    const R: i64 = 4;
    for y in 0..mh as i64 {
        for x in 0..mw as i64 {
            if !m[y as usize * mw + x as usize] {
                continue;
            }
            // the way it goes: the longest spread of the line's bits round here
            let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
            let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
            for v in (y - R).max(0)..=(y + R).min(mh as i64 - 1) {
                for u in (x - R).max(0)..=(x + R).min(mw as i64 - 1) {
                    if m[v as usize * mw + u as usize] {
                        let (a, b) = ((u - x) as f64, (v - y) as f64);
                        n += 1.0;
                        sx += a;
                        sy += b;
                        xx += a * a;
                        yy += b * b;
                        xy += a * b;
                    }
                }
            }
            let (xx, yy, xy) = (xx - sx * sx / n, yy - sy * sy / n, xy - sx * sy / n);
            // (a crossing or a dot goes no way in particular: less sure of itself)
            let (c, s) = (xx - yy, 2.0 * xy);
            let all = (xx + yy).max(1e-9);
            out.push(Bit {
                p: pt((x as f64 - 0.5) * k as f64, (y as f64 - 0.5) * k as f64),
                way: (c / all, s / all),
                part: 0,
            });
        }
    }
    if out.len() > 4000 {
        let k = out.len().div_ceil(4000);
        out = out.into_iter().step_by(k).collect();
    }
    out
}

fn middle(b: &[Bit]) -> (Pt, f64) {
    let n = b.len().max(1) as f64;
    let c = pt(
        b.iter().map(|b| b.p.x).sum::<f64>() / n,
        b.iter().map(|b| b.p.y).sum::<f64>() / n,
    );
    let r = (b.iter().map(|b| dist(b.p, c).powi(2)).sum::<f64>() / n).sqrt();
    (c, r)
}

/// Bits by where they are, to find the near ones quickly.
struct Near<'a> {
    bits: &'a [Bit],
    cell: f64,
    at: std::collections::HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Near<'a> {
    fn new(bits: &'a [Bit], reach: f64) -> Near<'a> {
        let mut at: std::collections::HashMap<(i64, i64), Vec<usize>> = Default::default();
        for (i, b) in bits.iter().enumerate() {
            at.entry((
                (b.p.x / reach).floor() as i64,
                (b.p.y / reach).floor() as i64,
            ))
            .or_default()
            .push(i);
        }
        Near {
            bits,
            cell: reach,
            at,
        }
    }

    /// The best of `worth` over the bits within reach of `p`, and which.
    fn best(&self, p: Pt, worth: impl Fn(&Bit) -> f64) -> (f64, Option<Pt>) {
        let (cx, cy) = (
            (p.x / self.cell).floor() as i64,
            (p.y / self.cell).floor() as i64,
        );
        let mut out = (0.0, None);
        for y in cy - 1..=cy + 1 {
            for x in cx - 1..=cx + 1 {
                for i in self.at.get(&(x, y)).into_iter().flatten() {
                    let v = worth(&self.bits[*i]);
                    if v > out.0 {
                        out = (v, Some(self.bits[*i].p));
                    }
                }
            }
        }
        out
    }
}

/// What a bit that goes no way in particular is worth, in the right place.
const VAGUE: f64 = 0.7;

/// What the parts count for, each as much as the next; the rest goes by length.
const PARTS: f64 = 0.45;

/// How well `a` is found in `b`, 0 to 1; and where each bit found its own.
fn found(a: &[Bit], b: &Near, size: f64) -> (f64, Vec<(Pt, Pt, f64)>) {
    let mut sum = 0.0;
    let mut parts: Vec<(f64, f64)> = Vec::new();
    let mut pairs = Vec::new();
    for x in a {
        let (v, to) = b.best(x.p, |y| {
            let near = fade(dist(x.p, y.p) / size, NEAR, FAR);
            let cos = x.way.0 * y.way.0 + x.way.1 * y.way.1;
            let size = (x.way.0.hypot(x.way.1) * y.way.0.hypot(y.way.1)).max(1e-6);
            let turn = (cos / size).clamp(-1.0, 1.0).acos().to_degrees() / 2.0;
            // (a tight curl or a dot goes no way in particular: it's judged on its place)
            let sure = (x.way.0.hypot(x.way.1) * y.way.0.hypot(y.way.1)).min(1.0);
            let same = fade(turn, SAME_WAY.0, SAME_WAY.1);
            near * (sure * same + (1.0 - sure) * VAGUE)
        });
        sum += v;
        if parts.len() <= x.part {
            parts.resize(x.part + 1, (0.0, 0.0));
        }
        parts[x.part].0 += v;
        parts[x.part].1 += 1.0;
        if let Some(to) = to {
            pairs.push((x.p, to, v));
        }
    }
    let each: Vec<f64> = parts
        .iter()
        .filter(|p| p.1 > 0.0)
        .map(|p| p.0 / p.1)
        .collect();
    let each = each.iter().sum::<f64>() / each.len().max(1) as f64;
    let all = sum / a.len().max(1) as f64;
    (PARTS * each + (1.0 - PARTS) * all, pairs)
}

/// Scores a grey drawing (`w` × `h`, white paper) against the picture's lines, given in the
/// same pixels.
pub fn recall(drawing: &[u8], w: usize, h: usize, lines: &[Vec<Pt>]) -> Recall {
    if w == 0 || h == 0 || drawing.len() != w * h {
        return Recall::default();
    }
    let mine = drawn(drawing, w, h);
    let step = (w as f64 / WORK as f64).max(1.0);
    let theirs = bits_of(lines, step);
    if mine.len() < 12 || theirs.is_empty() {
        return Recall::default();
    }
    // (a page painted over isn't a drawing of anything)
    let inked = drawing.iter().filter(|v| **v < INK).count() as f64 / drawing.len() as f64;
    let (tc, tr) = middle(&theirs);
    let (mc, mr) = middle(&mine);
    // (the picture's size: about half its width)
    let size = tr.max(1.0);
    let there = Near::new(&theirs, size * FAR);
    let put = |k: f64, dx: f64, dy: f64| -> Vec<Bit> {
        mine.iter()
            .map(|b| Bit {
                p: pt(
                    (b.p.x - mc.x) * k + mc.x + dx,
                    (b.p.y - mc.y) * k + mc.y + dy,
                ),
                way: b.way,
                part: b.part,
            })
            .collect()
    };
    // as it was drawn, and by its middle and size: whichever fits better is drawn closer
    let k0 = (tr / mr.max(1.0)).clamp(0.5, 2.0);
    let mut best: Option<(f64, f64, f64, f64, f64, f64)> = None;
    for (k, dx, dy) in [(1.0, 0.0, 0.0), (k0, tc.x - mc.x, tc.y - mc.y)] {
        let (mut k, mut dx, mut dy) = (k, dx, dy);
        for _ in 0..8 {
            let moved = put(k, dx, dy);
            let (right, pairs) = found(&moved, &there, size);
            let (all, _) = found(&theirs, &Near::new(&moved, size * FAR), size);
            let both = 2.0 * right * all / (right + all).max(1e-9);
            if best.is_none_or(|b| both > b.0) {
                best = Some((both, right, all, k, dx, dy));
            }
            // a step closer: where each bit's own is, on average
            let n: f64 = pairs.iter().map(|p| p.2).sum();
            if n < 1e-6 {
                break;
            }
            let mean = |f: &dyn Fn(&(Pt, Pt, f64)) -> f64| {
                pairs.iter().map(|p| f(p) * p.2).sum::<f64>() / n
            };
            let a = pt(mean(&|p| p.0.x), mean(&|p| p.0.y));
            let b = pt(mean(&|p| p.1.x), mean(&|p| p.1.y));
            let up = mean(&|p| (p.0.x - a.x) * (p.1.x - b.x) + (p.0.y - a.y) * (p.1.y - b.y));
            let down = mean(&|p| (p.0.x - a.x).powi(2) + (p.0.y - a.y).powi(2));
            let s = (up / down.max(1e-6)).clamp(0.9, 1.1);
            let k2 = (k * s).clamp(0.4, 2.5);
            let s = k2 / k;
            // (p → b + s (p − a), said round the drawing's own middle)
            dx = b.x + s * (mc.x + dx - a.x) - mc.x;
            dy = b.y + s * (mc.y + dy - a.y) - mc.y;
            k = k2;
        }
    }
    let Some((both, right, all, k, dx, dy)) = best else {
        return Recall::default();
    };
    let moved = dx.hypot(dy) / size;
    let placed = fade(moved, 0.12, 1.2) * fade(k.ln().abs(), 0.1, 0.8);
    // (a perfect copy's corners and crossings go no way in particular: it never quite reaches
    // 1; and half alike is what most pictures are, so it's worth less than half)
    let like = (both / 0.95).min(1.0).powf(1.3);
    Recall {
        there: all,
        right,
        placed,
        score: 100.0 * like * (0.85 + 0.15 * placed) * fade(inked, 0.35, 0.6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 800;
    const H: usize = 500;

    fn circle(c: Pt, r: f64) -> Vec<Pt> {
        (0..=60)
            .map(|i| {
                let a = i as f64 / 60.0 * std::f64::consts::TAU;
                pt(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect()
    }

    /// A house with a door, a window and a sun.
    fn house() -> Vec<Vec<Pt>> {
        let l = |p: &[(f64, f64)]| p.iter().map(|&(x, y)| pt(x, y)).collect::<Vec<_>>();
        vec![
            l(&[
                (250.0, 230.0),
                (250.0, 420.0),
                (520.0, 420.0),
                (520.0, 230.0),
            ]),
            l(&[
                (220.0, 240.0),
                (385.0, 100.0),
                (550.0, 240.0),
                (220.0, 240.0),
            ]),
            l(&[
                (350.0, 420.0),
                (350.0, 320.0),
                (420.0, 320.0),
                (420.0, 420.0),
            ]),
            circle(pt(640.0, 110.0), 45.0),
        ]
    }

    fn draw(lines: &[Vec<Pt>], thick: f64) -> Vec<u8> {
        let mut g = vec![255u8; W * H];
        for l in lines {
            for w in l.windows(2) {
                let n = dist(w[0], w[1]).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    let (x, y) = (
                        w[0].x + (w[1].x - w[0].x) * t,
                        w[0].y + (w[1].y - w[0].y) * t,
                    );
                    let r = (thick / 2.0).ceil() as i64;
                    for dy in -r..=r {
                        for dx in -r..=r {
                            let (u, v) = (x as i64 + dx, y as i64 + dy);
                            if ((dx * dx + dy * dy) as f64).sqrt() <= thick / 2.0
                                && u >= 0
                                && v >= 0
                                && (u as usize) < W
                                && (v as usize) < H
                            {
                                g[v as usize * W + u as usize] = 30;
                            }
                        }
                    }
                }
            }
        }
        g
    }

    /// Cut into short pieces, each point through `f`.
    fn bent(lines: &[Vec<Pt>], f: impl Fn(Pt) -> Pt) -> Vec<Vec<Pt>> {
        lines
            .iter()
            .map(|l| {
                let mut out = Vec::new();
                for w in l.windows(2) {
                    for i in 0..12 {
                        let t = i as f64 / 12.0;
                        out.push(f(pt(
                            w[0].x + (w[1].x - w[0].x) * t,
                            w[0].y + (w[1].y - w[0].y) * t,
                        )));
                    }
                }
                out.push(f(l[l.len() - 1]));
                out
            })
            .collect()
    }

    fn wobbly(by: f64) -> Vec<Vec<Pt>> {
        bent(&house(), |p| {
            pt(
                p.x + by * ((p.y / 31.0).sin() + (p.x / 47.0).cos()),
                p.y + by * ((p.x / 37.0).sin() - (p.y / 53.0).cos()),
            )
        })
    }

    fn of(lines: &[Vec<Pt>]) -> f64 {
        recall(&draw(lines, 5.0), W, H, &house()).score
    }

    #[test]
    fn better_drawings_score_better() {
        let exact = of(&house());
        assert!(exact > 96.0, "{exact}");
        let steps: Vec<f64> = [4.0, 9.0, 16.0, 28.0, 45.0]
            .iter()
            .map(|b| of(&wobbly(*b)))
            .collect();
        assert!(steps[0] > 88.0 && steps[0] <= exact, "{steps:?}");
        assert!(steps.windows(2).all(|w| w[1] < w[0] - 2.0), "{steps:?}");
        assert!(steps[4] < 50.0, "{steps:?}");
    }

    #[test]
    fn what_is_left_out_or_added_costs() {
        let all = house();
        let (sun, door, walls) = (
            of(&all[..3]),
            of(&[&all[..2], &all[3..]].concat()),
            of(&all[1..]),
        );
        for s in [sun, door, walls] {
            assert!((55.0..95.0).contains(&s), "{sun} {door} {walls}");
        }
        let one = of(&all[3..]);
        assert!(one < 45.0, "only the sun: {one}");
        let mut more = house();
        more.push(circle(pt(120.0, 400.0), 70.0));
        more.push(circle(pt(690.0, 400.0), 70.0));
        let more = of(&more);
        assert!((50.0..90.0).contains(&more), "{more}");
    }

    /// A fish without its eye has lost hardly any line, and something anyone would see.
    #[test]
    fn a_small_part_forgotten_is_noticed() {
        let mut fish = vec![
            bent(&[circle(pt(400.0, 250.0), 130.0)], |p| {
                pt(p.x, 250.0 + (p.y - 250.0) * 0.7)
            })
            .remove(0),
            vec![
                pt(530.0, 250.0),
                pt(620.0, 190.0),
                pt(620.0, 310.0),
                pt(530.0, 250.0),
            ],
            circle(pt(330.0, 225.0), 9.0),
        ];
        let of = |l: &[Vec<Pt>], all: &[Vec<Pt>]| recall(&draw(l, 5.0), W, H, all).score;
        let whole = of(&fish, &fish);
        let all = fish.clone();
        fish.pop();
        let blind = of(&fish, &all);
        assert!(
            whole > 92.0 && (8.0..30.0).contains(&(whole - blind)),
            "{whole} {blind}"
        );
    }

    #[test]
    fn a_little_off_in_place_or_size_is_a_little_less() {
        let moved = of(&bent(&house(), |p| pt(p.x + 60.0, p.y - 30.0)));
        let small = of(&bent(&house(), |p| {
            pt(400.0 + (p.x - 400.0) * 0.7, 250.0 + (p.y - 250.0) * 0.7)
        }));
        let far = of(&bent(&house(), |p| pt(40.0 + p.x * 0.4, 280.0 + p.y * 0.4)));
        assert!(moved > 90.0 && small > 80.0, "{moved} {small}");
        assert!(far < small && far > 60.0, "{far}");
    }

    #[test]
    fn scribbles_fills_and_other_things_score_low() {
        let zigzag: Vec<Pt> = (0..90)
            .map(|i| {
                pt(
                    if i % 2 == 0 { 210.0 } else { 700.0 },
                    60.0 + i as f64 * 4.2,
                )
            })
            .collect();
        let messy: Vec<Pt> = (0..900)
            .map(|i| {
                let a = i as f64;
                pt(
                    440.0 + 240.0 * (a * 0.71).sin(),
                    250.0 + 170.0 * (a * 1.13).cos(),
                )
            })
            .collect();
        let other = vec![
            circle(pt(400.0, 250.0), 160.0),
            circle(pt(340.0, 210.0), 25.0),
            circle(pt(460.0, 210.0), 25.0),
        ];
        let (z, m, o) = (of(&[zigzag]), of(&[messy]), of(&other));
        assert!(z < 35.0 && m < 40.0 && o < 45.0, "{z} {m} {o}");
        let fair = of(&wobbly(16.0));
        assert!(
            fair > z + 20.0 && fair > m + 20.0 && fair > o + 15.0,
            "{fair}"
        );
        let black = recall(&vec![0; W * H], W, H, &house()).score;
        assert_eq!(black, 0.0, "all ink");
        assert_eq!(recall(&vec![255; W * H], W, H, &house()).score, 0.0);
    }

    /// A real pencil: light, and with the paper's grain showing through.
    #[test]
    fn a_grainy_pencil_is_as_good_as_a_pen() {
        let mut n = 7u32;
        for wobble in [0.0, 6.0, 16.0] {
            let pen = draw(&wobbly(wobble), 5.0);
            let mut grain = pen.clone();
            for v in grain.iter_mut().filter(|v| **v < 255) {
                n ^= n << 13;
                n ^= n >> 17;
                n ^= n << 5;
                *v = if n % 100 < 45 {
                    255
                } else {
                    120 + (n >> 8) as u8 % 100
                };
            }
            let of = |g: &[u8]| recall(g, W, H, &house()).score;
            assert!(
                (of(&pen) - of(&grain)).abs() < 6.0,
                "{} {}",
                of(&pen),
                of(&grain)
            );
        }
    }

    #[test]
    fn the_brush_doesnt_matter() {
        let s: Vec<f64> = [2.0, 5.0, 12.0, 22.0]
            .iter()
            .map(|t| recall(&draw(&wobbly(6.0), *t), W, H, &house()).score)
            .collect();
        let (lo, hi) = (
            s.iter().copied().fold(100.0, f64::min),
            s.iter().copied().fold(0.0, f64::max),
        );
        assert!(hi - lo < 8.0, "{s:?}");
    }
}
