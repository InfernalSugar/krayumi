//! Krayumi's scorer: how many pixels off a drawing is. One measure for everything that's
//! scored: the drills (and the courses and warm-ups made of them), the Memory game, drawings
//! of real pictures, on the website and in the app.
//!
//! Distances on the paper (an 800 × 600 page) go through one curve ([`worth`]): a line 4 px
//! from where it should be is worth the same in a box, a face or a photo. Nothing's blurred,
//! and nothing's forgiven that isn't said to be free:
//!
//! - **Lines** ([`lines`], [`from_lines`], [`picture`]): each bit of what's asked for finds
//!   the drawing's nearest bit going the same way, and each bit of the drawing one of what's
//!   asked for. Both have to be good. Shapes that are filled in are followed round their
//!   edge; a real picture's lines are its edges, the strong ones counting for more.
//! - **By eye** (nothing marked on the canvas): where on the page, and how big, is free, or
//!   nearly. The proportions aren't.
//! - **Light and dark** ([`tones`]): how far the greys are from the answer's, and how far off
//!   each edge between them is, in pixels.
//!
//! It remembers what it saw: [`Shown`] is each line with how good it is (the app's Show me
//! where), [`About`] what kind of mistakes they are (the tips, [`crate::tell`]).

use crate::bits::{Bit, Near, bits_of, close, dist, fade, middle, some, thin};
use crate::svg::{Pt, pt};

/// Darker than this is ink (a light pencil line counts, a smudge doesn't).
const INK: u8 = 232;
/// Wider than twice this is a shape filled in, not a line (the marker's is 24 px).
const FILL: f64 = 14.0;
/// Further than this from anything is as good as not there, px.
const REACH: f64 = 60.0;

/// What a line `off` px from its place is worth, 0 to 1: nothing lost to about a pixel (no
/// hand does better), then 4 px 0.85, 8 px 0.68, 16 px 0.43, 32 px 0.17.
pub fn worth(off: f64) -> f64 {
    (-((off - 1.2).max(0.0) / 19.0).powf(1.02)).exp()
}

/// How a drawing is read against its answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// drawn by eye: moved and sized onto the answer first
    pub by_eye: bool,
    /// this many times as far off is as good (a gesture's a gesture)
    pub loose: f64,
    /// the shapes are to be filled in
    pub filled: bool,
    /// and this much closer, px: what's asked for is this wide itself (a photo's edge, a
    /// painted outline with two of them)
    pub slack: f64,
}

impl Rules {
    fn worth(&self, off: f64) -> f64 {
        worth((off - self.slack).max(0.0) / self.loose)
    }
}

/// The drawing moved and sized onto the answer: `p` → middle + (p − middle) × size + move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub middle: Pt,
    pub size: f64,
    pub by: Pt,
}

impl Fit {
    fn none() -> Fit {
        Fit {
            middle: pt(0.0, 0.0),
            size: 1.0,
            by: pt(0.0, 0.0),
        }
    }

    fn put(&self, p: Pt) -> Pt {
        pt(
            self.middle.x + (p.x - self.middle.x) * self.size + self.by.x,
            self.middle.y + (p.y - self.middle.y) * self.size + self.by.y,
        )
    }

    /// Where on the drawing a point of the answer is.
    pub fn back(&self, p: Pt) -> Pt {
        pt(
            (p.x - self.by.x - self.middle.x) / self.size + self.middle.x,
            (p.y - self.by.y - self.middle.y) / self.size + self.middle.y,
        )
    }
}

/// What the scorer saw, to show on the drawing (in its own pixels).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    /// the drawing's lines, bit by bit, and what each is worth: 1 in its place, 0 nowhere near
    pub drawn: Vec<(Pt, f64)>,
    /// where the lines asked for are, and whether each is missing
    pub asked: Vec<(Pt, bool)>,
    /// light and dark: squares [`Shown::CELL`] px wide (their middles) that are off, by how
    /// much of black (above 0: too light)
    pub greys: Vec<(Pt, f64)>,
}

impl Shown {
    pub const CELL: f64 = 20.0;

    /// The same on a canvas `k` times the size.
    pub fn sized(mut self, k: f64) -> Shown {
        let put = |p: &mut Pt| *p = pt(p.x * k, p.y * k);
        self.drawn.iter_mut().for_each(|x| put(&mut x.0));
        self.asked.iter_mut().for_each(|x| put(&mut x.0));
        self.greys.iter_mut().for_each(|x| put(&mut x.0));
        self
    }
}

/// One of the nine parts of what's asked for (three across, three down).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Zone {
    /// how much of the lines asked for is here, 0 to 1
    pub share: f64,
    /// how much of that is missing, 0 to 1
    pub missing: f64,
    /// how far what's here is out of place, once the whole is ([`About`]), px
    pub by: (f64, f64),
}

/// What kind of mistakes a drawing's are.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct About {
    /// how much of what's asked for isn't there, 0 to 1
    pub missing: f64,
    /// how much of the drawing is nowhere near anything asked for, 0 to 1, and in which zone
    /// most of it is
    pub extra: f64,
    pub extra_at: usize,
    /// all of it is this far out of place, px (nothing by eye: it's free)
    pub by: (f64, f64),
    /// all of it is this much too wide and too tall, as a part of its size (by eye: what's
    /// left once its size is put right, so one's over as much as the other's under)
    pub wide: f64,
    pub tall: f64,
    pub zones: [Zone; 9],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lines {
    /// how much of the answer is there, and near its place, 0 to 1
    pub there: f64,
    /// how much of the drawing belongs, 0 to 1
    pub right: f64,
    /// how far off the lines that are there are, px
    pub off_px: f64,
    pub fit: Fit,
    /// 0 to 1
    pub score: f64,
    pub about: About,
    pub shown: Shown,
}

