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
    let h = H.min(area.h - 32.0);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        area.y + (area.h - h) / 2.0,
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let typing = f.has_focus("pencil/address");
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Pencil test", r);
        crate::shell::kit::card_seen(r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(28.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(28.0)
                .border(1.0, t.line),
        );
        let x = r.x + 18.0;
        let iw = r.w - 36.0;
        let mut y = r.y + 16.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
        };
        kit::card_title(f, "Pencil test", x, y);
        put(
            f,
            &format!(
                "{} shot · on {}",
                ui.shots,
                if ui.hold == 1 { "ones" } else { "twos" }
            ),
            12.0,
            kit::subtle(),
            600,
            x + 140.0,
            y + 6.0,
        );
        y += 32.0;
        // the camera: those found, or a phone's address
        put(f, "Camera", 13.0, t.ink, 700, x, y + 7.0);
        let mut bx = x + 70.0;
        for (i, d) in ui.devices.iter().take(3).enumerate() {
            let label = if d.starts_with("/dev/video") {
                format!("Camera {}", i + 1)
            } else {
                crate::shell::strips::ellipsize(d, 14)
            };
            let bw = kit::pill_width(f, &label).max(90.0);
            if kit::pill(
                f,
                &format!("pencil/camera/{i}"),
                Rect::new(bx, y, bw, 30.0),
                &label,
                if ui.source == *d {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) && ui.source != *d
            {
                acts.push(format!("{SOURCE}{d}"));
            }
            bx += bw + 4.0;
        }
        y += 38.0;
        f.row_in(Rect::new(x, y, iw, 34.0), 8.0, |f| {
            f.text_field(
                "pencil/address",
                &mut ui.address,
                "A phone's camera address (http://…)",
                iw - 130.0,
            );
            if f.button("pencil/connect", "Use phone", Kind::Secondary)
                .clicked
                && !ui.address.trim().is_empty()
            {
                acts.push(format!("{SOURCE}{}", ui.address.trim()));
            }
        });
        y += 44.0;
        // the live picture, the last shot faded over it
        let ph = h - (y - r.y) - 150.0;
        let well = Rect::new(x, y, iw, ph.max(120.0));
        f.put(Quad::rect(well.x, well.y, well.w, well.h, [0.08, 0.08, 0.09, 1.0]).radius(12.0));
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
                    &Style::body(13.0, [0.8, 0.8, 0.8, 1.0]).weight(600),
                    None,
                );
                f.put_text(&l, well.x + 16.0, well.y + 16.0);
            }
        }
        y += well.h + 12.0;
        // how it's shot
        put(f, "Onion skin", 13.0, t.ink, 700, x, y + 7.0);
        let mut on = ui.onion;
        if kit::switch(
            f,
            "pencil/onion",
            Rect::new(x + 92.0, y, 52.0, 28.0),
            &mut on,
        ) {
            acts.push(format!("{PREFIX}onion {}", if on { "on" } else { "off" }));
        }
        put(f, "Clean paper", 13.0, t.ink, 700, x + 168.0, y + 7.0);
        let mut cl = ui.clean;
        if kit::switch(
            f,
            "pencil/clean",
            Rect::new(x + 268.0, y, 52.0, 28.0),
            &mut cl,
        ) {
            acts.push(format!("{PREFIX}clean {}", if cl { "on" } else { "off" }));
        }
        let mut hold = if ui.hold == 1 { 0 } else { 1 };
        if kit::choices(
            f,
            "pencil/hold",
            Rect::new(x + iw - 160.0, y - 2.0, 160.0, 32.0),
            &["On ones", "On twos"],
            &mut hold,
        ) {
            acts.push(format!("{PREFIX}hold {}", hold + 1));
        }
        y += 40.0;
        if !ui.note.is_empty() {
            put(f, &ui.note, 12.0, kit::subtle(), 600, x, y);
        }
        let by = r.bottom() - 16.0 - 40.0;
        if kit::pill(
            f,
            "pencil/capture",
            Rect::new(x, by, 200.0, 40.0),
            "Capture  (Enter)",
            Kind::Primary,
            ui.live.is_some(),
        ) {
            acts.push(CAPTURE.into());
        }
        if kit::pill(
            f,
            "pencil/play",
            Rect::new(x + 208.0, by, 90.0, 40.0),
            "Play",
            Kind::Secondary,
            ui.shots > 0,
        ) {
            acts.push(format!("{PREFIX}play"));
        }
        if kit::pill(
            f,
            "pencil/close",
            Rect::new(r.right() - 18.0 - 90.0, by, 90.0, 40.0),
            "Close",
            Kind::Secondary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
    });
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
