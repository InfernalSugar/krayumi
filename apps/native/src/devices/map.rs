//! What each device control does: a control is given to one of the app's shortcuts (by its
//! id, as Keyboard shortcuts lists them), and using it is pressing that shortcut's key.
//! A button is held as long as it's held (so Undo keeps undoing, R flips while held); a
//! stick or trigger pushed past half way presses once, then again and again, faster the
//! further it's pushed; a ring, strip or dial presses once a step.
//!
//! Kept in Settings (`deviceMaps`), per device name. A device with none of its own uses the
//! usual layout for its kind ([`usual`]).

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{Control, DeviceEvent, Kind};

/// One control given to an action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mapping {
    pub control: Control,
    /// a shortcut's id (`brush`, `undo`, `next-frame`…), or [`SHOW_MAP`]
    pub action: String,
}

/// Each device's mappings, by its name.
pub type Maps = BTreeMap<String, Vec<Mapping>>;

/// The action that shows (or hides) the card of what the buttons do.
pub const SHOW_MAP: &str = "device-map";
/// The action that turns a remote's dial or ring to its next mode (#1133).
pub const DIAL_MODE: &str = "dial-mode";
/// A dial's modes (#1133), switched by the button given [`DIAL_MODE`]: (name, a step one
/// way, a step the other).
pub const DIAL_MODES: [(&str, &str, &str); 5] = [
    ("Brush size", "bigger", "smaller"),
    ("Zoom", "zoom-in", "zoom-out"),
    ("Turn the view", "rotate-right", "rotate-left"),
    ("Undo and redo", "redo", "undo"),
    ("Frames", "next-frame", "prev-frame"),
];

/// The usual layout for the device `name`: a shortcut remote's own (Wacom's ExpressKey
/// Remote, XP-Pen's ACK05, Huion's Keydial: #1133), else its kind's ([`usual`]).
pub fn usual_for(name: &str, gamepad: bool) -> Vec<Mapping> {
    let n = name.to_lowercase();
    let m = |c: String, a: &str| Mapping {
        control: c,
        action: a.into(),
    };
    let keys = |list: &[&str], dial: &str| -> Vec<Mapping> {
        let mut v: Vec<Mapping> = list
            .iter()
            .enumerate()
            .map(|(i, a)| m(format!("button:{i}"), a))
            .collect();
        v.push(m(format!("{dial}:0+"), "bigger"));
        v.push(m(format!("{dial}:0-"), "smaller"));
        v
    };
    if n.contains("expresskey remote") || n.contains("express key remote") {
        // 17 keys and a ring (its middle button first: the ring's mode)
        return keys(
            &[
                DIAL_MODE,
                "undo",
                "redo",
                "brush",
                "eraser",
                "picker",
                "transform",
                "select-lasso",
                "deselect",
                "fit",
                "mirror",
                "zoom-in",
                "zoom-out",
                "prev-frame",
                "next-frame",
                "onion",
                SHOW_MAP,
            ],
            "ring",
        );
    }
    if n.contains("ack05") || n.contains("ack 05") {
        // 10 keys and a dial with a button in it
        return keys(
            &[
                "undo",
                "redo",
                "brush",
                "eraser",
                "picker",
                "transform",
                "select-lasso",
                "fit",
                SHOW_MAP,
                DIAL_MODE,
            ],
            "dial",
        );
    }
    if n.contains("keydial") {
        // 18 keys and a dial with a button in it
        return keys(
            &[
                "undo",
                "redo",
                "brush",
                "eraser",
                "picker",
                "transform",
                "select-lasso",
                "deselect",
                "fit",
                "mirror",
                "zoom-in",
                "zoom-out",
                "prev-frame",
                "next-frame",
                "onion",
                "play",
                SHOW_MAP,
                DIAL_MODE,
            ],
            "dial",
        );
    }
    usual(gamepad)
}
/// The most mappings a device keeps.
pub const MAX: usize = 64;

