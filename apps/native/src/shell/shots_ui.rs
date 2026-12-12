//! The Shot board window (S23-T20): the whole film's progress (a bar by status, how many
//! cuts are done, how far along it is), the status filter, every cut as a card (its first
//! frame, scene and name, length, status, who's on it), and under them the picked cut's
//! status, note and assignee to change, and Open this cut.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::board;
use crate::shell::engine::shots::{self, CLOSE, COLOURS, LABELS, PREFIX, STATUS, THUMB};
use crate::shell::kit;
use crate::state::{Action, State};

/// Cards a row.
const COLS: usize = 6;

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    if !s.shots.open {
        return;
    }
    let all = shots::shots(s);
    let shown = shots::shown(s);
    let (done, counts, share) = shots::progress(&all);
    let fps = s.fps.max(1);
    let w = (area.w - 32.0).min(1120.0);
    let h = (area.h - 32.0).min(800.0);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        area.y + (area.h - h) / 2.0,
        w,
        h,
    );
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
        // the filter
        let mut items: Vec<String> = vec![format!("All {}", all.len())];
        items.extend(LABELS.iter().zip(counts).map(|(l, c)| format!("{l} {c}")));
        let refs: Vec<&str> = items.iter().map(String::as_str).collect();
        let mut fi = ui.filter.map_or(0, |i| i + 1);
        if kit::choices(
            f,
            "shots/filter",
            Rect::new(inner.x, inner.y + 66.0, inner.w, 36.0),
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
        let detail_h = 150.0;
        let grid = Rect::new(
            inner.x,
            inner.y + 110.0,
            inner.w,
            inner.h - 110.0 - detail_h - 8.0,
        );
        let gap = 10.0;
        let cw = (grid.w - gap * (COLS as f32 - 1.0)) / COLS as f32;
        let pic_h = cw * THUMB.1 as f32 / THUMB.0 as f32;
        let ch = pic_h + 62.0;
        let rows_fit = ((grid.h + gap) / (ch + gap)).floor().max(1.0) as usize;
        let rows = shown.len().div_ceil(COLS);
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
            .take(rows_fit * COLS)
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
                    "{}{}",
                    board::length_words(sh.frames, fps),
                    if sh.assignee.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", sh.assignee)
                    }
                ),
                11.0,
                kit::subtle(),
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
                    f.text_field("shots/note", &mut ui.note, "A note on this cut", d.w * 0.62);
                    f.text_field("shots/who", &mut ui.who, "Who's on it", d.w * 0.3);
                });
            },
        );
    });
    if missing {
        // (the pictures come a few a frame)
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(30));
    }
    if f.escape_pressed() && !f.has_focus("shots/note") && !f.has_focus("shots/who") {
        acts.push(CLOSE.into());
    }
    ui.pics = std::mem::take(&mut s.shots.pics);
    s.shots = ui;
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
