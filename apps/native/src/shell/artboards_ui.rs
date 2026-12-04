//! The artboards card (canvas menu → Artboards…): each artboard's name (typed in place),
//! its size, Show (the view fitted to it) and ✕; New artboard, From the selection and
//! Export each as PNG. Each artboard's outline and name show on the canvas. (The engine
//! does the work: [`crate::shell::engine::artboards`].)

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::artboards::{ADD, DELETE, FROM_SELECTION, SHOW};
use crate::shell::kit;
use crate::state::{Action, State};

/// The canvas menu's item.
pub const ITEM: &str = "Artboards…";
const W: f32 = 460.0;
const PAD: f32 = 16.0;
const EDGE: [f32; 4] = hex(0x16161A);

/// Each artboard's outline and name over the canvas.
pub fn outlines(f: &mut Frame, card: Rect, inner: Rect, s: &State) {
    if s.artboards.is_empty() || s.playing || s.home.shown {
        return;
    }
    let v = s.view;
    let to = |x: f32, y: f32| v.to_screen(inner, x, y);
    let clip = [card.x, card.y, card.right(), card.bottom()];
    let t = f.theme();
    for a in &s.artboards {
        let (x0, y0) = (a.x as f32, a.y as f32);
        let (x1, y1) = (x0 + a.w as f32, y0 + a.h as f32);
        let pts = [to(x0, y0), to(x1, y0), to(x1, y1), to(x0, y1)];
        for k in 0..4 {
            crate::shell::scenes_ui::line(
                f,
                pts[k],
                pts[(k + 1) % 4],
                1.5,
                alpha(EDGE, 0.55),
                false,
                clip,
            );
        }
        // its name above its top-left corner
        let l = f.lay_out(
            &a.name,
            &Style::body(12.0, alpha(t.ink, 0.75)).weight(600),
            None,
        );
        let (lx, ly) = (pts[0].0, pts[0].1 - l.height - 6.0);
        if card.contains(lx + 1.0, ly + 1.0) {
            f.put_text(&l, lx, ly);
        }
    }
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.artboards_ui {
        return;
    }
    let rows = s.artboards.len().max(1) as f32;
    let h = (PAD * 2.0 + 30.0 + 40.0 + rows * 44.0 + 96.0).min(f.window().h - 16.0);
    let win = f.window();
    let y = (card.bottom() - h - 16.0).max(win.y + 8.0);
    let rect = Rect::new(card.x + 16.0, y, W, h);
    let mut acts: Vec<String> = Vec::new();
    let mut show: Option<usize> = None;
    let mut close = false;
    let boards = &mut s.artboards;
    let mut renamed = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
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
            f.heading("Artboards");
            let note = if boards.is_empty() {
                "Several pictures in one project (a character sheet's views). The first is the whole canvas; each new one goes beside the last."
            } else {
                "Show fits the view to one. Export saves each as its own PNG."
            };
            let l = f.lay_out(note, &Style::body(13.0, kit::subtle()), Some(W - 2.0 * PAD));
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            let iw = W - 2.0 * PAD;
            for (i, a) in boards.iter_mut().enumerate() {
                f.row(36.0, |f| {
                    let before = a.name.clone();
                    f.text_field(&format!("artboards/name-{i}"), &mut a.name, "Name", iw - 210.0);
                    renamed |= a.name != before;
                    let size = f.lay_out(
                        &format!("{} × {}", a.w, a.h),
                        &Style::body(12.0, kit::subtle()).weight(600),
                        None,
                    );
                    let r = f.alloc(76.0, 36.0);
                    f.put_text(&size, r.x, r.y + (36.0 - size.height) / 2.0);
                    if f.button(&format!("artboards/show-{i}"), "Show", Kind::Secondary)
                        .clicked
                    {
                        show = Some(i);
                    }
                    if f.button(&format!("artboards/delete-{i}"), "✕", Kind::Ghost)
                        .clicked
                    {
                        acts.push(format!("{DELETE}{i}"));
                    }
                });
            }
            f.row(36.0, |f| {
                if f.button("artboards/add", "New artboard", Kind::Secondary).clicked {
                    acts.push(ADD.into());
                }
                if f.button("artboards/from-selection", "From the selection", Kind::Ghost)
                    .clicked
                {
                    acts.push(FROM_SELECTION.into());
                }
            });
            f.row(36.0, |f| {
                if !boards.is_empty()
                    && f.button("artboards/export", "Export each as PNG…", Kind::Ghost)
                        .clicked
                {
                    acts.push(crate::shell::engine::files::ARTBOARDS.into());
                }
                if f.button("artboards/close", "Done", Kind::Primary).clicked {
                    close = true;
                }
            });
        });
    });
    for a in &mut s.artboards {
        a.name = a.name.chars().take(60).collect();
    }
    if renamed {
        s.project.unsaved = true;
    }
    if let Some(i) = show {
        crate::shell::canvas::view_item(s, card, &format!("{SHOW}{i}"));
    }
    s.actions.extend(acts.into_iter().map(Action::Other));
    if close {
        s.artboards_ui = false;
    }
}
