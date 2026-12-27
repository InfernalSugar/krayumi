//! The canvas-first interface's cards (the design's "Brushes card", "Colour card", "Layers
//! card" and "Tools card" boards): each opens under the top right corner from its button,
//! one at a time, and goes away with a tap anywhere outside it, its button again, or
//! Escape.
//!
//! - **Brushes:** the kinds as a list on the left (Favourites, Recent, My brushes, your
//!   sets, then the library's), the brushes on the right, each a stroke drawn with it; a
//!   search and + (a new brush, importing, a texture, an image hose) at the top; the image
//!   hoses, the brush's Mode, Smoothing and Taper at the foot. Size and opacity live on
//!   the left edge, not here.
//! - **Colour:** Square, Wheel, Sliders, Mixer and Palettes; the colour, the one before it,
//!   its hex code and the gamut mask; the recent colours; the palette (8 a row, + adds the
//!   colour); + New palette, the harmonies and the colour-blind view.
//! - **Layers:** + (every kind of new layer), the layers and groups (a picture, the name
//!   and what it is, the blend mode, a tick for shown), the opacity.

use std::cell::Cell;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::brushes_ui as bu;
use crate::shell::engine::brushes::{self as br, mine, preview};
use crate::shell::panel::{self, Renaming, hex_name, hsv_to_rgb, rgb_to_hsv};
use crate::state::{Action, State, Tool};

/// The cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    Tools,
    Brushes,
    Colour,
    Layers,
}

thread_local! {
    /// The card open, if one is.
    static OPEN: Cell<Option<Card>> = const { Cell::new(None) };
    /// The Colour card shows every palette (its Palettes tab).
    static PALETTES: Cell<bool> = const { Cell::new(false) };
    /// The Colour card shows the colour mixer (its Mixer tab, #1157).
    static MIXER: Cell<bool> = const { Cell::new(false) };
    /// The Colour card shows the harmonies and shades under its buttons.
    static HARMONY: Cell<bool> = const { Cell::new(false) };
}

thread_local! {
    /// The card open at the last look, and when it opened (it slides in from then).
    static OPENED: Cell<Option<(Card, std::time::Instant)>> = const { Cell::new(None) };
}

/// When the card open now opened (none open: None). Looked at each pass, so a card is
/// timed from the pass it first showed, however it was opened.
pub fn opened_at() -> Option<std::time::Instant> {
    let now = open()?;
    OPENED.with(|o| match o.get() {
        Some((c, at)) if c == now => Some(at),
        _ => {
            let at = std::time::Instant::now();
            o.set(Some((now, at)));
            Some(at)
        }
    })
}

/// The card open.
pub fn open() -> Option<Card> {
    OPEN.with(|o| o.get())
}

/// Opens `card`, putting away the one open.
pub fn show(card: Card) {
    CLOSING.with(|c| c.set(None));
    OPEN.with(|o| o.set(Some(card)));
}

thread_local! {
    /// The card a tap outside it just put away, and when: that tap goes on to what's under
    /// it, and when that's the card's own button it mustn't open it again.
    static TAPPED_AWAY: Cell<Option<(Card, std::time::Instant)>> = const { Cell::new(None) };
}

/// A tap outside the card open put it away (see [`TAPPED_AWAY`]).
pub(crate) fn tapped_away() {
    if let Some(c) = open() {
        TAPPED_AWAY.with(|t| t.set(Some((c, std::time::Instant::now()))));
    }
}

/// A button's tap that put a card away but didn't open one (it picked a tool): the next
/// tap on a card's button is its own, not that one's.
pub(crate) fn forget_tapped_away() {
    TAPPED_AWAY.with(|t| t.set(None));
}

/// Opens `card`, or puts it away if it's the one open.
pub fn toggle(card: Card) {
    // (its own button's tap just put it away: that tap only closes it)
    let just = TAPPED_AWAY
        .with(|t| t.take())
        .is_some_and(|(c, at)| c == card && at.elapsed() < std::time::Duration::from_millis(500));
    if just && open().is_none() {
        return;
    }
    let was = open();
    if was == Some(card) {
        close();
        return;
    }
    CLOSING.with(|c| c.set(None));
    OPEN.with(|o| {
        o.set(if o.get() == Some(card) {
            None
        } else {
            Some(card)
        })
    });
}

thread_local! {
    /// The card put away a moment ago, and when: it slides out.
    static CLOSING: Cell<Option<(Card, std::time::Instant)>> = const { Cell::new(None) };
}

/// The card sliding out, if one is (and when it started to).
pub fn closing() -> Option<(Card, std::time::Instant)> {
    CLOSING.with(|c| c.get())
}

/// Puts the card away (it slides out), and a colour being picked for something else.
pub fn close() {
    PICK.with(|p| p.borrow_mut().take());
    if let Some(c) = open() {
        CLOSING.with(|x| x.set(Some((c, std::time::Instant::now()))));
    }
    OPEN.with(|o| o.set(None));
    OPENED.with(|o| o.set(None));
}

/// Its name, as the side panel's tabs and Help's Show me call it.
pub fn of_tab(tab: &str) -> Option<Card> {
    match tab {
        "Brushes" => Some(Card::Brushes),
        "Colour" => Some(Card::Colour),
        "Layer" | "Layers" => Some(Card::Layers),
        "Tools" => Some(Card::Tools),
        _ => None,
    }
}

/// The cards' widths (the design's).
pub const BRUSHES_W: f32 = 660.0;
pub const COLOUR_W: f32 = 360.0;
pub const LAYERS_W: f32 = 320.0;

/// The menus the cards open.
pub const NEW_BRUSH_MENU: &str = "corners/brush-new";
pub const SET_MENU: &str = "corners/brush-sets";
pub const NEW_LAYER_MENU: &str = "corners/layer-new";
/// The new layer menu's width, about, before it has first shown.
const NEW_LAYER_MENU_W: f32 = 196.0;
/// The Layers card's ▾ by its +: the other kinds of layer.
pub const NEW_LAYER_KINDS: &str = "panel/new-layer-kinds";

const NEW_BRUSH: &str = "New brush…";
const IMPORT_BRUSHES: &str = "Import brushes…";
const TEXTURE: &str = "Texture…";
const HOSE_PICTURE: &str = "Image hose: add a picture…";
const HOSE_SHEET: &str = "Image hose: add a sheet…";
const HOSE_GIH: &str = "Image hose: import a .gih…";

/// The card's look: the design's menu card (white, round, a soft shadow).
/// A card's arrow up at the button that opened it (#1127, as the shared popover's, #1139):
/// rows narrowing to its tip over the card's top edge, at the button's middle (kept off the
/// card's rounded corners). Nothing when the button isn't above the card.
fn card_arrow(f: &mut Frame, r: Rect, button: &str) -> Option<Rect> {
    use krayumi_ui::ui::ARROW_H;
    let b = f.rect_of(button)?;
    if b.bottom() > r.y {
        return None;
    }
    let t = f.theme();
    let ax = (b.x + b.w / 2.0).clamp(r.x + 14.0 + ARROW_H, r.right() - 14.0 - ARROW_H);
    for (inset, colour) in [(0.0, alpha(t.ink, 0.08)), (1.0, t.card)] {
        for i in 0..ARROW_H as usize {
            let half = ARROW_H - i as f32 - inset;
            if half <= 0.0 {
                continue;
            }
            let y = r.y - 1.0 - i as f32 + inset;
            f.put(Quad::rect(ax - half, y, half * 2.0, 1.0 + inset, colour));
        }
    }
    let ar = Rect::new(ax - ARROW_H, r.y - ARROW_H, ARROW_H * 2.0, ARROW_H);
    crate::shell::corners::own(f, ar);
    Some(ar)
}

/// The corner cards' back: the same glass as every other pop-up (#1151).
fn card_back(f: &mut Frame, r: Rect) {
    crate::shell::kit::glass(f, r, crate::shell::kit::POPOVER_RADIUS);
}

// ---- any colour, for something else than painting ----

/// A colour being picked with the Colour card's own page, for a light, a shadow… (the
/// colour painted with stays as it is).
struct Pick {
    /// whose colour: the circle's widget
    key: String,
    /// where the circle is, and the card it's on
    at: Rect,
    card: Rect,
    colour: [f32; 4],
    before: [f32; 4],
    hue: f32,
    /// not told to its owner yet
    changed: bool,
    /// its circle was drawn this pass (it goes with its card)
    seen: bool,
}

thread_local! {
    static PICK: std::cell::RefCell<Option<Pick>> = const { std::cell::RefCell::new(None) };
}

/// The rainbow circle's picture: every hue round it, white in the middle.
fn rainbow_picture() -> &'static [u8] {
    static PX: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    PX.get_or_init(|| {
        let n = RAINBOW_PX as i32;
        let c = n as f32 / 2.0;
        (0..n * n)
            .flat_map(|i| {
                let (x, y) = ((i % n) as f32 + 0.5 - c, (i / n) as f32 + 0.5 - c);
                let d = x.hypot(y) / c;
                let hue = x.atan2(-y).to_degrees().rem_euclid(360.0);
                let rgb = hsv_to_rgb(hue, (d * 1.35).min(1.0), 1.0);
                let cover = ((1.0 - d) * c + 0.5).clamp(0.0, 1.0);
                [rgb[0], rgb[1], rgb[2], cover].map(|v| (v * 255.0).round() as u8)
            })
            .collect()
    })
}
const RAINBOW_PX: u32 = 78;

