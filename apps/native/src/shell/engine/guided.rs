//! Coach mode: guided drawing (S7-T02 – T06). Help › Coach me through a drawing… takes a
//! picture on a layer (a reference, a guide, a rough of your own), traces its lines
//! (`brush::vectorise`) and puts them in the order an artist draws them, in passes:
//! **gesture** (the one line of the whole thing), **big shapes**, **contours**,
//! **details**, **clean-up**; inside a pass large before small, top before bottom.
//!
//! The picture fades out and a new layer, **Coached drawing**, takes your strokes. The next
//! stroke shows as a ghost (with a dot where it starts and an arrow for its way); you draw
//! it and the app checks it: how far your line strays from the ghost (a chamfer distance),
//! how much of it you covered, and which way you went. Good: the next one comes. Off:
//! Retry (your strokes for it undone), Accept anyway, or Skip. **Ink this stroke** / **Ink
//! this pass** draw the ghost for you through your own brush, its pressure following the
//! line's width, as real strokes you can undo or erase.
//!
//! Pace and detail (Settings kept): the ghost of one stroke, the pass or the whole guide;
//! the start dot and arrow or not; sketch first (from the gesture) or ink first (no
//! gesture, the lines only).

use brush::vectorise::VPoint;

use super::Engine;
use super::tools::colour;
use crate::state::{Action, State, Tool};

/// The Help menu's item.
pub const OPEN: &str = "Coach me through a drawing…";
/// Actions: start on a layer (then its id), close the setup card, check now, retry, accept
/// anyway, skip, ink this stroke, ink this pass, stop (the picture shown again), and the
/// settings: what the ghost shows (then 0–2), hints on/off, sketch or ink first (then 0/1).
pub const START: &str = "Guided: start ";
pub const CLOSE: &str = "Guided: close";
pub const RETRY: &str = "Guided: retry";
pub const ACCEPT: &str = "Guided: accept";
pub const SKIP: &str = "Guided: skip";
pub const INK: &str = "Guided: ink stroke";
pub const INK_PASS: &str = "Guided: ink pass";
pub const STOP: &str = "Guided: stop";
pub const SHOW: &str = "Guided: show ";
pub const HINTS: &str = "Guided: hints";
pub const ORDER: &str = "Guided: order ";
/// The new layer's name.
pub const LAYER_NAME: &str = "Coached drawing";
/// How faint the picture is while you're coached through it.
const FADED: f32 = 0.0;

/// The passes, in drawing order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pass {
    Gesture,
    Shapes,
    Contours,
    Details,
    Cleanup,
}

impl Pass {
    pub fn name(self) -> &'static str {
        match self {
            Pass::Gesture => "Gesture",
            Pass::Shapes => "Big shapes",
            Pass::Contours => "Contours",
            Pass::Details => "Details",
            Pass::Cleanup => "Clean-up",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Pass::Gesture => "One loose line for the flow of the whole thing. Draw it fast.",
            Pass::Shapes => "The big shapes first, lightly: get them placed before anything small.",
            Pass::Contours => "The outlines, more carefully now, over your big shapes.",
            Pass::Details => "The small things inside: features, folds, marks.",
            Pass::Cleanup => "Last touches: the short lines and accents.",
        }
    }
}

/// A stroke to draw: its pass and its centreline (canvas px, with the line's width).
#[derive(Debug, Clone, PartialEq)]
pub struct Guide {
    pub pass: Pass,
    pub pts: Vec<VPoint>,
    pub closed: bool,
}

/// What happened to a guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Drawn,
    Inked,
    Skipped,
}

fn len(p: &[VPoint]) -> f32 {
    p.windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .sum()
}

fn bbox(p: &[VPoint]) -> (f32, f32, f32, f32) {
    p.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(a, b, c, d), q| (a.min(q.x), b.min(q.y), c.max(q.x), d.max(q.y)),
    )
}

