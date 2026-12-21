//! The Redraw at a higher resolution window: ×2, ×3 or ×4 (each with its size; too big for
//! the largest canvas: off), what happens to each layer (drawn again from its strokes,
//! stretched as a picture and why, drawn again by itself), Redraw and Cancel.

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::redraw::{Fate, REDRAW};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 560.0;

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut ui) = s.redraw.clone() else {
        return;
    };
    let h = kit::card_h(f, "window/Redraw at a higher resolution", 460.0);
    let r = Rect::new(
        win.x + (win.w - W) / 2.0,
        win.y + ((win.h - h) / 2.0).max(16.0),
        W,
        h,
    );
    let mut act: Option<String> = None;
    let mut close = false;
    let x = kit::card(
        f,
        "window/Redraw at a higher resolution",
        r,
        "Redraw at a higher resolution",
        |f| {
            let t = f.theme();
            let iw = f.remaining().w;
            kit::text(
                f,
                "Every drawing is drawn again from its strokes at the new size, with crisp lines. What isn't made of strokes is stretched.",
                14.0,
                kit::subtle(),
                500,
            );
            let labels: Vec<String> = ui
                .sizes
                .iter()
                .map(|(k, z)| match z {
                    Some((w, h)) => format!("×{k} · {w} × {h}"),
                    None => format!("×{k} · too big"),
                })
                .collect();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let mut at = ui
                .sizes
                .iter()
                .position(|(k, _)| *k == ui.factor)
                .unwrap_or(0);
            if kit::labelled_choices(f, "redraw/factor", "New size", &refs, &mut at)
                && ui.sizes[at].1.is_some()
            {
                ui.factor = ui.sizes[at].0;
                act = Some(crate::shell::engine::redraw::PREVIEW.into());
            }
            // the close-up: the same part stretched, and redrawn
            if let Some((k, (side, before, after))) = &ui.preview {
                let row = f.alloc(iw, 220.0);
                let box_w = (iw - 16.0) / 2.0;
                for (i, (label, px)) in [("Stretched", before), ("Redrawn", after)]
                    .iter()
                    .enumerate()
                {
                    let bx = row.x + i as f32 * (box_w + 16.0);
                    let r = Rect::new(bx, row.y, box_w, 196.0);
                    f.put(
                        Quad::rect(r.x, r.y, r.w, r.h, [1.0, 1.0, 1.0, 1.0])
                            .radius(14.0)
                            .border(1.0, t.line),
                    );
                    let d = (r.w - 8.0).min(r.h - 8.0);
                    f.picture(
                        &format!("redraw/preview/{i}/{k}/{}", px.len()),
                        *side,
                        *side,
                        px,
                        Rect::new(r.x + (r.w - d) / 2.0, r.y + 4.0, d, d),
                    );
                    let l = f.lay_out(
                        &format!("{label} ×{k}"),
                        &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(600),
                        None,
                    );
                    f.put_text(&l, r.x + (r.w - l.width) / 2.0, r.bottom() + 5.0);
                }
            }
            for (name, fate) in ui.layers.iter().take(8) {
                let (mark, what, c) = match fate {
                    Fate::Redrawn => ("✓", "drawn again from its strokes".to_string(), t.ink),
                    Fate::Partly(n) => (
                        "◐",
                        format!(
                            "drawn again; {n} drawing{} stretched",
                            if *n == 1 { "" } else { "s" }
                        ),
                        t.ink,
                    ),
                    Fate::Stretched(why) => ("↔", format!("stretched: {why}"), t.coral),
                    Fate::Itself => (
                        "✓",
                        "drawn again by itself (text, fill or shape)".to_string(),
                        t.ink,
                    ),
                };
                kit::text(f, &format!("{mark}  {name}: {what}"), 13.0, c, 600);
            }
            if ui.layers.len() > 8 {
                kit::text(
                    f,
                    &format!("…and {} more layers", ui.layers.len() - 8),
                    13.0,
                    kit::subtle(),
                    500,
                );
            }
            let fits = ui.sizes.iter().any(|(k, z)| *k == ui.factor && z.is_some());
            let go = format!("Redraw at ×{}", ui.factor);
            match kit::footer(
                f,
                &[
                    ("redraw/cancel", "Cancel", Kind::Secondary),
                    (
                        "redraw/go",
                        &go,
                        if fits { Kind::Primary } else { Kind::Secondary },
                    ),
                ],
            ) {
                Some(0) => close = true,
                Some(_) if fits => act = Some(format!("{REDRAW}{}", ui.factor)),
                _ => {}
            }
        },
    );
    if x || kit::esc(f) {
        close = true;
    }
    if close {
        s.redraw = None;
    } else if s.redraw.is_some() {
        s.redraw = Some(ui);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}
