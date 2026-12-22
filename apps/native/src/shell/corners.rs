//! The canvas-first interface (S18-T51, #667, direction A: "four quiet corners"): the whole
//! window is the canvas, and the controls sit in small clusters at its edges.
//!
//! - **Top left:** the start page, the project menu (File, with View and Help one level in,
//!   and Live collaboration and Report a bug), then Adjust, Select and Transform.
//! - **Top centre:** the mode chip (the workspaces: Draw, Animate, Colour, Review and the
//!   person's own) and the Simple | Studio switch.
//! - **Top right:** Tools (a menu of every tool), Brushes, Eraser, Layers and the colour:
//!   Brushes, Layers and Colour open the side panel's cards, floating under the corner.
//! - **Left edge:** brush size, the eyedropper, opacity, undo and redo.
//! - **Bottom right:** the zoom (a click fits the canvas) and Help.
//! - **Bottom:** the mode's strip (the timeline in Animate, the player in Review), over the
//!   canvas.
//!
//! Everything else is where it was: menus by touch-and-hold or right-click on the canvas,
//! cards over the canvas, every shortcut. Settings › Features switches back to the classic
//! header, rail and panel.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::corner_cards::{self as cards, Card};
use crate::shell::engine::brushes as br;
use crate::shell::engine::files;
use crate::shell::header;
use crate::shell::panel;
use crate::shell::tools::{ALL_TOOLS, tool_info};
use crate::state::{Action, State, Tool, Workspace};

/// The File and project menus' most height (the rest of a long one scrolls).
pub const MENU_MAX_H: f32 = 560.0;

/// The corners' menus.
pub const PROJECT_MENU: &str = "corners/project";
pub const MODE_MENU: &str = "corners/mode";

/// The project menu's own items (beside the File menu's).
pub const VIEW_SUB: &str = "View";
pub const HELP_SUB: &str = "Help";
pub const TOGETHER: &str = "Live collaboration…";
pub const PHONE: &str = crate::shell::phone_ui::OPEN;
pub const BUG: &str = "Report a bug…";
pub const CUSTOMISE: &str = "Customise modes…";
pub const FILM_SUB: &str = "Film";
pub const SOUND_SUB: &str = "Sound and video";

/// The project menu's Film submenu: each item is the action that opens it.
pub const FILM: [&str; 13] = [
    crate::shell::engine::board::OPEN,
    crate::shell::engine::shots::OPEN,
    crate::shell::engine::colour_script::OPEN,
    crate::shell::engine::timesheet::OPEN,
    crate::shell::engine::fill_check::OPEN,
    crate::shell::engine::titles::OPEN,
    crate::shell::engine::labels::OPEN,
    crate::shell::engine::shake::OPEN,
    crate::shell::engine::camera::OPEN,
    crate::shell::engine::finish::OPEN,
    crate::shell::engine::particles::OPEN,
    crate::shell::engine::batch::OPEN,
    crate::shell::engine::handoff::OPEN,
];
/// And Sound and video.
pub const SOUND: [&str; 6] = [
    crate::shell::engine::sound::mixer::OPEN,
    crate::shell::engine::recording::OPEN,
    crate::shell::engine::video_ref::OPEN,
    crate::shell::engine::track::OPEN,
    crate::shell::engine::pencil_test::OPEN,
    crate::shell::engine::paper::OPEN,
];

const M: f32 = 16.0;
const B: f32 = 40.0;
const PAD: f32 = 4.0;
/// The gap between the Tools button's own place and the quick tools (#1120).
const TOOLS_GAP: f32 = 10.0;
/// The top right toolbar's whole width: Tools alone, then Brush, Eraser, Layers, colour.
const TOOLBAR_W: f32 = (PAD * 2.0 + B) + TOOLS_GAP + (PAD * 2.0 + 4.0 * B);
/// The on-screen Shift (#1163) and its icon, an arrow up.
pub(crate) const SHIFT_BUTTON: &str = "corners/shift";
const SHIFT_ICON: &str = "M12 4l8 8h-5v8H9v-8H4z";
/// The Tools button's icon: four squares, every tool, never one of the quick tools' (#1120).
pub(crate) const TOOLS_ICON: &str = "M4 4h7v7H4z M13 4h7v7h-7z M4 13h7v7H4z M13 13h7v7h-7z";
/// Where the Adjust button is (its left, and the strip's foot), for the panel it opens.
pub const ADJUST_AT_X: &str = "corners/adjust-at-x";
pub const ADJUST_AT_Y: &str = "corners/adjust-at-y";
/// The left edge's width and where it starts (under the top left corner).
const EDGE_W: f32 = 52.0;
const TOP_H: f32 = B + PAD * 2.0;
const EDGE_TOP: f32 = M + TOP_H + 16.0;
/// How far down the window a card over the canvas starts at the most: clear of the top
/// clusters.
pub const TOP_CLEAR: f32 = M + TOP_H + 8.0;
const SLIDER_H: f32 = 150.0;
/// The shortest the left edge's sliders get in a short window.
const SLIDER_MIN: f32 = 56.0;
/// The left edge without its two sliders.
const EDGE_FIXED: f32 = 12.0 * 2.0 + 3.0 * 22.0 + 36.0 + 4.0 * 10.0 + 1.0 + 2.0 * 36.0 + 10.0;
/// The zoom and Help row's height.
const ZOOM_H: f32 = 36.0;

/// `r` (a window or card opening at the right) moved left of the floating cards open where
/// it would go, so neither hides the other; as it was where there's no room left of them.
pub fn clear_of_cards(r: Rect, s: &State) -> Rect {
    let mut out = r;
    for _ in 0..4 {
        let Some(c) = s.panel.cards_shown.iter().find(|c| {
            c.x < out.right() && c.right() > out.x && c.y < out.bottom() && c.bottom() > out.y
        }) else {
            return out;
        };
        let x = c.x - 12.0 - out.w;
        if x < M {
            return r;
        }
        out.x = x;
    }
    out
}

/// How far down from the window's top the corners' top clusters reach: what sits beside the
/// canvas at the top (the reference side panel, a second view) starts below it.
pub fn top_clear() -> f32 {
    M + TOP_H + 8.0
}

/// (sizing?, pointer x, y, the bar's rect, sliders' length) when the drag began
type BarDrag = (bool, f32, f32, Rect, f32);

