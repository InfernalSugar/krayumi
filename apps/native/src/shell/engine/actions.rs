//! Actions (Photoshop's, as the current app's `actions.ts`): the filters and adjustments
//! applied while recording, kept as a named action, played back on the layer (one undo
//! step), or on each of its drawings through the cut (one undo step a drawing).
//!
//! Played on a folder (#404): every picture in it (PNG, JPEG, WebP) opened on its own, the
//! action played on it, and saved under the same name in a "Krayumi actions" folder inside
//! it (the pictures themselves are never changed), on a thread of its own while the app goes
//! on being used.
//!
//! A step is kept as the apps share it: a filter (its kind, four numbers, grey, pattern)
//! or an adjustment (the AdjustSpec JSON, its blur, its recolour).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Engine;
use crate::state::{Action, State};

/// Start recording (the steps go into a new action when it stops).
pub const RECORD: &str = "Actions: record";
/// Stop recording and keep the action.
pub const STOP: &str = "Actions: stop";
/// `Actions: play <n>` plays the n-th action on the layer.
pub const PLAY: &str = "Actions: play ";
/// `Actions: play each <n>` plays it on each of the layer's drawings through the cut.
pub const PLAY_EACH: &str = "Actions: play each ";
/// `Actions: delete <n>`
pub const DELETE: &str = "Actions: delete ";
/// `Actions: on folder <n> <folder>` plays the n-th action on every picture in the folder.
pub const ON_FOLDER: &str = "Actions: on folder ";
/// Where the pictures an action was played on go, inside the folder.
pub const OUT_DIR: &str = "Krayumi actions";
/// The largest picture played on (either side, px).
pub const FOLDER_MAX_SIDE: u32 = 16384;

/// An action being played on a folder (or the last one): how far it got.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FolderRun {
    pub name: String,
    pub done: usize,
    pub total: usize,
    /// the pictures that couldn't be done, and why
    pub failed: Vec<String>,
    pub out: std::path::PathBuf,
    pub finished: bool,
}

/// The folder run going on (or the last one, until its note is shown).
pub static FOLDER: std::sync::Mutex<Option<FolderRun>> = std::sync::Mutex::new(None);

/// The pictures in `dir` an action can be played on, by name.
pub fn pictures_in(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                matches!(
                    x.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "webp"
                )
            })
        })
        .collect();
    v.sort();
    v
}

/// The action played on one picture, saved under its name in `out` (same format).
pub fn play_on_file(
    steps: &[Step],
    src: &std::path::Path,
    out: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let img = image::ImageReader::open(src)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > FOLDER_MAX_SIDE || h > FOLDER_MAX_SIDE {
        return Err(format!("{w}×{h} is too big"));
    }
    let mut e = Engine::new(w, h);
    let a = e.painter.active_layer();
    if !e.painter.replace_layer_rgba(a, img.as_raw(), true) {
        return Err("the picture couldn’t be put on a layer".into());
    }
    play(&mut e, steps);
    let px = e.painter.layer_rgba(a);
    let name = src.file_name().ok_or("no file name")?;
    let to = out.join(name);
    let jpeg = to
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "jpg" | "jpeg"));
    if jpeg {
        let rgb: Vec<u8> = px
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        image::save_buffer(&to, &rgb, w, h, image::ColorType::Rgb8)
    } else {
        image::save_buffer(&to, &px, w, h, image::ColorType::Rgba8)
    }
    .map_err(|e| e.to_string())?;
    Ok(to)
}

