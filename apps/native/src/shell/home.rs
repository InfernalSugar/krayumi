//! The start page: what the app opens on (never a demo project). New (the current app's
//! templates, Custom, Live collaboration), unsaved work found (every recovery copy: Recover or
//! Discard), Recent (thumbnails, size, layers, when; moved or deleted ones say so; × takes
//! one off the list), Open…, Settings. The header's mark brings it back from the studio
//! (the project stays open behind it).
//!
//! The design has no start page; this one is made in its language (white 28 px cards on
//! the paper, the coral main action), laid out as the current app's home.

use std::path::PathBuf;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::drawtime;
use crate::shell::engine::files::{self, listing, recent, recovery};
use crate::shell::kit::well as well_fill;
use crate::shell::kit::{self, subtle};
use crate::state::{Action, State};

/// A new project's template (the current app's, `lib/project.ts` `TEMPLATES`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Template {
    pub name: &'static str,
    pub note: &'static str,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// a greyscale project (a value study: paint the values, then colour them)
    pub grey: bool,
}

pub const TEMPLATES: [Template; 7] = [
    Template {
        name: "HD video",
        note: "1920 × 1080 · 24 fps",
        width: 1920,
        height: 1080,
        fps: 24,
        grey: false,
    },
    Template {
        name: "4K video",
        note: "3840 × 2160 · 24 fps",
        width: 3840,
        height: 2160,
        fps: 24,
        grey: false,
    },
    Template {
        name: "Square",
        note: "1080 × 1080 · 12 fps",
        width: 1080,
        height: 1080,
        fps: 12,
        grey: false,
    },
    Template {
        name: "Vertical",
        note: "1080 × 1920 · 24 fps, for phones",
        width: 1080,
        height: 1920,
        fps: 24,
        grey: false,
    },
    Template {
        name: "Storyboard",
        note: "1280 × 720 · 12 fps",
        width: 1280,
        height: 720,
        fps: 12,
        grey: false,
    },
    Template {
        name: "Illustration",
        note: "A4 at 300 dpi · 2480 × 3508",
        width: 2480,
        height: 3508,
        fps: 24,
        grey: false,
    },
    Template {
        name: "Value study",
        note: "1600 × 1200 · greyscale",
        width: 1600,
        height: 1200,
        fps: 12,
        grey: true,
    },
];

/// The templates that are for animation and video ([`TEMPLATES`]' first five: HD, 4K,
/// Square, Vertical, Storyboard); the rest are drawings (#1143).
pub const VIDEO_TEMPLATES: usize = 5;

/// New › Drawing's high-resolution canvases (#1143: print and screen quality, no frame
/// rate), after [`TEMPLATES`]' drawing ones (Illustration, Value study).
pub const DRAWING_TEMPLATES: [Template; 7] = [
    Template {
        name: "Square",
        note: "4096 × 4096",
        width: 4096,
        height: 4096,
        fps: 24,
        grey: false,
    },
    Template {
        name: "Screen 4K",
        note: "3840 × 2160",
        width: 3840,
        height: 2160,
        fps: 24,
        grey: false,
    },
    Template {
        name: "Screen 5K",
        note: "5120 × 2880",
        width: 5120,
        height: 2880,
        fps: 24,
        grey: false,
    },
    Template {
        name: "A4 at 600 dpi",
        note: "4961 × 7016",
        width: 4961,
        height: 7016,
        fps: 24,
        grey: false,
    },
    Template {
        name: "A3 at 300 dpi",
        note: "3508 × 4961",
        width: 3508,
        height: 4961,
        fps: 24,
        grey: false,
    },
    Template {
        name: "Comic page",
        note: "6625 × 10175 · 600 dpi",
        width: 6625,
        height: 10175,
        fps: 24,
        grey: false,
    },
    Template {
        name: "Photo",
        note: "6000 × 4000",
        width: 6000,
        height: 4000,
        fps: 24,
        grey: false,
    },
];

/// How many layers a canvas `w` × `h` can have on this computer (as Procreate shows it).
pub fn layers_allowed(w: u32, h: u32) -> usize {
    static BUDGET: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let budget = *BUDGET.get_or_init(crate::sysmem::layer_budget);
    brush::layer_cap_for(w, h, budget)
}

impl Template {
    /// The action that makes it as a drawing (New › Drawing): it opens in the Draw
    /// workspace, with no timeline (#1143).
    pub fn drawing_action(&self) -> Action {
        match self.action() {
            Action::File(a) => Action::File(format!("{a} draw")),
            a => a,
        }
    }

    /// The action that makes it.
    pub fn action(&self) -> Action {
        new_action_in(self.width, self.height, self.fps, false, false, self.grey)
    }
}

/// The action for a new project `w` × `h` at `fps`.
pub fn new_action(w: u32, h: u32, fps: u32) -> Action {
    new_action_in(w, h, fps, false, false, false)
}

/// [`new_action`] with its colours: Display P3, 16 bits a channel, greyscale (S14-T19).
pub fn new_action_in(w: u32, h: u32, fps: u32, p3: bool, deep: bool, grey: bool) -> Action {
    let p3 = if p3 { " p3" } else { "" };
    let deep = if deep { " 16" } else { "" };
    let grey = if grey { " grey" } else { "" };
    Action::File(format!("{}{w}x{h}@{fps}{p3}{deep}{grey}", files::NEW_SIZED))
}

/// What the start page lists, read off the window's thread.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HomeData {
    pub recent: Vec<listing::Listed>,
    pub recovery: Vec<listing::Listed>,
}

impl HomeData {
    /// Everything the start page lists (each file's manifest and thumbnail only), from the
    /// recent list's file and the recovery folder.
    pub fn read(recent_file: &std::path::Path, recovery_dir: &std::path::Path) -> HomeData {
        HomeData {
            recent: recent::load_all_from(recent_file)
                .into_iter()
                .map(|p| {
                    let name = listing::stem(&p);
                    listing::peek(&p, name)
                })
                .collect(),
            recovery: recovery::list_in(recovery_dir),
        }
    }
}

/// The start page's state (in [`State::home`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HomeUi {
    pub shown: bool,
    /// shown from the studio (a project is open behind it: "Back" goes to it)
    pub from_studio: bool,
    /// the studio's view is to be fitted to its card again (the start page put away)
    pub fit_view: bool,
    pub data: Option<HomeData>,
    loading: Option<listing::Pending<HomeData>>,
    /// where the Recent tiles were drawn (for checks)
    pub tiles: Vec<(PathBuf, Rect)>,
    /// the drawing open behind the page, never saved: first in Recent (its picture made by
    /// the engine once the page shows, #1108)
    pub current: Option<listing::Thumb>,
    /// the engine is to make [`HomeUi::current`]'s picture
    pub current_due: bool,
}

impl HomeUi {
    pub fn show(&mut self) {
        self.shown = true;
        self.reload();
    }

    /// From the studio (the header's mark).
    pub fn show_from_studio(&mut self) {
        self.show();
        self.from_studio = true;
        self.current = None;
        self.current_due = true;
    }

