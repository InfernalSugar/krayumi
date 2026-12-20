//! Keyboard shortcuts the user can change (the current app's `shortcuts.ts`): each action, its
//! key, and the keymap kept in Settings (`keys`, by the current app's action ids, so a file
//! from either app reads the same).
//!
//! The app's own handlers listen for each action's usual key. A changed keymap works as a
//! layer in front of them ([`translate`]): a key the user gave an action is turned into
//! the key its handler listens for, and an action's usual key, given away, does nothing.
//!
//! A key is written like "Ctrl+Shift+Z": the modifiers in a fixed order (Ctrl, Alt, Shift),
//! then the key itself.

use std::collections::BTreeMap;

/// What an action's handler listens for: a keysym name and its modifiers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emit {
    pub name: &'static str,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// An action that has a key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shortcut {
    /// the current app's id (native-only actions have their own)
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    /// the key it starts with
    pub key: &'static str,
    pub emit: Emit,
}

const fn k(name: &'static str) -> Emit {
    Emit {
        name,
        ctrl: false,
        shift: false,
        alt: false,
    }
}
const fn ctrl(name: &'static str) -> Emit {
    Emit {
        ctrl: true,
        ..k(name)
    }
}
const fn ctrl_shift(name: &'static str) -> Emit {
    Emit {
        ctrl: true,
        shift: true,
        ..k(name)
    }
}
const fn shift(name: &'static str) -> Emit {
    Emit {
        shift: true,
        ..k(name)
    }
}
const fn alt(name: &'static str) -> Emit {
    Emit {
        alt: true,
        ..k(name)
    }
}

const fn a(
    id: &'static str,
    label: &'static str,
    group: &'static str,
    key: &'static str,
    emit: Emit,
) -> Shortcut {
    Shortcut {
        id,
        label,
        group,
        key,
        emit,
    }
}

/// The turn key's usual key: held, a drag turns the view smoothly (the window's loop
/// watches it; a key set for it in Settings comes through as this).
pub const TURN_KEY: &str = "d";

/// The groups, in order.
pub const GROUPS: [&str; 7] = [
    "Tools",
    "Brush",
    "Edit",
    "Selection",
    "View",
    "Animation",
    "File",
];

