//! A drawing as bits of line: where each is and which way it goes. What the scorer
//! ([`crate::precise`]) compares.

use crate::svg::{Pt, pt};

/// A bit of a line: where, the way it goes (doubled angle: either way along it; short: a
/// corner or a dot goes none in particular), and how much it counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bit {
    pub p: Pt,
    pub way: (f64, f64),
    pub weight: f64,
    /// which of the picture's parts it's of (lines that touch are one)
    pub part: u32,
}

pub(crate) fn dist(a: Pt, b: Pt) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

pub(crate) fn fade(v: f64, good: f64, bad: f64) -> f64 {
    (1.0 - (v - good) / (bad - good)).clamp(0.0, 1.0)
}

/// Small gaps closed: grown by one all round, then shrunk back.
pub(crate) fn close(m: &mut [bool], w: usize, h: usize) {
    let near = |m: &[bool], x: usize, y: usize, want: bool| {
        (y.saturating_sub(1)..=(y + 1).min(h - 1))
            .any(|v| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|u| m[v * w + u] == want))
    };
    let grown: Vec<bool> = (0..w * h).map(|i| near(m, i % w, i / w, true)).collect();
    for (i, v) in m.iter_mut().enumerate() {
        *v |= !near(&grown, i % w, i / w, false);
    }
}

/// Guo and Hall's thinning: the middle lines of what's drawn. (Zhang and Suen's, the usual
/// one, eats lines two pixels wide at 45° from end to end.)
pub(crate) fn thin(m: &mut [bool], w: usize, h: usize) {
    if w < 3 || h < 3 {
        return;
    }
    let mut off = Vec::new();
    loop {
        let mut gone = 0;
        for pass in 0..2 {
            off.clear();
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let i = y * w + x;
                    if !m[i] {
                        continue;
                    }
                    // (from above, clockwise)
                    let [n, ne, e, se, s, sw, west, nw] = [
                        m[i - w],
                        m[i - w + 1],
                        m[i + 1],
                        m[i + w + 1],
                        m[i + w],
                        m[i + w - 1],
                        m[i - 1],
                        m[i - w - 1],
                    ];
                    let turns = u8::from(!n && (ne || e))
                        + u8::from(!e && (se || s))
                        + u8::from(!s && (sw || west))
                        + u8::from(!west && (nw || n));
                    if turns != 1 {
                        continue;
                    }
                    let a = u8::from(nw || n)
                        + u8::from(ne || e)
                        + u8::from(se || s)
                        + u8::from(sw || west);
                    let b = u8::from(n || ne)
                        + u8::from(e || se)
                        + u8::from(s || sw)
                        + u8::from(west || nw);
                    let keep = if pass == 0 {
                        (s || sw || !nw) && west
                    } else {
                        (n || ne || !se) && e
                    };
                    if (2..=3).contains(&a.min(b)) && !keep {
                        off.push(i);
                    }
                }
            }
            gone += off.len();
            for &i in &off {
                m[i] = false;
            }
        }
        if gone == 0 {
            return;
        }
    }
}

/// Which part each of `on`'s pixels is of: those that touch, or nearly, share a number.
fn parts_of(on: &[bool], w: usize, h: usize) -> Vec<u32> {
    let mut out = vec![0u32; w * h];
    let mut n = 0;
    let mut next = Vec::new();
    for i in 0..w * h {
        if !on[i] || out[i] != 0 {
            continue;
        }
        n += 1;
        out[i] = n;
        next.push(i);
        while let Some(i) = next.pop() {
            let (x, y) = (i % w, i / w);
            for v in y.saturating_sub(2)..=(y + 2).min(h - 1) {
                for u in x.saturating_sub(2)..=(x + 2).min(w - 1) {
                    let k = v * w + u;
                    if on[k] && out[k] == 0 {
                        out[k] = n;
                        next.push(k);
                    }
                }
            }
        }
    }
    out
}

