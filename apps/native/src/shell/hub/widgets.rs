//! What Resources, My Library and the Hub share: the search box and Filter, the kind chips,
//! a pack's picture (drawn for its kind when it has none), and the one Get button.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::{hit, icons, net::Pic};
use crate::shell::kit;

/// Search and Filter (sort, when, and "only what's not in my library").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Finder {
    pub q: String,
    pub open: bool,
    /// 0 newest, 1 most popular, 2 A to Z
    pub sort: usize,
    /// 0 any time, 1 this week, 2 this month
    pub when: usize,
    pub hide_got: bool,
}

pub const SORTS: [&str; 3] = ["Newest", "Most popular", "A to Z"];
pub const WHENS: [&str; 3] = ["Any time", "This week", "This month"];

impl Finder {
    pub fn active(&self) -> bool {
        self.sort != 0 || self.when != 0 || self.hide_got
    }

    /// Whether `text` matches the search.
    pub fn matches(&self, text: &str) -> bool {
        let q = self.q.trim().to_lowercase();
        q.is_empty() || text.to_lowercase().contains(&q)
    }

    /// A time (ms) inside the Filter's "when".
    pub fn within(&self, at_ms: u64, now_ms: u64) -> bool {
        let day = 86_400_000u64;
        match self.when {
            1 => now_ms.saturating_sub(at_ms) <= 7 * day,
            2 => now_ms.saturating_sub(at_ms) <= 31 * day,
            _ => true,
        }
    }

    /// The website's words for the sort and the time (the Hub asks it to sort).
    pub fn query(&self) -> String {
        let sort = ["new", "popular", "az"][self.sort.min(2)];
        let within = ["", "week", "month"][self.when.min(2)];
        format!("sort={sort}&within={within}&q={}", urlencoding(&self.q))
    }
}

fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The search box and the Filter button, ending at `right` on the row at `y` (44 tall);
/// `when_word` names the time part ("Posted", "Added to my library"). Returns whether
/// anything changed, and the x it starts at.
#[allow(clippy::too_many_arguments)]
pub fn finder(
    f: &mut Frame,
    name: &str,
    right: f32,
    y: f32,
    fd: &mut Finder,
    when_word: &str,
    hide_word: Option<&str>,
    search_hint: &str,
) -> (bool, f32) {
    let t = f.theme();
    let before = fd.clone();
    let fw = kit::pill_width(f, "Filter") + 40.0;
    let fr = Rect::new(right - fw, y, fw, 44.0);
    let res = hit(f, &format!("{name}/filter"), fr, "Filter", Role::Button);
    let (bg, fg) = if fd.open {
        (t.ink, t.on_ink)
    } else if res.hovered {
        (crate::shell::header::mix(t.card, t.ink, 0.05), t.ink)
    } else {
        (t.card, t.ink)
    };
    f.put(
        Quad::rect(fr.x, fr.y, fr.w, fr.h, bg)
            .radius(12.0)
            .border(if fd.open { 0.0 } else { 1.0 }, t.line),
    );
    f.icon(icons::FILTER, fr.x + 14.0, fr.y + 13.0, 18.0, fg);
    let l = f.lay_out("Filter", &Style::body(13.5, fg).weight(600), None);
    f.put_text(&l, fr.x + 38.0, fr.y + (44.0 - l.height) / 2.0);
    if fd.active() && !fd.open {
        f.put(Quad::rect(fr.right() - 14.0, fr.y + 18.0, 7.0, 7.0, t.coral).radius(3.5));
    }
    if res.clicked {
        fd.open = !fd.open;
    }
    // (one field, its magnifier inside it)
    let sw = 260.0;
    let fh = t.control_height;
    let sr = Rect::new(fr.x - 10.0 - sw, y + (44.0 - fh) / 2.0, sw, fh);
    let mut q = fd.q.clone();
    f.column_in(sr, 0.0, |f| {
        f.text_field_led(&format!("{name}/search"), &mut q, search_hint, sw, 26.0);
    });
    f.icon(
        icons::SEARCH,
        sr.x + 13.0,
        sr.y + (fh - 18.0) / 2.0,
        18.0,
        kit::subtle(),
    );
    fd.q = q;
    if fd.open {
        popover(
            f,
            name,
            Rect::new(fr.right() - 300.0, fr.bottom() + 8.0, 300.0, 0.0),
            fd,
            when_word,
            hide_word,
        );
    }
    (*fd != before, sr.x)
}

