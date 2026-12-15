//! Colorize mask (Krita's): flat colours for a whole line drawing from a few rough
//! strokes of colour ("hints"). Each region of the drawing is flooded from the nearest
//! hint; line gaps narrower than the set width don't let colour through.
//!
//! How: every pixel gets a height, high on the lines and rising near them (within the gap
//! width, so a narrow opening between two lines is a ridge); the hints are flooded out
//! together, always through the lowest pixel next to any flood first (a priority flood, as
//! a watershed). A region fills from its own hint before any colour climbs over a ridge
//! into it, and a region with no hint takes its colour from whichever flood reaches it
//! over the lowest ridge. Written from the general descriptions of watershed and
//! LazyBrush-style flatting, not from any other program's code.
//!
//! Pictures are straight-alpha sRGB RGBA8, canvas size, row by row.

/// A hint in this colour means "nothing here" (the background stays clear): Krita's
/// transparent key. The apps paint it with their Background hint.
pub const BACKGROUND_HINT: [u8; 3] = [255, 0, 255];

/// Hints count where at least this opaque (soft brush edges don't each make a hint).
const HINT_ALPHA: u8 = 128;

/// A line pixel's height: alpha × darkness (0–255), so dark lines on clear or on white
/// paper both stop colour, and pale ones little.
fn ink(p: &[u8]) -> u8 {
    let l = (2126 * p[0] as u32 + 7152 * p[1] as u32 + 722 * p[2] as u32) / 10000;
    ((p[3] as u32 * (255 - l)) / 255) as u8
}

/// The heights: lines high, and near them a ridge as tall as `gap` is wide, falling off
/// with the distance from the nearest line (so an opening narrower than `gap` stays a
/// ridge, and the middle of a region is low).
fn heights(lines: &[u8], w: usize, h: usize, gap: f32) -> Vec<u8> {
    let n = w * h;
    let ink: Vec<u8> = lines.as_chunks::<4>().0.iter().map(|p| ink(p)).collect();
    if gap < 1.0 {
        return ink;
    }
    // distance to the nearest line pixel (two-pass 3-4 chamfer, ×3)
    const FAR: u32 = u32::MAX / 4;
    let mut d: Vec<u32> = ink.iter().map(|&v| if v >= 96 { 0 } else { FAR }).collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + 3);
            }
            if y > 0 {
                v = v.min(d[i - w] + 3);
                if x > 0 {
                    v = v.min(d[i - w - 1] + 4);
                }
                if x + 1 < w {
                    v = v.min(d[i - w + 1] + 4);
                }
            }
            d[i] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = d[i];
            if x + 1 < w {
                v = v.min(d[i + 1] + 3);
            }
            if y + 1 < h {
                v = v.min(d[i + w] + 3);
                if x + 1 < w {
                    v = v.min(d[i + w + 1] + 4);
                }
                if x > 0 {
                    v = v.min(d[i + w - 1] + 4);
                }
            }
            d[i] = v;
        }
    }
    // a gap of width `gap` has its middle `gap / 2` from both sides
    let reach = (gap / 2.0 + 1.0) * 3.0;
    (0..n)
        .map(|i| {
            let near = 1.0 - d[i] as f32 / reach;
            let ridge = if near > 0.0 {
                (60.0 + 140.0 * near) as u8
            } else {
                // (gently down to the region's middle, so floods meet in the middle of an
                // open space and not wherever they happen to start)
                (40.0 * (reach / d[i].max(1) as f32).min(1.0)) as u8
            };
            ink[i].max(ridge)
        })
        .collect()
}

/// Flood the hints over the heights: each pixel gets a hint's number (1-based; 0: none
/// reached it). `seeds` holds a number per pixel, 0 where there's no hint.
fn flood(height: &[u8], seeds: &[u32], w: usize, h: usize) -> Vec<u32> {
    let mut label = seeds.to_vec();
    // one queue per height (a pixel joins the queue of max(its height, the level it was
    // reached at): the floods rise together, so colour only spills over a ridge once
    // the level is that high everywhere, and the lower side of it is already taken)
    let mut queues: Vec<Vec<u32>> = vec![Vec::new(); 256];
    for (i, &l) in label.iter().enumerate() {
        if l != 0 {
            queues[height[i] as usize].push(i as u32);
        }
    }
    let mut level = 0usize;
    while level < 256 {
        let Some(i) = queues[level].pop() else {
            level += 1;
            continue;
        };
        let i = i as usize;
        let (x, y) = (i % w, i / w);
        let l = label[i];
        let visit = |j: usize, label: &mut Vec<u32>, queues: &mut Vec<Vec<u32>>| {
            if label[j] == 0 {
                label[j] = l;
                let q = (height[j] as usize).max(level);
                queues[q].push(j as u32);
            }
        };
        if x > 0 {
            visit(i - 1, &mut label, &mut queues);
        }
        if x + 1 < w {
            visit(i + 1, &mut label, &mut queues);
        }
        if y > 0 {
            visit(i - w, &mut label, &mut queues);
        }
        if y + 1 < h {
            visit(i + w, &mut label, &mut queues);
        }
    }
    label
}

