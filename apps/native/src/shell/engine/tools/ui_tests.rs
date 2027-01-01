//! The tools through the whole shell: clicks, right-clicks and keys as the window gives
//! them (presses on the canvas go to the engine, the rest to the interface), and pictures
//! of it (set `PP_SAVE` to a folder to keep them).

use krayumi_gpu::{Canvas, Error, FrameImage, Gpu, Renderer2d};
use krayumi_ui::ui::{Key, Rect, Ui};

use super::overlay::{SELECTION_MENU, SETTINGS};
use super::*;
use crate::shell::engine::{Engine, Phase, Sample};
use crate::state::{State, Tool, Workspace};

const W: f32 = 1440.0;
const H: f32 = 900.0;

struct Shell {
    r: Renderer2d,
    ui: Ui,
    s: State,
    e: Engine,
    canvas: Rect,
    /// the input's clock, ms
    ms: std::cell::Cell<u32>,
    /// the pictures drawn, kept as the window keeps them (made once; the moving pixels'
    /// once per lift)
    doc: Option<Canvas>,
    moving: Option<(Canvas, u64)>,
    gpu: Gpu,
    /// the window's size (logical px; W × H unless a test says)
    size: (f32, f32),
}

impl Shell {
    fn new(ws: Workspace) -> Option<Shell> {
        let gpu = match Gpu::new() {
            Ok(g) => g,
            Err(e @ (Error::NoLoader(_) | Error::NoDevice(_))) => {
                eprintln!("skipped: {e}");
                return None;
            }
            Err(e) => panic!("{e}"),
        };
        let r = Renderer2d::new(&gpu).unwrap();
        let mut ui = Ui::new(1.0);
        ui.text.wait_for_fonts();
        let mut s = State::demo();
        s.workspace = ws;
        let e = Engine::new(s.view.doc_w, s.view.doc_h);
        let mut sh = Shell {
            r,
            ui,
            s,
            e,
            canvas: Rect::default(),
            ms: std::cell::Cell::new(0),
            doc: None,
            moving: None,
            gpu,
            size: (W, H),
        };
        sh.pass();
        sh.s.view.reset(sh.canvas);
        sh.pass();
        Some(sh)
    }

    /// A pass of the whole shell, then what it asked for, as the window does.
    fn pass(&mut self) {
        self.follow_float();
        let (s, canvas) = (&mut self.s, &mut self.canvas);
        let (w, h) = self.size;
        self.ui.pass(&mut self.r, w, h, |f| {
            *canvas = crate::shell::build(f, s, w, h).1;
        });
        for a in std::mem::take(&mut self.s.actions) {
            self.e.apply(&mut self.s, &a);
        }
        self.follow_float();
    }

    /// The pixels being moved, where the engine has them (as the window does before a pass).
    fn follow_float(&mut self) {
        self.s.moving = self.e.float.as_ref().map(|f| crate::shell::view::Moving {
            at: f.at,
            w: f.w,
            h: f.h,
            m: f.m,
            shape: f.shape,
        });
    }

    fn screen(&self, d: (f32, f32)) -> (f32, f32) {
        self.s.view.to_screen(self.canvas, d.0, d.1)
    }

    fn sample(&self, d: (f32, f32)) -> Sample {
        Sample {
            x: d.0,
            y: d.1,
            pressure: 0.5,
            tilt: (0.0, 0.0),
            ms: {
                self.ms.set(self.ms.get() + 8);
                self.ms.get()
            },
        }
    }

    /// A press and drag on the canvas (document points), as the window routes it.
    fn canvas_drag(&mut self, pts: &[(f32, f32)]) {
        let n = pts.len();
        for (i, p) in pts.iter().enumerate() {
            let phase = match i {
                0 => Phase::Down,
                _ if i == n - 1 => Phase::Up,
                _ => Phase::Move,
            };
            let smp = self.sample(*p);
            self.e.pointer(&mut self.s, phase, smp);
            self.pass();
        }
    }

    /// Where `name` is drawn once it has stopped moving (a pop-up grows in over a few
    /// passes: a press read from a pass mid-way can miss it).
    fn settled(&mut self, name: &str) -> Rect {
        let mut last = self.ui.rect_of(name);
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.pass();
            let now = self.ui.rect_of(name);
            if now.is_some() && now == last {
                break;
            }
            last = now;
        }
        last.unwrap_or_else(|| panic!("{name} never drawn"))
    }

    /// Scrolls the list (`list`: its scroll bar, as tall as what shows) until `name` is
    /// drawn inside its visible part, once it has stopped gliding. Where it is then.
    fn reveal(&mut self, name: &str, list: &str) -> Rect {
        for _ in 0..60 {
            self.pass();
            let v = self.ui.rect_of(list).expect(list);
            let r = self.ui.rect_of(name);
            match r {
                Some(r) if r.y + r.h / 2.0 > v.y + 4.0 && r.y + r.h / 2.0 < v.bottom() - 4.0 => {
                    // (still gliding? wait for it to stop)
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    self.pass();
                    if self.ui.rect_of(name) == Some(r) {
                        return r;
                    }
                }
                _ => {
                    let up = r.is_some_and(|r| r.y < v.y);
                    self.ui.pointer_moved(v.x - 60.0, v.y + v.h / 2.0);
                    self.pass();
                    self.ui.scrolled(if up { -96.0 } else { 96.0 });
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        }
        panic!("{name} never came into view in {list}");
    }

    fn click(&mut self, p: (f32, f32)) {
        self.ui.pointer_moved(p.0, p.1);
        self.pass();
        self.ui.pointer_button(true);
        self.pass();
        self.ui.pointer_button(false);
        self.pass();
    }

    fn right_click(&mut self, p: (f32, f32)) {
        self.ui.pointer_moved(p.0, p.1);
        self.pass();
        self.ui.pointer_context();
        self.pass();
        self.pass();
    }

    fn key(&mut self, name: &str, text: Option<&str>, ctrl: bool, shift: bool) {
        self.ui.key(Key {
            name: name.into(),
            text: text.map(Into::into),
            ctrl,
            shift,
            alt: false,
        });
        self.pass();
    }

    fn typed(&mut self, text: &str) {
        for c in text.chars() {
            let t = c.to_string();
            self.key(&t, Some(&t), false, false);
        }
    }

    /// The menu item `item`'s middle, in the menu open at `at` (each 32 tall after a
    /// 26 tall head, 6 in; separators 9).
    fn menu_item(at: (f32, f32), items: &[&str], item: &str) -> (f32, f32) {
        let mut y = at.1 + 6.0 + 26.0;
        for it in items {
            if *it == item {
                return (at.0 + 40.0, y + 16.0);
            }
            y += if *it == "-" { 9.0 } else { 32.0 };
        }
        panic!("no {item}");
    }

    /// The canvas's menu at `at`: a right-click opens the quick ring, its "More…" the menu
    /// (where the right-click was).
    fn canvas_menu(&mut self, at: (f32, f32)) {
        use crate::shell::ring;
        self.right_click(at);
        assert!(self.ui.overlay_open(), "the ring");
        let spots = ring::spots(&self.s);
        let c = ring::middle(Rect::new(0.0, 0.0, W, H), at, spots.len());
        let more = spots.iter().position(|x| *x == ring::Spot::More).unwrap();
        self.click(ring::spot_at(c, more, spots.len()));
        assert!(self.ui.overlay_open(), "the canvas menu");
    }

    /// Choice `k` of the submenu of `item` in the menu open at `at`: the item clicked (its
    /// choices open beside it), then the choice.
    fn sub_choice(&mut self, _at: (f32, f32), _items: &[&str], item: &str, k: usize) {
        // (one level, #1109: the choices are in the menu itself, as chips or rows, each
        // named by what it picks)
        use crate::shell::engine::tools::Sym;
        let choice = match item {
            "Symmetry" if k == 12 => crate::shell::canvas::RADIAL_CUSTOM.to_string(),
            "Symmetry" => [Sym::Off, Sym::Vertical, Sym::Horizontal, Sym::Both][k]
                .name()
                .to_string(),
            "Notan view" => ["Off", "2 tones", "3 tones"][k].to_string(),
            _ => ::colour::vision::Vision::ALL[k].label().to_string(),
        };
        self.menu_named(&format!("{item} › {choice}"));
    }

    /// The canvas menu's item (or choice) that picks `value`, clicked.
    fn menu_named(&mut self, value: &str) {
        let r = self
            .ui
            .rect_of(&format!("{}/text/{value}", crate::shell::canvas::MENU))
            .unwrap_or_else(|| panic!("no {value} in the canvas menu"));
        self.click((r.x + r.w / 2.0, r.y + r.h / 2.0));
    }

    /// What's on screen, with the drawing (and pixels being moved), as PNG in `PP_SAVE`.
    fn save(&mut self, name: &str) {
        let Ok(dir) = std::env::var("PP_SAVE") else {
            return;
        };
        let rgba = self.drawn();
        if std::env::var("PP_SAVE_DOC").is_ok() {
            let (dw, dh) = (self.s.view.doc_w, self.s.view.doc_h);
            let f = std::fs::File::create(format!("{dir}/{name}-doc.png")).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), dw, dh);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(self.e.painter.rgba())
                .unwrap();
        }
        let file = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
        let (w, h) = (self.size.0 as u32, self.size.1 as u32);
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    }

    /// What's on screen, with the drawing (and pixels being moved): RGBA, W×H.
    fn drawn(&mut self) -> Vec<u8> {
        // what the last actions changed shows in the next pass, as in the window
        self.pass();
        let (dw, dh) = (self.s.view.doc_w, self.s.view.doc_h);
        if self.doc.is_none() {
            self.doc = Some(Canvas::new(&self.gpu, dw, dh).unwrap());
        }
        self.e.painter.flush();
        if let Some(c) = &mut self.doc {
            c.upload_all(self.e.painter.rgba());
        }
        match (&self.e.float, &self.moving) {
            (Some(f), Some((_, lift))) if *lift == f.lift => {}
            (Some(f), _) => {
                let mut c = Canvas::new(&self.gpu, f.w.max(1), f.h.max(1)).unwrap();
                c.upload_all(&f.rgba);
                self.moving = Some((c, f.lift));
            }
            (None, _) => self.moving = None,
        }
        let frame =
            FrameImage::offscreen(&self.gpu, self.size.0 as u32, self.size.1 as u32).unwrap();
        self.r
            .draw_canvases(
                &self.gpu,
                &frame,
                self.ui.theme.paper,
                self.ui.shown(),
                self.doc.as_mut(),
                self.moving.as_mut().map(|(c, _)| c),
            )
            .unwrap();
        let px = self.gpu.read_back(&frame).unwrap();
        px.chunks(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect()
    }

    /// Paints a rough figure with the brush (strokes through the engine).
    fn scribble(&mut self, cx: f32, cy: f32, r: f32) {
        let tool = self.s.tool;
        self.s.tool = Tool::Brush;
        self.s.brush_id = "aotz-040-marker".into(); // Marker
        self.s.set_brush_px(24.0);
        for k in 0..6 {
            let rr = r * (1.0 - k as f32 * 0.14);
            let pts: Vec<(f32, f32)> = (0..=120)
                .map(|i| {
                    let a = i as f32 / 120.0 * std::f32::consts::TAU;
                    (cx + rr * a.cos(), cy + rr * 0.7 * a.sin())
                })
                .collect();
            self.canvas_drag(&pts);
        }
        self.s.tool = tool;
    }
}

fn painted(e: &Engine) -> usize {
    e.painter
        .layer_rgba(e.painter.active_layer())
        .chunks(4)
        .filter(|p| p[3] > 128)
        .count()
}

#[test]
fn a_right_click_in_the_selection_opens_its_menu_and_its_items_work() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.scribble(700.0, 500.0, 220.0);
    sh.s.tool = Tool::Select;
    sh.canvas_drag(&[(440.0, 240.0), (700.0, 500.0), (960.0, 700.0)]);
    assert!(sh.e.painter.has_selection());
    sh.save("tools-selection");
    // inside: the selection's menu (near its top: the menu is tall, and opens where it
    // fits below)
    let inside = sh.screen((700.0, 250.0));
    sh.right_click(inside);
    assert!(sh.ui.overlay_open());
    sh.save("tools-selection-menu");
    let items = [
        "Cut",
        "Copy",
        "-",
        "Transform",
        "Flip horizontally",
        "Flip vertically",
        "-",
        "Invert selection",
        "Feather selection",
        "Grow selection",
        "Shrink selection",
        "Refine edge…",
        "Stroke…",
        "Select layer contents",
        "Save selection",
        "Quick mask",
        "-",
        "Fill selection",
        "Content-aware fill",
        "Clear",
    ];
    let before = painted(&sh.e);
    // (where the menu is: moved up if it would run off the window's foot)
    let menu = sh
        .ui
        .rect_of(&format!("{}/menu", super::overlay::SELECTION_MENU))
        .expect("the selection's menu");
    sh.click(Shell::menu_item((inside.0, menu.y), &items, "Clear"));
    assert!(!sh.ui.overlay_open());
    assert!(
        painted(&sh.e) < before,
        "Clear took the selected paint away"
    );
    // Ctrl+Z (the shell's) brings it back
    sh.e.apply(&mut sh.s, &Action::Undo);
    assert_eq!(painted(&sh.e), before);
    // outside: the canvas's menu, whose Symmetry turns it on
    // (high up: the menu is tall, and opens where it fits below)
    let outside = sh.screen((150.0, 60.0));
    sh.canvas_menu(outside);
    let canvas_items = [
        "Paste",
        "Select all",
        "Quick mask",
        "-",
        "Guides",
        "Artboards…",
        "3D model…",
        "Pose mannequin…",
        "Symmetry",
        "Snap to guides",
        "Wrap around (seamless tile)",
    ];
    // (its choices: Off, Vertical, Horizontal, Both, then Radial ×3, ×4, ×5, ×6…)
    sh.sub_choice(outside, &canvas_items, "Symmetry", 1);
    assert_eq!(sh.s.tooling.symmetry(), Sym::Vertical);
    sh.canvas_menu(outside);
    sh.sub_choice(outside, &canvas_items, "Symmetry", 0);
    assert_eq!(sh.s.tooling.symmetry(), Sym::Off);
    // the last choice, Radial: custom count…: radial on, and the settings with its
    // Copies slider (any count 2–24)
    sh.canvas_menu(outside);
    sh.sub_choice(outside, &canvas_items, "Symmetry", 12);
    assert_eq!(sh.s.tooling.symmetry(), Sym::Radial);
    sh.pass();
    assert!(sh.ui.overlay_open(), "the guides' settings, with Copies");
    assert!(
        sh.ui.rect_of("canvas/guides/copies").is_some(),
        "the Copies slider shows"
    );
    // every assistant's + button inside the card (as wide as the Copies slider at most)
    let full = sh.ui.rect_of("canvas/guides/copies").unwrap();
    // (the assistants: on their own tab)
    let tab = sh
        .ui
        .rect_of("canvas/guides/tabs/4")
        .expect("the Assist tab");
    sh.click((tab.x + tab.w / 2.0, tab.y + tab.h / 2.0));
    sh.pass();
    for k in 0..crate::shell::engine::tools::assistants::KINDS.len() {
        let b = sh
            .ui
            .rect_of(&format!("canvas/guides/add-{k}"))
            .unwrap_or_else(|| panic!("+ button {k} shows"));
        assert!(
            b.x >= full.x - 0.5 && b.right() <= full.right() + 0.5,
            "+ button {k} inside the card: {b:?} in {full:?}"
        );
    }
    sh.key("Escape", None, false, false);
    sh.canvas_menu(outside);
    sh.sub_choice(outside, &canvas_items, "Symmetry", 0);
    assert_eq!(sh.s.tooling.symmetry(), Sym::Off);
    sh.canvas_menu(outside);
    sh.menu_named("Guides");
    // (the guides' settings open: the grid switched on there)
    sh.pass();
    assert!(sh.ui.overlay_open(), "the guides' settings");
    sh.s.actions
        .push(crate::state::Action::Other("Grid".into()));
    sh.pass();
    assert!(sh.s.tooling.grid());
    sh.save("tools-grid-symmetry");
    let _ = SELECTION_MENU;
}

/// The canvas menu's Grayscale, Notan and Squint views change how the canvas shows (grey;
/// 2 tones, 3, off; blurred), not the drawing.
#[test]
fn the_canvas_menu_s_views_change_how_it_shows() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.colour = [0.9, 0.2, 0.1, 1.0];
    sh.scribble(700.0, 500.0, 220.0);
    sh.e.painter.flush();
    let doc = sh.e.painter.rgba().to_vec();
    // the most strongly coloured point of the drawing (its neighbours too), and where it
    // shows
    let dw = sh.s.view.doc_w as usize;
    let red = |x: usize, y: usize| {
        (0..9)
            .map(|k| {
                let i = ((y + k / 3 - 1) * dw + x + k % 3 - 1) * 4;
                doc[i] as i32 - doc[i + 1] as i32
            })
            .min()
            .unwrap()
    };
    let (dx, dy) = (1..sh.s.view.doc_h as usize - 1)
        .flat_map(|y| (1..dw - 1).map(move |x| (x, y)))
        .max_by_key(|&(x, y)| red(x, y))
        .unwrap();
    assert!(red(dx, dy) > 100, "painted in colour");
    let (px, py) = sh.screen((dx as f32 + 0.5, dy as f32 + 0.5));
    let at = |rgba: &[u8]| {
        let i = (py as usize * W as usize + px as usize) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let colour = at(&sh.drawn());
    assert!(colour[0] > colour[1] + 60, "in colour: {colour:?}");
    let items = [
        "Paste",
        "Select all",
        "Quick mask",
        "-",
        "Guides",
        "Artboards…",
        "3D model…",
        "Pose mannequin…",
        "Symmetry",
        "Snap to guides",
        "Wrap around (seamless tile)",
        "-",
        "Rotate view",
        "Flip view",
        "Reset view",
        "-",
        "Grayscale view",
        "Notan view",
        "Squint view",
        "Colour-blind view",
    ];
    let menu_at = sh.screen((60.0, 60.0));
    let pick = |sh: &mut Shell, item: &str| {
        sh.canvas_menu(menu_at);
        assert!(sh.ui.overlay_open(), "the canvas menu");
        sh.menu_named(item);
        assert!(!sh.ui.overlay_open(), "{item} closes the menu");
    };
    // grey: equal channels where the paint is
    pick(&mut sh, "Grayscale view");
    assert!(sh.s.look.grey);
    let grey = at(&sh.drawn());
    assert!(
        grey[0].abs_diff(grey[1]) <= 1 && grey[1].abs_diff(grey[2]) <= 1,
        "grey: {grey:?}"
    );
    sh.save("tools-look-grey");
    // notan's choices: off, 2 tones, 3; its tones are only 0, 0.55 and 1
    let notan = |sh: &mut Shell, k: usize| {
        sh.canvas_menu(menu_at);
        sh.sub_choice(menu_at, &items, "Notan view", k);
        assert!(!sh.ui.overlay_open(), "a choice closes the menu");
    };
    notan(&mut sh, 1);
    assert_eq!(sh.s.look.notan, 2);
    let n2 = sh.drawn();
    assert!(
        n2.chunks(4)
            .take(W as usize * H as usize)
            .any(|p| p[..3] == [0, 0, 0]),
        "notan 2: black"
    );
    assert!(
        [[0; 3], [255; 3]].contains(&at(&n2)),
        "notan 2: {:?}",
        at(&n2)
    );
    sh.save("tools-look-notan2");
    notan(&mut sh, 2);
    assert_eq!(sh.s.look.notan, 3);
    let n3 = at(&sh.drawn());
    assert!(
        [[0; 3], [140; 3], [255; 3]].contains(&n3),
        "notan 3: {n3:?}"
    );
    notan(&mut sh, 0);
    assert_eq!(sh.s.look.notan, 0);
    assert!(sh.s.look.grey, "grey stays on under notan");
    pick(&mut sh, "Grayscale view");
    assert!(!sh.s.look.grey);
    assert_eq!(at(&sh.drawn()), colour, "back as it was");
    // squint: blurred, so the sharp edge between paint and paper softens
    pick(&mut sh, "Squint view");
    assert!(sh.s.look.squint);
    let sharp = sh.drawn();
    sh.save("tools-look-squint");
    pick(&mut sh, "Squint view");
    assert!(!sh.s.look.squint);
    let plain = sh.drawn();
    assert_ne!(sharp, plain, "squint changes what shows");
    // colour-blind views: deuteranopia shows the red as a dull yellow-brown (red and green
    // close), the same numbers as `colour::vision`; Off is as it was
    sh.canvas_menu(menu_at);
    sh.sub_choice(menu_at, &items, "Colour-blind view", 2);
    assert!(!sh.ui.overlay_open(), "a choice closes the menu");
    assert_eq!(sh.s.look.vision, ::colour::vision::Vision::Deuteranopia);
    let seen = at(&sh.drawn());
    let want = ::colour::vision::Vision::Deuteranopia
        .converter()
        .rgb8(colour);
    assert!(
        (0..3).all(|i| seen[i].abs_diff(want[i]) <= 3),
        "deuteranopia: {seen:?} vs {want:?}"
    );
    assert!(
        (seen[0] as i32 - seen[1] as i32).abs() < (colour[0] as i32 - colour[1] as i32) / 3,
        "red and green come close: {seen:?}"
    );
    sh.save("tools-look-deuteranopia");
    // over grey: still grey
    sh.key("y", Some("y"), true, false);
    assert!(sh.s.look.grey, "Ctrl+Y: grey on");
    let g = at(&sh.drawn());
    assert!(
        g[0].abs_diff(g[1]) <= 1 && g[1].abs_diff(g[2]) <= 1,
        "{g:?}"
    );
    sh.key("y", Some("y"), true, false);
    assert!(!sh.s.look.grey, "Ctrl+Y: grey off");
    sh.canvas_menu(menu_at);
    sh.sub_choice(menu_at, &items, "Colour-blind view", 0);
    assert_eq!(sh.s.look.vision, ::colour::vision::Vision::Normal);
    assert_eq!(at(&sh.drawn()), colour, "back as it was");
    // only on screen: the drawing is as it was
    assert!(
        sh.e.painter.rgba() == doc.as_slice(),
        "the drawing is untouched"
    );
}

