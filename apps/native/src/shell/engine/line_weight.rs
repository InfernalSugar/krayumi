//! Automatic line weight (S15-T07): good line art is thicker on the outside edge of a
//! shape, on the side away from the light and where one line passes in front of another,
//! and tapers at its ends. Done by hand that's slow; here one window does it to a layer's
//! editable strokes (or the lines picked), and every line stays a line: only its widths
//! change, never its pixels, so it can still be reshaped, and a second go starts from the
//! strokes as they are.
//!
//! - **Outer contour:** the drawing's silhouette (everything inked, holes filled) and how
//!   far each point of a line is from its outside: a point on the outside edge is on the
//!   contour.
//! - **Shadow side:** a contour point whose outward side faces away from the light.
//! - **Overlaps:** a line ending against another (a T): the line it ends at passes in
//!   front, and is thicker there.
//! - **Tapered ends.**
//!
//! A width becomes the stroke's own: where the brush widens with pressure, each point's
//! pressure is set so its width is the one wanted (the brush's pressure-to-size curve,
//! inverted), and the stroke's size goes up if pressure alone can't reach it; a brush that
//! doesn't widen with pressure gets one width for the whole stroke.

use std::collections::HashSet;

use hokusai::BrushSetting;
use krayumi_together::lines::{LineStroke, STRIDE};

use super::Engine;
use super::tools::lines_tool;
use crate::state::State;

pub const OPEN: &str = "Line weight…";
pub const UPDATE: &str = "Line weight: update";
pub const APPLY: &str = "Line weight: apply";
pub const CANCEL: &str = "Line weight: cancel";

/// Where the light comes from, clockwise from the top left.
pub const LIGHTS: [(&str, (f32, f32)); 8] = [
    ("top left", (-1.0, -1.0)),
    ("top", (0.0, -1.0)),
    ("top right", (1.0, -1.0)),
    ("right", (1.0, 0.0)),
    ("bottom right", (1.0, 1.0)),
    ("bottom", (0.0, 1.0)),
    ("bottom left", (-1.0, 1.0)),
    ("left", (-1.0, 0.0)),
];

/// The choices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opts {
    pub outer: bool,
    pub shadow: bool,
    pub overlaps: bool,
    pub taper: bool,
    /// how strong (0–2; 1: as designed)
    pub weight: f32,
    /// index into [`LIGHTS`]
    pub light: usize,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            outer: true,
            shadow: false,
            overlaps: true,
            taper: true,
            weight: 1.0,
            light: 0,
        }
    }
}

/// The Line weight window (in [`State::line_weight`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeightUi {
    pub opts: Opts,
    /// the layer's name, and how many lines change
    pub layer: String,
    pub lines: usize,
    /// showing the lines as they were
    pub before: bool,
    pub error: String,
}

/// The engine's side while the window is open: the strokes as they were, which ones, and
/// the silhouette's distance field.
pub struct WeightJob {
    layer: u32,
    before: Vec<LineStroke>,
    picked: Option<HashSet<String>>,
    field: Field,
}

/// How far each pixel of the silhouette is from its outside, on a grid `k` canvas pixels a
/// cell (0 outside).
pub struct Field {
    w: usize,
    h: usize,
    k: f32,
    dist: Vec<f32>,
}

