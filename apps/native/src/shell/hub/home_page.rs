//! Home: where you left off, and today's few things (the "9A" design).
//!
//! The last project, large, with Open; three cards (today's challenge, the warm-up, your
//! course); a quiet line for the monthly report and the latest badges. Nothing else: the
//! rest has its own page in the menu.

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
    match step {
        packs::CourseStep::Lesson(id) => crate::shell::drills_ui::lesson_title(id),
        packs::CourseStep::Drill { id, .. } => drills::drill(id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| id.clone()),
    }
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
    let total = cont_h + gap + three_h + gap + 40.0;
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
