//! Optional extras (S18-T50, #625): the specialist parts of the app a new person may never
//! want (vector layers, screentone, pixel art, the AI critique, drawing together). Each can be
//! turned off: its tools, menu items, buttons and help then don't show. Turning one off
//! never deletes anything: a project that uses it still opens and shows its layers, and the
//! app offers to turn it back on.
//!
//! A fresh install starts with them off and shows the first-run setup to choose
//! ([`setup`]), before the tour; an update keeps everything as it was (all on). Settings ›
//! Features changes them any time, with no restart, and can run the setup again.
//!
//! These are Krayumi's own parts, not plugins: one "is it on" check ([`on`]) serves every
//! place that shows one.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::settings::Settings;
use crate::shell::kit;
use crate::state::{State, Tool};

/// One extra: its id (kept in `Settings::features_off`), its name, its line, the help
/// entries that are its own, and the menu items that are its own.
pub struct Feature {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub help: &'static [&'static str],
    pub items: &'static [&'static str],
}

pub const LINES: &str = "lines";
pub const TONE: &str = "screentone";
pub const PIXEL: &str = "pixel-art";
pub const AI: &str = "ai-critique";
pub const TOGETHER: &str = "together";

/// The extras, in the order the setup and Settings › Features list them.
pub const FEATURES: [Feature; 5] = [
    Feature {
        id: LINES,
        name: "Vector layers",
        about: "Strokes kept as editable lines: Vector select, smoothing and tapering a line after it's drawn, a scan or a rough traced into lines.",
        help: &[
            "tool.select-line",
            "tool.line-correction",
            "layers.line",
            "layers.convert-to-lines",
            "layers.line-cut-bend",
            "colour.line-colour",
            "sel.wand-lines",
        ],
        items: &["New vector layer", crate::shell::engine::scan_lines::OPEN],
    },
    Feature {
        id: TONE,
        name: "Screentone",
        about: "Manga dot and line tones: a layer's paint shown as a screentone, and screentone layers.",
        help: &["layers.screentone"],
        items: &[
            crate::shell::panel::TONE_ITEM,
            crate::shell::panel::TONE_NEW,
        ],
    },
    Feature {
        id: PIXEL,
        name: "Pixel art",
        about: "Whole pixels for sprites and games: no smoothing, a pixel grid, palette-only colours (File › Project settings…).",
        help: &["drawing.pixel-art", "drawing.game-sprite"],
        items: &[],
    },
    Feature {
        id: AI,
        name: "AI critique",
        about: "Drawing review with AI: a teacher's critique from your own ChatGPT or API key. Check with maths stays either way.",
        help: &[],
        items: &[],
    },
    Feature {
        id: TOGETHER,
        name: "Live collaboration",
        about: "Draw live with friends on one canvas: host a session or join one with a code.",
        help: &["together"],
        items: &[],
    },
];

/// The extras a fresh install starts with turned off (the owner's list, 2026-12-12): all of
/// them.
pub const OFF_ON_A_FRESH_INSTALL: [&str; 5] = [LINES, TONE, PIXEL, AI, TOGETHER];

/// Is the extra `id` on?
pub fn on(st: &Settings, id: &str) -> bool {
    !st.features_off.iter().any(|x| x == id)
}

/// Turns the extra `id` on or off.
pub fn set(st: &mut Settings, id: &str, want: bool) {
    st.features_off.retain(|x| x != id);
    if !want {
        st.features_off.push(id.to_string());
    }
}

/// Is the tool shown (on the rail, by its key)? Vector select is the vector layers'.
pub fn tool_on(st: &Settings, t: Tool) -> bool {
    t != Tool::Lines || on(st, LINES)
}

/// Is a menu item one of an extra that's off?
pub fn hides_item(st: &Settings, item: &str) -> bool {
    FEATURES
        .iter()
        .any(|x| !on(st, x.id) && x.items.contains(&item))
}

