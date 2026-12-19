//! The Finishing card (S9-T04): a cut's look (ready-made looks, glow, grain, a vignette),
//! its colour (a gradient over the picture, a soft background, a light on the cels) and the
//! layers' roles (background, cel, effect), with a preview of the frame on show finished.
//! The Grade tab (S15-T12): brightness, contrast, saturation, cool – warm, green – magenta,
//! hue and a gradient map over the whole cut; Copy and Paste carry a finish to another cut.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::finish::{self, CLOSE, GRADES, LOOK, MODES, PASTE, PREFIX, ROLE, ROLES};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 520.0;
const H: f32 = 680.0;
/// The colours offered for the gradient and the light.
pub const SWATCHES: [&str; 10] = [
    "#ffffff", "#fff1c9", "#ffc58a", "#ff9a4d", "#ff5c7a", "#c9b8ff", "#8fa8ff", "#5a2d82",
    "#3b4f8f", "#1b2a5e",
];
const TABS: [(&str, &str); 4] = [
    ("M12 3l2.5 6 6 2.5-6 2.5-2.5 6-2.5-6-6-2.5 6-2.5z", "Look"),
    ("M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z", "Colour"),
    ("M4 19v-9 M9 19V5 M14 19v-6 M19 19V8", "Grade"),
    ("M12 4l9 4-9 4-9-4z M3 13l9 4 9-4", "Layers"),
];

