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

const W: f32 = 460.0;
const H: f32 = 600.0;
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
    let h = kit::card_h(f, "window/Light and shadow", H);
    let r = Rect::new(canvas.x + 16.0, kit::card_y(f, canvas, h, 8.0), W, h);
    let mut acts: Vec<String> = Vec::new();
    let closed = kit::card(f, "window/Light and shadow", r, "Light and shadow", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), None);
            f.put_text(&l, x, y);
        };
        kit::text(
            f,
            &format!(
                "Frames {}–{}: a shadow and a highlight on every flat colour.",
                ui.from + 1,
                ui.to + 1
            ),
            14.0,
            kit::subtle(),
            500,
        );
        // the dial (drag the sun round), the ball as it will be shaded, the angle nudged
        let row = f.alloc(iw, 120.0);
        let (x, y) = (row.x, row.y);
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
        let ball = Rect::new(x + 136.0, y + 12.0, BALL as f32, BALL as f32);
        let px = light::preview(
            BALL,
            angle,
            ui.depth,
            ui.highlights,
            (shadow_tone, light_tone),
        );
        f.picture("light/ball", BALL, BALL, &px, ball);
        let nx = x + 250.0;
        put(f, "Light from", 13.0, kit::subtle(), 600, nx, y + 8.0);
        put(f, &format!("{angle:.0}°"), 22.0, t.ink, 800, nx, y + 28.0);
        let bw = ((row.right() - nx - 8.0) / 2.0).max(52.0);
        if kit::pill(
            f,
            "light/left",
            Rect::new(nx, y + 70.0, bw, 40.0),
            "+15°",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{ANGLE}{}", angle + 15.0));
        }
        if kit::pill(
            f,
            "light/right",
            Rect::new(nx + bw + 8.0, y + 70.0, bw, 40.0),
            "−15°",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{ANGLE}{}", angle - 15.0));
        }
        // the keys
        kit::text(f, "Keys", 14.0, kit::subtle(), 600);
        let kr = f.alloc(iw, 40.0);
        let mut kx = kr.x;
        if ui.keys.is_empty() {
            put(
                f,
                "None: one light for all of it.",
                14.0,
                kit::subtle(),
                500,
                kx,
                kr.y + 11.0,
            );
        }
        for (i, (kf, ka)) in ui.keys.iter().enumerate().take(4) {
            let label = format!("f{} · {ka:.0}° ×", kf + 1);
            let bw = kit::pill_width(f, &label).max(70.0);
            if kit::pill(
                f,
                &format!("light/unkey/{i}"),
                Rect::new(kx, kr.y, bw, 40.0),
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
            kx += bw + 6.0;
        }
        if ui.keys.len() > 4 {
            put(
                f,
                &format!("+{}", ui.keys.len() - 4),
                13.0,
                kit::subtle(),
                600,
                kx,
                kr.y + 12.0,
            );
        }
        let kb = f.alloc(iw, 40.0);
        let label = format!("Key it on frame {}", frame + 1);
        let kw = kit::pill_width(f, &label);
        if kit::pill(
            f,
            "light/key",
            Rect::new(kb.x, kb.y, kw, 40.0),
            &label,
            Kind::Secondary,
            true,
        ) {
            acts.push(KEY.into());
        }
        put(
            f,
            "Keys swing the light over the cut.",
            13.0,
            kit::subtle(),
            500,
            kb.x + kw + 12.0,
            kb.y + 12.0,
        );
        // how deep
        let dr = f.alloc(iw, 40.0);
        put(
            f,
            "Shadow depth",
            14.0,
            kit::subtle(),
            600,
            dr.x,
            dr.y + 11.0,
        );
        let sx0 = dr.right() - 40.0 - 70.0 - 40.0;
        if kit::pill(
            f,
            "light/shallower",
            Rect::new(sx0, dr.y, 40.0, 40.0),
            "−",
            Kind::Secondary,
            ui.depth > 0.06,
        ) {
            acts.push(format!("{PREFIX}depth {}", ui.depth - 0.05));
        }
        let dl = f.lay_out(
            &format!("{:.0} %", ui.depth * 100.0),
            &Style::body(14.0, t.ink).weight(700),
            None,
        );
        f.put_text(&dl, sx0 + 40.0 + (70.0 - dl.width) / 2.0, dr.y + 11.0);
        if kit::pill(
            f,
            "light/deeper",
            Rect::new(dr.right() - 40.0, dr.y, 40.0, 40.0),
            "+",
            Kind::Secondary,
            ui.depth < 0.89,
        ) {
            acts.push(format!("{PREFIX}depth {}", ui.depth + 0.05));
        }
        let mut on = ui.highlights;
        if f.toggle_hint("light/highlights", "Highlights", "", &mut on)
            .changed
        {
            acts.push(format!(
                "{PREFIX}highlights {}",
                if on { "on" } else { "off" }
            ));
        }
        kit::text(
            f,
            if ui.note.is_empty() {
                "Apply paints them on the Shadow and Highlight layers (made if missing), replacing what's there on these frames. Each can be painted over. One undo step."
            } else {
                &ui.note
            },
            13.0,
            kit::subtle(),
            500,
        );
        match kit::footer(
            f,
            &[
                ("light/close", "Close", Kind::Secondary),
                ("light/apply", "Apply", Kind::Primary),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(_) => acts.push(APPLY.into()),
            None => {}
        }
    });
    if closed {
        acts.push(CLOSE.into());
    }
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
