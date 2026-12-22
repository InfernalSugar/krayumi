//! View › New view: a second view of the same project, each with its own zoom, turn and
//! flip (zoomed in to work, zoomed out to judge; an animator's key in one, the in-between
//! in the other). Side by side in the canvas card, or popped out into a window of its own
//! over the app (Pop out; Back in place), which can be moved by its title bar and sized.
//!
//! Whichever view the pointer rests over is the one worked in: it's [`State::view`], and
//! the card everything (tools, menus, the navigator) measures from; the other view waits in
//! [`Split::other`]. Moving the pointer across (no button held) swaps them, so every tool
//! works in either with nothing of its own to know.
//!
//! The other view shows the canvas's own GPU picture (a stroke in one shows in the other as
//! it's drawn), or, with Keep this frame, a frame of its own: that frame is made off the
//! window's thread (as a dissolve's held frames are) and made again when the drawing
//! changes. Moving the pointer into a view with its own frame takes the playhead there,
//! and the frame left goes on showing in the view left, so either can be drawn in.

use std::sync::Arc;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::engine::frames::cuts::HeldPic;
use crate::shell::view::View;
use crate::state::{Action, State};

/// View's item (✓ while there are two).
pub const ITEM: &str = "New view";
/// Room between the two cards.
const GAP: f32 = 10.0;
/// A popped-out view's title bar.
pub const TITLE_H: f32 = 40.0;
const FLOAT_MIN: (f32, f32) = (280.0, 200.0);

/// The second view: the other's view, which is worked in (`right`: the second one, the right
/// half or the window), the frame the other view keeps (none: the one being drawn) and its
/// picture once made, and where the window is when popped out.
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    pub other: View,
    pub right: bool,
    pub other_frame: Option<u32>,
    pub pic: Option<(u32, Arc<HeldPic>)>,
    pub float: Option<Rect>,
    /// the window's title bar held: where in it
    grab: Option<(f32, f32)>,
    /// the other view's buttons, where they were drawn (the pointer over them doesn't swap)
    controls: Vec<Rect>,
    /// its window (#1161: how it shows, whether it follows the frame) is up
    pub panel: bool,
    panel_was: bool,
}

/// Turns the second view on (a copy of this one, fitted) or off (the view worked in stays).
pub fn toggle(s: &mut State) {
    s.split = match s.split {
        Some(_) => None,
        None => Some(Split {
            other: View {
                fitted: true,
                glide: None,
                angle: 0.0,
                flip: false,
                pan: (0.0, 0.0),
                ..s.view
            },
            right: false,
            other_frame: None,
            pic: None,
            float: None,
            grab: None,
            controls: Vec::new(),
            panel: false,
            panel_was: false,
        }),
    };
}

/// View's item for facing pages (#403, ✓ while on).
pub const FACING: &str = "Facing pages";

/// The page facing frame `f` of `frames` (a comic's pages are its frames, page 1 the first:
/// page 1 alone on the right, then spreads 2–3, 4–5…): its frame (none: this one is alone),
/// and whether `f`'s page is the right-hand one.
pub fn facing(f: u32, frames: u32) -> (Option<u32>, bool) {
    let page = f + 1;
    if page.is_multiple_of(2) {
        ((f + 1 < frames).then_some(f + 1), false)
    } else {
        ((f >= 1).then(|| f - 1), true)
    }
}

/// Facing pages on (two views side by side, the other keeping the facing page) or off.
pub fn toggle_facing(s: &mut State) {
    s.facing = !s.facing;
    if !s.facing {
        s.split = None;
        return;
    }
    follow_facing(s);
}

/// Each frame, while facing pages are on: the other view keeps the page facing the one
/// being drawn, on its side of the spread; a page alone (the first, a last even one) shows
/// by itself.
pub fn follow_facing(s: &mut State) {
    if !s.facing {
        return;
    }
    let (partner, right) = facing(s.frame, s.frames.max(1));
    let Some(partner) = partner else {
        s.split = None;
        return;
    };
    if s.split.is_none() {
        toggle(s);
    }
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    sp.float = None;
    if sp.other_frame != Some(partner) {
        sp.other_frame = Some(partner);
        sp.pic = None;
    }
    if sp.right != right {
        sp.right = right;
    }
}

