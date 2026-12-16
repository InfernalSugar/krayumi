//! Settings › Account (S21-T10, T12): link the app to a krayumi.com account, so the brushes
//! the person shares and favourites there come here, checked ([`crate::community`]).
//!
//! The network work runs off the window's thread; [`tick`] (each frame) takes its answer and
//! finishes on the window's thread what lives in Settings: the brush sets, tapers, glazes.
//! A linked app syncs a little after it starts, and when asked.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krayumi_ui::ui::{Frame, Kind};

use super::kit;
use crate::community::{self, Poll, SyncError, Synced};
use crate::shell::engine::brushes as br;
use crate::state::State;

/// Settings' section.
pub const SECTION: &str = "Account";
/// How soon after the app starts a linked app syncs.
const SYNC_AFTER_START: Duration = Duration::from_secs(20);
/// How often a link waiting for approval asks, and for how long.
const POLL_EVERY: Duration = Duration::from_secs(3);
const POLL_FOR: Duration = Duration::from_secs(10 * 60);

#[derive(Debug)]
pub enum Msg {
    /// linking: the code to show while the person approves it in their browser
    Code(String),
    Linked,
    LinkFailed(String),
    Synced(Synced),
    SyncFailed(SyncError),
    Unlinked(Vec<(String, Vec<String>)>),
}

type Slot = Arc<Mutex<Vec<Msg>>>;

#[derive(Debug, Clone, Default)]
pub struct AccountUi {
    /// whether `account.json` was read yet, and holds a token
    pub checked: bool,
    pub linked: bool,
    /// linking: the code shown
    pub code: Option<String>,
    pub busy: bool,
    /// the last thing done, said plainly
    pub note: String,
    started: Option<Instant>,
    synced_once: bool,
    slot: Option<Slot>,
}

pub fn section_index() -> usize {
    crate::shell::dialogs::SECTIONS
        .iter()
        .position(|n| *n == SECTION)
        .unwrap_or(0)
}

fn spawn(a: &mut AccountUi, job: impl FnOnce(&dyn Fn(Msg)) + Send + 'static) {
    let slot: Slot = a.slot.get_or_insert_with(Default::default).clone();
    a.busy = true;
    std::thread::spawn(move || {
        let send = |m: Msg| {
            if let Ok(mut v) = slot.lock() {
                v.push(m);
            }
        };
        job(&send);
    });
}

fn start_link(a: &mut AccountUi) {
    a.note.clear();
    spawn(a, |send| {
        let site = community::site();
        let host = std::env::var("HOSTNAME")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .unwrap_or_default();
        let name = format!("Krayumi on {}", host.trim()).trim().to_string();
        let link = match community::start_link(&site, &name) {
            Ok(l) => l,
            Err(e) => return send(Msg::LinkFailed(e)),
        };
        send(Msg::Code(link.code.clone()));
        open_in_browser(&link.url);
        let until = Instant::now() + POLL_FOR;
        while Instant::now() < until {
            std::thread::sleep(POLL_EVERY);
            match community::poll_link(&site, &link.poll) {
                Ok(Poll::Pending) => continue,
                Ok(Poll::Linked(token)) => {
                    let saved = community::save_account(&community::Account {
                        token,
                        linked_at: std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0, |d| d.as_secs()),
                    });
                    return send(match saved {
                        Ok(()) => Msg::Linked,
                        Err(e) => Msg::LinkFailed(format!("couldn't keep the link: {e}")),
                    });
                }
                Ok(Poll::Expired) => break,
                Err(_) => continue,
            }
        }
        send(Msg::LinkFailed(
            "the code ran out before it was approved".into(),
        ));
    });
}

fn start_sync(a: &mut AccountUi) {
    let Some(acct) = community::load_account() else {
        a.linked = false;
        return;
    };
    spawn(a, move |send| {
        send(match community::sync(&community::site(), &acct.token) {
            Ok(s) => Msg::Synced(s),
            Err(e) => Msg::SyncFailed(e),
        })
    });
}

fn start_unlink(a: &mut AccountUi) {
    spawn(a, |send| {
        community::unlink(&community::site());
        send(Msg::Unlinked(community::uninstall_all()));
    });
}

