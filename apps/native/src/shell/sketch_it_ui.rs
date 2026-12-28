//! Sketch It on screen ([`super::engine::sketch_it`]): the word and the time over the page,
//! the players and their guesses beside it, and a card before the first word and after the
//! last. The page itself is the shared canvas, as in any live collaboration.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::sketch_it::rules::{FEWEST, PICK, Phase, Player, SHOW, View, ranked};
use crate::shell::engine::sketch_it::{Said, my_turn, ops};
use crate::shell::engine::together::{member_colour, ops as together};
use crate::shell::kit;
use crate::state::{Action, State};

const SIDE_W: f32 = 280.0;
const BAR_H: f32 = 64.0;
const ROW: f32 = 40.0;
const LINE: f32 = 22.0;
const FIELD: &str = "sketch-it/guess";

/// The page keeps clear of the word above it and the players beside it.
pub fn fit_inset(sides: [f32; 4], s: &State) -> [f32; 4] {
    match &s.sketch_it.view {
        Some(v) if matches!(v.phase, Phase::Picking | Phase::Drawing | Phase::Shown) => [
            sides[0],
            sides[1] + BAR_H + 12.0,
            sides[2] + SIDE_W + 12.0,
            sides[3],
        ],
        _ => sides,
    }
}

pub fn build(f: &mut Frame, win: Rect, room: Rect, s: &mut State) {
    let Some(v) = s.sketch_it.view.clone() else {
        return;
    };
    match v.phase {
        Phase::Lobby => lobby(f, win, s, &v),
        Phase::Over => ending(f, win, s, &v),
        Phase::Picking | Phase::Drawing | Phase::Shown => {
            bar(f, room, s, &v);
            side(f, room, s, &v);
            if v.phase == Phase::Picking && v.drawer == my_id(s) {
                pick(f, win, s);
            }
        }
    }
}

