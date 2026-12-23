//! Every control is wired (12-23): each screen opened, each control on it (and on what it
//! opens) pressed as a person would, on a fresh copy of that screen, and something must have
//! changed: what shows, what's kept, an action the engine took, a dialog or a page asked for.
//!
//! A control that did nothing on one screen is tried again wherever else it shows (Undo with
//! nothing to undo, the tab already open); one that never did anything fails the check, or
//! is in [`QUIET`] with the reason. No GPU, no window, no network: dialogs and the browser
//! are only counted (`dialog::ASKED`, `account_ui::BROWSED`), files go to the checks' own
//! folder, the microphone is a made-up one.

use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
use std::time::Instant;

use krayumi_gpu::Quad;
use krayumi_ui::a11y::{Node, Role};
use krayumi_ui::text::Text;
use krayumi_ui::ui::{Id, Rect, Ui, keep_names, name_of};

use crate::shell::build;
use crate::shell::engine::Engine;
use crate::state::{Action, State, Workspace};

const W: f32 = 1440.0;
const H: f32 = 900.0;

/// The atlas's stand-in: counts the pictures (and letters) put in it, so a picture drawn
/// anew counts as something shown.
#[derive(Default)]
struct Puts(usize);

impl krayumi_gpu::Atlas for Puts {
    fn atlas_put(&mut self, _: u32, _: u32, _: u32, _: u32, _: &[u8]) {
        self.0 += 1;
    }
}

struct App {
    puts: Puts,
    ui: Ui,
    s: State,
    e: Engine,
    acts: Vec<(Action, bool)>,
}

/// What shows and what's kept, to compare.
struct Snap {
    quads: Vec<Quad>,
    nodes: Vec<Node>,
    state: String,
    focus: Option<Id>,
    open: bool,
    /// dialogs and web pages asked for
    asked: usize,
    puts: usize,
}

impl Snap {
    /// Whether anything changed since `b` (`moving`: the picture changes by itself).
    fn differs(&self, b: &Snap, moving: bool) -> bool {
        let words = |s: &Snap| -> Vec<_> {
            s.nodes
                .iter()
                .map(|n| (n.id, n.name.clone(), n.value.clone(), n.toggled, n.selected))
                .collect()
        };
        (!moving && (self.quads != b.quads || self.puts != b.puts))
            || self.state != b.state
            || (self.focus, self.open, self.asked) != (b.focus, b.open, b.asked)
            || words(self) != words(b)
    }
}

type Make = Box<dyn Fn() -> State + Send + Sync>;

impl App {
    fn open(make: &Make, text: &mut Option<Text>) -> App {
        let mut ui = Ui::new(1.0);
        if let Some(t) = text.take() {
            ui.text = t;
        } else {
            ui.text.wait_for_fonts();
        }
        ui.a11y_wanted = true;
        ui.tooltips = false;
        ui.smooth_scroll = false;
        ui.reduce_motion = true;
        let mut s = make();
        s.settings.interface = crate::settings::CORNERS.into();
        s.settings.reduce_motion = true;
        s.splash.on = false;
        s.view.doc_w = 480;
        s.view.doc_h = 270;
        let mut e = Engine::new(480, 270);
        e.together.offline = true;
        e.recorder = Some(krayumi_sound::record::Recorder::fake());
        e.tick(&mut s, Instant::now());
        s.home.wait();
        let mut a = App {
            ui,
            s,
            e,
            acts: Vec::new(),
            puts: Puts::default(),
        };
        a.settle();
        // (the engine's first action sets some things up: one nothing knows, so that what a
        // control's changes is its own)
        a.s.actions.push(Action::Other("wired: nothing".into()));
        a.settle();
        a
    }

    /// Passes until nothing moves (a card measures itself, then takes its size).
    fn settle(&mut self) {
        let places = |ui: &Ui| -> Vec<_> { ui.nodes().iter().map(|n| (n.id, n.rect)).collect() };
        let mut last = places(&self.ui);
        for _ in 0..5 {
            let n = self.acts.len();
            self.pass();
            let now = places(&self.ui);
            // (an action's effect shows in the pass after it)
            if now == last && self.acts.len() == n {
                break;
            }
            last = now;
        }
    }

