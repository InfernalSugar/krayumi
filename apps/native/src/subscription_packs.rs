//! Krayumi's content packs for subscribers (S17-T04), and the monthly art packs (S17-T19):
//! palettes, gamut masks, paper textures, screentones, image hoses, mannequin poses,
//! new-project templates, fonts, composition guides and starter projects, made in the private
//! repo and downloaded from krayumi.com. Each kind shows where it belongs (palettes in Colour,
//! poses in the mannequin, templates and starters on the start page…: [`crate::packs`]).
//!
//! The same way as the subscription's brush packs ([`crate::subscription_brushes`]): each
//! pack's listing is signed by the website's pack key under its own header
//! ([`HEADER`]: a brush pack's or a community pack's signature can't pass as one), every file
//! is checked against it, and a pack must read (`crate::packs`' rules) before it's kept.
//!
//! - **While subscribed** they're usable; when the subscription ends they're deleted, except
//!   the **monthly packs** (a `month` in their `pack.json`): those are the subscriber's to
//!   keep, and the website gives them to a former subscriber's new computer too.
//! - On disk: [`crate::paths::subscription_packs_dir`]`/<id>/`, beside the person's own packs.

use std::path::Path;

use crate::community::SyncError;
use crate::subscription_brushes::{self as sb, Listed, PackSource, Synced};

/// What each content pack's listing is signed after (the website's `contentListing`).
pub const HEADER: &str = "krayumi-content-pack-v1";
/// The most one file (a font can be big) and a whole pack may be, as the website's.
pub const MAX_FILE_BYTES: u64 = 16_000_000;
pub const MAX_PACK_BYTES: u64 = 100_000_000;

/// A downloaded pack (in its own folder) is usable: it reads, it's the one listed, a
/// subscription pack, of the kind listed.
pub fn check(dir: &Path, l: &Listed) -> Result<(), String> {
    // (read where it will be: the folder must be named after its id)
    let tmp = dir.with_file_name(format!(".{}.check", l.id));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let named = tmp.join(&l.id);
    std::fs::rename(dir, &named).map_err(|e| e.to_string())?;
    let read = packs::read_pack(&named, packs::Source::User);
    let _ = std::fs::rename(&named, dir);
    let _ = std::fs::remove_dir_all(&tmp);
    let p = read?;
    if p.id != l.id {
        return Err("its pack.json is for another pack".into());
    }
    if p.tier != packs::Tier::Subscription {
        return Err("it isn't a subscription pack".into());
    }
    if !l.kind.is_empty() && p.kind.id() != l.kind {
        return Err(format!("it isn't the kind listed ({})", l.kind));
    }
    Ok(())
}

/// Brings the content packs from the website into `root` (see the module's notes).
pub fn sync_with(
    site: &str,
    token: &str,
    keys: &[(String, [u8; 32])],
    root: &Path,
) -> Result<Synced, SyncError> {
    sb::sync_from(
        &PackSource {
            // (only the packs chosen with Get, on the hub's Resources page)
            list: "/api/subscription/packs?chosen=1",
            file: "/api/subscription/packs/file",
            header: HEADER,
            limits: (MAX_FILE_BYTES, MAX_PACK_BYTES),
            check: &check,
        },
        site,
        token,
        keys,
        root,
    )
}

/// Brings them, and reads the packs again so they show.
pub fn sync(site: &str, token: &str) -> Result<Synced, SyncError> {
    let r = sync_with(
        site,
        token,
        &crate::community::keys(),
        &crate::paths::subscription_packs_dir(),
    );
    crate::packs::reload();
    r
}

/// Deletes every content pack here but the monthly ones (the subscription ended, or the app
/// was unlinked), and reads the packs again. Returns the deleted packs' names.
pub fn remove_all() -> Vec<String> {
    let gone = sb::remove_all_in(&crate::paths::subscription_packs_dir());
    crate::packs::reload();
    gone
}

