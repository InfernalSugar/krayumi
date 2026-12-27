//! The Walk cycle card (S23-T19): the cycle's frames, its stride (measured, typed, or set by
//! dragging the next frame's planted foot onto this one's), the foot check, the layer that
//! slides, how long to loop it, and Apply.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::walk::{APPLY, CLOSE, MEASURE, PREFIX, STRIDE, WalkUi};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 480.0;
const H: f32 = 500.0;

/// The columns the foot picture shows: where any frame has paint on the ground, with room.
fn span(ui: &WalkUi) -> (usize, usize) {
    let w = ui.profiles.first().map_or(0, |p| p.len());
    let mut lo = w;
    let mut hi = 0;
    for p in &ui.profiles {
        for (x, v) in p.iter().enumerate() {
            if *v > 0.0 {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
    }
    if lo > hi {
        return (0, w.max(1));
    }
    let pad = ((hi - lo) / 6).max(24);
    (
        lo.saturating_sub(pad),
        (hi + pad).min(w.saturating_sub(1)).max(lo + 1),
    )
}

/// One frame's paint along the ground as bars in `r` (columns `lo..hi`, moved `shift`
/// columns).
fn bars(f: &mut Frame, r: Rect, p: &[f32], (lo, hi): (usize, usize), shift: f32, c: [f32; 4]) {
    let most = p.iter().cloned().fold(1.0f32, f32::max);
    let k = r.w / (hi - lo).max(1) as f32;
    let step = (1.0 / k).ceil().max(1.0) as usize;
    let mut x = lo;
    while x < hi {
        let v = p[x..(x + step).min(p.len())]
            .iter()
            .cloned()
            .fold(0.0f32, f32::max);
        if v > 0.0 {
            let sx = r.x + ((x as f32 + shift) - lo as f32) * k;
            if sx >= r.x && sx <= r.right() {
                let bh = (v / most) * (r.h - 8.0);
                f.put(Quad::rect(
                    sx,
                    r.bottom() - 4.0 - bh,
                    (k * step as f32).max(1.0),
                    bh,
                    c,
                ));
            }
        }
        x += step;
    }
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut ui) = s.walk.clone() else {
        return;
    };
    let layer_name = |id: u32| {
        s.sheet
            .tracks
            .iter()
            .position(|t| t.layer == id)
            .and_then(|i| s.layers.get(i))
            .map_or("a layer".to_string(), |l| l.name.clone())
    };
    let others: Vec<(u32, String)> = s
        .sheet
        .tracks
        .iter()
        .map(|t| t.layer)
        .filter(|l| *l != ui.layer)
        .take(4)
        .map(|l| (l, layer_name(l)))
        .collect();
    let character = layer_name(ui.layer);
    // (what the card's rows take, as laid out below: all but the old title and buttons)
    let body_h = H - 78.0;
    let h = kit::card_h(f, "window/Walk cycle", H + 52.0);
    let r = Rect::new(canvas.x + 16.0, kit::card_y(f, canvas, h, 16.0), W, h);
    let mut acts: Vec<String> = Vec::new();
    let n = ui.frames();
    let card_closed = kit::card(f, "window/Walk cycle", r, "Walk cycle", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let body = f.alloc(iw, body_h);
        let x = body.x;
        let mut y = body.y;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
        };
        put(
            f,
            &format!(
                "Frames {}–{} of {character}: a {n}-frame cycle{}.",
                ui.from + 1,
                ui.to + 1,
                if ui.rigged {
                    ", read from its bones"
                } else {
                    ""
                }
            ),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 26.0;
        // the stride
        let v = ui.speed();
        put(f, "Stride", 13.0, t.ink, 700, x, y + 8.0);
        put(
            f,
            &format!(
                "{:.0} px a cycle · {:.1} px a frame{}",
                ui.stride.abs(),
                v.abs(),
                if v < 0.0 {
                    " · the ground goes left"
                } else if v > 0.0 {
                    " · the ground goes right"
                } else {
                    ""
                }
            ),
            12.0,
            kit::subtle(),
            600,
            x,
            y + 34.0,
        );
        if kit::pill(
            f,
            "walk/less",
            Rect::new(x + iw - 168.0, y, 30.0, 32.0),
            "−",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{STRIDE}{}", ui.stride - n as f32));
        }
        if kit::pill(
            f,
            "walk/more",
            Rect::new(x + iw - 134.0, y, 30.0, 32.0),
            "+",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{STRIDE}{}", ui.stride + n as f32));
        }
        if kit::pill(
            f,
            "walk/measure",
            Rect::new(x + iw - 98.0, y, 98.0, 32.0),
            "Measure",
            Kind::Secondary,
            true,
        ) {
            acts.push(MEASURE.into());
        }
        y += 58.0;
        // the foot picture: this frame's paint on the ground (grey) and the next frame's
        // (coral) moved back by the stride; drag the coral foot onto the grey one
        let next = (ui.peek + 1) % n.max(1);
        put(
            f,
            &format!(
                "Drag the coral foot (frame {}) onto the grey one (frame {}):",
                ui.from + next + 1,
                ui.from + ui.peek + 1
            ),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 20.0;
        let pr = Rect::new(x, y, iw - 70.0, 90.0);
        f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, kit::well()).radius(10.0));
        f.put(Quad::rect(
            pr.x + 6.0,
            pr.bottom() - 4.0,
            pr.w - 12.0,
            1.0,
            alpha(t.ink, 0.3),
        ));
        let sp = span(&ui);
        let k = pr.w / (sp.1 - sp.0).max(1) as f32;
        if let (Some(a), Some(b)) = (
            ui.profiles.get(ui.peek as usize),
            ui.profiles.get(next as usize),
        ) {
            bars(f, pr, a, sp, 0.0, alpha(t.ink, 0.35));
            bars(f, pr, b, sp, -v, alpha(t.coral, 0.8));
        }
        let res = f.interact(id("walk/foot"), pr);
        f.name_rect("walk/foot", pr);
        let p = f.pointer();
        if res.held {
            let (x0, v0) = *ui.drag.get_or_insert((p.x, v));
            // dragged right: the next frame's foot is moved less far back
            let nv = v0 - (p.x - x0) / k;
            let stride = (nv * n as f32).round();
            if (stride - ui.stride).abs() >= 1.0 {
                acts.push(format!("{STRIDE}{stride}"));
            }
        } else {
            ui.drag = None;
        }
        // which pair of frames the picture shows
        if kit::pill(
            f,
            "walk/peek-less",
            Rect::new(pr.right() + 8.0, y + 8.0, 28.0, 30.0),
            "‹",
            Kind::Secondary,
            true,
        ) {
            ui.peek = (ui.peek + n - 1) % n.max(1);
        }
        if kit::pill(
            f,
            "walk/peek-more",
            Rect::new(pr.right() + 40.0, y + 8.0, 28.0, 30.0),
            "›",
            Kind::Secondary,
            true,
        ) {
            ui.peek = (ui.peek + 1) % n.max(1);
        }
        y += 100.0;
        // the foot check
        if let Some(c) = &ui.check {
            let good = c.slips.is_empty() && c.planted > 0;
            put(
                f,
                &format!("Foot check: {}", c.said()),
                12.0,
                if good {
                    [0.18, 0.55, 0.32, 1.0]
                } else {
                    t.coral
                },
                700,
                x,
                y,
            );
        }
        y += 20.0;
        if !ui.note.is_empty() {
            put(f, &ui.note, 11.0, kit::subtle(), 500, x, y);
            y += 30.0;
        } else {
            y += 4.0;
        }
        // the layer that slides
        put(f, "Slide", 13.0, t.ink, 700, x, y);
        y += 22.0;
        let mut bx = x;
        // (the whole width: layers' names seldom cut short)
        let bw = ((iw + 4.0) / (others.len() + 1) as f32 - 4.0).min(140.0);
        for (l, name) in &others {
            if kit::pill(
                f,
                &format!("walk/bg/{l}"),
                Rect::new(bx, y, bw, 30.0),
                name,
                if ui.bg == Some(*l) {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!("{PREFIX}background {l}"));
            }
            bx += bw + 4.0;
        }
        if kit::pill(
            f,
            "walk/bg/none",
            Rect::new(bx, y, bw, 30.0),
            "Nothing",
            if ui.bg.is_none() {
                Kind::Primary
            } else {
                Kind::Secondary
            },
            true,
        ) {
            acts.push(format!("{PREFIX}background none"));
        }
        y += 40.0;
        // a background that tiles: a copy beside it, both jumping back a width at a time
        put(
            f,
            "Repeat it (a background painted to tile across the canvas)",
            12.0,
            t.ink,
            600,
            x,
            y + 6.0,
        );
        let mut rep = ui.repeat;
        if kit::switch(
            f,
            "walk/repeat",
            Rect::new(x + iw - 52.0, y, 52.0, 28.0),
            &mut rep,
        ) {
            acts.push(format!("{PREFIX}repeat {}", if rep { "on" } else { "off" }));
        }
        y += 38.0;
        // how long
        put(f, "Loop it over", 13.0, t.ink, 700, x, y + 8.0);
        if kit::pill(
            f,
            "walk/shorter",
            Rect::new(x + 110.0, y, 30.0, 32.0),
            "−",
            Kind::Secondary,
            ui.len > n,
        ) {
            acts.push(format!(
                "{PREFIX}length {}",
                ui.len.saturating_sub(n).max(1)
            ));
        }
        put(
            f,
            &format!("{} frames ({} cycles)", ui.len, ui.len.div_ceil(n.max(1))),
            12.0,
            t.ink,
            700,
            x + 148.0,
            y + 9.0,
        );
        if kit::pill(
            f,
            "walk/longer",
            Rect::new(x + 300.0, y, 30.0, 32.0),
            "+",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{PREFIX}length {}", ui.len + n));
        }
        y += 44.0;
        put(
            f,
            "Apply repeats the cycle and slides the layer at the foot's speed (one undo step). A long background: paint it wider than the camera, or turn on Repeat it.",
            11.0,
            kit::subtle(),
            500,
            x,
            y,
        );
        match kit::footer(
            f,
            &[
                ("walk/close", "Close", Kind::Secondary),
                ("walk/apply", "Apply", Kind::Primary),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(_) => acts.push(APPLY.into()),
            None => {}
        }
    });
    if card_closed {
        acts.push(CLOSE.into());
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    if s.walk.is_some() {
        // (the card's own: the picture's pair and a drag; the rest comes by actions)
        if let Some(w) = s.walk.as_mut() {
            w.peek = ui.peek;
            w.drag = ui.drag;
        }
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
