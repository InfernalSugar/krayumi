//! Exporting the cut: video (MP4, WebM, through FFmpeg), GIF, a PNG sequence; the export
//! dialog's settings and its progress.
//!
//! - this file: what the dialog asks for, the frames to write (the plan), and feeding the
//!   export from the window's painter;
//! - [`worker`]: the export itself, off the window thread: a painter of its own renders
//!   each frame, another thread writes them (`crates/export`: FFmpeg, GIF, PNG); a video
//!   gets the scene's sound under the same frames (`engine/sound`);
//! - [`psd`]: the frame showing as a Photoshop file, with its layers.
//!
//! The window's painter stays on the window thread and is never locked: each drawing an
//! export needs is copied out of it (a memory copy of its tiles,
//! [`brush::Painter::drawing_copy`]) just before the first frame that shows it, a few
//! frames ahead of the renderer, and the renderer lets it go after the last frame that
//! shows it. So the export holds only the drawings in use around the frame it's on, and the
//! window pays a copy per drawing, spread over its ticks.

pub mod burn;
mod each;
mod procreate;
mod psd;
pub mod resize;
#[cfg(test)]
mod tests;
pub mod worker;
pub use procreate::start as procreate_start;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub use krayumi_export::Format;

use super::Engine;
use super::frames::cuts;
use crate::shell::dialog;
use crate::state::{Action, State};

/// The dialog's buttons, as [`Action::Other`].
pub mod ops {
    pub const START: &str = "Export: start";
    pub const CANCEL: &str = "Export: cancel";
    pub const CLOSE: &str = "Export: close";
    pub const SHOW: &str = "Export: show in folder";
    /// back to the settings (after a failure)
    pub const BACK: &str = "Export: back";
    /// review burn-in on or off (S23-T29; the dialog's switch, for previews and practice)
    pub const BURN_ON: &str = "Export: burn-in on";
    pub const BURN_OFF: &str = "Export: burn-in off";
}

/// The formats offered, in the dialog's order.
pub const FORMATS: [Format; 13] = [
    Format::Mp4,
    Format::Prores,
    Format::Webm,
    Format::Gif,
    Format::Apng,
    Format::Png,
    Format::Jpeg,
    Format::Webp,
    Format::Tiff,
    Format::Avif,
    Format::Pdf,
    Format::Cbz,
    Format::Psd,
];

/// The sizes offered: the document's, half of it, or a height (the width follows the
/// document's shape).
pub const SIZES: [(&str, u32); 8] = [
    ("Document", 0),
    ("Half", 1),
    ("720p", 720),
    ("1080p", 1080),
    ("4K", 2160),
    // pixel art: whole multiples, each pixel a square of them (offered in pixel art)
    ("×2", 2),
    ("×4", 4),
    ("×8", 8),
];
/// How many of [`SIZES`] are offered outside pixel art.
pub const SIZES_USUAL: usize = 5;

/// Plan frames the window copies drawings for ahead of the renderer.
const AHEAD: usize = 3;
/// Tiles copied at once (256 kB): a big drawing is copied over many ticks.
const COPY_TILES: usize = 8;
/// The most a tick spends copying drawings for the export (the window draws on).
const TICK_BUDGET: Duration = Duration::from_micros(1500);
/// How often the window looks at an export's progress.
const POLL: Duration = Duration::from_millis(8);
/// How often the dialog's progress moves: each change redraws the whole interface (with a
/// long timeline, more than a display frame), so a few times a second, not every frame.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Where the export stands, for the dialog.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Status {
    /// choosing the settings
    #[default]
    Idle,
    /// the file dialog is up
    Asking,
    /// writing: output frames done and in all
    Running {
        done: u32,
        total: u32,
    },
    /// written there (a PNG sequence: its first file)
    Done(PathBuf),
    Failed(String),
}

/// What the interface shows (in [`State::export`]): the dialog's settings, progress.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportUi {
    /// the dialog is up
    pub open: bool,
    pub format: Format,
    /// the video formats FFmpeg can write: None while it's being looked for, empty when
    /// there's no FFmpeg
    pub videos: Option<Vec<Format>>,
    /// the loop range rather than the whole cut
    pub loop_only: bool,
    /// what goes out: this cut (or its loop range), this scene, or every scene
    /// ([`SCOPES`])
    pub scope: usize,
    /// in [`SIZES`]
    pub size: usize,
    /// PNG and GIF: keep the transparency (no white behind)
    pub transparent: bool,
    /// which layers go out, by stage ([`SHOWS`])
    pub show: usize,
    /// "Each stage": the stages of the pass being made, the passes still to make (a label
    /// for the file's name and the stage), and the path they're named from
    pub pass_now: Option<String>,
    pub passes: Vec<(String, String)>,
    pub pass_base: Option<PathBuf>,
    pub status: Status,
    /// (the dialog's own: it was up in the last pass)
    pub was_open: bool,
    /// PNG and PSD: a file a frame (PSD), a sequence a layer (PNG), or the usual
    pub files: Files,
    /// frames a second out (0: the project's)
    pub fps: u32,
    /// GIF and APNG: play once instead of looping
    pub once: bool,
    /// TIFF and PDF: for print, in a press's CMYK ([`colour::print::Press::ALL`]`[press]`),
    /// colours it can print kept exact with `relative`
    pub print: bool,
    pub press: usize,
    pub relative: bool,
    /// the printer's own profile (an `.icc` file), when `press` is [`OWN_PROFILE`]
    pub profile: Option<PathBuf>,
    /// PNG and TIFF: black and white, 1 bit a pixel, at `one_bit_dpi` (manga pages for print)
    pub one_bit: bool,
    pub one_bit_dpi: u32,
    /// (shown: the canvas's resolution, from its screentones; [`canvas_dpi`])
    pub canvas_dpi: u32,
    /// review burn-in (S23-T29): names, frame, timecode, date and a watermark on the frames
    pub burn: burn::BurnSpec,
    /// a video without its sound (the hand-off to editors, S23-T23: the edit list has it)
    pub no_sound: bool,
    /// this cut's first and last frames held this many more frames before and after
    /// (handles for an editor's transitions, as the app holds them in one)
    pub pad: (u32, u32),
}

/// `ExportUi::press` for the printer's own profile (after the presses that come with the app).
pub const OWN_PROFILE: usize = 3;

/// The printer resolutions a 1-bit export offers.
pub const ONE_BIT_DPIS: [u32; 2] = [600, 1200];

