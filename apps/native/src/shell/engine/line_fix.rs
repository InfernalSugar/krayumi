//! Line correction on editable strokes (S20-T08, #656), the way inkers clean anime line art
//! in Clip Studio: the strokes picked with Vector select are **smoothed** (a wobble taken out,
//! the ends where they were), **simplified** (fewer, smoother turns: the points that matter
//! kept, a curve drawn through them) and their **ends tapered**; and a **line width brush**
//! thickens or thins strokes only where it's dragged over them.
//!
//! Every change is to the strokes themselves (their points and pressures), so they stay
//! strokes: still editable, drawn again with their own brush. The sliders show the change
//! live and it becomes one undo step when let go; a drag of the width brush is one step too.
//! Widths go through [`line_weight::reweight`]: a brush whose size follows pressure gets
//! new pressures, one that doesn't gets one new size for the stroke.

use std::collections::HashSet;

use krayumi_together::lines::{LineStroke, STRIDE};

use super::Engine;
use super::Phase;
use super::line_weight;
use super::lines_geom as g;
use super::tools::lines_tool;
use crate::state::State;

pub const FIX: &str = "Lines: fix";
pub const FIX_KEEP: &str = "Lines: fix keep";

/// The sliders' values, 0 to 1 each (all 0: as the strokes are).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Fix {
    pub smooth: f32,
    pub simplify: f32,
    pub taper: f32,
    /// a change is showing, not kept yet (the engine's)
    pub live: bool,
}

impl Fix {
    pub fn any(&self) -> bool {
        self.smooth > 0.0 || self.simplify > 0.0 || self.taper > 0.0
    }
}

/// What the width brush does with Vector select.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Width {
    /// no brush: Vector select picks
    #[default]
    Pick,
    Thicker,
    Thinner,
}

impl Width {
    pub const ALL: [Width; 3] = [Width::Pick, Width::Thicker, Width::Thinner];
    pub fn name(self) -> &'static str {
        match self {
            Width::Pick => "Pick",
            Width::Thicker => "Thicker",
            Width::Thinner => "Thinner",
        }
    }
}

/// The sliders' change under way: the layer and its strokes before it (the change is
/// always made from these, so dragging back to 0 puts them back).
#[derive(Debug, Clone)]
pub struct FixJob {
    layer: u32,
    before: Vec<LineStroke>,
    picked: HashSet<String>,
}

/// A drag of the width brush: the strokes as they were, the ones it reached (made dense
/// enough to change width point by point) with each point's width factor, its reach.
#[derive(Debug, Clone)]
pub struct WidthRun {
    layer: u32,
    was: Vec<LineStroke>,
    dense: Vec<Option<(LineStroke, Vec<f32>)>>,
    reach: f32,
    at: g::Pt,
    grow: f32,
}

// ---- the shapes of strokes ----

fn xy(pts: &[f32], i: usize) -> (f32, f32) {
    (pts[i * STRIDE], pts[i * STRIDE + 1])
}

/// Points at most `most` px apart (pressure and the rest in between, straight).
fn dense(pts: &[f32], most: f32) -> Vec<f32> {
    let n = pts.len() / STRIDE;
    if n < 2 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * 2);
    for i in 0..n - 1 {
        let (a, b) = (
            &pts[i * STRIDE..(i + 1) * STRIDE],
            &pts[(i + 1) * STRIDE..(i + 2) * STRIDE],
        );
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        let k = (d / most).ceil().max(1.0) as usize;
        for j in 0..k {
            let t = j as f32 / k as f32;
            out.extend((0..STRIDE).map(|c| a[c] + (b[c] - a[c]) * t));
        }
    }
    out.extend_from_slice(&pts[(n - 1) * STRIDE..n * STRIDE]);
    out
}

