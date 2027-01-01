//! The app's own windows driven as a person would (the whole shell, simulated input, the
//! engine carrying out what they ask): the start page, New project, Settings, About, the
//! View menu. Skips without Vulkan. Every check keeps to a folder of its own.

use std::path::PathBuf;
use std::time::Instant;

use krayumi_gpu::{Error, Gpu, Renderer2d};
use krayumi_ui::ui::{Key, Rect, Ui};

use crate::shell::engine::{Engine, files};
use crate::shell::{build, home};
use crate::state::{Action, State};

const W: f32 = 1440.0;
const H: f32 = 900.0;

/// (the renderer goes before the GPU it was made on: fields drop in order)
struct App {
    r: Renderer2d,
    ui: Ui,
    s: State,
    e: Engine,
    _gpu: Gpu,
    canvas: Rect,
}

fn home_dir(name: &str) -> PathBuf {
    let d = crate::paths::test_root().join("screens").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.clone()));
    d
}

impl App {
    fn new(s: State) -> Option<App> {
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
        let mut s = s;
        // (no motion: what's on screen is where it ends up, whatever the time between passes)
        s.settings.reduce_motion = true;
        let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
        e.tick(&mut s, Instant::now());
        s.home.wait();
        let mut a = App {
            r,
            ui,
            s,
            e,
            _gpu: gpu,
            canvas: Rect::default(),
        };
        a.pass();
        Some(a)
    }

    /// One pass of the shell, then what it asked for carried out (as the window does).
    fn pass(&mut self) {
        let s = &mut self.s;
        let mut canvas = Rect::default();
        self.ui.pass(&mut self.r, W, H, |f| {
            (_, canvas) = build(f, s, W, H);
        });
        self.canvas = canvas;
        for a in std::mem::take(&mut self.s.actions) {
            self.e.apply(&mut self.s, &a);
        }
        self.e.tick(&mut self.s, Instant::now());
        self.s.home.wait();
    }

    /// The hub's Projects page (the start page's cards: New, Recent, the gallery).
    fn projects(&mut self) {
        self.s.hub.go(crate::shell::hub::Page::Projects);
        // (already in: the page's short rise would move what's clicked between passes)
        self.s.hub.enter = crate::shell::hub::Ease::at_rest(1.0);
        self.pass();
        self.pass();
    }

    /// The middle of a control drawn last pass, by its name.
    fn at(&self, name: &str) -> (f32, f32) {
        let r = self.ui.rect_of(name).unwrap_or_else(|| panic!("no {name}"));
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    fn click(&mut self, x: f32, y: f32) {
        self.ui.pointer_moved(x, y);
        self.pass();
        self.ui.pointer_button(true);
        self.pass();
        self.ui.pointer_button(false);
        self.pass();
        self.pass();
    }

    /// Scrolls the list under widget `name` (the wheel over it) until its middle is inside
    /// `list`'s visible part (`list`: the list's scroll bar, as tall as what shows). Where
    /// it is then.
    fn reveal(&mut self, name: &str, list: &str) -> Rect {
        let name = name.to_string();
        self.reveal_by(move |a| a.ui.rect_of(&name).expect("never drawn"), list)
    }

    /// [`App::reveal`] for what `find` says is where (a start page tile, say).
    fn reveal_by(&mut self, find: impl Fn(&App) -> Rect, list: &str) -> Rect {
        krayumi_ui::ui::keep_names(true);
        self.pass();
        for _ in 0..40 {
            let r = self.settled(&find);
            let v = self.ui.rect_of(list).expect(list);
            let mid = r.y + r.h / 2.0;
            if mid > v.y + 4.0 && mid < v.bottom() - 4.0 {
                krayumi_ui::ui::keep_names(false);
                return r;
            }
            // (the wheel over the list, well inside it)
            self.ui.pointer_moved(v.x - 200.0, v.y + v.h / 2.0);
            self.pass();
            self.ui.scrolled(if mid >= v.bottom() - 4.0 {
                160.0
            } else {
                -160.0
            });
            self.pass();
        }
        panic!("never came into view in {list}");
    }

    /// Where `find` says, once it stops moving (a scroll glides there over a few passes).
    fn settled(&mut self, find: &impl Fn(&App) -> Rect) -> Rect {
        let mut last = find(self);
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.pass();
            let now = find(self);
            if now == last {
                return now;
            }
            last = now;
        }
        last
    }

