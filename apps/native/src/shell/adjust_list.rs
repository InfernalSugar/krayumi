//! The Adjustments list (#1149): the Adjust button's popover, every adjustment and filter
//! by its standard name in rounded groups across three columns. Picking one puts the list
//! away and opens just that one's controls (the Adjust panel on it alone), anchored where
//! the list was; the canvas shows it live as before (#1138).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::engine::adjust::{self, FILTERS, KINDS};
use crate::state::{Action, State, Tool};

/// The popover's name.
pub const LIST: &str = "corners/adjust-list";
/// The Adjust button it hangs from.
const BUTTON: &str = "corners/adjust";

const W: f32 = 820.0;
const ROW_H: f32 = 34.0;
const HEAD_H: f32 = 24.0;
const GROUP_GAP: f32 = 12.0;
const COL_GAP: f32 = 14.0;
const TITLE_H: f32 = 34.0;
const PAD: f32 = krayumi_ui::ui::POPOVER_PAD;

/// What a row opens.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    /// one of [`KINDS`] (Colour, Curves, …)
    Kind(&'static str),
    /// one of [`FILTERS`], by id
    Filter(&'static str),
    /// a tool that changes the picture by hand
    Tool(Tool),
    /// a filter plugin switched on (its id)
    Plugin(String),
}

pub(crate) struct Group {
    pub head: &'static str,
    pub rows: Vec<(String, Item)>,
}

/// The groups, in three columns (the design's): Colour, Stylise, Tools; Blur, Distort, Cut
/// out; Sharpen and noise, Effects, and your filter plugins.
pub(crate) fn columns(s: &State) -> [Vec<Group>; 3] {
    let k = |name: &'static str| {
        let i = KINDS.iter().position(|x| *x == name).unwrap_or(0);
        (adjust::kind_title(i).to_string(), Item::Kind(name))
    };
    let fl = |fid: &'static str| {
        let name = FILTERS
            .iter()
            .find(|(i, _)| *i == fid)
            .map_or(fid, |(_, n)| *n);
        (name.to_string(), Item::Filter(fid))
    };
    let g = |head, rows| Group { head, rows };
    let mut third = vec![
        g(
            "Sharpen and noise",
            ["sharpen", "unsharp", "highpass", "noise", "median"]
                .map(fl)
                .to_vec(),
        ),
        g(
            "Effects",
            [
                "bloom",
                "glitch",
                "halftone",
                "chromatic",
                "vignette",
                "clouds",
            ]
            .map(fl)
            .to_vec(),
        ),
    ];
    let plugins = crate::plugins::filters_on(&s.settings);
    if !plugins.is_empty() {
        third.push(g(
            "Your plugins",
            plugins
                .into_iter()
                .map(|p| (p.manifest.name.clone(), Item::Plugin(p.manifest.id)))
                .collect(),
        ));
    }
    let tool = |t: Tool| {
        let (name, ..) = crate::shell::tools::tool_info(t);
        (name.to_string(), Item::Tool(t))
    };
    [
        vec![
            g(
                "Colour",
                [
                    "Colour",
                    "Colour balance",
                    "Curves",
                    "Levels",
                    "Gradient map",
                ]
                .map(k)
                .to_vec(),
            ),
            g(
                "Stylise",
                [
                    "emboss",
                    "edges",
                    "oil",
                    "pixelate",
                    "posterize",
                    "threshold",
                    "invert",
                ]
                .map(fl)
                .to_vec(),
            ),
            g("Tools", vec![tool(Tool::Liquify), tool(Tool::Clone)]),
        ],
        vec![
            g(
                "Blur",
                [
                    "gaussian",
                    "motion",
                    "perspective",
                    "perspective-dir",
                    "lens",
                    "zoom",
                    "spin",
                    "box",
                    "surface",
                ]
                .map(fl)
                .to_vec(),
            ),
            g("Distort", ["lens-distort", "displace"].map(fl).to_vec()),
            g("Cut out", ["colour-alpha", "remove-white"].map(fl).to_vec()),
        ],
        third,
    ]
}

fn column_h(c: &[Group]) -> f32 {
    c.iter()
        .map(|g| HEAD_H + g.rows.len() as f32 * ROW_H)
        .sum::<f32>()
        + GROUP_GAP * c.len().saturating_sub(1) as f32
}

/// What picking `item` does: a tool is picked; else the Adjust panel opens on it alone.
pub(crate) fn pick(s: &mut State, item: &Item) {
    let what = match item {
        Item::Tool(t) => {
            s.tool = *t;
            return;
        }
        Item::Kind(k) => (*k).to_string(),
        Item::Filter(f) => (*f).to_string(),
        Item::Plugin(p) => format!("{}{p}", adjust::PLUGIN),
    };
    s.actions
        .push(Action::Other(format!("{}: {what}", adjust::OPEN)));
}

/// The Adjust button: opens the list, or puts it away.
pub fn toggle(f: &mut Frame, button: Rect) {
    f.toggle_popover(LIST, button);
}

/// The Adjust panel's "‹ Adjustments": the list again, from the button.
pub fn reopen(f: &mut Frame) {
    if let Some(b) = f.rect_of(BUTTON) {
        f.open(LIST, b.x, b.bottom());
    }
}

