//! Colouring an animation, as the current app's (`colour.ts`, the page's `carryFill`): a
//! fill made with its lines from a line-art layer keeps the colour drawing held exactly as
//! long as the line drawing; with "Carry to next frames" each following line drawing is cut
//! into the shapes its lines close off, and the shape overlapping most with the one filled
//! before gets the same colour. All of it one undo step.

use rayon::prelude::*;

use super::super::Engine;
use super::super::frames::sheet::{Mark, Track};
use crate::state::State;

/// Line pixels (alpha over `min`), grown by `grow` px so small gaps count as closed.
pub fn walls(rgba: &[u8], w: usize, h: usize, min: u8, grow: usize) -> Vec<u8> {
    let wall: Vec<u8> = rgba.par_chunks(4).map(|p| (p[3] > min) as u8).collect();
    if grow == 0 {
        return wall;
    }
    let mut out = vec![0u8; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let (y0, y1) = (y.saturating_sub(grow), (y + grow).min(h - 1));
        for (x, o) in row.iter_mut().enumerate() {
            let (x0, x1) = (x.saturating_sub(grow), (x + grow).min(w - 1));
            *o = (y0..=y1).any(|yy| wall[yy * w + x0..=yy * w + x1].contains(&1)) as u8;
        }
    });
    out
}

