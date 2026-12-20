//! Buttons on tablets, keypads and game controllers (S14-T09): what they are, what each
//! control is called, and the reader that watches controllers.
//!
//! - **Game controllers.** Linux: the joystick devices (`/dev/input/js*`, which the
//!   logged-in user may read), looked for again every few seconds. Windows: XInput (Xbox
//!   controllers and the many that act as one). Read on a thread of their own, which wakes
//!   the window.
//! - **Tablet pads** (express keys, rings, strips, dials) come from the window itself
//!   ([`krayumi_window::PadEvent`], Wayland's tablet protocol).
//! - **Keypads and vendor drivers** that send keys (TourBox Console, Xencelabs, Wacom's
//!   driver set to keystrokes) need nothing here: their keys are keys, and Keyboard
//!   shortcuts takes them.
//!
//! What each control does is [`map`]: a control becomes the key of the shortcut it's given
//! to, so it does exactly what that key does.

pub mod drivers;
pub mod map;

use std::sync::mpsc::{Receiver, Sender, channel};

/// A device's control, as mappings name it: `button:3`, `axis:1+` / `axis:1-` (a stick or
/// trigger pushed one way), `ring:0+` / `ring:0-` (clockwise / back), `strip:0+`,
/// `dial:0+`.
pub type Control = String;

/// What a device did.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Button {
        n: u32,
        pressed: bool,
    },
    /// a stick or trigger, −1 to 1
    Axis {
        n: u32,
        value: f32,
    },
    /// a ring, strip or dial moved: its name (`ring:0`) and how far, in steps
    Step {
        name: String,
        delta: f32,
    },
}

/// One thing a device did, and which device (its name).
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceEvent {
    pub device: String,
    /// a game controller (its controls have the usual names: A, B, sticks)
    pub gamepad: bool,
    pub kind: Kind,
}

/// The name a tablet pad goes by (Wayland doesn't say which tablet).
pub const TABLET_PAD: &str = "Tablet pad";

/// A pad event from the window, as a device event (rings in steps of 15°, strips of a
/// tenth of their length, dials in detents).
pub fn from_pad(p: krayumi_window::PadEvent) -> DeviceEvent {
    use krayumi_window::PadEvent as P;
    let kind = match p {
        P::Button { button, pressed } => Kind::Button { n: button, pressed },
        P::Ring { ring, delta } => Kind::Step {
            name: format!("ring:{ring}"),
            delta: (delta / 15.0) as f32,
        },
        P::Strip { strip, delta } => Kind::Step {
            name: format!("strip:{strip}"),
            delta: (delta * 10.0) as f32,
        },
        P::Dial { dial, delta } => Kind::Step {
            name: format!("dial:{dial}"),
            delta: delta as f32,
        },
    };
    DeviceEvent {
        device: TABLET_PAD.into(),
        gamepad: false,
        kind,
    }
}

/// A control's name as people say it. Game controllers (the Linux joystick driver's and
/// XInput's numbering, which this module keeps the same) get their buttons' names.
pub fn label(control: &str, gamepad: bool) -> String {
    let (kind, rest) = control.split_once(':').unwrap_or((control, ""));
    let (n, dir) = match rest.strip_suffix('+') {
        Some(n) => (n, Some(true)),
        None => match rest.strip_suffix('-') {
            Some(n) => (n, Some(false)),
            None => (rest, None),
        },
    };
    let n: u32 = n.parse().unwrap_or(0);
    let pos = dir.unwrap_or(true);
    match (kind, gamepad) {
        ("button", true) => match n {
            0 => "A".into(),
            1 => "B".into(),
            2 => "X".into(),
            3 => "Y".into(),
            4 => "Left bumper".into(),
            5 => "Right bumper".into(),
            6 => "Back / View".into(),
            7 => "Start / Menu".into(),
            8 => "Guide".into(),
            9 => "Left stick press".into(),
            10 => "Right stick press".into(),
            n => format!("Button {}", n + 1),
        },
        ("button", false) => format!("Button {}", n + 1),
        ("axis", true) => match n {
            0 => format!("Left stick {}", if pos { "right" } else { "left" }),
            1 => format!("Left stick {}", if pos { "down" } else { "up" }),
            2 => "Left trigger".into(),
            3 => format!("Right stick {}", if pos { "right" } else { "left" }),
            4 => format!("Right stick {}", if pos { "down" } else { "up" }),
            5 => "Right trigger".into(),
            6 => format!("D-pad {}", if pos { "right" } else { "left" }),
            7 => format!("D-pad {}", if pos { "down" } else { "up" }),
            n => format!("Axis {} {}", n + 1, if pos { "+" } else { "−" }),
        },
        ("axis", false) => format!("Axis {} {}", n + 1, if pos { "+" } else { "−" }),
        ("ring", _) => format!(
            "Ring {}{}",
            if n > 0 {
                format!("{} ", n + 1)
            } else {
                String::new()
            },
            if pos { "clockwise" } else { "anticlockwise" }
        ),
        ("strip", _) => format!(
            "Strip {}{}",
            if n > 0 {
                format!("{} ", n + 1)
            } else {
                String::new()
            },
            if pos { "down" } else { "up" }
        ),
        ("dial", _) => format!(
            "Dial {}{}",
            if n > 0 {
                format!("{} ", n + 1)
            } else {
                String::new()
            },
            if pos { "clockwise" } else { "anticlockwise" }
        ),
        _ => control.to_string(),
    }
}

