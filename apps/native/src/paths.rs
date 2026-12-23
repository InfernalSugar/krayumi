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
//! | [`packs_dir`]: content packs downloaded | `$XDG_DATA_HOME/<id>/packs` (`~/.local/share`) | `%APPDATA%\<id>\packs` | `~/Library/Application Support/<id>/packs` |
//!
//! `KRAYUMI_HOME`, when set, holds them instead (`config/`, `state/`, `packs/`): for checks and
//! tests, which never touch the real folders. Unit tests use a folder of their own anyway.

use std::path::{Path, PathBuf};

/// The native app's id: its folders, and the window's app id (the desktop entry's name).
/// A Krayumi project's file extension: `.krayumi` (S15-T19; PencilPilot's was `.ppstudio`).
pub const PROJECT_EXT: &str = "krayumi";
/// The old extension: such projects still open everywhere, and save where they are; new
/// projects are `.krayumi`. (The app's own files kept aside, recovery copies, versions and
/// branches, keep it, so the ones already there are still found.)
pub const OLD_PROJECT_EXT: &str = "ppstudio";

/// Whether an extension (no dot, any case) is a project's: the new one or the old one.
pub fn is_project_ext(x: &str) -> bool {
    x.eq_ignore_ascii_case(PROJECT_EXT) || x.eq_ignore_ascii_case(OLD_PROJECT_EXT)
}

/// Whether a path names a project file (`.krayumi`, or the old `.ppstudio`).
pub fn is_project_file(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(is_project_ext)
}

pub const APP_ID: &str = "app.krayumi.native";
/// The current app's (Tauri's identifier: its data folder's name).
pub const CURRENT_APP_ID: &str = "app.krayumi.studio";
/// The ids from before the app was called Krayumi (PencilPilot): their folders are moved to
/// the new ones the first time the app starts ([`move_old_folders`]), so nothing is lost.
pub const LEGACY_APP_ID: &str = "app.pencilpilot.native";
/// (the current app's, before the rename: read when its folder hasn't been moved yet)
pub const LEGACY_CURRENT_APP_ID: &str = "app.pencilpilot.studio";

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
    {
        let set = std::env::var_os("KRAYUMI_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        // (a test program cargo built, `target/…/deps/…`, with no home given: one of its
        // own, never the person's settings and recent projects; removed when it ends, as
        // the temporary folder may be memory)
        set.or_else(|| {
            static OWN: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
            OWN.get_or_init(|| {
                let exe = std::env::current_exe().ok()?;
                is_test_program(&exe).then(|| {
                    extern "C" fn remove() {
                        let _ = std::fs::remove_dir_all(own_test_home());
                    }
                    // SAFETY: a plain function with no arguments, run once as the process exits
                    unsafe { libc::atexit(remove) };
                    own_test_home()
                })
            })
            .clone()
        })
    }
}

/// A test program's own home (when it gives none).
#[cfg(not(test))]
fn own_test_home() -> PathBuf {
    std::env::temp_dir().join(format!("krayumi-tests-{}", std::process::id()))
}

/// Whether `exe` is a test program cargo built: its name ends in cargo's hash
/// (`b3_qa-0123456789abcdef`), in a `deps` folder or a build's `out` one (newer cargo) inside
/// a `target` one. The app itself is never named so: `target/<profile>/krayumi-native`, a
/// bin folder, an AppImage.
fn is_test_program(exe: &Path) -> bool {
    let hashed = exe
        .file_stem()
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit_once('-'))
        .is_some_and(|(name, h)| {
            !name.is_empty() && h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit())
        });
    let parent = exe.parent().and_then(|p| p.file_name());
    hashed
        && parent.is_some_and(|n| n == "deps" || n == "out")
        && exe
            .ancestors()
            .skip(2)
            .any(|a| a.file_name().is_some_and(|n| n == "target"))
}

