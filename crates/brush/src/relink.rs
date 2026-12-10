//! Linked colours (S23-T02): a palette colour changed, and everything painted with it
//! changes too, in every drawing of the project (every layer, frame and cut, the editable
//! strokes' bases under them), as one undo step.
//!
//! A pixel painted with the old colour (to within a step or two, more where it's faint) is
//! given the new one, keeping its opacity. Where a fill meets a line, the line's soft edge
//! was painted over the fill, so those pixels are a blend of the two: each is split back
//! into its share of the line (the most different colour close by) and its share of the
//! fill, and blended again with the fill's new colour, so no ring of the old colour stays.
//! Pixels are premultiplied linear light, as the painter blends them, so the split is the
//! blend undone.

use std::collections::{HashMap, HashSet};

use hokusai::TILE_SIZE;

use super::{Edit, Painter, lines};
use crate::TileMap;
use crate::layers::{premul_fix15, unpremul_srgb};

const ONE: f32 = 32768.0;
/// How far (px) to look for the line a blended pixel is part of.
const NEAR: i64 = 4;

/// How far off the old colour (8-bit steps) a pixel can be and still be it: a step or two,
/// more for faint pixels, whose colour the premultiplied numbers hold less exactly.
fn reach(a: f32) -> i32 {
    if a >= 0.5 {
        2
    } else {
        2 + ((0.5 - a) * 30.0) as i32
    }
}

/// The pairs, old colour → new, as a lookup that finds a pixel's.
struct Pairs {
    list: Vec<([u8; 3], [u8; 3])>,
}

impl Pairs {
    /// The new colour for pixel `p`, if it's one of the old ones.
    fn of(&self, p: [u16; 4]) -> Option<[u8; 3]> {
        if p[3] == 0 {
            return None;
        }
        let (c, a) = unpremul_srgb(p);
        if a < 0.02 {
            return None;
        }
        let k = c.map(|v| (v * 255.0).round() as i32);
        let r = reach(a);
        self.list
            .iter()
            .filter(|(o, _)| (0..3).all(|i| (k[i] - o[i] as i32).abs() <= r))
            .min_by_key(|(o, _)| (0..3).map(|i| (k[i] - o[i] as i32).abs()).sum::<i32>())
            .map(|(_, n)| *n)
    }

    /// Pixel `p` recoloured, if it's one of the old colours (its opacity kept).
    fn recolour(&self, p: [u16; 4]) -> Option<[u16; 4]> {
        let n = self.of(p)?;
        Some(premul_fix15(n.map(|v| v as f32 / 255.0), p[3] as f32 / ONE))
    }
}

fn f(p: [u16; 4]) -> [f32; 4] {
    p.map(|v| v as f32 / ONE)
}

fn back(p: [f32; 4]) -> [u16; 4] {
    p.map(|v| (v.clamp(0.0, 1.0) * ONE).round() as u16)
}