/// The rainbow circle at the end of a row of colours: any other colour. Pressed, the Colour
/// card's page opens beside `card`; what's picked there comes back as "#rrggbb", as it
/// changes. Ringed (and showing its colour) while `value` isn't one of the row's own
/// (`own`).
pub fn any_colour(
    f: &mut Frame,
    key: &str,
    at: Rect,
    card: Rect,
    value: &str,
    own: bool,
) -> Option<String> {
    let t = f.theme();
    let res = f.interact(id(key), at);
    f.name_rect(key, at);
    f.describe(key, krayumi_ui::a11y::Role::Button, "Any colour");
    if res.hovered {
        f.tooltip(id(key), "Any colour…", at);
    }
    f.picture_kept(
        "colours/rainbow",
        RAINBOW_PX,
        RAINBOW_PX,
        rainbow_picture(),
        at,
    );
    let now = crate::settings::parse_hex(value);
    let r = at.w / 2.0;
    f.put(
        Quad::rect(at.x, at.y, at.w, at.h, [0.0; 4])
            .radius(r)
            .border(
                if own { 1.0 } else { 3.0 },
                if own { alpha(t.ink, 0.3) } else { t.ink },
            ),
    );
    if let (false, Some(c)) = (own, now) {
        let m = at.inset(at.w * 0.24);
        f.put(
            Quad::rect(m.x, m.y, m.w, m.h, [c[0], c[1], c[2], 1.0])
                .radius(m.w / 2.0)
                .border(1.5, [1.0; 4]),
        );
    }
    PICK.with(|p| {
        let mut p = p.borrow_mut();
        let mine = p.as_ref().is_some_and(|p| p.key == key);
        if res.clicked {
            if mine {
                *p = None;
                return None;
            }
            // (one colour page at a time)
            OPEN.with(|o| o.set(None));
            let c = now.unwrap_or([1.0; 3]);
            let colour = [c[0], c[1], c[2], 1.0];
            *p = Some(Pick {
                key: key.to_string(),
                at,
                card,
                colour,
                before: colour,
                hue: rgb_to_hsv(colour)[0],
                changed: false,
                seen: true,
            });
            f.again_at(std::time::Instant::now());
            return None;
        }
        let p = p.as_mut().filter(|_| mine)?;
        (p.at, p.card, p.seen) = (at, card, true);
        std::mem::take(&mut p.changed).then(|| hex_name(p.colour).to_lowercase())
    })
}

/// Opens the colour page of the circle called `key` (for a screenshot: as if pressed).
pub fn pick_for(key: &str) {
    let colour = [1.0, 0.72, 0.42, 1.0];
    PICK.with(|p| {
        *p.borrow_mut() = Some(Pick {
            key: key.to_string(),
            at: Rect::default(),
            card: Rect::default(),
            colour,
            before: colour,
            hue: rgb_to_hsv(colour)[0],
            changed: false,
            seen: true,
        });
    });
}

/// Whether a colour page is open beside a card (its Escape and its presses come first).
pub fn picking() -> bool {
    PICK.with(|p| p.borrow().is_some())
}

/// The page itself, while a colour's being picked (drawn after the cards it's opened from).
pub fn pick_window(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut p) = PICK.with(|p| p.borrow_mut().take()) else {
        return;
    };
    if !std::mem::take(&mut p.seen) {
        return;
    }
    thread_local! {
        static H: Cell<f32> = const { Cell::new(520.0) };
    }
    let w = COLOUR_W.min(win.w - 32.0);
    let whole = H.with(|c| c.get());
    let h = whole.min(win.h - 32.0);
    let (x, y) = beside(p.card, p.at, w, win);
    // (level with its circle, kept in the window)
    let y = (y - 60.0).min(win.bottom() - 16.0 - h).max(win.y + 16.0);
    let r = Rect::new(x, y, w, h);
    // the card's page works on the colour painted with: lent this one meanwhile
    // (its "previous colour" is the one it had when the page opened)
    let mine = (s.colour, s.colour_name.clone(), s.panel.hue);
    let was = (s.colour_before, s.colour_settled);
    (s.colour_before, s.colour_settled) = (p.before, p.colour);
    (s.colour, s.panel.hue) = (p.colour, p.hue);
    s.colour_name = hex_name(p.colour);
    let mut close = false;
    let mut used = h;
    f.overlay(|f| {
        f.block(r);
        f.name_rect("window/Any colour", r);
        crate::shell::kit::glass(f, r, crate::shell::kit::POPOVER_RADIUS);
        used = colour_sheet(f, r, whole, s);
        let at = f.pointer();
        // (a press on its own circle is the circle's, which puts it away)
        let own = at.pressed && p.at.contains(at.x, at.y);
        close = !own && put_away(f, r);
    });
    panel::menus(f, s);
    H.with(|c| {
        if (c.get() - used).abs() > 0.5 {
            c.set(used);
            f.again_at(std::time::Instant::now());
        }
    });
    if s.colour != p.colour {
        p.colour = s.colour;
        p.changed = true;
        f.again_at(std::time::Instant::now());
    }
    p.hue = s.panel.hue;
    p.before = s.colour_before;
    (s.colour, s.colour_name, s.panel.hue) = mine;
    (s.colour_before, s.colour_settled) = was;
    // (its last change is told before it goes)
    if !close || p.changed {
        PICK.with(|x| *x.borrow_mut() = Some(p));
    }
}

/// Whether the card at `r` goes away this pass: a press outside it (none of its menus
/// open), or Escape.
fn put_away(f: &mut Frame, r: Rect) -> bool {
    let p = f.pointer();
    let outside = p.pressed && !r.contains(p.x, p.y) && !f.any_open();
    if outside {
        tapped_away();
    }
    outside || (!f.any_open() && f.escape_pressed())
}

/// A dark square button with + (the design's "New brush" and "New layer").
fn plus(f: &mut Frame, name: &str, r: Rect, tip: &str) -> bool {
    let t = f.theme();
    let res = f.interact(id(name), r);
    f.describe(name, krayumi_ui::a11y::Role::Button, tip);
    let fill = if res.held {
        alpha(t.ink, 0.75)
    } else if res.hovered {
        alpha(t.ink, 0.88)
    } else {
        t.ink
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, fill).radius(9.0));
    let l = f.lay_out("+", &Style::body(18.0, t.on_ink).weight(600), None);
    f.put_text(
        &l,
        r.x + (r.w - l.width) / 2.0,
        r.y + (r.h - l.height) / 2.0,
    );
    if res.hovered {
        f.tooltip(id(name), tip, r);
    }
    res.clicked
}

/// A one-row slider as the design's: a label, the track, the value. `u` is 0–1; returns
/// the new value while it's dragged.
fn hslider(
    f: &mut Frame,
    name: &str,
    r: Rect,
    label: &str,
    shown: &str,
    u: f32,
    label_w: f32,
) -> Option<f32> {
    let t = f.theme();
    let l = f.lay_out(
        label,
        &Style::body(12.5, t.label).weight(600),
        Some(label_w),
    );
    f.put_text(&l, r.x, r.y + (r.h - l.height) / 2.0);
    let v = f.lay_out(shown, &Style::body(12.5, t.label), None);
    f.put_text(&v, r.right() - v.width, r.y + (r.h - v.height) / 2.0);
    let track = Rect::new(r.x + label_w, r.y, (r.w - label_w - 48.0).max(20.0), r.h);
    let res = f.interact(id(name), track);
    f.describe(name, krayumi_ui::a11y::Role::Slider, label);
    let cy = track.y + track.h / 2.0;
    let u = u.clamp(0.0, 1.0);
    f.put(Quad::rect(track.x, cy - 3.0, track.w, 6.0, alpha(t.ink, 0.1)).radius(3.0));
    f.put(Quad::rect(track.x, cy - 3.0, (track.w * u).max(6.0), 6.0, t.ink).radius(3.0));
    if res.hovered || res.held {
        let k = 14.0;
        let kx = track.x + track.w * u;
        f.put(
            Quad::rect(kx - k / 2.0, cy - k / 2.0, k, k, t.card)
                .radius(k / 2.0)
                .border(1.5, t.ink),
        );
    }
    res.held
        .then(|| ((f.pointer().x - track.x) / track.w).clamp(0.0, 1.0))
}

/// A small chip button (the design's "Complementary ›"); `dark`: the dark one.
fn chip(f: &mut Frame, name: &str, x: f32, y: f32, text: &str, dark: bool) -> (Rect, bool) {
    let t = f.theme();
    let (bg, fg) = if dark {
        (t.ink, t.on_ink)
    } else {
        (t.tablist, t.ink)
    };
    let l = f.lay_out(text, &Style::body(12.0, fg).weight(600), None);
    let r = Rect::new(x, y, l.width + 20.0, 28.0);
    let res = f.interact(id(name), r);
    f.describe(name, krayumi_ui::a11y::Role::Button, text);
    let bg = if res.hovered && !dark {
        alpha(t.ink, 0.1)
    } else {
        bg
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(8.0));
    f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
    (r, res.clicked)
}

/// The cards, under the top right corner whose right edge is `right`, from `top` down to
/// at most `bottom` (the room the corners leave). The Tools card is the corners' own.
pub fn build(f: &mut Frame, win: Rect, right: f32, top: f32, bottom: f32, s: &mut State) {
    // (their pop-ups are placed in the window)
    s.panel.screen = win;
    let start = crate::shell::corners::slide_start(f);
    let reduce = s.settings.reduce_motion;
    let draw = |f: &mut Frame, s: &mut State, c: Card| match c {
        Card::Brushes => brushes(f, win, right, top, bottom, s),
        Card::Colour => colour(f, win, right, top, bottom, s),
        Card::Layers => layers(f, win, right, top, bottom, s),
        Card::Tools => {}
    };
    match open() {
        Some(c) => {
            draw(f, s, c);
            crate::shell::corners::slide_in(f, start, reduce);
        }
        // (one put away a moment ago slides out, out of the pointer's reach)
        None => {
            if let Some((c, _)) = closing()
                && c != Card::Tools
                && crate::shell::corners::sliding_out(reduce)
            {
                f.reach_only_in(Rect::default(), |f| draw(f, s, c));
                crate::shell::corners::slide_out(f, start);
            }
        }
    }
    // (their menus: the side panel's, the brush's, the cards' own)
    if matches!(open(), Some(Card::Brushes | Card::Colour | Card::Layers)) {
        panel::menus(f, s);
        new_brush_menu(f, s);
        set_menu(f, s);
        new_layer_menu(f, s);
    }
}

// ---- Brushes ----

const HEAD_H: f32 = 52.0;
const KIND_W: f32 = 206.0;
const KIND_H: f32 = 46.0;
/// A brush's row: its whole stroke across it, its name inside at the top left.
const ROW_H: f32 = 92.0;
const ROW_GAP: f32 = 8.0;

