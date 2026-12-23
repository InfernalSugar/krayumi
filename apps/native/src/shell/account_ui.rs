//! Settings › Account (S21-T10, T12): link the app to a krayumi.com account, so the brushes
//! the person shares and favourites there come here, checked ([`crate::community`]); and
//! whether that account is subscribed (S17-T01, [`crate::subscription`]: shown, never locks
//! anything).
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
use crate::subscription::{self as sub, Checked, Pass};
use crate::subscription_brushes as sub_brushes;
use crate::subscription_packs as sub_packs;

/// Settings' section.
pub const SECTION: &str = "Account";
/// How soon after the app starts a linked app syncs.
const SYNC_AFTER_START: Duration = Duration::from_secs(20);
/// How often a link waiting for approval asks, and for how long.
const POLL_EVERY: Duration = Duration::from_secs(3);
const POLL_FOR: Duration = Duration::from_secs(10 * 60);
/// How often a linked app that stays open asks about the subscription again.
const SUB_EVERY: Duration = Duration::from_millis(sub::CHECK_EVERY_MS);

#[derive(Debug)]
pub enum Msg {
    /// linking: the code to show while the person approves it in their browser
    Code(String),
    Linked,
    LinkFailed(String),
    Synced(Synced),
    SyncFailed(SyncError),
    Unlinked(Vec<(String, Vec<String>)>),
    /// what the website said about the subscription
    Sub(Result<Checked, SyncError>),
    /// what bringing (or taking off) the subscription's brush packs did (S17-T02)
    Packs(Result<sub_brushes::Synced, SyncError>),
    /// what bringing (or taking off) its content packs did (S17-T04, T19)
    Content(Result<sub_brushes::Synced, SyncError>),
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
    /// the subscription: a checked pass (kept, trusted offline until it runs out)
    pub sub: Option<Pass>,
    /// the website doesn't offer the subscription (yet): nothing about it is shown
    pub sub_off: bool,
    /// what the last subscription check said, when it wasn't the pass itself
    pub sub_note: String,
    /// what the subscription's brush packs last did (added, updated, taken off)
    pub packs_note: String,
    /// what its content packs last did
    pub content_note: String,
    /// cloud saves and settings sync (S17-T03, T18): backups, syncs, conflicts
    pub cloud: crate::shell::cloud_ui::Runner,
    sub_asked: Option<Instant>,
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

/// Sign in: link this app to a krayumi.com account (the browser opens to confirm it), from
/// anywhere (the start page, the project menu); signed in already: the profile.
pub fn sign_in(s: &mut State) {
    if s.account.linked {
        crate::shell::profile_ui::open(s);
    } else if !s.account.busy {
        start_link(&mut s.account);
    }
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

/// Brings the account's packs now (a pack just got or removed in the hub).
pub fn sync_now(s: &mut State) {
    if s.account.linked && !s.account.busy {
        start_sync(&mut s.account);
    }
}

fn start_sync(a: &mut AccountUi) {
    let Some(acct) = community::load_account() else {
        a.linked = false;
        return;
    };
    a.sub_asked = Some(Instant::now());
    spawn(a, move |send| {
        let site = community::site();
        let synced = community::sync(&site, &acct.token);
        let unlinked = matches!(synced, Err(SyncError::Unlinked));
        send(match synced {
            Ok(s) => Msg::Synced(s),
            Err(e) => Msg::SyncFailed(e),
        });
        if !unlinked {
            check_and_bring_packs(&site, &acct.token, send);
            // (the Hub's packs got from the community: palettes, masks, templates…)
            if let Err(e) = crate::hub_packs::sync(&site, &acct.token) {
                crate::applog::warn(format!("hub packs: {e:?}"));
            }
        }
    });
}

/// Asks about the subscription, then brings its brush packs (a confirmed subscriber), or
/// takes them off this computer (the website says it's not subscribed, or doesn't offer it).
/// Unconfirmed (offline, a pass this app can't check): the packs stay as they are.
fn check_and_bring_packs(site: &str, token: &str, send: &dyn Fn(Msg)) {
    let checked = sub::check(site, token);
    let ended = |gone: Vec<String>| {
        Some(Ok(sub_brushes::Synced {
            ended: Some(gone),
            ..Default::default()
        }))
    };
    // (a former subscriber is asked too: the website gives back the monthly packs they keep)
    let (packs, content) = match &checked {
        Ok(Checked::Answer(_, Some(_))) => (
            Some(sub_brushes::sync(site, token)),
            Some(sub_packs::sync(site, token)),
        ),
        Ok(Checked::Answer(a, None)) if !a.subscribed => (
            Some(sub_brushes::sync(site, token)),
            Some(sub_packs::sync(site, token)),
        ),
        Ok(Checked::NotOffered) => (
            ended(sub_brushes::remove_all()),
            ended(sub_packs::remove_all()),
        ),
        _ => (None, None),
    };
    if let Ok(Checked::Answer(_, pass)) = &checked {
        crate::looks::set_subscriber(pass.is_some());
        crate::packs::reload();
    }
    send(Msg::Sub(checked));
    if let Some(p) = packs {
        send(Msg::Packs(p));
    }
    if let Some(c) = content {
        send(Msg::Content(c));
    }
}

fn start_sub_check(a: &mut AccountUi) {
    let Some(acct) = community::load_account() else {
        a.linked = false;
        return;
    };
    a.sub_asked = Some(Instant::now());
    spawn(a, move |send| {
        check_and_bring_packs(&community::site(), &acct.token, send);
    });
}

fn start_unlink(a: &mut AccountUi) {
    spawn(a, |send| {
        community::unlink(&community::site());
        sub::forget();
        crate::settings_sync::forget();
        sub_brushes::remove_all();
        sub_packs::remove_all();
        sub_brushes::remove_all_in(&crate::paths::hub_packs_dir());
        crate::packs::reload();
        crate::looks::set_subscriber(false);
        send(Msg::Unlinked(community::uninstall_all()));
    });
}

/// A web address that's safe to hand to the system: `http(s)://…`, plain printable characters
/// only. Some addresses come from other people (a post's support link): one made to look like
/// a command or an option is never passed on.
pub(crate) fn web_address(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let plain = |c: char| c.is_ascii_graphic() && !"\"'`<>|^\\{}".contains(c);
    (!rest.is_empty() && url.len() <= 2048 && url.chars().all(plain)).then_some(url)
}

#[cfg(test)]
thread_local! {
    /// (checks: how many pages were asked for)
    pub(crate) static BROWSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn open_in_browser(url: &str) {
    let Some(url) = web_address(url) else {
        return;
    };
    #[cfg(test)]
    BROWSED.with(|b| b.set(b.get() + 1));
    // (only the app run by its owner opens a browser: never a check or a test)
    if !crate::shell::dialog::system_windows_allowed() {
        return;
    }
    // (no command shell on the way: `cmd /C start` would read `&`, `|` and the like in an
    // address as commands of its own)
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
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
        a.sub = if a.linked { sub::current() } else { None };
        // the subscription's brush packs: shown only while it's confirmed (read off the
        // window's thread: 39 packs)
        // (without it, the monthly packs kept from an earlier subscription still show)
        let on = a.sub.is_some();
        std::thread::spawn(move || sub_brushes::show(on));
    }
    // (a pass that ran out while the app was open stops showing, and its packs with it)
    if a.sub.as_ref().is_some_and(|p| p.exp <= sub::now_ms()) {
        a.sub = None;
        sub_brushes::show(false);
    }
    if a.linked && !a.busy && a.synced_once && a.sub_asked.is_some_and(|t| t.elapsed() >= SUB_EVERY)
    {
        start_sub_check(a);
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
                sub::forget();
                let a = &mut s.account;
                a.busy = false;
                a.linked = false;
                a.sub = None;
                a.note =
                    "This app was unlinked on krayumi.com. Link it again to bring your brushes."
                        .into();
            }
            Msg::SyncFailed(SyncError::Other(e)) => {
                s.account.busy = false;
                s.account.note =
                    format!("Couldn’t bring your brushes: {e}. They’ll come next time.");
            }
            Msg::Sub(r) => {
                let a = &mut s.account;
                a.busy = false;
                finish_sub(a, r);
            }
            Msg::Packs(r) => {
                let a = &mut s.account;
                a.busy = false;
                a.packs_note = match r {
                    Ok(done) => done.note(),
                    Err(SyncError::Unlinked) => String::new(),
                    Err(SyncError::Other(e)) => format!(
                        "Couldn’t bring the subscription’s brush packs: {e}. They’ll come next time."
                    ),
                };
            }
            Msg::Content(r) => {
                s.account.content_note = match r {
                    Ok(done) => sub_packs::note(&done),
                    Err(SyncError::Unlinked) => String::new(),
                    Err(SyncError::Other(e)) => format!(
                        "Couldn’t bring the subscription’s content packs: {e}. They’ll come next time."
                    ),
                };
            }
            Msg::Unlinked(gone) => {
                drop_sets(s, &gone);
                let a = &mut s.account;
                a.busy = false;
                a.linked = false;
                a.sub = None;
                a.sub_note.clear();
                a.note = "Unlinked. Your community brushes were taken off this app.".into();
            }
        }
    }
}