fn popover(
    f: &mut Frame,
    name: &str,
    at: Rect,
    fd: &mut Finder,
    when_word: &str,
    hide_word: Option<&str>,
) {
    let t = f.theme();
    let h = if hide_word.is_some() { 252.0 } else { 212.0 };
    let r = Rect::new(at.x, at.y, at.w, h);
    f.overlay(|f| {
        f.block(r);
        f.put(
            Quad::rect(r.x, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.16))
                .radius(16.0)
                .shadow(20.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(16.0)
                .border(1.0, t.line),
        );
        let x = r.x + 16.0;
        let mut y = r.y + 16.0;
        y += super::eyebrow(f, "Sort by", x, y) + 8.0;
        opts(f, &format!("{name}/sort"), x, y, &SORTS, &mut fd.sort);
        y += 40.0;
        y += super::eyebrow(f, when_word, x, y) + 8.0;
        opts(f, &format!("{name}/when"), x, y, &WHENS, &mut fd.when);
        y += 42.0;
        if let Some(word) = hide_word {
            let sw = Rect::new(x, y, 36.0, 22.0);
            let mut on = fd.hide_got;
            kit::switch(f, &format!("{name}/hide"), sw, &mut on);
            fd.hide_got = on;
            kit::put_line(f, word, x + 46.0, y + 2.0, 13.0, t.ink, 600, None);
            y += 38.0;
        }
        f.put(Quad::rect(r.x, y, r.w, 1.0, t.line));
        y += 10.0;
        if kit::pill(
            f,
            &format!("{name}/clear"),
            Rect::new(x, y, 70.0, 32.0),
            "Clear",
            Kind::Ghost,
            true,
        ) {
            let q = fd.q.clone();
            *fd = Finder {
                q,
                open: true,
                ..Default::default()
            };
        }
        if kit::pill(
            f,
            &format!("{name}/done"),
            Rect::new(r.right() - 16.0 - 70.0, y, 70.0, 32.0),
            "Done",
            Kind::Primary,
            true,
        ) {
            fd.open = false;
        }
    });
    if kit::esc(f) {
        fd.open = false;
    }
}

fn opts(f: &mut Frame, name: &str, x: f32, y: f32, items: &[&str], picked: &mut usize) {
    let mut cx = x;
    for (i, text) in items.iter().enumerate() {
        let w = kit::pill_width(f, text) - 6.0;
        if chip(
            f,
            &format!("{name}/{i}"),
            Rect::new(cx, y, w, 30.0),
            text,
            *picked == i,
        ) {
            *picked = i;
        }
        cx += w + 6.0;
    }
}

/// One chip; whether it was clicked.
pub fn chip(f: &mut Frame, name: &str, r: Rect, text: &str, on: bool) -> bool {
    let t = f.theme();
    let res = hit(f, name, r, text, Role::Tab);
    let (bg, fg) = if on {
        (t.ink, t.on_ink)
    } else if res.hovered {
        (crate::shell::header::mix(t.card, t.ink, 0.05), t.ink)
    } else {
        (t.card, t.ink)
    };
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, bg)
            .radius(10.0)
            .border(if on { 0.0 } else { 1.0 }, t.line),
    );
    let l = f.lay_out(text, &Style::body(13.0, fg).weight(600), None);
    f.put_text(
        &l,
        r.x + (r.w - l.width) / 2.0,
        r.y + (r.h - l.height) / 2.0,
    );
    res.clicked
}

/// A row of chips that wraps within `w`; its height. `picked` changes on a click.
pub fn chips(
    f: &mut Frame,
    name: &str,
    x: f32,
    y: f32,
    w: f32,
    items: &[&str],
    picked: &mut usize,
) -> f32 {
    let (mut cx, mut cy) = (x, y);
    for (i, text) in items.iter().enumerate() {
        let cw = f
            .lay_out(text, &Style::body(13.0, [0.0; 4]).weight(600), None)
            .width
            + 28.0;
        if cx + cw > x + w && cx > x {
            cx = x;
            cy += 42.0;
        }
        if chip(
            f,
            &format!("{name}/{i}"),
            Rect::new(cx, cy, cw, 34.0),
            text,
            *picked == i,
        ) {
            *picked = i;
        }
        cx += cw + 8.0;
    }
    cy + 34.0 - y
}

