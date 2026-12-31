//! Living lines (the cel menu's Boil…): a drawing's lines wobble a little from drawing to
//! drawing, as if each had been traced again by hand. How far they wobble, how often they
//! change and how many tracings take turns are chosen; over the drawing on show or the
//! whole layer; all the time, or only on the frames where the layer is moving (its motion
//! keys, or its drawings changing), so a still pose stays still.
//!
//! The wobble is jitter added to each drawing's own pixels
//! ([`brush::Painter::boil_drawing`]): nothing is smoothed and no lines are matched. The
//! tracings are ordinary drawings on the layer, one undo step.
//!
//! Actions: `Boil…`, `Boil: close`, `Boil: apply <px> <frames each> <tracings> <moving 0|1>
//! <layer 0|1>`.

use std::collections::{BTreeMap, BTreeSet};

use super::Engine;
use super::frames::{self, Mark};
use super::motion;
use crate::state::State;

pub const OPEN: &str = frames::ops::BOIL;
pub const CLOSE: &str = "Boil: close";
pub const APPLY: &str = "Boil: apply ";
/// The least and most the lines wobble (px), and the most tracings and frames each.
pub const LEAST: f32 = 0.5;
pub const MOST: f32 = 12.0;
pub const TRACINGS: u32 = 8;
pub const EVERY: u32 = 8;
/// The most new drawings one go makes.
pub const MOST_DRAWINGS: usize = 600;

/// The card's choices ([`State::boil`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoilUi {
    /// how far the lines wobble (px)
    pub amount: f32,
    /// frames each tracing holds
    pub every: u32,
    /// how many take turns (the drawing itself is one)
    pub tracings: u32,
    /// only where the layer's moving
    pub moving: bool,
    /// the whole layer (else the drawing on show)
    pub layer: bool,
}

impl Default for BoilUi {
    fn default() -> Self {
        BoilUi {
            amount: 2.0,
            every: 2,
            tracings: 3,
            moving: false,
            layer: false,
        }
    }
}

impl BoilUi {
    /// The action that does it.
    pub fn action(&self) -> String {
        format!(
            "{APPLY}{:.2} {} {} {} {}",
            self.amount,
            self.every,
            self.tracings,
            u8::from(self.moving),
            u8::from(self.layer)
        )
    }

    fn read(rest: &str) -> Option<BoilUi> {
        let v: Vec<f32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
        let [amount, every, tracings, moving, layer] = v[..] else {
            return None;
        };
        amount.is_finite().then(|| BoilUi {
            amount: amount.clamp(LEAST, MOST),
            every: (every as u32).clamp(1, EVERY),
            tracings: (tracings as u32).clamp(2, TRACINGS),
            moving: moving > 0.5,
            layer: layer > 0.5,
        })
    }
}

/// Which tracing shows on each frame of `spelt` (from frame `from` of the cut): 0 the
/// drawing itself. `moving` says whether the layer moves on a frame (None: always boiling).
pub fn turns(
    len: usize,
    every: u32,
    tracings: u32,
    moving: Option<&dyn Fn(usize) -> bool>,
) -> Vec<u32> {
    let every = every.max(1) as usize;
    (0..len)
        .map(|k| {
            // (the whole of a tracing's frames, or none: never cut short by a frame)
            let slot = k / every;
            let on = moving.is_none_or(|m| (slot * every..((slot + 1) * every).min(len)).any(m));
            if on { slot as u32 % tracings.max(1) } else { 0 }
        })
        .collect()
}

/// Whether the layer moves on frame `f`: placed otherwise than on the frame before or
/// after, or showing another drawing than either.
fn moves(s: &State, layer: u32, spelt: &[(u32, Mark)], f: u32) -> bool {
    let at = |f: u32| motion::world_motion(s, layer, f as f32);
    let shows = |f: u32| spelt.get(f as usize).map(|x| x.0);
    let here = (at(f), shows(f));
    let last = spelt.len() as u32;
    (f > 0 && (at(f - 1), shows(f - 1)) != here)
        || (f + 1 < last && (at(f + 1), shows(f + 1)) != here)
}

fn boil(e: &mut Engine, s: &mut State, how: BoilUi) {
    let Some(t) = s.sheet.tracks.get(s.active_layer).filter(|t| t.kind == 'C') else {
        s.project.note = "Pick a layer with drawings on the timeline first.".into();
        return;
    };
    let layer = t.layer;
    let end = t.end();
    let mut spelt = t.spell(end);
    let (a, b) = if how.layer {
        (0, end)
    } else {
        match t
            .spans()
            .into_iter()
            .find(|(f, c)| (*f..f + c.hold).contains(&s.frame))
        {
            Some((f, c)) if c.drawing != 0 => (f, f + c.hold),
            _ => {
                s.project.note = "There's no drawing on this frame to boil.".into();
                return;
            }
        }
    };
    let whole = spelt.clone();
    let moving = |k: usize| moves(s, layer, &whole, a + k as u32);
    let which = turns(
        (b - a) as usize,
        how.every,
        how.tracings,
        how.moving.then_some(&moving as &dyn Fn(usize) -> bool),
    );
    // each drawing's tracings that show, made once
    let need: BTreeSet<(u32, u32)> = which
        .iter()
        .enumerate()
        .map(|(k, w)| (spelt[a as usize + k].0, *w))
        .filter(|(d, w)| *d != 0 && *w != 0)
        .collect();
    if need.is_empty() {
        s.project.note = if how.moving {
            "Nothing moves here, so nothing boils: turn off “Only while it moves”, or add motion."
        } else {
            "Hold the drawing for more frames first: its tracings take turns over them."
        }
        .into();
        return;
    }
    if need.len() > MOST_DRAWINGS {
        s.project.note = format!(
            "That would make {} drawings: change less often, or boil one drawing at a time.",
            need.len()
        );
        return;
    }
    frames::catch_up(e, s);
    let ds: Vec<u32> = need
        .iter()
        .map(|n| n.0)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    frames::load_drawings(e, &ds);
    let mut made: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for &(d, w) in &need {
        // (the seed is the drawing's too: two drawings don't wobble alike)
        let n = e
            .painter
            .boil_drawing(d, how.amount, w.wrapping_add(d.wrapping_mul(97)));
        if n == 0 {
            s.project.note = "Finish what you're drawing first, then boil it.".into();
            return;
        }
        e.frames.mark_changed(n);
        made.insert((d, w), n);
    }
    for (k, w) in which.iter().enumerate() {
        let x = &mut spelt[a as usize + k];
        if let Some(n) = made.get(&(x.0, *w)) {
            *x = (*n, Mark::None);
        }
    }
    if let Some(t) = s.sheet.tracks.iter_mut().find(|t| t.layer == layer) {
        t.unspell(&spelt);
    }
    frames::sync(e, s);
    s.boil = None;
    s.project.note = format!(
        "Living lines: {} new drawing{}.",
        made.len(),
        if made.len() == 1 { "" } else { "s" }
    );
}