/// The way an artist would draw a line: a loop from its top, a flat line from the left,
/// anything else from the top.
fn natural_way(mut p: Vec<VPoint>, closed: bool) -> Vec<VPoint> {
    if p.len() < 2 {
        return p;
    }
    if closed {
        // start at the top: the loop turned to begin there
        let body = &p[..p.len() - 1];
        let top = body
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.y.total_cmp(&b.1.y))
            .map_or(0, |x| x.0);
        let mut out: Vec<VPoint> = body[top..].iter().chain(&body[..top]).copied().collect();
        out.push(out[0]);
        return out;
    }
    let (a, b) = (p[0], p[p.len() - 1]);
    let flat = (b.x - a.x).abs() > (b.y - a.y).abs();
    if (flat && b.x < a.x) || (!flat && b.y < a.y) {
        p.reverse();
    }
    p
}

/// The gesture: one line along the drawing's long axis through its middle, from the ink's
/// points (principal axis, 5th to 95th percentile).
fn gesture(all: &[VPoint]) -> Option<Guide> {
    if all.len() < 8 {
        return None;
    }
    let n = all.len() as f32;
    let (mx, my) = all
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.x / n, y + p.y / n));
    let (mut sxx, mut syy, mut sxy) = (0.0f32, 0.0f32, 0.0f32);
    for p in all {
        let (dx, dy) = (p.x - mx, p.y - my);
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    // no long way (a round thing): no gesture line to give
    let tr = sxx + syy;
    let disc = ((sxx - syy).powi(2) + 4.0 * sxy * sxy).sqrt();
    let (big, small) = ((tr + disc) / 2.0, (tr - disc) / 2.0);
    if big <= 0.0 || small / big > 0.6 {
        return None;
    }
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (ux, uy) = (angle.cos(), angle.sin());
    let mut t: Vec<f32> = all
        .iter()
        .map(|p| (p.x - mx) * ux + (p.y - my) * uy)
        .collect();
    t.sort_by(f32::total_cmp);
    let lo = t[(t.len() as f32 * 0.05) as usize];
    let hi = t[((t.len() as f32 * 0.95) as usize).min(t.len() - 1)];
    if hi - lo < 8.0 {
        return None;
    }
    // a gentle curve: the middle pushed off the axis toward where the ink's weight is
    let side: f32 = all
        .iter()
        .map(|p| -(p.x - mx) * uy + (p.y - my) * ux)
        .sum::<f32>()
        / n;
    let bow = side.clamp(-(hi - lo) * 0.08, (hi - lo) * 0.08);
    let pts: Vec<VPoint> = (0..=24)
        .map(|i| {
            let f = i as f32 / 24.0;
            let along = lo + (hi - lo) * f;
            let off = bow * (std::f32::consts::PI * f).sin();
            VPoint {
                x: mx + ux * along - uy * off,
                y: my + uy * along + ux * off,
                width: 3.0,
            }
        })
        .collect();
    Some(Guide {
        pass: Pass::Gesture,
        pts: natural_way(pts, false),
        closed: false,
    })
}

