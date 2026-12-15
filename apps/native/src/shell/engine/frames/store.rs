//! Drawings not showing, kept out of the painter and compressed (the painter keeps a
//! drawing at 8 bytes a pixel: a 4K cut's drawings all in it took 600 MB).
//!
//! Two kinds:
//! - as the project file has it: its tiles' compressed bytes, straight from the file (a
//!   drawing not changed since it was opened costs what it costs on disk, and comes back
//!   exactly as it was read);
//! - the painter's own pixels (premultiplied 15-bit), deflated: a drawing changed here,
//!   kept without rounding (going through RGBA8 would round faint colour a little each
//!   time).
//!
//! The painter holds the drawings showing, the onion skin's, and those its undo history
//! changes ([`super::trim`]); the rest come back when wanted ([`super::load_drawings`]).

use std::collections::HashMap;
use std::sync::Arc;

use brush::DecodedTile;
use rayon::prelude::*;

const RGBA_TILE: usize = 64 * 64 * 4;
/// A 16-bit project's tile (RGBA16, little-endian).
pub const RGBA16_TILE: usize = 64 * 64 * 8;

/// A tile's column and row.
pub type Key = (i32, i32);

/// A tile as the project file stores it.
#[derive(Debug)]
pub struct FileTile {
    /// raw deflate (else stored)
    pub deflated: bool,
    /// (shared: the session's own copy of a tile from the wire is this one)
    pub bytes: Arc<[u8]>,
}

/// A drawing kept out of the painter.
#[derive(Debug)]
pub enum Kept {
    /// as the project file has it: each tile's column, row and hash (in [`Store::file`])
    File(Vec<(i32, i32, String)>),
    /// the painter's own pixels, each tile deflated
    Raw(Vec<(Key, Box<[u8]>)>),
    /// as they came from others (drawing together): straight RGBA8, each tile raw deflate
    /// (or stored), as the wire carries them
    Wire(Vec<(Key, Arc<FileTile>)>),
    /// as [`Kept::Raw`], put on disk past Settings' memory for frames
    Disk(DiskTiles),
}

/// Drawings left on disk by a run that's gone (a crash): their files go. Only files
/// this app names (`<pid>-<drawing>-<n>.tiles`) whose process isn't running.
pub fn clear_left_behind(dir: &std::path::Path) {
    let Ok(list) = std::fs::read_dir(dir) else {
        return;
    };
    for f in list.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some(pid) = name
            .strip_suffix(".tiles")
            .and_then(|n| n.split('-').next())
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let alive =
            pid == std::process::id() || std::path::Path::new(&format!("/proc/{pid}")).exists();
        if !alive {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// A drawing's deflated tiles in a file of their own (one after another; where each is
/// kept here), the file gone with it.
#[derive(Debug)]
pub struct DiskTiles {
    path: std::path::PathBuf,
    tiles: Vec<(Key, u64, u32)>,
}

impl DiskTiles {
    /// Writes `tiles` to a new file in `dir`.
    fn write(
        dir: &std::path::Path,
        d: u32,
        tiles: &[(Key, Box<[u8]>)],
    ) -> std::io::Result<DiskTiles> {
        use std::io::Write;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        std::fs::create_dir_all(dir)?;
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = dir.join(format!("{}-{d}-{n}.tiles", std::process::id()));
        let written = (|| {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
            let mut at = 0u64;
            let mut index = Vec::with_capacity(tiles.len());
            for (k, b) in tiles {
                f.write_all(b)?;
                index.push((*k, at, b.len() as u32));
                at += b.len() as u64;
            }
            f.into_inner().map_err(|e| e.into_error())?.sync_data()?;
            Ok(index)
        })();
        match written {
            Ok(index) => Ok(DiskTiles { path, tiles: index }),
            Err(e) => {
                // (a disk that filled part way: what was written goes, not left behind)
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }

    /// Every tile back, as [`Kept::Raw`] has them (None: the file's gone or short).
    pub fn read_all(&self) -> Option<Vec<(Key, Box<[u8]>)>> {
        let all = std::fs::read(&self.path).ok()?;
        self.tiles
            .iter()
            .map(|&(k, at, len)| {
                let (a, b) = (at as usize, at as usize + len as usize);
                Some((k, all.get(a..b)?.to_vec().into_boxed_slice()))
            })
            .collect()
    }

    /// Tile `i`'s deflated bytes.
    pub fn read(&self, i: usize) -> Option<Vec<u8>> {
        use std::io::{Read, Seek};
        let &(_, at, len) = self.tiles.get(i)?;
        let mut f = std::fs::File::open(&self.path).ok()?;
        f.seek(std::io::SeekFrom::Start(at)).ok()?;
        let mut b = vec![0; len as usize];
        f.read_exact(&mut b).ok()?;
        Some(b)
    }

    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.tiles.iter().map(|t| t.0)
    }
}

impl Drop for DiskTiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Debug, Default)]
pub struct Store {
    /// drawings kept here: not in the painter, or in it unchanged since they came back
    pub drawings: HashMap<u32, Arc<Kept>>,
    /// tiles of drawings in the painter as they came from others (drawing together):
    /// straight RGBA8, compressed, exactly as sent; saving and passing them on uses these
    /// (the painter's own pixels would round them), until a tile is changed here
    pub exact: HashMap<u32, HashMap<Key, Arc<FileTile>>>,
    /// the project file's tiles, compressed, by hash
    pub file: HashMap<String, Arc<FileTile>>,
    /// where each drawing read from the file had its tiles (kept through changes: a save
    /// keeps the file's own bytes for a tile that didn't change)
    pub origin: HashMap<u32, Vec<(i32, i32, String)>>,
    /// when a drawing last couldn't go to disk (a full disk, a folder that can't be made):
    /// not tried again for a while (each try writes megabytes on the window's thread)
    pub spill_failed: Option<std::time::Instant>,
}

/// How long after a drawing couldn't go to disk none is tried again.
const SPILL_RETRY: std::time::Duration = std::time::Duration::from_secs(30);

/// The threads drawings wanted now are decoded and packed on (a jump to a frame waits
/// for them): their own, not the shared pool the window composites with.
// (a thread the system can't start: out of resources, nothing to carry on with)
#[allow(clippy::expect_used)]
pub fn pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get());
        rayon::ThreadPoolBuilder::new()
            .num_threads((n / 2).clamp(2, 8))
            .thread_name(|i| format!("pp-drawings-{i}"))
            .build()
            .expect("the drawings' threads")
    })
}

