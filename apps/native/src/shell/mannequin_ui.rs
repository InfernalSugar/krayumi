//! The pose mannequin's card (canvas menu › More › Pose mannequin…; a guide layer's menu ›
//! Pose the mannequin…): the figure, posed by dragging its joints (a drag elsewhere turns
//! the view, scrolling comes closer), and three tabs:
//!
//! - **Pose:** ready-made poses, Random, the picked joint's bend, twist and side, your
//!   poses (Save pose).
//! - **Figure:** man, woman, child or hand; heads tall; build.
//! - **Camera:** angles to start from, round and up/down, the lens, zoom, the light.
//!
//! Then Place as guide (Update the guide), Use as reference, gesture practice, Done. The
//! engine side is [`crate::shell::engine::mannequin`].

use std::sync::Arc;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::mannequin::render::LENSES;
use crate::shell::engine::mannequin::render::{Camera, Close, Drawn};
use crate::shell::engine::mannequin::rig::{self, Figure, V3};
use crate::shell::engine::mannequin::{
    ANGLES, COPY_SIDE_OP, FORGET_OP, GESTURE_OP, GESTURE_STOP, GESTURE_TIMES, GUIDE_OP, LOAD_OP,
    MIRROR_OP, REDO_OP, REFERENCE_OP, RESET_JOINT_OP, SAVE_OP, Shown, Spec, UNDO_OP,
    copy_side_name, mine, random_spec,
};
use crate::shell::engine::mannequin::{
    FIGURE_OP, FORGET_FIGURE_OP, GUIDE_COLOURS_OP, HAND_OP, IkDrag, OWN_COLOURS_OP, PIN_OP,
    RingDrag,
};
use crate::shell::kit;
use crate::shell::panel::HEAD_H;
use crate::state::{Action, State};

/// The canvas menu's item.
pub const ITEM: &str = "Pose mannequin…";
const PAD: f32 = 16.0;
const TABS: [(&str, &str); 4] = [
    ("M12 4a2 2 0 1 0 0 4 M12 8v6 M8 21l4-7 4 7 M6 11h12", "Pose"),
    ("M12 3a3 3 0 1 0 0 6 M7 21v-9h10v9", "Figure"),
    ("M3 7h13v10H3z M16 10l5-3v10l-5-3", "Camera"),
    (
        "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M9 10h.01 M15 10h.01 M9 15c2 2 4 2 6 0",
        "Face",
    ),
];
/// A tab's height, and its rows'.
const TAB_H: f32 = 270.0;
const ROW: f32 = 36.0;
/// How near a joint's handle a press picks it (px).
const NEAR: f32 = 14.0;

thread_local! {
    /// This thread draws the pose window (not the main one).
    static POSE_WINDOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Marks this thread as the pose window's.
pub fn mark_pose_window() {
    POSE_WINDOW.with(|p| p.set(true));
}

fn is_pose_window() -> bool {
    POSE_WINDOW.with(|p| p.get())
}

/// The main window's note while the pose room is in its own window.
fn in_window_note(f: &mut Frame, card: Rect, s: &mut State) {
    let (w, h) = (340.0, 124.0);
    let ui = crate::shell::corners::clear_of(card);
    let rect = Rect::new(ui.right() - w - 16.0, ui.y + 16.0, w, h);
    let rect = crate::shell::corners::clear_of_cards(rect, s);
    let mut back = false;
    let mut done = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Pose mannequin", rect);
        kit::glass(f, rect, kit::POPOVER_RADIUS);
        let inner = rect.inset(PAD);
        let l = f.lay_out(
            "Posing in its own window",
            &Style::display(22.0, t.ink).weight(800),
            Some(inner.w),
        );
        f.put_text(&l, inner.x, inner.y - 2.0);
        let l = f.lay_out(
            "Place as guide there draws it here.",
            &Style::body(12.0, kit::subtle()),
            Some(inner.w),
        );
        f.put_text(&l, inner.x, inner.y + 30.0);
        let y = inner.bottom() - 36.0;
        let text = "Bring it back";
        let bw = kit::pill_width(f, text);
        back = kit::pill(
            f,
            "mannequin/bring-back",
            Rect::new(inner.x, y, bw, 36.0),
            text,
            Kind::Secondary,
            true,
        );
        let dw = kit::pill_width(f, "Done");
        done = kit::pill(
            f,
            "mannequin/window-done",
            Rect::new(inner.right() - dw, y, dw, 36.0),
            "Done",
            Kind::Ghost,
            true,
        );
    });
    if back {
        s.mannequin.bring_back = true;
    }
    if done {
        s.mannequin.bring_back = true;
        s.mannequin.open = false;
    }
}

/// The tabs, their rows, the buttons and the gesture row, top to bottom: their height less
/// the tab's rows.
const BELOW_ROWS: f32 = 48.0 + 8.0 + 48.0 + 40.0;

/// The room inside a window's padding.
fn within(r: Rect) -> Rect {
    Rect::new(r.x + 28.0, r.y + 24.0, r.w - 56.0, r.h - 48.0)
}