/// What's asked for: its lines, and what a careful drawing may have besides.
struct Asked {
    bits: Vec<Bit>,
    allowed: Option<Vec<Bit>>,
    fill: Vec<bool>,
    /// where shading belongs: a real picture's dark parts
    dark: Option<Dark>,
}

/// A real picture's lights and darks, to ask of a place on the page.
struct Dark {
    width: usize,
    scale: f64,
    tone: Vec<f32>,
}

impl Dark {
    fn at(&self, p: Pt) -> bool {
        let (x, y) = (p.x / self.scale, p.y / self.scale);
        x >= 0.0
            && y >= 0.0
            && (x as usize) < self.width
            && self
                .tone
                .get(y as usize * self.width + x as usize)
                .is_some_and(|v| *v < 190.0)
    }
}

/// Where a drawing's lines are close together: two or three in a square 32 px wide.
struct Close(std::collections::HashMap<(i64, i64), usize>);

impl Close {
    fn cell(p: Pt) -> (i64, i64) {
        ((p.x / 32.0).floor() as i64, (p.y / 32.0).floor() as i64)
    }

    fn of(b: &[Bit]) -> Close {
        let mut out = Close(Default::default());
        for b in b {
            *out.0.entry(Close::cell(b.p)).or_default() += 1;
        }
        out
    }

    fn at(&self, p: Pt) -> bool {
        self.0.get(&Close::cell(p)).is_some_and(|n| *n >= 60)
    }
}

/// How much a drawing's lines all go one way, 0 (every way) to 1.
fn one_way(b: &[Bit]) -> f64 {
    let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
    for b in b {
        (x, y, n) = (x + b.way.0, y + b.way.1, n + b.way.0.hypot(b.way.1));
    }
    f64::hypot(x, y) / f64::max(n, 1e-9)
}

/// Each pixel's distance to the nearest that isn't `m` (chamfer 3-4, in px).
fn depth(m: &[bool], w: usize, h: usize) -> Vec<f64> {
    let mut d: Vec<u32> = m.iter().map(|b| if *b { 1 << 20 } else { 0 }).collect();
    let pass = |d: &mut Vec<u32>, i: usize, n: &[(bool, usize, u32)]| {
        for &(ok, k, c) in n {
            if ok && d[k] + c < d[i] {
                d[i] = d[k] + c;
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let n = [
                (x > 0, i.wrapping_sub(1), 3),
                (y > 0, i.wrapping_sub(w), 3),
                (x > 0 && y > 0, i.wrapping_sub(w + 1), 4),
                (x + 1 < w && y > 0, i.wrapping_sub(w).wrapping_add(1), 4),
            ];
            pass(&mut d, i, &n);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let n = [
                (x + 1 < w, i + 1, 3),
                (y + 1 < h, i + w, 3),
                (x + 1 < w && y + 1 < h, i + w + 1, 4),
                (x > 0 && y + 1 < h, i + w - 1, 4),
            ];
            pass(&mut d, i, &n);
        }
    }
    d.into_iter().map(|v| v as f64 / 3.0).collect()
}

/// A grey picture as bits: its lines' middles, and round the edge of what's filled in.
struct Read {
    bits: Vec<Bit>,
    /// the filled parts
    fill: Vec<bool>,
}

fn read(g: &[u8], w: usize, h: usize) -> Read {
    let mut m: Vec<bool> = g.iter().map(|v| *v < INK).collect();
    close(&mut m, w, h);
    // what's thick: its core, grown back to its edge
    let deep = depth(&m, w, h);
    let not_core: Vec<bool> = deep.iter().map(|d| *d < FILL).collect();
    let fill = if not_core.iter().all(|b| *b) {
        vec![false; w * h]
    } else {
        let to_core = depth(&not_core, w, h);
        m.iter()
            .zip(&to_core)
            .map(|(m, d)| *m && *d <= FILL + 2.0)
            .collect::<Vec<bool>>()
    };
    let mut line: Vec<bool> = m.iter().zip(&fill).map(|(m, f)| *m && !*f).collect();
    thin(&mut line, w, h);
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            // (its edge, where paper is on the other side)
            line[i] |= fill[i] && [i - 1, i + 1, i - w, i + w].iter().any(|k| !m[*k]);
        }
    }
    let bits = bits_of(&line, w, h, |_| 1.0);
    Read { bits, fill }
}

/// How alike two ways to go are, 0 to 1 (a corner or a dot goes none in particular).
fn same_way(a: &Bit, b: &Bit) -> f64 {
    let (la, lb) = (a.way.0.hypot(a.way.1), b.way.0.hypot(b.way.1));
    let cos = (a.way.0 * b.way.0 + a.way.1 * b.way.1) / (la * lb).max(1e-9);
    let turn = cos.clamp(-1.0, 1.0).acos().to_degrees() / 2.0;
    let sure = (la * lb).min(1.0);
    sure * fade(turn, 20.0, 60.0) + (1.0 - sure) * 0.97
}