/// Every action with a key, as the current app lists them (and this app's own: the Shape
/// tool, New, Import, Settings, Quit, Full screen).
pub const ACTIONS: &[Shortcut] = &[
    a("brush", "Brush", "Tools", "B", k("b")),
    a("eraser", "Eraser", "Tools", "E", k("e")),
    a("picker", "Eyedropper", "Tools", "I", k("i")),
    a(
        "pick-screen",
        "Pick a colour from the screen",
        "Tools",
        "Shift+I",
        shift("i"),
    ),
    a("fill", "Fill", "Tools", "G", k("g")),
    a(
        "previous-colour",
        "Swap to the previous colour",
        "Brush",
        "X",
        k("x"),
    ),
    a("lasso-fill", "Lasso fill", "Tools", "F", k("f")),
    a("smudge", "Smudge", "Tools", "S", k("s")),
    a("clone", "Clone / heal", "Tools", "J", k("j")),
    a("pen", "Pen tool", "Tools", "P", k("p")),
    a("transform", "Transform", "Tools", "V", k("v")),
    a("liquify", "Liquify", "Tools", "K", k("k")),
    a("select-rect", "Rectangle select", "Tools", "M", k("m")),
    a("select-lasso", "Lasso select", "Tools", "L", k("l")),
    a("select-wand", "Magic wand", "Tools", "W", k("w")),
    a("gradient", "Gradient", "Tools", "Shift+G", shift("g")),
    a("text", "Text", "Tools", "T", k("t")),
    a("lines", "Vector select", "Tools", "Shift+V", shift("v")),
    a("measure", "Measure", "Tools", "Shift+U", shift("u")),
    a("shape", "Shape", "Tools", "U", k("u")),
    a("smaller", "Smaller brush", "Brush", "[", k("bracketleft")),
    a("bigger", "Bigger brush", "Brush", "]", k("bracketright")),
    a(
        "undo",
        "Undo (hold: keeps undoing)",
        "Edit",
        "Ctrl+Z",
        ctrl("z"),
    ),
    a("redo", "Redo", "Edit", "Ctrl+Shift+Z", ctrl_shift("z")),
    a("copy", "Copy", "Edit", "Ctrl+C", ctrl("c")),
    a(
        "copy-canvas",
        "Copy canvas (the whole picture, for other apps)",
        "Edit",
        "Ctrl+Shift+C",
        ctrl_shift("c"),
    ),
    a("cut", "Cut", "Edit", "Ctrl+X", ctrl("x")),
    a(
        "copy-to-layer",
        "Copy to a new layer",
        "Edit",
        "Ctrl+J",
        ctrl("j"),
    ),
    a("select-all", "Select all", "Selection", "Ctrl+A", ctrl("a")),
    a("deselect", "Deselect", "Selection", "Ctrl+D", ctrl("d")),
    a("crop", "Crop on the canvas", "Edit", "Shift+C", shift("c")),
    a(
        "reselect",
        "Reselect (the last selection back)",
        "Selection",
        "Ctrl+Shift+D",
        ctrl_shift("d"),
    ),
    a("quick-mask", "Quick mask", "Selection", "Q", k("q")),
    a(
        "snap-last-stroke",
        "Snap the last stroke to a shape",
        "Brush",
        "Shift+Q",
        shift("q"),
    ),
    a(
        "invert-selection",
        "Invert the selection",
        "Selection",
        "Ctrl+Shift+I",
        ctrl_shift("i"),
    ),
    a(
        "clear-selected",
        "Clear what's selected",
        "Selection",
        "Delete",
        k("Delete"),
    ),
    a("zoom-in", "Zoom in", "View", "=", k("equal")),
    a("zoom-out", "Zoom out", "View", "-", k("minus")),
    a("fit", "Fit the canvas", "View", "0", k("0")),
    a("actual-size", "Actual size", "View", "1", k("1")),
    a("rotate-left", "Rotate left", "View", "4", k("4")),
    a("rotate-right", "Rotate right", "View", "6", k("6")),
    a("rotate-reset", "Straighten the view", "View", "5", k("5")),
    a(
        "turn-view",
        "Turn the view: hold and drag (mouse or pen)",
        "View",
        "D",
        k(TURN_KEY),
    ),
    a("mirror", "Mirror the view", "View", "H", k("h")),
    a(
        "grey-view",
        "Grayscale view (on / off)",
        "View",
        "Ctrl+Y",
        ctrl("y"),
    ),
    a(
        "reference",
        "Reference pictures (show / hide)",
        "View",
        "Alt+R",
        alt("r"),
    ),
    a("full-screen", "Full screen", "View", "F11", k("F11")),
    a(
        "command-palette",
        "Command palette: type any action",
        "View",
        "Ctrl+Space",
        ctrl("space"),
    ),
    a(
        "check",
        "Drawing review",
        "View",
        "Ctrl+Shift+K",
        ctrl_shift("k"),
    ),
    a("prev-frame", "Previous frame", "Animation", ",", k("Left")),
    a("next-frame", "Next frame", "Animation", ".", k("Right")),
    a(
        "new-drawing",
        "New drawing after this one",
        "Animation",
        "N",
        k("n"),
    ),
    a(
        "insert-key",
        "Insert a keyframe (a copy of the drawing)",
        "Animation",
        "F6",
        k("F6"),
    ),
    a(
        "insert-blank-key",
        "Insert a blank keyframe",
        "Animation",
        "F7",
        k("F7"),
    ),
    a(
        "extend-frame",
        "Extend the frame (hold one longer)",
        "Animation",
        "F5",
        k("F5"),
    ),
    a(
        "remove-frame",
        "Remove a frame",
        "Animation",
        "Shift+F5",
        shift("F5"),
    ),
    a(
        "remove-key",
        "Remove the keyframe",
        "Animation",
        "Shift+F6",
        shift("F6"),
    ),
    a(
        "mark-kind",
        "Mark the drawing: key, breakdown, in-between",
        "Animation",
        "Shift+K",
        shift("k"),
    ),
    a(
        "flip",
        "Flip the drawings around this one (hold)",
        "Animation",
        "R",
        k("r"),
    ),
    a(
        "flip-keys",
        "Flip the keys and breakdowns (hold)",
        "Animation",
        "Shift+R",
        shift("r"),
    ),
    a(
        "add-marker",
        "Marker on this frame (tap while playing)",
        "Animation",
        "Shift+M",
        shift("m"),
    ),
    a(
        "set-in",
        "Loop from this frame",
        "Animation",
        "Alt+I",
        alt("i"),
    ),
    a(
        "set-out",
        "Loop to this frame",
        "Animation",
        "Alt+O",
        alt("o"),
    ),
    a("copy-frames", "Copy frames", "Animation", "Alt+C", alt("c")),
    a(
        "paste-frames",
        "Paste frames",
        "Animation",
        "Alt+V",
        alt("v"),
    ),
    a(
        "duplicate-frames",
        "Duplicate frames (as new drawings)",
        "Animation",
        "Shift+D",
        shift("d"),
    ),
    a(
        "play",
        "Play / stop",
        "Animation",
        "Shift+Space",
        shift("space"),
    ),
    a("onion", "Onion skin on / off", "Animation", "O", k("o")),
    a(
        "pin-frame",
        "Pin this frame to the light table",
        "Animation",
        "Shift+O",
        shift("o"),
    ),
    a("new", "New project…", "File", "Ctrl+N", ctrl("n")),
    a("open", "Open…", "File", "Ctrl+O", ctrl("o")),
    a("save", "Save", "File", "Ctrl+S", ctrl("s")),
    a(
        "save-as",
        "Save as…",
        "File",
        "Ctrl+Shift+S",
        ctrl_shift("s"),
    ),
    a("import", "Import…", "File", "Ctrl+I", ctrl("i")),
    a("settings", "Settings", "File", "Ctrl+,", ctrl("comma")),
    a("quit", "Quit", "File", "Ctrl+Q", ctrl("q")),
    a("new-tab", "New tab", "File", "Ctrl+T", ctrl("t")),
    a("close-tab", "Close tab", "File", "Ctrl+W", ctrl("w")),
];

