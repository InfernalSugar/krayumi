//! Workspaces (the current app's `workspaces.ts` and `WorkspaceDialog`): named layouts of
//! the one studio, each with the bars and panels it opens with, the side panel's tab and the
//! tools on its strip. The four the app comes with are its own (Draw, Animate, Colour,
//! Review); the person can change them (and put them back), and make their own, each based
//! on one of the four (its tools do as that one's do). Switching only rearranges the room:
//! what changes in the layout goes to the workspace in use, so each comes back as it was left.

use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use super::tools::{rail_tools, tool_id, tool_of};
use crate::settings::{MAX_WORKSPACES, WORKSPACE_BASES, WorkspaceDef};
use crate::state::{State, Workspace};

/// A workspace's base as the app's own.
pub fn base_of(def: &WorkspaceDef) -> Workspace {
    Workspace::parse(&def.base).unwrap_or(Workspace::Draw)
}

/// The workspace in use: Settings' (when it's based on the one showing), else the one the
/// app comes with for it (something set `s.workspace` itself).
fn wanted(s: &State) -> usize {
    let list = &s.settings.workspaces;
    if let Some(i) = list.iter().position(|w| w.id == s.settings.workspace)
        && base_of(&list[i]) == s.workspace
    {
        return i;
    }
    list.iter()
        .position(|w| w.id == s.workspace.name().to_lowercase())
        .unwrap_or(0)
}

/// Each pass: a workspace changed to brings its layout, tab and tools; the one left keeps
/// what changed while it was in use.
pub fn sync(s: &mut State) {
    if s.settings.workspaces.is_empty() {
        s.settings.workspaces = WorkspaceDef::built_in();
    }
    let i = wanted(s);
    let id = s.settings.workspaces[i].id.clone();
    s.settings.workspace = id.clone();
    if s.tools.ws_seen.as_deref() == Some(id.as_str()) {
        return;
    }
    // the one left: what changed in it
    if let Some(old) = s.tools.ws_seen.take()
        && let Some(o) = s.settings.workspaces.iter().position(|w| w.id == old)
    {
        keep(s, o);
    }
    load(s, i);
    s.tools.ws_seen = Some(id);
}

/// The room as it is now, into workspace `i`.
fn keep(s: &mut State, i: usize) {
    let base = base_of(&s.settings.workspaces[i]);
    let rail = s
        .tools
        .rail
        .clone()
        .unwrap_or_else(|| rail_tools(base).to_vec());
    let shown: Vec<_> = rail
        .into_iter()
        .filter(|t| !s.tools.hidden.contains(t))
        .collect();
    let layout = s.settings.layout.clone();
    let w = &mut s.settings.workspaces[i];
    w.layout = layout;
    w.tab = s.panel_tab[base.index()];
    w.tools = if shown == rail_tools(base) {
        Vec::new()
    } else {
        shown.into_iter().map(tool_id).collect()
    };
}

/// Workspace `i`'s room.
fn load(s: &mut State, i: usize) {
    let w = s.settings.workspaces[i].clone();
    let base = base_of(&w);
    s.workspace = base;
    s.settings.layout = w.layout.clone();
    s.panel_tab[base.index()] = w.tab;
    s.tools.hidden.clear();
    s.tools.rail =
        (!w.tools.is_empty()).then(|| w.tools.iter().filter_map(|t| tool_of(t)).collect());
}

/// Switches to workspace `id`.
pub fn switch(s: &mut State, id: &str) {
    if let Some(w) = s.settings.workspaces.iter().find(|w| w.id == id) {
        s.workspace = base_of(w);
        s.settings.workspace = id.to_string();
    }
}

/// The Customise workspaces window's own state: which workspace it shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomiseWin {
    pub open: bool,
    was: bool,
    pub at: usize,
}

const BARS: [(&str, &str); 5] = [
    ("Tool options bar", "options"),
    ("Brush options bar", "context"),
    ("Timeline", "bottom"),
    ("Side panel", "dock"),
    ("Tools", "rail"),
];

