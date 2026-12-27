//! Align and distribute (S14-T02): the layers picked together (Ctrl+click in the Layer tab),
//! or the one you're on, lined up by an edge or their middles, against each other, the
//! selection, the canvas or the cut's camera; or spread out evenly (by their middles, or
//! by the gaps between them). Each layer moves by whole pixels, by the box of what's painted
//! on the frame showing: text and shape layers keep what they are (their box goes along),
//! a vector layer's strokes stay editable, a smart layer stays smart. One undo step; shared
//! when drawing together (its tiles go as any change's do).
//!
//! The action: `Align: <how> <against>`, e.g. `Align: left canvas`, `Align: gaps-x each`;
//! `… all` at the end: every layer, picked or not (the Help demos have no Ctrl+click).

use brush::shift::LayerShift;

use super::Engine;
use super::canvas_size::{self, Plan};
use crate::state::State;

/// The actions' start.
pub const ACTION: &str = "Align: ";

/// How to line them up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Left,
    Centre,
    Right,
    Top,
    Middle,
    Bottom,
    /// spread out across, their middles evenly apart
    SpreadX,
    SpreadY,
    /// spread out across, the gaps between them equal
    GapsX,
    GapsY,
}

/// What against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Against {
    /// each other (the box round them all)
    Each,
    Selection,
    Canvas,
    /// the cut's camera (the whole canvas when it has none)
    Camera,
}

pub const HOWS: [(How, &str); 10] = [
    (How::Left, "left"),
    (How::Centre, "centre"),
    (How::Right, "right"),
    (How::Top, "top"),
    (How::Middle, "middle"),
    (How::Bottom, "bottom"),
    (How::SpreadX, "spread-x"),
    (How::SpreadY, "spread-y"),
    (How::GapsX, "gaps-x"),
    (How::GapsY, "gaps-y"),
];

pub const AGAINST: [(Against, &str); 4] = [
    (Against::Each, "each"),
    (Against::Selection, "selection"),
    (Against::Canvas, "canvas"),
    (Against::Camera, "camera"),
];

impl How {
    pub fn word(self) -> &'static str {
        HOWS.iter().find(|(h, _)| *h == self).map_or("", |(_, w)| w)
    }

    /// Spreading out (needs three or more), rather than lining up.
    pub fn spreads(self) -> bool {
        matches!(self, How::SpreadX | How::SpreadY | How::GapsX | How::GapsY)
    }
}

impl Against {
    pub fn word(self) -> &'static str {
        AGAINST
            .iter()
            .find(|(a, _)| *a == self)
            .map_or("", |(_, w)| w)
    }
}

/// The action for `how` against `to`.
pub fn action(how: How, to: Against) -> String {
    format!("{ACTION}{} {}", how.word(), to.word())
}

/// A box: x0, y0, x1, y1 (x1, y1 just past it).
type Box4 = [i64; 4];

/// How far each box moves (dx, dy), lining them up or spreading them out within `frame`
/// (`each`: the frame is the box round them, and spreading out by middles keeps the first
/// and last where they are).
pub fn plan(boxes: &[Box4], how: How, frame: Box4, each: bool) -> Vec<(i32, i32)> {
    let mid = |a: i64, b: i64| (a + b) as f64 / 2.0;
    let fmid = |i: usize| (mid(frame[i], frame[i + 2])).round() as i64;
    let line_up = |b: &Box4| -> (i64, i64) {
        match how {
            How::Left => (frame[0] - b[0], 0),
            How::Right => (frame[2] - b[2], 0),
            How::Centre => (fmid(0) - mid(b[0], b[2]).round() as i64, 0),
            How::Top => (0, frame[1] - b[1]),
            How::Bottom => (0, frame[3] - b[3]),
            How::Middle => (0, fmid(1) - mid(b[1], b[3]).round() as i64),
            _ => (0, 0),
        }
    };
    if !how.spreads() {
        return boxes
            .iter()
            .map(|b| {
                let (dx, dy) = line_up(b);
                (dx as i32, dy as i32)
            })
            .collect();
    }
    let across = matches!(how, How::SpreadX | How::GapsX);
    let (lo, hi) = if across { (0, 2) } else { (1, 3) };
    let mut out = vec![(0i32, 0i32); boxes.len()];
    if boxes.len() < 2 {
        return out;
    }
    // in order along the way they spread (by their middles), the first and last kept put
    // when spreading against each other, else the first and last put at the frame's ends
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| {
        mid(boxes[a][lo], boxes[a][hi])
            .partial_cmp(&mid(boxes[b][lo], boxes[b][hi]))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(&b))
    });
    let n = order.len();
    let set = |out: &mut Vec<(i32, i32)>, i: usize, d: i64| {
        if across {
            out[i].0 = d as i32;
        } else {
            out[i].1 = d as i32;
        }
    };
    if matches!(how, How::SpreadX | How::SpreadY) {
        let first = &boxes[order[0]];
        let last = &boxes[order[n - 1]];
        // the middles from the first's (put at the frame's start) to the last's (its end)
        let half = |b: &Box4| (b[hi] - b[lo]) as f64 / 2.0;
        let (a, z) = if each {
            (mid(first[lo], first[hi]), mid(last[lo], last[hi]))
        } else {
            (
                frame[lo] as f64 + half(first),
                frame[hi] as f64 - half(last),
            )
        };
        for (k, &i) in order.iter().enumerate() {
            let want = a + (z - a) * k as f64 / (n - 1) as f64;
            let b = &boxes[i];
            set(&mut out, i, (want - mid(b[lo], b[hi])).round() as i64);
        }
    } else {
        let sizes: i64 = boxes.iter().map(|b| b[hi] - b[lo]).sum();
        let gap = (frame[hi] - frame[lo] - sizes) as f64 / (n - 1) as f64;
        let mut at = frame[lo] as f64;
        for &i in &order {
            let b = &boxes[i];
            set(&mut out, i, at.round() as i64 - b[lo]);
            at += (b[hi] - b[lo]) as f64 + gap;
        }
    }
    out
}

