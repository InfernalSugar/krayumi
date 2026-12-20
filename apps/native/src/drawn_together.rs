//! The projects drawn with friends (Home's "Drawn with friends"): each project worked on in
//! a Live collaboration session, who with and when, kept in the config folder's
//! `drawn-together.json` (newest first, a few dozen at most).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The most kept.
const KEEP: usize = 24;

/// A project drawn with others.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// the others' names
    pub with: Vec<String>,
    /// when, last (seconds since 1970)
    pub at: u64,
}

fn file() -> PathBuf {
    crate::paths::config_dir().join("drawn-together.json")
}

/// The projects drawn with others, newest first.
pub fn load() -> Vec<Entry> {
    std::fs::read(file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `list` with the project at `path` (called `name`) drawn with `with` now: to the top,
/// the names it had kept with the new ones.
pub fn noted(mut list: Vec<Entry>, path: &Path, name: &str, with: &[String]) -> Vec<Entry> {
    let mut e = list
        .iter()
        .position(|e| e.path == path)
        .map(|i| list.remove(i))
        .unwrap_or_default();
    e.path = path.to_path_buf();
    e.name = name.to_string();
    for w in with {
        if !w.trim().is_empty() && !e.with.contains(w) {
            e.with.push(w.clone());
        }
    }
    e.at = now();
    list.insert(0, e);
    list.truncate(KEEP);
    list
}

/// Keeps that the project at `path` was drawn with `with` (saved at once).
pub fn note(path: &Path, name: &str, with: &[String]) {
    let list = noted(load(), path, name, with);
    if let Ok(b) = serde_json::to_vec_pretty(&list) {
        let _ = crate::paths::write_atomic(&file(), &b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_goes_to_the_top_keeping_who_it_was_drawn_with() {
        let a = Path::new("/p/a.krayumi");
        let b = Path::new("/p/b.krayumi");
        let l = noted(Vec::new(), a, "A", &["Ana".into()]);
        let l = noted(l, b, "B", &["Ben".into()]);
        assert_eq!(l[0].path, b);
        let l = noted(l, a, "A", &["Cy".into(), "Ana".into()]);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].path, a, "drawn again: on top");
        assert_eq!(l[0].with, ["Ana", "Cy"], "who with, once each");
        let mut l = l;
        for i in 0..40 {
            l = noted(l, Path::new(&format!("/p/{i}")), "x", &[]);
        }
        assert_eq!(l.len(), KEEP);
    }
}
