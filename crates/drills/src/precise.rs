//! The drills' measure: how many pixels off, on one scale for all of them.
//!
//! Every drill's score comes from distances on the paper (the 800 × 600 page the drills are
//! drawn on), through one curve ([`worth`]): a line 4 px from where it should be is worth the
//! same in a box, a face or a hand. Nothing's blurred, and nothing's forgiven that the drill
//! doesn't say is free:
//!
//! - **Lines** ([`lines`]): each bit of the answer finds the drawing's nearest bit going the
//!   same way, and each bit of the drawing the answer's. Both have to be good. Shapes that
//!   are filled in are followed round their edge.
//! - **By eye** (nothing marked on the canvas): where on the page, and how big, is free, or
//!   nearly. The proportions aren't.
//! - **Light and dark** ([`tones`]): how far the greys are from the answer's, and how far off
//!   each edge between them is, in pixels.

use crate::recall::{Bit, Near, close, dist, fade, middle, some, thin};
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

#[derive(Debug, Clone, Copy, PartialEq)]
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
    const R: i64 = 7;
    let mut bits = Vec::new();
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if !line[y as usize * w + x as usize] {
                continue;
            }
            let mut s = [0.0; 6];
            for v in (y - R).max(0)..=(y + R).min(h as i64 - 1) {
                for u in (x - R).max(0)..=(x + R).min(w as i64 - 1) {
                    if line[v as usize * w + u as usize] {
                        let (a, b) = ((u - x) as f64, (v - y) as f64);
                        for (s, v) in s.iter_mut().zip([1.0, a, b, a * a, b * b, a * b]) {
                            *s += v;
                        }
                    }
                }
            }
            let [n, sx, sy, xx, yy, xy] = s;
            let (xx, yy, xy) = (xx - sx * sx / n, yy - sy * sy / n, xy - sx * sy / n);
            let all = (xx + yy).max(1e-9);
            bits.push(Bit {
                p: pt(x as f64, y as f64),
                way: ((xx - yy) / all, 2.0 * xy / all),
                part: 0,
            });
        }
    }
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
fn fitted(mine: &[Bit], theirs: &[Bit], loose: f64) -> Fit {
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
    for start in [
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
    ] {
        let mut f = start;
        // (as it was drawn, too)
        let here = alike(&put(&f), &theirs, REACH, loose).0;
        if here > best.0 {
            best = (here, f);
        }
        for (steps, reach, slack, last) in [
            (7, 140.0, 5.0, false),
            (7, 80.0, 2.0, false),
            (9, REACH, loose, true),
        ] {
            for _ in 0..steps {
                let moved = put(&f);
                let (here, pairs) = alike(&moved, &theirs, reach, slack);
                // (how good it is, always by the same measure)
                if last && here > best.0 {
                    best = (here, f);
                }
                let n: f64 = pairs.iter().map(|p| p.2).sum();
                if n < 1e-6 {
                    break;
                }
                let mean = |v: &dyn Fn(&(Pt, Pt, f64)) -> f64| {
                    pairs.iter().map(|p| v(p) * p.2).sum::<f64>() / n
                };
                let a = pt(mean(&|p| p.0.x), mean(&|p| p.0.y));
                let b = pt(mean(&|p| p.1.x), mean(&|p| p.1.y));
                // (both ways alike: fitted one way, what doesn't match makes it ever smaller)
                let wide = mean(&|p| dist(p.1, b).powi(2));
                let k = (wide / mean(&|p| dist(p.0, a).powi(2)).max(1e-6)).sqrt();
                let size = (f.size * k.clamp(0.85, 1.18)).clamp(0.3, 3.0);
                let s = size / f.size;
                f = Fit {
                    middle: mc,
                    size,
                    by: pt(
                        b.x + s * (mc.x + f.by.x - a.x) - mc.x,
                        b.y + s * (mc.y + f.by.y - a.y) - mc.y,
                    ),
                };
            }
        }
    }
    best.1
}

