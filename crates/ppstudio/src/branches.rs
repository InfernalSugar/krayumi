//! Branches: other versions of the project kept in its own file (S15-T06).
//!
//! | Entry | What |
//! |---|---|
//! | `branches/index.json` | the app's list of branches (names, which one is open, what each started from), kept as given |
//! | `branches/<id>/manifest.json` | a branch's manifest, as the file's own |
//! | `branches/<id>/strokes.json` | its stroke log |
//! | `branches/<id>/lines/<drawing>` | its drawings' editable strokes |
//!
//! A branch's tiles, sounds, fonts, reference pictures and models are the file's own
//! (`tiles/<hash>`, …): a tile two branches share is stored once, so a branch costs only
//! what's different in it. The top-level manifest is the branch that's open. Apps that
//! don't know branches open that one and leave the others alone (a save of theirs drops
//! them).

use std::collections::HashMap;
use std::io::{Read, Seek};

use crate::{Error, LINES_MAX, Manifest, Opened, Project, Result};

/// A branch kept in the file (not the open one).
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// `[a-z0-9]{1,16}`
    pub id: String,
    pub manifest: Manifest,
    /// the stroke log, as JSON
    pub strokes: Vec<u8>,
    /// drawing name → its editable strokes
    pub lines: HashMap<String, Vec<u8>>,
}