/// Where things go: the card (or the pose room), the picture, and the tabs and buttons.
fn layout(f: &Frame, card: Rect, popped: bool) -> (Rect, Rect, Rect) {
    if popped {
        // the pose room: the whole window, the picture large, the tabs at the side
        let rect = f.window().inset(12.0);
        let inner = within(rect);
        let side_w = (inner.w * 0.3).clamp(380.0, 460.0);
        let top = inner.y + HEAD_H;
        let view = Rect::new(inner.x, top, inner.w - side_w - PAD, inner.bottom() - top);
        let side = Rect::new(view.right() + PAD, top, side_w, inner.bottom() - top);
        return (rect, view, side);
    }
    let w = (card.w * 0.42).clamp(500.0, 560.0);
    // (never past the window's bottom: over the timeline when it must)
    let h = kit::card_room(f).min(860.0);
    let ui = crate::shell::corners::clear_of(card);
    let y = kit::card_top(f, ui).min(f.window().bottom() - 8.0 - h);
    let rect = Rect::new(ui.right() - w - 16.0, y, w, h);
    let inner = within(rect);
    let view_h = (inner.h - HEAD_H - 8.0 - TAB_H - BELOW_ROWS).clamp(160.0, 520.0);
    let view = Rect::new(inner.x, inner.y + HEAD_H, inner.w, view_h);
    // (in a short window the tab's rows scroll, the buttons under them staying)
    let below = (inner.bottom() - view.bottom() - 8.0).min(TAB_H + BELOW_ROWS);
    let side = Rect::new(inner.x, view.bottom() + 8.0, inner.w, below);
    (rect, view, side)
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.mannequin.open || s.home.shown {
        return;
    }
    // a figure being chosen or read: picked up when it's there
    if crate::shell::engine::mannequin::take_read(s) {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(120));
    }
    // in its own window: a note in its place, and a way to bring it back
    if s.mannequin.in_window {
        in_window_note(f, card, s);
        return;
    }
    let popped = s.mannequin.popped;
    let (rect, view, side) = layout(f, card, popped);
    let inner = within(rect);
    let (vw, vh) = (view.w.max(1.0) as u32, view.h.max(1.0) as u32);
    s.mannequin.area = [view.x, view.y, view.w, view.h];
    // the picture, drawn again when the figure, its size or the closer look changed (rougher
    // while a drag is under way, sharp again after)
    let m = &mut s.mannequin;
    let fast = m.drag.is_some() || m.panning.is_some() || m.ring.is_some() || m.ik_drag.is_some();
    let stale = !matches!(&m.shown, Some(sh) if sh.spec == m.spec && (sh.w, sh.h) == (vw, vh)
        && sh.close == m.close && sh.fast == fast && sh.lamps == m.lamps);
    if stale {
        let d = m
            .spec
            .draw_close_lit(vw, vh, m.close, fast, m.held, m.lamps.as_ref());
        m.shown = Some(Shown {
            spec: m.spec.clone(),
            w: vw,
            h: vh,
            close: m.close,
            fast,
            lamps: m.lamps.clone(),
            drawn: Arc::new(d),
        });
    }
    let drawn = m.shown.as_ref().map(|sh| sh.drawn.clone());
    let rig = m.spec.rig();
    let mut acts: Vec<String> = Vec::new();
    let mut close = false;
    let mut spec = m.spec.clone();
    let mut tab = m.tab;
    let mut picked = m.picked;
    let gesture = m
        .gesture
        .as_ref()
        .map(|g| (g.every, g.left(std::time::Instant::now())));
    let guide = m.guide;
    let mine_list: Vec<String> = mine(m).iter().map(|(n, _)| n.clone()).collect();
    let free_name = crate::shell::engine::mannequin::free_name(mine(m));
    let closer = m.close;
    let figs = Figures {
        list: crate::shell::engine::mannequin::figures(m).to_vec(),
        busy: m.asking.0.is_some() || m.reading.0.is_some(),
        licence: m.spec.figure_model().map(|x| x.licence.clone()),
    };
    let mut add_figure = false;
    let mut own_window = false;
    // (this is the pose window itself: no Own window button)
    let s_window = is_pose_window();
    // a 3D figure's expressions (its Face tab)
    let faces: Vec<String> = figs
        .licence
        .as_ref()
        .and_then(|_| m.spec.figure_model())
        .map(|x| x.expression_names())
        .unwrap_or_default();
    let mut gaze_held = m.gaze_held;
    // the picked joint's rotation rings, as the picture shows them
    let shown_pose = m.shown.as_ref().map(|sh| sh.spec.pose.clone());
    let ring_geo: Vec<Ring> = match (&drawn, picked, &shown_pose) {
        (Some(d), Some(pk), Some(pose)) if pk < rig.joints.len() && rig.movable(pk) => {
            rings(&rig, pose, &d.camera, pk, ring_px(view.w, view.h))
        }
        _ => Vec::new(),
    };
    let ring_held = m.ring.map(|r| r.k);
    let ring_hover = if m.drag.is_none() && m.panning.is_none() && ring_held.is_none() {
        let p = f.pointer();
        ring_hit(&ring_geo, p.x - view.x, p.y - view.y).map(|h| h.0)
    } else {
        None
    };
    let can_undo = !m.past.is_empty() || m.settled.as_ref().is_some_and(|w| !w.same_pose(&m.spec));
    let can_redo = !m.undone.is_empty();
    let body = !m.spec.figure.is_hand();
    let ik_on = m.ik && body;
    let pins = m.spec.pins.clone();
    let mut toggle_ik = false;
    let (mut toggle_pop, mut zoom_by, mut fit, mut onto_joint) = (false, None, false, false);
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        kit::card_seen(rect);
        kit::glass(f, rect, kit::WINDOW_RADIUS);
        // the title
        let l = f.lay_out(
            "Pose mannequin",
            &Style::display(24.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, inner.x, inner.y + (36.0 - l.height) / 2.0);
        let xr = Rect::new(inner.right() - 36.0, inner.y, 36.0, 36.0);
        close = kit::close_button(f, "mannequin/close", xr);
        // (what's beside it ends here)
        let tools = xr.x - 8.0;
        // pop out to the pose room, or back in
        let pop = if popped { "Pop in" } else { "Pop out" };
        let pw = kit::pill_width(f, pop);
        if kit::pill(
            f,
            "mannequin/pop",
            Rect::new(tools - pw, inner.y, pw, 36.0),
            pop,
            Kind::Secondary,
            true,
        ) {
            toggle_pop = true;
        }
        // its own window (to put on another monitor), if this is the main window
        if !s_window {
            let text = "Own window";
            let bw = kit::pill_width(f, text);
            if kit::pill(
                f,
                "mannequin/own-window",
                Rect::new(tools - pw - 8.0 - bw, inner.y, bw, 36.0),
                text,
                Kind::Ghost,
                true,
            ) {
                own_window = true;
            }
        }
        if popped {
            let note = "Drag a joint to pose · drag elsewhere to turn · Shift+drag to move · scroll to zoom";
            let n = f.lay_out(note, &Style::body(12.0, kit::subtle()), None);
            f.put_text(
                &n,
                tools - pw - 16.0 - n.width - if s_window { 0.0 } else { 120.0 },
                inner.y + (36.0 - n.height) / 2.0,
            );
        }
        // the figure and its joints
        f.put(Quad::rect(view.x, view.y, view.w, view.h, alpha(t.ink, 0.05)).radius(14.0));
        if let Some(d) = &drawn {
            f.picture(
                "mannequin/view",
                d.w,
                d.h,
                &d.rgba,
                Rect::new(view.x, view.y, d.w as f32, d.h as f32),
            );
            for &(j, x, y) in &d.joints {
                if x < 0.0 || y < 0.0 || x > view.w || y > view.h || !d_shows(&rig, d, j) {
                    continue;
                }
                let p = rig.joints[j].parent;
                // (moving hands and feet: the hands, feet and hips are what to grab; the
                // root has no handle otherwise)
                let grab = ik_on && reaches(&rig, j);
                if p.is_none() && !grab {
                    continue;
                }
                let lit = p.is_some() && p == picked;
                let r = if lit || grab { 7.0 } else { 5.0 };
                let c = if lit { t.coral } else { [1.0, 1.0, 1.0, 1.0] };
                let edge = if grab { t.coral } else { alpha(t.ink, 0.7) };
                f.put(
                    Quad::rect(view.x + x - r, view.y + y - r, r * 2.0, r * 2.0, c)
                        .radius(r)
                        .border(if grab { 2.5 } else { 1.5 }, edge),
                );
            }
            // pinned hands and feet: a pin on them
            for pin in &pins {
                if let Some(&(_, x, y)) = d.joints.iter().find(|(j, ..)| *j == pin.end) {
                    let (x, y) = (view.x + x, view.y + y);
                    f.put(Quad::rect(x - 1.5, y - 20.0, 3.0, 14.0, t.ink));
                    f.put(
                        Quad::rect(x - 6.0, y - 26.0, 12.0, 12.0, t.coral)
                            .radius(6.0)
                            .border(1.5, t.ink),
                    );
                }
            }
        }
        // the picked joint's rings: bend, twist and side (behind the joint fainter)
        for r in &ring_geo {
            let lit = ring_held == Some(r.k) || ring_hover == Some(r.k);
            let width = if lit { 4.0 } else { 2.5 };
            for w in r.pts.windows(2) {
                let ((x0, y0, front), (x1, y1, _)) = (w[0], w[1]);
                if !view.contains(view.x + x0, view.y + y0) || !view.contains(view.x + x1, view.y + y1)
                {
                    continue;
                }
                let c = RING_COLOURS[r.k];
                let a = if front || lit { 0.95 } else { 0.35 };
                f.put(Quad::segment(
                    (view.x + x0, view.y + y0),
                    (view.x + x1, view.y + y1),
                    width,
                    [c[0], c[1], c[2], a],
                ));
            }
        }
        if let (Some(k), Some(pk)) = (ring_held, picked) {
            let p = f.pointer();
            let v = spec.pose.get(pk).map_or(0.0, |a| a[k]);
            let text = format!("{} {}°", AXES[k], v.round());
            let l = f.lay_out(&text, &Style::body(13.0, t.ink).weight(700), None);
            let (x, y) = (p.x + 16.0, p.y + 12.0);
            f.put(Quad::rect(x - 6.0, y - 3.0, l.width + 12.0, l.height + 6.0, t.card).radius(8.0));
            f.put_text(&l, x, y);
        }
        // the closer look: in, out and fit down the right edge (clear of the figure in the
        // middle), onto the picked joint and how close at the bottom
        {
            let chip = |f: &mut Frame, id: &str, text: &str, r: Rect| -> bool {
                // (on a chip of their own: readable over the figure)
                f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.card, 0.92)).radius(r.h / 2.0));
                kit::pill(f, id, r, text, Kind::Ghost, true)
            };
            let (cw, ch) = (44.0, 32.0);
            let x = view.right() - 8.0 - cw;
            let mut y = view.y + 8.0;
            for (id, text, k, says) in [
                ("mannequin/zoom-in", "+", Some(1.5), "Zoom in"),
                ("mannequin/zoom-out", "−", Some(1.0 / 1.5), "Zoom out"),
                ("mannequin/fit", "Fit", None, "Fit the figure"),
            ] {
                let hit = chip(f, id, text, Rect::new(x, y, cw, ch));
                f.describe(id, krayumi_ui::a11y::Role::Button, says);
                if hit {
                    match k {
                        Some(k) => zoom_by = Some(k),
                        None => fit = true,
                    }
                }
                y += ch + 4.0;
            }
            // undo, redo and the mirror at the top left
            let mut x = view.x + 8.0;
            let y = view.y + 8.0;
            for (id, text, ok, op, says) in [
                ("mannequin/undo", "Undo", can_undo, UNDO_OP, "Undo the pose (Ctrl+Z)"),
                ("mannequin/redo", "Redo", can_redo, REDO_OP, "Redo the pose (Ctrl+Shift+Z)"),
                ("mannequin/mirror", "Mirror", body, MIRROR_OP, "Mirror the pose, left for right"),
            ] {
                let bw = if text.chars().count() == 1 {
                    cw
                } else {
                    kit::pill_width(f, text) - 8.0
                };
                let r = Rect::new(x, y, bw, ch);
                f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.card, 0.92)).radius(r.h / 2.0));
                let hit = kit::pill(f, id, r, text, Kind::Ghost, ok);
                f.describe(id, krayumi_ui::a11y::Role::Button, says);
                if hit && ok {
                    acts.push(op.into());
                }
                x += bw + 4.0;
            }
            let y = view.bottom() - 8.0 - ch;
            if picked.is_some() {
                let text = "Zoom to joint";
                let bw = kit::pill_width(f, text) - 8.0;
                if chip(
                    f,
                    "mannequin/zoom-joint",
                    text,
                    Rect::new(view.right() - 8.0 - bw, y, bw, ch),
                ) {
                    onto_joint = true;
                }
            }
            // moving hands and feet, on or off (a body's)
            let mut zx = view.x + 12.0;
            if body {
                let text = "Move hands & feet";
                let bw = kit::pill_width(f, text) - 8.0;
                let r = Rect::new(view.x + 8.0, y, bw, ch);
                f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.card, 0.92)).radius(r.h / 2.0));
                let kind = if ik_on { Kind::Primary } else { Kind::Ghost };
                if kit::pill(f, "mannequin/ik", r, text, kind, true) {
                    toggle_ik = true;
                }
                zx = r.right() + 10.0;
            }
            if (closer.zoom - 1.0).abs() > 0.01 {
                let z = format!("{}%", (closer.zoom * 100.0).round());
                let l = f.lay_out(&z, &Style::body(12.0, kit::subtle()).weight(600), None);
                f.put_text(&l, zx, y + (ch - l.height) / 2.0);
            }
        }
        let mut y = side.y;
        let inner = Rect::new(side.x, side.y, side.w, side.h);
        // the tabs (Face only for a 3D figure with expressions)
        let shown = if faces.is_empty() { 3 } else { 4 };
        if tab >= shown {
            tab = 0;
        }
        // (icon tabs, the icon beside the name: the figure keeps its room)
        kit::icon_choices(
            f,
            "mannequin/tab",
            Rect::new(inner.x, y, inner.w, 40.0),
            &TABS[..shown],
            &mut tab,
        );
        y += 48.0;
        let rows = Rect::new(inner.x, y, inner.w, side.h - BELOW_ROWS);
        crate::shell::panel::list(f, "mannequin/rows", rows, |_, _| rows.h.max(TAB_H), |f, rows| {
        match tab {
            0 => pose_tab(
                f,
                rows,
                &rig,
                &mut spec,
                &mut picked,
                &mine_list,
                &free_name,
                &mut acts,
            ),
            1 => figure_tab(
                f,
                rows,
                &mut spec,
                &mut picked,
                &figs,
                &mut acts,
                &mut add_figure,
            ),
            2 => camera_tab(f, rows, &mut spec),
            _ => face_tab(f, rows, &mut spec, &faces, &mut gaze_held),
        }
        });
        y = rows.bottom() + 8.0;
        // what to do with it
        let mut x = inner.x;
        let button =
            |f: &mut Frame, id: &str, text: &str, kind: Kind, y: f32, x: &mut f32| -> bool {
                let bw = kit::pill_width(f, text);
                let hit = kit::pill(f, id, Rect::new(*x, y, bw, 40.0), text, kind, true);
                *x += bw + 8.0;
                hit
            };
        let place = if guide.is_some() {
            "Update the guide"
        } else {
            "Place as guide"
        };
        if button(f, "mannequin/guide", place, Kind::Primary, y, &mut x) {
            acts.push(GUIDE_OP.into());
            // (then ready to move, size or turn on the canvas, as a selection is)
            acts.push(crate::shell::engine::mannequin::ADJUST_OP.into());
        }
        if button(
            f,
            "mannequin/reference",
            "Use as reference",
            Kind::Secondary,
            y,
            &mut x,
        ) {
            acts.push(REFERENCE_OP.into());
        }
        let dw = kit::pill_width(f, "Done");
        if kit::pill(
            f,
            "mannequin/done",
            Rect::new(inner.right() - dw, y, dw, 40.0),
            "Done",
            Kind::Ghost,
            true,
        ) {
            close = true;
        }
        y += 48.0;
        let mut x = inner.x;
        match gesture {
            Some((every, left)) => {
                let text = format!(
                    "Gesture practice: a pose every {} · next in {} s",
                    time_name(every.as_secs()),
                    left.as_secs() + 1
                );
                let l = f.lay_out(
                    &text,
                    &Style::body(13.0, t.ink).weight(600),
                    Some(inner.w - 90.0),
                );
                f.put_text(&l, x, y + (40.0 - l.height) / 2.0);
                let sw = kit::pill_width(f, "Stop");
                if kit::pill(
                    f,
                    "mannequin/gesture-stop",
                    Rect::new(inner.right() - sw, y, sw, 40.0),
                    "Stop",
                    Kind::Secondary,
                    true,
                ) {
                    acts.push(GESTURE_STOP.into());
                }
            }
            None => {
                let l = f.lay_out(
                    "Gesture practice",
                    &Style::body(13.0, t.ink).weight(600),
                    None,
                );
                f.put_text(&l, x, y + (40.0 - l.height) / 2.0);
                x += l.width + 12.0;
                for secs in GESTURE_TIMES {
                    if button(
                        f,
                        &format!("mannequin/gesture-{secs}"),
                        &time_name(secs),
                        Kind::Ghost,
                        y,
                        &mut x,
                    ) {
                        acts.push(format!("{GESTURE_OP}{secs}"));
                    }
                }
            }
        }
    });
    // posing, turning and moving: a drag on the picture; scrolling comes closer
    let p = f.pointer();
    let held = f.mods();
    // (Escape pops back in; the card has no text fields, so an Escape that only took the
    // keyboard from one of its buttons counts too)
    if popped && (f.take_plain_key("Escape") || f.escape_pressed()) {
        toggle_pop = true;
    }
    let m = &mut s.mannequin;
    let mid = [view.x + view.w / 2.0, view.y + view.h / 2.0];
    let mut again = false;
    if let Some(d) = &drawn {
        // (a ring, unless a joint's handle is nearer)
        let handle_near = d
            .joints
            .iter()
            .filter(|(j, ..)| d_shows(&rig, d, *j))
            .map(|&(_, x, y)| (x - (p.x - view.x)).hypot(y - (p.y - view.y)))
            .fold(f32::MAX, f32::min);
        let ring_press = (p.pressed && view.contains(p.x, p.y) && !over_tools(f) && !held.shift)
            .then(|| ring_hit(&ring_geo, p.x - view.x, p.y - view.y))
            .flatten()
            .filter(|h| h.2 < handle_near);
        // moving hands and feet: a wrist, ankle or the hips grabbed
        let ik_press =
            (ik_on && p.pressed && view.contains(p.x, p.y) && !over_tools(f) && !held.shift)
                .then(|| {
                    let (lx, ly) = (p.x - view.x, p.y - view.y);
                    d.joints
                        .iter()
                        .filter(|(j, ..)| reaches(&rig, *j))
                        .map(|&(j, x, y)| (j, (x - lx).hypot(y - ly)))
                        .filter(|(_, dist)| *dist <= NEAR)
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(j, _)| j)
                })
                .flatten();
        if let Some(end) = ik_press {
            let posed = rig.pose(&spec.pose);
            let cam = d.camera;
            let (_, _, depth) = cam.project(posed[end].1);
            let grabbed = cam.unproject(p.x - view.x, p.y - view.y, depth);
            m.ik_drag = Some(IkDrag {
                end,
                depth,
                grabbed,
                planted: if end == rig::body::PELVIS {
                    spec.planted()
                } else {
                    Vec::new()
                },
            });
            m.held = Some(cam);
            picked = if end == rig::body::PELVIS {
                None
            } else {
                crate::shell::engine::mannequin::ik::chain(end).map(|c| c.1)
            };
            tab = 0;
        } else if let (Some((k, at, _)), Some(pk)) = (ring_press, picked) {
            m.held = Some(d.camera);
            m.ring = Some(RingDrag {
                joint: pk,
                k,
                start: spec.pose.get(pk).map_or(0.0, |a| a[k]),
                turned: 0.0,
                at,
                last: (p.x, p.y),
            });
        } else if p.pressed && view.contains(p.x, p.y) && !over_tools(f) {
            let (lx, ly) = (p.x - view.x, p.y - view.y);
            let near = (!held.shift)
                .then(|| {
                    d.joints
                        .iter()
                        .filter(|(j, ..)| rig.joints[*j].parent.is_some_and(|q| rig.movable(q)))
                        .filter(|(j, ..)| d_shows(&rig, d, *j))
                        .map(|&(j, x, y)| (j, (x - lx).hypot(y - ly)))
                        .filter(|(_, dist)| *dist <= NEAR)
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(j, _)| j)
                })
                .flatten();
            if let Some(j) = near {
                picked = rig.joints[j].parent;
                tab = 0;
            }
            if held.shift {
                m.panning = Some((p.x, p.y));
            } else {
                m.drag = Some((near, p.x, p.y));
                // (a joint pulled holds the camera still; turning round the figure doesn't,
                // or the turn wouldn't show until the button's up)
                m.held = near.map(|_| d.camera);
            }
        }
        if let Some(ikd) = m.ik_drag.clone() {
            if p.down {
                let cam = d.camera;
                let w = cam.unproject(p.x - view.x, p.y - view.y, ikd.depth);
                if ikd.end == rig::body::PELVIS {
                    // the hips: the body moves, what's planted stays
                    let by = rig::sub(w, ikd.grabbed);
                    spec = spec.body_moved(&ikd.planted, by);
                } else {
                    crate::shell::engine::mannequin::ik::reach(&rig, &mut spec.pose, ikd.end, w);
                }
            } else {
                m.ik_drag = None;
                m.held = None;
                m.reached += 1;
                again = true;
                if popped && m.close.zoom >= 2.0 {
                    m.close_posed += 1;
                }
            }
        }
        if let Some(mut rd) = m.ring {
            if p.down {
                // turned by the pointer's move along the ring where it's held
                let pose = spec.pose.clone();
                if let Some(r) = rings(&rig, &pose, &d.camera, rd.joint, ring_px(view.w, view.h))
                    .into_iter()
                    .find(|r| r.k == rd.k)
                {
                    let t = r.tangent(&d.camera, rd.at);
                    let mv = (p.x - rd.last.0, p.y - rd.last.1);
                    let along = (mv.0 * t.0 + mv.1 * t.1) / (t.0 * t.0 + t.1 * t.1).max(1.0);
                    let along = along.clamp(-0.5, 0.5);
                    rd.at += along;
                    rd.turned += along.to_degrees();
                    let mut v = rd.start + rd.turned;
                    if held.shift {
                        v = (v / 15.0).round() * 15.0;
                    }
                    if let Some(a) = spec.pose.get_mut(rd.joint) {
                        a[rd.k] = v;
                        *a = rig.clamp(rd.joint, *a);
                    }
                }
                rd.last = (p.x, p.y);
                m.ring = Some(rd);
            } else {
                m.ring = None;
                m.held = None;
                again = true;
                if rd.turned.abs() > 0.5 {
                    m.ringed += 1;
                }
                if popped && m.close.zoom >= 2.0 {
                    m.close_posed += 1;
                }
            }
        }
        if let Some((lx, ly)) = m.panning {
            if p.down {
                m.close.pan[0] += p.x - lx;
                m.close.pan[1] += p.y - ly;
                m.panning = Some((p.x, p.y));
            } else {
                m.panning = None;
                again = true;
            }
        }
        if let Some((pulled, lx, ly)) = m.drag {
            if p.down {
                match pulled {
                    Some(j) => pull(
                        &rig,
                        &mut spec,
                        d,
                        j,
                        (lx - view.x, ly - view.y),
                        (p.x - view.x, p.y - view.y),
                    ),
                    None => {
                        spec.view.yaw -= (p.x - lx) * 0.5;
                        spec.view.pitch = (spec.view.pitch + (p.y - ly) * 0.4).clamp(-85.0, 85.0);
                    }
                }
                m.drag = Some((pulled, p.x, p.y));
            } else {
                m.held = None;
                if pulled.is_some() && popped && m.close.zoom >= 2.0 {
                    m.close_posed += 1;
                }
                m.drag = None;
                again = true;
            }
        }
        if p.scroll != 0.0 && view.contains(p.x, p.y) {
            let at = [p.x - mid[0], p.y - mid[1]];
            m.close = m.close.zoomed((-p.scroll * 0.002).exp(), at);
        }
        if let Some(k) = zoom_by {
            m.close = m.close.zoomed(k, [0.0, 0.0]);
        }
        if onto_joint
            && let Some(pk) = picked
            && let Some(&(_, x, y)) = d
                .joints
                .iter()
                .find(|(j, ..)| rig.joints[*j].parent == Some(pk))
        {
            // (the picked joint's handle: the end of its bone)
            let z = m.close.zoom.max(4.0);
            m.close = m.close.onto(z, [x - view.w / 2.0, y - view.h / 2.0]);
        }
    }
    if fit {
        m.close = Close::default();
    }
    if toggle_pop {
        m.popped = !m.popped;
        m.drag = None;
        m.panning = None;
        m.ring = None;
        m.ik_drag = None;
        m.held = None;
    }
    if again {
        // (sharp again after a drag)
        f.again_at(std::time::Instant::now());
    }
    // (pinned hands and feet stay put as the rest moves)
    let spec = spec.fixed().keep_pins(&m.spec);
    if spec.faces != m.spec.faces && !p.down {
        m.faced += 1;
    }
    if toggle_ik {
        m.ik = !m.ik;
    }
    if spec != m.spec {
        m.spec = spec;
    }
    // (a change is an undo step once the button's up: a drag is one step)
    crate::shell::engine::mannequin::settle(m, p.down);
    if p.pressed {
        m.keys = rect.contains(p.x, p.y);
    }
    m.tab = tab;
    m.picked = picked;
    if own_window {
        m.wants_window = true;
    }
    if m.gaze_held && !gaze_held {
        m.faced += 1;
    }
    m.gaze_held = gaze_held;
    if add_figure {
        m.asking = crate::shell::engine::mannequin::Waiting(Some(crate::shell::dialog::ask(
            crate::shell::dialog::Ask {
                title: "Add a VRoid figure".into(),
                save: false,
                name: None,
                filters: vec![(
                    "VRoid or glTF figure".into(),
                    vec!["*.vrm".into(), "*.glb".into(), "*.gltf".into()],
                )],
            },
        )));
    }
    s.actions.extend(acts.into_iter().map(Action::Other));
    if close {
        s.mannequin.open = false;
        s.mannequin.drag = None;
        s.mannequin.panning = None;
        s.mannequin.ring = None;
        s.mannequin.ik_drag = None;
        s.mannequin.held = None;
    }
}

