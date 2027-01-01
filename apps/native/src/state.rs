//! The app's state as the interface sees it, and the actions the interface asks for.
//!
//! The shell's pieces (header, tools, panel, strips) read and change this, and push
//! [`Action`]s for what the engine must do (undo, play, a new drawing…). The interface never
//! touches the engine directly.

// (some of it is for the pieces still being built)
#![allow(dead_code)]

/// The four workspaces: tool and panel layouts over the same canvas and drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Workspace {
    Animate,
    Draw,
    Colour,
    /// the whole suite at once: the timeline, every drawing tool, the colour, the sheet
    Everything,
    Review,
}

impl Workspace {
    pub const ALL: [Workspace; 5] = [
        Workspace::Draw,
        Workspace::Animate,
        Workspace::Colour,
        Workspace::Everything,
        Workspace::Review,
    ];

    /// Whether it shows the timeline (Animate's, and Everything's).
    pub fn has_timeline(self) -> bool {
        matches!(self, Workspace::Animate | Workspace::Everything)
    }

    pub fn name(self) -> &'static str {
        match self {
            Workspace::Animate => "Animate",
            Workspace::Draw => "Draw",
            Workspace::Colour => "Colour",
            Workspace::Everything => "Everything",
            Workspace::Review => "Review",
        }
    }

    pub fn index(self) -> usize {
        Workspace::ALL.iter().position(|w| *w == self).unwrap_or(0)
    }

    /// From a name, as `--render` takes it ("animate", "Draw"…).
    pub fn parse(s: &str) -> Option<Workspace> {
        Workspace::ALL
            .into_iter()
            .find(|w| w.name().eq_ignore_ascii_case(s))
    }
}

/// A tool in the tool column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    Brush,
    Eraser,
    Fill,
    Lasso,
    Select,
    /// the magic wand (W): a click selects the area of a similar colour
    Wand,
    Transform,
    /// liquify (K): drags push the pixels around
    Liquify,
    /// smudge (S): the brush pushes the paint on the layer instead of laying colour
    Smudge,
    /// clone / heal (J): the brush copies the picture from a source (Alt+click sets it)
    Clone,
    /// gradient (Shift+G): a drag lays a linear or radial gradient
    Gradient,
    /// pen path (P): corners and smooth handles, then stroked with the brush or filled
    Pen,
    /// measure: a drag shows its length and angle
    Measure,
    /// select line (Shift+V): a vector layer's strokes picked, moved, scaled, turned
    Lines,
    Eyedropper,
    Text,
    Shape,
    Hand,
}

/// A layer as the panels and the timeline show it. The interface may change the name,
/// eye, lock, blend mode, clipping and alpha lock (they go to the painter, one undo step
/// each); the rest only says what the layer is.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// 'C': a drawing per exposure (cels); 'S': one drawing all cut long (static)
    pub kind: char,
    pub blend: brush::Blend,
    /// clipped to the layer below
    pub clip: bool,
    /// paint only where the layer has paint
    pub alpha_lock: bool,
    /// it has a mask, and the brush paints on it now
    pub mask: bool,
    pub editing_mask: bool,
    /// its group (0: none; see [`State::groups`])
    pub group: u32,
    /// an adjustment layer (no drawings: it changes what's below it)
    pub adjust: bool,
    /// a layer style is on (stroke, shadow or glow)
    pub styled: bool,
    /// a screentone shows its paint (see `brush::tone`)
    pub toned: bool,
    /// a text layer, a vector layer (kept editable in the current app)
    pub text: bool,
    pub lines: bool,
    /// a fill layer (a colour, gradient or pattern, kept editable)
    pub fill: bool,
    /// a fill layer of speed or focus lines
    pub speed_lines: bool,
    /// a smart layer (keeps the pixels it was made from: transforms don't blur it)
    pub smart: bool,
    /// a live copy of another layer
    pub live_copy: bool,
    /// a picture linked to its file (read again when the file changes)
    pub linked: bool,
    /// a shape layer (a rectangle, ellipse or line kept editable)
    pub shape: bool,
}

impl Default for Layer {
    fn default() -> Self {
        Layer {
            name: String::new(),
            visible: true,
            locked: false,
            kind: 'C',
            blend: brush::Blend::Normal,
            clip: false,
            alpha_lock: false,
            mask: false,
            editing_mask: false,
            group: 0,
            adjust: false,
            styled: false,
            toned: false,
            text: false,
            lines: false,
            fill: false,
            speed_lines: false,
            smart: false,
            live_copy: false,
            linked: false,
            shape: false,
        }
    }
}

/// A colorize mask (Krita's): flats for a vector layer from rough colour hints painted on
/// a layer of their own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorizeMask {
    /// the vector layer (painter id)
    pub lines: u32,
    /// the layer the flat colours go on (painter id)
    pub flats: u32,
    /// line gaps up to this wide (px) hold the colour back
    pub gap: f32,
}

/// A group of layers as the panel shows it (the painter's).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    /// 0–1
    pub opacity: f32,
    /// the group it's in (0: none) and its own blend mode (none: pass-through)
    pub parent: u32,
    pub blend: Option<brush::Blend>,
}

/// A note pinned to a frame (or the whole project), with its replies (`notes_ui`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Note {
    pub author: String,
    pub text: String,
    pub frame: u32,
    /// the author's colour (straight RGBA)
    pub colour: [f32; 4],
    /// dealt with (it stays, greyed)
    pub resolved: bool,
    /// where on the drawing it was left (document pixels; None: just the frame)
    pub at: Option<(f32, f32)>,
    /// for the whole project: it shows on every frame
    pub whole: bool,
    /// the same note in every app drawing together (made when it's left)
    pub id: u64,
    /// when it was left and last changed (ms since 1970; 0: not known)
    pub time: u64,
    pub edited: u64,
    pub replies: Vec<Reply>,
}

/// A reply to a note.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reply {
    pub author: String,
    pub text: String,
    /// ms since 1970
    pub time: u64,
}

/// A drawing's state in the Colour workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourStatus {
    ToDo,
    Flatted,
    Done,
}

/// What the interface asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Undo,
    Redo,
    /// a File menu item, by its text ("New…", "Open…", "Save"…)
    File(String),
    NewDrawing,
    Play,
    Stop,
    PreviousFrame,
    NextFrame,
    GoToFrame(u32),
    PreviousDrawing,
    NextDrawing,
    NewLayer,
    /// anything else, by name (for menu items not wired yet)
    Other(String),
}

