//! Reading Clip Studio Paint files (.clip) into layers a canvas can take, as
//! [`super::psd_read`] does for Photoshop's. A .clip is a run of chunks (`CSFCHUNK`, then
//! `CHNK` + a four-letter name + a 64-bit length): `SQLi` is an SQLite database describing
//! the canvas and its layers, and each `Exta` chunk holds one bitmap as 256 × 256 blocks,
//! each zlib-packed (an alpha plane, then BGRx; or one grey plane for masks). The layer
//! tree is a linked list in the database (each folder's first child, then each layer's
//! next), bottom layer first.
//!
//! Raster layers come in with their names, opacity, blend modes, visibility, clipping,
//! masks and folders, and the canvas size and resolution. Vector and text layers come in as
//! the pixels Clip Studio drew for them; filter (correction) layers, gradient layers and
//! anything else without pixels of its own are listed in `notes`.
//!
//! Written from the file layout as documented by clip_to_psd (MIT,
//! github.com/dobrokot/clip_to_psd) and checked against its sample file; not from Clip
//! Studio's code.

use std::collections::HashMap;

use super::psd_read::{ReadGroup, ReadLayer, ReadPsd, SIDE_MAX};
use super::sqlite_read::{Db, Table, Value};

type R<T> = Result<T, String>;

/// The most pixels a .clip's bitmaps may unpack to, all told (a guard against files that
/// claim huge layers).
const PIXELS_MAX: usize = 1 << 31;

/// Clip Studio's blend numbers → the canvas's names (None: pass-through, for folders).
fn blend_of(n: i64) -> Option<Option<&'static str>> {
    Some(Some(match n {
        0 => "normal",
        1 => "darken",
        2 => "multiply",
        3 => "color-burn",
        4 => "linear-burn",
        5 => "subtract",
        6 => "darker-color",
        7 => "lighten",
        8 => "screen",
        9 | 10 => "color-dodge",
        11 | 12 => "add",
        13 => "lighter-color",
        14 => "overlay",
        15 => "soft-light",
        16 => "hard-light",
        17 => "vivid-light",
        18 => "linear-light",
        19 => "pin-light",
        20 => "hard-mix",
        21 => "difference",
        22 => "exclusion",
        23 => "hue",
        24 => "saturation",
        25 => "color",
        26 => "luminosity",
        30 => return Some(None),
        36 => "divide",
        _ => return None,
    }))
}

/// The file's chunks: name → each one's bytes (Exta chunks by their external id).
struct Chunks<'a> {
    sqlite: Option<&'a [u8]>,
    extra: HashMap<Vec<u8>, &'a [u8]>,
}

fn be32(b: &[u8], at: usize) -> R<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "the file ends early".into())
}

fn be64(b: &[u8], at: usize) -> R<u64> {
    b.get(at..at + 8)
        .map(|s| u64::from_be_bytes(s.try_into().unwrap()))
        .ok_or_else(|| "the file ends early".into())
}

fn chunks(data: &[u8]) -> R<Chunks<'_>> {
    if !data.starts_with(b"CSFCHUNK") {
        return Err("not a Clip Studio file".into());
    }
    let mut c = Chunks {
        sqlite: None,
        extra: HashMap::new(),
    };
    let mut at = 24;
    while at + 16 <= data.len() {
        if &data[at..at + 4] != b"CHNK" {
            return Err("a damaged Clip Studio file (a chunk isn't where it should be)".into());
        }
        let name = &data[at + 4..at + 8];
        let len = be64(data, at + 8)? as usize;
        let body = data
            .get(at + 16..(at + 16).saturating_add(len))
            .ok_or("the file ends inside a chunk")?;
        match name {
            b"SQLi" => c.sqlite = Some(body),
            b"Exta" => {
                let id_len = be64(body, 0)? as usize;
                let id = body.get(8..8 + id_len).ok_or("a damaged bitmap chunk")?;
                let rest = body.get(8 + id_len + 8..).ok_or("a damaged bitmap chunk")?;
                c.extra.insert(id.to_vec(), rest);
            }
            _ => {}
        }
        at += 16 + len;
    }
    Ok(c)
}

