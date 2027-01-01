//! The bottom strip, one per workspace, all dark with 22 px corners:
//! - Animate: the timeline (the design's Option 2): the "where you are and drawing" row of
//!   icon trays, the grid (layers, cels sized by their hold, the sound row, the playhead)
//!   and the "playback and view" bar.
//! - Draw: the frame strip (layer, onion skin, the drawings in this cut, New).
//! - Colour: the drawings to colour, with their progress.
//! - Review: the review player (the scrub track with the notes, previous note, Play, next).
//!
//! The grid is read-only here; editing it is the timeline's next step. Nothing animates:
//! trays open and fold back at once, so an idle strip draws nothing.

use krayumi_gpu::Quad;
use krayumi_ui::text::{Laid, Style};
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Rect, Response, id};

use crate::shell::engine::frames::{self, Mark, Thumb, ops};
use crate::shell::engine::shots;
use crate::shell::engine::sound;
use crate::shell::engine::together;
use crate::state::{Action, ColourStatus, State, Workspace};

// ---- the design's colours ----

const ON_DARK: [f32; 4] = hex(0xF6F4EF);
const MUTED: [f32; 4] = hex(0xA9A8AE);
const INK: [f32; 4] = hex(0x16161A);
const RAISED: [f32; 4] = hex(0x2A2A30);
const RAISED_OPEN: [f32; 4] = hex(0x3A3A42);
const TRAY_OPEN: [f32; 4] = hex(0x24242A);
const GRID: [f32; 4] = hex(0x1E1E24);
const GRID_LINE: [f32; 4] = hex(0x2B2B32);
const CEL: [f32; 4] = hex(0x34343C);
const CEL_PICKED: [f32; 4] = hex(0x4A4A55);
const CEL_LINE: [f32; 4] = hex(0x45454E);
const TRACK: [f32; 4] = hex(0x34343C);
const RULER: [f32; 4] = hex(0x8C8B92);
const CORAL: [f32; 4] = hex(0xE8492F);
const SUN: [f32; 4] = hex(0xFFD84D);
const LEAF: [f32; 4] = hex(0x5FD08A);
const SOUND: [f32; 4] = hex(0x4A3F7A);
const ACTIVE_ROW: [f32; 4] = hex(0x2E2A26);
const WHITE: [f32; 4] = hex(0xFFFFFF);
/// cels picked together (Ctrl+click)
const PICK: [f32; 4] = hex(0x8FB4FF);

// ---- icons (24 × 24 paths, drawn as 2 px lines) ----

const CLAP: &str = "M4 10h16v10H4Z M4 10 5.5 5l14-1 0.5 4 M9 4.6 8 9.5 M14 4.2 13 9.5";
const FILM: &str = "M4 5h16v14H4Z M8 5v14 M16 5v14 M4 9h4 M4 15h4 M16 9h4 M16 15h4";
const PENCIL_PLUS: &str = "M4 20l1-4L15 6l3 3L8 19Z M13 8l3 3 M19 14v6 M16 17h6";
const DUP: &str = "M9 9h11v11H9Z M5 15V4h11";
const BLANK: &str = "M6 4h12v16H6Z";
const CLOCK: &str = "M12 3a9 9 0 1 0 0.01 0Z M12 7v5l3 2";
const KEY: &str = "M14.5 4a5 5 0 1 1-4.2 7.7L4 18v2h3v-2h2v-2h2l1.2-1.2 M16 8h0.01";
const DIAMOND: &str = "M12 4l8 8-8 8-8-8Z";
const DOT: &str = "M12 8a4 4 0 1 0 0.01 0Z";
const CLEAR: &str = "M6 6l12 12 M18 6 6 18";
const MOUTH: &str = "M3 12c3-4 15-4 18 0c-3 5-15 5-18 0Z M3 12h18";
/// A metronome (Find beats).
const METRONOME: &str = "M9 3h6l4 18H5Z M5 16h14 M12 16l5-10";
const FRAMES: &str = "M3 6h5v12H3Z M9.5 6h5v12h-5Z M16 6h5v12h-5Z";
const EXTEND: &str = "M4 12h16 M16 8l4 4-4 4 M4 7v10";
const REVERSE: &str = "M4 9h13l-3-3 M20 15H7l3 3";
/// a film camera
const CAMERA: &str =
    "M3 8h12v9H3Z M15 11l6-3v9l-6-3 M6 8a2.5 2.5 0 1 1 0.01 0Z M11 8a2.5 2.5 0 1 1 0.01 0Z";
const CHEVRON_RIGHT: &str = "M9 6l6 6-6 6";
const CHEVRON_LEFT: &str = "M15 6l-6 6 6 6";
const CHEVRON_DOWN: &str = "M6 9l6 6 6-6";
const PREVIOUS: &str = "M15 5l-7 7 7 7";
const NEXT: &str = "M9 5l7 7-7 7";
const PLUS: &str = "M12 5v14M5 12h14";
const LAYERS: &str = "M12 3 3 8l9 5 9-5Z M3 13l9 5 9-5";
/// the onion skin's two circles (the second drawn fainter)
const ONION_A: &str = "M2.6 12a6 6 0 1 0 12 0a6 6 0 1 0-12 0Z";
const ONION_B: &str = "M9.4 12a6 6 0 1 0 12 0a6 6 0 1 0-12 0Z";
const LOOP: &str = "M17 2l4 4-4 4 M3 12V9a3 3 0 0 1 3-3h15 M7 22l-4-4 4-4 M21 12v3a3 3 0 0 1-3 3H3";
const WAVE: &str = "M4 10v4M8 7v10M12 4v16M16 8v8M20 11v2";
/// filled shapes, as lines close enough together to fill them
const PLAY: &str = "M7 4v16l13-8Z M8.5 7v10l8.5-5Z M10 10v4l3.5-2Z";
const PAUSE: &str = "M7 5v14M9 5v14 M15 5v14M17 5v14";
const MOUNTAIN: &str = "M1.7 18.9 9.4 8.6l4.3 5.1 2.6-2.6 6 7.7Z M2.7 17.5H21.2 M3.9 16H20.1 \
     M5 14.5H18.9 M6.1 13H13.1 M14.4 13H17.7 M7.2 11.5H11.9 M15.9 11.5H16.6 M8.4 10H10.6";

// ---- the trays ----

struct TrayOption {
    label: String,
    icon: &'static str,
    tag: String,
    /// what picking it does (None: its label, as a named action)
    action: Option<Action>,
}

struct Tray {
    name: &'static str,
    right: bool,
    /// coral (the New tray)
    accent: bool,
    options: Vec<TrayOption>,
    /// the option showing on its trigger
    current: usize,
}

fn opt(label: &str, icon: &'static str, tag: &str) -> TrayOption {
    TrayOption {
        label: label.into(),
        icon,
        tag: tag.into(),
        action: None,
    }
}

/// A cut's name in the Cut tray: its name and length in seconds (as the current app's
/// picker: "Cut 1 · 1.5 s").
pub fn cut_label(s: &State, si: usize, ci: usize) -> String {
    let c = &s.cuts.scenes[si].cuts[ci];
    let secs = frames::cuts::len_of(s, si, ci) as f32 / s.fps.max(1) as f32;
    format!("{} · {secs:.1} s", c.name)
}

/// The timeline's icon trays, as the design has them: two on the left (where you are: every
/// scene, every cut of this one, and a new one), four on the right (drawing).
fn trays(s: &State) -> [Tray; 6] {
    use frames::cuts::ops as cops;
    let (sc, ct) = (s.cuts.scene, s.cuts.cut);
    let mut scenes: Vec<TrayOption> = s
        .cuts
        .scenes
        .iter()
        .enumerate()
        .map(|(i, x)| TrayOption {
            label: x.name.clone(),
            icon: CLAP,
            tag: (i + 1).to_string(),
            action: Some(Action::Other(cops::name(cops::GO, i, 0, ""))),
        })
        .collect();
    scenes.push(TrayOption {
        label: "New scene".into(),
        icon: PLUS,
        tag: String::new(),
        action: Some(Action::Other(cops::name(cops::NEW_SCENE, sc, ct, ""))),
    });
    let mut cuts: Vec<TrayOption> = (0..s.cuts.scenes[sc].cuts.len())
        .map(|i| TrayOption {
            label: cut_label(s, sc, i),
            icon: FILM,
            tag: (i + 1).to_string(),
            action: Some(Action::Other(cops::name(cops::GO, sc, i, ""))),
        })
        .collect();
    cuts.push(TrayOption {
        label: "New cut".into(),
        icon: PLUS,
        tag: String::new(),
        action: Some(Action::Other(cops::name(cops::NEW_CUT, sc, ct, ""))),
    });
    let fixed = |name, right, accent, options: Vec<TrayOption>, i: usize| Tray {
        name,
        right,
        accent,
        current: s.strips.picked[i].min(options.len() - 1),
        options,
    };
    [
        Tray {
            name: "Scene",
            right: false,
            accent: false,
            options: scenes,
            current: sc,
        },
        Tray {
            name: "Cut",
            right: false,
            accent: false,
            options: cuts,
            current: ct,
        },
        fixed(
            "New",
            true,
            false,
            vec![
                TrayOption {
                    action: Some(Action::NewDrawing),
                    ..opt("New drawing", PENCIL_PLUS, "")
                },
                opt("Duplicate drawing", DUP, ""),
                opt("Blank frame", BLANK, ""),
            ],
            2,
        ),
        fixed(
            "Hold",
            true,
            false,
            vec![
                opt("Hold on 1s", CLOCK, "1s"),
                opt("Hold on 2s", CLOCK, "2s"),
                opt("Hold on 3s", CLOCK, "3s"),
            ],
            3,
        ),
        fixed(
            "Mark frame",
            true,
            false,
            vec![
                opt("Key", KEY, "K"),
                opt("Breakdown", DIAMOND, "B"),
                opt("In-between", DOT, ""),
                opt("Clear mark", CLEAR, ""),
            ],
            4,
        ),
        fixed(
            "Frames",
            true,
            false,
            vec![
                opt("Insert frame", FRAMES, "+"),
                opt("Remove frame", FRAMES, "−"),
                opt("Extend hold", EXTEND, ""),
                opt("Reverse frames", REVERSE, ""),
            ],
            5,
        ),
    ]
}

/// What the grid shows ("Show ▾").
pub const SHOW: [&str; 3] = ["All", "Keys and breakdowns", "Keys only"];
/// Onion skin's ranges ("onion ▾"): (label, before, after).
/// Onion skin's strengths: (label, the nearest drawing's opacity).
pub const ONION_EVERY_LAYER: &str = "Every layer";
pub const ONION_EVERYONE: &str = "Everyone’s drawings";
pub const ONION_KEYS_ONLY: &str = "Keys and breakdowns only";
pub const ONION_SHIFT: &str = "Shift & trace…";
pub const PLAY_RANGES: [&str; 2] = ["This cut", "The whole scene"];
pub const PLAY_MODES: [&str; 3] = ["Once", "Loop", "Ping-pong"];
pub const FRAME_RATES: [u32; 5] = [12, 24, 25, 30, 60];
/// The timeline's zoom: a frame's width, as the design's slider.
pub const ZOOM_MIN: f32 = 8.0;
pub const ZOOM_MAX: f32 = 44.0;
pub const ZOOM_STEP: f32 = 6.0;

/// A cel being dragged, as the current app's timeline drags one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CelDrag {
    layer: usize,
    cel: usize,
    /// by its right edge: its hold; else its place
    hold: bool,
    x0: f32,
    hold0: u32,
    /// frames moved so far
    by: i64,
}

/// The cels picked together on layer `li` (Ctrl+click), while its drawings are in the order
/// they were picked in (undo, a new drawing or a move elsewhere end them); none when fewer
/// than two.
pub fn picked_cels(s: &State, li: usize) -> Vec<usize> {
    match (&s.strips.picks, s.sheet.tracks.get(li)) {
        (Some((l, cels, order)), Some(t))
            if *l == li
                && cels.len() > 1
                && t.cels.iter().map(|c| c.drawing).eq(order.iter().copied()) =>
        {
            cels.clone()
        }
        _ => Vec::new(),
    }
}

/// Ctrl+click on cel `n` of layer `li`: picked with the others, or not.
fn toggle_pick(s: &mut State, li: usize, n: usize) {
    let mut cels = match &s.strips.picks {
        Some((l, c, order))
            if *l == li
                && s.sheet.tracks.get(li).is_some_and(|t| {
                    t.cels.iter().map(|c| c.drawing).eq(order.iter().copied())
                }) =>
        {
            c.clone()
        }
        _ => Vec::new(),
    };
    if let Some(k) = cels.iter().position(|&c| c == n) {
        cels.remove(k);
    } else {
        cels.push(n);
    }
    let order = s
        .sheet
        .tracks
        .get(li)
        .map(|t| t.cels.iter().map(|c| c.drawing).collect())
        .unwrap_or_default();
    s.strips.picks = Some((li, cels, order));
    s.active_layer = li;
}

/// The picked cels of the active layer each held `by` frames longer (shorter): one step.
pub fn hold_picked(s: &mut State, by: i64) -> bool {
    let li = s.active_layer;
    let cels = picked_cels(s, li);
    let Some(t) = s.sheet.tracks.get(li).filter(|_| !cels.is_empty()) else {
        return false;
    };
    let pairs: Vec<String> = cels
        .iter()
        .filter_map(|&i| t.cels.get(i).map(|c| (i, c.hold)))
        .map(|(i, h)| {
            format!(
                "{i}:{}",
                (h as i64 + by).clamp(1, frames::Track::HOLD_MAX as i64)
            )
        })
        .collect();
    s.actions.push(Action::Other(format!(
        "{}{}",
        ops::SET_HOLDS,
        pairs.join(" ")
    )));
    true
}

/// The in and out handles' flags (the ruler's top, logical px): with no loop range set,
/// only they take a press.
const HANDLE_FLAG: f32 = 11.0;

/// How near a cel's right edge (logical px) a press drags its hold.
const EDGE: f32 = 8.0;

/// A cel `w` wide's grip: [`EDGE`], or its last third when it's short (zoomed out), so the
/// rest of it still moves it.
fn edge_of(w: f32) -> f32 {
    EDGE.min(w / 3.0)
}

/// This piece's own state (anything it needs that the rest of the app doesn't).
#[derive(Debug, Clone)]
pub struct StripsState {
    /// the open tray (an index into the trays), if any: one at a time
    pub open_tray: Option<usize>,
    /// each tray's current option
    pub picked: [usize; 6],
    /// how far each tray is open (0 folded, 1 open; eased, so it slides)
    pub tray_p: [f32; 6],
    /// how long a tray takes to open or fold back (checks: none)
    pub tray_secs: f32,
    /// a sound clip being dragged along the scene: which, where the pointer went down, and
    /// the clip's start then
    sound_drag: Option<(usize, f32, i64)>,
    /// a clip's fade handle or volume key being dragged (S23-T16)
    sound_edit: Option<SoundEdit>,
    /// the grid's horizontal scroll, logical pixels
    pub scroll_x: f32,
    pub show: usize,
    pub play_range: usize,
    pub play_mode: usize,
    /// the pose test (S23-T26): 0 every frame, 1 keys and breakdowns, 2 keys only
    pub play_poses: usize,
    /// how Play shows heavy scenes (S23-T27): 0 full, 1 half, 2 quarter quality
    pub play_quality: usize,
    /// the help's preview shows the pose test without playing
    pub pose_demo: bool,
    /// the ruler's in (true) or out handle being dragged
    range_drag: Option<bool>,
    /// the picked frames' end being dragged (S23-T14): where the pointer went down, the
    /// range's length then
    retime_drag: Option<(f32, u32)>,
    /// the transition into the next cut being dragged longer or shorter (S23-T13): where
    /// the pointer went down, its length then
    trans_drag: Option<(f32, u32)>,
    /// the last frame the review player's scrub asked for (so a drag asks once per frame)
    scrub_last: Option<u32>,
    /// whether a dropdown's menu was open when its button was pressed (that press closes it)
    pressed_open: bool,
    /// the layer a right-click menu is about
    menu_layer: usize,
    /// the scene and cut a right-click menu is about (and whether it's the scene's)
    pub menu_cut: (usize, usize, bool),
    /// the drawing a right-click menu is about
    menu_drawing: usize,
    /// the frame the ruler's right-click menu is about
    menu_frame: u32,
    /// the drawings strip's frame a right-click menu is about (its drawing), and the one
    /// waiting on "Are you sure you want to delete frame?" (with its "Don't ask me again")
    menu_strip_drawing: u32,
    pub delete_ask: Option<u32>,
    /// the onion skin's pop-up, while it's up: the button it opened from
    onion_pop: Option<Rect>,
    /// whose menu is up on the timeline (drawing together)
    menu_person: String,
    delete_was: bool,
    delete_dont_ask: bool,
    /// the frames picked with Shift+click on a layer (its index): the frame tools work on
    /// them (copy, paste, duplicate, reverse, cycle)
    pub range: Option<(usize, frames::FrameRange)>,
    /// a cel being dragged: its hold (by its right edge) or its place
    cel_drag: Option<CelDrag>,
    /// a hold dragged on the timeline ends on a marker within two frames of the pointer
    pub snap_markers: bool,
    /// cels picked together with Ctrl+click (a layer's index, its cels' places, and its
    /// drawings in order when they were picked: they hold while that order does)
    pub picks: Option<(usize, Vec<usize>, Vec<u32>)>,
    /// a picked block's holds when its drag began (a hold drag sets each from these)
    group_hold0: Vec<(usize, u32)>,
    /// the ruler being dragged along (scrubbing)
    scrubbing: bool,
    /// a layer's name being renamed here (its field is the timeline's, not the panel's), and
    /// the last click on a name (a second one soon after renames it)
    pub rename_here: bool,
    last_name_click: Option<(usize, std::time::Instant)>,
    /// a layer's row being dragged to a new place: the layer, where the press was, whether
    /// it has moved enough to be a drag; and the row boundary it would go to
    layer_drag: Option<(usize, f32, bool)>,
    layer_slot: Option<usize>,
    /// frames boxed on several layers (a drag over the grid's empty space): each layer's
    /// frames (the frame tools work on each); and the box being drawn (frame and row where it
    /// began, in the grid's terms)
    pub boxed: Vec<(usize, frames::FrameRange)>,
    box_from: Option<(f32, f32)>,
    /// the onion skin's range handle being dragged: before (true) or after
    onion_drag: Option<bool>,
    /// the timeline itself being moved (by its grip) or sized (by its corner): where the
    /// pointer went down and its rect then; the grip's last click (a double-click puts it
    /// back along the foot)
    move_drag: Option<(f32, f32, Rect)>,
    size_drag: Option<(f32, f32, Rect)>,
    grip_click: Option<std::time::Instant>,
    /// solo: the layer shown alone, and every layer's eye before (put back when it ends)
    pub solo: Option<(usize, Vec<bool>)>,
    /// where the widgets went in the last pass (for the tests)
    #[cfg(test)]
    hits: std::collections::HashMap<String, Rect>,
}

impl Default for StripsState {
    fn default() -> Self {
        StripsState {
            open_tray: None,
            tray_p: [0.0; 6],
            tray_secs: TRAY_SECS,
            // Scene 1, Cut 2, New drawing, Hold on 2s, Key, Insert frame
            picked: [0, 1, 0, 1, 0, 0],
            sound_drag: None,
            sound_edit: None,
            scroll_x: 0.0,
            show: 0,
            play_range: 0,
            range_drag: None,
            retime_drag: None,
            trans_drag: None,
            play_mode: 1,
            play_poses: 0,
            play_quality: 0,
            pose_demo: false,
            scrub_last: None,
            pressed_open: false,
            menu_layer: 0,
            menu_cut: (0, 0, false),
            menu_drawing: 0,
            menu_frame: 0,
            menu_strip_drawing: 0,
            delete_ask: None,
            onion_pop: None,
            menu_person: String::new(),
            delete_was: false,
            delete_dont_ask: false,
            range: None,
            cel_drag: None,
            snap_markers: true,
            picks: None,
            group_hold0: Vec::new(),
            scrubbing: false,
            rename_here: false,
            last_name_click: None,
            layer_drag: None,
            layer_slot: None,
            solo: None,
            boxed: Vec::new(),
            box_from: None,
            onion_drag: None,
            move_drag: None,
            size_drag: None,
            grip_click: None,
            #[cfg(test)]
            hits: Default::default(),
        }
    }
}

impl StripsState {
    /// A sound clip is being dragged (its move becomes an undo step once let go).
    pub fn dragging_sound(&self) -> bool {
        self.sound_drag.is_some() || self.sound_edit.is_some()
    }

    /// A cel is being dragged (its hold or place: one undo step once let go).
    pub fn dragging_cel(&self) -> bool {
        self.cel_drag.is_some()
    }
}

pub fn build(f: &mut Frame, r: Rect, s: &mut State) {
    // what the strips show follows the exposure sheet
    frames::derive(s);
    keys(f, s);
    // twice: first for the input (what's clicked changes the state, menus open and pick),
    // then to draw the state as it is now, so a click shows in the pass it happens in
    DRAW.set(false);
    strip(f, r, s);
    #[cfg(test)]
    s.strips.hits.clear();
    DRAW.set(true);
    put(f, Quad::rect(r.x, r.y, r.w, r.h, INK).radius(22.0));
    strip(f, r, s);
    if s.workspace.has_timeline() && s.settings.corners() {
        move_and_size(f, r, s);
    }
}

/// The timeline moved and sized by hand (12-21): a grip along its top's middle moves it
/// anywhere over the canvas, its top right corner sizes it (smaller or larger); let go near
/// a window's edge, it snaps against it and stays there as the window changes size. A
/// double-click on the grip puts it back along the window's foot.
fn move_and_size(f: &mut Frame, r: Rect, s: &mut State) {
    let win = f.window();
    let p = f.pointer();
    let grip = Rect::new(r.x + r.w / 2.0 - 30.0, r.y, 60.0, 12.0);
    // (in the corner's rounding, clear of the trays under it)
    let corner = Rect::new(r.right() - 32.0, r.y + 1.0, 20.0, 9.0);
    hit(s, "strips/grip", grip);
    hit(s, "strips/size", corner);
    let gres = f.interact(id("strips/grip"), grip);
    let cres = f.interact(id("strips/size"), corner);
    // the grip: a short bar, brighter under the pointer
    let on = gres.hovered || s.strips.move_drag.is_some();
    f.put(
        Quad::rect(
            grip.x + 14.0,
            grip.y + 4.0,
            32.0,
            4.0,
            alpha(ON_DARK, if on { 0.7 } else { 0.3 }),
        )
        .radius(2.0),
    );
    // the corner: two short strokes
    let con = cres.hovered || s.strips.size_drag.is_some();
    let c = alpha(ON_DARK, if con { 0.8 } else { 0.3 });
    f.put(Quad::rect(corner.right() - 14.0, corner.y + 4.0, 8.0, 2.0, c).radius(1.0));
    f.put(Quad::rect(corner.right() - 8.0, corner.y + 4.0, 2.0, 8.0, c).radius(1.0));
    if gres.hovered {
        f.tooltip(
            id("strips/grip"),
            "Drag to move the timeline (double-click: back to the bottom)",
            grip,
        );
    }
    if cres.hovered {
        f.tooltip(
            id("strips/size"),
            "Drag to make the timeline smaller or larger",
            corner,
        );
    }
    if con {
        f.want_resize_cursor();
    }
    if gres.held && p.pressed && s.strips.move_drag.is_none() {
        let now = std::time::Instant::now();
        if s.strips
            .grip_click
            .is_some_and(|t| now.duration_since(t).as_millis() < DOUBLE_CLICK_MS)
        {
            s.settings.layout.strip_at = None;
            s.settings.layout.strip_snap = [false; 4];
            s.strips.grip_click = None;
            return;
        }
        s.strips.grip_click = Some(now);
        s.strips.move_drag = Some((p.x, p.y, r));
    }
    if cres.held && p.pressed && s.strips.size_drag.is_none() {
        s.strips.size_drag = Some((p.x, p.y, r));
    }
    let l = &mut s.settings.layout;
    if let Some((x0, y0, r0)) = s.strips.move_drag {
        let moved = Rect::new(r0.x + p.x - x0, r0.y + p.y - y0, r0.w, r0.h);
        l.strip_at = Some([moved.x, moved.y, moved.w, moved.h]);
        l.strip_snap = [false; 4];
        if !p.down {
            s.strips.move_drag = None;
            l.strip_snap = crate::shell::corners::snaps(win, moved);
        }
    }
    if let Some((x0, y0, r0)) = s.strips.size_drag {
        // (its bottom left stays: the top right corner follows the pointer)
        let w = (r0.w + p.x - x0).max(crate::shell::corners::STRIP_MIN_W);
        let h = (r0.h - (p.y - y0)).max(crate::shell::corners::STRIP_MIN_H);
        let sized = Rect::new(r0.x, r0.bottom() - h, w, h);
        let keep = l.strip_snap;
        l.strip_at = Some([sized.x, sized.y, sized.w, sized.h]);
        // (sized against its bottom edge: it stays against it; the right one lets go)
        l.strip_snap = [keep[0], false, false, keep[3]];
        if !p.down {
            s.strips.size_drag = None;
            l.strip_snap = crate::shell::corners::snaps(win, sized);
        }
    }
}

/// The timeline's keys (not while typing): N a new drawing, O onion skin, ← and → a frame,
/// Enter plays or stops.
fn keys(f: &mut Frame, s: &mut State) {
    if f.typing() {
        return;
    }
    if f.take_plain_key("n") {
        s.actions.push(Action::NewDrawing);
    }
    // F5, F6, F7 and with Shift, as Animate's: extend a frame, a keyframe (a copy), a blank
    // keyframe; take a frame away, take the keyframe away
    for (shift, key, op) in [
        (true, "F5", frames::ops::REMOVE_FRAME),
        (true, "F6", frames::ops::CLEAR_KEY),
        (false, "F5", frames::ops::EXTEND_FRAME),
        (false, "F6", frames::ops::INSERT_KEY),
        (false, "F7", frames::ops::INSERT_BLANK_KEY),
    ] {
        let hit = if shift {
            f.take_shift_key(key)
        } else {
            f.take_plain_key(key)
        };
        if hit {
            // (frames picked together: F5 and Shift+F5 hold each of them)
            let by = match op {
                frames::ops::EXTEND_FRAME => 1,
                frames::ops::REMOVE_FRAME => -1,
                _ => 0,
            };
            if by == 0 || !hold_picked(s, by) {
                s.actions.push(Action::Other(op.into()));
            }
        }
    }
    // Shift+O: this frame pinned to the light table (or taken off it); Shift+Space plays
    // (before O: a plain key's check doesn't tell Shift)
    if f.take_shift_key("o") {
        s.actions.push(Action::Other(frames::ops::PIN.into()));
    }
    if f.take_plain_key("o") {
        s.onion = !s.onion;
    }
    if f.take_shift_key("space") {
        s.actions.push(if s.playing {
            Action::Stop
        } else {
            Action::Play
        });
    }
    // Alt+I and Alt+O: the loop range from or to this frame
    if f.take_alt_key("i") {
        s.actions.push(Action::Other(frames::ops::LOOP_FROM.into()));
    }
    if f.take_alt_key("o") {
        s.actions.push(Action::Other(frames::ops::LOOP_TO.into()));
    }
    // the frame tools, on the picked frames (or the cel under the playhead)
    if f.take_alt_key("c") {
        s.actions
            .push(Action::Other(frames::ops::COPY_FRAMES.into()));
    }
    if f.take_alt_key("v") {
        s.actions
            .push(Action::Other(frames::ops::PASTE_FRAMES.into()));
    }
    if f.take_shift_key("d") {
        s.actions
            .push(Action::Other(frames::ops::DUPLICATE_FRAMES.into()));
    }
    // Shift+M: a sync marker on this frame, or off it (while playing: tapped to the sound,
    // only added)
    if f.take_shift_key("m") {
        s.actions.push(Action::Other(
            if s.playing {
                frames::ops::MARKER_ADD
            } else {
                frames::ops::MARKER
            }
            .into(),
        ));
    }
    // Shift+K: the drawing here marked key → breakdown → in-between → none (the current
    // app's `markKind`)
    if f.take_shift_key("k") {
        let mark = s
            .sheet
            .tracks
            .get(s.active_layer)
            .and_then(|t| t.at(s.frame).map(|(i, _)| t.cels[i]))
            .filter(|c| c.drawing != 0)
            .map(|c| c.mark);
        if let Some(m) = mark {
            let next = match m {
                Mark::None => frames::ops::KEY,
                Mark::Key => frames::ops::BREAKDOWN,
                Mark::Breakdown => frames::ops::IN_BETWEEN,
                Mark::InBetween => frames::ops::CLEAR_MARK,
            };
            s.actions.push(Action::Other(next.into()));
        }
    }
    // (a drag of the picked frames' end ends with them: undone, or picked away)
    if s.strips.range.is_none() {
        s.strips.retime_drag = None;
    }
    if s.strips.range.is_some() && f.take_key("Escape", false) {
        s.strips.range = None;
    }
    // (every press since the last pass: quick presses each step, none is lost)
    while f.take_key("Left", false) {
        s.actions.push(Action::PreviousFrame);
    }
    while f.take_key("Right", false) {
        s.actions.push(Action::NextFrame);
    }
    if f.take_key("Return", false) {
        s.actions.push(if s.playing {
            Action::Stop
        } else {
            Action::Play
        });
    }
}

fn strip(f: &mut Frame, r: Rect, s: &mut State) {
    match s.workspace {
        Workspace::Animate | Workspace::Everything => timeline(f, r, s),
        Workspace::Draw => frame_strip(f, r, s),
        Workspace::Colour => to_colour(f, r, s),
        Workspace::Review => review_player(f, r, s),
    }
}

