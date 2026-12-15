//! Branches (S15-T06): versions of the project that split from one point and go on side
//! by side, like save points that fork. File › Versions… › Branches:
//!
//! - **New branch from here**: the project as it is now is kept as the branch you were on,
//!   and you carry on in the new one (from the same picture).
//! - **Switch**: the branch you're on is put aside and the other one opens in its place
//!   (each keeps its own layers, frames and strokes; undo starts afresh).
//! - **Compare**: the two side by side or with a slider, the pixels that differ marked;
//!   each layer said to be the same, changed, or only in one of them.
//! - **Take a layer** (or every layer of this frame) from the other branch into this one,
//!   one undo step.
//! - **Merge**: every layer only the other branch changed since they split comes into this
//!   one, one undo step; layers both changed stay as yours and are listed.
//!
//! Branches put aside are files of their own in the state folder while the project is
//! open; saving the project puts them in its file (`branches/…`, sharing its tiles:
//! [`ppstudio::Project::add_branch`]), and opening it takes them out again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Engine;
use super::frames::sheet::Thumb;
use crate::state::State;

/// The longest side of the pictures Compare shows.
const COMPARE_SIDE: u32 = 760;
/// How many branches a project keeps (the one open among them).
pub const BRANCHES_MAX: usize = 16;
pub const NAME_MAX: usize = 40;

/// A layer's content: its name (made unique) → a fingerprint of the drawing it shows.
pub type Content = HashMap<String, String>;

/// A branch as the project keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub id: String,
    pub name: String,
    /// when it was made (ms since 1970)
    pub made: u64,
    /// its layers when it split off (what Merge compares with)
    #[serde(default)]
    pub base: Content,
}

/// `branches/index.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Index {
    pub current: Info,
    pub others: Vec<Info>,
}

/// A sketchbook just opened that keeps branches: a fresh folder for them (where their
/// files go), the old one gone.
pub fn sketch_folder(e: &mut Engine, s: &mut State) -> PathBuf {
    forget(e, s);
    e.branches = fresh(s.doc_id);
    let d = e.branches.folder.clone();
    let _ = std::fs::create_dir_all(&d);
    d
}

/// A sketchbook's branches as its file had them (their files in [`sketch_folder`]'s).
pub fn restore(e: &mut Engine, current: Info, parked: Vec<(Info, PathBuf)>) {
    e.branches.current = Some(current);
    e.branches.parked = parked;
}

/// A branch index read from a file, made safe to use: the current branch's id a good one,
/// the others' ids good, each once and not the current's, and no more than a project keeps.
/// Gives how many it dropped.
pub fn sanitize(index: &mut Index) -> usize {
    if !ppstudio::branch_id_ok(&index.current.id) {
        let mut n = 1;
        while index.others.iter().any(|i| i.id == format!("b{n}")) {
            n += 1;
        }
        index.current.id = format!("b{n}");
    }
    let before = index.others.len();
    let mut seen = std::collections::HashSet::new();
    seen.insert(index.current.id.clone());
    index
        .others
        .retain(|i| ppstudio::branch_id_ok(&i.id) && seen.insert(i.id.clone()));
    index.others.truncate(BRANCHES_MAX - 1);
    before - index.others.len()
}

/// The file kind a branch is kept as: a sketchbook's own, or a project file.
fn ext(e: &Engine) -> &'static str {
    if e.sketch.is_some() {
        super::sketch::EXT
    } else {
        "ppstudio"
    }
}

/// The document put aside as a branch's file at `path`.
fn park(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    if e.sketch.is_some() {
        match super::sketch::save_branch(e, s, path) {
            Ok(()) => true,
            Err(err) => {
                s.project.note = format!("Couldn’t keep the branch: {err}");
                false
            }
        }
    } else {
        super::files::write_branch(e, s, path)
    }
}

