//! The Check fills card (S23-T28): the line and colour layers read, the scan's progress,
//! what it found (each with Go to its frame and Fix where it's clear), Fix all and Check
//! again.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::fill_check::{self, CLOSE, FIX, FIX_ALL, PREFIX, RUN};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 480.0;
/// The card's height at most, and the most rows its list shows (fewer on a short canvas).
const H: f32 = 500.0;
const MOST_ROWS: usize = 6;

/// Each kind's colour in the list.
fn kind_colour(k: fill_check::Kind) -> [f32; 4] {
    match k {
        fill_check::Kind::Hole => [0.93, 0.45, 0.32, 1.0],
        fill_check::Kind::Speck => [0.55, 0.55, 0.60, 1.0],
        fill_check::Kind::WrongColour => [0.62, 0.45, 0.90, 1.0],
    }
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut ui) = s.fill_check.clone() else {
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
    let layers: Vec<(u32, String)> = s
        .sheet
        .tracks
        .iter()
        .filter(|t| t.kind == 'C')
        .map(|t| t.layer)
        .take(4)
        .map(|l| (l, layer_name(l)))
        .collect();
    let h = H.min(crate::shell::kit::card_room(f)).max(300.0);
    // (the list takes what's left of the card's height)
    let rows = (((h - 290.0) / 40.0).floor() as usize).clamp(2, MOST_ROWS);
    let h = (290.0 + rows as f32 * 40.0).min(h.max(370.0));
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, h, 8.0),
        W,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let mut go: Option<u32> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Check fills", r);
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
        kit::card_title(f, "Check fills", x, y);
        y += 30.0;
        put(
            f,
            &format!(
                "Frames {}–{}: unpainted areas, specks, colours that change.",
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
        // which layers
        for (word, now) in [("lines", ui.lines), ("colour", ui.colour)] {
            put(
                f,
                if word == "lines" { "Lines" } else { "Colour" },
                13.0,
                t.ink,
                700,
                x,
                y + 7.0,
            );
            let mut bx = x + 64.0;
            let bw = ((iw - 64.0) / layers.len().max(1) as f32 - 4.0).min(120.0);
            for (l, name) in &layers {
                if kit::pill(
                    f,
                    &format!("fill-check/{word}/{l}"),
                    Rect::new(bx, y, bw, 30.0),
                    name,
                    if now == *l {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                    true,
                ) && now != *l
                {
                    acts.push(format!("{PREFIX}{word} {l}"));
                }
                bx += bw + 4.0;
            }
            y += 36.0;
        }
        y += 4.0;
        // how it went
        let summary = match ui.running {
            Some((n, all)) => format!("Reading drawing {} of {all}…", (n + 1).min(all.max(1))),
            None if ui.found.is_empty() && ui.done => "No missed fills: it's clean.".to_string(),
            None => {
                let count = |k| ui.found.iter().filter(|x| x.kind == k).count();
                format!(
                    "{} found · {} unpainted · {} speck{} · {} wrong colour{}{}",
                    ui.found.len(),
                    count(fill_check::Kind::Hole),
                    count(fill_check::Kind::Speck),
                    if count(fill_check::Kind::Speck) == 1 {
                        ""
                    } else {
                        "s"
                    },
                    count(fill_check::Kind::WrongColour),
                    if count(fill_check::Kind::WrongColour) == 1 {
                        ""
                    } else {
                        "s"
                    },
                    match ui.found.len() - ui.left() {
                        0 => String::new(),
                        n => format!(" · {n} fixed"),
                    }
                )
            }
        };
        let good = ui.running.is_none() && ui.left() == 0;
        put(
            f,
            &summary,
            13.0,
            if good { [0.18, 0.55, 0.32, 1.0] } else { t.ink },
            700,
            x,
            y,
        );
        if let Some((n, all)) = ui.running {
            let bar = Rect::new(x, y + 22.0, iw, 6.0);
            f.put(Quad::rect(bar.x, bar.y, bar.w, bar.h, kit::well()).radius(3.0));
            f.put(
                Quad::rect(
                    bar.x,
                    bar.y,
                    bar.w * n as f32 / all.max(1) as f32,
                    bar.h,
                    t.coral,
                )
                .radius(3.0),
            );
        }
        y += 34.0;
        // the list
        let list = Rect::new(x, y, iw, rows as f32 * 40.0);
        f.put(Quad::rect(list.x, list.y, list.w, list.h, kit::well()).radius(12.0));
        let first = ui.row.min(ui.found.len().saturating_sub(rows));
        for (k, item) in ui.found.iter().enumerate().skip(first).take(rows) {
            let ry = list.y + (k - first) as f32 * 40.0;
            if ui.picked == Some(k) {
                f.put(
                    Quad::rect(
                        list.x + 4.0,
                        ry + 3.0,
                        list.w - 8.0,
                        34.0,
                        alpha(t.coral, 0.12),
                    )
                    .radius(9.0),
                );
            }
            f.put(
                Quad::rect(list.x + 12.0, ry + 15.0, 10.0, 10.0, kind_colour(item.kind))
                    .radius(5.0),
            );
            put(
                f,
                &format!("Frame {} · {}", item.frame + 1, item.kind.label()),
                12.0,
                if item.fixed { kit::subtle() } else { t.ink },
                700,
                list.x + 30.0,
                ry + 5.0,
            );
            put(
                f,
                &item.said(),
                11.0,
                kit::subtle(),
                500,
                list.x + 30.0,
                ry + 21.0,
            );
            if kit::pill(
                f,
                &format!("fill-check/go/{k}"),
                Rect::new(list.right() - 112.0, ry + 6.0, 48.0, 28.0),
                "Go",
                Kind::Secondary,
                true,
            ) {
                acts.push(format!("{PREFIX}go {k}"));
                go = Some(k as u32);
            }
            let can_fix =
                !item.fixed && (item.kind == fill_check::Kind::Speck || item.fix.is_some());
            if kit::pill(
                f,
                &format!("fill-check/fix/{k}"),
                Rect::new(list.right() - 60.0, ry + 6.0, 52.0, 28.0),
                if item.fixed { "Fixed" } else { "Fix" },
                Kind::Secondary,
                can_fix,
            ) {
                acts.push(format!("{FIX}{k}"));
            }
        }
        y += list.h + 6.0;
        if ui.found.len() > rows {
            put(
                f,
                &format!(
                    "{}–{} of {}",
                    first + 1,
                    (first + rows).min(ui.found.len()),
                    ui.found.len()
                ),
                11.0,
                kit::subtle(),
                600,
                x,
                y + 6.0,
            );
            if kit::pill(
                f,
                "fill-check/up",
                Rect::new(x + iw - 64.0, y, 30.0, 28.0),
                "‹",
                Kind::Secondary,
                first > 0,
            ) {
                ui.row = first.saturating_sub(rows);
            }
            if kit::pill(
                f,
                "fill-check/down",
                Rect::new(x + iw - 30.0, y, 30.0, 28.0),
                "›",
                Kind::Secondary,
                first + rows < ui.found.len(),
            ) {
                ui.row = first + rows;
            }
        }
        y += 34.0;
        if !ui.note.is_empty() {
            put(f, &ui.note, 11.0, kit::subtle(), 500, x, y);
        }
        let by = r.bottom() - 16.0 - 34.0;
        if kit::pill(
            f,
            "fill-check/run",
            Rect::new(x, by, 120.0, 34.0),
            "Check again",
            Kind::Secondary,
            ui.running.is_none(),
        ) {
            acts.push(RUN.into());
        }
        if kit::pill(
            f,
            "fill-check/fix-all",
            Rect::new(r.right() - 18.0 - 196.0, by, 100.0, 34.0),
            "Fix all",
            Kind::Primary,
            ui.running.is_none() && ui.left() > 0,
        ) {
            acts.push(FIX_ALL.into());
        }
        if kit::pill(
            f,
            "fill-check/close",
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
    if let Some(c) = s.fill_check.as_mut() {
        c.row = ui.row;
        if let Some(k) = go {
            c.picked = Some(k as usize);
        }
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
