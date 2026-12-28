//! The accessibility check (S14-T16): every screen built with no GPU (so it runs on CI as
//! well), and every widget that can be used must say what it is. A widget with no name
//! fails it: name it with `Frame::describe`, or draw its label beside it.

use krayumi_gpu::NoAtlas;
use krayumi_ui::a11y::Role;
use krayumi_ui::ui::{Rect, Ui, keep_names, name_of};

use crate::shell::build;
use crate::state::{Action, State, Workspace};

const W: f32 = 1440.0;
const H: f32 = 900.0;

struct Shot {
    ui: Ui,
    s: State,
}

impl Shot {
    fn new(s: State) -> Shot {
        keep_names(true);
        let mut ui = Ui::new(1.0);
        ui.a11y_wanted = true;
        ui.text.wait_for_fonts();
        ui.tooltips = false;
        let mut sh = Shot { ui, s };
        sh.pass();
        sh
    }

    fn pass(&mut self) {
        let s = &mut self.s;
        let mut atlas = NoAtlas;
        self.ui.pass(&mut atlas, W, H, |f| {
            build(f, s, W, H);
        });
        // (what the shell asked for stays asked: these are windows, not the engine)
        self.s.actions.retain(|a| !matches!(a, Action::Other(_)));
    }

    fn click(&mut self, (x, y): (f32, f32)) {
        self.ui.pointer_moved(x, y);
        self.ui.pointer_button(true);
        self.pass();
        self.ui.pointer_button(false);
        self.pass();
    }

    /// The widgets used here with no name: "<screen>: <widget's id name> (<role>)".
    fn unnamed(&self, screen: &str) -> Vec<String> {
        self.ui
            .nodes()
            .iter()
            // (no name, or one with no letter or digit: "+", "▶")
            .filter(|n| n.role.interactive() && !n.name.chars().any(char::is_alphanumeric))
            .filter(|n| n.rect.w > 0.0 && n.rect.h > 0.0)
            .map(|n| {
                format!(
                    "{screen}: {} ({:?}) at {:.0},{:.0}",
                    name_of(n.id).unwrap_or_else(|| format!("#{}", n.id)),
                    n.role,
                    n.rect.x,
                    n.rect.y
                )
            })
            .collect()
    }
}

fn demo(ws: Workspace) -> State {
    let mut s = State::demo();
    s.workspace = ws;
    s
}

