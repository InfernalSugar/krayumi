//! Cloud saves and settings sync in the app (S17-T03, T17, T18):
//!
//! - **Backing up** ([`tick`]): a project saved to a file goes up a few seconds after (every
//!   save a version, only what changed sent; [`crate::cloud_saves`]), while Settings ›
//!   Account's *Back up my projects* is on.
//! - **Syncing settings** ([`tick`]): a little after the app starts, then every few minutes,
//!   while *Sync settings and brushes* is on ([`crate::settings_sync`]); conflicts show in
//!   Settings › Account ([`section`]) with *Use this one instead*.
//! - **File › Cloud projects…** ([`window`]): the projects in the cloud. Open one (its newest
//!   version, brought down; the file here replaced only if it has nothing newer of its own),
//!   its versions (open any as a copy), remove one from the cloud.
//!
//! All of it only for a linked subscriber; everything works the same without.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::cloud_saves::{self as cs, Cloud, Linked, Version};
use crate::community;
use crate::settings_sync as ss;
use crate::shell::kit::{self, subtle};
use crate::state::{Action, State};

/// The File menu's item.
pub const ITEM: &str = "Cloud projects…";
const NAME: &str = "dialog/cloud";
const SIZE: (f32, f32) = (660.0, 760.0);
/// A save is backed up this long after it's written (saves close together go once).
const BACKUP_AFTER: Duration = Duration::from_secs(8);
/// Settings are synced this long after the app starts, then this often.
const SYNC_FIRST: Duration = Duration::from_secs(30);
const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// How often changes to settings are looked for (so the newest change wins by when it was
/// made).
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// How often the open project's file is looked at for a new save.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// A thread's answer, taken once.
#[derive(Debug, Clone)]
pub struct Slot<T>(Arc<Mutex<Option<T>>>);

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Slot(Arc::new(Mutex::new(None)))
    }
}

impl<T: Send + 'static> Slot<T> {
    fn spawn(job: impl FnOnce() -> T + Send + 'static) -> Slot<T> {
        let s = Slot::default();
        let out = s.0.clone();
        let _ = std::thread::Builder::new()
            .name("cloud".into())
            .spawn(move || {
                let r = job();
                if let Ok(mut g) = out.lock() {
                    *g = Some(r);
                }
            });
        s
    }
    fn take(&self) -> Option<T> {
        self.0.lock().ok()?.take()
    }
}

/// Progress a thread reports: done and in all.
#[derive(Debug, Clone, Default)]
pub struct Progress(Arc<Mutex<(u64, u64)>>);

impl Progress {
    fn set(&self, done: u64, of: u64) {
        if let Ok(mut g) = self.0.lock() {
            *g = (done, of);
        }
    }
    pub fn get(&self) -> (u64, u64) {
        self.0.lock().map_or((0, 0), |g| *g)
    }
}

type BackupResult = (PathBuf, Result<cs::Saved, cs::Problem>);
type VersionsResult = (String, Result<Vec<Version>, cs::Problem>);
type GetJob = (Slot<(PathBuf, Result<(), cs::Problem>)>, Progress);
type SyncResult = Result<ss::Done, ss::Problem>;

/// The background side (kept in [`crate::shell::account_ui::AccountUi`]).
#[derive(Debug, Clone, Default)]
pub struct Runner {
    started: Option<Instant>,
    /// the project file last seen, its size and time, and when it was seen to change
    watching: Option<(PathBuf, (u64, u64), Option<Instant>)>,
    /// when the file was last looked at (every couple of seconds, not every frame)
    watched_at: Option<Instant>,
    backup: Option<(Slot<BackupResult>, Progress)>,
    /// what the last backup said
    pub backup_note: String,
    sync: Option<Slot<SyncResult>>,
    synced_at: Option<Instant>,
    looked_at: Option<Instant>,
    /// what the last sync said
    pub sync_note: String,
    /// the conflicts kept, to show (read from `sync.json`)
    pub conflicts: Vec<ss::Conflict>,
    /// a conflict's "Use this one instead" pressed: its index
    pub use_conflict: Option<usize>,
    /// Settings › Account's "Your projects in the cloud…" pressed
    pub open_window: bool,
    /// sync now (pressed)
    pub sync_now: bool,
}

