//! The shape window (Layers menu → Change the shape…): a shape layer's kind, fill, outline,
//! outline width, corner radius, a polygon's sides, a path's closing, and size, shown on the canvas as they change. Done keeps
//! them as one undo step; Cancel puts them back. (The engine draws them:
//! [`crate::shell::engine::shapes::tick`].)

use krayumi_ui::ui::{Frame, Kind, Rect};

use super::engine::shapes::{KINDS, NAMES, PATH, POLYGON, ShapeSpec};
use super::kit;
use super::style_ui::{ROW, colour_row_named, slide};
use crate::state::State;

/// The window's own state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShapeWin {
    pub open: bool,
    was: bool,
    /// the painter's layer it's for, and its name
    pub layer: u32,
    pub name: String,
    pub set: ShapeSpec,
    pub loaded: bool,
    pub cancelled: bool,
}

impl ShapeWin {
    pub fn show(&mut self, layer: u32, name: &str) {
        *self = ShapeWin {
            open: true,
            layer,
            name: name.to_string(),
            ..Default::default()
        };
    }
}

const SIZE: (f32, f32) = (520.0, 620.0);

fn px(v: f32) -> String {
    format!("{} px", v.round())
}

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.shape.open;
    let mut was = s.dialogs.shape.was;
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let (cw, ch) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let mut done: Option<bool> = None;
    let w = &mut s.dialogs.shape;
    let inner = kit::modal_content(win, SIZE);
    let title = format!("Shape: {}", w.name);
    kit::modal(
        f,
        "dialog/shape",
        &mut open,
        &mut was,
        win,
        SIZE,
        &title,
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let top = Rect::new(inner.x, inner.y, inner.w, inner.h - 56.0);
            let sh = &mut w.set;
            let mut y = top.y;
            if sh.kind == PATH {
                // a pen path stays one: its points, and whether it's closed
                let t = f.theme();
                let n = sh.path.len();
                kit::put_line(
                    f,
                    &format!("{} · {n} points", NAMES[PATH]),
                    top.x,
                    y + 12.0,
                    13.0,
                    t.ink,
                    600,
                    None,
                );
                let mut closed = sh.closed;
                if n > 2
                    && kit::switch(
                        f,
                        "shape/closed",
                        Rect::new(top.x + top.w - 12.0 - 48.0, y, 48.0, ROW),
                        &mut closed,
                    )
                {
                    sh.closed = closed;
                    if closed {
                        sh.fill.get_or_insert(colour);
                    } else {
                        sh.fill = None;
                        sh.stroke.get_or_insert(colour);
                    }
                }
            } else {
                let mut k = sh.kind.min(POLYGON);
                if kit::choices(
                    f,
                    "shape/kind",
                    Rect::new(top.x, y, top.w - 12.0, ROW),
                    &KINDS,
                    &mut k,
                ) {
                    sh.kind = k;
                    if k == 2 {
                        sh.fill = None;
                        sh.stroke.get_or_insert(colour);
                    }
                }
            }
            y += ROW + 8.0;
            let t = f.theme();
            // fill (not a line's or an open path's)
            if sh.kind != 2 && (sh.kind != PATH || sh.closed) {
                let r = Rect::new(top.x, y, top.w - 12.0, ROW);
                kit::put_line(f, "Fill", r.x, r.y + 12.0, 13.0, t.ink, 600, None);
                let mut on = sh.fill.is_some();
                if kit::switch(
                    f,
                    "shape/fill-on",
                    Rect::new(r.right() - 48.0, r.y, 48.0, ROW),
                    &mut on,
                ) {
                    sh.fill = on.then_some(colour);
                }
                y += ROW;
                if let Some(c) = sh.fill.as_mut() {
                    colour_row_named(f, &mut y, top, "shape/fill", "Fill colour", c, colour);
                }
            }
            // the outline
            let r = Rect::new(top.x, y, top.w - 12.0, ROW);
            kit::put_line(f, "Outline", r.x, r.y + 12.0, 13.0, t.ink, 600, None);
            let mut on = sh.stroke.is_some();
            if kit::switch(
                f,
                "shape/stroke-on",
                Rect::new(r.right() - 48.0, r.y, 48.0, ROW),
                &mut on,
            ) {
                sh.stroke = on.then_some(colour);
            }
            y += ROW;
            if let Some(c) = sh.stroke.as_mut() {
                colour_row_named(f, &mut y, top, "shape/stroke", "Outline colour", c, colour);
                slide(
                    f,
                    &mut y,
                    top,
                    "shape/width",
                    "Outline width",
                    &mut sh.width,
                    1.0,
                    120.0,
                    px,
                );
            }
            if sh.kind == 0 {
                slide(
                    f,
                    &mut y,
                    top,
                    "shape/radius",
                    "Corners",
                    &mut sh.radius,
                    0.0,
                    200.0,
                    px,
                );
            }
            if sh.kind == POLYGON {
                let mut n = sh.sides as f32;
                slide(
                    f,
                    &mut y,
                    top,
                    "shape/sides",
                    "Sides",
                    &mut n,
                    3.0,
                    24.0,
                    |v| format!("{}", v.round()),
                );
                sh.sides = n.round().clamp(3.0, 64.0) as u32;
            }
            // its size (about its top-left corner)
            let (mut bw, mut bh) = ((sh.b.0 - sh.a.0).abs(), (sh.b.1 - sh.a.1).abs());
            let (ow, oh) = (bw, bh);
            slide(
                f,
                &mut y,
                top,
                "shape/w",
                "Width",
                &mut bw,
                1.0,
                cw.max(2.0),
                px,
            );
            slide(
                f,
                &mut y,
                top,
                "shape/h",
                "Height",
                &mut bh,
                1.0,
                ch.max(2.0),
                px,
            );
            let mut b = sh.b;
            if bw != ow {
                b.0 = sh.a.0 + bw.copysign(sh.b.0 - sh.a.0 + 1e-6);
            }
            if bh != oh {
                b.1 = sh.a.1 + bh.copysign(sh.b.1 - sh.a.1 + 1e-6);
            }
            if b != sh.b {
                // (a path's points go with its box)
                let a = sh.a;
                sh.set_box(a, b);
            }
            let _ = y;
            let row = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "shape/done",
                Rect::new(row.right() - dw, row.y, dw, 44.0),
                "Done",
                Kind::Primary,
                true,
            ) {
                done = Some(true);
            }
            let cwid = kit::pill_width(f, "Cancel");
            if kit::pill(
                f,
                "shape/cancel",
                Rect::new(row.right() - dw - 8.0 - cwid, row.y, cwid, 44.0),
                "Cancel",
                Kind::Ghost,
                true,
            ) {
                done = Some(false);
            }
        },
    );
    let w = &mut s.dialogs.shape;
    if let Some(keep) = done {
        open = false;
        was = false;
        w.cancelled = !keep;
        f.close();
    }
    w.open = open;
    w.was = was;
}
