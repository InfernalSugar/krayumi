//! Manga panels on a page (S20-T12). A page is cut into panels by lines dragged across it:
//! each cut splits the panel it crosses in two, a gutter apart. Every panel is a group in
//! the Layer tab holding three layers:
//!
//! - **Panel n** (its frame): a shape layer filled white, the panel's area;
//! - **Panel n drawing**: a plain layer clipped to the frame, so its drawing stays inside;
//! - **Panel n border**: a shape layer outlining it, its own width.
//!
//! Moving a cut moves every panel it touches ("panels resize together"); the gutter and the
//! page margin change them all. Shapes are drawn from their description, so the borders
//! stay crisp at any export size. Each change is one undo step; what the page is (its cuts,
//! gutter, margin and borders) is kept with the project (`extra.mangaPage`).

use serde_json::{Value, json};

use super::Engine;
use super::shapes::{PATH, ShapeSpec};
use super::tools::colour;
use super::tools::pen::Anchor;
use crate::state::State;

pub type P = (f32, f32);

pub const OPEN: &str = "Manga panels…";
/// Actions (the window's, the canvas's drags, the Help's preview).
pub const PAGE: &str = "Panels: page";
pub const CUT: &str = "Panels: cut ";
pub const MOVE: &str = "Panels: move ";
pub const GUTTER: &str = "Panels: gutter ";
pub const MARGIN: &str = "Panels: margin ";
pub const BORDER: &str = "Panels: border ";
pub const CLOSE: &str = "Panels: close";
/// The page laid out as boxes (the pop-up's layout): "x y w h; x y w h; …" in document px.
pub const BOXES: &str = "Panels: boxes ";
/// A drag shorter than this (doc px) picks a panel instead of cutting.
const MIN_CUT: f32 = 20.0;
/// How near a cut a press picks it up to move it (screen px).
const GRAB_PX: f32 = 10.0;
/// Within this many degrees of across or down, a cut snaps straight.
const SNAP_DEG: f32 = 4.0;

/// A cut: the line through `a` and `b` (document px), splitting the panel its middle is
/// in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub a: P,
    pub b: P,
}

impl Cut {
    fn mid(&self) -> P {
        ((self.a.0 + self.b.0) / 2.0, (self.a.1 + self.b.1) / 2.0)
    }
    /// Its unit normal and offset: points `p` with `n·p = c` are on it.
    fn line(&self) -> Option<(P, f32)> {
        let (dx, dy) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
        let l = dx.hypot(dy);
        if l < 1e-3 {
            return None;
        }
        let n = (-dy / l, dx / l);
        Some((n, n.0 * self.a.0 + n.1 * self.a.1))
    }
}

/// A panel's layers (painter ids) and its border's width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelLayers {
    pub group: u32,
    pub frame: u32,
    pub drawing: u32,
    pub border: u32,
    pub width: f32,
}

/// The page.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub margin: f32,
    pub gutter: f32,
    pub cuts: Vec<Cut>,
    pub panels: Vec<PanelLayers>,
    /// the panels as boxes (x, y, w, h, document px), laid out in the pop-up: when there
    /// are any, they're the panels (and the cuts aren't used)
    pub boxes: Vec<[f32; 4]>,
}

impl Page {
    /// The margin and gutter the pop-up set (what its boxes snapped to), kept with the page.
    fn page_margin_gutter(&mut self, margin: f32, gutter: f32) {
        self.margin = margin.clamp(0.0, 1000.0);
        self.gutter = gutter.clamp(0.0, 200.0);
    }
}

/// A drag on the canvas while cutting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drag {
    /// a new cut from, to
    New(P, P),
    /// cut `i` moved: where the press was, where the pen is
    Move(usize, P, P),
}