/// The help entries of the extras that are off (Help doesn't list them).
pub fn hidden_help(st: &Settings) -> Vec<&'static str> {
    FEATURES
        .iter()
        .filter(|x| !on(st, x.id))
        .flat_map(|x| x.help.iter().copied())
        .chain(crate::shell::mode::hidden_help(st).iter().copied())
        .collect()
}

/// A menu's items with the hidden extras' taken out (and no two separators in a row, nor
/// one at either end, left behind).
pub fn filter_items(st: &Settings, items: Vec<(String, String)>) -> Vec<(String, String)> {
    // (nothing hidden: the menu exactly as it was made)
    if !items.iter().any(|it| hides_item(st, &it.0)) {
        return items;
    }
    let mut out: Vec<(String, String)> = Vec::with_capacity(items.len());
    for it in items {
        if hides_item(st, &it.0) {
            continue;
        }
        if it.0 == "-" && out.last().is_none_or(|l| l.0 == "-") {
            continue;
        }
        out.push(it);
    }
    while out.last().is_some_and(|l| l.0 == "-") {
        out.pop();
    }
    out
}

/// The extras the open project uses that are off now.
pub fn used_but_off(s: &State) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !on(&s.settings, LINES) && s.layers.iter().any(|l| l.lines) {
        out.push(LINES);
    }
    if !on(&s.settings, TONE) && s.layers.iter().any(|l| l.toned) {
        out.push(TONE);
    }
    if !on(&s.settings, PIXEL) && s.pixel.on {
        out.push(PIXEL);
    }
    out
}

/// What the setup and the offers keep between passes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeaturesUi {
    /// the setup's window was up at the last pass
    pub was: bool,
    /// the extras a project was opened with while off, asked about once a project (its
    /// file, the extra)
    pub asked: Vec<(Option<std::path::PathBuf>, &'static str)>,
    /// Simple mode was on at the last pass (switched on: a hidden tool in hand goes back
    /// to the brush; its key still picks it after)
    pub simple_was: bool,
}

/// The setup's ticks, as Settings keep them: every extra on, or the basics only.
pub fn everything(st: &mut Settings) {
    st.features_off.clear();
}
pub fn basics(st: &mut Settings) {
    st.features_off = FEATURES.iter().map(|x| x.id.to_string()).collect();
}

/// What someone can be here for (#1141): the setting's id and the choice's words.
pub const HERE_FOR: [(&str, &str); 3] = [
    ("draw", "Draw"),
    ("animate", "Animate"),
    ("learn", "Learn to draw"),
];

/// Only here to draw (or learn to): animation's practice, sizes and tours step back.
pub fn drawing_only(st: &Settings) -> bool {
    !st.here_for.is_empty() && !st.here_for.iter().any(|x| x == "animate")
}

const HERE_ROW: f32 = 60.0;

/// "I'm here to: Draw · Animate · Learn to draw" (#1141), more than one allowed; none
/// picked is all of it.
fn here_row(f: &mut Frame, st: &mut Settings, x: f32, y: f32, key: &str) {
    let t = f.theme();
    let l = f.lay_out(
        "I'm here to",
        &krayumi_ui::text::Style::body(15.0, t.ink).weight(700),
        None,
    );
    f.put_text(&l, x, y + (44.0 - l.height) / 2.0);
    let mut bx = x + l.width + 16.0;
    for (id, text) in HERE_FOR {
        let w = kit::pill_width(f, text);
        let on = st.here_for.iter().any(|x| x == id);
        if kit::pill(
            f,
            &format!("{key}/here/{id}"),
            Rect::new(bx, y, w, 44.0),
            text,
            if on { Kind::Primary } else { Kind::Secondary },
            true,
        ) {
            if on {
                st.here_for.retain(|x| x != id);
            } else {
                st.here_for.push(id.to_string());
            }
        }
        bx += w + 10.0;
    }
}

