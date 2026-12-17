//! Steady-lines presets (S20-T07): one click sets everything that makes a line steady and
//! clean: Steady lines (the pulled string), the motion filter, Snap to ink and the brush's
//! taper. Three come with the app (Sketch, Line art, Lettering) and you can save your own.
//! A brush remembers the preset last picked for it (Settings `brushSteady`): picking that
//! brush again puts its preset back.

use serde::{Deserialize, Serialize};

use crate::state::{State, Tool};

/// The action that picks a preset by name (`Steady preset: Line art`).
pub const PICK_OP: &str = "Steady preset: ";
/// "Steady hands: <0–1>" (S15-T18): Settings' Steady hands set (0: off).
pub const HANDS_OP: &str = "Steady hands: ";
/// The action that saves the settings as they are as a preset of your own.
pub const SAVE_OP: &str = "Steady preset save";
/// The action that forgets one of your own, by name.
pub const FORGET_OP: &str = "Steady preset forget: ";
/// Your own presets, at most.
pub const MINE_MAX: usize = 12;

/// Everything a preset sets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preset {
    pub name: String,
    /// Steady lines, 0–1
    pub steady: f32,
    /// the motion filter, 0–1
    pub motion: f32,
    /// Snap to ink
    pub ink_snap: bool,
    /// the brush's taper, screen px (0: off)
    pub taper: f32,
}

impl Default for Preset {
    fn default() -> Self {
        Preset {
            name: String::new(),
            steady: 0.0,
            motion: 0.0,
            ink_snap: false,
            taper: 0.0,
        }
    }
}

impl Preset {
    /// Kept to what each setting can be (from a file).
    pub fn fixed(mut self) -> Preset {
        let fin = |v: f32| if v.is_finite() { v } else { 0.0 };
        self.steady = fin(self.steady).clamp(0.0, 1.0);
        self.motion = fin(self.motion).clamp(0.0, 1.0);
        self.taper = fin(self.taper).round().clamp(0.0, 200.0);
        self.name = self.name.trim().chars().take(40).collect();
        self
    }
}

/// The app's own: quick sketching follows the pen; line art is pulled steady, filtered,
/// snapped to the lines it meets and tapered at both ends; lettering is steady with even,
/// blunt ends so letters keep their weight.
pub fn built_in() -> [Preset; 3] {
    [
        Preset {
            name: "Sketch".into(),
            steady: 0.1,
            motion: 0.15,
            ink_snap: false,
            taper: 0.0,
        },
        Preset {
            name: "Line art".into(),
            steady: 0.6,
            motion: 0.5,
            ink_snap: true,
            taper: 30.0,
        },
        Preset {
            name: "Lettering".into(),
            steady: 0.4,
            motion: 0.35,
            ink_snap: false,
            taper: 4.0,
        },
    ]
}

/// Every preset offered: the app's, then yours.
pub fn all(s: &State) -> Vec<Preset> {
    built_in()
        .into_iter()
        .chain(s.settings.steady_presets.iter().cloned())
        .collect()
}

/// The settings as they are now, as a preset (no name).
pub fn current(s: &State) -> Preset {
    Preset {
        name: String::new(),
        steady: s.settings.smoothing.brush,
        motion: s.settings.motion_filter,
        ink_snap: s.settings.ink_snap,
        taper: super::own_taper(s),
    }
}

/// The preset whose settings are the ones in use now, if any.
pub fn matching(s: &State) -> Option<String> {
    let now = current(s);
    all(s).into_iter().find(|p| same(p, &now)).map(|p| p.name)
}

fn same(a: &Preset, b: &Preset) -> bool {
    (a.steady - b.steady).abs() < 0.005
        && (a.motion - b.motion).abs() < 0.005
        && a.ink_snap == b.ink_snap
        && (a.taper - b.taper).abs() < 0.5
}

/// Puts a preset's settings in place, for the Brush and the brush it paints with.
fn put(s: &mut State, p: &Preset) {
    s.settings.smoothing.brush = p.steady;
    s.settings.motion_filter = p.motion;
    s.settings.ink_snap = p.ink_snap;
    let id = s.paint_brush().to_string();
    if p.taper <= 0.0 {
        s.settings.brush_tapers.remove(&id);
    } else {
        s.settings.brush_tapers.insert(id, p.taper);
    }
}

/// Picks the preset named `name` for the brush painting now, and remembers it for that
/// brush. False when there's none of that name.
pub fn pick(s: &mut State, name: &str) -> bool {
    let Some(p) = all(s).into_iter().find(|p| p.name == name) else {
        return false;
    };
    put(s, &p);
    let id = s.paint_brush().to_string();
    s.settings.brush_steady.insert(id.clone(), p.name.clone());
    s.tooling.steady_for = id;
    s.steady_picks += 1;
    true
}

/// Saves the settings as they are as one of yours ("My steady 1", 2…), picked for this
/// brush. Its name, or None when there are already [`MINE_MAX`].
pub fn save(s: &mut State) -> Option<String> {
    if s.settings.steady_presets.len() >= MINE_MAX {
        return None;
    }
    let names: Vec<String> = all(s).into_iter().map(|p| p.name).collect();
    let name = (1..)
        .map(|n| format!("My steady {n}"))
        .find(|n| !names.contains(n))?;
    let mut p = current(s);
    p.name = name.clone();
    s.settings.steady_presets.push(p);
    pick(s, &name);
    Some(name)
}

