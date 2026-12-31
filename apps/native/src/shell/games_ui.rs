//! Games on screen ([`super::engine::games`]): the lobby they're picked in; over the page,
//! the word (or prompt) and the time; at the bottom right, the players and what's said (the
//! top right is the layers' and the colours'); and each
//! game's own cards: picking a word, the drawings to vote on or scored, Telephone's steps,
//! Mashup's creatures, Flipbooks playing, who won. What's to be drawn from (Copycat's
//! picture, Flipbook's last frame) stands on the left. The page itself is the session's
//! canvas.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind as Look, Rect, id};

use crate::shell::engine::games::chain::{EDGE, FPS, PARTS};
use crate::shell::engine::games::rules::{
    CHOICES, HAND, Kind, PICK, Phase, Player, STROKES, View, ranked,
};
use crate::shell::engine::games::twist::Twist;
use crate::shell::engine::games::{Said, colour_of, key, my_turn, ops, page_key};
use crate::shell::engine::games::{memory, teams};
use crate::shell::engine::together::ops as together;
use crate::shell::kit;
use crate::state::{Action, State};

const SIDE_W: f32 = 280.0;
/// The card on the left with what's drawn from.
const FROM_W: f32 = 300.0;
const BAR_H: f32 = 64.0;
const ROW: f32 = 40.0;
const LINE: f32 = 22.0;
const FIELD: &str = "games/guess";

/// What this person draws from stands beside the page: Copycat's picture, Flipbook's frame
/// before.
fn draws_from(v: &View, me: &str) -> bool {
    if !v.draws(me) {
        return false;
    }
    match v.kind {
        Kind::Copycat => v.phase == Phase::Drawing,
        Kind::Flipbook => {
            matches!(v.phase, Phase::Getting | Phase::Drawing) && v.before(me).is_some()
        }
        _ => false,
    }
}

/// The page keeps clear of the word above it and the players beside it.
pub fn fit_inset(sides: [f32; 4], s: &State) -> [f32; 4] {
    match &s.games.view {
        Some(v) if !matches!(v.phase, Phase::Lobby | Phase::Over) => [
            sides[0]
                + if draws_from(v, &my_id(s)) {
                    FROM_W + 12.0
                } else {
                    0.0
                },
            sides[1] + BAR_H + 12.0,
            sides[2] + SIDE_W + 12.0,
            sides[3],
        ],
        _ => sides,
    }
}

/// What stands beside the page while a game's on: the word and the time, the players, what's
/// drawn from. Under the corners' own cards. `card`: the canvas's, that the page is in.
pub fn beside(f: &mut Frame, room: Rect, card: Rect, s: &mut State) {
    let Some(v) = s.games.view.clone() else {
        return;
    };
    if matches!(v.phase, Phase::Lobby | Phase::Over) {
        return;
    }
    let me = my_id(s);
    over_page(f, card, s, &v);
    bar(f, room, s, &v);
    side(f, room, s, &v);
    if draws_from(&v, &me) {
        from(f, room, s, &v, &me);
    }
}

