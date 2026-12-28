//! Live collaboration from the start page: a window that asks first. Host (pick a canvas and
//! its size, then the session starts on it), Join (a code, or one of the account's rooms) or
//! play a game together ([`super::engine::sketch_it`]).
//! Nothing opens behind it until one is picked; inside a project the header's button has its
//! own window ([`super::together_ui`]), which shares that project.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::together::ops;
use crate::shell::home::{TEMPLATES, Template, VIDEO_TEMPLATES, drawing_shown};
use crate::shell::{features, kit};
use crate::state::{Action, State};

const NAME: &str = "together/start";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Step {
    /// Host or Join
    #[default]
    Choose,
    /// the canvas to host on
    Host,
    Join,
    /// Sketch It: how long it goes on
    SketchIt,
}

/// What waits for its canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Host,
    /// join with the code typed (with unsaved work behind the start page: it's asked about
    /// first, as any new canvas does)
    Join,
    /// host a game of Sketch It
    SketchIt,
}

/// The window ([`super::engine::together::TogetherUi::start`]).
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub open: bool,
    was: bool,
    pub step: Step,
    /// the canvas picked: one of [`canvases`]; past them, a size of one's own
    pub canvas: usize,
    pub width: String,
    pub height: String,
    /// what to do once the canvas asked for is there ("Save first?" may come between)
    pub next: Option<Next>,
}

/// Opens it, on Host or Join.
pub fn show(s: &mut State) {
    // (its button in a project is what the session hangs from: on, if it was off)
    features::set(&mut s.settings, features::TOGETHER, true);
    s.together.error.clear();
    s.together.rooms.list = None;
    s.together.start = Start {
        open: true,
        width: s.settings.new_width.to_string(),
        height: s.settings.new_height.to_string(),
        ..Default::default()
    };
}

/// The canvases offered: the animation sizes, then the drawing ones (as New has them), and
/// whether each is for drawing.
fn canvases() -> Vec<(Template, bool)> {
    TEMPLATES
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, i >= VIDEO_TEMPLATES))
        .chain(drawing_shown().into_iter().map(|t| (*t, true)))
        .collect()
}

/// The canvas picked, as the action that makes it; none while a size of one's own isn't one.
fn picked(x: &Start, fps: u32) -> Option<Action> {
    if let Some((t, drawing)) = canvases().get(x.canvas) {
        return Some(if *drawing {
            t.drawing_action()
        } else {
            t.action()
        });
    }
    let (w, h, fps) = crate::shell::engine::files::parse_size(&format!(
        "{}x{}@{fps}",
        x.width.trim(),
        x.height.trim()
    ))?;
    Some(crate::shell::home::new_action(w, h, fps))
}

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if s.together.start.open || s.together.rooms.busy.is_some() {
        crate::shell::hub::net::poll(f, s);
        crate::rooms::tick(s);
    }
    let mut open = s.together.start.open;
    let mut was = s.together.start.was;
    let title = match s.together.start.step {
        Step::Choose => "Live collaboration",
        Step::Host => "Host: pick a canvas",
        Step::Join => "Join",
        Step::SketchIt => "Sketch It",
    };
    let size = match s.together.start.step {
        Step::Choose => (600.0, 444.0),
        Step::Host => (720.0, 520.0),
        Step::Join => (520.0, 340.0),
        Step::SketchIt => (560.0, 420.0),
    };
    kit::modal(
        f,
        NAME,
        &mut open,
        &mut was,
        win,
        size,
        title,
        |f| match s.together.start.step {
            Step::Choose => choose(f, s),
            Step::Host => host(f, s),
            Step::Join => join(f, s),
            Step::SketchIt => sketch_it(f, s),
        },
    );
    let x = &mut s.together.start;
    if x.open && !open {
        f.unfocus();
    }
    // (hosting: put away here, its canvas on the way)
    x.open = open && x.open;
    x.was = was && x.open;
    if !x.open && f.is_open(NAME) {
        f.close();
    }
}

/// In a project: the start page's window is away, whatever closed it (a session joined).
pub fn away(f: &mut Frame, s: &mut State) {
    s.together.start.open = false;
    s.together.start.was = false;
    if f.is_open(NAME) {
        f.close();
        f.unfocus();
    }
}

