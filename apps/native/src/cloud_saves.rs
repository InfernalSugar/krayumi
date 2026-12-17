//! Cloud saves (S17-T03, T17): a subscriber's projects backed up to krayumi.com every time
//! they're saved, with their versions, and brought to their other computers
//! (`/api/app/cloud/…`).
//!
//! - **Only what changed goes up** ([`pieces`]): a project file is cut where its entries start
//!   (a tile is an entry, named by its content, and a save copies the unchanged ones as they
//!   are), a big entry in 32 MB parts, and each piece named by its SHA-256. The website says
//!   which it lacks ([`backup`]); only those are sent. Put back together in order, the pieces
//!   are the file exactly as it was saved.
//! - **Only what changed comes down** ([`download`]): pieces already in a file here (the older
//!   version of the same project) are taken from it.
//! - **Every save a version:** the website keeps the last 50, one a day for half a year, and
//!   named ones. Any can be brought back, as a copy beside the file.
//! - **Two computers:** each save says the version it was made from; when another computer
//!   saved in between, both are kept and the person is told.
//! - Which local file is which cloud project, and the version each is at, is kept in
//!   `cloud.json` in the config folder. The files stay ordinary files on the computer.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The longest piece: a longer entry is cut into parts this long.
pub const PIECE_MAX: u64 = 32 << 20;

/// Where each piece of a project file starts and ends: at each entry's start, and a long
/// entry every [`PIECE_MAX`]. The last piece runs to the end (with the file's directory).
pub fn bounds(path: &Path) -> std::io::Result<Vec<(u64, u64)>> {
    let len = std::fs::metadata(path)?.len();
    let f = std::fs::File::open(path)?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let mut starts: Vec<u64> = (0..z.len())
        .filter_map(|i| z.by_index_raw(i).ok().map(|e| e.header_start()))
        .collect();
    starts.push(0);
    starts.push(z.central_directory_start());
    starts.sort_unstable();
    starts.dedup();
    let mut out = Vec::new();
    let mut cuts: Vec<u64> = starts.into_iter().filter(|s| *s < len).collect();
    cuts.push(len);
    for w in cuts.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        while b - a > PIECE_MAX {
            out.push((a, a + PIECE_MAX));
            a += PIECE_MAX;
        }
        if b > a {
            out.push((a, b));
        }
    }
    Ok(out)
}

/// A project file's pieces: (start, end, SHA-256), in order.
pub fn pieces(path: &Path) -> std::io::Result<Vec<(u64, u64, String)>> {
    let mut f = std::fs::File::open(path)?;
    let mut out = Vec::new();
    for (a, b) in bounds(path)? {
        f.seek(SeekFrom::Start(a))?;
        let mut buf = vec![0u8; (b - a) as usize];
        f.read_exact(&mut buf)?;
        out.push((a, b, crate::community::hex(&Sha256::digest(&buf))));
    }
    Ok(out)
}

fn read_range(path: &Path, a: u64, b: u64) -> std::io::Result<Vec<u8>> {
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(a))?;
    let mut buf = vec![0u8; (b - a) as usize];
    f.read_exact(&mut buf)?;
    Ok(buf)
}

// ── which file is which ───────────────────────────────────────────────────────────────

/// A local project file's cloud project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Linked {
    pub id: String,
    /// the version this file is (what it was saved as, or brought down from)
    pub version: u64,
    /// the file's size and time when it was that version
    pub size: u64,
    pub modified: u64,
}

/// `cloud.json`: local file → its cloud project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Index {
    pub files: BTreeMap<String, Linked>,
}

fn index_file() -> PathBuf {
    crate::paths::config_dir().join("cloud.json")
}

pub fn load() -> Index {
    std::fs::read(index_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(i: &Index) {
    if let Ok(b) = serde_json::to_vec_pretty(i) {
        let _ = crate::paths::write_atomic(&index_file(), &b);
    }
}

/// A file's size and time (ms), to tell whether it changed since.
pub fn stamp(path: &Path) -> (u64, u64) {
    std::fs::metadata(path)
        .map(|m| {
            (
                m.len(),
                m.modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as u64),
            )
        })
        .unwrap_or((0, 0))
}

/// Where a project brought from the cloud is kept: `Krayumi Cloud` in the projects folder.
pub fn cloud_folder(projects: &Path) -> PathBuf {
    projects.join("Krayumi Cloud")
}

// ── the website ───────────────────────────────────────────────────────────────────────

/// Why something didn't happen.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Unlinked,
    NotSubscribed,
    Offline,
    Refused(String),
}

