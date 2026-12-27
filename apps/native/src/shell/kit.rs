//! Pieces the app's own windows share (the start page, New project, Settings, About,
//! Versions, Project settings): pill buttons, titles, notes, rows of choices, the modal card
//! they sit in, thumbnails. In the design's language: white 28 px cards on the paper, ink
//! text, the coral main action.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::files::listing::Thumb;
use crate::shell::header::mix;

/// Quiet text (details, notes), in the theme.
pub fn subtle() -> [f32; 4] {
    krayumi_ui::theme::current().subtle
}

/// The paper's quiet fill (thumbnail wells, the template frames), in the theme.
pub fn well() -> [f32; 4] {
    krayumi_ui::theme::current().tablist
}

/// The close button (#1158), the same on every window, card and pop-up: a drawn ×
/// (the icons' stroke, not the text character) in a 32 px round button, centred in `r`,
/// softly filled at rest and stronger hovered or pressed; at least 44 × 44 px to hit;
/// *Close (Esc)* as its tooltip (the window answers Escape too, as [`card`] does). True
/// when pressed.
pub fn close_button(f: &mut Frame, name: &str, r: Rect) -> bool {
    close_with(f, name, r, "Close (Esc)")
}

/// [`close_button`] for what stays open beside the drawing (a reference, the Navigator):
/// Escape leaves it be, so its tooltip doesn't name it.
pub fn close_button_only(f: &mut Frame, name: &str, r: Rect) -> bool {
    close_with(f, name, r, "Close")
}

fn close_with(f: &mut Frame, name: &str, r: Rect, tip: &str) -> bool {
    let t = f.theme();
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let hit = Rect::new(
        cx - r.w.max(44.0) / 2.0,
        cy - r.h.max(44.0) / 2.0,
        r.w.max(44.0),
        r.h.max(44.0),
    );
    let res = f.interact(id(name), hit);
    f.describe(name, krayumi_ui::a11y::Role::Button, "Close");
    let d = 32.0;
    let fill = if res.held {
        alpha(t.ink, 0.16)
    } else if res.hovered {
        alpha(t.ink, 0.11)
    } else {
        alpha(t.ink, 0.06)
    };
    f.put(Quad::rect(cx - d / 2.0, cy - d / 2.0, d, d, fill).radius(d / 2.0));
    let k = 16.0;
    f.icon(CLOSE_ICON, cx - k / 2.0, cy - k / 2.0, k, t.ink);
    if res.hovered {
        f.tooltip(id(name), tip, hit);
    }
    res.clicked
}

/// The close button's ×: two stroked lines, as the icon set draws.
pub const CLOSE_ICON: &str = "M6 6l12 12M18 6 6 18";

/// A pill button at `rect`: true when clicked (false while `enabled` is false; it greys).
pub fn pill(f: &mut Frame, name: &str, rect: Rect, text: &str, kind: Kind, enabled: bool) -> bool {
    let t = f.theme();
    let fg = match (kind, enabled) {
        (_, false) => alpha(t.ink, 0.35),
        (Kind::Primary, true) => t.on_coral,
        _ => t.ink,
    };
    // (never wider than the pill: a word too long for it is cut short with …)
    let laid = crate::shell::header::fit(
        f,
        text,
        &Style::body(t.text, fg).weight(600),
        (rect.w - 12.0).max(8.0),
    );
    let res = f.interact(id(name), rect);
    if !enabled && let Some(n) = f.node(id(name)) {
        n.disabled = true;
    }
    let base = match kind {
        Kind::Primary if enabled => t.coral,
        Kind::Primary | Kind::Secondary => t.line,
        Kind::Ghost => alpha(t.line, 0.0),
    };
    let fill = if enabled && (res.held || res.hovered) {
        mix(
            if kind == Kind::Ghost { t.line } else { base },
            t.ink,
            if res.held { 0.18 } else { 0.06 },
        )
    } else {
        base
    };
    // (in a pop-up: squarer, as the design's; a button that takes something away is
    // outlined in red)
    let radius = if f.in_overlay() {
        12.0f32.min(rect.h / 2.0)
    } else {
        rect.h / 2.0
    };
    let danger =
        f.in_overlay() && enabled && kind != Kind::Primary && krayumi_ui::ui::is_danger(text);
    if danger {
        let red = krayumi_ui::ui::danger_colour(&t);
        let hover = if res.hovered {
            alpha(red, 0.1)
        } else {
            [0.0; 4]
        };
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, hover)
                .radius(radius)
                .border(1.5, red),
        );
        let l = crate::shell::header::fit(
            f,
            text,
            &Style::body(t.text, red).weight(600),
            (rect.w - 12.0).max(8.0),
        );
        f.put_text(
            &l,
            rect.x + (rect.w - l.width) / 2.0,
            rect.y + (rect.h - l.height) / 2.0,
        );
        return res.clicked;
    }
    f.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, fill).radius(radius));
    f.put_text(
        &laid,
        rect.x + (rect.w - laid.width) / 2.0,
        rect.y + (rect.h - laid.height) / 2.0,
    );
    enabled && res.clicked
}

