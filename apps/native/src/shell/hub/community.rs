//! Community: Featured (ranked by the website), Following (newest first) and the Hub (what
//! people made and share, one Get button each).
//!
//! A post is shown large, at its own shape (wide or tall, never cropped). Everything you do
//! with it sits on it, in a column down its right edge: cheers, notes, saved, the Playbook.
//! The Playbook (who made it, the palette, the brushes, support links) slides in from the
//! right and the post shrinks to make room: it never covers the work. An animation plays
//! with one smooth line under it. Up and Down (or dragging the post up and down) go from one
//! post to the next.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};
use serde::Deserialize;
use serde_json::{Value, json};

use super::pack::{From, PackRef, Source};
use super::pages::scrolled;
use super::widgets::{self, Finder, GET_W};
use super::{Ease, Page, eyebrow, hit, icons, margins, page_head, still};
use crate::shell::kit;
use crate::state::State;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Support {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Author {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub support: Vec<Support>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsedBrush {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub access: String,
    #[serde(default)]
    pub pack: Option<Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Post {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub palette: Vec<String>,
    #[serde(default)]
    pub brushes: Vec<UsedBrush>,
    #[serde(default)]
    pub likes: u32,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub author: Author,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub fps: u32,
    #[serde(default)]
    pub frames: u32,
    #[serde(default)]
    pub saves: u32,
    #[serde(default)]
    pub notes: u32,
    #[serde(default)]
    pub cheered: bool,
    #[serde(default)]
    pub saved: bool,
    #[serde(default)]
    pub following: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Feed {
    #[serde(default)]
    posts: Vec<Post>,
    #[serde(default)]
    next: Option<Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubItem {
    pub source: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub items: u32,
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub got: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct HubList {
    #[serde(default)]
    items: Vec<HubItem>,
}

#[derive(Debug, Clone, Default)]
pub struct CommunityUi {
    /// 0 Featured, 1 Following, 2 Hub
    pub tab: usize,
    feeds: [Option<Vec<Post>>; 2],
    next: [Option<Value>; 2],
    pub note: String,
    pub at: usize,
    /// the Playbook's way out (0 shut, 1 open)
    pub playbook: Ease,
    /// the player: playing, and where it is (seconds) when it last changed
    pub paused: bool,
    play_from: f32,
    play_at: Option<Instant>,
    /// a post being dragged: where the press was, and how far it's gone
    drag: Option<(f32, f32)>,
    pub finder: Finder,
    pub hub_kind: usize,
    hub: Option<Vec<HubItem>>,
    hub_query: String,
    /// the monthly challenge (S17-T10)
    pub challenge: Option<crate::shell::post_ui::ChallengeNow>,
}

fn feed_key(tab: usize) -> &'static str {
    if tab == 1 {
        "community/following"
    } else {
        "community/featured"
    }
}

fn refresh(s: &mut State) {
    let c = &mut s.hub.community;
    if c.tab < 2 {
        let key = feed_key(c.tab);
        if c.feeds[c.tab].is_none() && !s.hub.net.busy(key) {
            let path = if c.tab == 1 {
                "/api/app/community/feed?tab=following"
            } else {
                "/api/app/community/feed?tab=featured"
            };
            s.hub.net.get(key, path);
        }
    } else if c.tab == CHALLENGE {
        if c.challenge.is_none() && !s.hub.net.busy("community/challenge") {
            s.hub.net.get("community/challenge", "/api/app/challenge");
        }
    } else {
        let kind = HUB_FILTERS[c.hub_kind].1;
        let q = format!("filter={kind}&{}", c.finder.query());
        if (c.hub.is_none() || c.hub_query != q) && !s.hub.net.busy("community/hub") {
            c.hub_query = q.clone();
            s.hub
                .net
                .get("community/hub", &format!("/api/app/hub/list?{q}"));
        }
    }
    for tab in 0..2 {
        if let Some(r) = s.hub.net.take(feed_key(tab)) {
            match r.and_then(|v| serde_json::from_value::<Feed>(v).map_err(|e| e.to_string())) {
                Ok(f) => {
                    s.hub.community.feeds[tab] = Some(f.posts);
                    s.hub.community.next[tab] = f.next;
                }
                Err(e) => {
                    s.hub.community.feeds[tab] = Some(Vec::new());
                    s.hub.community.note = e;
                }
            }
        }
    }
    if let Some(r) = s.hub.net.take("community/challenge") {
        match r.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())) {
            Ok(c) => s.hub.community.challenge = Some(c),
            Err(e) => {
                s.hub.community.challenge = Some(Default::default());
                s.hub.community.note = e;
            }
        }
    }
    if let Some(r) = s.hub.net.take("community/hub") {
        match r.and_then(|v| serde_json::from_value::<HubList>(v).map_err(|e| e.to_string())) {
            Ok(l) => s.hub.community.hub = Some(l.items),
            Err(e) => {
                s.hub.community.hub = Some(Vec::new());
                s.hub.community.note = e;
            }
        }
    }
    for k in ["community/cheer", "community/save", "community/follow"] {
        if let Some(Err(e)) = s.hub.net.take(k) {
            s.hub.community.note = e;
        }
    }
}

/// The Challenge tab.
const CHALLENGE: usize = 3;

/// The Hub's filter chips: (shown word, the website's filter word).
pub const HUB_FILTERS: [(&str, &str); 7] = [
    ("All", ""),
    ("Brushes", "brushes"),
    ("Palettes", "palettes"),
    ("Templates", "templates"),
    ("Masks", "masks"),
    ("Textures", "textures"),
    ("Poses", "poses"),
];

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    refresh(s);
    let t = f.theme();
    let m = margins(area);
    // the Playbook takes room from the right (and the post shrinks)
    let now = Instant::now();
    let pk = s.hub.community.playbook.value(now, still(s));
    if s.hub.community.playbook.moving(now) && !still(s) {
        f.again_at(now + Duration::from_millis(16));
    }
    let narrow = area.w < super::NARROW;
    let pb_w = if narrow { 0.0 } else { 420.0 * pk };
    let page = Rect::new(m.x, m.y, m.w - pb_w, m.h);
    let (head, right) = page_head(f, page, "Community", "", s);
    let pw = kit::pill_width(f, "+ Post your work") + 12.0;
    if kit::pill(
        f,
        "hub/community/post",
        Rect::new(right - pw, head.y + (head.h - 44.0) / 2.0, pw, 44.0),
        "+ Post your work",
        Kind::Primary,
        true,
    ) {
        crate::shell::hub::post::open(s);
    }
    let mut fd = s.hub.community.finder.clone();
    if page.w >= 1000.0 && s.hub.community.tab != CHALLENGE {
        let hint = if s.hub.community.tab == 2 {
            "Search the Hub"
        } else {
            "Search people and work"
        };
        let hide = if s.hub.community.tab == 2 {
            Some("Only what's not in my library")
        } else {
            None
        };
        widgets::finder(
            f,
            "hub/community/find",
            right - pw - 12.0,
            head.y + (head.h - 44.0) / 2.0,
            &mut fd,
            "Posted",
            hide,
            hint,
        );
    }
    s.hub.community.finder = fd;
    // the tabs
    let mut tab = s.hub.community.tab;
    let ty = head.bottom() + 16.0;
    let mut tx = page.x;
    for (i, name) in ["Featured", "Following", "Hub", "Challenge"]
        .iter()
        .enumerate()
    {
        let w = f
            .lay_out(name, &Style::body(13.5, t.ink).weight(600), None)
            .width
            + 28.0;
        if widgets::chip(
            f,
            &format!("hub/community/tab/{i}"),
            Rect::new(tx, ty, w, 36.0),
            name,
            tab == i,
        ) {
            tab = i;
        }
        tx += w + 6.0;
    }
    if tab != s.hub.community.tab {
        s.hub.community.tab = tab;
        s.hub.community.at = 0;
        if tab >= 2 {
            s.hub.community.playbook.go(0.0, now);
        }
        if tab == CHALLENGE {
            // (as it is now: a drawing may have been entered since)
            s.hub.community.challenge = None;
            crate::shell::tour::did(s, "hub:challenge");
        }
    }
    let body = Rect::new(
        page.x,
        ty + 36.0 + 22.0,
        page.w,
        (page.bottom() - ty - 58.0).max(0.0),
    );
    if tab == 2 {
        hub_tab(f, body, s);
    } else if tab == CHALLENGE {
        challenge_tab(f, body, s);
    } else {
        feed_tab(f, body, s, narrow);
    }
    // the Playbook, beside the post (on a narrow window: over its lower half)
    if tab < 2 && pk > 0.001 {
        let posts = s.hub.community.feeds[tab].clone().unwrap_or_default();
        if let Some(p) = posts.get(s.hub.community.at).cloned() {
            let r = if narrow {
                let h = area.h * 0.55 * pk;
                Rect::new(area.x, area.bottom() - h, area.w, h)
            } else {
                Rect::new(area.right() - 420.0 * pk, area.y, 420.0, area.h)
            };
            playbook(f, r, s, &p);
        }
    }
    if !s.hub.community.note.is_empty() {
        let note = s.hub.community.note.clone();
        kit::put_line(
            f,
            &note,
            page.x,
            page.bottom() - 4.0,
            12.0,
            t.coral,
            600,
            Some(page.w),
        );
    }
}

// ── Featured and Following ────────────────────────────────────────────────────────────

fn feed_tab(f: &mut Frame, body: Rect, s: &mut State, narrow: bool) {
    let t = f.theme();
    let tab = s.hub.community.tab;
    let failed = s.hub.community.feeds[tab]
        .as_ref()
        .is_some_and(|p| p.is_empty())
        && !s.hub.community.note.is_empty();
    if s.hub.community.feeds[tab].is_none() || failed || !s.account.linked {
        let busy = s.hub.net.busy(feed_key(tab));
        let note = s.hub.community.note.clone();
        if widgets::waiting(
            f,
            "hub/community/wait",
            body.x,
            body.y,
            body.w,
            s,
            busy,
            &note,
        ) {
            s.hub.community.note.clear();
            s.hub.community.feeds[tab] = None;
        }
        return;
    }
    let Some(posts) = s.hub.community.feeds[tab].clone() else {
        return;
    };
    let fd = s.hub.community.finder.clone();
    let posts: Vec<Post> = posts
        .into_iter()
        .filter(|p| fd.matches(&format!("{} {} {}", p.title, p.description, p.author.name)))
        .collect();
    if posts.is_empty() {
        let msg = if tab == 1 {
            "Nothing new from the people you follow. Follow someone from their post's Playbook."
        } else {
            "Nothing here yet."
        };
        kit::put_line(
            f,
            msg,
            body.x,
            body.y,
            14.0,
            kit::subtle(),
            500,
            Some(body.w),
        );
        return;
    }
    let at = s.hub.community.at.min(posts.len() - 1);
    s.hub.community.at = at;
    let p = posts[at].clone();
    // Up and Down, from one post to the next (not while typing in the search)
    if !f.typing() && !f.any_open() {
        if f.take_key("Down", false) {
            step(s, 1, posts.len());
        }
        if f.take_key("Up", false) {
            step(s, -1, posts.len());
        }
    }
    let landscape = p.width >= p.height || p.height == 0;
    // the label: under a wide post, beside a tall one (stacked on a narrow window)
    let label_h = if landscape || narrow { 112.0 } else { 0.0 };
    let label_w = if landscape || narrow { body.w } else { 320.0 };
    let player_h = if p.frames > 1 { 44.0 } else { 0.0 };
    let art_area = if landscape || narrow {
        Rect::new(body.x, body.y, body.w, body.h - label_h - player_h - 18.0)
    } else {
        Rect::new(
            body.x,
            body.y,
            body.w - label_w - 40.0,
            body.h - player_h - 12.0,
        )
    };
    let (aw, ah) = if p.width > 0 && p.height > 0 {
        (p.width as f32, p.height as f32)
    } else {
        (16.0, 9.0)
    };
    let k = (art_area.w / aw).min(art_area.h / ah);
    let art = Rect::new(
        art_area.x + (art_area.w - aw * k) / 2.0,
        art_area.y + (art_area.h - ah * k) / 2.0,
        aw * k,
        ah * k,
    );
    // dragging the post up or down: it follows, then the next comes (or it settles back)
    let drag_y = s.hub.community.drag.map_or(0.0, |d| d.1);
    let shown = Rect::new(art.x, art.y + drag_y, art.w, art.h);
    let fade = 1.0 - (drag_y.abs() / 400.0).min(0.5);
    let start = f.here();
    f.put(
        Quad::rect(shown.x, shown.y + 10.0, shown.w, shown.h, t.shadow(0.14))
            .radius(10.0)
            .shadow(24.0),
    );
    let frame = current_frame(s, &p);
    let path = if p.frames > 1 {
        format!("/community/img/{}/frame/{frame}", p.id)
    } else {
        format!("/community/img/{}", p.id)
    };
    // (the next frames asked for ahead, so the loop runs smoothly)
    if p.frames > 1 {
        for n in 1..=3 {
            let _ = s.hub.net.pic(&format!(
                "/community/img/{}/frame/{}",
                p.id,
                (frame + n) % p.frames
            ));
        }
    }
    match s.hub.net.pic(&path).or_else(|| {
        if p.frames > 1 {
            s.hub.net.pic(&format!("/community/img/{}/frame/0", p.id))
        } else {
            None
        }
    }) {
        Some(pic) => f.picture(
            &format!("hub/post/{}/{frame}", p.id),
            pic.0,
            pic.1,
            &pic.2,
            shown,
        ),
        None => f.put(
            Quad::rect(
                shown.x,
                shown.y,
                shown.w,
                shown.h,
                crate::shell::header::mix(t.paper, t.ink, 0.05),
            )
            .radius(10.0),
        ),
    }
    f.describe_area(
        "hub/post/art",
        Role::Image,
        &format!("{} by {}", p.title, p.author.name),
        shown,
    );
    // the column of what you can do, on the post's right edge
    actions_column(f, shown, s, &p);
    if fade < 1.0 {
        f.fade_from(start, fade);
    }
    // dragging
    let res = f.interact(krayumi_ui::ui::id("hub/post/drag"), art);
    let ptr = f.pointer();
    if res.held && ptr.down {
        let d = s.hub.community.drag.get_or_insert((ptr.y, 0.0));
        d.1 = ptr.y - d.0;
    } else if let Some((_, dy)) = s.hub.community.drag.take() {
        if dy < -60.0 {
            step(s, 1, posts.len());
        } else if dy > 60.0 {
            step(s, -1, posts.len());
        }
    }
    // the player: one smooth line
    if p.frames > 1 {
        player(
            f,
            Rect::new(art.x, art.bottom() + 14.0, art.w.max(280.0), 30.0),
            s,
            &p,
        );
    }
    // the label
    let lr = if landscape || narrow {
        Rect::new(body.x, body.bottom() - label_h, body.w, label_h)
    } else {
        Rect::new(
            body.right() - label_w,
            body.y + 20.0,
            label_w,
            body.h - 20.0,
        )
    };
    label(f, lr, s, &p, landscape || narrow);
}

fn step(s: &mut State, by: i32, n: usize) {
    crate::shell::tour::did(s, "hub:next post");
    let c = &mut s.hub.community;
    let at = c.at as i32 + by;
    c.at = at.clamp(0, n as i32 - 1) as usize;
    c.play_from = 0.0;
    c.play_at = Some(Instant::now());
}

fn current_frame(s: &mut State, p: &Post) -> u32 {
    if p.frames <= 1 {
        return 0;
    }
    let c = &mut s.hub.community;
    let dur = p.frames as f32 / p.fps.max(1) as f32;
    let t = if c.paused {
        c.play_from
    } else {
        c.play_from
            + c.play_at
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f32()
    };
    ((t % dur) * p.fps.max(1) as f32) as u32 % p.frames
}

fn player(f: &mut Frame, r: Rect, s: &mut State, p: &Post) {
    let t = f.theme();
    let c = &mut s.hub.community;
    let dur = p.frames as f32 / p.fps.max(1) as f32;
    let now_t = if c.paused {
        c.play_from
    } else {
        c.play_from
            + c.play_at
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f32()
    };
    let at = now_t % dur;
    if !c.paused {
        f.again_at(Instant::now() + Duration::from_millis(16));
    }
    let pb = Rect::new(r.x, r.y, 30.0, 30.0);
    let paused = c.paused;
    let res = hit(
        f,
        "hub/post/play",
        pb,
        if paused { "Play" } else { "Pause" },
        Role::Button,
    );
    f.put(Quad::rect(pb.x, pb.y, pb.w, pb.h, t.ink).radius(15.0));
    f.icon(
        if paused { icons::PLAY } else { icons::PAUSE },
        pb.x + 9.0,
        pb.y + 9.0,
        12.0,
        t.on_ink,
    );
    if res.clicked {
        let c = &mut s.hub.community;
        if c.paused {
            c.play_at = Some(Instant::now());
            c.paused = false;
        } else {
            c.play_from = at;
            c.paused = true;
        }
    }
    let time = format!("0:{:04.1} / 0:{:04.1}", at, dur);
    let tl = f.lay_out(&time, &Style::body(12.0, kit::subtle()).weight(600), None);
    let line = Rect::new(
        pb.right() + 14.0,
        r.y + 13.0,
        r.w - 30.0 - 14.0 - tl.width - 14.0,
        4.0,
    );
    f.put(
        Quad::rect(
            line.x,
            line.y,
            line.w,
            line.h,
            crate::shell::header::mix(t.paper, t.ink, 0.15),
        )
        .radius(2.0),
    );
    let kx = line.w * (at / dur);
    f.put(Quad::rect(line.x, line.y, kx, line.h, t.ink).radius(2.0));
    f.put(Quad::rect(line.x + kx - 6.0, line.y - 4.0, 12.0, 12.0, t.ink).radius(6.0));
    f.put_text(&tl, line.right() + 14.0, r.y + (30.0 - tl.height) / 2.0);
}

fn actions_column(f: &mut Frame, art: Rect, s: &mut State, p: &Post) {
    let t = f.theme();
    let white = [1.0, 1.0, 1.0, 1.0];
    let shade = alpha(t.ink, 0.45);
    let pb_open = s.hub.community.playbook.target() > 0.5;
    let items: [(&str, &str, String, bool); 4] = [
        ("cheer", icons::CHEER, p.likes.to_string(), p.cheered),
        ("notes", icons::NOTE, p.notes.to_string(), false),
        ("save", icons::SAVE, p.saves.to_string(), p.saved),
        ("playbook", icons::PLAYBOOK, "Playbook".to_string(), pb_open),
    ];
    let size = if art.h < 300.0 { 20.0 } else { 26.0 };
    let step_h = size + 26.0;
    let total = step_h * items.len() as f32;
    let x = art.right() - 16.0 - 56.0;
    let mut y = art.y + (art.h - total) / 2.0;
    for (name, icon, count, on) in items {
        let r = Rect::new(x, y, 56.0, step_h);
        let label = match name {
            "cheer" => format!("Cheer ({count})"),
            "notes" => format!("Notes ({count})"),
            "save" => format!("Save ({count})"),
            _ => "Playbook".to_string(),
        };
        let res = hit(f, &format!("hub/post/{name}"), r, &label, Role::Button);
        let c = if on { [1.0, 0.54, 0.44, 1.0] } else { white };
        let ix = r.x + (56.0 - size) / 2.0;
        // (a soft shadow under the bare icons and words, so they read on any picture)
        f.icon_stroked(icon, ix + 0.5, y + 1.5, size, shade, 3.2);
        f.icon(icon, ix, y, size, c);
        let l = f.lay_out(&count, &Style::body(11.5, c).weight(700), None);
        let ls = f.lay_out(&count, &Style::body(11.5, shade).weight(700), None);
        f.put_text(&ls, r.x + (56.0 - l.width) / 2.0 + 0.5, y + size + 4.5);
        f.put_text(&l, r.x + (56.0 - l.width) / 2.0, y + size + 3.0);
        if res.clicked {
            match name {
                "cheer" => cheer(s, p),
                "save" => save(s, p),
                "notes" | "playbook" => {
                    if !pb_open {
                        crate::shell::tour::did(s, "hub:playbook");
                    }
                    let to = if pb_open { 0.0 } else { 1.0 };
                    s.hub.community.playbook.go(to, Instant::now());
                }
                _ => {}
            }
        }
        y += step_h;
    }
}

fn update_post(s: &mut State, id: &str, f: impl Fn(&mut Post)) {
    for feed in s.hub.community.feeds.iter_mut().flatten() {
        for p in feed.iter_mut().filter(|p| p.id == id) {
            f(p);
        }
    }
}

fn cheer(s: &mut State, p: &Post) {
    let on = !p.cheered;
    update_post(s, &p.id, |x| {
        x.cheered = on;
        x.likes = if on {
            x.likes + 1
        } else {
            x.likes.saturating_sub(1)
        };
    });
    s.hub.net.post(
        "community/cheer",
        "/api/app/community/cheer",
        json!({ "id": p.id }),
    );
}

fn save(s: &mut State, p: &Post) {
    let on = !p.saved;
    update_post(s, &p.id, |x| {
        x.saved = on;
        x.saves = if on {
            x.saves + 1
        } else {
            x.saves.saturating_sub(1)
        };
    });
    s.hub.net.post(
        "community/save",
        "/api/app/community/save",
        json!({ "id": p.id }),
    );
}

fn follow(s: &mut State, p: &Post) {
    let on = !p.following;
    let who = p.author.id.clone();
    for feed in s.hub.community.feeds.iter_mut().flatten() {
        for x in feed.iter_mut().filter(|x| x.author.id == who) {
            x.following = on;
        }
    }
    s.hub.community.feeds[1] = None;
    s.hub.net.post(
        "community/follow",
        "/api/app/follows",
        json!({ "name": p.author.name, "on": on }),
    );
}

fn label(f: &mut Frame, r: Rect, s: &mut State, p: &Post, row: bool) {
    let t = f.theme();
    let title = if p.title.is_empty() {
        "Untitled"
    } else {
        &p.title
    };
    let (x, mut y) = (r.x, r.y);
    let tl = f.lay_out(
        title,
        &Style::display(26.0, t.ink).weight(800),
        Some(if row { r.w * 0.35 } else { r.w }),
    );
    f.put_text(&tl, x, y);
    y += tl.height + 10.0;
    f.put(
        Quad::rect(
            x,
            y,
            34.0,
            34.0,
            crate::shell::header::mix(t.coral, t.paper, 0.5),
        )
        .radius(17.0),
    );
    let initial = p
        .author
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let il = f.lay_out(&initial, &Style::body(14.0, t.ink).weight(700), None);
    f.put_text(
        &il,
        x + (34.0 - il.width) / 2.0,
        y + (34.0 - il.height) / 2.0,
    );
    kit::put_line(f, &p.author.name, x + 44.0, y + 8.0, 14.0, t.ink, 700, None);
    let fw = kit::pill_width(f, if p.following { "Following" } else { "Follow" });
    let nw = f
        .lay_out(&p.author.name, &Style::body(14.0, t.ink).weight(700), None)
        .width;
    if kit::pill(
        f,
        "hub/post/follow",
        Rect::new(x + 44.0 + nw + 14.0, y, fw, 34.0),
        if p.following { "Following" } else { "Follow" },
        if p.following {
            Kind::Secondary
        } else {
            Kind::Primary
        },
        true,
    ) {
        follow(s, p);
    }
    let (cx, cy, cw) = if row {
        (r.x + r.w * 0.4, r.y + 4.0, r.w * 0.6)
    } else {
        (x, y + 52.0, r.w)
    };
    if !p.description.is_empty() {
        let dl = f.lay_out(
            &p.description,
            &Style::body(14.0, alpha(t.ink, 0.85)).weight(500),
            Some(cw),
        );
        f.put_text(&dl, cx, cy);
        let kind = match p.kind.as_str() {
            "animation" => format!("Animation · {} frames · {} fps", p.frames, p.fps),
            "video" => format!("Video · {} fps", p.fps),
            _ => "Picture".to_string(),
        };
        kit::put_line(
            f,
            &kind,
            cx,
            cy + dl.height + 8.0,
            12.0,
            kit::subtle(),
            500,
            None,
        );
    }
}

fn playbook(f: &mut Frame, r: Rect, s: &mut State, p: &Post) {
    let t = f.theme();
    let mut close = false;
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card));
    f.put(Quad::rect(r.x, r.y, 1.0, r.h, t.line));
    let x = r.x + 28.0;
    let w = r.w - 56.0;
    let l = f.lay_out("Playbook", &Style::display(22.0, t.ink).weight(800), None);
    f.put_text(&l, x, r.y + 24.0);
    let cb = Rect::new(r.right() - 28.0 - 36.0, r.y + 20.0, 36.0, 36.0);
    let res = hit(
        f,
        "hub/playbook/close",
        cb,
        "Close the Playbook",
        Role::Button,
    );
    f.put(
        Quad::rect(
            cb.x,
            cb.y,
            cb.w,
            cb.h,
            crate::shell::header::mix(t.card, t.ink, if res.hovered { 0.08 } else { 0.04 }),
        )
        .radius(11.0),
    );
    f.icon(icons::NEXT, cb.x + 9.0, cb.y + 9.0, 18.0, t.ink);
    close |= res.clicked;
    let view = Rect::new(r.x, r.y + 72.0, r.w, r.h - 72.0);
    let content_h = f.value("hub/playbook/h", view.h);
    let mut open_pack: Option<String> = None;
    scrolled(
        f,
        "hub/playbook/scroll",
        Rect::new(x, view.y, w, view.h),
        content_h,
        |f, y0| {
            let mut y = y0;
            // who made it
            f.put(
                Quad::rect(
                    x,
                    y,
                    52.0,
                    52.0,
                    crate::shell::header::mix(t.coral, t.paper, 0.5),
                )
                .radius(26.0),
            );
            kit::put_line(f, &p.author.name, x + 64.0, y + 6.0, 15.0, t.ink, 700, None);
            kit::put_line(
                f,
                "Made in Krayumi",
                x + 64.0,
                y + 28.0,
                12.5,
                kit::subtle(),
                500,
                None,
            );
            y += 76.0;
            // the palette
            if !p.palette.is_empty() {
                y += eyebrow(f, "Palette", x, y) + 10.0;
                let n = p.palette.len().min(8);
                let cols = n.min(5);
                let sw = (w - (cols - 1) as f32 * 8.0) / cols as f32;
                for (i, hex) in p.palette.iter().take(n).enumerate() {
                    let c = crate::shell::tools::parse_hex(hex).unwrap_or(t.paper);
                    let rx = x + (i % cols) as f32 * (sw + 8.0);
                    let ry = y + (i / cols) as f32 * 76.0;
                    f.put(
                        Quad::rect(rx, ry, sw, 48.0, c)
                            .radius(10.0)
                            .border(1.0, alpha(t.ink, 0.08)),
                    );
                    kit::put_line(f, hex, rx, ry + 54.0, 10.5, kit::subtle(), 500, None);
                }
                y += n.div_ceil(cols) as f32 * 76.0 + 8.0;
                let aw = kit::pill_width(f, "Add to my palettes") + 8.0;
                if kit::pill(
                    f,
                    "hub/playbook/palette",
                    Rect::new(x, y, aw, 34.0),
                    "Add to my palettes",
                    Kind::Secondary,
                    true,
                ) {
                    let colours: Vec<[u8; 3]> = p
                        .palette
                        .iter()
                        .filter_map(|h| crate::shell::tools::parse_hex(h))
                        .map(|c| {
                            [
                                (c[0] * 255.0).round() as u8,
                                (c[1] * 255.0).round() as u8,
                                (c[2] * 255.0).round() as u8,
                            ]
                        })
                        .collect();
                    let name = if p.title.is_empty() {
                        format!("{}'s palette", p.author.name)
                    } else {
                        p.title.clone()
                    };
                    crate::shell::palettes::add_from(s, &name, &colours);
                }
                y += 56.0;
            }
            // the brushes
            if !p.brushes.is_empty() {
                y += eyebrow(f, "Brushes", x, y) + 8.0;
                for (i, b) in p.brushes.iter().enumerate() {
                    f.put(Quad::rect(x, y, w, 1.0, t.line));
                    f.icon_stroked("M3 15 C 8 4, 15 20, 21 9", x, y + 10.0, 40.0, t.ink, 1.4);
                    kit::put_line(
                        f,
                        &b.name,
                        x + 52.0,
                        y + 10.0,
                        13.0,
                        t.ink,
                        600,
                        Some(w - 52.0 - GET_W - 8.0),
                    );
                    let from = match b.access.as_str() {
                        "community" => "From the Hub",
                        "own" => "Their own",
                        _ => "Krayumi",
                    };
                    kit::put_line(f, from, x + 52.0, y + 30.0, 11.5, kit::subtle(), 500, None);
                    if let Some(pack) = b
                        .pack
                        .as_ref()
                        .and_then(|v| v.get("id"))
                        .and_then(Value::as_str)
                        && kit::pill(
                            f,
                            &format!("hub/playbook/brush/{i}"),
                            Rect::new(x + w - GET_W, y + 10.0, GET_W, 32.0),
                            "See it",
                            Kind::Secondary,
                            true,
                        )
                    {
                        open_pack = Some(pack.to_string());
                    }
                    y += 54.0;
                }
                y += 16.0;
            }
            // support the artist
            if !p.author.support.is_empty() {
                y += eyebrow(f, &format!("Support {}", p.author.name), x, y) + 10.0;
                let mut sx = x;
                for (i, sl) in p.author.support.iter().enumerate() {
                    let lw = kit::pill_width(f, &sl.label);
                    if sx + lw > x + w {
                        sx = x;
                        y += 42.0;
                    }
                    if kit::pill(
                        f,
                        &format!("hub/playbook/support/{i}"),
                        Rect::new(sx, y, lw, 34.0),
                        &sl.label,
                        Kind::Secondary,
                        true,
                    ) {
                        crate::shell::account_ui::open_in_browser(&sl.url);
                    }
                    sx += lw + 8.0;
                }
                y += 44.0;
                kit::put_line(
                    f,
                    "Straight to the artist. Krayumi takes nothing.",
                    x,
                    y,
                    12.0,
                    kit::subtle(),
                    500,
                    Some(w),
                );
                y += 30.0;
            }
            f.set_value("hub/playbook/h", y - y0 + 20.0);
        },
    );
    if let Some(id) = open_pack {
        s.hub.go(Page::Pack(PackRef {
            from: From::Community,
            source: Source::Hub { brushes: true, id },
        }));
    }
    if close {
        s.hub.community.playbook.go(0.0, Instant::now());
    }
}