impl Field {
    /// From a drawing's alpha (`w` × `h`, one byte a pixel), at most `most` cells a side.
    pub fn of(alpha: &[u8], w: usize, h: usize, most: usize) -> Field {
        let k = w.max(h).div_ceil(most).max(1);
        let (gw, gh) = (w.div_ceil(k), h.div_ceil(k));
        let mut raw = vec![false; gw * gh];
        for y in 0..h {
            for x in 0..w {
                if alpha[y * w + x] >= 16 {
                    raw[(y / k) * gw + x / k] = true;
                }
            }
        }
        // (grown by a cell, so a hairline gap in an outline doesn't let the outside in)
        let mut ink = raw.clone();
        for y in 0..gh {
            for x in 0..gw {
                if raw[y * gw + x] {
                    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx >= 0 && ny >= 0 && (nx as usize) < gw && (ny as usize) < gh {
                            ink[ny as usize * gw + nx as usize] = true;
                        }
                    }
                }
            }
        }
        // the outside: reached from the edge without crossing ink
        let mut outside = vec![false; gw * gh];
        let mut st: Vec<usize> = Vec::new();
        for x in 0..gw {
            for y in [0, gh - 1] {
                st.push(y * gw + x);
            }
        }
        for y in 0..gh {
            for x in [0, gw - 1] {
                st.push(y * gw + x);
            }
        }
        while let Some(i) = st.pop() {
            if outside[i] || ink[i] {
                continue;
            }
            outside[i] = true;
            let (x, y) = (i % gw, i / gw);
            if x > 0 {
                st.push(i - 1);
            }
            if x + 1 < gw {
                st.push(i + 1);
            }
            if y > 0 {
                st.push(i - gw);
            }
            if y + 1 < gh {
                st.push(i + gw);
            }
        }
        // distance to the outside (two-pass chamfer)
        let big = f32::MAX / 4.0;
        let mut d: Vec<f32> = outside.iter().map(|o| if *o { 0.0 } else { big }).collect();
        let (a, b) = (1.0f32, std::f32::consts::SQRT_2);
        for y in 0..gh {
            for x in 0..gw {
                let i = y * gw + x;
                let mut v = d[i];
                if x > 0 {
                    v = v.min(d[i - 1] + a);
                }
                if y > 0 {
                    v = v.min(d[i - gw] + a);
                    if x > 0 {
                        v = v.min(d[i - gw - 1] + b);
                    }
                    if x + 1 < gw {
                        v = v.min(d[i - gw + 1] + b);
                    }
                }
                d[i] = v;
            }
        }
        for y in (0..gh).rev() {
            for x in (0..gw).rev() {
                let i = y * gw + x;
                let mut v = d[i];
                if x + 1 < gw {
                    v = v.min(d[i + 1] + a);
                }
                if y + 1 < gh {
                    v = v.min(d[i + gw] + a);
                    if x + 1 < gw {
                        v = v.min(d[i + gw + 1] + b);
                    }
                    if x > 0 {
                        v = v.min(d[i + gw - 1] + b);
                    }
                }
                d[i] = v;
            }
        }
        Field {
            w: gw,
            h: gh,
            k: k as f32,
            dist: d,
        }
    }

    fn cell(&self, x: f32, y: f32) -> (usize, usize) {
        (
            ((x / self.k) as isize).clamp(0, self.w as isize - 1) as usize,
            ((y / self.k) as isize).clamp(0, self.h as isize - 1) as usize,
        )
    }

    /// How far (canvas px) the point is from the silhouette's outside.
    pub fn depth(&self, x: f32, y: f32) -> f32 {
        let (cx, cy) = self.cell(x, y);
        self.dist[cy * self.w + cx] * self.k
    }

    /// Which way is out (a unit vector), from the field's slope.
    pub fn outward(&self, x: f32, y: f32) -> (f32, f32) {
        let (cx, cy) = self.cell(x, y);
        let at = |x: usize, y: usize| self.dist[y.min(self.h - 1) * self.w + x.min(self.w - 1)];
        let gx = at(cx + 1, cy) - at(cx.saturating_sub(1), cy);
        let gy = at(cx, cy + 1) - at(cx, cy.saturating_sub(1));
        let n = (gx * gx + gy * gy).sqrt();
        if n < 1e-6 {
            (0.0, 0.0)
        } else {
            // the distance grows inward: out is down the slope
            (-gx / n, -gy / n)
        }
    }
}

