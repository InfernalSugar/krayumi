//! Home: where you left off, and today's few things (the "9A" design).
//!
//! The last project, large, with Open; three cards (today's challenge, the warm-up, your
//! course); a quiet line for the monthly report and the latest badges; then two rows of
//! projects: drawn with friends (Live collaboration) and in the cloud. The rest has its own page
//! in the menu.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::{Page, card, eyebrow, hit, margins, page_head};
use crate::shell::engine::drills as dr;
use crate::shell::engine::files::{self, listing};
use crate::shell::kit;
use crate::state::{Action, State};

/// Today's first challenge not done yet: its words, how far, and its XP.
pub fn next_challenge(s: &State) -> Option<(String, f32, u32, usize)> {
    let d = s.xp.daily.as_ref()?;
    let left = d.slots.iter().filter(|x| !x.done).count();
    let slot = d.slots.iter().find(|x| !x.done)?;
    let k = crate::challenges::kind(&slot.kind)?;
    let frac = slot.progress as f32 / k.target.max(1) as f32;
    Some((k.text.to_string(), frac, k.tier.xp(), left))
}

/// The course under way (the one changed last): its name, steps done of all, what's next.
pub fn course_now(s: &mut State) -> Option<(String, String, usize, usize, String)> {
    let book = s.courses.book().clone();
    let p = book
        .progress
        .iter()
        .filter(|p| p.finished_at.is_none())
        .max_by_key(|p| p.updated_at)?;
    let (done, total) = p.done_of();
    let next = match p.next() {
        crate::courses::Next::Step(step) | crate::courses::Next::Checkpoint(step) => {
            step_name(&step)
        }
        crate::courses::Next::Final => "The final project".to_string(),
        crate::courses::Next::Done => String::new(),
    };
    Some((p.course.clone(), p.name.clone(), done, total, next))
}

fn step_name(step: &packs::CourseStep) -> String {
    crate::courses::describe(step)
}

/// A month's name from `YYYY-MM` ("November").
pub fn month_name(m: &str) -> String {
    const NAMES: [&str; 12] = [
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
    m.split('-')
        .nth(1)
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| NAMES.get(n.wrapping_sub(1)))
        .map_or_else(|| m.to_string(), |n| n.to_string())
}

/// Opens the Drills and lessons window at one of its tabs (drills::TAB's index).
pub fn open_drills(s: &mut State, tab: usize) {
    s.drills.tab = tab;
    s.drills.open = true;
}

