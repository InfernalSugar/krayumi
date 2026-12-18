//! The hub's side menu (and, on a narrow window, the bar at the bottom).

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::{Page, hit, icons};
use crate::shell::kit;
use crate::state::State;

fn icon_of(key: &str) -> &'static str {
    match key {
        "home" => icons::HOME,
        "projects" => icons::PROJECTS,
        "practice" => icons::PRACTICE,
        "resources" => icons::RESOURCES,
        "library" => icons::LIBRARY,
        "learn" => icons::LEARN,
        "progress" => icons::PROGRESS,
        _ => icons::COMMUNITY,
    }
}

/// One row of the menu; whether it was clicked.
fn row(f: &mut Frame, name: &str, r: Rect, icon: &str, text: &str, on: bool) -> bool {
    let t = f.theme();
    let res = hit(f, name, r, text, Role::Tab);
    let (bg, fg) = if on {
        (t.ink, t.on_ink)
    } else if res.hovered {
        (alpha(t.ink, 0.05), t.ink)
    } else {
        ([0.0; 4], alpha(t.ink, 0.8))
    };
    if bg[3] > 0.0 {
        f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(12.0));
    }
    f.icon(icon, r.x + 14.0, r.y + (r.h - 20.0) / 2.0, 20.0, fg);
    let l = f.lay_out(text, &Style::body(14.0, fg).weight(600), None);
    f.put_text(&l, r.x + 48.0, r.y + (r.h - l.height) / 2.0);
    res.clicked
}

/// The menu on the left: the mark, the pages, Settings, the profile and Sign in.
pub fn side(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    let x = r.x + 18.0;
    let w = r.w - 36.0;
    let mut y = r.y + 28.0;
    // the mark and the name
    f.put(Quad::rect(x + 10.0, y, 34.0, 34.0, t.coral).radius(11.0));
    f.icon(
        crate::shell::header::PENCIL,
        x + 17.0,
        y + 7.0,
        20.0,
        t.on_coral,
    );
    let name = f.lay_out("Krayumi", &Style::display(21.0, t.ink).weight(800), None);
    f.put_text(&name, x + 54.0, y + (34.0 - name.height) / 2.0);
    y += 34.0 + 24.0;
    // back to the project open behind the start page
    if s.home.from_studio {
        let back = format!("Back to {}", s.project.name);
        if kit::pill(
            f,
            "hub/back",
            Rect::new(x, y, w, 40.0),
            &back,
            Kind::Secondary,
            true,
        ) {
            s.home.hide();
        }
        y += 40.0 + 16.0;
    }
    let lit = s.hub.page.menu_key();
    for (key, label) in Page::MENU {
        if row(
            f,
            &format!("hub/menu/{key}"),
            Rect::new(x, y, w, 44.0),
            icon_of(key),
            label,
            lit == key,
        ) && let Some(p) = Page::from_key(key)
        {
            s.hub.go(p);
        }
        y += 50.0;
    }
    // the foot: Settings, the profile and Sign in
    let mut fy = r.bottom() - 28.0;
    let who = if s.account.linked {
        "My profile"
    } else if s.account.busy {
        "Signing in…"
    } else {
        "Sign in"
    };
    fy -= 40.0;
    if kit::pill(
        f,
        "hub/sign-in",
        Rect::new(x, fy, w, 40.0),
        who,
        Kind::Secondary,
        !s.account.busy,
    ) {
        if s.account.linked {
            crate::shell::profile_ui::open(s);
        } else {
            crate::shell::account_ui::sign_in(s);
        }
    }
    fy -= 52.0;
    // the level, and the picture
    let level = s.xp.ledger().level();
    f.put(
        Quad::rect(
            x + 10.0,
            fy + 2.0,
            36.0,
            36.0,
            crate::shell::header::mix(t.coral, t.paper, 0.55),
        )
        .radius(18.0),
    );
    let lv = format!("Level {}", level.level);
    let ll = f.lay_out(&lv, &Style::body(13.0, t.ink).weight(600), None);
    f.put_text(&ll, x + 58.0, fy + 4.0);
    super::bar(
        f,
        Rect::new(x + 58.0, fy + 26.0, w - 68.0, 6.0),
        level.into as f32 / level.step.max(1) as f32,
        t.ink,
    );
    f.describe_area(
        "hub/level",
        Role::Image,
        &format!("Level {}, {} of {} XP", level.level, level.into, level.step),
        Rect::new(x, fy, w, 40.0),
    );
    fy -= 60.0;
    if row(
        f,
        "hub/settings",
        Rect::new(x, fy, w, 44.0),
        icons::GEAR,
        "Settings",
        false,
    ) {
        s.dialogs.settings.open = true;
    }
    // about, the pen test and a bug report: small, at the very foot
    let links = [
        ("hub/about", "About"),
        ("hub/pen-test", "Pen test"),
        ("hub/bug", "Report a bug"),
    ];
    let mut lx = x + 14.0;
    let ly = r.bottom() - 22.0;
    for (n, text) in links {
        let l = f.lay_out(text, &Style::body(11.5, kit::subtle()).weight(500), None);
        let res = hit(
            f,
            n,
            Rect::new(lx - 2.0, ly - 4.0, l.width + 4.0, l.height + 8.0),
            text,
            Role::Button,
        );
        let c = if res.hovered { t.ink } else { kit::subtle() };
        let l = f.lay_out(text, &Style::body(11.5, c).weight(500), None);
        f.put_text(&l, lx, ly);
        if res.clicked {
            match n {
                "hub/about" => s.dialogs.about.open = true,
                "hub/pen-test" => s.pen_test = Some(crate::shell::pentest_ui::PenTest::new()),
                _ => s.bug.show(),
            }
        }
        lx += l.width + 12.0;
    }
}