    fn pass(&mut self) {
        let s = &mut self.s;
        self.ui.pass(&mut self.puts, W, H, |f| {
            build(f, s, W, H);
        });
        for a in std::mem::take(&mut self.s.actions) {
            // (the phone helper would listen on the network)
            let done = a == Action::Other(crate::shell::phone_ui::OPEN.into())
                || self.e.apply(&mut self.s, &a);
            self.acts.push((a, done));
        }
        self.e.tick(&mut self.s, Instant::now());
        self.s.home.wait();
    }

    fn snap(&mut self) -> Snap {
        let did = std::mem::take(&mut self.s.did);
        let clock = std::mem::take(&mut self.s.xp.clock);
        // (moments in time left out: they go on by themselves)
        let mut state = String::new();
        for (i, part) in format!("{:?}", self.s).split("Instant { ").enumerate() {
            state.push_str(if i == 0 {
                part
            } else {
                part.split_once('}').map_or("", |x| x.1)
            });
        }
        // (the layers' little pictures come in one a pass)
        let mut from = 0;
        while let Some(i) = state[from..].find("thumbs: {") {
            let i = from + i;
            if let Some(k) = state[i..].find('}') {
                state.replace_range(i + 8..i + k, "");
            }
            from = i + 8;
        }
        self.s.did = did;
        self.s.xp.clock = clock;
        Snap {
            quads: self.ui.shown().to_vec(),
            nodes: self.ui.nodes().to_vec(),
            state,
            focus: self.ui.focused(),
            open: self.ui.overlay_open(),
            asked: crate::shell::account_ui::BROWSED.with(|b| b.get())
                + crate::shell::dialog::ASKED.with(|b| b.get()),
            puts: self.puts.0,
        }
    }

    /// The pointer over `n`, and what that shows.
    fn point(&mut self, n: &Node) {
        let (x, y) = self.spot(n);
        self.ui.pointer_moved(x, y);
        self.settle();
    }

    /// The controls that can be pressed now.
    fn controls(&self) -> Vec<Node> {
        self.ui
            .nodes()
            .iter()
            .filter(|n| n.role.interactive() && n.role != Role::Canvas)
            .filter(|n| !n.disabled && !n.blocked && n.rect.w > 0.0 && n.rect.h > 0.0)
            .cloned()
            .collect()
    }

    /// Scrolls the list `n` is in until it shows (a list's bar is as tall as what shows).
    fn reveal(&mut self, n: &Node) -> Option<Node> {
        for _ in 0..12 {
            let mid = n_mid(self.find(n.id)?.rect);
            let bar = self
                .ui
                .nodes()
                .iter()
                .filter(|b| {
                    b.name == "Scroll" && b.id != n.id && b.rect.h > b.rect.w && b.rect.x >= mid.0
                })
                .min_by(|a, b| a.rect.x.total_cmp(&b.rect.x))
                .map(|b| b.rect);
            let Some(bar) = bar else { break };
            // (its own card's list, not another's: only what's out of its view)
            if mid.1 > bar.y + 4.0 && mid.1 < bar.bottom() - 4.0 {
                break;
            }
            self.ui.pointer_moved(bar.x - 40.0, bar.y + bar.h / 2.0);
            self.pass();
            self.ui.scrolled(mid.1 - (bar.y + bar.h / 2.0));
            self.settle();
            if n_mid(self.find(n.id)?.rect) == mid {
                break;
            }
        }
        self.find(n.id)
    }

    fn find(&self, id: Id) -> Option<Node> {
        self.controls().into_iter().find(|m| m.id == id)
    }