/// The list, if open.
pub fn draw(f: &mut Frame, s: &mut State) {
    if !f.is_open(LIST) {
        return;
    }
    let Some(anchor) = f.rect_of(BUTTON) else {
        f.close();
        return;
    };
    let cols = columns(s);
    let tallest = cols.iter().map(|c| column_h(c)).fold(0.0, f32::max);
    let h = PAD * 2.0 + TITLE_H + 12.0 + tallest;
    let win = f.window();
    let w = W.min(win.w - 16.0);
    let r = krayumi_ui::ui::popover_place(win, anchor, w, h).rect;
    let mut picked: Option<Item> = None;
    f.popover_at(LIST, anchor, w, h, |f| {
        let t = f.theme();
        f.name_rect("window/Adjustments", r);
        let x0 = r.x + PAD;
        let y0 = r.y + PAD;
        let l = f.lay_out(
            "Adjustments",
            &Style::display(22.0, t.ink).weight(800),
            None,
        );
        f.put_text(&l, x0 + 2.0, y0 + (TITLE_H - l.height) / 2.0);
        let cw = (r.w - PAD * 2.0 - COL_GAP * 2.0) / 3.0;
        let top = y0 + TITLE_H + 12.0;
        let body = Rect::new(x0, top, r.w - PAD * 2.0, (r.bottom() - PAD - top).max(0.0));
        crate::shell::panel::list(
            f,
            "adjust-list/body",
            body,
            |_, _| tallest,
            |f, lr| {
                for (ci, col) in cols.iter().enumerate() {
                    let x = lr.x + ci as f32 * (cw + COL_GAP);
                    let mut y = lr.y;
                    for g in col {
                        let hl = f.lay_out(
                            &g.head.to_uppercase(),
                            &Style::body(11.0, t.subtle).weight(700),
                            None,
                        );
                        f.put_text(&hl, x + 4.0, y + HEAD_H - 7.0 - hl.height);
                        y += HEAD_H;
                        let gh = g.rows.len() as f32 * ROW_H;
                        f.put(Quad::rect(x, y, cw, gh, alpha(t.ink, 0.05)).radius(12.0));
                        for (k, (name, item)) in g.rows.iter().enumerate() {
                            let rr = Rect::new(x, y + k as f32 * ROW_H, cw, ROW_H);
                            if k > 0 {
                                f.put(Quad::rect(rr.x + 12.0, rr.y, rr.w - 12.0, 1.0, t.line));
                            }
                            let wname = format!("adjust-list/{name}");
                            let res = f.interact(id(&wname), rr);
                            f.describe(&wname, krayumi_ui::a11y::Role::Button, name);
                            if res.hovered {
                                f.put(
                                    Quad::rect(rr.x, rr.y, rr.w, rr.h, alpha(t.ink, 0.06))
                                        .radius(8.0),
                                );
                            }
                            let nl = f.lay_out(
                                name,
                                &Style::body(13.0, t.ink).weight(600),
                                Some(rr.w - 20.0),
                            );
                            f.put_text(&nl, rr.x + 12.0, rr.y + (ROW_H - nl.height) / 2.0);
                            if res.clicked {
                                picked = Some(item.clone());
                            }
                        }
                        y += gh + GROUP_GAP;
                    }
                }
            },
        );
    });
    if let Some(item) = picked {
        f.close();
        pick(s, &item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1149's Done when: every adjustment and every filter is in the list, once.
    #[test]
    fn every_adjustment_and_filter_is_listed_once() {
        let s = State::demo();
        let all: Vec<Item> = columns(&s)
            .into_iter()
            .flatten()
            .flat_map(|g| g.rows.into_iter().map(|(_, i)| i))
            .collect();
        for k in KINDS.into_iter().filter(|k| *k != "Filters") {
            let n = all.iter().filter(|i| **i == Item::Kind(k)).count();
            assert_eq!(n, 1, "{k}");
        }
        for (fid, name) in FILTERS {
            let n = all.iter().filter(|i| **i == Item::Filter(fid)).count();
            assert_eq!(n, 1, "{name}");
        }
        // names: each row's own (a row's name is its widget's)
        let mut names: Vec<String> = columns(&s)
            .into_iter()
            .flatten()
            .flat_map(|g| g.rows.into_iter().map(|(n, _)| n))
            .collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "two rows with one name");
    }

    /// Picking one opens the panel on it alone; a tool is picked as a tool.
    #[test]
    fn picking_opens_that_one() {
        let mut s = State::demo();
        pick(&mut s, &Item::Filter("motion"));
        assert!(
            s.actions.iter().any(
                |a| matches!(a, Action::Other(x) if *x == format!("{}: motion", adjust::OPEN))
            )
        );
        pick(&mut s, &Item::Tool(Tool::Liquify));
        assert_eq!(s.tool, Tool::Liquify);
    }

    /// No column needs scrolling at 900 px high.
    #[test]
    fn it_fits_at_900_high() {
        let s = State::demo();
        let tallest = columns(&s).iter().map(|c| column_h(c)).fold(0.0, f32::max);
        let h = PAD * 2.0 + TITLE_H + 12.0 + tallest;
        assert!(h < 900.0 - 120.0, "{h}");
    }
}
