//! Games on screen ([`super::engine::games`]): the lobby they're picked in; over the page,
//! the word (or prompt) and the time; beside it, the players and what's said; and each
//! game's own cards: picking a word, Battle's drawings to vote on, Telephone's steps, who
//! won. The page itself is the session's canvas.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind as Look, Rect, id};

use crate::shell::engine::games::memory;
use crate::shell::engine::games::rules::{CHOICES, HAND, Kind, PICK, Phase, Player, View, ranked};
use crate::shell::engine::games::{Said, colour_of, key, my_turn, ops};
use crate::shell::engine::together::ops as together;
use crate::shell::kit;
use crate::state::{Action, State};

const SIDE_W: f32 = 280.0;
const BAR_H: f32 = 64.0;
const ROW: f32 = 40.0;
const LINE: f32 = 22.0;
const FIELD: &str = "games/guess";

/// The page keeps clear of the word above it and the players beside it.
pub fn fit_inset(sides: [f32; 4], s: &State) -> [f32; 4] {
    match &s.games.view {
        Some(v) if !matches!(v.phase, Phase::Lobby | Phase::Over) => [
            sides[0],
            sides[1] + BAR_H + 12.0,
            sides[2] + SIDE_W + 12.0,
            sides[3],
        ],
        _ => sides,
    }
}

pub fn build(f: &mut Frame, win: Rect, room: Rect, s: &mut State) {
    let Some(v) = s.games.view.clone() else {
        return;
    };
    match v.phase {
        Phase::Lobby => return lobby(f, win, s, &v),
        Phase::Over => return ending(f, win, s, &v),
        _ => {}
    }
    bar(f, room, s, &v);
    side(f, room, s, &v);
    // (what goes over the page: the room the bar and the players leave)
    let page = Rect::new(
        room.x,
        room.y + BAR_H + 20.0,
        room.w - SIDE_W - 12.0,
        room.h - BAR_H - 28.0,
    );
    match (v.kind, v.phase) {
        (_, Phase::Picking) if v.drawer == my_id(s) => pick(f, win, s),
        (Kind::Battle, Phase::Voting | Phase::Shown) => gallery(f, page, s, &v),
        (_, Phase::Reveal) => reveal(f, page, s, &v),
        (Kind::Memory, Phase::Looking) => look(f, page, &v),
        (Kind::Memory, Phase::Shown) => scores(f, page, s, &v),
        _ => {}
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

fn is_host(s: &State) -> bool {
    s.together.info.as_ref().is_some_and(|i| i.host)
}

fn name_of(v: &View, id: &str) -> String {
    v.player(id)
        .map_or_else(|| "Someone".into(), |p| p.name.clone())
}

/// What the bar says: a small line, and the word or what's going on.
fn headline(s: &State, v: &View) -> (String, String) {
    let me = my_id(s);
    let mine = my_turn(s);
    let who = name_of(v, &v.drawer);
    let round = format!("Round {} of {}", v.round, v.rounds);
    let word = s.games.you.word.clone();
    match (v.kind, v.phase) {
        (_, Phase::Picking) if v.drawer == me => {
            (format!("{round} · Your turn"), "Pick a word".into())
        }
        (_, Phase::Picking) => (format!("{round} · Next up"), format!("{who} is picking")),
        (Kind::Sketch, Phase::Drawing) => match word {
            Some(w) if mine => (format!("{round} · Draw this"), w),
            _ => (format!("{round} · {who} is drawing"), v.word.clone()),
        },
        (Kind::Sketch | Kind::Battle, Phase::Shown) if v.word.is_empty() => {
            (round, "The next one's coming".into())
        }
        (Kind::Sketch, _) => (format!("{round} · The word was"), v.word.clone()),
        (Kind::Battle, Phase::Drawing) => (format!("{round} · Everyone draws"), v.word.clone()),
        (Kind::Battle, Phase::Voting) => (v.word.clone(), "Vote for the best one".into()),
        (Kind::Battle, Phase::Shown) => (format!("{round} · The prompt was"), v.word.clone()),
        (Kind::Battle, _) => ("Time's up".into(), "Collecting the drawings".into()),
        (Kind::Telephone, phase) => {
            let of = format!(
                "Person {} of {}",
                v.step + 1,
                v.players
                    .iter()
                    .filter(|p| p.here)
                    .count()
                    .max(v.step as usize + 1)
            );
            match phase {
                Phase::Drawing if mine => match word {
                    Some(w) => (format!("{of} · Draw this"), w),
                    None => (format!("{of} · What is it?"), "Draw on from here".into()),
                },
                Phase::Drawing => (of, format!("{who} is drawing")),
                Phase::Naming if v.drawer == me => {
                    ("You're the last one".into(), "What is it?".into())
                }
                Phase::Naming => ("The last one says".into(), format!("{who}: what is it?")),
                Phase::Reveal => ("It started as".into(), v.word.clone()),
                _ => (of, "Passing it on".into()),
            }
        }
        (Kind::Memory, phase) => {
            let small = format!("Round {}", v.round);
            let tie = v.phase == Phase::Shown && v.loser.is_empty();
            match phase {
                Phase::Looking => (small, "Remember this".into()),
                Phase::Drawing if mine => (small, "Draw it from memory".into()),
                Phase::Drawing => (small, "They're drawing it".into()),
                Phase::Shown if v.entries.is_empty() => (small, "The next one's coming".into()),
                Phase::Shown if tie => (small, "A tie: they draw again".into()),
                Phase::Shown => {
                    let p = v.player(&v.loser);
                    let who = name_of(v, &v.loser);
                    if p.is_some_and(|p| p.out) {
                        (small, format!("{who} is out"))
                    } else {
                        (small, format!("{who} loses a life"))
                    }
                }
                _ => ("Time's up".into(), "Scoring the drawings".into()),
            }
        }
        (Kind::Spy, phase) => {
            let know = if s.games.you.spy {
                "You're the spy".to_string()
            } else {
                word.unwrap_or_else(|| "You're watching".into())
            };
            match phase {
                Phase::Drawing if mine => ("Your turn: one stroke".into(), know),
                Phase::Drawing => (format!("{who} is drawing"), know),
                Phase::Voting => ("Who doesn't know the word?".into(), "Find the spy".into()),
                _ if v.drawer == me => (
                    "They found you. One guess".into(),
                    "What's the word?".into(),
                ),
                _ => (format!("{who} was the spy"), "One guess at the word".into()),
            }
        }
    }
}

/// The button beside the time, if this person has one now: (its words, whether it's ready).
fn finish(s: &State, v: &View) -> Option<(&'static str, bool)> {
    if !my_turn(s) {
        return None;
    }
    match v.kind {
        Kind::Sketch => None,
        Kind::Battle | Kind::Memory => Some(("I'm done", true)),
        Kind::Telephone => Some(("Pass it on", true)),
        Kind::Spy => Some(("Submit", s.games.stroke)),
    }
}

/// The word (or its blanks) and the time left, over the page.
fn bar(f: &mut Frame, room: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let now = Instant::now();
    let left = s.games.until.saturating_duration_since(now);
    let drawing = v.phase == Phase::Drawing;
    let (small, word) = headline(s, v);
    let sl = f.lay_out(
        &small,
        &Style::body(12.0, t.subtle).weight(600),
        Some(420.0),
    );
    let blanks = v.kind == Kind::Sketch && drawing && s.games.you.word.is_none();
    let (cell, gap) = (14.0, 5.0);
    let size = if word.chars().count() > 22 {
        18.0
    } else {
        24.0
    };
    let wl = f.lay_out(&word, &Style::display(size, t.ink).weight(800), Some(460.0));
    let ww = if blanks {
        word.chars().count() as f32 * (cell + gap) - gap
    } else {
        wl.width
    };
    let button = finish(s, v);
    let bw = button.map_or(0.0, |(l, _)| kit::pill_width(f, l) + 8.0);
    let clock = 48.0;
    let extra = if bw > 0.0 { bw + 12.0 } else { 0.0 };
    let w = (ww.max(sl.width) + 24.0 + 20.0 + clock + 12.0 + extra).min(room.w);
    // (over the page: centred on what the players' card leaves)
    let x = room.x + ((room.w - SIDE_W - 12.0 - w) / 2.0).max(0.0);
    let r = Rect::new(x, room.y + 8.0, w, BAR_H);
    let mut pressed = false;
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
                "games/word",
                Role::Heading,
                &format!("A word of {letters} letters{known}"),
                r,
            );
        } else {
            f.put_text(&wl, r.x + 24.0, r.y + 28.0 + (24.0 - size) / 2.0);
        }
        // the time: a number, and what's left of it under it
        let c = Rect::new(
            r.right() - 12.0 - clock - extra,
            r.y + (BAR_H - clock) / 2.0,
            clock,
            clock,
        );
        let whole = match v.phase {
            Phase::Drawing if v.kind == Kind::Memory => memory::times(v.level, v.secs).1,
            Phase::Drawing => Duration::from_secs(v.secs as u64),
            Phase::Looking => memory::times(v.level, v.secs).0,
            Phase::Picking => PICK,
            Phase::Handing => HAND,
            // (as it was when this began)
            _ => Duration::from_millis(v.left),
        };
        let part = (left.as_secs_f32() / whole.as_secs_f32().max(0.1)).clamp(0.0, 1.0);
        let hurry = drawing && left < Duration::from_secs((v.secs as u64 / 4).min(11));
        let colour = if hurry { t.coral } else { t.ink };
        f.put(Quad::rect(c.x, c.y, clock, clock, alpha(t.ink, 0.06)).radius(14.0));
        let track = clock - 16.0;
        let y = c.bottom() - 9.0;
        f.put(Quad::rect(c.x + 8.0, y, track, 3.0, alpha(t.ink, 0.12)).radius(1.5));
        f.put(Quad::rect(c.x + 8.0, y, track * part, 3.0, colour).radius(1.5));
        let secs = left.as_secs_f32().ceil() as u32;
        let n = f.lay_out(
            &secs.to_string(),
            &Style::body(18.0, colour).weight(800),
            None,
        );
        f.put_text(&n, c.x + (clock - n.width) / 2.0, c.y + 5.0);
        if let Some((label, ready)) = button {
            pressed = kit::pill(
                f,
                "games/done",
                Rect::new(r.right() - 12.0 - bw, r.y + 10.0, bw, 44.0),
                label,
                Look::Primary,
                ready,
            );
        }
    });
    if pressed {
        act(s, ops::DONE);
    }
    if !left.is_zero() {
        f.again_at(now + Duration::from_millis(200));
    }
}

