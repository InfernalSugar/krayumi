//! Scoring drawn edges and curves (squares, boxes, circles, flowing curves): each line of the
//! answer is followed, and the ink found beside it says how far off it is, how much it
//! wobbles, whether it reaches its ends and whether it's there at all. Read from the
//! picture, not the strokes, so it doesn't matter which tool drew it, or what was rubbed out.
//!
//! The grader's own comparison (blurred outlines, shapes, tones) can't see any of that: a
//! shaky box with open corners looks much like a clean one to it.

use crate::svg::{Pt, pt};

/// Darker than this is ink (a light pencil line counts, a smudge doesn't).
const INK: u8 = 232;
/// A turn sharper than this between two pieces of an outline is a corner: two edges.
const CORNER_DEG: f64 = 28.0;
/// A gap in a line's ink no wider than this is the paper's grain, px.
const HOLE: f64 = 2.5;

fn dist(a: Pt, b: Pt) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// At or below `good` 1, at or beyond `bad` 0, straight between.
fn fade(v: f64, good: f64, bad: f64) -> f64 {
    (1.0 - (v - good) / (bad - good)).clamp(0.0, 1.0)
}

/// How the drawing's lines came out, 0–1 each, 1 best.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EdgeMetrics {
    /// near where the lines should be
    pub accuracy: f64,
    /// smooth, not shaky
    pub steadiness: f64,
    /// reaching their ends (1 for closed curves)
    pub ends: f64,
    /// how much of the lines is there
    pub coverage: f64,
    /// ink that belongs to no line, 0 (none) to 1
    pub extra: f64,
    /// how much of the lines was gone over more than once, 0 to 1 (searching for the line)
    pub doubled: f64,
    /// the average gap from the lines, px
    pub off_px: f64,
    pub score: f64,
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let from = tag.find(&key)? + key.len();
    tag[from..].split('"').next()
}

fn num(tag: &str, name: &str) -> Option<f64> {
    attr(tag, name)?.parse().ok()
}

/// A circle's arc from `a` to `b` (SVG's `A`), as points after `a`.
fn arc(a: Pt, b: Pt, r: f64, large: bool, sweep: bool) -> Vec<Pt> {
    let half = dist(a, b) / 2.0;
    let r = r.max(half).max(1e-6);
    let up = (r * r - half * half).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let d = dist(a, b).max(1e-9);
    let c = pt(
        (a.x + b.x) / 2.0 - (b.y - a.y) / d * up,
        (a.y + b.y) / 2.0 + (b.x - a.x) / d * up,
    );
    let from = (a.y - c.y).atan2(a.x - c.x);
    let mut turn = (b.y - c.y).atan2(b.x - c.x) - from;
    let whole = std::f64::consts::TAU;
    if sweep && turn < 0.0 {
        turn += whole;
    } else if !sweep && turn > 0.0 {
        turn -= whole;
    }
    (1..=32)
        .map(|k| {
            let t = from + turn * k as f64 / 32.0;
            pt(c.x + r * t.cos(), c.y + r * t.sin())
        })
        .collect()
}

