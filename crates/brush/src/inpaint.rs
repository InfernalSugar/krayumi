//! Filling a hole in a picture from its surroundings (spot healing, content-aware fill)
//! and blending a patch in seamlessly (the patch tool): classic image-processing, no
//! generated art.
//!
//! **Filling** ([`fill`]) is Wexler, Shechtman and Irani's "space-time completion" with
//! Barnes et al.'s PatchMatch for the nearest-neighbour search: the hole is filled coarse
//! to fine; at each scale, every 7 × 7 patch touching the hole is matched to the most
//! alike patch wholly outside it (random search and propagation), then each hole pixel
//! becomes the weighted average of what the patches covering it say, a few rounds over.
//! The coarsest scale starts from the surroundings smoothed inwards. Only a window around
//! the hole is searched, so the fill takes after what's near it.
//!
//! **Patching** ([`patch`]) copies the picture from an offset and blends it with Pérez,
//! Gangnet and Blake's Poisson editing: the copy keeps its detail (its gradient) while its
//! edges take the colours of where it lands, the correction a smooth (harmonic) field
//! solved by over-relaxation.
//!
//! Both work in premultiplied colour (so see-through pixels mix as paint does), are
//! deterministic (the random search is seeded), and return the picture with only the
//! masked pixels changed, blended by the mask's softness.

type Px = [f32; 4];

/// The patch is (2R + 1)² pixels.
const R: i32 = 3;

/// A small, seeded random source (xorshift64*).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// In -r..=r.
    fn within(&mut self, r: i32) -> i32 {
        (self.next() % (2 * r as u64 + 1)) as i32 - r
    }
}

/// One scale: its size, colours (premultiplied, 0–1), what's to fill, and which pixels'
/// whole patch is known (where patches may be copied from).
struct Level {
    w: i32,
    h: i32,
    px: Vec<Px>,
    hole: Vec<bool>,
}

impl Level {
    fn at(&self, x: i32, y: i32) -> usize {
        (y * self.w + x) as usize
    }
    fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    /// Where whole patches may be copied from: not in the hole, nor touching it, nor
    /// running off the picture. When there are none (a hole nearly as big as the window),
    /// any known pixel whose patch stays on the picture.
    fn sources(&self) -> Vec<bool> {
        let mut ok = vec![false; self.px.len()];
        let mut any = false;
        for y in R..self.h - R {
            for x in R..self.w - R {
                let clear =
                    (-R..=R).all(|dy| (-R..=R).all(|dx| !self.hole[self.at(x + dx, y + dy)]));
                if clear {
                    ok[self.at(x, y)] = true;
                    any = true;
                }
            }
        }
        if !any {
            for y in R..self.h - R {
                for x in R..self.w - R {
                    let i = self.at(x, y);
                    ok[i] = !self.hole[i];
                }
            }
        }
        ok
    }