/// The drawer's words: one to pick.
fn pick(f: &mut Frame, win: Rect, s: &mut State) {
    let t = f.theme();
    let words = s.sketch_it.offers.clone();
    if words.is_empty() {
        return;
    }
    let h = 36.0 + 12.0 + words.len() as f32 * 58.0 - 10.0;
    let mut picked = None;
    middle(f, win, h, |f, r| {
        let l = f.lay_out(
            "Pick a word",
            &Style::display(28.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
        for (i, w) in words.iter().enumerate() {
            let b = Rect::new(r.x, r.y + 48.0 + i as f32 * 58.0, r.w, 48.0);
            if kit::pill(
                f,
                &format!("sketch-it/pick/{i}"),
                b,
                w,
                Kind::Secondary,
                true,
            ) {
                picked = Some(i);
            }
        }
    });
    if let Some(i) = picked {
        act(s, &format!("{}{i}", ops::PICK));
    }
}

fn act(s: &mut State, what: &str) {
    s.actions.push(Action::Other(what.into()));
}

fn my_id(s: &State) -> String {
    s.together
        .info
        .as_ref()
        .map_or_else(String::new, |i| i.me.id.clone())
}

fn name_of(v: &View, id: &str) -> String {
    v.players
        .iter()
        .find(|p| p.id == id)
        .map_or_else(|| "Someone".into(), |p| p.name.clone())
}

/// The word (or its blanks) and the time left, over the page.
fn bar(f: &mut Frame, room: Rect, s: &State, v: &View) {
    let t = f.theme();
    let now = Instant::now();
    let left = s.sketch_it.until.saturating_duration_since(now);
    let drawing = v.phase == Phase::Drawing;
    let picking = v.phase == Phase::Picking;
    let mine = my_turn(s);
    let (small, word) = match (&s.sketch_it.word, drawing) {
        _ if picking && v.drawer == my_id(s) => ("Your turn".to_string(), "Pick a word".into()),
        _ if picking => (
            "Next up".into(),
            format!("{} is picking", name_of(v, &v.drawer)),
        ),
        (_, false) if v.word.is_empty() => ("The next word is coming".to_string(), String::new()),
        (_, false) => ("The word was".into(), v.word.clone()),
        (Some(w), true) if mine => ("Draw this".into(), w.clone()),
        (_, true) => (
            format!("{} is drawing", name_of(v, &v.drawer)),
            v.word.clone(),
        ),
    };
    let small = format!("Round {} of {} · {small}", v.round, v.rounds);
    let sl = f.lay_out(
        &small,
        &Style::body(12.0, t.subtle).weight(600),
        Some(320.0),
    );
    let blanks = drawing && !mine;
    let (cell, gap) = (14.0, 5.0);
    let wl = f.lay_out(&word, &Style::display(24.0, t.ink).weight(800), Some(420.0));
    let ww = if blanks {
        word.chars().count() as f32 * (cell + gap) - gap
    } else {
        wl.width
    };
    let clock = 48.0;
    let w = (ww.max(sl.width) + 24.0 + 20.0 + clock + 12.0).min(room.w);
    // (over the page: centred on what the players' card leaves)
    let x = room.x + ((room.w - SIDE_W - 12.0 - w) / 2.0).max(0.0);
    let r = Rect::new(x, room.y + 8.0, w, BAR_H);
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::POPOVER_RADIUS);
        f.put_text(&sl, r.x + 24.0, r.y + 10.0);
        if blanks {
            let y = r.y + 48.0;
            for (i, c) in word.chars().enumerate() {
                let x = r.x + 24.0 + i as f32 * (cell + gap);
                match c {
                    '_' => f.put(Quad::rect(x, y, cell, 3.0, t.ink).radius(1.5)),
                    ' ' => {}
                    // (a hint: the letter, where it goes)
                    c if c.is_alphanumeric() => {
                        let l = f.lay_out(
                            &c.to_string(),
                            &Style::body(18.0, t.coral).weight(800),
                            None,
                        );
                        f.put_text(&l, x + (cell - l.width) / 2.0, y - 1.0 - l.height);
                        f.put(Quad::rect(x, y, cell, 3.0, t.coral).radius(1.5));
                    }
                    // (a hyphen: where it is in the word)
                    _ => f.put(Quad::rect(x + 3.0, y - 9.0, cell - 6.0, 3.0, t.subtle).radius(1.5)),
                }
            }
            let known: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            let letters = word.chars().filter(|c| *c == '_').count() + known.chars().count();
            let known = if known.is_empty() {
                known
            } else {
                format!(", with {known} in it")
            };
            f.describe_area(
                "sketch-it/word",
                Role::Heading,
                &format!("A word of {letters} letters{known}"),
                r,
            );
        } else {
            f.put_text(&wl, r.x + 24.0, r.y + 28.0);
        }
        // the time: a number, and what's left of it filling from below
        let c = Rect::new(
            r.right() - 12.0 - clock,
            r.y + (BAR_H - clock) / 2.0,
            clock,
            clock,
        );
        let whole = match v.phase {
            Phase::Drawing => v.secs as f32,
            Phase::Picking => PICK.as_secs_f32(),
            _ => SHOW.as_secs_f32(),
        };
        let part = (left.as_secs_f32() / whole).clamp(0.0, 1.0);
        let hurry = drawing && left < Duration::from_secs(11);
        let colour = if hurry { t.coral } else { t.ink };
        f.put(Quad::rect(c.x, c.y, clock, clock, alpha(t.ink, 0.06)).radius(14.0));
        let track = clock - 16.0;
        f.put(Quad::rect(c.x + 8.0, c.bottom() - 9.0, track, 3.0, alpha(t.ink, 0.12)).radius(1.5));
        f.put(Quad::rect(c.x + 8.0, c.bottom() - 9.0, track * part, 3.0, colour).radius(1.5));
        let secs = left.as_secs_f32().ceil() as u32;
        let n = f.lay_out(
            &secs.to_string(),
            &Style::body(18.0, colour).weight(800),
            None,
        );
        f.put_text(&n, c.x + (clock - n.width) / 2.0, c.y + 5.0);
    });
    if !left.is_zero() {
        f.again_at(now + Duration::from_millis(200));
    }
}