/// The setup finished (Done, or its window closed): what's ticked is kept as it is, the
/// tour is offered next.
pub fn finish_setup(s: &mut State) {
    s.settings.setup_pending = false;
    s.features.was = false;
    // (a tool that's gone now: the brush)
    if !tool_on(&s.settings, s.tool) || !crate::shell::mode::on_rail(&s.settings, s.tool) {
        s.tool = Tool::Brush;
    }
}

const ROW: f32 = 74.0;

/// Each pass, before the tour: the first-run setup while it's to show, then an offer to
/// turn on an extra the open project uses. True while the setup shows (the tour waits).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) -> bool {
    if s.settings.setup_pending && !cfg!(test) {
        // (Settings › Features › Run setup again: Settings gives way to it)
        if s.dialogs.settings.open {
            s.dialogs.settings.open = false;
            return true;
        }
        setup(f, win, s);
        return true;
    }
    if !tool_on(&s.settings, s.tool) {
        s.tool = Tool::Brush;
    }
    let simple = crate::shell::mode::simple(&s.settings);
    if simple && !s.features.simple_was && !crate::shell::mode::on_rail(&s.settings, s.tool) {
        s.tool = Tool::Brush;
    }
    s.features.simple_was = simple;
    offer(f, win, s);
    false
}

/// The first-run setup: the extras, each with its line and a switch; Turn on everything,
/// Just the basics, Done.
pub fn setup(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = true;
    let mut was = s.features.was;
    let size = (
        620.0,
        214.0 + HERE_ROW + MODE_ROW + FEATURES.len() as f32 * ROW,
    );
    let inner = kit::modal_content(win, size);
    let st = &mut s.settings;
    let mut done = false;
    kit::modal(
        f,
        "dialog/features-setup",
        &mut open,
        &mut was,
        win,
        size,
        "Welcome to Krayumi",
        |f| {
            let t = f.theme();
            let intro = "Krayumi has a few specialist extras. Turn on the ones you want now; the rest stay out of the way until you ask for them (File › Settings… › Features).";
            let l = f.lay_out(
                intro,
                &krayumi_ui::text::Style::body(14.0, kit::subtle()),
                Some(inner.w),
            );
            // (all of it taken, Done included: a short window scrolls to it)
            let needed = l.height
                + 16.0
                + HERE_ROW
                + MODE_ROW
                + FEATURES.len() as f32 * ROW
                + 8.0
                + 16.0
                + 44.0;
            let top = f.alloc(0.0, inner.h.max(needed));
            let mut y = top.y;
            f.put_text(&l, inner.x, y);
            y += l.height + 16.0;
            here_row(f, st, inner.x, y, "setup");
            y += HERE_ROW;
            mode_row(f, st, inner.x, y, "setup");
            y += MODE_ROW;
            rows(f, st, inner.x, y, inner.w, "setup");
            y += FEATURES.len() as f32 * ROW + 8.0;
            f.put(Quad::rect(inner.x, y, inner.w, 1.0, t.line));
            y += 16.0;
            let mut x = inner.x;
            for (name, text, kind) in [
                ("setup/everything", "Turn on everything", Kind::Secondary),
                ("setup/basics", "Just the basics", Kind::Ghost),
            ] {
                let w = kit::pill_width(f, text);
                if kit::pill(f, name, Rect::new(x, y, w, 44.0), text, kind, true) {
                    if name == "setup/everything" {
                        everything(st);
                    } else {
                        basics(st);
                    }
                }
                x += w + 10.0;
            }
            let w = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "setup/done",
                Rect::new(inner.right() - w, y, w, 44.0),
                "Done",
                Kind::Primary,
                true,
            ) {
                done = true;
            }
        },
    );
    s.features.was = was;
    if done || !open {
        if done {
            f.close();
        }
        finish_setup(s);
    }
}

const MODE_ROW: f32 = 60.0;

