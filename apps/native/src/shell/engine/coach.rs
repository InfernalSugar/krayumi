//! The animation coach (S15-T02) in the app: right-click a layer on the timeline ›
//! Animation coach…. The active layer's drawings over the cut (or the loop range) are
//! looked at: one part of them is followed from drawing to drawing (the biggest shape, or
//! the one in the selection), and the coach's notes ([`critique::motion`]) shown in a card
//! beside the canvas, with the path, its arcs and the notes' frames marked over the canvas.

use super::Engine;
use crate::state::State;

/// The actions.
pub const RUN: &str = "Animation coach…";
pub const CLOSE: &str = "Coach: close";
pub const MARKS: &str = "Coach: marks";
/// the playhead to a note's frame: this, then the frame
pub const GO: &str = "Coach: go ";

/// The coach's card (in [`State::coach`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CoachUi {
    pub open: bool,
    pub report: Option<critique::motion::Report>,
    /// the layer looked at, and the frames (in the cut)
    pub layer: String,
    pub from: u32,
    pub to: u32,
    /// what's followed ("the biggest shape", "the shape in the selection")
    pub follows: String,
    /// drawings where the part was lost (their first frames)
    pub lost: Vec<u32>,
    pub error: String,
    /// the path and the notes marked over the canvas
    pub marks: bool,
    /// runs (for practice)
    pub runs: u32,
}

impl CoachUi {
    /// The design's example: a pendulum with one drawing off its arc, on a `w` × `h`
    /// canvas.
    pub fn demo(w: f32, h: f32) -> CoachUi {
        let (cx, len) = (w * 0.42, h * 0.75);
        let poses: Vec<critique::motion::Pose> = (0..=12)
            .map(|k| {
                let s = (1.0 - (std::f32::consts::PI * k as f32 / 12.0).cos()) / 2.0;
                let a = (-40.0f32 + 80.0 * s).to_radians();
                let off = if k == 6 { -len * 0.08 } else { 0.0 };
                critique::motion::Pose {
                    frame: k * 2,
                    hold: 2,
                    x: cx + len * a.sin(),
                    y: h * 0.1 + len * a.cos() + off,
                    area: (len * 0.08).powi(2) * std::f32::consts::PI,
                }
            })
            .collect();
        CoachUi {
            open: true,
            report: Some(critique::motion::coach(&poses, 24)),
            layer: "Ball".into(),
            from: 0,
            to: 25,
            follows: "the biggest shape".into(),
            marks: true,
            ..CoachUi::default()
        }
    }
}

/// The coach's actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        RUN => run(e, s),
        CLOSE => s.coach.open = false,
        MARKS => s.coach.marks = !s.coach.marks,
        n if n.starts_with(GO) => {
            if let Ok(f) = n[GO.len()..].parse::<u32>() {
                s.frame = f.min(s.frames.saturating_sub(1));
                super::frames::derive(s);
            }
        }
        _ => return false,
    }
    true
}

/// The largest side the drawings are looked at (they're scaled down to it).
const LOOK: usize = 512;

