//! The Badges window (S17-T25, [`crate::badges`]): every badge, earned ones in their tier's
//! colour with their mark, the rest faded (hidden ones as ???). With an account linked, a
//! click on an earned badge pins it by your name (up to three), and badges that unlock an
//! icon can be picked to show by it. Opened from the level bar's challenges card.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::badges::{BADGES, Badge};
use crate::shell::kit;
use crate::state::State;

/// The open drawing as the profile picture (S17-T26).
pub const USE_DRAWING: &str = "Profile: use the drawing";

/// The picture (a drawing, `w` × `h` straight RGBA) or a border sent, off the window's thread.
fn send_profile(s: &mut State, png: Option<Vec<u8>>, border: Option<String>) {
    let Some(account) = crate::community::load_account() else {
        s.xp.profile_note = "Link your account first (Settings › Account).".into();
        return;
    };
    let job = std::sync::Arc::new(std::sync::Mutex::new(None));
    let out = job.clone();
    let url = crate::community::site();
    let spawned = std::thread::Builder::new()
        .name("profile".into())
        .spawn(move || {
            let r = crate::profile::send(&url, &account.token, png.as_deref(), border.as_deref());
            if let Ok(mut g) = out.lock() {
                *g = Some(r);
            }
        });
    if spawned.is_ok() {
        s.xp.profile_job = Some(job);
        s.xp.profile_note = "Sending…".into();
    }
}

/// The open drawing as the profile picture: its middle square, 256 × 256.
pub fn send_picture(s: &mut State, rgba: &[u8], w: u32, h: u32) {
    match crate::profile::picture_of(rgba, w, h) {
        Some(png) => send_profile(s, Some(png), None),
        None => s.xp.profile_note = "There's no drawing to use.".into(),
    }
}

/// The most pinned by the name.
pub const PINS_MAX: usize = 3;
const COLS: usize = 3;
const TILE_H: f32 = 64.0;

/// A badge's medal: its tier's colour, its mark in the middle (faded when not earned).
pub fn medal(f: &mut Frame, r: Rect, b: &Badge, earned: bool) {
    let t = f.theme();
    let (bg, fg) = b.tier.colours();
    let (bg, fg, mark) = if earned {
        (bg, fg, b.mark)
    } else if b.hidden {
        (alpha(t.ink, 0.08), alpha(t.ink, 0.4), "?")
    } else {
        (alpha(bg, 0.35), alpha(fg, 0.45), b.mark)
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(r.w / 2.0));
    let l = crate::shell::header::fit(f, mark, &Style::body(12.0, fg).weight(800), r.w - 4.0);
    f.put_text(
        &l,
        r.x + (r.w - l.width) / 2.0,
        r.y + (r.h - l.height) / 2.0,
    );
}

/// Pins or the icon changed: kept with the account (and on the website, off the window's
/// thread).
fn send(s: &mut State) {
    let Some(site) = s.xp.ledger().site.clone() else {
        return;
    };
    let Some(account) = crate::community::load_account() else {
        return;
    };
    let (pins, icon) = (site.pins.clone(), site.icon.clone().unwrap_or_default());
    let title = site.title.clone().unwrap_or_default();
    let url = crate::community::site();
    let _ = std::thread::Builder::new()
        .name("badges".into())
        .spawn(move || {
            if let Err(e) = crate::xp::send_shown(&url, &account.token, &pins, &icon, &title) {
                crate::applog::warn(format!("badges by the name weren't kept: {e}"));
            }
        });
}