/// The shapes between the walls: each pixel's shape (0: a wall), and each shape's size.
pub fn regions(wall: &[u8], w: usize) -> (Vec<u32>, Vec<u32>) {
    let n = wall.len();
    let mut labels = vec![0u32; n];
    let mut sizes = vec![0u32];
    let mut stack: Vec<usize> = Vec::new();
    let mut next = 1;
    for start in 0..n {
        if wall[start] != 0 || labels[start] != 0 {
            continue;
        }
        stack.push(start);
        labels[start] = next;
        let mut count = 0;
        while let Some(i) = stack.pop() {
            count += 1;
            let x = i % w;
            let mut visit = |j: usize| {
                if wall[j] == 0 && labels[j] == 0 {
                    labels[j] = next;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if i >= w {
                visit(i - w);
            }
            if i + w < n {
                visit(i + w);
            }
        }
        sizes.push(count);
        next += 1;
    }
    (labels, sizes)
}

/// Every pixel of shape `label` (as indices).
pub fn pixels_of(labels: &[u32], label: u32) -> Vec<u32> {
    (0..labels.len() as u32)
        .filter(|&i| labels[i as usize] == label)
        .collect()
}

/// The shape that matches `prev` best (overlap over union), and how well (0–1).
pub fn best_match(labels: &[u32], sizes: &[u32], prev: &[u32]) -> (u32, f32) {
    let mut overlap: std::collections::HashMap<u32, u32> = Default::default();
    for &i in prev {
        let l = labels[i as usize];
        if l != 0 {
            *overlap.entry(l).or_default() += 1;
        }
    }
    let mut best = (0, 0.0);
    let mut keys: Vec<_> = overlap.into_iter().collect();
    keys.sort_unstable();
    for (l, o) in keys {
        let score = o as f32 / (prev.len() as f32 + sizes[l as usize] as f32 - o as f32);
        if score > best.1 {
            best = (l, score);
        }
    }
    best
}

/// A point well inside the shape: its pixel nearest the middle of where it overlaps `prev`.
pub fn seed_in(labels: &[u32], label: u32, prev: &[u32], w: usize) -> Option<(u32, u32)> {
    let ins: Vec<(f64, f64)> = prev
        .iter()
        .filter(|&&i| labels[i as usize] == label)
        .map(|&i| ((i as usize % w) as f64, (i as usize / w) as f64))
        .collect();
    if ins.is_empty() {
        return None;
    }
    let n = ins.len() as f64;
    let (cx, cy) = ins
        .iter()
        .fold((0.0, 0.0), |a, p| (a.0 + p.0 / n, a.1 + p.1 / n));
    let best = ins.iter().min_by(|a, b| {
        let da = (a.0 - cx).powi(2) + (a.1 - cy).powi(2);
        let db = (b.0 - cx).powi(2) + (b.1 - cy).powi(2);
        da.total_cmp(&db)
    })?;
    Some((best.0 as u32, best.1 as u32))
}

/// The colour drawing for the line drawing exposed on `frame`: held exactly as long as the
/// line drawing. One already there for just that span is kept (stretched over the span);
/// one shared with other spans is copied (`make(drawing)`); none: a new one (`make(0)`).
/// It, or 0 when there's no line drawing there.
pub fn colour_for(
    colour: &mut Track,
    line: &Track,
    frame: u32,
    make: &mut dyn FnMut(u32) -> u32,
) -> u32 {
    let Some((i, s)) = line.at(frame) else {
        return 0;
    };
    if line.cels[i].drawing == 0 {
        return 0;
    }
    let e = s + line.cels[i].hold;
    let mut f = colour.spell(e);
    let (s, e) = (s as usize, e as usize);
    let in_span: Vec<u32> = f[s..e].iter().map(|x| x.0).filter(|&d| d != 0).collect();
    let outside: std::collections::HashSet<u32> = f[..s]
        .iter()
        .chain(&f[e..])
        .map(|x| x.0)
        .filter(|&d| d != 0)
        .collect();
    let own = if f[s].0 != 0 && !outside.contains(&f[s].0) {
        Some(f[s].0)
    } else {
        in_span.iter().copied().find(|d| !outside.contains(d))
    };
    let mark = f[s].1;
    let d = own.unwrap_or_else(|| make(in_span.first().copied().unwrap_or(0)));
    for x in &mut f[s..e] {
        *x = (d, if mark == Mark::None { Mark::None } else { mark });
    }
    colour.unspell(&f);
    d
}

/// Where the line drawings after `frame` start, up to frame `last` (in order).
pub fn line_starts_after(line: &Track, frame: u32, last: u32) -> Vec<u32> {
    line.spans()
        .into_iter()
        .filter(|(s, c)| c.drawing != 0 && *s > frame && *s <= last)
        .map(|(s, _)| s)
        .collect()
}

/// The tone-vector layers right above `reference` (their stage "tone"), for a fill on a
/// layer in the shade stage: its shapes are cut by them too.
pub(super) fn tone_layers(e: &Engine, s: &State, layer: u32, reference: u32) -> Vec<u32> {
    if s.stages.get(&layer).map(String::as_str) != Some("shade") {
        return Vec::new();
    }
    let ls = e.painter.layers();
    let Some(at) = ls.iter().position(|l| l.id == reference) else {
        return Vec::new();
    };
    ls[at + 1..]
        .iter()
        .take_while(|l| s.stages.get(&l.id).map(String::as_str) == Some("tone"))
        .map(|l| l.id)
        .collect()
}

/// The shapes of a line drawing (with its tone lines' drawings): labels and sizes.
fn shapes_of(e: &mut Engine, drawings: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let mut wall = vec![0u8; w * h];
    for &d in drawings.iter().filter(|&&d| d != 0) {
        let rgba = e.drawing_rgba(d);
        let wl = walls(&rgba, w, h, 96, 1);
        wall.par_iter_mut().zip(wl).for_each(|(a, b)| *a |= b);
    }
    regions(&wall, w)
}

/// After a fill at `at` with its lines from the reference layer: the colour drawing is
/// held as long as the line drawing; with "Carry to next frames", the same shape in each
/// following line drawing (to the loop range's end, or the cut's) gets the colour too.
pub fn carry(e: &mut Engine, s: &mut State, at: (u32, u32)) {
    let reference = s.tooling.fill_ref;
    let c = e.painter.active_layer();
    let track = |s: &State, id: u32| s.sheet.tracks.iter().position(|t| t.layer == id);
    let (Some(ci), Some(li)) = (track(s, c), track(s, reference)) else {
        return;
    };
    if c == reference || s.sheet.tracks[ci].kind != 'C' || s.sheet.tracks[li].kind != 'C' {
        return;
    }
    let f0 = s.frame;
    let line = s.sheet.tracks[li].clone();
    let mut make = |from: u32| {
        if from != 0 {
            e.painter.copy_drawing(from)
        } else {
            e.painter.new_drawing()
        }
    };
    colour_for(&mut s.sheet.tracks[ci], &line, f0, &mut make);
    // (the change goes with the fill's step)
    e.frames.undo.join = true;
    if !s.tooling.fill_across {
        return;
    }
    let d0 = line.drawing_at(f0);
    if d0 == 0 {
        return;
    }
    let tones = tone_layers(e, s, c, reference);
    let tones_at = |s: &State, f: u32| -> Vec<u32> {
        tones
            .iter()
            .filter_map(|id| s.sheet.tracks.iter().find(|t| t.layer == *id))
            .map(|t| t.drawing_at(f))
            .collect()
    };
    let w = e.painter.width() as usize;
    let mut ds = vec![d0];
    ds.extend(tones_at(s, f0));
    let (labels, _) = shapes_of(e, &ds);
    let first = labels[at.1 as usize * w + at.0 as usize];
    if first == 0 {
        return;
    }
    let prev = pixels_of(&labels, first);
    let cut_end = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind == 'C')
        .map(|t| t.end())
        .max()
        .unwrap_or(1)
        .saturating_sub(1);
    let last = match s.sheet.loop_range {
        Some((a, b)) if f0 <= a.max(b) => a.max(b),
        _ => cut_end,
    };
    let (rgb, opacity) = (super::rgb(s), super::opacity(s));
    let (tol, grow, gap) = (
        s.tooling.fill_tolerance,
        if s.panel.fill_under { 2 } else { 0 },
        if s.panel.close_gaps { 3 } else { 0 },
    );
    // the next frames one a tick, the window drawn between (the current app's "Carrying
    // the fill… frame n")
    e.tools.carry = Some(Carry {
        c,
        ci,
        reference,
        line: line.clone(),
        tones,
        starts: line_starts_after(&line, f0, last).into(),
        parts: vec![(prev, rgb)],
        opacity,
        tol,
        grow,
        gap,
        done: 0,
        skipped: 0,
        joins: true,
    });
}

/// The Fill's settings' item that colours the rest of the cut from this drawing (S9-T01).
pub const COLOUR_CUT: &str = "Colour the rest of the cut";

/// The last frame a carry goes to from `f0`: the loop range's end, or the cut's.
fn carry_end(s: &State, f0: u32) -> u32 {
    let cut_end = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind == 'C')
        .map(|t| t.end())
        .max()
        .unwrap_or(1)
        .saturating_sub(1);
    match s.sheet.loop_range {
        Some((a, b)) if f0 <= a.max(b) => a.max(b),
        _ => cut_end,
    }
}

