//! Tours (Help › Take a tour…): step by step through the real interface. Each step lights
//! up a control (or the canvas) with a note beside it and waits for you to do it: a tool
//! picked, something drawn, a tab opened, a layer added, an undo; or just Next. Back, Next
//! and Skip tour are on the note. A tour starts on a new project (the usual "Save first?"
//! asked), so nothing of yours changes; what you make stays open when it ends.
//!
//! First steps is offered once, the first time the app opens. The tours done are ticked in
//! Settings (`tours_done`).

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::state::{Action, State, Tool, Workspace};

/// What a step waits for.
#[derive(Debug, Clone, PartialEq)]
pub enum Wait {
    /// Next pressed
    Next,
    Tool(Tool),
    /// a stroke (any step of history) made
    Drew,
    /// another brush picked
    Brush,
    /// another colour
    Colour,
    /// the panel's tab with this label opened
    PanelTab(&'static str),
    /// a layer added
    MoreLayers,
    /// a step undone
    Undo,
    /// a menu (by name) open
    Menu(&'static str),
    Workspace(Workspace),
}

/// What a step lights up.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Nothing,
    /// a control by its name
    Element(&'static str),
    /// the panel's tab with this label (in the workspace in use)
    PanelTab(&'static str),
}

/// A step: what it lights, its title and note, what it waits for, the workspace it needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub target: Target,
    pub title: &'static str,
    pub note: &'static str,
    pub wait: Wait,
    pub workspace: Option<Workspace>,
}

const fn step(target: Target, title: &'static str, note: &'static str, wait: Wait) -> Step {
    Step {
        target,
        title,
        note,
        wait,
        workspace: None,
    }
}

/// A tour: its id, title, one line, its steps.
pub struct Tour {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub steps: fn() -> Vec<Step>,
}

/// The tours, in the list's order.
pub const TOURS: &[Tour] = &[Tour {
    id: "first-steps",
    title: "First steps",
    about: "The basics in about three minutes: tools, brushes, colour, layers, undo, saving.",
    steps: first_steps,
}];

fn first_steps() -> Vec<Step> {
    use Target::*;
    let mut v = vec![
        step(
            Nothing,
            "Welcome to Krayumi",
            "This tour shows you around in about three minutes, on a new project of its own. Do each step as it asks; Next moves on when there's nothing to do.",
            Wait::Next,
        ),
        step(
            Element("tools/Brush"),
            "The tool rail",
            "Your tools are down this side. Pick the Brush (or press B).",
            Wait::Tool(Tool::Brush),
        ),
        step(
            Element("region/canvas"),
            "The canvas",
            "Draw something here: a line, a squiggle, anything.",
            Wait::Drew,
        ),
        step(
            PanelTab("Brushes"),
            "Brushes",
            "Open the Brushes tab and pick another brush, then try it on the canvas.",
            Wait::Brush,
        ),
        step(
            Element("tools/swatch"),
            "Colour",
            "Pick another colour here (or in the Colour tab).",
            Wait::Colour,
        ),
        step(
            PanelTab("Layer"),
            "Layers",
            "Open the Layer tab: your drawing is on a layer.",
            Wait::PanelTab("Layer"),
        ),
        step(
            Element("panel/new-layer"),
            "A new layer",
            "Add a layer: paint on it without touching the one under it.",
            Wait::MoreLayers,
        ),
        step(
            Element("header/undo"),
            "Undo",
            "Made a mistake? Undo takes back the last step (Ctrl+Z). Try it.",
            Wait::Undo,
        ),
        step(
            Element("header/file/button"),
            "Saving",
            "The File menu saves your work (Ctrl+S), opens projects and exports pictures and films.",
            Wait::Next,
        ),
        step(
            Element("header/help/button"),
            "Help is here",
            "Help (F1) explains every feature with a live preview; Guide mode (Shift+F1) tells you what anything is. That's the tour: enjoy drawing!",
            Wait::Next,
        ),
    ];
    // (the tour's in the Draw workspace)
    v[0].workspace = Some(Workspace::Draw);
    v
}

/// What the tour compares a step against: how things were as it started.
#[derive(Debug, Clone, PartialEq)]
struct Snap {
    tool: Tool,
    drawn: usize,
    brush: String,
    colour: [u32; 4],
    tab: usize,
    layers: usize,
}

impl Snap {
    fn of(s: &State) -> Snap {
        Snap {
            tool: s.tool,
            drawn: s.tooling.history_done,
            brush: s.brush_id.clone(),
            colour: s.colour.map(f32::to_bits),
            tab: s.panel_tab[s.workspace.index()],
            layers: s.layers.len(),
        }
    }
}

/// A tour under way.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub id: &'static str,
    pub steps: Vec<Step>,
    pub at: usize,
    snap: Option<Snap>,
    /// the step's control pressed since it started
    touched: bool,
}

/// Starts tour `id` (on a new project, the usual "Save first?" asked).
pub fn start(s: &mut State, id: &str) {
    let Some(t) = TOURS.iter().find(|t| t.id == id) else {
        return;
    };
    s.help.open = false;
    s.tours_ui = false;
    s.spotlight = None;
    s.actions
        .push(Action::File(crate::shell::engine::files::NEW.into()));
    s.tour = Some(Run {
        id: t.id,
        steps: (t.steps)(),
        at: 0,
        snap: None,
        touched: false,
    });
}

/// Whether step `st` is done (against `was`, how things were as it started; `clicked`: its
/// control pressed just now).
fn done(st: &Step, was: &Snap, s: &State, f: &Frame, clicked: bool) -> bool {
    match &st.wait {
        Wait::Next => false,
        // (picked now: changed to it, or pressed while it already was)
        Wait::Tool(t) => s.tool == *t && (was.tool != *t || clicked),
        Wait::Drew => s.tooling.history_done > was.drawn,
        Wait::Brush => s.brush_id != was.brush,
        Wait::Colour => s.colour.map(f32::to_bits) != was.colour,
        Wait::PanelTab(l) => crate::shell::panel::tabs_for(s.workspace)
            .get(s.panel_tab[s.workspace.index()])
            .is_some_and(|t| t.0 == *l),
        Wait::MoreLayers => s.layers.len() > was.layers,
        Wait::Undo => s.tooling.history_done < was.drawn,
        Wait::Menu(m) => f.is_open(m),
        Wait::Workspace(w) => s.workspace == *w,
    }
}

/// The step's control, where it is.
fn target_rect(f: &Frame, st: &Step, s: &State) -> Option<Rect> {
    match &st.target {
        Target::Nothing => None,
        Target::Element(e) => f.rect_of(e),
        Target::PanelTab(l) => crate::shell::panel::tabs_for(s.workspace)
            .iter()
            .position(|t| t.0 == *l)
            .and_then(|i| f.rect_of(&format!("panel/tab/{i}"))),
    }
}

/// Each pass, after everything: the first-time offer, the step lit, moving on when it's
/// done.
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    // the first time the app opens: the tour offered once (never in tests)
    if !cfg!(test) && !s.settings.tour_offered && s.tour.is_none() {
        offer(f, win, s);
        return;
    }
    let Some(mut run) = s.tour.take() else {
        return;
    };
    // (the new project, asked for, comes first: wait while "Save first?" is up)
    if s.project.asking.is_some() || s.home.shown {
        s.tour = Some(run);
        return;
    }
    let Some(st) = run.steps.get(run.at).cloned() else {
        finish(s, &run);
        return;
    };
    if let Some(w) = st.workspace
        && run.snap.is_none()
        && s.workspace != w
    {
        crate::shell::workspaces::switch(s, &format!("{w:?}").to_lowercase());
    }
    let snap = run.snap.get_or_insert_with(|| Snap::of(s));
    // (an undo is against the most the history held during the step: what came just before
    // it may still have been arriving as it started)
    if st.wait == Wait::Undo {
        snap.drawn = snap.drawn.max(s.tooling.history_done);
    }
    let was = snap.clone();
    let p = f.pointer();
    if p.pressed && target_rect(f, &st, s).is_some_and(|r| r.contains(p.x, p.y)) {
        run.touched = true;
    }
    if st.wait != Wait::Next && done(&st, &was, s, f, run.touched) {
        run.at += 1;
        run.snap = None;
        run.touched = false;
        s.tour = Some(run);
        f.again_at(std::time::Instant::now());
        return;
    }
    let target = target_rect(f, &st, s);
    let n = run.steps.len();
    let last = run.at + 1 == n;
    let next = if last { "Finish" } else { "Next" };
    let mut buttons: Vec<(&str, &str, Kind)> = Vec::new();
    if st.wait == Wait::Next {
        buttons.push(("tour/next", next, Kind::Primary));
    }
    if run.at > 0 {
        buttons.push(("tour/back", "Back", Kind::Secondary));
    }
    if !last {
        buttons.push(("tour/skip", "Skip tour", Kind::Ghost));
    }
    let count = format!("{} of {n}", run.at + 1);
    let beside = st
        .target
        .eq(&Target::Element("tools/Brush"))
        .then(|| target.map(|r| r.right() + 6.0))
        .flatten();
    let pressed = crate::shell::spotlight::light(
        f,
        win,
        target,
        beside,
        st.title,
        st.note,
        Some(&count),
        &buttons,
    );
    match pressed.map(|i| buttons[i].0) {
        Some("tour/next") => {
            run.at += 1;
            run.snap = None;
            run.touched = false;
        }
        Some("tour/back") => {
            run.at -= 1;
            run.snap = None;
            run.touched = false;
        }
        Some("tour/skip") => {
            s.project.note = "Tour skipped: Help › Take a tour… starts it again.".into();
            return;
        }
        _ => {}
    }
    if run.at >= n {
        finish(s, &run);
        return;
    }
    f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(120));
    s.tour = Some(run);
}

