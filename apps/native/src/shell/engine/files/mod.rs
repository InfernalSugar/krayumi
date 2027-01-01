//! Projects on disk: New, Open, Save, Save as, autosave, recent files. A `.ppstudio` file
//! (`crates/ppstudio`) maps to and from the engine (layers, drawings, the sheet, palette…).
//!
//! - [`load`]: a file into the engine; [`save`]: the engine into a file (only changed
//!   tiles encoded, the rest copied from the file as stored);
//! - this file: the File menu's actions, the system's file dialog, "Save first?", whether
//!   there are unsaved changes, the recovery copy (every 20 s unless Settings says
//!   otherwise), recent files;
//! - [`recovery`]: the recovery copies, all offered at the next start; [`versions`]: the
//!   file a save replaces, kept; [`listing`]: projects listed with their thumbnails.
//!
//! Where things go ([`crate::paths`]): the recent files in the config folder (`recent`: one
//! path a line, newest first); recovery copies and versions in the state folder.

#[cfg(test)]
mod fidelity_tests;
pub mod listing;
pub mod load;
pub mod popup;
pub mod recent;
pub mod recovery;
pub mod save;
pub mod spec;
#[cfg(test)]
mod tests;
pub mod versions;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use brush::Painter;
use krayumi_ui::ui::{Kind, Rect};

pub use popup::Question;

use super::Engine;
use super::frames::{Cel, Mark, Sheet, Track};
use crate::shell::dialog::{self, Ask, Asked};
use crate::state::{Action, ColourStatus, Layer, Note, State};

/// The File menu's items this part carries out (the header pushes them as [`Action::File`]).
/// A new project of the default size (Settings' new-project size and frame rate).
pub const NEW: &str = "New…";
/// A new project of a size: this, then `<width>x<height>@<fps>` (the New dialog's).
pub const NEW_SIZED: &str = "New: ";
pub const OPEN: &str = "Open…";
pub const SAVE: &str = "Save";
pub const SAVE_AS: &str = "Save as…";
/// File › Save a copy as Procreate…: the project as a .procreate (an animation for
/// Animation Assist), the project itself left as it is.
pub const SAVE_PROCREATE: &str = "Save a copy as Procreate…";
/// A recent file picked: this, then its path.
pub const OPEN_RECENT: &str = "Open recent: ";
/// "Save first?"'s answers.
pub const CONFIRM_SAVE: &str = "Save first: Save";
pub const CONFIRM_DISCARD: &str = "Save first: Don't save";
pub const CONFIRM_CANCEL: &str = "Save first: Cancel";
/// In live collaboration, another project asked for: leave the session, then go on.
pub const LEAVE_TOGETHER: &str = "Live collaboration: leave and go on";
/// The File menu's Quit (Ctrl+Q), and the window's close button.
pub const QUIT: &str = "Quit";
/// closing to start a new version (an update): "Save first?" as quitting asks
pub const RESTART: &str = "Restart to update";
/// "Recover your unsaved changes?"'s answers.
pub const RECOVER_OPEN: &str = "Recovery: Open";
pub const RECOVER_DISCARD: &str = "Recovery: Discard";
pub const RECOVER_LATER: &str = "Recovery: Later";
/// The start page's: a recovery copy opened or deleted, by its path (this, then the path).
pub const RECOVER_OPEN_PATH: &str = "Recovery: Open: ";
pub const RECOVER_DISCARD_PATH: &str = "Recovery: Discard: ";
/// "Unsaved work was found" (several copies): the start page shows them.
pub const RECOVER_SHOW: &str = "Recovery: Show";
/// A version opened (as the project, its changes unsaved): this, then its path.
pub const OPEN_VERSION: &str = "Open version: ";
/// A recent project taken off the list (the file stays): this, then its path.
pub const FORGET_RECENT: &str = "Forget recent: ";
/// "Open starter: <path>": a content pack's starter project, opened as a new, untitled copy
/// (saving asks where; the pack's file is never written to).
pub const OPEN_STARTER: &str = "Open starter: ";

/// A recovery copy is written this long after the first unsaved change, and again as long
/// after each, unless Settings says otherwise (as the current app: 20 s).
pub const AUTOSAVE: Duration = Duration::from_secs(20);

/// How often recovery copies are written, as Settings says (none: never).
pub fn autosave_every(s: &State) -> Option<Duration> {
    (s.settings.autosave_seconds > 0)
        .then(|| Duration::from_secs(s.settings.autosave_seconds as u64))
}

const FILTER: &str = "Krayumi project";

/// The document open: what saving needs from opening it.
pub struct Doc {
    /// the file it was opened from or last saved to, kept open: a save copies from it
    /// what it doesn't change
    pub source: Option<ppstudio::Opened<std::io::BufReader<std::fs::File>>>,
    /// that file's manifest (what the native app doesn't edit is kept from it)
    pub base: Option<ppstudio::Manifest>,
    /// the scene and cut open
    pub scene: usize,
    pub cut: usize,
    pub scene_name: String,
    /// the file has scenes (else its frames were read as one cut)
    pub had_scenes: bool,
    /// the painter's layer ids → the file's
    pub layer_ids: HashMap<u32, u32>,
    /// (file layer, the file's drawing name) → the painter's drawing id, as opened
    pub drawing_ids: HashMap<(u32, String), u32>,
    /// what the last save made of each tile (drawing, tile → its fingerprint and name), for
    /// the canvas size it was made at
    pub tile_hashes: TileHashes,
    /// tiles the file hasn't, their bytes made ready while the window rested (each for the
    /// fingerprint `tile_hashes` has for it)
    pub tile_px: HashMap<(u32, (i32, i32)), Vec<u8>>,
    /// the project's pixels are saved at 16 bits a channel ([`ppstudio::Canvas::depth`])
    pub deep: bool,
    /// the depth of the file tiles the frame store keeps (as the project was opened)
    pub file_deep: bool,
}

/// The canvas size, and (drawing, tile) → (fingerprint, the tile's name in the file).
pub type TileHashes = ((u32, u32), HashMap<(u32, (i32, i32)), (u128, String)>);

impl Default for Doc {
    fn default() -> Self {
        Doc {
            source: None,
            base: None,
            scene: 0,
            cut: 0,
            scene_name: "Scene 1".into(),
            had_scenes: false,
            layer_ids: HashMap::new(),
            drawing_ids: HashMap::new(),
            tile_hashes: Default::default(),
            tile_px: HashMap::new(),
            deep: false,
            file_deep: false,
        }
    }
}

impl std::fmt::Debug for Doc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Doc")
            .field("source", &self.source.is_some())
            .field("scene", &self.scene)
            .field("cut", &self.cut)
            .finish_non_exhaustive()
    }
}

/// What to do once "Save first?" is answered (and the save, if any, done).
#[derive(Debug, Clone, PartialEq)]
pub enum Then {
    New,
    /// width, height, frames a second
    /// width, height, frames a second, and its colours: Display P3, 16 bits a channel
    /// width, height, fps, Display P3, 16 bits, greyscale
    NewSized(u32, u32, u32, bool, bool, bool),
    Open,
    OpenPath(PathBuf),
    /// a PDF's page, drawn (`Files::pdf_page`), as a new project
    OpenPdfPage,
    /// a recovery copy
    Recover(PathBuf),
    /// a version of the open project
    OpenVersion(PathBuf),
    /// a content pack's starter project, as an untitled copy (its name)
    OpenStarter(PathBuf, String),
    /// a new sketchbook (an endless page)
    NewSketch,
    Quit,
    /// the start page (drawing together: once the session's left)
    StartPage,
    /// quitting for an update (the new version starts as this one leaves)
    Restart,
}

/// What the file dialog was asked for.
#[derive(Debug)]
enum Asking {
    Open,
    SaveAs(Option<Then>),
    /// where a .procreate copy goes
    Procreate,
    Import,
    /// a picture to place linked to its file
    Link,
    /// where a 3 × 3 preview of the tile goes
    TilePreview,
    /// a gamut mask file to read; where the mask in use goes
    GamutImport,
    GamutExport,
    /// where a pixel-art sprite sheet goes (its JSON beside it)
    Sprites,
    /// where the normal map's PNG goes
    Normals,
    /// an image hose's pictures: one, a sheet, a Krita image pipe
    HosePicture,
    HoseSheet,
    HoseGih,
    Model,
    /// a 3D model to add to the 3D scene (S19-T07)
    Prop,
    ModelExport,
    Artboards,
    /// where a sketchbook's frame goes, as a PNG
    FramePng((f64, f64, f64, f64)),
    /// where the shape layers' SVG goes
    Svg,
    /// where the whole picture's SVG goes
    SvgAll,
    /// where a game export goes (its name: the files are named after it)
    Game,
    /// where Export for screens' files go (named after it, #403)
    Screens,
    /// where a drawing library set's pack goes; a pack to read in
    LibExport(super::library::LibSet),
    LibImport,
    /// where a saved rig animation goes; one to read in (S23-T05 follow-up)
    MoveExport(ppstudio::RigCycle),
    MoveImport,
    /// where a replay goes; a replay to open
    ReplayShare,
    ReplayOpen,
    /// a model sheet whose flat colours make a palette
    PalettePicture,
    PaletteImport,
    PaletteExport,
    Reference,
    /// a font file for texts
    Font,
    /// sound files to add on the frame shown
    Sound,
    /// an image sequence's first picture; a video for its frames
    Sequence,
    Video,
    /// a reference video to show under the drawing (S23-T15)
    VideoRef,
    /// where a film goes
    Film,
}

/// A gamut mask file read: it goes in your masks (a mask of that name replaced) and on
/// the wheel. Returns its name.
pub fn import_gamut(s: &mut State, p: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if meta.len() > 1 << 20 {
        return Err("the file is too big for a mask".into());
    }
    let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
    let mut m = crate::shell::gamut::from_file(&text).ok_or("it isn't a gamut mask")?;
    if crate::shell::gamut::PRESETS.iter().any(|x| x.1 == m.name) {
        m.name = format!("{} (mine)", m.name);
    }
    let name = m.name.clone();
    s.settings.gamut_masks.retain(|x| x.name != name);
    s.settings.gamut_masks.push(m.clone());
    crate::shell::gamut_ui::set(s, Some(m));
    Ok(name)
}

/// File › Film of the drawing… (a timelapse, or this frame drawn live).
pub const FILM: &str = "Film of the drawing…";

/// File › Image sequence… and Video frames… (frames in, for rotoscoping).
pub const IMPORT_SEQUENCE: &str = "Image sequence…";
pub const IMPORT_VIDEO: &str = "Video frames…";
/// Stop an import (what came is kept).
pub const IMPORT_STOP: &str = "Import: stop";

/// The timeline's "Add sound here…".
pub const ADD_SOUND: &str = "Add sound here…";

/// The timeline's "Reference video from a file…" (S23-T15).
pub const PICK_VIDEO_REF: &str = "Reference video from a file…";

/// The Text settings' "Import a font…".
pub const IMPORT_FONT: &str = "Text: import font";

/// A model sheet read for its flat colours: its name and the colours, or why not.
type FlatColours = Result<(String, Vec<[u8; 3]>), String>;

/// The panel's "Palette from a picture…": a model sheet's flat colours as a new palette.
pub const PALETTE_PICTURE: &str = "Palette: from picture";
/// The panel's "Import a palette file…" and "Export this palette…".
pub const PALETTE_IMPORT: &str = "Palette: import a file";
pub const PALETTE_EXPORT: &str = "Palette: export to a file";
/// The Reference tab's Add…: a picture to draw from, kept in the project.
pub const REF_ADD: &str = "Reference: add";

/// The sheet and settings as last saved (unsaved changes: they differ, or the painter's
/// history moved).
#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    layers: Vec<Layer>,
    tracks: Vec<(char, f32, Vec<Cel>)>,
    status: std::collections::BTreeMap<u32, ColourStatus>,
    loop_range: Option<(u32, u32)>,
    fps: u32,
    palette: (String, Vec<(String, [f32; 4])>),
    notes: Vec<Note>,
    cut: String,
    /// the sound's clips (moved, muted)
    sound: Vec<(String, String, i64, u32, bool, String)>,
    /// the reference video (S23-T15)
    video: Option<super::video_ref::VideoRef>,
    /// the scenes and cuts (their edits: going to another cut isn't one)
    cuts: u64,
}

impl Snapshot {
    fn of(s: &State) -> Snapshot {
        Snapshot {
            layers: s.layers.clone(),
            tracks: s
                .sheet
                .tracks
                .iter()
                .map(|t| (t.kind, t.opacity, t.cels.clone()))
                .collect(),
            status: s.sheet.status.clone(),
            loop_range: s.sheet.loop_range,
            fps: s.fps,
            palette: (s.palette_name.clone(), s.palette.clone()),
            notes: s.notes.clone(),
            cut: s.cut_name.clone(),
            sound: s.sound.clips.iter().map(|c| c.key()).collect(),
            video: s.video_ref.clone(),
            cuts: s.cuts.rev,
        }
    }
}

/// What the engine keeps about the open project between calls.
#[derive(Debug, Default)]
pub struct Files {
    pub doc: Doc,
    /// always saving (#1144): the history count last seen and since when it hasn't moved;
    /// the count a save failed at (no retry till it changes; leaving asks again then)
    quiet: Option<(u64, Instant)>,
    always_failed: Option<u64>,
    /// the new project asked for is a drawing (New › Drawing): it opens in Draw (#1143)
    new_draw: bool,
    dialog: Option<(Asking, Asked)>,
    /// what "Save first?" is asked for
    then: Option<Then>,
    /// the painter's history count and the sheet when last saved (or opened)
    saved_edits: u64,
    saved: Option<Snapshot>,
    /// when changes were first left unsaved, and the last recovery copy
    unsaved_since: Option<Instant>,
    autosaved: Option<Instant>,
    /// the history count and the sheet the last recovery copy had (none written since a
    /// change: the next is written; the same: skipped)
    autosaved_as: Option<(u64, Snapshot)>,
    /// the recent files were read
    started: bool,
    /// how the last open and save went (for checks)
    pub last_open: Option<load::OpenTimes>,
    pub last_save: Option<save::SaveTimes>,
    /// a save being written on another thread, and the next one asked for meanwhile
    saving: Option<Saving>,
    /// a project never saved: its last recovery copy (and which document's), for the next
    /// copy to copy what hasn't changed from
    recovery_source: Option<(u32, KeptSource)>,
    /// tiles found changed from what the file has (the painter's edits then): left for the
    /// save to read, not asked about again until something changes
    unsettled: (u64, HashSet<TileAt>),
    /// tiles made out a tick, and when there was nothing left that could be (the painter's
    /// edits and what it had marked then)
    settle_n: usize,
    settle_stamp: Option<(u64, usize)>,
    queued: Option<(PathBuf, Option<Then>)>,
    /// a sketchbook's recovery copy being written on its own thread
    pub sketch_autosave: Option<std::thread::JoinHandle<Result<(), String>>>,
    /// a recovery copy offered, and the file it's a copy of (none: never saved)
    offer: Option<(PathBuf, Option<PathBuf>)>,
    /// a picture being read for Import (off the thread)
    importing: Option<listing::Pending<Imported>>,
    /// a .procreate copy being written
    pub procreate: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    /// a PDF's page drawn to open as a project: its name, size, pixels, resolution
    pub pdf_page: Option<(String, u32, u32, Vec<u8>, f32)>,
    /// a model sheet being read for its flat colours (its name, the colours)
    palette_reading: Option<listing::Pending<FlatColours>>,
}

impl Files {
    /// Whether a save is being written.
    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }
}

/// A save being written on another thread.
#[derive(Debug)]
struct Saving {
    rx: std::sync::mpsc::Receiver<Written>,
    path: PathBuf,
    /// a recovery copy (not the project's file)
    recovery: bool,
    /// a branch put aside (its own file, not the project's: see `branches`)
    branch: bool,
    then: Option<Then>,
    /// the history count and the sheet it saved (changes made since stay unsaved)
    edits: u64,
    /// the strokes (their notes) and the pictures (their times) it wrote
    wrote_strokes: Vec<u32>,
    wrote_pictures: Vec<u64>,
    /// a recovery copy copying from the last copy (see `Files::recovery_source`)
    borrowed: bool,
    snapshot: Snapshot,
    doc_id: u32,
    /// how long the window's part took (ms), and when it started
    times: save::SaveTimes,
    started: Instant,
}

/// What the writing thread hands back.
struct Written {
    result: Result<(), String>,
    /// the file the save copied from (back for the next save)
    source: Option<Source>,
    manifest: Option<ppstudio::Manifest>,
}

impl std::fmt::Debug for Written {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Written")
            .field("result", &self.result)
            .finish_non_exhaustive()
    }
}