/// Customise workspaces: the one in use (or another), its name, the bars and panels it
/// opens with, its side panel's tab, its tools; a new one, a copy, put back or taken away.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.dialogs.workspaces.open && !s.dialogs.workspaces.was {
        return;
    }
    // (what's in use now goes into its workspace first, so the window shows it)
    if s.dialogs.workspaces.open
        && !s.dialogs.workspaces.was
        && let Some(i) = s
            .settings
            .workspaces
            .iter()
            .position(|w| w.id == s.settings.workspace)
    {
        keep(s, i);
        s.dialogs.workspaces.at = i;
    }
    let mut open = s.dialogs.workspaces.open;
    let mut was = s.dialogs.workspaces.was;
    let mut changed = false;
    let mut switch_to = None;
    let at = s
        .dialogs
        .workspaces
        .at
        .min(s.settings.workspaces.len().saturating_sub(1));
    let in_use = s.settings.workspace.clone();
    let list = &mut s.settings.workspaces;
    kit::modal(
        f,
        "dialog/workspaces",
        &mut open,
        &mut was,
        win,
        (760.0, 620.0),
        "Customise workspaces",
        |f| {
            let t = f.theme();
            // which one
            let names: Vec<String> = list.iter().map(|w| w.name.clone()).collect();
            let refs: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
            let mut i = at;
            f.row(36.0, |f| {
                if f.tabs("workspaces/which", &refs, &mut i).changed {
                    s.dialogs.workspaces.at = i;
                }
            });
            let i = i.min(list.len() - 1);
            let w = &mut list[i];
            let base = base_of(w);
            f.alloc(0.0, 6.0);
            let note = if w.is_built_in() {
                String::new()
            } else {
                format!("Based on {}", base.name())
            };
            kit::setting(f, "Name", &note, 52.0, |f, r| {
                f.column_in(Rect::new(r.x, r.y + 4.0, r.w.min(300.0), 44.0), 0.0, |f| {
                    let mut n = w.name.clone();
                    if f.text_field("workspaces/name", &mut n, "Name", r.w.min(300.0))
                        .changed
                    {
                        w.name = n.chars().take(40).collect();
                        changed = true;
                    }
                });
            });
            // the bars and panels it opens with
            let l = f.lay_out(
                "Bars and panels",
                &Style::body(13.0, t.ink).weight(700),
                None,
            );
            let lr = f.alloc(0.0, 20.0);
            f.put_text(&l, lr.x, lr.y);
            f.row(32.0, |f| {
                for (label, key) in BARS {
                    let v = match key {
                        "options" => &mut w.layout.options,
                        "context" => &mut w.layout.context,
                        "bottom" => &mut w.layout.bottom,
                        "dock" => &mut w.layout.dock,
                        _ => &mut w.layout.rail,
                    };
                    if f.toggle(&format!("workspaces/bar/{key}"), label, v).changed {
                        changed = true;
                    }
                }
            });
            // its side panel's tab
            let tabs = super::panel::tabs_for(base);
            if !tabs.is_empty() {
                let l = f.lay_out(
                    "The side panel opens on",
                    &Style::body(13.0, t.ink).weight(700),
                    None,
                );
                let lr = f.alloc(0.0, 20.0);
                f.put_text(&l, lr.x, lr.y);
                let names: Vec<&str> = tabs.iter().map(|t| t.0).collect();
                let mut ti = w.tab.min(names.len() - 1);
                f.row(36.0, |f| {
                    if f.tabs("workspaces/tab", &names, &mut ti).changed {
                        w.tab = ti;
                        changed = true;
                    }
                });
            }
            // the tools on its strip (their keys work either way)
            let l = f.lay_out(
                "Tools on the strip",
                &Style::body(13.0, t.ink).weight(700),
                None,
            );
            let lr = f.alloc(0.0, 20.0);
            f.put_text(&l, lr.x, lr.y);
            let mut on: Vec<String> = if w.tools.is_empty() {
                rail_tools(base).iter().map(|t| tool_id(*t)).collect()
            } else {
                w.tools.clone()
            };
            let all: Vec<_> = super::tools::ALL_TOOLS
                .iter()
                .copied()
                .filter(|t| !matches!(t, crate::state::Tool::Hand | crate::state::Tool::Shape))
                .collect();
            for chunk in all.chunks(6) {
                f.row(30.0, |f| {
                    for tool in chunk {
                        let id = tool_id(*tool);
                        let mut v = on.contains(&id);
                        // (the brush always)
                        if f.toggle(
                            &format!("workspaces/tool/{id}"),
                            super::tools::tool_info(*tool).0,
                            &mut v,
                        )
                        .changed
                            && *tool != crate::state::Tool::Brush
                        {
                            if v {
                                on.push(id);
                            } else {
                                on.retain(|x| *x != id);
                            }
                            // (in the strip's order)
                            let order: Vec<String> = all.iter().map(|t| tool_id(*t)).collect();
                            on.sort_by_key(|x| order.iter().position(|o| o == x));
                            w.tools = on.clone();
                            changed = true;
                        }
                    }
                });
            }
            f.alloc(0.0, 8.0);
            // a new one (based on this one), put back (the app's own), taken away (the person's)
            let full = list.len() >= MAX_WORKSPACES;
            let mut new = false;
            let mut reset = false;
            let mut remove = false;
            let built_in = list[i].is_built_in();
            f.row(44.0, |f| {
                if f.button("workspaces/new", "New workspace", Kind::Secondary)
                    .clicked
                    && !full
                {
                    new = true;
                }
                if built_in {
                    if f.button("workspaces/reset", "Put it back as it came", Kind::Ghost)
                        .clicked
                    {
                        reset = true;
                    }
                } else if f.button("workspaces/delete", "Delete", Kind::Ghost).clicked {
                    remove = true;
                }
                f.then_right();
                if list[i].id != in_use
                    && f.button("workspaces/use", "Use it", Kind::Primary).clicked
                {
                    switch_to = Some(list[i].id.clone());
                }
            });
            if full {
                kit::text(
                    f,
                    &format!("{MAX_WORKSPACES} workspaces at most."),
                    12.0,
                    alpha(t.ink, 0.6),
                    500,
                );
            }
            if new {
                let from = list[i].clone();
                let mut n = 1;
                while list.iter().any(|w| w.id == format!("own-{n}")) {
                    n += 1;
                }
                list.push(WorkspaceDef {
                    id: format!("own-{n}"),
                    name: format!("{} {}", from.name, n + 1),
                    ..from
                });
                s.dialogs.workspaces.at = list.len() - 1;
            }
            if reset
                && let Some(d) = WorkspaceDef::built_in()
                    .into_iter()
                    .find(|d| d.id == list[i].id)
            {
                list[i] = d;
                changed = true;
            }
            if remove {
                list.remove(i);
                s.dialogs.workspaces.at = i.saturating_sub(1);
                changed = true;
            }
        },
    );
    s.dialogs.workspaces.open = open;
    s.dialogs.workspaces.was = was;
    // the one in use changed (or went): it's laid out again from its workspace
    if changed {
        s.tools.ws_seen = None;
        if !s
            .settings
            .workspaces
            .iter()
            .any(|w| w.id == s.settings.workspace)
        {
            s.settings.workspace = "draw".into();
            s.workspace = Workspace::Draw;
        }
    }
    if let Some(id) = switch_to {
        switch(s, &id);
    }
    let _ = WORKSPACE_BASES;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Tool;

    #[test]
    fn each_workspace_keeps_its_own_room() {
        let mut s = State::demo();
        sync(&mut s);
        assert_eq!(s.settings.workspace, s.workspace.name().to_lowercase());
        // Draw: the timeline hidden, a tool hidden, another tab
        switch(&mut s, "draw");
        sync(&mut s);
        s.settings.layout.bottom = false;
        s.tools.hidden.push(Tool::Liquify);
        s.panel_tab[Workspace::Draw.index()] = 2;
        // to Animate and back: Draw's room comes back, Animate's is its own
        switch(&mut s, "animate");
        sync(&mut s);
        assert_eq!(s.workspace, Workspace::Animate);
        assert!(s.settings.layout.bottom, "Animate's own layout");
        assert!(s.tools.hidden.is_empty());
        switch(&mut s, "draw");
        sync(&mut s);
        assert!(!s.settings.layout.bottom, "Draw's, as it was left");
        assert_eq!(s.panel_tab[Workspace::Draw.index()], 2);
        let shown: Vec<Tool> = s.tools.rail.clone().unwrap();
        assert!(!shown.contains(&Tool::Liquify) && shown.contains(&Tool::Brush));
        // something set the workspace itself (a test, the start page): its own one is used
        s.workspace = Workspace::Colour;
        sync(&mut s);
        assert_eq!(s.settings.workspace, "colour");
    }

    #[test]
    fn a_workspace_of_ones_own_is_based_on_one_of_the_four() {
        let mut s = State::demo();
        s.settings.workspaces.push(WorkspaceDef {
            id: "own-1".into(),
            name: "Inking".into(),
            base: "colour".into(),
            tools: vec!["brush".into(), "eraser".into(), "lines".into()],
            ..Default::default()
        });
        switch(&mut s, "own-1");
        sync(&mut s);
        assert_eq!(
            s.workspace,
            Workspace::Colour,
            "its tools do as Colour's do"
        );
        assert_eq!(
            s.tools.rail,
            Some(vec![Tool::Brush, Tool::Eraser, Tool::Lines]),
            "its own strip"
        );
        // the built-in Colour stays its own
        switch(&mut s, "colour");
        sync(&mut s);
        assert_eq!(s.tools.rail, None);
        assert_eq!(s.settings.workspace, "colour");
    }

    #[test]
    fn saved_workspaces_are_cleaned() {
        let list = vec![
            WorkspaceDef {
                id: "own-1".into(),
                name: "  ".into(),
                base: "nonsense".into(),
                ..Default::default()
            },
            WorkspaceDef {
                id: "draw".into(),
                name: "Sketch".into(),
                base: "review".into(),
                ..Default::default()
            },
            WorkspaceDef {
                id: "own-1".into(),
                ..Default::default()
            },
        ];
        let c = WorkspaceDef::clean(&list);
        let ids: Vec<&str> = c.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["draw", "animate", "colour", "review", "own-1"]);
        assert_eq!(
            (c[0].name.as_str(), c[0].base.as_str()),
            ("Sketch", "draw"),
            "a built-in keeps its base"
        );
        assert_eq!(
            (c[4].name.as_str(), c[4].base.as_str()),
            ("Workspace", "draw")
        );
        let many: Vec<WorkspaceDef> = (0..30)
            .map(|i| WorkspaceDef {
                id: format!("own-{i}"),
                ..Default::default()
            })
            .collect();
        assert_eq!(WorkspaceDef::clean(&many).len(), MAX_WORKSPACES);
    }
}
