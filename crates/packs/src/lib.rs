//! Krayumi content packs: palettes, composition guides, starter projects, gamut masks, paper
//! textures, screentones, image hoses, mannequin poses, new-project templates and fonts, made by
//! Krayumi, each either free (shipped with the app, open source) or part of the
//! subscription (downloaded into the person's own packs folder, never in the public repo).
//!
//! A pack is a folder named after its id, holding `pack.json` and the files it names:
//!
//! ```json
//! {
//!   "format": 1,
//!   "id": "starter-guides",
//!   "name": "Starter guides",
//!   "description": "Storyboard layouts, proportions and a turnaround grid.",
//!   "kind": "guides",
//!   "tier": "free",
//!   "version": "1.0.0",
//!   "author": "Krayumi",
//!   "licence": "CC0-1.0",
//!   "preview": "preview.png",
//!   "items": [ … ]
//! }
//! ```
//!
//! The items depend on the kind (see [`Palette`], [`Guide`], [`Project`]). Everything is
//! read defensively: a pack that breaks a rule is left out with the reason, and the rest
//! still load. The spec in words is `FORMAT.md` beside this crate.

use serde::Deserialize;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// The `format` this reader knows. A pack with a newer one is left out ("update the app").
pub const FORMAT: u32 = 1;
/// The most a `pack.json` may be.
pub const MAX_PACK_JSON: u64 = 1 << 20;
/// The most items a pack may have.
pub const MAX_ITEMS: usize = 500;
/// Names (packs, items, colours) are cut to this many characters.
pub const NAME_MAX: usize = 40;
/// Descriptions and notes are cut to this many characters.
pub const TEXT_MAX: usize = 300;
/// The most colours a palette may have (as the app's palettes).
pub const MAX_COLOURS: usize = 64;
/// The most elements a guide may have.
pub const MAX_ELEMENTS: usize = 64;
/// The composition elements a guide can be made of (the app's `CompElement` kinds).
pub const ELEMENT_KINDS: [&str; 7] = [
    "grid",
    "ratio",
    "line",
    "diagonals",
    "spiral",
    "frame",
    "ellipse",
];

/// What a pack holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Palettes,
    Guides,
    Projects,
    /// gamut masks for the colour wheel
    Masks,
    /// paper textures: grain pictures for brushes
    Papers,
    /// screentone presets
    Tones,
    /// image hoses
    Hoses,
    /// mannequin poses
    Poses,
    /// new-project templates (a size, a frame rate)
    Templates,
    /// fonts for the Text tool
    Fonts,
    /// courses: multi-week paths through the lessons and drills (S17-T13)
    Courses,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Palettes,
        Kind::Guides,
        Kind::Projects,
        Kind::Masks,
        Kind::Papers,
        Kind::Tones,
        Kind::Hoses,
        Kind::Poses,
        Kind::Templates,
        Kind::Fonts,
        Kind::Courses,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Kind::Palettes => "palettes",
            Kind::Guides => "guides",
            Kind::Projects => "projects",
            Kind::Masks => "gamut-masks",
            Kind::Papers => "papers",
            Kind::Tones => "screentones",
            Kind::Hoses => "image-hoses",
            Kind::Poses => "poses",
            Kind::Templates => "templates",
            Kind::Fonts => "fonts",
            Kind::Courses => "courses",
        }
    }
    /// What it's called in a sentence ("3 palettes").
    pub fn plural(self) -> &'static str {
        match self {
            Kind::Palettes => "palettes",
            Kind::Guides => "composition guides",
            Kind::Projects => "starter projects",
            Kind::Masks => "gamut masks",
            Kind::Papers => "paper textures",
            Kind::Tones => "screentones",
            Kind::Hoses => "image hoses",
            Kind::Poses => "poses",
            Kind::Templates => "templates",
            Kind::Fonts => "fonts",
            Kind::Courses => "courses",
        }
    }
    pub fn from_id(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }
}

/// Who can use a pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tier {
    /// Everyone: shipped with the app.
    Free,
    /// Subscribers: downloaded into their own packs folder.
    Subscription,
    /// Made by someone in the community and shared in the Hub (made in Krayumi, checked and
    /// signed by krayumi.com): anyone who got it.
    Community,
}

