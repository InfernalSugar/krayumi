//! Tours (Help › Take a tour…) and practice (Help › Practice…), on one engine: steps
//! through the real interface, each lighting up a control (or the canvas, or a panel tab)
//! with a note and waiting for it to be done: a tool picked, something drawn, a tab opened,
//! a layer added, a blend mode set, frames drawn, onion skin on… or just Next.
//!
//! A tour dims everything but the control, with Back, Next and Skip tour. Practice gives
//! hands-on tasks instead, checked from the project, on a small card in a corner that leaves
//! the canvas free: Show me opens the task's Help card (its live preview), Hint says more,
//! Skip and Stop. Both start on a new project (the usual "Save first?" asked), so nothing of
//! yours changes; what you make stays open when they end.
//!
//! First steps is offered once, the first time the app opens. The tours done and the
//! practice tasks done are kept in Settings (`tours_done`, `practice_done`).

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
    /// this many more drawings (cels) on the timeline
    MoreCels(usize),
    Onion,
    Playing,
    /// a layer with a blend mode other than Normal
    Blend,
    Clipped,
    Masked,
    Selection,
    TextLayer,
    ShapeLayer,
    FillLayer,
    /// a layer of speed or focus lines
    SpeedLines,
    LineLayer,
    /// at least this many artboards
    Artboards(usize),
    /// the 3D view open (a model in it: `true`)
    Model(bool),
    Symmetry,
    /// radial symmetry mirrored (a kaleidoscope) with 8 parts or more
    Kaleidoscope,
    /// the grid on, set in millimetres
    GridMm,
    /// Settings' Steady hands turned on (S15-T18)
    SteadyHands,
    /// a break reminder chosen in Settings (S15-T18)
    BreakReminder,
    /// voice commands turned on in Settings (S15-T18)
    Voice,
    /// a review note left
    Note,
    Guide,
    HelpOpen,
    /// the Adjust panel open
    Adjust,
    /// Adjust open on Colour balance, with a range moved
    Balance,
    /// the navigator open and the view moved with it
    Navigator,
    /// the canvas split in two (View › New view)
    TwoViews,
    /// two or more projects open in tabs
    Tabs,
    /// a moodboard with a picture and a colour picked from it
    Moodboard,
    /// a note with a reply
    Replied,
    /// layers lined up or spread out (Align and distribute)
    Aligned,
    /// the selection stroked
    SelStroked,
    /// a colour picked from the screen
    ScreenPicked,
    /// a colour picked from the mixer pad
    Mixed,
    /// the canvas shown through a colour-blindness preview
    ColourBlind,
    /// colours picked on the wheel through a gamut mask
    GamutPicked,
    /// a stroke with an image hose
    Hosed,
    /// a sketchbook with drawings far apart, fitted
    Sketched,
    /// Drawing review run
    Checked,
    /// a stroke changed in History › Strokes
    PastChanged,
    /// a branch made, and compared with the one it split from
    Branched,
    /// oil painted on a thick-paint layer
    Oiled,
    /// high contrast on, and the keyboard used (Tab)
    Contrast,
    /// a layer with a screentone, painted on
    Toned,
    /// a pose guide placed, and drawn on
    Posed,
    /// a joint posed in the pose room, close up, and a guide placed
    PoseRoom,
    /// a pose mirrored or a limb copied across, and a guide placed
    BothSides,
    /// an angle turned with a ring, and a guide placed
    Ringed,
    /// a hand, foot or the hips dragged, and a guide placed
    Reached,
    /// a body's hand posed (a ready-made hand pose or curled), and a guide placed
    Fisted,
    /// the pose room opened in its own window, and a guide placed
    Windowed,
    /// a chibi (under 4 heads tall) placed as a guide and drawn over
    Chibi,
    /// pixel art on, and something drawn with it
    PixelArt,
    /// Settings › Input devices open
    InputDevices,
    /// any of these done since the step started, by the keys Help's cards use for where
    /// things are (`layer:New group`, `file:Save`, `key:bigger`…; see [`did`]); a key
    /// ending in `*` matches any that start with it
    Did(&'static [&'static str]),
    /// the view zoomed, turned or flipped, moved (panned)
    Zoomed,
    Turned,
    Panned,
    /// another frame shown
    FrameMoved,
    /// the panel's tab with this label opened (from another one)
    OpenedTab(&'static str),
    /// a layer with a style (shadow, glow, outline…)
    Styled,
    /// a layer locked
    Locked,
    /// a colorize mask made
    Colorized,
    /// a stroke on a shading layer (Shadow, Highlight) in its tone
    ShadeToned,
    /// a shading tint from the Colour tab used, or kept in the palette
    ShadeTint,
    /// a drill's round scored
    DrillRound,
    /// a warm-up played to its end
    WarmedUp,
    /// a round drawn from a real picture and scored
    PictureRound,
    /// a stroke drawn and checked good in Coach mode
    Coached,
    /// a lesson opened in Drills and lessons
    LessonRead,
    /// proportions measured from marks
    Proportions,
    /// lines coloured from their flats
    LinesColoured,
    /// a manga page of at least three panels
    Panels,
    /// a page laid out as at least three boxes in the Manga panels pop-up
    PanelBoxes,
    /// a steady-lines preset picked, then a stroke drawn
    SteadyPreset,
    /// Ink over the rough used, a stroke inked, and the rough put back
    InkedOver,
    /// a picture converted to a vector layer
    ScanConverted,
    /// Fill all regions filled some areas
    Flatted,
    /// an area selected with the wand's Lines from reference
    WandLines,
    /// Live collaboration open
    Together,
    /// Settings open at this section (`dialogs::SECTIONS`)
    SettingsAt(usize),
    /// Settings › General › Reduce motion changed
    ReduceMotion,
    /// About's Check now pressed
    UpdateChecked,
    /// a motion key's timing curve shaped, or its path bent (S23-T01)
    MotionShaped,
    /// a live take recorded: a layer moved with the pen while it played (#405)
    MotionLive,
    /// a script run from File › Scripts (#404)
    ScriptRun,
    /// a stroke in its tone on a shadow (Multiply) shading layer, and on a highlight one
    ShadowToned,
    LightToned,
    /// a spot heal, a patch, a content-aware fill done (S19-T04)
    Healed(usize),
}