/// The strokes put in passes and in order (S7-T02). `sketch_first`: the gesture leads;
/// otherwise it's left out.
pub fn order(strokes: Vec<Vec<VPoint>>, sketch_first: bool) -> Vec<Guide> {
    let strokes: Vec<Vec<VPoint>> = strokes.into_iter().filter(|s| s.len() >= 2).collect();
    if strokes.is_empty() {
        return Vec::new();
    }
    let all: Vec<VPoint> = strokes.iter().flatten().copied().collect();
    let (x0, y0, x1, y1) = bbox(&all);
    let big = (x1 - x0).hypot(y1 - y0).max(1.0);
    let mut out: Vec<(Pass, u32, f32, Guide)> = strokes
        .into_iter()
        .filter(|s| len(s) >= 4.0)
        .map(|s| {
            let n = s.len();
            let closed = n > 2 && (s[0].x - s[n - 1].x).hypot(s[0].y - s[n - 1].y) < 1.5;
            let (a, b, c, d) = bbox(&s);
            let size = (c - a).hypot(d - b).max(len(&s) * 0.5);
            let k = size / big;
            let pass = if k >= 0.3 {
                Pass::Shapes
            } else if k >= 0.1 {
                Pass::Contours
            } else if len(&s) >= (0.04 * big).max(12.0) {
                Pass::Details
            } else {
                Pass::Cleanup
            };
            // large before small (bands that halve), then top before bottom
            let band = (big / size.max(1.0)).log2().floor().max(0.0) as u32;
            let pts = natural_way(s, closed);
            (pass, band, b, Guide { pass, pts, closed })
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut guides: Vec<Guide> = Vec::new();
    if sketch_first && let Some(g) = gesture(&all) {
        guides.push(g);
    }
    guides.extend(out.into_iter().map(|x| x.3));
    guides
}

/// A drawn line against its guide (S7-T03).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Check {
    /// mean distance of your line from the guide, px (the chamfer distance)
    pub off: f32,
    /// how much of the guide your line covers, 0–1
    pub covered: f32,
    /// drawn the guide's way (a loop: always)
    pub same_way: bool,
    /// how far off is still good, px
    pub tolerance: f32,
    /// 0–10
    pub score: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// on the line and all of it: the next one
    Good,
    /// on the line so far: keep going
    Partial,
    /// too far off, or the other way
    Off,
}

impl Check {
    pub fn verdict(&self) -> Verdict {
        if self.off > self.tolerance {
            Verdict::Off
        } else if self.covered < 0.75 {
            Verdict::Partial
        } else if !self.same_way {
            Verdict::Off
        } else {
            Verdict::Good
        }
    }
}

/// The guide's points every 2 px.
fn dense(p: &[VPoint]) -> Vec<(f32, f32)> {
    let mut out = vec![(p[0].x, p[0].y)];
    for w in p.windows(2) {
        let k = ((w[1].x - w[0].x).hypot(w[1].y - w[0].y) / 2.0)
            .ceil()
            .max(1.0) as usize;
        for i in 1..=k {
            let f = i as f32 / k as f32;
            out.push((
                w[0].x + (w[1].x - w[0].x) * f,
                w[0].y + (w[1].y - w[0].y) * f,
            ));
        }
    }
    out
}

fn nearest(p: (f32, f32), set: &[(f32, f32)]) -> (f32, usize) {
    set.iter()
        .enumerate()
        .map(|(i, q)| ((p.0 - q.0).hypot(p.1 - q.1), i))
        .fold((f32::MAX, 0), |a, b| if b.0 < a.0 { b } else { a })
}

/// Your strokes (their points, in order) against the guide.
pub fn check(drawn: &[Vec<(f32, f32)>], g: &Guide) -> Check {
    let target = dense(&g.pts);
    let mut widths: Vec<f32> = g.pts.iter().map(|p| p.width).collect();
    widths.sort_by(f32::total_cmp);
    let w = widths.get(widths.len() / 2).copied().unwrap_or(2.0);
    let tolerance = (w * 1.5).max(8.0);
    let pts: Vec<(f32, f32)> = drawn.iter().flatten().copied().collect();
    if pts.is_empty() {
        return Check {
            off: f32::MAX,
            covered: 0.0,
            same_way: true,
            tolerance,
            score: 0.0,
        };
    }
    let off = pts.iter().map(|&p| nearest(p, &target).0).sum::<f32>() / pts.len() as f32;
    let covered = target
        .iter()
        .filter(|&&t| nearest(t, &pts).0 <= tolerance)
        .count() as f32
        / target.len() as f32;
    // the way: where along the guide each stroke starts and ends (by its nearest guide
    // point), summed; a loop can be drawn either way
    let same_way = g.closed || {
        let mut fwd = 0i64;
        for s in drawn.iter().filter(|s| s.len() >= 2) {
            let a = nearest(s[0], &target).1 as i64;
            let b = nearest(s[s.len() - 1], &target).1 as i64;
            fwd += b - a;
        }
        fwd >= 0
    };
    let closeness = (1.0 - (off / (2.0 * tolerance))).clamp(0.0, 1.0);
    let score =
        (10.0 * covered.min(1.0) * closeness * if same_way { 1.0 } else { 0.6 }).clamp(0.0, 10.0);
    Check {
        off,
        covered,
        same_way,
        tolerance,
        score: (score * 10.0).round() / 10.0,
    }
}

/// Coach mode under way.
#[derive(Debug, Clone)]
pub struct Run {
    pub source: u32,
    pub source_name: String,
    /// the picture's opacity before it faded
    pub source_opacity: f32,
    pub layer: u32,
    pub guides: Vec<Guide>,
    pub at: usize,
    pub outcomes: Vec<(Outcome, f32)>,
    /// strokes after this note are for the guide at `at`
    pub note_from: u32,
    /// how many of them the last check saw
    pub seen: usize,
    pub check: Option<Check>,
    /// the last guide finished: its outcome and score (for the card's "✓ Good")
    pub last: Option<(Outcome, f32)>,
    /// the canvas to be fitted beside the card (just started)
    pub fit: bool,
}

impl Run {
    pub fn guide(&self) -> Option<&Guide> {
        self.guides.get(self.at)
    }

    pub fn finished(&self) -> bool {
        self.at >= self.guides.len()
    }
}

/// The setup card and the run (in [`State::guided`]).
#[derive(Debug, Clone, Default)]
pub struct GuidedUi {
    /// the setup card showing
    pub open: bool,
    pub run: Option<Run>,
    /// what went wrong starting (no lines found, …)
    pub error: String,
    /// guides drawn and passed (for practice)
    pub passed: u32,
}

fn last_note(e: &Engine) -> u32 {
    e.strokelog.done.iter().map(|d| d.1).max().unwrap_or(0)
}

/// Your strokes on the coach layer for the guide under way: their points.
fn strokes_since(e: &Engine, r: &Run) -> Vec<Vec<(f32, f32)>> {
    e.strokelog
        .done
        .iter()
        .filter(|d| d.2 && d.1 > r.note_from && d.0.layer == r.layer && !d.0.eraser)
        .map(|d| d.0.points.iter().map(|p| (p.0, p.1)).collect())
        .collect()
}

/// The lines of a picture: is it on paper (mostly opaque: ink is darkness) or on a clear
/// layer (ink is opacity)?
pub fn lines_of(rgba: &[u8], w: usize, h: usize) -> Vec<Vec<VPoint>> {
    let opaque = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 250)
        .count();
    let on_paper = opaque * 2 > w * h;
    let o = super::scan_lines::Opts {
        remove_white: on_paper,
        ..Default::default()
    };
    let ink = super::scan_lines::cleaned(&super::scan_lines::ink_of(rgba, on_paper), w, h, &o);
    brush::vectorise::vectorise(&ink, w, h, 127)
}