/// Each point's width factor, for each stroke (1: as it is).
pub fn factors(strokes: &[LineStroke], field: &Field, o: &Opts) -> Vec<Vec<f32>> {
    let (lx, ly) = LIGHTS[o.light % LIGHTS.len()].1;
    let ln = (lx * lx + ly * ly).sqrt().max(1e-6);
    let light = (lx / ln, ly / ln);
    let pts = |s: &LineStroke| -> Vec<(f32, f32)> {
        s.pts.chunks(STRIDE).map(|p| (p[0], p[1])).collect()
    };
    let all: Vec<Vec<(f32, f32)>> = strokes.iter().map(pts).collect();
    let mut out: Vec<Vec<f32>> = all.iter().map(|p| vec![0.0; p.len()]).collect();
    for (si, s) in strokes.iter().enumerate() {
        if s.erase {
            continue;
        }
        let r = (s.radius as f32).max(0.5);
        for (pi, &(x, y)) in all[si].iter().enumerate() {
            // (the line's own half-width, the silhouette grown a cell, a cell's rounding)
            let on_contour = field.depth(x, y) <= r * 2.0 + field.k * 2.0 + 2.0;
            if o.outer && on_contour {
                out[si][pi] += 0.6;
            }
            if o.shadow && on_contour {
                let (nx, ny) = field.outward(x, y);
                // facing away from where the light comes from
                let facing = -(nx * light.0 + ny * light.1);
                if facing > 0.15 {
                    out[si][pi] += 0.5 * facing;
                }
            }
        }
    }
    // a line that ends against another: the other passes in front, thicker there
    if o.overlaps {
        for (a, pa) in all.iter().enumerate() {
            if pa.len() < 2 || strokes[a].erase {
                continue;
            }
            let ra = strokes[a].radius as f32;
            for end in [pa[0], pa[pa.len() - 1]] {
                for (b, pb) in all.iter().enumerate() {
                    if b == a || pb.len() < 5 || strokes[b].erase {
                        continue;
                    }
                    let rb = strokes[b].radius as f32;
                    let reach = (ra + rb) * 1.6 + 1.0;
                    let Some((j, d)) = pb
                        .iter()
                        .enumerate()
                        .map(|(j, q)| (j, (q.0 - end.0).hypot(q.1 - end.1)))
                        .min_by(|x, y| x.1.total_cmp(&y.1))
                    else {
                        continue;
                    };
                    // (near b's own end, two lines just meet: a corner, not an overlap)
                    let n = pb.len();
                    if d > reach || j < n / 10 || j > n - 1 - n / 10 {
                        continue;
                    }
                    let spread = rb * 6.0 + 4.0;
                    for (k, q) in pb.iter().enumerate() {
                        let dd = (q.0 - pb[j].0).hypot(q.1 - pb[j].1);
                        if dd < spread {
                            out[b][k] = out[b][k].max(0.5 * (1.0 - dd / spread));
                        }
                    }
                }
            }
        }
    }
    // the factor, its strength, and the tapered ends
    for (si, f) in out.iter_mut().enumerate() {
        let p = &all[si];
        let mut along = vec![0f32; p.len()];
        for i in 1..p.len() {
            along[i] = along[i - 1] + (p[i].0 - p[i - 1].0).hypot(p[i].1 - p[i - 1].1);
        }
        let len = along.last().copied().unwrap_or(0.0).max(1e-3);
        for (i, v) in f.iter_mut().enumerate() {
            let mut k = 1.0 + *v * o.weight;
            if o.taper && !strokes[si].erase {
                let t = (along[i].min(len - along[i]) / (len * 0.15)).clamp(0.0, 1.0);
                let smooth = t * t * (3.0 - 2.0 * t);
                k *= 0.3 + 0.7 * smooth;
            }
            *v = k;
        }
    }
    out
}