/// The window and the canvas's part.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelsUi {
    pub open: bool,
    /// drags on the canvas cut and move panels
    pub cutting: bool,
    pub drag: Option<Drag>,
    /// the panel picked (its border's width shows)
    pub picked: usize,
    /// a new page's margin and gutter
    pub margin: f32,
    pub gutter: f32,
    /// panels made (for practice)
    pub made: u32,
    /// the panels as the canvas shows them (document px), each loop
    pub shown: Vec<Vec<P>>,
    /// the pop-up's own layout of boxes, as fractions of the page (x, y, w, h)
    pub boxes: Vec<[f32; 4]>,
    /// which of the page's panels each box is (none: a new one), so a box keeps its
    /// panel's drawing when others are added or deleted
    pub box_from: Vec<Option<usize>>,
    /// boxes snap to the margins and to each other, a gutter apart (off: free hand)
    pub snap: bool,
    /// the box picked in the pop-up
    pub box_picked: Option<usize>,
    /// a drag on a box in the pop-up: which, sizing it from its corner (else moving it),
    /// and where in it it was grabbed (fractions of the page)
    pub box_drag: Option<(usize, bool, f32, f32)>,
    /// the lines a dragged box snapped to (true: up and down), fractions of the page
    pub box_lines: Vec<(bool, f32)>,
    /// the canvas's size (document px), each loop
    pub size: (u32, u32),
}

/// A page's first layout in the pop-up: a wide panel on top, two down the left, a tall one
/// on the right (fractions of the page).
pub fn first_boxes() -> Vec<[f32; 4]> {
    vec![
        [0.04, 0.04, 0.92, 0.26],
        [0.04, 0.33, 0.44, 0.32],
        [0.51, 0.33, 0.45, 0.63],
        [0.04, 0.68, 0.44, 0.28],
    ]
}

impl Default for PanelsUi {
    fn default() -> Self {
        PanelsUi {
            open: false,
            cutting: true,
            drag: None,
            picked: 0,
            margin: 40.0,
            gutter: 16.0,
            made: 0,
            shown: Vec::new(),
            boxes: first_boxes(),
            box_from: vec![None; 4],
            snap: true,
            box_picked: None,
            box_drag: None,
            box_lines: Vec::new(),
            size: (0, 0),
        }
    }
}

/// The part of convex `poly` where `n·p ≥ c` (Sutherland–Hodgman, one edge).
fn keep(poly: &[P], n: P, c: f32) -> Vec<P> {
    let d = |p: P| n.0 * p.0 + n.1 * p.1 - c;
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let (dp, dq) = (d(p), d(q));
        if dp >= 0.0 {
            out.push(p);
        }
        if (dp >= 0.0) != (dq >= 0.0) {
            let t = dp / (dp - dq);
            out.push((p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t));
        }
    }
    out
}

fn area(poly: &[P]) -> f32 {
    let mut a = 0.0;
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        a += p.0 * q.1 - q.0 * p.1;
    }
    (a / 2.0).abs()
}

/// Whether `p` is inside convex `poly`.
pub fn inside(poly: &[P], p: P) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut sign = 0.0f32;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let c = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        if c.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}

/// Convex `poly` split along `cut`, `gutter` apart; None if it doesn't split it into two
/// usable panels.
pub fn split(poly: &[P], cut: &Cut, gutter: f32) -> Option<(Vec<P>, Vec<P>)> {
    let (n, c) = cut.line()?;
    let one = keep(poly, n, c + gutter / 2.0);
    let two = keep(poly, (-n.0, -n.1), -(c - gutter / 2.0));
    if area(&one) <= 100.0 || area(&two) <= 100.0 {
        return None;
    }
    // reading order: the upper one first, or (side by side) the left one
    let (c1, c2) = (centre(&one), centre(&two));
    let first_two = if (c1.1 - c2.1).abs() > (c1.0 - c2.0).abs() {
        c2.1 < c1.1
    } else {
        c2.0 < c1.0
    };
    Some(if first_two { (two, one) } else { (one, two) })
}

fn centre(poly: &[P]) -> P {
    let n = poly.len().max(1) as f32;
    let (x, y) = poly.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    (x / n, y / n)
}

/// The panels of a `w` × `h` page: its area inside the margin, cut in order.
pub fn layout(w: f32, h: f32, margin: f32, gutter: f32, cuts: &[Cut]) -> Vec<Vec<P>> {
    let m = margin.clamp(0.0, w.min(h) / 3.0);
    let mut polys = vec![vec![(m, m), (w - m, m), (w - m, h - m), (m, h - m)]];
    for cut in cuts {
        let mid = cut.mid();
        let Some(i) = polys.iter().position(|p| inside(p, mid)) else {
            continue;
        };
        if let Some((a, b)) = split(&polys[i], cut, gutter) {
            polys[i] = a;
            polys.insert(i + 1, b);
        }
    }
    polys
}