fn set_opacity(e: &mut Engine, id: u32, v: f32) {
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.opacity = v;
        e.painter.set_layer_props(id, p, false);
    }
}

/// Coach mode on the picture on layer `source`.
pub fn start(e: &mut Engine, s: &mut State, source: u32) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let Some(l) = e.painter.layers().iter().find(|l| l.id == source) else {
        return;
    };
    let (name, opacity) = (l.props.name.clone(), l.props.opacity);
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let rgba = e.painter.layer_rgba(source);
    let guides = order(lines_of(&rgba, w, h), s.settings.coach_order == 0);
    if guides.is_empty() {
        s.guided.error = format!("No lines found on {name}: pick a layer with a drawing on it.");
        return;
    }
    s.guided.error.clear();
    s.guided.open = false;
    colour::activate(e, s, source);
    let layer = e.painter.add_layer(LAYER_NAME);
    super::frames::sync(e, s);
    colour::activate(e, s, layer);
    set_opacity(e, source, FADED.min(opacity));
    s.tool = Tool::Brush;
    let note_from = last_note(e);
    s.guided.run = Some(Run {
        source,
        source_name: name,
        source_opacity: opacity,
        layer,
        guides,
        at: 0,
        outcomes: Vec::new(),
        note_from,
        seen: 0,
        check: None,
        last: None,
        fit: true,
    });
}