// ── the monthly challenge (S17-T10) ───────────────────────────────────────────────────

/// "until 31 December", from the month's end (the next one's first moment, UTC).
fn until(end_ms: u64) -> String {
    const M: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    // (days since 1970 to a date: Howard Hinnant's civil_from_days)
    let z = (end_ms.saturating_sub(1) / 86_400_000) as i64 + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 2 } else { mp - 10 };
    format!("until {d} {}", M[m as usize % 12])
}

fn challenge_tab(f: &mut Frame, body: Rect, s: &mut State) {
    let t = f.theme();
    let failed =
        s.hub.community.challenge == Some(Default::default()) && !s.hub.community.note.is_empty();
    if s.hub.community.challenge.is_none() || failed || !s.account.linked {
        let busy = s.hub.net.busy("community/challenge");
        let note = s.hub.community.note.clone();
        if widgets::waiting(
            f,
            "hub/community/challenge-wait",
            body.x,
            body.y,
            body.w,
            s,
            busy,
            &note,
        ) {
            s.hub.community.note.clear();
            s.hub.community.challenge = None;
        }
        return;
    }
    let Some(now) = s.hub.community.challenge.clone() else {
        return;
    };
    let w = body.w.min(860.0);
    let mut y = body.y;
    let mut see: Option<String> = None;
    let mut enter = false;
    if let Some(c) = &now.challenge {
        // (measured first: the card is as tall as its words)
        let head = f.lay_out(
            &c.title,
            &Style::display(30.0, t.ink).weight(800),
            Some(w - 64.0),
        );
        let brief = f.lay_out(
            &c.brief,
            &Style::body(15.0, t.ink).weight(500),
            Some((w - 64.0).min(620.0)),
        );
        let how = if now.mine.is_some() {
            "You're in. Another drawing you enter takes its place, until the month ends."
        } else if let Some(why) = &now.cant_enter {
            why.as_str()
        } else {
            "Draw it, then enter it as you post it: the checks tell you what to look at."
        };
        let how = f.lay_out(
            how,
            &Style::body(13.5, kit::subtle()).weight(500),
            Some(w - 64.0),
        );
        let bh = if c.brief.is_empty() {
            0.0
        } else {
            brief.height + 14.0
        };
        let h = 30.0 + 18.0 + head.height + 12.0 + bh + how.height + 20.0 + 44.0 + 30.0;
        let r = Rect::new(body.x, y, w, h);
        super::card(f, r);
        f.name_rect("hub/community/challenge", r);
        let x = r.x + 32.0;
        let mut cy = r.y + 30.0;
        let n = c.entries;
        super::eyebrow(
            f,
            &format!(
                "This month · {} · {n} {} so far",
                until(c.end),
                if n == 1 { "entry" } else { "entries" }
            ),
            x,
            cy,
        );
        cy += 18.0 + 4.0;
        f.put_text(&head, x, cy);
        cy += head.height + 8.0;
        if !c.brief.is_empty() {
            f.put_text(&brief, x, cy);
            cy += bh;
        }
        f.put_text(&how, x, cy);
        cy += how.height + 20.0;
        let mut bx = x;
        if now.cant_enter.is_none() {
            let words = if now.mine.is_some() {
                "Enter another"
            } else {
                "Enter a drawing"
            };
            let bw = kit::pill_width(f, words) + 12.0;
            if kit::pill(
                f,
                "hub/community/enter",
                Rect::new(bx, cy, bw, 44.0),
                words,
                Kind::Primary,
                true,
            ) {
                enter = true;
            }
            bx += bw + 10.0;
        }
        let bw = kit::pill_width(f, "See the entries") + 12.0;
        if kit::pill(
            f,
            "hub/community/entries",
            Rect::new(bx, cy, bw, 44.0),
            "See the entries",
            Kind::Secondary,
            true,
        ) {
            see = Some(format!("/challenges/{}", c.month));
        }
        y = r.bottom() + 36.0;
    } else {
        kit::put_line(
            f,
            "No challenge this month. The next theme shows here on the first.",
            body.x,
            y,
            15.0,
            kit::subtle(),
            500,
            Some(w),
        );
        y += 48.0;
    }
    // last time's featured drawings
    if let Some(last) = now.last.as_ref().filter(|l| !l.picks.is_empty()) {
        kit::put_line(
            f,
            &format!("Featured last time: {}", last.title),
            body.x,
            y,
            17.0,
            t.ink,
            700,
            Some(w),
        );
        y += 34.0;
        let gap = 18.0;
        let n = last.picks.len().min(4);
        let cw = (w - gap * 3.0) / 4.0;
        for (i, p) in last.picks.iter().take(n).enumerate() {
            let r = Rect::new(body.x + i as f32 * (cw + gap), y, cw, cw * 0.75);
            let res = hit(
                f,
                &format!("hub/community/pick/{i}"),
                r,
                &format!("{} by {}", p.title, p.by),
                Role::Button,
            );
            f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(14.0));
            if let Some(pic) = s.hub.net.pic(&format!("/community/img/{}", p.id)) {
                let k = (r.w / pic.0 as f32).min(r.h / pic.1 as f32);
                let (dw, dh) = (pic.0 as f32 * k, pic.1 as f32 * k);
                let at = Rect::new(r.x + (r.w - dw) / 2.0, r.y + (r.h - dh) / 2.0, dw, dh);
                f.picture(
                    &format!("hub/community/pick-pic/{}", p.id),
                    pic.0,
                    pic.1,
                    &pic.2,
                    at,
                );
            }
            kit::put_line(
                f,
                &format!("{} · {}", p.title, p.by),
                r.x,
                r.bottom() + 8.0,
                12.5,
                kit::subtle(),
                500,
                Some(cw),
            );
            if res.clicked {
                see = Some(format!("/community/p/{}", p.id));
            }
        }
    }
    if enter {
        s.post.enter = true;
        crate::shell::hub::post::open(s);
    }
    if let Some(path) = see {
        crate::shell::account_ui::open_in_browser(&format!("{}{path}", crate::community::site()));
    }
}