/// How wide a pill with `text` is.
pub fn pill_width(f: &mut Frame, text: &str) -> f32 {
    let t = f.theme();
    f.lay_out(text, &Style::body(t.text, t.ink).weight(600), None)
        .width
        + 36.0
}

/// A pill placed in the current column or row: true when clicked.
pub fn button(f: &mut Frame, name: &str, text: &str, kind: Kind, enabled: bool) -> bool {
    let w = pill_width(f, text);
    let r = f.alloc(w, 44.0);
    pill(f, name, r, text, kind, enabled)
}

/// A heading in the design's display face, in the current column.
pub fn title(f: &mut Frame, text: &str, size: f32) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::display(size, t.ink).weight(800), None);
    let r = f.alloc(0.0, l.height.max(size * 1.3));
    f.put_text(&l, r.x, r.y + (r.h - l.height) / 2.0);
}

/// Text in the current column, wrapped to its width.
pub fn text(f: &mut Frame, text: &str, size: f32, color: [f32; 4], weight: u16) {
    let max = f.remaining().w;
    let l = f.lay_out(text, &Style::body(size, color).weight(weight), Some(max));
    let r = f.alloc(0.0, l.height);
    f.put_text(&l, r.x, r.y);
}

/// How tall [`text`] is at `width`.
pub fn text_height(f: &mut Frame, text: &str, size: f32, weight: u16, width: f32) -> f32 {
    let t = f.theme();
    f.lay_out(text, &Style::body(size, t.ink).weight(weight), Some(width))
        .height
}

/// Text at a place (one line), returning its width.
#[allow(clippy::too_many_arguments)]
pub fn put_line(
    f: &mut Frame,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    color: [f32; 4],
    weight: u16,
    max: Option<f32>,
) -> f32 {
    let l = f.lay_out(text, &Style::body(size, color).weight(weight), max);
    f.put_text(&l, x, y);
    l.width
}

/// A setting's row: its label (and a note under it) on the left, `control` on the right
/// (given the row's right part). The row is `h` tall.
pub fn setting(
    f: &mut Frame,
    label: &str,
    note: &str,
    h: f32,
    control: impl FnOnce(&mut Frame, Rect),
) {
    let t = f.theme();
    let w = f.remaining().w;
    let lw = (w * 0.42).min(250.0);
    let label_l = f.lay_out(label, &Style::body(t.text, t.ink).weight(600), Some(lw));
    let note_l = (!note.is_empty())
        .then(|| f.lay_out(note, &Style::body(12.0, subtle()).weight(500), Some(lw)));
    let total = label_l.height + note_l.as_ref().map_or(0.0, |n| n.height + 3.0);
    // (as tall as its words need, with room above and below: rows never run into each
    // other)
    let r = f.alloc(0.0, h.max(total + 22.0));
    // (under a group's heading, #1126's grouped rows: each row a quiet rounded tile, its
    // words and control in from its edges)
    let grouped = GROUPED.with(std::cell::Cell::get);
    let inset = if grouped { 16.0 } else { 0.0 };
    if grouped {
        f.put(Quad::rect(r.x, r.y + 1.0, r.w, r.h - 2.0, alpha(t.ink, 0.04)).radius(12.0));
    }
    let y = r.y + (r.h - total) / 2.0;
    f.put_text(&label_l, r.x + inset, y);
    if let Some(n) = &note_l {
        f.put_text(n, r.x + inset, y + label_l.height + 3.0);
    }
    let cr = Rect::new(
        r.x + inset + lw + 20.0,
        r.y,
        r.w - lw - 20.0 - 2.0 * inset,
        r.h,
    );
    control(f, cr);
}

