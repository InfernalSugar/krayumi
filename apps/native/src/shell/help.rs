//! Help's catalogue: one entry per feature (`apps/native/help/<area>.toml`, built in),
//! saying what it is, where it is, how to get to it and how to use it, with the demo its
//! card plays. The Help window, guide mode and the tours all read it
//! (docs/planning/HELP_AND_TOURS.md).
//!
//! [`offered`] lists what the app offers from its own tables (tools, menus, shortcuts,
//! windows, Settings sections, workspaces); a test fails when any of them has no entry,
//! so a feature can't ship without its help. An entry says which it covers in `where`,
//! with the same keys (`tool:Brush`, `file:Save as…`, `key:pen`, `canvas:Artboards…`…).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;

/// The areas, in the window's order: (id, name).
pub const AREAS: &[(&str, &str)] = &[
    ("start", "Getting started"),
    ("drawing", "Drawing tools"),
    ("brushes", "Brushes"),
    ("colour", "Colour"),
    ("layers", "Layers"),
    ("selections", "Selections"),
    ("transform", "Transform & liquify"),
    ("text-shapes", "Text & shapes"),
    ("guides", "Guides & assistants"),
    ("animation", "Animation & timeline"),
    ("scenes", "Camera, scenes & cuts"),
    ("sound", "Sound & lip-sync"),
    ("paint3d", "3D painting"),
    ("artboards", "Artboards"),
    ("review", "Review & notes"),
    ("together", "Draw together"),
    ("files", "Files, import & export"),
    ("view", "View & workspaces"),
    ("settings", "Settings & shortcuts"),
];

/// A feature's help.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub id: String,
    pub title: String,
    pub area: String,
    /// one line: what it does
    #[serde(default)]
    pub summary: String,
    /// where it is: keys of what the app offers ([`offered`]), resolved for the card
    #[serde(default, rename = "where")]
    pub at: Vec<String>,
    /// how it works: what it does under the hood, in paragraphs (the card's "How it works")
    #[serde(default)]
    pub about: Vec<String>,
    /// how to use it, step by step
    #[serde(default)]
    pub how: Vec<String>,
    /// what it's good for: uses, as bullets ("Good for")
    #[serde(default)]
    pub uses: Vec<String>,
    /// limits and things that surprise: as bullets ("Good to know")
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub tips: Vec<String>,
    /// its live preview's script
    #[serde(default)]
    pub demo: Option<String>,
    /// the interface element Show me points at
    #[serde(default)]
    pub show: Option<String>,
    /// the way there, step by step, when no menu or tab shows it (the "where it is"
    /// preview plays it)
    #[serde(default)]
    pub way: Vec<String>,
    /// its practice: a hands-on task the app checks (H8's lessons; required of every new
    /// feature, CONTRIBUTING.md)
    #[serde(default)]
    pub practice: Option<String>,
    #[serde(default)]
    pub related: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// written in outline only so far (the text comes area by area)
    #[serde(default)]
    pub stub: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    feature: Vec<Feature>,
}

/// The area files, built in.
const FILES: &[(&str, &str)] = &[
    ("start", include_str!("../../help/start.toml")),
    ("drawing", include_str!("../../help/drawing.toml")),
    ("brushes", include_str!("../../help/brushes.toml")),
    ("colour", include_str!("../../help/colour.toml")),
    ("layers", include_str!("../../help/layers.toml")),
    ("selections", include_str!("../../help/selections.toml")),
    ("transform", include_str!("../../help/transform.toml")),
    ("text-shapes", include_str!("../../help/text-shapes.toml")),
    ("guides", include_str!("../../help/guides.toml")),
    ("animation", include_str!("../../help/animation.toml")),
    ("scenes", include_str!("../../help/scenes.toml")),
    ("sound", include_str!("../../help/sound.toml")),
    ("paint3d", include_str!("../../help/paint3d.toml")),
    ("artboards", include_str!("../../help/artboards.toml")),
    ("review", include_str!("../../help/review.toml")),
    ("together", include_str!("../../help/together.toml")),
    ("files", include_str!("../../help/files.toml")),
    ("view", include_str!("../../help/view.toml")),
    ("settings", include_str!("../../help/settings.toml")),
];

/// Every feature's help, by area in the window's order.
pub struct Catalogue {
    pub features: Vec<Feature>,
    by_id: BTreeMap<String, usize>,
}

impl Catalogue {
    pub fn get(&self, id: &str) -> Option<&Feature> {
        self.by_id.get(id).map(|&i| &self.features[i])
    }

