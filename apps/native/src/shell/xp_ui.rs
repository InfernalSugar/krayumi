//! XP and levels in the app (S17-T22, the ledger in [`crate::xp`]):
//!
//! - **The bar** ([`bar`]): a slim level bar in the header, left of Undo: the level, and how
//!   far to the next. Resting the pointer on it shows the total and today's XP by source.
//! - **Levelling up** ([`party`]): a small card under the header, gone after a few seconds or
//!   at a click. Never in the way, never a sound.
//! - **In the background** ([`tick`]): awards from the app go in the ledger, drawing time
//!   (S17-T23: [`xp::ActiveClock`], lenient about pauses) turns into XP a minute at a time, a dot
//!   on the bar saying whether it counts, and waiting XP goes to krayumi.com (shortly after it's
//!   earned, then every few minutes) while the app is linked to an account.
//! - Settings › General › *Show XP and levels* hides the bar and the cheer; XP still counts.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::challenges::{self, Daily, Event};
use crate::shell::engine::drawtime;
use crate::state::State;
use crate::xp::{self, Added, Ledger, Problem, Reply};

/// The bar's width in the header.
pub const BAR_W: f32 = 92.0;
/// XP goes up this long after it's earned (awards close together go at once)…
const SEND_AFTER: Duration = Duration::from_secs(20);
/// …and the account's level is asked for this often (another computer's XP shows).
const SEND_EVERY: Duration = Duration::from_secs(5 * 60);
/// Drawing time is looked at this often.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// The ledger is written at most this often (and at quitting).
const SAVE_EVERY: Duration = Duration::from_secs(30);
/// The level-up card shows this long.
const PARTY_FOR: Duration = Duration::from_secs(6);

type Job = Arc<Mutex<Option<(u64, Result<Reply, Problem>)>>>;
/// A profile picture or border on its way (S17-T26): krayumi.com's answer, when it has one.
pub type ProfileJob = Arc<Mutex<Option<Result<(), String>>>>;

#[derive(Debug, Clone, Default)]
pub struct XpUi {
    ledger: Option<Ledger>,
    dirty: bool,
    saved_at: Option<Instant>,
    looked_at: Option<Instant>,
    job: Option<Job>,
    /// when XP next goes to the website
    send_at: Option<Instant>,
    /// what the last send said (Settings › Account shows it)
    pub note: String,
    /// a level reached or a challenge done: its title and line, shown from then
    pub party: Option<(String, String, Instant)>,
    /// today's challenges (S17-T24), read from `challenges.json` the first time
    pub daily: Option<Daily>,
    daily_dirty: bool,
    /// today's drawing minutes last told to the challenges
    minutes_seen: u32,
    /// the challenges' card under the level bar is open
    pub show_challenges: bool,
    /// the Badges window is open (S17-T25)
    pub badges_open: bool,
    /// the profile picture or border being sent (S17-T26): what krayumi.com said, when it has
    pub profile_job: Option<ProfileJob>,
    /// what the last one said
    pub profile_note: String,
    /// the pointer was on the bar last pass (practice notices a look once per visit)
    hovered: bool,
    /// active drawing time (S17-T23)
    pub clock: xp::ActiveClock,
    /// the canvas's card last pass (its presses are the engine's to count)
    pub canvas: Rect,
}

impl XpUi {
    /// The ledger (read from `xp.json` the first time; checks start empty).
    pub fn ledger(&mut self) -> &mut Ledger {
        self.ledger.get_or_insert_with(|| {
            if cfg!(test) {
                Ledger::default()
            } else {
                xp::load()
            }
        })
    }

    /// A ledger given (previews and checks).
    pub fn with(ledger: Ledger) -> XpUi {
        XpUi {
            ledger: Some(ledger),
            ..Default::default()
        }
    }
}

