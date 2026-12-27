//! A 3D model to paint on: triangles with their texture coordinates (in the picture's
//! orientation: 0, 0 the top-left corner) and normals. Read from OBJ or glTF / GLB (the
//! first scene's meshes, their nodes' places baked in, and the base colour picture if
//! there is one) or USD / USDZ ([`super::usd`]); kept in the project as OBJ ([`Mesh::to_obj`]), which reads back the same.

use std::path::Path;

/// The most triangles a model may have.
pub const MAX_TRIANGLES: usize = 2_000_000;

/// Triangles: each three corners in a row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    /// 0–1 across the picture (outside: it repeats), top-down
    pub uv: Vec<[f32; 2]>,
}

/// A model read from a file: its mesh, and its base colour picture (straight RGBA8) if it
/// brought one.
pub struct Loaded {
    pub mesh: Mesh,
    pub texture: Option<(u32, u32, Vec<u8>)>,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn normalise(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

impl Mesh {
    pub fn triangles(&self) -> usize {
        self.pos.len() / 3
    }

    /// Normals for triangles that have none (zero length): their face's.
    pub(super) fn fill_normals(&mut self) {
        self.nrm.resize(self.pos.len(), [0.0; 3]);
        for t in 0..self.triangles() {
            let i = t * 3;
            let n = &self.nrm[i..i + 3];
            if n.iter()
                .all(|n| n[0] * n[0] + n[1] * n[1] + n[2] * n[2] > 1e-12)
            {
                continue;
            }
            let f = normalise(cross(
                sub(self.pos[i + 1], self.pos[i]),
                sub(self.pos[i + 2], self.pos[i]),
            ));
            for k in 0..3 {
                let n = self.nrm[i + k];
                if n[0] * n[0] + n[1] * n[1] + n[2] * n[2] <= 1e-12 {
                    self.nrm[i + k] = f;
                }
            }
        }
        for n in &mut self.nrm {
            *n = normalise(*n);
        }
    }

    /// The model's middle and how far its farthest corner is from it (for the view).
    pub fn bounds(&self) -> ([f32; 3], f32) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &self.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if self.pos.is_empty() {
            return ([0.0; 3], 1.0);
        }
        let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
        let r = self
            .pos
            .iter()
            .map(|p| {
                let d = sub(*p, c);
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
            })
            .fold(0.0f32, f32::max)
            .sqrt();
        (c, r.max(1e-6))
    }

    /// Whether any triangle has texture coordinates to paint through.
    pub fn has_uv(&self) -> bool {
        self.uv.iter().any(|u| u[0] != 0.0 || u[1] != 0.0)
    }

    /// The mesh as OBJ text (what the project keeps): one corner each, texture
    /// coordinates the OBJ way up.
    pub fn to_obj(&self, mtl: Option<&str>) -> String {
        let mut out = String::with_capacity(self.pos.len() * 96);
        out.push_str("# Krayumi 3D model\n");
        if let Some(m) = mtl {
            out.push_str(&format!("mtllib {m}\nusemtl painted\n"));
        }
        for p in &self.pos {
            out.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
        }
        for t in &self.uv {
            out.push_str(&format!("vt {} {}\n", t[0], 1.0 - t[1]));
        }
        for n in &self.nrm {
            out.push_str(&format!("vn {} {} {}\n", n[0], n[1], n[2]));
        }
        for t in 0..self.triangles() {
            let i = t * 3 + 1;
            out.push_str(&format!(
                "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}\n",
                a = i,
                b = i + 1,
                c = i + 2
            ));
        }
        out
    }
}

/// Reads a model file: OBJ (its .mtl's diffuse picture beside it, if any), glTF or GLB.
pub fn read_file(path: &Path) -> Result<Loaded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let dir = path.parent().map(Path::to_path_buf);
    match ext.as_str() {
        "obj" => {
            let text = String::from_utf8_lossy(&bytes);
            let mesh = parse_obj(&text)?;
            let texture = dir.and_then(|d| obj_texture(&text, &d));
            Ok(Loaded { mesh, texture })
        }
        "gltf" | "glb" => parse_gltf(&bytes, dir.as_deref()),
        "usdz" | "usd" | "usda" | "usdc" => super::usd::read(path),
        _ => Err("pick an OBJ, glTF, GLB or USD (USDZ) model".into()),
    }
}

