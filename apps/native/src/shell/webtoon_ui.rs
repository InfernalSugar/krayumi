//! The Webtoon strips card (S19-T17): the strip height, Cut in the gutters, PNG or JPEG,
//! the strips as they'll be cut (side by side, numbered; coral where a cut goes through a
//! panel), and Export… to a folder.

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::dialog::{self, Asked};
use crate::shell::engine::webtoon::{CLOSE, EXPORT, HEIGHTS, PREFIX};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 640.0;
const H: f32 = 600.0;

thread_local! {
    /// The folder asked for.
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

fn poll(f: &mut Frame, s: &mut State) {
    let ans = ASKED.with(|x| {
        let mut x = x.borrow_mut();
        let a = x.as_ref()?.answer();
        if a.is_some() {
            *x = None;
        }
        Some(a)
    });
    match ans {
        Some(None) => {
            f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
        }
        Some(Some(Some(dir))) => {
            s.actions
                .push(Action::Other(format!("{EXPORT}{}", dir.to_string_lossy())));
        }
        _ => {}
    }
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    poll(f, s);
    let Some(ui) = s.webtoon.clone() else {
        return;
    };
    let h = H.min(area.h - 16.0);
    let r = Rect::new(
        area.x + (area.w - W.min(area.w - 32.0)) / 2.0,
        area.y + (area.h - h) / 2.0,
        W.min(area.w - 32.0),
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let mut ask = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Webtoon strips", r);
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
            l.height
        };
        kit::card_title(f, "Webtoon strips", x, y);
        y += 28.0;
        let n = ui.cuts.len().saturating_sub(1);
        let said = format!(
            "{} × {} px, the frame shown: {n} strip{}{}",
            ui.canvas.0,
            ui.canvas.1,
            if n == 1 { "" } else { "s" },
            match ui.forced.len() {
                0 => String::new(),
                1 => " · 1 cut goes through a panel (no gutter fitted)".into(),
                k => format!(" · {k} cuts go through panels (no gutter fitted)"),
            }
        );
        y += put(f, &said, 12.0, kit::subtle(), 600, x, y) + 10.0;
        // the height
        put(f, "Each strip at most", 13.0, t.ink, 700, x, y + 8.0);
        let names: Vec<String> = HEIGHTS.iter().map(|h| format!("{h} px")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut hi = HEIGHTS.iter().position(|h| *h == ui.height).unwrap_or(1);
        if kit::choices(
            f,
            "webtoon/height",
            Rect::new(x + 150.0, y, iw - 150.0, 34.0),
            &refs,
            &mut hi,
        ) {
            acts.push(format!("{PREFIX}height {}", HEIGHTS[hi]));
        }
        y += 42.0;
        let mut g = ui.gutters;
        put(
            f,
            "Cut in the gutters between panels",
            13.0,
            t.ink,
            700,
            x,
            y + 8.0,
        );
        if kit::switch(
            f,
            "webtoon/gutters",
            Rect::new(x + iw - 60.0, y, 60.0, 32.0),
            &mut g,
        ) {
            acts.push(format!("{PREFIX}gutters {}", if g { "on" } else { "off" }));
        }
        y += 40.0;
        let mut j = ui.jpeg;
        put(
            f,
            "JPEG (smaller files) instead of PNG",
            13.0,
            t.ink,
            700,
            x,
            y + 8.0,
        );
        if kit::switch(
            f,
            "webtoon/jpeg",
            Rect::new(x + iw - 60.0, y, 60.0, 32.0),
            &mut j,
        ) {
            acts.push(format!("{PREFIX}jpeg {}", if j { "on" } else { "off" }));
        }
        y += 46.0;
        // the strips, side by side, as they'll be cut
        let well = Rect::new(x, y, iw, r.bottom() - 16.0 - 34.0 - 30.0 - y);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, alpha(t.ink, 0.06)).radius(12.0));
        f.name_rect("webtoon/strips", well);
        let (pw, ph) = ui.preview_size;
        if pw > 0 && ph > 0 && n > 0 && ui.canvas.1 > 0 {
            let k = ph as f32 / ui.canvas.1 as f32;
            let th = (well.h - 34.0).max(40.0);
            // (each strip as tall as the well allows, its width as the page's)
            let tallest = ui.cuts.windows(2).map(|p| p[1] - p[0]).max().unwrap_or(1) as f32;
            let scale = th / tallest;
            let tw = (ui.canvas.0 as f32 * scale).max(8.0);
            let gap = 10.0;
            let fit = (((well.w - 20.0 + gap) / (tw + gap)).floor() as usize).max(1);
            let mut sx = well.x + 10.0;
            for (i, pair) in ui.cuts.windows(2).enumerate().take(fit) {
                let (a, b) = (pair[0], pair[1]);
                let (ra, rb) = (
                    (a as f32 * k) as u32,
                    ((b as f32 * k).ceil() as u32).min(ph),
                );
                if rb > ra {
                    let part = &ui.preview[(ra * pw * 4) as usize..(rb * pw * 4) as usize];
                    let sh = (b - a) as f32 * scale;
                    let pr = Rect::new(sx, well.y + 10.0, tw, sh);
                    f.picture(&format!("webtoon/strip/{i}"), pw, rb - ra, part, pr);
                    // a cut through a panel: its edge in coral
                    if ui.forced.contains(&b) {
                        f.put(Quad::rect(pr.x, pr.bottom() - 2.0, pr.w, 3.0, t.coral));
                    }
                    f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, [0.0; 4]).border(1.0, t.line));
                    let num = format!("{:03}", i + 1);
                    let l = f.lay_out(&num, &Style::body(11.0, kit::subtle()).weight(700), None);
                    f.put_text(&l, sx + (tw - l.width) / 2.0, well.bottom() - 20.0);
                }
                sx += tw + gap;
            }
            if n > fit {
                put(
                    f,
                    &format!("+{} more", n - fit),
                    12.0,
                    kit::subtle(),
                    700,
                    well.right() - 80.0,
                    well.bottom() - 20.0,
                );
            }
        }
        if !ui.note.is_empty() {
            put(
                f,
                &ui.note,
                12.0,
                kit::subtle(),
                600,
                x,
                r.bottom() - 16.0 - 34.0 - 22.0,
            );
        }
        let by = r.bottom() - 16.0 - 34.0;
        if kit::pill(
            f,
            "webtoon/close",
            Rect::new(r.right() - 18.0 - 90.0, by, 90.0, 34.0),
            "Close",
            Kind::Secondary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
        let ew = kit::pill_width(f, "Export…");
        if kit::pill(
            f,
            "webtoon/export",
            Rect::new(r.right() - 18.0 - 90.0 - 8.0 - ew, by, ew, 34.0),
            "Export…",
            Kind::Primary,
            n > 0,
        ) {
            ask = true;
        }
    });
    if ask && ASKED.with(|x| x.borrow().is_none()) {
        let a = dialog::ask_folder("Where the webtoon strips go");
        ASKED.with(|x| *x.borrow_mut() = Some(a));
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
