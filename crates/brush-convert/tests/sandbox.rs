//! The converter's process locks itself down (S21-T04): trying to open a file, write one,
//! use the network, start a program or a thread kills it; memory is capped.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_krayumi-brush-convert");
const MYB: &[u8] = br#"{"version":3,"settings":{"opaque":{"base_value":0.9,"inputs":{}}}}"#;

fn run(args: &[&str], input: &[u8]) -> (std::process::ExitStatus, String) {
    let mut c = Command::new(BIN)
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(input).unwrap();
    let out = c.wait_with_output().unwrap();
    (
        out.status,
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn it_converts_inside_the_sandbox() {
    let (status, out) = run(&["--name", "soft.myb"], MYB);
    assert!(status.success(), "{status:?} {out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (v["ok"].as_bool(), v["brushes"].as_u64()),
        (Some(true), Some(1))
    );
}

#[test]
fn a_bad_file_is_a_refusal_with_a_message() {
    let (status, out) = run(&["--name", "x.myb"], b"{");
    assert_eq!(status.code(), Some(2));
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["message"].as_str().unwrap().contains("JSON"), "{out}");
}

#[test]
fn every_way_out_kills_the_process() {
    for what in ["open", "write-file", "network", "exec", "thread"] {
        let (status, out) = run(&["--name", "x.myb", "--try-escape", what], MYB);
        assert_eq!(
            status.signal(),
            Some(libc::SIGSYS),
            "{what}: {status:?} {out}"
        );
        assert!(!out.contains("ESCAPED"), "{what}");
    }
    assert!(!std::path::Path::new("/tmp/krayumi-escape").exists());
}

#[test]
fn memory_is_capped() {
    let (status, out) = run(&["--name", "x.myb", "--try-escape", "memory"], MYB);
    assert!(
        !status.success() && !out.contains("ESCAPED"),
        "{status:?} {out}"
    );
}

#[test]
fn pictures_decode_and_reencode_inside_the_sandbox() {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(1500, 40, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let (status, out) = run(&["--name", "tip.png"], &png);
    assert!(status.success(), "{status:?} {out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["scan"]["pictures"].as_array().unwrap().len(), 1);
}

#[test]
fn hashes_only_lists_every_file_inside_whatever_the_name() {
    // a stored zip with one file "a.txt" = "abc" (not a brush: hashed all the same)
    let mut z = Vec::new();
    let data = b"abc";
    let local_at = 0u32;
    z.extend(0x0403_4b50u32.to_le_bytes());
    z.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    z.extend((data.len() as u32).to_le_bytes());
    z.extend((data.len() as u32).to_le_bytes());
    z.extend(5u16.to_le_bytes());
    z.extend(0u16.to_le_bytes());
    z.extend(b"a.txt");
    z.extend(data);
    let cd_at = z.len() as u32;
    let mut cd = Vec::new();
    cd.extend(0x0201_4b50u32.to_le_bytes());
    cd.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    cd.extend((data.len() as u32).to_le_bytes());
    cd.extend((data.len() as u32).to_le_bytes());
    cd.extend(5u16.to_le_bytes());
    cd.extend([0; 12]);
    cd.extend(local_at.to_le_bytes());
    cd.extend(b"a.txt");
    z.extend(&cd);
    z.extend(0x0605_4b50u32.to_le_bytes());
    z.extend([0, 0, 0, 0, 1, 0, 1, 0]);
    z.extend((cd.len() as u32).to_le_bytes());
    z.extend(cd_at.to_le_bytes());
    z.extend([0, 0]);
    let (status, out) = run(&["--name", "renamed.exe", "--hashes-only"], &z);
    assert!(status.success(), "{status:?} {out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["inner"][0]["name"], "a.txt");
    assert_eq!(
        v["inner"][0]["sha256"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let (_, out) = run(&["--hashes-only"], b"not a zip");
    assert_eq!(out.trim(), r#"{"inner":[],"ok":true}"#);
}

/// Each brush's stroke picture (#757), drawn inside the sandbox by the engine (its helper
/// threads started before the lock-down): a big picture tip, a brush made from a library
/// brush, and one from a library brush the website doesn't have (no picture).
#[test]
fn stroke_previews_are_drawn_inside_the_sandbox() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut png = Vec::new();
    image::GrayImage::from_fn(900, 900, |x, y| {
        let d = (x as i64 - 450).pow(2) + (y as i64 - 450).pow(2);
        image::Luma([if d < 400 * 400 { 0 } else { 255 }])
    })
    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
    .unwrap();
    let (status, out) = run(&["--name", "big tip.png", "--previews"], &png);
    assert!(status.success(), "{status:?} {out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let previews = v["previews"].as_array().unwrap();
    assert_eq!(previews.len(), 1);
    let pic = image::load_from_memory(&b64.decode(previews[0].as_str().unwrap()).unwrap())
        .unwrap()
        .to_rgb8();
    assert_eq!(pic.dimensions(), (112, 112));
    let inked = pic.pixels().filter(|p| p[0] < 128).count();
    assert!(inked > 300, "{inked}");

    let set = serde_json::json!({"krayumiBrushSet": 1, "brushes": [
        {"mine": {"name": "Softer pencil", "base": "deevad-2b-pencil", "tweaks": {"size": 6.0}}},
        {"mine": {"name": "Lost", "base": "not-a-library-brush", "tweaks": {}}},
    ]});
    let (status, out) = run(
        &["--name", "mine.krayumibrushes", "--previews"],
        set.to_string().as_bytes(),
    );
    assert!(status.success(), "{status:?} {out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let previews = v["previews"].as_array().unwrap();
    assert!(previews[0].is_string(), "{out}");
    assert!(previews[1].is_null(), "{out}");
    // (without asking for them: none)
    let (_, out) = run(&["--name", "big tip.png"], &png);
    assert!(!out.contains("\"previews\""));
}

#[test]
fn asking_for_previews_still_kills_any_way_out() {
    for what in ["open", "exec", "thread"] {
        let (status, out) = run(
            &["--name", "x.myb", "--previews", "--try-escape", what],
            MYB,
        );
        assert_eq!(
            status.signal(),
            Some(libc::SIGSYS),
            "{what}: {status:?} {out}"
        );
    }
}
