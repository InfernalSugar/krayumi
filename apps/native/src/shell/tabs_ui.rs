//! Several projects open at once, in tabs: a strip over the canvas (once two are open)
//! with each project's name (• while it has unsaved changes), × to close it and + for a
//! new tab; Ctrl+T a new tab (on the start page: New, Open or a recent file), Ctrl+W
//! closes this one, Ctrl+Tab and Ctrl+Shift+Tab go to the next and the one before.
//!
//! Each tab is a whole project as the app holds it (the shell's own state and its engine:
//! its layers, frames, undo, file and autosave), kept aside while another shows. The
//! window's loop does the swapping (`shell::switch_tab`); this is the strip and what it
//! asks for. What belongs to the app, not a project (Settings, the tool, brush and
//! colour, what's copied), goes with you from tab to tab.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::kit;
use crate::state::State;

/// The strip's height (with the room under it).
pub const STRIP_H: f32 = 44.0;
/// At most this many open at once.
pub const MAX_TABS: usize = 12;

/// A tab as the strip shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabName {
    pub name: String,
    pub unsaved: bool,
}

/// What the strip (or a key) asks the window's loop for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAsk {
    /// a new tab, on the start page
    New,
    /// show tab `i`
    Show(usize),
    /// close tab `i` (asked first when it has unsaved changes)
    Close(usize),
}

/// The tabs' state: the names (this one's too, at `at`), what's asked, and a close
/// waiting for "Close without saving?".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabsUi {
    pub names: Vec<TabName>,
    pub at: usize,
    pub ask: Option<TabAsk>,
    pub confirm: Option<usize>,
    /// a line the strip shows for a while (Quit with other tabs unsaved…)
    pub note: Option<String>,
    /// where each tab was drawn (a layer dragged there goes to its project)
    pub rects: Vec<Rect>,
    /// a layer (its painter id) let go on another tab: a copy goes to that project
    pub send: Option<(u32, usize)>,
    /// a file to open in the new tab (a sketchbook's frame sent to a project)
    pub open_after: Option<String>,
    /// a drill to start in the new tab (its id)
    pub drill_after: Option<String>,
    /// a project made from a sketchbook's frame asked to be put back into it
    pub put_back: bool,
    /// the recovery copies of the projects open in the other tabs (the start page doesn't
    /// offer them as left unsaved: they're open)
    pub kept_copies: Vec<std::path::PathBuf>,
    /// "Close without saving?" was showing last pass (Escape put it away)
    pub confirm_was: bool,
    /// a tab to save once it shows ("Close without saving?" › Save)
    pub save_after: Option<usize>,
}

/// The tab under (x, y), other than this one (where a dragged layer would go).
pub fn drop_target(s: &State, x: f32, y: f32) -> Option<usize> {
    if s.tabs.names.len() < 2 {
        return None;
    }
    s.tabs
        .rects
        .iter()
        .position(|r| r.contains(x, y))
        .filter(|&i| i != s.tabs.at)
}

/// A layer's picture (`w` × `h`, straight RGBA8) made the size of another canvas (`tw` ×
/// `th`): kept where it is, what's past the edge cut off, the rest clear.
pub fn fit_to(rgba: &[u8], w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    if (w, h) == (tw, th) {
        return rgba.to_vec();
    }
    let mut out = vec![0u8; (tw * th * 4) as usize];
    let (cw, ch) = (w.min(tw) as usize, h.min(th) as usize);
    for y in 0..ch {
        let s = y * w as usize * 4;
        let d = y * tw as usize * 4;
        out[d..d + cw * 4].copy_from_slice(&rgba[s..s + cw * 4]);
    }
    out
}

impl TabsUi {
    pub fn count(&self) -> usize {
        self.names.len().max(1)
    }
}

/// The keys: Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab (not while typing).
pub fn keys(f: &mut Frame, s: &mut State) {
    // a tab "Close without saving?" › Save showed: it saves now (here, as this runs every
    // pass whatever the layout; the strip isn't always drawn)
    if s.tabs.ask.is_none() && s.tabs.save_after == Some(s.tabs.at) {
        s.tabs.save_after = None;
        s.actions.push(crate::state::Action::File("Save".into()));
    }
    if f.typing() {
        return;
    }
    if f.take_key("t", true) {
        s.tabs.ask = Some(TabAsk::New);
    }
    let n = s.tabs.count();
    if n > 1 && f.take_key("w", true) {
        ask_close(s, s.tabs.at);
    }
    let back = f
        .keys()
        .iter()
        .any(|k| k.ctrl && (k.name == "ISO_Left_Tab" || (k.shift && k.name == "Tab")));
    if n > 1 && (f.take_ctrl_shift_key("Tab") || f.take_ctrl_shift_key("ISO_Left_Tab")) {
        s.tabs.ask = Some(TabAsk::Show((s.tabs.at + n - 1) % n));
    } else if n > 1 && !back && f.take_key("Tab", true) {
        s.tabs.ask = Some(TabAsk::Show((s.tabs.at + 1) % n));
    }
}