/// A player's row: their colour, name, what they're doing, their points.
fn player(f: &mut Frame, r: Rect, p: &Player, v: &View, me: &str) {
    let t = f.theme();
    let faint = if p.here { 1.0 } else { 0.4 };
    let c = member_colour(&p.id);
    let cy = r.y + r.h / 2.0;
    f.put(Quad::rect(r.x, cy - 5.0, 10.0, 10.0, alpha(c, faint)).radius(5.0));
    let name = if p.id == me {
        format!("{} (you)", p.name)
    } else {
        p.name.clone()
    };
    let name = crate::shell::strips::ellipsize(&name, 20);
    let note = match (v.phase, p.place) {
        _ if !p.here => "left".to_string(),
        (Phase::Drawing, _) if p.id == v.drawer => "drawing".into(),
        (Phase::Picking, _) if p.id == v.drawer => "picking a word".into(),
        (Phase::Drawing | Phase::Shown, Some(0)) => format!("first +{}", p.gain),
        (Phase::Drawing | Phase::Shown, Some(_)) => format!("got it +{}", p.gain),
        (Phase::Shown, None) if p.gain > 0 => format!("drew it +{}", p.gain),
        _ => String::new(),
    };
    let score = f.lay_out(
        &p.score.to_string(),
        &Style::body(15.0, alpha(t.ink, faint)).weight(800),
        None,
    );
    // (before the first word there's nothing to count)
    if v.phase != Phase::Lobby {
        f.put_text(&score, r.right() - score.width, cy - score.height / 2.0);
    }
    let l = f.lay_out(
        &name,
        &Style::body(14.0, alpha(t.ink, faint)).weight(700),
        None,
    );
    if note.is_empty() {
        f.put_text(&l, r.x + 20.0, cy - l.height / 2.0);
        return;
    }
    let good = p.place.is_some()
        || p.gain > 0
        || (matches!(v.phase, Phase::Picking | Phase::Drawing) && p.id == v.drawer);
    let n = f.lay_out(
        &note,
        &Style::body(12.0, if good { t.coral } else { t.subtle }).weight(600),
        None,
    );
    let y = cy - (l.height + n.height) / 2.0;
    f.put_text(&l, r.x + 20.0, y);
    f.put_text(&n, r.x + 20.0, y + l.height);
}