/// The kinds on the left: what's kept ("favourites"…), its name and count.
fn kinds(s: &State) -> Vec<(String, String, String)> {
    let n = |k: usize| if k > 0 { k.to_string() } else { String::new() };
    // (the Eraser has its own menu: its erasers by feel, nothing else)
    if s.tool == Tool::Eraser {
        let mut out: Vec<_> = bu::ERASER_KINDS
            .iter()
            .map(|(k, name)| (k.to_string(), name.to_string(), n(bu::in_kind(s, k).len())))
            .collect();
        // (the erasers you keep, and your own brushes, so one made from an eraser can be
        // picked again)
        for (k, name) in [("favourites", "Favourites"), ("recent", "Recent")] {
            let kept = bu::in_kind(s, k).len();
            if kept > 0 {
                out.push((k.into(), name.into(), n(kept)));
            }
        }
        let yours = mine::list().len();
        if yours > 0 || br::is_custom(s.paint_brush()) {
            out.push(("mine".into(), "My brushes".into(), n(yours)));
        }
        return out;
    }
    let mut out = vec![
        (
            "favourites".to_string(),
            "Favourites".to_string(),
            n(bu::in_kind(s, "favourites").len()),
        ),
        ("recent".into(), "Recent".into(), String::new()),
        ("mine".into(), "My brushes".into(), n(mine::list().len())),
        // (Sketching first of the library's: what most reach for first, #1159)
        (
            br::SKETCHING.into(),
            br::SKETCHING_NAME.into(),
            br::sketching().count().to_string(),
        ),
    ];
    for (i, set) in s.settings.brush_sets.iter().enumerate() {
        out.push((
            format!("set:{i}"),
            bu::set_label(&set.name),
            set.brushes.len().to_string(),
        ));
    }
    // (erasers live in the Eraser's own menu)
    for (c, name) in br::categories().iter().filter(|(c, _)| *c != "erasers") {
        out.push((
            c.to_string(),
            name.to_string(),
            br::in_category(c).count().to_string(),
        ));
    }
    out
}

fn brushes(f: &mut Frame, win: Rect, right: f32, top: f32, bottom: f32, s: &mut State) {
    bu::open_for_slot(s);
    bu::poll_import(s);
    bu::poll_export(s);
    let w = BRUSHES_W.min(win.w - 32.0);
    // the foot: the image hoses and Mode, Smoothing, Taper
    // (the Eraser's: Smoothing and Taper only, #1169: an eraser sprays no pictures and
    // has no mode to choose, it erases)
    let hoses_h = if s.tool == Tool::Eraser {
        0.0
    } else {
        crate::shell::hose_ui::ROW_H + 6.0
    };
    let foot_h = 10.0 + hoses_h + 24.0 + 4.0 + 24.0 + 10.0;
    let room = (bottom - top).max(260.0);
    let body_h = (room - HEAD_H - foot_h - 2.0).clamp(120.0, 560.0);
    let h = HEAD_H + 1.0 + body_h + 1.0 + foot_h;
    let r = Rect::new((right - w).max(win.x + 16.0), top, w, h);
    let mut close = false;
    s.panel.cards_shown.push(r);
    f.overlay(|f| {
        // (a tap outside it puts it away and goes on to what's there: on the canvas it
        // starts the stroke or the tool at once, no second tap)
        crate::shell::corners::own(f, r);
        let eraser = s.tool == Tool::Eraser;
        f.name_rect(
            if eraser {
                "window/Erasers card"
            } else {
                "window/Brushes card"
            },
            r,
        );
        // (it slides its own way)
        f.own_motion();
        card_back(f, r);
        let arrow = card_arrow(
            f,
            r,
            if eraser {
                "corners/eraser"
            } else {
                "corners/brushes"
            },
        );
        let t = f.theme();
        // the head: the name, the search, +
        // (the design's: a large bold title, #1127)
        let title = if eraser { "Erasers" } else { "Brush library" };
        let hl = f.lay_out(title, &Style::body(20.0, t.ink).weight(800), None);
        f.put_text(&hl, r.x + 12.0, r.y + 12.0 + (32.0 - hl.height) / 2.0);
        let pr = Rect::new(r.right() - 12.0 - 32.0, r.y + 12.0, 32.0, 32.0);
        if plus(
            f,
            "corners/brush-new",
            pr,
            "New brush, import, texture, image hose",
        ) {
            let (x, y) = beside(r, pr, 250.0, win);
            f.open(NEW_BRUSH_MENU, x, y);
        }
        let sw = 200.0f32.min(r.w - hl.width - 80.0);
        let sr = Rect::new(pr.x - 8.0 - sw, r.y + 10.0, sw, 36.0);
        let n = if eraser {
            bu::in_kind(s, bu::ERASER_KINDS[0].0).len()
        } else {
            br::brushes().len() + mine::list().len()
        };
        let what = if eraser { "erasers" } else { "brushes" };
        let mut q = std::mem::take(&mut s.panel.picker.query);
        f.row_in(sr, 0.0, |f| {
            f.text_field(
                "panel/brush-search",
                &mut q,
                &format!("Search {n} {what}"),
                sr.w,
            );
        });
        s.panel.picker.query = q;
        let line = |f: &mut Frame, y: f32| {
            f.put(Quad::rect(r.x, y, r.w, 1.0, t.line));
        };
        let body_y = r.y + HEAD_H;
        line(f, body_y);
        // the kinds
        let ka = Rect::new(r.x + 6.0, body_y + 6.0, KIND_W - 12.0, body_h - 12.0);
        kind_list(f, ka, s);
        f.put(Quad::rect(r.x + KIND_W, body_y + 1.0, 1.0, body_h, t.line));
        // the brushes
        let mut la = Rect::new(
            r.x + KIND_W + 8.0,
            body_y + 8.0,
            r.w - KIND_W - 16.0,
            body_h - 16.0,
        );
        if let Some(rid) = s.panel.picker.renaming.clone() {
            let y = bu::rename(f, s, &rid, Rect::new(la.x, la.y, la.w, 36.0)) + 8.0;
            la = Rect::new(la.x, y, la.w, (la.bottom() - y).max(0.0));
        }
        if !s.panel.picker.note.is_empty() {
            let l = f.lay_out(
                &s.panel.picker.note,
                &Style::body(12.0, t.subtle),
                Some(la.w),
            );
            f.put_text(&l, la.x, la.y);
            let y = la.y + l.height + 6.0;
            la = Rect::new(la.x, y, la.w, (la.bottom() - y).max(0.0));
        }
        brush_rows(f, la, s);
        // the foot
        let fy = body_y + 1.0 + body_h;
        line(f, fy);
        let mut y = fy + 10.0;
        let x = r.x + 12.0;
        let fw = r.w - 24.0;
        // Mode, on the right of the hoses (the Brush's only, #1169)
        if !eraser {
            // Mode, on the right of the hoses
            let shown = {
                let glaze = if br::glazes(s) { "" } else { " · Builds up" };
                format!("{}{glaze} ▾", s.panel.paint_blend.label())
            };
            let ml = f.lay_out(&shown, &Style::body(12.5, t.on_ink).weight(600), None);
            let row_h = crate::shell::hose_ui::ROW_H;
            let mb = Rect::new(
                x + fw - ml.width - 20.0,
                y + (row_h - 30.0) / 2.0,
                ml.width + 20.0,
                30.0,
            );
            let mlab = f.lay_out("Blend mode", &Style::body(12.5, t.label).weight(600), None);
            let mlx = mb.x - 12.0 - mlab.width;
            f.put_text(&mlab, mlx, y + (row_h - mlab.height) / 2.0);
            let mres = f.interact(id("panel/paint-blend"), mb);
            f.describe(
                "panel/paint-blend",
                krayumi_ui::a11y::Role::Button,
                &format!("Blend mode: {shown}"),
            );
            let bg = if mres.hovered {
                alpha(t.ink, 0.85)
            } else {
                t.ink
            };
            f.put(Quad::rect(mb.x, mb.y, mb.w, mb.h, bg).radius(8.0));
            f.put_text(&ml, mb.x + 10.0, mb.y + (mb.h - ml.height) / 2.0);
            if mres.clicked {
                let full = 12.0 + 26.0 + 32.0 * (brush::Blend::ALL.len() + 2) as f32 + 9.0 * 6.0;
                let (mw, mh) = (244.0, full.min(300.0).min(win.h - 16.0));
                let mx = (mb.right() - mw).max(win.x + 8.0);
                let my = if mb.bottom() + 6.0 + mh <= win.bottom() - 8.0 {
                    mb.bottom() + 6.0
                } else {
                    (mb.y - 6.0 - mh).max(win.y + 8.0)
                };
                f.open(panel::PAINT_BLEND_MENU, mx, my);
            }
            // the image hoses
            crate::shell::hose_ui::row(f, x, y, (mlx - 16.0 - x).max(120.0), s);
            y += row_h + 6.0;
        }
        // Smoothing
        let st = br::smoothing_of(s);
        // (the card says whose it is: just Smoothing, #1169)
        let label = "Smoothing";
        if let Some(u) = hslider(
            f,
            "panel/steady",
            Rect::new(x, y, fw, 24.0),
            label,
            &format!("{}%", (st * 100.0).round()),
            st,
            110.0,
        ) {
            br::set_smoothing(s, (u * 20.0).round() / 20.0);
        }
        y += 28.0;
        // Taper
        let tp = br::own_taper(s);
        let shown = if tp <= 0.0 {
            "Off".to_string()
        } else {
            format!("{} px", tp.round())
        };
        if let Some(u) = hslider(
            f,
            "panel/taper",
            Rect::new(x, y, fw, 24.0),
            "Taper",
            &shown,
            tp / 200.0,
            110.0,
        ) {
            br::set_taper(s, (u * 40.0).round() * 5.0);
        }
        // (a tap on its arrow is the card's own)
        let p = f.pointer();
        close = put_away(f, r) && !arrow.is_some_and(|a| a.contains(p.x, p.y));
    });
    if close {
        OPEN.with(|o| o.set(None));
    }
}