    /// The entries covering offer `key` (its `where` names it).
    pub fn covering(&self, key: &str) -> impl Iterator<Item = &Feature> {
        let key = normalise(key);
        self.features
            .iter()
            .filter(move |f| f.at.iter().any(|w| normalise(w) == key))
    }

    /// Whether offer `key` has an entry.
    pub fn covers(&self, key: &str) -> bool {
        self.covering(key).next().is_some()
    }
}

/// Reads the area files: each entry checked (a known area, the file it's in, an id used
/// once, related entries that exist).
pub fn parse(files: &[(&str, &str)]) -> Result<Catalogue, String> {
    let mut features = Vec::new();
    for (area, text) in files {
        let f: File = toml::from_str(text).map_err(|e| format!("help/{area}.toml: {e}"))?;
        for x in f.feature {
            if x.area != *area {
                return Err(format!("{}: area {} in help/{area}.toml", x.id, x.area));
            }
            if x.title.trim().is_empty() {
                return Err(format!("{}: no title", x.id));
            }
            features.push(x);
        }
    }
    let order: BTreeMap<&str, usize> = AREAS.iter().enumerate().map(|(i, a)| (a.0, i)).collect();
    if let Some(x) = features
        .iter()
        .find(|x| !order.contains_key(x.area.as_str()))
    {
        return Err(format!("{}: unknown area {}", x.id, x.area));
    }
    features.sort_by_key(|x| order[x.area.as_str()]);
    let mut by_id = BTreeMap::new();
    for (i, x) in features.iter().enumerate() {
        if by_id.insert(x.id.clone(), i).is_some() {
            return Err(format!("{}: used twice", x.id));
        }
    }
    for x in &features {
        if let Some(r) = x.related.iter().find(|r| !by_id.contains_key(*r)) {
            return Err(format!("{}: related {r} isn't an entry", x.id));
        }
    }
    Ok(Catalogue { features, by_id })
}

/// The app's catalogue (read once).
pub fn catalogue() -> &'static Catalogue {
    static C: OnceLock<Catalogue> = OnceLock::new();
    C.get_or_init(|| parse(FILES).expect("the built-in help reads"))
}

/// An offer's key as compared: what varies in a menu item's text left out (a number, what
/// follows ": " or " · ").
pub fn normalise(key: &str) -> String {
    let (kind, rest) = key.split_once(':').unwrap_or(("", key));
    let mut t = rest.trim();
    for cut in [": ", " · "] {
        if let Some((a, _)) = t.split_once(cut) {
            t = a;
        }
    }
    let t = t.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    format!("{kind}:{t}")
}

/// Something the app offers, by its key (`kind:label`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Offer {
    pub key: String,
    /// the area it most likely belongs to (for new entries)
    pub area: &'static str,
}

fn offer(set: &mut BTreeSet<Offer>, kind: &str, label: &str, area: &'static str) {
    if label.is_empty() || label == "-" {
        return;
    }
    set.insert(Offer {
        key: normalise(&format!("{kind}:{label}")),
        area,
    });
}

/// The canvas menu's items (right-click on the canvas → More), its submenus as their name.
pub const CANVAS_ITEMS: &[&str] = &[
    "Paste",
    "Select all",
    "Quick mask",
    "Load selection",
    "Guides",
    "Artboards…",
    "3D model…",
    "Pose mannequin…",
    "Symmetry",
    "Snap to guides",
    "Wrap around (seamless tile)",
    "Export a 3 × 3 tile preview…",
    "Rotate view",
    "Flip view",
    "Reset view",
    "Grayscale view",
    "Notan view",
    "Squint view",
    "Colour-blind view",
    "Record timelapse",
    "Watch the timelapse…",
];

/// The selection's menu (right-click inside it).
pub const SELECTION_ITEMS: &[&str] = &[
    "Cut",
    "Copy",
    "Paste in place",
    "Transform",
    "Flip horizontally",
    "Flip vertically",
    "Invert selection",
    "Feather selection",
    "Grow selection",
    "Shrink selection",
    "Refine edge…",
    "Stroke…",
    "Select layer contents",
    "Save selection",
    "Quick mask",
    "Fill selection",
    "Content-aware fill",
    "Forget them all",
];

/// The timeline's layer menu.
pub const TIMELINE_ITEMS: &[&str] = &[
    "All on ones",
    "Cel layer: a drawing per exposure",
    "Static: one drawing all cut long",
    "Lock layer",
    "Animation coach…",
    "Bones…",
];