thread_local! {
    /// The settings' rows are in groups (a heading over them): drawn as tiles.
    static GROUPED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A group of settings' heading (#1126: grouped rows, a heading over each group); the rows
/// after it, up to the page's end, are drawn as its tiles.
pub fn group(f: &mut Frame, head: &str) {
    GROUPED.with(|g| g.set(true));
    let r = f.alloc(0.0, 34.0);
    let l = f.lay_out(
        &head.to_uppercase(),
        &Style::body(11.0, subtle()).weight(700),
        None,
    );
    f.put_text(&l, r.x + 6.0, r.bottom() - 6.0 - l.height);
}

/// The page's groups end: the rows after it are plain again.
pub fn groups_end() {
    GROUPED.with(|g| g.set(false));
}

/// Segmented choices at `r` (left-aligned, vertically centred): true when one was picked.
/// Icon tabs (each an icon over its name, the approved pop-up design) in `r` (74 tall;
/// under 60, the icon beside its name):
/// whether one was picked. `items`: (icon path in a 24 × 24 box, name).
pub fn icon_choices(
    f: &mut Frame,
    name: &str,
    r: Rect,
    items: &[(&str, &str)],
    picked: &mut usize,
) -> bool {
    let mut changed = false;
    f.column_in(r, 0.0, |f| {
        changed = f.icon_tabs_h(name, items, picked, &[], r.h).changed;
    });
    changed
}

pub fn choices(f: &mut Frame, name: &str, r: Rect, items: &[&str], picked: &mut usize) -> bool {
    let mut changed = false;
    let h = f.theme().control_height;
    f.row_in(Rect::new(r.x, r.y + (r.h - h) / 2.0, r.w, h), 0.0, |f| {
        changed = f.tabs_within(name, items, picked, r.w).changed;
    });
    changed
}

/// A switch at `r` (left-aligned): true when flipped.
pub fn switch(f: &mut Frame, name: &str, r: Rect, on: &mut bool) -> bool {
    let mut changed = false;
    f.row_in(
        // (the switch's own size, #1160)
        Rect::new(r.x, r.y + (r.h - 31.0) / 2.0, 51.0, 31.0),
        0.0,
        |f| {
            changed = f.toggle(name, "", on).changed;
        },
    );
    changed
}

/// A colour picked from round chips at `r` (left-aligned, vertically centred): `options`
/// ("#rrggbb"; the colour being painted with can be one of them), the one now ringed. True
/// when one was picked. `value` is kept as "#rrggbb".
pub fn colour_chips(
    f: &mut Frame,
    name: &str,
    r: Rect,
    value: &mut String,
    options: &[String],
) -> bool {
    let t = f.theme();
    let d = 26.0;
    let mut x = r.x;
    let y = r.y + (r.h - d) / 2.0;
    let mut changed = false;
    for (i, c) in options.iter().enumerate() {
        let n = crate::settings::Onion::rgb(c, 0);
        let k = |sh: u32| ((n >> sh) & 255) as f32 / 255.0;
        let b = Rect::new(x, y, d, d);
        let on = value.eq_ignore_ascii_case(c);
        f.put(
            Quad::rect(b.x, b.y, b.w, b.h, [k(16), k(8), k(0), 1.0])
                .radius(d / 2.0)
                .border(
                    if on { 3.0 } else { 1.0 },
                    if on { t.ink } else { alpha(t.ink, 0.25) },
                ),
        );
        let clicked = f.interact(id(&format!("{name}/{i}")), b).clicked;
        f.describe(
            &format!("{name}/{i}"),
            krayumi_ui::a11y::Role::Tab,
            &format!("Colour {c}"),
        );
        if let Some(n) = f.node(id(&format!("{name}/{i}"))) {
            n.selected = Some(on);
        }
        if clicked && !on {
            *value = c.to_lowercase();
            changed = true;
        }
        x += d + 8.0;
    }
    changed
}

/// A thumbnail fitted into `r` on a quiet well (an empty well when there's none).
pub fn thumb(f: &mut Frame, key: &str, r: Rect, pic: Option<&Thumb>, radius: f32) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, well()).radius(radius));
    let Some(p) = pic else {
        return;
    };
    let (w, h) = (p.0 as f32, p.1 as f32);
    let k = (r.w / w).min(r.h / h);
    let (dw, dh) = (w * k, h * k);
    let at = Rect::new(r.x + (r.w - dw) / 2.0, r.y + (r.h - dh) / 2.0, dw, dh);
    // (a white page under it: see-through paint shows on the paper as in the app)
    f.put(Quad::rect(at.x, at.y, at.w, at.h, t.card));
    f.picture(key, p.0, p.1, &p.2, at);
}