/// The threads drawings are decoded ahead on: two, at a lower priority (the window's
/// drawing and the decoding wanted now go first).
// (a thread the system can't start: out of resources, nothing to carry on with)
#[allow(clippy::expect_used)]
pub fn ahead_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .thread_name(|i| format!("pp-ahead-{i}"))
            .start_handler(|_| {
                crate::priority::lower_this_thread(10);
            })
            .build()
            .expect("the drawings' threads ahead")
    })
}

fn inflate(b: &[u8], limit: usize) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(b, limit).ok()
}

/// A tile kept as the file (or the wire) has it: RGBA8 (16 384 bytes) or a 16-bit
/// project's RGBA16 (32 768).
pub fn file_px(t: &FileTile) -> Option<Vec<u8>> {
    let px = if t.deflated {
        inflate(&t.bytes, RGBA16_TILE)?
    } else {
        t.bytes.to_vec()
    };
    (px.len() == RGBA_TILE || px.len() == RGBA16_TILE).then_some(px)
}

/// A tile kept as the file (or the wire) has it, as RGBA8 (16 384 bytes; a 16-bit one
/// rounded).
pub fn file_rgba(t: &FileTile) -> Option<Vec<u8>> {
    let px = file_px(t)?;
    Some(if px.len() == RGBA16_TILE {
        ppstudio::rgba16_to_8(&px)
    } else {
        px
    })
}

/// A tile as the file has it, ready for the painter at its full depth (None if empty).
pub fn file_tile(t: &FileTile) -> Option<DecodedTile> {
    decode_px(&file_px(t)?)
}

/// RGBA8 or RGBA16 tile bytes ready for the painter (None if empty or the wrong size).
pub fn decode_px(px: &[u8]) -> Option<DecodedTile> {
    if px.len() == RGBA16_TILE {
        brush::decode_tile16(px)
    } else {
        brush::decode_tile(px)
    }
}

/// A drawing to decode, with what it needs (for another thread).
pub struct Job {
    pub d: u32,
    kept: Arc<Kept>,
    file: HashMap<String, Arc<FileTile>>,
}

impl Job {
    /// What it decodes (to tell later whether the store still has that).
    pub fn kept(&self) -> &Arc<Kept> {
        &self.kept
    }

    /// Its tiles, ready for the painter (decoded on every core).
    pub fn decode(&self) -> Vec<((i32, i32), DecodedTile)> {
        match &*self.kept {
            Kept::File(refs) => refs
                .par_iter()
                .filter_map(|(x, y, h)| Some(((*x, *y), file_tile(self.file.get(h)?)?)))
                .collect(),
            Kept::Raw(tiles) => tiles
                .par_iter()
                .filter_map(|(k, b)| {
                    let raw = inflate(b, DecodedTile::BYTES)?;
                    Some((*k, DecodedTile::from_bytes(&raw)?))
                })
                .collect(),
            Kept::Wire(tiles) => tiles
                .par_iter()
                .filter_map(|(k, t)| Some((*k, file_tile(t)?)))
                .collect(),
            Kept::Disk(dt) => dt
                .read_all()
                .unwrap_or_else(|| {
                    eprintln!(
                        "krayumi: drawing {} couldn't be read back from disk",
                        self.d
                    );
                    Vec::new()
                })
                .par_iter()
                .filter_map(|(k, b)| {
                    let raw = inflate(b, DecodedTile::BYTES)?;
                    Some((*k, DecodedTile::from_bytes(&raw)?))
                })
                .collect(),
        }
    }