/// The engine's side.
#[derive(Default)]
pub struct Branches {
    /// the branch open, and the others put aside (each in its own file)
    pub current: Option<Info>,
    pub parked: Vec<(Info, PathBuf)>,
    /// the document they're for, and the folder they're put aside in
    doc: Option<u32>,
    folder: PathBuf,
    /// the other branch being compared: it opened on an engine of its own
    other: Option<Box<(String, Engine, State)>>,
}

impl std::fmt::Debug for Branches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Branches")
            .field("current", &self.current)
            .field("parked", &self.parked)
            .field("comparing", &self.other.as_ref().map(|o| &o.0))
            .finish()
    }
}

/// How a layer stands between this branch and the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    Same,
    Changed,
    OnlyHere,
    OnlyThere,
}

/// What Compare shows (in [`State::branches`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompareUi {
    pub id: String,
    pub name: String,
    /// 0 side by side, 1 slider
    pub mode: usize,
    /// the slider: how much of this branch shows (0–1, from the left)
    pub split: f32,
    pub marks: bool,
    pub here: Option<Thumb>,
    pub there: Option<Thumb>,
    /// the pixels that differ, as a red overlay
    pub diff: Option<Thumb>,
    /// share of the picture that differs (0–1)
    pub differs: f32,
    /// each layer (by name) and how it stands; what Merge would bring
    pub layers: Vec<(String, Stands)>,
    pub merge: Vec<String>,
    pub clash: Vec<String>,
    /// counts the comparisons made (the pictures' keys)
    pub round: u32,
}

/// The Branches tab (in [`State::branches`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BranchesUi {
    /// the branch open ("Main" until one is made)
    pub current: String,
    /// the others: id, name, when made
    pub others: Vec<(String, String, u64)>,
    /// the Versions window's tab: 0 saves, 1 branches
    pub tab: usize,
    /// the name typed for a new branch, and for renaming the open one
    pub new_name: String,
    pub compare: Option<CompareUi>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A new folder to put a document's branches aside in.
fn new_folder() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    crate::paths::state_dir().join("branches").join(format!(
        "{}-{}-{}",
        std::process::id(),
        now_ms(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Fresh branch state for the document `doc`: only Main.
fn fresh(doc: u32) -> Branches {
    Branches {
        current: Some(main_info()),
        doc: Some(doc),
        folder: new_folder(),
        ..Branches::default()
    }
}

fn main_info() -> Info {
    Info {
        id: "main".into(),
        name: "Main".into(),
        made: 0,
        base: Content::new(),
    }
}

/// The branch state for the document open (a new document starts with only Main).
fn ensure(e: &mut Engine, s: &mut State) {
    if e.branches.doc != Some(s.doc_id) {
        forget(e, s);
        e.branches = fresh(s.doc_id);
    }
}

/// The branches put aside go (another document opened). A save still being written may
/// be reading them: it's waited for first.
fn forget(e: &mut Engine, s: &mut State) {
    sweep_once();
    if e.branches.doc.is_some() && !e.branches.folder.as_os_str().is_empty() {
        super::files::wait_for_save(e, s);
        let _ = std::fs::remove_dir_all(&e.branches.folder);
    }
}

/// Once a run: folders left by runs that ended without tidying up (closed tabs, a crash),
/// those not this run's and untouched for a day, go.
fn sweep_once() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let root = crate::paths::state_dir().join("branches");
        let mine = format!("{}-", std::process::id());
        let Ok(rd) = std::fs::read_dir(&root) else {
            return;
        };
        for d in rd.flatten() {
            let name = d.file_name().to_string_lossy().into_owned();
            let old = d
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|a| a.as_secs() > 24 * 3600);
            if !name.starts_with(&mine) && old {
                let _ = std::fs::remove_dir_all(d.path());
            }
        }
    });
}

/// Once a loop: what the Branches tab lists.
pub fn publish(e: &mut Engine, s: &mut State) {
    ensure(e, s);
    let cur = e.branches.current.as_ref().map_or("Main", |c| &c.name);
    if s.branches.current != cur {
        s.branches.current = cur.to_string();
    }
    let others: Vec<(String, String, u64)> = e
        .branches
        .parked
        .iter()
        .map(|(i, _)| (i.id.clone(), i.name.clone(), i.made))
        .collect();
    if s.branches.others != others {
        s.branches.others = others;
    }
}

