//! The hub's simpler pages: Projects, Practice, Learn, Progress. Each shows its parts as
//! roomy cards, built from the parts the app already had (the start page's cards, the Drills
//! and lessons window's courses, prompt and report).

use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::home_page::{next_challenge, open_drills};
use super::{card, eyebrow, margins, page_head};
use crate::shell::engine::drills as dr;
use crate::shell::engine::files;
use crate::shell::kit;
use crate::state::{Action, State};

/// Draws `content_h` of content in `view`, scrolling when it's taller (the wheel and the bar);
/// `draw` gets the top of the content.
pub fn scrolled(
    f: &mut Frame,
    key: &str,
    view: Rect,
    content_h: f32,
    draw: impl FnOnce(&mut Frame, f32),
) {
    let max = (content_h - view.h).max(0.0);
    let free = !f.any_open();
    let off = f.glide_scroll(key, view, max, free);
    let start = f.here();
    f.reach_only_in(view, |f| draw(f, view.y - off));
    f.clip_from(
        start,
        Rect::new(view.x - 40.0, view.y, view.w + 80.0, view.h),
    );
    if max > 0.0 {
        let t = f.theme();
        f.scroll_bar(
            key,
            Rect::new(view.right() + 24.0, view.y, 4.0, view.h),
            view.h,
            max,
            krayumi_ui::theme::alpha(t.ink, 0.25),
            24.0,
        );
    }
}

// ── Projects ──────────────────────────────────────────────────────────────────────────

/// Every project: unsaved work found, New, starters, Recent and the gallery (the start
/// page's cards as they were, now on their own page).
pub fn projects(f: &mut Frame, area: Rect, s: &mut State) {
    let m = margins(area);
    let (head, right) = page_head(f, m, "Projects", "Everything in your Krayumi folder.", s);
    let ow = kit::pill_width(f, "Open a file…") + 12.0;
    let nw = kit::pill_width(f, "+ New") + 12.0;
    let y = head.y + (head.h - 44.0) / 2.0;
    if kit::pill(
        f,
        "hub/projects/new",
        Rect::new(right - nw, y, nw, 44.0),
        "+ New",
        Kind::Primary,
        true,
    ) {
        s.dialogs.new_project.show(&s.settings);
    }
    if kit::pill(
        f,
        "hub/projects/open",
        Rect::new(right - nw - 10.0 - ow, y, ow, 44.0),
        "Open a file…",
        Kind::Secondary,
        true,
    ) {
        s.actions.push(Action::File(files::OPEN.into()));
    }
    let top = head.bottom() + 28.0;
    crate::shell::home::cards(
        f,
        Rect::new(m.x, top, m.w, (m.bottom() - top).max(0.0)),
        area,
        s,
        true,
    );
}

// ── Practice ──────────────────────────────────────────────────────────────────────────

/// A card with a title and a line, and a button; whether the button was pressed.
#[allow(clippy::too_many_arguments)]
fn offer(
    f: &mut Frame,
    name: &str,
    r: Rect,
    label: &str,
    title: &str,
    line: &str,
    button: &str,
    primary: bool,
) -> bool {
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
    y += l.height + 8.0;
    kit::put_line(f, line, x, y, 13.0, kit::subtle(), 500, Some(r.w - 52.0));
    let bw = kit::pill_width(f, button) + 20.0;
    kit::pill(
        f,
        name,
        Rect::new(x, r.bottom() - 24.0 - 40.0, bw, 40.0),
        button,
        if primary {
            Kind::Primary
        } else {
            Kind::Secondary
        },
        true,
    )
}

/// Cards in a row that wraps (one a row on a narrow page).
fn grid(m: Rect, n: usize, cols: usize, h: f32, y: f32, gap: f32) -> Vec<Rect> {
    let cols = cols.max(1);
    let cw = (m.w - (cols - 1) as f32 * gap) / cols as f32;
    (0..n)
        .map(|i| {
            Rect::new(
                m.x + (i % cols) as f32 * (cw + gap),
                y + (i / cols) as f32 * (h + gap),
                cw,
                h,
            )
        })
        .collect()
}

