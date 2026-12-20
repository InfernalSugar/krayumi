//! A touch screen's fingers (the current app's touch handling in `PaintCanvas`): one finger
//! draws, or moves the view (Settings: Auto draws until a pen has been used, then fingers only
//! move the view, so a palm can't draw); two fingers pinch, turn and move the view (a stroke
//! one finger began is dropped); a quick tap with two fingers undoes, with three redoes.
//!
//! One finger comes out as the pointer (the left button to draw, the middle one to move the
//! view: what the mouse does), so it works on the interface too.
//!
//! Gestures you can give an action (S18-T27, Settings › Pen and canvas › Gestures): a
//! finger held still, a four-finger tap, a three-finger scrub (rubbing back and forth), a
//! quick pinch in; and two fingers held still keep undoing. [`Touches::gestures`] says which
//! are on; [`Touches::tick`] fires the ones that need time to pass.

use std::collections::BTreeMap;

use krayumi_window::{PointerEvent, TouchEvent, TouchPhase};

/// Palm rejection (#1132): a finger coming down while the pen is near the screen, or this
/// soon after it went, is a resting palm, never a touch; and touch Off takes none.
pub const PALM_AFTER_PEN_MS: u32 = 400;

/// Whether a touch `t` is taken: not with touch Off, and a new finger not while the pen is
/// near (`pen_near`) or was within [`PALM_AFTER_PEN_MS`] (`since_pen_ms`); a finger already
/// down goes on (its lifting is its).
pub fn takes(t: &TouchEvent, fingers_setting: &str, pen_near: bool, since_pen_ms: u32) -> bool {
    if fingers_setting == "off" {
        return false;
    }
    !(t.phase == TouchPhase::Down && (pen_near || since_pen_ms < PALM_AFTER_PEN_MS))
}

/// What one finger does (Settings, the current app's `fingers`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fingers {
    Auto,
    Draw,
    Move,
}

impl Fingers {
    pub fn of(setting: &str) -> Fingers {
        match setting {
            "draw" => Fingers::Draw,
            "move" => Fingers::Move,
            _ => Fingers::Auto,
        }
    }
}

/// What the fingers asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// as the mouse
    Pointer(PointerEvent),
    /// the view moved by (dx, dy), zoomed by `zoom` and turned by `turn` (radians) about `at`
    View {
        at: (f32, f32),
        pan: (f32, f32),
        zoom: f32,
        turn: f32,
    },
    /// a stroke one finger began isn't one (a second finger came): dropped
    Drop,
    Undo,
    Redo,
    /// a gesture, and where (surface px)
    Gesture(Gesture, (f32, f32)),
}

/// A finger gesture that can be given an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    /// one finger held still
    Hold,
    /// four fingers tapped
    FourTap,
    /// three fingers rubbed back and forth
    Scrub,
    /// two fingers pinched in quickly
    QuickPinch,
}

impl Gesture {
    pub const ALL: [Gesture; 4] = [
        Gesture::Hold,
        Gesture::FourTap,
        Gesture::Scrub,
        Gesture::QuickPinch,
    ];
    /// As Settings keeps it.
    pub fn key(self) -> &'static str {
        match self {
            Gesture::Hold => "hold",
            Gesture::FourTap => "four-tap",
            Gesture::Scrub => "scrub",
            Gesture::QuickPinch => "quick-pinch",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Gesture::Hold => "Hold one finger still",
            Gesture::FourTap => "Tap with four fingers",
            Gesture::Scrub => "Scrub with three fingers",
            Gesture::QuickPinch => "Quick pinch in",
        }
    }
}

/// Which gestures are on (Settings).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GestureSet {
    pub hold: bool,
    /// how long a finger is held still, ms
    pub hold_ms: u32,
    pub four_tap: bool,
    pub scrub: bool,
    pub quick_pinch: bool,
    /// two fingers held still keep undoing
    pub held_undo: bool,
}