/// The players, what's been guessed, and where to guess.
fn side(f: &mut Frame, room: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let me = my_id(s);
    let here = v.players.iter().find(|p| p.id == me);
    let can_guess = v.phase == Phase::Drawing
        && v.drawer != me
        && here.is_some_and(|p| p.here && p.place.is_none());
    let r = Rect::new(
        room.right() - SIDE_W,
        room.y + 8.0,
        SIDE_W,
        (room.h - 16.0).clamp(260.0, 680.0),
    );
    let mut sent = false;
    let mut leave = false;
    let mut guess = s.sketch_it.guess.clone();
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::POPOVER_RADIUS);
        let inner = Rect::new(r.x + 20.0, r.y + 16.0, r.w - 40.0, r.h - 32.0);
        let l = f.lay_out("Sketch It", &Style::display(20.0, t.ink).weight(800), None);
        f.put_text(&l, inner.x, inner.y + (32.0 - l.height) / 2.0);
        let bw = kit::pill_width(f, "Leave");
        leave = kit::pill(
            f,
            "sketch-it/leave",
            Rect::new(inner.right() - bw, inner.y, bw, 32.0),
            "Leave",
            Kind::Secondary,
            true,
        );
        // the players: as many as leave room for some guesses
        let top = inner.y + 32.0 + 12.0;
        let foot = inner.bottom() - 44.0;
        let list = ranked(&v.players);
        let fit = (((foot - top - 5.0 * LINE - 24.0) / ROW).floor().max(1.0)) as usize;
        for (i, p) in list.iter().take(fit).enumerate() {
            let row = Rect::new(inner.x, top + i as f32 * ROW, inner.w, ROW);
            player(f, row, p, v, &me);
        }
        let y = top + list.len().min(fit) as f32 * ROW + 12.0;
        f.put(Quad::rect(inner.x, y, inner.w, 1.0, t.line));
        // the guesses: the newest at the bottom
        let (from, to) = (y + 12.0, foot - 12.0);
        let n = (((to - from) / LINE).floor().max(0.0) as usize).min(s.sketch_it.lines.len());
        let lines = &s.sketch_it.lines[s.sketch_it.lines.len() - n..];
        let start = f.here();
        for (i, x) in lines.iter().enumerate() {
            let y = to - (n - i) as f32 * LINE;
            let (who, text, colour) = match x.what {
                Said::Guess => (x.who.clone(), x.text.clone(), t.ink),
                Said::Right => (x.who.clone(), "got it!".into(), t.coral),
                Said::Close => (x.text.clone(), "is so close".into(), t.coral),
                Said::Note => (String::new(), x.text.clone(), t.subtle),
            };
            let mut at = inner.x;
            if !who.is_empty() {
                at += kit::put_line(f, &who, at, y, 13.0, t.ink, 700, None) + 6.0;
            }
            kit::put_line(f, &text, at, y, 13.0, colour, 500, None);
        }
        f.clip_from(
            start,
            Rect::new(inner.x, from, inner.w, (to - from).max(0.0)),
        );
        // the guess, or why there's none to make
        let field = Rect::new(inner.x, foot, inner.w, 44.0);
        if can_guess {
            f.column_in(field, 0.0, |f| {
                f.text_field(FIELD, &mut guess, "What is it?", field.w);
            });
            sent = f.has_focus(FIELD) && f.take_key("Return", false);
        } else {
            let text = match v.phase {
                Phase::Shown => "The next turn starts in a moment.",
                Phase::Picking if v.drawer == me => "Pick the word you'll draw.",
                Phase::Picking => "Get ready to guess.",
                _ if v.drawer == me => "Draw it: no letters or numbers.",
                _ if here.is_some_and(|p| p.place.is_some()) => {
                    "You got it! The others are still guessing."
                }
                _ => "Coming in…",
            };
            kit::put_line(
                f,
                text,
                field.x,
                field.y + 8.0,
                13.0,
                t.subtle,
                600,
                Some(field.w),
            );
        }
    });
    s.sketch_it.guess = guess;
    if can_guess {
        // (ready to type in as the turn starts)
        if std::mem::take(&mut s.sketch_it.focus) {
            f.focus(FIELD, 0);
            f.again_at(Instant::now());
        }
    } else if f.has_focus(FIELD) {
        f.unfocus();
    }
    if sent {
        act(s, ops::GUESS);
        s.sketch_it.focus = true;
    }
    if leave {
        act(s, ops::LEAVE);
    }
}

/// A card in the middle, `h` tall inside its padding.
fn middle(f: &mut Frame, win: Rect, h: f32, build: impl FnOnce(&mut Frame, Rect)) {
    let (w, h) = (480.0f32.min(win.w - 32.0), (h + 56.0).min(win.h - 32.0));
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::WINDOW_RADIUS);
        build(f, r.inset(28.0));
    });
}

/// How many players' rows a card in the middle shows.
fn rows(win: Rect, n: usize) -> usize {
    n.min((((win.h - 360.0) / ROW).floor().max(2.0)) as usize)
}

/// Leave on the left, `go` (if it's this person's to press) on the right: (leave, go).
fn buttons(f: &mut Frame, r: Rect, go: Option<(&str, bool)>) -> (bool, bool) {
    let lw = kit::pill_width(f, "Leave") + 16.0;
    let y = r.bottom() - 44.0;
    let leave = kit::pill(
        f,
        "sketch-it/leave",
        Rect::new(r.x, y, lw, 44.0),
        "Leave",
        Kind::Secondary,
        true,
    );
    let mut went = false;
    if let Some((label, ready)) = go {
        let gw = kit::pill_width(f, label) + 24.0;
        went = kit::pill(
            f,
            "sketch-it/start",
            Rect::new(r.right() - gw, y, gw, 44.0),
            label,
            Kind::Primary,
            ready,
        );
    }
    (leave, went)
}

/// Who presses Start, for the others.
fn host_name(s: &State, v: &View) -> String {
    // (the first of the session's members is its host, unless it was handed over)
    s.together
        .info
        .as_ref()
        .and_then(|i| i.members.iter().find(|m| m.id != i.me.id))
        .filter(|_| v.players.iter().filter(|p| p.here).count() == 2)
        .map_or_else(|| "the host".into(), |m| m.name.clone())
}