impl ExportUi {
    /// A 1-bit export, if this is one (PNG, one sequence, or TIFF; not for CMYK print).
    pub fn one_bit_on(&self) -> bool {
        self.one_bit
            && (self.format == Format::Png && self.files == Files::Usual
                || self.format == Format::Tiff && !self.print)
    }

    /// What the export's settings say for print, if it's for print (TIFF and PDF).
    pub fn print_spec(&self) -> Option<krayumi_export::PrintSpec> {
        if !self.print || !matches!(self.format, Format::Tiff | Format::Pdf) {
            return None;
        }
        Some(match (&self.profile, self.press) {
            (Some(p), OWN_PROFILE) => krayumi_export::PrintSpec {
                press: String::new(),
                profile: Some(p.to_string_lossy().into_owned()),
                relative: self.relative,
            },
            _ => krayumi_export::PrintSpec {
                press: colour::print::Press::ALL[self.press.min(2)].id().into(),
                profile: None,
                relative: self.relative,
            },
        })
    }
}

/// PNG's and PSD's files: the usual (a PNG sequence; a PSD of the frame showing), a PNG
/// sequence for each layer, or a PSD for each frame (the current app's "PNG per layer" and
/// "PSD per frame").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Files {
    #[default]
    Usual,
    PerLayer,
    PerFrame,
}

/// The frame rates offered besides the project's (the current app's).
pub const FPS_CHOICES: [u32; 6] = [12, 15, 24, 25, 30, 60];

/// A format as Settings names it (the Export dialog starts on it) and back.
pub fn format_key(f: Format, files: Files) -> &'static str {
    match (f, files) {
        (Format::Mp4, _) => "mp4",
        (Format::Prores, _) => "prores",
        (Format::Webm, _) => "webm",
        (Format::Gif, _) => "gif",
        (Format::Apng, _) => "apng",
        (Format::Png, Files::PerLayer) => "layers",
        (Format::Png, _) => "png",
        (Format::Psd, _) => "psd",
        (Format::Jpeg, _) => "jpeg",
        (Format::Webp, _) => "webp",
        (Format::Tiff, _) => "tiff",
        (Format::Pdf, _) => "pdf",
        (Format::Cbz, _) => "cbz",
        (Format::Avif, _) => "avif",
    }
}

pub fn format_of_key(k: &str) -> (Format, Files) {
    match k {
        "prores" => (Format::Prores, Files::Usual),
        "webm" => (Format::Webm, Files::Usual),
        "gif" => (Format::Gif, Files::Usual),
        "apng" => (Format::Apng, Files::Usual),
        "png" => (Format::Png, Files::Usual),
        "layers" => (Format::Png, Files::PerLayer),
        // (the current app's PSD is a file a frame)
        "psd" => (Format::Psd, Files::PerFrame),
        "jpeg" => (Format::Jpeg, Files::Usual),
        "webp" => (Format::Webp, Files::Usual),
        "tiff" => (Format::Tiff, Files::Usual),
        "pdf" => (Format::Pdf, Files::Usual),
        "cbz" => (Format::Cbz, Files::Usual),
        "avif" => (Format::Avif, Files::Usual),
        _ => (Format::Mp4, Files::Usual),
    }
}

/// What an export says about the work (Settings' credits; none when off), as the current
/// app's `exportText`: the app and its version, the author (the Live collaboration name), who
/// drew it with them, when.
pub fn credits(s: &State) -> Vec<(String, String)> {
    if !s.settings.export_credits {
        return Vec::new();
    }
    let mut out = vec![(
        "Software".to_string(),
        format!("Krayumi {}", env!("CARGO_PKG_VERSION")),
    )];
    let author = s.settings.share_name.trim().to_string();
    if !author.is_empty() {
        out.push(("Author".into(), author.clone()));
    }
    let others: Vec<String> = s
        .together
        .info
        .as_ref()
        .map(|i| {
            i.members
                .iter()
                .map(|m| m.name.trim().to_string())
                .filter(|n| !n.is_empty() && *n != author)
                .collect()
        })
        .unwrap_or_default();
    if !others.is_empty() {
        let all: Vec<String> = std::iter::once(author)
            .filter(|a| !a.is_empty())
            .chain(others)
            .collect();
        out.push((
            "Credits".into(),
            format!("Drawn together by {}", all.join(", ")),
        ));
    }
    out.push((
        "Creation Time".into(),
        crate::shell::engine::files::save::now_rfc3339(),
    ));
    out
}

/// Settings' video quality, as the encoder takes it.
pub fn quality(s: &State) -> krayumi_export::Quality {
    match s.settings.export_quality.as_str() {
        "good" => krayumi_export::Quality::Good,
        "small" => krayumi_export::Quality::Small,
        _ => krayumi_export::Quality::Best,
    }
}

impl Default for ExportUi {
    fn default() -> Self {
        ExportUi {
            open: false,
            format: Format::Mp4,
            videos: None,
            loop_only: false,
            scope: 0,
            size: 0,
            transparent: false,
            show: 0,
            pass_now: None,
            passes: Vec::new(),
            pass_base: None,
            status: Status::Idle,
            was_open: false,
            files: Files::Usual,
            fps: 0,
            once: false,
            print: false,
            press: 0,
            relative: false,
            profile: None,
            one_bit: false,
            one_bit_dpi: 600,
            canvas_dpi: 600,
            burn: Default::default(),
            no_sound: false,
            pad: (0, 0),
        }
    }
}

impl ExportUi {
    pub fn busy(&self) -> bool {
        matches!(self.status, Status::Asking | Status::Running { .. })
    }

    /// Whether this format can be written here (videos need FFmpeg with its encoder).
    pub fn available(&self, f: Format) -> bool {
        match f {
            Format::Mp4 | Format::Webm | Format::Prores => {
                self.videos.as_ref().is_some_and(|v| v.contains(&f))
            }
            _ => true,
        }
    }

    /// The formats that keep transparency (the current app's `alpha`): not MP4.
    pub fn can_be_transparent(&self) -> bool {
        // (JPEG, a PDF's pages and a comic book's are on white paper)
        !matches!(
            self.format,
            Format::Mp4 | Format::Jpeg | Format::Pdf | Format::Cbz
        ) && !(self.format == Format::Psd && self.files == Files::Usual)
    }
}

