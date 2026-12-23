//! 3D figures (S22-T06, T07): a skinned model, a VRoid Studio `.vrm` (VRM 0.x or 1.0) or a
//! glTF / GLB with a humanoid skeleton, posed by the mannequin's own joints.
//!
//! The model's humanoid bones are matched to the body mannequin's joints (hips to pelvis,
//! upper arm to shoulder…). Its arms are turned down to hang as the mannequin's do (a VRoid
//! model stands in a T), and the mannequin's rig for it is built from where its joints are
//! then: so the handles, rings, reaching and pins line up with the model exactly. Posing
//! gives each matched bone the mannequin joint's turn; bones not matched (hair, clothes,
//! the shoulder blades) go with their parent. The skin follows its bones (linear blend
//! skinning), and expressions are the model's own blend shapes.
//!
//! Drawn on the processor like the simple mannequin: its colours (textures, cut-out and see-
//! through parts), a two-tone anime shading from the mannequin's light, and outlines where
//! the figure's depth breaks.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use rayon::prelude::*;

use super::render::{Close, Drawn, Look, View, camera_around, fit_points};
use super::rig::{self, Figure, M3, Rig, V3, add, body, cross, dot, len, mm, mul, mv, sub, unit};
use crate::shell::engine::paint3d::mesh::{Mat4, apply, mul as mat_mul, node_matrix, open_gltf};

/// Textures are made smaller than this on loading (they're only seen in the pose view).
const TEXTURE_MOST: u32 = 1024;
/// The most triangles a figure may have.
const MOST_TRIANGLES: usize = 600_000;

/// How a material's see-through parts work.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Alpha {
    Opaque,
    /// cut out below the value
    Mask(f32),
    Blend,
}

#[derive(Debug, Clone)]
struct Material {
    colour: [f32; 4],
    texture: Option<usize>,
    alpha: Alpha,
    /// the shadow side's colour, times the lit colour (MToon's shade colour)
    shade: [f32; 3],
    /// where the shadow starts and how hard its edge is (MToon's shading shift and
    /// toony: a face's is shifted far round, so it's nearly all lit)
    shift: f32,
    toony: f32,
}

/// A picture: straight RGBA8.
#[derive(Debug)]
pub struct Texture {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Texture {
    /// Where (u, v), 0–1 (repeating), falls: the four texels round it and how far across.
    fn texels(&self, u: f32, v: f32) -> ([usize; 4], f32, f32) {
        let (w, h) = (self.w as f32, self.h as f32);
        let x = ((u - u.floor()) * w - 0.5).max(0.0);
        let y = ((v - v.floor()) * h - 0.5).max(0.0);
        let (x0, y0) = ((x as u32).min(self.w - 1), (y as u32).min(self.h - 1));
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let at = |x: u32, y: u32| ((y * self.w + x) * 4) as usize;
        (
            [at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1)],
            x - x0 as f32,
            y - y0 as f32,
        )
    }

    /// Channel `c`'s value of the four texels, mixed (0–1).
    fn mix(&self, i: [usize; 4], fx: f32, fy: f32, c: usize) -> f32 {
        let [a, b, cc, d] = i.map(|i| self.rgba[i + c] as f32);
        let top = a + (b - a) * fx;
        let bot = cc + (d - cc) * fx;
        (top + (bot - top) * fy) / 255.0
    }

    /// The colour at (u, v), 0–1 (repeating), bilinear.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (i, fx, fy) = self.texels(u, v);
        [0, 1, 2, 3].map(|c| self.mix(i, fx, fy, c))
    }

    /// [`Texture::sample`]'s alpha alone (a cut-out part's holes are found pixel by pixel).
    fn alpha(&self, u: f32, v: f32) -> f32 {
        let (i, fx, fy) = self.texels(u, v);
        self.mix(i, fx, fy, 3)
    }
}

/// One part of the mesh: its corners at rest (the model's units, in the world), their
/// normals, texture places and bones, its triangles, and its blend shapes' moves.
#[derive(Debug)]
struct Prim {
    pos: Vec<V3>,
    nrm: Vec<V3>,
    uv: Vec<[f32; 2]>,
    /// four bones a corner (nodes) and how much each moves it
    bones: Vec<[u32; 4]>,
    weights: Vec<[f32; 4]>,
    idx: Vec<u32>,
    material: usize,
    /// the glTF mesh it's from (expressions name meshes)
    mesh: usize,
    /// each blend shape's moves (world, at rest)
    targets: Vec<Vec<V3>>,
}

/// A node of the skeleton: its parent, and where it is at rest.
#[derive(Debug, Clone)]
struct Node {
    parent: Option<usize>,
    at: V3,
}

/// An expression (happy, blink, aa…): blend shapes of meshes, how much each.
#[derive(Debug, Clone)]
pub struct Expression {
    pub name: String,
    binds: Vec<(usize, usize, f32)>,
}

/// How the eyes look about: turning the eye bones (up to so many degrees each way), or
/// the lookLeft/Right/Up/Down expressions.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LookAt {
    bones: bool,
    side: f32,
    up: f32,
    down: f32,
}

/// What the model's file says may be done with it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Licence {
    pub title: String,
    pub author: String,
    /// "Personal, non-profit only", "Commercial use allowed"…
    pub use_: String,
    pub redistribution: bool,
    pub url: String,
}

/// A figure ready to pose.
#[derive(Debug)]
pub struct Model {
    pub licence: Licence,
    nodes: Vec<Node>,
    /// nodes, parents first
    order: Vec<usize>,
    prims: Vec<Prim>,
    materials: Vec<Material>,
    textures: Vec<Texture>,
    /// each body joint's node, if the model has that bone
    human: Vec<Option<usize>>,
    /// each node's turn to the mannequin's rest (its arms hanging), identity mostly
    align: Vec<M3>,
    pub expressions: Vec<Expression>,
    /// the eyes' nodes (left, right), if it has them
    pub eyes: [Option<usize>; 2],
    look: LookAt,
    /// the mannequin's rig for it: its joints where the model's are, arms hanging
    pub rig: Rig,
    /// the model's units to the figure's (about a head tall is 1)
    scale: f32,
}

/// The humanoid bones by the body joints they move (VRM 1.0 names; VRM 0.x's differ only
/// for the thumbs, read as 1.0's).
const HUMAN: [(usize, &str); 22] = [
    (body::PELVIS, "hips"),
    (body::WAIST, "spine"),
    (body::CHEST, "chest"),
    (body::NECK, "neck"),
    (body::HEAD, "head"),
    (body::L_SHOULDER, "leftUpperArm"),
    (body::L_ELBOW, "leftLowerArm"),
    (body::L_WRIST, "leftHand"),
    (body::R_SHOULDER, "rightUpperArm"),
    (body::R_ELBOW, "rightLowerArm"),
    (body::R_WRIST, "rightHand"),
    (body::L_HIP, "leftUpperLeg"),
    (body::L_KNEE, "leftLowerLeg"),
    (body::L_ANKLE, "leftFoot"),
    (body::L_TOE, "leftToes"),
    (body::R_HIP, "rightUpperLeg"),
    (body::R_KNEE, "rightLowerLeg"),
    (body::R_ANKLE, "rightFoot"),
    (body::R_TOE, "rightToes"),
    // (placeholders: the head's top and the hands' tips are made up, below)
    (body::HEAD_TOP, ""),
    (body::L_HAND, ""),
    (body::R_HAND, ""),
];

/// The fingers' bones: (finger, its three joints' names) for one side ("left"/"right").
const FINGERS: [(&str, [&str; 3]); 5] = [
    ("Thumb", ["Metacarpal", "Proximal", "Distal"]),
    ("Index", ["Proximal", "Intermediate", "Distal"]),
    ("Middle", ["Proximal", "Intermediate", "Distal"]),
    ("Ring", ["Proximal", "Intermediate", "Distal"]),
    ("Little", ["Proximal", "Intermediate", "Distal"]),
];

/// Other rigs' bone names (Mixamo's, VRoid's own) for the VRM names.
fn other_names(n: &str) -> Vec<String> {
    let cap = |s: &str| {
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    };
    let mixamo = match n {
        "hips" => "Hips".to_string(),
        "spine" => "Spine".into(),
        "chest" => "Spine1".into(),
        "upperChest" => "Spine2".into(),
        "neck" => "Neck".into(),
        "head" => "Head".into(),
        _ => {
            let (side, rest) = if let Some(r) = n.strip_prefix("left") {
                ("Left", r)
            } else if let Some(r) = n.strip_prefix("right") {
                ("Right", r)
            } else {
                ("", n)
            };
            let part = match rest {
                "UpperArm" => "Arm".to_string(),
                "LowerArm" => "ForeArm".into(),
                "Hand" => "Hand".into(),
                "UpperLeg" => "UpLeg".into(),
                "LowerLeg" => "Leg".into(),
                "Foot" => "Foot".into(),
                "Toes" => "ToeBase".into(),
                r => {
                    // fingers: Mixamo numbers them 1–3 from the hand
                    let mut out = r.to_string();
                    for (f, joints) in FINGERS {
                        for (k, j) in joints.iter().enumerate() {
                            if r == format!("{f}{j}") {
                                out = format!(
                                    "Hand{}{}",
                                    if f == "Little" { "Pinky" } else { f },
                                    k + 1
                                );
                            }
                        }
                    }
                    out
                }
            };
            format!("{side}{part}")
        }
    };
    vec![
        format!("mixamorig:{mixamo}"),
        format!("mixamorig_{mixamo}"),
        mixamo.clone(),
        cap(n),
    ]
}

/// The rotation turning direction `a` onto `b` (the shortest).
fn turn_between(a: V3, b: V3) -> M3 {
    let (a, b) = (unit(a), unit(b));
    let c = cross(a, b);
    let s = len(c);
    let d = dot(a, b).clamp(-1.0, 1.0);
    if s < 1e-6 {
        if d > 0.0 {
            return rig::ID;
        }
        // (opposite: half a turn about any axis square to them)
        let other = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        return rig::axis_angle(unit(cross(a, other)), 180.0);
    }
    rig::axis_angle(mul(c, 1.0 / s), s.atan2(d).to_degrees())
}