// ---- small helpers ----

thread_local! {
    /// Whether this run of the strip draws (the second) or only takes the input (the first).
    static DRAW: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Where presses reach (the rows in view, while the grid's rows scroll), if limited.
    static REACH: std::cell::Cell<Option<Rect>> = const { std::cell::Cell::new(None) };
}

fn drawing() -> bool {
    DRAW.get()
}

fn put(f: &mut Frame, q: Quad) {
    if drawing() {
        f.put(q);
    }
}

fn icon(f: &mut Frame, path: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
    if drawing() {
        f.icon(path, x, y, size, color);
    }
}

fn put_text(f: &mut Frame, laid: &Laid, x: f32, y: f32) {
    if drawing() {
        f.put_text(laid, x, y);
    }
}

fn tooltip(f: &mut Frame, owner: u64, label: &str, r: Rect) {
    if drawing() {
        f.tooltip(owner, label, r);
    }
}

/// A widget's response: clicks count in the input run only (the drawing run sees the same
/// pointer, and mustn't act twice).
fn act(f: &mut Frame, owner: u64, r: Rect) -> Response {
    let r = match REACH.get() {
        Some(c) => {
            let (x0, y0) = (r.x.max(c.x), r.y.max(c.y));
            let (x1, y1) = (r.right().min(c.right()), r.bottom().min(c.bottom()));
            Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
        }
        None => r,
    };
    let mut res = f.interact(owner, r);
    if drawing() {
        res.clicked = false;
        res.context = false;
    }
    res
}

#[cfg(test)]
fn hit(s: &mut State, name: &str, r: Rect) {
    s.strips.hits.insert(name.to_string(), r);
}
#[cfg(not(test))]
fn hit(_: &mut State, _: &str, _: Rect) {}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn text(f: &mut Frame, s: &str, size: f32, weight: u16, color: [f32; 4]) -> Laid {
    f.lay_out(s, &Style::body(size, color).weight(weight), None)
}

/// Text with its left edge at `x`, centred on `cy`.
fn text_at(f: &mut Frame, laid: &Laid, x: f32, cy: f32) {
    put_text(f, laid, x, cy - laid.height / 2.0);
}

/// An icon `size` square, centred in `r`.
fn icon_in(f: &mut Frame, path: &str, r: Rect, size: f32, color: [f32; 4]) {
    icon(
        f,
        path,
        r.x + (r.w - size) / 2.0,
        r.y + (r.h - size) / 2.0,
        size,
        color,
    );
}

/// A flat dark button: `bg`, lighter when hovered, darker while held.
fn pad(f: &mut Frame, name: &str, r: Rect, bg: [f32; 4], radius: f32) -> Response {
    let res = act(f, id(name), r);
    let fill = if res.held {
        mix(bg, [0.0, 0.0, 0.0, bg[3].max(0.5)], 0.2)
    } else if res.hovered {
        if bg[3] == 0.0 {
            alpha(ON_DARK, 0.08)
        } else {
            mix(bg, ON_DARK, 0.12)
        }
    } else {
        bg
    };
    put(f, Quad::rect(r.x, r.y, r.w, r.h, fill).radius(radius));
    res
}

/// A dark icon button.
fn icon_pad(
    f: &mut Frame,
    name: &str,
    r: Rect,
    bg: [f32; 4],
    path: &str,
    size: f32,
    fg: [f32; 4],
) -> Response {
    let res = pad(f, name, r, bg, 9.0);
    icon_in(f, path, r, size, fg);
    res
}

/// The onion skin's two circles in `r`.
fn onion_icon(f: &mut Frame, x: f32, cy: f32, size: f32, fg: [f32; 4]) {
    let y = cy - size / 2.0;
    icon(f, ONION_A, x, y, size, fg);
    icon(f, ONION_B, x, y, size, alpha(fg, fg[3] * 0.45));
}

/// Where three groups go in a row from `x0` to `x1`: the first at the start, the last at the
/// end, the middle one centred in the space between (as the design's flexible spacers).
fn three(x0: f32, x1: f32, gap: f32, a: f32, b: f32, c: f32) -> (f32, f32, f32) {
    let free = (x1 - x0 - a - b - c).max(2.0 * gap);
    (x0, x0 + a + free / 2.0, x1 - c)
}

// ---- menus (dark, opened above what they're for: the strip is at the window's foot) ----

#[derive(Debug)]
enum M {
    Head(String),
    Item(String, String),
    Sep,
}

impl From<crate::shell::scenes_ui::Item> for M {
    fn from(i: crate::shell::scenes_ui::Item) -> M {
        use crate::shell::scenes_ui::Item;
        match i {
            Item::Head(t) => M::Head(t),
            Item::Item(t, h) => M::Item(t, h),
            Item::Sep => M::Sep,
        }
    }
}

fn item(t: &str, hint: &str) -> M {
    M::Item(t.into(), hint.into())
}

fn check(on: bool) -> &'static str {
    if on { "✓" } else { "" }
}

fn menu_height(items: &[M]) -> f32 {
    12.0 + items
        .iter()
        .map(|m| match m {
            M::Head(_) => 26.0,
            M::Item(..) => 32.0,
            M::Sep => 9.0,
        })
        .sum::<f32>()
}

/// Open the menu `name` with its foot just above `y`, its left edge at `x` (kept on the strip).
fn open_above(f: &mut Frame, name: &str, items: &[M], x: f32, y: f32, strip: Rect) {
    let x = x.min(strip.right() - 280.0).max(strip.x);
    f.open(name, x, y - 6.0 - menu_height(items));
}

fn show_menu(f: &mut Frame, name: &str, items: &[M]) -> Option<String> {
    // in the input run: the menu draws itself above everything, and a pick changes the state
    // before the strip is drawn
    if drawing() {
        return None;
    }
    f.menu(name, |m| {
        for it in items {
            match it {
                M::Head(t) => m.head(t),
                M::Item(t, h) => {
                    m.item(t, h);
                }
                M::Sep => m.separator(),
            }
        }
    })
}

/// A button that opens a menu above it (a second press while it's open closes it).
fn menu_button(
    f: &mut Frame,
    s: &mut State,
    menu: &str,
    res: Response,
    items: &[M],
    r: Rect,
    strip: Rect,
) {
    if res.held && f.pointer().pressed {
        s.strips.pressed_open = f.is_open(menu);
    }
    if res.clicked && !s.strips.pressed_open {
        open_above(f, menu, items, r.x, r.y, strip);
    }
}

/// The timeline's layer menu's items for the active layer (the command palette's).
pub(crate) fn layer_menu_items(s: &State) -> Vec<String> {
    layer_options(s, s.active_layer)
        .into_iter()
        .filter_map(|m| match m {
            M::Item(t, _) => Some(t),
            _ => None,
        })
        .collect()
}

const RENAME_LAYER: &str = "Rename layer…";

/// A dragged layer row let go at row boundary `k` (among the rows shown): it goes there, as
/// the Layers panel's drag does (joining the group of the layer it's dropped by).
fn drop_layer(s: &mut State, from: usize, k: usize, shown: &[usize]) {
    use crate::shell::engine::frames::ops;
    let n = s.layers.len();
    // (the boundary among the rows shown, as a place among every layer)
    let slot = shown
        .get(k)
        .copied()
        .unwrap_or_else(|| shown.last().map_or(0, |&l| l + 1));
    let at = if slot > from { slot - 1 } else { slot };
    let Some(id) = s.sheet.tracks.get(from).map(|t| t.layer) else {
        return;
    };
    let by = s
        .layers
        .get(slot)
        .or_else(|| s.layers.get(slot.wrapping_sub(1)));
    let group = by.map_or(0, |l| l.group);
    if at != from || group != s.layers[from].group {
        s.actions.push(Action::Other(format!(
            "{}{} {} {}",
            ops::MOVE_LAYER_TO,
            id,
            n - 1 - at,
            group
        )));
        // (solo follows the layer it was on)
        if let Some((l, _)) = &mut s.strips.solo
            && *l == from
        {
            *l = at;
        }
    }
}

/// Solo on layer `li`: only it shows (every eye kept, to come back); again on it, the eyes
/// as they were. Solo on another layer moves to it.
fn toggle_solo(s: &mut State, li: usize) {
    match s.strips.solo.take() {
        Some((l, was)) if l == li => {
            for (layer, v) in s.layers.iter_mut().zip(was) {
                layer.visible = v;
            }
        }
        before => {
            let was = before
                .map(|(_, w)| w)
                .unwrap_or_else(|| s.layers.iter().map(|l| l.visible).collect());
            for (i, layer) in s.layers.iter_mut().enumerate() {
                layer.visible = i == li;
            }
            s.strips.solo = Some((li, was));
        }
    }
}

/// Renaming layer `li` in the timeline: its name becomes a field there.
fn start_rename_here(s: &mut State, li: usize) {
    if let Some(id) = s.sheet.tracks.get(li).map(|t| t.layer) {
        crate::shell::panel::start_rename(s, crate::shell::panel::Renaming::Layer(id));
        s.strips.rename_here = true;
    }
}

fn layer_options(s: &State, layer: usize) -> Vec<M> {
    let Some(l) = s.layers.get(layer) else {
        return vec![];
    };
    vec![
        M::Head(l.name.clone()),
        item(RENAME_LAYER, "F2"),
        item(
            if l.locked {
                "Unlock layer"
            } else {
                "Lock layer"
            },
            "",
        ),
        M::Sep,
        item("Cel layer: a drawing per exposure", check(l.kind == 'C')),
        item("Static: one drawing all cut long", check(l.kind == 'S')),
        M::Sep,
        item("All on ones", ""),
        item("All on twos", ""),
        item("All on threes", ""),
        M::Sep,
        item(crate::shell::engine::coach::RUN, ""),
        item(crate::shell::engine::bones::OPEN, ""),
        item(crate::shell::engine::perform::OPEN, ""),
    ]
}

pub(crate) fn layer_option_picked(s: &mut State, layer: usize, picked: &str) {
    let Some(l) = s.layers.get_mut(layer) else {
        return;
    };
    match picked {
        RENAME_LAYER => start_rename_here(s, layer),
        "Lock layer" => l.locked = true,
        "Unlock layer" => l.locked = false,
        "Cel layer: a drawing per exposure" => l.kind = 'C',
        "Static: one drawing all cut long" => l.kind = 'S',
        other => {
            // (about this layer: it becomes the active one first)
            s.active_layer = layer;
            s.actions.push(Action::Other(other.to_string()));
        }
    }
}

/// The onion skin's button: a press opens its pop-up (a second press puts it away).
fn onion_button(f: &mut Frame, s: &mut State, res: Response, r: Rect) {
    if res.held && f.pointer().pressed {
        s.strips.pressed_open = f.is_open(ONION_POP);
    }
    if (res.clicked && !s.strips.pressed_open) || res.context {
        s.strips.onion_pop = Some(r);
        f.open(ONION_POP, r.x, r.y);
    }
}

const ONION_POP: &str = "strips/onion-pop";

/// The onion skin's settings, in a little pop-up above its button: on or off, how many
/// drawings before and after, how strong, every layer, keys only, their colours, shift &
/// trace. (Drawn in the strip's drawing run only, so each press acts once.)
fn onion_popup(f: &mut Frame, s: &mut State) {
    let win = f.window();
    if !drawing() {
        return;
    }
    if !f.is_open(ONION_POP) {
        s.strips.onion_pop = None;
        return;
    }
    let Some(b) = s.strips.onion_pop else {
        return;
    };
    const CONTENT: &str = "strips/onion-pop/content";
    let w = 300.0f32;
    let h = (f.value(CONTENT, 460.0) + 32.0).min(win.h - 16.0);
    let x = b.x.min(win.right() - w - 8.0).max(win.x + 8.0);
    let y = (b.y - 8.0 - h).max(win.y + 8.0);
    let now = painting_hex(s);
    f.popup_at(ONION_POP, Rect::new(x, y, w, h), 22.0, 16.0, 1.0, |f| {
        let t = f.theme();
        let top = f.alloc(0.0, 0.0).y;
        let iw = w - 32.0;
        let label = |f: &mut Frame, text: &str, value: &str| {
            let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
            let vl = f.lay_out(
                value,
                &Style::body(13.0, alpha(t.ink, 0.55)).weight(600),
                None,
            );
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            f.put_text(&vl, r.right() - vl.width, r.y);
        };
        f.heading("Onion skin");
        let mut on = s.onion;
        let text = if on { "On (O)" } else { "Off (O)" };
        if f.toggle("strips/onion-pop/on", text, &mut on).changed {
            s.onion = on;
        }
        // (drawing together: the others' drawings before and after, not only one's own)
        if s.together.live() {
            let mut all = s.together.everyones;
            if f.toggle("strips/onion-pop/everyone", ONION_EVERYONE, &mut all)
                .changed
            {
                s.together.everyones = all;
                s.onion |= all;
            }
        }
        let o = &mut s.settings.onion;
        label(f, "Drawings before", &o.before.to_string());
        let mut v = o.before as f32;
        if f.slider("strips/onion-pop/before", &mut v, 0.0, 5.0, iw)
            .changed
        {
            o.before = v.round() as u32;
            s.onion = true;
        }
        let o = &mut s.settings.onion;
        label(f, "Drawings after", &o.after.to_string());
        let mut v = o.after as f32;
        if f.slider("strips/onion-pop/after", &mut v, 0.0, 5.0, iw)
            .changed
        {
            o.after = v.round() as u32;
            s.onion = true;
        }
        let o = &mut s.settings.onion;
        label(f, "Strength", &format!("{}%", (o.opacity * 100.0).round()));
        let mut v = o.opacity;
        if f.slider("strips/onion-pop/opacity", &mut v, 0.05, 1.0, iw)
            .changed
        {
            o.opacity = (v * 20.0).round() / 20.0;
            s.onion = true;
        }
        let o = &mut s.settings.onion;
        let mut all = o.all_layers();
        if f.toggle("strips/onion-pop/layers", ONION_EVERY_LAYER, &mut all)
            .changed
        {
            o.layers = if all { "all" } else { "active" }.into();
        }
        let mut keys = o.keys_only;
        if f.toggle("strips/onion-pop/keys", ONION_KEYS_ONLY, &mut keys)
            .changed
        {
            o.keys_only = keys;
        }
        // their colours: a few, the one being painted with among them
        let presets = ["#e0453a", "#22a05a", "#3d6bff", "#8b5cf6", "#16161a"];
        let mut opts: Vec<String> = presets.iter().map(|c| c.to_string()).collect();
        for c in [
            &now,
            &s.settings.onion.before_colour,
            &s.settings.onion.after_colour,
        ] {
            if !opts.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                opts.push(c.clone());
            }
        }
        for (k, name) in [(0, "Before"), (1, "After")] {
            label(f, &format!("{name} colour"), "");
            let r = f.alloc(0.0, 30.0);
            let o = &mut s.settings.onion;
            let c = if k == 0 {
                &mut o.before_colour
            } else {
                &mut o.after_colour
            };
            let mut v = c.clone();
            if crate::shell::kit::colour_chips(
                f,
                &format!("strips/onion-pop/colour/{k}"),
                r,
                &mut v,
                &opts,
            ) {
                *c = v;
                s.onion = true;
            }
        }
        let mut sh = s.shift.open;
        if f.toggle("strips/onion-pop/shift", "Shift & trace", &mut sh)
            .changed
        {
            s.shift.open = sh;
            s.onion |= sh;
        }
        let used = (f.alloc(0.0, 0.0).y - top).max(60.0);
        if (f.value(CONTENT, used) - used).abs() > 0.5 {
            // (its height follows in the next frame, without waiting for input)
            f.again_at(std::time::Instant::now());
        }
        f.set_value(CONTENT, used);
    });
}

/// The colour being painted with, as the settings keep a colour ("#rrggbb").
fn painting_hex(s: &State) -> String {
    crate::shell::panel::hex_name(s.colour).to_lowercase()
}

/// A layer's cels from the exposure sheet: (first frame, hold, mark, drawing) each.
fn spans(s: &State, layer: usize) -> Vec<(u32, u32, Mark, u32)> {
    // a static layer: its drawing all cut long
    if let Some(t) = s.sheet.tracks.get(layer).filter(|t| t.kind == 'S') {
        let d = t.static_drawing();
        let mark = t
            .cels
            .iter()
            .find(|c| c.drawing == d)
            .map_or(Mark::None, |c| c.mark);
        return vec![(0, s.frames.max(1), mark, d)];
    }
    s.sheet
        .tracks
        .get(layer)
        .map(|t| {
            t.spans()
                .into_iter()
                .map(|(a, c)| (a, c.hold, c.mark, c.drawing))
                .collect()
        })
        .unwrap_or_default()
}

/// A drawing's number on its layer (1, 2…, as the timeline labels its cels).
fn drawing_number(s: &State, layer: usize, drawing: u32) -> Option<usize> {
    let t = s.sheet.tracks.get(layer)?;
    t.drawings()
        .iter()
        .position(|d| *d == drawing)
        .map(|i| i + 1)
}

/// A drawing's small picture in `r` (on white), kept in the atlas by drawing.
fn thumb(f: &mut Frame, t: Option<&Thumb>, d: u32, r: Rect, radius: f32) {
    put(f, Quad::rect(r.x, r.y, r.w, r.h, WHITE).radius(radius));
    let Some(t) = t else {
        return;
    };
    let k = (r.w / t.w as f32).min(r.h / t.h as f32);
    let (w, h) = (k * t.w as f32, k * t.h as f32);
    let at = Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
    // (in the drawing run only, as every quad here)
    if drawing() {
        f.picture(&format!("strips/thumb/{d}"), t.w, t.h, &t.px, at);
    }
}

// ---- Animate: the timeline ----

const TRIGGER_H: f32 = 34.0;

fn tray_trigger_w(f: &mut Frame, t: &Tray, cur: &TrayOption) -> (f32, Option<Laid>) {
    let fg = if t.accent { WHITE } else { ON_DARK };
    let tag = (!cur.tag.is_empty()).then(|| text(f, &cur.tag, 11.0, 700, fg));
    let w = 8.0 + 18.0 + tag.as_ref().map_or(0.0, |l| 3.0 + l.width) + 3.0 + 12.0 + 6.0;
    (w, tag)
}

fn tray_option_w(f: &mut Frame, o: &TrayOption, fg: [f32; 4]) -> (f32, Option<Laid>) {
    let tag = (!o.tag.is_empty()).then(|| text(f, &o.tag, 11.0, 700, fg));
    let w = (6.0 + 18.0 + tag.as_ref().map_or(0.0, |l| 2.0 + l.width) + 6.0).max(34.0);
    (w, tag)
}

/// How long a tray takes to open or fold back.
const TRAY_SECS: f32 = 0.18;