    /// A key as the window hands it over: through Settings and the keymap first.
    fn press(&mut self, name: &str, ctrl: bool, shift: bool, alt: bool) {
        use crate::shell::shortcuts::{Routed, route};
        let typing = self.ui.typing();
        let (name, ctrl, shift, alt) =
            match route(&mut self.s, typing, name, true, (ctrl, shift, alt)) {
                Routed::Gone => {
                    self.pass();
                    self.pass();
                    return;
                }
                Routed::Same => (name.to_string(), ctrl, shift, alt),
                Routed::As(e) => (e.name.to_string(), e.ctrl, e.shift, e.alt),
            };
        self.ui.key(Key {
            name,
            text: None,
            ctrl,
            shift,
            alt,
        });
        self.pass();
        self.pass();
    }

    fn key(&mut self, name: &str, text: Option<&str>, ctrl: bool) {
        self.ui.key(Key {
            name: name.into(),
            text: text.map(Into::into),
            ctrl,
            shift: false,
            alt: false,
        });
        self.pass();
        self.pass();
    }
}

/// Where the start page's New tile `i` is (as `home::build` lays them out at W).

#[test]
fn the_app_starts_on_the_start_page_and_a_template_makes_a_project() {
    let _d = home_dir("template");
    let Some(mut a) = App::new(State::start(Default::default())) else {
        return;
    };
    assert!(a.s.home.shown, "the start page, never the demo");
    assert_eq!(a.s.project.name, "Untitled");
    assert_eq!(a.s.layers.len(), 1);
    assert!(!a.s.sheet.demo);
    // Square: 1080 × 1080 at 12 fps (New is on the hub's Projects page)
    a.projects();
    let (x, y) = a.at("home/new/2");
    a.click(x, y);
    assert!(!a.s.home.shown, "a new project leaves the start page");
    assert_eq!((a.e.painter.width(), a.e.painter.height()), (1080, 1080));
    assert_eq!(a.s.fps, 12);
    assert!(!a.s.project.unsaved);
    // the studio's view fits the new canvas in its card
    assert!(a.canvas.w > 100.0);
    assert!(a.s.view.zoom > 0.0 && a.s.view.zoom < 1.0);
    // the mark brings the start page back, the project still open behind it
    let mark = a.s.header.layout.mark;
    a.click(mark.x + 20.0, mark.y + 20.0);
    assert!(a.s.home.shown && a.s.home.from_studio);
    assert_eq!(a.e.painter.width(), 1080);
}

#[test]
fn new_project_takes_any_size_and_frame_rate() {
    let _d = home_dir("custom");
    let Some(mut a) = App::new(State::start(Default::default())) else {
        return;
    };
    // Custom opens New project on its fields
    a.projects();
    let (x, y) = a.at("home/new/custom");
    a.click(x, y);
    assert!(a.s.dialogs.new_project.open && a.s.dialogs.new_project.custom);
    a.s.dialogs.new_project.width = "640".into();
    a.s.dialogs.new_project.height = "48".into();
    a.pass();
    a.key("Return", None, false);
    assert!(
        a.s.home.shown && a.s.dialogs.new_project.open,
        "a side under 64 px isn't made"
    );
    a.s.dialogs.new_project.height = "480".into();
    a.s.dialogs.new_project.fps = "15".into();
    a.pass();
    a.key("Return", None, false);
    assert!(!a.s.dialogs.new_project.open && !a.s.home.shown);
    assert_eq!(
        (a.e.painter.width(), a.e.painter.height(), a.s.fps),
        (640, 480, 15)
    );
    // Ctrl+N in the studio: the same window
    a.key("n", None, true);
    assert!(a.s.dialogs.new_project.open);
    a.key("Escape", None, false);
    assert!(!a.s.dialogs.new_project.open, "Escape puts it away");
}

