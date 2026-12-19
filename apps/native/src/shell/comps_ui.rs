//! The layer comps card (Layers menu → Layer comps…): each comp's name (typed in place),
//! Show (applies it, one undo step), Update (it takes how the layers show now) and ✕; New
//! comp keeps how the layers show now. (The engine does the work:
//! [`crate::shell::engine::comps`].)

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 420.0;
const PAD: f32 = 16.0;
/// What the card's actions say to the engine (`… <index>`).
pub const ADD: &str = "Comps: add";
pub const APPLY: &str = "Comps: apply ";
pub const UPDATE: &str = "Comps: update ";

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.comps_ui {
        return;
    }
    let rows = s.comps.len().max(1) as f32;
    let h = (PAD * 2.0 + 30.0 + 40.0 + rows * 44.0 + 52.0).min(f.window().h - 16.0);
    let win = f.window();
    let y = (card.bottom() - h - 16.0).max(win.y + 8.0);
    let rect = Rect::new(card.x + 16.0, y, W, h);
    let mut acts: Vec<String> = Vec::new();
    let mut delete: Option<usize> = None;
    let mut close = false;
    let on = s.comp_on;
    let comps = &mut s.comps;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Layer comps", rect);
        f.put(
            Quad::rect(
                rect.x + 2.0,
                rect.y + 8.0,
                rect.w,
                rect.h,
                alpha(t.ink, 0.14),
            )
            .radius(22.0)
            .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(rect.inset(PAD), 8.0, |f| {
            f.heading("Layer comps");
            let note = if comps.is_empty() {
                "None yet: New comp keeps which layers show, their opacity and blend mode."
            } else {
                "Show puts the layers back as the comp keeps them (one undo step)."
            };
            let l = f.lay_out(note, &Style::body(13.0, kit::subtle()), Some(W - 2.0 * PAD));
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            let iw = W - 2.0 * PAD;
            for (i, c) in comps.iter_mut().enumerate() {
                f.row(36.0, |f| {
                    f.text_field(&format!("comps/name-{i}"), &mut c.name, "Name", iw - 196.0);
                    let kind = if on == Some(i) {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    };
                    if f.button(&format!("comps/apply-{i}"), "Show", kind).clicked {
                        acts.push(format!("{APPLY}{i}"));
                    }
                    if f.button(&format!("comps/update-{i}"), "Update", Kind::Ghost)
                        .clicked
                    {
                        acts.push(format!("{UPDATE}{i}"));
                    }
                    if f.button(&format!("comps/delete-{i}"), "✕", Kind::Ghost)
                        .clicked
                    {
                        delete = Some(i);
                    }
                });
            }
            f.row(36.0, |f| {
                if f.button("comps/add", "New comp", Kind::Secondary).clicked {
                    acts.push(ADD.into());
                }
                if f.button("comps/close", "Done", Kind::Primary).clicked
                    || crate::shell::kit::esc(f)
                {
                    close = true;
                }
            });
        });
    });
    for c in &mut s.comps {
        c.name = c.name.chars().take(60).collect();
    }
    if let Some(i) = delete
        && i < s.comps.len()
    {
        s.comps.remove(i);
        s.comp_on = match s.comp_on {
            Some(j) if j == i => None,
            Some(j) if j > i => Some(j - 1),
            o => o,
        };
        s.project.unsaved = true;
    }
    s.actions.extend(acts.into_iter().map(Action::Other));
    if close {
        s.comps_ui = false;
    }
}