    /// Its tiles as straight RGBA8, compressed, when it's kept that way (as the file or the
    /// wire has them): they go to others as they are, nothing decoded or compressed again.
    pub fn rgba_tiles(&self) -> Option<Vec<(Key, Arc<FileTile>)>> {
        match &*self.kept {
            Kept::File(refs) => Some(
                refs.iter()
                    .filter_map(|(x, y, h)| Some(((*x, *y), self.file.get(h)?.clone())))
                    .collect(),
            ),
            Kept::Wire(tiles) => Some(tiles.clone()),
            Kept::Raw(_) | Kept::Disk(_) => None,
        }
    }
}

impl Store {
    /// A file tile's RGBA (16 384 bytes).
    pub fn file_rgba(&self, hash: &str) -> Option<Vec<u8>> {
        file_rgba(self.file.get(hash)?)
    }

    /// A file tile's bytes as the file has them (RGBA8 or RGBA16).
    pub fn file_px(&self, hash: &str) -> Option<Vec<u8>> {
        file_px(self.file.get(hash)?)
    }

    /// A kept drawing's tiles, ready for the painter (decoded on every core).
    pub fn decode(&self, d: u32) -> Option<Vec<((i32, i32), DecodedTile)>> {
        Some(self.job(d)?.decode())
    }

    /// What decoding a drawing needs, to do it on another thread.
    pub fn job(&self, d: u32) -> Option<Job> {
        let kept = self.drawings.get(&d)?.clone();
        let file = match &*kept {
            Kept::File(refs) => refs
                .iter()
                .filter_map(|(_, _, h)| Some((h.clone(), self.file.get(h)?.clone())))
                .collect(),
            Kept::Raw(_) | Kept::Wire(_) | Kept::Disk(_) => HashMap::new(),
        };
        Some(Job { d, kept, file })
    }

    /// The painter's tiles of a drawing, packed to keep.
    pub fn pack(tiles: Vec<((i32, i32), DecodedTile)>) -> Kept {
        Kept::Raw(
            tiles
                .into_par_iter()
                .map(|(k, t)| {
                    let b = miniz_oxide::deflate::compress_to_vec(&t.to_bytes(), 1);
                    (k, b.into_boxed_slice())
                })
                .collect(),
        )
    }

    /// How many tiles a kept drawing has (0: not kept here).
    pub fn tiles_of(&self, d: u32) -> usize {
        match self.drawings.get(&d).map(|k| &**k) {
            Some(Kept::File(r)) => r.len(),
            Some(Kept::Raw(t)) => t.len(),
            Some(Kept::Wire(t)) => t.len(),
            Some(Kept::Disk(t)) => t.tiles.len(),
            None => 0,
        }
    }

    /// Bytes held (compressed tiles), for checks.
    pub fn bytes(&self) -> usize {
        let raw: usize = self
            .drawings
            .values()
            .map(|k| match &**k {
                Kept::Raw(t) => t.iter().map(|(_, b)| b.len()).sum(),
                Kept::File(r) => r.len() * 48,
                Kept::Wire(t) => t.iter().map(|(_, b)| b.bytes.len()).sum(),
                Kept::Disk(_) => 0,
            })
            .sum();
        raw + self.file.values().map(|t| t.bytes.len()).sum::<usize>()
    }

    /// Bytes of the painter's own pixels kept here (what goes to disk past the limit).
    fn raw_bytes(&self) -> usize {
        self.drawings
            .values()
            .map(|k| match &**k {
                Kept::Raw(t) => t.iter().map(|(_, b)| b.len()).sum(),
                _ => 0,
            })
            .sum()
    }