fn json_str(v: &serde_json::Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

/// Reads a model's bytes (`.vrm`, `.glb` or `.gltf` with its files in `dir`).
pub fn parse(bytes: &[u8], dir: Option<&Path>) -> Result<Model, String> {
    let g = open_gltf(bytes, dir)?;
    let j = &g.json;
    let ext = &j["extensions"];
    let vrm1 = &ext["VRMC_vrm"];
    let vrm0 = &ext["VRM"];
    let n_nodes = j["nodes"].as_array().map_or(0, Vec::len);
    if n_nodes == 0 {
        return Err("the model has no skeleton".into());
    }
    // the skeleton: parents, then where each node is at rest (a VRM 0.x model faces away:
    // turned round to face us, as the mannequin does)
    let mut parent = vec![None; n_nodes];
    for (i, n) in j["nodes"].as_array().into_iter().flatten().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() {
            if let Some(c) = c.as_u64().map(|c| c as usize).filter(|c| *c < n_nodes) {
                parent[c] = Some(i);
            }
        }
    }
    let turn_round = !vrm0.is_null();
    let mut world: Vec<Option<Mat4>> = vec![None; n_nodes];
    let mut order = Vec::with_capacity(n_nodes);
    fn world_of(
        i: usize,
        j: &serde_json::Value,
        parent: &[Option<usize>],
        world: &mut [Option<Mat4>],
        order: &mut Vec<usize>,
        round: bool,
        depth: usize,
    ) -> Mat4 {
        if let Some(m) = world[i] {
            return m;
        }
        let local = node_matrix(&j["nodes"][i]);
        let m = match parent[i] {
            Some(p) if depth < 256 => {
                let pm = world_of(p, j, parent, world, order, round, depth + 1);
                mat_mul(&pm, &local)
            }
            _ => {
                if round {
                    // (half a turn about up)
                    let r: Mat4 = [
                        -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0,
                        0.0, 1.0,
                    ];
                    mat_mul(&r, &local)
                } else {
                    local
                }
            }
        };
        world[i] = Some(m);
        order.push(i);
        m
    }
    for i in 0..n_nodes {
        world_of(i, j, &parent, &mut world, &mut order, turn_round, 0);
    }
    let world: Vec<Mat4> = world
        .into_iter()
        .map(|m| m.unwrap_or(crate::shell::engine::paint3d::mesh::IDENTITY))
        .collect();
    let mut nodes: Vec<Node> = (0..n_nodes)
        .map(|i| Node {
            parent: parent[i],
            at: apply(&world[i], [0.0; 3], 1.0),
        })
        .collect();
    // the humanoid bones: by name → node
    let mut bones: HashMap<String, usize> = HashMap::new();
    if let Some(hb) = vrm1["humanoid"]["humanBones"].as_object() {
        for (name, b) in hb {
            if let Some(n) = b["node"]
                .as_u64()
                .map(|n| n as usize)
                .filter(|n| *n < n_nodes)
            {
                bones.insert(name.clone(), n);
            }
        }
    } else if let Some(hb) = vrm0["humanoid"]["humanBones"].as_array() {
        // (VRM 0.x names, read as 1.0's)
        let back = |n: &str| -> String {
            n.replace("ThumbProximal", "ThumbMetacarpal_")
                .replace("ThumbIntermediate", "ThumbProximal")
                .replace("ThumbMetacarpal_", "ThumbMetacarpal")
        };
        for b in hb {
            if let (Some(name), Some(n)) = (b["bone"].as_str(), b["node"].as_u64())
                && (n as usize) < n_nodes
            {
                bones.insert(back(name), n as usize);
            }
        }
    }
    if bones.is_empty() {
        // a glTF from elsewhere: its bones by their names (Mixamo's and the like)
        let names: HashMap<String, usize> = j["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(i, n)| Some((n["name"].as_str()?.to_string(), i)))
            .collect();
        let mut want: Vec<String> = HUMAN
            .iter()
            .map(|h| h.1.to_string())
            .filter(|n| !n.is_empty())
            .collect();
        want.extend([
            "upperChest".to_string(),
            "leftEye".into(),
            "rightEye".into(),
        ]);
        for side in ["left", "right"] {
            for (f, joints) in FINGERS {
                for k in joints {
                    want.push(format!("{side}{f}{k}"));
                }
            }
        }
        for w in want {
            if let Some(&n) = other_names(&w).iter().find_map(|o| names.get(o)) {
                bones.insert(w, n);
            }
        }
    }
    for need in [
        "hips",
        "head",
        "leftUpperArm",
        "leftLowerArm",
        "leftHand",
        "rightUpperArm",
        "rightLowerArm",
        "rightHand",
        "leftUpperLeg",
        "leftLowerLeg",
        "leftFoot",
        "rightUpperLeg",
        "rightLowerLeg",
        "rightFoot",
    ] {
        if !bones.contains_key(need) {
            return Err(format!(
                "this model has no humanoid skeleton the mannequin can move (no {need} bone)"
            ));
        }
    }
    // the materials and the pictures they use (only the colours')
    let mut textures = Vec::new();
    let mut tex_of_image: HashMap<usize, usize> = HashMap::new();
    let mut materials: Vec<Material> = Vec::new();
    for m in j["materials"].as_array().into_iter().flatten() {
        let pbr = &m["pbrMetallicRoughness"];
        let f = |v: &serde_json::Value, i: usize, d: f32| {
            v.get(i).and_then(|x| x.as_f64()).map_or(d, |x| x as f32)
        };
        let cf = &pbr["baseColorFactor"];
        let colour = [f(cf, 0, 1.0), f(cf, 1, 1.0), f(cf, 2, 1.0), f(cf, 3, 1.0)];
        let texture = pbr["baseColorTexture"]["index"]
            .as_u64()
            .and_then(|t| j["textures"].get(t as usize)?["source"].as_u64())
            .map(|i| i as usize)
            .and_then(|img| {
                if let Some(&t) = tex_of_image.get(&img) {
                    return Some(t);
                }
                let bytes = g.image_bytes(img, dir)?;
                let pic = crate::shell::engine::paint3d::mesh::picture(
                    &bytes,
                    crate::shell::engine::paint3d::mesh::TEXTURE_SIDE_MOST,
                )?;
                let pic = if pic.width().max(pic.height()) > TEXTURE_MOST {
                    pic.resize(
                        TEXTURE_MOST,
                        TEXTURE_MOST,
                        image::imageops::FilterType::Triangle,
                    )
                } else {
                    pic
                };
                let rgba = pic.to_rgba8();
                textures.push(Texture {
                    w: rgba.width().max(1),
                    h: rgba.height().max(1),
                    rgba: rgba.into_raw(),
                });
                tex_of_image.insert(img, textures.len() - 1);
                Some(textures.len() - 1)
            });
        let alpha = match m["alphaMode"].as_str() {
            Some("MASK") => Alpha::Mask(m["alphaCutoff"].as_f64().unwrap_or(0.5) as f32),
            Some("BLEND") => Alpha::Blend,
            _ => Alpha::Opaque,
        };
        let sc = &m["extensions"]["VRMC_materials_mtoon"]["shadeColorFactor"];
        let shade = if sc.is_array() {
            [f(sc, 0, 0.8), f(sc, 1, 0.8), f(sc, 2, 0.8)]
        } else {
            [0.78, 0.74, 0.82]
        };
        let mt = &m["extensions"]["VRMC_materials_mtoon"];
        materials.push(Material {
            colour,
            texture,
            alpha,
            shade,
            shift: mt["shadingShiftFactor"].as_f64().unwrap_or(0.0) as f32,
            toony: (mt["shadingToonyFactor"].as_f64().unwrap_or(0.9) as f32).clamp(0.0, 0.99),
        });
    }
    materials.push(Material {
        colour: [0.85, 0.85, 0.85, 1.0],
        texture: None,
        alpha: Alpha::Opaque,
        shade: [0.75, 0.75, 0.8],
        shift: 0.0,
        toony: 0.9,
    });
    let plain = materials.len() - 1;
    // the skins: each joint's node and inverse bind
    let skins: Vec<(Vec<usize>, Vec<Mat4>)> = j["skins"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let joints: Vec<usize> = s["joints"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_u64().map(|x| x as usize))
                .map(|x| x.min(n_nodes - 1))
                .collect();
            let inv: Vec<Mat4> = s["inverseBindMatrices"]
                .as_u64()
                .and_then(|a| g.floats(a as usize))
                .filter(|(v, n)| *n == 16 && v.len() == joints.len() * 16)
                .map(|(v, _)| {
                    v.chunks(16)
                        .map(|c| {
                            let mut m = [0.0; 16];
                            m.copy_from_slice(c);
                            m
                        })
                        .collect()
                })
                .unwrap_or_else(|| {
                    vec![crate::shell::engine::paint3d::mesh::IDENTITY; joints.len()]
                });
            (joints, inv)
        })
        .collect();
    // the meshes, at rest in the world (each corner bound to its bones' nodes)
    let mut prims = Vec::new();
    let mut tris = 0usize;
    for (ni, n) in j["nodes"].as_array().into_iter().flatten().enumerate() {
        let Some(mi) = n["mesh"].as_u64().map(|m| m as usize) else {
            continue;
        };
        let skin = n["skin"].as_u64().and_then(|s| skins.get(s as usize));
        for p in j["meshes"][mi]["primitives"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if p["mode"].as_u64().is_some_and(|m| m != 4) {
                continue;
            }
            let a = &p["attributes"];
            let get = |k: &str| a[k].as_u64().and_then(|i| g.floats(i as usize));
            let Some((pos, 3)) = get("POSITION") else {
                continue;
            };
            let count = pos.len() / 3;
            let nrm = get("NORMAL").filter(|(v, n)| *n == 3 && v.len() == count * 3);
            let uv = get("TEXCOORD_0").filter(|(v, n)| *n == 2 && v.len() == count * 2);
            let joints = get("JOINTS_0").filter(|(v, n)| *n == 4 && v.len() == count * 4);
            let weights = get("WEIGHTS_0").filter(|(v, n)| *n == 4 && v.len() == count * 4);
            let idx: Vec<u32> = match p["indices"].as_u64() {
                Some(i) => g
                    .indices(i as usize)
                    .ok_or("the model's mesh couldn't be read")?,
                None => (0..count as u32).collect(),
            };
            if idx.iter().any(|&i| i as usize >= count) {
                return Err("the model's mesh couldn't be read".into());
            }
            tris += idx.len() / 3;
            if tris > MOST_TRIANGLES {
                return Err(format!(
                    "the model has more than {MOST_TRIANGLES} triangles"
                ));
            }
            // each corner's bones (nodes) and weights; a mesh without a skin goes with its
            // node
            let mut cb = Vec::with_capacity(count);
            let mut cw = Vec::with_capacity(count);
            let mut wpos = Vec::with_capacity(count);
            let mut wnrm = Vec::with_capacity(count);
            for v in 0..count {
                let p3 = [pos[v * 3], pos[v * 3 + 1], pos[v * 3 + 2]];
                let n3 = nrm.as_ref().map_or([0.0, 1.0, 0.0], |(n, _)| {
                    [n[v * 3], n[v * 3 + 1], n[v * 3 + 2]]
                });
                match (skin, &joints, &weights) {
                    (Some((sj, inv)), Some((jv, _)), Some((wv, _))) => {
                        // where it is at rest: its bones' blend (bind = rest, as usual)
                        let mut b = [0u32; 4];
                        let mut w = [0f32; 4];
                        let mut at = [0.0; 3];
                        let mut nn = [0.0; 3];
                        let mut total = 0.0;
                        for k in 0..4 {
                            let ji = jv[v * 4 + k] as usize;
                            let wk = wv[v * 4 + k];
                            let Some(&node) = sj.get(ji) else { continue };
                            b[k] = node as u32;
                            w[k] = wk;
                            if wk > 0.0 {
                                let m = mat_mul(&world[node], &inv[ji.min(inv.len() - 1)]);
                                at = add(at, mul(apply(&m, p3, 1.0), wk));
                                nn = add(nn, mul(apply(&m, n3, 0.0), wk));
                                total += wk;
                            }
                        }
                        if total <= 1e-6 {
                            b = [ni as u32; 4];
                            w = [1.0, 0.0, 0.0, 0.0];
                            at = apply(&world[ni], p3, 1.0);
                            nn = apply(&world[ni], n3, 0.0);
                        } else {
                            at = mul(at, 1.0 / total);
                            w = w.map(|x| x / total);
                        }
                        cb.push(b);
                        cw.push(w);
                        wpos.push(at);
                        wnrm.push(unit(nn));
                    }
                    _ => {
                        cb.push([ni as u32; 4]);
                        cw.push([1.0, 0.0, 0.0, 0.0]);
                        wpos.push(apply(&world[ni], p3, 1.0));
                        wnrm.push(unit(apply(&world[ni], n3, 0.0)));
                    }
                }
            }
            // blend shapes: their moves, turned as the corners' rest is (the bones' turn)
            let mut targets = Vec::new();
            for t in p["targets"].as_array().into_iter().flatten() {
                let moves = t["POSITION"]
                    .as_u64()
                    .and_then(|i| g.floats(i as usize))
                    .filter(|(v, n)| *n == 3 && v.len() == count * 3)
                    .map(|(v, _)| {
                        (0..count)
                            .map(|c| {
                                let d = [v[c * 3], v[c * 3 + 1], v[c * 3 + 2]];
                                let node = cb[c][0] as usize;
                                let m = match skin {
                                    Some((sj, inv)) => sj
                                        .iter()
                                        .position(|x| *x == node)
                                        .map(|ji| {
                                            mat_mul(&world[node], &inv[ji.min(inv.len() - 1)])
                                        })
                                        .unwrap_or(world[ni]),
                                    None => world[ni],
                                };
                                apply(&m, d, 0.0)
                            })
                            .collect()
                    })
                    .unwrap_or_else(|| vec![[0.0; 3]; count]);
                targets.push(moves);
            }
            prims.push(Prim {
                pos: wpos,
                nrm: wnrm,
                uv: uv.map_or(vec![[0.0; 2]; count], |(v, _)| {
                    v.chunks(2).map(|c| [c[0], c[1]]).collect()
                }),
                bones: cb,
                weights: cw,
                idx,
                material: p["material"]
                    .as_u64()
                    .map(|m| m as usize)
                    .filter(|m| *m < plain)
                    .unwrap_or(plain),
                mesh: mi,
                targets,
            });
        }
    }
    if prims.is_empty() {
        return Err("the model has no mesh to show".into());
    }
    // how big: a head's height (from the neck to the top) is the figure's unit
    let top = prims
        .iter()
        .flat_map(|p| p.pos.iter())
        .map(|p| p[1])
        .fold(f32::MIN, f32::max);
    let neck_y = bones
        .get("neck")
        .map_or(nodes[bones["head"]].at[1], |n| nodes[*n].at[1]);
    let scale = 1.0 / (top - neck_y).max(1e-4);
    // each body joint's node
    let mut human: Vec<Option<usize>> = vec![None; body::COUNT];
    for (jt, name) in HUMAN {
        if !name.is_empty() {
            human[jt] = bones.get(name).copied();
        }
    }
    if human[body::CHEST].is_none() {
        human[body::CHEST] = bones.get("upperChest").copied();
    }
    for (side, s) in ["left", "right"].iter().enumerate() {
        for (f, (fname, joints)) in FINGERS.iter().enumerate() {
            for (k, jn) in joints.iter().enumerate() {
                human[body::finger(side, f, k)] = bones.get(&format!("{s}{fname}{jn}")).copied();
            }
        }
    }
    // the arms turned down to hang as the mannequin's: the upper arm and forearm each onto
    // the mannequin's direction, the hand and fingers as the forearm
    let shape = rig::body_rig(Figure::Woman, 7.0, 1.0);
    let mut align = vec![rig::ID; n_nodes];
    for (sh, el, wr) in [
        (body::L_SHOULDER, body::L_ELBOW, body::L_WRIST),
        (body::R_SHOULDER, body::R_ELBOW, body::R_WRIST),
    ] {
        let (Some(a), Some(b), Some(c)) = (human[sh], human[el], human[wr]) else {
            continue;
        };
        align[a] = turn_between(
            sub(nodes[b].at, nodes[a].at),
            sub(shape.joints[el].at, shape.joints[sh].at),
        );
        let fore = turn_between(
            sub(nodes[c].at, nodes[b].at),
            sub(shape.joints[wr].at, shape.joints[el].at),
        );
        align[b] = fore;
        // the hand and everything under it (fingers) as the forearm
        for (i, a) in align.iter_mut().enumerate() {
            let mut q = Some(i);
            while let Some(x) = q {
                if x == c {
                    *a = fore;
                    break;
                }
                q = nodes[x].parent;
            }
        }
    }
    let model_nodes = nodes.clone();
    // where each node is with the arms hanging (its parent's turn carries it)
    let mut hang: Vec<V3> = vec![[0.0; 3]; n_nodes];
    let mut carry: Vec<M3> = vec![rig::ID; n_nodes];
    for &i in &order {
        let matched = align[i] != rig::ID || human.contains(&Some(i));
        match model_nodes[i].parent {
            None => {
                hang[i] = model_nodes[i].at;
                carry[i] = align[i];
            }
            Some(p) => {
                hang[i] = add(
                    hang[p],
                    mv(&carry[p], sub(model_nodes[i].at, model_nodes[p].at)),
                );
                carry[i] = if matched { align[i] } else { carry[p] };
            }
        }
    }
    // the rig: the body's joints, limits and finger axes, where the model's joints are
    let mut r = shape.clone();
    r.shapes.clear();
    for (jt, node) in human.iter().enumerate() {
        if let Some(n) = node {
            r.joints[jt].at = mul(hang[*n], scale);
        }
    }
    // the made-up ends: the head's top, the hands' tips, toes, fingertips
    let at = |r: &Rig, i: usize| r.joints[i].at;
    let head_top = [at(&r, body::HEAD)[0], top * scale, at(&r, body::HEAD)[2]];
    r.joints[body::HEAD_TOP].at = head_top;
    for (side, wr, el, tip, an, toe, kn) in [
        (
            0,
            body::L_WRIST,
            body::L_ELBOW,
            body::L_HAND,
            body::L_ANKLE,
            body::L_TOE,
            body::L_KNEE,
        ),
        (
            1,
            body::R_WRIST,
            body::R_ELBOW,
            body::R_HAND,
            body::R_ANKLE,
            body::R_TOE,
            body::R_KNEE,
        ),
    ] {
        let middle = human[body::finger(side, 2, 0)];
        r.joints[tip].at = match middle {
            Some(_) => at(&r, body::finger(side, 2, 0)),
            None => add(at(&r, wr), mul(sub(at(&r, wr), at(&r, el)), 0.3)),
        };
        if human[toe].is_none() {
            let down = sub(at(&r, an), at(&r, kn));
            r.joints[toe].at = add(at(&r, an), add(mul(unit(down), 0.15), [0.0, 0.0, 0.6]));
        }
        for f in 0..5 {
            let k = |k| body::finger(side, f, k);
            for kk in 0..3 {
                if human[k(kk)].is_none() {
                    // (no such finger bone: on the one before, as the hand figure's)
                    let prev = if kk == 0 {
                        at(&r, wr)
                    } else {
                        at(&r, k(kk - 1))
                    };
                    r.joints[k(kk)].at = add(prev, mul(sub(at(&r, tip), at(&r, wr)), 0.15));
                }
            }
            let (a, b) = (at(&r, k(1)), at(&r, k(2)));
            r.joints[k(3)].at = add(b, mul(sub(b, a), 0.8));
        }
    }
    // the model's own units into the figure's
    for n in nodes.iter_mut() {
        n.at = mul(n.at, scale);
    }
    for p in prims.iter_mut() {
        for v in p.pos.iter_mut() {
            *v = mul(*v, scale);
        }
        for t in p.targets.iter_mut() {
            for v in t.iter_mut() {
                *v = mul(*v, scale);
            }
        }
    }
    // expressions: VRM 1.0's presets and its own, or VRM 0.x's groups
    let mut expressions = Vec::new();
    let mesh_of_node = |n: usize| j["nodes"].get(n)?["mesh"].as_u64().map(|m| m as usize);
    for group in ["preset", "custom"] {
        for (name, e) in vrm1["expressions"][group].as_object().into_iter().flatten() {
            let binds = e["morphTargetBinds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| {
                    Some((
                        mesh_of_node(b["node"].as_u64()? as usize)?,
                        b["index"].as_u64()? as usize,
                        b["weight"].as_f64().unwrap_or(1.0) as f32,
                    ))
                })
                .collect();
            expressions.push(Expression {
                name: name.clone(),
                binds,
            });
        }
    }
    for gr in vrm0["blendShapeMaster"]["blendShapeGroups"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let name = gr["presetName"]
            .as_str()
            .filter(|p| !p.is_empty() && *p != "unknown")
            .or(gr["name"].as_str())
            .unwrap_or_default()
            .to_string();
        let binds = gr["binds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| {
                Some((
                    b["mesh"].as_u64()? as usize,
                    b["index"].as_u64()? as usize,
                    b["weight"].as_f64().unwrap_or(100.0) as f32 / 100.0,
                ))
            })
            .collect();
        expressions.push(Expression { name, binds });
    }
    // what may be done with it
    let licence = if vrm1.is_object() {
        let m = &vrm1["meta"];
        Licence {
            title: json_str(&m["name"]),
            author: m["authors"]
                .as_array()
                .map(|a| a.iter().map(json_str).collect::<Vec<_>>().join(", "))
                .unwrap_or_default(),
            use_: match m["commercialUsage"].as_str() {
                Some("personalNonProfit") => "Personal, non-profit use only",
                Some("personalProfit") => "Personal use, including for profit",
                Some("corporation") => "Commercial use allowed",
                _ => "",
            }
            .into(),
            redistribution: m["allowRedistribution"].as_bool().unwrap_or(false),
            url: json_str(&m["licenseUrl"]),
        }
    } else if vrm0.is_object() {
        let m = &vrm0["meta"];
        Licence {
            title: json_str(&m["title"]),
            author: json_str(&m["author"]),
            use_: match m["commercialUssageName"].as_str() {
                Some("Allow") => "Commercial use allowed",
                Some("Disallow") => "Non-commercial use only",
                _ => "",
            }
            .into(),
            redistribution: m["licenseName"]
                .as_str()
                .is_some_and(|l| l.starts_with("CC0") || l.starts_with("CC_BY")),
            url: json_str(&m["otherLicenseUrl"]),
        }
    } else {
        Licence {
            title: json_str(&j["asset"]["extras"]["title"]),
            author: json_str(&j["asset"]["extras"]["author"]),
            ..Licence::default()
        }
    };
    let eyes = [
        bones.get("leftEye").copied(),
        bones.get("rightEye").copied(),
    ];
    // how the eyes look about (VRM 1.0's lookAt; 0.x's firstPerson; else the eye bones,
    // a little)
    let la = if vrm1.is_object() {
        &vrm1["lookAt"]
    } else {
        &vrm0["firstPerson"]
    };
    let scale_of = |a: &serde_json::Value, d: f32| {
        a["outputScale"]
            .as_f64()
            .or(a["yRange"].as_f64())
            .map_or(d, |v| v as f32)
            .clamp(0.0, 45.0)
    };
    let side = (scale_of(&la["rangeMapHorizontalInner"], 10.0)
        + scale_of(&la["rangeMapHorizontalOuter"], 10.0)
        + scale_of(&la["lookAtHorizontalInner"], 0.0)
        + scale_of(&la["lookAtHorizontalOuter"], 0.0))
        / 2.0;
    let look = LookAt {
        bones: !matches!(
            la["type"].as_str().or(la["lookAtTypeName"].as_str()),
            Some("expression") | Some("BlendShape")
        ) && eyes.iter().any(Option::is_some),
        side: side.max(1.0),
        up: scale_of(&la["rangeMapVerticalUp"], 10.0).max(scale_of(&la["lookAtVerticalUp"], 0.0)),
        down: scale_of(&la["rangeMapVerticalDown"], 10.0)
            .max(scale_of(&la["lookAtVerticalDown"], 0.0)),
    };
    Ok(Model {
        licence,
        nodes,
        order,
        prims,
        materials,
        textures,
        human,
        align,
        expressions,
        eyes,
        look,
        rig: r,
        scale,
    })
}

