//! View › New view: the canvas card split in two, side by side, each side a view of the
//! same project with its own zoom, turn and flip (zoomed in to work, zoomed out to judge;
//! an animator's key in one, the in-between's detail in the other).
//!
//! Whichever side the pointer rests over is the one worked in: it's [`State::view`], and
//! the card everything (tools, menus, the navigator) measures from; the other side's view
//! waits in [`Split::other`]. Moving the pointer across (no button held) swaps them, so
//! every tool works in either side with nothing of its own to know. Both sides show the
//! canvas's one GPU picture, so a stroke in one shows in the other as it's drawn.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Rect};

use crate::shell::view::View;
use crate::state::State;

/// View's item (✓ while the canvas is split).
pub const ITEM: &str = "New view";
/// Room between the two cards.
const GAP: f32 = 10.0;

/// The split: the other side's view, and which side is worked in (false: the left).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Split {
    pub other: View,
    pub right: bool,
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
        }),
    };
}

/// The two halves of `card` (left, right).
pub fn halves(card: Rect) -> (Rect, Rect) {
    let w = ((card.w - GAP) / 2.0).max(1.0);
    (
        Rect::new(card.x, card.y, w, card.h),
        Rect::new(card.x + w + GAP, card.y, w, card.h),
    )
}

/// The card worked in, and the other side's (none when not split). The pointer resting
/// over the other side (no button held, no menu or window over it) makes it the one worked
/// in.
pub fn cards(f: &Frame, card: Rect, s: &mut State) -> (Rect, Option<Rect>) {
    let Some(sp) = s.split.as_mut() else {
        return (card, None);
    };
    // (too narrow for two: one, the one worked in)
    if card.w < 2.0 * 240.0 + GAP {
        return (card, None);
    }
    let (left, right) = halves(card);
    let p = f.pointer();
    let other_rect = if sp.right { left } else { right };
    if p.inside
        && !p.down
        && other_rect.contains(p.x, p.y)
        && !f.overlays_now().iter().any(|r| r.contains(p.x, p.y))
    {
        std::mem::swap(&mut s.view, &mut sp.other);
        sp.right = !sp.right;
    }
    if sp.right {
        (right, Some(left))
    } else {
        (left, Some(right))
    }
}

/// Moves the pointer's side to `right` as [`cards`] would (for checks and practice).
pub fn work_in(s: &mut State, right: bool) {
    if let Some(sp) = s.split.as_mut()
        && sp.right != right
    {
        std::mem::swap(&mut s.view, &mut sp.other);
        sp.right = right;
    }
}

/// The side not worked in: the card, the canvas through its own view, and a chip with its
/// zoom saying how to work in it.
pub fn other(f: &mut Frame, r: Rect, s: &mut State) {
    let Some(sp) = s.split.as_mut() else {
        return;
    };
    let t = f.theme();
    let inner = r.inset(12.0);
    sp.other.follow(inner);
    let v = sp.other;
    let desk = krayumi_ui::theme::current().desk;
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(24.0));
    let (look, squint) = (s.look.shader(), s.look.squint);
    f.put(
        Quad::canvas(
            [r.x, r.y, r.w, r.h],
            v.inverse_affine(inner, 1.0),
            [v.doc_w as f32, v.doc_h as f32],
            desk,
            v.zoom >= 2.0,
        )
        .radius(24.0)
        .look(look, squint),
    );
    let text = format!("Other view · {:.0} %", v.zoom * 100.0);
    let l = f.lay_out(
        &text,
        &Style::body(13.0, krayumi_ui::theme::current().label).weight(600),
        None,
    );
    let (cw, ch) = (l.width + 28.0, l.height + 16.0);
    let cx = r.right() - 16.0 - cw;
    f.put(Quad::rect(cx, r.y + 14.0, cw, ch, krayumi_ui::theme::current().paper).radius(ch / 2.0));
    f.put_text(&l, cx + 14.0, r.y + 22.0);
    f.name_rect("canvas/second-view", r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_view_starts_fitted_and_goes_away_again() {
        let mut s = State::blank(Default::default());
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        s.view.set_zoom(card.inset(12.0), 3.0);
        toggle(&mut s);
        let sp = s.split.expect("split");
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
        assert!(s.split.unwrap().right);
        assert!(
            s.view.fitted,
            "the right side's own view (fitted till zoomed)"
        );
        assert_eq!(s.split.unwrap().other.zoom, 4.0, "the left one waits");
        work_in(&mut s, false);
        assert_eq!(s.view.zoom, 4.0);
    }
}