thread_local! {
    /// the brush bar being moved (its grip) or sized (its foot): where the pointer went down,
    /// its rect and sliders' length then; the grip's last click
    static BAR_DRAG: std::cell::Cell<Option<BarDrag>> = const { std::cell::Cell::new(None) };
    static BAR_CLICK: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// The brush bar moved and sized by hand (12-21): a grip across its top moves it anywhere
/// (let go near a window's edge, it snaps against it), one across its foot makes its
/// sliders shorter or longer; a double-click on the top grip puts it back down the left edge.
fn bar_move_and_size(f: &mut Frame, win: Rect, er: Rect, slider_h: f32, s: &mut State) {
    let t = f.theme();
    let p = f.pointer();
    let top = Rect::new(er.x + 10.0, er.y, er.w - 20.0, 10.0);
    let foot = Rect::new(er.x + 10.0, er.bottom() - 9.0, er.w - 20.0, 9.0);
    let tres = f.interact(id("corners/bar-grip"), top);
    let fres = f.interact(id("corners/bar-size"), foot);
    let drag = BAR_DRAG.get();
    for (r, res, moving) in [(top, tres, true), (foot, fres, false)] {
        let on = res.hovered || drag.is_some_and(|d| d.0 == moving);
        f.put(
            Quad::rect(
                r.x + r.w / 2.0 - 10.0,
                r.y + r.h / 2.0 - 1.5,
                20.0,
                3.0,
                alpha(t.ink, if on { 0.55 } else { 0.18 }),
            )
            .radius(1.5),
        );
    }
    if tres.hovered {
        f.tooltip(
            id("corners/bar-grip"),
            "Drag to move this bar (double-click: back to the left edge)",
            top,
        );
    }
    if fres.hovered {
        f.tooltip(
            id("corners/bar-size"),
            "Drag to make the sliders shorter or longer",
            foot,
        );
        f.want_resize_cursor();
    }
    if tres.held && p.pressed && drag.is_none() {
        let now = std::time::Instant::now();
        if BAR_CLICK
            .get()
            .is_some_and(|c| now.duration_since(c).as_millis() < 400)
        {
            let l = &mut s.settings.layout;
            l.edge_at = None;
            l.edge_snap = [false; 4];
            BAR_CLICK.set(None);
            return;
        }
        BAR_CLICK.set(Some(now));
        BAR_DRAG.set(Some((true, p.x, p.y, er, slider_h)));
    }
    if fres.held && p.pressed && drag.is_none() {
        BAR_DRAG.set(Some((false, p.x, p.y, er, slider_h)));
    }
    let Some((moving, x0, y0, r0, sh0)) = BAR_DRAG.get() else {
        return;
    };
    let l = &mut s.settings.layout;
    if moving {
        let r = Rect::new(r0.x + p.x - x0, r0.y + p.y - y0, r0.w, r0.h);
        l.edge_at = Some([r.x, r.y]);
        l.edge_snap = [false; 4];
        if !p.down {
            l.edge_snap = snaps(win, r);
            // (snapped against the left edge at the top: just where it starts, kept as moved)
            BAR_DRAG.set(None);
        }
    } else {
        // (two sliders: the foot moves twice as far as each)
        l.edge_slider = Some((sh0 + (p.y - y0) / 2.0).max(SLIDER_MIN));
        if !p.down {
            BAR_DRAG.set(None);
        }
    }
}

/// The brush bar's rect in `win` and its sliders' height (none: no room for it): down the
/// left edge, or where it was moved to (12-21), its sliders as long as was set.
fn edge_in(win: Rect, strip: Rect, l: &crate::settings::Layout) -> Option<(Rect, f32)> {
    let Some(at) = l.edge_at else {
        return edge(win, strip).map(|(r, sh)| {
            // (sliders set shorter: the bar too, from its top)
            let sh2 = l.edge_slider.map_or(sh, |v| v.clamp(SLIDER_MIN, sh));
            (Rect::new(r.x, r.y, r.w, EDGE_FIXED + 2.0 * sh2), sh2)
        });
    };
    let room = win.h - top_clear() - M;
    let sh = l
        .edge_slider
        .unwrap_or(SLIDER_H)
        .clamp(SLIDER_MIN, ((room - EDGE_FIXED) / 2.0).max(SLIDER_MIN));
    let h = EDGE_FIXED + 2.0 * sh;
    if h > room {
        return None;
    }
    let r = placed(win, [at[0], at[1], EDGE_W, h], l.edge_snap, (EDGE_W, h));
    Some((r, sh))
}

/// The left edge's rect in `win` and its sliders' height (none: no room for it).
fn edge(win: Rect, strip: Rect) -> Option<(Rect, f32)> {
    // (above a strip that runs under it; the timeline clears it)
    let foot = if strip.h > 0.0 && strip.x < M + EDGE_W && strip.y > win.y + EDGE_TOP + SLIDER_MIN {
        strip.y - 12.0
    } else {
        win.bottom() - M
    };
    let room = foot - (win.y + EDGE_TOP);
    let sh = ((room - EDGE_FIXED) / 2.0).min(SLIDER_H);
    if sh < SLIDER_MIN {
        return None;
    }
    let r = Rect::new(win.x + M, win.y + EDGE_TOP, EDGE_W, EDGE_FIXED + 2.0 * sh);
    Some((r, sh))
}

/// The smallest a timeline sized by hand gets, and how near a window's edge a moved one (or
/// the brush bar) is pulled against it.
pub const STRIP_MIN_W: f32 = 760.0;
pub const STRIP_MIN_H: f32 = 160.0;
pub const SNAP: f32 = 40.0;

/// A panel moved by hand (`at`: x, y, w, h) in `win`: against the edges it's snapped to
/// (left, top, right, bottom), no smaller than `min`, never off the window.
pub fn placed(win: Rect, at: [f32; 4], snap: [bool; 4], min: (f32, f32)) -> Rect {
    let w = at[2].max(min.0).min(win.w - 2.0 * M).max(0.0);
    let h = at[3].max(min.1).min(win.h - top_clear() - M).max(0.0);
    let mut x = at[0];
    let mut y = at[1];
    if snap[0] {
        x = win.x + M;
    }
    if snap[2] {
        x = win.right() - M - w;
    }
    if snap[1] {
        y = win.y + top_clear();
    }
    if snap[3] {
        y = win.bottom() - M - h;
    }
    let x = x.clamp(win.x + M, (win.right() - M - w).max(win.x + M));
    let y = y.clamp(
        win.y + top_clear(),
        (win.bottom() - M - h).max(win.y + top_clear()),
    );
    Rect::new(x, y, w, h)
}

/// Let go at `r`: which of `win`'s edges it's near enough to snap to (left, top, right,
/// bottom).
pub fn snaps(win: Rect, r: Rect) -> [bool; 4] {
    [
        r.x - (win.x + M) <= SNAP,
        r.y - (win.y + top_clear()) <= SNAP,
        (win.right() - M) - r.right() <= SNAP,
        (win.bottom() - M) - r.bottom() <= SNAP,
    ]
}

/// The mode's strip in `win` (none: its height 0).
fn strip_of(win: Rect, s: &State) -> Rect {
    let reg = regions(win.w, win.h, s.workspace, &s.settings.layout);
    Rect::new(
        win.x + reg.strip.x,
        win.y + reg.strip.y,
        reg.strip.w,
        reg.strip.h,
    )
}

/// Where the zoom and Help row's top is, in `win` (above the mode's strip).
fn zoom_top(win: Rect, strip: Rect) -> f32 {
    // (above a strip along the window's foot; one moved up or aside leaves the corner free)
    let at_foot = strip.h > 0.0
        && strip.bottom() >= win.bottom() - M - 2.0
        && strip.right() >= win.right() - 200.0;
    let foot = if at_foot { strip.y } else { win.bottom() };
    foot - M - ZOOM_H
}

/// The part of `win` clear of the corners' controls: the left edge, the top clusters, the
/// zoom row and the mode's strip. Cards, pop-ups and the canvas's own labels go in here; a
/// fitted page too ([`fit_inset`]).
pub fn room(win: Rect, s: &State) -> Rect {
    let [l, t, r, b] = fit_inset(win, s);
    Rect::new(
        win.x + l,
        win.y + t,
        (win.w - l - r).max(0.0),
        (win.h - t - b).max(0.0),
    )
}

thread_local! {
    /// This pass's room (the canvas-first interface's; none in the classic one).
    static ROOM: std::cell::Cell<Option<Rect>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// Where the projects' tabs go (the last pass's gap between the top clusters).
    static TABS_ROOM: std::cell::Cell<Rect> = const { std::cell::Cell::new(Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }) };
}

/// Where the projects' tabs go in the canvas-first interface: between the top left corner
/// and the mode (none until the corners were drawn once).
pub fn tabs_room() -> Rect {
    TABS_ROOM.with(|c| c.get())
}

/// Whether the canvas-first interface is the one drawn this pass (its room is set).
pub fn active() -> bool {
    ROOM.with(|c| c.get().is_some())
}

/// Sets this pass's room (from the shell, each pass): none in the classic interface.
pub fn set_room(r: Option<Rect>) {
    ROOM.with(|c| c.set(r));
}

/// The part of `card` clear of the corners' controls (the card itself in the classic
/// interface, or if the room left is too small for a card).
pub fn clear_of(card: Rect) -> Rect {
    let Some(c) = ROOM.with(|c| c.get()) else {
        return card;
    };
    let (x, y) = (c.x.max(card.x), c.y.max(card.y));
    let (r, b) = (c.right().min(card.right()), c.bottom().min(card.bottom()));
    if r - x > 240.0 && b - y > 200.0 {
        Rect::new(x, y, r - x, b - y)
    } else {
        card
    }
}

/// What the corners take from each side of `win` (left, top, right, bottom).
pub fn fit_inset(win: Rect, s: &State) -> [f32; 4] {
    let strip = strip_of(win, s);
    let review = s.workspace == Workspace::Review;
    // (the brush bar down the left edge takes it; moved elsewhere, it floats)
    let left = if !review
        && edge_in(win, strip, &s.settings.layout).is_some_and(|(r, _)| r.x <= win.x + M + 1.0)
    {
        M + EDGE_W + 12.0
    } else {
        M
    };
    let top = M + TOP_H + 8.0;
    let bottom = win.bottom() - zoom_top(win, strip) + 8.0;
    [left, top, M, bottom]
}

const ADJUST: &str =
    "M4 21v-7 M4 10V3 M12 21v-9 M12 8V3 M20 21v-5 M20 12V3 M2 14h4 M10 8h4 M18 16h4";
const LAYERS: &str = "M12.8 2.4a2 2 0 0 0-1.6 0L2.6 6.3a1 1 0 0 0 0 1.8l8.6 3.9a2 2 0 0 0 1.6 0l8.6-3.9a1 1 0 0 0 0-1.8z M2 12.5l9.2 4.2a2 2 0 0 0 1.6 0l9.2-4.2 M2 17.5l9.2 4.2a2 2 0 0 0 1.6 0l9.2-4.2";
const BRUSHES: &str = "M18.4 3.6a2 2 0 0 1 2.9 2.9L13 14.8 10.2 12z M10.2 12c-2.4 0-4.2 1.6-4.2 4 0 1.3-.7 2.3-2.5 2.6 1.1 1.5 2.9 2.1 4.5 2.1 2.9 0 5-2 5-4.9";
const UNDO: &str = "M9 14L4 9l5-5 M4 9h10.5a5.5 5.5 0 0 1 0 11H11";
const REDO: &str = "M15 14l5-5-5-5 M20 9H9.5a5.5 5.5 0 0 0 0 11H13";
const CHEVRON: &str = "M6 9l6 6 6-6";
/// The workspace's icon (four panes).
const WORKSPACE_ICON: &str = "M3 3h7v7H3z M14 3h7v7h-7z M14 14h7v7h-7z M3 14h7v7H3z";

/// Where the regions go in the canvas-first interface: the canvas is the whole window; the
/// mode's strip floats over its foot (none in Draw).
pub fn regions(
    width: f32,
    height: f32,
    w: Workspace,
    l: &crate::settings::Layout,
) -> crate::shell::layout::Regions {
    let win = Rect::new(0.0, 0.0, width, height);
    let sh = match w {
        Workspace::Draw => 0.0,
        _ if !l.bottom => 0.0,
        w if w.has_timeline() => crate::shell::layout::strip_height(w).min(height * 0.4),
        w => crate::shell::layout::strip_height(w),
    };
    // (the timeline clears the left edge; the other strips run edge to edge)
    let left = if w.has_timeline() {
        M + EDGE_W + 16.0
    } else {
        M
    };
    let strip = if sh > 0.0 {
        match l.strip_at.filter(|_| w.has_timeline()) {
            // (moved and sized by hand: there, against the edges it's snapped to, 12-21)
            Some(at) => placed(win, at, l.strip_snap, (STRIP_MIN_W, STRIP_MIN_H)),
            None => Rect::new(left, height - M - sh, (width - left - M).max(0.0), sh),
        }
    } else {
        Rect::new(0.0, height, width, 0.0)
    };
    crate::shell::layout::Regions {
        header: Rect::new(0.0, 0.0, width, 0.0),
        tools: None,
        canvas: win,
        panel: Rect::new(width, 0.0, 0.0, height),
        strip,
    }
}

