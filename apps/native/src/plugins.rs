//! Plugins (#970): the ones installed (`.krayumi-plugin` files in [`dir`]), which are
//! switched on (Settings' `plugins_on`: each one's id and the permissions allowed it), and
//! their compiled filters. Checking, the format and the sandbox are `krayumi-plugins`'.
//!
//! - Off by default: an imported plugin does nothing until it's switched on in Settings ›
//!   Plugins, its permissions shown and allowed. Switched off (or removed), everything it
//!   added goes: its entry under Adjust › Filters.
//! - A plugin that fails on the GPU, or takes too long, is switched off and the app says
//!   so; the app carries on.
//! - All of them off at once (Settings' `plugins_all_off`, Restricted mode): nothing a
//!   plugin added is offered, each one's own switch kept for when they're back on.
//! - Signed (#404): a signed plugin's key is kept by its id the first time it's added; an
//!   update must be signed with that key, or it isn't installed (the one there stays).
//!   An unsigned plugin is added, and Settings › Plugins says it isn't signed.
//! - Safe mode: a plugin's id is on disk while it runs ([`running`], [`done_running`]).
//!   If Krayumi closes in it (a crash, a driver reset, the process killed), the next start
//!   finds it there and starts with every plugin off ([`safe_mode_at_start`]).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use krayumi_plugins::{Permission, Plugin};

use crate::settings::Settings;

/// The file extension of a plugin.
pub const EXTENSION: &str = "krayumi-plugin";

/// One that runs longer than this (a preview's run) is switched off.
pub const TOO_LONG: std::time::Duration = std::time::Duration::from_secs(2);

/// Where installed plugins are kept.
pub fn dir() -> PathBuf {
    crate::paths::plugins_dir()
}

/// What's installed, read once and kept (read again after an install or a removal).
static INSTALLED: Mutex<Option<Vec<Plugin>>> = Mutex::new(None);
/// Each plugin's compiled filter (its id → SPIR-V words), kept while it's installed.
static COMPILED: Mutex<BTreeMap<String, Arc<Vec<u32>>>> = Mutex::new(BTreeMap::new());

/// The plugins installed, by name.
pub fn installed() -> Vec<Plugin> {
    let Ok(mut g) = INSTALLED.lock() else {
        return Vec::new();
    };
    g.get_or_insert_with(|| read_dir(&dir())).clone()
}

fn read_dir(d: &std::path::Path) -> Vec<Plugin> {
    let mut out: Vec<Plugin> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|p| std::fs::read(&p).ok())
        .filter_map(|b| Plugin::read(&b).ok())
        .collect();
    out.sort_by(|a, b| {
        a.manifest
            .name
            .to_lowercase()
            .cmp(&b.manifest.name.to_lowercase())
    });
    out.dedup_by(|a, b| a.manifest.id == b.manifest.id);
    out
}

fn forget() {
    if let Ok(mut g) = INSTALLED.lock() {
        *g = None;
    }
    if let Ok(mut c) = COMPILED.lock() {
        c.clear();
    }
}

/// Installs a plugin file's bytes (checked first: a bad one isn't kept). It comes in
/// switched off; one with the same id is replaced and switched off again until allowed.
pub fn install(bytes: &[u8], st: &mut Settings) -> Result<Plugin, String> {
    let p = Plugin::read(bytes)?;
    // an update of a signed plugin: signed by the same author, or not taken
    if let Some(known) = st.plugins_signers.get(&p.manifest.id)
        && p.signer.as_ref() != Some(known)
    {
        return Err(format!(
            "it isn't signed by whoever made the {} you have, so it can't replace it (remove that one first, if you trust this one)",
            p.manifest.name
        ));
    }
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let file = d.join(format!("{}.{EXTENSION}", p.manifest.id));
    crate::paths::write_atomic(&file, bytes).map_err(|e| e.to_string())?;
    st.plugins_on.remove(&p.manifest.id);
    if let Some(k) = &p.signer {
        st.plugins_signers.insert(p.manifest.id.clone(), k.clone());
    }
    forget();
    Ok(p)
}

/// Installs Krayumi's sample filter (switched off, as any other).
pub fn install_sample(st: &mut Settings) -> Result<Plugin, String> {
    let bytes = krayumi_plugins::sample().write()?;
    install(&bytes, st)
}

