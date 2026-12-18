//! The pictures in lessons (public-domain anatomy plates, photographs): downloaded once on a
//! thread of their own and kept in the cache folder, so a lesson read once shows them offline
//! too. Each is shown with its credit (the lesson's `credit`), never without.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// A picture as it's drawn: width, height, straight RGBA.
pub type Pic = Arc<(u32, u32, Vec<u8>)>;

#[derive(Clone)]
enum Slot {
    Loading,
    Ready(Pic),
    Failed,
}

/// The widest a lesson picture is kept (they're shown in a column).
const MAX_W: u32 = 900;

fn slots() -> &'static Mutex<HashMap<String, Slot>> {
    static S: OnceLock<Mutex<HashMap<String, Slot>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn cache_file(src: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    src.hash(&mut h);
    crate::paths::cache_dir()
        .join("lesson-photos")
        .join(format!("{:016x}", h.finish()))
}

fn decode(bytes: &[u8]) -> Option<Pic> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > MAX_W {
        img.resize(MAX_W, u32::MAX, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(Arc::new((rgba.width(), rgba.height(), rgba.into_raw())))
}

fn load(src: &str) -> Option<Pic> {
    let file = cache_file(src);
    if let Ok(b) = std::fs::read(&file)
        && let Some(p) = decode(&b)
    {
        return Some(p);
    }
    if cfg!(test) || !src.starts_with("https://") {
        return None;
    }
    let mut r = crate::community::agent(30)
        .get(src)
        .header(
            "user-agent",
            concat!(
                "Krayumi/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/InfernalSugar/krayumi)"
            ),
        )
        .call()
        .ok()?;
    if r.status().as_u16() != 200 {
        return None;
    }
    let bytes = r
        .body_mut()
        .with_config()
        .limit(12 << 20)
        .read_to_vec()
        .ok()?;
    let pic = decode(&bytes)?;
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&file, &bytes);
    Some(pic)
}

/// Where a picture is.
pub enum Shown {
    Ready(Pic),
    Loading,
    /// it couldn't be had (offline, gone)
    Unavailable,
}

/// The picture at `src` (asked for the first time it's wanted).
pub fn get(src: &str) -> Shown {
    let mut m = slots().lock().unwrap_or_else(|e| e.into_inner());
    match m.get(src).cloned() {
        Some(Slot::Ready(p)) => Shown::Ready(p),
        Some(Slot::Loading) => Shown::Loading,
        Some(Slot::Failed) => Shown::Unavailable,
        None => {
            m.insert(src.to_string(), Slot::Loading);
            let s = src.to_string();
            std::thread::spawn(move || {
                let slot = load(&s).map_or(Slot::Failed, Slot::Ready);
                slots()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(s, slot);
            });
            Shown::Loading
        }
    }
}

/// Whether any picture is still on its way (the window draws again soon, so it shows).
pub fn loading() -> bool {
    slots()
        .lock()
        .map(|m| m.values().any(|s| matches!(s, Slot::Loading)))
        .unwrap_or(false)
}