/// Before the first word: the code to send, and who's here.
fn lobby(f: &mut Frame, win: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let host = s.together.info.as_ref().is_some_and(|i| i.host);
    let me = my_id(s);
    let n = rows(win, v.players.len());
    // (in the session, but their app hasn't said it can play)
    let waiting: Vec<String> = s
        .together
        .info
        .iter()
        .flat_map(|i| &i.members)
        .filter(|m| !v.players.iter().any(|p| p.id == m.id))
        .map(|m| m.name.clone())
        .collect();
    let extra = if waiting.is_empty() { 0.0 } else { 44.0 };
    let h = 36.0 + 52.0 + 60.0 + 28.0 + n as f32 * ROW + extra + 24.0 + 44.0;
    let (mut copy, mut leave, mut go) = (false, false, false);
    middle(f, win, h, |f, r| {
        let l = f.lay_out("Sketch It", &Style::display(28.0, t.ink).weight(800), None);
        f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
        let mut y = r.y + 36.0 + 8.0;
        let about = format!(
            "{} {}, {} seconds to draw. Send the code to the people you want to play with.",
            v.rounds,
            if v.rounds == 1 { "round" } else { "rounds" },
            v.secs
        );
        kit::put_line(f, &about, r.x, y, 13.0, t.subtle, 500, Some(r.w));
        y += 44.0;
        // the code
        let code = s
            .together
            .info
            .as_ref()
            .map_or_else(String::new, |i| i.invite.clone());
        let label = if s.together.copied {
            "Copied"
        } else {
            "Copy code"
        };
        let bw = kit::pill_width(f, label) + 8.0;
        let box_r = Rect::new(r.x, y, r.w - bw - 10.0, 44.0);
        f.put(Quad::rect(box_r.x, box_r.y, box_r.w, box_r.h, kit::well()).radius(12.0));
        let start = f.here();
        kit::put_line(f, &code, box_r.x + 14.0, y + 13.0, 13.0, t.ink, 600, None);
        f.clip_from(start, Rect::new(box_r.x + 14.0, y, box_r.w - 28.0, 44.0));
        copy = kit::pill(
            f,
            "sketch-it/copy",
            Rect::new(r.right() - bw, y, bw, 44.0),
            label,
            if host { Kind::Secondary } else { Kind::Ghost },
            true,
        );
        y += 60.0;
        kit::put_line(f, "Playing", r.x, y, 13.0, t.subtle, 600, None);
        y += 24.0;
        for p in v.players.iter().take(n) {
            player(f, Rect::new(r.x, y, r.w, ROW), p, v, &me);
            y += ROW;
        }
        if !waiting.is_empty() {
            let text = format!(
                "Waiting for {}. If it takes long, they need the newest Krayumi to play.",
                waiting.join(", ")
            );
            kit::put_line(f, &text, r.x, y + 6.0, 12.0, t.subtle, 500, Some(r.w));
        }
        let ready = v.players.iter().filter(|p| p.here).count() >= FEWEST;
        (leave, go) = buttons(f, r, host.then_some(("Start", ready)));
        if !host {
            let text = format!("Waiting for {} to start", host_name(s, v));
            let l = f.lay_out(
                &text,
                &Style::body(13.0, t.subtle).weight(600),
                Some(r.w - 110.0),
            );
            f.put_text(&l, r.right() - l.width, r.bottom() - 22.0 - l.height / 2.0);
        } else if !ready {
            let l = f.lay_out(
                "One more person, and you can start",
                &Style::body(13.0, t.subtle).weight(600),
                None,
            );
            let gw = kit::pill_width(f, "Start") + 24.0;
            f.put_text(
                &l,
                r.right() - gw - 12.0 - l.width,
                r.bottom() - 22.0 - l.height / 2.0,
            );
        }
    });
    if copy {
        act(s, together::COPY);
    }
    if go {
        act(s, ops::START);
    }
    if leave {
        act(s, ops::LEAVE);
    }
}