/// Everything the shell shows and changes.
#[derive(Debug, Clone)]
pub struct State {
    pub workspace: Workspace,
    /// what the interface shows over the drawing this pass (the pill, …): a press there is
    /// the interface's, not the tool's
    pub canvas_ui: Vec<krayumi_ui::ui::Rect>,
    /// the pen's side button let go over the quick ring (where): it picks what's there
    pub ring_flick: Option<(f32, f32)>,
    /// shortcut actions pressed from the quick ring, waiting to be pressed as their keys
    /// (the shell takes them at its next pass)
    pub key_taps: Vec<&'static str>,
    /// the pointer's tool cursor over the canvas: the tool's icon and the hand's, put in the
    /// atlas each pass (`canvas::prepare_cursor`) for the cursor drawn with the newest input
    pub cursor_icons: crate::shell::canvas::CursorIcons,
    pub tool: Tool,
    /// the current colour (straight RGBA) and its name
    pub colour: [f32; 4],
    pub colour_name: String,
    /// the palette: its name, and each colour's name and colour
    pub palette_name: String,
    pub palette: Vec<(String, [f32; 4])>,
    /// every palette of the project (the one shown is `palette_at`'s, mirrored above)
    pub palettes: Vec<crate::shell::palettes::NamedPalette>,
    pub palette_at: usize,
    /// palette colours changed everywhere and drawings switched to a variant (practice)
    pub relinks: u32,
    /// the cut being worked on
    pub cut_name: String,
    /// the Brush's brush and the Eraser's (ids in the brush library: `shell/engine/brushes`)
    pub brush_id: String,
    pub eraser_id: String,
    /// Smudge's own brush (its own size too: [`State::sync_tool_brush`])
    pub smudge_id: String,
    /// the tool whose size `brush_scale` is ("brush", "eraser" or "smudge")
    pub sized_for: &'static str,
    /// the second colour (a brush's colour dynamics blend to it; the Colour tab swaps it)
    /// the colour before this one (X swaps back to it), and the colour as last settled
    /// (a drag on a slider or the field settles when it's let go)
    pub colour_before: [f32; 4],
    pub colour_settled: [f32; 4],
    pub colour2: [f32; 4],
    /// the size, as a multiple of the brush's own (the current app's size: 1 = as the brush
    /// is made, ¼ to 64)
    pub brush_scale: f32,

