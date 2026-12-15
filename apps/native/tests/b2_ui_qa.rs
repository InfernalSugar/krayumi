//! QA for Phase 7 batch 2 through the interface: the start page, the New project window,
//! Settings, Project settings, About, the File and View menus and the shortcuts, clicked and
//! typed with simulated input (`shell::build` with a `Ui`, no window), from what each
//! shows: nothing hard-codes where a widget is. Each check clicks across a window every few
//! pixels from a clean state and records what each click did.
//!
//! They need a GPU (the interface is drawn), so they're `#[ignore]`d:
//!
//! ```sh
//! env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b2_ui_qa -- --include-ignored --test-threads 1
//! ```
//!
//! The app's folders point into a temp folder (`KRAYUMI_HOME`, and `HOME` / `XDG_*`).
//! `PP_QA_OUT` keeps what each sweep found (`b2-ui-*.json`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use krayumi_gpu::{Error, Gpu, Renderer2d};
use krayumi_native::settings::Settings;
use krayumi_native::shell::{self, engine::files, header, home};
use krayumi_native::state::{Action, State};
use krayumi_ui::ui::{Key, Rect, Ui};

const W: f32 = 1440.0;
const H: f32 = 900.0;

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("pp-b2-ui-qa-{}", std::process::id()))
        });
    let _ = std::fs::create_dir_all(&d);
    d
}

fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = out_dir();
        // (--test-threads 1: nothing else reads the environment meanwhile)
        unsafe {
            std::env::set_var("KRAYUMI_HOME", d.join("home"));
            std::env::set_var("HOME", d.join("decoy/home"));
            std::env::set_var("XDG_CONFIG_HOME", d.join("decoy/config"));
            std::env::set_var("XDG_STATE_HOME", d.join("decoy/state"));
            std::env::set_var("XDG_DATA_HOME", d.join("decoy/data"));
            std::env::set_var("KRAYUMI_NO_SYSTEM_WINDOWS", "1");
            std::env::set_var("KRAYUMI_NO_SOUND", "1");
            std::env::set_var("KRAYUMI_RELAY", "off");
            std::env::set_var("KRAYUMI_DIALOG_ANSWER", "");
        }
    });
}

fn save_json(name: &str, v: &serde_json::Value) {
    let _ = std::fs::write(
        out_dir().join(name),
        serde_json::to_string_pretty(v).unwrap_or_default(),
    );
}

struct Harness {
    r: Renderer2d,
    ui: Ui,
    s: State,
    _gpu: Gpu,
}

impl Harness {
    fn new(s: State) -> Option<Harness> {
        init();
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
        let mut h = Harness {
            r,
            ui,
            s,
            _gpu: gpu,
        };
        h.pass();
        h.pass();
        Some(h)
    }

    fn pass(&mut self) -> bool {
        let s = &mut self.s;
        self.ui
            .pass(&mut self.r, W, H, |f| {
                shell::build(f, s, W, H);
            })
            .is_some()
    }

    fn passes(&mut self) {
        self.pass();
        self.pass();
    }

    fn click(&mut self, x: f32, y: f32) {
        self.ui.pointer_moved(x, y);
        self.passes();
        self.ui.pointer_button(true);
        self.passes();
        self.ui.pointer_button(false);
        self.passes();
    }

    fn key(&mut self, name: &str, text: Option<&str>, ctrl: bool, shift: bool) {
        self.ui.key(Key {
            name: name.into(),
            text: text.map(String::from),
            ctrl,
            shift,
            alt: false,
        });
        self.passes();
    }

    fn type_text(&mut self, t: &str) {
        for c in t.chars() {
            let n = c.to_string();
            self.key(&n, Some(&n), false, false);
        }
    }

    fn escape(&mut self) {
        self.key("Escape", None, false, false);
        self.s.actions.clear();
    }