/// The folder a test process keeps its files in (and the checks' own folders under it),
/// removed when the process ends.
#[cfg(test)]
pub fn test_root() -> PathBuf {
    static ONCE: std::sync::Once = std::sync::Once::new();
    extern "C" fn remove() {
        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("krayumi-test-{}", std::process::id())),
        );
    }
    ONCE.call_once(|| {
        // SAFETY: a plain function with no arguments, run once as the process exits
        unsafe { libc::atexit(remove) };
    });
    std::env::temp_dir().join(format!("krayumi-test-{}", std::process::id()))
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

/// Where a project that's always saved gets its file when it has none yet (#1144), when
/// Settings › Files names no projects folder: the home folder's `Krayumi` (a test's own
/// folder in the checks).
pub fn default_projects_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("Projects");
    }
    var("HOME")
        .or_else(|| var("USERPROFILE"))
        .unwrap_or_else(std::env::temp_dir)
        .join("Krayumi")
}

/// Settings and the recent projects.
pub fn config_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("config");
    }
    system_config().join(APP_ID)
}

/// Things that can be made again (drawings put on disk past Settings' memory for frames).
pub fn cache_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("cache");
    }
    #[cfg(target_os = "linux")]
    {
        var("XDG_CACHE_HOME")
            .unwrap_or_else(|| home().join(".cache"))
            .join(APP_ID)
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::env::temp_dir().join(APP_ID)
    }
}

/// A folder of this person's own for files made in passing (a page sent to the printer, a
/// film's sound on its way into a video): inside the app's cache, not the temporary folder
/// every account on the computer shares, where a file under a name someone else can guess
/// could be read, or swapped for a link to another file, before it's used.
pub fn scratch_dir() -> PathBuf {
    let d = cache_dir().join("scratch");
    let _ = std::fs::create_dir_all(&d);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    }
    d
}

/// Recovery copies, versions, the window's size and place.
pub fn state_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("state");
    }
    system_state()
}

/// The person's content packs (downloads: free or in the subscription), one folder each.
/// (Linux: `$XDG_DATA_HOME/<id>/packs`; Windows: `%APPDATA%\<id>\packs`; macOS:
/// `~/Library/Application Support/<id>/packs`.)
pub fn packs_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("packs");
    }
    current_app_base()
        .unwrap_or_else(|| home_or_temp().join(".local").join("share"))
        .join(APP_ID)
        .join("packs")
}

/// Krayumi's own brush packs, downloaded for a subscriber (S17-T02): `brush-packs` beside the
/// content packs, one folder each.
pub fn brush_packs_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("brush-packs");
    }
    packs_dir().with_file_name("brush-packs")
}

/// Krayumi's content packs downloaded for a subscriber (S17-T04, T19): `subscription-packs`
/// beside the person's own packs, one folder each (each with its signed `listing.json`).
/// The Hub's packs got from the community (palettes, masks, templates…; brushes go with the
/// community brushes).
pub fn hub_packs_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("hub-packs");
    }
    packs_dir().with_file_name("hub-packs")
}

pub fn subscription_packs_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("subscription-packs");
    }
    packs_dir().with_file_name("subscription-packs")
}

/// Where scripts are kept (Settings › Plugins › Scripts): `scripts` beside the plugins.
pub fn scripts_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("scripts");
    }
    plugins_dir().with_file_name("scripts")
}

/// Plugins installed (`.krayumi-plugin` files), beside the packs.
pub fn plugins_dir() -> PathBuf {
    if let Some(h) = override_home() {
        return h.join("plugins");
    }
    current_app_base()
        .unwrap_or_else(|| home_or_temp().join(".local").join("share"))
        .join(APP_ID)
        .join("plugins")
}

fn home_or_temp() -> PathBuf {
    var("HOME").unwrap_or_else(std::env::temp_dir)
}

/// The current app's data folder (Tauri's `app_data_dir`): drawing together's key is read
/// from its `share/`. None when there's no home folder to find it from.
pub fn current_app_data_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(h) = override_home() {
        return Some(h.join("current-app"));
    }
    let base = current_app_base()?;
    let now = base.join(CURRENT_APP_ID);
    let before = base.join(LEGACY_CURRENT_APP_ID);
    Some(if !now.exists() && before.is_dir() {
        before
    } else {
        now
    })
}