/// The stroke with each point `f[i]` times as wide, for a brush whose radius (a natural
/// log) follows `curve` with pressure (none: it doesn't). Pressures are set so the width
/// is the one wanted; the stroke's size goes up when the pressure can't reach it.
pub fn reweight(s: &LineStroke, f: &[f32], curve: Option<&dyn Fn(f32) -> f32>) -> LineStroke {
    let mut out = s.clone();
    let n = s.point_count().min(f.len());
    if n == 0 {
        return out;
    }
    // (a brush whose width doesn't follow pressure, or barely: one width, the average)
    let usable = curve.filter(|c| c(1.0) - c(0.0) > 0.2);
    let Some(c) = usable else {
        let mean = f[..n].iter().sum::<f32>() / n as f32;
        out.size = s.size * 2f64.powf(mean.max(0.05).ln() as f64);
        out.radius = s.radius * mean as f64;
        return out;
    };
    let pressure = |i: usize| s.pts[i * STRIDE + 2].clamp(0.0, 1.0);
    // each point's radius (log) wanted
    let want: Vec<f32> = (0..n)
        .map(|i| c(pressure(i)) + f[i].max(0.02).ln())
        .collect();
    let top = c(1.0);
    // what pressure can't reach comes from the size (radius log + extra, extra ≥ 0)
    let extra = want.iter().map(|w| w - top).fold(0.0f32, f32::max);
    for (i, w) in want.iter().enumerate() {
        let target = w - extra;
        // the pressure giving `target` (the curve rises: halve the range)
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if c(mid) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        out.pts[i * STRIDE + 2] = (lo + hi) / 2.0;
    }
    if extra > 0.0 {
        // radius log + extra: size × 2^extra (the size adds its base-2 log)
        out.size = s.size * 2f64.powf(extra as f64);
        out.radius = s.radius * (extra as f64).exp();
    }
    out
}

/// The brush's pressure-to-radius curve (radius as a natural log, less its base), if it
/// has one that rises.
pub fn curve_of(brush: &str) -> Option<Box<dyn Fn(f32) -> f32>> {
    let b = super::brush_by_id(brush)?;
    let m = b
        .get(BrushSetting::Radius)
        .inputs
        .iter()
        .find(|m| m.input == hokusai::BrushInput::Pressure)?
        .clone();
    Some(Box::new(move |p: f32| m.eval(p)))
}

/// Opens the window on the active layer.
pub fn open(e: &mut Engine, s: &mut State) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let li = s.active_layer;
    let layer = s.sheet.tracks.get(li).map_or(0, |t| t.layer);
    let mut ui = WeightUi {
        layer: s.layers.get(li).map_or(String::new(), |l| l.name.clone()),
        opts: s
            .line_weight
            .as_ref()
            .map_or_else(Opts::default, |u| u.opts),
        ..WeightUi::default()
    };
    if !lines_tool::editable(e, layer) {
        ui.error = "This layer's lines can't be changed: line weight works on a vector layer, or on strokes kept editable.".into();
        s.line_weight = Some(ui);
        return;
    }
    let before = lines_tool::strokes_of(e, layer);
    if before.is_empty() {
        ui.error = "There are no lines on this layer yet.".into();
        s.line_weight = Some(ui);
        return;
    }
    let picked: Option<HashSet<String>> = s
        .tooling
        .line_sel
        .as_ref()
        .map(|_| {
            lines_tool::selected(e, s)
                .into_iter()
                .map(|x| x.id)
                .collect()
        })
        .filter(|p: &HashSet<String>| !p.is_empty());
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let d = e.painter.layer_drawing(layer);
    let alpha: Vec<u8> = e.painter.drawing_rgba(d).chunks(4).map(|p| p[3]).collect();
    let field = Field::of(&alpha, w, h, 1024);
    ui.lines = picked.as_ref().map_or(before.len(), |p| p.len());
    e.line_weight = Some(WeightJob {
        layer,
        before,
        picked,
        field,
    });
    s.line_weight = Some(ui);
    update(e, s);
}

/// The lines with the window's choices.
fn weighted(job: &WeightJob, o: &Opts) -> Vec<LineStroke> {
    let f = factors(&job.before, &job.field, o);
    job.before
        .iter()
        .zip(f)
        .map(|(st, fs)| {
            if st.erase || job.picked.as_ref().is_some_and(|p| !p.contains(&st.id)) {
                return st.clone();
            }
            let c = curve_of(&st.brush);
            reweight(st, &fs, c.as_deref())
        })
        .collect()
}