/// The hints' colours and a number per pixel (0: no hint there). Background hints get
/// a colour with alpha 0.
fn seeds_of(hints: &[u8]) -> (Vec<[u8; 4]>, Vec<u32>) {
    let mut colours: Vec<[u8; 4]> = Vec::new();
    let mut index = std::collections::HashMap::new();
    let seeds = hints
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            if p[3] < HINT_ALPHA {
                return 0;
            }
            let rgb = [p[0], p[1], p[2]];
            *index.entry(rgb).or_insert_with(|| {
                colours.push(if rgb == BACKGROUND_HINT {
                    [0, 0, 0, 0]
                } else {
                    [rgb[0], rgb[1], rgb[2], 255]
                });
                colours.len() as u32
            })
        })
        .collect();
    (colours, seeds)
}

/// Flats for the line drawing `lines` from the colour `hints` (each RGBA8, `w` × `h`):
/// every region the colour of the hint that floods it, under the lines too (no white
/// halo), background hints and unreached parts clear. Gaps in the lines up to `gap` px
/// wide hold the colour back.
pub fn colorize(lines: &[u8], hints: &[u8], w: u32, h: u32, gap: f32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    if lines.len() != w * h * 4 || hints.len() != w * h * 4 {
        return vec![0; w * h * 4];
    }
    let (colours, seeds) = seeds_of(hints);
    if colours.is_empty() {
        return vec![0; w * h * 4];
    }
    let height = heights(lines, w, h, gap);
    let label = flood(&height, &seeds, w, h);
    label
        .iter()
        .flat_map(|&l| {
            if l == 0 {
                [0; 4]
            } else {
                colours[l as usize - 1]
            }
        })
        .collect()
}

/// The regions of a line drawing (gaps up to `gap` closed): a number per pixel, 0 on the
/// lines and the ridges, and how many there are.
fn regions(lines: &[u8], w: usize, h: usize, gap: f32) -> (Vec<u32>, u32) {
    let height = heights(lines, w, h, gap);
    let open = |i: usize| height[i] < 60;
    let mut label = vec![0u32; w * h];
    let mut n = 0;
    let mut stack = Vec::new();
    for start in 0..w * h {
        if label[start] != 0 || !open(start) {
            continue;
        }
        n += 1;
        label[start] = n;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            let mut go = |j: usize| {
                if label[j] == 0 && open(j) {
                    label[j] = n;
                    stack.push(j);
                }
            };
            if x > 0 {
                go(i - 1);
            }
            if x + 1 < w {
                go(i + 1);
            }
            if y > 0 {
                go(i - w);
            }
            if y + 1 < h {
                go(i + w);
            }
        }
    }
    (label, n)
}

/// A region: its pixel count, middle, and a pixel well inside it (for a hint).
#[derive(Clone, Copy, Default)]
struct Region {
    size: u32,
    cx: f32,
    cy: f32,
    inside: usize,
}

fn describe(label: &[u32], n: u32, w: usize, h: usize, lines: &[u8], gap: f32) -> Vec<Region> {
    let mut r = vec![Region::default(); n as usize + 1];
    let (mut sx, mut sy) = (vec![0f64; n as usize + 1], vec![0f64; n as usize + 1]);
    for (i, &l) in label.iter().enumerate() {
        if l != 0 {
            let l = l as usize;
            r[l].size += 1;
            sx[l] += (i % w) as f64;
            sy[l] += (i / w) as f64;
        }
    }
    // the pixel inside each region farthest from its edge (the lowest height there is
    // the middle of the open space)
    let height = heights(lines, w, h, gap.max(4.0));
    let mut best = vec![u8::MAX; n as usize + 1];
    for (i, &l) in label.iter().enumerate() {
        let l = l as usize;
        if l != 0 && height[i] < best[l] {
            best[l] = height[i];
            r[l].inside = i;
        }
    }
    for l in 1..=n as usize {
        if r[l].size > 0 {
            r[l].cx = (sx[l] / r[l].size as f64) as f32;
            r[l].cy = (sy[l] / r[l].size as f64) as f32;
        }
    }
    r
}

