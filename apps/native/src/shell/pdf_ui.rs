//! The PDF page picker (File › Import… or dropping a PDF): which page, at what resolution,
//! as a new layer or as a new project.

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::pdf_in::{AS_LAYER, AS_PROJECT, CANCEL, DPIS};
use crate::shell::kit;
use crate::state::{Action, State};

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut ui) = s.pdf.clone() else {
        return;
    };
    let w = 520.0;
    let h = kit::card_h(f, "window/PDF page", 380.0);
    let r = Rect::new(
        win.x + (win.w - w) / 2.0,
        win.y + ((win.h - h) / 2.0).max(16.0),
        w,
        h,
    );
    let mut act: Option<String> = None;
    let x = kit::card(f, "window/PDF page", r, "Bring in a PDF page", |f| {
        let n = ui.sizes.len();
        kit::text(
            f,
            &format!("{} · {n} page{}", ui.name, if n == 1 { "" } else { "s" }),
            14.0,
            kit::subtle(),
            500,
        );
        // the page: one back, one on (and the slider for a long document)
        let lr = f.alloc(0.0, 44.0);
        kit::put_line(
            f,
            &format!("Page {} of {n}", ui.page + 1),
            lr.x,
            lr.y + 12.0,
            15.0,
            f.theme().ink,
            600,
            None,
        );
        let bw = 96.0;
        if kit::pill(
            f,
            "pdf/previous",
            Rect::new(lr.right() - 2.0 * bw - 10.0, lr.y, bw, 44.0),
            "‹ Back",
            Kind::Secondary,
            ui.page > 0,
        ) {
            ui.page -= 1;
        }
        if kit::pill(
            f,
            "pdf/next",
            Rect::new(lr.right() - bw, lr.y, bw, 44.0),
            "On ›",
            Kind::Secondary,
            ui.page + 1 < n,
        ) {
            ui.page += 1;
        }
        if n > 2 {
            let mut v = ui.page as f32;
            let sw = f.remaining().w;
            if f.slider("pdf/page", &mut v, 0.0, (n - 1) as f32, sw)
                .changed
            {
                ui.page = (v.round() as usize).min(n - 1);
            }
        }
        let names: Vec<String> = DPIS.iter().map(|d| format!("{d} ppi")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut k = ui.dpi.min(3);
        if kit::labelled_choices(f, "pdf/dpi", "Sharpness", &names, &mut k) {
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
            14.0,
            kit::subtle(),
            500,
        );
        if ui.busy {
            kit::text(f, "Drawing the page…", 13.0, kit::subtle(), 500);
        }
        match kit::footer(
            f,
            &[
                ("pdf/cancel", "Cancel", Kind::Secondary),
                ("pdf/project", "As a new project", Kind::Secondary),
                ("pdf/layer", "As a layer", Kind::Primary),
            ],
        ) {
            Some(0) => act = Some(CANCEL.into()),
            Some(1) if !ui.busy => act = Some(AS_PROJECT.into()),
            Some(2) if !ui.busy => act = Some(AS_LAYER.into()),
            _ => {}
        }
    });
    if x || kit::esc(f) {
        act = Some(CANCEL.into());
    }
    if let Some(p) = s.pdf.as_mut() {
        (p.page, p.dpi) = (ui.page, ui.dpi);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}
