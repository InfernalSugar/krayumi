//! The start page as a hub: everything outside the canvas in one place (the "9A" design).
//!
//! A side menu on the left (Home, Projects, Practice, Resources, My Library, Learn, Progress,
//! Community; Settings and the profile at its foot) and the page it picks on the right, with
//! the bell in the top right corner of every page. On a narrow window the menu becomes a bar
//! at the bottom (Home, Projects, Library, Community, More).
//!
//! Lots of room on purpose: each page shows a few things well, and the rest is one click
//! away. Everything that moves (the bell's panel, the Playbook, a page coming in) eases over
//! about half a second, and doesn't move at all with Settings › Reduce motion.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::state::State;

pub mod bell;
pub mod community;
pub mod home_page;
pub mod icons;
pub mod library;
pub mod net;
pub mod pack;
pub mod pages;
pub mod post;
pub mod rail;
pub mod resources;
pub mod widgets;

/// The side menu's width, and below what window width it becomes a bottom bar.
pub const RAIL_W: f32 = 240.0;
pub const NARROW: f32 = 760.0;
pub const BOTTOM_BAR_H: f32 = 68.0;

/// A page of the hub.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Home,
    Projects,
    Practice,
    Resources,
    Library,
    Learn,
    Progress,
    Community,
    /// one pack's own page: what's in it, who made it (from Resources, My Library or the Hub)
    Pack(pack::PackRef),
}

impl Page {
    /// The menu's pages, in its order, with their names.
    pub const MENU: [(&'static str, &'static str); 8] = [
        ("home", "Home"),
        ("projects", "Projects"),
        ("practice", "Practice"),
        ("resources", "Resources"),
        ("library", "My Library"),
        ("learn", "Learn"),
        ("progress", "Progress"),
        ("community", "Community"),
    ];

    pub fn key(&self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::Projects => "projects",
            Page::Practice => "practice",
            Page::Resources => "resources",
            Page::Library => "library",
            Page::Learn => "learn",
            Page::Progress => "progress",
            Page::Community => "community",
            Page::Pack(_) => "pack",
        }
    }

    pub fn from_key(k: &str) -> Option<Page> {
        Some(match k {
            "home" => Page::Home,
            "projects" => Page::Projects,
            "practice" => Page::Practice,
            "resources" => Page::Resources,
            "library" => Page::Library,
            "learn" => Page::Learn,
            "progress" => Page::Progress,
            "community" => Page::Community,
            _ => return None,
        })
    }

    /// The menu entry it lights up (a pack's page: where it was opened from).
    pub fn menu_key(&self) -> &'static str {
        match self {
            Page::Pack(p) => p.from.key(),
            p => p.key(),
        }
    }
}

/// Something that moves from one value to another, eased (or at once, with reduce motion).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ease {
    from: f32,
    to: f32,
    at: Option<Instant>,
    ms: f32,
}

impl Default for Ease {
    fn default() -> Self {
        Ease::at_rest(0.0)
    }
}

impl Ease {
    pub fn at_rest(v: f32) -> Ease {
        Ease {
            from: v,
            to: v,
            at: None,
            ms: 520.0,
        }
    }

    pub fn with_ms(mut self, ms: f32) -> Ease {
        self.ms = ms;
        self
    }

