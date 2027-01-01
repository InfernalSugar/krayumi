//! The Krayumi project file, `.ppstudio` (format version 1).
//!
//! A zip archive (see `FORMAT.md` next to this crate for the full description):
//!
//! | Entry | What |
//! |---|---|
//! | `manifest.json` | format and version, canvas, layers, groups, timeline, drawings (as lists of tiles) |
//! | `tiles/<hash>` | one 64×64 tile: RGBA8 (16 384 bytes) or a mask tile, grey (4 096 bytes) |
//! | `strokes.json` | the app's stroke log (kept as given) |
//! | `thumbnail.png` | a small picture for the project browser (optional) |
//! | `audio/<hash>.<ext>` | a sound file a scene plays (as imported: WAV, MP3, OGG…) |
//! | `fonts/<hash>.<ext>` | a font file text layers use (as imported: TTF, OTF, WOFF2) |
//! | `references/<hash>.<ext>` | a reference picture the user imported to draw from (as imported) |
//! | `models/<hash>.<ext>` | a 3D model painted on, its texture the canvas (the app keeps it as OBJ, whatever it was imported as) |
//! | `lines/<drawing>` | a drawing's editable strokes (the app's own data, kept as given) |
//! | `timelapse/<n>.jpg` | the timelapse: a small picture after each change (optional) |
//!
//! Pixels are cut into 64×64 tiles. Empty tiles (fully transparent, or a mask that
//! shows everything) are left out, and identical tiles are stored once, under the
//! BLAKE3 hash of their bytes. That keeps drawings small, and animation frames that
//! repeat a cel cost almost nothing.
//!
//! Layers are timeline tracks; a frame says which drawing each layer shows. Version 1
//! files written by the app have one frame; the shape is ready for animation (S2).

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

pub use colour::Space;

fn is_srgb(s: &Space) -> bool {
    s.is_srgb()
}

mod branches;
mod opened;
pub use branches::{Branch, id_ok as branch_id_ok};
pub use opened::{Opened, Tiles, tile_hash};

/// The `format` field of every manifest.
pub const FORMAT: &str = "ppstudio";
/// The newest version this crate reads. Files are written as version 1, or 2 when their
/// pixels are 16-bit (older apps can't read those tiles: they say to update).
pub const VERSION: u32 = 2;
/// Tile side, in pixels.
pub const TILE: u32 = 64;
const RGBA_TILE: usize = (TILE * TILE * 4) as usize;
/// A 16-bit tile: RGBA, two bytes (little-endian) a channel.
const RGBA16_TILE: usize = (TILE * TILE * 8) as usize;
const MASK_TILE: usize = (TILE * TILE) as usize;
/// Largest canvas side accepted (matches the paint engine).
pub const SIDE_MAX: u32 = 16384;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    Json(serde_json::Error),
    /// Not a project file, or damaged.
    Invalid(String),
    /// Made by a newer Krayumi.
    TooNew(u32),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Zip(e) => write!(f, "not a Krayumi project (zip: {e})"),
            Error::Json(e) => write!(f, "damaged project (manifest: {e})"),
            Error::Invalid(why) => write!(f, "damaged project: {why}"),
            Error::TooNew(v) => write!(
                f,
                "this project was made by a newer Krayumi (format {v}); update the app to open it"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::Zip(e)
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    /// the colour space the pixels are in (left out: sRGB, as every file before it).
    /// An older app opening a P3 project shows its numbers as sRGB: duller, never broken.
    #[serde(default, skip_serializing_if = "is_srgb")]
    pub space: Space,
    /// bits a colour channel: 8 (left out: every file before it), or 16 (smooth gradients;
    /// tiles twice the size)
    #[serde(default = "eight", skip_serializing_if = "is_eight")]
    pub depth: u8,
    /// how many pixels make an inch when it's printed (left out: none set; the app's own
    /// is used, 300 unless changed)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u32>,
}

fn eight() -> u8 {
    8
}
fn is_eight(d: &u8) -> bool {
    *d == 8
}

impl Canvas {
    /// The pixels are 16-bit.
    pub fn deep(&self) -> bool {
        self.depth == 16
    }
}

impl Manifest {
    /// The version a file of this manifest is: 2 for 16-bit pixels, else 1.
    pub fn file_version(&self) -> u32 {
        if self.canvas.deep() { 2 } else { 1 }
    }

    /// As written to a file (its version as its pixels need; a version this crate doesn't
    /// know is kept, so such a file stays refused).
    fn for_file(&self) -> Manifest {
        let mut m = self.clone();
        if m.version <= VERSION {
            m.version = m.file_version();
        }
        m
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    /// 0–1
    pub opacity: f32,
    /// a blend mode's name (FORMAT.md, "Blend modes")
    pub blend: String,
    pub locked: bool,
    pub alpha_lock: bool,
    /// clipped to the layer below
    pub clip: bool,
    /// holds an imported picture
    #[serde(default)]
    pub imported: bool,
    /// its group (0 = none)
    #[serde(default)]
    pub group: u32,
    /// an adjustment layer's settings (the app's JSON); none for paint layers
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjust: Option<String>,
    /// its layer style: stroke, drop shadow and outer glow (the app's JSON object)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<serde_json::Value>,
    /// a text layer's text (the app's JSON: words, font, size…); none for other layers
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// a line (vector) layer: the app keeps its strokes (`lines/<drawing>`) and draws
    /// its pixels from them; its drawings hold those pixels too
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lines: bool,
    /// a fill layer: its fill (the app's JSON: a colour, gradient, pattern, or speed or
    /// focus lines); its
    /// drawings hold the fill's pixels too, so a reader that doesn't know fills shows them
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// a smart layer: the pixels it was made from and how they're placed now; its
    /// drawing holds them placed, so a reader that doesn't know smart layers shows that
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart: Option<Smart>,
    /// a live copy: the layer (id) whose pixels it shows; its drawing holds them as they
    /// were saved, so a reader that doesn't know live copies shows that
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<u32>,
    /// a picture linked to its file (the app's JSON: the file's path, when it last changed,
    /// the box it's placed in); its drawing holds the picture as last read
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// a shape layer's shape (the app's JSON: kind, box, fill, outline); its drawing holds
    /// the shape's pixels too
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
}

/// A smart layer's source ([`Layer::smart`]): the layer's pixels when it became smart,
/// and the projective matrix that places them now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Smart {
    /// the source's tiles (RGBA16, 32 768 bytes each)
    pub tiles: Vec<TileRef>,
    /// row-major 3×3: canvas (x, y) of the source → (m0 x + m1 y + m2, m3 x + m4 y + m5) /
    /// (m6 x + m7 y + m8)
    pub matrix: [f32; 9],
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    /// the group it's in (0: none; groups nest)
    #[serde(default, skip_serializing_if = "is_zero")]
    pub parent: u32,
    /// a blend mode of its own (its layers put together first, then blended as one);
    /// none: pass-through
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<String>,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// One frame: which drawing each layer shows (a layer missing here is empty).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Frame {
    /// layer id → drawing id
    pub cels: BTreeMap<u32, String>,
    /// how many frames it is held for (1 = "on ones")
    #[serde(default = "one")]
    pub hold: u32,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub fps: u32,
    /// what shows on each frame, every cut one after another (for simple readers)
    pub frames: Vec<Frame>,
    /// the animation as it is edited: scenes → cuts → each layer's exposures. When
    /// present, `frames` is its flattening ([`Timeline::flatten`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<Scene>,
    /// static layers (backgrounds, overlays): each shows its first drawing in a cut all
    /// cut long, and doesn't count towards the cut's length
    #[serde(
        default,
        rename = "staticLayers",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub static_layers: Vec<u32>,
    /// mouth charts for lip-sync: which drawing of a layer is each mouth shape
    #[serde(default, rename = "mouthCharts", skip_serializing_if = "Vec::is_empty")]
    pub mouth_charts: Vec<MouthChart>,
    /// the drawing library: sets of drawings to reuse (hands, eyes, blinks), each a
    /// layer's; a cel showing one shows the drawing itself, so fixing it fixes every use
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub library: Vec<LibrarySet>,
    /// bones: rigs that bend a layer's drawing into poses
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rigs: Vec<Rig>,
    /// rig animations saved to reuse on other characters (S23-T05)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cycles: Vec<RigCycle>,
    /// what drawings are in the animation: drawing id → "key", "breakdown" or "inbetween"
    #[serde(
        default,
        rename = "drawingKinds",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub drawing_kinds: BTreeMap<String, String>,
    /// each layer's production stage: layer id → one of [`STAGES`] (layers with none
    /// belong to every stage)
    #[serde(
        default,
        rename = "layerStages",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub layer_stages: BTreeMap<String, String>,
    /// shading layers' tones (S20-T01): layer id → `#rrggbb`, the colour the brush takes
    /// when the layer is picked (a Shadow layer's violet). Older files have none.
    #[serde(
        default,
        rename = "layerTones",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub layer_tones: BTreeMap<String, String>,
    /// character palettes: named colours (a character's skin, hair…), most often from
    /// its model sheet
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palettes: Vec<Palette>,
    /// colorize masks: hints layer id → the line layer it colours, the flats layer it
    /// makes and its gap width
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colorize: BTreeMap<String, Colorize>,
    /// keyframed layer properties: layer id → its keys (frames within the cut)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub motion: BTreeMap<String, Vec<MotionKey>>,
    /// the multiplane (S9-T05): layer id → how far it is from the camera (1: where it's
    /// drawn; see [`DEPTH_MIN`]). Layers with none move with the camera as drawn.
    #[serde(
        default,
        rename = "layerDepths",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub layer_depths: BTreeMap<String, f32>,
    /// what each layer is when a cut is finished (S9-T04): layer id → one of
    /// [`LAYER_ROLES`]. Layers with none are cels.
    #[serde(
        default,
        rename = "layerRoles",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub layer_roles: BTreeMap<String, String>,
}

/// A key of a layer's keyframed properties (opacity, position, size, turn) at a frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionKey {
    /// frame within the cut (0-based)
    pub frame: u32,
    /// 0–1
    pub opacity: f32,
    /// px across and down
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    /// degrees, anticlockwise
    pub angle: f32,
    /// how it goes to the next key: linear, in, out, inout, hold, or curve (its own
    /// timing curve, [`MotionKey::curve`])
    pub ease: String,
    /// the timing curve to the next key when the ease is "curve" (S23-T01): a cubic
    /// Bézier from (0, 0) to (1, 1) through (x1, y1) and (x2, y2), as CSS's
    /// `cubic-bezier`; x is the time between the keys, y how far along it has got
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<[f32; 4]>,
    /// the motion path's handles at this key (px from its position): towards the key
    /// before and the key after. Without them the layer goes in a straight line.
    #[serde(default, rename = "pathIn", skip_serializing_if = "Option::is_none")]
    pub path_in: Option<[f32; 2]>,
    #[serde(default, rename = "pathOut", skip_serializing_if = "Option::is_none")]
    pub path_out: Option<[f32; 2]>,
    /// a Gaussian blur over the layer, px (0: sharp; files before it have none)
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub blur: f32,
}

impl MotionKey {
    /// A key with no curve and no path handles.
    pub fn plain(
        frame: u32,
        opacity: f32,
        (x, y): (f32, f32),
        scale: f32,
        angle: f32,
        ease: &str,
    ) -> MotionKey {
        MotionKey {
            frame,
            opacity,
            x,
            y,
            scale,
            angle,
            ease: ease.to_string(),
            curve: None,
            path_in: None,
            path_out: None,
            blur: 0.0,
        }
    }

    /// Its curve and handles are in range (a curve's x within 0–1, its y and the
    /// handles finite and within reach).
    pub fn shape_ok(&self) -> bool {
        let curve = self.curve.is_none_or(|c| {
            (0.0..=1.0).contains(&c[0])
                && (0.0..=1.0).contains(&c[2])
                && [c[1], c[3]]
                    .iter()
                    .all(|v| (-CURVE_Y_MAX..=CURVE_Y_MAX + 1.0).contains(v))
        });
        let handle = |h: Option<[f32; 2]>| {
            h.is_none_or(|h| {
                h.iter()
                    .all(|v| v.is_finite() && v.abs() <= PATH_HANDLE_MAX)
            })
        };
        curve && handle(self.path_in) && handle(self.path_out)
    }

    /// Its curve and handles brought into range (and dropped when they aren't numbers).
    pub fn fix_shape(&mut self) {
        if let Some(c) = &mut self.curve {
            if c.iter().all(|v| v.is_finite()) {
                c[0] = c[0].clamp(0.0, 1.0);
                c[2] = c[2].clamp(0.0, 1.0);
                c[1] = c[1].clamp(-CURVE_Y_MAX, CURVE_Y_MAX + 1.0);
                c[3] = c[3].clamp(-CURVE_Y_MAX, CURVE_Y_MAX + 1.0);
            } else {
                self.curve = None;
            }
        }
        for h in [&mut self.path_in, &mut self.path_out] {
            if let Some(v) = h {
                if v.iter().all(|x| x.is_finite()) {
                    *v = v.map(|x| x.clamp(-PATH_HANDLE_MAX, PATH_HANDLE_MAX));
                } else {
                    *h = None;
                }
            }
        }
    }
}

/// The eases a key can have.
pub const EASES: [&str; 6] = ["linear", "in", "out", "inout", "hold", "curve"];

/// A timing chart as an ease (S8-T01): `chart:` then the places of the in-betweens between
/// this key and the next, each 0–1 of the way (`chart:0.1,0.35,0.7` for four frames). The
/// key moves through them in a straight line from one frame to the next, as an animator's
/// spacing chart says. Apps that don't know charts read it as an even ease.
pub const CHART_EASE: &str = "chart:";
/// The most ticks a chart can have.
pub const CHART_TICKS_MAX: usize = 240;

/// The ticks of a chart ease (None: not a chart, or one that can't be read).
pub fn chart_ticks(ease: &str) -> Option<Vec<f32>> {
    let rest = ease.strip_prefix(CHART_EASE)?;
    if rest.trim().is_empty() {
        return Some(Vec::new());
    }
    let v: Option<Vec<f32>> = rest
        .split(',')
        .map(|x| {
            x.trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && (-1.0..=2.0).contains(v))
        })
        .collect();
    v.filter(|v| v.len() <= CHART_TICKS_MAX)
}

