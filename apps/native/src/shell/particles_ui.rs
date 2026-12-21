//! The Particles window (S19-T09): a preset (rain, snow, sparks, dust, smoke), where they
//! come from, a playing preview, what each looks like and what it does on meeting a line on
//! its left; on its right the sliders (amount, speed, direction, spread, gravity, wind,
//! turbulence, lifetime, size and opacity from birth to death), the colours, how many
//! frames, a warm start, Another take and Make.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::particles::{CLOSE, Collide, From, Look, MAKE, PREFIX, PRESETS};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 840.0;
/// Its height: the sliders (and the point's two when it comes from a point), the colours,
/// the frames and the buttons.
fn height(point: bool) -> f32 {
    // (the tabs, then the longer tab's sliders two a row: how they move)
    let moving = SLIDERS.len() - LOOK_KEYS.len() + if point { 2 } else { 0 };
    16.0 + 80.0 + moving.div_ceil(2) as f32 * ROW + 4.0 + 42.0 + 42.0 + 22.0 + 50.0
}

/// A slider's room: its name and value over it, and the gap under it.
const ROW: f32 = 66.0;

/// The sliders on the Look tab (the rest are on Movement).
const LOOK_KEYS: [&str; 4] = ["size-start", "size-end", "opacity-start", "opacity-end"];

/// The tabs: how they move, how they look.
const PARTICLE_TABS: [(&str, &str); 2] = [
    ("M4 16c4-6 8 2 14-8 M15 5h4v4", "Movement"),
    (
        "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M9 10h.01 M15 14h.01",
        "Look",
    ),
];

/// The sliders: setting key, label, range, and how the value shows.
type Shown = fn(f32) -> String;
const SLIDERS: [(&str, &str, f32, f32, Shown); 12] = [
    ("rate", "Amount", 0.0, 1000.0, |v| {
        format!("{v:.0} a second")
    }),
    ("speed", "Speed", 0.0, 1500.0, |v| format!("{v:.0} px/s")),
    ("direction", "Direction", -180.0, 180.0, |v| {
        format!("{v:.0}°")
    }),
    ("spread", "Spread", 0.0, 180.0, |v| format!("± {v:.0}°")),
    ("gravity", "Gravity", -500.0, 1000.0, |v| format!("{v:.0}")),
    ("wind", "Wind", -300.0, 300.0, |v| format!("{v:.0}")),
    ("turbulence", "Turbulence", 0.0, 200.0, |v| {
        format!("{v:.0}")
    }),
    ("life", "Lifetime", 0.1, 20.0, |v| format!("{v:.1} s")),
    ("size-start", "Size at birth", 0.5, 100.0, |v| {
        format!("{v:.1} px")
    }),
    ("size-end", "Size at the end", 0.5, 100.0, |v| {
        format!("{v:.1} px")
    }),
    ("opacity-start", "Opacity at birth", 0.0, 1.0, |v| {
        format!("{:.0}%", v * 100.0)
    }),
    ("opacity-end", "Opacity at the end", 0.0, 1.0, |v| {
        format!("{:.0}%", v * 100.0)
    }),
];

