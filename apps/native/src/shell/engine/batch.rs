//! Batch export (S23-T11): a queue of projects, or cuts of them, each exported in a format
//! and stage of its own, one after another on a thread of their own while the app goes on
//! being used; a failed item is reported and the queue carries on. `krayumi --export` does
//! the same from the command line.
//!
//! Each item is read from its saved file into an engine of its own (the window's engine and
//! project are never touched), and exported as the Export window would.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::Engine;
use super::export::{self, Status};
use super::frames::cuts;
use crate::state::State;

pub use krayumi_export::Format;

/// "Batch: …" actions; opens the window.
pub const PREFIX: &str = "Batch: ";
pub const OPEN: &str = "Batch export…";
pub const CLOSE: &str = "Batch close";

/// The formats offered (a picture sequence, an animation or a video).
pub const FORMATS: [Format; 6] = [
    Format::Mp4,
    Format::Gif,
    Format::Png,
    Format::Webm,
    Format::Prores,
    Format::Apng,
];

/// The stages an item can be exported at ([`export::SHOWS`]' first two).
pub const STAGES: [&str; 2] = ["Every layer", "Final"];

/// What to export.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    /// one cut (scene, cut, its name), or every scene
    pub cut: Option<(usize, usize, String)>,
    pub format: Format,
    /// an index into [`STAGES`]
    pub stage: usize,
    pub state: ItemState,
    /// a video without the cut's sound (the editor's hand-off lays the sound itself)
    pub silent: bool,
    /// the cut's first and last frames held longer, before and after (handles)
    pub pad: (u32, u32),
}

impl Item {
    pub fn new(path: PathBuf, cut: Option<(usize, usize, String)>) -> Item {
        Item {
            path,
            cut,
            format: Format::Mp4,
            stage: 1,
            state: ItemState::Waiting,
            silent: false,
            pad: (0, 0),
        }
    }

    /// The item as the list shows it: the project's name, and the cut if one.
    pub fn label(&self) -> String {
        let name = self
            .path
            .file_stem()
            .map_or_else(|| "?".to_string(), |n| n.to_string_lossy().into_owned());
        match &self.cut {
            Some((_, _, c)) => format!("{name} · {c}"),
            None => name,
        }
    }

    /// The file it writes, in `dir`.
    pub fn out_path(&self, dir: &Path) -> PathBuf {
        let mut stem = self.path.file_stem().map_or_else(
            || "export".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        if let Some((_, _, c)) = &self.cut {
            stem = format!("{stem} {c}");
        }
        let stem = stem.replace(['/', '\\', ':'], "-");
        dir.join(format!("{stem}.{}", self.format.extension()))
    }
}

/// Each item's file, in `dir` (none: beside its project): two that would have the same
/// name get " (2)", " (3)"… so none writes over another.
pub fn out_paths(items: &[&Item], dir: Option<&Path>) -> Vec<PathBuf> {
    let mut used: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    items
        .iter()
        .map(|i| {
            let d = dir
                .map(Path::to_path_buf)
                .or_else(|| i.path.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let first = i.out_path(&d);
            let mut p = first.clone();
            let mut n = 2;
            while used.contains(&p) {
                let stem = first
                    .file_stem()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                p = first.with_file_name(format!("{stem} ({n}).{}", i.format.extension()));
                n += 1;
            }
            used.insert(p.clone());
            p
        })
        .collect()
}

/// Where an item has got.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemState {
    Waiting,
    /// frames done and in all
    Running(u32, u32),
    Done(PathBuf),
    Failed(String),
    /// stopped before its turn
    Stopped,
}

/// The Batch export window ([`State::batch`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BatchUi {
    pub open: bool,
    pub items: Vec<Item>,
    /// where the files go (none: beside each project)
    pub folder: Option<PathBuf>,
    pub running: bool,
    pub note: String,
}

