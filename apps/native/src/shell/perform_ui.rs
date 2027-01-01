//! The Live performance window: the character on its stage, what each slider follows, Go
//! live, a take, and the address OBS shows it from.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::perform::{
    AMOUNT, CLOSE, INPUTS, LIVE_OFF, LIVE_ON, PREFIX, RECORD, STOP, WIRE, can_follow, wire_of,
};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 580.0;

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    let Some(ui) = s.perform.clone() else {
        return;
    };
    let Some(rig) = s.rigs.get(&ui.layer).cloned() else {
        return;
    };
    let w = W.min(area.w - 32.0);
    let h = kit::card_h(f, "window/Live performance", 640.0);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        kit::card_centre_y(f, area, h),
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let closed = kit::card(f, "window/Live performance", r, "Live performance", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        // the stage
        let wr = f.alloc(iw, 250.0);
        let well = Rect::new(wr.x, wr.y, iw, 250.0);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, [0.86, 0.86, 0.88, 1.0]).radius(16.0));
        match &ui.shot {
            Some((_, pw, ph, px)) => {
                let k = (well.w / *pw as f32).min(well.h / *ph as f32);
                let (dw, dh) = (*pw as f32 * k, *ph as f32 * k);
                let pic = Rect::new(
                    well.x + (well.w - dw) / 2.0,
                    well.y + (well.h - dh) / 2.0,
                    dw,
                    dh,
                );
                f.picture("perform/stage", *pw, *ph, px, pic);
            }
            None => {
                let l = f.lay_out(
                    if ui.live {
                        "Getting the character ready…"
                    } else {
                        "Choose what each slider follows, then go live."
                    },
                    &Style::body(14.0, [0.25, 0.25, 0.28, 1.0]).weight(600),
                    Some(iw - 32.0),
                );
                f.put_text(&l, well.x + 16.0, well.y + 16.0);
            }
        }
        f.name_rect("perform/stage", well);
        if let Some((from, to)) = ui.take {
            let l = f.lay_out(
                &format!("● Take: frame {} (from {})", to + 1, from + 1),
                &Style::body(13.0, t.coral).weight(800),
                None,
            );
            f.put_text(&l, well.x + 16.0, well.bottom() - 28.0);
        }
        // each slider, and what it follows
        let mut any = false;
        for (i, sl) in rig.sliders.iter().enumerate() {
            if !can_follow(sl) {
                continue;
            }
            any = true;
            let wire = wire_of(&rig, i);
            let at = wire.and_then(|w| INPUTS.iter().position(|x| x.0 == w.input));
            let shown = at.map_or("Nothing", |k| INPUTS[k].1);
            kit::text(f, &format!("{} follows", sl.name), 13.0, t.ink, 700);
            let br = f.alloc(iw, t.control_height);
            let br = Rect::new(br.x, br.y, iw, t.control_height);
            let names: Vec<&str> = std::iter::once("Nothing")
                .chain(INPUTS.iter().map(|x| x.1))
                .collect();
            if let Some(k) = kit::popup_button(f, &format!("perform/wire/{i}"), br, shown, &names) {
                let to = k.checked_sub(1).map_or("none", |k| INPUTS[k].0);
                acts.push(format!("{WIRE}{i} {to}"));
            }
            if let Some(w) = wire {
                // how far it's pushed now
                let b = f.alloc(iw, 6.0);
                let v = ui.values.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
                f.put(Quad::rect(b.x, b.y, iw, 6.0, alpha(t.ink, 0.1)).radius(3.0));
                if v > 0.0 {
                    f.put(Quad::rect(b.x, b.y, iw * v, 6.0, t.coral).radius(3.0));
                }
                let mut k = w.amount;
                let much = format!("× {k:.1}");
                if kit::labelled_slider(
                    f,
                    &format!("perform/amount/{i}"),
                    "How strongly",
                    &much,
                    &mut k,
                    0.25,
                    4.0,
                ) {
                    acts.push(format!("{AMOUNT}{i} {k:.2}"));
                }
            }
        }
        if !any {
            kit::text(
                f,
                "This character has no slider to move. In Bones › Sliders, add one (a mouth opening, a head turning left) and save a pose on it.",
                13.0,
                t.ink,
                600,
            );
        }
        if rig.sliders.iter().any(|sl| !can_follow(sl)) {
            kit::text(
                f,
                "Pads, and sliders a bone moves, aren't listed. Use a slider for each way instead.",
                12.0,
                kit::subtle(),
                500,
            );
        }
        let mut alone = ui.alone;
        if f.toggle_hint(
            "perform/alone",
            "Only the character",
            "Nothing behind it. Off: the whole picture.",
            &mut alone,
        )
        .changed
        {
            acts.push(format!(
                "{PREFIX}scene {}",
                if alone { "off" } else { "on" }
            ));
        }
        let mut voice = ui.voice;
        if rig.live.iter().any(|w| w.input == "mic")
            && f.toggle_hint(
                "perform/voice",
                "Keep my voice with a take",
                "It goes on the timeline as a sound.",
                &mut voice,
            )
            .changed
        {
            acts.push(format!(
                "{PREFIX}voice {}",
                if voice { "on" } else { "off" }
            ));
        }
        if let Some(a) = &ui.address {
            kit::text(
                f,
                "To stream it: in OBS add a Browser source with this address. Only this computer can open it.",
                12.0,
                kit::subtle(),
                500,
            );
            if f.button("perform/copy", "Copy the address for OBS", Kind::Secondary)
                .clicked
            {
                s.copy_text = Some(a.clone());
                s.project.note = "Copied. Paste it as a Browser source's URL in OBS.".into();
            }
        }
        if !ui.note.is_empty() {
            kit::text(f, &ui.note, 13.0, t.ink, 600);
        }
        let ready = !rig.live.is_empty();
        let live = if ui.live { "Stop" } else { "Go live" };
        let take = if ui.take.is_some() {
            "End the take"
        } else {
            "Record a take"
        };
        match kit::footer(
            f,
            &[
                ("perform/close", "Close", Kind::Secondary),
                (
                    "perform/take",
                    take,
                    if ui.live {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ),
                (
                    "perform/live",
                    live,
                    if ready && !ui.live {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(1) if ui.take.is_some() => acts.push(STOP.into()),
            Some(1) if ui.live => acts.push(RECORD.into()),
            Some(1) => {
                if let Some(u) = s.perform.as_mut() {
                    u.note = "Go live first, then record a take.".into();
                }
            }
            Some(_) => acts.push(if ui.live { LIVE_OFF } else { LIVE_ON }.into()),
            None => {}
        }
    });
    if closed || f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    s.actions.extend(acts.into_iter().map(Action::Other));
}
