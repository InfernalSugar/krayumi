//! The Screentone window (a layer's menu › Screentone…, or New screentone layer): the
//! layer's paint shown as a manga tone (S14-T18; the tone itself is `brush::tone`). It is
//! the layer style window's state with only the tone shown, so the canvas shows each change
//! and Done keeps it as one undo step, Cancel puts it back
//! ([`crate::shell::engine::layer_style_tick`]).

use brush::tone::{DPIS, ToneKind};
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use super::style_ui::{ROW, colour_row_named, slide};
use crate::state::State;

/// The engine's action: a new layer above the active one, its tone on, the window open.
pub const NEW_OP: &str = "Layer: new screentone layer";
/// The engine's action: `Screentone: dots 60 45 600 #000000 smooth` sets the active
/// layer's tone (`Screentone: off` takes it off), one undo step.
pub const SET: &str = "Screentone: ";

const SIZE: (f32, f32) = (560.0, 560.0);

/// The patterns as the choices show them.
const KINDS: [(ToneKind, &str); 4] = [
    (ToneKind::Dots, "Dots"),
    (ToneKind::Lines, "Lines"),
    (ToneKind::Cross, "Cross"),
    (ToneKind::Noise, "Sand"),
];

/// Usual tones, one click each: (name, lines per inch, angle).
const PRESETS: [(&str, f32, f32); 4] = [
    ("Coarse", 42.5, 45.0),
    ("Manga", 60.0, 45.0),
    ("Fine", 85.0, 45.0),
    ("Very fine", 120.0, 45.0),
];

/// The menu of the content packs' screentones.
pub const PACKS_MENU: &str = "tone/packs-menu";

