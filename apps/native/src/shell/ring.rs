//! The canvas's quick ring: a right-click (or a pen's side button) on the canvas opens a
//! ring of buttons round the pointer: the colour (its pop-up opens beside the ring), the
//! brush, the eraser, the eyedropper and fill, undo and redo, and "More", the canvas menu
//! with everything else, where the ring was.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::state::{Action, State, Tool};

/// The ring's name (as a menu: one open at a time, Escape or a press elsewhere closes it).
pub const RING: &str = "canvas/ring";
/// From the middle to each button's middle.
pub const RADIUS: f32 = 74.0;
/// A button's size.
pub const BUTTON: f32 = 46.0;

/// A button on the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Colour,
    Tool(Tool),
    Undo,
    Redo,
    More,
}

/// The buttons, clockwise from the top.
pub const SPOTS: [Spot; 8] = [
    Spot::Colour,
    Spot::Tool(Tool::Brush),
    Spot::Tool(Tool::Eraser),
    Spot::Tool(Tool::Eyedropper),
    Spot::Redo,
    Spot::More,
    Spot::Undo,
    Spot::Tool(Tool::Fill),
];

impl Spot {
    pub fn name(self) -> &'static str {
        match self {
            Spot::Colour => "Colour",
            Spot::Tool(Tool::Brush) => "Brush",
            Spot::Tool(Tool::Eraser) => "Eraser",
            Spot::Tool(Tool::Eyedropper) => "Eyedropper",
            Spot::Tool(Tool::Fill) => "Fill",
            Spot::Tool(_) => "Tool",
            Spot::Undo => "Undo",
            Spot::Redo => "Redo",
            Spot::More => "More…",
        }
    }
    fn icon(self) -> &'static str {
        use crate::shell::{header, tools};
        match self {
            Spot::Colour => "",
            Spot::Tool(Tool::Eraser) => tools::ERASER,
            Spot::Tool(Tool::Eyedropper) => tools::EYEDROPPER,
            Spot::Tool(Tool::Fill) => tools::FILL,
            Spot::Tool(_) => tools::BRUSH,
            Spot::Undo => header::UNDO,
            Spot::Redo => header::REDO,
            Spot::More => "M5 12h.01 M12 12h.01 M19 12h.01",
        }
    }
}

/// The ring's middle for a press at `at`: moved in so the whole ring is in the window.
pub fn middle(win: Rect, at: (f32, f32)) -> (f32, f32) {
    let r = RADIUS + BUTTON / 2.0 + 8.0;
    (
        at.0.clamp(win.x + r, (win.right() - r).max(win.x + r)),
        at.1.clamp(win.y + r, (win.bottom() - r).max(win.y + r)),
    )
}

/// Button `i`'s middle round the middle `c`.
pub fn spot_at(c: (f32, f32), i: usize) -> (f32, f32) {
    let a = i as f32 * std::f32::consts::TAU / SPOTS.len() as f32;
    (c.0 + RADIUS * a.sin(), c.1 - RADIUS * a.cos())
}

/// The ring, if it's open: its buttons and what they do. `menu`: the canvas menu "More"
/// opens.
pub fn draw(f: &mut Frame, s: &mut State, menu: &str) {
    let Some(at) = f.open_at(RING) else {
        return;
    };
    let t = f.theme();
    let win = f.window();
    let c = middle(win, at);
    let mut picked = None;
    let mut hovered = None;
    f.overlay(|f| {
        // a soft disc behind, so the buttons read over any drawing
        let d = 2.0 * (RADIUS + BUTTON / 2.0 + 6.0);
        f.put(
            Quad::rect(c.0 - d / 2.0, c.1 - d / 2.0, d, d, [0.07, 0.07, 0.08, 0.28])
                .radius(d / 2.0)
                .shadow(14.0),
        );
        for (i, spot) in SPOTS.iter().enumerate() {
            let p = spot_at(c, i);
            let r = Rect::new(p.0 - BUTTON / 2.0, p.1 - BUTTON / 2.0, BUTTON, BUTTON);
            f.block(r);
            let res = f.interact(id(&format!("{RING}/{i}")), r);
            let on = matches!(spot, Spot::Tool(x) if *x == s.tool);
            let bg = if res.hovered { 0x34343C } else { 0x1E1E24 };
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, krayumi_ui::theme::hex(bg))
                    .radius(BUTTON / 2.0)
                    .border(
                        if on { 2.0 } else { 1.0 },
                        if on {
                            t.coral
                        } else {
                            krayumi_ui::theme::hex(0x44444C)
                        },
                    ),
            );
            if *spot == Spot::Colour {
                f.put(
                    Quad::rect(r.x + 9.0, r.y + 9.0, r.w - 18.0, r.h - 18.0, s.colour)
                        .radius((BUTTON - 18.0) / 2.0)
                        .border(2.0, t.on_dark),
                );
            } else {
                f.icon(spot.icon(), p.0 - 11.0, p.1 - 11.0, 22.0, t.on_dark);
            }
            if res.hovered {
                hovered = Some(*spot);
            }
            if res.clicked {
                picked = Some((*spot, p));
            }
        }
        // the middle: what the button under the pointer does
        let m = Rect::new(c.0 - 34.0, c.1 - 34.0, 68.0, 68.0);
        f.block(m);
        f.put(Quad::rect(m.x, m.y, m.w, m.h, krayumi_ui::theme::hex(0x1E1E24)).radius(34.0));
        if let Some(h) = hovered {
            let l = f.lay_out(
                h.name(),
                &Style::body(12.0, t.on_dark).weight(600),
                Some(64.0),
            );
            f.put_text(&l, c.0 - l.width / 2.0, c.1 - l.height / 2.0);
        }
    });
    let Some((spot, p)) = picked else {
        return;
    };
    match spot {
        Spot::Colour => {
            // its pop-up beside the ring, on the side with room
            let w = crate::shell::tools::POPUP_W;
            let right = c.0 + RADIUS + BUTTON / 2.0 + 12.0;
            let x = if right + w <= win.right() - 8.0 {
                right
            } else {
                c.0 - RADIUS - BUTTON / 2.0 - 12.0 - w
            };
            f.close();
            crate::shell::tools::open_colours_at(f, s, (x, c.1));
        }
        Spot::Tool(tool) => {
            crate::shell::tools::follow_tool(s);
            s.tool = tool;
            f.close();
        }
        // (the ring stays, to undo again)
        Spot::Undo => s.actions.push(Action::Undo),
        Spot::Redo => s.actions.push(Action::Redo),
        Spot::More => {
            let _ = p;
            f.open(menu, at.0, at.1);
        }
    }
    f.again_at(std::time::Instant::now());
}