/// The guide under way is finished: the next one.
fn advance(e: &Engine, r: &mut Run, how: Outcome, score: f32) {
    r.outcomes.push((how, score));
    r.last = Some((how, score));
    r.at += 1;
    r.note_from = last_note(e);
    r.seen = 0;
    r.check = None;
}

/// Each loop: your strokes for the guide under way checked as they're finished.
pub fn tick(e: &mut Engine, s: &mut State) {
    let Some(r) = s.guided.run.as_mut() else {
        return;
    };
    if e.strokelog.current.is_some() || r.finished() {
        return;
    }
    // the coach layer deleted: the run ends
    if !e.painter.layers().iter().any(|l| l.id == r.layer) {
        s.guided.run = None;
        return;
    }
    let drawn = strokes_since(e, r);
    if drawn.len() == r.seen {
        return;
    }
    r.seen = drawn.len();
    if drawn.is_empty() {
        r.check = None;
        return;
    }
    let Some(g) = r.guide() else {
        return;
    };
    let c = check(&drawn, g);
    if c.verdict() == Verdict::Good {
        advance(e, r, Outcome::Drawn, c.score);
        s.guided.passed += 1;
    } else {
        r.check = Some(c);
    }
}

/// The guide drawn for you through the brush you have: the line's width as pressure.
fn ink(e: &mut Engine, s: &mut State, g: &Guide) {
    use super::{Phase, Sample};
    let px = s.brush_px().max(1.0);
    let pts = super::scan_lines::densified(&g.pts);
    let sample = |p: &VPoint, ms: u32| Sample {
        x: p.x,
        y: p.y,
        pressure: (p.width / px).clamp(0.15, 1.0),
        tilt: (0.0, 0.0),
        ms,
    };
    s.tool = Tool::Brush;
    let Some(first) = pts.first() else {
        return;
    };
    e.pointer(s, Phase::Down, sample(first, 0));
    for (i, p) in pts.iter().enumerate().skip(1) {
        e.pointer(s, Phase::Move, sample(p, i as u32 * 8));
    }
    let lastp = pts[pts.len() - 1];
    e.pointer(s, Phase::Up, sample(&lastp, pts.len() as u32 * 8));
}

/// Coach mode ends: the picture shown again; your drawing stays.
pub fn stop(e: &mut Engine, s: &mut State) {
    if let Some(r) = s.guided.run.take() {
        set_opacity(e, r.source, r.source_opacity);
        colour::activate(e, s, r.layer);
    }
}

