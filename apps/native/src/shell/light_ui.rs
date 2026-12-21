//! The Light and shadow card (S23-T32): a dial for where the light comes from (dragged, or
//! nudged 15° at a time), a ball shaded as it will be, the light's keys over the cut, how
//! deep the shadow goes, highlights on or off, and Apply.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::light::{self, ANGLE, APPLY, CLOSE, KEY, PREFIX};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 440.0;
const H: f32 = 430.0;
/// The preview ball's size (px).
const BALL: u32 = 96;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut ui) = s.light.clone() else {
        return;
    };
    let frame = s.frame;
    let angle = ui.angle_at(frame);
    let shadow_tone = s.tooling.shade_tone;
    let light_tone = s.tooling.light_tone;
    let h = H.min(crate::shell::kit::card_room(f)).max(360.0);
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, h, 8.0),
        W,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Light and shadow", r);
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
        kit::card_title(f, "Light and shadow", x, y);
        y += 30.0;
        put(
            f,
            &format!(
                "Frames {}–{}: a shadow and a highlight on every flat colour.",
                ui.from + 1,
                ui.to + 1
            ),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 26.0;
        // the dial: drag the sun round
        let dial = Rect::new(x, y, 120.0, 120.0);
        let (cx, cy) = (dial.x + 60.0, dial.y + 60.0);
        f.put(Quad::rect(dial.x, dial.y, dial.w, dial.h, kit::well()).radius(60.0));
        let (lx, ly) = light::towards(angle);
        let (sx, sy) = (cx + lx * 46.0, cy + ly * 46.0);
        for k in 1..8 {
            let (px, py) = (cx + lx * 6.0 * k as f32, cy + ly * 6.0 * k as f32);
            f.put(Quad::rect(px - 1.5, py - 1.5, 3.0, 3.0, alpha(t.ink, 0.25)).radius(1.5));
        }
        f.put(Quad::rect(sx - 9.0, sy - 9.0, 18.0, 18.0, [0.98, 0.78, 0.25, 1.0]).radius(9.0));
        let res = f.interact(id("light/dial"), dial);
        f.name_rect("light/dial", dial);
        if res.held {
            let p = f.pointer();
            let a = (-(p.y - cy)).atan2(p.x - cx).to_degrees();
            let a = light::wrap(a.round());
            if (a - angle).abs() >= 1.0 {
                acts.push(format!("{ANGLE}{a}"));
            }
            ui.dragging = true;
        } else {
            ui.dragging = false;
        }
        // the ball as it will be shaded
        let ball = Rect::new(x + 136.0, y + 12.0, BALL as f32, BALL as f32);
        let px = light::preview(BALL, angle, ui.depth, ui.highlights, (shadow_tone, light_tone));
        f.picture(
            "light/ball",
            BALL,
            BALL,
            &px,
            ball,
        );
        // the angle, nudged
        let nx = x + 250.0;
        put(f, "Light from", 12.0, kit::subtle(), 600, nx, y + 10.0);
        put(f, &format!("{angle:.0}°"), 20.0, t.ink, 800, nx, y + 28.0);
        if kit::pill(
            f,
            "light/left",
            Rect::new(nx, y + 64.0, 52.0, 30.0),
            "+15°",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{ANGLE}{}", angle + 15.0));
        }
        if kit::pill(
            f,
            "light/right",
            Rect::new(nx + 58.0, y + 64.0, 52.0, 30.0),
            "−15°",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{ANGLE}{}", angle - 15.0));
        }
        y += 132.0;
        // the keys
        put(f, "Keys", 13.0, t.ink, 700, x, y + 7.0);
        let mut kx = x + 52.0;
        if ui.keys.is_empty() {
            put(
                f,
                "None: one light for all of it.",
                12.0,
                kit::subtle(),
                500,
                kx,
                y + 8.0,
            );
        }
        for (i, (kf, ka)) in ui.keys.iter().enumerate().take(4) {
            let label = format!("f{} · {ka:.0}° ×", kf + 1);
            let bw = kit::pill_width(f, &label).max(70.0);
            if kit::pill(
                f,
                &format!("light/unkey/{i}"),
                Rect::new(kx, y, bw, 30.0),
                &label,
                if *kf == frame {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!("{PREFIX}unkey {kf}"));
            }
            kx += bw + 4.0;
        }
        if ui.keys.len() > 4 {
            put(
                f,
                &format!("+{}", ui.keys.len() - 4),
                12.0,
                kit::subtle(),
                600,
                kx,
                y + 8.0,
            );
        }
        y += 38.0;
        if kit::pill(
            f,
            "light/key",
            Rect::new(x, y, 170.0, 30.0),
            &format!("Key it on frame {}", frame + 1),
            Kind::Secondary,
            true,
        ) {
            acts.push(KEY.into());
        }
        put(
            f,
            "Keys swing the light over the cut.",
            11.0,
            kit::subtle(),
            500,
            x + 180.0,
            y + 8.0,
        );
        y += 42.0;
        // how deep, and highlights
        put(f, "Shadow depth", 13.0, t.ink, 700, x, y + 7.0);
        if kit::pill(
            f,
            "light/shallower",
            Rect::new(x + 120.0, y, 30.0, 30.0),
            "−",
            Kind::Secondary,
            ui.depth > 0.06,
        ) {
            acts.push(format!("{PREFIX}depth {}", ui.depth - 0.05));
        }
        put(
            f,
            &format!("{:.0} %", ui.depth * 100.0),
            12.0,
            t.ink,
            700,
            x + 158.0,
            y + 8.0,
        );
        if kit::pill(
            f,
            "light/deeper",
            Rect::new(x + 200.0, y, 30.0, 30.0),
            "+",
            Kind::Secondary,
            ui.depth < 0.89,
        ) {
            acts.push(format!("{PREFIX}depth {}", ui.depth + 0.05));
        }
        put(f, "Highlights", 13.0, t.ink, 700, x + 252.0, y + 7.0);
        let mut on = ui.highlights;
        if kit::switch(
            f,
            "light/highlights",
            Rect::new(x + iw - 52.0, y + 1.0, 52.0, 28.0),
            &mut on,
        ) {
            acts.push(format!(
                "{PREFIX}highlights {}",
                if on { "on" } else { "off" }
            ));
        }
        y += 42.0;
        put(
            f,
            if ui.note.is_empty() {
                "Apply paints them on the Shadow and Highlight layers (made if missing), replacing what's there on these frames. Each can be painted over. One undo step."
            } else {
                &ui.note
            },
            11.0,
            kit::subtle(),
            500,
            x,
            y,
        );
        let by = r.bottom() - 16.0 - 34.0;
        if kit::pill(
            f,
            "light/apply",
            Rect::new(r.right() - 18.0 - 196.0, by, 100.0, 34.0),
            "Apply",
            Kind::Primary,
            true,
        ) {
            acts.push(APPLY.into());
        }
        if kit::pill(
            f,
            "light/close",
            Rect::new(r.right() - 18.0 - 90.0, by, 90.0, 34.0),
            "Close",
            Kind::Secondary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
    });
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    if let Some(l) = s.light.as_mut() {
        l.dragging = ui.dragging;
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
