//! The Manga panels window (beside the canvas): lay a page's panels out as boxes on a
//! picture of the page (drag a box to move it, its corner to size it; add, split and delete
//! them; they snap to the margins and to each other a gutter apart, or go free hand), then
//! make the page; a page cut on the canvas works as before. Each panel's border.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::panels::{BORDER, BOXES, CLOSE, GUTTER, MARGIN, PanelsUi, first_boxes};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 560.0;
const PAD: f32 = 28.0;
/// How near (a fraction of the page) an edge must come to snap.
const SNAP: f32 = 0.025;
/// The smallest box (a fraction of the page).
const MIN: f32 = 0.06;
/// The corner handle's reach (logical px).
const CORNER: f32 = 14.0;

/// The ink panels are drawn in on the page picture (dark on the white page, either theme).
const PAGE_INK: [f32; 4] = [0.086, 0.086, 0.102, 1.0];

/// Snaps box `b` (fractions) to the margins (`m`) and to the `others`' edges, or a gutter
/// (`g`) from them; `sizing`: only its right and bottom edges move. The lines it snapped to
/// go in `lines` (true: up and down).
fn snap_box(
    mut b: [f32; 4],
    others: &[[f32; 4]],
    sizing: bool,
    m: (f32, f32),
    g: (f32, f32),
    lines: &mut Vec<(bool, f32)>,
) -> [f32; 4] {
    let near = |v: f32, list: &[f32]| -> Option<f32> {
        list.iter()
            .copied()
            .filter(|t| (t - v).abs() < SNAP)
            .min_by(|a, c| (a - v).abs().total_cmp(&(c - v).abs()))
    };
    for (axis, up) in [(0usize, true), (1usize, false)] {
        let (mm, gg) = if axis == 0 { (m.0, g.0) } else { (m.1, g.1) };
        let lo: Vec<f32> = std::iter::once(mm)
            .chain(others.iter().map(|o| o[axis]))
            .chain(others.iter().map(|o| o[axis] + o[axis + 2] + gg))
            .collect();
        let hi: Vec<f32> = std::iter::once(1.0 - mm)
            .chain(others.iter().map(|o| o[axis] + o[axis + 2]))
            .chain(others.iter().map(|o| o[axis] - gg))
            .collect();
        let start = b[axis];
        let end = b[axis] + b[axis + 2];
        if sizing {
            if let Some(t) = near(end, &hi) {
                b[axis + 2] = (t - start).max(MIN);
                lines.push((up, t));
            }
            continue;
        }
        let l = near(start, &lo);
        let r = near(end, &hi);
        match (l, r) {
            (Some(l), Some(r)) if (r - end).abs() < (l - start).abs() => {
                b[axis] = r - b[axis + 2];
                lines.push((up, r));
            }
            (Some(l), _) => {
                b[axis] = l;
                lines.push((up, l));
            }
            (None, Some(r)) => {
                b[axis] = r - b[axis + 2];
                lines.push((up, r));
            }
            (None, None) => {}
        }
    }
    b
}

/// The box `b` cut in two a gutter apart, across its longer side; none when the halves
/// would be smaller than the smallest box.
fn split(b: [f32; 4], g: (f32, f32)) -> Option<([f32; 4], [f32; 4])> {
    let (a, c) = if b[2] >= b[3] * 0.75 {
        let w = (b[2] - g.0) / 2.0;
        ([b[0], b[1], w, b[3]], [b[0] + w + g.0, b[1], w, b[3]])
    } else {
        let h = (b[3] - g.1) / 2.0;
        ([b[0], b[1], b[2], h], [b[0], b[1] + h + g.1, b[2], h])
    };
    (a[2] >= MIN && a[3] >= MIN && c[2] >= MIN && c[3] >= MIN).then_some((a, c))
}

/// The boxes as the page's action wants them (document px).
fn boxes_action(ui: &PanelsUi) -> String {
    let (w, h) = (ui.size.0.max(1) as f32, ui.size.1.max(1) as f32);
    let parts: Vec<String> = ui
        .boxes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            // (and the panel it is, -1 for a new one: its drawing stays with it)
            let from = ui
                .box_from
                .get(i)
                .copied()
                .flatten()
                .map_or(-1, |k| k as i64);
            format!(
                "{} {} {} {} {from}",
                (b[0] * w).round(),
                (b[1] * h).round(),
                (b[2] * w).round(),
                (b[3] * h).round()
            )
        })
        .collect();
    format!("{BOXES}{}", parts.join("; "))
}