/// How alike two sets of bits are with `slack` times the usual room, 0 to 1; and each of
/// `a`'s with its own in `b`, and how well it fits.
fn alike(a: &[Bit], b: &[Bit], reach: f64, slack: f64) -> (f64, Vec<(Pt, Pt, f64)>) {
    let value = |x: &Bit, y: &Bit| {
        let d = dist(x.p, y.p);
        if d > reach {
            0.0
        } else {
            worth(d / slack) * same_way(x, y)
        }
    };
    let (in_b, in_a) = (Near::new(b, reach), Near::new(a, reach));
    let mut pairs = Vec::new();
    let mut sum = 0.0;
    for x in a {
        let (v, to) = in_b.best(x.p, |y| value(x, y));
        sum += v;
        if let Some(to) = to {
            pairs.push((x.p, to, v));
        }
    }
    let mut back = 0.0;
    for y in b {
        let (v, from) = in_a.best(y.p, |x| value(y, x));
        back += v;
        // (what's asked for pulls too: else a small drawing's happy inside a big one)
        if let Some(from) = from {
            pairs.push((from, y.p, v));
        }
    }
    let (r, t) = (sum / a.len().max(1) as f64, back / b.len().max(1) as f64);
    (2.0 * r * t / (r + t).max(1e-9), pairs)
}

/// The drawing moved and sized to sit on the answer as well as it can: from where it is, and
/// from the same middle and size, first with a lot of room to find its place, then closer.
///
/// `busy`: among lines everywhere (a photo's) the nearest one's often a wrong one, so it
/// starts from more places.
fn fitted(mine: &[Bit], theirs: &[Bit], loose: f64, busy: bool) -> Fit {
    let (mine, theirs) = (some(mine, 380), some(theirs, 380));
    let ((mc, mr), (tc, tr)) = (middle(&mine), middle(&theirs));
    let k0 = (tr / mr.max(1.0)).clamp(0.4, 2.5);
    let put = |f: &Fit| -> Vec<Bit> {
        mine.iter()
            .map(|b| Bit {
                p: f.put(b.p),
                ..*b
            })
            .collect()
    };
    let mut best = (-1.0, Fit::none());
    let mut starts = vec![
        Fit {
            middle: mc,
            size: 1.0,
            by: pt(0.0, 0.0),
        },
        Fit {
            middle: mc,
            size: 1.0,
            by: pt(tc.x - mc.x, tc.y - mc.y),
        },
        Fit {
            middle: mc,
            size: k0,
            by: pt(tc.x - mc.x, tc.y - mc.y),
        },
    ];
    if busy {
        // (their boxes on each other: what's left out moves the middle, less often the edges)
        let edge = |b: &[Bit], t: f64| {
            let of = |f: &dyn Fn(&Bit) -> f64| {
                let mut v: Vec<f64> = b.iter().map(f).collect();
                v.sort_unstable_by(f64::total_cmp);
                v[((v.len() - 1) as f64 * t) as usize]
            };
            pt(of(&|b| b.p.x), of(&|b| b.p.y))
        };
        let (m0, m1) = (edge(&mine, 0.03), edge(&mine, 0.97));
        let (t0, t1) = (edge(&theirs, 0.03), edge(&theirs, 0.97));
        let k = (dist(t0, t1) / dist(m0, m1).max(1.0)).clamp(0.4, 2.5);
        for size in [k, 0.85 * k0, 1.18 * k0, 1.4 * k0, 0.7 * k0] {
            let from = pt((m0.x + m1.x) / 2.0, (m0.y + m1.y) / 2.0);
            let to = pt((t0.x + t1.x) / 2.0, (t0.y + t1.y) / 2.0);
            starts.push(Fit {
                middle: mc,
                size,
                by: pt(
                    to.x - (mc.x + (from.x - mc.x) * size),
                    to.y - (mc.y + (from.y - mc.y) * size),
                ),
            });
        }
    }
    // a step closer: moved and sized as the pairs say, those that fit well saying the most
    let step = |f: Fit, pairs: &[(Pt, Pt, f64)]| -> Option<Fit> {
        let n: f64 = pairs.iter().map(|p| p.2).sum();
        if n < 1e-6 {
            return None;
        }
        let mean =
            |v: &dyn Fn(&(Pt, Pt, f64)) -> f64| pairs.iter().map(|p| v(p) * p.2).sum::<f64>() / n;
        let a = pt(mean(&|p| p.0.x), mean(&|p| p.0.y));
        let b = pt(mean(&|p| p.1.x), mean(&|p| p.1.y));
        // (both ways alike: fitted one way, what doesn't match makes it ever smaller)
        let wide = mean(&|p| dist(p.1, b).powi(2));
        let k = (wide / mean(&|p| dist(p.0, a).powi(2)).max(1e-6)).sqrt();
        let size = (f.size * k.clamp(0.85, 1.18)).clamp(0.3, 3.0);
        let s = size / f.size;
        Some(Fit {
            middle: mc,
            size,
            by: pt(
                b.x + s * (mc.x + f.by.x - a.x) - mc.x,
                b.y + s * (mc.y + f.by.y - a.y) - mc.y,
            ),
        })
    };
    if busy {
        // each roughly, on a few of the lines: only the two that come out best go on
        let (few, asked) = (some(&mine, 150), some(&theirs, 150));
        let put = |f: &Fit| -> Vec<Bit> {
            few.iter()
                .map(|b| Bit {
                    p: f.put(b.p),
                    ..*b
                })
                .collect()
        };
        let mut rough: Vec<(f64, Fit)> = starts
            .iter()
            .map(|start| {
                let mut f = *start;
                for _ in 0..5 {
                    let (_, pairs) = alike(&put(&f), &asked, 110.0, 3.0);
                    match step(f, &pairs) {
                        Some(next) => f = next,
                        None => break,
                    }
                }
                let as_it_was = alike(&put(start), &asked, REACH, 1.5 * loose).0;
                let after = alike(&put(&f), &asked, REACH, 1.5 * loose).0;
                if after > as_it_was {
                    (after, f)
                } else {
                    (as_it_was, *start)
                }
            })
            .collect();
        rough.sort_by(|a, b| b.0.total_cmp(&a.0));
        starts = rough.into_iter().take(2).map(|r| r.1).collect();
    }
    for start in starts {
        let mut f = start;
        // (as it was drawn, too)
        let here = alike(&put(&f), &theirs, REACH, loose).0;
        if here > best.0 {
            best = (here, f);
        }
        for (steps, reach, slack, last) in [
            (if busy { 0 } else { 7 }, 140.0, 5.0, false),
            (if busy { 4 } else { 7 }, 80.0, 2.0, false),
            (9, REACH, loose, true),
        ] {
            for _ in 0..steps {
                let moved = put(&f);
                let (here, pairs) = alike(&moved, &theirs, reach, slack);
                // (how good it is, always by the same measure)
                if last && here > best.0 {
                    best = (here, f);
                }
                match step(f, &pairs) {
                    Some(next) => f = next,
                    None => break,
                }
            }
        }
    }
    best.1
}