/// Each pass: awards put in, drawing time turned into XP, the website's answer taken, XP sent
/// when it's due.
pub fn tick(f: &mut Frame, s: &mut State) {
    let now = Instant::now();
    let now_ms = crate::subscription::now_ms();
    let earned = xp::take_earned();
    let linked = s.account.linked;
    let x = &mut s.xp;
    let l = x.ledger.get_or_insert_with(|| {
        if cfg!(test) {
            Ledger::default()
        } else {
            xp::load()
        }
    });
    let mut changed = false;
    for e in earned {
        if let Added::Kept(_) = l.add(e) {
            changed = true;
            let due = now + SEND_AFTER;
            x.send_at = Some(x.send_at.map_or(due, |t| t.min(due)));
        }
    }
    // active drawing time (S17-T23): what the window saw is activity (a press off the
    // canvas, the wheel, keys but undo and redo; the canvas's own presses and the actions
    // come from the engine), then the time counted a few seconds at a time
    let t = drawtime::clock();
    if !s.home.shown {
        let p = f.pointer();
        let on_canvas =
            x.canvas.contains(p.x, p.y) && !s.canvas_ui.iter().any(|r| r.contains(p.x, p.y));
        let keys = f
            .keys()
            .iter()
            .any(|k| !(k.ctrl && matches!(k.name.as_str(), "z" | "Z" | "y" | "Y")));
        if (p.pressed && !on_canvas) || p.scroll != 0.0 || keys {
            x.clock.act(t);
        }
    }
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    x.clock.wall(t, wall);
    if x.looked_at.is_none_or(|w| now - w >= LOOK_EVERY) || !x.clock.running(t) {
        x.looked_at = Some(now);
        let secs = x.clock.tick(t);
        // (Settings › General's Count my drawing time off: no XP from time)
        if s.settings.drawing_time && secs > 0.0 {
            l.active(&drawtime::key(drawtime::today()), secs, now_ms);
            changed = true;
        }
    }
    // (no wake for it: idle time up to the pause is counted at the next pass)
    // daily challenges (S17-T24): today's set, moved on by what happened
    let day = drawtime::key(drawtime::today());
    let d = x.daily.get_or_insert_with(|| {
        if cfg!(test) {
            Daily::default()
        } else {
            challenges::load()
        }
    });
    if d.tried.is_empty() {
        // (the brushes in hand when challenges began aren't new)
        d.tried.insert(s.brush_id.clone());
        x.daily_dirty = true;
    }
    let can = challenges::Can {
        minutes: s.settings.drawing_time,
        practice_left: practice_left(&s.settings),
    };
    if d.refresh(&day, &can) {
        x.daily_dirty = true;
    }
    let mut events = xp::take_notes();
    let minutes = l.minutes_on(&day);
    if minutes != x.minutes_seen {
        x.minutes_seen = minutes;
        events.push(Event::Minutes(minutes));
    }
    let mut cheer = None;
    for ev in &events {
        let fin = d.apply(ev, &day);
        for (tier, text) in &fin.slots {
            xp::earn(
                xp::Source::Challenge,
                tier.xp(),
                text,
                Some(&format!("{day}:{}", tier.id())),
            );
            cheer = Some((
                "Challenge done!".to_string(),
                format!("{text} · +{} XP", tier.xp()),
            ));
            x.daily_dirty = true;
        }
        if fin.bonus {
            xp::earn(
                xp::Source::Challenge,
                challenges::BONUS_XP,
                "All three daily challenges",
                Some(&format!("{day}:all")),
            );
            let (n, _) = d.streak(&day);
            cheer = Some((
                "All three done!".to_string(),
                format!(
                    "+{} XP · {n} {} in a row",
                    challenges::BONUS_XP,
                    if n == 1 { "day" } else { "days" }
                ),
            ));
        }
    }
    if let Some((a, b)) = cheer
        && s.settings.show_xp
    {
        x.party = Some((a, b, now));
    }
    // the website's answer
    if let Some(job) = x.job.clone() {
        let done = job.lock().ok().and_then(|mut g| g.take());
        match done {
            Some((linked_at, res)) => {
                x.job = None;
                match res {
                    Ok(r) => {
                        let fresh = l.site.as_ref().is_none_or(|s| s.linked_at != linked_at);
                        let more = l.pending.len() > r.taken.len() + r.refused.len();
                        l.took(&r, linked_at);
                        // (all three done on another computer: the streak knows)
                        if let Some(d) = x.daily.as_mut()
                            && d.merge_days(&r.challenge_days)
                        {
                            x.daily_dirty = true;
                        }
                        // (the account's level and badges, first seen: as they stand, no party)
                        if fresh {
                            let _ = l.level_up();
                            let all = l.badges();
                            l.seen_badges.extend(all);
                        }
                        x.note = String::new();
                        x.send_at = Some(now + if more { SEND_AFTER } else { SEND_EVERY });
                    }
                    Err(Problem::Unlinked) => {
                        l.unlinked();
                        x.note = "Link this app to your account to keep your XP there.".into();
                        x.send_at = Some(now + SEND_EVERY);
                    }
                    Err(Problem::Other(m)) => {
                        x.note = format!("XP is waiting to go up: {m}");
                        x.send_at = Some(now + SEND_EVERY);
                    }
                }
                changed = true;
            }
            None => f.again_at(now + Duration::from_millis(500)),
        }
    }
    if !linked && l.site.is_some() {
        l.unlinked();
        changed = true;
    }
    // a new level
    if let Some(n) = l.level_up() {
        changed = true;
        if s.settings.show_xp {
            x.party = Some((
                format!("Level {n}!"),
                "You levelled up. Keep drawing!".to_string(),
                now,
            ));
        }
    }
    // a new badge (S17-T25)
    for id in l.new_badges() {
        changed = true;
        if let Some(b) = crate::badges::badge(&id)
            && s.settings.show_xp
        {
            x.party = Some((
                format!("Badge: {}", b.name),
                format!("{} · +{} XP", b.about, b.xp),
                now,
            ));
        }
    }
    if changed {
        x.dirty = true;
    }
    // XP to the website (checks never send)
    if linked && !cfg!(test) && x.job.is_none() {
        let due = *x.send_at.get_or_insert(now + SEND_AFTER);
        if now >= due {
            start_send(x);
        } else {
            f.again_at(due);
        }
    }
    if let Some((_, _, at)) = x.party {
        if now >= at + PARTY_FOR || !s.settings.show_xp {
            x.party = None;
        } else {
            f.again_at(at + PARTY_FOR);
        }
    }
}

