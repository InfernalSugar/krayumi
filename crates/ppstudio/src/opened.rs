//! Opening a project without reading all of it, and saving it again without writing all
//! of it: for an app that holds the pixels itself (the native app's painter).
//!
//! [`Opened`] reads the manifest and checks it against the names of the file's entries,
//! leaving the entries (tiles, sounds, fonts, reference pictures, line data, the timelapse,
//! the stroke log, the thumbnail) in the file until they're asked for.
//! [`Project::write_from`] writes a project whose tiles and other entries needn't all be in
//! memory: whatever isn't is copied from the file it was opened from, as stored (no
//! decompressing and compressing again). Tiles are named by their content, so a tile kept
//! in the old file is the same tile in the new one.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, Write};

use super::{
    Error, Manifest, PALETTE_COLOURS_MAX, PALETTE_NAME_MAX, PALETTES_MAX, Project, RGBA_TILE,
    RGBA16_TILE, Result, STAGES, TIMELAPSE_MAX, VERSION, audio_name_ok, is_hex_colour,
    lines_name_ok,
};

/// The name a tile is stored under: its bytes' hash (as [`Project::put_drawing`] names
/// them).
pub fn tile_hash(bytes: &[u8]) -> String {
    super::hash(bytes)
}

/// A project file open to read from: the manifest (checked, as [`Project::read`] checks
/// it), and its entries, read when wanted.
pub struct Opened<R> {
    pub manifest: Manifest,
    zip: zip::ZipArchive<R>,
    /// entry name → its index in the archive
    names: std::sync::Arc<HashMap<String, usize>>,
    /// the timelapse pictures in order (the manifest's times): their entries
    timelapse: Vec<usize>,
}

/// A cheap reader of an [`Opened`] file's tiles, for reading them on many threads (each its
/// own [`Opened::tiles`], when `R` is cheap to clone: a `Cursor` over bytes in memory).
#[derive(Clone)]
pub struct Tiles<R> {
    zip: zip::ZipArchive<R>,
    names: std::sync::Arc<HashMap<String, usize>>,
}

impl<R: Read + Seek> Tiles<R> {
    /// A tile as the file stores it: whether it's deflated (raw deflate, no header), and
    /// its bytes, not decompressed (for keeping many tiles in little memory).
    pub fn tile_stored(&mut self, hash: &str) -> Result<(bool, Vec<u8>)> {
        let i = *self
            .names
            .get(&format!("tiles/{hash}"))
            .ok_or_else(|| Error::Invalid(format!("missing tile {hash}")))?;
        let f = self.zip.by_index_raw(i)?;
        let deflated = match f.compression() {
            zip::CompressionMethod::Stored => false,
            zip::CompressionMethod::Deflated => true,
            m => {
                return Err(Error::Invalid(format!(
                    "tile {hash} is compressed with {m:?}"
                )));
            }
        };
        let mut v = Vec::new();
        f.take(RGBA16_TILE as u64 + 1024).read_to_end(&mut v)?;
        Ok((deflated, v))
    }

    /// A tile's bytes: RGBA8 (16 384), RGBA16 (32 768) or a mask's grey (4 096).
    pub fn tile(&mut self, hash: &str) -> Result<Vec<u8>> {
        let i = *self
            .names
            .get(&format!("tiles/{hash}"))
            .ok_or_else(|| Error::Invalid(format!("missing tile {hash}")))?;
        let f = self.zip.by_index(i)?;
        let mut v = Vec::with_capacity(RGBA_TILE);
        f.take(RGBA16_TILE as u64 + 1).read_to_end(&mut v)?;
        if !super::tile_size_ok(v.len()) {
            return Err(Error::Invalid(format!("tile {hash} has the wrong size")));
        }
        Ok(v)
    }
}

impl<R: Clone> Clone for Opened<R> {
    fn clone(&self) -> Self {
        Opened {
            manifest: self.manifest.clone(),
            zip: self.zip.clone(),
            names: self.names.clone(),
            timelapse: self.timelapse.clone(),
        }
    }
}