    /// Past `limit` bytes of the painter's own pixels kept here, drawings go to files in
    /// `dir` (the current app's memory for frames: past it, frames go to its folder), the
    /// biggest first, those `keep` names (wanted soon) last. How many went.
    pub fn spill(&mut self, limit: usize, dir: &std::path::Path, keep: &[u32]) -> usize {
        let mut over = self.raw_bytes().saturating_sub(limit);
        if over == 0 || self.spill_failed.is_some_and(|t| t.elapsed() < SPILL_RETRY) {
            return 0;
        }
        let mut raw: Vec<(bool, usize, u32)> = self
            .drawings
            .iter()
            .filter_map(|(d, k)| match &**k {
                Kept::Raw(t) => Some((
                    keep.contains(d),
                    t.iter().map(|(_, b)| b.len()).sum::<usize>(),
                    *d,
                )),
                _ => None,
            })
            .collect();
        // (not wanted first, then the biggest)
        raw.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        let mut n = 0;
        for (_, size, d) in raw {
            if over == 0 {
                break;
            }
            let Some(k) = self.drawings.get(&d) else {
                continue;
            };
            let Kept::Raw(t) = &**k else { continue };
            match DiskTiles::write(dir, d, t) {
                Ok(dt) => {
                    self.drawings.insert(d, Arc::new(Kept::Disk(dt)));
                    over = over.saturating_sub(size);
                    n += 1;
                }
                // (no room on disk: it stays in memory)
                Err(e) => {
                    eprintln!(
                        "krayumi: drawings past the memory for frames stay in memory ({}: {e})",
                        dir.display()
                    );
                    self.spill_failed = Some(std::time::Instant::now());
                    break;
                }
            }
        }
        n
    }
}

#[cfg(test)]
mod spill_tests {
    use super::*;

    fn raw(n: usize, fill: u8) -> Kept {
        Kept::Raw(
            (0..n)
                .map(|i| {
                    let b =
                        miniz_oxide::deflate::compress_to_vec(&vec![fill; DecodedTile::BYTES], 1);
                    ((i as i32, 0), b.into_boxed_slice())
                })
                .collect(),
        )
    }

    #[test]
    fn a_folder_that_cant_be_written_keeps_them_in_memory() {
        let root = crate::paths::test_root().join(format!("spill-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // (a file where the folder should be: it can't be made)
        let not_dir = root.join("a-file");
        std::fs::write(&not_dir, b"x").unwrap();
        let mut st = Store::default();
        st.drawings.insert(1, Arc::new(raw(3, 7)));
        let before = st.decode(1).unwrap();
        assert_eq!(st.spill(0, &not_dir.join("frames"), &[]), 0);
        assert!(matches!(*st.drawings[&1], Kept::Raw(_)), "kept in memory");
        assert!(st.spill_failed.is_some());
        // (not tried again at once, even where it could go now)
        let good = root.join("frames");
        assert_eq!(st.spill(0, &good, &[]), 0, "waits before trying again");
        assert!(!good.exists());
        st.spill_failed = None;
        assert_eq!(st.spill(0, &good, &[]), 1, "tried again later");
        let got = st.decode(1).unwrap();
        assert_eq!(got.len(), before.len());
        for (a, b) in got.iter().zip(&before) {
            assert_eq!(a.1.to_bytes(), b.1.to_bytes());
        }
        drop(st);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn past_the_limit_drawings_go_to_disk_and_come_back() {
        let dir = crate::paths::test_root().join(format!("spill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = Store::default();
        for d in 1..=4 {
            st.drawings.insert(d, Arc::new(raw(3, d as u8)));
        }
        let before: Vec<_> = (1..=4).map(|d| st.decode(d).unwrap()).collect();
        let all = st.raw_bytes();
        // room for about two: the others (not drawing 4, wanted) go
        let went = st.spill(all / 2, &dir, &[4]);
        assert!(went >= 1, "some went");
        assert!(st.raw_bytes() <= all / 2, "under the limit");
        assert!(
            matches!(*st.drawings[&4], Kept::Raw(_)),
            "the wanted one stays"
        );
        let files = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(files, went, "a file each");
        // they come back as they were, a tile at a time too
        for d in 1..=4u32 {
            let got = st.decode(d).unwrap();
            assert_eq!(got.len(), before[d as usize - 1].len());
            for (a, b) in got.iter().zip(&before[d as usize - 1]) {
                assert_eq!(a.0, b.0);
                assert_eq!(a.1.to_bytes(), b.1.to_bytes(), "drawing {d}");
            }
            assert_eq!(st.tiles_of(d), 3);
        }
        if let Some((_, k)) = st
            .drawings
            .iter()
            .find(|(_, k)| matches!(***k, Kept::Disk(_)))
        {
            let Kept::Disk(dt) = &**k else { unreachable!() };
            assert!(dt.read(1).is_some());
            assert!(dt.read(9).is_none());
        }
        // let go: their files go
        st.drawings.clear();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "files gone");
        // a dead run's files are cleared, this run's kept
        std::fs::write(dir.join("999999999-1-0.tiles"), b"x").unwrap();
        std::fs::write(dir.join(format!("{}-1-0.tiles", std::process::id())), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        clear_left_behind(&dir);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(!left.iter().any(|n| n.starts_with("999999999")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