/// "Start in: Simple | Studio" (S19-T13): which mode, from `y` (shared by the setup and
/// Settings).
fn mode_row(f: &mut Frame, st: &mut Settings, x: f32, y: f32, key: &str) {
    let t = f.theme();
    let l = f.lay_out(
        "Start in",
        &krayumi_ui::text::Style::body(15.0, t.ink).weight(700),
        None,
    );
    f.put_text(&l, x, y + (44.0 - l.height) / 2.0);
    let mut bx = x + l.width + 16.0;
    for (name, text, simple) in [
        ("mode/simple", "Simple: the core tools", true),
        ("mode/studio", "Studio: everything", false),
    ] {
        let w = kit::pill_width(f, text);
        let kind = if st.simple_mode == simple {
            Kind::Primary
        } else {
            Kind::Secondary
        };
        if kit::pill(
            f,
            &format!("{key}/{name}"),
            Rect::new(bx, y, w, 44.0),
            text,
            kind,
            true,
        ) {
            st.simple_mode = simple;
        }
        bx += w + 10.0;
    }
}

/// The extras' rows from `y`: name, line, switch (shared by the setup and Settings).
fn rows(f: &mut Frame, st: &mut Settings, x: f32, y: f32, w: f32, key: &str) {
    let t = f.theme();
    for (i, feat) in FEATURES.iter().enumerate() {
        let ry = y + i as f32 * ROW;
        let name = f.lay_out(
            feat.name,
            &krayumi_ui::text::Style::body(15.0, t.ink).weight(700),
            Some(w - 80.0),
        );
        f.put_text(&name, x, ry + 4.0);
        let about = f.lay_out(
            feat.about,
            &krayumi_ui::text::Style::body(12.5, kit::subtle()),
            Some(w - 80.0),
        );
        f.put_text(&about, x, ry + 8.0 + name.height);
        let mut want = on(st, feat.id);
        let name = format!("{key}/feature/{}", feat.id);
        if kit::switch(f, &name, Rect::new(x + w - 48.0, ry, 48.0, 44.0), &mut want) {
            set(st, feat.id, want);
        }
        f.describe(&name, Role::Switch, feat.name);
    }
}

/// Settings › Features: the same list, changeable any time; all on, the basics only, or the
/// setup again.
pub fn section(f: &mut Frame, st: &mut Settings) {
    kit::text(
        f,
        "Optional extras. An extra that's off hides its tools, menu items, buttons and help; nothing is deleted, and a project that uses it still opens.",
        13.0,
        kit::subtle(),
        400,
    );
    let _ = f.alloc(0.0, 8.0);
    // what you're here for (Practice and the start page follow it), then Simple or Studio
    let r = f.alloc(0.0, HERE_ROW);
    here_row(f, st, r.x, r.y, "dialog/settings");
    // Simple or Studio mode (the header's switch too)
    let r = f.alloc(0.0, MODE_ROW);
    mode_row(f, st, r.x, r.y, "dialog/settings");
    let w = f.remaining().w;
    let r = f.alloc(0.0, FEATURES.len() as f32 * ROW);
    rows(f, st, r.x, r.y, w, "dialog/settings");
    let _ = f.alloc(0.0, 8.0);
    let r = f.alloc(0.0, 44.0);
    let mut x = r.x;
    for (name, text) in [
        ("dialog/settings/features-all", "Turn on everything"),
        ("dialog/settings/features-basics", "Just the basics"),
        ("dialog/settings/features-setup", "Run setup again"),
    ] {
        let pw = kit::pill_width(f, text);
        if kit::pill(
            f,
            name,
            Rect::new(x, r.y, pw, 44.0),
            text,
            Kind::Secondary,
            true,
        ) {
            match name {
                "dialog/settings/features-all" => everything(st),
                "dialog/settings/features-basics" => basics(st),
                _ => st.setup_pending = true,
            }
        }
        x += pw + 10.0;
    }
}