/// How far tray `i` is open, eased in and out (0 to 1).
fn tray_open(s: &State, i: usize) -> f32 {
    let p = s
        .strips
        .tray_p
        .get(i)
        .copied()
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

/// A tray's width: its trigger, and its options as far as it's open (2 px around).
fn tray_w(f: &mut Frame, s: &State, t: &Tray, i: usize) -> f32 {
    let cur = &t.options[t.current];
    let (w, _) = tray_trigger_w(f, t, cur);
    let p = tray_open(s, i);
    let mut more = 0.0;
    if p > 0.0 {
        more += 4.0;
        for (k, o) in t.options.iter().enumerate() {
            more += tray_option_w(f, o, ON_DARK).0 + if k > 0 { 2.0 } else { 0.0 };
        }
    }
    w + more * p + 4.0
}

/// One tray at `x`: its trigger (the current option's icon and ›), and, when open, every
/// option beside it. Picking one does it, makes it the tray's icon and folds the tray back.
/// A right-click on the Scene or Cut tray's trigger or one of its scenes or cuts opens that
/// one's menu.
fn tray(f: &mut Frame, s: &mut State, t: &Tray, i: usize, x: f32, cy: f32, strip: Rect) {
    let open = s.strips.open_tray == Some(i);
    let p = tray_open(s, i);
    let w = tray_w(f, s, t, i);
    let wrap = Rect::new(x, cy - TRIGGER_H / 2.0 - 2.0, w, TRIGGER_H + 4.0);
    if p > 0.0 {
        put(
            f,
            Quad::rect(wrap.x, wrap.y, wrap.w, wrap.h, TRAY_OPEN).radius(12.0),
        );
    }
    let cur = &t.options[t.current];
    let (tw, tag) = tray_trigger_w(f, t, cur);
    let tr = Rect::new(x + 2.0, cy - TRIGGER_H / 2.0, tw, TRIGGER_H);
    let (bg, fg) = match (t.accent, open) {
        (true, _) => (CORAL, WHITE),
        (false, true) => (RAISED_OPEN, ON_DARK),
        (false, false) => (RAISED, ON_DARK),
    };
    let name = format!("strips/tray/{}", t.name);
    hit(s, &name, tr);
    let res = pad(f, &name, tr, bg, 10.0);
    let mut ix = tr.x + 8.0;
    icon(f, cur.icon, ix, cy - 9.0, 18.0, fg);
    ix += 18.0 + 3.0;
    if let Some(l) = &tag {
        text_at(f, l, ix, cy);
        ix += l.width + 3.0;
    }
    let chevron = if open { CHEVRON_LEFT } else { CHEVRON_RIGHT };
    icon(f, chevron, ix, cy - 6.0, 12.0, alpha(fg, 0.75));
    if res.hovered {
        let label = format!(
            "{}: {}{}",
            t.name,
            cur.label,
            if open { ". Collapse" } else { ". Show more" }
        );
        tooltip(f, id(&name), &label, tr);
    }
    if res.clicked {
        s.strips.open_tray = if open { None } else { Some(i) };
    }
    let where_menu = |s: &mut State, f: &mut Frame, k: usize, r: Rect| {
        let (sc, ct) = (s.cuts.scene, s.cuts.cut);
        let about = if i == 0 { (k, 0, true) } else { (sc, k, false) };
        if i <= 1
            && k < if i == 0 {
                s.cuts.scenes.len()
            } else {
                s.cuts.scenes[sc].cuts.len()
            }
        {
            s.strips.menu_cut = about;
            let _ = ct;
            let items = crate::shell::scenes_ui::menu_items(s, about);
            let items: Vec<M> = items.into_iter().map(M::from).collect();
            open_above(f, crate::shell::scenes_ui::MENU, &items, r.x, r.y, strip);
        }
    };
    if res.context {
        where_menu(s, f, t.current, tr);
    }
    // (folded: nothing; opening or folding back: the options the tray has reached, fading)
    if p <= 0.0 {
        return;
    }
    let mut ox = tr.right() + 4.0;
    for (k, o) in t.options.iter().enumerate() {
        let on = k == t.current;
        let (ow, _) = tray_option_w(f, o, ON_DARK);
        let r = Rect::new(ox, cy - TRIGGER_H / 2.0, ow, TRIGGER_H);
        if r.right() > wrap.right() - 1.0 {
            break;
        }
        let fade = |c: [f32; 4]| alpha(c, c[3] * p);
        let fg = fade(if on { INK } else { ON_DARK });
        let (_, tag) = tray_option_w(f, o, fg);
        if !open {
            // folding back: only shown
            if on {
                put(f, Quad::rect(r.x, r.y, r.w, r.h, fade(ON_DARK)).radius(9.0));
            }
            let content = 18.0 + tag.as_ref().map_or(0.0, |l| 2.0 + l.width);
            let cx = r.x + (r.w - content) / 2.0;
            icon(f, o.icon, cx, cy - 9.0, 18.0, fg);
            if let Some(l) = &tag {
                text_at(f, l, cx + 20.0, cy);
            }
            ox += ow + 2.0;
            continue;
        }
        let oname = format!("strips/tray/{}/{}", t.name, o.label);
        hit(s, &oname, r);
        let res = pad(
            f,
            &oname,
            r,
            if on {
                fade(ON_DARK)
            } else {
                alpha(ON_DARK, 0.0)
            },
            9.0,
        );
        let content = 18.0 + tag.as_ref().map_or(0.0, |l| 2.0 + l.width);
        let mut cx = r.x + (r.w - content) / 2.0;
        icon(f, o.icon, cx, cy - 9.0, 18.0, fg);
        cx += 20.0;
        if let Some(l) = &tag {
            text_at(f, l, cx, cy);
        }
        if res.hovered {
            tooltip(f, id(&oname), &o.label, r);
        }
        if res.context {
            where_menu(s, f, k, r);
        }
        if res.clicked {
            if i > 1 {
                s.strips.picked[i] = k;
            }
            s.strips.open_tray = None;
            s.actions.push(match &o.action {
                Some(a) => a.clone(),
                None => Action::Other(o.label.clone()),
            });
        }
        ox += ow + 2.0;
    }
}

fn timeline(f: &mut Frame, r: Rect, s: &mut State) {
    let (x0, x1) = (r.x + 12.0, r.right() - 12.0);
    // the "where you are and drawing" row: two trays on the left, four on the right
    let cy = r.y + 8.0 + 19.0;
    let mut x = x0;
    let all = trays(s);
    // each tray sliding open or folding back
    for (i, t) in all.iter().enumerate().take(s.strips.tray_p.len()) {
        let to = if s.strips.open_tray == Some(i) {
            1.0
        } else {
            0.0
        };
        let secs = s.strips.tray_secs;
        s.strips.tray_p[i] = f.eased(&format!("strips/tray/{}/open", t.name), to, secs);
    }
    for (i, t) in all.iter().enumerate().filter(|(_, t)| !t.right) {
        let w = tray_w(f, s, t, i);
        tray(f, s, t, i, x, cy, r);
        x += w + 6.0;
    }
    let right: Vec<usize> = (0..all.len()).filter(|i| all[*i].right).collect();
    let widths: Vec<f32> = right.iter().map(|i| tray_w(f, s, &all[*i], *i)).collect();
    let mut x = x1 - widths.iter().sum::<f32>() - 6.0 * (right.len() as f32 - 1.0);
    // + New: a new drawing in one click, as the Draw strip's (mid-animation, no keys
    // needed); the trays after it
    let new_l = text(f, "New", 13.0, 600, WHITE);
    let new_w = 12.0 + 16.0 + 6.0 + new_l.width + 12.0;
    let new = Rect::new(x - 6.0 - new_w, cy - TRIGGER_H / 2.0, new_w, TRIGGER_H);
    hit(s, "strips/new-drawing", new);
    let res = pad(f, "strips/new-drawing", new, CORAL, 10.0);
    icon(f, PLUS, new.x + 12.0, cy - 8.0, 16.0, WHITE);
    text_at(f, &new_l, new.x + 12.0 + 16.0 + 6.0, cy);
    if res.clicked {
        s.actions.push(Action::NewDrawing);
    }
    if res.hovered {
        tooltip(
            f,
            id("strips/new-drawing"),
            "A new drawing on this frame",
            new,
        );
    }
    for (i, w) in right.into_iter().zip(widths) {
        tray(f, s, &all[i], i, x, cy, r);
        x += w + 6.0;
    }
    // a scene's or cut's menu (a right-click on its tray)
    let items: Vec<M> = crate::shell::scenes_ui::menu_items(s, s.strips.menu_cut)
        .into_iter()
        .map(M::from)
        .collect();
    if let Some(p) = show_menu(f, crate::shell::scenes_ui::MENU, &items) {
        crate::shell::scenes_ui::menu_picked(s, s.strips.menu_cut, &p);
    }

    // the grid
    let bar_h = 30.0;
    let grid = Rect::new(x0, r.y + 54.0, x1 - x0, r.h - 54.0 - 8.0 - bar_h - 8.0);
    grid_area(f, grid, r, s);

    // the "playback and view" bar
    playback_bar(
        f,
        Rect::new(x0, r.bottom() - 8.0 - bar_h, x1 - x0, bar_h),
        r,
        s,
    );
}

const NAMES_W: f32 = 170.0;
/// Solo: a target (only this one shows).
const SOLO: &str = "M12 3a9 9 0 1 0 0.01 0Z M12 8a4 4 0 1 0 0.01 0Z M12 11.5a0.5 0.5 0 1 0 0.01 0Z";
/// Two clicks this close together are a double-click (ms).
const DOUBLE_CLICK_MS: u128 = 400;
const EYE: &str = "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z M12 9a3 3 0 1 0 0.01 0Z";
const EYE_OFF: &str = "M3 3l18 18 M10.6 5.1A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-3.2 4.1 M6.6 6.6A17 17 0 0 0 2 12s3.5 7 10 7a9.7 9.7 0 0 0 4.4-1";
const RULER_H: f32 = 24.0;
/// The row under the ruler with everyone's names, while drawing together.
const PEOPLE_H: f32 = 24.0;

fn grid_area(f: &mut Frame, g: Rect, strip: Rect, s: &mut State) {
    put(f, Quad::rect(g.x, g.y, g.w, g.h, GRID).radius(12.0));
    // (filtered by a colour label: only its rows, S23-T31)
    let shown_rows = crate::shell::engine::labels::shown_rows(s);
    let rows = shown_rows.len() + s.sound.clips.len().max(1);
    // (drawing with others: a row for where everyone is, between the ruler and the layers)
    let head = RULER_H
        + if s.together.people.is_empty() {
            0.0
        } else {
            PEOPLE_H
        };
    let rh = ((g.h - head) / rows as f32).clamp(20.0, 31.0);
    // (more rows than the room shows: the names' column scrolls them, and they're clipped
    // to the grid; nothing runs past it into the bar under it)
    let body = Rect::new(g.x, g.y + head, g.w, (g.h - head).max(0.0));
    let max_y = (rows as f32 * rh + 2.0 - body.h).max(0.0);
    let mut oy = f.value("strips/rows/scroll", 0.0);
    {
        let p = f.pointer();
        let names = Rect::new(g.x, body.y, NAMES_W, body.h);
        if !drawing()
            && max_y > 0.0
            && p.scroll != 0.0
            && p.inside
            && names.contains(p.x, p.y)
            && !f.is_open_any()
        {
            oy += p.scroll;
        }
    }
    oy = oy.clamp(0.0, max_y);
    f.set_value("strips/rows/scroll", oy);
    let cw = s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
    let fx = g.x + NAMES_W;
    let fw = g.w - NAMES_W;
    // as many frames as fill the width, and some after the cut's end
    let columns = (s.frames + 8).max((fw / cw).ceil() as u32 + 1);
    let max_scroll = (columns as f32 * cw - fw).max(0.0);
    let p = f.pointer();
    let frames_area = Rect::new(fx, g.y, fw, g.h);
    if !drawing()
        && p.scroll != 0.0
        && p.inside
        && frames_area.contains(p.x, p.y)
        && !f.is_open_any()
    {
        s.strips.scroll_x += p.scroll;
    }
    s.strips.scroll_x = s.strips.scroll_x.clamp(0.0, max_scroll);
    let left = fx - s.strips.scroll_x;
    let clip = [fx, g.y, g.right(), g.bottom()];
    let first = (s.strips.scroll_x / cw).floor() as u32;
    let last = (((s.strips.scroll_x + fw) / cw).ceil() as u32).min(columns);

    // the ruler: a click goes to that frame
    let ruler = Rect::new(fx, g.y, fw, RULER_H);
    hit(s, "strips/ruler", ruler);
    let res = act(f, id("strips/ruler"), ruler);
    let under = ((p.x - left) / cw).floor().max(0.0) as u32;
    // the transitions into the next cut and from the one before, on the ruler's foot
    // (S23-T13): how many frames each takes of this cut; the outgoing one's start dragged
    let trans = transitions_here(s);
    let tr_handle = trans.out.filter(|t| t.drag).map(|t| {
        let n = s.strips.trans_drag.map_or(t.len, |(x0, n0)| {
            (n0 as i64 + (2.0 * (x0 - p.x) / cw).round() as i64)
                .clamp(2, frames::cuts::TRANSITION_MOST as i64) as u32
        });
        // (never past the cut's start: a long one on a short cut stays in reach)
        (n, left + (s.frames as f32 - (n / 2) as f32).max(0.5) * cw)
    });
    let tr_hit = tr_handle.map(|(_, x)| Rect::new(x - 6.0, g.y + RULER_H - 12.0, 12.0, 12.0));
    // (a press on the in or out handle is theirs, not a scrub)
    let on_onion = s.strips.onion_drag.is_some()
        || p.y >= g.y + RULER_H - 14.0
            && onion_ends(s, left, cw)
                .is_some_and(|(a, b)| (p.x - a).abs() <= 6.0 || (p.x - b).abs() <= 6.0);
    let on_handle = on_onion
        || s.strips.trans_drag.is_some()
        || tr_hit.is_some_and(|r| r.contains(p.x, p.y))
        || s.frames >= 2 && (s.sheet.loop_range.is_some() || p.y < g.y + HANDLE_FLAG) && {
            let (a, b) = s.sheet.loop_range.unwrap_or((0, s.frames - 1));
            [a, b + 1]
                .iter()
                .any(|&at| (p.x - (left + at as f32 * cw)).abs() <= 6.0)
        };
    if res.held && p.pressed && !on_handle && s.strips.range_drag.is_none() {
        s.strips.scrubbing = true;
    }
    if s.strips.scrubbing {
        // dragging along the frame numbers: the frame under the pointer, as it changes
        let to = under.min(s.frames.saturating_sub(1));
        if to != s.frame {
            go_to(s, to);
        }
        if !p.down {
            s.strips.scrubbing = false;
        }
    } else if res.clicked && !on_handle {
        go_to(s, under.min(s.frames.saturating_sub(1)));
    }
    if res.context {
        s.strips.menu_frame = under.min(s.frames.saturating_sub(1));
        let items = ruler_menu(s, s.strips.menu_frame);
        open_above(f, "strips/ruler-menu", &items, p.x, p.y, strip);
    }
    if let Some((a, b)) = s.sheet.loop_range {
        let x = left + a as f32 * cw;
        put(
            f,
            Quad::rect(x, g.y + RULER_H - 4.0, (b + 1 - a) as f32 * cw, 4.0, SUN).clip(clip),
        );
    }
    in_out(f, s, g, left, cw, clip);
    onion_range(f, s, g, left, cw, clip);
    // the frames pinned to the light table: blue, at the ruler's foot
    for &fr in frames::light_table(s) {
        let x = left + fr as f32 * cw;
        put(
            f,
            Quad::rect(
                x + 2.0,
                g.y + RULER_H - 7.0,
                (cw - 4.0).max(2.0),
                4.0,
                hex(0x3D6BFF),
            )
            .radius(2.0)
            .clip(clip),
        );
    }
    // the game sprite's tags (S19-T15): a band under their frames, named where it fits
    for (k, tag) in s.sprite.tags.iter().enumerate() {
        let c = [hex(0x7A5CFF), hex(0x1FA37A), hex(0xE08A00), hex(0x3D6BFF)][k % 4];
        let x = left + tag.from as f32 * cw;
        let w = (tag.to.saturating_sub(tag.from) + 1) as f32 * cw;
        put(
            f,
            Quad::rect(x + 1.0, g.y + RULER_H - 12.0, (w - 2.0).max(2.0), 3.0, c)
                .radius(1.5)
                .clip(clip),
        );
        let l = text(f, &ellipsize(&tag.name, 16), 9.0, 700, c);
        if l.width + 6.0 <= w && x + 3.0 >= fx {
            text_at(f, &l, x + 3.0, g.y + RULER_H - 17.0);
        }
    }
    // the sync markers on this cut's frames (and their labels)
    // (a found beat: as tall as it's strong, from the ruler's foot)
    let strengths = frames::cut_marker_strengths(s);
    for (k, (fr, label)) in frames::cut_markers(s).into_iter().enumerate() {
        let x = left + fr as f32 * cw;
        let full = RULER_H - 4.0;
        let (mh, a) = match strengths.get(k).copied().flatten() {
            Some(v) => (
                full * (0.35 + 0.65 * v.clamp(0.0, 1.0)),
                0.55 + 0.45 * v.clamp(0.0, 1.0),
            ),
            None => (full, 1.0),
        };
        put(
            f,
            Quad::rect(x, g.y + 2.0 + full - mh, 2.0, mh, alpha(CORAL, a))
                .radius(1.0)
                .clip(clip),
        );
        if !label.is_empty() {
            let l = text(f, &ellipsize(&label, 18), 9.0, 600, CORAL);
            text_at(f, &l, x + 4.0, g.y + 7.0);
        }
    }
    transition_bands(f, s, &trans, tr_handle, tr_hit, (left, cw, g.y), clip);
    for k in first..last {
        let fnum = k + 1;
        let cx = left + k as f32 * cw;
        let current = k == s.frame;
        if current {
            put(f, Quad::rect(cx, g.y, cw, RULER_H, CORAL).clip(clip));
        }
        if fnum == 1 || fnum % 5 == 0 || current {
            let l = text(
                f,
                &fnum.to_string(),
                10.0,
                600,
                if current { INK } else { RULER },
            );
            let tx = cx + 3.0;
            if tx >= fx && tx + l.width <= g.right() - 2.0 {
                put_text(f, &l, tx, g.y + 6.0);
            }
        }
    }

    // above the names: the heading and New layer
    let hl = text(f, "LAYERS", 10.0, 700, RULER);
    text_at(f, &hl, g.x + 10.0, g.y + RULER_H / 2.0);
    let nb = Rect::new(g.x + NAMES_W - 6.0 - 22.0, g.y + 1.0, 22.0, 22.0);
    hit(s, "strips/new-layer", nb);
    let res = act(f, id("strips/new-layer"), nb);
    put(f, Quad::rect(nb.x, nb.y, nb.w, nb.h, RAISED).radius(6.0));
    f.icon(PLUS, nb.x + 4.0, nb.y + 4.0, 14.0, ON_DARK);
    if res.clicked {
        s.actions.push(Action::NewLayer);
    }

    // a box drawn over the grid's empty space (a press where no cel is, then a drag): the
    // frames it covers, on every layer it covers, are picked (12-21)
    let bg = Rect::new(fx, body.y, fw, body.h);
    hit(s, "strips/grid", bg);
    let bres = act(f, id("strips/grid"), bg);
    let at_pointer = |p: &krayumi_ui::ui::Pointer| ((p.x - left) / cw, (p.y - body.y + oy) / rh);
    if bres.held && p.pressed && s.strips.cel_drag.is_none() && s.strips.box_from.is_none() {
        s.strips.box_from = Some(at_pointer(&p));
    }
    if let Some((f0, r0)) = s.strips.box_from {
        let (f1, r1) = at_pointer(&p);
        let (fa, fb) = (f0.min(f1).max(0.0), f0.max(f1).max(0.0));
        let (ra, rb) = (r0.min(r1).max(0.0), r0.max(r1).max(0.0));
        let moved = (f1 - f0).abs() * cw > 4.0 || (r1 - r0).abs() * rh > 4.0;
        if moved {
            // the box, as it's drawn
            let (x0, x1) = (left + fa * cw, left + fb * cw);
            let (y0, y1) = (body.y + ra * rh - oy, body.y + rb * rh - oy);
            put(
                f,
                Quad::rect(
                    x0,
                    y0,
                    (x1 - x0).max(1.0),
                    (y1 - y0).max(1.0),
                    alpha(PICK, 0.12),
                )
                .border(1.5, alpha(PICK, 0.9))
                .clip([fx, body.y, g.right(), body.bottom()]),
            );
        }
        if !p.down {
            s.strips.box_from = None;
            if !DRAW.get() {
                if moved {
                    let (from, to) = (fa.floor() as u32, fb.floor() as u32);
                    let last_row = shown_rows.len().saturating_sub(1);
                    let rows: Vec<usize> = (ra.floor() as usize
                        ..=(rb.floor() as usize).min(last_row))
                        .filter_map(|k| shown_rows.get(k).copied())
                        .collect();
                    let r = frames::FrameRange {
                        from,
                        to: to.min(s.frames.saturating_sub(1)).max(from),
                    };
                    s.strips.boxed = rows.iter().map(|&li| (li, r)).collect();
                    s.strips.range = s.strips.boxed.first().copied();
                    if let Some(&(li, _)) = s.strips.boxed.first() {
                        s.active_layer = li;
                    }
                    s.strips.picks = None;
                } else {
                    // (a click on the empty grid: nothing picked any more)
                    s.strips.boxed.clear();
                    s.strips.range = None;
                }
            }
        }
    }

    // a row being dragged (a press on a name, then a move): where it would go, between rows
    let dragging_row = s.strips.layer_drag.is_some_and(|d| d.2);
    if let Some((from, y0, moving)) = s.strips.layer_drag {
        let moving = moving || (p.y - y0).abs() > 4.0;
        let k = ((p.y - body.y + oy) / rh)
            .round()
            .clamp(0.0, shown_rows.len() as f32) as usize;
        s.strips.layer_drag = Some((from, y0, moving));
        s.strips.layer_slot = moving.then_some(k);
        if !p.down {
            s.strips.layer_drag = None;
            s.strips.layer_slot = None;
            if moving && !DRAW.get() {
                drop_layer(s, from, k, &shown_rows);
            }
        }
    }

    // the rows: a layer each, then the sound (moved up by the scroll; clipped to the grid)
    let rows_from = f.here();
    REACH.set(Some(body));
    let all_layers = s.layers.clone();
    for (row, &li) in shown_rows.iter().enumerate() {
        let layer = &all_layers[li];
        let y = body.y + row as f32 * rh - oy;
        put(f, Quad::rect(g.x, y, g.w, 1.0, GRID_LINE));
        let name_r = Rect::new(g.x, y + 1.0, NAMES_W, rh - 1.0);
        if li == s.active_layer {
            let q = Quad::rect(name_r.x, name_r.y, name_r.w, name_r.h, ACTIVE_ROW);
            // the grid's rounded corner, bottom-left, isn't the row's business: clip square
            put(f, q.clip([g.x, g.y, g.right(), g.bottom()]));
        }
        // the row being dragged: lit, the whole row
        if s.strips
            .layer_drag
            .is_some_and(|(l, _, moving)| moving && l == li)
        {
            put(
                f,
                Quad::rect(g.x, name_r.y, g.w, name_r.h, alpha(CORAL, 0.18))
                    .border(1.5, alpha(CORAL, 0.9))
                    .clip([g.x, g.y, g.right(), g.bottom()]),
            );
        }
        // its colour label: a stripe down the row's left edge (S23-T31)
        if let Some(c) =
            crate::shell::engine::labels::colour(crate::shell::engine::labels::label_of(s, li))
        {
            put(
                f,
                Quad::rect(g.x + 1.0, name_r.y + 2.0, 4.0, name_r.h - 4.0, c)
                    .radius(2.0)
                    .clip([g.x, g.y, g.right(), g.bottom()]),
            );
        }
        let ny = name_r.y + name_r.h / 2.0;
        let badge = Rect::new(g.x + NAMES_W - 8.0 - 20.0, ny - 10.0, 20.0, 20.0);
        // the row (a click picks the layer), then the eye on it (a press there is the eye's)
        let lname = format!("strips/layer/{li}");
        hit(s, &lname, name_r);
        let res = act(f, id(&lname), name_r);
        if res.clicked && !dragging_row {
            s.active_layer = li;
            // (a second click on the name soon after: it's renamed here; counted once, in the
            // input's pass)
            if !DRAW.get() {
                let now = std::time::Instant::now();
                let again = s.strips.last_name_click.is_some_and(|(l, t)| {
                    l == li && now.duration_since(t).as_millis() < DOUBLE_CLICK_MS
                });
                s.strips.last_name_click = if again { None } else { Some((li, now)) };
                if again {
                    start_rename_here(s, li);
                }
            }
        }
        if res.context {
            s.strips.menu_layer = li;
            let items = layer_options(s, li);
            open_above(f, "strips/layer-options", &items, p.x, p.y, strip);
        }
        // the eye: hide or show the layer
        let eye = Rect::new(g.x + 6.0, ny - 12.0, 24.0, 24.0);
        let ename = format!("strips/eye/{li}");
        hit(s, &ename, eye);
        let er = act(f, id(&ename), eye);
        if er.hovered {
            put(
                f,
                Quad::rect(eye.x, eye.y, eye.w, eye.h, RAISED).radius(6.0),
            );
        }
        f.icon(
            if layer.visible { EYE } else { EYE_OFF },
            eye.x + 4.0,
            eye.y + 4.0,
            16.0,
            if layer.visible { ON_DARK } else { RULER },
        );
        if er.clicked {
            s.layers[li].visible = !s.layers[li].visible;
            // (an eye changed by hand: solo is over, the eyes stay as they are now)
            s.strips.solo = None;
        }
        // solo: this layer alone (a click again puts every eye back as it was)
        let solo = Rect::new(eye.right() + 2.0, ny - 12.0, 24.0, 24.0);
        let sname = format!("strips/solo/{li}");
        hit(s, &sname, solo);
        let sr = act(f, id(&sname), solo);
        let soloed = s.strips.solo.as_ref().is_some_and(|(l, _)| *l == li);
        if sr.hovered || soloed {
            put(
                f,
                Quad::rect(
                    solo.x,
                    solo.y,
                    solo.w,
                    solo.h,
                    if soloed { alpha(SUN, 0.22) } else { RAISED },
                )
                .radius(6.0),
            );
        }
        f.icon(
            SOLO,
            solo.x + 4.0,
            solo.y + 4.0,
            16.0,
            if soloed { SUN } else { RULER },
        );
        if sr.hovered {
            tooltip(
                f,
                id(&sname),
                if soloed {
                    "Show every layer again"
                } else {
                    "Solo: show this layer alone"
                },
                solo,
            );
        }
        if sr.clicked && !DRAW.get() {
            toggle_solo(s, li);
        }
        // a press on the name (not its buttons) and a move: the row is dragged to a new place
        let p = f.pointer();
        let on_buttons =
            eye.contains(p.x, p.y) || solo.contains(p.x, p.y) || badge.contains(p.x, p.y);
        if res.held && p.pressed && !on_buttons && s.strips.layer_drag.is_none() && !DRAW.get() {
            s.strips.layer_drag = Some((li, p.y, false));
        }
        let name_x = solo.right() + 6.0;
        let renaming = s.strips.rename_here
            && s.sheet.tracks.get(li).is_some_and(|t| {
                s.panel.renaming == Some(crate::shell::panel::Renaming::Layer(t.layer))
            });
        if renaming {
            let field = Rect::new(name_x, ny - 13.0, badge.x - 4.0 - name_x, 26.0);
            crate::shell::panel::rename_field(
                f,
                s,
                crate::shell::panel::Renaming::Layer(s.sheet.tracks[li].layer),
                field,
            );
            if s.panel.renaming.is_none() {
                s.strips.rename_here = false;
            }
        } else {
            let mut nl = text(
                f,
                &layer.name,
                12.0,
                600,
                if layer.visible { ON_DARK } else { RULER },
            );
            if nl.width > badge.x - 6.0 - name_x {
                nl = text(f, &ellipsize(&layer.name, 12), 12.0, 600, ON_DARK);
            }
            text_at(f, &nl, name_x, ny);
        }
        put(
            f,
            Quad::rect(badge.x, badge.y, badge.w, badge.h, RAISED).radius(6.0),
        );
        // (an adjustment layer has no drawings: A)
        let k = if layer.adjust { 'A' } else { layer.kind };
        let bl = text(f, &k.to_string(), 11.0, 700, ON_DARK);
        text_at(f, &bl, badge.x + (20.0 - bl.width) / 2.0, ny);

        // the picked frames (Shift+click, or a box over several layers), under the cels
        let boxed_here = s.strips.boxed.iter().find(|(l, _)| *l == li).copied();
        if let Some((rl, r)) = boxed_here.or(s.strips.range)
            && rl == li
        {
            let r = r.clean();
            let rx = left + r.from as f32 * cw;
            put(
                f,
                Quad::rect(rx, ny - 13.0, r.len() as f32 * cw, 26.0, alpha(CORAL, 0.22))
                    .radius(6.0)
                    .border(1.5, alpha(CORAL, 0.9))
                    .clip(clip),
            );
        }

        // the cels
        let numbers = s
            .sheet
            .tracks
            .get(li)
            .map(|t| t.drawing_numbers())
            .unwrap_or_default();
        let cel_spans: Vec<(u32, u32, Mark, u32, String)> = spans(s, li)
            .into_iter()
            .map(|(a, h, m, d)| {
                let label = match (layer.kind, numbers.get(&d).copied()) {
                    ('S', _) => "Static".to_string(),
                    (_, Some(n)) => n.to_string(),
                    _ => String::new(),
                };
                (a, h, m, d, label)
            })
            .collect();
        // timing charts (S8-T01): from a key with one to the next key, a tick where each
        // in-between goes
        let charted: Vec<(u32, u32, Vec<f32>)> = {
            let keys: Vec<(u32, u32)> = cel_spans
                .iter()
                .filter(|c| matches!(c.2, Mark::Key | Mark::Breakdown) && c.3 != 0)
                .map(|c| (c.0, c.3))
                .collect();
            keys.windows(2)
                .filter_map(|w| {
                    let c = s.sheet.charts.get(&w[0].1)?;
                    Some((w[0].0, w[1].0, c.clone()))
                })
                .collect()
        };
        for (n, (start, hold, mark, drawing, label)) in cel_spans.into_iter().enumerate() {
            let blank = drawing == 0 && layer.kind != 'S';
            let cx = left + start as f32 * cw + 1.0;
            let w = hold as f32 * cw - 2.0;
            if cx + w < fx || cx > g.right() {
                continue;
            }
            let cr = Rect::new(cx, ny - 11.0, w, 22.0);
            let cname = format!("strips/cel/{li}/{n}");
            hit(s, &cname, cr);
            let visible = Rect::new(
                cr.x.max(fx),
                cr.y,
                (cr.right().min(g.right()) - cr.x.max(fx)).max(0.0),
                cr.h,
            );
            let res = act(f, id(&cname), visible);
            let picked = li == s.active_layer && (start..start + hold).contains(&s.frame);
            let shown = match s.strips.show {
                1 => matches!(mark, Mark::Key | Mark::Breakdown),
                2 => mark == Mark::Key,
                _ => true,
            } || layer.kind == 'S';
            let mut fill = if blank {
                alpha(CEL, 0.0)
            } else if picked {
                CEL_PICKED
            } else {
                CEL
            };
            if res.hovered {
                fill = mix(fill, ON_DARK, 0.08);
            }
            let (bw, bc) = if mark == Mark::Key {
                (2.0, SUN)
            } else {
                (1.0, CEL_LINE)
            };
            // (the cel being moved: faint where it was, its lifted copy follows the pointer)
            let in_block = |d: &CelDrag| {
                d.cel == n
                    || (!s.strips.group_hold0.is_empty()
                        && s.strips.group_hold0.iter().any(|&(i, _)| i == n))
            };
            let lifted = s
                .strips
                .cel_drag
                .is_some_and(|d| !d.hold && d.by != 0 && d.layer == li && in_block(&d));
            let a = if lifted {
                0.3
            } else if shown {
                1.0
            } else {
                0.35
            };
            put(
                f,
                Quad::rect(cr.x, cr.y, cr.w, cr.h, alpha(fill, fill[3] * a))
                    .radius(5.0)
                    .border(bw, alpha(bc, a))
                    .clip(clip),
            );
            // picked with others (Ctrl+click): a blue outline
            if picked_cels(s, li).contains(&n) {
                put(
                    f,
                    Quad::rect(cr.x - 1.0, cr.y - 1.0, cr.w + 2.0, cr.h + 2.0, [0.0; 4])
                        .radius(6.0)
                        .border(2.0, PICK)
                        .clip(clip),
                );
            }
            // the number stays in sight while the cel is scrolled half out
            let ll = text(f, &label, 11.0, 700, alpha(ON_DARK, a));
            let badge = match mark {
                Mark::Key => "K",
                Mark::Breakdown => "B",
                Mark::InBetween => "•",
                Mark::None => "",
            };
            let bl = (!badge.is_empty()).then(|| text(f, badge, 9.0, 700, alpha(SUN, a)));
            let need = ll.width + bl.as_ref().map_or(0.0, |b| 4.0 + b.width);
            let tx = visible.x + 4.0;
            if visible.w >= need + 8.0 {
                text_at(f, &ll, tx, ny);
                if let Some(b) = &bl {
                    text_at(f, b, tx + ll.width + 4.0, ny + 0.5);
                }
            } else if visible.w >= ll.width + 8.0 {
                text_at(f, &ll, tx, ny);
            }
            // a press on a cel (not a static layer's) starts a drag: by its right edge its
            // hold, elsewhere its place
            if res.held
                && f.pointer().pressed
                && layer.kind == 'C'
                && !f.mods().shift
                && f.mods().ctrl
                && !blank
            {
                // Ctrl+click: picked with the others (or not); once, in the input's pass
                if !DRAW.get() {
                    toggle_pick(s, li, n);
                }
            } else if res.held && f.pointer().pressed && layer.kind == 'C' && !f.mods().shift {
                let hold_edge = f.pointer().x >= cr.right() - edge_of(cr.w);
                // a picked one takes the others with it; another one: the picks end
                let group = picked_cels(s, li);
                if !group.contains(&n) {
                    s.strips.picks = None;
                }
                let t = &s.sheet.tracks[li];
                s.strips.group_hold0 = if group.contains(&n) {
                    group
                        .iter()
                        .filter_map(|&i| t.cels.get(i).map(|c| (i, c.hold)))
                        .collect()
                } else {
                    Vec::new()
                };
                s.strips.cel_drag = Some(CelDrag {
                    layer: li,
                    cel: n,
                    hold: hold_edge && !blank,
                    x0: f.pointer().x,
                    hold0: hold,
                    by: 0,
                });
            }
            // (its right edge, a grip: always a faint band, as the current app's; the pointer
            // near it brightens it and shows the left-right arrows)
            let edge = edge_of(cr.w);
            if !blank && layer.kind == 'C' && edge >= 2.0 {
                let near = res.hovered && f.pointer().x >= cr.right() - edge;
                let dragging = s
                    .strips
                    .cel_drag
                    .is_some_and(|d| d.hold && d.layer == li && d.cel == n);
                put(
                    f,
                    Quad::rect(cr.right() - edge, cr.y, edge, cr.h, [0.0, 0.0, 0.0, 0.18])
                        .radius(5.0)
                        .clip(clip),
                );
                put(
                    f,
                    Quad::rect(
                        cr.right() - (edge / 2.0 + 0.5).max(1.5),
                        cr.y + 5.0,
                        2.0,
                        cr.h - 10.0,
                        alpha(ON_DARK, if near || dragging { 0.8 } else { 0.25 }),
                    )
                    .radius(1.0)
                    .clip(clip),
                );
                if near || dragging {
                    f.want_resize_cursor();
                }
            }
            // (a drag that moved isn't a click)
            let dragged = s.strips.cel_drag.is_some_and(|d| d.by != 0);
            if res.clicked && !dragged && !f.mods().ctrl {
                // the frame under the pointer, in this cel
                let at = start
                    + (((f.pointer().x - cr.x) / cw).floor().max(0.0) as u32)
                        .min(hold.saturating_sub(1));
                if f.mods().shift {
                    // from the range's start (or the playhead) to here
                    let from = match s.strips.range {
                        Some((l, r)) if l == li => r.from,
                        _ => s.frame,
                    };
                    s.strips.range = Some((li, frames::FrameRange { from, to: at }));
                    s.active_layer = li;
                } else {
                    s.strips.range = None;
                    s.strips.boxed.clear();
                    s.active_layer = li;
                    go_to(s, start.min(s.frames.saturating_sub(1)));
                }
            }
            if res.context {
                // a right-click outside the picked frames is about that cel alone
                if s.strips.range.is_some_and(|(l, r)| {
                    l != li || !(start..start + hold).any(|fr| r.contains(fr))
                }) {
                    s.strips.range = None;
                }
                s.active_layer = li;
                s.strips.menu_layer = li;
                s.strips.menu_drawing = n;
                let items = frame_menu(s, li, n);
                open_above(f, "strips/frame", &items, p.x, p.y, strip);
            }
        }
        for (a, b, ticks) in &charted {
            let (x0, x1) = (left + *a as f32 * cw, left + *b as f32 * cw);
            put(
                f,
                Quad::rect(
                    x0 + 3.0,
                    ny + 8.0,
                    (x1 - x0 - 6.0).max(0.0),
                    1.0,
                    alpha(SUN, 0.8),
                )
                .clip(clip),
            );
            for t in crate::shell::engine::spacing::refit(ticks, b - a) {
                let x = x0 + (x1 - x0) * t;
                put(f, Quad::rect(x - 0.75, ny + 5.0, 1.5, 7.0, SUN).clip(clip));
            }
        }
        // the picked frames' end: a tab to drag, the frames re-timed to where it's let go
        // (S23-T14; the cel menu's Re-time… for every layer or keys kept)
        if let Some((rl, r)) = s.strips.range
            && rl == li
            && layer.kind == 'C'
        {
            use crate::shell::engine::frames::retime;
            let r = r.clean();
            let len = r.len();
            let now = s.strips.retime_drag.map_or(len, |(x0, l0)| {
                (l0 as i64 + ((f.pointer().x - x0) / cw).round() as i64)
                    .clamp(1, retime::MOST as i64) as u32
            });
            let ex = left + (r.from + now) as f32 * cw;
            // (inside the row, its lower half: the cel's own edge keeps the upper half)
            let tab = Rect::new(ex - 5.0, ny + 1.0, 10.0, 12.0);
            let res = act(f, id("strips/range-end"), tab);
            if res.held && f.pointer().pressed && s.strips.retime_drag.is_none() {
                s.strips.retime_drag = Some((f.pointer().x, len));
            }
            let dragging = s.strips.retime_drag.is_some();
            if dragging && now != len {
                let rx = left + r.from as f32 * cw;
                put(
                    f,
                    Quad::rect(rx, ny - 13.0, now as f32 * cw, 26.0, [0.0; 4])
                        .radius(6.0)
                        .border(2.0, SUN)
                        .clip(clip),
                );
                let l = text(f, &format!("{len} → {now}"), 11.0, 700, SUN);
                text_at(f, &l, (ex + 6.0).min(g.right() - l.width - 4.0), ny - 18.0);
            }
            put(
                f,
                Quad::rect(ex - 1.0, ny - 14.0, 2.0, 28.0, alpha(CORAL, 0.95)).clip(clip),
            );
            put(
                f,
                Quad::rect(tab.x, tab.y, tab.w, tab.h, CORAL)
                    .radius(3.0)
                    .border(
                        1.0,
                        alpha(ON_DARK, if res.hovered || dragging { 0.9 } else { 0.4 }),
                    )
                    .clip(clip),
            );
            if res.hovered || dragging {
                f.want_resize_cursor();
            }
            if dragging && !f.pointer().down {
                s.strips.retime_drag = None;
                if now != len {
                    s.active_layer = li;
                    s.actions.push(Action::Other(format!(
                        "{}{} {} {now} layer even",
                        retime::PREFIX,
                        r.from,
                        r.to
                    )));
                }
            }
        }
        // cels being moved (one, or a picked block): where they'll land (a slot outlined, a
        // bar at its start) and lifted copies under the pointer, so the drag shows as it goes
        if let Some(d) = s.strips.cel_drag
            && !d.hold
            && d.by != 0
            && d.layer == li
            && let Some(t) = s.sheet.tracks.get(li)
            && d.cel < t.cels.len()
        {
            let group: Vec<usize> = s.strips.group_hold0.iter().map(|&(i, _)| i).collect();
            let block = if group.is_empty() { vec![d.cel] } else { group };
            let (to, pad) = t.drop_at(&block, d.by);
            // (where the block starts once moved: the others' holds before its place, and the
            // gap past their end)
            let land: u32 = t
                .cels
                .iter()
                .enumerate()
                .filter(|(i, _)| !block.contains(i))
                .take(to)
                .map(|(_, c)| c.hold)
                .sum::<u32>()
                + pad;
            let total: u32 = block
                .iter()
                .filter_map(|&i| t.cels.get(i))
                .map(|c| c.hold)
                .sum();
            let lx = left + land as f32 * cw + 1.0;
            put(
                f,
                Quad::rect(
                    lx,
                    ny - 11.0,
                    total as f32 * cw - 2.0,
                    22.0,
                    alpha(SUN, 0.12),
                )
                .radius(5.0)
                .border(1.5, alpha(SUN, 0.85))
                .clip(clip),
            );
            put(
                f,
                Quad::rect(lx - 2.5, ny - 15.0, 3.0, 30.0, SUN)
                    .radius(1.5)
                    .clip(clip),
            );
            let numbers = t.drawing_numbers();
            for &i in &block {
                let Some(c) = t.cels.get(i) else { continue };
                let w = c.hold as f32 * cw - 2.0;
                let gx = left + (t.start_of(i) as i64 + d.by) as f32 * cw + 1.0;
                let gy = ny - 13.0;
                put(
                    f,
                    Quad::rect(gx + 1.0, gy + 4.0, w, 22.0, [0.0, 0.0, 0.0, 0.35])
                        .radius(6.0)
                        .clip(clip),
                );
                put(
                    f,
                    Quad::rect(gx, gy, w, 22.0, alpha(CEL_PICKED, 0.95))
                        .radius(5.0)
                        .border(2.0, ON_DARK)
                        .clip(clip),
                );
                if let Some(n) = numbers.get(&c.drawing) {
                    let ll = text(f, &n.to_string(), 11.0, 700, ON_DARK);
                    if w >= ll.width + 8.0 {
                        text_at(f, &ll, gx + 4.0, gy + 11.0);
                    }
                }
            }
        }
    }
    // a cel being dragged: its hold follows the pointer; its place is dropped on letting go
    if let Some(mut d) = s.strips.cel_drag {
        let p = f.pointer();
        let by = ((p.x - d.x0) / cw).round() as i64;
        if by != d.by {
            d.by = by;
            if d.hold && !s.strips.group_hold0.is_empty() {
                // every picked cel, by as much
                let pairs: Vec<String> = s
                    .strips
                    .group_hold0
                    .iter()
                    .map(|&(i, h0)| {
                        format!(
                            "{i}:{}",
                            (h0 as i64 + by).clamp(1, frames::Track::HOLD_MAX as i64)
                        )
                    })
                    .collect();
                s.active_layer = d.layer;
                s.actions.push(Action::Other(format!(
                    "{}{}",
                    ops::SET_HOLDS,
                    pairs.join(" ")
                )));
            } else if d.hold {
                let mut h = (d.hold0 as i64 + by).clamp(1, frames::Track::HOLD_MAX as i64);
                // the hold ends on a marker near the pointer (the next drawing starts on it)
                if s.strips.snap_markers
                    && let Some((a, ..)) = spans(s, d.layer).get(d.cel).copied()
                    && let Some(m) = crate::shell::engine::beats::snap(s, a as i64 + h, 2)
                    && m > a as i64
                {
                    h = (m - a as i64).clamp(1, frames::Track::HOLD_MAX as i64);
                }
                s.active_layer = d.layer;
                s.actions
                    .push(Action::Other(format!("{}{} {h}", ops::SET_HOLD, d.cel)));
            }
            s.strips.cel_drag = Some(d);
        }
        if !p.down {
            s.strips.cel_drag = None;
            let group: Vec<usize> = s.strips.group_hold0.iter().map(|&(i, _)| i).collect();
            let block: Vec<usize> = if group.is_empty() {
                vec![d.cel]
            } else {
                group.clone()
            };
            if !d.hold
                && d.by != 0
                && let Some(t) = s.sheet.tracks.get(d.layer)
                && t.drop_at(&block, d.by).1 > 0
            {
                // let go past the row's other drawings: there, on that frame (a gap before)
                let list: Vec<String> = block.iter().map(|i| i.to_string()).collect();
                s.active_layer = d.layer;
                s.actions.push(Action::Other(format!(
                    "{}{} {}",
                    ops::MOVE_CELS_BY,
                    d.by,
                    list.join(" ")
                )));
                if !group.is_empty() {
                    let mut after = t.clone();
                    let now = after.move_cels_by(&block, d.by);
                    s.strips.picks =
                        Some((d.layer, now, after.cels.iter().map(|c| c.drawing).collect()));
                }
            } else if !d.hold
                && d.by != 0
                && !group.is_empty()
                && let Some(t) = s.sheet.tracks.get(d.layer)
            {
                // the picked block together; still picked where it lands
                let to = t.drop_place_of(&group, d.by);
                let list: Vec<String> = group.iter().map(|i| i.to_string()).collect();
                s.active_layer = d.layer;
                s.actions.push(Action::Other(format!(
                    "{}{to} {}",
                    ops::MOVE_CELS,
                    list.join(" ")
                )));
                let mut after = t.clone();
                let now = after.move_cels(&group, to);
                s.strips.picks =
                    Some((d.layer, now, after.cels.iter().map(|c| c.drawing).collect()));
            } else if !d.hold
                && d.by != 0
                && let Some(t) = s.sheet.tracks.get(d.layer)
                && d.cel < t.cels.len()
            {
                let to = t.drop_place(d.cel, d.by);
                if to != d.cel {
                    s.active_layer = d.layer;
                    s.actions
                        .push(Action::Other(format!("{}{} {to}", ops::MOVE_CEL, d.cel)));
                }
            }
            s.strips.group_hold0.clear();
        }
    }

    // where a dragged row would go: a line between rows
    if let Some(k) = s.strips.layer_slot {
        let ly = body.y + k as f32 * rh - oy;
        put(
            f,
            Quad::rect(g.x + 4.0, ly - 1.5, g.w - 8.0, 3.0, CORAL)
                .radius(1.5)
                .clip([g.x, body.y, g.right(), body.bottom()]),
        );
        put(
            f,
            Quad::rect(g.x + 2.0, ly - 4.0, 8.0, 8.0, CORAL)
                .radius(4.0)
                .clip([g.x, body.y, g.right(), body.bottom()]),
        );
    }

    // the sound: a row a clip
    let y = sound_rows(
        f,
        s,
        shown_rows.len(),
        Rect::new(g.x, body.y - RULER_H - oy, g.w, g.h),
        rh,
        left,
        clip,
        (fx, cw),
    );
    REACH.set(None);
    f.clip_from(rows_from, body);
    if max_y > 0.0 {
        // the bar: how far down the rows are
        let bar_h = (body.h * body.h / (body.h + max_y)).max(16.0);
        let by = body.y + (body.h - bar_h) * oy / max_y;
        put(
            f,
            Quad::rect(fx - 5.0, by, 3.0, bar_h, alpha(ON_DARK, 0.3)).radius(1.5),
        );
    }
    // the playhead, over the ruler and every row
    let ph = left + s.frame as f32 * cw;
    let bottom = (y + rh).min(g.bottom());
    put(
        f,
        Quad::rect(ph, g.y, cw, bottom - g.y, alpha(CORAL, 0.28)).clip(clip),
    );
    // everyone else: a line down the rows at their frame, and their names
    people_row(
        f,
        s,
        Rect::new(g.x, g.y + RULER_H, g.w, PEOPLE_H),
        bottom,
        (left, cw),
        strip,
    );
    // the names' column and the frames, apart
    put(f, Quad::rect(fx, g.y, 1.0, bottom - g.y, GRID_LINE));

    // the menus
    if let Some(p) = show_menu(
        f,
        "strips/layer-options",
        &layer_options(s, s.strips.menu_layer),
    ) {
        layer_option_picked(s, s.strips.menu_layer, &p);
    }
    let items = frame_menu(s, s.strips.menu_layer, s.strips.menu_drawing);
    if let Some(p) = show_menu(f, "strips/frame", &items) {
        // about the cel right-clicked: its layer and first frame
        if let Some((a, ..)) = spans(s, s.strips.menu_layer).get(s.strips.menu_drawing) {
            s.active_layer = s.strips.menu_layer;
            go_to(s, *a);
        }
        // (on a picked cel: Hold longer and shorter hold every picked one)
        let by = match p.as_str() {
            ops::HOLD_LONGER => 1,
            ops::HOLD_SHORTER => -1,
            _ => 0,
        };
        let on_pick = picked_cels(s, s.strips.menu_layer).contains(&s.strips.menu_drawing);
        if by == 0 || !on_pick || !hold_picked(s, by) {
            s.actions.push(Action::Other(p));
        }
    }
    let items = ruler_menu(s, s.strips.menu_frame);
    if let Some(p) = show_menu(f, "strips/ruler-menu", &items) {
        if p == SNAP_MARKERS {
            s.strips.snap_markers = !s.strips.snap_markers;
        } else if p == ops::MARKERS {
            let at = f.pointer();
            open_above(
                f,
                "strips/markers-menu",
                &markers_menu(s),
                at.x,
                at.y,
                strip,
            );
        } else {
            go_to(s, s.strips.menu_frame);
            s.actions.push(Action::Other(p));
        }
    }
    let items = markers_menu(s);
    if let Some(p) = show_menu(f, "strips/markers-menu", &items) {
        let list = frames::cut_markers(s);
        if let Some(i) = items[1..]
            .iter()
            .position(|m| matches!(m, M::Item(t, _) if *t == p))
            && let Some((fr, _)) = list.get(i)
        {
            go_to(s, *fr);
        }
    }
}

/// A person's right-click menu on the timeline.
const PERSON_MENU: &str = "strips/person-menu";

fn person_menu(s: &State, id: &str) -> Vec<M> {
    let Some(p) = s.together.people.iter().find(|p| p.id == id) else {
        return Vec::new();
    };
    let follow = if s.together.follow.as_deref() == Some(id) {
        STOP_FOLLOWING.to_string()
    } else {
        format!("Follow {}", ellipsize(&p.name, 18))
    };
    vec![
        item(&format!("Go to {}", p.place(s)), ""),
        item(&follow, ""),
    ]
}
const STOP_FOLLOWING: &str = "Stop following";

/// Where everyone else is (drawing together): each one's name in their colour at the frame
/// they're on, and a line down the rows from it. Someone out of sight to a side, or in
/// another cut, is at that edge. A click goes to their frame; a right-click follows them.
fn people_row(
    f: &mut Frame,
    s: &mut State,
    r: Rect,
    bottom: f32,
    (left, cw): (f32, f32),
    strip: Rect,
) {
    if s.together.people.is_empty() {
        return;
    }
    const H: f32 = 18.0;
    let fx = r.x + NAMES_W;
    let clip = [fx, r.y, r.right(), bottom];
    put(f, Quad::rect(r.x, r.y, r.w, 1.0, GRID_LINE));
    let people = s.together.people.clone();
    // each name's width, where it wants to be, and its frame's middle when that's in sight
    struct Tag {
        i: usize,
        l: Laid,
        x: f32,
        w: f32,
        at: Option<f32>,
    }
    let mut tags: Vec<Tag> = Vec::new();
    for (i, p) in people.iter().enumerate() {
        if p.at.is_none() {
            continue;
        }
        let name = ellipsize(&p.name, 14);
        let at = p.frame_here(s).map(|n| left + (n as f32 + 0.5) * cw);
        let (label, x) = match at {
            Some(x) if x < fx => (format!("‹ {name}"), f32::MIN),
            Some(x) if x > r.right() => (format!("{name} ›"), f32::MAX),
            Some(x) => (name, x - 9.0),
            None => {
                let place = p.place(s);
                let place = place.rsplit_once(", ").map_or("", |x| x.0);
                (format!("{name} · {}", ellipsize(place, 18)), f32::MAX)
            }
        };
        let l = text(f, &label, 11.0, 700, WHITE);
        let w = l.width + 16.0;
        tags.push(Tag {
            i,
            l,
            x,
            w,
            at: at.filter(|x| (fx..=r.right()).contains(x)),
        });
    }
    // side by side where they'd cover each other: first pushed right, then back in from the
    // right edge
    tags.sort_by(|a, b| a.x.total_cmp(&b.x));
    // (more names than the row has room for: the ones past it are counted, and listed in the
    // Live collaboration window)
    let room = r.right() - 3.0 - (fx + 3.0);
    let mut wide: f32 = tags.iter().map(|t| t.w + 3.0).sum::<f32>() - 3.0;
    let mut left_out = 0;
    while wide > room
        && let Some(t) = tags.pop()
    {
        wide -= t.w + 3.0;
        left_out += 1;
    }
    let title = if left_out > 0 {
        format!("TOGETHER · {left_out} MORE")
    } else {
        "TOGETHER".into()
    };
    let l = text(f, &title, 10.0, 700, RULER);
    text_at(f, &l, r.x + 10.0, r.y + r.h / 2.0);
    let mut from = fx + 3.0;
    for t in &mut tags {
        t.x = t.x.clamp(from, f32::max(from, r.right() - 3.0 - t.w));
        from = t.x + t.w + 3.0;
    }
    let mut to = r.right() - 3.0;
    for t in tags.iter_mut().rev() {
        t.x = t.x.min(to - t.w);
        to = t.x - 3.0;
    }
    for t in &tags {
        let c = people[t.i].colour;
        if let Some(x) = t.at {
            let y = r.y + 3.0 + H;
            put(
                f,
                Quad::rect(x - 1.0, y, 2.0, bottom - y, alpha(c, 0.55)).clip(clip),
            );
        }
    }
    for t in &tags {
        let p = &people[t.i];
        let b = Rect::new(t.x, r.y + 3.0, t.w, H);
        let name = format!("strips/person/{}", p.id);
        hit(s, &name, b);
        let res = act(f, id(&name), b);
        f.describe(
            &name,
            krayumi_ui::a11y::Role::Button,
            &format!("{}, {}: go there", p.name, p.place(s)),
        );
        let followed = s.together.follow.as_ref() == Some(&p.id);
        let mut q = Quad::rect(b.x, b.y, b.w, b.h, p.colour).radius(H / 2.0);
        if followed || res.hovered {
            q = q.border(2.0, alpha(WHITE, if followed { 1.0 } else { 0.6 }));
        }
        put(f, q.clip(clip));
        text_at(f, &t.l, b.x + 8.0, b.y + H / 2.0);
        if res.hovered {
            let tip = if followed {
                format!("Following {}, on {}", p.name, p.place(s))
            } else {
                format!(
                    "{} is on {}. Click to go there, right-click to follow them",
                    p.name,
                    p.place(s)
                )
            };
            tooltip(f, id(&name), &tip, b);
        }
        if res.clicked {
            s.actions
                .push(Action::Other(format!("{}{}", together::ops::GO_TO, p.id)));
        }
        if res.context {
            s.strips.menu_person = p.id.clone();
            let items = person_menu(s, &p.id);
            open_above(f, PERSON_MENU, &items, b.x, b.y, strip);
        }
    }
    let who = s.strips.menu_person.clone();
    let items = person_menu(s, &who);
    if let Some(p) = show_menu(f, PERSON_MENU, &items) {
        s.actions.push(Action::Other(if p == STOP_FOLLOWING {
            together::ops::UNFOLLOW.into()
        } else if p.starts_with("Follow ") {
            format!("{}{who}", together::ops::FOLLOW)
        } else {
            format!("{}{who}", together::ops::GO_TO)
        }));
    }
}

/// A speaker, and one struck through (a clip muted).
const SPEAKER: &str = "M4 9h4l5-4v14l-5-4H4Z M16 9a4 4 0 0 1 0 6 M18.5 6.5a8 8 0 0 1 0 11";
/// A microphone (Record sound).
const MIC: &str = "M9 3h6v10a3 3 0 0 1-6 0Z M5 11a7 7 0 0 0 14 0 M12 18v3";
/// The sound mixer's button: three faders.
const FADERS: &str = "M6 4v16 M12 4v16 M18 4v16 M3.5 15h5 M9.5 8h5 M15.5 13h5";

/// What on a sound clip is being dragged (S23-T16).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SoundEdit {
    FadeIn(usize),
    FadeOut(usize),
    /// clip, key
    Key(usize, usize),
}