impl<R: Read + Seek> Opened<R> {
    /// The manifest, checked against the entries there are (by name; a tile's size is
    /// checked when it's read).
    pub fn read(r: R) -> Result<Self> {
        let mut zip = zip::ZipArchive::new(r)?;
        let mut manifest: Manifest = {
            let f = zip
                .by_name("manifest.json")
                .map_err(|_| Error::Invalid("not a Krayumi project (no manifest.json)".into()))?;
            // (read whole first: serde reading a zip entry a byte at a time is slow)
            let mut json = Vec::new();
            f.take(64 << 20).read_to_end(&mut json)?;
            serde_json::from_slice(&json)?
        };
        if manifest.format == super::FORMAT && manifest.version > VERSION {
            return Err(Error::TooNew(manifest.version));
        }
        let mut names = HashMap::new();
        for i in 0..zip.len() {
            if let Some(Ok(n)) = zip.name_for_index(i) {
                names.insert(n.to_string(), i);
            }
        }
        // a stand-in project with every entry there is (empty), to check as `read` does
        let mut shell = Project::new("", "", 1, 1, 1);
        let mut pictures: BTreeMap<usize, usize> = BTreeMap::new();
        for (name, &i) in &names {
            if let Some(n) = name
                .strip_prefix("timelapse/")
                .and_then(|n| n.strip_suffix(".jpg"))
                .and_then(|n| n.parse::<usize>().ok())
            {
                if n < TIMELAPSE_MAX {
                    pictures.insert(n, i);
                }
            } else if let Some(h) = name.strip_prefix("audio/") {
                if !audio_name_ok(h) {
                    return Err(Error::Invalid(format!("sound file {h}")));
                }
                shell.audio.insert(h.into(), Vec::new());
            } else if let Some(h) = name.strip_prefix("fonts/") {
                if !audio_name_ok(h) {
                    return Err(Error::Invalid(format!("font file {h}")));
                }
                shell.fonts.insert(h.into(), Vec::new());
            } else if let Some(h) = name.strip_prefix("references/") {
                if !audio_name_ok(h) {
                    return Err(Error::Invalid(format!("reference picture {h}")));
                }
                shell.references.insert(h.into(), Vec::new());
            } else if let Some(h) = name.strip_prefix("models/") {
                if !audio_name_ok(h) {
                    return Err(Error::Invalid(format!("3D model {h}")));
                }
                shell.models.insert(h.into(), Vec::new());
            } else if let Some(h) = name.strip_prefix("lines/") {
                if !lines_name_ok(h) {
                    return Err(Error::Invalid(format!("line data {h}")));
                }
                shell.lines.insert(h.into(), Vec::new());
            } else if let Some(h) = name.strip_prefix("tiles/") {
                shell.tiles.insert(h.into(), Vec::new());
            }
        }
        // (as `read` does: pictures that don't line up with their times are dropped,
        // and stages and palettes it doesn't know)
        let mut timelapse = Vec::new();
        let mut times = Vec::new();
        for (i, t) in manifest.timelapse.iter().enumerate().take(TIMELAPSE_MAX) {
            match pictures.get(&i) {
                Some(&at) => {
                    timelapse.push(at);
                    times.push(*t);
                }
                None => break,
            }
        }
        manifest.timelapse = times;
        let layer_ids: Vec<u32> = manifest.layers.iter().map(|l| l.id).collect();
        manifest.timeline.layer_stages.retain(|layer, stage| {
            layer.parse::<u32>().is_ok_and(|id| layer_ids.contains(&id))
                && STAGES.contains(&stage.as_str())
        });
        manifest.timeline.layer_tones.retain(|layer, hex| {
            layer.parse::<u32>().is_ok_and(|id| layer_ids.contains(&id))
                && crate::is_hex_colour(hex)
        });
        let pals = &mut manifest.timeline.palettes;
        pals.truncate(PALETTES_MAX);
        for p in pals.iter_mut() {
            p.name = p.name.chars().take(PALETTE_NAME_MAX).collect();
            p.colours.retain(|c| is_hex_colour(&c.hex));
            p.colours.truncate(PALETTE_COLOURS_MAX);
            for c in &mut p.colours {
                c.name = c.name.chars().take(PALETTE_NAME_MAX).collect();
            }
        }
        shell.timelapse = vec![Vec::new(); timelapse.len()];
        shell.manifest = manifest;
        shell.validate()?;
        Ok(Opened {
            manifest: shell.manifest,
            zip,
            names: std::sync::Arc::new(names),
            timelapse,
        })
    }