pub(crate) fn open_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Each frame: the network work's answers taken and finished here; the first sync started.
pub fn tick(f: &mut Frame, s: &mut State) {
    let a = &mut s.account;
    if !a.checked {
        a.checked = true;
        a.linked = community::load_account().is_some();
        a.started = Some(Instant::now());
    }
    if a.linked && !a.synced_once && !a.busy {
        let due = a.started.map_or(Instant::now(), |t| t + SYNC_AFTER_START);
        if Instant::now() >= due {
            a.synced_once = true;
            start_sync(a);
        } else {
            f.again_at(due);
        }
    }
    let msgs: Vec<Msg> = a
        .slot
        .as_ref()
        .and_then(|sl| sl.lock().ok().map(|mut v| std::mem::take(&mut *v)))
        .unwrap_or_default();
    if a.busy {
        f.again_at(Instant::now() + Duration::from_millis(250));
    }
    for m in msgs {
        match m {
            Msg::Code(c) => s.account.code = Some(c),
            Msg::Linked => {
                let a = &mut s.account;
                a.code = None;
                a.linked = true;
                a.busy = false;
                a.note = "Linked. Bringing your brushes…".into();
                a.synced_once = true;
                start_sync(a);
            }
            Msg::LinkFailed(e) => {
                let a = &mut s.account;
                a.code = None;
                a.busy = false;
                a.note = format!("Not linked: {e}.");
            }
            Msg::Synced(done) => {
                s.account.busy = false;
                s.account.note = finish_sync(s, done);
            }
            Msg::SyncFailed(SyncError::Unlinked) => {
                let a = &mut s.account;
                a.busy = false;
                a.linked = false;
                a.note =
                    "This app was unlinked on krayumi.com. Link it again to bring your brushes."
                        .into();
            }
            Msg::SyncFailed(SyncError::Other(e)) => {
                s.account.busy = false;
                s.account.note =
                    format!("Couldn’t bring your brushes: {e}. They’ll come next time.");
            }
            Msg::Unlinked(gone) => {
                drop_sets(s, &gone);
                let a = &mut s.account;
                a.busy = false;
                a.linked = false;
                a.note = "Unlinked. Your community brushes were taken off this app.".into();
            }
        }
    }
}

/// A sync's packs as brush sets, their tapers and glazes kept; gone packs' sets dropped.
fn finish_sync(s: &mut State, done: Synced) -> String {
    let mut lines = Vec::new();
    for (name, added) in &done.added {
        br::import::keep_extras(&mut s.settings, added);
        let mut set = br::sets::new_set(&s.settings.brush_sets, name);
        set.brushes = added.iter().map(|(c, _)| c.id.clone()).collect();
        s.settings.brush_sets.push(set);
        lines.push(format!("Added “{name}”."));
    }
    drop_sets(s, &done.removed);
    lines.extend(done.notes);
    if lines.is_empty() {
        "Your brushes are up to date.".into()
    } else {
        lines.join(" ")
    }
}

fn drop_sets(s: &mut State, gone: &[(String, Vec<String>)]) {
    for (_, ids) in gone {
        s.settings.brush_sets.retain(|set| {
            !(!set.brushes.is_empty() && set.brushes.iter().all(|b| ids.contains(b)))
        });
        for id in ids {
            s.settings.brush_tapers.remove(id);
            s.settings.brush_glazes.remove(id);
        }
    }
}

/// Settings › Account.
pub fn section(f: &mut Frame, a: &mut AccountUi) {
    kit::text(
        f,
        "Link this app to your krayumi.com account, and the community brushes you share and add to your library there come here too: checked first, then yours to use offline.",
        13.0,
        kit::subtle(),
        400,
    );
    if let Some(code) = &a.code {
        kit::text(
            f,
            &format!("Your browser opened krayumi.com: approve the code {code} there. Waiting…"),
            15.0,
            f.theme().ink,
            700,
        );
    } else if a.linked {
        kit::text(
            f,
            "This app is linked to your account.",
            15.0,
            f.theme().ink,
            700,
        );
        if kit::button(
            f,
            "dialog/settings/account-sync",
            "Bring my brushes now",
            Kind::Primary,
            !a.busy,
        ) {
            a.note = "Bringing your brushes…".into();
            start_sync(a);
        }
        if kit::button(
            f,
            "dialog/settings/account-unlink",
            "Unlink this app",
            Kind::Ghost,
            !a.busy,
        ) {
            start_unlink(a);
        }
    } else if kit::button(
        f,
        "dialog/settings/account-link",
        "Link my Krayumi account",
        Kind::Primary,
        !a.busy,
    ) {
        start_link(a);
    }
    if !a.note.is_empty() {
        kit::text(f, &a.note, 13.0, f.theme().ink, 500);
    }
}
