//! The Colour script window (S23-T30): the whole film's colour band across the top, then
//! every cut's pictures in film order (a scene a row, wrapped), each with its average colour
//! under it; how many pictures a cut; Export picture… and Close. A picture picked goes to its
//! cut and frame.

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::dialog::{self, Ask, Asked};
use crate::shell::engine::colour_script::{self, CLOSE, PER, PREFIX, THUMB};
use crate::shell::kit;
use crate::state::{Action, State};

/// Pictures a row.
const COLS: usize = 8;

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
            .is_none_or(|e| !e.eq_ignore_ascii_case("png"))
        {
            path.set_extension("png");
        }
        s.actions.push(Action::Other(format!(
            "{PREFIX}png {}",
            path.to_string_lossy()
        )));
    }
}

fn rgba(c: [u8; 3]) -> [f32; 4] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        1.0,
    ]
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    poll(f, s);
    if !s.colour_script.open {
        return;
    }
    let mut ui = s.colour_script.clone();
    let samples = colour_script::samples(s, ui.per);
    let band = colour_script::band(s);
    let cut_count: usize = s.cuts.scenes.iter().map(|sc| sc.cuts.len()).sum();
    let names: Vec<(String, Vec<String>)> = s
        .cuts
        .scenes
        .iter()
        .map(|sc| {
            (
                sc.name.clone(),
                sc.cuts.iter().map(|c| c.name.clone()).collect(),
            )
        })
        .collect();
    // (a scene starts a new row)
    let mut rows: Vec<Vec<colour_script::Sample>> = Vec::new();
    let mut last = usize::MAX;
    for sm in &samples {
        if sm.scene != last || rows.last().is_none_or(|r| r.len() == COLS) {
            rows.push(Vec::new());
            last = sm.scene;
        }
        if let Some(r) = rows.last_mut() {
            r.push(*sm);
        }
    }
    let w = (area.w - 32.0).min(1120.0);
    // (down over the timeline where the canvas is short)
    let h = kit::card_room(f).min(760.0);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        kit::card_centre_y(f, area, h),
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let mut export = false;
    let mut missing = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Colour script", r);
        kit::card_seen(r);
        kit::glass(f, r, kit::WINDOW_RADIUS);
        let (inner, shut) =
            crate::shell::panel::window_head(f, r, "Colour script", "colour-script/x");
        if shut {
            acts.push(CLOSE.into());
        }
        let l = f.lay_out(
            &format!(
                "{cut_count} cut{} · the whole film's colour, in order",
                if cut_count == 1 { "" } else { "s" }
            ),
            &Style::body(13.0, kit::subtle()).weight(600),
            Some((inner.w - 380.0).max(100.0)),
        );
        f.put_text(&l, inner.x, inner.y + (36.0 - l.height) / 2.0);
        // pictures a cut
        let mut per = (ui.per.clamp(1, colour_script::MOST_PER) - 1) as usize;
        if kit::choices(
            f,
            "colour-script/per",
            Rect::new(inner.right() - 360.0, inner.y, 360.0, 36.0),
            &["1 a cut", "2 a cut", "3 a cut", "4 a cut"],
            &mut per,
        ) {
            acts.push(format!("{PER}{}", per + 1));
        }
        // the film's band
        let bar = Rect::new(inner.x, inner.y + 52.0, inner.w, 34.0);
        f.put(Quad::rect(bar.x, bar.y, bar.w, bar.h, kit::well()).radius(8.0));
        let mut bx = bar.x;
        for (c, share) in &band {
            let bw = bar.w * share;
            if let Some(c) = c {
                f.put(Quad::rect(bx, bar.y, (bw + 0.5).max(1.0), bar.h, rgba(*c)));
            } else {
                missing = true;
            }
            bx += bw;
        }
        f.name_rect("colour-script/band", bar);
        let l = f.lay_out(
            "Start of the film",
            &Style::body(11.0, kit::subtle()).weight(600),
            None,
        );
        f.put_text(&l, bar.x, bar.bottom() + 4.0);
        let l = f.lay_out("End", &Style::body(11.0, kit::subtle()).weight(600), None);
        f.put_text(&l, bar.right() - l.width, bar.bottom() + 4.0);
        // the pictures
        let foot = 44.0 + 18.0 + 12.0;
        let grid = Rect::new(
            inner.x,
            bar.bottom() + 24.0,
            inner.w,
            inner.bottom() - bar.bottom() - 24.0 - foot,
        );
        let gap = 8.0;
        let cw = (grid.w - gap * (COLS as f32 - 1.0)) / COLS as f32;
        let pic_h = cw * THUMB.1 as f32 / THUMB.0 as f32;
        let ch = pic_h + 34.0;
        let rows_fit = ((grid.h + gap) / (ch + gap)).floor().max(1.0) as usize;
        ui.row = ui.row.min(rows.len().saturating_sub(rows_fit));
        for (rr, row) in rows.iter().enumerate().skip(ui.row).take(rows_fit) {
            let y = grid.y + (rr - ui.row) as f32 * (ch + gap);
            for (c, sm) in row.iter().enumerate() {
                let cell = Rect::new(grid.x + c as f32 * (cw + gap), y, cw, ch);
                let open = (sm.scene, sm.cut) == (s.cuts.scene, s.cuts.cut);
                f.put(
                    Quad::rect(cell.x, cell.y, cell.w, cell.h, kit::well())
                        .radius(10.0)
                        .border(if open { 2.0 } else { 0.0 }, t.coral),
                );
                let pic = Rect::new(cell.x + 4.0, cell.y + 4.0, cw - 8.0, pic_h - 8.0);
                let key = (sm.scene, sm.cut, sm.frame);
                match s.colour_script.pics.get(&key) {
                    Some(p) => {
                        f.picture(
                            &format!("colour-script/pic/{}/{}/{}", key.0, key.1, key.2),
                            THUMB.0,
                            THUMB.1,
                            &p.px,
                            pic,
                        );
                        // its main colours, each as wide as its share
                        let mut mx = pic.x;
                        for (c, share) in &p.main {
                            let mw = pic.w * share;
                            f.put(Quad::rect(mx, pic.bottom() + 3.0, mw, 10.0, rgba(*c)));
                            mx += mw;
                        }
                        if p.main.is_empty() {
                            f.put(
                                Quad::rect(pic.x, pic.bottom() + 3.0, pic.w, 10.0, rgba(p.colour))
                                    .radius(3.0),
                            );
                        }
                    }
                    None => {
                        missing = true;
                        f.put(
                            Quad::rect(pic.x, pic.y, pic.w, pic.h, alpha(t.ink, 0.06)).radius(6.0),
                        );
                    }
                }
                let (scene, cuts) = &names[sm.scene];
                let label = format!(
                    "{} · {}{}",
                    crate::shell::strips::ellipsize(scene, 10),
                    crate::shell::strips::ellipsize(&cuts[sm.cut], 10),
                    if ui.per > 1 {
                        format!(" · f{}", sm.frame + 1)
                    } else {
                        String::new()
                    }
                );
                let l = f.lay_out(
                    &label,
                    &Style::body(10.5, t.ink).weight(600),
                    Some(cw - 8.0),
                );
                f.put_text(&l, cell.x + 5.0, pic.bottom() + 16.0);
                let name = format!("colour-script/go/{}/{}/{}", key.0, key.1, key.2);
                let res = f.interact(id(&name), cell);
                f.name_rect(&name, cell);
                f.describe(
                    &name,
                    krayumi_ui::a11y::Role::Button,
                    &format!("Go to {scene}, {}, frame {}", cuts[sm.cut], sm.frame + 1),
                );
                if res.clicked {
                    acts.push(format!("{PREFIX}go {} {} {}", key.0, key.1, key.2));
                }
            }
        }
        // the foot: rows, export, close
        let fy = inner.bottom() - 44.0;
        f.put(Quad::rect(r.x, fy - 18.0, r.w, 1.0, t.line));
        if rows.len() > rows_fit {
            if kit::pill(
                f,
                "colour-script/up",
                Rect::new(inner.x, fy, 44.0, 44.0),
                "‹",
                Kind::Secondary,
                ui.row > 0,
            ) {
                ui.row = ui.row.saturating_sub(rows_fit);
            }
            if kit::pill(
                f,
                "colour-script/down",
                Rect::new(inner.x + 52.0, fy, 44.0, 44.0),
                "›",
                Kind::Secondary,
                ui.row + rows_fit < rows.len(),
            ) {
                ui.row += rows_fit;
            }
            let l = f.lay_out(
                &format!(
                    "Rows {}–{} of {}",
                    ui.row + 1,
                    (ui.row + rows_fit).min(rows.len()),
                    rows.len()
                ),
                &Style::body(12.0, kit::subtle()).weight(600),
                None,
            );
            f.put_text(&l, inner.x + 108.0, fy + 14.0);
        }
        if !ui.note.is_empty() {
            let l = f.lay_out(
                &ui.note,
                &Style::body(12.0, kit::subtle()).weight(500),
                Some(inner.w - 520.0),
            );
            f.put_text(&l, inner.x + 250.0, fy + 14.0);
        }
        if kit::pill(
            f,
            "colour-script/export",
            Rect::new(inner.right() - 270.0, fy, 170.0, 44.0),
            "Export picture…",
            Kind::Primary,
            true,
        ) {
            export = true;
        }
        if kit::pill(
            f,
            "colour-script/close",
            Rect::new(inner.right() - 92.0, fy, 92.0, 44.0),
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
    if missing {
        // (the engine makes the rest a few a frame)
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(30));
    }
    if export {
        let a = dialog::ask(Ask {
            title: "Save the colour script as a picture".into(),
            save: true,
            name: Some("colour script.png".into()),
            filters: vec![("PNG picture".into(), vec!["*.png".into()])],
        });
        ASKED.with(|x| *x.borrow_mut() = Some(a));
    }
    s.colour_script.row = ui.row;
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