/// What a player's doing, under their name, and whether it's news.
fn doing(p: &Player, v: &View) -> (String, bool) {
    if !p.here {
        return ("left".into(), false);
    }
    if v.kind == Kind::Memory && !matches!(v.phase, Phase::Lobby | Phase::Over) {
        let lives = match p.lives {
            1 => "last life".to_string(),
            n => format!("{n} lives"),
        };
        return match (p.out, v.phase) {
            (true, _) if p.votes > 0 => (format!("out · {} right", p.votes), false),
            (true, _) => ("out".into(), false),
            (_, Phase::Shown) if p.id == v.loser => (lives, true),
            (_, Phase::Drawing) if p.done && !p.sits => ("done".into(), true),
            _ if v.rounds > 1 => (lives, false),
            _ => (String::new(), false),
        };
    }
    if p.sits {
        return ("in from the next game".into(), false);
    }
    let on = p.id == v.drawer;
    match (v.kind, v.phase) {
        (_, Phase::Lobby | Phase::Over | Phase::Reveal) => (String::new(), false),
        (_, Phase::Picking) if on => ("picking a word".into(), true),
        (Kind::Sketch, Phase::Drawing | Phase::Shown) => match p.place {
            Some(0) => (format!("first +{}", p.gain), true),
            Some(_) => (format!("got it +{}", p.gain), true),
            None if v.phase == Phase::Drawing && on => ("drawing".into(), true),
            None if p.gain > 0 => (format!("drew it +{}", p.gain), true),
            None => (String::new(), false),
        },
        (Kind::Battle, Phase::Drawing) if p.done => ("done".into(), true),
        (Kind::Battle, Phase::Drawing) => ("drawing".into(), false),
        (Kind::Battle, Phase::Shown) => (
            format!(
                "{} {} +{}",
                p.votes,
                if p.votes == 1 { "vote" } else { "votes" },
                p.gain
            ),
            p.gain > 0,
        ),
        (_, Phase::Voting) if p.done => ("voted".into(), true),
        (Kind::Telephone, _) if on => ("has it now".into(), true),
        (Kind::Telephone, _) if v.steps.contains(&p.id) => ("drew it".into(), false),
        (Kind::Spy, Phase::Drawing) if on => ("drawing".into(), true),
        (Kind::Spy, Phase::Naming) if on => ("the spy".into(), true),
        _ => (String::new(), false),
    }
}

/// A player's row: their colour, name, what they're doing, and `right` (their points) or
/// room for something else.
fn player(f: &mut Frame, r: Rect, p: &Player, v: &View, me: &str, right: Option<String>) {
    let t = f.theme();
    let faint = if p.here { 1.0 } else { 0.4 };
    let cy = r.y + r.h / 2.0;
    let c = alpha(colour_of(v, &p.id), faint);
    f.put(Quad::rect(r.x, cy - 5.0, 10.0, 10.0, c).radius(5.0));
    let name = if p.id == me {
        format!("{} (you)", p.name)
    } else {
        p.name.clone()
    };
    let name = crate::shell::strips::ellipsize(&name, 20);
    let ink = alpha(t.ink, faint);
    if let Some(right) = right {
        let l = f.lay_out(&right, &Style::body(15.0, ink).weight(800), None);
        f.put_text(&l, r.right() - l.width, cy - l.height / 2.0);
    }
    let l = f.lay_out(&name, &Style::body(14.0, ink).weight(700), None);
    let (note, news) = doing(p, v);
    if note.is_empty() {
        f.put_text(&l, r.x + 20.0, cy - l.height / 2.0);
        return;
    }
    let colour = if news { t.coral } else { t.subtle };
    let n = f.lay_out(&note, &Style::body(12.0, colour).weight(600), None);
    let y = cy - (l.height + n.height) / 2.0;
    f.put_text(&l, r.x + 20.0, y);
    f.put_text(&n, r.x + 20.0, y + l.height);
}