/// The Cloud projects window (in [`State::cloud`]).
#[derive(Debug, Clone, Default)]
pub struct CloudUi {
    pub open: bool,
    was: bool,
    pub cloud: Option<Cloud>,
    /// a project whose versions show, and them
    pub versions: Option<(String, Vec<Version>)>,
    pub note: String,
    list_job: Option<Slot<Result<Cloud, cs::Problem>>>,
    versions_job: Option<Slot<VersionsResult>>,
    /// bringing a version down: the file it goes to, whether to open it, its progress
    get_job: Option<GetJob>,
    /// a file brought down, to open and link once it's here: (file, project, version)
    getting: Option<(PathBuf, String, u64)>,
    /// `cloud.json`, read when the window opens and after a file comes down
    index: Option<cs::Index>,
    remove_job: Option<Slot<(String, Result<(), cs::Problem>)>>,
}

fn token() -> Option<String> {
    community::load_account().map(|a| a.token)
}

fn on(s: &State) -> bool {
    s.account.linked && crate::looks::subscriber()
}

/// Each frame: backups of saves, settings synced, the window's jobs.
pub fn tick(f: &mut Frame, s: &mut State) {
    let now = Instant::now();
    let r = &mut s.account.cloud;
    let started = *r.started.get_or_insert(now);
    if r.open_window {
        r.open_window = false;
        s.cloud.open = true;
        s.cloud.cloud = None;
    }
    // ── backups ──
    if let Some(slot) = s.account.cloud.backup.as_ref().map(|b| b.0.clone()) {
        if let Some((path, res)) = slot.take() {
            s.account.cloud.backup = None;
            finish_backup(s, &path, res);
        } else {
            f.again_at(now + Duration::from_millis(500));
        }
    }
    if on(s) && s.settings.cloud_backup {
        watch_saves(f, s, now);
    }
    // ── settings sync ──
    if let Some(slot) = s.account.cloud.sync.clone() {
        if let Some(res) = slot.take() {
            s.account.cloud.sync = None;
            finish_sync(s, res);
        } else {
            f.again_at(now + Duration::from_millis(500));
        }
    }
    let r = &mut s.account.cloud;
    if r.conflicts.is_empty() && r.looked_at.is_none() {
        r.conflicts = ss::load().conflicts;
    }
    if let Some(i) = r.use_conflict.take() {
        use_conflict(s, i);
    }
    if on(s) && s.settings.sync_settings {
        let r = &s.account.cloud;
        if r.looked_at.is_none_or(|t| now - t >= LOOK_EVERY) {
            s.account.cloud.looked_at = Some(now);
            let mut k = ss::load();
            ss::look(
                &mut k,
                &ss::items_of(&s.settings),
                crate::subscription::now_ms(),
            );
            ss::save(&k);
        }
        let r = &s.account.cloud;
        let due = r.synced_at.map_or(started + SYNC_FIRST, |t| t + SYNC_EVERY);
        if r.sync.is_none() && (now >= due || r.sync_now) {
            start_sync(s);
        } else if r.sync.is_none() {
            f.again_at(due);
        }
    }
    s.account.cloud.sync_now = false;
    // ── the window's jobs ──
    poll_window(f, s);
}