    /// the side panel's tab, per workspace
    pub panel_tab: [usize; Workspace::ALL.len()],
    pub layers: Vec<Layer>,
    pub active_layer: usize,
    /// the layers' groups (a layer names its own): changes go to the painter
    pub groups: Vec<Group>,
    /// the masks' small pictures, by the painter's layer id (the engine makes them)
    pub mask_thumbs: std::collections::BTreeMap<u32, crate::shell::engine::frames::Thumb>,
    /// the current frame (0-based), the cut's length, its frame rate
    pub frame: u32,
    pub frames: u32,
    pub fps: u32,
    /// the drawing's print resolution, pixels an inch (None: none set, the app's own:
    /// [`State::dpi`])
    pub print_dpi: Option<u32>,
    pub playing: bool,
    pub onion: bool,
    /// shift & trace: the onion skin's drawings moved to line them up (only how they show)
    pub shift: crate::shell::engine::frames::onion::Shift,
    /// frames pinned to the light table, and the scene and cut they're in (a view's, as the
    /// current app keeps them: another cut lets them go)
    pub pins: Vec<u32>,
    pub pins_in: (usize, usize),
    /// each layer's production stage (the painter's layer id → one of
    /// `ppstudio::STAGES`); a layer with none belongs to every stage
    pub stages: std::collections::BTreeMap<u32, String>,
    /// colour labels (S23-T31, `engine::labels`): layer (painter id) → label 1–8, group
    /// (painter group id) → label; the labels' names (empty: their colours'); the rows the
    /// timeline and layers panel show (0: every one); the Colour labels card is open
    pub labels: std::collections::BTreeMap<u32, u8>,
    pub group_labels: std::collections::BTreeMap<u32, u8>,
    pub label_names: Vec<String>,
    pub label_show: u8,
    pub labels_ui: bool,
    /// what changing the frame rate keeping the timing did (S23-T24), shown until closed
    pub rate_report: Option<crate::shell::engine::frames::rate::RateReport>,
    /// titles that animate (S23-T18) and the Animate title card
    pub title_anims: Vec<crate::shell::engine::titles::TitleAnim>,
    pub title_card: Option<crate::shell::engine::titles::TitleCard>,
    /// the Hand off to an editor window (S23-T23)
    pub handoff: crate::shell::engine::handoff::HandoffUi,
    /// shading layers' tones (painter's layer id → sRGB): picking the layer makes it the
    /// colour painted with (Set up colour layers' Shadow and Highlight; `tools::colour`)
    pub tones: std::collections::BTreeMap<u32, [u8; 3]>,
    /// colorize masks: the hints layer (painter id) → the mask (see
    /// `engine::colorize`)
    pub colorize: std::collections::BTreeMap<u32, ColorizeMask>,
    /// keyframed properties: layer (painter id) → its keys, by frame (`engine::motion`)
    pub motion: std::collections::BTreeMap<u32, Vec<ppstudio::MotionKey>>,
    /// parent layers (S23-T08): layer → the layer whose motion carries it (painter ids)
    pub parents: std::collections::BTreeMap<u32, u32>,
    /// pivots (S23-T08): layer → the point it turns and sizes about (canvas px)
    pub pivots: std::collections::BTreeMap<u32, (f32, f32)>,
    /// the motion card's next canvas click places the pivot
    pub pivot_pick: bool,
    /// actions: the steps being recorded (None: not recording), and the card open
    pub actions_rec: Option<Vec<crate::shell::engine::actions::Step>>,
    pub actions_ui: bool,
    /// the action (by place) waiting for the key that will play it (#404)
    pub actions_key: Option<usize>,
    /// the key pressed while one waits (its keysym and Ctrl, Shift, Alt)
    pub actions_key_pressed: Option<(String, bool, bool, bool)>,
    /// the key that played an action, while it's held (held, it plays once)
    pub actions_key_held: Option<String>,
    /// the motion keys card, open on this layer (painter id)
    pub motion_ui: Option<u32>,
    /// the motion path's anchor (S23-T01): the card's layer and its middle at rest
    /// (canvas px), worked out when the card opens on it
    pub motion_anchor: Option<(u32, (f32, f32))>,
    /// the card's curve or a slider held (not an undo step until let go)
    pub motion_held: bool,
    /// a timing curve copied in the card, to paste on another key
    pub motion_curve_copy: Option<[f32; 4]>,
    /// timing curves shaped and paths bent so far (the practice's check)
    pub motion_shaped: u32,
    /// the motion card's tab: 0 the keys, 1 the timing curve
    pub motion_tab: usize,
    /// live recording (#405) armed in the motion card: while it plays, the pen held on the
    /// canvas moves the layer and keys every frame it passes; a take going on; takes done
    pub motion_live: bool,
    pub motion_recording: bool,
    pub motion_live_takes: u32,
    /// scripts run (#404; practice's check)
    pub scripts_run: u32,
    /// layer comps (`engine::comps`), the one last shown or kept, and their card open
    pub comps: Vec<crate::shell::engine::comps::Comp>,
    pub comp_on: Option<usize>,
    pub comps_ui: bool,
    /// the Help window (`shell::help_ui`)
    pub help: crate::shell::help_ui::HelpUi,
    /// the command palette (Ctrl+Space)
    pub command_palette: crate::shell::palette::PaletteUi,
    /// a tour under way, and the tours' list open (`shell::tour`)
    pub tour: Option<crate::shell::tour::Run>,
    /// the optional extras' first-run setup and offers (`shell::features`)
    pub features: crate::shell::features::FeaturesUi,
    pub tours_ui: bool,
    pub tours_was: bool,
    /// the practice sets' list open
    pub practice_ui: bool,
    pub practice_was: bool,
    /// guide mode, "What's this?" (`shell::guide`)
    pub guide: crate::shell::guide::GuideUi,
    /// Help's Show me under way (`shell::spotlight`)
    pub spotlight: Option<crate::shell::spotlight::Spot>,
    /// the 3D view: its model, how it's seen, the view drawn (`engine::paint3d`)
    pub paint3d: crate::shell::engine::paint3d::Paint3d,
    /// the pose mannequin (`engine::mannequin`): its card, guide layers, gesture practice
    pub mannequin: crate::shell::engine::mannequin::Mannequin,
    /// the sketchbook (`engine::sketch`): whether this project is one, its view, frames
    pub sketch: crate::shell::engine::sketch::SketchUi,
    /// the project's branches (`engine::branches`): the Branches tab, Compare
    pub branches: crate::shell::engine::branches::BranchesUi,
    /// Drawing review (`engine::check`): its card, results, Settings › Drawing checks
    pub check: crate::shell::engine::check::CheckUi,
    /// the animation coach (`engine::coach`): its card and notes
    pub coach: crate::shell::engine::coach::CoachUi,
    /// the keyboard's been used to move round the window (Tab) since the app opened (practice
    /// checks it)
    pub keyboard_used: bool,
    /// what was done lately: menu items, shortcut keys, actions (practice checks it;
    /// `tour::did`)
    pub did: crate::shell::tour::Did,
    /// artboards (`engine::artboards`), and their card open
    pub artboards: Vec<crate::shell::engine::artboards::Artboard>,
    pub artboards_ui: bool,
    /// the navigator's picture held: the grab's offset from the view's centre (document
    /// pixels; zero when it was pressed outside the view's box: the view jumps there)
    pub nav_grab: Option<(f32, f32)>,
    /// how many times the navigator moved the view (practice checks it)
    pub nav_moves: u32,
    /// how many times layers were aligned or spread out, a selection stroked, a colour
    /// picked from the screen (practice checks them)
    pub aligns: u32,
    pub sel_strokes: u32,
    pub screen_picks: u32,
    /// a colour being picked from the screen (the Colour tab's Pick from screen)
    pub screen_pick: Option<crate::screen_pick::Picking>,
    /// View › New view: the canvas split in two, the other side's view (`views_ui`)
    pub split: Option<crate::shell::views_ui::Split>,
    /// View › Facing pages (#403): the second view keeps the page facing this one
    pub facing: bool,
    /// the projects open in tabs (`tabs_ui`; the window's loop keeps the others)
    pub tabs: crate::shell::tabs_ui::TabsUi,
    /// the moodboard (`moodboard_ui`; kept in the project)
    pub board: crate::shell::moodboard_ui::Board,
    /// the Notes window, a reply being written, deleted notes' ids (`notes_ui`)
    pub notes_ui: crate::shell::notes_ui::NotesUi,
    /// the colour mixer pad (`shell::mixer_ui`)
    pub mixer: crate::shell::mixer_ui::Mixer,
    /// game controllers and tablet pads seen, and what's waited for (`shell::devices_ui`)
    pub devices: crate::shell::devices_ui::Devices,
    /// Settings › Account and the community brushes' sync (S21-T12)
    pub account: crate::shell::account_ui::AccountUi,
    /// XP and levels (S17-T22, `shell::xp_ui`): the ledger, its sending, a level-up shown
    pub xp: crate::shell::xp_ui::XpUi,
    /// the endless daily challenge's prompts (S17-T21, `shell::prompts_ui`)
    pub prompts: crate::shell::prompts_ui::PromptsUi,
    /// courses and their certificates (S17-T13, T28, `shell::courses_ui`)
    pub courses: crate::shell::courses_ui::CoursesUi,
    /// the monthly progress report (S17-T14, `shell::reports_ui`)
    pub reports: crate::shell::reports_ui::ReportsUi,
    /// your profile (S17-T29, `shell::profile_ui`)
    pub profile: crate::shell::profile_ui::ProfileUi,
    /// thick-paint layers and their companions, and the light on them (`engine::impasto`)
    pub thick: Vec<crate::shell::engine::impasto::Thick>,
    /// a manga page's panels (`engine::panels`), and the Manga panels window
    pub page: Option<crate::shell::engine::panels::Page>,
    /// the Drills window and the drill being played (`engine::drills`)
    pub drills: crate::shell::engine::drills::DrillsUi,
    /// drawing time counted (S19-T12, `engine::drawtime`)
    pub drawtime: crate::shell::engine::drawtime::Tracker,
    /// break reminders (S15-T18): drawing since the last break, and the reminder showing
    pub breaks: crate::shell::engine::drawtime::Breaks,
    /// Coach mode: guided drawing through a picture (`engine::guided`)
    pub guided: crate::shell::engine::guided::GuidedUi,
    pub panels_ui: crate::shell::engine::panels::PanelsUi,
    /// roughs being inked over, as they were (`engine::ink_over`), and how often Ink over
    /// the rough was used (for practice)
    pub ink_overs: Vec<crate::shell::engine::ink_over::InkOver>,
    pub inked_over: u32,
    pub thick_light: crate::shell::engine::impasto::Light,
    /// the helpers' drawings for the layer's drawings (`impasto::follow`)
    pub thick_drawings: crate::shell::engine::impasto::Drawings,
    /// the image hose the Brush paints with (its name; `engine::hose`), if one is picked
    pub hose: Option<String>,
    /// a numbered palette's colours as numbered (`engine::pixel_art::tick`)
    pub pixel_slots: Vec<[u8; 3]>,
    /// its colour changes, for undo and redo to take the palette with them
    pub pixel_recolours: Vec<crate::shell::engine::pixel_art::Recolour>,
    /// pixel-art mode and its settings, kept with the project (`engine::pixel_art`)
    pub pixel: crate::shell::engine::pixel_art::PixelArt,
    /// greyscale project (paint the values in grey, then colour them), kept with the project
    /// (`engine::greyscale`)
    pub grey: crate::shell::engine::greyscale::Greyscale,
    /// normal-map layers and their settings, kept with the project (`engine::normal_map`)
    pub normals: crate::shell::engine::normal_map::NormalMaps,
    /// the Normal map window, when open
    pub normal_ui: Option<crate::shell::engine::normal_map::NormalUi>,
    /// guide sets kept with the project (`engine::guide_sets`)
    pub guide_sets: Vec<crate::shell::engine::guide_sets::GuideSet>,
    /// the gamut mask on the colour wheel, kept with the project (`shell::gamut`)
    pub gamut: Option<crate::shell::gamut::Mask>,
    /// picks made on the wheel through a mask (practice counts them)
    pub gamut_picks: u32,
    /// shading tints used or kept from the Colour panel, Fill all regions done, wand
    /// selections from the reference's lines (for practice)
    pub shade_picks: u32,
    /// lines coloured from the flats (for practice)
    pub lines_coloured: u32,
    /// steady-lines presets picked (for practice)
    pub steady_picks: u32,
    pub flatted: u32,
    pub wand_line_picks: u32,
    /// strokes begun on a shading layer in its tone (for practice)
    pub tone_strokes: u32,
    /// of those, on a shadow (Multiply) layer and on a highlight one (for practice)
    pub shadow_strokes: u32,
    pub light_strokes: u32,
    /// spot heals, patches and content-aware fills done (for practice)
    pub heals: [u32; 3],
    /// selections kept with the project (`engine::saved_sel`)
    pub selections: Vec<crate::shell::engine::saved_sel::SavedSel>,
    /// the ease new keys get
    pub motion_ease: String,
    /// what the canvas shows by stage (a view, never the document): "all", one of
    /// `frames::VIEW_PRESETS`' ids, or "custom" (`view_custom`'s stages)
    pub stage_view: String,
    pub view_custom: Vec<String>,
    /// the stage light table: a stage's drawings faintly under the view (None: off), at
    /// this opacity (0.05–1), in non-photo blue (a view: never exported)
    pub table_stage: Option<String>,
    pub table_opacity: f32,
    /// the colour the light table's lines show in (0xRRGGBB; None: their own colours)
    pub table_tint: Option<u32>,
    /// each layer's mouth chart (by the painter's layer id): shape → drawing
    pub mouths: std::collections::BTreeMap<u32, crate::shell::engine::lipsync::Chart>,
    /// the drawing library's sets (kept in the timeline, as the mouth charts are)
    pub library: Vec<crate::shell::engine::library::LibSet>,
    /// the Drawing library window
    pub library_ui: crate::shell::engine::library::LibraryUi,
    /// bones: each rigged layer's rig (kept in the timeline, as the mouth charts are)
    pub rigs: std::collections::BTreeMap<u32, crate::shell::engine::bones::Rig>,
    /// rig animations saved to reuse on other characters (S23-T05)
    pub cycles: Vec<ppstudio::RigCycle>,
    /// the Bones card
    pub bones_ui: crate::shell::engine::bones::BonesUi,
    /// frames coming in (an image sequence, a video's): how many so far
    pub frames_in: Option<usize>,
    /// the Film dialog, while it's open
    pub film: Option<crate::shell::engine::film::FilmUi>,
    /// the Lip-sync dialog, while it's open
    pub lipsync: Option<crate::shell::engine::lipsync::LipSyncUi>,
    /// the Replay window, while a replay is open
    pub replay: Option<crate::shell::engine::replay::ReplayUi>,
    /// Export › For games and the web: its window
    pub game_export: crate::shell::engine::game_export::GameUi,
    /// Export for screens (#403): its window
    pub screens: crate::shell::engine::screens::ScreensUi,
    /// a PDF's page picker (File › Import… of a PDF)
    pub pdf: Option<crate::shell::engine::pdf_in::PdfUi>,
    /// Redraw at a higher resolution: the window, while it's open
    pub redraw: Option<crate::shell::engine::redraw::RedrawUi>,
    /// Line weight: the window, while it's open
    pub line_weight: Option<crate::shell::engine::line_weight::WeightUi>,
    /// the paper animation window (S23-T12)
    pub paper: crate::shell::engine::paper::PaperUi,
    /// the Storyboard window (S23-T10)
    pub storyboard: crate::shell::engine::board::BoardUi,
    /// the Batch export window (S23-T11)
    pub batch: crate::shell::engine::batch::BatchUi,
    /// the reference video under the drawing (S23-T15; saved with the project), the frame
    /// showing now, and its card while it's open
    pub video_ref: Option<crate::shell::engine::video_ref::VideoRef>,
    pub video_pic: Option<crate::shell::engine::video_ref::VideoPic>,
    pub video_card: Option<crate::shell::engine::video_ref::VideoCard>,
    pub video_status: crate::shell::engine::video_ref::VideoStatus,
    /// animated clips and the places they're used (S23-T17; saved with the project), and
    /// their card while it's open
    pub anim_clips: Vec<crate::shell::engine::clips::AnimClip>,
    pub clip_uses: Vec<crate::shell::engine::clips::ClipUse>,
    pub clips_card: Option<crate::shell::engine::clips::ClipsCard>,
    /// the walk-cycle helper's card (S23-T19)
    pub walk: Option<crate::shell::engine::walk::WalkUi>,
    /// the Live performance window
    pub perform: Option<crate::shell::engine::perform::PerformUi>,
    /// the Living lines card (Boil…), and its choices as last used
    pub boil: Option<crate::shell::engine::boil::BoilUi>,
    pub boil_last: crate::shell::engine::boil::BoilUi,
    /// the Pencil test window (S23-T22), and the layer it last shot onto
    pub pencil: Option<crate::shell::engine::pencil_test::PencilUi>,
    pub pencil_layer: Option<u32>,
    /// the Track a point card (S23-T33)
    pub track: Option<crate::shell::engine::track::TrackUi>,
    /// the Light and shadow card (S23-T32)
    pub light: Option<crate::shell::engine::light::LightUi>,
    /// the Light sources card (Guides › Light sources…), and the light map the canvas shows
    /// while the lights are on
    pub light_guide: Option<crate::shell::engine::light_guide::LightGuideUi>,
    pub light_map: Option<crate::shell::engine::light_guide::LightMap>,
    /// the colour script window (S23-T30)
    pub colour_script: crate::shell::engine::colour_script::ScriptUi,
    /// the Phone helper window (S15-T16)
    pub phone: crate::shell::phone_ui::PhoneUi,
    /// the missed-fill checker's card (S23-T28)
    pub fill_check: Option<crate::shell::engine::fill_check::FillCheckUi>,
    /// the Camera shake card (S23-T25)
    pub shake: Option<crate::shell::engine::shake::ShakeUi>,
    /// the In-betweens card and its review strip (S8-T02, S8-T05)
    pub inbetween: Option<crate::shell::engine::inbetween::InbetweenUi>,
    /// the Smear and motion blur card (S8-T04)
    pub smear: Option<crate::shell::engine::smear::SmearUi>,
    /// the Camera moves card (S9-T05): the cut's camera keys, presets and the multiplane
    pub camera_ui: Option<crate::shell::engine::camera::CameraUi>,
    /// the Finishing card (S9-T04): a cut's glow, gradient, grain…, the layers' roles
    pub finish_ui: Option<crate::shell::engine::finish::FinishUi>,
    /// playback shows the cuts' finishing (made ahead, as fast playback's pictures)
    pub finish_play: bool,
    /// the multiplane (S9-T05): layer (painter id) → how far it is from the camera (1: as
    /// drawn; `ppstudio::DEPTH_MIN`–`DEPTH_MAX`)
    pub depths: std::collections::BTreeMap<u32, f32>,
    /// what each layer is when a cut is finished (S9-T04): layer (painter id) → one of
    /// `ppstudio::LAYER_ROLES` (none: a cel)
    pub roles: std::collections::BTreeMap<u32, String>,
    /// the Record sound card (S19-T10)
    pub recording: Option<crate::shell::engine::recording::RecordUi>,
    /// the Particles window (S19-T09)
    pub particles: Option<crate::shell::engine::particles::ParticlesUi>,
    /// the Webtoon strips card (S19-T17)
    /// game sprite data: tags, slices, tilemaps, and their card (S19-T15)
    pub sprite: crate::shell::engine::sprite::Sprite,
    /// the Find references card (S19-T14)
    pub ref_find: crate::shell::engine::ref_find::FindUi,
    /// the reference pictures' credits, by their file (pictures found in the app)
    pub ref_credits: std::collections::BTreeMap<String, crate::shell::engine::ref_find::Credit>,
    pub webtoon: Option<crate::shell::engine::webtoon::WebtoonUi>,
    /// the Print card (S19-T16)
    pub print: Option<crate::shell::engine::print::PrintUi>,
    /// the 3D scene of props to draw over, and its window (S19-T07)
    pub scene3d: crate::shell::engine::scene3d::SceneState,
    /// live watercolour: wet paint, the canvas's tilt, the dryer or blot (S19-T08)
    pub live: crate::shell::engine::live_paint::LiveUi,
    /// the Shot board window (S23-T20)
    pub shots: crate::shell::engine::shots::ShotsUi,
    /// the Sound mixer card (S23-T16)
    pub sound_mixer: Option<crate::shell::engine::sound::mixer::MixerUi>,
    /// the Re-time card (S23-T14)
    pub retime: Option<crate::shell::engine::frames::retime::RetimeUi>,
    /// the Timing chart card (S8-T01), while it's open
    pub chart: Option<crate::shell::engine::spacing::ChartUi>,
    /// the Timesheets window (S23-T09)
    pub timesheet: crate::shell::engine::timesheet::TimesheetUi,
    /// the Convert to vector layer window, and how often it converted (for practice)
    pub scan_lines: Option<crate::shell::engine::scan_lines::ScanUi>,
    pub scans_converted: u32,
    /// the Find beats dialog, while it's open
    pub beats: Option<crate::shell::engine::beats::BeatsUi>,
    /// Adjustments (Ctrl+U): the panel's settings while it's open
    pub adjust: Option<crate::shell::engine::adjust::AdjustUi>,
    /// the update offered, its download (the corner card)
    pub update: crate::shell::update_ui::UpdateUi,
    /// the start-up screen while the app loads
    pub splash: crate::shell::splash::Splash,
    /// Report a bug: its window (the bug button in the top-right corner)
    pub bug: crate::shell::bug_ui::BugUi,
    /// File › Post to the community…: its window (S24-T05)
    pub post: crate::shell::post_ui::PostUi,
    /// File › Share link…: its window (S17-T07, T08)
    pub share: crate::shell::share_ui::ShareUi,
    /// File › Cloud projects…: its window (S17-T03, T17)
    pub cloud: crate::shell::cloud_ui::CloudUi,
    /// "Krayumi closed unexpectedly" (the last run crashed, or the device was lost)
    pub crash: crate::shell::crash_ui::CrashUi,
    /// the start page's gallery: the projects folder's projects and folders
    pub gallery: crate::shell::gallery::GalleryUi,
    /// the timeline's frame width (its zoom), logical pixels
    pub frame_width: f32,
    /// drawings in this cut on the active layer (for the Draw workspace's strip)
    pub drawings: u32,
    pub drawing: u32,
    /// the Colour workspace's drawings and their state
    pub to_colour: Vec<ColourStatus>,
    pub notes: Vec<Note>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// what the interface asked for this pass, for the app to carry out
    pub actions: Vec<Action>,
    /// how the document sits in the canvas card
    pub view: crate::shell::view::View,
    /// how the canvas looks for checking light and dark (only on screen)
    pub look: crate::shell::view::Look,
    /// text for the clipboard (the app puts it there after the pass)
    pub copy_text: Option<String>,
    /// a picture for the system's clipboard (straight RGBA, width, height): what Copy took,
    /// or the whole canvas (Copy canvas), for pasting into other apps
    pub copy_picture: Option<(Vec<u8>, u32, u32)>,
    /// the timelapse player, while it's up
    pub player: Option<crate::shell::player_ui::PlayerUi>,
    /// the Pen test, while it's up
    pub pen_test: Option<crate::shell::pentest_ui::PenTest>,
    /// the pen being calibrated (#1131), while it is
    pub pen_calibrate: Option<crate::shell::pen_calibrate::Calibration>,
    /// the composition creator (while it's up), its file dialogs
    pub composer: crate::shell::compose_ui::Composer,
    /// the Film dialog's length, asked for by the timelapse player (its speed)
    pub film_seconds: Option<f32>,
    /// pixels being moved, shown over the document (from the engine)
    pub moving: Option<crate::shell::view::Moving>,
    /// the canvas tools' state the interface shows (`shell/engine/tools.rs`)
    pub tooling: crate::shell::engine::tools::ToolsUi,
    /// the open project on disk (`shell/engine/files.rs`)
    pub project: crate::shell::engine::files::ProjectUi,
    /// the export dialog and progress (`shell/engine/export.rs`)
    pub export: crate::shell::engine::export::ExportUi,
    /// time to close the app (a Quit asked and answered: set by the files part, or at once
    /// when nothing handles Quit)
    pub quit_now: bool,
    /// which document is open: goes up each time one replaces another (a project opened, a
    /// new one; set by the files part)
    pub doc_id: u32,
    /// an export running: frames done and how many in all (set by the export, for the
    /// window's `--stats` too)
    pub export_progress: Option<(u32, u32)>,
    /// the cut's exposure sheet (`shell/engine/frames.rs`)
    pub sheet: crate::shell::engine::frames::Sheet,
    /// every scene and cut; the open one's tracks are the sheet's
    /// (`shell/engine/frames/cuts.rs`)
    pub cuts: crate::shell::engine::frames::cuts::Cuts,
    /// the scene's sound: its clips on the timeline (`shell/engine/sound`)
    pub sound: crate::shell::engine::sound::SoundUi,
    /// drawing together: the session, its members, chat (`shell/engine/together`)
    pub together: crate::shell::engine::together::TogetherUi,
    /// the game being played in a live collaboration, as it shows (`shell/engine/games`)
    pub games: crate::shell::engine::games::GamesUi,
    /// the settings (`crate::settings`): the shell keeps them when they change
    pub settings: crate::settings::Settings,
    /// the start page (`shell/home.rs`): showing, its lists
    pub home: crate::shell::home::HomeUi,
    /// the start page as a hub: its page, the bell, Resources, My Library, Community
    pub hub: crate::shell::hub::HubUi,
    /// the app's own windows over the shell: New project, Settings, About, Project
    /// settings… (`shell/dialogs.rs`)
    pub dialogs: crate::shell::dialogs::DialogsUi,
    /// each shell piece's own state (each defined in its piece's file)
    pub header: crate::shell::header::HeaderState,
    pub tools: crate::shell::tools::ToolsState,
    pub panel: crate::shell::panel::PanelState,
    pub strips: crate::shell::strips::StripsState,
}