/// Forgets one of yours (the app's can't be), and every brush's choice of it.
pub fn forget(s: &mut State, name: &str) {
    s.settings.steady_presets.retain(|p| p.name != name);
    s.settings.brush_steady.retain(|_, n| n != name);
}

/// Every frame: when the Brush paints with another brush than last time, that brush's
/// own preset comes back (a brush with none keeps the settings as they are).
pub fn follow(s: &mut State) {
    if s.tool != Tool::Brush {
        return;
    }
    let id = s.paint_brush();
    if s.tooling.steady_for == id {
        return;
    }
    let id = id.to_string();
    s.tooling.steady_for = id.clone();
    let Some(name) = s.settings.brush_steady.get(&id).cloned() else {
        return;
    };
    if let Some(p) = all(s).into_iter().find(|p| p.name == name) {
        put(s, &p);
    }
}

/// The preset actions (`Steady preset: …`, save, forget); false when `name` isn't one.
pub fn act(s: &mut State, name: &str) -> bool {
    if name == SAVE_OP {
        s.project.note = match save(s) {
            Some(n) => format!("Saved as {n}."),
            None => format!("You have {MINE_MAX} presets already: forget one first."),
        };
        true
    } else if let Some(n) = name.strip_prefix(FORGET_OP) {
        forget(s, n.trim());
        true
    } else if let Some(n) = name.strip_prefix(PICK_OP) {
        let n = n.trim();
        if !pick(s, n) {
            s.project.note = format!("There's no steady preset called {n}.");
        }
        true
    } else if let Some(v) = name.strip_prefix(HANDS_OP) {
        if let Ok(v) = v.trim().parse::<f32>()
            && v.is_finite()
        {
            s.settings.steady_hands = v.clamp(0.0, 1.0);
        }
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G_NIB: &str = "aotz-007-ink-gpen";

    fn state() -> State {
        let mut s = State::demo();
        s.tool = Tool::Brush;
        s
    }

    #[test]
    fn line_art_sets_everything_in_one_click() {
        let mut s = state();
        s.brush_id = G_NIB.into();
        assert!(act(&mut s, "Steady preset: Line art"));
        assert_eq!(s.settings.smoothing.brush, 0.6);
        assert_eq!(s.settings.motion_filter, 0.5);
        assert!(s.settings.ink_snap);
        assert_eq!(super::super::own_taper(&s), 30.0);
        assert_eq!(matching(&s).as_deref(), Some("Line art"));
        assert_eq!(s.settings.brush_steady.get(G_NIB).unwrap(), "Line art");
        // and Sketch takes them all back off
        assert!(act(&mut s, "Steady preset: Sketch"));
        assert!(!s.settings.ink_snap);
        assert_eq!(super::super::own_taper(&s), 0.0);
        assert_eq!(matching(&s).as_deref(), Some("Sketch"));
    }

    #[test]
    fn each_brush_keeps_its_own_preset() {
        let mut s = state();
        s.brush_id = G_NIB.into();
        follow(&mut s);
        pick(&mut s, "Line art");
        s.brush_id = "aotz-001-sketch".into();
        follow(&mut s);
        pick(&mut s, "Sketch");
        assert_eq!(s.settings.smoothing.brush, 0.1);
        // back to the G nib: Line art comes back with it
        s.brush_id = G_NIB.into();
        follow(&mut s);
        assert_eq!(s.settings.smoothing.brush, 0.6);
        assert!(s.settings.ink_snap);
        // a brush with no preset of its own keeps the settings as they are
        s.brush_id = "aotz-005-ink".into();
        follow(&mut s);
        assert_eq!(s.settings.smoothing.brush, 0.6);
    }

    #[test]
    fn your_own_presets_are_saved_picked_and_forgotten() {
        let mut s = state();
        s.settings.smoothing.brush = 0.8;
        s.settings.motion_filter = 0.2;
        assert!(act(&mut s, SAVE_OP));
        assert_eq!(s.settings.steady_presets.len(), 1);
        assert_eq!(s.settings.steady_presets[0].name, "My steady 1");
        assert_eq!(matching(&s).as_deref(), Some("My steady 1"));
        pick(&mut s, "Sketch");
        assert!(pick(&mut s, "My steady 1"));
        assert_eq!(s.settings.smoothing.brush, 0.8);
        // it goes through the settings file
        let text = serde_json::to_string(&s.settings).unwrap();
        let back: crate::settings::Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.steady_presets, s.settings.steady_presets);
        assert_eq!(back.brush_steady, s.settings.brush_steady);
        act(&mut s, "Steady preset forget: My steady 1");
        assert!(s.settings.steady_presets.is_empty());
        assert!(s.settings.brush_steady.values().all(|n| n != "My steady 1"));
        assert!(!pick(&mut s, "My steady 1"));
    }

    #[test]
    fn odd_presets_from_a_file_are_kept_in_range() {
        let p: Preset =
            serde_json::from_str(r#"{"name":"  x  ","steady":9,"motion":-1,"taper":1e9}"#).unwrap();
        let p = p.fixed();
        assert_eq!((p.steady, p.motion, p.taper), (1.0, 0.0, 200.0));
        assert_eq!(p.name, "x");
    }
}