type Source = ppstudio::Opened<std::io::BufReader<std::fs::File>>;

/// A drawing's tile: (drawing, its tile's place).
type TileAt = (u32, (i32, i32));

/// A file kept open to copy from.
struct KeptSource(Source);

impl std::fmt::Debug for KeptSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeptSource")
    }
}

/// What the interface shows of the project (in [`State::project`]): its name, path, whether
/// it has unsaved changes, recent files…
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectUi {
    /// the project's name (its file's, without `.ppstudio`)
    pub name: String,
    /// its file (none: never saved)
    pub path: Option<PathBuf>,
    /// the scene open
    pub scene: String,
    pub unsaved: bool,
    /// recent files, newest first (at most ten)
    pub recent: Vec<PathBuf>,
    /// a question showing (Save first?, Recover?)
    pub asking: Option<Question>,
    /// a save being written
    pub saving: bool,
    /// what went wrong last (shown under the title until the next file action)
    pub note: String,
    /// where the last recovery copy went
    pub recovery: Option<PathBuf>,
    /// a file to open once the engine is up (`krayumi path.ppstudio`)
    pub startup: Option<PathBuf>,
    /// a recovery copy to open once the engine is up, as its project (after the
    /// graphics device was lost)
    pub recover_on_start: Option<PathBuf>,
    /// where the question's buttons are, when it shows (in its `buttons` order)
    pub ask_buttons: Vec<Rect>,
    /// File › Versions…: showing, and the open project's versions (read off the thread)
    pub versions_open: bool,
    pub versions: Option<Vec<listing::Listed>>,
    pub versions_loading: Option<listing::Pending<Vec<listing::Listed>>>,
    /// the project saves at 16 bits a channel (the engine's [`Doc::deep`], shown)
    pub deep: bool,
}

/// Project settings' colour depth: what it sends (then "8" or "16").
pub const DEPTH: &str = "Colour depth: ";

/// Carries out a colour depth change; whether `name` was one. It takes effect at the next
/// save (the painter keeps more than 8 bits anyway); not while drawing together, whose
/// tiles travel at 8 bits.
pub fn depth_action(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(v) = name.strip_prefix(DEPTH) else {
        return false;
    };
    let deep = v == "16";
    if deep == e.files.doc.deep {
        return true;
    }
    if deep && e.together.live() {
        s.project.note = "16-bit colour can't be turned on while drawing together.".into();
        return true;
    }
    e.files.doc.deep = deep;
    // (what the last save made of each tile was at the other depth)
    e.files.doc.tile_hashes = Default::default();
    e.files.doc.tile_px.clear();
    s.project.deep = deep;
    s.project.unsaved = true;
    s.project.note = if deep {
        "Colours: 16 bits a channel (smooth gradients; files twice the size)".into()
    } else {
        "Colours: 8 bits a channel".into()
    };
    true
}

/// Carries out a print resolution change (Canvas size's Resolution); whether `name` was
/// one. Only what the pixels mean in print changes: cm and inches, the rulers, the
/// resolution exported files carry.
pub fn dpi_action(s: &mut State, name: &str) -> bool {
    let Some(v) = name.strip_prefix(crate::shell::dialogs::PRINT_DPI) else {
        return false;
    };
    if let Ok(d) = v.trim().parse::<u32>()
        && (1..=crate::state::MOST_DPI).contains(&d)
        && s.print_dpi != Some(d)
    {
        s.print_dpi = Some(d);
        s.project.unsaved = true;
        s.project.note = format!("Prints at {d} pixels an inch");
    }
    true
}

impl Default for ProjectUi {
    /// The demo's project (the design's).
    fn default() -> Self {
        ProjectUi {
            name: "Ember".into(),
            path: None,
            scene: "Scene 1".into(),
            unsaved: false,
            recent: Vec::new(),
            asking: None,
            note: String::new(),
            recovery: None,
            startup: None,
            recover_on_start: None,
            ask_buttons: Vec::new(),
            saving: false,
            versions_open: false,
            versions: None,
            versions_loading: None,
            deep: false,
        }
    }
}

impl ProjectUi {
    /// The header's line under the title: "Scene 1 · Cut 2 · saved", or what went wrong.
    pub fn subtitle(&self, cut: &str) -> String {
        if !self.note.is_empty() {
            return self.note.clone();
        }
        let saved = if self.saving {
            "saving…"
        } else if self.unsaved {
            "unsaved"
        } else {
            "saved"
        };
        format!("{} · {cut} · {saved}", self.scene)
    }
}

/// The palette a project without one starts with.
pub fn default_palette() -> (String, Vec<(String, [f32; 4])>) {
    use krayumi_ui::theme::hex;
    let c = [
        ("Ink", 0x16161A),
        ("Grey", 0xA9A8AE),
        ("Paper", 0xF6F4EF),
        ("Red", 0xE8492F),
        ("Yellow", 0xFFD84D),
        ("Green", 0x5FD08A),
        ("Blue", 0x3D6BFF),
        ("Purple", 0x7C6CF0),
    ];
    (
        "Palette".into(),
        c.iter().map(|(n, v)| ((*n).into(), hex(*v))).collect(),
    )
}

/// Review notes as the native app keeps them in `extra`.
pub fn notes_json(notes: &[Note]) -> serde_json::Value {
    serde_json::Value::Array(
        notes
            .iter()
            .map(|n| {
                let mut v = serde_json::json!({
                    "author": n.author,
                    "text": n.text,
                    "frame": n.frame,
                    "colour": load::colour_hex(n.colour),
                    "resolved": n.resolved,
                    "at": n.at.map(|(x, y)| [x, y]),
                });
                if let Some(o) = v.as_object_mut() {
                    for (k, x) in crate::shell::notes_ui::more_json(n) {
                        o.insert(k.into(), x);
                    }
                }
                v
            })
            .collect(),
    )
}

pub fn notes_from(extra: &serde_json::Value) -> Vec<Note> {
    let Some(a) = extra.get("notes").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    a.iter()
        .filter_map(|n| {
            let mut note = Note {
                author: n.get("author")?.as_str()?.into(),
                text: n.get("text")?.as_str()?.into(),
                frame: n.get("frame")?.as_u64()? as u32,
                colour: n
                    .get("colour")
                    .and_then(|c| c.as_str())
                    .and_then(load::hex_colour)
                    .unwrap_or(krayumi_ui::theme::hex(0xE8492F)),
                resolved: n.get("resolved").and_then(|v| v.as_bool()).unwrap_or(false),
                at: n
                    .get("at")
                    .and_then(|v| v.as_array())
                    .and_then(|a| Some((a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32))),
                ..Default::default()
            };
            crate::shell::notes_ui::more_from(n, &mut note);
            Some(note)
        })
        .collect()
}

/// The canvas tools' interface state for a new document: nothing selected or moving, the
/// canvas menu's settings kept.
pub fn fresh_tooling(t: &super::tools::ToolsUi) -> super::tools::ToolsUi {
    super::tools::ToolsUi {
        shape_kind: t.shape_kind,
        shape_sides: t.shape_sides,
        // (the guides that were on, put back in the middle of the new document, as the
        // current app's; an opened project brings its own)
        guides: t.guides.clone(),
        guides_for: (0, 0),
        snap: t.snap,
        timelapse: t.timelapse,
        ..Default::default()
    }
}

/// Puts down what's being moved, so the painter holds every pixel and the sheet every
/// drawing (before saving).
fn settle(e: &mut Engine, s: &mut State) {
    if e.is_stroking() {
        e.up();
    }
    if e.float.is_some() || e.painter.transforming() {
        super::tools::apply(e, s, &Action::Other("Transform: commit".into()));
        if e.float.is_some() {
            e.float_end(true);
        } else if e.painter.transforming() {
            e.painter.transform_commit();
        }
    }
    // (a drawing just started on a blank frame joins the sheet)
    super::frames::tick(e, s, Instant::now());
}

/// A File action (New, Open…, Save…). Returns whether it was one and the picture may have
/// changed.
pub fn apply(e: &mut Engine, s: &mut State, a: &Action) -> bool {
    // (the panel's "Palette from a picture…" and the Text settings' "Import a font…" ask
    // for a file too)
    let item = match a {
        Action::File(item) => item,
        Action::Other(n)
            if n == PALETTE_PICTURE
                || n == PALETTE_IMPORT
                || n == PALETTE_EXPORT
                || n == IMPORT_FONT
                || n == ADD_SOUND
                || n == PICK_VIDEO_REF
                || n == REF_ADD
                || n == TILE_PREVIEW
                || n == ARTBOARDS
                || n == super::paint3d::OPEN
                || n == super::scene3d::ADD_FILE
                || n == super::paint3d::EXPORT
                || n == SVG
                || n == crate::shell::gamut_ui::IMPORT
                || n == crate::shell::gamut_ui::EXPORT
                || n == super::pixel_art::SHEET
                || n == super::normal_map::EXPORT
                || n == crate::shell::hose_ui::ADD_PICTURE
                || n == crate::shell::hose_ui::ADD_SHEET
                || n == crate::shell::hose_ui::ADD_GIH
                || n == "Film: make" =>
        {
            n
        }
        _ => return false,
    };
    match item.as_str() {
        NEW => {
            s.project.note.clear();
            first(e, s, Then::New);
        }
        super::sketch::NEW => {
            s.project.note.clear();
            first(e, s, Then::NewSketch);
        }
        x if x.starts_with(NEW_SIZED) => {
            s.project.note.clear();
            // ("WxH@fps", then its colours if not the usual: " p3", " 16")
            let mut parts = x[NEW_SIZED.len()..].split(' ');
            let Some((w, h, fps)) = parts.next().and_then(parse_size) else {
                return true;
            };
            let flags: Vec<&str> = parts.collect();
            // (a drawing canvas, New › Drawing: the Draw workspace, no timeline or frame
            // rate in the way, #1143; Animate brings them back)
            // (only once it's made: a "Save first?" cancelled leaves the workspace as it was)
            e.files.new_draw = flags.contains(&"draw");
            first(
                e,
                s,
                Then::NewSized(
                    w,
                    h,
                    fps,
                    flags.contains(&"p3"),
                    flags.contains(&"16"),
                    flags.contains(&"grey"),
                ),
            );
        }
        x if x.starts_with(RECOVER_OPEN_PATH) => {
            s.project.note.clear();
            first(
                e,
                s,
                Then::Recover(PathBuf::from(&x[RECOVER_OPEN_PATH.len()..])),
            );
        }
        x if x.starts_with(RECOVER_DISCARD_PATH) => {
            recovery::discard(Path::new(&x[RECOVER_DISCARD_PATH.len()..]));
            s.home.reload();
        }
        x if x.starts_with(OPEN_VERSION) => {
            s.project.note.clear();
            s.project.versions_open = false;
            first(
                e,
                s,
                Then::OpenVersion(PathBuf::from(&x[OPEN_VERSION.len()..])),
            );
        }
        x if x.starts_with(OPEN_STARTER) => {
            s.project.note.clear();
            let p = PathBuf::from(&x[OPEN_STARTER.len()..]);
            // (only a starter of a pack this person can use: its name from the pack)
            let found = crate::packs::usable(packs::Kind::Projects)
                .into_iter()
                .find_map(|pack| match pack.items {
                    packs::Items::Projects(list) => list.into_iter().find(|it| it.file == p),
                    _ => None,
                });
            if let Some(it) = found {
                first(e, s, Then::OpenStarter(it.file, it.name));
            }
        }
        x if x.starts_with(FORGET_RECENT) => {
            s.project.recent = recent::remove(Path::new(&x[FORGET_RECENT.len()..]));
            s.home.reload();
        }
        VERSIONS => {
            if let Some(p) = s.project.path.clone() {
                s.project.versions_open = true;
                s.project.versions = None;
                let d = versions::dir(&p);
                s.project.versions_loading =
                    Some(listing::Pending::start(move || versions::list_in(&d, &p)));
            }
        }
        RECOVER_SHOW => {
            s.project.asking = None;
            e.files.offer = None;
            s.home.show();
        }
        OPEN => {
            s.project.note.clear();
            first(e, s, Then::Open);
        }
        x if x.starts_with(OPEN_RECENT) => {
            s.project.note.clear();
            let p = PathBuf::from(&x[OPEN_RECENT.len()..]);
            first(e, s, Then::OpenPath(p));
        }
        SAVE => {
            s.project.note.clear();
            save_then(e, s, None);
        }
        SAVE_PROCREATE => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Save a copy for Procreate".into(),
                    save: true,
                    name: Some(format!("{}.procreate", s.project.name)),
                    filters: vec![("Procreate".into(), vec!["*.procreate".into()])],
                });
                e.files.dialog = Some((Asking::Procreate, a));
            }
        }
        SAVE_AS => {
            s.project.note.clear();
            ask_save_as(e, s, None);
        }
        IMPORT_SEQUENCE | IMPORT_VIDEO => {
            if e.files.dialog.is_none() && !s.home.shown && !super::import::busy(e) {
                let video = item == IMPORT_VIDEO;
                let types: &[&str] = if video {
                    &super::import::VIDEOS
                } else {
                    &super::import::PICTURES
                };
                let a = dialog::ask(Ask {
                    title: if video {
                        "A video's frames, to trace over".into()
                    } else {
                        "The first picture of a numbered sequence".into()
                    },
                    save: false,
                    name: None,
                    filters: vec![(
                        if video { "Video" } else { "Pictures" }.into(),
                        types.iter().map(|x| format!("*.{x}")).collect(),
                    )],
                });
                e.files.dialog = Some((
                    if video {
                        Asking::Video
                    } else {
                        Asking::Sequence
                    },
                    a,
                ));
            }
        }
        IMPORT_STOP => super::import::stop(e),
        FILM => super::film::open(e, s),
        "Film: make" => {
            if e.files.dialog.is_none()
                && let Some(ui) = &s.film
            {
                let (fmt_name, fmt) = super::film::FORMATS[ui.format.min(2)];
                let kind = if ui.kind == 0 {
                    "timelapse"
                } else {
                    "drawn live"
                };
                let a = dialog::ask(Ask {
                    title: "Save the film".into(),
                    save: true,
                    name: Some(format!("{} {kind}.{}", s.project.name, fmt.extension())),
                    filters: vec![(fmt_name.into(), vec![format!("*.{}", fmt.extension())])],
                });
                e.files.dialog = Some((Asking::Film, a));
            }
        }
        ADD_SOUND => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Add sound, starting on this frame".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Sound (WAV, MP3, OGG, M4A, FLAC…)".into(),
                        super::sound::SOUND_TYPES
                            .iter()
                            .map(|x| format!("*.{x}"))
                            .collect(),
                    )],
                });
                e.files.dialog = Some((Asking::Sound, a));
            }
        }
        PICK_VIDEO_REF => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "A reference video to draw over".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Video (MP4, WebM, MOV…)".into(),
                        super::import::VIDEOS
                            .iter()
                            .map(|x| format!("*.{x}"))
                            .collect(),
                    )],
                });
                e.files.dialog = Some((Asking::VideoRef, a));
            }
        }
        IMPORT_FONT => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Import a font for texts".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Fonts".into(),
                        ["*.ttf", "*.otf"].map(String::from).to_vec(),
                    )],
                });
                e.files.dialog = Some((Asking::Font, a));
            }
        }
        REF_ADD => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "A picture to draw from (kept in the project, never in the drawing)"
                        .into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Pictures".into(),
                        ["*.png", "*.jpg", "*.jpeg", "*.webp", "*.gif", "*.bmp"]
                            .map(String::from)
                            .to_vec(),
                    )],
                });
                e.files.dialog = Some((Asking::Reference, a));
            }
        }
        PALETTE_IMPORT | PALETTE_EXPORT => {
            if e.files.dialog.is_none() && !s.home.shown {
                let import = item == PALETTE_IMPORT;
                let a = dialog::ask(Ask {
                    title: if import {
                        "Import a palette: it goes in your app palettes"
                    } else {
                        "Export this palette (.ase for Adobe apps, .gpl for GIMP and Krita)"
                    }
                    .into(),
                    save: !import,
                    name: (!import).then(|| format!("{}.ase", s.palette_name)),
                    filters: if import {
                        vec![(
                            "Palettes".into(),
                            ["*.ase", "*.aco", "*.swatches", "*.gpl"]
                                .map(String::from)
                                .to_vec(),
                        )]
                    } else {
                        vec![
                            ("Adobe swatch exchange".into(), vec!["*.ase".into()]),
                            ("GIMP palette".into(), vec!["*.gpl".into()]),
                        ]
                    },
                });
                e.files.dialog = Some((
                    if import {
                        Asking::PaletteImport
                    } else {
                        Asking::PaletteExport
                    },
                    a,
                ));
            }
        }
        PALETTE_PICTURE => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "A palette from a picture's flat colours (a model sheet)".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Pictures".into(),
                        ["*.png", "*.jpg", "*.jpeg", "*.webp"]
                            .map(String::from)
                            .to_vec(),
                    )],
                });
                e.files.dialog = Some((Asking::PalettePicture, a));
            }
        }
        super::link::PLACE => {
            s.project.note.clear();
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Place a picture linked to its file".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Pictures and layered files".into(),
                        ["*.png", "*.jpg", "*.jpeg", "*.webp"]
                            .map(String::from)
                            .into_iter()
                            .chain(super::link::LAYERED.map(|x| format!("*.{x}")))
                            .collect(),
                    )],
                });
                e.files.dialog = Some((Asking::Link, a));
            }
        }
        crate::shell::gamut_ui::IMPORT | crate::shell::gamut_ui::EXPORT => {
            if e.files.dialog.is_none() && !s.home.shown {
                let import = item == crate::shell::gamut_ui::IMPORT;
                let name = s.gamut.as_ref().map(|m| format!("{}.krayumi-mask", m.name));
                if !import && name.is_none() {
                    return true;
                }
                let a = dialog::ask(Ask {
                    title: if import {
                        "Import a gamut mask"
                    } else {
                        "Export the gamut mask"
                    }
                    .into(),
                    save: !import,
                    name,
                    filters: vec![(
                        "Gamut masks".into(),
                        ["*.krayumi-mask", "*.json"].map(String::from).to_vec(),
                    )],
                });
                e.files.dialog = Some((
                    if import {
                        Asking::GamutImport
                    } else {
                        Asking::GamutExport
                    },
                    a,
                ));
            }
        }
        crate::shell::hose_ui::ADD_PICTURE
        | crate::shell::hose_ui::ADD_SHEET
        | crate::shell::hose_ui::ADD_GIH => {
            if e.files.dialog.is_none() && !s.home.shown {
                use crate::shell::hose_ui as hu;
                let (title, filters, asking) = match item.as_str() {
                    hu::ADD_PICTURE => (
                        "A picture for the image hose (a see-through background works best)",
                        vec!["*.png", "*.webp", "*.jpg", "*.jpeg"],
                        Asking::HosePicture,
                    ),
                    hu::ADD_SHEET => (
                        "A sheet of pictures, cut into the cells set beside the button",
                        vec!["*.png", "*.webp"],
                        Asking::HoseSheet,
                    ),
                    _ => ("A Krita or GIMP image pipe", vec!["*.gih"], Asking::HoseGih),
                };
                let a = dialog::ask(Ask {
                    title: title.into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Pictures".into(),
                        filters.into_iter().map(String::from).collect(),
                    )],
                });
                e.files.dialog = Some((asking, a));
            }
        }
        super::normal_map::EXPORT => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Save the normal map".into(),
                    save: true,
                    name: Some(format!(
                        "{}{}.png",
                        s.project.name,
                        super::normal_map::SUFFIX
                    )),
                    filters: vec![("PNG".into(), vec!["*.png".into()])],
                });
                e.files.dialog = Some((Asking::Normals, a));
            }
        }
        super::pixel_art::SHEET => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Save a sprite sheet (a JSON of its frames goes beside it)".into(),
                    save: true,
                    name: Some(format!("{} sheet.png", s.project.name)),
                    filters: vec![("PNG".into(), vec!["*.png".into()])],
                });
                e.files.dialog = Some((Asking::Sprites, a));
            }
        }
        TILE_PREVIEW => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Save a 3 × 3 preview of the tile".into(),
                    save: true,
                    name: Some(format!("{} tiled.png", s.project.name)),
                    filters: vec![("PNG".into(), vec!["*.png".into()])],
                });
                e.files.dialog = Some((Asking::TilePreview, a));
            }
        }
        super::scene3d::ADD_FILE => {
            if e.files.dialog.is_none() {
                let a = dialog::ask(Ask {
                    title: "Add a 3D model to the scene".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "3D models".into(),
                        ["*.obj", "*.glb", "*.gltf"].map(String::from).to_vec(),
                    )],
                });
                e.files.dialog = Some((Asking::Prop, a));
            }
        }
        super::paint3d::OPEN => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Open a 3D model to paint on".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "3D models".into(),
                        [
                            "*.obj", "*.glb", "*.gltf", "*.usdz", "*.usda", "*.usdc", "*.usd",
                        ]
                        .map(String::from)
                        .to_vec(),
                    )],
                });
                e.files.dialog = Some((Asking::Model, a));
            }
        }
        super::paint3d::EXPORT => {
            if e.files.dialog.is_none() && !s.home.shown && s.paint3d.source.is_some() {
                let a = dialog::ask(Ask {
                    title: "Export the model with its texture".into(),
                    save: true,
                    name: Some(format!(
                        "{}.obj",
                        s.paint3d
                            .source
                            .as_ref()
                            .map_or("Model", |m| m.name.as_str())
                    )),
                    filters: vec![("OBJ".into(), vec!["*.obj".into()])],
                });
                e.files.dialog = Some((Asking::ModelExport, a));
            }
        }
        ARTBOARDS => {
            if e.files.dialog.is_none() && !s.home.shown && !s.artboards.is_empty() {
                let a = dialog::ask(Ask {
                    title: "Export each artboard as a PNG (named after it)".into(),
                    save: true,
                    name: Some(format!("{}.png", s.project.name)),
                    filters: vec![("PNG".into(), vec!["*.png".into()])],
                });
                e.files.dialog = Some((Asking::Artboards, a));
            }
        }
        SVG_ALL => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Export as SVG".into(),
                    save: true,
                    name: Some(format!("{}.svg", s.project.name)),
                    filters: vec![("SVG".into(), vec!["*.svg".into()])],
                });
                e.files.dialog = Some((Asking::SvgAll, a));
            }
        }
        SVG => {
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Export the shapes as SVG".into(),
                    save: true,
                    name: Some(format!("{} shapes.svg", s.project.name)),
                    filters: vec![("SVG".into(), vec!["*.svg".into()])],
                });
                e.files.dialog = Some((Asking::Svg, a));
            }
        }
        IMPORT => {
            s.project.note.clear();
            if e.files.dialog.is_none() && !s.home.shown {
                let a = dialog::ask(Ask {
                    title: "Import a picture as a new layer".into(),
                    save: false,
                    name: None,
                    filters: vec![(
                        "Pictures, PDFs and GIFs".into(),
                        ["*.png", "*.jpg", "*.jpeg", "*.webp", "*.pdf", "*.gif"]
                            .map(String::from)
                            .to_vec(),
                    )],
                });
                e.files.dialog = Some((Asking::Import, a));
            }
        }
        CONFIRM_SAVE => {
            s.project.asking = None;
            if let Some(t) = e.files.then.take() {
                save_then(e, s, Some(t));
            }
        }
        CONFIRM_DISCARD => {
            s.project.asking = None;
            if let Some(t) = e.files.then.take() {
                // (a copy still being written would come back after it's dropped)
                let _ = finish_sketch_autosave(e);
                drop_recovery(s);
                carry_out(e, s, t);
            }
        }
        LEAVE_TOGETHER => {
            s.project.asking = None;
            if let Some(t) = e.files.then.take() {
                super::together::leave(e, s, None);
                first(e, s, t);
            }
        }
        CONFIRM_CANCEL => {
            s.project.asking = None;
            // (a PDF's page drawn to open is let go too)
            e.files.pdf_page = None;
            // (an update's restart put off too)
            if e.files.then == Some(Then::Restart) {
                s.update.restarting = false;
            }
            // (Live collaboration asked for from the start page: its window waits for the new
            // canvas, and there isn't one)
            if s.home.shown {
                s.together.open = false;
                s.together.start.next = None;
            }
            e.files.then = None;
        }
        crate::shell::header::START_PAGE => first(e, s, Then::StartPage),
        QUIT => {
            if s.project.asking.is_none() {
                first(e, s, Then::Quit);
            }
        }
        RESTART => {
            if s.project.asking.is_none() {
                first(e, s, Then::Restart);
            }
        }
        RECOVER_OPEN => {
            s.project.asking = None;
            if let Some((rec, of)) = e.files.offer.take() {
                recover(e, s, &rec, of);
            }
        }
        RECOVER_DISCARD => {
            s.project.asking = None;
            if let Some((rec, _)) = e.files.offer.take() {
                recovery::discard(&rec);
            }
        }
        RECOVER_LATER => {
            s.project.asking = None;
            e.files.offer = None;
        }
        _ => return false,
    }
    true
}