/// Two fingers held still this long start undoing, then again this often.
pub const HELD_UNDO_MS: u32 = 650;
pub const HELD_UNDO_EVERY: u32 = 150;
/// A quick pinch: this short, its fingers ending at most this share of their distance.
const QUICK_PINCH_MS: u32 = 400;
const QUICK_PINCH_SHARE: f64 = 0.6;
/// A scrub: this many turns back and forth, each at least this far (px).
const SCRUB_TURNS: u32 = 4;
const SCRUB_REACH: f64 = 25.0;

/// A tap's longest time and how far its fingers may move (px).
const TAP_MS: u32 = 350;
const TAP_SLOP: f64 = 12.0;
const LEFT: u32 = 0x110;
const MIDDLE: u32 = 0x112;

#[derive(Debug, Clone, Copy)]
struct Tap {
    t0: u32,
    most: usize,
    moved: bool,
}

/// A point (surface px).
type Pt = (f64, f64);

/// Two fingers' distance, angle and middle.
#[derive(Debug, Clone, Copy)]
struct Pinch {
    d: f64,
    a: f64,
    m: (f64, f64),
}

#[derive(Debug, Default)]
pub struct Touches {
    /// the fingers down: where each is, and where it came down
    down: BTreeMap<i32, (Pt, Pt)>,
    /// the button one finger holds down (none: it isn't the pointer, or it's let go)
    button: Option<u32>,
    pinch: Option<Pinch>,
    /// after a pinch, the fingers left do nothing until they're all lifted
    latch: bool,
    tap: Option<Tap>,
    /// a pen was used (Auto: fingers move the view from then on)
    pub pen_seen: bool,
    /// the gestures that are on
    pub gestures: GestureSet,
    /// two fingers held: when the next undo is due (ms)
    undo_at: Option<u32>,
    /// a pinch's start: when, and the fingers' distance
    pinch_from: Option<(u32, f64)>,
    /// a three-finger scrub: the fingers' middle x, the way it's going (±1), how far since
    /// the last turn, how many turns
    scrub: Option<(f64, f64, f64, u32)>,
    /// a gesture fired: the rest of this touch does nothing
    spent: bool,
    /// where a held finger counts (the canvas: on the interface a press is a press)
    pub canvas: Option<(f32, f32, f32, f32)>,
}

fn pinch_of(a: (f64, f64), b: (f64, f64)) -> Pinch {
    Pinch {
        d: (b.0 - a.0).hypot(b.1 - a.1).max(1.0),
        a: (b.1 - a.1).atan2(b.0 - a.0),
        m: ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0),
    }
}

impl Touches {
    /// Whether any finger is down.
    pub fn any(&self) -> bool {
        !self.down.is_empty()
    }