#[test]
fn keys_select_copy_paste_clear_and_transform() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.scribble(500.0, 400.0, 150.0);
    let before = painted(&sh.e);
    sh.key("a", Some("a"), true, false);
    assert!(sh.e.painter.has_selection(), "Ctrl+A selects all");
    sh.key("c", Some("c"), true, false);
    assert!(sh.s.tooling.has_clip, "Ctrl+C copies");
    sh.key("Delete", None, false, false);
    assert_eq!(painted(&sh.e), 0, "Delete clears");
    sh.key("v", Some("v"), true, true);
    assert_eq!(painted(&sh.e), before, "Ctrl+Shift+V pastes in place");
    assert_ne!(sh.s.tool, Tool::Transform);
    sh.key("Escape", None, false, false);
    assert!(!sh.e.painter.has_selection(), "Escape deselects");
    // V picks Transform: its box around the whole layer's paint at once; a press in it lifts
    // the pixels and the drag moves them on the GPU
    sh.key("v", Some("v"), false, false);
    assert_eq!(sh.s.tool, Tool::Transform);
    assert!(sh.s.tooling.transform.is_some() && sh.e.float.is_none());
    sh.canvas_drag(&[(500.0, 400.0), (650.0, 450.0), (800.0, 500.0)]);
    assert!(sh.e.float.is_some() && sh.s.moving.is_some());
    // the box's handles are drawn, and the lifted pixels move with it
    sh.save("tools-transform-moving");
    sh.key("Return", None, false, false);
    assert!(sh.e.float.is_none() && sh.s.tooling.transform.is_none());
    assert_eq!(sh.s.tool, Tool::Transform);
    sh.save("tools-transform-kept");
    // U picks Shape (again: back to the tool before it); its kind from its settings
    sh.key("u", Some("u"), false, false);
    assert_eq!(sh.s.tool, Tool::Shape);
    sh.key("u", Some("u"), false, false);
    assert_eq!(sh.s.tool, Tool::Transform, "U again: back");
    sh.key("u", Some("u"), false, false);
    assert_eq!(sh.s.tool, Tool::Shape);
    sh.s.tooling.shape_kind = sh.s.tooling.shape_kind.next();
    assert_eq!(sh.s.tooling.shape_kind, ShapeKind::Rectangle);
    sh.canvas_drag(&[(1200.0, 200.0), (1500.0, 350.0), (1700.0, 500.0)]);
    sh.s.tooling.shape_kind = sh.s.tooling.shape_kind.next();
    sh.canvas_drag(&[(1200.0, 600.0), (1500.0, 800.0)]);
    let (a, b) = (sh.sample((1200.0, 900.0)), sh.sample((1700.0, 1000.0)));
    sh.e.pointer(&mut sh.s, Phase::Down, a);
    sh.e.pointer(&mut sh.s, Phase::Move, b);
    sh.pass();
    assert!(sh.s.tooling.shape.is_some());
    sh.save("tools-shapes");
    sh.e.pointer(&mut sh.s, Phase::Up, b);
}

#[test]
fn text_is_typed_with_the_keys_tool_letters_included() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.tool = Tool::Text;
    sh.canvas_drag(&[(300.0, 300.0), (300.0, 300.0)]);
    assert!(sh.s.tooling.text.is_some());
    // "b", "e", "i", "v"… are tools' keys: while typing they're letters
    sh.typed("Bevel, mind it");
    assert_eq!(sh.s.tooling.text.as_ref().unwrap().text, "Bevel, mind it");
    assert_eq!(sh.s.tool, Tool::Text);
    sh.key("BackSpace", None, false, false);
    sh.key("Return", None, false, true);
    sh.typed("Hi");
    assert_eq!(
        sh.s.tooling.text.as_ref().unwrap().text,
        "Bevel, mind i\nHi"
    );
    assert!(painted(&sh.e) > 1000);
    sh.save("tools-text-typing");
    sh.key("Return", None, false, false);
    assert!(sh.s.tooling.text.is_none());
    let kept = painted(&sh.e);
    assert!(kept > 1000);
    // the keys are tools' keys again
    sh.key("b", Some("b"), false, false);
    assert_eq!(sh.s.tool, Tool::Brush);
    sh.e.apply(&mut sh.s, &Action::Undo);
    assert_eq!(painted(&sh.e), 0, "the text was one undo step");
}

#[test]
fn the_pills_button_opens_the_brush_settings_and_they_change_the_brush() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    // the pill's button: 32 px, 8 in from the pill's right; find it by its tooltip area
    let r = crate::shell::layout::regions(W, H, Workspace::Draw).canvas;
    // press along the pill's row until the pop-up opens
    let mut opened = false;
    for dx in (100..420).step_by(8) {
        sh.click((r.x + 16.0 + dx as f32, r.y + 14.0 + 22.0));
        if sh.ui.overlay_open() {
            opened = true;
            break;
        }
    }
    assert!(opened, "the pill's settings button opens the pop-up");
    // and a pen's press there is the pill's, not a dot drawn under it (the window routes
    // presses inside `canvas_ui` to the interface)
    let b = (r.x + 16.0 + 100.0, r.y + 14.0 + 22.0);
    assert!(
        sh.s.canvas_ui.iter().any(|q| q.contains(b.0, b.1)),
        "the pill is kept from the tools"
    );
    sh.save("tools-brush-settings");
    // its opacity slider (the second): drag it to the left end
    let x = r.x + 16.0 + 16.0;
    let pop_y = r.y + 66.0;
    // heading, Size label+slider, Opacity label+slider (the toolkit's column, 18 apart)
    let mut found = false;
    for y in (0..240).step_by(4) {
        let p = (x + 2.0, pop_y + y as f32);
        let before = sh.s.panel.opacity;
        sh.ui.pointer_moved(p.0, p.1);
        sh.pass();
        sh.ui.pointer_button(true);
        sh.pass();
        sh.ui.pointer_button(false);
        sh.pass();
        if sh.s.panel.opacity != before {
            found = true;
            break;
        }
        if sh.s.brush_scale != 1.0 {
            // that was the size slider
            sh.s.brush_scale = 1.0;
        }
    }
    assert!(found, "a slider in the pop-up sets the opacity");
    assert!(sh.s.panel.opacity < 10.0, "{}", sh.s.panel.opacity);
    let _ = SETTINGS;
    // the brush then paints see-through
    let mut b = Engine::brush(&sh.s).unwrap();
    tune_brush(&mut b, &sh.s);
    // (the slider scales the brush's own opacity: brush::set_opacity)
    let natural = Engine::brush(&{
        let mut s = sh.s.clone();
        s.panel.opacity = 100.0;
        s
    })
    .unwrap()
    .get(hokusai::BrushSetting::Opaque)
    .base_value;
    assert!(b.get(hokusai::BrushSetting::Opaque).base_value < natural * 0.1);
}

/// A plain picture (PNG bytes), `w` × `h`, one colour.
fn png_of(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba(c));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

impl Shell {
    /// Where a widget the reference's viewer drew is (its hits, in tests).
    fn ref_hit(&self, name: &str) -> Rect {
        self.s
            .panel
            .hits
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name} isn't drawn"))
            .1
    }

    /// A press and drag on the screen (logical), routed as the window routes it: on the
    /// reference with "Draw on it", through the picture; else through the canvas's view.
    fn screen_drag(&mut self, pts: &[(f32, f32)]) {
        let n = pts.len();
        for (i, p) in pts.iter().enumerate() {
            let phase = match i {
                0 => Phase::Down,
                _ if i == n - 1 => Phase::Up,
                _ => Phase::Move,
            };
            if i == 0 {
                self.s.tooling.refs.pen_on =
                    crate::shell::refs::press_on(&self.s, &self.ui, p.0, p.1);
            }
            let d = crate::shell::refs::doc_point(&self.s, self.canvas, p.0, p.1);
            let smp = self.sample(d);
            self.e.pointer(&mut self.s, phase, smp);
            self.pass();
        }
    }
}

/// The reference in the panel: its buttons and tools fit the panel; "Draw on it" draws on
/// the canvas where that point of the picture lies (not where the pointer is), only on the
/// part of the picture showing (zoomed in, the buttons around stay buttons); "Show drawing"
/// lays the drawing over it, mirrored with the picture, made again only when something
/// changed, and not while playing or hidden.
#[test]
fn drawing_on_the_reference_in_the_panel() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    use crate::shell::refs;
    sh.s.tooling
        .refs
        .add("wide.png", png_of(400, 200, [255, 255, 255, 255]))
        .unwrap();
    // in the corner: the top of the side panel
    sh.s.settings.reference.place = "corner".into();
    sh.s.settings.reference.shown = true;
    sh.pass();
    sh.pass();
    let panel = crate::shell::layout::regions_with(
        W,
        H,
        sh.s.workspace,
        sh.s.settings.left_handed,
        &sh.s.settings.layout,
    )
    .panel;
    // every button inside the panel, none over another
    let names = [
        "add", "prev", "next", "flip", "grid", "pick", "remove", "squint", "draw", "show",
    ];
    let rects: Vec<Rect> = names
        .iter()
        .map(|n| sh.ref_hit(&format!("refs/panel/{n}")))
        .collect();
    for (n, r) in names.iter().zip(&rects) {
        assert!(
            r.x >= panel.x && r.right() <= panel.right() - 8.0 && r.bottom() <= panel.bottom(),
            "{n} at {r:?}, the panel {panel:?}"
        );
    }
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            assert!(
                a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y,
                "{a:?} over {b:?}"
            );
        }
    }
    // Draw on it
    let draw = sh.ref_hit("refs/panel/draw");
    sh.click((draw.x + draw.w / 2.0, draw.y + draw.h / 2.0));
    assert!(sh.s.tooling.refs.view.draw_on);
    assert!(
        sh.s.tooling.refs.view.show_drawing,
        "the drawing shows over it too"
    );
    sh.pass();
    let a = sh.s.tooling.refs.pen_area.expect("where a pen on it draws");
    let near = |p: f32, q: f32| (p - q).abs() < 0.01;
    assert!(
        near(a.hit.x, a.screen.x)
            && near(a.hit.y, a.screen.y)
            && near(a.hit.w, a.screen.w)
            && near(a.hit.h, a.screen.h),
        "fitted: all of it: {:?} {:?}",
        a.hit,
        a.screen
    );
    let mid = (a.hit.x + a.hit.w / 2.0, a.hit.y + a.hit.h / 2.0);
    assert!(refs::press_on(&sh.s, &sh.ui, mid.0, mid.1).is_some());
    let flip = sh.ref_hit("refs/panel/flip");
    assert!(refs::press_on(&sh.s, &sh.ui, flip.x + 4.0, flip.y + 4.0).is_none());
    // zoomed in: the picture runs past the viewer, over its buttons: they stay buttons
    sh.s.tooling.refs.view.zoom = 6.0;
    sh.pass();
    let z = sh.s.tooling.refs.pen_area.unwrap();
    let dc = (draw.x + draw.w / 2.0, draw.y + draw.h / 2.0);
    assert!(
        z.screen.contains(dc.0, dc.1),
        "(the picture covers Draw on it)"
    );
    assert!(
        refs::press_on(&sh.s, &sh.ui, dc.0, dc.1).is_none(),
        "not drawn on"
    );
    sh.click(dc);
    assert!(!sh.s.tooling.refs.view.draw_on, "Draw on it pressed: off");
    sh.click(dc);
    sh.s.tooling.refs.view.zoom = 1.0;
    sh.pass();
    // a stroke across the picture's left quarter, on its middle row: on the canvas, the
    // same place of the picture laid on it (fitted and centred)
    sh.s.tool = Tool::Brush;
    sh.s.brush_id = "aotz-040-marker".into();
    sh.s.set_brush_px(12.0);
    let a = sh.s.tooling.refs.pen_area.unwrap();
    let y = a.hit.y + a.hit.h / 2.0;
    let pts: Vec<(f32, f32)> = (0..=20)
        .map(|i| (a.hit.x + a.hit.w * (0.15 + 0.2 * i as f32 / 20.0), y))
        .collect();
    let before = painted(&sh.e);
    sh.screen_drag(&pts);
    assert!(sh.s.tooling.refs.pen_on.is_some());
    assert!(painted(&sh.e) > before, "it drew");
    let (dw, dh) = (sh.e.painter.width(), sh.e.painter.height());
    let on = refs::picture_on_canvas(dw as f32, dh as f32, 400.0, 200.0);
    let px = sh.e.painter.layer_rgba(sh.e.painter.active_layer());
    let alpha_at = |x: f32, y: f32| px[((y as u32 * dw + x as u32) * 4 + 3) as usize];
    let (cx, cy) = (on[0] + on[2] * 0.25, on[1] + on[3] * 0.5);
    assert!(
        alpha_at(cx, cy) > 128,
        "drawn where the picture's point lies"
    );
    assert_eq!(
        alpha_at(on[0] + on[2] * 0.75, cy),
        0,
        "not on the other side"
    );
    // drawing on the canvas itself still goes through the view
    let c = sh.screen((dw as f32 * 0.5, dh as f32 * 0.1));
    sh.screen_drag(&[c, (c.0 + 30.0, c.1), (c.0 + 60.0, c.1)]);
    assert!(sh.s.tooling.refs.pen_on.is_none());
    let px = sh.e.painter.layer_rgba(sh.e.painter.active_layer());
    let at = ((dh as f32 * 0.1) as u32 * dw + (dw as f32 * 0.5) as u32 + 2) as usize * 4 + 3;
    assert!(px[at] > 128, "the canvas drawn on at the pointer");

    // the drawing over the picture: made once the canvas's picture changed
    sh.s.tooling.refs.picture_changes += 1;
    assert!(refs::mirror_due(&sh.s, false).is_some(), "due");
    refs::mirror_tick(&mut sh.e, &mut sh.s);
    let (key, stamp, m) = sh.s.tooling.refs.mirror.clone().expect("made");
    assert!(
        refs::mirror_due(&sh.s, false).is_none(),
        "nothing new: not due"
    );
    let p = sh.s.tooling.refs.current().unwrap().clone();
    let m_at = |m: &[u8], u: f32| m[(((p.h / 2) * p.w + (u * p.w as f32) as u32) * 4) as usize];
    assert!(
        m_at(&m, 0.25) < 128,
        "the line, darker, where it lies on the picture"
    );
    assert_eq!(m_at(&m, 0.75), 255, "the picture elsewhere");
    // nothing changed: not made again
    refs::mirror_tick(&mut sh.e, &mut sh.s);
    assert_eq!(sh.s.tooling.refs.mirror.as_ref().unwrap().1, stamp);
    // flipped: the drawing too, made again (within a quarter of a second: when due)
    sh.s.tooling.refs.view.flip = true;
    let due = refs::mirror_due(&sh.s, false).expect("due");
    assert!(
        due > std::time::Instant::now(),
        "a quarter of a second after the last"
    );
    refs::mirror_tick(&mut sh.e, &mut sh.s);
    assert_eq!(sh.s.tooling.refs.mirror.as_ref().unwrap().0, key, "not yet");
    sh.s.tooling.refs.mirror_at = None;
    refs::mirror_tick(&mut sh.e, &mut sh.s);
    let (_, _, m) = sh.s.tooling.refs.mirror.clone().unwrap();
    assert!(m_at(&m, 0.75) < 128 && m_at(&m, 0.25) == 255, "mirrored");
    // a stroke undone: made again from the picture as it is
    sh.e.apply(&mut sh.s, &crate::state::Action::Undo);
    sh.e.apply(&mut sh.s, &crate::state::Action::Undo);
    sh.s.tooling.refs.picture_changes += 1;
    sh.s.tooling.refs.mirror_at = None;
    refs::mirror_tick(&mut sh.e, &mut sh.s);
    let (_, _, m) = sh.s.tooling.refs.mirror.clone().unwrap();
    assert_eq!(m_at(&m, 0.75), 255, "undone: gone from over the picture");
    // playing, or the viewer hidden: not made (nor due)
    sh.s.tooling.refs.picture_changes += 1;
    sh.s.playing = true;
    assert!(refs::mirror_due(&sh.s, false).is_none());
    sh.s.playing = false;
    assert!(
        refs::mirror_due(&sh.s, true).is_none(),
        "not while stroking"
    );
    sh.s.settings.reference.shown = false;
    sh.pass();
    assert!(!sh.s.tooling.refs.showing);
    assert!(refs::mirror_due(&sh.s, false).is_none());
    assert!(sh.s.tooling.refs.pen_area.is_none(), "nothing to draw on");
}

/// Beside the canvas: its share of the canvas's width, its divider dragged; in a window of
/// its own: over the canvas (presses there are its own), moved by its top, sized by its
/// corner, closed; Alt+R shows and hides either, the panel there or not.
#[test]
fn the_reference_beside_the_canvas_and_in_a_window() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.tooling
        .refs
        .add("tall.png", png_of(100, 300, [200, 200, 200, 255]))
        .unwrap();
    let alt_r = |sh: &mut Shell| {
        sh.ui.key(Key {
            name: "r".into(),
            text: Some("r".into()),
            ctrl: false,
            shift: false,
            alt: true,
        });
        sh.pass();
    };
    // (no panel: the hits the viewers record are the panel's, cleared as it's built)
    sh.s.settings.layout.dock = false;
    sh.pass();
    let whole = sh.canvas;
    sh.s.settings.reference.place = "side".into();
    alt_r(&mut sh);
    assert!(sh.s.settings.reference.shown, "Alt+R: shown");
    sh.pass();
    assert!(
        sh.canvas.w < whole.w * 0.7,
        "the canvas gives up part of its width"
    );
    let flip = sh.ref_hit("refs/side/flip");
    assert!(flip.x > sh.canvas.right(), "the reference beside it");
    // the divider, dragged left: the reference wider (no more than three quarters)
    let split = sh.s.settings.reference.split;
    let card_right = sh.canvas.right() + 12.0;
    let dx = card_right + 5.0;
    let dy = sh.canvas.y + sh.canvas.h / 2.0;
    sh.ui.pointer_moved(dx, dy);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    sh.ui.pointer_moved(dx - 200.0, dy);
    sh.pass();
    sh.ui.pointer_button(false);
    sh.pass();
    assert!(sh.s.settings.reference.split > split + 0.05, "wider");
    sh.ui.pointer_moved(10.0, dy);
    sh.pass();
    assert!(sh.s.settings.reference.split <= 0.75);
    // hidden again (no panel): Alt+R still works
    alt_r(&mut sh);
    assert!(
        !sh.s.settings.reference.shown,
        "Alt+R: hidden, the panel not there"
    );
    // in a window of its own
    sh.s.settings.reference.place = "float".into();
    alt_r(&mut sh);
    assert!(sh.s.settings.reference.shown);
    sh.s.settings.reference.float = crate::settings::FloatRect {
        x: whole.x + 100.0,
        y: whole.y + 100.0,
        w: 360.0,
        h: 420.0,
    };
    sh.pass();
    sh.pass();
    let fl = sh.s.settings.reference.float;
    let inside = (fl.x + fl.w / 2.0, fl.y + fl.h / 2.0);
    assert!(sh.canvas.contains(inside.0, inside.1), "(over the canvas)");
    assert!(
        sh.ui.over_overlay(inside.0, inside.1),
        "presses there are its own"
    );
    // its buttons and tools fit inside it
    for n in ["remove", "show", "draw"] {
        let r = sh.ref_hit(&format!("refs/float/{n}"));
        assert!(
            r.right() <= fl.x + fl.w && r.bottom() <= fl.y + fl.h,
            "{n} at {r:?} in {fl:?}"
        );
    }
    // "Draw on it" there: a press on its picture draws through it, over the canvas
    let draw = sh.ref_hit("refs/float/draw");
    sh.click((draw.x + draw.w / 2.0, draw.y + draw.h / 2.0));
    sh.pass();
    let a = sh.s.tooling.refs.pen_area.expect("its picture");
    assert!(a.floating);
    let mid = (a.hit.x + a.hit.w / 2.0, a.hit.y + a.hit.h / 2.0);
    assert!(sh.canvas.contains(mid.0, mid.1));
    let got = crate::shell::refs::press_on(&sh.s, &sh.ui, mid.0, mid.1).expect("on it");
    sh.s.tooling.refs.pen_on = Some(got);
    let d = crate::shell::refs::doc_point(&sh.s, sh.canvas, mid.0, mid.1);
    let (dw, dh) = (sh.e.painter.width() as f32, sh.e.painter.height() as f32);
    assert!(
        (d.0 - dw / 2.0).abs() < 2.0 && (d.1 - dh / 2.0).abs() < 2.0,
        "the picture's middle: the canvas's middle, not the point under it: {d:?}"
    );
    sh.s.tooling.refs.pen_on = None;
    // moved by its top
    let (bx, by) = (fl.x + 40.0, fl.y + 16.0);
    sh.ui.pointer_moved(bx, by);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    sh.ui.pointer_moved(bx + 50.0, by + 30.0);
    sh.pass();
    sh.ui.pointer_button(false);
    sh.pass();
    let moved = sh.s.settings.reference.float;
    assert!(
        (moved.x - (fl.x + 50.0)).abs() < 1.0 && (moved.y - (fl.y + 30.0)).abs() < 1.0,
        "{moved:?}"
    );
    // sized by its corner (no smaller than its tools need)
    let (cx, cy) = (moved.x + moved.w - 9.0, moved.y + moved.h - 9.0);
    sh.ui.pointer_moved(cx, cy);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    sh.ui.pointer_moved(cx - 400.0, cy - 400.0);
    sh.pass();
    sh.ui.pointer_button(false);
    sh.pass();
    let sized = sh.s.settings.reference.float;
    assert!(sized.w < moved.w && sized.h < moved.h, "{sized:?}");
    assert!(sized.w >= 280.0 && sized.h >= 330.0);
    // closed (its viewer's ×)
    let x = sh.ref_hit("refs/float/hide");
    sh.click((x.x + x.w / 2.0, x.y + x.h / 2.0));
    assert!(!sh.s.settings.reference.shown, "closed");
    assert!(
        !sh.ui.over_overlay(inside.0, inside.1),
        "the canvas takes presses again"
    );
}

