//! The canvas-first interface (S18-T51, #667, direction A: "four quiet corners"): the whole
//! window is the canvas, and the controls sit in small clusters at its edges.
//!
//! - **Top left:** the start page, the project menu (File, with View and Help one level in,
//!   and Draw together and Report a bug), then Adjust, Select and Transform.
//! - **Top centre:** the mode chip (the workspaces: Draw, Animate, Colour, Review and the
//!   person's own) and the Simple | Studio switch.
//! - **Top right:** Tools (a menu of every tool), Brushes, Eraser, Layers and the colour:
//!   Brushes, Layers and Colour open the side panel's cards, floating under the corner.
//! - **Left edge:** brush size, the eyedropper, opacity, undo and redo.
//! - **Bottom right:** the zoom (a click fits the canvas) and Help.
//! - **Bottom:** the mode's strip (the timeline in Animate, the player in Review), over the
//!   canvas.
//!
//! Everything else is where it was: menus by touch-and-hold or right-click on the canvas,
//! cards over the canvas, every shortcut. Settings › Features switches back to the classic
//! header, rail and panel.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::engine::brushes as br;
use crate::shell::engine::files;
use crate::shell::header;
use crate::shell::panel;
use crate::shell::tools::{ALL_TOOLS, tool_info};
use crate::state::{Action, State, Tool, Workspace};

/// The corners' menus.
pub const PROJECT_MENU: &str = "corners/project";
pub const MODE_MENU: &str = "corners/mode";
pub const TOOLS_MENU: &str = "corners/tools";

/// The project menu's own items (beside the File menu's).
pub const VIEW_SUB: &str = "View";
pub const HELP_SUB: &str = "Help";
pub const TOGETHER: &str = "Draw together…";
pub const BUG: &str = "Report a bug…";
pub const CUSTOMISE: &str = "Customise modes…";

const M: f32 = 16.0;
const B: f32 = 40.0;
const PAD: f32 = 4.0;
/// The left edge's width and where it starts.
const EDGE_W: f32 = 52.0;
const EDGE_TOP: f32 = 226.0;
const SLIDER_H: f32 = 150.0;

const ADJUST: &str =
    "M4 21v-7 M4 10V3 M12 21v-9 M12 8V3 M20 21v-5 M20 12V3 M2 14h4 M10 8h4 M18 16h4";
const LAYERS: &str = "M12.8 2.4a2 2 0 0 0-1.6 0L2.6 6.3a1 1 0 0 0 0 1.8l8.6 3.9a2 2 0 0 0 1.6 0l8.6-3.9a1 1 0 0 0 0-1.8z M2 12.5l9.2 4.2a2 2 0 0 0 1.6 0l9.2-4.2 M2 17.5l9.2 4.2a2 2 0 0 0 1.6 0l9.2-4.2";
const BRUSHES: &str = "M18.4 3.6a2 2 0 0 1 2.9 2.9L13 14.8 10.2 12z M10.2 12c-2.4 0-4.2 1.6-4.2 4 0 1.3-.7 2.3-2.5 2.6 1.1 1.5 2.9 2.1 4.5 2.1 2.9 0 5-2 5-4.9";
const UNDO: &str = "M9 14L4 9l5-5 M4 9h10.5a5.5 5.5 0 0 1 0 11H11";
const REDO: &str = "M15 14l5-5-5-5 M20 9H9.5a5.5 5.5 0 0 0 0 11H13";
const CHEVRON: &str = "M6 9l6 6 6-6";

/// Where the regions go in the canvas-first interface: the canvas is the whole window; the
/// mode's strip floats over its foot (none in Draw).
pub fn regions(
    width: f32,
    height: f32,
    w: Workspace,
    l: &crate::settings::Layout,
) -> crate::shell::layout::Regions {
    let win = Rect::new(0.0, 0.0, width, height);
    let sh = match w {
        Workspace::Draw => 0.0,
        _ if !l.bottom => 0.0,
        w if w.has_timeline() => crate::shell::layout::strip_height(w).min(height * 0.4),
        w => crate::shell::layout::strip_height(w),
    };
    // (the timeline clears the left edge; the other strips run edge to edge)
    let left = if w.has_timeline() {
        M + EDGE_W + 16.0
    } else {
        M
    };
    let strip = if sh > 0.0 {
        Rect::new(left, height - M - sh, (width - left - M).max(0.0), sh)
    } else {
        Rect::new(0.0, height, width, 0.0)
    };
    crate::shell::layout::Regions {
        header: Rect::new(0.0, 0.0, width, 0.0),
        tools: None,
        canvas: win,
        panel: Rect::new(width, 0.0, 0.0, height),
        strip,
    }
}