/// The lobby and the end; and over the page, each game's own cards.
pub fn build(f: &mut Frame, win: Rect, room: Rect, s: &mut State) {
    let Some(v) = s.games.view.clone() else {
        return;
    };
    match v.phase {
        Phase::Lobby => return lobby(f, win, s, &v),
        Phase::Over => return ending(f, win, s, &v),
        _ => {}
    }
    let me = my_id(s);
    // (what goes over the page: the room the bar and the players leave)
    let page = Rect::new(
        room.x,
        room.y + BAR_H + 20.0,
        room.w - SIDE_W - 12.0,
        room.h - BAR_H - 28.0,
    );
    match (v.kind, v.phase) {
        (_, Phase::Picking) if v.drawer == my_id(s) => pick(f, win, s),
        (Kind::Battle | Kind::Finish, Phase::Voting | Phase::Shown) => gallery(f, page, s, &v),
        (Kind::Mashup, Phase::Reveal) => creature(f, page, s, &v),
        (Kind::Flipbook, Phase::Reveal) => flipbook(f, page, s, &v),
        (_, Phase::Reveal) => reveal(f, page, s, &v),
        (Kind::Memory, Phase::Looking) => look(f, page, s, &v),
        (Kind::Spy, Phase::Shown) => unmasked(f, page, s, &v),
        // (the guide's picture; whoever's drawing has their page)
        (Kind::Guide, Phase::Drawing | Phase::Handing) if v.drawer == me => {
            if let Some(seed) = s.games.you.seed {
                let credit = s.games.you.credit.clone();
                let v = View {
                    seed,
                    credit,
                    ..v.clone()
                };
                look(f, page, s, &v);
            }
        }
        (Kind::Memory | Kind::Copycat | Kind::Guide, Phase::Shown) => scores(f, page, s, &v),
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
            _ if v.teams() => {
                let team = v.player(&me).map_or(0, |p| p.team);
                let of = [&v.drawer, &v.drawer2][team as usize % 2];
                (
                    format!("{round} · {} draws for your team", name_of(v, of)),
                    v.word.clone(),
                )
            }
            _ => (format!("{round} · {who} is drawing"), v.word.clone()),
        },
        (Kind::Sketch | Kind::Battle, Phase::Shown) if v.word.is_empty() => {
            (round, "The next one's coming".into())
        }
        (Kind::Sketch, _) => (format!("{round} · The word was"), v.word.clone()),
        (Kind::Battle, Phase::Drawing) if v.twist != Twist::None => {
            (format!("{round} · {}", v.twist.about()), v.word.clone())
        }
        (Kind::Battle, Phase::Drawing) => (format!("{round} · Everyone draws"), v.word.clone()),
        (Kind::Battle, Phase::Voting) => (v.word.clone(), "Vote for the best one".into()),
        (Kind::Finish, Phase::Drawing) => (round, "Make something of the squiggle".into()),
        (Kind::Finish, Phase::Voting) => (round, "Vote for the best one".into()),
        (Kind::Finish, Phase::Shown) if v.entries.is_empty() => {
            (round, "The next one's coming".into())
        }
        (Kind::Finish, Phase::Shown) => (round, "What became of the squiggle".into()),
        (k, Phase::Getting) if k.photos() => {
            let what = if v.photo.is_empty() {
                "Finding a picture"
            } else {
                "The picture's on its way"
            };
            (round, what.into())
        }
        (Kind::Copycat, Phase::Drawing) => (round, "Copy the picture".into()),
        (Kind::Guide, Phase::Drawing) if v.drawer == me => (
            format!("{round} · You're the guide"),
            "Say what it looks like, not what it is".into(),
        ),
        (Kind::Guide, Phase::Drawing) => (
            format!("{round} · {who} sees a picture"),
            format!("Draw what {who} says"),
        ),
        (Kind::Copycat | Kind::Guide, Phase::Shown) => match v.entries.first() {
            None => (round, "The next one's coming".into()),
            Some(e) => (round, format!("{} came closest", name_of(v, &e.by))),
        },
        (Kind::Copycat | Kind::Guide, _) => ("Time's up".into(), "Scoring the drawings".into()),
        (Kind::Mashup, Phase::Reveal) => ("Who drew what?".into(), "What a creature".into()),
        (Kind::Flipbook, Phase::Reveal) => {
            let first = v.sheet(v.step).first().map(|p| p.by.clone());
            let by = first.map_or_else(|| "Someone".into(), |id| name_of(v, &id));
            ("Frame by frame".into(), format!("What {by} began"))
        }
        (Kind::Mashup | Kind::Flipbook, Phase::Handing | Phase::Getting) => {
            ("Time's up".into(), "Passing them on".into())
        }
        (Kind::Mashup, _) => {
            let i = (v.step as usize).min(PARTS.len() - 1);
            let how = [
                "Let the neck run off the bottom",
                "Go on from the top edge, and off the bottom",
                "Go on from the top edge",
            ];
            (how[i].into(), format!("Draw the {}", PARTS[i]))
        }
        (Kind::Flipbook, _) => {
            let what = if v.before(&me).is_some() {
                "Draw what happens next"
            } else {
                "Draw how it begins"
            };
            (format!("Frame {} of {}", v.step + 1, v.rounds), what.into())
        }
        (Kind::Battle, Phase::Shown) => (format!("{round} · The prompt was"), v.word.clone()),
        (Kind::Battle | Kind::Finish, _) => ("Time's up".into(), "Collecting the drawings".into()),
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
            let of = format!("Stroke {} of {}", v.pass, v.strokes);
            match phase {
                Phase::Drawing if mine => (format!("{round} · {of} · Your turn"), know),
                Phase::Drawing => (format!("{round} · {of} · {who} is drawing"), know),
                Phase::Shown if v.word.is_empty() => (round, "The next one's coming".into()),
                Phase::Shown => (format!("{round} · The word was"), v.word.clone()),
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
        Kind::Telephone | Kind::Mashup | Kind::Flipbook => Some(("Pass it on", true)),
        Kind::Spy => Some(("Submit", s.games.stroke)),
        _ => Some(("I'm done", true)),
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
    let beside = if draws_from(v, &my_id(s)) {
        FROM_W + 12.0
    } else {
        0.0
    };
    let x = room.x + beside + ((room.w - beside - SIDE_W - 12.0 - w) / 2.0).max(0.0);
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
    let on = p.id == v.drawer || (v.teams() && p.id == v.drawer2);
    match (v.kind, v.phase) {
        (_, Phase::Lobby | Phase::Over | Phase::Reveal) => (String::new(), false),
        (Kind::Sketch, Phase::Shown) if v.teams() && p.gain > 0 => (format!("+{}", p.gain), true),
        (_, Phase::Picking) if on => ("picking a word".into(), true),
        (Kind::Sketch, Phase::Drawing | Phase::Shown) => match p.place {
            Some(0) => (format!("first +{}", p.gain), true),
            Some(_) => (format!("got it +{}", p.gain), true),
            None if v.phase == Phase::Drawing && on => ("drawing".into(), true),
            None if p.gain > 0 => (format!("drew it +{}", p.gain), true),
            None => (String::new(), false),
        },
        (Kind::Guide, Phase::Drawing) if on => ("the guide".into(), true),
        (Kind::Guide, Phase::Shown) if on => (format!("guided +{}", p.gain), true),
        (k, Phase::Drawing) if k.at_once() && p.done => ("done".into(), true),
        (k, Phase::Drawing) if k.at_once() => ("drawing".into(), false),
        (Kind::Copycat | Kind::Guide, Phase::Shown) => (format!("+{}", p.gain), p.place == Some(0)),
        (Kind::Battle | Kind::Finish, Phase::Shown) => (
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
        (Kind::Spy, Phase::Shown) if p.id == v.spy => (format!("the spy +{}", p.gain), true),
        (Kind::Spy, Phase::Shown) if p.gain > 0 => (format!("+{}", p.gain), true),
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
    matches!(
        k,
        Kind::Sketch | Kind::Battle | Kind::Finish | Kind::Copycat | Kind::Guide | Kind::Spy
    )
}

/// The players, what's been said, and where to guess (or talk). In Spy, the vote too.
fn side(f: &mut Frame, room: Rect, s: &mut State, v: &View) {
    let t = f.theme();
    let me = my_id(s);
    let my = v.player(&me).filter(|p| p.here);
    let naming = v.phase == Phase::Naming && v.drawer == me;
    let can_type = my.is_some_and(|p| {
        v.kind != Kind::Sketch || (v.phase == Phase::Drawing && !v.draws(&me) && p.place.is_none())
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
    // (at the foot, as tall as it needs: over it the corner's cards have the room they open in)
    let n = v.players.len().max(2);
    let rows = |n: usize| 32.0 + 32.0 + 12.0 + n as f32 * ROW + 24.0 + 12.0 + 44.0;
    let least = if accuse || bet {
        // (everyone has to be there to be pointed at)
        rows(n)
    } else {
        rows(n.min(5)) + 2.0 * LINE
    };
    let h = (rows(n) + 6.0 * LINE)
        .min(room.h * 0.62)
        .max(least)
        .min(room.h - 16.0);
    let r = Rect::new(room.right() - SIDE_W, room.bottom() - 8.0 - h, SIDE_W, h);
    let (mut sent, mut leave, mut vote) = (false, false, None);
    let on = s.settings.game_sounds;
    let mut quiet = false;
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
        let b = Rect::new(inner.right() - bw - 40.0, inner.y, 32.0, 32.0);
        quiet = speaker(f, b, on);
        // the players: as many as leave room for some of what's said
        let top = inner.y + 32.0 + 12.0;
        let foot = inner.bottom() - 44.0;
        let list: Vec<&Player> = if scored(v.kind) {
            ranked(&v.players)
        } else {
            v.players.iter().collect()
        };
        let said = if accuse || bet { 0.0 } else { 2.0 * LINE };
        let fit = (((foot - top - said - 24.0) / ROW).floor().max(1.0)) as usize;
        for (i, p) in list.iter().take(fit).enumerate() {
            let row = Rect::new(inner.x, top + i as f32 * ROW, inner.w, ROW);
            // (someone to point at: that's what's on their right)
            let score = (scored(v.kind) && !accuse).then(|| p.score.to_string());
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
        let start = f.here();
        let mut y = to;
        for x in s.games.lines.iter().rev() {
            let (who, text, colour) = match x.what {
                Said::Guess => (x.who.clone(), x.text.clone(), t.ink),
                Said::Right => (x.who.clone(), "got it!".into(), t.coral),
                Said::Close => (x.text.clone(), "is so close".into(), t.coral),
                Said::Note => (String::new(), x.text.clone(), t.subtle),
            };
            let name = Style::body(13.0, t.ink).weight(700);
            let name = f.lay_out(&who, &name, None);
            let style = Style::body(13.0, colour).weight(500);
            let beside = if who.is_empty() {
                0.0
            } else {
                name.width + 6.0
            };
            // (beside the name when it fits, else under it, as many lines as it takes)
            let one = f.lay_out(&text, &style, None);
            let fits = beside + one.width <= inner.w;
            let l = if fits {
                one
            } else {
                f.lay_out(&text, &style, Some(inner.w))
            };
            let above = if fits || who.is_empty() { 0.0 } else { LINE };
            let h = if fits {
                LINE
            } else {
                above + l.height + LINE - 18.0
            };
            y -= h;
            if y + h < from {
                break;
            }
            if !who.is_empty() {
                f.put_text(&name, inner.x, y);
            }
            let x = if fits { inner.x + beside } else { inner.x };
            f.put_text(&l, x, y + above);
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
                Kind::Guide if v.drawer == me => "It has a round top…",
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
                _ if v.draws(&me) => "Draw it: no letters or numbers.",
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
        let ready = naming
            || v.kind == Kind::Sketch
            || (v.kind == Kind::Guide && v.phase == Phase::Drawing && v.drawer == me);
        if std::mem::take(&mut s.games.focus) && ready {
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
    if quiet {
        act(s, ops::SOUND);
    }
    if leave {
        act(s, ops::LEAVE);
    }
}

const SOUND_ON: &str =
    "M11 5L6 9H3v6h3l5 4z M15 9.5a3.5 3.5 0 0 1 0 5 M17.8 6.7a7.5 7.5 0 0 1 0 10.6";
const SOUND_OFF: &str = "M11 5L6 9H3v6h3l5 4z M16 9.5l5 5 M21 9.5l-5 5";

/// The games' sounds, on or off. Whether it was pressed.
fn speaker(f: &mut Frame, r: Rect, on: bool) -> bool {
    let t = f.theme();
    let name = "games/sound";
    let res = f.interact(id(name), r);
    if res.hovered {
        f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.08)).radius(10.0));
    }
    let (path, what) = if on {
        (SOUND_ON, "Turn the game's sounds off")
    } else {
        (SOUND_OFF, "Turn the game's sounds on")
    };
    let ink = if on { t.ink } else { t.subtle };
    f.icon(path, r.x + 7.0, r.y + 7.0, 18.0, ink);
    f.describe(name, Role::Button, what);
    res.clicked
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

/// The round's picture, on a page in `r`: its photo, or its lines.
fn original(f: &mut Frame, r: Rect, s: &State, v: &View) {
    if !v.photo.is_empty() {
        return drawing(f, r, s, &v.photo);
    }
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

/// Who made the photo, on one line in `w`.
fn credit(f: &mut Frame, v: &View, x: f32, y: f32, w: f32) {
    if v.photo.is_empty() || v.credit.is_empty() {
        return;
    }
    let t = f.theme();
    let look = Style::body(11.0, t.subtle).weight(500);
    let mut text = v.credit.clone();
    // (its title goes first: who made it and the licence have to show)
    if f.lay_out(&text, &look, None).width > w
        && let Some((_, rest)) = text.split_once('”')
    {
        text = rest.trim_start_matches([' ', '·']).to_string();
        if f.lay_out(&text, &look, None).width > w {
            // (then where it's from)
            text = text.rsplit_once(" · ").map_or(text.clone(), |x| x.0.into());
        }
    }
    let start = f.here();
    let l = f.lay_out(&text, &look, None);
    f.put_text(&l, x, y);
    f.clip_from(start, Rect::new(x, y - 2.0, w, l.height + 4.0));
}

/// Memory: the picture, for as long as it shows.
fn look(f: &mut Frame, page: Rect, s: &State, v: &View) {
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        let r = page.inset(24.0);
        let h = (r.h - 20.0).min(r.w / 1.6);
        let w = h * 1.6;
        let p = Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - 20.0 - h) / 2.0, w, h);
        original(f, p, s, v);
        credit(f, v, p.x, p.bottom() + 8.0, p.w);
    });
}

/// Spy, a round over: who the spy was, the word, and how it went.
fn unmasked(f: &mut Frame, page: Rect, s: &State, v: &View) {
    // (the host left with them)
    if v.word.is_empty() || v.spy.is_empty() {
        return;
    }
    let t = f.theme();
    let spy = name_of(v, &v.spy);
    let gone = v.player(&v.spy).is_none_or(|p| !p.here);
    let how = match (v.caught, v.spy_won) {
        (false, false) if gone => "They left, so everyone else wins this round.".to_string(),
        (false, _) => "Nobody could prove it: the spy wins this round.".to_string(),
        (true, true) => "You found them, but they knew the word: the spy wins.".to_string(),
        (true, false) if v.said.is_empty() => {
            "You found them, and they didn't know the word.".into()
        }
        (true, false) => format!("You found them, and they guessed “{}”.", v.said),
    };
    let title = if v.spy == my_id(s) {
        "You were the spy".to_string()
    } else {
        format!("{spy} was the spy")
    };
    let w = 460.0f32.min(page.w - 24.0);
    let inside = w - 56.0;
    let small = Style::body(14.0, t.subtle).weight(600);
    let tl = f.lay_out(
        &title,
        &Style::display(28.0, t.ink).weight(800),
        Some(inside),
    );
    let hl = f.lay_out(&how, &small, Some(inside));
    let label = f.lay_out("The word was", &small, None);
    let wl = f.lay_out(
        &v.word,
        &Style::display(28.0, t.coral).weight(800),
        Some(inside),
    );
    let h = 24.0 + tl.height + 6.0 + hl.height + 18.0 + label.height + 2.0 + wl.height + 24.0;
    // (over the top of the drawing: most of it still shows)
    let r = Rect::new(page.x + (page.w - w) / 2.0, page.y + 8.0, w, h);
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::WINDOW_RADIUS);
        let x = r.x + 28.0;
        let mut y = r.y + 24.0;
        for (l, gap) in [(&tl, 6.0), (&hl, 18.0), (&label, 2.0), (&wl, 0.0)] {
            f.put_text(l, x, y);
            y += l.height + gap;
        }
    });
    f.describe_area(
        "games/spy",
        Role::Heading,
        &format!("{title}. The word was {}", v.word),
        r,
    );
}