/// The reference in each of its three places, as the current app's: at the top of the side
/// panel above its tabs (the panel's tab kept), beside the canvas, in a window; the place
/// picked in the viewer itself; one switch (View › Reference pictures, Alt+R) for all three.
#[test]
fn the_reference_shows_in_its_three_places() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let ws = sh.s.workspace.index();
    sh.s.panel_tab[ws] = 1;
    // corner: at the top of the panel, the panel's own tab under it
    sh.s.settings.reference.place = "corner".into();
    crate::shell::refs::toggle(&mut sh.s);
    sh.pass();
    sh.pass();
    assert!(sh.s.settings.layout.dock);
    let add = sh.ref_hit("refs/panel/add");
    let panel = crate::shell::layout::regions_with(
        W,
        H,
        sh.s.workspace,
        sh.s.settings.left_handed,
        &sh.s.settings.layout,
    )
    .panel;
    assert!(
        add.y < panel.y + panel.h * 0.5,
        "at the panel's top: {add:?}"
    );
    assert_eq!(sh.s.panel_tab[ws], 1, "the tab stays");
    assert!(
        crate::shell::panel::tabs_for(Workspace::Draw)
            .iter()
            .all(|t| t.0 != "Reference"),
        "no tab of its own"
    );
    // its viewer's ×: hidden
    let x = sh.ref_hit("refs/panel/hide");
    sh.click((x.x + x.w / 2.0, x.y + x.h / 2.0));
    assert!(!sh.s.settings.reference.shown);
    // beside the canvas: shown even before a picture is added
    sh.s.settings.reference.place = "side".into();
    crate::shell::refs::toggle(&mut sh.s);
    sh.pass();
    sh.pass();
    let canvas = sh.s.panel.canvas;
    let side = sh.ref_hit("refs/side/add");
    assert!(
        side.x > canvas.right(),
        "beside the canvas: {side:?}, {canvas:?}"
    );
    // in a window
    sh.s.settings.reference.place = "float".into();
    sh.pass();
    sh.pass();
    let fl = sh.ref_hit("refs/float/add");
    let f = sh.s.settings.reference.float;
    assert!(fl.x >= f.x && fl.y >= f.y, "in its window: {fl:?}, {f:?}");
    // hidden and shown again by the one switch, in whichever place
    crate::shell::refs::toggle(&mut sh.s);
    assert!(!sh.s.settings.reference.shown);
    crate::shell::refs::toggle(&mut sh.s);
    assert!(sh.s.settings.reference.shown);
    assert_eq!(sh.s.settings.reference.place, "float");
}

/// The ring's "Brush type": a pop-up of brushes beside it; one clicked is the brush.
#[test]
fn the_quick_rings_brush_type_picks_a_brush() {
    use crate::shell::ring::{self, Spot};
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.panel.picker.category = "pencils".into();
    // (a search typed in the Brushes tab isn't the pop-up's)
    sh.s.panel.picker.query = "ink".into();
    let at = sh.screen((200.0, 200.0));
    let spots = ring::spots(&sh.s);
    let n = spots.len();
    let c = ring::middle(Rect::new(0.0, 0.0, W, H), at, n);
    let i = spots.iter().position(|s| *s == Spot::BrushType).unwrap();
    sh.right_click(at);
    sh.click(ring::spot_at(c, i, n));
    sh.pass();
    assert!(sh.ui.overlay_open(), "the brushes pop-up");
    sh.save("tools-quick-ring-brushes");
    // its list: rows 32 tall under the kind's row (popup padding 14, row 32, gap)
    let ids = crate::shell::brushes_ui::in_kind(&sh.s, "pencils");
    assert!(ids.len() > 2);
    // (beside the ring on its right; the list under the kind's row: 14 in, 32, a gap)
    let px = c.0 + ring::radius(n) + ring::BUTTON / 2.0 + 12.0;
    let top = (c.1 - 280.0).max(8.0);
    let before = sh.s.brush_id.clone();
    let third = ids[2].clone();
    assert_ne!(third, before);
    // the third row's middle
    sh.click((px + 140.0, top + 14.0 + 32.0 + 8.0 + 2.0 * 60.0 + 30.0));
    let picked = sh.s.brush_id == third;
    assert!(picked, "a brush clicked is the brush");
    assert!(ids.contains(&sh.s.brush_id));
    assert!(!sh.ui.overlay_open(), "and the pop-up goes");
    assert_eq!(sh.s.panel.picker.query, "ink", "the tab's search kept");
    // the kind's name: a click lists the kinds, one clicked shows its brushes
    sh.right_click(at);
    sh.click(ring::spot_at(c, i, n));
    sh.pass();
    sh.click((px + 140.0, top + 14.0 + 16.0));
    assert!(sh.s.panel.ring_kinds_open, "the kinds listed");
    sh.save("tools-quick-ring-kinds");
    // (Favourites, Recent, My brushes, Sketching, then the library's: its first, the
    // fifth row)
    sh.click((px + 140.0, top + 14.0 + 32.0 + 8.0 + 4.0 * 32.0 + 16.0));
    assert!(!sh.s.panel.ring_kinds_open, "back to the brushes");
    assert_eq!(
        sh.s.panel.ring_kind,
        crate::shell::engine::brushes::categories()[0].0
    );
    assert!(sh.ui.overlay_open(), "the pop-up stays");
}

/// A right-click on the canvas opens the quick ring: its tools pick that tool, Undo keeps
/// it open, its colour opens the colour pop-up beside it, and a press elsewhere closes it.
#[test]
fn the_quick_ring_picks_tools_and_opens_the_colours_beside_it() {
    use crate::shell::ring::{self, Spot};
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let at = sh.screen((200.0, 200.0));
    let spots = ring::spots(&sh.s);
    let n = spots.len();
    let c = ring::middle(Rect::new(0.0, 0.0, W, H), at, n);
    let spot = |x: Spot| ring::spot_at(c, spots.iter().position(|s| *s == x).unwrap(), n);
    sh.right_click(at);
    sh.save("tools-quick-ring");
    sh.click(spot(Spot::Tool(Tool::Eraser)));
    assert_eq!(sh.s.tool, Tool::Eraser);
    assert!(!sh.ui.overlay_open(), "a tool closes the ring");
    // E pressed now goes back: the ring's tool is remembered as come to from the brush
    sh.right_click(at);
    sh.click(spot(Spot::Undo));
    assert!(sh.ui.overlay_open(), "the ring stays after Undo");
    // a press elsewhere closes it
    sh.click((W - 40.0, H / 2.0));
    sh.pass();
    assert!(!sh.ui.overlay_open(), "closed");
    // the colour: its pop-up beside the ring, and a colour picked there is the colour
    sh.right_click(at);
    sh.click(spot(Spot::Colour));
    sh.pass();
    assert!(sh.ui.overlay_open(), "the colour pop-up");
    let pop = sh.s.tools.popup_at.expect("opened from the ring");
    assert!(
        pop.0 >= c.0 + ring::radius(n),
        "beside the ring, on its right: {pop:?} {c:?}"
    );
    sh.save("tools-quick-ring-colour");
    let before = sh.s.colour;
    let l = sh.s.tools.layout.popup.clone().expect("its layout");
    assert!(
        l.rect.x >= c.0 + ring::radius(n),
        "drawn beside the ring: {:?}",
        l.rect
    );
    // (low in the saturation and value square: a dark colour)
    sh.click((l.sv.x + l.sv.w * 0.7, l.sv.bottom() - 8.0));
    assert_ne!(sh.s.colour, before, "picked there");
}

/// A shortcut action put on the quick ring (S18-T31) runs from it: the ring closes and the
/// action is pressed as its key; the last colours round its foot (S18-T35) paint with one
/// tap.
#[test]
fn the_quick_ring_runs_any_action_and_offers_the_last_colours() {
    use crate::shell::ring::{self, Spot};
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.settings.ring = vec![
        "colour".into(),
        "action:onion".into(),
        "tool:Eraser".into(),
        "more".into(),
    ];
    sh.s.settings.recent_colours = vec![
        "#16161a".into(),
        "#2f6fe8".into(),
        "#e8492f".into(),
        "#ffd84d".into(),
    ];
    sh.s.colour = [
        0x16 as f32 / 255.0,
        0x16 as f32 / 255.0,
        0x1a as f32 / 255.0,
        1.0,
    ];
    let at = sh.screen((200.0, 200.0));
    let spots = ring::spots(&sh.s);
    let n = spots.len();
    assert!(spots.contains(&Spot::Action("onion")));
    let c = ring::middle(Rect::new(0.0, 0.0, W, H), at, n);
    let onion = sh.s.onion;
    sh.right_click(at);
    sh.save("tools-quick-ring-actions");
    sh.click(ring::spot_at(
        c,
        spots
            .iter()
            .position(|x| *x == Spot::Action("onion"))
            .unwrap(),
        n,
    ));
    assert!(!sh.ui.overlay_open(), "the action closes the ring");
    assert_eq!(sh.s.key_taps, ["onion"], "waiting to be pressed as its key");
    // (the shell presses it as the keymap's key for it)
    for a in std::mem::take(&mut sh.s.key_taps) {
        let (name, ctrl, shift, _) = crate::devices::map::key_for(&sh.s.settings.keys, a).unwrap();
        sh.key(&name, None, ctrl, shift);
    }
    assert_ne!(sh.s.onion, onion, "the onion skin toggled");
    // the colours: the one in use left out, newest first
    let cols = ring::recent_colours(&sh.s);
    assert_eq!(cols.len(), 3);
    sh.right_click(at);
    sh.click(ring::swatch_at(c, 1, cols.len()));
    assert!(!sh.ui.overlay_open(), "a colour closes the ring");
    assert_eq!(crate::shell::panel::hex_name(sh.s.colour), "#E8492F");
    // none, when Settings says none
    sh.s.settings.ring_colours = 0;
    assert!(ring::recent_colours(&sh.s).is_empty());
}

/// After a crash (S18-T30) the start says so: the reason, and a bug report with the crash
/// in it only if asked (the report shows in the bug window before anything is sent).
#[test]
fn a_crash_is_explained_at_the_next_start_and_reported_only_if_asked() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.crash.found = Some(crate::crash::Crash {
        what: "index out of bounds: the len is 3 but the index is 5".into(),
        text: "Krayumi closed unexpectedly\nWhere: src/shell/ring.rs:845\n".into(),
        ..Default::default()
    });
    sh.s.crash.open = true;
    sh.pass();
    sh.pass();
    assert!(sh.ui.overlay_open(), "the window");
    sh.save("crash-window");
    let r = sh.ui.rect_of("dialog/crash/report").expect("Report it…");
    assert!(!sh.s.bug.open);
    sh.click((r.x + r.w / 2.0, r.y + r.h / 2.0));
    sh.pass();
    assert!(!sh.s.crash.open, "put away");
    assert!(sh.s.bug.open, "the bug window, to look at before sending");
    assert!(sh.s.bug.what.contains("ring.rs:845"), "{}", sh.s.bug.what);
    assert!(sh.s.bug.sending.is_none(), "nothing sent");
    // after a lost device: what happened, and Close
    sh.s.bug.open = false;
    sh.pass();
    sh.s.crash.lost_device = true;
    sh.s.crash.open = true;
    sh.pass();
    sh.pass();
    sh.save("crash-lost-device");
    let r = sh.ui.rect_of("dialog/crash/close").expect("Close");
    sh.click((r.x + r.w / 2.0, r.y + r.h / 2.0));
    sh.pass();
    assert!(!sh.s.crash.open && !sh.s.crash.lost_device);
}

/// S18-T44: Shift+C puts the crop frame up; its bar shows; turned by typing an angle and
/// cropped with Enter, the canvas is the frame's size, in one undo step.
#[test]
fn the_crop_frame_turns_and_crops_in_one_step() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let (w, h) = (sh.s.view.doc_w, sh.s.view.doc_h);
    sh.key("c", Some("C"), false, true);
    sh.pass();
    assert!(sh.s.tooling.crop.is_some(), "the frame is up");
    // a smaller frame, turned 5°
    {
        let fr = sh.s.tooling.crop.as_mut().unwrap();
        fr.size = (w as f32 * 0.6, h as f32 * 0.6);
    }
    sh.s.actions.push(Action::Other(format!(
        "{}5",
        crate::shell::engine::crop::ANGLE
    )));
    sh.pass();
    sh.pass();
    assert_eq!(sh.s.tooling.crop.as_ref().unwrap().angle, 5.0);
    sh.save("crop-frame");
    assert!(sh.ui.rect_of("canvas/crop/2").is_some(), "Crop on its bar");
    let steps = sh.e.painter.history_steps().0.len();
    sh.key("Return", None, false, false);
    sh.pass();
    assert!(sh.s.tooling.crop.is_none());
    assert_eq!(
        (sh.e.painter.width(), sh.e.painter.height()),
        (
            (w as f32 * 0.6).round() as u32,
            (h as f32 * 0.6).round() as u32
        )
    );
    assert_eq!(sh.e.painter.history_steps().0.len(), steps + 1, "one step");
}

/// Everything (after Colour): the timeline below, every tool in the column, every tab in
/// the panel; its tab is in the header between Colour and Review.
#[test]
fn everything_shows_the_whole_suite() {
    let Some(mut sh) = Shell::new(Workspace::Everything) else {
        return;
    };
    sh.pass();
    let r = crate::shell::layout::regions(W, H, Workspace::Everything);
    assert_eq!(
        r.strip.h,
        crate::shell::layout::strip_height(Workspace::Animate),
        "the timeline's room"
    );
    let tools = crate::shell::tools::rail_tools(Workspace::Everything);
    for t in crate::shell::tools::rail_tools(Workspace::Draw)
        .iter()
        .chain(crate::shell::tools::rail_tools(Workspace::Animate))
        .chain(crate::shell::tools::rail_tools(Workspace::Colour))
    {
        assert!(tools.contains(t), "{t:?} in Everything's column");
    }
    let tabs: Vec<&str> = crate::shell::panel::tabs_for(Workspace::Everything)
        .iter()
        .map(|t| t.0)
        .collect();
    for w in [Workspace::Draw, Workspace::Animate, Workspace::Colour] {
        for t in crate::shell::panel::tabs_for(w) {
            assert!(tabs.contains(&t.0), "{} tab in Everything's panel", t.0);
        }
    }
    let names: Vec<&str> =
        sh.s.settings
            .workspaces
            .iter()
            .map(|w| w.name.as_str())
            .collect();
    assert_eq!(
        &names[..5],
        ["Draw", "Animate", "Colour", "Everything", "Review"],
        "its tab after Colour"
    );
    sh.save("everything");
}

/// #1109: the canvas menu is one level: wherever it opens (by the window's edges too) it
/// stays inside the window, hovering down it never opens a menu beside it, its choices are
/// in it (Symmetry's as chips, the one now lit), and Escape closes it.
#[test]
fn the_canvas_menu_is_one_level_and_stays_in_the_window() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let c = sh.canvas;
    for at in [
        (c.right() - 4.0, c.y + 40.0),
        (c.x + 60.0, c.y + 40.0),
        (c.right() - 4.0, c.bottom() - 4.0),
    ] {
        sh.canvas_menu(at);
        let m = sh
            .ui
            .rect_of(&format!("{}/menu", crate::shell::canvas::MENU))
            .expect("the canvas menu");
        assert!(
            m.x >= 0.0 && m.right() <= W && m.y >= 0.0 && m.bottom() <= H,
            "inside the window: {m:?} (opened at {at:?})"
        );
        for k in ["Off", "Vertical", "Horizontal", "Both"] {
            assert!(
                sh.ui
                    .rect_of(&format!(
                        "{}/text/Symmetry › {k}",
                        crate::shell::canvas::MENU
                    ))
                    .is_some(),
                "Symmetry's {k} in the menu"
            );
        }
        let mut y = m.y + 4.0;
        while y < m.bottom() - 4.0 {
            sh.ui.pointer_moved(m.x + m.w / 2.0, y);
            sh.pass();
            assert!(
                sh.ui.submenu_shown().is_none(),
                "a menu opened beside it at y {y}"
            );
            y += 12.0;
        }
        sh.key("Escape", None, false, false);
        sh.pass();
        assert!(!sh.ui.overlay_open(), "Escape closes it");
    }
}

/// The guides' pop-up stays inside the window at any size (the user: "the guide is slipping
/// past the UI"): its card ends above the window's bottom and before its right edge.
#[test]
fn the_guides_pop_up_stays_inside_the_window() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    for (w, h) in [
        (1440.0, 900.0),
        (1280.0, 720.0),
        (1024.0, 640.0),
        (960.0, 560.0),
    ] {
        sh.size = (w, h);
        sh.pass();
        sh.s.view.reset(sh.canvas);
        if !sh.ui.overlay_open() {
            sh.s.actions.push(Action::Other("Guides settings".into()));
            sh.pass();
            sh.pass();
        }
        assert!(sh.ui.overlay_open(), "{w}×{h}: the guides' settings open");
        sh.save(&format!("guides-{w}x{h}"));
        // its card: where the overlay is, down a column through it
        let x = sh.canvas.x + 16.0 + 200.0;
        let ys: Vec<f32> = (0..(h as i32 + 200))
            .map(|y| y as f32)
            .filter(|&y| sh.ui.over_overlay(x, y))
            .collect();
        let (top, bottom) = (ys[0], *ys.last().unwrap());
        assert!(top >= 0.0 && bottom <= h, "{w}×{h}: from {top} to {bottom}");
        let xs: Vec<f32> = (0..(w as i32 + 200))
            .map(|x| x as f32)
            .filter(|&x| sh.ui.over_overlay(x, top + 20.0))
            .collect();
        assert!(
            *xs.last().unwrap() <= w,
            "{w}×{h}: its right {:?}",
            xs.last()
        );
    }
}

/// Texture & shape (920 × 860, the grids sharing the height): at smaller windows it stays
/// inside, with a grain and a dual brush picked (their sliders shown) too. Saved with
/// `PP_SAVE` to look at.
#[test]
fn texture_and_shape_fits_the_window() {
    use crate::shell::engine::brushes as br;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let bid = sh.s.paint_brush().to_string();
    let tip = br::PICTURES
        .iter()
        .find(|p| p.kind == "tip")
        .map(|p| p.id.to_string());
    let grain = br::PICTURES
        .iter()
        .find(|p| p.kind == "grain")
        .map(|p| p.id.to_string());
    for (w, h) in [(1440.0, 900.0), (1280.0, 720.0), (1024.0, 640.0)] {
        for full in [false, true] {
            let mut t = br::texture(&bid);
            if full {
                t.grain = grain.clone();
                t.dual = tip.clone();
            } else {
                t.grain = None;
                t.dual = None;
            }
            br::mine::set_texture_of(&bid, Some(t));
            sh.size = (w, h);
            sh.s.panel.picker.texture.open = true;
            sh.pass();
            sh.pass();
            sh.save(&format!("texture-{w}x{h}-{full}"));
            // the dialog's card: inside the window
            let ys: Vec<f32> = (0..(h as i32 + 100))
                .map(|y| y as f32)
                .filter(|&y| sh.ui.over_overlay(w / 2.0, y))
                .collect();
            assert!(!ys.is_empty(), "{w}×{h}: open");
            assert!(
                ys[0] >= 0.0 && *ys.last().unwrap() <= h,
                "{w}×{h}: {} to {}",
                ys[0],
                ys.last().unwrap()
            );
        }
    }
    br::mine::set_texture_of(&bid, None);
    // the brush creator's own texture group (the same picker): inside too
    sh.s.panel.picker.texture.open = false;
    for (w, h) in [(1440.0, 900.0), (1024.0, 640.0)] {
        sh.size = (w, h);
        let mut c = crate::shell::creator::Creator::new(Some(&bid));
        c.group = crate::shell::creator::texture_group();
        c.tex.grain = grain.clone();
        c.tex.dual = tip.clone();
        sh.s.panel.picker.creator = Some(c);
        sh.pass();
        sh.pass();
        sh.save(&format!("creator-texture-{w}x{h}"));
        // the Grain movement page, moving
        if let Some(c) = sh.s.panel.picker.creator.as_mut() {
            c.group = crate::shell::creator::texture_group() + 1;
            c.tex.grain_motion.moving = true;
        }
        sh.pass();
        sh.pass();
        sh.save(&format!("creator-grain-{w}x{h}"));
        // the Second brush page, one picked
        if let Some(c) = sh.s.panel.picker.creator.as_mut() {
            c.group = crate::shell::creator::texture_group() + 2;
            c.tex.dual_brush = Some(br::DualBrush {
                id: "studio-spatter".into(),
                ..br::DualBrush::default()
            });
        }
        sh.pass();
        sh.pass();
        sh.save(&format!("creator-second-{w}x{h}"));
        // the Engine page, Bristle picked (its four sliders)
        if let Some(c) = sh.s.panel.picker.creator.as_mut() {
            c.group = crate::shell::creator::texture_group() + 3;
            c.tex.engine = brush::engines::Engine::default_of("bristle").map(|e| e.spec());
        }
        sh.pass();
        sh.pass();
        sh.save(&format!("creator-engine-{w}x{h}"));
        // the Advanced page, one setting's curves open (pressure → size)
        if let Some(c) = sh.s.panel.picker.creator.as_mut() {
            c.group = crate::shell::creator::advanced_group();
            c.adv.pick = Some(0);
        }
        sh.pass();
        sh.pass();
        sh.save(&format!("creator-advanced-{w}x{h}"));
    }
    sh.s.panel.picker.creator = None;
}