/// An OBJ index (1-based, or negative from the end) into a list `n` long.
fn obj_index(s: &str, n: usize) -> Option<usize> {
    let i: i64 = s.parse().ok()?;
    let k = if i < 0 { n as i64 + i } else { i - 1 };
    (0..n as i64).contains(&k).then_some(k as usize)
}

/// Reads OBJ text: faces made triangles (fans), texture coordinates turned top-down.
pub fn parse_obj(text: &str) -> Result<Mesh, String> {
    let (mut v, mut vt, mut vn) = (Vec::new(), Vec::new(), Vec::new());
    let mut m = Mesh::default();
    let num = |s: Option<&str>| {
        s.and_then(|s| s.parse::<f32>().ok())
            .filter(|x| x.is_finite())
    };
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let p = [num(it.next()), num(it.next()), num(it.next())];
                if let [Some(x), Some(y), Some(z)] = p {
                    v.push([x, y, z]);
                } else {
                    return Err("a point in the OBJ couldn't be read".into());
                }
            }
            Some("vt") => {
                let u = num(it.next()).unwrap_or(0.0);
                let w = num(it.next()).unwrap_or(0.0);
                vt.push([u, 1.0 - w]);
            }
            Some("vn") => {
                let n = [num(it.next()), num(it.next()), num(it.next())];
                vn.push(n.map(|x| x.unwrap_or(0.0)));
            }
            Some("f") => {
                let corners: Vec<([f32; 3], [f32; 2], [f32; 3])> = it
                    .map(|c| {
                        let mut p = c.split('/');
                        let pi = p.next().and_then(|s| obj_index(s, v.len()))?;
                        let ti = p.next().and_then(|s| obj_index(s, vt.len()));
                        let ni = p.next().and_then(|s| obj_index(s, vn.len()));
                        Some((
                            v[pi],
                            ti.map_or([0.0; 2], |i| vt[i]),
                            ni.map_or([0.0; 3], |i| vn[i]),
                        ))
                    })
                    .collect::<Option<_>>()
                    .ok_or("a face in the OBJ names a point it doesn't have")?;
                for k in 1..corners.len().saturating_sub(1) {
                    for c in [corners[0], corners[k], corners[k + 1]] {
                        m.pos.push(c.0);
                        m.uv.push(c.1);
                        m.nrm.push(c.2);
                    }
                }
                if m.triangles() > MAX_TRIANGLES {
                    return Err(format!("the model has over {MAX_TRIANGLES} triangles"));
                }
            }
            _ => {}
        }
    }
    if m.pos.is_empty() {
        return Err("the OBJ has no faces".into());
    }
    m.fill_normals();
    Ok(m)
}

/// A file a model names, if it's really in the model's folder (or one inside it). A model
/// from someone else may name any path (`../../…`, `/home/…`): those aren't read, so opening
/// a model never pulls another file on the computer into the picture.
pub(crate) fn beside(dir: &Path, name: impl AsRef<Path>) -> Option<std::path::PathBuf> {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let dir = dir.canonicalize().ok()?;
    let file = dir.join(name).canonicalize().ok()?;
    file.starts_with(&dir).then_some(file)
}

/// A picture from someone else's file or from the web, decoded only if its header says it's
/// at most `side` pixels a side: a small file that claims a huge picture is refused before
/// any memory is set aside for its pixels.
pub(crate) fn picture(bytes: &[u8], side: u32) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some((side as u64 * side as u64 * 4).min(1 << 30));
    reader.limits(limits);
    reader.decode().ok()
}