    /// What changed between two states (only what these windows change).
    fn effects(before: &State, after: &State, ui: &Ui) -> BTreeSet<String> {
        let mut e = BTreeSet::new();
        for a in &after.actions {
            e.insert(format!("action:{a:?}"));
        }
        let d = |b: bool, a: bool, name: &str, e: &mut BTreeSet<String>| {
            if a != b {
                e.insert(format!("{name}:{a}"));
            }
        };
        d(before.home.shown, after.home.shown, "home", &mut e);
        d(
            before.dialogs.new_project.open,
            after.dialogs.new_project.open,
            "new",
            &mut e,
        );
        d(
            before.dialogs.new_project.custom,
            after.dialogs.new_project.custom,
            "custom",
            &mut e,
        );
        d(
            before.dialogs.settings.open,
            after.dialogs.settings.open,
            "settings",
            &mut e,
        );
        d(
            before.dialogs.about.open,
            after.dialogs.about.open,
            "about",
            &mut e,
        );
        d(
            before.dialogs.about.licences,
            after.dialogs.about.licences,
            "licences",
            &mut e,
        );
        d(
            before.dialogs.project.open,
            after.dialogs.project.open,
            "project",
            &mut e,
        );
        d(
            before.project.versions_open,
            after.project.versions_open,
            "versions",
            &mut e,
        );
        if before.dialogs.settings.section != after.dialogs.settings.section {
            e.insert(format!("section:{}", after.dialogs.settings.section));
        }
        if before.settings != after.settings {
            let b = serde_json::to_value(&before.settings).unwrap();
            let a = serde_json::to_value(&after.settings).unwrap();
            for (k, v) in a.as_object().unwrap() {
                if b[k] != *v {
                    e.insert(format!("setting:{k}"));
                }
            }
        }
        if before.fps != after.fps {
            e.insert(format!("fps:{}", after.fps));
        }
        if before.panel.commenting != after.panel.commenting {
            e.insert(format!("commenting:{}", after.panel.commenting));
        }
        if before.notes_ui.open != after.notes_ui.open {
            e.insert(format!("notes:{}", after.notes_ui.open));
        }
        if before.board.open != after.board.open {
            e.insert(format!("board:{}", after.board.open));
        }
        if before.split.is_some() != after.split.is_some() {
            e.insert(format!("split:{}", after.split.is_some()));
        }
        if before.onion != after.onion {
            e.insert(format!("onion:{}", after.onion));
        }
        if before.header.view_item != after.header.view_item {
            e.insert(format!("view:{:?}", after.header.view_item));
        }
        let (bv, av) = (format!("{:?}", before.view), format!("{:?}", after.view));
        if bv != av {
            e.insert(format!("viewstate:{av}"));
        }
        if ui.typing() {
            e.insert("typing".into());
        }
        if ui.overlay_open() {
            e.insert("overlay".into());
        }
        e
    }

    /// Clicks across `r` every `step` px from `start` each time: effect → where it was seen.
    fn sweep(&mut self, start: &State, r: Rect, step: f32) -> BTreeMap<String, (f32, f32)> {
        let mut found: BTreeMap<String, (f32, f32)> = BTreeMap::new();
        let mut y = r.y + step / 2.0;
        while y < r.bottom() {
            let mut x = r.x + step / 2.0;
            while x < r.right() {
                self.s = start.clone();
                self.ui.pointer_moved(2.0, 2.0);
                self.passes();
                let before = self.s.clone();
                self.click(x, y);
                for e in Self::effects(&before, &self.s, &self.ui) {
                    found.entry(e).or_insert((x, y));
                }
                self.escape();
                self.s = start.clone();
                x += step;
            }
            y += step;
        }
        self.s = start.clone();
        self.passes();
        found
    }
}

fn win() -> Rect {
    Rect::new(0.0, 0.0, W, H)
}