/// A cut snapped straight across or down when it's nearly so.
pub fn snapped(a: P, b: P) -> Cut {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let deg = dy.atan2(dx).to_degrees().rem_euclid(180.0);
    let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    if deg < SNAP_DEG || deg > 180.0 - SNAP_DEG {
        Cut {
            a: (a.0, my),
            b: (b.0, my),
        }
    } else if (deg - 90.0).abs() < SNAP_DEG {
        Cut {
            a: (mx, a.1),
            b: (mx, b.1),
        }
    } else {
        Cut { a, b }
    }
}

/// A polygon as a shape: filled, or outlined `width` wide.
fn shape_of(poly: &[P], fill: Option<[f32; 3]>, stroke: Option<([f32; 3], f32)>) -> ShapeSpec {
    let (x0, y0, x1, y1) = poly.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(a, b, c, d), p| (a.min(p.0), b.min(p.1), c.max(p.0), d.max(p.1)),
    );
    ShapeSpec {
        kind: PATH,
        a: (x0, y0),
        b: (x1, y1),
        fill,
        stroke: stroke.map(|s| s.0),
        width: stroke.map_or(1.0, |s| s.1.clamp(0.5, 400.0)),
        path: poly
            .iter()
            .map(|&p| Anchor { p, hin: p, hout: p })
            .collect(),
        closed: true,
        ..ShapeSpec::default()
    }
}

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const BLACK: [f32; 3] = [0.0, 0.0, 0.0];

/// The page's layers drawn again as its panels are now; new panels' layers made (on top).
fn relayout(e: &mut Engine, s: &mut State) -> bool {
    let Some(mut page) = s.page.clone() else {
        return false;
    };
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    let polys = shapes_of(&page, w, h);
    let depth = e.painter.undo_depth();
    for (i, poly) in polys.iter().enumerate() {
        if let Some(pl) = page.panels.get(i).copied() {
            super::shapes::redraw(e, pl.frame, &shape_of(poly, Some(WHITE), None));
            super::shapes::redraw(e, pl.border, &shape_of(poly, None, Some((BLACK, pl.width))));
        } else {
            let width = page.panels.last().map_or(4.0, |p| p.width);
            match make_panel(e, s, i + 1, poly, width) {
                Some(pl) => page.panels.push(pl),
                None => {
                    s.project.note = "There's no room for more layers.".into();
                    break;
                }
            }
        }
    }
    // (fewer panels than before, boxes deleted: the extra ones' layers go)
    while page.panels.len() > polys.len() {
        if let Some(pl) = page.panels.pop() {
            e.painter.delete_group(pl.group);
        }
    }
    // (cuts past the panels made: none)
    page.cuts.truncate(page.panels.len().saturating_sub(1));
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    s.page = Some(page);
    super::frames::sync(e, s);
    true
}

/// A panel's three layers in a group above everything, numbered `n`.
fn make_panel(
    e: &mut Engine,
    s: &mut State,
    n: usize,
    poly: &[P],
    width: f32,
) -> Option<PanelLayers> {
    let top = e.painter.layers().last()?.id;
    colour::activate(e, s, top);
    let frame = super::shapes::add_spec(
        e,
        s,
        &shape_of(poly, Some(WHITE), None),
        &format!("Panel {n}"),
    );
    if frame == 0 {
        return None;
    }
    let drawing = e.painter.add_layer(&format!("Panel {n} drawing"));
    if drawing == 0 {
        return None;
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == drawing) {
        let mut p = l.props.clone();
        p.clip = true;
        e.painter.set_layer_props(drawing, p, true);
    }
    super::frames::sync(e, s);
    colour::activate(e, s, drawing);
    let border = super::shapes::add_spec(
        e,
        s,
        &shape_of(poly, None, Some((BLACK, width))),
        &format!("Panel {n} border"),
    );
    if border == 0 {
        return None;
    }
    let group = e.painter.group_layers(&[frame, drawing, border]);
    if group != 0 {
        e.painter
            .set_group(group, &format!("Panel {n}"), true, 1.0, true);
    }
    super::frames::sync(e, s);
    s.panels_ui.made += 1;
    Some(PanelLayers {
        group,
        frame,
        drawing,
        border,
        width,
    })
}

