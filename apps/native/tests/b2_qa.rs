//! QA for Phase 7 batch 2 ("A real app"): the start page, New, settings, version history,
//! recovery copies, the app's own folders, Import, Project settings and About, checked
//! through the library against the current app's behaviour (`apps/studio`).
//!
//! Every folder the app would write (config, state, data) points into a temp folder:
//! `KRAYUMI_HOME`, and `HOME` / `XDG_*` too, so nothing can reach the real ones even
//! if the override were ignored. The tests share that environment, so each takes a lock.
//!
//! ```sh
//! # the light ones (no engine): what CI runs
//! cargo test -p krayumi-native --test b2_qa
//! # everything (engines at up to 4K; a few minutes):
//! env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b2_qa -- --include-ignored
//! ```
//!
//! `PP_QA_OUT` = a folder to keep the measurements (`b2-*.json`) in.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use krayumi_native::paths;
use krayumi_native::settings::{self, Settings};
use krayumi_native::shell::engine::{Engine, Phase, Sample, files};
use krayumi_native::shell::{self, home};
use krayumi_native::state::{Action, State, Tool};
use ppstudio::Project;

// ------------------------------------------------------------------------------------------
// set-up

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("pp-b2-qa-{}", std::process::id())));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// The app's folders (`KRAYUMI_HOME`).
fn home_dir() -> PathBuf {
    out_dir().join("home")
}

/// Where `HOME` and `XDG_*` point: nothing of the app's may appear here while
/// `KRAYUMI_HOME` is set (checked by `the_override_holds_everything`).
fn decoy() -> PathBuf {
    out_dir().join("decoy")
}

fn save_json(name: &str, v: &serde_json::Value) {
    let _ = std::fs::write(
        out_dir().join(name),
        serde_json::to_string_pretty(v).unwrap_or_default(),
    );
}

static LOCK: Mutex<()> = Mutex::new(());

/// The tests' shared environment, set once; the lock held for the test.
fn init() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = decoy();
        // (every test holds LOCK: nothing else reads the environment meanwhile)
        unsafe {
            std::env::set_var("KRAYUMI_HOME", home_dir());
            std::env::set_var("HOME", d.join("home"));
            std::env::set_var("XDG_CONFIG_HOME", d.join("config"));
            std::env::set_var("XDG_STATE_HOME", d.join("state"));
            std::env::set_var("XDG_DATA_HOME", d.join("data"));
            std::env::set_var("XDG_CACHE_HOME", d.join("cache"));
            std::env::set_var("KRAYUMI_NO_SYSTEM_WINDOWS", "1");
            std::env::set_var("KRAYUMI_NO_SOUND", "1");
            std::env::set_var("KRAYUMI_RELAY", "off");
            std::env::set_var("KRAYUMI_DIALOG_ANSWER", "");
        }
    });
    g
}

/// The app's folders emptied (a first launch).
fn wipe_home() {
    let _ = std::fs::remove_dir_all(home_dir());
}

fn answer(p: Option<&Path>) {
    unsafe {
        std::env::set_var(
            "KRAYUMI_DIALOG_ANSWER",
            p.map(|p| p.as_os_str().to_owned()).unwrap_or_default(),
        )
    };
}