/// Where a pack was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// The app's own folder (free packs only).
    Bundled,
    /// The person's packs folder (downloads).
    User,
}

/// A named colour palette.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub name: String,
    pub colours: Vec<(String, [u8; 3])>,
}

/// A composition guide, as the app's own guides (`CompositionDef` without its id): its
/// elements are kept as they came, for the app to read as it reads a guide file.
#[derive(Debug, Clone, PartialEq)]
pub struct Guide {
    pub name: String,
    pub colour: [u8; 3],
    /// 0.05 – 1
    pub opacity: f32,
    pub elements: Vec<Value>,
}

/// A starter project: a `.ppstudio` file opened as a new, untitled copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub name: String,
    pub note: String,
    /// the file, inside the pack's folder
    pub file: PathBuf,
    /// a picture of it, inside the pack's folder
    pub preview: Option<PathBuf>,
}

/// A gamut mask, as the app saves one (its `name` replaced by the item's).
#[derive(Debug, Clone, PartialEq)]
pub struct Mask {
    pub name: String,
    pub mask: Value,
}

/// A paper texture: a picture (greys) brushes can use as their grain.
#[derive(Debug, Clone, PartialEq)]
pub struct Paper {
    pub name: String,
    pub file: PathBuf,
}

/// A screentone, as a layer keeps one (`dots 60 45 600 #000000 smooth`).
#[derive(Debug, Clone, PartialEq)]
pub struct Tone {
    pub name: String,
    pub tone: String,
}

/// An image hose: its settings (as the app saves them) and 1 to [`MAX_TIPS`] pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct Hose {
    pub name: String,
    pub settings: Value,
    pub tips: Vec<PathBuf>,
}

/// A mannequin pose, as the app saves one.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    pub name: String,
    pub pose: Value,
}

/// A new project's template.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub name: String,
    pub note: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub grey: bool,
}

/// A course (S17-T13): weeks of lessons and drills in order, each week ending with a
/// checkpoint drill, then a final project scored by Check my drawing. Its JSON is kept as it
/// was (`def`): someone who started it keeps that version's requirements when it's updated.
#[derive(Debug, Clone, PartialEq)]
pub struct Course {
    pub id: String,
    pub name: String,
    pub about: String,
    pub version: u32,
    pub weeks: Vec<CourseWeek>,
    pub final_project: FinalProject,
    pub def: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CourseWeek {
    pub title: String,
    pub steps: Vec<CourseStep>,
    /// a drill scored at least `min` (its average)
    pub checkpoint: CourseStep,
}

/// One step: a lesson to read, or a drill to finish (at least `min` on average, if given).
#[derive(Debug, Clone, PartialEq)]
pub enum CourseStep {
    Lesson(String),
    /// one of the app's practice tasks, done (`set/n`: Help › Practice…'s set and its task)
    Practice(String),
    Drill {
        id: String,
        min: Option<f32>,
    },
}

/// The final project: a drawing from a prompt in a time, scored by Check my drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct FinalProject {
    pub prompt: String,
    pub how: String,
    pub minutes: u32,
    /// the score (out of 10) to pass
    pub bar: f32,
}

/// Courses: at most so many weeks and steps a week.
pub const COURSE_WEEKS: usize = 12;
pub const COURSE_STEPS: usize = 20;

fn course_step(v: &Value) -> Result<CourseStep, String> {
    let id_ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 80
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if let Some(t) = v.get("practice").and_then(Value::as_str) {
        let ok = t
            .split_once('/')
            .is_some_and(|(set, n)| id_ok(set) && n.parse::<u16>().is_ok());
        return ok
            .then(|| CourseStep::Practice(t.to_string()))
            .ok_or_else(|| format!("practice {t:?}: set/number"));
    }
    if let Some(l) = v.get("lesson").and_then(Value::as_str) {
        return id_ok(l)
            .then(|| CourseStep::Lesson(l.to_string()))
            .ok_or_else(|| format!("lesson {l:?}"));
    }
    if let Some(d) = v.get("drill").and_then(Value::as_str) {
        if !id_ok(d) {
            return Err(format!("drill {d:?}"));
        }
        let min = v.get("min").and_then(Value::as_f64).map(|m| m as f32);
        if min.is_some_and(|m| !(1.0..=10.0).contains(&m)) {
            return Err("min: 1 to 10".into());
        }
        return Ok(CourseStep::Drill {
            id: d.to_string(),
            min,
        });
    }
    Err("a step is a lesson, a drill or a practice task".into())
}