/// Looks at the active layer's drawings and opens the card.
pub fn run(e: &mut Engine, s: &mut State) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let li = s.active_layer;
    let mut ui = CoachUi {
        open: true,
        marks: true,
        runs: s.coach.runs + 1,
        layer: s.layers.get(li).map_or(String::new(), |l| l.name.clone()),
        ..CoachUi::default()
    };
    let (from, to) = match s.sheet.loop_range {
        Some((a, b)) => (a.min(b), a.max(b) + 1),
        None => (0, s.frames.max(1)),
    };
    ui.from = from;
    ui.to = to;
    let Some(track) = s.sheet.tracks.get(li).filter(|t| t.kind == 'C') else {
        ui.error =
            "The animation coach looks at a cel layer's drawings: pick one on the timeline.".into();
        s.coach = ui;
        return;
    };
    // the drawings shown in the range, each once a change (a hold is one drawing)
    let mut shown: Vec<(u32, u32, u32)> = Vec::new();
    for (at, c) in track.spans() {
        let end = at + c.hold;
        if c.drawing == 0 || end <= from || at >= to {
            continue;
        }
        let a = at.max(from);
        shown.push((a, end.min(to) - a, c.drawing));
    }
    if shown.len() < 3 {
        ui.error = "Draw at least three drawings on this layer to check the motion.".into();
        s.coach = ui;
        return;
    }
    // (drawings not shown lately may be put away: bring them back to look at)
    let ds: Vec<u32> = shown.iter().map(|x| x.2).collect();
    super::frames::load_drawings(e, &ds);
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let k = w.max(h).div_ceil(LOOK).max(1);
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    let scale = |sh: critique::motion::Shape| critique::motion::Shape {
        x: sh.x * k as f32,
        y: sh.y * k as f32,
        area: sh.area * (k * k) as f32,
        bbox: sh.bbox,
    };
    let mut cache: std::collections::HashMap<u32, Vec<critique::motion::Shape>> =
        Default::default();
    let mut drawings = Vec::with_capacity(shown.len());
    for (_, _, d) in &shown {
        if !cache.contains_key(d) {
            let rgba = e.painter.drawing_rgba(*d);
            let mut small = vec![0u8; sw * sh];
            for y in 0..h {
                let row = (y / k) * sw;
                for x in 0..w {
                    let a = rgba[(y * w + x) * 4 + 3];
                    let o = &mut small[row + x / k];
                    *o = (*o).max(a);
                }
            }
            let found = critique::motion::shapes(&small, sw, sh)
                .into_iter()
                .map(scale)
                .collect();
            cache.insert(*d, found);
        }
        drawings.push(cache[d].clone());
    }
    // the part followed: the shape in the selection, or the biggest
    let mut first = 0;
    ui.follows = "the biggest shape".into();
    if e.painter.has_selection() {
        let m = e.painter.selection_mask();
        let (mut n, mut sx, mut sy) = (0f64, 0f64, 0f64);
        for (i, v) in m.iter().enumerate() {
            if *v >= 128 {
                n += 1.0;
                sx += (i % w) as f64;
                sy += (i / w) as f64;
            }
        }
        if n > 0.0 {
            let (cx, cy) = ((sx / n) as f32, (sy / n) as f32);
            if let Some(i) = drawings[0]
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    let da = (a.1.x - cx).powi(2) + (a.1.y - cy).powi(2);
                    let db = (b.1.x - cx).powi(2) + (b.1.y - cy).powi(2);
                    da.total_cmp(&db)
                })
                .map(|(i, _)| i)
            {
                first = i;
                ui.follows = "the shape in the selection".into();
            }
        }
    }
    if drawings[0].is_empty() {
        ui.error = "The first drawing is empty: nothing to follow.".into();
        s.coach = ui;
        return;
    }
    let path = critique::motion::follow(&drawings, first);
    let mut poses = Vec::new();
    for ((at, hold, _), p) in shown.iter().zip(&path) {
        match p {
            Some(p) => poses.push(critique::motion::Pose {
                frame: *at,
                hold: *hold,
                x: p.x,
                y: p.y,
                area: p.area,
            }),
            None => ui.lost.push(*at),
        }
    }
    ui.report = Some(critique::motion::coach(&poses, s.fps.max(1)));
    s.coach = ui;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;
    use std::time::Instant;

    /// A ball (radius 24) drawn on the active layer's drawings at these centres, on twos.
    fn drawn(centres: &[(f32, f32)]) -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(640, 400);
        e.tick(&mut s, Instant::now());
        let li = s.active_layer;
        let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
        let mut cels = Vec::new();
        for (cx, cy) in centres {
            let d = e.painter.new_drawing();
            let mut rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let r = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                    // an outline, as drawn
                    if (21.0..=24.0).contains(&r) {
                        rgba[(y * w + x) * 4 + 3] = 255;
                    }
                }
            }
            e.painter.put_drawing(d, &rgba);
            cels.push(crate::shell::engine::frames::Cel::new(
                d,
                2,
                crate::shell::engine::frames::Mark::None,
            ));
        }
        s.sheet.tracks[li].kind = 'C';
        s.sheet.tracks[li].cels = cels;
        if let Some(l) = s.layers.get_mut(li) {
            l.kind = 'C';
        }
        s.frames = (centres.len() * 2) as u32;
        s.sheet.loop_range = None;
        (e, s)
    }

    fn pendulum(off: Option<(usize, f32)>) -> Vec<(f32, f32)> {
        (0..=10)
            .map(|k| {
                let t = (1.0 - (std::f32::consts::PI * k as f32 / 10.0).cos()) / 2.0;
                let a = (-45.0f32 + 90.0 * t).to_radians();
                let dy = match off {
                    Some((i, d)) if i == k => d,
                    _ => 0.0,
                };
                (320.0 + 260.0 * a.sin(), 40.0 + 260.0 * a.cos() + dy)
            })
            .collect()
    }

    #[test]
    fn a_drawn_pendulum_is_coached() {
        let (mut e, mut s) = drawn(&pendulum(None));
        e.apply(&mut s, &Action::Other(RUN.into()));
        assert!(s.coach.open, "{}", s.coach.error);
        let r = s.coach.report.clone().expect("a report");
        assert_eq!(r.poses.len(), 11);
        assert!(r.notes.is_empty(), "{:#?}", r.notes);
        assert!(s.coach.lost.is_empty());
        // one drawing off the arc
        let (mut e, mut s) = drawn(&pendulum(Some((5, -36.0))));
        e.apply(&mut s, &Action::Other(RUN.into()));
        let r = s.coach.report.clone().expect("a report");
        let arcs: Vec<_> = r
            .notes
            .iter()
            .filter(|n| n.kind == critique::motion::Kind::Arc)
            .collect();
        assert_eq!(arcs.len(), 1, "{:#?}", r.notes);
        assert_eq!(arcs[0].frame, 10);
        // a note's frame: the playhead goes there
        e.apply(&mut s, &Action::Other(format!("{GO}10")));
        assert_eq!(s.frame, 10);
    }

    #[test]
    fn too_few_drawings_say_so() {
        let (mut e, mut s) = drawn(&[(100.0, 100.0), (140.0, 100.0)]);
        e.apply(&mut s, &Action::Other(RUN.into()));
        assert!(s.coach.report.is_none());
        assert!(s.coach.error.contains("three"));
    }
}
