//! The Manga panels window (beside the canvas): make a page, then cut and move its panels
//! on the canvas; the gutter, the margin and each panel's border.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::panels::{BORDER, CLOSE, GUTTER, MARGIN, PAGE};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 340.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.panels_ui.open {
        return;
    }
    let page = s.page.clone();
    let h: f32 = if page.is_some() { 470.0 } else { 300.0 };
    let r = Rect::new(
        card.right() - W - 16.0,
        card.y + 16.0,
        W,
        h.min(card.h - 32.0),
    );
    let mut ui = s.panels_ui.clone();
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Manga panels", r);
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
        f.column_in(r.inset(18.0), 10.0, |f| {
            f.heading("Manga panels");
            let iw = W - 36.0;
            match &page {
                None => {
                    kit::text(
                        f,
                        "A page of panels: one to start, then drag across it on the canvas to cut it.",
                        12.0,
                        kit::subtle(),
                        500,
                    );
                    kit::text(f, &format!("Margin: {} px", ui.margin.round()), 13.0, t.ink, 600);
                    f.slider("panels/margin-new", &mut ui.margin, 0.0, 200.0, iw);
                    ui.margin = ui.margin.round();
                    kit::text(f, &format!("Gutter: {} px", ui.gutter.round()), 13.0, t.ink, 600);
                    f.slider("panels/gutter-new", &mut ui.gutter, 0.0, 80.0, iw);
                    ui.gutter = ui.gutter.round();
                    if f.button("panels/page", "Make a page", Kind::Primary).clicked {
                        acts.push(PAGE.into());
                    }
                }
                Some(p) => {
                    kit::text(
                        f,
                        &format!(
                            "{} panel{}. Drag across a panel to cut it, drag a gutter to move it, tap a panel to pick it.",
                            p.panels.len(),
                            if p.panels.len() == 1 { "" } else { "s" }
                        ),
                        12.0,
                        kit::subtle(),
                        500,
                    );
                    f.toggle("panels/cutting", "Cut and move on the canvas", &mut ui.cutting);
                    let mut g = p.gutter;
                    kit::text(f, &format!("Gutter: {} px", g.round()), 13.0, t.ink, 600);
                    if f.slider("panels/gutter", &mut g, 0.0, 80.0, iw).changed {
                        acts.push(format!("{GUTTER}{}", g.round()));
                    }
                    let mut m = p.margin;
                    kit::text(f, &format!("Margin: {} px", m.round()), 13.0, t.ink, 600);
                    if f.slider("panels/margin", &mut m, 0.0, 200.0, iw).changed {
                        acts.push(format!("{MARGIN}{}", m.round()));
                    }
                    let names: Vec<String> =
                        (1..=p.panels.len()).map(|n| n.to_string()).collect();
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    let mut k = ui.picked.min(p.panels.len().saturating_sub(1));
                    kit::text(f, "Panel", 13.0, t.ink, 600);
                    if f.tabs("panels/picked", &names, &mut k).changed {
                        ui.picked = k;
                    }
                    if let Some(pl) = p.panels.get(k) {
                        let mut bw = pl.width;
                        kit::text(f, &format!("Border: {} px", bw.round()), 13.0, t.ink, 600);
                        if f.slider("panels/border", &mut bw, 0.0, 30.0, iw).changed {
                            acts.push(format!("{BORDER}{k} {}", bw.round().max(0.5)));
                        }
                    }
                }
            }
            if f.button("panels/close", "Done", Kind::Secondary).clicked || crate::shell::kit::esc(f) {
                acts.push(CLOSE.into());
            }
        });
    });
    s.panels_ui.margin = ui.margin;
    s.panels_ui.gutter = ui.gutter;
    s.panels_ui.cutting = ui.cutting;
    s.panels_ui.picked = ui.picked;
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
