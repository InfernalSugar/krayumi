//! Image hoses on screen (S14-T11; the hoses and their strokes are
//! [`crate::shell::engine::hose`]):
//!
//! - the Brushes tab's **Image hose** row: each hose's first picture (a click paints with
//!   it, again: back to the brush), then **+** to make your own;
//! - the **Image hose** window: its name, its pictures (add pictures, a sheet cut into
//!   cells, or a Krita `.gih`), how each step's picture is chosen, spacing, scatter, size
//!   and turn variety, following the stroke, tinted or as drawn; a live stroke to see it.

use std::sync::Arc;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use super::kit;
use crate::shell::engine::hose::{self, Hose, Pick, Settings, Tip};
use crate::state::{Action, State};

/// Asked of the engine's files (a file dialog each).
pub const ADD_PICTURE: &str = "Image hose: add a picture…";
pub const ADD_SHEET: &str = "Image hose: add a sheet…";
pub const ADD_GIH: &str = "Image hose: import a .gih…";

/// The window's state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, Default)]
pub struct HoseWin {
    pub open: bool,
    was: bool,
    pub name: String,
    pub tips: Vec<Tip>,
    pub set: Settings,
    /// the hose of yours being changed (its name then), if one is
    pub editing: Option<String>,
    /// a sheet's cells
    pub rows: u32,
    pub cols: u32,
    rows_text: String,
    cols_text: String,
    /// what went wrong last
    pub note: String,
}

impl PartialEq for HoseWin {
    fn eq(&self, o: &Self) -> bool {
        self.open == o.open && self.name == o.name && self.tips == o.tips && self.set == o.set
    }
}

impl HoseWin {
    /// Opens it on `h` (a copy of an app's hose is named "… copy"), or empty.
    pub fn show(&mut self, h: Option<&Hose>) {
        *self = HoseWin {
            open: true,
            rows: 2,
            cols: 2,
            rows_text: "2".into(),
            cols_text: "2".into(),
            ..Default::default()
        };
        match h {
            Some(h) => {
                self.name = if h.own {
                    h.name.clone()
                } else {
                    format!("{} copy", h.name)
                };
                self.tips = h.tips.clone();
                self.set = h.set.clone();
                self.editing = h.own.then(|| h.name.clone());
            }
            None => {
                self.name = "My hose".into();
                self.set = Settings::default();
            }
        }
    }

    pub fn hose(&self) -> Hose {
        Hose {
            name: self.name.trim().chars().take(60).collect(),
            tips: self.tips.clone(),
            set: hose::sane(self.set.clone()),
            own: true,
        }
    }
}

/// Saves the window's hose as yours (one of that name replaced) and paints with it.
pub fn save(s: &mut State) -> Result<(), String> {
    let w = &s.dialogs.hose;
    let mut h = w.hose();
    if h.name.is_empty() {
        h.name = "My hose".into();
    }
    if hose::built_in().iter().any(|b| b.name == h.name) {
        h.name = format!("{} (mine)", h.name);
    }
    if let Some(old) = &w.editing
        && *old != h.name
    {
        hose::delete(old);
    }
    hose::save(&h)?;
    s.hose = Some(h.name);
    s.tool = crate::state::Tool::Brush;
    Ok(())
}

/// How tall [`row`] is.
pub const ROW_H: f32 = 40.0;