/// A home with recent projects and recovery copies (real files: copies of a project the
/// app writes is too slow here; the start page reads only their manifests and thumbnails,
/// so an unreadable one shows as such).
fn home_with_lists() -> (Vec<PathBuf>, Vec<PathBuf>) {
    init();
    let home = out_dir().join("home");
    let _ = std::fs::remove_dir_all(&home);
    let pdir = out_dir().join("projects");
    std::fs::create_dir_all(&pdir).unwrap();
    let mut recent = Vec::new();
    for i in 0..3 {
        let p = pdir.join(format!("recent-{i}.ppstudio"));
        std::fs::write(&p, b"not a real project").unwrap();
        files::recent::add(&p);
        recent.push(p);
    }
    let rdir = home.join("state").join("recovery");
    std::fs::create_dir_all(&rdir).unwrap();
    let mut rec = Vec::new();
    for i in 0..2 {
        let p = rdir.join(format!("Untitled-new{i:016x}.ppstudio"));
        std::fs::write(&p, b"x").unwrap();
        std::fs::write(p.with_extension("path"), b"").unwrap();
        rec.push(p);
    }
    (recent, rec)
}

/// The start page: each template makes its project; Custom, Open, Settings; each recent
/// project and each recovery copy (Recover, Discard) is reachable.
#[test]
#[ignore = "QA: needs a GPU (see the top of this file)"]
fn start_page_does_what_it_shows() {
    let (recent, rec) = home_with_lists();
    let mut s = State::start(Settings::default());
    s.home.wait();
    assert_eq!(s.home.data.as_ref().unwrap().recent.len(), 3);
    assert_eq!(s.home.data.as_ref().unwrap().recovery.len(), 2);
    let Some(mut h) = Harness::new(s.clone()) else {
        return;
    };
    let found = h.sweep(&s, win(), 10.0);
    save_json(
        "b2-ui-home.json",
        &serde_json::to_value(found.keys().collect::<Vec<_>>()).unwrap(),
    );
    let mut missing = Vec::new();
    for t in home::TEMPLATES {
        let want = format!("action:{:?}", t.action());
        if !found.contains_key(&want) {
            missing.push(want);
        }
    }
    for p in &rec {
        for a in [files::RECOVER_OPEN_PATH, files::RECOVER_DISCARD_PATH] {
            let want = format!("action:{:?}", Action::File(format!("{a}{}", p.display())));
            if !found.contains_key(&want) {
                missing.push(want);
            }
        }
    }
    for p in &recent {
        let shown = found.keys().any(|k| k.contains(&*p.to_string_lossy()));
        if !shown {
            missing.push(format!("recent {}", p.display()));
        }
    }
    let any = |k: &str| found.keys().any(|f| f.contains(k));
    for k in ["Open…", "settings:true"] {
        if !any(k) {
            missing.push(k.into());
        }
    }
    if !(any("custom:true") || any("new:true")) {
        missing.push("Custom".into());
    }
    assert!(
        missing.is_empty(),
        "not reachable: {missing:#?}\nfound: {found:#?}"
    );
}