/// A modal window: a card centred in `win` over a dimmed window, while `open`. Escape (or
/// the close button) puts it away; presses outside it reach nothing. `was` keeps whether it
/// showed at the last pass. `build` lays the card's content out in a column; the card's
/// title row, with its close button, is drawn first.
#[allow(clippy::too_many_arguments)]
pub fn modal(
    f: &mut Frame,
    name: &str,
    open: &mut bool,
    was: &mut bool,
    win: Rect,
    size: (f32, f32),
    heading: &str,
    build: impl FnOnce(&mut Frame),
) {
    let shown = f.is_open(name);
    if *open && !shown {
        if *was {
            // Escape put it away
            *open = false;
            *was = false;
            return;
        }
        f.open(name, 0.0, 0.0);
    } else if !*open && shown {
        f.close();
    }
    *was = *open;
    if !*open {
        return;
    }
    let t = f.theme();
    let w = size.0.min(win.w - 32.0).max(280.0);
    // (as tall as asked, or as its content measured at the last pass needs, within the
    // window: what doesn't fit then scrolls inside it, never out past its edge)
    let content_key = format!("{name}/content");
    let content = f.value(&content_key, 0.0);
    let need = 2.0 * 28.0 + 36.0 + t.gap * 1.5 + content;
    let h = size
        .1
        .max(need)
        .min(win.h - 32.0)
        .max(200.0f32.min(win.h - 32.0));
    let card = Rect::new(
        win.x + (win.w - w) / 2.0,
        win.y + ((win.h - h) / 2.0).max(16.0),
        w,
        h,
    );
    // the window behind dims and takes no presses
    f.overlay(|f| {
        f.block(win);
        // (darker in the dark theme: its ink is light)
        let dim = if t.dark_mode { 0.55 } else { 0.28 };
        f.put(Quad::rect(
            win.x,
            win.y,
            win.w,
            win.h,
            alpha(krayumi_ui::theme::hex(0x0B0B0D), dim),
        ));
    });
    let mut close = false;
    f.popup_at(name, card, t.card_radius, 28.0, 0.0, |f| {
        let row = f.alloc(0.0, 36.0);
        let l = f.lay_out(heading, &Style::display(28.0, t.ink).weight(800), None);
        f.put_text(&l, row.x, row.y + (row.h - l.height) / 2.0);
        // (on the title's centre line, inside the window's padding: clear of its corner)
        let x = Rect::new(row.right() - 36.0, row.y, 36.0, 36.0);
        close = close_button(f, &format!("{name}/close"), x);
        let room = f.remaining();
        // (roomy: the windows' rows well apart)
        let gap = t.gap * 2.25;
        let mut used = 0.0;
        let foot_key = format!("{name}/foot");
        let foot = f.value_of(&foot_key).unwrap_or(0.0) > 0.5;
        // (what a footer takes laid out in the column: its rows and the gaps round them)
        let foot_used = 46.0 + 2.0 * gap;
        footer_take();
        let scrolls = content > room.h + 0.5;
        if scrolls {
            // taller than the window: it scrolls, clipped to the card, its buttons staying
            // at the bottom
            let (h, tall) = if foot {
                pin_footer(Rect::new(
                    room.x,
                    room.bottom() - FOOTER_H,
                    room.w,
                    FOOTER_H,
                ));
                (room.h - FOOTER_H - 6.0, content - foot_used)
            } else {
                (room.h, content)
            };
            f.scroll_area(&format!("{name}/scrolled"), h, tall, |f| {
                let r = f.remaining();
                f.column_in(Rect::new(r.x, r.y, r.w - 4.0, r.h), gap, |f| {
                    let y0 = f.remaining().y;
                    build(f);
                    used = (f.remaining().y - y0 - gap).max(0.0);
                    if foot {
                        used += foot_used;
                    }
                });
            });
        } else {
            let y0 = room.y;
            build(f);
            used = (f.remaining().y - y0 - gap).max(0.0);
        }
        // (the next pass fits it, at once)
        let has_foot = footer_take();
        if has_foot != foot {
            f.set_value(&foot_key, f32::from(u8::from(has_foot)));
            f.again_at(std::time::Instant::now());
        }
        if (has_foot == foot || !scrolls) && (f.value(&content_key, used) - used).abs() > 0.5 {
            f.set_value(&content_key, used);
            f.again_at(std::time::Instant::now());
        }
    });
    if close {
        *open = false;
        *was = false;
        f.close();
    }
}