/// Draws with `build` over the canvas and its cards (as menus are), or, while a window over
/// the whole app is up (a modal's dimmed backdrop, the update), under it: dimmed with the
/// rest of the app and out of the pointer's reach.
fn layer<'a>(f: &mut Frame<'a>, on_top: bool, build: impl FnOnce(&mut Frame<'a>)) {
    if on_top {
        f.overlay(build);
    } else {
        build(f);
    }
}

thread_local! {
    /// What the corners blocked this pass and the last (their clusters, the Tools card):
    /// a press on another window over them isn't theirs.
    static OWN: std::cell::RefCell<(Vec<Rect>, Vec<Rect>)> =
        const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
}

/// How long a card takes to slide in, and out.
const SLIDE_IN_MS: f32 = 280.0;
const SLIDE_OUT_MS: f32 = 200.0;
/// How far it comes from: in from the right, past the window's edge.
const SLIDE_DX: f32 = 520.0;

/// Where a card's drawing starts in the overlay (for [`slide_in`]).
pub(crate) fn slide_start(f: &mut Frame) -> usize {
    let mut at = 0;
    f.overlay(|f| at = f.here());
    at
}

/// The card drawn since `start` slides in from the right and fades in, eased (quick, then
/// settling), from the pass it opened (Reduce motion: at once).
pub(crate) fn slide_in(f: &mut Frame, start: usize, reduce: bool) {
    let now = std::time::Instant::now();
    // (when the card opened, as the cards keep it: not when it was last drawn, since the
    // app draws only when something changes)
    let Some(opened) = cards::opened_at() else {
        return;
    };
    // (the interface's own checks look at the card where it rests)
    if reduce || cfg!(test) {
        return;
    }
    let t = (now.duration_since(opened).as_secs_f32() * 1000.0 / SLIDE_IN_MS).clamp(0.0, 1.0);
    if t >= 1.0 {
        return;
    }
    let k = 1.0 - (1.0 - t).powi(3);
    f.overlay(|f| {
        f.shift_from(start, (1.0 - k) * SLIDE_DX, 0.0);
        f.fade_from(start, k.min(1.0));
    });
    f.again_at(now + std::time::Duration::from_millis(16));
}

/// A card put away is still sliding out (Reduce motion: never).
pub(crate) fn sliding_out(reduce: bool) -> bool {
    !reduce
        && !cfg!(test)
        && cards::closing()
            .is_some_and(|(_, at)| at.elapsed().as_secs_f32() * 1000.0 < SLIDE_OUT_MS)
}

/// The card drawn since `start`, put away, slides out to the right and fades.
pub(crate) fn slide_out(f: &mut Frame, start: usize) {
    let Some((_, at)) = cards::closing() else {
        return;
    };
    let now = std::time::Instant::now();
    let t = (now.duration_since(at).as_secs_f32() * 1000.0 / SLIDE_OUT_MS).clamp(0.0, 1.0);
    let k = t * t * t;
    f.overlay(|f| {
        f.shift_from(start, k * SLIDE_DX, 0.0);
        f.fade_from(start, 1.0 - k);
    });
    f.again_at(now + std::time::Duration::from_millis(16));
}

/// `r` is the corners': the pointer there is theirs (blocked, and kept as their own).
pub(crate) fn own(f: &mut Frame, r: Rect) {
    f.block(r);
    OWN.with(|o| o.borrow_mut().0.push(r));
}

/// Whether something else drawn over everything at the last pass is over the corners:
/// a window over the whole app (a modal's backdrop), or a window, card or menu under the
/// pointer. The corners then go beneath it and take no press this pass.
fn under_something(f: &Frame, win: Rect) -> bool {
    let p = f.pointer();
    OWN.with(|o| {
        let mut o = o.borrow_mut();
        // (last pass's own; this pass's starts empty)
        o.1 = std::mem::take(&mut o.0);
        f.blocks_last_pass()
            .iter()
            .filter(|b| !o.1.iter().any(|m| m == *b))
            .any(|b| {
                b.contains(p.x, p.y)
                    || (b.x <= win.x + 0.5
                        && b.y <= win.y + 0.5
                        && b.right() >= win.right() - 0.5
                        && b.bottom() >= win.bottom() - 0.5)
            })
    })
}

thread_local! {
    /// The project's note last shown, when it showed, and whether it was put away.
    static NOTE: std::cell::RefCell<(String, Option<std::time::Instant>, bool)> =
        const { std::cell::RefCell::new((String::new(), None, false)) };
}

/// How long the project's note shows.
const NOTE_SECS: u64 = 8;

/// The project's note (what an action said: a file that didn't save, a layer to pick
/// first): a pill under the top middle for a while, as the classic header's line shows it.
/// The canvas-first interface showed it only as the project button's tooltip, so many
/// actions looked as if they did nothing.
fn note_pill(f: &mut Frame, win: Rect, s: &State) {
    let note = s.project.note.trim().to_string();
    let now = std::time::Instant::now();
    let shown = NOTE.with(|n| {
        let mut n = n.borrow_mut();
        if n.0 != note {
            *n = (note.clone(), (!note.is_empty()).then_some(now), false);
        }
        match n.1 {
            Some(at) if !n.2 && now.duration_since(at).as_secs() < NOTE_SECS => Some(at),
            _ => None,
        }
    });
    let Some(at) = shown else {
        return;
    };
    f.again_at(at + std::time::Duration::from_secs(NOTE_SECS));
    let t = f.theme();
    let l = f.lay_out(
        &note,
        &Style::body(13.0, t.ink).weight(600),
        Some((win.w * 0.5).clamp(240.0, 760.0)),
    );
    let (w, h) = (l.width + 28.0 + 28.0, l.height + 16.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + top_clear() + 4.0, w, h);
    let mut close = false;
    f.overlay(|f| {
        own(f, r);
        f.put(
            Quad::rect(r.x, r.y + 2.0, r.w, r.h, t.shadow(0.12))
                .radius(14.0)
                .shadow(8.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(14.0)
                .border(1.0, t.line),
        );
        f.put_text(&l, r.x + 14.0, r.y + 8.0);
        let x = Rect::new(r.right() - 26.0, r.y + (h - 20.0) / 2.0, 20.0, 20.0);
        let res = f.interact(id("corners/note/close"), x);
        // (the icon set's ×, not the text character, #1158)
        if res.hovered {
            f.put(Quad::rect(x.x, x.y, x.w, x.h, alpha(t.ink, 0.1)).radius(x.w / 2.0));
        }
        f.icon(
            crate::shell::kit::CLOSE_ICON,
            x.x + 4.0,
            x.y + 4.0,
            12.0,
            t.muted,
        );
        if res.clicked {
            close = true;
        }
        if res.hovered {
            f.tooltip(id("corners/note/close"), "Close", x);
        }
    });
    if close {
        NOTE.with(|n| n.borrow_mut().2 = true);
    }
}

/// What a selection bar's pills do (#1137): its label, and the action (or the tool).
pub const SELECTION_BAR: [(&str, &str); 8] = [
    ("Deselect", "Deselect"),
    ("Invert", "Invert selection"),
    ("Copy", "Copy"),
    ("Cut", "Cut"),
    ("Fill", "Fill selection"),
    ("Clear", "Clear"),
    ("Feather", "Feather selection"),
    ("Transform", "Transform"),
];

/// While there is a selection, a small bar under the Select button with what's done to
/// it: Deselect first (Ctrl+D), Invert, Copy, Cut, Fill, Clear, Feather, Transform (#1137).
fn selection_bar(f: &mut Frame, s: &mut State, win: Rect, on_top: bool, x: f32, y: f32) {
    if s.tooling.outline.is_empty() || s.tool == Tool::Transform || s.tooling.transform.is_some() {
        return;
    }
    let widths: Vec<f32> = SELECTION_BAR
        .iter()
        .map(|(label, _)| crate::shell::kit::pill_width(f, label) - 12.0)
        .collect();
    let h = 36.0;
    let w = widths.iter().sum::<f32>() + PAD * 2.0 + 2.0 * (widths.len() - 1) as f32;
    // (under the Select button; slid left to stay inside a narrow window)
    let bx = (x - PAD).min(win.right() - M - w).max(win.x + M);
    let bar = Rect::new(bx, y, w, h + PAD * 2.0);
    let mut picked = None;
    layer(f, on_top, |f| {
        cluster(f, bar, 16.0);
        f.name_rect("corners/selection-bar", bar);
        let mut px = bar.x + PAD;
        for (k, (label, _)) in SELECTION_BAR.iter().enumerate() {
            let r = Rect::new(px, bar.y + PAD, widths[k], h);
            let kind = if k == 0 {
                krayumi_ui::ui::Kind::Secondary
            } else {
                krayumi_ui::ui::Kind::Ghost
            };
            if crate::shell::kit::pill(f, &format!("corners/sel/{label}"), r, label, kind, true) {
                picked = Some(k);
            }
            if k == 0 {
                f.tooltip(id("corners/sel/Deselect"), "Deselect (Ctrl+D)", r);
            }
            px += widths[k] + 2.0;
        }
    });
    if let Some(k) = picked {
        let action = SELECTION_BAR[k].1;
        if action == "Transform" {
            s.tool = Tool::Transform;
            s.tooling.memo.transform_asked = true;
        }
        s.actions.push(Action::Other(action.into()));
    }
}

/// While a transform is under way, Done and Cancel under the Select and Transform buttons:
/// no Enter or Escape needed (#1163, by pen or touch alone).
pub const TRANSFORM_BAR: [(&str, &str); 2] = [
    ("Done", "Transform: commit"),
    ("Cancel", "Transform: cancel"),
];

fn transform_bar(f: &mut Frame, s: &mut State, win: Rect, on_top: bool, x: f32, y: f32) {
    if s.tooling.transform.is_none() {
        return;
    }
    let widths: Vec<f32> = TRANSFORM_BAR
        .iter()
        .map(|(label, _)| crate::shell::kit::pill_width(f, label) - 4.0)
        .collect();
    let h = 36.0;
    let w = widths.iter().sum::<f32>() + PAD * 2.0 + 4.0;
    let bx = (x - PAD).min(win.right() - M - w).max(win.x + M);
    let bar = Rect::new(bx, y, w, h + PAD * 2.0);
    let mut picked = None;
    layer(f, on_top, |f| {
        cluster(f, bar, 16.0);
        f.name_rect("corners/transform-bar", bar);
        let mut px = bar.x + PAD;
        for (k, (label, _)) in TRANSFORM_BAR.iter().enumerate() {
            let r = Rect::new(px, bar.y + PAD, widths[k], h);
            let kind = if k == 0 {
                krayumi_ui::ui::Kind::Primary
            } else {
                krayumi_ui::ui::Kind::Ghost
            };
            if crate::shell::kit::pill(f, &format!("corners/xf/{label}"), r, label, kind, true) {
                picked = Some(k);
            }
            px += widths[k] + 4.0;
        }
    });
    if let Some(k) = picked {
        s.actions.push(Action::Other(TRANSFORM_BAR[k].1.into()));
    }
}

/// A cluster's frosted card.
fn cluster(f: &mut Frame, r: Rect, radius: f32) {
    let t = f.theme();
    own(f, r);
    f.put(
        Quad::rect(r.x, r.y + 1.0, r.w, r.h, t.shadow(0.10))
            .radius(radius)
            .shadow(3.0),
    );
    // (level 1: under the cards, over round the canvas, #1153)
    f.panel(
        r,
        radius,
        alpha(t.surface(1), 0.96),
        Some((1.0, alpha(t.ink, 0.06))),
    );
}

/// An icon button; `on`: drawn dark (its card or mode is open). Whether it was pressed.
fn icon(
    f: &mut Frame,
    name: &str,
    r: Rect,
    path: &str,
    tip: &str,
    on: bool,
    enabled: bool,
) -> bool {
    let t = f.theme();
    let wid = id(name);
    let res = f.interact(wid, r);
    f.describe(name, krayumi_ui::a11y::Role::Button, tip);
    // (lit or not, for screen readers and the one-highlight check, #1118)
    if let Some(n) = f.node(wid) {
        n.selected = Some(on);
    }
    let (bg, fg) = if on {
        (t.ink, t.on_ink)
    } else if res.hovered || res.held {
        (alpha(t.ink, 0.08), t.ink)
    } else {
        ([0.0; 4], if enabled { t.ink } else { alpha(t.ink, 0.35) })
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(12.0));
    let k = 20.0;
    f.icon(path, r.x + (r.w - k) / 2.0, r.y + (r.h - k) / 2.0, k, fg);
    if res.hovered {
        f.tooltip(wid, tip, r);
    }
    enabled && res.clicked
}

/// A card of the side panel's (Brushes, Colour, Layer): shown floating under the top right
/// corner, or put away.
fn toggle_card(s: &mut State, tab: &str, x: f32, y: f32) {
    if panel::floated(s).iter().any(|t| t == tab) {
        panel::dock_tab(s, tab);
    } else {
        let (x, y) = free_spot(s, x, y);
        panel::float_tab(s, tab, x, y);
    }
}

/// Where a card opened at (`x`, `y`) goes: there, or left of the cards already open there
/// (never one on top of another), or there after all where no room is left.
fn free_spot(s: &State, x: f32, y: f32) -> (f32, f32) {
    let mut at = x;
    for _ in 0..8 {
        let Some(c) = s.panel.cards_shown.iter().find(|c| {
            c.x < at + panel::CARD_W && c.right() > at && c.y < y + 120.0 && c.bottom() > y
        }) else {
            return (at, y);
        };
        at = c.x - 12.0 - panel::CARD_W;
        if at < M {
            break;
        }
    }
    (x, y)
}

/// A card shown under the top right corner (Help's Show me): Brushes, Colour and Layer
/// are the corner's own cards; another tab floats as the side panel's card.
pub fn show_card(s: &mut State, tab: &str, win: Rect) {
    if let Some(c) = cards::of_tab(tab) {
        cards::show(c);
        return;
    }
    if !panel::floated(s).iter().any(|t| t == tab) {
        let x = (win.right() - M - panel::CARD_W).max(win.x + M);
        panel::float_tab(s, tab, x, M + B + PAD * 2.0 + 16.0);
    }
}

fn card_open(_s: &State, tab: &str) -> bool {
    cards::of_tab(tab).is_some_and(|c| cards::open() == Some(c))
}

/// The logo's side in pixels (sharp at twice the button's size).
const LOGO_SIDE: u32 = 128;

/// The app's logo (straight RGBA8, [`LOGO_SIDE`] square), read once.
fn logo() -> Option<&'static [u8]> {
    static LOGO: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        let img = image::load_from_memory(include_bytes!("../../packaging/icons/icon-128.png"))
            .ok()?
            .to_rgba8();
        (img.dimensions() == (LOGO_SIDE, LOGO_SIDE)).then(|| img.into_raw())
    })
    .as_deref()
}