/// A drawing's tiles with the pairs' colours changed (None: nothing of them in it), and how
/// many pixels changed.
fn relink_tiles(t: &TileMap, pairs: &Pairs) -> Option<(TileMap, usize)> {
    let ts = TILE_SIZE as i64;
    let get = |x: i64, y: i64| -> [u16; 4] {
        let key = (x.div_euclid(ts) as i32, y.div_euclid(ts) as i32);
        t.get(&key).map_or([0; 4], |px| {
            px[y.rem_euclid(ts) as usize][x.rem_euclid(ts) as usize]
        })
    };
    // each tile's pixels of an old colour, recoloured (worked out once: the edges look
    // them up many times); tiles with none left out
    let ts_u = TILE_SIZE;
    let found: HashMap<(i32, i32), Vec<Option<[u16; 4]>>> = t
        .iter()
        .filter_map(|(&k, px)| {
            let v: Vec<Option<[u16; 4]>> =
                px.iter().flatten().map(|&p| pairs.recolour(p)).collect();
            v.iter().any(Option::is_some).then_some((k, v))
        })
        .collect();
    if found.is_empty() {
        return None;
    }
    let matched = |x: i64, y: i64| -> Option<[u16; 4]> {
        let key = (x.div_euclid(ts) as i32, y.div_euclid(ts) as i32);
        let v = found.get(&key)?;
        v[y.rem_euclid(ts) as usize * ts_u + x.rem_euclid(ts) as usize]
    };
    let mut out = TileMap::new();
    let mut n = 0usize;
    for (&key, px) in t {
        // (no old colour in it or the tiles round it: nothing to do)
        let near =
            (-1..=1).any(|dy| (-1..=1).any(|dx| found.contains_key(&(key.0 + dx, key.1 + dy))));
        if !near {
            continue;
        }
        let mine = found.get(&key);
        let mut o = px.clone();
        let mut changed = false;
        for (py, row) in px.iter().enumerate() {
            for (pxx, &p) in row.iter().enumerate() {
                if p[3] == 0 {
                    continue;
                }
                if let Some(q) = mine.and_then(|v| v[py * ts_u + pxx]) {
                    if q != p {
                        o[py][pxx] = q;
                        changed = true;
                        n += 1;
                    }
                    continue;
                }
                // a blend at an edge: near a pixel of an old colour (a fill), split into
                // that and the most different colour close by (the line over it)
                let (x, y) = (
                    key.0 as i64 * ts + pxx as i64,
                    key.1 as i64 * ts + py as i64,
                );
                // (a blend is at an edge: inside a flat patch of one colour, it's that colour)
                if [(0, -1), (0, 1), (-1, 0), (1, 0)]
                    .iter()
                    .all(|(dx, dy)| get(x + dx, y + dy) == p)
                {
                    continue;
                }
                let mut fill: Option<([u16; 4], [u16; 4])> = None;
                // (the closest pixel of an old colour, a ring at a time)
                'near: for r in 1..=NEAR {
                    for dy in -r..=r {
                        for dx in -r..=r {
                            if dx.abs() != r && dy.abs() != r {
                                continue;
                            }
                            if let Some(nq) = matched(x + dx, y + dy) {
                                fill = Some((get(x + dx, y + dy), nq));
                                break 'near;
                            }
                        }
                    }
                }
                let Some((fo, fnew)) = fill else {
                    continue;
                };
                let (pf, fof) = (f(p), f(fo));
                // the line: of the pixels close by that this one is a blend of with the fill
                // (P = t·L + (1 − t)·F, explained to within a little), the purest (furthest
                // from the fill)
                let mut line: Option<([f32; 4], f32, f32)> = None;
                let (mut lx, mut ly) = (x, y);
                for dy in -NEAR..=NEAR {
                    for dx in -NEAR..=NEAR {
                        let q = get(x + dx, y + dy);
                        if q[3] == 0 || q == p {
                            continue;
                        }
                        let qf = f(q);
                        let dir: [f32; 4] = std::array::from_fn(|i| qf[i] - fof[i]);
                        let dd: f32 = dir.iter().map(|v| v * v).sum();
                        if dd < 1e-4 || line.is_some_and(|(_, _, best)| dd <= best) {
                            continue;
                        }
                        let tt = (0..4).map(|i| (pf[i] - fof[i]) * dir[i]).sum::<f32>() / dd;
                        // (almost all line, or almost all fill, too: both change)
                        if !(-0.05..=1.05).contains(&tt) {
                            continue;
                        }
                        let tt = tt.clamp(0.0, 1.0);
                        let miss: f32 = (0..4)
                            .map(|i| (pf[i] - fof[i] - tt * dir[i]).powi(2))
                            .sum::<f32>()
                            .sqrt();
                        if miss <= 0.06 {
                            line = Some((qf, tt, dd));
                            (lx, ly) = (x + dx, y + dy);
                        }
                    }
                }
                let Some((lq, tt, _)) = line else {
                    continue;
                };
                // (the line's own colour, recoloured too when it's one of the old ones)
                let lnew = matched(lx, ly).map_or(lq, f);
                let fn_ = f(fnew);
                let q = back(std::array::from_fn(|i| tt * lnew[i] + (1.0 - tt) * fn_[i]));
                if q != p {
                    o[py][pxx] = q;
                    changed = true;
                    n += 1;
                }
            }
        }
        if changed {
            out.insert(key, o);
        }
    }
    if out.is_empty() {
        return None;
    }
    // (the tiles that didn't change, as they were)
    for (k, px) in t {
        out.entry(*k).or_insert_with(|| px.clone());
    }
    Some((out, n))
}