/// The design's label row over a control (#1161): `label` on the left, `value` (if any) on
/// the right, 14 px semibold.
fn label_row(f: &mut Frame, label: &str, value: &str) {
    let t = f.theme();
    let l = f.lay_out(
        label,
        &Style::body(14.0, mix(t.ink, subtle(), 0.35)).weight(600),
        None,
    );
    let v = (!value.is_empty())
        .then(|| f.lay_out(value, &Style::body(14.0, subtle()).weight(600), None));
    // (room above it: the design's 22 px between a window's rows)
    f.alloc(0.0, 6.0);
    let r = f.alloc(0.0, l.height);
    f.put_text(&l, r.x, r.y);
    if let Some(v) = &v {
        f.put_text(v, r.right() - v.width, r.y);
    }
}

/// A slider the window's width, its label and value over it (the design's, #1161): true
/// when it moved.
#[allow(clippy::too_many_arguments)]
pub fn labelled_slider(
    f: &mut Frame,
    name: &str,
    label: &str,
    value: &str,
    v: &mut f32,
    min: f32,
    max: f32,
) -> bool {
    label_row(f, label, value);
    let w = f.remaining().w;
    f.slider(name, v, min, max, w).changed
}

/// Choices the window's width, their label over them (the design's, #1161): true when one
/// was picked.
pub fn labelled_choices(
    f: &mut Frame,
    name: &str,
    label: &str,
    items: &[&str],
    picked: &mut usize,
) -> bool {
    label_row(f, label, "");
    let w = f.remaining().w;
    let h = f.theme().control_height;
    let r = f.alloc(0.0, h);
    choices(f, name, Rect::new(r.x, r.y, w, h), items, picked)
}

/// A pop-up button (the design's, for more than five choices, #1161): the choice now and a
/// ▾ in a quiet well at `r`; pressed, its choices in a popover under it. Returns the index
/// of the one picked.
pub fn popup_button(
    f: &mut Frame,
    name: &str,
    r: Rect,
    now: &str,
    items: &[&str],
) -> Option<usize> {
    let t = f.theme();
    let res = f.interact(id(name), r);
    f.describe(name, krayumi_ui::a11y::Role::Button, now);
    let fill = if res.hovered || res.held {
        alpha(t.ink, 0.09)
    } else {
        alpha(t.ink, 0.05)
    };
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, fill)
            .radius(12.0)
            .border(1.0, t.line),
    );
    let l = crate::shell::header::fit(
        f,
        now,
        &Style::body(14.0, t.ink).weight(600),
        (r.w - 52.0).max(8.0),
    );
    f.put_text(&l, r.x + 16.0, r.y + (r.h - l.height) / 2.0);
    f.icon_stroked(
        "M6 9l6 6 6-6",
        r.right() - 30.0,
        r.y + (r.h - 16.0) / 2.0,
        16.0,
        subtle(),
        2.0,
    );
    let list = format!("{name}/list");
    if res.clicked {
        f.toggle_popover(&list, r);
    }
    let row_h = 40.0;
    let all = items.len() as f32 * row_h;
    // (a long list scrolls in at most this much: the popover never runs off the window)
    let h = 2.0 * krayumi_ui::ui::POPOVER_PAD + all.min(360.0);
    let mut picked = None;
    f.popover_at(&list, r, r.w.max(220.0), h, |f| {
        let room = f.remaining();
        f.scroll_area(&format!("{list}/scroll"), room.h, all, |f| {
            let p = f.alloc(0.0, all);
            for (i, it) in items.iter().enumerate() {
                let rr = Rect::new(p.x, p.y + i as f32 * row_h, p.w, row_h);
                let rn = format!("{list}/{i}");
                let res = f.interact(id(&rn), rr);
                f.describe(&rn, krayumi_ui::a11y::Role::Button, it);
                if res.hovered {
                    f.put(
                        Quad::rect(rr.x + 6.0, rr.y, rr.w - 12.0, rr.h, alpha(t.ink, 0.06))
                            .radius(10.0),
                    );
                }
                let on = *it == now;
                let l = f.lay_out(
                    it,
                    &Style::body(14.0, if on { t.coral } else { t.ink }).weight(600),
                    Some(rr.w - 40.0),
                );
                f.put_text(&l, rr.x + 18.0, rr.y + (rr.h - l.height) / 2.0);
                if res.clicked {
                    picked = Some(i);
                }
            }
        });
    });
    if picked.is_some() {
        f.close();
    }
    picked
}

