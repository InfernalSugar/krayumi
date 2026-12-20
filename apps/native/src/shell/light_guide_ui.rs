//! The Light sources card (Guides › Light sources…): the lights over the drawing, as many as
//! wanted (each a sun on the canvas, dragged to move it), the picked light's kind (a lamp
//! or sunlight), colour, strength and height, the light everywhere and the shine, how
//! strongly the preview shows, and Build (the light painted in as layers). The engine does
//! the work ([`crate::shell::engine::light_guide`]).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::light_guide::{self as lg, BUILD, CLOSE, COLOURS, PREFIX};
use crate::shell::engine::tools::guides::MOST_LAMPS;
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 460.0;
const H: f32 = 740.0;
const ROW: f32 = 36.0;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.light_guide.clone() else {
        return;
    };
    let l = s.tooling.guides.lighting.clone();
    let picked = ui.picked.min(l.lamps.len().saturating_sub(1));
    let colour = lg::hex([s.colour[0], s.colour[1], s.colour[2]]);
    // (as tall as what it holds, as the last pass measured it; on a short canvas the rows
    // close up a little so Build and Close stay in reach)
    let need = f.value("lights/need", H);
    let h = need.min(canvas.h - 16.0).max(420.0f32.min(canvas.h - 16.0));
    let squeeze = (h / need).clamp(0.72, 1.0);
    let row = ROW * squeeze;
    // (on the canvas's right, so the drawing and the lights' suns stay in view; on its left
    // while the pose mannequin's card is open there)
    let w = W.min(canvas.w - 32.0);
    let left = s.mannequin.open && !s.mannequin.in_window;
    let x = if left {
        canvas.x + 16.0
    } else {
        canvas.right() - w - 16.0
    };
    let r = Rect::new(x, canvas.y + 16.0, w, h);
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Light sources", r);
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
        let x = r.x + 18.0;
        let iw = r.w - 36.0;
        let mut y = r.y + 16.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let lay = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&lay, x, y);
            lay.height
        };
        put(f, "Light sources", 22.0, t.ink, 800, x, y);
        // the preview on or off
        let mut show = l.show;
        put(f, "Show", 12.0, kit::subtle(), 700, x + iw - 100.0, y + 6.0);
        if kit::switch(
            f,
            "lights/show",
            Rect::new(x + iw - 52.0, y, 52.0, 28.0),
            &mut show,
        ) {
            acts.push(format!("{PREFIX}show {}", if show { "on" } else { "off" }));
        }
        y += 32.0;
        y += put(
            f,
            "Drag a sun on the canvas to move it. A guide: only on screen until you Build it.",
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        ) + 10.0;
        // the lights, and adding one
        let mut lx = x;
        for (i, lamp) in l.lamps.iter().enumerate() {
            let text = format!("Light {}", i + 1);
            let bw = kit::pill_width(f, &text) + 14.0;
            if lx + bw > x + iw {
                lx = x;
                y += row;
            }
            let pr = Rect::new(lx, y, bw, 30.0);
            if kit::pill(
                f,
                &format!("lights/pick/{i}"),
                pr,
                &text,
                if i == picked {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!("{PREFIX}pick {i}"));
            }
            // its colour as a dot
            let c = lg::rgb(&lamp.colour);
            f.put(
                Quad::rect(pr.right() - 16.0, pr.y + 10.0, 10.0, 10.0, [c[0], c[1], c[2], 1.0])
                    .radius(5.0)
                    .border(1.0, alpha(t.ink, 0.5)),
            );
            lx += bw + 6.0;
        }
        let add = "+ Add a light";
        let bw = kit::pill_width(f, add);
        if lx + bw > x + iw {
            lx = x;
            y += row;
        }
        if kit::pill(
            f,
            "lights/add",
            Rect::new(lx, y, bw, 30.0),
            add,
            Kind::Secondary,
            l.lamps.len() < MOST_LAMPS,
        ) {
            acts.push(lg::ADD.into());
        }
        y += row + 6.0;
        f.put(Quad::rect(x, y, iw, 1.0, t.line));
        y += 10.0;
        // the light picked
        if let Some(lamp) = l.lamps.get(picked) {
            put(
                f,
                &format!("Light {}", picked + 1),
                14.0,
                t.ink,
                800,
                x,
                y + 6.0,
            );
            let mut on = !lamp.off;
            put(f, "On", 12.0, kit::subtle(), 700, x + 110.0, y + 8.0);
            if kit::switch(
                f,
                "lights/on",
                Rect::new(x + 136.0, y + 2.0, 52.0, 28.0),
                &mut on,
            ) {
                acts.push(format!(
                    "{PREFIX}switch {picked} {}",
                    if on { "on" } else { "off" }
                ));
            }
            if kit::pill(
                f,
                "lights/remove",
                Rect::new(x + iw - 96.0, y, 96.0, 30.0),
                "Remove",
                Kind::Ghost,
                true,
            ) {
                acts.push(format!("{PREFIX}remove {picked}"));
            }
            y += row;
            // a lamp or sunlight
            let mut kind = lamp.sun as usize;
            label(f, "Kind", Rect::new(x, y, iw, row));
            if kit::choices(
                f,
                "lights/kind",
                Rect::new(x + 96.0, y + 2.0, iw - 96.0, row - 4.0),
                &["Lamp", "Sunlight"],
                &mut kind,
            ) {
                acts.push(format!(
                    "{PREFIX}sun {picked} {}",
                    if kind == 1 { "on" } else { "off" }
                ));
            }
            y += row;
            // its colour: ready-made, or the one you're painting with
            label(f, "Colour", Rect::new(x, y, iw, row));
            let mut cx = x + 96.0;
            for (name, c) in COLOURS {
                let cr = Rect::new(cx, y + 6.0, 24.0, 24.0);
                let v = lg::rgb(c);
                let on = lamp.colour.eq_ignore_ascii_case(c);
                f.put(
                    Quad::rect(cr.x, cr.y, cr.w, cr.h, [v[0], v[1], v[2], 1.0])
                        .radius(12.0)
                        .border(if on { 3.0 } else { 1.0 }, if on { t.ink } else { alpha(t.ink, 0.3) }),
                );
                let key = format!("lights/colour/{name}");
                f.name_rect(&key, cr);
                if f.interact(id(&key), cr).clicked {
                    acts.push(format!("{PREFIX}colour {picked} {c}"));
                }
                cx += 30.0;
            }
            y += row;
            let text = "Use the colour picked";
            let bw = kit::pill_width(f, text);
            if kit::pill(
                f,
                "lights/colour-picked",
                Rect::new(x + 96.0, y, bw, 30.0),
                text,
                Kind::Secondary,
                !lamp.colour.eq_ignore_ascii_case(&colour),
            ) {
                acts.push(format!("{PREFIX}colour {picked} {colour}"));
            }
            y += row;
            let mut v = lamp.strength * 100.0;
            if slide(f, "lights/strength", "Strength", Rect::new(x, y, iw, row), &mut v, 0.0, 200.0, "%") {
                acts.push(format!("{PREFIX}strength {picked} {}", v / 100.0));
            }
            y += row;
            let mut v = lamp.height * 100.0;
            if slide(f, "lights/height", "Height", Rect::new(x, y, iw, row), &mut v, 2.0, 200.0, "%") {
                acts.push(format!("{PREFIX}height {picked} {}", v / 100.0));
            }
            y += row;
        }
        f.put(Quad::rect(x, y + 4.0, iw, 1.0, t.line));
        y += 12.0;
        // the style: soft and round, cel shading's hard-edged bands, or cast shadows
        label(f, "Style", Rect::new(x, y, iw, row));
        let mut style = if l.cast { 2 } else { usize::from(l.cel) };
        if kit::choices(
            f,
            "lights/style",
            Rect::new(x + 96.0, y, iw - 96.0, row),
            &["Soft", "Cel shading", "Cast shadows"],
            &mut style,
        ) {
            acts.push(format!(
                "{PREFIX}style {}",
                ["soft", "cel", "cast"][style.min(2)]
            ));
        }
        y += row + 4.0;
        if l.cel && !l.cast {
            label(f, "Tones", Rect::new(x, y, iw, row));
            let mut tones = usize::from(l.tones >= 3);
            if kit::choices(
                f,
                "lights/tones",
                Rect::new(x + 96.0, y, iw - 96.0, row),
                &["Light and shadow", "And a half-tone"],
                &mut tones,
            ) {
                acts.push(format!("{PREFIX}tones {}", if tones == 1 { 3 } else { 2 }));
            }
            y += row + 4.0;
        }
        if l.cel || l.cast {
            let mut v = l.edge * 100.0;
            if slide(f, "lights/edge", "Shadow line", Rect::new(x, y, iw, row), &mut v, 0.0, 100.0, "%") {
                acts.push(format!("{PREFIX}edge {}", v / 100.0));
            }
            y += row;
        }
        let mut v = l.round * 100.0;
        if slide(f, "lights/round", "Roundness", Rect::new(x, y, iw, row), &mut v, 0.0, 100.0, "%") {
            acts.push(format!("{PREFIX}round {}", v / 100.0));
        }
        y += row;
        // all the lights
        let mut v = l.ambient * 100.0;
        if slide(f, "lights/ambient", "In shadow", Rect::new(x, y, iw, row), &mut v, 0.0, 100.0, "%") {
            acts.push(format!("{PREFIX}ambient {}", v / 100.0));
        }
        y += row;
        let mut v = l.gloss * 100.0;
        if slide(f, "lights/gloss", "Shine", Rect::new(x, y, iw, row), &mut v, 0.0, 100.0, "%") {
            acts.push(format!("{PREFIX}gloss {}", v / 100.0));
        }
        y += row;
        let mut v = l.preview * 100.0;
        if slide(f, "lights/preview", "Preview", Rect::new(x, y, iw, row), &mut v, 0.0, 100.0, "%") {
            acts.push(format!("{PREFIX}preview {}", v / 100.0));
        }
        y += row + 4.0;
        let note = if ui.note.is_empty() {
            "Build paints the light in as two layers on top (Shading and Highlights) for this frame. The pose mannequin is lit by these lights too."
        } else {
            &ui.note
        };
        // (what it needs, unsqueezed: the rows, the note and the buttons)
        f.set_value("lights/need", (y - r.y) / squeeze + 34.0 + 34.0 + 24.0);
        let by = r.bottom() - 16.0 - 34.0;
        // (only with room for both its lines above the buttons)
        if y + 34.0 < by - 8.0 {
            put(f, note, 11.0, kit::subtle(), 500, x, y);
        }
        if kit::pill(
            f,
            "lights/build",
            Rect::new(r.right() - 18.0 - 196.0, by, 100.0, 34.0),
            "Build",
            Kind::Primary,
            l.lit().next().is_some(),
        ) {
            acts.push(BUILD.into());
        }
        if kit::pill(
            f,
            "lights/close",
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
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}

