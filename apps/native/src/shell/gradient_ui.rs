//! The gradient editor (S19-T03): a gradient's bar with its colour stops under it and its
//! opacity stops over it, each dragged along to move it (and off the bar to take it away),
//! a click on an empty place adding one; the picked stop's colour, opacity, place and
//! midpoint; presets (built in, saved, from the palette); and turning it round.
//!
//! It's a part drawn inside the windows that use gradients ([`editor`]): the fill layer
//! window, the Adjust panel's gradient map, and the Gradient tool's own window ([`window`],
//! with the shape and dither).

use brush::gradient::{AlphaStop, ColourStop, MAX_STOPS, Ramp, Shape};
use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::gradients::{self, MOST_SAVED, PRESETS, Saved};
use crate::shell::kit;
use crate::state::State;

/// How tall the editor is.
pub const EDITOR_H: f32 = 16.0 + BAR_H + 20.0 + 20.0 + 3.0 * ROW + 8.0 + CHIP_ROW;
const BAR_H: f32 = 30.0;
const ROW: f32 = 44.0;
const CHIP_ROW: f32 = 34.0;
/// How far off the bar a stop is dragged to be taken away.
const AWAY: f32 = 36.0;

/// The stop picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sel {
    #[default]
    None,
    Colour(usize),
    Alpha(usize),
}

/// What's held: a stop (colour or opacity, which), or a midpoint (after stop `i`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    Stop { colour: bool, i: usize },
    Mid { colour: bool, i: usize },
}

/// The editor's own state (beside the gradient it edits).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RampEdit {
    pub sel: Sel,
    grab: Option<Grab>,
    /// a held stop is off the bar (let go: it's taken away)
    away: bool,
}

/// The stops, in order, with `i` followed to where it lands.
fn sorted<T: Copy>(v: &mut [T], at: impl Fn(&T) -> f32, i: usize) -> usize {
    let mut idx: Vec<usize> = (0..v.len()).collect();
    idx.sort_by(|a, b| at(&v[*a]).total_cmp(&at(&v[*b])));
    let old: Vec<T> = v.to_vec();
    for (k, j) in idx.iter().enumerate() {
        v[k] = old[*j];
    }
    idx.iter().position(|j| *j == i).unwrap_or(0)
}

fn checker(f: &mut Frame, r: Rect) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, [1.0, 1.0, 1.0, 1.0]).radius(6.0));
    let s = 8.0;
    let (nx, ny) = ((r.w / s).ceil() as i32, (r.h / s).ceil() as i32);
    for y in 0..ny {
        for x in 0..nx {
            if (x + y) % 2 == 0 {
                continue;
            }
            let (qx, qy) = (r.x + x as f32 * s, r.y + y as f32 * s);
            let (qw, qh) = ((r.right() - qx).min(s), (r.bottom() - qy).min(s));
            f.put(Quad::rect(qx, qy, qw, qh, alpha(t.ink, 0.12)));
        }
    }
}

/// The gradient drawn in `r` (over a checkerboard where it's see-through).
pub fn swatch(f: &mut Frame, r: Rect, ramp: &Ramp) {
    checker(f, r);
    let n = (r.w / 3.0).ceil().max(2.0) as usize;
    let w = r.w / n as f32;
    for k in 0..n {
        let (c, a) = ramp.sample((k as f32 + 0.5) / n as f32);
        f.put(Quad::rect(
            r.x + k as f32 * w,
            r.y,
            w + 0.6,
            r.h,
            [c[0], c[1], c[2], a],
        ));
    }
    let t = f.theme();
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
            .radius(6.0)
            .border(1.0, t.line),
    );
}

