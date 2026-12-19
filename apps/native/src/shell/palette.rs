//! The command palette (S19-T11): Ctrl+Space (Settings › Keyboard shortcuts can change it)
//! opens a search box over everything the app can do (the tools, every shortcut action,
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
const W: f32 = 600.0;
const ROW: f32 = 44.0;
/// How many rows show at once (the list scrolls with the arrows).
pub const ROWS: usize = 9;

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
    /// its pop-up was opened (closed since by a click outside: the palette closes)
    shown: bool,
    /// a menu item picked through its menu: passes left for the menu to take it (its menu
    /// isn't shown, say the panel's hidden: then it's forgotten, and the note says why)
    waiting: Option<(u8, String)>,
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
            "Adjust (Ctrl+U)",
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
    for w in q.to_lowercase().split_whitespace() {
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
        s.command_palette.open = false;
    } else {
        s.command_palette = PaletteUi {
            open: true,
            ..Default::default()
        };
    }
}

/// Runs `c` (closing the palette); a command that can't run now says why instead.
pub fn run(f: &mut Frame, s: &mut State, c: &Command) {
    if let Some(why) = c.off {
        s.command_palette.note = Some(format!("{}: {why}.", c.label));
        return;
    }
    s.command_palette.open = false;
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
            crate::shell::panel::pick_layer_item(f, s, item);
            s.command_palette.waiting = Some((3, c.label.clone()));
            f.again_at(Instant::now());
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
    if f.take_key("Escape", false) {
        p.open = false;
        f.unfocus();
        return;
    }
    if help || enter {
        let list = found(s, &s.command_palette.query.clone());
        if let Some(c) = list.get(s.command_palette.at).cloned() {
            if help {
                s.command_palette.open = false;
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

/// The pop-up, at the top of the window.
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
    if !s.command_palette.open {
        if f.is_open(NAME) {
            f.close();
        }
        s.command_palette.shown = false;
        return;
    }
    if !f.is_open(NAME) {
        if s.command_palette.shown {
            // (closed by a click outside it)
            s.command_palette.open = false;
            s.command_palette.shown = false;
            f.unfocus();
            return;
        }
        f.open(NAME, 0.0, 0.0);
        s.command_palette.shown = true;
    }
    let t = f.theme();
    let list = found(s, &s.command_palette.query);
    let now_s = now();
    let shown = list.len().min(ROWS);
    // (the pop-up's column puts its gap between the field, the rows, the note and the foot)
    let g = t.gap * 1.5;
    let note_h = if s.command_palette.note.is_some() {
        22.0 + g
    } else {
        0.0
    };
    let h = 16.0 * 2.0 + t.control_height + g + (shown.max(1) as f32) * ROW + note_h + g + 18.0;
    let w = W.min(win.w - 32.0);
    let rect = Rect::new(
        win.x + (win.w - w) / 2.0,
        win.y + (win.h * 0.12).min(110.0),
        w,
        h,
    );
    let p = &mut s.command_palette;
    p.at = p.at.min(list.len().saturating_sub(1));
    if p.at < p.top {
        p.top = p.at;
    } else if p.at >= p.top + ROWS {
        p.top = p.at + 1 - ROWS;
    }
    p.top = p.top.min(list.len().saturating_sub(ROWS));
    let mut query = p.query.clone();
    let (at, top) = (p.at, p.top);
    let mut clicked = None;
    let note = p.note.clone();
    f.popup_at(NAME, rect, 22.0, 16.0, 1.0, |f| {
        let res = f.text_field(
            FIELD,
            &mut query,
            "Type an action: blur, flip, new layer…",
            w - 32.0,
        );
        if !f.has_focus(FIELD) && !res.clicked {
            f.focus(FIELD, query.len());
        }
        let rows = f.alloc(0.0, (shown.max(1) as f32) * ROW);
        if list.is_empty() {
            let r = rows;
            crate::shell::kit::put_line(
                f,
                "Nothing found. Try another word, or Help (F1).",
                r.x + 12.0,
                r.y + 13.0,
                14.0,
                subtle(),
                500,
                None,
            );
        }
        for (k, c) in list.iter().enumerate().skip(top).take(ROWS) {
            let r = Rect::new(rows.x, rows.y + (k - top) as f32 * ROW, rows.w, ROW - 2.0);
            let rid = id(&format!("palette/row/{k}"));
            let hit = f.interact(rid, r);
            if let Some(n) = f.node(rid) {
                n.role = Role::ListItem;
                n.name = if c.keys.is_empty() {
                    format!("{}, {}", c.label, c.group)
                } else {
                    format!("{}, {}, {}", c.label, c.group, c.keys)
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
                    .radius(12.0),
                );
            }
            let ink = if c.off.is_some() { subtle() } else { t.ink };
            let right = if c.keys.is_empty() {
                0.0
            } else {
                let l = f.lay_out(&c.keys, &Style::body(12.0, t.ink).weight(600), None);
                let kw = l.width + 16.0;
                let kr = Rect::new(r.right() - 10.0 - kw, r.y + (r.h - 22.0) / 2.0, kw, 22.0);
                f.put(Quad::rect(kr.x, kr.y, kr.w, kr.h, crate::shell::kit::well()).radius(7.0));
                f.put_text(&l, kr.x + 8.0, kr.y + (kr.h - l.height) / 2.0);
                kw + 16.0
            };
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
            let sl = f.lay_out(&side, &Style::body(12.0, subtle()).weight(500), Some(200.0));
            let sw = sl.width;
            f.put_text(
                &sl,
                r.right() - right - 10.0 - sw,
                r.y + (r.h - sl.height) / 2.0,
            );
            crate::shell::kit::put_line(
                f,
                &c.label,
                r.x + 12.0,
                r.y + 11.0,
                14.0,
                ink,
                600,
                Some((r.w - right - sw - 34.0).max(40.0)),
            );
            if hit.clicked {
                clicked = Some(k);
            }
        }
        if let Some(n) = &note {
            let r = f.alloc(0.0, 22.0);
            crate::shell::kit::put_line(f, n, r.x + 12.0, r.y + 2.0, 13.0, t.coral, 600, None);
        }
        let r = f.alloc(0.0, 18.0);
        let count = match list.len() {
            0 => String::new(),
            1 => "1 found · ".into(),
            n => format!("{n} found · "),
        };
        let foot = format!("{count}↑↓ pick · Enter runs · Alt+Enter: its Help · Esc closes");
        crate::shell::kit::put_line(f, &foot, r.x + 12.0, r.y, 12.0, subtle(), 500, None);
        f.describe_area(
            "palette/found",
            Role::Generic,
            &format!("{count}{}", list.get(at).map_or("", |c| c.label.as_str())),
            r,
        );
    });
    let p = &mut s.command_palette;
    if query != p.query {
        p.query = query;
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
        assert_eq!(c.run, Run::Act("Adjust the layer: gaussian".into()));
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