/// How to show a model: its own colours, or the guide's blue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Colours {
    Own,
    Guide(Look),
}

impl Model {
    /// Each node's turn and place posed (`pose` the rig's; `eyes` turns the eyes): the
    /// turn takes the node's rest to posed, the place is where the node is.
    fn posed_nodes(&self, pose: &[V3], eyes: Option<M3>) -> Vec<(M3, V3)> {
        let posed = self.rig.pose(pose);
        let mut joint_of = vec![None; self.nodes.len()];
        for (jt, n) in self.human.iter().enumerate() {
            if let Some(n) = n {
                joint_of[*n] = Some(jt);
            }
        }
        let mut out = vec![(rig::ID, [0.0; 3]); self.nodes.len()];
        for &i in &self.order {
            let node = &self.nodes[i];
            let (turn, at) = match node.parent {
                None => (
                    joint_of[i].map_or(rig::ID, |jt| mm(&posed[jt].0, &self.align[i])),
                    node.at,
                ),
                Some(p) => {
                    let (pt, pa) = out[p];
                    let at = add(pa, mv(&pt, sub(node.at, self.nodes[p].at)));
                    let turn = match joint_of[i] {
                        Some(jt) => mm(&posed[jt].0, &self.align[i]),
                        None => pt,
                    };
                    (turn, at)
                }
            };
            let turn = match (eyes, self.eyes.contains(&Some(i))) {
                (Some(e), true) => mm(&turn, &e),
                _ => turn,
            };
            out[i] = (turn, at);
        }
        out
    }