/// Whether joint `j`'s handle shows: a body's finger only once its hand is big enough on
/// the picture to grab them.
fn d_shows(rig: &rig::Rig, d: &Drawn, j: usize) -> bool {
    if rig.joints.len() != rig::body::COUNT || j < rig::body::FINGERS {
        return true;
    }
    let side = if j < rig::body::FINGERS + 20 { 0 } else { 1 };
    let (wr, tip) = if side == 0 {
        (rig::body::L_WRIST, rig::body::L_HAND)
    } else {
        (rig::body::R_WRIST, rig::body::R_HAND)
    };
    let at = |k: usize| {
        d.joints
            .iter()
            .find(|(i, ..)| *i == k)
            .map(|&(_, x, y)| (x, y))
    };
    match (at(wr), at(tip)) {
        (Some(a), Some(b)) => (a.0 - b.0).hypot(a.1 - b.1) > FINGERS_SHOW_PX,
        _ => false,
    }
}

/// How long a hand is on the picture (wrist to knuckles, px) before its fingers' handles
/// show.
const FINGERS_SHOW_PX: f32 = 45.0;

/// Whether joint `j`'s handle moves a hand, foot or the hips when moving hands and feet.
fn reaches(rig: &rig::Rig, j: usize) -> bool {
    rig.joints.len() == rig::body::COUNT
        && (j == rig::body::PELVIS || crate::shell::engine::mannequin::ik::chain(j).is_some())
}