/// The wobble taken out: each point drawn towards its neighbours, again and again (more
/// with `amount`), the two ends staying where they are. Pressure smooths a little too.
pub fn smooth(pts: &[f32], amount: f32) -> Vec<f32> {
    let amount = amount.clamp(0.0, 1.0);
    if amount <= 0.0 || pts.len() < 3 * STRIDE {
        return pts.to_vec();
    }
    // (even spacing first, so the smoothing reaches as far along every stroke)
    let mut p = dense(pts, 2.0);
    let n = p.len() / STRIDE;
    if n < 3 {
        return p;
    }
    // reach grows with the amount: up to about 60 px of the stroke
    let passes = (amount * amount * 220.0).round().max(1.0) as usize;
    let mut q = p.clone();
    for _ in 0..passes {
        for i in 1..n - 1 {
            for c in 0..3 {
                let (a, b, m) = (
                    p[(i - 1) * STRIDE + c],
                    p[(i + 1) * STRIDE + c],
                    p[i * STRIDE + c],
                );
                let k = if c == 2 { 0.15 } else { 0.5 };
                q[i * STRIDE + c] = m + k * ((a + b) / 2.0 - m);
            }
        }
        std::mem::swap(&mut p, &mut q);
    }
    p
}

/// Ramer–Douglas–Peucker: the points that keep the line within `tol` px of where it was.
fn keep_points(pts: &[f32], tol: f32) -> Vec<usize> {
    let n = pts.len() / STRIDE;
    if n <= 2 {
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (p, q) = (xy(pts, a), xy(pts, b));
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let len = dx.hypot(dy);
        let (mut far, mut at) = (-1.0f32, a);
        for i in a + 1..b {
            let r = xy(pts, i);
            let d = if len < 1e-6 {
                (r.0 - p.0).hypot(r.1 - p.1)
            } else {
                ((r.0 - p.0) * dy - (r.1 - p.1) * dx).abs() / len
            };
            if d > far {
                far = d;
                at = i;
            }
        }
        if far > tol {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    (0..n).filter(|&i| keep[i]).collect()
}

/// Fewer turns: only the points that matter kept (the more `amount`, the fewer), and a
/// smooth curve drawn through them (Catmull–Rom), so the line has no corners it didn't
/// have. The ends stay.
pub fn simplify(pts: &[f32], amount: f32) -> Vec<f32> {
    let amount = amount.clamp(0.0, 1.0);
    let n = pts.len() / STRIDE;
    if amount <= 0.0 || n < 3 {
        return pts.to_vec();
    }
    let tol = 0.4 + amount * amount * 9.0;
    let k = keep_points(pts, tol);
    if k.len() == n {
        return pts.to_vec();
    }
    let at = |j: isize| -> &[f32] {
        let j = j.clamp(0, k.len() as isize - 1) as usize;
        &pts[k[j] * STRIDE..k[j] * STRIDE + STRIDE]
    };
    let mut out = Vec::new();
    for j in 0..k.len() - 1 {
        let (p0, p1, p2, p3) = (
            at(j as isize - 1),
            at(j as isize),
            at(j as isize + 1),
            at(j as isize + 2),
        );
        let len = (p2[0] - p1[0]).hypot(p2[1] - p1[1]);
        let steps = (len / 2.0).ceil().max(1.0) as usize;
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            for c in 0..STRIDE {
                let v = if c < 2 {
                    0.5 * (2.0 * p1[c]
                        + (-p0[c] + p2[c]) * t
                        + (2.0 * p0[c] - 5.0 * p1[c] + 4.0 * p2[c] - p3[c]) * t2
                        + (-p0[c] + 3.0 * p1[c] - 3.0 * p2[c] + p3[c]) * t3)
                } else {
                    // pressure, tilt and time: straight between the kept points
                    p1[c] + (p2[c] - p1[c]) * t
                };
                out.push(v);
            }
        }
    }
    out.extend_from_slice(&pts[(n - 1) * STRIDE..n * STRIDE]);
    out
}

/// Each point's width factor for ends tapered by `amount`: thin at both ends, full width
/// a stretch in (longer with the amount, never past a third of the stroke).
pub fn taper_factors(pts: &[f32], amount: f32) -> Vec<f32> {
    let n = pts.len() / STRIDE;
    let mut along = vec![0.0f32; n];
    for i in 1..n {
        let (a, b) = (xy(pts, i - 1), xy(pts, i));
        along[i] = along[i - 1] + (b.0 - a.0).hypot(b.1 - a.1);
    }
    let total = along.last().copied().unwrap_or(0.0);
    let amount = amount.clamp(0.0, 1.0);
    let reach = (amount * 90.0).min(total / 3.0).max(1e-3);
    along
        .iter()
        .map(|&d| {
            let e = d.min(total - d);
            let t = (e / reach).clamp(0.0, 1.0);
            let ease = t * t * (3.0 - 2.0 * t);
            1.0 - amount * 0.88 * (1.0 - ease)
        })
        .collect()
}

/// A stroke with the sliders' corrections (smooth, then simplify, then taper): its own
/// stroke (a cut piece made whole), no longer a snapped shape once its points moved.
pub fn corrected(st: &LineStroke, f: &Fix) -> LineStroke {
    if st.erase || !f.any() {
        return st.clone();
    }
    let mut out = g::own_stroke(st);
    if f.smooth > 0.0 || f.simplify > 0.0 {
        let p = smooth(&out.pts, f.smooth);
        out.pts = simplify(&p, f.simplify);
        out.shape = None;
        out.dabs = None;
    }
    if f.taper > 0.0 {
        // (pressure tapers smoothly only with points close enough)
        out.pts = dense(&out.pts, 3.0);
        out.dabs = None;
        let k = taper_factors(&out.pts, f.taper);
        let c = line_weight::curve_of(&out.brush);
        out = line_weight::reweight(&out, &k, c.as_deref());
    }
    out
}

// ---- the sliders ----

/// The sliders' values shown on the picked strokes (the first change takes the layer's
/// strokes as they are: the change is always made from those).
pub fn fix(e: &mut Engine, s: &mut State) {
    let Some(sel) = s.tooling.line_sel.clone() else {
        s.tooling.line_fix = Fix::default();
        return;
    };
    if e.line_fix.as_ref().is_none_or(|j| j.layer != sel.layer) {
        let before = lines_tool::strokes_of(e, sel.layer);
        e.line_fix = Some(FixJob {
            layer: sel.layer,
            before,
            picked: sel.ids.iter().cloned().collect(),
        });
    }
    let Some(job) = e.line_fix.as_ref() else {
        return;
    };
    let f = s.tooling.line_fix;
    let next: Vec<LineStroke> = job
        .before
        .iter()
        .map(|st| {
            if job.picked.contains(&st.id) {
                corrected(st, &f)
            } else {
                st.clone()
            }
        })
        .collect();
    let layer = job.layer;
    lines_tool::show_live(e, layer, next);
    s.tooling.line_fix.live = true;
}

/// The change shown becomes one undo step, and the sliders go back to 0 (a second go
/// starts from the strokes as they are now).
pub fn keep(e: &mut Engine, s: &mut State) {
    if e.line_fix.take().is_some() {
        lines_tool::keep_live(e);
        if s.tooling.line_fix.any() {
            crate::shell::tour::did(s, "lines:fixed");
        }
    }
    s.tooling.line_fix = Fix::default();
}

// ---- the width brush ----

/// Vector select with the width brush on: a drag over strokes makes them thicker (or
/// thinner) where it passes, most at the pen, nothing at the brush's edge. Live while
/// dragged, one undo step when let go.
pub fn width(e: &mut Engine, s: &mut State, phase: Phase, at: g::Pt) {
    match phase {
        Phase::Down => {
            let layer = e.painter.active_layer();
            if !lines_tool::editable(e, layer) {
                s.project.note = "The line width brush works on editable strokes: a line \
                                  layer's, or a layer's newest (Settings › Editable strokes)."
                    .into();
                return;
            }
            lines_tool::cancel(e, s);
            let was = lines_tool::strokes_of(e, layer);
            let grow = if s.tooling.line_width == Width::Thinner {
                -1.0
            } else {
                1.0
            };
            e.line_width = Some(WidthRun {
                layer,
                dense: vec![None; was.len()],
                was,
                reach: (s.brush_px() / 2.0).max(4.0) * 2.0,
                at,
                grow,
            });
            width(e, s, Phase::Move, at);
        }
        Phase::Move => {
            let Some(run) = e.line_width.as_mut() else {
                return;
            };
            let r = run.reach;
            // how much this move adds: the further the pen went, the more (a press alone
            // adds a little)
            let step = ((at.0 - run.at.0).hypot(at.1 - run.at.1) / r).clamp(0.08, 1.0);
            run.at = at;
            let near = [at.0 - r, at.1 - r, at.0 + r, at.1 + r];
            let mut changed = false;
            for i in 0..run.was.len() {
                let st = &run.was[i];
                if st.erase || !g::touches(g::bounds(st), near) {
                    continue;
                }
                let (d, f) = run.dense[i].get_or_insert_with(|| {
                    let mut own = g::own_stroke(st);
                    own.pts = dense(&own.pts, (r / 6.0).clamp(1.0, 4.0));
                    own.shape = None;
                    own.dabs = None;
                    let n = own.point_count();
                    (own, vec![1.0; n])
                });
                for (j, p) in d.pts.chunks(STRIDE).enumerate() {
                    let dist = (p[0] - at.0).hypot(p[1] - at.1);
                    if dist < r {
                        let w = (1.0 - (dist / r).powi(2)).powi(2);
                        let k = 1.0 + run.grow * 0.12 * w * step;
                        f[j] = (f[j] * k).clamp(0.15, 5.0);
                        changed = true;
                    }
                }
            }
            if !changed {
                return;
            }
            let next: Vec<LineStroke> = run
                .was
                .iter()
                .zip(&run.dense)
                .map(|(st, d)| match d {
                    Some((d, f)) => {
                        let c = line_weight::curve_of(&d.brush);
                        line_weight::reweight(d, f, c.as_deref())
                    }
                    None => st.clone(),
                })
                .collect();
            let layer = run.layer;
            lines_tool::show_live(e, layer, next);
        }
        Phase::Up => {
            if let Some(run) = e.line_width.take() {
                lines_tool::keep_live(e);
                if run.dense.iter().any(Option::is_some) {
                    crate::shell::tour::did(s, "lines:width");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(p: &[(f32, f32)]) -> Vec<f32> {
        p.iter()
            .flat_map(|q| [q.0, q.1, 0.5, 0.0, 0.0, 0.01])
            .collect()
    }

    fn wobbly() -> Vec<f32> {
        pts(&(0..=100)
            .map(|i| {
                let x = i as f32 * 3.0;
                (x, 100.0 + if i % 2 == 0 { 3.0 } else { -3.0 })
            })
            .collect::<Vec<_>>())
    }

    fn wobble(p: &[f32]) -> f32 {
        // how far the points stray from the line through the ends
        let n = p.len() / STRIDE;
        (0..n)
            .map(|i| (p[i * STRIDE + 1] - 100.0).abs())
            .sum::<f32>()
            / n as f32
    }

    #[test]
    fn smoothing_takes_the_wobble_out_and_keeps_the_ends() {
        let p = wobbly();
        let q = smooth(&p, 0.5);
        assert!(
            wobble(&q) < wobble(&p) * 0.2,
            "{} → {}",
            wobble(&p),
            wobble(&q)
        );
        let n = q.len() / STRIDE;
        assert_eq!(xy(&q, 0), xy(&p, 0));
        assert_eq!(xy(&q, n - 1), xy(&p, p.len() / STRIDE - 1));
        // none: as it was
        assert_eq!(smooth(&p, 0.0), p);
    }

    #[test]
    fn simplifying_keeps_the_ends_and_stays_near_the_line() {
        // a quarter circle drawn with a small zigzag
        let p = pts(&(0..=90)
            .map(|i| {
                let a = (i as f32).to_radians();
                let r = 200.0 + if i % 2 == 0 { 1.0 } else { -1.0 };
                (r * a.cos(), r * a.sin())
            })
            .collect::<Vec<_>>());
        let q = simplify(&p, 0.6);
        let n = q.len() / STRIDE;
        assert_eq!(xy(&q, 0), xy(&p, 0));
        assert_eq!(xy(&q, n - 1), xy(&p, 90));
        for i in 0..n {
            let (x, y) = xy(&q, i);
            assert!(
                (x.hypot(y) - 200.0).abs() < 5.0,
                "strayed at {i}: {}",
                x.hypot(y)
            );
        }
        // fewer turns: the zigzag's 90 corners are gone
        let turns = keep_points(&q, 0.9).len();
        assert!(turns < 30, "{turns}");
    }

    #[test]
    fn tapering_thins_only_the_ends() {
        let p = pts(&(0..=100).map(|i| (i as f32 * 4.0, 0.0)).collect::<Vec<_>>());
        let f = taper_factors(&p, 1.0);
        assert!(f[0] < 0.2 && f[100] < 0.2);
        assert!((f[50] - 1.0).abs() < 1e-4);
        assert!(f[5] < f[20]);
        assert!(
            taper_factors(&p, 0.0)
                .iter()
                .all(|v| (*v - 1.0).abs() < 1e-6)
        );
    }
}