    /// Half the size, low-passed first (a 4-tap [1 3 3 1] filter each way, so fine
    /// texture like hatching shrinks to its tone rather than to a moiré): each pixel the
    /// weighted average of the known pixels under it. A hole where any of its four children
    /// is one, so the hole never shrinks.
    fn half(&self) -> Level {
        const TAP: [f32; 4] = [1.0, 3.0, 3.0, 1.0];
        let (w, h) = ((self.w + 1) / 2, (self.h + 1) / 2);
        let mut px = vec![[0.0; 4]; (w * h) as usize];
        let mut hole = vec![false; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0.0f32; 4];
                let mut n = 0.0;
                let mut any_hole = false;
                for (j, ty) in TAP.iter().enumerate() {
                    let cy = 2 * y - 1 + j as i32;
                    for (i, tx) in TAP.iter().enumerate() {
                        let cx = 2 * x - 1 + i as i32;
                        if !self.inside(cx, cy) {
                            continue;
                        }
                        let k = self.at(cx, cy);
                        if self.hole[k] {
                            if (1..=2).contains(&i) && (1..=2).contains(&j) {
                                any_hole = true;
                            }
                            continue;
                        }
                        let wgt = tx * ty;
                        for c in 0..4 {
                            sum[c] += self.px[k][c] * wgt;
                        }
                        n += wgt;
                    }
                }
                let o = (y * w + x) as usize;
                hole[o] = any_hole;
                if n > 0.0 {
                    px[o] = sum.map(|v| v / n);
                }
            }
        }
        Level { w, h, px, hole }
    }

    /// The hole filled from its edge inwards, each pixel the average of its known (or
    /// already filled) neighbours: a smooth start for the coarsest scale.
    fn smooth_in(&mut self) {
        let mut known: Vec<bool> = self.hole.iter().map(|h| !h).collect();
        loop {
            let mut next = Vec::new();
            for y in 0..self.h {
                for x in 0..self.w {
                    let i = self.at(x, y);
                    if known[i] {
                        continue;
                    }
                    let mut sum = [0.0f32; 4];
                    let mut n = 0.0;
                    for (dx, dy) in [
                        (-1, 0),
                        (1, 0),
                        (0, -1),
                        (0, 1),
                        (-1, -1),
                        (1, 1),
                        (-1, 1),
                        (1, -1),
                    ] {
                        let (nx, ny) = (x + dx, y + dy);
                        if self.inside(nx, ny) && known[self.at(nx, ny)] {
                            let p = self.px[self.at(nx, ny)];
                            for k in 0..4 {
                                sum[k] += p[k];
                            }
                            n += 1.0;
                        }
                    }
                    if n > 0.0 {
                        next.push((i, sum.map(|v| v / n)));
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            for (i, p) in next {
                self.px[i] = p;
                known[i] = true;
            }
        }
    }
}

/// A patch's distance (sum of squared differences, premultiplied 0–1) between the patch
/// at `t` in `img` and the one at `s`, stopping once it passes `best`.
fn distance(img: &Level, t: (i32, i32), s: (i32, i32), best: f32) -> f32 {
    distance_with(img, t, s, best, false)
}

/// As [`distance`]; with `known_only`, the hole's pixels (guesses so far) don't count.
fn distance_with(img: &Level, t: (i32, i32), s: (i32, i32), best: f32, known_only: bool) -> f32 {
    let mut d = 0.0;
    for dy in -R..=R {
        let (ty, sy) = (t.1 + dy, s.1 + dy);
        if ty < 0 || ty >= img.h {
            continue;
        }
        for dx in -R..=R {
            let tx = t.0 + dx;
            if tx < 0 || tx >= img.w {
                continue;
            }
            if known_only && img.hole[img.at(tx, ty)] {
                continue;
            }
            let a = img.px[img.at(tx, ty)];
            let b = img.px[img.at(s.0 + dx, sy)];
            for k in 0..4 {
                let e = a[k] - b[k];
                d += e * e;
            }
        }
        if d >= best {
            return d;
        }
    }
    d
}

/// Every pixel whose patch touches the hole (the ones matched).
fn targets(img: &Level) -> Vec<bool> {
    let mut t = vec![false; img.px.len()];
    for y in 0..img.h {
        for x in 0..img.w {
            if img.hole[img.at(x, y)] {
                for dy in -R..=R {
                    for dx in -R..=R {
                        if img.inside(x + dx, y + dy) {
                            t[img.at(x + dx, y + dy)] = true;
                        }
                    }
                }
            }
        }
    }
    t
}

/// The nearest-neighbour field: each target pixel's source patch centre (-1: none).
type Field = Vec<(i32, i32)>;

/// One PatchMatch pass over rows `y0..y1` (forward, or backward when `back`): each
/// target's match improved from its neighbours' and by random search. Neighbours outside
/// the band are read from `before` (the field as the pass began), so bands go in parallel
/// and the result doesn't depend on how many there are.
#[allow(clippy::too_many_arguments)]
fn pass_band(
    img: &Level,
    ok: &[bool],
    is_target: &[bool],
    before: &Field,
    y0: i32,
    y1: i32,
    back: bool,
    seed: u64,
    known_only: bool,
) -> Vec<((i32, i32), f32)> {
    let w = img.w;
    let mut band: Vec<((i32, i32), f32)> = (y0..y1)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let i = img.at(x, y);
            let s = before[i];
            let d = if is_target[i] && s.0 >= 0 {
                distance_with(img, (x, y), s, f32::MAX, known_only)
            } else {
                f32::MAX
            };
            (s, d)
        })
        .collect();
    let mut rng = Rng::new(seed ^ ((y0 as u64) << 20));
    let step = if back { -1 } else { 1 };
    let rows: Vec<i32> = if back {
        (y0..y1).rev().collect()
    } else {
        (y0..y1).collect()
    };
    let cols: Vec<i32> = if back {
        (0..w).rev().collect()
    } else {
        (0..w).collect()
    };
    let search = img.w.max(img.h);
    for &y in &rows {
        for &x in &cols {
            let i = img.at(x, y);
            if !is_target[i] {
                continue;
            }
            let bi = ((y - y0) * w + x) as usize;
            let (mut best, mut bd) = band[bi];
            let try_src = |s: (i32, i32), best: &mut (i32, i32), bd: &mut f32| {
                if s.0 < 0 || !img.inside(s.0, s.1) || !ok[img.at(s.0, s.1)] || s == *best {
                    return;
                }
                let d = distance_with(img, (x, y), s, *bd, known_only);
                if d < *bd {
                    *bd = d;
                    *best = s;
                }
            };
            // propagation: the neighbour before's match, shifted along
            for (nx, ny) in [(x - step, y), (x, y - step)] {
                if !img.inside(nx, ny) {
                    continue;
                }
                let n = if ny >= y0 && ny < y1 {
                    band[((ny - y0) * w + nx) as usize].0
                } else {
                    before[img.at(nx, ny)]
                };
                if n.0 >= 0 {
                    try_src((n.0 + (x - nx), n.1 + (y - ny)), &mut best, &mut bd);
                }
            }
            // random search, nearer and nearer the best
            let mut r = search;
            while r >= 1 {
                let c = if best.0 >= 0 { best } else { (x, y) };
                let s = (c.0 + rng.within(r), c.1 + rng.within(r));
                try_src(s, &mut best, &mut bd);
                r /= 2;
            }
            band[bi] = (best, bd);
        }
    }
    band
}