/// The most pixels a side a model's picture may have.
pub(crate) const TEXTURE_SIDE_MOST: u32 = 16384;

/// The diffuse picture an OBJ's material file names (`map_Kd`), read from `dir`.
fn obj_texture(text: &str, dir: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let mtl = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("mtllib "))?
        .trim();
    let mtl = std::fs::read_to_string(beside(dir, mtl)?).ok()?;
    let map = mtl
        .lines()
        .find_map(|l| l.trim().strip_prefix("map_Kd "))?
        .split_whitespace()
        .last()?;
    let img = picture(&std::fs::read(beside(dir, map)?).ok()?, TEXTURE_SIDE_MOST)?.to_rgba8();
    Some((img.width(), img.height(), img.into_raw()))
}

// ---- glTF ----

pub(crate) type Mat4 = [f32; 16];

pub(crate) const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// a · b (column-major, as glTF's).
pub(crate) fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

pub(crate) fn node_matrix(n: &serde_json::Value) -> Mat4 {
    let nums = |k: &str| -> Option<Vec<f32>> {
        n.get(k)?
            .as_array()?
            .iter()
            .map(|x| x.as_f64().map(|x| x as f32))
            .collect()
    };
    if let Some(m) = nums("matrix").filter(|m| m.len() == 16) {
        let mut o = [0.0; 16];
        o.copy_from_slice(&m);
        return o;
    }
    let t = nums("translation")
        .filter(|v| v.len() == 3)
        .unwrap_or(vec![0.0; 3]);
    let q = nums("rotation")
        .filter(|v| v.len() == 4)
        .unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
    let s = nums("scale")
        .filter(|v| v.len() == 3)
        .unwrap_or(vec![1.0; 3]);
    let mut m = quat_matrix(q[0], q[1], q[2], q[3]);
    for c in 0..3 {
        for r in 0..3 {
            m[c * 4 + r] *= s[c];
        }
    }
    m[12..15].copy_from_slice(&t);
    m
}

/// A turn as a quaternion (x, y, z, w), column-major.
pub(crate) fn quat_matrix(x: f32, y: f32, z: f32, w: f32) -> Mat4 {
    let r = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
    ];
    [
        r[0], r[1], r[2], 0.0, r[3], r[4], r[5], 0.0, r[6], r[7], r[8], 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

pub(crate) fn apply(m: &Mat4, p: [f32; 3], w: f32) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r] * w)
}

pub(crate) struct Gltf<'a> {
    pub(crate) json: serde_json::Value,
    buffers: Vec<std::borrow::Cow<'a, [u8]>>,
}