/// A project saved: backed up a few seconds after its file stops changing.
fn watch_saves(f: &mut Frame, s: &mut State, now: Instant) {
    let r = &mut s.account.cloud;
    // (a save happens while the app is drawing frames: no need to wake it to look)
    if r.watched_at.is_some_and(|t| now - t < WATCH_EVERY)
        && r.watching.as_ref().is_none_or(|w| w.2.is_none())
    {
        return;
    }
    r.watched_at = Some(now);
    let Some(path) = s.project.path.clone().filter(|p| p.exists()) else {
        return;
    };
    let stamp = cs::stamp(&path);
    let r = &mut s.account.cloud;
    match &mut r.watching {
        Some((p, st, changed)) if *p == path => {
            if *st != stamp {
                *st = stamp;
                *changed = Some(now);
            }
        }
        _ => {
            // (a file just opened: backed up if it changed since its last backup)
            let idx = cs::load();
            let key = path.to_string_lossy().to_string();
            let stale = idx
                .files
                .get(&key)
                .is_none_or(|l| (l.size, l.modified) != stamp);
            r.watching = Some((path.clone(), stamp, stale.then_some(now)));
        }
    }
    let Some((_, _, Some(at))) = &r.watching else {
        return;
    };
    let due = *at + BACKUP_AFTER;
    if now < due || s.project.unsaved || r.backup.is_some() {
        f.again_at(due.max(now + Duration::from_secs(1)));
        return;
    }
    if let Some(w) = &mut r.watching {
        w.2 = None;
    }
    let Some(token) = token() else { return };
    let key = path.to_string_lossy().to_string();
    let was = cs::load().files.get(&key).cloned();
    let name = s.project.name.clone();
    let device = ss::device_name();
    let progress = Progress::default();
    let p2 = progress.clone();
    let site = community::site();
    r.backup_note = format!("Backing up “{name}”…");
    r.backup = Some((
        Slot::spawn(move || {
            let res = cs::backup(
                &site,
                &token,
                &path,
                &name,
                was.as_ref(),
                &device,
                &move |a, b| p2.set(a, b),
            );
            (path, res)
        }),
        progress,
    ));
}

fn finish_backup(s: &mut State, path: &Path, res: Result<cs::Saved, cs::Problem>) {
    let r = &mut s.account.cloud;
    match res {
        Ok(saved) => {
            let mut idx = cs::load();
            idx.files
                .insert(path.to_string_lossy().to_string(), saved.link.clone());
            cs::save(&idx);
            r.backup_note = match &saved.also_saved {
                Some(v) => format!(
                    "Backed up. {} saved this project too since you opened it: both versions are kept (File › Cloud projects…).",
                    v.device
                ),
                None => format!("Backed up to krayumi.com ({} sent).", size(saved.sent)),
            };
            if saved.also_saved.is_some() {
                s.project.note = r.backup_note.clone();
            }
        }
        Err(cs::Problem::Unlinked) => {
            s.account.linked = false;
            r.backup_note = cs::Problem::Unlinked.say();
        }
        Err(p) => {
            r.backup_note = format!("Not backed up: {}", p.say());
            // (tried again at the next change, or the next time it opens)
            r.watching = None;
        }
    }
}

/// What the window says when the subscription has ended and the cloud will be emptied.
pub fn deletes_note(at: u64) -> String {
    format!(
        "Your subscription has ended, so these projects will be deleted from the cloud on {}. Open the ones you want to keep, or subscribe again to keep them all.",
        crate::subscription::day_of(at)
    )
}

fn size(b: u64) -> String {
    if b < 1_000_000 {
        format!("{} KB", b.div_ceil(1000))
    } else {
        format!("{:.1} MB", b as f64 / 1e6)
    }
}

fn start_sync(s: &mut State) {
    let Some(token) = token() else { return };
    let items = ss::items_of(&s.settings);
    let mut k = ss::load();
    let now = crate::subscription::now_ms();
    ss::look(&mut k, &items, now);
    ss::save(&k);
    let site = community::site();
    let device = ss::device_name();
    s.account.cloud.sync = Some(Slot::spawn(move || {
        ss::sync(&site, &token, &k, &items, &device, now)
    }));
}

fn finish_sync(s: &mut State, res: SyncResult) {
    let r = &mut s.account.cloud;
    r.synced_at = Some(Instant::now());
    match res {
        Ok(done) => {
            if !done.take.is_empty() {
                s.settings = ss::take(&s.settings, &done.take);
                crate::settings::save(&s.settings);
            }
            let mut k = ss::load();
            k.since = done.since;
            k.seen = done.seen;
            // (what's here now is in step: changes noticed from here on)
            k.looked = ss::items_of(&s.settings)
                .iter()
                .map(|(key, v)| (key.clone(), ss::hash(v)))
                .collect();
            for c in done.conflicts {
                k.conflicts.retain(|x| x.key != c.key);
                k.conflicts.push(c);
            }
            // (the newest 50)
            let n = k.conflicts.len();
            if n > 50 {
                k.conflicts.drain(..n - 50);
            }
            ss::save(&k);
            let r = &mut s.account.cloud;
            r.conflicts = k.conflicts.clone();
            r.sync_note = match (done.take.len(), done.sent) {
                (0, 0) => "In step with your other computers.".into(),
                (got, sent) => format!(
                    "Synced: {got} change{} from your other computers, {sent} from here.",
                    if got == 1 { "" } else { "s" }
                ),
            };
        }
        Err(ss::Problem::Unlinked) => {
            s.account.linked = false;
            r.sync_note = "This app isn't linked any more.".into();
        }
        Err(ss::Problem::NotSubscribed) => {
            r.sync_note = "Syncing comes with the subscription.".into();
        }
        Err(ss::Problem::Other(e)) => r.sync_note = format!("Not synced: {e}. It'll try again."),
    }
}