    /// The same file through another reader (the file itself, after reading it from bytes
    /// in memory): the manifest and its checks not done again. (It must be the same file.)
    pub fn with_reader<R2: Read + Seek>(&self, r: R2) -> Result<Opened<R2>> {
        let zip = zip::ZipArchive::new(r)?;
        if zip.len() != self.zip.len() {
            return Err(Error::Invalid("the file changed".into()));
        }
        Ok(Opened {
            manifest: self.manifest.clone(),
            zip,
            names: self.names.clone(),
            timelapse: self.timelapse.clone(),
        })
    }

    /// A reader of the tiles alone (cheap to clone when `R` is).
    pub fn tiles(&self) -> Tiles<R>
    where
        R: Clone,
    {
        Tiles {
            zip: self.zip.clone(),
            names: self.names.clone(),
        }
    }

    /// Every entry's name.
    pub(crate) fn entry_names(&self) -> impl Iterator<Item = &String> {
        self.names.keys()
    }

    /// Whether the file has this entry ("tiles/<hash>", "audio/<file>"…).
    pub fn has(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    /// Whether the file has this tile.
    pub fn has_tile(&self, hash: &str) -> bool {
        self.names.contains_key(&format!("tiles/{hash}"))
    }

    /// An entry's bytes (at most `limit`; more is an error).
    pub fn entry(&mut self, name: &str, limit: usize) -> Result<Vec<u8>> {
        let i = *self
            .names
            .get(name)
            .ok_or_else(|| Error::Invalid(format!("no {name}")))?;
        let f = self.zip.by_index(i)?;
        let mut v = Vec::new();
        f.take(limit as u64 + 1).read_to_end(&mut v)?;
        if v.len() > limit {
            return Err(Error::Invalid(format!("{name} is too big")));
        }
        Ok(v)
    }

    /// How many timelapse pictures the file has.
    pub fn timelapse_len(&self) -> usize {
        self.timelapse.len()
    }

    /// The `i`th timelapse picture (a JPEG), in order.
    pub fn timelapse_picture(&mut self, i: usize) -> Result<Vec<u8>> {
        let at = *self
            .timelapse
            .get(i)
            .ok_or_else(|| Error::Invalid("the timelapse".into()))?;
        let f = self.zip.by_index(at)?;
        let mut v = Vec::new();
        f.take(crate::TIMELAPSE_FRAME_MAX as u64 + 1)
            .read_to_end(&mut v)?;
        if v.len() > crate::TIMELAPSE_FRAME_MAX {
            return Err(Error::Invalid("a timelapse picture is too big".into()));
        }
        Ok(v)
    }

    /// A tile's bytes: RGBA8 (16 384), RGBA16 (32 768) or a mask's grey (4 096).
    pub fn tile(&mut self, hash: &str) -> Result<Vec<u8>> {
        let v = self.entry(&format!("tiles/{hash}"), RGBA16_TILE)?;
        if !super::tile_size_ok(v.len()) {
            return Err(Error::Invalid(format!("tile {hash} has the wrong size")));
        }
        Ok(v)
    }

    /// Copy an entry as stored into a zip being written.
    fn copy<W: Write + Seek>(&mut self, name: &str, z: &mut zip::ZipWriter<W>) -> Result<()> {
        let i = *self
            .names
            .get(name)
            .ok_or_else(|| Error::Invalid(format!("missing {name}")))?;
        z.raw_copy_file(self.zip.by_index_raw(i)?)?;
        Ok(())
    }
}

impl Project {
    /// Write the project as [`Project::write`] does, taking what isn't in memory from
    /// `from` (the file it was opened from, or last saved to), copied as stored: tiles not
    /// in [`Project::tiles`], sounds, fonts, reference pictures and line data not in their
    /// maps, timelapse pictures past [`Project::timelapse`]'s (or empty there), the stroke log when
    /// [`Project::strokes`] is empty, the thumbnail when there's none.
    pub fn write_from<W: Write + Seek, R: Read + Seek>(
        &self,
        w: W,
        mut from: Option<&mut Opened<R>>,
    ) -> Result<()> {
        use zip::write::SimpleFileOptions;
        let mut z = zip::ZipWriter::new(w);
        let deflate =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        // put an entry from memory, else copy it from `from`
        macro_rules! put {
            ($name:expr, $bytes:expr, $opts:expr) => {{
                let name: String = $name;
                match $bytes {
                    Some(b) => {
                        z.start_file(name, $opts)?;
                        z.write_all(b)?;
                    }
                    None => match from.as_deref_mut() {
                        Some(f) => f.copy(&name, &mut z)?,
                        None => return Err(Error::Invalid(format!("missing {name}"))),
                    },
                }
            }};
        }
        z.start_file("manifest.json", deflate)?;
        z.write_all(&serde_json::to_vec_pretty(&self.manifest.for_file())?)?;
        match from.as_deref_mut() {
            Some(f) if self.strokes.is_empty() && f.has("strokes.json") => {
                f.copy("strokes.json", &mut z)?
            }
            _ => {
                z.start_file("strokes.json", deflate)?;
                z.write_all(if self.strokes.is_empty() {
                    b"[]"
                } else {
                    &self.strokes
                })?;
            }
        }
        match (&self.thumbnail, from.as_deref_mut()) {
            (Some(t), _) => {
                z.start_file("thumbnail.png", stored)?;
                z.write_all(t)?;
            }
            (None, Some(f)) if f.has("thumbnail.png") => f.copy("thumbnail.png", &mut z)?,
            _ => {}
        }
        let mut used: Vec<&String> = crate::branches::tiles_of(&self.manifest)
            .chain(
                self.branches
                    .iter()
                    .flat_map(|b| crate::branches::tiles_of(&b.manifest)),
            )
            .collect();
        used.sort();
        used.dedup();
        for h in used {
            put!(format!("tiles/{h}"), self.tiles.get(h), deflate);
        }
        let mut sounds: Vec<&String> = self
            .manifest
            .timeline
            .scenes
            .iter()
            .flat_map(|s| s.audio.iter().map(|a| &a.file))
            .collect();
        sounds.sort();
        sounds.dedup();
        for name in sounds {
            put!(format!("audio/{name}"), self.audio.get(name), stored);
        }
        let mut fonts: Vec<&String> = self.manifest.fonts.iter().map(|f| &f.file).collect();
        fonts.sort();
        fonts.dedup();
        for name in fonts {
            put!(format!("fonts/{name}"), self.fonts.get(name), stored);
        }
        let mut refs: Vec<&String> = self.manifest.references.iter().map(|r| &r.file).collect();
        refs.sort();
        refs.dedup();
        for name in refs {
            put!(
                format!("references/{name}"),
                self.references.get(name),
                stored
            );
        }
        let mut models: Vec<&String> = self.manifest.models.iter().map(|r| &r.file).collect();
        models.sort();
        models.dedup();
        for name in models {
            put!(format!("models/{name}"), self.models.get(name), deflate);
        }
        // assets only other branches use
        {
            let mut mine: std::collections::HashSet<String> =
                crate::branches::assets_of(&self.manifest)
                    .into_iter()
                    .collect();
            for b in &self.branches {
                for name in crate::branches::assets_of(&b.manifest) {
                    if !mine.insert(name.clone()) {
                        continue;
                    }
                    let (dir, file) = name.split_once('/').unwrap_or(("", &name));
                    let mem = match dir {
                        "audio" => self.audio.get(file),
                        "fonts" => self.fonts.get(file),
                        "references" => self.references.get(file),
                        _ => self.models.get(file),
                    };
                    let opts = if dir == "models" { deflate } else { stored };
                    put!(name.clone(), mem, opts);
                }
            }
        }
        // line data: what's in memory, and what the old file has for drawings still here
        let mut lines: Vec<&String> = self
            .manifest
            .drawings
            .keys()
            .filter(|name| {
                lines_name_ok(name)
                    && (self.lines.contains_key(*name)
                        || (!self.lines_left_out.contains(*name)
                            && from
                                .as_deref()
                                .is_some_and(|f| f.has(&format!("lines/{name}")))))
            })
            .collect();
        lines.sort();
        for name in lines {
            put!(format!("lines/{name}"), self.lines.get(name), deflate);
        }
        for i in 0..self.manifest.timelapse.len() {
            // (an empty one: the old file's, copied; so pictures taken since go after it)
            match self.timelapse.get(i).filter(|j| !j.is_empty()) {
                Some(jpeg) => {
                    z.start_file(format!("timelapse/{i:06}.jpg"), stored)?;
                    z.write_all(jpeg)?;
                }
                None => {
                    let f = from
                        .as_deref_mut()
                        .ok_or_else(|| Error::Invalid("the timelapse".into()))?;
                    let at = *f
                        .timelapse
                        .get(i)
                        .ok_or_else(|| Error::Invalid("the timelapse".into()))?;
                    // (renamed in order: the old file may have numbered them otherwise)
                    z.raw_copy_file_rename(
                        f.zip.by_index_raw(at)?,
                        format!("timelapse/{i:06}.jpg"),
                    )?;
                }
            }
        }
        // the other branches
        if let Some(index) = &self.branch_index {
            z.start_file(crate::branches::INDEX, deflate)?;
            z.write_all(index)?;
        }
        for b in &self.branches {
            let dir = format!("branches/{}", b.id);
            z.start_file(format!("{dir}/manifest.json"), deflate)?;
            z.write_all(&serde_json::to_vec(&b.manifest.for_file())?)?;
            z.start_file(format!("{dir}/strokes.json"), deflate)?;
            z.write_all(&b.strokes)?;
            let mut names: Vec<&String> = b.lines.keys().collect();
            names.sort();
            for n in names {
                if lines_name_ok(n) {
                    z.start_file(format!("{dir}/lines/{n}"), deflate)?;
                    z.write_all(&b.lines[n])?;
                }
            }
        }
        z.finish()?;
        Ok(())
    }