/// The most pixels an inch a drawing's print resolution can be.
pub const MOST_DPI: u32 = 9600;

impl State {
    /// The drawing's print resolution, pixels an inch: its own, else the app's (Settings'
    /// rulers, 300 unless changed).
    pub fn dpi(&self) -> f64 {
        match self.print_dpi {
            Some(d) => d as f64,
            None => self.settings.ppi as f64,
        }
    }

    /// The brush the current tool paints with (the Eraser's own; the Brush's otherwise).
    pub fn paint_brush(&self) -> &str {
        match self.tool {
            Tool::Eraser => &self.eraser_id,
            Tool::Smudge => &self.smudge_id,
            _ => &self.brush_id,
        }
    }

    /// Which of the three brushes the current tool paints with: "eraser", "smudge" or
    /// "brush" (every other tool).
    pub fn brush_slot(&self) -> &'static str {
        match self.tool {
            Tool::Eraser => "eraser",
            Tool::Smudge => "smudge",
            _ => "brush",
        }
    }

    /// Each of the Brush, the Eraser and Smudge keeps its own size: when the tool picked
    /// paints with another of them, the size goes with the one left and comes back with
    /// the one picked. The Eraser's and Smudge's brushes are kept in Settings (every frame,
    /// before the engine paints).
    pub fn sync_tool_brush(&mut self) {
        let slot = self.brush_slot();
        if slot != self.sized_for {
            let sizes = &mut self.settings.tool_sizes;
            sizes.insert(self.sized_for.to_string(), self.brush_scale);
            if let Some(&k) = sizes.get(slot) {
                self.brush_scale = k;
            }
            self.sized_for = slot;
        }
        for (k, id) in [("eraser", &self.eraser_id), ("smudge", &self.smudge_id)] {
            if self.settings.tool_brushes.get(k) != Some(id) {
                self.settings.tool_brushes.insert(k.to_string(), id.clone());
            }
        }
    }

    /// How wide the current brush paints at its size (document pixels).
    pub fn brush_px(&self) -> f32 {
        crate::shell::engine::brushes::diameter(self.paint_brush(), self.brush_scale)
    }

    /// Sets the size so the current brush paints `px` across (checks and tests).
    pub fn set_brush_px(&mut self, px: f32) {
        let natural = crate::shell::engine::brushes::parsed(self.paint_brush())
            .map_or(0.0, |b| b.get(hokusai::BrushSetting::Radius).base_value);
        self.brush_scale = 2f32.powf((px.max(0.5) / 2.0).ln() - natural);
    }

    /// What the app starts on: the start page, over an empty project (one layer, one empty
    /// drawing; Settings' new-project size), with `settings` applied.
    pub fn start(settings: crate::settings::Settings) -> State {
        let mut s = State::blank(settings);
        s.home.show();
        s
    }

    /// An empty project ("Untitled": one layer, one empty drawing, the default palette,
    /// Settings' frame rate), as File › New makes it.
    pub fn blank(settings: crate::settings::Settings) -> State {
        use crate::shell::engine::frames::{Cel, Mark, Sheet, Track};
        let mut s = State::demo();
        s.layers = vec![Layer {
            name: "Layer 1".into(),
            ..Default::default()
        }];
        let mut t = Track::new(0, 'C');
        t.cels.push(Cel::new(0, 1, Mark::None));
        s.sheet = Sheet {
            tracks: vec![t],
            ..Default::default()
        };
        s.sound = Default::default();
        s.video_ref = None;
        s.video_pic = None;
        s.video_card = None;
        s.anim_clips.clear();
        s.clip_uses.clear();
        s.clips_card = None;
        s.walk = None;
        s.boil = None;
        s.perform = None;
        s.fill_check = None;
        s.shake = None;
        s.inbetween = None;
        s.smear = None;
        s.camera_ui = None;
        s.finish_ui = None;
        s.depths.clear();
        s.roles.clear();
        s.shots.close();
        s.title_anims.clear();
        s.title_card = None;
        s.rate_report = None;
        s.frames = 1;
        s.frame = 0;
        s.fps = settings.new_fps;
        s.print_dpi = None;
        s.active_layer = 0;
        s.cut_name = "Cut 1".into();
        s.cuts = Default::default();
        (s.palette_name, s.palette) = crate::shell::engine::files::default_palette();
        s.notes.clear();
        s.to_colour.clear();
        (s.drawings, s.drawing) = (1, 0);
        s.project.name = "Untitled".into();
        s.view.doc_w = settings.new_width;
        s.view.doc_h = settings.new_height;
        s.together.name = settings.share_name.clone();
        s.onion = settings.onion.on;
        // a new project's brush: Settings' (one that's there), else the round nib
        let b = settings.default_brush.trim();
        s.brush_id = if !b.is_empty() && crate::shell::engine::brushes::parsed(b).is_some() {
            b.to_string()
        } else {
            crate::shell::engine::brushes::STARTING_BRUSH.to_string()
        };
        // the Eraser's and Smudge's own brushes, as they were last (Smudge, before it had
        // its own: the Brush's, so nobody's smudging changes)
        let kept = |k: &str| {
            settings
                .tool_brushes
                .get(k)
                .filter(|id| crate::shell::engine::brushes::parsed(id).is_some())
                .cloned()
        };
        if let Some(id) = kept("eraser") {
            s.eraser_id = id;
        }
        s.smudge_id = kept("smudge").unwrap_or_else(|| s.brush_id.clone());
        // a new canvas's grid: Settings' size (0: an eighth of the canvas)
        s.tooling.guides = crate::shell::engine::tools::guides::default_guides(
            s.view.doc_w as f32,
            s.view.doc_h as f32,
        );
        if settings.grid_size > 0 {
            s.tooling.guides.grid.size = settings.grid_size as f32;
        }
        s.settings = settings;
        s
    }

    /// The design's example project (the artboards' content), for the shell before a real
    /// project is open and for screenshots.
    pub fn demo() -> State {
        use krayumi_ui::theme::hex;
        State {
            workspace: Workspace::Animate,
            canvas_ui: Vec::new(),
            ring_flick: None,
            key_taps: Vec::new(),
            cursor_icons: Default::default(),
            tool: Tool::Brush,
            colour: hex(0x16161A),
            colour_name: "Ink".into(),
            palettes: Vec::new(),
            palette_at: 0,
            relinks: 0,
            palette_name: "Mina’s palette".into(),
            cut_name: "Cut 2".into(),
            palette: vec![
                ("Ink".into(), hex(0x16161A)),
                ("Coral".into(), hex(0xE8492F)),
                ("Sun".into(), hex(0xFFD84D)),
                ("Leaf".into(), hex(0x5FD08A)),
                ("Sky".into(), hex(0x3D6BFF)),
                ("Plum".into(), hex(0x7C6CF0)),
                ("Skin".into(), hex(0xF2C3A0)),
                ("Shadow".into(), hex(0x8C7B9E)),
                ("Paper".into(), hex(0xF6F4EF)),
                ("Grey".into(), hex(0xA9A8AE)),
                ("Brick".into(), hex(0xA8432C)),
                ("Night".into(), hex(0x2A2F4A)),
            ],
            brush_id: crate::shell::engine::brushes::DEFAULT_BRUSH.into(),
            eraser_id: crate::shell::engine::brushes::DEFAULT_ERASER.into(),
            smudge_id: crate::shell::engine::brushes::DEFAULT_BRUSH.into(),
            sized_for: "brush",
            colour2: [1.0, 1.0, 1.0, 1.0],
            colour_before: [1.0, 1.0, 1.0, 1.0],
            colour_settled: hex(0x16161A),
            brush_scale: 1.0,

            panel_tab: [0; Workspace::ALL.len()],
            layers: vec![
                Layer {
                    name: "Clean".into(),
                    visible: true,
                    locked: false,
                    kind: 'C',
                    ..Default::default()
                },
                Layer {
                    name: "Tie-down".into(),
                    visible: true,
                    locked: false,
                    kind: 'C',
                    ..Default::default()
                },
                Layer {
                    name: "Rough".into(),
                    visible: true,
                    locked: false,
                    kind: 'C',
                    ..Default::default()
                },
                Layer {
                    name: "Background".into(),
                    visible: true,
                    locked: true,
                    kind: 'S',
                    ..Default::default()
                },
            ],
            active_layer: 0,
            groups: Vec::new(),
            mask_thumbs: Default::default(),
            frame: 14,
            frames: 48,
            fps: 24,
            print_dpi: None,
            playing: false,
            onion: true,
            shift: Default::default(),
            pins: Vec::new(),
            pins_in: (0, 0),
            stages: Default::default(),
            labels: Default::default(),
            group_labels: Default::default(),
            label_names: Vec::new(),
            label_show: 0,
            labels_ui: false,
            rate_report: None,
            title_anims: Vec::new(),
            title_card: None,
            handoff: Default::default(),
            tones: Default::default(),
            colorize: Default::default(),
            motion: Default::default(),
            parents: Default::default(),
            pivots: Default::default(),
            pivot_pick: false,
            motion_ui: None,
            motion_anchor: None,
            motion_held: false,
            motion_curve_copy: None,
            motion_shaped: 0,
            motion_tab: 0,
            motion_live: false,
            motion_recording: false,
            motion_live_takes: 0,
            scripts_run: 0,
            comps: Vec::new(),
            comp_on: None,
            comps_ui: false,
            selections: Vec::new(),
            mixer: Default::default(),
            devices: Default::default(),
            account: Default::default(),
            xp: Default::default(),
            prompts: Default::default(),
            courses: Default::default(),
            reports: Default::default(),
            profile: Default::default(),
            hose: None,
            thick: Vec::new(),
            page: None,
            drills: Default::default(),
            drawtime: Default::default(),
            breaks: Default::default(),
            guided: Default::default(),
            panels_ui: Default::default(),
            ink_overs: Vec::new(),
            inked_over: 0,
            thick_light: Default::default(),
            thick_drawings: Default::default(),
            pixel_slots: Vec::new(),
            pixel_recolours: Vec::new(),
            pixel: Default::default(),
            grey: Default::default(),
            normals: Default::default(),
            normal_ui: None,
            guide_sets: Vec::new(),
            gamut: None,
            gamut_picks: 0,
            shade_picks: 0,
            lines_coloured: 0,
            steady_picks: 0,
            flatted: 0,
            wand_line_picks: 0,
            tone_strokes: 0,
            shadow_strokes: 0,
            heals: [0; 3],
            light_strokes: 0,
            artboards: Vec::new(),
            paint3d: Default::default(),
            mannequin: Default::default(),
            sketch: Default::default(),
            branches: Default::default(),
            check: Default::default(),
            coach: Default::default(),
            keyboard_used: false,
            did: Default::default(),
            help: Default::default(),
            command_palette: Default::default(),
            spotlight: None,
            guide: Default::default(),
            tour: None,
            features: Default::default(),
            tours_ui: false,
            tours_was: false,
            practice_ui: false,
            practice_was: false,
            artboards_ui: false,
            nav_grab: None,
            nav_moves: 0,
            aligns: 0,
            sel_strokes: 0,
            screen_picks: 0,
            screen_pick: None,
            split: None,
            facing: false,
            tabs: Default::default(),
            board: Default::default(),
            notes_ui: Default::default(),
            actions_rec: None,
            actions_ui: false,
            actions_key: None,
            actions_key_pressed: None,
            actions_key_held: None,
            motion_ease: "inout".into(),
            stage_view: "all".into(),
            view_custom: Vec::new(),
            table_stage: None,
            table_opacity: 0.5,
            table_tint: Some(crate::shell::engine::frames::NON_PHOTO_BLUE),
            update: Default::default(),
            splash: Default::default(),
            bug: Default::default(),
            post: Default::default(),
            share: Default::default(),
            cloud: Default::default(),
            crash: Default::default(),
            gallery: Default::default(),
            adjust: None,
            mouths: Default::default(),
            library: Vec::new(),
            library_ui: Default::default(),
            rigs: Default::default(),
            cycles: Vec::new(),
            bones_ui: Default::default(),
            lipsync: None,
            replay: None,
            game_export: Default::default(),
            screens: Default::default(),
            pdf: None,
            redraw: None,
            line_weight: None,
            paper: Default::default(),
            storyboard: Default::default(),
            batch: Default::default(),
            retime: None,
            chart: None,
            sound_mixer: None,
            video_ref: None,
            video_pic: None,
            video_card: None,
            video_status: Default::default(),
            anim_clips: Vec::new(),
            clip_uses: Vec::new(),
            clips_card: None,
            walk: None,
            perform: None,
            boil: None,
            boil_last: Default::default(),
            fill_check: None,
            colour_script: Default::default(),
            phone: Default::default(),
            light: None,
            light_guide: None,
            light_map: None,
            track: None,
            pencil: None,
            pencil_layer: None,
            shake: None,
            inbetween: None,
            smear: None,
            camera_ui: None,
            finish_ui: None,
            finish_play: true,
            depths: Default::default(),
            roles: Default::default(),
            recording: None,
            particles: None,
            webtoon: None,
            sprite: Default::default(),
            print: None,
            ref_find: Default::default(),
            ref_credits: Default::default(),
            scene3d: Default::default(),
            live: Default::default(),
            shots: Default::default(),
            timesheet: Default::default(),
            scan_lines: None,
            scans_converted: 0,
            beats: None,
            frames_in: None,
            film: None,
            frame_width: 22.0,
            // (as the sheet has them: Clean's six drawings, frame 15 on drawing 3)
            drawings: 6,
            drawing: 2,
            to_colour: vec![
                ColourStatus::Done,
                ColourStatus::Done,
                ColourStatus::Done,
                ColourStatus::Flatted,
                ColourStatus::Flatted,
                ColourStatus::ToDo,
            ],
            notes: vec![
                Note {
                    author: "Sam".into(),
                    text: "Hold the anticipation two frames longer".into(),
                    frame: 14,
                    colour: hex(0xE8492F),
                    resolved: false,
                    at: None,
                    ..Default::default()
                },
                Note {
                    author: "Rin".into(),
                    text: "Arc on the hand: a touch higher".into(),
                    frame: 22,
                    colour: hex(0x7C6CF0),
                    resolved: false,
                    at: None,
                    ..Default::default()
                },
            ],
            can_undo: false,
            can_redo: false,
            actions: Vec::new(),
            view: Default::default(),
            look: Default::default(),
            copy_text: None,
            copy_picture: None,
            player: None,
            pen_test: None,
            pen_calibrate: None,
            composer: Default::default(),
            film_seconds: None,
            moving: None,
            tooling: Default::default(),
            project: Default::default(),
            export: Default::default(),
            export_progress: None,
            doc_id: 0,
            quit_now: false,
            sheet: crate::shell::engine::frames::Sheet::demo(),
            cuts: crate::shell::engine::frames::cuts::Cuts::demo(),
            sound: crate::shell::engine::sound::SoundUi::demo(),
            together: Default::default(),
            games: Default::default(),
            settings: Default::default(),
            home: Default::default(),
            hub: Default::default(),
            dialogs: Default::default(),
            header: Default::default(),
            tools: Default::default(),
            panel: Default::default(),
            strips: Default::default(),
        }
    }
}