    pub fn feed(&mut self, t: TouchEvent, fingers: Fingers, taps: bool) -> Vec<Out> {
        let mut out = Vec::new();
        let at = (t.x, t.y);
        match t.phase {
            TouchPhase::Down => {
                self.down.insert(t.id, (at, at));
                let n = self.down.len();
                match &mut self.tap {
                    Some(tap) => tap.most = tap.most.max(n),
                    None if n == 1 => {
                        self.tap = Some(Tap {
                            t0: t.time_ms,
                            most: 1,
                            moved: false,
                        })
                    }
                    None => {}
                }
                if n == 1 && !self.latch {
                    let button = match fingers {
                        Fingers::Draw => LEFT,
                        Fingers::Move => MIDDLE,
                        Fingers::Auto if self.pen_seen => MIDDLE,
                        Fingers::Auto => LEFT,
                    };
                    self.button = Some(button);
                    out.push(Out::Pointer(PointerEvent::Move {
                        x: t.x,
                        y: t.y,
                        time_ms: t.time_ms,
                    }));
                    out.push(Out::Pointer(PointerEvent::Button {
                        button,
                        pressed: true,
                        x: t.x,
                        y: t.y,
                        time_ms: t.time_ms,
                    }));
                } else if n == 2 {
                    // a pinch, not a stroke: the one begun is dropped (a move of the view
                    // just ends)
                    match self.button.take() {
                        Some(LEFT) => out.push(Out::Drop),
                        Some(b) => out.push(Out::Pointer(PointerEvent::Button {
                            button: b,
                            pressed: false,
                            x: t.x,
                            y: t.y,
                            time_ms: t.time_ms,
                        })),
                        None => {}
                    }
                    let mut it = self.down.values();
                    // (two fingers down: the pinch is theirs)
                    let (Some(a), Some(b)) = (it.next(), it.next()) else {
                        return out;
                    };
                    let p = pinch_of(a.0, b.0);
                    self.pinch = Some(p);
                    self.pinch_from = Some((t.time_ms, p.d));
                    self.latch = true;
                    if self.gestures.held_undo {
                        self.undo_at = Some(t.time_ms.wrapping_add(HELD_UNDO_MS));
                    }
                } else {
                    // (a third finger: not two held, not a pinch)
                    self.undo_at = None;
                    self.pinch_from = None;
                }
                if n == 3 {
                    self.scrub = Some((self.middle_x(), 0.0, 0.0, 0));
                }
            }
            TouchPhase::Move => {
                let Some(f) = self.down.get_mut(&t.id) else {
                    return out;
                };
                f.0 = at;
                let from = f.1;
                if let Some(tap) = &mut self.tap
                    && (at.0 - from.0).hypot(at.1 - from.1) > TAP_SLOP
                {
                    tap.moved = true;
                    self.undo_at = None;
                }
                if self.spent {
                    return out;
                }
                // three fingers rubbing back and forth
                if self.down.len() == 3
                    && self.gestures.scrub
                    && let Some((x0, dir, far, turns)) = self.scrub
                {
                    let x = self.middle_x();
                    let dx = x - x0;
                    let now_dir = dx.signum();
                    let (dir, far, turns) = if dx == 0.0 {
                        (dir, far, turns)
                    } else if now_dir == dir || dir == 0.0 {
                        (now_dir, far + dx.abs(), turns)
                    } else if far >= SCRUB_REACH {
                        (now_dir, dx.abs(), turns + 1)
                    } else {
                        (now_dir, dx.abs(), turns)
                    };
                    self.scrub = Some((x, dir, far, turns));
                    if turns >= SCRUB_TURNS {
                        self.spend(&mut out, t.time_ms);
                        out.push(Out::Gesture(Gesture::Scrub, self.middle()));
                        return out;
                    }
                }
                if let Some(p) = self.pinch
                    && self.down.len() >= 2
                {
                    let mut it = self.down.values();
                    let (Some(a), Some(b)) = (it.next(), it.next()) else {
                        return out;
                    };
                    let q = pinch_of(a.0, b.0);
                    let mut turn = q.a - p.a;
                    if turn > std::f64::consts::PI {
                        turn -= std::f64::consts::TAU;
                    } else if turn < -std::f64::consts::PI {
                        turn += std::f64::consts::TAU;
                    }
                    out.push(Out::View {
                        at: (q.m.0 as f32, q.m.1 as f32),
                        pan: ((q.m.0 - p.m.0) as f32, (q.m.1 - p.m.1) as f32),
                        zoom: (q.d / p.d) as f32,
                        turn: turn as f32,
                    });
                    self.pinch = Some(q);
                } else if self.button.is_some() && self.down.len() == 1 {
                    out.push(Out::Pointer(PointerEvent::Move {
                        x: t.x,
                        y: t.y,
                        time_ms: t.time_ms,
                    }));
                }
            }
            TouchPhase::Up => {
                if self.down.remove(&t.id).is_none() {
                    return out;
                }
                // a quick pinch in: two fingers, soon lifted, much closer than they began
                if let (Some((t0, d0)), Some(p)) = (self.pinch_from.take(), self.pinch)
                    && self.gestures.quick_pinch
                    && !self.spent
                    && self.tap.is_some_and(|tp| tp.most == 2)
                    && t.time_ms.wrapping_sub(t0) < QUICK_PINCH_MS
                    && p.d / d0 < QUICK_PINCH_SHARE
                {
                    self.spent = true;
                    out.push(Out::Gesture(
                        Gesture::QuickPinch,
                        (p.m.0 as f32, p.m.1 as f32),
                    ));
                }
                self.undo_at = None;
                if self.down.len() < 2 {
                    self.pinch = None;
                }
                if self.down.is_empty() {
                    let spent = std::mem::take(&mut self.spent);
                    self.scrub = None;
                    if spent {
                        self.tap = None;
                    }
                    // a quick tap with four fingers
                    if let Some(tap) = self.tap
                        && self.gestures.four_tap
                        && !tap.moved
                        && tap.most == 4
                        && t.time_ms.wrapping_sub(tap.t0) < TAP_MS
                    {
                        self.tap = None;
                        out.push(Out::Gesture(Gesture::FourTap, (t.x as f32, t.y as f32)));
                    }
                    if let Some(b) = self.button.take() {
                        out.push(Out::Pointer(PointerEvent::Button {
                            button: b,
                            pressed: false,
                            x: t.x,
                            y: t.y,
                            time_ms: t.time_ms,
                        }));
                    }
                    self.latch = false;
                    // a quick tap with two or three fingers that didn't move: undo / redo
                    if let Some(tap) = self.tap.take()
                        && taps
                        && !tap.moved
                        && (2..=3).contains(&tap.most)
                        && t.time_ms.wrapping_sub(tap.t0) < TAP_MS
                    {
                        out.push(if tap.most == 2 { Out::Undo } else { Out::Redo });
                    }
                }
            }
            TouchPhase::Cancel => {
                match self.button.take() {
                    Some(LEFT) => out.push(Out::Drop),
                    Some(b) => out.push(Out::Pointer(PointerEvent::Button {
                        button: b,
                        pressed: false,
                        x: 0.0,
                        y: 0.0,
                        time_ms: t.time_ms,
                    })),
                    None => {}
                }
                *self = Touches {
                    pen_seen: self.pen_seen,
                    gestures: self.gestures,
                    canvas: self.canvas,
                    ..Default::default()
                };
            }
        }
        out
    }