/// The panel's menus' items (a layer's, a group's, a colour's, the palette's, a note's, a
/// stage's; names that vary written as what they are). `panel::tests::
/// the_panel_menus_have_help` checks these against the menus as the panel makes them.
pub const PANEL_MENU_ITEMS: &[(&str, &[&str])] = &[
    (
        "layer",
        &[
            "Rename…",
            "Duplicate",
            "Merge down",
            crate::shell::engine::frames::ops::COMBINE_DOWN,
            crate::shell::engine::frames::ops::FLATTEN,
            "Delete layer",
            "Blend mode",
            "Clip to below",
            "Alpha lock",
            "Add mask",
            "Apply mask",
            "Delete mask",
            "Paint on the mask",
            "Change the adjustment…",
            "Change the fill…",
            "New fill layer…",
            "New speed lines…",
            "Change the shape…",
            "Export shapes as SVG…",
            "Convert to pixels",
            "Line weight…",
            "Rasterize",
            "Layer comps…",
            "Align and distribute…",
            "Layer style…",
            "Screentone…",
            "New screentone layer",
            "Pose the mannequin…",
            "Make smart layer",
            "Thick paint (oils)",
            "Normal map…",
            "New live copy",
            "Motion keys…",
            "Ink over the rough",
            "Put the rough back",
            "Convert to line layer…",
            "New line layer",
            "Manga panels…",
            "Add shadow layer",
            "Add highlight layer",
            "New group",
            "Leave group",
            "Reference",
            "Stage",
            "Colour label",
            "Animate title…",
            "New next-stage layer from this",
        ],
    ),
    (
        "group",
        &[
            "Rename…",
            "Move group up",
            "Move group down",
            "Ungroup",
            "Merge group",
            crate::shell::panel::GROUP_BLEND_ITEM,
            "Colour label…",
            "Delete group",
        ],
    ),
    (
        "colour",
        &[
            "Make it the colour you’re painting with",
            "Rename…",
            "Copy hex code",
            crate::shell::panel::EVERYWHERE_ITEM,
            "Delete",
        ],
    ),
    (
        "palette",
        &[
            "Add the colour you’re painting with",
            "New palette",
            "Rename palette…",
            "Palette from a picture…",
            crate::shell::panel::VARIANT_ITEM,
            crate::shell::panel::PAL_IMPORT,
            crate::shell::panel::PAL_EXPORT,
            crate::shell::panel::PAL_TO_APP,
            "Delete palette",
            "Add a pack’s palette",
        ],
    ),
    (
        "note",
        &["Reply", "Resolve", "Jump to frame", "Copy link", "Delete"],
    ),
    (
        "stage",
        &[
            "A stage",
            "No stage (every view)",
            "Sort layers into stages",
        ],
    ),
];

/// The tools' settings (the gear on the pill at the canvas's top left): buttons and
/// switches that are features of their own, by tool (`fill`, `wand`).
pub const TOOL_SETTINGS_ITEMS: &[(&str, &[&str])] = &[
    (
        "fill",
        &[
            "Set up colour layers",
            "Fill all regions",
            "Colour lines from flats",
        ],
    ),
    ("wand", &["Lines from reference"]),
    ("brush", &["Save as a steady preset"]),
];

/// The windows and cards the app opens (by their heading).
pub const WINDOWS: &[&str] = &[
    "Colour labels",
    "Animate title",
    "Frame rate changed",
    "Hand off to an editor",
    "Camera shake",
    "Record sound",
    "Particles",
    "Webtoon strips",
    "Game sprite",
    "Print",
    "Find references",
    "Shot board",
    "Walk cycle",
    "Check fills",
    "Colour script",
    "Light and shadow",
    "Track a point",
    "Pencil test",
    "Animated clips",
    "Reference video",
    "Sound mixer",
    "Paper animation",
    "Storyboard",
    "Batch export",
    "Re-time",
    "Timing chart",
    "Timesheets",
    "New project",
    "Settings",
    "About Krayumi",
    "Versions",
    "Project settings",
    "Canvas size",
    "Layer style",
    "Fill layer",
    "Gradient",
    "Refine edge",
    "Stroke selection",
    "Align and distribute",
    "Gamut mask",
    "Image hose",
    "Screentone",
    "Shape",
    "Scenes and cuts",
    "Brush creator",
    "Export",
    "A film of the drawing",
    "Actions",
    "Layer comps",
    "Artboards",
    "Navigator",
    "Moodboard",
    "Notes",
    "3D model",
    "Pose mannequin",
    "3D scene",
    "Colorize mask",
    "Motion keys",
    "Adjustments",
    "Lip-sync",
    "Bones",
    "Replay",
    "For games and the web",
    "Redraw at a higher resolution",
    "Drawing library",
    "Line weight",
    "Drills",
    "Drill",
    "Coach me",
    "Coach",
    "Manga panels",
    "Convert to line layer",
    "Find beats",
    "Animation coach",
    "Draw together",
    "Pen test",
    "Timelapse player",
    "Bug report",
];