/// Each of `a`'s bits with the best of `b`'s for it: what it's worth, and which.
fn matched(a: &[Bit], b: &[Bit], r: &Rules) -> Vec<(f64, Option<Pt>)> {
    let near = Near::new(b, REACH);
    a.iter()
        .map(|x| {
            near.best(x.p, |y| {
                let d = dist(x.p, y.p);
                if d > REACH {
                    0.0
                } else {
                    r.worth(d) * same_way(x, y)
                }
            })
        })
        .collect()
}

/// A line drawn is one of the lines asked for, not two: where the nearest one to something
/// asked for is plainly another's (much nearer that), this one isn't there. (A leg left out
/// isn't there because the other leg is close by.)
fn borrowed(asked: &[Bit], m: &mut [(f64, Option<Pt>)], drawn: &[Bit], back: &[(f64, Option<Pt>)]) {
    let key = |p: Pt| ((p.x * 16.0).round() as i64, (p.y * 16.0).round() as i64);
    let own: std::collections::HashMap<(i64, i64), Pt> = drawn
        .iter()
        .zip(back)
        .filter_map(|(b, (_, to))| Some((key(b.p), (*to)?)))
        .collect();
    for (x, m) in asked.iter().zip(m) {
        let Some(at) = m.1 else { continue };
        let Some(its) = own.get(&key(at)) else {
            continue;
        };
        let (here, there) = (dist(x.p, at), dist(*its, at));
        if here > 7.0 && there < 0.5 * here && dist(x.p, *its) > 7.0 {
            m.0 *= 0.25;
        }
    }
}

/// What `a`'s bits are worth together, 0 to 1: by how much line, and as much by where on the
/// page (an eye's as much of a face as a stretch of jaw); with `parts`, a little by each part
/// of its own too (a fish without its eye has lost hardly any line).
fn together(a: &[Bit], m: &[(f64, Option<Pt>)], parts: bool) -> f64 {
    const CELL: f64 = 50.0;
    let mut cells: std::collections::HashMap<(i64, i64), (f64, f64, f64)> = Default::default();
    let (mut sum, mut all) = (0.0, 0.0);
    for (x, (v, _)) in a.iter().zip(m) {
        sum += v * x.weight;
        all += x.weight;
        let c = cells
            .entry(((x.p.x / CELL).floor() as i64, (x.p.y / CELL).floor() as i64))
            .or_default();
        c.0 += v * x.weight;
        c.1 += x.weight;
        c.2 += 1.0;
    }
    // (a cell just clipped by a line isn't a place of its own)
    let cells: Vec<f64> = cells
        .values()
        .filter(|c| c.2 >= 6.0)
        .map(|c| c.0 / c.1)
        .collect();
    let by_line = sum / f64::max(all, 1e-9);
    let by_place = if cells.is_empty() {
        by_line
    } else {
        cells.iter().sum::<f64>() / cells.len() as f64
    };
    let both = (by_line + by_place) / 2.0;
    if !parts {
        return both;
    }
    let mut each: std::collections::HashMap<u32, (f64, f64)> = Default::default();
    for (x, (v, _)) in a.iter().zip(m) {
        let p = each.entry(x.part).or_default();
        p.0 += v;
        p.1 += 1.0;
    }
    let each: Vec<f64> = each
        .values()
        .filter(|p| p.1 >= 10.0)
        .map(|p| p.0 / p.1)
        .collect();
    // (hundreds of bits and pieces, a photo's or hatching's, aren't parts)
    if each.len() < 2 || each.len() > 24 {
        return both;
    }
    0.8 * both + 0.2 * each.iter().sum::<f64>() / each.len() as f64
}

/// Solves `m` x = `v` (N small, symmetric; a little of the identity in it, so what nothing
/// says anything about stays 0).
fn solve<const N: usize>(mut m: [[f64; N]; N], mut v: [f64; N]) -> [f64; N] {
    for i in 0..N {
        let top = (i..N)
            .max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))
            .unwrap_or(i);
        m.swap(i, top);
        v.swap(i, top);
        if m[i][i].abs() < 1e-12 {
            return [0.0; N];
        }
        for k in i + 1..N {
            let f = m[k][i] / m[i][i];
            for c in i..N {
                m[k][c] -= f * m[i][c];
            }
            v[k] -= f * v[i];
        }
    }
    for i in (0..N).rev() {
        for c in i + 1..N {
            v[i] -= m[i][c] * v[c];
        }
        v[i] /= m[i][i];
    }
    v
}