/// Everything's every tool at smaller windows: the column goes to two columns; each tool's
/// button inside the column, none on another (saved with `PP_SAVE` to look at).
#[test]
fn everythings_tools_fit_small_windows() {
    if std::env::var_os("PP_SAVE").is_some()
        && let Some(mut a) = Shell::new(Workspace::Animate)
    {
        a.size = (1024.0, 640.0);
        a.pass();
        a.save("animate-1024x640");
    }
    let Some(mut sh) = Shell::new(Workspace::Everything) else {
        return;
    };
    for (w, h) in [(1440.0, 900.0), (1280.0, 720.0), (1024.0, 640.0)] {
        sh.size = (w, h);
        sh.pass();
        sh.pass();
        sh.save(&format!("everything-{w}x{h}"));
        let r = crate::shell::layout::regions(w, h, Workspace::Everything);
        let tools = sh.s.tools.layout.tools.clone();
        let rt = r.tools.expect("the column");
        assert_eq!(
            tools.len(),
            crate::shell::tools::rail_tools(Workspace::Everything).len(),
            "{w}×{h}: every tool"
        );
        for (i, (t, b)) in tools.iter().enumerate() {
            assert!(
                b.x >= rt.x && b.right() <= rt.right() && b.bottom() <= rt.bottom(),
                "{w}×{h}: {t:?} at {b:?} outside {rt:?}"
            );
            for (u, c) in &tools[i + 1..] {
                let apart =
                    b.right() <= c.x || c.right() <= b.x || b.bottom() <= c.y || c.bottom() <= b.y;
                assert!(apart, "{w}×{h}: {t:?} on {u:?}");
            }
        }
    }
}

/// An eased value (the timeline's trays): at rest it asks for no passes (no power used
/// while idle); after a long idle it still slides (it jumped to its end at once, the time
/// since the last pass taken as its step), and gets there in about its time.
#[test]
fn an_eased_value_slides_after_an_idle_and_rests() {
    use std::time::{Duration, Instant};
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let ease = |sh: &mut Shell, to: f32| {
        let mut v = 0.0;
        sh.ui
            .pass(&mut sh.r, W, H, |f| v = f.eased("check/ease", to, 0.2));
        v
    };
    assert_eq!(ease(&mut sh, 0.0), 0.0);
    assert_eq!(ease(&mut sh, 0.0), 0.0);
    assert!(
        sh.ui
            .next_pass_at()
            .is_none_or(|t| t > Instant::now() + Duration::from_millis(100)),
        "at rest: no passes asked for"
    );
    std::thread::sleep(Duration::from_millis(400));
    let first = ease(&mut sh, 1.0);
    assert!(first < 0.5, "it slides after an idle: {first}");
    assert!(sh.ui.next_pass_at().is_some(), "passes while it moves");
    let start = Instant::now();
    let mut v = first;
    while v < 1.0 && start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(12));
        v = ease(&mut sh, 1.0);
    }
    assert_eq!(v, 1.0);
    assert!(
        start.elapsed() < Duration::from_millis(400),
        "in about its time"
    );
    ease(&mut sh, 1.0);
    assert!(
        sh.ui
            .next_pass_at()
            .is_none_or(|t| t > Instant::now() + Duration::from_millis(100)),
        "there: no more passes"
    );
}

/// A stroke snapped to a shape: the Edit shape bar beside the shape offers its other
/// forms; Square makes the snapped rectangle a square (one step).
#[test]
fn the_edit_shape_bar_makes_a_snapped_rectangle_a_square() {
    use crate::shell::engine::quickshape;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.settings.quick_shape = true;
    // (strokes kept editable: a vector layer, as the engine's own checks have it)
    sh.e.apply(&mut sh.s, &crate::state::Action::NewLayer);
    let line = sh.e.painter.active_layer();
    assert!(sh.e.painter.set_lines_silent(line, true));
    sh.pass();
    let corners = [
        (300.0, 200.0),
        (700.0, 200.0),
        (700.0, 420.0),
        (300.0, 420.0),
        (300.0, 204.0),
    ];
    let mut pts = vec![corners[0]];
    for w in corners.windows(2) {
        for k in 1..=20 {
            let t = k as f32 / 20.0;
            pts.push((
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            ));
        }
    }
    // down and along, held still at the end, then lifted
    let n = pts.len();
    for (i, p) in pts.iter().enumerate() {
        let phase = if i == 0 { Phase::Down } else { Phase::Move };
        let smp = sh.sample(*p);
        sh.e.pointer(&mut sh.s, phase, smp);
    }
    sh.e.tick(
        &mut sh.s,
        std::time::Instant::now() + std::time::Duration::from_millis(700),
    );
    let smp = sh.sample(pts[n - 1]);
    sh.e.pointer(&mut sh.s, Phase::Up, smp);
    sh.pass();
    let now =
        sh.s.tooling
            .shape_now
            .clone()
            .expect("a snapped shape to edit");
    let choices = quickshape::bar_choices(&now, None, false);
    let names: Vec<&str> = choices.iter().map(|c| c.0).collect();
    assert_eq!(names, ["Straight", "Curved", "Rectangle", "Square", "Box"]);
    sh.save("tools-edit-shape-bar");
    // the bar's pill for `name`, pressed (the bar is over the canvas: a press there isn't a
    // stroke)
    let press = |sh: &mut Shell, name: &str| {
        let q = sh.s.tooling.shape_now.clone().unwrap();
        let i = quickshape::all_bar_choices(
            &q,
            None,
            sh.s.tooling.shape_solid,
            &sh.s.tooling.shape_alts,
        )
        .0
        .iter()
        .position(|c| c.0 == name)
        .unwrap_or_else(|| panic!("{name} on the bar"));
        let r = sh
            .ui
            .rect_of(&format!("canvas/shape-bar/{i}"))
            .unwrap_or_else(|| panic!("{name}'s pill"));
        sh.click((r.x + r.w / 2.0, r.y + r.h / 2.0));
        sh.pass();
    };
    press(&mut sh, "Square");
    let picked = |sh: &Shell, name: &str| {
        quickshape::bar_choices(
            sh.s.tooling.shape_now.as_ref().unwrap(),
            None,
            sh.s.tooling.shape_solid,
        )
        .iter()
        .any(|c| c.0 == name && c.2)
    };
    assert!(picked(&sh, "Square"), "Square picked");
    let h = sh.s.tooling.shape_handles.clone();
    let side = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
    assert!(
        (side(h[0], h[1]) - side(h[1], h[2])).abs() < 1.0,
        "a square"
    );
    sh.save("tools-edit-shape-bar-square");
    // and back: the rectangle as drawn
    press(&mut sh, "Rectangle");
    let h = sh.s.tooling.shape_handles.clone();
    assert!(
        (side(h[0], h[1]) - 400.0).abs() < 2.0 && (side(h[1], h[2]) - 220.0).abs() < 2.0,
        "the rectangle as drawn: {h:?}"
    );
    // a box: Flat beside it, a depth handle more
    press(&mut sh, "Box");
    assert!(picked(&sh, "Box") && sh.s.tooling.shape_solid);
    assert_eq!(
        sh.s.tooling.shape_handles.len(),
        9,
        "corners, sides and the depth"
    );
    sh.save("tools-edit-shape-bar-box");
    press(&mut sh, "Flat");
    assert!(!sh.s.tooling.shape_solid);
}

/// The quick ring (design E): dragging round the hue halo sets the colour's hue, dragging
/// round the middle ring the brush's size, and a recent brush clicked is the brush.
#[test]
fn the_quick_rings_halo_size_ring_and_recent_brushes() {
    use crate::shell::ring;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.colour = [0.9, 0.1, 0.1, 1.0];
    sh.s.settings.recent_brushes = vec!["deevad-liner".into(), "deevad-2b-pencil".into()];
    let at = sh.screen((300.0, 300.0));
    let n = ring::spots(&sh.s).len();
    let c = ring::middle(Rect::new(0.0, 0.0, W, H), at, n);
    sh.right_click(at);
    assert!(sh.ui.overlay_open());
    sh.save("tools-quick-ring-e");
    // the halo: from red round to green (120°)
    let drag = |sh: &mut Shell, pts: &[(f32, f32)]| {
        sh.ui.pointer_moved(pts[0].0, pts[0].1);
        sh.pass();
        sh.ui.pointer_button(true);
        sh.pass();
        for p in &pts[1..] {
            sh.ui.pointer_moved(p.0, p.1);
            sh.pass();
        }
        sh.ui.pointer_button(false);
        sh.pass();
    };
    let halo: Vec<(f32, f32)> = (0..=12)
        .map(|k| ring::halo_at(c, 10.0 * k as f32))
        .collect();
    drag(&mut sh, &halo);
    let [h, _, _] = crate::shell::tools::rgb_to_hsv(sh.s.colour);
    assert!((h - 120.0).abs() < 6.0, "green now: hue {h}");
    assert!(sh.ui.overlay_open(), "the ring stays");
    // the size ring: dragged round to near its end, the brush grows
    let before = sh.s.brush_scale;
    let size: Vec<(f32, f32)> = (0..=10)
        .map(|k| ring::size_at(c, 0.05 + 0.08 * k as f32))
        .collect();
    drag(&mut sh, &size);
    assert!(
        sh.s.brush_scale > before * 4.0,
        "{before} → {}",
        sh.s.brush_scale
    );
    // a recent brush: the liner (the second chip: the one in use is first)
    sh.click(ring::brush_at(c, 1));
    assert_eq!(sh.s.brush_id, "deevad-liner");
    assert!(!sh.ui.overlay_open(), "picked: the ring goes");
}

/// The pen's side button: held, the pen moved out to a button and the button let go
/// (the shell sets `ring_flick` there), that button is picked; let go near the middle,
/// nothing is and the ring stays.
#[test]
fn a_flick_with_the_pens_side_button_picks_from_the_quick_ring() {
    use crate::shell::ring::{self, Spot};
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let at = sh.screen((300.0, 300.0));
    let spots = ring::spots(&sh.s);
    let n = spots.len();
    let c = ring::middle(Rect::new(0.0, 0.0, W, H), at, n);
    sh.right_click(at);
    // let go in the middle: nothing picked
    sh.s.ring_flick = Some(c);
    sh.pass();
    assert!(sh.ui.overlay_open(), "the ring stays");
    let i = spots
        .iter()
        .position(|s| *s == Spot::Tool(Tool::Eraser))
        .unwrap();
    sh.s.ring_flick = Some(ring::spot_at(c, i, n));
    sh.pass();
    sh.pass();
    assert_eq!(sh.s.tool, Tool::Eraser, "flicked to the Eraser");
    assert!(!sh.ui.overlay_open());
}

/// The rainbow circle beside the light's colours: its page opens beside the card, dragging
/// in it changes the light and never the colour painted with, and it goes away by its own
/// circle, by a press outside and by Escape.
#[test]
fn the_rainbow_circle_picks_any_colour_for_the_light() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.actions.push(Action::Other(
        crate::shell::engine::light_guide::OPEN.into(),
    ));
    sh.pass();
    sh.s.settings.colour_wheel = false;
    sh.s.settings.colour_values = false;
    let mid = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let paint = sh.s.colour;
    let before = sh.s.colour_before;
    let any = sh.settled("lights/colour/any");
    let light = |sh: &Shell| sh.s.tooling.guides.lighting.lamps[0].colour.clone();
    let was = light(&sh);
    let page = "window/Any colour";
    sh.click(mid(any));
    let r = sh.settled(page);
    let card = sh.ui.rect_of("window/Light sources").unwrap();
    assert!(
        r.right() <= card.x || r.x >= card.right(),
        "beside its card: {r:?} and {card:?}"
    );
    // a drag across the square: the light follows, the painting colour doesn't
    let field = sh.ui.rect_of("panel/field").expect("the square");
    sh.ui
        .pointer_moved(field.x + field.w * 0.9, field.y + field.h * 0.2);
    sh.pass();
    sh.ui.pointer_button(true);
    for _ in 0..3 {
        sh.pass();
    }
    let one = light(&sh);
    assert_ne!(one, was, "the light takes the colour while it's dragged");
    sh.ui
        .pointer_moved(field.x + field.w * 0.3, field.y + field.h * 0.6);
    for _ in 0..3 {
        sh.pass();
    }
    sh.ui.pointer_button(false);
    for _ in 0..3 {
        sh.pass();
    }
    assert_ne!(light(&sh), one, "and goes on following");
    assert_eq!(sh.s.colour, paint, "the colour painted with stays");
    assert_eq!(sh.s.colour_before, before, "and the one before it");
    assert!(sh.ui.rect_of(page).is_some(), "still open");
    // its own circle puts it away
    sh.click(mid(any));
    sh.pass();
    assert!(sh.ui.rect_of(page).is_none(), "the circle closes it");
    // a press outside, and Escape (which leaves the light card itself open)
    sh.click(mid(any));
    sh.settled(page);
    let c = sh.canvas;
    let out = (c.x + 60.0, c.y + c.h * 0.3);
    let r = sh.ui.rect_of(page).unwrap();
    assert!(!r.contains(out.0, out.1), "{r:?} {out:?} {c:?}");
    sh.click(out);
    sh.pass();
    assert!(sh.ui.rect_of(page).is_none(), "a press outside closes it");
    sh.click(mid(any));
    sh.settled(page);
    // (the pointer still on the circle, as it is just after opening it)
    sh.key("Escape", None, false, false);
    sh.pass();
    assert!(sh.ui.rect_of(page).is_none(), "Escape closes it");
    assert!(sh.s.light_guide.is_some(), "the light card stays");
}

/// The names of `screen_state`'s arms: every screen `--render` knows.
fn screen_names() -> Vec<&'static str> {
    let src = include_str!("../../mod.rs");
    let from = src.find("pub fn screen_state(").unwrap();
    let to = from + src[from..].find("pub fn render_png(").unwrap();
    let mut names: Vec<&str> = Vec::new();
    for l in src[from..to].lines() {
        let l = l.trim();
        if (l.starts_with('"') || l.starts_with("| \""))
            && (l.contains("=>") || l.starts_with('|') || l.ends_with('"'))
        {
            let arm = l.split("=>").next().unwrap();
            names.extend(arm.split('"').skip(1).step_by(2));
        }
    }
    names.extend([
        "hub-practice",
        "hub-library",
        "hub-progress",
        "hub-community",
    ]);
    names.sort_unstable();
    names.dedup();
    names
}

/// Escape puts away every window whose × says "Close (Esc)", on every screen.
#[test]
fn escape_closes_every_window_with_a_close_button() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.ui.tooltips = false;
    sh.ui.smooth_scroll = false;
    sh.ui.spill_check = true;
    let (mut left, mut seen) = (Vec::new(), 0);
    // (a film being saved: its window stays till it's done or cancelled)
    for name in screen_names().into_iter().filter(|n| *n != "film") {
        crate::shell::corner_cards::close();
        let Some(s) = crate::shell::screen_state(name) else {
            continue;
        };
        sh.s = s;
        for _ in 0..3 {
            sh.pass();
        }
        sh.ui.floating.clear();
        sh.pass();
        let shown: Vec<String> = std::mem::take(&mut sh.ui.floating)
            .into_iter()
            .map(|w| w.0)
            .filter(|w| sh.ui.rect_of(&format!("{w}/close")).is_some())
            .collect();
        if shown.is_empty() {
            continue;
        }
        seen += 1;
        // (a menu or a field open in it has the first)
        for _ in 0..2 {
            sh.key("Escape", None, false, false);
            sh.pass();
        }
        sh.ui.floating.clear();
        sh.pass();
        for (w, _) in std::mem::take(&mut sh.ui.floating) {
            if shown.contains(&w) {
                left.push(format!("{name}: {w}"));
            }
        }
    }
    assert!(seen > 25, "only {seen} looked at");
    assert!(left.is_empty(), "Escape left open: {left:#?}");
}

/// Two windows open: Escape puts away the top one, and a second press the other.
#[test]
fn escape_closes_one_window_at_a_time() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.actions.push(Action::Other(
        crate::shell::engine::light_guide::OPEN.into(),
    ));
    sh.s.xp.badges_open = true;
    for _ in 0..3 {
        sh.pass();
    }
    assert!(sh.s.light_guide.is_some() && sh.s.xp.badges_open);
    let open =
        |sh: &Shell| usize::from(sh.s.light_guide.is_some()) + usize::from(sh.s.xp.badges_open);
    for left in [1, 0] {
        sh.key("Escape", None, false, false);
        sh.pass();
        assert_eq!(open(&sh), left);
    }
}

/// Every pop-up is the same frosted glass (`kit::glass`, docs/design/GUIDELINES.md section
/// 6): on every screen `--render` knows, in both themes, each floating `window/…` has glass
/// for its back and nothing solid laid over most of it.
#[test]
fn every_pop_up_is_glass() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.ui.tooltips = false;
    sh.ui.smooth_scroll = false;
    sh.ui.spill_check = true;
    sh.ui.frosted = true;
    let names = screen_names();
    let (mut bad, mut seen) = (Vec::new(), std::collections::BTreeSet::new());
    let mut screens = 0;
    for name in names {
        crate::shell::corner_cards::close();
        let Some(s) = crate::shell::screen_state(name) else {
            continue;
        };
        screens += 1;
        for _ in 0..3 {
            if sh.ui.overlay_open() {
                sh.key("Escape", None, false, false);
            }
        }
        sh.s = s;
        for _ in 0..3 {
            sh.pass();
        }
        sh.ui.floating.clear();
        sh.pass();
        let k = sh.ui.scale;
        let quads: Vec<_> = sh.ui.shown().to_vec();
        for (w, r) in std::mem::take(&mut sh.ui.floating) {
            seen.insert(w.clone());
            let near = |q: &krayumi_gpu::Quad| {
                let b = q.rect_xywh().map(|v| v / k);
                (b[0] - r.x).abs() < 2.0
                    && (b[1] - r.y).abs() < 2.0
                    && (b[2] - r.w).abs() < 3.0
                    && (b[3] - r.h).abs() < 3.0
            };
            let Some(at) = quads.iter().position(|q| q.is_frosted() && near(q)) else {
                bad.push(format!("{name}: {w} has no glass back"));
                continue;
            };
            let covers = |q: &krayumi_gpu::Quad| {
                let b = q.rect_xywh().map(|v| v / k);
                let x = (b[0] + b[2]).min(r.right()) - b[0].max(r.x);
                let y = (b[1] + b[3]).min(r.bottom()) - b[1].max(r.y);
                q.is_solid() && x.max(0.0) * y.max(0.0) > 0.6 * r.w * r.h
            };
            // (the backs under this one don't count, only what's laid on it)
            if quads[at + 1..].iter().any(covers) {
                bad.push(format!("{name}: {w} has a solid sheet over its glass"));
            }
        }
    }
    bad.sort();
    bad.dedup();
    eprintln!("{screens} screens, {} pop-ups: {seen:?}", seen.len());
    assert!(screens > 80 && seen.len() > 30, "too few looked at");
    assert!(bad.is_empty(), "not glass:\n{}", bad.join("\n"));
}

/// Every window, every tool's settings and the menus of the header and the canvas, at a
/// small and a common window size: nothing they hold is drawn outside their card (the
/// toolkit notes what is, with `spill_check`).
#[test]
fn nothing_shows_outside_its_pop_up_or_window() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.ui.tooltips = false;
    sh.ui.smooth_scroll = false;
    sh.ui.spill_check = true;
    fn fresh(sh: &mut Shell, ws: Workspace) {
        for _ in 0..3 {
            if sh.ui.overlay_open() {
                sh.key("Escape", None, false, false);
            }
        }
        let mut s = State::demo();
        s.workspace = ws;
        s.tool = crate::shell::tools::default_tool(ws);
        s.project.unsaved = true;
        sh.s = s;
        sh.pass();
        sh.s.view.reset(sh.canvas);
        sh.pass();
    }
    fn look(sh: &mut Shell, what: &str, out: &mut Vec<String>) {
        sh.pass();
        sh.pass();
        sh.ui.spills.clear();
        sh.pass();
        if let Some(x) = sh.ui.spills.first() {
            out.push(format!("{what}: {x}"));
        }
    }
    type Setup = fn(&mut State);
    let windows: Vec<(&str, Setup)> = vec![
        ("new", |s| {
            s.dialogs.new_project.show(&s.settings.clone());
            s.dialogs.new_project.custom = true;
        }),
        ("about", |s| s.dialogs.about.open = true),
        ("project", crate::shell::dialogs::open_project_settings),
        ("canvas", |s| {
            let (a, b) = (s.view.doc_w, s.view.doc_h);
            s.dialogs.canvas.show(a, b, 300.0)
        }),
        ("workspaces", |s| s.dialogs.workspaces.open = true),
        ("style", |s| s.dialogs.style.show(1, "Layer 1")),
        ("cut", crate::shell::scenes_ui::open_cut_settings),
        ("composer", crate::shell::compose_ui::open),
        ("brush creator", |s| {
            s.panel.picker.creator = Some(crate::shell::creator::Creator::new(Some("deevad-liner")))
        }),
        ("texture", |s| s.panel.picker.texture.open = true),
        ("export", |s| s.export.open = true),
        ("adjust", |s| s.adjust = Some(Default::default())),
        ("frame delete", |s| s.strips.delete_ask = Some(1)),
        ("quit", |s| {
            s.project.name = "The fox and the lantern, scene 12, final".into();
            s.actions.push(Action::File("Quit".into()))
        }),
    ];
    let mut out = Vec::new();
    for (w, h) in [(1280.0, 800.0), (1440.0, 900.0)] {
        sh.size = (w, h);
        for (name, set) in &windows {
            fresh(&mut sh, Workspace::Draw);
            set(&mut sh.s);
            look(&mut sh, &format!("{w}×{h} {name}"), &mut out);
        }
        for i in 0..crate::shell::dialogs::SECTIONS.len() {
            fresh(&mut sh, Workspace::Draw);
            sh.s.dialogs.settings.open = true;
            sh.s.dialogs.settings.section = i;
            look(&mut sh, &format!("{w}×{h} settings {i}"), &mut out);
        }
        for ws in [Workspace::Draw, Workspace::Everything] {
            for t in crate::shell::tools::ALL_TOOLS {
                fresh(&mut sh, ws);
                sh.s.tool = t;
                sh.pass();
                let (_, _, button) = crate::shell::canvas::pill_of(&sh.s);
                sh.s.actions.push(Action::Other(button.into()));
                look(&mut sh, &format!("{w}×{h} {ws:?} {t:?} settings"), &mut out);
            }
        }
        // the header's menus, the quick ring and the canvas's menu
        fresh(&mut sh, Workspace::Draw);
        let lay = sh.s.header.layout;
        let mid = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        for (name, at) in [("File", lay.file), ("View", lay.view)] {
            sh.click(mid(at));
            look(&mut sh, &format!("{w}×{h} {name} menu"), &mut out);
            fresh(&mut sh, Workspace::Draw);
        }
        let c = mid(sh.canvas);
        sh.canvas_menu(c);
        look(&mut sh, &format!("{w}×{h} canvas menu"), &mut out);
    }
    assert!(out.is_empty(), "drawn outside:\n{}", out.join("\n"));
}