pub type Keymap = BTreeMap<String, String>;

/// Every action's usual key.
pub fn defaults() -> Keymap {
    ACTIONS
        .iter()
        .map(|a| (a.id.to_string(), a.key.to_string()))
        .collect()
}

/// A kept keymap filled in with the usual keys for anything missing or broken (the current
/// app's `loadKeymap`). Keys of actions this app doesn't have are kept as they are (the
/// current app's own).
pub fn clean(saved: &Keymap) -> Keymap {
    let mut out = defaults();
    for (id, v) in saved {
        if !v.is_empty() && v.len() < 40 {
            out.insert(id.clone(), v.clone());
        }
    }
    out
}

/// An action by id.
pub fn action(id: &str) -> Option<&'static Shortcut> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// The key an action has now.
pub fn key_of<'a>(map: &'a Keymap, id: &str) -> &'a str {
    map.get(id)
        .map(String::as_str)
        .or_else(|| action(id).map(|a| a.key))
        .unwrap_or("")
}

/// The key a keysym (with its modifiers) stands for ("Ctrl+Shift+Z"), as the current app
/// writes it; None for a modifier alone and the keys the app keeps (Escape, Enter, Tab, and
/// Space on its own: it moves the view).
pub fn combo_of(name: &str, ctrl: bool, shift: bool, alt: bool) -> Option<String> {
    let key: String = match name {
        "Control_L" | "Control_R" | "Shift_L" | "Shift_R" | "Alt_L" | "Alt_R" | "Super_L"
        | "Super_R" | "Meta_L" | "Meta_R" | "ISO_Level3_Shift" | "Caps_Lock" | "Num_Lock"
        | "Escape" | "Return" | "KP_Enter" | "Tab" | "ISO_Left_Tab" => return None,
        "space" | "KP_Space" if !(ctrl || shift || alt) => return None,
        "space" | "KP_Space" => "Space".into(),
        "BackSpace" => "Backspace".into(),
        "Delete" | "KP_Delete" => "Delete".into(),
        "Left" | "KP_Left" => "ArrowLeft".into(),
        "Right" | "KP_Right" => "ArrowRight".into(),
        "Up" | "KP_Up" => "ArrowUp".into(),
        "Down" | "KP_Down" => "ArrowDown".into(),
        "Page_Up" | "KP_Page_Up" | "Prior" => "PageUp".into(),
        "Page_Down" | "KP_Page_Down" | "Next" => "PageDown".into(),
        "Home" | "KP_Home" => "Home".into(),
        "End" | "KP_End" => "End".into(),
        "Insert" | "KP_Insert" => "Insert".into(),
        // (Shift changes the character on some keys: the plain one, "Shift+[", not "{")
        "bracketleft" | "braceleft" => "[".into(),
        "bracketright" | "braceright" => "]".into(),
        "comma" | "less" => ",".into(),
        "period" | "greater" => ".".into(),
        "equal" | "plus" | "KP_Add" => "=".into(),
        "minus" | "underscore" | "KP_Subtract" => "-".into(),
        "slash" | "question" | "KP_Divide" => "/".into(),
        "semicolon" | "colon" => ";".into(),
        "apostrophe" | "quotedbl" => "'".into(),
        "grave" | "asciitilde" => "`".into(),
        "backslash" | "bar" => "\\".into(),
        "KP_Multiply" | "asterisk" => "*".into(),
        "exclam" => "!".into(),
        "at" => "@".into(),
        "numbersign" => "#".into(),
        "dollar" => "$".into(),
        "percent" => "%".into(),
        "asciicircum" => "^".into(),
        "ampersand" => "&".into(),
        "parenleft" => "(".into(),
        "parenright" => ")".into(),
        n if n.len() == 4 && n.starts_with("KP_") && n.as_bytes()[3].is_ascii_digit() => {
            n[3..].into()
        }
        n if n.chars().count() == 1 => n.to_uppercase(),
        n => n.into(),
    };
    let mut out = String::new();
    if ctrl {
        out.push_str("Ctrl+");
    }
    if alt {
        out.push_str("Alt+");
    }
    if shift {
        out.push_str("Shift+");
    }
    out.push_str(&key);
    Some(out)
}