impl Problem {
    pub fn say(&self) -> String {
        match self {
            Problem::Unlinked => {
                "This app isn't linked to your krayumi.com account (Settings › Account).".into()
            }
            Problem::NotSubscribed => "Cloud saves come with the subscription.".into(),
            Problem::Offline => "Krayumi couldn't reach krayumi.com: it'll try again.".into(),
            Problem::Refused(w) => w.clone(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Answer {
    ok: bool,
    message: String,
    id: String,
    missing: Vec<String>,
    pieces: Vec<String>,
    version: Option<Version>,
    also_saved: Option<Version>,
    versions: Vec<Version>,
}

/// A saved version.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Version {
    pub id: u64,
    pub project_id: String,
    pub size: u64,
    pub device: String,
    pub name: String,
    pub created_at: u64,
}

/// A project in the cloud.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub latest: Option<Version>,
    pub versions: u32,
}

/// The account's cloud: its projects and the space they use.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Cloud {
    pub projects: Vec<Project>,
    pub used: u64,
    pub space: u64,
    /// the subscription ended: when everything here will be deleted (ms; kept 90 days)
    #[serde(rename = "deletesAt")]
    pub deletes_at: Option<u64>,
}

fn agent(secs: u64) -> ureq::Agent {
    crate::community::agent(secs)
}

fn auth(token: &str) -> String {
    format!("Bearer {token}")
}

fn answer(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Answer, Problem> {
    let mut r = r.map_err(|_| Problem::Offline)?;
    let status = r.status().as_u16();
    let a: Answer = r
        .body_mut()
        .with_config()
        .limit(64 << 20)
        .read_json()
        .unwrap_or_default();
    match status {
        200..=299 => Ok(a),
        401 => Err(Problem::Unlinked),
        403 => Err(Problem::NotSubscribed),
        404 if a.message.is_empty() => Err(Problem::Refused(
            "Cloud saves aren't open on krayumi.com yet.".into(),
        )),
        _ if a.message.is_empty() => Err(Problem::Refused(format!(
            "krayumi.com said no (HTTP {status})."
        ))),
        _ => Err(Problem::Refused(a.message)),
    }
}

/// The account's projects in the cloud.
pub fn list(site: &str, token: &str) -> Result<Cloud, Problem> {
    let mut r = agent(30)
        .get(&format!("{site}/api/app/cloud"))
        .header("authorization", &auth(token))
        .call()
        .map_err(|_| Problem::Offline)?;
    match r.status().as_u16() {
        200 => r
            .body_mut()
            .with_config()
            .limit(16 << 20)
            .read_json()
            .map_err(|e| Problem::Refused(e.to_string())),
        401 => Err(Problem::Unlinked),
        404 => Ok(Cloud::default()),
        s => Err(Problem::Refused(format!("krayumi.com said no (HTTP {s})."))),
    }
}

/// A project's versions, newest first.
pub fn versions(site: &str, token: &str, project: &str) -> Result<Vec<Version>, Problem> {
    answer(
        agent(30)
            .get(&format!("{site}/api/app/cloud/projects/{project}/versions"))
            .header("authorization", &auth(token))
            .call(),
    )
    .map(|a| a.versions)
}

/// What a backup did.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub link: Linked,
    /// bytes sent (the pieces the cloud lacked)
    pub sent: u64,
    /// another computer saved this project after the version this one was made from: its
    /// version (both are kept)
    pub also_saved: Option<Version>,
}

/// Backs a project file up: a new cloud project the first time (`was` None), then a new
/// version of it. `progress(sent, of)` in bytes.
pub fn backup(
    site: &str,
    token: &str,
    path: &Path,
    name: &str,
    was: Option<&Linked>,
    device: &str,
    progress: &dyn Fn(u64, u64),
) -> Result<Saved, Problem> {
    let (size, modified) = stamp(path);
    let pieces = pieces(path).map_err(|e| Problem::Refused(format!("couldn't read it: {e}")))?;
    let id = match was {
        Some(l) if !l.id.is_empty() => l.id.clone(),
        _ => {
            answer(
                agent(30)
                    .post(&format!("{site}/api/app/cloud/projects"))
                    .header("authorization", &auth(token))
                    .send_json(serde_json::json!({ "name": name })),
            )?
            .id
        }
    };
    let hashes: Vec<&String> = pieces.iter().map(|p| &p.2).collect();
    let missing = answer(
        agent(60)
            .post(&format!("{site}/api/app/cloud/missing"))
            .header("authorization", &auth(token))
            .send_json(serde_json::json!({ "hashes": hashes })),
    )?
    .missing;
    let lacking: Vec<&(u64, u64, String)> = {
        let want: std::collections::HashSet<&String> = missing.iter().collect();
        let mut seen = std::collections::HashSet::new();
        pieces
            .iter()
            .filter(|p| want.contains(&p.2) && seen.insert(&p.2))
            .collect()
    };
    let total: u64 = lacking.iter().map(|p| p.1 - p.0).sum();
    let mut sent = 0;
    let slow = agent(300);
    for (a, b, hash) in lacking {
        let bytes = read_range(path, *a, *b)
            .map_err(|e| Problem::Refused(format!("couldn't read it: {e}")))?;
        answer(
            slow.put(&format!("{site}/api/app/cloud/pieces/{hash}"))
                .header("authorization", &auth(token))
                .content_type("application/octet-stream")
                .send(&bytes[..]),
        )?;
        sent += b - a;
        progress(sent, total);
    }
    let a = answer(
        agent(60)
            .post(&format!("{site}/api/app/cloud/projects/{id}/versions"))
            .header("authorization", &auth(token))
            .send_json(serde_json::json!({
                "pieces": hashes,
                "size": size,
                "device": device,
                "basedOn": was.map(|l| l.version).filter(|v| *v > 0),
            })),
    )?;
    let v = a
        .version
        .ok_or_else(|| Problem::Refused("krayumi.com didn't keep it.".into()))?;
    Ok(Saved {
        link: Linked {
            id,
            version: v.id,
            size,
            modified,
        },
        sent,
        also_saved: a.also_saved,
    })
}

/// Brings version `version` down to `to` (written beside it first, then put in place). Pieces
/// already in `have` (an older version of it here) are taken from there.
pub fn download(
    site: &str,
    token: &str,
    version: u64,
    have: Option<&Path>,
    to: &Path,
    progress: &dyn Fn(u64, u64),
) -> Result<(), Problem> {
    let list = answer(
        agent(60)
            .get(&format!("{site}/api/app/cloud/versions/{version}"))
            .header("authorization", &auth(token))
            .call(),
    )?
    .pieces;
    let here: HashMap<String, (u64, u64)> = have
        .and_then(|p| pieces(p).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(a, b, h)| (h, (a, b)))
        .collect();
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| Problem::Refused(e.to_string()))?;
    }
    let part = to.with_extension("ppstudio.part");
    let mut out = std::fs::File::create(&part).map_err(|e| Problem::Refused(e.to_string()))?;
    let slow = agent(300);
    let n = list.len() as u64;
    let result = (|| {
        for (i, hash) in list.iter().enumerate() {
            let bytes = match (here.get(hash), have) {
                (Some((a, b)), Some(p)) => read_range(p, *a, *b).ok(),
                _ => None,
            };
            let bytes = match bytes {
                Some(b) => b,
                None => {
                    let mut r = slow
                        .get(&format!("{site}/api/app/cloud/pieces/{hash}"))
                        .header("authorization", &auth(token))
                        .call()
                        .map_err(|_| Problem::Offline)?;
                    if r.status().as_u16() != 200 {
                        return Err(Problem::Refused(format!(
                            "a piece is missing on krayumi.com ({})",
                            r.status().as_u16()
                        )));
                    }
                    r.body_mut()
                        .with_config()
                        .limit(PIECE_MAX * 2)
                        .read_to_vec()
                        .map_err(|_| Problem::Offline)?
                }
            };
            if crate::community::hex(&Sha256::digest(&bytes)) != *hash {
                return Err(Problem::Refused(
                    "a piece arrived damaged: try again".into(),
                ));
            }
            out.write_all(&bytes)
                .map_err(|e| Problem::Refused(e.to_string()))?;
            progress(i as u64 + 1, n);
        }
        out.sync_all().map_err(|e| Problem::Refused(e.to_string()))
    })();
    drop(out);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, to).map_err(|e| Problem::Refused(e.to_string()))
}