/// A cluster's frosted card.
fn cluster(f: &mut Frame, r: Rect, radius: f32) {
    let t = f.theme();
    f.block(r);
    f.put(
        Quad::rect(r.x, r.y + 1.0, r.w, r.h, alpha(t.ink, 0.10))
            .radius(radius)
            .shadow(3.0),
    );
    f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.card, 0.94)).radius(radius));
}

/// An icon button; `on`: drawn dark (its card or mode is open). Whether it was pressed.
fn icon(
    f: &mut Frame,
    name: &str,
    r: Rect,
    path: &str,
    tip: &str,
    on: bool,
    enabled: bool,
) -> bool {
    let t = f.theme();
    let wid = id(name);
    let res = f.interact(wid, r);
    f.describe(name, krayumi_ui::a11y::Role::Button, tip);
    let (bg, fg) = if on {
        (t.ink, t.on_ink)
    } else if res.hovered || res.held {
        (alpha(t.ink, 0.08), t.ink)
    } else {
        ([0.0; 4], if enabled { t.ink } else { alpha(t.ink, 0.35) })
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(12.0));
    let k = 20.0;
    f.icon(path, r.x + (r.w - k) / 2.0, r.y + (r.h - k) / 2.0, k, fg);
    if res.hovered {
        f.tooltip(wid, tip, r);
    }
    enabled && res.clicked
}

/// A card of the side panel's (Brushes, Colour, Layer): shown floating under the top right
/// corner, or put away.
fn toggle_card(s: &mut State, tab: &str, x: f32, y: f32) {
    if panel::floated(s).iter().any(|t| t == tab) {
        panel::dock_tab(s, tab);
    } else {
        panel::float_tab(s, tab, x, y);
    }
}

fn card_open(s: &State, tab: &str) -> bool {
    panel::floated(s).iter().any(|t| t == tab)
}

