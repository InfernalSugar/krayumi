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