/// Close tab `i`, asking first when it has unsaved changes.
pub fn ask_close(s: &mut State, i: usize) {
    let unsaved = s.tabs.names.get(i).is_some_and(|t| t.unsaved);
    if unsaved {
        s.tabs.confirm = Some(i);
    } else {
        s.tabs.ask = Some(TabAsk::Close(i));
    }
}

/// The strip over `area` (the canvas's), when two or more are open: returns what's left
/// for the canvas.
pub fn strip(f: &mut Frame, area: Rect, s: &mut State) -> Rect {
    if s.tabs.names.len() < 2 {
        return area;
    }
    let t = f.theme();
    let bar = Rect::new(area.x, area.y, area.w, STRIP_H - 8.0);
    f.name_rect("tabs/strip", bar);
    let mut x = bar.x;
    let n = s.tabs.names.len();
    s.tabs.rects.clear();
    // a layer dragged from the panel: the tab it's over lights up (let go: copied there)
    let dragging = crate::shell::panel::dragging_layer(s);
    let p = f.pointer();
    // (each tab as wide as its name, shrinking evenly when they don't fit)
    let plus_w = 36.0;
    let room = (bar.w - plus_w - 4.0 * n as f32).max(60.0);
    let natural: Vec<f32> = s
        .tabs
        .names
        .iter()
        .map(|tn| {
            f.lay_out(&tn.name, &Style::body(13.0, t.ink).weight(600), None)
                .width
                + 56.0
        })
        .collect();
    let total: f32 = natural.iter().sum();
    let k = if total > room { room / total } else { 1.0 };
    for i in 0..n {
        let w = (natural[i] * k).max(64.0);
        let r = Rect::new(x, bar.y, w, bar.h);
        x += w + 4.0;
        s.tabs.rects.push(r);
        let current = i == s.tabs.at;
        let res = f.interact(id(&format!("tabs/tab/{i}")), r);
        let bg = if current {
            t.card
        } else if res.hovered {
            alpha(t.card, 0.6)
        } else {
            alpha(t.card, 0.0)
        };
        f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(14.0));
        if dragging && !current && r.contains(p.x, p.y) {
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
                    .radius(14.0)
                    .border(2.0, t.coral),
            );
            f.tooltip(
                id(&format!("tabs/tab/{i}")),
                "Let go: a copy of the layer goes to this project",
                r,
            );
        }
        let tn = s.tabs.names[i].clone();
        let text = if tn.unsaved {
            format!("{} •", tn.name)
        } else {
            tn.name.clone()
        };
        let colour = if current { t.ink } else { kit::subtle() };
        let style = Style::body(13.0, colour).weight(if current { 700 } else { 600 });
        let l = crate::shell::header::fit(f, &text, &style, (r.w - 44.0).max(8.0));
        f.put_text(&l, r.x + 14.0, r.y + (r.h - l.height) / 2.0);
        // × (its own control, over the tab's)
        let xr = Rect::new(r.right() - 28.0, r.y + (r.h - 22.0) / 2.0, 22.0, 22.0);
        let xres = f.interact(id(&format!("tabs/close/{i}")), xr);
        if xres.hovered {
            f.put(Quad::rect(xr.x, xr.y, xr.w, xr.h, kit::well()).radius(11.0));
        }
        let xl = f.lay_out("✕", &Style::body(11.0, colour).weight(700), None);
        f.put_text(
            &xl,
            xr.x + (22.0 - xl.width) / 2.0,
            xr.y + (22.0 - xl.height) / 2.0,
        );
        if xres.clicked {
            ask_close(s, i);
        } else if res.clicked && !current {
            s.tabs.ask = Some(TabAsk::Show(i));
        }
        if res.hovered && k < 1.0 {
            f.tooltip(id(&format!("tabs/tab/{i}")), &tn.name, r);
        }
    }
    // + : a new tab
    let pr = Rect::new(x, bar.y, plus_w, bar.h);
    let pres = f.interact(id("tabs/new"), pr);
    if pres.hovered {
        f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, alpha(t.card, 0.6)).radius(14.0));
        f.tooltip(id("tabs/new"), "New tab (Ctrl+T)", pr);
    }
    let pl = f.lay_out("+", &Style::body(18.0, t.ink).weight(600), None);
    f.put_text(
        &pl,
        pr.x + (pr.w - pl.width) / 2.0,
        pr.y + (pr.h - pl.height) / 2.0,
    );
    f.name_rect("tabs/new", pr);
    if pres.clicked && n < MAX_TABS {
        s.tabs.ask = Some(TabAsk::New);
    }
    if let Some(note) = s.tabs.note.clone() {
        let l = f.lay_out(&note, &Style::body(12.0, kit::subtle()).weight(600), None);
        if x + plus_w + 16.0 + l.width < bar.right() {
            f.put_text(
                &l,
                bar.right() - l.width - 8.0,
                bar.y + (bar.h - l.height) / 2.0,
            );
        }
    }
    Rect::new(
        area.x,
        area.y + STRIP_H,
        area.w,
        (area.h - STRIP_H).max(1.0),
    )
}