/// The corners, over the canvas (after it and its cards, before the windows).
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    s.header.title = s.project.name.clone();
    s.header.subtitle = s.project.subtitle(&s.cut_name);
    let t = f.theme();
    let review = s.workspace == Workspace::Review;

    // ---- top left: start page, project, Adjust, Select, Transform ----
    let name = if s.project.name.trim().is_empty() {
        "Untitled".to_string()
    } else {
        s.project.name.clone()
    };
    let label = Style::body(15.0, t.ink).weight(600);
    let nl = f.lay_out(&name, &label, Some(260.0));
    let pw = nl.width.min(260.0) + 8.0 + 16.0 + 18.0;
    let tools_w = if review { 0.0 } else { 1.0 + 8.0 + 3.0 * B };
    let tl = Rect::new(M, M, PAD * 2.0 + B + 4.0 + pw + tools_w, B + PAD * 2.0);
    let mut open_project = None;
    f.overlay(|f| {
        cluster(f, tl, 16.0);
        let mut x = tl.x + PAD;
        let y = tl.y + PAD;
        // the start page (the coral mark)
        let mark = Rect::new(x, y, B, B);
        let res = f.interact(id("corners/start"), mark);
        f.describe(
            "corners/start",
            krayumi_ui::a11y::Role::Button,
            "Start page",
        );
        f.put(Quad::rect(mark.x, mark.y, B, B, t.coral).radius(12.0));
        f.icon(
            header::PENCIL,
            mark.x + 10.0,
            mark.y + 10.0,
            20.0,
            t.on_coral,
        );
        if res.hovered {
            f.tooltip(id("corners/start"), "Start page", mark);
        }
        if res.clicked {
            s.home.show_from_studio();
        }
        x += B + 4.0;
        // the project menu
        let pr = Rect::new(x, y, pw, B);
        let res = f.interact(id("corners/project"), pr);
        f.describe(
            "corners/project",
            krayumi_ui::a11y::Role::Button,
            "Project menu",
        );
        let open = f.is_open(PROJECT_MENU);
        let (bg, fg) = if open {
            (t.ink, t.on_ink)
        } else if res.hovered || res.held {
            (alpha(t.ink, 0.08), t.ink)
        } else {
            ([0.0; 4], t.ink)
        };
        f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, bg).radius(12.0));
        let nl = f.lay_out(&name, &Style::body(15.0, fg).weight(600), Some(260.0));
        f.put_text(&nl, pr.x + 10.0, pr.y + (B - nl.height) / 2.0);
        f.icon(CHEVRON, pr.right() - 24.0, pr.y + 12.0, 16.0, fg);
        if res.hovered {
            f.tooltip(id("corners/project"), &s.header.subtitle.clone(), pr);
        }
        if res.clicked && !open {
            open_project = Some((pr.x, pr.bottom() + 6.0));
        }
        x += pw;
        if !review {
            x += 4.0;
            f.put(Quad::rect(x, y + 8.0, 1.0, B - 16.0, t.line));
            x += 5.0;
            let adjusting = s.adjust.is_some();
            if icon(
                f,
                "corners/adjust",
                Rect::new(x, y, B, B),
                ADJUST,
                "Adjust (Ctrl+U)",
                adjusting,
                true,
            ) {
                s.actions
                    .push(Action::Other(crate::shell::engine::adjust::OPEN.into()));
            }
            x += B;
            let sel = s.tool == Tool::Select;
            if icon(
                f,
                "corners/select",
                Rect::new(x, y, B, B),
                tool_info(Tool::Select).2,
                "Select (M)",
                sel,
                true,
            ) {
                s.tool = Tool::Select;
            }
            x += B;
            let tr = s.tool == Tool::Transform;
            if icon(
                f,
                "corners/transform",
                Rect::new(x, y, B, B),
                tool_info(Tool::Transform).2,
                "Transform (V)",
                tr,
                true,
            ) {
                s.tool = Tool::Transform;
            }
        }
    });
    if let Some((x, y)) = open_project {
        f.open(PROJECT_MENU, x, y);
    }

    // ---- top centre: the mode chip, Simple | Studio ----
    let mode_name = s
        .settings
        .workspaces
        .iter()
        .find(|w| w.id == s.settings.workspace)
        .map_or_else(|| s.workspace.name().to_string(), |w| w.name.clone());
    let ml = f.lay_out(
        &mode_name,
        &Style::body(14.0, t.ink).weight(600),
        Some(200.0),
    );
    let mw = ml.width.min(200.0) + 28.0 + 18.0;
    let sw = crate::shell::mode::switch_width(f);
    let all = mw + 8.0 + sw;
    let cx = win.x + win.w / 2.0;
    let chip = Rect::new(cx - all / 2.0, M, mw, B);
    let mut open_mode = None;
    f.overlay(|f| {
        cluster(f, chip, B / 2.0);
        let res = f.interact(id("corners/mode"), chip);
        f.describe(
            "corners/mode",
            krayumi_ui::a11y::Role::Button,
            &format!("Mode: {mode_name}"),
        );
        let open = f.is_open(MODE_MENU);
        let (bg, fg) = if open {
            (t.ink, t.on_ink)
        } else if res.hovered {
            (alpha(t.ink, 0.08), t.ink)
        } else {
            ([0.0; 4], t.ink)
        };
        f.put(Quad::rect(chip.x, chip.y, chip.w, chip.h, bg).radius(B / 2.0));
        let ml = f.lay_out(&mode_name, &Style::body(14.0, fg).weight(600), Some(200.0));
        f.put_text(&ml, chip.x + 14.0, chip.y + (B - ml.height) / 2.0);
        f.icon(CHEVRON, chip.right() - 28.0, chip.y + 13.0, 14.0, fg);
        if res.clicked && !open {
            open_mode = Some((chip.x, chip.bottom() + 6.0));
        }
        let sr = Rect::new(chip.right() + 8.0, M, sw, B);
        cluster(f, sr, 14.0);
        crate::shell::mode::switch(f, sr, s);
    });
    if let Some((x, y)) = open_mode {
        f.open(MODE_MENU, x, y);
    }

    // ---- top right: Tools, Brushes, Eraser, Layers, the colour ----
    if !review {
        let n = 5.0;
        let tr = Rect::new(
            win.right() - M - (PAD * 2.0 + n * B),
            M,
            PAD * 2.0 + n * B,
            B + PAD * 2.0,
        );
        let card_x = (win.right() - M - panel::CARD_W).max(win.x + M);
        let card_y = tr.bottom() + 8.0;
        let mut open_tools = None;
        f.overlay(|f| {
            cluster(f, tr, 16.0);
            let mut x = tr.x + PAD;
            let y = tr.y + PAD;
            let open = f.is_open(TOOLS_MENU);
            let (_, _, path) = tool_info(s.tool);
            if icon(
                f,
                "corners/tools",
                Rect::new(x, y, B, B),
                path,
                "Tools: every tool",
                open,
                true,
            ) && !open
            {
                open_tools = Some((x, y + B + 6.0));
            }
            x += B;
            let on = card_open(s, "Brushes");
            if icon(
                f,
                "corners/brushes",
                Rect::new(x, y, B, B),
                BRUSHES,
                "Brushes",
                on,
                true,
            ) {
                toggle_card(s, "Brushes", card_x, card_y);
            }
            x += B;
            let er = s.tool == Tool::Eraser;
            if icon(
                f,
                "corners/eraser",
                Rect::new(x, y, B, B),
                tool_info(Tool::Eraser).2,
                "Eraser (E)",
                er,
                true,
            ) {
                s.tool = if er { Tool::Brush } else { Tool::Eraser };
            }
            x += B;
            let on = card_open(s, "Layer");
            if icon(
                f,
                "corners/layers",
                Rect::new(x, y, B, B),
                LAYERS,
                "Layers",
                on,
                true,
            ) {
                toggle_card(s, "Layer", card_x, card_y);
            }
            x += B;
            // the colour: its swatch
            let cr = Rect::new(x, y, B, B);
            let res = f.interact(id("corners/colour"), cr);
            f.describe("corners/colour", krayumi_ui::a11y::Role::Button, "Colour");
            let on = card_open(s, "Colour");
            if on || res.hovered {
                f.put(
                    Quad::rect(
                        cr.x,
                        cr.y,
                        B,
                        B,
                        if on { t.ink } else { alpha(t.ink, 0.08) },
                    )
                    .radius(12.0),
                );
            }
            let c = s.colour;
            f.put(
                Quad::rect(cr.x + 6.0, cr.y + 6.0, 28.0, 28.0, [c[0], c[1], c[2], 1.0])
                    .radius(14.0)
                    .border(2.0, t.card),
            );
            if res.hovered {
                f.tooltip(id("corners/colour"), "Colour", cr);
            }
            if res.clicked {
                toggle_card(s, "Colour", card_x, card_y);
            }
        });
        if let Some((x, y)) = open_tools {
            f.open(TOOLS_MENU, x - 200.0, y);
        }

        // ---- left edge: size, eyedropper, opacity, undo, redo ----
        let er = Rect::new(
            M,
            EDGE_TOP,
            EDGE_W,
            12.0 * 2.0 + 2.0 * SLIDER_H + 3.0 * 22.0 + 36.0 + 4.0 * 10.0 + 1.0 + 2.0 * 36.0 + 10.0,
        );
        if er.bottom() < win.bottom() - M {
            f.overlay(|f| {
                cluster(f, er, EDGE_W / 2.0);
                let cxe = er.x + EDGE_W / 2.0;
                let mut y = er.y + 12.0;
                // size: log2 of the brush's own size
                let lo = br::SIZE_MIN.log2();
                let hi = s.settings.max_brush_size.log2();
                let v = br::slider_of(s);
                if let Some(nv) = vslider(
                    f,
                    "corners/size",
                    Rect::new(cxe - 13.0, y, 26.0, SLIDER_H),
                    (v - lo) / (hi - lo).max(0.01),
                ) {
                    br::set_from_slider(s, lo + nv * (hi - lo));
                }
                f.describe("corners/size", krayumi_ui::a11y::Role::Slider, "Brush size");
                y += SLIDER_H + 4.0;
                small(f, &br::size_text(s.brush_px()), cxe, y);
                y += 22.0;
                let pick = s.tool == Tool::Eyedropper;
                if icon(
                    f,
                    "corners/eyedropper",
                    Rect::new(cxe - 18.0, y, 36.0, 36.0),
                    tool_info(Tool::Eyedropper).2,
                    "Eyedropper (I)",
                    pick,
                    true,
                ) {
                    s.tool = Tool::Eyedropper;
                }
                y += 36.0 + 10.0;
                let lo = br::OPACITY_MIN * 100.0;
                let op = s.panel.opacity;
                if let Some(nv) = vslider(
                    f,
                    "corners/opacity",
                    Rect::new(cxe - 13.0, y, 26.0, SLIDER_H),
                    (op - lo) / (100.0 - lo),
                ) {
                    s.panel.opacity = (lo + nv * (100.0 - lo)).round().clamp(lo, 100.0);
                }
                f.describe("corners/opacity", krayumi_ui::a11y::Role::Slider, "Opacity");
                y += SLIDER_H + 4.0;
                small(f, &format!("{}%", s.panel.opacity.round()), cxe, y);
                y += 22.0 + 6.0;
                f.put(Quad::rect(cxe - 14.0, y, 28.0, 1.0, t.line));
                y += 8.0;
                if icon(
                    f,
                    "corners/undo",
                    Rect::new(cxe - 18.0, y, 36.0, 36.0),
                    UNDO,
                    "Undo (Ctrl+Z)",
                    false,
                    s.can_undo,
                ) {
                    s.actions.push(Action::Undo);
                }
                y += 36.0;
                if icon(
                    f,
                    "corners/redo",
                    Rect::new(cxe - 18.0, y, 36.0, 36.0),
                    REDO,
                    "Redo (Ctrl+Shift+Z)",
                    false,
                    s.can_redo,
                ) {
                    s.actions.push(Action::Redo);
                }
            });
        }
    }

    // ---- bottom right: the zoom and Help (above the mode's strip) ----
    let strip_top = if s.workspace == Workspace::Draw || !s.settings.layout.bottom {
        win.bottom()
    } else {
        win.bottom() - M - crate::shell::layout::strip_height(s.workspace).min(win.h * 0.4)
    };
    let zt = format!("{}%", (s.view.zoom * 100.0).round());
    let zl = f.lay_out(&zt, &Style::body(13.0, t.ink).weight(600), None);
    let zr = Rect::new(
        win.right() - M - 36.0 - 6.0 - (zl.width + 24.0),
        strip_top - M - 36.0,
        zl.width + 24.0,
        36.0,
    );
    let hr = Rect::new(win.right() - M - 36.0, zr.y, 36.0, 36.0);
    let mut open_help = None;
    f.overlay(|f| {
        cluster(f, zr, 18.0);
        let res = f.interact(id("corners/zoom"), zr);
        f.describe(
            "corners/zoom",
            krayumi_ui::a11y::Role::Button,
            "Zoom: fit the canvas",
        );
        f.put_text(&zl, zr.x + 12.0, zr.y + (36.0 - zl.height) / 2.0);
        if res.hovered {
            f.tooltip(id("corners/zoom"), "Fit the canvas (0)", zr);
        }
        if res.clicked {
            s.header.view_item = Some("Fit to window".into());
        }
        cluster(f, hr, 18.0);
        let res = f.interact(id("corners/help"), hr);
        f.describe("corners/help", krayumi_ui::a11y::Role::Button, "Help");
        let ql = f.lay_out("?", &Style::body(15.0, t.ink).weight(700), None);
        f.put_text(
            &ql,
            hr.x + (36.0 - ql.width) / 2.0,
            hr.y + (36.0 - ql.height) / 2.0,
        );
        if res.hovered {
            f.tooltip(id("corners/help"), "Help (F1)", hr);
        }
        if res.clicked {
            // (the menu opens upwards, its foot over the button)
            let n = header::HELP_ITEMS.len() as f32;
            open_help = Some((hr.right() - 260.0, (hr.y - 8.0 - n * 32.0).max(M)));
        }
    });
    if let Some((x, y)) = open_help {
        f.open(header::HELP_MENU, x, y);
    }

    menus(f, s);
}