/// Memory, Copycat, Blind Guide: the picture, and what everyone made of it, with their
/// scores. In Memory the lowest is marked, else the best.
fn scores(f: &mut Frame, page: Rect, s: &State, v: &View) {
    let t = f.theme();
    if v.entries.is_empty() {
        return;
    }
    let marked = if v.kind == Kind::Memory {
        v.entries.last()
    } else {
        v.entries.first()
    };
    let marked = marked.map_or(0, |e| e.votes);
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        let r = page.inset(20.0);
        let (gap, under) = (16.0, if v.photo.is_empty() { 34.0 } else { 46.0 });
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
                original(f, p, s, v);
                let what = match v.picture.as_str() {
                    "" => "The picture".to_string(),
                    x => format!("The picture: {x}"),
                };
                kit::put_line(f, &what, p.x, y, 14.0, t.subtle, 700, Some(p.w));
                credit(f, v, p.x, y + 20.0, p.w);
                continue;
            };
            let last = e.votes == marked;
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

/// Over the page itself: the blindfold, and Flipbook's frame before.
fn over_page(f: &mut Frame, card: Rect, s: &State, v: &View) {
    if !my_turn(s) {
        return;
    }
    // (where the page is on screen: upright, it's this box)
    let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let at = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|(x, y)| s.view.to_screen(card, x, y));
    let most = |g: fn(f32, f32) -> f32, k: fn(&(f32, f32)) -> f32| {
        at.iter().map(k).reduce(g).unwrap_or(0.0)
    };
    let (x0, y0) = (most(f32::min, |p| p.0), most(f32::min, |p| p.1));
    let (x1, y1) = (most(f32::max, |p| p.0), most(f32::max, |p| p.1));
    let r = Rect::new(x0, y0, x1 - x0, y1 - y0);
    if v.twist == Twist::Blindfold {
        let t = f.theme();
        // (a little over: a line along the edge doesn't show)
        let r = r.inset(-6.0);
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.ink).radius(8.0));
        let l = f.lay_out(
            "Keep drawing. You'll see it at the end.",
            &Style::body(16.0, alpha(t.card, 0.7)).weight(700),
            Some((r.w - 40.0).max(80.0)),
        );
        f.put_text(
            &l,
            r.x + (r.w - l.width) / 2.0,
            r.y + (r.h - l.height) / 2.0,
        );
    }
    let straight = s.view.angle.abs() < 1e-3 && !s.view.flip;
    if v.kind == Kind::Flipbook
        && straight
        && let Some((k, p)) = &s.games.ghost
    {
        f.picture_faded(&format!("games/ghost/{k}"), p.w, p.h, &p.rgba, r, 0.3);
    }
}