/// Installs Krayumi's sample action (switched off, as any other).
pub fn install_sample_action(st: &mut Settings) -> Result<Plugin, String> {
    let bytes = krayumi_plugins::sample_action().write()?;
    install(&bytes, st)
}

/// Removes a plugin: its file, and its switch.
pub fn remove(id: &str, st: &mut Settings) {
    let _ = std::fs::remove_file(dir().join(format!("{id}.{EXTENSION}")));
    st.plugins_on.remove(id);
    st.plugins_signers.remove(id);
    forget();
}

/// The permission's name as Settings keeps it.
fn name_of(p: Permission) -> String {
    serde_json::to_value(p)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

/// Whether `p` is switched on: allowed every permission it asks for now (an update asking
/// for more is off until allowed again).
pub fn is_on(p: &Plugin, st: &Settings) -> bool {
    // (still by the author it was when it was allowed: a file put in its place on disk,
    // unsigned or signed by someone else, doesn't inherit what that one was allowed)
    if st
        .plugins_signers
        .get(&p.manifest.id)
        .is_some_and(|known| p.signer.as_ref() != Some(known))
    {
        return false;
    }
    st.plugins_on.get(&p.manifest.id).is_some_and(|allowed| {
        p.manifest
            .permissions
            .iter()
            .all(|x| allowed.contains(&name_of(*x)))
    })
}

/// Switches `p` on, its permissions allowed (the person said yes to them).
pub fn switch_on(p: &Plugin, st: &mut Settings) {
    st.plugins_on.insert(
        p.manifest.id.clone(),
        p.manifest.permissions.iter().map(|x| name_of(*x)).collect(),
    );
}

/// Switches a plugin off (it stays installed).
pub fn switch_off(id: &str, st: &mut Settings) {
    st.plugins_on.remove(id);
}

/// The file naming the plugin running now (gone when none is).
fn running_file() -> PathBuf {
    crate::paths::state_dir().join("plugin-running")
}

/// A plugin is about to run: its id kept on disk until [`done_running`], so a start after
/// Krayumi closed in it knows which.
pub fn running(id: &str) {
    let f = running_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&f, id);
}

/// The plugin finished (well or not): nothing is running.
pub fn done_running() {
    let _ = std::fs::remove_file(running_file());
}

/// Why plugins are all off this run, when safe mode switched them off (the plugin's name).
static SAFE_MODE: Mutex<Option<String>> = Mutex::new(None);

/// At the start: when the last run closed while a plugin was running, every plugin is
/// switched off (safe mode, kept in Settings until switched back on) and that plugin's
/// name is given back to say so. None after an ordinary run.
pub fn safe_mode_at_start(st: &mut Settings) -> Option<String> {
    let f = running_file();
    let id = std::fs::read_to_string(&f).ok()?;
    let _ = std::fs::remove_file(&f);
    let id = id.trim().to_string();
    let name = installed()
        .into_iter()
        .find(|p| p.manifest.id == id)
        .map_or_else(|| id.clone(), |p| p.manifest.name);
    st.plugins_all_off = true;
    crate::settings::save(st);
    if let Ok(mut g) = SAFE_MODE.lock() {
        *g = Some(name.clone());
    }
    Some(name)
}

/// The plugin safe mode switched everything off for this run, if it did.
pub fn safe_mode_reason() -> Option<String> {
    SAFE_MODE.lock().ok().and_then(|g| g.clone())
}

/// Every plugin switched off together, or back to each one's own switch. Back on, safe
/// mode's word goes.
pub fn set_all_off(off: bool, st: &mut Settings) {
    st.plugins_all_off = off;
    if !off && let Ok(mut g) = SAFE_MODE.lock() {
        *g = None;
    }
}

/// The plugins of a kind switched on (none while all are off).
fn on_of_kind(st: &Settings, kind: krayumi_plugins::Kind) -> Vec<Plugin> {
    if st.plugins_all_off || st.plugins_on.is_empty() {
        return Vec::new();
    }
    installed()
        .into_iter()
        .filter(|p| p.manifest.kind == kind && is_on(p, st))
        .collect()
}

/// The filter plugins switched on, for Adjust › Filters (none while all are off).
pub fn filters_on(st: &Settings) -> Vec<Plugin> {
    on_of_kind(st, krayumi_plugins::Kind::Filter)
}

