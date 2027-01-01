//! The app's settings: kept in `settings.json` in the config folder ([`crate::paths`]),
//! read once at start and written off the window's thread whenever one changes.
//!
//! Only the preferences for what the native app does are here. They keep the current app's
//! names (`settings.json` there), so its settings can be carried over at the switch.
//! Anything missing or out of range falls back to its default.

use serde::{Deserialize, Serialize};

/// Light, dark, or as the system is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Light,
    Dark,
    System,
}

/// What the plain scroll wheel does over the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Wheel {
    /// moves the view (Ctrl and the wheel zoom), as the current app
    #[default]
    Scroll,
    Zoom,
}

/// Smoothing: how much each painting tool's strokes are steadied, 0–1 (the current
/// app's smoothing, one amount per tool: `pp.app.smoothing`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Smoothing {
    pub brush: f32,
    pub eraser: f32,
    pub smudge: f32,
    /// stroke preview (S19-T18): while the steadied line trails the pen, a thin line shows
    /// where it's heading; one switch per tool, on unless turned off
    pub brush_preview: bool,
    pub eraser_preview: bool,
    pub smudge_preview: bool,
}

impl Default for Smoothing {
    fn default() -> Self {
        Smoothing {
            brush: 0.0,
            eraser: 0.0,
            smudge: 0.0,
            brush_preview: true,
            eraser_preview: true,
            smudge_preview: true,
        }
    }
}

/// The fill's gap sizes, by `Settings::fill_gap`: their names and widths (px).
pub const FILL_GAPS: [(&str, u32); 3] = [("Small", 2), ("Medium", 5), ("Large", 10)];
/// The widest gap of your own (100%).
pub const FILL_GAP_MAX: u32 = 30;

impl Settings {
    /// The widest gap the fill closes (px), as Settings say.
    pub fn fill_gap_px(&self) -> u32 {
        match FILL_GAPS.get(self.fill_gap as usize) {
            Some(&(_, px)) => px,
            None => {
                let pct = self.fill_gap_custom.clamp(1, 100) as f32;
                (1.0 + (pct - 1.0) / 99.0 * (FILL_GAP_MAX - 1) as f32).round() as u32
            }
        }
    }
    /// That gap as the fill takes it: lines grow this far on each side (twice it closes).
    pub fn fill_gap_engine(&self) -> u32 {
        self.fill_gap_px().div_ceil(2)
    }
}

/// The onion skin (the current app's `OnionSettings`, under `onion`): the drawings before
/// and after, how faint, in what colours, on which layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "serde_json::Value")]
pub struct Onion {
    pub on: bool,
    /// drawings shown before and after (0–5)
    pub before: u32,
    pub after: u32,
    /// the nearest one's opacity (0.05–1); farther ones fade
    pub opacity: f32,
    pub before_colour: String,
    pub after_colour: String,
    /// "active": the active layer's drawings; "all": every layer's
    pub layers: String,
    /// only keys and breakdowns (the drawings an in-between is drawn from)
    pub keys_only: bool,
}

impl Default for Onion {
    fn default() -> Onion {
        Onion {
            on: false,
            before: 1,
            after: 1,
            opacity: 0.6,
            before_colour: "#e0453a".into(),
            after_colour: "#22a05a".into(),
            layers: "active".into(),
            keys_only: false,
        }
    }
}

/// Read as the current app's `cleanOnion` reads it: each field on its own (a number out of
/// range clamped, before and after rounded), anything else its default.
impl From<serde_json::Value> for Onion {
    fn from(v: serde_json::Value) -> Onion {
        let d = Onion::default();
        let n = |k: &str, d: f64, lo: f64, hi: f64| {
            v.get(k)
                .and_then(|x| x.as_f64())
                .filter(|x| x.is_finite())
                .map_or(d, |x| x.clamp(lo, hi))
        };
        let colour = |k: &str, d: &str| {
            v.get(k)
                .and_then(|x| x.as_str())
                .filter(|c| {
                    c.len() == 7
                        && c.starts_with('#')
                        && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
                })
                .map_or(d.to_string(), str::to_string)
        };
        Onion {
            on: v.get("on").and_then(|x| x.as_bool()).unwrap_or(d.on),
            // (JavaScript's Math.round: a half rounds up)
            before: (n("before", d.before as f64, 0.0, 5.0) + 0.5).floor() as u32,
            after: (n("after", d.after as f64, 0.0, 5.0) + 0.5).floor() as u32,
            opacity: n("opacity", d.opacity as f64, 0.05, 1.0) as f32,
            before_colour: colour("beforeColour", &d.before_colour),
            after_colour: colour("afterColour", &d.after_colour),
            layers: if v.get("layers").and_then(|x| x.as_str()) == Some("all") {
                "all".into()
            } else {
                "active".into()
            },
            keys_only: v.get("keysOnly").and_then(|x| x.as_bool()) == Some(true),
        }
    }
}

impl Onion {
    /// A colour setting as 0xRRGGBB (its default when it isn't `#rrggbb`).
    pub fn rgb(text: &str, default: u32) -> u32 {
        text.strip_prefix('#')
            .filter(|h| h.len() == 6)
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .unwrap_or(default)
    }

    /// Every layer's drawings, not the active one's alone.
    pub fn all_layers(&self) -> bool {
        self.layers == "all"
    }
}

/// What the pointer shows over the canvas with a painting tool (the current app's cursor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Cursor {
    /// the brush's outline, its size and shape
    #[default]
    Outline,
    Crosshair,
    Dot,
}

/// A brush's own size and opacity, kept when each brush remembers its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrushSize {
    pub size: f32,
    pub opacity: f32,
}

/// How often unsaved work is copied for recovery (seconds; 0 = never), as the current app.
pub const AUTOSAVE_CHOICES: [u32; 5] = [0, 10, 20, 60, 300];
/// How big everything is, as the current app offers it.
pub const UI_SCALES: [f32; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];
/// How far each wheel step zooms.
pub const ZOOM_SPEEDS: [f32; 5] = [0.5, 0.75, 1.0, 1.5, 2.0];
/// The most versions anyone can ask for (as the current app).
pub const VERSIONS_MAX: u32 = 100;
/// New projects' sides (as the paint engine takes them) and frame rates.
pub const SIDE_MIN: u32 = 64;
/// (16K: the largest any canvas can be; this computer's graphics card may allow less,
/// `canvas_size::most`)
pub const SIDE_MAX: u32 = 16384;
pub const FPS_MAX: u32 = 60;
/// The most recent projects the start page may show (as the current app).
pub const RECENT_MAX: u32 = 50;

/// How many brushes the picker's Recent keeps.
pub const RECENT_BRUSHES: usize = 12;

/// The whole-number settings and their ranges: a number given for one is rounded and kept
/// within its range, as the current app cleans them (a fraction or a negative isn't lost
/// to the default).
const WHOLE: [(&str, f64, f64); 6] = [
    ("versionsKept", 0.0, VERSIONS_MAX as f64),
    ("newWidth", SIDE_MIN as f64, SIDE_MAX as f64),
    ("newHeight", SIDE_MIN as f64, SIDE_MAX as f64),
    ("newFps", 1.0, FPS_MAX as f64),
    ("recentCount", 0.0, RECENT_MAX as f64),
    ("autosaveSeconds", 0.0, 3600.0),
];

/// A folder kept as the current app keeps it: null for none.
fn none_if_empty<S: serde::Serializer>(v: &str, s: S) -> Result<S::Ok, S::Error> {
    if v.is_empty() {
        s.serialize_none()
    } else {
        s.serialize_str(v)
    }
}