/// A course from its JSON (a pack's item, or one kept with someone's progress).
pub fn parse_course(v: &Value) -> Result<Course, String> {
    course(v)
}

fn course(v: &Value) -> Result<Course, String> {
    let name = named(v)?;
    let id = v.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty()
        || id.len() > 60
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("id: lowercase letters, digits and -".into());
    }
    let weeks_v = v
        .get("weeks")
        .and_then(Value::as_array)
        .filter(|w| !w.is_empty() && w.len() <= COURSE_WEEKS)
        .ok_or_else(|| format!("weeks: 1 to {COURSE_WEEKS}"))?;
    let mut weeks = Vec::new();
    for (i, w) in weeks_v.iter().enumerate() {
        let steps_v = w
            .get("steps")
            .and_then(Value::as_array)
            .filter(|s| !s.is_empty() && s.len() <= COURSE_STEPS)
            .ok_or_else(|| format!("week {}: steps, 1 to {COURSE_STEPS}", i + 1))?;
        let steps = steps_v
            .iter()
            .map(course_step)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("week {}: {e}", i + 1))?;
        let checkpoint = w
            .get("checkpoint")
            .ok_or_else(|| format!("week {}: no checkpoint", i + 1))
            .and_then(|c| course_step(c).map_err(|e| format!("week {} checkpoint: {e}", i + 1)))?;
        if !matches!(checkpoint, CourseStep::Drill { min: Some(_), .. }) {
            return Err(format!(
                "week {}: the checkpoint is a drill with a min",
                i + 1
            ));
        }
        weeks.push(CourseWeek {
            title: text(w.get("title"), 80),
            steps,
            checkpoint,
        });
    }
    let f = v.get("final").ok_or("no final project")?;
    let prompt = text(f.get("prompt"), TEXT_MAX);
    if prompt.is_empty() {
        return Err("final: a prompt".into());
    }
    let minutes = f.get("minutes").and_then(Value::as_u64).unwrap_or(30);
    let bar = f.get("bar").and_then(Value::as_f64).unwrap_or(7.0) as f32;
    if !(5..=180).contains(&minutes) || !(1.0..=10.0).contains(&bar) {
        return Err("final: minutes 5 to 180, bar 1 to 10".into());
    }
    Ok(Course {
        id: id.to_string(),
        name,
        about: text(v.get("about"), TEXT_MAX),
        version: v.get("version").and_then(Value::as_u64).unwrap_or(1) as u32,
        weeks,
        final_project: FinalProject {
            prompt,
            how: text(f.get("how"), TEXT_MAX),
            minutes: minutes as u32,
            bar,
        },
        def: v.clone(),
    })
}

/// A font file (`.ttf` or `.otf`).
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub name: String,
    pub file: PathBuf,
}

/// The most pictures a hose may have.
pub const MAX_TIPS: usize = 64;
/// A template's sides, and its frame rate.
pub const TEMPLATE_SIDES: (u32, u32) = (16, 16384);
pub const TEMPLATE_FPS: (u32, u32) = (1, 120);

/// A pack's items, by kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Items {
    Palettes(Vec<Palette>),
    Guides(Vec<Guide>),
    Projects(Vec<Project>),
    Masks(Vec<Mask>),
    Papers(Vec<Paper>),
    Tones(Vec<Tone>),
    Hoses(Vec<Hose>),
    Poses(Vec<Pose>),
    Templates(Vec<Template>),
    Fonts(Vec<Font>),
    Courses(Vec<Course>),
}

