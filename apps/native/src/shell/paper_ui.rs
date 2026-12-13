//! The Paper animation window (S23-T12), from the Cut tray's menu: a folder of scans or
//! photos of drawings on pegged paper, lined up by their pegs and cleaned into frames. The
//! settings (pegs, holds, how faint is paper, dirt size, coloured pencil dropped) show at
//! once on the first two pictures, one over the other as the onion skin would show them,
//! so a wobble shows as a doubled line.

use std::cell::RefCell;

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::dialog::{self, Asked};
use crate::shell::engine::paper::{CLOSE, DROPS, PREFIX, PREVIEW};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 720.0;
const H: f32 = 560.0;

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
    if let Some(p) = ans {
        s.actions.push(Action::Other(format!(
            "{PREFIX}folder {}",
            p.to_string_lossy()
        )));
    }
}

/// The two previews, the second over the first, faintly coloured as onion skin: lined up,
/// they show as one line.
fn both(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = vec![255u8; a.len()];
    for ((o, p), q) in out.chunks_mut(4).zip(a.chunks(4)).zip(b.chunks(4)) {
        // the first in red, the second in blue, over white (where both: dark)
        let (ka, kb) = (p[3] as f32 / 255.0, q[3] as f32 / 255.0);
        let r = 255.0 * (1.0 - kb) * (1.0 - 0.2 * ka);
        let g = 255.0 * (1.0 - 0.75 * ka) * (1.0 - 0.75 * kb);
        let bl = 255.0 * (1.0 - ka) * (1.0 - 0.2 * kb);
        o.copy_from_slice(&[r as u8, g as u8, bl as u8, 255]);
    }
    out
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    poll(f, s);
    if !s.paper.open {
        return;
    }
    let r = Rect::new(
        area.x + (area.w - W) / 2.0,
        area.y + (area.h - H.min(area.h - 32.0)) / 2.0,
        W,
        H.min(area.h - 32.0),
    );
    let mut ui = s.paper.clone();
    let mut acts: Vec<String> = Vec::new();
    let mut choose = false;
    let preview = ui.preview.as_ref().map(|(a, b)| both(a, b));
    let waiting = !ui.files.is_empty() && ui.preview_of != Some(ui.opts);
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Paper animation", r);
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
        // left: the settings; right: the preview
        let left = Rect::new(inner.x, inner.y, 330.0, inner.h);
        f.column_in(left, 8.0, |f| {
            f.heading("Paper animation");
            let folder = ui
                .folder
                .as_ref()
                .map_or_else(|| "No folder yet".to_string(), |d| d.display().to_string());
            kit::text(
                f,
                &crate::shell::strips::ellipsize(&folder, 44),
                12.0,
                kit::subtle(),
                600,
            );
            if f.button("paper/folder", "Choose a folder of scans…", Kind::Secondary)
                .clicked
            {
                choose = true;
            }
            f.toggle("paper/pegs", "Line up by the peg holes", &mut ui.opts.pegs);
            let mut hold = (ui.opts.hold.clamp(1, 3) - 1) as usize;
            if f.tabs(
                "paper/hold",
                &["On ones", "On twos", "On threes"],
                &mut hold,
            )
            .changed
            {
                ui.opts.hold = hold as u32 + 1;
            }
            kit::text(
                f,
                &format!(
                    "Paper and smudges: fainter than {:.0}% goes",
                    ui.opts.threshold * 100.0
                ),
                12.0,
                t.ink,
                600,
            );
            f.slider("paper/threshold", &mut ui.opts.threshold, 0.0, 0.8, 290.0);
            let mut dirt = ui.opts.dirt as f32;
            kit::text(
                f,
                &format!("Dirt smaller than {} px goes", ui.opts.dirt),
                12.0,
                t.ink,
                600,
            );
            if f.slider("paper/dirt", &mut dirt, 0.0, 40.0, 290.0).changed {
                ui.opts.dirt = dirt.round() as u32;
            }
            let i = ui.opts.drop.min(DROPS.len() - 1);
            if f.button(
                "paper/drop",
                &format!("Drop out: {} ›", DROPS[i]),
                Kind::Ghost,
            )
            .clicked
            {
                ui.opts.drop = (i + 1) % DROPS.len();
            }
            if !ui.note.is_empty() {
                kit::text(f, &ui.note, 12.0, t.ink, 600);
            }
            f.row(40.0, |f| {
                if f.button("paper/import", "Import as frames", Kind::Primary)
                    .clicked
                {
                    acts.push(format!("{PREFIX}import"));
                }
                if f.button("paper/close", "Cancel", Kind::Ghost).clicked {
                    acts.push(CLOSE.into());
                }
            });
        });
        let pv = Rect::new(
            left.right() + 16.0,
            inner.y + 44.0,
            inner.right() - left.right() - 16.0,
            0.0,
        );
        let ph = pv.w * PREVIEW.1 as f32 / PREVIEW.0 as f32;
        let pv = Rect::new(pv.x, pv.y, pv.w, ph);
        f.put(Quad::rect(pv.x, pv.y, pv.w, pv.h, kit::well()).radius(12.0));
        if let Some(px) = &preview {
            f.picture("paper/preview", PREVIEW.0, PREVIEW.1, px, pv);
        }
        let say = if ui.files.is_empty() {
            "Choose a folder: its first two pictures show here, cleaned and lined up."
        } else if waiting {
            "Working on the preview…"
        } else {
            "The first picture in red, the second in blue: lined up, they make one dark line."
        };
        let l = f.lay_out(
            say,
            &krayumi_ui::text::Style::body(12.0, kit::subtle()),
            Some(pv.w),
        );
        f.put_text(&l, pv.x, pv.bottom() + 8.0);
    });
    if choose {
        let a = dialog::ask_folder("A folder of scans or photos, one picture a drawing");
        ASKED.with(|x| *x.borrow_mut() = Some(a));
    }
    if waiting {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    s.paper.opts = ui.opts;
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
