//! Plugins (#970): the ones installed (`.krayumi-plugin` files in [`dir`]), which are
//! switched on (Settings' `plugins_on`: each one's id and the permissions allowed it), and
//! their compiled filters. Checking, the format and the sandbox are `krayumi-plugins`'.
//!
//! - Off by default: an imported plugin does nothing until it's switched on in Settings ›
//!   Plugins, its permissions shown and allowed. Switched off (or removed), everything it
//!   added goes: its entry under Adjust › Filters.
//! - A plugin that fails on the GPU, or takes too long, is switched off and the app says
//!   so; the app carries on.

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
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let file = d.join(format!("{}.{EXTENSION}", p.manifest.id));
    crate::paths::write_atomic(&file, bytes).map_err(|e| e.to_string())?;
    st.plugins_on.remove(&p.manifest.id);
    forget();
    Ok(p)
}

/// Installs Krayumi's sample filter (switched off, as any other).
pub fn install_sample(st: &mut Settings) -> Result<Plugin, String> {
    let bytes = krayumi_plugins::sample().write()?;
    install(&bytes, st)
}

/// Removes a plugin: its file, and its switch.
pub fn remove(id: &str, st: &mut Settings) {
    let _ = std::fs::remove_file(dir().join(format!("{id}.{EXTENSION}")));
    st.plugins_on.remove(id);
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

/// The filter plugins switched on, for Adjust › Filters.
pub fn filters_on(st: &Settings) -> Vec<Plugin> {
    if st.plugins_on.is_empty() {
        return Vec::new();
    }
    installed().into_iter().filter(|p| is_on(p, st)).collect()
}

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

    #[test]
    fn a_plugin_comes_in_off_and_runs_only_once_allowed() {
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
        // a bad file isn't kept
        assert!(install(b"nope", &mut st).is_err());
        assert!(installed().is_empty());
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