/// What a step lights up.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Nothing,
    /// a control by its name
    Element(&'static str),
    /// the panel's tab with this label (in the workspace in use)
    PanelTab(&'static str),
    /// the workspace tab with this name
    WorkspaceTab(&'static str),
}

/// A step: what it lights, its title and note, what it waits for, the workspace it needs,
/// a hint, and the Help entry it's about.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub target: Target,
    pub title: &'static str,
    pub note: &'static str,
    pub wait: Wait,
    pub workspace: Option<Workspace>,
    pub hint: Option<&'static str>,
    pub feature: Option<&'static str>,
    /// a practice task's own button: its label and the action it does (a drawing to
    /// work on, for instance)
    pub act: Option<(&'static str, &'static str)>,
}

const fn step(target: Target, title: &'static str, note: &'static str, wait: Wait) -> Step {
    Step {
        target,
        title,
        note,
        wait,
        workspace: None,
        hint: None,
        feature: None,
        act: None,
    }
}

impl Step {
    /// A button on the practice card that does `action`.
    fn act(mut self, label: &'static str, action: &'static str) -> Step {
        self.act = Some((label, action));
        self
    }

    fn in_ws(mut self, w: Workspace) -> Step {
        self.workspace = Some(w);
        self
    }
    fn about(mut self, feature: &'static str) -> Step {
        self.feature = Some(feature);
        self
    }
    fn hint(mut self, h: &'static str) -> Step {
        self.hint = Some(h);
        self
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
pub const TOURS: &[Tour] = &[
    Tour {
        id: "first-steps",
        title: "First steps",
        about: "The basics in about three minutes: tools, brushes, colour, layers, undo, saving.",
        steps: first_steps,
    },
    Tour {
        id: "drawing",
        title: "Drawing",
        about: "Brushes and their size, the eraser, filling, selecting, moving what's selected, symmetry.",
        steps: drawing,
    },
    Tour {
        id: "colour",
        title: "Colour",
        about: "Palettes, blend modes, adjusting a layer's colours, colorizing line art, checking values.",
        steps: colour,
    },
    Tour {
        id: "animation",
        title: "Animation",
        about: "The timeline, keyframes, onion skin, playing, the exposure sheet and motion keys.",
        steps: animation,
    },
    Tour {
        id: "scenes",
        title: "Scenes & camera",
        about: "Scenes and cuts, each cut's camera and transition.",
        steps: scenes,
    },
    Tour {
        id: "review",
        title: "Review & Live collaboration",
        about: "Leaving notes on frames, and drawing with others live.",
        steps: review,
    },
    Tour {
        id: "paint3d",
        title: "3D painting",
        about: "Opening a model and painting its texture through the 3D view.",
        steps: paint3d,
    },
    Tour {
        id: "shapes-text",
        title: "Shapes, text & artboards",
        about: "Editable shapes and text, and several pictures in one project.",
        steps: shapes_text,
    },
    Tour {
        id: "whats-new",
        title: "What's new",
        about: "The latest additions: sketchbooks, branches, project tabs, changing the past, the colour mixer, thick paint, Drawing review, and practice for everything.",
        steps: whats_new,
    },
];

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
            "Your brush",
            "Tap the Brush at the top right to draw with it (or press B).",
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
        // (Simple mode has no brush pill: its size and opacity are taught here, #1113)
        step(
            Element("panel/size"),
            "Size and opacity",
            "Slide the bars on the left edge: the top one makes the brush bigger or smaller, the one under it lighter or stronger. Then draw a stroke.",
            Wait::Drew,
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

fn drawing() -> Vec<Step> {
    use Target::*;
    vec![
        step(
            PanelTab("Brushes"),
            "Brushes",
            "Hundreds of brushes, in packs. Pick one you like.",
            Wait::Brush,
        )
        .in_ws(Workspace::Draw)
        .about("tool.brush"),
        step(
            Element("region/canvas"),
            "Size as you go",
            "Press ] and [ to make the brush bigger and smaller, then draw a line.",
            Wait::Drew,
        )
        .about("brush.size"),
        step(
            Element("tools/Eraser"),
            "The Eraser",
            "Pick the Eraser (E) and rub part of your line away.",
            Wait::Tool(Tool::Eraser),
        )
        .about("tool.eraser"),
        step(
            Element("tools/Fill"),
            "Fill",
            "Draw a closed shape, then pick Fill (G) and click inside it.",
            Wait::Tool(Tool::Fill),
        )
        .about("tool.fill"),
        step(
            Element("tools/Select"),
            "Select",
            "Pick Select (M) and drag a box round part of your drawing.",
            Wait::Selection,
        )
        .about("tool.select"),
        step(
            Element("tools/Transform"),
            "Move it",
            "Transform (V) moves, scales and turns what's selected. Enter keeps it.",
            Wait::Tool(Tool::Transform),
        )
        .about("tool.transform"),
        step(
            Element("region/canvas"),
            "Symmetry",
            "Right-click the canvas, pick More › Symmetry › Vertical, and draw: it's mirrored.",
            Wait::Symmetry,
        )
        .about("guides.symmetry"),
        step(
            Nothing,
            "More to draw with",
            "Smudge, Clone, Gradient, the Pen tool, Liquify, Guides and reference pictures are all in Help (F1). Enjoy!",
            Wait::Next,
        ),
    ]
}

fn colour() -> Vec<Step> {
    use Target::*;
    vec![
        step(PanelTab("Colour"), "The Colour tab", "The colour field, your palette and its colours. Open it.", Wait::PanelTab("Colour"))
            .in_ws(Workspace::Draw)
            .about("colour.palettes"),
        step(Element("panel/palette-name"), "Palettes", "The palette's name opens its menu: add colours, make a palette from a picture, or add a pack's.", Wait::Next)
            .about("colour.palettes"),
        step(PanelTab("Layer"), "Blend modes", "Draw on two layers, then right-click the top one › Blend mode… › Multiply.", Wait::Blend)
            .about("layers.blend"),
        step(Element("region/canvas"), "Adjustments", "Press Ctrl+U: turn the hue, brightness, curves, or a filter, watching the canvas.", Wait::Adjust)
            .about("colour.adjustments"),
        step(Element("tools/Fill"), "Colorize", "With line art, the Fill's settings have Colorize mask: scribble hints and the areas fill themselves.", Wait::Next)
            .about("colour.colorize"),
        step(Element("region/canvas"), "Check your values", "Right-click the canvas › More › Grayscale view shows the light and dark; Squint and Notan too.", Wait::Next)
            .about("colour.views"),
    ]
}

fn animation() -> Vec<Step> {
    use Target::*;
    vec![
        step(
            Element("region/strip"),
            "The timeline",
            "In Animate, the timeline runs along the bottom: layers down, frames across.",
            Wait::Next,
        )
        .in_ws(Workspace::Animate)
        .about("anim.timeline"),
        step(
            Element("region/canvas"),
            "A first drawing",
            "Draw a ball near the top.",
            Wait::Drew,
        )
        .about("anim.keys"),
        step(
            Element("region/strip"),
            "The next frame",
            "Press F7 for a blank keyframe, and draw the ball a little lower. Make two.",
            Wait::MoreCels(2),
        )
        .about("anim.keys")
        .hint("F7 makes the next frame an empty drawing; F6 copies this one to change."),
        step(
            Element("strips/onion"),
            "Onion skin",
            "Press O (or this button): the frames before and after show faintly.",
            Wait::Onion,
        )
        .about("anim.onion"),
        step(
            Element("strips/play"),
            "Play it",
            "Press Shift+Space (or Play).",
            Wait::Playing,
        )
        .about("anim.play"),
        step(
            PanelTab("Sheet"),
            "The exposure sheet",
            "The Sheet tab times drawings frame by frame, as studios do.",
            Wait::Next,
        )
        .about("anim.sheet"),
        step(
            PanelTab("Layer"),
            "Motion keys",
            "Right-click a layer › Motion keys… to move a whole layer between keys, eased.",
            Wait::Next,
        )
        .about("anim.motion"),
    ]
}

fn scenes() -> Vec<Step> {
    use Target::*;
    vec![
        step(
            Element("strips/tray/Scene"),
            "Scenes",
            "A film is scenes; each scene is cuts. The Scene tray lists them.",
            Wait::Next,
        )
        .in_ws(Workspace::Animate)
        .about("scenes.cuts"),
        step(
            Element("strips/tray/Cut"),
            "Cuts",
            "Right-click a cut › Cut settings… for its name, length, transition and camera.",
            Wait::Next,
        )
        .about("scenes.cuts"),
        step(
            Element("strips/camera"),
            "The camera",
            "Each cut's camera frames part of the canvas; safe areas show what TVs cut off.",
            Wait::Next,
        )
        .about("scenes.cuts"),
    ]
}

fn review() -> Vec<Step> {
    use Target::*;
    vec![
        step(
            WorkspaceTab("Review"),
            "Review",
            "The Review workspace is for feedback. Open it.",
            Wait::Workspace(Workspace::Review),
        )
        .about("review.workspace"),
        step(
            Element("canvas/comment"),
            "A note",
            "Press Comment (C), click on the drawing and write a note.",
            Wait::Note,
        )
        .about("review.workspace"),
        step(
            Element("header/together"),
            "Live collaboration",
            "Start a session and share its code: others draw with you, live.",
            Wait::Next,
        )
        .about("together"),
    ]
}

fn paint3d() -> Vec<Step> {
    use Target::*;
    vec![
        step(Element("region/canvas"), "The 3D view", "Right-click the canvas › More › 3D model… opens the 3D view.", Wait::Model(false))
            .in_ws(Workspace::Draw)
            .about("paint3d"),
        step(Element("paint3d/open"), "A model", "Open a model (OBJ, glTF, GLB or USDZ): its texture is this canvas.", Wait::Model(true))
            .about("paint3d"),
        step(Element("region/canvas"), "Paint on it", "Paint on the model in the 3D view: the canvas changes where the model shows it. Drag off the model to turn it.", Wait::Drew)
            .about("paint3d"),
    ]
}

fn shapes_text() -> Vec<Step> {
    use Target::*;
    vec![
        step(Element("tools/Shape"), "Shapes", "Pick Shape (U).", Wait::Tool(Tool::Shape))
            .in_ws(Workspace::Everything)
            .about("tool.shape"),
        step(Element("canvas/shape-layer"), "Keep it editable", "Turn Shape layer on, and drag out a shape: it stays editable on a layer of its own.", Wait::ShapeLayer)
            .about("tool.shape"),
        step(Element("tools/Text"), "Text", "Pick Text (T), click on the canvas and type. Enter keeps it.", Wait::TextLayer)
            .about("tool.text"),
        step(Element("region/canvas"), "Artboards", "Right-click the canvas › More › Artboards… › New artboard: several pictures in one project.", Wait::Artboards(1))
            .about("artboards"),
    ]
}

fn whats_new() -> Vec<Step> {
    use Target::*;
    vec![
        step(Nothing, "What's new", "The latest additions, one stop each. Next moves on; every one has its own Help card (F1) and a practice task (Help › Practice…).", Wait::Next)
            .in_ws(Workspace::Draw),
        step(Element("header/file/button"), "Sketchbooks and branches", "An endless page for ideas: start page › New › Sketchbook. And File › Versions… › Branches: try another version, compare the two, take the best layers back.", Wait::Next)
            .about("file.sketchbook"),
        step(Element("header/file/button"), "Projects in tabs", "Ctrl+T opens another project in a tab of its own, with its own undo; Ctrl+Tab goes between them.", Wait::Next)
            .about("view.tabs"),
        step(PanelTab("History"), "Change the past", "History › Strokes: pick any old stroke and give it another colour or size. The strokes after it stay on top, as drawn.", Wait::Next)
            .about("start.change-the-past"),
        step(PanelTab("Colour"), "Colour", "A wheel with gamut masks, a mixer pad that mixes like paint, and a colour picked from anywhere on the screen. Right-click the canvas › More › Colour-blind view shows your picture as others see it.", Wait::Next)
            .about("colour.mixer"),
        step(PanelTab("Layer"), "Layers", "Right-click a layer: thick paint (wet oils), screentones for manga, and Align and distribute for several layers at once.", Wait::Next)
            .about("layers.thick-paint"),
        step(Element("region/canvas"), "On the canvas", "Right-click › More › Pose mannequin… gives a figure to draw over. The View menu has the Navigator, a second view and the moodboard; File › Project settings… turns on pixel art.", Wait::Next)
            .about("guides.mannequin"),
        step(Element("header/help/button"), "Drawing review", "Ctrl+Shift+K checks your drawing with maths: off until you turn it on in Settings › Drawing checks. An AI critique is there too, only with your own account or key.", Wait::Next)
            .about("drawing.check"),
        step(Element("header/help/button"), "Help for everything", "Every feature now has a practice task: Help › Practice… has twelve sets. Updates come by themselves (Help › About Krayumi › Check now).", Wait::Next)
            .about("start.practice"),
    ]
}

// ---- practice ----

/// What was done lately, numbered (practice checks it): menu items picked, shortcut keys
/// pressed and actions the engine was asked for, by the keys Help's cards use (`file:Save`,
/// `layer:New group`, `key:bigger`, `act:<action>`).
#[derive(Debug, Clone, Default)]
pub struct Did {
    pub n: u64,
    pub log: std::collections::VecDeque<(u64, String)>,
    /// the windows (of [`WATCHED`]) open at the last look
    open: Vec<&'static str>,
}

/// The windows (and the File menu) whose opening is noted (as `open:<name>`).
pub const WATCHED: &[&str] = &[
    "header/file",
    "dialog/about",
    "dialog/brush-creator",
    "dialog/bug",
    "dialog/crash",
    "dialog/canvas",
    "dialog/cut",
    "dialog/new",
    "dialog/pen-test",
    "dialog/project",
    "dialog/refine",
    "dialog/settings",
    "dialog/gradient",
    "dialog/style",
    "dialog/timelapse",
    "dialog/tours",
    "dialog/practice",
    "dialog/versions",
    "dialog/workspaces",
];

/// How many [`Did`] keeps.
const DID_KEPT: usize = 128;

/// `what` done (a key as Help's cards write where things are).
pub fn did(s: &mut State, what: impl Into<String>) {
    s.did.n += 1;
    let n = s.did.n;
    let what = what.into();
    // (and for a crash report: the last things done)
    crate::crash::note(&what);
    s.did.log.push_back((n, what));
    while s.did.log.len() > DID_KEPT {
        s.did.log.pop_front();
    }
}

/// Whether one of `keys` was done after number `since`.
pub fn did_since(s: &State, since: u64, keys: &[&str]) -> bool {
    s.did.log.iter().any(|(n, k)| {
        *n > since
            && keys.iter().any(|w| match w.strip_suffix('*') {
                Some(start) => k.starts_with(start),
                None => k == w,
            })
    })
}

/// The kind of place a menu is, as Help's cards write it (`canvas`, `layer`…; another menu:
/// its own name).
fn menu_kind(menu: &str) -> &str {
    match menu {
        "header/file" => "file",
        "header/view" => "view",
        "header/help" => "help",
        "header/workspaces" => "workspace",
        "canvas/menu" => "canvas",
        "canvas/selection" => "selection",
        "panel/layer-menu" => "layer",
        "panel/group-menu" => "group",
        "panel/colour-menu" => "colour",
        "panel/palette-menu" => "palette",
        "panel/note-menu" => "note",
        "panel/stage-menu" => "stage",
        "strips/layer-options" => "timeline",
        other => other,
    }
}

/// The menus' picks since the last pass, into what was done (each pass, before the run).
pub fn note_picks(f: &mut Frame, s: &mut State) {
    for (menu, item) in f.take_picks() {
        let kind = menu_kind(&menu).to_string();
        did(s, format!("{kind}:{item}"));
    }
    let open: Vec<&'static str> = WATCHED.iter().copied().filter(|w| f.is_open(w)).collect();
    for w in &open {
        if !s.did.open.contains(w) {
            did(s, format!("open:{w}"));
        }
    }
    s.did.open = open;
}

/// An action as what was done: `act:` and its words (a File item also as `file:`).
pub fn note_action(s: &mut State, a: &Action) {
    let what = match a {
        Action::Undo => "Undo".to_string(),
        Action::Redo => "Redo".to_string(),
        Action::File(x) => format!("File: {x}"),
        Action::NewDrawing => "New drawing".to_string(),
        Action::Play => "Play".to_string(),
        Action::Stop => "Stop".to_string(),
        Action::PreviousFrame => "Previous frame".to_string(),
        Action::NextFrame => "Next frame".to_string(),
        Action::GoToFrame(n) => format!("Go to frame {n}"),
        Action::PreviousDrawing => "Previous drawing".to_string(),
        Action::NextDrawing => "Next drawing".to_string(),
        Action::NewLayer => "New layer".to_string(),
        Action::Other(x) => x.clone(),
    };
    did(s, format!("act:{what}"));
}

/// A practice set: its id, title, and tasks (steps that check the project); its group in
/// the list ([`GROUPS`]), what you can do after it, and whether it's animation's (#1141).
pub struct Set {
    pub id: &'static str,
    pub title: &'static str,
    pub tasks: fn() -> Vec<Step>,
    pub group: usize,
    pub after: &'static str,
    pub animation: bool,
}

/// Practice's groups, in the list's order.
pub const GROUPS: [&str; 3] = ["Basics", "Your tools", "Going further"];

/// The practice sets, in the list's order.
pub const SETS: &[Set] = &[
    Set {
        id: "drawing",
        title: "Drawing basics",
        tasks: practice_drawing,
        group: 0,
        after: "Draw, pick colours and brushes, and undo with confidence.",
        animation: false,
    },
    Set {
        id: "layers",
        title: "Layers",
        tasks: practice_layers,
        group: 0,
        after: "Keep parts of a drawing apart, so each can change on its own.",
        animation: false,
    },
    Set {
        id: "selections",
        title: "Selections",
        tasks: practice_selections,
        group: 1,
        after: "Pick part of a drawing to move, fill or change it.",
        animation: false,
    },
    Set {
        id: "bounce",
        title: "Animate a bounce",
        tasks: practice_bounce,
        group: 2,
        after: "Make a ball bounce: your first animation.",
        animation: true,
    },
    Set {
        id: "timing",
        title: "Timing and the timeline",
        tasks: practice_timing,
        group: 2,
        after: "Time an animation with the timeline and its frames.",
        animation: true,
    },
    Set {
        id: "shapes-text",
        title: "Shapes and text",
        tasks: practice_shapes,
        group: 1,
        after: "Draw clean shapes and add lettering.",
        animation: false,
    },
    Set {
        id: "symmetry",
        title: "Symmetry and guides",
        tasks: practice_symmetry,
        group: 1,
        after: "Draw both halves at once and keep things straight with guides.",
        animation: false,
    },
    Set {
        id: "colour",
        title: "Colour",
        tasks: practice_colour,
        group: 0,
        after: "Mix, keep and swap colours as you paint.",
        animation: false,
    },
    Set {
        id: "cel",
        title: "Cel-shade a character",
        tasks: practice_cel,
        group: 2,
        after: "Colour a character with flat colour and cel shading.",
        animation: false,
    },
    Set {
        id: "review",
        title: "Review notes",
        tasks: practice_review,
        group: 2,
        after: "Leave and answer notes on a shared drawing.",
        animation: true,
    },
    Set {
        id: "artboards-3d",
        title: "Artboards and 3D",
        tasks: practice_boards,
        group: 2,
        after: "Lay out boards and pose 3D models to draw from.",
        animation: true,
    },
    Set {
        id: "getting-around",
        title: "Getting around",
        tasks: practice_around,
        group: 0,
        after: "Zoom, turn and move the canvas without thinking about it.",
        animation: false,
    },
    Set {
        id: "files",
        title: "Files, settings and help",
        tasks: practice_files,
        group: 2,
        after: "Save, export, find settings and ask Help.",
        animation: false,
    },
];

fn task(
    title: &'static str,
    note: &'static str,
    wait: Wait,
    feature: &'static str,
    hint: &'static str,
) -> Step {
    step(Target::Nothing, title, note, wait)
        .about(feature)
        .hint(hint)
}

fn practice_timing() -> Vec<Step> {
    vec![
        task(
            "Three drawings",
            "Draw something on frame 1, then make two more drawings on the next frames (F7).",
            Wait::MoreCels(2),
            "anim.timeline",
            "F7 makes a blank keyframe on the next frame.",
        )
        .in_ws(Workspace::Animate),
        task(
            "The sheet",
            "Open the Sheet tab: the exposure sheet of the cut.",
            Wait::OpenedTab("Sheet"),
            "anim.sheet",
            "The Sheet tab is in the panel on the right.",
        ),
        task(
            "Step through",
            "Go to the next frame and back (the arrow keys, or , and .).",
            Wait::FrameMoved,
            "anim.frames",
            "Click a frame number on the timeline too.",
        ),
        task(
            "Hold it",
            "Hold a drawing one frame longer (F5), or put the layer on twos.",
            Wait::Did(&[
                "key:extend-frame",
                "key:remove-frame",
                "act:Extend frame",
                "act:Extend hold",
                "act:Remove frame",
                "act:Set hold: *",
                "act:Set holds: *",
                "timeline:All on ones",
                "timeline:All on twos",
                "timeline:All on threes",
            ]),
            "anim.holds",
            "Right-click the layer's name on the timeline › All on twos.",
        ),
        task(
            "Copy frames",
            "Copy some frames and paste them further on.",
            Wait::Did(&[
                "key:copy-frames",
                "key:paste-frames",
                "key:duplicate-frames",
                "act:Copy frames",
                "act:Paste frames",
                "act:Duplicate frames",
            ]),
            "anim.copy",
            "Alt+C copies the frame, Alt+V pastes.",
        ),
        task(
            "Keys and breakdowns",
            "Mark a drawing as a key (Shift+K).",
            Wait::Did(&["key:mark-kind", "act:Mark*"]),
            "anim.marks",
            "Press Shift+K again to change it to a breakdown.",
        ),
        task(
            "Flip",
            "Flip between this drawing and the one before (hold the flip key).",
            Wait::Did(&["key:flip", "key:flip-keys", "act:Flip", "act:Flip keys"]),
            "anim.flip",
            "Look up the flip keys in Settings › Keyboard shortcuts.",
        ),
        task(
            "A marker",
            "Add a marker on the timeline.",
            Wait::Did(&["key:add-marker", "act:Add a marker", "act:Add a marker now"]),
            "anim.markers",
            "Right-click the frame ruler › Add a marker.",
        ),
        task(
            "The light table",
            "Pin this frame to the light table, then go to another one.",
            Wait::Did(&["key:pin-frame", "act:Pin this frame"]),
            "anim.light-table",
            "The pin key is in Settings › Keyboard shortcuts.",
        ),
        task(
            "A static layer",
            "Make a layer static: one drawing the whole cut long.",
            Wait::Did(&[
                "timeline:Static: one drawing all cut long",
                "timeline:Cel layer: a drawing per exposure",
            ]),
            "anim.layer-kinds",
            "Right-click the layer's name on the timeline › Static.",
        ),
        task(
            "Stages",
            "Give a layer a stage (rough, clean, colour…).",
            Wait::Did(&["stage:*", "layer:Stage*", "act:Stage: *"]),
            "anim.stages",
            "Right-click a layer › Stage.",
        ),
        task(
            "Lock it",
            "Lock a layer so it can't be painted on.",
            Wait::Locked,
            "anim.lock",
            "Right-click the layer's name on the timeline › Lock layer, or its lock in the Layer tab.",
        ),
        task(
            "Motion keys",
            "Move a layer across the screen with two motion keys.",
            Wait::Did(&["layer:Motion keys…"]),
            "anim.motion",
            "Right-click a layer › Motion keys….",
        ),
        task(
            "Timing curves and paths",
            "Give a slide a slow start and a fast finish on its timing curve, or bend its path into an arc on the canvas.",
            Wait::MotionShaped,
            "anim.motion-curves",
            "Right-click a layer › Motion keys…, set two keys, then drag the curve's handles or the path on the canvas.",
        ),
        task(
            "Record motion live",
            "Record a layer's movement live: switch on Record live, press Play and move it with the pen.",
            Wait::MotionLive,
            "anim.motion-live",
            "Right-click a layer › Motion keys…, switch on Record live, press Play, then hold the pen on the canvas and move.",
        ),
        task(
            "Lip-sync",
            "Open Lip-sync on a sound.",
            Wait::Did(&["act:Lip-sync: open *"]),
            "sound.lipsync",
            "Import a sound, then press the mouth icon on its row of the timeline.",
        ),
        task(
            "Scratch dialogue",
            "Right-click the timeline's ruler › Record sound here…, record a line, then play it back.",
            Wait::Did(&["act:Record: stop", "act:Record: toggle"]),
            "sound.record",
            "Pick your microphone, check the Level meter moves, then Record (R) and Stop (R or Space).",
        ),
        task(
            "Drawing library",
            "Open the drawing library from a frame on the timeline.",
            Wait::Did(&["act:Drawing library…"]),
            "anim.library",
            "Right-click a frame on the timeline › Drawing library….",
        ),
        task(
            "Timesheets",
            "Open the Timesheets window.",
            Wait::Did(&["act:Timesheets…"]),
            "anim.timesheets",
            "Right-click the Cut tray on the timeline › Timesheets….",
        ),
        task(
            "Reference video",
            "Put a reference video under the drawing and change how it looks or where it starts.",
            Wait::Did(&[
                "act:Reference video: opacity *",
                "act:Reference video: tint *",
                "act:Reference video: offset *",
                "act:Reference video: here",
            ]),
            "anim.video-ref",
            "Right-click the timeline's ruler › Reference video from a file…, then change its look or its start.",
        ),
        task(
            "Animated clips",
            "Make an animated clip from some frames and place it.",
            Wait::Did(&["act:Clips: place *"]),
            "anim.clips",
            "Pick frames on the timeline, right-click › Animated clips…, Make clip, then Place.",
        ),
        task(
            "Camera shake",
            "Put an impact shake on a cut and play it.",
            Wait::Did(&["act:Shake: apply"]),
            "anim.camera-shake",
            "Right-click a cut › Camera shake…, pick Impact, then Apply.",
        ),
        task(
            "In-betweens",
            "Make in-betweens between two keys and accept one.",
            Wait::Did(&["act:In-betweens: accept *"]),
            "anim.inbetweens",
            "Draw two keys, right-click the first › In-betweens…, Make in-betweens, then Accept one on the strip.",
        ),
        task(
            "Smear it",
            "Make a smear behind a fast drawing.",
            Wait::Did(&["act:Smear: make"]),
            "anim.smear",
            "Show the drawing after a fast move, right-click it on the timeline › Smear and motion blur…, then Make.",
        ),
        task(
            "Camera moves",
            "Lay a camera move on a cut and play it.",
            Wait::Did(&["act:Camera: preset *"]),
            "anim.camera-moves",
            "Right-click a cut › Camera moves…, pick Pan right (or Truck in), then press Play.",
        ),
        task(
            "Finish a cut",
            "Give a cut a look, and make the glow brighter.",
            Wait::Did(&["act:Finish: glow *"]),
            "anim.finishing",
            "Right-click a cut › Finishing…, pick Night or Magic, then press + beside Glow.",
        ),
        task(
            "Grade a cut",
            "Make a cut warmer with the grade.",
            Wait::Did(&["act:Finish: warmth *"]),
            "anim.grade",
            "Right-click a cut › Finishing…, pick the Grade tab, then press + beside Cool – warm.",
        ),
        task(
            "Let it snow",
            "Draw a line, then make snow fall from it with Particles… and play it.",
            Wait::Did(&["act:Particles: make"]),
            "anim.particles",
            "Right-click a cut › Particles…, pick Snow, choose Your last stroke under Comes from, then Make.",
        ),
        task(
            "Shot board",
            "Open the shot board and change a cut's status.",
            Wait::Did(&["act:Shots: status*"]),
            "anim.shot-board",
            "Right-click a cut › Shot board…, click a card, then pick a status under the board.",
        ),
        task(
            "Due dates",
            "Give a cut a due date on the shot board.",
            Wait::Did(&["act:Shots: due*"]),
            "anim.production",
            "Right-click a cut › Shot board…, click a card, type a date like 2027-03-01 in Due, then click away.",
        ),
        task(
            "Pose test",
            "Play a pose test with keys only.",
            Wait::Did(&["act:Play poses: 2"]),
            "anim.pose-test",
            "Mark some cels Key, then Play menu › Pose test › Keys only, and press Play.",
        ),
        task(
            "Fast playback",
            "Play a cut at half quality.",
            Wait::Did(&["act:Play quality: 1"]),
            "anim.fast-playback",
            "Play menu › Playback quality › Half quality, then press Play.",
        ),
        task(
            "Animated title",
            "Animate a title: type a text, then right-click its layer › Animate title… and Apply.",
            Wait::Did(&["act:Title: apply"]),
            "anim.titles",
            "Type a text with the Text tool, right-click its layer › Animate title…, pick Title card, then Apply.",
        ),
        task(
            "Colour labels",
            "Give a layer a colour label, then show only that label's rows.",
            Wait::Did(&["act:Label: show *"]),
            "layers.colour-labels",
            "Right-click a layer › Colour label…, click a swatch, then Show only on its row.",
        ),
        task(
            "Frame rate, keeping the timing",
            "Change the frame rate keeping the timing (Project settings › Keep the timing).",
            Wait::Did(&["act:Frame rate: keep *"]),
            "anim.frame-rate",
            "File › Project settings…, turn on Keep the timing, pick a rate, then Change to N fps.",
        ),
        task(
            "Review burn-in",
            "Turn on Review burn-in in Export.",
            Wait::Did(&["act:Export: burn-in on"]),
            "file.burn-in",
            "Press Export at the top right, then turn on Review burn-in.",
        ),
        task(
            "Hand off to an editor",
            "Open Hand off to an editor from the Cut tray.",
            Wait::Did(&["act:Hand off to an editor…"]),
            "scenes.hand-off",
            "Right-click the Cut tray on the timeline › Hand off to an editor….",
        ),
        task(
            "Walk cycle",
            "Open the walk-cycle helper on a walk and apply it.",
            Wait::Did(&["act:Walk: apply"]),
            "anim.walk-cycle",
            "Pick a walk's frames on the timeline, right-click › Walk cycle…, then Apply.",
        ),
        task(
            "Track a point",
            "With a reference video (Reference video…), right-click a layer's frames › Track a point…, click a spot on the picture, Track, then Apply: the layer follows it.",
            Wait::Did(&["act:Track: apply"]),
            "anim.track-point",
            "The layer you right-clicked is the one that moves; pick another under Moves.",
        ),
        task(
            "Pencil test",
            "Right-click the cut in the Cut tray › Pencil test…, put a drawing under the webcam and press Enter; shoot a few, then Play.",
            Wait::Did(&["act:Pencil test: capture"]),
            "anim.pencil-test",
            "No webcam? An IP-camera app on your phone gives an address to type in.",
        ),
        task(
            "Re-time a range",
            "Pick some frames (Shift+click) and re-time them to a new length.",
            Wait::Did(&["act:Re-time: *"]),
            "anim.retime",
            "Click a cel, Shift+click a later one, then drag the coral tab at the end of the picked frames (or right-click › Re-time…).",
        ),
        task(
            "Timing chart",
            "Mark two drawings as keys, right-click the first › Timing chart…, pick Ease in (or drag a tick), and click Set chart.",
            Wait::Did(&["act:Timing chart: *"]),
            "anim.timing-chart",
            "Right-click a drawing on the timeline › Mark the drawing › Key, for two drawings a few frames apart.",
        ),
        task(
            "Paper animation",
            "Open the Paper animation window.",
            Wait::Did(&["act:Import paper animation…"]),
            "anim.paper",
            "Right-click the Cut tray on the timeline › Import paper animation….",
        ),
        task(
            "Bones",
            "Open Bones on a cel layer with a drawing.",
            Wait::Did(&["act:Bones…"]),
            "anim.bones",
            "Right-click a layer's name on the timeline › Bones….",
        ),
        task(
            "Springs",
            "Make a bone springy in the Bones card's Springs tab.",
            Wait::Did(&["act:Bones: spring *"]),
            "anim.springs",
            "Right-click a layer's name on the timeline › Bones…, draw two joined bones, then Springs › click the second › Bone is springy.",
        ),
        task(
            "Limbs and planted feet",
            "Plant a bone's end in the Bones card's Pose tab.",
            Wait::Did(&["act:Bones: plant *"]),
            "anim.limbs",
            "Right-click a layer's name on the timeline › Bones…, draw a bone, then Pose › click its end › Plant this bone's end here.",
        ),
        task(
            "Correct a joint",
            "Correct a joint's shape in the Bones card.",
            Wait::Did(&["act:Bones: fix-joint *"]),
            "anim.joint-shapes",
            "Right-click a layer's name on the timeline › Bones…, draw two joined bones, then Pose › drag the second bone's end so it bends › Correct the shape where it bends.",
        ),
        task(
            "Wind",
            "Turn on Wind in the Bones card's Springs tab.",
            Wait::Did(&["act:Bones: wind *"]),
            "anim.wind",
            "Right-click a layer's name on the timeline › Bones…, make a bone springy in Springs, then turn on Wind.",
        ),
        task(
            "Live performance",
            "Go live with a character that follows your voice.",
            Wait::Did(&["act:Perform: live on"]),
            "anim.live",
            "Give a rigged character a slider (Bones › Sliders), right-click its layer's name › Perform live…, set the slider to follow Your voice, then Go live.",
        ),
        task(
            "Living lines",
            "Boil a held drawing.",
            Wait::Did(&["act:Boil: apply *"]),
            "anim.boil",
            "Right-click a drawing held for a few frames › Boil… › Boil it.",
        ),
        task(
            "Pose sliders",
            "Save a pose on a slider in the Bones card's Sliders tab.",
            Wait::Did(&["act:Bones: slider pose *"]),
            "anim.pose-sliders",
            "Right-click a layer's name on the timeline › Bones…, draw the bones, then Sliders › + Slider › Make poses for it › pose the bones › Save the pose here.",
        ),
        task(
            "Reuse an animation",
            "Save a rig's keys as an animation in the Bones card's Pose tab.",
            Wait::Did(&["act:Bones: cycle save*"]),
            "anim.reuse",
            "Right-click a layer's name on the timeline › Bones…, key a pose on two frames, then Pose › Save the keys as an animation.",
        ),
        task(
            "Breakdowns",
            "Key a breakdown between two keys in the Bones card's Pose tab.",
            Wait::Did(&["act:Bones: breakdown *"]),
            "anim.breakdown",
            "Right-click a layer's name on the timeline › Bones…, key a pose on two frames, go to a frame between them, then Pose › Dip › Key the breakdown here.",
        ),
        task(
            "Deformers",
            "Add a deformer in the Bones card's Bend tab.",
            Wait::Did(&["act:Bones: deform new *"]),
            "anim.deformers",
            "Right-click a layer's name on the timeline › Bones… › Bend › + Envelope (or + Curve, then click along a limb and Finish the curve).",
        ),
        task(
            "Parent layers",
            "Give a layer a parent in the Motion card's Parent tab.",
            Wait::Did(&["act:Motion: parent *"]),
            "anim.parents",
            "Layers menu › Motion keys… › Parent › click Parent until it names another layer.",
        ),
        task(
            "Animation coach",
            "Run the animation coach on a layer you animated.",
            Wait::Did(&["act:Animation coach…"]),
            "anim.coach",
            "Right-click a layer's name on the timeline › Animation coach….",
        ),
        task(
            "Find beats",
            "Open Find beats on a sound.",
            Wait::Did(&["act:Beats: open *"]),
            "sound.beats",
            "Import some music, then press the metronome icon on its row of the timeline.",
        ),
        task(
            "Mix the sound",
            "Open the Sound mixer and change a sound's level, fade or keys.",
            Wait::Did(&["act:Sound mix: *"]),
            "sound.mixer",
            "Click the faders icon on a sound's row of the timeline, then drag its level or a fade.",
        ),
        task(
            "Cuts",
            "Open a cut's settings.",
            Wait::Did(&["open:dialog/cut"]),
            "scenes.cuts",
            "Right-click the Scene or Cut tray on the timeline › Cut settings….",
        ),
        task(
            "Transitions",
            "Give a cut a transition into the next one.",
            Wait::Did(&["act:Cut op: transition *"]),
            "scenes.transitions",
            "Make a second cut, then right-click the first in the Cut tray › Into the next cut › Dissolve.",
        ),
        task(
            "Storyboard",
            "Open the Storyboard window.",
            Wait::Did(&["act:Storyboard…"]),
            "scenes.storyboard",
            "Right-click the Cut tray on the timeline › Storyboard….",
        ),
    ]
}

fn practice_files() -> Vec<Step> {
    vec![
        task(
            "Batch export",
            "Open the Batch export window.",
            Wait::Did(&["act:Batch export…"]),
            "file.batch-export",
            "Right-click the Cut tray on the timeline › Batch export….",
        ),
        task(
            "Your projects in folders",
            "On the start page, make a folder in Your projects, then drag a project onto it.",
            Wait::Did(&["gallery:moved"]),
            "start.gallery",
            "The start page is under File › Start page. New folder is beside Sort; then drag a project's picture onto the folder.",
        ),
        task(
            "A new project",
            "Open New project and see the sizes on offer.",
            Wait::Did(&["file:New…", "key:new", "open:dialog/new"]),
            "file.new",
            "File › New… (Ctrl+N).",
        ),
        task(
            "If it ever crashes",
            "Open Help › Crash reports… to see what Krayumi keeps if it closes unexpectedly.",
            Wait::Did(&["open:dialog/crash"]),
            "file.crash",
            "It's near the bottom of the Help menu, above About Krayumi.",
        ),
        task(
            "A replay",
            "Open Replays from the Help menu.",
            Wait::Did(&["act:Replays…"]),
            "file.replay",
            "Help › Replays….",
        ),
        task(
            "Games and the web",
            "Open For games and the web from the Export window.",
            Wait::Did(&["act:Game export…"]),
            "file.games",
            "Export (Ctrl+E) › For games and the web….",
        ),
        task(
            "Open",
            "Open the Open window (Ctrl+O); cancel it if you like.",
            Wait::Did(&["file:Open…", "key:open"]),
            "file.open",
            "File › Open….",
        ),
        task(
            "Save",
            "Save the project (Ctrl+S).",
            Wait::Did(&["file:Save", "file:Save as…", "key:save", "key:save-as"]),
            "file.save",
            "File › Save.",
        ),
        task(
            "Versions",
            "Look at the project's versions.",
            Wait::Did(&["open:dialog/versions"]),
            "file.versions",
            "File › Versions… shows once the project is saved (the task before).",
        ),
        task(
            "Import",
            "Import a picture.",
            Wait::Did(&["file:Import…", "key:import"]),
            "file.import",
            "File › Import… (Ctrl+I), or drop a picture on the canvas.",
        ),
        task(
            "A linked picture",
            "Place a linked picture: it's read again when the file changes.",
            Wait::Did(&["file:Place linked picture…"]),
            "file.linked",
            "File › Place linked picture….",
        ),
        task(
            "Frames from files",
            "Bring in an image sequence or a video's frames.",
            Wait::Did(&["file:Image sequence…", "file:Video frames…"]),
            "file.sequence",
            "File › Image sequence….",
        ),
        task(
            "A copy for Procreate",
            "Save a copy of the project as a .procreate.",
            Wait::Did(&["file:Save a copy as Procreate…"]),
            "file.procreate",
            "File › Save a copy as Procreate….",
        ),
        task(
            "A PDF page or a GIF",
            "Bring in a page of a PDF, or an animated GIF's frames.",
            Wait::Did(&["import:pdf", "import:gif"]),
            "file.pdf-gif",
            "File › Import… and pick a PDF or a GIF, or drop one on the window.",
        ),
        task(
            "Export",
            "Export this frame as a PNG.",
            Wait::Did(&["file:Export…", "act:File: Export…"]),
            "file.export",
            "File › Export… (Ctrl+E).",
        ),
        task(
            "Post to the community",
            "Open Post to the community.",
            Wait::Did(&["file:Post to the community…"]),
            "file.post",
            "File › Post to the community….",
        ),
        task(
            "The monthly challenge",
            "On the start page, open Community › Challenge.",
            Wait::Did(&["hub:challenge"]),
            "start.challenge",
            "Community is in the start page's side menu; Challenge is its last tab.",
        ),
        task(
            "The start page",
            "Open the start page and visit Practice in its side menu.",
            Wait::Did(&["hub:practice"]),
            "start.hub",
            "The coral mark, top left, then Practice in the side menu.",
        ),
        task(
            "Resources",
            "Open Resources, then a pack's page.",
            Wait::Did(&["hub:pack"]),
            "start.resources",
            "Start page › Resources › click a pack's picture.",
        ),
        task(
            "My Library",
            "Open My Library and show only Official packs.",
            Wait::Did(&["hub:official"]),
            "start.library",
            "Start page › My Library › Official.",
        ),
        task(
            "A pack's page",
            "Open a pack's own page.",
            Wait::Did(&["hub:pack"]),
            "start.pack",
            "Click a pack in Resources, My Library or the Hub.",
        ),
        task(
            "Community",
            "Open Community and go to the next post.",
            Wait::Did(&["hub:next post"]),
            "start.community",
            "Start page › Community, then Down (or drag the post up).",
        ),
        task(
            "Post your work",
            "Open Post your work.",
            Wait::Did(&["hub:post your work"]),
            "start.post",
            "Start page › Community › + Post your work.",
        ),
        task(
            "Notifications",
            "Open the bell.",
            Wait::Did(&["hub:bell"]),
            "start.bell",
            "The bell, top right of the start page.",
        ),
        task(
            "Share link",
            "Open Share link.",
            Wait::Did(&["file:Share link…"]),
            "file.share-link",
            "File › Share link….",
        ),
        task(
            "Cloud projects",
            "Open Cloud projects.",
            Wait::Did(&["file:Cloud projects…"]),
            "file.cloud",
            "File › Cloud projects….",
        ),
        task(
            "A film of the drawing",
            "Open Film of the drawing.",
            Wait::Did(&["file:Film of the drawing…"]),
            "file.film",
            "File › Film of the drawing….",
        ),
        task(
            "Actions",
            "Open Actions.",
            Wait::Did(&["file:Actions…"]),
            "file.actions",
            "File › Actions….",
        ),
        task(
            "Actions on a folder",
            "Play an action on a folder of pictures from File › Actions….",
            Wait::Did(&["actions:folder"]),
            "file.actions-folder",
            "Record an action first, then On a folder of pictures… under it, and pick a folder.",
        ),
        task(
            "Keys for actions",
            "Give an action a key in File › Actions…, then press it.",
            Wait::Did(&["actions:key"]),
            "file.action-keys",
            "Record an action first, then Give it a key… under it, press a key, and press it again with the window closed.",
        ),
        task(
            "Project settings",
            "Open the project's settings.",
            Wait::Did(&["open:dialog/project"]),
            "file.project-settings",
            "File › Project settings….",
        ),
        task(
            "Redraw",
            "Open Redraw at a higher resolution and see which layers redraw.",
            Wait::Did(&[
                "act:Redraw at a higher resolution…",
                "file:Redraw at a higher resolution…",
            ]),
            "file.redraw",
            "File › Redraw at a higher resolution….",
        ),
        task(
            "Canvas size",
            "Open Canvas size and look at the anchor.",
            Wait::Did(&["open:dialog/canvas"]),
            "canvas.size",
            "File › Canvas size….",
        ),
        task(
            "Report a bug",
            "Open the bug report (you don't have to send it).",
            Wait::Did(&["open:dialog/bug"]),
            "file.bug",
            "The bug button is at the top right of the window.",
        ),
        task(
            "Where Quit is",
            "Open the File menu: Quit is at its foot (Ctrl+Q). Close the menu again.",
            Wait::Did(&["open:header/file"]),
            "file.quit",
            "File is at the top left of the window.",
        ),
        task(
            "Settings",
            "Open Settings (Ctrl+,).",
            Wait::Did(&["open:dialog/settings"]),
            "settings",
            "File › Settings….",
        ),
        task(
            "Shortcuts",
            "Look at the keyboard shortcuts in Settings.",
            Wait::SettingsAt(3),
            "settings.shortcuts",
            "Help › Keyboard shortcuts….",
        ),
        task(
            "Reduce motion",
            "In Settings › General, turn Reduce motion on (and off again if you like).",
            Wait::ReduceMotion,
            "settings.startup",
            "File › Settings… › General.",
        ),
        task(
            "Drawing checks",
            "Open Settings › Drawing checks.",
            Wait::SettingsAt(7),
            "settings.drawing-checks",
            "File › Settings… › Drawing checks.",
        ),
        task(
            "Account",
            "Open Settings › Account.",
            Wait::SettingsAt(8),
            "settings.account",
            "File › Settings… › Account.",
        ),
        task(
            "Your subscription",
            "Open Settings › Account and find your subscription.",
            Wait::SettingsAt(8),
            "settings.subscription",
            "File › Settings… › Account, under the link to your krayumi.com account.",
        ),
        task(
            "Content packs",
            "Open Settings › Account, where your subscription brings its content packs.",
            Wait::SettingsAt(8),
            "settings.content-packs",
            "File › Settings… › Account; then each kind where it belongs (Colour's Mask menu, Starters…).",
        ),
        task(
            "Grid round the canvas",
            "Open Settings › General and switch Grid round the canvas off and on again.",
            Wait::SettingsAt(0),
            "settings.desk-grid",
            "File › Settings… › General, under Around the canvas.",
        ),
        task(
            "Looks",
            "Open Settings › General and find Colour scheme, Behind the page and Paper look.",
            Wait::SettingsAt(0),
            "settings.looks",
            "File › Settings… › General, under Theme.",
        ),
        task(
            "Sync with your other computers",
            "Open Settings › Account and find Your other computers.",
            Wait::SettingsAt(8),
            "settings.sync",
            "File › Settings… › Account, under your subscription (shown when subscribed).",
        ),
        task(
            "What subscribers get",
            "Open Settings › Account and find Get new betas early.",
            Wait::SettingsAt(8),
            "settings.supporter",
            "File › Settings… › Account, under your subscription (shown when subscribed).",
        ),
        task(
            "Features",
            "Open Settings › Features.",
            Wait::SettingsAt(9),
            "settings.features",
            "File › Settings… › Features, above Plugins.",
        ),
        task(
            "Export as SVG",
            "Export the picture as an SVG with File › Export as SVG….",
            Wait::Did(&["file:Export as SVG…"]),
            "file.svg",
            "File › Export as SVG…, then choose where to save it.",
        ),
        task(
            "Export for screens",
            "Export the picture at 1×, 2× and 3× with File › Export for screens….",
            Wait::Did(&["file:screens"]),
            "file.screens",
            "File › Export for screens…, then Export… and name the files.",
        ),
        task(
            "Scripts",
            "Add the sample script in Settings › Plugins, then run it from File › Scripts.",
            Wait::ScriptRun,
            "settings.scripts",
            "File › Settings… › Plugins › Add the sample script, then File › Scripts › Number the layers.",
        ),
        task(
            "Plugins",
            "Add the sample plugin in Settings › Plugins and switch it on.",
            Wait::Did(&["plugin:on"]),
            "settings.plugins",
            "File › Settings… › Plugins › Add the sample, then its On switch and Allow and switch on.",
        ),
        task(
            "Action plugins",
            "Add the sample action in Settings › Plugins, switch it on and run it from File › Scripts.",
            Wait::Did(&["plugin:action-ran"]),
            "settings.action-plugins",
            "File › Settings… › Plugins › Add the sample action, switch it On, then File › Scripts › Show every layer.",
        ),
        task(
            "Signed plugins",
            "Add a plugin in Settings › Plugins and read whether it's signed.",
            Wait::Did(&["plugin:added"]),
            "settings.signed-plugins",
            "File › Settings… › Plugins › Add a plugin… (or a sample), then read the line under it.",
        ),
        task(
            "Interface",
            "Open Settings › Features: the extras you can switch on or off.",
            Wait::SettingsAt(9),
            "settings.interface",
            "Actions (the project's name, top left) › Prefs › All settings › Features.",
        ),
        task(
            "Simple mode",
            "Switch to Simple mode with the header's switch, then back to Studio.",
            Wait::Did(&["mode:studio"]),
            "settings.simple-mode",
            "Simple | Studio, left of Undo in the header.",
        ),
        task(
            "Pen test",
            "Open the Pen test and draw in it.",
            Wait::Did(&["open:dialog/pen-test"]),
            "settings.pen-test",
            "The start page has Pen test (File › Start page).",
        ),
        task(
            "About",
            "Open About Krayumi.",
            Wait::Did(&["open:dialog/about"]),
            "start.about",
            "Help › About Krayumi.",
        ),
        task(
            "Suggest a feature",
            "Open the ideas board from Help › Suggest a feature….",
            Wait::Did(&["help:Suggest a feature…"]),
            "start.ideas",
            "Help › Suggest a feature…: it opens in your browser.",
        ),
        task(
            "Updates",
            "In About Krayumi, press Check now.",
            Wait::UpdateChecked,
            "settings.updates",
            "Help › About Krayumi › Check now.",
        ),
        task(
            "Command palette",
            "Press Ctrl+Space, type gaus and press Enter: Gaussian blur opens on your layer.",
            Wait::Did(&["act:Adjustments: gaussian"]),
            "start.command-palette",
            "Ctrl+Space anywhere in the studio.",
        ),
        task(
            "Swipe to find",
            "Open Quick find, bring up its on-screen keyboard and swipe a word across the letters.",
            Wait::Did(&["palette:swiped"]),
            "start.quick-find-keyboard",
            "Ctrl+Space, then the keyboard button at the right of the pill.",
        ),
        task(
            "Help",
            "Open Help from the Help menu and search for a tool.",
            Wait::Did(&["help:Help…"]),
            "start.help",
            "Help › Help… (F1).",
        ),
        task(
            "Guide mode",
            "Turn on guide mode and point at the bug button.",
            Wait::Guide,
            "start.guide",
            "Help › Guide mode (Shift+F1).",
        ),
        task(
            "Tours",
            "Open the list of tours (you can take one later).",
            Wait::Did(&["open:dialog/tours"]),
            "start.tours",
            "Help › Take a tour….",
        ),
        task(
            "A drill",
            "Open Drills, start any drill, copy its target and score the round.",
            Wait::DrillRound,
            "start.drills",
            "Help › Drills and lessons… › Start, then Done: score it in the card.",
        ),
        task(
            "A warm-up",
            "Play a warm-up to the end: a few timed rounds in a row, then the summary.",
            Wait::WarmedUp,
            "start.warmup",
            "Warm up on the start page, or Help › Drills and lessons… › Start the warm-up.",
        ),
        task(
            "Draw from a picture",
            "Draw today's picture (or a timed drawing) and score it.",
            Wait::PictureRound,
            "start.pictures",
            "Help › Drills and lessons… › Pictures › Draw today's picture, then Done: score it in the card.",
        ),
        task(
            "Coach mode",
            "Coach yourself through a picture and draw one stroke the coach calls good.",
            Wait::Coached,
            "start.coach",
            "Help › Coach me through a drawing… › Start beside a layer with a drawing, then draw the coral line.",
        ),
        task(
            "A lesson",
            "Open a lesson in Drills and lessons › Lessons and read it.",
            Wait::LessonRead,
            "start.lessons",
            "Help › Drills and lessons… › Lessons › Read.",
        ),
        task(
            "Practice",
            "Open the list of practice sets.",
            Wait::Did(&["open:dialog/practice"]),
            "start.practice",
            "Help › Practice….",
        ),
    ]
}

fn practice_drawing() -> Vec<Step> {
    vec![
        task(
            "A line",
            "Pick the Brush and draw a wavy line.",
            Wait::Drew,
            "tool.brush",
            "The Brush is the first tool on the rail (B).",
        )
        .in_ws(Workspace::Draw),
        task(
            "Rub it out",
            "Pick the Eraser and rub part of it away.",
            Wait::Tool(Tool::Eraser),
            "tool.eraser",
            "The Eraser is just under the Brush (E).",
        ),
        task(
            "Change an old stroke",
            "Draw three crossing strokes. Then open History › Strokes, pick the first one and give it another colour or size: the later strokes stay on top, as drawn.",
            Wait::PastChanged,
            "start.change-the-past",
            "History is the last tab of the panel; Strokes is beside Steps at its top.",
        ),
        task(
            "Anime proportions",
            "Draw a face, open Drawing review, pick Teen and mark the face: fix what it finds.",
            Wait::Proportions,
            "drawing.proportions",
            "Help › Drawing review › Proportions › Mark the face, then tap the points it asks for.",
        ),
        task(
            "Check your drawing",
            "Turn on Check with maths (Settings › Drawing checks), draw two circles that just touch, then press Ctrl+Shift+K.",
            Wait::Checked,
            "drawing.check",
            "The card beside the canvas lists what to fix; the numbered rings show where.",
        ),
        task(
            "Fill a shape",
            "Draw a closed shape and fill it with the Fill.",
            Wait::Tool(Tool::Fill),
            "tool.fill",
            "Pick Fill (G), then click inside your shape.",
        ),
        task(
            "A new colour",
            "Pick another colour and draw with it.",
            Wait::Colour,
            "colour.palettes",
            "Tap the colour circle at the top right, then a colour in its card.",
        ),
        task(
            "Leaves in one stroke",
            "Pick the Leaves image hose in the Brushes tab and paint a branch of leaves.",
            Wait::Hosed,
            "brushes.image-hose",
            "The Image hose row is at the top of the Brushes tab.",
        ),
        task(
            "An animated brush",
            "Draw two or more frames on a cel layer, then right-click them › Make an animated brush from these frames.",
            Wait::Did(&["act:Make an animated brush from these frames"]),
            "brushes.animated-brush",
            "Or try the Fluttering leaves hose that comes with the app, on a cel layer, and play.",
        ),
        task(
            "A room to draw in",
            "Open View › 3D scene…, add a room and a chair, and lay it down as a guide.",
            Wait::Did(&["act:3D scene: lay down"]),
            "guides.scene3d",
            "3D scene… is in the View menu.",
        ),
        task(
            "Paint that runs",
            "Paint a wash with a Keeps flowing brush, tilt the canvas so it runs, then Dry now.",
            Wait::Did(&["act:Live paint: dry now"]),
            "brush.live",
            "Keeps flowing is on the brush creator's Watercolour page; the bar shows while paint is wet.",
        ),
        task(
            "Draw over a pose",
            "Open Pose mannequin, pick a pose, drag a joint, Place as guide, then draw a figure over it on a new layer.",
            Wait::Posed,
            "guides.mannequin",
            "Right-click the canvas › More › Pose mannequin….",
        ),
        task(
            "Pose up close",
            "Pop out Pose mannequin, zoom in on a hand or the head (Zoom to joint, or scroll), drag a joint there, then Place as guide and draw over it on a new layer.",
            Wait::PoseRoom,
            "guides.pose-room",
            "Right-click the canvas › More › Pose mannequin… › Pop out.",
        ),
        task(
            "Both sides",
            "In Pose mannequin, raise one arm, then Copy to the other arm or Mirror the pose. Place as guide and draw over it on a new layer.",
            Wait::BothSides,
            "guides.pose-undo-mirror",
            "Click a joint on the arm: Copy to the… arm is beside its name in the Pose tab; Mirror is at the picture's top left.",
        ),
        task(
            "Turn the head",
            "In Pose mannequin, click the dot at the top of the head and drag the green ring to turn the head, then its blue ring to tilt it. Place as guide and draw a head over it on a new layer.",
            Wait::Ringed,
            "guides.pose-rings",
            "Click the white dot at the top of the head: the head's rings appear round it.",
        ),
        task(
            "Crouch",
            "In Pose mannequin, turn on Move hands & feet and drag the hips down to crouch. Place as guide and draw a crouching figure over it on a new layer.",
            Wait::Reached,
            "guides.pose-reach",
            "Move hands & feet is at the bottom left of the mannequin's picture; then drag the dot at the hips.",
        ),
        task(
            "Make a fist",
            "In Pose mannequin, click a hand's tip, then Fist (or drag Curl). Place as guide and draw the hand over it on a new layer.",
            Wait::Fisted,
            "guides.pose-fingers",
            "The hand's tip is the dot at the knuckles; its poses replace the body's in the Pose tab.",
        ),
        task(
            "Pose on the side",
            "Open Pose mannequin in its own window (Own window), pose there, Place as guide, then draw over it on a new layer in the main window.",
            Wait::Windowed,
            "guides.pose-window",
            "Own window is at the top of the Pose mannequin card.",
        ),
        task(
            "A chibi",
            "In Pose mannequin's Figure tab, pick Chibi 2.5, Place as guide, then draw a chibi over it on a new layer.",
            Wait::Chibi,
            "guides.anime-proportions",
            "Right-click the canvas › More › Pose mannequin… › Figure tab › Anime › Chibi 2.5.",
        ),
        task(
            "Pixel by pixel",
            "Turn on Pixel art (File › Project settings…) and draw a small sprite.",
            Wait::PixelArt,
            "drawing.pixel-art",
            "Zoom in a lot: the pixel grid shows, and each click is one pixel.",
        ),
        task(
            "Pick a colour",
            "Pick a colour from your drawing with the Eyedropper, then paint with it.",
            Wait::Tool(Tool::Eyedropper),
            "tool.eyedropper",
            "Tap Tools at the top right, then the Eyedropper, and tap a colour you painted (or press I).",
        ),
        task(
            "Snap a box",
            "Draw a rectangle and hold still until it snaps, make it a Square and back, then a Box.",
            Wait::Did(&["act:Shape: solid"]),
            "drawing.quickshape",
            "Keep the pen on the canvas at the end of the stroke until the ring round the tip fills; the Edit shape bar shows beside the shape.",
        ),
        task(
            "Turn a box in 3D",
            "Snap a rectangle, make it a Box, tap Move, then drag across the box to turn it round.",
            Wait::Did(&["act:Shape: solid", "act:Shape: edit"]),
            "drawing.quickshape",
            "Box is on the Edit shape bar; with Move on, a drag on the box turns it, off it moves it.",
        ),
        task(
            "Move a snapped shape",
            "Snap a circle, tap Move on the bar, then drag it somewhere else and turn it by its outline.",
            Wait::Did(&["act:Shape: edit"]),
            "drawing.quickshape",
            "Move is the last button on the Edit shape bar; Escape goes back to drawing.",
        ),
        task(
            "Change a shape later",
            "Snap a curve and draw something else, then hold the Brush still on the curve until it's picked up and let go: pick Straight on the bar.",
            Wait::Did(&["act:Edit shape bar opened again"]),
            "drawing.quickshape",
            "Hold still on the snapped shape itself, not on empty canvas; the bar comes back when you let go.",
        ),
        task(
            "Snap it afterwards",
            "Draw a rough circle and lift without holding still, then press Shift+Q: it snaps all the same.",
            Wait::Did(&["act:Snap the last stroke to a shape"]),
            "drawing.quickshape",
            "Shift+Q (Settings › Keyboard shortcuts can change it).",
        ),
        task(
            "Snap an arc",
            "Draw one even curve and hold still until it snaps to an arc; pick Line on the bar, then Arc to have it back.",
            Wait::Did(&["act:Shape: as line", "act:Shape: as arc"]),
            "drawing.quickshape",
            "A stroke with one bend, like a smile; Line and Arc are at the start of the Edit shape bar.",
        ),
        task(
            "Smudge it",
            "Pick Smudge and push the edge of a stroke.",
            Wait::Tool(Tool::Smudge),
            "tool.smudge",
            "Tap Tools at the top right, then Smudge (or press S).",
        ),
        task(
            "Clone a part",
            "Pick Clone / heal, Alt+click a part of your drawing, then paint somewhere else to copy it there.",
            Wait::Tool(Tool::Clone),
            "tool.clone",
            "Tap Tools at the top right, then Clone / heal (or press J).",
        ),
        task(
            "Heal a spot",
            "Pick Clone / heal, choose Spot heal in its settings, and brush over a speck or a stray line.",
            Wait::Healed(0),
            "tool.spot-heal",
            "Tap Tools at the top right, then Clone / heal (or press J); Spot heal is in its settings.",
        ),
        task(
            "Patch a mark",
            "Lasso round a mark, pick Clone / heal › Patch, and drag the selection onto a clean area.",
            Wait::Healed(1),
            "tool.patch",
            "Patch is in Clone / heal's settings; select first.",
        ),
        task(
            "Fill from around",
            "Select an area, right-click inside it and pick Content-aware fill.",
            Wait::Healed(2),
            "selection.content-aware-fill",
            "Right-click inside a selection.",
        ),
        task(
            "A pen path",
            "Pick the Pen, click a few corners, close the path on its first point, and fill it.",
            Wait::Tool(Tool::Pen),
            "tool.pen",
            "Tap Tools at the top right, then Pen tool (or press P).",
        ),
        task(
            "Push a line",
            "Pick Liquify and push part of a line sideways.",
            Wait::Tool(Tool::Liquify),
            "tool.liquify",
            "Tap Tools at the top right, then Liquify (or press K).",
        ),
        task(
            "Brush size",
            "Make the brush bigger with ], then smaller with [.",
            Wait::Did(&["key:bigger", "key:smaller"]),
            "brush.size",
            "] and [ are beside P on the keyboard.",
        ),
        task(
            "Your own brush",
            "Open the Brush creator from the Brushes tab.",
            Wait::Did(&["open:dialog/brush-creator"]),
            "brush.creator",
            "Right-click a brush in the Brushes tab › Make a copy…, or the + at the top of the tab.",
        ),
        task(
            "Brushes from Clip Studio",
            "Import a Clip Studio brush (.sut) or group (.sutg) from the Brushes tab, then paint with it.",
            Wait::Did(&["import:sut"]),
            "brush.import-clip-studio",
            "Brushes tab › Import… and pick the .sut file, or drop it on the window.",
        ),
        task(
            "Brushes from ibisPaint",
            "Import a screenshot of ibisPaint brush QR codes from the Brushes tab.",
            Wait::Did(&["import:ibispaint"]),
            "brush.import-ibispaint",
            "Brushes tab › Import… and pick the picture with the codes in it.",
        ),
        task(
            "Record it",
            "Start recording a timelapse, then draw a few strokes.",
            Wait::Did(&["canvas:Record timelapse", "canvas:Watch the timelapse…"]),
            "timelapse",
            "Right-click the canvas › More › Record timelapse.",
        ),
    ]
}

fn practice_layers() -> Vec<Step> {
    vec![
        task(
            "A new layer",
            "Add a layer and paint on it.",
            Wait::MoreLayers,
            "layers.basics",
            "Layer tab › New layer.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Multiply",
            "Set the top layer's blend mode to Multiply.",
            Wait::Blend,
            "layers.blend",
            "Right-click the layer › Blend mode… › Multiply.",
        ),
        task(
            "Clip it",
            "Clip a layer to the one below and paint over its edge.",
            Wait::Clipped,
            "layers.clip",
            "Right-click the layer › Clip to below.",
        ),
        task(
            "Line them up",
            "Paint on three layers, Ctrl+click all three, then Align › Gaps across.",
            Wait::Aligned,
            "layers.align",
            "Ctrl+click layers in the Layer tab; the Align button is in the bar under the list.",
        ),
        task(
            "Light it like a game",
            "Add a normal-map layer, make it from the picture, and move the light in the preview.",
            Wait::Did(&["act:Normal map: from*"]),
            "layers.normal-map",
            "Right-click a layer › Normal map… › New normal-map layer, then Shape and shading.",
        ),
        task(
            "Thick oils",
            "Turn on Thick paint for a layer, paint blue, then drag yellow through it while it's wet.",
            Wait::Oiled,
            "layers.thick-paint",
            "Right-click the layer in the Layer tab › Thick paint (oils).",
        ),
        task(
            "Manga tones",
            "Add a screentone layer and shade it with greys: light grey for small dots, dark for big ones.",
            Wait::Toned,
            "layers.screentone",
            "Right-click a layer in the Layer tab › New screentone layer.",
        ),
        task(
            "A manga page",
            "Make a page in Manga panels and cut it into at least three panels.",
            Wait::Panels,
            "layers.manga-panels",
            "Right-click a layer in the Layer tab › Manga panels… › Make a page, then drag across the canvas.",
        ),
        task(
            "Panels as boxes",
            "In Manga panels, lay out at least three boxes (move, size, add or split them), then Make the page.",
            Wait::PanelBoxes,
            "layers.manga-panel-boxes",
            "Right-click a layer in the Layer tab › Manga panels…, then drag the boxes on the page picture.",
        ),
        task(
            "Ink over a rough",
            "Draw a rough, use Ink over the rough on its layer, ink a line over it, then Put the rough back.",
            Wait::InkedOver,
            "layers.ink-over",
            "Right-click the rough's layer in the Layer tab › Ink over the rough.",
        ),
        task(
            "Pixels to lines",
            "Draw something in pixels (or import a scan), then convert its layer to a vector layer.",
            Wait::ScanConverted,
            "layers.convert-to-lines",
            "Right-click the layer in the Layer tab › Convert to vector layer….",
        ),
        task(
            "Focus lines",
            "Add focus lines, then drag the handles on the canvas to move them onto your subject.",
            Wait::SpeedLines,
            "layers.speed-lines",
            "Right-click a layer in the Layer tab › New speed lines….",
        ),
        task(
            "A mask",
            "Add a mask to a layer and hide part of it with black.",
            Wait::Masked,
            "layers.masks",
            "The mask button under the Layer tab's list.",
        ),
        task(
            "A group",
            "Put two layers in a group, then hide the group with its eye.",
            Wait::Did(&["layer:New group"]),
            "layers.groups",
            "Right-click a layer in the Layer tab › New group.",
        ),
        task(
            "A vector layer",
            "Make a vector layer and draw two strokes on it.",
            Wait::LineLayer,
            "layers.line",
            "Right-click a layer › New vector layer.",
        ),
        task(
            "Cut and bend",
            "On a vector layer, cut a line with the Eraser's Cut, or bend one with Smudge's Bend the lines.",
            Wait::Did(&["lines:cut", "lines:bent"]),
            "layers.line-cut-bend",
            "Pick the Eraser, open its settings (the button by its size) and choose Cut.",
        ),
        task(
            "Correct a line",
            "With Vector select, pick a line and drag Smooth, Simplify or Taper ends; or choose Thicker and drag over a line.",
            Wait::Did(&["lines:fixed", "lines:width"]),
            "tool.line-correction",
            "Pick Vector select, tap a line, then open its settings (the button by its size).",
        ),
        task(
            "Line weight",
            "Open Line weight on a layer with lines.",
            Wait::Did(&["act:Line weight…"]),
            "layers.line-weight",
            "Right-click the vector layer in the Layer tab › Line weight….",
        ),
        task(
            "Move one line",
            "Pick Vector select and drag one of the two strokes somewhere else.",
            Wait::Tool(Tool::Lines),
            "tool.select-line",
            "Tap Tools at the top right, then Vector select (or press Shift+V).",
        ),
        task(
            "A smart layer",
            "Make a layer smart, shrink it with Transform, then grow it back: it stays sharp.",
            Wait::Did(&["layer:Make smart layer"]),
            "layers.smart",
            "Right-click a layer › Make smart layer.",
        ),
        task(
            "A live copy",
            "Make a live copy of a layer, move it, then paint on the original: the copy follows.",
            Wait::Did(&["layer:New live copy"]),
            "layers.live-copy",
            "Right-click a layer › New live copy.",
        ),
        task(
            "To pixels",
            "Write a word with the Text tool, then turn its layer into pixels.",
            Wait::Did(&["layer:Convert to pixels", "layer:Rasterize"]),
            "layers.rasterize",
            "Right-click the text layer › Convert to pixels.",
        ),
        task(
            "Your lines as the reference",
            "Make your vector layer the reference, then fill an area on another layer.",
            Wait::Did(&["layer:Reference*"]),
            "layers.reference",
            "Right-click the vector layer › Reference.",
        ),
        task(
            "A drop shadow",
            "Give a layer a drop shadow.",
            Wait::Styled,
            "layers.style",
            "Right-click a layer › Layer style…, then turn on Drop shadow.",
        ),
        task(
            "Layer comps",
            "Open Layer comps and keep two comps with different layers showing.",
            Wait::Did(&["layer:Layer comps…"]),
            "layers.comps",
            "Right-click a layer › Layer comps….",
        ),
        task(
            "Copy to a layer",
            "Select part of a drawing and copy it to a new layer.",
            Wait::Did(&["key:copy-to-layer", "act:Copy to a new layer"]),
            "layers.copy-to-layer",
            "Ctrl+J copies what's selected to a new layer.",
        ),
        task(
            "Several at once",
            "Pick two layers with Ctrl+click, then merge or group them with the bar under the list.",
            Wait::Did(&["act:Merge layers: *", "act:Group layers: *", "act:Duplicate layers: *"]),
            "layers.several",
            "Ctrl+click a second layer's row: the bar under the list shows Merge, Group and Duplicate.",
        )
        .in_ws(Workspace::Draw),
        task(
            "How big",
            "Open New (File › New…) and see the largest canvas your computer allows.",
            Wait::Did(&["open:dialog/new"]),
            "layers.how-many",
            "The note under the sizes says the largest side.",
        ),
        task(
            "Bend on a grid",
            "Open Transform's settings, press Mesh warp, and drag the grid's middle point.",
            Wait::Did(&["act:Transform: mesh warp"]),
            "transform.mesh-warp",
            "Transform (V) › the gear on its pill › Mesh warp.",
        ),
        task(
            "A puppet",
            "Open Transform's settings, press Puppet warp, add three pins and drag one.",
            Wait::Did(&["act:Transform: puppet warp"]),
            "transform.puppet-warp",
            "Transform (V) › the gear on its pill › Puppet warp; click to pin.",
        ),
        task(
            "New perspective",
            "Open Transform's settings, press Perspective warp, press Pull and drag a corner.",
            Wait::Did(&["act:Transform: perspective warp"]),
            "transform.perspective-warp",
            "Transform (V) › the gear on its pill › Perspective warp.",
        ),
        task(
            "Move them together",
            "Pick two layers with Ctrl+click and move them together with Transform.",
            Wait::Did(&["act:Transform: commit"]),
            "transform.several",
            "Ctrl+click a second layer's row, press V, drag the box, then Done.",
        ),
        task(
            "A group's own blend",
            "Give a group a blend mode of its own: right-click the group › Blend mode….",
            Wait::Did(&["act:Group blend: *"]),
            "layers.nested-groups",
            "Make a group first (right-click a layer › New group), then right-click the group's name.",
        )
    ]
}

fn practice_selections() -> Vec<Step> {
    vec![
        task(
            "Get it back",
            "Make a selection, deselect it (Ctrl+D), then bring it back with Ctrl+Shift+D or Ctrl+Z.",
            Wait::Did(&["key:reselect", "act:Reselect", "key:undo"]),
            "sel.undo",
            "Every selection change is an undo step: Ctrl+Z goes back to the one before.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Select",
            "Select part of your drawing with Select (M).",
            Wait::Selection,
            "tool.select",
            "Drag a box with the Select tool.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Move it",
            "Move what's selected with Transform (V), then press Enter.",
            Wait::Tool(Tool::Transform),
            "tool.transform",
            "Transform is the four-arrow tool on the rail.",
        ),
        task(
            "The wand",
            "Select an area of one colour with the Magic wand (W).",
            Wait::Tool(Tool::Wand),
            "tool.wand",
            "Click inside a filled area with the wand.",
        ),
        task(
            "Wand by the lines",
            "Mark your line art as the reference, then select one of its areas with the wand's Lines from reference.",
            Wait::WandLines,
            "sel.wand-lines",
            "Right-click the vector layer › Reference. Then Magic wand › settings ⚙ › Lines from reference, and click inside an area.",
        ),
        task(
            "Outline it",
            "Select a shape and give it a 6 px outside outline with Stroke….",
            Wait::SelStroked,
            "sel.stroke",
            "Right-click inside the selection › Stroke…, then Done.",
        ),
        task(
            "A lasso",
            "Pick Lasso select and draw round an odd shape.",
            Wait::Tool(Tool::Lasso),
            "tool.lasso-select",
            "Tap Tools at the top right, then Lasso select (or press L).",
        )
        .in_ws(Workspace::Draw),
        task(
            "All and nothing",
            "Select everything, then deselect.",
            Wait::Did(&["canvas:Select all", "key:select-all"]),
            "sel.all",
            "Ctrl+A selects all, Ctrl+D deselects.",
        ),
        task(
            "Copy and paste",
            "Copy part of your drawing and paste it beside.",
            Wait::Did(&["selection:Copy", "selection:Cut", "key:copy", "key:cut"]),
            "sel.clipboard",
            "Select, then Ctrl+C and Ctrl+V.",
        ),
        task(
            "Turn it inside out",
            "Select a shape, invert the selection, and fill around it.",
            Wait::Did(&["selection:Invert selection", "key:invert-selection"]),
            "sel.invert",
            "Right-click inside the selection › Invert selection (Ctrl+Shift+I).",
        ),
        task(
            "A soft edge",
            "Feather a selection and fill it.",
            Wait::Did(&[
                "selection:Feather selection",
                "selection:Grow selection",
                "selection:Shrink selection",
            ]),
            "sel.feather",
            "Right-click inside the selection › Feather selection.",
        ),
        task(
            "Refine the edge",
            "Open Refine edge on a selection and smooth it.",
            Wait::Did(&["open:dialog/refine"]),
            "sel.refine",
            "Right-click inside the selection › Refine edge….",
        ),
        task(
            "Paint a selection",
            "Turn on quick mask, paint where you want to select, turn it off and fill.",
            Wait::Did(&[
                "selection:Quick mask",
                "canvas:Quick mask",
                "key:quick-mask",
            ]),
            "sel.quick-mask",
            "Press Q, paint, then Q again.",
        ),
        task(
            "Keep it",
            "Save a selection so you can load it again later.",
            Wait::Did(&["selection:Save selection"]),
            "sel.saved",
            "Right-click inside the selection › Save selection.",
        ),
        task(
            "What's on a layer",
            "Select what's on a layer and recolour it.",
            Wait::Did(&["selection:Select layer contents"]),
            "sel.layer-contents",
            "Right-click inside a selection › Select layer contents.",
        ),
        task(
            "Fill and clear",
            "Fill a selection, then clear a smaller part of it.",
            Wait::Did(&["selection:Fill selection", "key:clear-selected"]),
            "sel.fill",
            "Right-click inside the selection › Fill selection; Delete clears.",
        ),
        task(
            "Flip it",
            "Flip a selected part of your drawing.",
            Wait::Did(&["selection:Flip horizontally", "selection:Flip vertically"]),
            "sel.flip",
            "Right-click inside the selection › Flip horizontally.",
        ),
        task(
            "Crop",
            "Select part of the canvas and crop to it.",
            Wait::Did(&["file:Crop to selection", "act:Crop to selection"]),
            "canvas.crop",
            "File › Crop to selection.",
        ),
        task(
            "Into other apps",
            "Copy your picture with Ctrl+Shift+C (Copy canvas), then paste it into another app.",
            Wait::Did(&["key:copy-canvas", "act:Copy canvas"]),
            "sel.copy-out",
            "Copy (Ctrl+C) puts a selection on the clipboard as a picture too.",
        )
    ]
}

fn practice_bounce() -> Vec<Step> {
    vec![
        task(
            "The top",
            "Draw a ball near the top of the canvas.",
            Wait::Drew,
            "anim.keys",
            "Any brush will do.",
        )
        .in_ws(Workspace::Animate),
        task(
            "Falling",
            "Press F7 and draw the ball lower; do it twice, the last one squashed on the ground.",
            Wait::MoreCels(2),
            "anim.keys",
            "F7 makes a blank keyframe on the next frame.",
        ),
        task(
            "Onion skin",
            "Turn onion skin on (O) to see the frames around this one.",
            Wait::Onion,
            "anim.onion",
            "Press O, or the onion button on the timeline.",
        ),
        task(
            "Play it",
            "Play your bounce (Shift+Space).",
            Wait::Playing,
            "anim.play",
            "The Play button is in the timeline's bar.",
        ),
    ]
}

fn practice_shapes() -> Vec<Step> {
    vec![
        task(
            "A shape layer",
            "Draw a rectangle as a shape layer.",
            Wait::ShapeLayer,
            "tool.shape",
            "Shape tool (U), turn Shape layer on, drag.",
        )
        .in_ws(Workspace::Draw),
        task(
            "A word",
            "Write a word with the Text tool.",
            Wait::TextLayer,
            "tool.text",
            "Text tool (T), click, type, Enter.",
        ),
        task(
            "Two looks in one text",
            "Type a word, pick From here on in Text settings, change the size or colour, and type another.",
            Wait::Did(&["text:run"]),
            "text.styles",
            "Text settings is the button by the size while the Text tool is on.",
        ),
        task(
            "A fill layer",
            "Add a fill layer behind your drawing.",
            Wait::FillLayer,
            "layers.fill",
            "Right-click a layer › New fill layer….",
        ),
    ]
}

fn practice_symmetry() -> Vec<Step> {
    vec![
        task(
            "Mirror",
            "Turn on vertical symmetry and draw half a face.",
            Wait::Symmetry,
            "guides.symmetry",
            "Right-click the canvas › More › Symmetry › Vertical.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Draw with it",
            "Draw with symmetry on: it's mirrored as you go.",
            Wait::Drew,
            "guides.symmetry",
            "Paint anywhere on the canvas.",
        ),
        task(
            "Kaleidoscope",
            "Turn on radial symmetry, pick Mirror and set 8 parts or more.",
            Wait::Kaleidoscope,
            "guides.radial",
            "Right-click the canvas › More › Guides: Symmetry › Radial, then Mirror and Parts.",
        ),
        task(
            "A grid in millimetres",
            "Turn on the grid and set its unit to mm.",
            Wait::GridMm,
            "guides.grid",
            "Right-click the canvas › More › Guides: Grid, then the mm tab under it.",
        ),
        task(
            "Steady hands",
            "Turn on Steady hands and draw a slow, shaky line.",
            Wait::SteadyHands,
            "settings.steady-hands",
            "File › Settings… › Pen and canvas, then drag Steady hands up.",
        ),
        task(
            "Voice commands",
            "Turn on voice commands and say “undo”.",
            Wait::Voice,
            "settings.voice",
            "File › Settings… › General: Voice commands. The first time, it gets its speech model.",
        ),
        task(
            "Breaks",
            "Choose how often Krayumi reminds you to take a break.",
            Wait::BreakReminder,
            "settings.breaks",
            "File › Settings… › General: Remind me to take a break, then pick a time.",
        ),
        task(
            "Each tool's pointer",
            "Pick the Eyedropper and look at the pointer over the canvas.",
            Wait::Tool(Tool::Eyedropper),
            "settings.pointer",
            "Pick the Eyedropper (I) on the tools, then move over the canvas: a crosshair with its icon.",
        ),
        task(
            "Perspective from a picture",
            "Draw a box in 2-point perspective (or bring in a photo), then find its perspective.",
            Wait::Did(&["act:Guides: find perspective"]),
            "guides.find-perspective",
            "Right-click the canvas › More › Guides, then Find from the picture under Perspective.",
        ),
        task(
            "Perspective",
            "Turn on a 2-point perspective guide and draw a box along it.",
            Wait::Did(&["canvas:Guides"]),
            "guides",
            "Right-click the canvas › More › Guides.",
        ),
        task(
            "A seamless tile",
            "Turn on Wrap around and paint across an edge: it comes in on the other side.",
            Wait::Did(&["canvas:Wrap around (seamless tile)"]),
            "guides.wrap",
            "Right-click the canvas › More › Wrap around (seamless tile).",
        ),
        task(
            "Light it up",
            "Fill a shape with flat colour, open Guides › Light sources…, drag the light round it, try the Evening preset and Cel, then Build.",
            Wait::Did(&["act:Light sources: build"]),
            "guides.lights",
            "Right-click the canvas › More › Guides › Light sources…; drag the light's handle on the canvas.",
        ),
        task(
            "Measure",
            "Measure the width of something you drew.",
            Wait::Tool(Tool::Measure),
            "tool.measure",
            "Tap Tools at the top right, then Measure (or press Shift+U), and drag across.",
        ),
        task(
            "Rulers",
            "Show the rulers along the canvas.",
            Wait::Did(&["view:Rulers"]),
            "view.rulers",
            "View › Rulers.",
        ),
    ]
}

fn practice_colour() -> Vec<Step> {
    vec![
        task(
            "Colour by numbers",
            "Open Values in the Colour tab, set a colour by number, then press X to swap back to the one before.",
            Wait::Did(&["act:Previous colour", "key:previous-colour"]),
            "colour.values",
            "Values is beside Square and Wheel above the colour square. Tap the small colour beside yours (or press X) to swap back.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Palettes in every project",
            "Keep a palette in your app palettes: open the palette's menu (⋯) and pick Keep in app palettes, or import a palette file.",
            Wait::Did(&["act:Palette saved to the app", "act:Palette imported"]),
            "colour.palette-files",
            "The ⋯ is beside the palette's name in the Colour tab. App palettes show at the bottom of the tab.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Colours at hand",
            "Paint with two colours, then right-click the canvas and pick the first one again from the chips under the ring.",
            Wait::Did(&["ring:colour"]),
            "colour.ring-colours",
            "The chips sit in an arc under the ring's colour halo, newest on the left.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Your colour",
            "Pick a colour you like and paint with it.",
            Wait::Colour,
            "colour.palettes",
            "Tap the colour circle at the top right to open the colour picker.",
        )
        .in_ws(Workspace::Draw),
        task(
            "A gradient",
            "Lay a gradient with the Gradient tool.",
            Wait::Tool(Tool::Gradient),
            "tool.gradient",
            "Shift+G picks it; drag across the canvas.",
        ),
        task(
            "Many colours",
            "Open the gradient editor (the Gradient tool's settings › Edit gradient…), click under the bar to add a third colour, then lay a diamond gradient.",
            Wait::Did(&["open:dialog/gradient"]),
            "colour.gradient-editor",
            "The gear on the pill at the canvas's top left, with the Gradient tool.",
        ),
        task(
            "From anywhere",
            "Pick a colour from another window on your screen (Shift+I) and paint with it.",
            Wait::ScreenPicked,
            "colour.pick-screen",
            "The eyedropper button beside the hex code in the Colour tab does it too.",
        ),
        task(
            "For every eye",
            "Paint a red shape on a green one, then look at them in Colour-blind view › Deuteranopia.",
            Wait::ColourBlind,
            "colour.colour-blind",
            "Right-click the canvas › More › Colour-blind view. Pick Off afterwards.",
        ),
        task(
            "A limited palette",
            "Show the Wheel in the Colour tab, choose Mask ▾ › Triad, and pick a colour inside it.",
            Wait::GamutPicked,
            "colour.gamut-mask",
            "Wheel is at the top of the Colour tab; drag Turn to move the mask.",
        ),
        task(
            "Mix it",
            "Open the colour mixer, mix a blue and a yellow into a green, and pick it.",
            Wait::Mixed,
            "colour.mixer",
            "The palette button beside the hex code opens the mixer; Pick (or Alt) takes a colour.",
        ),
        task(
            "Adjustments",
            "Open Adjustments (Ctrl+U) and turn the hue of your layer.",
            Wait::Adjust,
            "colour.adjustments",
            "Ctrl+U opens it beside the canvas; Apply keeps the change.",
        ),
        task(
            "Warm and cool",
            "Open Adjustments (Ctrl+U), pick Colour balance, and warm the shadows towards red.",
            Wait::Balance,
            "colour.balance",
            "Colour balance is a tab in Adjust; Shadows, then drag Cyan – Red to the right.",
        ),
        task(
            "Brush mode",
            "Open Adjustments (Ctrl+U), turn the hue, switch on Brush mode and paint it onto part of the layer.",
            Wait::Did(&["adjust:painted"]),
            "colour.paint-adjust",
            "Brush mode is at the foot of the Adjust panel; then paint on the canvas.",
        ),
        task(
            "A colour behind",
            "Add a fill layer as a background colour.",
            Wait::FillLayer,
            "layers.fill",
            "Right-click a layer › New fill layer….",
        ),
        task(
            "Fill by drawing round",
            "Pick Lasso fill and draw round an area to fill it.",
            Wait::Tool(Tool::Lasso),
            "tool.lasso-fill",
            "In the Colour workspace, tap Tools at the top right, then Lasso fill (or press F).",
        )
        .in_ws(Workspace::Colour),
        task(
            "A palette colour",
            "Right-click a colour in the palette and make it the colour you're painting with.",
            Wait::Did(&["colour:*"]),
            "colour.swatch",
            "The palette is in the Colour tab; right-click one of its colours.",
        ),
        task(
            "Linked colours",
            "Change a palette colour everywhere it's painted, or switch the drawing to a palette variant.",
            Wait::Did(&["act:Palette: everywhere *", "act:Palette: switch-to *"]),
            "colour.linked",
            "Pick a new colour, then right-click a colour in the palette › Change it everywhere to the colour you're painting with.",
        ),
        task(
            "Values, then colour",
            "In a greyscale project (Project settings › Greyscale), paint the light and dark, then Start colouring.",
            Wait::Did(&["act:Start colouring*"]),
            "colour.greyscale",
            "File › Project settings… › Greyscale on; when your values are right, Start colouring adds a Colour layer.",
        ),
        task(
            "Check the values",
            "Look at your picture in greys, then in Notan.",
            Wait::Did(&[
                "canvas:Grayscale view",
                "canvas:Notan view",
                "canvas:Squint view",
                "key:grey-view",
            ]),
            "colour.views",
            "Right-click the canvas › More › Grayscale view (Ctrl+Y).",
        ),
        task(
            "Colour spaces",
            "Convert the project's colours to Display P3 (and back if you like).",
            Wait::Did(&[
                "file:Convert colours to Display P3",
                "file:Convert colours to sRGB",
                "file:Read the colours as the other space",
            ]),
            "colour.convert",
            "File › Convert colours to Display P3.",
        ),
        task(
            "Colorize",
            "Draw a closed line drawing, then colour three areas of it with colorize hints.",
            Wait::Colorized,
            "colour.colorize",
            "Pick the Fill tool, open its settings ⚙ and choose Colorize mask.",
        ),
        task(
            "Cel shading",
            "Set up colour layers on a line drawing, then paint a shadow on the Shadow layer in its tone.",
            Wait::ShadeToned,
            "colour.cel-shading",
            "On your vector layer: Fill tool › settings ⚙ › Set up colour layers. Then pick Shadow in the Layer tab and paint with the Brush.",
        ),
        task(
            "Shading tints",
            "Pick a skin colour, then paint with one of its suggested shadow tints.",
            Wait::ShadeTint,
            "colour.shading-tints",
            "The Colour tab's Shading row, under the harmony: click a shadow tint.",
        ),
        task(
            "Soft lines",
            "Flat a line drawing, then colour its lines from the flats.",
            Wait::LinesColoured,
            "colour.line-colour",
            "Fill tool › settings ⚙ › Colour lines from flats.",
        ),
        task(
            "Flat it all",
            "Draw a few closed shapes, then flat them all at once with Fill all regions.",
            Wait::Flatted,
            "colour.fill-all",
            "Fill tool › settings ⚙ › Fill all regions.",
        ),
        task(
            "Colour the cut",
            "Colour the first drawing of a cut, then colour the rest of the cut from it.",
            Wait::Did(&["act:Colour the rest of the cut"]),
            "colour.colour-cut",
            "Set up colour layers, fill the first drawing, then Fill tool › settings ⚙ › Colour the rest of the cut.",
        ),
    ]
}

/// S20-T05: the anime colouring flow, start to finish, on a drawing it gives (or your
/// own): colour layers, flats, a shadow and a highlight in their tones, the lines
/// coloured. Each step is checked from the project.
fn practice_cel() -> Vec<Step> {
    vec![
        task(
            "A drawing to colour",
            "Click Give me a drawing for a character's head and shoulders in clean lines on a new vector layer. (Using your own line art instead? Pick its layer and click Skip.)",
            Wait::Did(&["act:Practice: cel-shading drawing"]),
            "colour.cel-practice",
            "Give me a drawing is the button on this card.",
        )
        .act("Give me a drawing", crate::shell::engine::practice_art::OPEN),
        task(
            "The colour layers",
            "With the vector layer picked: Fill tool › settings ⚙ › Set up colour layers. It makes Colour under the lines and Shadow and Highlight over it.",
            Wait::Did(&["act:Set up colour layers"]),
            "colour.cel-shading",
            "Pick the Fill tool, then its settings: the gear on the pill at the canvas's top left.",
        ),
        task(
            "Flats",
            "Flat every area at once: Fill tool › settings ⚙ › Fill all regions. Then click inside an area with the Fill to give it the colour you want (skin, hair, clothes).",
            Wait::Flatted,
            "colour.fill-all",
            "Fill all regions is in the Fill's settings, under Set up colour layers.",
        ),
        task(
            "Shadow",
            "Pick the Shadow layer in the Layer tab and paint the shadows with the Brush: under the hair, down one side of the face and neck. It already has its violet tone, and it can't spill outside the flats.",
            Wait::ShadowToned,
            "colour.cel-shading",
            "The Colour tab's Shading row suggests a shadow tint for any colour, if you'd like another.",
        ),
        task(
            "Highlight",
            "Pick the Highlight layer and paint a few highlights: a shine on the hair, a glint on the shoulder.",
            Wait::LightToned,
            "colour.cel-shading",
            "Highlight is just above Shadow in the Layer tab.",
        ),
        task(
            "Colour the lines",
            "Soften the line art: Fill tool › settings ⚙ › Colour lines from flats. Each line takes a darker shade of the colour beside it.",
            Wait::LinesColoured,
            "colour.line-colour",
            "Set Line colour strength beside the button first: about 70% keeps some darkness.",
        ),
        task(
            "Check the fills",
            "Right-click the cut in the timeline's Cut tray › Check fills…. It lists holes, specks and colours that change for a frame; Fix all mends the clear ones.",
            Wait::Did(&["act:Check fills…"]),
            "anim.fill-check",
            "Pick the vector layer (or its Colour layer) first: the check reads that pair.",
        ),
        task(
            "Light and shadow",
            "Right-click the vector layer's frames › Light and shadow…, drag the sun round the dial and Apply: every frame gets its shadow side.",
            Wait::Did(&["act:Light: apply"]),
            "colour.light-shadow",
            "Pick the frames first (click the first, Shift+click the last), or it shades the whole cut.",
        ),
        task(
            "Colour script",
            "Right-click a cut in the timeline's Cut tray › Colour script…, and show two pictures a cut.",
            Wait::Did(&["act:Colour script: per *"]),
            "anim.colour-script",
            "Colour script… is under Shot board… in the cut's menu.",
        ),
    ]
}

fn practice_review() -> Vec<Step> {
    vec![
        task(
            "Review",
            "Switch to the Review workspace.",
            Wait::Workspace(Workspace::Review),
            "review.workspace",
            "Its tab is at the top, beside Everything.",
        ),
        task(
            "A note",
            "Leave a note on the drawing.",
            Wait::Note,
            "review.workspace",
            "Press Comment (C), click where it goes, write it and post it.",
        ),
        task(
            "A reply",
            "Reply to a note: in any workspace, View › Notes… lists them all.",
            Wait::Replied,
            "review.pins",
            "View › Notes…, Reply under the note, write it and Post.",
        ),
        task(
            "Note menu",
            "Right-click a note and resolve it (or reply).",
            Wait::Did(&["note:*"]),
            "review.notes",
            "Right-click a note in the Review panel.",
        ),
        task(
            "Approve a cut",
            "In Review, press Approve cut.",
            Wait::Did(&["act:Shots: approve"]),
            "review.approve",
            "At the right end of the player, below the drawing.",
        ),
        task(
            "Live collaboration",
            "Open Live collaboration to see how to invite someone.",
            Wait::Together,
            "together",
            "The Live collaboration button is at the top right of the window.",
        ),
        task(
            "Animating together",
            "Open Live collaboration: once someone's there, Go and Follow are beside their name.",
            Wait::Together,
            "together.frames",
            "Their names are on the timeline too, at the frame each is on.",
        ),
        task(
            "Sketch It",
            "Your word is house. Draw it so a friend would guess it: the biggest shape first.",
            Wait::Drew,
            "together.sketch-it",
            "To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Games with friends",
            "Warm up for a game: draw anything in one minute.",
            Wait::Drew,
            "together.games",
            "To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Battle",
            "The prompt is a snowman in the desert. Draw it, as if the clock were running.",
            Wait::Drew,
            "together.battle",
            "To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Telephone",
            "Draw something in 20 seconds that the next person could carry on.",
            Wait::Drew,
            "together.telephone",
            "To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Spy",
            "The word is cat. Draw one single stroke that hints at it without giving it away.",
            Wait::Drew,
            "together.spy",
            "To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Memory",
            "Look at something near you for 5 seconds, look away, and draw it.",
            Wait::Drew,
            "together.memory",
            "To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Copycat",
            "Pick something near you and copy its outline as closely as you can in one minute.",
            Wait::Drew,
            "together.copycat",
            "Look at the thing you picked as often as at the page. To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Mashup",
            "Draw a creature's head with its neck running off the bottom of the page.",
            Wait::Drew,
            "together.mashup",
            "The bottom edge is all the next person would see. To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Flipbook",
            "Draw a ball, then draw it again a little further along, as the next frame would be.",
            Wait::Drew,
            "together.flipbook",
            "Small moves look smooth, big ones jump. To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Blind Guide",
            "Draw this without a picture: a circle, with a smaller circle on top of it, and a box on top of that.",
            Wait::Drew,
            "together.guide",
            "It's a snowman with a hat. To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "Finish It",
            "Draw a quick squiggle without thinking, then turn it into an animal.",
            Wait::Drew,
            "together.finish",
            "Look at it sideways too. To play for real: the start page › Live collaboration › Play a game.",
        ),
        task(
            "A room that stays online",
            "Open Live collaboration, where a session you host can be kept online.",
            Wait::Together,
            "together.rooms",
            "Host a session there, then press Keep it online (subscribers).",
        ),
        task(
            "Phone helper",
            "Turn on the phone helper (then scan its code with your phone, if it's handy).",
            Wait::Did(&["act:Phone helper…"]),
            "together.phone-helper",
            "Open Actions (the project's name, top left) › Add › From your phone.",
        ),
    ]
}

fn practice_boards() -> Vec<Step> {
    vec![
        task(
            "Two artboards",
            "Make two artboards: a character's front and side, say.",
            Wait::Artboards(2),
            "artboards",
            "Right-click the canvas › More › Artboards… › New artboard, twice.",
        )
        .in_ws(Workspace::Draw),
        task(
            "A model",
            "Open a 3D model in the 3D view.",
            Wait::Model(true),
            "paint3d",
            "Right-click the canvas › More › 3D model… › Open a model….",
        ),
    ]
}

fn practice_around() -> Vec<Step> {
    vec![
        task(
            "Keyboard and contrast",
            "Turn on High contrast (File › Settings… › General), then press Tab a few times to move round the window.",
            Wait::Contrast,
            "settings.accessibility",
            "File › Settings… › General › High contrast. Then Tab, and Enter to press.",
        )
        .in_ws(Workspace::Draw),
        task(
            "The navigator",
            "Open the Navigator and move the view by dragging its box (zoom in first).",
            Wait::Navigator,
            "view.navigator",
            "View › Navigator. Zoom in with +, then drag the orange box in the card.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Two views",
            "Split the canvas into two views, and zoom in on one of them.",
            Wait::TwoViews,
            "view.two-views",
            "View › New view. Point at a side and press + to zoom just that one.",
        )
        .in_ws(Workspace::Draw),
        task(
            "An endless page",
            "Start a sketchbook (start page › New › Sketchbook), draw two small sketches far apart, then press 0 to fit them all.",
            Wait::Sketched,
            "file.sketchbook",
            "Zoom out with the mouse wheel to find room; 0, or the zoom in the bottom-right corner, shows both.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Try another direction",
            "Make a branch (File › Versions… › Branches › New branch from here), change a colour or a layer, then Compare it with Main.",
            Wait::Branched,
            "file.branches",
            "Main is listed under Other branches once you've made one: press its Compare.",
        )
        .in_ws(Workspace::Draw),
        task(
            "A second project",
            "Open a second project in a new tab, then go back to the first.",
            Wait::Tabs,
            "view.tabs",
            "Press Ctrl+T, start a new project, then Ctrl+Tab (or click its tab over the canvas).",
        ),
        task(
            "Gestures and pen buttons",
            "In Settings › Pen and canvas › Gestures and pen buttons, give a gesture or a pen button an action, then use it.",
            Wait::Did(&["gesture:*", "pen:*"]),
            "settings.gestures",
            "With a pen: set Pen button 2 to Eraser while held, then hold it and draw. With fingers: hold one still on the canvas.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Your quick ring",
            "Put an action such as Fit on the quick ring (Settings › Pen and canvas › Quick ring), then right-click the canvas and run it from there.",
            Wait::Did(&["ring:action:*"]),
            "view.quick-ring",
            "Ctrl+, opens Settings. Under Quick ring, type fit in the search and click Fit the canvas.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Buttons of your own",
            "Open Settings › Input devices and see what your controller's or tablet's buttons do.",
            Wait::InputDevices,
            "settings.input-devices",
            "Ctrl+, opens Settings; Input devices is the last section. Press a button on the device so it's listed.",
        ),
        task(
            "A moodboard",
            "Put a picture on the moodboard and pick a colour from it.",
            Wait::Moodboard,
            "view.moodboard",
            "View › Moodboard. Drop a picture on it (or Add pictures…), press Pick colours, click the picture.",
        ),
        task(
            "Workspaces",
            "Switch to the Animate workspace.",
            Wait::Workspace(Workspace::Animate),
            "start.workspaces",
            "The workspace tabs are at the top of the window.",
        ),
        task(
            "Your own workspace",
            "Open Edit workspaces and look at what each one shows.",
            Wait::Did(&["open:dialog/workspaces"]),
            "view.workspaces-edit",
            "Right-click a workspace tab › Edit workspaces….",
        ),
        task(
            "The panel",
            "Open the Layer tab of the panel.",
            Wait::OpenedTab("Layer"),
            "start.panel",
            "The panel's tabs are along its top, on the right.",
        )
        .in_ws(Workspace::Draw),
        task(
            "Back in time",
            "Paint three strokes, then use History to go back to after the first.",
            Wait::Undo,
            "start.history",
            "History is the last tab of the panel; click a step to go back to it.",
        ),
        task(
            "Undo and redo",
            "Paint a stroke, undo it (Ctrl+Z), then redo it (Ctrl+Shift+Z).",
            Wait::Did(&["act:Redo", "key:redo"]),
            "start.undo",
            "The arrows at the top of the window undo and redo too.",
        ),
        task(
            "Move round",
            "Move the view: hold Space and drag the canvas.",
            Wait::Panned,
            "tool.hand",
            "Or tap Tools at the top right, then the Hand.",
        ),
        task(
            "Zoom",
            "Zoom in on a detail (= or the mouse wheel).",
            Wait::Zoomed,
            "view.zoom",
            "Press 0 afterwards to fit the canvas again.",
        ),
        task(
            "Turn the view",
            "Turn the view (hold D and drag, or 4 or 6), then straighten it (5).",
            Wait::Turned,
            "view.rotate",
            "View › Rotate view, or press H to flip it.",
        ),
        task(
            "A reference picture",
            "Show the reference pictures beside the canvas, and add one.",
            Wait::Did(&["view:Reference pictures", "key:reference"]),
            "view.references",
            "View › Reference pictures (Alt+R).",
        ),
        task(
            "Find references",
            "Open Find references, search for a horse, and add one to your reference pictures.",
            Wait::Did(&["act:Find references: add"]),
            "view.find-references",
            "View › Find references… (or Find… in the reference pictures), then click a picture.",
        ),
        task(
            "Hide the bars",
            "Hide the timeline (or the tools or the panel), then show it again.",
            Wait::Did(&["view:Panel", "view:Timeline", "view:Tools"]),
            "view.bars",
            "View › Timeline.",
        ),
        task(
            "Pages of a book",
            "Turn on View › Facing pages or View › Trim and bleed.",
            Wait::Did(&["view:Facing pages", "view:Trim and bleed"]),
            "view.pages",
            "View › Facing pages, or View › Trim and bleed.",
        ),
        task(
            "A floating panel",
            "Drag a card (Layers, say) by its top to float it somewhere else, then put it back.",
            Wait::Did(&["panel:float"]),
            "view.floating-panels",
            "Press on the Layer tab, drag it down onto the canvas and let go; ⇥ docks it.",
        ),
        task(
            "Full screen",
            "Go full screen, then come back (F11 both ways).",
            Wait::Did(&["view:Full screen", "key:full-screen", "act:Full screen"]),
            "view.full-screen",
            "View › Full screen.",
        ),
        task(
            "The start page",
            "Go to the start page, then come back to your project.",
            Wait::Did(&["file:Start page"]),
            "start.start-page",
            "File › Start page; your project is the first tile.",
        ),
        task(
            "Your drawing time",
            "Draw a few strokes, then go to the start page and find today's bar under Drawing time.",
            Wait::Did(&["file:Start page"]),
            "start.drawing-time",
            "File › Start page, then scroll down to Drawing time; rest the pointer on a bar for that day.",
        ),
        task(
            "Your level",
            "Rest the pointer on the level bar in the header, left of Undo, to see your XP and what earned it today.",
            Wait::Did(&["xp:look"]),
            "start.xp",
            "It's the small bar that says Level. Hidden? Turn on Show XP and levels in Settings › General.",
        ),
        task(
            "Today's challenges",
            "Click the level bar in the header to open today's three challenges.",
            Wait::Did(&["xp:challenges"]),
            "start.challenges",
            "The bar that says Level, left of Undo: one click opens the card, a click elsewhere closes it.",
        ),
        task(
            "Today's drawing prompt",
            "Start today's drawing prompt (Help › Drills and lessons… › Pictures › Draw today's prompt).",
            Wait::Did(&["prompts:start"]),
            "start.prompts",
            "It's under the daily challenge in the Pictures tab. Draw it, then press I'm done for your score.",
        ),
        task(
            "Your badges",
            "Open your badges: click the level bar in the header, then Badges in the corner of the card.",
            Wait::Did(&["xp:badges"]),
            "start.badges",
            "The level bar is left of Undo; the Badges button is at the top right of the card that opens.",
        ),
        task(
            "A title under your name",
            "Choose a title in the Badges window (level bar › Badges › Title). Needs your account linked.",
            Wait::Did(&["xp:title"]),
            "start.titles",
            "Everyone has Beginner to start with; more unlock with levels and badges.",
        ),
        task(
            "Your profile picture",
            "Make the open drawing your profile picture (level bar › Badges › Use the open drawing). Needs your account linked.",
            Wait::Did(&["xp:picture"]),
            "start.profile",
            "It uses the middle square of the drawing. Borders round it unlock every 10 levels.",
        ),
        task(
            "A course",
            "Start a course (Help › Drills and lessons… › Courses). Courses come with the subscription.",
            Wait::Did(&["courses:start"]),
            "start.courses",
            "Each course lists its weeks; the next step has its own button.",
        ),
        task(
            "Your certificate",
            "Open a course you finished and save its certificate as a PDF.",
            Wait::Did(&["courses:pdf"]),
            "start.certificates",
            "Finished courses show Your certificate at the bottom, with Save as PDF.",
        ),
        task(
            "Your month",
            "Open your monthly report (Help › Drills and lessons… › Progress › This month). Needs your account linked and the subscription.",
            Wait::Did(&["report:open"]),
            "start.reports",
            "It's at the bottom of the Progress tab, under Lately.",
        ),
        task(
            "Your profile",
            "Open your profile: click the level bar at the top of the window, then Profile. Needs your account linked.",
            Wait::Did(&["xp:profile"]),
            "start.profile-page",
            "Profile is beside Badges at the top right of the card that opens.",
        ),
        task(
            "Line art in one click",
            "Pick the G nib, open the brush settings and click Line art under Steady preset, then ink a line that ends on another line.",
            Wait::SteadyPreset,
            "drawing.steady-presets",
            "The gear on the pill at the canvas's top left › Steady preset › Line art.",
        ),
        task(
            "Pointed ends",
            "Set the brush's Taper in the Brushes tab, then draw a stroke: it starts and ends in a point.",
            Wait::Drew,
            "brush.taper",
            "Taper is under Smoothing in the Brushes tab; 0 is off.",
        ),
        task(
            "A set of your own",
            "Make a brush set from the Brushes tab's category menu.",
            Wait::Did(&["act:New set"]),
            "brush.sets",
            "The category menu is the button left of the search in the Brushes tab: New set.",
        ),
        task(
            "Shape a curve",
            "In the brush creator's Advanced page, give a setting a pressure curve, then draw on the try-out pad.",
            Wait::Drew,
            "brush.advanced",
            "Advanced is the last page of the brush creator; click a setting to see its curves.",
        ),
        task(
            "Moving grain",
            "In the brush creator, give a brush a grain, switch on Moves with the brush, and draw.",
            Wait::Drew,
            "brush.grain",
            "Pick a grain under Grain and tip picture, then open Grain movement.",
        ),
        task(
            "Another engine",
            "In the brush creator, pick Sketch or Hatching under Engine and draw a stroke.",
            Wait::Drew,
            "brush.engines",
            "Engine is a page of its own in the brush creator.",
        ),
        task(
            "Two brushes in one",
            "In the brush creator, give a brush a second brush and draw a stroke.",
            Wait::Drew,
            "brush.dual",
            "Second brush is a page of its own in the brush creator.",
        ),
        task(
            "Run out of paint",
            "In the brush creator, set Paint runs out, then draw a long stroke until it runs dry.",
            Wait::Drew,
            "brush.wet",
            "Paint runs out is under Wet mix in the brush creator.",
        ),
        task(
            "An even glaze",
            "Set the brush to Glaze in its Mode menu, lower its opacity, then scribble over one spot in one stroke.",
            Wait::Drew,
            "brush.glaze",
            "Mode is above Size in the Brushes tab: Glaze: one even opacity.",
        ),
        task(
            "Sketching brushes",
            "Open the Brush library, pick Sketching, choose the soft 6B, and sketch a few loose shapes.",
            Wait::Drew,
            "brush.sketching",
            "Sketching is first of the library's sets in the Brushes card, after My brushes.",
        ),
        task(
            "Shade to a second colour",
            "In the brush creator, set Press harder → second colour, then draw light and hard strokes.",
            Wait::Drew,
            "brush.dynamics",
            "Edit… in the Brushes tab opens the creator; the slider is under Colour.",
        ),
        task(
            "Two colours",
            "Click the small swatch beside your colour in the Colour tab to swap to the second colour, then back.",
            Wait::Did(&["act:Second colour"]),
            "colour.second",
            "The second colour is the small round swatch right of the colour you paint with.",
        ),
        task(
            "Calibrate the pen",
            "In Settings › Pen and canvas press Calibrate, then tap the five targets with the pen tip.",
            Wait::Did(&["act:pen-calibrated"]),
            "settings.pen-calibrate",
            "Calibrate is under Pressure curve's neighbours in Pen and canvas.",
        ),
        task(
            "Your pen's feel",
            "In Settings › Pen and canvas, bend the pressure curve, then draw and watch the red dot follow your pen.",
            Wait::Drew,
            "settings.pen-feel",
            "Drag a point of the curve; click to add one, drag one off to take it away.",
        ),
        task(
            "Text on a path",
            "Bend a line of text with Arc, or stand it on a shape with Along a shape.",
            Wait::Did(&["text:warped"]),
            "text.path",
            "The Text tool's gear › Arc, or Along a shape with a shape layer drawn.",
        ),
        task(
            "Text styles",
            "Save a text style in the Text settings, then give it to a text.",
            Wait::Did(&["text:style"]),
            "text.saved-styles",
            "Pick the Text tool, click and type, then the gear › Save paragraph style, and click the style.",
        ),
        task(
            "Flag and bulge",
            "Warp a text with Flag or Bulge in the Text settings.",
            Wait::Did(&["text:warp"]),
            "text.warp",
            "Pick the Text tool, click and type, then the gear › Flag or Bulge.",
        ),
        task(
            "Speech balloons",
            "Right-click a text layer › Speech balloon round it.",
            Wait::Did(&["balloon:added"]),
            "text.balloon",
            "Write some words with the Text tool, then right-click their layer.",
        ),
        task(
            "Manga lettering",
            "Turn on Vertical (manga) in the Text tool's settings and letter a speech bubble in two columns.",
            Wait::Did(&["act:Text: commit"]),
            "text.vertical",
            "The gear on the pill › Vertical (manga): top to bottom; Enter starts the next column.",
        ),
        task(
            "Webtoon strips",
            "Open Export › Webtoon strips…, pick 1280 px and export the strips to a folder.",
            Wait::Did(&["act:Webtoon: export*"]),
            "export.webtoon",
            "Export in the header, then Webtoon strips…; Export… asks where the strips go.",
        ),
        task(
            "Tilemap",
            "Make a tilemap layer, paint a tile, then place it in three cells.",
            Wait::Did(&["act:Sprite: place on"]),
            "drawing.game-sprite",
            "View › Game sprite: tags, slices, tiles… › Tiles: a tile size, paint a cell, then Place tiles.",
        ),
        task(
            "Print",
            "Open File › Print…, pick your paper, and print or save it as a PDF.",
            Wait::Did(&["act:Print: go", "act:Print: pdf*"]),
            "file.print",
            "File › Print… (Ctrl+P); Save as PDF… asks where it goes.",
        ),
        task(
            "See where it's heading",
            "Turn Smoothing up high in the Brushes tab, then draw a slow curve and watch the thin stroke preview lead the way to your pen.",
            Wait::Drew,
            "drawing.stroke-preview",
            "The preview shows while the line trails the pen; Settings › Pen and canvas turns it off for each tool.",
        ),
        task(
            "Crop on the canvas",
            "Put the crop frame up with Shift+C, turn it a little and crop.",
            Wait::Did(&["act:Crop: apply", "key:crop"]),
            "canvas.crop-frame",
            "Drag the round handle above the frame to turn it; Enter crops. Ctrl+Z brings it all back.",
        )
    ]
}

/// A practice task's title by its id (`set/n`): "Animate a bounce: Onion skin".
pub fn task_title(key: &str) -> Option<String> {
    let (set, n) = key.split_once('/')?;
    let set = SETS.iter().find(|t| t.id == set)?;
    let task = (set.tasks)().into_iter().nth(n.parse().ok()?)?;
    Some(format!("{}: {}", set.title, task.title))
}

/// The tasks' ids as Settings keeps them done.
pub fn task_id(set: &str, i: usize) -> String {
    format!("{set}/{i}")
}

/// The practice set covering Help entry `feature`, and the task's place in it.
pub fn practice_for(feature: &str) -> Option<(&'static str, usize)> {
    SETS.iter().find_map(|set| {
        (set.tasks)()
            .iter()
            .position(|t| t.feature == Some(feature))
            .map(|i| (set.id, i))
    })
}

/// What the run compares a step against: how things were as it started.
#[derive(Debug, Clone, PartialEq)]
struct Snap {
    tool: Tool,
    drawn: usize,
    brush: String,
    colour: [u32; 4],
    tab: usize,
    layers: usize,
    cels: usize,
    notes: usize,
    nav: u32,
    aligns: u32,
    sel_strokes: u32,
    screen_picks: u32,
    gamut_picks: u32,
    shade_picks: u32,
    lines_coloured: u32,
    steady_picks: u32,
    inked_over: u32,
    scans_converted: u32,
    flatted: u32,
    wand_line_picks: u32,
    tone_strokes: u32,
    shadow_strokes: u32,
    heals: [u32; 3],
    light_strokes: u32,
    mixer_picks: u32,
    check_runs: u32,
    drill_rounds: u32,
    warmups: u32,
    picture_rounds: u32,
    coached: u32,
    lessons_read: u32,
    prop_runs: u32,
    past_changes: u32,
    did: u64,
    /// the view: zoom, angle, flip, pan (bits)
    view: (u32, u32, bool, (u32, u32)),
    frame: u32,
    reduce_motion: bool,
    update_checks: u32,
    motion_shaped: u32,
    motion_live_takes: u32,
    scripts_run: u32,
}

fn cels(s: &State) -> usize {
    s.sheet.tracks.iter().map(|t| t.cels.len()).sum()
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
            cels: cels(s),
            notes: s.notes.len(),
            nav: s.nav_moves,
            aligns: s.aligns,
            sel_strokes: s.sel_strokes,
            screen_picks: s.screen_picks,
            gamut_picks: s.gamut_picks,
            shade_picks: s.shade_picks,
            lines_coloured: s.lines_coloured,
            steady_picks: s.steady_picks,
            inked_over: s.inked_over,
            scans_converted: s.scans_converted,
            flatted: s.flatted,
            wand_line_picks: s.wand_line_picks,
            tone_strokes: s.tone_strokes,
            shadow_strokes: s.shadow_strokes,
            heals: s.heals,
            light_strokes: s.light_strokes,
            mixer_picks: s.mixer.picks,
            check_runs: s.check.runs,
            drill_rounds: s.drills.rounds_done,
            warmups: s.drills.warmups_done,
            picture_rounds: s.drills.picture_rounds,
            coached: s.guided.passed,
            lessons_read: s.drills.lessons_read,
            prop_runs: s.check.prop_runs,
            past_changes: s.tooling.past_changes,
            did: s.did.n,
            view: (
                s.view.zoom.to_bits(),
                s.view.angle.to_bits(),
                s.view.flip,
                (s.view.pan.0.to_bits(), s.view.pan.1.to_bits()),
            ),
            frame: s.frame,
            reduce_motion: s.settings.reduce_motion,
            update_checks: s.update.checks,
            motion_shaped: s.motion_shaped,
            motion_live_takes: s.motion_live_takes,
            scripts_run: s.scripts_run,
        }
    }
}

/// A tour or practice set under way.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub id: &'static str,
    pub steps: Vec<Step>,
    pub at: usize,
    snap: Option<Snap>,
    /// the step's control pressed since it started
    touched: bool,
    /// practice (a set): the corner card, tasks checked from the project
    pub practice: bool,
    /// the hint shown
    hint: bool,
    /// a task just done: said for a moment
    nice: Option<std::time::Instant>,
}

/// Starts tour `id` (on a new project, the usual "Save first?" asked).
pub fn start(s: &mut State, id: &str) {
    let Some(t) = TOURS.iter().find(|t| t.id == id) else {
        return;
    };
    // (Simple mode: the steps about hidden tools and tabs are left out)
    let steps = crate::shell::mode::tour_steps(&s.settings, (t.steps)());
    begin(s, t.id, steps, false, 0);
}

/// Starts practice set `id` at task `at` (on a new project).
pub fn practise(s: &mut State, id: &str, at: usize) {
    let Some(set) = SETS.iter().find(|t| t.id == id) else {
        return;
    };
    begin(s, set.id, (set.tasks)(), true, at);
}

fn begin(s: &mut State, id: &'static str, steps: Vec<Step>, practice: bool, at: usize) {
    s.help.open = false;
    s.tours_ui = false;
    s.practice_ui = false;
    s.spotlight = None;
    s.actions
        .push(Action::File(crate::shell::engine::files::NEW.into()));
    s.tour = Some(Run {
        id,
        at: at.min(steps.len().saturating_sub(1)),
        steps,
        snap: None,
        touched: false,
        practice,
        hint: false,
        nice: None,
    });
}

/// Whether step `st` is done (against `was`, how things were as it started; `clicked`: its
/// control pressed since).
fn done(st: &Step, was: &Snap, s: &State, f: &Frame, clicked: bool) -> bool {
    let any = |p: fn(&crate::state::Layer) -> bool| s.layers.iter().any(p);
    match &st.wait {
        Wait::Next => false,
        // (picked now: changed to it, or pressed while it already was)
        Wait::Tool(t) => s.tool == *t && (was.tool != *t || clicked),
        Wait::Drew => s.tooling.history_done > was.drawn,
        Wait::Brush => s.brush_id != was.brush,
        Wait::Colour => s.colour.map(f32::to_bits) != was.colour,
        Wait::PanelTab(l) => {
            crate::shell::panel::tabs_for(s.workspace)
                .get(s.panel_tab[s.workspace.index()])
                .is_some_and(|t| t.0 == *l)
                // (canvas first: its card open from the corner)
                || (s.settings.corners()
                    && crate::shell::panel::floated(s).iter().any(|t| t.as_str() == *l))
        }
        Wait::MoreLayers => s.layers.len() > was.layers,
        Wait::Undo => s.tooling.history_done < was.drawn,
        Wait::Menu(m) => f.is_open(m),
        Wait::Workspace(w) => s.workspace == *w,
        Wait::MoreCels(n) => cels(s) >= was.cels + n,
        Wait::Onion => s.onion,
        Wait::Playing => s.playing,
        Wait::Blend => any(|l| l.blend != brush::Blend::Normal),
        Wait::Clipped => any(|l| l.clip),
        Wait::Masked => any(|l| l.mask),
        Wait::Selection => s.tooling.selection.is_some(),
        Wait::TextLayer => any(|l| l.text),
        Wait::ShapeLayer => any(|l| l.shape),
        Wait::FillLayer => any(|l| l.fill),
        Wait::SpeedLines => any(|l| l.speed_lines),
        Wait::LineLayer => any(|l| l.lines),
        Wait::Artboards(n) => s.artboards.len() >= *n,
        Wait::Model(with) => s.paint3d.open && (!with || s.paint3d.source.is_some()),
        Wait::Symmetry => s.tooling.symmetry() != crate::shell::engine::tools::Sym::Off,
        Wait::Kaleidoscope => {
            s.tooling.symmetry() == crate::shell::engine::tools::Sym::Radial
                && s.tooling.guides.symmetry.mirror
                && s.tooling.guides.symmetry.n >= 8.0
        }
        Wait::GridMm => s.tooling.guides.grid.on && s.tooling.guides.grid.unit == "mm",
        Wait::SteadyHands => s.settings.steady_hands > 0.0,
        Wait::BreakReminder => s.settings.break_every > 0,
        Wait::Voice => s.settings.voice_commands,
        Wait::Note => s.notes.len() > was.notes,
        Wait::Guide => s.guide.on,
        Wait::HelpOpen => s.help.open,
        Wait::Adjust => s.adjust.is_some(),
        Wait::Balance => s.adjust.as_ref().is_some_and(|a| {
            a.kind == crate::shell::engine::adjust::BALANCE
                && a.balance.iter().flatten().any(|v| *v != 0.0)
        }),
        Wait::Navigator => s.settings.navigator && s.nav_moves != was.nav,
        Wait::TwoViews => s.split.is_some(),
        Wait::Tabs => s.tabs.names.len() >= 2,
        Wait::Replied => s.notes.iter().any(|n| !n.replies.is_empty()),
        Wait::Moodboard => s.board.items.iter().any(|i| i.kind == "picture") && s.board.picks > 0,
        Wait::Aligned => s.aligns > was.aligns,
        Wait::SelStroked => s.sel_strokes > was.sel_strokes,
        Wait::ScreenPicked => s.screen_picks > was.screen_picks,
        Wait::Mixed => s.mixer.picks > was.mixer_picks,
        Wait::ColourBlind => s.look.vision != colour::vision::Vision::Normal,
        Wait::GamutPicked => s.gamut.is_some() && s.gamut_picks > was.gamut_picks,
        Wait::Hosed => s.hose.is_some() && s.tooling.history_done > was.drawn,
        Wait::Sketched => s.sketch.on && s.sketch.tiles > 0 && s.sketch.zoom < 0.5,
        Wait::Checked => s.check.runs > was.check_runs,
        Wait::DrillRound => s.drills.rounds_done > was.drill_rounds,
        Wait::WarmedUp => s.drills.warmups_done > was.warmups,
        Wait::PictureRound => s.drills.picture_rounds > was.picture_rounds,
        Wait::Coached => s.guided.passed > was.coached,
        Wait::LessonRead => s.drills.lessons_read > was.lessons_read,
        Wait::Proportions => s.check.prop_runs > was.prop_runs,
        Wait::PastChanged => s.tooling.past_changes > was.past_changes,
        Wait::Branched => !s.branches.others.is_empty() && s.branches.compare.is_some(),
        Wait::Oiled => !s.thick.is_empty() && s.tooling.history_done > was.drawn,
        Wait::Contrast => s.settings.high_contrast && s.keyboard_used,
        Wait::Toned => s.layers.iter().any(|l| l.toned) && s.tooling.history_done > was.drawn,
        Wait::Posed => !s.mannequin.guides.is_empty() && s.tooling.history_done > was.drawn + 1,
        Wait::PoseRoom => {
            s.mannequin.close_posed > 0
                && !s.mannequin.guides.is_empty()
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::BothSides => {
            s.mannequin.sided > 0
                && !s.mannequin.guides.is_empty()
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::Ringed => {
            s.mannequin.ringed > 0
                && !s.mannequin.guides.is_empty()
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::Reached => {
            s.mannequin.reached > 0
                && !s.mannequin.guides.is_empty()
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::Fisted => {
            let curled = |sp: &crate::shell::engine::mannequin::Spec| {
                !sp.figure.is_hand()
                    && (0..2).any(|side| {
                        crate::shell::engine::mannequin::rig::hand_curl(&sp.pose, side) > 0.6
                    })
            };
            (s.mannequin.hands_posed > 0 || s.mannequin.guides.iter().any(|(_, sp)| curled(sp)))
                && !s.mannequin.guides.is_empty()
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::Windowed => {
            s.mannequin.windowed > 0
                && !s.mannequin.guides.is_empty()
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::Chibi => {
            s.mannequin
                .guides
                .iter()
                .any(|(_, sp)| !sp.figure.is_hand() && sp.heads < 4.0)
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::PixelArt => s.pixel.on && s.tooling.history_done > was.drawn,
        Wait::InputDevices => s.dialogs.settings.open && s.dialogs.settings.section == 6,
        Wait::Did(keys) => did_since(s, was.did, keys),
        Wait::Zoomed => s.view.zoom.to_bits() != was.view.0,
        Wait::Turned => s.view.angle.to_bits() != was.view.1 || s.view.flip != was.view.2,
        Wait::Panned => (s.view.pan.0.to_bits(), s.view.pan.1.to_bits()) != was.view.3,
        Wait::FrameMoved => s.frame != was.frame,
        Wait::OpenedTab(l) => {
            let at = s.panel_tab[s.workspace.index()];
            at != was.tab
                && crate::shell::panel::tabs_for(s.workspace)
                    .get(at)
                    .is_some_and(|t| t.0 == *l)
        }
        Wait::Styled => any(|l| l.styled),
        Wait::Locked => any(|l| l.locked),
        Wait::Colorized => !s.colorize.is_empty(),
        Wait::ShadeToned => s.tone_strokes > was.tone_strokes,
        Wait::ShadowToned => s.shadow_strokes > was.shadow_strokes,
        Wait::Healed(k) => s.heals[*k] > was.heals[*k],
        Wait::LightToned => s.light_strokes > was.light_strokes,
        Wait::ShadeTint => s.shade_picks > was.shade_picks,
        Wait::LinesColoured => s.lines_coloured > was.lines_coloured,
        Wait::Panels => s.page.as_ref().is_some_and(|p| p.panels.len() >= 3),
        Wait::PanelBoxes => s
            .page
            .as_ref()
            .is_some_and(|p| p.boxes.len() >= 3 && p.panels.len() >= 3),
        Wait::InkedOver => {
            s.inked_over > was.inked_over
                && s.ink_overs.is_empty()
                && s.tooling.history_done > was.drawn + 1
        }
        Wait::SteadyPreset => {
            s.steady_picks > was.steady_picks && s.tooling.history_done > was.drawn
        }
        Wait::ScanConverted => s.scans_converted > was.scans_converted,
        Wait::Flatted => s.flatted > was.flatted,
        Wait::WandLines => s.wand_line_picks > was.wand_line_picks && s.tooling.selection.is_some(),
        Wait::Together => s.together.open,
        Wait::SettingsAt(n) => s.dialogs.settings.open && s.dialogs.settings.section == *n,
        Wait::ReduceMotion => s.settings.reduce_motion != was.reduce_motion,
        Wait::UpdateChecked => s.update.checks > was.update_checks,
        Wait::MotionShaped => s.motion_shaped > was.motion_shaped,
        Wait::MotionLive => s.motion_live_takes > was.motion_live_takes,
        Wait::ScriptRun => s.scripts_run > was.scripts_run,
    }
}

/// The step's control, where it is.
fn target_rect(f: &Frame, st: &Step, s: &State) -> Option<Rect> {
    match &st.target {
        Target::Nothing => None,
        Target::Element(e) => crate::shell::corners::rect_of(f, s, e),
        Target::PanelTab(l) => crate::shell::panel::tabs_for(s.workspace)
            .iter()
            .position(|t| t.0 == *l)
            .and_then(|i| crate::shell::corners::rect_of(f, s, &format!("panel/tab/{i}"))),
        Target::WorkspaceTab(n) => s
            .settings
            .workspaces
            .iter()
            .take(crate::settings::MAX_WORKSPACES)
            .position(|w| w.name == *n)
            .and_then(|i| crate::shell::corners::rect_of(f, s, &format!("header/tab/{i}"))),
    }
}

/// Each pass, after everything: the first-time offer, the step shown, moving on when it's
/// done.
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    note_picks(f, s);
    // (a fresh install: the extras chosen first; the tour is offered after)
    if crate::shell::features::build(f, win, s) {
        return;
    }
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
        let id = format!("{w:?}").to_lowercase();
        crate::shell::workspaces::switch(s, &id);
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
        if run.practice {
            let k = task_id(run.id, run.at);
            if !s.settings.practice_done.contains(&k) {
                // (a practice task's XP, once ever: its own id on every computer, S17-T22)
                crate::xp::earn(
                    crate::xp::Source::Lesson,
                    crate::xp::LESSON_XP,
                    &k,
                    Some(&k),
                );
                crate::xp::note(crate::challenges::Event::Practice);
                crate::courses::note(crate::courses::Event::Practice(k.clone()));
                s.settings.practice_done.push(k);
            }
            run.nice = Some(std::time::Instant::now());
        }
        next(&mut run);
        s.tour = Some(run);
        f.again_at(std::time::Instant::now());
        return;
    }
    let pressed = if run.practice {
        practice_card(f, win, s, &run, &st)
    } else {
        tour_card(f, win, s, &run, &st)
    };
    match pressed {
        Some("tour/next") | Some("practice/skip") => next(&mut run),
        Some("tour/back") => {
            run.at -= 1;
            run.snap = None;
            run.touched = false;
        }
        Some("tour/skip") | Some("practice/stop") => {
            s.project.note = if run.practice {
                "Practice stopped: Help › Practice… carries on where you were.".into()
            } else {
                "Tour skipped: Help › Take a tour… starts it again.".into()
            };
            return;
        }
        Some("practice/hint") => run.hint = true,
        Some("practice/act") => {
            if let Some((_, a)) = st.act {
                s.actions.push(Action::Other(a.into()));
            }
        }
        Some("practice/show") => {
            if let Some(feat) = st.feature {
                s.help.show(Some(feat));
            }
        }
        _ => {}
    }
    if run.at >= run.steps.len() {
        finish(s, &run);
        return;
    }
    f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(120));
    s.tour = Some(run);
}

fn next(run: &mut Run) {
    run.at += 1;
    run.snap = None;
    run.touched = false;
    run.hint = false;
}

/// A tour's step: everything dimmed but its control, the note beside it.
fn tour_card(f: &mut Frame, win: Rect, s: &State, run: &Run, st: &Step) -> Option<&'static str> {
    let target = target_rect(f, st, s);
    let n = run.steps.len();
    let last = run.at + 1 == n;
    let next = if last { "Finish" } else { "Next" };
    let mut buttons: Vec<(&'static str, &str, Kind)> = Vec::new();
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
    let beside = matches!(st.target, Target::Element(e) if e.starts_with("tools/"))
        .then(|| target.map(|r| r.right() + 6.0))
        .flatten();
    // (a panel tab's panel is what you use next: the card stays off it)
    let clear: Vec<Rect> = match st.target {
        Target::PanelTab(_) => f.rect_of("region/panel").into_iter().collect(),
        _ => Vec::new(),
    };
    crate::shell::spotlight::light_clear(
        f,
        win,
        target,
        beside,
        &clear,
        &crate::shell::help::words(st.title),
        &crate::shell::help::words(st.note),
        Some(&count),
        &buttons,
    )
    .map(|i| buttons[i].0)
}

/// A practice task: a card in the bottom-left corner (nothing dimmed: the canvas is
/// yours), its control ringed, Show me, Hint, Skip and Stop.
fn practice_card(
    f: &mut Frame,
    win: Rect,
    s: &State,
    run: &Run,
    st: &Step,
) -> Option<&'static str> {
    use krayumi_gpu::Quad;
    use krayumi_ui::text::Style;
    let set = SETS
        .iter()
        .find(|x| x.id == run.id)
        .map_or("Practice", |x| x.title);
    let nice = run
        .nice
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(1400));
    let mut pressed = None;
    let target = target_rect(f, st, s);
    f.overlay(|f| {
        let t = f.theme();
        if let Some(r) = target {
            let r = r.inset(-5.0);
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
                    .radius(12.0)
                    .border(3.0, t.coral),
            );
        }
        let w = 380.0f32.min(win.w - 32.0);
        // (in the canvas-first interface's words: its corners and cards)
        let mut note = crate::shell::help::words(st.note);
        if run.hint
            && let Some(h) = st.hint
        {
            note = format!("{note}\n\nHint: {}", crate::shell::help::words(h));
        }
        let body = f.lay_out(&note, &Style::body(14.0, t.ink), Some(w - 32.0));
        let h = 16.0 + 20.0 + 8.0 + 24.0 + 6.0 + body.height + 12.0 + 40.0 + 16.0;
        let card = Rect::new(win.x + 100.0, win.bottom() - h - 96.0, w, h);
        f.block(card);
        crate::shell::kit::glass(f, card, crate::shell::kit::POPOVER_RADIUS);
        f.put(
            Quad::rect(card.x, card.y, card.w, card.h, [0.0; 4])
                .radius(crate::shell::kit::POPOVER_RADIUS)
                .border(2.0, t.coral),
        );
        let head = format!(
            "{}Practice · {set} · {} of {}",
            if nice { "✓ Nice!  " } else { "" },
            run.at + 1,
            run.steps.len()
        );
        let hl = f.lay_out(
            &head,
            &Style::body(
                12.0,
                if nice {
                    t.coral
                } else {
                    crate::shell::kit::subtle()
                },
            )
            .weight(700),
            None,
        );
        f.put_text(&hl, card.x + 16.0, card.y + 16.0);
        let tl = f.lay_out(
            &crate::shell::help::words(st.title),
            &Style::display(17.0, t.ink).weight(800),
            None,
        );
        f.put_text(&tl, card.x + 16.0, card.y + 16.0 + 20.0 + 8.0);
        f.put_text(
            &body,
            card.x + 16.0,
            card.y + 16.0 + 20.0 + 8.0 + 24.0 + 6.0,
        );
        let mut x = card.right() - 16.0;
        let mut buttons: Vec<(&'static str, &str, Kind)> = vec![
            ("practice/stop", "Stop", Kind::Ghost),
            ("practice/skip", "Skip", Kind::Ghost),
        ];
        if st.hint.is_some() && !run.hint {
            buttons.push(("practice/hint", "Hint", Kind::Secondary));
        }
        if let Some((label, _)) = st.act {
            buttons.push(("practice/act", label, Kind::Primary));
        }
        if st.feature.is_some() {
            buttons.push(("practice/show", "Show me", Kind::Primary));
        }
        // (right to left: Show me, Hint, Skip, Stop read left to right)
        buttons.reverse();
        for (name, label, kind) in buttons.iter().rev() {
            let bw = crate::shell::kit::pill_width(f, label);
            x -= bw;
            if crate::shell::kit::pill(
                f,
                name,
                Rect::new(x, card.bottom() - 56.0, bw, 40.0),
                label,
                *kind,
                true,
            ) {
                pressed = Some(*name);
            }
            x -= 8.0;
        }
    });
    pressed
}

/// The tour (or set) done: ticked in Settings.
fn finish(s: &mut State, run: &Run) {
    if run.practice {
        s.project.note = "Practice set done: Help › Practice… has the others.".into();
        return;
    }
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
                // (each in its own tile, as the approved lists)
                f.put(
                    krayumi_gpu::Quad::rect(
                        inner.x - 12.0,
                        y - 4.0,
                        inner.w + 24.0,
                        68.0,
                        crate::shell::kit::well(),
                    )
                    .radius(14.0),
                );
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

/// The practice sets shown (#1141): for someone only here to draw, the animation ones
/// wait behind More practice (`more`); in the groups' order.
pub fn shown_sets(st: &crate::settings::Settings, more: bool) -> Vec<&'static Set> {
    let hide = crate::shell::features::drawing_only(st) && !more;
    (0..GROUPS.len())
        .flat_map(|g| SETS.iter().filter(move |x| x.group == g))
        .filter(|x| !(hide && x.animation))
        .collect()
}

/// The set to start with: the first shown that isn't finished.
pub fn start_here<'a>(sets: &[&'a Set], done: &[String]) -> Option<&'a Set> {
    sets.iter().copied().find(|set| {
        let n = (set.tasks)().len();
        (0..n).any(|i| !done.contains(&task_id(set.id, i)))
    })
}