/// Whether `id` names a branch.
pub fn id_ok(id: &str) -> bool {
    (1..=16).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The index entry, and the most it may hold.
pub const INDEX: &str = "branches/index.json";
const INDEX_MAX: usize = 4 << 20;
const MANIFEST_MAX: usize = 64 << 20;
const STROKES_MAX: usize = 512 << 20;

/// Every tile hash a manifest uses (drawings, their masks, layer masks, smart layers).
pub(crate) fn tiles_of(m: &Manifest) -> impl Iterator<Item = &String> {
    m.drawings
        .values()
        .flat_map(|d| d.tiles.iter().chain(d.mask.iter().flatten()))
        .chain(m.layer_masks.values().flatten())
        .chain(
            m.layers
                .iter()
                .filter_map(|l| l.smart.as_ref())
                .flat_map(|s| &s.tiles),
        )
        .map(|r| &r.hash)
}

/// The asset entries a manifest uses (`audio/…`, `fonts/…`, `references/…`, `models/…`).
pub(crate) fn assets_of(m: &Manifest) -> Vec<String> {
    let mut v: Vec<String> = m
        .timeline
        .scenes
        .iter()
        .flat_map(|s| s.audio.iter().map(|a| format!("audio/{}", a.file)))
        .chain(m.fonts.iter().map(|f| format!("fonts/{}", f.file)))
        .chain(
            m.references
                .iter()
                .map(|r| format!("references/{}", r.file)),
        )
        .chain(m.models.iter().map(|r| format!("models/{}", r.file)))
        .collect();
    v.sort();
    v.dedup();
    v
}

impl Project {
    /// Adds the project in `parked` (a branch kept as a file of its own) as the branch
    /// `id`: its manifest, strokes and line data, and the bytes of every tile and asset it
    /// uses that neither this project nor `from` (the file this one is written from) has.
    pub fn add_branch<R: Read + Seek, F: Read + Seek>(
        &mut self,
        id: &str,
        parked: &mut Opened<R>,
        from: Option<&Opened<F>>,
    ) -> Result<()> {
        if !id_ok(id) {
            return Err(Error::Invalid(format!("branch id {id}")));
        }
        let manifest = parked.manifest.clone();
        let strokes = if parked.has("strokes.json") {
            parked.entry("strokes.json", STROKES_MAX)?
        } else {
            b"[]".to_vec()
        };
        let mut lines = HashMap::new();
        for name in manifest.drawings.keys() {
            let e = format!("lines/{name}");
            if parked.has(&e) {
                lines.insert(name.clone(), parked.entry(&e, LINES_MAX)?);
            }
        }
        let have = |p: &Project, name: &str| from.is_some_and(|f| f.has(name)) || p.has(name);
        let hashes: Vec<String> = tiles_of(&manifest).cloned().collect();
        for h in hashes {
            if !have(self, &format!("tiles/{h}")) {
                let t = parked.tile(&h)?;
                self.tiles.insert(h, t);
            }
        }
        for name in assets_of(&manifest) {
            if have(self, &name) {
                continue;
            }
            let bytes = parked.entry(&name, crate::MODEL_MAX)?;
            let (dir, file) = name.split_once('/').unwrap_or(("", &name));
            let map = match dir {
                "audio" => &mut self.audio,
                "fonts" => &mut self.fonts,
                "references" => &mut self.references,
                _ => &mut self.models,
            };
            map.insert(file.to_string(), bytes);
        }
        self.branches.retain(|b| b.id != id);
        self.branches.push(Branch {
            id: id.to_string(),
            manifest,
            strokes,
            lines,
        });
        Ok(())
    }

    /// Whether this project holds the entry in memory.
    fn has(&self, name: &str) -> bool {
        let (dir, file) = name.split_once('/').unwrap_or(("", name));
        match dir {
            "tiles" => self.tiles.contains_key(file),
            "audio" => self.audio.contains_key(file),
            "fonts" => self.fonts.contains_key(file),
            "references" => self.references.contains_key(file),
            "models" => self.models.contains_key(file),
            _ => false,
        }
    }
}

impl<R: Read + Seek> Opened<R> {
    /// The branches the file keeps (their ids, in name order), and its index, if any.
    pub fn branch_ids(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .entry_names()
            .filter_map(|n| {
                n.strip_prefix("branches/")?
                    .strip_suffix("/manifest.json")
                    .filter(|id| id_ok(id))
                    .map(str::to_string)
            })
            .collect();
        v.sort();
        v
    }

    /// The branch index (the app's own JSON), if the file has one.
    pub fn branch_index(&mut self) -> Option<Vec<u8>> {
        self.has(INDEX)
            .then(|| self.entry(INDEX, INDEX_MAX).ok())
            .flatten()
    }

    /// The branch `id` as a project of its own (its tiles and assets read from this file),
    /// to save as a file and open.
    pub fn branch(&mut self, id: &str) -> Result<Project> {
        if !id_ok(id) {
            return Err(Error::Invalid(format!("branch id {id}")));
        }
        let dir = format!("branches/{id}");
        let bytes = self.entry(&format!("{dir}/manifest.json"), MANIFEST_MAX)?;
        let manifest: Manifest = serde_json::from_slice(&bytes)?;
        let mut p = Project {
            manifest,
            ..Project::new("", "", 1, 1, 1)
        };
        if self.has(&format!("{dir}/strokes.json")) {
            p.strokes = self.entry(&format!("{dir}/strokes.json"), STROKES_MAX)?;
        }
        let names: Vec<String> = p.manifest.drawings.keys().cloned().collect();
        for name in names {
            let e = format!("{dir}/lines/{name}");
            if self.has(&e) {
                p.lines.insert(name, self.entry(&e, LINES_MAX)?);
            }
        }
        let hashes: Vec<String> = tiles_of(&p.manifest).cloned().collect();
        for h in hashes {
            if let std::collections::hash_map::Entry::Vacant(v) = p.tiles.entry(h) {
                let t = self.tile(v.key())?;
                v.insert(t);
            }
        }
        for name in assets_of(&p.manifest) {
            let bytes = self.entry(&name, crate::MODEL_MAX)?;
            let (d, file) = name.split_once('/').unwrap_or(("", &name));
            let map = match d {
                "audio" => &mut p.audio,
                "fonts" => &mut p.fonts,
                "references" => &mut p.references,
                _ => &mut p.models,
            };
            map.insert(file.to_string(), bytes);
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn project(colour: u8) -> Project {
        let (w, h) = (128u32, 64u32);
        let mut p = Project::new("test", "2026-12-06T00:00:00Z", w, h, 24);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = (y * w as usize + x) * 4;
                // (the left tile the same in both; the right one coloured by `colour`; noise
                // in green and blue so tiles don't shrink to nothing)
                let c = if x < 64 { 200 } else { colour };
                let n = ((x * 7919 + y * 104_729) ^ (x * y)) as u32;
                let g = (n.wrapping_mul(2_654_435_761) >> 24) as u8;
                let b = (n.wrapping_mul(40_503) >> 8) as u8;
                px[i..i + 4].copy_from_slice(&[c, g, b, 255]);
            }
        }
        p.put_drawing("D1", &px, None).unwrap();
        p
    }

    fn opened(p: &Project) -> Opened<Cursor<Vec<u8>>> {
        let mut out = Cursor::new(Vec::new());
        p.write(&mut out).unwrap();
        Opened::read(Cursor::new(out.into_inner())).unwrap()
    }

    #[test]
    fn branch_ids_are_checked() {
        assert!(id_ok("b1"));
        assert!(!id_ok(""));
        assert!(!id_ok("B1"));
        assert!(!id_ok("../x"));
        assert!(!id_ok("abcdefghijklmnopq"));
    }

    #[test]
    fn a_branch_shares_the_files_tiles_and_comes_back_whole() {
        let main = project(50);
        let mut other = opened(&project(90));
        let mut with = main.clone();
        with.add_branch::<_, Cursor<Vec<u8>>>("b1", &mut other, None)
            .unwrap();
        with.branch_index = Some(br#"{"current":"main"}"#.to_vec());
        let mut a = Cursor::new(Vec::new());
        main.write(&mut a).unwrap();
        let mut b = Cursor::new(Vec::new());
        with.write(&mut b).unwrap();
        let (a, b) = (a.into_inner(), b.into_inner());
        let _ = a;
        let mut o = Opened::read(Cursor::new(b)).unwrap();
        // three tiles: the shared one stored once, not a whole second drawing
        assert_eq!(
            o.entry_names().filter(|n| n.starts_with("tiles/")).count(),
            3
        );

        assert_eq!(o.branch_ids(), vec!["b1".to_string()]);
        assert_eq!(o.branch_index().unwrap(), br#"{"current":"main"}"#.to_vec());
        let back = o.branch("b1").unwrap();
        let (px, _) = back.drawing("D1").unwrap();
        assert_eq!(px[0], 200);
        let right = (64 * 4) as usize;
        assert_eq!(px[right], 90);
        // the open one is the file's own
        let (top, _) = o.manifest.drawings.get("D1").map(|_| ()).map_or_else(
            || panic!("D1"),
            |_| {
                let p = Project::read(Cursor::new({
                    let mut c = Cursor::new(Vec::new());
                    with.write(&mut c).unwrap();
                    c.into_inner()
                }))
                .unwrap();
                p.drawing("D1").unwrap()
            },
        );
        assert_eq!(top[right], 50);
        assert!(o.branch("b2").is_err());
        assert!(o.branch("../x").is_err());
    }

    #[test]
    fn written_from_an_older_file_the_branches_tiles_are_kept() {
        let main = project(50);
        let mut first = Cursor::new(Vec::new());
        main.write(&mut first).unwrap();
        let mut src = Opened::read(Cursor::new(first.into_inner())).unwrap();
        // the main project again, its tiles left in the old file (as the app saves)
        let mut p = main.clone();
        p.tiles.clear();
        let mut other = opened(&project(90));
        p.add_branch("b1", &mut other, Some(&src)).unwrap();
        // (only the tile the old file hasn't came into memory)
        assert_eq!(p.tiles.len(), 1);
        let mut out = Cursor::new(Vec::new());
        p.write_from(&mut out, Some(&mut src)).unwrap();
        let mut o = Opened::read(Cursor::new(out.into_inner())).unwrap();
        let back = o.branch("b1").unwrap();
        let (px, _) = back.drawing("D1").unwrap();
        assert_eq!(px[64 * 4], 90);
    }
}