/// The kinds a pack may be, as the hub names them (the website's words → shown words).
pub fn kind_word(kind: &str) -> &'static str {
    match kind {
        "brushes" => "Brushes",
        "palettes" => "Palettes",
        "poses" => "Poses",
        "gamut-masks" | "screentones" => "Masks",
        "templates" => "Templates",
        "papers" => "Textures",
        "image-hoses" => "Image hoses",
        "guides" => "Guides",
        "projects" => "Starter projects",
        "fonts" => "Fonts",
        "courses" => "Courses",
        _ => "Packs",
    }
}

/// A pack's picture: its cover when there is one, else one drawn for its kind.
pub fn preview(
    f: &mut Frame,
    key: &str,
    r: Rect,
    kind: &str,
    pic: Option<&Pic>,
    swatches: &[[f32; 4]],
) {
    let t = f.theme();
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, t.card)
            .radius(16.0)
            .border(1.0, alpha(t.ink, 0.06)),
    );
    if let Some(p) = pic {
        let (w, h) = (p.0 as f32, p.1 as f32);
        let k = (r.w / w).min(r.h / h) * 0.9;
        let at = Rect::new(
            r.x + (r.w - w * k) / 2.0,
            r.y + (r.h - h * k) / 2.0,
            w * k,
            h * k,
        );
        f.picture(key, p.0, p.1, &p.2, at);
        return;
    }
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    match kind {
        "brushes" => {
            f.icon_stroked(
                "M3 15 C 8 4, 15 20, 21 9",
                cx - 64.0,
                cy - 40.0,
                128.0,
                t.ink,
                0.5,
            );
            f.icon_stroked(
                "M3 15 C 8 4, 15 20, 21 9",
                cx - 64.0,
                cy - 16.0,
                128.0,
                alpha(t.coral, 0.75),
                2.2,
            );
        }
        "palettes" => {
            let sw: Vec<[f32; 4]> = if swatches.is_empty() {
                vec![
                    t.coral,
                    crate::shell::header::mix(t.coral, t.ink, 0.4),
                    [0.42, 0.55, 0.31, 1.0],
                    [0.29, 0.44, 0.65, 1.0],
                    [0.91, 0.86, 0.77, 1.0],
                ]
            } else {
                swatches.to_vec()
            };
            let n = sw.len().min(6) as f32;
            let bw = 26.0;
            let x0 = cx - (n * (bw + 6.0) - 6.0) / 2.0;
            for (i, c) in sw.iter().take(6).enumerate() {
                f.put(Quad::rect(x0 + i as f32 * (bw + 6.0), cy - 32.0, bw, 64.0, *c).radius(8.0));
            }
        }
        "poses" => {
            let fig = "M9 4a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M11 6v7 M11 8l-4 3 M11 8l4-2 M11 13l-3 7 M11 13l3 6";
            f.icon_stroked(fig, cx - 76.0, cy - 40.0, 80.0, t.ink, 1.2);
            f.icon_stroked(fig, cx - 4.0, cy - 40.0, 80.0, t.ink, 1.2);
        }
        "gamut-masks" | "screentones" => {
            f.put(
                Quad::rect(
                    r.x + 24.0,
                    r.y + 22.0,
                    r.w - 48.0,
                    r.h - 44.0,
                    crate::shell::header::mix(t.paper, t.ink, 0.06),
                )
                .radius(6.0),
            );
            f.put(
                Quad::rect(
                    r.x + 24.0,
                    r.y + 22.0,
                    r.w - 48.0,
                    (r.h - 44.0) * 0.55,
                    t.ink,
                )
                .radius(6.0),
            );
        }
        "templates" => {
            let pw = 84.0;
            let ph = 108.0;
            let p = Rect::new(cx - pw / 2.0, cy - ph / 2.0, pw, ph);
            f.put(
                Quad::rect(
                    p.x,
                    p.y,
                    p.w,
                    p.h,
                    crate::shell::header::mix(t.paper, t.card, 0.5),
                )
                .radius(4.0)
                .border(1.0, t.line),
            );
            for (x, y, w, h) in [
                (6.0, 6.0, 34.0, 30.0),
                (44.0, 6.0, 34.0, 30.0),
                (6.0, 40.0, 72.0, 28.0),
                (6.0, 72.0, 34.0, 30.0),
                (44.0, 72.0, 34.0, 30.0),
            ] {
                f.put(Quad::rect(p.x + x, p.y + y, w, h, [0.0; 4]).border(2.0, t.ink));
            }
        }
        "papers" => {
            f.put(
                Quad::rect(
                    r.x + 24.0,
                    r.y + 22.0,
                    r.w - 48.0,
                    r.h - 44.0,
                    [0.93, 0.90, 0.84, 1.0],
                )
                .radius(6.0),
            );
            for i in 0..6 {
                let yy = r.y + 36.0 + i as f32 * ((r.h - 72.0) / 6.0);
                let xx = r.x + 36.0 + (i % 3) as f32 * 22.0;
                f.put(Quad::rect(xx, yy, r.w * 0.3, 3.0, [0.82, 0.78, 0.69, 1.0]).radius(1.5));
            }
        }
        _ => {
            f.icon(icons::RESOURCES, cx - 24.0, cy - 24.0, 48.0, kit::subtle());
        }
    }
}