/// The corners, over the canvas (after it and its cards, before the windows).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    s.header.title = s.project.name.clone();
    s.header.subtitle = s.project.subtitle(&s.cut_name);
    let t = f.theme();
    let review = s.workspace == Workspace::Review;
    // (under a modal window or the update's: drawn beneath it, dimmed, taking no presses)
    // (under another window, card or menu that's over the pointer: beneath it, so the
    // press is that window's alone)
    let on_top = !under_something(f, win) && !crate::shell::update_ui::showing(s);

    // (the pop-ups the classic header's buttons anchor, Export and Live collaboration: under
    // the top right corner, where Export was)
    let anchor = Rect::new(win.right() - M - 1.0, win.y + M, 1.0, TOP_H);
    s.header.layout.export = anchor;
    s.header.layout.together = anchor;

    // ---- top left: start page, project, Adjust, Select, Transform ----
    let name = if s.project.name.trim().is_empty() {
        "Untitled".to_string()
    } else {
        s.project.name.clone()
    };
    let label = Style::body(15.0, t.ink).weight(600);
    let nl = f.lay_out(&name, &label, Some(260.0));
    let pw = nl.width.min(260.0) + 8.0 + 16.0 + 18.0;
    let tools_w = if review { 0.0 } else { 1.0 + 8.0 + 3.0 * B };
    let tl = Rect::new(M, M, PAD * 2.0 + B + 4.0 + pw + tools_w, B + PAD * 2.0);
    let mut sel_at = None;
    layer(f, on_top, |f| {
        cluster(f, tl, 16.0);
        let mut x = tl.x + PAD;
        let y = tl.y + PAD;
        // the start page (the coral mark)
        let mark = Rect::new(x, y, B, B);
        let res = f.interact(id("corners/start"), mark);
        f.describe(
            "corners/start",
            krayumi_ui::a11y::Role::Button,
            "Start page",
        );
        // the app's logo (the design's: it is the start page's button)
        if res.hovered || res.held {
            f.put(Quad::rect(mark.x, mark.y, B, B, alpha(t.ink, 0.08)).radius(12.0));
        }
        match logo() {
            Some(px) => f.picture_kept(
                "corners/logo",
                LOGO_SIDE,
                LOGO_SIDE,
                px,
                Rect::new(mark.x + 1.0, mark.y + 1.0, B - 2.0, B - 2.0),
            ),
            None => {
                f.put(Quad::rect(mark.x, mark.y, B, B, t.coral).radius(12.0));
                f.icon(
                    header::PENCIL,
                    mark.x + 10.0,
                    mark.y + 10.0,
                    20.0,
                    t.on_coral,
                );
            }
        }
        if res.hovered {
            f.tooltip(id("corners/start"), "Start page", mark);
        }
        if res.clicked {
            s.home.show_from_studio();
        }
        x += B + 4.0;
        // the project menu
        let pr = Rect::new(x, y, pw, B);
        let res = f.interact(id("corners/project"), pr);
        f.describe(
            "corners/project",
            krayumi_ui::a11y::Role::Button,
            "Project menu",
        );
        let open = f.is_open(PROJECT_MENU);
        let (bg, fg) = if open {
            (t.ink, t.on_ink)
        } else if res.hovered || res.held {
            (alpha(t.ink, 0.08), t.ink)
        } else {
            ([0.0; 4], t.ink)
        };
        f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, bg).radius(12.0));
        let nl = f.lay_out(&name, &Style::body(15.0, fg).weight(600), Some(260.0));
        f.put_text(&nl, pr.x + 10.0, pr.y + (B - nl.height) / 2.0);
        f.icon(CHEVRON, pr.right() - 24.0, pr.y + 12.0, 16.0, fg);
        if res.hovered {
            f.tooltip(id("corners/project"), &s.header.subtitle.clone(), pr);
        }
        // (pressed again: put away, #1110)
        if res.clicked {
            f.toggle_popover(PROJECT_MENU, pr);
        }
        x += pw;
        if !review {
            x += 4.0;
            f.put(Quad::rect(x, y + 8.0, 1.0, B - 16.0, t.line));
            x += 5.0;
            let adjusting = s.adjust.is_some();
            // (one highlight at a time, #1118, #1168: an adjustment's settings open while a
            // card of the top right is (an adjustment layer added from the Layers card)
            // leave that card's button the lit one; its own list open, Adjust is lit)
            let adjust_on = f.is_open(crate::shell::adjust_list::LIST)
                || (adjusting && cards::open().is_none());
            // (the Adjust panel opens under this button, #1138)
            f.set_value(ADJUST_AT_X, x);
            f.set_value(ADJUST_AT_Y, tl.bottom());
            if icon(
                f,
                "corners/adjust",
                Rect::new(x, y, B, B),
                ADJUST,
                if adjusting {
                    "Adjustments: press again to apply (Esc cancels)"
                } else {
                    "Adjustments (Ctrl+U)"
                },
                adjust_on,
                true,
            ) {
                // (open: pressed again, it's applied and closes, as a tap on the canvas; else
                // the Adjustments list, #1149)
                if adjusting {
                    s.actions
                        .push(Action::Other(crate::shell::engine::adjust::APPLY.into()));
                } else {
                    crate::shell::adjust_list::toggle(f, Rect::new(x, y, B, B));
                }
            }
            x += B;
            let sel = s.tool == Tool::Select;
            let selected = !s.tooling.outline.is_empty();
            sel_at = Some(x);
            if icon(
                f,
                "corners/select",
                Rect::new(x, y, B, B),
                tool_info(Tool::Select).2,
                if sel && selected {
                    "Select (M) · press again to deselect"
                } else {
                    "Select (M)"
                },
                sel,
                true,
            ) {
                // (pressed again with a selection: it's let go of, #1137)
                if sel && selected {
                    s.actions.push(Action::Other("Deselect".into()));
                } else {
                    s.tool = Tool::Select;
                }
            }
            x += B;
            let tr = s.tool == Tool::Transform;
            if icon(
                f,
                "corners/transform",
                Rect::new(x, y, B, B),
                tool_info(Tool::Transform).2,
                "Transform (V)",
                tr,
                true,
            ) {
                s.tool = Tool::Transform;
            }
        }
    });
    if let Some(x) = sel_at {
        selection_bar(f, s, win, on_top, x, tl.bottom() + 8.0);
        transform_bar(f, s, win, on_top, x, tl.bottom() + 8.0);
    }

    // ---- top centre: the mode chip, Simple | Studio ----
    let mode_name = s
        .settings
        .workspaces
        .iter()
        .find(|w| w.id == s.settings.workspace)
        .map_or_else(|| s.workspace.name().to_string(), |w| w.name.clone());
    let ml = f.lay_out(
        &mode_name,
        &Style::body(14.0, t.ink).weight(600),
        Some(200.0),
    );
    let _ = ml;
    // (the workspace as an icon by the project, on the left; Simple | Studio as icons on the
    // right, before the tools)
    let chip = Rect::new(tl.right() + 12.0, M, B, B);
    let sw = crate::shell::mode::icon_switch_width();
    let tools_w = if review { 0.0 } else { TOOLBAR_W + 12.0 };
    let sr = Rect::new(win.right() - M - tools_w - sw, M, sw, B);
    // your level (XP, S17-T22) left of Simple | Studio, and a greyscale project's badge
    // left of that (the classic header had both; canvas first shows them here)
    let xp_w = if s.settings.show_xp {
        crate::shell::xp_ui::BAR_W + 8.0
    } else {
        0.0
    };
    let xr = Rect::new(
        sr.x - if xp_w > 0.0 { 12.0 + xp_w } else { 0.0 },
        M,
        xp_w,
        B,
    );
    let grey_text = s.grey.on.then(|| {
        f.lay_out(
            header::GREY_BADGE,
            &Style::body(12.0, t.ink).weight(700),
            None,
        )
    });
    let gw = grey_text.as_ref().map_or(0.0, |l| l.width + 24.0);
    let gr = Rect::new(xr.x - if gw > 0.0 { 12.0 + gw } else { 0.0 }, M, gw, B);
    // drawing together: who's here, while in a session (a click opens Live collaboration)
    let together_text = s.together.info.as_ref().map(|i| {
        f.lay_out(
            &format!("Together · {}", i.members.len()),
            &Style::body(12.0, t.ink).weight(700),
            None,
        )
    });
    let tw = together_text.as_ref().map_or(0.0, |l| l.width + 24.0);
    let gr_tog = Rect::new(gr.x - if tw > 0.0 { 12.0 + tw } else { 0.0 }, M, tw, B);
    // (the projects' tabs, once two are open: between the workspace and what's at the
    // top right of the middle, never under either)
    let right_of_tabs = gr_tog.x;
    let gap_x = chip.right() + 12.0;
    let tab_h = crate::shell::tabs_ui::STRIP_H - 8.0;
    TABS_ROOM.with(|c| {
        c.set(Rect::new(
            gap_x,
            tl.y + (tl.h - tab_h) / 2.0,
            (right_of_tabs - 12.0 - gap_x).max(0.0),
            win.h,
        ))
    });
    let mut open_mode = None;
    layer(f, on_top, |f| {
        cluster(f, chip, B / 2.0);
        let res = f.interact(id("corners/mode"), chip);
        f.describe(
            "corners/mode",
            krayumi_ui::a11y::Role::Button,
            &format!("Mode: {mode_name}"),
        );
        let open = f.is_open(MODE_MENU);
        let (bg, fg) = if open {
            (t.ink, t.on_ink)
        } else if res.hovered {
            (alpha(t.ink, 0.08), t.ink)
        } else {
            ([0.0; 4], t.ink)
        };
        f.put(Quad::rect(chip.x, chip.y, chip.w, chip.h, bg).radius(B / 2.0));
        f.icon(
            WORKSPACE_ICON,
            chip.x + (B - 20.0) / 2.0,
            chip.y + (B - 20.0) / 2.0,
            20.0,
            fg,
        );
        if res.hovered && !open {
            f.tooltip(id("corners/mode"), &format!("Workspace: {mode_name}"), chip);
        }
        if res.clicked && !open {
            open_mode = Some((chip.x, chip.bottom() + 6.0));
        }
        cluster(f, sr, B / 2.0);
        crate::shell::mode::icon_switch(f, sr, s);
        if xr.w > 0.0 {
            cluster(f, xr, B / 2.0);
            crate::shell::xp_ui::bar(
                f,
                Rect::new(xr.x + 4.0, xr.y, crate::shell::xp_ui::BAR_W, B),
                s,
            );
        }
        if let Some(l) = &grey_text {
            // a greyscale project: you paint in values; a click opens Project settings
            // (Start colouring)
            cluster(f, gr, B / 2.0);
            let res = f.interact(id("corners/greyscale"), gr);
            f.describe(
                "corners/greyscale",
                krayumi_ui::a11y::Role::Button,
                "Greyscale project: open Project settings",
            );
            if res.hovered {
                f.put(Quad::rect(gr.x, gr.y, gr.w, gr.h, alpha(t.ink, 0.08)).radius(B / 2.0));
                f.tooltip(
                    id("corners/greyscale"),
                    "Greyscale project: you paint in values. Click for Project settings (Start colouring).",
                    gr,
                );
            }
            f.put_text(l, gr.x + 12.0, gr.y + (B - l.height) / 2.0);
            if res.clicked {
                crate::shell::dialogs::open_project_settings(s);
            }
        }
        if let Some(l) = &together_text {
            let r = gr_tog;
            cluster(f, r, B / 2.0);
            let res = f.interact(id("corners/together"), r);
            f.describe(
                "corners/together",
                krayumi_ui::a11y::Role::Button,
                "Live collaboration: open Live collaboration",
            );
            f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.lilac, 0.5)).radius(B / 2.0));
            if res.hovered {
                f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.08)).radius(B / 2.0));
            }
            f.put_text(l, r.x + 12.0, r.y + (B - l.height) / 2.0);
            if res.clicked {
                s.actions.push(Action::Other("Live collaboration".into()));
            }
        }
    });
    if let Some((x, y)) = open_mode {
        f.open(MODE_MENU, x, y);
    }

    // ---- top right: Tools, Brushes, Eraser, Layers, the colour ----
    if !review {
        let tr = Rect::new(win.right() - M - TOOLBAR_W, M, TOOLBAR_W, B + PAD * 2.0);
        // (Tools in a place of its own, apart from the quick tools: its own icon, lit only
        // while its card is open, so a tool never shows twice, #1120)
        let tools_r = Rect::new(tr.x, tr.y, PAD * 2.0 + B, tr.h);
        let quick = Rect::new(
            tools_r.right() + TOOLS_GAP,
            tr.y,
            tr.right() - tools_r.right() - TOOLS_GAP,
            tr.h,
        );
        let mut open_tools = None;
        layer(f, on_top, |f| {
            cluster(f, tools_r, 16.0);
            cluster(f, quick, 16.0);
            let open = cards::open() == Some(Card::Tools);
            // (one highlight in the group, #1118: the open card's button, else the tool's)
            let card_shown = cards::open().is_some();
            if icon(
                f,
                "corners/tools",
                Rect::new(tools_r.x + PAD, tools_r.y + PAD, B, B),
                TOOLS_ICON,
                "Tools: every tool",
                open,
                true,
            ) {
                open_tools = Some(!open);
            }
            let mut x = quick.x + PAD;
            let y = quick.y + PAD;
            // (the brush: a tap picks it, a tap while it's picked shows its card)
            // (one card for both: the Brushes with the Brush in hand, the Erasers with the
            // Eraser; the button of the tool in hand is the one lit)
            let er = s.tool == Tool::Eraser;
            let brushes_open = card_open(s, "Brushes");
            let on = (brushes_open && !er) || (!card_shown && s.tool == Tool::Brush);
            if icon(
                f,
                "corners/brushes",
                Rect::new(x, y, B, B),
                BRUSHES,
                "Brush (B) · again: Brushes",
                on,
                true,
            ) {
                if s.tool == Tool::Brush {
                    cards::toggle(Card::Brushes);
                } else {
                    s.tool = Tool::Brush;
                    cards::forget_tapped_away();
                }
            }
            x += B;
            if icon(
                f,
                "corners/eraser",
                Rect::new(x, y, B, B),
                tool_info(Tool::Eraser).2,
                "Eraser (E) · again: Erasers",
                er && (brushes_open || !card_shown),
                true,
            ) {
                // (a tap picks it; a tap while it's picked shows its own menu of erasers)
                if er {
                    cards::toggle(Card::Brushes);
                } else {
                    s.tool = Tool::Eraser;
                    cards::forget_tapped_away();
                }
            }
            x += B;
            let on = card_open(s, "Layer");
            if icon(
                f,
                "corners/layers",
                Rect::new(x, y, B, B),
                LAYERS,
                "Layers",
                on,
                true,
            ) {
                cards::toggle(Card::Layers);
            }
            x += B;
            // the colour: its swatch
            let cr = Rect::new(x, y, B, B);
            let res = f.interact(id("corners/colour"), cr);
            f.describe("corners/colour", krayumi_ui::a11y::Role::Button, "Colour");
            // (Simple mode: the colour opens the Layers card, whose own button shows it's
            // open: one highlight, #1118)
            let on = !crate::shell::mode::simple(&s.settings) && card_open(s, "Colour");
            if let Some(n) = f.node(id("corners/colour")) {
                n.selected = Some(on);
            }
            // (a ring, round as the swatch, never a box, #1119)
            if on {
                f.put(
                    Quad::rect(cr.x + 1.0, cr.y + 1.0, B - 2.0, B - 2.0, [0.0; 4])
                        .radius((B - 2.0) / 2.0)
                        .border(2.5, t.ink),
                );
            } else if res.hovered {
                f.put(Quad::rect(cr.x, cr.y, B, B, alpha(t.ink, 0.08)).radius(B / 2.0));
            }
            let c = s.colour;
            f.put(
                Quad::rect(cr.x + 6.0, cr.y + 6.0, 28.0, 28.0, [c[0], c[1], c[2], 1.0])
                    .radius(14.0)
                    .border(2.0, t.card),
            );
            // (a ring round it: a colour near the card's own still shows, dark theme too)
            f.put(
                Quad::rect(cr.x + 5.0, cr.y + 5.0, 30.0, 30.0, [0.0; 4])
                    .radius(15.0)
                    .border(1.5, alpha(t.ink, 0.45)),
            );
            if res.hovered {
                f.tooltip(id("corners/colour"), "Colour", cr);
            }
            if res.clicked {
                // (Simple mode: the colour is over the layers, in the Layers card)
                if crate::shell::mode::simple(&s.settings) {
                    cards::toggle(Card::Layers);
                } else {
                    cards::toggle(Card::Colour);
                }
            }
        });
        if open_tools.is_some() {
            // (as the other cards': a tap on its button that just put it away only closes it)
            cards::toggle(Card::Tools);
        }
        // the Brushes, Colour and Layers cards
        let room_bottom = room(win, s).bottom();
        cards::build(f, win, tr.right(), tr.bottom() + 16.0, room_bottom, s);
        let at = Rect::new(
            tr.right() - TOOLS_CARD_W,
            tr.bottom() + 16.0,
            TOOLS_CARD_W,
            0.0,
        );
        if cards::open() == Some(Card::Tools) {
            tools_card(f, at, s);
        } else if cards::closing().is_some_and(|(c, _)| c == Card::Tools)
            && sliding_out(s.settings.reduce_motion)
        {
            // (put away a moment ago: it slides out, out of the pointer's reach)
            let start = slide_start(f);
            f.reach_only_in(Rect::default(), |f| tools_card(f, at, s));
            slide_out(f, start);
        }

        // ---- left edge: size, eyedropper, opacity, undo, redo ----
        // (shorter sliders in a short window; above a strip that runs under it)
        let strip = strip_of(win, s);
        if let Some((er, slider_h)) = edge_in(win, strip, &s.settings.layout) {
            layer(f, on_top, |f| {
                cluster(f, er, EDGE_W / 2.0);
                bar_move_and_size(f, win, er, slider_h, s);
                let cxe = er.x + EDGE_W / 2.0;
                let mut y = er.y + 12.0;
                // size: log2 of the brush's own size
                let lo = br::SIZE_MIN.log2();
                let hi = s.settings.max_brush_size.log2();
                let v = br::slider_of(s);
                if let Some(nv) = vslider(
                    f,
                    "corners/size",
                    Rect::new(cxe - 13.0, y, 26.0, slider_h),
                    (v - lo) / (hi - lo).max(0.01),
                ) {
                    br::set_from_slider(s, lo + nv * (hi - lo));
                }
                f.describe("corners/size", krayumi_ui::a11y::Role::Slider, "Brush size");
                y += slider_h + 4.0;
                small(f, &br::size_text(s.brush_px()), cxe, y);
                y += 22.0;
                let pick = s.tool == Tool::Eyedropper;
                if icon(
                    f,
                    "corners/eyedropper",
                    Rect::new(cxe - 18.0, y, 36.0, 36.0),
                    tool_info(Tool::Eyedropper).2,
                    "Eyedropper (I)",
                    pick,
                    true,
                ) {
                    s.tool = Tool::Eyedropper;
                }
                y += 36.0 + 10.0;
                let lo = br::OPACITY_MIN * 100.0;
                let op = s.panel.opacity;
                if let Some(nv) = vslider(
                    f,
                    "corners/opacity",
                    Rect::new(cxe - 13.0, y, 26.0, slider_h),
                    (op - lo) / (100.0 - lo),
                ) {
                    s.panel.opacity = (lo + nv * (100.0 - lo)).round().clamp(lo, 100.0);
                }
                f.describe("corners/opacity", krayumi_ui::a11y::Role::Slider, "Opacity");
                y += slider_h + 4.0;
                small(f, &format!("{}%", s.panel.opacity.round()), cxe, y);
                y += 22.0 + 6.0;
                f.put(Quad::rect(cxe - 14.0, y, 28.0, 1.0, t.line));
                y += 8.0;
                if icon(
                    f,
                    "corners/undo",
                    Rect::new(cxe - 18.0, y, 36.0, 36.0),
                    UNDO,
                    "Undo (Ctrl+Z)",
                    false,
                    s.can_undo,
                ) {
                    s.actions.push(Action::Undo);
                }
                y += 36.0;
                if icon(
                    f,
                    "corners/redo",
                    Rect::new(cxe - 18.0, y, 36.0, 36.0),
                    REDO,
                    "Redo (Ctrl+Shift+Z)",
                    false,
                    s.can_redo,
                ) {
                    s.actions.push(Action::Redo);
                }
                // no keyboard (#1163): an on-screen Shift under them, for straight lines,
                // even shapes and 15° turns
                if s.settings.no_keyboard {
                    // (under the edge's controls; beside them where the room or a strip
                    // below has no space for it)
                    let foot = if strip.h > 0.0 { strip.y } else { win.bottom() } - M;
                    let sr = if er.bottom() + 10.0 + EDGE_W <= foot {
                        Rect::new(er.x, er.bottom() + 10.0, EDGE_W, EDGE_W)
                    } else {
                        Rect::new(er.right() + 10.0, er.bottom() - EDGE_W, EDGE_W, EDGE_W)
                    };
                    cluster(f, sr, EDGE_W / 2.0);
                    let b = Rect::new(
                        sr.x + (EDGE_W - 36.0) / 2.0,
                        sr.y + (EDGE_W - 36.0) / 2.0,
                        36.0,
                        36.0,
                    );
                    let (on, locked) = (s.tooling.touch_shift, s.tooling.touch_shift_locked);
                    if icon(
                        f,
                        SHIFT_BUTTON,
                        b,
                        SHIFT_ICON,
                        if locked {
                            "Shift, kept on: tap to let go"
                        } else if on {
                            "Shift for the next stroke: tap again to keep it on"
                        } else {
                            "Shift: straight lines, even shapes, 15° turns"
                        },
                        on,
                        true,
                    ) {
                        (s.tooling.touch_shift, s.tooling.touch_shift_locked) = match (on, locked) {
                            (false, _) => (true, false),
                            (true, false) => (true, true),
                            (true, true) => (false, false),
                        };
                    }
                    if locked {
                        f.put(
                            Quad::rect(b.right() - 9.0, b.y + 3.0, 6.0, 6.0, t.coral).radius(3.0),
                        );
                    }
                }
            });
        }
    }

    // ---- bottom right: the zoom and Help (above the mode's strip) ----
    let strip = strip_of(win, s);
    // (a sketchbook's own zoom: its page has its own view)
    let zoom = if s.sketch.on {
        s.sketch.zoom
    } else {
        s.view.zoom
    };
    let zt = format!("{}%", (zoom * 100.0).round());
    let zl = f.lay_out(&zt, &Style::body(13.0, t.ink).weight(600), None);
    let zr = Rect::new(
        win.right() - M - 36.0 - 6.0 - (zl.width + 24.0),
        zoom_top(win, strip),
        zl.width + 24.0,
        36.0,
    );
    let hr = Rect::new(win.right() - M - 36.0, zr.y, 36.0, 36.0);
    let mut open_help = None;
    // (a card over the canvas there, this pass or the last: the zoom and Help keep out of
    // its way rather than sit on it, #1161; they come back once it's closed)
    let both = zr.union(&hr);
    let under_card = crate::shell::kit::cards_seen_take()
        .iter()
        .any(|b| b.overlaps(&both));
    if !under_card {
        layer(f, on_top, |f| {
            cluster(f, zr, 18.0);
            let res = f.interact(id("corners/zoom"), zr);
            f.describe(
                "corners/zoom",
                krayumi_ui::a11y::Role::Button,
                "Zoom: fit the canvas",
            );
            f.put_text(&zl, zr.x + 12.0, zr.y + (36.0 - zl.height) / 2.0);
            if res.hovered {
                let tip = if s.sketch.on {
                    "Fit all (0)"
                } else {
                    "Fit the canvas (0)"
                };
                f.tooltip(id("corners/zoom"), tip, zr);
            }
            if res.clicked {
                s.header.view_item = Some("Fit to window".into());
            }
            cluster(f, hr, 18.0);
            let res = f.interact(id("corners/help"), hr);
            f.describe("corners/help", krayumi_ui::a11y::Role::Button, "Help");
            let ql = f.lay_out("?", &Style::body(15.0, t.ink).weight(700), None);
            f.put_text(
                &ql,
                hr.x + (36.0 - ql.width) / 2.0,
                hr.y + (36.0 - ql.height) / 2.0,
            );
            if res.hovered {
                f.tooltip(id("corners/help"), "Help (F1)", hr);
            }
            if res.clicked {
                // (the menu opens upwards, its foot over the button)
                let n = header::HELP_ITEMS.len() as f32;
                open_help = Some((hr.right() - 260.0, (hr.y - 8.0 - n * 32.0).max(M)));
            }
        });
    }
    if let Some((x, y)) = open_help {
        f.open(header::HELP_MENU, x, y);
    }

    // what an action said, for a while (windows drawn later go over it)
    note_pill(f, win, s);
    menus(f, s);
}

