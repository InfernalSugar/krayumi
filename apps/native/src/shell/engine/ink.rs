//! Three things a brush stroke can do at its ends, as the current app's `PaintCanvas`:
//!
//! - **Snap to ink**: a stroke starts and ends on ink close by (a line's end first, else
//!   the nearest inked pixel), so lines meet with no gap. Its end is found when the pen
//!   lifts: the points that ran on inside the reach go (no overshoot) and the stroke is
//!   drawn again ending exactly there, in the same step.
//! - **Shift+click**: a straight line from where the last stroke ended to the click (as in
//!   Photoshop); the stroke carries on from there.
//! - **Close and fill**: a stroke that ends near where it began fills inside with its
//!   colour, in the same undo step (with symmetry on, its copies too).
use super::{Engine, Keep, tools};
use crate::state::{State, Tool};

/// How near ink has to be to snap to it (screen pixels: the same at any zoom).
pub const INK_SNAP_PX: f32 = 10.0;

/// How near a stroke's end has to come to its start to close (screen pixels).
const CLOSE_PX: f32 = 24.0;

/// A coverage this high (0–255) counts as ink.
const INK_ALPHA: u8 = 96;

/// A point as painted: x, y, pressure, tilt, seconds since the one before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Painted {
    pub x: f32,
    pub y: f32,
    pub p: f32,
    pub tilt: (f32, f32),
    pub dt: f64,
}

/// Where a stroke ended: its layer and drawing (a line from it only on the same), the
/// point and its pressure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastEnd {
    pub layer: u32,
    pub drawing: u32,
    pub x: f32,
    pub y: f32,
    pub p: f32,
}

/// The stroke in progress, for these.
#[derive(Debug, Clone, Default)]
pub struct InkStroke {
    /// its end snaps to ink when the pen lifts
    pub on: bool,
    /// it began with a Shift+click line
    pub line: bool,
    /// where the pen is (the newest point, before steadying)
    pub pen: Option<(f32, f32)>,
    /// it's being drawn again to end on the ink (as given: no snapping)
    pub replaying: bool,
    /// a Shift+press line's: where the pen landed and how far (canvas px) it may wobble
    /// there without painting (a pen's landing and lift, not a stroke on from the line)
    pub line_slop: Option<(f32, f32, f32)>,
}

/// How far (screen px) a pen may wobble where it pressed for a Shift line before the stroke
/// carries on from the line's end.
pub const LINE_SLOP_PX: f32 = 10.0;

/// The ends of the editable lines on a layer's drawing, kept while nothing changes there
/// (the layer, its drawing, the painter's count of history changes: the history's length
/// alone stays the same once it's full).
#[derive(Debug, Clone, Default)]
pub struct EndsCache {
    key: Option<(u32, u32, u64)>,
    ends: Vec<(f32, f32)>,
}

/// The tools a stroke paints with that these work for (a line from the last end).
fn strokes(t: Tool) -> bool {
    matches!(t, Tool::Brush | Tool::Eraser | Tool::Smudge)
}

/// The point of `pts` nearest `p`, if it is within `r`.
pub fn nearest_point(pts: &[(f32, f32)], p: (f32, f32), r: f32) -> Option<(f32, f32)> {
    let mut best = None;
    let mut bd = r;
    for &q in pts {
        let d = (q.0 - p.0).hypot(q.1 - p.1);
        if d <= bd {
            (best, bd) = (Some(q), d);
        }
    }
    best
}

/// The nearest inked pixel (coverage at least [`INK_ALPHA`]) of `alpha` (`w` wide, its top
/// left at `origin`) within `r` of `p`: the middle of that pixel.
pub fn nearest_ink(
    alpha: &[u8],
    w: usize,
    origin: (i32, i32),
    p: (f32, f32),
    r: f32,
) -> Option<(f32, f32)> {
    if w == 0 {
        return None;
    }
    let mut best = None;
    let mut bd = r;
    for (i, &a) in alpha.iter().enumerate() {
        if a < INK_ALPHA {
            continue;
        }
        let c = (
            origin.0 as f32 + (i % w) as f32 + 0.5,
            origin.1 as f32 + (i / w) as f32 + 0.5,
        );
        let d = (c.0 - p.0).hypot(c.1 - p.1);
        if d <= bd {
            (best, bd) = (Some(c), d);
        }
    }
    best
}