/// The editor in `r` ([`EDITOR_H`] tall): true when the gradient changed. `brush` is the
/// colour painted with (a stop can take it), `extra` presets shown first (the gradient
/// maps'), `palette` the colours a gradient can be made from.
#[allow(clippy::too_many_arguments)]
pub fn editor(
    f: &mut Frame,
    name: &str,
    r: Rect,
    ramp: &mut Ramp,
    ed: &mut RampEdit,
    brush: [f32; 3],
    saved: &mut Vec<Saved>,
    extra: &[(&str, Ramp)],
    palette: &[[f32; 4]],
    opacity: bool,
) -> bool {
    let t = f.theme();
    let before = *ramp;
    let mut cs: Vec<ColourStop> = ramp.colours().to_vec();
    let mut al: Vec<AlphaStop> = ramp.alphas().to_vec();
    let bar = Rect::new(r.x + 10.0, r.y + 16.0, r.w - 20.0, BAR_H);
    let x_of = |at: f32| bar.x + at * bar.w;
    let at_of = |x: f32| ((x - bar.x) / bar.w).clamp(0.0, 1.0);
    let p = f.pointer();
    // the strips the stops sit on: a click on an empty place adds one there
    let over = Rect::new(r.x, r.y, r.w, 16.0);
    let under = Rect::new(r.x, bar.bottom(), r.w, 20.0);
    swatch(f, bar, ramp);
    f.describe_area(
        &format!("{name}/bar"),
        Role::Image,
        &format!(
            "Gradient: {} colour stops, {} opacity stops",
            cs.len(),
            al.len()
        ),
        bar,
    );
    // ---- the stops (opacity over the bar, colour under it), then a midpoint
    let marker = |f: &mut Frame, x: f32, top: bool, fill: [f32; 4], on: bool| {
        let (y0, h) = if top {
            (bar.y - 14.0, 12.0)
        } else {
            (bar.bottom() + 2.0, 14.0)
        };
        let w = 12.0;
        let edge = if on { t.coral } else { t.ink };
        f.put(Quad::rect(x - w / 2.0 - 1.5, y0 - 1.5, w + 3.0, h + 3.0, edge).radius(4.0));
        f.put(Quad::rect(x - w / 2.0, y0, w, h, [1.0, 1.0, 1.0, 1.0]).radius(3.0));
        f.put(Quad::rect(x - w / 2.0 + 2.0, y0 + 2.0, w - 4.0, h - 4.0, fill).radius(2.0));
    };
    let mut pressed_stop = false;
    for (i, a) in al.iter().enumerate().filter(|_| opacity) {
        let x = x_of(a.at);
        let hit = Rect::new(x - 8.0, bar.y - 16.0, 16.0, 16.0);
        let wid = format!("{name}/alpha/{i}");
        let res = f.interact(id(&wid), hit);
        if let Some(n) = f.node(id(&wid)) {
            n.role = Role::ListItem;
            n.name = format!(
                "Opacity stop {}: {}% at {}%",
                i + 1,
                (a.alpha * 100.0).round(),
                (a.at * 100.0).round()
            );
            n.selected = Some(ed.sel == Sel::Alpha(i));
        }
        if res.held && p.pressed {
            ed.sel = Sel::Alpha(i);
            ed.grab = Some(Grab::Stop { colour: false, i });
            pressed_stop = true;
        }
        let g = 1.0 - a.alpha;
        marker(f, x, true, [g, g, g, 1.0], ed.sel == Sel::Alpha(i));
    }
    for (i, c) in cs.iter().enumerate() {
        let x = x_of(c.at);
        let hit = Rect::new(x - 8.0, bar.bottom(), 16.0, 20.0);
        let wid = format!("{name}/colour/{i}");
        let res = f.interact(id(&wid), hit);
        if let Some(n) = f.node(id(&wid)) {
            n.role = Role::ListItem;
            n.name = format!(
                "Colour stop {}: {} at {}%",
                i + 1,
                crate::shell::engine::files::load::colour_hex([
                    c.colour[0],
                    c.colour[1],
                    c.colour[2],
                    1.0
                ]),
                (c.at * 100.0).round()
            );
            n.selected = Some(ed.sel == Sel::Colour(i));
        }
        if res.held && p.pressed {
            ed.sel = Sel::Colour(i);
            ed.grab = Some(Grab::Stop { colour: true, i });
            pressed_stop = true;
        }
        marker(
            f,
            x,
            false,
            [c.colour[0], c.colour[1], c.colour[2], 1.0],
            ed.sel == Sel::Colour(i),
        );
    }
    // (the picked stop's midpoint to the next: a small diamond between them)
    let mid_of = |colour: bool, i: usize, cs: &[ColourStop], al: &[AlphaStop]| -> Option<f32> {
        if colour {
            let (a, b) = (cs.get(i)?, cs.get(i + 1)?);
            Some(a.at + (b.at - a.at) * a.mid)
        } else {
            let (a, b) = (al.get(i)?, al.get(i + 1)?);
            Some(a.at + (b.at - a.at) * a.mid)
        }
    };
    let picked_mid = match ed.sel {
        Sel::Colour(i) => mid_of(true, i, &cs, &al).map(|m| (true, i, m)),
        Sel::Alpha(i) => mid_of(false, i, &cs, &al).map(|m| (false, i, m)),
        Sel::None => None,
    };
    if let Some((colour, i, m)) = picked_mid {
        let x = x_of(m);
        let y = if colour {
            bar.bottom() + 12.0
        } else {
            bar.y - 8.0
        };
        let hit = Rect::new(x - 6.0, y - 6.0, 12.0, 12.0);
        let wid = format!("{name}/mid");
        let res = f.interact(id(&wid), hit);
        f.describe(&wid, Role::Slider, "Midpoint");
        if res.held && p.pressed && !pressed_stop {
            ed.grab = Some(Grab::Mid { colour, i });
            pressed_stop = true;
        }
        f.put(
            Quad::rect(x - 4.0, y - 4.0, 8.0, 8.0, t.ink)
                .radius(1.0)
                .border(1.5, [1.0, 1.0, 1.0, 1.0]),
        );
    }
    // a press on an empty place in a strip: a new stop there, as the gradient is there
    let ro = f.interact(id(&format!("{name}/over")), over);
    let ru = f.interact(id(&format!("{name}/under")), under);
    f.describe(&format!("{name}/over"), Role::Button, "Add an opacity stop");
    f.describe(&format!("{name}/under"), Role::Button, "Add a colour stop");
    if !pressed_stop && p.pressed {
        let at = at_of(p.x);
        let (c, a) = ramp.sample(at);
        if ru.held && cs.len() < MAX_STOPS {
            cs.push(ColourStop {
                at,
                colour: c,
                mid: 0.5,
            });
            let last = cs.len() - 1;
            let i = sorted(&mut cs, |s| s.at, last);
            ed.sel = Sel::Colour(i);
            ed.grab = Some(Grab::Stop { colour: true, i });
        } else if ro.held && opacity && al.len() < MAX_STOPS {
            al.push(AlphaStop {
                at,
                alpha: a,
                mid: 0.5,
            });
            let last = al.len() - 1;
            let i = sorted(&mut al, |s| s.at, last);
            ed.sel = Sel::Alpha(i);
            ed.grab = Some(Grab::Stop { colour: false, i });
        }
    }
    // dragging: along moves it; far off the bar (and let go) takes it away
    if let Some(g) = ed.grab {
        if p.down {
            match g {
                Grab::Stop { colour, i } => {
                    let away = if colour {
                        p.y > bar.bottom() + AWAY
                    } else {
                        p.y < bar.y - AWAY
                    };
                    let can_go = if colour { cs.len() > 1 } else { al.len() > 1 };
                    ed.away = away && can_go;
                    let at = at_of(p.x);
                    let i = if colour {
                        if let Some(s) = cs.get_mut(i) {
                            s.at = at;
                        }
                        sorted(&mut cs, |s| s.at, i)
                    } else {
                        if let Some(s) = al.get_mut(i) {
                            s.at = at;
                        }
                        sorted(&mut al, |s| s.at, i)
                    };
                    ed.grab = Some(Grab::Stop { colour, i });
                    ed.sel = if colour {
                        Sel::Colour(i)
                    } else {
                        Sel::Alpha(i)
                    };
                }
                Grab::Mid { colour, i } => {
                    let at = at_of(p.x);
                    let span = |a: f32, b: f32| ((at - a) / (b - a).max(1e-4)).clamp(0.05, 0.95);
                    if colour {
                        if let (Some(a), Some(b)) = (cs.get(i).copied(), cs.get(i + 1)) {
                            cs[i].mid = span(a.at, b.at);
                        }
                    } else if let (Some(a), Some(b)) = (al.get(i).copied(), al.get(i + 1)) {
                        al[i].mid = span(a.at, b.at);
                    }
                }
            }
        } else {
            if let (true, Grab::Stop { colour, i }) = (ed.away, g) {
                if colour && cs.len() > 1 && i < cs.len() {
                    cs.remove(i);
                } else if !colour && al.len() > 1 && i < al.len() {
                    al.remove(i);
                }
                ed.sel = Sel::None;
            }
            ed.grab = None;
            ed.away = false;
        }
    }
    if ed.away {
        kit::put_line(
            f,
            "Let go to take it away",
            r.x + 10.0,
            r.y + 16.0 + BAR_H + 22.0,
            12.0,
            t.coral,
            600,
            None,
        );
    } else {
        kit::put_line(
            f,
            if opacity {
                "Click under the bar: a colour · over it: opacity · drag a stop off: gone"
            } else {
                "Click under the bar for a colour · drag a stop off to take it away"
            },
            r.x + 10.0,
            r.y + 16.0 + BAR_H + 22.0,
            12.0,
            kit::subtle(),
            500,
            None,
        );
    }
    // ---- the picked stop's settings
    let mut y = r.y + 16.0 + BAR_H + 20.0 + 20.0;
    let top = Rect::new(r.x + 10.0, y, r.w - 8.0, 3.0 * ROW);
    // (a picked stop that's gone)
    ed.sel = match ed.sel {
        Sel::Colour(i) if i >= cs.len() => Sel::None,
        Sel::Alpha(i) if i >= al.len() => Sel::None,
        s => s,
    };
    let pct = |v: f32| format!("{}%", (v * 100.0).round());
    match ed.sel {
        Sel::Colour(i) => {
            let c = cs[i].colour;
            let sw = Rect::new(top.x, y + 8.0, 28.0, 28.0);
            f.put(
                Quad::rect(sw.x, sw.y, sw.w, sw.h, [c[0], c[1], c[2], 1.0])
                    .radius(8.0)
                    .border(1.0, t.line),
            );
            let hex = crate::shell::engine::files::load::colour_hex([c[0], c[1], c[2], 1.0]);
            kit::put_line(f, &hex, sw.right() + 10.0, y + 14.0, 13.0, t.ink, 600, None);
            let bw = 170.0;
            if kit::pill(
                f,
                &format!("{name}/use-brush"),
                Rect::new(top.right() - 12.0 - bw - 100.0, y + 6.0, bw, 32.0),
                "Use the brush colour",
                Kind::Secondary,
                c != brush,
            ) {
                cs[i].colour = brush;
            }
            if kit::pill(
                f,
                &format!("{name}/remove"),
                Rect::new(top.right() - 12.0 - 90.0, y + 6.0, 90.0, 32.0),
                "Remove",
                Kind::Ghost,
                cs.len() > 1,
            ) {
                cs.remove(i);
                ed.sel = Sel::None;
            }
            y += ROW;
        }
        Sel::Alpha(i) => {
            let mut v = al[i].alpha;
            crate::shell::style_ui::slide(
                f,
                &mut y,
                Rect::new(top.x, top.y, top.w - 100.0, top.h),
                &format!("{name}/opacity"),
                "Opacity",
                &mut v,
                0.0,
                1.0,
                pct,
            );
            al[i].alpha = v;
            if kit::pill(
                f,
                &format!("{name}/remove"),
                Rect::new(top.right() - 12.0 - 90.0, y - ROW + 6.0, 90.0, 32.0),
                "Remove",
                Kind::Ghost,
                al.len() > 1,
            ) {
                al.remove(i);
                ed.sel = Sel::None;
            }
        }
        Sel::None => {
            kit::put_line(
                f,
                "Click a stop to change its colour, opacity or place.",
                top.x,
                y + 14.0,
                13.0,
                kit::subtle(),
                500,
                None,
            );
            y += ROW;
        }
    }
    // where it is, and its midpoint to the next
    let place = match ed.sel {
        Sel::Colour(i) => cs.get(i).map(|s| (true, i, s.at, s.mid)),
        Sel::Alpha(i) => al.get(i).map(|s| (false, i, s.at, s.mid)),
        Sel::None => None,
    };
    if let Some((colour, i, at, mid)) = place {
        let mut v = at;
        crate::shell::style_ui::slide(
            f,
            &mut y,
            top,
            &format!("{name}/at"),
            "Where",
            &mut v,
            0.0,
            1.0,
            pct,
        );
        let has_next = if colour {
            i + 1 < cs.len()
        } else {
            i + 1 < al.len()
        };
        let mut m = mid;
        if has_next {
            crate::shell::style_ui::slide(
                f,
                &mut y,
                top,
                &format!("{name}/midpoint"),
                "Midpoint",
                &mut m,
                0.05,
                0.95,
                pct,
            );
        }
        if colour {
            cs[i].at = v;
            cs[i].mid = m.clamp(0.05, 0.95);
            let k = sorted(&mut cs, |s| s.at, i);
            ed.sel = Sel::Colour(k);
        } else {
            al[i].at = v;
            al[i].mid = m.clamp(0.05, 0.95);
            let k = sorted(&mut al, |s| s.at, i);
            ed.sel = Sel::Alpha(k);
        }
    }
    *ramp = Ramp::new(&cs, &al);
    // ---- presets: the extra ones, the built-in ones, the saved ones; save, from the palette,
    // turn round
    let row = Rect::new(r.x + 10.0, r.bottom() - CHIP_ROW, r.w - 20.0, CHIP_ROW);
    let mut x = row.x;
    let chip_w = 40.0;
    let mut picked: Option<Ramp> = None;
    let mut drop_saved: Option<usize> = None;
    let builtins: Vec<(String, Ramp)> = extra
        .iter()
        .map(|(n, r)| (n.to_string(), *r))
        .chain(
            PRESETS
                .iter()
                .map(|(n, st)| (n.to_string(), gradients::preset(st))),
        )
        .chain(
            saved
                .iter()
                .filter_map(|sv| gradients::from_json(&sv.gradient).map(|r| (sv.name.clone(), r))),
        )
        .collect();
    // (narrower buttons in a narrow editor: the Adjust panel's)
    let pw = if r.w < 560.0 { 80.0 } else { 96.0 };
    let buttons_w = 3.0 * pw + 2.0 * 6.0;
    let room = ((row.w - buttons_w - 8.0) / (chip_w + 4.0))
        .floor()
        .max(0.0) as usize;
    let n_builtin = extra.len() + PRESETS.len();
    for (k, (nm, rp)) in builtins.iter().enumerate().take(room) {
        let cr = Rect::new(x, row.y + 6.0, chip_w, 22.0);
        let wid = format!("{name}/preset/{k}");
        let res = f.interact(id(&wid), cr);
        f.describe(&wid, Role::Button, nm);
        f.tooltip(
            id(&wid),
            if k >= n_builtin {
                "Saved (right-click: forget it)"
            } else {
                nm
            },
            cr,
        );
        swatch(f, cr, rp);
        if res.hovered {
            f.put(
                Quad::rect(cr.x, cr.y, cr.w, cr.h, [0.0; 4])
                    .radius(6.0)
                    .border(2.0, t.coral),
            );
        }
        if res.clicked {
            picked = Some(*rp);
        }
        if res.context && k >= n_builtin {
            drop_saved = Some(k - n_builtin);
        }
        x += chip_w + 4.0;
    }
    let mut bx = row.right() - buttons_w;
    if kit::pill(
        f,
        &format!("{name}/save"),
        Rect::new(bx, row.y + 2.0, pw, 30.0),
        "Save",
        Kind::Secondary,
        saved.len() < MOST_SAVED,
    ) {
        saved.push(Saved {
            name: format!("Gradient {}", saved.len() + 1),
            gradient: gradients::to_json(ramp),
        });
    }
    bx += pw + 6.0;
    if kit::pill(
        f,
        &format!("{name}/palette"),
        Rect::new(bx, row.y + 2.0, pw, 30.0),
        "Palette",
        Kind::Secondary,
        !palette.is_empty(),
    ) && let Some(rp) = gradients::from_palette(palette)
    {
        picked = Some(rp);
    }
    bx += pw + 6.0;
    if kit::pill(
        f,
        &format!("{name}/reverse"),
        Rect::new(bx, row.y + 2.0, pw, 30.0),
        "Reverse",
        Kind::Secondary,
        true,
    ) {
        picked = Some(ramp.reversed());
    }
    if let Some(i) = drop_saved
        && i < saved.len()
    {
        saved.remove(i);
    }
    if let Some(rp) = picked {
        *ramp = rp;
        ed.sel = Sel::None;
    }
    *ramp != before
}