/// The layers it's for: those picked together, or the one you're on.
pub fn targets(s: &State) -> Vec<u32> {
    let picked = crate::shell::panel::picked_layers(s);
    if !picked.is_empty() {
        return picked;
    }
    s.sheet
        .tracks
        .get(s.active_layer)
        .map(|t| t.layer)
        .filter(|&l| l != 0)
        .into_iter()
        .collect()
}

/// Carries out an `Align: …` action; false if `name` isn't one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(ACTION) else {
        return false;
    };
    let mut words = rest.split_whitespace();
    let how = words
        .next()
        .and_then(|w| HOWS.iter().find(|(_, x)| *x == w).map(|(h, _)| *h));
    let to = words
        .next()
        .and_then(|w| AGAINST.iter().find(|(_, x)| *x == w).map(|(a, _)| *a))
        .unwrap_or(Against::Each);
    let all = words.next() == Some("all");
    let Some(how) = how else {
        return true;
    };
    let ids = if all {
        s.sheet.tracks.iter().map(|t| t.layer).collect()
    } else {
        targets(s)
    };
    s.project.note = align(e, s, ids, how, to).unwrap_or_else(|why| why);
    true
}

/// Lines up (or spreads out) the layers as asked: what was done, or why nothing was.
fn align(
    e: &mut Engine,
    s: &mut State,
    ids: Vec<u32>,
    how: How,
    to: Against,
) -> Result<String, String> {
    if s.tooling.text.is_some() {
        return Err("Finish the text first.".into());
    }
    if e.is_stroking() || e.painter.transforming() || e.float.is_some() {
        return Err("Finish the transform first.".into());
    }
    let mut layers: Vec<(u32, Box4)> = Vec::new();
    let mut skipped = 0;
    for id in ids {
        match e.painter.layer_box(id) {
            Some(b) if e.painter.can_shift(id) => layers.push((id, b)),
            Some(_) => skipped += 1,
            None => {}
        }
    }
    if layers.is_empty() {
        return Err(if skipped > 0 {
            "Those layers can't move (locked, a fill, a live copy or a linked picture).".into()
        } else {
            "There's nothing painted to line up.".into()
        });
    }
    let (cw, ch) = (e.painter.width() as i64, e.painter.height() as i64);
    let boxes: Vec<Box4> = layers.iter().map(|(_, b)| *b).collect();
    let frame: Box4 = match to {
        Against::Each => {
            if layers.len() < 2 {
                return Err(
                    "Pick two or more layers (Ctrl+click them) to line them up with each other."
                        .into(),
                );
            }
            [
                boxes.iter().map(|b| b[0]).min().unwrap_or(0),
                boxes.iter().map(|b| b[1]).min().unwrap_or(0),
                boxes.iter().map(|b| b[2]).max().unwrap_or(cw),
                boxes.iter().map(|b| b[3]).max().unwrap_or(ch),
            ]
        }
        Against::Selection => {
            let Some((x, y, w, h)) = canvas_size::selection_box(e, s) else {
                return Err("Select something first.".into());
            };
            [x as i64, y as i64, x as i64 + w as i64, y as i64 + h as i64]
        }
        Against::Canvas => [0, 0, cw, ch],
        Against::Camera => {
            let c = super::frames::cuts::camera_of(s, s.cuts.scene, s.cuts.cut);
            [
                c.x.round() as i64,
                c.y.round() as i64,
                (c.x + c.w).round() as i64,
                (c.y + c.h).round() as i64,
            ]
        }
    };
    if how.spreads() && layers.len() < 3 {
        return Err("Pick three or more layers (Ctrl+click them) to spread them out.".into());
    }
    let moves = plan(&boxes, how, frame, to == Against::Each);
    let size = (cw as u32, ch as u32);
    let mut shifts = Vec::new();
    let mut lines: Vec<(u32, Plan)> = Vec::new();
    for ((id, _), (dx, dy)) in layers.iter().zip(moves) {
        if (dx, dy) == (0, 0) {
            continue;
        }
        let p = Plan {
            from: size,
            to: size,
            scale: false,
            dx,
            dy,
            map: None,
        };
        let props = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == *id)
            .and_then(|l| {
                let mut props = l.props.clone();
                if !props.text.is_empty() {
                    props.text = canvas_size::move_text(&props.text, &p)?;
                }
                if let Some(sh) = super::shapes::ShapeSpec::parse(&props.shape) {
                    props.shape = super::shapes::moved(&sh, &p).spec();
                }
                (props != l.props).then_some(props)
            });
        shifts.push(LayerShift {
            layer: *id,
            dx,
            dy,
            props,
        });
        let d = e.painter.layer_drawing(*id);
        if d != 0 {
            lines.push((d, p));
        }
    }
    if shifts.is_empty() {
        return Ok("Already lined up.".into());
    }
    let n = shifts.len();
    if !e.painter.shift_layers(&shifts) {
        return Err("The layers couldn't move just now.".into());
    }
    // a vector layer's strokes go with its pixels (the same step)
    for (d, p) in lines {
        let before = super::tools::lines_tool::strokes_of_drawing(e, d);
        if before.is_empty() {
            continue;
        }
        let after = before
            .iter()
            .map(|st| canvas_size::move_stroke(st, &p))
            .collect();
        let note = e.lines.edited(d, Some(before), after);
        if e.painter.push_note(note) {
            e.painter.join_last_edits();
        }
    }
    s.aligns += 1;
    s.project.unsaved = true;
    let what = if n == 1 {
        "1 layer".to_string()
    } else {
        format!("{n} layers")
    };
    Ok(if how.spreads() {
        format!("Spread out {what}.")
    } else {
        format!("Lined up {what}.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lining_up_moves_each_box_to_the_frame() {
        let boxes = [[10, 10, 30, 20], [50, 40, 60, 80]];
        let f = [0, 0, 100, 100];
        assert_eq!(plan(&boxes, How::Left, f, false), vec![(-10, 0), (-50, 0)]);
        assert_eq!(plan(&boxes, How::Right, f, false), vec![(70, 0), (40, 0)]);
        assert_eq!(plan(&boxes, How::Centre, f, false), vec![(30, 0), (-5, 0)]);
        assert_eq!(plan(&boxes, How::Bottom, f, false), vec![(0, 80), (0, 20)]);
        assert_eq!(plan(&boxes, How::Middle, f, false), vec![(0, 35), (0, -10)]);
    }

    #[test]
    fn spreading_by_gaps_leaves_equal_gaps() {
        // three boxes, widths 10, 20, 10, against each other (the box round them)
        let boxes = [[0, 0, 10, 5], [12, 0, 32, 5], [90, 0, 100, 5]];
        let f = [0, 0, 100, 5];
        let m = plan(&boxes, How::GapsX, f, true);
        let moved: Vec<[i64; 4]> = boxes
            .iter()
            .zip(&m)
            .map(|(b, (dx, _))| [b[0] + *dx as i64, b[1], b[2] + *dx as i64, b[3]])
            .collect();
        assert_eq!(moved[0][0], 0, "the first stays");
        assert_eq!(moved[2][2], 100, "the last stays");
        let g1 = moved[1][0] - moved[0][2];
        let g2 = moved[2][0] - moved[1][2];
        assert_eq!(g1, g2, "equal gaps: {moved:?}");
        assert_eq!(g1, 30);
    }

    #[test]
    fn spreading_by_middles_spaces_them_evenly_in_any_order() {
        let boxes = [
            [80, 0, 100, 10],
            [0, 0, 10, 10],
            [20, 0, 30, 10],
            [30, 0, 40, 10],
        ];
        let f = [0, 0, 100, 10];
        let m = plan(&boxes, How::SpreadX, f, true);
        let mids: Vec<f64> = boxes
            .iter()
            .zip(&m)
            .map(|(b, (dx, _))| (b[0] + b[2]) as f64 / 2.0 + *dx as f64)
            .collect();
        let mut sorted = mids.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let steps: Vec<f64> = sorted.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(
            steps.iter().all(|s| (s - steps[0]).abs() <= 1.0),
            "even: {sorted:?}"
        );
        assert_eq!(m[1], (0, 0), "the leftmost stays");
        assert_eq!(m[0], (0, 0), "the rightmost stays");
    }
}