/// Fill once, colour the cut (S9-T01): every shape of this frame's line drawing (the Fill's
/// Lines from layer) that's coloured on the active colour layer is carried to the same
/// shape in each later line drawing (to the loop range's end, or the cut's), a frame a
/// tick, as Carry to next frames carries one fill. All of it one undo step. Whether it
/// started.
pub fn colour_cut(e: &mut Engine, s: &mut State) -> bool {
    let reference = s.tooling.fill_ref;
    let c = e.painter.active_layer();
    let track = |s: &State, id: u32| s.sheet.tracks.iter().position(|t| t.layer == id);
    let (Some(ci), Some(li)) = (track(s, c), track(s, reference)) else {
        s.project.note =
            "Pick the colour layer, and set the Fill's Lines from to the vector layer, first."
                .into();
        return false;
    };
    if c == reference || s.sheet.tracks[ci].kind != 'C' || s.sheet.tracks[li].kind != 'C' {
        s.project.note = "Pick the colour layer (not the lines), with the Fill's Lines from set to the vector layer.".into();
        return false;
    }
    let f0 = s.frame;
    let line = s.sheet.tracks[li].clone();
    let (d0, cd0) = (line.drawing_at(f0), s.sheet.tracks[ci].drawing_at(f0));
    if d0 == 0 || cd0 == 0 {
        s.project.note =
            "Colour this drawing first: its colours are carried to the rest of the cut.".into();
        return false;
    }
    let tones = tone_layers(e, s, c, reference);
    let mut ds = vec![d0];
    ds.extend(
        tones
            .iter()
            .filter_map(|id| s.sheet.tracks.iter().find(|t| t.layer == *id))
            .map(|t| t.drawing_at(f0)),
    );
    let (labels, sizes) = shapes_of(e, &ds);
    super::super::frames::load_drawings(e, &[cd0]);
    let col = e.drawing_rgba(cd0);
    // each shape: its pixels, and the colour most of it has (when most of it has one)
    let mut pixels: std::collections::HashMap<u32, Vec<u32>> = Default::default();
    let mut counts: std::collections::HashMap<(u32, [u8; 3]), u32> = Default::default();
    for (i, &l) in labels.iter().enumerate() {
        if l == 0 {
            continue;
        }
        pixels.entry(l).or_default().push(i as u32);
        if let Some(p) = col.get(i * 4..i * 4 + 4)
            && p[3] >= 128
        {
            *counts.entry((l, [p[0], p[1], p[2]])).or_default() += 1;
        }
    }
    let mut best: std::collections::BTreeMap<u32, ([u8; 3], u32)> = Default::default();
    for ((l, rgb), n) in counts {
        let b = best.entry(l).or_insert((rgb, 0));
        if n > b.1 || (n == b.1 && rgb < b.0) {
            *b = (rgb, n);
        }
    }
    let parts: Vec<(Vec<u32>, [u8; 3])> = best
        .into_iter()
        .filter(|(l, (_, n))| *n * 2 >= sizes[*l as usize])
        .filter_map(|(l, (rgb, _))| Some((pixels.remove(&l)?, rgb)))
        .collect();
    if parts.is_empty() {
        s.project.note = "Nothing coloured here yet: fill the shapes of this drawing first.".into();
        return false;
    }
    let last = carry_end(s, f0);
    let starts: std::collections::VecDeque<u32> = line_starts_after(&line, f0, last).into();
    if starts.is_empty() {
        s.project.note = "There are no later drawings in this cut to colour.".into();
        return false;
    }
    e.tools.carry = Some(Carry {
        c,
        ci,
        reference,
        line,
        tones,
        starts,
        parts,
        opacity: 1.0,
        tol: s.tooling.fill_tolerance,
        grow: if s.panel.fill_under { 2 } else { 0 },
        gap: if s.panel.close_gaps { 3 } else { 0 },
        done: 0,
        skipped: 0,
        joins: false,
    });
    true
}