/// The two halves of `card` (left, right).
pub fn halves(card: Rect) -> (Rect, Rect) {
    let w = ((card.w - GAP) / 2.0).max(1.0);
    (
        Rect::new(card.x, card.y, w, card.h),
        Rect::new(card.x + w + GAP, card.y, w, card.h),
    )
}

/// A popped-out window kept on screen, at least its smallest.
fn kept_on(r: Rect, win: Rect) -> Rect {
    let w = r.w.clamp(FLOAT_MIN.0, win.w.max(FLOAT_MIN.0));
    let h = r.h.clamp(FLOAT_MIN.1, win.h.max(FLOAT_MIN.1));
    Rect::new(
        r.x.clamp(win.x, (win.right() - w).max(win.x)),
        r.y.clamp(win.y, (win.bottom() - h).max(win.y)),
        w,
        h,
    )
}

/// The window's canvas (under its title bar).
fn float_canvas(r: Rect) -> Rect {
    Rect::new(r.x, r.y + TITLE_H, r.w, (r.h - TITLE_H).max(1.0))
}

/// The first and second views' cards in `card` (the second popped out: its window's canvas).
fn places(sp: &Split, card: Rect, win: Rect) -> (Rect, Rect) {
    match sp.float {
        Some(fr) => (card, float_canvas(kept_on(fr, win))),
        None => halves(card),
    }
}

/// Points `p` is over the view `second` (true) or the first; none.
fn over(sp: &Split, card: Rect, win: Rect, p: (f32, f32)) -> Option<bool> {
    match sp.float {
        Some(fr) => {
            let fr = kept_on(fr, win);
            if fr.contains(p.0, p.1) {
                Some(true)
            } else {
                card.contains(p.0, p.1).then_some(false)
            }
        }
        None => {
            let (a, b) = halves(card);
            if b.contains(p.0, p.1) {
                Some(true)
            } else {
                a.contains(p.0, p.1).then_some(false)
            }
        }
    }
}

/// The card worked in, and the other's (none when not split). The pointer resting over the
/// other (no button held, not on its buttons, no menu or window over it) makes it the one
/// worked in.
pub fn cards(f: &mut Frame, card: Rect, s: &mut State) -> (Rect, Option<Rect>) {
    follow_facing(s);
    let win = f.window();
    let Some(sp) = s.split.as_mut() else {
        return (card, None);
    };
    // (side by side but too narrow for two: one, the one worked in)
    if sp.float.is_none() && card.w < 2.0 * 240.0 + GAP {
        return (card, None);
    }
    let p = f.pointer();
    let on_controls = sp.controls.iter().any(|r| r.contains(p.x, p.y));
    if p.inside
        && !p.down
        && sp.grab.is_none()
        && !on_controls
        && over(sp, card, win, (p.x, p.y)) == Some(!sp.right)
        && !f.overlays_now().iter().any(|r| r.contains(p.x, p.y))
    {
        swap(s);
    }
    let Some(sp) = s.split.as_ref() else {
        return (card, None);
    };
    let (a, b) = places(sp, card, win);
    if sp.right { (b, Some(a)) } else { (a, Some(b)) }
}

/// The other view becomes the one worked in (its own frame: the playhead goes there, and
/// the one left is the one it keeps).
fn swap(s: &mut State) {
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    std::mem::swap(&mut s.view, &mut sp.other);
    sp.right = !sp.right;
    if let Some(fr) = sp.other_frame {
        sp.other_frame = Some(s.frame);
        if fr != s.frame {
            s.actions.push(Action::GoToFrame(fr));
        }
    }
}

/// Moves the pointer's side to `right` as [`cards`] would (for checks and practice).
pub fn work_in(s: &mut State, right: bool) {
    if s.split.as_ref().is_some_and(|sp| sp.right != right) {
        swap(s);
    }
}

/// The other view's own frame, when it shows (made, not the one being drawn, nothing being
/// moved or played): the picture the GPU holds as its second one.
pub fn own_picture(s: &State) -> Option<Arc<HeldPic>> {
    let sp = s.split.as_ref()?;
    let fr = sp.other_frame?;
    let (pf, pic) = sp.pic.as_ref()?;
    (*pf == fr && fr != s.frame && s.moving.is_none() && !s.playing).then(|| pic.clone())
}