pub fn practice(f: &mut Frame, area: Rect, s: &mut State) {
    let m = margins(area);
    let (head, _) = page_head(f, m, "Practice", "A few minutes a day.", s);
    let cols = if m.w < 700.0 {
        1
    } else if m.w < 1000.0 {
        2
    } else {
        3
    };
    let gap = 28.0;
    let view = Rect::new(
        m.x,
        head.bottom() + 36.0,
        m.w,
        (m.bottom() - head.bottom() - 36.0).max(0.0),
    );
    let today_rows = 3usize.div_ceil(cols);
    let any_rows = 3usize.div_ceil(cols);
    let card_h = 224.0;
    let total = 30.0 + today_rows as f32 * (card_h + gap) + 30.0 + any_rows as f32 * (card_h + gap);
    let mins = s.settings.warmup_minutes;
    scrolled(f, "hub/practice/scroll", view, total, |f, y0| {
        let t = f.theme();
        let mut y = y0;
        let l = f.lay_out("Today", &Style::display(20.0, t.ink).weight(800), None);
        f.put_text(&l, m.x, y);
        y += 30.0;
        let r = grid(m, 3, cols, card_h, y, gap);
        if offer(
            f,
            "hub/practice/warm",
            r[0],
            "Warm-up",
            &format!("{mins} minutes, weak spots first"),
            "Scored rounds of lines, curves and shapes.",
            "Start",
            true,
        ) {
            s.actions.push(Action::Other(dr::WARM.into()));
        }
        if offer(
            f,
            "hub/practice/picture",
            r[1],
            "Today's picture",
            "Draw from today's reference",
            "Free to use, credit kept.",
            "Draw it",
            false,
        ) {
            s.actions.push(Action::Other(dr::DAILY.into()));
        }
        // today's idea itself (made here, offline, the same for everyone that day)
        let idea = crate::shell::prompts_ui::todays(s);
        if offer(
            f,
            "hub/practice/idea",
            r[2],
            "Today's idea",
            &idea.what(),
            &idea.rules(),
            "Draw it",
            false,
        ) {
            s.actions
                .push(Action::Other(crate::shell::prompts_ui::START.into()));
        }
        if !s.prompts.note.is_empty() {
            let note = s.prompts.note.clone();
            kit::put_line(
                f,
                &note,
                r[2].x,
                r[2].bottom() + 8.0,
                12.5,
                kit::subtle(),
                500,
                Some(r[2].w),
            );
        }
        y += today_rows as f32 * (card_h + gap);
        let l = f.lay_out("Any time", &Style::display(20.0, t.ink).weight(800), None);
        f.put_text(&l, m.x, y);
        y += 30.0;
        let r = grid(m, 3, cols, card_h, y, gap);
        if offer(
            f,
            "hub/practice/timed",
            r[0],
            "Timed and gesture",
            "Quick poses from photos",
            "30 seconds to 5 minutes a pose.",
            "Start a session",
            false,
        ) {
            s.actions.push(Action::Other(dr::GESTURE.into()));
        }
        if offer(
            f,
            "hub/practice/drills",
            r[1],
            "Drills",
            "Scored rounds",
            "Straight lines, ellipses, boxes in perspective, hatching.",
            "Pick a drill",
            false,
        ) {
            open_drills(s, 0);
        }
        let challenge = next_challenge(s)
            .map(|c| c.0)
            .unwrap_or_else(|| "All done for today".into());
        if offer(
            f,
            "hub/practice/challenges",
            r[2],
            "Today's challenges",
            &challenge,
            "XP for each, a bonus for all three.",
            "See them",
            false,
        ) {
            s.hub.go(super::Page::Progress);
        }
    });
}

// ── Learn ─────────────────────────────────────────────────────────────────────────────

pub fn learn(f: &mut Frame, area: Rect, s: &mut State) {
    let m = margins(area);
    let (head, _) = page_head(f, m, "Learn", "Courses and lessons, at your own pace.", s);
    let view = Rect::new(
        m.x,
        head.bottom() + 32.0,
        m.w,
        (m.bottom() - head.bottom() - 32.0).max(0.0),
    );
    // the course under way, at the top
    let mut acts: Vec<Action> = Vec::new();
    let key = "hub/learn/scroll";
    let content_h = f.value("hub/learn/h", view.h);
    scrolled(f, key, view, content_h, |f, y0| {
        let mut y = y0;
        if let Some((id, name, done, total, next)) = super::home_page::course_now(s) {
            let r = Rect::new(m.x, y, m.w, 124.0);
            card(f, r);
            let t = f.theme();
            let x = r.x + 28.0;
            eyebrow(f, "Continue your course", x, r.y + 24.0);
            let l = f.lay_out(&name, &Style::display(20.0, t.ink).weight(800), None);
            f.put_text(&l, x, r.y + 44.0);
            super::bar(
                f,
                Rect::new(x, r.y + 84.0, (r.w * 0.35).min(320.0), 6.0),
                done as f32 / total.max(1) as f32,
                t.ink,
            );
            kit::put_line(
                f,
                &format!("{done} of {total} steps"),
                x + (r.w * 0.35).min(320.0) + 14.0,
                r.y + 78.0,
                13.0,
                kit::subtle(),
                500,
                None,
            );
            if !next.is_empty() && r.w > 640.0 {
                let nl = format!("Next: {next}");
                let w = f
                    .lay_out(&nl, &Style::body(13.0, kit::subtle()).weight(500), None)
                    .width;
                kit::put_line(
                    f,
                    &nl,
                    r.right() - 28.0 - w,
                    r.y + 34.0,
                    13.0,
                    kit::subtle(),
                    500,
                    None,
                );
            }
            let bw = kit::pill_width(f, "Open the course") + 16.0;
            if kit::pill(
                f,
                "hub/learn/continue",
                Rect::new(r.right() - 28.0 - bw, r.y + 64.0, bw, 40.0),
                "Open the course",
                Kind::Primary,
                true,
            ) {
                s.courses.open = Some(id);
            }
            y += r.h + 36.0;
        }
        // every course and the lessons (the Drills and lessons window's Courses tab)
        let h = crate::shell::courses_ui::tab(f, m.x, y, m.w.min(900.0), s, &mut acts);
        y += h + 24.0;
        let lw = kit::pill_width(f, "Browse single lessons") + 16.0;
        if kit::pill(
            f,
            "hub/learn/lessons",
            Rect::new(m.x, y, lw, 40.0),
            "Browse single lessons",
            Kind::Secondary,
            true,
        ) {
            open_drills(s, 1);
        }
        y += 60.0;
        f.set_value("hub/learn/h", y - y0);
    });
    s.actions.extend(acts);
}