    /// The posed corners and normals of every part (with `faces`' expressions mixed in).
    fn posed_mesh(
        &self,
        pose: &[V3],
        faces: &[(String, f32)],
        eyes: Option<M3>,
    ) -> Vec<(Vec<V3>, Vec<V3>)> {
        let nodes = self.posed_nodes(pose, eyes);
        // (each node's move from rest: x ↦ turn (x − rest) + place)
        let moved = |n: usize, x: V3| add(mv(&nodes[n].0, sub(x, self.nodes[n].at)), nodes[n].1);
        // the blend shapes each part has on
        let mut on: HashMap<(usize, usize), f32> = HashMap::new();
        for (name, w) in faces {
            if let Some(e) = self.expressions.iter().find(|e| e.name == *name) {
                for &(mesh, t, bw) in &e.binds {
                    *on.entry((mesh, t)).or_default() += bw * w.clamp(0.0, 1.0);
                }
            }
        }
        self.prims
            .par_iter()
            .map(|p| {
                let shapes: Vec<(&Vec<V3>, f32)> = p
                    .targets
                    .iter()
                    .enumerate()
                    .filter_map(|(t, d)| {
                        on.get(&(p.mesh, t)).filter(|w| **w > 0.0).map(|w| (d, *w))
                    })
                    .collect();
                (0..p.pos.len())
                    .into_par_iter()
                    .with_min_len(4096)
                    .map(|v| {
                        let mut x = p.pos[v];
                        for (d, w) in &shapes {
                            x = add(x, mul(d[v], *w));
                        }
                        let mut o = [0.0; 3];
                        let mut n = [0.0; 3];
                        for k in 0..4 {
                            let w = p.weights[v][k];
                            if w <= 0.0 {
                                continue;
                            }
                            let b = p.bones[v][k] as usize;
                            o = add(o, mul(moved(b, x), w));
                            n = add(n, mul(mv(&nodes[b].0, p.nrm[v]), w));
                        }
                        (o, unit(n))
                    })
                    .unzip()
            })
            .collect()
    }

