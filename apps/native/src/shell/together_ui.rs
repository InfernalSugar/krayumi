//! Live collaboration's interface: the dialog under the header's Live collaboration button (host,
//! join with a code, who's here, the shared layers and asking to draw on them), the chat
//! card, others' cursors on the canvas, and a short note when something needs saying.
//! The content is the current app's ShareDialog and TogetherChat; the look is the native
//! app's own widgets (a white card, the coral main action), as the export dialog.
//!
//! What it changes lives in [`State::together`]; its buttons push the together part's
//! actions ([`ops`]), which the engine carries out.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::together::{Row, member_colour, ops};
use crate::shell::kit::{POPOVER_RADIUS, pill};
use crate::state::{Action, State};

// (the theme's colours: light or dark, as Settings says)
fn lilac() -> [f32; 4] {
    krayumi_ui::theme::current().lilac
}
fn subtle() -> [f32; 4] {
    krayumi_ui::theme::current().subtle
}

const NAME: &str = "together/dialog";
const WIDTH: f32 = 460.0;
const PAD: f32 = 18.0;
const GAP: f32 = 12.0;
const CHAT_W: f32 = 280.0;
/// the chat's lines shown at most
const CHAT_LINES: usize = 8;

/// The dialog, the chat and the note. Drawn above everything.
pub fn build(f: &mut Frame, s: &mut State) {
    // (a room being opened or made: the website's answers)
    if s.together.open || s.together.rooms.busy.is_some() {
        crate::shell::hub::net::poll(f, s);
        crate::rooms::tick(s);
    }
    dialog(f, s);
    note(f, s);
}

fn dialog(f: &mut Frame, s: &mut State) {
    let shown = f.is_open(NAME);
    let x = &mut s.together;
    if x.open && !shown {
        if x.was_open() {
            // a click elsewhere or Escape put it away
            x.open = false;
            x.set_was_open(false);
            return;
        }
        f.open(NAME, 0.0, 0.0);
    } else if !x.open && shown {
        f.close();
    }
    x.set_was_open(x.open);
    if !x.open {
        return;
    }
    let anchor = s.header.layout.together;
    let h = height(f, s);
    let rect = Rect::new(
        (anchor.right() - WIDTH).max(8.0),
        anchor.bottom() + 10.0,
        WIDTH,
        h,
    );
    let mut actions = Vec::new();
    f.popup_at(NAME, rect, POPOVER_RADIUS, PAD, 1.0, |f| {
        if s.together.live() {
            live(f, s, &mut actions);
        } else {
            start(f, s, &mut actions);
        }
    });
    s.actions.extend(actions);
}

fn title(f: &mut Frame, text: &str) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::display(22.0, t.ink).weight(800), None);
    let r = f.alloc(0.0, 28.0);
    f.put_text(&l, r.x, r.y + (r.h - l.height) / 2.0);
}

fn small(f: &mut Frame, text: &str, color: [f32; 4], h: f32) {
    let max = f.remaining().w;
    let l = f.lay_out(text, &Style::body(13.0, color).weight(600), Some(max));
    let r = f.alloc(0.0, h.max(l.height));
    f.put_text(&l, r.x, r.y);
}

fn lines_h(f: &mut Frame, text: &str, w: f32) -> f32 {
    f.lay_out(text, &Style::body(13.0, subtle()).weight(600), Some(w))
        .height
}

const START_NOTE: &str = "Solo projects never connect to anything. Live collaboration starts only when you host or join.";
const LIVE_NOTE: &str = "The code is like a house key: anyone who has it can join. Drawings travel straight between your computers where they can, always encrypted. Everyone keeps a full copy: save it any time.";

/// The dialog's height for what it shows.
fn height(f: &mut Frame, s: &State) -> f32 {
    let inner = WIDTH - 2.0 * PAD;
    let x = &s.together;
    let mut rows: Vec<f32> = vec![28.0];
    if let Some(info) = &x.info {
        rows.push(16.0); // about
        rows.push(44.0); // code + copy
        if x.qr {
            rows.push(QR_SIZE);
        }
        rows.push(18.0); // here now
        rows.push(members_h(people(s, info).len()));
        if let Some(w) = &x.way {
            rows.push(lines_h(f, &way_note(w), inner));
        }
        if !x.synced {
            rows.push(16.0);
        } else if !x.rows.is_empty() {
            rows.push(18.0);
            rows.push(layers_h(&x.rows, f.theme().gap));
        }
        rows.push(lines_h(f, live_note(s), inner));
        if can_keep(s) || in_room(s) {
            rows.push(44.0);
        }
        rows.push(44.0);
    } else {
        rows.extend([16.0, 44.0, 18.0, 16.0, 44.0, 18.0, 44.0]);
        let n = rooms_shown(s).len();
        if n > 0 {
            rows.push(18.0);
            rows.push(n as f32 * ROOM_ROW);
        }
        rows.push(lines_h(f, START_NOTE, inner));
        rows.push(44.0);
    }
    if x.busy || x.rooms.busy.is_some() {
        rows.push(16.0);
    }
    if !x.error.is_empty() {
        rows.push(lines_h(f, &x.error, inner));
    }
    rows.iter().sum::<f32>() + GAP * 1.5 * (rows.len() as f32 - 1.0) + 2.0 * PAD + 2.0
}

