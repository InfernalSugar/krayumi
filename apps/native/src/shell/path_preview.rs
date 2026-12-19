//! A Help card's "where it is" preview, for features a canvas can't show (a menu item, a
//! window, a setting): a small picture of the way there, played over and over. A pointer
//! goes to the menu, tab, tool or canvas it starts from, clicks, the menu opens with the
//! app's own items (read from its tables, so it's never out of date) and the pointer picks
//! the feature, which lights up. A key alone shows its keys pressed.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Rect};

use crate::shell::help::Feature;
use crate::state::State;

/// The way to a feature, as the preview draws it.
#[derive(Debug, Clone, PartialEq)]
pub enum Way {
    /// a button that opens a menu (File, View, Help; "Right-click" for the canvas), the
    /// menu's items, the one picked
    Menu {
        opener: String,
        items: Vec<String>,
        target: String,
    },
    /// a row of tabs (workspaces, the panel's), the one picked
    Tabs { tabs: Vec<String>, target: String },
    /// the tool rail, the tool picked
    Rail { tools: Vec<String>, target: String },
    /// a list (layers, palette colours, the timeline's layers) whose row's right-click menu
    /// has it
    Context {
        list: String,
        rows: Vec<String>,
        items: Vec<String>,
        target: String,
    },
    /// keys pressed together
    Keys(Vec<String>),
    /// a list down a window (Settings' pages), the one picked
    List {
        title: String,
        items: Vec<String>,
        target: String,
    },
    /// steps one after another (the entry's own `way`), each lit in turn
    Chain(Vec<String>),
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter()
        .filter(|x| !x.is_empty())
        .map(|x| x.to_string())
        .collect()
}