/// A volume key's height on a clip: gain 0 at the bottom, 2 (+6 dB) at the top.
fn gain_y(cr: Rect, g: f32) -> f32 {
    cr.bottom() - 3.0 - (g / 2.0).clamp(0.0, 1.0) * (cr.h - 6.0)
}

fn y_gain(cr: Rect, y: f32) -> f32 {
    (((cr.bottom() - 3.0 - y) / (cr.h - 6.0)) * 2.0).clamp(0.0, 2.0)
}

const SPEAKER_OFF: &str = "M4 9h4l5-4v14l-5-4H4Z M16 9l5 6 M21 9l-5 6";
/// A sound clip's colours: the clip, its waveform.
const WAVEFORM: [f32; 4] = hex(0x9FD3B6);
const CLIP_FILL: [f32; 4] = hex(0x2C4A3B);

/// The sound's rows under the layers: a clip each (its name, mute and remove; the clip
/// along the frames with its waveform, dragged to move it along the scene). Returns the
/// last row's top.
#[allow(clippy::too_many_arguments)]
fn sound_rows(
    f: &mut Frame,
    s: &mut State,
    layer_rows: usize,
    g: Rect,
    rh: f32,
    left: f32,
    clip: [f32; 4],
    (fx, cw): (f32, f32),
) -> f32 {
    let top = g.y + RULER_H + layer_rows as f32 * rh;
    if s.sound.clips.is_empty() {
        put(f, Quad::rect(g.x, top, g.w, 1.0, GRID_LINE));
        let sy = top + 1.0 + (rh - 1.0) / 2.0;
        icon(f, WAVE, g.x + 8.0, sy - 7.0, 14.0, RULER);
        let dl = text(f, "No sound", 12.0, 600, RULER);
        text_at(f, &dl, g.x + 8.0 + 14.0 + 6.0, sy);
        return top;
    }
    let p = f.pointer();
    let mut y = top;
    let mut remove = None;
    for i in 0..s.sound.clips.len() {
        y = top + i as f32 * rh;
        put(f, Quad::rect(g.x, y, g.w, 1.0, GRID_LINE));
        let sy = y + 1.0 + (rh - 1.0) / 2.0;
        let c = s.sound.clips[i].clone();
        let heard = !c.muted && c.failed.is_none();
        // mute
        let mr = Rect::new(g.x + 6.0, sy - 12.0, 24.0, 24.0);
        let mname = format!("strips/sound-mute/{i}");
        hit(s, &mname, mr);
        let res = act(f, id(&mname), mr);
        if res.hovered {
            put(f, Quad::rect(mr.x, mr.y, mr.w, mr.h, RAISED).radius(6.0));
            let tip = if c.muted {
                "Muted: click to hear it"
            } else {
                "Click to mute"
            };
            tooltip(f, id(&mname), tip, mr);
        }
        f.icon(
            if c.muted { SPEAKER_OFF } else { SPEAKER },
            mr.x + 4.0,
            mr.y + 4.0,
            16.0,
            if heard { ON_DARK } else { RULER },
        );
        if res.clicked {
            s.sound.clips[i].muted = !c.muted;
        }
        // solo: heard alone (with the other soloed clips)
        let sr = Rect::new(mr.right() + 2.0, sy - 12.0, 24.0, 24.0);
        let sname = format!("strips/sound-solo/{i}");
        hit(s, &sname, sr);
        let res = act(f, id(&sname), sr);
        if c.mix.solo {
            put(f, Quad::rect(sr.x, sr.y, sr.w, sr.h, WAVEFORM).radius(6.0));
        } else if res.hovered {
            put(f, Quad::rect(sr.x, sr.y, sr.w, sr.h, RAISED).radius(6.0));
        }
        if res.hovered {
            let tip = if c.mix.solo {
                "Solo: only soloed sounds are heard · click to hear them all"
            } else {
                "Solo: hear only this sound"
            };
            tooltip(f, id(&sname), tip, sr);
        }
        let sl = text(
            f,
            "S",
            12.0,
            800,
            if c.mix.solo { CLIP_FILL } else { RULER },
        );
        text_at(f, &sl, sr.x + (sr.w - sl.width) / 2.0, sy);
        if res.clicked {
            s.sound.clips[i].mix.solo = !c.mix.solo;
        }
        // the row's buttons show while the pointer is over its name (or from the keyboard):
        // the name has the room otherwise
        let reveal = s.keyboard_used || Rect::new(g.x, y, NAMES_W, rh).contains(p.x, p.y);
        // remove
        let xr = Rect::new(g.x + NAMES_W - 8.0 - 20.0, sy - 10.0, 20.0, 20.0);
        let xname = format!("strips/sound-remove/{i}");
        hit(s, &xname, xr);
        let res = act(f, id(&xname), xr);
        if res.hovered {
            put(f, Quad::rect(xr.x, xr.y, xr.w, xr.h, RAISED).radius(6.0));
            tooltip(f, id(&xname), "Take this sound out", xr);
        }
        if reveal {
            f.icon(CLEAR, xr.x + 3.0, xr.y + 3.0, 14.0, RULER);
        }
        if res.clicked {
            remove = Some(i);
        }
        // lip-sync this sound (the current app's)
        let lr = Rect::new(xr.x - 4.0 - 20.0, sy - 10.0, 20.0, 20.0);
        let lname = format!("strips/sound-lipsync/{i}");
        hit(s, &lname, lr);
        let res = act(f, id(&lname), lr);
        if res.hovered {
            put(f, Quad::rect(lr.x, lr.y, lr.w, lr.h, RAISED).radius(6.0));
            tooltip(f, id(&lname), "Lip-sync: mouths from this sound", lr);
        }
        if reveal {
            f.icon(MOUTH, lr.x + 3.0, lr.y + 3.0, 14.0, RULER);
        }
        if res.clicked && c.failed.is_none() {
            s.actions.push(Action::Other(format!("Lip-sync: open {i}")));
        }
        // find its beats
        let br = Rect::new(lr.x - 4.0 - 20.0, sy - 10.0, 20.0, 20.0);
        let bname = format!("strips/sound-beats/{i}");
        hit(s, &bname, br);
        let res = act(f, id(&bname), br);
        if res.hovered {
            put(f, Quad::rect(br.x, br.y, br.w, br.h, RAISED).radius(6.0));
            tooltip(
                f,
                id(&bname),
                "Find beats: markers on the music's beats",
                br,
            );
        }
        if reveal {
            f.icon(METRONOME, br.x + 3.0, br.y + 3.0, 14.0, RULER);
        }
        if res.clicked && c.failed.is_none() {
            s.actions.push(Action::Other(format!(
                "{}{i}",
                crate::shell::engine::beats::OPEN
            )));
        }
        // the sound mixer
        let xr2 = Rect::new(br.x - 4.0 - 20.0, sy - 10.0, 20.0, 20.0);
        let fname = format!("strips/sound-mixer/{i}");
        hit(s, &fname, xr2);
        let res = act(f, id(&fname), xr2);
        if res.hovered {
            put(
                f,
                Quad::rect(xr2.x, xr2.y, xr2.w, xr2.h, RAISED).radius(6.0),
            );
            tooltip(
                f,
                id(&fname),
                "Sound mixer: levels, fades and volume keys",
                xr2,
            );
        }
        if reveal {
            f.icon(FADERS, xr2.x + 3.0, xr2.y + 3.0, 14.0, RULER);
        }
        if res.clicked {
            s.actions.push(Action::Other(
                crate::shell::engine::sound::mixer::OPEN.into(),
            ));
        }
        // record another from the frame shown (S19-T10)
        let mr2 = Rect::new(xr2.x - 4.0 - 20.0, sy - 10.0, 20.0, 20.0);
        let rname = format!("strips/sound-record/{i}");
        hit(s, &rname, mr2);
        let res = act(f, id(&rname), mr2);
        if res.hovered {
            put(
                f,
                Quad::rect(mr2.x, mr2.y, mr2.w, mr2.h, RAISED).radius(6.0),
            );
            tooltip(f, id(&rname), "Record sound from the frame shown", mr2);
        }
        if reveal {
            f.icon(MIC, mr2.x + 3.0, mr2.y + 3.0, 14.0, RULER);
        }
        if res.clicked {
            s.actions
                .push(Action::Other(crate::shell::engine::recording::OPEN.into()));
        }
        let br = mr2;
        // the name
        let nx = sr.right() + 6.0;
        let room = if reveal {
            br.x - 6.0 - nx
        } else {
            g.x + NAMES_W - 8.0 - nx
        };
        let label = match &c.failed {
            Some(_) => format!("{} (can't play)", c.name),
            None => c.name.clone(),
        };
        let mut nl = text(f, &label, 12.0, 600, if heard { ON_DARK } else { RULER });
        let mut n = label.chars().count();
        while nl.width > room && n > 4 {
            n -= 2;
            nl = text(f, &ellipsize(&label, n), 12.0, 600, RULER);
        }
        text_at(f, &nl, nx, sy);
        // the clip along the frames
        let at = (c.start - s.sound.cut_start) as f32;
        let cx = left + at * cw;
        let w = c.frames as f32 * cw;
        if c.frames == 0 || cx + w < fx || cx > g.right() {
            continue;
        }
        let cr = Rect::new(cx, sy - 11.0, w, 22.0);
        let visible = Rect::new(
            cr.x.max(fx),
            cr.y,
            (cr.right().min(g.right()) - cr.x.max(fx)).max(0.0),
            cr.h,
        );
        let cname = format!("strips/sound/{i}");
        hit(s, &cname, visible);
        let res = act(f, id(&cname), visible);
        let dragging = s.strips.sound_drag.is_some_and(|d| d.0 == i);
        let a = if heard { 1.0 } else { 0.45 };
        let fill = if c.peaks.is_empty() { SOUND } else { CLIP_FILL };
        let mut q = Quad::rect(cr.x, cr.y, cr.w, cr.h, alpha(fill, a))
            .radius(5.0)
            .clip(clip);
        if dragging {
            q = q.border(2.0, WAVEFORM);
        }
        put(f, q);
        // the waveform: the loudest point of each frame, a bar each
        if !c.peaks.is_empty() {
            let first = ((fx - cx) / cw).floor().max(0.0) as usize;
            let last = (((g.right() - cx) / cw).ceil().max(0.0) as usize).min(c.peaks.len());
            for k in first..last {
                let v = c.peaks[k];
                if v < 0.004 {
                    continue;
                }
                let bh = (v * (cr.h - 4.0)).max(1.0);
                put(
                    f,
                    Quad::rect(
                        cx + k as f32 * cw + 1.0,
                        sy - bh / 2.0,
                        (cw - 2.0).max(1.0),
                        bh,
                        alpha(WAVEFORM, a),
                    )
                    .clip(clip),
                );
            }
        }
        // the volume: a line along the clip (fades and keys), its keys as dots and the
        // fade handles at its top corners (S23-T16)
        let mixed = c.mix != Default::default();
        if mixed || res.hovered {
            let first = ((fx - cx) / cw).floor().max(0.0) as u32;
            let last = (((g.right() - cx) / cw).ceil().max(0.0) as u32).min(c.frames);
            let lc = alpha(ON_DARK, 0.85 * a);
            let mut prev: Option<f32> = None;
            for k in first..last {
                let gy = gain_y(cr, c.mix.gain_at(k as f64 + 0.5, c.frames) * c.gain);
                let x0 = cx + k as f32 * cw;
                put(f, Quad::rect(x0, gy - 0.75, cw, 1.5, lc).clip(clip));
                if let Some(py) = prev {
                    let (y0, y1) = (py.min(gy), py.max(gy));
                    put(
                        f,
                        Quad::rect(x0 - 0.75, y0, 1.5, y1 - y0 + 0.75, lc).clip(clip),
                    );
                }
                prev = Some(gy);
            }
            for (k, key) in c.mix.keys.iter().enumerate() {
                let kx = cx + key.0 as f32 * cw;
                let ky = gain_y(cr, key.1 * c.gain);
                let on = s.strips.sound_edit == Some(SoundEdit::Key(i, k));
                put(
                    f,
                    Quad::rect(
                        kx - 4.0,
                        ky - 4.0,
                        8.0,
                        8.0,
                        if on { WAVEFORM } else { ON_DARK },
                    )
                    .radius(4.0)
                    .border(1.0, CLIP_FILL)
                    .clip(clip),
                );
            }
            let hx_in = cx + c.mix.fade_in as f32 * cw;
            let hx_out = cx + w - c.mix.fade_out as f32 * cw;
            for hx in [hx_in, hx_out] {
                put(
                    f,
                    Quad::rect(hx - 4.0, cr.y - 1.0, 8.0, 8.0, ON_DARK)
                        .radius(2.0)
                        .border(1.0, CLIP_FILL)
                        .clip(clip),
                );
            }
        }
        // what's under the pointer: a key, a fade handle, or the clip
        let near_key = c.mix.keys.iter().position(|key| {
            (p.x - (cx + key.0 as f32 * cw)).abs() <= 6.0
                && (p.y - gain_y(cr, key.1 * c.gain)).abs() <= 6.0
        });
        let near_in = (p.x - (cx + c.mix.fade_in as f32 * cw)).abs() <= 6.0 && p.y <= cr.y + 9.0;
        let near_out =
            (p.x - (cx + w - c.mix.fade_out as f32 * cw)).abs() <= 6.0 && p.y <= cr.y + 9.0;
        if res.hovered && s.strips.sound_drag.is_none() && s.strips.sound_edit.is_none() {
            let tip = if near_key.is_some() {
                "Volume key: drag it · right-click to take it out".to_string()
            } else if near_in {
                format!("Fade in: {} frames · drag it", c.mix.fade_in)
            } else if near_out {
                format!("Fade out: {} frames · drag it", c.mix.fade_out)
            } else {
                format!(
                    "{}: from scene frame {} · drag to move it · right-click: a volume key",
                    c.name,
                    c.start + 1
                )
            };
            tooltip(f, id(&cname), &tip, visible);
        }
        // right-click: a volume key here (or the one here taken out)
        if res.context && !drawing() {
            let m = &mut s.sound.clips[i].mix;
            match near_key {
                Some(k) => {
                    m.keys.remove(k);
                }
                None => {
                    let fr = ((p.x - cx) / cw).round() as i64;
                    let gain = y_gain(cr, p.y) / c.gain.max(0.01);
                    m.keys.retain(|k| k.0 != fr);
                    m.keys
                        .push((fr.clamp(0, c.frames as i64), gain.min(sound::MAX_GAIN)));
                    m.keys.sort_by_key(|k| k.0);
                }
            }
        }
        // dragging a key or a fade handle
        if !drawing()
            && let Some(ed) = s.strips.sound_edit
            && matches!(ed, SoundEdit::FadeIn(k) | SoundEdit::FadeOut(k) | SoundEdit::Key(k, _) if k == i)
        {
            if p.down {
                let fr = ((p.x - cx) / cw).round() as i64;
                let m = &mut s.sound.clips[i].mix;
                match ed {
                    SoundEdit::FadeIn(_) => {
                        m.fade_in = fr.clamp(0, c.frames as i64 - m.fade_out as i64) as u32
                    }
                    SoundEdit::FadeOut(_) => {
                        m.fade_out = (c.frames as i64 - fr)
                            .clamp(0, c.frames as i64 - m.fade_in as i64)
                            as u32
                    }
                    SoundEdit::Key(_, k) => {
                        if let Some(key) = m.keys.get_mut(k) {
                            key.0 = fr.clamp(0, c.frames as i64);
                            key.1 = (y_gain(cr, p.y) / c.gain.max(0.01)).min(sound::MAX_GAIN);
                        }
                    }
                }
            } else {
                // let go: keys back in order (and one a frame)
                let m = &mut s.sound.clips[i].mix;
                m.keys.sort_by_key(|k| k.0);
                m.keys.dedup_by_key(|k| k.0);
                s.strips.sound_edit = None;
            }
            continue;
        }
        // dragging moves it along the scene, a frame at a time
        if !drawing() {
            if res.held && p.pressed {
                if let Some(k) = near_key {
                    s.strips.sound_edit = Some(SoundEdit::Key(i, k));
                    continue;
                } else if near_in {
                    s.strips.sound_edit = Some(SoundEdit::FadeIn(i));
                    continue;
                } else if near_out {
                    s.strips.sound_edit = Some(SoundEdit::FadeOut(i));
                    continue;
                }
                s.strips.sound_drag = Some((i, p.x, c.start));
            }
            if let Some((k, x0, start0)) = s.strips.sound_drag
                && k == i
            {
                if res.held {
                    let to = start0 + ((p.x - x0) / cw).round() as i64;
                    s.sound.clips[i].start = to;
                } else {
                    s.strips.sound_drag = None;
                }
            }
        }
    }
    if let Some(i) = remove
        && !drawing()
    {
        s.sound.clips.remove(i);
        s.strips.sound_drag = None;
        s.strips.sound_edit = None;
    }
    y
}