/// A stroke's points trimmed where they run on inside `r` of `t` (keeping the first), then
/// carried straight on to `t` in steps of about 2 px at the last pressure.
pub fn end_on(pts: &[Painted], t: (f32, f32), r: f32) -> Vec<Painted> {
    let mut n = pts.len();
    while n > 1 && (pts[n - 1].x - t.0).hypot(pts[n - 1].y - t.1) <= r {
        n -= 1;
    }
    let mut out = pts[..n].to_vec();
    let Some(&last) = out.last() else {
        return out;
    };
    let len = (t.0 - last.x).hypot(t.1 - last.y);
    let steps = (len / 2.0).ceil().max(1.0) as usize;
    for k in 1..=steps {
        let f = k as f32 / steps as f32;
        out.push(Painted {
            x: last.x + (t.0 - last.x) * f,
            y: last.y + (t.1 - last.y) * f,
            p: last.p,
            tilt: last.tilt,
            dt: 0.008,
        });
    }
    out
}

/// Whether a stroke along `pts` closes: it ends within `near` of where it began and is
/// long enough to be a shape (8 points, 4 × `near` along its way).
pub fn closes(pts: &[(f32, f32)], near: f32) -> bool {
    let (Some(a), Some(b)) = (pts.first(), pts.last()) else {
        return false;
    };
    if pts.len() < 8 || (b.0 - a.0).hypot(b.1 - a.1) > near {
        return false;
    }
    let way: f32 = pts
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum();
    way >= near * 4.0
}

impl Engine {
    /// A stroke starting: what these do with it (Snap to ink on, a line from the last end
    /// with Shift), and where it starts (on ink close by, with Snap to ink).
    pub(super) fn ink_begin(&mut self, s: &State, x: f32, y: f32) -> (f32, f32) {
        self.painted.clear();
        if self.ink.replaying {
            return (x, y);
        }
        self.ink = InkStroke::default();
        if self.no_steady || !strokes(s.tool) {
            return (x, y);
        }
        self.ink.on = s.settings.ink_snap
            && s.tool == Tool::Brush
            && !s.tooling.shift
            && !self.painter.is_editing_mask();
        if self.ink.on
            && let Some(t) = self.ink_target(s, (x, y))
        {
            return t;
        }
        (x, y)
    }

    /// The last stroke's end, if a Shift+press now draws a line from it (the same layer
    /// and drawing).
    pub(super) fn line_from(&self, s: &State) -> Option<LastEnd> {
        if self.no_steady || self.ink.replaying || !s.tooling.shift || !strokes(s.tool) {
            return None;
        }
        let layer = self.painter.active_layer();
        let drawing = self.painter.layer_drawing(layer);
        self.last_end
            .filter(|l| l.layer == layer && l.drawing == drawing)
    }