/// A vertical slider (its value 0–1, the top 1): the new value while it's dragged.
fn vslider(f: &mut Frame, name: &str, r: Rect, v: f32) -> Option<f32> {
    let t = f.theme();
    let v = v.clamp(0.0, 1.0);
    let res = f.interact(id(name), r);
    let track = Rect::new(r.x + r.w / 2.0 - 4.0, r.y, 8.0, r.h);
    f.put(Quad::rect(track.x, track.y, track.w, track.h, alpha(t.ink, 0.10)).radius(4.0));
    let fill = r.h * v;
    f.put(Quad::rect(track.x, track.bottom() - fill, track.w, fill, t.ink).radius(4.0));
    let ky = (track.bottom() - fill - 9.0).clamp(r.y - 2.0, r.bottom() - 16.0);
    f.put(
        Quad::rect(r.x, ky, r.w, 18.0, t.card)
            .radius(9.0)
            .border(1.5, t.ink),
    );
    if res.held {
        let p = f.pointer();
        let nv = ((r.bottom() - p.y) / r.h).clamp(0.0, 1.0);
        if (nv - v).abs() > 1e-4 {
            return Some(nv);
        }
    }
    None
}

/// A small centred label under a slider.
fn small(f: &mut Frame, text: &str, cx: f32, y: f32) {
    let t = f.theme();
    let l = f.lay_out(
        text,
        &Style::body(11.0, alpha(t.ink, 0.72)).weight(600),
        None,
    );
    f.put_text(&l, cx - l.width / 2.0, y);
}