const TOOLS_CARD_W: f32 = 374.0;
const CELL_H: f32 = 70.0;

/// The tools this interface offers (Simple mode's, and none of an extra that's off).
fn tools_shown(s: &State) -> Vec<Tool> {
    // (a workspace with its own tools, Customise workspaces › Tools in the Tools card: those)
    let own = s.tools.rail.clone();
    ALL_TOOLS
        .iter()
        .copied()
        .filter(|t| own.as_ref().is_none_or(|o| o.contains(t)))
        .filter(|t| crate::shell::features::tool_on(&s.settings, *t))
        .filter(|t| crate::shell::mode::on_rail(&s.settings, *t))
        .filter(|t| !s.tools.hidden.contains(t))
        .collect()
}

/// The Tools card under the top right corner: every tool, its name and key, four a row. A
/// tap picks one and puts the card away; so does a tap anywhere else, or Escape.
fn tools_card(f: &mut Frame, at: Rect, s: &mut State) {
    let t = f.theme();
    let shown = tools_shown(s);
    let rows = shown.len().div_ceil(4) as f32;
    let hidden = s.tools.hidden.len();
    let foot = if hidden > 0 { 10.0 + 32.0 } else { 0.0 };
    let r = Rect::new(
        at.x,
        at.y,
        at.w,
        16.0 + 30.0 + rows * (CELL_H + 6.0) + 10.0 + foot,
    );
    let mut close = false;
    let slide = slide_start(f);
    f.overlay(|f| {
        // (a tap outside it puts it away and goes on to what's there: a tool picked, the
        // canvas takes that same tap)
        own(f, r);
        f.name_rect("window/Tools", r);
        // (it slides its own way)
        f.own_motion();
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(18.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(18.0)
                .border(1.0, t.line),
        );
        let hl = f.lay_out("Tools", &Style::body(15.0, t.ink).weight(700), None);
        f.put_text(&hl, r.x + 14.0, r.y + 14.0);
        let sub = f.lay_out(
            "Hold a tool for its menu",
            &Style::body(12.0, t.subtle),
            None,
        );
        f.put_text(
            &sub,
            r.right() - 14.0 - sub.width,
            r.y + 14.0 + hl.height - sub.height,
        );
        let cw = (r.w - 28.0 - 3.0 * 6.0) / 4.0;
        for (i, tool) in shown.iter().enumerate() {
            let (name, key, path) = tool_info(*tool);
            let c = Rect::new(
                r.x + 14.0 + (i % 4) as f32 * (cw + 6.0),
                r.y + 46.0 + (i / 4) as f32 * (CELL_H + 6.0),
                cw,
                CELL_H,
            );
            let wname = format!("corners/tool/{name}");
            let res = f.interact(id(&wname), c);
            f.describe(
                &wname,
                krayumi_ui::a11y::Role::Button,
                &format!("{name} ({key})"),
            );
            let on = s.tool == *tool;
            let (bg, fg) = if on {
                (t.ink, t.on_ink)
            } else if res.hovered {
                (alpha(t.ink, 0.10), t.ink)
            } else {
                (alpha(t.ink, 0.05), t.ink)
            };
            f.put(Quad::rect(c.x, c.y, c.w, c.h, bg).radius(10.0));
            f.icon(path, c.x + (c.w - 22.0) / 2.0, c.y + 9.0, 22.0, fg);
            let nl = f.lay_out(name, &Style::body(11.5, fg).weight(600), Some(c.w - 4.0));
            f.put_text(&nl, c.x + (c.w - nl.width.min(c.w - 4.0)) / 2.0, c.y + 36.0);
            let kl = f.lay_out(key, &Style::body(10.5, alpha(fg, 0.7)).weight(500), None);
            f.put_text(&kl, c.x + (c.w - kl.width) / 2.0, c.y + 52.0);
            if res.clicked {
                s.tool = *tool;
                close = true;
            }
            if res.context {
                s.tools.menu_tool = Some(*tool);
                let p = f.pointer();
                f.open(crate::shell::tools::TOOL_MENU, p.x, p.y);
            }
        }
        // the tools hidden: back
        if hidden > 0 {
            let y = r.bottom() - 10.0 - 32.0;
            f.put(Quad::rect(r.x + 14.0, y - 6.0, r.w - 28.0, 1.0, t.line));
            let row = Rect::new(r.x + 8.0, y, r.w - 16.0, 32.0);
            let res = f.interact(id("corners/tools-show-all"), row);
            f.describe(
                "corners/tools-show-all",
                krayumi_ui::a11y::Role::Button,
                "Show every tool",
            );
            if res.hovered {
                f.put(Quad::rect(row.x, row.y, row.w, row.h, alpha(t.ink, 0.06)).radius(8.0));
            }
            let l = f.lay_out(
                "Show every tool",
                &Style::body(13.0, t.ink).weight(500),
                None,
            );
            f.put_text(&l, row.x + 10.0, row.y + (row.h - l.height) / 2.0);
            let n = f.lay_out(
                &format!("{hidden} hidden"),
                &Style::body(12.0, t.subtle),
                None,
            );
            f.put_text(
                &n,
                row.right() - 10.0 - n.width,
                row.y + (row.h - n.height) / 2.0,
            );
            if res.clicked {
                s.tools.hidden.clear();
            }
        }
        // (a tap outside it, its button too: put away; not one on its tool's menu)
        let p = f.pointer();
        if p.pressed && !r.contains(p.x, p.y) && !f.any_open() {
            close = true;
            cards::tapped_away();
        }
    });
    slide_in(f, slide, s.settings.reduce_motion);
    crate::shell::tools::tool_menu(f, s);
    if close || (f.escape_pressed() && !f.any_open()) {
        cards::close();
    }
}