pub fn build(f: &mut Frame, area: Rect, s: &mut State) {
    let t = f.theme();
    let m = margins(area);
    let narrow = m.w < 700.0;
    let streak = s
        .drawtime
        .log()
        .clone()
        .streak(crate::shell::engine::drawtime::today());
    let sub = if streak >= 2 {
        format!("{streak} days in a row. Nice.")
    } else {
        "Pick up where you left off, or start something new.".to_string()
    };
    let (head, right) = page_head(f, m, "Welcome back", &sub, s);
    let nw = kit::pill_width(f, "+ New") + 12.0;
    if kit::pill(
        f,
        "hub/home/new",
        Rect::new(right - nw, head.y + (head.h - 44.0) / 2.0, nw, 44.0),
        "+ New",
        Kind::Primary,
        true,
    ) {
        s.dialogs.new_project.show(&s.settings);
    }
    // drawing with friends, a click from here (a narrow window has it by its row, below)
    let together = together_on(s);
    let tw = kit::pill_width(f, TOGETHER);
    if together
        && !narrow
        && kit::pill(
            f,
            "hub/home/together-new",
            Rect::new(
                right - nw - 10.0 - tw,
                head.y + (head.h - 44.0) / 2.0,
                tw,
                44.0,
            ),
            TOGETHER,
            Kind::Secondary,
            true,
        )
    {
        crate::shell::together_start::show(s);
    }
    let gap = if narrow { 20.0 } else { 36.0 };
    let view = Rect::new(
        m.x,
        head.bottom() + gap,
        m.w,
        (m.bottom() - head.bottom() - gap).max(0.0),
    );
    // (the heights, to know whether it scrolls)
    let cont_h = if narrow {
        m.w * 9.0 / 16.0 + 170.0
    } else {
        270.0
    };
    let three_h = if narrow {
        3.0 * 150.0 + 2.0 * 20.0
    } else {
        168.0
    };
    // drawn with friends, and in the cloud (their rows of tiles, under the line)
    let friends = friends_list(s);
    let cloud = crate::shell::cloud_ui::home_projects(s);
    let rows_h = 2.0 * (SECTION_HEAD + TILE_H) + gap;
    let total = cont_h + gap + three_h + gap + 40.0 + gap + rows_h + gap;
    super::pages::scrolled(f, "hub/home/scroll", view, total, |f, y0| {
        let mut y = y0;
        continue_card(f, Rect::new(m.x, y, m.w, cont_h), s, narrow);
        y += cont_h + gap;
        // three things for today
        let cols = if narrow { 1 } else { 3 };
        let cw = (m.w - (cols - 1) as f32 * 28.0) / cols as f32;
        let ch = if narrow { 150.0 } else { three_h };
        let place = |i: usize| -> Rect {
            if narrow {
                Rect::new(m.x, y + i as f32 * (ch + 20.0), m.w, ch)
            } else {
                Rect::new(m.x + i as f32 * (cw + 28.0), y, cw, ch)
            }
        };
        challenge_card(f, place(0), s);
        warmup_card(f, place(1), s);
        course_card(f, place(2), s);
        y += three_h + gap;
        // the quiet line: the monthly report and the newest badges
        report_line(f, Rect::new(m.x, y, m.w, 40.0), s);
        y += 40.0 + gap;
        friends_row(
            f,
            Rect::new(m.x, y, m.w, SECTION_HEAD + TILE_H),
            s,
            &friends,
            narrow,
        );
        y += SECTION_HEAD + TILE_H + gap;
        cloud_row(
            f,
            Rect::new(m.x, y, m.w, SECTION_HEAD + TILE_H),
            s,
            cloud.as_deref(),
            narrow,
        );
    });
    let _ = t;
}