    pub fn hide(&mut self) {
        if self.shown {
            self.fit_view = true;
        }
        self.shown = false;
        self.from_studio = false;
    }

    /// Reads the lists again (off the thread), when it's showing.
    pub fn reload(&mut self) {
        if self.shown {
            let (f, d) = (recent::file(), recovery::dir());
            self.loading = Some(listing::Pending::start(move || HomeData::read(&f, &d)));
        }
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Takes the lists once read; whether they came.
    pub fn poll(&mut self) -> bool {
        match self.loading.as_ref().and_then(|p| p.take()) {
            Some(d) => {
                self.data = Some(d);
                self.loading = None;
                true
            }
            None => false,
        }
    }

    /// Waits for the lists (screenshots, checks).
    pub fn wait(&mut self) {
        if let Some(p) = self.loading.take() {
            self.data = Some(p.wait());
        }
    }
}

const MAX_W: f32 = 1160.0;
const PAD: f32 = 28.0;
/// a template's tile, a recent project's tile
const TILE_H: f32 = 148.0;

/// New's tiles: the templates, Custom, Live collaboration and Sketchbook.
fn new_count() -> usize {
    TEMPLATES.len() + 3
}

/// New's tiles a row, and how wide each is, in `inner` (all in a row when they fit, else
/// half a row, three, two, one).
fn new_grid(inner: f32) -> (usize, f32) {
    let n = new_count();
    for cols in [n, n.div_ceil(2), 3, 2, 1] {
        let w = (inner - (cols - 1) as f32 * 12.0) / cols as f32;
        if w >= 128.0 || cols == 1 {
            return (cols, w);
        }
    }
    (1, inner)
}
const RECENT: (f32, f32) = (206.0, 180.0);

/// The start page, filling `win` (when it shows).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    s.home.poll();
    crate::shell::gallery::poll(s);
    keys(f, s);
    let x0 = win.x + ((win.w - MAX_W) / 2.0).max(16.0);
    let w = (win.w - 32.0).min(MAX_W);
    let top = header(f, Rect::new(x0, win.y + 16.0, w, 56.0), s);
    let y = top.bottom() + 16.0;
    cards(
        f,
        Rect::new(x0, y, w, (win.bottom() - y).max(0.0)),
        win,
        s,
        false,
    );
}

/// The start page's keys: New, Open, Quit, Settings (the hub's too).
pub fn keys(f: &mut Frame, s: &mut State) {
    if !f.typing() {
        if f.take_key("n", true) {
            s.dialogs.new_project.show(&s.settings);
        }
        if f.take_key("o", true) {
            s.actions.push(Action::File(files::OPEN.into()));
        }
        if f.take_key("q", true) {
            s.actions.push(Action::File(files::QUIT.into()));
        }
        if f.take_key("comma", true) {
            s.dialogs.settings.open = true;
        }
    }
}

/// The old start page's top: the mark and the name; About, Settings, Open…, the bug. Its rect.
fn header(f: &mut Frame, top: Rect, s: &mut State) -> Rect {
    let t = f.theme();
    let cy = top.y + top.h / 2.0;
    f.put(Quad::rect(top.x, cy - 22.0, 44.0, 44.0, t.coral).radius(14.0));
    f.icon(
        crate::shell::header::PENCIL,
        top.x + 12.0,
        cy - 10.0,
        20.0,
        t.on_coral,
    );
    let name = f.lay_out("Krayumi", &Style::display(24.0, t.ink).weight(800), None);
    f.put_text(&name, top.x + 56.0, cy - name.height / 2.0);
    // the bug in the corner (Report a bug), as in the studio's header
    let mut x = top.right() - 44.0;
    crate::shell::bug_ui::button(f, Rect::new(x, cy - 22.0, 44.0, 44.0), s);
    x -= 8.0;
    let open_w = kit::pill_width(f, "Open…");
    x -= open_w;
    if kit::pill(
        f,
        "home/open",
        Rect::new(x, cy - 22.0, open_w, 44.0),
        "Open…",
        Kind::Primary,
        true,
    ) {
        s.actions.push(Action::File(files::OPEN.into()));
    }
    // signing in, where anyone looks for it (linking lives in Settings › Account too)
    let who = if s.account.linked {
        "My profile"
    } else if s.account.busy {
        "Signing in…"
    } else {
        "Sign in"
    };
    let who_w = kit::pill_width(f, who);
    x -= who_w + 8.0;
    if kit::pill(
        f,
        "home/sign-in",
        Rect::new(x, cy - 22.0, who_w, 44.0),
        who,
        if s.account.linked {
            Kind::Ghost
        } else {
            Kind::Secondary
        },
        !s.account.busy,
    ) {
        crate::shell::account_ui::sign_in(s);
    }
    f.describe(
        "home/sign-in",
        krayumi_ui::a11y::Role::Button,
        if s.account.linked {
            "Open my profile"
        } else {
            "Sign in to your krayumi.com account"
        },
    );
    let set_w = kit::pill_width(f, "Settings");
    x -= set_w + 8.0;
    if kit::pill(
        f,
        "home/settings",
        Rect::new(x, cy - 22.0, set_w, 44.0),
        "Settings",
        Kind::Secondary,
        true,
    ) {
        s.dialogs.settings.open = true;
    }
    let pen_w = kit::pill_width(f, "Pen test");
    x -= pen_w + 8.0;
    if kit::pill(
        f,
        "home/pen-test",
        Rect::new(x, cy - 22.0, pen_w, 44.0),
        "Pen test",
        Kind::Ghost,
        true,
    ) {
        s.pen_test = Some(crate::shell::pentest_ui::PenTest::new());
    }
    let about_w = kit::pill_width(f, "About");
    x -= about_w + 8.0;
    if kit::pill(
        f,
        "home/about",
        Rect::new(x, cy - 22.0, about_w, 44.0),
        "About",
        Kind::Ghost,
        true,
    ) {
        s.dialogs.about.open = true;
    }
    if s.home.from_studio {
        let back = format!("Back to {}", s.project.name);
        let bw = kit::pill_width(f, &back);
        x -= bw + 8.0;
        if kit::pill(
            f,
            "home/back",
            Rect::new(x, cy - 22.0, bw, 44.0),
            &back,
            Kind::Ghost,
            true,
        ) {
            s.home.hide();
        }
    }
    top
}