/// Shows the choices (or the lines as they were) live on the layer.
pub fn update(e: &mut Engine, s: &mut State) {
    let (Some(ui), Some(job)) = (s.line_weight.as_ref(), e.line_weight.as_ref()) else {
        return;
    };
    let next = if ui.before {
        job.before.clone()
    } else {
        weighted(job, &ui.opts)
    };
    let layer = job.layer;
    lines_tool::show_live(e, layer, next);
}

/// The actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OPEN => open(e, s),
        UPDATE => update(e, s),
        APPLY => {
            if let Some(ui) = s.line_weight.as_mut() {
                ui.before = false;
            }
            update(e, s);
            lines_tool::keep_live(e);
            e.line_weight = None;
            let n = s.line_weight.take().map_or(0, |u| u.lines);
            s.project.note = format!(
                "Line weight: {n} line{} changed.",
                if n == 1 { "" } else { "s" }
            );
        }
        CANCEL => {
            if e.line_weight.take().is_some() {
                lines_tool::cancel(e, s);
            }
            s.line_weight = None;
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(id: &str, pts: &[(f32, f32)], radius: f64) -> LineStroke {
        LineStroke {
            id: id.into(),
            pts: pts
                .iter()
                .flat_map(|p| [p.0, p.1, 0.5, 0.0, 0.0, 0.01])
                .collect(),
            brush: "test".into(),
            color: "#000000".into(),
            size: 1.0,
            opacity: 1.0,
            radius,
            seed: 1,
            texture: None,
            shape: None,
            link: None,
            reach: None,
            smudge: false,
            erase: false,
            span: None,
            dabs: None,
            clip: Vec::new(),
            feel: None,
        }
    }

    fn circle(cx: f32, cy: f32, r: f32, n: usize) -> Vec<(f32, f32)> {
        (0..=n)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / n as f32;
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    }

    /// A ball drawn as an outline with a line across its middle, the alpha as it'd be
    /// drawn (3 px lines).
    fn ball() -> (Vec<LineStroke>, Field) {
        let (w, h) = (300, 300);
        let mut a = vec![0u8; w * h];
        let mut ink = |x: f32, y: f32| {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let (px, py) = (x as i32 + dx, y as i32 + dy);
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        a[py as usize * w + px as usize] = 255;
                    }
                }
            }
        };
        let outline = circle(150.0, 150.0, 100.0, 120);
        let across: Vec<(f32, f32)> = (0..=40).map(|i| (60.0 + i as f32 * 4.5, 150.0)).collect();
        // (inked densely, so the outline has no gaps)
        for p in circle(150.0, 150.0, 100.0, 1440).iter().chain(&across) {
            ink(p.0, p.1);
        }
        let s = vec![
            stroke("outline", &outline, 2.0),
            stroke("across", &across, 2.0),
        ];
        (s, Field::of(&a, w, h, 1024))
    }

    #[test]
    fn the_outer_contour_gets_thicker_and_inner_lines_dont() {
        let (s, field) = ball();
        let o = Opts {
            taper: false,
            overlaps: false,
            ..Opts::default()
        };
        let f = factors(&s, &field, &o);
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        assert!(mean(&f[0]) > 1.5, "outline {}", mean(&f[0]));
        assert!(mean(&f[1][5..36]) < 1.05, "across {}", mean(&f[1][5..36]));
        // weight 0: nothing changes
        let none = factors(&s, &field, &Opts { weight: 0.0, ..o });
        assert!(none.iter().flatten().all(|v| (*v - 1.0).abs() < 1e-6));
    }

    #[test]
    fn the_shadow_side_is_thicker_than_the_lit_side() {
        let (s, field) = ball();
        let o = Opts {
            outer: false,
            shadow: true,
            overlaps: false,
            taper: false,
            light: 0,
            ..Opts::default()
        };
        let f = factors(&s, &field, &o);
        // the outline's points: angle 0 is the right; the top left (lit) is at 225°, the
        // bottom right (in shadow) at 45°
        let at = |deg: f32| f[0][(deg / 3.0).round() as usize];
        assert!(at(45.0) > 1.3, "bottom right {}", at(45.0));
        assert!((at(225.0) - 1.0).abs() < 0.05, "top left {}", at(225.0));
    }

    #[test]
    fn a_line_ending_against_another_makes_that_one_thicker_there() {
        let (w, h) = (200, 200);
        let field = Field::of(&vec![0u8; w * h], w, h, 1024);
        // a long line across, and one coming down to end on its middle (a T)
        let across: Vec<(f32, f32)> = (0..=50).map(|i| (20.0 + i as f32 * 3.2, 100.0)).collect();
        let down: Vec<(f32, f32)> = (0..=20).map(|i| (100.0, 30.0 + i as f32 * 3.4)).collect();
        let s = vec![stroke("across", &across, 2.0), stroke("down", &down, 2.0)];
        let o = Opts {
            outer: false,
            taper: false,
            ..Opts::default()
        };
        let f = factors(&s, &field, &o);
        assert!(f[0][25] > 1.4, "at the T {}", f[0][25]);
        assert!((f[0][2] - 1.0).abs() < 1e-6, "far from it {}", f[0][2]);
        assert!(
            f[1].iter().all(|v| (*v - 1.0).abs() < 1e-6),
            "the line behind"
        );
    }

    #[test]
    fn ends_taper() {
        let (w, h) = (200, 200);
        let field = Field::of(&vec![0u8; w * h], w, h, 1024);
        let line: Vec<(f32, f32)> = (0..=50).map(|i| (20.0 + i as f32 * 3.0, 100.0)).collect();
        let s = vec![stroke("a", &line, 2.0)];
        let o = Opts {
            outer: false,
            ..Opts::default()
        };
        let f = factors(&s, &field, &o);
        assert!(f[0][0] < 0.35 && f[0][50] < 0.35);
        assert!((f[0][25] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn widths_become_pressures_through_the_brushs_curve() {
        let s = stroke("a", &[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)], 2.0);
        // radius log rises by 1.5 from no pressure to full
        let curve = |p: f32| 1.5 * p - 0.5;
        // half as wide, as it is, twice as wide
        let r = reweight(&s, &[0.5, 1.0, 2.0], Some(&curve));
        let p = |i: usize| r.pts[i * STRIDE + 2];
        assert!((curve(p(0)) - (curve(0.5) + 0.5f32.ln())).abs() < 1e-3);
        assert!((p(1) - 0.5).abs() < 1e-3);
        assert!((curve(p(2)) - (curve(0.5) + 2f32.ln())).abs() < 1e-3);
        assert_eq!(r.size, 1.0, "pressure reached it");
        // past what pressure can do: the size goes up, the shape of the widths kept
        let r = reweight(&s, &[1.0, 1.0, 5.0], Some(&curve));
        assert!(r.size > 1.0);
        let p = |i: usize| r.pts[i * STRIDE + 2];
        assert!((p(2) - 1.0).abs() < 1e-3);
        assert!(curve(p(2)) - curve(p(0)) - 5f32.ln() < 1e-3);
        // a brush that doesn't follow pressure: one width, the average
        let r = reweight(&s, &[1.0, 2.0, 3.0], None);
        assert!((r.size - 2f64.powf(2f64.ln())).abs() < 1e-6);
        assert!(r.pts.chunks(STRIDE).all(|q| q[2] == 0.5));
    }

    fn sheet() -> (Engine, State) {
        use std::time::Instant;
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(320, 320);
        e.tick(&mut s, Instant::now());
        s.tool = crate::state::Tool::Brush;
        s.view.zoom = 1.0;
        s.settings.quick_shape = false;
        s.settings.hold_to_move = false;
        s.settings.hold_to_pick = false;
        s.brush_id = "aotz-007-ink-gpen".into();
        s.set_brush_px(5.0);
        s.colour = [0.0, 0.0, 0.0, 1.0];
        (e, s)
    }

    fn draw(e: &mut Engine, s: &mut State, pts: &[(f32, f32)]) {
        use crate::shell::engine::{Phase, Sample};
        for (i, p) in pts.iter().enumerate() {
            let phase = match i {
                0 => Phase::Down,
                _ if i == pts.len() - 1 => Phase::Up,
                _ => Phase::Move,
            };
            e.pointer(
                s,
                phase,
                Sample {
                    x: p.0,
                    y: p.1,
                    pressure: 0.5,
                    tilt: (0.0, 0.0),
                    ms: i as u32 * 8,
                },
            );
        }
        e.tick(s, std::time::Instant::now());
        e.painter.flush();
    }

    #[test]
    fn one_click_weights_a_drawn_outline_and_every_line_stays_a_line() {
        use crate::state::Action;
        use std::time::Instant;
        let (mut e, mut s) = sheet();
        let act = |e: &mut Engine, s: &mut State, n: &str| {
            e.apply(s, &Action::Other(n.into()));
            e.tick(s, Instant::now());
            e.painter.flush();
        };
        act(&mut e, &mut s, "Layer: new vector layer");
        // a ball's outline (two halves), and a line across its middle
        let half = |from: f32| -> Vec<(f32, f32)> {
            (0..=60)
                .map(|i| {
                    let a = from + std::f32::consts::PI * i as f32 / 60.0;
                    (160.0 + 110.0 * a.cos(), 160.0 + 110.0 * a.sin())
                })
                .collect()
        };
        draw(&mut e, &mut s, &half(0.0));
        draw(&mut e, &mut s, &half(std::f32::consts::PI));
        let across: Vec<(f32, f32)> = (0..=40).map(|i| (90.0 + i as f32 * 3.5, 170.0)).collect();
        draw(&mut e, &mut s, &across);
        let layer = e.painter.active_layer();
        let before = lines_tool::strokes_of(&mut e, layer);
        assert_eq!(before.len(), 3);
        act(&mut e, &mut s, OPEN);
        assert!(
            s.line_weight.as_ref().is_some_and(|u| u.error.is_empty()),
            "{:?}",
            s.line_weight
        );
        act(&mut e, &mut s, APPLY);
        assert!(s.line_weight.is_none());
        let after = lines_tool::strokes_of(&mut e, layer);
        // still three lines, the same ones, at the same places
        assert_eq!(
            after.iter().map(|x| &x.id).collect::<Vec<_>>(),
            before.iter().map(|x| &x.id).collect::<Vec<_>>()
        );
        for (a, b) in after.iter().zip(&before) {
            assert_eq!(a.point_count(), b.point_count());
            assert!(
                a.pts
                    .chunks(STRIDE)
                    .zip(b.pts.chunks(STRIDE))
                    .all(|(p, q)| p[0] == q[0] && p[1] == q[1])
            );
        }
        // the outline wider in its middle than the line across
        let curve = curve_of("aotz-007-ink-gpen").expect("a pressure brush");
        let width = |st: &LineStroke, i: usize| {
            (curve(st.pts[i * STRIDE + 2]) as f64 + (st.size.max(1e-6)).log2()).exp()
        };
        let mid_outline = width(&after[0], 30);
        let mid_across = width(&after[2], 20);
        let was = width(&before[0], 30);
        assert!(mid_outline > was * 1.3, "outline {mid_outline} was {was}");
        assert!(
            mid_outline > mid_across * 1.3,
            "outline {mid_outline} across {mid_across}"
        );
        // and the ends tapered
        assert!(width(&after[2], 0) < mid_across * 0.6);
        // one undo step back
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(lines_tool::strokes_of(&mut e, layer), before);
    }
}
