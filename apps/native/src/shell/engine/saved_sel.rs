//! Saved selections (Photoshop's Save / Load Selection): the selection kept under a name
//! with the project, soft edges and all, to load again later (replacing the selection).

use data_encoding::BASE64;
use serde_json::{Value, json};

use super::Engine;
use crate::state::State;

/// Most selections a project keeps.
pub const MAX_SAVED: usize = 20;
/// The actions (`… <name>` to load).
pub const SAVE: &str = "Save selection";
pub const LOAD: &str = "Selection: load ";
pub const FORGET: &str = "Selection: forget saved";

/// A selection kept: its name, the canvas size it was made on, a byte a pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedSel {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub mask: Vec<u8>,
}

/// Keep the selection as "Selection n". False with none (or too many kept already).
pub fn save(e: &Engine, s: &mut State) -> bool {
    if !e.painter.has_selection() {
        s.project.note = "Select something first.".into();
        return false;
    }
    if s.selections.len() >= MAX_SAVED {
        s.project.note = format!("A project keeps at most {MAX_SAVED} selections.");
        return false;
    }
    let name = (1..)
        .map(|n| format!("Selection {n}"))
        .find(|n| !s.selections.iter().any(|x| &x.name == n))
        .unwrap_or_default();
    s.project.note = format!("Kept as {name}.");
    s.selections.push(SavedSel {
        name,
        width: e.painter.width(),
        height: e.painter.height(),
        mask: e.painter.selection_mask(),
    });
    s.project.unsaved = true;
    true
}

/// Make the selection the one kept as `name`. False if there's none of that name, or it
/// was made on another canvas size.
pub fn load(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(k) = s.selections.iter().find(|x| x.name == name) else {
        return false;
    };
    if (k.width, k.height) != (e.painter.width(), e.painter.height())
        || !e.painter.restore_selection(&k.mask)
    {
        s.project.note = format!("{name} was made on another canvas size.");
        return false;
    }
    true
}

/// The selections as the file keeps them (`extra.selections`): each mask deflated, base64.
pub fn to_json(list: &[SavedSel]) -> Value {
    Value::Array(
        list.iter()
            .map(|k| {
                let z = miniz_oxide::deflate::compress_to_vec(&k.mask, 6);
                json!({
                    "name": k.name,
                    "width": k.width,
                    "height": k.height,
                    "mask": BASE64.encode(&z),
                })
            })
            .collect(),
    )
}

/// The selections read from the file; damaged ones are left out.
pub fn from_json(v: Option<&Value>) -> Vec<SavedSel> {
    let Some(list) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|k| {
            let width = u32::try_from(k.get("width")?.as_u64()?).ok()?;
            let height = u32::try_from(k.get("height")?.as_u64()?).ok()?;
            let n = (width as usize).checked_mul(height as usize)?;
            if n == 0 || n > 1 << 28 {
                return None;
            }
            let z = BASE64.decode(k.get("mask")?.as_str()?.as_bytes()).ok()?;
            let mask = miniz_oxide::inflate::decompress_to_vec_with_limit(&z, n).ok()?;
            let name: String = k.get("name")?.as_str()?.chars().take(60).collect();
            (mask.len() == n).then_some(SavedSel {
                name,
                width,
                height,
                mask,
            })
        })
        .take(MAX_SAVED)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_selections_go_through_the_file() {
        let mut mask = vec![0u8; 40 * 30];
        mask[45] = 255;
        mask[46] = 128;
        let list = vec![SavedSel {
            name: "Face".into(),
            width: 40,
            height: 30,
            mask,
        }];
        let back = from_json(Some(&to_json(&list)));
        assert_eq!(back, list);
        // damaged: wrong size, bad base64, too big
        let v = json!([
            { "name": "a", "width": 2, "height": 2, "mask": BASE64.encode(&miniz_oxide::deflate::compress_to_vec(&[1, 2, 3], 6)) },
            { "name": "b", "width": 2, "height": 2, "mask": "!!" },
            { "name": "c", "width": 100000, "height": 100000, "mask": "" },
        ]);
        assert!(from_json(Some(&v)).is_empty());
    }
}