/// Rows a band has (bands go in parallel).
const BAND: i32 = 16;

#[allow(clippy::too_many_arguments)]
fn patchmatch(
    img: &Level,
    ok: &[bool],
    is_target: &[bool],
    field: &mut Field,
    dist: &mut [f32],
    round: u64,
    passes: u32,
    known_only: bool,
) {
    for p in 0..passes {
        let back = p % 2 == 1;
        let before = field.clone();
        let bands: Vec<i32> = (0..img.h).step_by(BAND as usize).collect();
        let seed = round.wrapping_mul(1_000_003).wrapping_add(p as u64);
        let run = |&y0: &i32| {
            pass_band(
                img,
                ok,
                is_target,
                &before,
                y0,
                (y0 + BAND).min(img.h),
                back,
                seed,
                known_only,
            )
        };
        #[cfg(not(target_arch = "wasm32"))]
        let done: Vec<Vec<((i32, i32), f32)>> = {
            use rayon::prelude::*;
            bands.par_iter().map(run).collect()
        };
        #[cfg(target_arch = "wasm32")]
        let done: Vec<Vec<((i32, i32), f32)>> = bands.iter().map(run).collect();
        for (b, rows) in bands.iter().zip(done) {
            let start = (*b * img.w) as usize;
            for (k, (s, d)) in rows.into_iter().enumerate() {
                field[start + k] = s;
                dist[start + k] = d;
            }
        }
    }
}

/// Each hole pixel the weighted average of what the patches covering it say (more alike
/// patches count more).
fn vote(img: &mut Level, is_target: &[bool], field: &Field, dist: &[f32]) {
    let n = ((2 * R + 1) * (2 * R + 1)) as f32;
    // (weights fall off with distance, scaled by a typical one this round)
    let mut ds: Vec<f32> = dist
        .iter()
        .zip(is_target)
        .filter(|(d, t)| **t && d.is_finite() && **d < f32::MAX)
        .map(|(d, _)| d / n)
        .collect();
    let typical = if ds.is_empty() {
        1.0
    } else {
        let k = ds.len() * 3 / 4;
        *ds.select_nth_unstable_by(k, |a, b| a.total_cmp(b)).1
    }
    .max(1e-5);
    let mut acc = vec![[0.0f32; 5]; img.px.len()];
    for y in 0..img.h {
        for x in 0..img.w {
            let i = img.at(x, y);
            let s = field[i];
            if !is_target[i] || s.0 < 0 {
                continue;
            }
            let wgt = (-(dist[i] / n) / (2.0 * typical)).exp().max(1e-6);
            for dy in -R..=R {
                for dx in -R..=R {
                    let (tx, ty) = (x + dx, y + dy);
                    if !img.inside(tx, ty) {
                        continue;
                    }
                    let t = img.at(tx, ty);
                    if !img.hole[t] {
                        continue;
                    }
                    let p = img.px[img.at(s.0 + dx, s.1 + dy)];
                    let a = &mut acc[t];
                    for k in 0..4 {
                        a[k] += p[k] * wgt;
                    }
                    a[4] += wgt;
                }
            }
        }
    }
    for (i, a) in acc.iter().enumerate() {
        if img.hole[i] && a[4] > 0.0 {
            img.px[i] = [a[0] / a[4], a[1] / a[4], a[2] / a[4], a[3] / a[4]];
        }
    }
}

/// A random source for every target with none.
fn seed_field(img: &Level, ok: &[bool], is_target: &[bool], field: &mut Field, seed: u64) {
    let pool: Vec<(i32, i32)> = (0..img.h)
        .flat_map(|y| (0..img.w).map(move |x| (x, y)))
        .filter(|&(x, y)| ok[img.at(x, y)])
        .collect();
    if pool.is_empty() {
        return;
    }
    let mut rng = Rng::new(seed);
    for i in 0..field.len() {
        let bad = field[i].0 < 0
            || !img.inside(field[i].0, field[i].1)
            || !ok[img.at(field[i].0, field[i].1)];
        if is_target[i] && bad {
            field[i] = pool[(rng.next() % pool.len() as u64) as usize];
        }
    }
}