/// Whether the game counts points.
fn scored(k: Kind) -> bool {
    matches!(k, Kind::Sketch | Kind::Battle)
}

/// The players, what's been said, and where to guess (or talk). In Spy, the vote too.
fn side(f: &mut Frame, room: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let me = my_id(s);
    let my = v.player(&me).filter(|p| p.here);
    let naming = v.phase == Phase::Naming && v.drawer == me;
    let can_type = my.is_some_and(|p| {
        v.kind != Kind::Sketch || (v.phase == Phase::Drawing && v.drawer != me && p.place.is_none())
    });
    // (Memory: whoever's out says who goes next)
    let bet = v.kind == Kind::Memory
        && matches!(v.phase, Phase::Looking | Phase::Drawing)
        && s.games.voted.is_none()
        && my.is_some_and(|p| p.out && !p.done);
    let accuse = v.kind == Kind::Spy
        && v.phase == Phase::Voting
        && s.games.voted.is_none()
        && my.is_some_and(|p| !p.done && !p.sits);
    let r = Rect::new(
        room.right() - SIDE_W,
        room.y + 8.0,
        SIDE_W,
        (room.h - 16.0).clamp(260.0, 680.0),
    );
    let (mut sent, mut leave, mut vote) = (false, false, None);
    let mut guess = s.games.guess.clone();
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::POPOVER_RADIUS);
        let inner = Rect::new(r.x + 20.0, r.y + 16.0, r.w - 40.0, r.h - 32.0);
        let l = f.lay_out(
            v.kind.name(),
            &Style::display(20.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, inner.x, inner.y + (32.0 - l.height) / 2.0);
        let bw = kit::pill_width(f, "Leave");
        leave = kit::pill(
            f,
            "games/leave",
            Rect::new(inner.right() - bw, inner.y, bw, 32.0),
            "Leave",
            Look::Secondary,
            true,
        );
        // the players: as many as leave room for some of what's said
        let top = inner.y + 32.0 + 12.0;
        let foot = inner.bottom() - 44.0;
        let list: Vec<&Player> = if scored(v.kind) {
            ranked(&v.players)
        } else {
            v.players.iter().collect()
        };
        let said = if accuse { 0.0 } else { 5.0 * LINE };
        let fit = (((foot - top - said - 24.0) / ROW).floor().max(1.0)) as usize;
        for (i, p) in list.iter().take(fit).enumerate() {
            let row = Rect::new(inner.x, top + i as f32 * ROW, inner.w, ROW);
            let score = scored(v.kind).then(|| p.score.to_string());
            player(f, row, p, v, &me, score);
            if (accuse && p.id != me && !p.sits) || (bet && p.here && !p.out) {
                let label = if bet { "Next out" } else { "The spy" };
                let bw = kit::pill_width(f, label);
                let n = format!("games/accuse/{i}");
                let b = Rect::new(row.right() - bw, row.y + 4.0, bw, 32.0);
                if kit::pill(f, &n, b, label, Look::Secondary, true) {
                    vote = Some(p.id.clone());
                }
                let what = if bet { "goes out next" } else { "is the spy" };
                f.describe(&n, Role::Button, &format!("{} {what}", p.name));
            }
        }
        let y = top + list.len().min(fit) as f32 * ROW + 12.0;
        f.put(Quad::rect(inner.x, y, inner.w, 1.0, t.line));
        // what's been said: the newest at the bottom
        let (from, to) = (y + 12.0, foot - 12.0);
        let n = (((to - from) / LINE).floor().max(0.0) as usize).min(s.games.lines.len());
        let lines = &s.games.lines[s.games.lines.len() - n..];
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
        // where to type, or why there's nothing to
        let field = Rect::new(inner.x, foot, inner.w, 44.0);
        if can_type {
            let hint = match v.kind {
                _ if naming => "What's the word?",
                Kind::Sketch => "What is it?",
                _ => "Say something",
            };
            f.column_in(field, 0.0, |f| {
                f.text_field(FIELD, &mut guess, hint, field.w);
            });
            sent = f.has_focus(FIELD) && f.take_key("Return", false);
        } else {
            let text = match v.phase {
                _ if my.is_none() => "Coming in…",
                Phase::Shown => "The next turn starts in a moment.",
                Phase::Picking if v.drawer == me => "Pick the word you'll draw.",
                Phase::Picking => "Get ready to guess.",
                _ if v.drawer == me => "Draw it: no letters or numbers.",
                _ => "You got it! The others are still guessing.",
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
    s.games.guess = guess;
    if can_type {
        // (ready to type in as the turn starts)
        if std::mem::take(&mut s.games.focus) && (naming || v.kind == Kind::Sketch) {
            f.focus(FIELD, 0);
            f.again_at(Instant::now());
        }
    } else if f.has_focus(FIELD) {
        f.unfocus();
    }
    if my_turn(s) && f.has_focus(FIELD) {
        // (a press on the page, or this turn begun: the keys are the tools')
        f.unfocus();
    }
    if sent {
        act(s, ops::GUESS);
        s.games.focus = true;
    }
    if let Some(who) = vote {
        act(s, &format!("{}{who}", ops::VOTE));
    }
    if leave {
        act(s, ops::LEAVE);
    }
}

/// A card in the middle, `size` inside its padding.
fn middle(f: &mut Frame, win: Rect, size: (f32, f32), build: impl FnOnce(&mut Frame, Rect)) {
    let w = (size.0 + 56.0).min(win.w - 32.0);
    let h = (size.1 + 56.0).min(win.h - 32.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::WINDOW_RADIUS);
        build(f, r.inset(28.0));
    });
}

/// The drawer's words: one to pick.
fn pick(f: &mut Frame, win: Rect, s: &mut State) {
    let t = f.theme();
    let words = s.games.you.offers.clone();
    if words.is_empty() {
        return;
    }
    let h = 36.0 + 12.0 + words.len() as f32 * 58.0 - 10.0;
    let mut picked = None;
    middle(f, win, (424.0, h), |f, r| {
        let l = f.lay_out(
            "Pick a word",
            &Style::display(28.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
        for (i, w) in words.iter().enumerate() {
            let b = Rect::new(r.x, r.y + 48.0 + i as f32 * 58.0, r.w, 48.0);
            if kit::pill(f, &format!("games/pick/{i}"), b, w, Look::Secondary, true) {
                picked = Some(i);
            }
        }
    });
    if let Some(i) = picked {
        act(s, &format!("{}{i}", ops::PICK));
    }
}

/// A drawing in `r` (its page white while it's on its way).
fn drawing(f: &mut Frame, r: Rect, s: &State, k: &str) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, [1.0; 4]).border(1.0, t.line));
    match s.games.pics.get(k) {
        Some(p) => f.picture_kept(&format!("games/{k}"), p.w, p.h, &p.rgba, r.inset(1.0)),
        None => {
            let l = f.lay_out(
                "On its way…",
                &Style::body(13.0, [0.4, 0.4, 0.4, 1.0]).weight(600),
                None,
            );
            f.put_text(
                &l,
                r.x + (r.w - l.width) / 2.0,
                r.y + (r.h - l.height) / 2.0,
            );
        }
    }
}