/// A page's panels (document px) on a `w` × `h` canvas: its boxes, or its cuts' layout.
fn shapes_of(p: &Page, w: f32, h: f32) -> Vec<Vec<P>> {
    if p.boxes.is_empty() {
        return layout(w, h, p.margin, p.gutter, &p.cuts);
    }
    p.boxes
        .iter()
        .map(|b| {
            let (x0, y0) = (b[0].clamp(0.0, w), b[1].clamp(0.0, h));
            let (x1, y1) = ((b[0] + b[2]).clamp(0.0, w), (b[1] + b[3]).clamp(0.0, h));
            vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        })
        .collect()
}

/// The panels as they are now (document px).
pub fn polygons(e: &Engine, s: &State) -> Vec<Vec<P>> {
    s.page.as_ref().map_or_else(Vec::new, |p| {
        shapes_of(p, e.painter.width() as f32, e.painter.height() as f32)
    })
}

/// The panels as boxes, fractions of the page (x, y, w, h): each one's bounds.
pub fn as_fractions(polys: &[Vec<P>], w: f32, h: f32) -> Vec<[f32; 4]> {
    polys
        .iter()
        .filter(|q| !q.is_empty())
        .map(|q| {
            let xs = q.iter().map(|p| p.0);
            let ys = q.iter().map(|p| p.1);
            let (x0, x1) = (
                xs.clone().fold(f32::MAX, f32::min),
                xs.fold(f32::MIN, f32::max),
            );
            let (y0, y1) = (
                ys.clone().fold(f32::MAX, f32::min),
                ys.fold(f32::MIN, f32::max),
            );
            [x0 / w, y0 / h, (x1 - x0) / w, (y1 - y0) / h]
        })
        .collect()
}

/// A press, drag and lift on the canvas while cutting: a drag across a panel cuts it, a
/// drag from a cut moves it, a tap picks the panel (its drawing layer picked to draw on).
pub fn pointer(e: &mut Engine, s: &mut State, phase: super::Phase, at: P) {
    use super::Phase;
    match phase {
        Phase::Down => {
            let reach = GRAB_PX / s.view.zoom.max(0.01);
            let polys = polygons(e, s);
            let near = s.page.as_ref().and_then(|p| {
                p.cuts.iter().position(|c| {
                    c.line().is_some_and(|(n, cc)| {
                        // near its line, and in the gutter it makes (not inside a panel)
                        (n.0 * at.0 + n.1 * at.1 - cc).abs() <= reach.max(p.gutter / 2.0 + 2.0)
                            && !polys.iter().any(|q| inside(q, at))
                    })
                })
            });
            s.panels_ui.drag = Some(match near {
                Some(i) => Drag::Move(i, at, at),
                None => Drag::New(at, at),
            });
        }
        Phase::Move => {
            s.panels_ui.drag = match s.panels_ui.drag {
                Some(Drag::New(a, _)) => Some(Drag::New(a, at)),
                Some(Drag::Move(i, a, _)) => Some(Drag::Move(i, a, at)),
                None => None,
            };
        }
        Phase::Up => {
            let Some(d) = s.panels_ui.drag.take() else {
                return;
            };
            match d {
                Drag::New(a, b) if (b.0 - a.0).hypot(b.1 - a.1) >= MIN_CUT => {
                    let c = snapped(a, b);
                    act(
                        e,
                        s,
                        &format!("{CUT}{} {} {} {}", c.a.0, c.a.1, c.b.0, c.b.1),
                    );
                }
                Drag::New(a, _) => {
                    // a tap: the panel under it picked, its drawing layer to draw on
                    if let Some(i) = polygons(e, s).iter().position(|q| inside(q, a)) {
                        s.panels_ui.picked = i;
                        if let Some(pl) = s.page.as_ref().and_then(|p| p.panels.get(i)).copied() {
                            colour::activate(e, s, pl.drawing);
                        }
                    }
                }
                Drag::Move(i, a, b) => {
                    act(e, s, &format!("{MOVE}{i} {} {}", b.0 - a.0, b.1 - a.1));
                }
            }
        }
    }
}