/// The canvas through view `v` over `r` (its own frame's picture when it has one).
fn picture(f: &mut Frame, r: Rect, s: &State, v: View) {
    let inner = r.inset(12.0);
    let desk = krayumi_ui::theme::current().desk;
    let (look, squint, vision) = (s.look.shader(), s.look.squint, s.look.vision.index());
    let cycling = s.pixel.on && s.pixel.cycle.on;
    let map = v.inverse_affine(inner, 1.0);
    let q = match own_picture(s) {
        Some(pic) => {
            // (the frame is made smaller than the canvas: the map scaled to it)
            let (kx, ky) = (pic.w as f32 / v.doc_w as f32, pic.h as f32 / v.doc_h as f32);
            let m = [
                map[0] * kx,
                map[1] * kx,
                map[2] * ky,
                map[3] * ky,
                map[4] * kx,
                map[5] * ky,
            ];
            Quad::canvas(
                [r.x, r.y, r.w, r.h],
                m,
                [pic.w as f32, pic.h as f32],
                desk,
                false,
            )
            .second()
        }
        None => Quad::canvas(
            [r.x, r.y, r.w, r.h],
            map,
            [v.doc_w as f32, v.doc_h as f32],
            desk,
            crate::shell::canvas::sharp(s, v.zoom),
        ),
    };
    f.put(
        q.radius(24.0)
            .look(look, squint)
            .vision(vision)
            .cycling(cycling),
    );
}

/// A small pill button (its rect kept with the controls); whether it was clicked.
fn pill(
    f: &mut Frame,
    key: &str,
    text: &str,
    x: f32,
    y: f32,
    on: bool,
    keep: &mut Vec<Rect>,
) -> (bool, f32) {
    let t = f.theme();
    let th = krayumi_ui::theme::current();
    let l = f.lay_out(
        text,
        &Style::body(13.0, if on { t.on_ink } else { th.label }).weight(600),
        None,
    );
    let r = Rect::new(x, y, l.width + 24.0, l.height + 14.0);
    let res = f.interact(id(key), r);
    let bg = if on {
        t.ink
    } else if res.hovered {
        alpha(th.paper, 0.75)
    } else {
        th.paper
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(r.h / 2.0));
    f.put_text(&l, r.x + 12.0, r.y + 7.0);
    f.name_rect(key, r);
    keep.push(r);
    (res.clicked, r.w)
}

/// The other view's button, right-aligned at `right`, `y`: its name and zoom ("making the
/// frame…" while its own frame is being made); pressed, its window opens (#1161).
fn buttons(f: &mut Frame, s: &mut State, right: f32, y: f32, keep: &mut Vec<Rect>) {
    let Some(sp) = s.split.as_ref() else {
        return;
    };
    let making = sp.other_frame.is_some_and(|fr| fr != s.frame) && own_picture(s).is_none();
    let text = format!(
        "View 2 · {:.0} %{}{} ⋯",
        sp.other.zoom * 100.0,
        match sp.other_frame {
            Some(fr) => format!(" · frame {}", fr + 1),
            None => String::new(),
        },
        if making {
            " · making the frame…"
        } else {
            ""
        }
    );
    let w = f
        .lay_out(&text, &Style::body(13.0, [0.0; 4]).weight(600), None)
        .width
        + 24.0;
    let (open, _) = pill(f, "views/settings", &text, right - w, y, false, keep);
    if open && let Some(sp) = s.split.as_mut() {
        sp.panel = !sp.panel;
    }
}

/// What the other view's buttons asked.
fn carry_out(s: &mut State, frame: bool, pop: bool, card: Rect) {
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    if frame {
        sp.other_frame = match sp.other_frame {
            Some(_) => None,
            None => Some(s.frame),
        };
        sp.pic = None;
    }
    if pop {
        sp.float = match sp.float {
            Some(_) => None,
            None => Some(Rect::new(
                card.right() - card.w * 0.42 - 16.0,
                card.bottom() - card.h * 0.5 - 16.0,
                card.w * 0.42,
                card.h * 0.5,
            )),
        };
    }
}

