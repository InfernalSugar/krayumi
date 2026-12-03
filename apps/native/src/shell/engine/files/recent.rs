//! Recent files (`recent` in the config folder: a path a line, newest first).

use std::path::{Path, PathBuf};

#[cfg(test)]
pub use crate::paths::TEST_HOME;
pub use crate::paths::{config_dir, state_dir};

/// The most recent files kept (Settings says how many the start page shows).
pub const MAX: usize = crate::settings::RECENT_MAX as usize;

/// The list's file.
pub fn file() -> PathBuf {
    config_dir().join("recent")
}

/// The recent files that are still there.
pub fn load() -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(file()) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = Vec::new();
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        let p = PathBuf::from(l);
        if p.is_file() && !v.contains(&p) {
            v.push(p);
        }
    }
    v.truncate(MAX);
    v
}

/// `path` first in the list (saved); the list (of those still there).
/// Held while the list is read, changed and written again, so two at once (a save on its
/// own thread and the interface) don't lose one another's change.
static LIST: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn add(path: &Path) -> Vec<PathBuf> {
    let p = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let _held = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load_all();
    v.retain(|x| *x != p);
    v.insert(0, p);
    v.truncate(MAX);
    let text: String = v
        .iter()
        .map(|p| format!("{}\n", p.to_string_lossy()))
        .collect();
    let _ = crate::paths::write_atomic(&file(), text.as_bytes());
    load()
}

/// `path` taken off the list (the file stays); the list.
pub fn remove(path: &Path) -> Vec<PathBuf> {
    let _held = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = load_all();
    v.retain(|x| x != path);
    let text: String = v
        .iter()
        .map(|p| format!("{}\n", p.to_string_lossy()))
        .collect();
    let _ = crate::paths::write_atomic(&file(), text.as_bytes());
    load()
}

/// Every path on the list, there or not (the start page says which have gone).
pub fn load_all() -> Vec<PathBuf> {
    load_all_from(&file())
}

/// [`load_all`] from the list's file (another thread reads it so).
pub fn load_all_from(file: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = Vec::new();
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        let p = PathBuf::from(l);
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v.truncate(MAX);
    v
}