/// The window, while it's open.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.xp.badges_open {
        return;
    }
    let t = f.theme();
    let earned = s.xp.ledger().badges();
    let site = s.xp.ledger().site.clone();
    let linked = site.is_some();
    let w = 760.0f32.min(win.w - 32.0);
    let rows = BADGES.len().div_ceil(COLS);
    let body_h = rows as f32 * TILE_H;
    let h = (body_h + if linked { 320.0 } else { 150.0 }).min(win.h - 32.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let mut close = false;
    let mut toggle_pin: Option<&'static str> = None;
    let mut toggle_icon: Option<&'static str> = None;
    let mut toggle_title: Option<&'static str> = None;
    // the titles unlocked (S17-T27): the website's word, and what's earned here
    let level = s.xp.ledger().level().level;
    let sub = crate::looks::subscriber();
    let titles: Vec<&'static crate::titles::Title> = crate::titles::TITLES
        .iter()
        .filter(|ti| {
            ti.unlocked(level, &earned, sub)
                || site
                    .as_ref()
                    .is_some_and(|x| x.titles.iter().any(|i| i == ti.id))
        })
        .collect();
    let chosen = site.as_ref().and_then(|x| x.title.clone());
    // the profile picture's answer (S17-T26)
    if let Some(job) = s.xp.profile_job.clone() {
        let done = job.lock().ok().and_then(|mut g| g.take());
        match done {
            Some(Ok(())) => {
                s.xp.profile_job = None;
                s.xp.profile_note = "Saved: it shows by your name on krayumi.com.".into();
            }
            Some(Err(e)) => {
                s.xp.profile_job = None;
                s.xp.profile_note = e;
            }
            None => f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(300)),
        }
    }
    let borders: Vec<&'static crate::profile::Border> = crate::profile::BORDERS
        .iter()
        .filter(|b| {
            b.unlocked(level, &earned, sub)
                || site
                    .as_ref()
                    .is_some_and(|x| x.borders.iter().any(|i| i == b.id))
        })
        .collect();
    let border_now = site.as_ref().and_then(|x| x.border.clone());
    let profile_note = s.xp.profile_note.clone();
    let mut use_drawing = false;
    let mut pick_border: Option<&'static str> = None;
    f.overlay(|f| {
        let _ = f.interact(id("badges/card"), r);
        f.name_rect("window/Badges", r);
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, alpha(t.ink, 0.15)),
        );
        let inner = r.inset(22.0);
        let head = f.lay_out("Badges", &Style::display(22.0, t.ink).weight(800), None);
        f.put_text(&head, inner.x, inner.y);
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::pill(f, "badges/close", cr, "×", Kind::Ghost, true) || kit::esc(f) {
            close = true;
        }
        f.describe("badges/close", krayumi_ui::a11y::Role::Button, "Close the badges");
        let line = if linked {
            format!(
                "{} of {} earned. Click an earned badge to show it by your name (up to {PINS_MAX}); gold and special ones unlock an icon.",
                earned.len(),
                BADGES.len()
            )
        } else {
            format!(
                "{} of {} earned on this computer. Link your account (Settings › Account) to keep them, get their XP and show them by your name.",
                earned.len(),
                BADGES.len()
            )
        };
        let ll = f.lay_out(&line, &Style::body(12.5, kit::subtle()).weight(500), Some(inner.w));
        f.put_text(&ll, inner.x, inner.y + 38.0);
        let mut top = inner.y + 38.0 + ll.height + 12.0;
        // the title under your name: one of those unlocked (with an account)
        if linked {
            let lab = f.lay_out("Title:", &Style::body(13.0, t.ink).weight(700), None);
            f.put_text(&lab, inner.x, top + (30.0 - lab.height) / 2.0);
            let mut x = inner.x + lab.width + 10.0;
            let mut y = top;
            for ti in &titles {
                let on = chosen.as_deref() == Some(ti.id);
                let tw = kit::pill_width(f, ti.name);
                if x + tw > inner.right() {
                    x = inner.x + lab.width + 10.0;
                    y += 36.0;
                }
                let name = format!("badges/title/{}", ti.id);
                if kit::pill(
                    f,
                    &name,
                    Rect::new(x, y, tw, 30.0),
                    ti.name,
                    if on { Kind::Primary } else { Kind::Ghost },
                    true,
                ) {
                    toggle_title = Some(ti.id);
                }
                f.describe(&name, krayumi_ui::a11y::Role::Button, &format!("Title: {}", ti.name));
                x += tw + 6.0;
            }
            let locked = crate::titles::TITLES.len() - titles.len();
            if locked > 0 {
                let nl = f.lay_out(
                    &format!("{locked} more to unlock"),
                    &Style::body(12.0, kit::subtle()).weight(500),
                    None,
                );
                if x + nl.width > inner.right() {
                    x = inner.x + lab.width + 10.0;
                    y += 36.0;
                }
                f.put_text(&nl, x + 4.0, y + (30.0 - nl.height) / 2.0);
            }
            top = y + 30.0 + 14.0;
            // the picture and its border (S17-T26)
            let lab = f.lay_out("Picture:", &Style::body(13.0, t.ink).weight(700), None);
            f.put_text(&lab, inner.x, top + (30.0 - lab.height) / 2.0);
            let mut x = inner.x + lab.width + 10.0;
            let mut y = top;
            let label = "Use the open drawing";
            let pw = kit::pill_width(f, label);
            if kit::pill(f, "badges/picture", Rect::new(x, y, pw, 30.0), label, Kind::Ghost, true) {
                use_drawing = true;
            }
            f.describe("badges/picture", krayumi_ui::a11y::Role::Button, "Use the open drawing as your profile picture");
            x += pw + 12.0;
            let bl = f.lay_out("Border:", &Style::body(13.0, t.ink).weight(700), None);
            f.put_text(&bl, x, y + (30.0 - bl.height) / 2.0);
            x += bl.width + 8.0;
            let start = x;
            let mut items: Vec<(&str, &str)> = vec![("", "None")];
            items.extend(borders.iter().map(|b| (b.id, b.name)));
            for (bid, bname) in items {
                let on = border_now.as_deref().unwrap_or("") == bid;
                let bw = kit::pill_width(f, bname);
                if x + bw > inner.right() {
                    x = start;
                    y += 36.0;
                }
                let name = format!("badges/border/{}", if bid.is_empty() { "none" } else { bid });
                if kit::pill(f, &name, Rect::new(x, y, bw, 30.0), bname, if on { Kind::Primary } else { Kind::Ghost }, true) {
                    pick_border = Some(crate::profile::BORDERS.iter().find(|b| b.id == bid).map_or("", |b| b.id));
                }
                f.describe(&name, krayumi_ui::a11y::Role::Button, &format!("Border: {bname}"));
                x += bw + 6.0;
            }
            y += 30.0;
            if !profile_note.is_empty() {
                let nl = f.lay_out(&profile_note, &Style::body(12.0, kit::subtle()).weight(500), Some(inner.w));
                f.put_text(&nl, inner.x, y + 4.0);
                y += nl.height + 4.0;
            }
            top = y + 14.0;
        }
        let body = Rect::new(inner.x, top, inner.w, inner.bottom() - top);
        f.column_in(body, 0.0, |f| {
            f.scroll_area("badges/scroll", body.h, body_h, |f| {
                let y0 = f.alloc(0.0, 0.0).y;
                let cw = body.w / COLS as f32;
                for (i, b) in BADGES.iter().enumerate() {
                    let x = body.x + (i % COLS) as f32 * cw;
                    let y = y0 + (i / COLS) as f32 * TILE_H;
                    let tile = Rect::new(x, y, cw - 8.0, TILE_H - 8.0);
                    let got = earned.contains(b.id);
                    let pinned = site.as_ref().is_some_and(|s| s.pins.iter().any(|p| p == b.id));
                    let is_icon = site.as_ref().is_some_and(|s| s.icon.as_deref() == Some(b.id));
                    let name = format!("badges/{}", b.id);
                    // (a badge with an icon: its own button on the right picks the icon)
                    let icon_btn = (b.icon && got && linked)
                        .then(|| Rect::new(tile.right() - 58.0, tile.y + (tile.h - 26.0) / 2.0, 52.0, 26.0));
                    let main = match icon_btn {
                        Some(ib) => Rect::new(tile.x, tile.y, ib.x - tile.x - 4.0, tile.h),
                        None => tile,
                    };
                    let res = f.interact(id(&name), main);
                    let secret = b.hidden && !got;
                    let label = if secret {
                        "A hidden badge: keep drawing".to_string()
                    } else {
                        format!("{}: {}{}", b.name, b.about, if got { ", earned" } else { "" })
                    };
                    f.describe(&name, krayumi_ui::a11y::Role::Button, &label);
                    if pinned || is_icon {
                        f.put(
                            Quad::rect(tile.x, tile.y, tile.w, tile.h, alpha(t.coral, 0.08))
                                .radius(12.0)
                                .border(1.5, t.coral),
                        );
                    } else if res.hovered && got && linked {
                        f.put(Quad::rect(tile.x, tile.y, tile.w, tile.h, alpha(t.ink, 0.05)).radius(12.0));
                    }
                    medal(f, Rect::new(tile.x + 8.0, tile.y + 8.0, 40.0, 40.0), b, got);
                    let tx = tile.x + 58.0;
                    let tw = main.right() - tx - 6.0;
                    let title = if secret { "???" } else { b.name };
                    let tl = crate::shell::header::fit(
                        f,
                        title,
                        &Style::body(13.5, if got { t.ink } else { kit::subtle() }).weight(700),
                        tw,
                    );
                    f.put_text(&tl, tx, tile.y + 8.0);
                    let sub = if secret {
                        "A surprise".to_string()
                    } else if pinned {
                        format!("Shown by your name · {} XP", b.xp)
                    } else if is_icon {
                        format!("Your name's icon · {} XP", b.xp)
                    } else {
                        format!("{} · {} XP", b.about, b.xp)
                    };
                    let sl = crate::shell::header::fit(f, &sub, &Style::body(11.5, kit::subtle()).weight(500), tw);
                    f.put_text(&sl, tx, tile.y + 8.0 + tl.height + 2.0);
                    if res.clicked && got && linked {
                        toggle_pin = Some(b.id);
                    }
                    if res.hovered && got && linked {
                        let tip = if pinned {
                            "Click: stop showing it by your name"
                        } else {
                            "Click: show it by your name (up to three)"
                        };
                        f.tooltip(id(&name), tip, main);
                    }
                    if let Some(ib) = icon_btn {
                        let bname = format!("badges/{}/icon", b.id);
                        let label = if is_icon { "Icon on" } else { "Icon" };
                        if kit::pill(f, &bname, ib, label, if is_icon { Kind::Primary } else { Kind::Ghost }, true) {
                            toggle_icon = Some(b.id);
                        }
                        f.describe(&bname, krayumi_ui::a11y::Role::Button, &format!("Show the {} icon by your name", b.name));
                    }
                }
                let _ = f.alloc(0.0, body_h);
            });
        });
    });
    if close {
        s.xp.badges_open = false;
    }
    if use_drawing {
        s.actions
            .push(crate::state::Action::Other(USE_DRAWING.into()));
        crate::shell::tour::did(s, "xp:picture");
    }
    if let Some(b) = pick_border {
        if let Some(site) = s.xp.ledger().site.as_mut() {
            site.border = (!b.is_empty()).then(|| b.to_string());
        }
        send_profile(s, None, Some(b.to_string()));
    }
    if toggle_pin.is_none() && toggle_icon.is_none() && toggle_title.is_none() {
        return;
    }
    let Some(site) = s.xp.ledger().site.as_mut() else {
        return;
    };
    if let Some(b) = toggle_pin {
        if let Some(i) = site.pins.iter().position(|p| p == b) {
            site.pins.remove(i);
        } else if site.pins.len() < PINS_MAX {
            site.pins.push(b.to_string());
        }
    }
    if let Some(ti) = toggle_title {
        site.title = if site.title.as_deref() == Some(ti) {
            None
        } else {
            Some(ti.to_string())
        };
    }
    if let Some(b) = toggle_icon {
        site.icon = if site.icon.as_deref() == Some(b) {
            None
        } else {
            Some(b.to_string())
        };
    }
    send(s);
    if toggle_title.is_some() {
        crate::shell::tour::did(s, "xp:title");
    }
}