/// A row's name on its left.
fn label(f: &mut Frame, text: &str, r: Rect) {
    let t = f.theme();
    let lay = f.lay_out(text, &Style::body(13.0, t.ink).weight(700), None);
    f.put_text(&lay, r.x, r.y + (r.h - lay.height) / 2.0);
}

/// A slider row: its name, the slider, its value (`unit` after it). Whether it moved.
#[allow(clippy::too_many_arguments)]
fn slide(
    f: &mut Frame,
    key: &str,
    text: &str,
    r: Rect,
    v: &mut f32,
    lo: f32,
    hi: f32,
    unit: &str,
) -> bool {
    label(f, text, r);
    let shown = format!("{}{unit}", v.round());
    let lay = f.lay_out(&shown, &Style::body(13.0, kit::subtle()).weight(600), None);
    f.put_text(&lay, r.right() - lay.width, r.y + (r.h - lay.height) / 2.0);
    let sw = r.w - 96.0 - 64.0;
    let mut x = *v;
    let mut moved = false;
    f.row_in(
        Rect::new(r.x + 96.0, r.y + (r.h - 28.0) / 2.0, sw, 28.0),
        0.0,
        |f| {
            if f.slider(key, &mut x, lo, hi, sw).changed {
                moved = true;
            }
        },
    );
    if moved {
        *v = x.round();
    }
    moved
}
