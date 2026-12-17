//! Recovery copies: while a project has unsaved changes, a copy of it is written every so
//! often (Settings: 20 s unless changed; never, at 0), off the window's thread. A save, or
//! letting the changes go on purpose, deletes it. Every copy left (the app closed before
//! saving, or crashed) is offered on the start page at the next start: one for each project,
//! and one for each window's project never saved.
//!
//! `recovery/<name>-<key>.ppstudio` in the state folder ([`crate::paths`]), with
//! `<name>-<key>.path` beside it naming the project's file (empty: never saved). The key
//! comes from the project's path, or for a project never saved, from this run.

use std::path::{Path, PathBuf};

use super::listing::{self, Listed};

/// The folder they're kept in.
pub fn dir() -> PathBuf {
    crate::paths::state_dir().join("recovery")
}

/// A key for this run of the app (a project never saved is copied under it, so two such
/// projects from two runs both stay).
fn run_key() -> u64 {
    use std::sync::OnceLock;
    static KEY: OnceLock<u64> = OnceLock::new();
    *KEY.get_or_init(|| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        t ^ ((std::process::id() as u64) << 32)
    })
}

/// Where the copy of the project `name` (its file `path`, none if never saved) goes.
pub fn path_for(name: &str, path: Option<&Path>, doc: u32) -> PathBuf {
    let key = match path {
        Some(p) => {
            let h = blake3::hash(p.to_string_lossy().as_bytes()).to_hex();
            h[..16].to_string()
        }
        // (and the document: New twice in one run makes two)
        None => format!("new{:016x}", run_key() ^ doc as u64),
    };
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir().join(format!("{name}-{key}.ppstudio"))
}

/// Notes which project a copy is of (written with the copy, on its thread).
pub fn note(copy: &Path, of: Option<&Path>) {
    let of = of.map(|p| p.to_string_lossy().into_owned());
    let _ = std::fs::write(copy.with_extension("path"), of.unwrap_or_default());
}

/// The project a copy is of (none: never saved).
pub fn of(copy: &Path) -> Option<PathBuf> {
    std::fs::read_to_string(copy.with_extension("path"))
        .ok()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

/// Deletes a copy (and its note).
pub fn discard(copy: &Path) {
    let _ = std::fs::remove_file(copy.with_extension("path"));
    let _ = std::fs::remove_file(copy);
}

/// Deletes copies whose writing never finished (`….saving`: the app stopped mid-write),
/// once they're a few minutes old (another run may be writing one now).
pub fn clear_unfinished() {
    let Ok(rd) = std::fs::read_dir(dir()) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d > std::time::Duration::from_secs(300));
        if p.extension().is_some_and(|x| x == "saving") && old {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Every copy left, newest first, with its details (call it off the window's thread).
pub fn list() -> Vec<Listed> {
    list_in(&dir())
}

/// [`list`] in the folder `dir` (another thread lists them so).
pub fn list_in(dir: &Path) -> Vec<Listed> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Listed> = rd
        .flatten()
        .map(|e| e.path())
        // (not a save of one still being written: `….ppstudio.saving`)
        .filter(|p| {
            p.extension().is_some_and(|x| {
                x.to_str().is_some_and(crate::paths::is_project_ext) || x == "krsketch"
            })
        })
        .map(|p| {
            let of = of(&p);
            let name = of
                .as_deref()
                .map_or_else(|| "Untitled".to_string(), listing::stem);
            let mut item = listing::peek(&p, name);
            item.stale = match (&of, item.modified) {
                (Some(f), Some(t)) => std::fs::metadata(f)
                    .and_then(|m| m.modified())
                    .is_ok_and(|ft| ft > t),
                _ => false,
            };
            item.of = of;
            item
        })
        .collect();
    out.sort_by_key(|i| std::cmp::Reverse(i.modified));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_copy_is_listed_with_the_project_it_is_of() {
        let d = crate::paths::test_root().join("recovery-check");
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.join("home")));
        std::fs::create_dir_all(dir()).unwrap();
        let project = d.join("Ember.ppstudio");
        let a = path_for("Ember", Some(&project), 1);
        let b = path_for("Untitled", None, 2);
        let c = path_for("Untitled", None, 3);
        assert_ne!(b, c, "two new projects in one run keep a copy each");
        assert_eq!(a, path_for("Ember", Some(&project), 9));
        for p in [&a, &b] {
            std::fs::write(p, b"x").unwrap();
        }
        note(&a, Some(&project));
        note(&b, None);
        // (the project saved after its copy: the copy is older)
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&project, b"y").unwrap();
        let l = list();
        assert_eq!(l.len(), 2);
        let ember = l.iter().find(|i| i.of.is_some()).unwrap();
        assert_eq!((ember.name.as_str(), ember.stale), ("Ember", true));
        let new = l.iter().find(|i| i.of.is_none()).unwrap();
        assert_eq!((new.name.as_str(), new.stale), ("Untitled", false));
        discard(&a);
        assert_eq!(list().len(), 1);
        // a copy whose writing stopped half way: gone once it's old
        let part = dir().join("Walk-0123.ppstudio.saving");
        std::fs::write(&part, b"half").unwrap();
        clear_unfinished();
        assert!(part.exists(), "a fresh one may still be being written");
        let f = std::fs::OpenOptions::new()
            .append(true)
            .open(&part)
            .unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(600))
            .unwrap();
        clear_unfinished();
        assert!(!part.exists());
        assert!(!a.with_extension("path").exists());
        let _ = std::fs::remove_dir_all(&d);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }
}