/// An SVG path's points: M, L, C, Q and A (as pieces) and Z, absolute, as the targets write
/// them.
fn path_points(d: &str) -> Vec<Vec<Pt>> {
    let mut out: Vec<Vec<Pt>> = Vec::new();
    let mut nums: Vec<f64> = Vec::new();
    let mut cmd = ' ';
    let flush = |cmd: char, nums: &mut Vec<f64>, out: &mut Vec<Vec<Pt>>| {
        if cmd == 'A' {
            // (rx ry turn large sweep x y; circles', the only ones there are)
            for c in nums.as_chunks::<7>().0 {
                if let Some(l) = out.last_mut()
                    && let Some(&from) = l.last()
                {
                    l.extend(arc(from, pt(c[5], c[6]), c[0], c[3] != 0.0, c[4] != 0.0));
                }
            }
            nums.clear();
            return;
        }
        let p: Vec<Pt> = nums
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| pt(c[0], c[1]))
            .collect();
        nums.clear();
        match cmd {
            'M' => out.push(p),
            'L' => {
                if let Some(l) = out.last_mut() {
                    l.extend(p);
                }
            }
            'C' => {
                if let Some(l) = out.last_mut() {
                    for c in p.as_chunks::<3>().0 {
                        let a = *l.last().unwrap_or(&c[0]);
                        for k in 1..=16 {
                            let t = k as f64 / 16.0;
                            let u = 1.0 - t;
                            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                            l.push(pt(
                                w[0] * a.x + w[1] * c[0].x + w[2] * c[1].x + w[3] * c[2].x,
                                w[0] * a.y + w[1] * c[0].y + w[2] * c[1].y + w[3] * c[2].y,
                            ));
                        }
                    }
                }
            }
            'Q' => {
                if let Some(l) = out.last_mut() {
                    for c in p.as_chunks::<2>().0 {
                        let a = *l.last().unwrap_or(&c[0]);
                        for k in 1..=16 {
                            let t = k as f64 / 16.0;
                            let u = 1.0 - t;
                            let w = [u * u, 2.0 * u * t, t * t];
                            l.push(pt(
                                w[0] * a.x + w[1] * c[0].x + w[2] * c[1].x,
                                w[0] * a.y + w[1] * c[0].y + w[2] * c[1].y,
                            ));
                        }
                    }
                }
            }
            'Z' => {
                if let Some(l) = out.last_mut()
                    && let Some(&first) = l.first()
                {
                    l.push(first);
                }
            }
            _ => {}
        }
    };
    let spaced: String = d
        .chars()
        .flat_map(|c| {
            if c.is_ascii_alphabetic() && c != 'e' {
                vec![' ', c, ' ']
            } else if c == ',' {
                vec![' ']
            } else {
                vec![c]
            }
        })
        .collect();
    for w in spaced.split_whitespace() {
        match w.parse::<f64>() {
            Ok(v) => nums.push(v),
            Err(_) => {
                flush(cmd, &mut nums, &mut out);
                cmd = w.chars().next().unwrap_or(' ');
            }
        }
    }
    flush(cmd, &mut nums, &mut out);
    out.retain(|p| p.len() > 1);
    out
}

/// The lines an answer's SVG draws (its strokes; filled shapes aren't lines), cut at their
/// corners.
pub fn lines_of(svg: &str) -> Vec<Vec<Pt>> {
    let mut raw: Vec<Vec<Pt>> = Vec::new();
    for tag in svg.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or("");
        if attr(tag, "stroke").is_none_or(|s| s == "none") {
            continue;
        }
        let kind = tag.split_whitespace().next().unwrap_or("");
        match kind {
            "line" => {
                if let (Some(a), Some(b), Some(c), Some(d)) = (
                    num(tag, "x1"),
                    num(tag, "y1"),
                    num(tag, "x2"),
                    num(tag, "y2"),
                ) {
                    raw.push(vec![pt(a, b), pt(c, d)]);
                }
            }
            "rect" => {
                if let (Some(x), Some(y), Some(w), Some(h)) = (
                    num(tag, "x"),
                    num(tag, "y"),
                    num(tag, "width"),
                    num(tag, "height"),
                ) {
                    raw.push(vec![
                        pt(x, y),
                        pt(x + w, y),
                        pt(x + w, y + h),
                        pt(x, y + h),
                        pt(x, y),
                    ]);
                }
            }
            "circle" | "ellipse" => {
                let (Some(x), Some(y)) = (num(tag, "cx"), num(tag, "cy")) else {
                    continue;
                };
                let (Some(rx), Some(ry)) = (
                    num(tag, "rx").or_else(|| num(tag, "r")),
                    num(tag, "ry").or_else(|| num(tag, "r")),
                ) else {
                    continue;
                };
                let turn = attr(tag, "transform")
                    .and_then(|t| t.strip_prefix("rotate("))
                    .and_then(|t| t.split_whitespace().next())
                    .and_then(|t| t.parse::<f64>().ok())
                    .unwrap_or(0.0)
                    .to_radians();
                raw.push(
                    (0..=96)
                        .map(|i| {
                            let a = i as f64 / 96.0 * std::f64::consts::TAU;
                            let (u, v) = (rx * a.cos(), ry * a.sin());
                            pt(
                                x + u * turn.cos() - v * turn.sin(),
                                y + u * turn.sin() + v * turn.cos(),
                            )
                        })
                        .collect(),
                );
            }
            "path" => raw.extend(path_points(attr(tag, "d").unwrap_or(""))),
            _ => {}
        }
    }
    // at a corner, one line ends and another starts
    let mut out = Vec::new();
    for l in raw {
        let mut from = 0;
        for i in 1..l.len() - 1 {
            let (a, b) = (
                (l[i].y - l[i - 1].y).atan2(l[i].x - l[i - 1].x),
                (l[i + 1].y - l[i].y).atan2(l[i + 1].x - l[i].x),
            );
            let mut d = (b - a).to_degrees().abs() % 360.0;
            if d > 180.0 {
                d = 360.0 - d;
            }
            if d > CORNER_DEG {
                out.push(l[from..=i].to_vec());
                from = i;
            }
        }
        out.push(l[from..].to_vec());
    }
    out.retain(|l| l.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() >= 12.0);
    out
}