/// An ease a key can have: one of [`EASES`], or a timing chart.
pub fn ease_ok(ease: &str) -> bool {
    EASES.contains(&ease) || chart_ticks(ease).is_some()
}
/// How far a timing curve's handles may go past 0 and 1 (an overshoot, a wind-up).
pub const CURVE_Y_MAX: f32 = 2.0;
/// How far a path handle may reach from its key (px).
pub const PATH_HANDLE_MAX: f32 = 100_000.0;
/// How many keys a layer keeps.
pub const MOTION_KEYS_MAX: usize = 500;

/// A colorize mask (Krita's): flat colours for a line layer from rough colour hints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Colorize {
    /// the line layer's id
    pub lines: u32,
    /// the flats layer's id (made from the hints and the lines)
    pub flats: u32,
    /// line gaps up to this wide (px) hold the colour back
    pub gap: f32,
}

/// Colorize masks' gap widths are kept to this (px).
pub const COLORIZE_GAP_MAX: f32 = 64.0;

/// A character palette: a name and its named colours.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Palette {
    pub name: String,
    #[serde(default)]
    pub colours: Vec<PaletteColour>,
}

/// A palette colour: its name ("Skin shadow") and `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PaletteColour {
    pub name: String,
    pub hex: String,
}

/// The most palettes a project keeps, colours a palette has, and characters a name has.
pub const PALETTES_MAX: usize = 32;
pub const PALETTE_COLOURS_MAX: usize = 64;
pub const PALETTE_NAME_MAX: usize = 40;

fn is_hex_colour(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Palette {
    /// Within the limits, every colour `#rrggbb`.
    fn is_valid(&self) -> bool {
        self.name.chars().count() <= PALETTE_NAME_MAX
            && self.colours.len() <= PALETTE_COLOURS_MAX
            && self
                .colours
                .iter()
                .all(|c| is_hex_colour(&c.hex) && c.name.chars().count() <= PALETTE_NAME_MAX)
    }
}

/// What a drawing can be marked as.
pub const DRAWING_KINDS: [&str; 3] = ["key", "breakdown", "inbetween"];

/// The production stages a layer can be in, in the order the work goes.
pub const STAGES: [&str; 8] = [
    "board", "rough", "tiedown", "clean", "tone", "flats", "shade", "comp",
];

/// The mouth shapes lip-sync uses (Rhubarb's: A–F, and the extended G, H and X).
pub const MOUTH_SHAPES: &str = "ABCDEFGHX";

/// A mouth chart: the drawing of a layer drawn for each mouth shape.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MouthChart {
    pub layer: u32,
    /// shape ("A"…"H", "X") → drawing id
    pub shapes: BTreeMap<String, String>,
}

/// A set in the drawing library: its name, its layer, its drawings (each with a label).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LibrarySet {
    pub name: String,
    pub layer: u32,
    pub items: Vec<LibraryItem>,
}

/// A drawing in a library set.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LibraryItem {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub drawing: String,
}

/// A rig: bones over a layer's drawing (`rest`), its pose keys, how often it makes a
/// drawing, and the layers pinned to its bones.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Rig {
    pub layer: u32,
    pub rest: String,
    pub bones: Vec<RigBone>,
    #[serde(default)]
    pub keys: Vec<PoseKey>,
    #[serde(default = "two")]
    pub step: u32,
    /// (layer, bone)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<(u32, u32)>,
    /// weights painted by hand: [bone, x, y, radius]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paint: Vec<[f32; 4]>,
    /// pose sliders and pads (S23-T04)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sliders: Vec<RigSlider>,
    /// the root's moves (S23-T05): [frame, x, y], the bones that start nowhere moved
    /// by as much (canvas pixels), on a smooth curve through them
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub root: Vec<[f32; 3]>,
    /// deformers (S23-T07): the rest drawing bent before the bones bend it
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deformers: Vec<Deformer>,
    /// bones made longer or shorter on frames
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stretch: Vec<StretchKey>,
    /// bones' ends held at a spot over some frames (a foot on the floor)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plants: Vec<Plant>,
    /// wind on the springy bones
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<Wind>,
    /// what its sliders follow when it's performed live (one each at most)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub live: Vec<LiveWire>,
}

/// What a slider follows live: `input` is "mic" (loudness), "blink", or a game controller's
/// control ("axis:0+", "button:3"); `amount` how strongly (0.25 to 4; 1 as it is).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LiveWire {
    pub slider: u32,
    pub input: String,
    #[serde(default = "one_f")]
    pub amount: f32,
}

/// Each bone's length on a frame, as many times its own (missing: 1), eased to the next. A
/// longer bone is as much thinner.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StretchKey {
    pub frame: u32,
    pub lengths: Vec<f32>,
    pub ease: String,
}

/// Bone `bone`'s end held at `at` (canvas pixels) on frames `from` to `to` (both in).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Plant {
    pub bone: u32,
    pub from: u32,
    pub to: u32,
    pub at: [f32; 2],
}

/// Wind on a rig's springy bones: the way it blows (degrees, 0 to the right, 90 down the
/// screen), how strong and how gusty (each 0 to 1), and the last frame it blows on.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Wind {
    pub angle: f32,
    pub strength: f32,
    pub gust: f32,
    pub last: u32,
}

/// The most planted ends a rig, and shapes a slider, can have.
pub const PLANTS_MAX: usize = 512;
pub const SLIDER_SHAPES_MAX: usize = 256;

/// A deformer (S23-T07): `kind` is "curve" (a bendy line through a limb: `rest` its
/// points, `reach` how far each side it bends the drawing), "envelope" (handles round an
/// outline: `rest` the outline), "mesh" (a grid: `rest` its points row by row, `cols` a
/// row) or "squash" (squash and stretch keeping the area: `rest` the point it squashes
/// towards; a key's one point is [amount, angle in degrees]). Its keys move the points.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Deformer {
    pub kind: String,
    pub rest: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub cols: u32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub reach: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<DeformKey>,
    /// a mesh over one joint: its outside points stay put, so it meets the rest of the
    /// drawing with no tear
    #[serde(
        default,
        rename = "fixedEdge",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub fixed_edge: bool,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

/// A deformer's points on a frame, eased to the next.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DeformKey {
    pub frame: u32,
    pub pts: Vec<[f32; 2]>,
    pub ease: String,
}

/// The kinds of deformer; the most a rig has, and points one has.
pub const DEFORMER_KINDS: [&str; 4] = ["curve", "envelope", "mesh", "squash"];
pub const DEFORMERS_MAX: usize = 16;
pub const DEFORM_POINTS_MAX: usize = 256;

/// A rig animation saved to reuse (S23-T05): the bones it was made on (at rest, named),
/// and its pose on each frame (each bone's own turn, the root's move).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RigCycle {
    pub name: String,
    pub bones: Vec<RigBone>,
    pub frames: Vec<CycleFrame>,
}

/// A saved animation's pose on a frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CycleFrame {
    pub turns: Vec<f32>,
    #[serde(default)]
    pub shift: [f32; 2],
}

/// The most saved animations a project, and frames one, can have.
pub const CYCLES_MAX: usize = 256;
pub const CYCLE_FRAMES_MAX: usize = 2000;

/// A pose slider (S23-T04): saved poses at points along a slider (0 to 1) or on a pad
/// (-1 to 1 each way, a 3 × 3 grid); moving it blends them and adds the blend on top of
/// the keyed pose, so the keys are never changed. Its value can be keyed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RigSlider {
    pub name: String,
    /// a 2D pad (else a slider)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pad: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub poses: Vec<SliderPose>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<SliderKey>,
    /// drawings swapped by it (a mouth, an eye): at a spot, a layer shows a drawing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub swaps: Vec<SliderSwap>,
    /// shapes saved along it (not on a pad): how far it moves deformers' points
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<SliderShape>,
    /// the bone whose turn moves it, in place of keys (not on a pad)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<SliderDriver>,
}

/// A shape saved on a slider: at spot `at` (0 to 1), each of deformer `deformer`'s points
/// moved by as much.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SliderShape {
    pub at: f32,
    pub deformer: u32,
    pub moves: Vec<[f32; 2]>,
}

/// The bone that moves a slider: its own turn from `from` to `to` (radians) runs the slider
/// from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SliderDriver {
    pub bone: u32,
    pub from: f32,
    pub to: f32,
}

/// A drawing swap saved on a slider (S23-T04 follow-up): at spot `at`, layer `layer`
/// shows drawing `drawing`. Between spots, the nearest spot's drawing shows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SliderSwap {
    pub at: [f32; 2],
    pub layer: u32,
    pub drawing: String,
}

/// The most drawing swaps a slider can have.
pub const SLIDER_SWAPS_MAX: usize = 128;

/// A pose saved on a slider: where, and each bone's turn added there (radians).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SliderPose {
    pub at: [f32; 2],
    pub turns: Vec<f32>,
}

/// A slider's value keyed on a frame, eased to the next.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SliderKey {
    pub frame: u32,
    pub at: [f32; 2],
    pub ease: String,
}

/// The most sliders a rig, and poses or keys a slider, can have.
pub const RIG_SLIDERS_MAX: usize = 32;
pub const SLIDER_POSES_MAX: usize = 64;

/// The most painted dabs a rig keeps.
pub const RIG_PAINT_MAX: usize = 20_000;

fn two() -> u32 {
    2
}

/// A bone of a rig: head and tail (canvas pixels), its parent bone.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RigBone {
    pub head: [f32; 2],
    pub tail: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    /// a springy bone (S23-T03): [stiffness, damping, gravity], each 0 to 1
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spring: Option<[f32; 3]>,
    /// its name (S23-T05: an animation goes to the bone of the same name)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

/// A rig's pose on a frame: each bone's own turn (radians), eased to the next.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PoseKey {
    pub frame: u32,
    pub turns: Vec<f32>,
    pub ease: String,
}

/// The most bones and keys a rig, and rigs a project, can have.
pub const RIG_BONES_MAX: usize = 64;
pub const RIG_KEYS_MAX: usize = 2000;

/// The most sets, and drawings a set, a library can have.
pub const LIBRARY_SETS_MAX: usize = 256;
pub const LIBRARY_ITEMS_MAX: usize = 512;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub cuts: Vec<Cut>,
    /// sound: clips placed along the scene (its cuts one after another)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio: Vec<AudioClip>,
    /// sync markers on the scene's frames (beats, accents, lines)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
}

/// A sound file placed in a scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioClip {
    pub name: String,
    /// the file in the archive: `audio/<file>`
    pub file: String,
    /// the scene frame it starts on (negative: it started before the scene)
    #[serde(default)]
    pub start: i64,
    /// loudness (1 = as recorded)
    #[serde(default = "one_f")]
    pub gain: f32,
    #[serde(default)]
    pub muted: bool,
    /// heard alone: while any clip of the scene is soloed, only soloed ones are heard
    /// (S23-T16)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solo: bool,
    /// faded in over its first frames (0: none)
    #[serde(default, rename = "fadeIn", skip_serializing_if = "is_zero_u32")]
    pub fade_in: u32,
    /// faded out over its last frames (0: none)
    #[serde(default, rename = "fadeOut", skip_serializing_if = "is_zero_u32")]
    pub fade_out: u32,
    /// volume keys: [frame in the clip, gain], in order (straight lines between)
    #[serde(default, rename = "volumeKeys", skip_serializing_if = "Vec::is_empty")]
    pub volume_keys: Vec<(i64, f32)>,
}

impl Default for AudioClip {
    fn default() -> Self {
        AudioClip {
            name: String::new(),
            file: String::new(),
            start: 0,
            gain: 1.0,
            muted: false,
            solo: false,
            fade_in: 0,
            fade_out: 0,
            volume_keys: Vec::new(),
        }
    }
}

fn one_f() -> f32 {
    1.0
}

/// A marker on a scene frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Marker {
    pub frame: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// a beat found in the music (Find beats): how strong it is (0–1); none: placed by hand
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<f32>,
}

/// A cut (shot): each layer's exposures, from its first frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Cut {
    pub name: String,
    /// layer id → its exposures in order; a layer missing here is empty all cut long
    pub tracks: BTreeMap<u32, Vec<Exposure>>,
    /// the part of the canvas the cut shows; none: all of it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    /// exposure-sheet notes, frame → text: what happens
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub action: BTreeMap<u32, String>,
    /// exposure-sheet notes, frame → text: what's said
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dialogue: BTreeMap<u32, String>,
    /// how the cut goes into the next one: "flash" or "dissolve" (none: a hard cut). A
    /// transition older apps don't know is written as "dissolve" here, with its own kind in
    /// [`Cut::transition_style`], so they show a dissolve rather than refuse the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<String>,
    /// the transition's own kind (S23-T13): one of [`TRANSITION_STYLES`]
    #[serde(
        default,
        rename = "transitionStyle",
        skip_serializing_if = "Option::is_none"
    )]
    pub transition_style: Option<String>,
    /// the transition's length in frames (none: half a second)
    #[serde(
        default,
        rename = "transitionFrames",
        skip_serializing_if = "Option::is_none"
    )]
    pub transition_frames: Option<u32>,
    /// the camera move its storyboard panel shows (S23-T10): one of [`CAMERA_MOVES`]
    #[serde(
        default,
        rename = "cameraMove",
        skip_serializing_if = "Option::is_none"
    )]
    pub camera_move: Option<String>,
    /// camera shake keys (S23-T25): where the camera is moved to on each frame, over its
    /// own frame; none: still
    #[serde(default, rename = "cameraShake", skip_serializing_if = "Vec::is_empty")]
    pub camera_shake: Vec<ShakeKey>,
    /// camera moves (S9-T05): the camera's frame on key frames, moving between them; none:
    /// still (its [`Cut::camera`])
    #[serde(default, rename = "cameraKeys", skip_serializing_if = "Vec::is_empty")]
    pub camera_keys: Vec<CameraKey>,
    /// the camera keys' zooms are a lens's (every plane grows alike); off: the camera moves
    /// in, and near planes ([`Timeline::layer_depths`]) grow faster than far ones
    #[serde(
        default,
        rename = "cameraLens",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub camera_lens: bool,
    /// finishing (S9-T04): glow, a gradient, film grain, a vignette, a soft background and
    /// light on the cels, by the layers' roles ([`Timeline::layer_roles`])
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    /// the shot board (S23-T20): how far along the cut is (one of [`SHOT_STATUSES`]; none:
    /// storyboard), a note, and who's on it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, rename = "shotNote", skip_serializing_if = "String::is_empty")]
    pub shot_note: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub assignee: String,
    /// production tracking (S15-T13): when the cut is due ("YYYY-MM-DD"; empty: no date)
    /// and its status changes, oldest first (at most [`SHOT_LOG_MAX`])
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub due: String,
    #[serde(default, rename = "shotLog", skip_serializing_if = "Vec::is_empty")]
    pub shot_log: Vec<ShotLog>,
}