/// The start page's cards (unsaved work, New, the warm-up, starters, Recent, drawing time,
/// challenges, the gallery), scrolling in `area` (the hub's Projects page shows them too);
/// `win` is the whole window (its scroll bar goes at its right edge).
/// `projects_only`: the hub's Projects page (the warm-up, drawing time and challenges have
/// pages of their own there).
pub fn cards(f: &mut Frame, area: Rect, win: Rect, s: &mut State, projects_only: bool) {
    let t = f.theme();
    let x0 = area.x;
    let w = area.w;
    // what went wrong last (a project that didn't open)
    let mut y = area.y;
    if !s.project.note.is_empty() {
        let l = f.lay_out(
            &s.project.note,
            &Style::body(13.0, t.coral).weight(600),
            Some(w),
        );
        f.put_text(&l, x0, y);
        y += l.height + 12.0;
    }

    // ---- the cards, scrolling when they're taller than the window ----
    let mut data = s.home.data.clone().unwrap_or_default();
    // (the copies of projects open now, here or in another tab: not left unsaved, they're
    // open, so not offered as if the app had closed before saving them)
    data.recovery.retain(|c| {
        let open =
            |p: &std::path::Path| p == c.path || p.with_extension("") == c.path.with_extension("");
        !s.project.recovery.as_deref().is_some_and(open)
            && !s.tabs.kept_copies.iter().any(|p| open(p.as_path()))
    });
    let per_row = |tile: f32| (((w - 2.0 * PAD + 12.0) / (tile + 12.0)).floor() as usize).max(1);
    // (Recent's tiles share the row's width out)
    let recent_w = |cols: usize| (w - 2.0 * PAD - (cols - 1) as f32 * 12.0) / cols as f32;
    let rec_rows = data.recovery.len();
    let recovery_h = if rec_rows > 0 {
        PAD * 2.0 + 36.0 + 8.0 + 20.0 + 16.0 + rec_rows as f32 * 76.0
    } else {
        0.0
    };
    let (new_cols, _) = new_grid(w - 2.0 * PAD);
    let video_open = f.value(VIDEO_OPEN, 0.0) > 0.5;
    let (draw_n, video_n) = new_sections(s, video_open);
    let new_h = PAD * 2.0
        + 36.0
        + 16.0
        + 2.0 * SECTION_H
        + (draw_n.div_ceil(new_cols) + video_n.div_ceil(new_cols)) as f32 * (TILE_H + 12.0)
        - 12.0;
    let shown_recent: Vec<&listing::Listed> = data
        .recent
        .iter()
        .take(s.settings.recent_count as usize)
        .collect();
    // (the drawing open behind, never saved: a tile of its own first, #1108)
    let this =
        usize::from(s.home.from_studio && s.project.path.is_none() && s.home.current.is_some());
    let recent_h = if s.settings.recent_count == 0 {
        0.0
    } else if shown_recent.is_empty() && this == 0 {
        PAD * 2.0 + 36.0 + 16.0 + 20.0
    } else {
        PAD * 2.0
            + 36.0
            + 16.0
            + (shown_recent.len() + this).div_ceil(per_row(RECENT.0)) as f32 * (RECENT.1 + 12.0)
            - 12.0
    };
    // starter projects from the content packs (none: no card)
    let starters = starters();
    let starters_h = if starters.is_empty() {
        0.0
    } else {
        PAD * 2.0 + 36.0 + 16.0 + starters.len().div_ceil(new_cols) as f32 * (TILE_H + 12.0) - 12.0
    };
    // the gallery: every project in the projects folder
    let gallery_h = crate::shell::gallery::height(f, s, w, PAD);
    let drawtime_h = if projects_only { 0.0 } else { drawtime_h(s) };
    // today's challenges (S17-T24), with XP and levels shown
    let chall_h = if s.settings.show_xp && !projects_only {
        PAD * 2.0 + 36.0 + 12.0 + crate::shell::xp_ui::list_h(s)
    } else {
        0.0
    };
    // the warm-up: its own card, right under New
    let warm_h = if projects_only {
        0.0
    } else {
        warm_h(f, s, w - 2.0 * PAD)
    };
    let gaps = [
        recovery_h, new_h, warm_h, starters_h, recent_h, drawtime_h, chall_h, gallery_h,
    ]
    .iter()
    .filter(|h| **h > 0.0)
    .count()
    .saturating_sub(1) as f32
        * 16.0;
    let content_h = recovery_h
        + new_h
        + warm_h
        + starters_h
        + recent_h
        + drawtime_h
        + chall_h
        + gallery_h
        + gaps
        + 16.0;
    let view = Rect::new(x0, y, w, (area.bottom() - y).max(0.0));
    let key = "home/scroll";
    let max = (content_h - view.h).max(0.0);
    let free = !f.any_open();
    let off = f.glide_scroll(key, view, max, free);
    let start = f.here();
    let mut cy = view.y - off;
    s.home.tiles.clear();
    if recovery_h > 0.0 {
        card(f, Rect::new(x0, cy, w, recovery_h));
        recovery_card(f, Rect::new(x0, cy, w, recovery_h).inset(PAD), s, &data);
        cy += recovery_h + 16.0;
    }
    card(f, Rect::new(x0, cy, w, new_h));
    new_card(f, Rect::new(x0, cy, w, new_h).inset(PAD), s);
    cy += new_h + 16.0;
    if warm_h > 0.0 {
        card(f, Rect::new(x0, cy, w, warm_h));
        warm_card(f, Rect::new(x0, cy, w, warm_h).inset(PAD), s);
        cy += warm_h + 16.0;
    }
    if starters_h > 0.0 {
        card(f, Rect::new(x0, cy, w, starters_h));
        starters_card(f, Rect::new(x0, cy, w, starters_h).inset(PAD), s, &starters);
        cy += starters_h + 16.0;
    }
    if recent_h > 0.0 {
        card(f, Rect::new(x0, cy, w, recent_h));
        recent_card(
            f,
            Rect::new(x0, cy, w, recent_h).inset(PAD),
            s,
            &shown_recent,
            (per_row(RECENT.0), recent_w(per_row(RECENT.0))),
            view,
        );
        cy += recent_h + 16.0;
    }
    if drawtime_h > 0.0 {
        card(f, Rect::new(x0, cy, w, drawtime_h));
        drawtime_card(f, Rect::new(x0, cy, w, drawtime_h).inset(PAD), s);
        cy += drawtime_h + 16.0;
    }
    if chall_h > 0.0 {
        card(f, Rect::new(x0, cy, w, chall_h));
        let r = Rect::new(x0, cy, w, chall_h).inset(PAD);
        heading(f, r, "Today's challenges");
        crate::shell::xp_ui::list(f, Rect::new(r.x, r.y + 48.0, r.w.min(720.0), r.h - 48.0), s);
        cy += chall_h + 16.0;
    }
    card(f, Rect::new(x0, cy, w, gallery_h));
    crate::shell::gallery::card(f, Rect::new(x0, cy, w, gallery_h).inset(PAD), s, view);
    f.clip_from(start, Rect::new(win.x, view.y, win.w, view.h));
    let _ = off;
    f.scroll_bar(
        key,
        Rect::new(win.right() - 10.0, view.y, 4.0, view.h),
        view.h,
        max,
        alpha(t.ink, 0.25),
        24.0,
    );
}

// ---- the warm-up (M6-T07): its own card, as it's what to do before drawing ----