fn value(set: &crate::shell::engine::particles::Settings, key: &str) -> f32 {
    match key {
        "rate" => set.rate,
        "speed" => set.speed,
        "direction" => set.direction,
        "spread" => set.spread,
        "gravity" => set.gravity,
        "wind" => set.wind,
        "turbulence" => set.turbulence,
        "life" => set.life,
        "size-start" => set.size.0,
        "size-end" => set.size.1,
        "opacity-start" => set.opacity.0,
        "opacity-end" => set.opacity.1,
        _ => 0.0,
    }
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.particles.clone() else {
        return;
    };
    let set = ui.set.clone();
    let w = W.min(canvas.w - 16.0);
    let h = height(set.from == From::Point);
    // (over the canvas's bottom; on a short canvas, from its top down, over the timeline)
    // (what the card's rows take, as laid out below: all but the old title and buttons)
    let body_h = h - 94.0;
    let h = kit::card_h(f, "window/Particles", h + 40.0);
    let card_r = Rect::new(
        canvas.x + (canvas.w - w) / 2.0,
        kit::card_y(f, canvas, h, 8.0),
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let card_closed = kit::card(f, "window/Particles", card_r, "Particles", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let body = f.alloc(iw, body_h);
        // (the layout's own frame, as it was before the card took its title and buttons: its
        // sums from its edges stand; its first line lands at the body's top)
        let mut y = body.y - 28.0;
        let r = Rect::new(
            body.x - 18.0,
            y - 16.0,
            iw + 36.0,
            body.bottom() + 50.0 - (y - 16.0),
        );
        let x = r.x + 18.0;
        let col = (r.w - 54.0) / 2.0;
        let x2 = x + col + 18.0;
        let put = |f: &mut Frame,
                   text: &str,
                   size: f32,
                   c: [f32; 4],
                   wt: u16,
                   x: f32,
                   y: f32,
                   mw: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(mw));
            f.put_text(&l, x, y);
        };
        put(
            f,
            "Made on a new layer, a drawing a frame from the playhead",
            12.0,
            kit::subtle(),
            600,
            x,
            y + 28.0,
            col,
        );
        y += 52.0;
        // ---- the left: preset, where from, preview, look, lines ----
        let names: Vec<&str> = PRESETS.iter().map(|p| p.1).collect();
        let mut pi = PRESETS
            .iter()
            .position(|p| p.0 == set.preset)
            .unwrap_or(usize::MAX);
        if kit::choices(
            f,
            "particles/preset",
            Rect::new(x, y, col, 34.0),
            &names,
            &mut pi,
        ) && pi < PRESETS.len()
        {
            acts.push(format!("{PREFIX}preset {}", PRESETS[pi].0));
        }
        y += 42.0;
        put(f, "Comes from", 12.0, kit::subtle(), 700, x, y, col);
        y += 22.0;
        let froms: Vec<&str> = From::ALL.iter().map(|v| v.2).collect();
        let mut fi = From::ALL.iter().position(|v| v.0 == set.from).unwrap_or(0);
        if kit::choices(
            f,
            "particles/from",
            Rect::new(x, y, col, 34.0),
            &froms,
            &mut fi,
        ) {
            acts.push(format!("{PREFIX}from {}", From::ALL[fi].1));
        }
        y += 42.0;
        // the preview: its frames played over and over, on a mid grey (snow and soot both show)
        // (room left for the look and the lines' rows under it)
        let well = Rect::new(
            x,
            y,
            col,
            (r.bottom() - 16.0 - 42.0 - 22.0 - 34.0 - 10.0 - y).max(90.0),
        );
        f.put(Quad::rect(well.x, well.y, well.w, well.h, [0.36, 0.38, 0.42, 1.0]).radius(12.0));
        let (pw, ph) = ui.preview_size;
        if !ui.preview.is_empty() && pw > 0 && ph > 0 {
            let k = (well.w / pw as f32).min(well.h / ph as f32);
            let (dw, dh) = (pw as f32 * k, ph as f32 * k);
            let pic = Rect::new(
                well.x + (well.w - dw) / 2.0,
                well.y + (well.h - dh) / 2.0,
                dw,
                dh,
            );
            let fps = s.fps.max(1) as f32;
            let i = ui.started.map_or(0, |at| {
                ((at.elapsed().as_secs_f32() * fps) as usize) % ui.preview.len()
            });
            f.put(Quad::rect(pic.x, pic.y, pic.w, pic.h, alpha(t.ink, 0.12)));
            f.picture("particles/preview", pw, ph, &ui.preview[i], pic);
            f.name_rect("particles/preview", pic);
            f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(30));
        } else {
            let l = f.lay_out(
                if ui.note.is_empty() {
                    "Nothing to show yet."
                } else {
                    &ui.note
                },
                &Style::body(13.0, [1.0, 1.0, 1.0, 0.9]).weight(600),
                Some(well.w - 32.0),
            );
            f.put_text(&l, well.x + 16.0, well.y + (well.h - l.height) / 2.0);
        }
        y = well.bottom() + 10.0;
        let looks: Vec<&str> = Look::ALL.iter().map(|v| v.2).collect();
        let mut li = Look::ALL.iter().position(|v| v.0 == set.look).unwrap_or(0);
        if kit::choices(
            f,
            "particles/look",
            Rect::new(x, y, col, 34.0),
            &looks,
            &mut li,
        ) {
            acts.push(format!("{PREFIX}look {}", Look::ALL[li].1));
        }
        y += 42.0;
        put(
            f,
            "Meeting a line on the layer you picked",
            12.0,
            kit::subtle(),
            700,
            x,
            y,
            col,
        );
        y += 22.0;
        let cols: Vec<&str> = Collide::ALL.iter().map(|v| v.2).collect();
        let mut ci = Collide::ALL
            .iter()
            .position(|v| v.0 == set.collide)
            .unwrap_or(0);
        if kit::choices(
            f,
            "particles/collide",
            Rect::new(x, y, col, 34.0),
            &cols,
            &mut ci,
        ) {
            acts.push(format!("{PREFIX}collide {}", Collide::ALL[ci].1));
        }
        // ---- the right: how they move, or how they look (tabs), sliders two a row ----
        let mut y = r.y + 16.0;
        let mut ptab = f.value("particles/tab", 0.0) as usize;
        if kit::icon_choices(
            f,
            "particles/tabs",
            Rect::new(x2, y, col, 64.0),
            &PARTICLE_TABS,
            &mut ptab,
        ) {
            f.set_value("particles/tab", ptab as f32);
        }
        y += 64.0 + 16.0;
        let mut items: Vec<(String, String, f32, f32, f32, String)> = SLIDERS
            .iter()
            .filter(|(key, ..)| LOOK_KEYS.contains(key) == (ptab == 1))
            .map(|(key, label, lo, hi, shown)| {
                let v = value(&set, key);
                (key.to_string(), label.to_string(), *lo, *hi, v, shown(v))
            })
            .collect();
        // (where the point is, for A point: with how they move)
        if ptab == 0 && set.from == From::Point {
            items.push((
                "x".into(),
                "Point across".into(),
                0.0,
                1.0,
                set.point.0,
                format!("{:.0}%", set.point.0 * 100.0),
            ));
            items.push((
                "y".into(),
                "Point down".into(),
                0.0,
                1.0,
                set.point.1,
                format!("{:.0}%", set.point.1 * 100.0),
            ));
        }
        let cw = (col - 24.0) / 2.0;
        for (k, (key, label, lo, hi, v0, shown)) in items.iter().enumerate() {
            let cx = x2 + (k % 2) as f32 * (cw + 24.0);
            let cy = y + (k / 2) as f32 * ROW;
            put(f, label, 13.0, t.label, 600, cx, cy, cw - 70.0);
            let vl = f.lay_out(shown, &Style::body(13.0, kit::subtle()).weight(600), None);
            f.put_text(&vl, cx + cw - vl.width, cy);
            let mut v = *v0;
            let mut changed = false;
            f.row_in(Rect::new(cx, cy + 22.0, cw, 28.0), 0.0, |f| {
                changed = f
                    .slider(&format!("particles/{key}"), &mut v, *lo, *hi, cw)
                    .changed;
            });
            if changed && (v - v0).abs() > 1e-4 {
                acts.push(format!("{PREFIX}set {key} {v}"));
            }
        }
        y += items.len().div_ceil(2) as f32 * ROW + 4.0;
        // the colours: birth and end, each from the colour you paint with
        let swatch = |f: &mut Frame, c: [f32; 3], x: f32, y: f32| {
            f.put(
                Quad::rect(x, y, 26.0, 26.0, [c[0], c[1], c[2], 1.0])
                    .radius(13.0)
                    .border(1.0, t.line),
            );
        };
        if ptab == 1 {
            swatch(f, set.colour.0, x2, y + 4.0);
            if kit::pill(
                f,
                "particles/colour-start",
                Rect::new(x2 + 32.0, y, (col - 76.0) / 2.0, 34.0),
                "Birth: my colour",
                Kind::Ghost,
                true,
            ) {
                acts.push(format!("{PREFIX}colour start"));
            }
            let ex = x2 + 38.0 + (col - 76.0) / 2.0;
            swatch(f, set.colour.1, ex, y + 4.0);
            if kit::pill(
                f,
                "particles/colour-end",
                Rect::new(ex + 32.0, y, (col - 76.0) / 2.0, 34.0),
                "End: my colour",
                Kind::Ghost,
                true,
            ) {
                acts.push(format!("{PREFIX}colour end"));
            }
        }
        y += 42.0;
        // how many frames, a warm start
        let fr = format!("{} frames", set.frames);
        put(f, "Frames", 13.0, t.ink, 700, x2, y + 8.0, 80.0);
        for (i, (lbl, d)) in [("−", -12i32), ("+", 12)].iter().enumerate() {
            let next = (set.frames as i32 + d).max(1);
            if kit::pill(
                f,
                &format!("particles/frames-{}", if i == 0 { "less" } else { "more" }),
                Rect::new(x2 + 80.0 + i as f32 * 120.0, y, 30.0, 32.0),
                lbl,
                Kind::Secondary,
                next as u32 != set.frames,
            ) {
                acts.push(format!("{PREFIX}set frames {next}"));
            }
        }
        put(f, &fr, 12.0, t.ink, 700, x2 + 118.0, y + 9.0, 80.0);
        let mut warm = set.warm;
        put(
            f,
            "Warm start",
            13.0,
            t.ink,
            700,
            x2 + 250.0,
            y + 8.0,
            100.0,
        );
        if kit::switch(
            f,
            "particles/warm",
            Rect::new(x2 + 340.0, y, 60.0, 32.0),
            &mut warm,
        ) {
            acts.push(format!("{PREFIX}warm {}", if warm { "on" } else { "off" }));
        }
        // the note, then the buttons along the bottom
        if !ui.note.is_empty() && !ui.preview.is_empty() {
            put(
                f,
                &ui.note,
                12.0,
                kit::subtle(),
                600,
                x2,
                r.bottom() - 16.0 - 34.0 - 22.0,
                col,
            );
        }
        let ready = !ui.preview.is_empty();
        match kit::footer(
            f,
            &[
                ("particles/close", "Close", Kind::Secondary),
                ("particles/take", "Another take", Kind::Secondary),
                (
                    "particles/make",
                    "Make",
                    if ready {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(1) => acts.push(format!("{PREFIX}take")),
            Some(_) if ready => acts.push(MAKE.into()),
            _ => {}
        }
    });
    if card_closed {
        acts.push(CLOSE.into());
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