/// A folder as the current app keeps it (null: none).
fn empty_if_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    /// how big everything is (1 = as designed)
    pub ui_scale: f32,
    /// the tool column on the right, the panels on the left
    pub left_handed: bool,
    /// no keyboard to hand (a pen display, a tablet on the couch, #1163): an on-screen
    /// Shift on the left edge, and tips name buttons and gestures, not keys
    pub no_keyboard: bool,
    /// the bells in games with friends (`engine::games::sounds`): on unless turned off
    pub game_sounds: bool,
    /// floating panels solid, not frosted over the drawing (#1151)
    pub reduce_transparency: bool,
    /// the little notes that show when the pointer rests on a button
    pub tooltips: bool,
    /// Help's previews show a still picture (with ▶ to play one) instead of looping
    pub reduce_motion: bool,
    /// high contrast: quiet text, lines and wells drawn strong, pure white (or black) cards
    pub high_contrast: bool,
    /// Drawing review (Settings › Drawing checks): with maths (the app's own rules), with
    /// AI (the person's own ChatGPT or API key: `ai.json`); both off unless turned on
    pub check_maths: bool,
    pub check_ai: bool,
    /// maths checks switched off, by id (`critique::CHECKS`)
    pub check_off: Vec<String>,
    /// the tours done (their ids), and whether the first one's been offered
    pub tours_done: Vec<String>,
    pub tour_offered: bool,
    /// the optional extras turned off (`shell::features::FEATURES` ids; none: all on, as
    /// every install before the first-run setup had them), and whether the first-run setup
    /// is still to show (a fresh install, or Settings › Features › Run setup again)
    pub features_off: Vec<String>,
    pub setup_pending: bool,
    /// Simple mode (`shell::mode`): the core tools and one panel; off (Studio) unless
    /// chosen in the first-run setup, the header or Settings › Features
    pub simple_mode: bool,
    /// what the person is here for (#1141): "draw", "animate", "learn" (empty: all of it,
    /// as before it was asked); Practice and the start page follow it
    pub here_for: Vec<String>,
    /// the interface: "corners" (canvas first: the whole window is the canvas, the controls
    /// in its four corners, S18-T51) or "classic" (the header, the tool rail and the side
    /// panel). A settings file without it (every install before the change) gets
    /// "corners"; the defaults the tests start from are classic.
    #[serde(default = "corners")]
    pub interface: String,
    /// the practice tasks done (`set/task`)
    pub practice_done: Vec<String>,
    /// the warm-up (Help › Drills and lessons…): offered when the app opens (off unless
    /// turned on), its length in minutes (3, 5 or 10), weak spots first, its drills
    pub warmup_offer: bool,
    /// drawing time (S19-T12): count how long you draw, shown on the start page (on unless
    /// turned off), and a daily goal in minutes (0: none)
    pub drawing_time: bool,
    pub drawing_goal: u32,
    /// XP and levels (S17-T22): the level bar in the header and the level-up card (on unless
    /// turned off; XP still counts when they're hidden)
    pub show_xp: bool,
    /// break reminders (S15-T18): a reminder to rest after this many minutes of drawing
    /// (0: none; one of `drawtime::BREAK_EVERY`)
    pub break_every: u32,
    /// voice commands (S15-T18): listening for "undo", "new layer"… (off unless turned on),
    /// and the microphone (an input's id; none: the system's own)
    pub voice_commands: bool,
    pub voice_input: Option<String>,
    pub warmup_minutes: u32,
    pub warmup_weak: bool,
    /// drills and warm-ups with a time limit a round (off unless turned on: take your time)
    pub drill_timer: bool,
    pub warmup_drills: Vec<String>,
    /// which warm-up list `warmup_drills` was chosen from (2: with the warm-up's own drills;
    /// older settings get those added once)
    pub warmup_pool: u32,
    /// Coach mode's pace: the ghost of one stroke (0), the pass (1) or the whole guide (2);
    /// the start dot and arrow; sketch first (0, from the gesture) or ink first (1)
    pub coach_show: u8,
    pub coach_hints: bool,
    pub coach_order: u8,
    /// rulers along the canvas, in `units` ("px", "in", "cm"; `ppi` pixels an inch)
    pub rulers: bool,
    /// View › Navigator: the overview card over the canvas's corner
    pub navigator: bool,
    /// what game controllers' and tablet pads' controls do, per device (`devices::map`)
    pub device_maps: crate::devices::map::Maps,
    /// a card of what a device's buttons do shows for a moment when it's used (off unless
    /// asked for: it popped up at every press of a tablet's key; kept under a new name so
    /// the old "on" everyone had saved doesn't carry over)
    #[serde(rename = "deviceCardOn")]
    pub device_card: bool,
    /// the Colour tab shows the colour wheel (not the square)
    pub colour_wheel: bool,
    /// the Colour tab shows number sliders (Values) instead of the square or wheel, in RGB
    /// rather than HSB
    pub colour_values: bool,
    pub colour_values_rgb: bool,
    /// your own gamut masks (`shell::gamut`)
    pub gamut_masks: Vec<crate::shell::gamut::Mask>,
    /// View › Note pins: notes' pins on the canvas in every workspace (Review always)
    pub note_pins: bool,
    pub units: String,
    pub ppi: f32,
    /// look for new versions on the website (the current app's `checkUpdates`)
    pub check_updates: bool,
    /// a version the person chose to skip ("": none)
    pub skip_version: String,
    /// the version that ran last ("": none yet): another one means this start is the first
    /// after an update, which goes straight in (no start-up screen)
    pub last_version: String,
    /// use the pen's pressure and tilt (off: every stroke at a steady medium pressure)
    pub pen_pressure: bool,
    pub wheel: Wheel,
    /// zoom towards the pointer (off: towards the middle of the view)
    pub zoom_to_pointer: bool,
    /// how far each wheel step zooms (1 = normal)
    pub zoom_speed: f32,
    /// Pen feel: how hard the pen has to press (the pressure's curve: below 1 a light touch
    /// draws strong lines), 0.3–3
    pub pressure_firmness: f32,
    /// Pen feel's curve (S18-T15): points (pen's pressure, the brush's), 0–1, the first at 0
    /// and the last at 1 across; none: the firmness's curve
    pub pressure_points: Vec<[f32; 2]>,
    /// steady lines, per painting tool
    pub smoothing: Smoothing,
    /// motion filtering (S18-T16): the hand's tremor taken out of the stroke's path without
    /// it trailing behind or cutting corners, 0–1
    pub motion_filter: f32,
    /// pressure smoothing: the pen's pressure jitter evened out, 0–1
    pub pressure_smoothing: f32,
    /// Steady hands (S15-T18): for a hand that shakes, a tremor's wobbles and small
    /// reversals taken out of the line, 0–1 (0: off)
    pub steady_hands: f32,
    /// a short line drawn ahead of the pen as it moves, guessed from its last samples and
    /// replaced by the real stroke on the next frame (#962): the line keeps up with the pen
    pub pen_prediction: bool,
    /// the onion skin
    pub onion: Onion,
    /// the pointer over the canvas; kept while a stroke is drawn; a brush too small to
    /// outline shows a crosshair (off: a dot)
    pub cursor: Cursor,
    pub cursor_while_painting: bool,
    pub crosshair_when_small: bool,
    /// the largest size the slider and keys go to (a multiple of the brush's own)
    pub max_brush_size: f32,
    /// each brush remembers its own size and opacity
    pub per_brush_size: bool,
    /// strokes that stay editable on every layer, per drawing (the current app's
    /// `editableStrokes`, 0–2000; 0: off): they can be picked up and moved
    pub editable_strokes: u32,
    /// holding the pen still on a stroke picks it up, to move it
    pub hold_to_move: bool,
    /// the pen held still on the canvas off any stroke picks the colour there (#1162)
    pub hold_to_pick: bool,
    /// the brush's name, size and opacity in a pill over the canvas (Studio)
    pub brush_pill: bool,
    /// a faint grid of dots on the desk round the canvas (#1123); off: the plain colour
    pub desk_grid: bool,
    /// the painter's own looks for Light sources (Save on its card)
    pub light_presets: Vec<crate::shell::engine::tools::guides::LightPreset>,
    /// holding the pen still at the end of a stroke snaps it to the shape it was trying to
    /// be (a line, a circle, a rectangle…: the current app's Snap shapes)
    pub quick_shape: bool,
    /// how long the pen rests at a stroke's end before it snaps (ms, 200–1500)
    pub shape_hold_ms: u32,
    /// snapped shapes with corners come out as a smooth curve through them (the current
    /// app's Edit shape › Curved, kept for the next shapes)
    pub shape_curve: bool,
    /// a brush stroke that ends where it began fills inside with its colour (the current
    /// app's Close & fill)
    pub close_fill: bool,
    /// a brush stroke starts and ends on a line close by, so lines meet with no gap (the
    /// current app's Snap to ink)
    pub ink_snap: bool,
    /// undo steps kept (the current app's `undoSteps`, 10–500)
    pub undo_steps: u32,
    /// the panels shown or folded away, and their sizes (the current app's `layout`)
    pub layout: Layout,
    /// what one finger does on a touch screen: "auto" (draws until a pen is used, then moves
    /// the view), "draw" or "move" (the current app's `fingers`)
    pub fingers: String,
    /// a two-finger tap undoes, a three-finger tap redoes (`tapGestures`)
    pub tap_gestures: bool,
    /// finger gestures (S18-T27), by `touch::Gesture::key`: on or off, and their action
    /// (`shell::gestures`: one of its own or a shortcut id)
    pub gesture_on: std::collections::BTreeMap<String, bool>,
    pub gesture_do: std::collections::BTreeMap<String, String>,
    /// how long a finger is held still for its gesture, ms
    pub hold_ms: u32,
    /// two fingers held still keep undoing
    pub held_undo: bool,
    /// the pen's side buttons' actions (first, second)
    pub pen_buttons: Vec<String>,
    /// the pen's calibration (#1131): window px every pen reading is moved by
    pub pen_offset: [f32; 2],
    /// what the pen's eraser end is: "auto" (an XP-Pen's second button often comes as an
    /// eraser: a side button there), "eraser" or "button" (#1105)
    pub pen_eraser_end: String,
    /// Windows: the pen read through Wintab, the driver's own interface, not Windows Ink
    pub pen_wintab: bool,
    /// a screenless pen tablet (#1130, through Wintab): what it covers ("desktop",
    /// "monitor" or "window"), its shape kept, turned 180° for the left hand
    pub tablet_area: String,
    pub tablet_keep_shape: bool,
    pub tablet_turned: bool,
    /// the keyboard shortcuts, by action (the current app's `keys`: `shell/shortcuts.rs`)
    pub keys: std::collections::BTreeMap<String, String>,
    pub brush_sizes: std::collections::BTreeMap<String, BrushSize>,
    /// each brush's taper: how long its strokes' pointed ends are (screen px, 0–200)
    pub brush_tapers: std::collections::BTreeMap<String, f32>,
    /// your own steady-lines presets (S20-T07), and the preset each brush had last
    pub steady_presets: Vec<crate::shell::engine::brushes::steady::Preset>,
    pub brush_steady: std::collections::BTreeMap<String, String>,
    /// the brushes that glaze: a stroke keeps one even opacity where it crosses itself,
    /// instead of building up darker (kept for brush sets; every brush glazes now unless
    /// it's in `brush_builds`)
    pub brush_glazes: std::collections::BTreeSet<String>,
    /// the brushes that build up within a stroke (Build up picked): every other brush
    /// glazes, its stroke capped at the opacity set, as Procreate's opacity is (#1142)
    pub brush_builds: std::collections::BTreeSet<String>,
    /// the plugins switched on (Settings › Plugins): each one's id and the permissions
    /// allowed it (#970; none: every plugin off)
    pub plugins_on: std::collections::BTreeMap<String, Vec<String>>,
    /// each signed plugin's author's key, as first installed (#404): an update must be
    /// signed with it
    pub plugins_signers: std::collections::BTreeMap<String, String>,
    /// every plugin off at once, whatever each one's own switch says (Restricted mode;
    /// also switched on at the start after Krayumi closed while a plugin ran: safe mode)
    pub plugins_all_off: bool,
    /// a Display P3 project shown in its wide colours where the screen and the system can
    /// (#398); off: converted to sRGB as on any screen
    pub wide_colour: bool,
    /// View › Trim and bleed (#403): the printed page's trim line and its safe area, the
    /// bleed (mm past the trim, to the canvas's edge) and the safe margin (mm inside it)
    pub trim_guides: bool,
    pub bleed_mm: f32,
    pub safe_mm: f32,
    /// your own brush sets, in order (S18-T20)
    pub brush_sets: Vec<crate::shell::engine::brushes::sets::BrushSet>,
    /// the Eraser's and Smudge's own brushes ("eraser", "smudge": brush ids), kept
    /// between runs (a missing one: the Eraser's default; Smudge, the Brush's brush)
    pub tool_brushes: std::collections::BTreeMap<String, String>,
    /// each tool's own size ("brush", "eraser", "smudge": a multiple of its brush's own),
    /// as it was when another tool was picked
    pub tool_sizes: std::collections::BTreeMap<String, f32>,
    /// a mouse's strokes taper with a brush that has none of its own (a mouse has no
    /// pressure to make points with), this long (screen px)
    pub mouse_taper: f32,
    /// the picker's favourite brushes, and those picked lately (newest first)
    pub favourite_brushes: Vec<String>,
    pub recent_brushes: Vec<String>,
    /// the colours painted with lately, newest first (`#rrggbb`, 12 at most)
    pub recent_colours: Vec<String>,
    /// how often unsaved work is copied for recovery, seconds (0 = never)
    pub autosave_seconds: u32,
    /// earlier versions kept per project (0 = none)
    pub versions_kept: u32,
    /// the name others see when drawing together
    pub share_name: String,
    /// a snippet of the sound plays when stepping through frames
    pub scrub_sound: bool,
    /// ask "Save first?" when unsaved work would be left (off: a recovery copy is kept)
    pub ask_to_save: bool,
    /// every project saved all the time, as Procreate (#1144): a new drawing gets its file
    /// in the projects folder, each change is written soon after a stroke, and nothing
    /// asks "Save first?". Off: save by hand. (On for every install and every settings
    /// file from before it; the plain defaults keep it off, as the checks expect.)
    pub always_save: bool,
    /// ask “Are you sure you want to delete frame?” before a frame goes (its “Don’t ask
    /// me again” turns this off)
    pub ask_delete_frame: bool,
    /// a new drawing (N) is held as long as the drawing it follows (off: one frame)
    pub new_follows_hold: bool,
    /// the fill's gap closing when on: 0 small (about 2 px), 1 medium (5), 2 large (10),
    /// 3 your own (`fill_gap_custom`)
    pub fill_gap: u8,
    /// your own gap, 1–100% (1 to 30 px)
    pub fill_gap_custom: u8,
    /// new projects (the New dialog's Custom starts with these)
    pub new_width: u32,
    pub new_height: u32,
    pub new_fps: u32,
    /// open the last project when the app starts
    pub reopen_last: bool,
    /// the format the Export dialog starts on (the current app's `exportFormat`: "mp4",
    /// "prores", "webm", "gif", "apng", "png", "psd", "layers")
    pub export_format: String,
    /// videos' quality: "best", "good" or "small" (the current app's `exportQuality`)
    pub export_quality: String,
    /// exports say what made them, who drew them and who with (the current app's
    /// `exportCredits`)
    pub export_credits: bool,
    /// the grid's size on a new canvas (px; 0: an eighth of the canvas, the current app's
    /// `gridSize`)
    pub grid_size: u32,
    /// the grid's colour, and perspective's, symmetry's and the ruler's ("#rrggbb")
    pub grid_colour: String,
    pub guide_colour: String,
    /// how strongly the area outside a selection is shaded (0–0.8; the current app's
    /// `selectionTint`), and whether its outline moves (`marchingAnts`)
    pub selection_tint: f32,
    pub marching_ants: bool,
    /// zoom glides a little at a time (the current app's `smoothZoom`)
    pub smooth_zoom: bool,
    /// the accent (buttons, picked things) and the colour around the canvas ("#rrggbb";
    /// empty: the theme's), the current app's `accent` and `surround`
    pub accent: String,
    pub surround: String,
    /// see-through areas in the layers' pictures: a checkerboard of this size (px) and
    /// colour (with white), the current app's `checkerSize` and `checkerColour`
    pub checker_size: u32,
    pub checker_colour: String,
    /// the subscription's looks (S17-T20), by id ([`crate::looks`]; empty: none): the
    /// interface's colour scheme, what's behind the page and the page's paper look (on
    /// screen only). Kept when the subscription ends, shown only while it's on.
    pub scheme: String,
    pub backdrop: String,
    pub paper_look: String,
    /// where the file dialogs start (the current app's `projectFolder`; empty: the system's
    /// choice; kept as the current app keeps none: null)
    #[serde(serialize_with = "none_if_empty", deserialize_with = "empty_if_none")]
    pub project_folder: String,
    /// Live collaboration through a relay of the person's own ("https://…"; empty: the public
    /// ones), the current app's `shareRelay`
    pub share_relay: String,
    /// ask before deleting one of My brushes (the current app's `askToDelete`)
    pub ask_to_delete: bool,
    /// the brush a new project starts with (a library or own brush's id; empty: the
    /// usual round nib), the current app's `defaultBrush`
    pub default_brush: String,
    /// the painter's own drawings kept out of it (compressed) up to this many MB, the rest
    /// on disk in `frames_folder` (empty: the app's cache), the current app's
    /// `frameMemoryMb` and `framesFolder`
    pub frame_memory_mb: u32,
    #[serde(serialize_with = "none_if_empty", deserialize_with = "empty_if_none")]
    pub frames_folder: String,
    /// where the reference shows and how big (the current app's `reference`)
    pub reference: RefLayout,
    /// the workspaces (the current app's `workspaces`): the four the app comes with, then
    /// the person's own, each based on one of them; the one in use (`workspace`)
    pub workspaces: Vec<WorkspaceDef>,
    pub workspace: String,
    /// "My compositions": composition guides of one's own (the current app keeps them in
    /// its window's storage as `pp.myCompositions`), as `tools::compose::write_def` writes
    pub my_compositions: Vec<serde_json::Value>,
    /// the brush keeps its size on screen when zooming: smaller on the canvas zoomed in
    /// (the current app's `brushFollowsZoom`, from the zoom that fits the canvas)
    pub brush_follows_zoom: bool,
    /// recent projects on the start page
    pub recent_count: u32,
    /// palettes the Colour panel shows at once (1–10): the one picked, then those picked
    /// before it (the oldest goes when another is picked)
    pub palettes_shown: u32,
    /// palettes every project has (Colour tab › App palettes): name, then each colour's
    /// name and `#rrggbb`
    pub app_palettes: Vec<(String, Vec<(String, String)>)>,
    /// the side panel's tabs in the order they were dragged to, by workspace ("Draw":
    /// ["Layer", "Brushes", …]); a workspace not here has its usual order
    pub panel_tabs: std::collections::BTreeMap<String, Vec<String>>,
    /// side panel tabs torn off into cards over the canvas, by workspace ("Draw": the
    /// Layer tab at (x, y), folded or not); a workspace not here has none
    #[serde(default)]
    pub floating_panels: std::collections::BTreeMap<String, Vec<FloatCard>>,
    /// the quick ring's buttons (a right-click on the canvas), clockwise from the top
    /// ("colour", "brush-type", "undo", "redo", "more", "tool:Eraser", …)
    pub ring: Vec<String>,
    /// how many of the last colours the quick ring shows round its foot (0–10)
    pub ring_colours: u32,
    /// the command palette: when each command was last run from it (its id: milliseconds
    /// since 1970), the latest 200
    pub palette_used: std::collections::BTreeMap<String, u64>,
    /// gradients saved in the gradient editor (`engine::gradients::Saved`)
    pub gradient_presets: Vec<crate::shell::engine::gradients::Saved>,
    /// the start page's gallery: sorted by "date", "name" or "own", and the own order of
    /// each folder (its path: file names)
    pub gallery_sort: String,
    pub gallery_order: std::collections::BTreeMap<String, Vec<String>>,
    /// recorded actions (filters and adjustments played back: `engine::actions`)
    pub actions: Vec<crate::shell::engine::actions::SavedAction>,
    /// text styles saved in the Text settings (#403): character and paragraph styles
    pub text_styles: Vec<crate::shell::engine::tools::text::SavedStyle>,
    /// subscribers: offered early betas too (S17-T09; only with a good subscription pass)
    pub early_betas: bool,
    /// subscribers: the supporter badge shown to others when drawing together (S17-T12)
    pub show_badge: bool,
    /// subscribers: settings, My brushes, palettes, workspaces, shortcuts synced with the
    /// account's other computers (S17-T18; this computer's choice, never synced itself)
    pub sync_settings: bool,
    /// subscribers: every project saved is backed up to krayumi.com, with its versions
    /// (S17-T03; this computer's choice)
    pub cloud_backup: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            actions: Vec::new(),
            theme: Theme::Light,
            ui_scale: 1.0,
            left_handed: false,
            no_keyboard: false,
            game_sounds: true,
            reduce_transparency: false,
            tooltips: true,
            reduce_motion: false,
            high_contrast: false,
            check_maths: false,
            check_ai: false,
            check_off: Vec::new(),
            tours_done: Vec::new(),
            tour_offered: false,
            features_off: Vec::new(),
            setup_pending: false,
            simple_mode: false,
            here_for: Vec::new(),
            interface: "classic".into(),
            practice_done: Vec::new(),
            warmup_offer: false,
            drawing_time: true,
            drawing_goal: 0,
            show_xp: true,
            break_every: 0,
            voice_commands: false,
            voice_input: None,
            warmup_minutes: 5,
            warmup_weak: false,
            drill_timer: false,
            warmup_drills: crate::shell::engine::warmup::POOL
                .iter()
                .map(|x| x.to_string())
                .collect(),
            warmup_pool: WARMUP_POOL,
            coach_show: 0,
            coach_hints: true,
            coach_order: 0,
            rulers: false,
            navigator: false,
            device_maps: Default::default(),
            device_card: false,
            colour_wheel: false,
            colour_values: false,
            colour_values_rgb: false,
            gamut_masks: Vec::new(),
            note_pins: true,
            units: "px".into(),
            ppi: 300.0,
            check_updates: true,
            skip_version: String::new(),
            last_version: String::new(),
            pen_pressure: true,
            wheel: Wheel::Scroll,
            zoom_to_pointer: true,
            zoom_speed: 1.0,
            pressure_firmness: 1.0,
            pressure_points: Vec::new(),
            smoothing: Smoothing::default(),
            motion_filter: 0.0,
            pen_prediction: true,
            pressure_smoothing: 0.0,
            steady_hands: 0.0,
            onion: Onion::default(),
            cursor: Cursor::Outline,
            cursor_while_painting: true,
            crosshair_when_small: false,
            max_brush_size: crate::shell::engine::brushes::SIZE_TOP,
            per_brush_size: false,
            editable_strokes: 200,
            hold_to_move: true,
            hold_to_pick: true,
            brush_pill: true,
            desk_grid: true,
            light_presets: Vec::new(),
            quick_shape: true,
            shape_hold_ms: 550,
            shape_curve: false,
            close_fill: false,
            ink_snap: false,
            undo_steps: 60,
            layout: Layout::default(),
            fingers: "auto".into(),
            tap_gestures: true,
            gesture_on: Default::default(),
            gesture_do: Default::default(),
            hold_ms: 500,
            held_undo: true,
            pen_offset: [0.0, 0.0],
            pen_eraser_end: "auto".into(),
            pen_wintab: false,
            tablet_area: "desktop".into(),
            tablet_keep_shape: true,
            tablet_turned: false,
            pen_buttons: crate::shell::gestures::PEN_USUAL
                .iter()
                .map(|x| x.to_string())
                .collect(),
            keys: crate::shell::shortcuts::defaults(),
            brush_sizes: Default::default(),
            brush_tapers: Default::default(),
            steady_presets: Vec::new(),
            brush_steady: Default::default(),
            brush_glazes: Default::default(),
            brush_builds: Default::default(),
            plugins_on: Default::default(),
            plugins_signers: Default::default(),
            plugins_all_off: false,
            wide_colour: true,
            trim_guides: false,
            bleed_mm: 3.0,
            safe_mm: 5.0,
            brush_sets: Vec::new(),
            tool_brushes: Default::default(),
            tool_sizes: Default::default(),
            mouse_taper: 0.0,
            favourite_brushes: Vec::new(),
            recent_brushes: Vec::new(),
            recent_colours: Vec::new(),
            autosave_seconds: 20,
            versions_kept: 20,
            share_name: String::new(),
            scrub_sound: true,
            ask_to_save: true,
            always_save: false,
            ask_delete_frame: true,
            new_follows_hold: false,
            fill_gap: 1,
            fill_gap_custom: 25,
            new_width: 1920,
            new_height: 1080,
            new_fps: 24,
            reopen_last: false,
            export_format: "mp4".into(),
            export_quality: "best".into(),
            export_credits: true,
            grid_size: 0,
            grid_colour: "#3d6bff".into(),
            guide_colour: "#e8492f".into(),
            selection_tint: 0.0,
            marching_ants: true,
            smooth_zoom: true,
            accent: String::new(),
            surround: String::new(),
            checker_size: 10,
            checker_colour: "#e9e6de".into(),
            scheme: String::new(),
            backdrop: String::new(),
            paper_look: String::new(),
            project_folder: String::new(),
            share_relay: String::new(),
            ask_to_delete: true,
            default_brush: String::new(),
            frame_memory_mb: 1024,
            frames_folder: String::new(),
            reference: RefLayout::default(),
            workspaces: WorkspaceDef::built_in(),
            workspace: "draw".into(),
            my_compositions: Vec::new(),
            brush_follows_zoom: false,
            recent_count: 12,
            palettes_shown: 3,
            panel_tabs: Default::default(),
            floating_panels: Default::default(),
            ring: crate::shell::ring::SPOTS.iter().map(|x| x.key()).collect(),
            ring_colours: 5,
            palette_used: Default::default(),
            gradient_presets: Vec::new(),
            gallery_sort: "date".into(),
            gallery_order: Default::default(),
            app_palettes: Vec::new(),
            text_styles: Vec::new(),
            early_betas: true,
            show_badge: true,
            sync_settings: true,
            cloud_backup: true,
        }
    }
}

