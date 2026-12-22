//! The Timing chart card (S8-T01): between a key and the next on the active layer, the
//! animator's spacing chart, a tick for each in-between. Pick a ready-made chart (even,
//! ease in, ease out, both, thirds) or drag the ticks; Set chart puts it on the key's
//! drawing, motion key and bone pose, whichever it has. Over the canvas's corner while
//! it's open. And on the canvas, on a frame between two key drawings whose first has a
//! chart: the chart, with where this in-between goes.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::spacing::{self, CLOSE, PRESETS};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 420.0;
const H: f32 = 430.0;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut ui) = s.chart.clone() else {
        return;
    };
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, H, 16.0),
        W,
        H,
    );
    let mut act: Option<String> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Timing chart", r);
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
            f.heading("Timing chart");
            if !ui.error.is_empty() && ui.ticks.is_empty() && ui.to <= ui.from + 1 {
                kit::text(f, &ui.error, 13.0, t.ink, 500);
                if f.button("chart/close", "Close", Kind::Secondary).clicked {
                    act = Some(CLOSE.into());
                }
                return;
            }
            let n = ui.to - ui.from;
            kit::text(
                f,
                &format!(
                    "Frames {}–{}: {} in-between{} from this key to the next.",
                    ui.from + 1,
                    ui.to + 1,
                    n - 1,
                    if n == 2 { "" } else { "s" }
                ),
                12.0,
                kit::subtle(),
                500,
            );
            // the ready-made charts, two rows of three
            let picked = spacing::preset_of(&ui.ticks);
            let area = f.alloc(W - 36.0, 92.0);
            let pw = (area.w - 16.0) / 3.0;
            for (i, (pid, name)) in PRESETS.iter().enumerate() {
                let pr = Rect::new(
                    area.x + (i % 3) as f32 * (pw + 8.0),
                    area.y + (i / 3) as f32 * 48.0,
                    pw,
                    40.0,
                );
                let kind = if picked == Some(*pid) {
                    Kind::Primary
                } else {
                    Kind::Secondary
                };
                if kit::pill(f, &format!("chart/preset/{pid}"), pr, name, kind, true) {
                    ui.ticks = spacing::preset(pid, n);
                }
            }
            // the chart itself: drag a tick to make it your own
            let area = f.alloc(W - 36.0, 104.0);
            chart(f, area, &mut ui);
            kit::text(
                f,
                if picked.is_some() {
                    "Drag a tick to make your own chart."
                } else {
                    "Your own chart. Pick a ready-made one to start again."
                },
                12.0,
                kit::subtle(),
                500,
            );
            let mut drives: Vec<&str> = Vec::new();
            if ui.drawing {
                drives.push("the key drawing (a guide on the canvas for the in-betweens)");
            }
            if ui.motion {
                drives.push("the motion key");
            }
            if ui.pose {
                drives.push("the bone pose");
            }
            if !drives.is_empty() {
                kit::text(
                    f,
                    &format!("Sets the timing of {}.", drives.join(", ")),
                    12.0,
                    t.ink,
                    600,
                );
            }
            if !ui.error.is_empty() {
                kit::text(f, &ui.error, 12.0, t.coral, 600);
            }
            f.row(36.0, |f| {
                if f.button("chart/apply", "Set chart", Kind::Primary).clicked {
                    act = Some(ui.action());
                }
                if f.button("chart/cancel", "Cancel", Kind::Secondary).clicked {
                    act = Some(CLOSE.into());
                }
            });
        });
    });
    if f.escape_pressed() {
        act = Some(CLOSE.into());
    }
    if s.chart.is_some() {
        s.chart = Some(ui);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}

