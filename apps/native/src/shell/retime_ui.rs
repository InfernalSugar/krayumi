//! The Re-time card (S23-T14): frames picked on the timeline stretched or squeezed to a new
//! length. Over the canvas's corner while it's open: the range, the new length (typed, or
//! a frame at a time), this layer or every layer, keep keys on their frames, and a preview
//! of where each drawing starts before and after. Apply is one undo step.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::frames::Mark;
use crate::shell::engine::frames::retime::{CLOSE, MOST, retime_cels};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 380.0;

/// Each drawing's first frame in the range (and its mark) before and after, and the two
/// lengths.
pub type Preview = (Vec<(u32, Mark)>, Vec<(u32, Mark)>, u32, u32);
const H: f32 = 420.0;

/// Where each drawing of the active layer starts in the range (frame within it, its mark)
/// before and after, for the preview.
pub fn preview(s: &State) -> Option<Preview> {
    let ui = s.retime.as_ref()?;
    let t = s.sheet.tracks.get(s.active_layer)?;
    let new = ui.new_len()?;
    let (a, b) = (ui.from, ui.to);
    let starts = |cels: &[crate::shell::engine::frames::Cel], len: u32| {
        let mut at = 0u32;
        let mut v = Vec::new();
        for c in cels {
            let (s0, e0) = (at, at + c.hold);
            at = e0;
            if e0 > a && s0 < a + len && c.drawing != 0 {
                v.push((s0.max(a) - a, c.mark));
            }
        }
        v
    };
    let after = retime_cels(&t.cels, a, b, new, ui.keep_keys);
    Some((
        starts(&t.cels, ui.old_len()),
        starts(&after, new),
        ui.old_len(),
        new,
    ))
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut ui) = s.retime.clone() else {
        return;
    };
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, H, 16.0),
        W,
        H,
    );
    let mut act: Option<String> = None;
    let pv = preview(s);
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Re-time", r);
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
            f.heading("Re-time frames");
            kit::text(
                f,
                &format!(
                    "Frames {}–{}: {} frame{} now.",
                    ui.from + 1,
                    ui.to + 1,
                    ui.old_len(),
                    if ui.old_len() == 1 { "" } else { "s" }
                ),
                12.0,
                kit::subtle(),
                500,
            );
            kit::text(f, "New length (frames)", 13.0, t.ink, 700);
            f.row(36.0, |f| {
                let n = ui.new_len().unwrap_or(ui.old_len());
                if f.button("retime/less", "−", Kind::Secondary).clicked && n > 1 {
                    ui.len = (n - 1).to_string();
                }
                f.text_field("retime/len", &mut ui.len, "frames", 80.0);
                if f.button("retime/more", "+", Kind::Secondary).clicked && n < MOST {
                    ui.len = (n + 1).to_string();
                }
            });
            let mut scope = ui.all as usize;
            if f.tabs("retime/scope", &["This layer", "Every layer"], &mut scope)
                .changed
            {
                ui.all = scope == 1;
            }
            f.toggle(
                "retime/keep",
                "Keep keys on their frames",
                &mut ui.keep_keys,
            );
            // the preview: where each drawing starts, before and after
            let area = f.alloc(W - 36.0, 92.0);
            draw_preview(f, area, pv.as_ref());
            if !ui.error.is_empty() {
                kit::text(f, &ui.error, 12.0, t.coral, 600);
            }
            if ui.new_len().is_none() {
                kit::text(
                    f,
                    &format!("Type a length from 1 to {MOST} frames."),
                    12.0,
                    t.coral,
                    600,
                );
            }
            f.row(36.0, |f| {
                if f.button("retime/apply", "Re-time", Kind::Primary).clicked {
                    act = ui.action();
                }
                if f.button("retime/cancel", "Cancel", Kind::Secondary).clicked {
                    act = Some(CLOSE.into());
                }
            });
        });
    });
    if f.escape_pressed() {
        act = Some(CLOSE.into());
    }
    if s.retime.is_some() {
        s.retime = Some(ui);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}

/// Two rows of ticks: each drawing's first frame in the range before (top) and after.
fn draw_preview(f: &mut Frame, area: Rect, pv: Option<&Preview>) {
    let t = f.theme();
    f.put(Quad::rect(area.x, area.y, area.w, area.h, kit::well()).radius(12.0));
    let Some((before, after, old, new)) = pv else {
        return;
    };
    let most = (*old).max(*new).max(1) as f32;
    let inner = area.inset(10.0);
    let fw = inner.w / most;
    for (row, (v, len, label)) in [(before, *old, "Before"), (after, *new, "After")]
        .into_iter()
        .enumerate()
    {
        let y = inner.y + 4.0 + row as f32 * 38.0;
        let l = f.lay_out(
            &format!("{label} · {len}"),
            &krayumi_ui::text::Style::body(11.0, kit::subtle()).weight(600),
            None,
        );
        f.put_text(&l, inner.x, y);
        let by = y + 16.0;
        f.put(Quad::rect(inner.x, by, len as f32 * fw, 14.0, alpha(t.ink, 0.08)).radius(4.0));
        for (st, m) in v {
            let c = match m {
                Mark::Key => t.coral,
                Mark::Breakdown => [0.36, 0.55, 0.95, 1.0],
                _ => t.ink,
            };
            f.put(Quad::rect(
                inner.x + *st as f32 * fw,
                by,
                2.0f32.max(fw * 0.25),
                14.0,
                c,
            ));
        }
    }
}