#[test]
fn review_comment_mode_leaves_a_note_where_you_click() {
    let Some(mut sh) = Shell::new(Workspace::Review) else {
        return;
    };
    let before = sh.s.notes.len();
    // C turns comment mode on; a click on the drawing picks the place
    sh.key("c", Some("c"), false, false);
    assert!(sh.s.panel.commenting, "comment mode on");
    let at = sh.screen((300.0, 200.0));
    sh.click(at);
    let (dx, dy) = sh.s.panel.comment_at.expect("a place picked");
    assert!(
        (dx - 300.0).abs() < 2.0 && (dy - 200.0).abs() < 2.0,
        "{dx},{dy}"
    );
    // typed and posted with Enter: a note on this frame, at that place
    sh.typed("Fix the hand");
    sh.key("Return", None, false, false);
    assert_eq!(sh.s.notes.len(), before + 1);
    let n = sh.s.notes.last().unwrap();
    assert_eq!(n.text, "Fix the hand");
    assert_eq!(n.frame, sh.s.frame);
    let (nx, ny) = n.at.expect("its place kept");
    assert!((nx - 300.0).abs() < 2.0 && (ny - 200.0).abs() < 2.0);
    assert!(sh.s.panel.comment_at.is_none(), "the card closes");
    assert!(sh.s.panel.commenting, "still commenting");
    // Escape on a new place: nothing posted; C again: off
    sh.click(sh.screen((100.0, 100.0)));
    let picked = sh.s.panel.comment_at;
    assert!(picked.is_some());
    // a click on the open card's edge (not its field or buttons) keeps the place
    let (sx, sy) = sh.screen((100.0, 100.0));
    let card_x = (sx + 14.0)
        .min(sh.canvas.right() - 300.0 - 8.0)
        .max(sh.canvas.x + 8.0);
    let card_y = (sy - 10.0)
        .min(sh.canvas.bottom() - 92.0 - 8.0)
        .max(sh.canvas.y + 8.0);
    sh.click((card_x + 4.0, card_y + 88.0));
    assert_eq!(
        sh.s.panel.comment_at, picked,
        "the card's edge isn't a new place"
    );
    sh.key("Escape", None, false, false);
    assert!(sh.s.panel.comment_at.is_none());
    assert_eq!(sh.s.notes.len(), before + 1);
    sh.key("c", Some("c"), false, false);
    assert!(!sh.s.panel.commenting);
    // the button: on, then off again (the comment area under it doesn't take its click)
    let mid = sh.canvas.x + sh.canvas.w / 2.0;
    let button = |sh: &Shell| {
        *sh.s
            .canvas_ui
            .iter()
            .find(|r| r.y < sh.canvas.y + 20.0 && r.x > mid && r.w > 60.0)
            .unwrap_or_else(|| panic!("the Comment button: {:?} {:?}", sh.canvas, sh.s.canvas_ui))
    };
    let b = button(&sh);
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(sh.s.panel.commenting, "the button turns it on");
    let b = button(&sh);
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(!sh.s.panel.commenting, "and off");
}

/// Help's Show me: the File menu opens and its Export… item is lit; the canvas menu opens
/// for Artboards…; a tool on the rail is lit in place; pressing the control puts it out.
#[test]
fn show_me_opens_the_way_and_lights_the_control() {
    use crate::shell::help::catalogue;
    use crate::shell::spotlight::{plan, start};
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    // from the Help window's button
    crate::shell::help_ui::open_here(&mut sh.s);
    sh.s.help.entry = Some("file.export".into());
    sh.pass();
    sh.pass();
    let b = sh.ui.rect_of("help/show-me").expect("Show me on the card");
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(!sh.s.help.open, "Help steps aside");
    for _ in 0..3 {
        sh.pass();
    }
    let item = sh
        .ui
        .rect_of("header/file/text/Export…")
        .expect("the File menu opened, Export… in it");
    assert!(sh.s.spotlight.is_some());
    sh.save("show-me-export");
    // the canvas menu, for Artboards…
    sh.s.spotlight = None;
    sh.key("Escape", None, false, false);
    let spot = plan(catalogue().get("artboards").unwrap(), &sh.s).unwrap();
    start(&mut sh.s, spot);
    for _ in 0..3 {
        sh.pass();
    }
    assert!(sh.ui.rect_of("canvas/menu/text/Artboards…").is_some());
    sh.save("show-me-artboards");
    sh.s.spotlight = None;
    sh.key("Escape", None, false, false);
    // a tool: lit where it is; pressing it puts the light out (and picks it)
    let spot = plan(catalogue().get("tool.gradient").unwrap(), &sh.s).unwrap();
    start(&mut sh.s, spot);
    sh.pass();
    sh.pass();
    let t = sh.ui.rect_of("tools/Gradient").unwrap();
    sh.save("show-me-tool");
    sh.click((t.x + t.w / 2.0, t.y + t.h / 2.0));
    assert!(sh.s.spotlight.is_none(), "used: done");
    assert_eq!(sh.s.tool, crate::state::Tool::Gradient);
    let _ = item;
}

/// The Shape tool's chip: a click changes the kind; Shape layer and a
/// polygon's sides work from their pills (the engine leaves the Shape tool's actions to it).
#[test]
fn the_shape_chip_and_its_pills_work() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.tool = crate::state::Tool::Shape;
    sh.pass();
    sh.pass();
    let c = sh.ui.rect_of("canvas/shape-kind").expect("the kind's chip");
    sh.click((c.x + 10.0, c.y + c.h / 2.0));
    assert_eq!(sh.s.tooling.shape_kind, ShapeKind::Rectangle);
    sh.click((c.x + 10.0, c.y + c.h / 2.0));
    assert_eq!(sh.s.tooling.shape_kind, ShapeKind::Ellipse);
    let p = sh.ui.rect_of("canvas/shape-layer").unwrap();
    sh.click((p.x + p.w / 2.0, p.y + p.h / 2.0));
    assert!(sh.s.tooling.shape_layer, "Shape layer: on");
    sh.pass();
    let c = sh.ui.rect_of("canvas/shape-kind").unwrap();
    sh.click((c.x + 10.0, c.y + c.h / 2.0));
    assert_eq!(sh.s.tooling.shape_kind, ShapeKind::Polygon);
    sh.pass();
    let m = sh.ui.rect_of("canvas/shape-more").unwrap();
    sh.click((m.x + m.w / 2.0, m.y + m.h / 2.0));
    assert_eq!(sh.s.tooling.shape_sides, 7);
}

/// Quick mask in the window (each pass ticking the engine): Q, a stroke, Q: the stroke is
/// the selection, the layer unpainted.
#[test]
fn quick_mask_paints_the_selection_in_the_window() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    // (a project of one's own, not the sample)
    sh.s.sheet.demo = false;
    sh.pass();
    sh.pass();
    let layer = sh.e.painter.active_layer();
    let before = sh.e.painter.layer_rgba(layer);
    let tick = |sh: &mut Shell| {
        sh.e.tick(&mut sh.s, std::time::Instant::now());
        sh.pass();
    };
    sh.key("q", Some("q"), false, false);
    tick(&mut sh);
    tick(&mut sh);
    assert_ne!(sh.e.painter.quick_mask_layer(), 0, "quick mask on");
    sh.canvas_drag(&[(300.0, 300.0), (500.0, 320.0), (700.0, 300.0)]);
    sh.pass();
    sh.key("q", Some("q"), false, false);
    sh.pass();
    assert_eq!(sh.e.painter.quick_mask_layer(), 0);
    assert!(sh.s.tooling.selection.is_some(), "the stroke selected");
    assert_eq!(
        sh.e.painter.layer_rgba(layer),
        before,
        "the layer unpainted"
    );
}

/// Every named control drawn in each workspace (a writing aid for guide mode's map).
#[test]
#[ignore = "prints the controls' names"]
fn list_named_controls() {
    krayumi_ui::ui::keep_names(true);
    let mut all = std::collections::BTreeSet::new();
    for ws in Workspace::ALL {
        let Some(mut sh) = Shell::new(ws) else {
            return;
        };
        sh.pass();
        sh.pass();
        for (n, _) in sh.ui.named_rects() {
            let n: String = n
                .chars()
                .map(|c| if c.is_ascii_digit() { '#' } else { c })
                .collect();
            all.insert(n);
        }
    }
    for n in all {
        println!("{n}");
    }
}

/// Guide mode: every control in every workspace (and the header's and canvas's menus'
/// items) has a Help card to show.
#[test]
fn every_control_has_a_card_in_guide_mode() {
    use crate::shell::guide::entry_for;
    krayumi_ui::ui::keep_names(true);
    let mut missing = std::collections::BTreeSet::new();
    let mut seen = 0;
    for ws in Workspace::ALL {
        let Some(mut sh) = Shell::new(ws) else {
            return;
        };
        let mut look = |sh: &mut Shell| {
            sh.pass();
            sh.pass();
            for (n, _) in sh.ui.named_rects() {
                // (what isn't a control of its own: scroll areas, a menu's rows by number,
                // the regions)
                if n.ends_with("/scroll")
                    || n.ends_with("/scroll/bar")
                    || n.contains("/item/")
                    || n.ends_with("/menu")
                    || n.ends_with("/button")
                    || n.starts_with("region/")
                    || n.starts_with("guide/")
                {
                    continue;
                }
                seen += 1;
                if entry_for(&n, &sh.s).is_none() {
                    missing.insert(n);
                }
            }
        };
        look(&mut sh);
        if ws == Workspace::Draw {
            for m in ["header/file", "header/view", "header/help"] {
                let b = sh.ui.rect_of(&format!("{m}/button")).unwrap();
                sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
                look(&mut sh);
                sh.key("Escape", None, false, false);
            }
            let c = sh.canvas;
            sh.canvas_menu((c.x + c.w / 2.0, c.y + c.h / 2.0));
            look(&mut sh);
            sh.key("Escape", None, false, false);
        }
    }
    krayumi_ui::ui::keep_names(false);
    assert!(seen > 100, "controls looked at: {seen}");
    assert!(missing.is_empty(), "no card for: {missing:?}");
}

/// Guide mode in use: a tool's press opens its card (the tool isn't picked); the canvas's
/// opens the tool in use's; Escape leaves.
#[test]
fn guide_mode_shows_what_a_control_is() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    // a click as the window routes it: guide mode takes it first
    let click = |sh: &mut Shell, p: (f32, f32)| {
        sh.ui.pointer_moved(p.0, p.1);
        sh.pass();
        if crate::shell::guide::catches(&mut sh.s, &sh.ui, p.0, p.1, true) {
            crate::shell::guide::catches(&mut sh.s, &sh.ui, p.0, p.1, false);
            sh.pass();
        } else {
            sh.click(p);
        }
    };
    crate::shell::guide::toggle(&mut sh.s);
    sh.pass();
    sh.pass();
    let g = sh.ui.rect_of("tools/Gradient").unwrap();
    let before = sh.s.tool;
    click(&mut sh, (g.x + g.w / 2.0, g.y + g.h / 2.0));
    sh.pass();
    assert!(sh.s.help.open, "its card");
    assert_eq!(sh.s.help.entry.as_deref(), Some("tool.gradient"));
    assert_eq!(sh.s.tool, before, "the tool not picked");
    sh.save("guide-mode-card");
    // the canvas: the tool in use's card, nothing painted
    sh.s.help.open = false;
    sh.pass();
    let changes = sh.e.painter.history_changes();
    let c = sh.canvas;
    click(&mut sh, (c.x + c.w / 2.0, c.y + c.h / 2.0));
    sh.pass();
    assert_eq!(sh.s.help.entry.as_deref(), Some("tool.brush"));
    assert_eq!(sh.e.painter.history_changes(), changes, "nothing painted");
    sh.s.help.open = false;
    sh.pass();
    sh.save("guide-mode");
    sh.key("Escape", None, false, false);
    assert!(!sh.s.guide.on, "Escape leaves");
}

/// The First steps tour, start to end: each step lit, moving on when it's done (a tool
/// picked, a stroke, another brush and colour, the Layer tab, a new layer, an undo) or on
/// Next; ticked as done at the end.
#[test]
fn the_first_steps_tour_runs_start_to_end() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.project.unsaved = false;
    crate::shell::tour::start(&mut sh.s, "first-steps");
    for _ in 0..4 {
        sh.pass();
    }
    let at = |sh: &Shell| sh.s.tour.as_ref().map_or(usize::MAX, |r| r.at);
    let press = |sh: &mut Shell, name: &str| {
        let r = sh
            .ui
            .rect_of(name)
            .unwrap_or_else(|| panic!("{name} shows"));
        sh.click((r.x + r.w / 2.0, r.y + r.h / 2.0));
        sh.pass();
        sh.pass();
    };
    assert_eq!(at(&sh), 0);
    sh.save("tour-welcome");
    press(&mut sh, "tour/next");
    assert_eq!(at(&sh), 1, "on to the brush");
    sh.s.tool = Tool::Eraser;
    sh.pass();
    sh.pass();
    sh.save("tour-tool-rail");
    press(&mut sh, "tools/Brush");
    assert_eq!(at(&sh), 2, "the Brush picked");
    let c = sh.canvas;
    let (a, b) = (
        sh.s.view.to_doc(c, c.x + 200.0, c.y + 200.0),
        sh.s.view.to_doc(c, c.x + 400.0, c.y + 260.0),
    );
    sh.canvas_drag(&[a, b]);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.pass();
    assert_eq!(at(&sh), 3, "drawn");
    sh.s.brush_id = "deevad-liner".into();
    sh.pass();
    sh.pass();
    assert_eq!(at(&sh), 4, "another brush");
    // size and opacity (#1113): a stroke moves on
    sh.canvas_drag(&[a, b]);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.pass();
    assert_eq!(at(&sh), 5, "size and opacity, then drawn");
    sh.s.colour = [0.2, 0.4, 0.9, 1.0];
    sh.pass();
    sh.pass();
    assert_eq!(at(&sh), 6, "another colour");
    sh.save("tour-layer-tab");
    let i = crate::shell::panel::tabs_for(Workspace::Draw)
        .iter()
        .position(|t| t.0 == "Layer")
        .unwrap();
    press(&mut sh, &format!("panel/tab/{i}"));
    assert_eq!(at(&sh), 7, "the Layer tab");
    press(&mut sh, "panel/new-layer");
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.pass();
    assert_eq!(at(&sh), 8, "a layer added");
    // (the window says whether there's anything to undo)
    sh.s.can_undo = sh.e.painter.can_undo();
    press(&mut sh, "header/undo");
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.pass();
    assert_eq!(at(&sh), 9, "undone");
    press(&mut sh, "tour/next");
    sh.save("tour-help");
    press(&mut sh, "tour/next");
    assert!(sh.s.tour.is_none(), "finished");
    assert!(sh.s.settings.tours_done.iter().any(|t| t == "first-steps"));
}

/// Try it from a Help card: the control lit with "Your turn"; using it says so.
#[test]
fn try_it_waits_for_the_control_to_be_used() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.help.show(Some("tool.gradient"));
    sh.pass();
    sh.pass();
    let b = sh.ui.rect_of("help/try-it").expect("Try it on the card");
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    sh.pass();
    sh.pass();
    assert!(!sh.s.help.open);
    assert!(sh.s.spotlight.as_ref().is_some_and(|s| s.try_it));
    sh.save("try-it");
    let g = sh.ui.rect_of("tools/Gradient").unwrap();
    sh.click((g.x + g.w / 2.0, g.y + g.h / 2.0));
    sh.pass();
    assert_eq!(sh.s.tool, Tool::Gradient, "it worked as usual");
    assert!(sh.s.spotlight.is_some(), "That's it! shows");
    sh.save("try-it-done");
    let d = sh.ui.rect_of("spotlight/done").unwrap();
    sh.click((d.x + d.w / 2.0, d.y + d.h / 2.0));
    sh.pass();
    assert!(sh.s.spotlight.is_none());
}

/// Help › Take a tour… lists the tours; Start begins one.
#[test]
fn the_tours_list_starts_a_tour() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.project.unsaved = false;
    sh.s.tours_ui = true;
    sh.pass();
    sh.pass();
    sh.save("tours-list");
    let b = sh.ui.rect_of("tours/start/first-steps").unwrap();
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    sh.pass();
    assert!(!sh.s.tours_ui && sh.s.tour.is_some());
}