const WARM_TEXT: &str = "A few minutes of quick, scored rounds to get your hand going before you draw: lines, curves, circles, squares from every angle, hatching. In a tab of its own; nothing is kept unless you choose.";

/// The warm-up's drill choices laid out in rows `w` wide: each one's label and place
/// (x from the left, row number).
fn warm_chips(f: &mut Frame, s: &State, w: f32) -> Vec<(&'static str, String, f32, usize)> {
    use crate::shell::engine::warmup;
    let mut out = Vec::new();
    let (mut x, mut row) = (0.0, 0);
    for &id in warmup::POOL {
        let Some(d) = drills::drill(id) else {
            continue;
        };
        let on = s.settings.warmup_drills.iter().any(|c| c == id);
        let label = if on {
            format!("✓ {}", d.name)
        } else {
            d.name.clone()
        };
        let bw = kit::pill_width(f, &label);
        if x > 0.0 && x + bw > w {
            x = 0.0;
            row += 1;
        }
        out.push((id, label, x, row));
        x += bw + 8.0;
    }
    out
}

/// The warm-up card's height for content `w` wide.
pub(crate) fn warm_h(f: &mut Frame, s: &State, w: f32) -> f32 {
    let t = f.theme();
    let text = f.lay_out(WARM_TEXT, &Style::body(14.0, t.ink), Some(w * 0.62));
    let rows = warm_chips(f, s, w).last().map_or(1, |c| c.3 + 1) as f32;
    PAD * 2.0 + 36.0 + 8.0 + text.height + 16.0 + 40.0 + 16.0 + rows * 42.0 - 8.0 + 20.0 + 48.0
}

/// The warm-up card: what it is, its length, weak spots first, which drills, and Start.
pub(crate) fn warm_card(f: &mut Frame, r: Rect, s: &mut State) {
    use crate::shell::engine::drills as dr;
    use crate::shell::engine::warmup;
    let t = f.theme();
    heading(f, r, "Warm up");
    // (how it's going: the last warm-up's score and the days in a row)
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let last = dr::last(&mut s.drills, warmup::ID);
    let streak = warmup::summarise(dr::results(&mut s.drills), 0.0, now).streak;
    let how = match (last, streak) {
        (Some(v), n) if n > 1 => format!("Last warm-up {v:.1} / 10  ·  {n} days in a row"),
        (Some(v), _) => format!("Last warm-up {v:.1} / 10"),
        (None, _) => "Not warmed up yet".to_string(),
    };
    let l = f.lay_out(&how, &Style::body(13.0, kit::subtle()).weight(600), None);
    f.put_text(&l, r.right() - l.width, r.y + (36.0 - l.height) / 2.0);
    let mut y = r.y + 36.0 + 8.0;
    let text = f.lay_out(WARM_TEXT, &Style::body(14.0, t.ink), Some(r.w * 0.62));
    f.put_text(&text, r.x, y);
    y += text.height + 16.0;
    // the length, and weak spots first
    let mut acts: Vec<Action> = Vec::new();
    let mut x = r.x;
    for m in warmup::LENGTHS {
        let label = format!("{m} min");
        let bw = kit::pill_width(f, &label).max(72.0);
        let id = format!("home/warm/length/{m}");
        let on = s.settings.warmup_minutes == m;
        if kit::pill(
            f,
            &id,
            Rect::new(x, y, bw, 40.0),
            &label,
            if on { Kind::Secondary } else { Kind::Ghost },
            true,
        ) {
            acts.push(Action::Other(format!("{}{m}", dr::WARM_LENGTH)));
        }
        f.describe(
            &id,
            krayumi_ui::a11y::Role::Button,
            &format!("Warm up for {m} minutes"),
        );
        x += bw + 8.0;
    }
    let weak = s.settings.warmup_weak;
    let wl = if weak {
        "✓ Weak spots first"
    } else {
        "Weak spots first"
    };
    let ww = kit::pill_width(f, wl);
    if kit::pill(
        f,
        "home/warm/weak",
        Rect::new(x + 12.0, y, ww, 40.0),
        wl,
        if weak { Kind::Secondary } else { Kind::Ghost },
        true,
    ) {
        acts.push(Action::Other(dr::WARM_WEAK.into()));
    }
    f.describe(
        "home/warm/weak",
        krayumi_ui::a11y::Role::Button,
        "Favour the drills with your lowest recent scores",
    );
    y += 40.0 + 16.0;
    // which drills it takes turns with
    let chips = warm_chips(f, s, r.w);
    for (id, label, cx, row) in &chips {
        let on = label.starts_with('✓');
        let bw = kit::pill_width(f, label);
        let pid = format!("home/warm/drill/{id}");
        if kit::pill(
            f,
            &pid,
            Rect::new(r.x + cx, y + *row as f32 * 42.0, bw, 34.0),
            label,
            if on { Kind::Secondary } else { Kind::Ghost },
            true,
        ) {
            acts.push(Action::Other(format!("{}{id}", dr::WARM_TOGGLE)));
        }
        let name = drills::drill(id).map_or(String::new(), |d| d.name.clone());
        f.describe(
            &pid,
            krayumi_ui::a11y::Role::Button,
            &format!("{name} in the warm-up"),
        );
    }
    let rows = chips.last().map_or(1, |c| c.3 + 1) as f32;
    y += rows * 42.0 - 8.0 + 20.0;
    // and start it
    let rounds = warmup::rounds_for(s.settings.warmup_minutes);
    let go = format!(
        "Start the warm-up  ·  {} min, {rounds} rounds",
        s.settings.warmup_minutes
    );
    let gw = (kit::pill_width(f, &go) + 40.0).max(280.0);
    if kit::pill(
        f,
        "home/warm/start",
        Rect::new(r.x, y, gw, 48.0),
        &go,
        Kind::Primary,
        true,
    ) {
        acts.push(Action::Other(dr::WARM.into()));
    }
    f.describe(
        "home/warm/start",
        krayumi_ui::a11y::Role::Button,
        "Start the warm-up",
    );
    s.actions.extend(acts);
}

fn card(f: &mut Frame, r: Rect) {
    let t = f.theme();
    f.put(
        Quad::rect(r.x + 2.0, r.y + 6.0, r.w, r.h, t.shadow(0.06))
            .radius(t.card_radius)
            .shadow(14.0),
    );
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(t.card_radius));
}

fn heading(f: &mut Frame, r: Rect, text: &str) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::display(24.0, t.ink).weight(800), None);
    f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
}

