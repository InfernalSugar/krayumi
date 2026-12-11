//! Colour labels (S23-T31): a colour per layer and per group, shown on its timeline row and
//! in the layers panel, so a big timeline reads at a glance (the character's rows red, the
//! props' blue, the effects' yellow…). A layer with no label of its own takes its group's.
//!
//! - **Filter:** the timeline and the layers panel show only one label's rows (a view: the
//!   canvas and the document don't change).
//! - **Pick:** every layer with a label picked together, to hide, lock, move or group them.
//! - Each label has a name (its colour's, until it's renamed for the project: "Character").
//!
//! Labels are kept with the project (`extra.layerLabels`, `extra.groupLabels`,
//! `extra.labelNames`) and changing one is an undo step.

use std::collections::BTreeMap;

use crate::state::State;

/// "Label: …" actions.
pub const PREFIX: &str = "Label: ";
/// Opens the Colour labels card (the timeline's Show menu, a layer's menu).
pub const OPEN: &str = "Colour labels…";
pub const CLOSE: &str = "Label: close";
/// "Label: show <n>": only label n's rows (0: every row).
pub const SHOW: &str = "Label: show ";

/// The labels: their colour's name and the colour (sRGB), label 1 first.
pub const LABELS: [(&str, u32); 8] = [
    ("Red", 0xE8492F),
    ("Orange", 0xF28C28),
    ("Yellow", 0xF2C318),
    ("Green", 0x3BB273),
    ("Teal", 0x1FA5A5),
    ("Blue", 0x3D6BFF),
    ("Purple", 0x8B5CF6),
    ("Pink", 0xE85D9E),
];

/// How many labels there are.
pub const COUNT: u8 = LABELS.len() as u8;

/// The longest a label's name may be.
pub const NAME_MOST: usize = 24;