/// Every layer's name made unique (`name #2`… for another of the same name), bottom to
/// top, with its id. [`content`] and [`layer_named`] both name layers this way.
fn unique_names(e: &Engine) -> Vec<(String, u32)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for l in e.painter.layers() {
        let mut name = l.props.name.clone();
        let mut k = 2;
        while seen.contains(&name) {
            name = format!("{} #{k}", l.props.name);
            k += 1;
        }
        seen.insert(name.clone());
        out.push((name, l.id));
    }
    out
}

/// Every layer's content now: its unique name and a fingerprint of the drawing it shows
/// (its tiles').
pub fn content(e: &Engine) -> Content {
    let mut out = Content::new();
    for (name, id) in unique_names(e) {
        let d = e.painter.layer_drawing(id);
        let mut keys = e.painter.drawing_tile_keys(d);
        keys.sort_unstable();
        let mut h = blake3::Hasher::new();
        for key in keys {
            if let Some(fp) = e.painter.tile_fingerprint(d, key) {
                h.update(&key.0.to_le_bytes());
                h.update(&key.1.to_le_bytes());
                h.update(&fp.to_le_bytes());
            }
        }
        out.insert(name, h.finalize().to_hex()[..24].to_string());
    }
    out
}

/// The layer named `name` (as [`content`] names them): its id.
fn layer_named(e: &Engine, name: &str) -> Option<u32> {
    unique_names(e)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, id)| id)
}

/// What saving the project's own file needs: the index, and each branch put aside (id,
/// file).
pub type ForSaving = (Vec<u8>, Vec<(String, PathBuf)>);

/// For saving the project's own file: the index, and each branch put aside.
pub fn for_saving(e: &Engine) -> Option<ForSaving> {
    let current = e.branches.current.clone()?;
    if e.branches.parked.is_empty() && current.id == "main" && current.name == "Main" {
        return None;
    }
    let index = Index {
        current,
        others: e.branches.parked.iter().map(|(i, _)| i.clone()).collect(),
    };
    Some((
        serde_json::to_vec(&index).ok()?,
        e.branches
            .parked
            .iter()
            .map(|(i, p)| (i.id.clone(), p.clone()))
            .collect(),
    ))
}

/// A project just opened: its branches taken out of its file to files of their own.
pub fn opened(e: &mut Engine, s: &mut State) {
    forget(e, s);
    e.branches = fresh(s.doc_id);
    let Some(src) = e.files.doc.source.as_mut() else {
        return;
    };
    let Some(mut index) = src
        .branch_index()
        .and_then(|b| serde_json::from_slice::<Index>(&b).ok())
    else {
        return;
    };
    let mut lost = sanitize(&mut index);
    let have = src.branch_ids();
    let d = e.branches.folder.clone();
    let _ = std::fs::create_dir_all(&d);
    let mut parked = Vec::new();
    for info in index.others {
        if !have.contains(&info.id) || !ppstudio::branch_id_ok(&info.id) {
            lost += 1;
            continue;
        }
        let path = d.join(format!("{}.ppstudio", info.id));
        match src.branch(&info.id).and_then(|p| p.save(&path)) {
            Ok(()) => parked.push((info, path)),
            Err(err) => {
                eprintln!("krayumi: branch {} not opened ({err})", info.id);
                crate::applog::warn(format!("branch {} not opened ({err})", info.id));
                lost += 1;
            }
        }
    }
    e.branches.current = Some(index.current);
    e.branches.parked = parked;
    if lost > 0 {
        s.project.note = format!("{lost} branch(es) of this project couldn’t be opened.");
    }
}

