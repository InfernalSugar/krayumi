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

/// The design's width; as tall as the tab needs (#1161).
const SIZE: (f32, f32) = (600.0, 0.0);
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
            let t = f.theme();
            let w = &mut s.dialogs.hose;
            // its name
            let fw = f.remaining().w;
            f.row(44.0, |f| {
                f.text_field("hose/name", &mut w.name, "Name", fw);
            });
            // one part at a time: its pictures, or how it paints
            let mut htab = f.value("hose/tab", 0.0) as usize;
            let tr = f.alloc(0.0, 74.0);
            if kit::icon_choices(f, "hose/tabs", tr, &HOSE_TABS, &mut htab) {
                f.set_value("hose/tab", htab as f32);
            }
            if htab == 0 {
                // its pictures: tiles, a click takes one out
                let n = w.tips.len();
                let per = 6usize;
                let gap = 10.0;
                let room = f.remaining().w;
                let side = (room - gap * (per as f32 - 1.0)) / per as f32;
                let rows = n.div_ceil(per).max(1);
                let grid = f.alloc(0.0, rows as f32 * (side + 22.0 + gap) - gap);
                let mut remove = None;
                for (i, tip) in w.tips.iter().enumerate() {
                    let r = Rect::new(
                        grid.x + (i % per) as f32 * (side + gap),
                        grid.y + (i / per) as f32 * (side + 22.0 + gap),
                        side,
                        side,
                    );
                    let res = f.interact(id(&format!("hose/tip/{i}")), r);
                    f.put(
                        Quad::rect(r.x, r.y, r.w, r.h, kit::well())
                            .radius(14.0)
                            .border(1.0, if res.hovered { t.coral } else { t.line }),
                    );
                    let k = (side - 16.0) / tip.w.max(tip.h) as f32;
                    let (pw, ph) = (tip.w as f32 * k, tip.h as f32 * k);
                    f.picture(
                        &format!("hose/tip/{i}/{:p}", Arc::as_ptr(&tip.rgba)),
                        tip.w,
                        tip.h,
                        &tip.rgba,
                        Rect::new(r.x + (side - pw) / 2.0, r.y + (side - ph) / 2.0, pw, ph),
                    );
                    let l = f.lay_out(
                        &format!("Picture {}", i + 1),
                        &Style::body(12.0, kit::subtle()).weight(600),
                        None,
                    );
                    f.put_text(&l, r.x + (side - l.width) / 2.0, r.bottom() + 5.0);
                    if res.hovered {
                        f.tooltip(id(&format!("hose/tip/{i}")), "Click to take it out", r);
                    }
                    if res.clicked {
                        remove = Some(i);
                    }
                }
                if n == 0 {
                    let l = f.lay_out(
                        "No pictures yet: add one, a sheet of them, or a .gih.",
                        &Style::body(14.0, kit::subtle()).weight(500),
                        Some(grid.w),
                    );
                    f.put_text(&l, grid.x, grid.y + 8.0);
                }
                if let Some(i) = remove {
                    w.tips.remove(i);
                }
                let r = f.alloc(0.0, 44.0);
                let bw = (r.w - 20.0) / 3.0;
                for (i, (name, text, a)) in [
                    ("hose/add-picture", "Add a picture…", ADD_PICTURE),
                    ("hose/add-sheet", "Add a sheet…", ADD_SHEET),
                    ("hose/add-gih", "Import a .gih…", ADD_GIH),
                ]
                .into_iter()
                .enumerate()
                {
                    if kit::pill(
                        f,
                        name,
                        Rect::new(r.x + i as f32 * (bw + 10.0), r.y, bw, 44.0),
                        text,
                        Kind::Secondary,
                        w.tips.len() < hose::MAX_TIPS,
                    ) {
                        act = Some(a);
                    }
                }
                // a sheet's cells: rows × columns
                let r = f.alloc(0.0, 44.0);
                kit::put_line(
                    f,
                    "A sheet's pictures",
                    r.x,
                    r.y + 13.0,
                    14.0,
                    kit::subtle(),
                    600,
                    None,
                );
                let fx = r.right() - 2.0 * 64.0 - 24.0;
                f.row_in(Rect::new(fx, r.y, 64.0, 44.0), 0.0, |f| {
                    if f.text_field("hose/rows", &mut w.rows_text, "", 64.0)
                        .changed
                        && let Ok(v) = w.rows_text.trim().parse::<u32>()
                    {
                        w.rows = v.clamp(1, 16);
                    }
                });
                kit::put_line(
                    f,
                    "×",
                    fx + 70.0,
                    r.y + 13.0,
                    14.0,
                    kit::subtle(),
                    600,
                    None,
                );
                f.row_in(Rect::new(r.right() - 64.0, r.y, 64.0, 44.0), 0.0, |f| {
                    if f.text_field("hose/cols", &mut w.cols_text, "", 64.0)
                        .changed
                        && let Ok(v) = w.cols_text.trim().parse::<u32>()
                    {
                        w.cols = v.clamp(1, 16);
                    }
                });
            } else {
                // how a step's picture is chosen
                let labels: Vec<&str> = Pick::ALL.iter().map(|p| p.label()).collect();
                let mut k = Pick::ALL.iter().position(|p| *p == w.set.pick).unwrap_or(0);
                if kit::labelled_choices(f, "hose/pick", "Each step", &labels, &mut k) {
                    w.set.pick = Pick::ALL[k];
                }
                let v = format!("{:.0} %", w.set.spacing * 100.0);
                kit::labelled_slider(
                    f,
                    "hose/spacing",
                    "Spacing",
                    &v,
                    &mut w.set.spacing,
                    0.05,
                    3.0,
                );
                let v = format!("{:.0} %", w.set.scatter * 100.0);
                kit::labelled_slider(
                    f,
                    "hose/scatter",
                    "Scatter",
                    &v,
                    &mut w.set.scatter,
                    0.0,
                    3.0,
                );
                let v = format!("{:.0} %", w.set.size_jitter * 100.0);
                kit::labelled_slider(
                    f,
                    "hose/size-jitter",
                    "Size variety",
                    &v,
                    &mut w.set.size_jitter,
                    0.0,
                    0.95,
                );
                let v = format!("{:.0}°", w.set.turn_jitter);
                kit::labelled_slider(
                    f,
                    "hose/turn-jitter",
                    "Turn variety",
                    &v,
                    &mut w.set.turn_jitter,
                    0.0,
                    180.0,
                );
                f.toggle_hint("hose/follow", "Follow the stroke", "", &mut w.set.follow);
                f.toggle_hint(
                    "hose/tinted",
                    "Your colour",
                    "On: tinted with the colour you paint with. Off: as drawn.",
                    &mut w.set.tinted,
                );
                // an animated brush (S23-T21): the pictures are frames, laid over the frames
                // after the stroke, once or looped
                f.toggle_hint(
                    "hose/animated",
                    "Animated",
                    "Each frame shows the next picture.",
                    &mut w.set.animated,
                );
                if w.set.animated {
                    f.toggle_hint(
                        "hose/looped",
                        "Loop",
                        "On: to the cut's end. Off: it plays once.",
                        &mut w.set.looped,
                    );
                }
                // a stroke to see it
                let r = f.alloc(0.0, 110.0);
                f.put(
                    Quad::rect(r.x, r.y, r.w, r.h, [1.0; 4])
                        .radius(16.0)
                        .border(1.0, t.line),
                );
                if !w.tips.is_empty() {
                    let (pw, ph, px) = preview(&w.hose(), colour);
                    let at = Rect::new(r.x + (r.w - pw as f32) / 2.0, r.y, pw as f32, ph as f32);
                    f.picture("hose/preview", pw, ph, &px, at);
                }
            }
            if !w.note.is_empty() {
                kit::text(f, &w.note, 13.0, t.coral, 600);
            }
            // Delete (your own), Cancel, Save and paint
            let mut items = Vec::new();
            if editing_own {
                items.push(("hose/delete", "Delete", Kind::Secondary));
            }
            items.push(("hose/cancel", "Cancel", Kind::Secondary));
            items.push(("hose/save", "Save and paint", Kind::Primary));
            if let Some(i) = kit::footer(f, &items) {
                act = Some(match items[i].0 {
                    "hose/delete" => "delete",
                    "hose/cancel" => "cancel",
                    _ if w.tips.is_empty() => "empty",
                    _ => "save",
                });
            }
        },
    );
    if act == Some("empty") {
        s.dialogs.hose.note = "Add a picture first.".into();
        act = None;
    }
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