/// Every tour from start to end: each step's control shows where it says (none lights up
/// nothing), Next where it's Next, and each wait met as the person would meet it.
#[test]
fn every_tour_runs_and_lights_real_controls() {
    use crate::shell::tour::{TOURS, Target, Wait, start};
    let mut problems = Vec::new();
    for tour in TOURS {
        let Some(mut sh) = Shell::new(Workspace::Draw) else {
            return;
        };
        sh.s.project.unsaved = false;
        start(&mut sh.s, tour.id);
        for _ in 0..4 {
            sh.pass();
        }
        let n = (tour.steps)().len();
        let mut guard = 0;
        while let Some(run) = sh.s.tour.clone() {
            guard += 1;
            if guard > 40 {
                problems.push(format!("{}: stuck at step {}", tour.id, run.at));
                break;
            }
            let st = run.steps[run.at].clone();
            sh.pass();
            sh.pass();
            // its control is on the screen
            let rect = match &st.target {
                Target::Nothing => None,
                Target::Element(e) => Some(sh.ui.rect_of(e).ok_or(e.to_string())),
                Target::PanelTab(l) => Some(
                    crate::shell::panel::tabs_for(sh.s.workspace)
                        .iter()
                        .position(|t| t.0 == *l)
                        .and_then(|i| sh.ui.rect_of(&format!("panel/tab/{i}")))
                        .ok_or(format!("panel tab {l}")),
                ),
                Target::WorkspaceTab(w) => Some(
                    sh.s.settings
                        .workspaces
                        .iter()
                        .position(|d| d.name == *w)
                        .and_then(|i| sh.ui.rect_of(&format!("header/tab/{i}")))
                        .ok_or(format!("workspace tab {w}")),
                ),
            };
            if let Some(Err(what)) = &rect {
                problems.push(format!(
                    "{} step {} ({}): {what} not shown",
                    tour.id,
                    run.at + 1,
                    st.title
                ));
            }
            meet(&mut sh, &st.wait);
            sh.pass();
            sh.pass();
            // (what a step opened goes again, as the person would close it)
            if sh.s.help.open {
                sh.s.help.open = false;
            }
            if sh.s.guide.on {
                crate::shell::guide::toggle(&mut sh.s);
            }
            sh.s.adjust = None;
            sh.s.playing = false;
            if sh.s.tour.as_ref().is_some_and(|r| r.at == run.at) && st.wait != Wait::Menu("") {
                // (not moved on: say so once)
                if guard > 2 * n {
                    problems.push(format!("{} step {}: didn't move on", tour.id, run.at + 1));
                    break;
                }
            }
        }
        if !sh.s.settings.tours_done.iter().any(|t| t == tour.id)
            && !problems.iter().any(|p| p.starts_with(tour.id))
        {
            problems.push(format!("{}: not ticked as done", tour.id));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A tour's or practice task's wait met, as the person would meet it.
fn meet(sh: &mut Shell, wait: &crate::shell::tour::Wait) {
    use crate::shell::tour::Wait;
    // (an undo needs something drawn first, seen by the step)
    if *wait == Wait::Undo && sh.s.tooling.history_done == 0 {
        sh.s.tooling.history_done = 3;
        sh.pass();
    }
    let s = &mut sh.s;
    match *wait {
        Wait::Next => {
            let b = sh.ui.rect_of("tour/next").expect("Next");
            sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
        }
        Wait::Tool(t) => {
            // (the tool's own button, as the person would)
            let (name, _, _) = crate::shell::tools::tool_info(t);
            match sh.ui.rect_of(&format!("tools/{name}")) {
                Some(b) => sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0)),
                None => sh.s.tool = t,
            }
        }
        Wait::Drew => s.tooling.history_done += 1,
        Wait::Brush => s.brush_id = format!("{}-other", s.brush_id),
        Wait::Colour => s.colour = [0.31, 0.62, 0.21, 1.0],
        Wait::PanelTab(l) => {
            let i = crate::shell::panel::tabs_for(s.workspace)
                .iter()
                .position(|t| t.0 == l)
                .unwrap();
            s.panel_tab[s.workspace.index()] = i;
        }
        Wait::MoreLayers => s.actions.push(crate::state::Action::NewLayer),
        Wait::Undo => s.tooling.history_done = 0,
        Wait::Menu(_) => {}
        Wait::Workspace(w) => {
            let id = format!("{w:?}").to_lowercase();
            crate::shell::workspaces::switch(s, &id);
        }
        Wait::MoreCels(k) => {
            for _ in 0..k {
                s.sheet.tracks[0]
                    .cels
                    .push(crate::shell::engine::frames::sheet::Cel::new(
                        9,
                        1,
                        Default::default(),
                    ));
            }
        }
        Wait::Onion => s.onion = true,
        Wait::Playing => s.playing = true,
        Wait::Blend => s.layers[0].blend = brush::Blend::Multiply,
        Wait::Clipped => s.layers[0].clip = true,
        Wait::Masked => s.layers[0].mask = true,
        Wait::Selection => s.tooling.selection = Some([0.0, 0.0, 10.0, 10.0]),
        Wait::TextLayer => s.layers[0].text = true,
        Wait::ShapeLayer => s.layers[0].shape = true,
        Wait::FillLayer => s.layers[0].fill = true,
        Wait::SpeedLines => s.layers[0].speed_lines = true,
        Wait::LineLayer => s.layers[0].lines = true,
        Wait::Artboards(k) => {
            for _ in 0..k {
                s.artboards.push(crate::shell::engine::artboards::Artboard {
                    name: "A".into(),
                    x: 0,
                    y: 0,
                    w: 10,
                    h: 10,
                });
            }
        }
        Wait::Model(with) => {
            s.paint3d.open = true;
            if with {
                let m = crate::shell::engine::paint3d::mesh::parse_obj(
                    "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1 2/2 3/3\n",
                )
                .unwrap();
                s.paint3d.source = Some(crate::shell::engine::paint3d::Source::of_mesh("m", &m));
            }
        }
        Wait::Symmetry => s.tooling.guides.symmetry.mode = "vertical".into(),
        Wait::Note => s.notes.push(crate::state::Note {
            author: "A".into(),
            text: "t".into(),
            frame: 0,
            colour: [0.0; 4],
            resolved: false,
            at: None,
            ..Default::default()
        }),
        Wait::Guide => crate::shell::guide::toggle(s),
        Wait::HelpOpen => s.help.open = true,
        Wait::Adjust => s.adjust = Some(Default::default()),
        Wait::Balance => {
            let mut a = crate::shell::engine::adjust::AdjustUi {
                kind: crate::shell::engine::adjust::BALANCE,
                ..Default::default()
            };
            a.balance[0][0] = 0.3;
            s.adjust = Some(a);
        }
        Wait::Kaleidoscope => {
            s.tooling.guides.symmetry.mode = "radial".into();
            s.tooling.guides.symmetry.mirror = true;
            s.tooling.guides.symmetry.n = 8.0;
        }
        Wait::GridMm => {
            s.tooling.guides.grid.on = true;
            s.tooling.guides.grid.unit = "mm".into();
        }
        Wait::SteadyHands => s.settings.steady_hands = 0.5,
        Wait::BreakReminder => s.settings.break_every = 30,
        Wait::Voice => s.settings.voice_commands = true,
        Wait::TwoViews => crate::shell::views_ui::toggle(s),
        Wait::Replied => {
            let n = crate::shell::notes_ui::new_note(s, "Hi", 0, None, false);
            crate::shell::notes_ui::add(s, n);
            let i = s.notes.len() - 1;
            crate::shell::notes_ui::reply(s, i, "Hello");
        }
        Wait::Moodboard => {
            s.board.open = true;
            crate::shell::moodboard_ui::add_picture(&mut s.board, "x.png", 10, 10);
            s.board.picks += 1;
        }
        Wait::Tabs => {
            s.tabs.names = vec![Default::default(), Default::default()];
        }
        Wait::Aligned => s.aligns += 1,
        Wait::SelStroked => s.sel_strokes += 1,
        Wait::ScreenPicked => s.screen_picks += 1,
        Wait::Posed => {
            s.mannequin
                .guides
                .push((1, crate::shell::engine::mannequin::Spec::default()));
            s.tooling.history_done += 2;
        }
        Wait::Windowed => {
            s.mannequin.windowed += 1;
            s.mannequin
                .guides
                .push((1, crate::shell::engine::mannequin::Spec::default()));
            s.tooling.history_done += 2;
        }
        Wait::Fisted => {
            s.mannequin.hands_posed += 1;
            s.mannequin
                .guides
                .push((1, crate::shell::engine::mannequin::Spec::default()));
            s.tooling.history_done += 2;
        }
        Wait::Reached => {
            s.mannequin.reached += 1;
            s.mannequin
                .guides
                .push((1, crate::shell::engine::mannequin::Spec::default()));
            s.tooling.history_done += 2;
        }
        Wait::Ringed => {
            s.mannequin.ringed += 1;
            s.mannequin
                .guides
                .push((1, crate::shell::engine::mannequin::Spec::default()));
            s.tooling.history_done += 2;
        }
        Wait::BothSides => {
            s.mannequin.sided += 1;
            s.mannequin
                .guides
                .push((1, crate::shell::engine::mannequin::Spec::default()));
            s.tooling.history_done += 2;
        }
        Wait::PoseRoom => {
            s.mannequin.close_posed += 1;
            s.mannequin
                .guides
                .push((1, crate::shell::engine::mannequin::Spec::default()));
            s.tooling.history_done += 2;
        }
        Wait::Chibi => {
            let sp = crate::shell::engine::mannequin::Spec {
                heads: 2.5,
                ..Default::default()
            };
            s.mannequin.guides.push((1, sp));
            s.tooling.history_done += 2;
        }
        Wait::Contrast => {
            s.settings.high_contrast = true;
            s.keyboard_used = true;
        }
        Wait::Oiled => {
            s.thick.push(crate::shell::engine::impasto::Thick {
                colour: 1,
                height: 2,
                light: 3,
            });
            s.tooling.history_done += 1;
        }
        Wait::Toned => {
            if let Some(l) = s.layers.first_mut() {
                l.toned = true;
            }
            s.tooling.history_done += 1;
        }
        Wait::Hosed => {
            s.hose = Some("Leaves".into());
            s.tooling.history_done += 1;
        }
        Wait::PixelArt => {
            s.pixel.on = true;
            s.tooling.history_done += 1;
        }
        Wait::Mixed => s.mixer.picks += 1,
        Wait::Sketched => {
            s.sketch.on = true;
            s.sketch.tiles = 4;
            s.sketch.zoom = 0.1;
        }
        Wait::Checked => s.check.runs += 1,
        Wait::DrillRound => s.drills.rounds_done += 1,
        Wait::WarmedUp => s.drills.warmups_done += 1,
        Wait::PictureRound => s.drills.picture_rounds += 1,
        Wait::Coached => s.guided.passed += 1,
        Wait::LessonRead => s.drills.lessons_read += 1,
        Wait::PastChanged => s.tooling.past_changes += 1,
        Wait::Branched => {
            s.branches.others = vec![("main".into(), "Main".into(), 0)];
            s.branches.compare = Some(Default::default());
        }
        Wait::InputDevices => {
            s.dialogs.settings.open = true;
            s.dialogs.settings.section = 6;
        }
        Wait::ColourBlind => {
            let card = krayumi_ui::ui::Rect::new(0.0, 0.0, 1200.0, 800.0);
            crate::shell::canvas::view_item(s, card, "Colour-blind view › Deuteranopia (no green)");
        }
        Wait::GamutPicked => {
            crate::shell::gamut_ui::picked(s, "Triad");
            s.gamut_picks += 1;
        }
        Wait::Did(keys) => {
            // (the first way, as the person would do it)
            let k = keys[0];
            let k = match k.strip_suffix('*') {
                Some(start) => format!("{start}1"),
                None => k.to_string(),
            };
            crate::shell::tour::did(s, k);
        }
        Wait::Zoomed => {
            s.view.fitted = false;
            s.view.zoom *= 2.0;
        }
        Wait::Turned => {
            s.view.fitted = false;
            s.view.angle += 0.3;
        }
        Wait::Panned => {
            s.view.fitted = false;
            s.view.pan.0 += 40.0;
        }
        Wait::FrameMoved => {
            s.frames = s.frames.max(2);
            s.frame = (s.frame + 1) % s.frames;
        }
        Wait::OpenedTab(l) => {
            let i = crate::shell::panel::tabs_for(s.workspace)
                .iter()
                .position(|t| t.0 == l)
                .unwrap();
            s.panel_tab[s.workspace.index()] = i;
        }
        Wait::Styled => s.layers[0].styled = true,
        Wait::Locked => s.layers[0].locked = true,
        Wait::Colorized => {
            s.colorize.insert(
                1,
                crate::state::ColorizeMask {
                    lines: 1,
                    flats: 2,
                    gap: 4.0,
                },
            );
        }
        Wait::ShadeToned => s.tone_strokes += 1,
        Wait::ShadowToned => s.shadow_strokes += 1,
        Wait::LightToned => s.light_strokes += 1,
        Wait::Healed(k) => s.heals[k] += 1,
        Wait::ShadeTint => s.shade_picks += 1,
        Wait::Proportions => s.check.prop_runs += 1,
        Wait::LinesColoured => s.lines_coloured += 1,
        Wait::Panels => {
            s.page = Some(crate::shell::engine::panels::Page {
                margin: 0.0,
                gutter: 0.0,
                cuts: Vec::new(),
                boxes: Vec::new(),
                panels: vec![
                    crate::shell::engine::panels::PanelLayers {
                        group: 0,
                        frame: 1,
                        drawing: 1,
                        border: 1,
                        width: 1.0,
                    };
                    3
                ],
            })
        }
        Wait::PanelBoxes => {
            s.page = Some(crate::shell::engine::panels::Page {
                margin: 0.0,
                gutter: 0.0,
                cuts: Vec::new(),
                boxes: vec![[0.0, 0.0, 10.0, 10.0]; 3],
                panels: vec![
                    crate::shell::engine::panels::PanelLayers {
                        group: 0,
                        frame: 1,
                        drawing: 1,
                        border: 1,
                        width: 1.0,
                    };
                    3
                ],
            })
        }
        Wait::InkedOver => {
            s.inked_over += 1;
            s.tooling.history_done += 2;
        }
        Wait::SteadyPreset => {
            s.steady_picks += 1;
            s.tooling.history_done += 1;
        }
        Wait::ScanConverted => s.scans_converted += 1,
        Wait::Flatted => s.flatted += 1,
        Wait::WandLines => {
            s.tooling.selection = Some([0.0, 0.0, 10.0, 10.0]);
            s.wand_line_picks += 1;
        }
        Wait::Together => s.together.open = true,
        Wait::SettingsAt(n) => {
            s.dialogs.settings.open = true;
            s.dialogs.settings.section = n;
        }
        Wait::ReduceMotion => s.settings.reduce_motion = !s.settings.reduce_motion,
        Wait::UpdateChecked => s.update.checks += 1,
        Wait::MotionShaped => s.motion_shaped += 1,
        Wait::MotionLive => s.motion_live_takes += 1,
        Wait::ScriptRun => s.scripts_run += 1,
        Wait::Navigator => {
            s.settings.navigator = true;
            let card = krayumi_ui::ui::Rect::new(0.0, 0.0, 1200.0, 800.0);
            let inner = card.inset(12.0);
            s.view.set_zoom(inner, 4.0);
            let (_, pic) = crate::shell::navigator_ui::place(card, s);
            crate::shell::navigator_ui::drag_to(s, inner, pic, (pic.x + 4.0, pic.y + 4.0), true);
        }
    }
}

/// Every practice set from start to end: each task checked from the project as it's done,
/// kept as done in Settings; the card's Show me opens the task's Help card, Hint says more.
#[test]
fn every_practice_set_is_checked_task_by_task() {
    use crate::shell::tour::{SETS, practise, task_id};
    let mut problems = Vec::new();
    for set in SETS {
        let Some(mut sh) = Shell::new(Workspace::Draw) else {
            return;
        };
        sh.s.project.unsaved = false;
        practise(&mut sh.s, set.id, 0);
        for _ in 0..4 {
            sh.pass();
        }
        let tasks = (set.tasks)();
        let mut first = true;
        let mut guard = 0;
        while let Some(i) = sh.s.tour.as_ref().map(|r| r.at) {
            guard += 1;
            if guard > 3 * tasks.len() {
                problems.push(format!("{} task {}: stuck", set.id, i + 1));
                break;
            }
            let task = tasks[i].clone();
            sh.pass();
            if first {
                first = false;
                // the card: Hint, then Show me (the task's Help card)
                if let Some(h) = sh.ui.rect_of("practice/hint") {
                    sh.click((h.x + h.w / 2.0, h.y + h.h / 2.0));
                    sh.pass();
                    sh.save(&format!("practice-{}", set.id));
                }
                let b = sh.ui.rect_of("practice/show").expect("Show me on the card");
                sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
                sh.pass();
                if sh.s.help.entry.as_deref() != task.feature {
                    problems.push(format!("{}: Show me opened {:?}", set.id, sh.s.help.entry));
                }
                sh.s.help.open = false;
                sh.pass();
            }
            meet(&mut sh, &task.wait);
            sh.pass();
            sh.pass();
            sh.s.playing = false;
            sh.s.adjust = None;
        }
        for (i, t) in tasks.iter().enumerate() {
            if !sh.s.settings.practice_done.contains(&task_id(set.id, i)) {
                problems.push(format!(
                    "{} task {} ({}): not checked",
                    set.id,
                    i + 1,
                    t.title
                ));
            }
        }
        sh.pass();
        if sh.s.tour.is_some() {
            problems.push(format!("{}: didn't end", set.id));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Help › Practice… lists the sets with their progress; a Help card's Practice starts its
/// set at its task.
#[test]
fn practice_starts_from_its_list_and_from_a_card() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.project.unsaved = false;
    sh.s.settings.practice_done = vec!["layers/0".into()];
    sh.s.practice_ui = true;
    sh.pass();
    sh.pass();
    sh.save("practice-list");
    // (the groups fold, one open at a time: Layers' group opened from its row's arrow)
    let g = crate::shell::tour::SETS
        .iter()
        .find(|x| x.id == "layers")
        .unwrap()
        .group;
    let open_one = |sh: &Shell| -> usize {
        (0..crate::shell::tour::GROUPS.len())
            .filter(|k| {
                sh.ui.rect_of(&format!("practice/group/{k}")).is_some()
                    && crate::shell::tour::SETS
                        .iter()
                        .filter(|x| x.group == *k)
                        .any(|x| sh.ui.rect_of(&format!("practice/start/{}", x.id)).is_some())
            })
            .count()
    };
    assert_eq!(open_one(&sh), 1, "one group open at a time");
    // another group opened: its sets show, the first folds away; then back
    let other = (g + 1) % crate::shell::tour::GROUPS.len();
    let other_set = crate::shell::tour::SETS
        .iter()
        .find(|x| x.group == other)
        .unwrap()
        .id;
    for (to, shows, hides) in [(other, other_set, "layers"), (g, "layers", other_set)] {
        let h = sh.ui.rect_of(&format!("practice/group/{to}")).unwrap();
        sh.click((h.x + h.w / 2.0, h.y + h.h / 2.0));
        std::thread::sleep(std::time::Duration::from_millis(260));
        sh.pass();
        sh.pass();
        assert_eq!(open_one(&sh), 1, "one group open at a time");
        assert!(
            sh.ui.rect_of(&format!("practice/start/{shows}")).is_some(),
            "{shows} shown"
        );
        assert!(
            sh.ui.rect_of(&format!("practice/start/{hides}")).is_none(),
            "{hides} folded"
        );
    }
    let b = sh.ui.rect_of("practice/start/layers").unwrap();
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    sh.pass();
    let r = sh.s.tour.as_ref().expect("practising");
    assert!(
        r.practice && r.id == "layers" && r.at == 1,
        "Continue: the first not done"
    );
    sh.s.tour = None;
    sh.s.help.show(Some("layers.blend"));
    sh.pass();
    sh.pass();
    let p = sh
        .ui
        .rect_of("help/practice")
        .expect("Practice on the card");
    sh.click((p.x + p.w / 2.0, p.y + p.h / 2.0));
    sh.pass();
    let r = sh.s.tour.as_ref().expect("practising");
    assert_eq!((r.id, r.at), ("layers", 1));
}

/// Review's Comment button takes a click (as C does): comment mode on, then off.
#[test]
fn the_comment_button_takes_a_click() {
    let Some(mut sh) = Shell::new(Workspace::Review) else {
        return;
    };
    let b = sh.ui.rect_of("canvas/comment").expect("the Comment button");
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(sh.s.panel.commenting, "a click turns comment mode on");
    let b = sh.ui.rect_of("canvas/comment").expect("the Comment button");
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(!sh.s.panel.commenting, "and off");
}

/// Pixel art on screen: its bar under the brush's pill (a click on Dither steps it to
/// 25 %), the pixel grid once zoomed in far enough.
#[test]
fn pixel_art_shows_its_bar_and_grid() {
    use crate::shell::engine::pixel_art as pa;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.e.apply(&mut sh.s, &Action::Other(pa::ON.into()));
    sh.s.tool = Tool::Brush;
    sh.s.colour = [0.9, 0.2, 0.1, 1.0];
    let card = sh.canvas;
    sh.s.view.set_zoom(card.inset(12.0), 12.0);
    sh.scribble(500.0, 300.0, 20.0);
    sh.pass();
    sh.pass();
    sh.save("pixel-art-grid");
    let d = sh
        .ui
        .rect_of("canvas/pixel/dither")
        .expect("the bar's Dither");
    sh.click((d.x + d.w / 2.0, d.y + d.h / 2.0));
    sh.pass();
    assert_eq!(sh.s.pixel.dither, 4, "25 %");
    assert!(sh.ui.rect_of("canvas/pixel/perfect").is_some());
}

/// Thick paint on screen: the Oils bar under the pill; Dry the paint and the light's
/// direction ask for their actions.
#[test]
fn thick_paint_shows_its_oils_bar() {
    use crate::shell::engine::impasto as im;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.tool = Tool::Brush;
    sh.e.apply(&mut sh.s, &Action::Other(im::ON.into()));
    assert_eq!(sh.s.thick.len(), 1);
    sh.s.colour = [0.1, 0.25, 0.85, 1.0];
    sh.scribble(500.0, 350.0, 120.0);
    sh.pass();
    sh.pass();
    sh.save("thick-paint-bar");
    let light = sh.s.thick_light.azimuth;
    let b = sh
        .ui
        .rect_of("canvas/thick/light")
        .expect("the bar's light");
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    sh.pass();
    assert_eq!(sh.s.thick_light.azimuth, (light + 45.0) % 360.0, "turned");
    assert!(sh.ui.rect_of("canvas/thick/dry").is_some());
}

/// Colour cycling on the canvas (the shader): a pixel of the cycle's first colour shows
/// as the second one step round, the drawing itself unchanged.
#[test]
fn colour_cycling_shows_on_the_canvas() {
    use crate::shell::engine::pixel_art as pa;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.e.apply(&mut sh.s, &Action::Other(pa::ON.into()));
    sh.s.palette = vec![
        ("A".into(), [1.0, 0.0, 0.0, 1.0]),
        ("B".into(), [0.0, 0.0, 1.0, 1.0]),
    ];
    sh.s.tool = Tool::Brush;
    sh.s.colour = [1.0, 0.0, 0.0, 1.0];
    sh.s.pixel.size = 12;
    let (dx, dy) = (300.0, 200.0);
    sh.canvas_drag(&[(dx + 0.5, dy + 0.5), (dx + 1.5, dy + 0.5)]);
    let at = sh.screen((dx + 0.5, dy + 0.5));
    sh.e.painter.flush();
    let shown = |sh: &mut Shell| {
        let px = sh.drawn();
        let i = (at.1 as usize * W as usize + at.0 as usize) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    assert_eq!(shown(&mut sh), [255, 0, 0], "red before cycling");
    pa::FIXED_STEP.set(Some(1));
    sh.e.apply(&mut sh.s, &Action::Other(format!("{}0 1 4", pa::CYCLE)));
    let c = shown(&mut sh);
    assert!(c[2] > 240 && c[0] < 15, "shown one step round, blue: {c:?}");
    sh.save("pixel-art-cycling");
    let w = sh.e.painter.width() as usize;
    let l = sh.e.painter.layer_rgba(sh.e.painter.active_layer());
    let i = (200 * w + 300) * 4;
    assert_eq!(&l[i..i + 3], &[255, 0, 0], "the drawing stays red");
    pa::FIXED_STEP.set(None);
}

/// What practice checks is noted from the real interface: a menu opened, an item picked
/// from it (and the window it opens), a shortcut pressed.
#[test]
fn practice_notes_menus_items_windows_and_keys() {
    use crate::shell::tour::did_since;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.project.unsaved = false;
    sh.pass();
    let since = sh.s.did.n;
    let b = sh
        .ui
        .rect_of("header/file/button")
        .expect("the File button");
    sh.click((b.x + b.w / 2.0, b.y + b.h / 2.0));
    for _ in 0..2 {
        sh.pass();
    }
    assert!(
        did_since(&sh.s, since, &["open:header/file"]),
        "{:?}",
        sh.s.did
    );
    // (the File menu is longer than the window: scrolled to it)
    let it = sh.reveal("header/file/text/Canvas size…", "header/file/scroll/bar");
    sh.click((it.x + it.w / 2.0, it.y + it.h / 2.0));
    for _ in 0..3 {
        sh.pass();
    }
    assert!(
        did_since(&sh.s, since, &["file:Canvas size…"]),
        "{:?}",
        sh.s.did
    );
    assert!(
        did_since(&sh.s, since, &["open:dialog/canvas"]),
        "{:?}",
        sh.s.did
    );
    // (a shortcut, as the window's keys go through the keymap)
    crate::shell::shortcuts::route(
        &mut sh.s,
        false,
        "bracketright",
        true,
        (false, false, false),
    );
    assert!(did_since(&sh.s, since, &["key:bigger"]));
    // (typing in a field isn't a shortcut)
    let n = sh.s.did.n;
    crate::shell::shortcuts::route(&mut sh.s, true, "bracketleft", true, (false, false, false));
    assert!(!did_since(&sh.s, n, &["key:smaller"]));
}

/// Drills (#626): the list fits the window and Start starts the drill; a drill's card
/// shows its target, then its score and tips. Saved with `PP_SAVE` to look at.
#[test]
fn the_drills_window_and_a_drills_card_draw() {
    use crate::shell::engine::drills as dr;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.e = Engine::new(dr::W, dr::H);
    sh.doc = None;
    (sh.s.view.doc_w, sh.s.view.doc_h) = (dr::W, dr::H);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.s.view.reset(sh.canvas);
    for (w, h) in [(1440.0, 900.0), (1024.0, 640.0)] {
        sh.size = (w, h);
        sh.s.drills.open = true;
        sh.pass();
        sh.pass();
        sh.save(&format!("drills-list-{w}x{h}"));
        let ys: Vec<f32> = (0..(h as i32 + 50))
            .map(|y| y as f32)
            .filter(|&y| sh.ui.over_overlay(w / 2.0, y))
            .collect();
        assert!(
            ys.first().is_some_and(|&a| a >= 0.0) && ys.last().is_some_and(|&b| b <= h),
            "{w}×{h}: the window inside"
        );
    }
    // the lessons, a lesson read, the progress radar (with two results kept)
    sh.size = (1440.0, 900.0);
    sh.s.drills.tab = 1;
    sh.pass();
    sh.pass();
    sh.save("drills-lessons");
    sh.s.actions.push(crate::state::Action::Other(format!(
        "{}anime-eyes",
        dr::LESSON
    )));
    sh.pass();
    sh.pass();
    sh.pass();
    sh.save("drills-reader");
    assert_eq!(sh.s.drills.lesson.as_deref(), Some("anime-eyes"));
    assert!(!sh.s.drills.pictures.is_empty(), "its diagrams drawn");
    let r = dr::results(&mut sh.s.drills);
    for (id, avg) in [
        ("ghosted-lines", 7.5),
        ("angle-matching", 6.0),
        ("grid-copy", 4.2),
    ] {
        r.push(dr::DrillResult {
            id: id.into(),
            at: 0,
            avg,
            rounds: vec![avg],
            scale: dr::SCALE,
        });
    }
    sh.s.drills.tab = 2;
    sh.pass();
    sh.pass();
    sh.save("drills-progress");
    sh.s.drills.open = false;
    dr::begin(&mut sh.e, &mut sh.s, "angle-matching", 42);
    sh.pass();
    sh.pass();
    sh.save("drill-card");
    let (a, b) = {
        let t = &sh.s.drills.session.as_ref().unwrap().target;
        let deg: f32 = t.angle.unwrap() as f32;
        let r = deg.to_radians();
        let c = (600.0f32, 300.0f32);
        (
            (c.0 - r.cos() * 120.0, c.1 - r.sin() * 120.0),
            (c.0 + r.cos() * 120.0, c.1 + r.sin() * 120.0),
        )
    };
    let pts: Vec<(f32, f32)> = (0..=30)
        .map(|i| {
            let t = i as f32 / 30.0;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
        .collect();
    sh.canvas_drag(&pts);
    sh.s.actions
        .push(crate::state::Action::Other(dr::DONE.into()));
    sh.pass();
    sh.pass();
    sh.save("drill-scored");
    let ss = sh.s.drills.session.as_ref().unwrap();
    assert_eq!(ss.phase, dr::Phase::Scored);
    assert!(ss.scores[0] > 3.0, "{:?}", ss.scores);
}

/// Drawing from pictures (#626): the Pictures tab draws; a daily challenge waits for its
/// picture (in tests none comes: the card says so), then with one in, is drawn, scored
/// against it and kept as today's.
#[test]
fn the_pictures_tab_and_a_daily_challenge() {
    use crate::shell::engine::drills as dr;
    use crate::shell::engine::pictures;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.e = Engine::new(dr::W, dr::H);
    sh.doc = None;
    (sh.s.view.doc_w, sh.s.view.doc_h) = (dr::W, dr::H);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.s.view.reset(sh.canvas);
    sh.size = (1440.0, 900.0);
    sh.s.drills.open = true;
    sh.s.drills.tab = 3;
    sh.pass();
    sh.pass();
    sh.save("drills-pictures");
    // the tab's choices
    for a in [
        format!("{}animals", dr::PIC_CATEGORY),
        format!("{}120", dr::PIC_TIME),
        format!("{}5", dr::PIC_COUNT),
        format!("{}30", dr::PIC_SECS),
    ] {
        sh.s.actions.push(crate::state::Action::Other(a));
    }
    sh.pass();
    assert_eq!(
        (
            sh.s.drills.category(),
            sh.s.drills.timed(),
            sh.s.drills.count(),
            sh.s.drills.secs()
        ),
        ("animals", 120, 5, 30)
    );
    sh.s.drills.open = false;
    let daily = pictures::encode(&pictures::Plan::Daily);
    dr::begin(&mut sh.e, &mut sh.s, &daily, 7);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.pass();
    sh.save("pictures-no-picture");
    assert_eq!(
        sh.s.drills.session.as_ref().unwrap().phase,
        dr::Phase::Loading,
        "no picture: waiting, with why"
    );
    // a picture comes in: a dark disc on white
    let mut img = image::RgbaImage::from_pixel(600, 400, image::Rgba([250, 250, 250, 255]));
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 - 300.0, y as f32 - 200.0);
        if (dx * dx + dy * dy).sqrt() < 120.0 {
            *p = image::Rgba([40, 40, 40, 255]);
        }
    }
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    let mut found = crate::shell::engine::ref_find::Found {
        category: "real-life".into(),
        ..Default::default()
    };
    found.credit.title = "A dark disc".into();
    found.credit.license = "CC0 1.0".into();
    let pic = pictures::pic_of(found, &bytes).unwrap();
    sh.s.drills
        .session
        .as_mut()
        .unwrap()
        .pics
        .as_mut()
        .unwrap()
        .fetch = std::sync::Arc::new(std::sync::Mutex::new(pictures::Fetch {
        got: vec![pic],
        want: 1,
        done: true,
        ..Default::default()
    }));
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.pass();
    sh.save("pictures-daily-card");
    let ss = sh.s.drills.session.as_ref().unwrap();
    assert_eq!(ss.phase, dr::Phase::Drawing);
    assert!(ss.pic.is_some());
    // drawn round the disc (the canvas is 800 × 600: the picture fitted, scaled 4/3)
    let pts: Vec<(f32, f32)> = (0..=48)
        .map(|i| {
            let a = (i as f32 / 48.0) * std::f32::consts::TAU;
            (400.0 + 160.0 * a.cos(), 300.0 + 160.0 * a.sin())
        })
        .collect();
    sh.canvas_drag(&pts);
    sh.s.actions
        .push(crate::state::Action::Other(dr::DONE.into()));
    sh.pass();
    sh.pass();
    sh.save("pictures-daily-scored");
    let ss = sh.s.drills.session.as_ref().unwrap();
    assert_eq!(ss.phase, dr::Phase::Scored);
    assert_eq!(sh.s.drills.picture_rounds, 1);
    sh.s.actions
        .push(crate::state::Action::Other(dr::NEXT.into()));
    sh.pass();
    sh.pass();
    sh.save("pictures-daily-done");
    assert_eq!(sh.s.drills.session.as_ref().unwrap().phase, dr::Phase::Done);
    let id = format!("{}{}", pictures::DAILY_PREFIX, pictures::today());
    assert!(
        dr::results(&mut sh.s.drills).iter().any(|r| r.id == id),
        "kept as today's"
    );
}

/// The command palette (S19-T11): Ctrl+Space opens it, typing finds, Enter runs what's
/// picked through the app's own code (a filter opens in Adjust; a View menu item and a layer
/// menu item go through their menus), and what was used last comes first next time.
/// Quick find's on-screen keyboard: its button in the pill brings it up; a tap types a
/// letter; a stroke across a word's letters types the word; Done puts it away.
#[test]
fn the_quick_find_keyboard_types_taps_and_swiped_words() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.key("space", None, true, false);
    assert!(sh.s.command_palette.open);
    sh.pass();
    let centre = |r: krayumi_ui::ui::Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let b = sh.settled(crate::shell::palette::KEYBOARD_BUTTON);
    sh.click(centre(b));
    sh.pass();
    assert!(sh.s.command_palette.keyboard, "the keyboard is up");
    let key = |sh: &Shell, k: &str| {
        sh.ui
            .rect_of(&format!("palette/key/{k}"))
            .unwrap_or_else(|| panic!("the {k} key"))
    };
    // (the keyboard in place before a key's looked for)
    sh.settled("palette/key/g");
    // a tap: the letter
    let g = key(&sh, "g");
    sh.click(centre(g));
    assert_eq!(sh.s.command_palette.query, "g");
    let back = key(&sh, "backspace");
    sh.click(centre(back));
    assert_eq!(sh.s.command_palette.query, "");
    // a stroke across o-n-i-o-n: the word
    let pts: Vec<(f32, f32)> = "onion"
        .chars()
        .map(|c| centre(key(&sh, &c.to_string())))
        .collect();
    sh.ui.pointer_moved(pts[0].0, pts[0].1);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    for w in pts.windows(2) {
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            sh.ui.pointer_moved(
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            );
            sh.pass();
        }
    }
    sh.ui.pointer_button(false);
    sh.pass();
    sh.pass();
    assert_eq!(sh.s.command_palette.query, "onion", "the word swiped");
    assert!(sh.s.command_palette.open, "Quick find stays open");
    // Done: the keyboard goes, the search stays
    let done = key(&sh, "done");
    sh.click(centre(done));
    assert!(!sh.s.command_palette.keyboard);
    assert_eq!(sh.s.command_palette.query, "onion");
}

#[test]
fn the_command_palette_runs_what_it_finds() {
    use crate::shell::engine::adjust;
    use crate::shell::palette;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    let run = |sh: &mut Shell, q: &str| {
        sh.key("space", None, true, false);
        assert!(sh.s.command_palette.open, "Ctrl+Space opens it");
        sh.typed(q);
        sh.key("Return", None, false, false);
        assert!(!sh.s.command_palette.open, "Enter runs and closes it");
        sh.pass();
        sh.pass();
    };
    // a filter: Adjust opens on it
    run(&mut sh, "gaus");
    let a = sh.s.adjust.as_ref().expect("Adjust is open");
    assert_eq!(a.kind, adjust::FILTER_KIND);
    assert_eq!(adjust::FILTERS[a.filter].0, "gaussian");
    // another filter while Adjust is open: it switches to it
    run(&mut sh, "gaus");
    run(&mut sh, "box blur");
    let a = sh.s.adjust.as_ref().expect("Adjust stays open");
    assert_eq!(adjust::FILTERS[a.filter].0, "box");
    sh.key("Escape", None, false, false);
    assert!(sh.s.adjust.is_none());
    // a View menu item, through the View menu
    let flip = sh.s.view.flip;
    run(&mut sh, "flip view");
    assert_ne!(sh.s.view.flip, flip, "the view flipped");
    // the layer's menu, for the active layer
    let n = sh.s.layers.len();
    run(&mut sh, "layer dup");
    assert_eq!(sh.s.layers.len(), n + 1, "the layer was duplicated");
    // nothing typed: the last used first
    let list = palette::found(&sh.s, "");
    assert_eq!(list[0].id, "layer:Duplicate");
    assert_eq!(list[1].id, "view:Flip view");
    let n = sh.s.layers.len();
    // the layer's menu with the panel hidden (as canvas first has it): it still runs, for
    // the active layer
    run(&mut sh, "view panel");
    run(&mut sh, "layer dup");
    for _ in 0..4 {
        sh.pass();
    }
    assert_eq!(sh.s.layers.len(), n + 1, "the layer was duplicated");
    assert!(!sh.ui.overlay_open(), "no menu left open");
    run(&mut sh, "view panel");
    // Escape closes it, running nothing (no layer added)
    let n = sh.s.layers.len();
    sh.key("space", None, true, false);
    sh.typed("new lay");
    sh.key("Escape", None, false, false);
    assert!(!sh.s.command_palette.open);
    assert_eq!(sh.s.layers.len(), n);
}

/// S19-T03: the gradient editor in the Gradient tool's window: a click under the bar adds a
/// colour stop there, a stop dragged well off the bar goes, OK keeps the gradient, Cancel
/// puts the tool's back.
#[test]
fn the_gradient_editor_adds_and_takes_stops() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.tool = Tool::Gradient;
    // the brush colour's gradient: a stop added and Cancel pressed: still the brush colour's
    // (and OK with nothing changed keeps it so)
    assert_eq!(sh.s.tooling.gradient_ramp, None);
    crate::shell::gradient_ui::open_tool(&mut sh.s);
    sh.pass();
    sh.pass();
    let under = sh.ui.rect_of("gradient/under").unwrap();
    sh.click((under.x + under.w * 0.5, under.y + 10.0));
    let c = sh.ui.rect_of("gradient/cancel").unwrap();
    sh.click((c.x + c.w / 2.0, c.y + c.h / 2.0));
    sh.pass();
    assert_eq!(sh.s.tooling.gradient_ramp, None, "Cancel: as it was");
    crate::shell::gradient_ui::open_tool(&mut sh.s);
    sh.pass();
    sh.pass();
    let ok = sh.ui.rect_of("gradient/ok").unwrap();
    sh.click((ok.x + ok.w / 2.0, ok.y + ok.h / 2.0));
    sh.pass();
    assert_eq!(sh.s.tooling.gradient_ramp, None, "OK, nothing changed");
    crate::shell::gradient_ui::open_tool(&mut sh.s);
    sh.pass();
    sh.pass();
    let stops = |sh: &Shell| sh.s.tooling.gradient_ramp.unwrap().colours().len();
    assert_eq!(stops(&sh), 2);
    let under = sh
        .ui
        .rect_of("gradient/under")
        .expect("the colour stops' strip");
    sh.click((under.x + under.w * 0.3, under.y + 10.0));
    assert_eq!(stops(&sh), 3, "a click under the bar adds one");
    assert_eq!(
        sh.s.dialogs.gradient.edit.sel,
        crate::shell::gradient_ui::Sel::Colour(1)
    );
    // dragged well off the bar, and let go: gone
    let r = sh.ui.rect_of("gradient/colour/1").expect("the new stop");
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    sh.ui.pointer_moved(x, y);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    sh.ui.pointer_moved(x, y + 90.0);
    sh.pass();
    sh.ui.pointer_button(false);
    sh.pass();
    assert_eq!(stops(&sh), 2, "dragged off: taken away");
    // a third again, then OK keeps it
    let under = sh.ui.rect_of("gradient/under").unwrap();
    sh.click((under.x + under.w * 0.6, under.y + 10.0));
    let ok = sh.ui.rect_of("gradient/ok").expect("OK");
    sh.click((ok.x + ok.w / 2.0, ok.y + ok.h / 2.0));
    assert!(!sh.s.dialogs.gradient.open);
    assert_eq!(stops(&sh), 3, "kept");
    // Cancel: back as it was
    crate::shell::gradient_ui::open_tool(&mut sh.s);
    sh.pass();
    sh.pass();
    let under = sh.ui.rect_of("gradient/under").unwrap();
    sh.click((under.x + under.w * 0.8, under.y + 10.0));
    assert_eq!(stops(&sh), 4);
    let c = sh.ui.rect_of("gradient/cancel").expect("Cancel");
    sh.click((c.x + c.w / 2.0, c.y + c.h / 2.0));
    assert_eq!(stops(&sh), 3, "put back");
}

/// S19-T01: a puppet warp through the whole shell: the lifted pixels are drawn by the GPU in
/// the warp's pieces while pins are dragged (a picture of it with PP_SAVE), and Done keeps it.
#[test]
fn a_puppet_warp_shows_live_on_the_gpu() {
    use crate::shell::engine::tools::warps;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.tool = Tool::Brush;
    sh.s.set_brush_px(30.0);
    sh.canvas_drag(&[
        (300.0, 500.0),
        (700.0, 500.0),
        (1100.0, 500.0),
        (1500.0, 500.0),
    ]);
    sh.s.tool = Tool::Transform;
    sh.e.apply(&mut sh.s, &Action::Other(warps::PUPPET.into()));
    sh.pass();
    let r = sh.s.tooling.transform.expect("lifted").rect;
    let cy = (r[1] + r[3]) / 2.0;
    for x in [r[0] + 20.0, (r[0] + r[2]) / 2.0, r[2] - 20.0] {
        sh.canvas_drag(&[(x, cy), (x, cy)]);
    }
    sh.canvas_drag(&[
        (r[2] - 20.0, cy),
        (r[2] - 20.0, cy - 150.0),
        (r[2] - 20.0, cy - 300.0),
    ]);
    sh.pass();
    let mv = sh.s.moving.expect("moving on the GPU");
    assert!(matches!(mv.shape, crate::shell::view::MoveShape::Grid(_)));
    let pieces = sh.s.view.moving_pieces(
        sh.canvas,
        sh.canvas,
        &mv,
        sh.s.tooling.warp.as_ref().map(|w| &w.grid),
    );
    assert!(pieces.len() >= 32, "drawn in pieces: {}", pieces.len());
    sh.save("puppet-warp");
    sh.e.apply(&mut sh.s, &Action::Other("Transform: commit".into()));
    sh.pass();
    assert!(sh.s.tooling.warp.is_none() && sh.s.moving.is_none());
    sh.save("puppet-warp-kept");
}

/// The warm-up (#627): its block in the Drills window, a round's card, the summary card.
/// Saved with `PP_SAVE` to look at.
#[test]
fn the_warm_up_draws() {
    use crate::shell::engine::{drills as dr, warmup};
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.e = Engine::new(dr::W, dr::H);
    sh.doc = None;
    (sh.s.view.doc_w, sh.s.view.doc_h) = (dr::W, dr::H);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.s.view.reset(sh.canvas);
    sh.size = (1440.0, 900.0);
    sh.s.drills.open = true;
    sh.pass();
    sh.pass();
    sh.save("warmup-list");
    assert!(
        sh.ui.rect_of("drills/warm/start").is_some(),
        "Start the warm-up shows"
    );
    sh.s.drills.open = false;
    let plan: Vec<String> = ["ghosted-lines", "ellipse-pages"]
        .iter()
        .map(|x| x.to_string())
        .collect();
    dr::begin(&mut sh.e, &mut sh.s, &warmup::encode(&plan), 42);
    sh.pass();
    sh.pass();
    sh.save("warmup-round");
    for _ in 0..2 {
        sh.s.actions
            .push(crate::state::Action::Other(dr::DONE.into()));
        sh.pass();
        sh.s.actions
            .push(crate::state::Action::Other(dr::NEXT.into()));
        sh.pass();
    }
    sh.pass();
    sh.save("warmup-summary");
    let ss = sh.s.drills.session.as_ref().unwrap();
    assert_eq!(ss.phase, dr::Phase::Done);
    assert!(sh.ui.rect_of("drill/keep").is_some() && sh.ui.rect_of("drill/close-warm").is_some());
}

/// Coach mode (S7): the setup card, the ghost and the coach's card, a check that's off, and
/// the end. Saved with `PP_SAVE` to look at.
#[test]
fn coach_mode_draws() {
    use crate::shell::engine::guided as gd;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.e = Engine::new(800, 600);
    sh.doc = None;
    (sh.s.view.doc_w, sh.s.view.doc_h) = (800, 600);
    sh.s.sheet.demo = false;
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.size = (1440.0, 900.0);
    sh.pass();
    sh.s.view.reset(sh.canvas);
    // a picture to be coached through: a head (an oval), two eyes, a long body line
    let src = sh.e.painter.active_layer();
    let (w, h) = (800usize, 600usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32, y as f32);
            let oval = (((fx - 400.0) / 70.0).powi(2) + ((fy - 140.0) / 90.0).powi(2)).sqrt();
            let eye = (fy - 120.0).abs() < 2.5
                && ((fx - 370.0).abs() < 14.0 || (fx - 430.0).abs() < 14.0);
            let body =
                (fx - (400.0 + (fy - 230.0) * 0.15)).abs() < 2.5 && (230.0..560.0).contains(&fy);
            if (oval - 1.0).abs() < 0.035 || eye || body {
                px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[20, 20, 20, 255]);
            }
        }
    }
    sh.e.painter.replace_layer_rgba(src, &px, false);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.s.actions
        .push(crate::state::Action::Other(gd::OPEN.into()));
    sh.pass();
    sh.pass();
    sh.save("coach-setup");
    let ids: Vec<u32> = sh.s.sheet.tracks.iter().map(|t| t.layer).collect();
    assert!(
        sh.ui.rect_of(&format!("guided/start/{src}")).is_some(),
        "the picture's layer listed: {src} in {ids:?}"
    );
    sh.s.actions
        .push(crate::state::Action::Other(format!("{}{src}", gd::START)));
    sh.pass();
    sh.pass();
    sh.save("coach-ghost");
    assert!(sh.s.guided.run.is_some(), "{}", sh.s.guided.error);
    assert!(sh.ui.rect_of("guided/ink").is_some());
    // a line far off: the check says so
    let c = sh.canvas;
    sh.canvas_drag(&[
        (c.x + 40.0, c.bottom() - 40.0),
        (c.x + 90.0, c.bottom() - 60.0),
        (c.x + 140.0, c.bottom() - 45.0),
    ]);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.pass();
    sh.save("coach-off");
    let r = sh.s.guided.run.as_ref().unwrap();
    assert_eq!(r.check.map(|c| c.verdict()), Some(gd::Verdict::Off));
    assert!(sh.ui.rect_of("guided/retry").is_some());
    // ink everything: the end
    for _ in 0..200 {
        if sh.s.guided.run.as_ref().unwrap().finished() {
            break;
        }
        sh.s.actions
            .push(crate::state::Action::Other(gd::INK_PASS.into()));
        sh.pass();
    }
    sh.pass();
    sh.save("coach-done");
    assert!(sh.ui.rect_of("guided/finish").is_some());
}