/// `<width>x<height>@<fps>`, each within what a new project takes.
pub fn parse_size(t: &str) -> Option<(u32, u32, u32)> {
    use crate::settings::{FPS_MAX, SIDE_MIN};
    let (size, fps) = t.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    let (w, h, fps): (u32, u32, u32) = (w.parse().ok()?, h.parse().ok()?, fps.parse().ok()?);
    // (as big as this computer's graphics card takes: up to 16K)
    let side = SIDE_MIN..=super::canvas_size::most();
    (side.contains(&w) && side.contains(&h) && (1..=FPS_MAX).contains(&fps)).then_some((w, h, fps))
}

/// File › Import… (Ctrl+I): a picture (PNG, JPEG, WebP) as a new layer, ready to move.
pub const IMPORT: &str = "Import…";

/// File › Export a 3 × 3 tile preview…
pub const TILE_PREVIEW: &str = "Export a 3 × 3 tile preview…";

/// The picture as it shows, three across and three down, as a PNG at `path` (for
/// checking a seamless tile's seams).
pub fn save_tile_preview(e: &Engine, path: &Path) -> Result<(), String> {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let one = e.painter.render_frame(&[], 1, &[]);
    if one.len() != w * h * 4 {
        return Err("the picture couldn’t be made".into());
    }
    let mut out = vec![0u8; w * 3 * h * 3 * 4];
    for ty in 0..3 {
        for y in 0..h {
            let src = &one[y * w * 4..(y + 1) * w * 4];
            let row = (ty * h + y) * w * 3 * 4;
            for tx in 0..3 {
                out[row + tx * w * 4..row + (tx + 1) * w * 4].copy_from_slice(src);
            }
        }
    }
    image::save_buffer(
        path,
        &out,
        (w * 3) as u32,
        (h * 3) as u32,
        image::ColorType::Rgba8,
    )
    .map_err(|e| e.to_string())
}

/// The artboards card's Export each as PNG…
pub const ARTBOARDS: &str = "Export each artboard as PNG…";

/// The drawing library: where a set's pack goes.
pub fn ask_library_export(e: &mut Engine, s: &State, set: super::library::LibSet) {
    if e.files.dialog.is_some() || s.home.shown {
        return;
    }
    let a = dialog::ask(Ask {
        title: "Save the set as a library pack".into(),
        save: true,
        name: Some(format!("{}.krlib", set.name)),
        filters: vec![("Krayumi library pack".into(), vec!["*.krlib".into()])],
    });
    e.files.dialog = Some((Asking::LibExport(set), a));
}

/// A saved rig animation: where its file goes (`.krmove`).
pub fn ask_move_export(e: &mut Engine, s: &State, c: ppstudio::RigCycle) {
    if e.files.dialog.is_some() || s.home.shown {
        return;
    }
    let a = dialog::ask(Ask {
        title: "Save the animation to use in other projects".into(),
        save: true,
        name: Some(format!("{}.krmove", c.name)),
        filters: vec![("Krayumi animation".into(), vec!["*.krmove".into()])],
    });
    e.files.dialog = Some((Asking::MoveExport(c), a));
}

/// A saved rig animation to read in.
pub fn ask_move_import(e: &mut Engine, s: &State) {
    if e.files.dialog.is_some() || s.home.shown {
        return;
    }
    let a = dialog::ask(Ask {
        title: "Add an animation".into(),
        save: false,
        name: None,
        filters: vec![("Krayumi animation".into(), vec!["*.krmove".into()])],
    });
    e.files.dialog = Some((Asking::MoveImport, a));
}

/// The drawing library: a pack to read in.
pub fn ask_library_import(e: &mut Engine, s: &State) {
    if e.files.dialog.is_some() || s.home.shown {
        return;
    }
    let a = dialog::ask(Ask {
        title: "Add a library pack".into(),
        save: false,
        name: None,
        filters: vec![("Krayumi library pack".into(), vec!["*.krlib".into()])],
    });
    e.files.dialog = Some((Asking::LibImport, a));
}

/// Help › Replays… › Share this frame… (where it goes) and Open a replay… (which).
pub fn ask_replay(e: &mut Engine, s: &mut State, share: bool) {
    if e.files.dialog.is_some() || s.home.shown {
        return;
    }
    // (checked before asking where: nothing to share says so straight away)
    if share && let Err(m) = super::replay::make(e, s) {
        s.project.note = format!("Couldn’t share a replay: {m}");
        return;
    }
    let filters = vec![("Krayumi replay".into(), vec!["*.krreplay".into()])];
    let a = dialog::ask(Ask {
        title: if share {
            "Share a replay of this frame's strokes".into()
        } else {
            "Open a replay".into()
        },
        save: share,
        name: share.then(|| format!("{}.krreplay", s.project.name)),
        filters,
    });
    e.files.dialog = Some((
        if share {
            Asking::ReplayShare
        } else {
            Asking::ReplayOpen
        },
        a,
    ));
}

/// Export › For games and the web: what to name the files (they go beside it).
pub fn ask_game_export(e: &mut Engine, s: &mut State) {
    if e.files.dialog.is_some() || s.home.shown {
        return;
    }
    let (ext, kind) = match s.game_export.target {
        3 => ("json", "Lottie"),
        4 => ("riv", "Rive"),
        _ => ("png", "Atlas"),
    };
    let a = dialog::ask(Ask {
        title: "Export for games and the web: name the files".into(),
        save: true,
        name: Some(format!("{}.{ext}", s.project.name)),
        filters: vec![(kind.into(), vec![format!("*.{ext}")])],
    });
    s.game_export.note.clear();
    e.files.dialog = Some((Asking::Game, a));
}

/// Export for screens (#403): what to name the files (they go beside it, `@2x` and so on).
pub fn ask_screens(e: &mut Engine, s: &mut State) {
    if e.files.dialog.is_some() || s.home.shown {
        return;
    }
    let (kind, ext) = super::screens::FORMATS[s.screens.format.min(2)];
    let a = dialog::ask(Ask {
        title: "Export for screens: name the files (sizes get @2x, @3x…)".into(),
        save: true,
        name: Some(format!("{}.{ext}", s.project.name)),
        filters: vec![(kind.into(), vec![format!("*.{ext}")])],
    });
    s.screens.note.clear();
    e.files.dialog = Some((Asking::Screens, a));
}

/// Layers menu (a shape layer's) › Export shapes as SVG…
pub const SVG: &str = "Export shapes as SVG…";
/// File › Export as SVG… (#403): the whole picture, each layer as what it is.
pub const SVG_ALL: &str = "Export as SVG…";

/// A picture read for File › Import…: its name and pixels (straight RGBA8), or why not.
type Imported = Result<(String, u32, u32, Vec<u8>), String>;