fn utf16be(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()
}

/// A bitmap chunk's blocks, by their index (None: an empty block).
fn blocks(d: &[u8]) -> R<Vec<Option<&[u8]>>> {
    let status = utf16be("BlockStatus");
    let check = utf16be("BlockCheckSum");
    let begin = utf16be("BlockDataBeginChunk");
    let mut out: Vec<Option<&[u8]>> = Vec::new();
    let mut at = 0;
    while at < d.len() {
        let here = &d[at..];
        let n = if here.get(4..4 + status.len()) == Some(&status[..]) && here[..4] == [0, 0, 0, 11]
        {
            let count = be32(here, 30)? as usize;
            count * 4 + 12 + status.len() + 4
        } else if here.get(4..4 + check.len()) == Some(&check[..]) && here[..4] == [0, 0, 0, 13] {
            4 + check.len() + 12 + out.len() * 4
        } else if here.get(8..8 + begin.len()) == Some(&begin[..]) {
            let size = be32(here, 0)? as usize;
            let end_tag = 4 + utf16be("BlockDataEndChunk").len();
            let block = here
                .get(8 + begin.len()..size.saturating_sub(end_tag))
                .ok_or("a damaged bitmap block")?;
            let index = be32(block, 0)? as usize;
            if index > 1 << 20 {
                return Err("a bitmap with too many blocks".into());
            }
            let has = be32(block, 16)?;
            let data = match has {
                0 => None,
                1 => Some(block.get(28..).ok_or("a damaged bitmap block")?),
                _ => return Err("a damaged bitmap block".into()),
            };
            if out.len() <= index {
                out.resize(index + 1, None);
            }
            out[index] = data;
            size
        } else {
            return Err("a bitmap chunk Krayumi can't read".into());
        };
        if n == 0 {
            return Err("a damaged bitmap chunk".into());
        }
        at += n;
    }
    Ok(out)
}

/// A bitmap's layout, from its Offscreen row's attribute.
struct Layout {
    width: usize,
    height: usize,
    cols: usize,
    rows: usize,
    /// whether blocks not there are white (else clear/black)
    white: bool,
    /// (first, second) packed channel counts: (1, 4) colour, sum 1 grey
    packing: (u32, u32),
    one_bit: bool,
}

fn layout(a: &[u8]) -> R<Layout> {
    let mut at = 0;
    let mut int = || -> R<u32> {
        let v = be32(a, at)?;
        at += 4;
        Ok(v)
    };
    let header = int()?;
    if header != 16 {
        return Err("a bitmap description Krayumi can't read".into());
    }
    let _info = int()?;
    let _extra = int()?;
    let _ = int()?;
    // "Parameter"
    let n = int()? as usize;
    at += n * 2;
    let mut int = || -> R<u32> {
        let v = be32(a, at)?;
        at += 4;
        Ok(v)
    };
    let (width, height, cols, rows) = (int()?, int()?, int()?, int()?);
    let mut params = [0u32; 16];
    for p in &mut params {
        *p = int()?;
    }
    // "InitColor"
    let n = int()? as usize;
    at += n * 2;
    let mut int = || -> R<u32> {
        let v = be32(a, at)?;
        at += 4;
        Ok(v)
    };
    let _ = int()?;
    let white = int()? != 0;
    Ok(Layout {
        width: width as usize,
        height: height as usize,
        cols: cols as usize,
        rows: rows as usize,
        white,
        packing: (params[1], params[2]),
        one_bit: params[8] == 32,
    })
}

/// A bitmap, unpacked: colour as straight RGBA, or one grey channel; `width × height`.
struct Bitmap {
    width: usize,
    height: usize,
    /// 4 (RGBA) or 1 (grey)
    channels: usize,
    px: Vec<u8>,
    /// a grey bitmap's value where it has no blocks (and beyond it)
    fill: u8,
}

