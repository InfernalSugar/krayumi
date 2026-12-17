//! The Phone helper window (S15-T16): turn the helper on, scan its QR code with a phone on
//! the same network, and the phone becomes a shortcut pad, a colour picker from its camera,
//! a reference screen and a player for the cut ([`crate::phone`]). The helper keeps running
//! with the window closed, until it's turned off.
//!
//! Actions: `Phone helper…`, `Phone: close`, `Phone: stop`, `Phone: colour <rrggbb>` (what
//! a colour from the phone does), `Phone: tap <shortcut>` (a pad button).

use std::cell::RefCell;
use std::sync::Arc;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::phone::{self, Event, Server};
use crate::shell::engine::Engine;
use crate::shell::engine::frames::cuts;
use crate::shell::kit;
use crate::state::{Action, State};

pub const OPEN: &str = "Phone helper…";
pub const CLOSE: &str = "Phone: close";
pub const STOP: &str = "Phone: stop";
pub const PREFIX: &str = "Phone: ";
/// (spelt out: practice checks look for it)
pub const COLOUR: &str = "Phone: colour ";

/// The frames sent to the phone are this size at most (px).
const FRAME_SIZE: (u32, u32) = (480, 270);

/// The window ([`State::phone`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhoneUi {
    pub open: bool,
    /// the address the QR code holds (empty: the helper's off)
    pub url: String,
    /// the short address and 6-digit code, typed on a phone that can't scan the code
    pub address: String,
    pub pin: String,
    /// why it couldn't start
    pub error: String,
    /// a phone opened the page
    pub paired: bool,
    /// the last thing the phone did, as words
    pub last: String,
}