/// What a key does to the shortcuts.
#[derive(Debug, Clone, PartialEq)]
pub enum Translated {
    /// as it is
    Pass,
    /// nothing: its action has another key now
    Swallow,
    /// as this key (the one its action's handler listens for)
    Emit(Emit),
}

/// A key pressed (or let go), through the keymap: a key given to an action becomes the key
/// that action's handler listens for; an action's usual key, given away and not taken by
/// another, does nothing; any other key is left as it is.
pub fn translate(map: &Keymap, name: &str, ctrl: bool, shift: bool, alt: bool) -> Translated {
    let Some(combo) = combo_of(name, ctrl, shift, alt) else {
        return Translated::Pass;
    };
    if let Some(a) = ACTIONS.iter().find(|a| key_of(map, a.id) == combo) {
        let e = a.emit;
        // (the key its handler listens for already)
        let same =
            e.name.eq_ignore_ascii_case(name) && e.ctrl == ctrl && e.shift == shift && e.alt == alt;
        return if same {
            Translated::Pass
        } else {
            Translated::Emit(e)
        };
    }
    if ACTIONS
        .iter()
        .any(|a| a.key == combo && key_of(map, a.id) != a.key)
    {
        return Translated::Swallow;
    }
    Translated::Pass
}

/// Where a key from the window goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Routed {
    /// on, as it is
    Same,
    /// on, as this key
    As(Emit),
    /// nowhere (taken by Settings, or a usual key given away)
    Gone,
}

