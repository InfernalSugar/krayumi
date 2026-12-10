//! The fill layer window (Layers menu → New fill layer… / New speed lines… / Change the
//! fill…): a colour, a gradient, a pattern, or speed or focus lines over the whole canvas,
//! shown on the canvas as it changes. Done keeps it as one undo step; Cancel puts it back
//! (a new fill layer goes again).
//! (The engine makes, shows and keeps it: [`crate::shell::engine::fill::tick`].)

use krayumi_ui::ui::{Frame, Kind, Rect};

use super::engine::fill::{FOCUS, FillSet, KINDS, PATTERNS, SPEED, next_seed};
use super::kit;
use super::style_ui::{ROW, colour_row_named, slide};
use crate::state::State;
use brush::gradient::Shape;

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
    /// the gradient editor's own state
    pub edit: crate::shell::gradient_ui::RampEdit,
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

    /// Open for a new speed lines (`kind` [`SPEED`]) or focus lines ([`FOCUS`]) layer in
    /// colour `c` over a `w`×`h` canvas.
    pub fn show_new_lines(&mut self, kind: usize, c: [f32; 3], w: f32, h: f32) {
        *self = FillWin {
            open: true,
            set: FillSet::new_lines(kind, c, w, h),
            ..Default::default()
        };
    }
}

const SIZE: (f32, f32) = (560.0, 560.0);
/// Speed and focus lines have more settings.
const LINES_SIZE: (f32, f32) = (560.0, 720.0);
/// A gradient has its editor.
const GRADIENT_SIZE: (f32, f32) = (
    640.0,
    250.0 + crate::shell::gradient_ui::EDITOR_H + 4.0 * ROW,
);

fn percent(v: f32) -> String {
    format!("{}%", (v * 100.0).round())
}

fn count(v: f32) -> String {
    format!("{}", v.round())
}

/// Speed or focus lines' settings (the handles on the canvas move them too).
fn lines_settings(f: &mut Frame, y: &mut f32, top: Rect, set: &mut FillSet, now: [f32; 3]) {
    colour_row_named(f, y, top, "fill/colour", "Colour", &mut set.colour, now);
    let l = &mut set.lines;
    let focus = set.kind == FOCUS;
    if !focus {
        slide(
            f,
            y,
            top,
            "fill/angle",
            "Angle",
            &mut l.angle,
            0.0,
            359.0,
            deg,
        );
    }
    let mut n = l.count as f32;
    let most = if focus { 400.0 } else { 300.0 };
    slide(f, y, top, "fill/count", "Lines", &mut n, 1.0, most, count);
    l.count = n.round().max(1.0) as u32;
    if focus {
        slide(
            f,
            y,
            top,
            "fill/jitter",
            "Uneven angles",
            &mut l.angle_jitter,
            0.0,
            1.0,
            percent,
        );
    } else {
        slide(
            f,
            y,
            top,
            "fill/spacing",
            "Uneven spacing",
            &mut l.spacing_jitter,
            0.0,
            1.0,
            percent,
        );
    }
    slide(
        f,
        y,
        top,
        "fill/length",
        "Uneven lengths",
        &mut l.length_jitter,
        0.0,
        1.0,
        percent,
    );
    slide(
        f,
        y,
        top,
        "fill/width",
        "Width",
        &mut l.width,
        1.0,
        100.0,
        px,
    );
    slide(
        f,
        y,
        top,
        "fill/taper",
        "Taper",
        &mut l.taper,
        0.0,
        1.0,
        percent,
    );
    let t = f.theme();
    if focus {
        let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
        kit::put_line(f, "Filled wedges", r.x, r.y + 12.0, 13.0, t.ink, 600, None);
        kit::switch(
            f,
            "fill/filled",
            Rect::new(r.right() - 48.0, r.y, 48.0, ROW),
            &mut l.filled,
        );
        *y += ROW;
        if !l.filled {
            slide(
                f,
                y,
                top,
                "fill/edge",
                "Outline",
                &mut l.edge,
                1.0,
                20.0,
                px,
            );
        }
    }
    let label = "New lines";
    let bw = kit::pill_width(f, label);
    if kit::pill(
        f,
        "fill/new-lines",
        Rect::new(top.x, *y + 4.0, bw, 36.0),
        label,
        Kind::Ghost,
        true,
    ) {
        l.seed = next_seed(l.seed);
    }
    let note = if focus {
        "On the canvas: drag the middle handle to move them, the others to size and turn the empty middle."
    } else {
        "On the canvas: drag the handle to turn them."
    };
    let x = top.x + bw + 12.0;
    kit::put_line(
        f,
        note,
        x,
        *y + 2.0,
        12.0,
        kit::subtle(),
        500,
        Some(top.right() - 12.0 - x),
    );
    *y += ROW;
}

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
    let doc = (s.view.doc_w as f32, s.view.doc_h as f32);
    let mut done: Option<bool> = None;
    let palette: Vec<[f32; 4]> = s.palette.iter().map(|(_, c)| *c).collect();
    let mut saved = s.settings.gradient_presets.clone();
    let w = &mut s.dialogs.fill;
    let size = if w.set.lines_kind() {
        LINES_SIZE
    } else if w.set.kind == 1 {
        GRADIENT_SIZE
    } else {
        SIZE
    };
    let inner = kit::modal_content(win, size);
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
        size,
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
                set.set_kind(k, doc.0, doc.1);
            }
            y += ROW + 8.0;
            match set.kind {
                SPEED | FOCUS => lines_settings(f, &mut y, top, set, colour),
                1 => {
                    // its colours (the gradient editor), its shape, angle and dither
                    let mut ramp = set.gradient();
                    let er = Rect::new(
                        top.x - 10.0,
                        y,
                        top.w + 10.0,
                        crate::shell::gradient_ui::EDITOR_H,
                    );
                    if crate::shell::gradient_ui::editor(
                        f,
                        "fill/gradient",
                        er,
                        &mut ramp,
                        &mut w.edit,
                        colour,
                        &mut saved,
                        &[],
                        &palette,
                        true,
                    ) {
                        set.ramp = Some(ramp);
                    }
                    y = er.bottom() + 8.0;
                    let r = Rect::new(top.x, y, top.w - 12.0, ROW);
                    let t = f.theme();
                    kit::put_line(f, "Shape", r.x, r.y + 12.0, 13.0, t.ink, 600, None);
                    let names: Vec<&str> = Shape::ALL.iter().map(|x| x.name()).collect();
                    let mut k = Shape::ALL.iter().position(|x| *x == set.shape).unwrap_or(0);
                    if kit::choices(
                        f,
                        "fill/shape",
                        Rect::new(r.x + 130.0, r.y, r.w - 130.0, r.h - 4.0),
                        &names,
                        &mut k,
                    ) {
                        set.shape = Shape::ALL[k];
                    }
                    y += ROW;
                    if set.shape != Shape::Radial {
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
                    let r = Rect::new(top.x, y, top.w - 12.0, ROW);
                    kit::put_line(
                        f,
                        "Dither (no banding)",
                        r.x,
                        r.y + 12.0,
                        13.0,
                        t.ink,
                        600,
                        None,
                    );
                    kit::switch(
                        f,
                        "fill/dither",
                        Rect::new(r.right() - 48.0, r.y, 48.0, ROW - 4.0),
                        &mut set.dither,
                    );
                    y += ROW;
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
    s.settings.gradient_presets = saved;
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