/// A format's name in the dialog.
pub fn format_name(f: Format) -> &'static str {
    match f {
        Format::Mp4 => "MP4",
        Format::Webm => "WebM",
        Format::Gif => "GIF",
        Format::Png => "PNG",
        Format::Apng => "APNG",
        Format::Prores => "ProRes",
        Format::Psd => "PSD",
        Format::Jpeg => "JPEG",
        Format::Webp => "WebP",
        Format::Tiff => "TIFF",
        Format::Pdf => "PDF",
        Format::Cbz => "CBZ",
        Format::Avif => "AVIF",
    }
}

pub fn is_video(f: Format) -> bool {
    matches!(f, Format::Mp4 | Format::Webm | Format::Prores)
}

/// The output size for a [`SIZES`] choice of a `w` × `h` camera (videos: even sides, as
/// their colour format needs, rounded down as the current app rounds them).
pub fn out_size(choice: usize, w: u32, h: u32, video: bool) -> (u32, u32) {
    let (ow, oh) = match SIZES.get(choice).map_or(0, |s| s.1) {
        0 => (w, h),
        1 => (w.div_ceil(2), h.div_ceil(2)),
        k @ 2..=8 => (w * k, h * k),
        tall => {
            let ow = (w as f64 * tall as f64 / h.max(1) as f64).round() as u32;
            (ow, tall)
        }
    };
    // (even for a video, rounded down, as the current app's `outputSize`; at least 2)
    let even = |v: u32| if video { (v & !1).max(2) } else { v };
    (even(ow.max(1)), even(oh.max(1)))
}

/// Which layers an export takes, by stage (the current app's `ExportShow`): every layer
/// (whose eye is open), the final picture (no storyboard, rough, tie-down or tone lines),
/// what the view shows, or each stage that has layers as a file of its own.
pub const SHOWS: [&str; 4] = ["Every layer", "Final", "As the view shows", "Each stage"];
pub const SHOW_EACH: usize = 3;

/// A stage's pass as a file of its own: `Walk cycle.mp4` → `Walk cycle_Rough.mp4` (the
/// current app's `stageFile`).
pub fn stage_file(path: &std::path::Path, label: &str) -> PathBuf {
    let safe: String = label
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    let stem = path
        .file_stem()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_default();
    let name = match path.extension() {
        Some(x) => format!("{stem}_{}.{}", safe.trim(), x.to_string_lossy()),
        None => format!("{stem}_{}", safe.trim()),
    };
    path.with_file_name(name)
}

/// The layers this export (or its pass) leaves out.
fn left_out(s: &State) -> Vec<u32> {
    hidden_for(s, s.export.show, s.export.pass_now.as_deref())
}

/// The layers an export leaves out by stage ([`SHOWS`]: `show`; "Each stage": the pass's
/// `stage`), as the current app's `exportPasses` with `layersInView`: layers with no stage
/// always go out.
pub fn hidden_for(s: &State, show: usize, stage: Option<&str>) -> Vec<u32> {
    // (normal maps go out as their own picture, beside it)
    let mut out = hidden_by_show(s, show, stage);
    out.extend(s.normals.layers.iter().copied());
    out
}

fn hidden_by_show(s: &State, show: usize, stage: Option<&str>) -> Vec<u32> {
    use crate::shell::engine::frames;
    match show {
        1 => {
            let fin = frames::VIEW_PRESETS
                .iter()
                .find(|(id, ..)| *id == "final")
                .and_then(|p| p.2)
                .unwrap_or(&[]);
            frames::hidden_by_stages(s, &fin.iter().map(|x| x.to_string()).collect::<Vec<_>>())
        }
        2 => frames::view_hidden_layers(s),
        SHOW_EACH => match stage {
            Some(st) => frames::hidden_by_stages(s, &[st.to_string()]),
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// What an export covers: this cut (or its loop range), the scene open, every scene (each
/// cut through its camera, with the transitions between them).
pub const SCOPES: [&str; 3] = ["Cut", "Scene", "Everything"];

/// The frames an export goes over (first, last; 0-based): the loop range, or the cut.
pub fn range(s: &State, loop_only: bool) -> (u32, u32) {
    let last = s.frames.saturating_sub(1);
    match s.sheet.loop_range {
        Some((a, b)) if loop_only && a.min(last) <= b.min(last) => (a.min(last), b.min(last)),
        _ => (0, last),
    }
}

/// A transition's effect on a frame: darkened, whitened, or another frame laid over it
/// (`cuts::OutFrame`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fx {
    pub dim: Option<f32>,
    pub white: Option<f32>,
    /// the frame over it: its pairs, its camera (an index into [`Plan::cameras`]), opacity
    /// (with a shape: how far the shape has grown, the frame showing whole inside it)
    pub over: Option<(Vec<u32>, usize, f32)>,
    /// a wipe or an iris (S23-T13)
    pub shape: Option<cuts::Shape>,
}

impl Fx {
    pub fn none(&self) -> bool {
        self.dim.is_none() && self.white.is_none() && self.over.is_none()
    }
}

/// One frame to write: each layer's drawing (painter layer id, drawing id; flattened, as
/// [`brush::Painter::render_frame`] takes them), held for `repeat` output frames, through a
/// camera ([`Plan::cameras`]), with a transition's effect.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanFrame {
    pub pairs: Vec<u32>,
    pub repeat: u32,
    pub cam: usize,
    pub fx: Fx,
    /// keyframed layers' looks on this frame (painter layer id)
    pub motion: Vec<(u32, brush::style::Motion)>,
    /// its cut's finishing (S9-T04): an index into [`Plan::finishes`]
    pub finish: Option<usize>,
}

/// The frames an export writes (the same frames following each other made one held
/// frame), and each drawing's first and last plan frame.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub frames: Vec<PlanFrame>,
    pub spans: HashMap<u32, (usize, usize)>,
    /// each cut's camera (x, y, w, h), as the frames name them
    pub cameras: Vec<[f64; 4]>,
    /// the cuts' finishes (S9-T04), as the frames name them
    pub finishes: Vec<ppstudio::Finish>,
}

impl Plan {
    /// The open cut's frames `first..=last`, through its camera.
    pub fn new(s: &State, first: u32, last: u32) -> Plan {
        let (si, ci) = (s.cuts.scene, s.cuts.cut);
        let frames: Vec<cuts::OutFrame> = (first..=last)
            .map(|f| cuts::OutFrame::plain((si, ci, f)))
            .collect();
        Plan::of(s, &frames)
    }