/// Joins with the code typed.
fn go_in(s: &mut State) {
    if s.project.unsaved {
        s.together.start.open = false;
        s.together.start.next = Some(Next::Join);
        s.actions.push(TEMPLATES[0].action());
    } else {
        s.actions.push(Action::Other(ops::JOIN.into()));
    }
}

/// A big tile: a heading and what it does.
fn choice(f: &mut Frame, name: &str, r: Rect, title: &str, note: &str) -> bool {
    let t = f.theme();
    let res = f.interact(id(name), r);
    let mix = crate::shell::header::mix;
    let bg = match (res.held, res.hovered) {
        (true, _) => mix(t.card, t.ink, 0.1),
        (_, true) => mix(t.card, t.ink, 0.05),
        _ => t.card,
    };
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, bg)
            .radius(20.0)
            .border(1.0, t.line),
    );
    f.describe(
        name,
        krayumi_ui::a11y::Role::Button,
        &format!("{title}: {note}"),
    );
    let w = r.w - 40.0;
    let l = f.lay_out(title, &Style::body(19.0, t.ink).weight(800), Some(w));
    f.put_text(&l, r.x + 20.0, r.y + 24.0);
    let n = f.lay_out(note, &Style::body(14.0, t.subtle).weight(500), Some(w));
    f.put_text(&n, r.x + 20.0, r.y + 24.0 + l.height + 10.0);
    res.clicked
}

fn choose(f: &mut Frame, s: &mut State) {
    let all = f.alloc(0.0, 176.0 + 16.0 + 108.0);
    let r = Rect::new(all.x, all.y, all.w, 176.0);
    let w = (r.w - 16.0) / 2.0;
    let mut to = None;
    if choice(
        f,
        "together/start/host",
        Rect::new(r.x, r.y, w, r.h),
        "Host",
        "Pick a canvas, then send your code. People join and draw on it with you.",
    ) {
        to = Some(Step::Host);
    }
    if choice(
        f,
        "together/start/join",
        Rect::new(r.x + w + 16.0, r.y, w, r.h),
        "Join",
        "Someone sent you a code. Paste it to come into their canvas or game.",
    ) {
        to = Some(Step::Join);
    }
    if choice(
        f,
        "together/start/sketch-it",
        Rect::new(r.x, r.bottom() + 16.0, r.w, 108.0),
        "Play Sketch It",
        "A game for two or more: one draws a word, the others race to guess it.",
    ) {
        to = Some(Step::SketchIt);
    }
    if let Some(step) = to {
        s.together.error.clear();
        s.together.start.step = step;
        f.again_at(std::time::Instant::now());
    }
}

/// This person's name, as the others see it.
fn name_field(f: &mut Frame, s: &mut State) {
    let t = f.theme();
    kit::text(f, "Your name, as others see it", 13.0, t.subtle, 600);
    let w = f.remaining().w;
    let mut name = s.together.name.clone();
    if f.text_field("together/start/name", &mut name, "Your name", w)
        .changed
    {
        s.together.name = name.chars().take(24).collect();
    }
}

fn error(f: &mut Frame, s: &State) {
    if !s.together.error.is_empty() {
        let t = f.theme();
        kit::text(f, &s.together.error, 13.0, t.coral, 600);
    }
}

/// Back on the left, the main button on the right. (back, go)
fn foot(f: &mut Frame, label: &str, ready: bool) -> (bool, bool) {
    let r = f.alloc(0.0, 44.0);
    let bw = kit::pill_width(f, "Back") + 16.0;
    let gw = kit::pill_width(f, label) + 24.0;
    let back = kit::pill(
        f,
        "together/start/back",
        Rect::new(r.x, r.y, bw, r.h),
        "Back",
        Kind::Secondary,
        true,
    );
    let go = kit::pill(
        f,
        "together/start/go",
        Rect::new(r.right() - gw, r.y, gw, r.h),
        label,
        Kind::Primary,
        ready,
    );
    (back, go)
}