/// A brush row pressed (`pressed`), the pointer over row `over`: the drag (#1127) starts,
/// moves (a label follows the pointer, the set or Favourites under it ringed) and, let go,
/// keeps the brush where it's dropped.
fn brush_drag(f: &mut Frame, s: &mut State, pressed: Option<String>, over: Option<usize>) {
    let p = f.pointer();
    if let Some(id) = pressed
        && s.panel.picker.drag.is_none()
    {
        s.panel.picker.drag = Some(bu::BrushDrag {
            id,
            y0: p.y,
            moving: false,
        });
    }
    let Some(d) = s.panel.picker.drag.clone() else {
        return;
    };
    // what's under the pointer: a set or Favourites on the left
    let target = kinds(s).into_iter().map(|(k, ..)| k).find(|k| {
        (k == "favourites" || k.starts_with("set:"))
            && f.rect_of(&format!("corners/brush-kind/{k}"))
                .is_some_and(|r| r.contains(p.x, p.y))
    });
    if !p.down {
        s.panel.picker.drag = None;
        if d.moving {
            let at = if target.is_none() { over } else { None };
            if bu::drop_brush(s, &d.id, target.as_deref(), at) {
                s.panel.picker.note = match &target {
                    Some(k) => format!("{} kept in {}", br::name(&d.id), bu::category_name(s, k)),
                    None => String::new(),
                };
            }
        }
        return;
    }
    if !d.moving
        && (p.y - d.y0).abs() > 8.0
        && let Some(dr) = s.panel.picker.drag.as_mut()
    {
        dr.moving = true;
    }
    if s.panel.picker.drag.as_ref().is_some_and(|d| d.moving) {
        let t = f.theme();
        f.overlay(|f| {
            if let Some(r) = target
                .as_ref()
                .and_then(|k| f.rect_of(&format!("corners/brush-kind/{k}")))
            {
                f.put(
                    Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
                        .radius(12.0)
                        .border(2.5, t.coral),
                );
            }
            let l = f.lay_out(
                &br::name(&d.id),
                &Style::body(13.0, t.on_ink).weight(700),
                None,
            );
            let r = Rect::new(p.x + 12.0, p.y - 16.0, l.width + 20.0, 32.0);
            f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.9)).radius(10.0));
            f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
        });
        f.again_at(std::time::Instant::now());
    }
}

/// A brush kind's icon (24 × 24): kept, recent, yours, a set, or the category's.
fn kind_icon(key: &str) -> &'static str {
    match key {
        "favourites" => STAR,
        "recent" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M12 7v5l3 2",
        "mine" => "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8z M4 21c1-4 4-6 8-6s7 2 8 6",
        k if k.starts_with("set:") => "M4 6h16 M4 12h16 M4 18h10",
        "animation" => "M4 4h16v16H4z M9 4v16 M15 4v16",
        "pencils" => "M16 3l5 5L9 20H4v-5z",
        "inks" => "M12 3l6 9-6 9-6-9z M12 12v4",
        "markers" => "M7 16l9-9 3 3-9 9H7z M5 21h5",
        "charcoal" => "M5 18l11-11 3 3L8 21z M4 21h3",
        "airbrush" => "M7 19a3 3 0 1 0 6 0 3 3 0 0 0-6 0 M13 6h7 M13 9h5 M15 3h4",
        "paint" => "M6 3h12v6H6z M12 9v4 M10 13h4l-1 7h-2z",
        "watercolour" => "M12 3c3 5 7 8 7 12a7 7 0 0 1-14 0c0-4 4-7 7-12z",
        "blend" => "M4 15c3-6 6 2 9-4s4 0 7-3",
        "erasers" | "eraser:all" => "M8 20l-5-5 10-10 7 7-8 8z M14 20h6",
        "eraser:hard" => "M5 5h14v14H5z",
        "eraser:soft" => "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16z",
        "eraser:textured" => "M5 7h2 M11 5h2 M17 8h2 M7 12h2 M13 11h2 M5 17h2 M11 16h2 M17 15h2",
        _ => "M4 4h7v7H4z M13 13h7v7h-7z M15 4l5 5 M4 15l5 5",
    }
}

/// The kinds, a list that scrolls: a click opens one; a right-click, your sets' menu.
fn kind_list(f: &mut Frame, area: Rect, s: &mut State) {
    let t = f.theme();
    let ks = kinds(s);
    let searching = !s.panel.picker.query.trim().is_empty();
    let content = ks.len() as f32 * (KIND_H + 1.0);
    let mut pick: Option<String> = None;
    let mut menu: Option<(String, f32, f32)> = None;
    panel::list(
        f,
        "corners/brush-kinds",
        area,
        |_, _| content,
        |f, lr| {
            for (k, (key, name, count)) in ks.iter().enumerate() {
                let rr = Rect::new(lr.x, lr.y + k as f32 * (KIND_H + 1.0), lr.w, KIND_H);
                if rr.bottom() < area.y || rr.y > area.bottom() {
                    continue;
                }
                let wname = format!("corners/brush-kind/{key}");
                let res = f.interact(id(&wname), rr);
                f.describe(&wname, krayumi_ui::a11y::Role::Button, name);
                let on = !searching && s.panel.picker.category == *key;
                // (the one open: a solid accent fill, the design's, #1127)
                let fg = if on { t.on_coral } else { t.label };
                if on {
                    f.put(Quad::rect(rr.x, rr.y, rr.w, rr.h, t.coral).radius(12.0));
                } else if res.hovered {
                    f.put(Quad::rect(rr.x, rr.y, rr.w, rr.h, alpha(t.ink, 0.06)).radius(10.0));
                }
                f.icon(
                    kind_icon(key),
                    rr.x + 10.0,
                    rr.y + (KIND_H - 18.0) / 2.0,
                    18.0,
                    fg,
                );
                let nl = f.lay_out(name, &Style::body(13.0, fg).weight(600), None);
                let first = f.here();
                f.put_text(&nl, rr.x + 36.0, rr.y + (KIND_H - nl.height) / 2.0);
                f.clip_from(first, Rect::new(rr.x, rr.y, rr.w - 34.0, rr.h));
                if !count.is_empty() {
                    let cl = f.lay_out(
                        count,
                        &Style::body(12.0, if on { alpha(t.on_coral, 0.8) } else { t.subtle }),
                        None,
                    );
                    f.put_text(
                        &cl,
                        rr.right() - 10.0 - cl.width,
                        rr.y + (KIND_H - cl.height) / 2.0,
                    );
                }
                if res.clicked {
                    pick = Some(key.clone());
                }
                if res.context {
                    let p = f.pointer();
                    menu = Some((key.clone(), p.x, p.y));
                }
            }
        },
    );
    if let Some(k) = pick {
        s.panel.picker.category = k;
        s.panel.picker.query.clear();
    }
    if let Some((k, x, y)) = menu {
        // (a set right-clicked: it's the one the set menu acts on)
        if k.starts_with("set:") {
            s.panel.picker.category = k;
        }
        f.open(SET_MENU, x, y);
    }
}