thread_local! {
    static SERVER: RefCell<Option<Server>> = const { RefCell::new(None) };
    static WAKE: RefCell<Option<Arc<dyn Fn() + Send + Sync>>> = const { RefCell::new(None) };
    /// what the phone was last sent of the references (their count and names)
    static SENT_REFS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The window's wake-up, so the phone's taps arrive straight away (set once at start).
pub fn set_waker(wake: Arc<dyn Fn() + Send + Sync>) {
    WAKE.with(|w| *w.borrow_mut() = Some(wake));
}

/// Whether the helper is on.
pub fn running() -> bool {
    SERVER.with(|s| s.borrow().is_some())
}

fn start(s: &mut State) {
    if running() {
        return;
    }
    let wake = WAKE
        .with(|w| w.borrow().clone())
        .unwrap_or_else(|| Arc::new(|| {}));
    match Server::start(false, wake) {
        Ok(server) => {
            s.phone.url = server.url();
            s.phone.address = server.address();
            s.phone.pin = server.pin();
            s.phone.error.clear();
            s.phone.paired = false;
            SENT_REFS.with(|r| r.borrow_mut().clear());
            SERVER.with(|x| *x.borrow_mut() = Some(server));
        }
        Err(e) => {
            s.phone.url.clear();
            s.phone.error = e;
        }
    }
}

fn stop(s: &mut State) {
    SERVER.with(|x| *x.borrow_mut() = None);
    s.phone.url.clear();
    s.phone.address.clear();
    s.phone.pin.clear();
    s.phone.paired = false;
    s.phone.last.clear();
}

/// What the phone did since the last pass, done: pad buttons pressed as their keys, a
/// colour made the current one. Whether anything came.
pub fn drain(s: &mut State) -> bool {
    let got: Vec<Event> = SERVER.with(|x| {
        x.borrow()
            .as_ref()
            .map(|sv| sv.rx.try_iter().collect())
            .unwrap_or_default()
    });
    for ev in &got {
        match ev {
            Event::Seen => {
                s.phone.paired = true;
                s.phone.last = "A phone is paired.".into();
            }
            Event::Tap(id) => {
                s.key_taps.push(*id);
                s.phone.last = format!(
                    "The phone pressed {}.",
                    phone::PAD.iter().find(|p| p.0 == *id).map_or(*id, |p| p.1)
                );
            }
            Event::Colour(c) => s.actions.push(Action::Other(format!(
                "{COLOUR}{:02x}{:02x}{:02x}",
                c[0], c[1], c[2]
            ))),
        }
    }
    !got.is_empty()
}

/// The phone's colour (or a pad button by name) done; whether it was the helper's action.
pub fn apply(_e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.phone.open = true;
        start(s);
        return true;
    }
    if name == CLOSE {
        s.phone.open = false;
        return true;
    }
    if name == STOP {
        stop(s);
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    match word {
        "colour" => {
            if let Ok(v) = u32::from_str_radix(arg.trim().trim_start_matches('#'), 16)
                && arg.trim().trim_start_matches('#').len() == 6
            {
                let c = [
                    ((v >> 16) & 255) as f32 / 255.0,
                    ((v >> 8) & 255) as f32 / 255.0,
                    (v & 255) as f32 / 255.0,
                    1.0,
                ];
                s.colour = c;
                s.colour_name = crate::shell::panel::hex_name(c);
                s.panel.hue = crate::shell::panel::rgb_to_hsv(c)[0];
                s.phone.last = format!("The phone sent {}.", s.colour_name);
            }
        }
        "tap" => {
            if let Some((id, _)) = phone::PAD.iter().find(|p| p.0 == arg.trim()) {
                s.key_taps.push(*id);
            }
        }
        _ => {}
    }
    true
}

/// While the helper's on: the references and the project's name kept up to date for the
/// phone, and the cut's frames made when it asks for them. Whether more is to come.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(shared) = SERVER.with(|x| x.borrow().as_ref().map(|sv| sv.shared.clone())) else {
        return false;
    };
    let names: Vec<String> = s.tooling.refs.pics.iter().map(|p| p.name.clone()).collect();
    if SENT_REFS.with(|r| *r.borrow() != names) {
        let refs = s
            .tooling
            .refs
            .pics
            .iter()
            .map(|p| (p.name.clone(), p.bytes.clone()))
            .collect();
        let mut sh = shared.lock().unwrap_or_else(|e| e.into_inner());
        sh.refs = refs;
        sh.title = s.project.name.clone();
        SENT_REFS.with(|r| *r.borrow_mut() = names);
    }
    let want = shared.lock().map(|sh| sh.want_frames).unwrap_or(false);
    if want {
        let frames = cut_frames(e, s);
        let mut sh = shared.lock().unwrap_or_else(|e| e.into_inner());
        sh.frames = frames;
        sh.fps = s.fps.max(1);
        sh.want_frames = false;
    }
    false
}