/// The chart in `area`: the two keys at the ends, a tick for each in-between (numbered),
/// the ticks dragged along.
fn chart(f: &mut Frame, area: Rect, ui: &mut spacing::ChartUi) {
    let t = f.theme();
    f.put(Quad::rect(area.x, area.y, area.w, area.h, kit::well()).radius(12.0));
    let (x0, x1) = (area.x + 26.0, area.right() - 26.0);
    let y = area.y + area.h / 2.0 - 8.0;
    f.put(Quad::rect(x0, y - 1.0, x1 - x0, 2.0, alpha(t.ink, 0.5)));
    for (x, label) in [(x0, "K"), (x1, "K")] {
        f.put(Quad::rect(x - 9.0, y - 9.0, 18.0, 18.0, t.coral).radius(9.0));
        let l = f.lay_out(label, &Style::body(10.0, t.on_coral).weight(800), None);
        f.put_text(&l, x - l.width / 2.0, y - l.height / 2.0);
    }
    let res = f.interact(id("chart/ticks"), area);
    let p = f.pointer();
    let xs: Vec<f32> = ui.ticks.iter().map(|v| x0 + (x1 - x0) * v).collect();
    if p.pressed && area.contains(p.x, p.y) {
        ui.drag = xs
            .iter()
            .enumerate()
            .map(|(i, x)| (i, (x - p.x).abs()))
            .filter(|(_, d)| *d < 14.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
    }
    if let Some(i) = ui.drag {
        if res.held {
            spacing::drag(&mut ui.ticks, i, (p.x - x0) / (x1 - x0).max(1.0));
        } else {
            ui.drag = None;
        }
    }
    for (i, v) in ui.ticks.iter().enumerate() {
        let x = x0 + (x1 - x0) * v;
        let on = ui.drag == Some(i);
        f.put(Quad::rect(
            x - 1.5,
            y - 14.0,
            3.0,
            28.0,
            if on { t.coral } else { t.ink },
        ));
        let l = f.lay_out(
            &(i + 1).to_string(),
            &Style::body(10.0, kit::subtle()).weight(700),
            None,
        );
        f.put_text(&l, x - l.width / 2.0, y + 18.0);
    }
    if res.hovered {
        f.tooltip(id("chart/ticks"), "Drag a tick along", area);
    }
}

/// On the canvas: between two key drawings whose first has a chart, the chart with this
/// in-between's tick lit, and how far along it goes.
pub fn guide(f: &mut Frame, canvas: Rect, s: &State) {
    if s.chart.is_some() || s.playing {
        return;
    }
    let Some((i, n, far, ticks)) = spacing::guide(s) else {
        return;
    };
    let r = Rect::new(canvas.x + 16.0, canvas.y + 16.0, 300.0, 66.0);
    f.overlay(|f| {
        let t = f.theme();
        f.name_rect("canvas/timing-chart", r);
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, alpha(t.card, 0.94))
                .radius(14.0)
                .border(1.0, t.line),
        );
        let l = f.lay_out(
            &format!(
                "In-between {i} of {n}: {}% of the way to the next key",
                (far * 100.0).round() as i32
            ),
            &Style::body(12.0, t.ink).weight(600),
            Some(r.w - 20.0),
        );
        f.put_text(&l, r.x + 10.0, r.y + 8.0);
        let (x0, x1) = (r.x + 16.0, r.right() - 16.0);
        let y = r.bottom() - 18.0;
        f.put(Quad::rect(x0, y - 0.5, x1 - x0, 1.0, alpha(t.ink, 0.5)));
        for x in [x0, x1] {
            f.put(Quad::rect(x - 5.0, y - 5.0, 10.0, 10.0, t.coral).radius(5.0));
        }
        for (k, v) in ticks.iter().enumerate() {
            let x = x0 + (x1 - x0) * v;
            let this = k + 1 == i as usize;
            f.put(Quad::rect(
                x - if this { 1.5 } else { 0.75 },
                y - if this { 9.0 } else { 6.0 },
                if this { 3.0 } else { 1.5 },
                if this { 18.0 } else { 12.0 },
                if this { t.coral } else { t.ink },
            ));
        }
    });
}