/// A picture of the window, for Help's preview.
pub fn sample_svg(w: u32, h: u32) -> String {
    let (w, h) = (w as f32, h as f32);
    let hex = |c: [f32; 4]| {
        format!(
            "#{:02X}{:02X}{:02X}",
            (c[0] * 255.0) as u8,
            (c[1] * 255.0) as u8,
            (c[2] * 255.0) as u8
        )
    };
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF7F1'/>\
         <text x='20' y='34' font-family='sans-serif' font-size='18' font-weight='800' fill='#16161A'>Badges</text>"
    );
    let shown = [
        "first-drawing",
        "streak-7",
        "drills-10",
        "hours-10",
        "marathon",
        "level-5",
    ];
    for (i, id) in shown.iter().enumerate() {
        let Some(b) = crate::badges::badge(id) else {
            continue;
        };
        let got = i < 3;
        let (bg, fg) = b.tier.colours();
        let x = 20.0 + (i % 2) as f32 * (w / 2.0);
        let y = 56.0 + (i / 2) as f32 * 56.0;
        let (mark, name) = if !got && b.hidden {
            ("?", "???")
        } else {
            (b.mark, b.name)
        };
        let op = if got { 1.0 } else { 0.4 };
        o.push_str(&format!(
            "<circle cx='{}' cy='{}' r='20' fill='{}' fill-opacity='{op}'/>\
             <text x='{}' y='{}' font-family='sans-serif' font-size='11' font-weight='800' fill='{}' text-anchor='middle'>{mark}</text>\
             <text x='{}' y='{}' font-family='sans-serif' font-size='13' font-weight='700' fill='#16161A' fill-opacity='{op}'>{name}</text>",
            x + 20.0,
            y + 20.0,
            hex(bg),
            x + 20.0,
            y + 24.0,
            hex(fg),
            x + 50.0,
            y + 24.0
        ));
    }
    o.push_str(&format!(
        "<text x='20' y='{}' font-family='sans-serif' font-size='12' fill='#6B6670'>Click an earned badge to show it by your name</text></svg>",
        h - 18.0
    ));
    o
}