/// A cut's status change (S15-T13): when (seconds since 1970), to which status (one of
/// [`SHOT_STATUSES`]) and who made it (their drawing-together name; empty: not known).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShotLog {
    pub at: i64,
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
}

/// The most status changes a cut keeps (the oldest go first).
pub const SHOT_LOG_MAX: usize = 40;

/// A camera shake key (S23-T25): on cut frame `frame`, the camera moved by `x`, `y` canvas
/// pixels and zoomed in by `zoom` (1: as it is), about its centre. Between keys it moves in
/// a straight line; before the first and after the last it holds.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ShakeKey {
    pub frame: u32,
    pub x: f64,
    pub y: f64,
    #[serde(default = "unzoomed")]
    pub zoom: f64,
}

fn unzoomed() -> f64 {
    1.0
}

/// A camera move key (S9-T05): on cut frame `frame` the camera frames this part of the
/// canvas (canvas pixels), and moves to the next key with `ease` (one of
/// [`CAMERA_EASES`]: even, in, out, in and out, or held).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraKey {
    pub frame: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "even_ease")]
    pub ease: String,
}

fn even_ease() -> String {
    "linear".into()
}

/// The eases a camera key may have.
pub const CAMERA_EASES: [&str; 5] = ["linear", "in", "out", "inout", "hold"];

/// What a layer is when a cut is finished (S9-T04): the background, the characters' cels,
/// or effects (glows, sparks, light). Layers with none are cels.
pub const LAYER_ROLES: [&str; 3] = ["background", "cel", "effect"];

/// How far a layer is from the camera on a multiplane (S9-T05), as many times the drawing's
/// own distance: 1 moves with the camera as drawn, 4 a quarter as much (far away), 0.5 twice
/// as much (close to the lens).
pub const DEPTH_MIN: f32 = 0.25;
pub const DEPTH_MAX: f32 = 50.0;

/// A cut's finishing (S9-T04): each part 0 (off) to 1 unless it says otherwise. Glow
/// spreads the light of the effect layers (or the picture's brightest parts, with none, or
/// with `glow_from` "bright"); a gradient lays two colours over the picture, top to bottom;
/// film grain is new each frame; a vignette darkens the corners; the background is
/// softened (as out of focus); the cels take a light's colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finish {
    #[serde(default)]
    pub glow: f32,
    /// how far the glow spreads, canvas pixels
    #[serde(default = "glow_size", rename = "glowSize")]
    pub glow_size: f32,
    /// "effects" or "bright"
    #[serde(default, rename = "glowFrom", skip_serializing_if = "String::is_empty")]
    pub glow_from: String,
    /// `#rrggbb` at the top and the bottom; how strongly; how it's laid ("normal",
    /// "multiply", "screen", "overlay", "soft-light")
    #[serde(
        default,
        rename = "gradientTop",
        skip_serializing_if = "String::is_empty"
    )]
    pub gradient_top: String,
    #[serde(
        default,
        rename = "gradientBottom",
        skip_serializing_if = "String::is_empty"
    )]
    pub gradient_bottom: String,
    #[serde(default, rename = "gradientAmount")]
    pub gradient: f32,
    #[serde(
        default,
        rename = "gradientMode",
        skip_serializing_if = "String::is_empty"
    )]
    pub gradient_mode: String,
    #[serde(default)]
    pub grain: f32,
    /// the grain's size, canvas pixels (1–8)
    #[serde(default = "grain_size", rename = "grainSize")]
    pub grain_size: f32,
    #[serde(default)]
    pub vignette: f32,
    /// how soft the background is, canvas pixels of blur (0–64)
    #[serde(default, rename = "backgroundBlur")]
    pub background_blur: f32,
    /// the light on the cels: its colour (`#rrggbb`) and how strongly
    #[serde(default, rename = "celLight", skip_serializing_if = "String::is_empty")]
    pub cel_light: String,
    #[serde(default, rename = "celLightAmount")]
    pub cel_light_amount: f32,
    /// the cut's grade (S15-T12), over every frame: the hue turned (degrees, −180–180),
    /// saturation, brightness, contrast, warm (−1 cool – 1 warm) and tint (−1 green –
    /// 1 magenta), each 0 as drawn
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub hue: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub saturation: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub brightness: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub contrast: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub warmth: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub tint: f32,
    /// a gradient map (S15-T12): dark parts to one colour, light ones to another
    /// (`#rrggbb`), mixed in this strongly (0–1)
    #[serde(default, rename = "mapDark", skip_serializing_if = "String::is_empty")]
    pub map_dark: String,
    #[serde(default, rename = "mapLight", skip_serializing_if = "String::is_empty")]
    pub map_light: String,
    #[serde(default, rename = "mapAmount", skip_serializing_if = "is_zero_f32")]
    pub map_amount: f32,
}

fn glow_size() -> f32 {
    24.0
}

fn grain_size() -> f32 {
    1.5
}

impl Default for Finish {
    fn default() -> Self {
        Finish {
            glow: 0.0,
            glow_size: glow_size(),
            glow_from: String::new(),
            gradient_top: String::new(),
            gradient_bottom: String::new(),
            gradient: 0.0,
            gradient_mode: String::new(),
            grain: 0.0,
            grain_size: grain_size(),
            vignette: 0.0,
            background_blur: 0.0,
            cel_light: String::new(),
            cel_light_amount: 0.0,
            hue: 0.0,
            saturation: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            warmth: 0.0,
            tint: 0.0,
            map_dark: String::new(),
            map_light: String::new(),
            map_amount: 0.0,
        }
    }
}

impl Finish {
    /// Its numbers brought into range (and ones that aren't numbers taken as off).
    pub fn fixed(mut self) -> Finish {
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let within = |v: f32, lo: f32, hi: f32, or: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { or }
        };
        self.glow = unit(self.glow);
        self.glow_size = within(self.glow_size, 1.0, 256.0, glow_size());
        self.gradient = unit(self.gradient);
        self.grain = unit(self.grain);
        self.grain_size = within(self.grain_size, 1.0, 8.0, grain_size());
        self.vignette = unit(self.vignette);
        self.background_blur = within(self.background_blur, 0.0, 64.0, 0.0);
        self.cel_light_amount = unit(self.cel_light_amount);
        self.hue = within(self.hue, -180.0, 180.0, 0.0);
        for v in [
            &mut self.saturation,
            &mut self.brightness,
            &mut self.contrast,
            &mut self.warmth,
            &mut self.tint,
        ] {
            *v = within(*v, -1.0, 1.0, 0.0);
        }
        self.map_amount = unit(self.map_amount);
        for c in [
            &mut self.gradient_top,
            &mut self.gradient_bottom,
            &mut self.cel_light,
            &mut self.map_dark,
            &mut self.map_light,
        ] {
            if !is_hex_colour(c) {
                c.clear();
            }
        }
        if !["", "effects", "bright"].contains(&self.glow_from.as_str()) {
            self.glow_from.clear();
        }
        if !["", "normal", "multiply", "screen", "overlay", "soft-light"]
            .contains(&self.gradient_mode.as_str())
        {
            self.gradient_mode.clear();
        }
        self
    }

    /// Whether it changes nothing.
    pub fn is_off(&self) -> bool {
        self.glow <= 0.0
            && (self.gradient <= 0.0
                || self.gradient_top.is_empty() && self.gradient_bottom.is_empty())
            && self.grain <= 0.0
            && self.vignette <= 0.0
            && self.background_blur <= 0.0
            && (self.cel_light_amount <= 0.0 || self.cel_light.is_empty())
            && !self.graded()
    }

    /// Whether it changes the colours of the picture (S15-T12: the grade or a gradient map).
    pub fn graded(&self) -> bool {
        self.hue != 0.0
            || self.saturation != 0.0
            || self.brightness != 0.0
            || self.contrast != 0.0
            || self.warmth != 0.0
            || self.tint != 0.0
            || (self.map_amount > 0.0 && !(self.map_dark.is_empty() && self.map_light.is_empty()))
    }
}

/// How far along a cut is, on the shot board (S23-T20), in order.
pub const SHOT_STATUSES: [&str; 6] = ["storyboard", "rough", "clean-up", "colour", "comp", "done"];

/// The transitions newer than "flash" and "dissolve" (S23-T13), kept in
/// [`Cut::transition_style`].
pub const TRANSITION_STYLES: [&str; 4] = ["fade-black", "fade-white", "wipe", "iris"];
/// The longest a transition may be (frames).
pub const TRANSITION_FRAMES_MAX: u32 = 240;

impl Cut {
    /// Its transition as the app knows it: the style if it has one, else the plain kind.
    pub fn transition_kind(&self) -> Option<&str> {
        self.transition_style
            .as_deref()
            .or(self.transition.as_deref())
    }

    /// Sets its transition (`kind` "flash", "dissolve" or one of [`TRANSITION_STYLES`]),
    /// written so older apps read a dissolve for the newer ones.
    pub fn set_transition(&mut self, kind: Option<&str>, frames: Option<u32>) {
        match kind {
            Some(k) if TRANSITION_STYLES.contains(&k) => {
                self.transition = Some("dissolve".into());
                self.transition_style = Some(k.into());
            }
            Some(k) => {
                self.transition = Some(k.into());
                self.transition_style = None;
            }
            None => {
                self.transition = None;
                self.transition_style = None;
            }
        }
        self.transition_frames = kind.and(frames);
    }
}

/// The camera moves a storyboard panel can show.
pub const CAMERA_MOVES: [&str; 6] = [
    "pan-left",
    "pan-right",
    "pan-up",
    "pan-down",
    "zoom-in",
    "zoom-out",
];

/// A rectangle of the canvas, in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One drawing held for some frames (2 = "on twos").
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Exposure {
    /// the drawing shown; none = an empty cel
    pub drawing: Option<String>,
    pub length: u32,
}

impl Cut {
    /// Frames long: its longest track, static layers' aside (at least one frame).
    pub fn length(&self, statics: &[u32]) -> u32 {
        self.tracks
            .iter()
            .filter(|(l, _)| !statics.contains(l))
            .map(|(_, t)| t.iter().map(|e| e.length).sum::<u32>())
            .max()
            .unwrap_or(0)
            .max(1)
    }
}

impl Timeline {
    /// The scenes as plain frames: one per frame, with runs of identical frames
    /// joined into holds.
    /// A static layer shows its first drawing on every frame of a cut.
    pub fn flatten(scenes: &[Scene], statics: &[u32]) -> Vec<Frame> {
        let mut frames: Vec<Frame> = Vec::new();
        for cut in scenes.iter().flat_map(|s| &s.cuts) {
            for f in 0..cut.length(statics) {
                let mut cels = BTreeMap::new();
                for (&layer, track) in &cut.tracks {
                    if statics.contains(&layer) {
                        if let Some(d) = track.iter().find_map(|e| e.drawing.as_ref()) {
                            cels.insert(layer, d.clone());
                        }
                        continue;
                    }
                    let mut at = 0;
                    for e in track {
                        if f < at + e.length {
                            if let Some(d) = &e.drawing {
                                cels.insert(layer, d.clone());
                            }
                            break;
                        }
                        at += e.length;
                    }
                }
                match frames.last_mut() {
                    Some(last) if last.cels == cels => last.hold += 1,
                    _ => frames.push(Frame { cels, hold: 1 }),
                }
            }
        }
        frames
    }
}

/// A tile of a drawing: its column and row, and the hash it is stored under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileRef {
    pub x: u32,
    pub y: u32,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Drawing {
    pub tiles: Vec<TileRef>,
    /// the layer mask's tiles, when the layer has a mask (grey, 255 = shown)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Vec<TileRef>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    /// what wrote it, e.g. "Krayumi 0.1.0"
    pub app: String,
    /// RFC 3339 times, given by the app
    pub created: String,
    pub modified: String,
    pub canvas: Canvas,
    /// bottom → top
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub active_layer: u32,
    pub timeline: Timeline,
    pub drawings: BTreeMap<String, Drawing>,
    /// masks of layers that have no drawings of their own (adjustment layers in an
    /// animation), by layer id; a drawing's own `mask` is its layer's otherwise
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layer_masks: BTreeMap<u32, Vec<TileRef>>,
    /// the app's own settings (current brush, colour, view…), kept as given
    #[serde(default)]
    pub extra: serde_json::Value,
    /// when each timelapse picture was taken (ms since 1970), in order: `timelapse/<n>.jpg`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timelapse: Vec<u64>,
    /// font files imported for text layers: `fonts/<file>`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<FontFile>,
    /// reference pictures the user imported to draw from, in order: `references/<file>`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<RefFile>,
    /// 3D models painted on (their texture is the canvas): `models/<file>`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelFile>,
}

/// A 3D model kept in the project (the app keeps OBJ, read from OBJ, glTF, GLB or USDZ). Its texture coordinates
/// map onto the canvas; the app's view of it is in `extra`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelFile {
    /// the model's name as imported (shown to the user)
    pub name: String,
    /// the file in the archive: `models/<file>`
    pub file: String,
}

/// A reference picture kept in the project (never part of the drawing or its exports).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefFile {
    /// the picture's name as imported (shown to the user)
    pub name: String,
    /// the file in the archive: `references/<file>`
    pub file: String,
}