/// The nearest of `choices` to `v`.
fn nearest<T: Copy + Into<f64>>(v: T, choices: &[T]) -> T {
    let x: f64 = v.into();
    *choices
        .iter()
        .min_by(|a, b| {
            let (a, b): (f64, f64) = ((**a).into(), (**b).into());
            (a - x).abs().total_cmp(&(b - x).abs())
        })
        .unwrap_or(&v)
}

/// The studio's layout (the current app's `StudioLayout`): which bars show (the panel on the
/// side, the timeline at the bottom, the tool column), the panel's width and the timeline's
/// height (0: as tall as it needs). (`options` and `context` are the current app's: kept.)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    pub options: bool,
    pub context: bool,
    pub bottom: bool,
    pub dock: bool,
    pub rail: bool,
    pub bottom_height: u32,
    pub dock_width: u32,
    /// The timeline moved and sized by hand (logical px: x, y, w, h; none: along the
    /// window's foot), and the window's edges it's snapped to (left, top, right, bottom: it
    /// stays against them as the window changes size), 12-21
    pub strip_at: Option<[f32; 4]>,
    pub strip_snap: [bool; 4],
    /// The brush's size and opacity bar moved by hand (its top left; none: down the left
    /// edge), the edges it's snapped to, and its sliders' length (none: as tall as fits)
    pub edge_at: Option<[f32; 2]>,
    pub edge_snap: [bool; 4],
    pub edge_slider: Option<f32>,
}