/// A conflict's other change put in here (it goes up at the next sync, as a change made now).
fn use_conflict(s: &mut State, i: usize) {
    let mut k = ss::load();
    if i >= k.conflicts.len() {
        return;
    }
    let c = k.conflicts.remove(i);
    s.settings = ss::take(&s.settings, &[(c.key.clone(), c.value.clone())]);
    crate::settings::save(&s.settings);
    k.touched.insert(c.key, crate::subscription::now_ms());
    ss::save(&k);
    s.account.cloud.conflicts = k.conflicts;
    s.account.cloud.sync_now = true;
}

/// Settings › Account's cloud part: the two switches, what they last did, the conflicts, and
/// the way to the cloud's projects.
pub fn section(f: &mut Frame, r: &mut Runner, st: &mut crate::settings::Settings) {
    let t = f.theme();
    kit::text(f, "Your other computers", 15.0, t.ink, 700);
    f.toggle(
        "dialog/settings/account-sync-settings",
        "Sync settings, My brushes, palettes, workspaces and shortcuts",
        &mut st.sync_settings,
    );
    f.toggle(
        "dialog/settings/account-cloud-backup",
        "Back up my projects to krayumi.com when I save",
        &mut st.cloud_backup,
    );
    kit::text(
        f,
        "Screens, tablets and folders stay this computer's own. Projects stay ordinary files here too.",
        12.0,
        subtle(),
        400,
    );
    for note in [&r.sync_note, &r.backup_note] {
        if !note.is_empty() {
            kit::text(f, note, 13.0, t.ink, 500);
        }
    }
    if st.sync_settings
        && kit::button(
            f,
            "dialog/settings/account-sync-now",
            "Sync now",
            Kind::Ghost,
            true,
        )
    {
        r.sync_now = true;
        r.sync_note = "Syncing…".into();
    }
    if kit::button(
        f,
        "dialog/settings/account-cloud",
        "Your projects in the cloud…",
        Kind::Secondary,
        true,
    ) {
        r.open_window = true;
    }
    if !r.conflicts.is_empty() {
        kit::text(f, "Changed on two computers", 14.0, t.ink, 700);
        kit::text(
            f,
            "The newer change was kept. The other is here: use it instead if you like.",
            12.0,
            subtle(),
            400,
        );
        for (i, c) in r.conflicts.iter().enumerate().rev().take(10) {
            kit::text(
                f,
                &format!(
                    "{}: kept the change from {}; the other was from {}.",
                    c.what, c.kept_from, c.from
                ),
                13.0,
                t.ink,
                500,
            );
            if kit::button(
                f,
                &format!("dialog/settings/account-conflict-{i}"),
                "Use this one instead",
                Kind::Ghost,
                true,
            ) {
                r.use_conflict = Some(i);
            }
        }
    }
}

// ── the Cloud projects window ─────────────────────────────────────────────────────────

/// Where projects brought from the cloud go: the projects folder's `Krayumi Cloud`, else the
/// home folder's.
fn cloud_folder(s: &State) -> PathBuf {
    let base = crate::shell::gallery::root(s).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Krayumi")
    });
    cs::cloud_folder(&base)
}

/// The cloud's projects for Home's "In the cloud": asked for once, when signed in (the
/// window's own list, polled each frame); None until they're here, or when not signed in.
pub fn home_projects(s: &mut State) -> Option<Vec<cs::Project>> {
    if let Some(c) = &s.cloud.cloud {
        return Some(c.projects.clone());
    }
    if s.cloud.list_job.is_none()
        && s.cloud.note.is_empty()
        && let Some(token) = token()
    {
        let site = community::site();
        s.cloud.list_job = Some(Slot::spawn(move || cs::list(&site, &token)));
    }
    None
}

