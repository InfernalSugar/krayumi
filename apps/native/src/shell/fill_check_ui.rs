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
    let h = kit::card_h(f, "window/Check fills", H);
    // (the list: as many rows as the window leaves room for, up to six)
    let rows = (((kit::card_room(f) - 420.0) / 44.0).floor() as usize).clamp(2, MOST_ROWS);
    let r = Rect::new(canvas.x + 16.0, kit::card_y(f, canvas, h, 8.0), W, h);
    let mut acts: Vec<String> = Vec::new();
    let mut go: Option<u32> = None;
    let closed = kit::card(f, "window/Check fills", r, "Check fills", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let put =
            |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32, w: f32| {
                let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(w));
                f.put_text(&l, x, y);
            };
        kit::text(
            f,
            &format!(
                "Frames {}–{}: unpainted areas, specks, colours that change.",
                ui.from + 1,
                ui.to + 1
            ),
            14.0,
            kit::subtle(),
            500,
        );
        // which layers
        let names: Vec<&str> = layers.iter().map(|(_, n)| n.as_str()).collect();
        for (word, now, label) in [
            ("lines", ui.lines, "Lines"),
            ("colour", ui.colour, "Colour"),
        ] {
            let was = layers
                .iter()
                .position(|(l, _)| *l == now)
                .unwrap_or(usize::MAX);
            let mut k = was;
            if kit::labelled_choices(f, &format!("fill-check/{word}"), label, &names, &mut k)
                && k != was
                && let Some((l, _)) = layers.get(k)
            {
                acts.push(format!("{PREFIX}{word} {l}"));
            }
        }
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
        kit::text(
            f,
            &summary,
            15.0,
            if good { [0.18, 0.55, 0.32, 1.0] } else { t.ink },
            700,
        );
        if let Some((n, all)) = ui.running {
            let bar = f.alloc(iw, 6.0);
            let bar = Rect::new(bar.x, bar.y, iw, 6.0);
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
        // the list
        let lr = f.alloc(iw, rows as f32 * 48.0);
        let list = Rect::new(lr.x, lr.y, iw, rows as f32 * 48.0);
        f.put(Quad::rect(list.x, list.y, list.w, list.h, kit::well()).radius(16.0));
        let first = ui.row.min(ui.found.len().saturating_sub(rows));
        for (k, item) in ui.found.iter().enumerate().skip(first).take(rows) {
            let ry = list.y + (k - first) as f32 * 48.0;
            if ui.picked == Some(k) {
                f.put(
                    Quad::rect(
                        list.x + 4.0,
                        ry + 3.0,
                        list.w - 8.0,
                        42.0,
                        alpha(t.coral, 0.12),
                    )
                    .radius(12.0),
                );
            }
            f.put(
                Quad::rect(list.x + 14.0, ry + 19.0, 10.0, 10.0, kind_colour(item.kind))
                    .radius(5.0),
            );
            let tw = list.w - 30.0 - 130.0;
            put(
                f,
                &format!("Frame {} · {}", item.frame + 1, item.kind.label()),
                13.0,
                if item.fixed { kit::subtle() } else { t.ink },
                700,
                list.x + 34.0,
                ry + 6.0,
                tw,
            );
            put(
                f,
                &item.said(),
                12.0,
                kit::subtle(),
                500,
                list.x + 34.0,
                ry + 25.0,
                tw,
            );
            if kit::pill(
                f,
                &format!("fill-check/go/{k}"),
                Rect::new(list.right() - 124.0, ry + 6.0, 54.0, 36.0),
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
                Rect::new(list.right() - 64.0, ry + 6.0, 58.0, 36.0),
                if item.fixed { "Fixed" } else { "Fix" },
                Kind::Secondary,
                can_fix,
            ) {
                acts.push(format!("{FIX}{k}"));
            }
        }
        if ui.found.len() > rows {
            let pr = f.alloc(iw, 40.0);
            put(
                f,
                &format!(
                    "{}–{} of {}",
                    first + 1,
                    (first + rows).min(ui.found.len()),
                    ui.found.len()
                ),
                13.0,
                kit::subtle(),
                600,
                pr.x,
                pr.y + 11.0,
                iw,
            );
            if kit::pill(
                f,
                "fill-check/up",
                Rect::new(pr.right() - 88.0, pr.y, 40.0, 40.0),
                "‹",
                Kind::Secondary,
                first > 0,
            ) {
                ui.row = first.saturating_sub(rows);
            }
            if kit::pill(
                f,
                "fill-check/down",
                Rect::new(pr.right() - 40.0, pr.y, 40.0, 40.0),
                "›",
                Kind::Secondary,
                first + rows < ui.found.len(),
            ) {
                ui.row = first + rows;
            }
        }
        if !ui.note.is_empty() {
            kit::text(f, &ui.note, 13.0, kit::subtle(), 500);
        }
        let idle = ui.running.is_none();
        let fixable = idle && ui.left() > 0;
        match kit::footer(
            f,
            &[
                ("fill-check/close", "Close", Kind::Secondary),
                ("fill-check/run", "Check again", Kind::Secondary),
                (
                    "fill-check/fix-all",
                    "Fix all",
                    if fixable {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(1) if idle => acts.push(RUN.into()),
            Some(2) if fixable => acts.push(FIX_ALL.into()),
            _ => {}
        }
    });
    if closed {
        acts.push(CLOSE.into());
    }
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