impl Painter {
    /// Every pixel painted with one of `pairs`' first colours (sRGB) given its second, in
    /// every drawing of the project and the editable strokes' bases, blends at the edges of
    /// what it covers split and blended again ([`self`]). One undo step; how many pixels
    /// changed (0: none, and no step).
    pub fn relink_colours(&mut self, pairs: &[([u8; 3], [u8; 3])]) -> usize {
        if !self.idle() || self.stroking.is_some() {
            return 0;
        }
        let mut seen = HashSet::new();
        let list: Vec<([u8; 3], [u8; 3])> = pairs
            .iter()
            .copied()
            .filter(|(a, b)| a != b && seen.insert(*a))
            .collect();
        if list.is_empty() {
            return 0;
        }
        let pairs = Pairs { list };
        self.stop_mask_editing();
        self.ensure_drawings();
        // (each drawing on its own thread: a long animation is hundreds of them)
        let mut todo: Vec<(u32, &TileMap)> = self
            .layers
            .iter()
            .filter(|l| l.drawing != 0 && l.props.adjust.is_none())
            .map(|l| (l.drawing, &l.surface.tiles))
            .chain(self.cels.iter().map(|(&d, t)| (d, t)))
            .collect();
        // (a drawing on a layer and kept too: once is enough)
        let mut seen_d = HashSet::new();
        todo.retain(|(d, _)| seen_d.insert(*d));
        let one = |(d, t): &(u32, &TileMap)| relink_tiles(t, &pairs).map(|(t, k)| (*d, t, k));
        #[cfg(not(target_arch = "wasm32"))]
        let done: Vec<(u32, TileMap, usize)> = {
            use rayon::prelude::*;
            todo.par_iter().filter_map(one).collect()
        };
        #[cfg(target_arch = "wasm32")]
        let done: Vec<(u32, TileMap, usize)> = todo.iter().filter_map(one).collect();
        let n: usize = done.iter().map(|x| x.2).sum();
        let drawings: Vec<(u32, TileMap)> = done.into_iter().map(|(d, t, _)| (d, t)).collect();
        let base_one = |&(&d, b): &(&u32, &lines::Base)| {
            let after = lines::transform_base(
                b,
                |t| relink_tiles(t, &pairs).map_or_else(|| t.clone(), |(t, _)| t),
                |k| vec![k],
            );
            (after != *b).then_some((d, after))
        };
        let all_bases: Vec<(&u32, &lines::Base)> = self.bases.iter().collect();
        #[cfg(not(target_arch = "wasm32"))]
        let bases: Vec<(u32, lines::Base)> = {
            use rayon::prelude::*;
            all_bases.par_iter().filter_map(base_one).collect()
        };
        #[cfg(target_arch = "wasm32")]
        let bases: Vec<(u32, lines::Base)> = all_bases.iter().filter_map(base_one).collect();
        if drawings.is_empty() && bases.is_empty() {
            return 0;
        }
        self.perform(Edit::Canvas {
            width: self.width,
            height: self.height,
            drawings,
            masks: Vec::new(),
            texts: Vec::new(),
            bases,
            swaps: Vec::new(),
            colours: None,
        });
        n.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(rgb: [u8; 3], a: f32) -> [u16; 4] {
        premul_fix15(rgb.map(|v| v as f32 / 255.0), a)
    }

    fn rgb_of(p: [u16; 4]) -> [u8; 3] {
        unpremul_srgb(p).0.map(|v| (v * 255.0).round() as u8)
    }

    /// One tile: a fill of `old` on the left, a soft line of `ink` over it down the middle
    /// (its edges blended with the fill), something else on the right.
    fn scene(old: [u8; 3], ink: [u8; 3], other: [u8; 3]) -> TileMap {
        let mut t = hokusai::tile::empty_tile();
        for (y, row) in t.iter_mut().enumerate() {
            for (x, p) in row.iter_mut().enumerate() {
                let _ = y;
                *p = if x < 30 {
                    px(old, 1.0)
                } else if x < 34 {
                    // the line's edge: 25 %, 75 %, 75 %, 25 % ink over the fill
                    let k = [0.25, 0.75, 0.75, 0.25][x - 30];
                    let (a, b) = (f(px(ink, 1.0)), f(px(old, 1.0)));
                    back(std::array::from_fn(|i| k * a[i] + (1.0 - k) * b[i]))
                } else if x < 36 {
                    px(ink, 1.0)
                } else {
                    px(other, 1.0)
                };
            }
        }
        let mut m = TileMap::new();
        m.insert((0, 0), t);
        m
    }

    #[test]
    fn the_colour_changes_and_the_blends_at_its_edges_follow() {
        let (old, new, ink, other) = ([200, 60, 50], [40, 60, 200], [20, 20, 30], [240, 220, 90]);
        let pairs = Pairs {
            list: vec![(old, new)],
        };
        let (t, n) = relink_tiles(&scene(old, ink, other), &pairs).expect("changed");
        let row = &t[&(0, 0)][5];
        assert!(n > 0);
        assert_eq!(rgb_of(row[0]), new);
        assert_eq!(rgb_of(row[29]), new);
        // the line and the other colour stay
        assert_eq!(rgb_of(row[34]), ink);
        assert_eq!(rgb_of(row[50]), other);
        // the line's soft edge: now a blend of the line and the new colour, as it would
        // have been painted over it
        for (x, k) in [(30usize, 0.25f32), (31, 0.75)] {
            let (a, b) = (f(px(ink, 1.0)), f(px(new, 1.0)));
            let want: [f32; 4] = std::array::from_fn(|i| k * a[i] + (1.0 - k) * b[i]);
            let got = f(row[x]);
            assert!(
                (0..4).all(|i| (got[i] - want[i]).abs() < 0.01),
                "x {x}: {got:?} vs {want:?}"
            );
        }
        // nothing of the old colour is left anywhere
        let old_f = f(px(old, 1.0));
        assert!(row.iter().all(|p| {
            let q = f(*p);
            (0..3).map(|i| (q[i] - old_f[i]).abs()).sum::<f32>() > 0.05
        }));
    }

    #[test]
    fn faint_pixels_of_the_colour_keep_their_opacity() {
        let pairs = Pairs {
            list: vec![([200, 60, 50], [40, 60, 200])],
        };
        let p = px([200, 60, 50], 0.3);
        let q = pairs.recolour(p).expect("it's the colour");
        assert_eq!(q[3], p[3]);
        assert_eq!(rgb_of(q), [40, 60, 200]);
        assert!(pairs.recolour(px([90, 60, 50], 1.0)).is_none());
    }

    #[test]
    fn two_colours_swapped_at_once_dont_run_into_each_other() {
        let (a, b) = ([200, 60, 50], [40, 60, 200]);
        let pairs = Pairs {
            list: vec![(a, b), (b, a)],
        };
        let mut t = hokusai::tile::empty_tile();
        t[0][0] = px(a, 1.0);
        t[0][9] = px(b, 1.0);
        let mut m = TileMap::new();
        m.insert((0, 0), t);
        let (out, _) = relink_tiles(&m, &pairs).unwrap();
        assert_eq!(rgb_of(out[&(0, 0)][0][0]), b);
        assert_eq!(rgb_of(out[&(0, 0)][0][9]), a);
    }

    #[test]
    fn a_flat_patch_of_a_close_colour_next_to_it_stays() {
        let (old, close) = ([200, 60, 50], [204, 66, 54]);
        let pairs = Pairs {
            list: vec![(old, [40, 60, 200])],
        };
        let mut t = hokusai::tile::empty_tile();
        for row in t.iter_mut() {
            for (x, p) in row.iter_mut().enumerate() {
                *p = px(if x < 20 { old } else { close }, 1.0);
            }
        }
        let mut m = TileMap::new();
        m.insert((0, 0), t);
        let (out, _) = relink_tiles(&m, &pairs).unwrap();
        for (x, p) in out[&(0, 0)][10].iter().enumerate().skip(21) {
            assert_eq!(rgb_of(*p), close, "x {x}");
        }
    }

    /// A full HD drawing: a filled body with an outline, the rest empty (how long one
    /// drawing takes; `cargo test --release -p krayumi-brush relink_speed -- --ignored`).
    #[test]
    #[ignore = "a timing: run in release"]
    fn relink_speed() {
        let (w, h) = (1920i64, 1080i64);
        let ts = TILE_SIZE as i64;
        let (old, ink) = ([200, 60, 50], [20, 20, 30]);
        let mut m = TileMap::new();
        for ty in 0..h / ts + 1 {
            for tx in 0..w / ts + 1 {
                let mut t = hokusai::tile::empty_tile();
                let mut any = false;
                for (py, row) in t.iter_mut().enumerate() {
                    for (pxx, p) in row.iter_mut().enumerate() {
                        let (x, y) = ((tx * ts + pxx as i64) as f32, (ty * ts + py as i64) as f32);
                        let d = ((x - 960.0).powi(2) / 600.0f32.powi(2)
                            + (y - 540.0).powi(2) / 400.0f32.powi(2))
                        .sqrt();
                        *p = if d < 0.99 {
                            px(old, 1.0)
                        } else if d < 1.01 {
                            px(ink, 1.0)
                        } else {
                            continue;
                        };
                        any = true;
                    }
                }
                if any {
                    m.insert((tx as i32, ty as i32), t);
                }
            }
        }
        let pairs = Pairs {
            list: vec![(old, [40, 60, 200])],
        };
        let t0 = std::time::Instant::now();
        let r = relink_tiles(&m, &pairs);
        eprintln!("one full HD drawing: {:?}", t0.elapsed());
        assert!(r.is_some());
    }
}