/// A fill being carried through the next frames.
#[derive(Debug, Clone)]
pub struct Carry {
    c: u32,
    ci: usize,
    reference: u32,
    line: Track,
    tones: Vec<u32>,
    starts: std::collections::VecDeque<u32>,
    /// each shape carried: where it was in the drawing before, and its colour
    parts: Vec<(Vec<u32>, [u8; 3])>,
    opacity: f32,
    tol: f32,
    grow: u32,
    gap: u32,
    done: u32,
    skipped: u32,
    /// the first fill joins the step before it (a fill being carried: that fill's)
    joins: bool,
}

/// Each frame: the fill carried onto the next line drawing (all of it one undo step).
/// Whether it's still going.
pub fn carry_tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(mut k) = e.tools.carry.take() else {
        return false;
    };
    let w = e.painter.width() as usize;
    let tones_at = |s: &State, f: u32| -> Vec<u32> {
        k.tones
            .iter()
            .filter_map(|id| s.sheet.tracks.iter().find(|t| t.layer == *id))
            .map(|t| t.drawing_at(f))
            .collect()
    };
    let Some(f) = k.starts.pop_front() else {
        super::super::frames::show(e, s);
        if k.joins {
            e.frames.undo.join = true;
        }
        let many = k.parts.len() > 1;
        let n = if many { k.done } else { k.done + 1 };
        s.project.note = format!(
            "{} {} drawing{}{}",
            if many { "Coloured" } else { "Filled on" },
            n,
            if n == 1 { "" } else { "s" },
            if k.skipped > 0 {
                format!(" ({} shapes not found)", k.skipped)
            } else {
                String::new()
            }
        );
        return false;
    };
    s.project.note = format!("Carrying the fill… frame {}", f + 1);
    let mut ds = vec![k.line.drawing_at(f)];
    ds.extend(tones_at(s, f));
    let (labels, sizes) = shapes_of(e, &ds);
    // where each shape went in this drawing
    let seeds: Vec<Option<(u32, (u32, u32))>> = k
        .parts
        .iter()
        .map(|(prev, _)| {
            let (m, score) = best_match(&labels, &sizes, prev);
            (score >= 0.25)
                .then(|| seed_in(&labels, m, prev, w))
                .flatten()
                .map(|seed| (m, seed))
        })
        .collect();
    k.skipped += seeds.iter().filter(|x| x.is_none()).count() as u32;
    if seeds.iter().any(Option::is_some) {
        let mut make = |from: u32| {
            if from != 0 {
                super::super::frames::load_drawings(e, &[from]);
                e.painter.copy_drawing(from)
            } else {
                e.painter.new_drawing()
            }
        };
        let cd = colour_for(&mut s.sheet.tracks[k.ci], &k.line, f, &mut make);
        // that frame's drawings shown on the two layers (and the tones), filled there
        let mut pairs = vec![k.c, cd, k.reference, k.line.drawing_at(f)];
        for (id, d) in k.tones.iter().zip(tones_at(s, f)) {
            pairs.extend([*id, d]);
        }
        super::super::frames::load_drawings(e, &[cd, k.line.drawing_at(f)]);
        e.painter.show_drawings(&pairs);
        let mut refs = vec![k.reference];
        refs.extend(&k.tones);
        let mut filled = false;
        for (part, seed) in k.parts.iter_mut().zip(&seeds) {
            let Some((m, seed)) = *seed else {
                continue;
            };
            if e.painter.fill_from(
                seed.0, seed.1, part.1, k.opacity, k.tol, false, k.grow, k.gap, &refs,
            ) {
                // (one step: every fill after the first joins it; a carried fill's first
                // joins the fill it carries)
                if k.joins {
                    e.painter.join_last_edits();
                }
                k.joins = true;
                filled = true;
            }
            part.0 = pixels_of(&labels, m);
        }
        if filled {
            k.done += 1;
        }
        // (the frame shown again; the timeline's change joins the step)
        super::super::frames::show(e, s);
        if k.joins {
            e.frames.undo.join = true;
        }
    }
    e.tools.carry = Some(k);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::sheet::Cel;

    fn t(cels: &[(u32, u32)]) -> Track {
        let mut t = Track::new(1, 'C');
        t.cels = cels
            .iter()
            .map(|&(d, h)| Cel::new(d, h, Mark::None))
            .collect();
        t
    }

    #[test]
    fn colour_drawings_are_timed_as_the_lines() {
        // (colour.test.ts) none yet: a new one over the line drawing's span
        let line = t(&[(1, 2), (2, 3)]);
        let mut col = t(&[]);
        let mut n = 100;
        let mut make = |from: u32| {
            n += 1;
            assert_eq!(from, 0);
            n
        };
        assert_eq!(colour_for(&mut col, &line, 3, &mut make), 101);
        assert_eq!(
            col.spell(5).iter().map(|x| x.0).collect::<Vec<_>>(),
            [0, 0, 101, 101, 101]
        );
        // one held over two spans: copied for this one
        let mut col = t(&[(7, 5)]);
        let mut make = |from: u32| {
            assert_eq!(from, 7);
            8
        };
        assert_eq!(colour_for(&mut col, &line, 0, &mut make), 8);
        assert_eq!(
            col.spell(5).iter().map(|x| x.0).collect::<Vec<_>>(),
            [8, 8, 7, 7, 7]
        );
        // its own already: kept, stretched
        let mut col = t(&[(0, 2), (9, 1)]);
        let mut make = |_| panic!("not made");
        assert_eq!(colour_for(&mut col, &line, 4, &mut make), 9);
        assert_eq!(
            col.spell(5).iter().map(|x| x.0).collect::<Vec<_>>(),
            [0, 0, 9, 9, 9]
        );
        // no line drawing there
        let mut make = |_| panic!("not made");
        assert_eq!(colour_for(&mut t(&[]), &t(&[(0, 3)]), 1, &mut make), 0);
        assert_eq!(
            line_starts_after(&t(&[(1, 2), (0, 1), (2, 2), (3, 2)]), 0, 4),
            [3]
        );
    }

    #[test]
    fn shapes_and_matches() {
        // a 6×3 picture split by a wall down column 2
        let w = 6;
        let mut wall = vec![0u8; 18];
        for y in 0..3 {
            wall[y * w + 2] = 1;
        }
        let (labels, sizes) = regions(&wall, w);
        assert_eq!(sizes, [0, 6, 9]);
        let right = pixels_of(&labels, labels[5]);
        let (m, score) = best_match(&labels, &sizes, &right);
        assert_eq!((m, score), (labels[5], 1.0));
        assert_eq!(seed_in(&labels, m, &right, w), Some((4, 1)));
        // walls grow by a pixel
        let mut rgba = vec![0u8; 18 * 4];
        rgba[(w + 2) * 4 + 3] = 255;
        let g = walls(&rgba, w, 3, 96, 1);
        assert_eq!(g.iter().filter(|&&v| v == 1).count(), 9);
    }
}