/// Opens, closes or boils. Whether `name` was one of its actions.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.boil = Some(s.boil_last);
    } else if name == CLOSE {
        s.boil = None;
    } else if let Some(rest) = name.strip_prefix(APPLY) {
        if let Some(how) = BoilUi::read(rest) {
            s.boil_last = how;
            boil(e, s, how);
        }
    } else {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;
    use std::time::Instant;

    #[test]
    fn tracings_take_turns_and_rest_when_it_does() {
        assert_eq!(turns(7, 2, 3, None), [0, 0, 1, 1, 2, 2, 0]);
        assert_eq!(turns(4, 1, 2, None), [0, 1, 0, 1]);
        // moving on frames 2 and 3 only
        let m = |k: usize| (2..4).contains(&k);
        assert_eq!(turns(8, 2, 3, Some(&m)), [0, 0, 1, 1, 0, 0, 0, 0]);
    }

    /// A drawing held over 12 frames on the first cel layer.
    fn held() -> (Engine, State, u32) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.onion = false;
        let mut e = Engine::new(200, 160);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 200 * 160 * 4];
        for x in 30..170 {
            for y in 78..82 {
                let i = (y * 200 + x) * 4;
                px[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        s.sheet.tracks[li].cels = vec![frames::Cel::new(d, 12, Mark::None)];
        frames::sheet_changed(&mut e, &mut s);
        s.frame = 0;
        e.tick(&mut s, Instant::now());
        (e, s, d)
    }

    fn act(e: &mut Engine, s: &mut State, how: BoilUi) {
        e.apply(s, &Action::Other(how.action()));
        e.tick(s, Instant::now());
    }

    #[test]
    fn the_strength_and_the_speed_are_chosen() {
        let (mut e, mut s, d) = held();
        let how = BoilUi {
            amount: 6.0,
            every: 3,
            tracings: 4,
            ..Default::default()
        };
        act(&mut e, &mut s, how);
        let t = s.sheet.tracks[s.active_layer].clone();
        let c: Vec<(u32, u32)> = t.cels.iter().map(|c| (c.drawing, c.hold)).collect();
        assert_eq!(c.iter().map(|x| x.1).collect::<Vec<_>>(), [3, 3, 3, 3]);
        assert_eq!(c[0].0, d);
        let off = |e: &mut Engine, d: u32| {
            frames::load_drawings(e, &[d]);
            let px = e.painter.drawing_rgba(d);
            (0..160 * 200)
                .filter(|i| px[i * 4 + 3] > 128)
                .map(|i| ((i / 200) as f32 - 79.5).abs())
                .fold(0.0f32, f32::max)
        };
        let far = off(&mut e, c[1].0);
        assert!(far > 3.0, "wobbles further when asked: {far}");
        // one undo step
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sheet.tracks[s.active_layer].cels.len(), 1);
        let soft = BoilUi {
            amount: 1.0,
            every: 1,
            tracings: 2,
            ..Default::default()
        };
        act(&mut e, &mut s, soft);
        let t = &s.sheet.tracks[s.active_layer];
        assert_eq!(t.cels.len(), 12, "two tracings, turn about");
        assert_eq!(t.cels[1].drawing, t.cels[3].drawing);
        let near = off(&mut e, s.sheet.tracks[s.active_layer].cels[1].drawing);
        assert!(near < far, "{near} < {far}");
        assert_eq!(s.boil_last, soft, "remembered for next time");
    }

    #[test]
    fn only_while_it_moves() {
        let (mut e, mut s, d) = held();
        let layer = s.sheet.tracks[s.active_layer].layer;
        let how = BoilUi {
            moving: true,
            layer: true,
            ..Default::default()
        };
        // still: nothing's made, and it says so
        act(&mut e, &mut s, how);
        assert_eq!(s.sheet.tracks[s.active_layer].cels.len(), 1);
        assert!(s.project.note.contains("Nothing moves"));
        // sliding over frames 5–9
        let key = |f: u32, x: f32| ppstudio::MotionKey::plain(f, 1.0, (x, 0.0), 1.0, 0.0, "linear");
        s.motion.insert(layer, vec![key(4, 0.0), key(8, 40.0)]);
        e.tick(&mut s, Instant::now());
        act(&mut e, &mut s, how);
        let t = &s.sheet.tracks[s.active_layer];
        assert_eq!((t.drawing_at(0), t.drawing_at(3)), (d, d));
        assert_ne!(t.drawing_at(4), d);
        assert_eq!((t.drawing_at(10), t.drawing_at(11)), (d, d));
    }
}