/// The action plugins switched on (#404), as scripts for File › Scripts: each run as
/// [`ACTION_RUN`] and its id (none while all are off).
pub fn action_scripts(st: &Settings) -> Vec<crate::scripts::Script> {
    on_of_kind(st, krayumi_plugins::Kind::Action)
        .into_iter()
        .map(|p| crate::scripts::Script {
            file: format!("{ACTION_RUN}{}", p.manifest.id),
            menu: p.manifest.name.clone(),
            code: p.code,
        })
        .collect()
}

/// An action plugin's script "file" (what `Script: run` names): this, then its id.
pub const ACTION_RUN: &str = "plugin:";

/// A plugin switched on, by id.
pub fn on_by_id(id: &str, st: &Settings) -> Option<Plugin> {
    filters_on(st).into_iter().find(|p| p.manifest.id == id)
}

/// A filter's compiled shader (made once).
pub fn compiled(p: &Plugin) -> Result<Arc<Vec<u32>>, String> {
    if let Ok(c) = COMPILED.lock()
        && let Some(w) = c.get(&p.manifest.id)
    {
        return Ok(w.clone());
    }
    let w = Arc::new(krayumi_plugins::compile_filter(&p.code)?);
    if let Ok(mut c) = COMPILED.lock() {
        c.insert(p.manifest.id.clone(), w.clone());
    }
    Ok(w)
}

/// A layer's pixels (premultiplied linear fix15) as a filter takes them: straight sRGB
/// 0–1, worked out on every core.
pub fn to_straight(px: &[[u16; 4]]) -> Vec<[f32; 4]> {
    let mut out = vec![[0f32; 4]; px.len()];
    par(px, &mut out, |p| {
        let (c, a) = brush::layers::unpremul_srgb(*p);
        [c[0], c[1], c[2], a]
    });
    out
}

/// [`to_straight`]'s way back.
pub fn from_straight(px: &[[f32; 4]]) -> Vec<[u16; 4]> {
    let mut out = vec![[0u16; 4]; px.len()];
    par(px, &mut out, |p| {
        brush::layers::premul_fix15([p[0], p[1], p[2]], p[3])
    });
    out
}