    /// The stroke begun with a straight line from the last stroke's end to `to` (a pen's
    /// first light touch keeps the last pressure); it carries on from `to`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin_with_line(
        &mut self,
        s: &State,
        b: hokusai::Brush,
        from: LastEnd,
        to: (f32, f32),
        pressure: f32,
        tilt: (f32, f32),
        ms: u32,
    ) {
        let pb = if pressure < 0.05 { from.p } else { pressure };
        self.start_stroke(s, b, from.x, from.y, from.p, (0.0, 0.0), ms);
        let Some(b) = self.stroking.take() else {
            return;
        };
        let len = (to.0 - from.x).hypot(to.1 - from.y);
        let n = (len / 2.0).ceil().max(1.0) as usize;
        for k in 1..=n {
            let f = k as f32 / n as f32;
            let x = from.x + (to.0 - from.x) * f;
            let y = from.y + (to.1 - from.y) * f;
            let p = from.p + (pb - from.p) * f;
            self.stroke_point(&b, x, y, p, tilt, 0.004);
            self.together.live_out.point(x, y, p, 4.0);
        }
        self.stroking = Some(b);
        self.stab.reset(Some(super::brushes::stabilizer::Tip {
            x: to.0,
            y: to.1,
            p: pb,
        }));
        if let Some(t) = &mut self.tap {
            t.moved = true;
        }
        self.ink.line = true;
    }

    /// The ink near `p` to join: a line's end (or the Pen path's points) first, else the
    /// nearest inked pixel of the layer as it was before this stroke.
    pub fn ink_target(&mut self, s: &State, p: (f32, f32)) -> Option<(f32, f32)> {
        let r = INK_SNAP_PX / s.view.zoom.max(0.01);
        let layer = self.painter.active_layer();
        let key = (
            layer,
            self.painter.layer_drawing(layer),
            self.painter.edits(),
        );
        if self.ink_ends.key != Some(key) {
            let mut ends = Vec::new();
            if tools::lines_tool::editable(self, layer) {
                for st in tools::lines_tool::strokes_of(self, layer) {
                    let (a, b) = super::lines_geom::span_of(&st);
                    let at = |i: usize| (st.pts[i * 6], st.pts[i * 6 + 1]);
                    match b.saturating_sub(a) {
                        0 => {}
                        1 => ends.push(at(a)),
                        _ => ends.extend([at(a), at(b - 1)]),
                    }
                }
            }
            self.ink_ends = EndsCache {
                key: Some(key),
                ends,
            };
        }
        let mut ends: Vec<(f32, f32)> = s.tooling.pen.anchors.iter().map(|a| a.p).collect();
        ends.extend_from_slice(&self.ink_ends.ends);
        if let Some(q) = nearest_point(&ends, p, r) {
            return Some(q);
        }
        let reach = r.ceil() as i32 + 1;
        let (x0, y0) = (p.0.floor() as i32 - reach, p.1.floor() as i32 - reach);
        let (x1, y1) = (
            p.0.floor() as i32 + reach + 1,
            p.1.floor() as i32 + reach + 1,
        );
        let alpha = self.painter.alpha_before_stroke(layer, x0, y0, x1, y1);
        nearest_ink(&alpha, (x1 - x0) as usize, (x0, y0), p, r)
    }

    /// The pen lifting, before the stroke ends: with Snap to ink, its end onto ink close by
    /// (the stroke drawn again to end exactly there).
    pub(super) fn ink_end(&mut self, s: &State) {
        if !self.ink.on || self.ink.replaying || self.stroking.is_none() || self.shape.snapped {
            return;
        }
        self.release_held();
        let Some(pen) = self.ink.pen else {
            return;
        };
        let Some(t) = self.ink_target(s, pen) else {
            return;
        };
        let mut pts = std::mem::take(&mut self.painted);
        pts.extend(self.stab.catch_up(4.0).into_iter().map(|q| Painted {
            x: q.x,
            y: q.y,
            p: q.p,
            tilt: (0.0, 0.0),
            dt: 0.004,
        }));
        if pts.is_empty() {
            return;
        }
        let pts = end_on(&pts, t, INK_SNAP_PX / s.view.zoom.max(0.01));
        self.abandon_stroke();
        // again, as it was painted: no steadying (it's steady already), no guide holding it
        self.ink.replaying = true;
        self.no_steady = true;
        let first = pts[0];
        self.down(s, first.x, first.y, first.p, first.tilt, 0);
        self.no_steady = false;
        self.keep = Keep::Free;
        let mut ms = 0u32;
        for q in &pts[1..] {
            ms += (q.dt * 1000.0).round().max(1.0) as u32;
            self.moved(q.x, q.y, q.p, q.tilt, ms);
        }
        self.ink.replaying = false;
    }

    /// Whether Shift pressed now straightens the stroke under way: a free stroke of the
    /// Brush, the Eraser or Smudge (not one held to a guide or already straight, a Shift+click
    /// line, a snapped shape).
    pub(super) fn can_straighten(&self, s: &State) -> bool {
        self.stroking.is_some()
            && matches!(self.keep, Keep::Free)
            && strokes(s.tool)
            && !self.ink.line
            && !self.ink.replaying
            && !self.shape.snapped
            && !self.painted.is_empty()
    }

    /// Shift pressed during a stroke (the current app's): the stroke drawn again from where
    /// it began, held straight in 15° steps as a stroke begun with Shift is, then on to `p`.
    pub(super) fn straighten(&mut self, s: &State, p: super::Sample) {
        let first = self.painted[0];
        self.abandon_stroke();
        // (again as begun: no ink snap or line from the last end; Shift: held straight)
        self.ink.replaying = true;
        self.down(s, first.x, first.y, first.p, first.tilt, p.ms);
        self.ink.replaying = false;
        self.moved(p.x, p.y, p.pressure, p.tilt, p.ms);
    }

    /// Whether the stroke ending now fills inside (Close and fill: the Brush's own strokes,
    /// not a line from the last end, a snapped shape or on a shared canvas).
    pub(super) fn closes_now(&self, s: &State) -> bool {
        s.settings.close_fill
            && s.tool == Tool::Brush
            && self.stroking.is_some()
            && !self.ink.line
            && !self.shape.snapped
            && !self.together.live()
            && !self.painter.is_editing_mask()
    }

    /// The stroke has ended: where it ended kept (for Shift+click), and with Close and
    /// fill (`fill`) the inside filled with its colour, in the same step.
    pub(super) fn ink_after(&mut self, s: &State, fill: bool) {
        let Some(end) = self.painted.last().copied() else {
            return;
        };
        if strokes(s.tool) {
            let layer = self.painter.active_layer();
            self.last_end = Some(LastEnd {
                layer,
                drawing: self.painter.layer_drawing(layer),
                x: end.x,
                y: end.y,
                p: end.p,
            });
        }
        if !fill {
            return;
        }
        let pts: Vec<(f32, f32)> = self.painted.iter().map(|q| (q.x, q.y)).collect();
        if !closes(&pts, CLOSE_PX / s.view.zoom.max(0.01)) {
            return;
        }
        let shapes = tools::with_symmetry(s, pts);
        let (w, h) = (
            self.painter.width() as usize,
            self.painter.height() as usize,
        );
        let (mask, any) = tools::geom::coverage(&shapes, w, h, false);
        if any {
            self.painter
                .fill_mask(&mask, tools::rgb(s), tools::opacity(s));
            self.painter.join_last_edits();
        }
    }

    /// Where the pointer is over the document (`at`, none: off it) between strokes: the
    /// ink a stroke would join there, and the Shift+click line's preview.
    pub fn ink_hover(&mut self, s: &mut State, at: Option<(f32, f32)>) {
        let hover = at.filter(|_| !self.is_stroking() && strokes(s.tool));
        let line = hover.filter(|_| s.tooling.shift).and_then(|p| {
            let from = self.line_from(s)?;
            // (on the grid's crossings with the grid on, else in 15° steps from the end)
            let to = if s.tooling.guides.grid.on {
                let q = tools::guides::snap_to_grid(&s.tooling.guides, [p.0, p.1]);
                (q[0], q[1])
            } else {
                tools::snap_angle((from.x, from.y), p, tools::SNAP_DEG)
            };
            Some([from.x, from.y, to.0, to.1])
        });
        s.tooling.line_hover = line;
        // (not on a mask: a stroke there doesn't snap, as the current app's)
        let ink = s.settings.ink_snap && s.tool == Tool::Brush && !self.painter.is_editing_mask();
        s.tooling.ink_mark = match (self.is_stroking(), hover) {
            _ if !ink => None,
            (true, _) if self.ink.on => self.ink.pen.and_then(|p| self.ink_target(s, p)),
            (false, Some(p)) if !s.tooling.shift => self.ink_target(s, p),
            _ => None,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f32, y: f32) -> Painted {
        Painted {
            x,
            y,
            p: 0.5,
            tilt: (0.0, 0.0),
            dt: 0.008,
        }
    }

    #[test]
    fn the_nearest_point_within_reach() {
        let pts = [(0.0, 0.0), (10.0, 0.0), (4.0, 3.0)];
        assert_eq!(nearest_point(&pts, (5.0, 3.0), 2.0), Some((4.0, 3.0)));
        assert_eq!(nearest_point(&pts, (50.0, 50.0), 5.0), None);
    }

    #[test]
    fn the_nearest_inked_pixel_counts_only_ink() {
        // a 5×5 box at (10, 20): faint paint at (11, 21), ink at (14, 24)
        let mut a = vec![0u8; 25];
        a[5 + 1] = 40;
        a[4 * 5 + 4] = 200;
        let got = nearest_ink(&a, 5, (10, 20), (11.0, 21.0), 10.0);
        assert_eq!(got, Some((14.5, 24.5)), "the faint pixel isn't ink");
        assert_eq!(
            nearest_ink(&a, 5, (10, 20), (11.0, 21.0), 3.0),
            None,
            "out of reach"
        );
    }

    #[test]
    fn an_end_on_ink_drops_the_overshoot_and_reaches_it() {
        // along y = 0 to x = 26, ink at x = 24 (reach 4): the points from 20 on go, the
        // line goes on to 24
        let pts: Vec<Painted> = (0..=13).map(|i| pt(i as f32 * 2.0, 0.0)).collect();
        let out = end_on(&pts, (24.0, 0.0), 4.0);
        let last = out.last().unwrap();
        assert_eq!((last.x, last.y), (24.0, 0.0), "it ends on the ink");
        assert!(out.iter().all(|q| q.x <= 24.0), "nothing past it");
        assert!(
            out.windows(2).all(|w| (w[1].x - w[0].x).abs() <= 2.01),
            "no gap"
        );
    }

    #[test]
    fn a_stroke_closes_when_it_comes_back_and_goes_round() {
        let ring: Vec<(f32, f32)> = (0..=40)
            .map(|i| {
                let a = i as f32 / 40.0 * std::f32::consts::TAU;
                (50.0 + 30.0 * a.cos(), 50.0 + 30.0 * a.sin())
            })
            .collect();
        assert!(closes(&ring, 24.0));
        let line: Vec<(f32, f32)> = (0..40).map(|i| (i as f32 * 5.0, 0.0)).collect();
        assert!(!closes(&line, 24.0), "a line that doesn't come back");
        let dab: Vec<(f32, f32)> = (0..20).map(|i| (i as f32 * 0.5, 0.0)).collect();
        assert!(!closes(&dab, 24.0), "too short to be a shape");
    }
}

