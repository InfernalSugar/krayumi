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
    /// the shell's own asks (windows), as they were taken away
    others: Vec<String>,
}

impl Shot {
    fn new(mut s: State, w: f32, h: f32) -> Shot {
        s.settings.interface = CORNERS.into();
        let mut ui = Ui::new(1.0);
        ui.text.wait_for_fonts();
        ui.tooltips = false;
        let mut sh = Shot {
            ui,
            s,
            w,
            h,
            others: Vec::new(),
        };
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
        for a in &self.s.actions {
            if let Action::Other(x) = a {
                self.others.push(x.clone());
            }
        }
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

/// The Eraser has its own menu of erasers: its button picks it, then shows them, by feel;
/// the Brushes card no longer lists them.
#[test]
fn the_eraser_button_picks_the_eraser_then_shows_its_erasers() {
    use crate::shell::brushes_ui as bu;
    use crate::shell::corner_cards::{self as cards, Card};
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.s.tool = Tool::Brush;
    sh.pass();
    // the Brushes card: no erasers in it
    sh.click("corners/brushes");
    assert_eq!(cards::open(), Some(Card::Brushes));
    assert!(sh.rect("window/Brushes card").is_some());
    assert!(
        sh.rect("corners/brush-kind/erasers").is_none(),
        "erasers in the Brushes"
    );
    // the eraser button: a tap picks it, the card goes
    sh.click("corners/eraser");
    assert_eq!(sh.s.tool, Tool::Eraser);
    sh.pass();
    if cards::open().is_some() {
        sh.click("corners/eraser");
    }
    assert_eq!(cards::open(), None);
    // again: its own menu
    sh.click("corners/eraser");
    assert_eq!(cards::open(), Some(Card::Brushes));
    assert!(sh.rect("window/Erasers card").is_some(), "the Erasers card");
    assert!(sh.rect("window/Brushes card").is_none());
    for (k, _) in bu::ERASER_KINDS {
        assert!(
            sh.rect(&format!("corners/brush-kind/{k}")).is_some(),
            "{k} in the Erasers"
        );
    }
    assert!(
        sh.rect(&format!(
            "corners/brush-kind/{}",
            crate::shell::engine::brushes::SKETCHING
        ))
        .is_none()
    );
    // a feel, then an eraser of it
    sh.click("corners/brush-kind/eraser:soft");
    assert_eq!(sh.s.panel.picker.category, "eraser:soft");
    let soft = bu::in_kind(&sh.s, "eraser:soft");
    let pick = soft.last().expect("soft erasers").clone();
    sh.click(&format!("panel/brush/{pick}"));
    assert_eq!(sh.s.tool, Tool::Eraser);
    assert_eq!(sh.s.paint_brush(), pick, "the eraser picked");
    // the eraser button lit, the brush's not; again puts it away
    sh.click("corners/eraser");
    assert_eq!(cards::open(), None, "the Erasers stayed open");
    assert_eq!(sh.s.tool, Tool::Eraser);
}

#[test]
fn the_brush_button_picks_the_brush_then_shows_the_brushes() {
    use crate::shell::corner_cards::{self as cards, Card};
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.s.tool = Tool::Eraser;
    sh.pass();
    sh.click("corners/brushes");
    assert_eq!(sh.s.tool, Tool::Brush);
    assert_eq!(cards::open(), None);
    sh.click("corners/brushes");
    assert_eq!(cards::open(), Some(Card::Brushes));
    let card = sh.rect("window/Brushes card").expect("the Brushes card");
    // the design's: 578 wide, under the top right corner, its right edge with the corner's
    assert!((card.w - cards::BRUSHES_W).abs() < 0.5, "{card:?}");
    let corner = sh.rect("corners/colour").expect("the colour button");
    assert!(
        card.right() > corner.right() - 1.0 && card.y > corner.bottom(),
        "{card:?}"
    );
    // size and opacity live on the left edge, not on the card
    assert!(sh.rect("panel/size").is_none() && sh.rect("panel/opacity").is_none());
    // the kinds are a list on its left
    let kind = sh
        .rect("corners/brush-kind/favourites")
        .expect("Favourites in the kinds");
    assert!(card.contains(kind.x + 1.0, kind.y + 1.0));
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
    // a click on a kind opens it, the card stays
    let pencils = crate::shell::engine::brushes::categories()[0].0;
    sh.click(&format!("corners/brush-kind/{pencils}"));
    assert_eq!(sh.s.panel.picker.category, pencils);
    assert_eq!(cards::open(), Some(Card::Brushes));
}

/// Presses at (x, y): down, then up.
fn press_at(sh: &mut Shot, x: f32, y: f32) {
    sh.ui.pointer_moved(x, y);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    sh.ui.pointer_button(false);
    sh.pass();
    sh.pass();
}

/// Nothing over the canvas at (x, y) on the last pass: a press there reaches it.
fn canvas_free_at(sh: &mut Shot, x: f32, y: f32) -> bool {
    let mut atlas = NoAtlas;
    let mut free = false;
    sh.ui.pass(&mut atlas, 1440.0, 900.0, |f| {
        free = !f.blocks_last_pass().iter().any(|b| b.contains(x, y));
    });
    free
}

/// The user's ask (12-19): pick a brush (or anything) in a card, then press on the canvas:
/// the card goes away and that same press draws, no second tap.
#[test]
fn a_tap_outside_a_card_puts_it_away_and_reaches_the_canvas() {
    use crate::shell::corner_cards::{self as cards, Card};
    for (button, card, name) in [
        ("corners/layers", Card::Layers, "window/Layer card"),
        ("corners/colour", Card::Colour, "window/Colour card"),
    ] {
        let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
        sh.click(button);
        assert_eq!(cards::open(), Some(card), "{button}");
        assert!(sh.rect(name).is_some(), "{name} isn't drawn");
        // on the canvas, away from every card and corner: nothing of the card over it
        sh.pass();
        assert!(
            canvas_free_at(&mut sh, 500.0, 500.0),
            "{name} keeps the canvas"
        );
        press_at(&mut sh, 500.0, 500.0);
        assert_eq!(cards::open(), None, "{name} stayed open");
    }
    // the brushes' too (the brush button: a first tap picks the brush)
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.s.tool = Tool::Brush;
    sh.click("corners/brushes");
    assert_eq!(cards::open(), Some(Card::Brushes));
    sh.pass();
    assert!(
        canvas_free_at(&mut sh, 300.0, 600.0),
        "the Brushes card keeps the canvas"
    );
    press_at(&mut sh, 300.0, 600.0);
    assert_eq!(cards::open(), None, "the Brushes card stayed open");
}

#[test]
fn one_card_at_a_time_and_its_button_puts_it_away() {
    use crate::shell::corner_cards::{self as cards, Card};
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.click("corners/layers");
    assert_eq!(cards::open(), Some(Card::Layers));
    // (the Layers card open: one tap on Colour puts it away and opens Colour)
    sh.click("corners/colour");
    assert_eq!(cards::open(), Some(Card::Colour));
    assert!(sh.rect("window/Layer card").is_none(), "two cards open");
    // its button again: away
    sh.click("corners/colour");
    assert_eq!(cards::open(), None);
}

#[test]
fn escape_puts_a_card_away() {
    use crate::shell::corner_cards::{self as cards, Card};
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.click("corners/layers");
    assert_eq!(cards::open(), Some(Card::Layers));
    sh.ui.key(krayumi_ui::ui::Key {
        name: "Escape".into(),
        text: None,
        ctrl: false,
        shift: false,
        alt: false,
    });
    sh.pass();
    sh.pass();
    assert_eq!(cards::open(), None);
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

#[test]
fn a_press_on_the_timeline_is_the_timelines_never_the_drawings() {
    // (the window sends a press inside `canvas_ui` to the interface, not the engine: the
    // timeline over the canvas must be in it, or New, dragging frames and the wheel there
    // draw or move the view instead)
    for ws in [Workspace::Animate, Workspace::Colour] {
        let sh = Shot::new(demo(ws), 1440.0, 900.0);
        let strip = sh.rect("region/strip").expect("the strip");
        let (cx, cy) = (strip.x + strip.w / 2.0, strip.y + strip.h / 2.0);
        assert!(
            sh.s.canvas_ui.iter().any(|r| r.contains(cx, cy)),
            "{ws:?}: the strip {strip:?} isn't the interface's: {:?}",
            sh.s.canvas_ui
        );
        assert!(
            sh.s.canvas_ui
                .iter()
                .any(|r| r.contains(strip.x + 4.0, strip.y + 4.0)),
            "{ws:?}: the strip's top left corner"
        );
    }
}

#[test]
fn the_rings_colour_pop_up_shows_and_puts_away() {
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    let mut atlas = NoAtlas;
    let s = &mut sh.s;
    sh.ui.pass(&mut atlas, 1440.0, 900.0, |f| {
        crate::shell::tools::open_colours_at(f, s, (700.0, 450.0));
    });
    sh.pass();
    sh.pass();
    let p =
        sh.s.tools
            .layout
            .popup
            .as_ref()
            .expect("the colour pop-up is drawn");
    let r = p.rect;
    assert!(r.w > 0.0 && r.h > 0.0);
    // a press outside it puts it away (an unseen open pop-up would keep the pen off the canvas)
    sh.ui.pointer_moved(r.right() + 200.0, r.y + 10.0);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    sh.ui.pointer_button(false);
    sh.pass();
    sh.pass();
    assert!(sh.s.tools.layout.popup.is_none(), "the pop-up stayed open");
    assert!(!sh.ui.overlay_open(), "a menu is still open");
}

#[test]
fn export_opens_under_the_top_right_corner() {
    let sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    let a = sh.s.header.layout.export;
    assert!(a.right() > 1440.0 - 40.0 && a.bottom() <= 80.0, "{a:?}");
    assert_eq!(sh.s.header.layout.together, a);
}

#[test]
fn in_simple_mode_the_colour_is_over_the_layers_in_one_card() {
    use crate::shell::corner_cards::{self as cards, Card};
    let mut s = demo(Workspace::Draw);
    s.settings.simple_mode = true;
    let mut sh = Shot::new(s, 1440.0, 900.0);
    sh.click("corners/colour");
    assert_eq!(cards::open(), Some(Card::Layers));
    let card = sh
        .rect("window/Layer card")
        .expect("the Layers and colour card");
    assert!((card.w - cards::SIMPLE_W).abs() < 0.5, "{card:?}");
    let field = sh.rect("panel/field").expect("the colour square");
    let row = sh.rect("panel/layer/0").expect("a layer");
    assert!(card.contains(field.x + 1.0, field.y + 1.0));
    assert!(field.bottom() < row.y, "the colour is over the layers");
}

#[test]
fn the_layers_card_lists_the_layers_with_new_and_opacity() {
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.click("corners/layers");
    let card = sh.rect("window/Layer card").expect("the Layer card");
    assert!(
        (card.w - crate::shell::corner_cards::LAYERS_W).abs() < 0.5,
        "{card:?}"
    );
    for name in ["panel/new-layer", "panel/layer/0", "panel/eye/0"] {
        let r = sh.rect(name).unwrap_or_else(|| panic!("no {name}"));
        assert!(
            card.contains(r.x + 1.0, r.y + 1.0),
            "{name} {r:?} isn't on the card"
        );
    }
    let room = corners::room(sh.win(), &sh.s);
    assert!(
        card.bottom() <= room.bottom() + 0.5,
        "{card:?} past {room:?}"
    );
}

#[test]
fn pop_in_brings_the_pose_room_back() {
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.s.mannequin.open = true;
    sh.s.mannequin.popped = true;
    sh.pass();
    sh.pass();
    // (its Pop in sits where the top right corner's buttons are)
    sh.click("mannequin/pop");
    assert!(!sh.s.mannequin.popped, "Pop in did nothing");
    assert!(sh.s.mannequin.open);
}

#[test]
fn a_tap_off_a_cards_menu_closes_the_menu() {
    use crate::shell::corner_cards::{self as cards, Card};
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.click("corners/layers");
    assert_eq!(cards::open(), Some(Card::Layers));
    // the layer's menu, by a right-click on its row
    let row = sh.rect("panel/layer/0").expect("a layer");
    sh.ui.pointer_moved(row.x + 60.0, row.y + row.h / 2.0);
    sh.pass();
    sh.ui.pointer_context();
    sh.pass();
    sh.pass();
    assert!(sh.ui.overlay_open(), "the layer's menu didn't open");
    // a tap off it, on the canvas: the menu goes
    press_at(&mut sh, 300.0, 600.0);
    assert!(!sh.ui.overlay_open(), "the menu stayed open");
}

/// #1157: the Colour card's Mixer tab shows the mixer in the card (no window of its own),
/// one tab highlighted; the pad and the foot fit the card, Clear clear of Keep.
#[test]
fn the_colour_cards_mixer_is_a_page_of_the_card() {
    use crate::shell::corner_cards::{self as cards, Card};
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.click("corners/colour");
    assert_eq!(cards::open(), Some(Card::Colour));
    sh.click("corners/colour-tab/Mixer");
    let card = sh.rect("window/Colour card").expect("the card");
    assert!(sh.rect("window/Colour mixer").is_none(), "no mixer window");
    assert!(!sh.s.mixer.open);
    for part in ["mixer/pad", "mixer/clear", "mixer/keep", "mixer/keep-label"] {
        let r = sh.rect(part).unwrap_or_else(|| panic!("{part} shows"));
        assert!(
            r.x >= card.x && r.right() <= card.right() + 0.5 && r.bottom() <= card.bottom() + 0.5,
            "{part} {r:?} inside the card {card:?}"
        );
    }
    let (clear, keep) = (
        sh.rect("mixer/clear").unwrap(),
        sh.rect("mixer/keep").unwrap(),
    );
    assert!(
        !overlap(clear, keep),
        "Clear {clear:?} clear of Keep {keep:?}"
    );
    let label = sh.rect("mixer/keep-label").unwrap();
    assert!(
        !overlap(clear, label),
        "Clear {clear:?} clear of its label {label:?}"
    );
    // back to the square: the mixer goes
    sh.click("corners/colour-tab/Square");
    assert!(sh.rect("mixer/pad").is_none(), "the square's page");
}

/// The Reference with its usual place, the corner of a side panel this interface doesn't
/// have: it shows all the same (in its own window), with no picture yet too, and says where
/// else it can go.
#[test]
fn the_reference_shows_without_a_side_panel() {
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    assert_eq!(sh.s.settings.reference.place, "corner");
    sh.s.tooling.refs.pics.clear();
    crate::shell::refs::toggle(&mut sh.s);
    assert!(sh.s.settings.reference.shown);
    sh.pass();
    let hit = |sh: &Shot, n: &str| {
        let n = format!("refs/float/{n}");
        sh.s.panel.hits.iter().find(|h| h.0 == n).map(|h| h.1)
    };
    let add = hit(&sh, "add").expect("Add…, in its window");
    assert!(sh.win().contains(add.x, add.y), "{add:?}");
    sh.click("refs/float/add");
    let asked = crate::shell::engine::files::REF_ADD;
    assert!(
        sh.others.iter().any(|a| a == asked),
        "a picture can be added"
    );
    // put away with its ×
    sh.click("refs/float/hide");
    assert!(!sh.s.settings.reference.shown);
}

/// #1115, #1116, #1167: the Layers card's + adds a layer at once; ▾ beside it opens the
/// other kinds from the button, as a popover comes: under it, its right edge on the
/// button's (the owner's choice, 2026-12-20, over #1115's beside-the-card).
#[test]
fn the_new_layer_menu_opens_under_its_button() {
    use crate::shell::corner_cards as cards;
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.click("corners/layers");
    let card = sh.rect("window/Layer card").expect("the card");
    sh.click("panel/new-layer");
    assert!(
        sh.s.actions.iter().any(|a| matches!(a, Action::NewLayer)),
        "+ added a layer"
    );
    assert!(!sh.ui.overlay_open(), "+ opened a menu");
    sh.click(cards::NEW_LAYER_KINDS);
    assert!(sh.ui.overlay_open(), "the menu opened");
    let b = sh.rect(cards::NEW_LAYER_KINDS).expect("the ▾ button");
    let m = sh
        .rect(&format!("{}/menu", cards::NEW_LAYER_MENU))
        .expect("the menu");
    assert!(
        (m.y - b.bottom()).abs() < 12.0,
        "under the button: menu {m:?}, button {b:?}"
    );
    assert!(
        m.x < b.x && (m.right() - b.right()).abs() < 24.0,
        "its right edge by the button's: menu {m:?}, button {b:?}"
    );
    assert!(
        m.x >= card.x - 1.0,
        "not off across the drawing: {m:?}, card {card:?}"
    );
    // pressing ▾ again closes it (#1110)
    sh.click(cards::NEW_LAYER_KINDS);
    assert!(!sh.ui.overlay_open(), "▾ again closes it");
}

/// #1129: a layer swiped left shows Lock, Duplicate and Delete, each doing it; the chosen
/// layer pressed again opens its options beside the card.
#[test]
fn a_swiped_layer_shows_its_quick_actions() {
    use crate::shell::engine::frames::ops;
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.click("corners/layers");
    let card = sh.rect("window/Layer card").expect("the card");
    let row = sh.rect("panel/layer/0").expect("a layer's row");
    // (a row is swiped by its layer's painter id: none without the painter, then only
    // the options are checked)
    let with_painter = sh.s.sheet.tracks.first().is_some_and(|t| t.layer != 0);
    if !with_painter {
        sh.s.active_layer = 0;
        sh.pass();
        std::thread::sleep(std::time::Duration::from_millis(400));
        sh.click("panel/layer/0");
        assert!(sh.ui.overlay_open(), "its options opened");
        return;
    }
    // swipe left
    let y = row.y + row.h / 2.0;
    sh.ui.pointer_moved(row.right() - 20.0, y);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    for k in 1..=6 {
        sh.ui.pointer_moved(row.right() - 20.0 - k as f32 * 15.0, y);
        sh.pass();
    }
    sh.ui.pointer_button(false);
    sh.pass();
    sh.pass();
    for key in ["lock", "duplicate", "delete"] {
        let b = sh
            .rect(&format!("panel/swipe/{key}/0"))
            .unwrap_or_else(|| panic!("no {key} after the swipe"));
        assert!(
            b.right() <= row.right() + 0.5 && b.x >= row.x,
            "{key} {b:?} on its row {row:?}"
        );
    }
    let locked = sh.s.layers[0].locked;
    sh.click("panel/swipe/lock/0");
    assert_eq!(sh.s.layers[0].locked, !locked, "Lock locked it");
    assert!(
        sh.rect("panel/swipe/lock/0").is_none(),
        "the actions put away"
    );
    // (again, for Delete)
    sh.s.panel.swiped = sh.s.sheet.tracks.first().map(|t| t.layer);
    sh.pass();
    sh.pass();
    sh.click("panel/swipe/delete/0");
    assert!(
        sh.others.iter().any(|x| x == ops::DELETE_LAYER),
        "Delete asked: {:?}",
        sh.others
    );
    // the chosen one pressed again: its options beside the card
    sh.s.active_layer = 0;
    sh.pass();
    std::thread::sleep(std::time::Duration::from_millis(400));
    sh.click("panel/layer/0");
    assert!(sh.ui.overlay_open(), "its options opened");
    let menu = sh
        .rect(&format!("{}/text/Rename…", crate::shell::panel::LAYER_MENU))
        .expect("Rename in its options");
    assert!(
        !overlap(menu, card),
        "the options {menu:?} beside the card {card:?}"
    );
}

/// #1118: the toolbar at the top right lights one button at most: the open card's, else
/// the tool's (never the Eraser and the Layers, or the Tools and the Brush, together).
#[test]
fn the_toolbar_lights_one_button_at_most() {
    let mut sh = Shot::new(State::demo(), 1600.0, 1000.0);
    // (after the corners are up: the interface coming in puts the tool back)
    sh.s.tool = Tool::Eraser;
    let lit = |sh: &Shot| -> Vec<String> {
        sh.ui
            .nodes()
            .iter()
            .filter(|n| n.selected == Some(true))
            .filter_map(|n| {
                [
                    "corners/tools",
                    "corners/brushes",
                    "corners/eraser",
                    "corners/layers",
                    "corners/adjust",
                    "corners/select",
                    "corners/transform",
                ]
                .into_iter()
                .find(|k| krayumi_ui::ui::id(k) == n.id)
                .map(str::to_string)
            })
            .collect()
    };
    sh.ui.a11y_wanted = true;
    sh.pass();
    sh.pass();
    assert_eq!(lit(&sh), ["corners/eraser"], "the tool's alone");
    sh.click("corners/layers");
    sh.pass();
    assert_eq!(lit(&sh), ["corners/layers"], "the open card's alone");
    // #1168: each card open in turn, and after a while (the panels coming in), one lit
    // across both groups, Adjust among them
    for card in [
        "corners/brushes",
        "corners/eraser",
        "corners/layers",
        "corners/tools",
    ] {
        sh.click(card);
        for _ in 0..8 {
            sh.pass();
        }
        assert_eq!(lit(&sh), [card], "{card} open: it alone is lit");
    }
    // the Layers card open and an adjustment layer's settings with it (one added from the
    // card's ▾): Layers stays the one lit, not Adjust too
    sh.click("corners/layers");
    for _ in 0..4 {
        sh.pass();
    }
    assert_eq!(lit(&sh), ["corners/layers"]);
    sh.s.adjust = Some(crate::shell::engine::adjust::AdjustUi::default());
    sh.pass();
    sh.pass();
    assert_eq!(
        lit(&sh),
        ["corners/layers"],
        "Adjust not lit beside the open card"
    );
}

/// #1120: Tools has a place of its own, apart from the quick tools, with its own icon: a
/// tool never shows twice, the two never touch, and Tools lights only while its card is
/// open.
#[test]
fn the_tools_button_has_its_own_place() {
    use crate::shell::corner_cards as cards;
    let mut sh = Shot::new(State::demo(), 1600.0, 1000.0);
    // (after the corners are up: the interface coming in puts the tool back)
    sh.s.tool = Tool::Eraser;
    sh.ui.a11y_wanted = true;
    sh.pass();
    sh.pass();
    let tools = sh.rect("corners/tools").expect("the Tools button");
    let brush = sh.rect("corners/brushes").expect("the Brush button");
    assert!(
        brush.x - tools.right() >= 10.0,
        "Tools {tools:?} apart from the quick tools {brush:?}"
    );
    let lit = |sh: &Shot, k: &str| {
        sh.ui
            .nodes()
            .iter()
            .any(|n| n.id == krayumi_ui::ui::id(k) && n.selected == Some(true))
    };
    assert!(!lit(&sh, "corners/tools"), "Tools lit with its card shut");
    assert!(lit(&sh, "corners/eraser"));
    sh.click("corners/tools");
    sh.pass();
    assert_eq!(cards::open(), Some(cards::Card::Tools));
    assert!(sh.rect("window/Tools").is_some(), "the Tools card");
    assert!(lit(&sh, "corners/tools"));
    assert!(!lit(&sh, "corners/eraser"), "one highlight");
    // its card under the toolbar, never over it
    let card = sh.rect("window/Tools").unwrap();
    assert!(card.y > tools.bottom(), "{card:?} over the toolbar");
    // a tool picked in it; Tools again puts it away and goes dark
    sh.click("corners/tool/Select");
    assert_eq!(sh.s.tool, Tool::Select);
    if cards::open().is_some() {
        sh.click("corners/tools");
    }
    sh.pass();
    assert_eq!(cards::open(), None);
    assert!(!lit(&sh, "corners/tools"));
}

/// #1148: the project button opens the Actions popover under it, with its arrow; its tabs
/// switch what's shown, one lit; a row picks (Export opens it), a switch flips in place, a
/// page opens inside it and goes back; the button again puts it away.
#[test]
fn the_actions_popover_works_from_its_button() {
    use crate::shell::actions_pop;
    let mut s = demo(Workspace::Draw);
    s.settings.here_for.clear();
    let mut sh = Shot::new(s, 1440.0, 900.0);
    sh.ui.a11y_wanted = true;
    sh.click("corners/project");
    let pop = sh.rect("window/Actions").expect("the Actions popover");
    let button = sh.rect("corners/project").unwrap();
    assert!(
        pop.y > button.bottom(),
        "{pop:?} under its button {button:?}"
    );
    // every tab there, and each one's own rows shown when picked
    for tb in actions_pop::tabs(&sh.s) {
        sh.click(&format!("actions/tab/{}", tb.name));
        assert_eq!(actions_pop::tab_open(), tb.name);
        let lit: Vec<_> = actions_pop::tabs(&sh.s)
            .iter()
            .filter(|t| {
                sh.ui.nodes().iter().any(|n| {
                    n.id == krayumi_ui::ui::id(&format!("actions/tab/{}", t.name))
                        && n.selected == Some(true)
                })
            })
            .map(|t| t.name)
            .collect();
        assert_eq!(lit, [tb.name], "one tab lit");
        for g in &tb.groups {
            for r in &g.rows {
                let row = sh
                    .rect(&format!("actions/row/{}", r.label))
                    .unwrap_or_else(|| panic!("{} has no row on {}", r.label, tb.name));
                assert!(
                    row.bottom() <= pop.bottom() + 0.5,
                    "{} {row:?} is below the popover {pop:?}",
                    r.label
                );
            }
        }
    }
    // a switch flips in place, and the popover stays
    sh.click("actions/tab/Canvas");
    let rulers = sh.s.settings.rulers;
    sh.click("actions/row/Rulers");
    assert_eq!(sh.s.settings.rulers, !rulers, "Rulers flipped");
    assert!(sh.rect("window/Actions").is_some(), "a switch put it away");
    // a page: View's items inside it, and back
    sh.click("actions/row/View");
    assert!(sh.rect("actions/back").is_some(), "View's page");
    assert!(sh.rect("actions/row/Fit to window").is_some());
    sh.click("actions/back");
    assert!(
        sh.rect("actions/row/Canvas size").is_some(),
        "back on the tab"
    );
    // a row: Export picked (a window: the others put away first, then it opens)
    sh.click("actions/tab/Share");
    sh.click("actions/row/Export");
    sh.pass();
    sh.pass();
    assert!(
        sh.s.actions
            .iter()
            .any(|a| matches!(a, Action::File(x) if x == "Export…")),
        "Export picked: {:?}",
        sh.s.actions
    );
    assert!(sh.rect("window/Actions").is_none(), "picked: it's put away");
    // the button opens it again and again puts it away
    sh.click("corners/project");
    assert!(sh.rect("window/Actions").is_some());
    sh.click("corners/project");
    assert!(
        sh.rect("window/Actions").is_none(),
        "its button put it away"
    );
}

/// #1149: the Adjust button opens the Adjustments list under it; picking one asks for the
/// panel on it alone and puts the list away; a tool row picks the tool; the button again
/// puts the list away.
#[test]
fn the_adjust_button_opens_the_adjustments_list() {
    use crate::shell::engine::adjust;
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.ui.a11y_wanted = true;
    sh.click("corners/adjust");
    let list = sh.rect("window/Adjustments").expect("the Adjustments list");
    let button = sh.rect("corners/adjust").unwrap();
    assert!(list.y > button.bottom(), "{list:?} under {button:?}");
    assert!(
        sh.ui
            .nodes()
            .iter()
            .any(|n| n.id == krayumi_ui::ui::id("corners/adjust") && n.selected == Some(true)),
        "Adjust lit while its list is open"
    );
    // every row there, inside it
    for g in crate::shell::adjust_list::columns(&sh.s)
        .into_iter()
        .flatten()
    {
        for (name, _) in g.rows {
            let r = sh
                .rect(&format!("adjust-list/{name}"))
                .unwrap_or_else(|| panic!("{name} isn't in the list"));
            assert!(
                r.bottom() <= list.bottom() + 0.5 && r.right() <= list.right() + 0.5,
                "{name} {r:?}"
            );
        }
    }
    sh.click("adjust-list/Motion blur");
    assert!(
        sh.others
            .iter()
            .any(|x| *x == format!("{}: motion", adjust::OPEN)),
        "{:?}",
        sh.others
    );
    assert!(sh.rect("window/Adjustments").is_none(), "picked: put away");
    // a tool
    sh.click("corners/adjust");
    sh.click("adjust-list/Liquify");
    assert_eq!(sh.s.tool, Tool::Liquify);
    // the button again puts it away
    sh.click("corners/adjust");
    assert!(sh.rect("window/Adjustments").is_some());
    sh.click("corners/adjust");
    assert!(
        sh.rect("window/Adjustments").is_none(),
        "its button put it away"
    );
}

/// #1163: with No keyboard on, the on-screen Shift under Undo and Redo holds Shift for the
/// next stroke; tapped again it stays on; once more it lets go. Off, it isn't there.
#[test]
fn the_on_screen_shift_latches_then_locks() {
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    assert!(
        sh.rect(corners::SHIFT_BUTTON).is_none(),
        "shown with a keyboard"
    );
    sh.s.settings.no_keyboard = true;
    sh.pass();
    sh.pass();
    let b = sh.rect(corners::SHIFT_BUTTON).expect("the Shift button");
    let redo = sh.rect("corners/redo").unwrap();
    assert!(b.y > redo.bottom(), "{b:?} under Redo {redo:?}");
    sh.click(corners::SHIFT_BUTTON);
    assert!(sh.s.tooling.touch_shift && !sh.s.tooling.touch_shift_locked);
    sh.click(corners::SHIFT_BUTTON);
    assert!(sh.s.tooling.touch_shift && sh.s.tooling.touch_shift_locked);
    sh.click(corners::SHIFT_BUTTON);
    assert!(!sh.s.tooling.touch_shift && !sh.s.tooling.touch_shift_locked);
}

/// #1163's test mode with no keyboard: the main tasks done with clicks alone (this
/// harness never presses a key): new project, brush, layers, select, transform, undo,
/// export and settings.
#[test]
fn the_main_tasks_need_no_keyboard() {
    let mut st = demo(Workspace::Draw);
    st.settings.no_keyboard = true;
    st.settings.here_for.clear();
    st.can_undo = true;
    let mut sh = Shot::new(st, 1440.0, 900.0);
    sh.ui.a11y_wanted = true;
    // a new project: Actions › Canvas › New
    sh.click("corners/project");
    sh.click("actions/tab/Canvas");
    sh.click("actions/row/New");
    sh.pass();
    sh.pass();
    assert!(sh.s.dialogs.new_project.open, "New project opened");
    sh.s.dialogs.new_project.open = false;
    sh.pass();
    // a brush from the library
    sh.s.tool = Tool::Brush;
    sh.pass();
    sh.click("corners/brushes");
    let ids = crate::shell::brushes_ui::shown(&sh.s);
    let other = ids
        .iter()
        .find(|b| **b != sh.s.paint_brush())
        .expect("another brush")
        .clone();
    sh.click(&format!("panel/brush/{other}"));
    assert_eq!(sh.s.paint_brush(), other, "a brush picked");
    sh.click("corners/brushes");
    // a layer
    sh.click("corners/layers");
    sh.click("panel/new-layer");
    assert!(sh.s.actions.iter().any(|a| matches!(a, Action::NewLayer)));
    sh.s.actions.clear();
    sh.click("corners/layers");
    // select, transform, undo
    sh.click("corners/select");
    assert_eq!(sh.s.tool, Tool::Select);
    sh.click("corners/transform");
    assert_eq!(sh.s.tool, Tool::Transform);
    sh.click("corners/undo");
    assert!(sh.s.actions.iter().any(|a| matches!(a, Action::Undo)));
    sh.s.actions.clear();
    // export: Actions › Share › Export
    sh.click("corners/project");
    sh.click("actions/tab/Share");
    sh.click("actions/row/Export");
    sh.pass();
    sh.pass();
    assert!(
        sh.s.actions
            .iter()
            .any(|a| matches!(a, Action::File(x) if x == "Export…")),
        "Export asked"
    );
    sh.s.actions.clear();
    // settings: Actions › Prefs › All settings
    sh.click("corners/project");
    sh.click("actions/tab/Prefs");
    sh.click("actions/row/All settings");
    sh.pass();
    sh.pass();
    assert!(sh.s.dialogs.settings.open, "Settings opened");
}

/// Quick find says "Esc" by its search: Escape with something typed closes it (the toolkit
/// took that Escape to let go of the field, and Quick find didn't hear it).
#[test]
fn escape_closes_quick_find() {
    use krayumi_ui::ui::Key;
    let key = |name: &str, text: Option<&str>, ctrl: bool| Key {
        name: name.into(),
        text: text.map(str::to_string),
        ctrl,
        shift: false,
        alt: false,
    };
    let mut sh = Shot::new(demo(Workspace::Draw), 1440.0, 900.0);
    sh.ui.key(key("space", None, true));
    sh.pass();
    sh.pass();
    assert!(sh.s.command_palette.open, "Ctrl+Space opened Quick find");
    for c in ["h", "i", "l"] {
        sh.ui.key(key(c, Some(c), false));
        sh.pass();
    }
    assert_eq!(sh.s.command_palette.query, "hil");
    sh.ui.key(key("Escape", None, false));
    sh.pass();
    sh.pass();
    assert!(!sh.s.command_palette.open, "Escape closed it");
}

/// #1169: the Erasers card keeps the eraser's own settings: no Mode ("Erases" read like a
/// state) and no image hoses (an eraser sprays no pictures); the Brush library keeps both.
#[test]
fn the_erasers_card_keeps_to_the_erasers_settings() {
    let mut sh = Shot::new(State::demo(), 1600.0, 1000.0);
    sh.s.tool = Tool::Eraser;
    sh.pass();
    sh.click("corners/eraser");
    for _ in 0..4 {
        sh.pass();
    }
    assert!(sh.rect("window/Erasers card").is_some(), "the Erasers card");
    assert!(
        sh.rect("panel/paint-blend").is_none(),
        "no Mode for the eraser"
    );
    assert!(sh.rect("panel/hose/Leaves").is_none(), "no image hoses");
    assert!(sh.rect("panel/steady").is_some(), "its Smoothing");
    sh.click("corners/eraser");
    sh.s.tool = Tool::Brush;
    sh.pass();
    sh.click("corners/brushes");
    for _ in 0..4 {
        sh.pass();
    }
    assert!(sh.rect("panel/paint-blend").is_some(), "the Brush's Mode");
    assert!(
        sh.rect("panel/hose/Leaves").is_some(),
        "the Brush's image hoses"
    );
}
