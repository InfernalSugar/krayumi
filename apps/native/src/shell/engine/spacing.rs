//! Timing charts (S8-T01, #196): the animator's spacing chart between two keys, a tick for
//! each in-between, close together where the move is slow and far apart where it's fast.
//! A chart is ready-made (even, ease in, ease out, both, thirds into or out of a key) or
//! your own (its ticks dragged), and it drives the in-betweens:
//!
//! - **Moving layers:** a motion key's ease can be a chart (`ppstudio::CHART_EASE`): the
//!   layer is where the chart's tick says on each frame between the two keys.
//! - **Bones:** a pose key's ease can be a chart too, so Make the frames follows it.
//! - **Hand-drawn in-betweens:** a key drawing's chart (`Sheet::charts`) shows on the canvas
//!   on the frames after it: how far from this key to the next the drawing should be.
//!
//! A chart's ticks are the places (0 at the first key, 1 at the next) of the in-betweens,
//! one fewer than the frames between the keys; between two ticks the key moves in a straight
//! line, so a chart on a key whose frames change keeps working (its places are stretched).

use ppstudio::{CHART_EASE, CHART_TICKS_MAX, chart_ticks};

use super::Engine;
use super::frames::Mark;
use crate::state::State;

/// The ready-made charts (id, name).
pub const PRESETS: [(&str, &str); 6] = [
    ("even", "Even"),
    ("in", "Ease in"),
    ("out", "Ease out"),
    ("inout", "Ease in and out"),
    ("thirds-in", "Thirds into the key"),
    ("thirds-out", "Thirds out of the key"),
];

/// The ticks of a ready-made chart for `frames` frames from one key to the next.
pub fn preset(id: &str, frames: u32) -> Vec<f32> {
    let n = frames.clamp(1, CHART_TICKS_MAX as u32 + 1);
    match id {
        // each step two thirds of the one before (slowing into the next key), or the
        // other way round (slowing out of this one)
        "thirds-in" => thirds(n, 2.0 / 3.0),
        "thirds-out" => thirds(n, 1.5),
        _ => (1..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                match id {
                    "in" => t * t,
                    "out" => 1.0 - (1.0 - t) * (1.0 - t),
                    "inout" => t * t * (3.0 - 2.0 * t),
                    _ => t,
                }
            })
            .collect(),
    }
}

fn thirds(n: u32, r: f32) -> Vec<f32> {
    let gaps: Vec<f32> = (0..n).map(|k| r.powi(k as i32)).collect();
    let total: f32 = gaps.iter().sum();
    let mut at = 0.0;
    gaps[..gaps.len() - 1]
        .iter()
        .map(|g| {
            at += g;
            at / total
        })
        .collect()
}

/// How far along (0–1) the chart says a key has got at time `t` (0–1) between two keys:
/// straight from one tick to the next.
pub fn at(ticks: &[f32], t: f32) -> f32 {
    let n = ticks.len() + 1;
    let x = t.clamp(0.0, 1.0) * n as f32;
    let i = (x.floor() as usize).min(n - 1);
    let k = x - i as f32;
    let p = |j: usize| match j {
        0 => 0.0,
        j if j >= n => 1.0,
        j => ticks[j - 1],
    };
    p(i) + (p(i + 1) - p(i)) * k
}

/// A chart as a key's ease.
pub fn encode(ticks: &[f32]) -> String {
    let v: Vec<String> = ticks
        .iter()
        .take(CHART_TICKS_MAX)
        .map(|t| {
            let s = format!("{:.4}", t.clamp(-1.0, 2.0));
            let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
            if s.is_empty() || s == "-" {
                "0".into()
            } else {
                s
            }
        })
        .collect();
    format!("{CHART_EASE}{}", v.join(","))
}

/// A key's ease as a chart, if it's one.
pub fn decode(ease: &str) -> Option<Vec<f32>> {
    chart_ticks(ease)
}

/// An ease's progress at `t` when it's a chart (None: it isn't one).
pub fn eased(ease: &str, t: f32) -> Option<f32> {
    decode(ease).map(|c| at(&c, t))
}

/// The ready-made chart these ticks are (None: your own).
pub fn preset_of(ticks: &[f32]) -> Option<&'static str> {
    let n = ticks.len() as u32 + 1;
    PRESETS.iter().map(|p| p.0).find(|id| {
        let p = preset(id, n);
        p.len() == ticks.len() && p.iter().zip(ticks).all(|(a, b)| (a - b).abs() < 2e-3)
    })
}

