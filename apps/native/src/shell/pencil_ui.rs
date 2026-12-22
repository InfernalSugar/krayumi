//! The Pencil test window (S23-T22): the camera (a webcam found on this computer, or a
//! phone's camera address), the live picture with the last shot faded over it, onion skin
//! and clean paper switches, on ones or twos, Capture (Enter), Play and Close.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::pencil_test::{CAPTURE, CLOSE, PREFIX, SOURCE};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 560.0;
const H: f32 = 600.0;

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    let Some(mut ui) = s.pencil.clone() else {
        return;
    };
    let w = W.min(area.w - 32.0);
    let h = kit::card_h(f, "window/Pencil test", H);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        kit::card_centre_y(f, area, h),
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let typing = f.has_focus("pencil/address");
    let title = format!(
        "Pencil test · {} shot{}",
        ui.shots,
        if ui.shots == 1 { "" } else { "s" }
    );
    let closed = kit::card(f, "window/Pencil test", r, &title, |f| {
        let iw = f.remaining().w;
        // the camera: those found, or a phone's address
        let names: Vec<String> = ui
            .devices
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, d)| {
                if d.starts_with("/dev/video") {
                    format!("Camera {}", i + 1)
                } else {
                    crate::shell::strips::ellipsize(d, 14)
                }
            })
            .collect();
        if !names.is_empty() {
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let now = ui.devices.iter().take(3).position(|d| *d == ui.source);
            let mut k = now.unwrap_or(usize::MAX);
            if kit::labelled_choices(f, "pencil/camera", "Camera", &refs, &mut k)
                && Some(k) != now
                && let Some(d) = ui.devices.get(k)
            {
                acts.push(format!("{SOURCE}{d}"));
            }
        }
        f.row(44.0, |f| {
            f.text_field(
                "pencil/address",
                &mut ui.address,
                "A phone's camera address (http://…)",
                iw - 140.0,
            );
            if f.button("pencil/connect", "Use phone", Kind::Secondary)
                .clicked
                && !ui.address.trim().is_empty()
            {
                acts.push(format!("{SOURCE}{}", ui.address.trim()));
            }
        });
        // the live picture, the last shot faded over it
        let wr = f.alloc(iw, 260.0);
        let well = Rect::new(wr.x, wr.y, iw, 260.0);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, [0.08, 0.08, 0.09, 1.0]).radius(16.0));
        match &ui.live {
            Some((lw, lh, px)) => {
                let k = (well.w / *lw as f32).min(well.h / *lh as f32);
                let (pw, pph) = (*lw as f32 * k, *lh as f32 * k);
                let pic = Rect::new(
                    well.x + (well.w - pw) / 2.0,
                    well.y + (well.h - pph) / 2.0,
                    pw,
                    pph,
                );
                f.picture("pencil/live", *lw, *lh, px, pic);
                f.name_rect("pencil/live", pic);
            }
            None => {
                let l = f.lay_out(
                    if ui.source.is_empty() {
                        "No camera yet."
                    } else {
                        "Waiting for the camera…"
                    },
                    &Style::body(14.0, [0.8, 0.8, 0.8, 1.0]).weight(600),
                    None,
                );
                f.put_text(&l, well.x + 16.0, well.y + 16.0);
            }
        }
        // how it's shot
        let mut on = ui.onion;
        if f.toggle_hint(
            "pencil/onion",
            "Onion skin",
            "The last shot faded over the camera.",
            &mut on,
        )
        .changed
        {
            acts.push(format!("{PREFIX}onion {}", if on { "on" } else { "off" }));
        }
        let mut cl = ui.clean;
        if f.toggle_hint("pencil/clean", "Clean paper", "", &mut cl)
            .changed
        {
            acts.push(format!("{PREFIX}clean {}", if cl { "on" } else { "off" }));
        }
        let mut hold = if ui.hold == 1 { 0 } else { 1 };
        if kit::labelled_choices(
            f,
            "pencil/hold",
            "Each shot held",
            &["On ones", "On twos"],
            &mut hold,
        ) {
            acts.push(format!("{PREFIX}hold {}", hold + 1));
        }
        if !ui.note.is_empty() {
            kit::text(f, &ui.note, 13.0, kit::subtle(), 600);
        }
        match kit::footer(
            f,
            &[
                ("pencil/close", "Close", Kind::Secondary),
                ("pencil/play", "Play", Kind::Secondary),
                (
                    "pencil/capture",
                    "Capture  (Enter)",
                    if ui.live.is_some() {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(1) if ui.shots > 0 => acts.push(format!("{PREFIX}play")),
            Some(2) if ui.live.is_some() => acts.push(CAPTURE.into()),
            _ => {}
        }
    });
    if closed {
        acts.push(CLOSE.into());
    }
    // Enter shoots (not while typing an address)
    if !typing
        && ui.live.is_some()
        && f.keys()
            .iter()
            .any(|k| k.name == "Return" || k.name == "KP_Enter")
    {
        acts.push(CAPTURE.into());
    }
    if f.escape_pressed() && !typing {
        acts.push(CLOSE.into());
    }
    if let Some(p) = s.pencil.as_mut() {
        p.address = ui.address;
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