/// The controllers' reader: its events come through `rx`; it wakes the window when it
/// sends.
pub struct Reader {
    pub rx: Receiver<DeviceEvent>,
}

/// Starts the reader (nothing on systems it doesn't know). `wake` is called after events.
pub fn start(wake: impl Fn() + Send + 'static) -> Reader {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("krayumi-devices".into())
        .spawn(move || platform::run(tx, wake))
        .ok();
    Reader { rx }
}

#[cfg(target_os = "linux")]
mod platform {
    //! The joystick driver's devices: 8-byte events (time, value, type, number).
    use super::{DeviceEvent, Kind, Sender};
    use std::collections::HashMap;
    use std::os::fd::AsRawFd;
    use std::time::{Duration, Instant};

    const JS_EVENT_BUTTON: u8 = 1;
    const JS_EVENT_AXIS: u8 = 2;
    const JS_EVENT_INIT: u8 = 0x80;

    fn name_of(f: &std::fs::File) -> Option<String> {
        let mut buf = [0u8; 128];
        // JSIOCGNAME(len) = _IOC(_IOC_READ, 'j', 0x13, len)
        let req = (2u64 << 30) | ((buf.len() as u64) << 16) | ((b'j' as u64) << 8) | 0x13;
        // SAFETY: the buffer is as long as the request says
        let n = unsafe { libc::ioctl(f.as_raw_fd(), req as _, buf.as_mut_ptr()) };
        if n <= 0 {
            return None;
        }
        let s = String::from_utf8_lossy(&buf[..n as usize]);
        Some(s.trim_end_matches('\0').trim().to_string())
    }