/// Where a card over the canvas goes down the window (its top), `h` tall: over the bottom
/// of `room` (`gap` above it) when there's room, never up under the top clusters or out
/// of the window; a card too tall for the room comes down over what's below it instead.
pub fn card_y(f: &Frame, room: Rect, h: f32, gap: f32) -> f32 {
    let win = f.window();
    let top = if crate::shell::corners::active() {
        (win.y + crate::shell::corners::TOP_CLEAR).max(room.y + 8.0)
    } else {
        room.y + 8.0
    };
    (room.bottom() - h - gap)
        .max(top)
        .min(win.bottom() - 8.0 - h)
        .max(win.y + 8.0)
}

/// How tall a card over the canvas may be: the window below the top clusters (it may come
/// down over the timeline: never cut short with its rows spilling out, #1161).
pub fn card_room(f: &Frame) -> f32 {
    let win = f.window();
    let top = if crate::shell::corners::active() {
        crate::shell::corners::TOP_CLEAR
    } else {
        8.0
    };
    (win.h - top - 8.0).max(120.0)
}

/// Where a card centred in `win` (`h` tall) starts: in the middle, clear of the top
/// clusters.
pub fn card_centre_y(f: &Frame, win: Rect, h: f32) -> f32 {
    let top = if crate::shell::corners::active() {
        win.y + crate::shell::corners::TOP_CLEAR
    } else {
        win.y + 16.0
    };
    // (never past the window's bottom: `win` may be only the room the timeline leaves)
    let whole = f.window();
    (win.y + (win.h - h) / 2.0)
        .max(top)
        .min(whole.bottom() - 8.0 - h)
        .max(whole.y + 8.0)
}

/// Where a card pinned to the top of `room` starts: 16 px in, clear of the top clusters.
pub fn card_top(f: &Frame, room: Rect) -> f32 {
    let win = f.window();
    if crate::shell::corners::active() {
        (room.y + 16.0).max(win.y + crate::shell::corners::TOP_CLEAR)
    } else {
        room.y + 16.0
    }
}