/// The usual layout: a game controller's, a tablet pad's.
pub fn usual(gamepad: bool) -> Vec<Mapping> {
    let m = |c: &str, a: &str| Mapping {
        control: c.into(),
        action: a.into(),
    };
    if gamepad {
        vec![
            m("button:0", "brush"),
            m("button:1", "eraser"),
            m("button:2", "undo"),
            m("button:3", "redo"),
            m("button:4", "prev-frame"),
            m("button:5", "next-frame"),
            m("button:7", "play"),
            m("button:6", SHOW_MAP),
            m("axis:7-", "bigger"),
            m("axis:7+", "smaller"),
            m("axis:6-", "rotate-left"),
            m("axis:6+", "rotate-right"),
            // the left stick scrubs the timeline, the right one zooms
            m("axis:0-", "prev-frame"),
            m("axis:0+", "next-frame"),
            m("axis:4-", "zoom-in"),
            m("axis:4+", "zoom-out"),
        ]
    } else {
        vec![
            m("button:0", "undo"),
            m("button:1", "redo"),
            m("button:2", "eraser"),
            m("button:3", "brush"),
            m("ring:0+", "bigger"),
            m("ring:0-", "smaller"),
            m("strip:0-", "zoom-in"),
            m("strip:0+", "zoom-out"),
            m("dial:0+", "bigger"),
            m("dial:0-", "smaller"),
        ]
    }
}

/// What an action is called (Keyboard shortcuts' words).
pub fn action_label(id: &str) -> String {
    if id == SHOW_MAP {
        return "Show what the buttons do".into();
    }
    if id == DIAL_MODE {
        return "The dial's next mode".into();
    }
    crate::shell::shortcuts::action(id).map_or_else(|| id.to_string(), |a| a.label.to_string())
}

/// What a control did, for the window to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// an action's key pressed (`true`) or let go
    Key { action: String, pressed: bool },
    /// pressed and let go at once
    Tap { action: String },
    /// the device's dial turned to another mode (#1133): its name
    Mode { device: String, mode: &'static str },
    /// a control used (Settings, waiting for one, takes it): the device, whether it's a
    /// game controller, the control
    Seen {
        device: String,
        gamepad: bool,
        control: Control,
    },
}

/// A stick held over: what it presses, when next, and how far it's pushed.
#[derive(Debug, Clone)]
struct Held {
    action: String,
    next: Instant,
    push: f32,
}

/// Turns device events into key presses (stateful: sticks held, steps adding up).
#[derive(Debug, Default)]
pub struct Mapper {
    /// (device, control) → the stick held over half way
    held: HashMap<(String, Control), Held>,
    /// (device, ring:0…) → steps not yet pressed
    steps: HashMap<(String, String), f32>,
    /// (device, axis n) → which way it's pushed now (for Settings: one Seen a push)
    axis_dir: HashMap<(String, u32), i8>,
    /// device → its dial's mode (of [`DIAL_MODES`]), for a device with a mode button
    modes: HashMap<String, usize>,
}

/// How far a stick goes before it presses, and back before it stops.
const ON: f32 = 0.5;
const OFF: f32 = 0.3;

/// The wait before a held stick presses again: 320 ms just over half way, 60 ms all the
/// way.
fn repeat(push: f32) -> Duration {
    let k = ((push - ON) / (1.0 - ON)).clamp(0.0, 1.0);
    Duration::from_millis((320.0 - 260.0 * k) as u64)
}