/// How `n` pictures (8 : 5, `under` more below each) go in `w` × `h`: columns, and each
/// one's width.
fn tiles(n: usize, w: f32, h: f32, under: f32, gap: f32) -> (usize, f32) {
    (1..=n.max(1))
        .map(|cols| {
            let rows = n.max(1).div_ceil(cols) as f32;
            let c = cols as f32;
            let by_w = (w - gap * (c - 1.0)) / c;
            let by_h = ((h - gap * (rows - 1.0)) / rows - under) * 1.6;
            (cols, by_w.min(by_h).max(40.0))
        })
        .fold((1, 0.0), |a, b| if b.1 > a.1 { b } else { a })
}

/// Battle: the drawings side by side, to vote on; then whose they are, and their votes.
fn gallery(f: &mut Frame, page: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let me = my_id(s);
    let voting = v.phase == Phase::Voting;
    if v.entries.is_empty() {
        return;
    }
    let may = voting
        && s.games.voted.is_none()
        && v.player(&me).is_some_and(|p| p.here && !p.done && !p.sits);
    let best = v.entries.iter().map(|e| e.votes).max().unwrap_or(0);
    let mut vote = None;
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        let r = page.inset(20.0);
        let (gap, under) = (16.0, 46.0);
        let (cols, w) = tiles(v.entries.len(), r.w, r.h, under, gap);
        let h = w / 1.6;
        let rows = v.entries.len().div_ceil(cols) as f32;
        let top = r.y + ((r.h - rows * (h + under + gap) + gap) / 2.0).max(0.0);
        for (i, e) in v.entries.iter().enumerate() {
            let (c, row) = (i % cols, i / cols);
            // (the last row in the middle too)
            let here = (v.entries.len() - row * cols).min(cols) as f32;
            let x0 = r.x + (r.w - here * (w + gap) + gap) / 2.0;
            let p = Rect::new(
                x0 + c as f32 * (w + gap),
                top + row as f32 * (h + under + gap),
                w,
                h,
            );
            let picked = s.games.voted.as_deref() == Some(i.to_string().as_str());
            if (!voting && e.votes == best && best > 0) || (voting && picked) {
                f.put(Quad::rect(p.x - 4.0, p.y - 4.0, p.w + 8.0, p.h + 8.0, t.coral).radius(6.0));
            }
            drawing(f, p, s, &key(v, i));
            let y = p.bottom() + 10.0;
            if voting {
                let yours = s.games.you.yours == Some(i as u32);
                if yours || picked || !may {
                    let text = match (yours, picked) {
                        (true, _) => "Yours",
                        (_, true) => "Your vote",
                        _ => "",
                    };
                    kit::put_line(f, text, p.x, y + 6.0, 13.0, t.subtle, 600, None);
                } else {
                    let bw = kit::pill_width(f, "Vote").max(72.0).min(p.w);
                    let n = format!("games/vote/{i}");
                    let b = Rect::new(p.x, y, bw, 32.0);
                    if kit::pill(f, &n, b, "Vote", Look::Secondary, true) {
                        vote = Some(i);
                    }
                    f.describe(&n, Role::Button, &format!("Vote for drawing {}", i + 1));
                }
                continue;
            }
            let gain = v.player(&e.by).map_or(0, |p| p.gain);
            let name = name_of(v, &e.by);
            let nw = kit::put_line(f, &name, p.x, y, 14.0, t.ink, 700, None);
            let votes = if e.votes == 1 { "vote" } else { "votes" };
            let text = format!("{} {votes} · +{gain}", e.votes);
            let colour = if gain > 0 { t.coral } else { t.subtle };
            // (under the name when there's no room beside it)
            let (x, dy) = if nw + 110.0 < p.w {
                (p.x + nw + 8.0, 1.0)
            } else {
                (p.x, 18.0)
            };
            kit::put_line(f, &text, x, y + dy, 13.0, colour, 600, None);
        }
    });
    if let Some(i) = vote {
        act(s, &format!("{}{i}", ops::VOTE));
    }
}

/// The round's picture, on a page in `r`.
fn original(f: &mut Frame, r: Rect, v: &View) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, [1.0; 4]).border(1.0, t.line));
    let thick = (r.w / 200.0).max(1.5);
    for l in memory::picture(v.level, v.seed, r.w as f64, r.h as f64) {
        for w in l.windows(2) {
            let at = |p: &drills::svg::Pt| (r.x + p.x as f32, r.y + p.y as f32);
            f.put(Quad::segment(
                at(&w[0]),
                at(&w[1]),
                thick,
                [0.09, 0.09, 0.1, 1.0],
            ));
        }
    }
}

/// Memory: the picture, for as long as it shows.
fn look(f: &mut Frame, page: Rect, v: &View) {
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        let r = page.inset(24.0);
        let h = r.h.min(r.w / 1.6);
        let w = h * 1.6;
        original(
            f,
            Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h),
            v,
        );
    });
}

/// Memory: the picture, and what everyone made of it, with their scores.
fn scores(f: &mut Frame, page: Rect, s: &State, v: &View) {
    let t = f.theme();
    if v.entries.is_empty() {
        return;
    }
    let low = v.entries.last().map_or(0, |e| e.votes);
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        let r = page.inset(20.0);
        let (gap, under) = (16.0, 34.0);
        let n = v.entries.len() + 1;
        let (cols, w) = tiles(n, r.w, r.h, under, gap);
        let h = w / 1.6;
        let rows = n.div_ceil(cols) as f32;
        let top = r.y + ((r.h - rows * (h + under + gap) + gap) / 2.0).max(0.0);
        for i in 0..n {
            let (c, row) = (i % cols, i / cols);
            let here = (n - row * cols).min(cols) as f32;
            let x0 = r.x + (r.w - here * (w + gap) + gap) / 2.0;
            let p = Rect::new(
                x0 + c as f32 * (w + gap),
                top + row as f32 * (h + under + gap),
                w,
                h,
            );
            let y = p.bottom() + 8.0;
            let Some(e) = i.checked_sub(1).map(|i| &v.entries[i]) else {
                original(f, p, v);
                kit::put_line(f, "The picture", p.x, y, 14.0, t.subtle, 700, None);
                continue;
            };
            let last = e.votes == low;
            if last {
                f.put(Quad::rect(p.x - 4.0, p.y - 4.0, p.w + 8.0, p.h + 8.0, t.coral).radius(6.0));
            }
            drawing(f, p, s, &key(v, i - 1));
            let name = name_of(v, &e.by);
            kit::put_line(f, &name, p.x, y, 14.0, t.ink, 700, None);
            let ink = if last { t.coral } else { t.ink };
            let l = f.lay_out(
                &e.votes.to_string(),
                &Style::display(18.0, ink).weight(800),
                None,
            );
            f.put_text(&l, p.right() - l.width, y - 2.0);
        }
    });
}