fn recovery_card(f: &mut Frame, r: Rect, s: &mut State, data: &HomeData) {
    let t = f.theme();
    heading(f, r, "Unsaved work was found");
    let n = data.recovery.len();
    kit::put_line(
        f,
        if n == 1 {
            "Krayumi closed before this was saved. A copy was kept."
        } else {
            "Krayumi closed before these were saved. A copy of each was kept."
        },
        r.x,
        r.y + 44.0,
        14.0,
        subtle(),
        500,
        Some(r.w),
    );
    let now = std::time::SystemTime::now();
    let mut y = r.y + 36.0 + 8.0 + 20.0 + 16.0;
    for (i, item) in data.recovery.iter().enumerate() {
        let row = Rect::new(r.x, y, r.w, 64.0);
        kit::thumb(
            f,
            &format!("home/recovery/{}", item.path.display()),
            Rect::new(row.x, row.y, 88.0, 64.0),
            item.thumb.as_ref(),
            12.0,
        );
        let tx = row.x + 104.0;
        kit::put_line(f, &item.name, tx, row.y + 10.0, 15.0, t.ink, 700, None);
        let mut d = item.details(now);
        if item.stale {
            d.push_str(" · older than the saved project");
        }
        kit::put_line(
            f,
            &d,
            tx,
            row.y + 34.0,
            13.0,
            subtle(),
            500,
            Some(row.w - 360.0),
        );
        let dw = kit::pill_width(f, "Discard");
        let rw = kit::pill_width(f, "Recover");
        let dx = row.right() - dw;
        let rx = dx - 8.0 - rw;
        let p = item.path.to_string_lossy();
        if kit::pill(
            f,
            &format!("home/recover/{i}"),
            Rect::new(rx, row.y + 10.0, rw, 44.0),
            "Recover",
            Kind::Primary,
            true,
        ) {
            s.actions
                .push(Action::File(format!("{}{p}", files::RECOVER_OPEN_PATH)));
        }
        if kit::pill(
            f,
            &format!("home/discard/{i}"),
            Rect::new(dx, row.y + 10.0, dw, 44.0),
            "Discard",
            Kind::Ghost,
            true,
        ) {
            s.actions
                .push(Action::File(format!("{}{p}", files::RECOVER_DISCARD_PATH)));
        }
        y += 76.0;
    }
}

/// A template's shape, scaled into a `box_` square.
fn shape(f: &mut Frame, cx: f32, cy: f32, w: u32, h: u32, box_: f32) {
    let t = f.theme();
    let k = box_ / w.max(h) as f32;
    let (sw, sh) = (w as f32 * k, h as f32 * k);
    f.put(
        Quad::rect(cx - sw / 2.0, cy - sh / 2.0, sw, sh, t.card)
            .radius(3.0)
            .border(2.0, t.ink),
    );
}

/// A tile (New's): its picture's well, a name and a note; true when clicked.
fn tile(
    f: &mut Frame,
    name: &str,
    r: Rect,
    title: &str,
    note: &str,
    picture: impl FnOnce(&mut Frame, Rect),
) -> bool {
    let t = f.theme();
    let res = f.interact(id(name), r);
    let bg = if res.held {
        crate::shell::header::mix(t.card, t.ink, 0.08)
    } else if res.hovered {
        crate::shell::header::mix(t.card, t.ink, 0.04)
    } else {
        t.card
    };
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, bg)
            .radius(20.0)
            .border(1.0, t.line),
    );
    let well = Rect::new(r.x + 10.0, r.y + 10.0, r.w - 20.0, 72.0);
    f.put(Quad::rect(well.x, well.y, well.w, well.h, well_fill()).radius(14.0));
    picture(f, well);
    kit::put_line(
        f,
        title,
        r.x + 14.0,
        well.bottom() + 10.0,
        14.0,
        t.ink,
        700,
        Some(r.w - 28.0),
    );
    kit::put_line(
        f,
        note,
        r.x + 14.0,
        well.bottom() + 30.0,
        12.0,
        subtle(),
        500,
        Some(r.w - 28.0),
    );
    res.clicked
}

/// A section heading's height in New (Drawing, Animation and video).
const SECTION_H: f32 = 34.0;

/// New's tiles in each section (#1143): Drawing (its templates, Illustration, Value study,
/// Custom size, Sketchbook), and Animation and video (HD … Storyboard, Custom).
fn new_sections(s: &State, video_open: bool) -> (usize, usize) {
    (
        drawing_shown().len() + (TEMPLATES.len() - VIDEO_TEMPLATES) + 2,
        if video_folded(s) && !video_open {
            0
        } else {
            VIDEO_TEMPLATES + 1
        },
    )
}

/// The drawing canvases this computer's GPU can make (a bigger one would make nothing).
fn drawing_shown() -> Vec<&'static Template> {
    let most = crate::shell::engine::canvas_size::most();
    DRAWING_TEMPLATES
        .iter()
        .filter(|t| t.width.max(t.height) <= most)
        .collect()
}

/// Only here to draw: Animation and video is a quiet link until opened (#1143).
fn video_folded(s: &State) -> bool {
    crate::shell::features::drawing_only(&s.settings)
}

/// The start page's value keeping Animation and video open for someone only here to draw.
const VIDEO_OPEN: &str = "home/new/video-open";

/// Live collaboration from the start page: a new HD canvas, then the session's window over it
/// (Host, or Join with a code). The window is the studio's, so there has to be a canvas; its
/// button in the header is what it hangs from, so the extra is turned on if it was off.
pub fn draw_together(s: &mut State) {
    use crate::shell::{engine::together::ops, features};
    features::set(&mut s.settings, features::TOGETHER, true);
    // (the action opens it, or closes one already open)
    s.together.open = false;
    s.actions.push(TEMPLATES[0].action());
    s.actions.push(Action::Other(ops::OPEN.into()));
}

fn section(f: &mut Frame, x: f32, y: f32, text: &str) {
    let l = f.lay_out(text, &Style::body(15.0, subtle()).weight(700), None);
    f.put_text(&l, x, y + (SECTION_H - l.height) / 2.0);
}