// ── Progress ──────────────────────────────────────────────────────────────────────────

pub fn progress(f: &mut Frame, area: Rect, s: &mut State) {
    let m = margins(area);
    let (head, right) = page_head(
        f,
        m,
        "Progress",
        "Only you see this, unless you share your profile.",
        s,
    );
    let ew = kit::pill_width(f, "Edit profile") + 12.0;
    if kit::pill(
        f,
        "hub/progress/profile",
        Rect::new(right - ew, head.y + (head.h - 44.0) / 2.0, ew, 44.0),
        "Edit profile",
        Kind::Secondary,
        true,
    ) {
        crate::shell::profile_ui::open(s);
    }
    let view = Rect::new(
        m.x,
        head.bottom() + 32.0,
        m.w,
        (m.bottom() - head.bottom() - 32.0).max(0.0),
    );
    let two = m.w >= 860.0;
    let cw = if two { (m.w - 28.0) / 2.0 } else { m.w };
    let content_h = f.value("hub/progress/h", view.h);
    let mut acts: Vec<Action> = Vec::new();
    scrolled(f, "hub/progress/scroll", view, content_h, |f, y0| {
        let t = f.theme();
        let mut y = y0;
        // the level, and today's challenges (as tall as the list needs)
        let top_h = (60.0 + crate::shell::xp_ui::list_h(s) + 28.0).max(200.0);
        let lr = Rect::new(m.x, y, cw, top_h);
        card(f, lr);
        let level = s.xp.ledger().level();
        let x = lr.x + 28.0;
        let l = f.lay_out(
            &format!("Level {}", level.level),
            &Style::display(26.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, x, lr.y + 28.0);
        super::bar(
            f,
            Rect::new(x, lr.y + 80.0, lr.w - 56.0, 8.0),
            level.into as f32 / level.step.max(1) as f32,
            t.coral,
        );
        kit::put_line(
            f,
            &format!(
                "{} of {} XP to level {}",
                level.into,
                level.step,
                level.level + 1
            ),
            x,
            lr.y + 98.0,
            13.0,
            kit::subtle(),
            500,
            None,
        );
        let bw = kit::pill_width(f, "All badges") + 16.0;
        if kit::pill(
            f,
            "hub/progress/badges",
            Rect::new(x, lr.bottom() - 28.0 - 40.0, bw, 40.0),
            "All badges",
            Kind::Secondary,
            true,
        ) {
            s.xp.badges_open = true;
        }
        let cr = if two {
            Rect::new(m.x + cw + 28.0, y, cw, top_h)
        } else {
            Rect::new(m.x, y + top_h + 28.0, cw, top_h)
        };
        card(f, cr);
        let cx = cr.x + 28.0;
        let hl = f.lay_out(
            "Today's challenges",
            &Style::display(19.0, t.ink).weight(800),
            None,
        );
        f.put_text(&hl, cx, cr.y + 24.0);
        crate::shell::xp_ui::list(f, Rect::new(cx, cr.y + 60.0, cr.w - 56.0, cr.h - 72.0), s);
        y += if two {
            top_h + 28.0
        } else {
            2.0 * (top_h + 28.0)
        };
        // drawing time
        let dh = crate::shell::home::drawtime_h(s);
        if dh > 0.0 {
            let dr_ = Rect::new(m.x, y, m.w, dh);
            card(f, dr_);
            crate::shell::home::drawtime_card(f, dr_.inset(28.0), s);
            y += dh + 28.0;
        }
        // the monthly report (Drills and lessons › Progress's), its card as tall as it was
        let last_h = f.value("hub/progress/report_h", 320.0);
        card(f, Rect::new(m.x, y, m.w, last_h));
        let h = crate::shell::reports_ui::block(f, m.x + 28.0, y + 14.0, m.w - 56.0, s, &mut acts);
        f.set_value("hub/progress/report_h", h + 42.0);
        y += h + 42.0 + 40.0;
        f.set_value("hub/progress/h", y - y0);
    });
    s.actions.extend(acts);
}