/// After the last word: who won.
fn ending(f: &mut Frame, win: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let host = s.together.info.as_ref().is_some_and(|i| i.host);
    let me = my_id(s);
    let list = ranked(&v.players);
    let best = list.first().map_or(0, |p| p.score);
    let won: Vec<&str> = list
        .iter()
        .filter(|p| p.score == best && best > 0)
        .map(|p| p.name.as_str())
        .collect();
    let title = match won.len() {
        0 => "Nobody scored".to_string(),
        1 => format!("{} wins!", won[0]),
        _ => format!("{} tie!", won.join(" and ")),
    };
    let n = rows(win, list.len());
    let title = f.lay_out(
        &title,
        &Style::display(28.0, t.ink).weight(800),
        Some(424.0f32.min(win.w - 88.0)),
    );
    let h = title.height + 20.0 + n as f32 * 48.0 + 24.0 + 44.0;
    let (mut leave, mut go) = (false, false);
    middle(f, win, h, |f, r| {
        f.put_text(&title, r.x, r.y);
        let mut y = r.y + title.height + 20.0;
        for (i, p) in list.iter().take(n).enumerate() {
            // (the same points: the same place)
            let place = 1 + list.iter().filter(|x| x.score > p.score).count();
            let row = Rect::new(r.x, y, r.w, 44.0);
            if i == 0 && best > 0 {
                f.put(
                    Quad::rect(
                        row.x - 8.0,
                        row.y,
                        row.w + 16.0,
                        row.h,
                        alpha(t.coral, 0.14),
                    )
                    .radius(14.0),
                );
            }
            kit::put_line(
                f,
                &place.to_string(),
                row.x + 4.0,
                y + 12.0,
                15.0,
                t.subtle,
                800,
                None,
            );
            player(f, Rect::new(row.x + 28.0, y, row.w - 32.0, 44.0), p, v, &me);
            y += 48.0;
        }
        let ready = v.players.iter().filter(|p| p.here).count() >= FEWEST;
        (leave, go) = buttons(f, r, host.then_some(("Play again", ready)));
        if !host {
            let l = f.lay_out(
                "The host can start another game",
                &Style::body(13.0, t.subtle).weight(600),
                None,
            );
            f.put_text(&l, r.right() - l.width, r.bottom() - 22.0 - l.height / 2.0);
        }
    });
    if go {
        act(s, ops::START);
    }
    if leave {
        act(s, ops::LEAVE);
    }
}

