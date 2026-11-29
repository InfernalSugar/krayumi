//! Version history: before a save replaces a project's file, the file as it was is kept
//! (on the save's own thread, never the window's), the newest of them as many as Settings
//! says (20 unless changed; 0 keeps none). File › Versions… lists them; one opens as the
//! project with its changes unsaved, as in the current app.
//!
//! The current app's layout, so each project's history carries on at the switch:
//! `versions/<the first 16 hex digits of the BLAKE3 of the project's path>/v<ms>.ppstudio`,
//! with `path.txt` naming the project. They're in the state folder ([`crate::paths`]).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::listing::{self, Listed};

/// The folder a project's versions live in.
pub fn dir(project: &Path) -> PathBuf {
    let key = blake3::hash(project.to_string_lossy().as_bytes()).to_hex();
    crate::paths::state_dir().join("versions").join(&key[..16])
}

/// Before a save replaces `project`: keeps the file as it is now as a version, the newest
/// `kept` staying (0: none; nothing to keep when there's no file yet).
pub fn keep(project: &Path, kept: usize) -> Result<(), String> {
    keep_in(&dir(project), project, kept)
}

/// [`keep`] into the folder `d` (`dir(project)`: the save's thread is given it).
pub fn keep_in(d: &Path, project: &Path, kept: usize) -> Result<(), String> {
    if !project.is_file() || kept == 0 {
        return Ok(());
    }
    let d = d.to_path_buf();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::write(d.join("path.txt"), project.to_string_lossy().as_bytes())
        .map_err(|e| e.to_string())?;
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_millis());
    // (after every one there: two saves in one millisecond stay in order)
    let n = files(&d)
        .iter()
        .map(|(n, _)| n + 1)
        .max()
        .map_or(ms, |next| next.max(ms));
    let to = d.join(format!("v{n}.ppstudio"));
    // (copied beside, then renamed: a version is whole or not there)
    let tmp = d.join("copying.part");
    std::fs::copy(project, &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &to).map_err(|e| e.to_string())?;
    prune(&d, kept);
    Ok(())
}

/// Only the newest `kept` stay.
fn prune(d: &Path, kept: usize) {
    let mut all = files(d);
    all.sort_by_key(|(n, _)| *n);
    let extra = all.len().saturating_sub(kept);
    for (_, p) in &all[..extra] {
        let _ = std::fs::remove_file(p);
    }
}

/// The versions' files and their times (ms, from their names).
fn files(d: &Path) -> Vec<(u128, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(d) else {
        return Vec::new();
    };
    rd.flatten()
        .filter_map(|e| {
            let p = e.path();
            let n = p
                .file_name()?
                .to_str()?
                .strip_prefix('v')?
                .strip_suffix(".ppstudio")?
                .parse()
                .ok()?;
            Some((n, p))
        })
        .collect()
}

/// When a version was kept (from its name).
pub fn kept_at(version: &Path) -> Option<SystemTime> {
    let n: u64 = version
        .file_name()?
        .to_str()?
        .strip_prefix('v')?
        .strip_suffix(".ppstudio")?
        .parse()
        .ok()?;
    Some(UNIX_EPOCH + std::time::Duration::from_millis(n))
}

/// A project's versions, newest first, with their details (call it off the window's
/// thread: each one's manifest and thumbnail are read).
pub fn list(project: &Path) -> Vec<Listed> {
    list_in(&dir(project), project)
}

/// [`list`] from the folder `d` (`dir(project)`: another thread lists them so).
pub fn list_in(d: &Path, project: &Path) -> Vec<Listed> {
    let mut all = files(d);
    all.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    all.into_iter()
        .map(|(_, p)| {
            let mut item = listing::peek(&p, listing::stem(project));
            item.modified = kept_at(&p).or(item.modified);
            item.of = Some(project.to_path_buf());
            item
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_save_keeps_the_file_it_replaces_newest_first() {
        let d = std::env::temp_dir().join(format!("pp-versions-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.join("home")));
        let project = d.join("Ember.ppstudio");
        std::fs::create_dir_all(&d).unwrap();
        keep(&project, 20).unwrap();
        assert!(
            list(&project).is_empty(),
            "nothing to keep before the first save"
        );
        for i in 0..5u8 {
            std::fs::write(&project, [i; 8]).unwrap();
            keep(&project, 3).unwrap();
        }
        let v = list(&project);
        assert_eq!(v.len(), 3, "only the newest stay");
        assert_eq!(std::fs::read(&v[0].path).unwrap(), [4u8; 8]);
        assert_eq!(std::fs::read(&v[2].path).unwrap(), [2u8; 8]);
        assert!(v[0].modified >= v[1].modified);
        // the current app's layout
        let folder = v[0].path.parent().unwrap();
        assert!(folder.starts_with(crate::paths::state_dir().join("versions")));
        assert_eq!(folder.file_name().unwrap().len(), 16);
        assert_eq!(
            std::fs::read_to_string(folder.join("path.txt")).unwrap(),
            project.to_string_lossy()
        );
        keep(&project, 0).unwrap();
        assert_eq!(list(&project).len(), 3, "0 keeps none (and drops none)");
        let _ = std::fs::remove_dir_all(&d);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }
}