const ROOM_NOTE: &str = "This drawing lives in a room on krayumi.com: it's here any day, whoever is online. Anyone with the code can come in. Sessions are recorded for 30 days.";

/// A room's row in the list.
const ROOM_ROW: f32 = 48.0;

/// The rooms listed: the account's, while no session's on.
fn rooms_shown(s: &State) -> &[crate::rooms::RoomItem] {
    s.together.rooms.list.as_deref().unwrap_or(&[])
}

/// In a room on Krayumi's server.
fn in_room(s: &State) -> bool {
    s.together.live() && s.together.room.is_some()
}

/// The session hosted here can be kept online: a subscriber's, with rooms on the website.
fn can_keep(s: &State) -> bool {
    s.together.synced
        && s.together.room.is_none()
        && s.together.rooms.on
        && s.together.info.as_ref().is_some_and(|i| i.host)
        && crate::subscription::current().is_some()
}

/// How the others are reached, in words.
fn way_note(w: &krayumi_share::Way) -> String {
    let ms = w.rtt.as_millis().max(1);
    if w.relay {
        format!(
            "Connected through a relay ({ms} ms): no direct way between you was found. Strokes go first; big pictures show roughly, then sharpen."
        )
    } else {
        format!("Connected directly ({ms} ms).")
    }
}

fn live_note(s: &State) -> &'static str {
    if in_room(s) { ROOM_NOTE } else { LIVE_NOTE }
}

/// Who's here: people, not the room's own member.
fn people(
    s: &State,
    info: &crate::shell::engine::together::net::Info,
) -> Vec<krayumi_share::Member> {
    info.members
        .iter()
        .filter(|m| s.together.room.is_none() || s.together.keeper.as_ref() != Some(&m.id))
        .cloned()
        .collect()
}

/// The QR code's side.
const QR_SIZE: f32 = 200.0;

/// `text` as a QR code (error correction M, its quiet zone round it), dark on white, `r`.
fn qr(f: &mut Frame, text: &str, r: Rect) {
    f.put(Quad::rect(r.x, r.y, r.w, r.h, [1.0; 4]).radius(8.0));
    let dark = [0.0, 0.0, 0.0, 1.0];
    for c in qr_cells(text, r) {
        f.put(Quad::rect(c.x, c.y, c.w, c.h, dark));
    }
}

/// The dark modules of `text`'s QR code in `r` (whole pixels each, centred, a quiet zone of
/// four modules round it); none when it's too long for one.
pub(crate) fn qr_cells(text: &str, r: Rect) -> Vec<Rect> {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
    else {
        return Vec::new();
    };
    let n = code.width();
    let quiet = 4;
    let cell = (r.w.min(r.h) / (n + 2 * quiet) as f32).floor().max(1.0);
    let side = cell * (n + 2 * quiet) as f32;
    let (x0, y0) = (
        (r.x + (r.w - side) / 2.0).round() + quiet as f32 * cell,
        (r.y + (r.h - side) / 2.0).round() + quiet as f32 * cell,
    );
    code.to_colors()
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == qrcode::Color::Dark)
        .map(|(i, _)| {
            let (cx, cy) = ((i % n) as f32, (i / n) as f32);
            Rect::new(x0 + cx * cell, y0 + cy * cell, cell, cell)
        })
        .collect()
}

/// A person's row in the dialog: their name, where they are, going there and following.
const MEMBER_ROW: f32 = 34.0;

fn members_h(n: usize) -> f32 {
    (n.min(8) as f32) * MEMBER_ROW
}

/// One layer row's height: its line, and a line per ask and for who else draws.
fn row_h(r: &Row, gap: f32) -> f32 {
    // its line; per ask, what they ask and the answers; who else draws, and taking it back
    let asks = r.asks.len() as f32 * (22.0 + 36.0 + 2.0 * gap);
    let writers = if r.mine && !r.writers.is_empty() {
        22.0 + 36.0 + 2.0 * gap
    } else {
        0.0
    };
    36.0 + gap + asks + writers
}

fn layers_h(rows: &[Row], gap: f32) -> f32 {
    rows.iter().map(|r| row_h(r, gap)).sum::<f32>().min(240.0)
}