/// A game as a screenshot or a check shows it: `what` is "lobby", "pick", "draw", "hint", "shown", "over",
/// or anything else for guessing.
pub fn pretend(s: &mut State, what: &str) {
    let key = |b: u8| krayumi_share::SecretKey::from_bytes(&[b; 32]).public();
    let names = ["Mina", "Rin", "Sam", "Ana"];
    let members: Vec<krayumi_share::Member> = names
        .iter()
        .enumerate()
        .map(|(i, n)| krayumi_share::Member {
            id: key(i as u8 + 1).to_string(),
            name: (*n).into(),
            addr: krayumi_share::EndpointAddr::new(key(i as u8 + 1)),
            badge: false,
        })
        .collect();
    let phase = match what {
        "lobby" => Phase::Lobby,
        "pick" => Phase::Picking,
        "shown" => Phase::Shown,
        "over" => Phase::Over,
        _ => Phase::Drawing,
    };
    let drawer = usize::from(!matches!(what, "draw" | "pick"));
    let scores = match what {
        "lobby" => [0; 4],
        _ => [820, 1240, 400, 655],
    };
    let players = members
        .iter()
        .enumerate()
        .map(|(i, m)| Player {
            id: m.id.clone(),
            name: m.name.clone(),
            score: scores[i],
            place: (matches!(phase, Phase::Drawing | Phase::Shown) && i == 3).then_some(0),
            gain: match (phase, i) {
                (Phase::Drawing | Phase::Shown, 3) => 500,
                (Phase::Shown, i) if i == drawer => 155,
                _ => 0,
            },
            drew: i <= drawer,
            here: true,
        })
        .collect();
    s.together.info = Some(crate::shell::engine::together::net::Info {
        invite: "pp1-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEfGhIjKl".into(),
        me: members[0].clone(),
        members: members.clone(),
        host: true,
    });
    s.together.synced = true;
    let x = &mut s.sketch_it;
    x.view = Some(View {
        phase,
        players,
        round: 2,
        rounds: 3,
        secs: 80,
        turn: 6,
        drawer: members[drawer].id.clone(),
        word: match phase {
            Phase::Picking => String::new(),
            Phase::Drawing if what == "hint" => "_c_ __e__".into(),
            Phase::Drawing => "___ _____".into(),
            _ => "ice cream".into(),
        },
        ..Default::default()
    });
    x.word = (what == "draw").then(|| "ice cream".into());
    if phase == Phase::Picking {
        x.offers = ["ice cream", "lighthouse", "juggling"]
            .map(String::from)
            .into();
    }
    x.until = Instant::now() + Duration::from_secs(if phase == Phase::Drawing { 47 } else { 4 });
    for (who, text, w) in [
        ("", "Rin is drawing", Said::Note),
        ("Sam", "a mountain", Said::Guess),
        ("Mina", "candle", Said::Guess),
        ("Ana", "", Said::Right),
        ("Mina", "ice creem", Said::Close),
    ] {
        x.lines.push(crate::shell::engine::sketch_it::Line {
            who: who.into(),
            text: text.into(),
            what: w,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use krayumi_gpu::NoAtlas;
    use krayumi_ui::ui::{Key, Ui};

    /// The drawer picks one of their words.
    #[test]
    fn a_word_is_picked() {
        let mut s = State::demo();
        pretend(&mut s, "pick");
        krayumi_ui::ui::keep_names(true);
        let mut ui = Ui::new(1.0);
        ui.a11y_wanted = true;
        let win = Rect::new(0.0, 0.0, 1440.0, 900.0);
        let pass = |ui: &mut Ui, s: &mut State| {
            ui.pass(&mut NoAtlas, win.w, win.h, |f| {
                build(f, win, win.inset(80.0), s);
            });
        };
        pass(&mut ui, &mut s);
        let r = ui
            .nodes()
            .iter()
            .find(|n| n.name == "lighthouse")
            .expect("the second word")
            .rect;
        ui.pointer_moved(r.x + r.w / 2.0, r.y + r.h / 2.0);
        ui.pointer_button(true);
        pass(&mut ui, &mut s);
        ui.pointer_button(false);
        pass(&mut ui, &mut s);
        assert_eq!(s.actions, [Action::Other(format!("{}1", ops::PICK))]);
    }

    fn typed(name: &str, text: &str) -> Key {
        Key {
            name: name.into(),
            text: (!text.is_empty()).then(|| text.into()),
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// A turn begins: the guess can be typed at once, Enter sends it, and the next one can
    /// be typed straight after. The drawer has no field to type in.
    #[test]
    fn a_guess_is_typed_and_sent_with_enter() {
        let mut s = State::demo();
        pretend(&mut s, "guess");
        s.sketch_it.focus = true;
        let mut ui = Ui::new(1.0);
        let win = Rect::new(0.0, 0.0, 1440.0, 900.0);
        let pass = |ui: &mut Ui, s: &mut State| {
            ui.pass(&mut NoAtlas, win.w, win.h, |f| {
                build(f, win, win.inset(80.0), s);
            });
        };
        pass(&mut ui, &mut s);
        assert!(ui.typing(), "ready to type in");
        for round in ["ca", "do"] {
            for c in round.chars() {
                let c = c.to_string();
                ui.key(typed(&c, &c));
                pass(&mut ui, &mut s);
            }
            assert_eq!(s.sketch_it.guess, round);
            ui.key(typed("Return", ""));
            pass(&mut ui, &mut s);
            assert_eq!(
                std::mem::take(&mut s.actions),
                [Action::Other(ops::GUESS.into())]
            );
            s.sketch_it.guess.clear();
            pass(&mut ui, &mut s);
        }
        let mut s = State::demo();
        pretend(&mut s, "draw");
        pass(&mut ui, &mut s);
        pass(&mut ui, &mut s);
        assert!(!ui.typing(), "the drawer draws");
    }
}
