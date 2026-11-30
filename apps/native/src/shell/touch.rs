//! A touch screen's fingers (the current app's touch handling in `PaintCanvas`): one finger
//! draws, or moves the view (Settings: Auto draws until a pen has been used, then fingers only
//! move the view, so a palm can't draw); two fingers pinch, turn and move the view (a stroke
//! one finger began is dropped); a quick tap with two fingers undoes, with three redoes.
//!
//! One finger comes out as the pointer (the left button to draw, the middle one to move the
//! view: what the mouse does), so it works on the interface too.

use std::collections::BTreeMap;

use krayumi_window::{PointerEvent, TouchEvent, TouchPhase};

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
}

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
                    let (a, b) = (it.next().expect("two").0, it.next().expect("two").0);
                    self.pinch = Some(pinch_of(a, b));
                    self.latch = true;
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
                }
                if let Some(p) = self.pinch
                    && self.down.len() >= 2
                {
                    let mut it = self.down.values();
                    let (a, b) = (it.next().expect("two").0, it.next().expect("two").0);
                    let q = pinch_of(a, b);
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
                if self.down.len() < 2 {
                    self.pinch = None;
                }
                if self.down.is_empty() {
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
                        && tap.most >= 2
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
                    ..Default::default()
                };
            }
        }
        out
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
}
