//! `krayumi-brush-convert --name <file name> [--max <brushes>] [--previews]` (`--previews`:
//! each brush's stroke picture too, #757), or `--hashes-only` (every
//! file inside a zip, hashed: S21-T06)
//!
//! Reads one uploaded brush file on standard input, locks itself down
//! ([`krayumi_brush_convert::sandbox`]), converts it, and writes one line of JSON:
//! `{"ok":true,"brushes":n,"names":[…],"files":[{"path","kind","data"}]}` (exit 0), or
//! `{"ok":false,"message":"…"}` (exit 2). The website (`lib/server/brush-convert.ts`) runs it
//! with no environment and a time limit, and keeps nothing but this answer.
use std::io::{Read, Write};

/// The biggest upload (a subscriber's) and a little room.
const MAX_INPUT: u64 = 52_000_000;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let name = arg("--name").unwrap_or_default();
    let max: usize = arg("--max")
        .and_then(|m| m.parse().ok())
        .unwrap_or(50)
        // (one past the biggest pack, 100: the site reads one more to refuse a file with too many)
        .clamp(1, 101);

    let mut bytes = Vec::new();
    if std::io::stdin()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        answer_error("couldn't read the upload");
    }
    if bytes.len() as u64 > MAX_INPUT {
        answer_error("the file is too big");
    }

    // each brush's stroke picture as well (#757): the engine's helper threads start now,
    // before the lock-down (which forbids starting any)
    let previews = args.iter().any(|a| a == "--previews");
    if previews
        && rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build_global()
            .is_err()
    {
        answer_error("the converter couldn't start");
    }

    if let Err(e) = krayumi_brush_convert::sandbox::lock_down() {
        // never convert unprotected
        answer_error(&format!("the converter couldn't lock itself down: {e}"));
    }

    // the hashes of every file inside, alone (S21-T06)
    if args.iter().any(|a| a == "--hashes-only") {
        let inner = krayumi_brush_convert::scan::inner_hashes(&bytes);
        let answer = serde_json::json!({
            "ok": true,
            "inner": inner.iter().map(|i| serde_json::json!({
                "name": i.name, "size": i.size, "md5": i.md5, "sha1": i.sha1, "sha256": i.sha256
            })).collect::<Vec<_>>(),
        });
        let mut out = std::io::stdout().lock();
        let _ = serde_json::to_writer(&mut out, &answer);
        let _ = out.write_all(b"\n");
        let _ = out.flush();
        std::process::exit(0);
    }

    // blurred previews of every picture, for the owner's review (S21-T09)
    if args.iter().any(|a| a == "--review") {
        let answer = match std::panic::catch_unwind(|| review(&name, &bytes)) {
            Ok(Ok(pictures)) => serde_json::json!({ "ok": true, "pictures": pictures }),
            Ok(Err(e)) => serde_json::json!({ "ok": false, "message": e }),
            Err(_) => serde_json::json!({ "ok": false, "message": "the file is damaged" }),
        };
        let mut out = std::io::stdout().lock();
        let _ = serde_json::to_writer(&mut out, &answer);
        let _ = out.write_all(b"\n");
        let _ = out.flush();
        std::process::exit(0);
    }

    // (for the sandbox's own checks: each of these must kill the process)
    if let Some(what) = arg("--try-escape") {
        try_escape(&what);
    }

    let answer =
        match std::panic::catch_unwind(|| krayumi_brush_convert::convert(&name, &bytes, max)) {
            Ok(Ok(pack)) => {
                let mut answer = pack.to_json();
                if previews {
                    use base64::Engine;
                    let b64 = base64::engine::general_purpose::STANDARD;
                    // (a brush the engine can't draw just has none)
                    let drawn = std::panic::catch_unwind(|| krayumi_brush_convert::previews(&pack))
                        .unwrap_or_default();
                    answer["previews"] = drawn
                        .iter()
                        .map(|p| p.as_ref().map(|p| b64.encode(p)))
                        .collect();
                }
                answer
            }
            Ok(Err(e)) => serde_json::json!({ "ok": false, "message": e }),
            Err(_) => serde_json::json!({ "ok": false, "message": "the file is damaged" }),
        };
    let ok = answer["ok"] == true;
    let mut out = std::io::stdout().lock();
    let _ = serde_json::to_writer(&mut out, &answer);
    let _ = out.write_all(b"\n");
    let _ = out.flush();
    std::process::exit(if ok { 0 } else { 2 });
}

fn answer_error(message: &str) -> ! {
    let mut out = std::io::stdout().lock();
    let _ = serde_json::to_writer(
        &mut out,
        &serde_json::json!({ "ok": false, "message": message }),
    );
    let _ = out.write_all(b"\n");
    let _ = out.flush();
    std::process::exit(2);
}

fn try_escape(what: &str) {
    match what {
        "open" => {
            let _ = std::fs::read("/etc/hostname");
        }
        "write-file" => {
            let _ = std::fs::write("/tmp/krayumi-escape", b"x");
        }
        "network" => {
            let _ = std::net::TcpStream::connect("127.0.0.1:9");
        }
        "exec" => {
            let _ = std::process::Command::new("/bin/true").status();
        }
        "thread" => {
            let _ = std::thread::spawn(|| ()).join();
        }
        "memory" => {
            let v: Vec<u8> = vec![1; 2 << 30];
            std::hint::black_box(v);
        }
        _ => {}
    }
    // still here: the escape worked
    answer_error(&format!("ESCAPED: {what}"));
}

/// Every picture of an upload (its own and its pack's), blurred, as base64 JPEGs.
fn review(name: &str, bytes: &[u8]) -> Result<Vec<String>, String> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let pack = krayumi_brush_convert::convert(name, bytes, 101)?;
    let pictures = pack.scan.pictures.iter().map(Vec::as_slice).chain(
        pack.files
            .iter()
            .filter(|f| f.kind == "png")
            .map(|f| f.bytes.as_slice()),
    );
    pictures
        .take(60)
        .map(|p| krayumi_brush_convert::scan::blurred(p).map(|j| b64.encode(j)))
        .collect()
}