/// Not in a session: the name, Host, Join with a code.
fn start(f: &mut Frame, s: &mut State, actions: &mut Vec<Action>) {
    let t = f.theme();
    let w = f.remaining().w;
    title(f, "Live collaboration");
    small(f, "Your name", subtle(), 16.0);
    let mut name = s.together.name.clone();
    if f.text_field("together/name", &mut name, "What others see", w)
        .changed
    {
        s.together.name = name.chars().take(24).collect();
    }
    small(f, "Start a session", t.ink, 18.0);
    small(f, "You host; friends join with your code.", subtle(), 16.0);
    let busy = s.together.busy || s.together.rooms.busy.is_some();
    f.row(44.0, |f| {
        let kind = if busy { Kind::Secondary } else { Kind::Primary };
        if f.button("together/host", "Host", kind).clicked && !busy {
            actions.push(Action::Other(ops::HOST.into()));
        }
    });
    small(f, "Join a session", t.ink, 18.0);
    let mut code = s.together.code.clone();
    f.row(44.0, |f| {
        f.then_right();
        if f.button("together/join", "Join", Kind::Primary).clicked && !busy {
            actions.push(Action::Other(ops::JOIN.into()));
        }
        let fw = f.remaining().w;
        if f.text_field("together/code", &mut code, "Like 7M4P-K2QX", fw)
            .changed
        {
            s.together.code = code.clone();
        }
    });
    // the account's rooms: each a click away
    let rooms = rooms_shown(s).to_vec();
    if !rooms.is_empty() {
        small(f, "Your rooms", t.ink, 18.0);
        let r = f.alloc(0.0, rooms.len() as f32 * ROOM_ROW);
        for (i, m) in rooms.iter().enumerate() {
            let row = Rect::new(r.x, r.y + i as f32 * ROOM_ROW, r.w, ROOM_ROW - 4.0);
            let w = 84.0;
            let name = crate::shell::strips::ellipsize(&m.name, 34);
            let l = f.lay_out(&name, &Style::body(14.0, t.ink).weight(650), None);
            f.put_text(&l, row.x, row.y + 4.0);
            let here = if m.here.is_empty() {
                "nobody's here now".to_string()
            } else {
                crate::shell::strips::ellipsize(&format!("here now: {}", m.here.join(", ")), 48)
            };
            let l = f.lay_out(&here, &Style::body(12.0, subtle()), None);
            f.put_text(&l, row.x, row.y + 24.0);
            if crate::shell::kit::pill(
                f,
                &format!("together/room/{}", m.id),
                Rect::new(row.right() - w, row.y, w, 40.0),
                "Open",
                Kind::Secondary,
                !busy,
            ) {
                s.together.rooms.open = Some(m.code.clone());
                s.together.rooms.back = false;
            }
        }
    }
    small(f, START_NOTE, subtle(), 16.0);
    if busy {
        let what = s.together.rooms.busy.unwrap_or("Connecting…");
        small(f, what, t.ink, 16.0);
    }
    if !s.together.error.is_empty() {
        let e = s.together.error.clone();
        small(f, &e, t.coral, 16.0);
    }
    f.row(44.0, |f| {
        f.then_right();
        if f.button("together/close", "Close", Kind::Ghost).clicked || crate::shell::kit::esc(f) {
            actions.push(Action::Other(ops::CLOSE.into()));
        }
    });
}