impl Items {
    pub fn len(&self) -> usize {
        match self {
            Items::Palettes(v) => v.len(),
            Items::Guides(v) => v.len(),
            Items::Projects(v) => v.len(),
            Items::Masks(v) => v.len(),
            Items::Papers(v) => v.len(),
            Items::Tones(v) => v.len(),
            Items::Hoses(v) => v.len(),
            Items::Poses(v) => v.len(),
            Items::Templates(v) => v.len(),
            Items::Fonts(v) => v.len(),
            Items::Courses(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Each item's name, in order (a pack's page lists them).
    pub fn names(&self) -> Vec<String> {
        fn n<T>(v: &[T], f: impl Fn(&T) -> &String) -> Vec<String> {
            v.iter().map(|x| f(x).clone()).collect()
        }
        match self {
            Items::Palettes(v) => n(v, |x| &x.name),
            Items::Guides(v) => n(v, |x| &x.name),
            Items::Projects(v) => n(v, |x| &x.name),
            Items::Masks(v) => n(v, |x| &x.name),
            Items::Papers(v) => n(v, |x| &x.name),
            Items::Tones(v) => n(v, |x| &x.name),
            Items::Hoses(v) => n(v, |x| &x.name),
            Items::Poses(v) => n(v, |x| &x.name),
            Items::Templates(v) => n(v, |x| &x.name),
            Items::Fonts(v) => n(v, |x| &x.name),
            Items::Courses(v) => n(v, |x| &x.name),
        }
    }
}

/// A pack, read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: Kind,
    pub tier: Tier,
    pub version: String,
    pub author: String,
    pub licence: String,
    /// its folder
    pub dir: PathBuf,
    pub source: Source,
    /// a picture of the pack, inside its folder
    pub preview: Option<PathBuf>,
    /// a monthly pack's month (`2026-12`): the subscriber keeps it, even after the
    /// subscription ends (S17-T19)
    pub month: Option<String>,
    pub items: Items,
}

impl Pack {
    /// Whether this person can use it: free packs and monthly packs (theirs to keep) always;
    /// subscription packs while `subscribed`.
    pub fn usable(&self, subscribed: bool) -> bool {
        self.tier == Tier::Free
            || self.tier == Tier::Community
            || self.month.is_some()
            || subscribed
    }
}

/// `YYYY-MM`
pub fn valid_month(m: &str) -> bool {
    let b = m.as_bytes();
    b.len() == 7
        && b[4] == b'-'
        && b[..4].iter().chain(&b[5..]).all(u8::is_ascii_digit)
        && matches!(m[5..].parse::<u8>(), Ok(1..=12))
}

/// An id: `a-z 0-9 -`, starting and ending with a letter or digit, up to 64 long.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
}

fn text(v: Option<&Value>, max: usize) -> String {
    let s = v.and_then(Value::as_str).unwrap_or("").trim();
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// `#rrggbb`
pub fn read_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

/// A file a pack names: relative, plain (no `..`, no root), inside its folder, there.
fn inside(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if rel.is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("{rel:?}: a file in the pack's folder"));
    }
    let full = dir.join(p);
    if !full.is_file() {
        return Err(format!("{rel}: missing"));
    }
    // (really inside: a link in a pack someone shared can't stand for a file elsewhere)
    let within = dir
        .canonicalize()
        .and_then(|d| full.canonicalize().map(|f| f.starts_with(d)))
        .unwrap_or(false);
    if !within {
        return Err(format!("{rel:?}: a file in the pack's folder"));
    }
    Ok(full)
}