fn new_card(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    heading(f, r, "New");
    // (Live collaboration: a canvas size it isn't; its own button by the heading, #1143)
    let together = crate::shell::features::on(&s.settings, crate::shell::features::TOGETHER);
    if together {
        let label = "Live collaboration";
        let bw = kit::pill_width(f, label);
        if kit::pill(
            f,
            "home/new/together",
            Rect::new(r.right() - bw, r.y, bw, 36.0),
            label,
            Kind::Ghost,
            true,
        ) {
            draw_together(s);
        }
    }
    let (per_row, tw) = new_grid(r.w);
    let place = |top: f32, i: usize| {
        Rect::new(
            r.x + (i % per_row) as f32 * (tw + 12.0),
            top + (i / per_row) as f32 * (TILE_H + 12.0),
            tw,
            TILE_H,
        )
    };
    // ---- Drawing: no frame rates; each size with the layers it allows ----
    let mut y = r.y + 36.0 + 16.0;
    section(f, r.x, y, "Drawing");
    y += SECTION_H;
    let mut k = 0;
    let sized = |w: u32, h: u32, note: &str| -> String {
        format!("{note} · {} layers", layers_allowed(w, h))
    };
    for tp in drawing_shown() {
        let i = DRAWING_TEMPLATES.iter().position(|x| x == tp).unwrap_or(0);
        let (w, h) = (tp.width, tp.height);
        if tile(
            f,
            &format!("home/new/draw/{i}"),
            place(y, k),
            tp.name,
            &sized(w, h, tp.note),
            |f, well| shape(f, well.x + well.w / 2.0, well.y + well.h / 2.0, w, h, 44.0),
        ) {
            s.actions.push(tp.drawing_action());
        }
        k += 1;
    }
    for (i, tp) in TEMPLATES.iter().enumerate().skip(VIDEO_TEMPLATES) {
        let (w, h) = (tp.width, tp.height);
        if tile(
            f,
            &format!("home/new/{i}"),
            place(y, k),
            tp.name,
            &sized(w, h, tp.note),
            |f, well| shape(f, well.x + well.w / 2.0, well.y + well.h / 2.0, w, h, 44.0),
        ) {
            s.actions.push(tp.drawing_action());
        }
        k += 1;
    }
    if tile(
        f,
        "home/new/custom-drawing",
        place(y, k),
        "Custom size",
        "Any size, in px or for print",
        |f, well| {
            let l = f.lay_out("+", &Style::display(32.0, t.ink).weight(700), None);
            f.put_text(
                &l,
                well.x + (well.w - l.width) / 2.0,
                well.y + (well.h - l.height) / 2.0,
            );
        },
    ) {
        s.dialogs.new_project.show(&s.settings);
        s.dialogs.new_project.custom = true;
    }
    k += 1;
    if tile(
        f,
        "home/new/sketchbook",
        place(y, k),
        "Sketchbook",
        "An endless page for ideas",
        |f, well| {
            // (small drawings scattered far apart)
            let (cx, cy) = (well.x + well.w / 2.0, well.y + well.h / 2.0);
            for (dx, dy, r) in [
                (-26.0, -10.0, 7.0),
                (4.0, 12.0, 5.0),
                (28.0, -14.0, 9.0),
                (-6.0, -22.0, 3.0),
            ] {
                f.put(
                    Quad::rect(cx + dx - r, cy + dy - r, r * 2.0, r * 2.0, [0.0; 4])
                        .radius(r)
                        .border(2.0, t.ink),
                );
            }
        },
    ) {
        s.actions
            .push(Action::File(crate::shell::sketch_ui::NEW.into()));
    }
    k += 1;
    y += k.div_ceil(per_row) as f32 * (TILE_H + 12.0);
    // ---- Animation and video: sizes with their frame rates ----
    section(f, r.x, y, "Animation and video");
    // (only here to draw: folded away behind a quiet link)
    if video_folded(s) {
        let open = f.value(VIDEO_OPEN, 0.0) > 0.5;
        let label = if open {
            "Hide"
        } else {
            "Show sizes for animation and video"
        };
        let lw = kit::pill_width(f, label);
        if kit::pill(
            f,
            "home/new/video-toggle",
            Rect::new(r.x + 220.0, y, lw, SECTION_H),
            label,
            Kind::Ghost,
            true,
        ) {
            f.set_value(VIDEO_OPEN, if open { 0.0 } else { 1.0 });
        }
        if !open {
            return;
        }
    }
    y += SECTION_H;
    for (i, tp) in TEMPLATES.iter().enumerate().take(VIDEO_TEMPLATES) {
        let (w, h) = (tp.width, tp.height);
        if tile(
            f,
            &format!("home/new/{i}"),
            place(y, i),
            tp.name,
            tp.note,
            |f, well| shape(f, well.x + well.w / 2.0, well.y + well.h / 2.0, w, h, 44.0),
        ) {
            s.actions.push(tp.action());
        }
    }
    if tile(
        f,
        "home/new/custom",
        place(y, VIDEO_TEMPLATES),
        "Custom",
        "Any size and frame rate",
        |f, well| {
            let l = f.lay_out("+", &Style::display(32.0, t.ink).weight(700), None);
            f.put_text(
                &l,
                well.x + (well.w - l.width) / 2.0,
                well.y + (well.h - l.height) / 2.0,
            );
        },
    ) {
        s.dialogs.new_project.show(&s.settings);
        s.dialogs.new_project.custom = true;
    }
}

/// A starter from a content pack: a project (opened as a new, untitled copy) or a template
/// (a new project of its size, S17-T04), its name and note.
pub(crate) struct Starter {
    pub(crate) what: StarterIs,
    pub(crate) name: String,
    pub(crate) note: String,
}

pub(crate) enum StarterIs {
    Project(PathBuf),
    /// width, height, fps, greyscale
    Template(u32, u32, u32, bool),
}

/// The templates, then the starter projects, in the packs this person can use, in the packs'
/// order.
pub(crate) fn starters() -> Vec<Starter> {
    let mut out = Vec::new();
    for p in crate::packs::usable(packs::Kind::Templates) {
        if let packs::Items::Templates(list) = p.items {
            for it in list {
                let size = format!("{} × {} · {} fps", it.width, it.height, it.fps);
                out.push(Starter {
                    what: StarterIs::Template(it.width, it.height, it.fps, it.grey),
                    name: it.name,
                    note: if it.note.is_empty() {
                        format!("{size} · {}", p.name)
                    } else {
                        format!("{size} · {}", it.note)
                    },
                });
            }
        }
    }
    for p in crate::packs::usable(packs::Kind::Projects) {
        if let packs::Items::Projects(list) = p.items {
            for it in list {
                let note = if it.note.is_empty() {
                    p.name.clone()
                } else {
                    it.note
                };
                out.push(Starter {
                    what: StarterIs::Project(it.file),
                    name: it.name,
                    note,
                });
            }
        }
    }
    out
}

/// Starters: a tile each, opening it as a new, untitled copy.
fn starters_card(f: &mut Frame, r: Rect, s: &mut State, list: &[Starter]) {
    let t = f.theme();
    heading(f, r, "Starters");
    let y0 = r.y + 36.0 + 16.0;
    let (per_row, tw) = new_grid(r.w);
    for (i, st) in list.iter().enumerate() {
        let at = Rect::new(
            r.x + (i % per_row) as f32 * (tw + 12.0),
            y0 + (i / per_row) as f32 * (TILE_H + 12.0),
            tw,
            TILE_H,
        );
        if tile(
            f,
            &format!("home/starter/{i}"),
            at,
            &st.name,
            &st.note,
            |f, well| {
                match st.what {
                // (a template: its shape, as New's)
                StarterIs::Template(w, h, ..) => {
                    shape(f, well.x + well.w / 2.0, well.y + well.h / 2.0, w, h, 44.0)
                }
                // (a film frame)
                StarterIs::Project(_) => f.icon(
                "M4 6h16v12H4z M4 9h16 M4 15h16 M8 6v3 M12 6v3 M16 6v3 M8 15v3 M12 15v3 M16 15v3",
                well.x + well.w / 2.0 - 16.0,
                well.y + well.h / 2.0 - 16.0,
                32.0,
                t.ink,
            ),
            }
            },
        ) {
            s.actions.push(match &st.what {
                StarterIs::Project(file) => {
                    Action::File(format!("{}{}", files::OPEN_STARTER, file.display()))
                }
                StarterIs::Template(w, h, fps, grey) => {
                    new_action_in(*w, *h, *fps, false, false, *grey)
                }
            });
        }
    }
}