/// The ticks of a chart with one dragged to `to` (kept between its neighbours, so the
/// in-betweens stay in order).
pub fn drag(ticks: &mut [f32], i: usize, to: f32) {
    if i >= ticks.len() {
        return;
    }
    let lo = if i == 0 { 0.0 } else { ticks[i - 1] };
    let hi = if i + 1 >= ticks.len() {
        1.0
    } else {
        ticks[i + 1]
    };
    ticks[i] = to.clamp(lo.min(hi), hi.max(lo));
}

/// The ticks for `frames` frames from a chart made for another number of frames (a key
/// moved): its places stretched to the new frames.
pub fn refit(ticks: &[f32], frames: u32) -> Vec<f32> {
    let n = frames.clamp(1, CHART_TICKS_MAX as u32 + 1);
    (1..n).map(|i| at(ticks, i as f32 / n as f32)).collect()
}

/// A timing curve (x1, y1, x2, y2) close to the chart, for exports that only take a curve:
/// the motion eases' and the more curves', whichever passes nearest its ticks.
pub fn nearest_curve(ticks: &[f32]) -> [f32; 4] {
    use super::motion::{MORE_CURVES, PRESET_CURVES, curve_y};
    let n = ticks.len() + 1;
    let err = |c: [f32; 4]| -> f32 {
        ticks
            .iter()
            .enumerate()
            .map(|(i, v)| (curve_y(c, (i + 1) as f32 / n as f32) - v).powi(2))
            .sum()
    };
    PRESET_CURVES
        .iter()
        .chain(MORE_CURVES.iter())
        .map(|(_, c)| *c)
        .min_by(|a, b| err(*a).total_cmp(&err(*b)))
        .unwrap_or(PRESET_CURVES[0].1)
}

/// Where the frame `f` falls between the keys on frames `a` and `b` (a < f < b): which
/// in-between it is (1-based), how many there are, and how far along the chart puts it.
pub fn place(ticks: &[f32], a: u32, b: u32, f: u32) -> Option<(u32, u32, f32)> {
    if !(a < f && f < b) {
        return None;
    }
    let n = b - a;
    let i = f - a;
    let ticks = if ticks.len() + 1 == n as usize {
        ticks.to_vec()
    } else {
        refit(ticks, n)
    };
    Some((i, n - 1, ticks[(i - 1) as usize]))
}

// ---- the Timing chart card (opened from a cel's menu on the timeline) ----

/// Opens the card on the active layer's key at or before the frame on show.
pub const OPEN: &str = "Timing chart…";
/// "Timing chart: <from> <to> <ease>": the chart (an ease, [`encode`]) set on the active
/// layer's keys on frame `from` (0-based), the next key on frame `to`.
pub const PREFIX: &str = "Timing chart: ";
/// (not "Timing chart: …": closing isn't setting one, for the practice task's check)
pub const CLOSE: &str = "Timing chart close";

/// The card's state ([`State::chart`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartUi {
    /// the key's frame and the next key's (0-based), on the active layer
    pub from: u32,
    pub to: u32,
    /// the in-betweens' places, as they're being set
    pub ticks: Vec<f32>,
    /// the tick being dragged
    pub drag: Option<usize>,
    /// what the chart drives there: a key drawing, a motion key, a pose key
    pub drawing: bool,
    pub motion: bool,
    pub pose: bool,
    /// why there's nothing to chart here ("": there is)
    pub error: String,
}

impl ChartUi {
    /// The action that sets the chart as the card shows it.
    pub fn action(&self) -> String {
        format!("{PREFIX}{} {} {}", self.from, self.to, encode(&self.ticks))
    }
}