/// The other view (side by side; a popped-out one is drawn by [`window`]): the card, the
/// canvas through its own view, its buttons.
pub fn other(f: &mut Frame, r: Rect, s: &mut State) {
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    // (the window's view is drawn over everything, later)
    if sp.float.is_some() && !sp.right {
        return;
    }
    let inner = r.inset(12.0);
    sp.other.follow(inner);
    sp.controls.clear();
    let v = sp.other;
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(24.0));
    picture(f, r, s, v);
    let mut keep = Vec::new();
    buttons(f, s, r.right() - 16.0, r.y + 14.0, &mut keep);
    if let Some(sp) = s.split.as_mut() {
        sp.controls = keep;
    }
    f.name_rect("canvas/second-view", r);
}

/// A popped-out view's window: its title bar (drag it to move; − and + size it; its
/// buttons) always, and its canvas when it isn't the one worked in. Over everything.
pub fn window(f: &mut Frame, card: Rect, s: &mut State) {
    let win = f.window();
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    let Some(fr) = sp.float else {
        return;
    };
    let fr = kept_on(fr, win);
    sp.float = Some(fr);
    let title = Rect::new(fr.x, fr.y, fr.w, TITLE_H);
    let canvas = float_canvas(fr);
    let worked_in = sp.right;
    let p = f.pointer();
    let mut keep = Vec::new();
    let mut size: Option<f32> = None;
    let mut grabbed = false;
    let v = sp.other;
    f.overlay(|f| {
        let t = f.theme();
        f.block(title);
        f.name_rect("window/New view", title);
        if worked_in {
            // (its canvas is the one worked in, drawn under this: only the bar over it)
            f.put(
                Quad::rect(title.x, title.y, title.w, title.h, t.card)
                    .radius(14.0)
                    .border(1.0, t.line),
            );
        } else {
            f.put(
                Quad::rect(fr.x + 2.0, fr.y + 8.0, fr.w, fr.h, t.shadow(0.16))
                    .radius(22.0)
                    .shadow(18.0),
            );
            f.put(
                Quad::rect(fr.x, fr.y, fr.w, fr.h, t.card)
                    .radius(22.0)
                    .border(1.0, t.line),
            );
        }
        let res = f.interact(id("views/title"), title);
        grabbed = res.held;
        let l = f.lay_out("View 2", &Style::body(14.0, t.ink).weight(700), None);
        f.put_text(&l, fr.x + 16.0, fr.y + (TITLE_H - l.height) / 2.0);
        let (minus, w1) = pill(
            f,
            "views/smaller",
            "−",
            fr.x + 30.0 + l.width,
            fr.y + 6.0,
            false,
            &mut keep,
        );
        let (plus, _) = pill(
            f,
            "views/bigger",
            "+",
            fr.x + 36.0 + l.width + w1,
            fr.y + 6.0,
            false,
            &mut keep,
        );
        if minus {
            size = Some(0.85);
        }
        if plus {
            size = Some(1.15);
        }
        if !worked_in {
            // (its canvas: the other view's, here over the main card)
            let r = canvas.inset(6.0);
            let inner = r.inset(12.0);
            let mut vv = v;
            vv.follow(inner);
            picture(f, r, s, vv);
            buttons(f, s, fr.right() - 18.0, canvas.y + 12.0, &mut keep);
        } else {
            buttons(f, s, fr.right() - 16.0, fr.y + 6.0, &mut keep);
        }
    });
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    if !worked_in {
        sp.other.follow(canvas.inset(18.0));
    }
    sp.controls = keep;
    // the title bar dragged: the window moves
    match (
        grabbed && !sp.controls.iter().any(|r| r.contains(p.x, p.y)),
        sp.grab,
    ) {
        (true, None) => sp.grab = Some((p.x - fr.x, p.y - fr.y)),
        (true, Some((gx, gy))) => {
            sp.float = Some(kept_on(Rect::new(p.x - gx, p.y - gy, fr.w, fr.h), win));
        }
        (false, _) => sp.grab = None,
    }
    if let Some(k) = size {
        sp.float = Some(kept_on(Rect::new(fr.x, fr.y, fr.w * k, fr.h * k), win));
    }
    let _ = card;
}