fn recent_card(
    f: &mut Frame,
    r: Rect,
    s: &mut State,
    items: &[&listing::Listed],
    (per_row, tile_w): (usize, f32),
    view: Rect,
) {
    let t = f.theme();
    heading(f, r, "Recent");
    let y0 = r.y + 36.0 + 16.0;
    // the drawing open behind the page, never saved: first, a click goes back to it (#1108)
    let this = s.home.from_studio && s.project.path.is_none() && s.home.current.is_some();
    if this {
        let tr = Rect::new(r.x, y0, tile_w, RECENT.1);
        f.name_rect("home/recent/this", tr);
        let res = f.interact(id("home/recent/this"), tr);
        let inside = view.contains(f.pointer().x, f.pointer().y);
        let bg = if res.hovered && inside {
            crate::shell::header::mix(t.card, t.ink, if res.held { 0.08 } else { 0.04 })
        } else {
            t.card
        };
        f.put(
            Quad::rect(tr.x, tr.y, tr.w, tr.h, bg)
                .radius(20.0)
                .border(1.0, t.line),
        );
        let well = Rect::new(tr.x + 10.0, tr.y + 10.0, tr.w - 20.0, 116.0);
        kit::thumb(f, "home/recent/this", well, s.home.current.as_ref(), 14.0);
        kit::put_line(
            f,
            &s.project.name,
            tr.x + 14.0,
            well.bottom() + 10.0,
            14.0,
            t.ink,
            700,
            Some(tr.w - 28.0),
        );
        kit::put_line(
            f,
            "Open now · not saved yet",
            tr.x + 14.0,
            well.bottom() + 30.0,
            12.0,
            subtle(),
            500,
            Some(tr.w - 28.0),
        );
        if res.clicked && inside {
            s.home.hide();
        }
    }
    if items.is_empty() && !this {
        let msg = if s.home.data.is_none() {
            "…"
        } else {
            "Projects you open or save show here."
        };
        kit::put_line(f, msg, r.x, y0, 14.0, subtle(), 500, None);
        return;
    }
    let now = std::time::SystemTime::now();
    if items.is_empty() {
        return;
    }
    let first = usize::from(this);
    for (i, item) in items.iter().enumerate() {
        let k = i + first;
        let tr = Rect::new(
            r.x + (k % per_row) as f32 * (tile_w + 12.0),
            y0 + (k / per_row) as f32 * (RECENT.1 + 12.0),
            tile_w,
            RECENT.1,
        );
        s.home.tiles.push((item.path.clone(), tr));
        let res = f.interact(id(&format!("home/recent/{i}")), tr);
        // (only the part of the page in view takes the pointer)
        let inside = view.contains(f.pointer().x, f.pointer().y);
        let bg = if item.found && res.hovered && inside {
            crate::shell::header::mix(t.card, t.ink, if res.held { 0.08 } else { 0.04 })
        } else {
            t.card
        };
        f.put(
            Quad::rect(tr.x, tr.y, tr.w, tr.h, bg)
                .radius(20.0)
                .border(1.0, t.line),
        );
        let well = Rect::new(tr.x + 10.0, tr.y + 10.0, tr.w - 20.0, 116.0);
        kit::thumb(
            f,
            &format!("home/recent/{}", item.path.display()),
            well,
            item.thumb.as_ref(),
            14.0,
        );
        if !item.found {
            f.put(Quad::rect(well.x, well.y, well.w, well.h, alpha(t.card, 0.6)).radius(14.0));
        }
        let ink = if item.found {
            t.ink
        } else {
            alpha(t.ink, 0.45)
        };
        kit::put_line(
            f,
            &item.name,
            tr.x + 14.0,
            well.bottom() + 10.0,
            14.0,
            ink,
            700,
            Some(tr.w - 28.0),
        );
        let d = if item.found {
            // (size and when: one line)
            [
                item.size.map(|(w, h)| format!("{w} × {h}")),
                item.modified.map(|m| listing::ago(m, now)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
        } else {
            "Moved or deleted".into()
        };
        kit::put_line(
            f,
            &d,
            tr.x + 14.0,
            well.bottom() + 32.0,
            12.0,
            subtle(),
            500,
            Some(tr.w - 28.0),
        );
        // × takes it off the list (the file stays)
        let x = Rect::new(tr.right() - 40.0, tr.y + 16.0, 28.0, 28.0);
        let xr = f.interact(id(&format!("home/forget/{i}")), x);
        if (res.hovered || xr.hovered || !item.found) && inside {
            f.put(
                Quad::rect(x.x, x.y, x.w, x.h, if xr.hovered { t.line } else { t.card })
                    .radius(14.0),
            );
            f.icon("M7 7l10 10M17 7 7 17", x.x + 5.0, x.y + 5.0, 18.0, t.ink);
            if xr.hovered {
                f.tooltip(
                    id(&format!("home/forget/{i}")),
                    "Remove from the list (the file stays)",
                    x,
                );
            }
        }
        if xr.clicked && inside {
            s.actions.push(Action::File(format!(
                "{}{}",
                files::FORGET_RECENT,
                item.path.to_string_lossy()
            )));
        } else if res.clicked && item.found && inside {
            s.actions.push(Action::File(format!(
                "{}{}",
                files::OPEN_RECENT,
                item.path.to_string_lossy()
            )));
        }
    }
}

/// Drawing time's card (S19-T12): how high it is for what's been drawn.
pub(crate) fn drawtime_h(s: &mut State) -> f32 {
    if !s.settings.drawing_time {
        return 0.0;
    }
    let today = drawtime::today();
    let log = s.drawtime.log();
    let rows = log
        .projects(today, 30)
        .len()
        .max(log.skills(today, 30).len())
        .min(5);
    let goal = if s.settings.drawing_goal > 0 {
        26.0
    } else {
        0.0
    };
    let lists = if rows > 0 {
        16.0 + 22.0 + rows as f32 * 22.0
    } else {
        0.0
    };
    PAD * 2.0 + 36.0 + 12.0 + 24.0 + goal + 12.0 + CHART_H + 18.0 + lists
}

/// The 30 days' chart's height.
const CHART_H: f32 = 96.0;

/// Drawing time's card: this week, today (against the goal), days in a row, the last 30
/// days as bars, and the time per project and per drill over them.
pub(crate) fn drawtime_card(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    heading(f, r, "Drawing time");
    let today = drawtime::today();
    let goal = s.settings.drawing_goal;
    let log = s.drawtime.log().clone();
    let week = log.this_week(today);
    let now = log.on(today);
    let streak = log.streak(today);
    // (the way to turn it off, on the right of the heading)
    let off = "Kept on this computer · Settings › General";
    let ow = f
        .lay_out(off, &Style::body(12.0, subtle()).weight(500), None)
        .width
        + 2.0;
    if ow < r.w * 0.5 {
        kit::put_line(
            f,
            off,
            r.right() - ow,
            r.y + 12.0,
            12.0,
            subtle(),
            500,
            None,
        );
    }
    let mut y = r.y + 36.0 + 12.0;
    let mut line = format!(
        "This week: {} · Today: {}",
        drawtime::shown(week),
        if now > 0.0 {
            drawtime::shown(now)
        } else {
            "nothing yet".into()
        }
    );
    if streak > 1 {
        line.push_str(&format!(" · {streak} days in a row"));
    }
    kit::put_line(f, &line, r.x, y, 16.0, t.ink, 700, Some(r.w));
    y += 24.0;
    // the goal: a bar filling up, no more (it never nags)
    if goal > 0 {
        let g = goal as f64 * 60.0;
        let k = (now / g).clamp(0.0, 1.0) as f32;
        let bw = (r.w * 0.4).min(360.0);
        f.put(Quad::rect(r.x, y + 6.0, bw, 8.0, alpha(t.ink, 0.08)).radius(4.0));
        if k > 0.0 {
            f.put(Quad::rect(r.x, y + 6.0, (bw * k).max(8.0), 8.0, t.coral).radius(4.0));
        }
        let said = if now >= g {
            format!("Today's goal of {} reached", drawtime::shown(g))
        } else {
            format!("{} of today's {}", drawtime::shown(now), drawtime::shown(g))
        };
        kit::put_line(
            f,
            &said,
            r.x + bw + 12.0,
            y + 1.0,
            13.0,
            subtle(),
            600,
            None,
        );
        y += 26.0;
    }
    y += 12.0;
    // the last 30 days, one bar each, today's in coral
    let days = log.last_days(today, 30);
    let most = days
        .iter()
        .map(|d| d.1)
        .fold(goal as f64 * 60.0, f64::max)
        .max(60.0);
    let n = days.len() as f32;
    let gap = 4.0;
    let bw = ((r.w - gap * (n - 1.0)) / n).max(2.0);
    f.put(Quad::rect(r.x, y + CHART_H, r.w, 1.0, alpha(t.ink, 0.12)));
    for (i, (d, secs)) in days.iter().enumerate() {
        let x = r.x + i as f32 * (bw + gap);
        let h = (*secs / most) as f32 * (CHART_H - 4.0);
        let col = if *d == today {
            t.coral
        } else {
            alpha(t.ink, 0.35)
        };
        if *secs > 0.0 {
            f.put(Quad::rect(x, y + CHART_H - h.max(3.0), bw, h.max(3.0), col).radius(3.0));
        }
        let area = Rect::new(x, y, bw, CHART_H);
        let name = format!("home/drawing-time/day/{i}");
        let res = f.interact(id(&name), area);
        let tip = format!(
            "{}: {}",
            d.format("%a %-d %b"),
            if *secs > 0.0 {
                drawtime::shown(*secs)
            } else {
                "no drawing".into()
            }
        );
        f.describe(&name, krayumi_ui::a11y::Role::Image, &tip);
        if res.hovered {
            f.tooltip(id(&name), &tip, area);
        }
    }
    // the goal's line across the chart
    if goal > 0 {
        let gy = y + CHART_H - (goal as f64 * 60.0 / most) as f32 * (CHART_H - 4.0);
        f.put(Quad::rect(r.x, gy, r.w, 1.0, alpha(t.coral, 0.6)));
    }
    y += CHART_H + 4.0;
    kit::put_line(f, "30 days ago", r.x, y, 11.0, subtle(), 500, None);
    let tw = f.lay_out("Today", &Style::body(11.0, subtle()), None).width;
    kit::put_line(f, "Today", r.right() - tw, y, 11.0, subtle(), 500, None);
    y += 14.0;
    // per project and per drill, over the 30 days
    let projects = log.projects(today, 30);
    let skills = log.skills(today, 30);
    if projects.is_empty() && skills.is_empty() {
        return;
    }
    y += 16.0;
    let col_w = (r.w - 24.0) / 2.0;
    let list = |f: &mut Frame, x: f32, title: &str, rows: &[(String, f64)], names: bool| {
        kit::put_line(f, title, x, y, 13.0, subtle(), 700, None);
        for (k, (name, secs)) in rows.iter().take(5).enumerate() {
            let ry = y + 22.0 + k as f32 * 22.0;
            let name = if names {
                drawtime::skill_name(name)
            } else {
                name.clone()
            };
            let v = drawtime::shown(*secs);
            let vw = f.lay_out(&v, &Style::body(14.0, t.ink), None).width;
            kit::put_line(f, &name, x, ry, 14.0, t.ink, 600, Some(col_w - vw - 12.0));
            kit::put_line(f, &v, x + col_w - vw, ry, 14.0, t.ink, 500, None);
        }
    };
    list(f, r.x, "Per project", &projects, false);
    if !skills.is_empty() {
        list(f, r.x + col_w + 24.0, "Per drill", &skills, true);
    }
}

/// #1143: New's drawing canvases are high-resolution, with no frame rate in their notes;
/// the animation ones keep theirs; each section's tile count matches what's drawn.
#[cfg(test)]
#[test]
fn new_splits_drawing_from_animation_and_video() {
    for t in DRAWING_TEMPLATES
        .iter()
        .chain(&TEMPLATES[VIDEO_TEMPLATES..])
    {
        assert!(
            !t.note.contains("fps"),
            "{}: a drawing shows no frame rate",
            t.name
        );
    }
    for t in &TEMPLATES[..VIDEO_TEMPLATES] {
        assert!(
            t.note.contains("fps"),
            "{}: a video size keeps its frame rate",
            t.name
        );
    }
    assert!(
        DRAWING_TEMPLATES
            .iter()
            .all(|t| t.width.max(t.height) >= 3840),
        "drawing canvases are high-resolution"
    );
    let mut s = State::demo();
    assert_eq!(
        new_sections(&s, false),
        (drawing_shown().len() + 2 + 2, VIDEO_TEMPLATES + 1)
    );
    // only here to draw: Animation and video folded until opened
    s.settings.here_for = vec!["draw".into()];
    assert_eq!(new_sections(&s, false).1, 0);
    assert_eq!(new_sections(&s, true).1, VIDEO_TEMPLATES + 1);
    let most = crate::shell::engine::canvas_size::most();
    assert!(
        drawing_shown()
            .iter()
            .all(|t| t.width.max(t.height) <= most)
    );
    assert!(layers_allowed(4096, 4096) >= 1);
    // a drawing canvas opens in the Draw workspace: no timeline in the way
    let (mut e, mut st) = (crate::shell::engine::Engine::new(200, 200), State::demo());
    st.workspace = crate::state::Workspace::Animate;
    st.project.unsaved = false;
    e.apply(&mut st, &DRAWING_TEMPLATES[0].drawing_action());
    assert_eq!(st.workspace, crate::state::Workspace::Draw);
}