    /// The posed figure's picture: `w`×`h`, seen as `view` (and `close`r on screen; rougher
    /// while `fast`; `held` keeps the camera still during a drag).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        pose: &[V3],
        faces: &[(String, f32)],
        eyes: Option<M3>,
        view: &View,
        w: u32,
        h: u32,
        colours: Colours,
        close: Close,
        fast: bool,
        held: Option<super::render::Camera>,
    ) -> Drawn {
        // (a big picture while a drag is under way: drawn smaller and stretched, so it keeps
        // up with the pointer; sharp again once it's let go)
        if fast && w * h > FAST_MOST {
            let k = (FAST_MOST as f32 / (w * h) as f32).sqrt();
            let (sw, sh) = (
                ((w as f32 * k).round() as u32).max(1),
                ((h as f32 * k).round() as u32).max(1),
            );
            let held = held
                .filter(|c| c.size() == (w as f32, h as f32))
                .map(|c| c.resized(sw, sh));
            let d = self.draw_at(pose, faces, eyes, view, sw, sh, colours, close, fast, held);
            return stretched(d, w, h);
        }
        self.draw_at(pose, faces, eyes, view, w, h, colours, close, fast, held)
    }

    /// [`Model::draw`], at the picture's own size.
    #[allow(clippy::too_many_arguments)]
    fn draw_at(
        &self,
        pose: &[V3],
        faces: &[(String, f32)],
        eyes: Option<M3>,
        view: &View,
        w: u32,
        h: u32,
        colours: Colours,
        close: Close,
        fast: bool,
        held: Option<super::render::Camera>,
    ) -> Drawn {
        let mesh = self.posed_mesh(pose, faces, eyes);
        let posed = self.rig.pose(pose);
        let cam = held
            .filter(|c| c.size() == (w as f32, h as f32))
            .unwrap_or_else(|| {
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for (pos, _) in &mesh {
                    for p in pos {
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                        }
                    }
                }
                let cam = camera_around(lo, hi, view, w, h);
                fit_points(
                    cam,
                    mesh.iter().flat_map(|(p, _)| p.iter().copied()),
                    view.zoom,
                    close,
                )
            });
        // (drawn larger and shrunk for smooth edges, but not for big pictures: the buffers
        // would take too much memory)
        let ss: u32 = if !fast && w * h <= 1_500_000 { 2 } else { 1 };
        let big = cam.scaled(ss as f32);
        let (bw, bh) = (w * ss, h * ss);
        let n = (bw * bh) as usize;
        // what each pixel shows: its depth (1/z), the part and triangle, where in it
        let mut depth = vec![0f32; n];
        let mut what = vec![(u32::MAX, 0u32, 0f32, 0f32); n];
        let proj: Vec<Vec<Px>> = mesh
            .iter()
            .map(|(pos, _)| {
                pos.par_iter()
                    .with_min_len(4096)
                    .map(|p| big.project(*p))
                    .collect()
            })
            .collect();
        let tex_alpha = |p: &Prim, t: usize, b: (f32, f32, f32)| -> f32 {
            let m = &self.materials[p.material];
            let i = [p.idx[t * 3], p.idx[t * 3 + 1], p.idx[t * 3 + 2]].map(|i| i as usize);
            let uv =
                [0, 1].map(|c| p.uv[i[0]][c] * b.0 + p.uv[i[1]][c] * b.1 + p.uv[i[2]][c] * b.2);
            m.texture
                .and_then(|t| self.textures.get(t))
                .map_or(1.0, |tx| tx.alpha(uv[0], uv[1]))
                * m.colour[3]
        };
        // the solid parts first (and the cut-out ones, their holes left open), a band of
        // rows a thread
        let parts = |blend: bool| -> Vec<(u32, &[Px], &[u32])> {
            self.prims
                .iter()
                .enumerate()
                .filter(|(_, p)| (self.materials[p.material].alpha == Alpha::Blend) == blend)
                .map(|(pi, p)| (pi as u32, &proj[pi][..], &p.idx[..]))
                .collect()
        };
        let rows = (BAND * bw) as usize;
        let bands = banded(&parts(false), bw, bh);
        depth
            .par_chunks_mut(rows)
            .zip(what.par_chunks_mut(rows))
            .zip(bands.par_iter())
            .enumerate()
            .for_each(|(band, ((depth, what), tris))| {
                let top = band as u32 * BAND;
                for &(pi, t) in tris {
                    let p = &self.prims[pi as usize];
                    let alpha = self.materials[p.material].alpha;
                    let t = t as usize;
                    raster(
                        &proj[pi as usize],
                        &p.idx,
                        t,
                        bw,
                        bh,
                        (top, top + BAND),
                        |x, y, b, z| {
                            let i = ((y - top) * bw + x) as usize;
                            if z <= depth[i] {
                                return;
                            }
                            if let Alpha::Mask(cut) = alpha
                                && tex_alpha(p, t, b) < cut
                            {
                                return;
                            }
                            depth[i] = z;
                            what[i] = (pi, t as u32, b.0, b.1);
                        },
                    );
                }
            });
        // light: from round and above
        let (ly, lu) = (
            view.light.to_radians(),
            view.light_up.clamp(-89.0, 89.0).to_radians(),
        );
        let light = [ly.sin() * lu.cos(), lu.sin(), ly.cos() * lu.cos()];
        let shade_of = |pi: usize, t: usize, b0: f32, b1: f32| -> [f32; 4] {
            let p = &self.prims[pi];
            let (nrm, _) = (&mesh[pi].1, ());
            let b = (b0, b1, 1.0 - b0 - b1);
            let i = [p.idx[t * 3], p.idx[t * 3 + 1], p.idx[t * 3 + 2]].map(|i| i as usize);
            let nn = unit(add(
                mul(nrm[i[0]], b.0),
                add(mul(nrm[i[1]], b.1), mul(nrm[i[2]], b.2)),
            ));
            let m = &self.materials[p.material];
            let uv =
                [0, 1].map(|c| p.uv[i[0]][c] * b.0 + p.uv[i[1]][c] * b.1 + p.uv[i[2]][c] * b.2);
            let tx = m
                .texture
                .and_then(|t| self.textures.get(t))
                .map_or([1.0; 4], |tx| tx.sample(uv[0], uv[1]));
            // two tones as MToon has them: the light's angle shifted, its edge as hard as
            // the material says
            let ndl = dot(nn, light) + m.shift;
            let (lo, hi) = (-1.0 + m.toony, 1.0 - m.toony);
            let lit = ((ndl - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0);
            match colours {
                Colours::Own => {
                    let c = [0, 1, 2].map(|k| tx[k] * m.colour[k]);
                    let dark = [0, 1, 2].map(|k| c[k] * m.shade[k]);
                    let o = [0, 1, 2].map(|k| dark[k] + (c[k] - dark[k]) * lit);
                    [o[0], o[1], o[2], tx[3] * m.colour[3]]
                }
                Colours::Guide(look) => {
                    let o = [0, 1, 2]
                        .map(|k| look.dark[k] + (look.lit[k] - look.dark[k]) * (0.35 + 0.65 * lit));
                    [o[0], o[1], o[2], tx[3] * m.colour[3]]
                }
            }
        };
        let mut colour: Vec<[f32; 4]> = what
            .par_iter()
            .map(|&(pi, t, b0, b1)| {
                if pi == u32::MAX {
                    [0.0; 4]
                } else {
                    let c = shade_of(pi as usize, t as usize, b0, b1);
                    [c[0], c[1], c[2], 1.0]
                }
            })
            .collect();
        // the see-through parts over it, each in turn (eyes' highlights, a fringe's edge)
        let bands = banded(&parts(true), bw, bh);
        colour
            .par_chunks_mut(rows)
            .zip(depth.par_chunks_mut(rows))
            .zip(what.par_chunks_mut(rows))
            .zip(bands.par_iter())
            .enumerate()
            .for_each(|(band, (((colour, depth), what), tris))| {
                let top = band as u32 * BAND;
                for &(pi, t) in tris {
                    let (pi, t) = (pi as usize, t as usize);
                    let p = &self.prims[pi];
                    raster(
                        &proj[pi],
                        &p.idx,
                        t,
                        bw,
                        bh,
                        (top, top + BAND),
                        |x, y, b, z| {
                            let i = ((y - top) * bw + x) as usize;
                            if z < depth[i] {
                                return;
                            }
                            let c = shade_of(pi, t, b.0, b.1);
                            let a = c[3].clamp(0.0, 1.0);
                            if a <= 0.0 {
                                return;
                            }
                            let o = &mut colour[i];
                            for k in 0..3 {
                                o[k] = c[k] * a + o[k] * (1.0 - a);
                            }
                            o[3] = a + o[3] * (1.0 - a);
                            if a > 0.5 {
                                depth[i] = depth[i].max(z);
                                if what[i].0 == u32::MAX {
                                    what[i] = (pi as u32, t as u32, b.0, b.1);
                                }
                            }
                        },
                    );
                }
            });
        // outlines where the depth breaks (the figure's edge, an arm before the body)
        let line = match colours {
            Colours::Own => [0.16, 0.12, 0.14],
            Colours::Guide(look) => look.line,
        };
        let lw = ((w.min(h) as f32 / 700.0).round() as i64).max(1) * ss as i64;
        let edge = |x: i64, y: i64| -> bool {
            let i = (y * bw as i64 + x) as usize;
            let z = depth[i];
            if z <= 0.0 {
                return false;
            }
            [(lw, 0), (0, lw), (-lw, 0), (0, -lw)]
                .iter()
                .any(|&(dx, dy)| {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= bw as i64 || ny >= bh as i64 {
                        return true;
                    }
                    let o = depth[(ny * bw as i64 + nx) as usize];
                    // (nearer than its neighbour by a few percent: the edge in front)
                    o <= 0.0 || (z - o) / z > 0.03
                })
        };
        let lines: Vec<bool> = (0..n)
            .into_par_iter()
            .map(|i| edge((i as u32 % bw) as i64, (i as u32 / bw) as i64))
            .collect();
        for (i, l) in lines.iter().enumerate() {
            if *l {
                colour[i] = [line[0], line[1], line[2], 1.0];
            }
        }
        // down to size
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        rgba.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let mut acc = [0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let c = colour[((y * ss + sy) * bw + x * ss + sx) as usize];
                    for k in 0..3 {
                        acc[k] += c[k] * c[3];
                    }
                    acc[3] += c[3];
                }
            }
            if acc[3] > 0.0 {
                for k in 0..3 {
                    o[k] = (acc[k] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                o[3] = (acc[3] / (ss * ss) as f32 * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        });
        let joints = self
            .rig
            .joints
            .iter()
            .enumerate()
            .filter(|(i, j)| j.handle || *i == 0)
            .filter_map(|(i, _)| {
                let (x, y, z) = cam.project(posed[i].1);
                (z > 0.0).then_some((i, x, y))
            })
            .collect();
        Drawn {
            w,
            h,
            rgba,
            joints,
            camera: cam,
        }
    }

    /// Where the eyes look, `gaze` −1–1 across (+ to the figure's left) and up: the eye
    /// bones' turn, or the look expressions to mix in.
    pub fn eyes_for(&self, gaze: [f32; 2]) -> (Option<M3>, Vec<(String, f32)>) {
        let [x, y] = gaze.map(|v| {
            if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        });
        if x == 0.0 && y == 0.0 {
            return (None, Vec::new());
        }
        if self.look.bones {
            let yaw = x * self.look.side;
            let pitch = if y > 0.0 {
                y * self.look.up
            } else {
                y * self.look.down
            };
            let turn = mm(
                &rig::axis_angle([0.0, 1.0, 0.0], yaw),
                &rig::axis_angle([1.0, 0.0, 0.0], -pitch),
            );
            return (Some(turn), Vec::new());
        }
        let mut out = Vec::new();
        let (h, v) = (
            if x > 0.0 { "lookLeft" } else { "lookRight" },
            if y > 0.0 { "lookUp" } else { "lookDown" },
        );
        out.push((h.to_string(), x.abs()));
        out.push((v.to_string(), y.abs()));
        (None, out)
    }

    /// The model's expressions' names, as its file has them.
    pub fn expression_names(&self) -> Vec<String> {
        self.expressions.iter().map(|e| e.name.clone()).collect()
    }

    /// How many triangles it has.
    pub fn triangles(&self) -> usize {
        self.prims.iter().map(|p| p.idx.len() / 3).sum()
    }

    /// The model's units per figure unit (for tests).
    pub fn unit(&self) -> f32 {
        1.0 / self.scale
    }
}