/// The New view window (#1161): the other view's picture, how it shows (side by side,
/// popped out, or as facing pages), whether it follows the frame; Remove view 2 turns it
/// off. `card` is the whole canvas card (a popped-out view starts in its corner).
pub fn settings(f: &mut Frame, win: Rect, card: Rect, s: &mut State) {
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    let (mut open, mut was) = (sp.panel, sp.panel_was);
    if !open && !was {
        return;
    }
    let v = sp.other;
    let popped = sp.float.is_some();
    let mut follow = sp.other_frame.is_none();
    let facing = s.facing;
    let mut how = if facing {
        2
    } else if popped {
        1
    } else {
        0
    };
    let was_how = how;
    let mut remove = false;
    let mut done = false;
    let mut flip_follow = false;
    crate::shell::kit::modal(
        f,
        "dialog/new-view",
        &mut open,
        &mut was,
        win,
        (520.0, 0.0),
        "New view",
        |f| {
            let t = f.theme();
            // its picture, as it shows now
            let r = f.alloc(0.0, 200.0);
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, t.paper)
                    .radius(18.0)
                    .border(1.0, t.line),
            );
            let mut vv = v;
            vv.follow(r.inset(12.0));
            picture(f, r, s, vv);
            let l = f.lay_out(
                &format!("View 2 · {:.0} %", v.zoom * 100.0),
                &Style::body(12.0, [1.0; 4]).weight(600),
                None,
            );
            let lr = Rect::new(
                r.x + 12.0,
                r.bottom() - 12.0 - l.height - 12.0,
                l.width + 20.0,
                l.height + 12.0,
            );
            f.put(Quad::rect(lr.x, lr.y, lr.w, lr.h, [0.07, 0.07, 0.08, 0.82]).radius(10.0));
            f.put_text(&l, lr.x + 10.0, lr.y + 6.0);
            crate::shell::kit::labelled_choices(
                f,
                "new-view/how",
                "Show it as",
                &["Side by side", "Pop out", "Facing pages"],
                &mut how,
            );
            if how != 2 {
                let before = follow;
                f.toggle_hint(
                    "new-view/follow",
                    "Follow the frame",
                    "Off: keep this frame in the view.",
                    &mut follow,
                );
                flip_follow = follow != before;
            }
            match crate::shell::kit::footer(
                f,
                &[
                    (
                        "new-view/remove",
                        "Remove view 2",
                        krayumi_ui::ui::Kind::Secondary,
                    ),
                    ("new-view/done", "Done", krayumi_ui::ui::Kind::Primary),
                ],
            ) {
                Some(0) => remove = true,
                Some(_) => done = true,
                None => {}
            }
        },
    );
    if remove {
        s.facing = false;
        s.split = None;
        f.close();
        return;
    }
    if how != was_how {
        match how {
            2 => {
                s.facing = true;
                if let Some(sp) = s.split.as_mut() {
                    sp.float = None;
                }
                follow_facing(s);
            }
            n => {
                s.facing = false;
                let pop = (n == 1) != s.split.as_ref().is_some_and(|sp| sp.float.is_some());
                if facing && let Some(sp) = s.split.as_mut() {
                    // (out of facing pages: it follows the frame again)
                    sp.other_frame = None;
                    sp.pic = None;
                }
                carry_out(s, false, pop, card);
            }
        }
    }
    if flip_follow {
        carry_out(s, true, false, card);
    }
    if done {
        open = false;
        was = false;
        f.close();
    }
    if let Some(sp) = s.split.as_mut() {
        sp.panel = open;
        sp.panel_was = was;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facing_pages_pair_as_a_printed_book() {
        // page 1 alone on the right; then 2–3, 4–5; a last even page alone on the left
        assert_eq!(facing(0, 6), (None, true));
        assert_eq!(facing(1, 6), (Some(2), false));
        assert_eq!(facing(2, 6), (Some(1), true));
        assert_eq!(facing(3, 6), (Some(4), false));
        assert_eq!(facing(5, 6), (None, false));
        // on: the other view keeps the facing page; on page 1, one view
        let mut s = State::demo();
        s.frames = 6;
        s.frame = 3;
        toggle_facing(&mut s);
        let sp = s.split.as_ref().expect("two views");
        assert_eq!((sp.other_frame, sp.right), (Some(4), false));
        s.frame = 4;
        follow_facing(&mut s);
        let sp = s.split.as_ref().unwrap();
        assert_eq!((sp.other_frame, sp.right), (Some(3), true));
        s.frame = 0;
        follow_facing(&mut s);
        assert!(s.split.is_none() && s.facing);
        s.frame = 1;
        follow_facing(&mut s);
        assert_eq!(s.split.as_ref().unwrap().other_frame, Some(2));
        toggle_facing(&mut s);
        assert!(s.split.is_none() && !s.facing);
    }

    #[test]
    fn the_second_view_starts_fitted_and_goes_away_again() {
        let mut s = State::blank(Default::default());
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        s.view.set_zoom(card.inset(12.0), 3.0);
        toggle(&mut s);
        let sp = s.split.clone().expect("split");
        assert!(sp.other.fitted);
        assert_eq!(s.view.zoom, 3.0, "the view worked in stays");
        toggle(&mut s);
        assert!(s.split.is_none());
        assert_eq!(s.view.zoom, 3.0);
    }

    #[test]
    fn working_in_the_other_side_swaps_the_views() {
        let mut s = State::blank(Default::default());
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let (l, r) = halves(card);
        assert!(l.right() < r.x && (l.w - r.w).abs() < 0.01);
        s.view.set_zoom(l.inset(12.0), 4.0);
        toggle(&mut s);
        work_in(&mut s, true);
        assert!(s.split.as_ref().unwrap().right);
        assert!(
            s.view.fitted,
            "the right side's own view (fitted till zoomed)"
        );
        assert_eq!(
            s.split.as_ref().unwrap().other.zoom,
            4.0,
            "the left one waits"
        );
        work_in(&mut s, false);
        assert_eq!(s.view.zoom, 4.0);
    }

    #[test]
    fn a_kept_frame_goes_with_its_view() {
        let mut s = State::blank(Default::default());
        s.frames = 24;
        s.frame = 3;
        toggle(&mut s);
        // the other view keeps frame 4 (index 3); the playhead goes to 10
        carry_out(&mut s, true, false, Rect::new(0.0, 0.0, 1200.0, 800.0));
        assert_eq!(s.split.as_ref().unwrap().other_frame, Some(3));
        s.frame = 9;
        // into the other view: the playhead goes to its frame, the one left is kept there
        work_in(&mut s, true);
        assert!(s.actions.contains(&Action::GoToFrame(3)));
        assert_eq!(s.split.as_ref().unwrap().other_frame, Some(9));
        // Follow: both the same frame again
        carry_out(&mut s, true, false, Rect::new(0.0, 0.0, 1200.0, 800.0));
        assert_eq!(s.split.as_ref().unwrap().other_frame, None);
    }

    #[test]
    fn a_popped_out_view_stays_on_screen_and_takes_the_pointer() {
        let mut s = State::blank(Default::default());
        let card = Rect::new(100.0, 80.0, 1200.0, 800.0);
        let win = Rect::new(0.0, 0.0, 1440.0, 900.0);
        toggle(&mut s);
        carry_out(&mut s, false, true, card);
        let sp = s.split.clone().unwrap();
        let fr = kept_on(sp.float.unwrap(), win);
        assert!(
            win.contains(fr.x, fr.y) && fr.right() <= win.right() && fr.bottom() <= win.bottom()
        );
        // the main card is the first view; the window (canvas under its title) the second
        let (a, b) = places(&sp, card, win);
        assert_eq!(a, card);
        assert_eq!(b, float_canvas(fr));
        assert_eq!(over(&sp, card, win, (fr.x + 20.0, fr.y + 60.0)), Some(true));
        assert_eq!(
            over(&sp, card, win, (card.x + 20.0, card.y + 20.0)),
            Some(false)
        );
        // dragged far off: kept on
        let off = kept_on(Rect::new(5000.0, -300.0, fr.w, fr.h), win);
        assert!(off.right() <= win.right() && off.y >= 0.0);
        // back in place
        carry_out(&mut s, false, true, card);
        assert!(s.split.as_ref().unwrap().float.is_none());
    }
}
