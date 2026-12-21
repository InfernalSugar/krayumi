//! The Shot board window (S23-T20): the whole film's progress (a bar by status, how many
//! cuts are done, how far along it is), the status filter, every cut as a card (its first
//! frame, scene and name, length, status, who's on it), and under them the picked cut's
//! status, note and assignee to change, and Open this cut.
//!
//! Production tracking (S15-T13): Board or List, My shots, the week's report (done, behind
//! schedule, due), Export CSV…, each cut's due date (late ones marked) and its last status
//! changes under the picked cut.

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::board;
use crate::shell::engine::shots::{self, CLOSE, COLOURS, CSV, LABELS, PREFIX, STATUS, THUMB};
use crate::shell::kit;
use crate::state::{Action, State};

/// Cards a row.
const COLS: usize = 6;

/// A row of the list (px).
const LIST_ROW: f32 = 34.0;

thread_local! {
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

/// Export CSV…'s answer, once given: the board saved there.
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
            .is_none_or(|e| !e.eq_ignore_ascii_case("csv"))
        {
            path.set_extension("csv");
        }
        s.actions
            .push(Action::Other(format!("{CSV}{}", path.to_string_lossy())));
    }
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    if !s.shots.open {
        return;
    }
    poll(f, s);
    let all = shots::shots(s);
    let today = shots::today();
    let (done_week, late, soon) = shots::report(&all, shots::now(), today);
    let me = shots::me(s);
    let mut export = false;
    let shown = shots::shown(s);
    let (done, counts, share) = shots::progress(&all);
    let fps = s.fps.max(1);
    let w = (area.w - 32.0).min(1120.0);
    // (the window's height below the top clusters: never cut short, #1161)
    let top = kit::card_top(f, area);
    let h = (f.window().bottom() - 8.0 - top).min(800.0);
    let r = Rect::new(area.x + (area.w - w) / 2.0, top, w, h);
    let mut ui = s.shots.clone();
    let picked = ui
        .picked
        .and_then(|k| all.iter().find(|sh| (sh.scene, sh.cut) == k))
        .cloned();
    let mut acts: Vec<String> = Vec::new();
    // the note and assignee as typed: put in once their field is left (a change made
    // meanwhile by someone drawing together shows, unless it's being typed over)
    if let Some(p) = &picked {
        let k = (p.scene, p.cut);
        if ui.drafts_of != Some(k) {
            ui.note = p.note.clone();
            ui.note_was = p.note.clone();
            ui.who = p.assignee.clone();
            ui.who_was = p.assignee.clone();
            ui.due = p.due.clone();
            ui.due_was = p.due.clone();
            ui.drafts_of = Some(k);
        } else {
            for (field, draft, was, now, word) in [
                (
                    "shots/note",
                    &mut ui.note,
                    &mut ui.note_was,
                    &p.note,
                    "note",
                ),
                (
                    "shots/who",
                    &mut ui.who,
                    &mut ui.who_was,
                    &p.assignee,
                    "who",
                ),
                ("shots/due", &mut ui.due, &mut ui.due_was, &p.due, "due"),
            ] {
                if f.has_focus(field) {
                    continue;
                }
                if draft.trim() != was.trim() {
                    acts.push(format!("{PREFIX}{word} {} {} {}", k.0, k.1, draft.trim()));
                    *was = draft.trim().to_string();
                } else if draft != now {
                    *draft = now.clone();
                    *was = now.clone();
                }
            }
        }
    }
    let mut missing = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Shot board", r);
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
        let inner = r.inset(18.0);
        // the header: title, progress, close
        f.row_in(Rect::new(inner.x, inner.y, inner.w, 40.0), 12.0, |f| {
            f.heading("Shot board");
            f.label(&format!(
                "{done} of {} cuts done · {:.0} % of the way",
                all.len(),
                share * 100.0
            ));
            if f.button("shots/close", "Close", Kind::Ghost).clicked {
                acts.push(CLOSE.into());
            }
        });
        // the bar: each status's share of the cuts
        let bar = Rect::new(inner.x, inner.y + 46.0, inner.w, 12.0);
        f.put(Quad::rect(bar.x, bar.y, bar.w, bar.h, kit::well()).radius(6.0));
        let n = all.len().max(1) as f32;
        let mut bx = bar.x;
        // (done first, from the left: what's left fills the rest)
        for i in (0..6).rev() {
            let bw = bar.w * counts[i] as f32 / n;
            if bw > 0.0 {
                f.put(Quad::rect(bx, bar.y, bw, bar.h, COLOURS[i]).radius(6.0));
                bx += bw;
            }
        }
        f.name_rect("shots/progress", bar);
        // production: board or list, my shots, the week's report, the CSV
        let ctl = Rect::new(inner.x, inner.y + 66.0, inner.w, 36.0);
        let mut view = usize::from(ui.list);
        if kit::choices(
            f,
            "shots/view",
            Rect::new(ctl.x, ctl.y, 180.0, ctl.h),
            &["Board", "List"],
            &mut view,
        ) {
            acts.push(format!(
                "{PREFIX}view {}",
                if view == 1 { "list" } else { "board" }
            ));
        }
        f.row_in(Rect::new(ctl.x + 192.0, ctl.y, 170.0, ctl.h), 8.0, |f| {
            let mut mine = ui.mine;
            if f.toggle("shots/mine", "My shots", &mut mine).changed {
                acts.push(format!("{PREFIX}mine {}", if mine { "on" } else { "off" }));
            }
        });
        let said = if ui.mine && me.is_empty() {
            "My shots needs your name: set it in Settings › Live collaboration.".to_string()
        } else if !ui.said.is_empty() {
            ui.said.clone()
        } else {
            format!("This week: {done_week} done · {late} behind schedule · {soon} due")
        };
        let rl = f.lay_out(
            &said,
            &krayumi_ui::text::Style::body(
                12.0,
                if late > 0 && ui.said.is_empty() {
                    t.coral
                } else {
                    kit::subtle()
                },
            )
            .weight(600),
            Some(ctl.w - 372.0 - 160.0),
        );
        f.put_text(&rl, ctl.x + 372.0, ctl.y + (ctl.h - rl.height) / 2.0);
        f.name_rect(
            "shots/report",
            Rect::new(ctl.x + 372.0, ctl.y, rl.width, ctl.h),
        );
        if kit::pill(
            f,
            "shots/csv",
            Rect::new(ctl.right() - 150.0, ctl.y, 150.0, ctl.h),
            "Export CSV…",
            Kind::Secondary,
            true,
        ) {
            export = true;
        }
        // the filter
        let mut items: Vec<String> = vec![format!("All {}", all.len())];
        items.extend(LABELS.iter().zip(counts).map(|(l, c)| format!("{l} {c}")));
        let refs: Vec<&str> = items.iter().map(String::as_str).collect();
        let mut fi = ui.filter.map_or(0, |i| i + 1);
        if kit::choices(
            f,
            "shots/filter",
            Rect::new(inner.x, inner.y + 108.0, inner.w, 36.0),
            &refs,
            &mut fi,
        ) {
            acts.push(format!(
                "{PREFIX}filter {}",
                if fi == 0 {
                    "all"
                } else {
                    ppstudio::SHOT_STATUSES[fi - 1]
                }
            ));
        }
        // the cards
        let detail_h = 196.0;
        let grid = Rect::new(
            inner.x,
            inner.y + 152.0,
            inner.w,
            inner.h - 152.0 - detail_h - 8.0,
        );
        let gap = 10.0;
        let cw = (grid.w - gap * (COLS as f32 - 1.0)) / COLS as f32;
        let pic_h = cw * THUMB.1 as f32 / THUMB.0 as f32;
        let ch = pic_h + 62.0;
        // (the list scrolls a cut at a time, under its heading row)
        let (rows_fit, rows) = if ui.list {
            (
                ((grid.h - LIST_ROW) / LIST_ROW).floor().max(1.0) as usize,
                shown.len(),
            )
        } else {
            (
                ((grid.h + gap) / (ch + gap)).floor().max(1.0) as usize,
                shown.len().div_ceil(COLS),
            )
        };
        ui.row = ui.row.min(rows.saturating_sub(rows_fit));
        if shown.is_empty() {
            let l = f.lay_out(
                "No cuts with this status.",
                &krayumi_ui::text::Style::body(13.0, kit::subtle()),
                None,
            );
            f.put_text(&l, grid.x, grid.y + 8.0);
        }
        for (k, sh) in shown
            .iter()
            .skip(ui.row * COLS)
            .take(if ui.list { 0 } else { rows_fit * COLS })
            .enumerate()
        {
            let (c, rr) = (k % COLS, k / COLS);
            let cell = Rect::new(
                grid.x + c as f32 * (cw + gap),
                grid.y + rr as f32 * (ch + gap),
                cw,
                ch,
            );
            let key = (sh.scene, sh.cut);
            let on = ui.picked == Some(key);
            f.put(
                Quad::rect(cell.x, cell.y, cell.w, cell.h, kit::well())
                    .radius(12.0)
                    .border(if on { 2.0 } else { 0.0 }, t.coral),
            );
            let pic = Rect::new(cell.x + 6.0, cell.y + 6.0, cw - 12.0, pic_h - 12.0);
            match s.shots.pics.get(&key) {
                Some((_, px)) if !px.is_empty() => {
                    f.picture(
                        &format!("shots/pic/{}/{}", key.0, key.1),
                        THUMB.0,
                        THUMB.1,
                        px,
                        pic,
                    );
                }
                _ => {
                    missing = true;
                    f.put(Quad::rect(pic.x, pic.y, pic.w, pic.h, alpha(t.ink, 0.06)).radius(6.0));
                }
            }
            let ty = pic.bottom() + 6.0;
            let line = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, y: f32| {
                let l = f.lay_out(
                    text,
                    &krayumi_ui::text::Style::body(size, c).weight(wt),
                    Some(cw - 16.0),
                );
                f.put_text(&l, cell.x + 8.0, y);
            };
            line(
                f,
                &format!("{} · {}", sh.scene_name, sh.name),
                12.0,
                t.ink,
                700,
                ty,
            );
            line(
                f,
                &format!(
                    "{}{}{}",
                    board::length_words(sh.frames, fps),
                    if sh.assignee.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", sh.assignee)
                    },
                    if sh.due.is_empty() {
                        String::new()
                    } else if shots::behind(sh, today) {
                        format!(" · late, due {}", sh.due)
                    } else {
                        format!(" · due {}", sh.due)
                    }
                ),
                11.0,
                if shots::behind(sh, today) {
                    t.coral
                } else {
                    kit::subtle()
                },
                500,
                ty + 17.0,
            );
            // its status
            let label = LABELS[sh.status];
            let tl = f.lay_out(
                label,
                &krayumi_ui::text::Style::body(10.0, [1.0; 4]).weight(800),
                None,
            );
            let pr = Rect::new(
                cell.x + 8.0,
                ty + 34.0,
                (tl.width + 16.0).min(cw - 16.0),
                18.0,
            );
            f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, COLOURS[sh.status]).radius(9.0));
            f.put_text(&tl, pr.x + 8.0, pr.y + (pr.h - tl.height) / 2.0);
            if !sh.note.is_empty() {
                f.put(Quad::rect(cell.right() - 16.0, ty + 39.0, 8.0, 8.0, t.coral).radius(4.0));
            }
            let name = format!("shots/cut/{}/{}", key.0, key.1);
            let res = f.interact(id(&name), cell);
            f.name_rect(&name, cell);
            if res.clicked {
                acts.push(format!("{PREFIX}pick {} {}", key.0, key.1));
            }
        }
        // the list: a row a cut
        if ui.list && !shown.is_empty() {
            const AT: [f32; 7] = [0.0, 0.28, 0.40, 0.56, 0.72, 0.82, 1.0];
            let span = grid.w - 20.0;
            let at = |i: usize| grid.x + 10.0 + span * AT[i];
            let wide = |i: usize| (span * (AT[i + 1] - AT[i]) - 10.0).max(10.0);
            for (i, head) in ["Cut", "Status", "Who", "Due", "Length", "Note"]
                .iter()
                .enumerate()
            {
                let l = crate::shell::header::fit(
                    f,
                    head,
                    &krayumi_ui::text::Style::body(11.0, kit::subtle()).weight(800),
                    wide(i),
                );
                f.put_text(&l, at(i), grid.y + (LIST_ROW - l.height) / 2.0);
            }
            for (k, sh) in shown.iter().skip(ui.row).take(rows_fit).enumerate() {
                let row = Rect::new(
                    grid.x,
                    grid.y + LIST_ROW * (k as f32 + 1.0),
                    grid.w,
                    LIST_ROW - 4.0,
                );
                let key = (sh.scene, sh.cut);
                let on = ui.picked == Some(key);
                f.put(
                    Quad::rect(row.x, row.y, row.w, row.h, kit::well())
                        .radius(8.0)
                        .border(if on { 2.0 } else { 0.0 }, t.coral),
                );
                let late = shots::behind(sh, today);
                let cells: [(String, [f32; 4], u16); 6] = [
                    (format!("{} · {}", sh.scene_name, sh.name), t.ink, 700),
                    (LABELS[sh.status].to_string(), COLOURS[sh.status], 800),
                    (sh.assignee.clone(), t.ink, 500),
                    if late {
                        (format!("{} · late", sh.due), t.coral, 800)
                    } else {
                        (sh.due.clone(), t.ink, 500)
                    },
                    (board::length_words(sh.frames, fps), kit::subtle(), 500),
                    (sh.note.replace('\n', " "), kit::subtle(), 500),
                ];
                for (i, (text, c, wt)) in cells.iter().enumerate() {
                    let l = crate::shell::header::fit(
                        f,
                        text,
                        &krayumi_ui::text::Style::body(12.0, *c).weight(*wt),
                        wide(i),
                    );
                    f.put_text(&l, at(i), row.y + (row.h - l.height) / 2.0);
                }
                let name = format!("shots/row/{}/{}", key.0, key.1);
                let res = f.interact(id(&name), row);
                f.name_rect(&name, row);
                if res.clicked {
                    acts.push(format!("{PREFIX}pick {} {}", key.0, key.1));
                }
            }
        }
        // the rows: up and down
        if rows > rows_fit {
            let sx = grid.right() - 64.0;
            if kit::pill(
                f,
                "shots/up",
                Rect::new(sx, grid.bottom() - 30.0, 30.0, 30.0),
                "↑",
                Kind::Secondary,
                ui.row > 0,
            ) {
                ui.row -= 1;
            }
            if kit::pill(
                f,
                "shots/down",
                Rect::new(sx + 34.0, grid.bottom() - 30.0, 30.0, 30.0),
                "↓",
                Kind::Secondary,
                ui.row + rows_fit < rows,
            ) {
                ui.row += 1;
            }
        }
        // the picked cut
        let d = Rect::new(inner.x, inner.bottom() - detail_h, inner.w, detail_h);
        f.put(Quad::rect(d.x, d.y, d.w, d.h, kit::well()).radius(14.0));
        let Some(p) = &picked else {
            return;
        };
        let head = f.lay_out(
            &format!(
                "{} · {} · {}",
                p.scene_name,
                p.name,
                board::length_words(p.frames, fps)
            ),
            &krayumi_ui::text::Style::body(14.0, t.ink).weight(800),
            Some(d.w - 200.0),
        );
        f.put_text(&head, d.x + 14.0, d.y + 18.0);
        if kit::pill(
            f,
            "shots/open",
            Rect::new(d.right() - 14.0 - 140.0, d.y + 10.0, 140.0, 32.0),
            "Open this cut",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{PREFIX}go {} {}", p.scene, p.cut));
        }
        f.column_in(
            Rect::new(d.x + 12.0, d.y + 48.0, d.w - 24.0, d.h - 56.0),
            8.0,
            |f| {
                f.row(34.0, |f| {
                    let mut st = p.status;
                    if f.tabs("shots/status", &LABELS, &mut st).changed {
                        acts.push(format!(
                            "{STATUS}{} {} {}",
                            p.scene,
                            p.cut,
                            ppstudio::SHOT_STATUSES[st]
                        ));
                    }
                });
                f.row(36.0, |f| {
                    f.text_field("shots/note", &mut ui.note, "A note on this cut", d.w * 0.5);
                    f.text_field("shots/who", &mut ui.who, "Who's on it", d.w * 0.24);
                    f.text_field("shots/due", &mut ui.due, "Due (YYYY-MM-DD)", d.w * 0.2);
                });
                // the last status changes, newest first
                let history = if p.log.is_empty() {
                    "No status changes yet.".to_string()
                } else {
                    p.log
                        .iter()
                        .rev()
                        .take(3)
                        .map(|l| {
                            let label = LABELS[shots::status_index(Some(l.status.as_str()))];
                            if l.who.is_empty() {
                                format!("{label} {}", shots::when(l.at))
                            } else {
                                format!("{label} {} by {}", shots::when(l.at), l.who)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("  ·  ")
                };
                f.row(22.0, |f| {
                    f.label(&history);
                });
            },
        );
    });
    if missing {
        // (the pictures come a few a frame)
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(30));
    }
    if f.escape_pressed()
        && !f.has_focus("shots/note")
        && !f.has_focus("shots/who")
        && !f.has_focus("shots/due")
    {
        acts.push(CLOSE.into());
    }
    if export {
        let a = dialog::ask(Ask {
            title: "Save the shot board as a CSV file".into(),
            save: true,
            name: Some("shots.csv".into()),
            filters: vec![("CSV file".into(), vec!["*.csv".into()])],
        });
        ASKED.with(|x| *x.borrow_mut() = Some(a));
    }
    ui.pics = std::mem::take(&mut s.shots.pics);
    s.shots = ui;
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