/// The most pixels a picture is drawn with while a drag is under way.
const FAST_MOST: u32 = 600_000;

/// `d` stretched to `w`×`h` (bilinear), its joints and camera with it.
fn stretched(d: Drawn, w: u32, h: u32) -> Drawn {
    let (kx, ky) = (d.w as f32 / w as f32, d.h as f32 / h as f32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    rgba.par_chunks_mut((w * 4) as usize)
        .enumerate()
        .for_each(|(y, row)| {
            let sy = ((y as f32 + 0.5) * ky - 0.5).clamp(0.0, (d.h - 1) as f32);
            let (y0, fy) = (sy as u32, sy.fract());
            let y1 = (y0 + 1).min(d.h - 1);
            for (x, o) in row.chunks_mut(4).enumerate() {
                let sx = ((x as f32 + 0.5) * kx - 0.5).clamp(0.0, (d.w - 1) as f32);
                let (x0, fx) = (sx as u32, sx.fract());
                let x1 = (x0 + 1).min(d.w - 1);
                let px = |x: u32, y: u32| &d.rgba[((y * d.w + x) * 4) as usize..][..4];
                let (a, b, c, e) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
                // (mixed by how much shows: no dark fringe where the figure ends)
                let wt = [
                    (1.0 - fx) * (1.0 - fy) * a[3] as f32,
                    fx * (1.0 - fy) * b[3] as f32,
                    (1.0 - fx) * fy * c[3] as f32,
                    fx * fy * e[3] as f32,
                ];
                let total: f32 = wt.iter().sum();
                if total <= 0.0 {
                    continue;
                }
                for k in 0..3 {
                    let v = a[k] as f32 * wt[0]
                        + b[k] as f32 * wt[1]
                        + c[k] as f32 * wt[2]
                        + e[k] as f32 * wt[3];
                    o[k] = (v / total).round().clamp(0.0, 255.0) as u8;
                }
                o[3] = total.round().clamp(0.0, 255.0) as u8;
            }
        });
    Drawn {
        w,
        h,
        rgba,
        // (where the camera, made bigger, puts them)
        joints: d
            .joints
            .into_iter()
            .map(|(j, x, y)| {
                let k = w as f32 / d.w as f32;
                (
                    j,
                    w as f32 / 2.0 + (x - d.w as f32 / 2.0) * k,
                    h as f32 / 2.0 + (y - d.h as f32 / 2.0) * k,
                )
            })
            .collect(),
        camera: d.camera.resized(w, h),
    }
}

/// Rows of the picture one thread draws at a time.
const BAND: u32 = 16;
/// Triangles a thread sorts into bands at a time.
const PIECE: usize = 8192;

/// A projected corner: (x, y, depth).
type Px = (f32, f32, f32);

/// Triangle `t`'s corners on the picture and the pixels it may cover (x0, x1, y0, y1), or
/// nothing when it isn't drawn (behind the camera, edge-on, off the picture).
fn bounds(proj: &[Px], idx: &[u32], t: usize, bw: u32, bh: u32) -> Option<([Px; 3], [i64; 4])> {
    let s = [idx[t * 3], idx[t * 3 + 1], idx[t * 3 + 2]].map(|i| proj[i as usize]);
    if s.iter().any(|v| v.2 <= 0.02) {
        return None;
    }
    let area = (s[1].0 - s[0].0) * (s[2].1 - s[0].1) - (s[2].0 - s[0].0) * (s[1].1 - s[0].1);
    if area.abs() < 1e-8 {
        return None;
    }
    let x0 = s
        .iter()
        .map(|v| v.0)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as i64;
    let x1 = s
        .iter()
        .map(|v| v.0)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(bw as f32 - 1.0) as i64;
    let y0 = s
        .iter()
        .map(|v| v.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as i64;
    let y1 = s
        .iter()
        .map(|v| v.1)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(bh as f32 - 1.0) as i64;
    (x1 >= x0 && y1 >= y0).then_some((s, [x0, x1, y0, y1]))
}

/// Which triangles (part, triangle) of `parts` (each a part's number, its projected corners
/// and its triangles) each band of rows of a `bw`×`bh` picture may show, in the parts' and
/// triangles' order (so a pixel sees them in the same order as one by one).
fn banded(parts: &[(u32, &[Px], &[u32])], bw: u32, bh: u32) -> Vec<Vec<(u32, u32)>> {
    let nb = bh.div_ceil(BAND) as usize;
    // (sorted a piece at a time side by side, the pieces' bands joined in order after)
    let pieces: Vec<(usize, usize, usize)> = parts
        .iter()
        .enumerate()
        .flat_map(|(k, (_, _, idx))| {
            let n = idx.len() / 3;
            (0..n)
                .step_by(PIECE)
                .map(move |a| (k, a, (a + PIECE).min(n)))
        })
        .collect();
    let sorted: Vec<Vec<Vec<(u32, u32)>>> = pieces
        .par_iter()
        .map(|&(k, a, b)| {
            let (pi, proj, idx) = parts[k];
            let mut bands = vec![Vec::new(); nb];
            for t in a..b {
                if let Some((_, [_, _, y0, y1])) = bounds(proj, idx, t, bw, bh) {
                    for band in
                        &mut bands[(y0 as u32 / BAND) as usize..=(y1 as u32 / BAND) as usize]
                    {
                        band.push((pi, t as u32));
                    }
                }
            }
            bands
        })
        .collect();
    (0..nb)
        .into_par_iter()
        .map(|band| {
            sorted
                .iter()
                .flat_map(|s| s[band].iter().copied())
                .collect()
        })
        .collect()
}

/// Triangle `t`'s pixels in rows `rows` (from, to): `put(x, y, (b0, b1, b2), 1/z)`, nearest
/// first not needed (the caller keeps the depth).
fn raster(
    proj: &[Px],
    idx: &[u32],
    t: usize,
    bw: u32,
    bh: u32,
    rows: (u32, u32),
    mut put: impl FnMut(u32, u32, (f32, f32, f32), f32),
) {
    let Some((s, [x0, x1, y0, y1])) = bounds(proj, idx, t, bw, bh) else {
        return;
    };
    let area = (s[1].0 - s[0].0) * (s[2].1 - s[0].1) - (s[2].0 - s[0].0) * (s[1].1 - s[0].1);
    let iz = s.map(|v| 1.0 / v.2);
    for y in y0.max(rows.0 as i64)..=y1.min(rows.1 as i64 - 1) {
        for x in x0..=x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let e = |a: usize, b: usize| {
                (s[b].0 - s[a].0) * (py - s[a].1) - (s[b].1 - s[a].1) * (px - s[a].0)
            };
            let (w0, w1, w2) = (e(1, 2) / area, e(2, 0) / area, e(0, 1) / area);
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let z = w0 * iz[0] + w1 * iz[1] + w2 * iz[2];
            // (perspective-right places inside the triangle)
            let (a, b, c) = (w0 * iz[0] / z, w1 * iz[1] / z, w2 * iz[2] / z);
            put(x as u32, y as u32, (a, b, c), z);
        }
    }
}

/// Figures loaded, by id (kept while the app runs: posing draws them every frame).
fn cache() -> &'static Mutex<HashMap<String, Arc<Model>>> {
    static C: OnceLock<Mutex<HashMap<String, Arc<Model>>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// A figure's id: its bytes' hash, short.
pub fn id_of(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..16].to_string()
}

/// The figures that come with Krayumi (`assets/figures/figures.zip`, made for it in VRoid
/// Studio: see its LICENCE.md): their ids, files and names. The ids stay the same whatever
/// version of a figure ships, so poses and guides keep them.
pub const BUILTIN: [(&str, &str, &str); 5] = [
    ("b0000001", "man-young", "Man, young"),
    ("b0000004", "woman-young", "Woman, young"),
    ("b0000007", "child", "Child"),
    ("b0000008", "chibi-boy", "Chibi boy"),
    ("b0000009", "chibi-girl", "Chibi girl"),
];

/// Built-in figures no longer shipped, and the one that takes each's place (a pose or
/// guide saved with one opens on it): the grown-up and old man and woman, the young ones.
const RETIRED: [(&str, &str); 4] = [
    ("b0000002", "b0000001"),
    ("b0000003", "b0000001"),
    ("b0000005", "b0000004"),
    ("b0000006", "b0000004"),
];

/// The figure that `id` names now: a retired built-in figure's replacement, else `id`.
pub fn current_id(id: &str) -> &str {
    RETIRED.iter().find(|r| r.0 == id).map_or(id, |r| r.1)
}