/// In a session: the code, who's here, the shared layers, Leave.
fn live(f: &mut Frame, s: &mut State, actions: &mut Vec<Action>) {
    let t = f.theme();
    let Some(info) = s.together.info.clone() else {
        return;
    };
    title(f, "Live collaboration");
    small(
        f,
        if s.together.room.is_some() {
            "You’re in a room. Its code works any day:"
        } else if info.host {
            "You’re hosting. Send this code to the people you want to draw with:"
        } else {
            "You’re in. Anyone with this code can join too:"
        },
        subtle(),
        16.0,
    );
    let copied = s.together.copied;
    let code = s
        .together
        .room
        .clone()
        .or_else(|| info.to_send().map(String::from));
    let here = people(s, &info);
    f.row(44.0, |f| {
        f.then_right();
        let label = if copied { "Copied" } else { "Copy" };
        if f.button("together/copy", label, Kind::Secondary).clicked {
            actions.push(Action::Other(ops::COPY.into()));
        }
        let qr_on = s.together.qr;
        if f.button(
            "together/qr",
            "QR",
            if qr_on { Kind::Primary } else { Kind::Ghost },
        )
        .clicked
        {
            s.together.qr = !qr_on;
        }
        // the code itself, in a box: big when it's a short one (a long one runs off the end,
        // clipped)
        let r = f.alloc(f.remaining().w, 0.0);
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(t.control_radius)
                .border(1.5, t.line),
        );
        let look = match &code {
            Some(c) if c.len() < 12 => Style::body(22.0, t.ink).weight(800),
            Some(_) => Style::body(13.0, t.ink),
            None => Style::body(13.0, subtle()),
        };
        let text = code.as_deref().unwrap_or("Making a code…");
        let l = f.lay_out(text, &look, None);
        let start = f.here();
        f.put_text(&l, r.x + 12.0, r.y + (r.h - l.height) / 2.0);
        f.clip_from(start, Rect::new(r.x + 6.0, r.y, r.w - 12.0, r.h));
    });
    // the code as a QR code, for a phone or another screen's camera
    if let Some(code) = code.filter(|_| s.together.qr) {
        let r = f.alloc(0.0, QR_SIZE);
        qr(
            f,
            &code,
            Rect::new(r.x + (r.w - QR_SIZE) / 2.0, r.y, QR_SIZE, QR_SIZE),
        );
    }
    small(f, &format!("Here now ({})", here.len()), t.ink, 18.0);
    let r = f.alloc(0.0, members_h(here.len()));
    for (i, m) in here.iter().take(8).enumerate() {
        let row = Rect::new(r.x, r.y + i as f32 * MEMBER_ROW, r.w, MEMBER_ROW);
        let cy = row.y + row.h / 2.0;
        f.put(Quad::rect(row.x, cy - 6.0, 12.0, 12.0, member_colour(&m.id)).radius(6.0));
        let name = if m.name.trim().is_empty() {
            "Someone"
        } else {
            m.name.as_str()
        };
        let you = if m.id == info.me.id { " (you)" } else { "" };
        // (a subscriber: the supporter badge, S17-T12)
        let badge = if m.badge { "  ♥ Supporter" } else { "" };
        // where they are, and to there; along with them as they move
        let there = s.together.people.iter().find(|p| p.id == m.id);
        let mut right = row.right();
        if let Some(p) = there.filter(|p| p.at.is_some()) {
            let followed = s.together.follow.as_ref() == Some(&p.id);
            let (label, op) = if followed {
                ("Stop", ops::UNFOLLOW.to_string())
            } else {
                ("Follow", format!("{}{}", ops::FOLLOW, p.id))
            };
            let w = 68.0;
            let b = Rect::new(right - w, cy - 14.0, w, 28.0);
            let kind = if followed {
                Kind::Primary
            } else {
                Kind::Secondary
            };
            if pill(
                f,
                &format!("together/follow/{}", p.id),
                b,
                label,
                kind,
                true,
            ) {
                actions.push(Action::Other(op));
            }
            let w = 52.0;
            let b = Rect::new(b.x - 6.0 - w, b.y, w, 28.0);
            if pill(
                f,
                &format!("together/go/{}", p.id),
                b,
                "Go",
                Kind::Secondary,
                true,
            ) {
                actions.push(Action::Other(format!("{}{}", ops::GO_TO, p.id)));
            }
            right = b.x - 8.0;
        }
        let start = f.here();
        let l = f.lay_out(
            &format!("{name}{you}{badge}"),
            &Style::body(13.0, t.ink).weight(600),
            None,
        );
        f.put_text(&l, row.x + 20.0, cy - l.height / 2.0);
        if let Some(p) = there {
            let w = f.lay_out(&p.place(s), &Style::body(12.0, subtle()), None);
            f.put_text(&w, row.x + 20.0 + l.width + 8.0, cy - w.height / 2.0);
        }
        f.clip_from(start, Rect::new(row.x, row.y, right - row.x, row.h));
    }
    if let Some(w) = s.together.way {
        small(f, &way_note(&w), subtle(), 0.0);
    }
    if !s.together.synced {
        small(f, "Getting the drawing from the others…", t.ink, 16.0);
    } else if !s.together.rows.is_empty() {
        small(f, "Layers", t.ink, 18.0);
        let rows = s.together.rows.clone();
        let gap = f.theme().gap;
        let content: f32 = rows.iter().map(|r| row_h(r, gap)).sum();
        let h = layers_h(&rows, gap);
        f.scroll_area("together/layers", h, content, |f| {
            for r in &rows {
                layer_row(f, r, actions);
            }
        });
    }
    small(f, live_note(s), subtle(), 16.0);
    let waiting = s.together.rooms.busy;
    if let Some(what) = waiting {
        small(f, what, t.ink, 16.0);
    }
    if can_keep(s) {
        f.row(44.0, |f| {
            if f.button("together/keep", "Keep it online", Kind::Secondary)
                .clicked
                && waiting.is_none()
            {
                s.together.rooms.keep = true;
            }
        });
    } else if in_room(s) {
        f.row(44.0, |f| {
            if f.button(
                "together/recordings",
                "Rooms and recordings",
                Kind::Secondary,
            )
            .clicked
            {
                crate::shell::account_ui::open_in_browser(&format!(
                    "{}/rooms",
                    crate::community::site()
                ));
            }
        });
    }
    if !s.together.error.is_empty() {
        let e = s.together.error.clone();
        small(f, &e, t.coral, 16.0);
    }
    f.row(44.0, |f| {
        f.then_right();
        if f.button("together/back", "Back to drawing", Kind::Primary)
            .clicked
        {
            actions.push(Action::Other(ops::CLOSE.into()));
        }
        if f.button("together/leave", "Leave", Kind::Secondary).clicked {
            actions.push(Action::Other(ops::LEAVE.into()));
        }
        // (something looks different from someone's screen: their layers asked for again)
        if f.button("together/resync", "Resync", Kind::Secondary)
            .clicked
        {
            actions.push(Action::Other(ops::RESYNC.into()));
        }
    });
}