impl BatchUi {
    /// The report: how many written, how many failed.
    pub fn summary(&self) -> String {
        let done = self
            .items
            .iter()
            .filter(|i| matches!(i.state, ItemState::Done(_)))
            .count();
        let failed = self
            .items
            .iter()
            .filter(|i| matches!(i.state, ItemState::Failed(_)))
            .count();
        let mut t = format!("{done} of {} exported", self.items.len());
        if failed > 0 {
            t.push_str(&format!(", {failed} failed (see each)"));
        }
        t + "."
    }
}

/// What the queue's thread says.
#[derive(Debug)]
pub enum Msg {
    State(usize, ItemState),
    Finished,
}

/// The queue running ([`Engine::batch`]).
pub struct Runner {
    pub rx: mpsc::Receiver<Msg>,
    pub stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("batch::Runner")
    }
}

/// Exports one item into `dir` (none: beside its project), saying how far it's got.
pub fn export_one(
    item: &Item,
    out: &Path,
    settings: &crate::settings::Settings,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<PathBuf, String> {
    let bytes = std::fs::read(&item.path).map_err(|e| format!("couldn't read it: {e}"))?;
    let mut s = State::demo();
    // (the person's own settings: export quality, credits, their name)
    s.settings = settings.clone();
    let mut e = Engine::new(64, 64);
    let (doc, _) = super::files::load::open_bytes(&mut e, &mut s, &bytes, None, Instant::now())
        .map_err(|e| format!("couldn't open it: {e}"))?;
    e.files.doc = doc;
    let t = Instant::now();
    while !e.frames.ready && t.elapsed() < Duration::from_secs(30) {
        e.tick(&mut s, Instant::now());
    }
    match &item.cut {
        Some((si, ci, label)) => {
            // (the cut of that name in the saved file: where it was if it's still there,
            // else wherever it is now)
            let named = |a: usize, b: usize| {
                s.cuts
                    .scenes
                    .get(a)
                    .and_then(|sc| {
                        sc.cuts
                            .get(b)
                            .map(|c| format!("{} {}", sc.name, c.name) == *label)
                    })
                    .unwrap_or(false)
            };
            let at =
                if named(*si, *ci) {
                    Some((*si, *ci))
                } else {
                    s.cuts.scenes.iter().enumerate().find_map(|(a, sc)| {
                        (0..sc.cuts.len()).find(|b| named(a, *b)).map(|b| (a, b))
                    })
                };
            let Some((si, ci)) = at else {
                return Err(
                    "that cut isn't in the saved project (save it, then add its cuts again)".into(),
                );
            };
            cuts::go(&mut e, &mut s, si, ci, 0);
            e.tick(&mut s, Instant::now());
            s.export.scope = 0;
        }
        None => s.export.scope = 2,
    }
    s.export.loop_only = false;
    s.export.format = item.format;
    s.export.show = item.stage.min(STAGES.len() - 1);
    s.export.size = 0;
    s.export.files = export::Files::Usual;
    s.export.fps = s.fps.max(1);
    s.export.no_sound = item.silent;
    s.export.pad = if item.cut.is_some() { item.pad } else { (0, 0) };
    s.export.status = Status::Idle;
    let out = out.to_path_buf();
    export::start(&mut e, &mut s, out.clone());
    loop {
        if stop.load(Ordering::Relaxed) {
            e.apply(
                &mut s,
                &crate::state::Action::Other(export::ops::CANCEL.into()),
            );
            e.tick(&mut s, Instant::now());
            return Err("stopped".into());
        }
        match &s.export.status {
            Status::Done(p) => return Ok(p.clone()),
            Status::Failed(why) => return Err(why.clone()),
            Status::Running { done, total } => progress(*done, *total),
            _ => {}
        }
        if !e.exporter.busy() && !matches!(s.export.status, Status::Running { .. }) {
            return match &s.export.status {
                Status::Done(p) => Ok(p.clone()),
                Status::Failed(why) => Err(why.clone()),
                _ => Ok(out),
            };
        }
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Starts the queue: its waiting items (and those that failed before), one after another.
pub fn start(e: &mut Engine, s: &mut State) {
    if e.batch.is_some() {
        return;
    }
    let todo: Vec<(usize, Item)> = s
        .batch
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| !matches!(i.state, ItemState::Done(_)))
        .map(|(k, i)| (k, i.clone()))
        .collect();
    if todo.is_empty() {
        s.batch.note = "Nothing waiting: add projects or cuts first.".into();
        return;
    }
    for (k, _) in &todo {
        s.batch.items[*k].state = ItemState::Waiting;
    }
    let all: Vec<&Item> = s.batch.items.iter().collect();
    let outs = out_paths(&all, s.batch.folder.as_deref());
    let settings = s.settings.clone();
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    std::thread::Builder::new()
        .name("batch export".into())
        .spawn(move || {
            for (k, item) in todo {
                if stop2.load(Ordering::Relaxed) {
                    let _ = tx.send(Msg::State(k, ItemState::Stopped));
                    continue;
                }
                let _ = tx.send(Msg::State(k, ItemState::Running(0, 0)));
                let mut last = Instant::now();
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    export_one(&item, &outs[k], &settings, &stop2, &mut |d, n| {
                        if last.elapsed() > Duration::from_millis(100) {
                            last = Instant::now();
                            let _ = tx.send(Msg::State(k, ItemState::Running(d, n)));
                        }
                    })
                }))
                .unwrap_or_else(|_| Err("the export crashed".into()));
                let st = match r {
                    Ok(p) => ItemState::Done(p),
                    Err(why) if why == "stopped" => ItemState::Stopped,
                    Err(why) => ItemState::Failed(why),
                };
                let _ = tx.send(Msg::State(k, st));
            }
            let _ = tx.send(Msg::Finished);
        })
        .ok();
    e.batch = Some(Runner { rx, stop });
    s.batch.running = true;
    s.batch.note.clear();
}