fn start_send(x: &mut XpUi) {
    let Some(account) = crate::community::load_account() else {
        return;
    };
    let l = x.ledger();
    // (another account linked since: its own numbers)
    if l.site
        .as_ref()
        .is_some_and(|s| s.linked_at != account.linked_at)
    {
        l.unlinked();
    }
    l.flush_time(crate::subscription::now_ms());
    let entries: Vec<xp::Entry> = l.pending.iter().take(500).cloned().collect();
    let day = drawtime::key(drawtime::today());
    let job: Job = Arc::default();
    let out = job.clone();
    let site = crate::community::site();
    let linked_at = account.linked_at;
    let spawned = std::thread::Builder::new()
        .name("xp".into())
        .spawn(move || {
            let r = xp::send(&site, &account.token, &entries, &day);
            if let Ok(mut g) = out.lock() {
                *g = Some((linked_at, r));
            }
        });
    if spawned.is_ok() {
        x.job = Some(job);
        x.dirty = true;
    }
}

/// Writes the ledger when it changed: every half minute at most, and at quitting.
pub fn keep(s: &mut State, quitting: bool) {
    let x = &mut s.xp;
    let now = Instant::now();
    if !(x.dirty || x.daily_dirty)
        || (!quitting && x.saved_at.is_some_and(|t| now - t < SAVE_EVERY))
    {
        return;
    }
    x.saved_at = Some(now);
    if std::mem::take(&mut x.dirty)
        && let Some(l) = &x.ledger
    {
        xp::save(l);
    }
    if std::mem::take(&mut x.daily_dirty)
        && let Some(d) = &x.daily
    {
        challenges::save(d);
    }
}

/// Drawing time's state, under the level: counting, paused, or off.
pub fn status(s: &State) -> &'static str {
    if !s.settings.drawing_time {
        "Drawing time XP is off: turn on Count my drawing time in Settings › General"
    } else if s.xp.clock.running(drawtime::clock()) {
        "Drawing time: counting"
    } else {
        "Paused: draw to continue"
    }
}