/// On the left: the picture to copy, or the frame before.
fn from(f: &mut Frame, room: Rect, s: &State, v: &View, me: &str) {
    let t = f.theme();
    let inside = FROM_W - 32.0;
    let h = inside / 1.6;
    // (under the brush's own button, which stays in reach)
    let copy = v.kind == Kind::Copycat;
    let made = if copy && !v.photo.is_empty() {
        18.0
    } else {
        0.0
    };
    let r = Rect::new(room.x, room.y + 64.0, FROM_W, h + 32.0 + 28.0 + made);
    let title = if copy {
        "The picture"
    } else {
        "The frame before"
    };
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::POPOVER_RADIUS);
        kit::put_line(f, title, r.x + 16.0, r.y + 14.0, 14.0, t.ink, 700, None);
        let p = Rect::new(r.x + 16.0, r.y + 44.0, inside, h);
        if copy {
            original(f, p, s, v);
            credit(f, v, p.x, p.bottom() + 8.0, p.w);
        } else if let Some(b) = v.before(me) {
            drawing(f, p, s, &page_key(v, b.sheet, b.part));
        }
    });
}

/// Mashup: the parts on `sheet`, one under the other as one drawing, as large as fits `r`.
/// Where each came: the part and its place.
fn stack(f: &mut Frame, r: Rect, s: &State, v: &View, sheet: u32) -> Vec<(u32, Rect)> {
    let t = f.theme();
    let on = v.sheet(sheet);
    // (a page is 8 : 5; the next one's top is this one's bottom edge, drawn on)
    let tall = |w: f32| w / 1.6 * (on.len() as f32 - EDGE * (on.len() as f32 - 1.0));
    let w = r.w.min(r.h / tall(1.0).max(0.01));
    let page = w / 1.6;
    let x = r.x + (r.w - w) / 2.0;
    let mut y = r.y + (r.h - tall(w)) / 2.0;
    f.put(Quad::rect(x - 1.0, y - 1.0, w + 2.0, tall(w) + 2.0, [1.0; 4]).border(1.0, t.line));
    let mut out = Vec::new();
    for (i, p) in on.iter().enumerate() {
        let last = i + 1 == on.len();
        let shows = page * if last { 1.0 } else { 1.0 - EDGE };
        let k = page_key(v, p.sheet, p.part);
        let at = Rect::new(x, y, w, page);
        if let Some(pic) = s.games.pics.get(&k) {
            let clip = [x, y, x + w, y + shows];
            let key = format!("games/{k}");
            f.picture_clipped(&key, pic.w, pic.h, &pic.rgba, at, 1.0, Some(clip));
        }
        out.push((p.part, Rect::new(x, y, w, shows)));
        y += shows;
    }
    out
}