/// The Brushes tab's Image hose row at `y`. Returns its height.
pub fn row(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let h = ROW_H;
    let l = f.lay_out(
        "Image hose",
        &Style::body(12.0, kit::subtle()).weight(700),
        None,
    );
    f.put_text(&l, x, y + (h - l.height) / 2.0);
    let mut cx = x + l.width + 10.0;
    let all = hose::all();
    let mut picked: Option<Option<String>> = None;
    for hh in &all {
        if cx + 36.0 > x + w - 40.0 {
            break;
        }
        let r = Rect::new(cx, y + 2.0, 36.0, 36.0);
        let name = format!("panel/hose/{}", hh.name);
        let res = f.interact(id(&name), r);
        let on = s.hose.as_deref() == Some(hh.name.as_str());
        f.put(
            Quad::rect(
                r.x,
                r.y,
                r.w,
                r.h,
                if hh.set.tinted {
                    alpha(t.ink, 0.85)
                } else if on {
                    alpha(t.coral, 0.15)
                } else {
                    t.card
                },
            )
            .radius(10.0)
            .border(
                if on { 2.0 } else { 1.0 },
                if on { t.coral } else { alpha(t.ink, 0.15) },
            ),
        );
        if let Some(tip) = hh.tips.first() {
            let k = 28.0 / tip.w.max(tip.h) as f32;
            let (tw, th) = (tip.w as f32 * k, tip.h as f32 * k);
            f.picture(
                &format!("hose/thumb/{}", hh.name),
                tip.w,
                tip.h,
                &tip.rgba,
                Rect::new(r.x + (36.0 - tw) / 2.0, r.y + (36.0 - th) / 2.0, tw, th),
            );
        }
        if res.hovered {
            f.tooltip(id(&name), &format!("{} (image hose)", hh.name), r);
        }
        if res.clicked {
            picked = Some(if on { None } else { Some(hh.name.clone()) });
        }
        cx += 40.0;
    }
    // + : your own (from the one picked, if any)
    let pr = Rect::new(cx, y + 2.0, 36.0, 36.0);
    if kit::pill(f, "panel/hose-new", pr, "+", Kind::Ghost, true) {
        let from = s.hose.as_deref().and_then(hose::find);
        s.dialogs.hose.show(from.as_ref());
    }
    if f.rect_of("panel/hose-new")
        .is_some_and(|r| r.contains(f.pointer().x, f.pointer().y))
    {
        f.tooltip(
            id("panel/hose-new"),
            if s.hose.is_some() {
                "Make your own image hose from this one"
            } else {
                "Make your own image hose"
            },
            pr,
        );
    }
    if let Some(p) = picked {
        s.actions.push(Action::Other(match p {
            Some(n) => format!("{}{n}", hose::PICK),
            None => hose::OFF.into(),
        }));
    }
    h
}

/// A preview stroke's picture (a gentle wave) for the window.
fn preview(h: &Hose, colour: [f32; 3]) -> (u32, u32, Vec<u8>) {
    let (w, hh) = (420u32, 110u32);
    let pts: Vec<hose::Pt> = (0..40)
        .map(|i| {
            let t = i as f32 / 39.0;
            hose::Pt {
                x: 30.0 + t * 360.0,
                y: 55.0 + (t * std::f32::consts::TAU).sin() * 18.0,
                pressure: t,
                ms: i * 16,
            }
        })
        .collect();
    let d = hose::dabs(&h.set, h.tips.len(), 34.0, &pts);
    let px = hose::render(h, &d, colour, (0, 0, w, hh));
    (w, hh, px)
}