/// What resting on the bar says (`status`: drawing time's, [`status`]).
pub fn summary(l: &Ledger, day: &str, status: &str) -> String {
    let v = l.level();
    let mut out = format!(
        "Level {} · {} XP · {} more to level {}",
        v.level,
        thousands(v.total),
        thousands(v.step - v.into),
        v.level + 1
    );
    let today = l.today(day);
    let sum: u64 = today.iter().map(|t| t.1).sum();
    if sum == 0 {
        out.push_str(". No XP yet today: drawing, drills and practice earn it.");
    } else {
        let parts: Vec<String> = today
            .iter()
            .map(|(src, n)| format!("{} {n}", src.name()))
            .collect();
        out.push_str(&format!(". Today: {sum} XP ({})", parts.join(", ")));
    }
    if !status.is_empty() {
        out.push_str(&format!(". {status}"));
    }
    out
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The level bar in the header, in `r`.
pub fn bar(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    let day = drawtime::key(drawtime::today());
    let state = status(s);
    let counting = s
        .settings
        .drawing_time
        .then(|| s.xp.clock.running(drawtime::clock()));
    let l = s.xp.ledger();
    let v = l.level();
    let tip = summary(l, &day, state);
    let name = "header/xp";
    // (where its card opens from: every interface draws the bar in a place of its own)
    s.header.layout.xp = r;
    let res = f.interact(id(name), r);
    f.describe(name, krayumi_ui::a11y::Role::Generic, &tip);
    let fill = if res.hovered {
        alpha(t.card, 0.7)
    } else {
        alpha(t.card, 0.0)
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, fill).radius(12.0));
    let label = f.lay_out(
        &format!("Level {}", v.level),
        &Style::body(12.0, t.ink).weight(700),
        None,
    );
    let top = r.y + (r.h - label.height - 9.0) / 2.0;
    f.put_text(&label, r.x + (r.w - label.width) / 2.0, top);
    // drawing time: a dot, coral while it counts, faint while paused (none when it's off)
    if let Some(on) = counting {
        let c = if on { t.coral } else { alpha(t.ink, 0.25) };
        let cy = top + label.height / 2.0;
        f.put(Quad::rect(r.x + 7.0, cy - 3.0, 6.0, 6.0, c).radius(3.0));
    }
    let track = Rect::new(r.x + 12.0, top + label.height + 4.0, r.w - 24.0, 5.0);
    f.put(Quad::rect(track.x, track.y, track.w, track.h, alpha(t.ink, 0.12)).radius(2.5));
    let k = if v.step == 0 {
        0.0
    } else {
        (v.into as f32 / v.step as f32).clamp(0.0, 1.0)
    };
    if k > 0.0 {
        f.put(Quad::rect(track.x, track.y, (track.w * k).max(5.0), track.h, t.coral).radius(2.5));
    }
    if res.hovered && !s.xp.show_challenges {
        f.tooltip(id(name), &format!("{tip}. Click for today's challenges"), r);
        if !s.xp.hovered {
            crate::shell::tour::did(s, "xp:look");
        }
    }
    s.xp.hovered = res.hovered;
    // a click: today's challenges under it (S17-T24)
    if res.clicked {
        s.xp.show_challenges = !s.xp.show_challenges;
        if s.xp.show_challenges {
            crate::shell::tour::did(s, "xp:challenges");
        }
    }
}

// ── daily challenges (S17-T24) ──────────────────────────────────────────────────────────

/// Practice tasks not done yet (the challenges that need them).
fn practice_left(st: &crate::settings::Settings) -> usize {
    static TOTAL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let total = *TOTAL.get_or_init(|| {
        crate::shell::tour::SETS
            .iter()
            .map(|set| (set.tasks)().len())
            .sum()
    });
    total.saturating_sub(st.practice_done.len())
}

/// A challenge's row.
const ROW_H: f32 = 48.0;

/// How tall today's challenges are as a list.
pub fn list_h(s: &State) -> f32 {
    let n = s.xp.daily.as_ref().map_or(0, |d| d.slots.len()).max(1);
    n as f32 * ROW_H + 34.0
}