impl Mapper {
    /// One event, through `maps` (a device with none of its own: the usual layout).
    pub fn feed(&mut self, ev: &DeviceEvent, maps: &Maps, now: Instant) -> Vec<Out> {
        let usual_v;
        let list: &[Mapping] = match maps.get(&ev.device) {
            Some(v) => v,
            None => {
                usual_v = usual_for(&ev.device, ev.gamepad);
                &usual_v
            }
        };
        let action_of = |c: &str| {
            list.iter()
                .find(|m| m.control == c)
                .map(|m| m.action.clone())
        };
        let seen = |control: String| Out::Seen {
            device: ev.device.clone(),
            gamepad: ev.gamepad,
            control,
        };
        let mut out = Vec::new();
        match &ev.kind {
            Kind::Button { n, pressed } => {
                let c = format!("button:{n}");
                if *pressed {
                    out.push(seen(c.clone()));
                }
                match action_of(&c) {
                    // (the dial's mode button: the next mode, said on the card)
                    Some(a) if a == DIAL_MODE => {
                        if *pressed {
                            out.push(self.next_mode(&ev.device));
                        }
                    }
                    Some(a) => out.push(Out::Key {
                        action: a,
                        pressed: *pressed,
                    }),
                    None => {}
                }
            }
            Kind::Axis { n, value } => {
                let dir_key = (ev.device.clone(), *n);
                let was = self.axis_dir.get(&dir_key).copied().unwrap_or(0);
                let dir = if *value > ON {
                    1
                } else if *value < -ON {
                    -1
                } else if value.abs() < OFF {
                    0
                } else {
                    was
                };
                if dir != was {
                    self.axis_dir.insert(dir_key, dir);
                    // let go of the way it was pushed
                    if was != 0 {
                        let c = format!("axis:{n}{}", if was > 0 { '+' } else { '-' });
                        self.held.remove(&(ev.device.clone(), c));
                    }
                    if dir != 0 {
                        let c = format!("axis:{n}{}", if dir > 0 { '+' } else { '-' });
                        out.push(seen(c.clone()));
                        if action_of(&c).as_deref() == Some(DIAL_MODE) {
                            // (a stick pushed given the dial's mode: the next mode, once)
                            out.push(self.next_mode(&ev.device));
                        } else if let Some(a) = action_of(&c) {
                            out.push(Out::Tap { action: a.clone() });
                            self.held.insert(
                                (ev.device.clone(), c),
                                Held {
                                    action: a,
                                    next: now + repeat(value.abs()),
                                    push: value.abs(),
                                },
                            );
                        }
                    }
                } else if dir != 0 {
                    // pushed further or less: the repeat speeds up or slows
                    let c = format!("axis:{n}{}", if dir > 0 { '+' } else { '-' });
                    if let Some(h) = self.held.get_mut(&(ev.device.clone(), c)) {
                        h.push = value.abs();
                    }
                }
            }
            Kind::Step { name, delta } => {
                let key = (ev.device.clone(), name.clone());
                let mut bump = 0;
                let acc = self.steps.entry(key).or_insert(0.0);
                *acc += delta;
                while acc.abs() >= 1.0 {
                    let pos = *acc > 0.0;
                    *acc -= if pos { 1.0 } else { -1.0 };
                    let c = format!("{name}{}", if pos { '+' } else { '-' });
                    out.push(seen(c.clone()));
                    // (a dial or ring on a device with a mode button: its mode's step)
                    let own = action_of(&c);
                    // (a step given the dial's mode itself: the next mode)
                    if own.as_deref() == Some(DIAL_MODE) {
                        bump += 1;
                        continue;
                    }
                    let moded = (name.starts_with("dial") || name.starts_with("ring"))
                        && list.iter().any(|m| m.action == DIAL_MODE);
                    let a = if moded {
                        let k = self.modes.get(&ev.device).copied().unwrap_or(0);
                        let (_, up, down) = DIAL_MODES[k % DIAL_MODES.len()];
                        Some(if pos { up } else { down }.to_string())
                    } else {
                        own
                    };
                    if let Some(a) = a {
                        out.push(Out::Tap { action: a });
                    }
                }
                for _ in 0..bump {
                    out.push(self.next_mode(&ev.device));
                }
            }
        }
        out
    }

    /// Sticks held over: their presses due by `now`.
    pub fn tick(&mut self, now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        for h in self.held.values_mut() {
            while h.next <= now {
                out.push(Out::Tap {
                    action: h.action.clone(),
                });
                h.next += repeat(h.push);
            }
        }
        out
    }

    /// The device's dial to its next mode (#1133): what to say.
    fn next_mode(&mut self, device: &str) -> Out {
        let k = self.modes.entry(device.to_string()).or_insert(0);
        *k = (*k + 1) % DIAL_MODES.len();
        Out::Mode {
            device: device.to_string(),
            mode: DIAL_MODES[*k].0,
        }
    }

    /// The device's dial mode now (#1133), if it has a mode button.
    pub fn mode_of(&self, device: &str) -> &'static str {
        DIAL_MODES[self.modes.get(device).copied().unwrap_or(0) % DIAL_MODES.len()].0
    }

    /// When a held stick presses next.
    pub fn next_at(&self) -> Option<Instant> {
        self.held.values().map(|h| h.next).min()
    }

    /// Everything let go (the window lost the keyboard).
    pub fn release(&mut self) {
        self.held.clear();
        self.axis_dir.clear();
        self.steps.clear();
        // (the dial's mode stays: it's where the person left it)
    }
}