/// A free id for a new branch.
fn new_id(e: &Engine) -> String {
    let mut n = e.branches.parked.len() + 1;
    loop {
        let id = format!("b{n}");
        let used = e.branches.current.as_ref().is_some_and(|c| c.id == id)
            || e.branches.parked.iter().any(|(i, _)| i.id == id);
        if !used {
            return id;
        }
        n += 1;
    }
}

fn clean_name(name: &str, fallback: &str) -> String {
    let n: String = name.trim().chars().take(NAME_MAX).collect();
    if n.is_empty() { fallback.into() } else { n }
}

/// The Branches actions (`Branches: …`). Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Branches: ") else {
        return false;
    };
    ensure(e, s);
    let (what, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let ok = match what {
        "new" => new_branch(e, s, arg),
        "switch" => switch(e, s, arg),
        "rename" => {
            if let Some(c) = e.branches.current.as_mut() {
                c.name = clean_name(arg, &c.name);
                s.project.unsaved = true;
            }
            true
        }
        "delete" => delete(e, s, arg),
        "compare" => compare(e, s, arg),
        "uncompare" => {
            e.branches.other = None;
            s.branches.compare = None;
            true
        }
        "take" => take(e, s, arg),
        "take-frame" => take_frame(e, s),
        "merge" => merge(e, s),
        _ => return false,
    };
    publish(e, s);
    ok
}

/// New branch from here: the project as it is now kept as the branch you were on; you go on
/// in the new one.
fn new_branch(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if e.branches.parked.len() + 1 >= BRANCHES_MAX {
        s.project.note = format!("A project keeps {BRANCHES_MAX} branches at most.");
        return false;
    }
    let Some(mut was) = e.branches.current.clone() else {
        return false;
    };
    let d = e.branches.folder.clone();
    if std::fs::create_dir_all(&d).is_err() {
        return false;
    }
    let path = d.join(format!("{}.{}", was.id, ext(e)));
    let now = content(e);
    if !park(e, s, &path) {
        return false;
    }
    if was.base.is_empty() {
        was.base = now.clone();
    }
    let n = e.branches.parked.len() + 2;
    let info = Info {
        id: new_id(e),
        name: clean_name(name, &format!("Branch {n}")),
        made: now_ms(),
        base: now,
    };
    e.branches.parked.push((was, path));
    // (a branch compared before may be this one's file now)
    e.branches.other = None;
    s.branches.compare = None;
    s.project.note = format!("You're on {} now.", info.name);
    e.branches.current = Some(info);
    s.project.unsaved = true;
    true
}

/// The branch you're on put aside; `id` opens in its place.
fn switch(e: &mut Engine, s: &mut State, id: &str) -> bool {
    let Some(at) = e.branches.parked.iter().position(|(i, _)| i.id == id) else {
        return false;
    };
    let Some(cur) = e.branches.current.clone() else {
        return false;
    };
    let d = e.branches.folder.clone();
    let _ = std::fs::create_dir_all(&d);
    let mine = d.join(format!("{}.{}", cur.id, ext(e)));
    if !park(e, s, &mine) {
        return false;
    }
    let (info, file) = e.branches.parked[at].clone();
    // (opening replaces the document: the branches are kept across it)
    let mut kept = std::mem::take(&mut e.branches);
    let project = (
        s.project.name.clone(),
        s.project.path.clone(),
        s.project.recent.clone(),
        s.project.recovery.clone(),
    );
    let opened = super::files::open_branch(e, s, &file);
    (
        s.project.name,
        s.project.path,
        s.project.recent,
        s.project.recovery,
    ) = project;
    if !opened {
        e.branches = kept;
        return false;
    }
    kept.parked[at] = (cur, mine);
    kept.current = Some(info);
    // (the new document's id: the branches go with it, their files where they are)
    kept.doc = Some(s.doc_id);
    // (the branch compared before may have changed since: opened afresh next time)
    kept.other = None;
    e.branches = kept;
    s.branches.compare = None;
    s.project.unsaved = true;
    s.project.note = format!(
        "You're on {} now.",
        e.branches.current.as_ref().map_or("", |c| &c.name)
    );
    true
}