thread_local! {
    /// Where cards over the canvas were drawn since the corners last looked (#1161).
    static CARDS_SEEN: std::cell::RefCell<Vec<Rect>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A card over the canvas was drawn at `r` (the zoom and Help keep out from under it).
pub fn card_seen(r: Rect) {
    CARDS_SEEN.with(|c| c.borrow_mut().push(r));
}

/// The cards drawn since the last call (a whole pass's worth: the corners ask once a pass).
pub fn cards_seen_take() -> Vec<Rect> {
    CARDS_SEEN.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Corners of windows and cards, and of popovers and small floating cards (the guidelines,
/// section 5).
pub const WINDOW_RADIUS: f32 = 28.0;
pub const POPOVER_RADIUS: f32 = 20.0;

/// The back of everything that floats: its shadow, the frosted glass (solid with Reduce
/// transparency) and its hairline. The only way a pop-up, card, menu or bar is painted
/// (docs/design/GUIDELINES.md, section 6): `every_pop_up_is_glass` checks they are.
pub fn glass(f: &mut Frame, r: Rect, radius: f32) {
    let t = f.theme();
    f.put(
        Quad::rect(r.x, r.y + 10.0, r.w, r.h, t.shadow(0.3))
            .radius(radius)
            .shadow(26.0),
    );
    f.panel(r, radius, t.card, Some((1.0, t.line)));
}

/// A hand-laid card's title at (`x`, `y`): the design's display face (#1161).
pub fn card_title(f: &mut Frame, text: &str, x: f32, y: f32) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::display(24.0, t.ink).weight(800), None);
    f.put_text(&l, x, y - 2.0);
}

/// How tall the card `name` drawn with [`card`] needs to be (its content measured last
/// pass; `guess` before it has been drawn), at most the window's room ([`card_room`]).
pub fn card_h(f: &Frame, name: &str, guess: f32) -> f32 {
    // (never taller than the window lets it be: what doesn't fit scrolls inside it)
    f.value_of(&format!("{name}/h"))
        .unwrap_or(guess)
        .min(card_room(f))
}

/// A card over the canvas in the design's look (#1161): the 28 px card with its shadow,
/// its title in the display face with a × on the right, and `build`'s content in a column
/// under it (end it with [`footer`]). Measures what it drew so [`card_h`] fits it next
/// pass. True when the × was pressed. `name` is its `window/…` name.
pub fn card(
    f: &mut Frame,
    name: &str,
    r: Rect,
    title: &str,
    build: impl FnOnce(&mut Frame),
) -> bool {
    let mut close = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect(name, r);
        card_seen(r);
        glass(f, r, WINDOW_RADIUS);
        let inner = Rect::new(r.x + 28.0, r.y + 24.0, r.w - 56.0, r.h - 48.0);
        let l = f.lay_out(
            title,
            &Style::display(24.0, t.ink).weight(800),
            Some(inner.w - 48.0),
        );
        f.put_text(&l, inner.x, inner.y + (36.0 - l.height).max(0.0) / 2.0);
        let title_h = l.height.max(36.0);
        close = close_button(
            f,
            &format!("{name}/close"),
            Rect::new(inner.right() - 36.0, inner.y, 36.0, 36.0),
        );
        let top = inner.y + title_h + 16.0;
        let room = (r.bottom() - 24.0 - top).max(40.0);
        let content_key = format!("{name}/content");
        let content = f.value_of(&content_key).unwrap_or(0.0);
        let foot_key = format!("{name}/foot");
        let foot = f.value_of(&foot_key).unwrap_or(0.0) > 0.5;
        let mut used = 0.0;
        footer_take();
        let scrolls = content > room + 0.5;
        if scrolls {
            // taller than the window lets it be: its content scrolls, inside the card, its
            // buttons staying at the bottom
            let (room, content) = if foot {
                pin_footer(Rect::new(inner.x, top + room - FOOTER_H, inner.w, FOOTER_H));
                ((room - FOOTER_H - 6.0).max(24.0), content - FOOTER_H - 14.0)
            } else {
                (room, content)
            };
            f.column_in(Rect::new(inner.x, top, inner.w, room), 0.0, |f| {
                f.scroll_area(&format!("{name}/scroll"), room, content, |f| {
                    let rr = f.remaining();
                    f.column_in(Rect::new(rr.x, rr.y, rr.w - 6.0, 4000.0), 14.0, |f| {
                        let y0 = f.remaining().y;
                        build(f);
                        used = (f.remaining().y - y0 - 14.0).max(0.0);
                        if foot {
                            used += FOOTER_H + 14.0;
                        }
                    });
                    let _ = f.alloc(0.0, content);
                });
            });
        } else {
            f.column_in(Rect::new(inner.x, top, inner.w, 4000.0), 14.0, |f| {
                let y0 = f.remaining().y;
                build(f);
                used = (f.remaining().y - y0 - 14.0).max(0.0);
            });
        }
        let has_foot = footer_take();
        if has_foot != foot {
            f.set_value(&foot_key, f32::from(u8::from(has_foot)));
            f.again_at(std::time::Instant::now());
        }
        // (scrolling, and its last pass's footer wasn't pinned as this one's will be: measured
        // again then)
        if (has_foot == foot || !scrolls) && (content - used).abs() > 0.5 {
            f.set_value(&content_key, used);
            f.again_at(std::time::Instant::now());
        }
        let need = 24.0 + title_h + 16.0 + used + 24.0;
        let key = format!("{name}/h");
        if f.value_of(&key).is_none_or(|v| (v - need).abs() > 0.5) {
            f.set_value(&key, need);
            f.again_at(std::time::Instant::now());
        }
    });
    // (Escape too, as its × says: a menu open or a field typed in has it first)
    let esc = f.escape_pressed();
    close || esc
}