    /// Output frames of any cuts (`cuts::out_frames`).
    pub fn of(s: &State, out: &[cuts::OutFrame]) -> Plan {
        let mut cameras: Vec<[f64; 4]> = Vec::new();
        let mut cam_of = |si: usize, ci: usize, fr: u32| {
            let c = cuts::camera_at(s, si, ci, fr);
            let c = [c.x, c.y, c.w, c.h];
            match cameras.iter().position(|x| *x == c) {
                Some(i) => i,
                None => {
                    cameras.push(c);
                    cameras.len() - 1
                }
            }
        };
        // (each cut's drawings on each of its frames, read once a cut)
        let mut cache: HashMap<cuts::Source, Vec<u32>> = HashMap::new();
        let mut pairs_of = |src: cuts::Source| {
            cache
                .entry(src)
                .or_insert_with(|| cuts::pairs_at(s, src))
                .clone()
        };
        let mut finishes: Vec<ppstudio::Finish> = Vec::new();
        let mut finish_of = |si: usize, ci: usize| {
            let f = super::finish::finish_of(s, (si, ci))?;
            Some(match finishes.iter().position(|x| x == f) {
                Some(i) => i,
                None => {
                    finishes.push(f.clone());
                    finishes.len() - 1
                }
            })
        };
        let mut frames: Vec<PlanFrame> = Vec::new();
        for o in out {
            let (si, ci, fr) = o.src;
            let f = PlanFrame {
                pairs: pairs_of(o.src),
                repeat: 1,
                cam: cam_of(si, ci, fr),
                motion: super::motion::motions_in(s, (si, ci), fr),
                finish: finish_of(si, ci),
                fx: Fx {
                    dim: o.dim,
                    white: o.white,
                    over: o
                        .over
                        .map(|(src, a)| (pairs_of(src), cam_of(src.0, src.1, src.2), a)),
                    shape: o.shape,
                },
            };
            match frames.last_mut() {
                Some(p)
                    if p.pairs == f.pairs
                        && p.cam == f.cam
                        && p.fx == f.fx
                        && p.motion == f.motion
                        && p.finish == f.finish =>
                {
                    p.repeat += 1
                }
                _ => frames.push(f),
            }
        }
        let mut spans: HashMap<u32, (usize, usize)> = HashMap::new();
        for (i, p) in frames.iter().enumerate() {
            for d in p.drawings() {
                spans.entry(d).and_modify(|s| s.1 = i).or_insert((i, i));
            }
        }
        Plan {
            frames,
            spans,
            cameras,
            finishes,
        }
    }

    /// Output frames in all.
    pub fn total(&self) -> u32 {
        self.frames.iter().map(|f| f.repeat).sum()
    }

    /// Whether frames are cut out of the canvas (a camera, or several), or have a
    /// transition: the renderer frames each one itself then.
    pub fn framed(&self, doc: (u32, u32)) -> bool {
        let whole = [0.0, 0.0, doc.0 as f64, doc.1 as f64];
        self.cameras.iter().any(|c| *c != whole) || self.frames.iter().any(|f| !f.fx.none())
    }
}

impl PlanFrame {
    /// The drawings it shows (its own, and the one over it), none blank.
    pub fn drawings(&self) -> impl Iterator<Item = u32> + '_ {
        self.pairs
            .chunks(2)
            .map(|c| c[1])
            .chain(
                self.fx
                    .over
                    .iter()
                    .flat_map(|(p, _, _)| p.chunks(2).map(|c| c[1])),
            )
            .filter(|d| *d != 0)
    }
}

/// What the window still has to send the renderer, one at a time.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    /// a drawing's pixels (to merge into its layer's static run: the layer)
    Copy(u32, Option<u32>),
    /// a plan frame
    Frame(usize),
}

/// A drawing being copied a part at a time: its tiles, how far it's got, the copy so far,
/// and the painter's history when it started (changed: it starts again).
struct Partial {
    keys: Vec<(i32, i32)>,
    at: usize,
    copy: brush::DrawingCopy,
    edits: u64,
}

/// An export being written.
struct Run {
    tx: mpsc::Sender<worker::Msg>,
    plan: Plan,
    /// plan frames queued, and what's queued but not sent yet (the first: perhaps a part
    /// copied)
    queued: usize,
    pending: VecDeque<Item>,
    partial: Option<Partial>,
    /// tiles' memory to copy into (the renderer's, see [`worker::Shared::spare`])
    spare: brush::TileBuffers,
    /// the layers merged into static runs, bottom first
    runs: Vec<Vec<u32>>,
    shared: Arc<worker::Shared>,
    done: mpsc::Receiver<worker::Outcome>,
}

/// An export in progress, between calls.
#[derive(Default)]
pub struct Exporter {
    /// FFmpeg being looked for (and what it can write)
    looking: Option<mpsc::Receiver<Vec<Format>>>,
    /// the file dialog asked
    asked: Option<dialog::Asked>,
    run: Option<Run>,
    /// the last export's outcome and measurements (for checks)
    pub last: Option<worker::Outcome>,
    /// a Photoshop file being written (its outcome comes once)
    psd: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    /// files written one at a time (a PSD a frame, a PNG sequence a layer)
    each: Option<each::EachRun>,
    /// the window's time spent copying drawings for the export: the longest tick, in all
    pub feed_max: Duration,
    pub feed_total: Duration,
    /// each tick's copying of the last export (for checks)
    pub feed_ticks: Vec<Duration>,
    /// the longest single step of it, and what it was; the longest whole tick, and start
    pub step_max: (Duration, String),
    pub tick_max: Duration,
    pub start_took: Duration,
    /// when the dialog's progress last moved
    shown_at: Option<Instant>,
}

impl Exporter {
    /// Whether an export is still being written (a film, files one at a time, or a PSD).
    pub fn busy(&self) -> bool {
        self.run.is_some() || self.each.is_some() || self.psd.is_some()
    }
}

impl std::fmt::Debug for Exporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Exporter")
            .field("running", &self.run.is_some())
            .finish()
    }
}

/// The video formats FFmpeg can write here (none without FFmpeg), looked for on another
/// thread (running it takes a while).
fn look_for_ffmpeg() -> mpsc::Receiver<Vec<Format>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let v = krayumi_export::find_ffmpeg()
            .map(|p| krayumi_export::video_formats(&p))
            .unwrap_or_default();
        let _ = tx.send(v);
    });
    rx
}

