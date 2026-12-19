//! The sketchbook on screen (S15-T14): its bar over the canvas (how far in, closer and
//! further, 100 %, Fit all, Frame) and the frame: drawn over the page, with its size and
//! what to do with it (show it, export it as a PNG, send it to a new project). The engine
//! does the work ([`crate::shell::engine::sketch`]).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use crate::state::{Action, State};

/// The start page's button.
pub const NEW: &str = crate::shell::engine::sketch::NEW;

/// A world point (document px) where it shows in the card `card` (its inner rect).
fn screen(s: &State, card: Rect, x: f64, y: f64) -> (f32, f32) {
    let z = s.sketch.zoom.max(1e-6) as f64;
    (
        card.x + ((x - s.sketch.cx) * z + card.w as f64 / 2.0) as f32,
        card.y + ((y - s.sketch.cy) * z + card.h as f64 / 2.0) as f32,
    )
}

/// The bar and the frame, over a sketchbook's canvas card (`card`: its inner rect).
pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if s.home.shown {
        return;
    }
    // a project made from a sketchbook's frame: it can go back
    if !s.sketch.on {
        if let Some(from) = s.sketch.from.clone() {
            put_back_bar(f, card, s, &from.name);
        }
        return;
    }
    let t = f.theme();
    let mut acts: Vec<&str> = Vec::new();
    // the frame over the page
    if let Some(fr) = s.sketch.frame {
        let (x0, y0) = screen(s, card, fr.0, fr.1);
        let (x1, y1) = screen(s, card, fr.2, fr.3);
        let r = Rect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0));
        f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.coral, 0.06)).border(2.0, t.coral));
    }
    // the bar: top left of the card
    let h = 40.0;
    let pct = (s.sketch.zoom * 100.0).round();
    let label = format!("Sketchbook · {pct} %");
    let lw = f
        .lay_out(&label, &Style::body(13.0, t.ink).weight(700), None)
        .width;
    let items: [(&str, &str, &str); 5] = [
        ("sketch/out", "−", "Sketch: out"),
        ("sketch/in", "+", "Sketch: in"),
        ("sketch/100", "100 %", "Sketch: 100"),
        ("sketch/fit", "Fit all", "Sketch: fit"),
        ("sketch/frame", "Frame", "Sketch: frame"),
    ];
    let widths: Vec<f32> = items
        .iter()
        .map(|(_, l, _)| kit::pill_width(f, l).max(36.0))
        .collect();
    let bar_w = 16.0 + lw + 12.0 + widths.iter().sum::<f32>() + 6.0 * items.len() as f32 + 8.0;
    let bar = Rect::new(card.x + 12.0, card.y + 12.0, bar_w, h + 8.0);
    f.overlay(|f| {
        f.block(bar);
        f.name_rect("window/Sketch", bar);
        f.put(
            Quad::rect(bar.x + 1.0, bar.y + 4.0, bar.w, bar.h, alpha(t.ink, 0.10))
                .radius(16.0)
                .shadow(12.0),
        );
        f.put(
            Quad::rect(bar.x, bar.y, bar.w, bar.h, t.card)
                .radius(16.0)
                .border(1.0, alpha(t.ink, 0.14)),
        );
        kit::put_line(
            f,
            &label,
            bar.x + 16.0,
            bar.y + 15.0,
            13.0,
            t.ink,
            700,
            None,
        );
        let mut x = bar.x + 16.0 + lw + 12.0;
        for ((name, text, act), w) in items.iter().zip(&widths) {
            let on = *name == "sketch/frame" && s.sketch.framing;
            let kind = if on { Kind::Primary } else { Kind::Secondary };
            if kit::pill(f, name, Rect::new(x, bar.y + 4.0, *w, h), text, kind, true) {
                acts.push(act);
            }
            x += w + 6.0;
        }
    });
    s.canvas_ui.push(bar);
    // the frame's card: under the bar
    if s.sketch.framing && s.sketch.frame.is_none() {
        let note = "Drag over the page to frame a part of it.";
        let r = Rect::new(bar.x, bar.bottom() + 8.0, 300.0, 40.0);
        f.overlay(|f| {
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, t.card)
                    .radius(12.0)
                    .border(1.0, t.line),
            );
            kit::put_line(
                f,
                note,
                r.x + 12.0,
                r.y + 12.0,
                13.0,
                t.ink,
                600,
                Some(r.w - 24.0),
            );
        });
        s.canvas_ui.push(r);
    }
    if let Some(fr) = s.sketch.frame {
        let (w, hh) = ((fr.2 - fr.0).ceil(), (fr.3 - fr.1).ceil());
        let size = format!("Frame · {w} × {hh} px");
        let too_big = w > crate::shell::engine::sketch::FRAME_MAX as f64
            || hh > crate::shell::engine::sketch::FRAME_MAX as f64;
        let buttons: [(&str, &str, &str); 4] = [
            ("sketch/frame/show", "Show", "Sketch: frame show"),
            ("sketch/frame/export", "Export PNG…", "Sketch: export"),
            ("sketch/frame/send", "Send to a new project", "Sketch: send"),
            ("sketch/frame/clear", "×", "Sketch: frame clear"),
        ];
        let bw: Vec<f32> = buttons
            .iter()
            .map(|(_, l, _)| kit::pill_width(f, l).max(36.0))
            .collect();
        let sw = f
            .lay_out(&size, &Style::body(13.0, t.ink).weight(700), None)
            .width;
        let cw = 16.0 + sw + 12.0 + bw.iter().sum::<f32>() + 6.0 * buttons.len() as f32 + 8.0;
        let r = Rect::new(bar.x, bar.bottom() + 8.0, cw, h + 8.0);
        f.overlay(|f| {
            f.block(r);
            f.put(
                Quad::rect(r.x + 1.0, r.y + 4.0, r.w, r.h, alpha(t.ink, 0.10))
                    .radius(16.0)
                    .shadow(12.0),
            );
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, t.card)
                    .radius(16.0)
                    .border(1.0, alpha(t.ink, 0.14)),
            );
            kit::put_line(
                f,
                &size,
                r.x + 16.0,
                r.y + 15.0,
                13.0,
                if too_big { t.coral } else { t.ink },
                700,
                None,
            );
            let mut x = r.x + 16.0 + sw + 12.0;
            for ((name, text, act), w) in buttons.iter().zip(&bw) {
                let enabled =
                    !too_big || *act == "Sketch: frame clear" || *act == "Sketch: frame show";
                if kit::pill(
                    f,
                    name,
                    Rect::new(x, r.y + 4.0, *w, h),
                    text,
                    Kind::Secondary,
                    enabled,
                ) {
                    acts.push(act);
                }
                x += w + 6.0;
            }
        });
        s.canvas_ui.push(r);
        if too_big {
            let n = format!(
                "A frame is {} px a side at most: draw a smaller one.",
                crate::shell::engine::sketch::FRAME_MAX
            );
            let nr = Rect::new(r.x, r.bottom() + 6.0, 420.0, 24.0);
            f.overlay(|f| {
                kit::put_line(f, &n, nr.x + 4.0, nr.y, 12.0, t.coral, 600, Some(nr.w));
            });
        }
    }
    for a in acts {
        s.actions.push(Action::Other(a.to_string()));
    }
}