/// Everything the app offers that needs help, from its own tables.
pub fn offered() -> BTreeSet<Offer> {
    use crate::shell::{dialogs, header, shortcuts, tools};
    let mut set = BTreeSet::new();
    for t in tools::ALL_TOOLS {
        let (name, _, _) = tools::tool_info(t);
        let area = match t {
            crate::state::Tool::Select | crate::state::Tool::Wand | crate::state::Tool::Lasso => {
                "selections"
            }
            crate::state::Tool::Transform | crate::state::Tool::Liquify => "transform",
            crate::state::Tool::Text | crate::state::Tool::Shape => "text-shapes",
            crate::state::Tool::Measure => "guides",
            crate::state::Tool::Hand => "view",
            _ => "drawing",
        };
        offer(&mut set, "tool", name, area);
    }
    for (item, _) in header::FILE_ITEMS {
        offer(&mut set, "file", item, "files");
    }
    for (item, _) in header::VIEW_ITEMS {
        offer(&mut set, "view", item, "view");
    }
    for (item, _) in header::HELP_ITEMS {
        offer(&mut set, "help", item, "start");
    }
    for a in shortcuts::ACTIONS {
        offer(&mut set, "key", a.id, "settings");
    }
    for item in CANVAS_ITEMS {
        offer(&mut set, "canvas", item, "view");
    }
    for item in SELECTION_ITEMS {
        offer(&mut set, "selection", item, "selections");
    }
    for item in TIMELINE_ITEMS {
        offer(&mut set, "timeline", item, "animation");
    }
    for (kind, items) in PANEL_MENU_ITEMS {
        let area = match *kind {
            "colour" | "palette" => "colour",
            "note" => "review",
            "stage" => "animation",
            _ => "layers",
        };
        for item in *items {
            offer(&mut set, kind, item, area);
        }
    }
    for (kind, items) in TOOL_SETTINGS_ITEMS {
        let area = match *kind {
            "wand" => "selections",
            "brush" => "drawing",
            _ => "colour",
        };
        for item in *items {
            offer(&mut set, kind, item, area);
        }
    }
    for w in WINDOWS {
        offer(&mut set, "window", w, "files");
    }
    for sec in dialogs::SECTIONS {
        offer(&mut set, "settings", sec, "settings");
    }
    for w in crate::state::Workspace::ALL {
        offer(&mut set, "workspace", w.name(), "view");
        for (tab, _) in crate::shell::panel::tabs_for(w) {
            offer(&mut set, "panel", tab, "start");
        }
    }
    set
}

/// Where an offer is, as the Help card's chips say it (the key as the user set it).
pub fn where_chip(key: &str, keys: &crate::shell::shortcuts::Keymap) -> Option<String> {
    let (kind, label) = key.split_once(':')?;
    let label = label.trim();
    Some(match kind {
        "tool" => format!("Tool rail › {label}"),
        "key" => {
            let k = crate::shell::shortcuts::key_of(keys, label);
            if k.is_empty() {
                return None;
            }
            let what = crate::shell::shortcuts::action(label).map_or(label, |a| a.label);
            format!("{k} · {what}")
        }
        "file" => format!("File › {label}"),
        "view" => format!("View › {label}"),
        "help" => format!("Help › {label}"),
        "canvas" => format!("Right-click the canvas › More › {label}"),
        "selection" => format!("Right-click the selection › {label}"),
        "timeline" => format!("Timeline › right-click a layer › {label}"),
        "layer" => format!("Layer panel › right-click a layer › {label}"),
        "group" => format!("Layer panel › right-click a group › {label}"),
        "colour" => format!("Colour panel › right-click a colour › {label}"),
        "palette" => format!("Colour panel › palette menu › {label}"),
        "note" => format!("Review › right-click a note › {label}"),
        "stage" => format!("Layer panel › a layer's stage › {label}"),
        "fill" => format!("Fill tool › its settings ⚙ › {label}"),
        "wand" => format!("Magic wand › its settings ⚙ › {label}"),
        "brush" => format!("Brush tool › its settings ⚙ › {label}"),
        "settings" => format!("File › Settings… › {label}"),
        "panel" => format!("Panel › {label} tab"),
        "workspace" => format!("Workspace tab › {label}"),
        // (a window: the way to it is another chip)
        "window" => return None,
        _ => label.to_string(),
    })
}

