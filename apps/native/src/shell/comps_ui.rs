//! The layer comps card (Layers menu → Layer comps…): each comp's name (typed in place),
//! Show (applies it, one undo step), Update (it takes how the layers show now) and ✕; New
//! comp keeps how the layers show now. (The engine does the work:
//! [`crate::shell::engine::comps`].)

use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 448.0;
/// What the card's actions say to the engine (`… <index>`).
pub const ADD: &str = "Comps: add";
pub const APPLY: &str = "Comps: apply ";
pub const UPDATE: &str = "Comps: update ";

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.comps_ui {
        return;
    }
    let rows = s.comps.len().max(1) as f32;
    let h = crate::shell::kit::card_h(f, "window/Layer comps", 240.0 + rows * 58.0);
    let y = kit::card_y(f, card, h, 16.0);
    let rect = Rect::new(card.x + 16.0, y, W, h);
    let mut acts: Vec<String> = Vec::new();
    let mut delete: Option<usize> = None;
    let mut close = false;
    let on = s.comp_on;
    let comps = &mut s.comps;
    let shut = kit::card(f, "window/Layer comps", rect, "Layer comps", |f| {
        let iw = f.remaining().w;
        let note = if comps.is_empty() {
            "None yet: New comp keeps which layers show, their opacity and blend mode."
        } else {
            "Show puts the layers back as the comp keeps them (one undo step)."
        };
        let l = f.lay_out(note, &Style::body(13.0, kit::subtle()), Some(iw));
        let r = f.alloc(0.0, l.height);
        f.put_text(&l, r.x, r.y);
        for (i, c) in comps.iter_mut().enumerate() {
            f.row(44.0, |f| {
                f.text_field(&format!("comps/name-{i}"), &mut c.name, "Name", iw - 226.0);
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
        match kit::footer(
            f,
            &[
                ("comps/add", "New comp", Kind::Secondary),
                ("comps/close", "Done", Kind::Primary),
            ],
        ) {
            Some(0) => acts.push(ADD.into()),
            Some(_) => close = true,
            None => {}
        }
        close |= kit::esc(f);
    });
    close |= shut;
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