/// The actions; whether `name` was one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let nums = |rest: &str| -> Vec<f32> {
        rest.split_whitespace()
            .filter_map(|x| x.parse::<f32>().ok())
            .filter(|x| x.is_finite())
            .collect()
    };
    if name == OPEN {
        s.panels_ui.open = true;
        s.panels_ui.cutting = s.page.as_ref().is_some_and(|p| p.boxes.is_empty());
        // (the pop-up's layout: the page's panels, when there's a page)
        let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
        if let Some(p) = &s.page
            && w > 0.0
            && h > 0.0
        {
            s.panels_ui.margin = p.margin;
            s.panels_ui.gutter = p.gutter;
            s.panels_ui.boxes = as_fractions(&polygons(e, s), w, h);
            s.panels_ui.box_from = (0..s.panels_ui.boxes.len()).map(Some).collect();
        }
        s.panels_ui.box_picked = None;
        s.panels_ui.box_drag = None;
    } else if name == CLOSE {
        s.panels_ui.open = false;
        s.panels_ui.drag = None;
    } else if name == PAGE {
        if s.page.is_none() {
            s.page = Some(Page {
                margin: s.panels_ui.margin,
                gutter: s.panels_ui.gutter,
                cuts: Vec::new(),
                panels: Vec::new(),
                boxes: Vec::new(),
            });
            if !relayout(e, s) || s.page.as_ref().is_some_and(|p| p.panels.is_empty()) {
                s.page = None;
            } else {
                s.panels_ui.cutting = true;
                s.project.note =
                    "Drag across a panel to cut it in two; drag a gutter to move it.".into();
            }
        }
    } else if let Some(rest) = name.strip_prefix(BOXES) {
        // the page laid out as boxes (made, or changed), from the pop-up
        let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
        // (each "x y w h", and after it the panel it was, if it was one: its drawing kept)
        let given: Vec<([f32; 4], Option<usize>)> = rest
            .split(';')
            .filter_map(|b| {
                let v = nums(b);
                (v.len() == 4 || v.len() == 5).then(|| {
                    let x = v[0].clamp(0.0, w);
                    let y = v[1].clamp(0.0, h);
                    let from = v.get(4).filter(|k| **k >= 0.0).map(|k| *k as usize);
                    ([x, y, v[2].clamp(0.0, w - x), v[3].clamp(0.0, h - y)], from)
                })
            })
            .filter(|(b, _)| b[2] >= 8.0 && b[3] >= 8.0)
            .collect();
        let boxes: Vec<[f32; 4]> = given.iter().map(|(b, _)| *b).collect();
        if !boxes.is_empty() {
            // the panels in the boxes' order: each box its own panel (a box's panel used
            // once); the panels no box is any more go, with their layers
            if let Some(p) = s.page.as_mut() {
                let old = std::mem::take(&mut p.panels);
                let mut used = vec![false; old.len()];
                let mut kept = Vec::new();
                for (_, from) in &given {
                    match from.filter(|k| *k < old.len() && !used[*k]) {
                        Some(k) => {
                            used[k] = true;
                            kept.push(Some(old[k]));
                        }
                        None => kept.push(None),
                    }
                }
                for (k, pl) in old.iter().enumerate() {
                    if !used[k] {
                        e.painter.delete_group(pl.group);
                    }
                }
                // (new boxes come after the kept ones: relayout makes their panels)
                let mut order: Vec<usize> = (0..given.len()).collect();
                order.sort_by_key(|i| kept[*i].is_none());
                p.panels = order.iter().filter_map(|i| kept[*i]).collect();
                p.boxes = order.iter().map(|i| boxes[*i]).collect();
            }
        }
        let boxes: Vec<[f32; 4]> = match &s.page {
            Some(p) if !p.boxes.is_empty() => p.boxes.clone(),
            _ => boxes,
        };
        if !boxes.is_empty() {
            let made = s.page.is_none();
            let (margin, gutter) = (s.panels_ui.margin, s.panels_ui.gutter);
            let page = s.page.get_or_insert_with(|| Page {
                margin,
                gutter,
                cuts: Vec::new(),
                panels: Vec::new(),
                boxes: Vec::new(),
            });
            page.boxes = boxes;
            page.page_margin_gutter(margin, gutter);
            page.cuts.clear();
            if !relayout(e, s) || s.page.as_ref().is_some_and(|p| p.panels.is_empty()) {
                if made {
                    s.page = None;
                }
            } else {
                s.panels_ui.cutting = false;
                s.panels_ui.made += 1;
                s.project.note = "The page's panels are made: draw in each one.".into();
                // (the pop-up's boxes as the page has them now, each its panel)
                if let Some(p) = &s.page {
                    s.panels_ui.boxes = p
                        .boxes
                        .iter()
                        .map(|b| [b[0] / w, b[1] / h, b[2] / w, b[3] / h])
                        .collect();
                    s.panels_ui.box_from = (0..p.boxes.len()).map(Some).collect();
                }
            }
        }
    } else if let Some(rest) = name.strip_prefix(CUT) {
        let v = nums(rest);
        if s.page.as_ref().is_some_and(|p| !p.boxes.is_empty()) {
            // (a page of boxes: changed in the pop-up)
            s.project.note = "This page's panels are boxes: move them in Manga panels.".into();
        } else if v.len() == 4 && s.page.is_some() {
            let cut = Cut {
                a: (v[0], v[1]),
                b: (v[2], v[3]),
            };
            let before = polygons(e, s).len();
            if let Some(p) = s.page.as_mut() {
                p.cuts.push(cut);
            }
            if polygons(e, s).len() == before {
                // (it splits nothing: not kept)
                if let Some(p) = s.page.as_mut() {
                    p.cuts.pop();
                }
                s.project.note = "Drag right across one panel to cut it.".into();
            } else {
                relayout(e, s);
            }
        }
    } else if let Some(rest) = name.strip_prefix(MOVE) {
        let v = nums(rest);
        if v.len() == 3 {
            let i = v[0] as usize;
            if let Some(c) = s.page.as_mut().and_then(|p| p.cuts.get_mut(i)) {
                c.a = (c.a.0 + v[1], c.a.1 + v[2]);
                c.b = (c.b.0 + v[1], c.b.1 + v[2]);
            }
            relayout(e, s);
        }
    } else if let Some(rest) = name.strip_prefix(GUTTER) {
        if let (Some(&g), Some(p)) = (nums(rest).first(), s.page.as_mut()) {
            p.gutter = g.clamp(0.0, 200.0);
            relayout(e, s);
        }
    } else if let Some(rest) = name.strip_prefix(MARGIN) {
        if let (Some(&m), Some(p)) = (nums(rest).first(), s.page.as_mut()) {
            p.margin = m.clamp(0.0, 1000.0);
            relayout(e, s);
        }
    } else if let Some(rest) = name.strip_prefix(BORDER) {
        let v = nums(rest);
        if v.len() == 2
            && let Some(pl) = s
                .page
                .as_mut()
                .and_then(|p| p.panels.get_mut(v[0] as usize))
        {
            pl.width = v[1].clamp(0.5, 60.0);
            relayout(e, s);
        }
    } else {
        return false;
    }
    true
}