/// A side panel tab torn off into a card over the canvas: which tab (its name), where its
/// top left is (logical px, kept inside the window), whether it's folded to its title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FloatCard {
    pub tab: String,
    pub x: f32,
    pub y: f32,
    pub folded: bool,
}

/// A workspace: its name, the workspace it's based on ("draw", "animate", "colour",
/// "review": what its tools do), the bars and panels it opens with, the side panel's tab and
/// the tools on its strip (their ids, as `Tool`'s names in lower case; empty: its base's).
/// The four the app comes with have their base as their id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceDef {
    pub id: String,
    pub name: String,
    pub base: String,
    pub layout: Layout,
    pub tab: usize,
    pub tools: Vec<String>,
}

impl Default for WorkspaceDef {
    fn default() -> Self {
        WorkspaceDef {
            id: String::new(),
            name: String::new(),
            base: "draw".into(),
            layout: Layout::default(),
            tab: 0,
            tools: Vec::new(),
        }
    }
}

/// At most this many workspaces (the current app's `MAX_WORKSPACES`).
pub const MAX_WORKSPACES: usize = 12;

/// The bases a workspace can have, and their names.
pub const WORKSPACE_BASES: [(&str, &str); 5] = [
    ("draw", "Draw"),
    ("animate", "Animate"),
    ("colour", "Colour"),
    ("everything", "Everything"),
    ("review", "Review"),
];

