//! The content packs this app can use (`crates/packs`, spec in its `FORMAT.md`): the free
//! ones shipped beside the app, and the person's own (downloads) in [`paths::packs_dir`].
//! Read once, when first asked; [`reload`] after a download.

use crate::paths;
use packs::{Kind, Library, Pack, Source};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

/// The free packs shipped with the app: given by `KRAYUMI_PACKS`, beside the app
/// (`packs/`), in the app's lib folder (an AppImage or a .deb), or, while developing, the
/// source tree's `content/packs`.
pub fn bundled_dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KRAYUMI_PACKS").map(PathBuf::from)
        && p.is_dir()
    {
        return Some(p);
    }
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        places.push(dir.join("packs"));
        places.push(dir.join("../lib/krayumi/packs"));
    }
    if cfg!(debug_assertions) || cfg!(test) {
        places.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/packs"));
    }
    places.into_iter().find(|p| p.is_dir())
}

/// Whether this person has the subscription. Until accounts exist, a subscription pack is
/// only ever in someone's packs folder because they got it as a subscriber, so the ones
/// there are theirs.
pub fn subscribed() -> bool {
    true
}

fn read() -> Library {
    let mut dirs = Vec::new();
    if let Some(d) = bundled_dir() {
        dirs.push((d, Source::Bundled));
    }
    dirs.push((paths::packs_dir(), Source::User));
    let lib = packs::load(&dirs);
    for (p, why) in &lib.problems {
        eprintln!("krayumi: pack {} left out: {why}", p.display());
        crate::applog::warn(format!("pack {} left out: {why}", p.display()));
    }
    lib
}

fn cell() -> &'static RwLock<Arc<Library>> {
    static LIB: std::sync::OnceLock<RwLock<Arc<Library>>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| RwLock::new(Arc::new(read())))
}

/// Every pack found (read the first time it's asked for).
pub fn library() -> Arc<Library> {
    cell().read().map(|l| l.clone()).unwrap_or_default()
}

/// Read the folders again (after a pack is downloaded or removed).
pub fn reload() {
    let fresh = Arc::new(read());
    if let Ok(mut l) = cell().write() {
        *l = fresh;
    }
}

/// The packs of a kind this person can use, free first, then by name.
pub fn usable(kind: Kind) -> Vec<Pack> {
    library().usable(kind, subscribed()).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_packs_in_the_source_tree_all_read_and_are_free() {
        let dir = bundled_dir().expect("content/packs");
        let lib = packs::load(&[(dir, Source::Bundled)]);
        assert!(lib.problems.is_empty(), "{:?}", lib.problems);
        assert!(lib.packs.iter().all(|p| p.tier == packs::Tier::Free));
    }

    #[test]
    fn downloads_in_the_packs_folder_are_found() {
        let home = paths::test_root().join("packs-found");
        let _ = std::fs::remove_dir_all(&home);
        paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        let d = paths::packs_dir().join("moods");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("pack.json"),
            r##"{"format":1,"id":"moods","name":"Moods","kind":"palettes","tier":"subscription",
                "items":[{"name":"Dusk","colours":[{"hex":"#203050"}]}]}"##,
        )
        .unwrap();
        assert_eq!(paths::packs_dir(), home.join("packs"));
        let lib = read();
        assert!(lib.get("moods").is_some_and(|p| p.source == Source::User));
        paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }
}