/// The ruler menu's switch: holds dragged on the timeline end on markers.
pub const SNAP_MARKERS: &str = "Snap to markers";

fn ruler_menu(s: &State, frame: u32) -> Vec<M> {
    let range = match s.sheet.loop_range {
        Some((a, b)) => format!("Frames {}–{} ×", a + 1, b + 1),
        None => String::new(),
    };
    let marked = frames::cut_markers(s).iter().any(|(f, _)| *f == frame);
    let mut v = vec![
        M::Head(format!("Frame {}", frame + 1)),
        item(ops::LOOP_FROM, "Alt+I"),
        item(ops::LOOP_TO, "Alt+O"),
        item(ops::CLEAR_LOOP, &range),
        M::Sep,
        item(
            if marked { ops::MARKER_OFF } else { ops::MARKER },
            "Shift+M",
        ),
    ];
    if !frames::cut_markers(s).is_empty() {
        v.push(item(ops::MARKERS, ""));
        v.push(item(SNAP_MARKERS, check(s.strips.snap_markers)));
    }
    // sound from a file, starting here
    v.push(M::Sep);
    v.push(item(crate::shell::engine::files::ADD_SOUND, ""));
    v.push(item(crate::shell::engine::recording::OPEN, ""));
    v.push(item(
        if s.video_ref.is_some() {
            crate::shell::engine::video_ref::OPEN
        } else {
            crate::shell::engine::files::PICK_VIDEO_REF
        },
        "",
    ));
    // the light table
    v.push(M::Sep);
    let pins = frames::light_table(s);
    v.push(item(
        if pins.contains(&frame) {
            ops::UNPIN
        } else {
            ops::PIN
        },
        "",
    ));
    if !pins.is_empty() {
        v.push(item(ops::UNPIN_ALL, &pins.len().to_string()));
    }
    v
}

/// This cut's markers, to go to one: "Frame n" (and its label) each.
fn markers_menu(s: &State) -> Vec<M> {
    let mut v = vec![M::Head("Markers".into())];
    for (f, label) in frames::cut_markers(s) {
        let t = if label.is_empty() {
            format!("Frame {}", f + 1)
        } else {
            format!("Frame {} · {label}", f + 1)
        };
        v.push(item(&t, ""));
    }
    v
}

fn frame_menu(s: &State, layer: usize, drawing: usize) -> Vec<M> {
    let name = s.layers.get(layer).map_or("", |l| l.name.as_str());
    let head = match spans(s, layer).get(drawing) {
        Some((a, h, _, d)) if s.layers.get(layer).is_some_and(|l| l.kind == 'C') => {
            match drawing_number(s, layer, *d) {
                Some(n) => format!("Drawing {n} · {name} · frames {}–{}", a + 1, a + h),
                None => format!("Blank · {name} · frames {}–{}", a + 1, a + h),
            }
        }
        _ => format!("Static · {name}"),
    };
    // with frames picked (Shift+click) on this layer, the frame tools work on them
    let head = match s.strips.range {
        Some((l, r)) if l == layer => {
            let r = r.clean();
            format!("Frames {}–{} · {name}", r.from + 1, r.to + 1)
        }
        _ => head,
    };
    vec![
        M::Head(head),
        item(ops::REMOVE_DRAWING, "⌫"),
        item(ops::HOLD_LONGER, "+1"),
        item(ops::HOLD_SHORTER, "−1"),
        M::Sep,
        item(ops::COPY_FRAMES, "Alt+C"),
        item(ops::PASTE_FRAMES, "Alt+V"),
        item(ops::DUPLICATE_FRAMES, "Shift+D"),
        item(ops::REVERSE, ""),
        item(ops::CYCLE[0], ""),
        item(ops::CYCLE[1], ""),
        item(ops::CYCLE[2], ""),
        item(ops::CYCLE_BACK, ""),
        item(ops::BOIL, ""),
        item(crate::shell::engine::frames::retime::OPEN, ""),
        item(crate::shell::engine::spacing::OPEN, ""),
        item(crate::shell::engine::inbetween::OPEN, ""),
        item(crate::shell::engine::smear::OPEN, ""),
        M::Sep,
        item(crate::shell::engine::library::OPEN, ""),
        item(crate::shell::engine::clips::OPEN, ""),
        item(crate::shell::engine::walk::OPEN, ""),
        item(crate::shell::engine::light::OPEN, ""),
        item(crate::shell::engine::track::OPEN, ""),
        item(crate::shell::engine::anim_brush::MAKE, ""),
    ]
}

pub(crate) fn ellipsize(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// A dark dropdown button: an optional icon, optional text, then ▾. Returns its width
/// (measuring only, when `at` is None) and its response.
fn dropdown(
    f: &mut Frame,
    name: &str,
    at: Option<(f32, f32)>,
    glyph: Option<(&str, f32)>,
    label: Option<&str>,
    bg: [f32; 4],
    fg: [f32; 4],
) -> (f32, Response, Rect) {
    let laid = label.map(|t| text(f, t, 12.0, 600, fg));
    let w = 8.0
        + glyph.map_or(0.0, |(_, sz)| sz + 4.0)
        + laid.as_ref().map_or(0.0, |l| l.width + 4.0)
        + 10.0
        + 8.0;
    let Some((x, cy)) = at else {
        return (w, Response::default(), Rect::default());
    };
    let r = Rect::new(x, cy - 15.0, w, 30.0);
    let res = pad(f, name, r, bg, 9.0);
    let mut ix = x + 8.0;
    if let Some((path, sz)) = glyph {
        if path == ONION_A {
            onion_icon(f, ix, cy, sz, fg);
        } else {
            icon(f, path, ix, cy - sz / 2.0, sz, fg);
        }
        ix += sz + 4.0;
    }
    if let Some(l) = &laid {
        text_at(f, l, ix, cy);
        ix += l.width + 4.0;
    }
    icon(f, CHEVRON_DOWN, ix, cy - 5.0, 10.0, fg);
    (w, res, r)
}

fn show_items(s: &State) -> Vec<M> {
    let mut v = vec![M::Head("Show in the timeline".into())];
    v.extend(
        SHOW.iter()
            .enumerate()
            .map(|(i, t)| item(t, check(s.strips.show == i))),
    );
    // the rows by colour label (S23-T31): every row, or one label's (those in use)
    use crate::shell::engine::labels;
    v.push(M::Sep);
    v.push(M::Head("Rows".into()));
    v.push(item(ROWS_ALL, check(s.label_show == 0)));
    let counts = labels::counts(s);
    for n in 1..=labels::COUNT {
        if counts[n as usize - 1] > 0 || s.label_show == n {
            v.push(item(
                &format!("{ROWS_ONLY}{}", labels::name(s, n)),
                check(s.label_show == n),
            ));
        }
    }
    v.push(item(labels::OPEN, ""));
    v
}

/// The Show menu's rows: every one, or one colour label's.
const ROWS_ALL: &str = "Every row";
const ROWS_ONLY: &str = "Only: ";

/// The stage view's menu: the presets, then stages picked one by one (a custom view).
fn stage_items(s: &State) -> Vec<M> {
    let mut v = vec![M::Head("Show on the canvas".into())];
    v.extend(
        frames::VIEW_PRESETS
            .iter()
            .map(|(id, n, _)| item(n, check(s.stage_view == *id))),
    );
    // (only the stages the project's layers are in)
    let used: Vec<&(&str, &str)> = frames::STAGE_NAMES
        .iter()
        .filter(|(k, _)| s.stages.values().any(|x| x == k))
        .collect();
    if used.is_empty() {
        return v;
    }
    v.push(M::Sep);
    v.push(M::Head("Or these stages".into()));
    v.extend(used.iter().map(|(k, n)| {
        item(
            &stage_layers(n),
            check(s.stage_view == "custom" && s.view_custom.iter().any(|c| c == k)),
        )
    }));
    // the light table: a stage the view leaves out, faintly under it
    let wanted = frames::view_stages(s);
    let under: Vec<&&(&str, &str)> = used
        .iter()
        .filter(|(k, _)| wanted.as_ref().is_some_and(|w| !w.iter().any(|x| x == k)))
        .collect();
    if under.is_empty() && s.table_stage.is_none() {
        return v;
    }
    v.push(M::Sep);
    v.push(M::Head("Light table under the view".into()));
    v.push(item(TABLE_OFF, check(s.table_stage.is_none())));
    v.extend(under.iter().map(|(k, n)| {
        item(
            &format!("{TABLE_UNDER}{n}"),
            check(s.table_stage.as_deref() == Some(*k)),
        )
    }));
    if s.table_stage.is_some() {
        v.extend(TABLE_OPACITIES.iter().map(|o| {
            item(
                &format!("{TABLE_AT}{}%", (o * 100.0).round()),
                check((s.table_opacity - o).abs() < 0.01),
            )
        }));
        // its lines' colour: non-photo blue, the colour being painted with, or their own
        let blue = Some(frames::NON_PHOTO_BLUE);
        v.push(M::Sep);
        v.push(item(TABLE_BLUE, check(s.table_tint == blue)));
        v.push(item(
            TABLE_PAINTING,
            check(s.table_tint.is_some() && s.table_tint != blue),
        ));
        v.push(item(TABLE_OWN, check(s.table_tint.is_none())));
    }
    v
}

const TABLE_BLUE: &str = "Light table in non-photo blue";
const TABLE_PAINTING: &str = "Light table in the colour you’re painting with";
const TABLE_OWN: &str = "Light table in the drawings’ own colours";

const TABLE_OFF: &str = "No light table";
const TABLE_UNDER: &str = "Under: ";
const TABLE_AT: &str = "Light table at ";
const TABLE_OPACITIES: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

/// A stage in the custom half of the stage menu ("Rough layers").
fn stage_layers(n: &str) -> String {
    match n {
        "Tone lines" => "Tone-vector layers".into(),
        n => format!("{n} layers"),
    }
}

/// A stage view picked: a preset, or a stage put in (or out of) the custom view; the
/// active layer moved into the view when it's left out.
fn stage_picked(s: &mut State, p: &str) {
    if p == TABLE_OFF {
        s.table_stage = None;
        return;
    }
    if let Some(n) = p.strip_prefix(TABLE_UNDER) {
        s.table_stage = frames::STAGE_NAMES
            .iter()
            .find(|(_, x)| *x == n)
            .map(|(k, _)| k.to_string());
        return;
    }
    if p == TABLE_BLUE || p == TABLE_PAINTING || p == TABLE_OWN {
        let [r, g, b, _] = s.colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u32);
        s.table_tint = match p {
            TABLE_BLUE => Some(frames::NON_PHOTO_BLUE),
            TABLE_PAINTING => Some((r << 16) | (g << 8) | b),
            _ => None,
        };
        return;
    }
    if let Some(o) = p
        .strip_prefix(TABLE_AT)
        .and_then(|o| o.trim_end_matches('%').parse::<f32>().ok())
    {
        s.table_opacity = (o / 100.0).clamp(0.05, 1.0);
        return;
    }
    if let Some((id, ..)) = frames::VIEW_PRESETS.iter().find(|(_, n, _)| *n == p) {
        s.stage_view = id.to_string();
    } else if let Some((k, _)) = frames::STAGE_NAMES
        .iter()
        .find(|(_, n)| stage_layers(n) == p)
    {
        if s.stage_view != "custom" {
            // (from what the view shows now, as the current app's ticks)
            s.view_custom = frames::view_stages(s)
                .unwrap_or_else(|| ppstudio::STAGES.iter().map(|x| x.to_string()).collect());
            s.stage_view = "custom".into();
        }
        if let Some(i) = s.view_custom.iter().position(|c| c == k) {
            s.view_custom.remove(i);
        } else {
            s.view_custom.push(k.to_string());
        }
    }
    let hidden = frames::view_hidden_layers(s);
    let active = s.sheet.tracks.get(s.active_layer).map(|t| t.layer);
    if active.is_some_and(|a| hidden.contains(&a))
        // (the top paint layer it shows: not an adjustment layer)
        && let Some(i) = (0..s.sheet.tracks.len()).find(|&i| {
            !hidden.contains(&s.sheet.tracks[i].layer) && !s.layers.get(i).is_some_and(|l| l.adjust)
        })
    {
        s.active_layer = i;
    }
}

fn play_items(s: &State) -> Vec<M> {
    let mut v = vec![M::Head("Play".into())];
    v.extend(
        PLAY_RANGES
            .iter()
            .enumerate()
            .map(|(i, t)| item(t, check(s.strips.play_range == i))),
    );
    v.push(M::Sep);
    v.extend(
        PLAY_MODES
            .iter()
            .enumerate()
            .map(|(i, t)| item(t, check(s.strips.play_mode == i))),
    );
    // the pose test (S23-T26)
    v.push(M::Sep);
    v.push(M::Head("Pose test".into()));
    v.extend(
        frames::fast::POSES
            .iter()
            .enumerate()
            .map(|(i, t)| item(t, check(s.strips.play_poses == i))),
    );
    // how heavy scenes play (S23-T27)
    v.push(M::Sep);
    v.push(M::Head("Playback quality".into()));
    v.extend(
        frames::fast::QUALITIES
            .iter()
            .enumerate()
            .map(|(i, t)| item(t, check(s.strips.play_quality == i))),
    );
    v
}

fn fps_items(s: &State) -> Vec<M> {
    let mut v = vec![M::Head("Frame rate".into())];
    v.extend(
        FRAME_RATES
            .iter()
            .map(|r| item(&format!("{r} fps"), check(s.fps == *r))),
    );
    // another rate with everything at the same second (S23-T24)
    v.push(M::Sep);
    v.push(item(KEEP_TIMING, ""));
    v
}

/// The frame rate menu's way to Project settings' Keep the timing.
pub const KEEP_TIMING: &str = "Change it keeping the timing…";

fn show_label(i: usize) -> &'static str {
    match i {
        1 => "Show: K + B",
        2 => "Show: Keys",
        _ => "Show: All",
    }
}

fn playback_bar(f: &mut Frame, b: Rect, strip: Rect, s: &mut State) {
    let cy = b.y + b.h / 2.0;
    let gap = 6.0;
    // measure: the view group, playback in the middle, the zoom at the end
    let onion_w = dropdown(f, "", None, Some((ONION_A, 16.0)), None, SUN, INK).0;
    let show = show_label(s.strips.show);
    let show_w = dropdown(f, "", None, None, Some(show), RAISED, ON_DARK).0;
    let cam_w = dropdown(f, "", None, Some((CAMERA, 16.0)), None, RAISED, ON_DARK).0;
    let stage = format!("Stage: {}", frames::view_name(s));
    let stage_w = dropdown(f, "", None, None, Some(&stage), RAISED, ON_DARK).0;
    let view_w = onion_w + show_w + stage_w + cam_w + 3.0 * gap;
    let loop_w = dropdown(f, "", None, Some((LOOP, 14.0)), None, RAISED, ON_DARK).0;
    let fps = format!("{} fps", s.fps);
    let fps_w = dropdown(f, "", None, None, Some(&fps), RAISED, ON_DARK).0;
    let secs = s.frame as f32 / s.fps.max(1) as f32;
    let now = text(f, &(s.frame + 1).to_string(), 13.0, 700, ON_DARK);
    let rest = text(
        f,
        &format!(" / {} · {:.2} s ·", s.frames, secs),
        13.0,
        500,
        MUTED,
    );
    let counter_w = 8.0 + now.width + rest.width + 8.0;
    let play_w = 30.0 + 40.0 + 30.0 + loop_w + counter_w + fps_w + 5.0 * gap;
    // (a timeline made narrow by hand: the zoom gives way first, the wheel still zooms)
    let zoom_full = 26.0 + 120.0 + 26.0 + 2.0 * gap;
    let show_zoom = view_w + play_w + zoom_full + 4.0 * gap <= b.w;
    let zoom_w = if show_zoom { zoom_full } else { 0.0 };
    let (vx, px, zx) = three(b.x, b.right(), gap, view_w, play_w, zoom_w);

    // view: onion ▾, Show ▾, the camera ▾ (the light table's pin and Flip come back with
    // the features)
    let mut x = vx;
    let (onion_bg, onion_fg) = if s.onion {
        (SUN, INK)
    } else {
        (RAISED, ON_DARK)
    };
    let (w, res, r) = dropdown(
        f,
        "strips/onion",
        Some((x, cy)),
        Some((ONION_A, 16.0)),
        None,
        onion_bg,
        onion_fg,
    );
    hit(s, "strips/onion", r);
    // a click or a right-click: its settings in a little pop-up (on or off among them)
    onion_button(f, s, res, r);
    x += w + gap;
    let (_, res, r) = dropdown(
        f,
        "strips/show",
        Some((x, cy)),
        None,
        Some(show),
        // (rows filtered by a colour label: in its colour)
        crate::shell::engine::labels::colour(s.label_show).unwrap_or(RAISED),
        if s.label_show == 0 { ON_DARK } else { WHITE },
    );
    hit(s, "strips/show", r);
    menu_button(f, s, "strips/show-menu", res, &show_items(s), r, strip);
    x += show_w + gap;
    // the stage view (the canvas shows these stages' layers; layers with none always show)
    let (stage_bg, stage_fg) = if s.stage_view == "all" {
        (RAISED, ON_DARK)
    } else {
        (hex(0x3D6BFF), WHITE)
    };
    let (_, res, r) = dropdown(
        f,
        "strips/stage",
        Some((x, cy)),
        None,
        Some(&stage),
        stage_bg,
        stage_fg,
    );
    hit(s, "strips/stage", r);
    menu_button(f, s, "strips/stage-menu", res, &stage_items(s), r, strip);
    x += stage_w + gap;
    // the camera: its frame over the canvas on or off; ▾ or a right-click: the cut's camera
    // (the Cut window)
    let shown = s.cuts.show_camera && (s.cuts.open_cut().camera.is_some() || s.cuts.safe_areas);
    let (cam_bg, cam_fg) = if shown {
        (hex(0x3D6BFF), WHITE)
    } else {
        (RAISED, ON_DARK)
    };
    let (_, res, r) = dropdown(
        f,
        "strips/camera",
        Some((x, cy)),
        Some((CAMERA, 16.0)),
        None,
        cam_bg,
        cam_fg,
    );
    hit(s, "strips/camera", r);
    if res.hovered {
        tooltip(
            f,
            id("strips/camera"),
            "Camera: the part of the canvas this cut shows (playback shows only that)",
            r,
        );
    }
    let on_chevron = f.pointer().x >= r.right() - 18.0;
    if (res.clicked && on_chevron) || res.context {
        crate::shell::scenes_ui::open_cut_settings(s);
    } else if res.clicked {
        s.cuts.show_camera = !s.cuts.show_camera;
    }

    // playback: previous, Play, next, play options ▾, the frame counter, fps ▾
    let mut x = px;
    let prev = Rect::new(x, cy - 15.0, 30.0, 30.0);
    hit(s, "strips/previous-frame", prev);
    if icon_pad(
        f,
        "strips/previous-frame",
        prev,
        RAISED,
        PREVIOUS,
        13.0,
        ON_DARK,
    )
    .clicked
    {
        s.actions.push(Action::PreviousFrame);
    }
    x += 30.0 + gap;
    let play = Rect::new(x, cy - 15.0, 40.0, 30.0);
    hit(s, "strips/play", play);
    let play_icon = if s.playing { PAUSE } else { PLAY };
    if icon_pad(f, "strips/play", play, CORAL, play_icon, 13.0, WHITE).clicked {
        s.actions.push(if s.playing {
            Action::Stop
        } else {
            Action::Play
        });
    }
    x += 40.0 + gap;
    let next = Rect::new(x, cy - 15.0, 30.0, 30.0);
    hit(s, "strips/next-frame", next);
    if icon_pad(f, "strips/next-frame", next, RAISED, NEXT, 13.0, ON_DARK).clicked {
        s.actions.push(Action::NextFrame);
    }
    x += 30.0 + gap;
    let (w, res, r) = dropdown(
        f,
        "strips/play-options",
        Some((x, cy)),
        Some((LOOP, 14.0)),
        None,
        RAISED,
        ON_DARK,
    );
    hit(s, "strips/play-options", r);
    menu_button(f, s, "strips/play-menu", res, &play_items(s), r, strip);
    x += w + gap;
    text_at(f, &now, x + 8.0, cy);
    text_at(f, &rest, x + 8.0 + now.width, cy);
    x += counter_w + gap;
    let (_, res, r) = dropdown(
        f,
        "strips/fps",
        Some((x, cy)),
        None,
        Some(&fps),
        RAISED,
        ON_DARK,
    );
    hit(s, "strips/fps", r);
    menu_button(f, s, "strips/fps-menu", res, &fps_items(s), r, strip);

    // the hint, before the zoom (when there's room)
    let hint = text(
        f,
        "Right-click a frame, layer or the ruler for more",
        11.0,
        500,
        MUTED,
    );
    let hx = zx - 2.0 * gap - hint.width;
    if hx >= px + play_w + gap {
        hit(s, "strips/hint", Rect::new(hx, cy - 8.0, hint.width, 16.0));
        text_at(f, &hint, hx, cy);
    }

    if show_zoom {
        // the zoom: narrower, the slider, wider
        let mut x = zx;
        let small = Rect::new(x, cy - 13.0, 26.0, 26.0);
        hit(s, "strips/zoom-out", small);
        let res = pad(f, "strips/zoom-out", small, alpha(RAISED, 0.0), 8.0);
        icon_in(f, MOUNTAIN, small, 12.0, MUTED);
        if res.clicked {
            s.frame_width = (s.frame_width - ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX);
        }
        x += 26.0 + gap;
        let slider = Rect::new(x, cy - 13.0, 120.0, 26.0);
        hit(s, "strips/zoom", slider);
        zoom_slider(f, slider, &mut s.frame_width);
        x += 120.0 + gap;
        let big = Rect::new(x, cy - 13.0, 26.0, 26.0);
        hit(s, "strips/zoom-in", big);
        let res = pad(f, "strips/zoom-in", big, alpha(RAISED, 0.0), 8.0);
        icon_in(f, MOUNTAIN, big, 22.0, MUTED);
        if res.clicked {
            s.frame_width = (s.frame_width + ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX);
        }
    }

    // the menus
    onion_popup(f, s);
    if let Some(p) = show_menu(f, "strips/show-menu", &show_items(s)) {
        use crate::shell::engine::labels;
        if let Some(i) = SHOW.iter().position(|t| *t == p) {
            s.strips.show = i;
        } else if p == ROWS_ALL {
            s.actions
                .push(Action::Other(format!("{}show 0", labels::PREFIX)));
        } else if let Some(n) = p
            .strip_prefix(ROWS_ONLY)
            .and_then(|x| (1..=labels::COUNT).find(|&n| labels::name(s, n) == x))
        {
            s.actions
                .push(Action::Other(format!("{}show {n}", labels::PREFIX)));
        } else if p == labels::OPEN {
            s.actions.push(Action::Other(p));
        }
    }
    if let Some(p) = show_menu(f, "strips/stage-menu", &stage_items(s)) {
        stage_picked(s, &p);
    }
    if let Some(p) = show_menu(f, "strips/play-menu", &play_items(s)) {
        if let Some(i) = PLAY_RANGES.iter().position(|t| *t == p) {
            s.strips.play_range = i;
        }
        if let Some(i) = PLAY_MODES.iter().position(|t| *t == p) {
            s.strips.play_mode = i;
        }
        if let Some(i) = frames::fast::POSES.iter().position(|t| *t == p) {
            s.actions
                .push(Action::Other(format!("{}{i}", frames::fast::POSE_ACT)));
        }
        if let Some(i) = frames::fast::QUALITIES.iter().position(|t| *t == p) {
            s.actions
                .push(Action::Other(format!("{}{i}", frames::fast::QUALITY_ACT)));
        }
    }
    if let Some(p) = show_menu(f, "strips/fps-menu", &fps_items(s)) {
        if p == KEEP_TIMING {
            crate::shell::dialogs::open_project_settings(s);
            s.dialogs.project.keep_timing = true;
        } else if let Some(rate) = p.strip_suffix(" fps").and_then(|v| v.parse().ok()) {
            s.fps = rate;
        }
    }
}

/// The timeline's zoom: a light knob on a dark track (as the design's range input).
fn zoom_slider(f: &mut Frame, r: Rect, value: &mut f32) {
    let res = act(f, id("strips/zoom"), r);
    let inner = Rect::new(r.x + 7.0, r.y, r.w - 14.0, r.h);
    if res.held {
        let u = ((f.pointer().x - inner.x) / inner.w).clamp(0.0, 1.0);
        *value = (ZOOM_MIN + u * (ZOOM_MAX - ZOOM_MIN)).round();
    }
    let u = ((*value - ZOOM_MIN) / (ZOOM_MAX - ZOOM_MIN)).clamp(0.0, 1.0);
    let cy = r.y + r.h / 2.0;
    put(
        f,
        Quad::rect(inner.x, cy - 2.0, inner.w, 4.0, TRACK).radius(2.0),
    );
    put(
        f,
        Quad::rect(inner.x, cy - 2.0, inner.w * u, 4.0, ON_DARK).radius(2.0),
    );
    let k = if res.held || res.hovered { 16.0 } else { 14.0 };
    let kx = inner.x + inner.w * u;
    put(
        f,
        Quad::rect(kx - k / 2.0, cy - k / 2.0, k, k, ON_DARK).radius(k / 2.0),
    );
}

// ---- Draw: the frame strip ----