/// How well `a`'s bits are found among `b`'s, 0 to 1 (half by how much line, half by where on
/// the page: an eye's as much of a face as a stretch of jaw), and how far off they are.
fn found(a: &[Bit], b: &[Bit], loose: f64) -> (f64, f64) {
    const CELL: f64 = 50.0;
    let near = Near::new(b, REACH);
    let mut cells: std::collections::HashMap<(i64, i64), (f64, f64)> = Default::default();
    let (mut sum, mut off, mut n) = (0.0, 0.0, 0.0);
    for x in a {
        let (v, to) = near.best(x.p, |y| {
            let d = dist(x.p, y.p);
            if d > REACH {
                0.0
            } else {
                worth(d / loose) * same_way(x, y)
            }
        });
        sum += v;
        if let Some(to) = to {
            off += dist(x.p, to);
            n += 1.0;
        }
        let c = cells
            .entry(((x.p.x / CELL).floor() as i64, (x.p.y / CELL).floor() as i64))
            .or_default();
        c.0 += v;
        c.1 += 1.0;
    }
    // (a cell just clipped by a line isn't a place of its own)
    let cells: Vec<f64> = cells
        .values()
        .filter(|c| c.1 >= 6.0)
        .map(|c| c.0 / c.1)
        .collect();
    let by_line = sum / a.len().max(1) as f64;
    let by_place = if cells.is_empty() {
        by_line
    } else {
        cells.iter().sum::<f64>() / cells.len() as f64
    };
    ((by_line + by_place) / 2.0, off / f64::max(n, 1.0))
}

/// A drawing against its answer (both grey, `w` × `h`, on white). None: nothing to compare.
pub fn lines(drawing: &[u8], answer: &[u8], w: usize, h: usize, r: &Rules) -> Option<Lines> {
    if w < 8 || h < 8 || drawing.len() != w * h || answer.len() != w * h {
        return None;
    }
    let (mine, theirs) = (read(drawing, w, h), read(answer, w, h));
    if theirs.bits.is_empty() {
        return None;
    }
    let none = Lines {
        there: 0.0,
        right: 0.0,
        off_px: REACH,
        fit: Fit::none(),
        score: 0.0,
    };
    if mine.bits.len() < 8 {
        return Some(none);
    }
    let fit = if r.by_eye {
        fitted(&mine.bits, &theirs.bits, r.loose)
    } else {
        Fit::none()
    };
    let moved: Vec<Bit> = mine
        .bits
        .iter()
        .map(|b| Bit {
            p: fit.put(b.p),
            ..*b
        })
        .collect();
    let (a, b) = (some(&moved, 4000), some(&theirs.bits, 4000));
    let (right, _) = found(&a, &b, r.loose);
    let (there, off_px) = found(&b, &a, r.loose);
    // (a line that's far off is often near some other one: what's half there is worth less
    // than half)
    let mut score = (2.0 * right * there / (right + there).max(1e-9)).powf(1.3);
    // much more line than there's any use for isn't care, it's covering the page
    let more = mine.bits.len() as f64 * fit.size / theirs.bits.len() as f64;
    score *= (1.6 / more).min(1.0).powf(1.4);
    // (by eye the page is free, not the whole of it: a stamp in the corner isn't a drawing)
    if r.by_eye {
        score *= 0.8 + 0.2 * fade(fit.size.ln().abs(), 0.45, 1.1);
    }
    // to be filled in: how much of the answer's shapes is
    let area = theirs.fill.iter().filter(|b| **b).count();
    if r.filled && area > 0 {
        let mut on = 0usize;
        for y in 0..h {
            for x in 0..w {
                if theirs.fill[y * w + x] {
                    let p = fit.back(pt(x as f64, y as f64));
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
        score *= 0.35 + 0.65 * fade(1.0 - on as f64 / area as f64, 0.12, 0.7);
    }
    Some(Lines {
        there,
        right,
        off_px,
        fit,
        score: score.clamp(0.0, 1.0),
    })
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tones {
    /// how far the greys are from the answer's, away from the edges, 0 to 1 of black
    pub off_grey: f64,
    /// how far off the edges between them are, px (None: the answer has none)
    pub off_px: Option<f64>,
    /// 0 to 1
    pub score: f64,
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
    Some(Tones {
        off_grey,
        off_px,
        score: grey * place.powf(edges),
    })
}