/// Each loop: a page whose panels' layers are gone (undone) forgets those panels, and the
/// cuts that made them.
pub fn prune(e: &Engine, s: &mut State) {
    s.panels_ui.size = (e.painter.width(), e.painter.height());
    s.panels_ui.shown = if s.panels_ui.open {
        polygons(e, s)
    } else {
        Vec::new()
    };
    let Some(p) = s.page.as_mut() else {
        return;
    };
    let ls = e.painter.layers();
    let has = |id: u32| ls.iter().any(|l| l.id == id);
    let ok = p
        .panels
        .iter()
        .take_while(|pl| has(pl.frame) && has(pl.border))
        .count();
    if ok < p.panels.len() {
        p.panels.truncate(ok);
        p.cuts.truncate(ok.saturating_sub(1));
        if !p.boxes.is_empty() {
            p.boxes.truncate(ok);
        }
        if p.panels.is_empty() {
            s.page = None;
        }
    }
}

/// For the project file (by the file's layer ids).
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<Value> {
    let p = s.page.as_ref()?;
    let panels: Option<Vec<Value>> = p
        .panels
        .iter()
        .map(|pl| {
            Some(json!({
                "frame": fid(pl.frame)?, "drawing": fid(pl.drawing).unwrap_or(0),
                "border": fid(pl.border)?, "width": pl.width,
            }))
        })
        .collect();
    Some(json!({
        "margin": p.margin,
        "gutter": p.gutter,
        "cuts": p.cuts.iter().map(|c| [c.a.0, c.a.1, c.b.0, c.b.1]).collect::<Vec<_>>(),
        "boxes": p.boxes,
        "panels": panels?,
    }))
}