fn frame_strip(f: &mut Frame, r: Rect, s: &mut State) {
    let cy = r.y + r.h / 2.0;
    let gap = 8.0;
    let (x0, x1) = (r.x + 12.0, r.right() - 12.0);
    let layer = s
        .layers
        .get(s.active_layer)
        .map_or(String::new(), |l| l.name.clone());
    let ll = text(f, &layer, 13.0, 600, ON_DARK);
    let layer_w = 12.0 + 16.0 + 8.0 + ll.width + 12.0;
    let left_w = layer_w + gap + 40.0;
    let n = s.drawings as usize;
    let cells_w = n as f32 * 44.0 + n.saturating_sub(1) as f32 * 4.0;
    let mid_w = 36.0 + gap + cells_w + gap + 36.0;
    let ds = layer_drawings(s);
    // where the current drawing shows (its first exposure)
    let span = ds.get(s.drawing as usize).and_then(|d| {
        spans(s, s.active_layer)
            .into_iter()
            .find(|c| c.3 == *d)
            .map(|(a, h, ..)| (a + 1, a + h))
    });
    let here = text(f, &format!("Drawing {}", s.drawing + 1), 13.0, 700, ON_DARK);
    let frames_l = span.map(|(a, b)| text(f, &format!(" · frames {a}–{b}"), 13.0, 500, MUTED));
    let new_l = text(f, "New", 13.0, 600, WHITE);
    let new_w = 12.0 + 16.0 + 6.0 + new_l.width + 12.0;
    let info_w = here.width + frames_l.as_ref().map_or(0.0, |l| l.width);
    let right_w = info_w + gap + new_w;
    let (lx, mx, rx) = three(x0, x1, gap, left_w, mid_w, right_w);

    // the layer: a click picks another, a right-click opens its options
    let lr = Rect::new(lx, cy - 18.0, layer_w, 36.0);
    hit(s, "strips/layer", lr);
    let res = pad(f, "strips/layer", lr, RAISED, 10.0);
    icon(f, LAYERS, lr.x + 12.0, cy - 8.0, 16.0, ON_DARK);
    text_at(f, &ll, lr.x + 12.0 + 16.0 + 8.0, cy);
    let pick_items = layer_pick(s);
    menu_button(f, s, "strips/layer-pick", res, &pick_items, lr, r);
    if res.context {
        s.strips.menu_layer = s.active_layer;
        let items = layer_options(s, s.active_layer);
        open_above(f, "strips/layer-options", &items, lr.x, lr.y, r);
    }
    // onion skin
    let or = Rect::new(lx + layer_w + gap, cy - 18.0, 40.0, 36.0);
    hit(s, "strips/onion", or);
    let (bg, fg) = if s.onion {
        (SUN, INK)
    } else {
        (RAISED, ON_DARK)
    };
    let res = pad(f, "strips/onion", or, bg, 10.0);
    onion_icon(f, or.x + 12.0, cy, 16.0, fg);
    onion_button(f, s, res, or);

    // previous, the drawings in this cut, next
    let mut x = mx;
    let pr = Rect::new(x, cy - 18.0, 36.0, 36.0);
    hit(s, "strips/previous-drawing", pr);
    if icon_pad(
        f,
        "strips/previous-drawing",
        pr,
        RAISED,
        PREVIOUS,
        14.0,
        ON_DARK,
    )
    .clicked
    {
        s.actions.push(Action::PreviousDrawing);
    }
    x += 36.0 + gap;
    for i in 0..n {
        let c = Rect::new(x, cy - 18.0, 44.0, 36.0);
        let name = format!("strips/drawing/{i}");
        hit(s, &name, c);
        let res = act(f, id(&name), c);
        let current = i == s.drawing as usize;
        let fill = if res.hovered && !current {
            mix(ON_DARK, INK, 0.08)
        } else {
            ON_DARK
        };
        put(f, Quad::rect(c.x, c.y, c.w, c.h, fill).radius(8.0));
        let d = ds.get(i).copied().unwrap_or(0);
        thumb(f, s.sheet.thumbs.get(&d), d, c.inset(3.0), 6.0);
        if current {
            put(
                f,
                Quad::rect(c.x, c.y, c.w, c.h, alpha(CORAL, 0.0))
                    .radius(8.0)
                    .border(3.0, CORAL),
            );
        }
        // (drawing together: a dot for each person on this drawing, in their colour)
        let on: Vec<[f32; 4]> = s
            .together
            .people
            .iter()
            .filter(|p| {
                d != 0
                    && p.frame_here(s).is_some_and(|n| {
                        s.sheet
                            .tracks
                            .get(s.active_layer)
                            .is_some_and(|t| t.drawing_at(n) == d)
                    })
            })
            .map(|p| p.colour)
            .collect();
        for (k, colour) in on.into_iter().take(4).enumerate() {
            let x = c.right() - 11.0 - k as f32 * 10.0;
            put(
                f,
                Quad::rect(x, c.y + 2.0, 9.0, 9.0, colour)
                    .radius(4.5)
                    .border(1.5, WHITE),
            );
        }
        let nl = text(f, &(i + 1).to_string(), 9.0, 700, INK);
        put(
            f,
            Quad::rect(
                c.x + 3.0,
                c.bottom() - 3.0 - 12.0,
                nl.width + 6.0,
                12.0,
                alpha(ON_DARK, 0.85),
            )
            .radius(4.0),
        );
        text_at(f, &nl, c.x + 6.0, c.bottom() - 9.0);
        if res.clicked && !current {
            s.drawing = i as u32;
            if let Some(fr) = first_frame(s, d) {
                go_to(s, fr);
            }
        }
        // a right-click: its menu (Delete frame)
        if res.context && d != 0 {
            s.strips.menu_strip_drawing = d;
            let items = drawing_menu(i);
            open_above(f, "strips/drawing-menu", &items, c.x, c.y, r);
        }
        x += 44.0 + 4.0;
    }
    x += gap - 4.0;
    let nr = Rect::new(x, cy - 18.0, 36.0, 36.0);
    hit(s, "strips/next-drawing", nr);
    if icon_pad(f, "strips/next-drawing", nr, RAISED, NEXT, 14.0, ON_DARK).clicked {
        s.actions.push(Action::NextDrawing);
    }

    // where you are, and New
    text_at(f, &here, rx, cy);
    if let Some(l) = &frames_l {
        text_at(f, l, rx + here.width, cy);
    }
    let new = Rect::new(rx + info_w + gap, cy - 18.0, new_w, 36.0);
    hit(s, "strips/new-drawing", new);
    let res = pad(f, "strips/new-drawing", new, CORAL, 10.0);
    icon(f, PLUS, new.x + 12.0, cy - 8.0, 16.0, WHITE);
    text_at(f, &new_l, new.x + 12.0 + 16.0 + 6.0, cy);
    if res.clicked {
        s.actions.push(Action::NewDrawing);
    }

    // the menus
    if let Some(p) = show_menu(f, "strips/layer-pick", &layer_pick(s)) {
        if let Some(i) = s.layers.iter().position(|l| l.name == p) {
            s.active_layer = i;
        } else {
            s.actions.push(Action::NewLayer);
        }
    }
    if let Some(p) = show_menu(
        f,
        "strips/layer-options",
        &layer_options(s, s.strips.menu_layer),
    ) {
        layer_option_picked(s, s.strips.menu_layer, &p);
    }
    onion_popup(f, s);
    let d = s.strips.menu_strip_drawing;
    let at = ds.iter().position(|x| *x == d).unwrap_or(0);
    if let Some(p) = show_menu(f, "strips/drawing-menu", &drawing_menu(at))
        && p == DELETE_FRAME
    {
        if s.settings.ask_delete_frame {
            s.strips.delete_ask = Some(d);
            s.strips.delete_dont_ask = false;
        } else {
            delete_drawing(s, d);
        }
    }
}

/// A transition shown on this cut's ruler: its name, its length, and whether it can be
/// dragged (a flash is always 5 frames).
#[derive(Debug, Clone, Copy)]
struct TransHere {
    name: &'static str,
    len: u32,
    drag: bool,
}

/// The transitions on this cut's ends: into the next cut (`out`), from the one before (`inn`).
#[derive(Debug, Clone, Copy, Default)]
struct Transitions {
    out: Option<TransHere>,
    inn: Option<TransHere>,
}

fn transitions_here(s: &State) -> Transitions {
    use frames::cuts::{TRANSITIONS, transition_frames};
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    let fps = s.fps.max(1);
    let of = |c: usize| -> Option<TransHere> {
        let cut = s.cuts.scenes.get(si)?.cuts.get(c)?;
        let kind = cut.transition.as_deref()?;
        let name = TRANSITIONS.iter().find(|t| t.0 == kind)?.1;
        Some(TransHere {
            name,
            len: transition_frames(kind, cut.transition_len, fps),
            drag: kind != "flash",
        })
    };
    let n = s.cuts.open_scene().cuts.len();
    Transitions {
        out: (ci + 1 < n).then(|| of(ci)).flatten(),
        inn: ci.checked_sub(1).and_then(of),
    }
}

/// The transitions' bands at the ruler's foot (half of each on either cut, as they play),
/// the outgoing one's start a handle to drag: wider is longer.
fn transition_bands(
    f: &mut Frame,
    s: &mut State,
    t: &Transitions,
    handle: Option<(u32, f32)>,
    hit_r: Option<Rect>,
    (left, cw, top): (f32, f32, f32),
    clip: [f32; 4],
) {
    const BAND: [f32; 4] = hex(0xB59CFF);
    let y = top + RULER_H - 10.0;
    let band = |f: &mut Frame, x0: f32, x1: f32, label: &str| {
        put(
            f,
            Quad::rect(x0, y, (x1 - x0).max(2.0), 8.0, alpha(BAND, 0.75))
                .radius(4.0)
                .clip(clip),
        );
        let l = text(f, label, 9.0, 700, BAND);
        if x1 - x0 >= l.width + 6.0 {
            // (over the frame numbers: on a backing of its own)
            put(
                f,
                Quad::rect(x0 + 1.0, y - 12.0, l.width + 4.0, 11.0, alpha(INK, 0.92))
                    .radius(3.0)
                    .clip(clip),
            );
            text_at(f, &l, x0 + 3.0, y - 6.0);
        }
    };
    let end = left + s.frames as f32 * cw;
    if let Some(i) = t.inn {
        // (from the cut before: its second half, on this one's first frames)
        let k = if i.drag { i.len - i.len / 2 } else { 3 };
        band(f, left, left + k as f32 * cw, &format!("← {}", i.name));
    }
    if let Some(o) = t.out {
        let n = handle.map_or(o.len, |h| h.0);
        let k = if o.drag { n / 2 } else { 3 };
        band(f, end - k as f32 * cw, end, &format!("{} · {n} →", o.name));
    }
    let (Some((n, x)), Some(r)) = (handle, hit_r) else {
        return;
    };
    let res = act(f, id("strips/transition-length"), r);
    let p = f.pointer();
    if res.held && p.pressed && s.strips.trans_drag.is_none() {
        s.strips.trans_drag = Some((p.x, t.out.map_or(n, |o| o.len)));
    }
    let dragging = s.strips.trans_drag.is_some();
    put(
        f,
        Quad::rect(x - 3.0, y - 2.0, 6.0, 12.0, BAND)
            .radius(3.0)
            .border(
                1.0,
                alpha(ON_DARK, if res.hovered || dragging { 0.95 } else { 0.4 }),
            )
            .clip(clip),
    );
    if res.hovered || dragging {
        f.want_resize_cursor();
    }
    if dragging && !p.down {
        s.strips.trans_drag = None;
        if t.out.is_some_and(|o| o.len != n) {
            s.actions.push(Action::Other(frames::cuts::ops::name(
                frames::cuts::ops::TRANSITION_LEN,
                s.cuts.scene,
                s.cuts.cut,
                &n.to_string(),
            )));
        }
    }
}

/// The ruler's in and out handles: where playback starts and ends (the loop range; faint
/// at the cut's ends while there's none). Dragged along the frames, they set it.
fn in_out(f: &mut Frame, s: &mut State, g: Rect, left: f32, cw: f32, clip: [f32; 4]) {
    if s.frames < 2 {
        return;
    }
    let last = s.frames - 1;
    let (a, b) = s.sheet.loop_range.unwrap_or((0, last));
    let set = s.sheet.loop_range.is_some();
    let p = f.pointer();
    for (is_in, at) in [(true, a), (false, b + 1)] {
        let x = left + at as f32 * cw;
        // (no range yet: only their flags take a press, the frames under them still click)
        let r = Rect::new(x - 6.0, g.y, 12.0, if set { RULER_H } else { HANDLE_FLAG });
        let name = if is_in {
            "strips/loop-in"
        } else {
            "strips/loop-out"
        };
        hit(s, name, r);
        let res = act(f, id(name), r);
        if res.held && p.pressed {
            s.strips.range_drag = Some(is_in);
        }
        let on = set || res.hovered || s.strips.range_drag == Some(is_in);
        let c = alpha(SUN, if on { 1.0 } else { 0.45 });
        put(
            f,
            Quad::rect(x - 1.0, g.y + 2.0, 2.0, RULER_H - 4.0, c).clip(clip),
        );
        let fx = if is_in { x } else { x - 6.0 };
        put(
            f,
            Quad::rect(fx, g.y + 2.0, 6.0, 7.0, c)
                .radius(2.0)
                .clip(clip),
        );
        if res.hovered || s.strips.range_drag == Some(is_in) {
            f.want_resize_cursor();
            f.tooltip(
                id(name),
                if is_in {
                    "In: playback starts here (drag it)"
                } else {
                    "Out: playback ends here (drag it)"
                },
                r,
            );
        }
    }
    if let Some(is_in) = s.strips.range_drag {
        let x = (p.x - left) / cw;
        let (na, nb) = if is_in {
            ((x.floor().max(0.0) as u32).min(b), b)
        } else {
            (a, ((x.round() as i64 - 1).max(a as i64) as u32).min(last))
        };
        // (once a frame: the input pass, not the drawing one)
        if (na, nb) != (a, b) && !drawing() {
            s.actions
                .push(Action::Other(format!("{}{na} {nb}", frames::ops::SET_LOOP)));
        }
        if !p.down {
            s.strips.range_drag = None;
        }
    }
}

/// Where the onion skin's range starts and ends on the ruler (x), while it's on.
fn onion_ends(s: &State, left: f32, cw: f32) -> Option<(f32, f32)> {
    if !s.onion {
        return None;
    }
    let sp = spans(s, s.active_layer);
    let k = sp
        .iter()
        .position(|c| (c.0..c.0 + c.1).contains(&s.frame))?;
    let o = &s.settings.onion;
    let kb = k.saturating_sub(o.before as usize);
    let ka = (k + o.after as usize).min(sp.len() - 1);
    Some((
        left + sp[kb].0 as f32 * cw,
        left + (sp[ka].0 + sp[ka].1) as f32 * cw,
    ))
}

/// The most drawings the onion skin shows each way (the pop-up's sliders).
const ONION_MOST: u32 = 5;

/// The onion skin's range on the ruler (12-21), while it's on: a band from the first drawing
/// it shows before this frame to the end of the last one after (its colours), with a handle
/// at each end: dragged, it shows more or fewer drawings (0–5 each way), as the pop-up's
/// sliders do. On the active layer's drawings.
fn onion_range(f: &mut Frame, s: &mut State, g: Rect, left: f32, cw: f32, clip: [f32; 4]) {
    if !s.onion {
        s.strips.onion_drag = None;
        return;
    }
    let sp = spans(s, s.active_layer);
    let Some(k) = sp.iter().position(|c| (c.0..c.0 + c.1).contains(&s.frame)) else {
        return;
    };
    let o = &s.settings.onion;
    let kb = k.saturating_sub(o.before as usize);
    let ka = (k + o.after as usize).min(sp.len() - 1);
    let x_from = left + sp[kb].0 as f32 * cw;
    let x_now = left + sp[k].0 as f32 * cw;
    let x_now_end = left + (sp[k].0 + sp[k].1) as f32 * cw;
    let x_to = left + (sp[ka].0 + sp[ka].1) as f32 * cw;
    let col = |h: &str, fallback: [f32; 4]| {
        crate::shell::tools::parse_hex(h).map_or(fallback, |c| [c[0], c[1], c[2], 1.0])
    };
    let before_c = col(&o.before_colour, CORAL);
    let after_c = col(&o.after_colour, hex(0x22A05A));
    let y = g.y + RULER_H - 9.0;
    if x_now > x_from {
        put(
            f,
            Quad::rect(x_from, y, x_now - x_from, 3.0, alpha(before_c, 0.75)).clip(clip),
        );
    }
    if x_to > x_now_end {
        put(
            f,
            Quad::rect(x_now_end, y, x_to - x_now_end, 3.0, alpha(after_c, 0.75)).clip(clip),
        );
    }
    let p = f.pointer();
    for (before, x, c) in [(true, x_from, before_c), (false, x_to, after_c)] {
        let name = if before {
            "strips/onion-before"
        } else {
            "strips/onion-after"
        };
        let r = Rect::new(x - 6.0, y - 5.0, 12.0, 13.0);
        hit(s, name, r);
        let res = act(f, id(name), r);
        if res.held && p.pressed && !drawing() {
            s.strips.onion_drag = Some(before);
        }
        let on = res.hovered || s.strips.onion_drag == Some(before);
        put(
            f,
            Quad::rect(x - 4.0, y - 3.0, 8.0, 9.0, c)
                .radius(3.0)
                .border(1.0, alpha(ON_DARK, if on { 0.95 } else { 0.5 }))
                .clip(clip),
        );
        if on {
            f.want_resize_cursor();
            f.tooltip(
                id(name),
                if before {
                    "Onion skin: drawings shown before (drag it)"
                } else {
                    "Onion skin: drawings shown after (drag it)"
                },
                r,
            );
        }
    }
    if let Some(before) = s.strips.onion_drag {
        // the drawing under the pointer: how many drawings from this one
        let at = ((p.x - left) / cw).floor().max(0.0) as u32;
        let j = sp
            .iter()
            .position(|c| (c.0..c.0 + c.1).contains(&at))
            .unwrap_or(if at < sp[0].0 { 0 } else { sp.len() - 1 });
        let n = if before {
            k.saturating_sub(j)
        } else {
            j.saturating_sub(k)
        } as u32;
        if !drawing() {
            let o = &mut s.settings.onion;
            if before {
                o.before = n.min(ONION_MOST);
            } else {
                o.after = n.min(ONION_MOST);
            }
        }
        if !p.down {
            s.strips.onion_drag = None;
        }
    }
}

/// The drawings strip's right-click item.
const DELETE_FRAME: &str = "Delete frame";

fn drawing_menu(i: usize) -> Vec<M> {
    vec![M::Head(format!("Frame {}", i + 1)), item(DELETE_FRAME, "")]
}

/// Every exposure of drawing `d` taken out of the active layer (one step: Ctrl+Z).
fn delete_drawing(s: &mut State, d: u32) {
    s.actions
        .push(Action::Other(format!("{}{d}", ops::DELETE_DRAWING)));
}

/// "Delete frame?", with "Don't ask again" (Settings › General
/// › Ask before deleting a frame turns it back on).
pub fn confirm_delete_frame(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(d) = s.strips.delete_ask else {
        s.strips.delete_was = false;
        return;
    };
    let mut open = true;
    let mut was = s.strips.delete_was;
    let mut answer = None;
    let mut dont = s.strips.delete_dont_ask;
    crate::shell::kit::modal(
        f,
        "dialog/delete-frame",
        &mut open,
        &mut was,
        win,
        (480.0, 0.0),
        "Delete frame?",
        |f| {
            let t = f.theme();
            crate::shell::kit::text(
                f,
                "This drawing goes from the layer, in every frame it shows in. Undo brings it back.",
                15.0,
                crate::shell::kit::subtle(),
                500,
            );
            // "Don't ask again" with its hint, the switch at the right (the design's row)
            let row = f.alloc(0.0, 44.0);
            crate::shell::kit::put_line(
                f,
                "Don’t ask again",
                row.x,
                row.y + 2.0,
                14.0,
                t.ink,
                600,
                None,
            );
            crate::shell::kit::put_line(
                f,
                "Settings › General turns it back on.",
                row.x,
                row.y + 23.0,
                13.0,
                crate::shell::kit::subtle(),
                500,
                Some(row.w - 64.0),
            );
            crate::shell::kit::switch(
                f,
                "delete-frame/dont-ask",
                Rect::new(row.right() - 51.0, row.y, 51.0, row.h),
                &mut dont,
            );
            match crate::shell::kit::footer(
                f,
                &[
                    ("delete-frame/no", "Cancel", krayumi_ui::ui::Kind::Secondary),
                    (
                        "delete-frame/yes",
                        "Delete",
                        krayumi_ui::ui::Kind::Secondary,
                    ),
                ],
            ) {
                Some(0) => answer = Some(false),
                Some(_) => answer = Some(true),
                None => {}
            }
        },
    );
    s.strips.delete_was = was;
    s.strips.delete_dont_ask = dont;
    if !open || answer.is_some() {
        s.strips.delete_ask = None;
        s.strips.delete_was = false;
        if answer == Some(true) {
            if dont {
                s.settings.ask_delete_frame = false;
            }
            delete_drawing(s, d);
        }
    }
}

/// Go to a frame: at once in the state (what the strips show follows it in this pass),
/// and for the engine (which shows that frame's drawings).
fn go_to(s: &mut State, frame: u32) {
    s.frame = frame.min(s.frames.saturating_sub(1));
    s.actions.push(Action::GoToFrame(s.frame));
    frames::derive(s);
}

/// The active layer's drawings, in the order they first show.
fn layer_drawings(s: &State) -> Vec<u32> {
    s.sheet
        .tracks
        .get(s.active_layer)
        .map(|t| t.drawings())
        .unwrap_or_default()
}

/// The first frame a drawing of the active layer shows on.
fn first_frame(s: &State, d: u32) -> Option<u32> {
    s.sheet.tracks.get(s.active_layer)?.first_frame_of(d)
}

fn layer_pick(s: &State) -> Vec<M> {
    let mut v = vec![M::Head("Layer".into())];
    v.extend(
        s.layers
            .iter()
            .enumerate()
            .map(|(i, l)| item(&l.name, check(i == s.active_layer))),
    );
    v.push(M::Sep);
    v.push(item("New layer", ""));
    v
}

// ---- Colour: the drawings to colour ----

fn status_of(c: ColourStatus) -> (&'static str, [f32; 4]) {
    match c {
        ColourStatus::ToDo => ("To do", MUTED),
        ColourStatus::Flatted => ("Flatted", SUN),
        ColourStatus::Done => ("Done", LEAF),
    }
}

fn to_colour(f: &mut Frame, r: Rect, s: &mut State) {
    let (x0, x1) = (r.x + 12.0, r.right() - 12.0);
    // the head: where, how far along, the progress bar, a hint
    let cy = r.y + 10.0 + 9.0;
    let layer = s
        .layers
        .get(s.active_layer)
        .map_or(String::new(), |l| l.name.clone());
    let cut = s.cut_name.clone();
    let title = text(f, &format!("{cut} · {layer} layer"), 13.0, 700, ON_DARK);
    text_at(f, &title, x0, cy);
    let total = s.to_colour.len();
    let done = s
        .to_colour
        .iter()
        .filter(|c| **c == ColourStatus::Done)
        .count();
    let count = text(
        f,
        &format!("{done} of {total} drawings coloured"),
        12.0,
        500,
        MUTED,
    );
    let mut x = x0 + title.width + 10.0;
    text_at(f, &count, x, cy);
    x += count.width + 10.0;
    put(f, Quad::rect(x, cy - 3.0, 140.0, 6.0, TRACK).radius(3.0));
    let u = if total == 0 {
        0.0
    } else {
        done as f32 / total as f32
    };
    if u > 0.0 {
        put(
            f,
            Quad::rect(x, cy - 3.0, 140.0 * u, 6.0, LEAF)
                .radius(3.0)
                .clip([x, cy - 3.0, x + 140.0, cy + 3.0]),
        );
    }
    hit(s, "strips/progress", Rect::new(x, cy - 3.0, 140.0 * u, 6.0));
    let hint = text(
        f,
        "Right-click a drawing to copy its colours to the next ones",
        11.0,
        500,
        MUTED,
    );
    if x + 140.0 + 20.0 + hint.width <= x1 {
        text_at(f, &hint, x1 - hint.width, cy);
    }

    // the drawings, as cards
    let top = r.y + 10.0 + 18.0 + 8.0;
    let card_h = (r.bottom() - 10.0 - top).max(60.0);
    let thumb_h = (card_h - 2.0 * 2.0 - 2.0 * 6.0 - 6.0 - 16.0).clamp(24.0, 56.0);
    // "Drawing 4" on every card, or just "4" on every card when a status needs the room
    let widest = (0..total)
        .map(|i| text(f, status_of(s.to_colour[i]).0, 11.0, 500, MUTED).width)
        .fold(0.0, f32::max);
    let name_w = text(f, &format!("Drawing {total}"), 12.0, 600, ON_DARK).width;
    let full_names = name_w + 4.0 + 12.0 + widest <= 104.0;
    let ds = layer_drawings(s);
    let mut x = x0;
    for i in 0..total {
        if x + 120.0 > x1 {
            break;
        }
        let c = Rect::new(x, top, 120.0, card_h);
        let name = format!("strips/card/{i}");
        hit(s, &name, c);
        let res = act(f, id(&name), c);
        let current = i == s.drawing as usize;
        let fill = if res.hovered {
            mix(TRAY_OPEN, ON_DARK, 0.06)
        } else {
            TRAY_OPEN
        };
        put(
            f,
            Quad::rect(c.x, c.y, c.w, c.h, fill)
                .radius(12.0)
                .border(2.0, if current { CORAL } else { alpha(CORAL, 0.0) }),
        );
        let th = Rect::new(c.x + 8.0, c.y + 8.0, 104.0, thumb_h);
        let d = ds.get(i).copied().unwrap_or(0);
        thumb(f, s.sheet.thumbs.get(&d), d, th, 8.0);
        let ly = th.bottom() + 6.0 + 8.0;
        let (st, sc) = status_of(s.to_colour[i]);
        let sl = text(f, st, 11.0, 500, sc);
        let sx = c.right() - 8.0 - sl.width;
        text_at(f, &sl, sx, ly);
        let label = if full_names {
            format!("Drawing {}", i + 1)
        } else {
            (i + 1).to_string()
        };
        let nl = text(f, &label, 12.0, 600, ON_DARK);
        text_at(f, &nl, c.x + 8.0, ly);
        put(
            f,
            Quad::rect(sx - 4.0 - 8.0, ly - 4.0, 8.0, 8.0, sc).radius(4.0),
        );
        if res.clicked && !current {
            s.drawing = i as u32;
            if let Some(fr) = first_frame(s, d) {
                go_to(s, fr);
            }
        }
        if res.context {
            s.strips.menu_drawing = i;
            let items = card_menu(s, i);
            let p = f.pointer();
            open_above(f, "strips/card-menu", &items, p.x, p.y, r);
        }
        x += 120.0 + 8.0;
    }
    let items = card_menu(s, s.strips.menu_drawing);
    if let Some(p) = show_menu(f, "strips/card-menu", &items) {
        let i = s.strips.menu_drawing;
        let set = match p.as_str() {
            "Mark as to do" => Some(ColourStatus::ToDo),
            "Mark as flatted" => Some(ColourStatus::Flatted),
            "Mark as done" => Some(ColourStatus::Done),
            _ => None,
        };
        match (set, s.to_colour.get_mut(i), ds.get(i)) {
            (Some(st), Some(c), Some(d)) => {
                *c = st;
                s.sheet.status.insert(*d, st);
            }
            _ => s.actions.push(Action::Other(p)),
        }
    }
}

fn card_menu(s: &State, i: usize) -> Vec<M> {
    let st = s.to_colour.get(i).copied().unwrap_or(ColourStatus::ToDo);
    vec![
        M::Head(format!("Drawing {}", i + 1)),
        item("Copy its colours to the next ones", ""),
        M::Sep,
        item("Mark as to do", check(st == ColourStatus::ToDo)),
        item("Mark as flatted", check(st == ColourStatus::Flatted)),
        item("Mark as done", check(st == ColourStatus::Done)),
    ]
}

// ---- Review: the review player ----

fn time(secs: f32) -> String {
    let m = (secs / 60.0).floor();
    format!("{}:{:05.2}", m as u32, secs - m * 60.0)
}