/// An export action (Export…, the dialog's buttons). Returns whether it was one and the
/// picture may have changed.
pub fn apply(e: &mut Engine, s: &mut State, a: &Action) -> bool {
    match a {
        Action::File(n) if n == "Export…" => {
            s.export.open = true;
            s.export.canvas_dpi = canvas_dpi(e, s);
            if !s.export.busy() {
                s.export.status = Status::Idle;
                // it starts on the format Settings names
                (s.export.format, s.export.files) = format_of_key(&s.settings.export_format);
            }
            if s.export.videos.is_none() && e.exporter.looking.is_none() {
                e.exporter.looking = Some(look_for_ffmpeg());
            }
            true
        }
        Action::Other(n) if n == ops::BURN_ON || n == ops::BURN_OFF => {
            s.export.burn.on = n == ops::BURN_ON;
            // (the switch is in the Export window: it's up)
            s.export.open |= s.export.burn.on;
            true
        }
        Action::Other(n) if n == ops::START => {
            if !s.export.busy() && !s.export.available(s.export.format) {
                // (said in the dialog, rather than nothing happening)
                let f = format_name(s.export.format);
                s.export.status = Status::Failed(match &s.export.videos {
                    None => format!("Still looking for FFmpeg, which {f} needs: a moment."),
                    Some(v) if v.is_empty() => format!(
                        "{f} needs FFmpeg, which isn't installed. Install it (or set \
                         KRAYUMI_FFMPEG to it), or export a GIF or PNGs."
                    ),
                    // (the LGPL FFmpeg that comes with the app has no x264: MP4 there is
                    // Windows' own encoder, which Linux doesn't have)
                    Some(_) if s.export.format == Format::Mp4 => format!(
                        "{f} on this computer needs an FFmpeg with H.264 (x264): install \
                         FFmpeg from your system's packages, or export WebM instead."
                    ),
                    Some(_) => format!("This FFmpeg can't write {f}."),
                });
            } else if !s.export.busy() {
                let f = s.export.format;
                let stem = match s.export.scope {
                    1 => s.cuts.open_scene().name.clone(),
                    2 => s.project.name.clone(),
                    _ => s.cut_name.clone(),
                };
                let name = format!("{}.{}", file_stem(&stem), f.extension());
                let label = match f {
                    f if f.is_sequence() => format!("{} images", format_name(f)),
                    _ => format!("{} file", format_name(f)),
                };
                e.exporter.asked = Some(dialog::ask(dialog::Ask {
                    title: "Export".into(),
                    save: true,
                    name: Some(name),
                    filters: vec![(label, vec![format!("*.{}", f.extension())])],
                }));
                s.export.status = Status::Asking;
            }
            true
        }
        Action::Other(n) if n == ops::CANCEL => {
            e.exporter.asked = None;
            if let Some(r) = &e.exporter.run {
                r.shared.cancel.store(true, Ordering::Relaxed);
                let _ = r.tx.send(worker::Msg::End);
            }
            if let Some(r) = &e.exporter.each {
                r.cancel.store(true, Ordering::Relaxed);
            }
            if s.export.status == Status::Asking {
                s.export.status = Status::Idle;
            }
            true
        }
        Action::Other(n) if n == ops::CLOSE => {
            if !s.export.busy() {
                s.export.open = false;
                s.export.status = Status::Idle;
            }
            true
        }
        Action::Other(n) if n == ops::BACK => {
            if !s.export.busy() {
                s.export.status = Status::Idle;
            }
            true
        }
        Action::Other(n) if n == ops::SHOW => {
            if let Status::Done(p) = &s.export.status {
                show_in_folder(p);
            }
            true
        }
        _ => false,
    }
}

/// A file name from the cut's.
fn file_stem(cut: &str) -> String {
    let s: String = cut
        .chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    if s.trim().is_empty() {
        "Export".into()
    } else {
        s.trim().to_string()
    }
}

/// Opens the folder a file is in, in the file manager (on the person's click).
pub(crate) fn show_in_folder(p: &std::path::Path) {
    // (only the app run by its owner opens the file manager: never a check or a test)
    if !crate::shell::dialog::system_windows_allowed() {
        return;
    }
    let Some(dir) = p.parent() else { return };
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Ok(mut c) = std::process::Command::new(opener)
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        // (reaped once it's done)
        std::thread::spawn(move || c.wait());
    }
}

