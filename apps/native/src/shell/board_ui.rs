//! The Storyboard window (S23-T10), from the Cut tray's menu: the open scene's cuts as
//! panels, six at a time: each its first frame with the camera move's arrows, its name and
//! length, its action and dialogue (the notes on its first frame, typed here; the cut's
//! other notes listed), and its camera move. Above them, the PDF's layout (3 or 6 a page,
//! landscape or portrait), Export PDF…, Play as animatic and the pages.

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::board::{self, CLOSE, MOVES, PREFIX, THUMB};
use crate::shell::kit;
use crate::state::{Action, State};

/// Panels a page of the PDF holds at most (the window shows half at a time).
const SHOWN: usize = 6;

thread_local! {
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

fn poll(f: &mut Frame, s: &mut State) {
    let got = ASKED.with(|x| {
        let mut x = x.borrow_mut();
        let ans = x.as_ref()?.answer();
        if ans.is_some() {
            *x = None;
        }
        Some(ans)
    });
    let Some(ans) = got else { return };
    let Some(ans) = ans else {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
        return;
    };
    if let Some(mut path) = ans {
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("pdf"))
        {
            path.set_extension("pdf");
        }
        s.actions.push(Action::Other(format!(
            "{PREFIX}pdf {}",
            path.to_string_lossy()
        )));
    }
}