impl Gltf<'_> {
    pub(crate) fn view(&self, i: usize) -> Option<(&[u8], usize)> {
        let v = self.json["bufferViews"].get(i)?;
        let buf = self.buffers.get(v["buffer"].as_u64()? as usize)?;
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = v["byteLength"].as_u64()? as usize;
        let stride = v["byteStride"].as_u64().unwrap_or(0) as usize;
        Some((buf.get(off..off.checked_add(len)?)?, stride))
    }

    /// An accessor's values as floats (normalized integers made 0–1), `n` a value.
    pub(crate) fn floats(&self, i: usize) -> Option<(Vec<f32>, usize)> {
        let a = self.json["accessors"].get(i)?;
        let count = a["count"].as_u64()? as usize;
        let n = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" | "MAT2" => 4,
            "MAT3" => 9,
            "MAT4" => 16,
            _ => return None,
        };
        let ct = a["componentType"].as_u64()?;
        let norm = a["normalized"].as_bool().unwrap_or(false);
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return None,
        };
        if count > 3 * MAX_TRIANGLES {
            return None;
        }
        let Some(view) = a["bufferView"].as_u64() else {
            // (no view: zeros, as glTF says)
            return Some((vec![0.0; count * n], n));
        };
        let (data, stride) = self.view(view as usize)?;
        let off = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = if stride == 0 { size * n } else { stride };
        let mut out = Vec::with_capacity(count * n);
        for e in 0..count {
            for k in 0..n {
                let at = off + e * stride + k * size;
                let b = data.get(at..at + size)?;
                let v = match ct {
                    5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                    5123 => {
                        let v = u16::from_le_bytes([b[0], b[1]]) as f32;
                        if norm { v / 65535.0 } else { v }
                    }
                    5122 => {
                        let v = i16::from_le_bytes([b[0], b[1]]) as f32;
                        if norm { (v / 32767.0).max(-1.0) } else { v }
                    }
                    5121 => {
                        let v = b[0] as f32;
                        if norm { v / 255.0 } else { v }
                    }
                    _ => {
                        let v = b[0] as i8 as f32;
                        if norm { (v / 127.0).max(-1.0) } else { v }
                    }
                };
                out.push(v);
            }
        }
        Some((out, n))
    }

    /// The indices of accessor `i` (exact, as integers).
    pub(crate) fn indices(&self, i: usize) -> Option<Vec<u32>> {
        let a = self.json["accessors"].get(i)?;
        let count = a["count"].as_u64()? as usize;
        let ct = a["componentType"].as_u64()?;
        let size = match ct {
            5121 => 1,
            5123 => 2,
            5125 => 4,
            _ => return None,
        };
        if count > 3 * MAX_TRIANGLES {
            return None;
        }
        let (data, _) = self.view(a["bufferView"].as_u64()? as usize)?;
        let off = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        (0..count)
            .map(|e| {
                let at = off + e * size;
                let b = data.get(at..at + size)?;
                Some(match size {
                    1 => b[0] as u32,
                    2 => u16::from_le_bytes([b[0], b[1]]) as u32,
                    _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                })
            })
            .collect()
    }

    /// Image `i`'s bytes (from a buffer view, a data URI or a file beside the model).
    pub(crate) fn image_bytes(&self, i: usize, dir: Option<&Path>) -> Option<Vec<u8>> {
        let img = self.json["images"].get(i)?;
        if let Some(v) = img["bufferView"].as_u64() {
            return Some(self.view(v as usize)?.0.to_vec());
        }
        uri_bytes(img["uri"].as_str()?, dir)
    }
}

/// A glTF URI's bytes: base64 data, or a file beside the model (never outside its folder).
fn uri_bytes(uri: &str, dir: Option<&Path>) -> Option<Vec<u8>> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let b64 = rest.split_once(";base64,")?.1;
        return data_encoding::BASE64.decode(b64.as_bytes()).ok();
    }
    let name = percent_decode(uri);
    if name.contains("..") || name.starts_with('/') || name.contains(':') {
        return None;
    }
    std::fs::read(beside(dir?, name)?).ok()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads glTF (JSON) or GLB (binary) bytes; files it names are read from `dir`.
pub fn parse_gltf(bytes: &[u8], dir: Option<&Path>) -> Result<Loaded, String> {
    let g = open_gltf(bytes, dir)?;
    read_mesh(g, dir)
}

/// glTF (JSON) or GLB (binary) bytes opened: the JSON and its buffers (files it names read
/// from `dir`).
pub(crate) fn open_gltf<'a>(bytes: &'a [u8], dir: Option<&Path>) -> Result<Gltf<'a>, String> {
    let bad = || "the glTF model couldn't be read".to_string();
    let (json, bin): (&[u8], Option<&[u8]>) = if bytes.starts_with(b"glTF") {
        let u32_at = |i: usize| -> Option<u32> {
            Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?))
        };
        let jl = u32_at(12).ok_or_else(bad)? as usize;
        let json = bytes.get(20..20 + jl).ok_or_else(bad)?;
        let bin = u32_at(20 + jl).and_then(|bl| {
            (u32_at(24 + jl)? == 0x004E_4942)
                .then(|| bytes.get(28 + jl..28 + jl + bl as usize))
                .flatten()
        });
        (json, bin)
    } else {
        (bytes, None)
    };
    let json: serde_json::Value = serde_json::from_slice(json).map_err(|_| bad())?;
    let mut buffers = Vec::new();
    for (i, b) in json["buffers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let data: std::borrow::Cow<[u8]> = match b["uri"].as_str() {
            None if i == 0 => std::borrow::Cow::Borrowed(bin.ok_or_else(bad)?),
            None => return Err(bad()),
            Some(u) => std::borrow::Cow::Owned(
                uri_bytes(u, dir).ok_or("a file the glTF model needs is missing")?,
            ),
        };
        buffers.push(data);
    }
    Ok(Gltf { json, buffers })
}