/// A key from the window (pressed or let go), before the interface has it: while Settings
/// waits for a shortcut's new key it goes there as it is; otherwise through the keymap
/// (not while typing: in a field, or text on the canvas).
pub fn route(
    s: &mut crate::state::State,
    typing: bool,
    name: &str,
    pressed: bool,
    (ctrl, shift, alt): (bool, bool, bool),
) -> Routed {
    if s.dialogs.settings.capturing.is_some() {
        if pressed {
            s.dialogs.settings.pressed = Some((name.to_string(), ctrl, shift, alt));
        }
        return Routed::Gone;
    }
    // an action waiting for its key (File › Actions…) has it as it is
    if s.actions_key.is_some() {
        if pressed {
            s.actions_key_pressed = Some((name.to_string(), ctrl, shift, alt));
        }
        return Routed::Gone;
    }
    if typing || s.tooling.text.is_some() {
        return Routed::Same;
    }
    // a key given to a recorded action plays it on the layer (#404), once while held
    if !pressed && s.actions_key_held.as_deref() == Some(name) {
        s.actions_key_held = None;
        return Routed::Gone;
    }
    if let Some(combo) = combo_of(name, ctrl, shift, alt)
        && let Some(i) = crate::shell::engine::actions::by_key(&s.settings.actions, &combo)
    {
        if pressed && s.actions_key_held.as_deref() != Some(name) {
            s.actions_key_held = Some(name.to_string());
            s.actions.push(crate::state::Action::Other(format!(
                "{}{i}",
                crate::shell::engine::actions::PLAY
            )));
            crate::shell::tour::did(s, "actions:key");
        }
        return Routed::Gone;
    }
    // (a shortcut pressed: practice checks it)
    if pressed
        && let Some(combo) = combo_of(name, ctrl, shift, alt)
        && let Some(a) = ACTIONS
            .iter()
            .find(|a| key_of(&s.settings.keys, a.id) == combo)
    {
        crate::shell::tour::did(s, format!("key:{}", a.id));
    }
    match translate(&s.settings.keys, name, ctrl, shift, alt) {
        Translated::Pass => Routed::Same,
        Translated::Swallow => Routed::Gone,
        Translated::Emit(e) => Routed::As(e),
    }
}

/// Keys the app keeps for itself (not in the list, so not given): what each does (the
/// current app's `keptFor`).
pub fn kept_for(combo: &str) -> Option<&'static str> {
    match combo {
        "Ctrl+V" => Some("pasting"),
        "Ctrl+Shift+V" => Some("pasting in place"),
        "Backspace" => Some("the pen path (it takes back the last point)"),
        "ArrowLeft" | "ArrowRight" => Some("stepping through the frames"),
        _ => None,
    }
}

/// The actions another action's key would clash with.
pub fn clashes(map: &Keymap, id: &str, combo: &str) -> Vec<&'static str> {
    ACTIONS
        .iter()
        .filter(|a| a.id != id && key_of(map, a.id) == combo)
        .map(|a| a.id)
        .collect()
}

#[cfg(test)]
mod tests {
    /// docs/app/KEYBOARD.md lists every shortcut with the key it starts with (made from
    /// [`ACTIONS`]: a new or changed one must be added there too).
    #[test]
    fn the_keyboard_map_lists_every_shortcut() {
        let doc = include_str!("../../../../docs/app/KEYBOARD.md");
        let mut missing = Vec::new();
        for a in ACTIONS {
            let row = format!("| {} | `{}` |", a.label, a.key.replace('|', "\\|"));
            if !doc.contains(&row) {
                missing.push(row);
            }
        }
        assert!(
            missing.is_empty(),
            "add these rows to docs/app/KEYBOARD.md:\n{}",
            missing.join("\n")
        );
    }

    use super::*;

    #[test]
    fn keys_are_written_as_the_current_app_writes_them() {
        assert_eq!(combo_of("z", true, true, false).unwrap(), "Ctrl+Shift+Z");
        assert_eq!(combo_of("Z", true, true, false).unwrap(), "Ctrl+Shift+Z");
        assert_eq!(
            combo_of("braceleft", false, true, false).unwrap(),
            "Shift+["
        );
        assert_eq!(combo_of("comma", false, false, false).unwrap(), ",");
        assert_eq!(combo_of("KP_4", false, false, false).unwrap(), "4");
        assert_eq!(combo_of("u", true, false, true).unwrap(), "Ctrl+Alt+U");
        assert_eq!(
            combo_of("space", false, true, false).unwrap(),
            "Shift+Space"
        );
        assert_eq!(combo_of("space", false, false, false), None);
        assert_eq!(combo_of("Shift_L", false, true, false), None);
        assert_eq!(combo_of("Escape", false, false, false), None);
        // every usual key is one a key can be written as
        let ids: std::collections::HashSet<_> = ACTIONS.iter().map(|a| a.id).collect();
        assert_eq!(ids.len(), ACTIONS.len(), "ids are each once");
        let keys: std::collections::HashSet<_> = ACTIONS.iter().map(|a| a.key).collect();
        assert_eq!(keys.len(), ACTIONS.len(), "no two actions start on one key");
        for a in ACTIONS {
            let e = a.emit;
            assert_eq!(
                combo_of(e.name, e.ctrl, e.shift, e.alt).as_deref(),
                Some(if a.id == "prev-frame" {
                    "ArrowLeft"
                } else if a.id == "next-frame" {
                    "ArrowRight"
                } else {
                    a.key
                }),
                "{}",
                a.id
            );
        }
    }

