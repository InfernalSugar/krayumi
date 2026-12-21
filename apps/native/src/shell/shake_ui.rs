//! The Camera shake card (S23-T25): a preset (impact, rumble, handheld, earthquake), its
//! strength, speed and fall-off, where it starts and how long it lasts, Apply; then the
//! cut's shake keys as a graph (sideways in coral, up and down in blue, the frame on show),
//! one picked by clicking it, moved by hand a pixel at a time, or deleted.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::frames::cuts;
use crate::shell::engine::shake::{APPLY, CLOSE, NUDGE, PREFIX, PRESETS, preset};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 470.0;
const H: f32 = 590.0;
/// The speeds offered (× the preset's own).
const SPEEDS: [f32; 8] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0];

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.shake.clone() else {
        return;
    };
    let keys = s.cuts.open_cut().shake.clone();
    let cut_name = s.cuts.open_cut().name.clone();
    let frames = s.frames.max(1);
    // (bottom left of the canvas; on a short canvas, from its top down, over the timeline)
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, H, 16.0),
        W,
        H,
    );
    let mut acts: Vec<String> = Vec::new();
    let picked = ui
        .key
        .filter(|i| *i < keys.len())
        .or_else(|| keys.iter().position(|k| k.frame == s.frame));
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Camera shake", r);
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
        kit::card_title(f, "Camera shake", x, y);
        y += 28.0;
        put(
            f,
            &format!("{cut_name}: the shake goes on its camera as keys, one a frame."),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 24.0;
        // the presets
        let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
        let mut pi = PRESETS.iter().position(|p| p.id == ui.preset).unwrap_or(0);
        if kit::choices(
            f,
            "shake/preset",
            Rect::new(x, y, iw, 34.0),
            &names,
            &mut pi,
        ) {
            acts.push(format!("{PREFIX}preset {}", PRESETS[pi].id));
        }
        y += 40.0;
        put(f, preset(ui.preset).about, 11.0, kit::subtle(), 500, x, y);
        y += 22.0;
        // a row: its name, − value +
        let stepper = |f: &mut Frame,
                       y: f32,
                       key: &str,
                       label: &str,
                       value: String,
                       less: Option<String>,
                       more: Option<String>|
         -> Option<String> {
            let mut out = None;
            put(f, label, 13.0, t.ink, 700, x, y + 8.0);
            if kit::pill(
                f,
                &format!("shake/{key}-less"),
                Rect::new(x + 150.0, y, 30.0, 32.0),
                "−",
                Kind::Secondary,
                less.is_some(),
            ) {
                out = less.clone();
            }
            put(f, &value, 12.0, t.ink, 700, x + 190.0, y + 9.0);
            if kit::pill(
                f,
                &format!("shake/{key}-more"),
                Rect::new(x + 300.0, y, 30.0, 32.0),
                "+",
                Kind::Secondary,
                more.is_some(),
            ) {
                out = more.clone();
            }
            out
        };
        if let Some(a) = stepper(
            f,
            y,
            "strength",
            "Strength",
            format!("{}", ui.strength),
            (ui.strength > 0)
                .then(|| format!("{PREFIX}strength {}", ui.strength.saturating_sub(5))),
            (ui.strength < 100).then(|| format!("{PREFIX}strength {}", (ui.strength + 5).min(100))),
        ) {
            acts.push(a);
        }
        y += 38.0;
        let si = SPEEDS
            .iter()
            .position(|v| (*v - ui.speed).abs() < 1e-3)
            .unwrap_or(3);
        if let Some(a) = stepper(
            f,
            y,
            "speed",
            "Speed",
            format!("× {}", ui.speed),
            (si > 0).then(|| format!("{PREFIX}speed {}", SPEEDS[si - 1])),
            (si + 1 < SPEEDS.len()).then(|| format!("{PREFIX}speed {}", SPEEDS[si + 1])),
        ) {
            acts.push(a);
        }
        y += 38.0;
        let fo = (ui.falloff * 10.0).round() as i32;
        if let Some(a) = stepper(
            f,
            y,
            "falloff",
            "Fall-off",
            match fo {
                0 => "None: keeps going".to_string(),
                10 => "Dies away".to_string(),
                n => format!("{} %", n * 10),
            },
            (fo > 0).then(|| format!("{PREFIX}falloff {}", (fo - 1) as f32 / 10.0)),
            (fo < 10).then(|| format!("{PREFIX}falloff {}", (fo + 1) as f32 / 10.0)),
        ) {
            acts.push(a);
        }
        y += 38.0;
        if let Some(a) = stepper(
            f,
            y,
            "start",
            "Starts on",
            format!("frame {}", ui.start + 1),
            (ui.start > 0).then(|| format!("{PREFIX}start {}", ui.start - 1)),
            (ui.start + 1 < frames).then(|| format!("{PREFIX}start {}", ui.start + 1)),
        ) {
            acts.push(a);
        }
        if kit::pill(
            f,
            "shake/start-here",
            Rect::new(x + 340.0, y, 94.0, 32.0),
            "This frame",
            Kind::Ghost,
            ui.start != s.frame,
        ) {
            acts.push(format!("{PREFIX}start {}", s.frame));
        }
        y += 38.0;
        let step = if ui.len >= 24 { 4 } else { 1 };
        if let Some(a) = stepper(
            f,
            y,
            "length",
            "Lasts",
            format!("{} frames", ui.len),
            (ui.len > 1).then(|| format!("{PREFIX}length {}", ui.len.saturating_sub(step).max(1))),
            Some(format!("{PREFIX}length {}", ui.len + step)),
        ) {
            acts.push(a);
        }
        y += 40.0;
        put(
            f,
            "Zoom in so the edges never show",
            12.0,
            t.ink,
            600,
            x,
            y + 6.0,
        );
        let mut fit = ui.fit;
        if kit::switch(
            f,
            "shake/fit",
            Rect::new(x + iw - 52.0, y, 52.0, 28.0),
            &mut fit,
        ) {
            acts.push(format!("{PREFIX}fit {}", if fit { "on" } else { "off" }));
        }
        y += 36.0;
        if kit::pill(
            f,
            "shake/take",
            Rect::new(x, y, 130.0, 34.0),
            "Another take",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{PREFIX}take"));
        }
        if kit::pill(
            f,
            "shake/apply",
            Rect::new(x + 140.0, y, 96.0, 34.0),
            "Apply",
            Kind::Primary,
            true,
        ) {
            acts.push(APPLY.into());
        }
        y += 44.0;
        // the keys: a graph over the cut's frames
        put(
            f,
            &if keys.is_empty() {
                "No shake keys on this cut yet.".to_string()
            } else {
                format!("{} keys · click one to move it by hand", keys.len())
            },
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 20.0;
        let gr = Rect::new(x, y, iw, 64.0);
        f.put(Quad::rect(gr.x, gr.y, gr.w, gr.h, kit::well()).radius(10.0));
        let mid = gr.y + gr.h / 2.0;
        f.put(Quad::rect(
            gr.x + 6.0,
            mid,
            gr.w - 12.0,
            1.0,
            alpha(t.ink, 0.2),
        ));
        let reach = keys
            .iter()
            .map(|k| k.x.abs().max(k.y.abs()))
            .fold(1.0, f64::max);
        let fx = |fr: u32| gr.x + 8.0 + (gr.w - 16.0) * fr as f32 / (frames.max(2) - 1) as f32;
        let fy = |v: f64| mid - (v / reach) as f32 * (gr.h / 2.0 - 6.0);
        let blue = [0.36, 0.55, 0.95, 1.0];
        for w in keys.windows(2) {
            f.put(Quad::segment(
                (fx(w[0].frame), fy(w[0].x)),
                (fx(w[1].frame), fy(w[1].x)),
                2.0,
                t.coral,
            ));
            f.put(Quad::segment(
                (fx(w[0].frame), fy(w[0].y)),
                (fx(w[1].frame), fy(w[1].y)),
                2.0,
                blue,
            ));
        }
        // the frame on show
        f.put(Quad::rect(
            fx(s.frame) - 0.5,
            gr.y + 4.0,
            1.0,
            gr.h - 8.0,
            alpha(t.ink, 0.5),
        ));
        for (i, k) in keys.iter().enumerate() {
            let on = picked == Some(i);
            let rad = if on { 5.0 } else { 3.0 };
            let c = if on { t.ink } else { t.coral };
            f.put(
                Quad::rect(fx(k.frame) - rad, fy(k.x) - rad, rad * 2.0, rad * 2.0, c).radius(rad),
            );
        }
        let res = f.interact(id("shake/keys"), gr);
        f.name_rect("shake/keys", gr);
        if res.clicked && !keys.is_empty() {
            let p = f.pointer();
            let near = keys
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    (fx(a.1.frame) - p.x)
                        .abs()
                        .total_cmp(&(fx(b.1.frame) - p.x).abs())
                })
                .map(|(i, _)| i);
            if let Some(i) = near {
                acts.push(format!("{PREFIX}key {i}"));
            }
        }
        y += 72.0;
        // the key picked: moved a pixel at a time
        let (kx, ky, label) = match picked.and_then(|i| keys.get(i)) {
            Some(k) => (k.x, k.y, format!("Frame {}", k.frame + 1)),
            None => {
                let (a, b, _) = cuts::shake_at(&keys, s.frame);
                (a, b, format!("Frame {} (a key is made)", s.frame + 1))
            }
        };
        put(
            f,
            &format!("{label}: {kx:+.0}, {ky:+.0} px"),
            12.0,
            t.ink,
            700,
            x,
            y + 9.0,
        );
        let arrows = [
            ("left", "←", -1, 0),
            ("right", "→", 1, 0),
            ("up", "↑", 0, -1),
            ("down", "↓", 0, 1),
        ];
        for (i, (n, l, dx, dy)) in arrows.iter().enumerate() {
            if kit::pill(
                f,
                &format!("shake/nudge-{n}"),
                Rect::new(x + 210.0 + i as f32 * 34.0, y, 30.0, 32.0),
                l,
                Kind::Secondary,
                true,
            ) {
                acts.push(format!("{NUDGE}{dx} {dy}"));
            }
        }
        if kit::pill(
            f,
            "shake/delete",
            Rect::new(x + 350.0, y, 84.0, 32.0),
            "Delete key",
            Kind::Ghost,
            picked.is_some(),
        ) {
            acts.push(format!("{PREFIX}delete key"));
        }
        if kit::pill(
            f,
            "shake/clear",
            Rect::new(
                r.right() - 18.0 - 210.0,
                r.bottom() - 16.0 - 34.0,
                110.0,
                34.0,
            ),
            "Clear shake",
            Kind::Ghost,
            !keys.is_empty(),
        ) {
            acts.push(format!("{PREFIX}clear"));
        }
        if kit::pill(
            f,
            "shake/close",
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
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