/// The rings' colours: bend, twist, side.
const RING_COLOURS: [[f32; 3]; 3] = [[0.91, 0.29, 0.18], [0.16, 0.62, 0.33], [0.18, 0.42, 0.90]];
const AXES: [&str; 3] = ["Bend", "Twist", "Side"];
/// How big a ring is on screen (radius, px) for a picture `w`×`h`, and how near it a press
/// takes it.
fn ring_px(w: f32, h: f32) -> f32 {
    (w.min(h) * 0.12).clamp(40.0, 80.0)
}
const RING_NEAR: f32 = 8.0;
const RING_STEPS: usize = 72;

/// A ring round a joint for one of its angles: a circle about the angle's axis, as points
/// on the picture (x, y, in front of the joint or not).
struct Ring {
    k: usize,
    centre: V3,
    u: V3,
    v: V3,
    pts: Vec<(f32, f32, bool)>,
}

impl Ring {
    /// The circle's point at `th` radians (turning +th is turning +th about the axis).
    fn point(&self, th: f32) -> V3 {
        rig::add(
            self.centre,
            rig::add(rig::mul(self.u, th.cos()), rig::mul(self.v, th.sin())),
        )
    }

    /// How the picture point moves per radian along the ring at `th`.
    fn tangent(&self, cam: &Camera, th: f32) -> (f32, f32) {
        let e = 0.01;
        let (a, b) = (
            cam.project(self.point(th - e)),
            cam.project(self.point(th + e)),
        );
        ((b.0 - a.0) / (2.0 * e), (b.1 - a.1) / (2.0 * e))
    }
}