/// The three at work in the engine, through the pointer as the canvas gives it.
#[cfg(test)]
mod engine_tests {
    use super::super::{Engine, Phase, Sample};
    use crate::state::{State, Tool};

    fn setup() -> (Engine, State) {
        let mut s = State::demo();
        s.tool = Tool::Brush;
        s.view.zoom = 1.0;
        s.settings.editable_strokes = 0;
        s.settings.quick_shape = false;
        s.set_brush_px(6.0);
        (Engine::new(400, 300), s)
    }

    fn at(e: &mut Engine, s: &mut State, phase: Phase, (x, y): (f32, f32), ms: u32) {
        let p = Sample {
            x,
            y,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(s, phase, p);
    }

    /// A stroke through `pts`, pressed at the first and lifted at the last.
    fn stroke(e: &mut Engine, s: &mut State, pts: &[(f32, f32)]) {
        at(e, s, Phase::Down, pts[0], 0);
        for (i, &p) in pts.iter().enumerate().skip(1) {
            at(e, s, Phase::Move, p, i as u32 * 8);
        }
        at(e, s, Phase::Up, *pts.last().unwrap(), pts.len() as u32 * 8);
        e.painter.flush();
    }

    /// Points from `a` to `b` every 2 px.
    fn run(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
        let n = ((b.0 - a.0).hypot(b.1 - a.1) / 2.0).ceil().max(1.0) as usize;
        (0..=n)
            .map(|i| {
                let f = i as f32 / n as f32;
                (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
            })
            .collect()
    }

    /// The active layer's coverage at a pixel.
    fn alpha(e: &Engine, x: i32, y: i32) -> u8 {
        let l = e.painter.active_layer();
        e.painter.alpha_before_stroke(l, x, y, x + 1, y + 1)[0]
    }

    fn ring(c: (f32, f32), r: f32) -> Vec<(f32, f32)> {
        (0..=60)
            .map(|i| {
                let a = i as f32 / 60.0 * std::f32::consts::TAU;
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect()
    }

    #[test]
    fn close_and_fill_fills_a_closed_stroke_in_one_step() {
        let (mut e, mut s) = setup();
        stroke(&mut e, &mut s, &ring((100.0, 100.0), 40.0));
        assert_eq!(alpha(&e, 100, 100), 0, "off: only the outline");
        let steps = e.painter.history_steps().0.len();
        s.settings.close_fill = true;
        stroke(&mut e, &mut s, &ring((250.0, 150.0), 40.0));
        assert!(alpha(&e, 250, 150) > 200, "on: filled inside");
        assert_eq!(
            e.painter.history_steps().0.len(),
            steps + 1,
            "the stroke and its fill: one step"
        );
        assert!(e.painter.undo());
        e.painter.flush();
        assert_eq!(alpha(&e, 250, 150), 0, "undo takes both");
        assert_eq!(alpha(&e, 290, 150), 0);
        // an open stroke doesn't fill
        stroke(&mut e, &mut s, &run((20.0, 250.0), (380.0, 250.0)));
        assert_eq!(alpha(&e, 200, 230), 0, "a line fills nothing");
    }

    #[test]
    fn close_and_fill_is_the_brushs_only() {
        let (mut e, mut s) = setup();
        s.settings.close_fill = true;
        stroke(&mut e, &mut s, &ring((100.0, 100.0), 40.0));
        assert!(alpha(&e, 100, 100) > 200);
        s.tool = Tool::Eraser;
        s.set_brush_px(6.0);
        stroke(&mut e, &mut s, &ring((100.0, 100.0), 20.0));
        assert!(alpha(&e, 100, 100) > 200, "the eraser's ring doesn't fill");
    }

    #[test]
    fn shift_click_draws_a_line_from_the_last_end() {
        let (mut e, mut s) = setup();
        stroke(&mut e, &mut s, &run((40.0, 50.0), (100.0, 50.0)));
        let steps = e.painter.history_steps().0.len();
        assert_eq!(alpha(&e, 200, 150), 0);
        // Shift+click at (300, 250): a line from (100, 50)
        s.tooling.shift = true;
        stroke(&mut e, &mut s, &[(300.0, 250.0)]);
        s.tooling.shift = false;
        for f in [0.25, 0.5, 0.75] {
            let (x, y) = (100.0 + 200.0 * f, 50.0 + 200.0 * f);
            assert!(alpha(&e, x as i32, y as i32) > 100, "on the line at {f}");
        }
        assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
        // and the next Shift+click carries on from there
        s.tooling.shift = true;
        stroke(&mut e, &mut s, &[(300.0, 50.0)]);
        assert!(alpha(&e, 300, 150) > 100, "from the last click's end");
        // another layer: no line from this one's end
        let before = alpha(&e, 200, 250);
        e.last_end = e.last_end.map(|mut l| {
            l.layer = 999;
            l
        });
        stroke(&mut e, &mut s, &[(100.0, 250.0)]);
        assert_eq!(alpha(&e, 200, 250), before, "not across layers");
    }

    #[test]
    fn snap_to_ink_starts_and_ends_on_a_line_close_by() {
        let (mut e, mut s) = setup();
        // a line down at x = 200
        stroke(&mut e, &mut s, &run((200.0, 20.0), (200.0, 280.0)));
        // off: a stroke stopping 8 px short leaves a gap
        stroke(&mut e, &mut s, &run((60.0, 80.0), (192.0, 80.0)));
        assert_eq!(alpha(&e, 195, 80), 0, "off: a gap");
        // on: the same stroke reaches the line, and one starting 8 px off starts on it
        s.settings.ink_snap = true;
        let steps = e.painter.history_steps().0.len();
        stroke(&mut e, &mut s, &run((60.0, 160.0), (192.0, 160.0)));
        // (the pencil is grainy: some coverage all the way, none at all when off)
        assert!(alpha(&e, 195, 160) > 40, "on: it meets the line");
        assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
        stroke(&mut e, &mut s, &run((208.0, 240.0), (340.0, 240.0)));
        assert!(alpha(&e, 205, 240) > 40, "it starts on the line");
        // far from any ink: as drawn
        stroke(&mut e, &mut s, &run((60.0, 280.0), (150.0, 280.0)));
        assert_eq!(alpha(&e, 158, 280), 0, "nothing near: no snap");
    }

    #[test]
    fn the_hover_shows_the_line_and_the_ink() {
        let (mut e, mut s) = setup();
        stroke(&mut e, &mut s, &run((200.0, 20.0), (200.0, 280.0)));
        e.ink_hover(&mut s, Some((50.0, 50.0)));
        assert_eq!((s.tooling.ink_mark, s.tooling.line_hover), (None, None));
        s.tooling.shift = true;
        e.ink_hover(&mut s, Some((50.0, 50.0)));
        let l = s.tooling.line_hover.expect("Shift: the line");
        // (in 15° steps from the last end, (200, 280): (50, 50) is −123°, shown at −120°)
        let a = (l[3] - l[1]).atan2(l[2] - l[0]).to_degrees();
        assert!((a + 120.0).abs() < 0.01, "{a}");
        s.tooling.shift = false;
        s.settings.ink_snap = true;
        e.ink_hover(&mut s, Some((195.0, 100.0)));
        let m = s.tooling.ink_mark.expect("the ink nearby");
        assert!(
            (m.0 - 195.0).abs() < 6.0 && (m.1 - 100.0).abs() < 6.0,
            "{m:?}"
        );
        e.ink_hover(&mut s, None);
        assert_eq!(s.tooling.ink_mark, None, "off the canvas");
    }
}
