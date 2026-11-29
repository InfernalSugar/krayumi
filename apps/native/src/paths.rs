//! Where the app keeps its files, on each system (the one place that knows the systems'
//! folder conventions: the rest of the app asks here).
//!
//! The beta has its own app id, [`APP_ID`], so it installs beside the current app without
//! sharing its files; only drawing together's key is read from the current app's folder
//! ([`current_app_data_dir`]), so the others still know this computer.
//!
//! | | Linux | Windows | macOS |
//! |---|---|---|---|
//! | [`config_dir`]: settings, recent projects | `$XDG_CONFIG_HOME/<id>` (`~/.config`) | `%APPDATA%\<id>` | `~/Library/Application Support/<id>` |
//! | [`state_dir`]: recovery copies, versions, the window's size | `$XDG_STATE_HOME/<id>` (`~/.local/state`) | `%LOCALAPPDATA%\<id>` | `~/Library/Application Support/<id>/state` |
//!
//! `PENCILPILOT_HOME`, when set, holds both instead (`config/`, `state/`): for checks and
//! tests, which never touch the real folders. Unit tests use a folder of their own anyway.

use std::path::PathBuf;

/// The native app's id: its folders, and the window's app id (the desktop entry's name).
pub const APP_ID: &str = "app.pencilpilot.native";
/// The current app's (Tauri's identifier: its data folder's name).
pub const CURRENT_APP_ID: &str = "app.pencilpilot.studio";

#[cfg(test)]
thread_local! {
    /// (checks: a folder of a check's own, instead of the one all share)
    pub static TEST_HOME: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// The folder everything goes in instead, for checks and tests (none: the system's).
fn override_home() -> Option<PathBuf> {
    #[cfg(test)]
    {
        // (unit tests never touch the real ones, nor each other's)
        if let Some(d) = TEST_HOME.with(|h| h.borrow().clone()) {
            return Some(d);
        }
        Some(test_root())
    }
    #[cfg(not(test))]
    std::env::var_os("PENCILPILOT_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The folder a test process keeps its files in (and the checks' own folders under it),
/// removed when the process ends.
#[cfg(test)]
pub fn test_root() -> PathBuf {
    static ONCE: std::sync::Once = std::sync::Once::new();
    extern "C" fn remove() {
        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("pencilpilot-test-{}", std::process::id())),
        );
    }
    ONCE.call_once(|| {
        // SAFETY: a plain function with no arguments, run once as the process exits
        unsafe { libc::atexit(remove) };
    });
    std::env::temp_dir().join(format!("pencilpilot-test-{}", std::process::id()))
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(windows))]
fn home() -> PathBuf {
    var("HOME").unwrap_or_default()
}

/// Settings and the recent projects.
pub fn config_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("config");
    }
    system_config().join(APP_ID)
}

/// Recovery copies, versions, the window's size and place.
pub fn state_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("state");
    }
    system_state()
}

/// The current app's data folder (Tauri's `app_data_dir`): drawing together's key is read
/// from its `share/`. None when there's no home folder to find it from.
pub fn current_app_data_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(h) = override_home() {
        return Some(h.join("current-app"));
    }
    current_app_base().map(|b| b.join(CURRENT_APP_ID))
}

#[cfg(target_os = "linux")]
fn system_config() -> PathBuf {
    var("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

#[cfg(target_os = "linux")]
fn system_state() -> PathBuf {
    var("XDG_STATE_HOME")
        .unwrap_or_else(|| home().join(".local").join("state"))
        .join(APP_ID)
}

#[cfg(target_os = "linux")]
fn current_app_base() -> Option<PathBuf> {
    var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")))
}

#[cfg(windows)]
fn system_config() -> PathBuf {
    var("APPDATA").unwrap_or_else(std::env::temp_dir)
}

#[cfg(windows)]
fn system_state() -> PathBuf {
    var("LOCALAPPDATA")
        .or_else(|| var("APPDATA"))
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_ID)
}

#[cfg(windows)]
fn current_app_base() -> Option<PathBuf> {
    var("APPDATA")
}

#[cfg(target_os = "macos")]
fn system_config() -> PathBuf {
    home().join("Library").join("Application Support")
}

#[cfg(target_os = "macos")]
fn system_state() -> PathBuf {
    system_config().join(APP_ID).join("state")
}

#[cfg(target_os = "macos")]
fn current_app_base() -> Option<PathBuf> {
    var("HOME").map(|h| h.join("Library").join("Application Support"))
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn system_config() -> PathBuf {
    home().join(".config")
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn system_state() -> PathBuf {
    home().join(".local").join("state").join(APP_ID)
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn current_app_base() -> Option<PathBuf> {
    var("HOME").map(|h| h.join(".local").join("share"))
}

/// Writes `bytes` to `path` whole or not at all (a file beside it, then renamed over it),
/// making its folder first.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".saving");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_keep_to_their_own_folder() {
        let d = std::env::temp_dir().join(format!("pp-paths-{}", std::process::id()));
        TEST_HOME.with(|h| *h.borrow_mut() = Some(d.clone()));
        assert_eq!(config_dir(), d.join("config"));
        assert_eq!(state_dir(), d.join("state"));
        assert_eq!(current_app_data_dir(), Some(d.join("current-app")));
        let f = state_dir().join("a").join("b.json");
        write_atomic(&f, b"{}").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"{}");
        let _ = std::fs::remove_dir_all(&d);
        TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    #[test]
    fn the_beta_has_its_own_id() {
        assert_ne!(APP_ID, CURRENT_APP_ID);
        assert!(!system_config().join(APP_ID).ends_with(CURRENT_APP_ID));
    }
}