    /// Where `n` can be pressed: its middle, or a point no smaller control is over.
    fn spot(&self, n: &Node) -> (f32, f32) {
        let r = n.rect;
        let area = r.w * r.h;
        let over = |x: f32, y: f32| {
            self.ui
                .nodes()
                .iter()
                .any(|m| m.id != n.id && m.rect.w * m.rect.h < area && m.rect.contains(x, y))
        };
        for (kx, ky) in [
            (0.5, 0.5),
            (0.2, 0.5),
            (0.8, 0.5),
            (0.05, 0.5),
            (0.95, 0.5),
            (0.5, 0.1),
            (0.5, 0.9),
            (0.05, 0.05),
        ] {
            let (x, y) = (r.x + r.w * kx, r.y + r.h * ky);
            if x > 0.0 && y > 0.0 && x < W && y < H && !over(x, y) {
                return (x, y);
            }
        }
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    /// A stroke across the page.
    fn stroke(&mut self) {
        use crate::shell::engine::{Phase, Sample};
        let tool = std::mem::replace(&mut self.s.tool, crate::state::Tool::Brush);
        for i in 0..=20u32 {
            let phase = match i {
                0 => Phase::Down,
                20 => Phase::Up,
                _ => Phase::Move,
            };
            let smp = Sample {
                x: 100.0 + 10.0 * i as f32,
                y: 130.0 + 3.0 * (i % 7) as f32,
                pressure: 0.7,
                tilt: (0.0, 0.0),
                ms: i * 8,
            };
            self.e.pointer(&mut self.s, phase, smp);
        }
        self.s.tool = tool;
        self.pass();
    }

    /// A press where the pointer is, on `n` (a slider's or a scroll bar's dragged along).
    fn press(&mut self, n: &Node) {
        self.ui.pointer_button(true);
        self.pass();
        if n.role == Role::Slider {
            let (r, (x, y)) = (n.rect, n_mid(n.rect));
            if r.h > r.w {
                self.ui.pointer_moved(x, r.y + r.h * 0.9);
            } else {
                self.ui.pointer_moved(r.x + r.w * 0.9, y);
            }
            self.pass();
        }
        self.ui.pointer_button(false);
        self.settle();
    }
}

fn n_mid(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn collapse(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if !c.is_ascii_digit() {
            o.push(c);
        } else if !o.ends_with('#') {
            o.push('#');
        }
    }
    o
}

/// A control's name for the check: its widget's, numbers as `#` (with its label then: a
/// row of tabs is a control each, a list's rows one).
fn key(n: &Node) -> String {
    let id = collapse(&name_of(n.id).unwrap_or_default());
    let list = ["strips/", "drills/", "help/", "home/"];
    if id.contains('#') && !list.iter().any(|l| id.starts_with(l)) && n.name.len() < 40 {
        format!("{id} {}", collapse(&n.name))
    } else {
        id
    }
}

/// What does nothing when pressed on the screens here, and why that's right (names' starts).
const QUIET: &[(&str, &[&str])] = &[
    (
        "it's the one picked already",
        &[
            "adjust/map/preset/",
            "bones/bend/pick",
            "bones/cycle/pick",
            "bones/sliders/pick",
            "clips/pick/",
            "composer/el/",
            "corners/brush-kind/pencils",
            "corners/colour-tab/Square",
            "creator/colour/",
            "creator/group/",
            "dialog/settings/mode/studio",
            "dialog/settings/section/",
            "export/burn-size-",
            "fill/gradient/preset/",
            "help/item/",
            "hub/community/find/",
            "hub/community/tab/",
            "hub/hubtab/kind/",
            "hub/library/find/",
            "hub/library/kind/",
            "hub/library/source/",
            "hub/post/tab/",
            "hub/resources/find/",
            "hub/resources/kind/",
            "library/set/",
            "record/input/",
            "settings/voice-input/",
            "tabs/tab/",
            "texture/tips/",
        ],
    ),
    (
        "it's as it came already",
        &[
            "dialog/settings/features-all",
            "dialog/settings/features-basics",
            "dialog/settings/features-setup",
            "settings/accent/theme",
            "settings/ring/reset",
            "settings/surround/theme",
            "workspaces/reset",
            "workspaces/tool/brush",
        ],
    ),
    (
        "nothing to do it to yet",
        &[
            "board/next",
            "board/prev",
            "corners/redo",
            "corners/undo",
            "corners/zoom",
            "creator/clear",
            "creator/start-over",
            "dialog/settings/ai-key-save",
            "lipsync/go",
            "mixer/save",
            "pen-test/clear",
            "pencil/connect",
            "strips/previous-note",
            "timelapse/save",
        ],
    ),
    // (greyed: the brush's tip sets it; the breakdown's arc is a dip already)
    ("it's off", &["bones/breakdown/dip", "creator/hardness"]),
    (
        "an area, or a place to drag",
        &[
            "badges/",
            "bones/canvas",
            "canvas/ring/all",
            "creator/pad",
            "normal-map/preview",
            "palette/found",
            "profile/card",
            "prompts/card",
            "strips/grid",
            "strips/loop-",
            "strips/onion-",
            "strips/sound/",
            "strips/transition-length",
            "update/backdrop",
            "update/card",
            "walk/foot",
            "xp/challenges",
        ],
    ),
    // (the Review bar's, from the first design: nothing keeps a cut's approval. To be
    // built, or taken away)
    (
        "nothing is built behind it",
        &["strips/approve", "strips/ask"],
    ),
    (
        "the system's file manager, which no check opens",
        &["dialog/settings/scripts-folder"],
    ),
    ("it's under the menu open over its list", &["panel/brush/"]),
    ("it has a right-click menu only", &["panel/palette-name"]),
    (
        "it has the keyboard already",
        &[
            "canvas/comment-text",
            "notes/reply-text",
            "palette/search",
            "panel/rename",
        ],
    ),
];

fn quiet(k: &str) -> bool {
    // (a list a few pixels taller than its window: its bar hardly moves)
    k.ends_with("/scroll/bar")
        || QUIET
            .iter()
            .any(|(_, l)| l.iter().any(|q| k.starts_with(q)))
}

/// Pressed by nobody here: what would leave the checks' own folder.
const LEFT_ALONE: &[(&str, &str)] = &[
    ("dialog/bug/send", "sends a report"),
    ("find/search", "asks Openverse"),
];

/// How a control did: how often it was pressed in vain, whether it ever did something, and
/// where it was first.
#[derive(Default, Clone)]
struct Tried {
    vain: usize,
    worked: bool,
    at: String,
}

type Book = Mutex<BTreeMap<String, Tried>>;

/// A press in vain is tried again on this many other screens.
const TRIES: usize = 2;

thread_local! {
    /// The fonts, read once a thread.
    static TEXT: std::cell::Cell<Option<Text>> = const { std::cell::Cell::new(None) };
}

/// Takes `n` to press, unless it's known to work (or was tried enough).
fn wanted(book: &Book, n: &Node) -> bool {
    let k = key(n);
    !LEFT_ALONE.iter().any(|(q, _)| k.starts_with(q))
        && book
            .lock()
            .unwrap()
            .get(&k)
            .is_none_or(|t| !t.worked && t.vain < TRIES)
}

/// The screen of `make` with `path` pressed (a control, and whether with the right button).
fn go_to(make: &Make, path: &[(Id, bool)], text: &mut Option<Text>) -> Option<App> {
    let mut a = App::open(make, text);
    for (id, right) in path {
        let Some(n) = a.find(*id).and_then(|n| a.reveal(&n)) else {
            *text = Some(a.ui.text);
            return None;
        };
        a.point(&n);
        if *right {
            a.ui.pointer_context();
            a.settle();
        } else {
            a.press(&n);
        }
    }
    a.acts.clear();
    Some(a)
}

/// A place to try the controls of: a screen (its number), what's pressed to get there, and
/// which part of its controls ([`PARTS`]; `PARTS`: all).
type Place = (usize, Vec<(Id, bool)>, usize);

/// A screen's controls are shared out in this many parts (one screen alone can take a
/// minute: particles).
const PARTS: usize = 4;

/// Presses what's at a place, each control on a fresh copy of it. How many presses, and the
/// windows and menus that opened (while they're fewer than `depth` presses in).
fn explore(
    screen: &str,
    make: &Make,
    book: &Book,
    path: &[(Id, bool)],
    part: usize,
    depth: usize,
) -> (usize, Vec<Vec<(Id, bool)>>) {
    let mut text = TEXT.take();
    let (mut pressed, mut found) = (0, Vec::new());
    // (the workspaces' and the start page's controls have right-click menus)
    let menus = path.is_empty()
        && depth > 0
        && (screen == "home" || Workspace::ALL.iter().any(|w| format!("{w:?}") == screen));
    if let Some(mut a) = go_to(make, path, &mut text) {
        let mut here = HashSet::new();
        let list: Vec<Node> = a.controls();
        // (on what a press opens: what wasn't here before)
        let base: HashSet<Id> = list.iter().map(|n| n.id).collect();
        let fresh = |m: &Node, base: &HashSet<Id>| !base.contains(&m.id) && wanted(book, m);
        let mut dirty = false;
        for (i, n) in list.into_iter().enumerate() {
            if part < PARTS && i % PARTS != part {
                continue;
            }
            if n.selected == Some(true) || !wanted(book, &n) || !here.insert(key(&n)) {
                continue;
            }
            if dirty {
                text = Some(a.ui.text);
                let Some(b) = go_to(make, path, &mut text) else {
                    a = App::open(make, &mut text);
                    break;
                };
                a = b;
            }
            let Some(n) = a.reveal(&n) else {
                dirty = true;
                continue;
            };
            a.point(&n);
            let last = a.ui.shown().to_vec();
            a.pass();
            let b = a.snap();
            // (it moves by itself: only its words are looked at)
            let moving = last != b.quads;
            a.acts.clear();
            a.press(&n);
            let c = a.snap();
            pressed += 1;
            let done = c.differs(&b, moving) || a.acts.iter().any(|x| x.1);
            dirty = done || !a.acts.is_empty();
            let opened = done && path.len() < depth && a.controls().iter().any(|m| fresh(m, &base));
            {
                let mut book = book.lock().unwrap();
                let t = book.entry(key(&n)).or_default();
                t.worked |= done;
                t.vain += usize::from(!done);
                if t.at.is_empty() {
                    let way: Vec<_> = path.iter().filter_map(|(i, _)| name_of(*i)).collect();
                    t.at = format!("{screen} {}: {:?} {:?}", way.join(" > "), n.name, a.acts);
                }
            }
            if opened {
                let mut q = path.to_vec();
                q.push((n.id, false));
                found.push(q);
            }
            // its right-click menu
            if menus {
                text = Some(a.ui.text);
                let Some(b) = go_to(make, &[(n.id, true)], &mut text) else {
                    a = App::open(make, &mut text);
                    break;
                };
                a = b;
                dirty = true;
                if a.controls().iter().any(|m| fresh(m, &base)) {
                    found.push(vec![(n.id, true)]);
                }
            }
        }
        text = Some(a.ui.text);
    }
    TEXT.set(text);
    (pressed, found)
}

fn demo(ws: Workspace) -> State {
    let mut s = State::demo();
    s.workspace = ws;
    s.tool = crate::shell::tools::default_tool(ws);
    s
}

/// Every screen: the workspaces, then all `--render` knows (the names of `screen_state`'s
/// arms).
fn screens() -> Vec<(String, Make)> {
    let mut out: Vec<(String, Make)> = Vec::new();
    for ws in Workspace::ALL {
        out.push((format!("{ws:?}"), Box::new(move || demo(ws))));
    }
    let src = include_str!("mod.rs");
    let from = src.find("pub fn screen_state(").unwrap();
    let to = from + src[from..].find("pub fn render_png(").unwrap();
    let mut names: Vec<&str> = Vec::new();
    for l in src[from..to].lines().map(str::trim) {
        if (l.starts_with('"') || l.starts_with("| \""))
            && (l.contains("=>") || l.starts_with('|') || l.ends_with('"'))
        {
            names.extend(l.split("=>").next().unwrap().split('"').skip(1).step_by(2));
        }
    }
    // (Settings' pages)
    for i in 0..crate::shell::dialogs::SECTIONS.len() {
        out.push((
            format!("Settings {i}"),
            Box::new(move || {
                let mut s = demo(Workspace::Draw);
                s.dialogs.settings.open = true;
                s.dialogs.settings.section = i;
                s
            }),
        ));
    }
    // (two that `--render` shows at work, their buttons waiting: idle)
    out.push((
        "batch-export idle".into(),
        Box::new(|| {
            let mut s = crate::shell::screen_state("batch-export").unwrap();
            s.batch.running = false;
            s
        }),
    ));
    out.push((
        "film idle".into(),
        Box::new(|| {
            let mut s = crate::shell::screen_state("film").unwrap();
            s.film.as_mut().unwrap().progress = None;
            s
        }),
    ));
    names.sort_unstable();
    names.dedup();
    for n in names {
        if crate::shell::screen_state(n).is_some() {
            out.push((
                n.to_string(),
                Box::new(move || crate::shell::screen_state(n).unwrap()),
            ));
        }
    }
    out
}

/// `job` for each of `work` (and for what a job adds to it), on a few threads, each keeping
/// to a folder of its own. Each is a pool of one, so what the engine does in parallel stays
/// on it (a crowd of small tasks otherwise), with the room a debug build's shell needs.
fn on_threads<T: Send>(name: &str, work: Vec<T>, job: impl Fn(T) -> Vec<T> + Sync) {
    let left = AtomicIsize::new(work.len() as isize);
    let work = Mutex::new(std::collections::VecDeque::from(work));
    let worker = |k: usize| {
        let home = crate::paths::test_root().join(format!("{name}-{k}"));
        std::fs::create_dir_all(&home).unwrap();
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home));
        crate::shell::engine::brushes::preview::OFF.with(|o| o.set(true));
        keep_names(true);
        // (none left: the others may still add some)
        while left.load(Ordering::SeqCst) > 0 {
            let next = work.lock().unwrap().pop_front();
            let Some(next) = next else {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            };
            let more = job(next);
            left.fetch_add(more.len() as isize, Ordering::SeqCst);
            work.lock().unwrap().extend(more);
            left.fetch_sub(1, Ordering::SeqCst);
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |k| k.get().clamp(2, 12));
    std::thread::scope(|sc| {
        for k in 0..threads {
            let (worker, left) = (&worker, &left);
            sc.spawn(move || {
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(1)
                    .stack_size(64 << 20)
                    .build()
                    .unwrap();
                let run = std::panic::AssertUnwindSafe(|| pool.install(|| worker(k)));
                if let Err(e) = std::panic::catch_unwind(run) {
                    // (one panicked: the others don't wait for its work)
                    left.store(0, Ordering::SeqCst);
                    std::panic::resume_unwind(e);
                }
            });
        }
    });
}

