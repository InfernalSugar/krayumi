//! The Convert to vector layer window (beside the canvas, so the lines show as they change):
//! Remove white, Threshold, Remove specks, Compare (the picture alone), Convert and Cancel.

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::scan_lines::{APPLY, CANCEL, UPDATE};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 360.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    let Some(mut ui) = s.scan_lines.clone() else {
        return;
    };
    let h: f32 = if ui.error.is_empty() { 440.0 } else { 220.0 };
    let r = Rect::new(
        card.right() - W - 16.0,
        crate::shell::kit::card_top(f, card),
        W,
        h.min(crate::shell::kit::card_room(f)),
    );
    let was = ui.clone();
    let mut act: Option<&str> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Convert to vector layer", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(r.inset(18.0), 10.0, |f| {
            f.heading("Convert to vector layer");
            if !ui.error.is_empty() {
                kit::text(f, &ui.error, 13.0, t.coral, 600);
                if f.button("scan/close", "Close", Kind::Secondary).clicked
                    || crate::shell::kit::esc(f)
                {
                    act = Some(CANCEL);
                }
                return;
            }
            kit::text(
                f,
                &format!(
                    "“{}” traced into {} editable line{}.",
                    ui.layer,
                    ui.lines,
                    if ui.lines == 1 { "" } else { "s" }
                ),
                12.0,
                kit::subtle(),
                500,
            );
            f.toggle(
                "scan/white",
                "Remove white (a scan on paper)",
                &mut ui.opts.remove_white,
            );
            kit::text(
                f,
                &format!("Threshold: {}", ui.opts.threshold),
                13.0,
                t.ink,
                600,
            );
            let mut th = ui.opts.threshold as f32;
            if f.slider("scan/threshold", &mut th, 10.0, 245.0, W - 36.0)
                .changed
            {
                ui.opts.threshold = th.round() as u8;
            }
            kit::text(
                f,
                &format!("Remove specks under {} px", ui.opts.speck),
                13.0,
                t.ink,
                600,
            );
            let mut sp = ui.opts.speck as f32;
            if f.slider("scan/speck", &mut sp, 0.0, 200.0, W - 36.0)
                .changed
            {
                ui.opts.speck = sp.round() as u32;
            }
            let label = if ui.before {
                "Showing the picture: click for the lines"
            } else {
                "Compare with the picture"
            };
            if f.button("scan/before", label, Kind::Ghost).clicked {
                ui.before = !ui.before;
            }
            f.row(36.0, |f| {
                if f.button("scan/apply", "Convert", Kind::Primary).clicked {
                    act = Some(APPLY);
                }
                if f.button("scan/cancel", "Cancel", Kind::Secondary).clicked
                    || crate::shell::kit::esc(f)
                {
                    act = Some(CANCEL);
                }
            });
        });
    });
    let changed = ui.opts != was.opts || ui.before != was.before;
    if s.scan_lines.is_some() {
        s.scan_lines = Some(ui);
    }
    if changed && act.is_none() {
        s.actions.push(Action::Other(UPDATE.into()));
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}