const BUILTIN_ZIP: &[u8] = include_bytes!("../../../../assets/figures/figures.zip");

/// Whether `id` is one of the figures that come with Krayumi.
pub fn is_builtin(id: &str) -> bool {
    let id = current_id(id);
    BUILTIN.iter().any(|b| b.0 == id)
}

/// A built-in figure's file, out of the app.
fn builtin_bytes(id: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let id = current_id(id);
    let (_, stem, _) = BUILTIN.iter().find(|b| b.0 == id)?;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(BUILTIN_ZIP)).ok()?;
    let mut f = z.by_name(&format!("{stem}.vrm")).ok()?;
    let mut out = Vec::new();
    f.read_to_end(&mut out).ok()?;
    Some(out)
}

/// The figure `id`, loaded (from the cache, the app's own, or your figures' folder) if it
/// can be.
pub fn get(id: &str) -> Option<Arc<Model>> {
    let id = current_id(id);
    if id.is_empty() {
        return None;
    }
    if let Some(m) = cache().lock().ok()?.get(id) {
        return Some(m.clone());
    }
    let bytes = match builtin_bytes(id) {
        Some(b) => b,
        None => std::fs::read(library_dir().join(format!("{id}.vrm"))).ok()?,
    };
    let m = Arc::new(parse(&bytes, None).ok()?);
    cache().lock().ok()?.insert(id.to_string(), m.clone());
    Some(m)
}

/// Keeps a figure read from `bytes` (in the cache and your figures' folder, its title
/// beside it). Its id.
pub fn add_figure(bytes: &[u8]) -> Result<(String, Arc<Model>), String> {
    let id = id_of(bytes);
    let m = Arc::new(parse(bytes, None)?);
    let dir = library_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{id}.vrm"));
    if !path.exists() {
        let tmp = path.with_extension("vrm.new");
        std::fs::write(&tmp, bytes)
            .and_then(|()| std::fs::rename(&tmp, &path))
            .map_err(|e| format!("the figure couldn't be kept: {e}"))?;
    }
    let title = if m.licence.title.is_empty() {
        "My figure".to_string()
    } else {
        m.licence.title.chars().take(40).collect()
    };
    let _ = std::fs::write(
        dir.join(format!("{id}.json")),
        serde_json::json!({ "title": title }).to_string(),
    );
    if let Ok(mut c) = cache().lock() {
        c.insert(id.clone(), m.clone());
    }
    Ok((id, m))
}

/// A figure's bytes as kept (for a project that uses it; the built-in ones too, though a
/// project needn't keep those: every Krayumi has them).
pub fn bytes_of(id: &str) -> Option<Vec<u8>> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if is_builtin(id) {
        return builtin_bytes(id);
    }
    std::fs::read(library_dir().join(format!("{id}.vrm"))).ok()
}

/// Your figures' folder (each `<id>.vrm`, and its title in `<id>.json`).
pub fn library_dir() -> std::path::PathBuf {
    crate::paths::config_dir().join("figures")
}