/// The layer with painter id `id` made the active one (the interface's too).
pub fn activate(e: &mut Engine, s: &mut State, id: u32) {
    super::super::frames::sync(e, s);
    if let Some(i) = s.sheet.tracks.iter().position(|t| t.layer == id) {
        s.active_layer = i;
        e.painter.set_active_layer(id);
        super::super::frames::sync(e, s);
    }
}

/// A new plain layer named `name`, made right above `above` (painter id): its id (0: none).
pub(crate) fn layer_above(e: &mut Engine, s: &mut State, above: u32, name: &str) -> u32 {
    activate(e, s, above);
    super::new_named_layer(e, s, name);
    let id = e.painter.active_layer();
    if id == above { 0 } else { id }
}

/// The layer colour goes on for lines on layer `line`: the plain layer right under it, or
/// a new "Colour" layer made there. It, and whether it was made (None: neither).
fn colour_under(e: &mut Engine, s: &mut State, line: u32) -> Option<(u32, bool)> {
    let ls = e.painter.layers();
    let i = ls.iter().position(|l| l.id == line)?;
    let usable = i > 0 && {
        let b = &ls[i - 1];
        b.group() == ls[i].group()
            && !b.props.lines
            && b.props.text.is_empty()
            && b.props.adjust.is_none()
            && !b.props.locked
            && b.props.visible
    };
    if usable {
        return Some((ls[i - 1].id, false));
    }
    let id = layer_above(e, s, line, "Colour");
    if id == 0 {
        return None;
    }
    // (made above the lines: moved under them)
    let at = e
        .painter
        .layers()
        .iter()
        .position(|l| l.id == line)
        .unwrap_or(0);
    if e.painter.move_layer(id, at) {
        e.painter.join_last_edits();
    }
    super::super::frames::sync(e, s);
    Some((id, true))
}

