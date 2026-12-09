//! Writing Procreate files (.procreate), the other way from [`super::procreate_read`]: a zip
//! of `Document.archive` (an Apple keyed archive: the document, its layers and groups, top
//! first), each layer's pixels as `<uuid>/<column>~<row>.lz4` tiles (Apple's LZ4 framing of
//! premultiplied RGBA, 256 px, rows from the canvas's foot up), a mask's as one grey byte a
//! pixel, the flattened picture and a preview. An animation is written for Animation Assist:
//! each top-level item a frame, held as long as it shows.
//!
//! The archive's layout, the tiles' packing and the keyed-archive builder are ported from
//! ProCraft (github.com/bearcraft-studios/procraft, `crates/engine/src/native.rs`,
//! `keyed.rs` and `applz4.rs`; MIT OR Apache-2.0, © the ProCraft authors).

use std::io::{Cursor, Write};

use plist::{Dictionary, Uid, Value};

/// Procreate's tile side.
pub const TILE: u32 = 256;

/// A paint layer as written: straight RGBA at the canvas's size, its mask (one grey byte a
/// pixel, white shows) if it has one; for an animation, how many more frames it's held.
#[derive(Debug, Clone, Default)]
pub struct WriteLayer {
    pub name: String,
    pub rgba: Vec<u8>,
    pub opacity: f32,
    /// the app's blend name ("normal", "multiply"…)
    pub blend: String,
    pub hidden: bool,
    pub clip: bool,
    pub alpha_lock: bool,
    pub mask: Option<Vec<u8>>,
    pub held: u32,
}

/// What a document holds, bottom first.
#[derive(Debug, Clone)]
pub enum WriteItem {
    Layer(WriteLayer),
    Group {
        name: String,
        opacity: f32,
        hidden: bool,
        /// for an animation, how many more frames the group (a frame) is held
        held: u32,
        children: Vec<WriteItem>,
    },
}

/// Animation Assist's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WriteAnimation {
    pub fps: u32,
    pub onion_frames: u32,
    pub onion_opacity: f32,
    /// 0 once, 1 loop, 2 ping-pong
    pub playback: i64,
}

/// A document to write.
#[derive(Debug, Clone)]
pub struct WriteDoc {
    pub width: u32,
    pub height: u32,
    pub dpi: f64,
    pub name: String,
    /// bottom first
    pub items: Vec<WriteItem>,
    /// the flattened picture (straight RGBA, canvas size), for the file's own preview
    pub composite: Vec<u8>,
    /// a PNG preview (QuickLook)
    pub thumbnail_png: Vec<u8>,
    /// the background's colour (sRGB 0–1) and whether it shows
    pub background: [f32; 3],
    pub background_hidden: bool,
    pub animation: Option<WriteAnimation>,
}

/// The blend numbers Procreate keeps (`extendedBlend2`): ProCraft's table.
const BLENDS: [(i64, &str); 26] = [
    (0, "normal"),
    (1, "multiply"),
    (2, "screen"),
    (3, "add"),
    (4, "lighten"),
    (5, "exclusion"),
    (6, "difference"),
    (7, "subtract"),
    (8, "linear-burn"),
    (9, "color-dodge"),
    (10, "color-burn"),
    (11, "overlay"),
    (12, "hard-light"),
    (13, "color"),
    (14, "luminosity"),
    (15, "hue"),
    (16, "saturation"),
    (17, "soft-light"),
    (20, "hard-mix"),
    (21, "vivid-light"),
    (22, "linear-light"),
    (23, "pin-light"),
    (24, "lighter-color"),
    (25, "darker-color"),
    (26, "divide"),
    (34, "darken"),
];

/// A blend name's number (unknown: normal), and the two older keys' numbers.
pub fn blend_number(name: &str) -> i64 {
    BLENDS
        .iter()
        .find(|(_, n)| *n == name)
        .map_or(0, |(id, _)| *id)
}

fn older_blends(id: i64) -> (i64, i64) {
    match id {
        34 => (19, 19),
        _ => (if id <= 19 { id } else { 0 }, id),
    }
}

// ---- the keyed archive (ported from ProCraft's `keyed::Builder`) ----

struct Builder {
    objects: Vec<Value>,
    classes: Vec<(String, u64)>,
}

fn uid(v: &Value) -> Option<u64> {
    match v {
        Value::Uid(u) => Some(u.get()),
        _ => None,
    }
}