/// What a sync did, in a sentence.
pub fn note(s: &Synced) -> String {
    s.note_for("pack", "content packs")
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use ed25519_dalek::{Signer as _, SigningKey};
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "krayumi-sub-packs-{name}-{}-{}",
            std::process::id(),
            crate::subscription::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A palette pack's files, signed: `month` makes it a monthly pack.
    fn pack(
        sk: &SigningKey,
        id: &str,
        month: Option<&str>,
        header: &str,
    ) -> (Listed, BTreeMap<String, Vec<u8>>) {
        let mut m = serde_json::json!({
            "format": 1, "id": id, "name": "Dusk", "kind": "palettes", "tier": "subscription",
            "version": "1.0.0",
            "items": [{ "name": "Dusk", "colours": [{ "hex": "#203050" }, { "hex": "#e0a070" }] }]
        });
        if let Some(mo) = month {
            m["month"] = mo.into();
        }
        let files = BTreeMap::from([("pack.json".to_string(), serde_json::to_vec(&m).unwrap())]);
        let mut l = Listed {
            id: id.into(),
            name: "Dusk".into(),
            description: String::new(),
            version: "1.0.0".into(),
            brushes: 0,
            position: 0,
            signature: String::new(),
            key_id: "k1".into(),
            kind: "palettes".into(),
            files: files
                .iter()
                .map(|(p, b)| sb::ListedFile {
                    path: p.clone(),
                    sha256: crate::community::hex(&Sha256::digest(b)),
                    bytes: b.len() as u64,
                })
                .collect(),
        };
        l.signature = base64::engine::general_purpose::STANDARD
            .encode(sk.sign(sb::listing_with(header, &l).as_bytes()).to_bytes());
        (l, files)
    }

    /// A stand-in krayumi.com for `/api/subscription/packs` (any number of requests).
    fn site(subscribed: bool, packs: Vec<(Listed, BTreeMap<String, Vec<u8>>)>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let by_hash: std::collections::HashMap<String, Vec<u8>> = packs
            .iter()
            .flat_map(|(l, f)| {
                l.files
                    .iter()
                    .filter_map(|lf| Some((lf.sha256.clone(), f.get(&lf.path)?.clone())))
            })
            .collect();
        let list = serde_json::to_vec(&serde_json::json!({
            "subscribed": subscribed,
            "packs": packs.iter().map(|(l, _)| l).collect::<Vec<_>>()
        }))
        .unwrap();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Write};
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap_or(0);
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                }
                let path = first.split(' ').nth(1).unwrap_or("").to_string();
                let (code, body) = if path.split('?').next() == Some("/api/subscription/packs") {
                    (200, list.clone())
                } else if let Some(h) = path.strip_prefix("/api/subscription/packs/file/") {
                    by_hash
                        .get(h)
                        .map_or((404, Vec::new()), |b| (200, b.clone()))
                } else {
                    (404, Vec::new())
                };
                let mut s = s;
                let _ = write!(
                    s,
                    "HTTP/1.1 {code} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(&body);
            }
        });
        url
    }

    fn key() -> (SigningKey, Vec<(String, [u8; 32])>) {
        let sk = SigningKey::from_bytes(&[5u8; 32]);
        (
            sk.clone(),
            vec![("k1".into(), sk.verifying_key().to_bytes())],
        )
    }

    #[test]
    fn content_packs_come_checked_and_read_as_packs() {
        let (sk, keys) = key();
        let root = tmp("come");
        let done = sync_with(
            &site(true, vec![pack(&sk, "dusk", None, HEADER)]),
            "t",
            &keys,
            &root,
        )
        .unwrap();
        assert_eq!(done.added, vec!["Dusk".to_string()]);
        assert_eq!(note(&done), "Added the pack “Dusk”.");
        let p = packs::read_pack(&root.join("dusk"), packs::Source::User).unwrap();
        assert_eq!(p.kind, packs::Kind::Palettes);
        // (nothing left over from the check)
        let names: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["dusk".to_string()]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_brush_pack_signature_cant_pass_as_a_content_pack() {
        let (sk, keys) = key();
        let root = tmp("header");
        let done = sync_with(
            &site(true, vec![pack(&sk, "dusk", None, sb::HEADER)]),
            "t",
            &keys,
            &root,
        )
        .unwrap();
        assert!(done.added.is_empty());
        assert_eq!(done.refused.len(), 1);
        assert!(!root.join("dusk").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn when_the_subscription_ends_only_monthly_packs_stay() {
        let (sk, keys) = key();
        let root = tmp("end");
        sync_with(
            &site(
                true,
                vec![
                    pack(&sk, "dusk", None, HEADER),
                    pack(&sk, "dec-2026", Some("2026-12"), HEADER),
                ],
            ),
            "t",
            &keys,
            &root,
        )
        .unwrap();
        let ended = sync_with(&site(false, vec![]), "t", &keys, &root).unwrap();
        assert_eq!(ended.ended, Some(vec!["Dusk".to_string()]));
        assert!(root.join("dec-2026").join("pack.json").is_file());
        assert!(!root.join("dusk").exists());
        // the kept pack is usable without the subscription
        let p = packs::read_pack(&root.join("dec-2026"), packs::Source::User).unwrap();
        assert!(p.usable(false));
        let _ = std::fs::remove_dir_all(&root);
    }
}