// ---- the Gradient tool's own window

/// The Gradient tool's window (its settings' "Edit gradient…"): the editor, the shape and
/// dither; Cancel puts the tool's gradient back as it was.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolWin {
    pub open: bool,
    was: bool,
    pub edit: RampEdit,
    /// the tool's gradient when it opened (Cancel: back to it)
    before: Option<(Option<Ramp>, Shape, bool)>,
    /// the gradient it opened on (OK with nothing changed: the tool keeps following the
    /// brush colour if it did)
    start: Option<Ramp>,
}

pub const TOOL_WINDOW: &str = "dialog/gradient";
/// The tool's settings' button.
pub const EDIT: &str = "Edit gradient…";

/// Opens the tool's window on its gradient.
pub fn open_tool(s: &mut State) {
    let tl = &s.tooling;
    s.dialogs.gradient = ToolWin {
        open: true,
        was: false,
        edit: RampEdit::default(),
        before: Some((tl.gradient_ramp, tl.gradient_shape, tl.gradient_dither)),
        start: Some(gradients::tool_ramp(s)),
    };
    // (the gradient as it is now becomes the tool's own while editing)
    s.tooling.gradient_ramp = Some(gradients::tool_ramp(s));
}

/// The tool's window, while it's open.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.gradient.open;
    let mut was = s.dialogs.gradient.was;
    if !open && !was {
        return;
    }
    let brush = [s.colour[0], s.colour[1], s.colour[2]];
    let palette: Vec<[f32; 4]> = s.palette.iter().map(|(_, c)| *c).collect();
    let mut ramp = gradients::tool_ramp(s);
    let mut shape = s.tooling.gradient_shape;
    let mut dither = s.tooling.gradient_dither;
    let mut edit = s.dialogs.gradient.edit.clone();
    let mut saved = s.settings.gradient_presets.clone();
    let mut done: Option<bool> = None;
    let size = (640.0, EDITOR_H + 2.0 * ROW + 56.0 + 120.0);
    let inner = kit::modal_content(win, size);
    kit::modal(
        f,
        TOOL_WINDOW,
        &mut open,
        &mut was,
        win,
        size,
        "Gradient",
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let er = Rect::new(inner.x - 10.0, inner.y, inner.w + 10.0, EDITOR_H);
            editor(
                f,
                "gradient",
                er,
                &mut ramp,
                &mut edit,
                brush,
                &mut saved,
                &[],
                &palette,
                true,
            );
            let mut y = er.bottom() + 8.0;
            let t = f.theme();
            kit::put_line(f, "Shape", inner.x, y + 12.0, 13.0, t.ink, 600, None);
            let names: Vec<&str> = Shape::ALL.iter().map(|s| s.name()).collect();
            let mut k = Shape::ALL.iter().position(|x| *x == shape).unwrap_or(0);
            if kit::choices(
                f,
                "gradient/shape",
                Rect::new(inner.x + 130.0, y, inner.w - 130.0, ROW - 4.0),
                &names,
                &mut k,
            ) {
                shape = Shape::ALL[k];
            }
            y += ROW;
            kit::put_line(
                f,
                "Dither (no banding in soft gradients)",
                inner.x,
                y + 12.0,
                13.0,
                t.ink,
                600,
                None,
            );
            kit::switch(
                f,
                "gradient/dither",
                Rect::new(inner.right() - 48.0, y, 48.0, ROW - 4.0),
                &mut dither,
            );
            let by = inner.bottom() - 44.0;
            if kit::pill(
                f,
                "gradient/cancel",
                Rect::new(inner.right() - 220.0, by, 100.0, 40.0),
                "Cancel",
                Kind::Secondary,
                true,
            ) {
                done = Some(false);
            }
            if kit::pill(
                f,
                "gradient/ok",
                Rect::new(inner.right() - 110.0, by, 110.0, 40.0),
                "OK",
                Kind::Primary,
                true,
            ) {
                done = Some(true);
            }
        },
    );
    // (only while it's open: once closed, Cancel's putting back stands)
    if s.dialogs.gradient.open {
        s.tooling.gradient_ramp = Some(ramp);
        s.tooling.gradient_shape = shape;
        s.tooling.gradient_dither = dither;
    }
    s.settings.gradient_presets = saved;
    let w = &mut s.dialogs.gradient;
    w.edit = edit;
    // (closed with Escape or the ×: as Cancel)
    if done.is_none() && w.open && !open {
        done = Some(false);
    }
    match done {
        Some(keep) => {
            if let Some((r, sh, d)) = w.before {
                if !keep {
                    s.tooling.gradient_ramp = r;
                    s.tooling.gradient_shape = sh;
                    s.tooling.gradient_dither = d;
                } else if r.is_none() && s.tooling.gradient_ramp == w.start {
                    // (OK with the colours untouched: still the brush colour's)
                    s.tooling.gradient_ramp = None;
                }
            }
            let w = &mut s.dialogs.gradient;
            w.open = false;
            w.before = None;
            f.close();
        }
        None => {
            w.open = open;
        }
    }
    s.dialogs.gradient.was = was;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_follows_the_moved_stop() {
        let mut v = vec![0.1, 0.5, 0.9];
        v[0] = 0.7;
        let i = sorted(&mut v, |x| *x, 0);
        assert_eq!(v, [0.5, 0.7, 0.9]);
        assert_eq!(i, 1);
    }

    #[test]
    fn the_tools_gradient_is_the_brush_colour_unless_its_own() {
        let mut s = State::demo();
        s.colour = [1.0, 0.0, 0.0, 1.0];
        let r = gradients::tool_ramp(&s);
        assert_eq!(r.sample(0.0).0, [1.0, 0.0, 0.0]);
        assert_eq!(r.sample(1.0).1, 0.0, "to see-through");
        open_tool(&mut s);
        assert!(s.dialogs.gradient.open);
        assert_eq!(s.tooling.gradient_ramp, Some(r));
    }
}