/// The bits of a picture's lines a pixel wide (`on`), each with the way the line goes there.
pub(crate) fn bits_of(on: &[bool], w: usize, h: usize, weight: impl Fn(usize) -> f64) -> Vec<Bit> {
    const R: i64 = 7;
    let parts = parts_of(on, w, h);
    let mut bits = Vec::new();
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let i = y as usize * w + x as usize;
            if !on[i] {
                continue;
            }
            let mut s = [0.0; 6];
            for v in (y - R).max(0)..=(y + R).min(h as i64 - 1) {
                for u in (x - R).max(0)..=(x + R).min(w as i64 - 1) {
                    if on[v as usize * w + u as usize] {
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
                weight: weight(i),
                part: parts[i],
            });
        }
    }
    bits
}

/// `most` of the bits at most, from all over. (Every other one, read row by row, can be all of
/// one line and none of the one beside it.)
pub(crate) fn some(b: &[Bit], most: usize) -> Vec<Bit> {
    let n = b.len();
    if n <= most {
        return b.to_vec();
    }
    // (a step that shares nothing with `n` meets each once, in no order to speak of)
    let part = |mut a: usize, mut b: usize| {
        while b > 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let mut step = (n as f64 * 0.618_034) as usize | 1;
    while part(step, n) != 1 {
        step += 1;
    }
    (0..most).map(|i| b[i * step % n]).collect()
}

pub(crate) fn middle(b: &[Bit]) -> (Pt, f64) {
    let n = b.len().max(1) as f64;
    let c = pt(
        b.iter().map(|b| b.p.x).sum::<f64>() / n,
        b.iter().map(|b| b.p.y).sum::<f64>() / n,
    );
    let r = (b.iter().map(|b| dist(b.p, c).powi(2)).sum::<f64>() / n).sqrt();
    (c, r)
}

/// Bits by where they are, to find the near ones quickly.
pub(crate) struct Near<'a> {
    bits: &'a [Bit],
    cell: f64,
    at: std::collections::HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Near<'a> {
    pub fn new(bits: &'a [Bit], reach: f64) -> Near<'a> {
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
    pub fn best(&self, p: Pt, worth: impl Fn(&Bit) -> f64) -> (f64, Option<Pt>) {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Two lines side by side, a bit of each on every row: a sample has as much of both.
    #[test]
    fn a_sample_is_from_every_line() {
        let b: Vec<Bit> = (0..2000)
            .map(|i| Bit {
                p: pt((i % 2) as f64 * 100.0, (i / 2) as f64),
                way: (0.0, 1.0),
                weight: (i % 2) as f64,
                part: 0,
            })
            .collect();
        for most in [500, 667, 1000, 1999, 5000] {
            let s = some(&b, most);
            assert_eq!(s.len(), most.min(2000));
            let one = s.iter().filter(|b| b.weight == 1.0).count() as f64 / s.len() as f64;
            assert!((0.45..0.55).contains(&one), "{most}: {one}");
            let top = s.iter().filter(|b| b.p.y < 500.0).count() as f64 / s.len() as f64;
            assert!((0.45..0.55).contains(&top), "{most}: {top}");
        }
    }

    /// Whatever its angle and width, a line's middle is there from end to end, and thin.
    #[test]
    fn thinning_keeps_every_line() {
        for deg in (0..180).step_by(3) {
            for wide in [1.0, 2.0, 2.8, 3.4, 5.0, 9.0] {
                let (s, c) = (deg as f64).to_radians().sin_cos();
                let mut m = vec![false; 200 * 200];
                for (i, v) in m.iter_mut().enumerate() {
                    let (x, y) = ((i % 200) as f64 - 99.6, (i / 200) as f64 - 99.6);
                    *v = (x * s - y * c).abs() <= wide / 2.0 + 0.2 && (x * c + y * s).abs() <= 70.0;
                }
                thin(&mut m, 200, 200);
                let on: Vec<(f64, f64)> = (0..200 * 200)
                    .filter(|i| m[*i])
                    .map(|i| ((i % 200) as f64 - 99.6, (i / 200) as f64 - 99.6))
                    .collect();
                for k in -12..=12 {
                    let at = k as f64 * 5.0;
                    let near = on.iter().any(|(x, y)| (x - at * c).hypot(y - at * s) < 3.0);
                    assert!(near, "{deg}° {wide} wide: nothing at {at}");
                }
                assert!(on.len() < 230, "{deg}° {wide} wide: {} left", on.len());
            }
        }
    }
}