/// The 3D scene window: opened, a room and a chair added by their buttons, laid down as a
/// guide layer by its button (S19-T07).
#[test]
fn the_3d_scene_window_adds_props_and_lays_down_a_guide() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.scene3d.open = true;
    sh.pass();
    sh.pass();
    let at = |sh: &Shell, name: &str| {
        let r = sh.ui.rect_of(name).unwrap_or_else(|| panic!("{name}"));
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    let room = at(&sh, "scene3d/add-Room");
    sh.click(room);
    sh.pass();
    let chair = at(&sh, "scene3d/add-Chair");
    sh.click(chair);
    sh.pass();
    // (the engine's tick makes the window's picture, as the window's loop runs it)
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    assert_eq!(sh.s.scene3d.scene.props.len(), 2);
    assert!(sh.s.scene3d.preview.is_some(), "the window shows the scene");
    let turn = at(&sh, "scene3d/turn-more");
    sh.click(turn);
    sh.pass();
    assert_eq!(sh.s.scene3d.scene.props[1].turn, 15.0);
    sh.save("scene3d-window");
    let layers = sh.e.painter.layers().len();
    let lay = at(&sh, "scene3d/lay-down");
    sh.click(lay);
    sh.pass();
    assert_eq!(sh.e.painter.layers().len(), layers + 1);
    assert!(sh.s.scene3d.guide.is_some());
    sh.save("scene3d-laid-down");
}