impl WorkspaceDef {
    /// The four the app comes with, as they start.
    pub fn built_in() -> Vec<WorkspaceDef> {
        WORKSPACE_BASES
            .iter()
            .map(|(id, name)| WorkspaceDef {
                id: id.to_string(),
                name: name.to_string(),
                base: id.to_string(),
                ..Default::default()
            })
            .collect()
    }

    pub fn is_built_in(&self) -> bool {
        WORKSPACE_BASES.iter().any(|(id, _)| *id == self.id)
    }

    /// The list cleaned: the four the app comes with first (each once), then the person's
    /// own (known bases, ids once, names kept short), at most [`MAX_WORKSPACES`].
    pub fn clean(list: &[WorkspaceDef]) -> Vec<WorkspaceDef> {
        let mut out: Vec<WorkspaceDef> = WorkspaceDef::built_in()
            .into_iter()
            .map(|d| {
                list.iter()
                    .find(|w| w.id == d.id)
                    .map(|w| WorkspaceDef {
                        base: d.base.clone(),
                        name: clean_name(&w.name, &d.name),
                        layout: w.layout.clean(),
                        ..w.clone()
                    })
                    .unwrap_or(d)
            })
            .collect();
        for w in list {
            if out.len() >= MAX_WORKSPACES {
                break;
            }
            let id = w.id.trim().chars().take(40).collect::<String>();
            if id.is_empty() || out.iter().any(|o| o.id == id) {
                continue;
            }
            let base = if WORKSPACE_BASES.iter().any(|(b, _)| *b == w.base) {
                w.base.clone()
            } else {
                "draw".into()
            };
            out.push(WorkspaceDef {
                id,
                name: clean_name(&w.name, "Workspace"),
                base,
                layout: w.layout.clean(),
                tab: w.tab,
                tools: w.tools.clone(),
            });
        }
        out
    }
}

fn clean_name(n: &str, usual: &str) -> String {
    let n: String = n.trim().chars().take(40).collect();
    if n.is_empty() { usual.into() } else { n }
}

/// Where the reference shows (the current app's `RefLayout`): in the panel ("corner"),
/// beside the canvas ("side", taking `split` of its width) or in a window of its own
/// ("float", at `float`); `shown` for the last two.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefLayout {
    pub shown: bool,
    pub place: String,
    pub split: f32,
    pub float: FloatRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FloatRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for FloatRect {
    fn default() -> Self {
        FloatRect {
            x: 80.0,
            y: 120.0,
            w: 360.0,
            h: 420.0,
        }
    }
}

impl Default for RefLayout {
    fn default() -> Self {
        RefLayout {
            shown: false,
            place: "corner".into(),
            split: 0.35,
            float: FloatRect::default(),
        }
    }
}

/// What the panel's width and the timeline's height may be dragged to (the current app's).
pub const DOCK_WIDTHS: (u32, u32) = (260, 640);
pub const BOTTOM_HEIGHTS: (u32, u32) = (120, 640);

impl Default for Layout {
    fn default() -> Self {
        Layout {
            options: true,
            context: true,
            bottom: true,
            dock: true,
            rail: true,
            bottom_height: 0,
            // (this app's panel, as its design has it)
            dock_width: 312,
            strip_at: None,
            strip_snap: [false; 4],
            edge_at: None,
            edge_snap: [false; 4],
            edge_slider: None,
        }
    }
}

impl Layout {
    pub fn clean(mut self) -> Layout {
        self.dock_width = self.dock_width.clamp(DOCK_WIDTHS.0, DOCK_WIDTHS.1);
        if self.bottom_height != 0 {
            self.bottom_height = self.bottom_height.clamp(BOTTOM_HEIGHTS.0, BOTTOM_HEIGHTS.1);
        }
        self
    }
}

