//! Simple and Studio modes (S19-T13, #642). Simple mode is for learners: a short tool rail
//! (brush, eraser, smudge, fill, select, transform, eyedropper), one panel tab with the
//! colour and the layers together beside the brushes, and Help and tours that only talk
//! about what's shown. Studio mode is everything, as before.
//!
//! Simple mode only hides things: every shortcut still works, workspaces, settings and
//! projects are untouched, and switching back (the header's Simple | Studio switch, or
//! Settings › Features) brings everything back at once. The first-run setup asks which to
//! start in.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::settings::Settings;
use crate::shell::header::mix;
use crate::shell::tour::{Step, Target, Wait};
use crate::state::{State, Tool};

/// The tools on Simple mode's rail, in its order.
pub const SIMPLE_TOOLS: [Tool; 7] = [
    Tool::Brush,
    Tool::Eraser,
    Tool::Smudge,
    Tool::Fill,
    Tool::Select,
    Tool::Transform,
    Tool::Eyedropper,
];

/// The panel tabs Simple mode keeps: the brushes, and the layer tab, which shows the colour
/// above the layers.
pub const SIMPLE_TABS: [&str; 2] = ["Brushes", "Layer"];

/// The help entries of the tools Simple mode leaves off its rail.
pub const HIDDEN_HELP: [&str; 13] = [
    "tool.lasso-fill",
    "tool.wand",
    "tool.liquify",
    "tool.clone",
    "tool.spot-heal",
    "tool.patch",
    "tool.gradient",
    "tool.pen",
    "tool.measure",
    "tool.select-line",
    "tool.line-correction",
    "tool.text",
    "tool.shape",
];

/// The header switch's two halves.
pub const SIMPLE: &str = "Simple";
pub const STUDIO: &str = "Studio";

/// Is Simple mode on?
pub fn simple(st: &Settings) -> bool {
    st.simple_mode
}

/// Switches to Simple (`true`) or Studio mode. The tool in hand, if Simple mode has no
/// button for it, goes back to the brush.
pub fn set(s: &mut State, want: bool) {
    if s.settings.simple_mode == want {
        return;
    }
    s.settings.simple_mode = want;
    if want && !SIMPLE_TOOLS.contains(&s.tool) {
        s.tool = Tool::Brush;
    }
    crate::shell::tour::did(s, if want { "mode:simple" } else { "mode:studio" });
}

/// Is the tool on the rail? (Its key works either way.)
pub fn on_rail(st: &Settings, t: Tool) -> bool {
    !simple(st) || SIMPLE_TOOLS.contains(&t)
}

/// Is the panel tab `name` shown (in the bar or as a floating card)?
pub fn tab_shown(st: &Settings, name: &str) -> bool {
    !simple(st) || SIMPLE_TABS.contains(&name)
}

/// The help entries Simple mode hides (none in Studio mode).
pub fn hidden_help(st: &Settings) -> &'static [&'static str] {
    if simple(st) { &HIDDEN_HELP } else { &[] }
}

/// A tool's button name on the rail ("tools/<name>"), when it's one Simple mode hides.
fn hidden_tool_element(e: &str) -> bool {
    e.strip_prefix("tools/").is_some_and(|name| {
        crate::shell::tools::ALL_TOOLS
            .iter()
            .any(|t| crate::shell::tools::tool_info(*t).0 == name && !SIMPLE_TOOLS.contains(t))
    })
}

/// Does the step need something Simple mode hides (a tool off the rail, a hidden tab)?
pub fn step_hidden(st: &Settings, step: &Step) -> bool {
    if !simple(st) {
        return false;
    }
    let target = match &step.target {
        Target::Element(e) => hidden_tool_element(e),
        Target::PanelTab(l) => !tab_shown(st, l),
        _ => false,
    };
    let wait = match &step.wait {
        Wait::Tool(t) => !SIMPLE_TOOLS.contains(t),
        Wait::PanelTab(l) | Wait::OpenedTab(l) => !tab_shown(st, l),
        _ => false,
    };
    target || wait
}