fn delete(e: &mut Engine, s: &mut State, id: &str) -> bool {
    // (a save being written may still read its file)
    super::files::wait_for_save(e, s);
    let Some(at) = e.branches.parked.iter().position(|(i, _)| i.id == id) else {
        return false;
    };
    let (info, path) = e.branches.parked.remove(at);
    let _ = std::fs::remove_file(path);
    if s.branches.compare.as_ref().is_some_and(|c| c.id == id) {
        s.branches.compare = None;
    }
    e.branches.other = None;
    s.project.note = format!("Branch {} deleted.", info.name);
    s.project.unsaved = true;
    true
}

/// The other branch, opened on an engine of its own (kept while comparing).
fn other<'a>(e: &'a mut Engine, s: &State, id: &str) -> Option<&'a mut (String, Engine, State)> {
    if e.branches.other.as_ref().is_none_or(|o| o.0 != id) {
        let (_, path) = e.branches.parked.iter().find(|(i, _)| i.id == id)?;
        let path = path.clone();
        let mut os = State::demo();
        os.sheet.demo = false;
        os.settings = s.settings.clone();
        let mut oe = Engine::new(e.painter.width(), e.painter.height());
        // (a sketchbook's branch is a sketchbook)
        let opened = if super::sketch::is_sketchbook(&path) {
            super::sketch::open(&mut oe, &mut os, &path).is_ok()
        } else {
            open_into(&mut oe, &mut os, &path)
        };
        if !opened {
            return None;
        }
        e.branches.other = Some(Box::new((id.to_string(), oe, os)));
    }
    e.branches.other.as_deref_mut()
}

/// A branch's file opened on an engine of its own (for Compare).
fn open_into(e: &mut Engine, s: &mut State, path: &Path) -> bool {
    match super::files::load::open(e, s, path) {
        Ok((doc, _)) => {
            e.files.doc = doc;
            super::frames::tick(e, s, std::time::Instant::now());
            super::frames::catch_up(e, s);
            e.painter.flush();
            true
        }
        Err(_) => false,
    }
}