/// `#rrggbb` (or without the `#`) as 0–1 RGB.
pub fn parse_hex(v: &str) -> Option<[f32; 3]> {
    let v = v.trim();
    let v = v.strip_prefix('#').unwrap_or(v);
    if v.len() != 6 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(v, 16).ok()?;
    Some([
        ((n >> 16) & 255) as f32 / 255.0,
        ((n >> 8) & 255) as f32 / 255.0,
        (n & 255) as f32 / 255.0,
    ])
}

/// The warm-up list the settings' choice comes from now (see `Settings::warmup_pool`).
pub const WARMUP_POOL: u32 = 2;

/// The canvas-first interface's name in Settings.
pub const CORNERS: &str = "corners";
pub const CLASSIC: &str = "classic";

fn corners() -> String {
    CORNERS.into()
}

impl Settings {
    /// Whether the canvas-first interface is in use.
    pub fn corners(&self) -> bool {
        self.interface != CLASSIC
    }

    /// A fresh install's settings: the defaults, the extras that start off turned off, and
    /// the first-run setup to show.
    pub fn fresh_install() -> Settings {
        Settings {
            features_off: crate::shell::features::OFF_ON_A_FRESH_INSTALL
                .iter()
                .map(|x| x.to_string())
                .collect(),
            setup_pending: true,
            interface: CORNERS.into(),
            always_save: true,
            ..Settings::default()
        }
    }

    /// Every value within what the app takes (a hand-edited or older file).
    pub fn clean(mut self) -> Settings {
        let d = Settings::default();
        if !["px", "in", "cm"].contains(&self.units.as_str()) {
            self.units = "px".into();
        }
        // (as the current app's `EXPORT_FORMATS` and `exportQuality`)
        const FORMATS: [&str; 8] = [
            "mp4", "prores", "webm", "gif", "apng", "png", "psd", "layers",
        ];
        if !FORMATS.contains(&self.export_format.as_str()) {
            self.export_format = d.export_format.clone();
        }
        if !["best", "good", "small"].contains(&self.export_quality.as_str()) {
            self.export_quality = d.export_quality.clone();
        }
        // the reference's place and size, as the current app's `cleanRef`
        let r = &mut self.reference;
        if !["corner", "side", "float"].contains(&r.place.as_str()) {
            r.place = d.reference.place.clone();
        }
        let num = |v: f32, usual: f32, lo: f32, hi: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                usual
            }
        };
        let (dr, df) = (&d.reference, d.reference.float);
        r.split = num(r.split, dr.split, 0.15, 0.75);
        r.float.x = num(r.float.x, df.x, 0.0, 10_000.0);
        r.float.y = num(r.float.y, df.y, 0.0, 10_000.0);
        r.float.w = num(r.float.w, df.w, 200.0, 4000.0);
        r.float.h = num(r.float.h, df.h, 200.0, 4000.0);
        self.grid_size = self.grid_size.min(2000);
        if !self.selection_tint.is_finite() {
            self.selection_tint = 0.0;
        }
        self.selection_tint = self.selection_tint.clamp(0.0, 0.8);
        for c in [&mut self.accent, &mut self.surround] {
            if !c.is_empty() && Onion::rgb(c, u32::MAX) == u32::MAX {
                c.clear();
            }
        }
        // (a look this app doesn't know: none)
        for (v, known) in [
            (&mut self.scheme, crate::looks::SCHEMES.as_slice()),
            (&mut self.backdrop, crate::looks::BACKDROPS.as_slice()),
            (&mut self.paper_look, crate::looks::PAPERS.as_slice()),
        ] {
            if !known.iter().any(|l| l.id == v.as_str()) {
                v.clear();
            }
        }
        if Onion::rgb(&self.checker_colour, u32::MAX) == u32::MAX {
            self.checker_colour = d.checker_colour.clone();
        }
        self.checker_size = self.checker_size.clamp(4, 40);
        // (as the current app: 256 MB to 256 GB)
        self.frame_memory_mb = self.frame_memory_mb.clamp(256, 256 * 1024);
        for (c, usual) in [
            (&mut self.grid_colour, &d.grid_colour),
            (&mut self.guide_colour, &d.guide_colour),
        ] {
            if Onion::rgb(c, 0x01_000000) == 0x01_000000 {
                *c = usual.clone();
            }
        }
        if !(self.ppi.is_finite() && self.ppi > 0.0) {
            self.ppi = d.ppi;
        }
        // (as the current app: at most 64 characters)
        self.skip_version = self.skip_version.chars().take(64).collect();
        self.last_version = self.last_version.chars().take(64).collect();
        let finite = |v: f32, f: f32| if v.is_finite() { v } else { f };
        self.ui_scale = nearest(finite(self.ui_scale, d.ui_scale), &UI_SCALES);
        self.zoom_speed = nearest(finite(self.zoom_speed, d.zoom_speed), &ZOOM_SPEEDS);
        use crate::shell::engine::brushes as br;
        self.pressure_points = crate::shell::engine::brushes::clean_points(&self.pressure_points);
        self.pressure_firmness = finite(self.pressure_firmness, d.pressure_firmness)
            .clamp(br::FIRMNESS.0, br::FIRMNESS.1);
        for v in [
            &mut self.smoothing.brush,
            &mut self.smoothing.eraser,
            &mut self.smoothing.smudge,
        ] {
            *v = finite(*v, 0.0).clamp(0.0, 1.0);
        }
        // (a daily drawing goal: at most a working day)
        self.drawing_goal = self.drawing_goal.min(600);
        // the onion skin, as the current app's `cleanOnion`
        let o = &mut self.onion;
        o.before = o.before.min(5);
        o.after = o.after.min(5);
        o.opacity = finite(o.opacity, 0.6).clamp(0.05, 1.0);
        let hex = |c: &str| c.len() == 7 && Onion::rgb(c, u32::MAX) != u32::MAX;
        if !hex(&o.before_colour) {
            o.before_colour = Onion::default().before_colour;
        }
        if !hex(&o.after_colour) {
            o.after_colour = Onion::default().after_colour;
        }
        if o.layers != "all" {
            o.layers = "active".into();
        }
        self.editable_strokes = self.editable_strokes.min(2000);
        self.shape_hold_ms = self.shape_hold_ms.clamp(200, 1500);
        for v in [
            &mut self.motion_filter,
            &mut self.pressure_smoothing,
            &mut self.mouse_taper,
            &mut self.steady_hands,
        ] {
            if !v.is_finite() {
                *v = 0.0;
            }
        }
        self.motion_filter = self.motion_filter.clamp(0.0, 1.0);
        self.pressure_smoothing = self.pressure_smoothing.clamp(0.0, 1.0);
        if !crate::shell::engine::drawtime::BREAK_EVERY.contains(&self.break_every) {
            self.break_every = 0;
        }
        self.steady_hands = self.steady_hands.clamp(0.0, 1.0);
        self.mouse_taper = self.mouse_taper.clamp(0.0, 100.0);
        self.steady_presets = std::mem::take(&mut self.steady_presets)
            .into_iter()
            .map(|p| p.fixed())
            .filter(|p| !p.name.is_empty())
            .take(crate::shell::engine::brushes::steady::MINE_MAX)
            .collect();
        self.undo_steps = self.undo_steps.clamp(10, 500);
        self.layout = self.layout.clean();
        self.workspaces = WorkspaceDef::clean(&self.workspaces);
        if !self.workspaces.iter().any(|w| w.id == self.workspace) {
            self.workspace = "draw".into();
        }
        if !["auto", "draw", "move", "off"].contains(&self.fingers.as_str()) {
            self.fingers = "auto".into();
        }
        self.recent_colours.retain(|c| parse_hex(c).is_some());
        self.recent_colours.truncate(12);
        self.ring_colours = self.ring_colours.min(crate::shell::ring::COLOURS_MAX);
        self.keys = crate::shell::shortcuts::clean(&self.keys);
        // (an old top of 6.06× is the new top, as the current app moves it)
        self.max_brush_size = if self.max_brush_size == 6.06 {
            br::SIZE_TOP
        } else {
            finite(self.max_brush_size, d.max_brush_size).clamp(0.5, br::SIZE_TOP)
        };
        self.brush_sizes
            .retain(|k, v| k.len() < 200 && v.size.is_finite() && v.opacity.is_finite());
        for v in self.brush_sizes.values_mut() {
            v.size = v.size.clamp(br::SIZE_MIN, br::SIZE_TOP);
            v.opacity = v.opacity.clamp(br::OPACITY_MIN, 1.0);
        }
        let tidy = |l: &mut Vec<String>, n: usize| {
            let mut seen = std::collections::HashSet::new();
            l.retain(|id| id.len() < 200 && seen.insert(id.clone()));
            l.truncate(n);
        };
        tidy(&mut self.favourite_brushes, 400);
        tidy(&mut self.recent_brushes, RECENT_BRUSHES);
        // (as the current app: one of the choices, else the default)
        if !AUTOSAVE_CHOICES.contains(&self.autosave_seconds) {
            self.autosave_seconds = d.autosave_seconds;
        }
        self.versions_kept = self.versions_kept.min(VERSIONS_MAX);
        self.new_width = self.new_width.clamp(SIDE_MIN, SIDE_MAX);
        self.new_height = self.new_height.clamp(SIDE_MIN, SIDE_MAX);
        self.new_fps = self.new_fps.clamp(1, FPS_MAX);
        self.recent_count = self.recent_count.min(RECENT_MAX);
        self.palettes_shown = self.palettes_shown.clamp(1, 10);
        self.share_name = self.share_name.trim().chars().take(40).collect();
        self
    }

    /// The settings in `text` (settings.json), cleaned; the defaults for anything it lacks
    /// or that isn't JSON.
    pub fn parse(text: &str) -> Settings {
        // (a value of the wrong kind drops only that value: each is read on its own)
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(text)
        else {
            return Settings::default();
        };
        // (settings from before workspaces: the layout in use becomes each one's, so
        // nothing moves, as the current app's `cleanWorkspaces`)
        let had_workspaces = map.contains_key("workspaces");
        // (settings from before the canvas-first interface: they get it, S18-T51)
        let had_interface = map.contains_key("interface");
        // (settings from before the warm-up's own drills: they're added to the choice once,
        // and corner marks, a placement test, leave it)
        let had_pool = map.contains_key("warmupPool");
        // (settings from before always saving: it's on for them, #1144)
        let had_always = map.contains_key("alwaysSave");
        let mut v = serde_json::to_value(Settings::default()).unwrap_or_default();
        if let serde_json::Value::Object(base) = &mut v {
            for (k, mut x) in map {
                if let Some((_, lo, hi)) = WHOLE.iter().find(|(n, ..)| *n == k)
                    && let Some(v) = x.as_f64()
                    && v.is_finite()
                {
                    x = serde_json::Value::from(v.round().clamp(*lo, *hi) as u32);
                }
                if let Some(slot) = base.get_mut(&k) {
                    let was = std::mem::replace(slot, x);
                    // (kept only if the whole still reads)
                    if serde_json::from_value::<Settings>(serde_json::Value::Object(base.clone()))
                        .is_err()
                    {
                        base.insert(k, was);
                    }
                }
            }
        }
        let mut s = serde_json::from_value::<Settings>(v)
            .unwrap_or_default()
            .clean();
        if !had_workspaces {
            for w in &mut s.workspaces {
                w.layout = s.layout;
            }
        }
        if !had_interface {
            s.interface = CORNERS.into();
        }
        if !had_always {
            s.always_save = true;
        }
        // (the pen's buttons as they used to start, both the quick ring: the usual ones now,
        // the canvas moved and a colour picked while held, #1162)
        // (once: a file from before then, which has no alwaysSave either)
        if !had_always && s.pen_buttons == ["ring", "ring"] {
            s.pen_buttons = crate::shell::gestures::PEN_USUAL
                .iter()
                .map(|x| x.to_string())
                .collect();
        }
        if !had_pool {
            let pool = crate::shell::engine::warmup::POOL;
            s.warmup_drills.retain(|x| pool.contains(&x.as_str()));
            // (the drills the warm-up took before: the rest are new to it)
            const OLD: [&str; 6] = [
                "ghosted-lines",
                "ellipse-pages",
                "angle-matching",
                "line-weight-pressure",
                "four-corner-marks",
                "gesture-30-second",
            ];
            for id in pool.iter().filter(|id| !OLD.contains(id)) {
                if !s.warmup_drills.iter().any(|x| x == id) {
                    s.warmup_drills.push(id.to_string());
                }
            }
            s.warmup_pool = WARMUP_POOL;
        }
        s
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Where they're kept.
pub fn file() -> std::path::PathBuf {
    crate::paths::config_dir().join("settings.json")
}

/// The settings as kept (the defaults if there's no file yet). A file that can't be read
/// as settings at all (damaged) is kept beside as `settings.json.damaged-<time>` first, so
/// the next change written over it loses nothing.
pub fn load() -> Settings {
    // the canvas-first interface is the only one now: a settings file that chose the
    // classic one opens canvas first too
    let mut s = load_file();
    s.interface = CORNERS.into();
    s
}

/// The settings as the file has them (the defaults when there's none or it's damaged).
fn load_file() -> Settings {
    let f = file();
    let bytes = match std::fs::read(&f) {
        Ok(b) => b,
        // a fresh install: the specialist extras off until asked for, and the first-run
        // setup to choose them (an update has a settings file: everything stays as it was)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Settings::fresh_install(),
        // (there but unreadable: the defaults, as ever)
        Err(_) => return Settings::default(),
    };
    let readable = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
        .is_some_and(|v| v.is_object());
    if !readable && !bytes.is_empty() {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut aside = f.as_os_str().to_owned();
        aside.push(format!(".damaged-{t}"));
        if let Err(e) = std::fs::copy(&f, std::path::PathBuf::from(&aside)) {
            eprintln!("krayumi: a damaged settings file couldn't be kept aside ({e})");
            crate::applog::warn(format!(
                "a damaged settings file couldn't be kept aside ({e})"
            ));
        }
        return Settings::default();
    }
    Settings::parse(&String::from_utf8_lossy(&bytes))
}

/// The newest settings waiting to be written, and whether a writer is running.
static PENDING: std::sync::Mutex<Option<(std::path::PathBuf, String)>> =
    std::sync::Mutex::new(None);
static WRITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Keeps `s`, on another thread (the newest wins when several come quickly).
pub fn save(s: &Settings) {
    save_to(file(), s.to_json());
}

fn save_to(path: std::path::PathBuf, json: String) {
    use std::sync::atomic::Ordering;
    if let Ok(mut p) = PENDING.lock() {
        *p = Some((path, json));
    }
    if WRITING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        loop {
            let next = PENDING.lock().ok().and_then(|mut p| p.take());
            match next {
                Some((path, json)) => {
                    if let Err(e) = crate::paths::write_atomic(&path, json.as_bytes()) {
                        eprintln!("krayumi: settings not kept ({e})");
                        crate::applog::warn(format!("settings not kept ({e})"));
                    }
                }
                None => {
                    WRITING.store(false, Ordering::Release);
                    // (one may have come between the take and the store)
                    if PENDING.lock().is_ok_and(|p| p.is_none())
                        || WRITING.swap(true, Ordering::AcqRel)
                    {
                        break;
                    }
                }
            }
        }
    });
}