/// The way to `f`: from its first `where` that has one.
pub fn way(f: &Feature, s: &State) -> Option<Way> {
    use crate::shell::help::{CANVAS_ITEMS, PANEL_MENU_ITEMS, SELECTION_ITEMS, TIMELINE_ITEMS};
    let panel = |kind: &str| -> Vec<String> {
        PANEL_MENU_ITEMS
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, v)| strs(v))
            .unwrap_or_default()
    };
    let mut keys: Option<Way> = None;
    for w in &f.at {
        let Some((kind, label)) = w.split_once(':') else {
            continue;
        };
        let target = label.trim().to_string();
        let found = match kind {
            "file" | "view" | "help" => {
                // (canvas first: the project menu, top left, has them; View and Help one
                // level in)
                let (opener, list) = match kind {
                    "file" => ("Project menu", crate::shell::header::FILE_ITEMS),
                    "view" => ("Project menu › View", crate::shell::header::VIEW_ITEMS),
                    _ => ("Project menu › Help", crate::shell::header::HELP_ITEMS),
                };
                let items: Vec<String> = list
                    .iter()
                    .map(|(t, _)| t.to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                // (a label the menu writes another way: "Convert colours to Display P")
                let target = items
                    .iter()
                    .find(|i| {
                        crate::shell::help::normalise(&format!("x:{i}"))
                            == crate::shell::help::normalise(&format!("x:{target}"))
                    })
                    .cloned()
                    .unwrap_or(target);
                Some(Way::Menu {
                    opener: opener.into(),
                    items,
                    target,
                })
            }
            "canvas" => Some(Way::Menu {
                opener: "Right-click the canvas".into(),
                items: strs(CANVAS_ITEMS),
                target,
            }),
            "tool" => Some(Way::Rail {
                tools: crate::shell::tools::ALL_TOOLS
                    .iter()
                    .map(|t| crate::shell::tools::tool_info(*t).0.to_string())
                    .collect(),
                target,
            }),
            "workspace" => Some(Way::Tabs {
                tabs: s
                    .settings
                    .workspaces
                    .iter()
                    .map(|w| w.name.clone())
                    .collect(),
                target,
            }),
            "panel" => Some(Way::Tabs {
                tabs: crate::shell::panel::tabs_for(crate::state::Workspace::Everything)
                    .iter()
                    .map(|t| t.0.to_string())
                    .collect(),
                target,
            }),
            "settings" => Some(Way::List {
                title: "Settings".into(),
                items: strs(&crate::shell::dialogs::SECTIONS),
                target,
            }),
            "layer" | "group" | "colour" | "palette" | "note" | "stage" => {
                let (list, rows): (&str, Vec<String>) = match kind {
                    "layer" | "stage" => ("Layer card", strs(&["Ink", "Colour", "Background"])),
                    "group" => ("Layer card", strs(&["▾ Character", "Ink", "Colour"])),
                    "colour" => ("Colour card", strs(&["Coral", "Ink", "Sun"])),
                    "palette" => ("Colour card", strs(&["Palette ▾"])),
                    _ => ("Review", strs(&["Note 1", "Note 2"])),
                };
                Some(Way::Context {
                    list: list.into(),
                    rows,
                    items: panel(kind),
                    target,
                })
            }
            "timeline" => Some(Way::Context {
                list: "Timeline".into(),
                rows: strs(&["Ink", "Colour", "Background"]),
                items: strs(TIMELINE_ITEMS),
                target,
            }),
            "selection" => Some(Way::Context {
                list: "Inside the selection".into(),
                rows: strs(&["(selected)"]),
                items: strs(SELECTION_ITEMS),
                target,
            }),
            "key" => {
                if keys.is_none() {
                    let k = crate::shell::shortcuts::key_of(&s.settings.keys, &target);
                    if !k.is_empty() {
                        keys = Some(Way::Keys(k.split('+').map(str::to_string).collect()));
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
    keys.or_else(|| (!f.way.is_empty()).then(|| Way::Chain(f.way.clone())))
}

/// How long one play of the preview takes (s).
pub const LOOP: f32 = 3.4;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The part of `items` to show (at most `n`, the target in the middle), and the target's
/// place in it.
fn window(items: &[String], target: &str, n: usize) -> (Vec<String>, usize) {
    let at = items
        .iter()
        .position(|i| i == target || i.trim_end_matches('…') == target.trim_end_matches('…'))
        .unwrap_or(0);
    let from = at.saturating_sub(n / 2).min(items.len().saturating_sub(n));
    let shown: Vec<String> = items.iter().skip(from).take(n).cloned().collect();
    (shown, at - from)
}

/// Draws the way in `r` at `t` seconds into its play (`still`: its end).
pub fn draw(f: &mut Frame, r: Rect, way: &Way, t: f32, still: bool) {
    let th = f.theme();
    let t = if still { LOOP * 0.8 } else { t % LOOP };
    let clip = [r.x, r.y, r.right(), r.bottom()];
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, hex(0xF6F4EF))
            .radius(14.0)
            .border(1.0, th.line),
    );
    let small = |c| Style::body(12.0, c).weight(600);
    let dark = hex(0x1E1E24);
    // the pointer's path: from the corner to the opener (0–0.9 s), a click, to the target
    // (1.3–2.3 s), a click, then the target lit
    let start = (r.right() - 30.0, r.bottom() - 24.0);
    let mut pointer = start;
    let mut pressed = false;
    let mut lit = false;
    let mut opened = t > 1.0;
    let go = |a: (f32, f32), b: (f32, f32), k: f32| {
        let k = ease(k);
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
    };
    match way {
        Way::Keys(keys) => {
            let pressed_now = (t % 1.7) > 0.9 && (t % 1.7) < 1.4;
            let laid: Vec<_> = keys
                .iter()
                .map(|k| f.lay_out(k, &Style::body(16.0, th.ink).weight(700), None))
                .collect();
            let total: f32 = laid.iter().map(|l| l.width.max(18.0) + 28.0).sum::<f32>()
                + 16.0 * (laid.len() as f32 - 1.0);
            let mut x = r.x + (r.w - total) / 2.0;
            let y = r.y + r.h / 2.0 - 26.0;
            for (i, l) in laid.iter().enumerate() {
                let w = l.width.max(18.0) + 28.0;
                let dy = if pressed_now { 4.0 } else { 0.0 };
                f.put(Quad::rect(x, y + 6.0, w, 46.0, alpha(th.ink, 0.25)).radius(10.0));
                f.put(
                    Quad::rect(
                        x,
                        y + dy,
                        w,
                        46.0,
                        if pressed_now { th.coral } else { th.card },
                    )
                    .radius(10.0)
                    .border(1.5, th.ink),
                );
                let ll = f.lay_out(
                    &keys[i],
                    &Style::body(16.0, if pressed_now { th.on_coral } else { th.ink }).weight(700),
                    None,
                );
                f.put_text(
                    &ll,
                    x + (w - ll.width) / 2.0,
                    y + dy + (46.0 - ll.height) / 2.0,
                );
                x += w;
                if i + 1 < laid.len() {
                    let plus = f.lay_out("+", &Style::body(16.0, th.ink).weight(700), None);
                    f.put_text(&plus, x + (16.0 - plus.width) / 2.0, y + 12.0);
                    x += 16.0;
                }
            }
            return;
        }
        Way::Menu {
            opener,
            items,
            target,
        } => {
            let canvas = opener.starts_with("Right-click");
            // the opener: a header button, or the canvas (a right-click, then More)
            let ob = if canvas {
                let c = Rect::new(r.x + 16.0, r.y + 16.0, r.w * 0.42, r.h - 32.0);
                f.put(
                    Quad::rect(c.x, c.y, c.w, c.h, th.card)
                        .radius(10.0)
                        .border(1.0, th.line),
                );
                let l = f.lay_out("canvas", &small(alpha(th.ink, 0.35)), None);
                f.put_text(&l, c.x + 10.0, c.y + 8.0);
                Rect::new(c.x + c.w * 0.45, c.y + c.h * 0.45, 12.0, 12.0)
            } else {
                let l = f.lay_out(opener, &small(th.ink), None);
                let b = Rect::new(r.x + 20.0, r.y + 14.0, l.width + 24.0, 30.0);
                f.put(
                    Quad::rect(b.x, b.y, b.w, b.h, if opened { th.line } else { [0.0; 4] })
                        .radius(15.0),
                );
                f.put_text(&l, b.x + 12.0, b.y + (30.0 - l.height) / 2.0);
                b
            };
            let at_opener = (ob.x + ob.w / 2.0, ob.y + ob.h / 2.0);
            pointer = go(start, at_opener, t / 0.9);
            pressed = (0.9..1.05).contains(&t);
            let (shown, ti) = window(items, target, 7);
            let row = 26.0;
            let mw = 210.0f32.min(r.w - 40.0);
            let mx = if canvas { ob.x + 8.0 } else { ob.x };
            let my = if canvas {
                r.y + 18.0
            } else {
                ob.bottom() + 6.0
            };
            let mh = shown.len() as f32 * row + 12.0;
            let menu = Rect::new(
                mx.min(r.right() - mw - 8.0),
                my,
                mw,
                mh.min(r.bottom() - my - 6.0),
            );
            if opened {
                f.put(
                    Quad::rect(menu.x, menu.y, menu.w, menu.h, dark)
                        .radius(12.0)
                        .clip(clip),
                );
                let more = items.len() > shown.len();
                for (i, it) in shown.iter().enumerate() {
                    let ry = menu.y + 6.0 + i as f32 * row;
                    if ry + row > menu.bottom() {
                        break;
                    }
                    let on = i == ti;
                    let hover = on && t > 2.0;
                    if hover {
                        f.put(
                            Quad::rect(menu.x + 4.0, ry, menu.w - 8.0, row, hex(0x2E2E36))
                                .radius(8.0),
                        );
                    }
                    let fade = if more && (i == 0 || i + 1 == shown.len()) && !on {
                        0.45
                    } else {
                        1.0
                    };
                    let l = f.lay_out(
                        it,
                        &Style::body(12.0, alpha(th.on_dark, fade)).weight(500),
                        Some(menu.w - 24.0),
                    );
                    f.put_text(&l, menu.x + 12.0, ry + (row - l.height) / 2.0);
                }
                let tr = Rect::new(
                    menu.x + 4.0,
                    menu.y + 6.0 + ti as f32 * row,
                    menu.w - 8.0,
                    row,
                );
                pointer = go(
                    at_opener,
                    (tr.x + tr.w * 0.6, tr.y + row / 2.0),
                    (t - 1.3) / 1.0,
                );
                pressed |= (2.3..2.45).contains(&t);
                if t > 2.4 {
                    lit = true;
                    f.put(
                        Quad::rect(tr.x - 3.0, tr.y - 3.0, tr.w + 6.0, tr.h + 6.0, [0.0; 4])
                            .radius(10.0)
                            .border(2.5, th.coral),
                    );
                }
            }
        }
        Way::Tabs { tabs, target } => {
            let laid: Vec<_> = tabs
                .iter()
                .map(|x| f.lay_out(x, &small(th.ink), None))
                .collect();
            let total: f32 = laid.iter().map(|l| l.width + 24.0 + 4.0).sum::<f32>() + 8.0;
            let k = ((r.w - 32.0) / total).min(1.0);
            let (mut x, y) = (r.x + (r.w - total * k) / 2.0, r.y + r.h / 2.0 - 18.0);
            f.put(Quad::rect(x - 4.0, y - 4.0, total * k + 8.0, 44.0, th.line).radius(18.0));
            let mut tr = None;
            for (i, l) in laid.iter().enumerate() {
                let w = (l.width + 24.0) * k;
                let on = tabs[i] == *target;
                if on {
                    tr = Some(Rect::new(x, y, w, 36.0));
                    if t > 1.0 {
                        f.put(Quad::rect(x, y, w, 36.0, th.card).radius(14.0));
                    }
                }
                f.put_text(l, x + (w - l.width) / 2.0, y + (36.0 - l.height) / 2.0);
                x += w + 4.0;
            }
            if let Some(tr) = tr {
                pointer = go(start, (tr.x + tr.w / 2.0, tr.y + 18.0), t / 0.9);
                pressed = (0.9..1.05).contains(&t);
                if t > 1.0 {
                    lit = true;
                    f.put(
                        Quad::rect(tr.x - 3.0, tr.y - 3.0, tr.w + 6.0, 42.0, [0.0; 4])
                            .radius(16.0)
                            .border(2.5, th.coral),
                    );
                }
            }
        }
        Way::List {
            title,
            items,
            target,
        } => {
            let wr = Rect::new(r.x + 16.0, r.y + 12.0, 200.0f32.min(r.w - 32.0), r.h - 24.0);
            f.put(
                Quad::rect(wr.x, wr.y, wr.w, wr.h, th.card)
                    .radius(12.0)
                    .border(1.0, th.line),
            );
            let l = f.lay_out(title, &Style::body(13.0, th.ink).weight(800), None);
            f.put_text(&l, wr.x + 12.0, wr.y + 8.0);
            let row = 24.0;
            let mut tr = None;
            for (i, it) in items.iter().enumerate() {
                let ry = wr.y + 32.0 + i as f32 * row;
                if ry + row > wr.bottom() {
                    break;
                }
                let on = it == target;
                if on {
                    tr = Some(Rect::new(wr.x + 6.0, ry, wr.w - 12.0, row - 2.0));
                    if t > 1.0 {
                        f.put(
                            Quad::rect(wr.x + 6.0, ry, wr.w - 12.0, row - 2.0, th.line).radius(8.0),
                        );
                    }
                }
                let l = f.lay_out(it, &small(th.ink), None);
                f.put_text(&l, wr.x + 14.0, ry + (row - 2.0 - l.height) / 2.0);
            }
            if let Some(tr) = tr {
                pointer = go(start, (tr.x + tr.w * 0.6, tr.y + tr.h / 2.0), t / 0.9);
                pressed = (0.9..1.05).contains(&t);
                if t > 1.0 {
                    lit = true;
                    f.put(
                        Quad::rect(tr.x - 3.0, tr.y - 3.0, tr.w + 6.0, tr.h + 6.0, [0.0; 4])
                            .radius(10.0)
                            .border(2.5, th.coral),
                    );
                }
            }
        }
        Way::Chain(steps) => {
            // the steps as chips, wrapping; each lit in turn as the pointer reaches it
            let per = (LOOP - 0.6) / steps.len().max(1) as f32;
            let laid: Vec<_> = steps
                .iter()
                .map(|x| f.lay_out(x, &small(th.ink), None))
                .collect();
            let (mut x, mut y) = (r.x + 20.0, r.y + 24.0);
            let mut spots = Vec::new();
            for (i, l) in laid.iter().enumerate() {
                let w = l.width + 24.0;
                if x + w > r.right() - 16.0 && x > r.x + 20.0 {
                    x = r.x + 20.0;
                    y += 52.0;
                }
                let on = t >= per * i as f32 + 0.5 * per;
                f.put(
                    Quad::rect(x, y, w, 34.0, if on { th.coral } else { th.card })
                        .radius(17.0)
                        .border(1.0, th.line),
                );
                let ll = f.lay_out(
                    &steps[i],
                    &small(if on { th.on_coral } else { th.ink }),
                    None,
                );
                f.put_text(&ll, x + 12.0, y + (34.0 - ll.height) / 2.0);
                spots.push((x + w / 2.0, y + 17.0));
                x += w;
                if i + 1 < laid.len() {
                    let a = f.lay_out(
                        "›",
                        &Style::body(16.0, alpha(th.ink, 0.5)).weight(700),
                        None,
                    );
                    f.put_text(&a, x + 6.0, y + (34.0 - a.height) / 2.0);
                    x += 20.0;
                }
            }
            let k = ((t / per).floor() as usize).min(spots.len().saturating_sub(1));
            let from = if k == 0 { start } else { spots[k - 1] };
            pointer = go(
                from,
                spots.get(k).copied().unwrap_or(start),
                (t - per * k as f32) / (per * 0.5),
            );
            pressed = (t - per * k as f32 - 0.5 * per).abs() < 0.08;
            lit = true;
        }
        Way::Rail { tools, target } => {
            // the Tools card (the Tools button, top right): the tools four a row, the one
            // wanted lit
            let (shown, ti) = window(tools, target, 8);
            let cols = 4usize;
            let cell = 40.0;
            let rows = shown.len().div_ceil(cols).max(1);
            let card = Rect::new(
                r.x + 20.0,
                r.y + (r.h - (rows as f32 * cell + 40.0)) / 2.0,
                cols as f32 * cell + 16.0,
                rows as f32 * cell + 40.0,
            );
            f.put(
                Quad::rect(card.x, card.y, card.w, card.h, th.card)
                    .radius(16.0)
                    .border(1.0, th.line),
            );
            let l = f.lay_out("Tools", &small(alpha(th.ink, 0.6)), None);
            f.put_text(&l, card.x + 12.0, card.y + 8.0);
            let cell_at = |i: usize| {
                Rect::new(
                    card.x + 8.0 + (i % cols) as f32 * cell,
                    card.y + 30.0 + (i / cols) as f32 * cell,
                    cell - 4.0,
                    cell - 4.0,
                )
            };
            for (i, name) in shown.iter().enumerate() {
                let tool = crate::shell::tools::ALL_TOOLS
                    .into_iter()
                    .find(|t| crate::shell::tools::tool_info(*t).0 == name.as_str());
                let b = cell_at(i);
                let on = i == ti && t > 1.0;
                if on {
                    f.put(Quad::rect(b.x, b.y, b.w, b.h, th.coral).radius(10.0));
                }
                if let Some(tool) = tool {
                    let (_, _, icon) = crate::shell::tools::tool_info(tool);
                    f.icon_stroked(
                        icon,
                        b.x + (b.w - 18.0) / 2.0,
                        b.y + (b.h - 18.0) / 2.0,
                        18.0,
                        if on { th.on_coral } else { th.ink },
                        2.0,
                    );
                }
            }
            let b = cell_at(ti);
            let l = f.lay_out(target, &Style::body(14.0, th.ink).weight(700), None);
            f.put_text(&l, card.right() + 16.0, b.y + (b.h - l.height) / 2.0);
            pointer = go(start, (b.x + b.w / 2.0, b.y + b.h / 2.0), t / 0.9);
            pressed = (0.9..1.05).contains(&t);
            if t > 1.0 {
                lit = true;
                f.put(
                    Quad::rect(b.x - 3.0, b.y - 3.0, b.w + 6.0, b.h + 6.0, [0.0; 4])
                        .radius(12.0)
                        .border(2.5, th.coral),
                );
            }
        }
        Way::Context {
            list,
            rows,
            items,
            target,
        } => {
            let lr = Rect::new(r.x + 16.0, r.y + 16.0, r.w * 0.38, r.h - 32.0);
            f.put(
                Quad::rect(lr.x, lr.y, lr.w, lr.h, th.card)
                    .radius(10.0)
                    .border(1.0, th.line),
            );
            let l = f.lay_out(list, &small(alpha(th.ink, 0.5)), None);
            f.put_text(&l, lr.x + 10.0, lr.y + 8.0);
            for (i, row) in rows.iter().enumerate() {
                let ry = lr.y + 30.0 + i as f32 * 30.0;
                if i == 0 {
                    f.put(Quad::rect(lr.x + 6.0, ry, lr.w - 12.0, 26.0, th.line).radius(8.0));
                }
                let l = f.lay_out(row, &small(th.ink), None);
                f.put_text(&l, lr.x + 14.0, ry + (26.0 - l.height) / 2.0);
            }
            let first = (lr.x + lr.w * 0.5, lr.y + 43.0);
            pointer = go(start, first, t / 0.9);
            pressed = (0.9..1.05).contains(&t);
            if opened {
                let (shown, ti) = window(items, target, 7);
                let row = 26.0;
                let mw = 210.0f32.min(r.right() - first.0 - 12.0);
                let mh = (shown.len() as f32 * row + 12.0).min(r.bottom() - first.1 - 4.0);
                let menu = Rect::new(first.0, first.1, mw, mh);
                f.put(
                    Quad::rect(menu.x, menu.y, menu.w, menu.h, dark)
                        .radius(12.0)
                        .clip(clip),
                );
                for (i, it) in shown.iter().enumerate() {
                    let ry = menu.y + 6.0 + i as f32 * row;
                    if ry + row > menu.bottom() {
                        break;
                    }
                    if i == ti && t > 2.0 {
                        f.put(
                            Quad::rect(menu.x + 4.0, ry, menu.w - 8.0, row, hex(0x2E2E36))
                                .radius(8.0),
                        );
                    }
                    let l = f.lay_out(
                        it,
                        &Style::body(12.0, th.on_dark).weight(500),
                        Some(menu.w - 24.0),
                    );
                    f.put_text(&l, menu.x + 12.0, ry + (row - l.height) / 2.0);
                }
                let tr = Rect::new(
                    menu.x + 4.0,
                    menu.y + 6.0 + ti as f32 * row,
                    menu.w - 8.0,
                    row,
                );
                pointer = go(
                    first,
                    (tr.x + tr.w * 0.6, tr.y + row / 2.0),
                    (t - 1.3) / 1.0,
                );
                pressed |= (2.3..2.45).contains(&t);
                if t > 2.4 {
                    lit = true;
                    f.put(
                        Quad::rect(tr.x - 3.0, tr.y - 3.0, tr.w + 6.0, tr.h + 6.0, [0.0; 4])
                            .radius(10.0)
                            .border(2.5, th.coral),
                    );
                }
            }
        }
    }
    let _ = lit;
    opened = opened || still;
    let _ = opened;
    // the pointer: an arrow-ish dot, a ring when it clicks
    if !still {
        if pressed {
            f.put(
                Quad::rect(
                    pointer.0 - 14.0,
                    pointer.1 - 14.0,
                    28.0,
                    28.0,
                    alpha(th.coral, 0.3),
                )
                .radius(14.0),
            );
        }
        f.put(
            Quad::rect(
                pointer.0 - 7.0,
                pointer.1 - 7.0,
                14.0,
                14.0,
                if pressed { th.coral } else { th.card },
            )
            .radius(7.0)
            .border(2.0, th.ink),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::help::catalogue;

    #[test]
    fn every_feature_has_a_preview_of_some_kind() {
        let s = State::demo();
        let none: Vec<&str> = catalogue()
            .features
            .iter()
            .filter(|f| f.demo.is_none() && way(f, &s).is_none())
            .map(|f| f.id.as_str())
            .collect();
        assert!(none.is_empty(), "no preview for {none:?}");
    }

    #[test]
    fn the_way_is_read_from_the_apps_own_menus() {
        let s = State::demo();
        let w = |id: &str| way(catalogue().get(id).unwrap(), &s).unwrap();
        match w("file.export") {
            Way::Menu {
                opener,
                items,
                target,
            } => {
                assert_eq!(opener, "Project menu");
                assert!(items.contains(&target), "{target} in {items:?}");
            }
            x => panic!("{x:?}"),
        }
        assert!(
            matches!(w("artboards"), Way::Menu { opener, .. } if opener.starts_with("Right-click"))
        );
        assert!(matches!(w("tool.brush"), Way::Rail { .. }));
        assert!(matches!(w("layers.blend"), Way::Context { .. }));
        assert!(matches!(w("anim.flip"), Way::Keys(k) if k == ["R"]));
        let (shown, at) = window(&(0..20).map(|i| i.to_string()).collect::<Vec<_>>(), "15", 7);
        assert_eq!((shown.len(), shown[at].as_str()), (7, "15"));
    }
}
