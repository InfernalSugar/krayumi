//! Quick find, the command palette (S19-T11): Ctrl+Space (Settings › Keyboard shortcuts can
//! change it) slides a search pill down from the top of the window; what's typed grows a list
//! under it, five rows at a time (it scrolls), over everything the app has: the brushes, the
//! lessons, the recent projects, the tools, every shortcut action,
//! the File, View and Help menus, the canvas's, the selection's and the layer's menus, the
//! timeline's layer menu, the adjustments and filters, the settings pages, the workspaces
//! and Help's entries). Type a few letters ("gaus"), pick with the arrows, Enter runs it,
//! Alt+Enter opens its Help instead.
//!
//! Menu items are run through their own menus ([`Frame::pick`]): the menu's own code carries
//! them out, as for a click, so the palette never does anything a menu wouldn't. Shortcut
//! actions are pressed as their keys (as the quick ring's are).

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::kit::subtle;
use crate::state::{Action, State, Tool};

/// The shortcut action that opens it.
pub const KEY: &str = "command-palette";
/// The pop-up's name, and its search field's.
pub const NAME: &str = "palette";
const FIELD: &str = "palette/search";
/// How many rows show at once (the list scrolls, with the arrows or the wheel).
pub const ROWS: usize = 5;
/// The pill: its width open, its height; a row's height under it.
const PILL_W: f32 = 560.0;
const PILL_H: f32 = 52.0;
/// How long the pill takes to come down (and go back up), and the list to grow.
const OPEN_MS: f32 = 420.0;
const CLOSE_MS: f32 = 200.0;
const GROW_MS: f32 = 260.0;

/// The palette's own state (in [`State::command_palette`]).
#[derive(Debug, Clone, Default)]
pub struct PaletteUi {
    pub open: bool,
    pub query: String,
    /// the row picked (of what the search found)
    pub at: usize,
    /// the first row showing
    pub top: usize,
    /// what the last run said (a command that can't run now: why)
    pub note: Option<String>,
    /// a menu item picked through its menu: passes left for the menu to take it (its menu
    /// isn't shown, say the panel's hidden: then it's forgotten, and the note says why)
    waiting: Option<(u8, String)>,
    /// when it opened (the pill slides down from then), and when it was put away (it goes
    /// back up)
    opened: Option<Instant>,
    closed: Option<Instant>,
    /// the list's height easing: from, to, since when
    grow: (f32, f32, Option<Instant>),
    /// the on-screen keyboard is up (its button in the pill)
    pub keyboard: bool,
    /// a stroke across the keyboard's letters, while the pen is down (a word swiped)
    trace: Vec<(f32, f32)>,
}

/// How a command runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    /// a shortcut action, pressed as its key
    Key(&'static str),
    /// an item of the menu (by name), picked through it
    Menu(&'static str, String),
    /// the layer menu's item, for the active layer
    Layer(String),
    /// the timeline's layer menu's item, for the active layer
    Timeline(String),
    /// an engine action
    Act(String),
    Tool(Tool),
    /// Settings, on its page
    Settings(usize),
    /// a workspace (its id)
    Workspace(String),
    /// Help, on the entry
    Help(String),
    /// a brush (its id), picked, with the Brush tool
    Brush(String),
    /// a lesson (its id), opened in Drills and lessons
    Lesson(String),
    /// a recent project (its file), opened
    Project(String),
}

impl Command {
    /// What kind of thing it is, as the list's chip says it.
    pub fn kind(&self) -> &'static str {
        match &self.run {
            Run::Tool(_) => "Tool",
            Run::Brush(_) => "Brush",
            Run::Lesson(_) => "Lesson",
            Run::Project(_) => "Project",
            Run::Settings(_) => "Setting",
            Run::Workspace(_) => "Workspace",
            Run::Help(_) => "Feature",
            Run::Layer(_) | Run::Timeline(_) => "Layer",
            Run::Act(_) if self.id.starts_with("filter:") => "Filter",
            Run::Act(_) => "Adjustment",
            Run::Key(_) => "Action",
            Run::Menu(..) => "Menu",
        }
    }
}

/// One thing the palette offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    /// as Help's `where` keys name it ("file:Save", "key:undo", "filter:gaussian")
    pub id: String,
    pub label: String,
    /// where it lives ("Tools", "File menu", "Filters › Blur", …)
    pub group: String,
    /// its key, as the person set it ("" if none)
    pub keys: String,
    pub run: Run,
    /// why it can't run now (it's still listed, so it can be found)
    pub off: Option<&'static str>,
    /// other words it's found by
    pub words: String,
}

fn cmd(id: String, label: &str, group: &str, keys: &str, run: Run) -> Command {
    Command {
        id,
        label: label.to_string(),
        group: group.to_string(),
        keys: keys.to_string(),
        run,
        off: None,
        words: String::new(),
    }
}