/// Moves the folders from before the rename (PencilPilot's) to the new ones, once: only
/// when the new one isn't there yet, so it never overwrites anything. Run at start, before
/// anything reads or writes them. (Checks and tests, with their own home, are left alone.)
pub fn move_old_folders() {
    if override_home().is_some() {
        return;
    }
    for now in [system_config().join(APP_ID), system_state()] {
        move_old_folder(&now);
    }
}

fn move_old_folder(now: &Path) {
    if now.file_name().is_none_or(|n| n != APP_ID) {
        return;
    }
    move_into(&now.with_file_name(LEGACY_APP_ID), now);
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
    fn the_old_folders_move_to_the_new_names() {
        let d = std::env::temp_dir().join(format!("pp-move-{}", std::process::id()));
        let now = d.join(APP_ID);
        let before = d.join(LEGACY_APP_ID);
        std::fs::create_dir_all(&before).unwrap();
        std::fs::write(before.join("settings.json"), b"{}").unwrap();
        move_old_folder(&now);
        assert_eq!(std::fs::read(now.join("settings.json")).unwrap(), b"{}");
        assert!(!before.exists());
        // (never over a new one)
        std::fs::create_dir_all(&before).unwrap();
        std::fs::write(before.join("settings.json"), b"old").unwrap();
        move_old_folder(&now);
        assert_eq!(std::fs::read(now.join("settings.json")).unwrap(), b"{}");
        assert!(before.exists());
        // (a move cut short finishes later: what the new one lacks comes over)
        std::fs::write(before.join("recent"), b"r").unwrap();
        move_old_folder(&now);
        assert_eq!(std::fs::read(now.join("recent")).unwrap(), b"r");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_beta_has_its_own_id() {
        assert_ne!(APP_ID, CURRENT_APP_ID);
        assert!(!system_config().join(APP_ID).ends_with(CURRENT_APP_ID));
    }
}

#[cfg(test)]
mod test_program_tests {
    use super::is_test_program;
    use std::path::Path;

    /// Only a test program cargo built gets a home of its own: never the app, wherever it's
    /// installed or run from.
    #[test]
    fn only_test_programs_count_as_tests() {
        for exe in [
            "/home/u/proj/target/debug/deps/b3_qa-0123456789abcdef",
            "/home/u/proj/target/release/deps/shell_qa-99aabbccddeeff00",
            "/home/u/proj/target/x86_64-unknown-linux-gnu/debug/deps/t-0000000000000001",
            // (newer cargo's layout)
            "/home/u/proj/target/debug/build/krayumi-native/057c0a86a30cc8ba/out/b6_engine_qa-057c0a86a30cc8ba",
        ] {
            assert!(is_test_program(Path::new(exe)), "{exe}");
        }
        for exe in [
            "/home/u/.local/bin/krayumi-native",
            "/home/u/.local/bin/Krayumi.AppImage",
            "/tmp/.mount_KrayumABC/usr/bin/krayumi-native",
            "/home/u/proj/target/debug/krayumi-native",
            "/home/u/proj/target/release/examples/pen",
            "/opt/deps/krayumi-native",
            "/home/u/target/deps",
            "/home/u/proj/target/debug/deps/krayumi-native",
            "/home/u/.local/bin/out/krayumi-0123456789abcdef",
        ] {
            assert!(!is_test_program(Path::new(exe)), "{exe}");
        }
    }
}

#[cfg(test)]
mod project_ext_tests {
    use super::*;

    #[test]
    fn krayumi_files_and_older_ppstudio_ones_are_projects() {
        assert!(is_project_file("/films/Morning.krayumi"));
        assert!(is_project_file("Morning.KRAYUMI"));
        assert!(is_project_file("/old/Morning.ppstudio"));
        assert!(!is_project_file("Morning.krayumi.txt"));
        assert!(!is_project_file("Morning.kra"));
        assert!(!is_project_file("krayumi"));
        assert!(is_project_ext("krayumi") && is_project_ext("ppstudio") && !is_project_ext("psd"));
    }
}