/// The practice sets' list (Help › Practice…), #1141: one Start here at the top (the next
/// unfinished set), then the sets in groups (Basics, Your tools, Going further), each with
/// what you can do after it, how long it takes and its progress, opened with a quiet
/// button; animation's behind More practice for someone only here to draw.
/// Which of Practice's groups is open (its index; −1: none).
pub const PRACTICE_OPEN: &str = "practice/open";
/// A group's folding row.
const FOLD_H: f32 = 52.0;

pub fn practice_list(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.practice_ui {
        return;
    }
    const ROW: f32 = 64.0;
    const HEAD: f32 = 34.0;
    const TOP: f32 = 104.0;
    let more = f.value("practice/more", 0.0) > 0.5;
    let sets = shown_sets(&s.settings, more);
    let hidden = shown_sets(&s.settings, true).len() - sets.len();
    let groups = (0..GROUPS.len())
        .filter(|g| sets.iter().any(|x| x.group == *g))
        .count();
    let done = s.settings.practice_done.clone();
    let first = start_here(&sets, &done);
    // (the groups fold: one open at a time, its arrow down, its sets sliding out; first the
    // one Start here is in)
    let open_default = first.map_or(0, |x| x.group) as f32;
    let open_g = f.value(PRACTICE_OPEN, open_default);
    let opened: Vec<f32> = (0..GROUPS.len())
        .map(|g| {
            let want = if (open_g - g as f32).abs() < 0.5 {
                1.0
            } else {
                0.0
            };
            f.eased(&format!("practice/fold/{g}"), want, 0.2)
        })
        .collect();
    let rows_shown: f32 = (0..GROUPS.len())
        .map(|g| sets.iter().filter(|x| x.group == g).count() as f32 * opened[g])
        .sum();
    let _ = HEAD;
    let content_h = TOP
        + groups as f32 * (FOLD_H + 8.0)
        + rows_shown * ROW
        + if hidden > 0 || more { 44.0 } else { 0.0 };
    let mut fold_to: Option<f32> = None;
    let size = (560.0, (90.0 + content_h).min(win.h - 40.0));
    let mut open = s.practice_ui;
    let mut was = s.practice_was;
    let inner = crate::shell::kit::modal_content(win, size);
    let mut go: Option<(&str, usize)> = None;
    let mut toggle_more = false;
    let progress = |set: &Set| {
        let n = (set.tasks)().len();
        let first_left = (0..n).find(|i| !done.contains(&task_id(set.id, *i)));
        let did = (0..n)
            .filter(|i| done.contains(&task_id(set.id, *i)))
            .count();
        (n, did, first_left)
    };
    crate::shell::kit::modal(
        f,
        "dialog/practice",
        &mut open,
        &mut was,
        win,
        size,
        "Practice",
        |f| {
            let t = f.theme();
            let body =
                |size: f32, c: [f32; 4], w: u16| krayumi_ui::text::Style::body(size, c).weight(w);
            f.scroll_area("practice/list", inner.h, content_h, |f| {
                let top = f.alloc(0.0, content_h);
                let mut y = top.y;
                // Start here: the one highlight
                if let Some(set) = first {
                    let (n, did, left) = progress(set);
                    let r = Rect::new(top.x, y, top.w, TOP - 16.0);
                    f.put(
                        krayumi_gpu::Quad::rect(r.x, r.y, r.w, r.h, crate::shell::kit::well())
                            .radius(16.0),
                    );
                    let eyebrow = if did == 0 { "Start here" } else { "Continue" };
                    let e = f.lay_out(eyebrow, &body(12.0, t.coral, 700), None);
                    f.put_text(&e, r.x + 16.0, r.y + 12.0);
                    let l = f.lay_out(set.title, &body(17.0, t.ink, 800), None);
                    f.put_text(&l, r.x + 16.0, r.y + 16.0 + e.height);
                    let a = f.lay_out(
                        &format!("{} · about {n} min", set.after),
                        &body(13.0, crate::shell::kit::subtle(), 500),
                        Some(r.w - 160.0),
                    );
                    f.put_text(&a, r.x + 16.0, r.y + 20.0 + e.height + l.height);
                    let label = if did == 0 { "Start" } else { "Continue" };
                    let bw = crate::shell::kit::pill_width(f, label);
                    if crate::shell::kit::pill(
                        f,
                        "practice/start-here",
                        Rect::new(r.right() - bw - 16.0, r.y + (r.h - 40.0) / 2.0, bw, 40.0),
                        label,
                        Kind::Primary,
                        true,
                    ) {
                        go = Some((set.id, left.unwrap_or(0)));
                    }
                }
                y += TOP;
                // the groups: each a row that folds open (an arrow), its sets under it, a
                // quiet button each
                for (g, name) in GROUPS.iter().enumerate() {
                    let in_group: Vec<&&Set> = sets.iter().filter(|x| x.group == g).collect();
                    if in_group.is_empty() {
                        continue;
                    }
                    let hr = Rect::new(top.x, y, top.w, FOLD_H);
                    let hname = format!("practice/group/{g}");
                    let res = f.interact(krayumi_ui::ui::id(&hname), hr);
                    f.describe(&hname, krayumi_ui::a11y::Role::Button, name);
                    let is_open = opened[g] > 0.5;
                    if let Some(nd) = f.node(krayumi_ui::ui::id(&hname)) {
                        nd.selected = Some(is_open);
                    }
                    let bg = if res.hovered {
                        krayumi_ui::theme::alpha(t.ink, 0.08)
                    } else {
                        crate::shell::kit::well()
                    };
                    f.put(krayumi_gpu::Quad::rect(hr.x, hr.y, hr.w, hr.h, bg).radius(14.0));
                    f.icon_stroked(
                        if is_open {
                            "M6 9l6 6 6-6"
                        } else {
                            "M9 6l6 6-6 6"
                        },
                        hr.x + 14.0,
                        hr.y + (FOLD_H - 18.0) / 2.0,
                        18.0,
                        t.ink,
                        2.4,
                    );
                    let h = f.lay_out(name, &body(15.0, t.ink, 800), None);
                    f.put_text(&h, hr.x + 42.0, hr.y + (FOLD_H - h.height) / 2.0);
                    let all_done = in_group
                        .iter()
                        .filter(|x| {
                            let (n, did, _) = progress(x);
                            did == n
                        })
                        .count();
                    let c = f.lay_out(
                        &format!("{} sets · {all_done} done", in_group.len()),
                        &body(12.5, crate::shell::kit::subtle(), 600),
                        None,
                    );
                    f.put_text(
                        &c,
                        hr.right() - 16.0 - c.width,
                        hr.y + (FOLD_H - c.height) / 2.0,
                    );
                    if res.clicked {
                        fold_to = Some(if is_open { -1.0 } else { g as f32 });
                    }
                    y += FOLD_H + 8.0;
                    // its sets, as far as it's open (cut off below that while it slides)
                    let shown_h = in_group.len() as f32 * ROW * opened[g];
                    if shown_h < 1.0 {
                        continue;
                    }
                    let fold = Rect::new(top.x, y, top.w, shown_h);
                    let clip_start = f.here();
                    let sliding = opened[g] < 0.99;
                    for set in in_group {
                        // (while it slides, only the rows wholly in view: a cut-off one's
                        // button can't be pressed through the next group's row)
                        if sliding && y + ROW > fold.bottom() + 0.5 {
                            break;
                        }
                        let (n, did, left) = progress(set);
                        let tick = if did == n { "✓ " } else { "" };
                        let l = f.lay_out(
                            &format!("{tick}{}", set.title),
                            &body(15.0, t.ink, 700),
                            None,
                        );
                        f.put_text(&l, top.x, y + 6.0);
                        let a = f.lay_out(
                            &format!("{} · about {n} min · {did} of {n} done", set.after),
                            &body(12.5, crate::shell::kit::subtle(), 400),
                            Some(top.w - 130.0),
                        );
                        f.put_text(&a, top.x, y + 10.0 + l.height);
                        let label = match (did, left) {
                            (0, _) => "Start",
                            (_, Some(_)) => "Continue",
                            _ => "Again",
                        };
                        let bw = crate::shell::kit::pill_width(f, label);
                        if crate::shell::kit::pill(
                            f,
                            &format!("practice/start/{}", set.id),
                            Rect::new(top.right() - bw, y + 10.0, bw, 40.0),
                            label,
                            Kind::Ghost,
                            true,
                        ) {
                            go = Some((set.id, left.unwrap_or(0)));
                        }
                        f.put(krayumi_gpu::Quad::rect(
                            top.x,
                            y + ROW - 1.0,
                            top.w,
                            1.0,
                            t.line,
                        ));
                        y += ROW;
                    }
                    f.clip_from(clip_start, fold);
                    y = fold.bottom();
                }
                // animation's sets, for someone only here to draw: a quiet link
                if hidden > 0 || more {
                    let label = if more {
                        "Fewer: just drawing".to_string()
                    } else {
                        format!("More practice: animation and 3D ({hidden})")
                    };
                    let bw = crate::shell::kit::pill_width(f, &label);
                    if crate::shell::kit::pill(
                        f,
                        "practice/more",
                        Rect::new(top.x, y + 4.0, bw, 36.0),
                        &label,
                        Kind::Ghost,
                        true,
                    ) {
                        toggle_more = true;
                    }
                }
            });
        },
    );
    if toggle_more {
        f.set_value("practice/more", if more { 0.0 } else { 1.0 });
    }
    if let Some(g) = fold_to {
        f.set_value(PRACTICE_OPEN, g);
        f.again_at(std::time::Instant::now());
    }
    s.practice_ui = open;
    s.practice_was = was;
    if let Some((id, at)) = go {
        f.close();
        s.practice_was = false;
        practise(s, id, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1135: no tour or practice step names places the canvas-first look doesn't have
    /// (the tool rail, the side panel), and none points at the Tools slot for a tool that
    /// has a button of its own.
    #[test]
    fn steps_name_places_as_they_are() {
        let all: Vec<Step> = TOURS
            .iter()
            .flat_map(|t| (t.steps)())
            .chain(SETS.iter().flat_map(|set| (set.tasks)()))
            .collect();
        for st in &all {
            for text in [st.title, st.note, st.hint.unwrap_or("")] {
                let low = text.to_lowercase();
                assert!(
                    !low.contains("tool rail") && !low.contains("side panel"),
                    "{:?}: names a place that isn't there: {text}",
                    st.title
                );
            }
        }
        for (tool, own) in [
            ("tools/Brush", "corners/brushes"),
            ("tools/Eraser", "corners/eraser"),
            ("tools/Select", "corners/select"),
            ("tools/Transform", "corners/transform"),
        ] {
            let s = State::demo();
            assert_eq!(
                crate::shell::corners::stand_in(&s, tool).as_deref(),
                Some(own),
                "{tool} lights its own button"
            );
        }
    }

    /// #1141: someone only here to draw sees the drawing sets (animation's behind More
    /// practice), in the groups' order, with one Start here: the first not done.
    #[test]
    fn practice_shows_what_fits_why_you_are_here() {
        let mut st = crate::settings::Settings::default();
        let all = shown_sets(&st, false);
        assert_eq!(all.len(), SETS.len(), "nothing asked: everything");
        st.here_for = vec!["draw".into()];
        let draw = shown_sets(&st, false);
        assert!(
            draw.iter().all(|x| !x.animation),
            "no animation sets for drawing"
        );
        for id in [
            "drawing",
            "layers",
            "selections",
            "colour",
            "shapes-text",
            "symmetry",
            "getting-around",
        ] {
            assert!(draw.iter().any(|x| x.id == id), "{id} shown for drawing");
        }
        assert_eq!(
            shown_sets(&st, true).len(),
            SETS.len(),
            "More practice: all"
        );
        assert!(
            draw.windows(2).all(|w| w[0].group <= w[1].group),
            "in the groups' order"
        );
        assert_eq!(start_here(&draw, &[]).map(|x| x.id), Some("drawing"));
        let done: Vec<String> = (0..(SETS[0].tasks)().len())
            .map(|i| task_id("drawing", i))
            .collect();
        assert_ne!(
            start_here(&draw, &done).map(|x| x.id),
            Some("drawing"),
            "the next one"
        );
        st.here_for = vec!["draw".into(), "animate".into()];
        assert_eq!(shown_sets(&st, false).len(), SETS.len());
    }

    /// Every string in the app's own source, but this file's (the menu items, actions and
    /// constants a check can name).
    fn source_strings() -> std::collections::HashSet<String> {
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut set = std::collections::HashSet::new();
        for p in files {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if name == "tour.rs" || name.ends_with("tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            let mut rest = text.as_str();
            while let Some(a) = rest.find('"') {
                let after = &rest[a + 1..];
                let Some(b) = after.find('"') else {
                    break;
                };
                set.insert(after[..b].to_string());
                rest = &after[b + 1..];
            }
        }
        set
    }

    /// Each practice check names something the app does: a shortcut it has, a window it
    /// watches, or a menu item or action its source spells that way.
    #[test]
    fn every_check_names_something_the_app_does() {
        let strings = source_strings();
        let named = |x: &str| {
            let x = x.trim_end_matches('*');
            x.is_empty() || strings.iter().any(|s| s.starts_with(x))
        };
        let kinds = [
            "file",
            "view",
            "help",
            "workspace",
            "canvas",
            "selection",
            "layer",
            "group",
            "colour",
            "palette",
            "note",
            "stage",
            "timeline",
        ];
        let mut bad = Vec::new();
        for set in SETS {
            for t in (set.tasks)() {
                let Wait::Did(keys) = t.wait else {
                    continue;
                };
                for k in keys {
                    let (kind, what) = k.split_once(':').expect("kind:what");
                    let ok = match kind {
                        "key" => crate::shell::shortcuts::ACTIONS
                            .iter()
                            .any(|a| a.id == what),
                        "open" => WATCHED.contains(&what),
                        // (the start page's gallery)
                        "gallery" => [
                            "moved",
                            "new-folder",
                            "duplicated",
                            "binned",
                            "reordered",
                            "drag-out",
                        ]
                        .contains(&what),
                        // (gestures and the pen's buttons)
                        "gesture" | "pen" => what == "*",
                        // (a text's styled run made)
                        "text" => ["run", "warped", "warp", "style"].contains(&what),
                        // (a speech balloon put round a text, #403)
                        "balloon" => what == "added",
                        // (a vector layer's strokes cut, bent, corrected or rebrushed in width)
                        "lines" => ["cut", "bent", "fixed", "width"].contains(&what),
                        // (a PDF's page or a GIF's frames brought in)
                        // (and brushes from Clip Studio or ibisPaint)
                        "import" => ["gif", "pdf", "sut", "ibispaint"].contains(&what),
                        // (a side panel tab floated)
                        "panel" => what == "float",
                        // (a plugin added or switched on, Settings › Plugins)
                        "plugin" => ["added", "on", "all-off", "action-ran"].contains(&what),
                        // (an action played on a folder of pictures, given a key or played by
                        // it, #404)
                        "actions" => ["folder", "key-set", "key"].contains(&what),
                        // (a script added, #404)
                        "script" => what == "added",
                        // (XP and its cards: the level bar looked at, the challenges, badges and
                        // a title; a drawing prompt started, S17-T22 to T27)
                        "xp" => [
                            "look",
                            "challenges",
                            "badges",
                            "title",
                            "picture",
                            "profile",
                        ]
                        .contains(&what),
                        "prompts" => what == "start",
                        // (Quick find's on-screen keyboard: brought up, a word swiped)
                        "palette" => ["keyboard", "swiped"].contains(&what),
                        // (a course started, a certificate saved, S17-T13/T28)
                        "courses" => ["start", "pdf"].contains(&what),
                        // (the monthly report fetched, S17-T14)
                        "report" => what == "open",
                        // (Simple or Studio mode switched to)
                        "mode" => ["simple", "studio"].contains(&what),
                        // (the start page's hub: a page opened, the next post, the
                        // Playbook, Post your work, the bell, Official in My Library)
                        "hub" => {
                            crate::shell::hub::Page::MENU
                                .iter()
                                .any(|(k, _)| *k == what)
                                || [
                                    "pack",
                                    "next post",
                                    "challenge",
                                    "playbook",
                                    "post your work",
                                    "bell",
                                    "official",
                                ]
                                .contains(&what)
                        }
                        // (an adjustment painted on)
                        "adjust" => what == "painted",
                        // (the quick ring: a colour chip, or any action on it)
                        "ring" => {
                            what == "colour"
                                || what == "action:*"
                                || what.strip_prefix("action:").is_some_and(|a| {
                                    crate::shell::ring::ring_actions().any(|x| x.id == a)
                                })
                        }
                        "act" => named(what.strip_prefix("File: ").unwrap_or(what)),
                        k if kinds.contains(&k) => named(what),
                        _ => false,
                    };
                    if !ok {
                        bad.push(format!("{} › {}: {k}", set.id, t.title));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Every Help entry has its practice: a task in a set, and the entry's practice line.
    #[test]
    fn every_help_entry_has_a_practice_task() {
        let mut missing = Vec::new();
        for e in &crate::shell::help::catalogue().features {
            if practice_for(&e.id).is_none() {
                missing.push(format!("{}: no task", e.id));
            }
            if e.practice.as_deref().is_none_or(str::is_empty) {
                missing.push(format!("{}: no practice line", e.id));
            }
        }
        assert!(missing.is_empty(), "{}", missing.join("\n"));
    }

    /// A key done before a task started doesn't count for it; one done after does.
    #[test]
    fn did_counts_only_what_came_after() {
        let mut s = State::demo();
        did(&mut s, "file:Save");
        let since = s.did.n;
        assert!(!did_since(&s, since, &["file:Save"]));
        did(&mut s, "layer:New group");
        assert!(did_since(&s, since, &["file:Save", "layer:New group"]));
        assert!(did_since(&s, since, &["layer:*"]));
        assert!(!did_since(&s, since, &["layer:New vector layer"]));
        for i in 0..400 {
            did(&mut s, format!("act:{i}"));
        }
        assert_eq!(s.did.log.len(), DID_KEPT, "only the latest kept");
    }
}