/// Every screen to check: (name, its state set up).
fn screens() -> Vec<(String, State)> {
    let mut out: Vec<(String, State)> = Vec::new();
    out.push((
        "home".into(),
        State::start(crate::settings::Settings::default()),
    ));
    for ws in Workspace::ALL {
        out.push((format!("{ws:?}"), demo(ws)));
    }
    type Setup = fn(&mut State);
    let windows: Vec<(&str, Setup)> = vec![
        ("new project", |s| {
            s.dialogs.new_project.show(&s.settings.clone());
            s.dialogs.new_project.custom = true;
        }),
        ("live collaboration: host", |s| {
            s.home.shown = true;
            crate::shell::together_start::show(s);
            s.together.start.step = crate::shell::together_start::Step::Host;
            s.together.start.canvas = usize::MAX;
        }),
        ("live collaboration: join", |s| {
            s.home.shown = true;
            crate::shell::together_start::show(s);
            s.together.start.step = crate::shell::together_start::Step::Join;
        }),
        ("live collaboration: games", |s| {
            s.home.shown = true;
            crate::shell::together_start::show(s);
            s.together.start.step = crate::shell::together_start::Step::Game;
        }),
        ("game: lobby", |s| {
            crate::shell::games_ui::pretend(s, "lobby")
        }),
        ("game: sketch-guess", |s| {
            crate::shell::games_ui::pretend(s, "sketch-guess")
        }),
        ("game: sketch-pick", |s| {
            crate::shell::games_ui::pretend(s, "sketch-pick")
        }),
        ("game: sketch-over", |s| {
            crate::shell::games_ui::pretend(s, "sketch-over")
        }),
        ("game: battle-vote", |s| {
            crate::shell::games_ui::pretend(s, "battle-vote")
        }),
        ("game: telephone-reveal", |s| {
            crate::shell::games_ui::pretend(s, "telephone-reveal")
        }),
        ("game: telephone-over", |s| {
            crate::shell::games_ui::pretend(s, "telephone-over")
        }),
        ("game: memory-shown", |s| {
            crate::shell::games_ui::pretend(s, "memory-shown")
        }),
        ("game: memory-bet", |s| {
            crate::shell::games_ui::pretend(s, "memory-bet")
        }),
        ("game: spy-vote", |s| {
            crate::shell::games_ui::pretend(s, "spy-vote")
        }),
        ("game: spy-over", |s| {
            crate::shell::games_ui::pretend(s, "spy-over")
        }),
        ("game: teams-guess", |s| {
            crate::shell::games_ui::pretend(s, "teams-guess")
        }),
        ("game: teams-over", |s| {
            crate::shell::games_ui::pretend(s, "teams-over")
        }),
        ("game: battle-blind", |s| {
            crate::shell::games_ui::pretend(s, "battle-blind")
        }),
        ("game: copycat-draw", |s| {
            crate::shell::games_ui::pretend(s, "copycat-draw")
        }),
        ("game: copycat-shown", |s| {
            crate::shell::games_ui::pretend(s, "copycat-shown")
        }),
        ("game: mashup-draw", |s| {
            crate::shell::games_ui::pretend(s, "mashup-draw")
        }),
        ("game: mashup-reveal", |s| {
            crate::shell::games_ui::pretend(s, "mashup-reveal")
        }),
        ("game: mashup-over", |s| {
            crate::shell::games_ui::pretend(s, "mashup-over")
        }),
        ("game: flipbook-draw", |s| {
            crate::shell::games_ui::pretend(s, "flipbook-draw")
        }),
        ("game: flipbook-reveal", |s| {
            crate::shell::games_ui::pretend(s, "flipbook-reveal")
        }),
        ("game: flipbook-over", |s| {
            crate::shell::games_ui::pretend(s, "flipbook-over")
        }),
        ("game: guide-say", |s| {
            crate::shell::games_ui::pretend(s, "guide-say")
        }),
        ("game: guide-shown", |s| {
            crate::shell::games_ui::pretend(s, "guide-shown")
        }),
        ("game: finish-vote", |s| {
            crate::shell::games_ui::pretend(s, "finish-vote")
        }),
        ("about", |s| s.dialogs.about.open = true),
        (
            "project settings",
            crate::shell::dialogs::open_project_settings,
        ),
        ("canvas size", |s| {
            let (a, b) = (s.view.doc_w, s.view.doc_h);
            s.dialogs.canvas.show(a, b, 300.0)
        }),
        ("workspaces", |s| s.dialogs.workspaces.open = true),
        ("layer style", |s| s.dialogs.style.show(1, "Layer 1")),
        ("screentone", |s| s.dialogs.style.show_tone(1, "Layer 1")),
        ("cut", crate::shell::scenes_ui::open_cut_settings),
        ("composer", crate::shell::compose_ui::open),
        ("brush creator", |s| {
            s.panel.picker.creator = Some(crate::shell::creator::Creator::new(Some("deevad-liner")))
        }),
        ("texture", |s| s.panel.picker.texture.open = true),
        ("export", |s| {
            s.export.open = true;
            s.export.videos = Some(Vec::new());
        }),
        ("adjust", |s| s.adjust = Some(Default::default())),
        ("frame delete", |s| s.strips.delete_ask = Some(1)),
        ("help", |s| s.help.open = true),
        ("3d model", |s| s.paint3d.open = true),
        ("navigator", |s| s.settings.navigator = true),
        ("mixer", |s| s.mixer.open = true),
        ("mannequin", |s| s.mannequin.open = true),
        ("mannequin hand", |s| {
            s.mannequin.open = true;
            s.mannequin.spec = crate::shell::engine::mannequin::Spec::of(
                crate::shell::engine::mannequin::rig::Figure::Hand,
            );
            s.mannequin.tab = 2;
        }),
    ];
    for (name, set) in windows {
        let mut s = demo(Workspace::Draw);
        set(&mut s);
        out.push((name.to_string(), s));
    }
    for i in 0..crate::shell::dialogs::SECTIONS.len() {
        let mut s = demo(Workspace::Draw);
        s.dialogs.settings.open = true;
        s.dialogs.settings.section = i;
        out.push((format!("settings {i}"), s));
    }
    // each panel tab of the Draw and Everything workspaces
    for ws in [Workspace::Draw, Workspace::Everything, Workspace::Colour] {
        for tab in 0..8 {
            let mut s = demo(ws);
            let w = s.workspace.index();
            s.panel_tab[w] = tab;
            out.push((format!("{ws:?} tab {tab}"), s));
        }
    }
    out
}

