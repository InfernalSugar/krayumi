//! Reading Aseprite files (.aseprite / .ase) into a timeline: the frames with their
//! durations, the layers (and their groups) with each frame's cel, linked cels shared, the
//! tags, the palette and the slices. Written from Aseprite's published file specification
//! (docs/ase-file-specs.md in github.com/aseprite/aseprite), not from Aseprite's code.
//!
//! Every pixel mode comes in as RGBA (indexed through the palette, its transparent index
//! clear except on the background; grey as grey). Tilemap layers come in as the pixels
//! their tiles make. Each cel's own opacity is put into its pixels.

use super::psd_read::{ReadGroup, SIDE_MAX};

type R<T> = Result<T, String>;

/// A layer (never a group: groups are in [`ReadAseprite::groups`]).
#[derive(Debug, Clone, PartialEq)]
pub struct AseLayer {
    pub name: String,
    /// 0–1
    pub opacity: f32,
    /// the canvas's blend names
    pub blend: String,
    pub visible: bool,
    /// its group: 1-based index into `groups` (0: none)
    pub group: usize,
}

/// A tag: a named run of frames (0-based, inclusive) and how it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct AseTag {
    pub name: String,
    pub from: u32,
    pub to: u32,
    /// "forward", "reverse", "ping-pong" or "ping-pong-reverse"
    pub direction: String,
}

/// A slice: a name and where it is from each key's frame on (x, y, w, h).
#[derive(Debug, Clone, PartialEq)]
pub struct AseSlice {
    pub name: String,
    pub keys: Vec<(u32, [i64; 4])>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadAseprite {
    pub width: u32,
    pub height: u32,
    /// bottom → top
    pub layers: Vec<AseLayer>,
    pub groups: Vec<ReadGroup>,
    /// each frame's duration, milliseconds
    pub durations: Vec<u32>,
    /// `cels[layer][frame]`: the picture shown (index into `pictures`), if any; linked
    /// cels share one
    pub cels: Vec<Vec<Option<usize>>>,
    /// canvas-sized straight RGBA
    pub pictures: Vec<Vec<u8>>,
    pub tags: Vec<AseTag>,
    /// the palette: each colour and its name (if it has one)
    pub palette: Vec<([u8; 4], String)>,
    pub slices: Vec<AseSlice>,
    /// what didn't come in as it was, in plain words
    pub notes: Vec<String>,
}

/// The most canvas-sized pictures a file may unpack to, all told, in bytes.
const BYTES_MAX: usize = 3 << 30;

fn blend_of(n: u16) -> Option<&'static str> {
    Some(match n {
        0 => "normal",
        1 => "multiply",
        2 => "screen",
        3 => "overlay",
        4 => "darken",
        5 => "lighten",
        6 => "color-dodge",
        7 => "color-burn",
        8 => "hard-light",
        9 => "soft-light",
        10 => "difference",
        11 => "exclusion",
        12 => "hue",
        13 => "saturation",
        14 => "color",
        15 => "luminosity",
        16 => "add",
        17 => "subtract",
        18 => "divide",
        _ => return None,
    })
}

/// Reading little-endian values from a slice.
struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Rd<'a> {
    fn new(b: &'a [u8]) -> Self {
        Rd { b, at: 0 }
    }
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let s = self
            .b
            .get(self.at..self.at.checked_add(n).ok_or("the file ends early")?)
            .ok_or("the file ends early")?;
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> R<u16> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn i16(&mut self) -> R<i16> {
        Ok(self.u16()? as i16)
    }
    fn u32(&mut self) -> R<u32> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn i32(&mut self) -> R<i32> {
        Ok(self.u32()? as i32)
    }
    fn skip(&mut self, n: usize) -> R<()> {
        self.take(n).map(|_| ())
    }
    fn string(&mut self) -> R<String> {
        let n = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn rest(&mut self) -> &'a [u8] {
        let s = &self.b[self.at.min(self.b.len())..];
        self.at = self.b.len();
        s
    }
}