/// Straight sRGB RGBA8 → premultiplied 0–1.
fn premul(p: &[u8]) -> Px {
    let a = p[3] as f32 / 255.0;
    [
        p[0] as f32 / 255.0 * a,
        p[1] as f32 / 255.0 * a,
        p[2] as f32 / 255.0 * a,
        a,
    ]
}

/// Premultiplied 0–1 → straight RGBA8.
fn straight(p: Px) -> [u8; 4] {
    let a = p[3].clamp(0.0, 1.0);
    if a <= 1e-4 {
        return [0, 0, 0, 0];
    }
    let c = |v: f32| ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(p[0]), c(p[1]), c(p[2]), (a * 255.0).round() as u8]
}

/// The box `[x0, y0, x1, y1)` around a mask's set pixels, if any.
fn bounds(mask: &[u8], w: usize, h: usize) -> Option<[usize; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        let row = &mask[y * w..(y + 1) * w];
        if let (Some(a), Some(b)) = (
            row.iter().position(|&m| m > 0),
            row.iter().rposition(|&m| m > 0),
        ) {
            x0 = x0.min(a);
            x1 = x1.max(b + 1);
            y0 = y0.min(y);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > x0).then_some([x0, y0, x1, y1])
}

/// Fills `hole` (one byte a pixel: 0 kept, 255 filled, between blended) in the straight
/// RGBA8 picture `rgba` (`w × h`) from its surroundings. The picture with the hole filled,
/// or None when there's no hole or nothing around it to fill from.
pub fn fill(rgba: &[u8], w: usize, h: usize, hole: &[u8]) -> Option<Vec<u8>> {
    if rgba.len() != w * h * 4 || hole.len() != w * h {
        return None;
    }
    let [bx0, by0, bx1, by1] = bounds(hole, w, h)?;
    // the window searched: the hole and twice as much again around it (at least 32 px)
    let m = (2 * (bx1 - bx0).max(by1 - by0)).max(32);
    let (cx0, cy0) = (bx0.saturating_sub(m), by0.saturating_sub(m));
    let (cx1, cy1) = ((bx1 + m).min(w), (by1 + m).min(h));
    let (cw, ch) = (cx1 - cx0, cy1 - cy0);
    let mut fine = Level {
        w: cw as i32,
        h: ch as i32,
        px: Vec::with_capacity(cw * ch),
        hole: Vec::with_capacity(cw * ch),
    };
    for y in cy0..cy1 {
        for x in cx0..cx1 {
            let i = y * w + x;
            fine.px.push(premul(&rgba[i * 4..i * 4 + 4]));
            fine.hole.push(hole[i] > 0);
        }
    }
    if fine.hole.iter().all(|&h| h) {
        return None;
    }
    // the scales, finest first: halved while the hole is wider than a few patches
    let mut levels = vec![fine];
    loop {
        let Some(l) = levels.last() else {
            break;
        };
        let hb = bounds(
            &l.hole.iter().map(|&h| h as u8).collect::<Vec<_>>(),
            l.w as usize,
            l.h as usize,
        );
        let span = hb.map_or(0, |b| (b[2] - b[0]).max(b[3] - b[1]));
        if span <= (6 * R) as usize || l.w.min(l.h) < 12 * R || levels.len() >= 8 {
            break;
        }
        let next = l.half();
        if next.hole.iter().all(|&h| h) {
            break;
        }
        levels.push(next);
    }
    let coarsest = levels.len() - 1;
    levels[coarsest].smooth_in();
    let mut field: Field = vec![(-1, -1); levels[coarsest].px.len()];
    for li in (0..levels.len()).rev() {
        if li < coarsest {
            // this scale starts from the one below: its hole pixels from the coarser
            // picture, its matches from the coarser ones, doubled
            let (lower, upper) = levels.split_at_mut(li + 1);
            let (img, coarse) = (&mut lower[li], &upper[0]);
            let mut next: Field = vec![(-1, -1); img.px.len()];
            for y in 0..img.h {
                for x in 0..img.w {
                    let (qx, qy) = ((x / 2).min(coarse.w - 1), (y / 2).min(coarse.h - 1));
                    let i = img.at(x, y);
                    if img.hole[i] {
                        img.px[i] = coarse.px[coarse.at(qx, qy)];
                    }
                    let f = field[coarse.at(qx, qy)];
                    if f.0 >= 0 {
                        next[i] = (2 * f.0 + (x & 1), 2 * f.1 + (y & 1));
                    }
                }
            }
            field = next;
        }
        let img = &mut levels[li];
        let ok = img.sources();
        let is_target = targets(img);
        seed_field(img, &ok, &is_target, &mut field, 7 + li as u64);
        let mut dist = vec![f32::MAX; img.px.len()];
        if li < coarsest {
            // the hole first made again from the coarser scale's matches (sharp copies),
            // so the search starts from texture rather than from a blur
            for (i, d) in dist.iter_mut().enumerate() {
                if is_target[i] && field[i].0 >= 0 {
                    let (x, y) = (i as i32 % img.w, i as i32 / img.w);
                    *d = distance(img, (x, y), field[i], f32::MAX);
                }
            }
            vote(img, &is_target, &field, &dist);
        }
        let rounds = if li == coarsest {
            10
        } else if li == 0 {
            3
        } else {
            5
        };
        for round in 0..rounds {
            // (the very first match looks only at what's known around the hole, so the
            // smooth start doesn't pull every match towards flat colour)
            let known_only = li == coarsest && round == 0;
            patchmatch(
                img,
                &ok,
                &is_target,
                &mut field,
                &mut dist,
                (li * 100 + round) as u64,
                2,
                known_only,
            );
            vote(img, &is_target, &field, &dist);
        }
    }
    let fine = &levels[0];
    let mut out = rgba.to_vec();
    for y in cy0..cy1 {
        for x in cx0..cx1 {
            let i = y * w + x;
            let a = hole[i] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let got = straight(fine.px[fine.at((x - cx0) as i32, (y - cy0) as i32)]);
            let o = &mut out[i * 4..i * 4 + 4];
            for k in 0..4 {
                o[k] = (o[k] as f32 * (1.0 - a) + got[k] as f32 * a).round() as u8;
            }
        }
    }
    Some(out)
}