fn host(f: &mut Frame, s: &mut State) {
    let t = f.theme();
    let all = canvases();
    let cols = 4usize;
    let (gap, h) = (10.0, 92.0);
    let rows = (all.len() + 1).div_ceil(cols);
    let g = f.alloc(0.0, rows as f32 * (h + gap) - gap);
    let w = (g.w - gap * (cols as f32 - 1.0)) / cols as f32;
    for i in 0..=all.len() {
        let r = Rect::new(
            g.x + (i % cols) as f32 * (w + gap),
            g.y + (i / cols) as f32 * (h + gap),
            w,
            h,
        );
        let name = format!("together/start/canvas/{i}");
        let res = f.interact(id(&name), r);
        // (the one picked ringed; Custom's the last)
        let on = s.together.start.canvas.min(all.len()) == i;
        let (title, note, side) = match all.get(i) {
            Some((c, _)) => (
                c.name,
                format!("{} × {}", c.width, c.height),
                (c.width as f32, c.height as f32),
            ),
            None => ("Custom size", "Any width and height".into(), (1.0, 1.0)),
        };
        let bg = if res.held || res.hovered {
            crate::shell::header::mix(t.card, t.ink, 0.05)
        } else {
            t.card
        };
        f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(16.0).border(
            if on { 2.0 } else { 1.0 },
            if on { t.coral } else { t.line },
        ));
        f.describe(
            &name,
            krayumi_ui::a11y::Role::Button,
            &format!("{title}, {note}{}", if on { ", picked" } else { "" }),
        );
        let k = 26.0 / side.0.max(side.1);
        let (sw, sh) = (side.0 * k, side.1 * k);
        let (cx, cy) = (r.x + 14.0 + 13.0, r.y + 12.0 + 13.0);
        f.put(
            Quad::rect(cx - sw / 2.0, cy - sh / 2.0, sw, sh, t.card)
                .radius(3.0)
                .border(2.0, t.ink),
        );
        let tw = Some(r.w - 24.0);
        kit::put_line(f, title, r.x + 14.0, r.y + 48.0, 14.0, t.ink, 700, tw);
        kit::put_line(f, &note, r.x + 14.0, r.y + 67.0, 12.0, t.subtle, 500, tw);
        if res.clicked {
            s.together.start.canvas = i;
        }
    }
    let custom = s.together.start.canvas >= all.len();
    if custom {
        let row = f.alloc(0.0, 68.0);
        let fw = (row.w - 12.0) / 2.0;
        let x = &mut s.together.start;
        for (k, (label, v)) in [("Width (px)", &mut x.width), ("Height (px)", &mut x.height)]
            .into_iter()
            .enumerate()
        {
            let at = row.x + k as f32 * (fw + 12.0);
            kit::put_line(f, label, at, row.y, 12.0, t.subtle, 600, None);
            f.column_in(Rect::new(at, row.y + 22.0, fw, 44.0), 0.0, |f| {
                f.text_field(&format!("together/start/size/{k}"), v, "", fw);
            });
        }
    }
    name_field(f, s);
    let make = picked(&s.together.start, s.settings.new_fps);
    if make.is_none() {
        let most = crate::shell::engine::canvas_size::most();
        let why = format!("Each side: {} to {most} px.", crate::settings::SIDE_MIN);
        kit::text(f, &why, 13.0, t.coral, 600);
    }
    error(f, s);
    let named = !s.together.name.trim().is_empty();
    let (back, go) = foot(f, "Start hosting", named && make.is_some());
    if back {
        s.together.start.step = Step::Choose;
    } else if go && let Some(make) = make {
        s.together.start.open = false;
        s.together.start.next = Some(Next::Host);
        s.actions.push(make);
    }
}

