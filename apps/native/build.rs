//! The brush library: the current app's bundled brushes (`apps/web/static/brushes`), listed
//! from its `manifest.json` and compiled in (each brush file as text, parsed when first used).

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/static/brushes");
    let manifest = dir.join("manifest.json");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).expect("the brush manifest");
    let m: serde_json::Value = serde_json::from_str(&text).expect("the brush manifest is JSON");
    let s = |v: &serde_json::Value, k: &str| v[k].as_str().expect(k).to_string();
    let mut out = String::new();
    out.push_str("/// The library's categories (id, name), in the current app's order.\n");
    out.push_str("pub static CATEGORIES: &[(&str, &str)] = &[\n");
    for c in m["categories"].as_array().expect("categories") {
        writeln!(out, "    ({:?}, {:?}),", s(c, "id"), s(c, "name")).unwrap();
    }
    out.push_str("];\n\n");
    out.push_str("/// Every bundled brush, in the manifest's order.\n");
    out.push_str("pub static BRUSHES: &[Bundled] = &[\n");
    for b in m["brushes"].as_array().expect("brushes") {
        let id = s(b, "id");
        assert!(
            id.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
            "a brush id: {id}"
        );
        let file = dir.join(format!("{id}.myb"));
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
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("brush_library.rs");
    std::fs::write(dest, out).expect("written");
}