/// The actions; whether `name` was one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OPEN => {
            s.guided.open = true;
            s.guided.error.clear();
        }
        CLOSE => s.guided.open = false,
        STOP => stop(e, s),
        RETRY => {
            if let Some(r) = s.guided.run.as_mut() {
                let n = strokes_since(e, r).len();
                for _ in 0..n {
                    s.actions.push(Action::Undo);
                }
                r.check = None;
            }
        }
        ACCEPT => {
            if let Some(r) = s.guided.run.as_mut()
                && !r.finished()
            {
                let score = r.check.map_or(0.0, |c| c.score);
                advance(e, r, Outcome::Drawn, score);
            }
        }
        SKIP => {
            if let Some(r) = s.guided.run.as_mut()
                && !r.finished()
            {
                advance(e, r, Outcome::Skipped, 0.0);
            }
        }
        INK | INK_PASS => {
            let Some(r) = s.guided.run.clone() else {
                return true;
            };
            let Some(pass) = r.guide().map(|g| g.pass) else {
                return true;
            };
            // (your own strokes for this guide go first: the ink replaces them)
            let mine = strokes_since(e, &r).len();
            for _ in 0..mine {
                e.apply(s, &Action::Undo);
            }
            colour::activate(e, s, r.layer);
            let mut at = r.at;
            while let Some(g) = r.guides.get(at) {
                if g.pass != pass || (name == INK && at > r.at) {
                    break;
                }
                ink(e, s, g);
                if let Some(run) = s.guided.run.as_mut() {
                    advance(e, run, Outcome::Inked, 10.0);
                }
                at += 1;
            }
        }
        HINTS => s.settings.coach_hints = !s.settings.coach_hints,
        n if n.starts_with(SHOW) => {
            if let Ok(v) = n[SHOW.len()..].trim().parse::<u8>() {
                s.settings.coach_show = v.min(2);
            }
        }
        n if n.starts_with(ORDER) => {
            if let Ok(v) = n[ORDER.len()..].trim().parse::<u8>() {
                s.settings.coach_order = v.min(1);
            }
        }
        n if n.starts_with(START) => {
            if let Ok(id) = n[START.len()..].trim().parse::<u32>() {
                start(e, s, id);
            }
        }
        _ => return false,
    }
    true
}