/// Fill on a vector layer (as the current app's, Clip Studio's): the shape is found on the
/// vector layer, the colour goes on the plain layer right under it (a new "Colour" layer if
/// there's none), and the vector layer stays the one drawn on. One undo step.
pub fn fill_under_lines(e: &mut Engine, s: &mut State, at: (u32, u32)) -> bool {
    let line = e.painter.active_layer();
    let depth = e.painter.undo_depth();
    let Some((target, made)) = colour_under(e, s, line) else {
        return false;
    };
    activate(e, s, target);
    let done = e.painter.fill_from(
        at.0,
        at.1,
        super::rgb(s),
        super::opacity(s),
        s.tooling.fill_tolerance,
        false,
        2,
        3,
        &[line],
    );
    if done && made {
        // the new layer and its fill: one step (the timeline's new track with it)
        while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
        e.frames.undo.join = true;
    } else if !done && made {
        while e.painter.undo_depth() > depth && e.painter.undo() {}
    }
    activate(e, s, line);
    if done && made {
        s.project.note = "The colour went on a new Colour layer under the lines.".into();
    }
    done
}

/// Set up colour's tones as chosen (the Fill's settings): the Shadow's, on Multiply, and
/// the Highlight's, on Screen (or Add). Defaults: a cool violet shadow, a warm gold light.
pub const SHADOW_TONES: &[(&str, [u8; 3])] = &[
    ("Cool violet", [0xa8, 0x9b, 0xd9]),
    ("Blue", [0x9d, 0xb0, 0xe0]),
    ("Rose", [0xd9, 0xa0, 0xb4]),
    ("Warm brown", [0xc9, 0xa4, 0x8c]),
];
pub const HIGHLIGHT_TONES: &[(&str, [u8; 3])] = &[
    ("Warm gold", [0xc8, 0xa0, 0x64]),
    ("Pale yellow", [0xe0, 0xd3, 0x8a]),
    ("Peach", [0xe8, 0xa8, 0x80]),
    ("Cool white", [0xb4, 0xc0, 0xd0]),
];