/// Live watercolour (S19-T08): a flowing stroke's wet paint shows the wet bar; its tilt
/// and Dry now work from it.
#[test]
fn wet_paint_shows_its_bar_and_dries_from_it() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.live.trying = true;
    sh.s.tool = Tool::Brush;
    sh.s.set_brush_px(30.0);
    // (the frame's drawing shown before painting)
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.scribble(400.0, 300.0, 200.0);
    let n = |sh: &Shell| {
        sh.e.painter
            .layer_rgba(sh.e.painter.active_layer())
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 8)
            .count()
    };
    let painted = n(&sh);
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(40));
        sh.e.tick(&mut sh.s, std::time::Instant::now());
    }
    sh.pass();
    assert!(sh.s.live.wet, "the scribble is wet");
    // (flowing, not gone)
    assert!(
        n(&sh) as f32 > painted as f32 * 0.9,
        "{painted} → {}",
        n(&sh)
    );
    let at = |sh: &Shell, name: &str| {
        let r = sh.ui.rect_of(name).unwrap_or_else(|| panic!("{name}"));
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    let down = at(&sh, "canvas/wet-tilt-▼");
    sh.click(down);
    sh.pass();
    assert_eq!(sh.s.live.tilt, [0.0, 1.0]);
    sh.save("live-wet-bar");
    let dry = at(&sh, "canvas/wet-Dry now");
    sh.click(dry);
    sh.pass();
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    assert!(!sh.s.live.wet);
    assert!(
        sh.ui.rect_of("canvas/wet-bar").is_none(),
        "the bar goes when it's dry"
    );
}

/// S17-T20: a subscriber's paper look shows on the page and a backdrop round it, on screen
/// only (the drawing stays as painted); without the subscription the plain page and desk
/// show again.
#[test]
fn a_paper_look_and_backdrop_show_on_screen_only() {
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    sh.s.colour = [0.05, 0.05, 0.05, 1.0];
    sh.scribble(500.0, 350.0, 120.0);
    sh.pass();
    let (dw, dh) = (sh.s.view.doc_w as f32, sh.s.view.doc_h as f32);
    let px = |rgba: &[u8], p: (f32, f32)| {
        let i = ((p.1.round() as usize) * W as usize + p.0.round() as usize) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    // an empty spot of the page, the scribble's line, and the desk round the page
    let empty = sh.screen((dw * 0.9, dh * 0.9));
    let ink = sh.screen((500.0 + 120.0, 350.0));
    // (under the page, in the card)
    let below = sh.screen((dw / 2.0, dh));
    let desk = (below.0, below.1 + 30.0);
    assert!(
        sh.canvas.contains(desk.0, desk.1),
        "the desk shows under the page"
    );
    let plain = sh.drawn();
    let white = px(&plain, empty);
    assert!(white.iter().all(|c| *c > 245), "a white page: {white:?}");
    let desk_plain = px(&plain, desk);
    crate::looks::set_subscriber(true);
    sh.s.settings.paper_look = "kraft".into();
    sh.s.settings.backdrop = "wood".into();
    let looked = sh.drawn();
    sh.save("settings-looks-kraft-wood");
    let kraft = px(&looked, empty);
    assert!(
        kraft[0] < 230 && kraft[0] > kraft[1] && kraft[1] > kraft[2],
        "kraft brown: {kraft:?}"
    );
    let line = px(&looked, ink);
    assert!(line.iter().all(|c| *c < 80), "the ink stays dark: {line:?}");
    let wood = px(&looked, desk);
    assert!(
        wood != desk_plain && wood[0] > wood[2] + 30,
        "a wooden desk: {wood:?} (was {desk_plain:?})"
    );
    // on screen only: the drawing itself is still white there
    let (ex, ey) = ((dw * 0.9) as usize, (dh * 0.9) as usize);
    let i = (ey * sh.s.view.doc_w as usize + ex) * 4;
    let doc = sh.e.painter.rgba();
    assert!(
        doc[i + 3] == 0 || doc[i..i + 3].iter().all(|c| *c > 245),
        "the drawing keeps its own colours"
    );
    // the manga grid and the cutting mat, for the eye
    sh.s.settings.paper_look = "manga".into();
    sh.s.settings.backdrop = "mat".into();
    sh.drawn();
    sh.save("settings-looks-manga-mat");
    sh.s.settings.paper_look = "cold-press".into();
    sh.s.settings.backdrop = "dusk".into();
    sh.drawn();
    sh.save("settings-looks-coldpress-dusk");
    // the subscription ended: the plain page and desk again, the picks kept
    crate::looks::set_subscriber(false);
    let after = sh.drawn();
    assert_eq!(px(&after, empty), white, "white again");
    assert_eq!(px(&after, desk), desk_plain, "the desk's colour again");
    assert_eq!(sh.s.settings.paper_look, "cold-press");
}

/// S17-T20, for the eye (PP_SAVE only: a colour scheme is the whole interface's, so it's
/// never set while other tests draw): Night ink and Warm paper over the Draw mode, and
/// Settings › General's looks.
#[test]
fn colour_schemes_shots() {
    if std::env::var("PP_SAVE").is_err() {
        return;
    }
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    crate::looks::set_subscriber(true);
    sh.s.colour = [0.05, 0.05, 0.05, 1.0];
    sh.scribble(500.0, 350.0, 120.0);
    for (id, paper, back) in [
        ("night-ink", "toned-grey", "slate"),
        ("warm-paper", "cold-press", "wood"),
    ] {
        krayumi_ui::theme::set_scheme(Some(id));
        sh.ui.theme = krayumi_ui::theme::Theme::of(false);
        sh.s.settings.scheme = id.into();
        sh.s.settings.paper_look = paper.into();
        sh.s.settings.backdrop = back.into();
        sh.drawn();
        sh.save(&format!("settings-looks-scheme-{id}"));
    }
    sh.s.dialogs.settings.open = true;
    sh.s.dialogs.settings.section = 0;
    sh.pass();
    sh.pass();
    sh.save("settings-looks-general");
    krayumi_ui::theme::set_scheme(None);
    crate::looks::set_subscriber(false);
}

/// Light sources (Guides › Light sources…): the card opens with a light, the drawing shows
/// shaded from its side on screen (the drawing itself unchanged), a preset changes the
/// look, Cel takes more tones, each tab shows its controls, Build makes a shadow and a
/// highlight layer (one undo step), and the mannequin takes the light.
#[test]
fn light_sources_light_the_drawing_on_screen_and_build_layers() {
    use crate::shell::engine::light_guide;
    use crate::state::Action;
    let Some(mut sh) = Shell::new(Workspace::Draw) else {
        return;
    };
    // a ball: a filled blue disc on a layer of its own
    let (dw, dh) = (sh.s.view.doc_w as usize, sh.s.view.doc_h as usize);
    let mut px = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        for x in 0..dw {
            let d = ((x as f32 - 700.0).powi(2) + (y as f32 - 500.0).powi(2)).sqrt();
            if d < 220.0 {
                px[(y * dw + x) * 4..(y * dw + x) * 4 + 4].copy_from_slice(&[140, 180, 230, 255]);
            }
        }
    }
    crate::shell::engine::frames::take_layer(&mut sh.e, &mut sh.s, "Ball", &px);
    sh.pass();
    // (the window's loop ticks the engine every frame: its history keeps each step)
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    sh.e.painter.flush();
    let before_doc = sh.e.painter.rgba().to_vec();
    let plain = sh.drawn();
    // the card, a light to the left of the drawing
    let act = |sh: &mut Shell, a: &str| {
        sh.s.actions.push(Action::Other(a.into()));
        sh.pass();
    };
    act(&mut sh, light_guide::OPEN);
    assert!(sh.s.light_guide.is_some(), "the card's open");
    assert_eq!(sh.s.tooling.guides.lighting.lamps.len(), 1, "with a light");
    act(&mut sh, "Light sources: move 0 300 500");
    act(&mut sh, "Light sources: light sun");
    let wait_map = |sh: &mut Shell| {
        for _ in 0..400 {
            light_guide::tick(&mut sh.e, &mut sh.s);
            if sh.s.light_map.is_some() && light_guide::next_tick_at(&sh.e, &sh.s).is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no light map");
    };
    wait_map(&mut sh);
    let lit = sh.drawn();
    sh.save("light-sources-one");
    // brightness at a point of the drawing, on screen
    let at = |px: &[u8], d: (f32, f32)| {
        let (x, y) = sh.screen(d);
        let i = (y as usize * W as usize + x as usize) * 4;
        px[i] as i32 + px[i + 1] as i32 + px[i + 2] as i32
    };
    let (left, right) = ((560.0, 500.0), (840.0, 500.0));
    assert!(
        at(&lit, left) > at(&lit, right) + 60,
        "lit from the left: {} vs {}",
        at(&lit, left),
        at(&lit, right)
    );
    assert!(
        at(&lit, right) < at(&plain, right),
        "the far side darker than without lights"
    );
    sh.e.painter.flush();
    assert_eq!(sh.e.painter.rgba(), &before_doc[..], "only on screen");
    // a preset: Night tints everything bluer and darker
    act(&mut sh, "Light sources: preset Night");
    assert_eq!(sh.s.tooling.guides.lighting.preset, "Night");
    wait_map(&mut sh);
    let night = sh.drawn();
    sh.save("light-sources-night");
    let i = {
        let (x, y) = sh.screen(left);
        (y as usize * W as usize + x as usize) * 4
    };
    assert!(
        (night[i] as i32) < lit[i] as i32,
        "night: darker red where it was lit"
    );
    // Cel with two tones: the tones nest, the look's own now (no preset named)
    act(&mut sh, "Light sources: style cel");
    act(&mut sh, "Light sources: tone add");
    assert_eq!(sh.s.tooling.guides.lighting.tones.len(), 2);
    assert!(sh.s.tooling.guides.lighting.preset.is_empty());
    // the tabs show their own controls
    for (tab, key) in [
        (1, "lights/style/1"),
        (2, "lights/tint-none"),
        (0, "lights/kind/1"),
    ] {
        act(&mut sh, &format!("Light sources: tab {tab}"));
        sh.pass();
        assert!(sh.ui.rect_of(key).is_some(), "tab {tab}: {key}");
        sh.save(&format!("light-sources-tab-{tab}"));
    }
    // back to the plain look for Build
    act(&mut sh, "Light sources: preset Standard");
    wait_map(&mut sh);
    // its handles: a press on a sun drags it
    let sun = sh.s.tooling.guides.lighting.lamps[0].at;
    sh.canvas_drag(&[(sun[0], sun[1]), (320.0, 420.0), (340.0, 400.0)]);
    let moved = sh.s.tooling.guides.lighting.lamps[0].at;
    assert!(
        (moved[0] - 340.0).abs() < 1.0 && (moved[1] - 400.0).abs() < 1.0,
        "{moved:?}"
    );
    sh.e.painter.flush();
    assert_eq!(
        sh.e.painter.rgba(),
        &before_doc[..],
        "dragging a light doesn't paint"
    );
    // the card never covers the light: with it dragged there, the card changes sides
    // (#1175), and comes back when it's in the way again
    let card = |sh: &Shell| sh.ui.rect_of("window/Light sources").expect("the card");
    for _ in 0..2 {
        let c = card(&sh);
        let mid = (c.x + c.w / 2.0, c.y + c.h / 2.0);
        let to = sh.s.view.to_doc(sh.canvas, mid.0, mid.1);
        let from = sh.s.tooling.guides.lighting.lamps[0].at;
        sh.canvas_drag(&[(from[0], from[1]), to, to]);
        sh.pass();
        let at = sh.s.tooling.guides.lighting.lamps[0].at;
        let (x, y) = sh.screen((at[0], at[1]));
        assert!(!card(&sh).contains(x, y), "the light's clear of the card");
        assert_ne!(card(&sh).x, c.x, "it changed sides");
    }
    let at = sh.s.tooling.guides.lighting.lamps[0].at;
    sh.canvas_drag(&[(at[0], at[1]), (340.0, 400.0), (340.0, 400.0)]);
    wait_map(&mut sh);
    // Build: two layers, one undo step
    let n = sh.e.painter.layers().len();
    act(&mut sh, light_guide::BUILD);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    sh.pass();
    let painter_names: Vec<String> =
        sh.e.painter
            .layers()
            .iter()
            .map(|l| l.props.name.clone())
            .collect();
    assert_eq!(sh.e.painter.layers().len(), n + 2, "{painter_names:?}");
    assert_eq!(
        painter_names[painter_names.len() - 2..],
        [light_guide::SHADOW_LAYER, light_guide::HIGHLIGHT_LAYER],
        "on top"
    );
    assert!(
        !sh.s.tooling.guides.lighting.show,
        "the preview hidden after Build (it'd light it twice)"
    );
    sh.save("light-sources-built");
    sh.e.apply(&mut sh.s, &Action::Undo);
    sh.e.tick(&mut sh.s, std::time::Instant::now());
    assert_eq!(sh.e.painter.layers().len(), n, "one undo takes both away");
    // the pose mannequin, lit by the same lights (shown again)
    act(&mut sh, "Light sources: show on");
    sh.s.mannequin.open = true;
    crate::shell::engine::mannequin::tick(&mut sh.e, &mut sh.s, std::time::Instant::now());
    assert_eq!(
        sh.s.mannequin.lamps.as_ref().map(|l| l.list.len()),
        Some(1),
        "the light on the mannequin"
    );
    sh.pass();
    sh.pass();
    sh.save("light-sources-mannequin");
    sh.s.mannequin.open = false;
    sh.pass();
    // the card's Show switch, then Close
    act(&mut sh, "Light sources: show off");
    wait_map_off(&mut sh);
    act(&mut sh, light_guide::CLOSE);
    assert!(sh.s.light_guide.is_none());
}

fn wait_map_off(sh: &mut Shell) {
    crate::shell::engine::light_guide::tick(&mut sh.e, &mut sh.s);
    assert!(
        sh.s.light_map.is_none(),
        "no preview while the lights are hidden"
    );
}

/// The Bones window worked by hand: a hand dragged takes its arm along, a foot's planted
/// and held as the body's moved, a bone's stretched, and a bent joint's shape corrected by
/// dragging a dot on the bent drawing.
#[test]
fn a_character_is_posed_by_dragging_its_hand_planted_stretched_and_corrected() {
    use crate::shell::engine::bones::{self, tail};
    let Some(mut sh) = Shell::new(Workspace::Animate) else {
        return;
    };
    sh.ui.reduce_motion = true;
    sh.s.frame = 0;
    let li =
        sh.s.sheet
            .tracks
            .iter()
            .position(|t| t.kind == 'C')
            .unwrap();
    sh.s.active_layer = li;
    let layer = sh.s.sheet.tracks[li].layer;
    let (w, h) = (sh.s.view.doc_w as f32, sh.s.view.doc_h as f32);
    // (an arm to the left of the window: shoulder, elbow, hand)
    let (a, b, c) = (
        (w * 0.10, h * 0.45),
        (w * 0.22, h * 0.52),
        (w * 0.34, h * 0.45),
    );
    for x in [
        bones::OPEN.to_string(),
        format!("{}{} {} {} {}", bones::ADD, a.0, a.1, b.0, b.1),
        format!("{}{} {} {} {}", bones::ADD, b.0, b.1, c.0, c.1),
    ] {
        sh.e.apply(&mut sh.s, &Action::Other(x));
    }
    sh.s.bones_ui.mode = 1;
    sh.pass();
    let end = |sh: &Shell, i: usize| {
        let r = &sh.s.rigs[&layer];
        let p = r.place(&r.turns_on(sh.s.frame, sh.s.fps), sh.s.frame);
        (p[0].head, tail(&r.bones[i], &p[i]))
    };
    let near = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1) < w * 0.006;
    let drag = |sh: &mut Shell, from: (f32, f32), to: (f32, f32)| {
        let (p, q) = (sh.screen(from), sh.screen(to));
        let mid = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
        sh.ui.pointer_moved(p.0, p.1);
        sh.pass();
        sh.ui.pointer_button(true);
        sh.pass();
        for at in [mid, q, q] {
            sh.ui.pointer_moved(at.0, at.1);
            sh.pass();
        }
        sh.ui.pointer_button(false);
        sh.pass();
        sh.pass();
    };
    let press = |sh: &mut Shell, name: &str| {
        // (scrolled into the part of the card above its buttons, if it's further down)
        let mut r = sh.settled(name);
        for _ in 0..40 {
            let card = sh.ui.rect_of("window/Bones").unwrap();
            let foot = sh.ui.rect_of("bones/make").unwrap().y - 24.0;
            let y = r.y + r.h / 2.0;
            if y > card.y + 70.0 && y < foot {
                break;
            }
            sh.ui.pointer_moved(card.x + 12.0, card.y + card.h / 2.0);
            sh.pass();
            sh.ui.scrolled(if y >= foot { 96.0 } else { -96.0 });
            r = sh.settled(name);
        }
        sh.click((r.x + r.w / 2.0, r.y + r.h / 2.0));
        sh.pass();
    };
    // one bone: the elbow stays put
    drag(&mut sh, c, (w * 0.32, h * 0.60));
    assert!(near(end(&sh, 0).1, b), "only the forearm turned");
    // the limb: the hand goes where it's dragged, the elbow follows, the shoulder stays
    let hand = end(&sh, 1).1;
    press(&mut sh, "bones/drag/1");
    assert_eq!(sh.s.bones_ui.drag_mode, 1);
    let to = (w * 0.22, h * 0.70);
    drag(&mut sh, hand, to);
    let (shoulder, now) = end(&sh, 1);
    assert!(near(now, to), "the hand's at {now:?}, dragged to {to:?}");
    assert!(
        near(shoulder, a) && !near(end(&sh, 0).1, b),
        "the arm came along"
    );
    sh.save("bones-limb");
    // the joint wiggled through straight, over and over: the window keeps its place and its
    // size (it grew and shrank with a button that came and went, and flashed)
    press(&mut sh, "bones/drag/0");
    let p = sh.screen(end(&sh, 1).1);
    sh.ui.pointer_moved(p.0, p.1);
    sh.pass();
    sh.ui.pointer_button(true);
    sh.pass();
    let card = sh.settled("window/Bones");
    let e0 = end(&sh, 0);
    // (the forearm as it was drawn: its own turn nothing)
    let rest = (c.1 - b.1).atan2(c.0 - b.0) - (b.1 - a.1).atan2(b.0 - a.0);
    let way = (e0.1.1 - e0.0.1).atan2(e0.1.0 - e0.0.0) + rest;
    let (mut least, mut most) = (f32::MAX, 0.0f32);
    for k in 0..60 {
        let t = way + 0.4 * (k as f32 * 0.9).sin();
        let q = sh.screen((e0.1.0 + w * 0.12 * t.cos(), e0.1.1 + w * 0.12 * t.sin()));
        sh.ui.pointer_moved(q.0, q.1);
        sh.pass();
        assert_eq!(sh.ui.rect_of("window/Bones"), Some(card), "move {k}");
        let bent = (sh.s.bones_ui.turns[1] + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        (least, most) = (least.min(bent.abs()), most.max(bent.abs()));
    }
    assert!(
        least < 0.1 && most > 0.3,
        "it went through straight: {least} to {most}"
    );
    let q = sh.screen(to);
    sh.ui.pointer_moved(q.0, q.1);
    sh.pass();
    sh.ui.pointer_button(false);
    sh.pass();
    sh.pass();
    press(&mut sh, "bones/drag/1");
    let hand = end(&sh, 1).1;
    drag(&mut sh, hand, to);
    // planted: the body moved, the hand stays
    press(&mut sh, "bones/plant");
    assert_eq!(sh.s.rigs[&layer].plants.len(), 1);
    sh.s.frame = 6;
    sh.pass();
    drag(&mut sh, a, (a.0 + w * 0.02, a.1 + h * 0.03));
    let (moved, held) = end(&sh, 1);
    assert!(near(held, to) && !near(moved, a), "{held:?} {moved:?}");
    sh.save("bones-planted");
    // stretched: longer, still held where it's planted; back to its own
    press(&mut sh, "bones/drag/3");
    let elbow = end(&sh, 0).1;
    let out = (
        moved.0 + (elbow.0 - moved.0) * 1.3,
        moved.1 + (elbow.1 - moved.1) * 1.3,
    );
    drag(&mut sh, elbow, out);
    let k = sh.s.rigs[&layer].drive().lengths(6.0, 2)[0];
    assert!((k - 1.3).abs() < 0.08, "{k}");
    press(&mut sh, "bones/unstretch");
    assert_eq!(sh.s.rigs[&layer].drive().lengths(6.0, 2)[0], 1.0);
    // the joint's shape: a dot dragged on the bent drawing lands under the pointer
    let hand = end(&sh, 1).1;
    sh.click(sh.screen(hand));
    sh.pass();
    press(&mut sh, "bones/fix");
    assert_eq!(sh.s.bones_ui.mode, 5);
    sh.pass();
    let dot = |sh: &Shell| {
        let r = &sh.s.rigs[&layer];
        let t = bones::shown_turns(&sh.s);
        let p = r.place(&t, sh.s.frame);
        let q = bones::shown_deform(&sh.s, r, &t)[0][7];
        bones::bend(&r.bones, &r.paint, &p, q)
    };
    let from = dot(&sh);
    let to = (from.0 + w * 0.012, from.1 + h * 0.012);
    drag(&mut sh, from, to);
    let sl = &sh.s.rigs[&layer].sliders[0];
    assert_eq!(sl.shapes.len(), 1, "saved on the slider the joint moves");
    let got = dot(&sh);
    assert!(near(got, to), "{got:?} for {to:?}");
    assert!(sh.s.rigs[&layer].deformers[0].keys.is_empty());
    sh.save("bones-shape");
    press(&mut sh, "bones/bend/shaped");
    assert_eq!((sh.s.bones_ui.mode, sh.s.bones_ui.shaping), (1, None));
}