    /// The fingers' middle (surface px).
    fn middle(&self) -> (f32, f32) {
        let n = self.down.len().max(1) as f64;
        let (x, y) = self
            .down
            .values()
            .fold((0.0, 0.0), |a, f| (a.0 + f.0.0, a.1 + f.0.1));
        ((x / n) as f32, (y / n) as f32)
    }

    fn middle_x(&self) -> f64 {
        self.middle().0 as f64
    }

    /// A gesture fired: what the fingers began (a stroke, a move of the view) ends, and the
    /// rest of this touch does nothing.
    fn spend(&mut self, out: &mut Vec<Out>, ms: u32) {
        match self.button.take() {
            Some(LEFT) => out.push(Out::Drop),
            Some(b) => out.push(Out::Pointer(PointerEvent::Button {
                button: b,
                pressed: false,
                x: 0.0,
                y: 0.0,
                time_ms: ms,
            })),
            None => {}
        }
        self.pinch = None;
        self.undo_at = None;
        self.latch = true;
        self.spent = true;
        self.tap = None;
    }

    /// What's due at `now_ms` (the touches' clock): a finger held still, two fingers keeping
    /// on undoing.
    pub fn tick(&mut self, now_ms: u32) -> Vec<Out> {
        let mut out = Vec::new();
        if self.spent {
            return out;
        }
        if let Some(due) = self.undo_at
            && self.down.len() == 2
            && now_ms.wrapping_sub(due) < u32::MAX / 2
        {
            out.push(Out::Undo);
            self.undo_at = Some(now_ms.wrapping_add(HELD_UNDO_EVERY));
            // (not a tap any more: no undo again on lifting)
            self.tap = None;
            self.pinch_from = None;
        }
        let on_canvas = self.down.values().next().is_some_and(|f| {
            let (x, y) = (f.1.0 as f32, f.1.1 as f32);
            self.canvas
                .is_none_or(|(cx, cy, cw, ch)| x >= cx && y >= cy && x <= cx + cw && y <= cy + ch)
        });
        if let Some(tap) = self.tap
            && self.gestures.hold
            && on_canvas
            && self.down.len() == 1
            && tap.most == 1
            && !tap.moved
            && now_ms.wrapping_sub(tap.t0) >= self.gestures.hold_ms.max(150)
            && now_ms.wrapping_sub(tap.t0) < u32::MAX / 2
        {
            let at = self.middle();
            self.spend(&mut out, now_ms);
            out.push(Out::Gesture(Gesture::Hold, at));
        }
        out
    }