/// From the project file (`pid`: a file's layer id → the painter's; `group_of`: a layer's
/// group).
pub fn from_json(
    v: Option<&Value>,
    pid: impl Fn(u32) -> Option<u32>,
    group_of: impl Fn(u32) -> u32,
) -> Option<Page> {
    let v = v?;
    let f = |x: &Value| x.as_f64().map(|n| n as f32).filter(|n| n.is_finite());
    let cuts: Vec<Cut> = v
        .get("cuts")?
        .as_array()?
        .iter()
        .filter_map(|c| {
            let c = c.as_array()?;
            Some(Cut {
                a: (f(c.first()?)?, f(c.get(1)?)?),
                b: (f(c.get(2)?)?, f(c.get(3)?)?),
            })
        })
        .collect();
    let id = |x: &Value, k: &str| u32::try_from(x.get(k)?.as_u64()?).ok().and_then(&pid);
    let panels: Vec<PanelLayers> = v
        .get("panels")?
        .as_array()?
        .iter()
        .map_while(|x| {
            let frame = id(x, "frame")?;
            Some(PanelLayers {
                group: group_of(frame),
                frame,
                drawing: id(x, "drawing").unwrap_or(0),
                border: id(x, "border")?,
                width: x.get("width").and_then(f).unwrap_or(4.0).clamp(0.5, 60.0),
            })
        })
        .collect();
    if panels.is_empty() {
        return None;
    }
    let n = panels.len();
    let mut boxes: Vec<[f32; 4]> = v
        .get("boxes")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|b| {
                    let b = b.as_array()?;
                    Some([f(b.first()?)?, f(b.get(1)?)?, f(b.get(2)?)?, f(b.get(3)?)?])
                })
                .collect()
        })
        .unwrap_or_default();
    boxes.truncate(n);
    Some(Page {
        margin: v
            .get("margin")
            .and_then(f)
            .unwrap_or(40.0)
            .clamp(0.0, 1000.0),
        gutter: v
            .get("gutter")
            .and_then(f)
            .unwrap_or(16.0)
            .clamp(0.0, 200.0),
        cuts: cuts.into_iter().take(n - 1).collect(),
        panels,
        boxes,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::state::Action;

    #[test]
    fn a_cut_splits_the_panel_it_crosses_a_gutter_apart() {
        let polys = layout(
            400.0,
            600.0,
            20.0,
            10.0,
            &[Cut {
                a: (0.0, 300.0),
                b: (400.0, 300.0),
            }],
        );
        assert_eq!(polys.len(), 2);
        let top = polys[0].iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let bottom = polys[1].iter().map(|p| p.1).fold(f32::MAX, f32::min);
        assert!(
            (bottom - top - 10.0).abs() < 0.01,
            "a 10 px gutter: {top} {bottom}"
        );
        assert!(inside(&polys[0], (200.0, 100.0)) != inside(&polys[1], (200.0, 100.0)));
        // a cut whose middle is in no panel splits nothing
        let polys = layout(
            400.0,
            600.0,
            20.0,
            10.0,
            &[Cut {
                a: (0.0, 5.0),
                b: (10.0, 5.0),
            }],
        );
        assert_eq!(polys.len(), 1);
    }

    #[test]
    fn nearly_straight_cuts_snap_straight() {
        let c = snapped((10.0, 100.0), (390.0, 104.0));
        assert_eq!(c.a.1, c.b.1);
        let c = snapped((100.0, 10.0), (130.0, 300.0));
        assert_ne!(c.a.0, c.b.0, "a slanted cut stays slanted");
    }

    fn page() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(400, 600);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    fn go(e: &mut Engine, s: &mut State, a: &str) {
        assert!(e.apply(s, &Action::Other(a.into())), "{a}");
        e.tick(s, Instant::now());
    }

    /// 5 panels: across at 200 and 400, then the top and bottom rows cut down.
    fn five(e: &mut Engine, s: &mut State) {
        go(e, s, PAGE);
        go(e, s, &format!("{CUT}0 200 400 200"));
        go(e, s, &format!("{CUT}0 400 400 400"));
        go(e, s, &format!("{CUT}200 0 200 190"));
        go(e, s, &format!("{CUT}150 410 150 600"));
    }

    #[test]
    fn a_page_of_five_panels_each_clipping_its_own_drawing_with_crisp_borders() {
        let (mut e, mut s) = page();
        let steps = e.painter.history_steps().0.len();
        five(&mut e, &mut s);
        let page = s.page.clone().unwrap();
        assert_eq!(page.panels.len(), 5);
        assert_eq!(e.painter.history_steps().0.len(), steps + 5, "a step each");
        for pl in &page.panels {
            assert!(pl.group != 0, "each a group");
            let d = e
                .painter
                .layers()
                .iter()
                .find(|l| l.id == pl.drawing)
                .unwrap();
            assert!(d.props.clip, "the drawing clipped to its frame");
            assert_eq!(d.group(), pl.group);
        }
        // paint all over panel 1's drawing: it shows only inside panel 1
        let pl = page.panels[0];
        let red: Vec<u8> = [230u8, 40, 40, 255].repeat(400 * 600);
        assert!(e.painter.put_area(pl.drawing, 0, 0, 400, 600, &red));
        e.tick(&mut s, Instant::now());
        e.painter.flush();
        let polys = polygons(&e, &s);
        let px = e.painter.rgba().to_vec();
        // (PP_SAVE=<dir>: the page as a picture, to look at)
        if let Ok(dir) = std::env::var("PP_SAVE") {
            image::RgbaImage::from_raw(400, 600, px.clone())
                .unwrap()
                .save(format!("{dir}/panels.png"))
                .unwrap();
        }
        let at = |x: usize, y: usize| {
            let i = (y * 400 + x) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let (cx, cy) = (100usize, 100usize);
        assert!(inside(&polys[0], (cx as f32, cy as f32)));
        assert_eq!(
            at(cx, cy),
            [230, 40, 40, 255],
            "inside panel 1: its drawing"
        );
        let other = (300usize, 300usize);
        assert!(!inside(&polys[0], (other.0 as f32, other.1 as f32)));
        assert_eq!(
            at(other.0, other.1),
            [255, 255, 255, 255],
            "another panel: white"
        );
        // borders: solid black on the panel's edge, nothing in the middle of the gutter
        let edge_y = polys[0].iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let e_px = at(100, edge_y.floor() as usize);
        assert!(
            e_px[0] < 40 && e_px[3] == 255,
            "the border is black: {e_px:?}"
        );
        let gutter_mid = at(100, 200);
        assert_ne!(&gutter_mid[..3], &[0, 0, 0], "the gutter isn't border");
        assert_ne!(&gutter_mid[..3], &[230, 40, 40], "nor drawing");
    }

    #[test]
    fn moving_a_cut_resizes_both_panels_and_undo_forgets_cuts() {
        let (mut e, mut s) = page();
        go(&mut e, &mut s, PAGE);
        go(&mut e, &mut s, &format!("{CUT}0 300 400 300"));
        let before = polygons(&e, &s);
        go(&mut e, &mut s, &format!("{MOVE}0 0 50"));
        let after = polygons(&e, &s);
        let bottom = |p: &[P]| p.iter().map(|q| q.1).fold(f32::MIN, f32::max);
        let top = |p: &[P]| p.iter().map(|q| q.1).fold(f32::MAX, f32::min);
        assert!((bottom(&after[0]) - bottom(&before[0]) - 50.0).abs() < 0.01);
        assert!(
            (top(&after[1]) - top(&before[1]) - 50.0).abs() < 0.01,
            "together"
        );
        // the frame layer follows
        let fr = s.page.as_ref().unwrap().panels[0].frame;
        let sh = ShapeSpec::parse(
            &e.painter
                .layers()
                .iter()
                .find(|l| l.id == fr)
                .unwrap()
                .props
                .shape,
        )
        .unwrap();
        assert!((sh.b.1 - bottom(&after[0])).abs() < 0.01);
        // gutter for all
        go(&mut e, &mut s, &format!("{GUTTER}40"));
        let g = polygons(&e, &s);
        assert!((top(&g[1]) - bottom(&g[0]) - 40.0).abs() < 0.01);
        // undo back past the cut: the page forgets it
        for _ in 0..3 {
            assert!(e.apply(&mut s, &Action::Undo));
            e.tick(&mut s, Instant::now());
        }
        assert_eq!(s.page.as_ref().unwrap().panels.len(), 1);
        assert!(s.page.as_ref().unwrap().cuts.is_empty());
    }

    #[test]
    fn the_page_goes_through_the_file() {
        let (mut e, mut s) = page();
        five(&mut e, &mut s);
        let v = to_json(&s, Some).unwrap();
        let groups: std::collections::HashMap<u32, u32> = e
            .painter
            .layers()
            .iter()
            .map(|l| (l.id, l.group()))
            .collect();
        let back = from_json(Some(&v), Some, |id| groups.get(&id).copied().unwrap_or(0)).unwrap();
        assert_eq!(back, s.page.clone().unwrap());
    }
}