/// A font file kept in the project, and the family name text layers know it by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontFile {
    pub family: String,
    /// the file in the archive: `fonts/<file>`
    pub file: String,
}

/// The most timelapse pictures a project keeps, and the most bytes each may have.
pub const TIMELAPSE_MAX: usize = 4000;
pub const TIMELAPSE_FRAME_MAX: usize = 8 << 20;

/// A project in memory: the manifest, the tiles it uses, the stroke log and thumbnail.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub manifest: Manifest,
    /// hash → tile bytes
    pub tiles: HashMap<String, Vec<u8>>,
    /// the stroke log, as JSON (kept as given)
    pub strokes: Vec<u8>,
    /// PNG
    pub thumbnail: Option<Vec<u8>>,
    /// sound files: name (`<hash>.<ext>`) → bytes
    pub audio: HashMap<String, Vec<u8>>,
    /// the timelapse pictures (JPEG), in order; `manifest.timelapse` says when each was taken
    pub timelapse: Vec<Vec<u8>>,
    /// font files: name (`<hash>.<ext>`) → bytes
    pub fonts: HashMap<String, Vec<u8>>,
    /// reference pictures: name (`<hash>.<ext>`) → bytes
    pub references: HashMap<String, Vec<u8>>,
    /// 3D models: name (`<hash>.<ext>`) → bytes
    pub models: HashMap<String, Vec<u8>>,
    /// line layers' strokes: drawing name (`D<n>`, a key of `manifest.drawings`) → the
    /// app's data for it (its own versioned binary, kept as given)
    pub lines: HashMap<String, Vec<u8>>,
    /// line data a file written from another ([`Opened::write_from`]) leaves out although
    /// the other has it: drawings whose pixels changed under their strokes (by drawing
    /// name)
    pub lines_left_out: std::collections::BTreeSet<String>,
    /// the other branches the file keeps (`branches/<id>/…`; their tiles and assets are in
    /// the maps above, or in the file it's written from), and the app's index of them
    pub branches: Vec<Branch>,
    pub branch_index: Option<Vec<u8>>,
}

/// Font files may be this big (each).
pub const FONT_MAX: usize = 64 << 20;

/// Reference pictures may be this big (each), and a project may keep this many.
pub const REFERENCE_MAX: usize = 64 << 20;
pub const REFERENCES_MAX: usize = 200;

/// 3D models may be this big (each), and a project may keep this many.
pub const MODEL_MAX: usize = 256 << 20;
pub const MODELS_MAX: usize = 8;

/// A tile's byte count is one a tile can have: RGBA8, RGBA16 or a mask's grey.
fn tile_size_ok(n: usize) -> bool {
    n == RGBA_TILE || n == RGBA16_TILE || n == MASK_TILE
}

/// Straight RGBA8 → RGBA16 (little-endian bytes): each byte v as v·257.
pub fn rgba8_to_16(px: &[u8]) -> Vec<u8> {
    px.iter()
        .flat_map(|&v| (v as u16 * 257).to_le_bytes())
        .collect()
}

/// RGBA16 (little-endian bytes) → RGBA8, rounded.
pub fn rgba16_to_8(px: &[u8]) -> Vec<u8> {
    px.as_chunks::<2>()
        .0
        .iter()
        .map(|b| ((u16::from_le_bytes(*b) as u32 * 255 + 32767) / 65535) as u8)
        .collect()
}

/// A drawing's line data may be this big.
pub const LINES_MAX: usize = 256 << 20;

/// A drawing name line data may be kept under: `D<digits>`, no folders.
fn lines_name_ok(name: &str) -> bool {
    name.strip_prefix('D')
        .is_some_and(|n| (1..=10).contains(&n.len()) && n.chars().all(|c| c.is_ascii_digit()))
}

/// Sound files may be this big (each).
pub const AUDIO_MAX: usize = 512 << 20;

/// A safe sound or font file name: `<hex hash>.<ext>`, no folders.
fn audio_name_ok(name: &str) -> bool {
    let Some((h, ext)) = name.split_once('.') else {
        return false;
    };
    !h.is_empty()
        && h.chars().all(|c| c.is_ascii_hexdigit())
        && (1..=5).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..32].to_string()
}

impl Project {
    /// A new, empty project.
    pub fn new(app: &str, now: &str, width: u32, height: u32, fps: u32) -> Self {
        Project {
            manifest: Manifest {
                format: FORMAT.into(),
                version: 1,
                app: app.into(),
                created: now.into(),
                modified: now.into(),
                canvas: Canvas {
                    width,
                    height,
                    space: Space::Srgb,
                    depth: 8,
                    dpi: None,
                },
                layers: Vec::new(),
                groups: Vec::new(),
                active_layer: 0,
                timeline: Timeline {
                    fps,
                    frames: vec![Frame::default()],
                    scenes: Vec::new(),
                    static_layers: Vec::new(),
                    mouth_charts: Vec::new(),
                    library: Vec::new(),
                    rigs: Vec::new(),
                    cycles: Vec::new(),
                    drawing_kinds: BTreeMap::new(),
                    layer_stages: BTreeMap::new(),
                    layer_tones: BTreeMap::new(),
                    palettes: Vec::new(),
                    colorize: BTreeMap::new(),
                    motion: BTreeMap::new(),
                    layer_depths: BTreeMap::new(),
                    layer_roles: BTreeMap::new(),
                },
                drawings: BTreeMap::new(),
                layer_masks: BTreeMap::new(),
                extra: serde_json::Value::Null,
                timelapse: Vec::new(),
                fonts: Vec::new(),
                references: Vec::new(),
                models: Vec::new(),
            },
            tiles: HashMap::new(),
            strokes: b"[]".to_vec(),
            thumbnail: None,
            audio: HashMap::new(),
            timelapse: Vec::new(),
            fonts: HashMap::new(),
            references: HashMap::new(),
            models: HashMap::new(),
            lines: HashMap::new(),
            lines_left_out: Default::default(),
            branches: Vec::new(),
            branch_index: None,
        }
    }

    /// Keep a sound file (stored once, by its content); returns its name in the archive.
    pub fn put_audio(&mut self, bytes: &[u8], ext: &str) -> Result<String> {
        let ext: String = ext
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(5)
            .collect::<String>()
            .to_ascii_lowercase();
        let name = format!(
            "{}.{}",
            hash(bytes),
            if ext.is_empty() { "bin" } else { &ext }
        );
        if bytes.len() > AUDIO_MAX {
            return Err(Error::Invalid(format!("sound file {name} is too big")));
        }
        self.audio
            .entry(name.clone())
            .or_insert_with(|| bytes.to_vec());
        Ok(name)
    }

    /// Keep a font file for text layers (stored once, by its content) under the family
    /// name they use for it.
    pub fn put_font(&mut self, family: &str, bytes: &[u8], ext: &str) -> Result<()> {
        let ext: String = ext
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(5)
            .collect::<String>()
            .to_ascii_lowercase();
        let file = format!(
            "{}.{}",
            hash(bytes),
            if ext.is_empty() { "ttf" } else { &ext }
        );
        if bytes.len() > FONT_MAX {
            return Err(Error::Invalid(format!("font file {file} is too big")));
        }
        let family: String = family.trim().chars().take(100).collect();
        if family.is_empty() {
            return Err(Error::Invalid("a font with no name".into()));
        }
        self.fonts
            .entry(file.clone())
            .or_insert_with(|| bytes.to_vec());
        if !self.manifest.fonts.iter().any(|f| f.family == family) {
            self.manifest.fonts.push(FontFile { family, file });
        }
        Ok(())
    }

    /// Keep a 3D model (stored once, by its content) after the others, under the name it
    /// was imported with. The same model twice is kept once.
    pub fn put_model(&mut self, name: &str, bytes: &[u8], ext: &str) -> Result<()> {
        let ext: String = ext
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(5)
            .collect::<String>()
            .to_ascii_lowercase();
        let file = format!(
            "{}.{}",
            hash(bytes),
            if ext.is_empty() { "obj" } else { &ext }
        );
        if bytes.len() > MODEL_MAX {
            return Err(Error::Invalid(format!("3D model {file} is too big")));
        }
        if self.manifest.models.iter().any(|r| r.file == file) {
            return Ok(());
        }
        if self.manifest.models.len() >= MODELS_MAX {
            return Err(Error::Invalid("too many 3D models".into()));
        }
        let name: String = name.trim().chars().take(200).collect();
        self.models
            .entry(file.clone())
            .or_insert_with(|| bytes.to_vec());
        self.manifest.models.push(ModelFile {
            name: if name.is_empty() {
                "Model".into()
            } else {
                name
            },
            file,
        });
        Ok(())
    }

    /// Keep a reference picture (stored once, by its content) after the others, under the
    /// name it was imported with. The same picture twice is kept once.
    pub fn put_reference(&mut self, name: &str, bytes: &[u8], ext: &str) -> Result<()> {
        let ext: String = ext
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(5)
            .collect::<String>()
            .to_ascii_lowercase();
        let file = format!(
            "{}.{}",
            hash(bytes),
            if ext.is_empty() { "img" } else { &ext }
        );
        if bytes.len() > REFERENCE_MAX {
            return Err(Error::Invalid(format!(
                "reference picture {file} is too big"
            )));
        }
        if self.manifest.references.iter().any(|r| r.file == file) {
            return Ok(());
        }
        if self.manifest.references.len() >= REFERENCES_MAX {
            return Err(Error::Invalid("too many reference pictures".into()));
        }
        let name: String = name.trim().chars().take(200).collect();
        self.references
            .entry(file.clone())
            .or_insert_with(|| bytes.to_vec());
        self.manifest.references.push(RefFile {
            name: if name.is_empty() {
                "Reference".into()
            } else {
                name
            },
            file,
        });
        Ok(())
    }

    fn cut(&mut self, px: &[u8], channels: usize, skip: impl Fn(&[u8]) -> bool) -> Vec<TileRef> {
        let Canvas { width, height, .. } = self.manifest.canvas;
        let (w, h) = (width as usize, height as usize);
        let t = TILE as usize;
        let mut out = Vec::new();
        let mut tile = vec![0u8; t * t * channels];
        for ty in 0..h.div_ceil(t) {
            for tx in 0..w.div_ceil(t) {
                tile.fill(if channels == 1 { 255 } else { 0 });
                for row in 0..t {
                    let y = ty * t + row;
                    if y >= h {
                        break;
                    }
                    let x0 = tx * t;
                    let n = t.min(w - x0);
                    let src = (y * w + x0) * channels;
                    let dst = row * t * channels;
                    tile[dst..dst + n * channels].copy_from_slice(&px[src..src + n * channels]);
                }
                if skip(&tile) {
                    continue;
                }
                let key = hash(&tile);
                self.tiles
                    .entry(key.clone())
                    .or_insert_with(|| tile.clone());
                out.push(TileRef {
                    x: tx as u32,
                    y: ty as u32,
                    hash: key,
                });
            }
        }
        out
    }

    /// Store a drawing from whole-canvas pixels: straight-alpha RGBA8, and an optional
    /// grey mask (one byte per pixel, 255 = shown).
    pub fn put_drawing(&mut self, id: &str, rgba: &[u8], mask: Option<&[u8]>) -> Result<()> {
        let Canvas { width, height, .. } = self.manifest.canvas;
        let n = (width * height) as usize;
        if rgba.len() != n * 4 {
            return Err(Error::Invalid(format!("drawing {id}: wrong pixel count")));
        }
        if mask.is_some_and(|m| m.len() != n) {
            return Err(Error::Invalid(format!("drawing {id}: wrong mask size")));
        }
        let tiles = self.cut(rgba, 4, |t| t.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
        let mask = mask.map(|m| self.cut(m, 1, |t| t.iter().all(|&v| v == 255)));
        self.manifest
            .drawings
            .insert(id.into(), Drawing { tiles, mask });
        Ok(())
    }

    /// Store a drawing from whole-canvas 16-bit pixels: straight-alpha RGBA16 as
    /// little-endian bytes (8 a pixel), and an optional grey mask. For a 16-bit project
    /// ([`Canvas::depth`]).
    pub fn put_drawing16(&mut self, id: &str, rgba16: &[u8], mask: Option<&[u8]>) -> Result<()> {
        let Canvas { width, height, .. } = self.manifest.canvas;
        let n = (width * height) as usize;
        if rgba16.len() != n * 8 {
            return Err(Error::Invalid(format!("drawing {id}: wrong pixel count")));
        }
        if mask.is_some_and(|m| m.len() != n) {
            return Err(Error::Invalid(format!("drawing {id}: wrong mask size")));
        }
        let tiles = self.cut(rgba16, 8, |t| {
            t.as_chunks::<8>().0.iter().all(|p| p[6] == 0 && p[7] == 0)
        });
        let mask = mask.map(|m| self.cut(m, 1, |t| t.iter().all(|&v| v == 255)));
        self.manifest
            .drawings
            .insert(id.into(), Drawing { tiles, mask });
        Ok(())
    }

    /// A drawing's colour tiles as whole-canvas pixels, 8 or 16 bits a channel (`deep`),
    /// whichever depth each tile is (one at the other depth is widened or rounded).
    fn paste_rgba(&self, refs: &[TileRef], deep: bool) -> Result<Vec<u8>> {
        let Canvas { width, height, .. } = self.manifest.canvas;
        let (w, h) = (width as usize, height as usize);
        let t = TILE as usize;
        let bpp = if deep { 8 } else { 4 };
        let mut px = vec![0u8; w * h * bpp];
        for r in refs {
            let (x0, y0) = (r.x as usize * t, r.y as usize * t);
            if x0 >= w || y0 >= h {
                continue;
            }
            let raw = self
                .tiles
                .get(&r.hash)
                .ok_or_else(|| Error::Invalid(format!("missing tile {}", r.hash)))?;
            let tile = match (raw.len(), deep) {
                (RGBA_TILE, false) | (RGBA16_TILE, true) => std::borrow::Cow::Borrowed(&raw[..]),
                (RGBA_TILE, true) => std::borrow::Cow::Owned(rgba8_to_16(raw)),
                (RGBA16_TILE, false) => std::borrow::Cow::Owned(rgba16_to_8(raw)),
                _ => {
                    return Err(Error::Invalid(format!(
                        "tile {} has the wrong size",
                        r.hash
                    )));
                }
            };
            let n = t.min(w - x0);
            for row in 0..t.min(h - y0) {
                let dst = ((y0 + row) * w + x0) * bpp;
                let src = row * t * bpp;
                px[dst..dst + n * bpp].copy_from_slice(&tile[src..src + n * bpp]);
            }
        }
        Ok(px)
    }

    /// A drawing as whole-canvas 16-bit pixels (RGBA16, little-endian bytes; an 8-bit
    /// drawing's widened) and its mask.
    pub fn drawing16(&self, id: &str) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
        let d = self
            .manifest
            .drawings
            .get(id)
            .ok_or_else(|| Error::Invalid(format!("no drawing {id}")))?;
        let rgba = self.paste_rgba(&d.tiles, true)?;
        let mask = d.mask.as_ref().map(|m| self.paste(m, 1, 255)).transpose()?;
        Ok((rgba, mask))
    }

