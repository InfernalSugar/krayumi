//! USD models (USDZ, USDA, USDC: Procreate's and Apple's format) read with the `openusd`
//! crate: every mesh on the composed stage with its place (its own and its parents'
//! transforms), its texture coordinates (the `texCoord2f` primvar: `st` first), and the
//! first picture a material names (a base colour's first). Polygons are made triangles.

use std::path::Path;

use openusd::{gf, usd, vt};

use super::mesh::{Loaded, MAX_TRIANGLES, Mat4, Mesh, apply, mul};

type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    format!("the USD model couldn't be read ({e})")
}

/// An attribute's value as authored (None: not there).
fn value(prim: &usd::Prim, name: &str) -> Option<vt::Value> {
    prim.attribute(name).get::<vt::Value>().ok().flatten()
}

fn vec3s(v: vt::Value) -> Option<Vec<[f32; 3]>> {
    match v {
        vt::Value::Vec3fVec(a) => Some(a.iter().map(|p| [p.x, p.y, p.z]).collect()),
        vt::Value::Vec3dVec(a) => Some(
            a.iter()
                .map(|p| [p.x as f32, p.y as f32, p.z as f32])
                .collect(),
        ),
        _ => None,
    }
}

fn vec2s(v: vt::Value) -> Option<Vec<[f32; 2]>> {
    match v {
        vt::Value::Vec2fVec(a) => Some(a.iter().map(|p| [p.x, p.y]).collect()),
        vt::Value::Vec2dVec(a) => Some(a.iter().map(|p| [p.x as f32, p.y as f32]).collect()),
        _ => None,
    }
}

fn ints(v: vt::Value) -> Option<Vec<i64>> {
    match v {
        vt::Value::IntVec(a) => Some(a.into_iter().map(i64::from).collect()),
        vt::Value::Int64Vec(a) => Some(a),
        vt::Value::UintVec(a) => Some(a.into_iter().map(i64::from).collect()),
        _ => None,
    }
}

fn vec3(v: &vt::Value) -> Option<[f32; 3]> {
    match v {
        vt::Value::Vec3f(p) => Some([p.x, p.y, p.z]),
        vt::Value::Vec3d(p) => Some([p.x as f32, p.y as f32, p.z as f32]),
        _ => None,
    }
}

fn scalar(v: &vt::Value) -> Option<f32> {
    match v {
        vt::Value::Float(x) => Some(*x),
        vt::Value::Double(x) => Some(*x as f32),
        _ => None,
    }
}

/// A turn of `deg` degrees about axis `k` (0 x, 1 y, 2 z), column-major.
fn rot(k: usize, deg: f32) -> Mat4 {
    let (s, c) = deg.to_radians().sin_cos();
    let mut m = super::mesh::IDENTITY;
    let (a, b) = match k {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    };
    m[a * 4 + a] = c;
    m[a * 4 + b] = s;
    m[b * 4 + a] = -s;
    m[b * 4 + b] = c;
    m
}

/// One transform op (`xformOp:<kind>[:suffix]`) as a matrix (None: one this doesn't read).
fn op_matrix(op: &str, v: &vt::Value) -> Option<Mat4> {
    let kind = op.strip_prefix("xformOp:")?.split(':').next()?;
    let mut m = super::mesh::IDENTITY;
    match kind {
        "translate" => {
            let t = vec3(v)?;
            m[12..15].copy_from_slice(&t);
        }
        "scale" => {
            let s = vec3(v).or_else(|| scalar(v).map(|s| [s; 3]))?;
            for k in 0..3 {
                m[k * 4 + k] = s[k];
            }
        }
        "rotateX" | "rotateY" | "rotateZ" => {
            let k = (kind.as_bytes()[6] - b'X') as usize;
            m = rot(k, scalar(v)?);
        }
        "transform" => {
            // (USD's rows for row vectors are these columns)
            let vt::Value::Matrix4d(gf::Mat4d(a)) = v else {
                return None;
            };
            for (o, x) in m.iter_mut().zip(a.iter()) {
                *o = *x as f32;
            }
        }
        "orient" => {
            let (w, x, y, z) = match v {
                vt::Value::Quatf(q) => (q.w, q.x, q.y, q.z),
                vt::Value::Quatd(q) => (q.w as f32, q.x as f32, q.y as f32, q.z as f32),
                _ => return None,
            };
            m = super::mesh::quat_matrix(x, y, z, w);
        }
        k if k.len() == 9 && k.starts_with("rotate") => {
            // rotateXYZ: X first, then Y, then Z
            let a = vec3(v)?;
            for c in k[6..].bytes() {
                let i = (c.wrapping_sub(b'X')) as usize;
                if i > 2 {
                    return None;
                }
                m = mul(&rot(i, a[i]), &m);
            }
        }
        _ => return None,
    }
    Some(m)
}