/// Removes a project from the cloud (every version; the files on computers stay).
pub fn remove(site: &str, token: &str, project: &str) -> Result<(), Problem> {
    answer(
        agent(30)
            .delete(&format!("{site}/api/app/cloud/projects/{project}"))
            .header("authorization", &auth(token))
            .force_send_body()
            .send_json(serde_json::json!({})),
    )
    .map(|_| ())
}

/// A name for a file brought down: the project's, made safe as a file's, not taking one
/// that's there.
pub fn file_for(folder: &Path, name: &str, version: Option<&Version>) -> PathBuf {
    let base: String = name
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let base = base.trim().trim_matches('.');
    let base = if base.is_empty() { "Project" } else { base };
    let base = match version {
        Some(v) => format!("{base} ({})", crate::subscription::day_of(v.created_at)),
        None => base.to_string(),
    };
    let mut p = folder.join(format!("{base}.ppstudio"));
    let mut n = 2;
    while p.exists() {
        p = folder.join(format!("{base} {n}.ppstudio"));
        n += 1;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_with(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .last_modified_time(zip::DateTime::default());
        for (name, bytes) in entries {
            z.start_file(*name, opts).unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "krayumi-cloud-{name}-{}-{}",
            std::process::id(),
            crate::subscription::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_small_change_is_a_few_new_pieces_and_the_pieces_are_the_file() {
        let d = tmp("pieces");
        let a = d.join("a.ppstudio");
        let b = d.join("b.ppstudio");
        zip_with(
            &a,
            &[
                ("tiles/1", vec![1; 5000]),
                ("tiles/2", vec![2; 5000]),
                ("manifest.json", b"{}".to_vec()),
            ],
        );
        zip_with(
            &b,
            &[
                ("tiles/1", vec![1; 5000]),
                ("tiles/3", vec![3; 5000]),
                ("manifest.json", b"{\"v\":2}".to_vec()),
            ],
        );
        let pa = pieces(&a).unwrap();
        let pb = pieces(&b).unwrap();
        // the unchanged tile is the same piece
        assert_eq!(pa[0].2, pb[0].2);
        let new: Vec<_> = pb
            .iter()
            .filter(|p| !pa.iter().any(|q| q.2 == p.2))
            .collect();
        assert_eq!(
            new.len(),
            3,
            "the new tile, the changed manifest, and the file's directory"
        );
        // together, in order: the file
        let mut whole = Vec::new();
        for (x, y, _) in &pb {
            whole.extend(read_range(&b, *x, *y).unwrap());
        }
        assert_eq!(whole, std::fs::read(&b).unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn names_for_files_brought_down() {
        let d = tmp("names");
        assert_eq!(
            file_for(&d, "Harbour/dusk", None),
            d.join("Harbour-dusk.ppstudio")
        );
        std::fs::write(d.join("Harbour.ppstudio"), b"x").unwrap();
        assert_eq!(file_for(&d, "Harbour", None), d.join("Harbour 2.ppstudio"));
        let v = Version {
            created_at: 1_797_508_800_000,
            ..Default::default()
        };
        assert_eq!(
            file_for(&d, "Harbour", Some(&v)),
            d.join("Harbour (17 Dec 2026).ppstudio")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A stand-in krayumi.com keeping pieces and versions in memory.
    fn site() -> String {
        use std::sync::{Arc, Mutex};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let pieces: Arc<Mutex<HashMap<String, Vec<u8>>>> = Default::default();
        let versions: Arc<Mutex<Vec<Vec<String>>>> = Default::default();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader};
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap_or(0);
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = r.read_exact(&mut body);
                let mut it = first.split(' ');
                let (m, path) = (it.next().unwrap_or(""), it.next().unwrap_or("").to_string());
                let json =
                    |s: &[u8]| serde_json::from_slice::<serde_json::Value>(s).unwrap_or_default();
                let (code, out): (u16, Vec<u8>) = match (m, path.as_str()) {
                    ("POST", "/api/app/cloud/projects") => {
                        (200, br#"{"ok":true,"id":"p_1"}"#.to_vec())
                    }
                    ("POST", "/api/app/cloud/missing") => {
                        let have = pieces.lock().unwrap();
                        let miss: Vec<String> = json(&body)["hashes"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter_map(|h| h.as_str())
                            .filter(|h| !have.contains_key(*h))
                            .map(str::to_string)
                            .collect();
                        (
                            200,
                            serde_json::to_vec(&serde_json::json!({"ok":true,"missing":miss}))
                                .unwrap(),
                        )
                    }
                    ("PUT", p) if p.starts_with("/api/app/cloud/pieces/") => {
                        pieces
                            .lock()
                            .unwrap()
                            .insert(p[22..].to_string(), body.clone());
                        (200, br#"{"ok":true}"#.to_vec())
                    }
                    ("GET", p) if p.starts_with("/api/app/cloud/pieces/") => {
                        match pieces.lock().unwrap().get(&p[22..]) {
                            Some(b) => (200, b.clone()),
                            None => (404, Vec::new()),
                        }
                    }
                    ("POST", "/api/app/cloud/projects/p_1/versions") => {
                        let list: Vec<String> = json(&body)["pieces"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|h| h.as_str().unwrap().to_string())
                            .collect();
                        let mut v = versions.lock().unwrap();
                        v.push(list);
                        let id = v.len();
                        let also = (json(&body)["basedOn"]
                            .as_u64()
                            .is_some_and(|b| b as usize != id - 1))
                        .then(|| serde_json::json!({"id": id - 1}));
                        (200, serde_json::to_vec(&serde_json::json!({"ok":true,"version":{"id":id},"alsoSaved":also})).unwrap())
                    }
                    ("GET", p) if p.starts_with("/api/app/cloud/versions/") => {
                        let i: usize = p[24..].parse().unwrap_or(0);
                        let list = versions
                            .lock()
                            .unwrap()
                            .get(i.saturating_sub(1))
                            .cloned()
                            .unwrap_or_default();
                        (
                            200,
                            serde_json::to_vec(&serde_json::json!({"pieces":list})).unwrap(),
                        )
                    }
                    _ => (404, Vec::new()),
                };
                let mut s = s;
                let _ = write!(
                    s,
                    "HTTP/1.1 {code} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    out.len()
                );
                let _ = s.write_all(&out);
            }
        });
        url
    }

    #[test]
    fn backed_up_then_brought_back_byte_for_byte_sending_only_what_changed() {
        let url = site();
        let d = tmp("round");
        let a = d.join("Harbour.ppstudio");
        zip_with(
            &a,
            &[
                ("tiles/1", vec![7; 20000]),
                ("manifest.json", b"{}".to_vec()),
            ],
        );
        let first = backup(&url, "t", &a, "Harbour", None, "Desk", &|_, _| {}).unwrap();
        assert_eq!(first.link.id, "p_1");
        assert!(first.sent > 20000);
        // a small change: the big tile isn't sent again
        zip_with(
            &a,
            &[
                ("tiles/1", vec![7; 20000]),
                ("manifest.json", b"{\"v\":2}".to_vec()),
            ],
        );
        let second = backup(
            &url,
            "t",
            &a,
            "Harbour",
            Some(&first.link),
            "Desk",
            &|_, _| {},
        )
        .unwrap();
        assert!(second.sent < 1000, "sent {}", second.sent);
        assert_eq!(second.also_saved, None);
        // brought down on another computer: the same file
        let b = d.join("elsewhere.ppstudio");
        download(&url, "t", second.link.version, None, &b, &|_, _| {}).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        // the first version, beside it, from the second's pieces where they're the same
        let c = d.join("first.ppstudio");
        download(&url, "t", first.link.version, Some(&b), &c, &|_, _| {}).unwrap();
        assert!(zip::ZipArchive::new(std::fs::File::open(&c).unwrap()).is_ok());
        // a save from an old version: both kept, said so
        let third = backup(
            &url,
            "t",
            &a,
            "Harbour",
            Some(&first.link),
            "Laptop",
            &|_, _| {},
        )
        .unwrap();
        assert!(third.also_saved.is_some());
        let _ = std::fs::remove_dir_all(&d);
    }
}