/// The queue's news in.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(r) = &e.batch else {
        return false;
    };
    let mut finished = false;
    let mut changed = false;
    while let Ok(m) = r.rx.try_recv() {
        changed = true;
        match m {
            Msg::State(k, st) => {
                if let Some(i) = s.batch.items.get_mut(k) {
                    i.state = st;
                }
            }
            Msg::Finished => finished = true,
        }
    }
    if finished {
        e.batch = None;
        s.batch.running = false;
        s.batch.note = s.batch.summary();
    }
    changed
}

/// Carries out "Batch: …" and the window's opening and closing.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.batch.open = true;
        return true;
    }
    if name == CLOSE {
        s.batch.open = false;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (what, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let b = &mut s.batch;
    match what {
        "add" => {
            let p = PathBuf::from(arg.trim());
            if !b.items.iter().any(|i| i.path == p && i.cut.is_none()) {
                b.items.push(Item::new(p, None));
            }
        }
        // the open project's cuts (its saved file)
        "add-cuts" | "add-project" => {
            let Some(path) = s.project.path.clone() else {
                s.batch.note = "Save the project first: the queue exports saved files.".into();
                return true;
            };
            if what == "add-project" {
                if !s
                    .batch
                    .items
                    .iter()
                    .any(|i| i.path == path && i.cut.is_none())
                {
                    s.batch.items.push(Item::new(path, None));
                }
            } else {
                for (si, sc) in s.cuts.scenes.iter().enumerate() {
                    for (ci, c) in sc.cuts.iter().enumerate() {
                        let label = format!("{} {}", sc.name, c.name);
                        let cut = Some((si, ci, label));
                        if !s.batch.items.iter().any(|i| i.path == path && i.cut == cut) {
                            s.batch.items.push(Item::new(path.clone(), cut));
                        }
                    }
                }
            }
            if s.project.unsaved {
                s.batch.note = "Exported as last saved: save to include the latest changes.".into();
            }
        }
        "remove" => {
            if let Ok(k) = arg.trim().parse::<usize>()
                && k < b.items.len()
                && !b.running
            {
                b.items.remove(k);
            }
        }
        "clear" if !b.running => b.items.clear(),
        "format" | "stage" => {
            let mut it = arg.split_whitespace();
            let (Some(k), Some(v)) = (
                it.next().and_then(|x| x.parse::<usize>().ok()),
                it.next().and_then(|x| x.parse::<usize>().ok()),
            ) else {
                return false;
            };
            let Some(i) = b.items.get_mut(k) else {
                return false;
            };
            if what == "format" {
                i.format = FORMATS[v % FORMATS.len()];
            } else {
                i.stage = v % STAGES.len();
            }
            if !matches!(i.state, ItemState::Running(..)) {
                i.state = ItemState::Waiting;
            }
        }
        "folder" => {
            let a = arg.trim();
            b.folder = (!a.is_empty()).then(|| PathBuf::from(a));
        }
        "start" => start(e, s),
        "stop" => {
            if let Some(r) = &e.batch {
                r.stop.store(true, Ordering::Relaxed);
            }
        }
        _ => return false,
    }
    true
}

/// `krayumi --export a.ppstudio b.ppstudio … [--format mp4] [--stage final|all] [--out-dir d]`:
/// each project exported in turn, a line each; the exit code says if any failed.
pub fn command_line(
    paths: &[PathBuf],
    format: &str,
    stage: &str,
    dir: Option<&Path>,
) -> Result<(), String> {
    let format = FORMATS
        .iter()
        .copied()
        .find(|f| f.extension() == format || format!("{f:?}").eq_ignore_ascii_case(format))
        .ok_or_else(|| format!("no format {format}: mp4, gif, png, webm, mov or apng"))?;
    let stage = match stage {
        "final" => 1,
        "all" | "every" => 0,
        other => return Err(format!("no stage {other}: final or all")),
    };
    if paths.is_empty() {
        return Err("--export needs projects (.ppstudio files) to export".into());
    }
    let stop = AtomicBool::new(false);
    let settings = crate::settings::load();
    let items: Vec<Item> = paths
        .iter()
        .map(|p| {
            let mut item = Item::new(p.clone(), None);
            item.format = format;
            item.stage = stage;
            item
        })
        .collect();
    let outs = out_paths(&items.iter().collect::<Vec<_>>(), dir);
    let mut failed = 0;
    for (k, (p, item)) in paths.iter().zip(&items).enumerate() {
        let r = export_one(item, &outs[k], &settings, &stop, &mut |_, _| {});
        match r {
            Ok(out) => println!(
                "[{}/{}] {} → {}",
                k + 1,
                paths.len(),
                p.display(),
                out.display()
            ),
            Err(why) => {
                failed += 1;
                println!("[{}/{}] {}: FAILED: {why}", k + 1, paths.len(), p.display());
            }
        }
    }
    if failed > 0 {
        Err(format!("{failed} of {} failed", paths.len()))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small project of `n` frames written to `path`: a square moving across.
    fn project(path: &Path, n: u32) {
        let (w, h) = (64u32, 48u32);
        let mut p = ppstudio::Project::new("Krayumi test", "2026-12-10T10:00:00Z", w, h, 12);
        let layer: ppstudio::Layer = serde_json::from_value(serde_json::json!({
            "id": 1, "name": "Ink", "visible": true, "opacity": 1.0, "blend": "normal",
            "locked": false, "alphaLock": false, "clip": false
        }))
        .unwrap();
        p.manifest.layers = vec![layer];
        let mut frames = Vec::new();
        for f in 0..n {
            let mut px = vec![0u8; (w * h * 4) as usize];
            for y in 10..30 {
                for x in (f * 4)..(f * 4 + 12).min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 4].copy_from_slice(&[230, 70, 50, 255]);
                }
            }
            let id = format!("D{f}");
            p.put_drawing(&id, &px, None).unwrap();
            frames.push(ppstudio::Frame {
                cels: [(1, id)].into(),
                hold: 1,
            });
        }
        p.manifest.timeline.frames = frames;
        let mut buf = std::io::Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        std::fs::write(path, buf.into_inner()).unwrap();
    }

    /// Done when: ten projects export (to MP4 where FFmpeg can, else GIF) from one queue
    /// while the window's own engine goes on ticking, and a damaged one fails without
    /// stopping the rest.
    #[test]
    fn ten_projects_export_from_one_queue_and_a_bad_one_is_reported() {
        let d = std::env::temp_dir().join(format!("pp-batch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let mp4 = krayumi_export::find_ffmpeg()
            .is_some_and(|f| krayumi_export::video_formats(&f).contains(&Format::Mp4));
        let format = if mp4 { Format::Mp4 } else { Format::Gif };
        let mut s = State::demo();
        let mut e = Engine::new(64, 64);
        e.tick(&mut s, Instant::now());
        for k in 0..10 {
            let p = d.join(format!("shot {k}.ppstudio"));
            project(&p, 6);
            let mut it = Item::new(p, None);
            it.format = format;
            s.batch.items.push(it);
            if k == 4 {
                // a damaged one in the middle
                let bad = d.join("broken.ppstudio");
                std::fs::write(&bad, b"not a project").unwrap();
                s.batch.items.push(Item::new(bad, None));
            }
        }
        assert!(apply(
            &mut e,
            &mut s,
            &format!("{PREFIX}folder {}", out.display())
        ));
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}start")));
        assert!(s.batch.running);
        // the window goes on: its ticks stay short while the queue works
        let t = Instant::now();
        let mut longest = Duration::ZERO;
        while s.batch.running && t.elapsed() < Duration::from_secs(240) {
            let t0 = Instant::now();
            e.tick(&mut s, Instant::now());
            longest = longest.max(t0.elapsed());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!s.batch.running, "the queue finished");
        assert!(
            longest < Duration::from_millis(250),
            "a tick took {longest:?}"
        );
        let failed: Vec<&Item> = s
            .batch
            .items
            .iter()
            .filter(|i| matches!(i.state, ItemState::Failed(_)))
            .collect();
        assert_eq!(failed.len(), 1, "{:?}", s.batch.items);
        assert!(failed[0].path.ends_with("broken.ppstudio"));
        for i in s
            .batch
            .items
            .iter()
            .filter(|i| !i.path.ends_with("broken.ppstudio"))
        {
            let ItemState::Done(p) = &i.state else {
                panic!("{:?}", i.state)
            };
            assert!(p.starts_with(&out), "{p:?}");
            assert!(std::fs::metadata(p).unwrap().len() > 100, "{p:?} written");
        }
        assert!(
            s.batch.note.starts_with("10 of 11 exported, 1 failed"),
            "{}",
            s.batch.note
        );
        // two of the same name: two files, not one written over
        let a = Item::new(d.join("x/shot.ppstudio"), None);
        let b = Item::new(d.join("y/shot.ppstudio"), None);
        let outs = out_paths(&[&a, &b], Some(&out));
        assert_ne!(outs[0], outs[1]);
        assert!(
            outs[1].to_string_lossy().ends_with("shot (2).mp4"),
            "{outs:?}"
        );
        // the command line: the same, a line each, failing when one did
        let paths = vec![d.join("shot 0.ppstudio"), d.join("broken.ppstudio")];
        let r = command_line(&paths, "gif", "final", Some(&out));
        assert!(r.is_err_and(|e| e.contains("1 of 2 failed")));
        assert!(command_line(&paths[..1], "gif", "all", Some(&out)).is_ok());
        assert!(command_line(&paths[..1], "bmp", "final", Some(&out)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