/// The keysym and modifiers of a key as Keyboard shortcuts writes it ("Ctrl+Shift+Z",
/// "]", "F11"): what the window would hand over for it. None if it isn't one.
pub fn keysym_of(combo: &str) -> Option<(String, bool, bool, bool)> {
    let (mut ctrl, mut shift, mut alt) = (false, false, false);
    let mut rest = combo;
    loop {
        if let Some(r) = rest.strip_prefix("Ctrl+") {
            ctrl = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Alt+") {
            alt = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Shift+") {
            shift = true;
            rest = r;
        } else {
            break;
        }
    }
    let name = match rest {
        "" => return None,
        "Space" => "space",
        "Backspace" => "BackSpace",
        "Delete" => "Delete",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "PageUp" => "Prior",
        "PageDown" => "Next",
        "Home" => "Home",
        "End" => "End",
        "Insert" => "Insert",
        "[" => "bracketleft",
        "]" => "bracketright",
        "," => "comma",
        "." => "period",
        "=" => "equal",
        "-" => "minus",
        "/" => "slash",
        ";" => "semicolon",
        "'" => "apostrophe",
        "`" => "grave",
        "\\" => "backslash",
        "*" => "asterisk",
        r if r.chars().count() == 1 => return Some((r.to_lowercase(), ctrl, shift, alt)),
        r if r.starts_with('F') && r[1..].parse::<u8>().is_ok() => r,
        _ => return None,
    };
    Some((name.to_string(), ctrl, shift, alt))
}