fn unpack(lay: &Layout, blocks: &[Option<&[u8]>], budget: &mut usize) -> R<Bitmap> {
    if lay.one_bit {
        return Err("a one-bit bitmap".into());
    }
    let channels = match lay.packing {
        (1, 4) => 4,
        (a, b) if a + b == 1 => 1,
        _ => return Err("a bitmap of a kind Krayumi can't read".into()),
    };
    if lay.cols * 256 < lay.width
        || lay.rows * 256 < lay.height
        || lay.cols > 4096
        || lay.rows > 4096
    {
        return Err("a bitmap whose size doesn't add up".into());
    }
    let (w, h) = (lay.cols * 256, lay.rows * 256);
    let n = w * h;
    *budget = budget.checked_sub(n).ok_or("layers too large to open")?;
    let fill: &[u8] = match (channels, lay.white) {
        (4, true) => &[255, 255, 255, 255],
        (4, false) => &[0, 0, 0, 0],
        (_, true) => &[255],
        _ => &[0],
    };
    let mut px: Vec<u8> = fill.iter().copied().cycle().take(n * channels).collect();
    const K: usize = 256 * 256;
    for (i, b) in blocks.iter().enumerate().take(lay.cols * lay.rows) {
        let Some(b) = b else { continue };
        let mut raw = Vec::new();
        flate2_inflate(b, &mut raw, K * if channels == 4 { 5 } else { 1 })?;
        let (bx, by) = ((i % lay.cols) * 256, (i / lay.cols) * 256);
        for y in 0..256 {
            let row = (by + y) * w + bx;
            for x in 0..256 {
                let k = y * 256 + x;
                let o = (row + x) * channels;
                if channels == 4 {
                    let c = K + k * 4;
                    px[o] = raw[c + 2];
                    px[o + 1] = raw[c + 1];
                    px[o + 2] = raw[c];
                    px[o + 3] = raw[k];
                } else {
                    px[o] = raw[k];
                }
            }
        }
    }
    Ok(Bitmap {
        width: w,
        height: h,
        channels,
        px,
        fill: if lay.white { 255 } else { 0 },
    })
}

/// zlib → exactly `len` bytes.
fn flate2_inflate(b: &[u8], out: &mut Vec<u8>, len: usize) -> R<()> {
    let v = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(b, len)
        .map_err(|_| "a bitmap block that won't unpack")?;
    if v.len() != len {
        return Err("a bitmap block of the wrong size".into());
    }
    *out = v;
    Ok(())
}

/// The tables a .clip's layers are read from.
struct Info {
    layers: Table,
    mipmap: HashMap<i64, i64>,
    mipmap_info: HashMap<i64, i64>,
    /// Offscreen MainId → (external id, attribute)
    offscreen: HashMap<i64, (Vec<u8>, Vec<u8>)>,
    vector_layers: std::collections::HashSet<i64>,
}

impl Info {
    /// A mipmap's base bitmap: its external chunk id and layout bytes.
    fn base(&self, mipmap: i64) -> Option<&(Vec<u8>, Vec<u8>)> {
        let info = self.mipmap.get(&mipmap)?;
        let off = self.mipmap_info.get(info)?;
        self.offscreen.get(off)
    }
}

fn pairs(t: &Option<Table>, k: &str, v: &str) -> HashMap<i64, i64> {
    let Some(t) = t else { return HashMap::new() };
    t.rows
        .iter()
        .filter_map(|r| Some((t.get(r, k).int()?, t.get(r, v).int()?)))
        .collect()
}

