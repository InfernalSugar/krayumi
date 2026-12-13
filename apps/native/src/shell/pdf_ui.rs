//! The PDF page picker (File › Import… or dropping a PDF): which page, at what resolution,
//! as a new layer or as a new project.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::pdf_in::{AS_LAYER, AS_PROJECT, CANCEL, DPIS};
use crate::shell::kit;
use crate::state::{Action, State};

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut ui) = s.pdf.clone() else {
        return;
    };
    let (w, h) = (520.0, 345.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let mut act: Option<String> = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/PDF page", r);
        f.put(
            Quad::rect(r.x, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(r.inset(20.0), 10.0, |f| {
            f.heading("Bring in a PDF page");
            let n = ui.sizes.len();
            kit::text(
                f,
                &format!("{} · {n} page{}", ui.name, if n == 1 { "" } else { "s" }),
                13.0,
                kit::subtle(),
                500,
            );
            // the page: one back, one on (and the slider for a long document)
            kit::text(f, &format!("Page {} of {n}", ui.page + 1), 14.0, t.ink, 600);
            f.row(36.0, |f| {
                if kit::button(f, "pdf/previous", "‹ Back", Kind::Secondary, ui.page > 0) {
                    ui.page -= 1;
                }
                if kit::button(f, "pdf/next", "On ›", Kind::Secondary, ui.page + 1 < n) {
                    ui.page += 1;
                }
            });
            if n > 2 {
                let mut v = ui.page as f32;
                if f.slider("pdf/page", &mut v, 0.0, (n - 1) as f32, 480.0)
                    .changed
                {
                    ui.page = (v.round() as usize).min(n - 1);
                }
            }
            let names: Vec<String> = DPIS.iter().map(|d| format!("{d} ppi")).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut k = ui.dpi.min(3);
            if f.tabs("pdf/dpi", &names, &mut k).changed {
                ui.dpi = k;
            }
            let (pw, ph) = ui.sizes[ui.page.min(n - 1)];
            let (px, py) = ui.pixels();
            kit::text(
                f,
                &format!(
                    "{:.0} × {:.0} mm, drawn {px} × {py} px",
                    pw / 72.0 * 25.4,
                    ph / 72.0 * 25.4
                ),
                13.0,
                t.ink,
                500,
            );
            f.row(40.0, |f| {
                let busy = ui.busy;
                if kit::button(f, "pdf/layer", "As a layer", Kind::Primary, !busy) {
                    act = Some(AS_LAYER.into());
                }
                if kit::button(f, "pdf/project", "As a new project", Kind::Secondary, !busy) {
                    act = Some(AS_PROJECT.into());
                }
                if f.button("pdf/cancel", "Cancel", Kind::Secondary).clicked
                    || crate::shell::kit::esc(f)
                {
                    act = Some(CANCEL.into());
                }
            });
            if ui.busy {
                kit::text(f, "Drawing the page…", 12.0, kit::subtle(), 500);
            }
        });
    });
    if let Some(p) = s.pdf.as_mut() {
        (p.page, p.dpi) = (ui.page, ui.dpi);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}
