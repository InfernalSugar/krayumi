//! Guide sets (Krita's saved assistant sets): the guides as they are (grid, perspective,
//! ruler, symmetry, composition, assistants) kept under a name with the project, to put
//! back with one click (for a scene's perspective used across many drawings).

use serde_json::{Value, json};

use super::Engine;
use super::tools::guides::{Guides, read_guides};
use crate::state::State;

/// Most sets a project keeps.
pub const MAX_SETS: usize = 20;
/// The actions (`… <index>`).
pub const SAVE: &str = "Guides: save set";
pub const LOAD: &str = "Guides: load set ";
pub const DELETE: &str = "Guides: delete set ";

/// A guide set: its name and the guides.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideSet {
    pub name: String,
    pub guides: Guides,
}

/// The guide sets' actions.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == SAVE {
        if s.guide_sets.len() >= MAX_SETS {
            s.project.note = format!("A project keeps at most {MAX_SETS} guide sets.");
            return true;
        }
        let n = (1..)
            .map(|n| format!("Guides {n}"))
            .find(|n| !s.guide_sets.iter().any(|g| &g.name == n))
            .unwrap_or_default();
        s.guide_sets.push(GuideSet {
            name: n.clone(),
            guides: s.tooling.guides.clone(),
        });
        s.project.note = format!("Kept as {n}.");
        s.project.unsaved = true;
    } else if let Some(i) = name
        .strip_prefix(LOAD)
        .and_then(|i| i.parse::<usize>().ok())
    {
        if let Some(g) = s.guide_sets.get(i) {
            s.tooling.guides = g.guides.clone();
            s.tooling.guides_for = (e.painter.width(), e.painter.height());
            super::tools::painter_symmetry(e, s);
        }
    } else if let Some(i) = name
        .strip_prefix(DELETE)
        .and_then(|i| i.parse::<usize>().ok())
    {
        if i < s.guide_sets.len() {
            s.guide_sets.remove(i);
            s.project.unsaved = true;
        }
    } else {
        return false;
    }
    true
}

/// The sets as the file keeps them (`extra.guideSets`).
pub fn to_json(list: &[GuideSet]) -> Value {
    Value::Array(
        list.iter()
            .filter_map(|g| {
                Some(json!({ "name": g.name, "guides": serde_json::to_value(&g.guides).ok()? }))
            })
            .collect(),
    )
}

/// The sets read from the file; damaged ones are left out.
pub fn from_json(v: Option<&Value>) -> Vec<GuideSet> {
    let Some(list) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|g| {
            Some(GuideSet {
                name: g.get("name")?.as_str()?.chars().take(60).collect(),
                guides: read_guides(g.get("guides")?)?,
            })
        })
        .take(MAX_SETS)
        .collect()
}