/// The key an action is on now (the keymap), as the window would hand it over.
pub fn key_for(
    keys: &crate::shell::shortcuts::Keymap,
    action: &str,
) -> Option<(String, bool, bool, bool)> {
    let combo = crate::shell::shortcuts::key_of(keys, action);
    keysym_of(combo).or_else(|| {
        // (a key the keymap can't be written back as: the one its handler listens for)
        let e = crate::shell::shortcuts::action(action)?.emit;
        Some((e.name.to_string(), e.ctrl, e.shift, e.alt))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: Kind) -> DeviceEvent {
        DeviceEvent {
            device: "Pad".into(),
            gamepad: true,
            kind,
        }
    }

    #[test]
    fn a_button_presses_and_lets_go_of_its_action() {
        let mut m = Mapper::default();
        let maps = Maps::new();
        let now = Instant::now();
        let out = m.feed(
            &ev(Kind::Button {
                n: 2,
                pressed: true,
            }),
            &maps,
            now,
        );
        assert!(out.contains(&Out::Key {
            action: "undo".into(),
            pressed: true
        }));
        assert!(
            out.iter()
                .any(|o| matches!(o, Out::Seen { control, .. } if control == "button:2"))
        );
        let out = m.feed(
            &ev(Kind::Button {
                n: 2,
                pressed: false,
            }),
            &maps,
            now,
        );
        assert_eq!(
            out,
            vec![Out::Key {
                action: "undo".into(),
                pressed: false
            }]
        );
    }

    #[test]
    fn a_stick_held_over_repeats_faster_the_further_it_goes() {
        let mut m = Mapper::default();
        let maps = Maps::new();
        let t0 = Instant::now();
        let out = m.feed(&ev(Kind::Axis { n: 0, value: 0.6 }), &maps, t0);
        assert!(out.contains(&Out::Tap {
            action: "next-frame".into()
        }));
        // a second later, just over half way: a few presses
        let slow = m.tick(t0 + Duration::from_secs(1)).len();
        m.feed(
            &ev(Kind::Axis { n: 0, value: 1.0 }),
            &maps,
            t0 + Duration::from_secs(1),
        );
        let fast = m.tick(t0 + Duration::from_secs(2)).len();
        assert!(fast > slow * 2, "{slow} then {fast}");
        // back to the middle: no more
        m.feed(
            &ev(Kind::Axis { n: 0, value: 0.1 }),
            &maps,
            t0 + Duration::from_secs(2),
        );
        assert!(m.tick(t0 + Duration::from_secs(5)).is_empty());
        assert!(m.next_at().is_none());
        // the other way
        let out = m.feed(&ev(Kind::Axis { n: 0, value: -0.9 }), &maps, t0);
        assert!(out.contains(&Out::Tap {
            action: "prev-frame".into()
        }));
    }

    #[test]
    fn a_ring_presses_a_step_at_a_time_and_own_maps_win() {
        let mut m = Mapper::default();
        let mut maps = Maps::new();
        let pad = |delta: f32| DeviceEvent {
            device: super::super::TABLET_PAD.into(),
            gamepad: false,
            kind: Kind::Step {
                name: "ring:0".into(),
                delta,
            },
        };
        let now = Instant::now();
        let taps = |o: &[Out]| o.iter().filter(|x| matches!(x, Out::Tap { .. })).count();
        assert_eq!(taps(&m.feed(&pad(0.6), &maps, now)), 0);
        assert_eq!(taps(&m.feed(&pad(0.6), &maps, now)), 1, "steps add up");
        assert_eq!(taps(&m.feed(&pad(-2.2), &maps, now)), 2);
        maps.insert(
            super::super::TABLET_PAD.into(),
            vec![Mapping {
                control: "ring:0+".into(),
                action: "zoom-in".into(),
            }],
        );
        let out = m.feed(&pad(1.0), &maps, now);
        assert!(out.contains(&Out::Tap {
            action: "zoom-in".into()
        }));
        // its own list: the usual one doesn't apply any more
        let out = m.feed(
            &DeviceEvent {
                device: super::super::TABLET_PAD.into(),
                gamepad: false,
                kind: Kind::Button {
                    n: 0,
                    pressed: true,
                },
            },
            &maps,
            now,
        );
        assert!(!out.iter().any(|o| matches!(o, Out::Key { .. })));
    }

    #[test]
    fn keys_written_as_the_keymap_writes_them_go_back_to_keysyms() {
        assert_eq!(
            keysym_of("Ctrl+Shift+Z"),
            Some(("z".into(), true, true, false))
        );
        assert_eq!(
            keysym_of("]"),
            Some(("bracketright".into(), false, false, false))
        );
        assert_eq!(
            keysym_of("Shift+Space"),
            Some(("space".into(), false, true, false))
        );
        assert_eq!(keysym_of("F11"), Some(("F11".into(), false, false, false)));
        assert_eq!(keysym_of("Alt+C"), Some(("c".into(), false, false, true)));
        // every shortcut's key, written back, is the key again
        use crate::shell::shortcuts::{ACTIONS, combo_of};
        for a in ACTIONS {
            let (n, c, s, al) = keysym_of(a.key).unwrap_or_else(|| panic!("{}", a.key));
            assert_eq!(combo_of(&n, c, s, al).as_deref(), Some(a.key), "{}", a.id);
        }
        // every action in the usual layouts is a shortcut
        for m in usual(true).iter().chain(&usual(false)) {
            assert!(
                m.action == SHOW_MAP || crate::shell::shortcuts::action(&m.action).is_some(),
                "{}",
                m.action
            );
        }
        // the remotes' too, and the dial modes' (#1133)
        for name in [
            "Wacom ExpressKey Remote Pad",
            "XP-Pen ACK05 Wireless Shortcut Remote",
            "Huion Keydial Mini",
        ] {
            let l = usual_for(name, false);
            assert!(l.len() > 10, "{name} has its own layout");
            assert!(
                l.iter().any(|m| m.action == DIAL_MODE),
                "{name}: a mode button"
            );
            for m in &l {
                assert!(
                    m.action == SHOW_MAP
                        || m.action == DIAL_MODE
                        || crate::shell::shortcuts::action(&m.action).is_some(),
                    "{name}: {}",
                    m.action
                );
            }
        }
        for (_, up, down) in DIAL_MODES {
            assert!(crate::shell::shortcuts::action(up).is_some(), "{up}");
            assert!(crate::shell::shortcuts::action(down).is_some(), "{down}");
        }
        assert_eq!(usual_for("Some pad", false), usual(false));
    }

    /// #1133: a remote's mode button turns its dial to the next mode, said on the card;
    /// the dial's steps are that mode's.
    #[test]
    fn a_remotes_mode_button_changes_what_its_dial_does() {
        let name = "XP-Pen ACK05 Wireless Shortcut Remote";
        let mut m = Mapper::default();
        let now = Instant::now();
        let ev = |kind: Kind| DeviceEvent {
            device: name.into(),
            gamepad: false,
            kind,
        };
        let taps = |out: &[Out]| -> Vec<String> {
            out.iter()
                .filter_map(|o| match o {
                    Out::Tap { action } => Some(action.clone()),
                    _ => None,
                })
                .collect()
        };
        let step = Kind::Step {
            name: "dial:0".into(),
            delta: 1.0,
        };
        let maps = Maps::new();
        assert_eq!(taps(&m.feed(&ev(step.clone()), &maps, now)), ["bigger"]);
        // the mode button (the ACK05's last key)
        let out = m.feed(
            &ev(Kind::Button {
                n: 9,
                pressed: true,
            }),
            &maps,
            now,
        );
        assert!(
            out.iter()
                .any(|o| matches!(o, Out::Mode { mode: "Zoom", .. })),
            "{out:?}"
        );
        assert!(
            !out.iter().any(|o| matches!(o, Out::Key { .. })),
            "no key for it"
        );
        m.feed(
            &ev(Kind::Button {
                n: 9,
                pressed: false,
            }),
            &maps,
            now,
        );
        assert_eq!(m.mode_of(name), "Zoom");
        assert_eq!(taps(&m.feed(&ev(step), &maps, now)), ["zoom-in"]);
    }
}