/// Versions compared part by part as numbers ("1.10.0" after "1.9.2").
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |s: &str| -> Vec<u64> { s.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

#[derive(Deserialize)]
struct Head {
    format: u32,
    id: String,
    kind: String,
    tier: String,
    #[serde(default)]
    items: Vec<Value>,
}

/// Read and check one pack's folder.
pub fn read_pack(dir: &Path, source: Source) -> Result<Pack, String> {
    let file = dir.join("pack.json");
    let size = std::fs::metadata(&file)
        .map_err(|_| "no pack.json".to_string())?
        .len();
    if size > MAX_PACK_JSON {
        return Err("pack.json is too big".into());
    }
    let raw = std::fs::read_to_string(&file).map_err(|e| format!("pack.json: {e}"))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| format!("pack.json: {e}"))?;
    let head: Head = serde_json::from_value(v.clone()).map_err(|e| format!("pack.json: {e}"))?;
    if head.format > FORMAT {
        return Err(format!("made for a newer app (format {})", head.format));
    }
    if head.format == 0 {
        return Err("format 0".into());
    }
    if !valid_id(&head.id) {
        return Err(format!("id {:?}: a-z 0-9 -", head.id));
    }
    if dir.file_name().and_then(|n| n.to_str()) != Some(head.id.as_str()) {
        return Err(format!(
            "the folder must be named after its id, {}",
            head.id
        ));
    }
    let kind = Kind::from_id(&head.kind).ok_or_else(|| format!("kind {:?}", head.kind))?;
    let tier = match head.tier.as_str() {
        "free" => Tier::Free,
        "subscription" => Tier::Subscription,
        "community" => Tier::Community,
        t => return Err(format!("tier {t:?}")),
    };
    // the app's own folder ships with the open-source app: free packs only
    if source == Source::Bundled && tier != Tier::Free {
        return Err("a subscription pack can't ship with the app".into());
    }
    if head.items.is_empty() {
        return Err("no items".into());
    }
    if head.items.len() > MAX_ITEMS {
        return Err(format!("more than {MAX_ITEMS} items"));
    }
    let name = text(v.get("name"), NAME_MAX);
    if name.is_empty() {
        return Err("no name".into());
    }
    let preview = match v.get("preview").and_then(Value::as_str) {
        Some(p) => Some(inside(dir, p)?),
        None => None,
    };
    let items = match kind {
        Kind::Palettes => Items::Palettes(
            head.items
                .iter()
                .enumerate()
                .map(|(i, x)| palette(x).map_err(|e| format!("palette {}: {e}", i + 1)))
                .collect::<Result<_, _>>()?,
        ),
        Kind::Guides => Items::Guides(
            head.items
                .iter()
                .enumerate()
                .map(|(i, x)| guide(x).map_err(|e| format!("guide {}: {e}", i + 1)))
                .collect::<Result<_, _>>()?,
        ),
        Kind::Projects => Items::Projects(
            head.items
                .iter()
                .enumerate()
                .map(|(i, x)| project(dir, x).map_err(|e| format!("project {}: {e}", i + 1)))
                .collect::<Result<_, _>>()?,
        ),
        Kind::Masks => Items::Masks(each(&head.items, "gamut mask", mask)?),
        Kind::Papers => Items::Papers(each(&head.items, "paper", |x| {
            Ok(Paper {
                name: named(x)?,
                file: file_of(dir, x, &["png"])?,
            })
        })?),
        Kind::Tones => Items::Tones(each(&head.items, "screentone", tone)?),
        Kind::Hoses => Items::Hoses(each(&head.items, "image hose", |x| hose(dir, x))?),
        Kind::Poses => Items::Poses(each(&head.items, "pose", |x| {
            let pose = x.get("pose").filter(|p| p.is_object()).ok_or("no pose")?;
            Ok(Pose {
                name: named(x)?,
                pose: pose.clone(),
            })
        })?),
        Kind::Templates => Items::Templates(each(&head.items, "template", template)?),
        Kind::Fonts => Items::Fonts(each(&head.items, "font", |x| {
            Ok(Font {
                name: named(x)?,
                file: file_of(dir, x, &["ttf", "otf"])?,
            })
        })?),
        Kind::Courses => Items::Courses(each(&head.items, "course", course)?),
    };
    let month = match v.get("month").and_then(Value::as_str) {
        Some(m) if valid_month(m) => Some(m.to_string()),
        Some(m) => return Err(format!("month {m:?}: YYYY-MM")),
        None => None,
    };
    if month.is_some() && tier == Tier::Free {
        return Err("a free pack has no month".into());
    }
    let version = text(v.get("version"), 20);
    Ok(Pack {
        id: head.id,
        name,
        description: text(v.get("description"), TEXT_MAX),
        kind,
        tier,
        version: if version.is_empty() {
            "1".into()
        } else {
            version
        },
        author: text(v.get("author"), NAME_MAX),
        licence: text(v.get("licence"), NAME_MAX),
        dir: dir.to_path_buf(),
        source,
        preview,
        month,
        items,
    })
}

/// Each item read with `f`; the first that fails says which.
fn each<T>(
    items: &[Value],
    what: &str,
    f: impl Fn(&Value) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    items
        .iter()
        .enumerate()
        .map(|(i, x)| f(x).map_err(|e| format!("{what} {}: {e}", i + 1)))
        .collect()
}