/// zlib, at most `limit` bytes out.
fn inflate(b: &[u8], limit: usize) -> R<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(b, limit)
        .map_err(|_| "a cel's pixels won't unpack".to_string())
}

/// A layer as the file lists it (groups included), before groups are split off.
struct RawLayer {
    name: String,
    group: bool,
    tilemap: Option<u32>,
    level: u16,
    flags: u16,
    blend: u16,
    opacity: u8,
}

/// A cel as read: its layer, frame, place, opacity and what it holds.
struct RawCel {
    layer: usize,
    frame: usize,
    x: i32,
    y: i32,
    opacity: u8,
    z: i16,
    body: CelBody,
}

enum CelBody {
    /// pixels in the file's mode: w, h, bytes
    Image(u32, u32, Vec<u8>),
    /// the cel of the same layer on this frame
    Linked(usize),
    /// tiles: w, h (in tiles), bits a tile, its id mask, then each tile's value
    Tiles(u32, u32, u32, Vec<u32>),
}

struct Tileset {
    id: u32,
    w: u32,
    h: u32,
    /// all its tiles one under another, in the file's pixel mode
    px: Vec<u8>,
    count: u32,
}

/// Reads an Aseprite file.
pub fn read_aseprite(data: &[u8]) -> R<ReadAseprite> {
    let mut r = Rd::new(data);
    let _size = r.u32()?;
    if r.u16()? != 0xA5E0 {
        return Err("not an Aseprite file".into());
    }
    let frames = r.u16()? as usize;
    let width = r.u16()? as u32;
    let height = r.u16()? as u32;
    let depth = r.u16()?;
    let flags = r.u32()?;
    let _speed = r.u16()?;
    r.skip(8)?;
    let transparent = r.u8()?;
    r.skip(3)?;
    let _colours = r.u16()?;
    let (pw, ph) = (r.u8()?, r.u8()?);
    r.skip(128 - r.at)?;
    if width == 0 || height == 0 || width > SIDE_MAX || height > SIDE_MAX {
        return Err(format!(
            "a canvas of {width} × {height} (the most is {SIDE_MAX} a side)"
        ));
    }
    let bpp = match depth {
        32 => 4,
        16 => 2,
        8 => 1,
        _ => return Err(format!("a colour depth of {depth} bits")),
    };
    if frames == 0 {
        return Err("an Aseprite file with no frames".into());
    }
    let opacity_valid = flags & 1 != 0;

    let mut notes = Vec::new();
    let mut layers: Vec<RawLayer> = Vec::new();
    let mut cels: Vec<RawCel> = Vec::new();
    let mut durations = Vec::with_capacity(frames);
    let mut tags = Vec::new();
    let mut palette: Vec<([u8; 4], String)> = Vec::new();
    let mut new_palette = false;
    let mut slices = Vec::new();
    let mut tilesets: Vec<Tileset> = Vec::new();

    for f in 0..frames {
        let start = r.at;
        let bytes = r.u32()? as usize;
        if r.u16()? != 0xF1FA {
            return Err("a damaged Aseprite frame".into());
        }
        let old = r.u16()? as usize;
        durations.push(r.u16()? as u32);
        r.skip(2)?;
        let new = r.u32()? as usize;
        let chunks = if new == 0 { old } else { new };
        let end = start.checked_add(bytes).ok_or("a damaged Aseprite frame")?;
        if end > data.len() || bytes < 16 {
            return Err("an Aseprite frame that runs past the end".into());
        }
        for _ in 0..chunks {
            let cstart = r.at;
            let csize = r.u32()? as usize;
            let kind = r.u16()?;
            if csize < 6 || cstart + csize > end {
                return Err("a damaged Aseprite chunk".into());
            }
            let mut c = Rd::new(&data[cstart + 6..cstart + csize]);
            match kind {
                0x2004 => {
                    let lflags = c.u16()?;
                    let ltype = c.u16()?;
                    let level = c.u16()?;
                    c.skip(4)?;
                    let blend = c.u16()?;
                    let opacity = c.u8()?;
                    c.skip(3)?;
                    let name = c.string()?;
                    let tilemap = if ltype == 2 { Some(c.u32()?) } else { None };
                    layers.push(RawLayer {
                        name,
                        group: ltype == 1,
                        tilemap,
                        level,
                        flags: lflags,
                        blend,
                        opacity,
                    });
                }
                0x2005 => {
                    let layer = c.u16()? as usize;
                    let x = c.i16()? as i32;
                    let y = c.i16()? as i32;
                    let opacity = c.u8()?;
                    let ctype = c.u16()?;
                    let z = c.i16()?;
                    c.skip(5)?;
                    let body = match ctype {
                        0 | 2 => {
                            let (w, h) = (c.u16()? as u32, c.u16()? as u32);
                            let n = (w as usize * h as usize)
                                .checked_mul(bpp)
                                .ok_or("a cel too large")?;
                            let px = if ctype == 0 {
                                c.take(n)?.to_vec()
                            } else {
                                inflate(c.rest(), n)?
                            };
                            if px.len() != n {
                                return Err("a cel of the wrong size".into());
                            }
                            CelBody::Image(w, h, px)
                        }
                        1 => CelBody::Linked(c.u16()? as usize),
                        3 => {
                            let (w, h) = (c.u16()? as u32, c.u16()? as u32);
                            let bits = c.u16()? as u32;
                            let mask = c.u32()?;
                            c.skip(12 + 10)?;
                            let n = w as usize * h as usize;
                            let per = (bits as usize).div_ceil(8).max(1);
                            let raw = inflate(c.rest(), n * per)?;
                            if raw.len() != n * per {
                                return Err("a tilemap of the wrong size".into());
                            }
                            let tiles = raw
                                .chunks_exact(per)
                                .map(|t| {
                                    let mut v = 0u32;
                                    for (i, &b) in t.iter().enumerate().take(4) {
                                        v |= (b as u32) << (8 * i);
                                    }
                                    v
                                })
                                .collect();
                            CelBody::Tiles(w, h, mask, tiles)
                        }
                        _ => continue,
                    };
                    cels.push(RawCel {
                        layer,
                        frame: f,
                        x,
                        y,
                        opacity,
                        z,
                        body,
                    });
                }
                0x2019 => {
                    let size = c.u32()? as usize;
                    let first = c.u32()? as usize;
                    let last = c.u32()? as usize;
                    c.skip(8)?;
                    if last < first || last >= 65536 {
                        return Err("a damaged palette".into());
                    }
                    if palette.len() < size.min(65536) {
                        palette.resize(size.min(65536), ([0, 0, 0, 255], String::new()));
                    }
                    for i in first..=last {
                        let pf = c.u16()?;
                        let rgba = [c.u8()?, c.u8()?, c.u8()?, c.u8()?];
                        let name = if pf & 1 != 0 {
                            c.string()?
                        } else {
                            String::new()
                        };
                        if i >= palette.len() {
                            palette.resize(i + 1, ([0, 0, 0, 255], String::new()));
                        }
                        palette[i] = (rgba, name);
                    }
                    new_palette = true;
                }
                0x0004 | 0x0011 if !new_palette => {
                    let packets = c.u16()?;
                    let mut i = 0usize;
                    for _ in 0..packets {
                        i += c.u8()? as usize;
                        let n = match c.u8()? {
                            0 => 256,
                            n => n as usize,
                        };
                        for _ in 0..n {
                            let mut rgb = [c.u8()?, c.u8()?, c.u8()?];
                            if kind == 0x0011 {
                                rgb = rgb.map(|v| ((v as u32 * 255 + 31) / 63).min(255) as u8);
                            }
                            if i >= palette.len() {
                                palette.resize(i + 1, ([0, 0, 0, 255], String::new()));
                            }
                            palette[i] = ([rgb[0], rgb[1], rgb[2], 255], String::new());
                            i += 1;
                        }
                    }
                }
                0x2018 => {
                    let n = c.u16()?;
                    c.skip(8)?;
                    for _ in 0..n {
                        let from = c.u16()? as u32;
                        let to = c.u16()? as u32;
                        let dir = c.u8()?;
                        c.skip(2 + 6 + 3 + 1)?;
                        let name = c.string()?;
                        tags.push(AseTag {
                            name,
                            from,
                            to: to.max(from),
                            direction: match dir {
                                1 => "reverse",
                                2 => "ping-pong",
                                3 => "ping-pong-reverse",
                                _ => "forward",
                            }
                            .into(),
                        });
                    }
                }
                0x2022 => {
                    let n = c.u32()?;
                    let sflags = c.u32()?;
                    c.skip(4)?;
                    let name = c.string()?;
                    let mut keys = Vec::new();
                    for _ in 0..n.min(65536) {
                        let frame = c.u32()?;
                        let (x, y) = (c.i32()? as i64, c.i32()? as i64);
                        let (w, h) = (c.u32()? as i64, c.u32()? as i64);
                        if sflags & 1 != 0 {
                            c.skip(16)?;
                        }
                        if sflags & 2 != 0 {
                            c.skip(8)?;
                        }
                        keys.push((frame, [x, y, w, h]));
                    }
                    slices.push(AseSlice { name, keys });
                }
                0x2023 => {
                    let id = c.u32()?;
                    let tflags = c.u32()?;
                    let count = c.u32()?;
                    let (w, h) = (c.u16()? as u32, c.u16()? as u32);
                    c.skip(2 + 14)?;
                    let _name = c.string()?;
                    if tflags & 1 != 0 {
                        c.skip(8)?;
                    }
                    if tflags & 2 != 0 {
                        let len = c.u32()? as usize;
                        let n = (w as usize * h as usize)
                            .checked_mul(count as usize)
                            .and_then(|n| n.checked_mul(bpp))
                            .filter(|&n| n <= 1 << 28)
                            .ok_or("a tileset too large")?;
                        let px = inflate(c.take(len)?, n)?;
                        if px.len() == n {
                            tilesets.push(Tileset {
                                id,
                                w,
                                h,
                                px,
                                count,
                            });
                        }
                    }
                }
                _ => {}
            }
            r.at = cstart + csize;
        }
        r.at = end;
    }

    // the layers: groups split off (each layer's group is the last group above it in the
    // list with a lower child level)
    let mut out_layers = Vec::new();
    let mut groups: Vec<ReadGroup> = Vec::new();
    // file layer index → our layer index
    let mut index_of = vec![None; layers.len()];
    // open groups by level: (level, group index 1-based)
    let mut open: Vec<(u16, usize)> = Vec::new();
    let mut reference = false;
    for (i, l) in layers.iter().enumerate() {
        while open.last().is_some_and(|&(lv, _)| lv >= l.level) {
            open.pop();
        }
        let parent = open.last().map_or(0, |&(_, g)| g);
        let opacity = if opacity_valid {
            l.opacity as f32 / 255.0
        } else {
            1.0
        };
        let blend = blend_of(l.blend).unwrap_or("normal");
        if l.group {
            // (Aseprite before 1.3 kept no opacity for groups: 0 there means "as it is")
            let opacity = if l.opacity == 0 { 1.0 } else { opacity };
            groups.push(ReadGroup {
                name: l.name.clone(),
                opacity,
                visible: l.flags & 1 != 0,
                parent,
                // (normal: its layers blend on their own, as they always did)
                blend: (l.blend != 0).then(|| blend.to_string()),
            });
            open.push((l.level, groups.len()));
            continue;
        }
        // (a reference layer: shown in Aseprite, never in its exports)
        let is_ref = l.flags & 64 != 0;
        reference |= is_ref;
        index_of[i] = Some(out_layers.len());
        out_layers.push(AseLayer {
            name: l.name.clone(),
            opacity,
            blend: blend.into(),
            visible: l.flags & 1 != 0 && !is_ref,
            group: parent,
        });
    }
    if reference {
        notes.push("Reference layers came in hidden.".into());
    }

    // the cels as canvas-sized pictures
    let (w, h) = (width as usize, height as usize);
    let canvas = w * h * 4;
    let mut budget = BYTES_MAX;
    let mut pictures: Vec<Vec<u8>> = Vec::new();
    let mut grid = vec![vec![None; frames]; out_layers.len()];
    let colour = |px: &[u8], background: bool| -> [u8; 4] {
        match bpp {
            4 => [px[0], px[1], px[2], px[3]],
            2 => [px[0], px[0], px[0], px[1]],
            _ => {
                let i = px[0];
                if i == transparent && !background {
                    [0, 0, 0, 0]
                } else {
                    palette.get(i as usize).map_or([0, 0, 0, 0], |c| c.0)
                }
            }
        }
    };
    let mut flips = false;
    let mut z_order = false;
    let mut links = Vec::new();
    for c in &cels {
        let Some(li) = layers.get(c.layer).and_then(|_| index_of[c.layer]) else {
            continue;
        };
        if c.frame >= frames {
            continue;
        }
        z_order |= c.z != 0;
        let background = layers[c.layer].flags & 8 != 0;
        let (cw, ch, px): (u32, u32, std::borrow::Cow<[u8]>) = match &c.body {
            CelBody::Linked(to) => {
                links.push((li, c.frame, *to));
                continue;
            }
            CelBody::Image(cw, ch, px) => (*cw, *ch, px.into()),
            CelBody::Tiles(tw, th, mask, tiles) => {
                let Some(ts) = layers[c.layer]
                    .tilemap
                    .and_then(|id| tilesets.iter().find(|t| t.id == id))
                else {
                    continue;
                };
                let (pw, ph) = (tw * ts.w, th * ts.h);
                let n = (pw as usize * ph as usize)
                    .checked_mul(bpp)
                    .filter(|&n| n <= 1 << 28)
                    .ok_or("a tilemap too large")?;
                let mut out = vec![0u8; n];
                let tile_bytes = (ts.w * ts.h) as usize * bpp;
                for ty in 0..*th {
                    for tx in 0..*tw {
                        let v = tiles[(ty * tw + tx) as usize];
                        flips |= v & !mask != 0;
                        let id = (v & mask) as usize;
                        if id == 0 || id >= ts.count as usize {
                            continue;
                        }
                        let src = &ts.px[id * tile_bytes..(id + 1) * tile_bytes];
                        for y in 0..ts.h as usize {
                            let row = (ty as usize * ts.h as usize + y) * pw as usize
                                + tx as usize * ts.w as usize;
                            let s = y * ts.w as usize * bpp;
                            out[row * bpp..(row + ts.w as usize) * bpp]
                                .copy_from_slice(&src[s..s + ts.w as usize * bpp]);
                        }
                    }
                }
                (pw, ph, out.into())
            }
        };
        budget = budget
            .checked_sub(canvas)
            .ok_or("too many frames to open")?;
        let mut pic = vec![0u8; canvas];
        let k = c.opacity as u32;
        for y in 0..ch as usize {
            let cy = c.y as i64 + y as i64;
            if cy < 0 || cy >= h as i64 {
                continue;
            }
            for x in 0..cw as usize {
                let cx = c.x as i64 + x as i64;
                if cx < 0 || cx >= w as i64 {
                    continue;
                }
                let s = (y * cw as usize + x) * bpp;
                let mut p = colour(&px[s..s + bpp], background);
                p[3] = ((p[3] as u32 * k + 127) / 255) as u8;
                let d = (cy as usize * w + cx as usize) * 4;
                pic[d..d + 4].copy_from_slice(&p);
            }
        }
        grid[li][c.frame] = Some(pictures.len());
        pictures.push(pic);
    }
    for (li, f, to) in links {
        if let Some(&p) = grid[li].get(to) {
            grid[li][f] = p;
        }
    }
    if flips {
        notes.push("Flipped and turned tiles came in unflipped.".into());
    }
    if z_order {
        notes.push("Cels moved above or below other layers came in on their own layer.".into());
    }
    if pw != ph && pw != 0 && ph != 0 {
        notes.push(format!(
            "Its pixels aren't square ({pw}:{ph}): they came in square."
        ));
    }
    Ok(ReadAseprite {
        width,
        height,
        layers: out_layers,
        groups,
        durations,
        cels: grid,
        pictures,
        tags,
        palette,
        slices,
        notes,
    })
}