/// What kind of mistakes: from each bit asked for and the drawn one it found, how the whole
/// is moved and stretched, then how each part still is. Only across a line can be told (along
/// it, the nearest bit's always right there), so that's all each is asked.
fn about(
    theirs: &[Bit],
    m: &[(f64, Option<Pt>)],
    moved: &[Bit],
    back: &[(f64, Option<Pt>)],
) -> About {
    let mut out = About::default();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for b in theirs {
        (x0, y0) = (x0.min(b.p.x), y0.min(b.p.y));
        (x1, y1) = (x1.max(b.p.x), y1.max(b.p.y));
    }
    let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let zone = |p: Pt| {
        let i = |v: f64, n: f64| ((v / n * 3.0).floor().clamp(0.0, 2.0)) as usize;
        i(p.y - y0, h) * 3 + i(p.x - x0, w)
    };
    let across = |b: &Bit| {
        let a = b.way.1.atan2(b.way.0) / 2.0;
        (-a.sin(), a.cos())
    };
    let c = pt((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (mut ms, mut vs) = ([[0.0; 4]; 4], [0.0; 4]);
    let all: f64 = theirs.iter().map(|b| b.weight).sum::<f64>().max(1e-9);
    for (b, (v, to)) in theirs.iter().zip(m) {
        let z = &mut out.zones[zone(b.p)];
        z.share += b.weight / all;
        let gone = *v < GONE;
        if gone {
            z.missing += b.weight / all;
            out.missing += b.weight / all;
        }
        let (Some(to), false) = (to, gone) else {
            continue;
        };
        let n = across(b);
        let d = n.0 * (to.x - b.p.x) + n.1 * (to.y - b.p.y);
        // (moved this way and that, stretched across and up)
        let row = [
            n.0,
            n.1,
            n.0 * (b.p.x - c.x) / (w / 2.0),
            n.1 * (b.p.y - c.y) / (h / 2.0),
        ];
        let k = b.weight * b.way.0.hypot(b.way.1).min(1.0);
        for i in 0..4 {
            for j in 0..4 {
                ms[i][j] += k * row[i] * row[j];
            }
            vs[i] += k * row[i] * d;
        }
    }
    for (i, row) in ms.iter_mut().enumerate() {
        row[i] += 0.02 * all;
    }
    let [mut bx, mut by, mut sx, mut sy] = solve(ms, vs);
    // (only if that's what's wrong: one part far out pulls the whole with it, and it's that
    // part that wants telling)
    let (mut before, mut after) = (0.0, 0.0);
    for (b, (v, to)) in theirs.iter().zip(m) {
        let (Some(to), true) = (to, *v >= GONE) else {
            continue;
        };
        let n = across(b);
        let d = n.0 * (to.x - b.p.x) + n.1 * (to.y - b.p.y);
        let whole = n.0 * (bx + sx * (b.p.x - c.x) / (w / 2.0))
            + n.1 * (by + sy * (b.p.y - c.y) / (h / 2.0));
        before += b.weight * d * d;
        after += b.weight * (d - whole).powi(2);
    }
    if after > 0.45 * before {
        (bx, by, sx, sy) = (0.0, 0.0, 0.0, 0.0);
    }
    out.by = (bx, by);
    (out.wide, out.tall) = (sx / (w / 2.0), sy / (h / 2.0));
    // each part, with that put right
    let mut parts = [([[0.0; 2]; 2], [0.0; 2]); 9];
    for (b, (v, to)) in theirs.iter().zip(m) {
        let (Some(to), true) = (to, *v >= GONE) else {
            continue;
        };
        let n = across(b);
        let whole = pt(
            bx + sx * (b.p.x - c.x) / (w / 2.0),
            by + sy * (b.p.y - c.y) / (h / 2.0),
        );
        let d = n.0 * (to.x - b.p.x - whole.x) + n.1 * (to.y - b.p.y - whole.y);
        let (ms, vs) = &mut parts[zone(b.p)];
        for (i, a) in [n.0, n.1].into_iter().enumerate() {
            for (j, b2) in [n.0, n.1].into_iter().enumerate() {
                ms[i][j] += b.weight * a * b2;
            }
            vs[i] += b.weight * a * d;
        }
    }
    for (z, (mut ms, vs)) in out.zones.iter_mut().zip(parts) {
        let own = (z.share - z.missing) * all;
        for (i, row) in ms.iter_mut().enumerate() {
            row[i] += 0.08 * own + 1e-6;
        }
        let [x, y] = solve(ms, vs);
        z.by = (x, y);
        z.missing /= z.share.max(1e-9);
    }
    let mut extra = [0.0f64; 9];
    for (b, (v, _)) in moved.iter().zip(back) {
        if *v < GONE / 2.0 {
            out.extra += 1.0 / moved.len() as f64;
            extra[zone(b.p)] += 1.0;
        }
    }
    out.extra_at = (0..9)
        .max_by(|a, b| extra[*a].total_cmp(&extra[*b]))
        .unwrap_or(4);
    out
}

/// Worth less than this, a line isn't there (or isn't that one).
const GONE: f64 = 0.2;

fn compare(mine: &[Bit], asked: &Asked, r: &Rules) -> Option<Lines> {
    if asked.bits.is_empty() {
        return None;
    }
    let show = |f: &Fit, gone: &[bool], theirs: &[Bit]| -> Vec<(Pt, bool)> {
        theirs
            .iter()
            .zip(gone.iter().chain(std::iter::repeat(&true)))
            .map(|(b, g)| (f.back(b.p), *g))
            .collect()
    };
    if mine.len() < 8 {
        return Some(Lines {
            there: 0.0,
            right: 0.0,
            off_px: REACH,
            fit: Fit::none(),
            score: 0.0,
            about: About {
                missing: 1.0,
                ..About::default()
            },
            shown: Shown {
                asked: show(&Fit::none(), &[], &some(&asked.bits, 2500)),
                ..Shown::default()
            },
        });
    }
    let fit = if r.by_eye {
        // (shading says where the darks are, not where the lines are)
        let outline: Vec<Bit> = match &asked.dark {
            Some(_) => {
                let close = Close::of(mine);
                mine.iter().filter(|b| !close.at(b.p)).copied().collect()
            }
            None => Vec::new(),
        };
        let by = if outline.len() * 5 > mine.len() || outline.len() > 400 {
            &outline[..]
        } else {
            mine
        };
        fitted(by, &asked.bits, r.loose, asked.allowed.is_some())
    } else {
        Fit::none()
    };
    let moved: Vec<Bit> = mine
        .iter()
        .map(|b| Bit {
            p: fit.put(b.p),
            ..*b
        })
        .collect();
    let (a, b) = (some(&moved, 4000), some(&asked.bits, 4000));
    let back = matched(
        &a,
        &some(asked.allowed.as_ref().unwrap_or(&asked.bits), 4000),
        r,
    );
    let mut back = back;
    let mut shading = 0.0;
    let mut shades = vec![false; a.len()];
    if let Some(dark) = &asked.dark {
        // (hatching where the picture's dark is shading it, not lines gone wrong: several lines
        // close together, where one or two are a drawing of something else)
        let close = Close::of(&moved);
        for ((x, m), s) in a.iter().zip(&mut back).zip(&mut shades) {
            if m.0 < 0.8 && close.at(x.p) && dark.at(x.p) {
                m.0 = 0.8;
                *s = true;
                shading += 1.0 / a.len() as f64;
            }
        }
    }
    let mut there_m = matched(&b, &a, r);
    if asked.allowed.is_none() {
        borrowed(&b, &mut there_m, &a, &back);
    }
    let (right, there) = (together(&a, &back, false), together(&b, &there_m, true));
    let (mut off, mut n) = (0.0, 0.0);
    for (x, (v, to)) in b.iter().zip(&there_m) {
        if let (Some(to), true) = (to, *v >= GONE) {
            off += dist(x.p, *to) * x.weight;
            n += x.weight;
        }
    }
    // (a line that's far off is often near some other one: what's half there is worth less
    // than half)
    let mut score = (2.0 * right * there / (right + there).max(1e-9)).powf(1.3);
    // half a drawing, however good, is half a drawing
    if there < right {
        score *= (there / right).sqrt();
    }
    // much more line than there's any use for isn't care, it's covering the page
    let room = asked.allowed.as_ref().map_or(asked.bits.len(), Vec::len) as f64;
    let more = mine.len() as f64 * (1.0 - shading) * fit.size / room;
    score *= (1.6 / more).min(1.0).powf(1.4);
    // lines all one way over a picture whose own go every way: hatching, not a drawing of it
    if asked.dark.is_some() {
        let own: Vec<Bit> = a
            .iter()
            .zip(&shades)
            .filter(|(_, s)| !**s)
            .map(|(b, _)| *b)
            .collect();
        let (own, its) = (one_way(&own), one_way(&asked.bits));
        score *= fade(own - its.max(0.45), 0.05, 0.4);
    }
    // (by eye the page is free, not the whole of it: a stamp in the corner isn't a drawing)
    if r.by_eye {
        score *= 0.8 + 0.2 * fade(fit.size.ln().abs(), 0.45, 1.1);
    }
    let gone: Vec<bool> = there_m.iter().map(|m| m.0 < GONE).collect();
    Some(Lines {
        there,
        right,
        off_px: if n > 0.0 { off / n } else { REACH },
        fit,
        score: score.clamp(0.0, 1.0),
        about: about(&b, &there_m, &a, &back),
        shown: Shown {
            drawn: a
                .iter()
                .zip(&back)
                .map(|(b, m)| (fit.back(b.p), m.0))
                .collect(),
            asked: show(&fit, &gone, &b),
            greys: Vec::new(),
        },
    })
}

/// A drawing against its answer (both grey, `w` × `h`, on white). None: nothing to compare.
pub fn lines(drawing: &[u8], answer: &[u8], w: usize, h: usize, r: &Rules) -> Option<Lines> {
    if w < 8 || h < 8 || drawing.len() != w * h || answer.len() != w * h {
        return None;
    }
    let (mine, theirs) = (read(drawing, w, h), read(answer, w, h));
    let asked = Asked {
        bits: theirs.bits,
        allowed: None,
        fill: theirs.fill,
        dark: None,
    };
    let mut out = compare(&mine.bits, &asked, r)?;
    // blacked in where nothing's asked to be: a scribble so thick it's a blot
    let blot = mine
        .fill
        .iter()
        .zip(&asked.fill)
        .filter(|(m, a)| **m && !**a)
        .count() as f64;
    let asked_px = asked.fill.iter().filter(|b| **b).count() as f64;
    out.score *= fade(blot / (0.06 * (w * h) as f64 + asked_px), 0.35, 1.6);
    // to be filled in: how much of the answer's shapes is
    let area = asked.fill.iter().filter(|b| **b).count();
    if r.filled && area > 0 {
        let mut on = 0usize;
        for y in 0..h {
            for x in 0..w {
                if asked.fill[y * w + x] {
                    let p = out.fit.back(pt(x as f64, y as f64));
                    let (u, v) = (p.x.round(), p.y.round());
                    on += usize::from(
                        u >= 0.0
                            && v >= 0.0
                            && (u as usize) < w
                            && (v as usize) < h
                            && drawing[v as usize * w + u as usize] < INK,
                    );
                }
            }
        }
        out.score *= 0.35 + 0.65 * fade(1.0 - on as f64 / area as f64, 0.12, 0.7);
    }
    Some(out)
}

/// A drawing (grey, `w` × `h`, on white) against lines given as points, in the same pixels.
pub fn from_lines(
    drawing: &[u8],
    w: usize,
    h: usize,
    asked: &[Vec<Pt>],
    r: &Rules,
) -> Option<Lines> {
    if w < 8 || h < 8 {
        return None;
    }
    let mut page = vec![255u8; w * h];
    for l in asked {
        for s in l.windows(2) {
            let n = (dist(s[0], s[1]) * 2.0).ceil().max(1.0) as usize;
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let x = s[0].x + (s[1].x - s[0].x) * t;
                let y = s[0].y + (s[1].y - s[0].y) * t;
                for v in (y - 1.0).round() as i64..=(y + 1.0).round() as i64 {
                    for u in (x - 1.0).round() as i64..=(x + 1.0).round() as i64 {
                        if (0..w as i64).contains(&u) && (0..h as i64).contains(&v) {
                            page[v as usize * w + u as usize] = 22;
                        }
                    }
                }
            }
        }
    }
    lines(drawing, &page, w, h, r)
}

/// A drawing of a real picture (grey, `w` × `h`, on white), against the picture's own lines.
/// `painted`: the drawing's own edges, when it's painted all over and has no lines to follow.
pub fn picture(
    drawing: &[u8],
    w: usize,
    h: usize,
    of: &grader::PictureLines,
    painted: Option<&grader::PictureLines>,
    r: &Rules,
) -> Option<Lines> {
    if w < 8 || h < 8 || drawing.len() != w * h {
        return None;
    }
    let k = of.scale as f64;
    let onto = |of: &grader::PictureLines, on: &[bool]| -> Vec<Bit> {
        let k = of.scale as f64;
        let mut b = bits_of(on, of.width, of.height, |i| {
            (of.strength[i] as f64).clamp(0.15, 1.0)
        });
        for b in &mut b {
            b.p = pt((b.p.x + 0.5) * k, (b.p.y + 0.5) * k);
        }
        b
    };
    let framed = |p: Pt| {
        let (x, y) = ((p.x / k) as usize, (p.y / k) as usize);
        x < of.width && y < of.height && of.frame[y * of.width + x]
    };
    let mut mine = match painted {
        Some(own) => onto(own, &own.main),
        None => read(drawing, w, h).bits,
    };
    mine.retain(|b| !framed(b.p));
    compare(
        &mine,
        &Asked {
            bits: onto(of, &of.main),
            allowed: Some(onto(of, &of.detail)),
            fill: Vec::new(),
            dark: Some(Dark {
                width: of.width,
                scale: k,
                tone: of.tone.clone(),
            }),
        },
        r,
    )
}

/// Hatching with all its lines the same width: how dark it looks is then how close they are,
/// not how thick the pen is.
pub fn even_lines(g: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut m: Vec<bool> = g.iter().map(|v| *v < INK).collect();
    if w < 3 || h < 3 || g.len() != w * h {
        return g.to_vec();
    }
    close(&mut m, w, h);
    thin(&mut m, w, h);
    let mut out = vec![255u8; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            if m[y * w + x] {
                for v in y - 1..=y + 1 {
                    for u in x - 1..=x + 1 {
                        out[v * w + u] = 22;
                    }
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tones {
    /// how far the greys are from the answer's, away from the edges, 0 to 1 of black
    pub off_grey: f64,
    /// how far off the edges between them are, px (None: the answer has none)
    pub off_px: Option<f64>,
    /// 0 to 1
    pub score: f64,
    /// how far off the answer's darkest and lightest greys are, of black (above 0: too light)
    pub darks: f64,
    pub lights: f64,
    pub shown: Shown,
}

/// A grey picture out of focus: each pixel the mean of the `r` px round it, twice.
fn soft(g: &[u8], w: usize, h: usize, r: usize) -> Vec<f64> {
    let mut v: Vec<f64> = g.iter().map(|v| *v as f64).collect();
    for _ in 0..2 {
        for across in [true, false] {
            let (n, m) = if across { (w, h) } else { (h, w) };
            let at = |i: usize, j: usize| if across { j * w + i } else { i * w + j };
            let mut out = vec![0.0; w * h];
            for j in 0..m {
                let mut sum = vec![0.0; n + 1];
                for i in 0..n {
                    sum[i + 1] = sum[i] + v[at(i, j)];
                }
                for i in 0..n {
                    let (a, b) = (i.saturating_sub(r), (i + r + 1).min(n));
                    out[at(i, j)] = (sum[b] - sum[a]) / (b - a) as f64;
                }
            }
            v = out;
        }
    }
    v
}

/// The drawing's lights and darks against the answer's. `focus`: how far out of focus both
/// are seen, px (hatching reads as the grey it makes). `rough`: a grey this far off is a near
/// miss, however light the answer (no two hatchings are the same). `edges`: how much where the shapes
/// are counts, beside how dark they are, 0 to 1.
pub fn tones(
    drawing: &[u8],
    answer: &[u8],
    w: usize,
    h: usize,
    focus: usize,
    rough: f64,
    edges: f64,
) -> Option<Tones> {
    if w < 8 || h < 8 || drawing.len() != w * h || answer.len() != w * h {
        return None;
    }
    let (d, a) = (soft(drawing, w, h, focus), soft(answer, w, h, focus));
    // the answer's own edges, seen a little sharper than the greys (hatching's patches have
    // edges, not each of its lines)
    let near = if focus > 11 { focus } else { 3 };
    let sharp = soft(answer, w, h, near);
    let steep = 6.6 / near as f64;
    let slope = |x: usize, y: usize| {
        let i = y * w + x;
        let gx = sharp[i + 1] - sharp[i - 1];
        let gy = sharp[i + w] - sharp[i - w];
        gx.hypot(gy) / 2.0
    };
    let mut edge = vec![false; w * h];
    let mut rise = 0.0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let s = slope(x, y);
            if s > steep {
                edge[y * w + x] = true;
                rise += s;
            }
        }
    }
    // (within reach of an edge: what's wrong there may be the edge's)
    let away: Vec<bool> = edge.iter().map(|e| !e).collect();
    let far = if rise > 0.0 {
        depth(&away, w, h)
    } else {
        vec![1e9; w * h]
    };
    let reach = 26.0 + near as f64;
    let (mut flat, mut nf, mut band) = (0.0, 0.0, 0.0);
    for i in 0..w * h {
        let e = (d[i] - a[i]).abs();
        if far[i] <= reach {
            band += e;
        }
        if far[i] > focus as f64 + 4.0 && (d[i] < 249.0 || a[i] < 249.0) {
            flat += e;
            nf += 1.0;
        }
    }
    let off_grey = flat / f64::max(nf, 1.0) / 255.0;
    // (as much wrong as an edge of that height moved so far would make; a grey that's off
    // near the edge is off beyond it too, and has been counted)
    let off_px = (rise > 400.0).then(|| {
        let n = (0..w * h)
            .filter(|i| far[*i] <= reach && a[*i] < 249.0)
            .count() as f64;
        ((band - off_grey * 255.0 * n).max(0.0)) / rise
    });
    // (against how dark the answer is: next to a light hatching, bare paper isn't far off)
    let (mut dark, mut nd) = (0.0, 0.0);
    for v in a.iter().filter(|v| **v < 249.0) {
        dark += 1.0 - v / 255.0;
        nd += 1.0;
    }
    let dark = dark / f64::max(nd, 1.0);
    let free = rough.max(0.012_f64.min(0.05 * dark));
    let wide = (0.3 * dark).clamp(0.012, 0.13).max(3.0 * rough);
    let grey = (-((off_grey - free).max(0.0) / wide)).exp();
    let place = off_px.map_or(1.0, worth);
    // the darkest third of its greys, and the lightest
    let mut greys: Vec<f64> = a.iter().copied().filter(|v| *v < 249.0).collect();
    greys.sort_unstable_by(f64::total_cmp);
    let at = |t: f64| {
        greys
            .get((greys.len() as f64 * t) as usize)
            .copied()
            .unwrap_or(0.0)
    };
    let (low, high) = (at(0.33), at(0.67));
    let mean = |of: &dyn Fn(f64) -> bool| {
        let (mut s, mut n) = (0.0, 0.0);
        for (d, a) in d.iter().zip(&a).filter(|(_, a)| of(**a)) {
            s += d - a;
            n += 1.0;
        }
        s / f64::max(n, 1.0) / 255.0
    };
    let cell = (Shown::CELL as usize).min(w).min(h);
    let mut off = Vec::new();
    for y in (0..h).step_by(cell) {
        for x in (0..w).step_by(cell) {
            let (mut s, mut n) = (0.0, 0.0);
            for v in y..(y + cell).min(h) {
                for u in x..(x + cell).min(w) {
                    s += d[v * w + u] - a[v * w + u];
                    n += 1.0;
                }
            }
            let v = s / n / 255.0;
            if v.abs() > 0.07 {
                let half = cell as f64 / 2.0;
                off.push((pt(x as f64 + half, y as f64 + half), v));
            }
        }
    }
    Some(Tones {
        off_grey,
        off_px,
        score: grey * place.powf(edges),
        darks: mean(&|v| v <= low),
        lights: mean(&|v| v >= high && v < 249.0),
        shown: Shown {
            greys: off,
            ..Shown::default()
        },
    })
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
        like(&draw(lines, 5.0), &house())
    }

    /// How alike, 0 to 100, drawn by eye.
    fn like(g: &[u8], asked: &[Vec<Pt>]) -> f64 {
        let r = Rules {
            by_eye: true,
            loose: 1.4,
            filled: false,
            slack: 0.0,
        };
        from_lines(g, W, H, asked, &r).map_or(0.0, |l| l.score * 100.0)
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
        let of = |l: &[Vec<Pt>], all: &[Vec<Pt>]| like(&draw(l, 5.0), all);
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
        let black = like(&vec![0; W * H], &house());
        assert_eq!(black, 0.0, "all ink");
        assert_eq!(like(&vec![255; W * H], &house()), 0.0);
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
            let of = |g: &[u8]| like(g, &house());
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
            .map(|t| like(&draw(&wobbly(6.0), *t), &house()))
            .collect();
        let (lo, hi) = (
            s.iter().copied().fold(100.0, f64::min),
            s.iter().copied().fold(0.0, f64::max),
        );
        assert!(hi - lo < 12.0, "{s:?}");
    }
}