/// A prim's own transform (its ops in order: the last is done to points first).
fn local(prim: &usd::Prim) -> Mat4 {
    let Some(vt::Value::TokenVec(order)) = value(prim, "xformOpOrder") else {
        return super::mesh::IDENTITY;
    };
    let mut m = super::mesh::IDENTITY;
    for op in &order {
        let op = op.as_str();
        if op == "!resetXformStack!" {
            m = super::mesh::IDENTITY;
            continue;
        }
        // (an inverted op: left out)
        if op.starts_with("!invert!") {
            continue;
        }
        if let Some(om) = value(prim, op).and_then(|v| op_matrix(op, &v)) {
            m = mul(&m, &om);
        }
    }
    m
}

/// A prim's place in the world: its parents' transforms, then its own.
fn world(prim: &usd::Prim) -> Mat4 {
    let mut chain = vec![prim.clone()];
    while let Some(p) = chain.last().and_then(|p| p.parent()) {
        if chain.len() > 256 {
            break;
        }
        chain.push(p);
    }
    chain
        .iter()
        .rev()
        .fold(super::mesh::IDENTITY, |m, p| mul(&m, &local(p)))
}

/// A primvar's values for each corner of each face: `per_corner` (faceVarying), per point
/// (vertex, varying), per face (uniform) or one (constant); through its `:indices` if it has
/// them.
fn primvar<T: Copy>(
    prim: &usd::Prim,
    name: &str,
    vals: Vec<T>,
    counts: &[i64],
    corners: &[i64],
) -> Option<Vec<T>> {
    let idx = value(prim, &format!("{name}:indices")).and_then(ints);
    let at = |i: usize| -> Option<T> {
        match &idx {
            Some(ix) => vals.get(usize::try_from(*ix.get(i)?).ok()?).copied(),
            None => vals.get(i).copied(),
        }
    };
    let interp = prim
        .attribute(name)
        .metadata::<vt::Value>("interpolation")
        .ok()
        .flatten()
        .and_then(|v| match v {
            vt::Value::Token(t) => Some(t.as_str().to_string()),
            _ => None,
        })
        .unwrap_or_else(|| "vertex".into());
    let mut out = Vec::with_capacity(corners.len());
    let mut c = 0usize;
    for (f, &n) in counts.iter().enumerate() {
        for _ in 0..n.max(0) {
            out.push(match interp.as_str() {
                "faceVarying" => at(c)?,
                "uniform" => at(f)?,
                "constant" => at(0)?,
                _ => at(usize::try_from(*corners.get(c)?).ok()?)?,
            });
            c += 1;
        }
    }
    Some(out)
}

/// The mesh prim's triangles, put in the world, added to `out`.
fn add_mesh(prim: &usd::Prim, out: &mut Mesh) -> R<()> {
    let Some(points) = value(prim, "points").and_then(vec3s) else {
        return Ok(());
    };
    let counts = value(prim, "faceVertexCounts")
        .and_then(ints)
        .unwrap_or_default();
    let corners = value(prim, "faceVertexIndices")
        .and_then(ints)
        .unwrap_or_default();
    if counts.iter().map(|&n| n.max(0)).sum::<i64>() != corners.len() as i64 {
        return Err(err("a mesh's faces don't add up"));
    }
    // the texture coordinates: st, else the first texCoord2f primvar
    let names: Vec<String> = prim
        .property_names()
        .map_err(err)?
        .iter()
        .map(|t| t.as_str().to_string())
        .collect();
    let mut uv_names: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with("primvars:") && !n.ends_with(":indices"))
        .collect();
    uv_names.sort_by_key(|n| {
        !matches!(
            n.as_str(),
            "primvars:st" | "primvars:st0" | "primvars:UVMap"
        )
    });
    let uv = uv_names.iter().find_map(|n| {
        let v = value(prim, n).and_then(vec2s)?;
        primvar(prim, n, v, &counts, &corners)
    });
    let normals = value(prim, "normals")
        .and_then(vec3s)
        .and_then(|v| primvar(prim, "normals", v, &counts, &corners));
    let m = world(prim);
    let mut c = 0usize;
    for &n in &counts {
        let n = n.max(0) as usize;
        let corner = |k: usize| -> R<([f32; 3], [f32; 2], [f32; 3])> {
            let i = c + k;
            let p = usize::try_from(corners[i])
                .ok()
                .and_then(|pi| points.get(pi))
                .ok_or_else(|| err("a face names a point it doesn't have"))?;
            let t = uv.as_ref().map_or([0.0; 2], |u| [u[i][0], 1.0 - u[i][1]]);
            let nn = normals.as_ref().map_or([0.0; 3], |v| apply(&m, v[i], 0.0));
            Ok((apply(&m, *p, 1.0), t, nn))
        };
        for k in 1..n.saturating_sub(1) {
            for q in [0, k, k + 1] {
                let (p, t, nn) = corner(q)?;
                out.pos.push(p);
                out.uv.push(t);
                out.nrm.push(nn);
            }
        }
        c += n;
        if out.triangles() > MAX_TRIANGLES {
            return Err(format!("the model has over {MAX_TRIANGLES} triangles"));
        }
    }
    Ok(())
}