fn review_player(f: &mut Frame, r: Rect, s: &mut State) {
    let (x0, x1) = (r.x + 14.0, r.right() - 14.0);
    let top = r.y + ((r.h - (28.0 + 10.0 + 36.0)) / 2.0).max(10.0);
    let frames = s.frames.max(1);
    let at = |fr: u32| x0 + (x1 - x0) * ((fr + 1) as f32 / frames as f32).clamp(0.0, 1.0);

    // the scrub track: dragging goes to the frame under the pointer
    let track = Rect::new(x0, top, x1 - x0, 28.0);
    hit(s, "strips/scrub", track);
    let res = act(f, id("strips/scrub"), track);
    f.describe("strips/scrub", krayumi_ui::a11y::Role::Slider, "Frame");
    if let Some(n) = f.node(id("strips/scrub")) {
        n.range = Some([s.frame as f32 + 1.0, 1.0, frames as f32]);
        n.focusable = false;
    }
    if res.held {
        let u = ((f.pointer().x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        let fr = ((u * frames as f32).round() as u32).saturating_sub(1);
        if s.strips.scrub_last != Some(fr) && fr != s.frame {
            s.actions.push(Action::GoToFrame(fr));
        }
        s.strips.scrub_last = Some(fr);
    } else {
        s.strips.scrub_last = None;
    }
    put(
        f,
        Quad::rect(x0, top + 11.0, x1 - x0, 6.0, TRACK).radius(3.0),
    );
    let px = at(s.frame);
    put(
        f,
        Quad::rect(x0, top + 11.0, px - x0, 6.0, CORAL).radius(3.0),
    );
    // the notes, then the knob over them (as the design)
    for n in &s.notes {
        let mx = at(n.frame);
        // a pin: round but for its bottom-left corner
        put(f, Quad::rect(mx - 9.0, top, 18.0, 18.0, INK).radius(9.0));
        put(
            f,
            Quad::rect(mx - 9.0, top + 9.0, 9.0, 9.0, INK).radius(3.0),
        );
        put(
            f,
            Quad::rect(mx - 7.0, top + 2.0, 14.0, 14.0, n.colour).radius(7.0),
        );
        put(
            f,
            Quad::rect(mx - 7.0, top + 9.0, 7.0, 7.0, n.colour).radius(2.0),
        );
    }

    put(
        f,
        Quad::rect(px - 11.0, top + 3.0, 22.0, 22.0, CORAL).radius(11.0),
    );
    put(
        f,
        Quad::rect(px - 8.0, top + 6.0, 16.0, 16.0, WHITE).radius(8.0),
    );
    // previous note, Play, next note, the time; asking for changes, approving
    let cy = top + 28.0 + 10.0 + 18.0;
    let mut x = x0;
    let pr = Rect::new(x, cy - 18.0, 36.0, 36.0);
    hit(s, "strips/previous-note", pr);
    if icon_pad(
        f,
        "strips/previous-note",
        pr,
        RAISED,
        PREVIOUS,
        14.0,
        ON_DARK,
    )
    .clicked
        && let Some(fr) = s
            .notes
            .iter()
            .map(|n| n.frame)
            .filter(|fr| *fr < s.frame)
            .max()
    {
        s.actions.push(Action::GoToFrame(fr));
    }
    x += 36.0 + 8.0;
    let play = Rect::new(x, cy - 18.0, 52.0, 36.0);
    hit(s, "strips/play", play);
    let play_icon = if s.playing { PAUSE } else { PLAY };
    let res = pad(f, "strips/play", play, CORAL, 10.0);
    icon_in(f, play_icon, play, 15.0, WHITE);
    if res.clicked {
        s.actions.push(if s.playing {
            Action::Stop
        } else {
            Action::Play
        });
    }
    x += 52.0 + 8.0;
    let nr = Rect::new(x, cy - 18.0, 36.0, 36.0);
    hit(s, "strips/next-note", nr);
    if icon_pad(f, "strips/next-note", nr, RAISED, NEXT, 14.0, ON_DARK).clicked
        && let Some(fr) = s
            .notes
            .iter()
            .map(|n| n.frame)
            .filter(|fr| *fr > s.frame)
            .min()
    {
        s.actions.push(Action::GoToFrame(fr));
    }
    x += 36.0 + 8.0;
    let fps = s.fps.max(1) as f32;
    let now = text(f, &time(s.frame as f32 / fps), 13.0, 700, ON_DARK);
    let rest = text(
        f,
        &format!(" / {} · frame {}", time(s.frames as f32 / fps), s.frame + 1),
        13.0,
        500,
        MUTED,
    );
    text_at(f, &now, x + 8.0, cy);
    text_at(f, &rest, x + 8.0 + now.width, cy);
    let info_end = x + 8.0 + now.width + rest.width + 8.0;

    // (approved: the same button takes it back)
    let approved = shots::approved(s);
    let (word, ink) = if approved {
        ("Take back approval", ON_DARK)
    } else {
        ("Approve cut", INK)
    };
    let approve_l = text(f, word, 13.0, 700, ink);
    let ask_l = text(f, "Ask for changes", 13.0, 600, ON_DARK);
    let aw = approve_l.width + 28.0;
    let kw = ask_l.width + 28.0;
    let ar = Rect::new(x1 - aw, cy - 18.0, aw, 36.0);
    let kr = Rect::new(ar.x - 8.0 - kw, cy - 18.0, kw, 36.0);
    hit(s, "strips/approve", ar);
    hit(s, "strips/ask", kr);
    if pad(f, "strips/ask", kr, RAISED, 10.0).clicked {
        s.actions.push(Action::Other(shots::ASK.into()));
    }
    text_at(f, &ask_l, kr.x + 14.0, cy);
    let fill = if approved { RAISED } else { LEAF };
    if pad(f, "strips/approve", ar, fill, 10.0).clicked {
        s.actions.push(Action::Other(
            if approved {
                shots::REOPEN
            } else {
                shots::APPROVE
            }
            .into(),
        ));
    }
    text_at(f, &approve_l, ar.x + 14.0, cy);
    let hint = text(
        f,
        "Right-click the player to play once, loop or ping-pong",
        11.0,
        500,
        MUTED,
    );
    if info_end + 16.0 + hint.width <= kr.x - 8.0 {
        text_at(f, &hint, kr.x - 8.0 - hint.width, cy);
    }
    // a right-click anywhere on the player: once, loop or ping-pong
    let p = f.pointer();
    if !drawing() && p.context && p.inside && r.contains(p.x, p.y) && !f.is_open_any() {
        open_above(f, "strips/player-menu", &player_menu(s), p.x, p.y, r);
    }
    if let Some(p) = show_menu(f, "strips/player-menu", &player_menu(s))
        && let Some(i) = PLAY_MODES.iter().position(|t| *t == p)
    {
        s.strips.play_mode = i;
    }
}

fn player_menu(s: &State) -> Vec<M> {
    let mut v = vec![M::Head("Play".into())];
    v.extend(
        PLAY_MODES
            .iter()
            .enumerate()
            .map(|(i, t)| item(t, check(s.strips.play_mode == i))),
    );
    v
}

/// Whether any of the strips' menus is open (the pointer is theirs then).
trait OpenAny {
    fn is_open_any(&self) -> bool;
}

impl OpenAny for Frame<'_> {
    fn is_open_any(&self) -> bool {
        [
            "strips/layer-options",
            "strips/frame",
            "strips/ruler-menu",
            "strips/onion-pop",
            PERSON_MENU,
            "strips/drawing-menu",
            "strips/show-menu",
            "strips/stage-menu",
            "strips/play-menu",
            "strips/fps-menu",
            "strips/layer-pick",
            "strips/card-menu",
            "strips/player-menu",
        ]
        .iter()
        .any(|m| self.is_open(m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::layout;
    use krayumi_gpu::{Error, Gpu, Renderer2d};
    use krayumi_ui::ui::Ui;

    /// The strip alone, at the design's 1440 × 900, with simulated input.
    struct H {
        ui: Ui,
        r: Renderer2d,
        _gpu: Gpu,
        s: State,
    }

    impl H {
        fn new(ws: Workspace) -> Option<H> {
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
            // (trays open at once; their slide has a check of its own)
            s.strips.tray_secs = 0.0;
            let mut h = H {
                ui,
                r,
                _gpu: gpu,
                s,
            };
            h.pass();
            Some(h)
        }
        fn strip(&self) -> Rect {
            // (moved by hand: where the canvas-first interface puts it)
            if self.s.settings.layout.strip_at.is_some() {
                return crate::shell::corners::regions(
                    1440.0,
                    900.0,
                    self.s.workspace,
                    &self.s.settings.layout,
                )
                .strip;
            }
            layout::regions(1440.0, 900.0, self.s.workspace).strip
        }
        /// A pass; whether it drew anything.
        fn pass(&mut self) -> bool {
            let strip = self.strip();
            let s = &mut self.s;
            self.ui
                .pass(&mut self.r, 1440.0, 900.0, |f| build(f, strip, s))
                .is_some()
        }
        fn at(&self, name: &str) -> Rect {
            *self
                .s
                .strips
                .hits
                .get(name)
                .unwrap_or_else(|| panic!("no {name} in this pass"))
        }
        fn has(&self, name: &str) -> bool {
            self.s.strips.hits.contains_key(name)
        }
        fn click_at(&mut self, x: f32, y: f32) {
            self.ui.pointer_moved(x, y);
            self.pass();
            self.ui.pointer_button(true);
            self.pass();
            self.ui.pointer_button(false);
            self.pass();
        }
        fn click(&mut self, name: &str) {
            let r = self.at(name);
            self.click_at(r.x + r.w / 2.0, r.y + r.h / 2.0);
        }
        fn right_click(&mut self, name: &str) {
            let r = self.at(name);
            self.ui.pointer_moved(r.x + r.w / 2.0, r.y + r.h / 2.0);
            self.pass();
            self.ui.pointer_context();
            self.pass();
            self.pass();
        }
        /// Click item `index` (counting heads and separators) of a menu opened above
        /// (`x`, `y`) with `items`.
        /// Item `index` of the open menu `items` clicked, where the menu shows it once it
        /// has finished growing in.
        fn pick(&mut self, items: &[M], _x: f32, _y: f32, index: usize) {
            let M::Item(text, _) = &items[index] else {
                panic!("an item to pick");
            };
            let end = format!("/text/{text}");
            krayumi_ui::ui::keep_names(true);
            let find = |h: &mut Self| {
                h.pass();
                h.ui.named_rects()
                    .into_iter()
                    .find(|(n, _)| n.ends_with(&end))
                    .map(|(_, r)| r)
            };
            let mut at = find(self);
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                let now = find(self);
                if now == at {
                    break;
                }
                at = now;
            }
            krayumi_ui::ui::keep_names(false);
            let r = at.unwrap_or_else(|| panic!("{text} in the open menu"));
            self.click_at(r.x + 30.0, r.y + r.h / 2.0);
        }
        /// With `PP_SAVE` set (a folder), what's on screen as a PPM there.
        fn save(&mut self, name: &str) {
            let Ok(dir) = std::env::var("PP_SAVE") else {
                return;
            };
            let frame = krayumi_gpu::FrameImage::offscreen(&self._gpu, 1440, 900).unwrap();
            self.r
                .draw(&self._gpu, &frame, self.ui.theme.paper, self.ui.shown())
                .unwrap();
            let px = self._gpu.read_back(&frame).unwrap();
            let mut ppm = format!("P6\n{} {}\n255\n", frame.width, frame.height).into_bytes();
            ppm.extend(px.chunks(4).flat_map(|p| [p[2], p[1], p[0]]));
            std::fs::write(format!("{dir}/{name}.ppm"), ppm).unwrap();
        }
        fn take(&mut self) -> Vec<Action> {
            std::mem::take(&mut self.s.actions)
        }
        /// Away from everything, then idle: nothing more to draw.
        fn settles(&mut self) -> bool {
            self.ui.pointer_moved(4.0, 4.0);
            self.pass();
            !self.pass() && !self.pass()
        }
    }

    #[test]
    fn a_right_click_on_a_frame_deletes_it_asking_first_unless_told_not_to() {
        let Some(mut h) = H::new(Workspace::Draw) else {
            return;
        };
        let ds = layer_drawings(&h.s);
        assert!(ds.len() > 2);
        let c = h.at("strips/drawing/1");
        h.right_click("strips/drawing/1");
        let items = drawing_menu(1);
        h.pick(&items, c.x, c.y, 1);
        // asked first: nothing deleted yet
        assert_eq!(h.s.strips.delete_ask, Some(ds[1]));
        assert!(
            !h.take()
                .iter()
                .any(|a| matches!(a, Action::Other(n) if n.starts_with(ops::DELETE_DRAWING)))
        );
        // "Don't ask me again" off in Settings: it goes at once
        h.s.strips.delete_ask = None;
        h.s.settings.ask_delete_frame = false;
        h.right_click("strips/drawing/1");
        h.pick(&items, c.x, c.y, 1);
        assert_eq!(h.s.strips.delete_ask, None);
        let want = format!("{}{}", ops::DELETE_DRAWING, ds[1]);
        assert!(h.take().iter().any(|a| *a == Action::Other(want.clone())));
    }

    #[test]
    fn trays_open_pick_fold_back_and_stay_one_at_a_time() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        assert_eq!(h.s.strips.open_tray, None);
        assert!(!h.has("strips/tray/Scene/New scene"), "closed: no options");
        h.click("strips/tray/Scene");
        assert_eq!(h.s.strips.open_tray, Some(0), "the icon opened its tray");
        assert!(h.has("strips/tray/Scene/New scene"), "its options show");
        // another tray: the first folds back
        h.click("strips/tray/Hold");
        assert_eq!(h.s.strips.open_tray, Some(3), "only one tray at a time");
        assert!(!h.has("strips/tray/Scene/New scene"));
        assert!(h.has("strips/tray/Hold/Hold on 1s"));
        h.save("strips-tray-open");
        // picking: it's done, it becomes the tray's icon, the tray folds back
        h.click("strips/tray/Hold/Hold on 1s");
        assert_eq!(h.s.strips.picked[3], 0);
        assert_eq!(h.s.strips.open_tray, None, "picking folded it back");
        assert!(!h.has("strips/tray/Hold/Hold on 1s"));
        assert_eq!(h.take(), vec![Action::Other("Hold on 1s".into())]);
        // New drawing from the New tray
        h.click("strips/tray/New");
        h.click("strips/tray/New/Duplicate drawing");
        assert_eq!(h.s.strips.picked[2], 1);
        h.click("strips/tray/New");
        h.click("strips/tray/New/New drawing");
        assert_eq!(
            h.take(),
            vec![
                Action::Other("Duplicate drawing".into()),
                Action::NewDrawing
            ]
        );
        // + New beside the trays: a new drawing in one click
        h.click("strips/new-drawing");
        assert_eq!(h.take(), vec![Action::NewDrawing]);
        h.save("strips-animate-new");
        // tapping the icon again closes it without changing anything
        h.click("strips/tray/Frames");
        assert_eq!(h.s.strips.open_tray, Some(5));
        h.click("strips/tray/Frames");
        assert_eq!(h.s.strips.open_tray, None);
        assert_eq!(h.s.strips.picked[5], 0);
        assert!(h.take().is_empty());
        assert!(h.settles(), "idle draws nothing");
    }

    #[test]
    fn shift_click_picks_frames_and_the_frame_keys_ask_for_their_tools() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        // a plain click on a cel: no range
        h.click("strips/cel/1/0");
        assert_eq!(h.s.strips.range, None);
        let from = h.s.frame;
        // Shift+click on a later cel: from the playhead to the frame clicked
        h.ui.set_mods(krayumi_ui::ui::Held {
            shift: true,
            ..Default::default()
        });
        let r = h.at("strips/cel/1/2");
        h.click_at(r.x + 2.0, r.y + r.h / 2.0);
        h.ui.set_mods(Default::default());
        let (layer, picked) = h.s.strips.range.expect("picked");
        assert_eq!(layer, 1);
        assert_eq!(picked.from, from);
        assert!(picked.to > picked.from, "{picked:?}");
        h.take();
        // the cel menu says so; the frame tools are there
        h.right_click("strips/cel/1/2");
        let items = frame_menu(&h.s, 1, 2);
        assert!(
            matches!(&items[0], M::Head(t) if t.starts_with("Frames ")),
            "{:?}",
            items[0]
        );
        for name in [
            ops::DUPLICATE_FRAMES,
            ops::REVERSE,
            ops::CYCLE[0],
            ops::CYCLE_BACK,
        ] {
            assert!(
                items
                    .iter()
                    .any(|m| matches!(m, M::Item(n, ..) if n == name)),
                "{name} in the menu"
            );
        }
        h.ui.pointer_moved(4.0, 4.0);
        h.ui.key(krayumi_ui::ui::Key {
            name: "Escape".into(),
            text: None,
            ctrl: false,
            shift: false,
            alt: false,
        });
        h.pass();
        h.pass();
        // Alt+C, Alt+V, Shift+D
        let key = |h: &mut H, name: &str, shift: bool, alt: bool| {
            h.ui.key(krayumi_ui::ui::Key {
                name: name.into(),
                text: None,
                ctrl: false,
                shift,
                alt,
            });
            h.pass();
        };
        h.take();
        key(&mut h, "i", false, true);
        key(&mut h, "o", false, true);
        key(&mut h, "c", false, true);
        key(&mut h, "v", false, true);
        key(&mut h, "D", true, false);
        assert_eq!(
            h.take(),
            vec![
                Action::Other(ops::LOOP_FROM.into()),
                Action::Other(ops::LOOP_TO.into()),
                Action::Other(ops::COPY_FRAMES.into()),
                Action::Other(ops::PASTE_FRAMES.into()),
                Action::Other(ops::DUPLICATE_FRAMES.into()),
            ]
        );
        // Shift+K: the next mark for the drawing here
        let here = h.s.sheet.tracks[h.s.active_layer]
            .at(h.s.frame)
            .map(|(i, _)| h.s.sheet.tracks[h.s.active_layer].cels[i]);
        key(&mut h, "K", true, false);
        if let Some(c) = here.filter(|c| c.drawing != 0) {
            let want = match c.mark {
                Mark::None => ops::KEY,
                Mark::Key => ops::BREAKDOWN,
                Mark::Breakdown => ops::IN_BETWEEN,
                Mark::InBetween => ops::CLEAR_MARK,
            };
            assert_eq!(h.take(), vec![Action::Other(want.into())]);
        }
        // Shift+M: a marker here
        h.take();
        key(&mut h, "M", true, false);
        assert_eq!(h.take(), vec![Action::Other(ops::MARKER.into())]);
        // Escape lets the picked frames go
        h.s.strips.range = Some((1, frames::FrameRange { from: 0, to: 3 }));
        key(&mut h, "Escape", false, false);
        assert_eq!(h.s.strips.range, None);
    }

    #[test]
    fn a_tray_slides_open_and_folds_back() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        h.s.strips.tray_secs = TRAY_SECS;
        let folded = h.s.strips.tray_p;
        h.click("strips/tray/Hold");
        // just after: on its way, the trays right of it still moving
        let p = h.s.strips.tray_p[3];
        assert!(p > 0.0 && p < 1.0, "sliding open: {p}");
        assert!(h.ui.next_pass_at().is_some(), "more passes asked for");
        std::thread::sleep(std::time::Duration::from_millis(250));
        h.pass();
        assert_eq!(h.s.strips.tray_p[3], 1.0, "open");
        assert!(h.has("strips/tray/Hold/Hold on 1s"));
        h.save("strips-tray-slid-open");
        // folded back the same way
        h.click("strips/tray/Hold");
        let p = h.s.strips.tray_p[3];
        assert!(p > 0.0 && p < 1.0, "folding back: {p}");
        assert!(
            !h.has("strips/tray/Hold/Hold on 1s"),
            "its options no longer picked"
        );
        std::thread::sleep(std::time::Duration::from_millis(250));
        h.pass();
        assert_eq!(h.s.strips.tray_p, folded);
    }

    #[test]
    fn a_cels_edge_shows_the_resize_arrows_and_a_pen_press_drags_it() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        let r = h.at("strips/cel/1/1");
        let hold0 = spans(&h.s, 1)[1].1;
        let cw = h.s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
        let y = r.y + r.h / 2.0;
        // its middle: the arrow; its edge: the left-right arrows
        h.ui.pointer_moved(r.x + r.w / 2.0, y);
        h.pass();
        assert!(!h.ui.resize_cursor());
        h.ui.pointer_moved(r.right() - 3.0, y);
        h.pass();
        assert!(h.ui.resize_cursor(), "the edge's arrows");
        h.ui.pointer_moved(r.x + r.w / 2.0, y);
        h.pass();
        // a pen comes down on the edge: the move and the press in one pass
        h.ui.pointer_moved(r.right() - 3.0, y);
        h.ui.pointer_button(true);
        h.pass();
        h.take();
        assert!(h.s.strips.dragging_cel(), "dragged from the edge");
        h.ui.pointer_moved(r.right() - 3.0 + 3.0 * cw, y);
        h.pass();
        assert!(h.ui.resize_cursor(), "the arrows while dragging");
        assert_eq!(
            h.take(),
            vec![Action::Other(format!("{}1 {}", ops::SET_HOLD, hold0 + 3))],
        );
        h.ui.pointer_button(false);
        h.pass();
        assert!(!h.s.strips.dragging_cel());
    }

    /// Zoomed all the way out, a one- or two-frame cel is narrower than two grips: its last
    /// third is its grip (the arrows there, a drag sets its hold), the rest still moves it
    /// (the whole cel was a grip: a short cel couldn't be moved, and showed no grip).
    #[test]
    fn a_short_cel_zoomed_out_still_moves_and_its_edge_still_sizes() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        h.s.frame_width = ZOOM_MIN;
        // (a cel two frames long)
        h.s.sheet.tracks[1].cels[1].hold = 2;
        assert_eq!(spans(&h.s, 1)[1].1, 2);
        h.pass();
        h.pass();
        let r = h.at("strips/cel/1/1");
        let hold0 = spans(&h.s, 1)[1].1;
        assert!(r.w < 2.0 * EDGE + 20.0, "a short cel: {r:?}");
        let y = r.y + r.h / 2.0;
        h.ui.pointer_moved(r.right() - 1.0, y);
        h.pass();
        assert!(h.ui.resize_cursor(), "its edge's arrows");
        h.ui.pointer_moved(r.x + 1.0, y);
        h.pass();
        assert!(!h.ui.resize_cursor(), "its left: no arrows");
        // its edge dragged: the hold
        h.ui.pointer_moved(r.right() - 1.0, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.take();
        h.ui.pointer_moved(r.right() - 1.0 + 2.0 * ZOOM_MIN, y);
        h.pass();
        assert_eq!(
            h.take(),
            vec![Action::Other(format!("{}1 {}", ops::SET_HOLD, hold0 + 2))],
        );
        h.ui.pointer_button(false);
        h.pass();
        h.take();
        // its left part dragged: it moves (not its hold)
        let r = h.at("strips/cel/1/1");
        h.ui.pointer_moved(r.x + 1.0, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.take();
        assert!(
            h.s.strips.cel_drag.is_some_and(|d| !d.hold),
            "a move, not a hold"
        );
        h.ui.pointer_button(false);
        h.pass();
        h.take();
    }

    #[test]
    fn a_cel_being_moved_shows_its_lifted_copy_and_where_it_lands() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        let r = h.at("strips/cel/1/0");
        let cw = h.s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
        let (x, y) = (r.x + 2.0, r.y + r.h / 2.0);
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.take();
        let still = h.ui.shown().len();
        // dragged three frames on: the slot, its bar, a shadow and the lifted copy show
        h.ui.pointer_moved(x + 3.0 * cw, y);
        h.pass();
        assert!(h.s.strips.cel_drag.is_some_and(|d| !d.hold && d.by == 3));
        assert!(
            h.ui.shown().len() >= still + 4,
            "the drag shows: {} quads, {still} before",
            h.ui.shown().len()
        );
        // let go: gone again
        h.ui.pointer_button(false);
        h.pass();
        h.take();
        h.pass();
        assert!(h.ui.shown().len() < still + 4);
    }

    #[test]
    fn ctrl_click_picks_cels_to_hold_and_move_together() {
        use krayumi_ui::ui::{Held, Key};
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        let click = |h: &mut H, name: &str| {
            let r = h.at(name);
            h.ui.pointer_moved(r.x + 3.0, r.y + r.h / 2.0);
            h.pass();
            h.ui.pointer_button(true);
            h.pass();
            h.ui.pointer_button(false);
            h.pass();
        };
        // Ctrl+click layer 1's first and third cels
        h.ui.set_mods(Held {
            ctrl: true,
            ..Held::default()
        });
        click(&mut h, "strips/cel/1/0");
        click(&mut h, "strips/cel/1/2");
        h.ui.set_mods(Held::default());
        assert_eq!(picked_cels(&h.s, 1), vec![0, 2]);
        h.take();
        // F5: each picked one a frame longer, one step
        let holds: Vec<u32> = h.s.sheet.tracks[1].cels.iter().map(|c| c.hold).collect();
        h.ui.key(Key {
            name: "F5".into(),
            text: None,
            ctrl: false,
            shift: false,
            alt: false,
        });
        h.pass();
        assert_eq!(
            h.take(),
            vec![Action::Other(format!(
                "{}0:{} 2:{}",
                ops::SET_HOLDS,
                holds[0] + 1,
                holds[2] + 1
            ))]
        );
        // dragged by the first, to the end: the block moves together, still picked
        let r = h.at("strips/cel/1/0");
        let cw = h.s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
        let (x, y) = (r.x + 3.0, r.y + r.h / 2.0);
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        let total: u32 = h.s.sheet.tracks[1].cels.iter().map(|c| c.hold).sum();
        h.ui.pointer_moved(x + total as f32 * cw, y);
        h.pass();
        h.ui.pointer_button(false);
        h.pass();
        let acts = h.take();
        // (let go past the row's end: on that very frame, a gap before it, 12-21)
        let Some(Action::Other(a)) = acts.last() else {
            panic!("{acts:?}");
        };
        let by: i64 = a
            .strip_prefix(ops::MOVE_CELS_BY)
            .and_then(|r| r.split_whitespace().next())
            .and_then(|b| b.parse().ok())
            .unwrap_or_else(|| panic!("{acts:?}"));
        assert!(a.ends_with(" 0 2"), "{a}");
        let mut after = h.s.sheet.tracks[1].clone();
        let now = after.move_cels_by(&[0, 2], by);
        assert_eq!(
            h.s.strips.picks.as_ref().map(|p| p.1.clone()),
            Some(now),
            "still picked, in their new places"
        );
    }

    #[test]
    fn the_rulers_in_and_out_handles_drag_the_loop_range() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        h.s.sheet.loop_range = None;
        h.pass();
        let cw = h.s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
        // the in handle at the cut's start, dragged four frames on
        let r = h.at("strips/loop-in");
        let (x, y) = (r.x + r.w / 2.0, r.y + 4.0);
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.take();
        h.ui.pointer_moved(x + 4.0 * cw + cw / 2.0, y);
        h.pass();
        let acts = h.take();
        let last = h.s.frames - 1;
        assert_eq!(
            acts,
            vec![Action::Other(format!("{}4 {last}", ops::SET_LOOP))],
            "once, from frame 5"
        );
        h.ui.pointer_button(false);
        h.pass();
        h.take();
        assert!(h.s.strips.range_drag.is_none());
    }

    #[test]
    fn cels_are_dragged_by_their_edge_or_whole_and_the_ruler_scrubs() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        // layer 1's second drawing: its right edge dragged two frames right
        let r = h.at("strips/cel/1/1");
        let hold0 = spans(&h.s, 1)[1].1;
        let cw = h.s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
        let y = r.y + r.h / 2.0;
        h.ui.pointer_moved(r.right() - 2.0, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.take();
        h.ui.pointer_moved(r.right() - 2.0 + 2.0 * cw, y);
        h.pass();
        assert!(h.s.strips.dragging_cel());
        assert_eq!(
            h.take(),
            vec![Action::Other(format!("{}1 {}", ops::SET_HOLD, hold0 + 2))],
            "held two frames longer, live"
        );
        h.ui.pointer_button(false);
        h.pass();
        assert!(!h.s.strips.dragging_cel());
        assert!(
            h.take().is_empty(),
            "letting go of a hold drag asks for nothing more"
        );
        // the same cel by its middle, back past the first one's middle: dropped before it
        let r = h.at("strips/cel/1/1");
        let x = r.x + r.w / 2.0;
        let first = spans(&h.s, 1)[0].1 as f32;
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.ui.pointer_moved(x - (first / 2.0 + 2.0) * cw - r.w / 2.0, y);
        h.pass();
        h.take();
        h.ui.pointer_button(false);
        h.pass();
        assert_eq!(
            h.take(),
            vec![Action::Other(format!("{}1 0", ops::MOVE_CEL))]
        );
        // a press and let go without moving is still a click (to the cel's first frame)
        h.click("strips/cel/1/2");
        assert!(h.take().iter().any(|a| matches!(a, Action::GoToFrame(_))));
        // the ruler: dragged along, the frame follows
        let r = h.at("strips/ruler");
        let left = r.x;
        h.ui.pointer_moved(left + 3.5 * cw, r.y + r.h / 2.0);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.take();
        for k in [5.5, 9.5, 12.5] {
            h.ui.pointer_moved(left + k * cw, r.y + r.h / 2.0);
            h.pass();
        }
        h.ui.pointer_button(false);
        h.pass();
        let frames: Vec<u32> = h
            .take()
            .into_iter()
            .filter_map(|a| match a {
                Action::GoToFrame(f) => Some(f),
                _ => None,
            })
            .collect();
        assert!(frames.len() >= 2, "{frames:?}");
    }

    #[test]
    fn the_scene_and_cut_trays_list_and_switch_them() {
        use crate::shell::engine::frames::cuts::ops as cops;
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        // the demo: Scene 1, with Cut 1 and Cut 2 (open)
        h.click("strips/tray/Cut");
        assert!(h.has("strips/tray/Cut/New cut"));
        let one = cut_label(&h.s, 0, 0);
        assert!(one.starts_with("Cut 1 · "), "{one}");
        assert!(h.has(&format!("strips/tray/Cut/{one}")));
        h.click(&format!("strips/tray/Cut/{one}"));
        assert_eq!(
            h.take(),
            vec![Action::Other(cops::name(cops::GO, 0, 0, ""))]
        );
        h.click("strips/tray/Cut");
        h.click("strips/tray/Cut/New cut");
        assert_eq!(
            h.take(),
            vec![Action::Other(cops::name(cops::NEW_CUT, 0, 1, ""))]
        );
        h.click("strips/tray/Scene");
        h.click("strips/tray/Scene/New scene");
        assert_eq!(
            h.take(),
            vec![Action::Other(cops::name(cops::NEW_SCENE, 0, 1, ""))]
        );
        // a right-click on the Cut tray: the cut's menu; Delete cut asks the engine
        h.right_click("strips/tray/Cut");
        let items = crate::shell::scenes_ui::menu_items(&h.s, h.s.strips.menu_cut);
        assert!(matches!(&items[0], crate::shell::scenes_ui::Item::Head(t) if t == "Cut 2"));
        crate::shell::scenes_ui::menu_picked(&mut h.s, (0, 1, false), "Delete cut");
        crate::shell::scenes_ui::menu_picked(&mut h.s, (0, 1, false), "→ Dissolve");
        assert_eq!(
            h.take(),
            vec![
                Action::Other(cops::name(cops::DELETE, 0, 1, "")),
                Action::Other(cops::name(cops::TRANSITION, 0, 1, "dissolve")),
            ]
        );
        // Cut settings… opens the Cut window on it
        crate::shell::scenes_ui::menu_picked(&mut h.s, (0, 1, false), "Cut settings…");
        assert!(h.s.dialogs.cut.open);
        assert_eq!(h.s.dialogs.cut.name, "Cut 2");
        assert_eq!(h.s.dialogs.cut.length, "48");
        // (the cut's menu closed first: it covers the strip's buttons)
        h.ui.key(krayumi_ui::ui::Key {
            name: "Escape".into(),
            text: None,
            ctrl: false,
            shift: false,
            alt: false,
        });
        h.pass();
        h.pass();
        // the camera button: its frame on and off
        let was = h.s.cuts.show_camera;
        h.click_at(h.at("strips/camera").x + 6.0, h.at("strips/camera").y + 6.0);
        assert_eq!(h.s.cuts.show_camera, !was);
    }

    #[test]
    fn play_and_the_frame_buttons_push_their_actions() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        h.click("strips/play");
        h.click("strips/previous-frame");
        h.click("strips/next-frame");
        assert_eq!(
            h.take(),
            vec![Action::Play, Action::PreviousFrame, Action::NextFrame]
        );
        h.s.playing = true;
        h.click("strips/play");
        assert_eq!(h.take(), vec![Action::Stop], "playing: Play stops");
        // the ruler: frame 20
        let r = h.at("strips/ruler");
        let cw = h.s.frame_width;
        h.click_at(r.x + 19.5 * cw, r.y + 10.0);
        assert_eq!(h.take(), vec![Action::GoToFrame(19)]);
        // a cel: its first frame (Clean's drawing 2 starts at frame 7)
        h.click("strips/cel/0/1");
        assert_eq!(h.take(), vec![Action::GoToFrame(6)]);
        // (pin and flip aren't there until they do something; the camera is)
        assert!(!h.has("strips/pin") && !h.has("strips/flip"));
        assert!(h.has("strips/camera"));
        assert!(h.settles());
    }

    #[test]
    fn the_zoom_changes_frame_width_and_the_grid_follows() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        let cel = |h: &H| h.at("strips/cel/0/1"); // Clean's drawing 2: frames 7 to 12
        let before = cel(&h);
        assert!((before.w - (6.0 * 22.0 - 2.0)).abs() < 0.01);
        // drag the slider to three quarters
        let r = h.at("strips/zoom");
        let inner_x = r.x + 7.0;
        let inner_w = r.w - 14.0;
        h.ui.pointer_moved(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.ui.pointer_moved(inner_x + 0.75 * inner_w, r.y + 40.0); // it follows off the track
        h.pass();
        h.ui.pointer_button(false);
        h.pass();
        assert_eq!(h.s.frame_width, 35.0, "8 + 3/4 of 36");
        let after = cel(&h);
        assert!(
            (after.w - (6.0 * 35.0 - 2.0)).abs() < 0.01,
            "the cel widened: {after:?}"
        );
        assert!(after.x > before.x, "and moved along");
        // the mountains: wider, wider (to the end), narrower
        h.click("strips/zoom-in");
        assert_eq!(h.s.frame_width, 41.0);
        h.click("strips/zoom-in");
        assert_eq!(h.s.frame_width, ZOOM_MAX);
        h.click("strips/zoom-out");
        assert_eq!(h.s.frame_width, 38.0);
        assert!((cel(&h).w - (6.0 * 38.0 - 2.0)).abs() < 0.01);
        // the wheel over the grid scrolls it
        let r = h.at("strips/ruler");
        h.ui.pointer_moved(r.x + 100.0, r.y + 60.0);
        h.pass();
        h.ui.scrolled(120.0);
        h.pass();
        assert_eq!(h.s.strips.scroll_x, 120.0);
        assert!(h.settles());
    }

    #[test]
    fn the_light_table_colour_comes_from_the_colour_painted_with() {
        let mut s = State::demo();
        s.colour = [1.0, 0.0, 1.0, 1.0];
        // the light table: blue to start with, the colour painted with, the drawings' own
        assert_eq!(s.table_tint, Some(frames::NON_PHOTO_BLUE));
        stage_picked(&mut s, TABLE_PAINTING);
        assert_eq!(s.table_tint, Some(0xFF00FF));
        stage_picked(&mut s, TABLE_OWN);
        assert_eq!(s.table_tint, None);
        stage_picked(&mut s, TABLE_BLUE);
        assert_eq!(s.table_tint, Some(frames::NON_PHOTO_BLUE));
    }

    #[test]
    fn onion_skin_opens_its_settings() {
        for ws in [Workspace::Animate, Workspace::Draw] {
            let Some(mut h) = H::new(ws) else {
                return;
            };
            assert!(h.s.onion);
            h.click("strips/onion");
            assert!(h.s.onion, "a click doesn't turn it off");
            assert!(h.ui.overlay_open(), "its pop-up");
            assert!(h.s.strips.onion_pop.is_some());
            h.click("strips/onion");
            assert!(!h.ui.overlay_open(), "a second press puts it away");
            assert!(h.settles());
        }
    }

    #[test]
    fn the_timeline_menus_open_above_and_pick() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        // fps ▾: opens, a second press closes it, then 30 fps
        h.click("strips/fps");
        assert!(h.ui.overlay_open());
        h.click("strips/fps");
        assert!(!h.ui.overlay_open(), "pressed again: closed");
        h.click("strips/fps");
        h.save("strips-fps-menu");
        let r = h.at("strips/fps");
        let items = fps_items(&h.s);
        h.pick(&items, r.x, r.y, 4); // head, 12, 24, 25, 30
        assert_eq!(h.s.fps, 30);
        // Show ▾: keys only
        h.click("strips/show");
        let r = h.at("strips/show");
        let items = show_items(&h.s);
        h.pick(&items, r.x, r.y, 3);
        assert_eq!(h.s.strips.show, 2);
        // Stage ▾: Final (a preset), then the custom view's stages
        // (the harness has no engine: the layers given ids)
        for (i, t) in h.s.sheet.tracks.iter_mut().enumerate() {
            t.layer = 100 + i as u32;
        }
        let (l0, l1) = (h.s.sheet.tracks[0].layer, h.s.sheet.tracks[1].layer);
        h.s.stages.insert(l0, "rough".into());
        h.s.stages.insert(l1, "clean".into());
        h.click("strips/stage");
        let r = h.at("strips/stage");
        let items = stage_items(&h.s);
        let at = |items: &[M], t: &str| {
            items
                .iter()
                .position(|m| matches!(m, M::Item(x, _) if x == t))
                .unwrap_or_else(|| panic!("{t} in {items:?}"))
        };
        h.pick(&items, r.x, r.y, at(&items, "Final"));
        assert_eq!(h.s.stage_view, "final");
        h.pass();
        h.click("strips/stage");
        let r = h.at("strips/stage");
        let items = stage_items(&h.s);
        h.pick(&items, r.x, r.y, at(&items, "Rough layers"));
        assert_eq!(h.s.stage_view, "custom");
        // (ticked from Final: its stages and the roughs, as the current app's)
        assert_eq!(
            h.s.view_custom,
            ["clean", "flats", "shade", "comp", "rough"]
        );
        // the light table: the roughs under a clean-up view
        h.pass();
        h.click("strips/stage");
        let r = h.at("strips/stage");
        let items = stage_items(&h.s);
        h.pick(&items, r.x, r.y, at(&items, "Clean-up"));
        h.pass();
        h.click("strips/stage");
        let r = h.at("strips/stage");
        let items = stage_items(&h.s);
        h.pick(&items, r.x, r.y, at(&items, "Under: Rough"));
        assert_eq!(h.s.table_stage.as_deref(), Some("rough"));
        h.pass();
        h.click("strips/stage");
        let r = h.at("strips/stage");
        let items = stage_items(&h.s);
        h.pick(&items, r.x, r.y, at(&items, "Light table at 25%"));
        assert_eq!(h.s.table_opacity, 0.25);
        h.pass();
        h.click("strips/stage");
        let r = h.at("strips/stage");
        let items = stage_items(&h.s);
        h.pick(&items, r.x, r.y, at(&items, "All"));
        assert_eq!(h.s.stage_view, "all");
        // a layer's name: a click picks it, a right-click opens its options
        h.click("strips/layer/2");
        assert_eq!(h.s.active_layer, 2);
        h.right_click("strips/layer/1");
        assert!(h.ui.overlay_open());
        let r = h.at("strips/layer/1");
        let items = layer_options(&h.s, 1);
        h.pick(
            &items,
            r.x + r.w / 2.0,
            r.y + r.h / 2.0,
            at(&items, "Lock layer"),
        );
        assert!(h.s.layers[1].locked, "Lock layer");
        assert!(h.settles());
    }

    #[test]
    fn the_frame_strip_buttons_do_what_they_say() {
        let Some(mut h) = H::new(Workspace::Draw) else {
            return;
        };
        h.click("strips/previous-drawing");
        h.click("strips/next-drawing");
        h.click("strips/new-drawing");
        assert_eq!(
            h.take(),
            vec![
                Action::PreviousDrawing,
                Action::NextDrawing,
                Action::NewDrawing
            ]
        );
        assert_eq!(h.at("strips/drawing/0").w, 44.0);
        assert_eq!(h.at("strips/drawing/0").h, 36.0);
        h.click("strips/drawing/5");
        assert_eq!(h.s.drawing, 5);
        assert_eq!(
            h.take(),
            vec![Action::GoToFrame(32)],
            "drawing 6's first frame"
        );
        // the layer: a click lists the layers to pick from
        h.click("strips/layer");
        assert!(h.ui.overlay_open());
        let r = h.at("strips/layer");
        let items = layer_pick(&h.s);
        h.pick(&items, r.x, r.y, 2); // head, Clean, Tie-down
        assert_eq!(h.s.active_layer, 1);
        // a right-click: the layer's options
        h.right_click("strips/layer");
        assert!(h.ui.overlay_open());
        let items = layer_options(&h.s, 1);
        let static_at = items
            .iter()
            .position(|m| matches!(m, M::Item(t, _) if t == "Static: one drawing all cut long"))
            .unwrap();
        h.pick(&items, r.x, r.y, static_at);
        assert_eq!(h.s.layers[1].kind, 'S');
        assert!(h.settles());
    }

    #[test]
    fn the_drawings_to_colour_pick_and_mark() {
        let Some(mut h) = H::new(Workspace::Colour) else {
            return;
        };
        let bar = h.at("strips/progress").w;
        assert!(
            (bar - 140.0 * 3.0 / 6.0).abs() < 0.01,
            "3 of Clean's 6 done"
        );
        assert_eq!(h.at("strips/card/0").w, 120.0);
        assert!(!h.has("strips/card/6"), "a card per drawing");
        h.click("strips/card/4");
        assert_eq!(h.s.drawing, 4);
        assert_eq!(h.take(), vec![Action::GoToFrame(24)]);
        h.right_click("strips/card/5");
        assert!(h.ui.overlay_open());
        let r = h.at("strips/card/5");
        let items = card_menu(&h.s, 5);
        h.pick(&items, r.x + r.w / 2.0, r.y + r.h / 2.0, 5); // head, copy, sep, to do, flatted, done
        assert_eq!(h.s.to_colour[5], ColourStatus::Done);
        assert_eq!(
            h.s.sheet.status.get(&6),
            Some(&ColourStatus::Done),
            "on the sheet"
        );
        let bar = h.at("strips/progress").w;
        assert!((bar - 140.0 * 4.0 / 6.0).abs() < 0.01, "4 of 6 done");
        assert!(h.settles());
    }

    #[test]
    fn the_review_player_plays_scrubs_and_jumps_between_notes() {
        let Some(mut h) = H::new(Workspace::Review) else {
            return;
        };
        h.click("strips/play");
        assert_eq!(h.take(), vec![Action::Play]);
        // frame 15 (index 14): the next note is Rin's at 22; none before
        h.click("strips/next-note");
        h.click("strips/previous-note");
        assert_eq!(h.take(), vec![Action::GoToFrame(22)]);
        h.s.frame = 30;
        h.click("strips/previous-note");
        assert_eq!(h.take(), vec![Action::GoToFrame(22)]);
        // the scrub: halfway is frame 24 (index 23), and a drag asks once per frame
        let t = h.at("strips/scrub");
        h.ui.pointer_moved(t.x + t.w / 2.0, t.y + 14.0);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.pass();
        h.ui.pointer_moved(t.x + t.w * 0.75, t.y + 14.0);
        h.pass();
        h.ui.pointer_button(false);
        h.pass();
        assert_eq!(h.take(), vec![Action::GoToFrame(23), Action::GoToFrame(35)]);
        h.click("strips/ask");
        h.click("strips/approve");
        assert_eq!(
            h.take(),
            vec![
                Action::Other(shots::ASK.into()),
                Action::Other(shots::APPROVE.into())
            ]
        );
        // an approved cut: the button takes it back
        let (si, ci) = (h.s.cuts.scene, h.s.cuts.cut);
        h.s.cuts.edit()[si].cuts[ci].status = Some("done".into());
        h.pass();
        h.click("strips/approve");
        assert_eq!(h.take(), vec![Action::Other(shots::REOPEN.into())]);
        assert!(h.settles());
    }

    #[test]
    fn every_strip_is_idle_when_nothing_happens() {
        for ws in Workspace::ALL {
            let Some(mut h) = H::new(ws) else {
                return;
            };
            assert!(!h.pass(), "{ws:?}: the second pass draws nothing");
            h.ui.pointer_moved(700.0, 880.0); // over the strip, on nothing in particular
            h.pass();
            assert!(h.settles(), "{ws:?}");
        }
    }

    /// The strip with the engine behind it: each pass's actions carried out, as the window
    /// does.
    fn run(h: &mut H, e: &mut crate::shell::engine::Engine) {
        for a in h.take() {
            e.apply(&mut h.s, &a);
        }
        e.tick(&mut h.s, std::time::Instant::now());
        e.picture(&h.s);
        h.pass();
    }

    fn engine_for(h: &mut H) -> crate::shell::engine::Engine {
        h.s.sheet.demo = false;
        let mut e = crate::shell::engine::Engine::new(256, 128);
        e.tick(&mut h.s, std::time::Instant::now());
        h.pass();
        e
    }

    #[test]
    fn the_timeline_drives_the_layers_and_the_sheet() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        let mut e = engine_for(&mut h);
        assert!(h.has("strips/hint"), "the hint shows at 1440 wide");
        // + : a new layer, in the painter, above Clean and active
        h.click("strips/new-layer");
        run(&mut h, &mut e);
        assert_eq!(e.painter.layers().len(), 5);
        assert_eq!(h.s.layers.len(), 5);
        assert_eq!(h.s.active_layer, 0);
        assert!(h.has("strips/layer/4"), "a row for it");
        // the eye hides Clean (now row 1) in the painter
        h.click("strips/eye/1");
        run(&mut h, &mut e);
        let clean = h.s.sheet.tracks[1].layer;
        let props = |e: &crate::shell::engine::Engine| {
            e.painter
                .layers()
                .iter()
                .find(|l| l.id == clean)
                .unwrap()
                .props
                .clone()
        };
        assert!(!props(&e).visible);
        // undo shows it again, and the eye follows
        e.apply(&mut h.s, &Action::Undo);
        run(&mut h, &mut e);
        assert!(h.s.layers[1].visible);
        // the New tray's New drawing: on the new layer, at the current frame (15)
        h.click("strips/tray/New");
        h.click("strips/tray/New/New drawing");
        run(&mut h, &mut e);
        assert_eq!(h.s.sheet.tracks[0].drawings().len(), 1);
        assert!(h.has("strips/cel/0/1"), "a blank, then the new drawing");
        // a right-click on Clean's drawing 3: Hold longer
        h.right_click("strips/cel/1/2");
        let r = h.at("strips/cel/1/2");
        let items = frame_menu(&h.s, 1, 2);
        h.pick(&items, r.x + r.w / 2.0, r.y + r.h / 2.0, 2);
        run(&mut h, &mut e);
        assert_eq!(h.s.sheet.tracks[1].cels[2].hold, 7, "held one longer");
        assert_eq!(h.s.active_layer, 1);
        assert_eq!(h.s.frame, 12, "on the drawing right-clicked");
        // the ruler's menu: loop from frame 21
        let r = h.at("strips/ruler");
        let cw = h.s.frame_width;
        let (x, y) = (r.x + 20.5 * cw, r.y + 10.0);
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_context();
        h.pass();
        h.pass();
        assert!(h.ui.overlay_open(), "the ruler's menu");
        let items = ruler_menu(&h.s, 20);
        h.pick(&items, x, y, 1);
        run(&mut h, &mut e);
        assert_eq!(h.s.sheet.loop_range, Some((20, 48)));
        // keys: N a new drawing, → the next frame, Enter plays
        let key = |h: &mut H, name: &str| {
            h.ui.key(krayumi_ui::ui::Key {
                name: name.into(),
                text: None,
                ctrl: false,
                shift: false,
                alt: false,
            });
            h.pass();
        };
        let before = h.s.sheet.tracks[1].drawings().len();
        key(&mut h, "n");
        run(&mut h, &mut e);
        assert_eq!(h.s.sheet.tracks[1].drawings().len(), before + 1);
        let f = h.s.frame;
        key(&mut h, "Right");
        run(&mut h, &mut e);
        assert_eq!(h.s.frame, f + 1);
        key(&mut h, "Return");
        run(&mut h, &mut e);
        assert!(h.s.playing);
        key(&mut h, "Return");
        run(&mut h, &mut e);
        assert!(!h.s.playing);
        h.save("strips-timeline-engine");
    }

    #[test]
    fn the_draw_strip_shows_the_drawings_thumbnails() {
        let Some(mut h) = H::new(Workspace::Draw) else {
            return;
        };
        h.s.sheet.demo = true;
        let mut e = crate::shell::engine::Engine::new(480, 270);
        // (thumbnails are made one a tick)
        for _ in 0..32 {
            e.tick(&mut h.s, std::time::Instant::now());
        }
        h.pass();
        assert_eq!(h.s.sheet.thumbs.len(), 14, "a thumbnail per drawing");
        let quads = h.ui.shown().len();
        h.save("strips-draw-thumbs");
        // one picture (one quad) for each of Clean's six drawings
        h.s.sheet.thumbs.clear();
        h.pass();
        assert_eq!(h.ui.shown().len() + 6, quads);
        // a click on drawing 2: its first frame
        h.click("strips/drawing/1");
        run(&mut h, &mut e);
        assert_eq!(h.s.frame, 6);
        assert!(h.settles());
    }

    /// Renaming a layer in the timeline (12-21): a double-click on its name makes it a
    /// field, typing and Return keep the new name; one click only picks the layer.
    #[test]
    fn a_double_click_on_a_layers_name_renames_it_there() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        // (the painter's ids, as the engine gives them: none here without one)
        for (k, t) in h.s.sheet.tracks.iter_mut().enumerate() {
            t.layer = k as u32 + 1;
        }
        let li = 1;
        let name = format!("strips/layer/{li}");
        h.click(&name);
        assert!(h.s.panel.renaming.is_none(), "one click only picks it");
        assert_eq!(h.s.active_layer, li);
        h.click(&name);
        assert!(
            h.s.strips.rename_here,
            "a second click soon after renames it"
        );
        h.pass();
        // the field has the name, all of it picked: typing replaces it
        for _ in 0..40 {
            h.ui.key(krayumi_ui::ui::Key {
                name: "BackSpace".into(),
                text: None,
                ctrl: false,
                shift: false,
                alt: false,
            });
        }
        h.pass();
        h.ui.key(krayumi_ui::ui::Key {
            name: "x".into(),
            text: Some("Shadows".into()),
            ctrl: false,
            shift: false,
            alt: false,
        });
        h.pass();
        h.ui.key(krayumi_ui::ui::Key {
            name: "Return".into(),
            text: None,
            ctrl: false,
            shift: false,
            alt: false,
        });
        h.pass();
        h.pass();
        assert_eq!(h.s.layers[li].name, "Shadows");
        assert!(h.s.panel.renaming.is_none() && !h.s.strips.rename_here);
    }

    /// Layers dragged into a new order in the timeline (12-21): the row lights, a line shows
    /// where it goes, and letting go moves it as the Layers panel does.
    #[test]
    fn a_layers_row_is_dragged_to_a_new_place() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        for (k, t) in h.s.sheet.tracks.iter_mut().enumerate() {
            t.layer = k as u32 + 10;
        }
        h.pass();
        h.take();
        let n = h.s.layers.len();
        let from = 2;
        let r = h.at(&format!("strips/layer/{from}"));
        let top = h.at("strips/layer/0");
        let (x, y) = (r.x + r.w - 40.0, r.y + r.h / 2.0);
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.ui.pointer_moved(x, top.y + 2.0);
        h.pass();
        h.pass();
        assert!(
            h.s.strips.layer_slot == Some(0),
            "the line above the first row"
        );
        h.ui.pointer_button(false);
        h.pass();
        h.pass();
        let acts = h.take();
        use crate::shell::engine::frames::ops;
        assert_eq!(
            acts,
            vec![Action::Other(format!(
                "{}{} {} 0",
                ops::MOVE_LAYER_TO,
                10 + from,
                n - 1
            ))],
            "to the top"
        );
        assert!(h.s.strips.layer_drag.is_none());
    }

    /// Solo (12-21): one layer shown alone; again, every eye as it was.
    #[test]
    fn solo_shows_one_layer_alone_and_puts_the_eyes_back() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        h.s.layers[3].visible = false;
        h.pass();
        let was: Vec<bool> = h.s.layers.iter().map(|l| l.visible).collect();
        h.click("strips/solo/1");
        let now: Vec<bool> = h.s.layers.iter().map(|l| l.visible).collect();
        assert_eq!(now.iter().filter(|v| **v).count(), 1);
        assert!(now[1]);
        h.click("strips/solo/1");
        let back: Vec<bool> = h.s.layers.iter().map(|l| l.visible).collect();
        assert_eq!(back, was, "every eye as it was");
        assert!(h.s.strips.solo.is_none());
    }

    /// A box drawn over the grid's empty space (12-21): the frames it covers, on every layer
    /// it covers, are picked; a frame tool then works on each layer.
    #[test]
    fn a_box_over_the_grid_picks_frames_on_several_layers() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        // room past the cels' end: the grid scrolled to the right of them
        let g = h.at("strips/grid");
        let cw = h.s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
        let end = h.s.sheet.tracks.iter().map(|t| t.end()).max().unwrap_or(0);
        let x_end = g.x - h.s.strips.scroll_x + end as f32 * cw;
        assert!(x_end + 3.0 * cw < g.right(), "empty grid past the cels");
        let r0 = h.at("strips/layer/0");
        let r1 = h.at("strips/layer/1");
        let (x0, y0) = (x_end + 0.5 * cw, r0.y + 3.0);
        let (x1, y1) = (x_end + 2.5 * cw, r1.y + r1.h - 3.0);
        h.ui.pointer_moved(x0, y0);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.ui.pointer_moved(x1, y1);
        h.pass();
        h.ui.pointer_button(false);
        h.pass();
        h.pass();
        let layers: Vec<usize> = h.s.strips.boxed.iter().map(|b| b.0).collect();
        assert_eq!(layers, vec![0, 1], "both layers it covers");
        let r = h.s.strips.boxed[0].1;
        assert_eq!(
            (r.from, r.to.min(end + 2)),
            (end, (end + 2).min(h.s.frames.saturating_sub(1)).max(end))
        );
        // a click on the empty grid: nothing picked any more
        h.click_at(x0, y0);
        assert!(h.s.strips.boxed.is_empty() && h.s.strips.range.is_none());
    }

    /// Drawing together: a row with each person's name at their frame; a click goes there, a
    /// right-click follows them; no row when no one's there.
    #[test]
    fn everyones_names_are_on_the_timeline_at_their_frame() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        let grid = h.at("strips/grid");
        let ruler = h.at("strips/ruler");
        let (sc, cut) = (h.s.cuts.scene, h.s.cuts.cut);
        let person = |id: &str, name: &str, at| together::people::Person {
            id: id.into(),
            name: name.into(),
            colour: together::member_colour(id),
            at,
            with_you: false,
        };
        h.s.together.people = vec![
            person("sam", "Sam", Some((sc, cut, 6))),
            person("rin", "Rin", Some((sc, cut, 6))),
            person("old", "Olly", None),
        ];
        h.pass();
        h.save("people");
        assert_eq!(
            h.at("strips/grid").y,
            grid.y + PEOPLE_H,
            "the layers make room"
        );
        let (a, b) = (h.at("strips/person/sam"), h.at("strips/person/rin"));
        let x = ruler.x - h.s.strips.scroll_x + 6.5 * h.s.frame_width;
        assert!((a.x..a.right()).contains(&x), "at frame 7: {a:?}, {x}");
        assert!(a.right() <= b.x, "side by side");
        assert!(
            !h.has("strips/person/old"),
            "an older version doesn't say where it is"
        );
        h.take();
        h.click("strips/person/sam");
        let want = Action::Other(format!("{}sam", together::ops::GO_TO));
        assert!(h.take().contains(&want));
        h.right_click("strips/person/rin");
        let items = person_menu(&h.s, "rin");
        h.pick(&items, 0.0, 0.0, 1);
        let want = Action::Other(format!("{}rin", together::ops::FOLLOW));
        assert!(h.take().contains(&want));
        // off to a side, or more of them than fit: still inside the row
        h.s.together.people = (0..60)
            .map(|k| person(&format!("p{k}"), "Someone", Some((sc, cut, 0))))
            .collect();
        h.pass();
        for k in 0..60 {
            let name = format!("strips/person/p{k}");
            if h.has(&name) {
                let r = h.at(&name);
                assert!(r.x >= ruler.x && r.right() <= ruler.right(), "{r:?}");
            }
        }
        assert!(h.has("strips/person/p0") && !h.has("strips/person/p59"));
        h.s.together.people.clear();
        h.s.together
            .people
            .push(person("far", "Far", Some((sc, cut, 9_000))));
        h.pass();
        let far = h.at("strips/person/far");
        assert!(far.right() <= ruler.right() + 0.5, "{far:?}");
        assert!(h.settles());
        h.s.together.people.clear();
        h.pass();
        assert_eq!(h.at("strips/grid").y, grid.y);
    }

    /// The onion skin's range on the ruler (12-21): its after handle dragged two drawings on
    /// shows two more drawings after; the playhead stays.
    #[test]
    fn the_onion_skins_range_is_dragged_on_the_ruler() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        h.s.onion = true;
        h.s.settings.onion.before = 1;
        h.s.settings.onion.after = 1;
        h.s.active_layer = 0;
        h.s.frame = 0;
        h.pass();
        assert!(
            h.has("strips/onion-after"),
            "the handles show while it's on"
        );
        let frame = h.s.frame;
        let sp = spans(&h.s, 0);
        let cw = h.s.frame_width.clamp(ZOOM_MIN, ZOOM_MAX);
        let r = h.at("strips/onion-after");
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        // two drawings further on: the middle of the drawing two after the last one shown
        let target = sp[3].0 as f32 + sp[3].1 as f32 / 2.0;
        let dx = (target - (sp[1].0 + sp[1].1) as f32) * cw;
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.ui.pointer_moved(x + dx, y);
        h.pass();
        h.ui.pointer_button(false);
        h.pass();
        assert_eq!(h.s.settings.onion.after, 3);
        assert_eq!(h.s.settings.onion.before, 1);
        assert_eq!(h.s.frame, frame, "the playhead stays");
        h.pass();
        h.save("onion-range");
        h.s.onion = false;
        h.pass();
        assert!(!h.has("strips/onion-after"), "gone while it's off");
    }

    /// The timeline moved and sized by hand (12-21): its grip drags it, let go near the
    /// window's left edge it snaps there; its corner makes it smaller; a double-click on the
    /// grip puts it back along the foot.
    #[test]
    fn the_timeline_moves_snaps_and_sizes() {
        let Some(mut h) = H::new(Workspace::Animate) else {
            return;
        };
        // (the canvas-first interface: the timeline floats over the canvas there)
        h.s.settings.interface = crate::settings::CORNERS.into();
        assert!(h.s.settings.corners());
        h.pass();
        let r0 = h.strip();
        let g = h.at("strips/grip");
        let (x, y) = (g.x + g.w / 2.0, g.y + g.h / 2.0);
        h.ui.pointer_moved(x, y);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        // up 300 and to the left, near the window's left edge
        h.ui.pointer_moved(x - (r0.x - 20.0), y - 300.0);
        h.pass();
        h.ui.pointer_button(false);
        h.pass();
        let l = h.s.settings.layout;
        assert!(l.strip_at.is_some(), "moved");
        assert!(
            l.strip_snap[0] && !l.strip_snap[3],
            "snapped left, off the foot: {:?}",
            l.strip_snap
        );
        let r = crate::shell::corners::regions(1440.0, 900.0, Workspace::Animate, &l).strip;
        assert!(r.x <= 24.0, "against the left edge: {}", r.x);
        assert!(
            (r.y - (r0.y - 300.0)).abs() < 1.0,
            "where it was let go: {} vs {}",
            r.y,
            r0.y - 300.0
        );
        // the corner: smaller
        let c = h.at("strips/size");
        let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
        h.ui.pointer_moved(cx, cy);
        h.pass();
        h.ui.pointer_button(true);
        h.pass();
        h.ui.pointer_moved(cx - 300.0, cy + 60.0);
        h.pass();
        h.ui.pointer_button(false);
        h.pass();
        let a = h.s.settings.layout.strip_at.unwrap();
        assert!(
            a[2] < r.w - 200.0 && a[3] < r.h - 40.0,
            "smaller: {a:?} from {r:?}"
        );
        // a double-click on the grip: back along the foot
        let g = h.at("strips/grip");
        h.click_at(g.x + g.w / 2.0, g.y + g.h / 2.0);
        h.click_at(g.x + g.w / 2.0, g.y + g.h / 2.0);
        assert!(
            h.s.settings.layout.strip_at.is_none(),
            "back along the foot"
        );
    }
}