/// A tone as `#rrggbb` (as files and the session keep it).
pub fn tone_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// `#rrggbb` as a tone (None: not one).
pub fn tone_of_hex(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#').filter(|h| h.len() == 6)?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

/// The colour painted with, as a tone.
pub fn tone_of(c: [f32; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// A tone's name among `list` (one of yours: "Your colour").
pub fn tone_name(list: &[(&'static str, [u8; 3])], c: [u8; 3]) -> &'static str {
    list.iter()
        .find(|t| t.1 == c)
        .map_or("Your colour", |t| t.0)
}

/// The tone after `c` in `list` (a click on its choice): the next one, after the last the
/// colour painted with (`brush`), then the first again.
pub fn next_tone(list: &[(&str, [u8; 3])], c: [u8; 3], brush: [u8; 3]) -> [u8; 3] {
    match list.iter().position(|t| t.1 == c) {
        Some(i) if i + 1 < list.len() => list[i + 1].1,
        Some(_) if !list.iter().any(|t| t.1 == brush) => brush,
        _ => list[0].1,
    }
}

/// Layer `id` clipped to the layer under it, in `blend`.
fn clipped(e: &mut Engine, id: u32, blend: brush::Blend) {
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.clip = true;
        p.blend = blend;
        e.painter.set_layer_props(id, p, true);
    }
}

/// The Highlight's blend, as chosen.
fn light_blend(s: &State) -> brush::Blend {
    if s.tooling.light_add {
        brush::Blend::Add
    } else {
        brush::Blend::Screen
    }
}

/// Set up colour layers for the active (line) layer, as the current app's: a Colour layer
/// under it (fills take its lines), Shadow (clipped, multiply) and Highlight (clipped,
/// screen or add) over the colour, each with its tone as chosen, Tone lines right above
/// the lines; each in its stage; the Fill tool picked on the Colour layer. One undo step.
pub fn setup_colour(e: &mut Engine, s: &mut State) {
    let line = e.painter.active_layer();
    let Some(ll) = e.painter.layers().iter().find(|l| l.id == line) else {
        return;
    };
    if ll.props.adjust.is_some() {
        return;
    }
    let name = ll.props.name.clone();
    let depth = e.painter.undo_depth();
    let colour = layer_above(e, s, line, &format!("Colour ({name})"));
    if colour == 0 {
        return;
    }
    let at = e
        .painter
        .layers()
        .iter()
        .position(|l| l.id == line)
        .unwrap_or(0);
    e.painter.move_layer(colour, at);
    super::super::frames::sync(e, s);
    let shadow = layer_above(e, s, colour, &format!("Shadow ({name})"));
    if shadow != 0 {
        clipped(e, shadow, brush::Blend::Multiply);
        s.tones.insert(shadow, s.tooling.shade_tone);
    }
    let highlight = layer_above(e, s, shadow.max(colour), &format!("Highlight ({name})"));
    if highlight != 0 {
        clipped(e, highlight, light_blend(s));
        s.tones.insert(highlight, s.tooling.light_tone);
    }
    let tone = layer_above(e, s, line, &format!("Tone lines ({name})"));
    for (id, st) in [
        (colour, "flats"),
        (shadow, "shade"),
        (highlight, "shade"),
        (tone, "tone"),
    ] {
        if id != 0 {
            s.stages.insert(id, st.into());
        }
    }
    s.stages.entry(line).or_insert_with(|| "clean".into());
    // all of it one step (the timeline's stages and tones join it)
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    activate(e, s, colour);
    s.tooling.fill_ref = line;
    s.tool = crate::state::Tool::Fill;
    s.project.note = "Fill on the Colour layer. Pick Shadow or Highlight and paint: the brush takes their tone. Tone lines (red for shadow, blue for highlight) on Tone lines stop fills on Shadow and Highlight, and Final leaves them out.".into();
}

/// "Add shadow layer" or (`light`) "Add highlight layer" on the active layer: a layer right
/// above it, clipped to it, on Multiply (Screen or Add for light), with the tone chosen in
/// the Fill's settings; picked, the brush in its tone. One undo step.
pub fn add_shade(e: &mut Engine, s: &mut State, light: bool) {
    let base = e.painter.active_layer();
    let Some(l) = e.painter.layers().iter().find(|l| l.id == base) else {
        return;
    };
    if l.props.adjust.is_some() {
        s.project.note = "An adjustment layer has no paint to shade: pick a painted layer.".into();
        return;
    }
    let name = l.props.name.clone();
    let depth = e.painter.undo_depth();
    let kind = if light { "Highlight" } else { "Shadow" };
    let id = layer_above(e, s, base, &format!("{kind} ({name})"));
    if id == 0 {
        return;
    }
    let (blend, tone) = if light {
        (light_blend(s), s.tooling.light_tone)
    } else {
        (brush::Blend::Multiply, s.tooling.shade_tone)
    };
    clipped(e, id, blend);
    s.tones.insert(id, tone);
    // (in a project with stages, it's shading)
    if !s.stages.is_empty() {
        s.stages.insert(id, "shade".into());
    }
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    activate(e, s, id);
    tone_follow(e, s);
}

/// The layer picked changed: a shading layer's tone becomes the colour painted with (each
/// pass; nothing while the same layer stays picked).
pub fn tone_follow(e: &Engine, s: &mut State) {
    let id = e.painter.active_layer();
    if s.tooling.memo.tone_layer == id {
        return;
    }
    s.tooling.memo.tone_layer = id;
    if let Some(&c) = s.tones.get(&id) {
        let v = |k: usize| c[k] as f32 / 255.0;
        s.colour = [v(0), v(1), v(2), 1.0];
        s.colour_name = e.painter.layers().iter().find(|l| l.id == id).map_or_else(
            || "Layer tone".into(),
            |l| format!("{}'s tone", l.props.name),
        );
    }
}

/// Areas smaller than this (px) aren't flatted: specks between close lines.
const SPECK: u32 = 8;

/// Fill all regions: every closed area of the lines flatted at once, each its own colour
/// (golden-angle hues, `colour::shade::flat_colour`), as the Fill clicked in each would
/// (its gap and tolerance, tucked under the lines), leaving out the area round the drawing.
/// The lines are the Fill's Lines from (the colour on the active layer), or with none, the
/// active layer's (the colour on the plain layer under it, a new Colour layer if there's
/// none, as a fill on lines; that layer is then picked, its lines from the line art, so a
/// click with the Fill recolours an area). One undo step; how many areas were filled.
pub fn fill_all(e: &mut Engine, s: &mut State) -> usize {
    let active = e.painter.active_layer();
    let on_lines = e
        .painter
        .layers()
        .iter()
        .any(|l| l.id == active && l.props.lines);
    let reference = s.tooling.fill_ref;
    let has_ref = reference != 0
        && reference != active
        && !on_lines
        && e.painter.layers().iter().any(|l| l.id == reference);
    let gap = if s.panel.close_gaps {
        s.settings.fill_gap_engine()
    } else {
        0
    };
    let tol = s.tooling.fill_tolerance;
    let pick = |k: usize| ::colour::shade::flat_colour(k).map(|v| (v * 255.0).round() as u8);
    let depth = e.painter.undo_depth();
    let n = if has_ref {
        let mut refs = vec![reference];
        refs.extend(tone_layers(e, s, active, reference));
        let grow = if s.panel.fill_under { 2 } else { 0 };
        e.painter.fill_regions(tol, grow, gap, SPECK, &refs, &pick)
    } else {
        let Some((target, made)) = colour_under(e, s, active) else {
            return 0;
        };
        activate(e, s, target);
        let n = e.painter.fill_regions(tol, 2, gap, SPECK, &[active], &pick);
        if n > 0 && made {
            // the new layer and its flats: one step
            while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
        } else if n == 0 && made {
            while e.painter.undo_depth() > depth && e.painter.undo() {}
        }
        if n > 0 {
            // (the flats' layer stays picked, the Fill's lines from the line art: a click
            // recolours an area)
            s.tooling.fill_ref = active;
        } else {
            activate(e, s, active);
        }
        n
    };
    // (a drawing the flats started on a blank frame joins the sheet; the timeline's change
    // goes with the step)
    super::super::frames::sync(e, s);
    if n > 0 {
        e.frames.undo.join = true;
        s.flatted += 1;
    }
    s.project.note = match n {
        0 => "No closed areas to fill: draw lines that close round areas (the Fill's Gaps setting closes small gaps), or pick the vector layer.".into(),
        1 => "Filled 1 area. Click it with the Fill to change its colour.".into(),
        n => format!("Filled {n} areas, each its own colour. Click one with the Fill to change its colour."),
    };
    n
}

/// A colour dropped on the drawing (a swatch dragged there), still adjustable: its Spread
/// slider refills it (the current app's ColorDrop), for a few seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dropped {
    pub at: (f32, f32),
    pub colour: [f32; 4],
    pub tol: f32,
    pub until: std::time::Instant,
}

/// How long the Spread slider stays after a drop or a change.
const DROP_KEEP: std::time::Duration = std::time::Duration::from_secs(6);

/// Fill with `colour` at `at` (document px) as a drop does: inside the selection when it's
/// there, else a fill as the Fill tool's. Whether anything was filled.
pub fn drop_at(e: &mut Engine, s: &mut State, colour: [f32; 4], at: (f32, f32)) -> bool {
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    if at.0 < 0.0 || at.1 < 0.0 || at.0 >= w || at.1 >= h {
        return false;
    }
    let was = s.colour;
    s.colour = colour;
    // (a greyscale project: a colour dropped fills with its grey)
    if s.grey.on {
        s.colour = super::super::greyscale::grey(colour);
    }
    let (x, y) = (at.0 as usize, at.1 as usize);
    let mask = e.painter.selection_mask();
    let done = if !mask.is_empty() && mask[y * w as usize + x] >= 128 {
        e.painter.fill_selection(super::rgb(s), super::opacity(s))
    } else {
        let tol = s.tooling.fill_tolerance;
        let done = super::fill_at(e, s, at);
        if done {
            s.tooling.dropped = Some(Dropped {
                at,
                colour,
                tol,
                until: std::time::Instant::now() + DROP_KEEP,
            });
        }
        done
    };
    s.colour = was;
    done
}

/// The last drop's spread changed: filled again in its place (still one step).
pub fn respread(e: &mut Engine, s: &mut State, tol: f32) {
    let Some(d) = s.tooling.dropped else {
        return;
    };
    if (d.tol - tol).abs() < 1e-4 || !e.painter.undo() {
        return;
    }
    let (was_c, was_t) = (s.colour, s.tooling.fill_tolerance);
    s.colour = d.colour;
    s.tooling.fill_tolerance = tol;
    super::fill_at(e, s, d.at);
    s.colour = was_c;
    s.tooling.fill_tolerance = was_t;
    s.tooling.dropped = Some(Dropped {
        tol,
        until: std::time::Instant::now() + DROP_KEEP,
        ..d
    });
}

/// A colour drop's actions: "Colour drop: r g b a x y" (a swatch let go over the drawing),
/// "Colour drop: spread t", "Colour drop: continue", "Colour drop: done". Whether `name`
/// was one.
pub fn drop_action(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Colour drop: ") else {
        return false;
    };
    let nums: Vec<f32> = rest
        .split(' ')
        .skip(usize::from(rest.starts_with("spread")))
        .filter_map(|v| v.parse().ok())
        .collect();
    match rest.split(' ').next() {
        Some("spread") => {
            if let Some(&t) = nums.first() {
                respread(e, s, t.clamp(0.0, 0.6));
            }
        }
        Some("continue") => {
            s.tooling.drop_continue = s.tooling.dropped.take().map(|d| (d.colour, s.tool));
        }
        Some("done") => {
            s.tooling.dropped = None;
            s.tooling.drop_continue = None;
        }
        _ if nums.len() == 6 => {
            let c = [nums[0], nums[1], nums[2], nums[3]];
            drop_at(e, s, c, (nums[4], nums[5]));
        }
        _ => {}
    }
    true
}

/// After "Continue filling": a press on the drawing fills with the dropped colour (until
/// another tool, or Done). Whether the press was taken.
pub fn drop_continue(e: &mut Engine, s: &mut State, at: (f32, f32)) -> bool {
    let Some((c, tool)) = s.tooling.drop_continue else {
        return false;
    };
    if s.tool != tool || s.tooling.alt {
        s.tooling.drop_continue = None;
        return false;
    }
    drop_at(e, s, c, at);
    s.tooling.dropped = None;
    true
}