    /// Heads for `to` from wherever it is now.
    pub fn go(&mut self, to: f32, now: Instant) {
        if (to - self.to).abs() < f32::EPSILON {
            return;
        }
        self.from = self.value(now, false);
        self.to = to;
        self.at = Some(now);
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// Where it is (`still`: reduce motion, so it's already there).
    pub fn value(&self, now: Instant, still: bool) -> f32 {
        let Some(at) = self.at else {
            return self.to;
        };
        if still {
            return self.to;
        }
        let k =
            (now.saturating_duration_since(at).as_secs_f32() * 1000.0 / self.ms).clamp(0.0, 1.0);
        // ease in and out (cubic): soft at both ends
        let e = if k < 0.5 {
            4.0 * k * k * k
        } else {
            1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
        };
        self.from + (self.to - self.from) * e
    }

    /// Still moving: the frame asks to be drawn again.
    pub fn moving(&self, now: Instant) -> bool {
        self.at.is_some_and(|at| {
            now.saturating_duration_since(at) < Duration::from_millis(self.ms as u64)
        })
    }
}

/// The hub's state (in [`State::hub`]).
#[derive(Debug, Clone, Default)]
pub struct HubUi {
    pub page: Page,
    /// the page before, coming in: how far in (0 → 1)
    pub enter: Ease,
    /// the narrow layout's "More" menu is open
    pub more_open: bool,
    /// the page last told to Help's practice tasks
    told: String,
    /// Post your work: the picker is open; a project opened to be posted
    pub post_open: bool,
    pub post_after_open: Option<std::path::PathBuf>,
    /// the picker's tab (your projects, your packs), and what the last share said
    pub post_tab: usize,
    pub share_note: String,
    pub share_name: String,
    pub bell: bell::Bell,
    pub net: net::Net,
    pub resources: resources::ResourcesUi,
    pub library: library::LibraryUi,
    pub pack: pack::PackUi,
    pub community: community::CommunityUi,
}

impl HubUi {
    /// The first page shown (the app just opened): it eases in as any page does. (Never
    /// sent anywhere yet, its fade stood at nothing, so the first page showed empty until
    /// another was picked.)
    pub fn first_in(&mut self, now: Instant) {
        if self.enter.target() < 1.0 && !self.enter.moving(now) {
            self.enter = Ease::at_rest(0.0).with_ms(320.0);
            self.enter.go(1.0, now);
        }
    }

    /// Goes to a page (it eases in).
    pub fn go(&mut self, page: Page) {
        if self.page == page {
            return;
        }
        self.page = page;
        self.more_open = false;
        self.enter = Ease::at_rest(0.0).with_ms(320.0);
        self.enter.go(1.0, Instant::now());
    }
}

/// Settings › Reduce motion: nothing eases.
pub fn still(s: &State) -> bool {
    s.settings.reduce_motion
}

/// Draws the hub in `win` (the start page's place).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    s.home.poll();
    crate::shell::gallery::poll(s);
    net::poll(f, s);
    // (answers to Gets and removals, whichever page sent them)
    resources::take(s);
    library::take(s);
    post::take(s);
    crate::shell::home::keys(f, s);
    let narrow = win.w < NARROW;
    let t = f.theme();
    f.put(Quad::rect(win.x, win.y, win.w, win.h, t.paper));
    let content = if narrow {
        Rect::new(win.x, win.y, win.w, win.h - BOTTOM_BAR_H)
    } else {
        rail::side(f, Rect::new(win.x, win.y, RAIL_W, win.h), s);
        Rect::new(win.x + RAIL_W, win.y, win.w - RAIL_W, win.h)
    };
    // (Help's practice tasks: the page opened)
    let key = s.hub.page.key().to_string();
    if s.hub.told != key {
        s.hub.told = key.clone();
        crate::shell::tour::did(s, format!("hub:{key}"));
    }
    // the page comes in: a short fade and a small rise
    let now = Instant::now();
    s.hub.first_in(now);
    let k = s.hub.enter.value(now, still(s));
    if s.hub.enter.moving(now) && !still(s) {
        f.again_at(now + Duration::from_millis(16));
    }
    let start = f.here();
    let rise = (1.0 - k) * 10.0;
    let area = Rect::new(content.x, content.y + rise, content.w, content.h);
    match s.hub.page.clone() {
        Page::Home => home_page::build(f, area, s),
        Page::Projects => pages::projects(f, area, s),
        Page::Practice => pages::practice(f, area, s),
        Page::Learn => pages::learn(f, area, s),
        Page::Progress => pages::progress(f, area, s),
        Page::Resources => resources::build(f, area, s),
        Page::Library => library::build(f, area, s),
        Page::Community => community::build(f, area, s),
        Page::Pack(p) => pack::build(f, area, s, &p),
    }
    if k < 1.0 {
        f.fade_from(start, k);
    }
    if narrow {
        rail::bottom(
            f,
            Rect::new(win.x, win.bottom() - BOTTOM_BAR_H, win.w, BOTTOM_BAR_H),
            s,
        );
    }
    // the bell's panel, over everything (it slides in from the right)
    bell::panel(f, win, s);
    post::window(f, win, s);
}