/// The New project window: each template, and Custom with typed sizes, ask for that
/// project; a size out of range asks for nothing.
#[test]
#[ignore = "QA: needs a GPU (see the top of this file)"]
fn new_window_makes_each_size() {
    init();
    let mut s = State::demo();
    s.dialogs.new_project.show(&Settings::default());
    let Some(mut h) = Harness::new(s.clone()) else {
        return;
    };
    let found = h.sweep(&s, win(), 10.0);
    save_json(
        "b2-ui-new.json",
        &serde_json::to_value(found.keys().collect::<Vec<_>>()).unwrap(),
    );
    for t in home::TEMPLATES {
        let want = format!("action:{:?}", t.action());
        assert!(
            found.contains_key(&want),
            "{want} not reachable: {found:#?}"
        );
    }
    // Custom: its fields, typed in
    let mut c = s.clone();
    c.dialogs.new_project.custom = true;
    let fields = h.sweep(&c, win(), 8.0);
    // each field found by typing into it: which of width, height, frame rate changes
    let typing: Vec<(f32, f32)> = {
        let mut pts: [Option<(f32, f32)>; 3] = [None; 3];
        let mut y = 4.0;
        while y < H && pts.iter().any(Option::is_none) {
            let mut x = 4.0;
            while x < W {
                h.s = c.clone();
                h.passes();
                h.click(x, y);
                if h.ui.typing() {
                    h.type_text("9");
                    let np = &h.s.dialogs.new_project;
                    let cp = &c.dialogs.new_project;
                    for (k, (a, b)) in [
                        (&np.width, &cp.width),
                        (&np.height, &cp.height),
                        (&np.fps, &cp.fps),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if a != b && pts[k].is_none() {
                            pts[k] = Some((x, y));
                        }
                    }
                }
                h.escape();
                x += 16.0;
            }
            y += 16.0;
        }
        pts.into_iter().flatten().collect()
    };
    assert!(
        typing.len() >= 3,
        "Custom shows width, height and frame rate fields: {typing:?} ({fields:#?})"
    );
    let mut res = BTreeMap::new();
    for (vals, ok) in [
        (["1234", "567", "30"], true),
        (["64", "8192", "1"], true),
        (["63", "100", "24"], false),
        (["100", "100", "61"], false),
        (["abc", "100", "24"], false),
    ] {
        h.s = c.clone();
        h.passes();
        for (p, v) in typing.iter().take(3).zip(vals) {
            h.click(p.0, p.1);
            for _ in 0..8 {
                h.key("BackSpace", None, false, false);
            }
            h.type_text(v);
        }
        h.key("Return", None, false, false);
        let mut asked: Vec<String> = h.s.actions.iter().map(|a| format!("{a:?}")).collect();
        if asked.is_empty() {
            // (Enter in a field may not create: click across for the Create button)
            let typed = h.s.clone();
            let f = h.sweep(&typed, win(), 10.0);
            asked = f
                .keys()
                .filter(|k| k.contains(files::NEW_SIZED))
                .cloned()
                .collect();
        }
        let want = format!(
            "{:?}",
            home::new_action(
                vals[0].parse().unwrap_or(0),
                vals[1].parse().unwrap_or(0),
                vals[2].parse().unwrap_or(0)
            )
        );
        res.insert(format!("{vals:?}"), asked.clone());
        if ok {
            assert!(
                asked.iter().any(|a| a.contains(&want[12..want.len() - 2])),
                "{vals:?}: {asked:?}, wanted {want}"
            );
        } else {
            assert!(
                !asked.iter().any(|a| a.contains(files::NEW_SIZED)),
                "{vals:?} is out of range but asked {asked:?}"
            );
        }
        h.escape();
    }
    save_json("b2-ui-new-custom.json", &serde_json::to_value(res).unwrap());
}

/// Settings: every section's controls change a setting; together they reach every setting.
#[test]
#[ignore = "QA: needs a GPU (see the top of this file)"]
fn settings_window_reaches_every_setting() {
    init();
    let mut s = State::demo();
    s.dialogs.settings.open = true;
    let Some(mut h) = Harness::new(s.clone()) else {
        return;
    };
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut per = serde_json::Map::new();
    for section in 0..shell::dialogs::SECTIONS.len() {
        let mut st = s.clone();
        st.dialogs.settings.section = section;
        let found = h.sweep(&st, win(), 8.0);
        let set: Vec<String> = found
            .keys()
            .filter_map(|k| k.strip_prefix("setting:").map(String::from))
            .collect();
        per.insert(
            shell::dialogs::SECTIONS[section].into(),
            serde_json::to_value(found.keys().collect::<Vec<_>>()).unwrap(),
        );
        reached.extend(set);
        // the sections are reachable from each other
        assert!(
            found.keys().any(|k| k.starts_with("section:")),
            "section {section}: no way to the others"
        );
    }
    save_json("b2-ui-settings.json", &serde_json::Value::Object(per));
    let all: BTreeSet<String> = serde_json::to_value(Settings::default())
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    // (typed in: the share name, the new-project size; the brush picker keeps the
    // favourites, the recent brushes and each brush's own size)
    let typed: BTreeSet<String> = [
        "shareName",
        "newWidth",
        "newHeight",
        "newFps",
        "favouriteBrushes",
        "recentBrushes",
        "brushSizes",
    ]
    .map(String::from)
    .into();
    let missing: Vec<_> = all
        .difference(&reached)
        .filter(|k| !typed.contains(*k))
        .collect();
    assert!(
        missing.is_empty(),
        "no control changes {missing:?}; reached {reached:?}"
    );
}