/// Reads a picture for Import (off the window's thread), made to fit `w` × `h` if it's
/// bigger (as the current app places a picture).
pub fn read_picture(path: &Path, w: u32, h: u32) -> Imported {
    let img = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let img = if img.width() > w || img.height() > h {
        img.resize(w, h, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok((stem(path), rgba.width(), rgba.height(), rgba.into_raw()))
}

/// A picture's file imported as a new layer, as File › Import… imports one (read off the
/// window's thread).
pub fn import_path(e: &mut Engine, path: PathBuf) {
    let (w, h) = (e.painter.width(), e.painter.height());
    e.files.importing = Some(listing::Pending::start(move || read_picture(&path, w, h)));
}

/// A picture pasted from the system's clipboard (its file's bytes) imported as a new layer
/// named "Pasted picture", as the current app's paste of one.
pub fn import_bytes(e: &mut Engine, bytes: Vec<u8>) {
    let (w, h) = (e.painter.width(), e.painter.height());
    e.files.importing = Some(listing::Pending::start(move || {
        let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        let img = if img.width() > w || img.height() > h {
            img.resize(w, h, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        Ok((
            "Pasted picture".to_string(),
            rgba.width(),
            rgba.height(),
            rgba.into_raw(),
        ))
    }));
}

/// Files dropped on the window: a project opens ("Save first?" as Open asks), a picture
/// comes in as a new layer, brush files go to My brushes. Whether any was taken.
pub fn dropped(e: &mut Engine, s: &mut State, paths: Vec<PathBuf>) -> bool {
    let ext = |p: &PathBuf| {
        p.extension()
            .map(|x| x.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };
    let mut any = false;
    // (a Photoshop file, dropped, opens as a project too)
    if let Some(p) = paths.iter().find(|p| {
        [
            "krayumi",
            "ppstudio",
            "psd",
            "psb",
            "kra",
            "procreate",
            "clip",
            "aseprite",
            "ase",
        ]
        .contains(&ext(p).as_str())
    }) {
        s.project.note.clear();
        first(e, s, Then::OpenPath(p.clone()));
        return true;
    }
    if let Some(p) = paths
        .iter()
        .find(|p| ["png", "jpg", "jpeg", "webp"].contains(&ext(p).as_str()))
    {
        import_path(e, p.clone());
        any = true;
    }
    // a PDF: which page, at what resolution, as a layer or a project; a GIF: its frames on
    // the timeline, each held as long as it shows
    if let Some(p) = paths.iter().find(|p| ext(p) == "pdf") {
        super::pdf_in::pick(e, s, p);
        any = true;
    } else if let Some(p) = paths.iter().find(|p| ext(p) == "gif") {
        super::import::import_gif(e, s, p);
        any = true;
    }
    // sound files: added on the frame shown
    for p in paths
        .iter()
        .filter(|p| super::sound::SOUND_TYPES.contains(&ext(p).as_str()))
    {
        add_sound_file(e, s, p);
        any = true;
    }
    // palette files: into the app palettes
    let palettes: Vec<PathBuf> = paths
        .iter()
        .filter(|p| crate::shell::palette_files::is_palette(p))
        .cloned()
        .collect();
    if !palettes.is_empty() {
        s.project.note = crate::shell::palettes::import_files(s, &palettes);
        crate::shell::tour::did(s, format!("act:{}", crate::shell::palettes::IMPORTED));
        any = true;
    }
    let brushes: Vec<PathBuf> = paths
        .iter()
        .filter(|p| ["myb", "abr", "brush", "brushset", "sut", "sutg"].contains(&ext(p).as_str()))
        .cloned()
        .collect();
    if !brushes.is_empty() {
        crate::shell::brushes_ui::import_paths(s, brushes);
        any = true;
    }
    any
}

/// The palette shown written to `p`: GIMP's format for a `.gpl` name, else Adobe's
/// (`.ase` added when the name has neither).
fn export_palette(s: &State, p: &mut PathBuf) -> Result<(), String> {
    let fp = crate::shell::palettes::shown_as_file(s);
    let gpl = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gpl"));
    if !gpl && !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ase")) {
        p.as_mut_os_string().push(".ase");
    }
    let bytes = if gpl {
        crate::shell::palette_files::write_gpl(&fp).into_bytes()
    } else {
        crate::shell::palette_files::write_ase(&fp)
    };
    std::fs::write(&*p, bytes).map_err(|e| e.to_string())
}

/// A sound file read and added on the frame shown.
fn add_sound_file(e: &mut Engine, s: &mut State, p: &Path) {
    let name = p
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    match std::fs::metadata(p) {
        Ok(m) if m.len() as usize > ppstudio::AUDIO_MAX => {
            s.project.note = format!("{name} is too big to add.");
        }
        _ => match std::fs::read(p) {
            Ok(b) => {
                super::sound::add_sound(e, s, &name, b);
            }
            Err(err) => s.project.note = format!("Couldn’t read {name}: {err}"),
        },
    }
}

/// File › Versions… (the open project's version history).
pub const VERSIONS: &str = "Versions…";

/// `then`, asking "Save first?" when there are unsaved changes (unless Settings says not
/// to ask: then the changes are kept in a recovery copy, offered at the next start).
/// Whether "Save first?" is waiting to do `then`.
pub fn waiting_for(e: &Engine, then: &Then) -> bool {
    e.files.then.as_ref() == Some(then)
}

pub fn first(e: &mut Engine, s: &mut State, then: Then) {
    if e.files.dialog.is_some() || s.project.asking.is_some() {
        return;
    }
    // drawing together: another project here leaves the session (asked first; quitting
    // leaves it anyway)
    if e.together.live() && !matches!(then, Then::Quit | Then::Restart) {
        s.project.asking = Some(Question {
            title: "Leave Live collaboration?".into(),
            detail: "You're drawing with others on this canvas. Going to another one leaves \
                     the session: they keep drawing without you, and you can join again \
                     with the invite code."
                .into(),
            buttons: vec![
                ("Leave".into(), LEAVE_TOGETHER.into(), Kind::Primary),
                ("Stay".into(), CONFIRM_CANCEL.into(), Kind::Ghost),
            ],
            dismiss: CONFIRM_CANCEL.into(),
        });
        e.files.then = Some(then);
        return;
    }
    // (the start page replaces nothing: the project stays open behind it)
    if then == Then::StartPage {
        carry_out(e, s, then);
        return;
    }
    // always saved (#1144): written now, then on; never asked
    if s.project.unsaved
        && s.settings.always_save
        && e.files.always_failed.is_none()
        && let Some(path) = always_path(e, s)
    {
        start_save(e, s, &path, Some(then));
        return;
    }
    // (kept as a recovery copy; a sketchbook's copy that couldn't be written is asked about)
    if s.project.unsaved && !s.settings.ask_to_save && keep_unsaved(e, s) {
        carry_out(e, s, then);
        return;
    }
    if s.project.unsaved {
        let title = if then == Then::Restart {
            format!("Save the changes to {} before updating?", s.project.name)
        } else if then == Then::Quit {
            format!("Save the changes to {} before quitting?", s.project.name)
        } else {
            format!("Save the changes to {} first?", s.project.name)
        };
        s.project.asking = Some(Question {
            title,
            detail: "Your changes are lost if you don’t save them.".into(),
            buttons: vec![
                ("Save".into(), CONFIRM_SAVE.into(), Kind::Primary),
                ("Don’t save".into(), CONFIRM_DISCARD.into(), Kind::Secondary),
                ("Cancel".into(), CONFIRM_CANCEL.into(), Kind::Ghost),
            ],
            dismiss: CONFIRM_CANCEL.into(),
        });
        e.files.then = Some(then);
    } else {
        carry_out(e, s, then);
    }
}

/// Unsaved changes left without asking (Settings): kept in a recovery copy, written before
/// anything else replaces the document (a quit waits for it).
/// The unsaved work kept as a recovery copy (left for the next start). False: a
/// sketchbook's copy couldn't be written (nothing is dropped then: it's asked about).
fn keep_unsaved(e: &mut Engine, s: &mut State) -> bool {
    if e.files.saving.is_some() {
        // (one being written finishes first)
        wait_for_save(e, s);
    }
    // (a sketchbook's earlier copy first: this one is written after it, never alongside)
    let _ = finish_sketch_autosave(e);
    autosave(e, s);
    // (a sketchbook's copy is written on its own thread: waited for, as it's all there is)
    if e.sketch.is_some() {
        match finish_sketch_autosave(e) {
            Some(Ok(())) => {}
            Some(Err(err)) => {
                s.project.note = format!("Couldn’t keep a copy of the sketchbook: {err}");
                return false;
            }
            None => return false,
        }
    }
    // (written: the copy is left for the next start, not dropped with the document)
    take_written(e, s, Some(Duration::from_secs(60)));
    s.project.recovery = None;
    true
}

/// A sketchbook's recovery copy being written, waited for: how it went (None: none was).
fn finish_sketch_autosave(e: &mut Engine) -> Option<Result<(), String>> {
    let t = e.files.sketch_autosave.take()?;
    Some(
        t.join()
            .unwrap_or_else(|_| Err("the copy's writing stopped".into())),
    )
}

fn carry_out(e: &mut Engine, s: &mut State, then: Then) {
    match then {
        Then::StartPage => s.home.show_from_studio(),
        Then::New => {
            new(e, s);
            s.home.hide();
        }
        Then::NewSized(w, h, fps, p3, deep, grey) => {
            if std::mem::take(&mut e.files.new_draw) {
                s.workspace = crate::state::Workspace::Draw;
            }
            new_sized(e, s, w, h);
            s.fps = fps;
            s.grey.on = grey;
            e.greyscale = grey;
            if p3 {
                e.painter.set_space(krayumi_export::Space::DisplayP3);
            }
            e.files.doc.deep = deep;
            s.project.deep = deep;
            mark_saved(e, s);
            s.home.hide();
        }
        Then::NewSketch => super::sketch::start_new(e, s),
        Then::Recover(rec) => {
            let of = recovery::of(&rec);
            if recover(e, s, &rec, of) {
                s.home.hide();
            }
        }
        Then::OpenVersion(v) => {
            if let Some(project) = s.project.path.clone() {
                open_version(e, s, &v, &project);
            }
        }
        Then::OpenStarter(p, name) => {
            if open_file(e, s, &p, false) {
                // (untitled: Save asks where, and the pack's own file stays as it is)
                s.project.name = name;
                s.project.path = None;
                s.home.hide();
            }
        }
        Then::Open => {
            // (the start page stays until a project opens)
            if e.files.dialog.is_none() {
                let a = dialog::ask(Ask {
                    title: "Open a project".into(),
                    save: false,
                    name: None,
                    filters: vec![
                        (
                            "Krayumi projects and other apps' files".into(),
                            vec![
                                "*.krayumi".into(),
                                "*.ppstudio".into(),
                                "*.krsketch".into(),
                                "*.psd".into(),
                                "*.psb".into(),
                                "*.kra".into(),
                                "*.procreate".into(),
                                "*.clip".into(),
                                "*.aseprite".into(),
                                "*.ase".into(),
                            ],
                        ),
                        (FILTER.into(), vec!["*.krayumi".into(), "*.ppstudio".into()]),
                        ("Krayumi sketchbooks".into(), vec!["*.krsketch".into()]),
                        ("Photoshop".into(), vec!["*.psd".into(), "*.psb".into()]),
                        ("Krita".into(), vec!["*.kra".into()]),
                        ("Procreate".into(), vec!["*.procreate".into()]),
                        ("Clip Studio Paint".into(), vec!["*.clip".into()]),
                        ("Aseprite".into(), vec!["*.aseprite".into(), "*.ase".into()]),
                    ],
                });
                e.files.dialog = Some((Asking::Open, a));
            }
        }
        Then::OpenPath(p) => {
            if open_path(e, s, &p) {
                s.home.hide();
            }
        }
        Then::OpenPdfPage => {
            if let Some((name, w, h, rgba, dpi)) = e.files.pdf_page.take() {
                let read = krayumi_export::psd_read::ReadPsd {
                    width: w,
                    height: h,
                    layers: vec![krayumi_export::psd_read::ReadLayer {
                        name: name.clone(),
                        rgba,
                        opacity: 1.0,
                        blend: "normal".into(),
                        visible: true,
                        clip: false,
                        mask: None,
                        group: 0,
                        style: None,
                        adjust: None,
                        fill: None,
                        text: None,
                    }],
                    groups: Vec::new(),
                    notes: Vec::new(),
                    space: krayumi_export::Space::Srgb,
                    animation: None,
                    dpi: Some(dpi as f64),
                };
                if open_read(e, s, name, Ok(read)) {
                    s.home.hide();
                }
            }
        }
        // (a save still being written finishes first)
        Then::Quit => match &mut e.files.saving {
            Some(sv) if sv.then.is_none() => sv.then = Some(Then::Quit),
            Some(_) => {}
            None => s.quit_now = true,
        },
        Then::Restart => match &mut e.files.saving {
            Some(sv) if sv.then.is_none() => sv.then = Some(Then::Restart),
            Some(_) => {}
            None => s.quit_now = true,
        },
    }
}

/// The window asks to close: at once with nothing unsaved, else "Save first?" (Save:
/// closes once saved; Don't save: closes; Cancel: stays). [`State::quit_now`] says when.
pub fn quit_requested(e: &mut Engine, s: &mut State) {
    apply(e, s, &Action::File(QUIT.into()));
}

/// Save to the project's file (Save as… when it has none), then `then`.
fn save_then(e: &mut Engine, s: &mut State, then: Option<Then>) {
    match s.project.path.clone() {
        Some(p) => start_save(e, s, &p, then),
        None => ask_save_as(e, s, then),
    }
}

fn ask_save_as(e: &mut Engine, s: &State, then: Option<Then>) {
    if e.files.dialog.is_some() {
        return;
    }
    if e.sketch.is_some() {
        let a = dialog::ask(Ask {
            title: "Save the sketchbook".into(),
            save: true,
            name: Some(format!("{}.{}", s.project.name, super::sketch::EXT)),
            filters: vec![(
                "Krayumi sketchbook".into(),
                vec![format!("*.{}", super::sketch::EXT)],
            )],
        });
        e.files.dialog = Some((Asking::SaveAs(then), a));
        return;
    }
    let a = dialog::ask(Ask {
        title: "Save the project".into(),
        save: true,
        name: Some(format!("{}.krayumi", s.project.name)),
        filters: vec![(FILTER.into(), vec!["*.krayumi".into()])],
    });
    e.files.dialog = Some((Asking::SaveAs(then), a));
}

/// The document replaced: a new painter, and the frames and tools set up afresh for it.
pub(super) fn replace(e: &mut Engine, s: &mut State, painter: Painter) {
    // (a sketchbook is made one again by its own code: a new document is an ordinary one)
    e.sketch = None;
    s.sketch = Default::default();
    // (a drill or warm-up belongs to its own canvas: another document ends it, so its card
    // doesn't follow you into the project you open next; one asked for starts after this)
    s.drills.session = None;
    s.view.doc_w = painter.width();
    s.view.doc_h = painter.height();
    e.painter = painter;
    e.frames = Default::default();
    e.lines = Default::default();
    e.tools = Default::default();
    e.float = None;
    e.stroking = None;
    e.tap = None;
    // (Shift+click's line starts from nothing in the new document; its line ends read again)
    e.last_end = None;
    e.ink_ends = Default::default();
    s.moving = None;
    s.playing = false;
    s.tooling = fresh_tooling(&s.tooling);
    // (an opened project brings its own)
    s.artboards.clear();
    s.board = crate::shell::moodboard_ui::Board::empty(s.board.open);
    s.paint3d = Default::default();
    e.paint3d = Default::default();
    // (an opened project brings its own clips; their copies are found again once it's in)
    s.anim_clips.clear();
    s.clip_uses.clear();
    s.clips_card = None;
    s.walk = None;
    s.boil = None;
    s.perform = None;
    e.perform = Default::default();
    s.fill_check = None;
    s.colour_script = Default::default();
    s.light = None;
    s.track = None;
    s.pencil = None;
    s.pencil_layer = None;
    e.camera.stop();
    e.fill_check = Default::default();
    s.shake = None;
    s.shots.close();
    e.clips = Default::default();
    s.doc_id = s.doc_id.wrapping_add(1);
}

/// Whether nothing is unsaved now (as last saved, or opened).
pub fn is_clean(e: &Engine, s: &State) -> bool {
    !s.project.unsaved
        && e.files
            .saved
            .as_ref()
            .is_some_and(|v| *v == Snapshot::of(s))
        && e.painter.history_changes() == e.files.saved_edits
}

/// Going to another cut isn't a change: the sheet as it is now counts as saved (when it
/// was before).
pub fn mark_clean(e: &mut Engine, s: &State) {
    e.files.saved = Some(Snapshot::of(s));
    e.files.saved_edits = e.painter.history_changes();
}

/// What's open now is what's saved.
pub(crate) fn mark_saved(e: &mut Engine, s: &mut State) {
    // (a document just opened or made: its sound's clips first, as they're saved)
    super::sound::load_doc(e, s, Instant::now());
    // (animated clips' places: their copies as the file has them)
    super::clips::adopt(e, s);
    e.files.saved_edits = e.painter.history_changes();
    e.files.saved = Some(Snapshot::of(s));
    e.files.unsaved_since = None;
    e.files.autosaved = None;
    e.files.autosaved_as = None;
    s.project.unsaved = false;
}

/// A new, empty project of Settings' new-project size and frame rate (1920 × 1080, 24 fps
/// unless changed), one layer, one empty cel.
pub fn new(e: &mut Engine, s: &mut State) {
    let (w, h, fps) = (
        s.settings.new_width,
        s.settings.new_height,
        s.settings.new_fps,
    );
    new_sized(e, s, w, h);
    s.fps = fps;
    mark_saved(e, s);
}

/// A new, empty project `w` × `h` (joining a shared project opens one of its size).
pub fn new_sized(e: &mut Engine, s: &mut State, w: u32, h: u32) {
    replace(e, s, Painter::new(w, h));
    s.layers = vec![Layer {
        name: "Layer 1".into(),
        visible: true,
        locked: false,
        kind: 'C',
        ..Default::default()
    }];
    let mut t = Track::new(0, 'C');
    t.cels.push(Cel::new(0, 1, Mark::None));
    s.sheet = Sheet {
        tracks: vec![t],
        ..Default::default()
    };
    s.frames = 1;
    s.frame = 0;
    s.fps = 24;
    s.active_layer = 0;
    s.cut_name = "Cut 1".into();
    s.cuts = Default::default();
    (s.palette_name, s.palette) = default_palette();
    s.notes.clear();
    s.grey = Default::default();
    e.greyscale = false;
    s.normals = Default::default();
    s.sprite = Default::default();
    s.ref_credits.clear();
    s.normal_ui = None;
    super::frames::derive(s);
    super::frames::tick(e, s, Instant::now());
    e.painter.clear_history();
    e.files.doc = Doc::default();
    s.project.name = "Untitled".into();
    s.project.path = None;
    s.project.scene = "Scene 1".into();
    s.project.recovery = None;
    mark_saved(e, s);
}

/// Opens `path` (an error shows under the title; nothing else changes then).
pub fn open_path(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    open_file(e, s, path, true)
}

/// Opens `path` in an engine of its own, off the window (the gallery's export): not added
/// to the recent projects, and nothing of the start (recovery copies) looked at.
pub fn open_aside(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    e.files.started = true;
    open_file(e, s, path, false)
}

/// Whether a file is a Photoshop, Krita, Procreate, Clip Studio or Aseprite document
/// (opened as a new project).
pub fn is_psd(path: &Path) -> bool {
    path.extension().and_then(|x| x.to_str()).is_some_and(|x| {
        ["psd", "psb", "kra", "procreate", "clip", "aseprite", "ase"]
            .iter()
            .any(|k| x.eq_ignore_ascii_case(k))
    })
}

/// A file's extension, lower case.
fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|x| x.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// A Photoshop document as a project (the current app's `psdToDoc`): its size, its layers
/// (names, opacity, blend, visibility, clipping, masks) and groups, on one frame at the
/// project's frame rate. Nothing kept: no layers becomes one empty layer to draw on.
/// Layers laid over each other as a frame shows them (straight RGBA, normal blending, each at
/// its opacity, through its mask; hidden ones left out).
fn flattened(layers: &[&krayumi_export::psd_read::ReadLayer], n: usize) -> Vec<u8> {
    let mut out = vec![0f32; n * 4];
    for l in layers.iter().filter(|l| l.visible) {
        for i in 0..n {
            let m = l.mask.as_ref().map_or(1.0, |m| m[i] as f32 / 255.0);
            let a = l.rgba[i * 4 + 3] as f32 / 255.0 * l.opacity * m;
            if a <= 0.0 {
                continue;
            }
            let o = &mut out[i * 4..i * 4 + 4];
            let oa = o[3] + a * (1.0 - o[3]);
            for k in 0..3 {
                let c = l.rgba[i * 4 + k] as f32 / 255.0;
                o[k] = (c * a + o[k] * o[3] * (1.0 - a)) / oa.max(1e-6);
            }
            o[3] = oa;
        }
    }
    out.iter()
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// An animation read (a Procreate file's Animation Assist) as a project: the layers no frame
/// has (the background) as layers shown all through, and the frames as drawings of one layer,
/// "Animation", each flattened and held as long as it was.
fn animation_project(
    r: &krayumi_export::psd_read::ReadPsd,
    a: &krayumi_export::psd_read::ReadAnimation,
) -> Result<Vec<u8>, String> {
    let app = format!("Krayumi {}", env!("CARGO_PKG_VERSION"));
    let mut p = ppstudio::Project::new(&app, &save::now_rfc3339(), r.width, r.height, a.fps.max(1));
    p.manifest.canvas.space = r.space;
    p.manifest.canvas.dpi = r
        .dpi
        .map(|d| d.round() as u32)
        .filter(|d| (1..=crate::state::MOST_DPI).contains(d));
    let n = (r.width * r.height) as usize;
    let in_frames: std::collections::HashSet<usize> =
        a.frames.iter().flat_map(|f| f.0.iter().copied()).collect();
    let layer =
        |id: u32, name: &str, l: Option<&krayumi_export::psd_read::ReadLayer>| ppstudio::Layer {
            id,
            name: name.chars().take(60).collect(),
            visible: l.is_none_or(|l| l.visible),
            opacity: l.map_or(1.0, |l| l.opacity.clamp(0.0, 1.0)),
            blend: l.map_or("normal".into(), |l| l.blend.clone()),
            locked: false,
            alpha_lock: false,
            clip: false,
            imported: false,
            group: 0,
            adjust: None,
            style: None,
            text: None,
            lines: false,
            fill: None,
            smart: None,
            copy_of: None,
            link: None,
            shape: None,
        };
    // the layers shown all through (the background), bottom first
    let mut always = Vec::new();
    for (i, l) in r
        .layers
        .iter()
        .enumerate()
        .filter(|(i, _)| !in_frames.contains(i))
    {
        let id = always.len() as u32 + 1;
        let d = format!("B{id}");
        p.put_drawing(&d, &l.rgba, l.mask.as_deref())
            .map_err(|e| e.to_string())?;
        p.manifest
            .layers
            .push(layer(id, &l.name, Some(&r.layers[i])));
        always.push((id, d));
    }
    let anim_id = always.len() as u32 + 1;
    p.manifest.layers.push(layer(anim_id, "Animation", None));
    let mut frames = Vec::new();
    for (k, (idx, hold)) in a.frames.iter().enumerate() {
        let ls: Vec<&krayumi_export::psd_read::ReadLayer> =
            idx.iter().filter_map(|&i| r.layers.get(i)).collect();
        let d = format!("F{}", k + 1);
        p.put_drawing(&d, &flattened(&ls, n), None)
            .map_err(|e| e.to_string())?;
        let mut cels: std::collections::BTreeMap<u32, String> =
            always.iter().map(|(id, d)| (*id, d.clone())).collect();
        cels.insert(anim_id, d);
        frames.push(ppstudio::Frame {
            cels: cels.into_iter().collect(),
            hold: (*hold).max(1),
        });
    }
    p.manifest.active_layer = anim_id;
    p.manifest.timeline.frames = frames;
    let mut out = std::io::Cursor::new(Vec::new());
    p.write(&mut out).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// The frame rate an Aseprite file's frame durations (ms) play at, and each frame's hold
/// there: the shortest duration is one frame (at most 60 a second, at least 1), the rest
/// held as near as whole frames go. Whether every duration came out exact.
pub fn aseprite_timing(durations: &[u32]) -> (u32, Vec<u32>, bool) {
    let shortest = durations
        .iter()
        .copied()
        .filter(|&d| d > 0)
        .min()
        .unwrap_or(100);
    let fps = ((1000.0 / shortest as f64).round() as u32).clamp(1, 60);
    let frame_ms = 1000.0 / fps as f64;
    let holds: Vec<u32> = durations
        .iter()
        .map(|&d| ((d as f64 / frame_ms).round() as u32).max(1))
        .collect();
    let exact = durations
        .iter()
        .zip(&holds)
        .all(|(&d, &h)| (h as f64 * frame_ms - d as f64).abs() < 1.0);
    (fps, holds, exact)
}

/// An Aseprite file as a project: its layers (and groups) as layers, its frames as one cut
/// with each frame held for its duration, linked cels as one drawing shown again, its tags
/// as markers, its palette as palettes, its slices kept (`extra.asepriteSlices`), and
/// pixel-art mode on. With what didn't come in as it was.
pub fn aseprite_project(
    r: &krayumi_export::aseprite_read::ReadAseprite,
) -> Result<(Vec<u8>, Vec<String>), String> {
    if r.layers.is_empty() {
        return Err("an Aseprite file with no layers".into());
    }
    use std::collections::BTreeMap;
    let (fps, holds, exact) = aseprite_timing(&r.durations);
    let app = format!("Krayumi {}", env!("CARGO_PKG_VERSION"));
    let mut p = ppstudio::Project::new(&app, &save::now_rfc3339(), r.width, r.height, fps);
    for (i, px) in r.pictures.iter().enumerate() {
        p.put_drawing(&format!("A{}", i + 1), px, None)
            .map_err(|e| e.to_string())?;
    }
    let mut tracks: BTreeMap<u32, Vec<ppstudio::Exposure>> = BTreeMap::new();
    for (i, l) in r.layers.iter().enumerate() {
        let id = i as u32 + 1;
        p.manifest.layers.push(ppstudio::Layer {
            id,
            name: l.name.chars().take(60).collect(),
            visible: l.visible,
            opacity: l.opacity.clamp(0.0, 1.0),
            blend: l.blend.clone(),
            locked: false,
            alpha_lock: false,
            clip: false,
            imported: false,
            group: l.group as u32,
            adjust: None,
            style: None,
            text: None,
            lines: false,
            fill: None,
            smart: None,
            copy_of: None,
            link: None,
            shape: None,
        });
        let mut track: Vec<ppstudio::Exposure> = Vec::new();
        for (f, &hold) in holds.iter().enumerate() {
            let drawing = r.cels[i]
                .get(f)
                .copied()
                .flatten()
                .map(|k| format!("A{}", k + 1));
            match track.last_mut() {
                Some(last) if last.drawing == drawing => last.length += hold,
                _ => track.push(ppstudio::Exposure {
                    drawing,
                    length: hold,
                }),
            }
        }
        tracks.insert(id, track);
    }
    p.manifest.groups = r
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| ppstudio::Group {
            id: i as u32 + 1,
            name: g.name.chars().take(60).collect(),
            visible: g.visible,
            opacity: g.opacity.clamp(0.0, 1.0),
            parent: g.parent as u32,
            blend: g.blend.clone(),
        })
        .collect();
    // tags → markers where each starts (frames counted in the project's, held, frames)
    let starts: Vec<u32> = holds
        .iter()
        .scan(0u32, |at, &h| {
            let here = *at;
            *at += h;
            Some(here)
        })
        .collect();
    let markers = r
        .tags
        .iter()
        .filter_map(|t| {
            let at = *starts.get(t.from as usize)?;
            let mut label = format!("{} (frames {}–{})", t.name, t.from + 1, t.to + 1);
            if t.direction != "forward" {
                label.push_str(&format!(", {}", t.direction.replace('-', " ")));
            }
            Some(ppstudio::Marker {
                frame: at,
                label: label.chars().take(200).collect(),
                strength: None,
            })
        })
        .collect();
    let mut scene = load::new_scene(
        "Scene 1",
        ppstudio::Cut {
            name: "Cut 1".into(),
            tracks,
            ..Default::default()
        },
    );
    scene.markers = markers;
    p.manifest.timeline.scenes = vec![scene];
    p.manifest.timeline.frames = ppstudio::Timeline::flatten(&p.manifest.timeline.scenes, &[]);
    // the palette, 64 colours a palette (see-through colours keep their colour)
    let named: Vec<ppstudio::PaletteColour> = r
        .palette
        .iter()
        .enumerate()
        .map(|(i, (c, name))| ppstudio::PaletteColour {
            name: if name.trim().is_empty() {
                format!("Colour {}", i + 1)
            } else {
                name.chars().take(ppstudio::PALETTE_NAME_MAX).collect()
            },
            hex: format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]),
        })
        .collect();
    let parts = named.chunks(ppstudio::PALETTE_COLOURS_MAX).count();
    p.manifest.timeline.palettes = named
        .chunks(ppstudio::PALETTE_COLOURS_MAX)
        .take(ppstudio::PALETTES_MAX)
        .enumerate()
        .map(|(i, c)| ppstudio::Palette {
            name: if parts == 1 {
                "Aseprite palette".into()
            } else {
                format!("Aseprite palette {}", i + 1)
            },
            colours: c.to_vec(),
        })
        .collect();
    let mut extra = serde_json::json!({ "scene": 0, "cut": 0, "frame": 0 });
    let on = super::pixel_art::PixelArt {
        on: true,
        ..Default::default()
    };
    if let Some(v) = super::pixel_art::to_json(&on) {
        extra["pixelArt"] = v;
    }
    if !r.slices.is_empty() {
        extra["asepriteSlices"] = serde_json::json!(
            r.slices
                .iter()
                .map(|s| serde_json::json!({ "name": s.name, "keys": s.keys }))
                .collect::<Vec<_>>()
        );
    }
    // its tags and slices as the sprite's (S19-T15): tags over the project's frames
    let tags: Vec<serde_json::Value> = r
        .tags
        .iter()
        .filter_map(|t| {
            let from = *starts.get(t.from as usize)?;
            let to = starts.get(t.to as usize)? + holds.get(t.to as usize)?.saturating_sub(1);
            let dir = match t.direction.as_str() {
                "reverse" => 1,
                "ping-pong" | "pingpong" | "ping-pong-reverse" => 2,
                _ => 0,
            };
            Some(serde_json::json!({
                "name": t.name.chars().take(60).collect::<String>(),
                "from": from,
                "to": to.max(from),
                "dir": dir,
            }))
        })
        .collect();
    let slices: Vec<serde_json::Value> = r
        .slices
        .iter()
        .filter_map(|s| {
            let (_, b) = s.keys.first()?;
            let v = b.map(|x| x.max(0) as u32);
            Some(serde_json::json!({
                "name": s.name.chars().take(60).collect::<String>(),
                "rect": v,
            }))
        })
        .collect();
    if !tags.is_empty() || !slices.is_empty() {
        extra["sprite"] = serde_json::json!({ "tags": tags, "slices": slices });
    }
    p.manifest.extra = extra;
    p.manifest.active_layer = r.layers.len() as u32;
    let mut notes = r.notes.clone();
    if !exact {
        notes.push(format!(
            "Frame times were rounded to whole frames at {fps} frames a second."
        ));
    }
    if r.palette.iter().any(|(c, _)| c[3] < 255) {
        notes.push("See-through palette colours came in solid.".into());
    }
    if named.len() > ppstudio::PALETTES_MAX * ppstudio::PALETTE_COLOURS_MAX {
        notes.push("Only the palette's first 2048 colours came in.".into());
    }
    if !r.slices.is_empty() {
        notes.push("Slices came in as the sprite's slices (View › Game sprite).".into());
    }
    let mut out = std::io::Cursor::new(Vec::new());
    p.write(&mut out).map_err(|e| e.to_string())?;
    Ok((out.into_inner(), notes))
}

/// The app's text (its JSON) as a PSD's type layer reads it: each run's whole look, the
/// first from letter 0. None for a text turned (it goes as its pixels) or unreadable.
pub fn text_for_psd(json: &str) -> Option<krayumi_export::psd_text::ReadText> {
    use krayumi_export::psd_text::{ReadRun, ReadText};
    let s = super::tools::text::parse_text(json)?;
    if s.rotate.rem_euclid(360.0).abs() > 0.01 || s.text.trim().is_empty() {
        return None;
    }
    let rgb = |c: &str| {
        let n = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0);
        [16u32, 8, 0].map(|k| ((n >> k) & 255) as f32 / 255.0)
    };
    let n = s.text.chars().count();
    let mut cuts: Vec<usize> = std::iter::once(0)
        .chain(s.runs.iter().map(|r| r.from).filter(|&f| f > 0 && f < n))
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let runs = cuts
        .into_iter()
        .map(|from| {
            let l = s.look_at(from);
            ReadRun {
                from,
                size: l.size,
                color: rgb(&l.color),
                font: l.font,
                bold: l.bold,
                italic: l.italic,
                underline: l.underline,
            }
        })
        .collect();
    Some(ReadText {
        text: s.text.clone(),
        runs,
        align: s.align.clone(),
        line_height: s.line_height,
        letter_spacing: s.letter_spacing,
        x: s.x,
        y: s.y,
        width: s.width,
    })
}

/// A text layer read from another app's file as the app's own text (its JSON): the first
/// run's look the text's, the others as styled runs.
pub fn text_of(t: &krayumi_export::psd_text::ReadText) -> String {
    use super::tools::text::{TextRun, TextSpec};
    let hex = |c: [f32; 3]| {
        let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        format!("#{:02x}{:02x}{:02x}", b[0], b[1], b[2])
    };
    let font = |f: &str| {
        if f.trim().is_empty() {
            "sans-serif".to_string()
        } else {
            f.chars().take(100).collect()
        }
    };
    let first = t.runs.first().cloned().unwrap_or_default();
    let spec = TextSpec {
        text: t.text.clone(),
        font: font(&first.font),
        size: first
            .size
            .clamp(super::tools::text::SIZE_MIN, super::tools::text::SIZE_MAX),
        color: hex(first.color),
        bold: first.bold,
        italic: first.italic,
        underline: first.underline,
        align: t.align.clone(),
        line_height: t.line_height,
        letter_spacing: t.letter_spacing,
        x: t.x,
        y: t.y,
        width: t.width,
        runs: t
            .runs
            .iter()
            .skip(1)
            .map(|r| TextRun {
                from: r.from,
                size: Some(
                    r.size
                        .clamp(super::tools::text::SIZE_MIN, super::tools::text::SIZE_MAX),
                ),
                color: Some(hex(r.color)),
                font: Some(font(&r.font)),
                bold: Some(r.bold),
                italic: Some(r.italic),
                underline: Some(r.underline),
            })
            .collect(),
        ..TextSpec::default()
    };
    super::tools::text::text_json(&spec)
}

pub fn psd_project(r: &krayumi_export::psd_read::ReadPsd, fps: u32) -> Result<Vec<u8>, String> {
    if let Some(a) = r.animation.as_ref().filter(|a| !a.frames.is_empty()) {
        return animation_project(r, a);
    }
    let app = format!("Krayumi {}", env!("CARGO_PKG_VERSION"));
    let mut p = ppstudio::Project::new(&app, &save::now_rfc3339(), r.width, r.height, fps.max(1));
    // (a file with a Display P3 profile opens as a P3 project)
    p.manifest.canvas.space = r.space;
    p.manifest.canvas.dpi = r
        .dpi
        .map(|d| d.round() as u32)
        .filter(|d| (1..=crate::state::MOST_DPI).contains(d));
    let mut frame = ppstudio::Frame {
        cels: Default::default(),
        hold: 1,
    };
    let blank;
    let layers: Vec<&krayumi_export::psd_read::ReadLayer> = if r.layers.is_empty() {
        blank = krayumi_export::psd_read::ReadLayer {
            name: "Layer 1".into(),
            rgba: vec![0; (r.width * r.height * 4) as usize],
            opacity: 1.0,
            blend: "normal".into(),
            visible: true,
            clip: false,
            mask: None,
            group: 0,
            style: None,
            adjust: None,
            fill: None,
            text: None,
        };
        vec![&blank]
    } else {
        r.layers.iter().collect()
    };
    for (i, l) in layers.iter().enumerate() {
        let id = i as u32 + 1;
        let d = format!("D{id}");
        p.put_drawing(&d, &l.rgba, l.mask.as_deref())
            .map_err(|e| e.to_string())?;
        frame.cels.insert(id, d);
        p.manifest.layers.push(ppstudio::Layer {
            id,
            name: l.name.chars().take(60).collect(),
            visible: l.visible,
            opacity: l.opacity.clamp(0.0, 1.0),
            blend: l.blend.clone(),
            locked: false,
            alpha_lock: false,
            // (the bottom layer has nothing under it to clip to)
            clip: i > 0 && l.clip,
            imported: false,
            group: l.group as u32,
            // (an adjustment layer: Photoshop's Colour Balance)
            adjust: l.adjust.as_ref().map(|a| a.to_string()),
            // (Photoshop's or Krita's layer effects, as the app's style)
            style: l.style.clone(),
            // (a text layer: kept editable, as the app's text)
            text: l.text.as_ref().map(text_of),
            lines: false,
            // (a fill layer: Photoshop's gradient fill, as the app's)
            fill: l.fill.as_ref().map(|v| v.to_string()),
            smart: None,
            copy_of: None,
            link: None,
            shape: None,
        });
    }
    p.manifest.groups = r
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| ppstudio::Group {
            id: i as u32 + 1,
            name: g.name.chars().take(60).collect(),
            visible: g.visible,
            opacity: g.opacity.clamp(0.0, 1.0),
            // (the reader's 1-based indices are these ids)
            parent: g.parent as u32,
            blend: g.blend.clone(),
        })
        .collect();
    p.manifest.active_layer = layers.len() as u32;
    p.manifest.timeline.frames = vec![frame];
    let mut out = std::io::Cursor::new(Vec::new());
    p.write(&mut out).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Opens a Photoshop document as a new, unsaved project named after it (saving makes a
/// .ppstudio); what didn't come in as it was is said under the title.
fn open_psd(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    let name = stem(path);
    let bytes = std::fs::read(path).map_err(|e| e.to_string());
    if matches!(ext_of(path).as_str(), "aseprite" | "ase") {
        let made = bytes
            .and_then(|b| krayumi_export::aseprite_read::read_aseprite(&b))
            .and_then(|r| aseprite_project(&r));
        return open_made(e, s, name, made);
    }
    let read = bytes.and_then(|b| match ext_of(path).as_str() {
        "kra" => krayumi_export::kra_read::read_kra(&b),
        "procreate" => krayumi_export::procreate_read::read_procreate(&b),
        "clip" => krayumi_export::clip_read::read_clip(&b),
        _ => krayumi_export::psd_read::read_psd(&b),
    });
    open_read(e, s, name, read)
}

/// A file read as layers (a Photoshop, Krita or Procreate file, a PDF's page) opened as a
/// new, unsaved project named `name`.
fn open_read(
    e: &mut Engine,
    s: &mut State,
    name: String,
    read: Result<krayumi_export::psd_read::ReadPsd, String>,
) -> bool {
    let made = read.and_then(|r| Ok((psd_project(&r, s.settings.new_fps)?, r.notes)));
    open_made(e, s, name, made)
}

/// A project made from another app's file (its bytes, and what didn't come in as it was)
/// opened as a new, unsaved project named `name`.
fn open_made(
    e: &mut Engine,
    s: &mut State,
    name: String,
    made: Result<(Vec<u8>, Vec<String>), String>,
) -> bool {
    let (bytes, notes) = match made {
        Ok(x) => x,
        Err(err) => {
            s.project.note = format!("Couldn’t open {name}: {err}");
            return false;
        }
    };
    match load::open_bytes(e, s, &bytes, None, Instant::now()) {
        Ok((doc, _)) => {
            s.project.scene = doc.scene_name.clone();
            e.files.doc = doc;
            e.files.last_open = None;
            // (no file behind it: its drawings are the painter's own, written out when saved)
            let all: Vec<u32> = e.frames.store.drawings.keys().copied().collect();
            super::frames::load_drawings(e, &all);
            let store = &mut e.frames.store;
            store.drawings.clear();
            store.origin.clear();
            store.file.clear();
            s.project.name = name;
            s.project.path = None;
            s.project.recovery = None;
            super::frames::tick(e, s, Instant::now());
            mark_saved(e, s);
            // (not saved anywhere yet: Save asks where)
            s.project.unsaved = true;
            s.project.note = notes.join(" ");
            true
        }
        Err(err) => {
            s.project.note = format!("Couldn’t open {name}: {err}");
            false
        }
    }
}

fn open_file(e: &mut Engine, s: &mut State, path: &Path, listed: bool) -> bool {
    if super::sketch::is_sketchbook(path) {
        return match super::sketch::open(e, s, path) {
            Ok(()) => {
                if listed {
                    s.project.recent = recent::add(path);
                }
                true
            }
            Err(err) => {
                s.project.note = format!("Couldn’t open {}: {err}", stem(path));
                false
            }
        };
    }
    if is_psd(path) {
        return open_psd(e, s, path);
    }
    match load::open(e, s, path) {
        Ok((doc, times)) => {
            s.project.scene = doc.scene_name.clone();
            e.files.doc = doc;
            e.files.last_open = Some(times);
            s.project.name = stem(path);
            s.project.path = Some(path.to_path_buf());
            s.project.note.clear();
            // (every layer opens; more than the memory budget comfortably holds: said, and
            // new layers wait until some go)
            let all = e.files.doc.base.as_ref().map_or(0, |m| m.layers.len());
            let cap = e.painter.layer_cap();
            if all > brush::MAX_LAYERS {
                let left = all - brush::MAX_LAYERS;
                s.project.note = format!(
                    "{left} of its {all} layers weren't opened: a project holds {} at most.",
                    brush::MAX_LAYERS
                );
            } else if all >= cap {
                s.project.note = format!(
                    "All {all} layers are open. That's as many as this computer's memory comfortably holds for this canvas ({cap}): merge some before adding more."
                );
            }
            s.project.recovery = None;
            // (the interface's layers as the painter has them, before they're noted as saved:
            // blend, masks, groups, styles… come back from it on its first tick)
            super::frames::tick(e, s, Instant::now());
            mark_saved(e, s);
            // (its branches taken out of its file)
            super::branches::opened(e, s);
            if listed {
                s.project.recent = recent::add(path);
            }
            true
        }
        Err(err) => {
            s.project.note = format!("Couldn’t open {}: {err}", stem(path));
            false
        }
    }
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(|| "Untitled".into(), |n| n.to_string_lossy().into_owned())
}

/// Starts saving to `path` (it's the project's file once saved), then `then`. What must
/// be read from the painter is read now (only changed tiles: fast); the file is written on
/// another thread ([`tick`] takes the answer). A save asked for while one is written
/// waits for it (the last one asked for).
pub fn start_save(e: &mut Engine, s: &mut State, path: &Path, then: Option<Then>) {
    // (the last stroke's tiles in, if it ended without waiting for them)
    e.gpu_late_now();
    // a sketchbook: its own file, written now (only the drawn tiles: quick)
    if e.sketch.is_some() {
        match super::sketch::save_to(e, s, path) {
            Ok(()) => {
                // (saved: its recovery copy goes, as a project's does; one still being
                // written finishes first, or it would come back)
                let _ = finish_sketch_autosave(e);
                drop_recovery(s);
                s.project.name = stem(path);
                s.project.path = Some(path.to_path_buf());
                s.project.recent = recent::add(path);
                e.files.saved_edits = e.painter.history_changes();
                e.files.saved = Some(Snapshot::of(s));
                e.files.unsaved_since = None;
                e.files.autosaved = None;
                s.project.unsaved = false;
                if let Some(t) = then {
                    carry_out(e, s, t);
                }
            }
            Err(err) => s.project.note = format!("Couldn’t save: {err}"),
        }
        return;
    }
    if e.files.saving.is_some() {
        e.files.queued = Some((path.to_path_buf(), then));
        return;
    }
    write_in_background(e, s, path, then, false);
}

/// The window's part of a save (or a recovery copy): the project made; its writing handed
/// to another thread.
fn write_in_background(
    e: &mut Engine,
    s: &mut State,
    path: &Path,
    then: Option<Then>,
    recovery: bool,
) {
    write_as(e, s, path, then, recovery, false);
}

/// A branch put aside: the document written to `path` (a file of the branch's own), which
/// it copies from from now on; the project's file, name and unsaved state stay as they are.
/// Waits for it. False (and why, under the title) if it couldn't.
pub fn write_branch(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    while e.files.saving.is_some() {
        take_written(e, s, Some(Duration::from_secs(60)));
    }
    write_as(e, s, path, None, false, true);
    take_written(e, s, Some(Duration::from_secs(600))).unwrap_or(false)
}

fn write_as(
    e: &mut Engine,
    s: &mut State,
    path: &Path,
    then: Option<Then>,
    recovery: bool,
    branch: bool,
) {
    let started = Instant::now();
    settle(e, s);
    let mut doc = std::mem::take(&mut e.files.doc);
    // (a recovery copy of a project never saved copies from the last copy: what it made of
    // each tile unchanged since is in there)
    let borrowed = recovery && doc.source.is_none();
    if borrowed {
        doc.source = e
            .files
            .recovery_source
            .take()
            .filter(|(id, _)| *id == s.doc_id)
            .map(|(_, k)| k.0);
    } else {
        e.files.recovery_source = None;
    }
    // (what changed since the last save: changes from now on are the next one's)
    let since = e.painter.take_since_save();
    let made = save::project(e, s, &mut doc, since);
    if made.is_err() {
        // (not made: the next reads every tile)
        doc.tile_hashes = Default::default();
    }
    // the thumbnail: the painter's own picture caught up with what the GPU composited (the
    // first time after opening a big project, tens of ms). A recovery copy of a project with
    // a file keeps that file's thumbnail instead, so writing it never holds the window up.
    let thumb = if recovery && (doc.source.is_some() || borrowed) {
        None
    } else {
        super::frames::catch_up(e, s);
        e.painter.flush();
        Some(save::thumbnail(e))
    };
    let source = doc.source.take();
    e.files.doc = doc;
    let (mut p, times) = match made {
        Ok(x) => x,
        Err(err) => {
            e.files.doc.source = source;
            s.project.note = format!("Couldn’t save: {err}");
            return;
        }
    };
    // the strokes painted here after the file's log (by the file's layer ids)
    let mut wrote_strokes = Vec::new();
    let more: Vec<serde_json::Value> = e
        .strokelog
        .done
        .iter()
        .filter(|d| d.2)
        .filter_map(|(st, note, _)| {
            let f = e.files.doc.layer_ids.get(&st.layer).copied()?;
            wrote_strokes.push(*note);
            Some(super::strokelog::to_json(st, f))
        })
        .collect();
    // (put after the file's own on the writing thread: reading the file's log is no job for
    // the window's)
    // the timelapse: the file's pictures (copied from it), then those taken here
    let tl = &e.timelapse;
    let wrote_pictures: Vec<u64> = tl.taken.iter().map(|x| x.t).collect();
    if !tl.taken.is_empty() {
        p.manifest.timelapse = tl
            .in_file
            .iter()
            .copied()
            .chain(tl.taken.iter().map(|x| x.t))
            .collect();
        p.timelapse = std::iter::repeat_n(Vec::new(), tl.in_file.len())
            .chain(tl.taken.iter().map(|x| x.jpeg.clone()))
            .collect();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let to = path.to_path_buf();
    let original = s.project.path.clone();
    let kept = s.settings.versions_kept as usize;
    let vdir = versions::dir(&to);
    // (the project's own file and its copies carry the branches put aside; a branch's file
    // doesn't)
    let branches = if branch {
        None
    } else {
        super::branches::for_saving(e)
    };
    std::thread::spawn(move || {
        if let Some(t) = &thumb {
            p.thumbnail = save::png(t);
        }
        let mut source = source;
        if !more.is_empty() {
            let old = match source.as_mut() {
                Some(o) if o.has("strokes.json") => {
                    o.entry("strokes.json", 512 << 20).unwrap_or_default()
                }
                _ => p.strokes.clone(),
            };
            p.strokes = super::strokelog::appended(&old, &more);
        }
        // (the file this save replaces is kept as a version first)
        if let Some((index, parked)) = branches {
            for (id, file) in parked {
                let added = std::fs::File::open(&file)
                    .map_err(ppstudio::Error::Io)
                    .and_then(|f| ppstudio::Opened::read(std::io::BufReader::new(f)))
                    .and_then(|mut o| p.add_branch(&id, &mut o, source.as_ref()));
                if let Err(err) = added {
                    eprintln!("krayumi: branch {id} not saved ({err})");
                    crate::applog::warn(format!("branch {id} not saved ({err})"));
                }
            }
            p.branch_index = Some(index);
        }
        if !recovery
            && !branch
            && let Err(err) = versions::keep_in(&vdir, &to, kept)
        {
            eprintln!("krayumi: no version kept of {} ({err})", to.display());
            crate::applog::warn(format!("no version kept of {} ({err})", to.display()));
        }
        let result = p.save_from(&to, source.as_mut()).map_err(|e| e.to_string());
        if recovery {
            // (which file it's a copy of: for offering it at the next start)
            recovery::note(&to, original.as_deref());
        }
        // saved: the next save copies from the new file
        let source = match (&result, recovery) {
            (Ok(()), false) => std::fs::File::open(&to)
                .ok()
                .and_then(|f| ppstudio::Opened::read(std::io::BufReader::new(f)).ok())
                .or(source),
            // (a copy of a project never saved: the next copy copies from this one)
            (Ok(()), true) if borrowed => std::fs::File::open(&to)
                .ok()
                .and_then(|f| ppstudio::Opened::read(std::io::BufReader::new(f)).ok())
                .or(source),
            _ => source,
        };
        let _ = tx.send(Written {
            result,
            source,
            manifest: Some(p.manifest),
        });
    });
    e.files.saving = Some(Saving {
        rx,
        path: path.to_path_buf(),
        recovery,
        branch,
        then,
        edits: e.painter.history_changes(),
        wrote_strokes,
        wrote_pictures,
        borrowed,
        snapshot: Snapshot::of(s),
        doc_id: s.doc_id,
        times: save::SaveTimes {
            window_ms: started.elapsed().as_secs_f64() * 1e3,
            ..times
        },
        started,
    });
    s.project.saving = !recovery && !branch;
}

/// A save written: the project's file from now on (or why not, under the title).
fn finish_save(e: &mut Engine, s: &mut State, sv: Saving, w: Written) -> bool {
    s.project.saving = false;
    if sv.doc_id != s.doc_id {
        // (another document was opened meanwhile)
        return w.result.is_ok();
    }
    if sv.borrowed {
        // (the last recovery copy, not the project's file: it has none)
        e.files.recovery_source = w.source.map(|o| (sv.doc_id, KeptSource(o)));
    } else if w.source.is_some() {
        e.files.doc.source = w.source;
    }
    // (the file has the strokes and the pictures taken here now)
    // (only what this save wrote: strokes and pictures since are for the next)
    if w.result.is_ok() && !sv.recovery {
        e.strokelog.saved(&sv.wrote_strokes);
        e.timelapse.saved(&sv.wrote_pictures);
    }
    let mut times = sv.times;
    times.write_ms = sv.started.elapsed().as_secs_f64() * 1e3 - times.window_ms;
    e.files.last_save = Some(times);
    // (a branch put aside: the document copies from its file now; the project is as it was)
    if sv.branch {
        return match w.result {
            Ok(()) => {
                if w.manifest.is_some() {
                    e.files.doc.base = w.manifest;
                }
                true
            }
            Err(err) => {
                s.project.note = format!("Couldn’t keep the branch: {err}");
                false
            }
        };
    }
    match w.result {
        Ok(()) if sv.recovery => {
            s.project.recovery = Some(sv.path);
            true
        }
        Ok(()) => {
            if w.manifest.is_some() {
                e.files.doc.base = w.manifest;
            }
            drop_recovery(s);
            s.project.name = stem(&sv.path);
            s.project.path = Some(sv.path.clone());
            s.project.recent = recent::add(&sv.path);
            // what was saved is what it had when the save started
            e.files.saved_edits = sv.edits;
            e.files.saved = Some(sv.snapshot);
            e.files.unsaved_since = None;
            e.files.autosaved = None;
            e.files.always_failed = None;
            s.project.unsaved = false;
            if let Some(t) = sv.then {
                carry_out(e, s, t);
            }
            true
        }
        Err(err) => {
            s.project.note = format!("Couldn’t save: {err}");
            // (always saving: not tried again till the next change; leaving asks, as saving
            // by hand does, so nobody is kept in a project that can't be written)
            e.files.always_failed = Some(e.painter.history_changes());
            false
        }
    }
}

/// A save written by now, taken (waiting `wait` at most for it).
fn take_written(e: &mut Engine, s: &mut State, wait: Option<Duration>) -> Option<bool> {
    let sv = e.files.saving.as_ref()?;
    let w = match wait {
        Some(d) => sv.rx.recv_timeout(d).ok(),
        None => sv.rx.try_recv().ok(),
    };
    let w = match w {
        Some(w) => w,
        None if matches!(
            sv.rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ) =>
        {
            Written {
                result: Err("the save stopped".into()),
                source: None,
                manifest: None,
            }
        }
        None => return None,
    };
    let sv = e.files.saving.take()?;
    let ok = finish_save(e, s, sv, w);
    if let Some((p, then)) = e.files.queued.take() {
        start_save(e, s, &p, then);
    }
    Some(ok)
}

/// Waits for a save being written, and takes it (for checks).
pub fn wait_for_save(e: &mut Engine, s: &mut State) {
    while e.files.saving.is_some() {
        take_written(e, s, Some(Duration::from_secs(60)));
    }
}

/// Saves to `path` and waits for it (for checks; the interface saves with
/// [`start_save`]). False (and why, under the title) if it couldn't.
pub fn save_to(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    while e.files.saving.is_some() {
        take_written(e, s, Some(Duration::from_secs(60)));
    }
    write_in_background(e, s, path, None, false);
    take_written(e, s, Some(Duration::from_secs(600))).unwrap_or(false)
}

/// Where the open project's recovery copy goes (the one it has, if any).
pub fn recovery_path(s: &State) -> PathBuf {
    let p = s.project.recovery.clone().unwrap_or_else(|| {
        recovery::path_for(&s.project.name, s.project.path.as_deref(), s.doc_id)
    });
    // (a sketchbook's copy is a sketchbook file)
    if s.sketch.on {
        p.with_extension(super::sketch::EXT)
    } else {
        p
    }
}

fn drop_recovery(s: &mut State) {
    if let Some(p) = s.project.recovery.take() {
        recovery::discard(&p);
    }
}

#[cfg(test)]
thread_local! {
    /// (checks: only the one about it is offered recovery copies; checks run side by side)
    pub static OFFER_RECOVERY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn offers_recovery() -> bool {
    #[cfg(test)]
    return OFFER_RECOVERY.with(|o| o.get());
    #[cfg(not(test))]
    true
}

/// The recovery copy, written on another thread (never over the project's own file).
fn autosave(e: &mut Engine, s: &mut State) {
    e.gpu_late_now();
    let path = recovery_path(s);
    // a sketchbook: its recovery copy is a sketchbook file, prepared here and written on a
    // thread of its own (the window never waits for it)
    if e.sketch.is_some() {
        // (one copy written at a time: one still being written, this one waits for the next)
        if e.files
            .sketch_autosave
            .as_ref()
            .is_some_and(|t| !t.is_finished())
        {
            e.files.autosaved = Some(Instant::now());
            return;
        }
        let _ = finish_sketch_autosave(e);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let prepared = super::sketch::prepare(e, s.sketch.uid);
        let original = s.project.path.clone();
        let to = path.clone();
        let done = std::thread::spawn(move || {
            let r = prepared.write(&to);
            if r.is_ok() {
                recovery::note(&to, original.as_deref());
            }
            r
        });
        e.files.sketch_autosave = Some(done);
        s.project.recovery = Some(path);
        e.files.autosaved = Some(Instant::now());
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    write_in_background(e, s, &path, None, true);
}

/// The recovery copies newer than their files (or of projects never saved), newest first:
/// offered at the start when the start page isn't showing (it lists every copy).
fn find_recovery() -> Vec<(PathBuf, Option<PathBuf>)> {
    let Ok(rd) = std::fs::read_dir(recovery::dir()) else {
        return Vec::new();
    };
    let mut found: Vec<(std::time::SystemTime, PathBuf, Option<PathBuf>)> = Vec::new();
    for entry in rd.flatten() {
        let rec = entry.path();
        if rec.extension().is_none_or(|x| {
            !x.to_str().is_some_and(crate::paths::is_project_ext) && x != "krsketch"
        }) {
            continue;
        }
        let Ok(when) = entry.metadata().and_then(|m| m.modified()) else {
            continue;
        };
        let of = recovery::of(&rec);
        let newer = match &of {
            Some(p) => std::fs::metadata(p)
                .and_then(|m| m.modified())
                .map_or(true, |t| when > t),
            None => true,
        };
        if newer {
            found.push((when, rec, of));
        }
    }
    found.sort_by_key(|(t, ..)| std::cmp::Reverse(*t));
    found.into_iter().map(|(_, r, o)| (r, o)).collect()
}

/// Opens a recovery copy as the project it's a copy of, its changes unsaved (a save goes
/// to that project's file; the copy goes once saved).
fn recover(e: &mut Engine, s: &mut State, rec: &Path, of: Option<PathBuf>) -> bool {
    if !open_file(e, s, rec, false) {
        return false;
    }
    s.project.name = of.as_deref().map_or_else(|| "Untitled".into(), stem);
    s.project.path = of;
    s.project.recovery = Some(rec.to_path_buf());
    s.project.unsaved = true;
    e.files.unsaved_since = Some(Instant::now());
    true
}

/// Opens a branch's own file (put aside: [`super::branches`]) in place of the document.
/// The caller puts the project's name and file back.
pub fn open_branch(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    open_file(e, s, path, false)
}

/// Opens a version of `project` as that project, its changes unsaved (Save writes it over
/// the project's file, which is kept as a version in turn), as the current app does.
fn open_version(e: &mut Engine, s: &mut State, version: &Path, project: &Path) {
    if !open_file(e, s, version, false) {
        return;
    }
    s.project.name = stem(project);
    s.project.path = Some(project.to_path_buf());
    s.project.unsaved = true;
    e.files.unsaved_since = Some(Instant::now());
}

/// Once a loop: answers from the file dialog, unsaved changes, autosave. Returns whether
/// the interface changed.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    let mut changed = false;
    // (a new tab made for a sketchbook's frame: it opens here)
    changed |= open_sent(e, s);
    if !e.files.started {
        e.files.started = true;
        s.project.recent = recent::load();
        recovery::clear_unfinished();
        // changes not saved last time, kept in recovery copies: offered (the start page
        // lists them all when it shows; otherwise a question)
        // (the copy to reopen after a lost device: opened, no question; after a crash, its
        // window offers the copies)
        if let Some(rec) = s.project.recover_on_start.take() {
            let of = recovery::of(&rec);
            if recover(e, s, &rec, of) {
                s.home.hide();
            }
        }
        let found = if offers_recovery() && !s.home.shown && !s.crash.open {
            find_recovery()
        } else {
            Vec::new()
        };
        if let [(rec, of)] = found.as_slice() {
            let name = of.as_deref().map_or_else(|| "Untitled".into(), stem);
            let when = std::fs::metadata(rec)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .map_or_else(String::new, |d| {
                    let m = d.as_secs() / 60;
                    match m {
                        0 => " a moment ago".into(),
                        1..=59 => format!(" {m} min ago"),
                        _ => format!(" {} h ago", m / 60),
                    }
                });
            s.project.asking = Some(Question {
                title: format!("Recover your unsaved changes to {name}?"),
                detail: format!("A copy was kept{when}, newer than the project’s file."),
                buttons: vec![
                    (
                        "Open the recovered copy".into(),
                        RECOVER_OPEN.into(),
                        Kind::Primary,
                    ),
                    ("Discard".into(), RECOVER_DISCARD.into(), Kind::Secondary),
                ],
                dismiss: RECOVER_LATER.into(),
            });
            e.files.offer = Some((rec.clone(), of.clone()));
        } else if found.len() > 1 {
            s.project.asking = Some(Question {
                title: "Unsaved work was found".into(),
                detail: format!(
                    "{} projects closed before they were saved. Their copies are kept.",
                    found.len()
                ),
                buttons: vec![
                    ("Show them".into(), RECOVER_SHOW.into(), Kind::Primary),
                    ("Later".into(), RECOVER_LATER.into(), Kind::Secondary),
                ],
                dismiss: RECOVER_LATER.into(),
            });
        }
        changed = true;
    }
    // a save written
    if take_written(e, s, None).is_some() {
        changed = true;
    }
    if let Some(p) = s.project.startup.take() {
        if open_path(e, s, &p) {
            s.home.hide();
        }
        changed = true;
    }
    // the file dialog answered
    if let Some(ans) = e.files.dialog.as_ref().and_then(|(_, a)| a.answer())
        && let Some((what, _)) = e.files.dialog.take()
    {
        match (what, ans) {
            (Asking::Open, Some(p)) => {
                if open_path(e, s, &p) {
                    s.home.hide();
                }
            }
            (Asking::FramePng(f), Some(mut p)) => {
                if p.extension().is_none_or(|x| !x.eq_ignore_ascii_case("png")) {
                    p.as_mut_os_string().push(".png");
                }
                s.project.note = match super::sketch::export_png(e, f, &p) {
                    Ok(()) => format!("Saved {}", p.display()),
                    Err(err) => format!("Couldn’t save the frame: {err}"),
                };
            }
            (Asking::Import, Some(p)) if ext_of(&p) == "pdf" => super::pdf_in::pick(e, s, &p),
            (Asking::Import, Some(p)) if ext_of(&p) == "gif" => super::import::import_gif(e, s, &p),
            (Asking::Import, Some(p)) => {
                let (w, h) = (e.painter.width(), e.painter.height());
                e.files.importing = Some(listing::Pending::start(move || read_picture(&p, w, h)));
            }
            (Asking::Link, Some(p)) => super::link::place(e, p),
            (Asking::Procreate, Some(p)) => {
                let p = if p.extension().is_none() {
                    p.with_extension("procreate")
                } else {
                    p
                };
                s.project.note = "Saving a copy for Procreate…".into();
                e.files.procreate = Some(super::export::procreate_start(e, s, p));
            }
            (Asking::LibExport(set), Some(p)) => {
                s.project.note = match super::library::write_pack(e, &set, &p) {
                    Ok(n) => format!(
                        "Saved {n} drawing{} to {}",
                        if n == 1 { "" } else { "s" },
                        p.display()
                    ),
                    Err(err) => format!("Couldn’t save the pack: {err}"),
                };
            }
            (Asking::MoveExport(c), Some(p)) => {
                let p = if p.extension().is_none() {
                    p.with_extension("krmove")
                } else {
                    p
                };
                s.project.note = match super::bones::write_move(&c, &p) {
                    Ok(()) => format!("Saved “{}” to {}", c.name, p.display()),
                    Err(err) => format!("Couldn’t save the animation: {err}"),
                };
            }
            (Asking::MoveImport, Some(p)) => {
                s.project.note = match super::bones::read_move(&p) {
                    Ok(c) => super::bones::add_cycle(s, c),
                    Err(err) => format!("Couldn’t read the animation: {err}"),
                };
            }
            (Asking::LibImport, Some(p)) => {
                s.project.note = match super::library::import_pack(e, s, &p) {
                    Ok(n) => format!(
                        "Added a set of {n} drawing{}",
                        if n == 1 { "" } else { "s" }
                    ),
                    Err(err) => format!("Couldn’t read the pack: {err}"),
                };
            }
            (Asking::ReplayShare, Some(p)) => {
                s.project.note = match super::replay::make(e, s)
                    .and_then(|r| super::replay::write(&p, &r).map(|_| r.strokes.len()))
                {
                    Ok(n) => format!("Saved a replay of {n} strokes to {}", p.display()),
                    Err(err) => format!("Couldn’t share a replay: {err}"),
                };
            }
            (Asking::ReplayOpen, Some(p)) => match super::replay::read(&p) {
                Ok(r) => super::replay::open_file(e, s, r),
                Err(err) => s.project.note = format!("Couldn’t open the replay: {err}"),
            },
            (Asking::Game, Some(p)) => {
                let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
                let stem = p
                    .file_stem()
                    .map(|x| x.to_string_lossy().to_string())
                    .unwrap_or_else(|| "sprites".into());
                let target = s.game_export.target;
                let r = super::game_export::write(e, s, target, &dir, &stem);
                let note = match r {
                    Ok(files) => format!(
                        "Saved {} file{} in {}. {}",
                        files.len(),
                        if files.len() == 1 { "" } else { "s" },
                        dir.display(),
                        s.game_export.note
                    ),
                    Err(err) => format!("Couldn’t export: {err}"),
                };
                s.game_export.note = note.clone();
                s.project.note = note;
            }
            (Asking::Screens, Some(p)) => {
                let note = match super::screens::write(e, s, &p) {
                    Ok(files) => {
                        crate::shell::tour::did(s, "file:screens");
                        format!(
                            "Saved {} file{} in {}",
                            files.len(),
                            if files.len() == 1 { "" } else { "s" },
                            p.parent()
                                .map_or_else(String::new, |d| d.display().to_string())
                        )
                    }
                    Err(err) => format!("Couldn’t export: {err}"),
                };
                s.screens.note = note.clone();
                s.project.note = note;
            }
            (Asking::SvgAll, Some(p)) => {
                let svg = super::svg_export::svg(e);
                s.project.note = match crate::paths::write_atomic(&p, svg.as_bytes()) {
                    Ok(()) => format!("Saved {}", p.display()),
                    Err(err) => format!("Couldn’t save the SVG: {err}"),
                };
            }
            (Asking::Svg, Some(p)) => {
                s.project.note = match std::fs::write(&p, super::shapes::svg(e)) {
                    Ok(()) => format!("Saved {}", p.display()),
                    Err(err) => format!("Couldn’t save the SVG: {err}"),
                };
            }
            (Asking::Model, Some(p)) => super::paint3d::place(e, s, &p),
            (Asking::Prop, Some(p)) => super::scene3d::add_file(e, s, &p),
            (Asking::ModelExport, Some(p)) => {
                s.project.note = match super::paint3d::export(e, s, &p) {
                    Ok(()) => format!("Saved {} with its material and texture", p.display()),
                    Err(err) => format!("Couldn’t export the model: {err}"),
                };
            }
            (Asking::Artboards, Some(p)) => {
                s.project.note = match super::artboards::export(e, s, &p) {
                    Ok(n) => format!(
                        "Saved {n} artboard{} beside {}",
                        if n == 1 { "" } else { "s" },
                        p.display()
                    ),
                    Err(err) => format!("Couldn’t save the artboards: {err}"),
                };
            }
            (Asking::GamutImport, Some(p)) => {
                s.project.note = match import_gamut(s, &p) {
                    Ok(name) => {
                        format!("Imported the mask “{name}”: it's on the wheel, and in your masks")
                    }
                    Err(err) => format!("Couldn’t import the mask: {err}"),
                };
            }
            (Asking::GamutExport, Some(p)) => {
                s.project.note = match &s.gamut {
                    Some(m) => match std::fs::write(&p, crate::shell::gamut::to_file(m)) {
                        Ok(()) => format!("Saved {}", p.display()),
                        Err(err) => format!("Couldn’t save the mask: {err}"),
                    },
                    None => "There's no mask on the wheel to export.".into(),
                };
            }
            (asking @ (Asking::HosePicture | Asking::HoseSheet | Asking::HoseGih), Some(p)) => {
                use crate::shell::engine::hose;
                let w = &mut s.dialogs.hose;
                let got = match asking {
                    Asking::HosePicture => hose::tip_from_picture(&p).map(|t| vec![t]),
                    Asking::HoseSheet => hose::tips_from_sheet(&p, w.rows, w.cols),
                    _ => std::fs::read(&p)
                        .map_err(|e| e.to_string())
                        .and_then(|b| hose::tips_from_gih(&b))
                        .map(|(name, tips)| {
                            if w.tips.is_empty() && w.name == "My hose" {
                                w.name = name;
                            }
                            tips
                        }),
                };
                match got {
                    Ok(tips) => {
                        w.tips.extend(tips);
                        w.tips.truncate(hose::MAX_TIPS);
                        w.note.clear();
                    }
                    Err(err) => w.note = format!("Couldn’t add it: {err}"),
                }
            }
            (Asking::Normals, Some(p)) => {
                let p = if p.extension().is_none() {
                    p.with_extension("png")
                } else {
                    p
                };
                let note = match super::normal_map::save_png(e, s, &p) {
                    Ok(()) => format!("Saved the normal map at {}", p.display()),
                    Err(err) => format!("Couldn’t save the normal map: {err}"),
                };
                if let Some(ui) = s.normal_ui.as_mut() {
                    ui.note = note.clone();
                }
                s.project.note = note;
            }
            (Asking::Sprites, Some(p)) => {
                // (the Export window's ×2, ×4 or ×8, if picked)
                let k = super::export::SIZES
                    .get(s.export.size)
                    .map_or(1, |z| if (2..=8).contains(&z.1) { z.1 } else { 1 });
                let p = if p.extension().is_none() {
                    p.with_extension("png")
                } else {
                    p
                };
                s.project.note = match super::pixel_art::sprite_sheet(e, s, &p, k) {
                    Ok(n) => format!(
                        "Saved a sheet of {n} frames, and its JSON, at {}",
                        p.display()
                    ),
                    Err(err) => format!("Couldn’t save the sprite sheet: {err}"),
                };
            }
            (Asking::TilePreview, Some(p)) => {
                s.project.note = match save_tile_preview(e, &p) {
                    Ok(()) => format!("Saved {}", p.display()),
                    Err(err) => format!("Couldn’t save the preview: {err}"),
                };
            }
            (Asking::Sound, Some(p)) => add_sound_file(e, s, &p),
            (Asking::VideoRef, Some(p)) => {
                super::video_ref::apply(
                    e,
                    s,
                    &format!("{}open {}", super::video_ref::PREFIX, p.display()),
                );
                super::video_ref::apply(e, s, super::video_ref::OPEN);
            }
            (Asking::Sequence, Some(p)) => super::import::import_sequence(e, s, &p),
            (Asking::Film, Some(p)) => super::film::start(e, s, p),
            // (a GIF: its own frames and their delays, not FFmpeg's resampling)
            (Asking::Video, Some(p)) if ext_of(&p) == "gif" => super::import::import_gif(e, s, &p),
            (Asking::Video, Some(p)) => super::import::import_video(e, s, &p),
            (Asking::Font, Some(p)) => match std::fs::read(&p) {
                Ok(bytes) => {
                    let name = p
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    super::tools::import_font(e, s, &name, bytes);
                }
                Err(err) => s.project.note = format!("Couldn’t read that font: {err}"),
            },
            (Asking::Reference, Some(p)) => {
                let name = p
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                match std::fs::read(&p) {
                    Ok(bytes) => match s.tooling.refs.add(&name, bytes) {
                        Ok(()) => {
                            s.project.unsaved = true;
                            // (it shows, wherever it shows: the current app's import)
                            if !s.settings.reference.shown {
                                crate::shell::refs::toggle(s);
                            }
                        }
                        Err(why) => s.project.note = why,
                    },
                    Err(err) => s.project.note = format!("Couldn’t read {name}: {err}"),
                }
            }
            (Asking::PaletteImport, Some(p)) => {
                s.project.note = crate::shell::palettes::import_files(s, &[p]);
                crate::shell::tour::did(s, format!("act:{}", crate::shell::palettes::IMPORTED));
            }
            (Asking::PaletteExport, Some(mut p)) => {
                s.project.note = match export_palette(s, &mut p) {
                    Ok(()) => format!("Saved {}", p.display()),
                    Err(err) => format!("Couldn’t save the palette: {err}"),
                };
            }
            (Asking::PalettePicture, Some(p)) => {
                e.files.palette_reading = Some(listing::Pending::start(move || {
                    let (name, w, h, rgba) = read_picture(&p, 4096, 4096)?;
                    let c = crate::shell::palettes::flat_colours(
                        &rgba, w as usize, h as usize, 12, 0.004,
                    );
                    Ok((name, c))
                }));
            }
            (Asking::SaveAs(then), Some(mut p)) => {
                let ext = if e.sketch.is_some() {
                    super::sketch::EXT
                } else {
                    crate::paths::PROJECT_EXT
                };
                // (a project named .ppstudio on purpose stays so)
                let kept = e.sketch.is_none()
                    && p.extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(crate::paths::is_project_ext);
                if !kept && p.extension().is_none_or(|x| x != ext) {
                    p.as_mut_os_string().push(".");
                    p.as_mut_os_string().push(ext);
                }
                start_save(e, s, &p, then);
            }
            // cancelled
            (_, None) => {}
        }
        changed = true;
    }
    // unsaved changes: the painter's history moved, or the sheet changed
    let ready = !s.sheet.tracks.is_empty() && s.sheet.tracks.iter().all(|t| t.layer != 0);
    if e.files.saved.is_none() {
        if ready {
            mark_saved(e, s);
        }
    } else if !s.project.unsaved
        && let Some(saved) = &e.files.saved
        && (e.painter.history_changes() != e.files.saved_edits || *saved != Snapshot::of(s))
    {
        s.project.unsaved = true;
        e.files.unsaved_since = Some(Instant::now());
        changed = true;
    }
    // always saved (#1144): the project written once its history has rested a moment after
    // a change (a stroke's end, a new layer…), in the background
    if always_save_ready(e, s) {
        let key = e.painter.history_changes();
        if e.files.quiet.is_none_or(|(k, _)| k != key) {
            e.files.quiet = Some((key, now));
        }
        if let Some((_, since)) = e.files.quiet
            && now.duration_since(since) >= ALWAYS_SAVE_AFTER
        {
            e.files.quiet = None;
            changed = true;
            match always_path(e, s) {
                Some(path) => start_save(e, s, &path, None),
                None => {
                    // (no folder to save in: said once, tried again after the next change)
                    e.files.always_failed = Some(e.painter.history_changes());
                    s.project.note =
                        "Couldn’t save: the projects folder can’t be made (Settings › Files)."
                            .into();
                }
            }
        }
    } else if !s.project.unsaved {
        e.files.quiet = None;
    }
    // the recovery copy (not again when nothing changed since the last)
    if let Some(at) = autosave_at(e, s)
        && now >= at
        && e.files.saving.is_none()
        && !e.is_stroking()
        && e.float.is_none()
        && !e.painter.transforming()
    {
        let now_as = (e.painter.history_changes(), Snapshot::of(s));
        if e.files.autosaved_as.as_ref() != Some(&now_as) || s.project.recovery.is_none() {
            autosave(e, s);
            e.files.autosaved_as = Some(now_as);
        }
        e.files.autosaved = Some(Instant::now());
    }
    // a .procreate copy written
    if let Some(r) = e.files.procreate.as_ref().and_then(|r| r.try_recv().ok()) {
        e.files.procreate = None;
        s.project.note = match r {
            Ok(p) => format!("Saved a copy for Procreate: {}", p.display()),
            Err(err) => format!("Couldn’t save the Procreate copy: {err}"),
        };
        changed = true;
    }
    // a picture read for Import: a new layer, the picture floating on it, ready to move
    if let Some(r) = e.files.importing.as_ref().and_then(|p| p.take()) {
        e.files.importing = None;
        match r {
            Ok((name, w, h, rgba)) => {
                super::tools::import_picture(e, s, &name, w, h, rgba);
            }
            Err(err) => s.project.note = format!("Couldn’t import that picture: {err}"),
        }
        changed = true;
    }
    // a model sheet's flat colours: a new palette
    if let Some(r) = e.files.palette_reading.as_ref().and_then(|p| p.take()) {
        e.files.palette_reading = None;
        s.project.note = match r {
            Ok((name, c)) if crate::shell::palettes::add_from(s, &name, &c) => {
                format!("A palette of {} colours from {name}", c.len())
            }
            Ok(_) => "No flat colours found in that picture (or 32 palettes already).".into(),
            Err(err) => format!("Couldn’t read that picture: {err}"),
        };
        changed = true;
    }
    // File › Versions…'s list, read
    if let Some(v) = s.project.versions_loading.as_ref().and_then(|p| p.take()) {
        s.project.versions = Some(v);
        s.project.versions_loading = None;
        changed = true;
    }
    // while the window rests, the tiles changed since the last save made out ahead of the
    // next recovery copy (its part on the window's thread is then only what changed after)
    if settle_due(e, s) {
        let t = Instant::now();
        let n = e.files.settle_n.max(SETTLE_TILES / 4);
        if !save::settle_tiles(e, s, n) {
            e.files.settle_stamp = Some((e.painter.edits(), e.painter.since_save_count()));
        }
        // (about a millisecond of the window's thread a tick)
        let ms = t.elapsed().as_secs_f64() * 1e3;
        e.files.settle_n = if ms > 1.5 {
            (n / 2).max(16)
        } else if ms < 0.5 {
            (n * 2).min(SETTLE_TILES * 4)
        } else {
            n
        };
    }
    changed
}

/// Tiles made out a tick while the window rests, to begin with (see `settle_tiles`).
const SETTLE_TILES: usize = 128;

/// Whether tiles changed since the last save are to be made out now: recovery copies on,
/// the pen resting, nothing playing or being saved, and something left that can be.
fn settle_due(e: &Engine, s: &State) -> bool {
    autosave_every(s).is_some()
        && e.files.saving.is_none()
        && !s.playing
        && !e.is_stroking()
        && super::frames::gpu::pen_quiet(e)
        && e.painter.since_save_count() > 0
        && e.files.settle_stamp != Some((e.painter.edits(), e.painter.since_save_count()))
}

fn autosave_at(e: &Engine, s: &State) -> Option<Instant> {
    if !s.project.unsaved {
        return None;
    }
    let every = autosave_every(s)?;
    let from = match (e.files.unsaved_since, e.files.autosaved) {
        (Some(a), Some(b)) => a.max(b),
        (a, b) => a.or(b)?,
    };
    Some(from + every)
}

/// Always saving (#1144): a change is written once the history has rested this long after
/// it (never in a stroke: a stroke's end starts the wait).
pub const ALWAYS_SAVE_AFTER: Duration = Duration::from_millis(1500);

/// Whether the project can be written now to keep it always saved.
fn always_save_ready(e: &Engine, s: &State) -> bool {
    s.settings.always_save
        && s.project.unsaved
        && e.files.always_failed != Some(e.painter.history_changes())
        && e.files.saving.is_none()
        && e.files.dialog.is_none()
        && s.project.asking.is_none()
        && !e.is_stroking()
        && e.float.is_none()
        && !e.painter.transforming()
        && !e.together.live()
}

/// The file a project always saved is written to: its own, else a new one in the projects
/// folder (Settings › Files, else the home folder's Krayumi) named after it, or Untitled 1,
/// Untitled 2… None if that folder can't be made.
fn always_path(e: &Engine, s: &State) -> Option<PathBuf> {
    if let Some(p) = &s.project.path {
        return Some(p.clone());
    }
    let dir = crate::shell::gallery::root(s).unwrap_or_else(crate::paths::default_projects_dir);
    std::fs::create_dir_all(&dir).ok()?;
    let ext = if e.sketch.is_some() {
        super::sketch::EXT
    } else {
        "krayumi"
    };
    let name = s.project.name.trim();
    if !name.is_empty() && name != "Untitled" {
        let p = dir.join(format!("{name}.{ext}"));
        if !p.exists() {
            return Some(p);
        }
    }
    (1..10_000)
        .map(|n| dir.join(format!("Untitled {n}.{ext}")))
        .find(|p| !p.exists())
}

/// When [`tick`] next has something to do (a dialog's answer, autosave).
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    let now = Instant::now();
    if !e.files.started || s.project.startup.is_some() {
        return Some(now);
    }
    let dialog = e
        .files
        .dialog
        .as_ref()
        .map(|_| now + Duration::from_millis(50));
    let saving = e
        .files
        .saving
        .as_ref()
        .map(|_| now + Duration::from_millis(10));
    // (a list being read off the thread: picked up soon after)
    let loading = (s.project.versions_loading.is_some()
        || s.home.loading()
        || e.files.importing.is_some()
        || e.files.palette_reading.is_some())
    .then(|| now + Duration::from_millis(20));
    // (tiles to make out: once the pen rests, then soon after each slice)
    let settle = (autosave_every(s).is_some()
        && e.painter.since_save_count() > 0
        && e.files.settle_stamp != Some((e.painter.edits(), e.painter.since_save_count())))
    .then(|| (super::frames::gpu::quiet_at(e)).max(now + Duration::from_millis(8)));
    // (always saving: when the history will have rested long enough)
    let always = always_save_ready(e, s)
        .then(|| e.files.quiet.map(|(_, t)| t + ALWAYS_SAVE_AFTER))
        .flatten()
        .or_else(|| always_save_ready(e, s).then(|| now + Duration::from_millis(100)));
    [dialog, saving, autosave_at(e, s), loading, settle, always]
        .into_iter()
        .flatten()
        .min()
}

/// A drawing's line strokes as the open file has them (none: not from the file, or no
/// line data), read from it now.
pub fn file_strokes(e: &mut Engine, drawing: u32) -> Vec<krayumi_together::lines::LineStroke> {
    if !e.frames.store.origin.contains_key(&drawing) {
        return Vec::new();
    }
    let name = format!("lines/{}", load::name_of(drawing));
    let Some(src) = e.files.doc.source.as_mut() else {
        return Vec::new();
    };
    if !src.has(&name) {
        return Vec::new();
    }
    src.entry(&name, ppstudio::LINES_MAX)
        .ok()
        .and_then(|b| super::lines::split(&b).map(|(v, _)| v))
        .unwrap_or_default()
}

/// Asks where a sketchbook's frame (`f`, document px) goes as a PNG.
pub fn ask_frame_png(e: &mut Engine, s: &State, f: (f64, f64, f64, f64)) {
    if e.files.dialog.is_some() {
        return;
    }
    let a = dialog::ask(Ask {
        title: "Export the frame".into(),
        save: true,
        name: Some(format!("{} frame.png", s.project.name)),
        filters: vec![("PNG".into(), vec!["*.png".into()])],
    });
    e.files.dialog = Some((Asking::FramePng(f), a));
}

/// A file a sketchbook's frame was sent to, opened in this new tab.
pub fn open_sent(e: &mut Engine, s: &mut State) -> bool {
    let Some(p) = s.tabs.open_after.take() else {
        return false;
    };
    // (only into a new, untouched tab: never in place of the sketchbook it came from, or
    // of anything with work in it)
    if e.sketch.is_some() || s.project.unsaved || s.project.path.is_some() {
        let _ = std::fs::remove_file(&p);
        return false;
    }
    let path = PathBuf::from(&p);
    if open_path(e, s, &path) {
        s.home.hide();
        // (it knows the sketchbook it came from: it can be put back)
        s.sketch.from = e
            .files
            .doc
            .base
            .as_ref()
            .and_then(|m| super::sketch::from_extra(&m.extra));
        // (an untitled project: Save asks where, the copy in the state folder goes)
        s.project.name = stem(&path);
        s.project.path = None;
        s.project.unsaved = true;
        let _ = std::fs::remove_file(&path);
    }
    true
}