/// Your figures: (id, title), newest first.
pub fn library() -> Vec<(String, String)> {
    let mut out: Vec<(std::time::SystemTime, String, String)> = std::fs::read_dir(library_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "vrm" {
                return None;
            }
            let id = p.file_stem()?.to_str()?.to_string();
            let when = e.metadata().ok()?.modified().ok()?;
            let title = std::fs::read(p.with_extension("json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v["title"].as_str().map(str::to_string))
                .unwrap_or_else(|| "My figure".into());
            Some((when, id, title))
        })
        .collect();
    out.sort_by_key(|e| std::cmp::Reverse(e.0));
    out.into_iter().map(|(_, i, t)| (i, t)).collect()
}

/// Removes a figure from your figures.
pub fn forget(id: &str) {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return;
    }
    let _ = std::fs::remove_file(library_dir().join(format!("{id}.vrm")));
    let _ = std::fs::remove_file(library_dir().join(format!("{id}.json")));
    if let Ok(mut c) = cache().lock() {
        c.remove(id);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tiny skinned GLB: a two-bone "body" with the humanoid bones a VRM 1.0 needs, a
    /// quad skinned to the left forearm, and one blend shape bound to "happy".
    pub fn tiny_vrm() -> Vec<u8> {
        // the skeleton, a VRM-style T: hips at 1, arms out along x, legs down
        let bones: Vec<(&str, Option<usize>, [f32; 3])> = vec![
            ("hips", None, [0.0, 1.0, 0.0]),
            ("spine", Some(0), [0.0, 0.1, 0.0]),
            ("chest", Some(1), [0.0, 0.15, 0.0]),
            ("neck", Some(2), [0.0, 0.25, 0.0]),
            ("head", Some(3), [0.0, 0.08, 0.0]),
            ("leftUpperArm", Some(2), [0.18, 0.2, 0.0]),
            ("leftLowerArm", Some(5), [0.25, 0.0, 0.0]),
            ("leftHand", Some(6), [0.22, 0.0, 0.0]),
            ("rightUpperArm", Some(2), [-0.18, 0.2, 0.0]),
            ("rightLowerArm", Some(8), [-0.25, 0.0, 0.0]),
            ("rightHand", Some(9), [-0.22, 0.0, 0.0]),
            ("leftUpperLeg", Some(0), [0.09, -0.05, 0.0]),
            ("leftLowerLeg", Some(11), [0.0, -0.42, 0.0]),
            ("leftFoot", Some(12), [0.0, -0.4, 0.0]),
            ("rightUpperLeg", Some(0), [-0.09, -0.05, 0.0]),
            ("rightLowerLeg", Some(14), [0.0, -0.42, 0.0]),
            ("rightFoot", Some(15), [0.0, -0.4, 0.0]),
        ];
        // world places, for the quad and the inverse binds
        let mut world = vec![[0f32; 3]; bones.len()];
        for (i, (_, p, t)) in bones.iter().enumerate() {
            world[i] = match p {
                Some(p) => add(world[*p], *t),
                None => *t,
            };
        }
        let mut nodes: Vec<serde_json::Value> = bones
            .iter()
            .enumerate()
            .map(|(i, (name, _, t))| {
                let kids: Vec<usize> = bones
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.1 == Some(i))
                    .map(|(k, _)| k)
                    .collect();
                serde_json::json!({"name": name, "translation": t, "children": kids})
            })
            .collect();
        let mesh_node = nodes.len();
        nodes.push(serde_json::json!({"name": "body", "mesh": 0, "skin": 0}));
        // the quad along the left forearm (1 to 1.25 heads out), and a head top far up
        let (e, wr) = (world[6], world[7]);
        let pos: Vec<[f32; 3]> = vec![
            add(e, [0.0, -0.03, 0.0]),
            add(wr, [0.0, -0.03, 0.0]),
            add(wr, [0.0, 0.03, 0.0]),
            add(e, [0.0, 0.03, 0.0]),
            add(world[4], [0.0, 0.25, 0.0]),
            add(world[4], [0.05, 0.25, 0.0]),
            add(world[4], [0.0, 0.3, 0.0]),
        ];
        let joints: Vec<[u16; 4]> = vec![[6, 0, 0, 0]; 4]
            .into_iter()
            .chain(vec![[4, 0, 0, 0]; 3])
            .collect();
        let weights: Vec<[f32; 4]> = vec![[1.0, 0.0, 0.0, 0.0]; 7];
        let idx: Vec<u16> = vec![0, 1, 2, 0, 2, 3, 4, 5, 6];
        let target: Vec<[f32; 3]> = (0..7)
            .map(|i| if i == 6 { [0.0, 0.1, 0.0] } else { [0.0; 3] })
            .collect();
        let inv: Vec<[f32; 16]> = world
            .iter()
            .map(|w| {
                [
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -w[0], -w[1],
                    -w[2], 1.0,
                ]
            })
            .collect();
        let mut bin: Vec<u8> = Vec::new();
        let mut views = Vec::new();
        let mut push = |bytes: Vec<u8>, bin: &mut Vec<u8>| {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            views.push(serde_json::json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
            bin.extend(bytes);
            views.len() - 1
        };
        let f32s = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let vp = push(f32s(&pos.concat()), &mut bin);
        let vj = push(
            joints
                .iter()
                .flatten()
                .flat_map(|x| x.to_le_bytes())
                .collect(),
            &mut bin,
        );
        let vw = push(f32s(&weights.concat()), &mut bin);
        let vi = push(idx.iter().flat_map(|x| x.to_le_bytes()).collect(), &mut bin);
        let vt = push(f32s(&target.concat()), &mut bin);
        let vb = push(f32s(&inv.concat()), &mut bin);
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let human: serde_json::Map<String, serde_json::Value> = bones
            .iter()
            .enumerate()
            .map(|(i, (n, ..))| (n.to_string(), serde_json::json!({"node": i})))
            .collect();
        let json = serde_json::json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0, mesh_node]}],
            "nodes": nodes,
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": views,
            "accessors": [
                {"bufferView": vp, "componentType": 5126, "count": 7, "type": "VEC3"},
                {"bufferView": vj, "componentType": 5123, "count": 7, "type": "VEC4"},
                {"bufferView": vw, "componentType": 5126, "count": 7, "type": "VEC4"},
                {"bufferView": vi, "componentType": 5123, "count": 9, "type": "SCALAR"},
                {"bufferView": vt, "componentType": 5126, "count": 7, "type": "VEC3"},
                {"bufferView": vb, "componentType": 5126, "count": bones.len(), "type": "MAT4"},
            ],
            "meshes": [{"primitives": [{
                "attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2},
                "indices": 3,
                "targets": [{"POSITION": 4}],
            }]}],
            "skins": [{"joints": (0..bones.len()).collect::<Vec<_>>(), "inverseBindMatrices": 5}],
            "extensions": {"VRMC_vrm": {
                "specVersion": "1.0",
                "meta": {"name": "Tiny", "authors": ["Krayumi tests"], "allowRedistribution": true, "commercialUsage": "corporation", "licenseUrl": "https://vrm.dev/licenses/1.0/"},
                "humanoid": {"humanBones": human},
                "expressions": {"preset": {"happy": {"morphTargetBinds": [{"node": mesh_node, "index": 0, "weight": 1.0}]}}},
            }},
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
        out.extend(js);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(0x004E_4942u32.to_le_bytes());
        out.extend(bin);
        out
    }

    #[test]
    fn a_tiny_vrm_reads_hangs_its_arms_and_poses_with_the_mannequin() {
        let m = parse(&tiny_vrm(), None).unwrap();
        assert_eq!(m.licence.title, "Tiny");
        assert!(m.licence.redistribution);
        assert_eq!(m.expression_names(), vec!["happy".to_string()]);
        // the rig's arms hang down (as the mannequin's), the elbow below the shoulder
        let r = &m.rig;
        let (s, e) = (r.joints[body::L_SHOULDER].at, r.joints[body::L_ELBOW].at);
        assert!(e[1] < s[1] - 0.5 * len(sub(e, s)), "{s:?} {e:?}");
        assert!(e[0] > 0.0, "the left arm is on the left (+x)");
        // the forearm's quad follows the forearm: bent 90°, its far end moves
        let mut pose = rig::ready(Figure::Woman, 0);
        let rest = m.posed_mesh(&pose, &[], None);
        pose[body::L_ELBOW] = [90.0, 0.0, 0.0];
        let bent = m.posed_mesh(&pose, &[], None);
        let far = |mesh: &Vec<(Vec<V3>, Vec<V3>)>| mesh[0].0[1];
        assert!(len(sub(far(&bent), far(&rest))) > 0.3, "the hand end moved");
        // where the rig says the wrist is, the quad's wrist end is (they line up)
        let posed = r.pose(&pose);
        let wrist = posed[body::L_WRIST].1;
        let quad = mul(add(bent[0].0[1], bent[0].0[2]), 0.5);
        assert!(len(sub(quad, wrist)) < 0.02, "{quad:?} vs {wrist:?}");
        // happy lifts the head's top corner
        let happy = m.posed_mesh(&pose, &[("happy".into(), 1.0)], None);
        assert!(happy[0].0[6][1] > bent[0].0[6][1] + 0.05);
        // and it draws
        let d = m.draw(
            &pose,
            &[],
            None,
            &View::default(),
            200,
            300,
            Colours::Own,
            Close::default(),
            false,
            None,
        );
        assert!(d.rgba.chunks(4).filter(|p| p[3] > 0).count() > 50);
        assert!(d.joints.iter().any(|(j, ..)| *j == body::L_WRIST));
    }

    #[test]
    fn the_eyes_look_by_bone_or_by_expression() {
        let m = parse(&tiny_vrm(), None).unwrap();
        // (the tiny one has no eye bones: its look expressions, as much as asked)
        assert!(!m.look.bones);
        let (turn, looks) = m.eyes_for([0.5, -1.0]);
        assert!(turn.is_none());
        assert!(looks.contains(&("lookLeft".to_string(), 0.5)));
        assert!(looks.contains(&("lookDown".to_string(), 1.0)));
        assert_eq!(m.eyes_for([0.0, 0.0]), (None, vec![]));
        // a figure with eye bones turns them, a few degrees, left (+x) for +x
        let mut b = parse(&tiny_vrm(), None).unwrap();
        b.look = LookAt {
            bones: true,
            side: 10.0,
            up: 8.0,
            down: 8.0,
        };
        let (turn, looks) = b.eyes_for([1.0, 0.0]);
        assert!(looks.is_empty());
        let fwd = mv(&turn.unwrap(), [0.0, 0.0, 1.0]);
        assert!(fwd[0] > 0.15 && fwd[0] < 0.2, "{fwd:?}");
    }

    #[test]
    fn the_built_in_figures_are_all_there_and_pose() {
        for (id, _, name) in BUILTIN {
            let m = get(id).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(m.licence.title.replace(',', ""), name.replace(',', ""));
            assert!(m.licence.redistribution, "{name} may be passed on");
            assert_eq!(m.licence.use_, "Commercial use allowed", "{name}");
            assert_eq!(m.rig.joints.len(), body::COUNT, "{name}");
            for e in ["happy", "blink", "aa"] {
                assert!(
                    m.expression_names().iter().any(|n| n == e),
                    "{name} has {e}"
                );
            }
        }
        assert!(is_builtin("b0000004") && !is_builtin("0123456789abcdef"));
    }

    #[test]
    fn drawn_in_bands_the_picture_is_the_same_as_one_triangle_at_a_time() {
        // overlapping triangles of two parts, some across many bands, some off the picture
        let (bw, bh) = (97u32, 83u32);
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f32 / (1u64 << 31) as f32
        };
        let parts: Vec<(Vec<Px>, Vec<u32>)> = (0..2)
            .map(|_| {
                let proj: Vec<Px> = (0..90)
                    .map(|_| {
                        (
                            rnd() * 140.0 - 20.0,
                            rnd() * 120.0 - 20.0,
                            0.5 + rnd() * 3.0,
                        )
                    })
                    .collect();
                let idx = (0..90).map(|i| i as u32).collect();
                (proj, idx)
            })
            .collect();
        // one at a time
        let n = (bw * bh) as usize;
        let (mut d1, mut w1) = (vec![0f32; n], vec![(u32::MAX, 0u32); n]);
        for (pi, (proj, idx)) in parts.iter().enumerate() {
            for t in 0..idx.len() / 3 {
                raster(proj, idx, t, bw, bh, (0, bh), |x, y, _, z| {
                    let i = (y * bw + x) as usize;
                    if z > d1[i] {
                        d1[i] = z;
                        w1[i] = (pi as u32, t as u32);
                    }
                });
            }
        }
        // in bands
        let list: Vec<(u32, &[Px], &[u32])> = parts
            .iter()
            .enumerate()
            .map(|(pi, (p, i))| (pi as u32, &p[..], &i[..]))
            .collect();
        let (mut d2, mut w2) = (vec![0f32; n], vec![(u32::MAX, 0u32); n]);
        let rows = (BAND * bw) as usize;
        for (band, ((depth, what), tris)) in d2
            .chunks_mut(rows)
            .zip(w2.chunks_mut(rows))
            .zip(banded(&list, bw, bh))
            .enumerate()
        {
            let top = band as u32 * BAND;
            for (pi, t) in tris {
                let (proj, idx) = &parts[pi as usize];
                raster(
                    proj,
                    idx,
                    t as usize,
                    bw,
                    bh,
                    (top, top + BAND),
                    |x, y, _, z| {
                        let i = ((y - top) * bw + x) as usize;
                        if z > depth[i] {
                            depth[i] = z;
                            what[i] = (pi, t);
                        }
                    },
                );
            }
        }
        assert!(w1.iter().filter(|w| w.0 != u32::MAX).count() > n / 2);
        assert_eq!(d1, d2);
        assert_eq!(w1, w2);
    }

    #[test]
    fn a_model_without_a_skeleton_is_refused() {
        let glb = crate::shell::engine::paint3d::mesh::tests::triangle_glb();
        let e = parse(&glb, None).unwrap_err();
        assert!(e.contains("humanoid") || e.contains("skeleton"), "{e}");
    }

    /// A real VRoid model, when there's one to try (not in the repository: set
    /// `KRAYUMI_TEST_VRM` to a .vrm). Saves pictures when `PP_SAVE` is set.
    #[test]
    fn a_vroid_model_poses_if_there_is_one() {
        let Ok(path) = std::env::var("KRAYUMI_TEST_VRM") else {
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let t = std::time::Instant::now();
        let m = parse(&bytes, None).unwrap();
        eprintln!(
            "read in {:?}: {} triangles, {:?}",
            t.elapsed(),
            m.triangles(),
            m.licence
        );
        let mut pose = rig::ready(Figure::Woman, 0);
        let names = rig::ready_names(Figure::Woman);
        for (i, name) in names.iter().enumerate().take(6) {
            pose = rig::ready(Figure::Woman, i);
            let t = std::time::Instant::now();
            let d = m.draw(
                &pose,
                &[("happy".into(), 0.6)],
                None,
                &View::default(),
                600,
                800,
                Colours::Own,
                Close::default(),
                false,
                None,
            );
            eprintln!("{name}: drawn in {:?}", t.elapsed());
            if let Ok(dir) = std::env::var("PP_SAVE") {
                let img = image::RgbaImage::from_raw(600, 800, d.rgba).unwrap();
                img.save(format!("{dir}/vrm-{name}.png")).unwrap();
            }
        }
        let t = std::time::Instant::now();
        let _ = m.draw(
            &pose,
            &[],
            None,
            &View::default(),
            1000,
            800,
            Colours::Own,
            Close::default(),
            true,
            None,
        );
        eprintln!("fast 1000×800: {:?}", t.elapsed());
        if let Ok(dir) = std::env::var("PP_SAVE") {
            // the face close, no expression and happy
            let pose = rig::ready(Figure::Woman, 0);
            let v = View::default();
            let far = m.draw(
                &pose,
                &[],
                None,
                &v,
                600,
                800,
                Colours::Own,
                Close::default(),
                false,
                None,
            );
            let &(_, x, y) = far.joints.iter().find(|(j, ..)| *j == body::HEAD).unwrap();
            let c = Close::default().onto(5.0, [x - 300.0, y - 460.0]);
            for (n, faces) in [
                ("plain", vec![]),
                ("happy", vec![("happy".to_string(), 1.0)]),
            ] {
                let d = m.draw(
                    &pose,
                    &faces,
                    None,
                    &v,
                    600,
                    800,
                    Colours::Own,
                    c,
                    false,
                    None,
                );
                let img = image::RgbaImage::from_raw(600, 800, d.rgba).unwrap();
                img.save(format!("{dir}/vrm-face-{n}.png")).unwrap();
            }
        }
    }
}