/// Starts writing to `path` what the dialog asks for.
pub fn start(e: &mut Engine, s: &mut State, path: PathBuf) {
    if s.export.format == Format::Psd && s.export.files == Files::Usual {
        let mut path = path;
        if path
            .extension()
            .is_none_or(|x| !x.eq_ignore_ascii_case("psd"))
        {
            path.set_extension("psd");
        }
        e.exporter.psd = Some(psd::start(e, path, s.print_dpi.map(f64::from)));
        s.export.status = Status::Running { done: 0, total: 1 };
        s.export_progress = Some((0, 1));
        return;
    }
    // each stage: a file for each stage that has layers, one after another
    let mut path = path;
    if s.export.show == SHOW_EACH && s.export.pass_now.is_none() {
        let used: Vec<(String, String)> = crate::shell::engine::frames::STAGE_NAMES
            .iter()
            .filter(|(k, _)| s.stages.values().any(|x| x == k))
            .map(|(k, n)| (n.to_string(), k.to_string()))
            .collect();
        if let Some(((label, st), rest)) = used.split_first() {
            s.export.pass_base = Some(path.clone());
            path = stage_file(&path, label);
            s.export.pass_now = Some(st.clone());
            s.export.passes = rest.to_vec();
        }
    }
    let hidden = left_out(s);
    // a picture: its normal maps beside it, as a PNG of their own
    if s.export.format == Format::Png
        && !s.normals.layers.is_empty()
        && let Err(why) = crate::shell::engine::normal_map::save_png(
            e,
            s,
            &crate::shell::engine::normal_map::beside(&path),
        )
    {
        s.project.note = format!("The normal map couldn't be saved: {why}");
    }
    let x = &s.export;
    // a file a frame or a sequence a layer: written one at a time (each cut's frames as
    // they are, no transitions between them, as the current app's)
    let kind = each_kind(x);
    let out = out_frames_of(s, kind.is_some());
    let outs = resampled(&out, s.fps.max(1), x.fps);
    let plan = Plan::of(s, &outs);
    // review burn-in on each output frame (S23-T29; not files written a frame or layer at
    // a time)
    let burned = burn::for_export(s, &outs, if x.fps > 0 { x.fps } else { s.fps.max(1) });
    let (first, last) = range(s, x.loop_only);
    let sound_scenes = matches!(x.scope, 1 | 2).then(|| export_scenes(s));
    let x = &s.export;
    let (dw, dh) = (e.painter.width(), e.painter.height());
    // the size: the first cut's camera's (the document's when it has none), as chosen
    let base = plan
        .cameras
        .first()
        .copied()
        .unwrap_or([0.0, 0.0, dw as f64, dh as f64]);
    let (bw, bh) = (
        base[2].round().max(1.0) as u32,
        base[3].round().max(1.0) as u32,
    );
    let out = out_size(x.size, bw, bh, is_video(x.format));
    if let Some(kind) = kind {
        let transparent = x.transparent && x.can_be_transparent();
        let dpi = s.print_dpi.map(f64::from);
        let run = each::start(
            e,
            kind,
            &path,
            plan,
            out,
            transparent,
            &hidden,
            credits(s),
            dpi,
        );
        s.export.status = Status::Running {
            done: 0,
            total: run.total,
        };
        s.export_progress = Some((0, run.total));
        e.exporter.each = Some(run);
        return;
    }
    let framed = plan.framed((dw, dh));
    let layers: Vec<worker::LayerSetup> = e
        .painter
        .layers()
        .iter()
        .map(|l| worker::LayerSetup {
            id: l.id,
            props: {
                let mut p = l.props.clone();
                // (by stage: these layers left out, as hidden ones are)
                p.visible &= !hidden.contains(&l.id);
                p
            },
            mask: e.painter.mask_copy(l.id),
        })
        .collect();
    let runs = static_runs(&layers, &plan, &s.roles);
    // the cuts' finishing (S9-T04)
    let finishing = (!plan.finishes.is_empty()).then(|| worker::Finishing {
        grain: plan.finishes.iter().any(|f| f.grain > 0.0),
        finishes: plan.finishes.clone(),
        roles: s.roles.clone(),
    });
    let job = worker::Job {
        format: x.format,
        dpi: s.print_dpi.map(f64::from),
        path,
        doc: (dw, dh),
        out,
        fps: if x.fps > 0 { x.fps } else { s.fps.max(1) },
        transparent: x.transparent && x.can_be_transparent(),
        frames: plan.frames.len() as u32,
        total: plan.total(),
        layers,
        runs: runs.clone(),
        // (x264 with frame threads takes 1.4 GB at 1080p, 2 GB at 4K; sliced: 0.45, 1.2)
        lean: true,
        // a video: the sound of the same frames
        sound: (is_video(x.format) && !x.no_sound)
            .then(|| match &sound_scenes {
                Some(sc) => crate::shell::engine::sound::for_export_scenes(e, s, sc),
                None => crate::shell::engine::sound::for_export(e, s, first, last),
            })
            .flatten(),
        cameras: if framed {
            plan.cameras.clone()
        } else {
            Vec::new()
        },
        quality: quality(s),
        // (GIFs carry no text)
        meta: if x.format == Format::Gif {
            Vec::new()
        } else {
            credits(s)
        },
        once: x.once,
        space: e.space(),
        print: x.print_spec(),
        one_bit: x.one_bit_on().then(|| krayumi_export::one_bit::OneBit {
            dpi: x.one_bit_dpi,
            // (frames come at the size chosen: back to canvas pixels, then to the printer's)
            scale: x.one_bit_dpi as f32 / canvas_dpi(e, s) as f32 * bw as f32 / out.0.max(1) as f32,
        }),
        cycle: super::pixel_art::export_cycle(s),
        deep: e.files.doc.deep,
        // the reference video only when asked for, for this cut's frames on the whole canvas
        video: if sound_scenes.is_none() && !framed {
            super::video_ref::for_export(e, s, first, if x.fps > 0 { x.fps } else { s.fps.max(1) })
        } else {
            None
        },
        burn: burned,
        finishing,
    };
    let total = job.total;
    let (tx, shared, done) = worker::spawn(job);
    s.export.status = Status::Running { done: 0, total };
    s.export_progress = Some((0, total));
    e.exporter.feed_max = Duration::ZERO;
    e.exporter.feed_total = Duration::ZERO;
    e.exporter.feed_ticks.clear();
    e.exporter.step_max = (Duration::ZERO, String::new());
    e.exporter.tick_max = Duration::ZERO;
    e.exporter.run = Some(Run {
        tx,
        plan,
        queued: 0,
        pending: VecDeque::new(),
        partial: None,
        spare: brush::TileBuffers::default(),
        runs,
        shared,
        done,
    });
}

/// Layers next to each other that show the same drawing all through the export, in normal
/// blending with no mask, style or clipping (a background, still line work): merged into
/// one before the first frame, so the renderer holds and composites one drawing for them.
/// Runs of two or more, bottom first, by layer id.
fn static_runs(
    layers: &[worker::LayerSetup],
    plan: &Plan,
    roles: &std::collections::BTreeMap<u32, String>,
) -> Vec<Vec<u32>> {
    let Some(first) = plan.frames.first() else {
        return Vec::new();
    };
    if layers.iter().any(|l| l.props.clip) {
        return Vec::new();
    }
    let shows = |f: &PlanFrame, id: u32| f.pairs.chunks(2).find(|c| c[0] == id).map(|c| c[1]);
    let mut runs = Vec::new();
    let mut run: Vec<u32> = Vec::new();
    for l in layers {
        let p = &l.props;
        let d = shows(first, l.id);
        // (a frame laid over another, a dissolve's, counts too)
        let over_shows = |f: &PlanFrame| {
            f.fx.over
                .as_ref()
                .is_none_or(|(p, _, _)| p.chunks(2).find(|c| c[0] == l.id).map(|c| c[1]) == d)
        };
        // (a layer that moves, its keys' or the multiplane's, isn't still)
        let still = d.is_some()
            && plan.frames.iter().all(|f| {
                shows(f, l.id) == d && over_shows(f) && !f.motion.iter().any(|(m, _)| *m == l.id)
            });
        // (a run is one role: finishing composites the roles apart)
        let role = roles.get(&l.id);
        if run.last().is_some_and(|prev| roles.get(prev) != role) {
            runs.push(std::mem::take(&mut run));
        }
        if still
            && p.blend == brush::Blend::Normal
            && p.adjust.is_none()
            && !p.style.any()
            && l.mask.is_none()
        {
            run.push(l.id);
        } else if !run.is_empty() {
            runs.push(std::mem::take(&mut run));
        }
    }
    runs.push(run);
    runs.retain(|r| r.len() >= 2);
    runs
}

