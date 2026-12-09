//! The brush library's files (`apps/web/static/brushes`, and the private packs' when they're
//! there), compiled in: a community brush made from a library brush is drawn from it (#757).

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/static/brushes");
    let mut out = String::from(
        "/// The library's brushes: (id, .myb).\npub static LIBRARY: &[(&str, &str)] = &[\n",
    );
    let mut seen = std::collections::HashSet::new();
    for (manifest, default_dir) in [
        (dir.join("manifest.json"), None),
        (dir.join("packs").join("manifest.json"), Some("packs")),
    ] {
        println!("cargo:rerun-if-changed={}", manifest.display());
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let m: serde_json::Value = serde_json::from_str(&text).expect("a brush manifest is JSON");
        for b in m["brushes"].as_array().into_iter().flatten() {
            let Some(id) = b["id"].as_str() else { continue };
            let plain = |s: &str| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            };
            if !plain(id) || !seen.insert(id.to_string()) {
                continue;
            }
            // (as the app finds each file: its folder, else the packs' own)
            let sub = b["dir"].as_str().filter(|d| plain(d)).or(default_dir);
            let file = match sub {
                Some(sub) => dir.join(sub).join(format!("{id}.myb")),
                None => dir.join(format!("{id}.myb")),
            };
            let Ok(file) = file.canonicalize() else {
                continue;
            };
            println!("cargo:rerun-if-changed={}", file.display());
            writeln!(
                out,
                "    ({id:?}, include_str!({:?})),",
                file.display().to_string()
            )
            .unwrap();
        }
    }
    out.push_str("];\n");
    std::fs::write(
        Path::new(&std::env::var("OUT_DIR").unwrap()).join("library.rs"),
        out,
    )
    .expect("written");
}
