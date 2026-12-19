//! The navigator (View › Navigator): a card in the canvas's corner with the whole canvas
//! small and the part the view shows as a box. Drag the box (or click anywhere) to move
//! the view there; the slider, − and + zoom; Fit shows the whole canvas. It shows the frame
//! being drawn on and the open cut's camera as a faint frame.
//!
//! The picture is the canvas's own GPU picture drawn a second time, smaller (a canvas quad
//! through a view of its own), so it keeps up with every stroke at no cost: nothing is
//! read back or redrawn for it.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::engine::frames::cuts::Camera;
use crate::shell::kit;
use crate::shell::view::{View, ZOOM_MAX, ZOOM_MIN};
use crate::state::State;

/// View's item (a switch, ✓ when on).
pub const ITEM: &str = "Navigator";
/// The card's width.
pub const W: f32 = 268.0;
const PAD: f32 = 12.0;
/// The picture's tallest (a tall canvas is narrower instead).
const PIC_MAX_H: f32 = 190.0;
const ACCENT: [f32; 4] = hex(0xE8492F);

/// Where the card and its picture go over the canvas card `card` (bottom right).
pub fn place(card: Rect, s: &State) -> (Rect, Rect) {
    let (dw, dh) = (s.view.doc_w.max(1) as f32, s.view.doc_h.max(1) as f32);
    let room = W - 2.0 * PAD;
    let k = (room / dw).min(PIC_MAX_H / dh);
    let (pw, ph) = (dw * k, dh * k);
    let h = PAD + 26.0 + 8.0 + ph + 8.0 + 32.0 + PAD;
    let ui = crate::shell::corners::clear_of(card);
    let rect = Rect::new(ui.right() - W - 16.0, ui.bottom() - h - 16.0, W, h);
    let pic = Rect::new(rect.x + (W - pw) / 2.0, rect.y + PAD + 34.0, pw, ph);
    (rect, pic)
}

/// The view that shows the whole document in `pic`.
pub fn pic_view(s: &State, pic: Rect) -> View {
    View {
        zoom: pic.w / s.view.doc_w.max(1) as f32,
        angle: 0.0,
        flip: false,
        pan: (0.0, 0.0),
        fitted: false,
        glide: None,
        ..s.view
    }
}

/// The zoom as the slider's place (0 to 1, logarithmic: each step the same factor).
pub fn zoom_to_u(z: f32) -> f32 {
    ((z / ZOOM_MIN).ln() / (ZOOM_MAX / ZOOM_MIN).ln()).clamp(0.0, 1.0)
}

pub fn u_to_zoom(u: f32) -> f32 {
    (ZOOM_MIN * (ZOOM_MAX / ZOOM_MIN).powf(u.clamp(0.0, 1.0))).clamp(ZOOM_MIN, ZOOM_MAX)
}

/// The view's box: the canvas card's corners as the picture shows them.
pub fn view_box(s: &State, inner: Rect, pic: Rect) -> [(f32, f32); 4] {
    let nv = pic_view(s, pic);
    let corners = [
        (inner.x, inner.y),
        (inner.right(), inner.y),
        (inner.right(), inner.bottom()),
        (inner.x, inner.bottom()),
    ];
    corners.map(|(x, y)| {
        let d = s.view.to_doc(inner, x, y);
        nv.to_screen(pic, d.0, d.1)
    })
}

