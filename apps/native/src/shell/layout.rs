//! Where the shell's regions go, from the window's size and the workspace (the design's
//! FullApp artboard at 1440 × 900: 16 px around, 12 px between regions).

use krayumi_ui::ui::Rect;

use crate::settings::{DOCK_WIDTHS, Layout};
use crate::state::Workspace;

pub const MARGIN: f32 = 16.0;
pub const GAP: f32 = 12.0;
pub const HEADER_H: f32 = 56.0;
pub const TOOLS_W: f32 = 64.0;
pub const PANEL_W: f32 = 312.0;

/// The bottom strip's height in each workspace.
pub fn strip_height(w: Workspace) -> f32 {
    match w {
        // the timeline: its two toolbars and the grid (four layers and the sound row)
        Workspace::Animate | Workspace::Everything => 279.0,
        Workspace::Draw => 52.0,
        Workspace::Colour => 137.0,
        Workspace::Review => 94.0,
    }
}

/// Whether the workspace shows the tool column.
pub fn has_tools(w: Workspace) -> bool {
    !matches!(w, Workspace::Review)
}

/// The shell's regions, logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Regions {
    pub header: Rect,
    pub tools: Option<Rect>,
    /// the white card the drawing sits in
    pub canvas: Rect,
    pub panel: Rect,
    pub strip: Rect,
}

pub fn regions(width: f32, height: f32, w: Workspace) -> Regions {
    regions_for(width, height, w, false)
}

pub fn regions_for(width: f32, height: f32, w: Workspace, left_handed: bool) -> Regions {
    regions_with(width, height, w, left_handed, &Layout::default())
}

/// The regions, left-handed (Settings): the tool column on the right, the panel on the left
/// (the design's artboards mirrored; the header and the strip stay as they are); the bars
/// folded away or resized as `l` says (a folded bar's region is empty, at its edge).
pub fn regions_with(
    width: f32,
    height: f32,
    w: Workspace,
    left_handed: bool,
    l: &Layout,
) -> Regions {
    let r = right_handed(width, height, w, l);
    if !left_handed {
        return r;
    }
    let flip = |x: Rect| Rect::new(width - x.x - x.w, x.y, x.w, x.h);
    Regions {
        tools: r.tools.map(flip),
        canvas: flip(r.canvas),
        panel: flip(r.panel),
        ..r
    }
}

fn right_handed(width: f32, height: f32, w: Workspace, l: &Layout) -> Regions {
    let inner = Rect::new(
        MARGIN,
        MARGIN,
        (width - 2.0 * MARGIN).max(0.0),
        (height - 2.0 * MARGIN).max(0.0),
    );
    let header = Rect::new(inner.x, inner.y, inner.w, HEADER_H);
    let body_y = header.bottom() + GAP;
    // the timeline's height as dragged (the Animate workspace's: the others' strips are bars
    // of their own size), within what leaves the canvas some room
    let sh = match (l.bottom, w) {
        (false, _) => 0.0,
        (true, w) if w.has_timeline() && l.bottom_height > 0 => (l.bottom_height as f32)
            .min((inner.bottom() - body_y - 160.0).max(strip_height(w).min(120.0))),
        _ => strip_height(w),
    };
    let strip = Rect::new(inner.x, inner.bottom() - sh, inner.w, sh);
    let body_h = (strip.y - if sh > 0.0 { GAP } else { 0.0 } - body_y).max(0.0);
    let tools = (has_tools(w) && l.rail).then(|| Rect::new(inner.x, body_y, TOOLS_W, body_h));
    let pw = if l.dock {
        (l.dock_width as f32).min((inner.w - 360.0).max(DOCK_WIDTHS.0 as f32))
    } else {
        0.0
    };
    let panel = Rect::new(inner.right() - pw, body_y, pw, body_h);
    let left = tools.map_or(inner.x, |t| t.right() + GAP);
    let right = if pw > 0.0 {
        panel.x - GAP
    } else {
        inner.right()
    };
    let canvas = Rect::new(left, body_y, (right - left).max(0.0), body_h);
    Regions {
        header,
        tools,
        canvas,
        panel,
        strip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_bars_give_the_canvas_their_room_and_sizes_follow_the_drags() {
        let all = Layout::default();
        let r = regions_with(1440.0, 900.0, Workspace::Animate, false, &all);
        let none = Layout {
            dock: false,
            bottom: false,
            rail: false,
            ..all
        };
        let n = regions_with(1440.0, 900.0, Workspace::Animate, false, &none);
        assert!(n.tools.is_none());
        assert_eq!((n.panel.w, n.strip.h), (0.0, 0.0));
        assert_eq!(n.canvas.x, MARGIN);
        assert_eq!(n.canvas.right(), 1440.0 - MARGIN);
        assert_eq!(n.canvas.bottom(), 900.0 - MARGIN);
        assert!(n.canvas.w > r.canvas.w && n.canvas.h > r.canvas.h);
        let big = Layout {
            dock_width: 500,
            bottom_height: 400,
            ..all
        };
        let b = regions_with(1440.0, 900.0, Workspace::Animate, false, &big);
        assert_eq!((b.panel.w, b.strip.h), (500.0, 400.0));
        assert!(b.canvas.right() + GAP <= b.panel.x + 0.01);
        assert!(b.canvas.bottom() + GAP <= b.strip.y + 0.01);
        // (the Draw workspace's strip is a bar of its own size)
        let d = regions_with(1440.0, 900.0, Workspace::Draw, false, &big);
        assert_eq!(d.strip.h, strip_height(Workspace::Draw));
    }

    #[test]
    fn left_handed_mirrors_the_tools_and_the_panel() {
        let r = regions(1440.0, 900.0, Workspace::Draw);
        let l = regions_for(1440.0, 900.0, Workspace::Draw, true);
        assert_eq!(l.header, r.header);
        assert_eq!(l.strip, r.strip);
        let (lt, rt) = (l.tools.unwrap(), r.tools.unwrap());
        assert_eq!(lt.right(), 1440.0 - MARGIN);
        assert_eq!(rt.x, MARGIN);
        assert_eq!(l.panel.x, MARGIN);
        assert_eq!((l.canvas.w, l.canvas.h), (r.canvas.w, r.canvas.h));
        assert!(l.panel.right() + GAP <= l.canvas.x + 0.01);
        assert!(l.canvas.right() + GAP <= lt.x + 0.01);
    }

    #[test]
    fn regions_fill_the_window_without_overlapping() {
        for w in Workspace::ALL {
            let r = regions(1440.0, 900.0, w);
            assert_eq!(r.header.x, MARGIN);
            assert!(
                r.canvas.w > 600.0 && r.canvas.h > 300.0,
                "{w:?}: {:?}",
                r.canvas
            );
            assert!(r.canvas.right() + GAP <= r.panel.x + 0.01);
            assert!(r.canvas.bottom() + GAP <= r.strip.y + 0.01);
            if let Some(t) = r.tools {
                assert!(t.right() + GAP <= r.canvas.x + 0.01);
            }
            assert!((r.strip.bottom() - (900.0 - MARGIN)).abs() < 0.01);
        }
    }
}