/// "Close without saving?" over the window, for a tab with unsaved changes: Don't save
/// (it closes), Cancel, or Save (it shows and saves; close it again once saved).
pub fn confirm(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(i) = s.tabs.confirm else {
        s.tabs.confirm_was = false;
        return;
    };
    let name = s
        .tabs
        .names
        .get(i)
        .map(|t| t.name.clone())
        .unwrap_or_default();
    let mut open = true;
    let mut was = s.tabs.confirm_was;
    let mut pick = None;
    kit::modal(
        f,
        "dialog/close-tab",
        &mut open,
        &mut was,
        win,
        (480.0, 0.0),
        "Close without saving?",
        |f| {
            kit::text(
                f,
                &format!("\u{201c}{name}\u{201d} has changes that aren\u{2019}t saved."),
                15.0,
                kit::subtle(),
                500,
            );
            pick = kit::footer(
                f,
                &[
                    ("tabs/confirm/close", "Don\u{2019}t save", Kind::Secondary),
                    ("tabs/confirm/cancel", "Cancel", Kind::Secondary),
                    ("tabs/confirm/save", "Save", Kind::Primary),
                ],
            );
        },
    );
    s.tabs.confirm_was = was;
    if !open {
        pick = Some(1);
    }
    match pick {
        Some(0) => {
            s.tabs.confirm = None;
            s.tabs.ask = Some(TabAsk::Close(i));
        }
        Some(2) => {
            s.tabs.confirm = None;
            if i == s.tabs.at {
                s.actions.push(crate::state::Action::File("Save".into()));
            } else {
                s.tabs.save_after = Some(i);
                s.tabs.ask = Some(TabAsk::Show(i));
            }
        }
        Some(_) => s.tabs.confirm = None,
        None => {}
    }
}

/// What a tab carries over from the one left: what belongs to the app, not the project.
pub fn carry(from: &State, to: &mut State) {
    to.settings = from.settings.clone();
    to.tool = from.tool;
    to.colour = from.colour;
    to.colour_name = from.colour_name.clone();
    to.brush_id = from.brush_id.clone();
    to.eraser_id = from.eraser_id.clone();
    to.smudge_id = from.smudge_id.clone();
    to.sized_for = from.sized_for;
    to.colour2 = from.colour2;
    to.brush_scale = from.brush_scale;
    to.help = from.help.clone();
    to.guide = from.guide.clone();
    to.update = from.update.clone();
    to.tabs = from.tabs.clone();
    to.tabs.ask = None;
    to.tabs.confirm = None;
    to.workspace = from.workspace;
    to.panel_tab = from.panel_tab;
    to.nav_moves = from.nav_moves;
    // (a tour or practice under way goes on in the tab it moved to)
    to.tour = from.tour.clone();
    to.tours_ui = from.tours_ui;
    to.practice_ui = from.practice_ui;
    to.spotlight = from.spotlight.clone();
    // (XP belongs to the person: one ledger, whichever tab shows, S17-T22)
    to.xp = from.xp.clone();
    // (a prompt asked for goes to the new tab; its history is the person's)
    to.prompts = from.prompts.clone();
    // (courses are the person's too)
    to.courses = from.courses.clone();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(n: &[(&str, bool)]) -> Vec<TabName> {
        n.iter()
            .map(|(a, u)| TabName {
                name: a.to_string(),
                unsaved: *u,
            })
            .collect()
    }

    #[test]
    fn closing_an_unsaved_tab_asks_first() {
        let mut s = State::blank(Default::default());
        s.tabs.names = named(&[("A", false), ("B", true)]);
        ask_close(&mut s, 0);
        assert_eq!(s.tabs.ask, Some(TabAsk::Close(0)));
        s.tabs.ask = None;
        ask_close(&mut s, 1);
        assert_eq!(s.tabs.ask, None);
        assert_eq!(s.tabs.confirm, Some(1));
    }

    #[test]
    fn the_app_s_own_things_go_from_tab_to_tab() {
        let mut a = State::blank(Default::default());
        let mut b = State::blank(Default::default());
        a.settings.navigator = true;
        a.brush_id = "ink".into();
        a.colour = [0.5, 0.2, 0.1, 1.0];
        a.layers.clear();
        let layers = b.layers.len();
        carry(&a, &mut b);
        assert!(b.settings.navigator);
        assert_eq!(b.brush_id, "ink");
        assert_eq!(b.colour, [0.5, 0.2, 0.1, 1.0]);
        assert_eq!(b.layers.len(), layers, "the project's own stay");
    }
}