fn named(v: &Value) -> Result<String, String> {
    let name = text(v.get("name"), NAME_MAX);
    if name.is_empty() {
        Err("no name".into())
    } else {
        Ok(name)
    }
}

/// The item's `file`, one of `exts`, in the pack's folder.
fn file_of(dir: &Path, v: &Value, exts: &[&str]) -> Result<PathBuf, String> {
    let rel = v.get("file").and_then(Value::as_str).ok_or("no file")?;
    file_in(dir, rel, exts)
}

fn file_in(dir: &Path, rel: &str, exts: &[&str]) -> Result<PathBuf, String> {
    let ext = Path::new(rel)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !exts.contains(&ext.as_str()) {
        return Err(format!("{rel}: a .{} file", exts.join(" or .")));
    }
    inside(dir, rel)
}

fn mask(v: &Value) -> Result<Mask, String> {
    let name = named(v)?;
    let m = v.get("mask").filter(|m| m.is_object()).ok_or("no mask")?;
    let shapes = m
        .get("shapes")
        .and_then(Value::as_array)
        .ok_or("no shapes")?;
    if shapes.is_empty() || shapes.len() > 16 {
        return Err("1 to 16 shapes".into());
    }
    let mut mask = m.clone();
    mask["name"] = Value::String(name.clone());
    Ok(Mask { name, mask })
}

/// The patterns a screentone can have (the app's `brush::tone::ToneKind`).
pub const TONE_KINDS: [&str; 4] = ["dots", "lines", "cross", "noise"];

fn tone(v: &Value) -> Result<Tone, String> {
    let name = named(v)?;
    let t = text(v.get("tone"), 80);
    // `<kind> <lpi> <angle> <dpi> #rrggbb smooth|crisp`: read fully by the app
    let parts: Vec<&str> = t.split_whitespace().collect();
    let num = |i: usize| {
        parts
            .get(i)
            .and_then(|p| p.parse::<f32>().ok())
            .filter(|n| n.is_finite())
    };
    if parts.len() != 6
        || !TONE_KINDS.contains(&parts[0])
        || num(1).is_none()
        || num(2).is_none()
        || num(3).is_none()
        || read_hex(parts[4]).is_none()
        || !matches!(parts[5], "smooth" | "crisp")
    {
        return Err(format!("tone {t:?}: `dots 60 45 600 #000000 smooth`"));
    }
    Ok(Tone { name, tone: t })
}

fn hose(dir: &Path, v: &Value) -> Result<Hose, String> {
    let name = named(v)?;
    let settings = v
        .get("settings")
        .cloned()
        .unwrap_or(Value::Object(Default::default()));
    if !settings.is_object() {
        return Err("settings: an object".into());
    }
    let tips = v.get("tips").and_then(Value::as_array).ok_or("no tips")?;
    if tips.is_empty() || tips.len() > MAX_TIPS {
        return Err(format!("1 to {MAX_TIPS} tips"));
    }
    let tips = tips
        .iter()
        .map(|t| file_in(dir, t.as_str().unwrap_or(""), &["png"]))
        .collect::<Result<_, _>>()?;
    Ok(Hose {
        name,
        settings,
        tips,
    })
}