/// The summary at the end: drawn, inked, skipped, the mean score of those drawn.
pub fn tally(r: &Run) -> (usize, usize, usize, Option<f32>) {
    let count = |o: Outcome| r.outcomes.iter().filter(|x| x.0 == o).count();
    let drawn: Vec<f32> = r
        .outcomes
        .iter()
        .filter(|x| x.0 == Outcome::Drawn)
        .map(|x| x.1)
        .collect();
    let mean = (!drawn.is_empty()).then(|| drawn.iter().sum::<f32>() / drawn.len() as f32);
    (
        count(Outcome::Drawn),
        count(Outcome::Inked),
        count(Outcome::Skipped),
        mean,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::{Phase as Pen, Sample};
    use std::time::Instant;

    fn line(a: (f32, f32), b: (f32, f32), w: f32) -> Vec<VPoint> {
        (0..=20)
            .map(|i| {
                let t = i as f32 / 20.0;
                VPoint {
                    x: a.0 + (b.0 - a.0) * t,
                    y: a.1 + (b.1 - a.1) * t,
                    width: w,
                }
            })
            .collect()
    }

    fn ring(c: (f32, f32), r: f32) -> Vec<VPoint> {
        let mut v: Vec<VPoint> = (0..40)
            .map(|i| {
                let a = i as f32 / 40.0 * std::f32::consts::TAU;
                VPoint {
                    x: c.0 + r * a.cos(),
                    y: c.1 + r * a.sin(),
                    width: 3.0,
                }
            })
            .collect();
        v.push(v[0]);
        v
    }

    #[test]
    fn strokes_come_in_passes_large_first_then_top_down() {
        let strokes = vec![
            line((100.0, 300.0), (110.0, 305.0), 2.0), // tiny: clean-up
            ring((200.0, 200.0), 150.0),               // big shape
            line((150.0, 120.0), (180.0, 125.0), 2.0), // detail
            line((300.0, 330.0), (300.0, 260.0), 3.0), // contour, drawn upward
            line((120.0, 100.0), (120.0, 170.0), 3.0), // contour, higher
        ];
        let g = order(strokes.clone(), true);
        let passes: Vec<Pass> = g.iter().map(|g| g.pass).collect();
        // (a round drawing has no long way: no gesture line)
        assert_eq!(
            passes,
            [
                Pass::Shapes,
                Pass::Contours,
                Pass::Contours,
                Pass::Details,
                Pass::Cleanup
            ]
        );
        // contours: the higher first; the upward line turned to go down
        assert!(g[1].pts[0].y < g[2].pts[0].y);
        assert!(g[2].pts[0].y < g[2].pts[g[2].pts.len() - 1].y);
        // the loop starts at its top
        let top = g[0].pts.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        assert!((g[0].pts[0].y - top).abs() < 0.01);
        // a tall figure: the gesture leads, top to bottom, unless ink first
        let mut tall = strokes;
        tall.push(line((200.0, 350.0), (215.0, 700.0), 3.0));
        tall.push(line((190.0, 700.0), (230.0, 900.0), 3.0));
        let g = order(tall.clone(), true);
        assert_eq!(g[0].pass, Pass::Gesture);
        assert!(g[0].pts[0].y < g[0].pts[g[0].pts.len() - 1].y);
        assert!(order(tall, false).iter().all(|g| g.pass != Pass::Gesture));
    }

    #[test]
    fn a_check_passes_on_the_line_and_fails_off_it_or_backwards() {
        let g = Guide {
            pass: Pass::Contours,
            pts: line((100.0, 100.0), (300.0, 100.0), 4.0),
            closed: false,
        };
        let along = |a: f32, b: f32, dy: f32| -> Vec<(f32, f32)> {
            (0..=40)
                .map(|i| (a + (b - a) * i as f32 / 40.0, 100.0 + dy))
                .collect()
        };
        let good = check(&[along(100.0, 300.0, 3.0)], &g);
        assert_eq!(good.verdict(), Verdict::Good, "{good:?}");
        assert!(good.score > 7.0);
        let half = check(&[along(100.0, 190.0, 0.0)], &g);
        assert_eq!(half.verdict(), Verdict::Partial, "{half:?}");
        // two strokes make the whole line
        let both = check(&[along(100.0, 190.0, 0.0), along(190.0, 300.0, 0.0)], &g);
        assert_eq!(both.verdict(), Verdict::Good);
        let wide = check(&[along(100.0, 300.0, 40.0)], &g);
        assert_eq!(wide.verdict(), Verdict::Off);
        let back = check(&[along(300.0, 100.0, 0.0)], &g);
        assert!(!back.same_way);
        assert_eq!(back.verdict(), Verdict::Off);
        assert!(back.score < good.score);
    }

    fn setup() -> (Engine, State, u32) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(400, 300);
        e.tick(&mut s, Instant::now());
        s.home.shown = false;
        // a picture: a box outline and a short stroke, in ink on a clear layer
        let src = e.painter.active_layer();
        let mut px = vec![0u8; 400 * 300 * 4];
        let mut dot = |x: usize, y: usize| {
            for dy in 0..4 {
                for dx in 0..4 {
                    let i = ((y + dy) * 400 + x + dx) * 4;
                    px[i..i + 4].copy_from_slice(&[20, 20, 20, 255]);
                }
            }
        };
        for x in 80..320 {
            dot(x, 60);
            dot(x, 240);
        }
        for y in 60..244 {
            dot(80, y);
            dot(316, y);
        }
        for x in 180..220 {
            dot(x, 150);
        }
        e.painter.replace_layer_rgba(src, &px, false);
        (e, s, src)
    }

    fn draw(e: &mut Engine, s: &mut State, pts: &[(f32, f32)]) {
        let p = |(x, y): (f32, f32), ms| Sample {
            x,
            y,
            pressure: 0.6,
            tilt: (0.0, 0.0),
            ms,
        };
        e.pointer(s, Pen::Down, p(pts[0], 0));
        for (i, &q) in pts.iter().enumerate().skip(1) {
            e.pointer(s, Pen::Move, p(q, i as u32 * 8));
        }
        e.pointer(s, Pen::Up, p(*pts.last().unwrap(), pts.len() as u32 * 8));
        e.tick(s, Instant::now());
    }

    #[test]
    fn coached_through_a_picture_stroke_by_stroke() {
        let (mut e, mut s, src) = setup();
        s.settings.coach_order = 1; // ink first: no gesture
        assert!(act(&mut e, &mut s, &format!("{START}{src}")));
        let r = s.guided.run.as_ref().expect("coaching");
        assert!(!r.guides.is_empty());
        assert_eq!(e.painter.active_layer(), r.layer);
        let faded = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == src)
            .unwrap()
            .props
            .opacity;
        assert_eq!(faded, 0.0, "the picture fades out");
        // draw the first guide exactly
        let g = r.guide().unwrap().clone();
        let pts: Vec<(f32, f32)> = scan_dense(&g);
        draw(&mut e, &mut s, &pts);
        let r = s.guided.run.as_ref().unwrap();
        assert_eq!(r.at, 1, "good: the next one ({:?})", r.check);
        assert_eq!(r.last.map(|l| l.0), Some(Outcome::Drawn));
        assert_eq!(s.guided.passed, 1);
        // a wild line: off, then Retry undoes it
        draw(
            &mut e,
            &mut s,
            &[(5.0, 290.0), (30.0, 280.0), (60.0, 295.0)],
        );
        let c = s.guided.run.as_ref().unwrap().check.expect("checked");
        assert_eq!(c.verdict(), Verdict::Off);
        assert!(act(&mut e, &mut s, RETRY));
        for a in std::mem::take(&mut s.actions) {
            e.apply(&mut s, &a);
        }
        e.tick(&mut s, Instant::now());
        let r = s.guided.run.as_ref().unwrap();
        assert!(r.check.is_none() && r.at == 1);
        assert!(strokes_since(&e, r).is_empty(), "undone");
        // skip one, ink the rest of the pass
        assert!(act(&mut e, &mut s, SKIP));
        let before = e.strokelog.strokes().count();
        let pass = s.guided.run.as_ref().unwrap().guide().map(|g| g.pass);
        if pass.is_some() {
            assert!(act(&mut e, &mut s, INK_PASS));
            assert!(
                e.strokelog.strokes().count() > before,
                "inked as real strokes"
            );
        }
        while !s.guided.run.as_ref().unwrap().finished() {
            assert!(act(&mut e, &mut s, INK));
        }
        let (drawn, inked, skipped, mean) = tally(s.guided.run.as_ref().unwrap());
        assert_eq!((drawn, skipped), (1, 1));
        assert!(inked >= 1);
        assert!(mean.unwrap() > 6.0);
        // stop: the picture back, the drawing kept
        let layer = s.guided.run.as_ref().unwrap().layer;
        assert!(act(&mut e, &mut s, STOP));
        assert!(s.guided.run.is_none());
        let op = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == src)
            .unwrap()
            .props
            .opacity;
        assert_eq!(op, 1.0);
        assert!(
            e.painter
                .layer_rgba(layer)
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] > 0)
        );
    }

    fn scan_dense(g: &Guide) -> Vec<(f32, f32)> {
        dense(&g.pts)
    }

    #[test]
    fn an_empty_layer_says_so() {
        let mut s = State::demo();
        let mut e = Engine::new(64, 64);
        e.tick(&mut s, Instant::now());
        let id = e.painter.add_layer("Empty");
        start(&mut e, &mut s, id);
        assert!(s.guided.run.is_none());
        assert!(
            s.guided.error.starts_with("No lines found"),
            "{}",
            s.guided.error
        );
    }

    #[test]
    fn the_settings_change() {
        let mut s = State::demo();
        let mut e = Engine::new(64, 64);
        assert_eq!(
            (
                s.settings.coach_show,
                s.settings.coach_hints,
                s.settings.coach_order
            ),
            (0, true, 0)
        );
        act(&mut e, &mut s, &format!("{SHOW}2"));
        act(&mut e, &mut s, HINTS);
        act(&mut e, &mut s, &format!("{ORDER}1"));
        assert_eq!(
            (
                s.settings.coach_show,
                s.settings.coach_hints,
                s.settings.coach_order
            ),
            (2, false, 1)
        );
        act(&mut e, &mut s, &format!("{SHOW}9"));
        assert_eq!(s.settings.coach_show, 2);
    }
}