/// A frame's project: "From <sketchbook>" and Put back, at the top of the canvas.
fn put_back_bar(f: &mut Frame, card: Rect, s: &mut State, name: &str) {
    let t = f.theme();
    let label = format!("A frame from {name}");
    let button = "Put back into the sketchbook";
    let lw = f
        .lay_out(&label, &Style::body(13.0, t.ink).weight(700), None)
        .width;
    let bw = kit::pill_width(f, button);
    let bar = Rect::new(
        card.x + 12.0,
        card.y + 12.0,
        16.0 + lw + 12.0 + bw + 8.0,
        48.0,
    );
    let mut go = false;
    f.overlay(|f| {
        f.block(bar);
        f.put(
            Quad::rect(bar.x + 1.0, bar.y + 4.0, bar.w, bar.h, alpha(t.ink, 0.10))
                .radius(16.0)
                .shadow(12.0),
        );
        f.put(
            Quad::rect(bar.x, bar.y, bar.w, bar.h, t.card)
                .radius(16.0)
                .border(1.0, alpha(t.ink, 0.14)),
        );
        kit::put_line(
            f,
            &label,
            bar.x + 16.0,
            bar.y + 15.0,
            13.0,
            t.ink,
            700,
            None,
        );
        if kit::pill(
            f,
            "sketch/put-back",
            Rect::new(bar.x + 16.0 + lw + 12.0, bar.y + 4.0, bw, 40.0),
            button,
            Kind::Primary,
            true,
        ) {
            go = true;
        }
    });
    s.canvas_ui.push(bar);
    if go {
        s.actions.push(Action::Other("Sketch: put back".into()));
    }
}
