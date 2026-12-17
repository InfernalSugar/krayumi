// (a build script stops the build when what it builds from is broken: that's how it says so)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! The brush library: the current app's bundled brushes (`assets/brushes`), listed
//! from its `manifest.json` and compiled in (each brush file as text, parsed when first used).

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    windows_resources();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brushes");
    let manifest = dir.join("manifest.json");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).expect("the brush manifest");
    let mut m: serde_json::Value = serde_json::from_str(&text).expect("the brush manifest is JSON");
    // the private brush packs (git-ignored `packs/`, built from their own repo), when here:
    // added on as the current app adds them (`addPacks` in packages/paint/src/brushes.ts)
    let packs = dir.join("packs").join("manifest.json");
    println!("cargo:rerun-if-changed={}", packs.display());
    if let Ok(text) = std::fs::read_to_string(&packs) {
        let extra: serde_json::Value =
            serde_json::from_str(&text).expect("the packs' manifest is JSON");
        add_packs(&mut m, &extra);
    }
    std::fs::write(
        Path::new(&std::env::var("OUT_DIR").unwrap()).join("brush_manifest.json"),
        serde_json::to_string(&m).unwrap(),
    )
    .expect("written");
    let s = |v: &serde_json::Value, k: &str| v[k].as_str().expect(k).to_string();
    let mut out = String::new();
    out.push_str("/// The library's categories (id, name), in the current app's order.\n");
    out.push_str("pub static BUILT_CATEGORIES: &[(&str, &str)] = &[\n");
    for c in m["categories"].as_array().expect("categories") {
        writeln!(out, "    ({:?}, {:?}),", s(c, "id"), s(c, "name")).unwrap();
    }
    out.push_str("];\n\n");
    out.push_str("/// Every bundled brush, in the manifest's order.\n");
    out.push_str("pub static BUILT_BRUSHES: &[Bundled] = &[\n");
    for b in m["brushes"].as_array().expect("brushes") {
        let id = s(b, "id");
        assert!(
            id.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
            "a brush id: {id}"
        );
        let file = match b["dir"].as_str() {
            Some(sub) => dir.join(sub).join(format!("{id}.myb")),
            None => dir.join(format!("{id}.myb")),
        };
        assert!(file.exists(), "{} is missing", file.display());
        println!("cargo:rerun-if-changed={}", file.display());
        writeln!(
            out,
            "    Bundled {{ id: {:?}, name: {:?}, author: {:?}, category: {:?}, myb: include_str!({:?}) }},",
            id,
            s(b, "name"),
            s(b, "author"),
            s(b, "category"),
            file.canonicalize().expect("the brush file").display().to_string(),
        )
        .unwrap();
    }
    out.push_str("];\n\n");
    out.push_str("/// The brush manifest as built in (the current app's, plus the private packs when here).\n");
    out.push_str("pub static MANIFEST: &str = include_str!(concat!(env!(\"OUT_DIR\"), \"/brush_manifest.json\"));\n");
    // the library's pictures (stamps, tips, grains: as the current app serves them from
    // gen/, the packs' packs/gen/ and textures/), compiled in as PNG
    out.push_str(
        "/// The library's pictures (id, kind, w, h, PNG), as the current app has them.\n",
    );
    out.push_str("pub static PICTURES: &[LibPicture] = &[\n");
    let mut seen = std::collections::HashSet::new();
    for sub in ["gen", "packs/gen", "textures"] {
        let list = dir.join(sub).join("manifest.json");
        println!("cargo:rerun-if-changed={}", list.display());
        let Ok(text) = std::fs::read_to_string(&list) else {
            continue;
        };
        let list: serde_json::Value = serde_json::from_str(&text).expect("a pictures list");
        for e in list.as_array().into_iter().flatten() {
            let (Some(id), Some(file)) = (e["id"].as_str(), e["file"].as_str()) else {
                continue;
            };
            let ok = id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                && !file.contains('/')
                && !file.contains("..");
            let path = dir.join(sub).join(file);
            if !ok || !path.exists() || !seen.insert(id.to_string()) {
                continue;
            }
            writeln!(
                out,
                "    LibPicture {{ id: {:?}, kind: {:?}, w: {}, h: {}, png: include_bytes!({:?}) }},",
                id,
                e["kind"].as_str().unwrap_or("tip"),
                e["w"].as_u64().unwrap_or(0),
                e["h"].as_u64().unwrap_or(0),
                path.canonicalize().expect("a picture").display().to_string(),
            )
            .unwrap();
        }
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("brush_library.rs");
    std::fs::write(dest, out).expect("written");
}

/// The packs' categories after the app's, their brushes after the app's last pack brush
/// (each with the folder its file is in), their packs after the app's.
fn add_packs(m: &mut serde_json::Value, extra: &serde_json::Value) {
    use serde_json::Value;
    let ids = |v: &Value, k: &str| -> std::collections::HashSet<String> {
        v[k].as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x["id"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (have_b, have_c) = (ids(m, "brushes"), ids(m, "categories"));
    let brushes: Vec<Value> = extra["brushes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["id"].as_str().is_some_and(|id| !have_b.contains(id)))
        .map(|b| {
            let mut b = b.clone();
            let ok = b["dir"].as_str().is_some_and(|d| {
                !d.is_empty()
                    && d.bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            });
            if !ok {
                b["dir"] = Value::from("packs");
            }
            b
        })
        .collect();
    let list = m["brushes"].as_array_mut().expect("brushes");
    let at = list
        .iter()
        .rposition(|b| b.get("pack").is_some_and(|p| !p.is_null()))
        .map_or(0, |i| i + 1);
    list.splice(at..at, brushes);
    let cats = m["categories"].as_array_mut().expect("categories");
    cats.extend(
        extra["categories"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["id"].as_str().is_some_and(|id| !have_c.contains(id)))
            .cloned(),
    );
    let more: Vec<Value> = extra["packs"].as_array().cloned().unwrap_or_default();
    match m.get_mut("packs").and_then(|p| p.as_array_mut()) {
        Some(p) => p.extend(more),
        None => m["packs"] = Value::from(more),
    }
}

/// Windows: the icon (resource 1: the window's and the taskbar's) and the version details
/// Explorer shows, built into the .exe.
fn windows_resources() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/icons/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id(&icon.to_string_lossy(), "1")
        .set("ProductName", "Krayumi beta")
        .set("FileDescription", "Krayumi beta")
        .set("CompanyName", "Krayumi")
        .set("LegalCopyright", "Krayumi");
    // (cross-building from Linux: MinGW's windres)
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") && cfg!(not(windows)) {
        res.set_windres_path("x86_64-w64-mingw32-windres");
        res.set_ar_path("x86_64-w64-mingw32-ar");
    }
    if let Err(e) = res.compile() {
        println!("cargo:warning=the .exe's icon and details: {e}");
    }
}