#[test]
fn settings_change_the_app_and_are_kept() {
    let d = home_dir("settings");
    let Some(mut a) = App::new(State::blank(Default::default())) else {
        return;
    };
    a.key("comma", None, true);
    assert!(a.s.dialogs.settings.open, "Ctrl+, opens Settings");
    // Left-handed's switch (its place: the rows above it are as tall as their words)
    let before = a.s.header.layout;
    // (scrolled into view: the General page is longer than the window)
    let r = a.reveal("settings/left", "settings/section/scroll/bar");
    a.click(r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert!(a.s.settings.left_handed);
    assert_eq!(a.s.settings.ui_scale, 1.0, "nothing else changed");
    // kept (the shell writes it when it changes; here, as it would)
    crate::settings::save(&a.s.settings);
    crate::settings::flush();
    assert!(crate::settings::load().left_handed);
    assert!(crate::settings::file().starts_with(&d));
    a.key("Escape", None, false);
    assert!(!a.s.dialogs.settings.open);
    a.pass();
    let r = crate::shell::layout::regions_for(W, H, a.s.workspace, true);
    assert!(a.canvas.x > r.panel.right(), "the panel on the left");
    assert!(
        a.canvas.right() < r.tools.unwrap().x,
        "the tools on the right"
    );
    assert_eq!(a.s.header.layout.mark, before.mark, "the header stays");
}

#[test]
fn about_shows_the_credits_and_every_licence() {
    let _d = home_dir("about");
    let Some(mut a) = App::new(State::start(Default::default())) else {
        return;
    };
    // the start page's About
    a.s.dialogs.about.open = true;
    a.pass();
    a.pass();
    assert!(a.s.dialogs.about.open);
    a.s.dialogs.about.licences = true;
    a.pass();
    // scrolled to the end: the fonts' licences are the last thing
    let c = crate::shell::kit::modal_content(Rect::new(0.0, 0.0, W, H), (680.0, 640.0));
    a.ui.pointer_moved(c.x + 100.0, c.y + 200.0);
    a.ui.scrolled(1e7);
    a.pass();
    a.pass();
    assert!(a.s.dialogs.about.open);
    a.key("Escape", None, false);
    assert!(!a.s.dialogs.about.open && !a.s.dialogs.about.licences);
    assert!(crate::shell::dialogs::notice_count() > 300);
}

#[test]
fn recent_projects_open_and_leave_the_list_from_the_start_page() {
    let d = home_dir("recent");
    let p = d.join("Kept.ppstudio");
    {
        let (mut e, mut s) = {
            let mut s = State::blank(Default::default());
            let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
            e.tick(&mut s, Instant::now());
            (e, s)
        };
        assert!(files::save_to(&mut e, &mut s, &p));
    }
    let Some(mut a) = App::new(State::start(Default::default())) else {
        return;
    };
    a.projects();
    let data = a.s.home.data.clone().unwrap();
    assert_eq!(data.recent.len(), 1);
    assert!(data.recent[0].thumb.is_some(), "with its thumbnail");
    assert_eq!(data.recent[0].size, Some((1920, 1080)));
    let path = a.s.home.tiles[0].0.clone();
    assert_eq!(path, std::fs::canonicalize(&p).unwrap());
    // × takes it off the list (the file stays)
    // (scrolled into view: the start page's rows above it push it below the window)
    let tile = a.reveal_by(|a| a.s.home.tiles[0].1, "home/scroll/bar");
    a.ui.pointer_moved(tile.x + 20.0, tile.y + 20.0);
    a.pass();
    a.click(tile.right() - 26.0, tile.y + 30.0);
    assert!(a.s.home.data.as_ref().unwrap().recent.is_empty());
    assert!(p.is_file());
    // opened from the list
    files::recent::add(&p);
    a.s.home.reload();
    a.pass();
    a.pass();
    let tile = a.reveal_by(|a| a.s.home.tiles[0].1, "home/scroll/bar");
    a.click(tile.x + 60.0, tile.y + 60.0);
    assert!(!a.s.home.shown);
    assert_eq!(a.s.project.name, "Kept");
}

#[test]
fn every_copy_left_is_offered_on_the_start_page() {
    let d = home_dir("offered");
    // two projects left unsaved: one never saved, one with a file
    std::fs::create_dir_all(files::recovery::dir()).unwrap();
    for (name, path) in [("Untitled", None), ("Walk", Some(d.join("Walk.ppstudio")))] {
        let mut s = State::blank(Default::default());
        let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
        e.tick(&mut s, Instant::now());
        if let Some(p) = &path {
            assert!(files::save_to(&mut e, &mut s, p));
        }
        s.project.name = name.into();
        let copy = files::recovery_path(&s);
        assert!(files::save_to(&mut e, &mut s, &copy));
        files::recovery::note(&copy, path.as_deref());
    }
    let Some(mut a) = App::new(State::start(Default::default())) else {
        return;
    };
    let rec = a.s.home.data.clone().unwrap().recovery;
    assert_eq!(rec.len(), 2, "{rec:?}");
    assert!(
        a.s.project.asking.is_none(),
        "the start page offers them, no question"
    );
    // Recover the one of Walk: it's Walk, unsaved
    let i = rec.iter().position(|r| r.of.is_some()).unwrap();
    a.e.apply(
        &mut a.s,
        &Action::File(format!(
            "{}{}",
            files::RECOVER_OPEN_PATH,
            rec[i].path.to_string_lossy()
        )),
    );
    assert!(!a.s.home.shown);
    assert_eq!(a.s.project.name, "Walk");
    assert!(a.s.project.unsaved);
    // the other, discarded from the start page
    a.s.home.show();
    a.s.home.wait();
    a.e.apply(
        &mut a.s,
        &Action::File(format!(
            "{}{}",
            files::RECOVER_DISCARD_PATH,
            rec[1 - i].path.to_string_lossy()
        )),
    );
    a.s.home.wait();
    assert_eq!(a.s.home.data.as_ref().unwrap().recovery.len(), 1);
}

#[test]
fn the_view_menu_works_the_canvas() {
    let _d = home_dir("view");
    let Some(mut a) = App::new(State::blank(Default::default())) else {
        return;
    };
    // (snappy zoom: each step at once)
    a.s.settings.smooth_zoom = false;
    a.s.header.view_item = Some("Fit to window".into());
    a.pass();
    let fit = a.s.view.zoom;
    a.s.header.view_item = Some("Zoom in".into());
    a.pass();
    assert!((a.s.view.zoom - fit * 1.25).abs() < 1e-3);
    a.s.header.view_item = Some("Fit to window".into());
    a.pass();
    assert!((a.s.view.zoom - fit).abs() < 1e-3);
    a.s.header.view_item = Some("Actual size".into());
    a.pass();
    assert_eq!(a.s.view.zoom, 1.0);
}

#[test]
fn templates_are_the_current_apps() {
    let sizes: Vec<_> = home::TEMPLATES
        .iter()
        .map(|t| (t.width, t.height, t.fps))
        .collect();
    assert_eq!(
        sizes,
        [
            (1920, 1080, 24),
            (3840, 2160, 24),
            (1080, 1080, 12),
            (1080, 1920, 24),
            (1280, 720, 12),
            (2480, 3508, 24),
            (1600, 1200, 12)
        ]
    );
    assert_eq!(
        home::TEMPLATES[2].action(),
        Action::File(format!("{}1080x1080@12", files::NEW_SIZED))
    );
    // the value study: a greyscale project (S14-T19)
    assert_eq!(
        home::TEMPLATES[6].action(),
        Action::File(format!("{}1600x1200@12 grey", files::NEW_SIZED))
    );
}

#[test]
fn shortcuts_change_in_settings_and_then_work() {
    home_dir("shortcuts");
    let mut s = State::demo();
    s.home.shown = false;
    let Some(mut a) = App::new(s) else {
        return;
    };
    use crate::state::Tool;
    // the usual keys
    a.press("e", false, false, false);
    assert_eq!(a.s.tool, Tool::Eraser);
    a.press("b", false, false, false);
    assert_eq!(a.s.tool, Tool::Brush);
    // Settings › Keyboard shortcuts: the Brush on Y
    a.s.dialogs.settings.open = true;
    a.s.dialogs.settings.section = 3;
    a.pass();
    a.pass();
    a.s.dialogs.settings.capturing = Some("brush");
    a.press("Shift_L", false, true, false);
    assert_eq!(
        a.s.dialogs.settings.capturing,
        Some("brush"),
        "a modifier alone: still waiting"
    );
    a.press("y", false, false, false);
    assert_eq!(a.s.dialogs.settings.capturing, None);
    assert_eq!(a.s.settings.keys["brush"], "Y");
    // the Eraser on Y too: it's the Brush's, so asked; taken, the Brush gets E
    a.s.dialogs.settings.capturing = Some("eraser");
    a.press("y", false, false, false);
    assert_eq!(a.s.settings.keys["eraser"], "E", "not yet: asked first");
    a.s.dialogs.settings.open = false;
    a.pass();
    assert_eq!(
        a.s.dialogs.settings.capturing, None,
        "closing stops the wait"
    );
    a.s.settings.keys.insert("eraser".into(), "B".into());
    a.s.settings.keys.insert("brush".into(), "Y".into());
    a.pass();
    // Y is the Brush now, B the Eraser, E nothing
    a.s.tool = Tool::Fill;
    a.pass();
    a.press("e", false, false, false);
    a.press("y", false, false, false);
    assert_eq!(a.s.tool, Tool::Brush);
    a.press("b", false, false, false);
    assert_eq!(a.s.tool, Tool::Eraser);
    a.press("e", false, false, false);
    assert_eq!(a.s.tool, Tool::Eraser, "E gave its action away");
    // ',' and '.' step through the frames as the arrows do
    let f0 = a.s.frame;
    a.press("period", false, false, false);
    assert_eq!(a.s.frame, f0 + 1);
    a.press("comma", false, false, false);
    assert_eq!(a.s.frame, f0);
    // 4 turns the view, 5 straightens it
    a.press("4", false, false, false);
    assert!(a.s.view.angle > 0.1, "{}", a.s.view.angle);
    a.press("5", false, false, false);
    assert!(a.s.view.angle.abs() < 1e-3 || (a.s.view.angle - std::f32::consts::TAU).abs() < 1e-3);
    // Shift+O pins the frame; Alt+R shows the reference (in the corner: the top of the
    // side panel, the panel's tab as it was) and hides it
    a.press("o", false, true, false);
    assert!(a.s.pins.contains(&a.s.frame));
    let ws = a.s.workspace.index();
    let before = a.s.panel_tab[ws];
    a.s.settings.reference.place = "corner".into();
    a.press("r", false, false, true);
    assert!(a.s.settings.reference.shown);
    assert!(a.s.settings.layout.dock, "the side panel shows it");
    assert_eq!(a.s.panel_tab[ws], before);
    a.press("r", false, false, true);
    assert!(!a.s.settings.reference.shown);
    // Shift+ a tool's letter is the shortcut's, not the tool's: Shift+M a marker
    let tool = a.s.tool;
    a.press("M", false, true, false);
    assert_eq!(a.s.tool, tool, "Shift+M isn't the Select tool");
    assert!(
        crate::shell::engine::frames::cut_markers(&a.s)
            .iter()
            .any(|m| m.0 == a.s.frame),
        "Shift+M: a marker here"
    );
}

#[test]
fn the_panel_and_the_timeline_resize_by_their_edges_and_fold_away() {
    home_dir("layout");
    let mut s = State::demo();
    s.home.shown = false;
    s.workspace = crate::state::Workspace::Animate;
    let Some(mut a) = App::new(s) else {
        return;
    };
    let regions = |a: &App| {
        crate::shell::layout::regions_with(
            W,
            H,
            a.s.workspace,
            a.s.settings.left_handed,
            &a.s.settings.layout,
        )
    };
    let drag = |a: &mut App, from: (f32, f32), to: (f32, f32)| {
        a.ui.pointer_moved(from.0, from.1);
        a.pass();
        a.ui.pointer_button(true);
        a.pass();
        for k in 1..=4 {
            let u = k as f32 / 4.0;
            a.ui.pointer_moved(from.0 + (to.0 - from.0) * u, from.1 + (to.1 - from.1) * u);
            a.pass();
        }
        a.ui.pointer_button(false);
        a.pass();
    };
    let r = regions(&a);
    let w0 = r.panel.w;
    // the panel's edge, 100 px towards the canvas: 100 px wider
    let ex = r.panel.x - crate::shell::layout::GAP / 2.0;
    drag(
        &mut a,
        (ex, r.panel.y + 200.0),
        (ex - 100.0, r.panel.y + 200.0),
    );
    assert_eq!(a.s.settings.layout.dock_width as f32, w0 + 100.0);
    assert_eq!(regions(&a).panel.w, w0 + 100.0);
    // the timeline's edge, 80 px up: 80 px taller
    let r = regions(&a);
    let h0 = r.strip.h;
    let ey = r.strip.y - crate::shell::layout::GAP / 2.0;
    drag(
        &mut a,
        (r.strip.x + 400.0, ey),
        (r.strip.x + 400.0, ey - 80.0),
    );
    assert_eq!(regions(&a).strip.h, h0 + 80.0);
    // folded away: the canvas has their room
    let c0 = a.canvas;
    a.s.settings.layout.dock = false;
    a.s.settings.layout.bottom = false;
    a.pass();
    a.pass();
    assert!(
        a.canvas.w > c0.w + 300.0 && a.canvas.h > c0.h + 200.0,
        "{c0:?} → {:?}",
        a.canvas
    );
}

/// The gallery (S18-T29): the projects folder's projects and folders on the start page;
/// several picked and duplicated; one dragged onto a folder moves there, one dragged among
/// the others (your order) goes there, and one dragged out of the window is handed to the
/// system's drag.
#[test]
fn the_gallery_shows_the_projects_folder_and_works_on_several() {
    let d = home_dir("gallery");
    let projects = d.join("Drawings");
    std::fs::create_dir_all(projects.join("Characters")).unwrap();
    for (name, w) in [("Fox", 64), ("Owl", 48), ("Bear", 32)] {
        ppstudio::Project::new("test", "2026-12-07T00:00:00Z", w, 40, 12)
            .save(&projects.join(format!("{name}.ppstudio")))
            .unwrap();
    }
    let mut s = State::start(Default::default());
    s.settings.project_folder = projects.to_string_lossy().into_owned();
    s.settings.recent_count = 0;
    s.settings.gallery_sort = "name".into();
    // (the drawing time card off: the tiles in the window)
    s.settings.drawing_time = false;
    let Some(mut a) = App::new(s) else {
        return;
    };
    crate::shell::gallery::wait(&mut a.s);
    a.projects();
    let tile = |a: &App, name: &str| {
        a.s.gallery
            .tiles
            .iter()
            .find(|(p, _)| p.file_stem().is_some_and(|s| s == name))
            .map(|(_, r)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
            .unwrap_or_else(|| panic!("no {name} tile: {:?}", a.s.gallery.tiles))
    };
    let names: Vec<String> =
        a.s.gallery
            .data
            .as_ref()
            .unwrap()
            .projects
            .iter()
            .map(|p| p.name.clone())
            .collect();
    assert_eq!(names, ["Bear", "Fox", "Owl"], "by name");
    assert_eq!(a.s.gallery.data.as_ref().unwrap().folders.len(), 1);
    a.ui.pointer_moved(10.0, 10.0);
    a.pass();
    // Select: two picked, duplicated
    a.s.gallery.selecting = true;
    a.pass();
    // (scrolled into view: the start page's rows above push the gallery below the window)
    let rect = |a: &App, name: &str| {
        let (x, y) = tile(a, name);
        Rect::new(x - 1.0, y - 1.0, 2.0, 2.0)
    };
    a.reveal_by(|a| rect(a, "Owl"), "home/scroll/bar");
    let (x, y) = tile(&a, "Fox");
    a.click(x, y);
    let (x, y) = tile(&a, "Owl");
    a.click(x, y);
    assert_eq!(a.s.gallery.picked.len(), 2, "picked, not opened");
    assert!(a.s.home.shown);
    let r = a.ui.rect_of("home/gallery/duplicate").expect("Duplicate");
    a.click(r.x + r.w / 2.0, r.y + r.h / 2.0);
    crate::shell::gallery::wait(&mut a.s);
    a.pass();
    assert!(projects.join("Fox copy.ppstudio").exists());
    assert!(projects.join("Owl copy.ppstudio").exists());
    assert_eq!(a.s.gallery.note, "Duplicated 2 projects.");
    a.s.gallery.selecting = false;
    a.s.gallery.picked.clear();
    a.pass();
    // Bear dragged onto Characters: moved there
    let drag = |a: &mut App, from: (f32, f32), to: (f32, f32)| {
        a.ui.pointer_moved(from.0, from.1);
        a.pass();
        a.ui.pointer_button(true);
        a.pass();
        for k in 1..=6 {
            let u = k as f32 / 6.0;
            a.ui.pointer_moved(from.0 + (to.0 - from.0) * u, from.1 + (to.1 - from.1) * u);
            a.pass();
        }
    };
    let bear = tile(&a, "Bear");
    let chars = tile(&a, "Characters");
    drag(&mut a, bear, chars);
    assert_eq!(
        a.s.gallery.dragging.as_deref(),
        Some(projects.join("Bear.ppstudio").as_path())
    );
    a.ui.pointer_button(false);
    a.pass();
    crate::shell::gallery::wait(&mut a.s);
    a.pass();
    assert!(
        projects.join("Characters/Bear.ppstudio").exists(),
        "{}",
        a.s.gallery.note
    );
    assert!(!projects.join("Bear.ppstudio").exists());
    a.ui.pointer_moved(10.0, 10.0);
    a.pass();
    // your order: Owl dragged before Fox
    a.s.settings.gallery_sort = "own".into();
    a.pass();
    a.pass();
    // (the gallery is below the fold on the hub's Projects page: scrolled to, as one would)
    a.ui.smooth_scroll = false;
    a.ui.pointer_moved(W / 2.0, H / 2.0);
    a.ui.scrolled(1e7);
    a.pass();
    a.pass();
    let (owl, fox) = (tile(&a, "Owl"), tile(&a, "Fox"));
    drag(&mut a, owl, (fox.0 - 40.0, fox.1));
    a.ui.pointer_button(false);
    a.pass();
    a.pass();
    let names: Vec<String> =
        a.s.gallery
            .data
            .as_ref()
            .unwrap()
            .projects
            .iter()
            .map(|p| p.name.clone())
            .collect();
    let (o, f) = (
        names.iter().position(|n| n == "Owl").unwrap(),
        names.iter().position(|n| n == "Fox").unwrap(),
    );
    assert!(o < f, "Owl before Fox now: {names:?}");
    a.ui.pointer_moved(10.0, 10.0);
    a.pass();
    // out of the window: the system's drag (the new order in, and drawn)
    crate::shell::gallery::wait(&mut a.s);
    a.pass();
    a.pass();
    let fox = tile(&a, "Fox");
    drag(&mut a, fox, (W - 1.0, fox.1));
    assert_eq!(
        a.s.gallery.drag_out.as_deref(),
        Some([projects.join("Fox.ppstudio")].as_slice())
    );
    a.ui.pointer_button(false);
    a.pass();
    // into the folder, and back by the path above
    a.s.gallery.drag_out = None;
    let chars = tile(&a, "Characters");
    a.click(chars.0, chars.1);
    crate::shell::gallery::wait(&mut a.s);
    a.pass();
    assert_eq!(
        a.s.gallery.data.as_ref().unwrap().projects.len(),
        1,
        "Bear's in there"
    );
    let r = a.ui.rect_of("home/gallery/crumb/0").expect("the path back");
    a.click(r.x + r.w / 2.0, r.y + r.h / 2.0);
    crate::shell::gallery::wait(&mut a.s);
    a.pass();
    assert_eq!(a.s.gallery.data.as_ref().unwrap().dir, projects);
}

/// #1108: a drawing never saved shows first in Recent when the start page comes back
/// over it, with its picture; a click goes back to it.
#[test]
fn the_drawing_just_made_shows_in_recent() {
    let _d = home_dir("this-drawing");
    let Some(mut a) = App::new(State::start(Default::default())) else {
        return;
    };
    a.projects();
    let (x, y) = a.at("home/new/2");
    a.click(x, y);
    assert!(!a.s.home.shown);
    // a stroke, never saved
    a.s.tool = crate::state::Tool::Brush;
    a.e.down(&a.s, 200.0, 200.0, 0.8, (0.0, 0.0), 0);
    for i in 1..30u32 {
        a.e.moved(200.0 + i as f32 * 10.0, 220.0, 0.8, (0.0, 0.0), i * 8);
    }
    a.e.up();
    a.pass();
    assert!(a.s.project.path.is_none());
    // back to the start page
    let mark = a.s.header.layout.mark;
    a.click(mark.x + 20.0, mark.y + 20.0);
    assert!(a.s.home.shown && a.s.home.from_studio);
    a.projects();
    assert!(a.s.home.current.is_some(), "its picture was made");
    a.reveal("home/recent/this", "home/scroll/bar");
    let (x, y) = a.at("home/recent/this");
    a.click(x, y);
    assert!(!a.s.home.shown, "the tile goes back to the drawing");
}

/// Every pop-up card keeps to the window, its × and its buttons in view, even in a short
/// window (its content scrolls over them, #1161).
#[test]
fn pop_up_buttons_stay_in_a_short_window() {
    let _home = home_dir("short-window");
    let (w, h) = (1180.0, 700.0);
    for (screen, card, button) in [
        ("webtoon", "window/Webtoon strips", "webtoon/close"),
        ("pencil-test", "window/Pencil test", "pencil/close"),
        ("print", "window/Print", "print/close"),
        ("light", "window/Light and shadow", "light/close"),
        ("track-point", "window/Track a point", "track/close"),
        ("fill-check", "window/Check fills", "fill-check/close"),
        ("clips", "window/Animated clips", "clips/close"),
        ("sound-mixer", "window/Sound mixer", "sound-mixer/close"),
        ("camera-shake", "window/Camera shake", "shake/apply"),
        ("walk-cycle", "window/Walk cycle", "walk/apply"),
        ("boil", "window/Living lines", "boil/apply"),
        ("perform", "window/Live performance", "perform/live"),
        ("particles", "window/Particles", "particles/make"),
    ] {
        let s = crate::shell::screen_state(screen).expect(screen);
        let Some(mut a) = App::new(s) else { return };
        for _ in 0..6 {
            let s = &mut a.s;
            a.ui.pass(&mut a.r, w, h, |f| {
                build(f, s, w, h);
            });
        }
        for name in [card, button] {
            let r =
                a.ui.rect_of(name)
                    .unwrap_or_else(|| panic!("{screen}: no {name}"));
            assert!(
                r.x >= 0.0 && r.y >= 0.0 && r.right() <= w && r.bottom() <= h,
                "{screen}: {name} {r:?} leaves the window"
            );
        }
    }
}