/// A window's footer, as the design's (#1161): a hairline across the whole card, then the
/// buttons in one row of equal widths, 44 tall. Call it last inside [`modal`]'s build.
/// `items` are (name, words, kind); a button that takes something away is outlined in red
/// on its own. Returns the index of the one pressed.
///
/// In a window whose content scrolls, it stays at the window's bottom ([`pin_footer`]).
pub fn footer(f: &mut Frame, items: &[(&str, &str, Kind)]) -> Option<usize> {
    let pin = FOOTER.with(|c| {
        let (pin, _) = c.get();
        c.set((None, true));
        pin
    });
    match pin {
        Some(r) => {
            let mut picked = None;
            f.pinned(r, |f| {
                f.column_in(r, 14.0, |f| picked = footer_rows(f, items));
            });
            picked
        }
        None => footer_rows(f, items),
    }
}

/// A footer's height: its line, a gap and its buttons.
const FOOTER_H: f32 = 2.0 + 14.0 + 44.0;

thread_local! {
    /// Where the window being drawn wants its footer (when its content scrolls), and
    /// whether it drew one.
    static FOOTER: std::cell::Cell<(Option<Rect>, bool)> = const { std::cell::Cell::new((None, false)) };
}

/// The next [`footer`] goes at `r`, whatever scrolls around it.
fn pin_footer(r: Rect) {
    FOOTER.with(|c| c.set((Some(r), false)));
}

/// Whether a footer was drawn since the last call; forgets where it was wanted.
fn footer_take() -> bool {
    FOOTER.with(|c| c.replace((None, false)).1)
}

fn footer_rows(f: &mut Frame, items: &[(&str, &str, Kind)]) -> Option<usize> {
    let t = f.theme();
    // (the line runs out through the card's 28 px padding to both its edges)
    let gap_above = f.alloc(0.0, 2.0);
    f.put(Quad::rect(
        gap_above.x - 28.0,
        gap_above.y,
        gap_above.w + 56.0,
        1.0,
        t.line,
    ));
    let row = f.alloc(0.0, 44.0);
    let n = items.len().max(1) as f32;
    let gap = 10.0;
    let w = (row.w - gap * (n - 1.0)) / n;
    let mut picked = None;
    for (i, (name, words, kind)) in items.iter().enumerate() {
        let r = Rect::new(row.x + i as f32 * (w + gap), row.y, w, 44.0);
        if pill(f, name, r, words, *kind, true) {
            picked = Some(i);
        }
    }
    picked
}

/// Where a modal's content goes (inside its padding, under its title row), for laying
/// things out by hand: the card at `size` in `win`.
pub fn modal_content(win: Rect, size: (f32, f32)) -> Rect {
    let w = size.0.min(win.w - 32.0).max(280.0);
    let h = size.1.min(win.h - 32.0).max(200.0);
    let card = Rect::new(
        win.x + (win.w - w) / 2.0,
        win.y + ((win.h - h) / 2.0).max(16.0),
        w,
        h,
    );
    let inner = card.inset(28.0);
    let top = 36.0 + 12.0;
    Rect::new(inner.x, inner.y + top, inner.w, inner.h - top)
}

/// Escape pressed for the window being drawn (a menu open or a text field being typed in
/// had it first), or the windows being put away for one picked from a menu.
pub fn esc(f: &mut Frame) -> bool {
    f.escape_pressed()
}