#[test]
fn every_widget_says_what_it_is() {
    let mut out = Vec::new();
    for (name, s) in screens() {
        let mut sh = Shot::new(s);
        sh.pass();
        out.extend(sh.unnamed(&name));
        // the header's menus
        if name == "Draw" {
            let lay = sh.s.header.layout;
            let mid = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
            for (menu, at) in [("File", lay.file), ("View", lay.view)] {
                sh.click(mid(at));
                out.extend(sh.unnamed(&format!("{menu} menu")));
                sh.ui.pointer_moved(5.0, 5.0);
                sh.click((W - 5.0, H - 5.0));
            }
        }
    }
    out.sort();
    out.dedup();
    assert!(
        out.is_empty(),
        "{} widgets have no name (name them with Frame::describe, or label them):\n{}",
        out.len(),
        out.join("\n")
    );
}

#[test]
fn behind_a_window_nothing_is_reached_and_greyed_buttons_say_so() {
    let mut s = demo(Workspace::Draw);
    s.dialogs.about.open = true;
    let mut sh = Shot::new(s);
    sh.pass();
    let export = sh
        .ui
        .nodes()
        .iter()
        .find(|n| n.name == "Export" && n.rect.y < 60.0)
        .cloned()
        .expect("the header's Export");
    assert!(export.blocked && !export.focusable, "{export:?}");
    // Enter on it does nothing while the window's up
    sh.ui.request(export.id, krayumi_ui::a11y::Request::Click);
    sh.pass();
    assert!(
        !sh.s
            .actions
            .iter()
            .any(|a| matches!(a, Action::File(n) if n == "Export…"))
    );
    // Redo with nothing to redo: greyed, and said to be
    let sh = Shot::new(demo(Workspace::Draw));
    let redo = sh
        .ui
        .nodes()
        .iter()
        .find(|n| n.name == "Redo")
        .cloned()
        .expect("Redo");
    assert!(redo.disabled, "{redo:?}");
}

#[test]
fn the_keyboard_reaches_the_header_and_a_press_works() {
    let mut sh = Shot::new(demo(Workspace::Draw));
    let order: Vec<_> = sh
        .ui
        .nodes()
        .iter()
        .filter(|n| n.focusable && !n.disabled && n.rect.w > 0.0)
        .map(|n| n.id)
        .collect();
    assert!(
        order.len() > 30,
        "most of the window can be reached: {}",
        order.len()
    );
    // Tab round to Export, Enter opens it
    let export = sh
        .ui
        .nodes()
        .iter()
        .find(|n| n.role == Role::Button && n.name == "Export")
        .map(|n| n.id)
        .expect("the Export button");
    let mut steps = 0;
    while sh.ui.keyboard_focus() != Some(export) && steps < order.len() + 2 {
        sh.ui.key(krayumi_ui::ui::Key {
            name: "Tab".into(),
            text: None,
            ctrl: false,
            shift: false,
            alt: false,
        });
        sh.pass();
        steps += 1;
    }
    assert_eq!(
        sh.ui.keyboard_focus(),
        Some(export),
        "reached in {steps} Tabs"
    );
    sh.ui.key(krayumi_ui::ui::Key {
        name: "Return".into(),
        text: None,
        ctrl: false,
        shift: false,
        alt: false,
    });
    sh.pass();
    assert!(
        sh.s.actions
            .iter()
            .any(|a| matches!(a, Action::File(n) if n == "Export…")),
        "{:?}",
        sh.s.actions
    );
}

/// The whole window's tree on the system's accessibility bus (AT-SPI), with no window: run
/// with accessibility on (`busctl --user set-property org.a11y.Bus /org/a11y/bus
/// org.a11y.Status IsEnabled b true`), and look with any AT-SPI tool while it waits.
#[test]
#[ignore = "needs the session's accessibility bus: KRAYUMI_A11Y_PROBE=<seconds>"]
fn the_tree_goes_on_the_accessibility_bus() {
    let secs: u64 = std::env::var("KRAYUMI_A11Y_PROBE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let mut sh = Shot::new(demo(Workspace::Draw));
    let mut a = crate::a11y::A11y::new();
    a.resized(W as f64, H as f64);
    a.focused(true);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let mut sent = false;
    while std::time::Instant::now() < until {
        for (node, q) in a.requests() {
            eprintln!("asked: {node} {q:?}");
            sh.ui.request(node, q);
        }
        sh.pass();
        if a.listening() {
            a.update(&sh.ui, "Krayumi probe", 1.0);
            if !sent {
                eprintln!("tree sent: {} nodes", sh.ui.nodes().len());
                sent = true;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(sent, "nothing asked for the tree (is accessibility on?)");
}