/// The brushes of the kind open (or the search), as rows that scroll: a stroke drawn with
/// it, its name and kind. A click picks it; a right-click (or a hold) opens its menu.
fn brush_rows(f: &mut Frame, area: Rect, s: &mut State) {
    let t = f.theme();
    let ids = bu::shown(s);
    if ids.is_empty() {
        let text = match (
            s.panel.picker.query.trim().is_empty(),
            s.panel.picker.category.as_str(),
        ) {
            (false, _) => "No brushes match.",
            (_, "favourites") => "Right-click a brush and pick Add to favourites to keep it here.",
            (_, "recent") => "Brushes you pick show here.",
            (_, "mine") => {
                "Duplicate any brush to make it yours, or import brushes from another app with +."
            }
            _ => "No brushes here.",
        };
        let l = f.lay_out(text, &Style::body(13.0, t.subtle), Some(area.w));
        f.put_text(&l, area.x + 4.0, area.y + 8.0);
        return;
    }
    let picked = s.paint_brush().to_string();
    let content = ids.len() as f32 * (ROW_H + ROW_GAP) - ROW_GAP;
    let mut pending = false;
    let mut pick: Option<String> = None;
    let mut menu: Option<(String, f32, f32)> = None;
    let mut pressed: Option<String> = None;
    let mut over: Option<usize> = None;
    // (a drag that moved: its release isn't a click)
    let dragged = s.panel.picker.drag.as_ref().is_some_and(|d| d.moving);
    panel::list(
        f,
        "corners/brush-rows",
        area,
        |_, _| content,
        |f, lr| {
            for (k, bid) in ids.iter().enumerate() {
                let rr = Rect::new(lr.x, lr.y + k as f32 * (ROW_H + ROW_GAP), lr.w, ROW_H);
                // (only what's on screen: its picture is asked for then)
                if rr.bottom() < area.y || rr.y > area.bottom() {
                    continue;
                }
                let wname = format!("panel/brush/{bid}");
                let res = f.interact(id(&wname), rr);
                let name = br::name(bid);
                f.describe(&wname, krayumi_ui::a11y::Role::Button, &name);
                let on = *bid == picked;
                // the row: the paper the stroke is drawn on (white in either theme, as the
                // stroke shows truly on it); the picked one ringed in coral
                let paper = [1.0, 1.0, 1.0, 1.0];
                let row = Quad::rect(rr.x, rr.y, rr.w, rr.h, paper).radius(14.0);
                // (the chosen one: a solid accent fill round its paper, #1127)
                f.put(if on {
                    row.border(5.0, t.coral)
                } else if res.hovered {
                    row.border(2.0, alpha(t.ink, 0.35))
                } else {
                    row.border(1.0, t.line)
                });
                // the whole stroke across the row, as the app draws it (its own shape kept)
                let sh = ROW_H - 34.0;
                let sw = (sh * preview::WIDE_W as f32 / preview::WIDE_H as f32).min(rr.w - 24.0);
                let sh = sw * preview::WIDE_H as f32 / preview::WIDE_W as f32;
                let pr = Rect::new(rr.x + (rr.w - sw) / 2.0, rr.bottom() - 6.0 - sh, sw, sh);
                match preview::get_wide(bid) {
                    Some(px) => {
                        let key = format!(
                            "brush-wide/{bid}@{}",
                            if br::is_custom(bid) {
                                mine::generation()
                            } else {
                                0
                            }
                        );
                        f.picture_kept(&key, preview::WIDE_W, preview::WIDE_H, &px, pr);
                    }
                    None => pending = true,
                }
                // its name inside it, top left, and its kind beside
                let tx = rr.x + 14.0;
                let tw = (rr.right() - 34.0 - tx).max(0.0);
                let kind = br::bundled(bid).map_or_else(
                    || "My brushes".to_string(),
                    |b| {
                        // (an eraser: its feel, the set it's in under All erasers; the
                        // card says they're erasers and the credit is in its details,
                        // #1169)
                        if b.category == "erasers" {
                            let feel = bu::eraser_feel(&name);
                            return bu::ERASER_KINDS
                                .iter()
                                .find(|k| k.0.strip_prefix("eraser:") == Some(feel))
                                .map_or("", |k| k.1)
                                .to_string();
                        }
                        let c = br::categories()
                            .iter()
                            .find(|c| c.0 == b.category)
                            .map_or("", |c| c.1);
                        format!("{c} · {}", b.author)
                    },
                );
                let ink = [0.086, 0.086, 0.102, 1.0];
                // (one highlight, #1118, #1169: the ring marks the chosen one; its name
                // stays ink)
                let nl = f.lay_out(&name, &Style::body(13.5, ink).weight(700), None);
                let kl = f.lay_out(
                    &kind,
                    &Style::body(11.5, [0.37, 0.365, 0.39, 1.0]).weight(500),
                    None,
                );
                let first = f.here();
                f.put_text(&nl, tx, rr.y + 10.0);
                f.put_text(
                    &kl,
                    tx + nl.width + 10.0,
                    rr.y + 10.0 + (nl.height - kl.height) / 2.0,
                );
                f.clip_from(first, Rect::new(tx, rr.y, tw, 32.0));
                if br::is_favourite(s, bid) {
                    f.icon(STAR, rr.right() - 22.0, rr.y + 6.0, 12.0, t.coral);
                }
                // (a press starts a drag, once it moves, #1127; a click picks)
                if res.held && f.pointer().pressed {
                    pressed = Some(bid.clone());
                }
                // (only where the row shows: not over the card's head or foot)
                if rr.contains(f.pointer().x, f.pointer().y)
                    && area.contains(f.pointer().x, f.pointer().y)
                {
                    over = Some(k);
                }
                if res.clicked && !dragged {
                    pick = Some(bid.clone());
                }
                if res.context {
                    let p = f.pointer();
                    menu = Some((bid.clone(), p.x, p.y));
                }
            }
        },
    );
    brush_drag(f, s, pressed, over);
    let (_, drawing) = preview::take_new();
    if pending || drawing {
        // (pictures come off their thread: look again soon)
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(40));
    }
    if let Some(b) = pick {
        match s.panel.picker.combining.take() {
            // (combining: the brush picked runs along the first; the first again stops)
            Some(first) if first != b => bu::combine(s, &first, &b),
            Some(_) => s.panel.picker.note.clear(),
            None => br::pick(s, &b),
        }
    }
    if let Some((b, x, y)) = menu {
        s.panel.picker.menu_for = b;
        let sc = f.window();
        f.open(
            bu::BRUSH_MENU,
            x.min(sc.right() - 250.0),
            y.min(sc.bottom() - 300.0),
        );
    }
}

/// Where a menu `w` wide opened from button `b` on card `card` goes: beside the card, to
/// its left (or right, when there's no room on the left), level with the button; under
/// the button only when there's room on neither side (#1115).
fn beside(card: Rect, b: Rect, w: f32, win: Rect) -> (f32, f32) {
    if card.x - 8.0 - w >= win.x + 8.0 {
        (card.x - 8.0 - w, b.y)
    } else if card.right() + 8.0 + w <= win.right() - 8.0 {
        (card.right() + 8.0, b.y)
    } else {
        ((b.right() - w).max(win.x + 8.0), b.bottom() + 6.0)
    }
}

const STAR: &str = "M12 3l2.7 5.6 6.1.8-4.5 4.2 1.1 6.1L12 16.8l-5.4 2.9 1.1-6.1-4.5-4.2 6.1-.8Z";

fn new_brush_menu(f: &mut Frame, s: &mut State) {
    if !f.is_open(NEW_BRUSH_MENU) {
        return;
    }
    let Some(item) = f.menu(NEW_BRUSH_MENU, |m| {
        m.head("+ New");
        for i in [
            NEW_BRUSH,
            IMPORT_BRUSHES,
            TEXTURE,
            HOSE_PICTURE,
            HOSE_SHEET,
            HOSE_GIH,
        ] {
            m.item(i, "");
        }
    }) else {
        return;
    };
    match item.as_str() {
        NEW_BRUSH => s.panel.picker.creator = Some(crate::shell::creator::Creator::new(None)),
        IMPORT_BRUSHES => bu::start_import(s),
        TEXTURE => s.panel.picker.texture.open = true,
        HOSE_PICTURE | HOSE_SHEET | HOSE_GIH => {
            let from = s.hose.as_deref().and_then(crate::shell::engine::hose::find);
            s.dialogs.hose.show(from.as_ref());
        }
        _ => {}
    }
}

fn set_menu(f: &mut Frame, s: &mut State) {
    if !f.is_open(SET_MENU) {
        return;
    }
    let open_set = bu::open_set(s);
    let Some(item) = f.menu(SET_MENU, |m| {
        m.head("Your sets");
        m.item(bu::NEW_SET, "");
        if open_set.is_some() {
            m.item(bu::RENAME_SET, "");
            m.item(bu::EXPORT_SET, "");
            m.danger(bu::DELETE_SET, "");
        }
    }) else {
        return;
    };
    bu::set_action(s, &item);
}

// ---- Colour ----

const PAD: f32 = 12.0;
const GAP: f32 = 10.0;
const TABS: [&str; 5] = ["Square", "Wheel", "Sliders", "Mixer", "Palettes"];
/// Their icons, as the approved Colour card's.
const COLOUR_TAB_ICONS: [&str; 5] = [
    "M4 4h16v16H4z",
    "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z",
    "M4 7h16 M4 12h16 M4 17h16",
    "M4 15c3-6 6 2 9-4s4 0 7-3",
    "M4 4h7v7H4z M13 4h7v7h-7z M4 13h7v7H4z",
];

fn colour(f: &mut Frame, win: Rect, right: f32, top: f32, bottom: f32, s: &mut State) {
    let w = COLOUR_W.min(win.w - 32.0);
    // (down over the timeline when the canvas is short: never cut with its rows spilling out)
    let room = (win.bottom() - 8.0 - top).max(bottom - top).max(300.0);
    // (its height: measured as it's drawn, kept for the next pass)
    thread_local! {
        static H: Cell<f32> = const { Cell::new(560.0) };
    }
    let whole = H.with(|c| c.get());
    let h = whole.min(room);
    let r = Rect::new((right - w).max(win.x + 16.0), top, w, h);
    let mut close = false;
    let mut used = h;
    s.panel.cards_shown.push(r);
    f.overlay(|f| {
        // (a tap outside it puts it away and goes on to what's there: on the canvas it
        // starts the stroke or the tool at once, no second tap)
        crate::shell::corners::own(f, r);
        f.name_rect("window/Colour card", r);
        // (it slides its own way)
        f.own_motion();
        card_back(f, r);
        // (the zoom and Help keep out from under it)
        crate::shell::kit::card_seen(r);
        used = colour_sheet(f, r, whole, s);
        close = put_away(f, r);
    });
    H.with(|c| c.set(used));
    if close {
        OPEN.with(|o| o.set(None));
    }
}

/// The Colour card's page in the card `r`, `whole` tall as last measured: scrolling inside
/// when the window is too short for it. How tall it is.
fn colour_sheet(f: &mut Frame, r: Rect, whole: f32, s: &mut State) -> f32 {
    if whole <= r.h + 0.5 {
        return colour_page(f, r, r.h, s);
    }
    let mut used = whole;
    f.column_in(r, 0.0, |f| {
        f.scroll_area("corners/colour-page", r.h, whole, |f| {
            let l = f.alloc(0.0, whole);
            used = colour_page(f, Rect::new(l.x, l.y, r.w, whole), whole, s);
        })
    });
    used
}

/// What the Colour card holds, in `r` (`h` tall now): how tall it needs to be.
fn colour_page(f: &mut Frame, r: Rect, h: f32, s: &mut State) -> f32 {
    let x = r.x + PAD;
    let cw = r.w - 2.0 * PAD;
    let mut y = r.y + PAD;
    if s.grey.on {
        // a greyscale project: the value strip and scale
        y += crate::shell::colour_values::grey_view(f, x, y, cw, s) + GAP;
    } else {
        y += tabs(f, x, y, cw, s) + GAP;
        // the mixer, in the card (no window of its own, far away)
        if MIXER.with(|m| m.get()) {
            y += crate::shell::mixer_ui::page(f, x, y, cw, s);
            return y + PAD - r.y;
        }
        if PALETTES.with(|p| p.get()) {
            all_palettes(f, Rect::new(x, y, cw, (r.bottom() - PAD - y).max(0.0)), s);
            return h.max(420.0);
        }
        y += picker(f, x, y, cw, s) + GAP;
    }
    y += colour_row(f, x, y, cw, s) + GAP;
    y += recent(f, x, y, cw, s);
    y += palette(f, x, y, cw, s) + GAP;
    y += buttons(f, x, y, cw, s);
    if HARMONY.with(|c| c.get()) && !s.grey.on {
        y += GAP;
        y += panel::harmony_row(f, x, y, cw, s) + 8.0;
        y += panel::shading_row(f, x, y, cw, s);
    }
    y + PAD - r.y
}