/// The chips for an entry's `where`, in its order, each once.
pub fn where_chips(at: &[String], keys: &crate::shell::shortcuts::Keymap) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for k in at {
        if let Some(c) = where_chip(k, keys)
            && !out.contains(&c)
        {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_help_reads() {
        let c = catalogue();
        assert!(!c.features.is_empty());
        // in the window's order
        let order: Vec<usize> = c
            .features
            .iter()
            .map(|f| AREAS.iter().position(|a| a.0 == f.area).unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
        // an entry's `show` and `demo` are names, `where` keys of what's offered
        let all: BTreeSet<String> = offered().into_iter().map(|o| o.key).collect();
        for f in &c.features {
            for w in &f.at {
                assert!(
                    all.contains(&normalise(w)),
                    "{}: where {w} isn't something the app offers",
                    f.id
                );
            }
        }
    }

    /// Each entry's demo is one the demos file has; every tool's entry has one.
    #[test]
    fn demos_are_there_for_every_tool() {
        let demos = crate::shell::demo::demos();
        for f in &catalogue().features {
            if let Some(d) = &f.demo {
                assert!(demos.contains_key(d), "{}: no demo {d}", f.id);
            }
        }
        for t in crate::shell::tools::ALL_TOOLS {
            let (name, _, _) = crate::shell::tools::tool_info(t);
            let f = catalogue()
                .covering(&format!("tool:{name}"))
                .next()
                .unwrap();
            assert!(f.demo.is_some(), "{}: the tool's entry has no demo", f.id);
        }
    }

    #[test]
    fn mistakes_in_the_help_are_found() {
        let bad = |t: &str| parse(&[("drawing", t)]).err().unwrap_or_default();
        assert!(
            bad("[[feature]]\nid = \"a\"\ntitle = \"A\"\narea = \"colour\"\n").contains("area")
        );
        assert!(
            bad("[[feature]]\nid = \"a\"\ntitle = \"A\"\narea = \"drawing\"\nrelated = [\"b\"]\n")
                .contains("related")
        );
        assert!(bad("[[feature]]\nid = \"a\"\ntitle = \"A\"\narea = \"drawing\"\n[[feature]]\nid = \"a\"\ntitle = \"B\"\narea = \"drawing\"\n").contains("twice"));
        assert!(
            bad("[[feature]]\nid = \"a\"\ntitle = \"A\"\narea = \"drawing\"\nwhat = 1\n")
                .contains("unknown")
        );
        assert_eq!(normalise("layer:Blend mode: Multiply…"), "layer:Blend mode");
        assert_eq!(normalise("layer:Jump to frame 12"), "layer:Jump to frame");
    }

    /// Every tool, menu item, shortcut, window, Settings section, panel section and
    /// workspace has help.
    #[test]
    fn everything_the_app_offers_has_help() {
        let c = catalogue();
        let missing: Vec<String> = offered()
            .into_iter()
            .filter(|o| !c.covers(&o.key))
            .map(|o| o.key)
            .collect();
        assert!(
            missing.is_empty(),
            "no help for {} things (write them in apps/native/help/; \
             `cargo test -p krayumi-native help_stubs -- --ignored --nocapture` prints \
             outlines):\n{}",
            missing.len(),
            missing.join("\n")
        );
    }

    /// Outline entries for what has no help yet, by area (to paste into the area files).
    #[test]
    #[ignore = "a writing aid: prints outlines"]
    fn help_stubs() {
        let c = catalogue();
        let mut by: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for o in offered().into_iter().filter(|o| !c.covers(&o.key)) {
            let (kind, label) = o.key.split_once(':').unwrap();
            let slug: String = label
                .to_lowercase()
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect::<String>()
                .split('-')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            by.entry(o.area).or_default().push(format!(
                "[[feature]]\nid = \"{kind}.{slug}\"\ntitle = \"{}\"\narea = \"{}\"\nwhere = [\"{}\"]\nstub = true\n",
                label.trim_end_matches('…'),
                o.area,
                o.key
            ));
        }
        for (area, list) in by {
            println!("# ---- help/{area}.toml\n{}", list.join("\n"));
        }
    }
}
