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
    let w = W.min(area.w - 32.0);
    let h = kit::card_h(f, "window/Webtoon strips", H);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        kit::card_centre_y(f, area, h),
        w,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let mut ask = false;
    let closed = kit::card(f, "window/Webtoon strips", r, "Webtoon strips", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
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
        kit::text(f, &said, 14.0, kit::subtle(), 500);
        // the height
        let names: Vec<String> = HEIGHTS.iter().map(|h| format!("{h} px")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut hi = HEIGHTS.iter().position(|h| *h == ui.height).unwrap_or(1);
        if kit::labelled_choices(f, "webtoon/height", "Each strip at most", &refs, &mut hi) {
            acts.push(format!("{PREFIX}height {}", HEIGHTS[hi]));
        }
        let mut g = ui.gutters;
        if f.toggle_hint(
            "webtoon/gutters",
            "Cut in the gutters between panels",
            "",
            &mut g,
        )
        .changed
        {
            acts.push(format!("{PREFIX}gutters {}", if g { "on" } else { "off" }));
        }
        let mut j = ui.jpeg;
        if f.toggle_hint(
            "webtoon/jpeg",
            "JPEG instead of PNG",
            "Smaller files.",
            &mut j,
        )
        .changed
        {
            acts.push(format!("{PREFIX}jpeg {}", if j { "on" } else { "off" }));
        }
        // the strips, side by side, as they'll be cut
        let well = f.alloc(iw, 280.0);
        let well = Rect::new(well.x, well.y, iw, 280.0);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, alpha(t.ink, 0.06)).radius(16.0));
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
                    let l = f.lay_out(&num, &Style::body(12.0, kit::subtle()).weight(700), None);
                    f.put_text(&l, sx + (tw - l.width) / 2.0, well.bottom() - 20.0);
                }
                sx += tw + gap;
            }
            if n > fit {
                let l = f.lay_out(
                    &format!("+{} more", n - fit),
                    &Style::body(13.0, kit::subtle()).weight(700),
                    None,
                );
                f.put_text(&l, well.right() - 12.0 - l.width, well.bottom() - 20.0);
            }
        }
        if !ui.note.is_empty() {
            kit::text(f, &ui.note, 13.0, kit::subtle(), 600);
        }
        match kit::footer(
            f,
            &[
                ("webtoon/close", "Close", Kind::Secondary),
                (
                    "webtoon/export",
                    "Export…",
                    if n > 0 {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(_) if n > 0 => ask = true,
            _ => {}
        }
    });
    if closed {
        acts.push(CLOSE.into());
    }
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