/// Square | Wheel | Sliders | Mixer | Palettes. Returns its height.
fn tabs(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let t = f.theme();
    // (icon tiles, as the approved pop-ups' tabs)
    let h = 64.0;
    f.put(Quad::rect(x, y, w, h, t.tablist).radius(14.0));
    let palettes = PALETTES.with(|p| p.get());
    let mixer = MIXER.with(|m| m.get());
    let picked = if mixer {
        3
    } else if palettes {
        4
    } else if s.settings.colour_values {
        2
    } else {
        usize::from(s.settings.colour_wheel)
    };
    let tw = (w - 6.0) / TABS.len() as f32;
    for (k, name) in TABS.iter().enumerate() {
        let r = Rect::new(x + 3.0 + k as f32 * tw, y + 3.0, tw, h - 6.0);
        let wname = format!("corners/colour-tab/{name}");
        let res = f.interact(id(&wname), r);
        f.describe(&wname, krayumi_ui::a11y::Role::Tab, name);
        // (one highlight: the page shown)
        let on = k == picked;
        let fg = if on { t.on_ink } else { t.label };
        if on {
            f.put(Quad::rect(r.x, r.y, r.w, r.h, t.ink).radius(11.0));
        } else if res.hovered {
            f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.06)).radius(11.0));
        }
        let l = f.lay_out(name, &Style::body(11.5, fg).weight(600), None);
        let top = r.y + (r.h - 24.0 - l.height) / 2.0;
        f.icon(COLOUR_TAB_ICONS[k], r.x + (r.w - 20.0) / 2.0, top, 20.0, fg);
        f.put_text(&l, r.x + (r.w - l.width) / 2.0, top + 24.0);
        if res.clicked {
            MIXER.with(|m| m.set(k == 3));
            match k {
                3 => {
                    PALETTES.with(|p| p.set(false));
                    // (the mixer's window, if it was open: the card's page is it now)
                    s.mixer.open = false;
                }
                4 => PALETTES.with(|p| p.set(true)),
                _ => {
                    PALETTES.with(|p| p.set(false));
                    s.settings.colour_values = k == 2;
                    if k < 2 {
                        s.settings.colour_wheel = k == 1;
                    }
                    if k == 2 {
                        crate::shell::tour::did(s, "act:Colour values");
                    }
                }
            }
        }
    }
    h
}

/// The picker: the square and its hue, the wheel, or the sliders. Returns its height.
fn picker(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    if s.settings.colour_values {
        return crate::shell::colour_values::view(f, x, y, w, s);
    }
    if s.settings.colour_wheel {
        return crate::shell::gamut_ui::wheel(f, x, y, w, 196.0 + 40.0, s);
    }
    square(f, x, y, w, 196.0, s)
}

/// The square (saturation and brightness) and the hue strip down its right, `h` tall.
fn square(f: &mut Frame, x: f32, y: f32, w: f32, h: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let field = Rect::new(x, y, w - 30.0, h);
    let res = f.interact(id("panel/field"), field);
    let [h0, sat0, val0] = rgb_to_hsv(s.colour);
    if sat0 > 0.25 && val0 > 0.2 {
        s.panel.hue = h0;
    }
    if res.held {
        let p = f.pointer();
        let sat = ((p.x - field.x) / field.w).clamp(0.0, 1.0);
        let val = 1.0 - ((p.y - field.y) / field.h).clamp(0.0, 1.0);
        let c = hsv_to_rgb(s.panel.hue, sat, val);
        if c != s.colour {
            s.colour = c;
            s.colour_name = hex_name(c);
        }
    }
    panel::draw_field(f, field, s.panel.hue);
    let [_, sat, val] = rgb_to_hsv(s.colour);
    let (kx, ky) = (
        (field.x + sat * field.w).clamp(field.x + 9.0, field.right() - 9.0),
        (field.y + (1.0 - val) * field.h).clamp(field.y + 9.0, field.bottom() - 9.0),
    );
    let k = 16.0;
    f.put(
        Quad::rect(kx - k / 2.0, ky - k / 2.0, k, k, s.colour)
            .radius(k / 2.0)
            .border(2.5, [1.0; 4]),
    );
    f.put(
        Quad::rect(
            kx - k / 2.0 - 1.0,
            ky - k / 2.0 - 1.0,
            k + 2.0,
            k + 2.0,
            [0.0; 4],
        )
        .radius(k / 2.0 + 1.0)
        .border(1.0, alpha(t.ink, 0.3)),
    );
    // the hue: a strip down the right
    let strip = Rect::new(field.right() + 10.0, y, 20.0, h);
    let hres = f.interact(id("corners/hue"), strip);
    f.describe("corners/hue", krayumi_ui::a11y::Role::Slider, "Hue");
    let steps = 48;
    for i in 0..steps {
        let a = i as f32 / steps as f32;
        let sy = strip.y + a * strip.h;
        f.put(Quad::rect(
            strip.x,
            sy,
            strip.w,
            strip.h / steps as f32 + 0.5,
            hsv_to_rgb(a * 360.0, 1.0, 1.0),
        ));
    }
    f.put(
        Quad::rect(strip.x, strip.y, strip.w, strip.h, [0.0; 4])
            .radius(6.0)
            .border(1.0, alpha(t.ink, 0.15)),
    );
    if hres.held {
        let a = ((f.pointer().y - strip.y) / strip.h).clamp(0.0, 0.999);
        s.panel.hue = a * 360.0;
        let c = hsv_to_rgb(s.panel.hue, sat.max(0.02), val.max(0.02));
        if c != s.colour {
            s.colour = c;
            s.colour_name = hex_name(c);
        }
    }
    let hy = strip.y + (s.panel.hue / 360.0).clamp(0.0, 1.0) * strip.h;
    f.put(
        Quad::rect(strip.x - 2.0, hy - 3.0, strip.w + 4.0, 6.0, [0.0; 4])
            .radius(3.0)
            .border(2.0, [1.0; 4]),
    );
    h
}

/// The colour, the one before it (a click swaps back), its hex code, the gamut mask.
fn colour_row(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let h = 34.0;
    let c = s.colour;
    f.put(
        Quad::rect(x, y + 1.0, 32.0, 32.0, [c[0], c[1], c[2], 1.0])
            .radius(16.0)
            .border(1.0, alpha(t.ink, 0.2)),
    );
    let pr = Rect::new(x + 40.0, y + 6.0, 22.0, 22.0);
    let res = f.interact(id("corners/previous-colour"), pr);
    f.describe(
        "corners/previous-colour",
        krayumi_ui::a11y::Role::Button,
        crate::shell::colour_values::PREVIOUS,
    );
    let b = s.colour_before;
    f.put(
        Quad::rect(pr.x, pr.y, pr.w, pr.h, [b[0], b[1], b[2], 1.0])
            .radius(11.0)
            .border(if res.hovered { 2.0 } else { 1.0 }, alpha(t.ink, 0.25)),
    );
    if res.hovered {
        f.tooltip(
            id("corners/previous-colour"),
            "The colour before: tap to swap back (X)",
            pr,
        );
    }
    if res.clicked {
        crate::shell::colour_values::swap_previous(s);
    }
    // the gamut mask, on the right
    let label = match &s.gamut {
        Some(m) => format!("{} ▾", m.name),
        None => "Gamut ▾".to_string(),
    };
    let gl = f.lay_out(&label, &Style::body(12.0, t.ink).weight(600), None);
    let gr = Rect::new(x + w - gl.width - 20.0, y + 2.0, gl.width + 20.0, 30.0);
    let gres = f.interact(id("panel/gamut"), gr);
    f.describe("panel/gamut", krayumi_ui::a11y::Role::Button, "Gamut mask");
    f.put(
        Quad::rect(
            gr.x,
            gr.y,
            gr.w,
            gr.h,
            if gres.hovered {
                alpha(t.ink, 0.1)
            } else {
                t.tablist
            },
        )
        .radius(9.0),
    );
    f.put_text(&gl, gr.x + 10.0, gr.y + (gr.h - gl.height) / 2.0);
    if gres.clicked && !s.grey.on {
        let n = crate::shell::gamut_ui::menu_items(s).len() as f32;
        let sc = f.window();
        let (mw, mh) = (240.0, (12.0 + 26.0 + 32.0 * n).min(sc.h - 16.0));
        f.open(
            crate::shell::gamut_ui::MENU,
            (gr.right() - mw).max(sc.x + 8.0),
            gr.bottom().min(sc.bottom() - 8.0 - mh) + 4.0,
        );
    }
    if f.is_open(crate::shell::gamut_ui::MENU) {
        let items = crate::shell::gamut_ui::menu_items(s);
        if let Some(item) = f.menu(crate::shell::gamut_ui::MENU, |m| {
            m.head("Gamut mask");
            for (text, hint) in &items {
                if text == "-" {
                    m.separator();
                } else {
                    m.item(text, hint);
                }
            }
        }) {
            crate::shell::gamut_ui::picked(s, &item);
        }
    }
    // the hex code, between
    let fx = pr.right() + 8.0;
    let fw = (gr.x - 8.0 - fx).max(60.0);
    let name = "panel/hex";
    if !f.has_focus(name) {
        s.panel.hex = hex_name(s.colour);
    }
    let mut v = std::mem::take(&mut s.panel.hex);
    let mut changed = false;
    f.row_in(Rect::new(fx, y, fw, h), 0.0, |f| {
        changed = f.text_field(name, &mut v, "#rrggbb", fw).changed;
    });
    if v.chars().count() > 7 {
        v = v.chars().take(7).collect();
    }
    if changed && let Some(c) = crate::settings::parse_hex(&v) {
        let c = [c[0], c[1], c[2], 1.0];
        if c != s.colour {
            s.colour = c;
            s.colour_name = hex_name(c);
        }
    }
    if f.has_focus(name) && (f.take_key("Return", false) || f.take_key("KP_Enter", false)) {
        f.unfocus();
    }
    s.panel.hex = v;
    h
}