/// The patch tool: the pixels under `region` (one byte a pixel: 0 kept, 255 patched,
/// between blended) replaced by the picture `(dx, dy)` away from them, blended in so its
/// edges take the colours around the region while its detail stays. The picture patched,
/// or None when there's no region or its source runs off the picture.
pub fn patch(rgba: &[u8], w: usize, h: usize, region: &[u8], dx: i64, dy: i64) -> Option<Vec<u8>> {
    if rgba.len() != w * h * 4 || region.len() != w * h {
        return None;
    }
    let [x0, y0, x1, y1] = bounds(region, w, h)?;
    if (x0 as i64 + dx) < 0
        || (y0 as i64 + dy) < 0
        || (x1 as i64 + dx) > w as i64
        || (y1 as i64 + dy) > h as i64
    {
        return None;
    }
    // the box solved in, a pixel bigger all round (the boundary)
    let (bx0, by0) = (x0.saturating_sub(1), y0.saturating_sub(1));
    let (bx1, by1) = ((x1 + 1).min(w), (y1 + 1).min(h));
    let (bw, bh) = (bx1 - bx0, by1 - by0);
    let at = |x: usize, y: usize| premul(&rgba[(y * w + x) * 4..(y * w + x) * 4 + 4]);
    let src = |x: usize, y: usize| at((x as i64 + dx) as usize, (y as i64 + dy) as usize);
    let inside = |x: usize, y: usize| region[y * w + x] > 0;
    // the correction c: harmonic inside the region, equal to (here − copy) on its edge
    let mut c = vec![[0.0f32; 4]; bw * bh];
    let mut fixed = vec![true; bw * bh];
    let mut sum = [0.0f32; 4];
    let mut n_edge = 0.0;
    for y in by0..by1 {
        for x in bx0..bx1 {
            let k = (y - by0) * bw + (x - bx0);
            if inside(x, y) {
                fixed[k] = false;
            } else {
                let sx = (x as i64 + dx).clamp(0, w as i64 - 1) as usize;
                let sy = (y as i64 + dy).clamp(0, h as i64 - 1) as usize;
                let (a, b) = (at(x, y), at(sx, sy));
                c[k] = [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
                for i in 0..4 {
                    sum[i] += c[k][i];
                }
                n_edge += 1.0;
            }
        }
    }
    // (a start: the edge's average everywhere inside)
    let mean = if n_edge > 0.0 {
        sum.map(|v| v / n_edge)
    } else {
        [0.0; 4]
    };
    for (k, f) in fixed.iter().enumerate() {
        if !f {
            c[k] = mean;
        }
    }
    let omega = 1.9f32;
    let most = 4 * bw.max(bh) + 200;
    for _ in 0..most {
        let mut change = 0.0f32;
        for y in 0..bh {
            for x in 0..bw {
                let k = y * bw + x;
                if fixed[k] {
                    continue;
                }
                let mut s = [0.0f32; 4];
                let mut n = 0.0;
                for (nx, ny) in [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ] {
                    if nx < bw && ny < bh {
                        let v = c[ny * bw + nx];
                        for i in 0..4 {
                            s[i] += v[i];
                        }
                        n += 1.0;
                    }
                }
                for i in 0..4 {
                    let new = c[k][i] + omega * (s[i] / n - c[k][i]);
                    change = change.max((new - c[k][i]).abs());
                    c[k][i] = new;
                }
            }
        }
        if change < 2e-4 {
            break;
        }
    }
    let mut out = rgba.to_vec();
    for y in y0..y1 {
        for x in x0..x1 {
            let a = region[y * w + x] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let s = src(x, y);
            let k = (y - by0) * bw + (x - bx0);
            let mut p = [0.0f32; 4];
            for i in 0..4 {
                p[i] = s[i] + c[k][i];
            }
            p[3] = p[3].clamp(0.0, 1.0);
            for i in 0..3 {
                p[i] = p[i].clamp(0.0, p[3]);
            }
            let got = straight(p);
            let o = &mut out[(y * w + x) * 4..(y * w + x) * 4 + 4];
            for i in 0..4 {
                o[i] = (o[i] as f32 * (1.0 - a) + got[i] as f32 * a).round() as u8;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Test pictures: a texture with structure at several scales.
    pub fn texture(kind: &str, w: usize, h: usize) -> Vec<u8> {
        let mut rng = Rng::new(42);
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let n = (rng.next() % 24) as f32;
                let (fx, fy) = (x as f32, y as f32);
                let v = match kind {
                    // paper: a soft grain on cream
                    "paper" => [236.0 + n * 0.5, 228.0 + n * 0.5, 210.0 + n * 0.4],
                    // diagonal stripes, as hatching
                    "stripes" => {
                        let s = (((fx + fy) / 6.0).floor() as i32 % 2) as f32;
                        [
                            60.0 + 150.0 * s + n,
                            70.0 + 140.0 * s + n,
                            90.0 + 120.0 * s + n,
                        ]
                    }
                    // a sky: a smooth gradient with grain
                    _ => [
                        90.0 + fy * 0.8 + n * 0.3,
                        140.0 + fy * 0.5 + n * 0.3,
                        220.0 - fy * 0.2,
                    ],
                };
                out.extend(v.map(|c| c.clamp(0.0, 255.0) as u8));
                out.push(255);
            }
        }
        out
    }

    pub fn disc(w: usize, h: usize, cx: f32, cy: f32, r: f32) -> Vec<u8> {
        (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                if (x - cx).hypot(y - cy) <= r { 255 } else { 0 }
            })
            .collect()
    }

    /// Mean absolute difference (0–255) over the masked pixels' colour.
    pub fn error(a: &[u8], b: &[u8], mask: &[u8]) -> f32 {
        let mut s = 0.0f32;
        let mut n = 0.0f32;
        for (i, &m) in mask.iter().enumerate() {
            if m > 0 {
                for k in 0..3 {
                    s += (a[i * 4 + k] as f32 - b[i * 4 + k] as f32).abs();
                }
                n += 3.0;
            }
        }
        s / n.max(1.0)
    }

    /// A spot of dirt (a dark blot) on a texture.
    fn dirty(clean: &[u8], mask: &[u8]) -> Vec<u8> {
        let mut d = clean.to_vec();
        for (i, &m) in mask.iter().enumerate() {
            if m > 0 {
                d[i * 4..i * 4 + 3].copy_from_slice(&[20, 18, 16]);
            }
        }
        d
    }

    #[test]
    fn a_spot_on_paper_grain_is_filled_like_the_paper() {
        let (w, h) = (96, 96);
        let clean = texture("paper", w, h);
        let hole = disc(w, h, 48.0, 48.0, 9.0);
        let out = fill(&dirty(&clean, &hole), w, h, &hole).unwrap();
        let e = error(&out, &clean, &hole);
        assert!(e < 8.0, "paper error {e}");
        // nothing outside the hole changes
        for (i, &m) in hole.iter().enumerate() {
            if m == 0 {
                assert_eq!(
                    out[i * 4..i * 4 + 4],
                    dirty(&clean, &hole)[i * 4..i * 4 + 4]
                );
            }
        }
    }

    #[test]
    fn hatching_carries_on_through_the_hole() {
        let (w, h) = (96, 96);
        let clean = texture("stripes", w, h);
        let hole = disc(w, h, 48.0, 48.0, 8.0);
        let out = fill(&dirty(&clean, &hole), w, h, &hole).unwrap();
        let e = error(&out, &clean, &hole);
        // stripes are hard: the right stripes in the right place, near enough
        assert!(e < 40.0, "stripes error {e}");
        // and far better than the smooth average of the surroundings
        let mut flat = Level {
            w: w as i32,
            h: h as i32,
            px: dirty(&clean, &hole)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| premul(p))
                .collect(),
            hole: hole.iter().map(|&m| m > 0).collect(),
        };
        flat.smooth_in();
        let smooth: Vec<u8> = flat.px.iter().flat_map(|&p| straight(p)).collect();
        assert!(e < error(&smooth, &clean, &hole), "{e} vs smooth");
    }

    #[test]
    fn the_fill_is_the_same_every_time() {
        let (w, h) = (64, 64);
        let clean = texture("sky", w, h);
        let hole = disc(w, h, 30.0, 30.0, 7.0);
        let a = fill(&dirty(&clean, &hole), w, h, &hole).unwrap();
        let b = fill(&dirty(&clean, &hole), w, h, &hole).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn see_through_surroundings_fill_see_through() {
        let (w, h) = (48, 48);
        let mut pic = vec![0u8; w * h * 4];
        let hole = disc(w, h, 24.0, 24.0, 5.0);
        for (i, &m) in hole.iter().enumerate() {
            if m > 0 {
                pic[i * 4..i * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        let out = fill(&pic, w, h, &hole).unwrap();
        assert!(out.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    }

    #[test]
    fn no_hole_or_all_hole_fills_nothing() {
        let pic = texture("paper", 16, 16);
        assert!(fill(&pic, 16, 16, &[0; 256]).is_none());
        assert!(fill(&pic, 16, 16, &[255; 256]).is_none());
    }

    #[test]
    fn a_patch_takes_the_colour_of_where_it_lands() {
        // a gradient sky with a blot; patched from clean sky further down
        let (w, h) = (80, 120);
        let clean = texture("sky", w, h);
        let region = disc(w, h, 40.0, 30.0, 10.0);
        let blotted = dirty(&clean, &region);
        let out = patch(&blotted, w, h, &region, 0, 60).unwrap();
        let e = error(&out, &clean, &region);
        // a plain copy would be 60 rows of gradient too dark/light
        let copied: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                if region[i] > 0 {
                    let j = (y + 60) * w + x;
                    blotted[j * 4..j * 4 + 4].to_vec()
                } else {
                    blotted[i * 4..i * 4 + 4].to_vec()
                }
            })
            .collect();
        let e_copy = error(&copied, &clean, &region);
        assert!(e < 6.0 && e < e_copy / 2.0, "patched {e}, copied {e_copy}");
    }

    #[test]
    fn a_patch_off_the_picture_is_refused() {
        let (w, h) = (32, 32);
        let pic = texture("paper", w, h);
        let region = disc(w, h, 16.0, 16.0, 4.0);
        assert!(patch(&pic, w, h, &region, 0, 20).is_none());
        assert!(patch(&pic, w, h, &region, -15, 0).is_none());
        assert!(patch(&pic, w, h, &region, 5, 5).is_some());
    }
}

/// Measurements on test pictures, kept in docs/measurements/healing.md (with its pictures):
/// `KRAYUMI_HEAL_OUT=<folder> cargo test --release -p krayumi-brush inpaint::measure -- --ignored --nocapture`
#[cfg(test)]
mod measure {
    use super::tests::{disc, error, texture};
    use super::*;

    /// A scanned pencil drawing: paper grain, a circle drawn in graphite and hatching in it.
    fn scan(w: usize, h: usize) -> Vec<u8> {
        let mut px = texture("paper", w, h);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32, y as f32);
                let d = (fx - 120.0).hypot(fy - 100.0);
                let ring = (d - 60.0).abs() < 1.6;
                let hatch = d < 58.0 && fx > 120.0 && ((fx - fy) as i32).rem_euclid(7) < 2;
                if ring || hatch {
                    let i = (y * w + x) * 4;
                    let k = if ring { 0.35 } else { 0.6 };
                    for c in 0..3 {
                        px[i + c] = (px[i + c] as f32 * k) as u8;
                    }
                }
            }
        }
        px
    }

    /// Raw RGBA (`<name>-<w>x<h>.rgba`; turn into PNG with any image tool).
    fn save(dir: &str, name: &str, px: &[u8], w: usize, h: usize) {
        std::fs::write(format!("{dir}/{name}-{w}x{h}.rgba"), px).unwrap();
    }

    #[test]
    #[ignore = "measurements: KRAYUMI_HEAL_OUT=<folder>"]
    fn measure() {
        let dir = std::env::var("KRAYUMI_HEAL_OUT").unwrap_or_else(|_| ".".into());
        let (w, h) = (240, 200);
        let clean = scan(w, h);
        // dust: three dark specks (one on the hatching), and a stray line across the paper
        let mut dirty = clean.clone();
        let mut mask = vec![0u8; w * h];
        for (cx, cy, r) in [(40.0, 40.0, 4.0), (200.0, 170.0, 5.0), (150.0, 90.0, 4.0)] {
            for (i, m) in disc(w, h, cx, cy, r).into_iter().enumerate() {
                if m > 0 {
                    dirty[i * 4..i * 4 + 3].copy_from_slice(&[30, 28, 26]);
                }
            }
            for (i, m) in disc(w, h, cx, cy, r + 2.0).into_iter().enumerate() {
                mask[i] = mask[i].max(m);
            }
        }
        for x in 10..60usize {
            let y = 160 + (x - 10) / 5;
            for t in 0..2 {
                let i = (y + t) * w + x;
                dirty[i * 4..i * 4 + 3].copy_from_slice(&[60, 58, 56]);
            }
            for dy in 0..6 {
                mask[(y + dy).saturating_sub(2) * w + x] = 255;
            }
        }
        let start = std::time::Instant::now();
        // each spot healed on its own, as brushing them one at a time does
        let mut healed = dirty.clone();
        let mut spots: Vec<Vec<u8>> = Vec::new();
        for (cx, cy, r) in [(40.0, 40.0, 6.0), (200.0, 170.0, 7.0), (150.0, 90.0, 6.0)] {
            spots.push(disc(w, h, cx, cy, r));
        }
        spots.push(
            (0..w * h)
                .map(|i| {
                    if mask[i] > 0 && (i / w) > 140 && (i % w) < 70 {
                        255
                    } else {
                        0
                    }
                })
                .collect(),
        );
        for s in &spots {
            healed = fill(&healed, w, h, s).unwrap();
        }
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        let e_dirty = error(&dirty, &clean, &mask);
        let e_heal = error(&healed, &clean, &mask);
        // the patch tool on a sky
        let (sw, sh) = (160, 200);
        let sky = texture("sky", sw, sh);
        let blot = disc(sw, sh, 80.0, 50.0, 16.0);
        let mut sky_dirty = sky.clone();
        for (i, &m) in blot.iter().enumerate() {
            if m > 0 {
                sky_dirty[i * 4..i * 4 + 3].copy_from_slice(&[30, 28, 26]);
            }
        }
        let t2 = std::time::Instant::now();
        let patched = patch(&sky_dirty, sw, sh, &blot, 0, 100).unwrap();
        let ms2 = t2.elapsed().as_secs_f32() * 1000.0;
        let e_patch = error(&patched, &sky, &blot);
        // a bigger fill, as content-aware fill on a selection: a 60 px hole in a hatched
        // area; and (hard) the same hole taking most of the small hatched half-circle
        let hatched = texture("stripes", w, h);
        let big = disc(w, h, 120.0, 100.0, 30.0);
        let t3 = std::time::Instant::now();
        let filled = fill(&hatched, w, h, &big).unwrap();
        let ms3 = t3.elapsed().as_secs_f32() * 1000.0;
        let e_big = error(&filled, &hatched, &big);
        let hard = disc(w, h, 140.0, 110.0, 30.0);
        let filled_hard = fill(&clean, w, h, &hard).unwrap();
        let e_hard = error(&filled_hard, &clean, &hard);
        save(&dir, "heal-fill-hard", &filled_hard, w, h);
        // the time on a full page: a 120 px hole in a 2400 × 1800 scan (the window searched
        // is around the hole, so the page's size hardly matters)
        let (pw, ph) = (2400, 1800);
        let page = texture("paper", pw, ph);
        let t4 = std::time::Instant::now();
        let _ = fill(&page, pw, ph, &disc(pw, ph, 1200.0, 900.0, 60.0)).unwrap();
        let ms4 = t4.elapsed().as_secs_f32() * 1000.0;
        println!("page: 120 px hole in 2400 × 1800 in {ms4:.0} ms");
        save(&dir, "heal-scan-dirty", &dirty, w, h);
        save(&dir, "heal-scan-healed", &healed, w, h);
        save(&dir, "heal-sky-blot", &sky_dirty, sw, sh);
        save(&dir, "heal-sky-patched", &patched, sw, sh);
        save(&dir, "heal-fill-selection", &filled, w, h);
        println!(
            "spots+line: error {e_dirty:.1} → {e_heal:.1} in {ms:.0} ms; patch: {e_patch:.1} in {ms2:.0} ms; 60 px fill: {e_big:.1} in {ms3:.0} ms; hard: {e_hard:.1}"
        );
    }
}