/// Copies the drawings the next plan frames show and sends those frames, a few ahead of
/// the renderer, within the tick's budget (a drawing at a time: the copy of one 4K
/// drawing is the most a tick spends past it).
fn feed(e: &mut Engine) {
    // (not while a stroke or a move is half done: the drawing isn't what it'll be)
    if e.is_stroking() || e.float.is_some() || e.painter.transforming() {
        return;
    }
    let t0 = Instant::now();
    let Some(r) = &mut e.exporter.run else { return };
    let rendered = r.shared.rendered.load(Ordering::Relaxed) as usize;
    // (never waits: the renderer holds it only to put more in)
    if let Ok(mut g) = r.shared.spare.try_lock() {
        r.spare.append(std::mem::take(&mut *g));
    }
    while t0.elapsed() < TICK_BUDGET {
        if r.pending.is_empty() {
            if r.queued >= r.plan.frames.len() || r.queued >= rendered + AHEAD {
                break;
            }
            let i = r.queued;
            if i == 0 {
                // the static runs first, bottom up
                for l in r.runs.iter().flatten() {
                    let pairs = &r.plan.frames[0].pairs;
                    if let Some(c) = pairs.chunks(2).find(|c| c[0] == *l) {
                        r.pending.push_back(Item::Copy(c[1], Some(*l)));
                    }
                }
            }
            let f = &r.plan.frames[i];
            let over = f.fx.over.iter().flat_map(|(p, _, _)| p.chunks(2));
            let mut asked: Vec<u32> = Vec::new();
            for c in f.pairs.chunks(2).chain(over) {
                let merged = r.runs.iter().flatten().any(|l| *l == c[0]);
                if c[1] != 0 && !merged && r.plan.spans[&c[1]].0 == i && !asked.contains(&c[1]) {
                    asked.push(c[1]);
                    r.pending.push_back(Item::Copy(c[1], None));
                }
            }
            r.pending.push_back(Item::Frame(i));
            r.queued += 1;
        }
        let Some(&item) = r.pending.front() else {
            break;
        };
        let ts = Instant::now();
        let msg = match item {
            Item::Copy(d, merge) if !e.painter.has_drawing(d) => {
                // kept compressed out of the painter: the export decodes it (the window only
                // hands it over)
                r.partial = None;
                let src = worker::Source::Kept(match e.frames.store.job(d) {
                    Some(j) => j,
                    None => {
                        r.pending.pop_front();
                        let empty = worker::Source::Copy(None);
                        let msg = match merge {
                            Some(layer) => worker::Msg::Merge(layer, empty),
                            None => worker::Msg::Drawing(d, empty),
                        };
                        if r.tx.send(msg).is_err() {
                            break;
                        }
                        continue;
                    }
                });
                match merge {
                    Some(layer) => worker::Msg::Merge(layer, src),
                    None => worker::Msg::Drawing(d, src),
                }
            }
            Item::Copy(d, merge) => {
                let p = &e.painter;
                let part = r.partial.get_or_insert_with(|| Partial {
                    keys: p.drawing_tile_keys(d),
                    at: 0,
                    copy: brush::DrawingCopy::empty(),
                    edits: p.edits(),
                });
                if part.edits != p.edits() {
                    // (painted meanwhile: again from the start)
                    *part = Partial {
                        keys: p.drawing_tile_keys(d),
                        at: 0,
                        copy: brush::DrawingCopy::empty(),
                        edits: p.edits(),
                    };
                }
                // only into the renderer's memory: the window allocates none (with the
                // export allocating on every core, a fresh page can take milliseconds)
                let n = COPY_TILES.min(r.spare.len());
                if n == 0 && part.at < part.keys.len() {
                    break;
                }
                let to = (part.at + n).min(part.keys.len());
                let had = r.spare.len();
                part.copy
                    .absorb(p.drawing_copy_tiles(d, &part.keys[part.at..to], &mut r.spare));
                r.shared
                    .used
                    .fetch_add(had - r.spare.len(), Ordering::Relaxed);
                part.at = to;
                if part.at < part.keys.len() {
                    let took = ts.elapsed();
                    if took > e.exporter.step_max.0 {
                        e.exporter.step_max = (took, format!("part of {item:?}"));
                    }
                    continue;
                }
                let copy = r.partial.take().map(|p| p.copy).filter(|c| !c.is_empty());
                let src = worker::Source::Copy(copy);
                match merge {
                    Some(layer) => worker::Msg::Merge(layer, src),
                    None => worker::Msg::Drawing(d, src),
                }
            }
            Item::Frame(i) => {
                let f = &r.plan.frames[i];
                let mut forget: Vec<u32> =
                    f.drawings().filter(|d| r.plan.spans[d].1 == i).collect();
                forget.sort_unstable();
                forget.dedup();
                worker::Msg::Frame {
                    pairs: f.pairs.clone(),
                    repeat: f.repeat,
                    forget,
                    cam: f.cam,
                    fx: f.fx.clone(),
                    motion: f.motion.clone(),
                    finish: f.finish,
                }
            }
        };
        r.pending.pop_front();
        if r.tx.send(msg).is_err() {
            break;
        }
        let took = ts.elapsed();
        if took > e.exporter.step_max.0 {
            e.exporter.step_max = (took, format!("{item:?}"));
        }
        if item == Item::Frame(r.plan.frames.len() - 1) {
            let _ = r.tx.send(worker::Msg::End);
        }
    }
    let took = t0.elapsed();
    e.exporter.feed_max = e.exporter.feed_max.max(took);
    e.exporter.feed_total += took;
    e.exporter.feed_ticks.push(took);
}

/// Once a loop: an export's progress. Returns whether the interface should redraw.
pub fn tick(e: &mut Engine, s: &mut State, _now: Instant) -> bool {
    let t0 = Instant::now();
    let r = tick_(e, s);
    e.exporter.tick_max = e.exporter.tick_max.max(t0.elapsed());
    r
}