impl Builder {
    fn new() -> Builder {
        Builder {
            objects: vec![Value::String("$null".into())],
            classes: Vec::new(),
        }
    }
    fn null() -> Value {
        Value::Uid(Uid::new(0))
    }
    fn add(&mut self, v: Value) -> Value {
        self.objects.push(v);
        Value::Uid(Uid::new(self.objects.len() as u64 - 1))
    }
    fn reserve(&mut self) -> Value {
        self.add(Value::Boolean(false))
    }
    fn set(&mut self, at: &Value, v: Value) {
        if let Some(slot) = uid(at).and_then(|u| self.objects.get_mut(u as usize)) {
            *slot = v;
        }
    }
    fn class(&mut self, chain: &[&str]) -> Value {
        let name = chain.first().copied().unwrap_or("NSObject");
        if let Some((_, u)) = self.classes.iter().find(|(n, _)| n == name) {
            return Value::Uid(Uid::new(*u));
        }
        let mut d = Dictionary::new();
        d.insert(
            "$classes".into(),
            Value::Array(chain.iter().map(|c| Value::String((*c).into())).collect()),
        );
        d.insert("$classname".into(), Value::String(name.into()));
        let r = self.add(Value::Dictionary(d));
        if let Some(u) = uid(&r) {
            self.classes.push((name.into(), u));
        }
        r
    }
    fn fill(&mut self, at: &Value, chain: &[&str], fields: Vec<(&str, Value)>) {
        let class = self.class(chain);
        let mut d = Dictionary::new();
        for (k, v) in fields {
            d.insert(k.into(), v);
        }
        d.insert("$class".into(), class);
        self.set(at, Value::Dictionary(d));
    }
    fn object(&mut self, chain: &[&str], fields: Vec<(&str, Value)>) -> Value {
        let at = self.reserve();
        self.fill(&at, chain, fields);
        at
    }
    fn string(&mut self, s: &str) -> Value {
        self.add(Value::String(s.into()))
    }
    fn array(&mut self, items: Vec<Value>, mutable: bool) -> Value {
        let chain: &[&str] = if mutable {
            &["NSMutableArray", "NSArray", "NSObject"]
        } else {
            &["NSArray", "NSObject"]
        };
        self.object(chain, vec![("NS.objects", Value::Array(items))])
    }
    fn finish(self, root: Value) -> Result<Vec<u8>, String> {
        let mut top = Dictionary::new();
        top.insert("root".into(), root);
        let mut d = Dictionary::new();
        d.insert("$version".into(), Value::Integer(100_000.into()));
        d.insert("$archiver".into(), Value::String("NSKeyedArchiver".into()));
        d.insert("$top".into(), Value::Dictionary(top));
        d.insert("$objects".into(), Value::Array(self.objects));
        let mut out = Vec::new();
        Value::Dictionary(d)
            .to_writer_binary(&mut out)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

// ---- Apple's LZ4 framing (ported from ProCraft's `applz4::encode`) ----

const LZ4_BLOCK: usize = 64 * 1024;
const HASH_BITS: u32 = 14;

fn lz4_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 + 16);
    let mut table = vec![0u32; 1 << HASH_BITS];
    for block in data.chunks(LZ4_BLOCK) {
        let start = out.len();
        out.extend_from_slice(b"bv41");
        out.extend_from_slice(&(block.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        compress_block(block, &mut table, &mut out);
        let packed = out.len() - start - 12;
        if packed < block.len() {
            out[start + 8..start + 12].copy_from_slice(&(packed as u32).to_le_bytes());
        } else {
            out.truncate(start);
            out.extend_from_slice(b"bv4-");
            out.extend_from_slice(&(block.len() as u32).to_le_bytes());
            out.extend_from_slice(block);
        }
    }
    out.extend_from_slice(b"bv4$");
    out
}

/// One LZ4 block, matches found greedily through a hash of 4-byte sequences.
fn compress_block(src: &[u8], table: &mut [u32], out: &mut Vec<u8>) {
    // (the last 5 bytes are literals; no match starts in the last 12)
    const LAST_LITERALS: usize = 5;
    const MATCH_LIMIT: usize = 12;
    table.fill(0);
    let read4 = |at: usize| {
        src.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let hash = |v: u32| (v.wrapping_mul(2_654_435_761) >> (32 - HASH_BITS)) as usize;
    let (mut anchor, mut i) = (0usize, 0usize);
    let end = src.len().saturating_sub(MATCH_LIMIT);
    while i < end {
        let Some(v) = read4(i) else { break };
        let slot = &mut table[hash(v)];
        let candidate = *slot as usize;
        *slot = i as u32;
        if candidate < i && i - candidate <= 0xFFFF && read4(candidate) == Some(v) {
            let max = src.len() - LAST_LITERALS;
            let mut len = 4;
            while i + len < max && src[candidate + len] == src[i + len] {
                len += 1;
            }
            emit(out, &src[anchor..i], Some(((i - candidate) as u16, len)));
            i += len;
            anchor = i;
        } else {
            i += 1;
        }
    }
    emit(out, &src[anchor..], None);
}

fn emit(out: &mut Vec<u8>, literals: &[u8], m: Option<(u16, usize)>) {
    let lit = literals.len();
    let ml = m.map_or(0, |(_, l)| l - 4);
    out.push(((lit.min(15) as u8) << 4) | ml.min(15) as u8);
    if lit >= 15 {
        let mut rest = lit - 15;
        while rest >= 255 {
            out.push(255);
            rest -= 255;
        }
        out.push(rest as u8);
    }
    out.extend_from_slice(literals);
    if let Some((offset, _)) = m {
        out.extend_from_slice(&offset.to_le_bytes());
        if ml >= 15 {
            let mut rest = ml - 15;
            while rest >= 255 {
                out.push(255);
                rest -= 255;
            }
            out.push(rest as u8);
        }
    }
}

// ---- the package ----

/// UUIDs from a seed (splitmix64).
struct Uuids(u64);

impl Uuids {
    fn next(&mut self) -> String {
        let mut word = || {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let (a, c) = (word(), word());
        format!(
            "{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}",
            a >> 32,
            (a >> 16) & 0xFFFF,
            a & 0x0FFF,
            ((c >> 48) & 0x3FFF) | 0x8000,
            c & 0xFFFF_FFFF_FFFF
        )
    }
}

type Zip<'a> = zip::ZipWriter<Cursor<&'a mut Vec<u8>>>;

fn add(zip: &mut Zip<'_>, name: &str, bytes: &[u8], deflate: bool) -> Result<(), String> {
    let opts = zip::write::SimpleFileOptions::default().compression_method(if deflate {
        zip::CompressionMethod::Deflated
    } else {
        zip::CompressionMethod::Stored
    });
    zip.start_file(name, opts).map_err(|e| e.to_string())?;
    zip.write_all(bytes).map_err(|e| e.to_string())
}

/// Straight RGBA made premultiplied.
fn premultiplied(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u32;
            [
                ((p[0] as u32 * a + 127) / 255) as u8,
                ((p[1] as u32 * a + 127) / 255) as u8,
                ((p[2] as u32 * a + 127) / 255) as u8,
                p[3],
            ]
        })
        .collect()
}

/// `px` (`w` × `h`, `bpp` bytes a pixel, top row first) as tiles under `uuid/` (rows from the
/// canvas's foot up), leaving out those all `blank`.
fn write_tiles(
    zip: &mut Zip<'_>,
    uuid: &str,
    px: &[u8],
    (w, h): (u32, u32),
    bpp: usize,
    blank: u8,
) -> Result<(), String> {
    let (w, h, t) = (w as usize, h as usize, TILE as usize);
    for ty in 0..h.div_ceil(t) {
        for tx in 0..w.div_ceil(t) {
            let (tw, th) = (t.min(w - tx * t), t.min(h - ty * t));
            let mut raw = Vec::with_capacity(tw * th * bpp);
            for r in 0..th {
                let row = h - 1 - (ty * t + r);
                let at = (row * w + tx * t) * bpp;
                raw.extend_from_slice(&px[at..at + tw * bpp]);
            }
            if raw.iter().all(|&v| v == blank) {
                continue;
            }
            add(
                zip,
                &format!("{uuid}/{tx}~{ty}.lz4"),
                &lz4_encode(&raw),
                false,
            )?;
        }
    }
    Ok(())
}

/// What is painted: x, y from the foot, width and height (all 0 if nothing).
fn bounds(px: &[u8], w: u32, h: u32, bpp: usize, blank: u8) -> [f64; 4] {
    let (w, h) = (w as usize, h as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (i, p) in px.chunks_exact(bpp).enumerate().take(w * h) {
        if p.iter().any(|&v| v != blank) {
            let (x, y) = (i % w, i / w);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    if x0 == usize::MAX {
        return [0.0; 4];
    }
    [
        x0 as f64,
        (h - 1 - y1) as f64,
        (x1 - x0 + 1) as f64,
        (y1 - y0 + 1) as f64,
    ]
}

/// A layer's record: kind 0 paint, 1 the flattened picture, 2 the selection, 3 a mask.
#[allow(clippy::too_many_arguments)]
fn layer_record(
    b: &mut Builder,
    doc: &Value,
    uuid: &str,
    kind: i64,
    name: Option<&str>,
    bounds: Option<[f64; 4]>,
    l: Option<&WriteLayer>,
    mask: Option<Value>,
    (w, h): (u32, u32),
) -> Value {
    let uuid = b.string(uuid);
    let name = name.map_or_else(Builder::null, |n| b.string(n));
    let rect = b.add(Value::Data(
        bounds
            .unwrap_or_default()
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect(),
    ));
    let identity: Vec<u8> = [
        1.0f64, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]
    .iter()
    .flat_map(|v| v.to_le_bytes())
    .collect();
    let transform = b.add(Value::Data(identity));
    let pdf = b.string("[0, 0, 0, 0, 0, 0]");
    let keys: Vec<Value> = ["flags", "value", "timescale", "epoch"]
        .iter()
        .map(|k| b.string(k))
        .collect();
    let zeros: Vec<Value> = (0..4).map(|_| b.add(Value::Integer(0.into()))).collect();
    let video_time = b.object(
        &["NSDictionary", "NSObject"],
        vec![
            ("NS.keys", Value::Array(keys)),
            ("NS.objects", Value::Array(zeros)),
        ],
    );
    let blend = l.map_or(0, |l| blend_number(&l.blend));
    let int = |v: i64| Value::Integer(v.into());
    b.object(
        &["SilicaLayer", "ValkyrieLayer", "NSObject"],
        vec![
            ("UUID", uuid),
            ("animationHeldLength", int(l.map_or(0, |l| l.held as i64))),
            ("blend", int(older_blends(blend).0)),
            ("bundledImagePath", Builder::null()),
            ("bundledMaskPath", Builder::null()),
            ("bundledVideoPath", Builder::null()),
            ("clipped", Value::Boolean(l.is_some_and(|l| l.clip))),
            ("contentsRect", rect),
            ("contentsRectValid", Value::Boolean(bounds.is_some())),
            ("document", doc.clone()),
            ("extendedBlend", int(older_blends(blend).1)),
            ("extendedBlend2", int(blend)),
            ("hidden", Value::Boolean(l.is_some_and(|l| l.hidden))),
            ("locked", Value::Boolean(false)),
            ("mask", mask.unwrap_or_else(Builder::null)),
            ("name", name),
            (
                "opacity",
                Value::Real(l.map_or(1.0, |l| l.opacity.clamp(0.0, 1.0)) as f64),
            ),
            ("perspectiveAssisted", Value::Boolean(false)),
            ("preserve", Value::Boolean(l.is_some_and(|l| l.alpha_lock))),
            ("private", Value::Boolean(false)),
            ("sizeHeight", int(h as i64)),
            ("sizeWidth", int(w as i64)),
            ("text", Builder::null()),
            ("textPDF", Builder::null()),
            ("textPDFTransform", pdf),
            ("textureSet", Builder::null()),
            ("transform", transform),
            ("type", int(kind)),
            ("version", int(4)),
            ("videoTime", video_time),
        ],
    )
}

fn write_item(
    b: &mut Builder,
    zip: &mut Zip<'_>,
    uuids: &mut Uuids,
    doc: &Value,
    size: (u32, u32),
    item: &WriteItem,
    first: &mut Option<Value>,
) -> Result<Value, String> {
    let (w, h) = size;
    match item {
        WriteItem::Group {
            name,
            opacity,
            hidden,
            held,
            children,
        } => {
            // (top first)
            let mut kids = Vec::new();
            for c in children.iter().rev() {
                kids.push(write_item(b, zip, uuids, doc, size, c, first)?);
            }
            let kids = b.array(kids, true);
            let name = b.string(name);
            Ok(b.object(
                &["SilicaGroup", "ValkyrieGroup", "NSObject"],
                vec![
                    ("animationHeldLength", Value::Integer((*held as i64).into())),
                    ("children", kids),
                    ("document", doc.clone()),
                    ("isClipped", Value::Boolean(false)),
                    ("isCollapsed", Value::Boolean(false)),
                    ("isHidden", Value::Boolean(*hidden)),
                    ("isLocked", Value::Boolean(false)),
                    ("isPrivate", Value::Boolean(false)),
                    ("name", name),
                    ("opacity", Value::Real(opacity.clamp(0.0, 1.0) as f64)),
                ],
            ))
        }
        WriteItem::Layer(l) => {
            if l.rgba.len() != (w * h * 4) as usize {
                return Err(format!("“{}” is the wrong size", l.name));
            }
            let uuid = uuids.next();
            let px = premultiplied(&l.rgba);
            write_tiles(zip, &uuid, &px, size, 4, 0)?;
            let mask = match &l.mask {
                Some(m) if m.len() == (w * h) as usize => {
                    let mu = uuids.next();
                    write_tiles(zip, &mu, m, size, 1, 255)?;
                    Some(layer_record(
                        b,
                        doc,
                        &mu,
                        3,
                        Some("Layer Mask"),
                        Some(bounds(m, w, h, 1, 255)),
                        None,
                        None,
                        size,
                    ))
                }
                _ => None,
            };
            let r = layer_record(
                b,
                doc,
                &uuid,
                0,
                Some(&l.name),
                Some(bounds(&px, w, h, 4, 0)),
                Some(l),
                mask,
                size,
            );
            if first.is_none() {
                *first = Some(r.clone());
            }
            Ok(r)
        }
    }
}

/// The package's bytes.
pub fn write_procreate(d: &WriteDoc) -> Result<Vec<u8>, String> {
    let (w, h) = (d.width, d.height);
    if w == 0 || h == 0 || d.composite.len() != (w * h * 4) as usize {
        return Err("the picture is the wrong size".into());
    }
    let mut bytes = Vec::new();
    let mut zip = zip::ZipWriter::new(Cursor::new(&mut bytes));
    let mut b = Builder::new();
    // (seeded by the time too: two files of one size don't share layer UUIDs)
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_nanos() as u64);
    let mut uuids = Uuids(
        (w as u64 * 0x1_0000_0001) ^ h as u64 ^ d.items.len() as u64 ^ now ^ 0x9E37_79B9_7F4A_7C15,
    );
    let doc = b.reserve();
    let mut items = Vec::new();
    let mut selected = None;
    for it in d.items.iter().rev() {
        items.push(write_item(
            &mut b,
            &mut zip,
            &mut uuids,
            &doc,
            (w, h),
            it,
            &mut selected,
        )?);
    }
    let layers = b.array(items.clone(), true);
    let unwrapped = b.array(items, false);
    let cu = uuids.next();
    write_tiles(&mut zip, &cu, &premultiplied(&d.composite), (w, h), 4, 0)?;
    let composite = layer_record(&mut b, &doc, &cu, 1, None, None, None, None, (w, h));
    let mu = uuids.next();
    let mask = layer_record(
        &mut b,
        &doc,
        &mu,
        2,
        None,
        Some([0.0; 4]),
        None,
        None,
        (w, h),
    );
    let saved = b.array(Vec::new(), true);
    let [r, g, bl] = d.background;
    let background = b.add(Value::Data(
        [r, g, bl, 1.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect(),
    ));
    // (its hue, saturation and brightness too, as Procreate writes it)
    let hsba = {
        let max = r.max(g).max(bl);
        let dlt = max - r.min(g).min(bl);
        let hue = if dlt <= 0.0 {
            0.0
        } else if max == r {
            ((g - bl) / dlt).rem_euclid(6.0) / 6.0
        } else if max == g {
            ((bl - r) / dlt + 2.0) / 6.0
        } else {
            ((r - g) / dlt + 4.0) / 6.0
        };
        let sat = if max <= 0.0 { 0.0 } else { dlt / max };
        b.add(Value::Data(
            [hue, sat, max, 1.0]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect(),
        ))
    };
    // the colour profile (sRGB), as Procreate always writes it
    let icc_name = b.string("sRGB IEC61966-2.1");
    let profile = b.object(
        &["ValkyrieColorProfile", "NSObject"],
        vec![
            ("SiColorProfileArchiveICCNameKey", icc_name),
            (
                "SiColorProfileArchiveICCDataKey",
                Value::Data(crate::Space::Srgb.icc().to_vec()),
            ),
        ],
    );
    let a = d.animation.unwrap_or(WriteAnimation {
        fps: 15,
        onion_frames: 1,
        onion_opacity: 0.5,
        playback: 1,
    });
    let animation = b.object(
        &["ValkyrieDocumentAnimation", "NSObject"],
        vec![
            (
                "animationMode",
                Value::Integer((d.animation.is_some() as i64).into()),
            ),
            ("frameRate", Value::Integer((a.fps as i64).into())),
            (
                "onionSkinCount",
                Value::Integer((a.onion_frames as i64).into()),
            ),
            ("onionSkinOpacity", Value::Real(a.onion_opacity as f64)),
            ("playbackDirection", Value::Integer(0.into())),
            ("playbackMode", Value::Integer(a.playback.into())),
            ("primaryMixed", Value::Boolean(false)),
        ],
    );
    let size = b.string(&format!("{{{w}, {h}}}"));
    let name = b.string(&d.name);
    let selected = selected.unwrap_or_else(Builder::null);
    let int = |v: i64| Value::Integer(v.into());
    b.fill(
        &doc,
        &["SilicaDocument", "ValkyrieDocument", "NSObject"],
        vec![
            ("SilicaDocumentArchiveDPIKey", Value::Real(d.dpi)),
            ("SilicaDocumentArchiveUnitKey", int(0)),
            ("SilicaDocumentTrackedTimeKey", Value::Real(0.0)),
            ("SilicaDocumentVideoPurgedKey", Value::Boolean(false)),
            ("animation", animation),
            ("authorName", Builder::null()),
            ("backgroundColor", background),
            ("backgroundColorHSBA", hsba),
            ("colorProfile", profile),
            ("backgroundHidden", Value::Boolean(d.background_hidden)),
            ("composite", composite),
            ("drawingguide", Builder::null()),
            ("featureSet", int(1)),
            ("flippedHorizontally", Value::Boolean(false)),
            ("flippedVertically", Value::Boolean(false)),
            ("isFirstItemAnimationForeground", Value::Boolean(false)),
            ("isLastItemAnimationBackground", Value::Boolean(false)),
            ("layers", layers),
            ("legacyBehaviour", int(1)),
            ("mask", mask),
            ("name", name),
            ("orientation", int(1)),
            ("primaryItem", selected.clone()),
            ("selectedLayer", selected),
            ("selectedSamplerLayer", Builder::null()),
            ("size", size),
            ("solo", Builder::null()),
            ("strokeCount", int(0)),
            ("tileSize", int(TILE as i64)),
            ("unwrappedLayers", unwrapped),
            ("userSavedSelectionMasks", saved),
            ("version", int(2)),
            ("videoEnabled", Value::Boolean(false)),
        ],
    );
    let archive = b.finish(doc)?;
    add(&mut zip, "Document.archive", &archive, true)?;
    if !d.thumbnail_png.is_empty() {
        add(&mut zip, "QuickLook/Thumbnail.png", &d.thumbnail_png, false)?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(name: &str, w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> WriteLayer {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend(f(x, y));
            }
        }
        WriteLayer {
            name: name.into(),
            rgba,
            opacity: 1.0,
            blend: "normal".into(),
            ..Default::default()
        }
    }

    #[test]
    fn lz4_packs_and_the_reader_unpacks() {
        let data: Vec<u8> = (0..300_000u32).map(|i| ((i / 7) % 251) as u8).collect();
        let packed = lz4_encode(&data);
        assert!(packed.len() < data.len() / 3);
        let back = crate::procreate_read::apple_lz4_for_tests(&packed, data.len()).unwrap();
        assert_eq!(back, data);
    }

    /// A document written reads back with the layers, their order, names, opacity, blend,
    /// visibility, clipping, masks and groups, and the pixels (not on a tile edge: 300 × 200
    /// is two tiles across, one down).
    #[test]
    fn a_written_file_reads_back() {
        let (w, h) = (300u32, 200u32);
        let mut base = layer("Paper", w, h, |_, _| [250, 240, 230, 255]);
        base.opacity = 0.9;
        let mut red = layer("Red", w, h, |x, y| {
            if x > 20 && x < 280 && y < 60 {
                [220, 30, 40, 255]
            } else {
                [0, 0, 0, 0]
            }
        });
        red.blend = "multiply".into();
        red.mask = Some(
            (0..w * h)
                .map(|i| if i % w < 150 { 255 } else { 0 })
                .collect(),
        );
        let mut clip = layer("Shade", w, h, |x, _| {
            [10, 20, 30, if x % 2 == 0 { 128 } else { 0 }]
        });
        clip.clip = true;
        clip.hidden = true;
        clip.blend = "darken".into();
        let doc = WriteDoc {
            width: w,
            height: h,
            dpi: 300.0,
            name: "Round trip".into(),
            items: vec![
                WriteItem::Layer(base),
                WriteItem::Group {
                    name: "Ink".into(),
                    opacity: 0.5,
                    hidden: false,
                    held: 0,
                    children: vec![WriteItem::Layer(red), WriteItem::Layer(clip)],
                },
            ],
            composite: vec![255; (w * h * 4) as usize],
            thumbnail_png: Vec::new(),
            background: [1.0, 1.0, 1.0],
            background_hidden: true,
            animation: None,
        };
        let bytes = write_procreate(&doc).unwrap();
        let r = crate::procreate_read::read_procreate(&bytes).unwrap();
        assert_eq!((r.width, r.height), (w, h));
        assert_eq!(r.dpi, Some(300.0));
        let names: Vec<&str> = r.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Background", "Paper", "Red", "Shade"]);
        assert!(!r.layers[0].visible, "the background hidden");
        let paper = &r.layers[1];
        assert!((paper.opacity - 0.9).abs() < 1e-4);
        assert_eq!(&paper.rgba[..4], &[250, 240, 230, 255]);
        let red = &r.layers[2];
        assert_eq!(red.blend, "multiply");
        let at = |l: &crate::psd_read::ReadLayer, x: u32, y: u32| {
            l.rgba[((y * w + x) * 4) as usize..][..4].to_vec()
        };
        assert_eq!(at(red, 100, 30), [220, 30, 40, 255]);
        assert_eq!(at(red, 290, 30)[3], 0);
        assert_eq!(at(red, 100, 150)[3], 0, "upright, not flipped");
        let m = red.mask.as_ref().expect("its mask");
        assert_eq!((m[10], m[200]), (255, 0));
        let shade = &r.layers[3];
        assert!(shade.clip && !shade.visible);
        assert_eq!(shade.blend, "darken");
        // straight colour back from premultiplied, within a level
        let s = at(shade, 0, 0);
        assert_eq!(s[3], 128);
        assert!(
            (s[0] as i32 - 10).abs() <= 2 && (s[2] as i32 - 30).abs() <= 2,
            "{s:?}"
        );
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].name, "Ink");
        assert!((r.groups[0].opacity - 0.5).abs() < 1e-4);
        assert_eq!((red.group, shade.group, paper.group), (1, 1, 0));
    }

    /// An animation: frames red, green, blue held 1, 2, 1 read back as those frames, each
    /// showing its own layer (the background colour layer in none of them).
    #[test]
    fn an_animations_frames_read_back_as_themselves() {
        let (w, h) = (64u32, 48u32);
        let frame = |name: &str, c: [u8; 4], held: u32| WriteItem::Group {
            name: name.into(),
            opacity: 1.0,
            hidden: false,
            held,
            children: vec![WriteItem::Layer(layer(name, w, h, move |_, _| c))],
        };
        let doc = WriteDoc {
            width: w,
            height: h,
            dpi: 132.0,
            name: "Blink".into(),
            items: vec![
                frame("a1", [255, 0, 0, 255], 0),
                frame("a2", [0, 255, 0, 255], 1),
                frame("a3", [0, 0, 255, 255], 0),
            ],
            composite: vec![255; (w * h * 4) as usize],
            thumbnail_png: Vec::new(),
            background: [1.0, 1.0, 1.0],
            background_hidden: false,
            animation: Some(WriteAnimation {
                fps: 8,
                onion_frames: 1,
                onion_opacity: 0.5,
                playback: 1,
            }),
        };
        let r = crate::procreate_read::read_procreate(&write_procreate(&doc).unwrap()).unwrap();
        let names: Vec<&str> = r.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Background", "a1", "a2", "a3"]);
        let a = r.animation.expect("an animation");
        assert_eq!(a.fps, 8);
        assert_eq!(a.frames, vec![(vec![1], 1), (vec![2], 2), (vec![3], 1)]);
        for (k, want) in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
            .iter()
            .enumerate()
        {
            let l = &r.layers[a.frames[k].0[0]];
            assert_eq!(&l.rgba[..4], want, "frame {k} shows its own colour");
        }
    }
}
