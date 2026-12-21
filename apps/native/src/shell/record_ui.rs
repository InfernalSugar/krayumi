//! The Record sound card (S19-T10): the microphone picked from the inputs found, its level
//! as a meter, a count-in and Play while recording, then Record / Stop with the time so
//! far (R starts and stops, Space stops, Escape closes).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::recording::{CLOSE, PREFIX, Phase, counting};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 440.0;
/// Inputs listed (more: the first ones).
const MOST_INPUTS: usize = 5;

fn height(inputs: usize) -> f32 {
    16.0 + 28.0
        + 22.0
        + 20.0
        + (inputs.min(MOST_INPUTS) + 1) as f32 * 34.0
        + 12.0
        + 18.0
        + 16.0
        + 2.0 * 40.0
        + 12.0
        + 64.0
        + 22.0
        + 16.0
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.recording.clone() else {
        return;
    };
    let h = height(ui.inputs.len());
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, h, 16.0),
        W.min(canvas.w - 32.0),
        h,
    );
    let ready = ui.phase == Phase::Ready;
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Record sound", r);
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
        kit::card_title(f, "Record sound", x, y);
        y += 28.0;
        put(
            f,
            &format!(
                "Onto frame {}: a new sound clip, kept with the project",
                ui.at - s.sound.cut_start + 1
            ),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 22.0;
        // the inputs: the system's own, then each found
        put(f, "Microphone", 12.0, kit::subtle(), 700, x, y);
        y += 20.0;
        let mut rows: Vec<(Option<String>, String)> = vec![(None, "The system's own".into())];
        rows.extend(
            ui.inputs
                .iter()
                .take(MOST_INPUTS)
                .map(|i| (Some(i.id.clone()), i.name.clone())),
        );
        for (k, (id, name)) in rows.iter().enumerate() {
            let picked = *id == ui.input;
            let rr = Rect::new(x, y, iw, 30.0);
            let wname = format!("record/input/{k}");
            if kit::pill(
                f,
                &wname,
                rr,
                &format!("{} {name}", if picked { "●" } else { "○" }),
                if picked { Kind::Secondary } else { Kind::Ghost },
                ready,
            ) && !picked
            {
                acts.push(format!(
                    "{PREFIX}input {}",
                    id.clone().unwrap_or_else(|| "default".into())
                ));
            }
            y += 34.0;
        }
        y += 12.0;
        // the meter: green, amber near the top, coral when it clips
        put(f, "Level", 12.0, kit::subtle(), 700, x, y);
        y += 18.0;
        f.put(Quad::rect(x, y, iw, 10.0, alpha(t.ink, 0.08)).radius(5.0));
        let lv = ui.level.clamp(0.0, 1.0);
        // (on a loudness scale: quiet voices still move it)
        let shown = (1.0 + (lv.max(1e-4)).log10() / 3.0).clamp(0.0, 1.0);
        if shown > 0.0 {
            let c = if lv > 0.95 {
                t.coral
            } else if lv > 0.6 {
                [0.95, 0.7, 0.2, 1.0]
            } else {
                [0.3, 0.75, 0.45, 1.0]
            };
            f.put(Quad::rect(x, y, iw * shown, 10.0, c).radius(5.0));
        }
        f.name_rect("record/level", Rect::new(x, y, iw, 10.0));
        y += 16.0;
        // the switches
        let mut count = ui.count_in;
        put(f, "Count in: 3, 2, 1", 13.0, t.ink, 700, x, y + 8.0);
        if kit::switch(
            f,
            "record/count-in",
            Rect::new(x + iw - 60.0, y, 60.0, 32.0),
            &mut count,
        ) && ready
        {
            acts.push(format!(
                "{PREFIX}count {}",
                if count { "on" } else { "off" }
            ));
        }
        y += 40.0;
        let mut play = ui.with_play;
        put(
            f,
            "Play the scene while recording",
            13.0,
            t.ink,
            700,
            x,
            y + 8.0,
        );
        if kit::switch(
            f,
            "record/play",
            Rect::new(x + iw - 60.0, y, 60.0, 32.0),
            &mut play,
        ) && ready
        {
            acts.push(format!("{PREFIX}play {}", if play { "on" } else { "off" }));
        }
        y += 52.0;
        // Record / Stop, the count-in or the time so far
        let (label, kind) = match ui.phase {
            Phase::Ready => ("● Record", Kind::Primary),
            Phase::Counting(_) => ("Cancel", Kind::Secondary),
            Phase::Recording(_) => ("■ Stop", Kind::Primary),
        };
        if kit::pill(
            f,
            "record/go",
            Rect::new(x, y, 150.0, 44.0),
            label,
            kind,
            true,
        ) {
            acts.push(format!("{PREFIX}toggle"));
        }
        let status = match (ui.phase, counting(&ui)) {
            (_, Some(n)) => format!("{n}"),
            (Phase::Recording(_), _) => {
                let secs = ui.seconds;
                format!("● {}:{:04.1}", (secs / 60.0) as u32, secs % 60.0)
            }
            _ => "R to record".into(),
        };
        let big = matches!(ui.phase, Phase::Counting(_));
        let l = f.lay_out(
            &status,
            &Style::display(
                if big { 34.0 } else { 18.0 },
                if big { t.coral } else { t.ink },
            )
            .weight(800),
            None,
        );
        f.put_text(&l, x + 166.0, y + (44.0 - l.height) / 2.0);
        y += 56.0;
        if !ui.note.is_empty() {
            put(f, &ui.note, 12.0, kit::subtle(), 600, x, y);
        }
        if kit::pill(
            f,
            "record/close",
            Rect::new(
                r.right() - 18.0 - 90.0,
                r.bottom() - 16.0 - 34.0,
                90.0,
                34.0,
            ),
            "Close",
            Kind::Secondary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
    });
    // its keys
    if !f.typing() {
        if f.take_key("r", false) {
            acts.push(format!("{PREFIX}toggle"));
        }
        if matches!(ui.phase, Phase::Recording(_)) && f.take_key("space", false) {
            acts.push(format!("{PREFIX}stop"));
        }
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    // (the meter and the count-in move: frames keep coming)
    f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(33));
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