/// A shared layer: its name and owner; asking to draw on it; its owner's answers.
fn layer_row(f: &mut Frame, r: &Row, actions: &mut Vec<Action>) {
    let t = f.theme();
    let line = |f: &mut Frame, text: &str, sub: &str| {
        let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
        let o = f.lay_out(sub, &Style::body(12.0, subtle()), None);
        let rr = f.remaining();
        f.put_text(&l, rr.x, rr.y + (rr.h - l.height) / 2.0);
        f.put_text(&o, rr.x + l.width + 8.0, rr.y + (rr.h - o.height) / 2.0);
    };
    f.row(36.0, |f| {
        f.then_right();
        if r.can_draw && !r.mine {
            small_tag(f, "you can draw");
        } else if !r.can_draw {
            let label = if r.asked { "Asked" } else { "Ask to draw here" };
            if f.button(&format!("together/ask/{}", r.lid), label, Kind::Secondary)
                .clicked
                && !r.asked
            {
                actions.push(Action::Other(format!("{}{}", ops::ASK, r.lid)));
            }
        }
        line(f, &r.name, if r.mine { "yours" } else { &r.owner });
    });
    for (who, name, text, own, draw) in &r.asks {
        f.row(22.0, |f| line(f, name, text));
        f.row(36.0, |f| {
            f.then_right();
            let k = format!("{} {who}", r.lid);
            if f.button(&format!("together/deny/{k}"), "No", Kind::Ghost)
                .clicked
            {
                actions.push(Action::Other(format!("{}{k}", ops::DENY)));
            }
            if (*own || *draw)
                && f.button(
                    &format!("together/hand/{k}"),
                    "Hand it over",
                    Kind::Secondary,
                )
                .clicked
            {
                actions.push(Action::Other(format!("{}{k}", ops::HAND)));
            }
            if !*own {
                let label = if *draw { "Let them draw" } else { "Allow" };
                if f.button(&format!("together/let/{k}"), label, Kind::Primary)
                    .clicked
                {
                    actions.push(Action::Other(format!("{}{k}", ops::LET)));
                }
            }
        });
    }
    if r.mine && !r.writers.is_empty() {
        let names: Vec<&str> = r.writers.iter().map(|(_, n)| n.as_str()).collect();
        let also = format!("Also drawing: {}", names.join(", "));
        f.row(22.0, |f| line(f, &also, ""));
        f.row(36.0, |f| {
            f.then_right();
            for (who, name) in &r.writers {
                let k = format!("{} {who}", r.lid);
                if f.button(
                    &format!("together/revoke/{k}"),
                    &format!("Take back from {name}"),
                    Kind::Ghost,
                )
                .clicked
                {
                    actions.push(Action::Other(format!("{}{k}", ops::REVOKE)));
                }
            }
        });
    }
}

fn small_tag(f: &mut Frame, text: &str) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::body(12.0, t.ink).weight(600), None);
    let r = f.alloc(l.width + 20.0, 26.0);
    f.put(Quad::rect(r.x, r.y, r.w, r.h, lilac()).radius(13.0));
    f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
}

/// Something to tell this person (an ask came, they said no…): a chip under the header.
fn note(f: &mut Frame, s: &mut State) {
    let Some((text, _)) = s.together.note.clone() else {
        return;
    };
    let t = f.theme();
    let anchor = s.header.layout.together;
    let l = f.lay_out(&text, &Style::body(13.0, t.on_ink).weight(600), Some(420.0));
    let (w, h) = (l.width + 28.0, l.height + 16.0);
    let r = Rect::new((anchor.right() - w).max(8.0), anchor.bottom() + 10.0, w, h);
    if f.is_open(NAME) {
        return;
    }
    f.overlay(|f| {
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.ink).radius(h.min(32.0) / 2.0));
        f.put_text(&l, r.x + 14.0, r.y + 8.0);
    });
}

/// Over the canvas: others' cursors (a dot and their name in their colour) and the chat
/// card in its corner.
pub fn canvas(f: &mut Frame, outer: Rect, s: &mut State) {
    if !s.together.live() {
        return;
    }
    // (the document's area: the card inside its edge, as the view measures it)
    let card = outer.inset(12.0);
    let t = f.theme();
    for c in s.together.cursors.clone() {
        // (only on the same frame, or while they draw on what's shown here)
        if s.together
            .people
            .iter()
            .any(|p| p.id == c.id && !p.with_you)
            || super::engine::games::unseen(s, &c.id)
        {
            continue;
        }
        let (x, y) = s.view.to_screen(card, c.x, c.y);
        if !card.contains(x, y) {
            continue;
        }
        f.put(Quad::rect(x - 6.0, y - 6.0, 12.0, 12.0, t.card).radius(6.0));
        f.put(Quad::rect(x - 4.0, y - 4.0, 8.0, 8.0, c.colour).radius(4.0));
        let l = f.lay_out(&c.name, &Style::body(12.0, t.on_coral).weight(700), None);
        let (w, h) = (l.width + 14.0, l.height + 6.0);
        f.put(Quad::rect(x + 8.0, y + 6.0, w, h, c.colour).radius(h / 2.0));
        f.put_text(&l, x + 15.0, y + 9.0);
    }
    // (a game has its guesses instead)
    if s.games.view.is_some() {
        return;
    }
    let above = chat(f, card, s);
    following(f, above, s);
}