/// Reads a Clip Studio file.
pub fn read_clip(data: &[u8]) -> R<ReadPsd> {
    let c = chunks(data)?;
    let db = Db::open(c.sqlite.ok_or("a Clip Studio file with no layer list")?)?;
    let canvas = db
        .table("Canvas")?
        .ok_or("a Clip Studio file with no canvas")?;
    let crow = canvas
        .rows
        .first()
        .ok_or("a Clip Studio file with no canvas")?;
    let width = canvas
        .get(crow, "CanvasWidth")
        .real()
        .unwrap_or(0.0)
        .round() as i64;
    let height = canvas
        .get(crow, "CanvasHeight")
        .real()
        .unwrap_or(0.0)
        .round() as i64;
    if !(1..=SIDE_MAX as i64).contains(&width) || !(1..=SIDE_MAX as i64).contains(&height) {
        return Err(format!(
            "a canvas of {width} × {height} (the most is {SIDE_MAX} a side)"
        ));
    }
    let (width, height) = (width as usize, height as usize);
    let dpi = canvas
        .get(crow, "CanvasResolution")
        .real()
        .filter(|d| *d > 0.0);
    let root = canvas
        .get(crow, "CanvasRootFolder")
        .int()
        .ok_or("a Clip Studio file with no layer list")?;
    let offscreen = db.table("Offscreen")?;
    let info = Info {
        layers: db
            .table("Layer")?
            .ok_or("a Clip Studio file with no layers")?,
        mipmap: pairs(&db.table("Mipmap")?, "MainId", "BaseMipmapInfo"),
        mipmap_info: pairs(&db.table("MipmapInfo")?, "MainId", "Offscreen"),
        offscreen: offscreen
            .as_ref()
            .map(|t| {
                t.rows
                    .iter()
                    .filter_map(|r| {
                        Some((
                            t.get(r, "MainId").int()?,
                            (
                                t.get(r, "BlockData").bytes()?.to_vec(),
                                t.get(r, "Attribute").bytes()?.to_vec(),
                            ),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        vector_layers: db
            .table("VectorObjectList")?
            .map(|t| {
                t.rows
                    .iter()
                    .filter_map(|r| t.get(r, "LayerId").int())
                    .collect()
            })
            .unwrap_or_default(),
    };
    let by_id: HashMap<i64, usize> = info
        .layers
        .rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| Some((info.layers.get(r, "MainId").int()?, i)))
        .collect();

    let mut out = ReadPsd {
        width: width as u32,
        height: height as u32,
        layers: Vec::new(),
        groups: Vec::new(),
        notes: Vec::new(),
        space: crate::Space::Srgb,
        dpi,
        animation: None,
    };
    let mut w = Walk {
        info: &info,
        chunks: &c,
        by_id,
        width,
        height,
        budget: PIXELS_MAX,
        steps: 0,
        out: &mut out,
        skipped: Vec::new(),
        as_pixels: Vec::new(),
        effects: Vec::new(),
        folder_masks: 0,
        odd_blends: false,
        drafts: false,
        masks_off: 0,
    };
    w.folder(root, 0, 0, None)?;
    let Walk {
        skipped,
        as_pixels,
        effects,
        folder_masks,
        odd_blends,
        drafts,
        masks_off,
        ..
    } = w;
    if !skipped.is_empty() {
        out.notes.push(format!(
            "Left out (settings, not pixels: correction, gradient and colour-fill layers): {}.",
            list(&skipped)
        ));
    }
    if !as_pixels.is_empty() {
        out.notes.push(format!(
            "Vector and text layers came in as pixels: {}.",
            list(&as_pixels)
        ));
    }
    if !effects.is_empty() {
        out.notes.push(format!(
            "Layer effects (outlines and the like) were left out: {}.",
            list(&effects)
        ));
    }
    if folder_masks > 0 {
        out.notes.push(
            "Folder masks were put on the layers inside each folder (Krayumi's groups have no masks)."
                .into(),
        );
    }
    if odd_blends {
        out.notes
            .push("Glow dodge and Add (glow) came in as Colour dodge and Add.".into());
    }
    if drafts {
        out.notes.push(
            "Draft layers came in as ordinary layers (Clip Studio leaves them out of exports)."
                .into(),
        );
    }
    if masks_off > 0 {
        out.notes.push(format!(
            "{masks_off} mask{} turned off in Clip Studio {} left out.",
            if masks_off == 1 { "" } else { "s" },
            if masks_off == 1 { "was" } else { "were" }
        ));
    }
    Ok(out)
}

/// Walking the layer tree into a [`ReadPsd`].
struct Walk<'a, 'b> {
    info: &'a Info,
    chunks: &'a Chunks<'b>,
    by_id: HashMap<i64, usize>,
    width: usize,
    height: usize,
    budget: usize,
    steps: usize,
    out: &'a mut ReadPsd,
    skipped: Vec<String>,
    as_pixels: Vec<String>,
    effects: Vec<String>,
    folder_masks: usize,
    odd_blends: bool,
    drafts: bool,
    masks_off: usize,
}

impl Walk<'_, '_> {
    /// A folder's layers, bottom first, into group `group` (0: none).
    fn folder(
        &mut self,
        folder: i64,
        group: usize,
        depth: usize,
        inherited: Option<&[u8]>,
    ) -> R<()> {
        if depth > 64 {
            return Err("folders inside folders too deep".into());
        }
        let t = &self.info.layers;
        let Some(&fi) = self.by_id.get(&folder) else {
            return Ok(());
        };
        let mut cur = t
            .get(&t.rows[fi], "LayerFirstChildIndex")
            .int()
            .unwrap_or(0);
        while cur != 0 {
            self.steps += 1;
            if self.steps > 100_000 {
                return Err("a layer list that loops".into());
            }
            let Some(&i) = self.by_id.get(&cur) else {
                break;
            };
            let row = &t.rows[i];
            cur = t.get(row, "LayerNextIndex").int().unwrap_or(0);
            let id = t.get(row, "MainId").int().unwrap_or(0);
            let name = t
                .get(row, "LayerName")
                .text()
                .unwrap_or_default()
                .to_string();
            let opacity =
                (t.get(row, "LayerOpacity").int().unwrap_or(256) as f32 / 256.0).clamp(0.0, 1.0);
            let vis = t.get(row, "LayerVisibility").int().unwrap_or(1);
            let comp = t.get(row, "LayerComposite").int().unwrap_or(0);
            if matches!(comp, 10 | 12) {
                self.odd_blends = true;
            }
            let blend = blend_of(comp).unwrap_or_else(|| {
                self.odd_blends = true;
                Some("normal")
            });
            if t.get(row, "LayerFolder").int().unwrap_or(0) != 0 {
                self.out.groups.push(ReadGroup {
                    name,
                    opacity,
                    visible: vis & 1 != 0,
                    parent: group,
                    blend: blend.map(str::to_string),
                });
                let gi = self.out.groups.len();
                // (a folder's mask: the app's groups have none, so it goes on each layer
                // inside, with the folders' above it)
                let own = self.mask_of(row, vis)?;
                if own.is_some() {
                    self.folder_masks += 1;
                }
                let both = join_masks(inherited, own.as_deref());
                self.folder(id, gi, depth + 1, both.as_deref())?;
                continue;
            }
            self.layer(
                row,
                id,
                name,
                opacity,
                vis,
                blend.unwrap_or("normal"),
                group,
                inherited,
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn layer(
        &mut self,
        row: &[Value],
        id: i64,
        name: String,
        opacity: f32,
        vis: i64,
        blend: &str,
        group: usize,
        inherited: Option<&[u8]>,
    ) -> R<()> {
        let t = &self.info.layers;
        let (width, height) = (self.width, self.height);
        // (correction layers, and gradient and colour-fill layers: settings, not pixels;
        // what Clip Studio keeps of a gradient's look isn't where it shows)
        if t.get(row, "FilterLayerInfo").bytes().is_some()
            || t.get(row, "GradationFillInfo").bytes().is_some()
        {
            self.skipped.push(name);
            return Ok(());
        }
        if t.get(row, "LayerEffectAttached").int().unwrap_or(0) != 0 {
            self.effects.push(name.clone());
        }
        if t.get(row, "OutputAttribute").int().unwrap_or(0) != 0 {
            self.drafts = true;
        }
        let off = |k: &str| t.get(row, k).int().unwrap_or(0);
        let mut rgba = vec![0u8; width * height * 4];
        if t.get(row, "DrawColorEnable").int().unwrap_or(0) != 0 {
            // a paper (a flat colour layer)
            let c = |k: &str| {
                (off(k) as f64 / u32::MAX as f64 * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let px = [
                c("DrawColorMainRed"),
                c("DrawColorMainGreen"),
                c("DrawColorMainBlue"),
                255,
            ];
            for p in rgba.as_chunks_mut::<4>().0 {
                p.copy_from_slice(&px);
            }
        } else if let Some(bm) = self.bitmap(t.get(row, "LayerRenderMipmap"))?
            && bm.channels == 4
        {
            let ox = off("LayerOffsetX") + off("LayerRenderOffscrOffsetX");
            let oy = off("LayerOffsetY") + off("LayerRenderOffscrOffsetY");
            place(&bm, ox, oy, width, height, &mut rgba);
        }
        if t.get(row, "TextLayerType").int().is_some() || self.info.vector_layers.contains(&id) {
            self.as_pixels.push(name.clone());
        }
        let own = self.mask_of(row, vis)?;
        let mask = join_masks(inherited, own.as_deref());
        self.out.layers.push(ReadLayer {
            name,
            rgba,
            opacity,
            visible: vis & 1 != 0,
            blend: blend.to_string(),
            clip: t.get(row, "LayerClip").int().unwrap_or(0) != 0,
            mask,
            group,
            style: None,
            adjust: None,
            fill: None,
            text: None,
        });
        Ok(())
    }

    /// A layer's or folder's mask as a canvas-sized grey map (None: it has none, or it's
    /// turned off in Clip Studio, which is counted).
    fn mask_of(&mut self, row: &[Value], vis: i64) -> R<Option<Vec<u8>>> {
        let t = &self.info.layers;
        let m = t.get(row, "LayerLayerMaskMipmap");
        if !m.int().is_some_and(|m| m != 0) {
            return Ok(None);
        }
        if vis & 2 == 0 {
            self.masks_off += 1;
            return Ok(None);
        }
        let Some(bm) = self.bitmap(m)? else {
            return Ok(None);
        };
        if bm.channels != 1 {
            return Ok(None);
        }
        let off = |k: &str| t.get(row, k).int().unwrap_or(0);
        let mut px = vec![bm.fill; self.width * self.height];
        let ox = off("LayerMaskOffsetX") + off("LayerOffsetX") + off("LayerMaskOffscrOffsetX");
        let oy = off("LayerMaskOffsetY") + off("LayerOffsetY") + off("LayerMaskOffscrOffsetY");
        place_grey(&bm, ox, oy, self.width, self.height, &mut px);
        Ok(Some(px))
    }

    /// A mipmap's base bitmap, unpacked (None: there's none, or it can't be read).
    fn bitmap(&mut self, mipmap: &Value) -> R<Option<Bitmap>> {
        let Some((ext, attr)) = mipmap.int().and_then(|m| self.info.base(m)) else {
            return Ok(None);
        };
        let Some(chunk) = self.chunks.extra.get(ext) else {
            return Ok(None);
        };
        let Ok(lay) = layout(attr) else {
            return Ok(None);
        };
        let Ok(b) = blocks(chunk) else {
            return Ok(None);
        };
        match unpack(&lay, &b, &mut self.budget) {
            Ok(bm) => Ok(Some(bm)),
            Err(e) if e.contains("too large") => Err(e),
            Err(_) => Ok(None),
        }
    }
}

fn list(names: &[String]) -> String {
    let mut s: Vec<String> = names
        .iter()
        .take(8)
        .map(|n| format!("“{}”", n.chars().take(40).collect::<String>()))
        .collect();
    if names.len() > 8 {
        s.push(format!("and {} more", names.len() - 8));
    }
    s.join(", ")
}

/// Copies a colour bitmap onto the canvas at (ox, oy).
fn place(bm: &Bitmap, ox: i64, oy: i64, w: usize, h: usize, rgba: &mut [u8]) {
    for y in 0..bm.height {
        let cy = oy + y as i64;
        if cy < 0 || cy >= h as i64 {
            continue;
        }
        for x in 0..bm.width {
            let cx = ox + x as i64;
            if cx < 0 || cx >= w as i64 {
                continue;
            }
            let s = (y * bm.width + x) * 4;
            let d = (cy as usize * w + cx as usize) * 4;
            rgba[d..d + 4].copy_from_slice(&bm.px[s..s + 4]);
        }
    }
}

/// Two masks multiplied; either alone as it is; None when there are neither.
fn join_masks(a: Option<&[u8]>, b: Option<&[u8]>) -> Option<Vec<u8>> {
    match (a, b) {
        (Some(a), Some(b)) => Some(
            a.iter()
                .zip(b)
                .map(|(&x, &y)| ((x as u32 * y as u32 + 127) / 255) as u8)
                .collect(),
        ),
        (a, b) => a.or(b).map(<[u8]>::to_vec),
    }
}

fn place_grey(bm: &Bitmap, ox: i64, oy: i64, w: usize, h: usize, m: &mut [u8]) {
    for y in 0..bm.height {
        let cy = oy + y as i64;
        if cy < 0 || cy >= h as i64 {
            continue;
        }
        for x in 0..bm.width {
            let cx = ox + x as i64;
            if cx < 0 || cx >= w as i64 {
                continue;
            }
            m[cy as usize * w + cx as usize] = bm.px[y * bm.width + x];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        std::fs::read(format!(
            "{}/tests/clip/clip-sample.clip",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn the_sample_opens_with_its_layers_folders_and_masks() {
        let r = read_clip(&sample()).unwrap();
        assert_eq!((r.width, r.height), (928, 647));
        assert_eq!(r.dpi, Some(72.0));
        let names: Vec<&str> = r.layers.iter().map(|l| l.name.as_str()).collect();
        // bottom first: the paper is the first layer under everything
        assert_eq!(names[0], "Paper");
        assert!(names.contains(&"МОЙ СЛОЙ!"));
        let paper = &r.layers[0];
        assert_eq!(&paper.rgba[..4], &[221, 221, 221, 255]);
        // opacity 207/256
        let op = r
            .layers
            .iter()
            .find(|l| l.name == "Layer 2 opacity")
            .unwrap();
        assert!((op.opacity - 207.0 / 256.0).abs() < 1e-6);
        // folders, and a layer in one
        assert!(r.groups.iter().any(|g| g.name == "Folder 1"));
        let g = r.groups.iter().position(|g| g.name == "Folder 1").unwrap() + 1;
        assert_eq!(op.group, g);
        // a pass-through folder and one with a blend of its own
        let all = r
            .groups
            .iter()
            .find(|g| g.name == "blend modes all")
            .unwrap();
        assert_eq!(all.blend, None);
        // every blend mode, by name
        for (n, b) in [
            ("multiply Copy", "multiply"),
            ("color burn Copy", "color-burn"),
            ("subtract Copy", "subtract"),
            ("divide Copy", "divide"),
            ("brightness Copy", "luminosity"),
            ("hard mix Copy", "hard-mix"),
        ] {
            assert_eq!(
                r.layers.iter().find(|l| l.name == n).unwrap().blend,
                b,
                "{n}"
            );
        }
        // masks: on ones come in, turned-off ones don't
        let m = r
            .layers
            .iter()
            .find(|l| l.name == "lyaer_with_mask")
            .unwrap();
        let mask = m.mask.as_ref().unwrap();
        assert!(mask.contains(&0) && mask.contains(&255));
        let off = r
            .layers
            .iter()
            .find(|l| l.name == "mas|rel|dis Copy")
            .unwrap();
        assert!(off.mask.is_none());
        // the filter layers are listed as left out, not opened as empty layers
        assert!(!names.contains(&"Level Correction 1"));
        assert!(r.notes.iter().any(|n| n.contains("Level Correction 1")));
        // a folder's mask goes on the layers inside it (Folder 1 cuts this one's right side)
        let fm = op.mask.as_ref().unwrap();
        assert_eq!(fm[228 * 928 + 685], 255);
        assert_eq!(fm[228 * 928 + 715], 0);
        // gradient layers (settings, not pixels) are left out and said so
        assert!(!names.iter().any(|n| n.starts_with("Gradient 1")));
        assert!(r.notes.iter().any(|n| n.contains("Folder masks")));
        // a raster layer has its pixels
        let l1 = r.layers.iter().find(|l| l.name == "Layer 1").unwrap();
        assert!(l1.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
    }

    #[test]
    fn not_a_clip_file_is_refused() {
        assert!(read_clip(b"PK\x03\x04").is_err());
        let mut s = sample();
        s.truncate(5000);
        assert!(read_clip(&s).is_err());
    }
}
