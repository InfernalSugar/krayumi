//! Show me (from a Help card): the real control lit up. What's round it dims, a ring goes
//! round it and a note says what it is, beside it. It opens the menu, Settings page or panel
//! tab the control is in first. The control still works (the dim doesn't take the pointer):
//! using it, Got it, Escape or a while going by puts the light out.

use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::help::Feature;
use crate::state::State;

/// What has to open before the control shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Open {
    Nothing,
    /// a header menu (`header/file`…), opened under its button
    Menu(&'static str),
    /// the canvas menu, opened in the middle of the canvas
    CanvasMenu,
    /// a Settings page
    Settings(usize),
    /// a tab of the panel (its index in the workspace's tabs)
    PanelTab(usize),
}

/// A Show me under way.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub open: Open,
    /// the control's name (as the interface names it; none: the note alone)
    pub element: Option<String>,
    pub title: String,
    pub note: String,
    /// passes since it started (the menu or page needs one to open)
    passes: u32,
    started: Option<Instant>,
}

/// How long the light stays without being used.
const STAYS: Duration = Duration::from_secs(12);

/// Where the feature is, as a Show me: the first `where` the interface can show (a key's
/// alone says which key). None: nowhere to show.
pub fn plan(f: &Feature, s: &State) -> Option<Spot> {
    let spot = |open: Open, element: Option<String>, note: String| Spot {
        open,
        element,
        title: f.title.clone(),
        note,
        passes: 0,
        started: None,
    };
    // the control it names itself (opening its panel tab first)
    if let Some(el) = &f.show {
        let open = if el.starts_with("panel/") {
            f.at.iter()
                .filter_map(|w| w.strip_prefix("panel:"))
                .find_map(|tab| {
                    crate::shell::panel::tabs_for(s.workspace)
                        .iter()
                        .position(|t| t.0 == tab.trim())
                })
                .map_or(Open::Nothing, Open::PanelTab)
        } else {
            Open::Nothing
        };
        return Some(spot(open, Some(el.clone()), f.summary.clone()));
    }
    let mut key_only: Option<Spot> = None;
    for w in &f.at {
        let Some((kind, label)) = w.split_once(':') else {
            continue;
        };
        let label = label.trim();
        // (in a sentence: no "…" before its full stop)
        let said = label.trim_end_matches('…');
        let found = match kind {
            "tool" if s.settings.layout.rail => Some(spot(
                Open::Nothing,
                Some(format!("tools/{label}")),
                format!("{said} is here, on the tool rail."),
            )),
            "file" | "view" | "help" => {
                let menu = match kind {
                    "file" => "header/file",
                    "view" => "header/view",
                    _ => "header/help",
                };
                Some(spot(
                    Open::Menu(menu),
                    Some(format!("{menu}/text/{label}")),
                    format!("{said} is in this menu."),
                ))
            }
            "canvas" => Some(spot(
                Open::CanvasMenu,
                Some(format!("canvas/menu/text/{label}")),
                format!("Right-click the canvas and pick More to get here: {said}."),
            )),
            "workspace" => s
                .settings
                .workspaces
                .iter()
                .take(crate::settings::MAX_WORKSPACES)
                .position(|d| d.name == label)
                .map(|i| {
                    spot(
                        Open::Nothing,
                        Some(format!("header/tab/{i}")),
                        format!("The {said} workspace's tab."),
                    )
                }),
            "panel" => crate::shell::panel::tabs_for(s.workspace)
                .iter()
                .position(|t| t.0 == label)
                .map(|i| {
                    spot(
                        Open::Nothing,
                        Some(format!("panel/tab/{i}")),
                        format!("The panel's {said} tab."),
                    )
                }),
            "settings" => crate::shell::dialogs::SECTIONS
                .iter()
                .position(|x| *x == label)
                .map(|i| {
                    spot(
                        Open::Settings(i),
                        Some(format!("dialog/settings/section/{i}")),
                        format!("Settings › {said}."),
                    )
                }),
            "layer" | "group" => crate::shell::panel::tabs_for(s.workspace)
                .iter()
                .position(|t| t.0 == "Layer")
                .map(|i| {
                    spot(
                        Open::PanelTab(i),
                        Some(format!("panel/layer/{}", s.active_layer)),
                        format!(
                            "Right-click a {} in the Layer tab: {said}.",
                            if kind == "group" { "group" } else { "layer" }
                        ),
                    )
                }),
            "colour" | "palette" => crate::shell::panel::tabs_for(s.workspace)
                .iter()
                .position(|t| t.0 == "Colour")
                .map(|i| {
                    spot(
                        Open::PanelTab(i),
                        Some(if kind == "colour" {
                            "panel/swatch/0".to_string()
                        } else {
                            "panel/palette-name".to_string()
                        }),
                        if kind == "colour" {
                            format!("Right-click a colour in the palette: {said}.")
                        } else {
                            format!("The palette's menu: {said}.")
                        },
                    )
                }),
            "timeline" | "stage" => Some(spot(
                Open::Nothing,
                Some("region/strip".into()),
                format!("In the timeline: right-click a layer › {said}."),
            )),
            "selection" => Some(spot(
                Open::Nothing,
                Some("region/canvas".into()),
                format!("Select something, then right-click inside it: {said}."),
            )),
            "key" => {
                if key_only.is_none() {
                    let k = crate::shell::shortcuts::key_of(&s.settings.keys, label);
                    if !k.is_empty() {
                        key_only = Some(spot(
                            Open::Nothing,
                            None,
                            format!("Press {k} for {}.", f.title),
                        ));
                    }
                }
                None
            }
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    key_only
}

/// Starts a Show me (Help goes away so the control can be seen).
pub fn start(s: &mut State, spot: Spot) {
    s.help.open = false;
    s.spotlight = Some(spot);
}

/// Each pass, after everything else: opens what the control is in, then lights it up.
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut spot) = s.spotlight.take() else {
        return;
    };
    let now = Instant::now();
    let started = *spot.started.get_or_insert(now);
    if spot.passes == 0 {
        match spot.open {
            Open::Nothing => {}
            Open::Menu(m) => {
                if let Some(b) = f.rect_of(&format!("{m}/button")) {
                    f.open(m, b.x, b.bottom() + 6.0);
                }
            }
            Open::CanvasMenu => {
                if let Some(c) = f.rect_of("region/canvas") {
                    f.open("canvas/menu", c.x + c.w / 2.0 - 100.0, c.y + c.h / 3.0);
                }
            }
            Open::Settings(i) => {
                s.dialogs.settings.open = true;
                s.dialogs.settings.section = i;
            }
            Open::PanelTab(i) => s.panel_tab[s.workspace.index()] = i,
        }
    }
    spot.passes += 1;
    // (one more pass draws what opened, where its controls are known)
    if spot.passes < 3 {
        f.again_at(now);
    }
    let target = spot.element.as_deref().and_then(|e| f.rect_of(e));
    // what it was in went away (its menu closed): done
    let menu_gone = match spot.open {
        Open::Menu(m) => spot.passes > 2 && !f.is_open(m),
        Open::CanvasMenu => spot.passes > 2 && !f.is_open("canvas/menu"),
        _ => false,
    };
    let p = f.pointer();
    let used = target.is_some_and(|r| p.pressed && r.contains(p.x, p.y));
    if menu_gone || used || now.duration_since(started) >= STAYS {
        return;
    }
    let mut done = false;
    f.overlay(|f| {
        let t = f.theme();
        let dim = alpha(t.ink, 0.42);
        // (whole pixels: no seams between the dimmed sides)
        let r = target.map(|r| {
            let r = r.inset(-6.0);
            let (x0, y0) = (r.x.floor(), r.y.floor());
            Rect::new(x0, y0, r.right().ceil() - x0, r.bottom().ceil() - y0)
        });
        let in_menu = matches!(spot.open, Open::Menu(_) | Open::CanvasMenu);
        match r {
            Some(r) => {
                // round the control: four dimmed sides
                for q in [
                    Rect::new(win.x, win.y, win.w, (r.y - win.y).max(0.0)),
                    Rect::new(
                        win.x,
                        r.bottom(),
                        win.w,
                        (win.bottom() - r.bottom()).max(0.0),
                    ),
                    Rect::new(win.x, r.y, (r.x - win.x).max(0.0), r.h),
                    Rect::new(r.right(), r.y, (win.right() - r.right()).max(0.0), r.h),
                ] {
                    if q.w > 0.0 && q.h > 0.0 {
                        f.put(Quad::rect(q.x, q.y, q.w, q.h, dim));
                    }
                }
                f.put(
                    Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
                        .radius(12.0)
                        .border(3.0, t.coral),
                );
            }
            None => f.put(Quad::rect(win.x, win.y, win.w, win.h, dim)),
        }
        // the note: beside the control where there's room (below, else above, else in the
        // middle)
        let nw = 320.0f32.min(win.w - 32.0);
        let body = f.lay_out(&spot.note, &Style::body(14.0, t.ink), Some(nw - 32.0));
        let nh = 16.0 + 24.0 + 6.0 + body.height + 12.0 + 40.0 + 16.0;
        // (a menu's item: beside the menu, so the note covers none of it)
        let menu_right = match spot.open {
            Open::Menu(m) => f.rect_of(&format!("{m}/menu")),
            Open::CanvasMenu => f.rect_of("canvas/menu/menu"),
            _ => None,
        };
        let (nx, ny) = match r {
            Some(r)
                if spot
                    .element
                    .as_deref()
                    .is_some_and(|e| e.starts_with("tools/")) =>
            {
                (r.right() + 16.0, r.y - 8.0)
            }
            Some(r) if in_menu => (
                menu_right.map_or(r.right(), |m| m.right()) + 16.0,
                r.y - 8.0,
            ),
            Some(r) if r.bottom() + 12.0 + nh < win.bottom() => (r.x, r.bottom() + 12.0),
            Some(r) if r.y - 12.0 - nh > win.y => (r.x, r.y - 12.0 - nh),
            Some(r) if r.right() + 12.0 + nw < win.right() => (r.right() + 12.0, r.y),
            Some(r) => ((r.x - 12.0 - nw).max(win.x + 16.0), r.y),
            None => (win.x + (win.w - nw) / 2.0, win.y + (win.h - nh) / 2.0),
        };
        let nx = nx.clamp(win.x + 16.0, win.right() - nw - 16.0);
        let ny = ny.clamp(win.y + 16.0, win.bottom() - nh - 16.0);
        let card = Rect::new(nx, ny, nw, nh);
        f.block(card);
        f.put(
            Quad::rect(
                card.x + 2.0,
                card.y + 6.0,
                card.w,
                card.h,
                alpha(t.ink, 0.2),
            )
            .radius(18.0)
            .shadow(14.0),
        );
        f.put(Quad::rect(card.x, card.y, card.w, card.h, t.card).radius(18.0));
        let title = f.lay_out(&spot.title, &Style::display(17.0, t.ink).weight(800), None);
        f.put_text(&title, card.x + 16.0, card.y + 16.0);
        f.put_text(&body, card.x + 16.0, card.y + 16.0 + 24.0 + 6.0);
        let bw = crate::shell::kit::pill_width(f, "Got it");
        if crate::shell::kit::pill(
            f,
            "spotlight/done",
            Rect::new(
                card.right() - 16.0 - bw,
                card.bottom() - 16.0 - 40.0,
                bw,
                40.0,
            ),
            "Got it",
            Kind::Primary,
            true,
        ) {
            done = true;
        }
    });
    if f.take_key("Escape", false) {
        done = true;
    }
    if !done {
        f.again_at(started + STAYS);
        s.spotlight = Some(spot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::help::catalogue;

    #[test]
    fn show_me_finds_the_way_to_each_kind_of_place() {
        let s = State::demo();
        let p = |id: &str| plan(catalogue().get(id).unwrap(), &s).unwrap();
        let b = p("tool.brush");
        assert_eq!(
            (b.open, b.element.as_deref()),
            (Open::Nothing, Some("tools/Brush"))
        );
        let e = p("file.export");
        assert_eq!(e.open, Open::Menu("header/file"));
        assert_eq!(e.element.as_deref(), Some("header/file/text/Export…"));
        assert_eq!(p("artboards").open, Open::CanvasMenu);
        assert!(matches!(p("settings.shortcuts").open, Open::Settings(3)));
        assert!(matches!(p("layers.blend").open, Open::PanelTab(_)));
        assert_eq!(
            p("start.workspaces").element.as_deref(),
            Some("header/tab/0")
        );
        // a feature found only by a key: the note says which
        let k = p("anim.flip");
        assert!(k.element.is_none() && k.note.contains("Press"), "{k:?}");
    }

    /// Every feature can be shown somehow.
    #[test]
    fn every_feature_has_a_show_me() {
        let s = State::demo();
        let none: Vec<&str> = catalogue()
            .features
            .iter()
            .filter(|f| plan(f, &s).is_none())
            .map(|f| f.id.as_str())
            .collect();
        assert!(none.is_empty(), "no Show me for {none:?}");
    }
}