/// The file on this computer a cloud project was brought down to or saved from, if it's
/// still there.
pub fn local_file(project_id: &str) -> Option<PathBuf> {
    cs::load()
        .files
        .iter()
        .filter(|(_, l)| l.id == project_id)
        .map(|(p, _)| PathBuf::from(p))
        .find(|p| p.exists())
}

/// Opens the Cloud projects window (to bring a project down).
pub fn open_window(s: &mut State) {
    s.cloud.open = true;
}

fn poll_window(f: &mut Frame, s: &mut State) {
    let u = &mut s.cloud;
    let mut busy = false;
    if let Some(j) = &u.list_job {
        busy = true;
        if let Some(r) = j.take() {
            u.list_job = None;
            match r {
                Ok(c) => {
                    u.cloud = Some(c);
                    u.note.clear();
                }
                Err(p) => u.note = p.say(),
            }
        }
    }
    if let Some(j) = &u.versions_job {
        busy = true;
        if let Some((id, r)) = j.take() {
            u.versions_job = None;
            match r {
                Ok(v) => u.versions = Some((id, v)),
                Err(p) => u.note = p.say(),
            }
        }
    }
    if let Some(j) = &u.remove_job {
        busy = true;
        if let Some((id, r)) = j.take() {
            u.remove_job = None;
            match r {
                Ok(()) => {
                    if let Some(c) = &mut u.cloud {
                        c.projects.retain(|p| p.id != id);
                    }
                    let mut idx = cs::load();
                    idx.files.retain(|_, l| l.id != id);
                    cs::save(&idx);
                    u.note = "Removed from the cloud. The files on your computers stay.".into();
                }
                Err(p) => u.note = p.say(),
            }
        }
    }
    let mut open: Option<PathBuf> = None;
    if let Some((j, _)) = &u.get_job {
        busy = true;
        if let Some((path, r)) = j.take() {
            u.get_job = None;
            match r {
                Ok(()) => {
                    if let Some((p, id, version)) = u.getting.take().filter(|g| g.0 == path) {
                        let (size, modified) = cs::stamp(&p);
                        let mut idx = cs::load();
                        idx.files.insert(
                            p.to_string_lossy().to_string(),
                            Linked {
                                id,
                                version,
                                size,
                                modified,
                            },
                        );
                        cs::save(&idx);
                    }
                    u.index = None;
                    u.note = format!("Opened {}.", path.display());
                    open = Some(path);
                }
                Err(p) => {
                    u.getting = None;
                    u.note = p.say();
                }
            }
        }
    }
    if busy {
        f.again_at(Instant::now() + Duration::from_millis(250));
    }
    if let Some(p) = open {
        // (the file now is that version: not backed up again until it changes)
        s.account.cloud.watching = None;
        s.actions.push(Action::File(format!(
            "{}{}",
            crate::shell::engine::files::OPEN_RECENT,
            p.display()
        )));
    }
}

/// Brings `version` of project `id` down and opens it: into the file here linked to it when
/// that has nothing newer of its own, else a new file (`copy`: always a new file, named with
/// its date).
fn get(s: &mut State, id: &str, name: &str, version: &Version, copy: bool) {
    let Some(token) = token() else { return };
    let idx = cs::load();
    // the file here that's this project, and whether it changed since it was in the cloud
    let here = idx
        .files
        .iter()
        .find(|(p, l)| l.id == id && Path::new(p).exists())
        .map(|(p, l)| (PathBuf::from(p), l.clone()));
    let unchanged = here
        .as_ref()
        .is_some_and(|(p, l)| cs::stamp(p) == (l.size, l.modified));
    let folder = cloud_folder(s);
    let to = match &here {
        Some((p, _)) if unchanged && !copy => p.clone(),
        Some((p, _)) if !copy => {
            s.cloud.note = format!(
                "{} has changes of its own: the cloud's version opens as a copy beside it.",
                p.display()
            );
            cs::file_for(p.parent().unwrap_or(&folder), name, Some(version))
        }
        _ if copy => cs::file_for(&folder, name, Some(version)),
        _ => cs::file_for(&folder, name, None),
    };
    if s.project.path.as_deref() == Some(to.as_path()) && s.project.unsaved {
        s.cloud.note = "Save or close this project first: it has changes.".into();
        return;
    }
    let have = here.map(|(p, _)| p);
    let site = community::site();
    let progress = Progress::default();
    let p2 = progress.clone();
    let vid = version.id;
    let to2 = to.clone();
    s.cloud.getting = Some((to, id.to_string(), vid));
    s.cloud.get_job = Some((
        Slot::spawn(move || {
            let r = cs::download(&site, &token, vid, have.as_deref(), &to2, &move |a, b| {
                p2.set(a, b)
            });
            (to2, r)
        }),
        progress,
    ));
}