/// What a subscription check found, kept for Settings › Account. Offline or a refusal keeps
/// the pass already held (it's trusted until it runs out).
fn finish_sub(a: &mut AccountUi, r: Result<Checked, SyncError>) {
    match r {
        Ok(Checked::NotOffered) => {
            a.sub_off = true;
            a.sub = None;
            a.sub_note.clear();
        }
        Ok(Checked::Answer(answer, pass)) => {
            a.sub_off = false;
            a.sub_note = if answer.subscribed && pass.is_none() {
                // (subscribed on the website, but no pass this app can check: say so, don't
                // pretend)
                "krayumi.com says you’re subscribed, but this app couldn’t confirm it. Updating the app should fix it.".into()
            } else if answer.past_due {
                "Your last subscription payment didn’t go through. Update your card on krayumi.com to keep it.".into()
            } else {
                String::new()
            };
            a.sub = pass;
        }
        Err(SyncError::Unlinked) => {
            sub::forget();
            a.sub = None;
            a.linked = false;
        }
        Err(SyncError::Other(e)) => {
            a.sub_note =
                format!("Couldn’t check your subscription: {e}. It’ll be checked next time.");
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
            s.settings.brush_builds.remove(id);
        }
    }
}

/// Settings › Account.
pub fn section(f: &mut Frame, a: &mut AccountUi, st: &mut crate::settings::Settings) {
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
        subscription_part(f, a, st);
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

/// Settings › Account's subscription lines (S17-T01): whether the account is subscribed, and
/// where to subscribe or manage it on krayumi.com. Nothing in the app depends on it.
fn subscription_part(f: &mut Frame, a: &mut AccountUi, st: &mut crate::settings::Settings) {
    if a.sub_off {
        return;
    }
    let site = community::site();
    if let Some(p) = &a.sub {
        kit::text(f, &sub::describe(p), 15.0, f.theme().ink, 700);
        kit::text(
            f,
            "Krayumi’s brush packs are in Brushes, each pack its own kind, while you’re subscribed.",
            13.0,
            kit::subtle(),
            400,
        );
        // (a gift from Krayumi has nothing to manage)
        if p.plan != "gift"
            && kit::button(
                f,
                "dialog/settings/account-sub-manage",
                "Manage on krayumi.com",
                Kind::Ghost,
                true,
            )
        {
            open_in_browser(&format!("{site}/account#subscription"));
        }
        // what subscribers get besides content (S17-T09, T11): early betas, a say in what's
        // built, priority bug reports
        f.toggle(
            "dialog/settings/account-early-betas",
            "Get new betas early (before everyone else)",
            &mut st.early_betas,
        );
        f.toggle(
            "dialog/settings/account-badge",
            "Show my ♥ Supporter badge when drawing together",
            &mut st.show_badge,
        );
        crate::shell::cloud_ui::section(f, &mut a.cloud, st);
        kit::text(
            f,
            "Your bug reports are marked priority, and you can suggest features and vote on krayumi.com/ideas (Help › Suggest a feature…).",
            12.0,
            kit::subtle(),
            400,
        );
    } else {
        kit::text(
            f,
            "Not subscribed. The app stays free, every tool: the subscription pays for content and services.",
            13.0,
            kit::subtle(),
            400,
        );
        if kit::button(
            f,
            "dialog/settings/account-sub-see",
            "See the subscription",
            Kind::Ghost,
            true,
        ) {
            open_in_browser(&format!("{site}/subscribe"));
        }
    }
    if kit::button(
        f,
        "dialog/settings/account-sub-check",
        "Check my subscription",
        Kind::Ghost,
        !a.busy,
    ) {
        a.sub_note = "Checking your subscription…".into();
        start_sub_check(a);
    }
    if !a.sub_note.is_empty() {
        kit::text(f, &a.sub_note, 13.0, f.theme().ink, 500);
    }
    if !a.packs_note.is_empty() {
        kit::text(f, &a.packs_note, 13.0, f.theme().ink, 500);
    }
    if !a.content_note.is_empty() {
        kit::text(f, &a.content_note, 13.0, f.theme().ink, 500);
    }
}

#[cfg(test)]
mod web_address_tests {
    use super::web_address;

    #[test]
    fn only_plain_web_addresses_are_opened() {
        for ok in [
            "https://krayumi.com/subscribe",
            "http://127.0.0.1:5173/account#subscription",
            "https://www.paypal.com/donate/?hosted_button_id=ABC123&x=1%20y",
        ] {
            assert_eq!(web_address(ok), Some(ok));
        }
        for bad in [
            "",
            "https://",
            "file:///etc/passwd",
            "calc.exe",
            "--help",
            "https://a.example/ & calc.exe",
            "https://a.example/\"&calc\"",
            "https://a.example/|calc",
            "https://a.example/\ncalc",
            "javascript:alert(1)",
        ] {
            assert_eq!(web_address(bad), None, "{bad:?}");
        }
    }
}