/// Joint `j`'s rings (the angles it can turn), `px` in radius on the picture.
fn rings(rig: &rig::Rig, pose: &[V3], cam: &Camera, j: usize, px: f32) -> Vec<Ring> {
    let posed = rig.pose(pose);
    let centre = posed[j].1;
    let (_, _, z) = cam.project(centre);
    if z <= 0.05 {
        return Vec::new();
    }
    let radius = px * cam.units_per_px(z);
    let axes = rig.axes(j, pose, &posed);
    (0..3)
        .filter(|&k| {
            let l = rig.joints[j].limits[k];
            l[0] != l[1]
        })
        .map(|k| {
            let a = axes[k];
            let other = if a[1].abs() < 0.9 {
                [0.0, 1.0, 0.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            let u = rig::mul(rig::unit(rig::cross(other, a)), radius);
            let v = rig::cross(a, u);
            let mut r = Ring {
                k,
                centre,
                u,
                v,
                pts: Vec::new(),
            };
            r.pts = (0..=RING_STEPS)
                .map(|i| {
                    let th = std::f32::consts::TAU * i as f32 / RING_STEPS as f32;
                    let q = r.point(th);
                    let (x, y, qz) = cam.project(q);
                    (x, y, qz <= z)
                })
                .collect();
            r
        })
        .collect()
}

/// The ring nearest the picture point (x, y) if it's near enough: (which angle, where on
/// the ring in radians, how far in px). Front parts win over the same distance behind.
fn ring_hit(rings: &[Ring], x: f32, y: f32) -> Option<(usize, f32, f32)> {
    let mut best: Option<(usize, f32, f32)> = None;
    for r in rings {
        for (i, w) in r.pts.windows(2).enumerate() {
            let ((x0, y0, front), (x1, y1, _)) = (w[0], w[1]);
            let (dx, dy) = (x1 - x0, y1 - y0);
            let l2 = (dx * dx + dy * dy).max(1e-6);
            let t = (((x - x0) * dx + (y - y0) * dy) / l2).clamp(0.0, 1.0);
            let d = (x - (x0 + t * dx)).hypot(y - (y0 + t * dy)) + if front { 0.0 } else { 2.0 };
            if d <= RING_NEAR && best.is_none_or(|b| d < b.2) {
                let th = std::f32::consts::TAU * (i as f32 + t) / RING_STEPS as f32;
                best = Some((r.k, th, d));
            }
        }
    }
    best
}

/// For the tests: a point on the picked joint's ring `k` as the window shows it (in front,
/// not near a handle) and the way along it (screen px per radian).
#[cfg(test)]
pub(crate) fn ring_grip(s: &State, k: usize) -> Option<((f32, f32), (f32, f32))> {
    let m = &s.mannequin;
    let sh = m.shown.as_ref()?;
    let pk = m.picked?;
    let rig = sh.spec.rig();
    let [vx, vy, vw, vh] = m.area;
    let r = rings(&rig, &sh.spec.pose, &sh.drawn.camera, pk, ring_px(vw, vh))
        .into_iter()
        .find(|r| r.k == k)?;
    (0..RING_STEPS)
        .map(|i| (i, r.pts[i]))
        .filter(|(_, (x, y, front))| {
            *front
                && *x > 20.0
                && *y > 60.0
                && *x < vw - 70.0
                && *y < vh - 50.0
                && sh
                    .drawn
                    .joints
                    .iter()
                    .all(|&(_, jx, jy)| (jx - x).hypot(jy - y) > 20.0)
        })
        .map(|(i, (x, y, _))| {
            let th = std::f32::consts::TAU * i as f32 / RING_STEPS as f32;
            ((vx + x, vy + y), r.tangent(&sh.drawn.camera, th))
        })
        .max_by(|a, b| {
            let la = a.1.0.hypot(a.1.1);
            let lb = b.1.0.hypot(b.1.1);
            la.total_cmp(&lb)
        })
}

/// Whether the pointer is on the picture's zoom buttons (a press there isn't a drag).
fn over_tools(f: &Frame) -> bool {
    let p = f.pointer();
    [
        "mannequin/zoom-in",
        "mannequin/zoom-out",
        "mannequin/fit",
        "mannequin/zoom-joint",
        "mannequin/undo",
        "mannequin/redo",
        "mannequin/mirror",
        "mannequin/ik",
    ]
    .iter()
    .filter_map(|id| f.rect_of(id))
    .any(|r| r.contains(p.x, p.y))
}

/// "30 s", "1 min", "2 min".
fn time_name(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} s")
    } else {
        format!("{} min", secs / 60)
    }
}

/// Pulls joint `j`'s handle from `from` to `to` (picture px): its parent bone turns about
/// the line of sight towards the pointer, within its limits.
fn pull(
    rig: &rig::Rig,
    spec: &mut Spec,
    d: &crate::shell::engine::mannequin::render::Drawn,
    j: usize,
    from: (f32, f32),
    to: (f32, f32),
) {
    let Some(p) = rig.joints[j].parent else {
        return;
    };
    if !rig.movable(p) {
        return;
    }
    let posed = rig.pose(&spec.pose);
    let cam = d.camera;
    let (px, py, _) = cam.project(posed[p].1);
    let a0 = (from.1 - py).atan2(from.0 - px);
    let a1 = (to.1 - py).atan2(to.0 - px);
    let mut delta = (a1 - a0).to_degrees();
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    if delta.abs() < 0.01 {
        return;
    }
    let parent_world = rig.joints[p].parent.map_or(rig::ID, |q| posed[q].0);
    // (which way round the line of sight a screen turn is: try both, keep the nearer)
    let mut best: Option<(f32, V3)> = None;
    for sign in [1.0, -1.0] {
        let turn = rig::axis_angle(cam.fwd, sign * delta);
        let w = rig::mm(&turn, &posed[p].0);
        let a = rig.angles_for(p, &parent_world, &w);
        let mut pose = spec.pose.clone();
        pose[p] = a;
        let moved = rig.pose(&pose);
        let (x, y, _) = cam.project(moved[j].1);
        let dist = (x - to.0).hypot(y - to.1);
        if best.is_none_or(|(b, _)| dist < b) {
            best = Some((dist, a));
        }
    }
    if let Some((_, a)) = best {
        spec.pose[p] = a;
    }
}

/// An angle as the sliders show it.
fn deg(v: f32) -> String {
    format!("{}°", v.round())
}

/// A row's label at the left.
fn label(f: &mut Frame, text: &str, r: Rect) {
    kit::put_line(
        f,
        text,
        r.x,
        r.y + (r.h - 16.0) / 2.0,
        13.0,
        f.theme().ink,
        600,
        None,
    );
}

/// A slider row: label, slider, value.
#[allow(clippy::too_many_arguments)]
fn slide(
    f: &mut Frame,
    id: &str,
    text: &str,
    r: Rect,
    v: &mut f32,
    lo: f32,
    hi: f32,
    show: &dyn Fn(f32) -> String,
) {
    label(f, text, r);
    let l = f.lay_out(
        &show(*v),
        &Style::body(13.0, kit::subtle()).weight(600),
        None,
    );
    f.put_text(&l, r.right() - l.width, r.y + (r.h - l.height) / 2.0);
    let sw = r.w - 110.0 - 70.0;
    let mut x = *v;
    f.row_in(
        Rect::new(r.x + 110.0, r.y + (r.h - 28.0) / 2.0, sw, 28.0),
        0.0,
        |f| {
            if f.slider(id, &mut x, lo, hi, sw).changed {
                *v = x.round();
            }
        },
    );
}