/// The screentones in the content packs this person can use (S17-T04): (the menu's text,
/// the tone). Ones this app can't read are left out.
pub fn pack_tones() -> Vec<(String, brush::tone::Tone)> {
    let mut out = Vec::new();
    for p in crate::packs::usable(packs::Kind::Tones) {
        if let packs::Items::Tones(list) = &p.items {
            for it in list {
                if let Some(t) = brush::tone::Tone::parse(&it.tone) {
                    out.push((format!("{} · {}", it.name, p.name), t.clamped()));
                }
            }
        }
    }
    out
}

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.style.open;
    let mut was = s.dialogs.style.was;
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let mut done: Option<bool> = None;
    let w = &mut s.dialogs.style;
    let inner = kit::modal_content(win, SIZE);
    let title = format!("Screentone: {}", w.name);
    kit::modal(
        f,
        "dialog/tone",
        &mut open,
        &mut was,
        win,
        SIZE,
        &title,
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let t = f.theme();
            let top = Rect::new(inner.x, inner.y, inner.w + 12.0, inner.h - 56.0);
            let mut y = top.y;
            // on or off (its settings kept while off)
            let mut on = w.style.tone.is_some();
            let r = Rect::new(top.x, y, top.w - 12.0, 52.0);
            let l = f.lay_out("Screentone", &Style::display(17.0, t.ink).weight(800), None);
            f.put_text(&l, r.x, r.y + 2.0);
            let n = f.lay_out(
                "The layer's greys as dots: paint darker for more, erase to scrape",
                &Style::body(12.0, kit::subtle()),
                None,
            );
            f.put_text(&n, r.x, r.y + 2.0 + l.height + 2.0);
            if kit::switch(
                f,
                "tone/on",
                Rect::new(r.right() - 48.0, r.y, 48.0, 44.0),
                &mut on,
            ) {
                w.style.tone = on.then_some(w.kept_tone);
            }
            y += 52.0;
            let mut tone = w.style.tone.unwrap_or(w.kept_tone);
            let label = |f: &mut Frame, text: &str, y: f32| {
                kit::put_line(f, text, top.x, y + 12.0, 13.0, f.theme().ink, 600, None);
            };
            let row = |y: f32| Rect::new(top.x + 130.0, y, top.w - 12.0 - 130.0, ROW);
            // the pattern
            label(f, "Pattern", y);
            let mut k = KINDS
                .iter()
                .position(|(kk, _)| *kk == tone.kind)
                .unwrap_or(0);
            let names: Vec<&str> = KINDS.iter().map(|(_, n)| *n).collect();
            if kit::choices(f, "tone/kind", row(y), &names, &mut k) {
                tone.kind = KINDS[k].0;
            }
            y += ROW;
            // usual tones
            label(f, "Usual", y);
            let mut x = top.x + 130.0;
            for (i, (name, lpi, angle)) in PRESETS.iter().enumerate() {
                let pw = kit::pill_width(f, name) - 8.0;
                let picked = (tone.lpi - lpi).abs() < 0.01 && (tone.angle - angle).abs() < 0.01;
                if kit::pill(
                    f,
                    &format!("tone/preset-{i}"),
                    Rect::new(x, y + 4.0, pw, 36.0),
                    name,
                    if picked { Kind::Primary } else { Kind::Ghost },
                    true,
                ) {
                    tone.lpi = *lpi;
                    tone.angle = *angle;
                }
                x += pw + 6.0;
            }
            // the content packs' screentones (S17-T04): a menu
            let packed = pack_tones();
            if !packed.is_empty() {
                let text = "From packs ▾";
                let pw = kit::pill_width(f, text) - 8.0;
                if kit::pill(
                    f,
                    "tone/packs",
                    Rect::new(x, y + 4.0, pw, 36.0),
                    text,
                    Kind::Ghost,
                    true,
                ) {
                    f.open(PACKS_MENU, x, y + 44.0);
                }
                if f.is_open(PACKS_MENU)
                    && let Some(item) = f.menu(PACKS_MENU, |m| {
                        m.head("Screentones from your packs");
                        for (label, _) in &packed {
                            m.item(label, "");
                        }
                    })
                    && let Some((_, t)) = packed.iter().find(|(l, _)| *l == item)
                {
                    tone = *t;
                }
            }
            y += ROW;
            slide(
                f,
                &mut y,
                top,
                "tone/lpi",
                "Lines per inch",
                &mut tone.lpi,
                5.0,
                150.0,
                |v| format!("{} lpi", v.round()),
            );
            slide(
                f,
                &mut y,
                top,
                "tone/angle",
                "Angle",
                &mut tone.angle,
                0.0,
                180.0,
                |v| format!("{}°", v.round()),
            );
            // the page's resolution: how big a cell is on the canvas
            label(f, "Page", y);
            let dpi_names: Vec<String> = DPIS.iter().map(|d| format!("{d} dpi")).collect();
            let dpi_refs: Vec<&str> = dpi_names.iter().map(String::as_str).collect();
            // (a resolution from elsewhere shows as the nearest; the note says it exactly)
            let mut d = (0..DPIS.len())
                .min_by(|&a, &b| {
                    (DPIS[a] - tone.dpi)
                        .abs()
                        .total_cmp(&(DPIS[b] - tone.dpi).abs())
                })
                .unwrap_or(2);
            if kit::choices(f, "tone/dpi", row(y), &dpi_refs, &mut d) {
                tone.dpi = DPIS[d];
            }
            y += ROW;
            let cell = tone.cell();
            let note = format!(
                "A cell is {} px on this canvas: the page prints at {} dpi.",
                (cell * 10.0).round() / 10.0,
                tone.dpi.round()
            );
            kit::put_line(
                f,
                &note,
                top.x + 130.0,
                y + 2.0,
                12.0,
                kit::subtle(),
                500,
                None,
            );
            y += 28.0;
            colour_row_named(
                f,
                &mut y,
                top,
                "tone/colour",
                "Ink",
                &mut tone.colour,
                colour,
            );
            // smooth edges on screen, or every pixel inked or not
            label(f, "Smooth edges", y);
            kit::switch(f, "tone/smooth", row(y), &mut tone.smooth);
            y += ROW;
            let _ = y;
            let tone = tone.clamped();
            w.kept_tone = tone;
            if w.style.tone.is_some() {
                w.style.tone = Some(tone);
            }
            // Cancel / Done
            let bar = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "tone/done",
                Rect::new(bar.right() - dw, bar.y, dw, 44.0),
                "Done",
                Kind::Primary,
                true,
            ) {
                done = Some(true);
            }
            let cw = kit::pill_width(f, "Cancel");
            if kit::pill(
                f,
                "tone/cancel",
                Rect::new(bar.right() - dw - 8.0 - cw, bar.y, cw, 44.0),
                "Cancel",
                Kind::Ghost,
                true,
            ) {
                done = Some(false);
            }
        },
    );
    let w = &mut s.dialogs.style;
    if let Some(keep) = done {
        open = false;
        was = false;
        w.cancelled = !keep;
        f.close();
    }
    w.open = open;
    w.was = was;
}