/// Waits until the settings asked to be kept are written (quitting, checks).
pub fn flush() {
    for _ in 0..500 {
        if !WRITING.load(std::sync::atomic::Ordering::Acquire)
            && PENDING.lock().is_ok_and(|p| p.is_none())
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The window's size when it last closed, and whether it was maximized (kept beside the
/// settings, in the state folder: the compositor places the window, so there's no place to
/// keep on Wayland).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowPlace {
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for WindowPlace {
    fn default() -> Self {
        WindowPlace {
            width: 1280,
            height: 800,
            maximized: false,
        }
    }
}

impl WindowPlace {
    fn file() -> std::path::PathBuf {
        crate::paths::state_dir().join("window.json")
    }

    pub fn load() -> Option<WindowPlace> {
        let t = std::fs::read_to_string(Self::file()).ok()?;
        let w: WindowPlace = serde_json::from_str(&t).ok()?;
        (w.width >= 320 && w.height >= 240 && w.width <= 16384 && w.height <= 16384).then_some(w)
    }

    /// Kept (at once: it's written as the app closes).
    pub fn save(&self) {
        if let Ok(j) = serde_json::to_string(self) {
            let _ = crate::paths::write_atomic(&Self::file(), j.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    /// Settings from before the warm-up's own drills get them in the choice once (and lose
    /// corner marks); settings after keep what was chosen, even with them all unticked.
    #[test]
    fn old_warm_up_choices_get_the_new_drills_once() {
        let old =
            super::Settings::parse(r#"{"warmupDrills":["ghosted-lines","four-corner-marks"]}"#);
        assert!(old.warmup_drills.iter().any(|x| x == "ghosted-lines"));
        assert!(!old.warmup_drills.iter().any(|x| x == "four-corner-marks"));
        assert!(old.warmup_drills.iter().any(|x| x == "warm-squares-angles"));
        assert!(old.warmup_drills.iter().any(|x| x == "two-point-boxes"));
        assert_eq!(old.warmup_pool, super::WARMUP_POOL);
        let mut now = old.clone();
        now.warmup_drills = vec!["ghosted-lines".into()];
        let again = super::Settings::parse(&now.to_json());
        assert_eq!(again.warmup_drills, vec!["ghosted-lines".to_string()]);
    }
    #[test]
    fn the_new_settings_are_cleaned() {
        let mut s = super::Settings {
            export_format: "tiff".into(),
            export_quality: "huge".into(),
            grid_colour: "blue".into(),
            selection_tint: 3.0,
            accent: "#12345".into(),
            surround: "#333333".into(),
            checker_size: 1,
            frame_memory_mb: 1,
            ..Default::default()
        };
        s = s.clean();
        let d = super::Settings::default();
        assert_eq!(s.export_format, "mp4");
        assert_eq!(s.export_quality, "best");
        assert_eq!(s.grid_colour, d.grid_colour);
        assert_eq!(s.selection_tint, 0.8);
        assert_eq!(s.accent, "", "not a colour: the theme's");
        assert_eq!(s.surround, "#333333");
        assert_eq!(s.checker_size, 4);
        assert_eq!(s.frame_memory_mb, 256);
        // the reference's place and size, as the current app cleans them
        let s = super::Settings::parse(
            r#"{"reference": {"shown": true, "place": "moon", "split": 0.9,
                "float": {"x": -5, "y": 20, "w": 50, "h": 9000}}}"#,
        );
        // no folder: null, as the current app keeps it (and read back)
        let d = super::Settings::default();
        let v = serde_json::to_value(&d).unwrap();
        assert!(v["framesFolder"].is_null() && v["projectFolder"].is_null());
        assert_eq!(super::Settings::parse(&d.to_json()), d);
        let own = super::Settings {
            frames_folder: "/x/frames".into(),
            ..Default::default()
        };
        assert_eq!(
            super::Settings::parse(&own.to_json()).frames_folder,
            "/x/frames"
        );
        let r = &s.reference;
        assert!(r.shown);
        assert_eq!(r.place, super::RefLayout::default().place);
        assert_eq!(r.split, 0.75);
        assert_eq!(
            (r.float.x, r.float.y, r.float.w, r.float.h),
            (0.0, 20.0, 200.0, 4000.0)
        );
        // kept under the current app's names
        let v = serde_json::to_value(&s).unwrap();
        for k in [
            "exportFormat",
            "gridColour",
            "selectionTint",
            "marchingAnts",
            "smoothZoom",
            "brushFollowsZoom",
            "accent",
            "surround",
            "checkerSize",
            "checkerColour",
            "projectFolder",
            "shareRelay",
            "askToDelete",
            "defaultBrush",
            "frameMemoryMb",
            "framesFolder",
            "gridSize",
            "guideColour",
            "exportCredits",
            "exportQuality",
        ] {
            assert!(v.get(k).is_some(), "{k}");
        }
    }

    use super::*;

    #[test]
    fn missing_and_wrong_values_fall_back() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("[1, 2]"), Settings::default());
        let s = Settings::parse(
            r#"{"uiScale": 1.3, "versionsKept": 500, "autosaveSeconds": 25, "theme": "dark",
                "leftHanded": "yes", "newWidth": 10, "newFps": 0, "shareName": "  Ana  ",
                "someOtherAppSetting": {"x": 1}, "zoomSpeed": null}"#,
        );
        assert_eq!(s.ui_scale, 1.25);
        assert_eq!(s.versions_kept, VERSIONS_MAX);
        assert_eq!(
            s.autosave_seconds, 20,
            "not one of the choices: the default"
        );
        assert_eq!(s.theme, Theme::Dark);
        assert!(!s.left_handed, "a value of the wrong kind is dropped");
        assert_eq!((s.new_width, s.new_fps), (SIDE_MIN, 1));
        let c = Settings::parse(
            r#"{"versionsKept": -5, "newWidth": 1000.6, "recentCount": 40, "newHeight": 2e9}"#,
        );
        assert_eq!(
            (c.versions_kept, c.new_width, c.recent_count, c.new_height),
            (0, 1001, 40, SIDE_MAX)
        );
        assert_eq!(Settings::parse(r#"{"versionsKept": 3.4}"#).versions_kept, 3);
        assert_eq!(s.share_name, "Ana");
        assert_eq!(s.zoom_speed, 1.0);
    }

    #[test]
    fn they_read_back_as_written_and_keep_the_current_apps_names() {
        let s = Settings {
            theme: Theme::System,
            left_handed: true,
            versions_kept: 5,
            share_name: "Rin".into(),
            wheel: Wheel::Zoom,
            ..Default::default()
        };
        let j = s.to_json();
        for name in [
            "\"theme\": \"system\"",
            "\"leftHanded\": true",
            "\"versionsKept\": 5",
            "\"shareName\": \"Rin\"",
            "\"wheel\": \"zoom\"",
            "\"autosaveSeconds\": 20",
        ] {
            assert!(j.contains(name), "{name} in {j}");
        }
        assert_eq!(Settings::parse(&j), s);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let d = std::env::temp_dir().join(format!("pp-settings-damaged-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.clone()));
        std::fs::create_dir_all(crate::paths::config_dir()).unwrap();
        std::fs::write(file(), b"{\"theme\": \"dark\", \"vers").unwrap();
        // (the defaults, canvas first: the only layout)
        assert_eq!(
            load(),
            Settings {
                interface: CORNERS.into(),
                ..Settings::default()
            }
        );
        let aside: Vec<_> = std::fs::read_dir(crate::paths::config_dir())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("settings.json.damaged-")
            })
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(
            std::fs::read(aside[0].path()).unwrap(),
            b"{\"theme\": \"dark\", \"vers"
        );
        let _ = std::fs::remove_dir_all(&d);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    #[test]
    fn kept_off_the_thread_in_a_folder_of_its_own() {
        let d = std::env::temp_dir().join(format!("pp-settings-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.clone()));
        let f = file();
        assert!(f.starts_with(&d));
        let s = Settings {
            ui_scale: 1.5,
            ..Default::default()
        };
        for k in [0.8, 0.9, 1.5] {
            save_to(
                f.clone(),
                Settings {
                    ui_scale: k,
                    ..s.clone()
                }
                .to_json(),
            );
        }
        flush();
        assert_eq!(load().ui_scale, 1.5, "the newest is kept");
        WindowPlace {
            width: 1500,
            height: 900,
            maximized: true,
        }
        .save();
        assert_eq!(
            WindowPlace::load().map(|w| (w.width, w.maximized)),
            Some((1500, true))
        );
        let _ = std::fs::remove_dir_all(&d);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }
}

#[cfg(test)]
mod gap_tests {
    use super::*;

    #[test]
    fn the_fills_gap_sizes() {
        let mut s = Settings::default();
        assert_eq!(
            (s.fill_gap_px(), s.fill_gap_engine()),
            (5, 3),
            "medium to start"
        );
        s.fill_gap = 0;
        assert_eq!(s.fill_gap_px(), 2);
        s.fill_gap = 2;
        assert_eq!((s.fill_gap_px(), s.fill_gap_engine()), (10, 5));
        s.fill_gap = 3;
        s.fill_gap_custom = 100;
        assert_eq!(s.fill_gap_px(), FILL_GAP_MAX);
        s.fill_gap_custom = 1;
        assert_eq!(s.fill_gap_px(), 1);
        s.fill_gap_custom = 50;
        assert_eq!(s.fill_gap_px(), 15);
    }
}