const SIZE: (f32, f32) = (760.0, 640.0);
/// The tabs: its pictures, and how it paints.
const HOSE_TABS: [(&str, &str); 2] = [
    ("M4 4h16v16H4z M4 15l5-5 5 5 3-3 3 3", "Pictures"),
    ("M15 3l6 6-9 9H6v-6z", "Painting"),
];

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.dialogs.hose.open {
        return;
    }
    let mut open = true;
    let mut was = s.dialogs.hose.was;
    let inner = kit::modal_content(win, SIZE);
    let mut act: Option<&'static str> = None;
    let editing_own = s.dialogs.hose.editing.is_some();
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    kit::modal(
        f,
        "dialog/hose",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Image hose",
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let t = f.theme();
            let w = &mut s.dialogs.hose;
            let mut y = inner.y;
            // its name
            kit::put_line(f, "Name", inner.x, y + 12.0, 13.0, t.ink, 600, None);
            f.row_in(Rect::new(inner.x + 120.0, y, 300.0, 40.0), 0.0, |f| {
                f.text_field("hose/name", &mut w.name, "Name", 300.0);
            });
            y += 52.0;
            // one part at a time: its pictures, or how it paints
            let mut htab = f.value("hose/tab", 0.0) as usize;
            if kit::icon_choices(
                f,
                "hose/tabs",
                Rect::new(inner.x, y, inner.w, 74.0),
                &HOSE_TABS,
                &mut htab,
            ) {
                f.set_value("hose/tab", htab as f32);
            }
            y += 84.0;
            if htab == 0 {
                // its pictures
                kit::put_line(
                    f,
                    &format!("Pictures ({})", w.tips.len()),
                    inner.x,
                    y + 12.0,
                    13.0,
                    t.ink,
                    600,
                    None,
                );
                let mut tx = inner.x + 120.0;
                let mut remove = None;
                for (i, tip) in w.tips.iter().enumerate() {
                    if tx + 44.0 > inner.right() {
                        break;
                    }
                    let r = Rect::new(tx, y, 40.0, 40.0);
                    f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(8.0));
                    let k = 34.0 / tip.w.max(tip.h) as f32;
                    let (pw, ph) = (tip.w as f32 * k, tip.h as f32 * k);
                    f.picture(
                        &format!("hose/tip/{i}/{:p}", Arc::as_ptr(&tip.rgba)),
                        tip.w,
                        tip.h,
                        &tip.rgba,
                        Rect::new(r.x + (40.0 - pw) / 2.0, r.y + (40.0 - ph) / 2.0, pw, ph),
                    );
                    let res = f.interact(id(&format!("hose/tip/{i}")), r);
                    if res.hovered {
                        f.put(Quad::rect(r.right() - 14.0, r.y, 14.0, 14.0, t.coral).radius(7.0));
                        f.tooltip(id(&format!("hose/tip/{i}")), "Click to take it out", r);
                    }
                    if res.clicked {
                        remove = Some(i);
                    }
                    tx += 44.0;
                }
                if let Some(i) = remove {
                    w.tips.remove(i);
                }
                y += 50.0;
                let mut bx = inner.x + 120.0;
                for (name, text, a) in [
                    ("hose/add-picture", "Add a picture…", ADD_PICTURE),
                    ("hose/add-sheet", "Add a sheet…", ADD_SHEET),
                    ("hose/add-gih", "Import a .gih…", ADD_GIH),
                ] {
                    let bw = kit::pill_width(f, text);
                    if kit::pill(
                        f,
                        name,
                        Rect::new(bx, y, bw, 40.0),
                        text,
                        Kind::Secondary,
                        w.tips.len() < hose::MAX_TIPS,
                    ) {
                        act = Some(a);
                    }
                    bx += bw + 8.0;
                }
                // the sheet's cells
                kit::put_line(
                    f,
                    "Sheet",
                    bx + 6.0,
                    y + 12.0,
                    12.0,
                    kit::subtle(),
                    600,
                    None,
                );
                f.row_in(Rect::new(bx + 50.0, y, 44.0, 40.0), 0.0, |f| {
                    if f.text_field("hose/rows", &mut w.rows_text, "", 44.0)
                        .changed
                        && let Ok(v) = w.rows_text.trim().parse::<u32>()
                    {
                        w.rows = v.clamp(1, 16);
                    }
                });
                kit::put_line(f, "×", bx + 100.0, y + 12.0, 12.0, kit::subtle(), 600, None);
                f.row_in(Rect::new(bx + 114.0, y, 44.0, 40.0), 0.0, |f| {
                    if f.text_field("hose/cols", &mut w.cols_text, "", 44.0)
                        .changed
                        && let Ok(v) = w.cols_text.trim().parse::<u32>()
                    {
                        w.cols = v.clamp(1, 16);
                    }
                });
                y += 54.0;
            }
            if htab == 1 {
                // how a step's picture is chosen
                kit::put_line(f, "Each step", inner.x, y + 12.0, 13.0, t.ink, 600, None);
                let labels: Vec<&str> = Pick::ALL.iter().map(|p| p.label()).collect();
                let mut k = Pick::ALL.iter().position(|p| *p == w.set.pick).unwrap_or(0);
                if kit::choices(
                    f,
                    "hose/pick",
                    Rect::new(inner.x + 120.0, y, inner.w - 120.0, 40.0),
                    &labels,
                    &mut k,
                ) {
                    w.set.pick = Pick::ALL[k];
                }
                y += 50.0;
                let slide = |f: &mut Frame,
                             y: &mut f32,
                             name: &str,
                             label: &str,
                             v: &mut f32,
                             lo: f32,
                             hi: f32,
                             shown: String| {
                    kit::put_line(f, label, inner.x, *y + 6.0, 13.0, t.ink, 600, None);
                    let r = Rect::new(inner.x + 120.0, *y, inner.w - 120.0 - 70.0, 28.0);
                    f.row_in(r, 0.0, |f| {
                        f.slider(name, v, lo, hi, r.w);
                    });
                    kit::put_line(
                        f,
                        &shown,
                        r.right() + 12.0,
                        *y + 6.0,
                        12.0,
                        kit::subtle(),
                        600,
                        None,
                    );
                    *y += 36.0;
                };
                let sp = format!("{:.0} %", w.set.spacing * 100.0);
                slide(
                    f,
                    &mut y,
                    "hose/spacing",
                    "Spacing",
                    &mut w.set.spacing,
                    0.05,
                    3.0,
                    sp,
                );
                let sc = format!("{:.0} %", w.set.scatter * 100.0);
                slide(
                    f,
                    &mut y,
                    "hose/scatter",
                    "Scatter",
                    &mut w.set.scatter,
                    0.0,
                    3.0,
                    sc,
                );
                let sj = format!("{:.0} %", w.set.size_jitter * 100.0);
                slide(
                    f,
                    &mut y,
                    "hose/size-jitter",
                    "Size variety",
                    &mut w.set.size_jitter,
                    0.0,
                    0.95,
                    sj,
                );
                let tj = format!("{:.0}°", w.set.turn_jitter);
                slide(
                    f,
                    &mut y,
                    "hose/turn-jitter",
                    "Turn variety",
                    &mut w.set.turn_jitter,
                    0.0,
                    180.0,
                    tj,
                );
                kit::put_line(
                    f,
                    "Follow the stroke",
                    inner.x,
                    y + 8.0,
                    13.0,
                    t.ink,
                    600,
                    None,
                );
                kit::switch(
                    f,
                    "hose/follow",
                    Rect::new(inner.x + 160.0, y, 60.0, 32.0),
                    &mut w.set.follow,
                );
                kit::put_line(
                    f,
                    "Your colour",
                    inner.x + 260.0,
                    y + 8.0,
                    13.0,
                    t.ink,
                    600,
                    None,
                );
                kit::switch(
                    f,
                    "hose/tinted",
                    Rect::new(inner.x + 370.0, y, 60.0, 32.0),
                    &mut w.set.tinted,
                );
                kit::put_line(
                    f,
                    if w.set.tinted { "tinted" } else { "as drawn" },
                    inner.x + 430.0,
                    y + 8.0,
                    12.0,
                    kit::subtle(),
                    600,
                    None,
                );
                y += 44.0;
                // a stroke to see it
                let pr = Rect::new(inner.x, y, 420.0, 110.0);
                f.put(
                    Quad::rect(pr.x, pr.y, pr.w, pr.h, [1.0; 4])
                        .radius(10.0)
                        .border(1.0, t.line),
                );
                if !w.tips.is_empty() {
                    let (pw, ph, px) = preview(&w.hose(), colour);
                    f.picture("hose/preview", pw, ph, &px, pr);
                }
                // an animated brush (S23-T21): the pictures are frames, laid over the frames
                // after the stroke, once or looped
                let ax = pr.right() + 16.0;
                kit::put_line(f, "Animated", ax, y + 8.0, 13.0, t.ink, 600, None);
                kit::switch(
                    f,
                    "hose/animated",
                    Rect::new(ax + 100.0, y, 60.0, 32.0),
                    &mut w.set.animated,
                );
                if w.set.animated {
                    kit::put_line(f, "Loop", ax, y + 48.0, 13.0, t.ink, 600, None);
                    kit::switch(
                        f,
                        "hose/looped",
                        Rect::new(ax + 100.0, y + 40.0, 60.0, 32.0),
                        &mut w.set.looped,
                    );
                    kit::put_line(
                        f,
                        if w.set.looped {
                            "to the cut's end"
                        } else {
                            "plays once"
                        },
                        ax + 170.0,
                        y + 48.0,
                        12.0,
                        kit::subtle(),
                        600,
                        None,
                    );
                }
                if !w.note.is_empty() {
                    kit::put_line(
                        f,
                        &w.note,
                        pr.right() + 16.0,
                        y + 86.0,
                        12.0,
                        t.coral,
                        600,
                        Some(inner.right() - pr.right() - 16.0),
                    );
                }
            }
            // Save, Cancel, Delete
            let row = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let sw = kit::pill_width(f, "Save and paint");
            if kit::pill(
                f,
                "hose/save",
                Rect::new(row.right() - sw, row.y, sw, 44.0),
                "Save and paint",
                Kind::Primary,
                !w.tips.is_empty(),
            ) {
                act = Some("save");
            }
            let cw = kit::pill_width(f, "Cancel");
            if kit::pill(
                f,
                "hose/cancel",
                Rect::new(row.right() - sw - 8.0 - cw, row.y, cw, 44.0),
                "Cancel",
                Kind::Ghost,
                true,
            ) {
                act = Some("cancel");
            }
            if editing_own {
                let dw = kit::pill_width(f, "Delete");
                if kit::pill(
                    f,
                    "hose/delete",
                    Rect::new(row.x, row.y, dw, 44.0),
                    "Delete",
                    Kind::Ghost,
                    true,
                ) {
                    act = Some("delete");
                }
            }
        },
    );
    match act {
        Some("save") => match save(s) {
            Ok(()) => {
                open = false;
                f.close();
            }
            Err(e) => s.dialogs.hose.note = e,
        },
        Some("delete") => {
            if let Some(n) = s.dialogs.hose.editing.clone() {
                hose::delete(&n);
                if s.hose.as_deref() == Some(n.as_str()) {
                    s.hose = None;
                }
            }
            open = false;
            f.close();
        }
        Some("cancel") => {
            open = false;
            f.close();
        }
        Some(a) => s.actions.push(Action::Other(a.into())),
        None => {}
    }
    let w = &mut s.dialogs.hose;
    w.open = open;
    w.was = was && open;
}