fn par<A: Sync, B: Send>(src: &[A], dst: &mut [B], f: impl Fn(&A) -> B + Sync) {
    let n = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(16);
    let chunk = src.len().div_ceil(n).max(4096);
    std::thread::scope(|sc| {
        for (s, d) in src.chunks(chunk).zip(dst.chunks_mut(chunk)) {
            let f = &f;
            sc.spawn(move || {
                for (a, b) in s.iter().zip(d.iter_mut()) {
                    *b = f(a);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (the installed list is kept for the whole program: one test at a time with it)
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    #[test]
    fn a_plugin_comes_in_off_and_runs_only_once_allowed() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let home =
            std::env::temp_dir().join(format!("krayumi-plugins-test-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        forget();
        let mut st = Settings::default();
        let p = install_sample(&mut st).unwrap();
        assert_eq!(installed().len(), 1);
        assert!(!is_on(&p, &st), "off by default");
        assert!(filters_on(&st).is_empty());
        switch_on(&p, &mut st);
        assert!(is_on(&p, &st));
        assert_eq!(filters_on(&st).len(), 1);
        assert!(compiled(&p).is_ok());
        // an update asking for more is off again until allowed
        st.plugins_on
            .get_mut(&p.manifest.id)
            .unwrap()
            .retain(|x| x != "change-artwork");
        assert!(!is_on(&p, &st));
        switch_on(&p, &mut st);
        // switched off, it's gone from the filters; removed, from the disk too
        switch_off(&p.manifest.id, &mut st);
        assert!(filters_on(&st).is_empty());
        remove(&p.manifest.id, &mut st);
        assert!(installed().is_empty());
        // an action plugin: off until allowed, then a script for File › Scripts (and
        // never a filter)
        let a = install_sample_action(&mut st).unwrap();
        assert!(action_scripts(&st).is_empty());
        switch_on(&a, &mut st);
        let sc = action_scripts(&st);
        assert_eq!(sc.len(), 1);
        assert_eq!(sc[0].file, format!("{ACTION_RUN}{}", a.manifest.id));
        assert!(filters_on(&st).is_empty());
        set_all_off(true, &mut st);
        assert!(action_scripts(&st).is_empty());
        set_all_off(false, &mut st);
        remove(&a.manifest.id, &mut st);
        // a bad file isn't kept
        assert!(install(b"nope", &mut st).is_err());
        assert!(installed().is_empty());
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
        forget();
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn all_off_hides_every_plugin_and_a_crash_in_one_starts_in_safe_mode() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let home =
            std::env::temp_dir().join(format!("krayumi-plugins-safe-test-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        forget();
        let mut st = Settings::default();
        let p = install_sample(&mut st).unwrap();
        switch_on(&p, &mut st);
        assert_eq!(filters_on(&st).len(), 1);
        // all off: none offered, each one's switch kept for when they're back
        set_all_off(true, &mut st);
        assert!(filters_on(&st).is_empty());
        assert!(on_by_id(&p.manifest.id, &st).is_none());
        set_all_off(false, &mut st);
        assert_eq!(filters_on(&st).len(), 1);
        // an ordinary run: nothing left behind, no safe mode
        running(&p.manifest.id);
        done_running();
        assert_eq!(safe_mode_at_start(&mut st), None);
        assert!(!st.plugins_all_off);
        // Krayumi closed while it ran: the next start has every plugin off, and says which
        running(&p.manifest.id);
        assert_eq!(
            safe_mode_at_start(&mut st).as_deref(),
            Some(p.manifest.name.as_str())
        );
        assert!(st.plugins_all_off);
        assert!(filters_on(&st).is_empty());
        assert!(safe_mode_reason().is_some());
        // said once: the start after that is ordinary
        assert_eq!(safe_mode_at_start(&mut st), None);
        set_all_off(false, &mut st);
        assert!(safe_mode_reason().is_none());
        assert!(is_on(&p, &st), "its own switch was kept");
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
        forget();
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn an_update_of_a_signed_plugin_must_come_from_its_author() {
        use ed25519_dalek::SigningKey;
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let home =
            std::env::temp_dir().join(format!("krayumi-plugins-sign-test-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        forget();
        let mut st = Settings::default();
        let file = krayumi_plugins::sample().write().unwrap();
        let mine = SigningKey::from_bytes(&[1u8; 32]);
        let theirs = SigningKey::from_bytes(&[2u8; 32]);
        let sign = |k: &SigningKey| krayumi_plugins::sign::sign(&file, k).unwrap();
        // added signed: its author's key kept
        let p = install(&sign(&mine), &mut st).unwrap();
        assert!(p.signer.is_some());
        assert_eq!(st.plugins_signers.get(&p.manifest.id), p.signer.as_ref());
        switch_on(&p, &mut st);
        // an update signed by someone else, or not signed: refused, the one there kept on
        assert!(install(&sign(&theirs), &mut st).is_err());
        assert!(install(&file, &mut st).is_err());
        assert_eq!(installed()[0].signer, p.signer);
        assert!(is_on(&p, &st));
        // by the same author: taken (off until allowed again, as any update)
        assert!(install(&sign(&mine), &mut st).is_ok());
        // removed, the key goes: another's can be added after that
        remove(&p.manifest.id, &mut st);
        assert!(st.plugins_signers.is_empty());
        assert!(install(&sign(&theirs), &mut st).is_ok());
        remove(&p.manifest.id, &mut st);
        // unsigned, then signed: the key is kept from then on
        install(&file, &mut st).unwrap();
        assert!(st.plugins_signers.is_empty());
        install(&sign(&mine), &mut st).unwrap();
        assert!(install(&file, &mut st).is_err());
        remove(&p.manifest.id, &mut st);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
        forget();
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn pixels_go_to_straight_srgb_and_back() {
        let px = [
            [0u16, 0, 0, 0],
            [32768, 16384, 0, 32768],
            [8192, 0, 4096, 16384],
        ];
        let s = to_straight(&px);
        assert_eq!(s[0][3], 0.0);
        assert!((s[1][0] - 1.0).abs() < 1e-5);
        assert!((s[2][3] - 0.5).abs() < 1e-6);
        let back = from_straight(&s);
        for (a, b) in px.iter().zip(&back) {
            for k in 0..4 {
                assert!((a[k] as i32 - b[k] as i32).abs() <= 2, "{a:?} → {b:?}");
            }
        }
    }
}