/// Project settings: a frame rate picked changes the project's.
#[test]
#[ignore = "QA: needs a GPU (see the top of this file)"]
fn project_settings_changes_the_frame_rate() {
    init();
    let mut s = State::demo();
    s.fps = 24;
    shell::dialogs::open_project_settings(&mut s);
    let Some(mut h) = Harness::new(s.clone()) else {
        return;
    };
    let found = h.sweep(&s, win(), 8.0);
    let rates: BTreeSet<&str> = found
        .keys()
        .filter_map(|k| k.strip_prefix("fps:"))
        .collect();
    save_json(
        "b2-ui-project.json",
        &serde_json::to_value(found.keys().collect::<Vec<_>>()).unwrap(),
    );
    for r in ["8", "12", "15", "25", "30"] {
        assert!(rates.contains(r), "rate {r} not offered: {rates:?}");
    }
    assert!(found.keys().any(|k| k == "typing"), "Or any rate: a field");
}

/// About: its Licences button shows the notices; the window closes.
#[test]
#[ignore = "QA: needs a GPU (see the top of this file)"]
fn about_shows_the_licences() {
    init();
    let mut s = State::demo();
    s.dialogs.about.open = true;
    let Some(mut h) = Harness::new(s.clone()) else {
        return;
    };
    let found = h.sweep(&s, win(), 10.0);
    assert!(found.contains_key("licences:true"), "{found:#?}");
    assert!(found.contains_key("about:false"), "it closes: {found:#?}");
}

/// The File and View menus: every item does something (none dead); Versions… only with a
/// file.
#[test]
#[ignore = "QA: needs a GPU (see the top of this file)"]
fn menus_have_no_dead_items() {
    init();
    let s = State::demo();
    let Some(mut h) = Harness::new(s.clone()) else {
        return;
    };
    // the menus' buttons: header clicks that open an overlay
    let header_clicks = h.sweep(&s, Rect::new(0.0, 0.0, 700.0, 84.0), 6.0);
    let mut opened: Vec<(f32, f32)> = Vec::new();
    {
        let mut y = 3.0;
        while y < 84.0 {
            let mut x = 3.0;
            while x < 700.0 {
                h.s = s.clone();
                h.passes();
                h.click(x, y);
                if h.ui.overlay_open() && !opened.iter().any(|p| (p.0 - x).abs() < 50.0) {
                    opened.push((x, y));
                }
                h.escape();
                x += 6.0;
            }
            y += 6.0;
        }
    }
    assert!(
        opened.len() >= 2,
        "File and View: {opened:?} ({header_clicks:#?})"
    );
    let mut per = serde_json::Map::new();
    let mut all_effects: BTreeSet<String> = BTreeSet::new();
    for (mx, my) in &opened {
        // items under the opened menu
        let mut effects: BTreeSet<String> = BTreeSet::new();
        let mut y = my + 20.0;
        while y < H {
            let mut x = mx - 40.0;
            while x < mx + 300.0 {
                h.s = s.clone();
                h.passes();
                h.click(*mx, *my);
                let before = h.s.clone();
                h.click(x.max(1.0), y);
                for e in Harness::effects(&before, &h.s, &h.ui) {
                    if e != "overlay" {
                        effects.insert(e);
                    }
                }
                h.escape();
                x += 24.0;
            }
            y += 6.0;
        }
        per.insert(
            format!("{mx},{my}"),
            serde_json::to_value(&effects).unwrap(),
        );
        all_effects.extend(effects);
    }
    save_json("b2-ui-menus.json", &serde_json::Value::Object(per));
    let mut dead = Vec::new();
    for (item, _) in header::FILE_ITEMS.iter().chain(header::VIEW_ITEMS) {
        if item.is_empty() || *item == files::VERSIONS {
            continue;
        }
        let hit = all_effects.iter().any(|e| e.contains(item))
            || match *item {
                header::NEW_DIALOG => all_effects.contains("new:true"),
                header::SETTINGS => all_effects.contains("settings:true"),
                header::ABOUT => all_effects.contains("about:true"),
                header::PROJECT_SETTINGS => all_effects.contains("project:true"),
                header::START_PAGE => all_effects.contains("home:true"),
                "Onion skin" => all_effects.iter().any(|e| e.starts_with("onion:")),
                "Navigator" => all_effects.iter().any(|e| e.contains("navigator")),
                "New view" => all_effects.iter().any(|e| e.starts_with("split:")),
                "Moodboard" => all_effects.iter().any(|e| e.starts_with("board:")),
                "Notes…" => all_effects.iter().any(|e| e.starts_with("notes:")),
                "Note pins" => all_effects.iter().any(|e| e.contains("notePins")),
                "Add a note" => all_effects.iter().any(|e| e.starts_with("commenting:")),
                _ => false,
            };
        if !hit {
            dead.push(*item);
        }
    }
    // the view's items move the view (each to a view of its own; Fit and Reset may land
    // on the view the window starts with, so at least five distinct)
    let views = all_effects
        .iter()
        .filter(|e| e.starts_with("viewstate:"))
        .count();
    let view_items = [
        "Zoom in",
        "Zoom out",
        "Fit to window",
        "Actual size",
        "Rotate view",
        "Flip view",
        "Reset view",
    ];
    if views >= 5 {
        dead.retain(|d| !view_items.contains(d));
    }
    assert!(
        dead.is_empty(),
        "dead items: {dead:?} ({views} view changes); seen {all_effects:#?}"
    );
    assert!(
        !all_effects.iter().any(|e| e.contains(files::VERSIONS)),
        "Versions… shows for a project with no file"
    );
}