/// Label `n`'s colour (1–8), as the interface draws it.
pub fn colour(n: u8) -> Option<[f32; 4]> {
    let (_, c) = LABELS.get((n as usize).checked_sub(1)?)?;
    Some([
        ((c >> 16) & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        (c & 0xFF) as f32 / 255.0,
        1.0,
    ])
}

/// Label `n`'s name: the project's, else its colour's.
pub fn name(s: &State, n: u8) -> String {
    let Some(i) = (n as usize).checked_sub(1).filter(|i| *i < LABELS.len()) else {
        return "No label".into();
    };
    match s.label_names.get(i).map(|x| x.trim()) {
        Some(x) if !x.is_empty() => x.to_string(),
        _ => LABELS[i].0.to_string(),
    }
}

/// A group's label: its own, else the nearest group round it with one (0: none).
pub fn group_label(s: &State, g: u32) -> u8 {
    let mut at = g;
    let mut seen = 0;
    while at != 0 && seen < 64 {
        if let Some(&n) = s.group_labels.get(&at) {
            return n;
        }
        at = s.groups.iter().find(|x| x.id == at).map_or(0, |x| x.parent);
        seen += 1;
    }
    0
}

/// The label layer `i` (a row of the sheet) shows: its own, else its group's (0: none).
pub fn label_of(s: &State, i: usize) -> u8 {
    let Some(t) = s.sheet.tracks.get(i) else {
        return 0;
    };
    if let Some(&n) = s.labels.get(&t.layer) {
        return n;
    }
    s.layers.get(i).map_or(0, |l| group_label(s, l.group))
}

/// Whether layer row `i` shows while the rows are filtered by label.
pub fn shown(s: &State, i: usize) -> bool {
    s.label_show == 0 || label_of(s, i) == s.label_show
}

/// The rows the timeline and the layers panel show (indices into the sheet), top first.
pub fn shown_rows(s: &State) -> Vec<usize> {
    (0..s.layers.len()).filter(|&i| shown(s, i)).collect()
}

/// How many layers have each label (by what they show: their own or their group's), label 1
/// first.
pub fn counts(s: &State) -> [usize; LABELS.len()] {
    let mut v = [0; LABELS.len()];
    for i in 0..s.layers.len() {
        let n = label_of(s, i);
        if n > 0 {
            v[n as usize - 1] += 1;
        }
    }
    v
}

/// The labels as the project keeps them: layer labels by the file's layer ids, group labels
/// by the file's group ids (the painter's, as groups are saved), and the names.
pub fn to_json(
    s: &State,
    fid: impl Fn(u32) -> Option<u32>,
) -> (
    Option<serde_json::Value>,
    Option<serde_json::Value>,
    Option<serde_json::Value>,
) {
    let layers: serde_json::Map<String, serde_json::Value> = s
        .labels
        .iter()
        .filter_map(|(l, n)| Some((fid(*l)?.to_string(), serde_json::json!(n))))
        .collect();
    let groups: serde_json::Map<String, serde_json::Value> = s
        .group_labels
        .iter()
        .filter(|(g, _)| s.groups.iter().any(|x| x.id == **g))
        .map(|(g, n)| (g.to_string(), serde_json::json!(n)))
        .collect();
    let names = s.label_names.iter().any(|n| !n.trim().is_empty());
    (
        (!layers.is_empty()).then_some(serde_json::Value::Object(layers)),
        (!groups.is_empty()).then_some(serde_json::Value::Object(groups)),
        names.then(|| serde_json::json!(s.label_names)),
    )
}

/// Labels read back: a map of id → label (an id the project hasn't got, or a label out of
/// range, is dropped).
pub fn map_from_json(
    v: Option<&serde_json::Value>,
    id: impl Fn(u32) -> Option<u32>,
) -> BTreeMap<u32, u8> {
    v.and_then(|v| v.as_object())
        .map(|o| {
            o.iter()
                .filter_map(|(k, n)| {
                    let n = n.as_u64().filter(|n| (1..=COUNT as u64).contains(n))? as u8;
                    Some((id(k.parse().ok()?)?, n))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The labels' names read back (eight, each at most [`NAME_MOST`] characters).
pub fn names_from_json(v: Option<&serde_json::Value>) -> Vec<String> {
    let mut names: Vec<String> = v
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .take(LABELS.len())
                .map(|n| n.as_str().unwrap_or("").chars().take(NAME_MOST).collect())
                .collect()
        })
        .unwrap_or_default();
    if names.iter().all(|n: &String| n.trim().is_empty()) {
        names.clear();
    }
    names
}

/// The layers a label change goes to: those picked together, else the active one.
fn targets(s: &State) -> Vec<u32> {
    let picked = crate::shell::panel::picked_layers(s);
    if !picked.is_empty() {
        return picked;
    }
    s.sheet
        .tracks
        .get(s.active_layer)
        .map(|t| vec![t.layer])
        .unwrap_or_default()
}

/// Sets layer `id`'s label (0: none).
fn set(s: &mut State, id: u32, n: u8) {
    if n == 0 || n > COUNT {
        s.labels.remove(&id);
    } else {
        s.labels.insert(id, n);
    }
}

/// With rows filtered: the active layer moved onto a row that shows, when it's left out.
pub fn keep_active_shown(s: &mut State) {
    if shown(s, s.active_layer) {
        return;
    }
    if let Some(&i) = shown_rows(s).first() {
        s.active_layer = i;
    }
}

/// Carries out "Label: …" and opens the card. Whether it was a label action.
pub fn apply(s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.labels_ui = true;
        return true;
    }
    if name == CLOSE {
        s.labels_ui = false;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let w: Vec<&str> = rest.split_whitespace().collect();
    let num = |k: usize| w.get(k).and_then(|v| v.parse::<u32>().ok());
    match w.first().copied() {
        // the active layer (or those picked together)
        Some("set") => {
            let Some(n) = num(1) else { return true };
            for id in targets(s) {
                set(s, id, n.min(COUNT as u32) as u8);
            }
            s.project.unsaved = true;
            keep_active_shown(s);
        }
        Some("layer") => {
            let (Some(id), Some(n)) = (num(1), num(2)) else {
                return true;
            };
            if s.sheet.tracks.iter().any(|t| t.layer == id) {
                set(s, id, n.min(COUNT as u32) as u8);
                s.project.unsaved = true;
                keep_active_shown(s);
            }
        }
        Some("group") => {
            let (Some(g), Some(n)) = (num(1), num(2)) else {
                return true;
            };
            if s.groups.iter().any(|x| x.id == g) {
                if n == 0 || n > COUNT as u32 {
                    s.group_labels.remove(&g);
                } else {
                    s.group_labels.insert(g, n as u8);
                }
                s.project.unsaved = true;
                keep_active_shown(s);
            }
        }
        // the rows shown (0: every one)
        Some("show") => {
            let n = num(1).unwrap_or(0).min(COUNT as u32) as u8;
            s.label_show = n;
            keep_active_shown(s);
        }
        // every layer with the label, picked together
        Some("pick") => {
            let Some(n) = num(1).map(|n| n as u8) else {
                return true;
            };
            let rows: Vec<usize> = (0..s.layers.len())
                .filter(|&i| label_of(s, i) == n)
                .collect();
            s.panel.layer_picks = rows.iter().map(|&i| s.sheet.tracks[i].layer).collect();
            if let Some(&i) = rows.first() {
                s.active_layer = i;
            }
            if rows.is_empty() {
                s.project.note = format!("No layer has the {} label.", self::name(s, n));
            }
        }
        Some("name") => {
            let Some(n) = num(1).filter(|n| (1..=COUNT as u32).contains(n)) else {
                return true;
            };
            let text: String = w[2.min(w.len())..]
                .join(" ")
                .chars()
                .take(NAME_MOST)
                .collect();
            if s.label_names.len() < LABELS.len() {
                s.label_names.resize(LABELS.len(), String::new());
            }
            s.label_names[n as usize - 1] = text;
            if s.label_names.iter().all(|x| x.trim().is_empty()) {
                s.label_names.clear();
            }
            s.project.unsaved = true;
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::Engine;
    use crate::shell::engine::frames;
    use crate::state::Action;

    fn other(e: &mut Engine, s: &mut State, a: &str) {
        e.apply(s, &Action::Other(a.to_string()));
        e.tick(s, std::time::Instant::now());
    }

    /// A 30-layer scene.
    fn thirty() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(64, 64);
        e.tick(&mut s, std::time::Instant::now());
        while s.layers.len() < 30 {
            e.painter.add_layer("Layer");
            frames::sync(&mut e, &mut s);
        }
        e.tick(&mut s, std::time::Instant::now());
        assert!(s.layers.len() >= 30);
        (e, s)
    }

    #[test]
    fn a_thirty_layer_scene_shows_only_the_character_rows() {
        let (mut e, mut s) = thirty();
        let ids: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
        for (k, id) in ids.iter().enumerate() {
            let n = match k % 3 {
                0 => 1,
                1 => 6,
                _ => 3,
            };
            other(&mut e, &mut s, &format!("{PREFIX}layer {id} {n}"));
        }
        other(&mut e, &mut s, &format!("{PREFIX}name 1 Character"));
        assert_eq!(name(&s, 1), "Character");
        assert_eq!(name(&s, 6), "Blue");
        let n = s.layers.len();
        let character = n.div_ceil(3);
        assert_eq!(counts(&s)[0], character);
        other(&mut e, &mut s, &format!("{PREFIX}show 1"));
        let rows = shown_rows(&s);
        assert_eq!(rows.len(), character, "only the character's rows");
        assert!(rows.iter().all(|&i| label_of(&s, i) == 1));
        assert!(
            shown(&s, s.active_layer),
            "the active layer is one that shows"
        );
        // the canvas isn't touched: every layer still shows on it
        assert!(s.layers.iter().all(|l| l.visible));
        // picking by label picks those ten together
        other(&mut e, &mut s, &format!("{PREFIX}pick 1"));
        assert_eq!(crate::shell::panel::picked_layers(&s).len(), character);
        other(&mut e, &mut s, &format!("{PREFIX}show 0"));
        assert_eq!(shown_rows(&s).len(), n);
    }

    #[test]
    fn a_layer_takes_its_groups_label_and_a_change_is_one_undo_step() {
        let (mut e, mut s) = thirty();
        let a = s.sheet.tracks[0].layer;
        let gid = e.painter.add_group(a);
        assert!(gid != 0);
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(s.layers[0].group, gid);
        other(&mut e, &mut s, &format!("{PREFIX}group {gid} 4"));
        assert_eq!(label_of(&s, 0), 4, "from its group");
        other(&mut e, &mut s, &format!("{PREFIX}layer {a} 2"));
        assert_eq!(label_of(&s, 0), 2, "its own comes first");
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(label_of(&s, 0), 4, "undo takes its own away again");
        e.apply(&mut s, &Action::Redo);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(label_of(&s, 0), 2);
    }

    #[test]
    fn labels_and_names_go_round_the_file_format() {
        let mut s = State::demo();
        s.labels.insert(5, 3);
        s.labels.insert(9, 8);
        s.label_names = vec!["Character".into()];
        let (l, g, n) = to_json(&s, |p| Some(p + 100));
        assert!(g.is_none());
        let back = map_from_json(l.as_ref(), |f| Some(f - 100));
        assert_eq!(back, s.labels);
        assert_eq!(names_from_json(n.as_ref()), vec!["Character".to_string()]);
        // out of range dropped
        let bad = serde_json::json!({"1": 0, "2": 9, "3": 4});
        assert_eq!(map_from_json(Some(&bad), Some).len(), 1);
    }
}