/// Today's challenges in `r`: each with its tick, its text, its XP and how far it's got; then
/// the bonus and the streak. (The level bar's card and the start page's.)
pub fn list(f: &mut Frame, r: Rect, s: &State) {
    let t = f.theme();
    let subtle = crate::shell::kit::subtle();
    let day = drawtime::key(drawtime::today());
    let Some(d) = s.xp.daily.as_ref() else {
        return;
    };
    let mut y = r.y;
    if d.slots.is_empty() {
        let l = f.lay_out(
            "No challenges today. New ones come at midnight.",
            &Style::body(14.0, subtle).weight(500),
            None,
        );
        f.put_text(&l, r.x, y + (ROW_H - l.height) / 2.0);
        y += ROW_H;
    }
    for slot in &d.slots {
        let Some(k) = challenges::kind(&slot.kind) else {
            continue;
        };
        let cy = y + ROW_H / 2.0;
        let c = Rect::new(r.x, cy - 10.0, 20.0, 20.0);
        if slot.done {
            f.put(Quad::rect(c.x, c.y, c.w, c.h, t.coral).radius(10.0));
            f.put(Quad::rect(c.x + 6.0, c.y + 6.0, 8.0, 8.0, t.on_coral).radius(4.0));
        } else {
            f.put(
                Quad::rect(c.x, c.y, c.w, c.h, alpha(t.ink, 0.0))
                    .radius(10.0)
                    .border(2.0, alpha(t.ink, 0.3)),
            );
        }
        let prog = if slot.done {
            "Done".to_string()
        } else if k.need == challenges::Need::Minutes {
            format!("{} / {} min", slot.progress, k.target)
        } else if k.target > 1 {
            format!("{} / {}", slot.progress, k.target)
        } else {
            String::new()
        };
        let pl = f.lay_out(
            &prog,
            &Style::body(13.0, if slot.done { t.coral } else { subtle }).weight(700),
            None,
        );
        f.put_text(&pl, r.right() - pl.width, cy - pl.height / 2.0);
        let tx = c.right() + 12.0;
        let tw = (r.right() - pl.width - 12.0 - tx).max(40.0);
        let title = crate::shell::header::fit(f, k.text, &Style::body(14.0, t.ink).weight(600), tw);
        let tier = match k.tier {
            challenges::Tier::Easy => "Easy",
            challenges::Tier::Medium => "Medium",
            challenges::Tier::Hard => "Hard",
        };
        let sub = f.lay_out(
            &format!("{tier} · +{} XP", k.tier.xp()),
            &Style::body(12.0, subtle).weight(500),
            None,
        );
        let th = title.height + sub.height;
        f.put_text(&title, tx, cy - th / 2.0);
        f.put_text(&sub, tx, cy - th / 2.0 + title.height);
        y += ROW_H;
    }
    let (n, rest) = d.streak(&day);
    let bonus = if d.bonus {
        format!("All three done: +{} XP", challenges::BONUS_XP)
    } else {
        format!("All three: +{} XP", challenges::BONUS_XP)
    };
    let streak = match n {
        0 => "no streak yet".to_string(),
        1 => "1 day in a row".to_string(),
        n => format!("{n} days in a row"),
    };
    let rest = if rest {
        " (this week's rest day used)"
    } else {
        ""
    };
    let foot = crate::shell::header::fit(
        f,
        &format!("{bonus} · {streak}{rest}"),
        &Style::body(12.5, subtle).weight(600),
        r.w,
    );
    f.put_text(&foot, r.x, y + 10.0);
}

/// The card under the level bar, while it's open (a click elsewhere closes it).
pub fn popover(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.xp.show_challenges {
        return;
    }
    let anchor = s.header.layout.xp;
    if anchor.w <= 0.0 || s.home.shown || !s.settings.show_xp {
        s.xp.show_challenges = false;
        return;
    }
    let t = f.theme();
    let w = 420.0f32.min(win.w - 16.0);
    let lh = list_h(s);
    let r = Rect::new(
        (anchor.right() - w).max(win.x + 8.0),
        anchor.bottom() + 8.0,
        w,
        20.0 + 30.0 + lh + 20.0,
    );
    let p = f.pointer();
    if p.pressed && !r.contains(p.x, p.y) && !anchor.contains(p.x, p.y) {
        s.xp.show_challenges = false;
        return;
    }
    let name = "xp/challenges";
    let _ = f.interact(id(name), r);
    f.describe(name, krayumi_ui::a11y::Role::Generic, "Today's challenges");
    s.canvas_ui.push(r);
    crate::shell::kit::glass(f, r, crate::shell::kit::POPOVER_RADIUS);
    let head = f.lay_out(
        "Today's challenges",
        &Style::display(17.0, t.ink).weight(800),
        None,
    );
    f.put_text(&head, r.x + 22.0, r.y + 20.0);
    list(f, Rect::new(r.x + 22.0, r.y + 50.0, r.w - 44.0, lh), s);
    // the badges (S17-T25), from the card's corner
    let n = s.xp.ledger().badges().len();
    let label = format!("Badges · {n}");
    let bw = crate::shell::kit::pill_width(f, &label);
    let br = Rect::new(r.right() - 22.0 - bw, r.y + 14.0, bw, 30.0);
    if crate::shell::kit::pill(
        f,
        "xp/badges",
        br,
        &label,
        krayumi_ui::ui::Kind::Ghost,
        true,
    ) {
        s.xp.badges_open = true;
        s.xp.show_challenges = false;
        crate::shell::tour::did(s, "xp:badges");
    }
    f.describe(
        "xp/badges",
        krayumi_ui::a11y::Role::Button,
        "Open your badges",
    );
    // your profile (S17-T29), beside it
    let pl = "Profile";
    let pw = crate::shell::kit::pill_width(f, pl);
    let pr = Rect::new(br.x - 8.0 - pw, br.y, pw, 30.0);
    if crate::shell::kit::pill(f, "xp/profile", pr, pl, krayumi_ui::ui::Kind::Ghost, true) {
        s.xp.show_challenges = false;
        crate::shell::profile_ui::open(s);
    }
    f.describe(
        "xp/profile",
        krayumi_ui::a11y::Role::Button,
        "Open your profile",
    );
}