/// The active layer's keys, by frame: its drawings marked Key or Breakdown (where they
/// start, and the drawing), its motion keys and its pose keys.
fn keys_of(s: &State) -> Vec<u32> {
    let mut v: Vec<u32> = Vec::new();
    let Some(t) = s.sheet.tracks.get(s.active_layer) else {
        return v;
    };
    let mut at = 0u32;
    for c in &t.cels {
        if c.drawing != 0 && matches!(c.mark, Mark::Key | Mark::Breakdown) {
            v.push(at);
        }
        at += c.hold.max(1);
    }
    if let Some(ks) = s.motion.get(&t.layer) {
        v.extend(ks.iter().map(|k| k.frame));
    }
    if let Some(r) = s.rigs.get(&t.layer) {
        v.extend(r.keys.iter().map(|k| k.frame));
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// The key drawing that starts on `frame` on the active layer, if there's one.
fn key_drawing_at(s: &State, frame: u32) -> Option<u32> {
    let t = s.sheet.tracks.get(s.active_layer)?;
    let mut at = 0u32;
    for c in &t.cels {
        if at == frame {
            return (c.drawing != 0 && matches!(c.mark, Mark::Key | Mark::Breakdown))
                .then_some(c.drawing);
        }
        at += c.hold.max(1);
        if at > frame {
            return None;
        }
    }
    None
}

/// The chart a key on `frame` has now (a drawing's, else its motion key's or pose key's
/// ease as a chart or a ready-made one), for `n` frames to the next key.
fn chart_now(s: &State, frame: u32, n: u32) -> Vec<f32> {
    let lid = s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer);
    if let Some(c) = key_drawing_at(s, frame).and_then(|d| s.sheet.charts.get(&d)) {
        return refit(c, n);
    }
    let ease = s
        .motion
        .get(&lid)
        .and_then(|ks| ks.iter().find(|k| k.frame == frame))
        .map(|k| k.ease.clone())
        .or_else(|| {
            s.rigs
                .get(&lid)
                .and_then(|r| r.keys.iter().find(|k| k.frame == frame))
                .map(|k| k.ease.clone())
        });
    match ease.as_deref() {
        Some(e) if decode(e).is_some() => refit(&decode(e).unwrap_or_default(), n),
        Some(e @ ("in" | "out" | "inout")) => preset(e, n),
        _ => preset("even", n),
    }
}

/// Opens the card on the active layer's key at or before the frame on show, to the key
/// after it.
pub fn open(s: &mut State) {
    let keys = keys_of(s);
    let from = keys.iter().copied().filter(|k| *k <= s.frame).max();
    let to = from.and_then(|a| keys.iter().copied().find(|k| *k > a));
    let (Some(from), Some(to)) = (from, to) else {
        s.chart = Some(ChartUi {
            from: s.frame,
            to: s.frame + 1,
            error: "Mark two drawings on this layer as keys (right-click › Mark the drawing), or set two motion keys or bone poses, to chart the in-betweens between them.".into(),
            ..Default::default()
        });
        return;
    };
    let lid = s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer);
    s.chart = Some(ChartUi {
        from,
        to,
        ticks: chart_now(s, from, to - from),
        drag: None,
        drawing: key_drawing_at(s, from).is_some(),
        motion: s
            .motion
            .get(&lid)
            .is_some_and(|ks| ks.iter().any(|k| k.frame == from)),
        pose: s
            .rigs
            .get(&lid)
            .is_some_and(|r| r.keys.iter().any(|k| k.frame == from)),
        error: String::new(),
    });
}

/// Sets a chart on the active layer's keys on frame `from`. Whether anything changed.
pub fn set(s: &mut State, from: u32, ticks: &[f32]) -> bool {
    let Some(lid) = s.sheet.tracks.get(s.active_layer).map(|t| t.layer) else {
        return false;
    };
    let ease = encode(ticks);
    let mut done = false;
    if let Some(d) = key_drawing_at(s, from) {
        s.sheet.charts.insert(d, ticks.to_vec());
        done = true;
    }
    if let Some(k) = s
        .motion
        .get_mut(&lid)
        .and_then(|ks| ks.iter_mut().find(|k| k.frame == from))
    {
        k.ease = ease.clone();
        done = true;
    }
    if let Some(k) = s
        .rigs
        .get_mut(&lid)
        .and_then(|r| r.keys.iter_mut().find(|k| k.frame == from))
    {
        k.ease = ease;
        done = true;
    }
    done
}

/// Carries out the card's actions. Whether it changed anything.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == CLOSE {
        s.chart = None;
        return true;
    }
    if name == OPEN {
        open(s);
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let mut parts = rest.split_whitespace();
    let (Some(from), Some(_to), Some(ease)) = (
        parts.next().and_then(|x| x.parse::<u32>().ok()),
        parts.next().and_then(|x| x.parse::<u32>().ok()),
        parts.next(),
    ) else {
        return false;
    };
    let Some(ticks) = decode(ease) else {
        return false;
    };
    if !set(s, from, &ticks) {
        if let Some(c) = &mut s.chart {
            c.error = "There's no key on that frame any more.".into();
        }
        return false;
    }
    s.chart = None;
    super::frames::history::record(e, s, false);
    true
}