/// Everything the palette offers now, in its usual order (the same label once: the first).
pub fn commands(s: &State) -> Vec<Command> {
    use crate::shell::engine::adjust::{FILTER_GROUPS, FILTERS, KINDS, LAYER_KINDS, OPEN};
    use crate::shell::{canvas, dialogs, header, help, shortcuts, tools};
    let mut out: Vec<Command> = Vec::new();
    // the shortcut actions (the keys as set)
    for a in shortcuts::ACTIONS {
        if a.id == KEY {
            continue;
        }
        let k = shortcuts::key_of(&s.settings.keys, a.id);
        out.push(cmd(
            format!("key:{}", a.id),
            a.label,
            a.group,
            k,
            Run::Key(a.id),
        ));
    }
    for t in tools::ALL_TOOLS {
        let (name, key, _) = tools::tool_info(t);
        let mut c = cmd(format!("tool:{name}"), name, "Tools", key, Run::Tool(t));
        c.words = "tool".into();
        out.push(c);
    }
    let menu = |out: &mut Vec<Command>, kind: &str, group: &str, name, items: &[(&str, &str)]| {
        for (item, key) in items {
            // (Suggest a feature is the subscribers' only)
            if item.is_empty() || (*item == header::SUGGEST && !crate::looks::subscriber()) {
                continue;
            }
            out.push(cmd(
                format!("{kind}:{item}"),
                item,
                group,
                key,
                Run::Menu(name, item.to_string()),
            ));
        }
    };
    menu(
        &mut out,
        "file",
        "File menu",
        header::FILE_MENU,
        header::FILE_ITEMS,
    );
    menu(
        &mut out,
        "view",
        "View menu",
        header::VIEW_MENU,
        header::VIEW_ITEMS,
    );
    menu(
        &mut out,
        "help",
        "Help menu",
        header::HELP_MENU,
        header::HELP_ITEMS,
    );
    // the adjustments and filters (the layer's pixels; an adjustment layer can't be)
    for (i, k) in KINDS.iter().enumerate().take(LAYER_KINDS) {
        let mut c = cmd(
            format!("adjust:{k}"),
            &format!("Adjust: {k}"),
            "Adjustments (Ctrl+U)",
            "",
            Run::Act(format!("{OPEN}: {k}")),
        );
        c.words = "adjustment".into();
        if i == 0 {
            c.words.push_str(" hue saturation brightness contrast");
        }
        out.push(c);
    }
    let mut at = 0;
    for (g, n) in FILTER_GROUPS {
        for (fid, name) in &FILTERS[at..at + n] {
            let mut c = cmd(
                format!("filter:{fid}"),
                name,
                &format!("Filters › {g}"),
                "",
                Run::Act(format!("{OPEN}: {fid}")),
            );
            c.words = "filter".into();
            out.push(c);
        }
        at += n;
    }
    out.push(cmd(
        "act:New adjustment layer".into(),
        crate::shell::engine::adjust::NEW_LAYER,
        "Layers",
        "",
        Run::Act(crate::shell::engine::adjust::NEW_LAYER.into()),
    ));
    // the layer's menu, as it is for the active layer
    for (item, key) in crate::shell::panel::layer_menu_items(s) {
        let label = item.trim_end_matches('…').trim_end_matches(':');
        let mut c = cmd(
            format!("layer:{item}"),
            &format!("Layer: {label}"),
            "Layer menu",
            &key,
            Run::Layer(item.clone()),
        );
        c.words = item;
        out.push(c);
    }
    // the timeline's layer menu
    for item in crate::shell::strips::layer_menu_items(s) {
        out.push(cmd(
            format!("timeline:{item}"),
            &item,
            "Timeline › layer menu",
            "",
            Run::Timeline(item.clone()),
        ));
    }
    // the canvas's menu (its submenus' choices each)
    let review = s.workspace == crate::state::Workspace::Review;
    let canvas_off = review.then_some("Not in the Review workspace");
    let canvas_item = |out: &mut Vec<Command>, item: &str, label: &str| {
        let mut c = cmd(
            format!("canvas:{item}"),
            label,
            "Canvas menu",
            "",
            Run::Menu(canvas::MENU, item.to_string()),
        );
        c.off = canvas_off;
        out.push(c);
    };
    for item in help::CANVAS_ITEMS {
        match *item {
            "Symmetry" => {
                use crate::shell::engine::tools::Sym;
                for x in [Sym::Off, Sym::Vertical, Sym::Horizontal, Sym::Both] {
                    canvas_item(
                        &mut out,
                        &format!("Symmetry › {}", x.name()),
                        &format!("Symmetry: {}", x.name()),
                    );
                }
                for n in canvas::RADIAL_COPIES {
                    canvas_item(
                        &mut out,
                        &format!("Symmetry › Radial ×{n}"),
                        &format!("Symmetry: radial ×{n}"),
                    );
                }
            }
            "Rotate view" => {
                for (r, _) in canvas::ROTATIONS {
                    canvas_item(
                        &mut out,
                        &format!("Rotate view › {r}"),
                        &format!("Rotate view {r}"),
                    );
                }
            }
            "Notan view" => {
                for n in ["Off", "2 tones", "3 tones"] {
                    canvas_item(
                        &mut out,
                        &format!("Notan view › {n}"),
                        &format!("Notan view: {n}"),
                    );
                }
            }
            "Load selection" => {}
            x if x == canvas::COLOUR_BLIND => {
                for v in colour::vision::Vision::ALL {
                    canvas_item(
                        &mut out,
                        &format!("{x} › {}", v.label()),
                        &format!("{x}: {}", v.label()),
                    );
                }
            }
            x if x == crate::shell::engine::files::TILE_PREVIEW => {
                canvas_item(&mut out, x, x);
                if let Some(c) = out.last_mut()
                    && c.off.is_none()
                    && !s.tooling.guides.wrap
                {
                    c.off = Some("Turn on Wrap around first (canvas menu)");
                }
            }
            x => canvas_item(&mut out, x, x),
        }
    }
    // the selection's menu
    let none = s.tooling.outline.is_empty();
    for item in help::SELECTION_ITEMS {
        let mut c = cmd(
            format!("selection:{item}"),
            item,
            "Selection menu",
            "",
            Run::Menu(
                crate::shell::engine::tools::overlay::SELECTION_MENU,
                item.to_string(),
            ),
        );
        c.words = "selection".into();
        c.off = none.then_some("Needs a selection");
        out.push(c);
    }
    for (i, sec) in dialogs::SECTIONS.iter().enumerate() {
        let mut c = cmd(
            format!("settings:{sec}"),
            &format!("Settings: {sec}"),
            "Settings",
            "",
            Run::Settings(i),
        );
        c.words = "preferences options".into();
        out.push(c);
    }
    for w in &s.settings.workspaces {
        out.push(cmd(
            format!("workspace:{}", w.name),
            &format!("Workspace: {}", w.name),
            "Workspaces",
            "",
            Run::Workspace(w.id.clone()),
        ));
    }
    // the same label once (the first: a shortcut's, which says its key)
    let mut seen = std::collections::HashSet::new();
    out.retain(|c| seen.insert(c.label.to_lowercase()));
    // the brushes (a brush named as a tool is still a brush: kept), the lessons, the
    // recent projects
    let cats: std::collections::HashMap<&str, &str> = crate::shell::engine::brushes::categories()
        .iter()
        .copied()
        .collect();
    for b in crate::shell::engine::brushes::brushes() {
        let cat = cats.get(b.category).copied().unwrap_or("Brushes");
        let group = if b.author.is_empty() {
            cat.to_string()
        } else {
            format!("{cat} · {}", b.author)
        };
        let mut c = cmd(
            format!("brush:{}", b.id),
            b.name,
            &group,
            "",
            Run::Brush(b.id.to_string()),
        );
        c.words = "brush".into();
        out.push(c);
    }
    for l in drills::lessons::lessons() {
        let mut c = cmd(
            format!("lesson:{}", l.id),
            &l.title,
            "Learn › lessons",
            "",
            Run::Lesson(l.id.clone()),
        );
        c.words = format!("lesson learn {}", l.skill);
        out.push(c);
    }
    if let Some(d) = &s.home.data {
        for p in d.recent.iter().filter(|p| p.found).take(20) {
            let mut c = cmd(
                format!("project:{}", p.path.display()),
                &p.name,
                "Recent projects",
                "",
                Run::Project(p.path.to_string_lossy().into_owned()),
            );
            c.words = "project open recent file".into();
            out.push(c);
        }
    }
    // Help's entries last (their titles may say what a command says: both are kept)
    for f in &help::catalogue().features {
        let mut c = cmd(
            format!("helpentry:{}", f.id),
            &f.title,
            "Help",
            "",
            Run::Help(f.id.clone()),
        );
        c.words = f.keywords.join(" ");
        out.push(c);
    }
    out
}