// ── the Hub ───────────────────────────────────────────────────────────────────────────

fn hub_tab(f: &mut Frame, body: Rect, s: &mut State) {
    let t = f.theme();
    let words: Vec<&str> = HUB_FILTERS.iter().map(|k| k.0).collect();
    let mut kind = s.hub.community.hub_kind;
    let ch = widgets::chips(
        f,
        "hub/hubtab/kind",
        body.x,
        body.y,
        body.w,
        &words,
        &mut kind,
    );
    s.hub.community.hub_kind = kind;
    let line = "Get puts it straight into your library. If its maker takes it down, it leaves your library too.";
    let mut y = body.y + ch + 14.0;
    kit::put_line(f, line, body.x, y, 13.0, kit::subtle(), 500, Some(body.w));
    y += 36.0;
    let failed = s.hub.community.hub.as_ref().is_some_and(|h| h.is_empty())
        && !s.hub.community.note.is_empty();
    if s.hub.community.hub.is_none() || failed || !s.account.linked {
        let busy = s.hub.net.busy("community/hub");
        let note = s.hub.community.note.clone();
        if widgets::waiting(
            f,
            "hub/community/hub-wait",
            body.x,
            y,
            body.w,
            s,
            busy,
            &note,
        ) {
            s.hub.community.note.clear();
            s.hub.community.hub = None;
        }
        return;
    }
    let Some(items) = s.hub.community.hub.clone() else {
        return;
    };
    let fd = s.hub.community.finder.clone();
    let items: Vec<HubItem> = items
        .into_iter()
        .filter(|i| !(fd.hide_got && i.got))
        .collect();
    if items.is_empty() {
        kit::put_line(
            f,
            "Nothing here matches.",
            body.x,
            y,
            14.0,
            kit::subtle(),
            500,
            None,
        );
        return;
    }
    let cols = widgets::columns(body.w);
    let gap = 28.0;
    let cw = (body.w - (cols - 1) as f32 * gap) / cols as f32;
    let chh = 150.0 + 12.0 + 40.0;
    let view = Rect::new(body.x, y, body.w, (body.bottom() - y).max(0.0));
    let mut open: Option<HubItem> = None;
    let mut toggle: Option<HubItem> = None;
    scrolled(
        f,
        "hub/hubtab/scroll",
        view,
        items.len().div_ceil(cols) as f32 * (chh + 32.0),
        |f, y0| {
            for (i, it) in items.iter().enumerate() {
                let r = Rect::new(
                    body.x + (i % cols) as f32 * (cw + gap),
                    y0 + (i / cols) as f32 * (chh + 32.0),
                    cw,
                    chh,
                );
                let pv = Rect::new(r.x, r.y, r.w, 150.0);
                let cover = if it.source == "hub" {
                    s.hub.net.pic(&format!("/api/app/hub/thumb/{}", it.id))
                } else {
                    None
                };
                widgets::preview(
                    f,
                    &format!("hub/hubtab/{}", it.id),
                    pv,
                    &it.kind,
                    cover.as_ref(),
                    &[],
                );
                if hit(
                    f,
                    &format!("hub/hubtab/open/{}", it.id),
                    pv,
                    &format!("Open {}", it.name),
                    Role::Button,
                )
                .clicked
                {
                    open = Some(it.clone());
                }
                let nl = f.lay_out(
                    &it.name,
                    &Style::body(14.0, t.ink).weight(600),
                    Some(r.w - GET_W - 12.0),
                );
                f.put_text(&nl, r.x, pv.bottom() + 12.0);
                kit::put_line(
                    f,
                    &format!("{} · by {}", widgets::kind_word(&it.kind), it.by),
                    r.x,
                    pv.bottom() + 14.0 + nl.height,
                    12.0,
                    kit::subtle(),
                    500,
                    Some(r.w - GET_W - 12.0),
                );
                if widgets::get_button(
                    f,
                    &format!("hub/hubtab/get/{}", it.id),
                    Rect::new(r.right() - GET_W, pv.bottom() + 12.0, GET_W, 36.0),
                    it.got,
                    true,
                ) {
                    toggle = Some(it.clone());
                }
            }
        },
    );
    if let Some(it) = toggle {
        if let Some(list) = s.hub.community.hub.as_mut()
            && let Some(x) = list.iter_mut().find(|x| x.id == it.id)
        {
            x.got = !it.got;
        }
        let item = super::library::Item {
            id: it.id.clone(),
            name: it.name.clone(),
            kind: it.kind.clone(),
            count: it.items,
            origin: if it.source == "brushes" {
                super::library::Origin::Brushes
            } else {
                super::library::Origin::Hub
            },
            by: it.by.clone(),
            by_id: String::new(),
        };
        super::library::set_kept(s, &item, !it.got);
    }
    if let Some(it) = open {
        s.hub.go(Page::Pack(PackRef {
            from: From::Community,
            source: Source::Hub {
                brushes: it.source == "brushes",
                id: it.id,
            },
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::until;

    #[test]
    fn a_months_last_day_is_named() {
        // (each month's end, UTC: the next one's first moment)
        for (end, said) in [
            (1_798_761_600_000, "until 31 December"), // 2027-01-01
            (1_803_859_200_000, "until 28 February"), // 2027-03-01
            (1_835_481_600_000, "until 29 February"), // 2028-03-01
            (1_806_537_600_000, "until 31 March"),    // 2027-04-01
        ] {
            assert_eq!(until(end), said);
        }
    }
}