/// An open project uses an extra that's off: its layers show as they are, and a card
/// offers to turn the extra on (once a project).
fn offer(f: &mut Frame, win: Rect, s: &mut State) {
    if s.tour.is_some() || s.home.shown {
        return;
    }
    let path = s.project.path.clone();
    let Some(id) = used_but_off(s)
        .into_iter()
        .find(|id| !s.features.asked.iter().any(|(p, x)| *p == path && x == id))
    else {
        return;
    };
    let Some(feat) = FEATURES.iter().find(|x| x.id == id) else {
        return;
    };
    let pressed = crate::shell::spotlight::light(
        f,
        win,
        None,
        None,
        &format!("This project uses {}", feat.name.to_lowercase()),
        &format!(
            "{} is turned off, so its tools are hidden. Everything in the project is still here. Turn it on to edit it?",
            feat.name
        ),
        None,
        &[
            ("features/offer-on", "Turn it on", Kind::Primary),
            ("features/offer-no", "Not now", Kind::Ghost),
        ],
    );
    match pressed {
        Some(0) => {
            set(&mut s.settings, id, true);
            s.features.asked.push((path, id));
        }
        Some(_) => {
            s.features.asked.push((path, id));
            s.project.note = "File › Settings… › Features turns it on whenever you like.".into();
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_install_starts_with_the_extras_off_and_the_setup_to_show() {
        let st = Settings::fresh_install();
        assert!(st.setup_pending);
        for x in FEATURES {
            assert!(!on(&st, x.id), "{} is off", x.id);
        }
        assert!(!tool_on(&st, Tool::Lines));
        assert!(tool_on(&st, Tool::Brush));
        assert!(hides_item(&st, "New vector layer"));
        assert!(hidden_help(&st).contains(&"tool.select-line"));
    }

    #[test]
    fn an_update_keeps_everything_on() {
        // (settings kept by a version before the setup: no list of extras turned off)
        let st = Settings::parse(r#"{"tourOffered":true,"theme":"dark"}"#);
        assert!(!st.setup_pending);
        for x in FEATURES {
            assert!(on(&st, x.id), "{} stays on", x.id);
        }
        assert!(tool_on(&st, Tool::Lines));
        assert!(hidden_help(&st).is_empty());
        // and what's kept comes back as it was
        let mut st = Settings::default();
        set(&mut st, LINES, false);
        let back = Settings::parse(&st.to_json());
        assert!(!on(&back, LINES));
        assert!(on(&back, TONE));
    }

    #[test]
    fn turning_one_on_and_off() {
        let mut st = Settings::fresh_install();
        set(&mut st, LINES, true);
        assert!(on(&st, LINES));
        assert!(!hides_item(&st, "New vector layer"));
        set(&mut st, LINES, false);
        set(&mut st, LINES, false);
        assert_eq!(st.features_off.iter().filter(|x| *x == LINES).count(), 1);
        everything(&mut st);
        assert!(FEATURES.iter().all(|x| on(&st, x.id)));
        basics(&mut st);
        assert!(FEATURES.iter().all(|x| !on(&st, x.id)));
    }

    #[test]
    fn menus_lose_the_hidden_items_and_their_spare_separators() {
        let st = Settings::fresh_install();
        let it = |n: &str| (n.to_string(), String::new());
        let items = vec![
            it("Rename…"),
            it("-"),
            it("New vector layer"),
            it(crate::shell::panel::TONE_NEW),
            it("-"),
            it("Delete layer"),
            it("-"),
            it(crate::shell::engine::scan_lines::OPEN),
        ];
        let out: Vec<String> = filter_items(&st, items).into_iter().map(|x| x.0).collect();
        assert_eq!(out, vec!["Rename…", "-", "Delete layer"]);
    }

    #[test]
    fn every_help_id_named_is_an_entry() {
        let cat = crate::shell::help::catalogue();
        for x in FEATURES {
            for id in x.help {
                assert!(cat.get(id).is_some(), "{id} is a help entry");
            }
        }
    }
}