/// The window, while it's open.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.cloud.open {
        return;
    }
    if s.cloud.cloud.is_none() && s.cloud.list_job.is_none() && s.cloud.note.is_empty() {
        if let Some(token) = token() {
            let site = community::site();
            s.cloud.note = "Getting your projects…".into();
            s.cloud.list_job = Some(Slot::spawn(move || cs::list(&site, &token)));
        } else {
            s.cloud.note = cs::Problem::Unlinked.say();
        }
    }
    let subscribed = crate::looks::subscriber();
    let idx = s.cloud.index.get_or_insert_with(cs::load).clone();
    let mut open = s.cloud.open;
    let mut was = s.cloud.was;
    let mut close = false;
    let mut want_versions: Option<String> = None;
    let mut want_get: Option<(String, String, Version, bool)> = None;
    let mut want_remove: Option<String> = None;
    let mut refresh = false;
    let u = &mut s.cloud;
    let getting = u.get_job.as_ref().map(|(_, p)| p.get());
    kit::modal(
        f,
        NAME,
        &mut open,
        &mut was,
        win,
        SIZE,
        "Cloud projects",
        |f| {
            let t = f.theme();
            kit::text(
                f,
                if subscribed {
                    "Every project you save is backed up here, with its versions. Open one to bring it to this computer."
                } else {
                    "Your projects in the cloud. Backing up new saves comes with the subscription; what's here stays yours to bring down."
                },
                13.0,
                subtle(),
                400,
            );
            if let Some((done, of)) = getting {
                kit::text(
                    f,
                    &format!("Bringing it down: {done} of {of} pieces…"),
                    13.0,
                    t.ink,
                    600,
                );
            }
            if !u.note.is_empty() {
                kit::text(f, &u.note, 13.0, t.ink, 500);
            }
            if let Some(c) = &u.cloud {
                // (the subscription ended: kept 90 days, then deleted)
                if let Some(at) = c.deletes_at {
                    kit::text(f, &deletes_note(at), 14.0, t.coral, 700);
                }
                if c.space > 0 {
                    kit::text(
                        f,
                        &format!("Using {} of {:.0} GB.", size(c.used), c.space as f64 / 1e9),
                        12.0,
                        subtle(),
                        400,
                    );
                }
                if c.projects.is_empty() {
                    kit::text(
                        f,
                        "Nothing here yet: save a project and it's backed up.",
                        14.0,
                        subtle(),
                        500,
                    );
                }
                for (i, p) in c.projects.iter().enumerate().take(200) {
                    f.alloc(0.0, 6.0);
                    kit::text(f, &p.name, 15.0, t.ink, 700);
                    let linked_here = idx.files.values().find(|l| l.id == p.id);
                    let mut line = match &p.latest {
                        Some(v) => format!(
                            "Saved {} on {} · {} version{}",
                            crate::subscription::day_of(v.created_at),
                            v.device,
                            p.versions,
                            if p.versions == 1 { "" } else { "s" }
                        ),
                        None => "No versions".into(),
                    };
                    if let (Some(l), Some(v)) = (linked_here, &p.latest)
                        && l.version != v.id
                    {
                        line.push_str(" · newer than the copy on this computer");
                    }
                    kit::text(f, &line, 12.0, subtle(), 500);
                    let row = f.alloc(0.0, 44.0);
                    let mut x = row.x;
                    let mut pill = |f: &mut Frame, id: &str, text: &str, kind: Kind, on: bool| {
                        let w = kit::pill_width(f, text);
                        let hit = kit::pill(f, id, Rect::new(x, row.y, w, 44.0), text, kind, on);
                        x += w + 8.0;
                        hit
                    };
                    let idle = getting.is_none();
                    if let Some(v) = &p.latest
                        && pill(
                            f,
                            &format!("dialog/cloud/{i}/open"),
                            "Open",
                            Kind::Primary,
                            idle,
                        )
                    {
                        want_get = Some((p.id.clone(), p.name.clone(), v.clone(), false));
                    }
                    if pill(
                        f,
                        &format!("dialog/cloud/{i}/versions"),
                        "Versions",
                        Kind::Secondary,
                        true,
                    ) {
                        want_versions = Some(p.id.clone());
                    }
                    if pill(
                        f,
                        &format!("dialog/cloud/{i}/remove"),
                        "Remove from the cloud",
                        Kind::Ghost,
                        idle,
                    ) {
                        want_remove = Some(p.id.clone());
                    }
                    if let Some((vid, list)) = &u.versions
                        && *vid == p.id
                    {
                        for (j, v) in list.iter().enumerate().take(60) {
                            let label = format!(
                                "{} · {}{}",
                                crate::subscription::day_of(v.created_at),
                                v.device,
                                if v.name.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {}", v.name)
                                }
                            );
                            let row = f.alloc(0.0, 40.0);
                            kit::put_line(
                                f,
                                &label,
                                row.x + 16.0,
                                row.y + 12.0,
                                13.0,
                                t.ink,
                                500,
                                None,
                            );
                            let text = "Open as a copy";
                            let w = kit::pill_width(f, text);
                            if kit::pill(
                                f,
                                &format!("dialog/cloud/{i}/v/{j}"),
                                Rect::new(row.right() - w, row.y, w, 40.0),
                                text,
                                Kind::Ghost,
                                idle,
                            ) {
                                want_get = Some((p.id.clone(), p.name.clone(), v.clone(), true));
                            }
                        }
                    }
                }
            }
            f.alloc(0.0, 8.0);
            refresh = kit::button(
                f,
                "dialog/cloud/refresh",
                "Look again",
                Kind::Ghost,
                u.list_job.is_none(),
            );
            close = kit::button(f, "dialog/cloud/close", "Close", Kind::Secondary, true);
        },
    );
    if refresh {
        s.cloud.cloud = None;
        s.cloud.index = None;
        s.cloud.note.clear();
    }
    if let Some(id) = want_versions
        && let Some(token) = token()
    {
        let site = community::site();
        s.cloud.versions_job = Some(Slot::spawn(move || {
            let r = cs::versions(&site, &token, &id);
            (id, r)
        }));
    }
    if let Some((id, name, v, copy)) = want_get {
        get(s, &id, &name, &v, copy);
    }
    if let Some(id) = want_remove
        && let Some(token) = token()
    {
        let site = community::site();
        s.cloud.note = "Removing it…".into();
        s.cloud.remove_job = Some(Slot::spawn(move || {
            let r = cs::remove(&site, &token, &id);
            (id, r)
        }));
    }
    if close {
        open = false;
        was = false;
        f.close();
    }
    s.cloud.open = open;
    s.cloud.was = was;
}

/// The File menu's item: the window.
pub fn apply(s: &mut State, a: &Action) -> bool {
    match a {
        Action::File(n) if n == ITEM => {
            s.cloud.open = true;
            s.cloud.cloud = None;
            s.cloud.index = None;
            s.cloud.note.clear();
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deletion_date_is_said() {
        assert!(deletes_note(1_797_508_800_000).contains("on 17 Dec 2026"));
        let c: Cloud = serde_json::from_str(r#"{"projects":[],"deletesAt":5}"#).unwrap();
        assert_eq!(c.deletes_at, Some(5));
        let c: Cloud = serde_json::from_str(r#"{"projects":[],"deletesAt":null}"#).unwrap();
        assert_eq!(c.deletes_at, None);
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size(1200), "2 KB");
        assert_eq!(size(12_300_000), "12.3 MB");
    }

    #[test]
    fn a_slot_gives_its_answer_once() {
        let s = Slot::spawn(|| 7);
        let mut got = None;
        for _ in 0..200 {
            got = s.take();
            if got.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(got, Some(7));
        assert_eq!(s.take(), None);
    }
}