/// Whom this person follows, just above the chat, and stopping it.
fn following(f: &mut Frame, chat: Rect, s: &mut State) {
    let Some(p) = s
        .together
        .follow
        .as_ref()
        .and_then(|id| s.together.people.iter().find(|p| p.id == *id))
        .cloned()
    else {
        return;
    };
    let text = format!("Following {} · {}", p.name, p.place(s));
    let l = f.lay_out(&text, &Style::body(13.0, [1.0; 4]).weight(700), Some(360.0));
    let (w, h) = (l.width + 16.0 + 12.0 + 64.0 + 6.0, 40.0);
    let r = Rect::new(chat.right() - w, chat.y - 8.0 - h, w, h);
    let mut stop = false;
    f.overlay(|f| {
        f.block(r);
        f.put(Quad::rect(r.x, r.y, r.w, r.h, p.colour).radius(h / 2.0));
        f.put_text(&l, r.x + 16.0, r.y + (h - l.height) / 2.0);
        let b = Rect::new(r.right() - 6.0 - 64.0, r.y + 6.0, 64.0, 28.0);
        stop = pill(f, "together/unfollow", b, "Stop", Kind::Secondary, true);
    });
    if stop {
        s.actions.push(Action::Other(ops::UNFOLLOW.into()));
    }
}