/// A slider with its name and value above it, `w` wide at (x, y): 52 tall.
fn slider_at(
    f: &mut Frame,
    name: &str,
    label: &str,
    value: &str,
    v: &mut f32,
    range: (f32, f32),
    r: Rect,
) -> bool {
    let t = f.theme();
    let l = f.lay_out(label, &Style::body(14.0, t.label).weight(600), None);
    let vl = f.lay_out(value, &Style::body(14.0, kit::subtle()).weight(600), None);
    f.put_text(&l, r.x, r.y);
    f.put_text(&vl, r.right() - vl.width, r.y);
    let mut changed = false;
    f.column_in(Rect::new(r.x, r.y + 24.0, r.w, 28.0), 0.0, |f| {
        changed = f.slider(name, v, range.0, range.1, r.w).changed;
    });
    changed
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.panels_ui.open {
        return;
    }
    let page = s.page.clone();
    let cut_page = page.as_ref().is_some_and(|p| p.boxes.is_empty());
    let mut ui = s.panels_ui.clone();
    if ui.boxes.is_empty() && page.is_none() {
        ui.boxes = first_boxes();
    }
    ui.box_from.resize(ui.boxes.len(), None);
    let (dw, dh) = (ui.size.0.max(1) as f32, ui.size.1.max(1) as f32);
    let aspect = if ui.size.0 > 0 && ui.size.1 > 0 {
        dh / dw
    } else {
        1.414
    };
    let w = W.min(card.w - 32.0);
    let iw = w - 2.0 * PAD;
    // what's above and below the page picture
    // (the sliders: when the window is short, they step aside so the buttons always fit)
    let sliders = 20.0
        + 1.0
        + 20.0
        + 52.0
        + 20.0
        + 52.0
        + if page.is_some() { 20.0 + 52.0 } else { 0.0 }
        + if cut_page { 20.0 + 28.0 } else { 0.0 };
    let base = PAD + 44.0 + 20.0 + 44.0 + 20.0 /* page */ + 20.0 + 44.0 + 12.0 + 40.0
        + 24.0 + 1.0 + 18.0 + 44.0 + 24.0;
    let compact = card.h - 32.0 < base + sliders + 200.0;
    // (compact: the margin and the gutter side by side, nothing else)
    let fixed = base
        + if compact {
            20.0 + 1.0 + 20.0 + 52.0
        } else {
            sliders
        };
    let room = (card.h - 32.0 - fixed).max(80.0);
    let ph = (iw * aspect).min(440.0).min(room);
    let pw = (ph / aspect).min(iw);
    let h = (fixed + ph).min(card.h - 32.0);
    let r = Rect::new(card.right() - w - 16.0, card.y + 16.0, w, h);
    let mut acts: Vec<String> = Vec::new();
    // (margins and gutters as fractions of the page, for snapping and splitting)
    let m = (ui.margin / dw, ui.margin / dh);
    let g = (ui.gutter / dw, ui.gutter / dh);
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Manga panels", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(28.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(28.0)
                .border(1.0, t.line),
        );
        let x = r.x + PAD;
        let mut y = r.y + PAD;
        // the title and Close
        let head = f.lay_out("Manga panels", &Style::display(26.0, t.ink).weight(800), None);
        f.put_text(&head, x, y + (44.0 - head.height) / 2.0);
        let xr = Rect::new(r.right() - PAD - 44.0, y, 44.0, 44.0);
        if kit::pill(f, "panels/x", xr, "✕", Kind::Ghost, true) {
            acts.push(CLOSE.into());
        }
        y += 44.0 + 20.0;
        // Snap or Free hand
        let mut k = if ui.snap { 0 } else { 1 };
        f.column_in(Rect::new(x, y, iw, 44.0), 0.0, |f| {
            if f.tabs("panels/mode", &["Snap", "Free hand"], &mut k).changed {
                ui.snap = k == 0;
            }
        });
        y += 44.0 + 20.0;
        // the page: its boxes, dragged to move, by the corner to size
        let pr = Rect::new(x + (iw - pw) / 2.0, y, pw, ph);
        f.put(
            Quad::rect(pr.x, pr.y, pr.w, pr.h, [1.0, 1.0, 1.0, 1.0])
                .radius(14.0)
                .border(1.0, t.line),
        );
        let res = f.interact(id("panels/editor"), pr);
        f.describe(
            "panels/editor",
            Role::Canvas,
            "The page: drag a panel to move it, its corner to size it",
        );
        let p = f.pointer();
        let at = ((p.x - pr.x) / pr.w, (p.y - pr.y) / pr.h);
        let rect_of = |b: &[f32; 4]| {
            Rect::new(pr.x + b[0] * pr.w, pr.y + b[1] * pr.h, b[2] * pr.w, b[3] * pr.h)
        };
        if p.pressed && res.hovered {
            // the top box under the press: its corner sizes it, the rest moves it
            let hit = ui.boxes.iter().enumerate().rev().find_map(|(i, b)| {
                let br = rect_of(b);
                let corner = (p.x - br.right()).abs() <= CORNER && (p.y - br.bottom()).abs() <= CORNER;
                if corner {
                    Some((i, true))
                } else if br.contains(p.x, p.y) {
                    Some((i, false))
                } else {
                    None
                }
            });
            match hit {
                Some((i, sizing)) => {
                    let b = ui.boxes[i];
                    ui.box_picked = Some(i);
                    ui.picked = i;
                    ui.box_drag = Some((i, sizing, at.0 - b[0], at.1 - b[1]));
                }
                None => {
                    ui.box_picked = None;
                    ui.box_drag = None;
                }
            }
        }
        if let Some((i, sizing, gx, gy)) = ui.box_drag {
            if p.down && i < ui.boxes.len() {
                let mut b = ui.boxes[i];
                if sizing {
                    b[2] = (at.0 - b[0]).clamp(MIN, 1.0 - b[0]);
                    b[3] = (at.1 - b[1]).clamp(MIN, 1.0 - b[1]);
                } else {
                    b[0] = (at.0 - gx).clamp(0.0, 1.0 - b[2]);
                    b[1] = (at.1 - gy).clamp(0.0, 1.0 - b[3]);
                }
                ui.box_lines.clear();
                if ui.snap {
                    let others: Vec<[f32; 4]> = ui
                        .boxes
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, o)| *o)
                        .collect();
                    b = snap_box(b, &others, sizing, m, g, &mut ui.box_lines);
                    b[0] = b[0].clamp(0.0, 1.0 - b[2].min(1.0));
                    b[1] = b[1].clamp(0.0, 1.0 - b[3].min(1.0));
                }
                ui.boxes[i] = b;
                f.again_at(std::time::Instant::now());
            } else {
                ui.box_drag = None;
                ui.box_lines.clear();
            }
        }
        // the snap lines, while dragging
        for (up, v) in &ui.box_lines {
            let q = if *up {
                Quad::rect(pr.x + v * pr.w - 1.0, pr.y, 2.0, pr.h, alpha(t.coral, 0.85))
            } else {
                Quad::rect(pr.x, pr.y + v * pr.h - 1.0, pr.w, 2.0, alpha(t.coral, 0.85))
            };
            f.put(q);
        }
        for (i, b) in ui.boxes.iter().enumerate() {
            let br = rect_of(b);
            let on = ui.box_picked == Some(i);
            // (each box its own control too: the keyboard and screen readers pick it)
            let bname = format!("panels/box/{i}");
            if f.interact(id(&bname), br).clicked && ui.box_drag.is_none() {
                ui.box_picked = Some(i);
                ui.picked = i;
            }
            f.describe(&bname, Role::Button, &format!("Panel {}", i + 1));
            f.put(
                Quad::rect(
                    br.x,
                    br.y,
                    br.w,
                    br.h,
                    if on {
                        alpha(t.coral, 0.14)
                    } else {
                        [1.0, 1.0, 1.0, 0.4]
                    },
                )
                .border(4.0, PAGE_INK),
            );
            if on {
                f.put(
                    Quad::rect(br.x - 3.0, br.y - 3.0, br.w + 6.0, br.h + 6.0, [0.0; 4])
                        .border(3.0, t.coral),
                );
            }
            let n = f.lay_out(
                &(i + 1).to_string(),
                &Style::body(12.0, alpha(PAGE_INK, 0.55)).weight(700),
                None,
            );
            f.put_text(&n, br.x + 9.0, br.y + 7.0);
            f.put(
                Quad::rect(br.right() - 9.0, br.bottom() - 9.0, 16.0, 16.0, if on { t.coral } else { PAGE_INK })
                    .radius(8.0)
                    .border(2.0, [1.0, 1.0, 1.0, 1.0]),
            );
        }
        y += ph + 20.0;
        // Add, Split, Delete
        let bw = (iw - 20.0) / 3.0;
        let picked = ui.box_picked.filter(|i| *i < ui.boxes.len());
        if kit::pill(f, "panels/add", Rect::new(x, y, bw, 44.0), "+ Add a panel", Kind::Secondary, true) {
            ui.boxes.push([0.3, 0.38, 0.4, 0.24]);
            ui.box_from.push(None);
            ui.box_picked = Some(ui.boxes.len() - 1);
        }
        if kit::pill(
            f,
            "panels/split",
            Rect::new(x + bw + 10.0, y, bw, 44.0),
            "Split it",
            Kind::Secondary,
            picked.is_some_and(|i| split(ui.boxes[i], g).is_some()),
        ) && let Some(i) = picked
            && let Some((a, b)) = split(ui.boxes[i], g)
        {
            ui.boxes[i] = a;
            ui.boxes.push(b);
            ui.box_from.push(None);
        }
        if kit::pill(
            f,
            "panels/delete",
            Rect::new(x + 2.0 * (bw + 10.0), y, bw, 44.0),
            "Delete",
            Kind::Ghost,
            picked.is_some() && ui.boxes.len() > 1,
        ) && let Some(i) = picked
            && ui.boxes.len() > 1
        {
            ui.boxes.remove(i);
            if i < ui.box_from.len() {
                ui.box_from.remove(i);
            }
            ui.box_picked = None;
        }
        y += 44.0 + 12.0;
        let hint = if ui.snap {
            "Snap: panels line up with the margins and each other, a gutter apart. Drag a panel to move it, its corner to size it."
        } else {
            "Free hand: panels go exactly where you drop them. Drag a panel to move it, its corner to size it."
        };
        let hl = f.lay_out(hint, &Style::body(13.0, kit::subtle()), Some(iw));
        f.put_text(&hl, x, y);
        y += 40.0;
        if compact {
            // the margin and the gutter, side by side
            y += 20.0;
            f.put(Quad::rect(x, y, iw, 1.0, t.line));
            y += 1.0 + 20.0;
            let hw = (iw - 20.0) / 2.0;
            let mut mg = ui.margin;
            if slider_at(
                f,
                "panels/margin",
                "Margin",
                &format!("{} px", mg.round()),
                &mut mg,
                (0.0, 200.0),
                Rect::new(x, y, hw, 52.0),
            ) {
                ui.margin = mg.round();
                if cut_page {
                    acts.push(format!("{MARGIN}{}", ui.margin));
                }
            }
            let mut gt = ui.gutter;
            if slider_at(
                f,
                "panels/gutter",
                "Gutter",
                &format!("{} px", gt.round()),
                &mut gt,
                (0.0, 80.0),
                Rect::new(x + hw + 20.0, y, hw, 52.0),
            ) {
                ui.gutter = gt.round();
                if cut_page {
                    acts.push(format!("{GUTTER}{}", ui.gutter));
                }
            }
            y += 52.0;
        }
        if !compact {
        y += 20.0;
        f.put(Quad::rect(x, y, iw, 1.0, t.line));
        y += 1.0 + 20.0;
        // the margin and the gutter (what boxes snap to; a page cut on the canvas, too)
        let mut mg = ui.margin;
        if slider_at(
            f,
            "panels/margin",
            "Margin",
            &format!("{} px", mg.round()),
            &mut mg,
            (0.0, 200.0),
            Rect::new(x, y, iw, 52.0),
        ) {
            ui.margin = mg.round();
            if cut_page {
                acts.push(format!("{MARGIN}{}", ui.margin));
            }
        }
        y += 52.0 + 20.0;
        let mut gt = ui.gutter;
        if slider_at(
            f,
            "panels/gutter",
            "Gutter",
            &format!("{} px", gt.round()),
            &mut gt,
            (0.0, 80.0),
            Rect::new(x, y, iw, 52.0),
        ) {
            ui.gutter = gt.round();
            if cut_page {
                acts.push(format!("{GUTTER}{}", ui.gutter));
            }
        }
        y += 52.0;
        // the picked panel's border, once the page is made
        if let Some(pg) = &page {
            y += 20.0;
            let k = ui.picked.min(pg.panels.len().saturating_sub(1));
            if let Some(pl) = pg.panels.get(k) {
                let mut bw = pl.width;
                if slider_at(
                    f,
                    "panels/border",
                    &format!("Panel {}'s border", k + 1),
                    &format!("{} px", bw.round()),
                    &mut bw,
                    (0.0, 30.0),
                    Rect::new(x, y, iw, 52.0),
                ) {
                    acts.push(format!("{BORDER}{k} {}", bw.round().max(0.5)));
                }
            }
            y += 52.0;
        }
        // a page cut on the canvas: drags there cut and move its panels
        if cut_page {
            y += 20.0;
            f.column_in(Rect::new(x, y, iw, 28.0), 0.0, |f| {
                f.toggle("panels/cutting", "Cut and move on the canvas", &mut ui.cutting);
            });
            y += 28.0;
        }
        }
        // the foot: start again, make (or update) the page, done
        y += 24.0;
        f.put(Quad::rect(r.x, y, r.w, 1.0, t.line));
        y += 1.0 + 18.0;
        let fw = (iw - 20.0) / 3.0;
        if kit::pill(f, "panels/reset", Rect::new(x, y, fw, 44.0), "Start again", Kind::Secondary, true) {
            // (a page made: back to its panels as they are; else the first layout)
            if page.is_some() && !ui.shown.is_empty() {
                ui.boxes = crate::shell::engine::panels::as_fractions(&ui.shown, dw, dh);
                ui.box_from = (0..ui.boxes.len()).map(Some).collect();
            } else {
                ui.boxes = first_boxes();
                ui.box_from = vec![None; ui.boxes.len()];
            }
            ui.box_picked = None;
        }
        let make = if page.is_some() {
            "Update the page"
        } else {
            "Make the page"
        };
        if kit::pill(
            f,
            "panels/page",
            Rect::new(x + fw + 10.0, y, fw, 44.0),
            make,
            Kind::Primary,
            !ui.boxes.is_empty(),
        ) {
            acts.push(boxes_action(&ui));
        }
        if kit::pill(
            f,
            "panels/close",
            Rect::new(x + 2.0 * (fw + 10.0), y, fw, 44.0),
            "Done",
            Kind::Secondary,
            true,
        ) || kit::esc(f)
        {
            acts.push(CLOSE.into());
        }
    });
    s.panels_ui.margin = ui.margin;
    s.panels_ui.gutter = ui.gutter;
    s.panels_ui.cutting = ui.cutting;
    s.panels_ui.picked = ui.picked;
    s.panels_ui.snap = ui.snap;
    s.panels_ui.boxes = ui.boxes;
    s.panels_ui.box_from = ui.box_from;
    s.panels_ui.box_picked = ui.box_picked;
    s.panels_ui.box_drag = ui.box_drag;
    s.panels_ui.box_lines = ui.box_lines;
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_snaps_to_the_margin_and_a_gutter_from_its_neighbour() {
        let m = (0.04, 0.04);
        let g = (0.03, 0.03);
        let other = [0.04, 0.04, 0.4, 0.3];
        let mut lines = Vec::new();
        // dropped near the margin on the left, near the other's foot a gutter down
        let b = snap_box([0.05, 0.355, 0.3, 0.2], &[other], false, m, g, &mut lines);
        assert!((b[0] - 0.04).abs() < 1e-5, "left edge on the margin: {b:?}");
        assert!(
            (b[1] - 0.37).abs() < 1e-5,
            "a gutter under the other: {b:?}"
        );
        assert_eq!(lines.len(), 2);
        // free of everything: left as it is
        let mut lines = Vec::new();
        let b = snap_box([0.5, 0.5, 0.2, 0.2], &[other], false, m, g, &mut lines);
        assert_eq!(b, [0.5, 0.5, 0.2, 0.2]);
        assert!(lines.is_empty());
    }

    #[test]
    fn a_split_leaves_a_gutter_between_the_halves() {
        let (a, b) = split([0.0, 0.0, 0.5, 0.2], (0.02, 0.02)).unwrap();
        assert!((a[2] - 0.24).abs() < 1e-5 && (b[0] - 0.26).abs() < 1e-5);
        let (a, b) = split([0.0, 0.0, 0.2, 0.6], (0.02, 0.02)).unwrap();
        assert!((a[3] - 0.29).abs() < 1e-5 && (b[1] - 0.31).abs() < 1e-5);
        // too small to cut (the gutter wider than the halves): no split
        assert!(split([0.0, 0.0, 0.08, 0.08], (0.05, 0.05)).is_none());
    }

    #[test]
    fn the_boxes_go_to_the_page_in_document_pixels() {
        let ui = PanelsUi {
            size: (1000, 2000),
            boxes: vec![[0.1, 0.2, 0.3, 0.4]],
            ..PanelsUi::default()
        };
        assert_eq!(boxes_action(&ui), format!("{BOXES}100 400 300 800 -1"));
        let ui = PanelsUi {
            box_from: vec![Some(2)],
            ..ui
        };
        assert_eq!(boxes_action(&ui), format!("{BOXES}100 400 300 800 2"));
    }
}