impl ReadAseprite {
    /// A frame as one picture: the shown layers' cels put together (normal blending only,
    /// for tests and previews).
    pub fn flattened(&self, frame: usize) -> Vec<u8> {
        let n = (self.width * self.height) as usize;
        let mut acc = vec![0f32; n * 4];
        // (a layer's groups' opacity, 0 when one's hidden)
        let through = |mut g: usize| {
            let mut k = 1.0;
            while g > 0 {
                let gr = &self.groups[g - 1];
                if !gr.visible {
                    return 0.0;
                }
                k *= gr.opacity;
                g = gr.parent;
            }
            k
        };
        for (li, l) in self.layers.iter().enumerate() {
            let k = through(l.group);
            if !l.visible || k == 0.0 {
                continue;
            }
            let Some(p) = self.cels[li].get(frame).copied().flatten() else {
                continue;
            };
            let px = &self.pictures[p];
            for i in 0..n {
                let a = px[i * 4 + 3] as f32 / 255.0 * l.opacity * k;
                for c in 0..3 {
                    let d = acc[i * 4 + c] * acc[i * 4 + 3] * (1.0 - a)
                        + px[i * 4 + c] as f32 / 255.0 * a;
                    let out_a = acc[i * 4 + 3] * (1.0 - a) + a;
                    acc[i * 4 + c] = if out_a > 0.0 { d / out_a } else { 0.0 };
                }
                acc[i * 4 + 3] = acc[i * 4 + 3] * (1.0 - a) + a;
            }
        }
        acc.iter().map(|v| (v * 255.0).round() as u8).collect()
    }
}