/// The chat: a small card in the canvas's corner; its button shows unread messages. Where
/// it is.
fn chat(f: &mut Frame, card: Rect, s: &mut State) -> Rect {
    let t = f.theme();
    let open = s.together.chat_open;
    let n = s.together.chat.len().min(CHAT_LINES);
    let line_h = 20.0;
    let h = if open {
        40.0 + n as f32 * line_h + 8.0 + 44.0 + 12.0
    } else {
        40.0
    };
    let r = Rect::new(
        card.right() - 16.0 - CHAT_W,
        card.bottom() - 16.0 - h,
        CHAT_W,
        h,
    );
    let mut actions = Vec::new();
    f.overlay(|f| {
        f.block(r);
        crate::shell::kit::glass(f, r, POPOVER_RADIUS);
        let head = Rect::new(r.x, r.y, r.w, 40.0);
        let res = f.interact(id("together/chat/head"), head);
        if res.clicked {
            actions.push(Action::Other(ops::CHAT.into()));
        }
        let l = f.lay_out("Chat", &Style::body(14.0, t.ink).weight(700), None);
        f.put_text(&l, head.x + 16.0, head.y + (40.0 - l.height) / 2.0);
        if !open && s.together.unread > 0 {
            let b = f.lay_out(
                &s.together.unread.to_string(),
                &Style::body(12.0, t.on_coral).weight(700),
                None,
            );
            let bw = b.width + 14.0;
            let bx = head.x + 16.0 + l.width + 8.0;
            f.put(Quad::rect(bx, head.y + 10.0, bw, 20.0, t.coral).radius(10.0));
            f.put_text(&b, bx + 7.0, head.y + 10.0 + (20.0 - b.height) / 2.0);
        }
        if !open {
            return;
        }
        let from = s.together.chat.len() - n;
        for (i, c) in s.together.chat[from..].iter().enumerate() {
            let y = r.y + 40.0 + i as f32 * line_h;
            let (who, colour) = if c.system {
                (String::new(), subtle())
            } else if c.mine {
                ("You ".to_string(), member_colour(&c.from))
            } else {
                (format!("{} ", c.name), member_colour(&c.from))
            };
            let a = f.lay_out(&who, &Style::body(13.0, colour).weight(700), None);
            let b = f.lay_out(
                &c.text,
                &Style::body(13.0, if c.system { subtle() } else { t.ink }),
                None,
            );
            let start = f.here();
            f.put_text(&a, r.x + 16.0, y);
            f.put_text(&b, r.x + 16.0 + a.width, y);
            f.clip_from(start, Rect::new(r.x + 8.0, y, r.w - 16.0, line_h));
        }
        let fr = Rect::new(r.x + 12.0, r.bottom() - 12.0 - 44.0, r.w - 24.0, 44.0);
        let mut text = s.together.chat_text.clone();
        f.column_in(fr, 0.0, |f| {
            if f.text_field("together/chat/text", &mut text, "Say something", fr.w)
                .changed
            {
                s.together.chat_text = text.chars().take(500).collect();
            }
        });
        if f.typing() && f.take_key("Return", false) {
            actions.push(Action::Other(ops::SAY.into()));
        }
    });
    s.actions.extend(actions);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::together::{Access, ChatLine, CursorView, net::Info};
    use crate::state::Workspace;

    fn member(id: char, name: &str) -> krayumi_share::Member {
        let key = krayumi_share::SecretKey::generate();
        let _ = id;
        krayumi_share::Member {
            id: key.public().to_string(),
            name: name.into(),
            addr: krayumi_share::EndpointAddr::new(key.public()),
            badge: false,
        }
    }

    /// The dialog, the chat and cursors in their states, drawn off-screen (no window):
    /// `PP_SHOTS` = where.
    #[test]
    #[ignore = "pictures: PP_SHOTS=dir cargo test -p krayumi-native -- --ignored together_pictures"]
    fn together_pictures() {
        let dir = std::env::var("PP_SHOTS").expect("PP_SHOTS");
        let base = || {
            let mut s = State::demo();
            s.workspace = Workspace::Draw;
            s
        };
        let mut shots: Vec<(&str, State)> = Vec::new();
        let mut s = base();
        s.together.open = true;
        s.together.name = "Mina".into();
        s.together.code = "7M4P-K2QX".into();
        shots.push(("start", s));
        let mut s = base();
        s.together.open = true;
        s.together.name = "Mina".into();
        s.together.busy = true;
        s.together.error = "The invite has no one to ask.".into();
        shots.push(("connecting", s));
        let (me, sam, rin) = (member('a', "Mina"), member('b', "Sam"), member('c', "Rin"));
        let live = |open: bool| {
            let mut s = base();
            s.together.open = open;
            s.together.info = Some(Info {
                invite: format!("pp1-{}", "Q".repeat(140)),
                code: krayumi_share::Code::Short("7M4P-K2QX".into()),
                me: me.clone(),
                members: vec![me.clone(), sam.clone(), rin.clone()],
                host: true,
            });
            s.together.synced = true;
            s.together.rows = vec![
                Row {
                    lid: "aaaaaaaaaaaa:3".into(),
                    name: "Sam’s layer".into(),
                    owner: "Sam".into(),
                    mine: false,
                    can_draw: false,
                    asked: false,
                    writers: vec![],
                    asks: vec![],
                },
                Row {
                    lid: "aaaaaaaaaaaa:2".into(),
                    name: "Clean".into(),
                    owner: "Mina".into(),
                    mine: true,
                    can_draw: true,
                    asked: false,
                    writers: vec![(rin.id.clone(), "Rin".into())],
                    asks: vec![(
                        sam.id.clone(),
                        "Sam".into(),
                        "asks to draw here".into(),
                        false,
                        true,
                    )],
                },
            ];
            s.together.access = vec![
                Some(Access {
                    lid: "aaaaaaaaaaaa:2".into(),
                    mine: true,
                    can_draw: true,
                    owner: "Mina".into(),
                    asked: false,
                    other: None,
                    group: None,
                }),
                Some(Access {
                    lid: "aaaaaaaaaaaa:3".into(),
                    mine: false,
                    can_draw: false,
                    owner: "Sam".into(),
                    asked: false,
                    other: None,
                    group: None,
                }),
                None,
                None,
            ];
            s.together.cursors = vec![CursorView {
                id: sam.id.clone(),
                name: "Sam".into(),
                colour: crate::shell::engine::together::member_colour(&sam.id),
                x: 900.0,
                y: 420.0,
            }];
            s
        };
        // where everyone is: in the window, on the timeline, one followed
        let with_people = |open: bool| {
            let mut s = live(open);
            s.workspace = Workspace::Animate;
            let (sc, cut) = (s.cuts.scene, s.cuts.cut);
            let person = |m: &krayumi_share::Member, name: &str, at| {
                crate::shell::engine::together::people::Person {
                    id: m.id.clone(),
                    name: name.into(),
                    colour: member_colour(&m.id),
                    at: Some(at),
                    with_you: true,
                }
            };
            s.together.people = vec![
                person(&sam, "Sam", (sc, cut, 14)),
                person(&rin, "Rin", (0, 0, 3)),
            ];
            s
        };
        shots.push(("people-window", with_people(true)));
        let mut s = with_people(false);
        s.together.follow = Some(sam.id.clone());
        shots.push(("people-timeline", s));
        use crate::shell::together_start::{self, Step};
        for (name, step) in [
            ("start-choose", Step::Choose),
            ("start-host", Step::Host),
            ("start-join", Step::Join),
        ] {
            let mut s = State::start(crate::settings::Settings::default());
            together_start::show(&mut s);
            s.together.start.step = step;
            s.together.name = "Mina".into();
            shots.push((name, s));
        }
        shots.push(("live", live(true)));
        let mut s = live(false);
        s.together.chat_open = true;
        for (who, mine, text) in [
            (&sam, false, "Hold the anticipation two frames longer?"),
            (&me, true, "On it"),
            (&rin, false, "Arc on the hand: a touch higher"),
        ] {
            s.together.chat.push(ChatLine {
                from: who.id.clone(),
                name: who.name.clone(),
                mine,
                system: false,
                text: text.into(),
            });
        }
        s.together.chat.push(ChatLine {
            from: String::new(),
            name: String::new(),
            mine: false,
            system: true,
            text: "Rin joined".into(),
        });
        shots.push(("chat-cursors", s));
        let mut s = live(false);
        s.together.unread = 3;
        s.together.note = Some((
            "Sam asks to draw on “Clean”: see Live collaboration.".into(),
            std::time::Instant::now() + std::time::Duration::from_secs(60),
        ));
        shots.push(("note-unread", s));
        for (name, mut s) in shots {
            crate::shell::render_png(
                &mut s,
                1440,
                900,
                1.0,
                &format!("{dir}/together-{name}.png"),
            )
            .unwrap();
        }
    }

    /// The drawn modules read back as a grid (from the rectangles alone): its side and dark
    /// modules, the module's size.
    fn read_back(cells: &[Rect]) -> (usize, Vec<Vec<bool>>, f32) {
        let cell = cells[0].w;
        let x0 = cells.iter().map(|c| c.x).fold(f32::MAX, f32::min);
        let y0 = cells.iter().map(|c| c.y).fold(f32::MAX, f32::min);
        let x1 = cells.iter().map(|c| c.right()).fold(f32::MIN, f32::max);
        let n = ((x1 - x0) / cell).round() as usize;
        let mut g = vec![vec![false; n]; n];
        for c in cells {
            assert_eq!((c.w, c.h), (cell, cell), "square modules, all one size");
            let (cx, cy) = ((c.x - x0) / cell, (c.y - y0) / cell);
            assert!(cx.fract() == 0.0 && cy.fract() == 0.0, "on the grid");
            g[cy as usize][cx as usize] = true;
        }
        (n, g, cell)
    }

    /// The format information round the top-left finder: (EC level bits, mask), checked.
    fn format_of(g: &[Vec<bool>]) -> (u32, u32) {
        let at = |col: usize, row: usize| g[row][col] as u32;
        let mut bits = 0u32;
        for i in 0..=5 {
            bits |= at(8, i) << i;
        }
        bits |= at(8, 7) << 6;
        bits |= at(8, 8) << 7;
        bits |= at(7, 8) << 8;
        for i in 9..15 {
            bits |= at(14 - i, 8) << i;
        }
        bits ^= 0x5412;
        let data = bits >> 10;
        // (its BCH code checks)
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        assert_eq!(bits, data << 10 | rem, "the format information reads");
        (data >> 3, data & 7)
    }

    fn finders_at_three_corners(n: usize, g: &[Vec<bool>]) {
        for (r0, c0) in [(0, 0), (0, n - 7), (n - 7, 0)] {
            for r in 0..7 {
                for c in 0..7 {
                    let ring = r == 0 || r == 6 || c == 0 || c == 6;
                    let core = (2..=4).contains(&r) && (2..=4).contains(&c);
                    assert_eq!(g[r0 + r][c0 + c], ring || core, "finder at {r0},{c0}");
                }
            }
        }
    }

    #[test]
    fn the_invites_qr_code_reads_back() {
        let r = Rect::new(100.5, 40.25, QR_SIZE, QR_SIZE);
        // a short code (version 1): read right through, as a camera would
        let text = "pp1-AbCdEf";
        let cells = qr_cells(text, r);
        let (n, g, cell) = read_back(&cells);
        assert_eq!(n, 21, "version 1");
        assert!(cell >= 1.0 && cell.fract() == 0.0, "whole pixels");
        let x0 = cells.iter().map(|c| c.x).fold(f32::MAX, f32::min);
        let y0 = cells.iter().map(|c| c.y).fold(f32::MAX, f32::min);
        assert!(x0.fract() == 0.0 && y0.fract() == 0.0);
        assert!(
            x0 - r.x >= 4.0 * cell && y0 - r.y >= 4.0 * cell,
            "the quiet zone"
        );
        assert!(x0 + n as f32 * cell + 4.0 * cell <= r.right() + 0.5);
        assert!(y0 + n as f32 * cell + 4.0 * cell <= r.bottom() + 0.5);
        finders_at_three_corners(n, &g);
        let (ec, mask) = format_of(&g);
        assert_eq!(ec, 0, "error correction M");
        // the data, read in the zigzag, unmasked
        let function = |row: usize, col: usize| {
            (row <= 8 && col <= 8)
                || (row <= 8 && col >= n - 8)
                || (row >= n - 8 && col <= 8)
                || row == 6
                || col == 6
        };
        let masked = |row: usize, col: usize| {
            let (x, y) = (col, row);
            match mask {
                0 => (x + y) % 2 == 0,
                1 => y % 2 == 0,
                2 => x % 3 == 0,
                3 => (x + y) % 3 == 0,
                4 => (x / 3 + y / 2) % 2 == 0,
                5 => x * y % 2 + x * y % 3 == 0,
                6 => (x * y % 2 + x * y % 3) % 2 == 0,
                _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
            }
        };
        let mut bits = Vec::new();
        let mut right = n as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..n {
                for j in 0..2 {
                    let col = (right - j) as usize;
                    let upward = ((right + 1) & 2) == 0;
                    let row = if upward { n - 1 - vert } else { vert };
                    if !function(row, col) {
                        bits.push(g[row][col] ^ masked(row, col));
                    }
                }
            }
            right -= 2;
        }
        // (16 data codewords in version 1-M, one block)
        let bytes: Vec<u8> = bits
            .chunks(8)
            .take(16)
            .map(|b| b.iter().fold(0u8, |a, &v| a << 1 | v as u8))
            .collect();
        let mut stream = bytes
            .iter()
            .flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1));
        let mut take = |k: usize| (0..k).fold(0u32, |a, _| a << 1 | stream.next().unwrap() as u32);
        assert_eq!(take(4), 0b0100, "byte mode");
        let len = take(8) as usize;
        let read: Vec<u8> = (0..len).map(|_| take(8) as u8).collect();
        assert_eq!(String::from_utf8(read).unwrap(), text);

        // a real invite's length: the finders and the format read, it fits its square
        let long = format!("pp1-{}", "Zx9_".repeat(60));
        let cells = qr_cells(&long, r);
        let (n, g, _) = read_back(&cells);
        assert!(n > 21);
        finders_at_three_corners(n, &g);
        assert_eq!(format_of(&g).0, 0);
        assert!(
            cells.iter().all(|c| r.contains(c.x, c.y)
                && c.right() <= r.right()
                && c.bottom() <= r.bottom())
        );
        // too long for a QR code: none (the white square only)
        assert!(qr_cells(&"x".repeat(4000), r).is_empty());
    }
}