/// The one Get button: "Get" (dark), or "In library" (green word, quiet); whether pressed.
pub fn get_button(f: &mut Frame, name: &str, r: Rect, got: bool, enabled: bool) -> bool {
    let t = f.theme();
    let res = hit(
        f,
        name,
        r,
        if got { "In library" } else { "Get" },
        Role::Button,
    );
    let green = [0.18, 0.49, 0.31, 1.0];
    let (bg, fg) = if !enabled {
        (
            crate::shell::header::mix(t.paper, t.ink, 0.08),
            kit::subtle(),
        )
    } else if got {
        (t.card, green)
    } else if res.hovered {
        (crate::shell::header::mix(t.ink, t.card, 0.15), t.on_ink)
    } else {
        (t.ink, t.on_ink)
    };
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, bg)
            .radius(11.0)
            .border(if got { 1.0 } else { 0.0 }, alpha(green, 0.3)),
    );
    let text = if got { "In library" } else { "Get" };
    let l = f.lay_out(text, &Style::body(13.0, fg).weight(700), None);
    f.put_text(
        &l,
        r.x + (r.w - l.width) / 2.0,
        r.y + (r.h - l.height) / 2.0,
    );
    enabled && res.clicked
}

/// The Get button's width (both its words fit, so it doesn't jump).
pub const GET_W: f32 = 96.0;

/// A grid's columns for a page `w` wide (4 wide, fewer narrower).
pub fn columns(w: f32) -> usize {
    if w >= 1000.0 {
        4
    } else if w >= 700.0 {
        3
    } else {
        2
    }
}

/// What a page shows while its list isn't there: "Loading…" while it's asked for; signed
/// out, why and a Sign in button; otherwise what went wrong and Try again. Whether Try again
/// was pressed (the page asks again).
#[allow(clippy::too_many_arguments)]
pub fn waiting(
    f: &mut Frame,
    name: &str,
    x: f32,
    y: f32,
    w: f32,
    s: &mut crate::state::State,
    busy: bool,
    note: &str,
) -> bool {
    if busy {
        kit::put_line(f, "Loading…", x, y, 14.0, kit::subtle(), 500, Some(w));
        return false;
    }
    let (said, button) = if !s.account.linked {
        (
            "Sign in to your Krayumi account to see this.",
            if s.account.busy {
                "Signing in…"
            } else {
                "Sign in"
            },
        )
    } else if note.is_empty() {
        (
            "Couldn’t reach krayumi.com. Check your connection.",
            "Try again",
        )
    } else {
        (note, "Try again")
    };
    kit::put_line(f, said, x, y, 14.0, kit::subtle(), 500, Some(w));
    let bw = kit::pill_width(f, button) + 20.0;
    let pressed = kit::pill(
        f,
        &format!("{name}/again"),
        Rect::new(x, y + 34.0, bw, 40.0),
        button,
        if s.account.linked {
            Kind::Secondary
        } else {
            Kind::Primary
        },
        !s.account.busy,
    );
    if pressed && !s.account.linked {
        crate::shell::account_ui::sign_in(s);
        return false;
    }
    pressed
}