/// Mashup's end: a creature at a time, with who drew each part of it.
fn creature(f: &mut Frame, page: Rect, s: &State, v: &View) {
    let t = f.theme();
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        let r = page.inset(24.0);
        let names = 180.0f32.min(r.w * 0.3);
        let at = stack(f, Rect::new(r.x, r.y, r.w - names, r.h), s, v, v.step);
        for (part, p) in at {
            let by = v.sheet(v.step).into_iter().find(|x| x.part == part);
            let who = by.map_or_else(String::new, |x| name_of(v, &x.by));
            let what = PARTS[(part as usize).min(PARTS.len() - 1)];
            let what = format!("The {what}");
            let (x, y) = (p.right() + 16.0, p.y + p.h / 2.0 - 20.0);
            let w = Some((r.right() - x).max(60.0));
            kit::put_line(f, &what, x, y, 13.0, t.subtle, 600, w);
            kit::put_line(f, &who, x, y + 18.0, 16.0, t.ink, 700, w);
        }
    });
}

/// A Flipbook's frame that shows now, in `r`, `gone` after it began; who drew it under it.
fn plays(f: &mut Frame, r: Rect, s: &State, v: &View, sheet: u32, gone: Duration) {
    let t = f.theme();
    let on = v.sheet(sheet);
    if on.is_empty() {
        return;
    }
    let every = 1000 / FPS as u128;
    let i = (gone.as_millis() / every) as usize % on.len();
    let h = (r.h - 32.0).min(r.w / 1.6);
    let w = h * 1.6;
    let p = Rect::new(r.x + (r.w - w) / 2.0, r.y, w, h);
    drawing(f, p, s, &page_key(v, sheet, on[i].part));
    let text = format!("{} of {} · {}", i + 1, on.len(), name_of(v, &on[i].by));
    kit::put_line(f, &text, p.x, p.bottom() + 10.0, 14.0, t.subtle, 600, None);
    let next = every - gone.as_millis() % every;
    f.again_at(Instant::now() + Duration::from_millis(next as u64));
}