/// The tour done: ticked in Settings.
fn finish(s: &mut State, run: &Run) {
    if !s.settings.tours_done.iter().any(|t| t == run.id) {
        s.settings.tours_done.push(run.id.to_string());
    }
    s.project.note = "Tour done. Help › Take a tour… has the others.".into();
}

/// The first-time offer: a card in the middle.
fn offer(f: &mut Frame, win: Rect, s: &mut State) {
    let pressed = crate::shell::spotlight::light(
        f,
        win,
        None,
        None,
        "New to Krayumi?",
        "A three-minute tour shows you the basics: tools, brushes, colour, layers, undo and saving.",
        None,
        &[
            ("tour/offer-yes", "Take the tour", Kind::Primary),
            ("tour/offer-no", "Not now", Kind::Ghost),
        ],
    );
    match pressed {
        Some(0) => {
            s.settings.tour_offered = true;
            start(s, "first-steps");
        }
        Some(_) => {
            s.settings.tour_offered = true;
            s.project.note = "Help › Take a tour… whenever you like.".into();
        }
        None => {}
    }
}

/// The tours' list (Help › Take a tour…): each with its line, ticked when done, Start.
pub fn list(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.tours_ui {
        return;
    }
    let mut open = s.tours_ui;
    let mut was = s.tours_was;
    let size = (520.0, 160.0 + TOURS.len() as f32 * 76.0);
    let inner = crate::shell::kit::modal_content(win, size);
    let done = s.settings.tours_done.clone();
    let mut go: Option<&str> = None;
    crate::shell::kit::modal(
        f,
        "dialog/tours",
        &mut open,
        &mut was,
        win,
        size,
        "Tours",
        |f| {
            let t = f.theme();
            let _ = f.alloc(0.0, inner.h);
            let mut y = inner.y;
            for tour in TOURS {
                let tick = if done.iter().any(|d| d == tour.id) {
                    "✓ "
                } else {
                    ""
                };
                let l = f.lay_out(
                    &format!("{tick}{}", tour.title),
                    &krayumi_ui::text::Style::body(16.0, t.ink).weight(700),
                    None,
                );
                f.put_text(&l, inner.x, y + 4.0);
                let a = f.lay_out(
                    tour.about,
                    &krayumi_ui::text::Style::body(13.0, crate::shell::kit::subtle()),
                    Some(inner.w - 120.0),
                );
                f.put_text(&a, inner.x, y + 8.0 + l.height);
                let bw = crate::shell::kit::pill_width(f, "Start");
                if crate::shell::kit::pill(
                    f,
                    &format!("tours/start/{}", tour.id),
                    Rect::new(inner.right() - bw, y + 6.0, bw, 40.0),
                    "Start",
                    Kind::Primary,
                    true,
                ) {
                    go = Some(tour.id);
                }
                y += 76.0;
            }
        },
    );
    s.tours_ui = open;
    s.tours_was = was;
    if let Some(id) = go {
        f.close();
        s.tours_was = false;
        start(s, id);
    }
}