/// Sketch It: how long, then its canvas and code.
fn sketch_it(f: &mut Frame, s: &mut State) {
    use crate::shell::engine::sketch_it::{CANVAS, rules};
    let t = f.theme();
    kit::text(
        f,
        "Everyone draws once a round. Guess first for the most points; the sooner your drawing is guessed, the more you get for it.",
        14.0,
        t.subtle,
        500,
    );
    let each = rules::ROUNDS.map(|n| n.to_string());
    let each: Vec<&str> = each.iter().map(String::as_str).collect();
    kit::labelled_choices(
        f,
        "together/start/rounds",
        "Rounds",
        &each,
        &mut s.sketch_it.rounds,
    );
    let each = rules::SECONDS.map(|n| n.to_string());
    let each: Vec<&str> = each.iter().map(String::as_str).collect();
    kit::labelled_choices(
        f,
        "together/start/seconds",
        "Seconds to draw",
        &each,
        &mut s.sketch_it.secs,
    );
    let each = rules::CHOICES.map(|n| n.to_string());
    let each: Vec<&str> = each.iter().map(String::as_str).collect();
    kit::labelled_choices(
        f,
        "together/start/choices",
        "Words to pick from",
        &each,
        &mut s.sketch_it.choices,
    );
    name_field(f, s);
    error(f, s);
    let named = !s.together.name.trim().is_empty();
    let (back, go) = foot(f, "Open the game", named);
    if back {
        s.together.start.step = Step::Choose;
    } else if go {
        s.together.start.open = false;
        s.together.start.next = Some(Next::SketchIt);
        let mut game = TEMPLATES[VIDEO_TEMPLATES];
        (game.width, game.height, game.grey) = (CANVAS.0, CANVAS.1, false);
        s.actions.push(game.drawing_action());
    }
}

fn join(f: &mut Frame, s: &mut State) {
    let t = f.theme();
    kit::text(f, "The code you were sent", 13.0, t.subtle, 600);
    let w = f.remaining().w;
    let mut code = s.together.code.clone();
    if f.text_field(
        "together/start/code",
        &mut code,
        "Paste a code: pp1-… or kr-…",
        w,
    )
    .changed
    {
        s.together.code = code;
        s.together.error.clear();
    }
    name_field(f, s);
    let busy = s.together.busy || s.together.rooms.busy.is_some();
    let named = !s.together.name.trim().is_empty();
    // the account's rooms: each a click away
    let rooms = s.together.rooms.list.clone().unwrap_or_default();
    if !rooms.is_empty() {
        kit::text(f, "Your rooms", 14.0, t.ink, 700);
    }
    let mut into = false;
    for m in &rooms {
        let r = f.alloc(0.0, 44.0);
        let bw = 84.0;
        let name = crate::shell::strips::ellipsize(&m.name, 34);
        let tw = Some(r.w - bw - 12.0);
        kit::put_line(f, &name, r.x, r.y + 4.0, 14.0, t.ink, 650, tw);
        let here = if m.here.is_empty() {
            "nobody's here now".to_string()
        } else {
            format!("here now: {}", m.here.join(", "))
        };
        kit::put_line(f, &here, r.x, r.y + 24.0, 12.0, t.subtle, 500, tw);
        if kit::pill(
            f,
            &format!("together/start/room/{}", m.id),
            Rect::new(r.right() - bw, r.y, bw, r.h),
            "Open",
            Kind::Secondary,
            !busy && named,
        ) {
            s.together.code = m.code.clone();
            into = true;
        }
    }
    if busy {
        let what = s.together.rooms.busy.unwrap_or("Connecting…");
        kit::text(f, what, 13.0, t.ink, 600);
    }
    error(f, s);
    let ready = !busy && named && !s.together.code.trim().is_empty();
    let enter = ready && f.take_key("Return", false);
    let (back, go) = foot(f, "Join", ready);
    if back && !busy {
        s.together.start.step = Step::Choose;
    } else if go || enter {
        into = true;
    }
    if into {
        go_in(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn the_canvas_picked_is_the_one_made() {
        let mut s = State::start(Settings::default());
        show(&mut s);
        let x = &mut s.together.start;
        assert_eq!(picked(x, 24), Some(TEMPLATES[0].action()));
        x.canvas = VIDEO_TEMPLATES;
        assert_eq!(
            picked(x, 24),
            Some(TEMPLATES[VIDEO_TEMPLATES].drawing_action())
        );
        // a size of one's own, or nothing while it isn't one
        x.canvas = usize::MAX;
        (x.width, x.height) = ("1000".into(), " 700 ".into());
        assert_eq!(
            picked(x, 24),
            Some(crate::shell::home::new_action(1000, 700, 24))
        );
        for bad in ["", "0", "abc", "999999"] {
            x.width = bad.into();
            assert_eq!(picked(x, 24), None, "{bad:?}");
        }
    }
}
