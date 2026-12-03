//! The fill layer window (Layers menu → New fill layer… / Change the fill…): a colour, a
//! gradient or a pattern over the whole canvas, shown on the canvas as it changes. Done
//! keeps it as one undo step; Cancel puts it back (a new fill layer goes again).
//! (The engine makes, shows and keeps it: [`crate::shell::engine::fill::tick`].)

use krayumi_ui::ui::{Frame, Kind, Rect};

use super::engine::fill::{FillSet, KINDS, PATTERNS};
use super::kit;
use super::style_ui::{ROW, colour_row_named, slide};
use crate::state::State;

/// The window's own state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FillWin {
    pub open: bool,
    was: bool,
    /// the painter's layer it's for (0: a new one, made when the engine next ticks), and
    /// its name
    pub layer: u32,
    pub name: String,
    /// the fill as set here
    pub set: FillSet,
    /// the engine read the layer's fill into it
    pub loaded: bool,
    /// the layer was made for this window (Cancel takes it away again)
    pub fresh: bool,
    /// closed with Cancel: the fill goes back
    pub cancelled: bool,
}

impl FillWin {
    /// Open for fill layer `layer`.
    pub fn show(&mut self, layer: u32, name: &str) {
        *self = FillWin {
            open: true,
            layer,
            name: name.to_string(),
            ..Default::default()
        };
    }

    /// Open for a new fill layer, starting from colour `c`.
    pub fn show_new(&mut self, c: [f32; 3]) {
        *self = FillWin {
            open: true,
            set: FillSet::with_colour(c),
            ..Default::default()
        };
    }
}

const SIZE: (f32, f32) = (520.0, 560.0);

fn px(v: f32) -> String {
    format!("{} px", v.round())
}

fn deg(v: f32) -> String {
    format!("{}°", v.round())
}

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.fill.open;
    let mut was = s.dialogs.fill.was;
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let mut done: Option<bool> = None;
    let w = &mut s.dialogs.fill;
    let inner = kit::modal_content(win, SIZE);
    let title = if w.name.is_empty() {
        "Fill layer".to_string()
    } else {
        format!("Fill layer: {}", w.name)
    };
    kit::modal(
        f,
        "dialog/fill",
        &mut open,
        &mut was,
        win,
        SIZE,
        &title,
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let top = Rect::new(inner.x, inner.y, inner.w, inner.h - 56.0);
            let set = &mut w.set;
            let mut y = top.y;
            let mut k = set.kind.min(KINDS.len() - 1);
            if kit::choices(
                f,
                "fill/kind",
                Rect::new(top.x, y, top.w - 12.0, ROW),
                &KINDS,
                &mut k,
            ) {
                set.kind = k;
            }
            y += ROW + 8.0;
            match set.kind {
                1 => {
                    colour_row_named(f, &mut y, top, "fill/from", "From", &mut set.colour, colour);
                    colour_row_named(f, &mut y, top, "fill/to", "To", &mut set.to, colour);
                    let r = Rect::new(top.x, y, top.w - 12.0, ROW);
                    let t = f.theme();
                    kit::put_line(
                        f,
                        "From the middle",
                        r.x,
                        r.y + 12.0,
                        13.0,
                        t.ink,
                        600,
                        None,
                    );
                    kit::switch(
                        f,
                        "fill/radial",
                        Rect::new(r.right() - 48.0, r.y, 48.0, ROW),
                        &mut set.radial,
                    );
                    y += ROW;
                    if !set.radial {
                        slide(
                            f,
                            &mut y,
                            top,
                            "fill/angle",
                            "Angle",
                            &mut set.angle,
                            0.0,
                            359.0,
                            deg,
                        );
                    }
                }
                2 => {
                    let r = Rect::new(top.x, y, top.w - 12.0, ROW);
                    let t = f.theme();
                    kit::put_line(f, "Pattern", r.x, r.y + 12.0, 13.0, t.ink, 600, None);
                    let mut p = PATTERNS
                        .iter()
                        .position(|(k, _)| *k == set.pattern)
                        .unwrap_or(0);
                    let names: Vec<&str> = PATTERNS.iter().map(|(_, n)| *n).collect();
                    if kit::choices(
                        f,
                        "fill/pattern",
                        Rect::new(r.x + 130.0, r.y, r.w - 130.0, r.h),
                        &names,
                        &mut p,
                    ) {
                        set.pattern = PATTERNS[p].0;
                    }
                    y += ROW;
                    slide(
                        f,
                        &mut y,
                        top,
                        "fill/scale",
                        "Scale",
                        &mut set.scale,
                        2.0,
                        400.0,
                        px,
                    );
                    colour_row_named(
                        f,
                        &mut y,
                        top,
                        "fill/colour",
                        "Colour",
                        &mut set.colour,
                        colour,
                    );
                    let r = Rect::new(top.x, y, top.w - 12.0, ROW);
                    kit::put_line(f, "Background", r.x, r.y + 12.0, 13.0, t.ink, 600, None);
                    let mut on = set.back.is_some();
                    if kit::switch(
                        f,
                        "fill/back-on",
                        Rect::new(r.right() - 48.0, r.y, 48.0, ROW),
                        &mut on,
                    ) {
                        set.back = on.then_some([1.0; 3]);
                    }
                    y += ROW;
                    if let Some(b) = set.back.as_mut() {
                        colour_row_named(f, &mut y, top, "fill/back", "Back colour", b, colour);
                    }
                }
                _ => {
                    colour_row_named(
                        f,
                        &mut y,
                        top,
                        "fill/colour",
                        "Colour",
                        &mut set.colour,
                        colour,
                    );
                }
            }
            let _ = y;
            // Cancel / Done
            let row = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "fill/done",
                Rect::new(row.right() - dw, row.y, dw, 44.0),
                "Done",
                Kind::Primary,
                true,
            ) {
                done = Some(true);
            }
            let cw = kit::pill_width(f, "Cancel");
            if kit::pill(
                f,
                "fill/cancel",
                Rect::new(row.right() - dw - 8.0 - cw, row.y, cw, 44.0),
                "Cancel",
                Kind::Ghost,
                true,
            ) {
                done = Some(false);
            }
        },
    );
    let w = &mut s.dialogs.fill;
    if let Some(keep) = done {
        open = false;
        was = false;
        w.cancelled = !keep;
        f.close();
    }
    w.open = open;
    w.was = was;
}