fn continue_card(f: &mut Frame, r: Rect, s: &mut State, narrow: bool) {
    let t = f.theme();
    card(f, r);
    let data = s.home.data.clone().unwrap_or_default();
    let last = data.recent.iter().find(|p| p.found).cloned();
    let pad = 24.0;
    let (pic, text_x, text_y) = if narrow {
        let pw = r.w - 2.0 * pad;
        (
            Rect::new(r.x + pad, r.y + pad, pw, pw * 9.0 / 16.0),
            r.x + pad,
            r.y + pad + pw * 9.0 / 16.0 + 18.0,
        )
    } else {
        let ph = r.h - 2.0 * pad;
        let pw = (ph * 16.0 / 9.0).min(r.w * 0.5);
        (
            Rect::new(r.x + pad, r.y + pad, pw, ph),
            r.x + pad + pw + 36.0,
            r.y + pad + 34.0,
        )
    };
    let Some(item) = last else {
        f.put(
            Quad::rect(
                pic.x,
                pic.y,
                pic.w,
                pic.h,
                crate::shell::header::mix(t.paper, t.ink, 0.04),
            )
            .radius(14.0),
        );
        let mut y = text_y;
        y += eyebrow(f, "Start", text_x, y) + 10.0;
        let l = f.lay_out(
            "Your first project",
            &Style::display(28.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, text_x, y);
        y += l.height + 8.0;
        kit::put_line(
            f,
            "Pick a size and start drawing.",
            text_x,
            y,
            14.0,
            kit::subtle(),
            500,
            None,
        );
        y += 34.0;
        let w = kit::pill_width(f, "New project") + 16.0;
        if kit::pill(
            f,
            "hub/home/first",
            Rect::new(text_x, y, w, 44.0),
            "New project",
            Kind::Primary,
            true,
        ) {
            s.dialogs.new_project.show(&s.settings);
        }
        return;
    };
    kit::thumb(
        f,
        &format!("hub/home/continue/{}", item.path.display()),
        pic,
        item.thumb.as_ref(),
        14.0,
    );
    let pic_hit = hit(
        f,
        "hub/home/continue/picture",
        pic,
        &format!("Open {}", item.name),
        Role::Button,
    );
    let mut y = text_y;
    y += eyebrow(f, "Continue", text_x, y) + 10.0;
    let l = f.lay_out(
        &item.name,
        &Style::display(30.0, t.ink).weight(800),
        Some(r.right() - text_x - pad),
    );
    f.put_text(&l, text_x, y);
    y += l.height + 6.0;
    let when = item
        .modified
        .map(|m| format!("Saved {}", listing::ago(m, std::time::SystemTime::now())))
        .unwrap_or_default();
    let size = item
        .size
        .map(|(w, h)| format!("{w} × {h}"))
        .unwrap_or_default();
    let line = [size, when]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    kit::put_line(f, &line, text_x, y, 14.0, kit::subtle(), 500, None);
    y += 40.0;
    let ow = kit::pill_width(f, "Open") + 24.0;
    let open = kit::pill(
        f,
        "hub/home/open",
        Rect::new(text_x, y, ow, 44.0),
        "Open",
        Kind::Primary,
        true,
    );
    let aw = kit::pill_width(f, "All projects") + 16.0;
    if kit::pill(
        f,
        "hub/home/all",
        Rect::new(text_x + ow + 10.0, y, aw, 44.0),
        "All projects",
        Kind::Secondary,
        true,
    ) {
        s.hub.go(Page::Projects);
    }
    if open || pic_hit.clicked {
        s.actions.push(Action::File(format!(
            "{}{}",
            files::OPEN_RECENT,
            item.path.to_string_lossy()
        )));
    }
}

fn small_card(f: &mut Frame, r: Rect, label: &str, title: &str) -> f32 {
    let t = f.theme();
    card(f, r);
    let x = r.x + 26.0;
    let mut y = r.y + 24.0;
    y += eyebrow(f, label, x, y) + 10.0;
    let l = f.lay_out(
        title,
        &Style::display(19.0, t.ink).weight(800),
        Some(r.w - 52.0),
    );
    f.put_text(&l, x, y);
    y + l.height + 12.0
}

fn challenge_card(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    let Some((text, frac, xp, left)) = next_challenge(s) else {
        let y = small_card(f, r, "Today's challenges", "All done for today");
        kit::put_line(
            f,
            "New ones come at midnight.",
            r.x + 26.0,
            y,
            13.0,
            kit::subtle(),
            500,
            None,
        );
        return;
    };
    let y = small_card(f, r, "Today's challenge", &text);
    super::bar(f, Rect::new(r.x + 26.0, y, r.w - 52.0, 6.0), frac, t.ink);
    let more = if left > 1 {
        format!("+{xp} XP · {} more today", left - 1)
    } else {
        format!("+{xp} XP")
    };
    kit::put_line(
        f,
        &more,
        r.x + 26.0,
        y + 16.0,
        13.0,
        kit::subtle(),
        500,
        None,
    );
    if hit(
        f,
        "hub/home/challenge",
        r,
        "Today's challenges",
        Role::Button,
    )
    .clicked
    {
        s.hub.go(Page::Progress);
    }
}

fn warmup_card(f: &mut Frame, r: Rect, s: &mut State) {
    let mins = s.settings.warmup_minutes;
    let y = small_card(f, r, "Practice", &format!("{mins}-minute warm-up"));
    kit::put_line(
        f,
        "Weak spots first.",
        r.x + 26.0,
        y,
        13.0,
        kit::subtle(),
        500,
        None,
    );
    let w = kit::pill_width(f, "Start") + 20.0;
    if kit::pill(
        f,
        "hub/home/warm",
        Rect::new(r.x + 26.0, r.bottom() - 24.0 - 40.0, w, 40.0),
        "Start",
        Kind::Secondary,
        true,
    ) {
        s.actions.push(Action::Other(dr::WARM.into()));
    }
}

fn course_card(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    match course_now(s) {
        Some((id, name, done, total, next)) => {
            let y = small_card(f, r, "Your course", &name);
            super::bar(
                f,
                Rect::new(r.x + 26.0, y, r.w - 52.0, 6.0),
                done as f32 / total.max(1) as f32,
                t.ink,
            );
            if !next.is_empty() {
                kit::put_line(
                    f,
                    &format!("Next: {next}"),
                    r.x + 26.0,
                    y + 16.0,
                    13.0,
                    kit::subtle(),
                    500,
                    Some(r.w - 52.0),
                );
            }
            if hit(
                f,
                "hub/home/course",
                r,
                &format!("Open {name}"),
                Role::Button,
            )
            .clicked
            {
                s.courses.open = Some(id);
                s.hub.go(Page::Learn);
            }
        }
        None => {
            let y = small_card(f, r, "Learn", "Start a course");
            kit::put_line(
                f,
                "Paths from start to finish, a few weeks each.",
                r.x + 26.0,
                y,
                13.0,
                kit::subtle(),
                500,
                Some(r.w - 52.0),
            );
            if hit(f, "hub/home/course", r, "Courses", Role::Button).clicked {
                s.hub.go(Page::Learn);
            }
        }
    }
}

fn report_line(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    let month = crate::shell::reports_ui::month_before(&crate::shell::reports_ui::this_month());
    let label = month_name(&month);
    let line = format!("Your {label} report is ready.");
    let l = f.lay_out(&line, &Style::body(14.0, kit::subtle()).weight(500), None);
    f.put_text(&l, r.x + 4.0, r.y + (r.h - l.height) / 2.0);
    let rl = f.lay_out("Read it", &Style::body(14.0, t.ink).weight(700), None);
    let rr = Rect::new(
        r.x + 4.0 + l.width + 10.0,
        r.y + (r.h - rl.height) / 2.0 - 4.0,
        rl.width,
        rl.height + 8.0,
    );
    f.put_text(&rl, rr.x, rr.y + 4.0);
    f.put(Quad::rect(
        rr.x,
        rr.y + 4.0 + rl.height + 1.0,
        rl.width,
        1.5,
        t.ink,
    ));
    if hit(
        f,
        "hub/home/report",
        rr,
        "Read the monthly report",
        Role::Button,
    )
    .clicked
    {
        s.hub.go(Page::Progress);
    }
    // the newest badges, on the right
    let have = s.xp.ledger().badges();
    let earned: Vec<&crate::badges::Badge> = crate::badges::BADGES
        .iter()
        .filter(|b| have.contains(b.id))
        .take(3)
        .collect();
    let mut x = r.right() - 4.0;
    for b in earned.iter().rev() {
        x -= 36.0;
        crate::shell::badges_ui::medal(f, Rect::new(x, r.y + 2.0, 36.0, 36.0), b, true);
        x -= 8.0;
    }
    if !earned.is_empty() {
        let bl = f.lay_out(
            "Latest badges",
            &Style::body(13.0, kit::subtle()).weight(500),
            None,
        );
        f.put_text(&bl, x - bl.width - 6.0, r.y + (r.h - bl.height) / 2.0);
    }
}

// ── Drawn with friends, In the cloud ──

/// The buttons that start or join a session.
const TOGETHER: &str = "Live collaboration";

fn together_on(s: &State) -> bool {
    crate::shell::features::on(&s.settings, crate::shell::features::TOGETHER)
}

/// A row's heading's height, and a tile's.
const SECTION_HEAD: f32 = 44.0;
const TILE_H: f32 = 196.0;
/// The most tiles in a row.
const TILES: usize = 4;

/// The projects drawn with friends whose files are still here.
fn friends_list(_s: &State) -> Vec<crate::drawn_together::Entry> {
    crate::drawn_together::load()
        .into_iter()
        .filter(|e| e.path.exists())
        .take(TILES)
        .collect()
}

/// A row's heading, and a quiet line beside it (empty: none).
fn row_head(f: &mut Frame, r: Rect, title: &str, sub: &str) {
    let t = f.theme();
    let l = f.lay_out(title, &Style::display(20.0, t.ink).weight(800), None);
    f.put_text(&l, r.x, r.y + (32.0 - l.height) / 2.0);
    if !sub.is_empty() {
        kit::put_line(
            f,
            sub,
            r.x + l.width + 14.0,
            r.y + (32.0 - 18.0) / 2.0 + 2.0,
            13.0,
            kit::subtle(),
            500,
            None,
        );
    }
}

/// Where tile `i` of a row goes (`narrow`: two to a row's width).
fn tile_rect(r: Rect, i: usize, narrow: bool) -> Rect {
    let n = if narrow { 2 } else { TILES };
    let gap = 20.0;
    let w = (r.w - gap * (n - 1) as f32) / n as f32;
    Rect::new(r.x + i as f32 * (w + gap), r.y + SECTION_HEAD, w, TILE_H)
}

/// A project's tile: its picture (a placeholder without one), its name and a line under it.
/// Whether it was clicked.
fn project_tile(
    f: &mut Frame,
    name: &str,
    tr: Rect,
    title: &str,
    line: &str,
    thumb: Option<&listing::Thumb>,
    icon: Option<&str>,
) -> bool {
    let t = f.theme();
    card(f, tr);
    let res = hit(f, name, tr, &format!("Open {title}"), Role::Button);
    if res.hovered {
        f.put(
            Quad::rect(
                tr.x,
                tr.y,
                tr.w,
                tr.h,
                crate::shell::header::mix(t.card, t.ink, 0.04),
            )
            .radius(20.0),
        );
    }
    let pic = Rect::new(tr.x + 12.0, tr.y + 12.0, tr.w - 24.0, tr.h - 24.0 - 52.0);
    match (thumb, icon) {
        (Some(_), _) => kit::thumb(f, name, pic, thumb, 12.0),
        (None, icon) => {
            f.put(
                Quad::rect(
                    pic.x,
                    pic.y,
                    pic.w,
                    pic.h,
                    crate::shell::header::mix(t.paper, t.ink, 0.05),
                )
                .radius(12.0),
            );
            if let Some(icon) = icon {
                f.icon(
                    icon,
                    pic.x + (pic.w - 36.0) / 2.0,
                    pic.y + (pic.h - 36.0) / 2.0,
                    36.0,
                    kit::subtle(),
                );
            }
        }
    }
    let l = f.lay_out(
        title,
        &Style::body(15.0, t.ink).weight(700),
        Some(tr.w - 28.0),
    );
    f.put_text(&l, tr.x + 14.0, pic.bottom() + 10.0);
    kit::put_line(
        f,
        line,
        tr.x + 14.0,
        pic.bottom() + 12.0 + l.height,
        12.5,
        kit::subtle(),
        500,
        Some(tr.w - 28.0),
    );
    res.clicked
}

/// The row's quiet card when it has nothing yet: what it's for, and a way in.
fn empty_tile(f: &mut Frame, name: &str, tr: Rect, title: &str, text: &str, button: &str) -> bool {
    let t = f.theme();
    f.put(
        Quad::rect(tr.x, tr.y, tr.w, tr.h, [0.0; 4])
            .radius(20.0)
            .border(1.5, crate::shell::header::mix(t.paper, t.ink, 0.12)),
    );
    let x = tr.x + 22.0;
    let mut y = tr.y + 22.0;
    let l = f.lay_out(
        title,
        &Style::body(16.0, t.ink).weight(700),
        Some(tr.w - 44.0),
    );
    f.put_text(&l, x, y);
    y += l.height + 6.0;
    let tl = f.lay_out(
        text,
        &Style::body(13.0, kit::subtle()).weight(500),
        Some(tr.w - 44.0),
    );
    f.put_text(&tl, x, y);
    let bw = kit::pill_width(f, button);
    kit::pill(
        f,
        name,
        Rect::new(x, tr.bottom() - 22.0 - 44.0, bw, 44.0),
        button,
        Kind::Secondary,
        true,
    )
}

const FRIENDS_ICON: &str = "M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z M2 21c0-4 3-6 7-6s7 2 7 6 M17 11a3 3 0 1 0 0-6 M19 15c2 .6 3 2.4 3 6";
const CLOUD_ICON: &str = "M7 18a5 5 0 0 1-.5-10A6 6 0 0 1 18 9a4.5 4.5 0 0 1 0 9z";

/// "Drawn with friends": the projects worked on in Live collaboration, who with, and a way to
/// start or join another session; with none yet, a card that says what it's for.
fn friends_row(
    f: &mut Frame,
    r: Rect,
    s: &mut State,
    list: &[crate::drawn_together::Entry],
    narrow: bool,
) {
    row_head(f, r, "Drawn with friends", "");
    if list.is_empty() {
        let tr = tile_rect(r, 0, narrow);
        let tr = Rect::new(
            tr.x,
            tr.y,
            if narrow { r.w } else { tr.w * 2.0 + 20.0 },
            tr.h,
        );
        if empty_tile(
            f,
            "hub/home/together-start",
            tr,
            "Draw with friends",
            "Start a session and send its invite: you draw on one canvas at once, each on your own layers. The projects you draw together show here.",
            TOGETHER,
        ) {
            crate::shell::together_start::show(s);
        }
        return;
    }
    let bw = kit::pill_width(f, TOGETHER);
    if together_on(s)
        && kit::pill(
            f,
            "hub/home/together-again",
            Rect::new(r.right() - bw, r.y - 2.0, bw, 36.0),
            TOGETHER,
            Kind::Secondary,
            true,
        )
    {
        crate::shell::together_start::show(s);
    }
    let recent = s.home.data.clone().unwrap_or_default().recent;
    let now = std::time::SystemTime::now();
    let n = if narrow { 2 } else { TILES };
    for (i, e) in list.iter().take(n).enumerate() {
        let tr = tile_rect(r, i, narrow);
        let thumb = recent
            .iter()
            .find(|p| p.path == e.path)
            .and_then(|p| p.thumb.clone());
        let when = listing::ago(
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(e.at),
            now,
        );
        let with = match e.with.len() {
            0 => String::new(),
            1 => format!("with {} · ", e.with[0]),
            2 => format!("with {} and {} · ", e.with[0], e.with[1]),
            k => format!("with {} and {} more · ", e.with[0], k - 1),
        };
        if project_tile(
            f,
            &format!("hub/home/together/{i}"),
            tr,
            &e.name,
            &format!("{with}{when}"),
            thumb.as_ref(),
            Some(FRIENDS_ICON),
        ) {
            s.actions.push(Action::File(format!(
                "{}{}",
                files::OPEN_RECENT,
                e.path.to_string_lossy()
            )));
        }
    }
}

/// "In the cloud": the account's projects in the cloud (one already on this computer opens
/// from its file, else the Cloud projects window brings it down); signed out, a way in.
fn cloud_row(
    f: &mut Frame,
    r: Rect,
    s: &mut State,
    list: Option<&[crate::cloud_saves::Project]>,
    narrow: bool,
) {
    let linked = s.account.linked;
    let sub = match list {
        Some(l) if !l.is_empty() => format!("{} saved there", l.len()),
        _ => String::new(),
    };
    row_head(f, r, "In the cloud", &sub);
    let empty =
        |f: &mut Frame, s: &mut State, title: &str, text: &str, button: &str, signed: bool| {
            let tr = tile_rect(r, 0, narrow);
            let tr = Rect::new(
                tr.x,
                tr.y,
                if narrow { r.w } else { tr.w * 2.0 + 20.0 },
                tr.h,
            );
            if empty_tile(f, "hub/home/cloud-empty", tr, title, text, button) {
                if signed {
                    crate::shell::cloud_ui::open_window(s);
                } else {
                    s.dialogs.settings.open = true;
                    s.dialogs.settings.section = crate::shell::dialogs::SECTIONS
                        .iter()
                        .position(|x| *x == crate::shell::account_ui::SECTION)
                        .unwrap_or(0);
                }
            }
        };
    if !linked {
        empty(
            f,
            s,
            "Your projects, on any computer",
            "Sign in and your saved projects are kept in the cloud, with their versions, ready to open wherever you draw.",
            "Sign in",
            false,
        );
        return;
    }
    let Some(list) = list else {
        kit::put_line(
            f,
            "Getting your projects…",
            r.x,
            r.y + SECTION_HEAD + 8.0,
            13.0,
            kit::subtle(),
            500,
            None,
        );
        return;
    };
    if list.is_empty() {
        empty(
            f,
            s,
            "Nothing in the cloud yet",
            "Projects you save are backed up here with their versions, so you can open them on another computer.",
            "Cloud projects",
            true,
        );
        return;
    }
    let mut by_time: Vec<&crate::cloud_saves::Project> = list.iter().collect();
    by_time.sort_by_key(|p| std::cmp::Reverse(p.latest.as_ref().map_or(0, |v| v.created_at)));
    let now = std::time::SystemTime::now();
    let n = if narrow { 2 } else { TILES };
    for (i, p) in by_time.into_iter().take(n).enumerate() {
        let tr = tile_rect(r, i, narrow);
        let here = crate::shell::cloud_ui::local_file(&p.id);
        let when = p.latest.as_ref().map_or_else(String::new, |v| {
            listing::ago(
                std::time::UNIX_EPOCH + std::time::Duration::from_millis(v.created_at),
                now,
            )
        });
        let device = p
            .latest
            .as_ref()
            .map(|v| v.device.clone())
            .filter(|d| !d.is_empty())
            .map_or_else(String::new, |d| format!(" on {d}"));
        let line = if here.is_some() {
            format!("Saved {when}{device} · on this computer")
        } else {
            format!("Saved {when}{device}")
        };
        let recent = s.home.data.clone().unwrap_or_default().recent;
        let thumb = here
            .as_ref()
            .and_then(|h| recent.iter().find(|x| &x.path == h))
            .and_then(|x| x.thumb.clone());
        if project_tile(
            f,
            &format!("hub/home/cloud/{i}"),
            tr,
            &p.name,
            &line,
            thumb.as_ref(),
            Some(CLOUD_ICON),
        ) {
            match here {
                Some(path) => s.actions.push(Action::File(format!(
                    "{}{}",
                    files::OPEN_RECENT,
                    path.to_string_lossy()
                ))),
                None => crate::shell::cloud_ui::open_window(s),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::Engine;
    use crate::shell::features;
    use krayumi_gpu::NoAtlas;
    use krayumi_ui::ui::Ui;

    /// `draw` built, then the button called `label` clicked: whether there was one.
    fn click(s: &mut State, label: &str, mut draw: impl FnMut(&mut Frame, &mut State)) -> bool {
        krayumi_ui::ui::keep_names(true);
        let mut ui = Ui::new(1.0);
        ui.a11y_wanted = true;
        ui.text.wait_for_fonts();
        let mut pass = |ui: &mut Ui, s: &mut State| {
            ui.pass(&mut NoAtlas, 1440.0, 900.0, |f| {
                draw(f, s);
            });
        };
        pass(&mut ui, s);
        let Some(r) = ui
            .nodes()
            .iter()
            .find(|n| n.name == label && n.rect.w > 0.0)
            .map(|n| n.rect)
        else {
            return false;
        };
        ui.pointer_moved(r.x + r.w / 2.0, r.y + r.h / 2.0);
        ui.pointer_button(true);
        pass(&mut ui, s);
        ui.pointer_button(false);
        pass(&mut ui, s);
        true
    }

    fn home() -> State {
        let mut s = State::blank(crate::settings::Settings::default());
        s.home.show();
        s
    }

    fn row(list: Vec<crate::drawn_together::Entry>) -> impl FnMut(&mut Frame, &mut State) {
        move |f, s| {
            let r = Rect::new(40.0, 40.0, 1200.0, SECTION_HEAD + TILE_H);
            friends_row(f, r, s, &list, false);
        }
    }

    /// Each way in from Home (the top, beside the projects drawn with friends, and the card
    /// when there are none) asks first: Host or Join. No canvas opens before one is picked.
    #[test]
    fn home_always_has_a_way_to_draw_together_that_asks_host_or_join() {
        let drawn = vec![crate::drawn_together::Entry {
            path: "/p/a.krayumi".into(),
            name: "A".into(),
            with: vec!["Ana".into()],
            at: 1,
        }];
        let top = |f: &mut Frame, s: &mut State| {
            build(f, Rect::new(0.0, 0.0, 1440.0, 900.0), s);
        };
        for (what, n) in [("the top", 0), ("the row", 1), ("the empty card", 2)] {
            let mut s = home();
            let there = match n {
                0 => click(&mut s, TOGETHER, top),
                1 => click(&mut s, TOGETHER, row(drawn.clone())),
                _ => click(&mut s, TOGETHER, row(Vec::new())),
            };
            assert!(there, "{what}: a button");
            assert!(s.together.start.open, "{what}: the window that asks");
            assert!(
                s.actions.is_empty() && s.home.shown && !s.together.open,
                "{what}: nothing opened yet"
            );
        }
    }

    /// Hosting with unsaved work open behind Home: "Save first?" cancelled stays on Home,
    /// and no session starts later by itself. Without any, the canvas picked is made and
    /// the session starts on it.
    #[test]
    fn hosting_waits_for_its_canvas() {
        let host = |s: &mut State, e: &mut Engine| {
            crate::shell::together_start::show(s);
            s.together.start.open = false;
            s.together.start.next = Some(crate::shell::together_start::Next::Host);
            e.apply(s, &crate::shell::home::new_action(320, 200, 24));
        };
        let mut s = home();
        let mut e = Engine::new(64, 64);
        e.together.offline = true;
        e.together.identity = Some(krayumi_share::Identity::generate());
        s.together.name = "Ana".into();
        s.project.unsaved = true;
        host(&mut s, &mut e);
        assert!(s.home.shown && s.project.asking.is_some(), "it asks first");
        e.tick(&mut s, std::time::Instant::now());
        assert!(!s.together.busy, "nothing starts while it asks");
        e.apply(&mut s, &Action::File(files::CONFIRM_CANCEL.into()));
        e.tick(&mut s, std::time::Instant::now());
        assert!(s.home.shown && !s.together.busy && s.together.start.next.is_none());

        s.project.unsaved = false;
        host(&mut s, &mut e);
        e.tick(&mut s, std::time::Instant::now());
        assert!(!s.home.shown, "the canvas");
        assert_eq!((e.painter.width(), e.painter.height()), (320, 200));
        assert!(
            (s.together.busy || s.together.live()) && s.together.open,
            "hosting, with the code's window up"
        );
        crate::shell::engine::together::leave(&mut e, &mut s, None);
    }

    /// Someone who turned the extra off isn't shown its buttons; the card is still a way in,
    /// and turns it on (its window hangs from the header's button).
    #[test]
    fn turned_off_its_buttons_go_and_the_card_turns_it_on() {
        let mut s = home();
        features::set(&mut s.settings, features::TOGETHER, false);
        let entry = crate::drawn_together::Entry::default();
        assert!(!click(&mut s, TOGETHER, row(vec![entry])));
        assert!(click(&mut s, TOGETHER, row(Vec::new())));
        assert!(together_on(&s));
    }
}