/// Arrows of a camera move over a picture on screen (as the PDF draws them).
fn arrows(f: &mut Frame, mv: &str, r: Rect) {
    let svg = board::arrows_svg(mv, [r.x as f64, r.y as f64, r.w as f64, r.h as f64]);
    let coral = f.theme().coral;
    // (the SVG's lines, drawn as segments; the heads as short strokes)
    for line in svg.split("<line ").skip(1) {
        let num = |k: &str| -> f32 {
            line.split(&format!("{k}=\""))
                .nth(1)
                .and_then(|v| v.split('"').next())
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0)
        };
        let (x1, y1, x2, y2) = (num("x1"), num("y1"), num("x2"), num("y2"));
        f.put(Quad::segment((x1, y1), (x2, y2), 3.0, coral));
    }
    for poly in svg.split("points=\"").skip(1) {
        let pts: Vec<(f32, f32)> = poly
            .split('"')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .filter_map(|p| {
                let (x, y) = p.split_once(',')?;
                Some((x.parse().ok()?, y.parse().ok()?))
            })
            .collect();
        if let [tip, a, b] = pts[..] {
            f.put(Quad::segment(tip, a, 3.0, coral));
            f.put(Quad::segment(tip, b, 3.0, coral));
        }
    }
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    poll(f, s);
    if !s.storyboard.open {
        return;
    }
    let panels = board::panels(s);
    let fps = s.fps.max(1);
    let si = s.cuts.scene;
    // (the window's height below the top clusters: never cut short, #1161)
    let w = (area.w - 32.0).min(1040.0);
    let top = kit::card_top(f, area);
    let h = (f.window().bottom() - 8.0 - top).min(760.0);
    let r = Rect::new(area.x + (area.w - w) / 2.0, top, w, h);
    // (one row of three at a time: a panel needs its picture, two notes and its camera, and
    // two rows never had the room; "6 a page" is the PDF's)
    let shown = SHOWN / 2;
    let mut ui = s.storyboard.clone();
    ui.first = ui.first.min(panels.len().saturating_sub(1)) / shown * shown;
    let mut acts: Vec<String> = Vec::new();
    let mut export = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Storyboard", r);
        crate::shell::kit::card_seen(r);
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
        let inner = Rect::new(r.x + 32.0, r.y + 28.0, r.w - 64.0, r.h - 52.0);
        // the header (#1161): the title and ×; the PDF's page
        let l = f.lay_out(
            &format!("Storyboard · {}", s.cuts.open_scene().name),
            &Style::display(28.0, t.ink).weight(800),
            Some(inner.w - 50.0),
        );
        f.put_text(&l, inner.x, inner.y + (36.0 - l.height) / 2.0);
        if kit::close_button(
            f,
            "board/x",
            Rect::new(inner.right() - 36.0, inner.y, 36.0, 36.0),
        ) {
            acts.push(CLOSE.into());
        }
        let pr = Rect::new(inner.x, inner.y + 36.0 + 20.0, inner.w, 40.0);
        let lw = kit::put_line(f, "Page", pr.x, pr.y + 11.0, 14.0, kit::subtle(), 600, None);
        let sw = ((pr.w - lw - 16.0 - 12.0) / 2.0).min(260.0);
        let mut six = ui.six as usize;
        if kit::choices(
            f,
            "board/per-page",
            Rect::new(pr.x + lw + 16.0, pr.y, sw, 40.0),
            &["3 a page", "6 a page"],
            &mut six,
        ) {
            ui.six = six == 1;
        }
        let mut po = ui.portrait as usize;
        if kit::choices(
            f,
            "board/orientation",
            Rect::new(pr.x + lw + 16.0 + sw + 12.0, pr.y, sw, 40.0),
            &["Landscape", "Portrait"],
            &mut po,
        ) {
            ui.portrait = po == 1;
        }
        // the footer: a hairline, then Close, Play as animatic, Export PDF…
        let fy = inner.bottom() - 44.0;
        f.put(Quad::rect(r.x, fy - 18.0, r.w, 1.0, t.line));
        let bw = (inner.w - 20.0) / 3.0;
        for (i, (name, words, kind)) in [
            ("board/close", "Close", Kind::Secondary),
            ("board/play", "Play as animatic", Kind::Secondary),
            ("board/pdf", "Export PDF…", Kind::Primary),
        ]
        .into_iter()
        .enumerate()
        {
            if kit::pill(
                f,
                name,
                Rect::new(inner.x + i as f32 * (bw + 10.0), fy, bw, 44.0),
                words,
                kind,
                true,
            ) {
                match i {
                    0 => acts.push(CLOSE.into()),
                    1 => acts.push(format!("{PREFIX}play")),
                    _ => export = true,
                }
            }
        }
        let inner = Rect::new(
            inner.x,
            pr.bottom() + 22.0 - 100.0,
            inner.w,
            fy - 18.0 - 12.0 - (pr.bottom() + 22.0 - 100.0),
        );
        // the panels: 3 × 2
        let grid = Rect::new(inner.x, inner.y + 100.0, inner.w, inner.h - 100.0 - 44.0);
        let (cols, rows) = (3usize, shown / 3);
        let gap = 14.0;
        let pw = (grid.w - gap * (cols as f32 - 1.0)) / cols as f32;
        let ph = (grid.h - gap * (rows as f32 - 1.0)) / rows as f32;
        for (k, p) in panels.iter().skip(ui.first).take(shown).enumerate() {
            let (c, rr) = (k % cols, k / cols);
            let cell = Rect::new(
                grid.x + c as f32 * (pw + gap),
                grid.y + rr as f32 * (ph + gap),
                pw,
                ph,
            );
            f.put(Quad::rect(cell.x, cell.y, cell.w, cell.h, kit::well()).radius(14.0));
            let pic_h = (pw - 16.0) * THUMB.1 as f32 / THUMB.0 as f32;
            // (its own shape, as wide as fits)
            // (what's under it needs its room: the name, two notes, a line, the camera)
            let ph_ = pic_h.min(cell.h - 8.0 - 6.0 - 200.0).max(36.0);
            let pw_ = ph_ * THUMB.0 as f32 / THUMB.1 as f32;
            let pic = Rect::new(cell.x + (pw - pw_) / 2.0, cell.y + 8.0, pw_, ph_);
            if let Some(px) = s.storyboard.pics.get(p.cut) {
                f.picture(&format!("board/pic/{}", p.cut), THUMB.0, THUMB.1, px, pic);
            }
            f.put(Quad::rect(pic.x, pic.y, pic.w, pic.h, [0.0; 4]).border(1.0, t.line));
            // (over the picture's own shape inside the box, as the PDF draws them)
            let fit = (pic.w / p.aspect as f32).min(pic.h);
            let (iw, ih) = (fit * p.aspect as f32, fit);
            let shaped = Rect::new(
                pic.x + (pic.w - iw) / 2.0,
                pic.y + (pic.h - ih) / 2.0,
                iw,
                ih,
            );
            arrows(f, &p.camera_move, shaped);
            let body = Rect::new(
                cell.x + 8.0,
                pic.bottom() + 6.0,
                pw - 16.0,
                cell.bottom() - pic.bottom() - 12.0,
            );
            f.column_in(body, 4.0, |f| {
                kit::text(
                    f,
                    &format!("{} · {}", p.name, board::length_words(p.frames, fps)),
                    12.0,
                    t.ink,
                    700,
                );
                for (col, now, more) in [
                    ("action", &p.action, &p.action_more),
                    ("dialogue", &p.dialogue, &p.dialogue_more),
                ] {
                    let name = format!("board/{col}/{}", p.cut);
                    let draft = ui
                        .drafts
                        .entry((
                            p.cut,
                            if col == "action" {
                                "action"
                            } else {
                                "dialogue"
                            },
                        ))
                        .or_insert_with(|| now.clone());
                    let hint = if col == "action" {
                        "Action"
                    } else {
                        "Dialogue"
                    };
                    f.text_field(&name, draft, hint, body.w);
                    // (put in once the field is left)
                    if !f.has_focus(&name) && draft.trim() != now.trim() {
                        acts.push(format!(
                            "{PREFIX}note {si} {} {col} {}",
                            p.cut,
                            draft.trim()
                        ));
                    }
                    if !more.is_empty() {
                        kit::text(
                            f,
                            &format!("+ {}", more.join(" · ")),
                            11.0,
                            kit::subtle(),
                            500,
                        );
                    }
                }
                let i = MOVES.iter().position(|m| m.0 == p.camera_move).unwrap_or(0);
                if f.button(
                    &format!("board/camera/{}", p.cut),
                    &format!("Camera: {} ›", MOVES[i].1),
                    Kind::Ghost,
                )
                .clicked
                {
                    let next = MOVES[(i + 1) % MOVES.len()].0;
                    acts.push(format!("{PREFIX}camera {si} {} {next}", p.cut));
                }
            });
        }
        // the pages, and what the last export did
        let foot = Rect::new(inner.x, inner.bottom() - 36.0, inner.w, 36.0);
        f.row_in(foot, 8.0, |f| {
            let pages = panels.len().div_ceil(shown).max(1);
            if f.button("board/prev", "‹", Kind::Secondary).clicked && ui.first >= shown {
                ui.first -= shown;
            }
            f.label(&format!(
                "Panels {}–{} of {} · page {} of {pages}",
                (ui.first + 1).min(panels.len()),
                (ui.first + shown).min(panels.len()),
                panels.len(),
                ui.first / shown + 1
            ));
            if f.button("board/next", "›", Kind::Secondary).clicked
                && ui.first + shown < panels.len()
            {
                ui.first += shown;
            }
            if !ui.note.is_empty() {
                f.label(&ui.note);
            }
        });
    });
    // (notes put in: the drafts follow the cut again)
    if !acts.iter().any(|a| a.contains(" note ")) {
        for p in &panels {
            for (col, now) in [("action", &p.action), ("dialogue", &p.dialogue)] {
                let name = format!("board/{col}/{}", p.cut);
                if !f.has_focus(&name)
                    && let Some(d) = ui.drafts.get_mut(&(
                        p.cut,
                        if col == "action" {
                            "action"
                        } else {
                            "dialogue"
                        },
                    ))
                {
                    *d = now.clone();
                }
            }
        }
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    if export {
        let name = format!("{} storyboard.pdf", s.cuts.open_scene().name).replace(['/', '\\'], "-");
        let a = dialog::ask(Ask {
            title: "Save the storyboard as PDF".into(),
            save: true,
            name: Some(name),
            filters: vec![("PDF".into(), vec!["*.pdf".into()])],
        });
        ASKED.with(|x| *x.borrow_mut() = Some(a));
    }
    // (the pictures are the engine's: kept as they are)
    ui.pics = std::mem::take(&mut s.storyboard.pics);
    ui.sigs = std::mem::take(&mut s.storyboard.sigs);
    s.storyboard = ui;
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