/// What stands in for one of the classic interface's controls here (Help's Show me, the
/// tours): the corner that has it now.
pub fn stand_in(s: &State, name: &str) -> Option<String> {
    // (the old File and View menus' items: their rows in the Actions popover, #1148)
    if let Some(rest) = name.strip_prefix("header/file/text/") {
        return Some(
            crate::shell::actions_pop::point_at(s, rest)
                .unwrap_or_else(|| "corners/project".into()),
        );
    }
    if name.starts_with("header/view/") {
        return Some(
            crate::shell::actions_pop::point_at_view(s).unwrap_or_else(|| "corners/project".into()),
        );
    }
    let to = match name {
        "header/file" | "header/file/button" | "header/view" | "header/view/button"
        | "header/export" | "bug/button" => "corners/project",
        // (in a session: its own chip at the top; else the project menu)
        "header/together" if s.together.info.is_some() => "corners/together",
        "header/together" => "corners/project",
        "header/greyscale" => "corners/greyscale",
        "header/help" | "header/help/button" => "corners/help",
        "header/mark" => "corners/start",
        "header/undo" => "corners/undo",
        "header/redo" => "corners/redo",
        "panel/size" => "corners/size",
        "panel/opacity" => "corners/opacity",
        "tools/swatch" => "corners/colour",
        n if n.starts_with("header/tab/") => "corners/mode",
        // (the tools that have a button of their own: that button, never the Tools slot
        // showing them, #1135)
        "tools/Brush" => "corners/brushes",
        "tools/Eraser" => "corners/eraser",
        "tools/Select" => "corners/select",
        "tools/Transform" => "corners/transform",
        n if n.starts_with("tools/") => "corners/tools",
        n if n.starts_with("panel/tab/") => {
            let i: usize = n["panel/tab/".len()..].parse().ok()?;
            match panel::tabs_for(s.workspace).get(i)?.0 {
                "Brushes" => "corners/brushes",
                "Colour" => "corners/colour",
                "Layer" => "corners/layers",
                _ => "corners/mode",
            }
        }
        _ => return None,
    };
    Some(to.to_string())
}