/// Pills in rows from `r`'s top-left, wrapping; the one clicked.
fn pills(
    f: &mut Frame,
    id: &str,
    r: Rect,
    names: &[String],
    lit: Option<usize>,
) -> (Option<usize>, f32) {
    let (mut x, mut y) = (r.x, r.y);
    let mut hit = None;
    for (i, n) in names.iter().enumerate() {
        let w = kit::pill_width(f, n) - 8.0;
        if x + w > r.right() && x > r.x {
            x = r.x;
            y += ROW;
        }
        let kind = if lit == Some(i) {
            Kind::Primary
        } else {
            Kind::Ghost
        };
        if kit::pill(
            f,
            &format!("{id}-{i}"),
            Rect::new(x, y, w, ROW - 4.0),
            n,
            kind,
            true,
        ) {
            hit = Some(i);
        }
        x += w + 2.0;
    }
    (hit, y + ROW - r.y)
}

#[allow(clippy::too_many_arguments)]
fn pose_tab(
    f: &mut Frame,
    r: Rect,
    rig: &rig::Rig,
    spec: &mut Spec,
    picked: &mut Option<usize>,
    mine_list: &[String],
    free_name: &str,
    acts: &mut Vec<String>,
) {
    // a hand picked on a body: that hand's poses and how curled it is, in place of the
    // body's poses
    let hand_side = picked
        .filter(|_| !spec.figure.is_hand())
        .and_then(rig::body::hand_side);
    if let Some(side) = hand_side {
        let names: Vec<String> = rig::ready_names(Figure::Hand)
            .iter()
            .map(|n| n.to_string())
            .collect();
        let (hit, used) = pills(f, "mannequin/hand", r, &names, None);
        if let Some(i) = hit {
            acts.push(format!("{HAND_OP}{side} {i}"));
        }
        let mut curl = (rig::hand_curl(&spec.pose, side) * 100.0).round();
        let before = curl;
        slide(
            f,
            "mannequin/curl",
            "Curl",
            Rect::new(r.x, r.y + used, r.w, ROW),
            &mut curl,
            0.0,
            100.0,
            &|v: f32| format!("{v}%"),
        );
        if curl != before {
            // (on the pose itself: a slider's drag is one undo step)
            rig::curl_hand(&mut spec.pose, side, curl / 100.0);
        }
        joint_rows(
            f,
            r,
            r.y + used + ROW,
            rig,
            spec,
            picked,
            mine_list,
            free_name,
            acts,
        );
        return;
    }
    let mut names: Vec<String> = rig::ready_names(spec.figure)
        .iter()
        .map(|n| n.to_string())
        .collect();
    names.push("Random".into());
    let ready = names.len();
    // the content packs' poses for this figure (S17-T04)
    let packed: Vec<(String, Spec)> = crate::shell::engine::mannequin::pack_poses()
        .into_iter()
        .filter(|(_, p)| p.figure == spec.figure)
        .collect();
    names.extend(packed.iter().map(|(n, _)| n.clone()));
    let (hit, used) = pills(f, "mannequin/pose", r, &names, None);
    if let Some(i) = hit.filter(|i| *i >= ready) {
        // (a pack's pose, seen as this one is)
        let keep = spec.clone();
        *spec = packed[i - ready].1.clone();
        spec.view = keep.view;
        spec.model = keep.model;
        spec.own_colours = keep.own_colours;
        spec.faces = keep.faces;
    } else if let Some(i) = hit {
        if i + 1 == ready {
            let mut seed = (spec
                .pose
                .iter()
                .flatten()
                .map(|v| v.to_bits() as u64)
                .sum::<u64>()
                ^ std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(7, |d| d.as_nanos() as u64))
                | 1;
            // (a random pose, seen as it was)
            let keep = spec.clone();
            *spec = random_spec(spec.figure, spec.heads, spec.build, &mut seed);
            spec.view = keep.view;
            spec.model = keep.model;
            spec.own_colours = keep.own_colours;
            spec.faces = keep.faces;
        } else {
            spec.pose = rig::ready(spec.figure, i);
        }
    }
    joint_rows(
        f,
        r,
        r.y + used,
        rig,
        spec,
        picked,
        mine_list,
        free_name,
        acts,
    );
}

/// The picked joint's name, buttons and angles from `y` down, then your poses.
#[allow(clippy::too_many_arguments)]
fn joint_rows(
    f: &mut Frame,
    r: Rect,
    y: f32,
    rig: &rig::Rig,
    spec: &mut Spec,
    picked: &mut Option<usize>,
    mine_list: &[String],
    free_name: &str,
    acts: &mut Vec<String>,
) {
    let mut y = y;
    // the picked joint's angles
    match picked.filter(|p| *p < rig.joints.len() && rig.movable(*p)) {
        Some(p) => {
            let jt = &rig.joints[p];
            let l = f.lay_out(jt.name, &Style::body(14.0, f.theme().ink).weight(800), None);
            f.put_text(&l, r.x, y + (30.0 - l.height) / 2.0);
            // its own reset, and its arm or leg copied to the other side
            let mut x = r.right();
            let mut small = |f: &mut Frame, id: &str, text: &str| -> bool {
                let bw = kit::pill_width(f, text) - 8.0;
                x -= bw;
                let hit = kit::pill(f, id, Rect::new(x, y, bw, 30.0), text, Kind::Ghost, true);
                x -= 4.0;
                hit
            };
            if let Some(name) = copy_side_name(spec.figure, p)
                && small(f, "mannequin/copy-side", name)
            {
                acts.push(format!("{COPY_SIDE_OP}{p}"));
            }
            // its hand or foot pinned where it is, or let go
            if let Some(end) =
                crate::shell::engine::mannequin::ik::end_of(p).filter(|_| !spec.figure.is_hand())
            {
                let foot = crate::shell::engine::mannequin::ik::is_foot(end);
                let name = match (spec.pinned_at(end).is_some(), foot) {
                    (false, false) => "Pin hand",
                    (true, false) => "Unpin hand",
                    (false, true) => "Pin foot",
                    (true, true) => "Unpin foot",
                };
                if small(f, "mannequin/pin", name) {
                    acts.push(format!("{PIN_OP}{end}"));
                }
            }
            if small(f, "mannequin/reset-joint", "Reset") {
                acts.push(format!("{RESET_JOINT_OP}{p}"));
            }
            y += 32.0;
            for (k, axis) in ["Bend", "Twist", "Side"].iter().enumerate() {
                let lim = jt.limits[k];
                if lim[0] == lim[1] || y + ROW > r.bottom() + 1.0 {
                    continue;
                }
                let mut v = spec.pose[p][k];
                // (its ring's colour)
                let c = RING_COLOURS[k];
                f.put(
                    Quad::rect(
                        r.x + 92.0,
                        y + ROW / 2.0 - 5.0,
                        10.0,
                        10.0,
                        [c[0], c[1], c[2], 1.0],
                    )
                    .radius(5.0),
                );
                slide(
                    f,
                    &format!("mannequin/angle-{k}"),
                    axis,
                    Rect::new(r.x, y, r.w, ROW),
                    &mut v,
                    lim[0],
                    lim[1],
                    &deg,
                );
                spec.pose[p][k] = v;
                y += ROW;
            }
        }
        None => {
            let l = f.lay_out(
                "Click a joint to set its angles here.",
                &Style::body(13.0, kit::subtle()),
                Some(r.w),
            );
            f.put_text(&l, r.x, y + 8.0);
            y += 36.0;
        }
    }
    // your poses
    if y + ROW <= r.bottom() + 1.0 {
        let mut x = r.x;
        let sw = kit::pill_width(f, "Save pose") - 8.0;
        if kit::pill(
            f,
            "mannequin/save",
            Rect::new(x, y, sw, ROW - 4.0),
            "Save pose",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{SAVE_OP}{free_name}"));
        }
        x += sw + 8.0;
        for (i, n) in mine_list.iter().enumerate().take(4) {
            let w = kit::pill_width(f, n) - 8.0;
            if x + w + 30.0 > r.right() {
                break;
            }
            if kit::pill(
                f,
                &format!("mannequin/mine-{i}"),
                Rect::new(x, y, w, ROW - 4.0),
                n,
                Kind::Ghost,
                true,
            ) {
                acts.push(format!("{LOAD_OP}{i}"));
            }
            x += w;
            if kit::pill(
                f,
                &format!("mannequin/forget-{i}"),
                Rect::new(x, y, 26.0, ROW - 4.0),
                "×",
                Kind::Ghost,
                true,
            ) {
                acts.push(format!("{FORGET_OP}{i}"));
            }
            x += 32.0;
        }
    }
}