/// "Recent" and the colours painted with lately. Returns its height (none without any).
fn recent(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let recent: Vec<[f32; 4]> = s
        .settings
        .recent_colours
        .iter()
        .filter_map(|c| crate::settings::parse_hex(c).map(|c| [c[0], c[1], c[2], 1.0]))
        .collect();
    if recent.is_empty() {
        return 0.0;
    }
    let l = f.lay_out("Recent", &Style::body(12.0, t.label).weight(600), None);
    f.put_text(&l, x, y);
    let dy = y + l.height + 6.0;
    let d = 26.0;
    for (k, col) in recent.iter().enumerate() {
        let r = Rect::new(x + k as f32 * (d + 6.0), dy, d, d);
        if r.right() > x + w {
            break;
        }
        let wname = format!("panel/recent/{k}");
        let res = f.interact(id(&wname), r);
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, *col)
                .radius(d / 2.0)
                .border(if res.hovered { 2.0 } else { 0.0 }, alpha(t.ink, 0.3)),
        );
        if res.hovered {
            f.tooltip(id(&wname), &hex_name(*col), r);
        }
        if res.clicked {
            s.colour = *col;
            s.colour_name = hex_name(*col);
        }
    }
    dy + d + GAP - y
}

/// The palette: its name, how many colours and ⋯ (its menu), the colours 8 a row (a click
/// paints with one, a right-click opens its menu) and + (adds the colour painted with).
fn palette(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let hh = 22.0;
    let n = s.palette.len();
    // ⋯ on the right
    let mr = Rect::new(x + w - 26.0, y, 26.0, hh);
    let mres = f.interact(id("panel/palette-menu-button"), mr);
    f.describe(
        "panel/palette-menu-button",
        krayumi_ui::a11y::Role::Button,
        "Palette menu",
    );
    if mres.hovered {
        f.put(Quad::rect(mr.x, mr.y, mr.w, mr.h, alpha(t.ink, 0.08)).radius(6.0));
    }
    let dots = f.lay_out("⋯", &Style::body(14.0, t.subtle).weight(700), None);
    f.put_text(
        &dots,
        mr.x + (mr.w - dots.width) / 2.0,
        mr.y + (hh - dots.height) / 2.0,
    );
    panel::context_menu(
        f,
        s,
        panel::PALETTE_MENU,
        mr,
        0,
        mres.clicked || mres.context,
    );
    let note = format!("{n} colour{}", if n == 1 { "" } else { "s" });
    let nl = f.lay_out(&note, &Style::body(12.0, t.subtle), None);
    f.put_text(&nl, mr.x - 4.0 - nl.width, y + (hh - nl.height) / 2.0);
    let name_r = Rect::new(x, y, (mr.x - 12.0 - nl.width - x).max(40.0), hh);
    if let Some(what @ (Renaming::Palette | Renaming::Colour(_))) = s.panel.renaming {
        panel::rename_field(f, s, what, Rect::new(name_r.x, y - 4.0, name_r.w, 30.0));
    } else {
        let res = f.interact(id("panel/palette-name"), name_r);
        panel::context_menu(f, s, panel::PALETTE_MENU, name_r, 0, res.context);
        let l = f.lay_out(
            &s.palette_name,
            &Style::body(13.0, t.ink).weight(700),
            Some(name_r.w),
        );
        f.put_text(&l, x, y + (hh - l.height) / 2.0);
    }
    // the colours, 8 a row, and +
    let gy = y + hh + 8.0;
    let gap = 6.0;
    let cols = 8usize;
    let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = 30.0;
    let picked = hex_name(s.colour);
    // (one swatch highlighted: the first of the colour, though others match it, #1118)
    let first_on = s.palette.iter().position(|(_, c)| hex_name(*c) == picked);
    for i in 0..=n {
        let (c, row) = (i % cols, i / cols);
        let r = Rect::new(
            x + c as f32 * (cw + gap),
            gy + row as f32 * (ch + gap),
            cw,
            ch,
        );
        if i == n {
            let res = f.interact(id("corners/palette-add"), r);
            f.describe(
                "corners/palette-add",
                krayumi_ui::a11y::Role::Button,
                "Add the colour you're painting with",
            );
            f.put(
                Quad::rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    if res.hovered {
                        alpha(t.ink, 0.06)
                    } else {
                        [0.0; 4]
                    },
                )
                .radius(8.0)
                .border(1.5, alpha(t.ink, 0.3)),
            );
            let l = f.lay_out("+", &Style::body(16.0, t.subtle).weight(600), None);
            f.put_text(
                &l,
                r.x + (r.w - l.width) / 2.0,
                r.y + (r.h - l.height) / 2.0,
            );
            if res.hovered {
                f.tooltip(
                    id("corners/palette-add"),
                    "Add the colour you're painting with",
                    r,
                );
            }
            if res.clicked {
                s.actions.push(Action::Other("Palette: add".into()));
            }
            continue;
        }
        let (cname, col) = s.palette[i].clone();
        let wname = format!("panel/swatch/{i}");
        let res = f.interact(id(&wname), r);
        f.describe(&wname, krayumi_ui::a11y::Role::Button, &cname);
        panel::context_menu(f, s, panel::COLOUR_MENU, r, i, res.context);
        let on = first_on == Some(i);
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, [col[0], col[1], col[2], 1.0])
                .radius(8.0)
                .border(1.0, alpha(t.ink, 0.12)),
        );
        if on || res.hovered {
            f.put(
                Quad::rect(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, [0.0; 4])
                    .radius(10.0)
                    .border(2.0, if on { t.ink } else { alpha(t.ink, 0.4) }),
            );
        }
        if res.hovered {
            f.tooltip(id(&wname), &format!("{cname} · {}", hex_name(col)), r);
        }
        if res.clicked {
            panel::pick_colour(s, i);
        }
    }
    let rows = (n + 1).div_ceil(cols) as f32;
    hh + 8.0 + rows * (ch + gap) - gap
}

/// The buttons: "+ New palette", the harmony (shows the colours that go with this one),
/// the colour-blind view. Returns its height.
fn buttons(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    use crate::shell::palettes::HARMONIES;
    let (r, new) = chip(f, "corners/new-palette", x, y, "+ New palette", true);
    if new {
        s.actions.push(Action::Other("Palette: new".into()));
    }
    let mut cx = r.right() + 6.0;
    let mut cy = y;
    let (_, hname, _) = HARMONIES[s.panel.harmony % HARMONIES.len()];
    let open = HARMONY.with(|c| c.get());
    let label = format!("{hname} {}", if open { "⌄" } else { "›" });
    if !s.grey.on {
        let (hr, clicked) = chip(f, "corners/harmony", cx, cy, &label, false);
        if clicked {
            HARMONY.with(|c| c.set(!open));
        }
        cx = hr.right() + 6.0;
    }
    use colour::vision::Vision;
    let blind = s.look.vision != Vision::Normal;
    let text = "Colour-blind view";
    let tw = f
        .lay_out(text, &Style::body(12.0, [0.0; 4]).weight(600), None)
        .width
        + 20.0;
    if cx + tw > x + w {
        cx = x;
        cy += 34.0;
    }
    let (_, clicked) = chip(f, "corners/colour-blind", cx, cy, text, blind);
    if clicked {
        s.look.vision = if blind {
            Vision::Normal
        } else {
            Vision::Deuteranopia
        };
    }
    cy + 28.0 - y
}

/// The Palettes tab: every palette (the project's, the ones picked before, the app's), a
/// click on a colour paints with it.
fn all_palettes(f: &mut Frame, area: Rect, s: &mut State) {
    let t = f.theme();
    let others = panel::recent_palettes(s);
    let mut groups: Vec<crate::shell::palettes::NamedPalette> =
        vec![(s.palette_name.clone(), s.palette.clone())];
    for &i in &others {
        if let Some(p) = s.palettes.get(i) {
            groups.push(p.clone());
        }
    }
    for (n, cols) in &s.settings.app_palettes {
        groups.push((
            n.clone(),
            cols.iter()
                .filter_map(|(cn, h)| {
                    crate::settings::parse_hex(h).map(|c| (cn.clone(), [c[0], c[1], c[2], 1.0]))
                })
                .collect(),
        ));
    }
    let d = 24.0;
    let gap = 6.0;
    let per = (((area.w - 10.0 + gap) / (d + gap)).floor() as usize).max(1);
    let heights: Vec<f32> = groups
        .iter()
        .map(|(_, c)| 22.0 + 4.0 + c.len().div_ceil(per).max(1) as f32 * (d + gap) + 8.0)
        .collect();
    let total: f32 = heights.iter().sum();
    let mut pick: Option<(String, [f32; 4])> = None;
    panel::list(
        f,
        "corners/palettes",
        area,
        |_, _| total,
        |f, lr| {
            let mut y = lr.y;
            for (gi, (name, cols)) in groups.iter().enumerate() {
                let l = f.lay_out(name, &Style::body(13.0, t.ink).weight(700), Some(lr.w));
                f.put_text(&l, lr.x, y + (22.0 - l.height) / 2.0);
                let gy = y + 26.0;
                for (ci, (cname, col)) in cols.iter().enumerate() {
                    let r = Rect::new(
                        lr.x + (ci % per) as f32 * (d + gap),
                        gy + (ci / per) as f32 * (d + gap),
                        d,
                        d,
                    );
                    let wname = format!("corners/palettes/{gi}/{ci}");
                    let res = f.interact(id(&wname), r);
                    f.put(
                        Quad::rect(r.x, r.y, r.w, r.h, *col)
                            .radius(6.0)
                            .border(if res.hovered { 2.0 } else { 1.0 }, alpha(t.ink, 0.2)),
                    );
                    if res.hovered {
                        f.tooltip(id(&wname), cname, r);
                    }
                    if res.clicked {
                        pick = Some((cname.clone(), *col));
                    }
                }
                y += heights[gi];
            }
        },
    );
    if let Some((n, c)) = pick {
        s.colour = c;
        s.colour_name = n;
    }
}

// ---- Layers ----

/// Simple mode's card is the design's "Layers and colour": the colour over the layers.
pub const SIMPLE_W: f32 = 374.0;
const SIMPLE_FIELD_H: f32 = 70.0;

