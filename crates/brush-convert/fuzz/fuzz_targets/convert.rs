//! `cargo +nightly fuzz run convert` (from crates/brush-convert): every brush format's
//! reader on arbitrary bytes. The first byte picks the format.
#![no_main]
use libfuzzer_sys::fuzz_target;

const NAMES: [&str; 13] = [
    "a.myb", "a.krayumibrushes", "a.abr", "a.brush", "a.brushset", "a.bundle", "a.kpp", "a.gbr",
    "a.vbr", "a.png", "a.jpg", "a.webp", "a.jpeg",
];

fuzz_target!(|data: &[u8]| {
    if let Some((&pick, rest)) = data.split_first() {
        let _ = krayumi_brush_convert::convert(NAMES[pick as usize % NAMES.len()], rest, 100);
    }
});