/// A tour's steps as the mode shows them: in Simple mode, the steps about what's hidden
/// are left out.
pub fn tour_steps(st: &Settings, steps: Vec<Step>) -> Vec<Step> {
    if !simple(st) {
        return steps;
    }
    let kept: Vec<Step> = steps
        .iter()
        .filter(|x| !step_hidden(st, x))
        .cloned()
        .collect();
    // (a tour that's all about hidden things: shown whole rather than empty)
    if kept.is_empty() { steps } else { kept }
}

/// Simple's and Studio's icons (one easy stroke; the full set of sliders).
pub const SIMPLE_ICON: &str = "M4 18c3-7 9-11 16-12";
pub const STUDIO_ICON: &str =
    "M4 21v-7 M4 10V3 M12 21v-9 M12 8V3 M20 21v-5 M20 12V3 M1 14h6 M9 8h6 M17 16h6";
/// A button of the icon switch (the canvas-first interface's top bar).
pub const ICON_B: f32 = 36.0;

/// The icon switch's width: two icon buttons in a pill.
pub fn icon_switch_width() -> f32 {
    2.0 * ICON_B + 8.0
}

/// Simple | Studio as two icons in `r` (the canvas-first interface's top bar, on the right):
/// the one in use filled; their names as tooltips.
pub fn icon_switch(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    let simple_now = simple(&s.settings);
    let mut pick = None;
    for (i, (name, label, icon, is_simple)) in [
        ("header/mode/simple", SIMPLE, SIMPLE_ICON, true),
        ("header/mode/studio", STUDIO, STUDIO_ICON, false),
    ]
    .into_iter()
    .enumerate()
    {
        let b = Rect::new(
            r.x + 4.0 + i as f32 * ICON_B,
            r.y + (r.h - ICON_B) / 2.0,
            ICON_B,
            ICON_B,
        );
        let wid = id(name);
        let res = f.interact(wid, b);
        f.describe(name, krayumi_ui::a11y::Role::Tab, &format!("{label} mode"));
        let on = simple_now == is_simple;
        if let Some(n) = f.node(wid) {
            n.selected = Some(on);
        }
        let (bg, fg) = if on {
            (t.ink, t.on_ink)
        } else if res.hovered || res.held {
            (alpha(t.ink, 0.08), t.ink)
        } else {
            ([0.0; 4], mix(t.ink, t.card, 0.3))
        };
        f.put(Quad::rect(b.x, b.y, b.w, b.h, bg).radius(ICON_B / 2.0));
        f.icon(
            icon,
            b.x + (b.w - 18.0) / 2.0,
            b.y + (b.h - 18.0) / 2.0,
            18.0,
            fg,
        );
        if res.hovered {
            f.tooltip(wid, &format!("{label} mode"), b);
        }
        if res.clicked && !on {
            pick = Some(is_simple);
        }
    }
    if let Some(to_simple) = pick {
        set(s, to_simple);
    }
}

/// The header's Simple | Studio switch's width.
pub fn switch_width(f: &mut Frame) -> f32 {
    let style = krayumi_ui::text::Style::body(13.0, [0.0; 4]).weight(600);
    let a = f.lay_out(SIMPLE, &style, None).width;
    let b = f.lay_out(STUDIO, &style, None).width;
    a + b + 2.0 * 24.0 + 8.0
}