/// The Face tab: a 3D figure's mood (and how strong), blinking, the mouth's shape (and
/// how open), and where the eyes look (a pad to drag in).
fn face_tab(f: &mut Frame, r: Rect, spec: &mut Spec, names: &[String], gaze_held: &mut bool) {
    use crate::shell::engine::mannequin::{MOODS, MOUTHS};
    let has = |n: &str| names.iter().any(|x| x == n);
    let mut y = r.y;
    // the mood: the five, and the figure's own expressions
    let own: Vec<&String> = names
        .iter()
        .filter(|n| {
            !MOODS.contains(&n.as_str())
                && !MOUTHS.contains(&n.as_str())
                && !n.starts_with("blink")
                && !n.starts_with("look")
                && *n != "neutral"
        })
        .collect();
    let mut moods: Vec<String> = vec!["neutral".into()];
    moods.extend(MOODS.iter().filter(|m| has(m)).map(|m| m.to_string()));
    let shown: Vec<String> = moods
        .iter()
        .map(|m| capital(m))
        .chain(own.iter().map(|o| capital(o)))
        .collect();
    let all: Vec<String> = moods
        .iter()
        .cloned()
        .chain(own.iter().map(|o| o.to_string()))
        .collect();
    let on = all
        .iter()
        .skip(1)
        .position(|n| spec.face(n) > 0.0)
        .map(|i| i + 1);
    label(f, "Mood", Rect::new(r.x, y, r.w, ROW));
    let (hit, used) = pills(
        f,
        "mannequin/mood",
        Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
        &shown,
        Some(on.unwrap_or(0)),
    );
    if let Some(i) = hit {
        // (one at a time: the others off)
        for n in all.iter().skip(1) {
            spec.set_face(n, 0.0);
        }
        if i > 0 {
            spec.set_face(&all[i], 1.0);
        }
    }
    y += used;
    if let Some(i) = on {
        let mut v = (spec.face(&all[i]) * 100.0).round();
        slide(
            f,
            "mannequin/mood-strength",
            "Strength",
            Rect::new(r.x, y, r.w, ROW),
            &mut v,
            5.0,
            100.0,
            &|v: f32| format!("{v}%"),
        );
        spec.set_face(&all[i], v / 100.0);
        y += ROW;
    }
    if has("blink") {
        let mut v = (spec.face("blink") * 100.0).round();
        slide(
            f,
            "mannequin/blink",
            "Eyes closed",
            Rect::new(r.x, y, r.w, ROW),
            &mut v,
            0.0,
            100.0,
            &|v: f32| format!("{v}%"),
        );
        spec.set_face("blink", v / 100.0);
        y += ROW;
    }
    // the mouth: a shape, and how open
    let mouths: Vec<&str> = MOUTHS.iter().copied().filter(|m| has(m)).collect();
    if !mouths.is_empty() {
        label(f, "Mouth", Rect::new(r.x, y, r.w, ROW));
        let mut shown: Vec<String> = vec!["Closed".into()];
        shown.extend(mouths.iter().map(|m| mouth_name(m).to_string()));
        let on = mouths.iter().position(|m| spec.face(m) > 0.0);
        let (hit, used) = pills(
            f,
            "mannequin/mouth",
            Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
            &shown,
            Some(on.map_or(0, |i| i + 1)),
        );
        if let Some(i) = hit {
            spec.set_face(mouths[0], 0.0);
            for m in &mouths {
                spec.set_face(m, 0.0);
            }
            if i > 0 {
                spec.set_face(mouths[i - 1], 0.7);
            }
        }
        y += used;
        if let Some(i) = on {
            let mut v = (spec.face(mouths[i]) * 100.0).round();
            slide(
                f,
                "mannequin/mouth-open",
                "Open",
                Rect::new(r.x, y, r.w, ROW),
                &mut v,
                5.0,
                100.0,
                &|v: f32| format!("{v}%"),
            );
            spec.set_face(mouths[i], v / 100.0);
            y += ROW;
        }
    }
    // where the eyes look: drag in the pad (its middle: ahead)
    if y + 90.0 > r.bottom() {
        return;
    }
    label(f, "Eyes look", Rect::new(r.x, y, r.w, ROW));
    let pad = Rect::new(r.x + 110.0, y + 4.0, 140.0, 84.0);
    let t = f.theme();
    f.put(
        Quad::rect(pad.x, pad.y, pad.w, pad.h, alpha(t.ink, 0.06))
            .radius(12.0)
            .border(1.0, t.line),
    );
    f.put(Quad::rect(
        pad.x + pad.w / 2.0 - 0.5,
        pad.y + 8.0,
        1.0,
        pad.h - 16.0,
        alpha(t.ink, 0.15),
    ));
    f.put(Quad::rect(
        pad.x + 8.0,
        pad.y + pad.h / 2.0 - 0.5,
        pad.w - 16.0,
        1.0,
        alpha(t.ink, 0.15),
    ));
    // (the figure's left is the picture's right when it faces us)
    let dot = (
        pad.x + pad.w / 2.0 + spec.gaze[0] * (pad.w / 2.0 - 10.0),
        pad.y + pad.h / 2.0 - spec.gaze[1] * (pad.h / 2.0 - 10.0),
    );
    f.put(
        Quad::rect(dot.0 - 7.0, dot.1 - 7.0, 14.0, 14.0, t.coral)
            .radius(7.0)
            .border(1.5, t.ink),
    );
    f.name_rect("mannequin/gaze", pad);
    f.describe_area(
        "mannequin/gaze",
        krayumi_ui::a11y::Role::Slider,
        "Where the eyes look: drag",
        pad,
    );
    let p = f.pointer();
    if p.pressed && pad.contains(p.x, p.y) {
        *gaze_held = true;
    }
    if *gaze_held {
        if p.down {
            spec.gaze = [
                ((p.x - pad.x - pad.w / 2.0) / (pad.w / 2.0 - 10.0)).clamp(-1.0, 1.0),
                (-(p.y - pad.y - pad.h / 2.0) / (pad.h / 2.0 - 10.0)).clamp(-1.0, 1.0),
            ];
        } else {
            *gaze_held = false;
        }
    }
    let text = "Look ahead";
    let bw = kit::pill_width(f, text) - 8.0;
    if kit::pill(
        f,
        "mannequin/gaze-ahead",
        Rect::new(
            pad.right() + 10.0,
            pad.y + (pad.h - ROW + 4.0) / 2.0,
            bw,
            ROW - 4.0,
        ),
        text,
        Kind::Ghost,
        spec.gaze != [0.0; 2],
    ) {
        spec.gaze = [0.0; 2];
    }
}

/// "happy" → "Happy".
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// A mouth shape's name as the tab shows it.
fn mouth_name(m: &str) -> &'static str {
    match m {
        "aa" => "A",
        "ih" => "I",
        "ou" => "U",
        "ee" => "E",
        _ => "O",
    }
}

/// The Figure tab's 3D figures: yours (id, title), whether one's being read, and what the
/// one posed may be used for.
struct Figures {
    list: Vec<(String, String)>,
    busy: bool,
    licence: Option<crate::shell::engine::mannequin::model::Licence>,
}

