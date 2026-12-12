//! The canvas-first interface (S18-T51) checked as a whole, with no GPU (so it runs on CI):
//! its controls never sit under one another, the timeline, a card or a window; a window over
//! the app takes the corners' presses away; a fitted page and the cards stay in the room
//! the corners leave.

use krayumi_gpu::NoAtlas;
use krayumi_ui::ui::{Rect, Ui};

use crate::settings::CORNERS;
use crate::shell::{build, corners};
use crate::state::{Action, State, Tool, Workspace};

struct Shot {
    ui: Ui,
    s: State,
    w: f32,
    h: f32,
}

impl Shot {
    fn new(mut s: State, w: f32, h: f32) -> Shot {
        s.settings.interface = CORNERS.into();
        let mut ui = Ui::new(1.0);
        ui.text.wait_for_fonts();
        ui.tooltips = false;
        let mut sh = Shot { ui, s, w, h };
        sh.pass();
        sh.pass();
        sh
    }

    fn pass(&mut self) {
        let (s, w, h) = (&mut self.s, self.w, self.h);
        let mut atlas = NoAtlas;
        self.ui.pass(&mut atlas, w, h, |f| {
            build(f, s, w, h);
        });
        // (what the shell asked for stays asked: these are windows, not the engine)
        self.s.actions.retain(|a| !matches!(a, Action::Other(_)));
    }

    fn rect(&self, name: &str) -> Option<Rect> {
        self.ui.rect_of(name).filter(|r| r.w > 0.0 && r.h > 0.0)
    }

    fn click(&mut self, name: &str) {
        let r = self.rect(name).unwrap_or_else(|| panic!("no {name}"));
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.ui.pointer_moved(x, y);
        self.pass();
        self.ui.pointer_button(true);
        self.pass();
        self.ui.pointer_button(false);
        self.pass();
        self.pass();
    }

    fn win(&self) -> Rect {
        Rect::new(0.0, 0.0, self.w, self.h)
    }
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() - 0.5
        && b.x < a.right() - 0.5
        && a.y < b.bottom() - 0.5
        && b.y < a.bottom() - 0.5
}

fn demo(ws: Workspace) -> State {
    let mut s = State::demo();
    s.workspace = ws;
    s
}

/// The corners' own controls.
const CONTROLS: [&str; 15] = [
    "corners/start",
    "corners/project",
    "corners/adjust",
    "corners/select",
    "corners/transform",
    "corners/mode",
    "corners/tools",
    "corners/brushes",
    "corners/eraser",
    "corners/layers",
    "corners/colour",
    "corners/size",
    "corners/undo",
    "corners/zoom",
    "corners/help",
];

const SIZES: [(f32, f32); 4] = [
    (1280.0, 720.0),
    (1440.0, 900.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
];

#[test]
fn the_corners_controls_are_all_there_and_never_under_the_room_or_the_timeline() {
    for (w, h) in SIZES {
        for ws in [Workspace::Draw, Workspace::Animate, Workspace::Colour] {
            let sh = Shot::new(demo(ws), w, h);
            let room = corners::room(sh.win(), &sh.s);
            let strip = sh.rect("region/strip");
            for name in CONTROLS {
                let r = sh
                    .rect(name)
                    .unwrap_or_else(|| panic!("{ws:?} at {w}x{h}: {name} isn't shown"));
                assert!(
                    r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5,
                    "{ws:?} at {w}x{h}: {name} {r:?} is outside the window"
                );
                assert!(
                    !overlap(r, room),
                    "{ws:?} at {w}x{h}: {name} {r:?} is in the cards' room {room:?}"
                );
                if let Some(st) = strip {
                    assert!(
                        !overlap(r, st),
                        "{ws:?} at {w}x{h}: {name} {r:?} is over the strip {st:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_fitted_page_sits_in_the_room_the_corners_leave() {
    for (w, h) in SIZES {
        for ws in [Workspace::Draw, Workspace::Animate] {
            let mut sh = Shot::new(demo(ws), w, h);
            sh.s.settings.smooth_zoom = false;
            sh.s.header.view_item = Some("Fit to window".into());
            sh.pass();
            sh.pass();
            let room = corners::room(sh.win(), &sh.s);
            let card = sh.win();
            let v = sh.s.view;
            let (x0, y0) = v.to_screen(card, 0.0, 0.0);
            let (x1, y1) = v.to_screen(card, v.doc_w as f32, v.doc_h as f32);
            assert!(
                x0 >= room.x - 0.5
                    && y0 >= room.y - 0.5
                    && x1 <= room.right() + 0.5
                    && y1 <= room.bottom() + 0.5,
                "{ws:?} at {w}x{h}: the page ({x0:.0},{y0:.0})–({x1:.0},{y1:.0}) is outside {room:?}"
            );
        }
    }
}

#[test]
fn a_window_over_the_app_takes_the_corners_presses() {
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.s.tool = Tool::Brush;
    sh.s.dialogs.about.open = true;
    sh.pass();
    sh.pass();
    sh.click("corners/eraser");
    assert_eq!(
        sh.s.tool,
        Tool::Brush,
        "the eraser was pressed through About"
    );
    assert!(!sh.s.home.shown, "the start page opened through About");
    sh.s.dialogs.about.open = false;
    sh.pass();
    sh.pass();
    sh.click("corners/eraser");
    assert_eq!(
        sh.s.tool,
        Tool::Eraser,
        "the eraser works once About is put away"
    );
}

#[test]
fn the_brush_button_picks_the_brush_then_shows_the_brushes() {
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.s.tool = Tool::Eraser;
    sh.pass();
    sh.click("corners/brushes");
    assert_eq!(sh.s.tool, Tool::Brush);
    assert!(
        !crate::shell::panel::floated(&sh.s)
            .iter()
            .any(|t| t == "Brushes")
    );
    sh.click("corners/brushes");
    assert!(
        crate::shell::panel::floated(&sh.s)
            .iter()
            .any(|t| t == "Brushes")
    );
    let card = sh.rect("window/Brushes card").expect("the Brushes card");
    let room = corners::room(sh.win(), &sh.s);
    for name in CONTROLS {
        if let Some(r) = sh.rect(name) {
            assert!(
                !overlap(r, card),
                "the Brushes card {card:?} is under {name} {r:?}"
            );
        }
    }
    assert!(
        card.bottom() <= room.bottom() + 0.5,
        "the card runs past the room {room:?}"
    );
}

#[test]
fn cards_over_the_canvas_keep_clear_of_the_corners() {
    for (screen, window) in [
        ("coach", "window/Animation coach"),
        ("library", "window/Drawing library"),
    ] {
        // (the cards' smallest height is more than a 720 px window's room over the timeline)
        for (w, h) in &SIZES[1..] {
            let (w, h) = (*w, *h);
            let s = crate::shell::screen_state(screen).expect(screen);
            let sh = Shot::new(s, w, h);
            let Some(card) = sh.rect(window) else {
                panic!("{screen} at {w}x{h}: {window} isn't shown");
            };
            for name in CONTROLS {
                if let Some(r) = sh.rect(name) {
                    assert!(
                        !overlap(r, card),
                        "{screen} at {w}x{h}: {window} {card:?} is under {name} {r:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_left_edge_shows_in_a_short_window() {
    let sh = Shot::new(demo(Workspace::Draw), 1280.0, 600.0);
    for name in [
        "corners/size",
        "corners/opacity",
        "corners/undo",
        "corners/redo",
    ] {
        assert!(sh.rect(name).is_some(), "{name} is gone at 1280x600");
    }
}