/// The bar at the bottom of a narrow window: Home, Projects, Library, Community, More.
pub fn bottom(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card));
    f.put(Quad::rect(r.x, r.y, r.w, 1.0, t.line));
    const BAR: [(&str, &str); 4] = [
        ("home", "Home"),
        ("projects", "Projects"),
        ("library", "Library"),
        ("community", "Community"),
    ];
    let n = BAR.len() as f32 + 1.0;
    let cw = r.w / n;
    let lit = s.hub.page.menu_key();
    for (i, (key, label)) in BAR.iter().enumerate() {
        let cr = Rect::new(r.x + i as f32 * cw, r.y, cw, r.h);
        if cell(
            f,
            &format!("hub/bar/{key}"),
            cr,
            icon_of(key),
            label,
            lit == *key,
        ) && let Some(p) = Page::from_key(key)
        {
            s.hub.go(p);
        }
    }
    let more = Rect::new(r.x + (n - 1.0) * cw, r.y, cw, r.h);
    let others = ["practice", "resources", "learn", "progress"];
    let more_lit = others.contains(&lit) || s.hub.more_open;
    if cell(f, "hub/bar/more", more, icons::MORE, "More", more_lit) {
        s.hub.more_open = !s.hub.more_open;
    }
    if s.hub.more_open {
        let items: Vec<(&str, &str)> = Page::MENU
            .iter()
            .copied()
            .filter(|(k, _)| others.contains(k))
            .collect();
        let mw = 220.0;
        let mh = (items.len() + 1) as f32 * 46.0 + 12.0;
        let m = Rect::new(r.right() - mw - 10.0, r.y - mh - 8.0, mw, mh);
        f.overlay(|f| {
            f.block(m);
            f.put(
                Quad::rect(m.x, m.y + 6.0, m.w, m.h, alpha(t.ink, 0.14))
                    .radius(16.0)
                    .shadow(16.0),
            );
            f.put(
                Quad::rect(m.x, m.y, m.w, m.h, t.card)
                    .radius(16.0)
                    .border(1.0, t.line),
            );
            let mut y = m.y + 6.0;
            for (key, label) in &items {
                if row(
                    f,
                    &format!("hub/more/{key}"),
                    Rect::new(m.x + 6.0, y, m.w - 12.0, 42.0),
                    icon_of(key),
                    label,
                    lit == *key,
                ) && let Some(p) = Page::from_key(key)
                {
                    s.hub.go(p);
                }
                y += 46.0;
            }
            if row(
                f,
                "hub/more/settings",
                Rect::new(m.x + 6.0, y, m.w - 12.0, 42.0),
                icons::GEAR,
                "Settings",
                false,
            ) {
                s.hub.more_open = false;
                s.dialogs.settings.open = true;
            }
        });
    }
}

fn cell(f: &mut Frame, name: &str, r: Rect, icon: &str, text: &str, on: bool) -> bool {
    let t = f.theme();
    let res = hit(f, name, r, text, Role::Tab);
    let c = if on { t.ink } else { kit::subtle() };
    f.icon(icon, r.x + (r.w - 22.0) / 2.0, r.y + 12.0, 22.0, c);
    let l = f.lay_out(text, &Style::body(10.5, c).weight(600), None);
    f.put_text(&l, r.x + (r.w - l.width) / 2.0, r.y + 40.0);
    res.clicked
}