/// Points along a line every `step` px or so, each with the direction there.
fn along(l: &[Pt], step: f64) -> Vec<(Pt, Pt)> {
    let total: f64 = l.windows(2).map(|w| dist(w[0], w[1])).sum();
    let n = (total / step).ceil().max(1.0) as usize;
    let mut out = Vec::with_capacity(n + 1);
    let (mut i, mut done) = (0, 0.0);
    for k in 0..=n {
        let at = total * k as f64 / n as f64;
        while i + 2 < l.len() && done + dist(l[i], l[i + 1]) < at {
            done += dist(l[i], l[i + 1]);
            i += 1;
        }
        let len = dist(l[i], l[i + 1]).max(1e-9);
        let t = ((at - done) / len).clamp(0.0, 1.0);
        let d = pt((l[i + 1].x - l[i].x) / len, (l[i + 1].y - l[i].y) / len);
        out.push((
            pt(
                l[i].x + (l[i + 1].x - l[i].x) * t,
                l[i].y + (l[i + 1].y - l[i].y) * t,
            ),
            d,
        ));
    }
    out
}

/// Scores a grey drawing (`w` × `h`, white paper) against the lines it should have. `marked`:
/// the canvas shows where they go (their corners, points on them), so where they are counts
/// in full; otherwise the drawing is by eye, and half as far again off is as good.
pub fn measure(
    drawing: &[u8],
    w: usize,
    h: usize,
    lines: &[Vec<Pt>],
    marked: bool,
) -> Option<EdgeMetrics> {
    if lines.is_empty() || drawing.len() != w * h {
        return None;
    }
    let loose = if marked { 1.0 } else { 1.5 };
    let ink = |x: f64, y: f64| {
        let (x, y) = (x.round(), y.round());
        x >= 0.0
            && y >= 0.0
            && (x as usize) < w
            && (y as usize) < h
            && drawing[y as usize * w + x as usize] < INK
    };
    const STEP: f64 = 3.0;
    let mut sum = EdgeMetrics::default();
    let mut weight = 0.0;
    // (which ink belongs to a line: everything within reach of one)
    let mut near = vec![false; w * h];
    // (where each line itself runs: another one's ink isn't this one drawn twice)
    let mut owner = vec![0u64; w * h];
    for (k, l) in lines.iter().enumerate() {
        let r = 7i64;
        for (p, _) in along(l, STEP) {
            let (cx, cy) = (p.x.round() as i64, p.y.round() as i64);
            for y in (cy - r).max(0)..=(cy + r).min(h as i64 - 1) {
                for x in (cx - r).max(0)..=(cx + r).min(w as i64 - 1) {
                    owner[y as usize * w + x as usize] |= 1 << (k % 64);
                }
            }
        }
    }
    for (k, l) in lines.iter().enumerate() {
        let mine = 1u64 << (k % 64);
        let pts = along(l, STEP);
        let len: f64 = l.windows(2).map(|p| dist(p[0], p[1])).sum();
        let closed = dist(l[0], l[l.len() - 1]) < 1.0;
        let reach = (len * 0.12).clamp(14.0, 34.0) * loose;
        // the ink nearest each point, straight across the line: its middle's distance
        let mut off: Vec<Option<f64>> = Vec::with_capacity(pts.len());
        let mut twice: Vec<bool> = Vec::with_capacity(pts.len());
        for &(p, d) in &pts {
            let n = pt(-d.y, d.x);
            // the ink met straight across, as runs: (from, to, its weight, weight × place). A
            // pencil's grain leaves holes in a line: a run goes on over a small one, and its
            // middle is where most of the ink is, not halfway between its edges
            let mut runs: Vec<[f64; 4]> = Vec::new();
            let mut s = -reach;
            while s <= reach {
                let (x, y) = (p.x + n.x * s, p.y + n.y * s);
                if ink(x, y) {
                    let v = drawing[y.round() as usize * w + x.round() as usize] as f64;
                    let dark = (255.0 - v).max(1.0);
                    match runs.last_mut() {
                        Some(r) if s - r[1] <= HOLE => {
                            r[1] = s;
                            r[2] += dark;
                            r[3] += dark * s;
                        }
                        _ => runs.push([s, s, dark, dark * s]),
                    }
                }
                s += 0.5;
            }
            let mut best: Option<f64> = None;
            let mut others = 0;
            for r in &runs {
                let mid = r[3] / r[2];
                let (x, y) = (p.x + n.x * mid, p.y + n.y * mid);
                let i = y.round().max(0.0) as usize * w + x.round().max(0.0) as usize;
                if owner.get(i).is_none_or(|o| o & !mine == 0) {
                    others += 1;
                }
                if best.is_none_or(|b| mid.abs() < b.abs()) {
                    best = Some(mid);
                }
            }
            off.push(best);
            twice.push(others > 1);
            let r = reach.min(18.0 * loose) as i64;
            let (cx, cy) = (p.x.round() as i64, p.y.round() as i64);
            for y in (cy - r).max(0)..=(cy + r).min(h as i64 - 1) {
                for x in (cx - r).max(0)..=(cx + r).min(w as i64 - 1) {
                    if (x - cx).pow(2) + (y - cy).pow(2) <= r * r {
                        near[y as usize * w + x as usize] = true;
                    }
                }
            }
        }
        // (the grain again: each point's middle with its neighbours', about 9 px of line, so
        // what's left is the hand's)
        let off: Vec<Option<f64>> = (0..off.len())
            .map(|i| {
                off[i]?;
                let near: Vec<f64> = off[i.saturating_sub(1)..(i + 2).min(off.len())]
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                Some(near.iter().sum::<f64>() / near.len() as f64)
            })
            .collect();
        // (near an open line's ends, the lines it meets are in the way)
        let skip = if closed {
            0
        } else {
            ((10.0f64.max(len * 0.06)) / STEP) as usize
        };
        let inner = &off[skip.min(off.len() / 3)..off.len() - skip.min(off.len() / 3)];
        let cut = skip.min(off.len() / 3);
        let doubled = twice[cut..twice.len() - cut].iter().filter(|v| **v).count() as f64
            / inner.len().max(1) as f64;
        let found: Vec<f64> = inner.iter().flatten().copied().collect();
        let coverage = found.len() as f64 / inner.len().max(1) as f64;
        let off_px = if found.is_empty() {
            reach
        } else {
            found.iter().map(|v| v.abs()).sum::<f64>() / found.len() as f64
        };
        let accuracy = fade(
            off_px,
            (len * 0.008).clamp(1.2, 2.5) * loose,
            (len * 0.04).clamp(6.0, 10.0) * loose,
        );
        // how the gap changes along the line, over about 18 px: a steady line, straight but
        // leaning, changes evenly; a shaky one back and forth
        const SPAN: usize = 6;
        let slopes: Vec<f64> = inner
            .windows(SPAN + 1)
            .filter_map(|v| {
                let d = (v[SPAN]? - v[0]?) / (SPAN as f64 * STEP);
                // (a jump is another line's ink, or a gap: not a wobble)
                (d.abs() < 1.2).then_some(d)
            })
            .collect();
        let mean = slopes.iter().sum::<f64>() / slopes.len().max(1) as f64;
        let shake = (slopes.iter().map(|d| (d - mean).powi(2)).sum::<f64>()
            / slopes.len().max(1) as f64)
            .sqrt();
        let steadiness = if slopes.is_empty() {
            0.0
        } else {
            fade(shake, 0.025, 0.14)
        };
        let ends = if closed {
            1.0
        } else {
            let far = (len * 0.12).clamp(12.0, 24.0) * loose;
            let gap = |p: Pt| {
                let r = far as i64;
                let mut best = far;
                for dy in -r..=r {
                    for dx in -r..=r {
                        let d = ((dx * dx + dy * dy) as f64).sqrt();
                        if d < best && ink(p.x + dx as f64, p.y + dy as f64) {
                            best = d;
                        }
                    }
                }
                fade(best, 2.5 * loose, far)
            };
            (gap(l[0]) + gap(l[l.len() - 1])) / 2.0
        };
        weight += len;
        sum.accuracy += len * accuracy;
        sum.steadiness += len * steadiness;
        sum.ends += len * ends;
        sum.coverage += len * coverage;
        sum.doubled += len * doubled;
        sum.off_px += len * off_px;
        let once = 1.0 - 0.45 * fade(1.0 - doubled, 0.1, 0.9);
        // (a closed curve has no ends to reach: nothing given for them)
        let drawn = if closed {
            0.55 * accuracy + 0.45 * steadiness
        } else {
            0.45 * accuracy + 0.35 * steadiness + 0.2 * ends
        };
        sum.score += len * coverage.powf(1.5) * drawn * once;
    }
    let (mut all, mut stray) = (0usize, 0usize);
    for (v, n) in drawing.iter().zip(&near) {
        if *v < INK {
            all += 1;
            stray += usize::from(!n);
        }
    }
    let extra = stray as f64 / all.max(1) as f64;
    Some(EdgeMetrics {
        accuracy: sum.accuracy / weight,
        steadiness: sum.steadiness / weight,
        ends: sum.ends / weight,
        coverage: sum.coverage / weight,
        off_px: sum.off_px / weight,
        doubled: sum.doubled / weight,
        extra,
        // (a little stray ink is a slip; half the drawing somewhere else isn't the drawing)
        score: sum.score / weight * fade(extra, 0.05, 0.6),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every curve the targets use is followed, not skipped.
    #[test]
    fn paths_are_read_with_their_curves() {
        let on = |d: &str| {
            let svg = format!(r##"<path d="{d}" fill="none" stroke="#111"/>"##);
            let l = lines_of(&svg);
            let all: Vec<Pt> = l.into_iter().flatten().collect();
            move |x: f64, y: f64| all.iter().map(|p| dist(*p, pt(x, y))).fold(1e9, f64::min)
        };
        let q = on("M0 0 Q50 100 100 0 L200 0");
        assert!(q(50.0, 50.0) < 3.0 && q(200.0, 0.0) < 1.0);
        // half a circle, each way round
        let a = on("M0 0 A50 50 0 0 1 100 0");
        assert!(a(50.0, -50.0) < 3.0, "{}", a(50.0, -50.0));
        let a = on("M0 0 A50 50 0 0 0 100 0");
        assert!(a(50.0, 50.0) < 3.0, "{}", a(50.0, 50.0));
        // three quarters of one
        let a = on("M0 0 A50 50 0 1 1 50 50");
        assert!(a(50.0, -50.0) < 3.0 && a(100.0, 0.0) < 3.0);
    }
}
