//! The bell, in the top right corner of every hub page, and its panel sliding in from the
//! right: what happened (a new follower, cheers, notes, posts from people you follow, a pack
//! you kept removed and why, a pack updated, a new pack in Resources). Asked of krayumi.com
//! when the hub shows and every minute while it does.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};
use serde::Deserialize;
use serde_json::json;

use super::{Ease, Page, eyebrow, hit, icons, still};
use crate::shell::kit;
use crate::state::State;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Actor {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Target {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Line {
    pub id: i64,
    #[serde(default)]
    pub ids: Vec<i64>,
    pub kind: String,
    #[serde(default)]
    pub actors: Vec<Actor>,
    #[serde(default)]
    pub others: u32,
    #[serde(default)]
    pub target: Option<Target>,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub read: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct List {
    #[serde(default)]
    unread: u32,
    #[serde(default)]
    lines: Vec<Line>,
}

#[derive(Debug, Clone, Default)]
pub struct Bell {
    pub lines: Vec<Line>,
    pub unread: u32,
    pub open: Ease,
    asked: Option<Instant>,
    pub note: String,
}

const PANEL_W: f32 = 400.0;

fn refresh(s: &mut State) {
    if !s.account.linked {
        return;
    }
    let due = s
        .hub
        .bell
        .asked
        .is_none_or(|t| t.elapsed() > Duration::from_secs(60));
    if due && !s.hub.net.busy("bell") {
        s.hub.bell.asked = Some(Instant::now());
        s.hub.net.get("bell", "/api/app/notifications");
    }
    if let Some(r) = s.hub.net.take("bell") {
        match r.and_then(|v| serde_json::from_value::<List>(v).map_err(|e| e.to_string())) {
            Ok(l) => {
                s.hub.bell.unread = l.unread;
                s.hub.bell.lines = l.lines;
                s.hub.bell.note.clear();
            }
            Err(e) => s.hub.bell.note = e,
        }
    }
    let _ = s.hub.net.take("bell/read");
}

/// The bell (44 × 44 at `r`), with the number of new lines.
pub fn button(f: &mut Frame, r: Rect, s: &mut State) {
    refresh(s);
    let t = f.theme();
    let open = s.hub.bell.open.target() > 0.5;
    let n = s.hub.bell.unread;
    let label = if n > 0 {
        format!("Notifications, {n} new")
    } else {
        "Notifications".to_string()
    };
    let res = hit(f, "hub/bell", r, &label, Role::Button);
    let (bg, fg) = if open {
        (t.ink, t.on_ink)
    } else if res.hovered {
        (crate::shell::header::mix(t.card, t.ink, 0.05), t.ink)
    } else {
        (t.card, t.ink)
    };
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, bg)
            .radius(13.0)
            .border(if open { 0.0 } else { 1.0 }, t.line),
    );
    f.icon(icons::BELL, r.x + 12.0, r.y + 12.0, 20.0, fg);
    if n > 0 {
        let txt = if n > 99 {
            "99+".to_string()
        } else {
            n.to_string()
        };
        let l = f.lay_out(&txt, &Style::body(10.5, t.on_coral).weight(700), None);
        let w = (l.width + 10.0).max(18.0);
        let b = Rect::new(r.right() - w + 4.0, r.y - 4.0, w, 18.0);
        f.put(Quad::rect(b.x - 2.0, b.y - 2.0, b.w + 4.0, b.h + 4.0, t.paper).radius(11.0));
        f.put(Quad::rect(b.x, b.y, b.w, b.h, t.coral).radius(9.0));
        f.put_text(
            &l,
            b.x + (b.w - l.width) / 2.0,
            b.y + (18.0 - l.height) / 2.0,
        );
    }
    if res.clicked {
        toggle(s);
    }
}

pub fn toggle(s: &mut State) {
    let to = if s.hub.bell.open.target() > 0.5 {
        0.0
    } else {
        1.0
    };
    s.hub.bell.open.go(to, Instant::now());
    if to > 0.5 {
        crate::shell::tour::did(s, "hub:bell");
        s.hub.bell.asked = None;
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn ago(at: u64, now: u64) -> String {
    let m = now.saturating_sub(at) / 60_000;
    match m {
        0 => "Just now".into(),
        1..=59 => format!("{m} min ago"),
        60..=1439 => format!("{} h ago", m / 60),
        1440..=2879 => "Yesterday".into(),
        _ => format!("{} days ago", m / 1440),
    }
}

/// A line in words: its title and what it says under it.
pub fn words(l: &Line) -> (String, String) {
    let who = match (l.actors.first(), l.actors.get(1)) {
        (Some(a), None) if l.others == 0 => a.name.clone(),
        (Some(a), Some(b)) if l.others == 0 => format!("{} and {}", a.name, b.name),
        (Some(a), _) => format!(
            "{} and {} others",
            a.name,
            l.others + l.actors.len() as u32 - 1
        ),
        (None, _) => String::new(),
    };
    let what = l
        .target
        .as_ref()
        .map(|t| t.name.clone())
        .unwrap_or_default();
    match l.kind.as_str() {
        "follow" => (
            format!("{who} followed you"),
            "See their work in Community.".into(),
        ),
        "cheer" => (format!("{who} cheered {what}"), String::new()),
        "note" => (
            format!("{who} left a note on {what}"),
            format!("“{}”", l.reason),
        ),
        "post" => (
            format!("{who} posted {what}"),
            "Someone you follow has something new.".into(),
        ),
        "removed" => {
            let body = match (l.actors.first(), l.reason.is_empty()) {
                (Some(a), true) => format!(
                    "{} took it down from Krayumi, so it has left your library.",
                    a.name
                ),
                (Some(a), false) => format!(
                    "{} took it down from Krayumi, so it has left your library. Their reason: “{}”",
                    a.name, l.reason
                ),
                (None, true) => "The Krayumi team removed it. It has left your library.".into(),
                (None, false) => format!(
                    "The Krayumi team removed it. {} It has left your library.",
                    l.reason
                ),
            };
            (format!("{what} was removed"), body)
        }
        "updated" => (
            format!("{what} was updated"),
            "Your library has the new version.".into(),
        ),
        "new_pack" => (
            format!("New in Resources: {what}"),
            "Get it from Resources.".into(),
        ),
        _ => (if what.is_empty() { who } else { what }, l.reason.clone()),
    }
}

fn icon_of(kind: &str) -> (&'static str, [f32; 4], [f32; 4]) {
    match kind {
        "removed" => (
            icons::TRASH,
            [0.99, 0.89, 0.86, 1.0],
            [0.72, 0.2, 0.11, 1.0],
        ),
        "new_pack" => (
            icons::RESOURCES,
            [0.88, 0.9, 0.96, 1.0],
            [0.16, 0.23, 0.56, 1.0],
        ),
        "cheer" => (icons::CHEER, [1.0, 0.95, 0.84, 1.0], [0.6, 0.42, 0.0, 1.0]),
        "note" => (
            icons::NOTE,
            [0.94, 0.89, 0.93, 1.0],
            [0.44, 0.31, 0.39, 1.0],
        ),
        "follow" => (
            icons::FOLLOW,
            [0.88, 0.9, 0.96, 1.0],
            [0.16, 0.23, 0.56, 1.0],
        ),
        "post" => (
            icons::COMMUNITY,
            [0.87, 0.94, 0.89, 1.0],
            [0.18, 0.49, 0.31, 1.0],
        ),
        _ => (
            icons::UPDATE,
            [0.87, 0.94, 0.89, 1.0],
            [0.18, 0.49, 0.31, 1.0],
        ),
    }
}

/// The panel, sliding in from the right over the hub (a dim shade behind it).
pub fn panel(f: &mut Frame, win: Rect, s: &mut State) {
    let now = Instant::now();
    let k = s.hub.bell.open.value(now, still(s));
    if s.hub.bell.open.moving(now) && !still(s) {
        f.again_at(now + Duration::from_millis(16));
    }
    if k <= 0.001 {
        return;
    }
    let t = f.theme();
    let w = if win.w < 600.0 { win.w } else { PANEL_W };
    let x = win.right() - w * k;
    let r = Rect::new(x, win.y, w, win.h);
    let mut close = false;
    let mut mark = false;
    let mut go: Option<Page> = None;
    let lines = s.hub.bell.lines.clone();
    let note = s.hub.bell.note.clone();
    let linked = s.account.linked;
    f.overlay(|f| {
        // the shade: a click on it closes the panel
        f.put(Quad::rect(win.x, win.y, win.w, win.h, alpha(t.ink, 0.18 * k)));
        if hit(f, "hub/bell/shade", Rect::new(win.x, win.y, x - win.x, win.h), "Close notifications", Role::Button).clicked {
            close = true;
        }
        f.block(r);
        f.put(Quad::rect(r.x - 30.0, r.y, 30.0, r.h, alpha(t.ink, 0.05 * k)).shadow(30.0));
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card));
        f.put(Quad::rect(r.x, r.y, 1.0, r.h, t.line));
        let px = r.x + 24.0;
        let pw = r.w - 48.0;
        let l = f.lay_out("Notifications", &Style::display(22.0, t.ink).weight(800), None);
        f.put_text(&l, px, r.y + 24.0);
        let cb = Rect::new(r.right() - 24.0 - 36.0, r.y + 20.0, 36.0, 36.0);
        let res = hit(f, "hub/bell/close", cb, "Close notifications", Role::Button);
        f.put(Quad::rect(cb.x, cb.y, cb.w, cb.h, if res.hovered { crate::shell::header::mix(t.card, t.ink, 0.08) } else { crate::shell::header::mix(t.card, t.ink, 0.04) }).radius(11.0));
        f.icon(icons::NEXT, cb.x + 9.0, cb.y + 9.0, 18.0, t.ink);
        close |= res.clicked;
        let mw = kit::pill_width(f, "Mark all read");
        if kit::pill(f, "hub/bell/read", Rect::new(cb.x - 8.0 - mw, cb.y, mw, 36.0), "Mark all read", Kind::Ghost, lines.iter().any(|l| !l.read)) {
            mark = true;
        }
        let mut y = r.y + 76.0;
        let start = f.here();
        if !linked {
            kit::put_line(f, "Sign in to get notifications: new followers, cheers, notes, and what happens to the packs you keep.", px, y, 13.5, kit::subtle(), 500, Some(pw));
        } else if lines.is_empty() {
            let msg = if note.is_empty() { "Nothing yet. Cheers, notes and new followers show here." } else { &note };
            kit::put_line(f, msg, px, y, 13.5, kit::subtle(), 500, Some(pw));
        }
        let nowms = now_ms();
        let mut group = "";
        for (i, ln) in lines.iter().enumerate() {
            let g = if nowms.saturating_sub(ln.at) < 86_400_000 { "Today" } else { "Earlier" };
            if g != group {
                group = g;
                y += 8.0;
                y += eyebrow(f, g, px, y) + 6.0;
            }
            let (title, body) = words(ln);
            let (ic, bg, fg) = icon_of(&ln.kind);
            f.put(Quad::rect(px, y, pw, 1.0, t.line));
            let row_y = y + 14.0;
            f.put(Quad::rect(px, row_y, 36.0, 36.0, bg).radius(11.0));
            f.icon(ic, px + 9.0, row_y + 9.0, 18.0, fg);
            let tw = pw - 48.0 - 16.0;
            let tl = f.lay_out(&title, &Style::body(13.5, t.ink).weight(700), Some(tw));
            f.put_text(&tl, px + 48.0, row_y);
            let mut ly = row_y + tl.height + 3.0;
            if !body.is_empty() {
                let bl = f.lay_out(&body, &Style::body(13.0, alpha(t.ink, 0.8)).weight(500), Some(tw));
                f.put_text(&bl, px + 48.0, ly);
                ly += bl.height + 6.0;
            }
            kit::put_line(f, &ago(ln.at, nowms), px + 48.0, ly, 12.0, kit::subtle(), 500, None);
            ly += 18.0;
            if !ln.read {
                f.put(Quad::rect(px + pw - 8.0, row_y + 6.0, 8.0, 8.0, t.coral).radius(4.0));
            }
            let rr = Rect::new(px, y, pw, ly - y + 10.0);
            if hit(f, &format!("hub/bell/line/{i}"), rr, &title, Role::Button).clicked {
                go = Some(match ln.kind.as_str() {
                    "new_pack" | "updated" if ln.target.as_ref().is_some_and(|t| t.kind.starts_with("resource")) => Page::Resources,
                    "removed" | "updated" => Page::Library,
                    _ => Page::Community,
                });
            }
            y = ly + 10.0;
        }
        f.clip_from(start, Rect::new(r.x, r.y + 70.0, r.w, r.h - 70.0));
    });
    if kit::esc(f) {
        close = true;
    }
    if mark {
        for l in s.hub.bell.lines.iter_mut() {
            l.read = true;
        }
        s.hub.bell.unread = 0;
        s.hub.net.post(
            "bell/read",
            "/api/app/notifications",
            json!({ "all": true }),
        );
    }
    if let Some(p) = go {
        s.hub.go(p);
        close = true;
    }
    if close && s.hub.bell.open.target() > 0.5 {
        toggle(s);
    }
}