/// Simple mode's colour over the layers: a small square and hue, the palette as chips and
/// +. Returns its height.
fn simple_colour(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let h = square(f, x, y, w, SIMPLE_FIELD_H, s) + 8.0;
    let d = 28.0;
    let gap = 6.0;
    let per = (((w + gap) / (d + gap)).floor() as usize).max(1);
    let n = s.palette.len();
    let picked = hex_name(s.colour);
    // (one swatch highlighted: the first of the colour, though others match it, #1118)
    let first_on = s.palette.iter().position(|(_, c)| hex_name(*c) == picked);
    for i in 0..=n {
        let r = Rect::new(
            x + (i % per) as f32 * (d + gap),
            y + h + (i / per) as f32 * (d + gap),
            d,
            d,
        );
        if i == n {
            let res = f.interact(id("corners/palette-add"), r);
            f.put(
                Quad::rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    if res.hovered {
                        alpha(t.ink, 0.06)
                    } else {
                        t.tablist
                    },
                )
                .radius(9.0),
            );
            let l = f.lay_out("+", &Style::body(15.0, t.ink).weight(600), None);
            f.put_text(
                &l,
                r.x + (r.w - l.width) / 2.0,
                r.y + (r.h - l.height) / 2.0,
            );
            if res.hovered {
                f.tooltip(
                    id("corners/palette-add"),
                    "Add the colour you're painting with",
                    r,
                );
            }
            if res.clicked {
                s.actions.push(Action::Other("Palette: add".into()));
            }
            continue;
        }
        let (cname, col) = s.palette[i].clone();
        let wname = format!("panel/swatch/{i}");
        let res = f.interact(id(&wname), r);
        panel::context_menu(f, s, panel::COLOUR_MENU, r, i, res.context);
        f.put(Quad::rect(r.x, r.y, r.w, r.h, [col[0], col[1], col[2], 1.0]).radius(9.0));
        let on = first_on == Some(i);
        if on || res.hovered {
            f.put(
                Quad::rect(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, [0.0; 4])
                    .radius(11.0)
                    .border(2.0, if on { t.ink } else { alpha(t.ink, 0.4) }),
            );
        }
        if res.hovered {
            f.tooltip(id(&wname), &cname, r);
        }
        if res.clicked {
            panel::pick_colour(s, i);
        }
    }
    h + (n + 1).div_ceil(per) as f32 * (d + gap) - gap
}

fn layers(f: &mut Frame, win: Rect, right: f32, top: f32, bottom: f32, s: &mut State) {
    let simple = crate::shell::mode::simple(&s.settings);
    let w = if simple { SIMPLE_W } else { LAYERS_W }.min(win.w - 32.0);
    // (Simple: the colour's height, measured as it's drawn, kept for the next pass)
    thread_local! {
        static COLOUR_H: Cell<f32> = const { Cell::new(150.0) };
    }
    let colour_h = if simple {
        COLOUR_H.with(|c| c.get()) + GAP
    } else {
        0.0
    };
    let picks = panel::picked_layers(s).len();
    let foot_h = if picks > 1 { panel::PICKED_BAR_H } else { 24.0 };
    let rows_h: f32 = s.layers.len() as f32 * 50.0 + s.groups.len() as f32 * 44.0;
    let room = (bottom - top).max(260.0);
    let list_h = rows_h.clamp(
        50.0,
        (room - 2.0 * PAD - 40.0 - colour_h - foot_h - 2.0 * GAP).max(50.0),
    );
    let h = PAD + 32.0 + 8.0 + colour_h + list_h + GAP + foot_h + PAD;
    let r = Rect::new((right - w).max(win.x + 16.0), top, w, h);
    let mut close = false;
    s.panel.cards_shown.push(r);
    f.overlay(|f| {
        // (a tap outside it puts it away and goes on to what's there: on the canvas it
        // starts the stroke or the tool at once, no second tap)
        crate::shell::corners::own(f, r);
        f.name_rect("window/Layer card", r);
        // (it slides its own way)
        f.own_motion();
        card_back(f, r);
        let t = f.theme();
        if s.panel.renaming.is_none()
            && !f.typing()
            && f.take_key("F2", false)
            && let Some(tr) = s.sheet.tracks.get(s.active_layer)
        {
            let lid = tr.layer;
            panel::start_rename(s, Renaming::Layer(lid));
        }
        let x = r.x + PAD;
        let cw = r.w - 2.0 * PAD;
        let title = if simple {
            "Layers and colour"
        } else {
            "Layers"
        };
        let hl = f.lay_out(title, &Style::body(15.0, t.ink).weight(700), None);
        f.put_text(&hl, x, r.y + PAD + (32.0 - hl.height) / 2.0);
        if picks > 1 {
            let pl = f.lay_out(
                &format!("{picks} picked"),
                &Style::body(12.0, t.subtle),
                None,
            );
            f.put_text(
                &pl,
                x + hl.width + 10.0,
                r.y + PAD + (32.0 - pl.height) / 2.0,
            );
        }
        // + adds a layer at once; ▾ beside it, the other kinds (#1116)
        let pr = Rect::new(r.right() - PAD - 32.0, r.y + PAD, 32.0, 32.0);
        if plus(f, "panel/new-layer", pr, "New layer (Ctrl+Shift+N)") {
            s.actions.push(Action::NewLayer);
        }
        let kr = Rect::new(pr.x - 6.0 - 32.0, pr.y, 32.0, 32.0);
        let kres = f.interact(id(NEW_LAYER_KINDS), kr);
        f.describe(
            NEW_LAYER_KINDS,
            krayumi_ui::a11y::Role::Button,
            "Add a layer of another kind",
        );
        let kinds_open = f.is_open(NEW_LAYER_MENU);
        if kinds_open || kres.hovered {
            f.put(
                Quad::rect(
                    kr.x,
                    kr.y,
                    kr.w,
                    kr.h,
                    alpha(t.ink, if kinds_open { 0.14 } else { 0.08 }),
                )
                .radius(10.0),
            );
        }
        f.icon_stroked("M6 9l6 6 6-6", kr.x + 7.0, kr.y + 7.0, 18.0, t.ink, 2.4);
        if kres.hovered {
            f.tooltip(id(NEW_LAYER_KINDS), "Add a layer of another kind", kr);
        }
        if kres.clicked {
            // (from its button, as a popover comes, #1167, the owner's choice over #1115's
            // beside-the-card: under ▾, its right edge on the button's, kept in the window;
            // pressed again, put away)
            if kinds_open {
                f.close();
            } else {
                // (its width as it last showed, else about)
                let mw = f
                    .rect_of(&format!("{NEW_LAYER_MENU}/menu"))
                    .map_or(NEW_LAYER_MENU_W, |m| m.w);
                let x = (kr.right() - mw)
                    .min(win.right() - mw - 8.0)
                    .max(win.x + 8.0);
                f.open(NEW_LAYER_MENU, x, kr.bottom() + 6.0);
            }
        }
        let mut ly = r.y + PAD + 32.0 + 8.0;
        if simple {
            let ch = simple_colour(f, x, ly, cw, s);
            COLOUR_H.with(|c| c.set(ch));
            ly += ch + GAP;
        }
        let la = Rect::new(x, ly, cw, list_h);
        panel::in_card_style(|| panel::layer_list(f, s, la, 46.0, 40.0, 4.0));
        // the chosen layer pressed again: its options beside the card (#1129)
        if let Some(i) = s.panel.options_for.take()
            && let Some(row) = f.rect_of(&format!("panel/layer/{i}"))
        {
            let (mx, my) = beside(r, row, 250.0, win);
            s.panel.menu_for = i;
            f.open(panel::LAYER_MENU, mx, my);
        }
        let fy = la.bottom() + GAP;
        if picks > 1 {
            panel::picked_bar(f, s, Rect::new(x, fy, cw, foot_h));
        } else {
            // the opacity: the picked group's, else the active layer's
            let picked_group = s
                .panel
                .group
                .and_then(|g| s.groups.iter().position(|x| x.id == g));
            let sr = Rect::new(x, fy, cw, 24.0);
            if let Some(gi) = picked_group {
                let o = s.groups[gi].opacity;
                if let Some(u) = hslider(
                    f,
                    "panel/group-opacity",
                    sr,
                    "Opacity",
                    &format!("{}%", (o * 100.0).round()),
                    o,
                    68.0,
                ) {
                    s.groups[gi].opacity = (u * 100.0).round() / 100.0;
                }
            } else if let Some(o) = s.sheet.tracks.get(s.active_layer).map(|t| t.opacity)
                && let Some(u) = hslider(
                    f,
                    "panel/layer-opacity",
                    sr,
                    "Opacity",
                    &format!("{}%", (o * 100.0).round()),
                    o,
                    68.0,
                )
                && let Some(tr) = s.sheet.tracks.get_mut(s.active_layer)
            {
                tr.opacity = (u * 100.0).round() / 100.0;
            }
        }
        // (a layer being dragged: the card stays, the press began inside it)
        close = put_away(f, r) && s.panel.drag.is_none();
    });
    if close {
        OPEN.with(|o| o.set(None));
    }
}

pub(crate) const NEW_LAYER: &str = "New layer";
const NEW_LINE: &str = "New vector layer";
const NEW_ADJUST: &str = "New adjustment layer";
const NEW_GROUP: &str = "New group";

fn new_layer_menu(f: &mut Frame, s: &mut State) {
    if !f.is_open(NEW_LAYER_MENU) {
        return;
    }
    let Some(item) = f.menu(NEW_LAYER_MENU, |m| {
        m.head("+ New layer");
        m.item(NEW_LAYER, "Ctrl+Shift+N");
        m.item(NEW_LINE, "");
        m.item(panel::FILL_NEW, "");
        m.item(panel::TONE_NEW, "");
        m.item(NEW_ADJUST, "");
        m.item(NEW_GROUP, "");
    }) else {
        return;
    };
    let i = s.active_layer;
    match item.as_str() {
        NEW_LAYER => s.actions.push(Action::NewLayer),
        NEW_ADJUST => s.actions.push(Action::Other(
            crate::shell::engine::adjust::NEW_LAYER.into(),
        )),
        // (the rest as the layer menu does them)
        other => panel::layer_menu_picked(f, s, panel::LAYER_MENU, i, other),
    }
}