/// Plays `action` on every picture in `dir`, one after another, on a thread of its own;
/// [`FOLDER`] says how far it got.
pub fn play_on_folder(action: SavedAction, dir: std::path::PathBuf) -> Result<(), String> {
    if FOLDER
        .lock()
        .ok()
        .is_some_and(|g| g.as_ref().is_some_and(|r| !r.finished))
    {
        return Err("an action is already being played on a folder".into());
    }
    let pics = pictures_in(&dir);
    if pics.is_empty() {
        return Err("there are no PNG, JPEG or WebP pictures in that folder".into());
    }
    let out = dir.join(OUT_DIR);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    if let Ok(mut g) = FOLDER.lock() {
        *g = Some(FolderRun {
            name: action.name.clone(),
            total: pics.len(),
            out: out.clone(),
            ..Default::default()
        });
    }
    std::thread::Builder::new()
        .name("actions-folder".into())
        .spawn(move || {
            for p in pics {
                let r = play_on_file(&action.steps, &p, &out);
                if let Ok(mut g) = FOLDER.lock()
                    && let Some(run) = g.as_mut()
                {
                    run.done += 1;
                    if let Err(err) = r {
                        let n = p
                            .file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        run.failed.push(format!("{n}: {err}"));
                    }
                }
            }
            if let Ok(mut g) = FOLDER.lock()
                && let Some(run) = g.as_mut()
            {
                run.finished = true;
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// What a finished folder run did, as a note (once: the run is let go).
pub fn folder_note() -> Option<String> {
    let mut g = FOLDER.lock().ok()?;
    if !g.as_ref()?.finished {
        return None;
    }
    let r = g.take()?;
    let ok = r.done - r.failed.len();
    let mut note = format!(
        "Played “{}” on {ok} picture{}: saved in {}",
        r.name,
        if ok == 1 { "" } else { "s" },
        r.out.display()
    );
    if !r.failed.is_empty() {
        note.push_str(&format!(
            ". Couldn’t do {}: {}",
            r.failed.len(),
            r.failed.join("; ")
        ));
    }
    Some(note)
}

/// How many steps an action keeps, and how many actions are kept.
pub const MAX_STEPS: usize = 64;
pub const MAX_ACTIONS: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// "filter" or "adjust"
    pub kind: String,
    /// a filter's kind
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filter: String,
    #[serde(default)]
    pub parts: [f32; 4],
    #[serde(default)]
    pub mono: bool,
    #[serde(default)]
    pub seed: u32,
    /// an adjustment's AdjustSpec
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub spec: Value,
    #[serde(default)]
    pub blur: f32,
    /// recolour to this colour (straight RGB 0–1)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recolour: Option<[f32; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SavedAction {
    pub name: String,
    pub steps: Vec<Step>,
    /// the key that plays it on the layer ("Ctrl+Alt+1"; empty: none) (#404)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
}

/// Why `combo` can't play the `i`-th action: the app keeps it, a shortcut has it, or
/// another action does. None: it's free.
pub fn key_refused(
    keys: &crate::shell::shortcuts::Keymap,
    saved: &[SavedAction],
    i: usize,
    combo: &str,
) -> Option<String> {
    use crate::shell::shortcuts as sc;
    if let Some(why) = sc::kept_for(combo) {
        return Some(format!("{combo} is kept for {why}. Press another key."));
    }
    if let Some(a) = sc::ACTIONS.iter().find(|a| sc::key_of(keys, a.id) == combo) {
        return Some(format!(
            "{combo} is {}'s key (Settings › Shortcuts). Press another key.",
            a.label
        ));
    }
    if let Some((_, o)) = saved
        .iter()
        .enumerate()
        .find(|(j, o)| *j != i && o.key == combo)
    {
        return Some(format!(
            "{combo} plays {} already. Press another key.",
            o.name
        ));
    }
    None
}

/// The action a key plays, if one has it.
pub fn by_key(saved: &[SavedAction], combo: &str) -> Option<usize> {
    saved
        .iter()
        .position(|a| !a.key.is_empty() && a.key == combo)
}

/// The step an Apply of the Adjust panel makes (none for an adjustment layer's: it keeps
/// its settings itself).
pub fn step_of(ui: &super::adjust::AdjustUi, colour: [f32; 4]) -> Option<Step> {
    // (an adjustment layer, or a plugin: not recorded; a plugin may be switched off later)
    if ui.layer.is_some() || ui.plugin.is_some() {
        return None;
    }
    if ui.kind == super::adjust::FILTER_KIND {
        let kind = super::adjust::FILTERS[ui.filter.min(super::adjust::FILTERS.len() - 1)].0;
        return Some(Step {
            kind: "filter".into(),
            filter: kind.into(),
            parts: ui.fa,
            mono: ui.mono,
            seed: ui.seed,
            spec: Value::Null,
            blur: 0.0,
            recolour: None,
        });
    }
    Some(Step {
        kind: "adjust".into(),
        filter: String::new(),
        parts: [0.0; 4],
        mono: false,
        seed: 0,
        spec: ui.spec(),
        blur: if ui.kind == 0 { ui.blur } else { 0.0 },
        recolour: (ui.kind == 0 && ui.recolour).then_some([colour[0], colour[1], colour[2]]),
    })
}

/// One step on the active layer: an undo step of its own (false: the layer can't be
/// changed, or the step is odd).
pub fn play_step(e: &mut Engine, step: &Step) -> bool {
    if !e.painter.adjust_begin() {
        return false;
    }
    match step.kind.as_str() {
        "filter" => {
            match brush::filters::Filter::from_parts(&step.filter, step.parts, step.mono, step.seed)
            {
                Some(f) => e.painter.filter_preview(f),
                None => {
                    e.painter.adjust_cancel();
                    return false;
                }
            }
        }
        _ => {
            let mut a = super::files::spec::colour_adjust(&step.spec.to_string());
            a.blur = step.blur.clamp(0.0, 200.0);
            a.recolour = step.recolour;
            e.painter.adjust_preview(a);
        }
    }
    e.painter.adjust_commit()
}

/// An action's steps on the active layer, as one undo step. How many steps changed it.
fn play(e: &mut Engine, steps: &[Step]) -> usize {
    let depth = e.painter.undo_depth();
    let done = steps.iter().filter(|st| play_step(e, st)).count();
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    done
}

/// The actions here; true if it was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == RECORD {
        s.actions_rec = Some(Vec::new());
        return true;
    }
    if name == STOP {
        if let Some(steps) = s.actions_rec.take()
            && !steps.is_empty()
        {
            let n = s.settings.actions.len() + 1;
            s.settings.actions.push(SavedAction {
                name: format!("Action {n}"),
                steps,
                key: String::new(),
            });
            s.settings.actions.truncate(MAX_ACTIONS);
        }
        return true;
    }
    if let Some(rest) = name.strip_prefix(ON_FOLDER) {
        let (i, dir) = rest.split_once(' ').unwrap_or((rest, ""));
        let Some(a) = i
            .parse::<usize>()
            .ok()
            .and_then(|i| s.settings.actions.get(i).cloned())
        else {
            return true;
        };
        s.project.note = match play_on_folder(a, std::path::PathBuf::from(dir)) {
            Ok(()) => {
                crate::shell::tour::did(s, "actions:folder");
                "Playing the action on the folder's pictures…".into()
            }
            Err(err) => format!("Couldn’t play it on the folder: {err}"),
        };
        return true;
    }
    let at = |p: &str| name.strip_prefix(p).and_then(|n| n.parse::<usize>().ok());
    if let Some(i) = at(PLAY_EACH) {
        let Some(a) = s.settings.actions.get(i).cloned() else {
            return true;
        };
        play_each(e, s, &a.steps);
        return true;
    }
    if let Some(i) = at(PLAY) {
        if let Some(a) = s.settings.actions.get(i).cloned() {
            play(e, &a.steps);
        }
        return true;
    }
    if let Some(i) = at(DELETE) {
        if i < s.settings.actions.len() {
            s.settings.actions.remove(i);
        }
        return true;
    }
    false
}

/// The action on each of the active layer's drawings through the cut (each where it
/// starts), then back to the frame it began on.
fn play_each(e: &mut Engine, s: &mut State, steps: &[Step]) {
    let layer = e.painter.active_layer();
    let Some(track) = s.sheet.tracks.iter().find(|t| t.layer == layer).cloned() else {
        play(e, steps);
        return;
    };
    let back = s.frame;
    // (each drawing once, where it first shows: one shown twice isn't changed twice)
    let mut seen = std::collections::HashSet::new();
    let starts: Vec<u32> = track
        .spans()
        .into_iter()
        .filter(|(_, c)| c.drawing != 0 && seen.insert(c.drawing))
        .map(|(start, _)| start)
        .collect();
    let mut done = 0;
    for f in starts {
        super::frames::apply(e, s, &Action::GoToFrame(f));
        super::frames::sync(e, s);
        super::tools::colour::activate(e, s, layer);
        done += usize::from(play(e, steps) > 0);
        super::frames::sync(e, s);
    }
    super::frames::apply(e, s, &Action::GoToFrame(back));
    super::frames::sync(e, s);
    s.project.note = format!(
        "Played on {done} drawing{}.",
        if done == 1 { "" } else { "s" }
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::adjust::{APPLY, FILTERS, OPEN};

    #[test]
    fn an_action_key_must_be_free() {
        let keys = crate::shell::shortcuts::defaults();
        let mut saved = vec![
            SavedAction {
                name: "Grade".into(),
                ..Default::default()
            },
            SavedAction {
                name: "Clean".into(),
                ..Default::default()
            },
        ];
        // free: taken; then it plays that action
        assert_eq!(key_refused(&keys, &saved, 0, "Ctrl+Alt+1"), None);
        saved[0].key = "Ctrl+Alt+1".into();
        assert_eq!(by_key(&saved, "Ctrl+Alt+1"), Some(0));
        assert_eq!(by_key(&saved, "Ctrl+Alt+2"), None);
        // the same action may keep its own key; another can't have it
        assert_eq!(key_refused(&keys, &saved, 0, "Ctrl+Alt+1"), None);
        assert!(key_refused(&keys, &saved, 1, "Ctrl+Alt+1").is_some_and(|w| w.contains("Grade")));
        // a shortcut's key, or one the app keeps, is refused
        assert!(key_refused(&keys, &saved, 1, "Ctrl+S").is_some());
        assert!(key_refused(&keys, &saved, 1, "Ctrl+V").is_some());
        // no key: never played by a key
        assert_eq!(by_key(&saved, ""), None);
        // kept in Settings with its key; an old one without a key still reads
        let j = serde_json::to_string(&saved).unwrap();
        assert_eq!(serde_json::from_str::<Vec<SavedAction>>(&j).unwrap(), saved);
        let old: SavedAction = serde_json::from_str(r#"{"name":"Old","steps":[]}"#).unwrap();
        assert!(old.key.is_empty());
    }

    #[test]
    fn a_recorded_filter_plays_back_on_another_layer() {
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(240, 160);
        e.tick(&mut s, std::time::Instant::now());
        let a = e.painter.active_layer();
        let solid: Vec<u8> = (0..240 * 160).flat_map(|_| [200u8, 40, 40, 255]).collect();
        assert!(e.painter.replace_layer_rgba(a, &solid, true));
        // record an Invert
        e.apply(&mut s, &Action::Other(RECORD.into()));
        e.apply(&mut s, &Action::Other(OPEN.into()));
        {
            let ui = s.adjust.as_mut().unwrap();
            ui.kind = crate::shell::engine::adjust::FILTER_KIND;
            ui.filter = FILTERS.iter().position(|(k, _)| *k == "invert").unwrap();
            ui.fa = [1.0, 0.0, 0.0, 0.0];
        }
        e.apply(&mut s, &Action::Other(APPLY.into()));
        e.apply(&mut s, &Action::Other(STOP.into()));
        assert_eq!(s.settings.actions.len(), 1);
        assert_eq!(s.settings.actions[0].steps[0].filter, "invert");
        let inverted = e.painter.layer_rgba(a)[..4].to_vec();
        assert!(inverted[0] < 80 && inverted[1] > 180, "{inverted:?}");
        // played again: back as it was, one undo step
        let depth = e.painter.undo_depth();
        e.apply(&mut s, &Action::Other(format!("{PLAY}0")));
        assert_eq!(&e.painter.layer_rgba(a)[..4], &[200, 40, 40, 255]);
        assert_eq!(e.painter.undo_depth(), depth + 1);
        // the action survives a trip through JSON (Settings keep it)
        let j = serde_json::to_string(&s.settings.actions).unwrap();
        let back: Vec<SavedAction> = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s.settings.actions);
        // played on a folder of pictures: each saved beside, the pictures kept
        let dir = std::env::temp_dir().join(format!("krayumi-actions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pic = image::RgbaImage::from_pixel(8, 6, image::Rgba([200, 40, 40, 255]));
        pic.save(dir.join("a.png")).unwrap();
        image::DynamicImage::ImageRgba8(pic.clone())
            .to_rgb8()
            .save(dir.join("b.jpg"))
            .unwrap();
        std::fs::write(dir.join("notes.txt"), "not a picture").unwrap();
        assert_eq!(pictures_in(&dir).len(), 2);
        // (one picture done here first: what a folder run does for each)
        let one = dir.join("one");
        std::fs::create_dir_all(&one).unwrap();
        let steps = s.settings.actions[0].steps.clone();
        let to = play_on_file(&steps, &dir.join("a.png"), &one).unwrap();
        assert!(image::open(to).unwrap().to_rgba8().get_pixel(0, 0)[0] < 80);
        // the whole folder, on its own thread (a busy test machine shares its cores with
        // every other test: it's given time)
        e.apply(
            &mut s,
            &Action::Other(format!("{ON_FOLDER}0 {}", dir.display())),
        );
        let t0 = std::time::Instant::now();
        let note = loop {
            if let Some(n) = folder_note() {
                break Some(n);
            }
            // (finished, and its note already taken: another test's window, drawn at the
            // same time, shows a finished run's note as this one would; the pictures below
            // still say whether it worked)
            if FOLDER.lock().is_ok_and(|g| g.is_none()) {
                break None;
            }
            assert!(t0.elapsed() < std::time::Duration::from_secs(600));
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        if let Some(note) = note {
            assert!(note.contains("on 2 pictures"), "{note}");
        }
        let out = image::open(dir.join(OUT_DIR).join("a.png"))
            .unwrap()
            .to_rgba8();
        assert!(out.get_pixel(0, 0)[0] < 80, "{:?}", out.get_pixel(0, 0));
        let jpg = image::open(dir.join(OUT_DIR).join("b.jpg"))
            .unwrap()
            .to_rgb8();
        assert!(jpg.get_pixel(3, 3)[0] < 100, "{:?}", jpg.get_pixel(3, 3));
        // the picture itself unchanged
        let kept = image::open(dir.join("a.png")).unwrap().to_rgba8();
        assert_eq!(kept.get_pixel(0, 0)[0], 200);
        let _ = std::fs::remove_dir_all(&dir);
        // deleted
        e.apply(&mut s, &Action::Other(format!("{DELETE}0")));
        assert!(s.settings.actions.is_empty());
    }
}