/// Whether point `p` is inside the (maybe turned) box.
fn inside(b: &[(f32, f32); 4], p: (f32, f32)) -> bool {
    let mut sign = 0.0f32;
    for k in 0..4 {
        let (a, c) = (b[k], b[(k + 1) % 4]);
        let cross = (c.0 - a.0) * (p.1 - a.1) - (c.1 - a.1) * (p.0 - a.0);
        if cross.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

/// A press (`pressed`) or drag on the picture at `p`: the view moves there (held on the
/// box, it keeps where it was grabbed).
pub fn drag_to(s: &mut State, inner: Rect, pic: Rect, p: (f32, f32), pressed: bool) {
    let nv = pic_view(s, pic);
    let (dw, dh) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let d = nv.to_doc(pic, p.0, p.1);
    let d = (d.0.clamp(0.0, dw), d.1.clamp(0.0, dh));
    if pressed || s.nav_grab.is_none() {
        let b = view_box(s, inner, pic);
        let mid = (inner.x + inner.w / 2.0, inner.y + inner.h / 2.0);
        let now = s.view.to_doc(inner, mid.0, mid.1);
        s.nav_grab = Some(if inside(&b, p) {
            (now.0 - d.0, now.1 - d.1)
        } else {
            (0.0, 0.0)
        });
    }
    let g = s.nav_grab.unwrap_or_default();
    let was = s.view.pan;
    s.view.centre_on(inner, (d.0 + g.0, d.1 + g.1));
    if s.view.pan != was {
        s.nav_moves = s.nav_moves.wrapping_add(1);
    }
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    // (a sketchbook has its own Fit all: the navigator maps a canvas with edges)
    if !s.settings.navigator || s.home.shown || s.sketch.on {
        s.nav_grab = None;
        return;
    }
    let inner = card.inset(12.0);
    let before = s.view;
    let (rect, pic) = place(card, s);
    // (a canvas card too small for it: none)
    if rect.y < card.y + 60.0 || rect.x < card.x + 16.0 {
        s.nav_grab = None;
        return;
    }
    let nv = pic_view(s, pic);
    let (dw, dh) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let cam = s
        .cuts
        .open_cut()
        .camera
        .map(|c| Camera::of(Some(c), s.view.doc_w, s.view.doc_h));
    let bx = view_box(s, inner, pic);
    let zoom = s.view.zoom;
    let mut u = zoom_to_u(zoom);
    let mut close = false;
    let mut fit = false;
    let mut step: Option<f32> = None;
    let mut press: Option<((f32, f32), bool)> = None;
    let mut released = false;
    let (look, squint, vision) = (s.look.shader(), s.look.squint, s.look.vision.index());
    let cycling = s.pixel.on && s.pixel.cycle.on;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Navigator", rect);
        f.put(
            Quad::rect(
                rect.x + 2.0,
                rect.y + 6.0,
                rect.w,
                rect.h,
                alpha(t.ink, 0.12),
            )
            .radius(20.0)
            .shadow(14.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(20.0)
                .border(1.0, t.line),
        );
        f.name_rect("navigator", rect);
        // the heading, the zoom and ✕
        let head = f.lay_out(ITEM, &Style::body(14.0, t.ink).weight(700), None);
        f.put_text(
            &head,
            rect.x + PAD + 2.0,
            rect.y + PAD + (26.0 - head.height) / 2.0,
        );
        let pct = f.lay_out(
            &format!("{:.0} %", zoom * 100.0),
            &Style::body(12.0, kit::subtle()).weight(600),
            None,
        );
        f.put_text(
            &pct,
            rect.x + PAD + head.width + 12.0,
            rect.y + PAD + (26.0 - pct.height) / 2.0,
        );
        let xr = Rect::new(rect.right() - PAD - 26.0, rect.y + PAD, 26.0, 26.0);
        let xres = f.interact(id("navigator/close"), xr);
        if xres.hovered {
            f.put(Quad::rect(xr.x, xr.y, xr.w, xr.h, kit::well()).radius(13.0));
        }
        let xl = f.lay_out("✕", &Style::body(13.0, t.ink).weight(600), None);
        f.put_text(
            &xl,
            xr.x + (26.0 - xl.width) / 2.0,
            xr.y + (26.0 - xl.height) / 2.0,
        );
        if xres.clicked {
            close = true;
        }
        // the picture: the desk round it, the canvas's own picture small
        let well = Rect::new(rect.x + PAD, pic.y, rect.w - 2.0 * PAD, pic.h);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, kit::well()).radius(10.0));
        f.put(
            Quad::canvas(
                [pic.x, pic.y, pic.w, pic.h],
                nv.inverse_affine(pic, 1.0),
                [dw, dh],
                [0.0; 4],
                false,
            )
            .look(look, squint)
            .vision(vision)
            .cycling(cycling),
        );
        let clip = [well.x, well.y, well.right(), well.bottom()];
        // the open cut's camera, faint
        if let Some(c) = cam {
            let (x0, y0) = nv.to_screen(pic, c.x as f32, c.y as f32);
            let (x1, y1) = nv.to_screen(pic, (c.x + c.w) as f32, (c.y + c.h) as f32);
            let pts = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
            for k in 0..4 {
                crate::shell::scenes_ui::line(
                    f,
                    pts[k],
                    pts[(k + 1) % 4],
                    1.0,
                    alpha(t.ink, 0.45),
                    true,
                    clip,
                );
            }
        }
        // the view's box (kept on the picture: a view showing it all outlines it all)
        let on = bx.map(|(x, y)| {
            (
                x.clamp(pic.x + 1.0, pic.right() - 1.0),
                y.clamp(pic.y + 1.0, pic.bottom() - 1.0),
            )
        });
        for k in 0..4 {
            crate::shell::scenes_ui::line(f, on[k], on[(k + 1) % 4], 2.0, ACCENT, false, clip);
        }
        let res = f.interact(id("navigator/picture"), well);
        let p = f.pointer();
        if res.held {
            press = Some(((p.x, p.y), p.pressed));
        } else if p.released || !p.down {
            released = true;
        }
        // −, the slider, +, Fit (laid out by hand: they fit the card's width exactly)
        let row = Rect::new(rect.x + PAD, pic.bottom() + 8.0, rect.w - 2.0 * PAD, 32.0);
        let small = |f: &mut Frame, key: &str, text: &str, r: Rect, filled: bool| -> bool {
            let res = f.interact(id(key), r);
            let bg = if filled || res.hovered {
                kit::well()
            } else {
                [0.0; 4]
            };
            f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(r.h / 2.0));
            let l = f.lay_out(text, &Style::body(14.0, t.ink).weight(700), None);
            f.put_text(
                &l,
                r.x + (r.w - l.width) / 2.0,
                r.y + (r.h - l.height) / 2.0,
            );
            f.name_rect(key, r);
            res.clicked
        };
        let fit_w = 52.0;
        if small(
            f,
            "navigator/out",
            "−",
            Rect::new(row.x, row.y, 32.0, 32.0),
            false,
        ) {
            step = Some(0.8);
        }
        let sx = row.x + 36.0;
        let sw = row.w - 36.0 - 36.0 - fit_w - 8.0;
        let in_r = Rect::new(sx + sw + 4.0, row.y, 32.0, 32.0);
        if small(f, "navigator/in", "+", in_r, false) {
            step = Some(1.25);
        }
        let fit_r = Rect::new(row.right() - fit_w, row.y, fit_w, 32.0);
        if small(f, "navigator/fit", "Fit", fit_r, true) {
            fit = true;
        }
        f.column_in(Rect::new(sx, row.y + 2.0, sw, 28.0), 0.0, |f| {
            if f.slider("navigator/zoom", &mut u, 0.0, 1.0, sw).changed {
                step = Some(u_to_zoom(u) / zoom);
            }
        });
    });
    if let Some((p, pressed)) = press {
        drag_to(s, inner, pic, p, pressed);
    } else if released {
        s.nav_grab = None;
    }
    if let Some(k) = step {
        let z = (s.view.zoom * k).clamp(ZOOM_MIN, ZOOM_MAX);
        s.view.set_zoom(inner, z);
    }
    if fit {
        s.view.reset(inner);
    }
    if close {
        s.settings.navigator = false;
    }
    // (the canvas was drawn before this card: the moved view shows at the next pass, now)
    if s.view != before {
        f.again_at(std::time::Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let mut s = State::blank(Default::default());
        s.settings.navigator = true;
        s
    }

    #[test]
    fn the_slider_and_the_zoom_go_both_ways() {
        for z in [0.05, 0.5, 1.0, 3.0, 40.0] {
            assert!((u_to_zoom(zoom_to_u(z)) - z).abs() / z < 1e-3, "{z}");
        }
        assert_eq!(u_to_zoom(0.0), ZOOM_MIN);
        assert_eq!(u_to_zoom(1.0), ZOOM_MAX);
    }

    #[test]
    fn the_box_is_the_whole_picture_when_the_view_is_fitted() {
        let mut s = state();
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let inner = card.inset(12.0);
        s.view.reset(inner);
        let (_, pic) = place(card, &s);
        let b = view_box(&s, inner, pic);
        // fitted with a margin: the box is a little bigger than the picture, around it
        assert!(b[0].0 <= pic.x && b[0].1 <= pic.y, "{b:?} {pic:?}");
        assert!(
            b[2].0 >= pic.right() && b[2].1 >= pic.bottom(),
            "{b:?} {pic:?}"
        );
    }

    #[test]
    fn a_click_on_the_picture_moves_the_view_there() {
        let mut s = state();
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let inner = card.inset(12.0);
        s.view.reset(inner);
        s.view.set_zoom(inner, 4.0);
        let (_, pic) = place(card, &s);
        // the top-left quarter's middle, well outside the (small, centred) box
        let p = (pic.x + pic.w * 0.25, pic.y + pic.h * 0.25);
        drag_to(&mut s, inner, pic, p, true);
        let mid = s
            .view
            .to_doc(inner, inner.x + inner.w / 2.0, inner.y + inner.h / 2.0);
        let (dw, dh) = (s.view.doc_w as f32, s.view.doc_h as f32);
        assert!(
            (mid.0 - dw * 0.25).abs() < 2.0 && (mid.1 - dh * 0.25).abs() < 2.0,
            "{mid:?}"
        );
        assert_eq!(s.view.zoom, 4.0, "the zoom stays");
    }

    #[test]
    fn dragging_the_box_keeps_where_it_was_grabbed() {
        let mut s = state();
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let inner = card.inset(12.0);
        s.view.reset(inner);
        s.view.set_zoom(inner, 2.0);
        let (_, pic) = place(card, &s);
        let b = view_box(&s, inner, pic);
        // grabbed near the box's top-left corner (inside), the view doesn't jump
        let p = (b[0].0 + 4.0, b[0].1 + 4.0);
        let before = s.view.pan;
        drag_to(&mut s, inner, pic, p, true);
        assert!((s.view.pan.0 - before.0).abs() < 0.5 && (s.view.pan.1 - before.1).abs() < 0.5);
        // moved 10 px to the right on the picture: the view moves the same in the document
        drag_to(&mut s, inner, pic, (p.0 + 10.0, p.1), false);
        let k = s.view.doc_w as f32 / pic.w;
        let mid = s
            .view
            .to_doc(inner, inner.x + inner.w / 2.0, inner.y + inner.h / 2.0);
        assert!(
            (mid.0 - (s.view.doc_w as f32 / 2.0 + 10.0 * k)).abs() < 2.0,
            "{mid:?}"
        );
    }

    #[test]
    fn the_box_follows_a_turned_view() {
        let mut s = state();
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let inner = card.inset(12.0);
        s.view.reset(inner);
        s.view.set_zoom(inner, 3.0);
        let c = (inner.x + inner.w / 2.0, inner.y + inner.h / 2.0);
        s.view.rotate_about(inner, c, 30f32.to_radians());
        let (_, pic) = place(card, &s);
        let b = view_box(&s, inner, pic);
        // the top edge isn't level any more
        assert!((b[0].1 - b[1].1).abs() > 1.0, "{b:?}");
        assert!(inside(&b, (pic.x + pic.w / 2.0, pic.y + pic.h / 2.0)));
    }
}