/// A small Aseprite file made here (Help's live preview of opening one): a 16 × 16 ball
/// bouncing on the ground over four frames, the ground one cel linked through all of
/// them, the last frame held twice as long, and a "Bounce" tag over every frame.
pub fn demo_sprite() -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: u16, body: &[u8]) {
        out.extend((body.len() as u32 + 6).to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(body);
    }
    fn name(out: &mut Vec<u8>, s: &str) {
        out.extend((s.len() as u16).to_le_bytes());
        out.extend(s.as_bytes());
    }
    fn layer(n: &str) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(3u16.to_le_bytes()); // visible, editable
        b.extend([0u8; 8]); // a normal layer, level 0, default size
        b.extend(0u16.to_le_bytes()); // normal
        b.push(255);
        b.extend([0u8; 3]);
        name(&mut b, n);
        b
    }
    fn cel(layer: u16, x: i16, y: i16, w: u16, h: u16, px: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(layer.to_le_bytes());
        b.extend(x.to_le_bytes());
        b.extend(y.to_le_bytes());
        b.push(255);
        b.extend(0u16.to_le_bytes()); // raw pixels
        b.extend([0u8; 7]);
        b.extend(w.to_le_bytes());
        b.extend(h.to_le_bytes());
        b.extend(px);
        b
    }
    let ground: Vec<u8> = (0..16 * 3)
        .flat_map(|i| {
            if i < 16 {
                [0x2f, 0x6b, 0x3a, 255]
            } else {
                [0x4a, 0x8f, 0x4e, 255]
            }
        })
        .collect();
    let ball: Vec<u8> = (0..36)
        .flat_map(|i| {
            let (x, y) = (i % 6, i / 6);
            let corner = (x == 0 || x == 5) && (y == 0 || y == 5);
            match (corner, x + y < 4) {
                (true, _) => [0, 0, 0, 0],
                (false, true) => [0xf2, 0x8a, 0x6a, 255],
                (false, false) => [0xe8, 0x49, 0x2f, 255],
            }
        })
        .collect();
    let heights: [i16; 4] = [1, 4, 7, 7];
    let durations: [u16; 4] = [100, 100, 100, 200];
    let mut frames = Vec::new();
    for f in 0..4 {
        let mut chunks = Vec::new();
        let mut n = 0u32;
        if f == 0 {
            chunk(&mut chunks, 0x2004, &layer("Ground"));
            chunk(&mut chunks, 0x2004, &layer("Ball"));
            let mut tags = Vec::new();
            tags.extend(1u16.to_le_bytes());
            tags.extend([0u8; 8]);
            tags.extend(0u16.to_le_bytes());
            tags.extend(3u16.to_le_bytes());
            tags.push(2); // ping-pong
            tags.extend([0u8; 12]);
            name(&mut tags, "Bounce");
            chunk(&mut chunks, 0x2018, &tags);
            chunk(&mut chunks, 0x2005, &cel(0, 0, 13, 16, 3, &ground));
            n += 4;
        } else {
            let mut b = cel(0, 0, 0, 0, 0, &[]);
            b.truncate(16);
            b[7] = 1; // linked
            b.extend(0u16.to_le_bytes());
            chunk(&mut chunks, 0x2005, &b);
            n += 1;
        }
        chunk(&mut chunks, 0x2005, &cel(1, 5, heights[f], 6, 6, &ball));
        n += 1;
        let mut fr = Vec::new();
        fr.extend((chunks.len() as u32 + 16).to_le_bytes());
        fr.extend(0xF1FAu16.to_le_bytes());
        fr.extend((n as u16).to_le_bytes());
        fr.extend(durations[f].to_le_bytes());
        fr.extend([0u8; 2]);
        fr.extend(n.to_le_bytes());
        fr.extend(chunks);
        frames.extend(fr);
    }
    let mut out = Vec::new();
    out.extend((128 + frames.len() as u32).to_le_bytes());
    out.extend(0xA5E0u16.to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(1u32.to_le_bytes());
    out.extend(100u16.to_le_bytes());
    out.extend([0u8; 8]);
    out.extend([0u8; 4]); // transparent index, reserved
    out.extend(0u16.to_le_bytes());
    out.extend([1u8, 1]);
    out.resize(128, 0);
    out.extend(frames);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str) -> ReadAseprite {
        let b = std::fs::read(format!(
            "{}/tests/aseprite/{name}.aseprite",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        read_aseprite(&b).unwrap()
    }

    fn png(name: &str) -> (u32, u32, Vec<u8>) {
        let f = std::fs::File::open(format!(
            "{}/tests/aseprite/{name}.png",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let mut d = png::Decoder::new(std::io::BufReader::new(f));
        d.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
        let mut r = d.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        let px = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::GrayscaleAlpha => buf
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Rgb => buf
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            c => panic!("{c:?}"),
        };
        (info.width, info.height, px)
    }

    /// Whether a frame matches Aseprite's own picture of it (clear pixels compare as clear,
    /// whatever their colour; 2 levels of rounding allowed).
    fn same(a: &[u8], b: &[u8]) -> bool {
        assert!(
            b.as_chunks::<4>().0.iter().any(|p| p[3] != 0),
            "an empty reference picture"
        );
        a.len() == b.len()
            && a.as_chunks::<4>()
                .0
                .iter()
                .zip(b.as_chunks::<4>().0.iter())
                .all(|(p, q)| {
                    if p[3] == 0 && q[3] == 0 {
                        return true;
                    }
                    p.iter().zip(q).all(|(x, y)| x.abs_diff(*y) <= 2)
                })
    }

    #[test]
    fn layers_tags_and_frames_match_aseprites_pictures() {
        let f = read("layers_and_tags");
        assert_eq!((f.width, f.height), (16, 16));
        assert_eq!(f.durations.len(), 4);
        assert_eq!(f.tags.len(), 3);
        for k in 0..4 {
            let (_, _, want) = png(&format!("layers_and_tags_0{}", k + 1));
            assert!(same(&f.flattened(k), &want), "frame {k}");
        }
    }

    #[test]
    fn linked_cels_share_one_picture() {
        let f = read("linked_cels");
        assert_eq!(f.durations.len(), 3);
        for k in 0..3 {
            let (_, _, want) = png(&format!("linked_cels_0{}", k + 1));
            assert!(same(&f.flattened(k), &want), "frame {k}");
        }
        // some layer shows the same picture on two frames
        assert!(f.cels.iter().any(|row| {
            let ps: Vec<usize> = row.iter().flatten().copied().collect();
            ps.len() > 1 && ps.windows(2).any(|w| w[0] == w[1])
        }));
    }

    #[test]
    fn indexed_grey_and_transparent_files_come_in_as_colour() {
        for (file, want) in [
            ("indexed", "indexed_01"),
            ("grayscale", "grayscale"),
            ("background", "background"),
            ("transparency", "transparency_01"),
        ] {
            let f = read(file);
            let (w, h, px) = png(want);
            assert_eq!((f.width, f.height), (w, h), "{file}");
            assert!(same(&f.flattened(0), &px), "{file}");
        }
    }

    #[test]
    fn the_palette_and_slices_are_read() {
        let f = read("palette");
        assert_eq!(f.palette.len(), 85);
        assert_eq!(f.palette[0].0, [46, 34, 47, 255]);
        assert_eq!(f.palette[71].0, [0, 0, 0, 83]);
        let f = read("slice");
        assert!(!f.slices.is_empty());
        assert!(!f.slices[0].name.is_empty());
    }

    #[test]
    fn a_tilemap_comes_in_as_its_tiles_pixels() {
        let f = read("tilemap");
        assert_eq!((f.width, f.height), (32, 32));
        let pic = f.flattened(0);
        assert!(pic.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    }

    #[test]
    fn the_demo_sprite_reads_back() {
        let f = read_aseprite(&demo_sprite()).unwrap();
        assert_eq!((f.width, f.height), (16, 16));
        assert_eq!(f.durations, [100, 100, 100, 200]);
        assert_eq!(f.layers.len(), 2);
        // the ground: one picture on every frame
        assert!(f.cels[0].iter().all(|c| *c == f.cels[0][0] && c.is_some()));
        assert_eq!(f.tags[0].name, "Bounce");
        assert_eq!(f.tags[0].direction, "ping-pong");
        // the ball moves down
        let top = |k: usize| {
            let p = f.flattened(k);
            (0..16).find(|y| (0..16).any(|x| p[(y * 16 + x) * 4..][..3] == [0xe8, 0x49, 0x2f]))
        };
        assert!(top(0) < top(2));
    }

    #[test]
    fn old_palettes_and_damaged_files() {
        let f = read("256_color_old_palette_chunk");
        assert!(f.palette.len() >= 256);
        assert!(read_aseprite(b"nope").is_err());
        let b = std::fs::read(format!(
            "{}/tests/aseprite/layers_and_tags.aseprite",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        for cut in [10, 130, 200, b.len() / 2] {
            assert!(read_aseprite(&b[..cut]).is_err(), "cut at {cut}");
        }
    }
}
