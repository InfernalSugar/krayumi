//! The Find beats dialog: the clip's tempo and its beats (a bar each, as tall as the beat is
//! strong; a bar's first beat in coral), which beats get a marker, the beats in a bar and
//! where bars start, Replace, Place markers, Remove beat markers.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::beats::{self, EVERY};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 560.0;

/// Beats in a bar, as the dialog offers them.
const PER_BAR: [u32; 4] = [2, 3, 4, 6];

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut ui) = s.beats.clone() else {
        return;
    };
    let name = s
        .sound
        .clips
        .get(ui.clip)
        .map_or(String::new(), |c| c.name.clone());
    let plan = beats::plan(s, &ui);
    let placed = beats::placed(s);
    let h = 470.0;
    let r = Rect::new(
        win.x + (win.w - W) / 2.0,
        win.y + (win.h - h).max(0.0) / 2.0,
        W,
        h,
    );
    let mut act: Option<&str> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Find beats", r);
        f.put(Quad::rect(r.x, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14)).radius(22.0).shadow(18.0));
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(22.0).border(1.0, t.line));
        f.column_in(r.inset(20.0), 10.0, |f| {
            f.heading(&format!("Find beats in “{name}”"));
            let found = ui.found.clone();
            let summary = match (&found, ui.busy) {
                (_, true) => "Listening for the beat…".to_string(),
                (Some(b), _) => {
                    let bars = b.beats.len().saturating_sub(ui.bar_start() as usize)
                        / ui.per_bar.max(1) as usize;
                    format!(
                        "{:.0} beats a minute · {} beats · {} bars of {}",
                        b.bpm,
                        b.beats.len(),
                        bars,
                        ui.per_bar
                    )
                }
                (None, _) => String::new(),
            };
            if !summary.is_empty() {
                kit::text(f, &summary, 14.0, t.ink, 700);
            }
            // the beats along the sound: a bar each, as tall as it's strong
            let sr = f.alloc(W - 40.0, 64.0);
            f.put(Quad::rect(sr.x, sr.y, sr.w, sr.h, alpha(t.ink, 0.05)).radius(10.0));
            if let Some(b) = &found
                && let Some(last) = b.beats.last()
            {
                let span = (last.sample as f32).max(1.0);
                let first = ui.bar_start() as usize;
                let per = ui.per_bar.max(1) as usize;
                for (i, beat) in b.beats.iter().enumerate() {
                    let x = sr.x + 8.0 + (sr.w - 16.0) * beat.sample as f32 / span;
                    let bh = (sr.h - 12.0) * beat.strength.clamp(0.15, 1.0);
                    let down = i >= first && (i - first).is_multiple_of(per);
                    let c = if down { t.coral } else { alpha(t.ink, 0.45) };
                    f.put(Quad::rect(x - 1.0, sr.bottom() - 6.0 - bh, 2.0, bh, c).radius(1.0));
                }
            } else if ui.busy {
                let l = f.lay_out("…", &krayumi_ui::text::Style::body(13.0, kit::subtle()), None);
                f.put_text(&l, sr.x + 12.0, sr.y + (sr.h - l.height) / 2.0);
            }
            let ready = found.is_some() && !ui.busy;
            // which beats get a marker
            let mut every = EVERY.iter().position(|(n, _)| *n == ui.every).unwrap_or(0);
            let labels: Vec<&str> = EVERY.iter().map(|(_, l)| *l).collect();
            if f.tabs("beats/every", &labels, &mut every).changed {
                ui.every = EVERY[every].0;
            }
            f.row(36.0, |f| {
                // beats in a bar (a click: the next choice); where bars start
                if f
                    .button("beats/per-bar", &format!("{} beats a bar ›", ui.per_bar), Kind::Secondary)
                    .clicked
                {
                    let at = PER_BAR.iter().position(|n| *n == ui.per_bar).unwrap_or(2);
                    ui.per_bar = PER_BAR[(at + 1) % PER_BAR.len()];
                    if let Some(b) = &ui.found {
                        ui.phase = krayumi_sound::beats::bar_phase(b, ui.per_bar as usize) as u32;
                    }
                    ui.shift = 0;
                }
                if f
                    .button("beats/shift", "Move the bar line ›", Kind::Secondary)
                    .clicked
                {
                    ui.shift = (ui.shift + 1) % ui.per_bar.max(1);
                }
            });
            f.toggle("beats/label", "Label each bar (Bar 1, Bar 2…)", &mut ui.label_bars);
            f.toggle(
                "beats/replace",
                "Replace the beat markers placed before",
                &mut ui.replace,
            );
            if !ui.error.is_empty() {
                kit::text(f, &ui.error, 13.0, t.coral, 600);
            } else if ready {
                kit::text(
                    f,
                    "Markers you placed by hand stay. Drag a drawing's hold on the timeline: it snaps to the markers.",
                    12.0,
                    kit::subtle(),
                    500,
                );
            }
            f.row(36.0, |f| {
                let n = plan.len();
                let go = if n == 1 {
                    "Place 1 marker".to_string()
                } else {
                    format!("Place {n} markers")
                };
                if f
                    .button("beats/place", &go, if ready && n > 0 { Kind::Primary } else { Kind::Secondary })
                    .clicked
                    && ready
                    && n > 0
                {
                    act = Some(beats::PLACE);
                }
                if placed > 0
                    && f
                        .button("beats/remove", &format!("Remove {placed} beat markers"), Kind::Secondary)
                        .clicked
                {
                    act = Some(beats::REMOVE);
                }
                if f.button("beats/close", "Close", Kind::Secondary).clicked || crate::shell::kit::esc(f) {
                    act = Some(beats::CLOSE);
                }
            });
        });
    });
    // (the dialog may have closed meanwhile: only while it's there)
    if s.beats.is_some() {
        s.beats = Some(ui);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}
