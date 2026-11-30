//! The app was called PencilPilot before it was called Krayumi, and its folders were named
//! after that id. They're moved to the new id's folders the first time it starts (projects'
//! recovery copies, drawing together's key, the window's saved settings, its web storage),
//! so nothing is lost. Run before Tauri starts, so nothing reads or writes them yet.

use std::path::{Path, PathBuf};

/// Tauri's identifier from before the rename (tauri.conf.json's is the new one).
const LEGACY_IDENTIFIER: &str = "app.pencilpilot.studio";
const IDENTIFIER: &str = "app.krayumi.studio";

/// The settings' names from before the rename (PENCILPILOT_FFMPEG …) still work: each is
/// read as its new name (KRAYUMI_FFMPEG …) when that isn't set.
const LEGACY_ENV_PREFIX: &str = "PENCILPILOT_";

pub fn carry_over() {
    for (k, v) in std::env::vars_os() {
        let Some(rest) = k.to_str().and_then(|k| k.strip_prefix(LEGACY_ENV_PREFIX)) else {
            continue;
        };
        let now = format!("KRAYUMI_{rest}");
        if std::env::var_os(&now).is_none() {
            // SAFETY: at the very start, before any thread is made
            unsafe { std::env::set_var(now, v) };
        }
    }
    for base in bases() {
        move_folder(&base);
    }
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The folders Tauri keeps an app's folders in (data, local data, config, cache).
fn bases() -> Vec<PathBuf> {
    let mut b: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "linux")]
    {
        let home = var("HOME").unwrap_or_default();
        b.push(var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")));
        b.push(var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")));
        b.push(var("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")));
    }
    #[cfg(windows)]
    {
        b.extend(var("APPDATA"));
        b.extend(var("LOCALAPPDATA"));
    }
    #[cfg(target_os = "macos")]
    {
        let home = var("HOME").unwrap_or_default();
        b.push(home.join("Library/Application Support"));
        b.push(home.join("Library/Caches"));
        b.push(home.join("Library/WebKit"));
    }
    // (Tauri's own folders are always absolute: a relative one isn't one of them)
    b.retain(|p| p.is_absolute());
    b.dedup();
    b
}

/// Moves `base/<old id>` to `base/<new id>` ([`move_into`]).
fn move_folder(base: &Path) {
    move_into(&base.join(LEGACY_IDENTIFIER), &base.join(IDENTIFIER));
}

/// Moves `before` to `now`: whole when `now` isn't there yet, else (or when that fails, as
/// it can on Windows while a file in it is open) each thing in it that `now` doesn't have
/// yet, so a move that was cut short finishes on a later start. Never over anything.
fn move_into(before: &Path, now: &Path) {
    if !before.is_dir() {
        return;
    }
    if !now.exists() && std::fs::rename(before, now).is_ok() {
        return;
    }
    let _ = std::fs::create_dir_all(now);
    let Ok(entries) = std::fs::read_dir(before) else {
        return;
    };
    let mut left = false;
    for e in entries.flatten() {
        let to = now.join(e.file_name());
        if to.exists() || std::fs::rename(e.path(), &to).is_err() {
            left = true;
        }
    }
    if !left {
        let _ = std::fs::remove_dir(before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_identifier_is_tauris() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], IDENTIFIER);
        assert_ne!(LEGACY_IDENTIFIER, IDENTIFIER);
    }

    #[test]
    fn old_folders_move_and_never_over_new_ones() {
        let d = std::env::temp_dir().join(format!("kr-old-name-{}", std::process::id()));
        std::fs::create_dir_all(d.join(LEGACY_IDENTIFIER).join("share")).unwrap();
        std::fs::write(d.join(LEGACY_IDENTIFIER).join("share/key"), b"k").unwrap();
        move_folder(&d);
        assert_eq!(
            std::fs::read(d.join(IDENTIFIER).join("share/key")).unwrap(),
            b"k"
        );
        assert!(!d.join(LEGACY_IDENTIFIER).exists());
        std::fs::create_dir_all(d.join(LEGACY_IDENTIFIER)).unwrap();
        std::fs::write(d.join(LEGACY_IDENTIFIER).join("x"), b"old").unwrap();
        move_folder(&d);
        assert_eq!(std::fs::read(d.join(IDENTIFIER).join("x")).unwrap(), b"old");
        // (what the new folder has already is never replaced)
        std::fs::create_dir_all(d.join(LEGACY_IDENTIFIER).join("share")).unwrap();
        std::fs::write(d.join(LEGACY_IDENTIFIER).join("share/key"), b"old").unwrap();
        move_folder(&d);
        assert_eq!(
            std::fs::read(d.join(IDENTIFIER).join("share/key")).unwrap(),
            b"k"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