fn tick_(e: &mut Engine, s: &mut State) -> bool {
    let before = s.export.clone();
    let progress = s.export_progress;
    if let Some(rx) = &e.exporter.looking
        && let Ok(v) = rx.try_recv()
    {
        e.exporter.looking = None;
        // a video format FFmpeg can't write gives way to one it can
        if is_video(s.export.format) && !v.contains(&s.export.format) {
            s.export.format = v.first().copied().unwrap_or(Format::Png);
        }
        s.export.videos = Some(v);
    }
    if let Some(a) = &e.exporter.asked
        && let Some(answer) = a.answer()
    {
        e.exporter.asked = None;
        match answer {
            Some(p) => {
                let t = Instant::now();
                start(e, s, p);
                e.exporter.start_took = t.elapsed();
            }
            None => s.export.status = Status::Idle,
        }
    }
    if let Some(rx) = &e.exporter.psd
        && let Ok(r) = rx.try_recv()
    {
        e.exporter.psd = None;
        s.export.status = match r {
            Ok(p) => Status::Done(p),
            Err(m) => Status::Failed(m),
        };
        s.export_progress = None;
    }
    feed(e);
    if let Some(mut r) = e.exporter.each.take() {
        r.feed(e);
        let done = r.written.load(Ordering::Relaxed);
        if let Status::Running { total, done: was } = s.export.status
            && done != was
        {
            s.export.status = Status::Running { done, total };
            s.export_progress = Some((done, total));
        }
        match r.done.try_recv() {
            Ok(out) => {
                s.export.status = match out {
                    Ok(p) => Status::Done(p),
                    Err(m) if m.is_empty() => Status::Idle,
                    Err(m) => Status::Failed(m),
                };
                s.export_progress = None;
                next_pass(e, s);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                s.export.status = Status::Failed("The export stopped.".into());
                s.export_progress = None;
                // (the stages still to come go too)
                next_pass(e, s);
            }
            Err(mpsc::TryRecvError::Empty) => e.exporter.each = Some(r),
        }
    }
    if let Some(r) = &e.exporter.run {
        let done = r.shared.written.load(Ordering::Relaxed);
        let due = e
            .exporter
            .shown_at
            .is_none_or(|t| t.elapsed() >= PROGRESS_EVERY);
        if let Status::Running { total, done: was } = s.export.status
            && done != was
            && due
        {
            s.export.status = Status::Running { done, total };
            s.export_progress = Some((done, total));
            e.exporter.shown_at = Some(Instant::now());
        }
        if let Ok(out) = r.done.try_recv() {
            s.export.status = match &out.result {
                Ok(p) => Status::Done(p.clone()),
                Err(m) if m.is_empty() => Status::Idle,
                Err(m) => Status::Failed(m.clone()),
            };
            s.export_progress = None;
            e.exporter.run = None;
            e.exporter.last = Some(out);
            next_pass(e, s);
        }
    }
    s.export != before || s.export_progress != progress
}

/// An export done: with each stage, the next one's file, or the passes over.
fn next_pass(e: &mut Engine, s: &mut State) {
    let next = matches!(s.export.status, Status::Done(_))
        .then(|| s.export.passes.first().cloned())
        .flatten();
    match (next, s.export.pass_base.clone()) {
        (Some((label, st)), Some(base)) => {
            s.export.passes.remove(0);
            s.export.pass_now = Some(st);
            start(e, s, stage_file(&base, &label));
        }
        _ => {
            s.export.pass_now = None;
            s.export.passes.clear();
            s.export.pass_base = None;
        }
    }
}

/// A file a frame or a sequence a layer: written one at a time ([`each`]).
fn each_kind(x: &ExportUi) -> Option<each::Kind> {
    match (x.format, x.files) {
        (Format::Psd, _) => Some(each::Kind::Psd),
        (Format::Png, Files::PerLayer) => Some(each::Kind::Layers),
        _ => None,
    }
}

/// The scenes a scene-wide export takes (the open one, or every one).
fn export_scenes(s: &State) -> Vec<usize> {
    if s.export.scope == 2 {
        (0..s.cuts.scenes.len()).collect()
    } else {
        vec![s.cuts.scene]
    }
}

/// The output frames the dialog's choices export, at the project's rate: the cut (or its
/// loop range), the scene or every scene with the transitions between cuts (`plain`: none,
/// as the files written one at a time have none).
pub fn out_frames_of(s: &State, plain: bool) -> Vec<cuts::OutFrame> {
    let x = &s.export;
    if matches!(x.scope, 1 | 2) {
        let cs: Vec<(usize, usize, u32, u32)> = export_scenes(s)
            .iter()
            .flat_map(|&si| cuts::scene_cuts(s, si))
            .collect();
        let transition = |a, b| (!plain).then(|| cuts::transition_of(s, a, b)).flatten();
        return cuts::out_frames(&cs, &transition, s.fps.max(1));
    }
    let (first, last) = range(s, x.loop_only);
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    let (head, tail) = x.pad;
    std::iter::repeat_n(first, head as usize)
        .chain(first..=last)
        .chain(std::iter::repeat_n(last, tail as usize))
        .map(|f| cuts::OutFrame::plain((si, ci, f)))
        .collect()
}

/// How many frames the dialog's choices export (at its frame rate).
pub fn frame_count(s: &State) -> u32 {
    let out = out_frames_of(s, each_kind(&s.export).is_some());
    if s.export.fps == 0 || s.export.fps == s.fps {
        return out.len() as u32;
    }
    resampled(&out, s.fps.max(1), s.export.fps).len() as u32
}

/// Output frames at another frame rate (`to`; 0: as they are), each cut's run of frames
/// resampled by time, as a projector would (the current app's `plan`: `round(frames × to /
/// fps)` frames, frame i showing the one at `floor(i × fps / to)`).
pub fn resampled(out: &[cuts::OutFrame], fps: u32, to: u32) -> Vec<cuts::OutFrame> {
    if to == 0 || to == fps || fps == 0 {
        return out.to_vec();
    }
    let mut v = Vec::new();
    let mut i = 0;
    while i < out.len() {
        let cut = (out[i].src.0, out[i].src.1);
        let mut j = i;
        while j < out.len() && (out[j].src.0, out[j].src.1) == cut {
            j += 1;
        }
        let frames = j - i;
        let n = ((frames as f64 * to as f64 / fps as f64).round() as usize).max(1);
        for k in 0..n {
            v.push(out[i + (k * fps as usize / to as usize).min(frames - 1)]);
        }
        i = j;
    }
    v
}

/// When [`tick`] next has something to do.
pub fn next_tick_at(e: &Engine, _s: &State) -> Option<Instant> {
    let x = &e.exporter;
    (x.looking.is_some()
        || x.asked.is_some()
        || x.run.is_some()
        || x.psd.is_some()
        || x.each.is_some())
    .then(|| Instant::now() + POLL)
}

/// How many canvas pixels make an inch: the drawing's own print resolution (Canvas size),
/// else the page resolution a screentone says (the first layer with one), else 600 (a
/// 1-bit export then keeps the canvas's pixels at 600 dpi).
pub fn canvas_dpi(e: &Engine, s: &State) -> u32 {
    s.print_dpi
        .unwrap_or_else(|| {
            e.painter
                .layers()
                .iter()
                .find_map(|l| l.props.style.tone)
                .map_or(600, |t| t.dpi.round() as u32)
        })
        .max(1)
}
