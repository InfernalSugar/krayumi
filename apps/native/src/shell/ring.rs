//! The canvas's quick ring: a right-click (or a pen's side button) on the canvas opens a
//! ring of buttons round the pointer: the colour (its pop-up opens beside the ring), the
//! brush, the eraser, the eyedropper and fill, undo and redo, and "More", the canvas menu
//! with everything else, where the ring was.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::state::{Action, State, Tool};

/// The ring's name (as a menu: one open at a time, Escape or a press elsewhere closes it).
pub const RING: &str = "canvas/ring";
/// The brush pop-up "Brush type" opens beside the ring.
pub const BRUSHES: &str = "canvas/ring-brushes";
/// From the middle to each button's middle (at most eight buttons; more: further out).
pub const RADIUS: f32 = 74.0;
/// A button's size.
pub const BUTTON: f32 = 46.0;
/// How many buttons a ring may have.
pub const MAX_SPOTS: usize = 12;

/// A button on the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Colour,
    /// a little pop-up of brushes to pick one from
    BrushType,
    Tool(Tool),
    Undo,
    Redo,
    More,
}

/// The buttons as they come, clockwise from the top (Settings' "Quick ring" changes them).
pub const SPOTS: [Spot; 9] = [
    Spot::Colour,
    Spot::BrushType,
    Spot::Tool(Tool::Brush),
    Spot::Tool(Tool::Eraser),
    Spot::Tool(Tool::Eyedropper),
    Spot::Redo,
    Spot::More,
    Spot::Undo,
    Spot::Tool(Tool::Fill),
];

/// Every button a ring can have, in the order Settings offers them.
pub fn all() -> Vec<Spot> {
    let mut v = vec![
        Spot::Colour,
        Spot::BrushType,
        Spot::Undo,
        Spot::Redo,
        Spot::More,
    ];
    v.extend(
        crate::shell::tools::ALL_TOOLS
            .iter()
            .map(|t| Spot::Tool(*t)),
    );
    v
}

impl Spot {
    /// As Settings keeps it ("colour", "brush-type", "undo", "redo", "more", "tool:Eraser").
    pub fn key(self) -> String {
        match self {
            Spot::Colour => "colour".into(),
            Spot::BrushType => "brush-type".into(),
            Spot::Undo => "undo".into(),
            Spot::Redo => "redo".into(),
            Spot::More => "more".into(),
            Spot::Tool(t) => format!("tool:{t:?}"),
        }
    }
    pub fn from_key(k: &str) -> Option<Spot> {
        all().into_iter().find(|s| s.key() == k)
    }
    pub fn name(self) -> &'static str {
        match self {
            Spot::Colour => "Colour",
            Spot::BrushType => "Brush type",
            Spot::Tool(t) => crate::shell::tools::tool_info(t).0,
            Spot::Undo => "Undo",
            Spot::Redo => "Redo",
            Spot::More => "More…",
        }
    }
    pub fn icon(self) -> &'static str {
        use crate::shell::{header, tools};
        match self {
            Spot::Colour => "",
            // (brushes in a row: a list to pick from)
            Spot::BrushType => "M4 6h16 M4 12h16 M4 18h10",
            Spot::Tool(t) => tools::tool_info(t).2,
            Spot::Undo => header::UNDO,
            Spot::Redo => header::REDO,
            Spot::More => "M5 12h.01 M12 12h.01 M19 12h.01",
        }
    }
}

/// The ring's buttons, as Settings has them (any it doesn't know left out; "More…" always
/// there: everything else is in its menu).
pub fn spots(s: &State) -> Vec<Spot> {
    spots_of(&s.settings.ring)
}

/// [`spots`] from Settings' keys.
pub fn spots_of(keys: &[String]) -> Vec<Spot> {
    let mut v: Vec<Spot> = Vec::new();
    for k in keys {
        if let Some(x) = Spot::from_key(k)
            && !v.contains(&x)
        {
            v.push(x);
        }
    }
    if !v.contains(&Spot::More) {
        v.push(Spot::More);
    }
    v.truncate(MAX_SPOTS);
    if !v.contains(&Spot::More) {
        v.pop();
        v.push(Spot::More);
    }
    v
}

/// From the middle to the buttons' middles for `n` buttons (further out past eight, so
/// they don't touch).
pub fn radius(n: usize) -> f32 {
    RADIUS.max(n as f32 * (BUTTON + 8.0) / std::f32::consts::TAU)
}

