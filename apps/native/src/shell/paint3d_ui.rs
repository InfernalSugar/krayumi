//! The 3D view (canvas menu → 3D model…): the model with the drawing on it. The pen on the
//! model paints the canvas (the shell sends it through [`engine::paint3d`]); a drag off the
//! model (or anywhere with Turn on) turns it, scrolling brings it closer; Light moves the
//! light round it. Open a model…, Export the model…, Remove.
//!
//! [`engine::paint3d`]: crate::shell::engine::paint3d

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::paint3d::raster::{Camera, DIST};
use crate::shell::engine::paint3d::{EXPORT, OPEN, REMOVE};
use crate::shell::kit;
use crate::state::{Action, State};

/// The canvas menu's item.
pub const ITEM: &str = "3D model…";
const PAD: f32 = 16.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    s.paint3d.area = None;
    if !s.paint3d.open || s.home.shown {
        return;
    }
    let w = (card.w * 0.46).clamp(300.0, 640.0);
    let view_h = (w * 0.8).min(card.h - 220.0).max(160.0);
    let h = PAD * 2.0 + 36.0 + 8.0 + view_h + 8.0 + 36.0 + 8.0 + 36.0;
    let ui = crate::shell::corners::clear_of(card);
    let rect = Rect::new(ui.right() - w - 16.0, ui.y + 70.0, w, h);
    let rect = crate::shell::corners::clear_of_cards(rect, s);
    let has = s.paint3d.source.is_some();
    let name = s
        .paint3d
        .source
        .as_ref()
        .map_or_else(String::new, |m| m.name.clone());
    let mut acts: Vec<String> = Vec::new();
    let mut close = false;
    let mut reset = false;
    let mut cam = s.paint3d.cam;
    let mut turn = s.paint3d.turn;
    let shown = s.paint3d.shown.clone();
    let mut view = Rect::default();
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/3D model", rect);
        f.put(
            Quad::rect(rect.x + 2.0, rect.y + 8.0, rect.w, rect.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let inner = rect.inset(PAD);
        f.column_in(inner, 8.0, |f| {
            f.row(36.0, |f| {
                f.heading(if has { "3D model" } else { "Paint a 3D model" });
                if has {
                    let l = f.lay_out(&name, &Style::body(13.0, kit::subtle()).weight(600), None);
                    let r = f.alloc(l.width.min(inner.w - 220.0).max(0.0), 36.0);
                    f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
                }
            });
            view = f.alloc(inner.w, view_h);
            f.put(Quad::rect(view.x, view.y, view.w, view.h, t.line).radius(14.0));
            match &shown {
                Some(sh) if has => {
                    f.picture(
                        "paint3d/view",
                        sh.w,
                        sh.h,
                        &sh.rgba,
                        Rect::new(view.x, view.y, sh.w as f32, sh.h as f32),
                    );
                }
                _ => {
                    let msg = if has {
                        "Drawing the model…"
                    } else {
                        "Open an OBJ, glTF, GLB or USDZ model with texture coordinates: its texture is this canvas, and the pen on the model paints it."
                    };
                    let l = f.lay_out(msg, &Style::body(14.0, kit::subtle()), Some(view.w - 48.0));
                    f.put_text(&l, view.x + 24.0, view.y + (view.h - l.height) / 2.0);
                }
            }
            if has {
                f.row(36.0, |f| {
                    f.toggle("paint3d/turn", "Turn", &mut turn);
                    let l = f.lay_out("Light", &Style::body(13.0, t.ink).weight(600), None);
                    let r = f.alloc(l.width + 4.0, 36.0);
                    f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
                    let mut light = cam.light;
                    if f.slider("paint3d/light", &mut light, -3.1, 3.1, 140.0).changed {
                        cam.light = light;
                    }
                    if f.button("paint3d/reset", "Reset view", Kind::Ghost).clicked {
                        reset = true;
                    }
                });
            }
            f.row(36.0, |f| {
                if f.button(
                    "paint3d/open",
                    if has { "Another model…" } else { "Open a model…" },
                    Kind::Secondary,
                )
                .clicked
                {
                    acts.push(OPEN.into());
                }
                if has {
                    if f.button("paint3d/export", "Export the model…", Kind::Ghost).clicked {
                        acts.push(EXPORT.into());
                    }
                    if f.button("paint3d/remove", "Remove", Kind::Ghost).clicked {
                        acts.push(REMOVE.into());
                    }
                }
                if f.button("paint3d/close", "Done", Kind::Primary).clicked {
                    close = true;
                }
            });
        });
    });
    // turning: a drag on the view the engine didn't take (off the model, or Turn on)
    let p = f.pointer();
    let pd = &mut s.paint3d;
    if has {
        if p.pressed && view.contains(p.x, p.y) && pd.pen_on.is_none() {
            pd.drag = Some((p.x, p.y));
        }
        if let Some((lx, ly)) = pd.drag {
            if p.down {
                cam.yaw += (p.x - lx) * 0.01;
                cam.pitch = (cam.pitch + (p.y - ly) * 0.01).clamp(-1.5, 1.5);
                pd.drag = Some((p.x, p.y));
            } else {
                pd.drag = None;
            }
        }
        if p.scroll != 0.0 && view.contains(p.x, p.y) {
            cam.dist = (cam.dist * (p.scroll * 0.002).exp()).clamp(DIST.0, DIST.1);
        }
        pd.size = (view.w.max(1.0) as u32, view.h.max(1.0) as u32);
        pd.area = Some(Rect::new(
            view.x,
            view.y,
            pd.size.0 as f32,
            pd.size.1 as f32,
        ));
    }
    if reset {
        cam = Camera::default();
    }
    if cam != pd.cam {
        pd.cam = cam;
        s.project.unsaved = true;
    }
    s.paint3d.turn = turn;
    s.actions.extend(acts.into_iter().map(Action::Other));
    if close {
        s.paint3d.open = false;
        s.paint3d.area = None;
    }
}