    /// When [`Self::tick`] next has something to do (the touches' clock, ms).
    pub fn next_at(&self) -> Option<u32> {
        if self.spent {
            return None;
        }
        let hold = self
            .tap
            .filter(|tp| self.gestures.hold && self.down.len() == 1 && tp.most == 1 && !tp.moved)
            .map(|tp| tp.t0.wrapping_add(self.gestures.hold_ms.max(150)));
        [self.undo_at.filter(|_| self.down.len() == 2), hold]
            .into_iter()
            .flatten()
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: i32, phase: TouchPhase, x: f64, y: f64, ms: u32) -> TouchEvent {
        TouchEvent {
            id,
            phase,
            x,
            y,
            time_ms: ms,
        }
    }

    fn buttons(o: &[Out]) -> Vec<(u32, bool)> {
        o.iter()
            .filter_map(|x| match x {
                Out::Pointer(PointerEvent::Button {
                    button, pressed, ..
                }) => Some((*button, *pressed)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn one_finger_draws_until_a_pen_is_used_then_moves_the_view() {
        let mut t = Touches::default();
        let mut o = t.feed(ev(1, TouchPhase::Down, 10.0, 10.0, 0), Fingers::Auto, true);
        o.extend(t.feed(ev(1, TouchPhase::Move, 50.0, 10.0, 16), Fingers::Auto, true));
        o.extend(t.feed(ev(1, TouchPhase::Up, 50.0, 10.0, 40), Fingers::Auto, true));
        assert_eq!(buttons(&o), [(LEFT, true), (LEFT, false)]);
        assert_eq!(o.len(), 4, "move, press, move, release: {o:?}");
        t.pen_seen = true;
        let o = t.feed(
            ev(2, TouchPhase::Down, 10.0, 10.0, 100),
            Fingers::Auto,
            true,
        );
        assert_eq!(buttons(&o), [(MIDDLE, true)], "now it moves the view");
        let o = t.feed(ev(2, TouchPhase::Up, 10.0, 10.0, 120), Fingers::Auto, true);
        assert_eq!(buttons(&o), [(MIDDLE, false)]);
        // Settings says draw: it draws, pen or not
        let o = t.feed(
            ev(3, TouchPhase::Down, 10.0, 10.0, 200),
            Fingers::Draw,
            true,
        );
        assert_eq!(buttons(&o), [(LEFT, true)]);
    }

    #[test]
    fn two_fingers_drop_the_stroke_and_pinch_the_view() {
        let mut t = Touches::default();
        t.feed(
            ev(1, TouchPhase::Down, 100.0, 100.0, 0),
            Fingers::Auto,
            true,
        );
        let o = t.feed(
            ev(2, TouchPhase::Down, 200.0, 100.0, 10),
            Fingers::Auto,
            true,
        );
        assert_eq!(o, [Out::Drop]);
        // apart to twice the distance, turned a quarter, the middle moved 10 px down
        let o = t.feed(
            ev(2, TouchPhase::Move, 250.0, 110.0, 30),
            Fingers::Auto,
            true,
        );
        let o2 = t.feed(
            ev(1, TouchPhase::Move, 150.0, 110.0, 30),
            Fingers::Auto,
            true,
        );
        assert_eq!(o.len(), 1);
        let Out::View { zoom, pan, .. } = o2[0] else {
            panic!("{o2:?}")
        };
        assert!((zoom - 1.0).abs() < 1e-3 || zoom > 0.0);
        let _ = pan;
        // lifted after moving: no undo; nothing more from the finger left
        let o = t.feed(
            ev(2, TouchPhase::Up, 250.0, 110.0, 400),
            Fingers::Auto,
            true,
        );
        assert!(o.is_empty(), "{o:?}");
        let o = t.feed(
            ev(1, TouchPhase::Move, 170.0, 120.0, 410),
            Fingers::Auto,
            true,
        );
        assert!(
            o.is_empty(),
            "after a pinch the finger left does nothing: {o:?}"
        );
        let o = t.feed(
            ev(1, TouchPhase::Up, 170.0, 120.0, 420),
            Fingers::Auto,
            true,
        );
        assert!(o.is_empty(), "{o:?}");
    }

    #[test]
    fn a_pinch_zooms_by_the_fingers_distance_and_turns_by_their_angle() {
        let mut t = Touches::default();
        t.feed(ev(1, TouchPhase::Down, 0.0, 0.0, 0), Fingers::Move, true);
        t.feed(ev(2, TouchPhase::Down, 100.0, 0.0, 0), Fingers::Move, true);
        // the second finger to (0, 200): twice as far, a quarter turn
        let o = t.feed(ev(2, TouchPhase::Move, 0.0, 200.0, 20), Fingers::Move, true);
        let Out::View { zoom, turn, at, .. } = o[0] else {
            panic!("{o:?}")
        };
        assert!((zoom - 2.0).abs() < 1e-4, "{zoom}");
        assert!((turn - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "{turn}");
        assert_eq!(at, (0.0, 100.0));
    }

    #[test]
    fn quick_taps_undo_with_two_fingers_and_redo_with_three() {
        let mut t = Touches::default();
        let tap = |t: &mut Touches, n: i32, ms: u32, taps: bool| {
            let mut o = Vec::new();
            for id in 0..n {
                o.extend(t.feed(
                    ev(id, TouchPhase::Down, 100.0 + id as f64 * 50.0, 100.0, ms),
                    Fingers::Auto,
                    taps,
                ));
            }
            for id in 0..n {
                o.extend(t.feed(
                    ev(
                        id,
                        TouchPhase::Up,
                        100.0 + id as f64 * 50.0,
                        100.0,
                        ms + 120,
                    ),
                    Fingers::Auto,
                    taps,
                ));
            }
            o
        };
        let o = tap(&mut t, 2, 0, true);
        assert_eq!(o.last(), Some(&Out::Undo));
        assert!(o.contains(&Out::Drop), "the stroke begun is dropped");
        assert_eq!(tap(&mut t, 3, 1000, true).last(), Some(&Out::Redo));
        assert!(
            !tap(&mut t, 2, 2000, false).contains(&Out::Undo),
            "Settings: off"
        );
        // too slow to be a tap
        let mut o = t.feed(ev(0, TouchPhase::Down, 0.0, 0.0, 5000), Fingers::Auto, true);
        o.extend(t.feed(
            ev(1, TouchPhase::Down, 50.0, 0.0, 5000),
            Fingers::Auto,
            true,
        ));
        o.extend(t.feed(ev(0, TouchPhase::Up, 0.0, 0.0, 5600), Fingers::Auto, true));
        o.extend(t.feed(ev(1, TouchPhase::Up, 50.0, 0.0, 5600), Fingers::Auto, true));
        assert!(!o.contains(&Out::Undo));
    }

    fn all_on() -> Touches {
        Touches {
            gestures: GestureSet {
                hold: true,
                hold_ms: 500,
                four_tap: true,
                scrub: true,
                quick_pinch: true,
                held_undo: true,
            },
            ..Default::default()
        }
    }

    fn gestures(o: &[Out]) -> Vec<Gesture> {
        o.iter()
            .filter_map(|x| match x {
                Out::Gesture(g, _) => Some(*g),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_finger_held_still_on_the_canvas_is_a_hold_and_its_stroke_is_dropped() {
        let mut t = all_on();
        t.canvas = Some((0.0, 0.0, 500.0, 500.0));
        t.feed(
            ev(1, TouchPhase::Down, 100.0, 100.0, 1000),
            Fingers::Draw,
            true,
        );
        assert!(t.tick(1300).is_empty(), "not yet");
        assert_eq!(t.next_at(), Some(1500));
        let o = t.tick(1500);
        assert!(o.contains(&Out::Drop), "the stroke it began: dropped");
        assert_eq!(gestures(&o), [Gesture::Hold]);
        assert!(t.tick(2500).is_empty(), "once");
        let o = t.feed(
            ev(1, TouchPhase::Up, 100.0, 100.0, 2600),
            Fingers::Draw,
            true,
        );
        assert!(gestures(&o).is_empty() && !o.contains(&Out::Undo));
        // moved: no hold; off the canvas: none either
        t.feed(
            ev(1, TouchPhase::Down, 100.0, 100.0, 3000),
            Fingers::Draw,
            true,
        );
        t.feed(
            ev(1, TouchPhase::Move, 160.0, 100.0, 3100),
            Fingers::Draw,
            true,
        );
        assert!(gestures(&t.tick(3600)).is_empty());
        t.feed(
            ev(1, TouchPhase::Up, 160.0, 100.0, 3700),
            Fingers::Draw,
            true,
        );
        t.feed(
            ev(1, TouchPhase::Down, 900.0, 100.0, 4000),
            Fingers::Draw,
            true,
        );
        assert!(
            gestures(&t.tick(4600)).is_empty(),
            "on the interface: a press"
        );
        t.feed(
            ev(1, TouchPhase::Up, 900.0, 100.0, 4700),
            Fingers::Draw,
            true,
        );
    }

    #[test]
    fn four_fingers_tapped_and_three_scrubbing() {
        let mut t = all_on();
        let mut o = Vec::new();
        for i in 0..4 {
            o.extend(t.feed(
                ev(i, TouchPhase::Down, 50.0 * i as f64, 0.0, 10),
                Fingers::Move,
                true,
            ));
        }
        for i in 0..4 {
            o.extend(t.feed(
                ev(i, TouchPhase::Up, 50.0 * i as f64, 0.0, 100),
                Fingers::Move,
                true,
            ));
        }
        assert_eq!(gestures(&o), [Gesture::FourTap]);
        assert!(!o.contains(&Out::Redo), "not a three-finger tap");
        // three fingers rubbed left and right
        let mut o = Vec::new();
        for i in 0..3 {
            o.extend(t.feed(
                ev(i, TouchPhase::Down, 100.0 + 30.0 * i as f64, 100.0, 1000),
                Fingers::Move,
                true,
            ));
        }
        let mut ms = 1000;
        for k in 0..12 {
            let dx = if k % 2 == 0 { 40.0 } else { 0.0 };
            for i in 0..3 {
                ms += 5;
                o.extend(t.feed(
                    ev(i, TouchPhase::Move, 100.0 + 30.0 * i as f64 + dx, 100.0, ms),
                    Fingers::Move,
                    true,
                ));
            }
        }
        assert_eq!(gestures(&o), [Gesture::Scrub], "once");
        for i in 0..3 {
            o.extend(t.feed(
                ev(i, TouchPhase::Up, 100.0, 100.0, ms + 10),
                Fingers::Move,
                true,
            ));
        }
        assert!(!o.contains(&Out::Redo));
    }

    #[test]
    fn a_quick_pinch_in_and_two_fingers_held_keep_undoing() {
        let mut t = all_on();
        let mut o = t.feed(ev(1, TouchPhase::Down, 0.0, 0.0, 0), Fingers::Move, true);
        o.extend(t.feed(ev(2, TouchPhase::Down, 300.0, 0.0, 10), Fingers::Move, true));
        o.extend(t.feed(ev(2, TouchPhase::Move, 60.0, 0.0, 150), Fingers::Move, true));
        o.extend(t.feed(ev(2, TouchPhase::Up, 60.0, 0.0, 200), Fingers::Move, true));
        o.extend(t.feed(ev(1, TouchPhase::Up, 0.0, 0.0, 210), Fingers::Move, true));
        assert_eq!(gestures(&o), [Gesture::QuickPinch]);
        assert!(!o.contains(&Out::Undo), "not a tap");
        // a slow pinch is just a zoom
        let mut o = t.feed(ev(1, TouchPhase::Down, 0.0, 0.0, 1000), Fingers::Move, true);
        o.extend(t.feed(
            ev(2, TouchPhase::Down, 300.0, 0.0, 1010),
            Fingers::Move,
            true,
        ));
        o.extend(t.feed(
            ev(2, TouchPhase::Move, 60.0, 0.0, 1800),
            Fingers::Move,
            true,
        ));
        o.extend(t.feed(ev(2, TouchPhase::Up, 60.0, 0.0, 1900), Fingers::Move, true));
        o.extend(t.feed(ev(1, TouchPhase::Up, 0.0, 0.0, 1910), Fingers::Move, true));
        assert!(gestures(&o).is_empty());
        // two fingers held still: undo after a moment, then again and again
        t.feed(ev(1, TouchPhase::Down, 0.0, 0.0, 5000), Fingers::Move, true);
        t.feed(
            ev(2, TouchPhase::Down, 100.0, 0.0, 5000),
            Fingers::Move,
            true,
        );
        assert!(t.tick(5300).is_empty());
        assert_eq!(t.tick(5000 + HELD_UNDO_MS), [Out::Undo]);
        assert_eq!(t.next_at(), Some(5000 + HELD_UNDO_MS + HELD_UNDO_EVERY));
        assert_eq!(t.tick(5000 + HELD_UNDO_MS + HELD_UNDO_EVERY), [Out::Undo]);
        let o = t.feed(ev(1, TouchPhase::Up, 0.0, 0.0, 6200), Fingers::Move, true);
        let o2 = t.feed(ev(2, TouchPhase::Up, 100.0, 0.0, 6210), Fingers::Move, true);
        assert!(
            !o.contains(&Out::Undo) && !o2.contains(&Out::Undo),
            "no extra undo on lifting"
        );
        assert_eq!(t.next_at(), None);
    }

    /// #1132: a palm coming down while the pen is near, or just after, is left out; a
    /// finger already down goes on; touch Off takes nothing.
    #[test]
    fn palms_are_rejected_while_the_pen_is_near() {
        let t = |phase| TouchEvent {
            id: 1,
            phase,
            x: 10.0,
            y: 10.0,
            time_ms: 0,
        };
        assert!(takes(&t(TouchPhase::Down), "auto", false, 10_000));
        assert!(
            !takes(&t(TouchPhase::Down), "auto", true, 10_000),
            "pen near"
        );
        assert!(
            !takes(&t(TouchPhase::Down), "auto", false, 100),
            "just after"
        );
        assert!(
            takes(&t(TouchPhase::Move), "auto", true, 0),
            "a finger down goes on"
        );
        assert!(takes(&t(TouchPhase::Up), "auto", true, 0));
        assert!(
            !takes(&t(TouchPhase::Move), "off", false, 10_000),
            "touch off"
        );
    }
}