    /// [`Project::save`]'s safe write (next to it, then moved into place), with
    /// [`Project::write_from`].
    pub fn save_from<R: Read + Seek>(
        &self,
        path: &std::path::Path,
        from: Option<&mut Opened<R>>,
    ) -> Result<()> {
        let tmp = path.with_extension("ppstudio.saving");
        let res = (|| {
            let mut w = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            self.write_from(&mut w, from)?;
            w.into_inner()
                .map_err(|e| Error::Io(e.into_error()))?
                .sync_all()?;
            std::fs::rename(&tmp, path)?;
            Ok(())
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cut, Exposure, Layer, Scene};
    use std::io::Cursor;

    fn project() -> Project {
        let (w, h) = (150u32, 100u32);
        let mut p = Project::new("test", "2026-11-27T00:00:00Z", w, h, 24);
        p.manifest.layers.push(Layer {
            id: 1,
            name: "Ink".into(),
            visible: true,
            opacity: 1.0,
            blend: "normal".into(),
            locked: false,
            alpha_lock: false,
            clip: false,
            imported: false,
            group: 0,
            adjust: None,
            style: None,
            text: None,
            lines: false,
            fill: None,
            smart: None,
            copy_of: None,
            link: None,
            shape: None,
        });
        for (k, name) in ["D1", "D2"].iter().enumerate() {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for i in (0..rgba.len()).step_by(4 * (7 + k)) {
                rgba[i..i + 4].copy_from_slice(&[200, 10 * k as u8, 30, 255]);
            }
            p.put_drawing(name, &rgba, None).unwrap();
        }
        p.lines.insert("D1".into(), b"lines!".to_vec());
        p.strokes = b"[1,2,3]".to_vec();
        p.thumbnail = Some(b"png".to_vec());
        let name = p.put_audio(b"RIFF....", "wav").unwrap();
        p.manifest.timeline.scenes = vec![Scene {
            name: "S".into(),
            cuts: vec![Cut {
                name: "C".into(),
                tracks: [(
                    1,
                    vec![
                        Exposure {
                            drawing: Some("D1".into()),
                            length: 2,
                        },
                        Exposure {
                            drawing: Some("D2".into()),
                            length: 1,
                        },
                    ],
                )]
                .into(),
                ..Default::default()
            }],
            audio: vec![crate::AudioClip {
                name: "beat".into(),
                file: name,
                start: 0,
                gain: 1.0,
                muted: false,
                ..Default::default()
            }],
            markers: vec![],
        }];
        p.timelapse = vec![b"jpeg0".to_vec(), b"jpeg1".to_vec()];
        p.manifest.timelapse = vec![1, 2];
        p
    }

    /// Opened lazily, changed a little and written from the old file: the same as the
    /// whole project written (everything not in memory copied over).
    #[test]
    fn saving_from_the_old_file_keeps_everything() {
        let p = project();
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let bytes = buf.into_inner();
        let mut o = Opened::read(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(
            o.manifest,
            Project::read(Cursor::new(bytes)).unwrap().manifest
        );
        let first = o.manifest.drawings["D1"].tiles[0].hash.clone();
        assert!(o.has_tile(&first));
        assert_eq!(o.tile(&first).unwrap(), p.tiles[&first]);
        // a project with nothing in memory but D2 drawn again
        let mut q = Project::new("test", "now", 150, 100, 24);
        q.manifest = o.manifest.clone();
        q.strokes.clear();
        let rgba = vec![9u8; 150 * 100 * 4];
        q.put_drawing("D2", &rgba, None).unwrap();
        let mut out = Cursor::new(Vec::new());
        q.write_from(&mut out, Some(&mut o)).unwrap();
        let back = Project::read(Cursor::new(out.into_inner())).unwrap();
        assert_eq!(back.drawing("D1").unwrap(), p.drawing("D1").unwrap());
        assert_eq!(back.drawing("D2").unwrap().0, rgba);
        assert_eq!(back.lines, p.lines);
        assert_eq!(back.strokes, p.strokes);
        assert_eq!(back.thumbnail, p.thumbnail);
        assert_eq!(back.audio, p.audio);
        assert_eq!(back.timelapse, p.timelapse);
        // with nothing to copy from, what's missing is an error, not a broken file
        let mut q2 = q.clone();
        q2.tiles.clear();
        assert!(
            q2.write_from::<_, Cursor<Vec<u8>>>(Cursor::new(Vec::new()), None)
                .is_err()
        );
    }

    /// Line data left out on purpose (its drawing's pixels changed under its strokes) isn't
    /// copied from the old file; the rest still is.
    #[test]
    fn line_data_can_be_left_out() {
        let mut p = project();
        p.lines.insert("D2".into(), b"more lines".to_vec());
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let mut o = Opened::read(Cursor::new(buf.into_inner())).unwrap();
        let mut q = Project::new("test", "now", 150, 100, 24);
        q.manifest = o.manifest.clone();
        q.lines_left_out.insert("D1".into());
        let mut out = Cursor::new(Vec::new());
        q.write_from(&mut out, Some(&mut o)).unwrap();
        let back = Project::read(Cursor::new(out.into_inner())).unwrap();
        assert!(!back.lines.contains_key("D1"));
        assert_eq!(back.lines["D2"], b"more lines");
    }

    /// A mask kept with its layer (an adjustment layer's, in an animation) is written, read
    /// back and copied over by a save from the old file.
    #[test]
    fn layer_masks_round_trip() {
        let mut p = project();
        let gray: Vec<u8> = (0..150 * 100).map(|i| (i % 150) as u8).collect();
        let refs = p.put_mask(&gray).unwrap();
        p.manifest.layer_masks.insert(1, refs);
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        let bytes = buf.into_inner();
        let back = Project::read(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(back.layer_mask(1).unwrap().unwrap(), gray);
        let mut o = Opened::read(Cursor::new(bytes)).unwrap();
        let mut q = Project::new("test", "now", 150, 100, 24);
        q.manifest = o.manifest.clone();
        let mut out = Cursor::new(Vec::new());
        q.write_from(&mut out, Some(&mut o)).unwrap();
        let again = Project::read(Cursor::new(out.into_inner())).unwrap();
        assert_eq!(again.layer_mask(1).unwrap().unwrap(), gray);
        // a mask naming no layer: refused
        p.manifest.layer_masks.insert(99, Vec::new());
        assert!(p.write(Cursor::new(Vec::new())).is_ok());
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        assert!(Project::read(Cursor::new(buf.into_inner())).is_err());
    }

    #[test]
    fn opened_checks_what_read_checks() {
        let mut p = project();
        p.manifest.timeline.scenes[0].cuts[0]
            .tracks
            .get_mut(&1)
            .unwrap()[0]
            .drawing = Some("D9".into());
        let mut buf = Cursor::new(Vec::new());
        p.write(&mut buf).unwrap();
        assert!(Opened::read(Cursor::new(buf.into_inner())).is_err());
    }
}