/// A picture of the challenges' card, for Help's preview.
pub fn challenges_svg(w: u32, h: u32) -> String {
    let (w, h) = (w as f32, h as f32);
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF7F1'/>\
         <rect x='16' y='14' width='{}' height='{}' rx='18' fill='#FFFFFF' stroke='#16161A' stroke-opacity='0.15'/>\
         <text x='36' y='44' font-family='sans-serif' font-size='17' font-weight='800' fill='#16161A'>Today's challenges</text>",
        w - 32.0,
        h - 28.0
    );
    let rows = [
        (true, "Finish a drill", "Easy · +20 XP", "Done"),
        (
            false,
            "Draw for 25 minutes",
            "Medium · +35 XP",
            "12 / 25 min",
        ),
        (false, "Score 7 or more in a drill", "Hard · +50 XP", ""),
    ];
    for (i, (done, text, sub, prog)) in rows.iter().enumerate() {
        let cy = 80.0 + i as f32 * 48.0;
        if *done {
            o.push_str(&format!(
                "<circle cx='46' cy='{cy}' r='10' fill='#F0715A'/><circle cx='46' cy='{cy}' r='4' fill='#FFFFFF'/>"
            ));
        } else {
            o.push_str(&format!(
                "<circle cx='46' cy='{cy}' r='9' fill='none' stroke='#16161A' stroke-opacity='0.3' stroke-width='2'/>"
            ));
        }
        o.push_str(&format!(
            "<text x='68' y='{}' font-family='sans-serif' font-size='14' font-weight='600' fill='#16161A'>{text}</text>\
             <text x='68' y='{}' font-family='sans-serif' font-size='12' fill='#6B6670'>{sub}</text>\
             <text x='{}' y='{}' font-family='sans-serif' font-size='13' font-weight='700' fill='{}' text-anchor='end'>{prog}</text>",
            cy - 2.0,
            cy + 14.0,
            w - 36.0,
            cy + 4.0,
            if *done { "#F0715A" } else { "#6B6670" }
        ));
    }
    o.push_str(&format!(
        "<text x='36' y='{}' font-family='sans-serif' font-size='12.5' font-weight='600' fill='#6B6670'>All three: +50 XP · 4 days in a row</text></svg>",
        80.0 + 3.0 * 48.0 - 4.0
    ));
    o
}

/// The level-up card, under the header in the middle (gone after a few seconds or a click).
pub fn party(f: &mut Frame, win: Rect, s: &mut State) {
    let Some((title, line, _)) = s.xp.party.clone() else {
        return;
    };
    let t = f.theme();
    let w = 360.0f32.min(win.w - 32.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + 76.0, w, 72.0);
    let name = "xp/party";
    let res = f.interact(id(name), r);
    f.describe(
        name,
        krayumi_ui::a11y::Role::Button,
        &format!("{title} {line}. Click to close."),
    );
    s.canvas_ui.push(r);
    crate::shell::kit::glass(f, r, crate::shell::kit::POPOVER_RADIUS);
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
            .radius(crate::shell::kit::POPOVER_RADIUS)
            .border(2.0, t.coral),
    );
    let title = crate::shell::header::fit(
        f,
        &title,
        &Style::display(20.0, t.coral).weight(800),
        r.w - 24.0,
    );
    let line =
        crate::shell::header::fit(f, &line, &Style::body(13.0, t.ink).weight(600), r.w - 24.0);
    let th = title.height + 2.0 + line.height;
    f.put_text(
        &title,
        r.x + (r.w - title.width) / 2.0,
        r.y + (r.h - th) / 2.0,
    );
    f.put_text(
        &line,
        r.x + (r.w - line.width) / 2.0,
        r.y + (r.h - th) / 2.0 + title.height + 2.0,
    );
    if res.clicked {
        s.xp.party = None;
    }
}