/// Hints for the next drawing of a cut: each region of `lines_b` takes the colour of the
/// region of `lines_a` it matches best (by where its middle is and how big it is), going
/// by the flats `flats_a` made for `lines_a`. A dot of that colour goes well inside each
/// region matched (regions with no good match get none: they're the few to fix by hand).
pub fn carry_hints(
    lines_a: &[u8],
    flats_a: &[u8],
    lines_b: &[u8],
    w: u32,
    h: u32,
    gap: f32,
) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; w * h * 4];
    if [lines_a.len(), flats_a.len(), lines_b.len()]
        .iter()
        .any(|&l| l != w * h * 4)
    {
        return out;
    }
    let (la, na) = regions(lines_a, w, h, gap);
    let (lb, nb) = regions(lines_b, w, h, gap);
    let ra = describe(&la, na, w, h, lines_a, gap);
    let rb = describe(&lb, nb, w, h, lines_b, gap);
    // each region of A's colour: the flats' most common colour over it
    let mut tally: Vec<std::collections::HashMap<[u8; 4], u32>> =
        vec![Default::default(); na as usize + 1];
    for (i, &l) in la.iter().enumerate() {
        if l != 0 {
            let p = &flats_a[i * 4..i * 4 + 4];
            let c = if p[3] < HINT_ALPHA {
                [
                    BACKGROUND_HINT[0],
                    BACKGROUND_HINT[1],
                    BACKGROUND_HINT[2],
                    255,
                ]
            } else {
                [p[0], p[1], p[2], 255]
            };
            *tally[l as usize].entry(c).or_default() += 1;
        }
    }
    let colour_a: Vec<Option<[u8; 4]>> = tally
        .iter()
        .map(|t| t.iter().max_by_key(|(_, n)| **n).map(|(c, _)| *c))
        .collect();
    let diag = ((w * w + h * h) as f32).sqrt();
    let dot = (gap.max(2.0) as i64).min(6);
    for (b, rb) in rb.iter().enumerate().skip(1) {
        if rb.size == 0 {
            continue;
        }
        // the closest region of A of a like size
        let mut best: Option<(f32, usize)> = None;
        for (a, ra) in ra.iter().enumerate().skip(1) {
            if ra.size == 0 || colour_a[a].is_none() {
                continue;
            }
            let ratio = ra.size.max(rb.size) as f32 / ra.size.min(rb.size).max(1) as f32;
            if ratio > 2.5 {
                continue;
            }
            let dist = ((ra.cx - rb.cx).powi(2) + (ra.cy - rb.cy).powi(2)).sqrt() / diag;
            let score = dist * 4.0 + (ratio - 1.0);
            if dist < 0.15 && best.is_none_or(|(s, _)| score < s) {
                best = Some((score, a));
            }
        }
        let Some((_, a)) = best else {
            continue;
        };
        let Some(c) = colour_a[a] else {
            continue;
        };
        let (x0, y0) = ((rb.inside % w) as i64, (rb.inside / w) as i64);
        for dy in -dot..=dot {
            for dx in -dot..=dot {
                let (x, y) = (x0 + dx, y0 + dy);
                if dx * dx + dy * dy > dot * dot || x < 0 || y < 0 || x >= w as i64 || y >= h as i64
                {
                    continue;
                }
                let i = y as usize * w + x as usize;
                if lb[i] as usize == b {
                    out[i * 4..i * 4 + 4].copy_from_slice(&c);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 120;
    const H: u32 = 80;

    /// A picture with black lines where `ink(x, y)` (clear elsewhere).
    fn drawing(ink: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        (0..(W * H) as usize)
            .flat_map(|i| {
                if ink(i % W as usize, i / W as usize) {
                    [0, 0, 0, 255]
                } else {
                    [0; 4]
                }
            })
            .collect()
    }

    /// Hints: dots of colour at points.
    fn hints(dots: &[((usize, usize), [u8; 3])]) -> Vec<u8> {
        let mut out = vec![0u8; (W * H * 4) as usize];
        for &((x, y), c) in dots {
            for dy in 0..3 {
                for dx in 0..3 {
                    let i = ((y + dy) * W as usize + x + dx) * 4;
                    out[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
        out
    }

    fn at(p: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * W as usize + x) * 4;
        [p[i], p[i + 1], p[i + 2], p[i + 3]]
    }

    const RED: [u8; 3] = [220, 30, 30];
    const BLUE: [u8; 3] = [30, 30, 220];

    /// A box split down the middle by a wall with a gap of `gap` px.
    fn split_box(gap: usize) -> Vec<u8> {
        drawing(|x, y| {
            let frame = (x == 10 || x == 110 || y == 10 || y == 70)
                && (10..=110).contains(&x)
                && (10..=70).contains(&y);
            let wall =
                (59..=60).contains(&x) && (10..=70).contains(&y) && !(36..36 + gap).contains(&y);
            frame || wall
        })
    }

    #[test]
    fn each_region_takes_its_hint_and_gaps_hold() {
        let lines = split_box(6);
        let h = hints(&[((30, 40), RED), ((90, 40), BLUE)]);
        let flats = colorize(&lines, &h, W, H, 10.0);
        assert_eq!(at(&flats, 20, 20), [220, 30, 30, 255]);
        assert_eq!(at(&flats, 100, 60), [30, 30, 220, 255]);
        // the lines themselves are coloured too (no halo)
        assert_eq!(at(&flats, 10, 40)[3], 255);
        // the gap (6 px, under the 10 px set) didn't let red into blue's side
        assert_eq!(at(&flats, 70, 40), [30, 30, 220, 255]);
        assert_eq!(at(&flats, 50, 40), [220, 30, 30, 255]);
    }

    #[test]
    fn a_region_with_no_hint_is_filled_through_its_gap() {
        // gaps wider than the setting are open: one hint fills both halves
        let lines = split_box(20);
        let h = hints(&[((30, 40), RED)]);
        let flats = colorize(&lines, &h, W, H, 6.0);
        assert_eq!(at(&flats, 100, 60), [220, 30, 30, 255]);
    }

    #[test]
    fn background_hints_stay_clear() {
        let lines = split_box(0);
        let h = hints(&[
            ((30, 40), RED),
            ((90, 40), BACKGROUND_HINT),
            ((2, 2), BACKGROUND_HINT),
        ]);
        let flats = colorize(&lines, &h, W, H, 4.0);
        assert_eq!(at(&flats, 90, 40)[3], 0);
        assert_eq!(at(&flats, 5, 75)[3], 0, "outside the box: background");
        assert_eq!(at(&flats, 30, 20)[3], 255);
    }

    #[test]
    fn nothing_without_hints_or_with_wrong_sizes() {
        let lines = split_box(0);
        assert!(
            colorize(&lines, &vec![0; lines.len()], W, H, 4.0)
                .iter()
                .all(|&v| v == 0)
        );
        assert!(
            colorize(&lines[..8], &lines[..8], W, H, 4.0)
                .iter()
                .all(|&v| v == 0)
        );
    }

    #[test]
    fn hints_carry_to_the_next_drawing() {
        // the next drawing: the same box, its wall moved 4 px
        let a = split_box(0);
        let dots = [((30, 40), RED), ((90, 40), BLUE), ((2, 2), BACKGROUND_HINT)];
        let flats_a = colorize(&a, &hints(&dots), W, H, 4.0);
        let b = drawing(|x, y| {
            let frame = (x == 12 || x == 112 || y == 12 || y == 72)
                && (12..=112).contains(&x)
                && (12..=72).contains(&y);
            let wall = (63..=64).contains(&x) && (12..=72).contains(&y);
            frame || wall
        });
        let hb = carry_hints(&a, &flats_a, &b, W, H, 4.0);
        let flats_b = colorize(&b, &hb, W, H, 4.0);
        assert_eq!(at(&flats_b, 35, 40), [220, 30, 30, 255]);
        assert_eq!(at(&flats_b, 90, 40), [30, 30, 220, 255]);
        // outside (background in A) carried as background
        assert_eq!(at(&flats_b, 5, 5)[3], 0);
    }

    /// A clean 1080p drawing with about ten hints flats in well under a second.
    #[test]
    #[ignore = "timing: run with --release --ignored"]
    fn flats_1080p_quickly() {
        let (w, h) = (1920usize, 1080usize);
        let lines: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                if x % 200 < 3 || y % 200 < 3 || (x + y) % 290 < 2 {
                    [0, 0, 0, 255]
                } else {
                    [0; 4]
                }
            })
            .collect();
        let mut hint = vec![0u8; w * h * 4];
        for k in 0..10 {
            let (x, y) = (100 + k * 180, 100 + (k % 4) * 220);
            let i = (y * w + x) * 4;
            hint[i..i + 4].copy_from_slice(&[(k * 25) as u8, 100, 200, 255]);
        }
        let t = std::time::Instant::now();
        let flats = colorize(&lines, &hint, w as u32, h as u32, 8.0);
        let took = t.elapsed();
        assert_eq!(flats.len(), w * h * 4);
        assert!(took.as_millis() < 1000, "{took:?}");
    }
}