/// Ticks (and draws, as the shell does) until `done`, at most `limit`; the longest tick.
fn settle(
    e: &mut Engine,
    s: &mut State,
    limit: Duration,
    done: impl Fn(&Engine, &State) -> bool,
) -> Option<Duration> {
    let t = Instant::now();
    let mut longest = Duration::ZERO;
    loop {
        let t1 = Instant::now();
        e.tick(s, Instant::now());
        let _ = e.picture(s);
        longest = longest.max(t1.elapsed());
        if done(e, s) {
            return Some(longest);
        }
        if t.elapsed() > limit {
            return None;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn ticks(e: &mut Engine, s: &mut State, n: usize) {
    for _ in 0..n {
        e.tick(s, Instant::now());
        let _ = e.picture(s);
    }
}

/// The app as it starts with these settings: the start page over an empty project.
fn start(settings: Settings) -> (Engine, State) {
    let mut s = State::start(settings);
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    ticks(&mut e, &mut s, 2);
    (e, s)
}

/// A new project `w` × `h` at `fps`, from the start page's template action.
fn new_project(w: u32, h: u32, fps: u32) -> (Engine, State) {
    let (mut e, mut s) = start(Settings::default());
    let id = s.doc_id;
    e.apply(&mut s, &home::new_action(w, h, fps));
    settle(&mut e, &mut s, Duration::from_secs(20), |e, s| {
        s.doc_id != id && e.painter.width() == w && e.painter.height() == h
    })
    .unwrap_or_else(|| {
        panic!(
            "New {w}x{h}@{fps} didn't make a project: {:?}",
            s.project.note
        )
    });
    ticks(&mut e, &mut s, 2);
    (e, s)
}

fn file(e: &mut Engine, s: &mut State, item: &str) -> bool {
    e.apply(s, &Action::File(item.into()))
}

fn stroke(e: &mut Engine, s: &mut State, y: f32) {
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(12.0);
    let w = e.painter.width() as f32;
    for i in 0..=40u32 {
        let ph = match i {
            0 => Phase::Down,
            40 => Phase::Up,
            _ => Phase::Move,
        };
        let p = Sample {
            x: w * 0.1 + i as f32 * w * 0.02,
            y,
            pressure: 0.9,
            tilt: (0.0, 0.0),
            ms: i * 4,
        };
        e.pointer(s, ph, p);
    }
    ticks(e, s, 2);
}

fn edit(e: &mut Engine, s: &mut State, y: f32) {
    stroke(e, s, y);
    settle(e, s, Duration::from_secs(2), |_, s| s.project.unsaved).expect("a stroke is unsaved");
}

fn save_as(e: &mut Engine, s: &mut State, path: &Path) {
    let _ = std::fs::remove_file(path);
    answer(Some(path));
    file(e, s, files::SAVE_AS);
    settle(e, s, Duration::from_secs(120), |_, s| {
        s.project.path.as_deref() == Some(path) && !s.project.unsaved && !s.project.saving
    })
    .unwrap_or_else(|| {
        panic!(
            "Save as {} never finished: {:?}",
            path.display(),
            s.project.note
        )
    });
    answer(None);
}

fn save(e: &mut Engine, s: &mut State) -> Duration {
    file(e, s, files::SAVE);
    settle(e, s, Duration::from_secs(120), |_, s| {
        !s.project.unsaved && !s.project.saving
    })
    .unwrap_or_else(|| panic!("Save never finished: {:?}", s.project.note))
}

/// What a project holds, as the engine has it: each layer's name and pixels (straight
/// RGBA8), the frame rate and length.
#[derive(Debug, Clone, PartialEq)]
struct Content {
    size: (u32, u32),
    fps: u32,
    frames: u32,
    layers: Vec<(String, Vec<u8>)>,
}

fn content(e: &Engine, s: &State) -> Content {
    let layers = e
        .painter
        .layers()
        .iter()
        .map(|l| (l.props.name.clone(), e.painter.layer_rgba(l.id)))
        .collect();
    Content {
        size: (e.painter.width(), e.painter.height()),
        fps: s.fps,
        frames: s.frames,
        layers,
    }
}

/// Pixels that differ, and by how much at most (a channel).
static DIFFS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// `got` holds `want`: the same size, rate, length and layers, every pixel within ±1 a
/// channel (a save rounds the painter's own pixels once). How many differed is recorded.
fn same_content(got: &Content, want: &Content, what: &str) {
    assert_eq!(
        (got.size, got.fps, got.frames),
        (want.size, want.fps, want.frames),
        "{what}"
    );
    assert_eq!(
        got.layers.iter().map(|l| &l.0).collect::<Vec<_>>(),
        want.layers.iter().map(|l| &l.0).collect::<Vec<_>>(),
        "{what}: layers"
    );
    let (mut n, mut worst) = (0usize, 0i32);
    for ((_, a), (_, b)) in got.layers.iter().zip(&want.layers) {
        assert_eq!(a.len(), b.len(), "{what}");
        for (x, y) in a.chunks(4).zip(b.chunks(4)) {
            if x != y {
                n += 1;
                for c in 0..4 {
                    worst = worst.max((x[c] as i32 - y[c] as i32).abs());
                }
            }
        }
    }
    DIFFS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(format!("{what}: {n} px differ, by {worst} at most"));
    eprintln!("{what}: {n} px differ, by {worst} at most");
    assert!(worst <= 1, "{what}: {n} px differ, by {worst} at most");
}

fn recovery_dir() -> PathBuf {
    home_dir().join("state").join("recovery")
}

fn recovery_copies() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(recovery_dir())
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "ppstudio"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Every file under `d`, relative.
fn tree(d: &Path) -> Vec<String> {
    fn walk(root: &Path, d: &Path, out: &mut Vec<String>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(root, &p, out);
                } else {
                    out.push(p.strip_prefix(root).unwrap_or(&p).display().to_string());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(d, d, &mut out);
    out.sort();
    out
}

// ------------------------------------------------------------------------------------------
// the current app's values (read from its sources, so a change there shows here)

const STUDIO_PROJECT_TS: &str = include_str!("../../studio/src/lib/project.ts");
const STUDIO_SETTINGS_TS: &str = include_str!("../../studio/src/lib/settings.svelte.ts");

/// The current app's new-project templates: (width, height, fps).
fn studio_templates() -> Vec<(u32, u32, u32)> {
    let start = STUDIO_PROJECT_TS
        .find("export const TEMPLATES")
        .expect("TEMPLATES in project.ts");
    let body = &STUDIO_PROJECT_TS[start..];
    let body = &body[..body.find("];").unwrap()];
    let num = |obj: &str, key: &str| -> Option<u32> {
        let i = obj.find(&format!("{key}:"))? + key.len() + 1;
        obj[i..]
            .trim_start()
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    };
    body.split("id:")
        .skip(1)
        .filter_map(|o| Some((num(o, "width")?, num(o, "height")?, num(o, "fps")?)))
        .collect()
}

fn studio_const(name: &str) -> u32 {
    let i = STUDIO_PROJECT_TS
        .find(&format!("export const {name} = "))
        .unwrap_or_else(|| panic!("{name} in project.ts"))
        + name.len()
        + 16;
    STUDIO_PROJECT_TS[i..]
        .split(';')
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// The current app's settings defaults (`DEFAULTS`), the plain values, as JSON.
fn studio_defaults() -> serde_json::Map<String, serde_json::Value> {
    let start = STUDIO_SETTINGS_TS
        .find("export const DEFAULTS")
        .expect("DEFAULTS in settings.svelte.ts");
    let body = &STUDIO_SETTINGS_TS[start..];
    let body = &body[..body.find("\n};").unwrap()];
    let mut m = serde_json::Map::new();
    for line in body.lines().skip(1) {
        let line = line.trim().trim_end_matches(',');
        let Some((k, v)) = line.split_once(": ") else {
            continue;
        };
        let v = v.replace('\'', "\"");
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&v)
            && !v.is_object()
            && !v.is_array()
        {
            m.insert(k.to_string(), v);
        }
    }
    m
}

// ------------------------------------------------------------------------------------------
// light checks (no engine): CI runs these

/// Every folder the app uses is under `KRAYUMI_HOME`; the app id is its own; the
/// current app's folder is only named for the drawing-together key.
#[test]
fn the_override_holds_everything() {
    let _g = init();
    assert_eq!(paths::config_dir(), home_dir().join("config"));
    assert_eq!(paths::state_dir(), home_dir().join("state"));
    assert_eq!(
        settings::file(),
        home_dir().join("config").join("settings.json")
    );
    assert!(files::recent::file().starts_with(home_dir()));
    assert!(files::recovery::dir().starts_with(home_dir()));
    assert!(files::versions::dir(Path::new("/x/a.ppstudio")).starts_with(home_dir()));
    assert_ne!(paths::APP_ID, paths::CURRENT_APP_ID);
    assert_eq!(paths::CURRENT_APP_ID, "app.krayumi.studio");
    assert!(
        paths::APP_ID.starts_with("app.krayumi."),
        "{}",
        paths::APP_ID
    );
    // the share key: the current app's data folder (Tauri's: $XDG_DATA_HOME/<id>/share)
    let share = shell::engine::together::net::share_dir();
    assert_eq!(
        share,
        Some(
            decoy()
                .join("data")
                .join("app.krayumi.studio")
                .join("share")
        )
    );
}

/// The start page's templates and New's limits are the current app's.
#[test]
fn templates_and_limits_match_the_current_app() {
    let _g = init();
    // (the greyscale Value study is the native app's own, S14-T19)
    let ours: Vec<_> = home::TEMPLATES
        .iter()
        .filter(|t| !t.grey)
        .map(|t| (t.width, t.height, t.fps))
        .collect();
    assert_eq!(ours, studio_templates());
    assert_eq!(settings::SIDE_MIN, studio_const("SIDE_MIN"));
    // (the native app goes up to 16K where the graphics card allows, S18-T36; the old
    // studio app stops at 8K)
    assert_eq!(studio_const("SIDE_MAX"), 8192);
    assert_eq!(settings::SIDE_MAX, 16384);
    assert_eq!(settings::FPS_MAX, 60);
    for t in home::TEMPLATES {
        let a = t.action();
        if !t.grey {
            assert_eq!(a, home::new_action(t.width, t.height, t.fps));
        }
        let Action::File(x) = a else { panic!() };
        let mut parts = x[files::NEW_SIZED.len()..].split(' ');
        assert_eq!(
            parts.next().and_then(files::parse_size),
            Some((t.width, t.height, t.fps))
        );
        assert_eq!(parts.any(|p| p == "grey"), t.grey);
    }
}

/// Custom sizes: within 64–8192 a side and 1–60 fps, as the current app's form takes them.
#[test]
fn custom_sizes_within_the_current_apps_limits() {
    let _g = init();
    for (t, want) in [
        ("64x64@1", Some((64, 64, 1))),
        ("8192x8192@60", Some((8192, 8192, 60))),
        ("1920x1080@24", Some((1920, 1080, 24))),
        ("63x100@24", None),
        ("100x8193@24", None),
        ("100x100@0", None),
        ("100x100@61", None),
        ("100x100", None),
        ("x100@24", None),
        ("-1x100@24", None),
        ("100x100@24.5", None),
        ("99999999999x100@24", None),
        ("", None),
    ] {
        assert_eq!(files::parse_size(t), want, "{t:?}");
    }
}

/// The defaults are the current app's, for every setting both have.
#[test]
fn settings_defaults_match_the_current_app() {
    let _g = init();
    let ours = serde_json::to_value(Settings::default()).unwrap();
    let ours = ours.as_object().unwrap();
    let theirs = studio_defaults();
    let mut shared = Vec::new();
    let mut differ = Vec::new();
    for (k, v) in ours {
        if let Some(t) = theirs.get(k) {
            shared.push(k.clone());
            let same = match (v.as_f64(), t.as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                _ => v == t,
            };
            if !same {
                differ.push(format!("{k}: ours {v}, the current app's {t}"));
            }
        }
    }
    for k in [
        "theme",
        "uiScale",
        "leftHanded",
        "tooltips",
        "penPressure",
        "wheel",
        "zoomToPointer",
        "zoomSpeed",
        "autosaveSeconds",
        "versionsKept",
        "shareName",
        "scrubSound",
        "askToSave",
        "newWidth",
        "newHeight",
        "newFps",
        "reopenLast",
        "recentCount",
    ] {
        assert!(
            shared.contains(&k.to_string()),
            "{k} isn't a shared setting"
        );
    }
    assert!(differ.is_empty(), "{differ:#?}");
    assert_eq!(Settings::default().versions_kept, 20);
    assert_eq!(Settings::default().autosave_seconds, 20);
}

/// The current app's settings.json (its own keys and more) reads: the shared values kept,
/// the others ignored.
#[test]
fn the_current_apps_settings_file_reads() {
    let _g = init();
    let mut theirs = studio_defaults();
    for (k, v) in [
        ("theme", serde_json::json!("dark")),
        ("versionsKept", serde_json::json!(7)),
        ("autosaveSeconds", serde_json::json!(60)),
        ("uiScale", serde_json::json!(1.25)),
        ("leftHanded", serde_json::json!(true)),
        ("newWidth", serde_json::json!(1280)),
        ("newHeight", serde_json::json!(720)),
        ("newFps", serde_json::json!(12)),
        ("shareName", serde_json::json!("Rin")),
        ("wheel", serde_json::json!("zoom")),
        ("keys", serde_json::json!({"undo": ["Ctrl+Z"]})),
        ("units", serde_json::json!("mm")),
    ] {
        theirs.insert(k.into(), v);
    }
    let s = Settings::parse(&serde_json::Value::Object(theirs).to_string());
    assert_eq!(s.theme, settings::Theme::Dark);
    assert_eq!(
        (s.versions_kept, s.autosave_seconds, s.ui_scale),
        (7, 60, 1.25)
    );
    assert!(s.left_handed);
    assert_eq!((s.new_width, s.new_height, s.new_fps), (1280, 720, 12));
    assert_eq!(s.share_name, "Rin");
    assert_eq!(s.wheel, settings::Wheel::Zoom);
}

/// Values the current app would take (cleaning them) aren't lost to the default: a
/// fractional width rounds, a negative count clamps to 0. Recorded per value.
#[test]
fn settings_out_of_range_as_the_current_app_cleans_them() {
    let _g = init();
    let mut differ = Vec::new();
    // (setting, value, what the current app's cleanSettings makes of it)
    for (k, v, want) in [
        (
            "newWidth",
            serde_json::json!(1000.6),
            serde_json::json!(1001),
        ),
        ("newWidth", serde_json::json!(10), serde_json::json!(64)),
        (
            "newWidth",
            serde_json::json!(99999),
            serde_json::json!(8192),
        ),
        ("versionsKept", serde_json::json!(-5), serde_json::json!(0)),
        (
            "versionsKept",
            serde_json::json!(500),
            serde_json::json!(100),
        ),
        ("versionsKept", serde_json::json!(3.4), serde_json::json!(3)),
        ("newFps", serde_json::json!(0), serde_json::json!(1)),
        ("newFps", serde_json::json!(120), serde_json::json!(60)),
        (
            "autosaveSeconds",
            serde_json::json!(45),
            serde_json::json!(20),
        ),
        ("recentCount", serde_json::json!(40), serde_json::json!(40)),
        ("uiScale", serde_json::json!("big"), serde_json::json!(1.0)),
        (
            "theme",
            serde_json::json!("purple"),
            serde_json::json!("light"),
        ),
    ] {
        let s = Settings::parse(&serde_json::json!({ k: v }).to_string());
        let got = serde_json::to_value(&s).unwrap()[k].clone();
        let same = match (got.as_f64(), want.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-6,
            _ => got == want,
        };
        if !same {
            differ.push(format!("{k} = {v}: ours {got}, the current app {want}"));
        }
    }
    save_json("b2-settings-cleaning.json", &serde_json::json!(differ));
    // (the ones that matter for someone's files: never more versions than asked, never a
    // project bigger than the limits)
    let s = Settings::parse(r#"{"versionsKept": 500, "newWidth": 99999, "newFps": 0}"#);
    assert_eq!(
        (s.versions_kept, s.new_width, s.new_fps),
        (100, settings::SIDE_MAX, 1)
    );
    if !differ.is_empty() {
        eprintln!("differences from the current app's cleaning: {differ:#?}");
    }
}

/// Settings kept, then read as the next start reads them: the same.
#[test]
fn settings_persist() {
    let _g = init();
    wipe_home();
    assert_eq!(
        settings::load(),
        Settings::fresh_install(),
        "first launch: the defaults, the optional extras off and the setup to show"
    );
    let s = Settings {
        theme: settings::Theme::System,
        ui_scale: 1.1,
        left_handed: true,
        tooltips: false,
        pen_pressure: false,
        wheel: settings::Wheel::Zoom,
        zoom_to_pointer: false,
        zoom_speed: 1.5,
        smoothing: settings::Smoothing {
            brush: 0.55,
            eraser: 0.2,
            smudge: 0.0,
            brush_preview: false,
            ..Default::default()
        },
        pressure_firmness: 1.8,
        autosave_seconds: 60,
        versions_kept: 5,
        share_name: "Ana".into(),
        scrub_sound: false,
        ask_to_save: false,
        new_width: 1280,
        new_height: 720,
        new_fps: 12,
        reopen_last: true,
        recent_count: 6,
        // (canvas first: the only layout, as every settings file opens)
        interface: settings::CORNERS.into(),
        ..Default::default()
    };
    settings::save(&s);
    settings::flush();
    assert!(settings::file().is_file());
    assert_eq!(settings::load(), s);
    // the newest of several quick ones
    for k in [1u32, 2, 3, 4, 9] {
        settings::save(&Settings {
            versions_kept: k,
            ..s.clone()
        });
    }
    settings::flush();
    assert_eq!(settings::load().versions_kept, 9);
    // nothing half-written left beside it
    let left: Vec<_> = tree(&home_dir().join("config"))
        .into_iter()
        .filter(|f| f != "settings.json")
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A damaged settings file: no crash, the defaults, a change after it kept.
#[test]
fn a_damaged_settings_file_falls_back() {
    let _g = init();
    let not_kept = damaged_settings();
    if !not_kept.is_empty() {
        eprintln!("no copy kept of a damaged settings file: {not_kept:?}");
    }
}

/// …and the damaged file kept (a copy) rather than written over by the next change (the
/// batch's gate; the current app doesn't keep one either). Ignored until it does.
#[test]
#[ignore = "QA gate: a damaged settings file is kept (not yet)"]
fn a_damaged_settings_file_is_kept() {
    let _g = init();
    let not_kept = damaged_settings();
    assert!(
        not_kept.is_empty(),
        "a damaged settings file is written over by the next change, no copy kept: {not_kept:?}"
    );
}

/// Each kind of damage loaded, then a change kept; the ones of which no copy was kept.
fn damaged_settings() -> Vec<&'static str> {
    let damaged: Vec<(&str, Vec<u8>)> = vec![
        ("truncated", br#"{"theme": "dark", "versionsK"#.to_vec()),
        ("garbage", b"\x00\xff\xfe not json at all \x89PNG".to_vec()),
        ("empty", Vec::new()),
        (
            "wrong kinds",
            br#"{"theme": 5, "versionsKept": "many", "uiScale": [1]}"#.to_vec(),
        ),
        ("a list", b"[1,2,3]".to_vec()),
        ("deep", "[".repeat(100_000).into_bytes()),
    ];
    let mut res = serde_json::Map::new();
    let mut not_kept = Vec::new();
    for (name, bytes) in &damaged {
        wipe_home();
        std::fs::create_dir_all(paths::config_dir()).unwrap();
        std::fs::write(settings::file(), bytes).unwrap();
        let got = std::panic::catch_unwind(settings::load);
        assert!(got.is_ok(), "{name}: loading panicked");
        let got = got.unwrap();
        // (every settings file opens canvas first: the only layout; one that reads as an
        // older file, made before always saving, is always saved, #1144: either is the
        // defaults)
        assert_eq!(
            got,
            Settings {
                interface: settings::CORNERS.into(),
                always_save: got.always_save,
                ..Settings::default()
            },
            "{name}"
        );
        // a change is kept, as the app keeps one
        settings::save(&Settings {
            left_handed: true,
            ..got
        });
        settings::flush();
        assert!(
            settings::load().left_handed,
            "{name}: a change after it is kept"
        );
        // the damaged file: still somewhere in the config folder?
        let kept = std::fs::read_dir(paths::config_dir())
            .unwrap()
            .flatten()
            .any(|e| {
                e.path() != settings::file() && std::fs::read(e.path()).ok().as_ref() == Some(bytes)
            });
        res.insert((*name).into(), serde_json::json!({ "copyKept": kept }));
        // (a readable object with some wrong values is cleaned, not damaged: recorded only)
        if !kept && !bytes.is_empty() && *name != "wrong kinds" {
            not_kept.push(*name);
        }
    }
    // settings.json a folder: no crash either way
    wipe_home();
    std::fs::create_dir_all(settings::file()).unwrap();
    assert_eq!(
        settings::load(),
        Settings {
            interface: settings::CORNERS.into(),
            ..Settings::default()
        }
    );
    settings::save(&Settings::default());
    settings::flush();
    save_json("b2-settings-damaged.json", &serde_json::Value::Object(res));
    not_kept
}

/// The first launch, with nothing kept: the start page, no demo project.
#[test]
fn first_launch_is_the_start_page() {
    let _g = init();
    wipe_home();
    let s = shell::first_state(&shell::RunOptions::default(), false);
    assert!(s.home.shown, "the start page shows");
    assert_eq!(
        s.layers.len(),
        1,
        "an empty project behind it, not the demo"
    );
    assert_eq!(s.project.name, "Untitled");
    assert!(s.project.path.is_none() && !s.project.unsaved);
    assert_eq!((s.view.doc_w, s.view.doc_h, s.fps), (1920, 1080, 24));
    let demo = State::demo();
    assert_ne!(
        s.layers.iter().map(|l| &l.name).collect::<Vec<_>>(),
        demo.layers.iter().map(|l| &l.name).collect::<Vec<_>>()
    );
    let mut s = s;
    s.home.wait();
    let d = s.home.data.clone().expect("the lists read");
    assert!(d.recent.is_empty() && d.recovery.is_empty());
    // the settings' new-project size is what the empty project has
    let mut set = Settings::default();
    (set.new_width, set.new_height, set.new_fps) = (1280, 720, 12);
    settings::save(&set);
    settings::flush();
    let s = shell::first_state(&shell::RunOptions::default(), false);
    assert_eq!((s.view.doc_w, s.view.doc_h, s.fps), (1280, 720, 12));
    // nothing written just by starting (apart from the settings this test wrote)
    let written: Vec<_> = tree(&home_dir())
        .into_iter()
        .filter(|f| f != "config/settings.json")
        .collect();
    assert!(written.is_empty(), "{written:?}");
}

/// Settings' "open the last project": the last one opens instead; one that's gone doesn't.
#[test]
fn reopen_last() {
    let _g = init();
    wipe_home();
    let p = out_dir().join("last.ppstudio");
    std::fs::write(&p, b"x").unwrap();
    files::recent::add(&p);
    settings::save(&Settings {
        reopen_last: true,
        ..Default::default()
    });
    settings::flush();
    let s = shell::first_state(&shell::RunOptions::default(), false);
    assert_eq!(s.project.startup.as_deref(), Some(p.as_path()));
    std::fs::remove_file(&p).unwrap();
    let s = shell::first_state(&shell::RunOptions::default(), false);
    assert!(
        s.project.startup.is_none() && s.home.shown,
        "a last project that's gone: the start page (as the current app: only if found)"
    );
    // off: the start page
    settings::save(&Settings::default());
    settings::flush();
    std::fs::write(&p, b"x").unwrap();
    let s = shell::first_state(&shell::RunOptions::default(), false);
    assert!(s.home.shown && s.project.startup.is_none());
    let _ = std::fs::remove_file(&p);
}

/// The licences and credits: every licence named has its text; the brushes, the brush
/// engine's origin and FFmpeg are credited.
#[test]
fn about_lists_the_licences() {
    let _g = init();
    use krayumi_native::shell::dialogs::{CREDITS, NOTICES, notice_count};
    assert!(notice_count() > 50, "{} crates", notice_count());
    let credits: String = CREDITS.iter().map(|(h, t)| format!("{h} {t} ")).collect();
    for pack in ["MyPaint brush pack", "Aotz", "Dirty", "Concept Design"] {
        assert!(credits.contains(pack), "{pack}");
    }
    for w in ["CC0", "FFmpeg", "MyPaint", "OFL", "Revoy"] {
        assert!(credits.contains(w) || NOTICES.contains(w), "{w}");
    }
    // licence texts, not only names
    for (id, text) in [
        ("MIT", "Permission is hereby granted, free of charge"),
        ("Apache-2.0", "Apache License"),
        (
            "BSD-3-Clause",
            "Redistribution and use in source and binary forms",
        ),
        ("ISC", "Permission to use, copy, modify, and/or distribute"),
        ("Zlib", "This software is provided 'as-is'"),
        ("OFL-1.1", "SIL OPEN FONT LICENSE"),
    ] {
        if NOTICES.contains(&format!("({id}")) || NOTICES.contains(&format!(" {id})")) {
            assert!(
                NOTICES.to_lowercase().contains(&text.to_lowercase()),
                "{id} is named but its text isn't there"
            );
        }
    }
    // copyleft: anything under the (L)GPL or MPL is recorded
    let copyleft: Vec<&str> = NOTICES
        .lines()
        .filter(|l| l.starts_with("- ") && (l.contains("GPL") || l.contains("MPL")))
        .collect();
    save_json(
        "b2-licences.json",
        &serde_json::json!({ "crates": notice_count(), "copyleft": copyleft }),
    );
    // (the brush engine, hokusai, is MIT/Apache and calls itself inspired by libmypaint
    // (ISC); the credits name MyPaint. Recorded: whether libmypaint's own notice is there)
    if !NOTICES.contains("libmypaint") {
        eprintln!("note: libmypaint's ISC notice isn't reproduced (hokusai is MIT/Apache)");
    }
}

// ------------------------------------------------------------------------------------------
// New

/// Each template and Custom size from the start page: a project of that size and frame
/// rate, the start page put away, nothing unsaved; saved, the file says the same.
#[test]
#[ignore = "QA: engines up to 4K (see the top of this file)"]
fn new_from_each_template_and_custom() {
    let _g = init();
    wipe_home();
    let mut sizes: Vec<(u32, u32, u32)> = home::TEMPLATES
        .iter()
        .map(|t| (t.width, t.height, t.fps))
        .collect();
    sizes.extend([(64, 64, 1), (64, 2000, 60), (3000, 777, 7)]);
    let mut res = Vec::new();
    for (w, h, fps) in sizes {
        let t = Instant::now();
        let (mut e, mut s) = new_project(w, h, fps);
        let took = t.elapsed();
        assert_eq!((e.painter.width(), e.painter.height()), (w, h));
        assert_eq!((s.view.doc_w, s.view.doc_h), (w, h), "the view's document");
        assert_eq!(s.fps, fps);
        assert!(!s.home.shown, "the start page goes");
        assert!(!s.project.unsaved, "a new project has nothing unsaved");
        assert_eq!(s.layers.len(), 1);
        let p = out_dir().join(format!("new-{w}x{h}.ppstudio"));
        save_as(&mut e, &mut s, &p);
        let m = Project::peek(&p).unwrap().0;
        assert_eq!((m.canvas.width, m.canvas.height), (w, h));
        assert_eq!(m.timeline.fps, fps, "{w}x{h}: the file's frame rate");
        res.push(serde_json::json!({"size": [w, h, fps], "ms": took.as_millis()}));
        let _ = std::fs::remove_file(&p);
    }
    // a size out of range does nothing
    let (mut e, mut s) = new_project(640, 480, 24);
    let id = s.doc_id;
    for bad in ["63x63@24", "640x480@0", "640x480@61", "9000x100@24"] {
        e.apply(&mut s, &Action::File(format!("{}{bad}", files::NEW_SIZED)));
        ticks(&mut e, &mut s, 3);
        assert_eq!(s.doc_id, id, "{bad}");
        assert_eq!(e.painter.width(), 640);
    }
    // File › New (Settings' size)
    s.settings.new_width = 800;
    s.settings.new_height = 600;
    s.settings.new_fps = 15;
    file(&mut e, &mut s, files::NEW);
    settle(&mut e, &mut s, Duration::from_secs(5), |e, _| {
        e.painter.width() == 800
    })
    .unwrap();
    assert_eq!((e.painter.height(), s.fps), (600, 15));
    save_json("b2-new.json", &serde_json::json!(res));
}

// ------------------------------------------------------------------------------------------
// version history

/// Saving N+1 times keeps the newest N versions, each the file as it was before that save;
/// one opened is that content exactly, as the project, unsaved; saving it keeps the one it
/// replaces in turn.
#[test]
#[ignore = "QA: an engine (see the top of this file)"]
fn versions_keep_the_newest_and_restore_exactly() {
    let _g = init();
    wipe_home();
    let (mut e, mut s) = new_project(640, 480, 24);
    let p = out_dir().join("versions.ppstudio");
    save_as(&mut e, &mut s, &p);
    assert!(
        files::versions::list(&p).is_empty(),
        "Save as to a new file keeps no version"
    );
    const N: u32 = 4;
    s.settings.versions_kept = N;
    // (file bytes before each save, and the engine's content then)
    let mut before: Vec<(Vec<u8>, Content)> = Vec::new();
    let mut content_now = content(&e, &s);
    for k in 0..(N + 2) {
        edit(&mut e, &mut s, 40.0 + k as f32 * 70.0);
        before.push((std::fs::read(&p).unwrap(), content_now.clone()));
        // (versions are named by the millisecond)
        std::thread::sleep(Duration::from_millis(3));
        save(&mut e, &mut s);
        content_now = content(&e, &s);
    }
    let v = files::versions::list(&p);
    assert_eq!(v.len(), N as usize, "only the newest {N} stay");
    for (i, item) in v.iter().enumerate() {
        let want = &before[before.len() - 1 - i].0;
        assert_eq!(
            &std::fs::read(&item.path).unwrap(),
            want,
            "version {i} (newest first) is the file as it was before that save"
        );
        assert_eq!(item.of.as_deref(), Some(p.as_path()));
        assert_eq!(item.size, Some((640, 480)));
    }
    // open the oldest kept
    let oldest = v.last().unwrap().path.clone();
    let want = before[before.len() - N as usize].1.clone();
    let id = s.doc_id;
    file(
        &mut e,
        &mut s,
        &format!("{}{}", files::OPEN_VERSION, oldest.display()),
    );
    settle(&mut e, &mut s, Duration::from_secs(20), |_, s| {
        s.doc_id != id
    })
    .unwrap_or_else(|| panic!("the version didn't open: {:?}", s.project.note));
    ticks(&mut e, &mut s, 3);
    same_content(&content(&e, &s), &want, "the version opened");
    assert_eq!(
        s.project.path.as_deref(),
        Some(p.as_path()),
        "as the project"
    );
    assert!(s.project.unsaved, "…its changes unsaved");
    // saving it: the file is the version's content; the replaced file is a version now
    let replaced = std::fs::read(&p).unwrap();
    std::thread::sleep(Duration::from_millis(3));
    save(&mut e, &mut s);
    let v2 = files::versions::list(&p);
    assert_eq!(v2.len(), N as usize);
    assert_eq!(std::fs::read(&v2[0].path).unwrap(), replaced);
    let (mut e2, mut s2) = start(Settings::default());
    s2.project.startup = Some(p.clone());
    let id = s2.doc_id;
    settle(&mut e2, &mut s2, Duration::from_secs(20), |_, s| {
        s.doc_id != id
    })
    .unwrap();
    ticks(&mut e2, &mut s2, 3);
    same_content(
        &content(&e2, &s2),
        &want,
        "the version saved and opened again",
    );
    // 0 keeps none, and drops none
    s.settings.versions_kept = 0;
    edit(&mut e, &mut s, 300.0);
    save(&mut e, &mut s);
    assert_eq!(files::versions::list(&p).len(), N as usize);
    // recovery copies are not versions
    s.settings.versions_kept = N;
    edit(&mut e, &mut s, 320.0);
    e.tick(&mut s, Instant::now() + Duration::from_secs(25));
    settle(&mut e, &mut s, Duration::from_secs(10), |_, s| {
        s.project.recovery.is_some()
    });
    assert_eq!(files::versions::list(&p).len(), N as usize);
}

/// The default keeps 20: 22 saves, 20 versions.
#[test]
#[ignore = "QA: an engine (see the top of this file)"]
fn versions_default_twenty() {
    let _g = init();
    wipe_home();
    let (mut e, mut s) = new_project(320, 240, 24);
    let p = out_dir().join("versions20.ppstudio");
    save_as(&mut e, &mut s, &p);
    for k in 0..22 {
        edit(&mut e, &mut s, 10.0 + k as f32 * 10.0);
        std::thread::sleep(Duration::from_millis(2));
        save(&mut e, &mut s);
    }
    assert_eq!(files::versions::list(&p).len(), 20);
}

/// A 4K project saved with versions on: the version is copied on the save's thread, so the
/// window's loop (ticks, the pen) runs as it does with versions off.
#[test]
#[ignore = "QA: a 4K project (see the top of this file)"]
fn versions_written_off_the_window_thread() {
    let _g = init();
    wipe_home();
    let p = out_dir().join("big-4k.ppstudio");
    // a 4K project with eight full layers: about 100+ MB on disk is not needed; enough
    // that copying it takes a while
    let (mut e, mut s) = new_project(3840, 2160, 24);
    for l in 0..8 {
        if l > 0 {
            e.apply(&mut s, &Action::NewLayer);
            ticks(&mut e, &mut s, 2);
        }
        for k in 0..6 {
            stroke(&mut e, &mut s, 100.0 + (l * 6 + k) as f32 * 40.0);
        }
    }
    let src = std::env::var_os("PP_B2_BIG").map(PathBuf::from);
    if let Some(src) = &src {
        // (a bigger project given: opened instead)
        std::fs::copy(src, &p).unwrap();
        let id = s.doc_id;
        s.project.startup = Some(p.clone());
        settle(&mut e, &mut s, Duration::from_secs(120), |_, s| {
            s.doc_id != id
        })
        .unwrap();
    } else {
        save_as(&mut e, &mut s, &p);
    }
    let bytes = std::fs::metadata(&p).unwrap().len();
    let mut res = serde_json::Map::new();
    for kept in [0u32, 20, 0, 20, 0, 20] {
        s.settings.versions_kept = kept;
        edit(&mut e, &mut s, 1000.0);
        // the save, with the pen drawing meanwhile: each pen step's time and each tick's
        let t = Instant::now();
        file(&mut e, &mut s, files::SAVE);
        let menu = t.elapsed();
        let mut steps = Vec::new();
        let mut i = 0u32;
        s.tool = Tool::Brush;
        while s.project.saving || s.project.unsaved {
            let t1 = Instant::now();
            let ph = match i {
                0 => Phase::Down,
                _ => Phase::Move,
            };
            e.pointer(
                &mut s,
                ph,
                Sample {
                    x: 200.0 + (i % 400) as f32 * 8.0,
                    y: 1800.0,
                    pressure: 0.7,
                    tilt: (0.0, 0.0),
                    ms: i * 8,
                },
            );
            e.tick(&mut s, Instant::now());
            let _ = e.picture(&s);
            steps.push(t1.elapsed().as_secs_f64() * 1e3);
            i += 1;
            std::thread::sleep(Duration::from_millis(4));
            if t.elapsed() > Duration::from_secs(120) {
                panic!("the save never finished");
            }
        }
        e.pointer(
            &mut s,
            Phase::Up,
            Sample {
                x: 200.0,
                y: 1800.0,
                pressure: 0.0,
                tilt: (0.0, 0.0),
                ms: i * 8,
            },
        );
        ticks(&mut e, &mut s, 2);
        let whole = t.elapsed();
        steps.sort_by(f64::total_cmp);
        let pct = |q: f64| steps[((steps.len() - 1) as f64 * q) as usize];
        let entry = res
            .entry(format!("kept{kept}"))
            .or_insert_with(|| serde_json::json!([]));
        entry.as_array_mut().unwrap().push(serde_json::json!({
            "menuMs": menu.as_secs_f64() * 1e3,
            "saveMs": whole.as_secs_f64() * 1e3,
            "steps": steps.len(),
            "p50": pct(0.5), "p95": pct(0.95), "max": pct(1.0),
        }));
        // (the pen's stroke is unsaved again: settle it for the next round)
        save(&mut e, &mut s);
    }
    res.insert("fileBytes".into(), bytes.into());
    let v = serde_json::Value::Object(res.clone());
    save_json("b2-versions-thread.json", &v);
    eprintln!("{}", serde_json::to_string_pretty(&v).unwrap());
    let med = |k: &str, f: &str| {
        let mut a: Vec<f64> = res[k]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r[f].as_f64().unwrap())
            .collect();
        a.sort_by(f64::total_cmp);
        a[a.len() / 2]
    };
    assert_eq!(
        files::versions::list(&p).len(),
        6,
        "the six saves with versions on (two a round)"
    );
    // the window's part and the pen's steps: no worse with versions on (± 30 % or 5 ms)
    for f in ["menuMs", "p95", "max"] {
        let (off, on) = (med("kept0", f), med("kept20", f));
        assert!(
            on <= off * 1.3 + 5.0,
            "{f}: {on:.1} ms with versions, {off:.1} ms without"
        );
    }
    assert!(
        med("kept20", "p95") < 16.7,
        "the pen's steps during a save: p95 within a frame"
    );
}

// ------------------------------------------------------------------------------------------
// recovery copies

/// While unsaved, a copy every 20 s (Settings' 10 / 0 too), in the app's own state folder,
/// never the project's file; not written again when nothing changed; a save deletes it.
#[test]
#[ignore = "QA: an engine (see the top of this file)"]
fn recovery_copies_every_twenty_seconds() {
    let _g = init();
    wipe_home();
    let (mut e, mut s) = new_project(640, 480, 24);
    let p = out_dir().join("rec.ppstudio");
    save_as(&mut e, &mut s, &p);
    let file_before = std::fs::read(&p).unwrap();
    edit(&mut e, &mut s, 100.0);
    e.tick(&mut s, Instant::now() + Duration::from_secs(18));
    ticks(&mut e, &mut s, 3);
    assert!(recovery_copies().is_empty(), "not before 20 s");
    e.tick(&mut s, Instant::now() + Duration::from_secs(21));
    settle(&mut e, &mut s, Duration::from_secs(10), |_, s| {
        s.project.recovery.is_some()
    })
    .expect("a copy after 20 s");
    let copies = recovery_copies();
    assert_eq!(copies.len(), 1);
    assert!(copies[0].starts_with(home_dir().join("state")));
    assert_eq!(
        files::recovery::of(&copies[0]).as_deref(),
        Some(p.as_path())
    );
    assert_eq!(
        std::fs::read(&p).unwrap(),
        file_before,
        "the project's file untouched"
    );
    let m1 = std::fs::metadata(&copies[0]).unwrap().modified().unwrap();
    // nothing changed: not written again
    std::thread::sleep(Duration::from_millis(20));
    e.tick(&mut s, Instant::now() + Duration::from_secs(45));
    ticks(&mut e, &mut s, 5);
    std::thread::sleep(Duration::from_millis(200));
    ticks(&mut e, &mut s, 2);
    assert_eq!(
        std::fs::metadata(&copies[0]).unwrap().modified().unwrap(),
        m1
    );
    save(&mut e, &mut s);
    assert!(recovery_copies().is_empty(), "saved: the copy goes");
    assert!(
        tree(&recovery_dir()).is_empty(),
        "…and its note: {:?}",
        tree(&recovery_dir())
    );
    // Settings: every 10 s; never
    s.settings.autosave_seconds = 10;
    edit(&mut e, &mut s, 200.0);
    e.tick(&mut s, Instant::now() + Duration::from_secs(11));
    settle(&mut e, &mut s, Duration::from_secs(10), |_, s| {
        s.project.recovery.is_some()
    })
    .expect("a copy after 10 s");
    save(&mut e, &mut s);
    s.settings.autosave_seconds = 0;
    edit(&mut e, &mut s, 300.0);
    e.tick(&mut s, Instant::now() + Duration::from_secs(600));
    ticks(&mut e, &mut s, 5);
    std::thread::sleep(Duration::from_millis(200));
    ticks(&mut e, &mut s, 2);
    assert!(recovery_copies().is_empty(), "0: never");
}

/// Several projects left unsaved (two with files, two never saved): every copy kept and
/// offered at the next start; each recovered exactly, as its project; saved, none left.
#[test]
#[ignore = "QA: engines (see the top of this file)"]
fn several_copies_offered_and_recovered_exactly() {
    let _g = init();
    wipe_home();
    let mut left: Vec<(Option<PathBuf>, Content)> = Vec::new();
    // two projects with files, each left in its own run
    for k in 0..2 {
        let (mut e, mut s) = new_project(400 + k * 16, 300, 12 + k);
        let path = out_dir().join(format!("left-{k}.ppstudio"));
        save_as(&mut e, &mut s, &path);
        edit(&mut e, &mut s, 50.0 + k as f32 * 40.0);
        e.tick(&mut s, Instant::now() + Duration::from_secs(21));
        settle(&mut e, &mut s, Duration::from_secs(10), |_, s| {
            s.project.recovery.is_some()
        })
        .expect("a copy");
        ticks(&mut e, &mut s, 2);
        left.push((Some(path), content(&e, &s)));
        // (the app "crashes": the engine is dropped, nothing more is written)
        drop(e);
    }
    // two never saved in one run (Settings: don't ask; New leaves the first in its copy)
    let (mut e, mut s) = new_project(432, 300, 14);
    s.settings.ask_to_save = false;
    for k in 2..4u32 {
        if k == 3 {
            let id = s.doc_id;
            e.apply(&mut s, &home::new_action(448, 300, 15));
            settle(&mut e, &mut s, Duration::from_secs(10), |_, s| {
                s.doc_id != id
            })
            .unwrap();
        }
        edit(&mut e, &mut s, 50.0 + k as f32 * 40.0);
        e.tick(&mut s, Instant::now() + Duration::from_secs(21));
        settle(&mut e, &mut s, Duration::from_secs(10), |_, s| {
            s.project.recovery.is_some()
        })
        .expect("a copy");
        ticks(&mut e, &mut s, 2);
        left.push((None, content(&e, &s)));
    }
    drop(e);
    assert_eq!(
        recovery_copies().len(),
        4,
        "one copy each: {:?}",
        recovery_copies()
    );
    // the next start: the start page lists all four
    let (mut e, mut s) = start(Settings::default());
    s.home.wait();
    let rec = s.home.data.clone().unwrap().recovery;
    assert_eq!(rec.len(), 4, "{rec:#?}");
    assert!(rec.iter().all(|r| !r.stale));
    let mut names: Vec<_> = rec.iter().map(|r| r.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["Untitled", "Untitled", "left-0", "left-1"]);
    // each recovered: exactly what was left, as its project, unsaved
    for item in &rec {
        let (_, want) = left
            .iter()
            .find(|(p, c)| *p == item.of && Some(c.size) == item.size)
            .expect("a copy of a project left");
        let id = s.doc_id;
        file(
            &mut e,
            &mut s,
            &format!("{}{}", files::RECOVER_OPEN_PATH, item.path.display()),
        );
        // (the one before is unsaved too: "Don't save" leaves it, its copy kept)
        ticks(&mut e, &mut s, 2);
        if s.project.asking.is_some() {
            file(&mut e, &mut s, files::CONFIRM_DISCARD);
        }
        settle(&mut e, &mut s, Duration::from_secs(20), |_, s| {
            s.doc_id != id
        })
        .unwrap_or_else(|| panic!("{} didn't open: {:?}", item.path.display(), s.project.note));
        ticks(&mut e, &mut s, 3);
        same_content(&content(&e, &s), want, &format!("{}: recovered", item.name));
        assert_eq!(s.project.path, item.of);
        assert!(s.project.unsaved);
        assert!(!s.home.shown);
        s.home.show_from_studio();
        ticks(&mut e, &mut s, 1);
    }
    let after_dont_save = recovery_copies().len();
    // recovered and saved: its copy goes
    let (mut e, mut s) = start(Settings::default());
    s.home.wait();
    for item in s.home.data.clone().unwrap().recovery {
        let id = s.doc_id;
        file(
            &mut e,
            &mut s,
            &format!("{}{}", files::RECOVER_OPEN_PATH, item.path.display()),
        );
        ticks(&mut e, &mut s, 2);
        if s.project.asking.is_some() {
            file(&mut e, &mut s, files::CONFIRM_DISCARD);
        }
        settle(&mut e, &mut s, Duration::from_secs(20), |_, s| {
            s.doc_id != id
        })
        .unwrap();
        match &item.of {
            Some(_) => {
                save(&mut e, &mut s);
            }
            None => {
                let to = out_dir().join(format!("saved-{}.ppstudio", s.doc_id));
                save_as(&mut e, &mut s, &to)
            }
        }
        assert!(!item.path.exists(), "{}: saved, the copy goes", item.name);
    }
    assert!(recovery_copies().is_empty(), "{:?}", recovery_copies());
    save_json(
        "b2-recovery.json",
        &serde_json::json!({"copiesAfterDontSave": after_dont_save}),
    );
}

/// Leaving changes on purpose (Don't save) deletes the copy; Settings' "don't ask" keeps
/// one; the start page's Discard deletes one.
#[test]
#[ignore = "QA: an engine (see the top of this file)"]
fn copies_go_when_changes_are_let_go() {
    let _g = init();
    wipe_home();
    let (mut e, mut s) = new_project(400, 300, 24);
    let p = out_dir().join("letgo.ppstudio");
    save_as(&mut e, &mut s, &p);
    edit(&mut e, &mut s, 100.0);
    e.tick(&mut s, Instant::now() + Duration::from_secs(21));
    settle(&mut e, &mut s, Duration::from_secs(10), |_, s| {
        s.project.recovery.is_some()
    })
    .unwrap();
    assert_eq!(recovery_copies().len(), 1);
    // Quit, Don't save
    file(&mut e, &mut s, files::QUIT);
    ticks(&mut e, &mut s, 2);
    assert!(s.project.asking.is_some(), "Quit with unsaved changes asks");
    file(&mut e, &mut s, files::CONFIRM_DISCARD);
    ticks(&mut e, &mut s, 3);
    assert!(s.quit_now, "…and quits");
    assert!(recovery_copies().is_empty(), "Don't save: no copy left");
    // ask_to_save off: the changes are kept in a copy, offered next time
    let (mut e, mut s) = new_project(400, 300, 24);
    s.settings.ask_to_save = false;
    save_as(&mut e, &mut s, &p);
    edit(&mut e, &mut s, 150.0);
    file(&mut e, &mut s, files::QUIT);
    ticks(&mut e, &mut s, 3);
    assert!(s.project.asking.is_none() && s.quit_now);
    let c = recovery_copies();
    assert_eq!(c.len(), 1, "not asking: a copy kept");
    let want = content(&e, &s);
    drop(e);
    let (mut e, mut s) = start(Settings::default());
    s.home.wait();
    let rec = s.home.data.clone().unwrap().recovery;
    assert_eq!(rec.len(), 1);
    let id = s.doc_id;
    file(
        &mut e,
        &mut s,
        &format!("{}{}", files::RECOVER_OPEN_PATH, rec[0].path.display()),
    );
    settle(&mut e, &mut s, Duration::from_secs(20), |_, s| {
        s.doc_id != id
    })
    .unwrap();
    ticks(&mut e, &mut s, 3);
    same_content(&content(&e, &s), &want, "kept without asking, recovered");
    // Discard from the start page
    s.home.show_from_studio();
    file(
        &mut e,
        &mut s,
        &format!("{}{}", files::RECOVER_DISCARD_PATH, c[0].display()),
    );
    assert!(recovery_copies().is_empty());
    assert!(
        tree(&recovery_dir()).is_empty(),
        "{:?}",
        tree(&recovery_dir())
    );
}

// ------------------------------------------------------------------------------------------
// Import a picture as a layer

fn write_picture(path: &Path, w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(&f(x, y));
        }
    }
    let ext = path.extension().unwrap().to_str().unwrap().to_string();
    let img = image::RgbaImage::from_raw(w, h, px.clone()).unwrap();
    match ext.as_str() {
        "jpg" => image::DynamicImage::ImageRgba8(img)
            .to_rgb8()
            .save(path)
            .unwrap(),
        _ => img.save(path).unwrap(),
    }
    px
}

/// Imports `pic` through File › Import… and keeps it where it lands. The new layer's id.
fn import(e: &mut Engine, s: &mut State, pic: &Path) -> Option<u32> {
    let before = e.painter.layers().len();
    answer(Some(pic));
    file(e, s, files::IMPORT);
    let ok = settle(e, s, Duration::from_secs(30), |e, s| {
        e.painter.layers().len() == before + 1 || !s.project.note.is_empty()
    });
    answer(None);
    ok?;
    if e.painter.layers().len() != before + 1 {
        return None;
    }
    assert_eq!(s.tool, Tool::Transform, "the picture floats, ready to move");
    e.apply(s, &Action::Other("Transform: commit".into()));
    ticks(e, s, 3);
    Some(e.painter.active_layer())
}

/// PNG (with transparency), JPEG, WebP: a new layer named after the file, the picture
/// centred at its own size, its alpha kept; a picture bigger than the canvas fits inside
/// it, its shape kept; undo takes it away; a damaged file says why.
#[test]
#[ignore = "QA: an engine (see the top of this file)"]
fn import_pictures_as_layers() {
    let _g = init();
    wipe_home();
    let d = out_dir().join("pictures");
    std::fs::create_dir_all(&d).unwrap();
    let (cw, ch) = (640u32, 480u32);
    let mut res = serde_json::Map::new();
    let pattern = |x: u32, y: u32| -> [u8; 4] {
        let a = if x < 20 {
            0
        } else if x < 40 {
            128
        } else {
            255
        };
        [(x * 3 % 256) as u8, (y * 5 % 256) as u8, 200, a]
    };
    for (name, w, h, tol) in [
        ("pic-png.png", 200u32, 100u32, 2i32),
        ("pic-webp.webp", 160, 120, 2),
        ("pic-jpg.jpg", 120, 80, 3),
    ] {
        let (mut e, mut s) = new_project(cw, ch, 24);
        let pic = d.join(name);
        let mut src = write_picture(&pic, w, h, pattern);
        if name.ends_with("jpg") {
            // (lossy: what the file decodes to is the reference)
            src = image::open(&pic).unwrap().to_rgba8().into_raw();
        }
        let before_layers = s.layers.len();
        let id =
            import(&mut e, &mut s, &pic).unwrap_or_else(|| panic!("{name}: {:?}", s.project.note));
        assert_eq!(s.layers.len(), before_layers + 1);
        let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
        assert_eq!(
            l.props.name,
            Path::new(name).file_stem().unwrap().to_str().unwrap()
        );
        assert!(s.project.unsaved, "{name}: an unsaved change");
        let px = e.painter.layer_rgba(id);
        let (ox, oy) = ((cw - w) / 2, (ch - h) / 2);
        let mut worst = 0i32;
        let mut outside = 0usize;
        for y in 0..ch {
            for x in 0..cw {
                let o = ((y * cw + x) * 4) as usize;
                let inside = x >= ox && x < ox + w && y >= oy && y < oy + h;
                if !inside {
                    outside += (px[o + 3] != 0) as usize;
                    continue;
                }
                let si = (((y - oy) * w + (x - ox)) * 4) as usize;
                let sa = if name.ends_with("jpg") {
                    255
                } else {
                    src[si + 3] as i32
                };
                worst = worst.max((px[o + 3] as i32 - sa).abs());
                if sa >= 128 {
                    for c in 0..3 {
                        worst = worst.max((px[o + c] as i32 - src[si + c] as i32).abs());
                    }
                }
            }
        }
        res.insert(
            name.into(),
            serde_json::json!({"worst": worst, "outside": outside}),
        );
        assert_eq!(outside, 0, "{name}: nothing outside the picture");
        assert!(worst <= tol, "{name}: off by {worst}");
        // undo: gone
        let n = e.painter.layers().len();
        for _ in 0..4 {
            if e.painter.layers().len() < n
                || e.painter
                    .layer_rgba(id)
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .all(|&a| a == 0)
            {
                break;
            }
            e.apply(&mut s, &Action::Undo);
            ticks(&mut e, &mut s, 2);
        }
        let gone = e.painter.layers().len() < n
            || e.painter
                .layer_rgba(id)
                .iter()
                .skip(3)
                .step_by(4)
                .all(|&a| a == 0);
        assert!(gone, "{name}: undo takes the picture away");
    }
    // bigger than the canvas: fits inside, its shape kept
    let (mut e, mut s) = new_project(cw, ch, 24);
    let big = d.join("big.png");
    write_picture(&big, 3200, 800, |_, _| [10, 200, 30, 255]);
    let id = import(&mut e, &mut s, &big).expect("a big picture imports");
    let px = e.painter.layer_rgba(id);
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..ch {
        for x in 0..cw {
            if px[((y * cw + x) * 4 + 3) as usize] > 128 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    let (bw, bh) = (x1 + 1 - x0, y1 + 1 - y0);
    res.insert("big".into(), serde_json::json!({"box": [x0, y0, bw, bh]}));
    assert!(
        bw == cw && (bh as i32 - 160).abs() <= 1,
        "fitted to {bw} × {bh}"
    );
    assert!((y0 as i32 - 160).abs() <= 1, "centred: y {y0}");
    // a damaged file, a missing one: a note, no layer
    let bad = d.join("bad.png");
    std::fs::write(&bad, b"\x89PNG\r\n\x1a\n not really").unwrap();
    let n = e.painter.layers().len();
    s.project.note.clear();
    assert!(import(&mut e, &mut s, &bad).is_none());
    assert_eq!(e.painter.layers().len(), n);
    assert!(!s.project.note.is_empty(), "a damaged picture says why");
    // a picture that would take gigabytes when decoded: refused, no crash
    let bomb = d.join("bomb.png");
    {
        let f = std::io::BufWriter::new(std::fs::File::create(&bomb).unwrap());
        let mut enc = png::Encoder::new(f, 30000, 30000);
        enc.set_color(png::ColorType::Rgba);
        let mut w = enc.write_header().unwrap().into_stream_writer().unwrap();
        let row = vec![0u8; 30000 * 4];
        use std::io::Write;
        for _ in 0..30000 {
            w.write_all(&row).unwrap();
        }
        w.finish().unwrap();
    }
    s.project.note.clear();
    let t = Instant::now();
    let r = import(&mut e, &mut s, &bomb);
    res.insert(
        "30000x30000".into(),
        serde_json::json!({"imported": r.is_some(), "note": s.project.note, "ms": t.elapsed().as_millis()}),
    );
    let _ = std::fs::remove_file(&bomb);
    // not from the start page
    let (mut e, mut s) = start(Settings::default());
    let n = e.painter.layers().len();
    answer(Some(&big));
    file(&mut e, &mut s, files::IMPORT);
    ticks(&mut e, &mut s, 5);
    answer(None);
    assert_eq!(
        e.painter.layers().len(),
        n,
        "Import does nothing on the start page"
    );
    save_json("b2-import.json", &serde_json::Value::Object(res));
}

// ------------------------------------------------------------------------------------------
// Project settings

/// The project's frame rate changed (as Project settings changes it): unsaved, saved in
/// the file, and opened again as it was.
#[test]
#[ignore = "QA: an engine (see the top of this file)"]
fn project_settings_frame_rate_is_saved() {
    let _g = init();
    wipe_home();
    let (mut e, mut s) = new_project(400, 300, 24);
    let p = out_dir().join("fps.ppstudio");
    save_as(&mut e, &mut s, &p);
    shell::dialogs::open_project_settings(&mut s);
    assert!(s.dialogs.project.open);
    assert_eq!(s.dialogs.project.fps, "24");
    s.fps = 12;
    ticks(&mut e, &mut s, 3);
    assert!(s.project.unsaved, "a new frame rate is an unsaved change");
    save(&mut e, &mut s);
    assert_eq!(Project::peek(&p).unwrap().0.timeline.fps, 12);
    let (mut e2, mut s2) = start(Settings::default());
    s2.project.startup = Some(p.clone());
    let id = s2.doc_id;
    settle(&mut e2, &mut s2, Duration::from_secs(20), |_, s| {
        s.doc_id != id
    })
    .unwrap();
    assert_eq!(s2.fps, 12);
}

/// The first recovery copy after a project opens (its drawings are read in on the window's
/// thread then), with the pen drawing: each pen step's time (pointer + tick + picture)
/// around it, against the same steps with no copy due. `PP_B2_BIG` = the project (else a
/// generated 4K one with eight layers).
#[test]
#[ignore = "QA: a 4K project (see the top of this file)"]
fn recovery_copy_while_drawing() {
    let _g = init();
    wipe_home();
    let p = out_dir().join("rec-4k.ppstudio");
    match std::env::var_os("PP_B2_BIG") {
        Some(src) => {
            std::fs::copy(src, &p).unwrap();
        }
        None => {
            let (mut e, mut s) = new_project(3840, 2160, 24);
            for l in 0..8 {
                if l > 0 {
                    e.apply(&mut s, &Action::NewLayer);
                    ticks(&mut e, &mut s, 2);
                }
                for k in 0..6 {
                    stroke(&mut e, &mut s, 100.0 + (l * 6 + k) as f32 * 40.0);
                }
            }
            save_as(&mut e, &mut s, &p);
        }
    }
    let mut res = serde_json::Map::new();
    for (round, copy_due) in [
        (0, true),
        (1, false),
        (2, true),
        (3, false),
        (4, true),
        (5, false),
    ] {
        wipe_home();
        let (mut e, mut s) = start(Settings::default());
        let id = s.doc_id;
        s.project.startup = Some(p.clone());
        settle(&mut e, &mut s, Duration::from_secs(120), |_, s| {
            s.doc_id != id
        })
        .unwrap();
        ticks(&mut e, &mut s, 3);
        let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
        // the pen down, 4 ms apart; the copy falls due 30 steps in
        s.tool = Tool::Brush;
        let start_at = Instant::now();
        let mut steps = Vec::new();
        let mut copy_step = None;
        let shift = if copy_due {
            Duration::from_secs(25)
        } else {
            Duration::ZERO
        };
        for i in 0..250u32 {
            let ph = match i {
                0 => Phase::Down,
                249 => Phase::Up,
                _ => Phase::Move,
            };
            let t1 = Instant::now();
            e.pointer(
                &mut s,
                ph,
                Sample {
                    x: w * 0.1 + (i % 200) as f32 * w * 0.004,
                    y: h * 0.5 + (i / 200) as f32 * 30.0,
                    pressure: 0.7,
                    tilt: (0.0, 0.0),
                    ms: i * 4,
                },
            );
            // (the clock jumps 25 s ahead at step 30: the copy is due)
            let now = if i >= 30 {
                Instant::now() + shift
            } else {
                Instant::now()
            };
            e.tick(&mut s, now);
            let _ = e.picture(&s);
            steps.push(t1.elapsed().as_secs_f64() * 1e3);
            if copy_step.is_none() && s.project.recovery.is_some() {
                copy_step = Some(i);
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        // the copy after the pen's up (the stroke done: the tick writes it)
        let t2 = Instant::now();
        let mut after = Vec::new();
        for _ in 0..60 {
            let t1 = Instant::now();
            e.tick(&mut s, Instant::now() + shift);
            let _ = e.picture(&s);
            after.push(t1.elapsed().as_secs_f64() * 1e3);
            std::thread::sleep(Duration::from_millis(4));
        }
        let wrote = copy_due
            && settle(&mut e, &mut s, Duration::from_secs(60), |_, s| {
                s.project.recovery.is_some()
            })
            .is_some();
        let mut sorted = steps.clone();
        sorted.sort_by(f64::total_cmp);
        let mx = |v: &[f64]| v.iter().cloned().fold(0.0, f64::max);
        res.insert(
            format!("round{round}-{}", if copy_due { "copy" } else { "none" }),
            serde_json::json!({
                "penP50": sorted[sorted.len() / 2],
                "penP95": sorted[sorted.len() * 95 / 100],
                "penMax": mx(&steps),
                "penSlowestStep": steps.iter().position(|&x| x == mx(&steps)),
                "penOver8ms": steps.iter().enumerate().filter(|(_, x)| **x > 8.0).map(|(i, x)| format!("{i}:{x:.1}")).collect::<Vec<_>>(),
                "afterUpMax": mx(&after),
                "afterUpSlowest": after.iter().position(|&x| x == mx(&after)),
                "copyWritten": wrote,
                "copyStep": copy_step,
                "totalS": start_at.elapsed().as_secs_f64(),
                "sinceUpMs": t2.elapsed().as_secs_f64() * 1e3,
            }),
        );
    }
    let v = serde_json::Value::Object(res.clone());
    save_json("b2-recovery-thread.json", &v);
    eprintln!("{}", serde_json::to_string_pretty(&v).unwrap());
    // the window's loop during the copy: within a frame at 60 Hz
    let worst = res
        .iter()
        .filter(|(k, _)| k.ends_with("copy"))
        .map(|(_, r)| {
            r["afterUpMax"]
                .as_f64()
                .unwrap()
                .max(r["penMax"].as_f64().unwrap())
        })
        .fold(0.0, f64::max);
    assert!(
        res.iter()
            .filter(|(k, _)| k.ends_with("copy"))
            .all(|(_, r)| r["copyWritten"] == true),
        "a copy each time"
    );
    assert!(
        worst < 16.7,
        "the window's loop held up {worst:.1} ms by the recovery copy"
    );
}

/// A project the current app wrote (the test projects in `PP_QA_FIXTURES`), opened and not
/// touched: nothing unsaved, so no "Save first?" on Quit and no recovery copy 20 s later.
#[test]
#[ignore = "QA: PP_QA_FIXTURES (see the top of this file)"]
fn an_untouched_project_has_nothing_unsaved() {
    let _g = init();
    let Some(dir) = std::env::var_os("PP_QA_FIXTURES").map(PathBuf::from) else {
        eprintln!("skipped: PP_QA_FIXTURES not set");
        return;
    };
    let mut bad = Vec::new();
    let mut list: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ppstudio"))
        .collect();
    list.sort();
    for p in list {
        wipe_home();
        let (mut e, mut s) = start(Settings::default());
        let id = s.doc_id;
        answer(Some(&p));
        file(&mut e, &mut s, files::OPEN);
        settle(&mut e, &mut s, Duration::from_secs(60), |_, s| {
            s.doc_id != id
        })
        .unwrap_or_else(|| panic!("{} didn't open", p.display()));
        answer(None);
        ticks(&mut e, &mut s, 10);
        let unsaved = s.project.unsaved;
        e.tick(&mut s, Instant::now() + Duration::from_secs(25));
        settle(&mut e, &mut s, Duration::from_secs(5), |_, s| {
            s.project.recovery.is_some()
        });
        let copy = !recovery_copies().is_empty();
        file(&mut e, &mut s, files::QUIT);
        ticks(&mut e, &mut s, 2);
        let asks = s.project.asking.is_some();
        if unsaved || copy || asks {
            bad.push(format!(
                "{}: unsaved {unsaved}, recovery copy {copy}, Quit asks {asks}",
                p.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