/// A picture shrunk to fit `side` (straight RGBA8, box-averaged).
fn shrink(src: &[u8], w: u32, h: u32, side: u32) -> Thumb {
    let k = (w.max(h)).div_ceil(side).max(1) as usize;
    let (w, h) = (w as usize, h as usize);
    let (tw, th) = (w.div_ceil(k), h.div_ceil(k));
    let mut px = vec![0u8; tw * th * 4];
    for ty in 0..th {
        for tx in 0..tw {
            let mut acc = [0u32; 4];
            let mut n = 0;
            for y in ty * k..((ty + 1) * k).min(h) {
                for x in tx * k..((tx + 1) * k).min(w) {
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        acc[c] += src[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = (ty * tw + tx) * 4;
            for c in 0..4 {
                px[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    Thumb {
        w: tw as u32,
        h: th as u32,
        px,
    }
}

/// Where two pictures (the same size) differ: a red mark on each pixel that does, and the
/// share that does.
pub fn diff(a: &Thumb, b: &Thumb) -> (Thumb, f32) {
    let mut px = vec![0u8; a.px.len()];
    let mut n = 0usize;
    for (i, (p, q)) in a.px.chunks(4).zip(b.px.chunks(4)).enumerate() {
        let d = p
            .iter()
            .zip(q)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        if d > 6 {
            n += 1;
            px[i * 4..i * 4 + 4].copy_from_slice(&[232, 60, 40, 150]);
        }
    }
    let total = (a.px.len() / 4).max(1);
    (Thumb { w: a.w, h: a.h, px }, n as f32 / total as f32)
}

/// How each layer stands, and what Merge would bring and leave (both changed).
pub fn plan(
    base: &Content,
    here: &Content,
    there: &Content,
    order: &[String],
) -> (Vec<(String, Stands)>, Vec<String>, Vec<String>) {
    let mut layers = Vec::new();
    let mut merge = Vec::new();
    let mut clash = Vec::new();
    let mut names: Vec<&String> = order.iter().collect();
    for n in there.keys() {
        if !here.contains_key(n) {
            names.push(n);
        }
    }
    for n in names {
        let st = match (here.get(n), there.get(n)) {
            (Some(a), Some(b)) if a == b => Stands::Same,
            (Some(_), Some(_)) => Stands::Changed,
            (Some(_), None) => Stands::OnlyHere,
            (None, Some(_)) => Stands::OnlyThere,
            (None, None) => continue,
        };
        layers.push((n.clone(), st));
        let b = base.get(n);
        match st {
            Stands::Changed => {
                let mine = here.get(n) != b;
                let theirs = there.get(n) != b;
                if theirs && !mine {
                    merge.push(n.clone());
                } else if theirs && mine {
                    clash.push(n.clone());
                }
            }
            // (new over there since they split: it comes)
            Stands::OnlyThere if b.is_none() => merge.push(n.clone()),
            _ => {}
        }
    }
    (layers, merge, clash)
}

/// The base two branches split from: the newer one's (it split from the other).
fn base_of(e: &Engine, id: &str) -> Content {
    let cur = e.branches.current.as_ref();
    let oth = e
        .branches
        .parked
        .iter()
        .find(|(i, _)| i.id == id)
        .map(|x| &x.0);
    match (cur, oth) {
        (Some(c), Some(o)) if o.made >= c.made => o.base.clone(),
        (Some(c), _) => c.base.clone(),
        (None, Some(o)) => o.base.clone(),
        _ => Content::new(),
    }
}

/// Compare with `id`: the two pictures, where they differ, how each layer stands.
fn compare(e: &mut Engine, s: &mut State, id: &str) -> bool {
    let (w, h) = (e.painter.width(), e.painter.height());
    super::frames::catch_up(e, s);
    e.painter.flush();
    let here_px = e.painter.rgba().to_vec();
    let here_c = content(e);
    let order: Vec<String> = {
        let mut v: Vec<String> = Vec::new();
        let names = here_c
            .keys()
            .cloned()
            .collect::<std::collections::HashSet<_>>();
        // (in the layer list's order, top first)
        for l in e.painter.layers().iter().rev() {
            for n in &names {
                if layer_named(e, n) == Some(l.id) {
                    v.push(n.clone());
                }
            }
        }
        v
    };
    let base = base_of(e, id);
    let name = e
        .branches
        .parked
        .iter()
        .find(|(i, _)| i.id == id)
        .map(|(i, _)| i.name.clone())
        .unwrap_or_default();
    let Some(o) = other(e, s, id) else {
        s.project.note = "That branch couldn’t be opened.".into();
        return false;
    };
    let (ow, oh) = (o.1.painter.width(), o.1.painter.height());
    let there_c = content(&o.1);
    // (sketchbooks: both through their own pictures, fitted to all both have drawn)
    let sketched = if o.1.sketch.is_some() {
        let mut other_e = std::mem::take(&mut e.branches.other);
        let pics = other_e
            .as_deref_mut()
            .and_then(|o| super::sketch::compare_pictures(e, &mut o.1, COMPARE_SIDE));
        e.branches.other = other_e;
        pics
    } else {
        None
    };
    let (here, there) = match sketched {
        Some(p) => p,
        None => {
            let Some(o) = e.branches.other.as_deref() else {
                return false;
            };
            let there_px = o.1.painter.rgba().to_vec();
            (
                shrink(&here_px, w, h, COMPARE_SIDE),
                shrink(&there_px, ow, oh, COMPARE_SIDE),
            )
        }
    };
    let (w, h, ow, oh) = if e.sketch.is_some() {
        (1, 1, 1, 1)
    } else {
        (w, h, ow, oh)
    };
    let (dm, differs) = if (w, h) == (ow, oh) {
        let (d, k) = diff(&here, &there);
        (Some(d), k)
    } else {
        (None, 1.0)
    };
    let (layers, merge, clash) = plan(&base, &here_c, &there_c, &order);
    let keep = s.branches.compare.take();
    let round = keep.as_ref().map_or(0, |k| k.round) + 1;
    s.branches.compare = Some(CompareUi {
        id: id.to_string(),
        name,
        mode: keep.as_ref().map_or(0, |k| k.mode),
        split: keep.as_ref().map_or(0.5, |k| k.split),
        marks: keep.as_ref().is_none_or(|k| k.marks),
        here: Some(here),
        there: Some(there),
        diff: dm,
        differs,
        layers,
        merge,
        clash,
        round,
    });
    true
}

/// The other branch's layer `name` (at the frame showing) into this one: in place of the
/// layer of that name here, or as a new layer. One undo step.
fn take(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(id) = s.branches.compare.as_ref().map(|c| c.id.clone()) else {
        return false;
    };
    let n = take_layers(e, s, &id, &[name.to_string()]);
    if n > 0 {
        let _ = compare(e, s, &id);
    }
    n > 0
}

/// Every layer of the frame showing over there into this one. One undo step.
fn take_frame(e: &mut Engine, s: &mut State) -> bool {
    let Some(id) = s.branches.compare.as_ref().map(|c| c.id.clone()) else {
        return false;
    };
    let names: Vec<String> = s
        .branches
        .compare
        .as_ref()
        .map(|c| {
            c.layers
                .iter()
                .filter(|(_, st)| matches!(st, Stands::Changed | Stands::OnlyThere))
                .map(|(n, _)| n.clone())
                .collect()
        })
        .unwrap_or_default();
    let n = take_layers(e, s, &id, &names);
    if n > 0 {
        let _ = compare(e, s, &id);
    }
    n > 0
}

/// Merge: the layers only the other branch changed come into this one. One undo step.
fn merge(e: &mut Engine, s: &mut State) -> bool {
    let Some(c) = s.branches.compare.clone() else {
        return false;
    };
    if c.merge.is_empty() {
        s.project.note = if c.clash.is_empty() {
            "Nothing to bring: only this branch changed since they split.".into()
        } else {
            format!(
                "Both branches changed {}: kept as yours. Use Take to bring one over.",
                c.clash.join(", ")
            )
        };
        return false;
    }
    let n = take_layers(e, s, &c.id, &c.merge);
    s.project.note = if c.clash.is_empty() {
        format!("Merged {n} layer(s) from {}.", c.name)
    } else {
        format!(
            "Merged {n} layer(s) from {}. Both changed {}: kept as yours.",
            c.name,
            c.clash.join(", ")
        )
    };
    let _ = compare(e, s, &c.id);
    n > 0
}

/// Layers by name from the other branch into this one; joined into one undo step. How many
/// came.
fn take_layers(e: &mut Engine, s: &mut State, id: &str, names: &[String]) -> usize {
    if e.sketch.is_some() {
        return take_sketch_layers(e, s, id, names);
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    let pics: Vec<(String, String, Vec<u8>)> = {
        let Some(o) = other(e, s, id) else {
            return 0;
        };
        if (o.1.painter.width(), o.1.painter.height()) != (w, h) {
            s.project.note =
                "The branches have different canvas sizes: layers can't move between them.".into();
            return 0;
        }
        names
            .iter()
            .filter_map(|n| {
                let lid = layer_named(&o.1, n)?;
                let l = o.1.painter.layers().iter().find(|l| l.id == lid)?;
                Some((n.clone(), l.props.name.clone(), o.1.painter.layer_rgba(lid)))
            })
            .collect()
    };
    let before = e.painter.history_steps().0.len();
    let mut n = 0;
    for (full, plain, rgba) in pics {
        let done = match layer_named(e, &full) {
            Some(lid) => {
                let locked = e
                    .painter
                    .layers()
                    .iter()
                    .any(|l| l.id == lid && l.props.locked);
                !locked && e.painter.replace_layer_rgba(lid, &rgba, true)
            }
            None => super::frames::take_layer(e, s, &plain, &rgba) != 0,
        };
        if done {
            n += 1;
        }
    }
    // (one step for all of them)
    let after = e.painter.history_steps().0.len();
    for _ in before + 1..after {
        e.painter.join_last_edits();
    }
    if n > 0 {
        super::frames::sync(e, s);
        s.project.unsaved = true;
    }
    n
}

/// A sketchbook's layers by name from the other branch into this one: all their tiles,
/// wherever they are (no canvas size to fit); one undo step. How many came.
fn take_sketch_layers(e: &mut Engine, s: &mut State, id: &str, names: &[String]) -> usize {
    type Tiles = Vec<((i32, i32), brush::DecodedTile)>;
    let got: Vec<(String, String, Tiles)> = {
        let Some(o) = other(e, s, id) else {
            return 0;
        };
        names
            .iter()
            .filter_map(|n| {
                let lid = layer_named(&o.1, n)?;
                let l = o.1.painter.layers().iter().find(|l| l.id == lid)?;
                let d = o.1.painter.layer_drawing(lid);
                let tiles =
                    o.1.painter
                        .drawing_copy(d)
                        .map(|c| c.into_decoded())
                        .unwrap_or_default();
                Some((n.clone(), l.props.name.clone(), tiles))
            })
            .collect()
    };
    let before = e.painter.history_steps().0.len();
    let mut n = 0;
    for (full, plain, tiles) in got {
        let made = layer_named(e, &full).is_none();
        let lid = match layer_named(e, &full) {
            Some(lid) => lid,
            None => {
                e.apply(s, &crate::state::Action::NewLayer);
                let lid = e.painter.active_layer();
                if let Some(pl) = e.painter.layers().iter().find(|l| l.id == lid) {
                    let mut props = pl.props.clone();
                    props.name = plain.clone();
                    e.painter.set_layer_props(lid, props, false);
                }
                if e.painter.layer_drawing(lid) == 0 {
                    let d = e.painter.new_drawing();
                    e.painter.show_drawings(&[lid, d]);
                    super::frames::adopt(e, s, lid);
                }
                lid
            }
        };
        // (a new layer is taken, even an empty one)
        if e.painter.replace_layer_tiles(lid, tiles) || made {
            n += 1;
        }
    }
    // (one step for all of them)
    let after = e.painter.history_steps().0.len();
    for _ in before + 1..after {
        e.painter.join_last_edits();
    }
    if n > 0 {
        super::frames::sync(e, s);
        s.project.unsaved = true;
    }
    n
}

/// A branch's name for the list ("made 5 min ago").
pub fn made_text(ms: u64) -> String {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms);
    super::files::listing::ago(t, std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(pairs: &[(&str, &str)]) -> Content {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn merge_brings_what_only_the_other_changed() {
        let base = c(&[("Sky", "1"), ("Hero", "1"), ("Ink", "1")]);
        let here = c(&[("Sky", "2"), ("Hero", "1"), ("Ink", "5")]);
        let there = c(&[("Sky", "1"), ("Hero", "3"), ("Ink", "6"), ("Glow", "1")]);
        let order = vec!["Ink".to_string(), "Hero".to_string(), "Sky".to_string()];
        let (layers, merge, clash) = plan(&base, &here, &there, &order);
        assert_eq!(merge, vec!["Hero".to_string(), "Glow".to_string()]);
        assert_eq!(clash, vec!["Ink".to_string()]);
        assert!(layers.contains(&("Sky".into(), Stands::Changed)));
        assert!(layers.contains(&("Glow".into(), Stands::OnlyThere)));
    }

    #[test]
    fn differences_are_marked() {
        let a = Thumb {
            w: 2,
            h: 1,
            px: vec![0, 0, 0, 255, 10, 10, 10, 255],
        };
        let mut b = a.clone();
        b.px[4] = 200;
        let (d, k) = diff(&a, &b);
        assert_eq!(d.px[3], 0);
        assert!(d.px[7] > 0);
        assert!((k - 0.5).abs() < 1e-6);
    }
}