/// A picture's bytes from its asset path: inside the package (`pkg.usdz[tex.png]`) or a
/// file beside the model.
fn picture_bytes(model: &Path, a: &openusd::sdf::AssetPath) -> Option<Vec<u8>> {
    let r = a.resolved_path().unwrap_or(a.asset_path());
    // (only files in the model's own folder: see [`super::mesh::beside`])
    let dir = model.parent()?;
    if let Some((pkg, inner)) = r.strip_suffix(']').and_then(|r| r.split_once('[')) {
        let pkg = super::mesh::beside(dir, pkg)?;
        let mut ar = openusd::usdz::Archive::open(pkg.to_str()?).ok()?;
        return ar.entry(inner).ok().map(|b| b.to_vec());
    }
    if model
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("usdz"))
    {
        let mut ar = openusd::usdz::Archive::open(model).ok()?;
        let inner = a.asset_path().trim_start_matches("./");
        if let Ok(b) = ar.entry(inner) {
            return Some(b.to_vec());
        }
    }
    let p = if Path::new(r).is_absolute() {
        super::mesh::beside(dir, r)?
    } else {
        super::mesh::beside(dir, a.asset_path())?
    };
    std::fs::read(p).ok()
}

/// Reads a USD model (USDZ, USDA or USDC).
pub fn read(path: &Path) -> R<Loaded> {
    let stage = usd::Stage::open(path.to_str().ok_or_else(|| err("its name"))?).map_err(err)?;
    let mut paths = Vec::new();
    stage
        .traverse(usd::PrimPredicate::DEFAULT, |p| paths.push(p.clone()))
        .map_err(err)?;
    let mut mesh = Mesh::default();
    // pictures materials name: (is a base colour's, its asset path)
    let mut pictures: Vec<(bool, openusd::sdf::AssetPath)> = Vec::new();
    for p in paths {
        let Ok(prim) = stage.prim(p.clone()) else {
            continue;
        };
        match prim.type_name().ok().flatten().as_ref().map(|t| t.as_str()) {
            Some("Mesh") => add_mesh(&prim, &mut mesh)?,
            Some("Shader") => {
                if let Some(vt::Value::AssetPath(a)) = value(&prim, "inputs:file") {
                    let name = p.as_str().to_ascii_lowercase();
                    let base = ["diffuse", "albedo", "base", "color", "colour"]
                        .iter()
                        .any(|k| name.contains(k));
                    pictures.push((base, a));
                }
            }
            _ => {}
        }
    }
    if mesh.pos.is_empty() {
        return Err("the USD model has no meshes".into());
    }
    mesh.fill_normals();
    pictures.sort_by_key(|p| !p.0);
    let texture = pictures.iter().find_map(|(_, a)| {
        let img = super::mesh::picture(&picture_bytes(path, a)?, super::mesh::TEXTURE_SIDE_MOST)?
            .to_rgba8();
        Some((img.width(), img.height(), img.into_raw()))
    });
    Ok(Loaded { mesh, texture })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A USDA: a square under a moved and scaled Xform, its st faceVarying through indices,
    /// a material naming a picture beside it.
    const SQUARE: &str = r#"#usda 1.0
(
    upAxis = "Y"
)

def Xform "Root"
{
    double3 xformOp:translate = (0, 5, 0)
    float3 xformOp:scale = (2, 2, 2)
    uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:scale"]

    def Mesh "Square"
    {
        int[] faceVertexCounts = [4]
        int[] faceVertexIndices = [0, 1, 2, 3]
        point3f[] points = [(-1, -1, 0), (1, -1, 0), (1, 1, 0), (-1, 1, 0)]
        texCoord2f[] primvars:st = [(0, 0), (1, 0), (1, 1), (0, 1)] (
            interpolation = "faceVarying"
        )
        int[] primvars:st:indices = [0, 1, 2, 3]
    }

    def Shader "DiffuseTexture"
    {
        uniform token info:id = "UsdUVTexture"
        asset inputs:file = @blue.png@
    }
}
"#;

    #[test]
    fn a_usda_reads_with_its_place_texture_coordinates_and_picture() {
        let d = std::env::temp_dir().join(format!("krayumi-usd-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("sq.usda"), SQUARE).unwrap();
        image::save_buffer(
            d.join("blue.png"),
            &[0, 0, 255, 255].repeat(4),
            2,
            2,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let l = read(&d.join("sq.usda")).unwrap();
        assert_eq!(l.mesh.triangles(), 2);
        // scaled by 2, then moved up 5
        assert_eq!(l.mesh.pos[0], [-2.0, 3.0, 0.0]);
        assert_eq!(l.mesh.pos[2], [2.0, 7.0, 0.0]);
        // top-down: st (0, 0) is the picture's bottom-left
        assert_eq!(l.mesh.uv[0], [0.0, 1.0]);
        assert_eq!(l.mesh.uv[2], [1.0, 0.0]);
        let (w, h, px) = l.texture.expect("its picture");
        assert_eq!((w, h, &px[..4]), (2, 2, &[0u8, 0, 255, 255][..]));
        std::fs::remove_dir_all(&d).ok();
    }

    /// The same square as binary USDC inside a USDZ with its picture (Procreate's and
    /// Apple's way).
    #[test]
    fn a_usdz_with_a_binary_layer_reads_with_its_picture() {
        use openusd::sdf;
        let d = std::env::temp_dir().join(format!("krayumi-usdz-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("sq.usda"), SQUARE).unwrap();
        let layer = sdf::Layer::open(d.join("sq.usda").to_str().unwrap()).unwrap();
        let usdc = sdf::LayerRegistry::find_by_extension("usdc").unwrap();
        let mut bin = std::io::Cursor::new(Vec::new());
        usdc.write(layer.data(), &mut bin).unwrap();
        let bin = bin.into_inner();
        let mut png = Vec::new();
        image::RgbaImage::from_raw(1, 1, vec![0, 0, 255, 255])
            .unwrap()
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut ar = openusd::usdz::ArchiveWriter::create(d.join("sq.usdz")).unwrap();
        ar.add_layer("sq.usdc", &bin).unwrap();
        ar.add_layer("blue.png", &png).unwrap();
        ar.finish().unwrap();
        std::fs::remove_file(d.join("sq.usda")).unwrap();
        let l = super::super::mesh::read_file(&d.join("sq.usdz")).unwrap();
        assert_eq!(l.mesh.triangles(), 2);
        assert_eq!(l.mesh.pos[2], [2.0, 7.0, 0.0]);
        assert_eq!(
            l.texture.expect("its picture, from the package").2,
            vec![0, 0, 255, 255]
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn rotation_ops_turn_points_the_usd_way() {
        let m = op_matrix("xformOp:rotateZ", &vt::Value::Float(90.0)).unwrap();
        let p = apply(&m, [1.0, 0.0, 0.0], 1.0);
        assert!((p[0]).abs() < 1e-5 && (p[1] - 1.0).abs() < 1e-5, "{p:?}");
        // rotateXYZ: X first, then Z
        let v = vt::Value::Vec3f(gf::Vec3f {
            x: 90.0,
            y: 0.0,
            z: 90.0,
        });
        let m = op_matrix("xformOp:rotateXYZ", &v).unwrap();
        // y → (X 90) z → (Z 90) z
        let p = apply(&m, [0.0, 1.0, 0.0], 1.0);
        assert!((p[2] - 1.0).abs() < 1e-5, "{p:?}");
    }
}