    /// Cut a layer mask (one grey byte a canvas pixel) into tiles, kept in the project;
    /// returns them for a [`Drawing`]'s `mask`.
    pub fn put_mask(&mut self, mask: &[u8]) -> Result<Vec<TileRef>> {
        let Canvas { width, height, .. } = self.manifest.canvas;
        if mask.len() != (width * height) as usize {
            return Err(Error::Invalid("wrong mask size".into()));
        }
        Ok(self.cut(mask, 1, |t| t.iter().all(|&v| v == 255)))
    }

    fn paste(&self, refs: &[TileRef], channels: usize, fill: u8) -> Result<Vec<u8>> {
        let Canvas { width, height, .. } = self.manifest.canvas;
        let (w, h) = (width as usize, height as usize);
        let t = TILE as usize;
        let mut px = vec![fill; w * h * channels];
        for r in refs {
            let (x0, y0) = (r.x as usize * t, r.y as usize * t);
            // (paint spilled past the canvas edge, kept by older versions: not part of the
            // picture, so left out rather than refusing the file)
            if x0 >= w || y0 >= h {
                continue;
            }
            let tile = self
                .tiles
                .get(&r.hash)
                .ok_or_else(|| Error::Invalid(format!("missing tile {}", r.hash)))?;
            if tile.len() != t * t * channels {
                return Err(Error::Invalid(format!(
                    "tile {} has the wrong size",
                    r.hash
                )));
            }
            let n = t.min(w - x0);
            for row in 0..t.min(h - y0) {
                let dst = ((y0 + row) * w + x0) * channels;
                let src = row * t * channels;
                px[dst..dst + n * channels].copy_from_slice(&tile[src..src + n * channels]);
            }
        }
        Ok(px)
    }

    /// A layer's mask kept with the layer ([`Manifest::layer_masks`]), as one grey byte a
    /// canvas pixel.
    pub fn layer_mask(&self, layer: u32) -> Result<Option<Vec<u8>>> {
        self.manifest
            .layer_masks
            .get(&layer)
            .map(|m| self.paste(m, 1, 255))
            .transpose()
    }