/// The shortcuts the menus show: Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S, Ctrl+I, Ctrl+E,
/// Ctrl+, , Ctrl+Q, F11; the view's = − 0 1 H O.
#[test]
#[ignore = "QA: needs a GPU (see the top of this file)"]
fn shortcuts_do_what_the_menus_say() {
    init();
    let s = State::demo();
    let Some(mut h) = Harness::new(s.clone()) else {
        return;
    };
    let mut res = BTreeMap::new();
    let mut dead = Vec::new();
    for (key, text, ctrl, shift, want) in [
        ("n", Some("n"), true, false, "new:true"),
        ("o", Some("o"), true, false, "Open…"),
        ("s", Some("s"), true, false, "\"Save\""),
        ("S", Some("S"), true, true, "Save as…"),
        ("i", Some("i"), true, false, "Import…"),
        ("e", Some("e"), true, false, "Export"),
        ("comma", Some(","), true, false, "settings:true"),
        ("q", Some("q"), true, false, "Quit"),
        ("F11", None, false, false, "Full screen"),
        ("o", Some("o"), false, false, "onion:"),
    ] {
        h.s = s.clone();
        h.ui.pointer_moved(560.0, 330.0);
        h.passes();
        let before = h.s.clone();
        h.key(key, text, ctrl, shift);
        let e = Harness::effects(&before, &h.s, &h.ui);
        let ok = e.iter().any(|x| x.contains(want));
        res.insert(format!("{key} ctrl={ctrl} shift={shift}"), e.clone());
        if !ok {
            dead.push(format!("{key} (ctrl {ctrl}, shift {shift}): {e:?}"));
        }
        h.escape();
    }
    // the view's keys move the view
    for key in ["equal", "minus", "1", "0", "h"] {
        h.s = s.clone();
        h.ui.pointer_moved(560.0, 330.0);
        h.passes();
        let v = format!("{:?}", h.s.view);
        let t = key.len() == 1 && key != "h";
        h.key(key, t.then_some(key).or(Some(key)), false, false);
        let after = format!("{:?}", h.s.view);
        res.insert(key.into(), [format!("view changed: {}", v != after)].into());
        if v == after && key != "0" {
            dead.push(format!("{key}: the view didn't change"));
        }
        h.escape();
    }
    save_json("b2-ui-keys.json", &serde_json::to_value(&res).unwrap());
    assert!(dead.is_empty(), "{dead:#?}");
}