/// The top of a page: its title (and a line under it) on the left, the bell on the right;
/// `actions` are drawn by the page just left of the bell. Returns (the row's rect, the x the
/// actions must end before).
pub fn page_head(f: &mut Frame, r: Rect, title: &str, sub: &str, s: &mut State) -> (Rect, f32) {
    let t = f.theme();
    let l = f.lay_out(
        title,
        &Style::display(34.0, t.ink).weight(800),
        Some(r.w - 120.0),
    );
    f.put_text(&l, r.x, r.y);
    f.describe_area(
        &format!("hub/title/{title}"),
        Role::Heading,
        title,
        Rect::new(r.x, r.y, l.width, l.height),
    );
    let mut h = l.height;
    if !sub.is_empty() {
        let sl = f.lay_out(
            sub,
            &Style::body(15.0, crate::shell::kit::subtle()).weight(500),
            Some(r.w - 240.0),
        );
        f.put_text(&sl, r.x, r.y + h + 6.0);
        h += 6.0 + sl.height;
    }
    let row = Rect::new(r.x, r.y, r.w, h.max(44.0));
    let bell = Rect::new(
        r.right() - 44.0,
        r.y + (row.h - 44.0).max(0.0) / 2.0,
        44.0,
        44.0,
    );
    bell::button(f, bell, s);
    (row, bell.x - 10.0)
}

/// The room a page keeps round its content (smaller on a narrow window).
pub fn margins(area: Rect) -> Rect {
    if area.w < NARROW {
        area.inset(16.0)
    } else if area.w < 1100.0 {
        Rect::new(area.x + 40.0, area.y + 32.0, area.w - 80.0, area.h - 64.0)
    } else {
        Rect::new(area.x + 64.0, area.y + 44.0, area.w - 128.0, area.h - 88.0)
    }
}

/// A white card with the hub's soft edge.
pub fn card(f: &mut Frame, r: Rect) {
    let t = f.theme();
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, t.card)
            .radius(20.0)
            .border(1.0, krayumi_ui::theme::alpha(t.ink, 0.06)),
    );
}

/// A small label in capitals over a card's title.
pub fn eyebrow(f: &mut Frame, text: &str, x: f32, y: f32) -> f32 {
    let l = f.lay_out(
        &text.to_uppercase(),
        &Style::body(11.0, crate::shell::kit::subtle()).weight(700),
        None,
    );
    f.put_text(&l, x, y);
    l.height
}

/// A thin progress bar.
pub fn bar(f: &mut Frame, r: Rect, k: f32, fill: [f32; 4]) {
    let t = f.theme();
    f.put(
        Quad::rect(
            r.x,
            r.y,
            r.w,
            r.h,
            crate::shell::header::mix(t.paper, t.ink, 0.06),
        )
        .radius(r.h / 2.0),
    );
    let w = (r.w * k.clamp(0.0, 1.0)).max(if k > 0.0 { r.h } else { 0.0 });
    if w > 0.0 {
        f.put(Quad::rect(r.x, r.y, w, r.h, fill).radius(r.h / 2.0));
    }
}

/// A clickable area (the whole of it); its response.
pub fn hit(
    f: &mut Frame,
    name: &str,
    r: Rect,
    label: &str,
    role: Role,
) -> krayumi_ui::ui::Response {
    let res = f.interact(id(name), r);
    f.describe(name, role, label);
    res
}

#[cfg(test)]
mod first_launch_tests {
    use super::*;

    /// The user's report (beta.4): the app's first launch showed Home empty until another
    /// page was picked and Home picked again.
    #[test]
    fn the_first_page_fades_in_on_its_own() {
        let mut hub = HubUi::default();
        let t0 = Instant::now();
        hub.first_in(t0);
        assert!(hub.enter.moving(t0), "it eases in");
        let later = t0 + Duration::from_millis(400);
        assert!(
            (hub.enter.value(later, false) - 1.0).abs() < 1e-4,
            "fully shown after a moment"
        );
        assert_eq!(
            hub.enter.value(t0, true),
            1.0,
            "Reduce motion: shown at once"
        );
        // (and later passes leave it be)
        hub.first_in(later);
        assert_eq!(hub.enter.value(later, false), 1.0);
    }
}