/// Flipbook's end: each one plays a few times.
fn flipbook(f: &mut Frame, page: Rect, s: &State, v: &View) {
    let left = s.games.until.saturating_duration_since(Instant::now());
    let gone = Duration::from_millis(v.left).saturating_sub(left);
    f.overlay(|f| {
        f.block(page);
        kit::glass(f, page, kit::WINDOW_RADIUS);
        plays(f, page.inset(24.0), s, v, v.step, gone);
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
        let label = match k {
            Kind::Memory => "Lives",
            Kind::Flipbook => "Frames",
            _ => "Rounds",
        };
        set.push((
            "rounds",
            label,
            numbers(k.rounds()),
            at(k.rounds(), v.rounds),
        ));
    }
    let label = match k {
        Kind::Spy => "Seconds for a stroke",
        Kind::Mashup => "Seconds for each part",
        Kind::Flipbook => "Seconds for a frame",
        _ => "Seconds to draw",
    };
    set.push(("secs", label, numbers(k.seconds()), at(k.seconds(), v.secs)));
    if k == Kind::Spy {
        let label = "Strokes each in a round";
        set.push(("strokes", label, numbers(&STROKES), at(&STROKES, v.strokes)));
    }
    if k.photos() {
        let each = vec!["Photos".to_string(), "Line art".to_string()];
        set.push(("photos", "Pictures", each, usize::from(!v.photos)));
    }
    // (two teams get one word: there's nothing to pick)
    if k == Kind::Sketch && !v.extra {
        set.push((
            "choices",
            "Words to pick from",
            numbers(&CHOICES),
            at(&CHOICES, v.choices),
        ));
    }
    if let Some(label) = k.extra() {
        let each = vec!["Off".to_string(), "On".to_string()];
        set.push(("extra", label, each, usize::from(v.extra)));
    }
    // (the games two by two, then the settings)
    let wide = 1000.0f32.min(win.w - 88.0);
    let (cols, tile, gap) = (2usize, 72.0f32, 10.0f32);
    let left_h = Kind::ALL.len().div_ceil(cols) as f32 * (tile + gap) - gap;
    let extra = if waiting.is_empty() { 0.0 } else { 40.0 };
    let row = if host { 68.0 } else { 28.0 };
    let settings = set.len() as f32 * row;
    // (as many people as the window has room for under the settings)
    let most = win.h - 32.0 - 56.0 - 196.0 - settings - 24.0 - extra;
    let n = v.players.len().min((most / ROW).floor().max(2.0) as usize);
    let right_h = settings + 24.0 + n as f32 * ROW + extra;
    let h = 36.0 + 20.0 + 44.0 + 24.0 + left_h.max(right_h) + 28.0 + 44.0;
    let mut acts: Vec<String> = Vec::new();
    middle(f, win, (wide, h), |f, r| {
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
        let lw = ((r.w - 32.0) * 0.32).max(240.0).min(r.w / 2.0);
        let tw = (r.w - 32.0 - lw - gap) / cols as f32;
        for (i, g) in Kind::ALL.into_iter().enumerate() {
            let b = Rect::new(
                r.x + (i % cols) as f32 * (tw + gap),
                y + (i / cols) as f32 * (tile + gap),
                tw,
                tile,
            );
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
            let few = format!("{}+", g.fewest());
            let fl = f.lay_out(&few, &Style::body(12.0, t.subtle).weight(600), None);
            f.put_text(&fl, b.right() - 16.0 - fl.width, b.y + 12.0);
            kit::put_line(f, g.name(), b.x + 16.0, b.y + 9.0, 16.0, ink, 800, None);
            let w = Some(b.w - 28.0);
            kit::put_line(f, g.about(), b.x + 16.0, b.y + 32.0, 12.0, t.subtle, 500, w);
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
        // (more than there's room for: the last row says how many)
        let shown = if v.players.len() > n { n - 1 } else { n };
        for p in v.players.iter().take(shown) {
            player(f, Rect::new(x, y, lw, ROW), p, v, &me, None);
            y += ROW;
        }
        if v.players.len() > shown {
            let text = format!("and {} more", v.players.len() - shown);
            kit::put_line(f, &text, x + 20.0, y + 10.0, 13.0, t.subtle, 600, None);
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
            let text = match v.fewest() - here {
                1 => "One more person, and you can start",
                2 => "Two more people, and you can start",
                _ => "Three more people, and you can start",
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
        Kind::Mashup => (
            "Your creatures".to_string(),
            "Nobody saw the whole of them until now.".to_string(),
        ),
        Kind::Flipbook => ("Your flipbooks".to_string(), String::new()),
        Kind::Sketch if v.teams() => {
            let of = |team: u32| {
                let p = v.players.iter().filter(|p| p.team == team);
                p.map(|p| p.score).max().unwrap_or(0)
            };
            let (a, b) = (of(0), of(1));
            let title = match a.cmp(&b) {
                std::cmp::Ordering::Equal if a == 0 => "Nobody scored".to_string(),
                std::cmp::Ordering::Equal => "It's a tie!".to_string(),
                o => {
                    let i = usize::from(o == std::cmp::Ordering::Less);
                    format!("The {} team wins!", teams::NAMES[i])
                }
            };
            (title, format!("Red {a}, Blue {b}."))
        }
        Kind::Telephone if v.said.is_empty() => (
            format!("It started as {}", v.word),
            "Nobody said what it became. See for yourselves.".to_string(),
        ),
        Kind::Telephone => (format!("{} became {}", v.word, v.said), String::new()),
        _ => (
            match won.len() {
                0 => "Nobody scored".to_string(),
                1 => format!("{} wins!", won[0]),
                _ => format!("{} tie!", won.join(" and ")),
            },
            String::new(),
        ),
    };
    // Mashup's and Flipbook's drawings, Telephone's, all of them; else the players
    let sheets = v.sheets();
    let chain = matches!(v.kind, Kind::Mashup | Kind::Flipbook) && !sheets.is_empty();
    let strip = v.kind == Kind::Telephone && !v.steps.is_empty();
    let w: f32 = if strip || chain { 760.0 } else { 480.0 };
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
    } else if chain {
        room.min(460.0)
    } else if v.stopped {
        0.0
    } else {
        n as f32 * 48.0
    };
    let mut pressed = None;
    let mut book = None;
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
        } else if chain && v.kind == Kind::Mashup {
            // (side by side; in two rows once there are many)
            let rows = if sheets.len() > 6 { 2 } else { 1 };
            let cols = sheets.len().div_ceil(rows);
            let (cw, ch) = (r.w / cols as f32, body / rows as f32);
            for (i, sheet) in sheets.iter().enumerate() {
                let c = Rect::new(
                    r.x + (i % cols) as f32 * cw,
                    y + (i / cols) as f32 * ch,
                    cw,
                    ch,
                );
                stack(f, c.inset(6.0), s, v, *sheet);
            }
        } else if chain {
            // which one plays, then it
            let who: Vec<String> = sheets
                .iter()
                .map(|x| v.sheet(*x)[0].by.clone())
                .map(|id| crate::shell::strips::ellipsize(&name_of(v, &id), 12))
                .collect();
            let who: Vec<&str> = who.iter().map(String::as_str).collect();
            let mut at = sheets.iter().position(|x| *x == s.games.book).unwrap_or(0);
            let b = Rect::new(r.x, y, r.w, 36.0);
            if kit::choices(f, "games/book", b, &who, &mut at) {
                book = Some(sheets[at]);
            }
            let gone = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            let p = Rect::new(r.x, y + 48.0, r.w, body - 48.0);
            plays(f, p, s, v, sheets[at], gone);
        } else if !v.stopped {
            for (i, p) in list.iter().take(n).enumerate() {
                let row = Rect::new(r.x, y + i as f32 * 48.0, r.w, 44.0);
                let first = if v.teams() { p.score == best } else { i == 0 };
                if first && best > 0 {
                    let tint = alpha(t.coral, 0.14);
                    f.put(Quad::rect(row.x - 8.0, row.y, row.w + 16.0, row.h, tint).radius(14.0));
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
    if let Some(i) = book {
        act(s, &format!("{}{i}", ops::BOOK));
    }
}

/// A stand-in for a photo: something round on a post, in a landscape.
fn pretend_photo() -> crate::shell::engine::games::pictures::Pic {
    let (w, h) = crate::shell::engine::games::pictures::SHOWN;
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = ((x as f32 - 320.0) / 80.0, (y as f32 - 170.0) / 105.0);
            let post = (290..350).contains(&x) && y > 270;
            let c = match y {
                _ if dx * dx + dy * dy < 1.0 => [150, 112, 74],
                _ if post => [92, 74, 58],
                0..260 => [168, 196, 214],
                _ => [118, 142, 92],
            };
            px.extend([c[0], c[1], c[2], 255]);
        }
    }
    crate::shell::engine::games::pictures::Pic {
        w,
        h,
        rgba: px.into(),
        png: Vec::new().into(),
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
        "copycat" => Kind::Copycat,
        "mashup" => Kind::Mashup,
        "flipbook" => Kind::Flipbook,
        "guide" => Kind::Guide,
        "finish" => Kind::Finish,
        _ => Kind::Sketch,
    };
    let chained = matches!(kind, Kind::Mashup | Kind::Flipbook);
    let marked = matches!(kind, Kind::Memory | Kind::Copycat | Kind::Guide);
    let voted = matches!(kind, Kind::Battle | Kind::Finish);
    let teams = game == "teams";
    // ("copycat-photo": a drawn-from-a-photo moment is as the others, with one)
    let pictured = kind.photos() && !at.ends_with("lines");
    let at = at.trim_end_matches("lines").trim_end_matches('-');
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
    let mine = matches!(at, "pick" | "draw" | "name" | "say");
    // (two teams: someone else in this person's team)
    let drawer = match (mine, teams) {
        (true, _) => 0,
        (_, true) => 2,
        _ => 1,
    };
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
                (Kind::Battle | Kind::Finish, Phase::Shown, 1) => 500,
                (Kind::Battle | Kind::Finish, Phase::Shown, 0) => 400,
                (Kind::Copycat | Kind::Guide, Phase::Shown, i) => [78, 91, 64, 41][i],
                (Kind::Spy, Phase::Shown, i) => [200, 0, 200, 100][i],
                _ => 0,
            },
            votes: match (kind, phase) {
                (Kind::Battle | Kind::Finish, Phase::Shown) => [1, 3, 0, 0][i],
                (Kind::Spy, Phase::Shown) => [1, 3, 0, 0][i],
                _ => 0,
            },
            here: true,
            team: i as u32 % 2,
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
        extra: teams,
        twist: match at {
            "blind" => Twist::Blindfold,
            "circles" => Twist::Circles,
            _ => Twist::None,
        },
        pages: if chained {
            // (everyone's drawn on every sheet they've had)
            let parts = if told { rounds } else { 2 };
            (0..parts)
                .flat_map(|part| (0..4).map(move |i| (part, i)))
                .map(|(part, i)| crate::shell::engine::games::chain::Page {
                    sheet: (i + part) % 4,
                    part,
                    by: ids[i as usize].clone(),
                })
                .collect()
        } else {
            Vec::new()
        },
        drawer: ids[drawer].clone(),
        drawer2: if teams { ids[1].clone() } else { String::new() },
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
        entries: if marked && phase == Phase::Shown {
            [(1, 91), (0, 78), (2, 64), (3, 41)]
                .iter()
                .map(|(i, n)| crate::shell::engine::games::rules::Entry {
                    by: ids[*i].clone(),
                    votes: *n,
                })
                .collect()
        } else if voted && phase != Phase::Drawing {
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
        steps: if chained || kind == Kind::Telephone && told {
            ids.clone()
        } else {
            Vec::new()
        },
        step: match phase {
            Phase::Reveal => 3,
            _ if chained && !told => 2,
            _ => 0,
        },
        said: if told { "a lighthouse" } else { "" }.into(),
        spy: if phase == Phase::Shown {
            ids[1].clone()
        } else {
            String::new()
        },
        caught: true,
        strokes: 3,
        pass: 2,
        photos: kind.photos(),
        photo: if pictured {
            "photo".into()
        } else {
            String::new()
        },
        credit: if pictured {
            "“Barn owl on a post” by A. Photographer · CC BY 4.0 · Wikimedia Commons".into()
        } else {
            String::new()
        },
        picture: if pictured && told {
            "owl".into()
        } else {
            String::new()
        },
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
        let pic = Pic {
            w: 640,
            h: 400,
            rgba: px.into(),
            png: Vec::new().into(),
        };
        for p in v.pages.iter().filter(|p| p.part as usize % 4 == n) {
            x.pics.insert(page_key(&v, p.sheet, p.part), pic.clone());
        }
        if kind == Kind::Flipbook && n == 1 {
            let g = crate::shell::engine::games::pictures::ghost(&pic);
            x.ghost = Some(("one".into(), g));
        }
        x.pics.insert(key(&v, n), pic);
    }
    if pictured {
        x.pics.insert("photo".into(), pretend_photo());
    }
    x.you.seed = (at == "say").then_some(11);
    x.you.credit = v.credit.clone();
    x.view = Some(v);
    match phase {
        Phase::Picking => {
            x.you.offers = ["ice cream", "lighthouse", "juggling"]
                .map(String::from)
                .into();
        }
        Phase::Voting if voted => x.you.yours = Some(2),
        _ if kind == Kind::Spy && at == "spy" => x.you.spy = true,
        _ if kind == Kind::Spy || (at == "draw" && !kind.at_once()) => {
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
    } else if kind == Kind::Guide {
        &[
            (
                "Rin",
                "a big round bottom with a small box on top, and a line out of the left side",
                Said::Guess,
            ),
            ("Sam", "how small?", Said::Guess),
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
            beside(f, WIN.inset(80.0), WIN, s);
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
            ("copycat-draw", "I'm done", ops::DONE.into()),
            ("guide-draw2", "I'm done", ops::DONE.into()),
            ("mashup-draw", "Pass it on", ops::DONE.into()),
            ("flipbook-draw", "Pass it on", ops::DONE.into()),
            (
                "finish-vote",
                "Vote for drawing 2",
                format!("{}1", ops::VOTE),
            ),
            ("teams-over", "Play again", ops::START.into()),
            (
                "memory-bet",
                "Rin goes out next",
                format!("{}{rin}", ops::VOTE),
            ),
            ("lobby", "Start", ops::START.into()),
            ("battle-over", "Other games", ops::LOBBY.into()),
            ("spy-over", "Play again", ops::START.into()),
            ("spy-draw", "Turn the game's sounds off", ops::SOUND.into()),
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

    /// However many play and however small the window: everyone can be voted for.
    #[test]
    fn everyone_can_be_pointed_at() {
        for (count, size) in [(4, (1100.0, 700.0)), (8, (1440.0, 900.0))] {
            let mut s = State::demo();
            pretend(&mut s, "spy-vote");
            let v = s.games.view.as_mut().unwrap();
            for i in v.players.len()..count {
                v.players.push(Player {
                    id: i.to_string(),
                    name: format!("P{i}"),
                    here: true,
                    ..Default::default()
                });
            }
            krayumi_ui::ui::keep_names(true);
            let mut ui = Ui::new(1.0);
            ui.a11y_wanted = true;
            let win = Rect::new(0.0, 0.0, size.0, size.1);
            ui.pass(&mut NoAtlas, win.w, win.h, |f| {
                beside(f, win.inset(80.0), win, &mut s);
            });
            let all = ui.nodes();
            let n = all.iter().filter(|n| n.name.ends_with(" is the spy"));
            assert_eq!(n.count(), count - 1, "{count} players");
        }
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
        for what in ["sketch-guess", "teams-guess", "telephone-name", "spy-name"] {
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
            s.games.focus = false;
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