/// What every screen shows at once: a minute or two on a fast computer (a small one, CI's,
/// looks at the workspaces and Settings; the rest is pressed before a release).
#[test]
fn every_control_does_something() {
    let small = std::thread::available_parallelism().map_or(1, |n| n.get()) < 8;
    press_everything(0, small);
}

/// And what those open: menus, tabs' pages, the windows of a menu. `cargo test
/// every_control_further_in -- --ignored`.
#[test]
#[ignore = "takes some minutes"]
fn every_control_further_in_does_something() {
    press_everything(2, false);
}

/// (`WIRED_ONLY=Draw,about`: only those screens, to look at one)
fn press_everything(depth: usize, small: bool) {
    let mut screens = screens();
    let all = screens.len();
    let only = std::env::var("WIRED_ONLY").ok();
    if let Some(o) = &only {
        screens.retain(|s| o.split(',').any(|x| x == s.0));
    } else if small {
        // (whole groups: a control may work on one screen and wait on another, so a screen
        // left out here and there would make it look dead)
        screens.retain(|s| s.0.starts_with(char::is_uppercase));
    }
    let book = Book::default();
    let pressed = AtomicUsize::new(0);
    let work: Vec<Place> = (0..screens.len() * PARTS)
        .map(|i| (i / PARTS, Vec::new(), i % PARTS))
        .collect();
    on_threads("wired", work, |(i, path, part)| {
        let (name, make) = &screens[i];
        let (n, found) = explore(name, make, &book, &path, part, depth);
        pressed.fetch_add(n, Ordering::Relaxed);
        found.into_iter().map(|p| (i, p, PARTS)).collect()
    });
    let book = book.into_inner().unwrap();
    let (n, pressed) = (book.len(), pressed.into_inner());
    eprintln!(
        "{n} controls, {pressed} presses on {} screens",
        screens.len()
    );
    assert!(
        only.is_some() || (all > 80 && n > if small { 400 } else { 1000 }),
        "too few looked at: {n} controls"
    );
    let bad: Vec<String> = book
        .iter()
        .filter(|(k, t)| !t.worked && !quiet(k))
        .map(|(k, t)| format!("{k}  ({})", t.at))
        .collect();
    assert!(
        bad.is_empty(),
        "nothing happens when pressed:\n{}",
        bad.join("\n")
    );
}