/// How well `q` finds `c` (None: not at all). Each word of `q` must be in the label (best at
/// a word's start, then anywhere, then as letters in order), or in its other words.
pub fn score(c: &Command, q: &str) -> Option<i32> {
    let label = c.label.to_lowercase();
    let more = format!("{} {}", c.group, c.words).to_lowercase();
    let mut total = 0;
    // (an old name finds what it's called now, #1146)
    for w in crate::shell::help::standard_names(q).split_whitespace() {
        total += if let Some(i) = label.find(w) {
            let at_start = i == 0
                || !label[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            if i == 0 {
                120
            } else if at_start {
                100
            } else {
                60
            }
        } else if let Some(gaps) = in_order(&label, w) {
            (40 - gaps as i32).max(5)
        } else if more.split_whitespace().any(|m| m.starts_with(w)) {
            30
        } else {
            return None;
        };
    }
    // (shorter labels: closer to what was typed)
    total -= (label.chars().count() as i32) / 8;
    if matches!(c.run, Run::Help(_)) {
        total -= 50;
    }
    if c.off.is_some() {
        total -= 60;
    }
    Some(total)
}

/// Whether the letters of `w` are in `s` in order: how many letters lie between them.
fn in_order(s: &str, w: &str) -> Option<usize> {
    let mut gaps = 0;
    let mut it = s.chars();
    let mut first = true;
    for ch in w.chars() {
        let mut skipped = 0;
        loop {
            let c = it.next()?;
            if c == ch {
                break;
            }
            skipped += 1;
        }
        if !first {
            gaps += skipped;
        }
        first = false;
    }
    Some(gaps)
}

/// Milliseconds since 1970.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What the search finds, best first: nothing typed, the last used first (then the rest).
pub fn found(s: &State, q: &str) -> Vec<Command> {
    let used = &s.settings.palette_used;
    let mut all = commands(s);
    if q.trim().is_empty() {
        all.retain(|c| !matches!(c.run, Run::Help(_)));
        // (stable: the usual order after the used ones)
        all.sort_by_key(|c| std::cmp::Reverse(used.get(&c.id).copied().unwrap_or(0)));
        return all;
    }
    let t = now();
    let mut scored: Vec<(i32, Command)> = all
        .into_iter()
        .filter_map(|c| {
            let mut sc = score(&c, q)?;
            // (used lately: a little higher)
            if let Some(when) = used.get(&c.id) {
                sc += if t.saturating_sub(*when) < 7 * 86_400_000 {
                    15
                } else {
                    5
                };
            }
            Some((sc, c))
        })
        .collect();
    scored.sort_by_key(|(sc, _)| std::cmp::Reverse(*sc));
    scored.into_iter().map(|(_, c)| c).collect()
}

/// When it was last used (ms since 1970), as words ("used 5 min ago").
pub fn last_used(when: u64, now: u64) -> String {
    let d = now.saturating_sub(when) / 1000;
    match d {
        0..60 => "used just now".into(),
        60..3600 => format!("used {} min ago", d / 60),
        3600..86_400 => format!("used {} h ago", d / 3600),
        86_400..172_800 => "used yesterday".into(),
        _ => format!("used {} days ago", d / 86_400),
    }
}

/// Help's entry for a command: the entry whose `where` names it, else the best one for
/// its label.
pub fn help_for(c: &Command) -> Option<String> {
    if let Run::Help(id) = &c.run {
        return Some(id.clone());
    }
    // (a brush: the Brushes card's; a lesson: Drills and lessons'; a project: the start
    // page's)
    let about = match &c.run {
        Run::Brush(_) => Some("window:Brushes"),
        Run::Lesson(_) => Some(crate::shell::engine::drills::OPEN),
        Run::Project(_) => Some("file:Open…"),
        _ => None,
    };
    if let Some(key) = about {
        let cat = crate::shell::help::catalogue();
        if let Some(f) = cat.covering(key).next() {
            return Some(f.id.clone());
        }
        let word = match &c.run {
            Run::Brush(_) => "brushes",
            Run::Lesson(_) => "lessons",
            _ => "projects",
        };
        return crate::shell::help_ui::search(word)
            .first()
            .map(|f| f.id.clone());
    }
    let cat = crate::shell::help::catalogue();
    // (a filter or an adjustment: the Adjust panel's; a submenu's choice: its item's)
    let key = if c.id.starts_with("filter:") || c.id.starts_with("adjust:") {
        "window:Adjustments".to_string()
    } else if let Some((item, _)) = c.id.split_once(" › ") {
        item.to_string()
    } else {
        c.id.clone()
    };
    if let Some(f) = cat.covering(&key).next() {
        return Some(f.id.clone());
    }
    crate::shell::help_ui::search(&c.label)
        .first()
        .map(|f| f.id.clone())
}

/// Opens it (Ctrl+Space: closes it when open).
pub fn toggle(s: &mut State) {
    if s.command_palette.open {
        put_away(s);
    } else {
        s.command_palette = PaletteUi {
            open: true,
            opened: Some(Instant::now()),
            ..Default::default()
        };
    }
}

/// Closes it: the pill goes back up.
pub fn put_away(s: &mut State) {
    let p = &mut s.command_palette;
    if p.open {
        p.open = false;
        p.closed = Some(Instant::now());
    }
}

/// Runs `c` (closing the palette); a command that can't run now says why instead.
pub fn run(f: &mut Frame, s: &mut State, c: &Command) {
    if let Some(why) = c.off {
        s.command_palette.note = Some(format!("{}: {why}.", c.label));
        return;
    }
    put_away(s);
    f.unfocus();
    s.settings.palette_used.insert(c.id.clone(), now());
    // (the oldest forgotten past 200)
    if s.settings.palette_used.len() > 200 {
        let oldest = s
            .settings
            .palette_used
            .iter()
            .min_by_key(|(_, t)| **t)
            .map(|(k, _)| k.clone());
        if let Some(k) = oldest {
            s.settings.palette_used.remove(&k);
        }
    }
    match &c.run {
        Run::Key(k) => s.key_taps.push(k),
        Run::Menu(name, item) => {
            f.pick(name, item);
            s.command_palette.waiting = Some((3, c.label.clone()));
            f.again_at(Instant::now());
        }
        Run::Layer(item) => {
            // (run for the active layer straight away, as its menu would: that menu is
            // only on screen in the Layers card, so picking it there could find nothing)
            let at = s.active_layer;
            crate::shell::panel::layer_menu_picked(f, s, crate::shell::panel::LAYER_MENU, at, item);
        }
        Run::Timeline(item) => {
            let at = s.active_layer;
            crate::shell::strips::layer_option_picked(s, at, item);
        }
        Run::Act(a) => s.actions.push(Action::Other(a.clone())),
        Run::Tool(t) => s.tool = *t,
        Run::Settings(i) => {
            s.dialogs.settings.open = true;
            s.dialogs.settings.section = *i;
        }
        Run::Workspace(w) => crate::shell::workspaces::switch(s, w),
        Run::Help(h) => s.help.show(Some(h)),
        Run::Brush(b) => {
            // (the Brush tool first: picked with the eraser in hand, it would be the
            // eraser's brush)
            s.tool = Tool::Brush;
            crate::shell::engine::brushes::pick(s, b);
        }
        Run::Lesson(l) => s.actions.push(Action::Other(format!(
            "{}{l}",
            crate::shell::engine::drills::LESSON
        ))),
        Run::Project(path) => s.actions.push(Action::File(format!(
            "{}{path}",
            crate::shell::engine::files::OPEN_RECENT
        ))),
    }
}

/// Its keys, before anything else takes them: Ctrl+Space (as set) opens it; while it's open
/// the arrows pick, Enter runs, Alt+Enter opens Help, Escape closes.
pub fn keys(f: &mut Frame, s: &mut State) {
    if f.take_key("space", true) {
        toggle(s);
        if s.command_palette.open {
            f.focus(FIELD, 0);
        } else {
            f.unfocus();
        }
        f.again_at(Instant::now());
    }
    if !s.command_palette.open {
        return;
    }
    let n = found(s, &s.command_palette.query.clone()).len();
    let p = &mut s.command_palette;
    if f.take_key("Down", false) {
        p.at = (p.at + 1).min(n.saturating_sub(1));
    }
    if f.take_key("Up", false) {
        p.at = p.at.saturating_sub(1);
    }
    if f.take_key("Page_Down", false) {
        p.at = (p.at + ROWS).min(n.saturating_sub(1));
    }
    if f.take_key("Page_Up", false) {
        p.at = p.at.saturating_sub(ROWS);
    }
    let help = f.take_alt_key("Return") || f.take_alt_key("KP_Enter");
    let enter = !help && (f.take_key("Return", false) || f.take_key("KP_Enter", false));
    // (nothing typed: no list shows, so Enter runs nothing)
    let typed = !s.command_palette.query.trim().is_empty();
    let (help, enter) = (help && typed, enter && typed);
    // (Escape leaving its search field counts too: the toolkit takes that Escape to let
    // go of the field, and Quick find, whose field is always in use, goes with it)
    if f.take_key("Escape", false) || f.escaped() {
        put_away(s);
        f.unfocus();
        return;
    }
    if help || enter {
        let list = found(s, &s.command_palette.query.clone());
        if let Some(c) = list.get(s.command_palette.at).cloned() {
            if help {
                put_away(s);
                f.unfocus();
                if let Some(h) = help_for(&c) {
                    s.help.show(Some(&h));
                } else {
                    s.help.show(None);
                }
            } else {
                run(f, s, &c);
            }
        }
    }
}

/// Eased: quick, then settling (`t` 0 → 1).
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Eased with a little overshoot (the pill's drop).
fn ease_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c = 1.4;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

/// Quick find: the pill at the top of the window and, once something's typed, the list
/// under it (five rows, scrolling). It slides down when it opens and back up when it closes
/// (Settings › Reduce motion: at once).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    // a menu item still not taken by its menu (not shown now): forgotten, and said
    if let Some((left, label)) = s.command_palette.waiting.take()
        && f.picking()
    {
        if left > 0 {
            s.command_palette.waiting = Some((left - 1, label));
            f.again_at(Instant::now());
        } else {
            f.forget_pick();
            f.close();
            s.project.note = format!("{label} couldn't run: its menu isn't showing.");
        }
    }
    let still = s.settings.reduce_motion;
    let now_i = Instant::now();
    let t = f.theme();
    let w = PILL_W.min(win.w - 32.0);
    let cx = win.x + win.w / 2.0;
    let top = win.y + 18.0;
    if !s.command_palette.open {
        // (put away a moment ago: it goes back up, out of the pointer's reach)
        if let Some(at) = s.command_palette.closed
            && !still
        {
            let k = now_i.duration_since(at).as_secs_f32() * 1000.0 / CLOSE_MS;
            if k < 1.0 {
                let e = ease_out(k);
                let pw = w - (w - 150.0) * e;
                let r = Rect::new(cx - pw / 2.0, top - (PILL_H + 30.0) * e, pw, PILL_H);
                f.overlay(|f| {
                    let start = f.here();
                    pill_back(f, r);
                    f.fade_from(start, 1.0 - e);
                });
                f.again_at(now_i + std::time::Duration::from_millis(16));
                return;
            }
        }
        s.command_palette.closed = None;
        return;
    }
    let query = s.command_palette.query.clone();
    let typed = !query.trim().is_empty();
    let list = if typed { found(s, &query) } else { Vec::new() };
    let now_s = now();
    // the pill coming down and widening
    let opened = *s.command_palette.opened.get_or_insert(now_i);
    let k = if still {
        1.0
    } else {
        now_i.duration_since(opened).as_secs_f32() * 1000.0 / OPEN_MS
    };
    let drop = ease_back(k);
    let widen = ease_out(((k * OPEN_MS) - 80.0).max(0.0) / (OPEN_MS - 80.0));
    let pw = 150.0 + (w - 150.0) * widen;
    let pill = Rect::new(
        cx - pw / 2.0,
        top - (PILL_H + 30.0) * (1.0 - drop),
        pw,
        PILL_H,
    );
    // the list's height, eased to what it shows
    let foot_h = 34.0;
    let rows = list.len().min(ROWS);
    let want_h = match (typed, list.len()) {
        (false, _) => 0.0,
        (true, 0) => 52.0,
        (true, _) => rows as f32 * ROW_H + 12.0 + foot_h,
    };
    let p = &mut s.command_palette;
    if (p.grow.1 - want_h).abs() > 0.5 {
        let from = grow_now(p.grow, now_i, still);
        p.grow = (from, want_h, Some(now_i));
    }
    let list_h = grow_now(p.grow, now_i, still);
    let moving = k < 1.0
        || p.grow
            .2
            .is_some_and(|a| now_i.duration_since(a).as_secs_f32() * 1000.0 < GROW_MS);
    if moving && !still {
        f.again_at(now_i + std::time::Duration::from_millis(16));
    }
    p.at = p.at.min(list.len().saturating_sub(1));
    if p.at < p.top {
        p.top = p.at;
    } else if p.at >= p.top + ROWS {
        p.top = p.at + 1 - ROWS;
    }
    p.top = p.top.min(list.len().saturating_sub(ROWS));
    let lr = Rect::new(cx - w / 2.0, pill.bottom() + 10.0, w, list_h);
    // the on-screen keyboard, at the foot of the window
    let kb_on = s.command_palette.keyboard;
    let kb = keyboard_rect(win);
    // a click outside them puts it away (and goes on to what's there)
    let pt = f.pointer();
    if pt.pressed
        && !pill.contains(pt.x, pt.y)
        && !(list_h > 1.0 && lr.contains(pt.x, pt.y))
        && !(kb_on && kb.contains(pt.x, pt.y))
    {
        put_away(s);
        f.unfocus();
        return;
    }
    // the wheel over the list scrolls it, a row at a time
    if list_h > 1.0 && lr.contains(pt.x, pt.y) && pt.scroll != 0.0 {
        let p = &mut s.command_palette;
        let n = list.len().saturating_sub(ROWS);
        p.top = if pt.scroll > 0.0 {
            (p.top + 1).min(n)
        } else {
            p.top.saturating_sub(1)
        };
        p.at = p.at.clamp(p.top, p.top + ROWS - 1);
    }
    let mut q = query.clone();
    let (at, row_top) = (s.command_palette.at, s.command_palette.top);
    let mut clicked = None;
    let mut toggle_keyboard = false;
    let note = s.command_palette.note.clone();
    f.overlay(|f| {
        f.block(pill);
        if list_h > 1.0 {
            f.block(lr);
        }
        f.name_rect("window/Quick find", pill);
        // (it slides its own way)
        f.own_motion();
        // the pill: the magnifier, the field (bare: the pill is its box), Esc
        pill_back(f, pill);
        let start = f.here();
        f.icon(
            crate::shell::hub::icons::SEARCH,
            pill.x + 18.0,
            pill.y + (PILL_H - 18.0) / 2.0,
            18.0,
            subtle(),
        );
        let fw = (pill.w - 18.0 - 28.0 - 60.0 - 48.0).max(40.0);
        let fr = Rect::new(
            pill.x + 40.0,
            pill.y + (PILL_H - t.control_height) / 2.0,
            fw,
            t.control_height,
        );
        f.column_in(fr, 0.0, |f| {
            f.text_field_in(
                FIELD,
                &mut q,
                "Find a tool, brush, feature or setting",
                fw,
                -4.0,
                false,
            );
        });
        if !f.has_focus(FIELD) {
            f.focus(FIELD, q.len());
        }
        let el = f.lay_out("Esc", &Style::body(12.0, subtle()).weight(600), None);
        let er = Rect::new(
            pill.right() - 16.0 - el.width - 16.0,
            pill.y + (PILL_H - 24.0) / 2.0,
            el.width + 16.0,
            24.0,
        );
        f.put(
            Quad::rect(er.x, er.y, er.w, er.h, alpha(t.ink, 0.0))
                .radius(8.0)
                .border(1.0, t.line),
        );
        f.put_text(&el, er.x + 8.0, er.y + (24.0 - el.height) / 2.0);
        // the keyboard's button: an on-screen keyboard to tap or swipe with the pen
        let kr = Rect::new(
            er.x - 8.0 - 40.0,
            pill.y + (PILL_H - 40.0) / 2.0,
            40.0,
            40.0,
        );
        let kres = f.interact(id(KEYBOARD_BUTTON), kr);
        f.describe(KEYBOARD_BUTTON, Role::Button, "On-screen keyboard");
        if let Some(n) = f.node(id(KEYBOARD_BUTTON)) {
            n.toggled = Some(kb_on);
        }
        if kb_on {
            f.put(Quad::rect(kr.x, kr.y, kr.w, kr.h, t.ink).radius(12.0));
        } else if kres.hovered {
            f.put(Quad::rect(kr.x, kr.y, kr.w, kr.h, alpha(t.ink, 0.08)).radius(12.0));
        }
        f.icon(
            KEYBOARD_ICON,
            kr.x + 9.0,
            kr.y + 9.0,
            22.0,
            if kb_on { t.on_ink } else { subtle() },
        );
        if kres.hovered {
            f.tooltip(
                id(KEYBOARD_BUTTON),
                "On-screen keyboard: tap or swipe the letters",
                kr,
            );
        }
        if kres.clicked {
            toggle_keyboard = true;
        }
        // (while it's still narrow, its words fade in after it)
        if widen < 1.0 {
            f.fade_from(start, widen);
        }
        if list_h <= 1.0 {
            return;
        }
        // the list under it
        f.put(
            Quad::rect(
                lr.x,
                lr.y + 8.0,
                lr.w,
                lr.h,
                alpha([0.0, 0.0, 0.0, 1.0], 0.35),
            )
            .radius(22.0)
            .shadow(26.0),
        );
        f.put(
            Quad::rect(lr.x, lr.y, lr.w, lr.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let body = f.here();
        if list.is_empty() {
            crate::shell::kit::put_line(
                f,
                &format!(
                    "Nothing called “{}”. Try a tool, a brush or a setting.",
                    query.trim()
                ),
                lr.x + 20.0,
                lr.y + 16.0,
                14.0,
                subtle(),
                500,
                Some(lr.w - 40.0),
            );
        }
        for (k, c) in list.iter().enumerate().skip(row_top).take(ROWS) {
            let r = Rect::new(
                lr.x + 6.0,
                lr.y + 6.0 + (k - row_top) as f32 * ROW_H,
                lr.w - 12.0,
                ROW_H,
            );
            let rid = id(&format!("palette/row/{k}"));
            let hit = f.interact(rid, r);
            if let Some(n) = f.node(rid) {
                n.role = Role::ListItem;
                n.name = if c.keys.is_empty() {
                    format!("{}, {}, {}", c.label, c.kind(), c.group)
                } else {
                    format!("{}, {}, {}, {}", c.label, c.kind(), c.group, c.keys)
                };
                n.selected = Some(k == at);
                n.disabled = c.off.is_some();
            }
            if k == at || hit.hovered {
                f.put(
                    Quad::rect(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        alpha(t.ink, if k == at { 0.08 } else { 0.04 }),
                    )
                    .radius(14.0),
                );
            }
            // the kind, at the right; its key before it
            let kl = f.lay_out(
                &c.kind().to_uppercase(),
                &Style::body(10.5, subtle()).weight(700),
                None,
            );
            let mut right = r.right() - 12.0 - kl.width;
            f.put_text(&kl, right, r.y + (r.h - kl.height) / 2.0);
            if !c.keys.is_empty() {
                let l = f.lay_out(&c.keys, &Style::body(12.0, subtle()).weight(600), None);
                let kw = l.width + 16.0;
                right -= 10.0 + kw;
                let kr = Rect::new(right, r.y + (r.h - 24.0) / 2.0, kw, 24.0);
                f.put(
                    Quad::rect(kr.x, kr.y, kr.w, kr.h, alpha(t.ink, 0.0))
                        .radius(8.0)
                        .border(1.0, t.line),
                );
                f.put_text(&l, kr.x + 8.0, kr.y + (24.0 - l.height) / 2.0);
            }
            let room = (right - r.x - 24.0).max(40.0);
            let ink = if c.off.is_some() { subtle() } else { t.ink };
            crate::shell::kit::put_line(
                f,
                &c.label,
                r.x + 12.0,
                r.y + 6.0,
                14.0,
                ink,
                600,
                Some(room),
            );
            let used = s
                .settings
                .palette_used
                .get(&c.id)
                .map(|when| last_used(*when, now_s));
            let side = match (c.off, &used) {
                (Some(why), _) => why.to_string(),
                (None, Some(u)) => format!("{} · {u}", c.group),
                (None, None) => c.group.clone(),
            };
            crate::shell::kit::put_line(
                f,
                &side,
                r.x + 12.0,
                r.y + 26.0,
                12.0,
                subtle(),
                500,
                Some(room),
            );
            if hit.clicked {
                clicked = Some(k);
            }
        }
        if !list.is_empty() {
            // the foot: the keys, and how many
            let fy = lr.y + 6.0 + rows as f32 * ROW_H + 6.0;
            f.put(Quad::rect(lr.x, fy, lr.w, 1.0, t.line));
            let count = if list.len() == 1 {
                "1 result".to_string()
            } else {
                format!("{} results", list.len())
            };
            let foot = match &note {
                Some(n) => n.clone(),
                None => "↑↓ move · Enter opens · Alt+Enter: its Help · Esc closes".into(),
            };
            crate::shell::kit::put_line(
                f,
                &foot,
                lr.x + 18.0,
                fy + 9.0,
                12.0,
                if note.is_some() { t.coral } else { subtle() },
                500,
                Some(lr.w - 140.0),
            );
            let cl = f.lay_out(&count, &Style::body(12.0, subtle()).weight(500), None);
            f.put_text(&cl, lr.right() - 18.0 - cl.width, fy + 9.0);
            // (a scroll mark while there's more than shows)
            if list.len() > ROWS {
                let track = rows as f32 * ROW_H;
                let bar = (track * ROWS as f32 / list.len() as f32).max(18.0);
                let by = lr.y + 6.0 + (track - bar) * row_top as f32 / (list.len() - ROWS) as f32;
                f.put(Quad::rect(lr.right() - 5.0, by, 3.0, bar, alpha(t.ink, 0.18)).radius(1.5));
            }
            f.describe_area(
                "palette/found",
                Role::Generic,
                &format!("{count}: {}", list.get(at).map_or("", |c| c.label.as_str())),
                Rect::new(lr.x, fy, lr.w, foot_h),
            );
        }
        // (what doesn't fit while it grows is cut at its edge)
        f.clip_from(body, lr);
    });
    // the on-screen keyboard: taps type a key, a stroke across letters types a word
    if kb_on {
        let typed = keyboard(f, s, kb, &q);
        if let Some((nq, done)) = typed {
            if nq != q {
                q = nq;
                f.focus(FIELD, q.len());
            }
            if done {
                s.command_palette.keyboard = false;
            }
        }
    }
    if toggle_keyboard {
        let p = &mut s.command_palette;
        p.keyboard = !p.keyboard;
        p.trace.clear();
        if p.keyboard {
            crate::shell::tour::did(s, "palette:keyboard");
        }
    }
    let p = &mut s.command_palette;
    if q != p.query {
        p.query = q;
        p.at = 0;
        p.top = 0;
        p.note = None;
    }
    if let Some(k) = clicked
        && let Some(c) = list.get(k).cloned()
    {
        s.command_palette.at = k;
        run(f, s, &c);
    }
}

/// A row's height in the list.
const ROW_H: f32 = 48.0;

/// The keyboard's button in the pill, and its icon.
pub const KEYBOARD_BUTTON: &str = "palette/keyboard";
const KEYBOARD_ICON: &str = "M3 6h18v12H3z M7 10h.01 M11 10h.01 M15 10h.01 M7 14h10";

/// Where the on-screen keyboard goes: along the foot of the window, centred.
fn keyboard_rect(win: Rect) -> Rect {
    let w = 720.0f32.min(win.w - 32.0);
    let h = 300.0f32.min(win.h * 0.45);
    Rect::new(win.x + (win.w - w) / 2.0, win.bottom() - h - 20.0, w, h)
}

/// The on-screen keyboard in `kb`: each key tapped types it; a stroke across letters is
/// read as a word (one Quick find knows) and typed. The search as it is after, and whether
/// Done was pressed; none when nothing changed.
fn keyboard(f: &mut Frame, s: &mut State, kb: Rect, query: &str) -> Option<(String, bool)> {
    use crate::shell::vkeys::{self, Key};
    let t = f.theme();
    let area = Rect::new(kb.x + 20.0, kb.y + 48.0, kb.w - 40.0, kb.h - 68.0);
    let keys = vkeys::layout(area);
    let pt = f.pointer();
    let mut out: Option<(String, bool)> = None;
    // a stroke: from a press on a letter, while the pen's down
    let p = &mut s.command_palette;
    if pt.pressed && area.contains(pt.x, pt.y) {
        p.trace = vec![(pt.x, pt.y)];
    } else if pt.down && !p.trace.is_empty() {
        let last = *p.trace.last().unwrap_or(&(pt.x, pt.y));
        if (pt.x - last.0).hypot(pt.y - last.1) >= 2.0 {
            p.trace.push((pt.x, pt.y));
        }
        f.again_at(Instant::now());
    }
    let trail = vkeys::passed(&keys, &p.trace);
    let swiping = trail.chars().count() >= 2;
    let lifted = !pt.down && !p.trace.is_empty();
    let mut swiped = None;
    if lifted {
        if swiping {
            let names: Vec<String> = commands(s).into_iter().map(|c| c.label).collect();
            let words = vkeys::vocabulary(names.iter().map(String::as_str));
            swiped = Some(vkeys::swipe_word(&trail, &words));
        }
        s.command_palette.trace.clear();
    }
    let trace = s.command_palette.trace.clone();
    f.overlay(|f| {
        f.block(kb);
        f.name_rect("window/Quick find keyboard", kb);
        f.put(
            Quad::rect(
                kb.x,
                kb.y + 8.0,
                kb.w,
                kb.h,
                alpha([0.0, 0.0, 0.0, 1.0], 0.3),
            )
            .radius(24.0)
            .shadow(26.0),
        );
        f.put(
            Quad::rect(kb.x, kb.y, kb.w, kb.h, t.card)
                .radius(24.0)
                .border(1.0, t.line),
        );
        crate::shell::kit::put_line(
            f,
            "Tap the letters, or draw across a word's letters in one stroke",
            kb.x + 22.0,
            kb.y + 16.0,
            13.0,
            subtle(),
            500,
            Some(kb.w - 44.0),
        );
        // the keys under the stroke light up
        let under: Vec<Key> = trace
            .iter()
            .filter_map(|q| vkeys::key_at(&keys, q.0, q.1))
            .collect();
        for (k, r) in &keys {
            let name = format!("palette/key/{}", k.name());
            let res = f.interact(id(&name), *r);
            f.describe(&name, Role::Button, &k.label());
            let lit = under.contains(k) || (res.held && trace.len() <= 1);
            let bg = match (lit, k) {
                (true, _) => t.coral,
                (false, Key::Done) => t.ink,
                (false, _) if res.hovered => alpha(t.ink, 0.12),
                (false, _) => alpha(t.ink, 0.06),
            };
            f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(10.0));
            let fg = match (lit, k) {
                (true, _) => t.on_coral,
                (false, Key::Done) => t.on_ink,
                _ => t.ink,
            };
            let size = if matches!(k, Key::Letter(_)) {
                18.0
            } else {
                14.0
            };
            let l = f.lay_out(&k.label(), &Style::body(size, fg).weight(600), None);
            f.put_text(
                &l,
                r.x + (r.w - l.width) / 2.0,
                r.y + (r.h - l.height) / 2.0,
            );
            // a tap (not the end of a stroke across letters)
            if res.clicked && !swiping {
                out = Some(vkeys::press(query, *k));
            }
        }
        // the stroke, drawn as it goes
        for w in trace.windows(2) {
            let (a, b) = (w[0], w[1]);
            let n = ((b.0 - a.0).hypot(b.1 - a.1) / 3.0).ceil().max(1.0) as usize;
            for i in 0..n {
                let k = i as f32 / n as f32;
                let (x, y) = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
                f.put(Quad::rect(x - 3.0, y - 3.0, 6.0, 6.0, alpha(t.coral, 0.7)).radius(3.0));
            }
        }
    });
    match swiped {
        Some(Some(word)) => {
            crate::shell::tour::did(s, "palette:swiped");
            Some((vkeys::add_word(query, &word), false))
        }
        Some(None) => {
            s.command_palette.note =
                Some("No word fits that stroke: try again, or tap the letters.".into());
            out
        }
        None => out,
    }
}

/// The list's height now, of its easing (from, to, since).
fn grow_now(g: (f32, f32, Option<Instant>), now: Instant, still: bool) -> f32 {
    let (from, to, at) = g;
    match at {
        Some(a) if !still => {
            let k = now.duration_since(a).as_secs_f32() * 1000.0 / GROW_MS;
            from + (to - from) * ease_out(k)
        }
        _ => to,
    }
}

/// The pill's look: dark, round, a soft shadow.
fn pill_back(f: &mut Frame, r: Rect) {
    let t = f.theme();
    f.put(
        Quad::rect(r.x, r.y + 8.0, r.w, r.h, alpha([0.0, 0.0, 0.0, 1.0], 0.35))
            .radius(r.h / 2.0)
            .shadow(22.0),
    );
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, t.card)
            .radius(r.h / 2.0)
            .border(1.0, t.line),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(s: &State, q: &str) -> String {
        found(s, q)
            .first()
            .map(|c| c.label.clone())
            .unwrap_or_default()
    }

    #[test]
    fn gaus_finds_gaussian_blur_first() {
        let s = State::demo();
        let c = &found(&s, "gaus")[0];
        assert_eq!(c.label, "Gaussian blur");
        assert_eq!(c.run, Run::Act("Adjustments: gaussian".into()));
    }

    #[test]
    fn flip_lists_every_flip_action_with_its_key() {
        let s = State::demo();
        let list = found(&s, "flip");
        let labels: Vec<&str> = list.iter().map(|c| c.label.as_str()).collect();
        for want in ["Flip view", "Flip horizontally", "Flip vertically"] {
            assert!(labels.contains(&want), "{want} in {labels:?}");
        }
        // (every shortcut action whose name says flip, with its key)
        for a in crate::shell::shortcuts::ACTIONS {
            if a.label.to_lowercase().contains("flip") {
                let c = list.iter().find(|c| c.id == format!("key:{}", a.id));
                let c = c.unwrap_or_else(|| panic!("{} not found", a.id));
                assert_eq!(c.keys, a.key);
            }
        }
    }

    #[test]
    fn every_shortcut_action_can_be_found_by_its_name() {
        let s = State::demo();
        for a in crate::shell::shortcuts::ACTIONS {
            if a.id == KEY {
                continue;
            }
            let list = found(&s, a.label);
            // (its label may be another command's too, then that one's found: the same)
            assert!(
                list.iter()
                    .take(5)
                    .any(|c| c.id == format!("key:{}", a.id) || c.label == a.label),
                "{} ({}) not near the top: {:?}",
                a.id,
                a.label,
                list.iter().take(5).map(|c| &c.label).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn letters_in_order_and_other_words_find_things() {
        let s = State::demo();
        assert_eq!(top(&s, "gsn blur"), "Gaussian blur");
        assert!(
            found(&s, "preferences")
                .iter()
                .any(|c| c.label.starts_with("Settings"))
        );
        assert!(found(&s, "zzqqxx").is_empty());
    }

    #[test]
    fn what_was_used_last_comes_first_with_nothing_typed() {
        let mut s = State::demo();
        s.settings
            .palette_used
            .insert("filter:oil".into(), now() - 30_000);
        s.settings
            .palette_used
            .insert("file:Export…".into(), now() - 600_000);
        let list = found(&s, "");
        assert_eq!(list[0].id, "filter:oil");
        assert_eq!(list[1].id, "file:Export…");
        assert_eq!(last_used(now() - 600_000, now()), "used 10 min ago");
    }

    #[test]
    fn the_selection_menu_needs_a_selection() {
        let s = State::demo();
        let c = found(&s, "feather selection")
            .into_iter()
            .find(|c| c.id == "selection:Feather selection")
            .unwrap();
        assert_eq!(c.off, Some("Needs a selection"));
    }

    /// Quick find (12-19): brushes, lessons and the rest in the one search, each saying
    /// what kind of thing it is; picking a brush picks it with the Brush tool.
    #[test]
    fn quick_find_finds_brushes_and_lessons_and_says_what_they_are() {
        let mut s = State::demo();
        let b = crate::shell::engine::brushes::brushes()
            .iter()
            .find(|b| b.name.len() > 4)
            .expect("a bundled brush");
        let list = found(&s, b.name);
        let c = list
            .iter()
            .find(|c| c.id == format!("brush:{}", b.id))
            .unwrap_or_else(|| panic!("{} not found", b.name));
        assert_eq!(c.kind(), "Brush");
        assert!(list.iter().take(ROWS).any(|x| x.id == c.id), "near the top");
        let l = &drills::lessons::lessons()[0];
        let lc = found(&s, &l.title)
            .into_iter()
            .find(|c| c.id == format!("lesson:{}", l.id))
            .expect("the lesson");
        assert_eq!(lc.kind(), "Lesson");
        assert_eq!(
            top(&s, "gaus"),
            "Gaussian blur",
            "filters still first for their words"
        );
        // a brush picked: it's the brush, with the Brush tool
        s.tool = Tool::Eraser;
        s.command_palette.open = true;
        let mut ui = krayumi_ui::ui::Ui::new(1.0);
        let mut atlas = krayumi_gpu::NoAtlas;
        let c = c.clone();
        ui.pass(&mut atlas, 800.0, 600.0, |f| run(f, &mut s, &c));
        assert_eq!(s.tool, Tool::Brush);
        assert_eq!(s.paint_brush(), b.id);
        assert!(!s.command_palette.open, "it closes");
    }

    #[test]
    fn every_command_has_help() {
        let s = State::demo();
        let none: Vec<String> = commands(&s)
            .iter()
            .filter(|c| help_for(c).is_none())
            .map(|c| c.id.clone())
            .collect();
        assert!(none.is_empty(), "no Help for {none:?}");
    }
}