/// On the canvas, for hand-drawn in-betweens: the frame on show lies between two key
/// drawings of the active layer and the first has a chart. Which in-between it is, how
/// many, how far along the chart puts it, and the chart (fitted to the frames).
pub fn guide(s: &State) -> Option<(u32, u32, f32, Vec<f32>)> {
    let t = s.sheet.tracks.get(s.active_layer)?;
    let mut keys: Vec<(u32, u32)> = Vec::new();
    let mut at = 0u32;
    for c in &t.cels {
        if c.drawing != 0 && matches!(c.mark, Mark::Key | Mark::Breakdown) {
            keys.push((at, c.drawing));
        }
        at += c.hold.max(1);
    }
    let w = keys
        .windows(2)
        .find(|w| w[0].0 < s.frame && s.frame < w[1].0)?;
    let ticks = s.sheet.charts.get(&w[0].1)?;
    let (a, b) = (w[0].0, w[1].0);
    let (i, n, far) = place(ticks, a, b, s.frame)?;
    Some((i, n, far, refit(ticks, b - a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ready_made_charts() {
        let even = preset("even", 4);
        assert_eq!(even, vec![0.25, 0.5, 0.75]);
        let ein = preset("in", 4);
        assert!(
            ein[0] < 0.25 && ein[2] < 0.75,
            "slow away from the key: {ein:?}"
        );
        let eout = preset("out", 4);
        assert!(eout[0] > 0.25, "{eout:?}");
        // thirds into the key: each gap two thirds of the one before
        let th = preset("thirds-in", 4);
        let gaps: Vec<f32> = std::iter::once(th[0])
            .chain(th.windows(2).map(|w| w[1] - w[0]))
            .chain(std::iter::once(1.0 - th[2]))
            .collect();
        for w in gaps.windows(2) {
            assert!((w[1] / w[0] - 2.0 / 3.0).abs() < 1e-4, "{gaps:?}");
        }
        assert!(preset("thirds-out", 4)[0] < 0.25);
        // one frame apart: no in-betweens
        assert!(preset("inout", 1).is_empty());
        for (id, _) in PRESETS {
            assert_eq!(preset_of(&preset(id, 6)), Some(id));
            let p = preset(id, 9);
            assert!(p.windows(2).all(|w| w[0] < w[1]), "{id} in order");
        }
    }

    #[test]
    fn a_chart_drives_progress_through_its_ticks() {
        let c = vec![0.1, 0.3, 0.6];
        assert_eq!(at(&c, 0.0), 0.0);
        assert!((at(&c, 0.25) - 0.1).abs() < 1e-6);
        assert!((at(&c, 0.5) - 0.3).abs() < 1e-6);
        assert!((at(&c, 0.75) - 0.6).abs() < 1e-6);
        assert_eq!(at(&c, 1.0), 1.0);
        // halfway between two ticks: halfway between their places
        assert!((at(&c, 0.625) - 0.45).abs() < 1e-6);
        assert_eq!(at(&[], 0.4), 0.4, "no in-betweens: even");
    }

    #[test]
    fn a_chart_round_trips_as_an_ease() {
        let c = preset("thirds-in", 6);
        let e = encode(&c);
        assert!(e.starts_with("chart:"), "{e}");
        let back = decode(&e).unwrap();
        assert_eq!(back.len(), c.len());
        assert!(back.iter().zip(&c).all(|(a, b)| (a - b).abs() < 1e-4));
        assert_eq!(encode(&[0.5]), "chart:0.5");
        assert_eq!(eased("linear", 0.5), None);
        assert_eq!(eased("chart:0.2", 0.5), Some(0.2));
    }

    #[test]
    fn dragging_a_tick_keeps_them_in_order() {
        let mut c = vec![0.25, 0.5, 0.75];
        drag(&mut c, 1, 0.9);
        assert_eq!(c[1], 0.75);
        drag(&mut c, 0, -0.3);
        assert_eq!(c[0], 0.0);
        drag(&mut c, 2, 0.8);
        assert_eq!(c[2], 0.8);
        assert_eq!(preset_of(&c), None, "your own");
    }

    #[test]
    fn a_moved_key_stretches_the_chart() {
        let c = preset("even", 4);
        assert_eq!(refit(&c, 8), preset("even", 8));
        let (i, of, at) = place(&preset("in", 4), 10, 14, 12).unwrap();
        assert_eq!((i, of), (2, 3));
        assert!((at - 0.25).abs() < 1e-6);
        assert_eq!(place(&c, 10, 14, 10), None);
    }

    #[test]
    fn the_nearest_curve_for_an_ease_in_chart_is_ease_in() {
        let c = nearest_curve(&preset("in", 8));
        assert_eq!(c, super::super::motion::PRESET_CURVES[1].1);
    }
}
