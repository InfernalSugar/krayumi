//! Krayumi content packs: palettes, composition guides and starter projects, made by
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
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Palettes => "palettes",
            Kind::Guides => "guides",
            Kind::Projects => "projects",
        }
    }
    fn from_id(s: &str) -> Option<Kind> {
        [Kind::Palettes, Kind::Guides, Kind::Projects]
            .into_iter()
            .find(|k| k.id() == s)
    }
}

/// Who can use a pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tier {
    /// Everyone: shipped with the app.
    Free,
    /// Subscribers: downloaded into their own packs folder.
    Subscription,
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

/// A pack's items, by kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Items {
    Palettes(Vec<Palette>),
    Guides(Vec<Guide>),
    Projects(Vec<Project>),
}

impl Items {
    pub fn len(&self) -> usize {
        match self {
            Items::Palettes(v) => v.len(),
            Items::Guides(v) => v.len(),
            Items::Projects(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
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
    pub items: Items,
}

impl Pack {
    /// Whether this person can use it: free packs always; subscription packs while
    /// `subscribed`.
    pub fn usable(&self, subscribed: bool) -> bool {
        self.tier == Tier::Free || subscribed
    }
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
    };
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
        items,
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