    #[test]
    fn an_action_key_plays_it_once_while_held_and_is_caught_while_set() {
        use crate::shell::engine::actions::{PLAY, SavedAction};
        use crate::state::{Action, State};
        let mut s = State::demo();
        s.settings.actions = vec![SavedAction {
            name: "Grade".into(),
            key: "Ctrl+Alt+1".into(),
            ..Default::default()
        }];
        let plays = |s: &State| {
            s.actions
                .iter()
                .filter(|a| matches!(a, Action::Other(x) if *x == format!("{PLAY}0")))
                .count()
        };
        let m = (true, false, true);
        assert_eq!(route(&mut s, false, "1", true, m), Routed::Gone);
        // held (the key repeats): played once
        assert_eq!(route(&mut s, false, "1", true, m), Routed::Gone);
        assert_eq!(plays(&s), 1);
        // let go (Ctrl already up): gone too, and it plays again next time
        assert_eq!(
            route(&mut s, false, "1", false, (false, false, true)),
            Routed::Gone
        );
        assert_eq!(route(&mut s, false, "1", true, m), Routed::Gone);
        assert_eq!(plays(&s), 2);
        // while typing, the key types
        assert_eq!(route(&mut s, true, "1", true, m), Routed::Same);
        // an action waiting for its key gets it, and nothing plays
        s.actions_key = Some(0);
        assert_eq!(route(&mut s, false, "2", true, m), Routed::Gone);
        assert_eq!(
            s.actions_key_pressed,
            Some(("2".to_string(), true, false, true))
        );
        assert_eq!(plays(&s), 2);
    }

    #[test]
    fn the_usual_keys_pass_and_changed_ones_turn_into_them() {
        let mut map = defaults();
        assert_eq!(translate(&map, "b", false, false, false), Translated::Pass);
        assert_eq!(translate(&map, "x", false, false, false), Translated::Pass);
        // ',' is the previous frame: as the arrow its handler listens for
        assert_eq!(
            translate(&map, "comma", false, false, false),
            Translated::Emit(k("Left"))
        );
        // the Brush on Y: Y is B now, and B does nothing
        map.insert("brush".into(), "Y".into());
        assert_eq!(
            translate(&map, "y", false, false, false),
            Translated::Emit(k("b"))
        );
        assert_eq!(
            translate(&map, "b", false, false, false),
            Translated::Swallow
        );
        // swapped with the Eraser: each key the other's
        map.insert("brush".into(), "E".into());
        map.insert("eraser".into(), "B".into());
        assert_eq!(
            translate(&map, "e", false, false, false),
            Translated::Emit(k("b"))
        );
        assert_eq!(
            translate(&map, "b", false, false, false),
            Translated::Emit(k("e"))
        );
        // Undo on Ctrl+Alt+Z
        map.insert("undo".into(), "Ctrl+Alt+Z".into());
        assert_eq!(
            translate(&map, "z", true, false, true),
            Translated::Emit(ctrl("z"))
        );
        assert_eq!(
            translate(&map, "z", true, false, false),
            Translated::Swallow
        );
    }

    #[test]
    fn a_kept_keymap_is_filled_in() {
        let mut saved = Keymap::new();
        saved.insert("brush".into(), "Y".into());
        saved.insert("eraser".into(), String::new());
        saved.insert("set-in".into(), "Alt+I".into());
        let m = clean(&saved);
        assert_eq!(m["brush"], "Y");
        assert_eq!(m["eraser"], "E", "a broken one: the usual key");
        assert_eq!(m["set-in"], "Alt+I", "the current app's own are kept");
        assert_eq!(m["undo"], "Ctrl+Z");
        assert_eq!(clashes(&m, "eraser", "Y"), ["brush"]);
    }
}