/// The ring's middle for a press at `at` (`n` buttons): moved in so the whole ring is in
/// the window.
pub fn middle(win: Rect, at: (f32, f32), n: usize) -> (f32, f32) {
    let r = radius(n) + BUTTON / 2.0 + 8.0;
    (
        at.0.clamp(win.x + r, (win.right() - r).max(win.x + r)),
        at.1.clamp(win.y + r, (win.bottom() - r).max(win.y + r)),
    )
}

/// Button `i` of `n`'s middle round the middle `c`.
pub fn spot_at(c: (f32, f32), i: usize, n: usize) -> (f32, f32) {
    let a = i as f32 * std::f32::consts::TAU / n.max(1) as f32;
    let r = radius(n);
    (c.0 + r * a.sin(), c.1 - r * a.cos())
}

/// The ring, if it's open: its buttons and what they do. `menu`: the canvas menu "More"
/// opens.
pub fn draw(f: &mut Frame, s: &mut State, menu: &str) {
    let Some(at) = f.open_at(RING) else {
        return;
    };
    let t = f.theme();
    let win = f.window();
    let list = spots(s);
    let n = list.len();
    let rad = radius(n);
    let c = middle(win, at, n);
    let mut picked = None;
    let mut hovered = None;
    f.overlay(|f| {
        // a soft disc behind, so the buttons read over any drawing
        let d = 2.0 * (rad + BUTTON / 2.0 + 6.0);
        f.put(
            Quad::rect(c.0 - d / 2.0, c.1 - d / 2.0, d, d, [0.07, 0.07, 0.08, 0.28])
                .radius(d / 2.0)
                .shadow(14.0),
        );
        for (i, spot) in list.iter().enumerate() {
            let p = spot_at(c, i, n);
            let r = Rect::new(p.0 - BUTTON / 2.0, p.1 - BUTTON / 2.0, BUTTON, BUTTON);
            f.block(r);
            let res = f.interact(id(&format!("{RING}/{i}")), r);
            let on = matches!(spot, Spot::Tool(x) if *x == s.tool);
            let bg = if res.hovered { 0x34343C } else { 0x1E1E24 };
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, krayumi_ui::theme::hex(bg))
                    .radius(BUTTON / 2.0)
                    .border(
                        if on { 2.0 } else { 1.0 },
                        if on {
                            t.coral
                        } else {
                            krayumi_ui::theme::hex(0x44444C)
                        },
                    ),
            );
            if *spot == Spot::Colour {
                f.put(
                    Quad::rect(r.x + 9.0, r.y + 9.0, r.w - 18.0, r.h - 18.0, s.colour)
                        .radius((BUTTON - 18.0) / 2.0)
                        .border(2.0, t.on_dark),
                );
            } else {
                f.icon(spot.icon(), p.0 - 11.0, p.1 - 11.0, 22.0, t.on_dark);
            }
            if res.hovered {
                hovered = Some(*spot);
            }
            if res.clicked {
                picked = Some((*spot, p));
            }
        }
        // the middle: what the button under the pointer does
        let m = Rect::new(c.0 - 34.0, c.1 - 34.0, 68.0, 68.0);
        f.block(m);
        f.put(Quad::rect(m.x, m.y, m.w, m.h, krayumi_ui::theme::hex(0x1E1E24)).radius(34.0));
        if let Some(h) = hovered {
            let l = f.lay_out(
                h.name(),
                &Style::body(12.0, t.on_dark).weight(600),
                Some(64.0),
            );
            f.put_text(&l, c.0 - l.width / 2.0, c.1 - l.height / 2.0);
        }
    });
    let Some((spot, p)) = picked else {
        return;
    };
    match spot {
        Spot::Colour => {
            // its pop-up beside the ring, on the side with room
            let w = crate::shell::tools::POPUP_W;
            let right = c.0 + rad + BUTTON / 2.0 + 12.0;
            let x = if right + w <= win.right() - 8.0 {
                right
            } else {
                c.0 - rad - BUTTON / 2.0 - 12.0 - w
            };
            f.close();
            crate::shell::tools::open_colours_at(f, s, (x, c.1));
        }
        Spot::BrushType => {
            // the brushes beside the ring, on the side with room
            let w = BRUSHES_W;
            let right = c.0 + rad + BUTTON / 2.0 + 12.0;
            let x = if right + w <= win.right() - 8.0 {
                right
            } else {
                c.0 - rad - BUTTON / 2.0 - 12.0 - w
            };
            s.panel.ring_kinds_open = false;
            f.open(BRUSHES, x, c.1 - BRUSHES_H / 2.0);
        }
        Spot::Tool(tool) => {
            crate::shell::tools::follow_tool(s);
            s.tool = tool;
            f.close();
        }
        // (the ring stays, to undo again)
        Spot::Undo => s.actions.push(Action::Undo),
        Spot::Redo => s.actions.push(Action::Redo),
        Spot::More => {
            let _ = p;
            f.open(menu, at.0, at.1);
        }
    }
    f.again_at(std::time::Instant::now());
}