/// The header's Simple | Studio switch in `r`.
pub fn switch(f: &mut Frame, r: Rect, s: &mut State) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.08)).radius(14.0));
    let style = |c| krayumi_ui::text::Style::body(13.0, c).weight(600);
    let simple_now = simple(&s.settings);
    let mut x = r.x + 4.0;
    let mut pick = None;
    for (name, label, is_simple) in [
        ("header/mode/simple", SIMPLE, true),
        ("header/mode/studio", STUDIO, false),
    ] {
        let w = f.lay_out(label, &style(t.ink), None).width + 24.0;
        let b = Rect::new(x, r.y + 4.0, w, r.h - 8.0);
        x += w;
        let wid = id(name);
        let res = f.interact(wid, b);
        f.describe(name, krayumi_ui::a11y::Role::Tab, &format!("{label} mode"));
        let on = simple_now == is_simple;
        if let Some(n) = f.node(wid) {
            n.selected = Some(on);
        }
        let (bg, fg) = if on {
            (t.ink, t.on_ink)
        } else if res.hovered || res.held {
            (alpha(t.card, 0.7), t.ink)
        } else {
            (alpha(t.card, 0.0), mix(t.ink, t.card, 0.3))
        };
        f.put(Quad::rect(b.x, b.y, b.w, b.h, bg).radius(10.0));
        let l = f.lay_out(label, &style(fg), None);
        f.put_text(
            &l,
            b.x + (b.w - l.width) / 2.0,
            b.y + (b.h - l.height) / 2.0,
        );
        if res.hovered {
            let tip = if is_simple {
                "Simple mode: only the core tools and one panel. Nothing is lost."
            } else {
                "Studio mode: every tool and panel."
            };
            f.tooltip(wid, tip, b);
        }
        if res.clicked {
            pick = Some(is_simple);
        }
    }
    if let Some(want) = pick {
        set(s, want);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_mode_hides_nothing() {
        let st = Settings::default();
        assert!(!simple(&st));
        for t in crate::shell::tools::ALL_TOOLS {
            assert!(on_rail(&st, t));
        }
        assert!(tab_shown(&st, "History"));
        assert!(hidden_help(&st).is_empty());
    }

    #[test]
    fn simple_mode_keeps_the_core_tools_and_one_panel() {
        let st = Settings {
            simple_mode: true,
            ..Settings::default()
        };
        for t in SIMPLE_TOOLS {
            assert!(on_rail(&st, t));
        }
        assert!(!on_rail(&st, Tool::Gradient));
        assert!(!on_rail(&st, Tool::Pen));
        assert!(tab_shown(&st, "Brushes"));
        assert!(tab_shown(&st, "Layer"));
        assert!(!tab_shown(&st, "History"));
        assert!(!tab_shown(&st, "Sheet"));
        assert!(!tab_shown(&st, "Colour"));
        assert!(hidden_help(&st).contains(&"tool.gradient"));
        assert!(!hidden_help(&st).contains(&"tool.brush"));
    }

    #[test]
    fn the_mode_is_kept_in_settings() {
        let st = Settings {
            simple_mode: true,
            ..Settings::default()
        };
        assert!(Settings::parse(&st.to_json()).simple_mode);
        // (settings from before the switch: Studio, as they were)
        assert!(!Settings::parse(r#"{"theme":"dark"}"#).simple_mode);
    }

    #[test]
    fn every_hidden_help_id_is_an_entry() {
        let cat = crate::shell::help::catalogue();
        for x in HIDDEN_HELP {
            assert!(cat.get(x).is_some(), "{x} is a help entry");
        }
    }

    #[test]
    fn tours_in_simple_mode_skip_the_hidden_steps() {
        let st = Settings {
            simple_mode: true,
            ..Settings::default()
        };
        for tour in crate::shell::tour::TOURS {
            let all = (tour.steps)();
            let kept = tour_steps(&st, all.clone());
            assert!(!kept.is_empty(), "{} keeps a step", tour.id);
            if kept.len() < all.len() {
                assert!(kept.iter().all(|x| !step_hidden(&st, x)), "{}", tour.id);
            }
        }
        // (Studio: every step)
        let studio = Settings::default();
        let all = (crate::shell::tour::TOURS[0].steps)();
        assert_eq!(tour_steps(&studio, all.clone()).len(), all.len());
    }
}
