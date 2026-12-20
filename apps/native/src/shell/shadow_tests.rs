//! #1152: drop shadows take the theme's shadow colour, never its ink (the
//! dark themes' ink is light, which drew a white glow round menus and cards).

use std::path::Path;

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_shadow_is_drawn_in_the_ink_or_the_card_colour() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&here.join("src"), &mut files);
    rust_files(&here.join("../../crates/ui/src"), &mut files);
    let mut bad = Vec::new();
    for p in files {
        let s = std::fs::read_to_string(&p).unwrap();
        for (i, _) in s.match_indices(".shadow(") {
            // the quad this shadow is made of: back to its Quad::rect(, within one statement
            let Some(start) = s[..i].rfind("Quad::rect(") else {
                continue;
            };
            let quad = &s[start..i];
            if quad.contains(';') {
                continue;
            }
            if quad.contains(".ink,") || quad.contains(".ink)") || quad.contains(".card)") {
                let line = s[..i].matches('\n').count() + 1;
                bad.push(format!("{}:{line}", p.display()));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "shadows in the ink or card colour (use t.shadow(a)): {bad:#?}"
    );
}