const BRUSHES_W: f32 = 280.0;
const BRUSHES_H: f32 = 420.0;

/// "Brush type"'s pop-up, while it's up: the kind of brushes (‹ ›: the next kind), then
/// their names; a click paints with one and puts it away.
pub fn brushes(f: &mut Frame, s: &mut State) {
    use crate::shell::engine::brushes as br;
    let Some((x, y)) = f.open_at(BRUSHES) else {
        return;
    };
    let t = f.theme();
    let win = f.window();
    let h = BRUSHES_H.min(win.h - 16.0);
    let x = x.min(win.right() - BRUSHES_W - 8.0).max(win.x + 8.0);
    let y = y.min(win.bottom() - h - 8.0).max(win.y + 8.0);
    // the kinds: Favourites, Recent, My brushes, then the library's
    let mut kinds: Vec<(String, String)> = vec![
        ("favourites".into(), "Favourites".into()),
        ("recent".into(), "Recent".into()),
        ("mine".into(), "My brushes".into()),
    ];
    kinds.extend(
        br::CATEGORIES
            .iter()
            .map(|(k, n)| (k.to_string(), n.to_string())),
    );
    let mut picked = None;
    f.popup_at(
        BRUSHES,
        Rect::new(x, y, BRUSHES_W, h),
        22.0,
        14.0,
        1.0,
        |f| {
            let row = f.alloc(0.0, 32.0);
            // (it starts on the Brushes tab's kind)
            if !kinds.iter().any(|k| k.0 == s.panel.ring_kind) {
                s.panel.ring_kind = s.panel.picker.category.clone();
            }
            let at = kinds
                .iter()
                .position(|k| k.0 == s.panel.ring_kind)
                .unwrap_or(0);
            let step = |f: &mut Frame, name: &str, r: Rect, text: &str| {
                let res = f.interact(id(name), r);
                f.put(
                    Quad::rect(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        if res.hovered { t.line } else { t.tablist },
                    )
                    .radius(8.0),
                );
                let l = f.lay_out(text, &Style::body(15.0, t.ink).weight(700), None);
                f.put_text(
                    &l,
                    r.x + (r.w - l.width) / 2.0,
                    r.y + (r.h - l.height) / 2.0,
                );
                res.clicked
            };
            let prev = Rect::new(row.x, row.y, 32.0, 32.0);
            let next = Rect::new(row.right() - 32.0, row.y, 32.0, 32.0);
            let mut go = None;
            if step(f, &format!("{BRUSHES}/prev"), prev, "‹") {
                go = Some((at + kinds.len() - 1) % kinds.len());
            }
            if step(f, &format!("{BRUSHES}/next"), next, "›") {
                go = Some((at + 1) % kinds.len());
            }
            // the kind's name: a click lists every kind to pick one from (again: back)
            let title = Rect::new(
                prev.right() + 6.0,
                row.y,
                next.x - prev.right() - 12.0,
                32.0,
            );
            let tres = f.interact(id(&format!("{BRUSHES}/kinds")), title);
            let listing = s.panel.ring_kinds_open;
            if tres.hovered || listing {
                f.put(Quad::rect(title.x, title.y, title.w, title.h, t.tablist).radius(8.0));
            }
            let (_, l) = crate::shell::header::fit_text(
                f,
                &format!("{} ▾", kinds[at].1),
                &Style::body(14.0, t.ink).weight(700),
                title.w - 12.0,
            );
            f.put_text(
                &l,
                title.x + (title.w - l.width) / 2.0,
                row.y + (row.h - l.height) / 2.0,
            );
            if tres.hovered {
                f.tooltip(
                    id(&format!("{BRUSHES}/kinds")),
                    "Pick a kind of brushes",
                    title,
                );
            }
            if tres.clicked {
                s.panel.ring_kinds_open = !listing;
            }
            if let Some(k) = go {
                s.panel.ring_kind = kinds[k].0.clone();
                s.panel.ring_kinds_open = false;
            }
            if s.panel.ring_kinds_open {
                // every kind, with how many brushes it has; the one shown ringed
                let rest = f.remaining().h;
                let rh = 32.0;
                let content = kinds.len() as f32 * rh;
                let mut chosen = None;
                f.scroll_area(&format!("{BRUSHES}/kind-list"), rest, content, |f| {
                    let area = f.alloc(0.0, content);
                    for (i, (k, name)) in kinds.iter().enumerate() {
                        let r = Rect::new(area.x, area.y + i as f32 * rh, area.w, rh);
                        let res = f.interact(id(&format!("{BRUSHES}/kind/{k}")), r);
                        let on = i == at;
                        let (bg, fg) = if on {
                            (t.coral, t.on_coral)
                        } else if res.hovered {
                            (t.line, t.ink)
                        } else {
                            ([0.0; 4], t.ink)
                        };
                        f.put(Quad::rect(r.x, r.y + 1.0, r.w, r.h - 2.0, bg).radius(9.0));
                        let n = crate::shell::brushes_ui::in_kind(s, k).len();
                        let nl = f.lay_out(
                            &n.to_string(),
                            &Style::body(12.0, krayumi_ui::theme::alpha(fg, 0.6)).weight(600),
                            None,
                        );
                        let (_, l) = crate::shell::header::fit_text(
                            f,
                            name,
                            &Style::body(13.0, fg).weight(600),
                            r.w - 30.0 - nl.width,
                        );
                        f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
                        f.put_text(
                            &nl,
                            r.right() - 10.0 - nl.width,
                            r.y + (r.h - nl.height) / 2.0,
                        );
                        if res.clicked {
                            chosen = Some(k.clone());
                        }
                    }
                });
                if let Some(k) = chosen {
                    s.panel.ring_kind = k;
                    s.panel.ring_kinds_open = false;
                }
                return;
            }
            // the brushes of that kind
            let ids = crate::shell::brushes_ui::in_kind(s, &kinds[go.unwrap_or(at)].0);
            let rest = f.remaining().h;
            if ids.is_empty() {
                let l = f.lay_out(
                    "None here yet.",
                    &Style::body(13.0, krayumi_ui::theme::alpha(t.ink, 0.55)).weight(600),
                    None,
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                return;
            }
            let rh = 32.0;
            let content = ids.len() as f32 * rh;
            f.scroll_area(&format!("{BRUSHES}/list"), rest, content, |f| {
                let area = f.alloc(0.0, content);
                for (i, bid) in ids.iter().enumerate() {
                    let r = Rect::new(area.x, area.y + i as f32 * rh, area.w, rh);
                    let res = f.interact(id(&format!("{BRUSHES}/b/{bid}")), r);
                    let on = bid.as_str() == s.paint_brush();
                    let (bg, fg) = if on {
                        (t.coral, t.on_coral)
                    } else if res.hovered {
                        (t.line, t.ink)
                    } else {
                        ([0.0; 4], t.ink)
                    };
                    f.put(Quad::rect(r.x, r.y + 1.0, r.w, r.h - 2.0, bg).radius(9.0));
                    let l = f.lay_out(
                        &br::name(bid),
                        &Style::body(13.0, fg).weight(600),
                        Some(r.w - 20.0),
                    );
                    f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
                    if res.clicked {
                        picked = Some(bid.clone());
                    }
                }
            });
        },
    );
    if let Some(b) = picked {
        br::pick(s, &b);
        f.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rings_buttons_come_from_settings_with_more_always_there() {
        let mut s = State::demo();
        assert_eq!(spots(&s), SPOTS.to_vec(), "as it comes: with Brush type");
        assert!(spots(&s).contains(&Spot::BrushType));
        s.settings.ring = vec![
            "tool:Lasso".into(),
            "nonsense".into(),
            "undo".into(),
            "undo".into(),
        ];
        assert_eq!(
            spots(&s),
            [Spot::Tool(Tool::Lasso), Spot::Undo, Spot::More],
            "unknown and repeated ones left out; More… added"
        );
        s.settings.ring = all().iter().map(|x| x.key()).collect();
        let v = spots(&s);
        assert_eq!(v.len(), MAX_SPOTS);
        assert!(v.contains(&Spot::More));
        // every key reads back
        for x in all() {
            assert_eq!(Spot::from_key(&x.key()), Some(x));
        }
        // more buttons: further out, not touching
        let n = MAX_SPOTS;
        let (a, b) = (spot_at((0.0, 0.0), 0, n), spot_at((0.0, 0.0), 1, n));
        assert!(((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() >= BUTTON);
    }
}