    /// A drawing as whole-canvas pixels: RGBA8 (transparent where empty; a 16-bit
    /// drawing's rounded) and its mask.
    pub fn drawing(&self, id: &str) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
        let d = self
            .manifest
            .drawings
            .get(id)
            .ok_or_else(|| Error::Invalid(format!("no drawing {id}")))?;
        let rgba = self.paste_rgba(&d.tiles, false)?;
        let mask = d.mask.as_ref().map(|m| self.paste(m, 1, 255)).transpose()?;
        Ok((rgba, mask))
    }

    /// Check what a file can't be trusted to get right.
    fn validate(&self) -> Result<()> {
        let m = &self.manifest;
        if m.format != FORMAT {
            return Err(Error::Invalid("not a Krayumi project".into()));
        }
        if m.version > VERSION {
            return Err(Error::TooNew(m.version));
        }
        let Canvas { width, height, .. } = m.canvas;
        if width == 0 || height == 0 || width > SIDE_MAX || height > SIDE_MAX {
            return Err(Error::Invalid(format!("canvas {width}×{height}")));
        }
        if m.timeline.frames.is_empty() || m.timeline.fps == 0 || m.timeline.fps > 120 {
            return Err(Error::Invalid("timeline".into()));
        }
        for s in &m.timeline.scenes {
            for a in &s.audio {
                if !audio_name_ok(&a.file) || !self.audio.contains_key(&a.file) {
                    return Err(Error::Invalid(format!(
                        "a scene names sound file {}",
                        a.file
                    )));
                }
                if !a.gain.is_finite() || a.gain < 0.0 || a.gain > 16.0 {
                    return Err(Error::Invalid("a sound's loudness".into()));
                }
            }
        }
        for f in &m.fonts {
            if !audio_name_ok(&f.file)
                || !self.fonts.contains_key(&f.file)
                || f.family.trim().is_empty()
                || f.family.chars().count() > 100
            {
                return Err(Error::Invalid(format!("font {}", f.file)));
            }
        }
        if m.references.len() > REFERENCES_MAX {
            return Err(Error::Invalid("too many reference pictures".into()));
        }
        for r in &m.references {
            if !audio_name_ok(&r.file)
                || !self.references.contains_key(&r.file)
                || r.name.chars().count() > 200
            {
                return Err(Error::Invalid(format!("reference picture {}", r.file)));
            }
        }
        if m.models.len() > MODELS_MAX {
            return Err(Error::Invalid("too many 3D models".into()));
        }
        for r in &m.models {
            if !audio_name_ok(&r.file)
                || !self.models.contains_key(&r.file)
                || r.name.chars().count() > 200
            {
                return Err(Error::Invalid(format!("3D model {}", r.file)));
            }
        }
        for (name, data) in &self.lines {
            if !lines_name_ok(name) || !m.drawings.contains_key(name) || data.len() > LINES_MAX {
                return Err(Error::Invalid(format!("line data {name}")));
            }
        }
        if m.timelapse.len() != self.timelapse.len()
            || self.timelapse.len() > TIMELAPSE_MAX
            || self.timelapse.iter().any(|j| j.len() > TIMELAPSE_FRAME_MAX)
        {
            return Err(Error::Invalid("the timelapse".into()));
        }
        for layer in &m.timeline.static_layers {
            if !m.layers.iter().any(|l| l.id == *layer) {
                return Err(Error::Invalid(format!("static layer {layer} isn't there")));
            }
        }
        for (layer, stage) in &m.timeline.layer_stages {
            if !layer
                .parse::<u32>()
                .is_ok_and(|id| m.layers.iter().any(|l| l.id == id))
                || !STAGES.contains(&stage.as_str())
            {
                return Err(Error::Invalid(format!("layer stage {layer}: {stage}")));
            }
        }
        for (layer, hex) in &m.timeline.layer_tones {
            if !layer
                .parse::<u32>()
                .is_ok_and(|id| m.layers.iter().any(|l| l.id == id))
                || !is_hex_colour(hex)
            {
                return Err(Error::Invalid(format!("layer tone {layer}: {hex}")));
            }
        }
        for (layer, keys) in &m.timeline.motion {
            let there = layer
                .parse::<u32>()
                .is_ok_and(|id| m.layers.iter().any(|l| l.id == id));
            let ok = keys.len() <= MOTION_KEYS_MAX
                && keys.windows(2).all(|w| w[0].frame < w[1].frame)
                && keys.iter().all(|k| {
                    ease_ok(&k.ease)
                        && k.shape_ok()
                        && (0.0..=1.0).contains(&k.opacity)
                        && (0.01..=100.0).contains(&k.scale)
                        && [k.x, k.y, k.angle].iter().all(|v| v.is_finite())
                });
            if !there || !ok {
                return Err(Error::Invalid(format!("keyframes of layer {layer}")));
            }
        }
        for (hints, c) in &m.timeline.colorize {
            let there = |id: u32| m.layers.iter().any(|l| l.id == id);
            if !hints.parse::<u32>().is_ok_and(there)
                || !there(c.lines)
                || !there(c.flats)
                || !(0.0..=COLORIZE_GAP_MAX).contains(&c.gap)
            {
                return Err(Error::Invalid(format!("colorize mask {hints}")));
            }
        }
        if m.timeline.palettes.len() > PALETTES_MAX
            || m.timeline.palettes.iter().any(|p| !p.is_valid())
        {
            return Err(Error::Invalid("the palettes".into()));
        }
        for (d, kind) in &m.timeline.drawing_kinds {
            if !m.drawings.contains_key(d) || !DRAWING_KINDS.contains(&kind.as_str()) {
                return Err(Error::Invalid(format!("drawing mark {d}: {kind}")));
            }
        }
        for rig in &m.timeline.rigs {
            let n = rig.bones.len();
            let bad = !m.layers.iter().any(|l| l.id == rig.layer)
                || !m.drawings.contains_key(&rig.rest)
                || n > RIG_BONES_MAX
                || rig.keys.len() > RIG_KEYS_MAX
                || !(1..=3).contains(&rig.step)
                || rig.bones.iter().enumerate().any(|(i, b)| {
                    b.parent.is_some_and(|p| p as usize >= i)
                        || b.spring.is_some_and(|v| {
                            v.iter().any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
                        })
                })
                || rig
                    .keys
                    .iter()
                    .any(|k| k.turns.len() > n || !ease_ok(&k.ease))
                || rig
                    .pins
                    .iter()
                    .any(|(l, b)| *b as usize >= n || !m.layers.iter().any(|x| x.id == *l))
                || rig.paint.len() > RIG_PAINT_MAX
                || rig
                    .paint
                    .iter()
                    .any(|d| d[0] < 0.0 || d[0] as usize >= n || !(d[3] > 0.0 && d[3] < 10_000.0))
                || rig.root.len() > RIG_KEYS_MAX
                || rig
                    .root
                    .iter()
                    .any(|k| k.iter().any(|x| !x.is_finite()) || k[0] < 0.0)
                || rig.bones.iter().any(|b| b.name.chars().count() > 100)
                || rig.deformers.len() > DEFORMERS_MAX
                || rig.deformers.iter().any(|d| {
                    let fin = |p: &[f32; 2]| p.iter().all(|x| x.is_finite());
                    let want = if d.kind == "squash" { 1 } else { d.rest.len() };
                    !DEFORMER_KINDS.contains(&d.kind.as_str())
                        || d.rest.is_empty()
                        || d.rest.len() > DEFORM_POINTS_MAX
                        || !d.rest.iter().all(fin)
                        || (d.kind == "mesh"
                            && (d.cols < 2
                                || !d.rest.len().is_multiple_of(d.cols as usize)
                                || d.rest.len() / (d.cols as usize) < 2))
                        || !(d.reach.is_finite() && (0.0..10_000.0).contains(&d.reach))
                        || d.keys.len() > RIG_KEYS_MAX
                        || d.keys.iter().any(|k| {
                            k.pts.len() != want
                                || !k.pts.iter().all(fin)
                                || !EASES.contains(&k.ease.as_str())
                        })
                })
                || rig.stretch.len() > RIG_KEYS_MAX
                || rig.stretch.iter().any(|k| {
                    k.lengths.len() > n
                        || !k.lengths.iter().all(|v| (0.01..=100.0).contains(v))
                        || !EASES.contains(&k.ease.as_str())
                })
                || rig.live.len() > RIG_SLIDERS_MAX
                || rig.live.iter().any(|w| {
                    w.slider as usize >= rig.sliders.len()
                        || w.input.len() > 40
                        || !(0.0..=100.0).contains(&w.amount)
                })
                || rig.plants.len() > PLANTS_MAX
                || rig.plants.iter().any(|p| {
                    p.bone as usize >= n || p.from > p.to || !p.at.iter().all(|v| v.is_finite())
                })
                || rig.wind.is_some_and(|w| {
                    !w.angle.is_finite()
                        || !(0.0..=1.0).contains(&w.strength)
                        || !(0.0..=1.0).contains(&w.gust)
                })
                || rig.sliders.iter().any(|sl| {
                    sl.shapes.len() > SLIDER_SHAPES_MAX
                        || sl.shapes.iter().any(|h| {
                            !(0.0..=1.0).contains(&h.at)
                                || h.moves.len() > DEFORM_POINTS_MAX
                                || h.deformer as usize >= rig.deformers.len()
                                || h.moves.iter().flatten().any(|v| !v.is_finite())
                        })
                        || sl.driver.is_some_and(|d| {
                            d.bone as usize >= n || !d.from.is_finite() || !d.to.is_finite()
                        })
                })
                || rig.sliders.len() > RIG_SLIDERS_MAX
                || rig.sliders.iter().any(|sl| {
                    let ok = |a: &[f32; 2]| {
                        let lo = if sl.pad { -1.0 } else { 0.0 };
                        a.iter().all(|x| x.is_finite() && (lo..=1.0).contains(x))
                    };
                    sl.name.chars().count() > 200
                        || sl.poses.len() > SLIDER_POSES_MAX
                        || sl.keys.len() > RIG_KEYS_MAX
                        || sl.poses.iter().any(|p| {
                            !ok(&p.at)
                                || p.turns.len() > n
                                || p.turns.iter().any(|t| !t.is_finite())
                        })
                        || sl
                            .keys
                            .iter()
                            .any(|k| !ok(&k.at) || !EASES.contains(&k.ease.as_str()))
                        || sl.swaps.len() > SLIDER_SWAPS_MAX
                        || sl.swaps.iter().any(|w| {
                            !ok(&w.at)
                                || !m.layers.iter().any(|l| l.id == w.layer)
                                || !m.drawings.contains_key(&w.drawing)
                        })
                });
            if bad {
                return Err(Error::Invalid(format!("the rig on layer {}", rig.layer)));
            }
        }
        if m.timeline.cycles.len() > CYCLES_MAX
            || m.timeline.cycles.iter().any(|c| {
                let n = c.bones.len();
                c.name.chars().count() > 200
                    || n > RIG_BONES_MAX
                    || c.frames.len() > CYCLE_FRAMES_MAX
                    || c.bones.iter().enumerate().any(|(i, b)| {
                        b.parent.is_some_and(|p| p as usize >= i)
                            || b.name.chars().count() > 100
                            || b.head.iter().chain(&b.tail).any(|x| !x.is_finite())
                    })
                    || c.frames.iter().any(|f| {
                        f.turns.len() > n || f.turns.iter().chain(&f.shift).any(|x| !x.is_finite())
                    })
            })
        {
            return Err(Error::Invalid("the saved animations".into()));
        }
        if m.timeline.library.len() > LIBRARY_SETS_MAX {
            return Err(Error::Invalid("the drawing library".into()));
        }
        for set in &m.timeline.library {
            if !m.layers.iter().any(|l| l.id == set.layer)
                || set.items.len() > LIBRARY_ITEMS_MAX
                || set.name.chars().count() > 200
            {
                return Err(Error::Invalid(format!("library set {}", set.name)));
            }
            for it in &set.items {
                if !m.drawings.contains_key(&it.drawing) || it.label.chars().count() > 200 {
                    return Err(Error::Invalid(format!(
                        "library set {} names drawing {}",
                        set.name, it.drawing
                    )));
                }
            }
        }
        for chart in &m.timeline.mouth_charts {
            if !m.layers.iter().any(|l| l.id == chart.layer) {
                return Err(Error::Invalid(format!(
                    "a mouth chart names layer {}",
                    chart.layer
                )));
            }
            for (shape, d) in &chart.shapes {
                if shape.len() != 1 || !MOUTH_SHAPES.contains(shape.as_str()) {
                    return Err(Error::Invalid(format!("mouth shape {shape}")));
                }
                if !m.drawings.contains_key(d) {
                    return Err(Error::Invalid(format!("a mouth chart names drawing {d}")));
                }
            }
        }
        for cut in m.timeline.scenes.iter().flat_map(|s| &s.cuts) {
            if let Some(c) = cut.camera
                && !([c.x, c.y, c.width, c.height].iter().all(|v| v.is_finite())
                    && c.width > 0.0
                    && c.height > 0.0)
            {
                return Err(Error::Invalid("a cut's camera".into()));
            }
            if let Some(t) = &cut.transition
                && t != "flash"
                && t != "dissolve"
            {
                return Err(Error::Invalid(format!("a cut's transition: {t}")));
            }
            if let Some(t) = &cut.transition_style
                && !TRANSITION_STYLES.contains(&t.as_str())
            {
                return Err(Error::Invalid(format!("a cut's transition: {t}")));
            }
            if cut
                .transition_frames
                .is_some_and(|n| !(2..=TRANSITION_FRAMES_MAX).contains(&n))
            {
                return Err(Error::Invalid("a cut's transition length".into()));
            }
            for (layer, track) in &cut.tracks {
                if !m.layers.iter().any(|l| l.id == *layer) {
                    return Err(Error::Invalid(format!("a cut names layer {layer}")));
                }
                for e in track {
                    if e.length == 0 || e.length > 100_000 {
                        return Err(Error::Invalid("an exposure's length".into()));
                    }
                    if let Some(d) = &e.drawing
                        && !m.drawings.contains_key(d)
                    {
                        return Err(Error::Invalid(format!("a cut names drawing {d}")));
                    }
                }
            }
        }
        for f in &m.timeline.frames {
            for (layer, d) in &f.cels {
                if !m.layers.iter().any(|l| l.id == *layer) {
                    return Err(Error::Invalid(format!("a frame names layer {layer}")));
                }
                if !m.drawings.contains_key(d) {
                    return Err(Error::Invalid(format!("a frame names drawing {d}")));
                }
            }
        }
        for (layer, refs) in &m.layer_masks {
            if !m.layers.iter().any(|l| l.id == *layer) {
                return Err(Error::Invalid(format!("a mask names layer {layer}")));
            }
            for r in refs {
                if !self.tiles.contains_key(&r.hash) {
                    return Err(Error::Invalid(format!("missing tile {}", r.hash)));
                }
            }
        }
        for l in &m.layers {
            if let Some(sm) = &l.smart {
                if !sm.matrix.iter().all(|v| v.is_finite()) {
                    return Err(Error::Invalid(format!("layer {}'s smart matrix", l.id)));
                }
                for r in &sm.tiles {
                    if !self.tiles.contains_key(&r.hash) {
                        return Err(Error::Invalid(format!("missing tile {}", r.hash)));
                    }
                }
            }
        }
        for d in m.drawings.values() {
            let refs = d.tiles.iter().chain(d.mask.iter().flatten());
            for r in refs {
                if !self.tiles.contains_key(&r.hash) {
                    return Err(Error::Invalid(format!("missing tile {}", r.hash)));
                }
            }
        }
        Ok(())
    }

    /// Write the project as a zip.
    pub fn write<W: Write + Seek>(&self, w: W) -> Result<()> {
        // (branches: written as a file written from nothing, everything in memory)
        if !self.branches.is_empty() || self.branch_index.is_some() {
            return self.write_from::<W, std::io::Cursor<Vec<u8>>>(w, None);
        }
        use zip::write::SimpleFileOptions;
        let mut z = zip::ZipWriter::new(w);
        let deflate =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        // the manifest first, so a reader can check the format before anything else
        z.start_file("manifest.json", deflate)?;
        z.write_all(&serde_json::to_vec_pretty(&self.manifest.for_file())?)?;
        z.start_file("strokes.json", deflate)?;
        z.write_all(&self.strokes)?;
        if let Some(t) = &self.thumbnail {
            z.start_file("thumbnail.png", stored)?;
            z.write_all(t)?;
        }
        // only the tiles some drawing uses, in a stable order
        let mut used: Vec<&String> = self
            .manifest
            .drawings
            .values()
            .flat_map(|d| d.tiles.iter().chain(d.mask.iter().flatten()))
            .chain(self.manifest.layer_masks.values().flatten())
            .chain(
                self.manifest
                    .layers
                    .iter()
                    .filter_map(|l| l.smart.as_ref())
                    .flat_map(|s| &s.tiles),
            )
            .map(|r| &r.hash)
            .collect();
        used.sort();
        used.dedup();
        for h in used {
            let tile = self
                .tiles
                .get(h)
                .ok_or_else(|| Error::Invalid(format!("missing tile {h}")))?;
            z.start_file(format!("tiles/{h}"), deflate)?;
            z.write_all(tile)?;
        }
        // the sound files the scenes use (already compressed, mostly: stored)
        let mut sounds: Vec<&String> = self
            .manifest
            .timeline
            .scenes
            .iter()
            .flat_map(|s| s.audio.iter().map(|a| &a.file))
            .collect();
        sounds.sort();
        sounds.dedup();
        for name in sounds {
            let bytes = self
                .audio
                .get(name)
                .ok_or_else(|| Error::Invalid(format!("missing sound file {name}")))?;
            z.start_file(format!("audio/{name}"), stored)?;
            z.write_all(bytes)?;
        }
        // the font files text layers use (compressed already, mostly: stored)
        let mut fonts: Vec<&String> = self.manifest.fonts.iter().map(|f| &f.file).collect();
        fonts.sort();
        fonts.dedup();
        for name in fonts {
            let bytes = self
                .fonts
                .get(name)
                .ok_or_else(|| Error::Invalid(format!("missing font file {name}")))?;
            z.start_file(format!("fonts/{name}"), stored)?;
            z.write_all(bytes)?;
        }
        // reference pictures (compressed already: stored)
        let mut refs: Vec<&String> = self.manifest.references.iter().map(|r| &r.file).collect();
        refs.sort();
        refs.dedup();
        for name in refs {
            let bytes = self
                .references
                .get(name)
                .ok_or_else(|| Error::Invalid(format!("missing reference picture {name}")))?;
            z.start_file(format!("references/{name}"), stored)?;
            z.write_all(bytes)?;
        }
        // 3D models (text or binary meshes: compressed)
        let mut models: Vec<&String> = self.manifest.models.iter().map(|r| &r.file).collect();
        models.sort();
        models.dedup();
        for name in models {
            let bytes = self
                .models
                .get(name)
                .ok_or_else(|| Error::Invalid(format!("missing 3D model {name}")))?;
            z.start_file(format!("models/{name}"), deflate)?;
            z.write_all(bytes)?;
        }
        // line layers' strokes, for the drawings that are there
        let mut lines: Vec<(&String, &Vec<u8>)> = self
            .lines
            .iter()
            .filter(|(name, _)| lines_name_ok(name) && self.manifest.drawings.contains_key(*name))
            .collect();
        lines.sort();
        for (name, data) in lines {
            z.start_file(format!("lines/{name}"), deflate)?;
            z.write_all(data)?;
        }
        // the timelapse (JPEG: stored)
        for (i, jpeg) in self.timelapse.iter().enumerate() {
            z.start_file(format!("timelapse/{i:06}.jpg"), stored)?;
            z.write_all(jpeg)?;
        }
        z.finish()?;
        Ok(())
    }

    /// Read a project from a zip.
    pub fn read<R: Read + Seek>(r: R) -> Result<Self> {
        let mut z = zip::ZipArchive::new(r)?;
        let manifest: Manifest = {
            let f = z
                .by_name("manifest.json")
                .map_err(|_| Error::Invalid("not a Krayumi project (no manifest.json)".into()))?;
            serde_json::from_reader(f.take(64 << 20))?
        };
        if manifest.format == FORMAT && manifest.version > VERSION {
            return Err(Error::TooNew(manifest.version));
        }
        let mut read_all = |name: &str, limit: u64| -> Result<Option<Vec<u8>>> {
            match z.by_name(name) {
                Ok(f) => {
                    let mut v = Vec::new();
                    f.take(limit).read_to_end(&mut v)?;
                    Ok(Some(v))
                }
                Err(zip::result::ZipError::FileNotFound) => Ok(None),
                Err(e) => Err(e.into()),
            }
        };
        let strokes = read_all("strokes.json", 512 << 20)?.unwrap_or_else(|| b"[]".to_vec());
        let thumbnail = read_all("thumbnail.png", 16 << 20)?;
        let mut tiles = HashMap::new();
        let mut audio = HashMap::new();
        let mut fonts = HashMap::new();
        let mut references = HashMap::new();
        let mut models = HashMap::new();
        let mut lines = HashMap::new();
        let mut timelapse: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i)?;
            if let Some(n) = f
                .name()?
                .strip_prefix("timelapse/")
                .and_then(|n| n.strip_suffix(".jpg"))
                .and_then(|n| n.parse::<usize>().ok())
            {
                let mut v = Vec::new();
                (&mut f)
                    .take(TIMELAPSE_FRAME_MAX as u64 + 1)
                    .read_to_end(&mut v)?;
                if n < TIMELAPSE_MAX && v.len() <= TIMELAPSE_FRAME_MAX {
                    timelapse.insert(n, v);
                }
                continue;
            }
            if let Some(name) = f.name()?.strip_prefix("audio/").map(str::to_owned) {
                let mut v = Vec::new();
                (&mut f).take(AUDIO_MAX as u64 + 1).read_to_end(&mut v)?;
                if v.len() > AUDIO_MAX || !audio_name_ok(&name) {
                    return Err(Error::Invalid(format!("sound file {name}")));
                }
                audio.insert(name, v);
                continue;
            }
            if let Some(name) = f.name()?.strip_prefix("fonts/").map(str::to_owned) {
                let mut v = Vec::new();
                (&mut f).take(FONT_MAX as u64 + 1).read_to_end(&mut v)?;
                if v.len() > FONT_MAX || !audio_name_ok(&name) {
                    return Err(Error::Invalid(format!("font file {name}")));
                }
                fonts.insert(name, v);
                continue;
            }
            if let Some(name) = f.name()?.strip_prefix("references/").map(str::to_owned) {
                let mut v = Vec::new();
                (&mut f)
                    .take(REFERENCE_MAX as u64 + 1)
                    .read_to_end(&mut v)?;
                if v.len() > REFERENCE_MAX || !audio_name_ok(&name) {
                    return Err(Error::Invalid(format!("reference picture {name}")));
                }
                references.insert(name, v);
                continue;
            }
            if let Some(name) = f.name()?.strip_prefix("models/").map(str::to_owned) {
                let mut v = Vec::new();
                (&mut f).take(MODEL_MAX as u64 + 1).read_to_end(&mut v)?;
                if v.len() > MODEL_MAX || !audio_name_ok(&name) {
                    return Err(Error::Invalid(format!("3D model {name}")));
                }
                models.insert(name, v);
                continue;
            }
            if let Some(name) = f.name()?.strip_prefix("lines/").map(str::to_owned) {
                let mut v = Vec::new();
                (&mut f).take(LINES_MAX as u64 + 1).read_to_end(&mut v)?;
                if v.len() > LINES_MAX || !lines_name_ok(&name) {
                    return Err(Error::Invalid(format!("line data {name}")));
                }
                lines.insert(name, v);
                continue;
            }
            let Some(h) = f.name()?.strip_prefix("tiles/").map(str::to_owned) else {
                continue;
            };
            let mut v = Vec::with_capacity(RGBA_TILE);
            (&mut f).take(RGBA16_TILE as u64 + 1).read_to_end(&mut v)?;
            if !tile_size_ok(v.len()) {
                return Err(Error::Invalid(format!("tile {h} has the wrong size")));
            }
            tiles.insert(h, v);
        }
        // (the timelapse is a nicety: pictures that don't line up with their times are
        // dropped rather than refusing the project)
        let mut manifest = manifest;
        let mut pictures = Vec::new();
        let mut times = Vec::new();
        for (i, t) in manifest.timelapse.iter().enumerate().take(TIMELAPSE_MAX) {
            match timelapse.remove(&i) {
                Some(v) => {
                    pictures.push(v);
                    times.push(*t);
                }
                None => break,
            }
        }
        manifest.timelapse = times;
        // (stages are a nicety too: ones for layers that aren't there, or that a newer
        // app knows and this one doesn't, are dropped)
        let layer_ids: Vec<u32> = manifest.layers.iter().map(|l| l.id).collect();
        manifest.timeline.layer_stages.retain(|layer, stage| {
            layer.parse::<u32>().is_ok_and(|id| layer_ids.contains(&id))
                && STAGES.contains(&stage.as_str())
        });
        // (and depths and roles: ones for layers that aren't there, depths out of range,
        // roles this app doesn't know)
        manifest.timeline.layer_depths.retain(|layer, d| {
            layer.parse::<u32>().is_ok_and(|id| layer_ids.contains(&id)) && d.is_finite()
        });
        for d in manifest.timeline.layer_depths.values_mut() {
            *d = d.clamp(DEPTH_MIN, DEPTH_MAX);
        }
        manifest.timeline.layer_roles.retain(|layer, role| {
            layer.parse::<u32>().is_ok_and(|id| layer_ids.contains(&id))
                && LAYER_ROLES.contains(&role.as_str())
        });
        // (and tones: ones for layers that aren't there, or that aren't `#rrggbb`)
        manifest.timeline.layer_tones.retain(|layer, hex| {
            layer.parse::<u32>().is_ok_and(|id| layer_ids.contains(&id)) && is_hex_colour(hex)
        });
        // (colorize masks too: ones whose layers aren't all there go; gaps kept sensible)
        manifest.timeline.colorize.retain(|hints, c| {
            let ok = |id: u32| layer_ids.contains(&id);
            hints.parse::<u32>().is_ok_and(ok) && ok(c.lines) && ok(c.flats) && c.gap.is_finite()
        });
        for c in manifest.timeline.colorize.values_mut() {
            c.gap = c.gap.clamp(0.0, COLORIZE_GAP_MAX);
        }
        // (keyframes too: ones for layers that aren't there go; each key kept in range)
        manifest.timeline.motion.retain(|layer, keys| {
            keys.retain(|k| {
                [k.opacity, k.x, k.y, k.scale, k.angle]
                    .iter()
                    .all(|v| v.is_finite())
            });
            for k in keys.iter_mut() {
                k.opacity = k.opacity.clamp(0.0, 1.0);
                k.scale = k.scale.clamp(0.01, 100.0);
                if !ease_ok(&k.ease) {
                    k.ease = "linear".into();
                }
                k.fix_shape();
            }
            keys.sort_by_key(|k| k.frame);
            keys.dedup_by_key(|k| k.frame);
            keys.truncate(MOTION_KEYS_MAX);
            layer.parse::<u32>().is_ok_and(|id| layer_ids.contains(&id)) && !keys.is_empty()
        });
        // (palettes too: colours that aren't #rrggbb go, and anything past the limits)
        let pals = &mut manifest.timeline.palettes;
        pals.truncate(PALETTES_MAX);
        for p in pals.iter_mut() {
            p.name = p.name.chars().take(PALETTE_NAME_MAX).collect();
            p.colours.retain(|c| is_hex_colour(&c.hex));
            p.colours.truncate(PALETTE_COLOURS_MAX);
            for c in &mut p.colours {
                c.name = c.name.chars().take(PALETTE_NAME_MAX).collect();
            }
        }
        let p = Project {
            manifest,
            tiles,
            strokes,
            thumbnail,
            audio,
            timelapse: pictures,
            fonts,
            references,
            models,
            lines,
            lines_left_out: Default::default(),
            // (branches are read with `Opened`: written back from here, they're left out)
            branches: Vec::new(),
            branch_index: None,
        };
        p.validate()?;
        Ok(p)
    }

    /// Save to a file safely: written next to it first, then moved into place, so a
    /// crash never leaves a half-written project.
    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension("ppstudio.saving");
        let mut w = std::io::BufWriter::new(fs::File::create(&tmp)?);
        self.write(&mut w)?;
        // on the disk before it replaces the old file
        w.into_inner()
            .map_err(|e| Error::Io(e.into_error()))?
            .sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Just the manifest and thumbnail, without reading any pixels (for lists of files).
    pub fn peek(path: &Path) -> Result<(Manifest, Option<Vec<u8>>)> {
        let mut z = zip::ZipArchive::new(std::io::BufReader::new(fs::File::open(path)?))?;
        let manifest: Manifest = {
            let f = z
                .by_name("manifest.json")
                .map_err(|_| Error::Invalid("not a Krayumi project (no manifest.json)".into()))?;
            serde_json::from_reader(f.take(64 << 20))?
        };
        if manifest.format != FORMAT {
            return Err(Error::Invalid("not a Krayumi project".into()));
        }
        if manifest.version > VERSION {
            return Err(Error::TooNew(manifest.version));
        }
        let thumbnail = match z.by_name("thumbnail.png") {
            Ok(f) => {
                let mut v = Vec::new();
                f.take(16 << 20).read_to_end(&mut v)?;
                Some(v)
            }
            Err(zip::result::ZipError::FileNotFound) => None,
            Err(e) => return Err(e.into()),
        };
        Ok((manifest, thumbnail))
    }

    pub fn open(path: &Path) -> Result<Self> {
        let f = fs::File::open(path)?;
        Project::read(std::io::BufReader::new(f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn chart_eases_are_read_and_checked() {
        assert_eq!(
            chart_ticks("chart:0.1,0.35,0.7"),
            Some(vec![0.1, 0.35, 0.7])
        );
        assert_eq!(chart_ticks("chart:"), Some(vec![]));
        assert_eq!(chart_ticks("linear"), None);
        assert_eq!(chart_ticks("chart:0.1,x"), None);
        assert_eq!(chart_ticks("chart:9"), None, "out of range");
        assert!(ease_ok("chart:0.5"));
        assert!(ease_ok("inout"));
        assert!(!ease_ok("chart:nan"));
        assert!(!ease_ok("wobbly"));
    }

    fn layer(id: u32) -> Layer {
        Layer {
            id,
            name: format!("Layer {id}"),
            visible: true,
            opacity: 1.0,
            blend: "normal".into(),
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
        }
    }

    /// a canvas that isn't a multiple of 64, with a red square at (70, 10)
    fn sample() -> (Project, Vec<u8>) {
        let (w, h) = (150u32, 100u32);
        let mut p = Project::new("test", "2026-11-21T00:00:00Z", w, h, 24);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 10..30 {
            for x in 70..90 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[220, 30, 30, 255]);
            }
        }
        p.manifest.layers.push(layer(1));
        p.put_drawing("d1", &rgba, None).unwrap();
        p.manifest.timeline.frames[0].cels.insert(1, "d1".into());
        (p, rgba)
    }

    #[test]
    fn round_trips_pixels_and_settings() {
        let (mut p, rgba) = sample();
        p.strokes = br#"[{"brushId":"pen","points":[]}]"#.to_vec();
        p.thumbnail = Some(vec![137, 80, 78, 71]);
        p.manifest.extra = serde_json::json!({ "color": "#16161a" });
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let back = Project::read(Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest, p.manifest);
        assert_eq!(back.strokes, p.strokes);
        assert_eq!(back.thumbnail, p.thumbnail);
        assert_eq!(back.drawing("d1").unwrap().0, rgba);
    }

    #[test]
    fn colour_space_round_trips_and_srgb_is_left_out() {
        let (mut p, _) = sample();
        let json = serde_json::to_string(&p.manifest.canvas).unwrap();
        assert_eq!(json, r#"{"width":150,"height":100}"#);
        p.manifest.canvas.space = Space::DisplayP3;
        let json = serde_json::to_string(&p.manifest.canvas).unwrap();
        assert!(json.contains(r#""space":"display-p3""#), "{json}");
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let back = Project::read(Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.canvas.space, Space::DisplayP3);
        // files from before have no space: sRGB
        let old: Canvas = serde_json::from_str(r#"{"width":5,"height":6}"#).unwrap();
        assert_eq!(old.space, Space::Srgb);
    }

    #[test]
    fn tiles_past_the_canvas_edge_are_left_out_not_refused() {
        // (older versions saved paint a line spilled past the right or bottom edge)
        let (mut p, rgba) = sample();
        let hash = p.manifest.drawings["d1"].tiles[0].hash.clone();
        let tiles = &mut p.manifest.drawings.get_mut("d1").unwrap().tiles;
        tiles.push(TileRef {
            x: 3,
            y: 0,
            hash: hash.clone(),
        });
        tiles.push(TileRef { x: 0, y: 2, hash });
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let back = Project::read(Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.drawing("d1").unwrap().0, rgba);
    }

    #[test]
    fn empty_tiles_are_skipped_and_repeats_stored_once() {
        let (mut p, rgba) = sample();
        // the square sits in tile (1, 0) only: one tile of six
        assert_eq!(p.manifest.drawings["d1"].tiles.len(), 1);
        // the same picture again (a held cel): no new tiles
        let before = p.tiles.len();
        p.manifest.layers.push(layer(2));
        p.put_drawing("d2", &rgba, None).unwrap();
        assert_eq!(p.tiles.len(), before);
        // an empty drawing costs nothing
        p.put_drawing("blank", &vec![0; rgba.len()], None).unwrap();
        assert!(p.manifest.drawings["blank"].tiles.is_empty());
    }

    #[test]
    fn masks_round_trip_and_full_masks_cost_nothing() {
        let (mut p, rgba) = sample();
        let n = (150 * 100) as usize;
        let mut mask = vec![255u8; n];
        mask[0] = 0; // hide one pixel
        p.put_drawing("d1", &rgba, Some(&mask)).unwrap();
        assert_eq!(p.manifest.drawings["d1"].mask.as_ref().unwrap().len(), 1);
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let back = Project::read(Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.drawing("d1").unwrap().1.unwrap(), mask);
    }

    #[test]
    fn sixteen_bit_drawings_round_trip_as_version_2() {
        let (w, h) = (150u32, 100u32);
        let mut p = Project::new("test", "2026-12-03T00:00:00Z", w, h, 24);
        p.manifest.canvas.depth = 16;
        // a smooth ramp 8 bits can't hold: 1 step of 65535 a pixel
        let mut px = vec![0u8; (w * h * 8) as usize];
        for i in 0..(w * h) as usize {
            let v = (i % 1000) as u16 * 7;
            for (c, x) in [v, v / 2, 1000, 65535].into_iter().enumerate() {
                px[i * 8 + c * 2..i * 8 + c * 2 + 2].copy_from_slice(&x.to_le_bytes());
            }
        }
        p.manifest.layers.push(layer(1));
        p.put_drawing16("d1", &px, None).unwrap();
        p.manifest.timeline.frames[0].cels.insert(1, "d1".into());
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let bytes = buf.into_inner();
        let back = Project::read(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(back.manifest.version, 2);
        assert!(back.manifest.canvas.deep());
        assert_eq!(back.drawing16("d1").unwrap().0, px);
        // as 8 bits: rounded
        let eight = back.drawing("d1").unwrap().0;
        assert_eq!(eight.len(), (w * h * 4) as usize);
        assert_eq!(&eight[..4], &[0, 0, 4, 255]);
        // the lazy reader takes its tiles too
        let mut o = Opened::read(Cursor::new(bytes)).unwrap();
        let first = &back.manifest.drawings["d1"].tiles[0].hash;
        assert_eq!(o.tile(first).unwrap().len(), RGBA16_TILE);
        // an 8-bit drawing asked for as 16 bits: widened (v · 257)
        let (mut p8, rgba) = sample();
        p8.manifest.version = 1;
        let wide = p8.drawing16("d1").unwrap().0;
        assert_eq!(wide.len(), rgba.len() * 2);
        assert_eq!(rgba16_to_8(&wide), rgba);
        // a drawing mixing depths (an old file's tile kept in a 16-bit one): each widened
        let mut mixed = back.clone();
        let small = vec![255u8; RGBA_TILE];
        let hsmall = hash(&small);
        mixed.tiles.insert(hsmall.clone(), small);
        mixed.manifest.drawings.get_mut("d1").unwrap().tiles[0].hash = hsmall;
        let px16 = mixed.drawing16("d1").unwrap().0;
        assert_eq!(&px16[..8], &[255; 8]);
        assert_eq!(&mixed.drawing("d1").unwrap().0[..4], &[255; 4]);
        // 8-bit projects stay version 1, and say nothing of depth
        let mut buf = Cursor::new(Vec::new());
        p8.write(&mut buf).unwrap();
        assert_eq!(
            Project::read(Cursor::new(buf.into_inner()))
                .unwrap()
                .manifest
                .version,
            1
        );
        assert!(
            !serde_json::to_string(&p8.manifest.canvas)
                .unwrap()
                .contains("depth")
        );
    }

    #[test]
    fn refuses_other_files_newer_versions_and_damage() {
        assert!(matches!(
            Project::read(Cursor::new(b"not a zip".to_vec())),
            Err(Error::Zip(_))
        ));
        let (mut p, _) = sample();
        p.manifest.version = VERSION + 1;
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        assert!(matches!(
            Project::read(Cursor::new(buf.into_inner())),
            Err(Error::TooNew(v)) if v == VERSION + 1
        ));
        // a frame naming a drawing that isn't there
        let (mut p, _) = sample();
        p.manifest.timeline.frames[0].cels.insert(1, "nope".into());
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        assert!(matches!(
            Project::read(Cursor::new(buf.into_inner())),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn line_layers_and_their_data_round_trip() {
        let (mut p, rgba) = sample();
        p.manifest.layers[0].lines = true;
        p.manifest.drawings = BTreeMap::new();
        p.put_drawing("D3", &rgba, None).unwrap();
        p.manifest.timeline.frames[0].cels.insert(1, "D3".into());
        let data = b"PPL1\x00\x01\x02 strokes".to_vec();
        p.lines.insert("D3".into(), data.clone());
        // data for a drawing that isn't there isn't written
        p.lines.insert("D9".into(), vec![1, 2, 3]);
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let back = Project::read(Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.layers, p.manifest.layers);
        assert!(back.manifest.layers[0].lines);
        assert_eq!(back.lines.len(), 1);
        assert_eq!(back.lines["D3"], data);
        assert_eq!(back.drawing("D3").unwrap().0, rgba);
        // plain layers don't say so; older files have no line data
        let json = serde_json::to_string(&layer(2)).unwrap();
        assert!(!json.contains("lines"));
        let old: Layer = serde_json::from_str(&json).unwrap();
        assert!(!old.lines);
        // data for a missing drawing, or under a name that isn't a drawing's, is damage
        for name in ["D9", "../D3", "x"] {
            let mut q = back.clone();
            q.lines.insert(name.into(), vec![0]);
            assert!(q.validate().is_err(), "{name}");
        }
    }

    #[test]
    fn saves_atomically_to_disk() {
        let (p, rgba) = sample();
        let dir = std::env::temp_dir().join(format!("ppstudio-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("drawing.ppstudio");
        p.save(&path).unwrap();
        assert!(!path.with_extension("ppstudio.saving").exists());
        assert_eq!(Project::open(&path).unwrap().drawing("d1").unwrap().0, rgba);
        let (m, thumb) = Project::peek(&path).unwrap();
        assert_eq!(m, p.manifest);
        assert_eq!(thumb, None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_1080p_line_drawing_stays_small() {
        let (w, h) = (1920u32, 1080u32);
        let mut p = Project::new("test", "now", w, h, 24);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for x in 200..1700 {
            for y in 500..504 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[20, 20, 26, 255]);
            }
        }
        p.manifest.layers.push(layer(1));
        p.put_drawing("d1", &rgba, None).unwrap();
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let size = buf.into_inner().len();
        assert!(size < 64 * 1024, "{size} bytes");
    }

    #[test]
    fn scenes_flatten_into_frames_and_are_checked() {
        let e = |d: Option<&str>, length| Exposure {
            drawing: d.map(String::from),
            length,
        };
        let cut = |tracks: Vec<(u32, Vec<Exposure>)>| Cut {
            name: "C".into(),
            tracks: tracks.into_iter().collect(),
            camera: None,
            ..Default::default()
        };
        // cut 1: layer 1 on twos (A A B B), layer 2 held all along; cut 2: one frame
        let scenes = vec![Scene {
            name: "S1".into(),
            cuts: vec![
                cut(vec![
                    (1, vec![e(Some("A"), 2), e(Some("B"), 2)]),
                    (2, vec![e(Some("BG"), 4)]),
                ]),
                cut(vec![(1, vec![e(None, 1)])]),
            ],
            ..Default::default()
        }];
        let frames = Timeline::flatten(&scenes, &[]);
        assert_eq!(frames.len(), 3);
        assert_eq!(
            (frames[0].cels.get(&1).unwrap().as_str(), frames[0].hold),
            ("A", 2)
        );
        assert_eq!(
            (frames[1].cels.get(&1).unwrap().as_str(), frames[1].hold),
            ("B", 2)
        );
        assert!(frames[2].cels.is_empty() && frames[2].hold == 1);

        let mut p = Project::new("test", "2026-11-21T00:00:00Z", 64, 64, 24);
        p.manifest.layers = vec![layer(1), layer(2)];
        for d in ["A", "B", "BG"] {
            p.put_drawing(d, &vec![0u8; 64 * 64 * 4], None).unwrap();
        }
        p.manifest.timeline.frames = frames;
        p.manifest.timeline.scenes = scenes;
        let mut buf = std::io::Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.timeline, p.manifest.timeline);
        // a cut naming a drawing that isn't there is damage
        p.manifest.timeline.scenes[0].cuts[1]
            .tracks
            .insert(1, vec![e(Some("Z"), 1)]);
        let mut buf = std::io::Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        assert!(Project::read(std::io::Cursor::new(buf.into_inner())).is_err());
    }

    #[test]
    fn static_layers_hold_one_drawing_and_cuts_keep_their_camera() {
        let e = |d: Option<&str>, length| Exposure {
            drawing: d.map(String::from),
            length,
        };
        // layer 1 animates A B C; layer 2 is a static background (its later drawings
        // and lengths don't matter)
        let scenes = vec![Scene {
            name: "S1".into(),
            cuts: vec![Cut {
                name: "C1".into(),
                tracks: [
                    (1, vec![e(Some("A"), 1), e(Some("B"), 1), e(Some("C"), 1)]),
                    (2, vec![e(None, 1), e(Some("BG"), 9), e(Some("X"), 1)]),
                ]
                .into_iter()
                .collect(),
                camera: Some(Camera {
                    x: 8.0,
                    y: 4.0,
                    width: 48.0,
                    height: 27.0,
                }),
                action: [(0, "turns".to_string())].into_iter().collect(),
                dialogue: [(1, "hel-".to_string()), (2, "lo".to_string())]
                    .into_iter()
                    .collect(),
                transition: Some("flash".into()),
                ..Default::default()
            }],
            ..Default::default()
        }];
        assert_eq!(scenes[0].cuts[0].length(&[]), 11);
        assert_eq!(scenes[0].cuts[0].length(&[2]), 3);
        let frames = Timeline::flatten(&scenes, &[2]);
        assert_eq!(frames.len(), 3);
        for (f, d) in frames.iter().zip(["A", "B", "C"]) {
            assert_eq!(f.cels.get(&1).unwrap(), d);
            assert_eq!(f.cels.get(&2).unwrap(), "BG");
        }

        let mut p = Project::new("test", "2026-11-21T00:00:00Z", 64, 64, 24);
        p.manifest.layers = vec![layer(1), layer(2)];
        for d in ["A", "B", "C", "BG", "X"] {
            p.put_drawing(d, &vec![0u8; 64 * 64 * 4], None).unwrap();
        }
        p.manifest.timeline.frames = frames;
        p.manifest.timeline.scenes = scenes;
        p.manifest.timeline.static_layers = vec![2];
        // a sound file and a marker in the scene
        let file = p.put_audio(b"RIFF fake wav", "WAV").unwrap();
        assert!(file.ends_with(".wav"));
        assert_eq!(
            p.put_audio(b"RIFF fake wav", "wav").unwrap(),
            file,
            "stored once"
        );
        p.manifest.timeline.scenes[0].audio.push(AudioClip {
            name: "line.wav".into(),
            file: file.clone(),
            start: -3,
            gain: 0.8,
            muted: false,
            ..Default::default()
        });
        p.manifest.timeline.scenes[0].markers.push(Marker {
            frame: 2,
            label: "beat".into(),
            strength: None,
        });
        // a mouth chart, with a drawing ("X") no frame shows
        p.manifest.timeline.mouth_charts.push(MouthChart {
            layer: 1,
            shapes: [("A".to_string(), "A".to_string()), ("X".into(), "X".into())]
                .into_iter()
                .collect(),
        });
        // a key and a breakdown
        p.manifest.timeline.drawing_kinds = [
            ("A".to_string(), "key".to_string()),
            ("B".into(), "breakdown".into()),
        ]
        .into_iter()
        .collect();
        // layer 1 is clean-up
        p.manifest.timeline.layer_stages = [("1".to_string(), "clean".to_string())]
            .into_iter()
            .collect();
        // a timelapse of two pictures
        p.timelapse = vec![b"\xff\xd8one".to_vec(), b"\xff\xd8two".to_vec()];
        p.manifest.timelapse = vec![1_700_000_000_000, 1_700_000_005_000];
        let mut buf = std::io::Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.timeline, p.manifest.timeline);
        assert_eq!(back.audio.get(&file).unwrap(), b"RIFF fake wav");
        assert_eq!(back.timelapse, p.timelapse);
        assert_eq!(back.manifest.timelapse, p.manifest.timelapse);
        // a text layer and the font it uses
        let mut q = p.clone();
        q.manifest.layers[0].text = Some(r#"{"text":"Hi","font":"Comic"}"#.into());
        q.put_font("Comic", b"OTTO fake font", "OTF").unwrap();
        q.put_font("Comic", b"OTTO fake font", "otf").unwrap();
        assert_eq!(q.manifest.fonts.len(), 1, "kept once");
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.layers, q.manifest.layers);
        assert_eq!(back.manifest.fonts, q.manifest.fonts);
        let file = &back.manifest.fonts[0].file;
        assert!(file.ends_with(".otf"));
        assert_eq!(back.fonts.get(file).unwrap(), b"OTTO fake font");
        // a font the file names but doesn't hold
        q.fonts.clear();
        assert!(q.validate().is_err());
        // reference pictures: kept in order, once each, and back
        let mut r = p.clone();
        r.put_reference("cat.png", b"\x89PNG cat", "PNG").unwrap();
        r.put_reference(" dog photo ", b"\xff\xd8 dog", "jpg")
            .unwrap();
        r.put_reference("cat again.png", b"\x89PNG cat", "png")
            .unwrap();
        assert_eq!(
            r.manifest.references.len(),
            2,
            "the same picture is kept once"
        );
        assert_eq!(r.manifest.references[1].name, "dog photo");
        let mut buf = std::io::Cursor::new(Vec::new());
        r.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.references, r.manifest.references);
        let file = &back.manifest.references[0].file;
        assert!(file.ends_with(".png"));
        assert_eq!(back.references.get(file).unwrap(), b"\x89PNG cat");
        // a 3D model, kept once, compressed, back as it was
        r.put_model("Robot.glb", b"glTF robot", "GLB").unwrap();
        r.put_model("again", b"glTF robot", "glb").unwrap();
        assert_eq!(r.manifest.models.len(), 1);
        let mut buf = std::io::Cursor::new(Vec::new());
        r.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.models, r.manifest.models);
        let mf = &back.manifest.models[0].file;
        assert!(mf.ends_with(".glb"));
        assert_eq!(back.models.get(mf).unwrap(), b"glTF robot");
        let mut no_model = r.clone();
        no_model.models.clear();
        assert!(no_model.validate().is_err());
        // a picture the file names but doesn't hold
        r.references.clear();
        assert!(r.validate().is_err());
        // more times than pictures: the timelapse is cut short, the project still opens
        let mut q = p.clone();
        q.manifest.timelapse.push(1_700_000_009_000);
        assert!(q.validate().is_err());
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.timelapse.len(), 2);

        // stages for a layer that isn't there or that this app doesn't know: dropped, the
        // project still opens (but a writer mustn't write them)
        let mut q = p.clone();
        let stages = &mut q.manifest.timeline.layer_stages;
        stages.insert("9".into(), "rough".into());
        stages.insert("x".into(), "rough".into());
        stages.insert("1".into(), "wobbly".into());
        assert!(q.validate().is_err());
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert!(back.manifest.timeline.layer_stages.is_empty());

        // layer tones: kept; ones for a layer that isn't there, or not `#rrggbb`, dropped;
        // a file with none (an older one) has none
        let mut q = p.clone();
        q.manifest
            .timeline
            .layer_tones
            .insert("1".into(), "#a89bd9".into());
        q.validate().unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(
            back.manifest
                .timeline
                .layer_tones
                .get("1")
                .map(String::as_str),
            Some("#a89bd9")
        );
        let tones = &mut q.manifest.timeline.layer_tones;
        tones.insert("9".into(), "#000000".into());
        tones.insert("1".into(), "violet".into());
        assert!(q.validate().is_err());
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert!(back.manifest.timeline.layer_tones.is_empty());
        let json = serde_json::to_string(&p.manifest.timeline).unwrap();
        assert!(!json.contains("layerTones"), "none: not written");

        // colorize masks: kept when all their layers are there; dropped when not
        let mut q = p.clone();
        let c = Colorize {
            lines: 1,
            flats: 1,
            gap: 6.0,
        };
        q.manifest.timeline.colorize.insert("1".into(), c.clone());
        q.validate().unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(back.manifest.timeline.colorize.get("1"), Some(&c));
        let mut q = p.clone();
        q.manifest.timeline.colorize.insert(
            "1".into(),
            Colorize {
                lines: 9,
                ..c.clone()
            },
        );
        assert!(q.validate().is_err());
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert!(back.manifest.timeline.colorize.is_empty());

        // palettes: kept as they are; a colour that isn't #rrggbb is damage to a writer,
        // and a reader drops it (the rest of the palette stays)
        let mut q = p.clone();
        q.manifest.timeline.palettes = vec![Palette {
            name: "Mina".into(),
            colours: vec![
                PaletteColour {
                    name: "Skin".into(),
                    hex: "#f2c9a8".into(),
                },
                PaletteColour {
                    name: "Hair".into(),
                    hex: "#5a3a2a".into(),
                },
            ],
        }];
        assert!(q.validate().is_ok());
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        assert_eq!(
            back.manifest.timeline.palettes,
            q.manifest.timeline.palettes
        );
        q.manifest.timeline.palettes[0].colours[1].hex = "brown".into();
        assert!(q.validate().is_err());
        let mut buf = std::io::Cursor::new(Vec::new());
        q.write(&mut buf).unwrap();
        let back = Project::read(std::io::Cursor::new(buf.into_inner())).unwrap();
        let names: Vec<_> = back.manifest.timeline.palettes[0]
            .colours
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["Skin"]);

        // a static layer that isn't there, a camera with no size, a sound file that isn't
        // in the archive, or a mouth chart naming an unknown shape, layer or drawing is
        // damage
        for bad in 0..6 {
            let mut q = p.clone();
            let chart = &mut q.manifest.timeline.mouth_charts[0];
            if bad == 0 {
                q.manifest.timeline.static_layers = vec![9];
            } else if bad == 3 {
                chart.shapes.insert("Q".into(), "A".into());
                q.manifest
                    .timeline
                    .drawing_kinds
                    .insert("A".into(), "wobbly".into());
            } else if bad == 4 {
                chart.layer = 9;
                q.manifest.timeline.scenes[0].cuts[0].transition = Some("wipe".into());
            } else if bad == 5 {
                chart.shapes.insert("B".into(), "NOPE".into());
            } else if bad == 2 {
                // (a name that climbs out of audio/)
                q.manifest.timeline.scenes[0].audio[0].file = "../x.wav".into();
                q.audio.insert("../x.wav".into(), vec![1]);
            } else {
                q.manifest.timeline.scenes[0].cuts[0]
                    .camera
                    .as_mut()
                    .unwrap()
                    .width = 0.0;
            }
            let mut buf = std::io::Cursor::new(Vec::new());
            q.write(&mut buf).unwrap();
            assert!(Project::read(std::io::Cursor::new(buf.into_inner())).is_err());
        }
    }
}