/// The open cut's frames as the camera shows them (PNG, at most [`phone::MOST_FRAMES`]).
pub fn cut_frames(e: &mut Engine, s: &State) -> Vec<Arc<Vec<u8>>> {
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    let n = (cuts::len_of(s, si, ci).max(1) as usize).min(phone::MOST_FRAMES);
    (0..n as u32)
        .filter_map(|f| {
            let px = crate::shell::engine::board::picture_frame(
                e,
                s,
                (si, ci, f),
                FRAME_SIZE,
                false,
                true,
            );
            let img = image::RgbaImage::from_raw(FRAME_SIZE.0, FRAME_SIZE.1, px)?;
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).ok()?;
            Some(Arc::new(out.into_inner()))
        })
        .collect()
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    if !s.phone.open {
        return;
    }
    let ui = s.phone.clone();
    let (w, h) = (460.0f32.min(area.w - 32.0), 660.0f32.min(area.h - 32.0));
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        area.y + (area.h - h) / 2.0,
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Phone helper", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let x = r.x + 20.0;
        let iw = r.w - 40.0;
        let mut y = r.y + 18.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, y: &mut f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, *y);
            *y += l.height + 8.0;
        };
        put(f, "Phone helper", 18.0, t.ink, 800, &mut y);
        put(
            f,
            "Scan the code with your phone's camera (on the same Wi-Fi): it becomes a shortcut pad, a colour picker, a reference screen and a player for the cut. Nothing to install.",
            12.0,
            kit::subtle(),
            600,
            &mut y,
        );
        if !ui.url.is_empty() {
            // the code, on white
            let side = (iw * 0.5).min(r.bottom() - y - 290.0).max(120.0);
            let q = Rect::new(x + (iw - side) / 2.0, y, side, side);
            f.put(Quad::rect(q.x, q.y, q.w, q.h, [1.0; 4]).radius(10.0));
            for c in crate::shell::together_ui::qr_cells(&ui.url, q) {
                f.put(Quad::rect(c.x, c.y, c.w, c.h, [0.0, 0.0, 0.0, 1.0]));
            }
            f.name_rect("phone/code", q);
            y += side + 10.0;
            // no camera that reads codes: the short address, then the code to type
            put(
                f,
                &format!("Can't scan it? Open {} on the phone and type:", ui.address),
                12.0,
                t.ink,
                600,
                &mut y,
            );
            let spaced = if ui.pin.len() == 6 {
                format!("{} {}", &ui.pin[..3], &ui.pin[3..])
            } else {
                ui.pin.clone()
            };
            put(f, &spaced, 28.0, t.ink, 800, &mut y);
            f.name_rect("phone/pin", Rect::new(x, y - 44.0, iw, 40.0));
            if ui.paired {
                put(
                    f,
                    if ui.last.is_empty() {
                        "A phone is paired."
                    } else {
                        ui.last.as_str()
                    },
                    12.0,
                    t.ink,
                    700,
                    &mut y,
                );
            } else {
                put(
                    f,
                    "Waiting for a phone… Not connecting? Put the phone on the same Wi-Fi as this computer: not mobile data, and not a guest network (those keep devices apart). On Windows, press Allow when it asks about the firewall.",
                    12.0,
                    kit::subtle(),
                    600,
                    &mut y,
                );
            }
        } else {
            put(
                f,
                if ui.error.is_empty() {
                    "The helper is off."
                } else {
                    ui.error.as_str()
                },
                13.0,
                t.ink,
                700,
                &mut y,
            );
        }
        let fy = r.bottom() - 18.0 - 34.0;
        if ui.url.is_empty() {
            if kit::pill(
                f,
                "phone/start",
                Rect::new(x, fy, 150.0, 34.0),
                "Turn on",
                Kind::Primary,
                true,
            ) {
                acts.push(OPEN.into());
            }
        } else if kit::pill(
            f,
            "phone/stop",
            Rect::new(x, fy, 150.0, 34.0),
            "Turn off",
            Kind::Secondary,
            true,
        ) {
            acts.push(STOP.into());
        }
        if kit::pill(
            f,
            "phone/close",
            Rect::new(r.right() - 20.0 - 100.0, fy, 100.0, 34.0),
            "Close",
            Kind::Secondary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
    });
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_from_the_phone_is_the_colour_and_a_tap_is_pressed() {
        let mut e = Engine::new(64, 36);
        let mut s = State::demo();
        assert!(apply(&mut e, &mut s, &format!("{COLOUR}e8492f")));
        assert!((s.colour[0] - 0xe8 as f32 / 255.0).abs() < 1e-6);
        assert!((s.colour[2] - 0x2f as f32 / 255.0).abs() < 1e-6);
        assert!(s.phone.last.contains("sent"));
        let before = s.colour;
        assert!(apply(&mut e, &mut s, &format!("{COLOUR}nope!!")));
        assert_eq!(s.colour, before);
        assert!(apply(&mut e, &mut s, "Phone: tap undo"));
        assert!(apply(&mut e, &mut s, "Phone: tap quit"));
        assert_eq!(s.key_taps, ["undo"], "only the pad's buttons");
    }

    #[test]
    fn the_cuts_frames_are_made_for_the_phone() {
        let mut e = Engine::new(64, 36);
        let mut s = State::demo();
        e.tick(&mut s, std::time::Instant::now());
        let frames = cut_frames(&mut e, &s);
        assert!(!frames.is_empty() && frames.len() <= phone::MOST_FRAMES);
        assert!(frames[0].starts_with(b"\x89PNG"));
    }
}