/// Commands that change nothing here, and why that's right.
const QUIET_COMMANDS: &[(&str, &str)] = &[
    ("canvas:Colour-blind view › Off", "off already"),
    ("canvas:Notan view › Off", "off already"),
    (
        "timeline:Cel layer: a drawing per exposure",
        "it is one already",
    ),
    ("key:undo", "the window's loop: held, it goes on undoing"),
    ("key:redo", "the window's loop, with Undo"),
    ("selection:Forget them all", "no selection is kept"),
    ("key:full-screen", "the window's loop does it"),
    ("key:turn-view", "held: the window's loop turns the view"),
    ("key:pick-screen", "the system's own colour picker"),
];

/// Every command Quick find offers (the menus' items, the shortcuts, the adjustments…)
/// does something on a drawing with a stroke and a selection, in Draw or in Animate.
#[test]
fn every_quick_find_command_does_something() {
    use crate::shell::palette::{Command, Run, commands, run};
    let start = |ws: Workspace, text: &mut Option<Text>| {
        let make: Make = Box::new(move || {
            let mut s = demo(ws);
            s.frame = 3;
            s
        });
        let mut a = App::open(&make, text);
        // (a selection, something to undo and to redo, another tool in hand, the page not
        // fitted, nor straight)
        a.s.actions.push(Action::Other("Select all".into()));
        a.pass();
        a.stroke();
        a.stroke();
        a.s.actions.push(Action::Undo);
        a.settle();
        a.acts.clear();
        a.s.tool = crate::state::Tool::Smudge;
        let page = Rect::new(0.0, 0.0, W, H);
        a.s.view.zoom_at(page, (W / 2.0, H / 2.0), 1.3);
        a.s.view.angle = 0.3;
        a.pass();
        a.settle();
        a.acts.clear();
        a
    };
    let list: Vec<Command> = commands(&start(Workspace::Animate, &mut None).s)
        .into_iter()
        // (the brushes, the lessons and Help's entries run alike: one of each is enough,
        // and they're many)
        .scan([0; 3], |n, c| {
            let k = match c.run {
                Run::Brush(_) => 0,
                Run::Lesson(_) => 1,
                Run::Help(_) => 2,
                _ => return Some(Some(c)),
            };
            n[k] += 1;
            Some((n[k] == 2).then_some(c))
        })
        .flatten()
        .collect();
    let bad = Mutex::new(Vec::new());
    let ids: Vec<&String> = list.iter().map(|c| &c.id).collect();
    on_threads("commands", ids, |id| {
        let mut text = None;
        let mut said = String::new();
        for ws in [Workspace::Animate, Workspace::Draw] {
            let mut a = start(ws, &mut text);
            let Some(c) = commands(&a.s).into_iter().find(|c| c.id == *id) else {
                text = Some(a.ui.text);
                continue;
            };
            let clean = |a: &mut App| {
                a.s.settings.palette_used.clear();
                a.s.command_palette = Default::default();
                a.snap()
            };
            let b = clean(&mut a);
            let mut once = true;
            let s = &mut a.s;
            a.ui.pass(&mut a.puts, W, H, |f| {
                build(f, s, W, H);
                if std::mem::take(&mut once) {
                    run(f, s, &c);
                }
            });
            // (a shortcut's: pressed as its key, as the window does)
            for t in std::mem::take(&mut a.s.key_taps) {
                let e = crate::shell::shortcuts::action(t).unwrap().emit;
                a.ui.key(krayumi_ui::ui::Key {
                    name: e.name.into(),
                    text: (e.name.len() == 1).then(|| e.name.into()),
                    ctrl: e.ctrl,
                    shift: e.shift,
                    alt: e.alt,
                });
            }
            for _ in 0..4 {
                a.pass();
            }
            // (one that can't run now says why)
            let why = a.s.command_palette.note.take();
            let d = clean(&mut a);
            if why.is_some() || d.differs(&b, false) || a.acts.iter().any(|x| x.1) {
                return Vec::new();
            }
            said = format!("{id}  ({} {:?})", c.group, a.acts);
            text = Some(a.ui.text);
        }
        if !QUIET_COMMANDS.iter().any(|(q, _)| q == id) {
            bad.lock().unwrap().push(said);
        }
        Vec::new()
    });
    let mut bad = bad.into_inner().unwrap();
    bad.sort();
    assert!(list.len() > 250, "too few: {}", list.len());
    assert!(
        bad.is_empty(),
        "commands that do nothing:\n{}",
        bad.join("\n")
    );
}