/// A picture of the bar and its summary, for Help's preview.
pub fn sample_svg(w: u32, h: u32) -> String {
    let mut l = Ledger::default();
    let day = "2026-12-18";
    for (src, n) in [
        (xp::Source::Time, 45),
        (xp::Source::Drill, 28),
        (xp::Source::Drill, 24),
        (xp::Source::Lesson, 10),
    ] {
        let _ = l.add(xp::entry(src, n, day, "", 1_797_595_200_000, None));
    }
    l.site = Some(xp::Site {
        total: 1_140,
        level: 3,
        day: day.into(),
        ..Default::default()
    });
    let v = l.level();
    let (w, h) = (w as f32, h as f32);
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF7F1'/>"
    );
    // the header, the bar on it
    o.push_str(&format!(
        "<rect x='0' y='0' width='{w}' height='56' fill='#F3ECE2'/>"
    ));
    let bx = w - 150.0;
    o.push_str(&format!(
        "<rect x='{bx}' y='8' width='{BAR_W}' height='40' rx='12' fill='#FFFFFF'/>\
         <text x='{}' y='26' font-family='sans-serif' font-size='12' font-weight='700' fill='#16161A' text-anchor='middle'>Level {}</text>\
         <rect x='{}' y='33' width='{}' height='5' rx='2.5' fill='#16161A' fill-opacity='0.12'/>\
         <rect x='{}' y='33' width='{}' height='5' rx='2.5' fill='#F0715A'/>",
        bx + BAR_W / 2.0,
        v.level,
        bx + 12.0,
        BAR_W - 24.0,
        bx + 12.0,
        (BAR_W - 24.0) * v.into as f32 / v.step.max(1) as f32
    ));
    // what resting on it says
    let tip = summary(&l, day, "");
    let (a, b) = tip.split_once(". ").unwrap_or((tip.as_str(), ""));
    o.push_str(&format!(
        "<rect x='16' y='72' width='{}' height='58' rx='10' fill='#16161A'/>\
         <text x='28' y='96' font-family='sans-serif' font-size='13' font-weight='700' fill='#FFFFFF'>{a}</text>\
         <text x='28' y='117' font-family='sans-serif' font-size='12' fill='#FFFFFF'>{b}</text>",
        w - 32.0
    ));
    // the level-up card
    let cx = w / 2.0;
    o.push_str(&format!(
        "<rect x='{}' y='{}' width='240' height='64' rx='18' fill='#FFFFFF' stroke='#F0715A' stroke-width='2'/>\
         <text x='{cx}' y='{}' font-family='sans-serif' font-size='20' font-weight='800' fill='#F0715A' text-anchor='middle'>Level {}!</text>\
         <text x='{cx}' y='{}' font-family='sans-serif' font-size='13' font-weight='600' fill='#16161A' text-anchor='middle'>You levelled up. Keep drawing!</text>",
        cx - 120.0,
        h - 84.0,
        h - 56.0,
        v.level + 1,
        h - 36.0
    ));
    o.push_str("</svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_says_the_level_and_todays_xp() {
        let mut l = Ledger::default();
        let day = "2026-12-18";
        assert_eq!(
            summary(&l, day, ""),
            "Level 1 · 0 XP · 100 more to level 2. No XP yet today: drawing, drills and practice earn it."
        );
        let _ = l.add(xp::entry(
            xp::Source::Drill,
            30,
            day,
            "",
            1_797_595_200_000,
            None,
        ));
        let _ = l.add(xp::entry(
            xp::Source::Time,
            60,
            day,
            "",
            1_797_595_200_000,
            None,
        ));
        l.site = Some(xp::Site {
            total: 1_200,
            level: 3,
            day: day.into(),
            ..Default::default()
        });
        assert_eq!(
            summary(&l, day, "Paused: draw to continue"),
            "Level 4 · 1,290 XP · 413 more to level 5. Today: 90 XP (drawing time 60, drills 30). Paused: draw to continue"
        );
        assert!(sample_svg(400, 300).contains("Level 4"));
    }
}