fn template(v: &Value) -> Result<Template, String> {
    let name = named(v)?;
    let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    let (w, h, fps) = (
        n("width"),
        n("height"),
        v.get("fps").and_then(Value::as_u64).unwrap_or(24),
    );
    let (lo, hi) = TEMPLATE_SIDES;
    if !(lo as u64..=hi as u64).contains(&w) || !(lo as u64..=hi as u64).contains(&h) {
        return Err(format!("width and height: {lo} to {hi}"));
    }
    let (flo, fhi) = TEMPLATE_FPS;
    if !(flo as u64..=fhi as u64).contains(&fps) {
        return Err(format!("fps: {flo} to {fhi}"));
    }
    Ok(Template {
        name,
        note: text(v.get("note"), TEXT_MAX),
        width: w as u32,
        height: h as u32,
        fps: fps as u32,
        grey: v.get("grey").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn palette(v: &Value) -> Result<Palette, String> {
    let name = text(v.get("name"), NAME_MAX);
    if name.is_empty() {
        return Err("no name".into());
    }
    let list = v
        .get("colours")
        .and_then(Value::as_array)
        .ok_or("no colours")?;
    if list.is_empty() || list.len() > MAX_COLOURS {
        return Err(format!("1 to {MAX_COLOURS} colours"));
    }
    let colours = list
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let hex = c.get("hex").and_then(Value::as_str).unwrap_or("");
            let rgb = read_hex(hex).ok_or_else(|| format!("colour {}: hex {hex:?}", i + 1))?;
            let n = text(c.get("name"), NAME_MAX);
            Ok((
                if n.is_empty() {
                    format!("Colour {}", i + 1)
                } else {
                    n
                },
                rgb,
            ))
        })
        .collect::<Result<_, String>>()?;
    Ok(Palette { name, colours })
}

fn guide(v: &Value) -> Result<Guide, String> {
    let name = text(v.get("name"), NAME_MAX);
    if name.is_empty() {
        return Err("no name".into());
    }
    let colour = read_hex(v.get("color").and_then(Value::as_str).unwrap_or("#e8492f"))
        .ok_or("color: #rrggbb")?;
    let opacity = v.get("opacity").and_then(Value::as_f64).unwrap_or(0.6);
    if !opacity.is_finite() {
        return Err("opacity".into());
    }
    let elements = v
        .get("elements")
        .and_then(Value::as_array)
        .ok_or("no elements")?;
    if elements.is_empty() || elements.len() > MAX_ELEMENTS {
        return Err(format!("1 to {MAX_ELEMENTS} elements"));
    }
    for (i, e) in elements.iter().enumerate() {
        let k = e.get("kind").and_then(Value::as_str).unwrap_or("");
        if !ELEMENT_KINDS.contains(&k) {
            return Err(format!("element {}: kind {k:?}", i + 1));
        }
    }
    Ok(Guide {
        name,
        colour,
        opacity: opacity.clamp(0.05, 1.0) as f32,
        elements: elements.clone(),
    })
}

fn project(dir: &Path, v: &Value) -> Result<Project, String> {
    let name = text(v.get("name"), NAME_MAX);
    if name.is_empty() {
        return Err("no name".into());
    }
    let rel = v.get("file").and_then(Value::as_str).ok_or("no file")?;
    if !rel.ends_with(".ppstudio") {
        return Err(format!("{rel}: a .ppstudio project"));
    }
    let preview = match v.get("preview").and_then(Value::as_str) {
        Some(p) => Some(inside(dir, p)?),
        None => None,
    };
    Ok(Project {
        name,
        note: text(v.get("note"), TEXT_MAX),
        file: inside(dir, rel)?,
        preview,
    })
}

/// The packs found, and the ones left out with why.
#[derive(Debug, Default, Clone)]
pub struct Library {
    pub packs: Vec<Pack>,
    pub problems: Vec<(PathBuf, String)>,
}

impl Library {
    pub fn get(&self, id: &str) -> Option<&Pack> {
        self.packs.iter().find(|p| p.id == id)
    }
    /// The packs of a kind this person can use, in order (free first, then by name).
    pub fn usable(&self, kind: Kind, subscribed: bool) -> impl Iterator<Item = &Pack> {
        self.packs
            .iter()
            .filter(move |p| p.kind == kind && p.usable(subscribed))
    }
}

/// Every pack in these folders (each folder holds pack folders). A pack found twice: the
/// newer version (the first, if the same). Sorted free first, then by name.
pub fn load(dirs: &[(PathBuf, Source)]) -> Library {
    let mut lib = Library::default();
    for (dir, source) in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut found: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            // (a pack being downloaded or checked: `.<id>.part`)
            .filter(|p| {
                !p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
            })
            .collect();
        found.sort();
        for p in found {
            match read_pack(&p, *source) {
                Ok(pack) => match lib.packs.iter().position(|q| q.id == pack.id) {
                    Some(i) if newer(&pack.version, &lib.packs[i].version) => lib.packs[i] = pack,
                    Some(_) => {}
                    None => lib.packs.push(pack),
                },
                Err(e) => lib.problems.push((p, e)),
            }
        }
    }
    lib.packs.sort_by(|a, b| {
        (a.tier != Tier::Free)
            .cmp(&(b.tier != Tier::Free))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    lib
}