/// Where a control is: itself, or (in this interface) the corner that stands in for it.
pub fn rect_of(f: &Frame, s: &State, name: &str) -> Option<Rect> {
    f.rect_of(name).or_else(|| {
        if !s.settings.corners() {
            return None;
        }
        stand_in(s, name).and_then(|n| f.rect_of(&n))
    })
}

/// The menu Help's Show me opens for a classic menu, and its button.
pub fn menu_for(s: &State, menu: &'static str) -> (&'static str, String) {
    if !s.settings.corners() {
        return (menu, format!("{menu}/button"));
    }
    match menu {
        header::FILE_MENU | header::VIEW_MENU => (PROJECT_MENU, "corners/project".into()),
        header::HELP_MENU => (header::HELP_MENU, "corners/help".into()),
        m => (m, format!("{m}/button")),
    }
}

/// A vertical slider (its value 0–1, the top 1): the new value while it's dragged.
fn vslider(f: &mut Frame, name: &str, r: Rect, v: f32) -> Option<f32> {
    let t = f.theme();
    let v = v.clamp(0.0, 1.0);
    let res = f.interact(id(name), r);
    let track = Rect::new(r.x + r.w / 2.0 - 4.0, r.y, 8.0, r.h);
    f.put(Quad::rect(track.x, track.y, track.w, track.h, alpha(t.ink, 0.10)).radius(4.0));
    let fill = r.h * v;
    f.put(Quad::rect(track.x, track.bottom() - fill, track.w, fill, t.ink).radius(4.0));
    let ky = (track.bottom() - fill - 9.0).clamp(r.y - 2.0, r.bottom() - 16.0);
    f.put(
        Quad::rect(r.x, ky, r.w, 18.0, t.card)
            .radius(9.0)
            .border(1.5, t.ink),
    );
    if res.held {
        let p = f.pointer();
        let nv = ((r.bottom() - p.y) / r.h).clamp(0.0, 1.0);
        if (nv - v).abs() > 1e-4 {
            return Some(nv);
        }
    }
    None
}