fn rgba(hex: &str) -> [f32; 4] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [
        ((v >> 16) & 255) as f32 / 255.0,
        ((v >> 8) & 255) as f32 / 255.0,
        (v & 255) as f32 / 255.0,
        1.0,
    ]
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.finish_ui.clone() else {
        return;
    };
    let cut = (s.cuts.scene, s.cuts.cut);
    let fin = finish::finish_of(s, cut).cloned().unwrap_or_default();
    let cut_name = s.cuts.open_cut().name.clone();
    // (bottom right of the canvas; on a short canvas, from its top down)
    let r = Rect::new(
        (canvas.right() - W - 16.0).max(canvas.x + 8.0),
        (canvas.bottom() - H - 16.0).max(canvas.y + 8.0),
        W,
        H,
    );
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Finishing", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let x = r.x + 18.0;
        let iw = r.w - 36.0;
        let mut y = r.y + 16.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
        };
        put(f, "Finishing", 22.0, t.ink, 800, x, y);
        y += 28.0;
        put(
            f,
            &format!("{cut_name}: how it looks when it plays and is exported."),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 22.0;
        let mut tab = ui.tab.min(3);
        if kit::icon_choices(f, "finish/tab", Rect::new(x, y, iw, 74.0), &TABS, &mut tab) {
            acts.push(format!("{PREFIX}tab {tab}"));
        }
        y += 82.0;
        // the preview (the frame on show, finished)
        // (smaller on the Grade tab: its sliders need the room)
        let pic_h = if tab == 2 { 110.0 } else { 190.0 };
        if tab < 3 {
            let pr = Rect::new(x, y, iw, pic_h);
            f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, kit::well()).radius(12.0));
            match &ui.preview {
                Some((sig, pw, ph, px)) => {
                    let k = (pr.w / *pw as f32).min(pr.h / *ph as f32);
                    let (dw, dh) = (*pw as f32 * k, *ph as f32 * k);
                    f.picture(
                        &format!("finish/preview/{sig}"),
                        *pw,
                        *ph,
                        px,
                        Rect::new(pr.x + (pr.w - dw) / 2.0, pr.y + (pr.h - dh) / 2.0, dw, dh),
                    );
                }
                None => put(
                    f,
                    "Making the preview…",
                    12.0,
                    kit::subtle(),
                    600,
                    pr.x + 12.0,
                    pr.y + 12.0,
                ),
            }
            f.name_rect("finish/preview", pr);
            y += pic_h + 8.0;
        }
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
                &format!("finish/{key}-less"),
                Rect::new(x + 170.0, y, 30.0, 30.0),
                "−",
                Kind::Secondary,
                less.is_some(),
            ) {
                out = less.clone();
            }
            put(f, &value, 12.0, t.ink, 700, x + 210.0, y + 8.0);
            if kit::pill(
                f,
                &format!("finish/{key}-more"),
                Rect::new(x + 320.0, y, 30.0, 30.0),
                "+",
                Kind::Secondary,
                more.is_some(),
            ) {
                out = more.clone();
            }
            out
        };
        // 0–1 in tenths
        let tenths = |f: &mut Frame, y: f32, key: &str, word: &str, label: &str, v: f32| {
            let n = (v * 10.0).round() as i32;
            stepper(
                f,
                y,
                key,
                label,
                if n == 0 {
                    "Off".to_string()
                } else {
                    format!("{} %", n * 10)
                },
                (n > 0).then(|| format!("{PREFIX}{word} {}", (n - 1) as f32 / 10.0)),
                (n < 10).then(|| format!("{PREFIX}{word} {}", (n + 1) as f32 / 10.0)),
            )
        };
        let swatches = |f: &mut Frame, y: f32, key: &str, word: &str, on: &str| -> Option<String> {
            let mut out = None;
            for (i, c) in SWATCHES.iter().enumerate() {
                let sr = Rect::new(x + 170.0 + i as f32 * 30.0, y + 2.0, 26.0, 26.0);
                f.put(Quad::rect(sr.x, sr.y, sr.w, sr.h, rgba(c)).radius(13.0).border(
                    if *c == on { 3.0 } else { 1.0 },
                    if *c == on { t.coral } else { t.line },
                ));
                let id = format!("finish/{key}/{i}");
                if f.interact(krayumi_ui::ui::id(&id), sr).clicked {
                    out = Some(format!("{PREFIX}{word} {c}"));
                }
                f.name_rect(&id, sr);
            }
            out
        };
        match tab {
            0 => {
                // the ready-made looks
                put(f, "Looks", 13.0, t.ink, 700, x, y + 8.0);
                let mut lx = x + 70.0;
                for (id, name, _, _) in finish::looks() {
                    let bw = kit::pill_width(f, name).min(150.0);
                    if lx + bw > r.right() - 18.0 {
                        break;
                    }
                    if kit::pill(
                        f,
                        &format!("finish/look-{id}"),
                        Rect::new(lx, y, bw, 32.0),
                        name,
                        Kind::Secondary,
                        true,
                    ) {
                        acts.push(format!("{LOOK}{id}"));
                    }
                    lx += bw + 6.0;
                }
                y += 42.0;
                if let Some(a) = tenths(f, y, "glow", "glow", "Glow", fin.glow) {
                    acts.push(a);
                }
                y += 36.0;
                let gs = fin.glow_size.round() as i32;
                if let Some(a) = stepper(
                    f,
                    y,
                    "glow-size",
                    "Glow spreads",
                    format!("{gs} px"),
                    (gs > 4).then(|| format!("{PREFIX}glow-size {}", (gs - 4).max(4))),
                    (gs < 256).then(|| format!("{PREFIX}glow-size {}", gs + 4)),
                ) {
                    acts.push(a);
                }
                y += 36.0;
                let mut bright = fin.glow_from == "bright";
                put(
                    f,
                    "Glow the brightest parts (not the effect layers)",
                    12.0,
                    t.ink,
                    600,
                    x,
                    y + 6.0,
                );
                if kit::switch(f, "finish/glow-from", Rect::new(x + iw - 52.0, y, 52.0, 28.0), &mut bright) {
                    acts.push(format!(
                        "{PREFIX}glow-from {}",
                        if bright { "bright" } else { "effects" }
                    ));
                }
                y += 36.0;
                if let Some(a) = tenths(f, y, "grain", "grain", "Film grain", fin.grain) {
                    acts.push(a);
                }
                y += 36.0;
                if let Some(a) = tenths(f, y, "vignette", "vignette", "Vignette", fin.vignette) {
                    acts.push(a);
                }
            }
            1 => {
                if let Some(a) = tenths(f, y, "gradient", "gradient", "Gradient", fin.gradient) {
                    acts.push(a);
                }
                y += 34.0;
                put(f, "Top", 12.0, t.ink, 600, x + 20.0, y + 8.0);
                if let Some(a) = swatches(f, y, "top", "top", &fin.gradient_top) {
                    acts.push(a);
                }
                y += 32.0;
                put(f, "Bottom", 12.0, t.ink, 600, x + 20.0, y + 8.0);
                if let Some(a) = swatches(f, y, "bottom", "bottom", &fin.gradient_bottom) {
                    acts.push(a);
                }
                y += 34.0;
                let names: Vec<&str> = MODES.iter().map(|m| m.1).collect();
                let mut mi = MODES
                    .iter()
                    .position(|m| m.0 == fin.gradient_mode)
                    .unwrap_or(0);
                if kit::choices(f, "finish/mode", Rect::new(x, y, iw, 32.0), &names, &mut mi) {
                    acts.push(format!("{PREFIX}mode {}", MODES[mi].0));
                }
                y += 42.0;
                let br = fin.background_blur.round() as i32;
                if let Some(a) = stepper(
                    f,
                    y,
                    "blur",
                    "Soft background",
                    if br == 0 {
                        "Off".to_string()
                    } else {
                        format!("{br} px")
                    },
                    (br > 0).then(|| format!("{PREFIX}blur {}", (br - 2).max(0))),
                    (br < 64).then(|| format!("{PREFIX}blur {}", br + 2)),
                ) {
                    acts.push(a);
                }
                y += 36.0;
                if let Some(a) = tenths(f, y, "light", "light", "Light on the cels", fin.cel_light_amount) {
                    acts.push(a);
                }
                y += 34.0;
                put(f, "Its colour", 12.0, t.ink, 600, x + 20.0, y + 8.0);
                if let Some(a) = swatches(f, y, "light-colour", "light-colour", &fin.cel_light) {
                    acts.push(a);
                }
            }
            2 => {
                // the grade: each a step at a time, from − to +
                for (word, label, lo, hi, step) in GRADES {
                    let v = match word {
                        "brightness" => fin.brightness,
                        "contrast" => fin.contrast,
                        "saturation" => fin.saturation,
                        "warmth" => fin.warmth,
                        "tint" => fin.tint,
                        _ => fin.hue,
                    };
                    let n = (v / step).round() as i32;
                    let shown = if n == 0 {
                        "0".to_string()
                    } else if word == "hue" {
                        format!("{:+}°", v.round() as i32)
                    } else {
                        format!("{:+} %", n * 10)
                    };
                    let at = |k: i32| format!("{PREFIX}{word} {}", k as f32 * step);
                    if let Some(a) = stepper(
                        f,
                        y,
                        word,
                        label,
                        shown,
                        ((n - 1) as f32 * step >= lo - 1e-3).then(|| at(n - 1)),
                        ((n + 1) as f32 * step <= hi + 1e-3).then(|| at(n + 1)),
                    ) {
                        acts.push(a);
                    }
                    y += 32.0;
                }
                if let Some(a) = tenths(f, y, "map", "map", "Gradient map", fin.map_amount) {
                    acts.push(a);
                }
                if kit::pill(
                    f,
                    "finish/grade-reset",
                    Rect::new(x + iw - 120.0, y, 120.0, 30.0),
                    "Reset grade",
                    Kind::Ghost,
                    fin.graded(),
                ) {
                    acts.push(format!("{PREFIX}grade-reset"));
                }
                y += 32.0;
                put(f, "Shadows", 12.0, t.ink, 600, x + 20.0, y + 8.0);
                if let Some(a) = swatches(f, y, "map-dark", "map-dark", &fin.map_dark) {
                    acts.push(a);
                }
                y += 30.0;
                put(f, "Highlights", 12.0, t.ink, 600, x + 20.0, y + 8.0);
                if let Some(a) = swatches(f, y, "map-light", "map-light", &fin.map_light) {
                    acts.push(a);
                }
            }
            _ => {
                put(
                    f,
                    "What each layer is: the background is softened, the cels lit, the effect layers glow.",
                    12.0,
                    kit::subtle(),
                    600,
                    x,
                    y,
                );
                y += 36.0;
                let names: Vec<&str> = ROLES.iter().map(|r| r.1).collect();
                // (top layer first)
                let rows: Vec<(u32, String)> = s
                    .sheet
                    .tracks
                    .iter()
                    .zip(&s.layers)
                    .filter(|(tr, _)| tr.layer != 0)
                    .map(|(tr, l)| (tr.layer, l.name.clone()))
                    .rev()
                    .collect();
                let room = ((r.bottom() - 110.0 - y) / 38.0).max(1.0) as usize;
                for (id, name) in rows.iter().take(room) {
                    put(f, name, 13.0, t.ink, 700, x, y + 8.0);
                    let mut ri = ROLES
                        .iter()
                        .position(|r| r.0 == finish::role_of(s, *id))
                        .unwrap_or(1);
                    if kit::choices(
                        f,
                        &format!("finish/role/{id}"),
                        Rect::new(x + 170.0, y, iw - 170.0, 32.0),
                        &names,
                        &mut ri,
                    ) {
                        acts.push(format!("{ROLE}{id} {}", ROLES[ri].0));
                    }
                    y += 38.0;
                }
                if rows.len() > room {
                    put(
                        f,
                        &format!("And {} more: right-click a layer to set its role.", rows.len() - room),
                        11.0,
                        kit::subtle(),
                        600,
                        x,
                        y,
                    );
                }
            }
        }
        // the foot: shown while playing, every cut of the scene, clear, close
        let fy = r.bottom() - 16.0 - 34.0;
        let mut play = s.finish_play;
        put(f, "While playing", 12.0, t.ink, 600, x, fy - 30.0);
        if kit::switch(f, "finish/play", Rect::new(x + 110.0, fy - 36.0, 52.0, 28.0), &mut play) {
            acts.push(format!("{PREFIX}play {}", if play { "on" } else { "off" }));
        }
        // carry the finish to another cut: Copy here, go there, Paste
        if kit::pill(
            f,
            "finish/copy",
            Rect::new(r.right() - 18.0 - 150.0, fy - 38.0, 72.0, 32.0),
            "Copy",
            Kind::Ghost,
            !fin.is_off(),
        ) {
            acts.push(format!("{PREFIX}copy"));
        }
        if kit::pill(
            f,
            "finish/paste",
            Rect::new(r.right() - 18.0 - 72.0, fy - 38.0, 72.0, 32.0),
            "Paste",
            Kind::Ghost,
            ui.copied.is_some(),
        ) {
            acts.push(PASTE.into());
        }
        if kit::pill(
            f,
            "finish/to-scene",
            Rect::new(x, fy, 150.0, 34.0),
            "Every cut of the scene",
            Kind::Ghost,
            !fin.is_off(),
        ) {
            acts.push(format!("{PREFIX}to-scene"));
        }
        if kit::pill(
            f,
            "finish/clear",
            Rect::new(r.right() - 18.0 - 200.0, fy, 100.0, 34.0),
            "Clear",
            Kind::Ghost,
            !fin.is_off(),
        ) {
            acts.push(format!("{PREFIX}clear"));
        }
        if kit::pill(
            f,
            "finish/close",
            Rect::new(r.right() - 18.0 - 90.0, fy, 90.0, 34.0),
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