/// The corners' menus, and what's picked in them; the header's File, View and Help menus
/// (Help opens from "?").
fn menus(f: &mut Frame, s: &mut State) {
    // the project menu: File's items, the recent files, View and Help one level in
    let recent = s.project.recent.clone();
    let has_file = s.project.path.is_some();
    let together = crate::shell::features::on(&s.settings, crate::shell::features::TOGETHER)
        || s.together.info.is_some();
    let view: Vec<(&str, &str)> = header::VIEW_ITEMS
        .iter()
        .filter(|(t, _)| !t.is_empty())
        .copied()
        .collect();
    let help: Vec<(&str, &str)> = header::HELP_ITEMS
        .iter()
        .filter(|(t, _)| !t.is_empty())
        .copied()
        .collect();
    let mut recent_picked = Vec::new();
    let picked = f.menu(PROJECT_MENU, |m| {
        for (text, hint) in header::FILE_ITEMS {
            if text.is_empty() {
                m.separator();
            } else if *text == files::VERSIONS && !has_file {
                continue;
            } else {
                m.item(text, hint);
            }
            if *text == "Open…" && !recent.is_empty() {
                m.separator();
                m.head("Recent");
                for p in recent.iter().take(header::RECENT_IN_MENU) {
                    let name = p
                        .file_stem()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    recent_picked.push((m.item(&name, ""), p.clone()));
                }
            }
        }
        m.separator();
        m.sub(VIEW_SUB, "", &view);
        m.sub(HELP_SUB, "", &help);
        if together {
            m.item(TOGETHER, "");
        }
        m.item(BUG, "");
    });
    if let Some((_, p)) = recent_picked.iter().find(|(k, _)| k.get()) {
        s.actions.push(Action::File(format!(
            "{}{}",
            files::OPEN_RECENT,
            p.to_string_lossy()
        )));
    } else if let Some(item) = picked {
        if let Some(v) = item.strip_prefix(&format!("{VIEW_SUB} › ")) {
            header::view_item(s, v);
        } else if let Some(h) = item.strip_prefix(&format!("{HELP_SUB} › ")) {
            header::help_item(s, h);
        } else if item == TOGETHER {
            s.actions.push(Action::Other("Draw together".into()));
        } else if item == BUG {
            s.bug.show();
        } else {
            header::file_item(s, item);
        }
    }

    // the mode chip: the workspaces, the panel's other cards, customising
    let defs: Vec<(String, String)> = s
        .settings
        .workspaces
        .iter()
        .take(crate::settings::MAX_WORKSPACES)
        .map(|w| (w.id.clone(), w.name.clone()))
        .collect();
    let current = s.settings.workspace.clone();
    let extra: Vec<&'static str> = panel::tabs_for(s.workspace)
        .iter()
        .map(|t| t.0)
        .filter(|t| !["Brushes", "Colour", "Layer"].contains(t))
        .filter(|t| crate::shell::mode::tab_shown(&s.settings, t))
        .collect();
    let floated = panel::floated(s);
    let picked = f.menu(MODE_MENU, |m| {
        m.head("Mode");
        for (wid, name) in &defs {
            m.item(name, if *wid == current { "✓" } else { "" });
        }
        if !extra.is_empty() {
            m.separator();
            m.head("Cards");
            for t in &extra {
                m.item(
                    t,
                    if floated.iter().any(|f| f == t) {
                        "✓"
                    } else {
                        ""
                    },
                );
            }
        }
        m.separator();
        m.item(CUSTOMISE, "");
    });
    if let Some(item) = picked {
        if item == CUSTOMISE {
            s.dialogs.workspaces.open = true;
        } else if let Some((wid, _)) = defs.iter().find(|(_, n)| *n == item) {
            let wid = wid.clone();
            crate::shell::workspaces::switch(s, &wid);
        } else if extra.iter().any(|t| *t == item) {
            let x = 360.0;
            toggle_card(s, &item, x, 72.0);
        }
    }

    // the tools
    let shown: Vec<Tool> = ALL_TOOLS
        .iter()
        .copied()
        .filter(|t| crate::shell::features::tool_on(&s.settings, *t))
        .filter(|t| crate::shell::mode::on_rail(&s.settings, *t))
        .collect();
    let now = s.tool;
    let picked = f.menu(TOOLS_MENU, |m| {
        m.head("Tools");
        for t in &shown {
            let (name, key, _) = tool_info(*t);
            m.item(name, if *t == now { "✓" } else { key });
        }
    });
    if let Some(item) = picked
        && let Some(t) = shown.iter().find(|t| tool_info(**t).0 == item)
    {
        s.tool = *t;
    }

    // the header's menus (Help, from "?")
    header::menus(f, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canvas_is_the_whole_window() {
        let l = crate::settings::Layout::default();
        let r = regions(1440.0, 900.0, Workspace::Draw, &l);
        assert_eq!(r.canvas, Rect::new(0.0, 0.0, 1440.0, 900.0));
        assert!(r.tools.is_none());
        assert_eq!(r.panel.w, 0.0);
        assert_eq!(r.strip.h, 0.0, "Draw has no strip");
        // Animate: the timeline over the canvas's foot, clear of the left edge
        let a = regions(1440.0, 900.0, Workspace::Animate, &l);
        assert!(a.strip.h > 0.0 && a.strip.bottom() <= 900.0 - M + 0.01);
        assert!(a.strip.x >= M + EDGE_W);
        assert_eq!(a.canvas, r.canvas);
    }

    #[test]
    fn existing_installs_get_the_corners_and_tests_keep_the_classic() {
        // (a settings file from before: no interface named)
        let st = crate::settings::Settings::parse(r#"{"theme":"dark"}"#);
        assert!(st.corners());
        assert!(crate::settings::Settings::fresh_install().corners());
        assert!(!crate::settings::Settings::default().corners());
        let back =
            crate::settings::Settings::parse(&crate::settings::Settings::default().to_json());
        assert!(!back.corners(), "classic kept");
    }
}