#[allow(clippy::too_many_arguments)]
fn figure_tab(
    f: &mut Frame,
    r: Rect,
    spec: &mut Spec,
    picked: &mut Option<usize>,
    figs: &Figures,
    acts: &mut Vec<String>,
    add: &mut bool,
) {
    let mut y = r.y;
    label(f, "Figure", Rect::new(r.x, y, r.w, ROW));
    let names: Vec<&str> = Figure::ALL.iter().map(|g| g.name()).collect();
    let mut i = Figure::ALL
        .iter()
        .position(|g| *g == spec.figure)
        .unwrap_or(0);
    if kit::choices(
        f,
        "mannequin/figure",
        Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
        &names,
        &mut i,
    ) && (Figure::ALL[i] != spec.figure || !spec.model.is_empty())
    {
        let view = spec.view;
        let build = spec.build;
        *spec = Spec::of(Figure::ALL[i]);
        spec.view = view;
        spec.build = build;
        *picked = None;
    }
    y += ROW;
    // 3D figures: Krayumi's own, yours, and adding one (a VRoid Studio .vrm); hidden while
    // only the wooden mannequin is offered
    if crate::shell::engine::mannequin::THREE_D_FIGURES && !spec.figure.is_hand() {
        use crate::shell::engine::mannequin::model::BUILTIN;
        label(f, "Built-in", Rect::new(r.x, y, r.w, ROW));
        let names: Vec<String> = BUILTIN.iter().map(|b| b.2.to_string()).collect();
        let lit = BUILTIN.iter().position(|b| b.0 == spec.model);
        let (hit, used) = pills(
            f,
            "mannequin/builtin",
            Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
            &names,
            lit,
        );
        if let Some(i) = hit {
            acts.push(format!("{FIGURE_OP}{}", BUILTIN[i].0));
        }
        y += used;
        label(f, "Yours", Rect::new(r.x, y, r.w, ROW));
        let mut names: Vec<String> = vec!["None".into()];
        names.extend(figs.list.iter().map(|(_, t)| t.clone()));
        names.push(if figs.busy {
            "Reading the figure…".into()
        } else {
            "Add a VRoid figure…".into()
        });
        let lit = if spec.model.is_empty() {
            Some(0)
        } else {
            figs.list
                .iter()
                .position(|(id, _)| *id == spec.model)
                .map(|i| i + 1)
        };
        let (hit, used) = pills(
            f,
            "mannequin/model",
            Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
            &names,
            lit,
        );
        match hit {
            Some(0) => acts.push(FIGURE_OP.into()),
            Some(i) if i == names.len() - 1 => {
                if !figs.busy {
                    *add = true;
                }
            }
            Some(i) => {
                if let Some((id, _)) = figs.list.get(i - 1) {
                    acts.push(format!("{FIGURE_OP}{id}"));
                }
            }
            None => {}
        }
        y += used;
    }
    // its colours (the standard mannequin's wood, a 3D figure's own), or the guide's blue
    label(f, "Colours", Rect::new(r.x, y, r.w, ROW));
    let mut c = if spec.own_colours { 0 } else { 1 };
    let own = if spec.model.is_empty() {
        "Wood"
    } else {
        "Its own"
    };
    if kit::choices(
        f,
        "mannequin/colours",
        Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
        &[own, "Guide blue"],
        &mut c,
    ) {
        acts.push(
            if c == 0 {
                OWN_COLOURS_OP
            } else {
                GUIDE_COLOURS_OP
            }
            .into(),
        );
    }
    y += ROW;
    // a 3D figure posed: what it may be used for, taking it out
    if !spec.model.is_empty() {
        match &figs.licence {
            Some(l) => {
                let mut text = l.title.clone();
                if !l.author.is_empty() {
                    text = format!("{text} by {}", l.author);
                }
                if !l.use_.is_empty() {
                    text = format!("{text} · {}", l.use_);
                }
                let lay = f.lay_out(&text, &Style::body(12.0, kit::subtle()), Some(r.w));
                f.put_text(&lay, r.x, y + 4.0);
                y += lay.height + 12.0;
            }
            None => {
                let lay = f.lay_out(
                    "This figure isn't on this computer: the simple mannequin stands in.",
                    &Style::body(12.0, kit::subtle()),
                    Some(r.w),
                );
                f.put_text(&lay, r.x, y + 4.0);
                y += lay.height + 12.0;
            }
        }
        // (3D figures hidden: one from an older project goes back to the wooden mannequin)
        if !crate::shell::engine::mannequin::THREE_D_FIGURES && y + ROW <= r.bottom() + 1.0 {
            let text = "Use the wooden mannequin";
            let bw = kit::pill_width(f, text) - 8.0;
            if kit::pill(
                f,
                "mannequin/wooden",
                Rect::new(r.x, y, bw, ROW - 4.0),
                text,
                Kind::Primary,
                true,
            ) {
                acts.push(FIGURE_OP.into());
            }
        } else if y + ROW <= r.bottom() + 1.0
            && !crate::shell::engine::mannequin::model::is_builtin(&spec.model)
        {
            let text = "Remove from my figures";
            let bw = kit::pill_width(f, text) - 8.0;
            if kit::pill(
                f,
                "mannequin/forget-figure",
                Rect::new(r.x, y, bw, ROW - 4.0),
                text,
                Kind::Ghost,
                true,
            ) {
                acts.push(format!("{FORGET_FIGURE_OP}{}", spec.model));
            }
        }
        return;
    }
    if !spec.figure.is_hand() {
        let mut heads = spec.heads;
        let show = |v: f32| format!("{} heads", (v * 4.0).round() / 4.0);
        slide(
            f,
            "mannequin/heads",
            "Heads tall",
            Rect::new(r.x, y, r.w, ROW),
            &mut heads,
            rig::HEADS_MIN,
            rig::HEADS_MAX,
            &show,
        );
        // (quarter heads)
        spec.heads = (heads * 4.0).round() / 4.0;
        y += ROW;
        // anime proportions in one click: Chibi 2.5, Anime teen 6.5, Anime adult 7.5
        label(f, "Anime", Rect::new(r.x, y, r.w, ROW));
        let names: Vec<String> = rig::PROPORTIONS
            .iter()
            .map(|(n, h)| format!("{n} {h}"))
            .collect();
        let lit = rig::PROPORTIONS
            .iter()
            .position(|(_, h)| (*h - spec.heads).abs() < 0.01);
        let (hit, used) = pills(
            f,
            "mannequin/proportions",
            Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
            &names,
            lit,
        );
        if let Some(i) = hit {
            spec.heads = rig::PROPORTIONS[i].1;
        }
        y += used;
    }
    label(f, "Build", Rect::new(r.x, y, r.w, ROW));
    let names: Vec<&str> = rig::BUILDS.iter().map(|b| b.0).collect();
    let mut b = spec.build.min(names.len() - 1);
    if kit::choices(
        f,
        "mannequin/build",
        Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
        &names,
        &mut b,
    ) {
        spec.build = b;
    }
}

fn camera_tab(f: &mut Frame, r: Rect, spec: &mut Spec) {
    let names: Vec<String> = ANGLES.iter().map(|a| a.0.to_string()).collect();
    let (hit, used) = pills(f, "mannequin/angle", r, &names, None);
    if let Some(i) = hit {
        let (_, yaw, pitch, lens) = ANGLES[i];
        spec.view.yaw = yaw;
        spec.view.pitch = pitch;
        spec.view.lens = lens;
        spec.view.zoom = 1.0;
    }
    let mut y = r.y + used;
    let v = &mut spec.view;
    let mut yaw = (v.yaw + 180.0).rem_euclid(360.0) - 180.0;
    slide(
        f,
        "mannequin/yaw",
        "Round",
        Rect::new(r.x, y, r.w, ROW),
        &mut yaw,
        -180.0,
        180.0,
        &deg,
    );
    v.yaw = yaw;
    y += ROW;
    let mut pitch = v.pitch;
    slide(
        f,
        "mannequin/pitch",
        "Up or down",
        Rect::new(r.x, y, r.w, ROW),
        &mut pitch,
        -85.0,
        85.0,
        &deg,
    );
    v.pitch = pitch;
    y += ROW;
    label(f, "Lens", Rect::new(r.x, y, r.w, ROW));
    let names: Vec<String> = LENSES.iter().map(|l| format!("{l} mm")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut i = (0..LENSES.len())
        .min_by(|&a, &b| {
            (LENSES[a] - v.lens)
                .abs()
                .total_cmp(&(LENSES[b] - v.lens).abs())
        })
        .unwrap_or(3);
    if kit::choices(
        f,
        "mannequin/lens",
        Rect::new(r.x + 110.0, y, r.w - 110.0, ROW),
        &refs,
        &mut i,
    ) {
        v.lens = LENSES[i];
    }
    y += ROW;
    // how big the figure is on the guide and the reference (scrolling only comes closer on
    // screen)
    if y + ROW <= r.bottom() + 1.0 {
        let mut size = (v.zoom * 100.0).round();
        slide(
            f,
            "mannequin/size",
            "Size on canvas",
            Rect::new(r.x, y, r.w, ROW),
            &mut size,
            30.0,
            300.0,
            &|v: f32| format!("{v}%"),
        );
        v.zoom = size / 100.0;
        y += ROW;
    }
    if y + ROW <= r.bottom() + 1.0 {
        let mut light = (v.light + 180.0).rem_euclid(360.0) - 180.0;
        slide(
            f,
            "mannequin/light",
            "Light",
            Rect::new(r.x, y, r.w, ROW),
            &mut light,
            -180.0,
            180.0,
            &deg,
        );
        v.light = light;
    }
}