    pub fn run(tx: Sender<DeviceEvent>, wake: impl Fn()) {
        // path → (file, name)
        let mut open: HashMap<String, (std::fs::File, String)> = HashMap::new();
        let mut scanned = Instant::now() - Duration::from_secs(60);
        loop {
            if scanned.elapsed() > Duration::from_secs(3) {
                scanned = Instant::now();
                if let Ok(dir) = std::fs::read_dir("/dev/input") {
                    for e in dir.flatten() {
                        let p = e.path();
                        let path = p.to_string_lossy().to_string();
                        let is_js = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("js"));
                        if !is_js || open.contains_key(&path) {
                            continue;
                        }
                        use std::os::unix::fs::OpenOptionsExt;
                        if let Ok(f) = std::fs::OpenOptions::new()
                            .read(true)
                            .custom_flags(libc::O_NONBLOCK)
                            .open(&p)
                        {
                            let mut name = name_of(&f).unwrap_or_else(|| "Game controller".into());
                            // (two alike: told apart by a number)
                            let same = open.values().filter(|(_, n)| n.starts_with(&name)).count();
                            if same > 0 {
                                name = format!("{name} {}", same + 1);
                            }
                            open.insert(path, (f, name));
                        }
                    }
                }
            }
            if open.is_empty() {
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            let mut fds: Vec<libc::pollfd> = open
                .values()
                .map(|(f, _)| libc::pollfd {
                    fd: f.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                })
                .collect();
            // SAFETY: fds is a live array of pollfd
            let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, 500) };
            if n <= 0 {
                continue;
            }
            let mut sent = false;
            let mut gone = Vec::new();
            for (path, (f, name)) in open.iter_mut() {
                let mut buf = [0u8; 8 * 64];
                use std::io::Read;
                match f.read(&mut buf) {
                    Ok(0) => gone.push(path.clone()),
                    Ok(k) => {
                        for e in buf[..k].as_chunks::<8>().0 {
                            let value = i16::from_ne_bytes([e[4], e[5]]);
                            let ty = e[6];
                            let num = e[7] as u32;
                            // (the state it starts in isn't a press)
                            if ty & JS_EVENT_INIT != 0 {
                                continue;
                            }
                            let kind = match ty {
                                JS_EVENT_BUTTON => Kind::Button {
                                    n: num,
                                    pressed: value != 0,
                                },
                                JS_EVENT_AXIS => Kind::Axis {
                                    n: num,
                                    value: (value as f32 / 32767.0).clamp(-1.0, 1.0),
                                },
                                _ => continue,
                            };
                            sent |= tx
                                .send(DeviceEvent {
                                    device: name.clone(),
                                    gamepad: true,
                                    kind,
                                })
                                .is_ok();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => gone.push(path.clone()),
                }
            }
            for p in gone {
                open.remove(&p);
            }
            if sent {
                wake();
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    //! XInput: up to four controllers, polled; their buttons and axes numbered as the Linux
    //! joystick driver numbers an Xbox controller's.
    use super::{DeviceEvent, Kind, Sender};
    use std::time::Duration;
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};

    const BUTTONS: [(u16, u32); 10] = [
        (0x1000, 0),  // A
        (0x2000, 1),  // B
        (0x4000, 2),  // X
        (0x8000, 3),  // Y
        (0x0100, 4),  // left shoulder
        (0x0200, 5),  // right shoulder
        (0x0020, 6),  // back
        (0x0010, 7),  // start
        (0x0040, 9),  // left thumb
        (0x0080, 10), // right thumb
    ];

    fn axes(s: &XINPUT_STATE) -> [f32; 8] {
        let g = &s.Gamepad;
        let stick = |v: i16| (v as f32 / 32767.0).clamp(-1.0, 1.0);
        let b = g.wButtons;
        let pad = |neg: u16, pos: u16| {
            if b & pos != 0 {
                1.0
            } else if b & neg != 0 {
                -1.0
            } else {
                0.0
            }
        };
        [
            stick(g.sThumbLX),
            // (XInput's up is positive: the joystick driver's is negative)
            -stick(g.sThumbLY),
            g.bLeftTrigger as f32 / 255.0,
            stick(g.sThumbRX),
            -stick(g.sThumbRY),
            g.bRightTrigger as f32 / 255.0,
            pad(0x0004, 0x0008),
            pad(0x0001, 0x0002),
        ]
    }

    pub fn run(tx: Sender<DeviceEvent>, wake: impl Fn()) {
        let mut last: [Option<(u16, [f32; 8])>; 4] = [None; 4];
        loop {
            let mut any = false;
            let mut sent = false;
            for (i, slot) in last.iter_mut().enumerate() {
                // SAFETY: a zeroed XINPUT_STATE for the call to fill
                let mut st: XINPUT_STATE = unsafe { std::mem::zeroed() };
                // SAFETY: a valid pointer to it
                if unsafe { XInputGetState(i as u32, &mut st) } != 0 {
                    *slot = None;
                    continue;
                }
                any = true;
                let name = format!("Xbox controller {}", i + 1);
                let b = st.Gamepad.wButtons;
                let ax = axes(&st);
                let (pb, pa) = slot.unwrap_or((b, ax));
                for (mask, n) in BUTTONS {
                    if (b & mask != 0) != (pb & mask != 0) {
                        sent |= tx
                            .send(DeviceEvent {
                                device: name.clone(),
                                gamepad: true,
                                kind: Kind::Button {
                                    n,
                                    pressed: b & mask != 0,
                                },
                            })
                            .is_ok();
                    }
                }
                for (n, (v, w)) in ax.iter().zip(pa).enumerate() {
                    if (v - w).abs() > 0.02 {
                        sent |= tx
                            .send(DeviceEvent {
                                device: name.clone(),
                                gamepad: true,
                                kind: Kind::Axis {
                                    n: n as u32,
                                    value: *v,
                                },
                            })
                            .is_ok();
                    }
                }
                *slot = Some((b, ax));
            }
            if sent {
                wake();
            }
            std::thread::sleep(Duration::from_millis(if any { 8 } else { 1000 }));
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    use super::{DeviceEvent, Sender};
    pub fn run(_: Sender<DeviceEvent>, _: impl Fn()) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_have_names_people_use() {
        assert_eq!(label("button:0", true), "A");
        assert_eq!(label("button:0", false), "Button 1");
        assert_eq!(label("axis:1-", true), "Left stick up");
        assert_eq!(label("axis:7+", true), "D-pad down");
        assert_eq!(label("ring:0+", false), "Ring clockwise");
        assert_eq!(label("dial:1-", false), "Dial 2 anticlockwise");
    }

    #[test]
    fn pad_events_become_steps() {
        let e = from_pad(krayumi_window::PadEvent::Ring {
            ring: 0,
            delta: 30.0,
        });
        assert_eq!(
            e.kind,
            Kind::Step {
                name: "ring:0".into(),
                delta: 2.0
            }
        );
        assert_eq!(e.device, TABLET_PAD);
    }
}