/// The meshes of an opened glTF, for painting on.
fn read_mesh(g: Gltf, dir: Option<&Path>) -> Result<Loaded, String> {
    let bad = || "the glTF model couldn't be read".to_string();
    let mut mesh = Mesh::default();
    let mut texture_image: Option<usize> = None;
    // the nodes to walk: the scene's (or every root)
    let scene = g.json["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<usize> = match g.json["scenes"].get(scene).map(|s| &s["nodes"]) {
        Some(serde_json::Value::Array(a)) => a
            .iter()
            .filter_map(|n| n.as_u64().map(|n| n as usize))
            .collect(),
        _ => (0..g.json["nodes"].as_array().map_or(0, Vec::len)).collect(),
    };
    let mut stack: Vec<(usize, Mat4, u32)> = roots.into_iter().map(|n| (n, IDENTITY, 0)).collect();
    while let Some((ni, parent, depth)) = stack.pop() {
        if depth > 64 {
            continue;
        }
        let Some(node) = g.json["nodes"].get(ni) else {
            continue;
        };
        let m = mul(&parent, &node_matrix(node));
        if let Some(children) = node["children"].as_array() {
            for c in children.iter().filter_map(|c| c.as_u64()) {
                stack.push((c as usize, m, depth + 1));
            }
        }
        let Some(mi) = node["mesh"].as_u64() else {
            continue;
        };
        let Some(prims) = g.json["meshes"]
            .get(mi as usize)
            .and_then(|m| m["primitives"].as_array())
        else {
            continue;
        };
        for p in prims {
            if p["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let at = &p["attributes"];
            let Some((pos, 3)) = at["POSITION"].as_u64().and_then(|i| g.floats(i as usize)) else {
                continue;
            };
            let nrm = at["NORMAL"]
                .as_u64()
                .and_then(|i| g.floats(i as usize))
                .filter(|n| n.1 == 3);
            let uv = at["TEXCOORD_0"]
                .as_u64()
                .and_then(|i| g.floats(i as usize))
                .filter(|n| n.1 == 2);
            let n = pos.len() / 3;
            let idx: Vec<u32> = match p["indices"].as_u64() {
                Some(i) => g.indices(i as usize).ok_or_else(bad)?,
                None => (0..n as u32).collect(),
            };
            for &k in &idx[..idx.len() / 3 * 3] {
                let k = k as usize;
                if k >= n {
                    return Err(bad());
                }
                mesh.pos
                    .push(apply(&m, [pos[k * 3], pos[k * 3 + 1], pos[k * 3 + 2]], 1.0));
                mesh.nrm.push(nrm.as_ref().map_or([0.0; 3], |(v, _)| {
                    apply(&m, [v[k * 3], v[k * 3 + 1], v[k * 3 + 2]], 0.0)
                }));
                mesh.uv.push(
                    uv.as_ref()
                        .map_or([0.0; 2], |(v, _)| [v[k * 2], v[k * 2 + 1]]),
                );
            }
            if mesh.triangles() > MAX_TRIANGLES {
                return Err(format!("the model has over {MAX_TRIANGLES} triangles"));
            }
            if texture_image.is_none() {
                texture_image = p["material"]
                    .as_u64()
                    .and_then(|mi| {
                        g.json["materials"].get(mi as usize)?["pbrMetallicRoughness"]
                            ["baseColorTexture"]["index"]
                            .as_u64()
                    })
                    .and_then(|ti| g.json["textures"].get(ti as usize)?["source"].as_u64())
                    .map(|s| s as usize);
            }
        }
    }
    if mesh.pos.is_empty() {
        return Err("the glTF model has no triangles".into());
    }
    mesh.fill_normals();
    let texture = texture_image
        .and_then(|i| g.image_bytes(i, dir))
        .and_then(|b| picture(&b, TEXTURE_SIDE_MOST))
        .map(|img| {
            let img = img.to_rgba8();
            (img.width(), img.height(), img.into_raw())
        });
    Ok(Loaded { mesh, texture })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A unit square (two triangles) facing +z, its picture's corners at its corners.
    pub fn square_obj() -> &'static str {
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n"
    }

    #[test]
    fn an_obj_reads_and_goes_back_out_the_same() {
        let m = parse_obj(square_obj()).unwrap();
        assert_eq!(m.triangles(), 2);
        // top-down: the OBJ's v = 0 (bottom) is the picture's bottom row
        assert_eq!(m.uv[0], [0.0, 1.0]);
        assert_eq!(m.nrm[0], [0.0, 0.0, 1.0], "a face normal");
        let back = parse_obj(&m.to_obj(None)).unwrap();
        assert_eq!(back, m);
        assert!(parse_obj("v 0 0 0\nf 1 2 3\n").is_err());
        assert!(parse_obj("# nothing\n").is_err());
        // negative indices count from the end
        let neg = parse_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1\n").unwrap();
        assert_eq!(neg.pos[2], [0.0, 1.0, 0.0]);
    }

    /// A GLB: one triangle, indexed, under a node moved up by 2, its picture a 2×1 PNG.
    pub fn triangle_glb() -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend(f.to_le_bytes());
        }
        for f in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0] {
            bin.extend(f.to_le_bytes());
        }
        for i in [0u16, 1, 2, 0] {
            bin.extend(i.to_le_bytes());
        }
        let mut png = Vec::new();
        image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255])
            .unwrap()
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let png_at = bin.len();
        bin.extend(&png);
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let json = serde_json::json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0, "translation": [0, 2, 0]}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "indices": 2, "material": 0}]}],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
            "textures": [{"source": 0}],
            "images": [{"bufferView": 3, "mimeType": "image/png"}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 2, "componentType": 5123, "count": 3, "type": "SCALAR"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 24},
                {"buffer": 0, "byteOffset": 60, "byteLength": 6},
                {"buffer": 0, "byteOffset": png_at, "byteLength": png.len()}
            ],
            "buffers": [{"byteLength": bin.len()}]
        });
        let mut js = serde_json::to_vec(&json).unwrap();
        while !js.len().is_multiple_of(4) {
            js.push(b' ');
        }
        let total = 12 + 8 + js.len() + 8 + bin.len();
        let mut out = Vec::new();
        out.extend(b"glTF");
        out.extend(2u32.to_le_bytes());
        out.extend((total as u32).to_le_bytes());
        out.extend((js.len() as u32).to_le_bytes());
        out.extend(0x4E4F_534Au32.to_le_bytes());
        out.extend(&js);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(0x004E_4942u32.to_le_bytes());
        out.extend(&bin);
        out
    }

    #[test]
    fn a_glb_reads_with_its_node_and_picture() {
        let l = parse_gltf(&triangle_glb(), None).unwrap();
        assert_eq!(l.mesh.triangles(), 1);
        assert_eq!(l.mesh.pos[1], [1.0, 2.0, 0.0], "moved by its node");
        assert_eq!(l.mesh.uv[2], [0.0, 1.0]);
        let (w, h, px) = l.texture.unwrap();
        assert_eq!((w, h, &px[4..8]), (2, 1, &[0u8, 0, 255, 255][..]));
        assert!(parse_gltf(b"glTF\x02\0\0\0", None).is_err());
        assert!(parse_gltf(b"{\"asset\":{}}", None).is_err());
    }
}