/// Telephone: a step at a time, what each one drew.
fn reveal(f: &mut Frame, page: Rect, s: &State, v: &View) {
    let t = f.theme();
    let i = v.step as usize;
    let last = i + 1 == v.steps.len();
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        let r = page.inset(24.0);
        let h = (r.h - 60.0).min(r.w / 1.6);
        let w = h * 1.6;
        let p = Rect::new(r.x + (r.w - w) / 2.0, r.y, w, h);
        drawing(f, p, s, &key(v, i));
        let who = v.steps.get(i).map_or_else(String::new, |id| name_of(v, id));
        let text = format!("{} of {} · {who}", i + 1, v.steps.len());
        kit::put_line(f, &text, p.x, p.bottom() + 12.0, 14.0, t.subtle, 600, None);
        if last && !v.said.is_empty() {
            let l = f.lay_out(
                &format!("{who} says: {}", v.said),
                &Style::display(22.0, t.ink).weight(800),
                Some(p.w),
            );
            f.put_text(&l, p.x, p.bottom() + 32.0);
        }
    });
}

/// How many players' rows a card in the middle shows.
fn rows(win: Rect, n: usize) -> usize {
    n.min((((win.h - 420.0) / ROW).floor().max(2.0)) as usize)
}

/// Leave on the left; on the right what the host can do, the main one last. What was
/// pressed.
fn buttons(f: &mut Frame, r: Rect, go: &[(&'static str, &str, bool)]) -> Option<&'static str> {
    let y = r.bottom() - 44.0;
    let lw = kit::pill_width(f, "Leave") + 16.0;
    let mut out = None;
    let leave = Rect::new(r.x, y, lw, 44.0);
    if kit::pill(f, "games/leave", leave, "Leave", Look::Secondary, true) {
        out = Some(ops::LEAVE);
    }
    let mut x = r.right();
    for (i, (op, label, ready)) in go.iter().enumerate().rev() {
        let w = kit::pill_width(f, label) + 24.0;
        x -= w;
        let look = if i + 1 == go.len() {
            Look::Primary
        } else {
            Look::Secondary
        };
        let name = if *op == ops::START {
            "games/start"
        } else {
            "games/lobby"
        };
        if kit::pill(f, name, Rect::new(x, y, w, 44.0), label, look, *ready) {
            out = Some(op);
        }
        x -= 10.0;
    }
    out
}

/// A quiet line on the right of the buttons' row, `right` clear of it.
fn aside(f: &mut Frame, r: Rect, text: &str, right: f32) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::body(13.0, t.subtle).weight(600), None);
    f.put_text(
        &l,
        r.right() - right - l.width,
        r.bottom() - 22.0 - l.height / 2.0,
    );
}

/// Before a game: which one, its settings, the code to send, and who's here.
fn lobby(f: &mut Frame, win: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let host = is_host(s);
    let me = my_id(s);
    let n = rows(win, v.players.len());
    // (in the session, but their app hasn't said it can play)
    let waiting: Vec<String> = s
        .together
        .info
        .iter()
        .flat_map(|i| &i.members)
        .filter(|m| v.player(&m.id).is_none())
        .map(|m| m.name.clone())
        .collect();
    let k = v.kind;
    let numbers = |x: &[u32]| x.iter().map(u32::to_string).collect::<Vec<_>>();
    let at = |x: &[u32], now: u32| x.iter().position(|n| *n == now).unwrap_or(0);
    // the settings this game has: (what, its label, what to pick from, picked)
    let mut set: Vec<(&str, &str, Vec<String>, usize)> = Vec::new();
    if k.rounds().len() > 1 {
        let label = if k == Kind::Spy {
            "Strokes each"
        } else if k == Kind::Memory {
            "Lives"
        } else {
            "Rounds"
        };
        set.push((
            "rounds",
            label,
            numbers(k.rounds()),
            at(k.rounds(), v.rounds),
        ));
    }
    let label = if k == Kind::Spy {
        "Seconds for a stroke"
    } else {
        "Seconds to draw"
    };
    set.push(("secs", label, numbers(k.seconds()), at(k.seconds(), v.secs)));
    if k == Kind::Sketch {
        set.push((
            "choices",
            "Words to pick from",
            numbers(&CHOICES),
            at(&CHOICES, v.choices),
        ));
    }
    let (tile, gap) = (64.0f32, 10.0f32);
    let left_h = Kind::ALL.len() as f32 * (tile + gap) - gap;
    let extra = if waiting.is_empty() { 0.0 } else { 40.0 };
    let right_h = 3.0 * 68.0 + 24.0 + n as f32 * ROW + extra;
    let h = 36.0 + 20.0 + 44.0 + 24.0 + left_h.max(right_h) + 28.0 + 44.0;
    let mut acts: Vec<String> = Vec::new();
    middle(f, win, (704.0, h), |f, r| {
        let l = f.lay_out("Games", &Style::display(28.0, t.ink).weight(800), None);
        f.put_text(&l, r.x, r.y + (36.0 - l.height) / 2.0);
        // the code
        let mut y = r.y + 36.0 + 20.0;
        let code = s
            .together
            .info
            .as_ref()
            .and_then(|i| i.to_send().map(String::from));
        let label = if s.together.copied {
            "Copied"
        } else {
            "Copy code"
        };
        let bw = kit::pill_width(f, label) + 8.0;
        let b = Rect::new(r.x, y, r.w - bw - 10.0, 44.0);
        f.put(Quad::rect(b.x, b.y, b.w, b.h, kit::well()).radius(12.0));
        let start = f.here();
        let l = f.lay_out(
            "Send this to your friends:",
            &Style::body(13.0, t.subtle).weight(600),
            None,
        );
        f.put_text(&l, b.x + 14.0, y + (44.0 - l.height) / 2.0);
        let look = match &code {
            Some(c) if c.len() < 12 => Style::body(22.0, t.ink).weight(800),
            _ => Style::body(13.0, t.ink).weight(600),
        };
        let c = f.lay_out(code.as_deref().unwrap_or("Making a code…"), &look, None);
        f.put_text(&c, b.x + 14.0 + l.width + 10.0, y + (44.0 - c.height) / 2.0);
        f.clip_from(start, Rect::new(b.x + 14.0, y, b.w - 28.0, 44.0));
        let b = Rect::new(r.right() - bw, y, bw, 44.0);
        if kit::pill(f, "games/copy", b, label, Look::Secondary, true) {
            acts.push(together::COPY.into());
        }
        y += 44.0 + 24.0;
        // the games, on the left
        let lw = (r.w - 32.0) / 2.0;
        for (i, g) in Kind::ALL.into_iter().enumerate() {
            let b = Rect::new(r.x, y + i as f32 * (tile + gap), lw, tile);
            let name = format!("games/kind/{i}");
            let on = g == k;
            let res = f.interact(id(&name), b);
            let over = host && res.hovered && !on;
            let bg = if over {
                crate::shell::header::mix(t.card, t.ink, 0.05)
            } else {
                t.card
            };
            f.put(Quad::rect(b.x, b.y, b.w, b.h, bg).radius(16.0).border(
                if on { 2.0 } else { 1.0 },
                if on { t.coral } else { t.line },
            ));
            let picked = if on { ", picked" } else { "" };
            f.describe(
                &name,
                Role::Button,
                &format!("{}: {}{picked}", g.name(), g.about()),
            );
            let ink = if on || host { t.ink } else { t.subtle };
            let few = format!("{}+ players", g.fewest());
            let fl = f.lay_out(&few, &Style::body(12.0, t.subtle).weight(600), None);
            f.put_text(&fl, b.right() - 16.0 - fl.width, b.y + 12.0);
            kit::put_line(f, g.name(), b.x + 16.0, b.y + 9.0, 16.0, ink, 800, None);
            let w = Some(b.w - 32.0);
            kit::put_line(f, g.about(), b.x + 16.0, b.y + 34.0, 12.0, t.subtle, 500, w);
            if res.clicked && host && !on {
                acts.push(format!("{}kind {i}", ops::SET));
            }
        }
        // its settings and who's here, on the right
        let x = r.right() - lw;
        for (what, label, each, now) in &set {
            kit::put_line(f, label, x, y, 13.0, t.subtle, 600, None);
            if host {
                let each: Vec<&str> = each.iter().map(String::as_str).collect();
                let mut picked = *now;
                let b = Rect::new(x, y + 20.0, lw, 36.0);
                if kit::choices(f, &format!("games/set/{what}"), b, &each, &mut picked) {
                    acts.push(format!("{}{what} {picked}", ops::SET));
                }
                y += 68.0;
            } else {
                let l = f.lay_out(&each[*now], &Style::body(14.0, t.ink).weight(800), None);
                f.put_text(&l, x + lw - l.width, y - 1.0);
                y += 28.0;
            }
        }
        kit::put_line(f, "Playing", x, y, 13.0, t.subtle, 600, None);
        y += 22.0;
        for p in v.players.iter().take(n) {
            player(f, Rect::new(x, y, lw, ROW), p, v, &me, None);
            y += ROW;
        }
        if !waiting.is_empty() {
            let text = format!(
                "Waiting for {}. They need the newest Krayumi to play.",
                waiting.join(", ")
            );
            kit::put_line(f, &text, x, y + 4.0, 12.0, t.subtle, 500, Some(lw));
        }
        let ready = v.enough();
        let go: &[_] = if host {
            &[(ops::START, "Start", ready)]
        } else {
            &[]
        };
        acts.extend(buttons(f, r, go).map(String::from));
        if !host {
            aside(f, r, "The host picks a game and starts it", 0.0);
        } else if !ready {
            let here = v.players.iter().filter(|p| p.here).count();
            let text = if k.fewest() - here == 1 {
                "One more person, and you can start"
            } else {
                "Two more people, and you can start"
            };
            let w = kit::pill_width(f, "Start") + 24.0;
            aside(f, r, text, w + 12.0);
        }
    });
    for a in acts {
        act(s, &a);
    }
}

/// The end: who won, or what became of the word.
fn ending(f: &mut Frame, win: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let host = is_host(s);
    let me = my_id(s);
    let mut list = ranked(&v.players);
    if v.kind == Kind::Memory {
        // (the last one in first; whoever only watched after them all)
        list.sort_by_key(|p| p.place.unwrap_or(u32::MAX));
    }
    let best = list.first().map_or(0, |p| p.score);
    let won: Vec<&str> = list
        .iter()
        .filter(|p| p.score == best && best > 0)
        .map(|p| p.name.as_str())
        .collect();
    let spy = name_of(v, &v.spy);
    let (title, about) = match v.kind {
        _ if v.stopped => (
            "The game stopped".to_string(),
            "Someone it couldn't go on without has left.".to_string(),
        ),
        Kind::Memory => {
            let eye = v.players.iter().map(|p| p.votes).max().unwrap_or(0);
            let sharp: Vec<&str> = v
                .players
                .iter()
                .filter(|p| p.votes == eye && eye > 0)
                .map(|p| p.name.as_str())
                .collect();
            let who = list.first().map_or("Someone", |p| p.name.as_str());
            let about = if sharp.is_empty() {
                "The last one in.".to_string()
            } else {
                format!("The last one in. Best eye: {}.", sharp.join(" and "))
            };
            (format!("{who} wins!"), about)
        }
        Kind::Telephone if v.said.is_empty() => (
            format!("It started as {}", v.word),
            "Nobody said what it became. See for yourselves.".to_string(),
        ),
        Kind::Telephone => (format!("{} became {}", v.word, v.said), String::new()),
        Kind::Spy => {
            let gone = v.player(&v.spy).is_none_or(|p| !p.here);
            let title = if v.spy_won {
                format!("{spy} the spy wins!")
            } else {
                "The spy loses!".to_string()
            };
            let how = match (v.caught, v.spy_won) {
                (false, false) if gone => format!("{spy} was the spy, and left."),
                (false, _) => format!("{spy} was the spy, and you didn't find them."),
                (true, true) => format!("You found {spy}, but they knew the word."),
                (true, false) if v.said.is_empty() => {
                    format!("You found {spy}, and they didn't know the word.")
                }
                (true, false) => format!("You found {spy}, who guessed “{}”.", v.said),
            };
            (title, format!("{how} The word was {}.", v.word))
        }
        _ => (
            match won.len() {
                0 => "Nobody scored".to_string(),
                1 => format!("{} wins!", won[0]),
                _ => format!("{} tie!", won.join(" and ")),
            },
            String::new(),
        ),
    };
    // Telephone's drawings, all of them; else the players
    let strip = v.kind == Kind::Telephone && !v.steps.is_empty();
    let w: f32 = if strip { 760.0 } else { 480.0 };
    let w = w.min(win.w - 88.0);
    let title = f.lay_out(&title, &Style::display(28.0, t.ink).weight(800), Some(w));
    let about = f.lay_out(&about, &Style::body(14.0, t.subtle).weight(500), Some(w));
    let head = title.height + 8.0 + about.height + 16.0;
    let n = rows(win, list.len());
    let (gap, under) = (14.0, 26.0);
    let room = (win.h - 200.0 - head).max(120.0);
    let (cols, tw) = tiles(v.steps.len(), w, room.min(460.0), under, gap);
    let body = if strip {
        let rows = v.steps.len().div_ceil(cols) as f32;
        rows * (tw / 1.6 + under + gap) - gap
    } else if v.stopped {
        0.0
    } else {
        n as f32 * 48.0
    };
    let mut pressed = None;
    middle(f, win, (w, head + body + 24.0 + 44.0), |f, r| {
        f.put_text(&title, r.x, r.y);
        f.put_text(&about, r.x, r.y + title.height + 8.0);
        let y = r.y + head;
        if strip {
            for (i, by) in v.steps.iter().enumerate() {
                let c = cols as f32;
                let p = Rect::new(
                    r.x + (r.w - c * (tw + gap) + gap) / 2.0 + (i % cols) as f32 * (tw + gap),
                    y + (i / cols) as f32 * (tw / 1.6 + under + gap),
                    tw,
                    tw / 1.6,
                );
                drawing(f, p, s, &key(v, i));
                let text = format!("{}. {}", i + 1, name_of(v, by));
                kit::put_line(f, &text, p.x, p.bottom() + 6.0, 13.0, t.ink, 600, None);
            }
        } else if !v.stopped {
            for (i, p) in list.iter().take(n).enumerate() {
                let row = Rect::new(r.x, y + i as f32 * 48.0, r.w, 44.0);
                let spy = v.kind == Kind::Spy;
                if (i == 0 && best > 0 && !spy) || (spy && p.id == v.spy) {
                    let tint = alpha(t.coral, 0.14);
                    f.put(Quad::rect(row.x - 8.0, row.y, row.w + 16.0, row.h, tint).radius(14.0));
                }
                if spy {
                    let votes = if p.votes == 1 { "vote" } else { "votes" };
                    let right = Some(format!("{} {votes}", p.votes));
                    let r = Rect::new(row.x + 4.0, row.y, row.w - 8.0, 44.0);
                    player(f, r, p, v, &me, right);
                    continue;
                }
                // (the same points: the same place)
                let memory = v.kind == Kind::Memory;
                let place = if memory {
                    p.place.map_or(list.len(), |n| n as usize + 1)
                } else {
                    1 + list.iter().filter(|x| x.score > p.score).count()
                };
                let at = (row.x + 4.0, row.y + 12.0);
                kit::put_line(f, &place.to_string(), at.0, at.1, 15.0, t.subtle, 800, None);
                let r = Rect::new(row.x + 28.0, row.y, row.w - 32.0, 44.0);
                let right = if memory {
                    match p.votes {
                        0 => String::new(),
                        1 => "1 right bet".into(),
                        n => format!("{n} right bets"),
                    }
                } else {
                    p.score.to_string()
                };
                player(f, r, p, v, &me, Some(right));
            }
        }
        let go: &[_] = if host {
            &[
                (ops::LOBBY, "Other games", true),
                (ops::START, "Play again", v.enough()),
            ]
        } else {
            &[]
        };
        pressed = buttons(f, r, go);
        if !host {
            aside(f, r, "The host can start another", 0.0);
        }
    });
    if let Some(op) = pressed {
        act(s, op);
    }
}

/// A game as a screenshot or a check shows it: `what` is a game and a moment in it
/// ("sketch-pick", "battle-vote", "telephone-reveal", "spy-over"…), or "lobby".
pub fn pretend(s: &mut State, what: &str) {
    use crate::shell::engine::games::pictures::Pic;
    let kr = |b: u8| krayumi_share::SecretKey::from_bytes(&[b; 32]).public();
    let names = ["Mina", "Rin", "Sam", "Ana"];
    let members: Vec<krayumi_share::Member> = names
        .iter()
        .enumerate()
        .map(|(i, n)| krayumi_share::Member {
            id: kr(i as u8 + 1).to_string(),
            name: (*n).into(),
            addr: krayumi_share::EndpointAddr::new(kr(i as u8 + 1)),
            badge: false,
        })
        .collect();
    let (game, at) = what.split_once('-').unwrap_or((what, ""));
    let kind = match game {
        "battle" => Kind::Battle,
        "telephone" => Kind::Telephone,
        "spy" => Kind::Spy,
        "memory" => Kind::Memory,
        _ => Kind::Sketch,
    };
    let phase = match at {
        _ if game == "lobby" => Phase::Lobby,
        "pick" => Phase::Picking,
        "look" => Phase::Looking,
        "vote" => Phase::Voting,
        "name" => Phase::Naming,
        "shown" => Phase::Shown,
        "reveal" => Phase::Reveal,
        "over" => Phase::Over,
        _ => Phase::Drawing,
    };
    let ids: Vec<String> = members.iter().map(|m| m.id.clone()).collect();
    let mine = matches!(at, "pick" | "draw" | "name");
    let drawer = usize::from(!mine);
    let busy = matches!(phase, Phase::Drawing | Phase::Shown);
    let players = members
        .iter()
        .enumerate()
        .map(|(i, m)| Player {
            id: m.id.clone(),
            name: m.name.clone(),
            score: if phase == Phase::Lobby {
                0
            } else {
                [820, 1240, 400, 655][i]
            },
            place: match kind {
                Kind::Sketch if busy && i == 3 => Some(0),
                Kind::Memory if phase == Phase::Over => Some([1, 0, 3, 2][i]),
                _ => None,
            },
            gain: match (kind, phase, i) {
                (Kind::Sketch, _, 3) if busy => 500,
                (Kind::Sketch, Phase::Shown, i) if i == drawer => 155,
                (Kind::Battle, Phase::Shown, 1) => 500,
                (Kind::Battle, Phase::Shown, 0) => 400,
                _ => 0,
            },
            votes: match (kind, phase) {
                (Kind::Battle, Phase::Shown) => [1, 3, 0, 0][i],
                (Kind::Spy, Phase::Over) => [1, 3, 0, 0][i],
                _ => 0,
            },
            here: true,
            lives: 1,
            // (Memory: this person's out, unless it's their drawing)
            out: kind == Kind::Memory
                && (at == "bet" && i == 0
                    || phase == Phase::Over && i != 1
                    || phase == Phase::Shown && i == 3),
            ..Default::default()
        })
        .collect();
    s.together.info = Some(crate::shell::engine::together::net::Info {
        invite: "pp1-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEfGhIjKl".into(),
        code: krayumi_share::Code::Short("7M4P-K2QX".into()),
        me: members[0].clone(),
        members,
        host: true,
    });
    s.together.synced = true;
    let (rounds, secs) = kind.usual();
    let told = matches!(phase, Phase::Shown | Phase::Reveal | Phase::Over);
    let v = View {
        kind,
        phase,
        players,
        round: 1,
        rounds,
        secs,
        choices: 3,
        game: 1,
        turn: 6,
        drawer: ids[drawer].clone(),
        word: match kind {
            Kind::Battle => "a penguin on holiday".into(),
            Kind::Sketch if at == "hint" => "_c_ __e__".into(),
            Kind::Sketch if phase == Phase::Drawing => "___ _____".into(),
            _ if told => "ice cream".into(),
            _ => String::new(),
        },
        level: 4,
        seed: 11,
        loser: if kind == Kind::Memory && told {
            ids[3].clone()
        } else {
            String::new()
        },
        entries: if kind == Kind::Memory && phase == Phase::Shown {
            [(1, 91), (0, 78), (2, 64), (3, 41)]
                .iter()
                .map(|(i, n)| crate::shell::engine::games::rules::Entry {
                    by: ids[*i].clone(),
                    votes: *n,
                })
                .collect()
        } else if kind == Kind::Battle && phase != Phase::Drawing {
            [(2, 0), (1, 3), (0, 1), (3, 0)]
                .iter()
                .map(|(i, n)| crate::shell::engine::games::rules::Entry {
                    by: if told { ids[*i].clone() } else { String::new() },
                    votes: if told { *n } else { 0 },
                })
                .collect()
        } else {
            Vec::new()
        },
        steps: if kind == Kind::Telephone && told {
            ids.clone()
        } else {
            Vec::new()
        },
        step: if phase == Phase::Reveal { 3 } else { 0 },
        said: if told { "a lighthouse" } else { "" }.into(),
        spy: if phase == Phase::Over {
            ids[1].clone()
        } else {
            String::new()
        },
        caught: true,
        left: 40_000,
        ..Default::default()
    };
    let x = &mut s.games;
    // (drawings that came: a few lines each)
    for n in 0..4usize {
        let mut px = vec![255u8; 640 * 400 * 4];
        for i in 0..3600usize {
            let a = i as f32 * 0.001_745 * 1.0;
            let (rx, ry) = (90.0 + n as f32 * 34.0, 120.0 - n as f32 * 18.0);
            let (cx, cy) = (
                320.0 + rx * a.cos(),
                200.0 + ry * (a * (1.0 + n as f32)).sin(),
            );
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1), (2, 0), (0, 2)] {
                let k = ((cy as usize + dy) * 640 + cx as usize + dx) * 4;
                px[k..k + 3].copy_from_slice(&[30, 30, 40]);
            }
        }
        x.pics.insert(
            key(&v, n),
            Pic {
                w: 640,
                h: 400,
                rgba: px.into(),
                png: Vec::new().into(),
            },
        );
    }
    x.view = Some(v);
    match phase {
        Phase::Picking => {
            x.you.offers = ["ice cream", "lighthouse", "juggling"]
                .map(String::from)
                .into();
        }
        Phase::Voting if kind == Kind::Battle => x.you.yours = Some(2),
        _ if kind == Kind::Spy && at == "spy" => x.you.spy = true,
        _ if kind == Kind::Spy || (at == "draw" && kind != Kind::Battle) => {
            x.you.word = Some("ice cream".into());
        }
        _ => {}
    }
    x.until = Instant::now() + Duration::from_secs(if phase == Phase::Drawing { 17 } else { 9 });
    let talk: &[(&str, &str, Said)] = if kind == Kind::Sketch {
        &[
            ("", "Rin is drawing", Said::Note),
            ("Sam", "a mountain", Said::Guess),
            ("Ana", "", Said::Right),
            ("Mina", "ice creem", Said::Close),
        ]
    } else {
        &[
            ("Sam", "I have no idea", Said::Guess),
            ("Ana", "ha", Said::Guess),
        ]
    };
    for (who, text, w) in talk {
        x.lines.push(crate::shell::engine::games::Line {
            who: (*who).into(),
            text: (*text).into(),
            what: *w,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use krayumi_gpu::NoAtlas;
    use krayumi_ui::ui::{Key, Ui};

    const WIN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1440.0,
        h: 900.0,
    };

    fn pass(ui: &mut Ui, s: &mut State) {
        ui.pass(&mut NoAtlas, WIN.w, WIN.h, |f| {
            build(f, WIN, WIN.inset(80.0), s);
        });
    }

    /// A moment in a game with what's called `label` clicked: what that asked for.
    fn click(what: &str, label: &str) -> Vec<Action> {
        let mut s = State::demo();
        pretend(&mut s, what);
        krayumi_ui::ui::keep_names(true);
        let mut ui = Ui::new(1.0);
        ui.a11y_wanted = true;
        pass(&mut ui, &mut s);
        let r = ui
            .nodes()
            .iter()
            .find(|n| n.name == label)
            .unwrap_or_else(|| panic!("{what}: no {label}"))
            .rect;
        ui.pointer_moved(r.x + r.w / 2.0, r.y + r.h / 2.0);
        ui.pointer_button(true);
        pass(&mut ui, &mut s);
        ui.pointer_button(false);
        pass(&mut ui, &mut s);
        s.actions
    }

    #[test]
    fn each_button_asks_for_its_own() {
        let mut s = State::demo();
        pretend(&mut s, "lobby");
        let rin = s.games.view.as_ref().unwrap().players[1].id.clone();
        for (what, label, op) in [
            ("sketch-pick", "lighthouse", format!("{}1", ops::PICK)),
            (
                "battle-vote",
                "Vote for drawing 2",
                format!("{}1", ops::VOTE),
            ),
            ("spy-vote", "Rin is the spy", format!("{}{rin}", ops::VOTE)),
            ("telephone-draw", "Pass it on", ops::DONE.into()),
            ("battle-draw", "I'm done", ops::DONE.into()),
            ("memory-draw", "I'm done", ops::DONE.into()),
            (
                "memory-bet",
                "Rin goes out next",
                format!("{}{rin}", ops::VOTE),
            ),
            ("lobby", "Start", ops::START.into()),
            ("battle-over", "Other games", ops::LOBBY.into()),
            ("spy-over", "Play again", ops::START.into()),
        ] {
            assert_eq!(click(what, label), [Action::Other(op)], "{what}");
        }
        let battle = format!("Battle: {}", Kind::Battle.about());
        assert_eq!(
            click("lobby", &battle),
            [Action::Other(format!("{}kind 1", ops::SET))]
        );
        // (no stroke yet: nothing to submit)
        assert!(click("spy-draw", "Submit").is_empty());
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
        for what in ["sketch-guess", "telephone-name", "spy-name"] {
            let mut s = State::demo();
            pretend(&mut s, what);
            s.games.focus = true;
            let mut ui = Ui::new(1.0);
            pass(&mut ui, &mut s);
            assert!(ui.typing(), "{what}: ready to type in");
            for round in ["ca", "do"] {
                for c in round.chars() {
                    let c = c.to_string();
                    ui.key(typed(&c, &c));
                    pass(&mut ui, &mut s);
                }
                assert_eq!(s.games.guess, round);
                ui.key(typed("Return", ""));
                pass(&mut ui, &mut s);
                assert_eq!(
                    std::mem::take(&mut s.actions),
                    [Action::Other(ops::GUESS.into())]
                );
                s.games.guess.clear();
                pass(&mut ui, &mut s);
            }
            pretend(&mut s, "sketch-draw");
            pass(&mut ui, &mut s);
            pass(&mut ui, &mut s);
            assert!(!ui.typing(), "the drawer draws");
        }
    }

    #[test]
    fn pictures_fill_the_room_they_have() {
        assert_eq!(tiles(1, 800.0, 2000.0, 40.0, 10.0), (1, 800.0));
        assert_eq!(tiles(4, 1000.0, 700.0, 40.0, 16.0).0, 2);
        for n in 1..12 {
            let (cols, w) = tiles(n, 900.0, 600.0, 40.0, 16.0);
            let rows = n.div_ceil(cols) as f32;
            assert!(cols as f32 * (w + 16.0) <= 917.0);
            assert!(rows * (w / 1.6 + 40.0 + 16.0) <= 617.0, "{n}");
        }
    }
}