/// A small centred label under a slider.
fn small(f: &mut Frame, text: &str, cx: f32, y: f32) {
    let t = f.theme();
    let l = f.lay_out(
        text,
        &Style::body(11.0, alpha(t.ink, 0.72)).weight(600),
        None,
    );
    f.put_text(&l, cx - l.width / 2.0, y);
}

/// The corners' menus, and what's picked in them; the header's File, View and Help menus
/// (Help opens from "?").
fn menus(f: &mut Frame, s: &mut State) {
    // the project button's Actions popover (#1148), in place of the long project menu:
    // File's items, the recent files, View, Film, Sound and Help, in tabs
    let anchor = f
        .rect_of("corners/project")
        .or_else(|| {
            f.open_at(PROJECT_MENU)
                .map(|(x, y)| Rect::new(x, y - B - 6.0, 160.0, B))
        })
        .unwrap_or_default();
    crate::shell::adjust_list::draw(f, s);
    if let Some(item) = crate::shell::actions_pop::draw(f, s, PROJECT_MENU, anchor) {
        // (one that opens a window: the windows open now are put away first, so they never
        // pile up on one another)
        if item.ends_with('…') {
            LATER.with(|l| *l.borrow_mut() = Later::Armed(item));
            f.again_at(std::time::Instant::now());
        } else if let Some(p) = item.strip_prefix(files::OPEN_RECENT) {
            s.actions
                .push(Action::File(format!("{}{p}", files::OPEN_RECENT)));
        } else {
            project_pick(s, &item);
        }
    }
    mode_menu(f, s);
}

/// What the project menu picked, done.
fn project_pick(s: &mut State, item: &str) {
    {
        if let Some(v) = item.strip_prefix(&format!("{VIEW_SUB} › ")) {
            header::view_item(s, v);
        } else if let Some(h) = item.strip_prefix(&format!("{HELP_SUB} › ")) {
            header::help_item(s, h);
        } else if let Some(a) = item
            .strip_prefix(&format!("{FILM_SUB} › "))
            .or_else(|| item.strip_prefix(&format!("{SOUND_SUB} › ")))
        {
            s.actions.push(Action::Other(a.into()));
        } else if item == TOGETHER {
            s.actions.push(Action::Other("Live collaboration".into()));
        } else if item == PHONE {
            s.actions.push(Action::Other(PHONE.into()));
        } else if item == BUG {
            s.bug.show();
        } else {
            header::file_item(s, item.to_string());
        }
    }
}

/// A window to open from the project menu, the windows open before put away first.
enum Later {
    None,
    /// picked: the next pass puts the windows away
    Armed(String),
    /// the windows put away: the pass after opens it
    Open(String),
}

thread_local! {
    static LATER: std::cell::RefCell<Later> = const { std::cell::RefCell::new(Later::None) };
}

/// At the start of each pass (before anything is drawn): a window picked from the project
/// menu puts the open windows away (as Escape does), then opens.
pub fn later(f: &mut Frame, s: &mut State) {
    let now = LATER.with(|l| std::mem::replace(&mut *l.borrow_mut(), Later::None));
    match now {
        Later::None => {}
        Later::Armed(item) => {
            f.force_escape();
            LATER.with(|l| *l.borrow_mut() = Later::Open(item));
            f.again_at(std::time::Instant::now());
        }
        Later::Open(item) => project_pick(s, &item),
    }
}

/// The mode chip's menu: the workspaces, the panel's other cards, customising.
fn mode_menu(f: &mut Frame, s: &mut State) {
    // the mode chip: the workspaces, the panel's other cards, customising
    let defs: Vec<(String, String)> = s
        .settings
        .workspaces
        .iter()
        .take(crate::settings::MAX_WORKSPACES)
        .map(|w| (w.id.clone(), w.name.clone()))
        .collect();
    let current = s.settings.workspace.clone();
    let extra: Vec<&'static str> = panel::tabs_for(s.workspace)
        .iter()
        .map(|t| t.0)
        .filter(|t| !["Brushes", "Colour", "Layer"].contains(t))
        .filter(|t| crate::shell::mode::tab_shown(&s.settings, t))
        .collect();
    let floated = panel::floated(s);
    let picked = f.menu(MODE_MENU, |m| {
        m.head("Mode");
        for (wid, name) in &defs {
            m.item(name, if *wid == current { "✓" } else { "" });
        }
        if !extra.is_empty() {
            m.separator();
            m.head("Cards");
            for t in &extra {
                m.item(
                    t,
                    if floated.iter().any(|f| f == t) {
                        "✓"
                    } else {
                        ""
                    },
                );
            }
        }
        m.separator();
        m.item(CUSTOMISE, "");
    });
    if let Some(item) = picked {
        if item == CUSTOMISE {
            s.dialogs.workspaces.open = true;
        } else if let Some((wid, _)) = defs.iter().find(|(_, n)| *n == item) {
            let wid = wid.clone();
            crate::shell::workspaces::switch(s, &wid);
        } else if extra.iter().any(|t| *t == item) {
            let x = 360.0;
            toggle_card(s, &item, x, 72.0);
        }
    }

    // the header's menus (Help, from "?")
    header::menus(f, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canvas_is_the_whole_window() {
        let l = crate::settings::Layout::default();
        let r = regions(1440.0, 900.0, Workspace::Draw, &l);
        assert_eq!(r.canvas, Rect::new(0.0, 0.0, 1440.0, 900.0));
        assert!(r.tools.is_none());
        assert_eq!(r.panel.w, 0.0);
        assert_eq!(r.strip.h, 0.0, "Draw has no strip");
        // Animate: the timeline over the canvas's foot, clear of the left edge
        let a = regions(1440.0, 900.0, Workspace::Animate, &l);
        assert!(a.strip.h > 0.0 && a.strip.bottom() <= 900.0 - M + 0.01);
        assert!(a.strip.x >= M + EDGE_W);
        assert_eq!(a.canvas, r.canvas);
    }

    #[test]
    fn classic_controls_have_a_corner_that_stands_in() {
        let mut s = State::demo();
        s.workspace = Workspace::Draw;
        assert_eq!(
            stand_in(&s, "tools/Brush").as_deref(),
            Some("corners/brushes")
        );
        assert_eq!(
            stand_in(&s, "header/file/text/Print…").as_deref(),
            Some("actions/row/Print")
        );
        assert_eq!(
            stand_in(&s, "header/tab/2").as_deref(),
            Some("corners/mode")
        );
        let i = panel::tabs_for(Workspace::Draw)
            .iter()
            .position(|t| t.0 == "Layer")
            .unwrap();
        assert_eq!(
            stand_in(&s, &format!("panel/tab/{i}")).as_deref(),
            Some("corners/layers")
        );
        assert_eq!(stand_in(&s, "canvas/pill"), None);
        // every Film and Sound item is an action the app knows
        for a in FILM.iter().chain(SOUND.iter()) {
            assert!(!a.is_empty());
        }
    }

    #[test]
    fn existing_installs_get_the_corners_and_tests_keep_the_classic() {
        // (a settings file from before: no interface named)
        let st = crate::settings::Settings::parse(r#"{"theme":"dark"}"#);
        assert!(st.corners());
        assert!(crate::settings::Settings::fresh_install().corners());
        assert!(!crate::settings::Settings::default().corners());
        let back =
            crate::settings::Settings::parse(&crate::settings::Settings::default().to_json());
        assert!(!back.corners(), "classic kept");
    }

    /// The brush bar moved and sized by hand (12-21): where it was put, against the edges
    /// it snapped to as the window changes size, never off it; its sliders as long as set.
    #[test]
    fn the_brush_bar_goes_where_it_was_put() {
        let win = Rect::new(0.0, 0.0, 1440.0, 900.0);
        let strip = Rect::new(0.0, 900.0, 1440.0, 0.0);
        let mut l = crate::settings::Layout::default();
        let (down_left, sh) = edge_in(win, strip, &l).unwrap();
        assert_eq!(down_left.x, M);
        // moved to the right edge, snapped there: the window wider, it stays against it
        l.edge_at = Some([1360.0, 200.0]);
        l.edge_snap = snaps(win, Rect::new(1360.0, 200.0, EDGE_W, down_left.h));
        assert!(l.edge_snap[2], "near the right edge: snapped");
        let wide = Rect::new(0.0, 0.0, 1920.0, 900.0);
        let (r, _) = edge_in(wide, strip, &l).unwrap();
        assert_eq!(r.right(), wide.right() - M, "still against the right edge");
        assert_eq!(r.y, 200.0);
        // shorter sliders: a shorter bar
        l.edge_slider = Some(SLIDER_MIN);
        let (short, sh2) = edge_in(win, strip, &l).unwrap();
        assert!(sh2 < sh && short.h < down_left.h);
        // let go off the window: kept inside it
        l.edge_at = Some([-500.0, 5000.0]);
        l.edge_snap = [false; 4];
        let (r, _) = edge_in(win, strip, &l).unwrap();
        assert!(r.x >= win.x && r.bottom() <= win.bottom());
        // (the left inset is the bar's only while it's down the left edge)
        let mut s = State::demo();
        s.settings.layout = l;
        s.settings.layout.edge_at = Some([700.0, 300.0]);
        assert_eq!(fit_inset(win, &s)[0], M);
    }
}
