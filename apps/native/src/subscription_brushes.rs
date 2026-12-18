//! Krayumi's own brush packs for subscribers (S17-T02): the private brush library (39 packs,
//! 1,449 brushes), never part of the open-source app, downloaded from krayumi.com for a
//! subscriber and shown in Brushes like the built-in ones, each pack its own category.
//!
//! - **Hidden unless subscribed:** the packs join the library only while the subscription is
//!   confirmed ([`crate::subscription::current`]: a signed pass that hasn't run out). Without
//!   one they aren't shown at all.
//! - **Ends with the subscription:** when krayumi.com says the account isn't subscribed (any
//!   more), they're deleted from this computer ([`remove_all`]). Pictures already drawn with
//!   them aren't touched. Subscribing again brings them back. **Monthly packs** (S17-T19: a
//!   `month` in their `pack.json`) are the subscriber's to keep: they stay, and still show.
//! - **Checked before anything is kept** ([`sync`]): each pack's listing is signed by the
//!   website's pack key (one of [`crate::community::PACK_KEYS`]) under its own header
//!   (`krayumi-official-pack-v1`, the id, the version, then each file with its SHA-256 and
//!   size), so a community pack can't pass as one; then every downloaded file is checked
//!   against it. A pack that fails is refused whole and the one already here stays.
//! - **Updates without an app update:** a new or changed pack on the website comes at the next
//!   sync; only the files that changed are downloaded.
//!
//! On disk: [`crate::paths::brush_packs_dir`]`/<pack id>/` holds the pack's files and
//! `listing.json` (what was signed, the signature, its place in the list).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::community::SyncError;
use crate::shell::engine::brushes::{self, ExtraPack};

pub const HEADER: &str = "krayumi-official-pack-v1";
/// The most a pack's files may add up to, and one file.
pub const MAX_PACK_BYTES: u64 = 60_000_000;
pub const MAX_FILE_BYTES: u64 = 4_000_000;

/// One pack as the website lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    #[serde(default)]
    pub brushes: u32,
    #[serde(default)]
    pub position: i64,
    pub signature: String,
    pub key_id: String,
    pub files: Vec<ListedFile>,
    /// a content pack's kind (`palettes`…; brush packs: empty)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListedFile {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Deserialize)]
struct List {
    /// (an old website without it: what the status said)
    #[serde(default = "yes")]
    subscribed: bool,
    #[serde(default)]
    packs: Vec<Listed>,
}

fn yes() -> bool {
    true
}

/// What the website signed (its `officialListing`).
pub fn listing(p: &Listed) -> String {
    listing_with(HEADER, p)
}

/// What the website signed, under `header` (brush packs: [`HEADER`]; content packs: their own).
pub fn listing_with(header: &str, p: &Listed) -> String {
    let mut files: Vec<&ListedFile> = p.files.iter().collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out = format!("{header}\n{}\n{}\n", p.id, p.version);
    for f in files {
        out.push_str(&format!("{} {} {}\n", f.path, f.sha256, f.bytes));
    }
    out
}

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && !id.starts_with('-')
}

fn path_ok(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 121
        && !p.starts_with('.')
        && !p.contains("..")
        && p.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_' || c == b'.'
        })
}

/// A listed pack is signed by one of the website's keys, and plainly named.
pub fn verify(p: &Listed, keys: &[(String, [u8; 32])]) -> Result<(), String> {
    verify_with(HEADER, (MAX_FILE_BYTES, MAX_PACK_BYTES), p, keys)
}

/// [`verify`] under `header`, with its own limits: (one file, the whole pack) in bytes.
pub fn verify_with(
    header: &str,
    (max_file, max_pack): (u64, u64),
    p: &Listed,
    keys: &[(String, [u8; 32])],
) -> Result<(), String> {
    if !id_ok(&p.id) {
        return Err("a bad pack id".into());
    }
    if let Some(f) = p.files.iter().find(|f| !path_ok(&f.path)) {
        return Err(format!("a bad file name: {}", f.path));
    }
    if p.files.iter().any(|f| f.bytes > max_file)
        || p.files.iter().map(|f| f.bytes).sum::<u64>() > max_pack
    {
        return Err("it's too large".into());
    }
    let Some((_, raw)) = keys.iter().find(|(i, _)| *i == p.key_id) else {
        return Err("it's signed with a key this app doesn't know".into());
    };
    let sig: [u8; 64] = base64::engine::general_purpose::STANDARD
        .decode(&p.signature)
        .ok()
        .and_then(|s| s.try_into().ok())
        .ok_or("its signature is damaged")?;
    ed25519_dalek::VerifyingKey::from_bytes(raw)
        .map_err(|_| "a damaged key")?
        .verify_strict(
            listing_with(header, p).as_bytes(),
            &ed25519_dalek::Signature::from_bytes(&sig),
        )
        .map_err(|_| "its signature doesn't match: it may have been changed".to_string())
}

// ── what's here ───────────────────────────────────────────────────────────────────────

pub(crate) fn read_listing(dir: &Path) -> Option<Listed> {
    serde_json::from_slice(&std::fs::read(dir.join("listing.json")).ok()?).ok()
}

/// The packs on this computer, in the website's order.
pub fn installed_in(root: &Path) -> Vec<Listed> {
    let mut out: Vec<Listed> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            read_listing(&e.path()).filter(|l| l.id == name && id_ok(&name))
        })
        .collect();
    out.sort_by(|a, b| a.position.cmp(&b.position).then(a.id.cmp(&b.id)));
    out
}

/// A pack's month (`2026-12`) when it's a monthly pack, the subscriber's to keep (S17-T19): from
/// its `pack.json` (a signed file).
pub fn month_of(dir: &Path) -> Option<String> {
    let m: Value = serde_json::from_slice(&std::fs::read(dir.join("pack.json")).ok()?).ok()?;
    m["month"]
        .as_str()
        .filter(|m| packs::valid_month(m))
        .map(str::to_string)
}

/// A pack on disk as the library takes it: its category, brushes, textures and pictures.
pub fn load_pack(dir: &Path, l: &Listed) -> Result<ExtraPack, String> {
    let read = |p: &str| -> Result<Vec<u8>, String> {
        if !l.files.iter().any(|f| f.path == p) {
            return Err(format!("{p} isn't in its listing"));
        }
        std::fs::read(dir.join(p)).map_err(|e| format!("{p}: {e}"))
    };
    let m: Value =
        serde_json::from_slice(&read("pack.json")?).map_err(|_| "a damaged pack.json")?;
    if m["krayumiBrushPack"].as_i64() != Some(1) || m["id"].as_str() != Some(l.id.as_str()) {
        return Err("a pack.json this app doesn't read".into());
    }
    let prefix = format!("{}-", l.id);
    let mut pack = ExtraPack {
        id: l.id.clone(),
        name: m["category"]["name"]
            .as_str()
            .unwrap_or(&l.name)
            .chars()
            .take(80)
            .collect(),
        ..Default::default()
    };
    for b in m["brushes"].as_array().into_iter().flatten().take(500) {
        let Some(id) = b["id"]
            .as_str()
            .filter(|i| id_ok(i) && i.starts_with(&prefix))
        else {
            continue;
        };
        let myb = String::from_utf8(read(&format!("{id}.myb"))?)
            .map_err(|_| format!("{id}.myb isn't text"))?;
        let text = |k: &str, d: &str| b[k].as_str().unwrap_or(d).chars().take(80).collect();
        pack.brushes.push((
            id.into(),
            text("name", "Brush"),
            text("author", "Krayumi"),
            myb,
        ));
        if let Some(t) = b["texture"].as_object() {
            pack.textures.push((id.into(), t.clone()));
        }
    }
    for p in m["pictures"].as_array().into_iter().flatten() {
        let (Some(id), Some(file)) = (p["id"].as_str(), p["file"].as_str()) else {
            continue;
        };
        if !id.starts_with(&prefix) || !path_ok(file) || !l.files.iter().any(|f| f.path == file) {
            continue;
        }
        let n = |k: &str| p[k].as_u64().unwrap_or(0).min(4096) as u32;
        pack.pictures.push((
            id.into(),
            p["kind"].as_str().unwrap_or("tip").into(),
            n("w"),
            n("h"),
            dir.join(file),
        ));
    }
    if pack.brushes.is_empty() {
        return Err("it has no brushes".into());
    }
    Ok(pack)
}

/// Puts the packs on this computer into the library while `subscribed`; takes them out of it
/// otherwise (the files stay until the website says the subscription ended). Returns how many
/// packs are showing.
pub fn show(subscribed: bool) -> usize {
    show_from(&crate::paths::brush_packs_dir(), subscribed)
}

pub fn show_from(root: &Path, subscribed: bool) -> usize {
    // (not subscribed: only the monthly packs, which are the person's to keep)
    let packs: Vec<ExtraPack> = installed_in(root)
        .iter()
        .filter(|l| subscribed || month_of(&root.join(&l.id)).is_some())
        .filter_map(|l| match load_pack(&root.join(&l.id), l) {
            Ok(p) => Some(p),
            Err(e) => {
                crate::applog::warn(format!("brush pack {} left out: {e}", l.id));
                None
            }
        })
        .collect();
    brushes::set_extra_packs(&packs);
    packs.len()
}

/// Deletes every subscription pack here (the subscription ended) but the monthly ones (the
/// person's to keep), and shows what's left. Returns the deleted packs' names.
pub fn remove_all() -> Vec<String> {
    let root = crate::paths::brush_packs_dir();
    let gone = remove_all_in(&root);
    show_from(&root, false);
    gone
}

/// Deletes the packs in `root` but the monthly ones (the library isn't touched). Returns their
/// names.
pub fn remove_all_in(root: &Path) -> Vec<String> {
    let mut gone = Vec::new();
    for l in installed_in(root) {
        let dir = root.join(&l.id);
        if month_of(&dir).is_none() {
            let _ = std::fs::remove_dir_all(&dir);
            gone.push(l.name);
        }
    }
    // (half-downloaded folders)
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with('.') {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    gone
}

// ── bringing them from the website ─────────────────────────────────────────────────────

/// What a sync did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Synced {
    /// the website says the account isn't subscribed: every pack here was deleted (names)
    pub ended: Option<Vec<String>>,
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    /// (pack name, why) refused: the one already here (if any) stays
    pub refused: Vec<(String, String)>,
}

impl Synced {
    /// What it did, in a sentence (empty: nothing changed).
    pub fn note(&self) -> String {
        self.note_for("brush pack", "brush packs")
    }

    /// [`note`](Self::note), its packs called `one` / `many` ("palette pack"…).
    pub fn note_for(&self, one: &str, many: &str) -> String {
        let mut s = Vec::new();
        if self.ended.as_ref().is_some_and(|g| !g.is_empty()) {
            s.push(format!(
                "Your subscription ended, so its {many} were taken off this app (monthly packs are yours to keep). Subscribe again to bring them back."
            ));
        }
        let n = |v: &[String], verb: &str| match v.len() {
            0 => None,
            1 => Some(format!("{verb} the {one} “{}”.", v[0])),
            k => Some(format!("{verb} {k} {many}.")),
        };
        s.extend(n(&self.added, "Added"));
        s.extend(n(&self.updated, "Updated"));
        s.extend(n(&self.removed, "Krayumi took down"));
        for (name, why) in &self.refused {
            s.push(format!("“{name}” wasn’t added: {why}."));
        }
        s.join(" ")
    }
}

/// Brings the subscription packs from the website (see the module's notes). Not subscribed:
/// every pack here is deleted. The library shows what's here afterwards.
pub fn sync(site: &str, token: &str) -> Result<Synced, SyncError> {
    let root = crate::paths::brush_packs_dir();
    let r = sync_with(site, token, &crate::community::keys(), &root);
    if let Ok(s) = &r {
        show_from(&root, s.ended.is_none());
    }
    r
}

pub fn sync_with(
    site: &str,
    token: &str,
    keys: &[(String, [u8; 32])],
    root: &Path,
) -> Result<Synced, SyncError> {
    let check = |dir: &Path, l: &Listed| load_pack(dir, l).map(|_| ());
    sync_from(
        &PackSource {
            // (only the packs chosen with Get, on the hub's Resources page)
            list: "/api/subscription/brushes?chosen=1",
            file: "/api/subscription/brushes/file",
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

/// Where a kind of signed pack comes from (brush packs; content packs,
/// [`crate::subscription_packs`]), and how a downloaded one is checked before it's kept.
pub struct PackSource<'a> {
    /// the list's address on the site
    pub list: &'a str,
    /// where a file is, by its SHA-256 (`<file>/<hash>`)
    pub file: &'a str,
    /// what each listing is signed after
    pub header: &'a str,
    /// the most one file, and a whole pack, may be (bytes)
    pub limits: (u64, u64),
    /// whether a downloaded pack (in its own folder) is usable
    pub check: &'a dyn Fn(&Path, &Listed) -> Result<(), String>,
}

/// Brings the packs `from` lists into `root`: new and changed ones downloaded (each checked),
/// ones no longer listed deleted. Not subscribed: every pack here but the monthly ones is
/// deleted (`ended`), and the monthly packs the website still gives this account (a former
/// subscriber's) are brought, so they reach a new computer too.
pub fn sync_from(
    from: &PackSource,
    site: &str,
    token: &str,
    keys: &[(String, [u8; 32])],
    root: &Path,
) -> Result<Synced, SyncError> {
    let auth = format!("Bearer {token}");
    let mut r = crate::community::agent(30)
        .get(&format!("{site}{}", from.list))
        .header("authorization", &auth)
        .call()
        .map_err(|e| SyncError::Other(format!("couldn't reach krayumi.com: {e}")))?;
    match r.status().as_u16() {
        200 => {}
        401 => return Err(SyncError::Unlinked),
        // not subscribed, or the subscription isn't offered: none of them here (but the
        // monthly ones, the person's to keep)
        403 | 404 => {
            return Ok(Synced {
                ended: Some(remove_all_in(root)),
                ..Default::default()
            });
        }
        s => return Err(SyncError::Other(format!("krayumi.com said no ({s})"))),
    }
    let list: List = r
        .body_mut()
        .with_config()
        .limit(16 << 20)
        .read_json()
        .map_err(|e| SyncError::Other(e.to_string()))?;
    let mut out = Synced::default();
    if !list.subscribed {
        out.ended = Some(remove_all_in(root));
    }
    let here: HashMap<String, Listed> = installed_in(root)
        .into_iter()
        .map(|l| (l.id.clone(), l))
        .collect();
    let mut wanted = std::collections::HashSet::new();
    for p in list.packs.iter().take(500) {
        wanted.insert(p.id.clone());
        if let Err(why) = verify_with(from.header, from.limits, p, keys) {
            out.refused.push((p.name.clone(), why));
            continue;
        }
        let old = here.get(&p.id);
        if old.is_some_and(|o| o.signature == p.signature) {
            // (same files: only its place in the list may have moved)
            if old.is_some_and(|o| o.position != p.position) {
                let _ = write_json(&root.join(&p.id).join("listing.json"), p);
            }
            continue;
        }
        match install(from, site, &auth, root, p) {
            Ok(()) => {
                if old.is_some() {
                    out.updated.push(p.name.clone());
                } else {
                    out.added.push(p.name.clone());
                }
            }
            Err(why) => out.refused.push((p.name.clone(), why)),
        }
    }
    // (a pack no longer listed was taken down; a former subscriber's monthly packs aren't
    // all listed, and stay)
    if list.subscribed {
        for (id, l) in &here {
            if !wanted.contains(id) {
                let _ = std::fs::remove_dir_all(root.join(id));
                out.removed.push(l.name.clone());
            }
        }
    }
    Ok(out)
}

fn write_json(path: &Path, v: &impl Serialize) -> Result<(), String> {
    std::fs::write(
        path,
        serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

/// Downloads a checked pack into a folder of its own, each file checked against the signed
/// listing (files the old version has with the same hash are copied, not downloaded), then
/// puts it in place of the old one.
fn install(
    from: &PackSource,
    site: &str,
    auth: &str,
    root: &Path,
    p: &Listed,
) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let part = root.join(format!(".{}.part", p.id));
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let old_dir = root.join(&p.id);
    let old: BTreeMap<String, String> = read_listing(&old_dir)
        .map(|l| l.files.into_iter().map(|f| (f.sha256, f.path)).collect())
        .unwrap_or_default();
    let agent = crate::community::agent(60);
    let result = (|| {
        for f in &p.files {
            let bytes = match old.get(&f.sha256) {
                Some(path) => std::fs::read(old_dir.join(path)).ok(),
                None => None,
            };
            let bytes = match bytes {
                Some(b) => b,
                None => {
                    let mut r = agent
                        .get(&format!("{site}{}/{}", from.file, f.sha256))
                        .header("authorization", auth)
                        .call()
                        .map_err(|e| format!("couldn't download {}: {e}", f.path))?;
                    if r.status().as_u16() != 200 {
                        return Err(format!(
                            "krayumi.com said no to {} ({})",
                            f.path,
                            r.status().as_u16()
                        ));
                    }
                    r.body_mut()
                        .with_config()
                        .limit(f.bytes.min(from.limits.0) + 1)
                        .read_to_vec()
                        .map_err(|e| format!("{}: {e}", f.path))?
                }
            };
            if bytes.len() as u64 != f.bytes
                || crate::community::hex(&Sha256::digest(&bytes)) != f.sha256
            {
                return Err(format!("{} isn't what was signed", f.path));
            }
            std::fs::write(part.join(&f.path), &bytes).map_err(|e| e.to_string())?;
        }
        write_json(&part.join("listing.json"), p)?;
        // (it must load before it replaces the old one)
        (from.check)(&part, p)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&part);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&old_dir);
    std::fs::rename(&part, &old_dir).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer as _, SigningKey};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    fn key() -> (SigningKey, Vec<(String, [u8; 32])>) {
        let sk = SigningKey::from_bytes(&[3u8; 32]);
        (
            sk.clone(),
            vec![("k1".into(), sk.verifying_key().to_bytes())],
        )
    }

    const MYB: &str = r#"{"version":3,"settings":{"opaque":{"base_value":0.9,"inputs":{}}}}"#;

    /// A pack's files (path → bytes): two brushes, a picture, its pack.json.
    fn files(id: &str, version: &str) -> BTreeMap<String, Vec<u8>> {
        let m = serde_json::json!({
            "krayumiBrushPack": 1, "id": id, "name": "Ink Lab", "version": version,
            "category": { "id": id, "name": "Ink Lab" },
            "brushes": [
                { "id": format!("{id}-dip-pen"), "name": "Dip pen", "author": "Krayumi",
                  "texture": { "tip": format!("{id}-nib"), "grainScale": 2.0 } },
                { "id": format!("{id}-brush-pen"), "name": "Brush pen", "author": "Krayumi" }
            ],
            "pictures": [{ "id": format!("{id}-nib"), "kind": "tip", "w": 2, "h": 2, "file": format!("{id}-nib.png") }]
        });
        let mut png = Vec::new();
        image::GrayImage::from_raw(2, 2, vec![0, 128, 255, 64])
            .unwrap()
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        BTreeMap::from([
            ("pack.json".into(), serde_json::to_vec(&m).unwrap()),
            // (the dip pen changes with each version; the rest stays the same)
            (
                format!("{id}-dip-pen.myb"),
                format!(r#"{{"version":3,"comment":"{version}","settings":{{}}}}"#).into_bytes(),
            ),
            (
                format!("{id}-brush-pen.myb"),
                format!("{MYB} ").into_bytes(),
            ),
            (format!("{id}-nib.png"), png),
        ])
    }

    fn listed(
        sk: &SigningKey,
        id: &str,
        version: &str,
        position: i64,
    ) -> (Listed, BTreeMap<String, Vec<u8>>) {
        signed(sk, id, version, position, files(id, version))
    }

    /// A monthly pack (S17-T19): its pack.json says its month.
    fn monthly(sk: &SigningKey, id: &str, month: &str) -> (Listed, BTreeMap<String, Vec<u8>>) {
        let mut f = files(id, "1.0.0");
        let mut m: Value = serde_json::from_slice(&f["pack.json"]).unwrap();
        m["month"] = month.into();
        f.insert("pack.json".into(), serde_json::to_vec(&m).unwrap());
        signed(sk, id, "1.0.0", 9, f)
    }

    fn signed(
        sk: &SigningKey,
        id: &str,
        version: &str,
        position: i64,
        f: BTreeMap<String, Vec<u8>>,
    ) -> (Listed, BTreeMap<String, Vec<u8>>) {
        let mut l = Listed {
            id: id.into(),
            name: "Ink Lab".into(),
            description: String::new(),
            version: version.into(),
            brushes: 2,
            position,
            signature: String::new(),
            key_id: "k1".into(),
            kind: String::new(),
            files: f
                .iter()
                .map(|(p, b)| ListedFile {
                    path: p.clone(),
                    sha256: crate::community::hex(&Sha256::digest(b)),
                    bytes: b.len() as u64,
                })
                .collect(),
        };
        l.signature = base64::engine::general_purpose::STANDARD
            .encode(sk.sign(listing(&l).as_bytes()).to_bytes());
        (l, f)
    }

    /// A stand-in krayumi.com: the list (or `status` for it) and each file by hash; counts
    /// the files downloaded.
    struct Site {
        url: String,
        downloads: Arc<Mutex<Vec<String>>>,
    }

    fn site(status: u16, packs: Vec<(Listed, BTreeMap<String, Vec<u8>>)>) -> Site {
        site_for(status, true, packs)
    }

    /// [`site`], saying whether the account is `subscribed` (a former subscriber is given
    /// their monthly packs).
    fn site_for(
        status: u16,
        subscribed: bool,
        packs: Vec<(Listed, BTreeMap<String, Vec<u8>>)>,
    ) -> Site {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let downloads = Arc::new(Mutex::new(Vec::new()));
        let seen = downloads.clone();
        // (each file served under the hash its listing gives: a damaged one stays damaged)
        let by_hash: HashMap<String, Vec<u8>> = packs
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
                let mut auth = false;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    auth |= h
                        .to_ascii_lowercase()
                        .starts_with("authorization: bearer good-token");
                }
                let path = first.split(' ').nth(1).unwrap_or("").to_string();
                let (code, body) = if !auth {
                    (401, b"{}".to_vec())
                } else if path.split('?').next() == Some("/api/subscription/brushes") {
                    (status, list.clone())
                } else if let Some(h) = path.strip_prefix("/api/subscription/brushes/file/") {
                    seen.lock().unwrap().push(h.to_string());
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
        Site { url, downloads }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "krayumi-sub-brushes-{name}-{}-{}",
            std::process::id(),
            subscription_now()
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn subscription_now() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    }

    /// By hand, against a real site with the packs published (deploy/polar/README.md in the
    /// website repo): `KRAYUMI_TEST_SITE`, `KRAYUMI_TEST_TOKEN` (a subscriber's linked app),
    /// `KRAYUMI_PACK_KEY` (`<key id>:<base64>`). Every pack comes, checked, and every brush in
    /// it loads, parses and finds its pictures.
    #[test]
    #[ignore = "needs a site with the packs published"]
    fn every_published_pack_comes_and_every_brush_in_it_works() {
        let site = std::env::var("KRAYUMI_TEST_SITE").unwrap();
        let token = std::env::var("KRAYUMI_TEST_TOKEN").unwrap();
        let root = tmp("real");
        let t = std::time::Instant::now();
        let done = sync_with(&site, &token, &crate::community::keys(), &root).unwrap();
        assert!(done.refused.is_empty(), "{:?}", done.refused);
        let packs = installed_in(&root);
        eprintln!("{} packs in {:?}", packs.len(), t.elapsed());
        let t = std::time::Instant::now();
        assert_eq!(show_from(&root, true), packs.len());
        eprintln!("shown in {:?}", t.elapsed());
        let mut n = 0;
        for l in &packs {
            assert!(
                brushes::categories().iter().any(|c| c.0 == l.id),
                "{}",
                l.id
            );
            for b in brushes::in_category(&l.id) {
                n += 1;
                assert!(brushes::parsed(b.id).is_some(), "{} parses", b.id);
                let t = brushes::texture(b.id);
                for pic in [&t.tip, &t.grain, &t.dual].into_iter().flatten() {
                    assert!(brushes::picture(pic).is_some(), "{}: picture {pic}", b.id);
                }
            }
        }
        eprintln!("{n} brushes");
        assert!(n > 0);
        // the same again: nothing to download
        assert_eq!(
            sync_with(&site, &token, &crate::community::keys(), &root).unwrap(),
            Synced::default()
        );
        show_from(&root, false);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_signed_pack_is_checked_and_its_listing_has_its_own_header() {
        let (sk, keys) = key();
        let (l, _) = listed(&sk, "ink-lab", "1.0.0", 0);
        assert!(listing(&l).starts_with("krayumi-official-pack-v1\nink-lab\n1.0.0\n"));
        assert_eq!(verify(&l, &keys), Ok(()));
        let mut changed = l.clone();
        changed.version = "9.0.0".into();
        assert!(verify(&changed, &keys).is_err());
        let mut sneaky = l.clone();
        sneaky.files[0].path = "../evil.myb".into();
        assert!(
            verify(&sneaky, &keys)
                .unwrap_err()
                .contains("bad file name")
        );
        assert!(verify(&l, &[]).is_err());
    }

    #[test]
    fn a_subscriber_gets_the_packs_checked_and_the_library_shows_them_only_while_subscribed() {
        let (sk, keys) = key();
        let root = tmp("sync");
        let pack = listed(&sk, "e2e-ink", "1.0.0", 1);
        let s = site(200, vec![pack.clone()]);
        let done = sync_with(&s.url, "good-token", &keys, &root).unwrap();
        assert_eq!(done.added, vec!["Ink Lab".to_string()]);
        assert_eq!(done.note(), "Added the brush pack “Ink Lab”.");
        assert_eq!(s.downloads.lock().unwrap().len(), 4);

        // shown while subscribed: its category, brushes, texture and picture
        assert_eq!(show_from(&root, true), 1);
        assert!(brushes::categories().contains(&("e2e-ink", "Ink Lab")));
        assert_eq!(brushes::in_category("e2e-ink").count(), 2);
        assert_eq!(brushes::name("e2e-ink-dip-pen"), "Dip pen");
        assert!(brushes::parsed("e2e-ink-dip-pen").is_some());
        assert_eq!(
            brushes::texture("e2e-ink-dip-pen").tip.as_deref(),
            Some("e2e-ink-nib")
        );
        assert_eq!(brushes::texture("e2e-ink-dip-pen").grain_scale, 2.0);
        let pic = brushes::library_picture("e2e-ink-nib").unwrap();
        assert_eq!((pic.w, pic.h), (2, 2));

        // not confirmed (offline too long): hidden, files kept
        assert_eq!(show_from(&root, false), 0);
        assert!(!brushes::exists("e2e-ink-dip-pen"));
        assert!(brushes::library_picture("e2e-ink-nib").is_none());
        assert_eq!(installed_in(&root).len(), 1);

        // the same again: nothing downloaded
        let again = sync_with(&s.url, "good-token", &keys, &root).unwrap();
        assert_eq!(again, Synced::default());
        assert_eq!(again.note(), "");
        assert_eq!(s.downloads.lock().unwrap().len(), 4);
        let _ = std::fs::remove_dir_all(&root);
        brushes::set_extra_packs(&[]);
    }

    #[test]
    fn a_new_version_downloads_only_what_changed_and_a_taken_down_pack_goes() {
        let (sk, keys) = key();
        let root = tmp("update");
        let v1 = listed(&sk, "ink-lab", "1.0.0", 0);
        sync_with(&site(200, vec![v1]).url, "good-token", &keys, &root).unwrap();
        // version 2: pack.json changes (its version), the rest is the same
        let v2 = listed(&sk, "ink-lab", "2.0.0", 0);
        let s2 = site(200, vec![v2]);
        let done = sync_with(&s2.url, "good-token", &keys, &root).unwrap();
        assert_eq!(done.updated, vec!["Ink Lab".to_string()]);
        // (pack.json and the dip pen: the brush pen and the picture are copied)
        assert_eq!(s2.downloads.lock().unwrap().len(), 2);
        assert_eq!(installed_in(&root)[0].version, "2.0.0");
        let gone = sync_with(&site(200, vec![]).url, "good-token", &keys, &root).unwrap();
        assert_eq!(gone.removed, vec!["Ink Lab".to_string()]);
        assert!(installed_in(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pack_that_fails_its_checks_is_refused_and_the_old_one_stays() {
        let (sk, keys) = key();
        let root = tmp("refuse");
        sync_with(
            &site(200, vec![listed(&sk, "ink-lab", "1.0.0", 0)]).url,
            "good-token",
            &keys,
            &root,
        )
        .unwrap();
        // signed by someone else
        let other = SigningKey::from_bytes(&[8u8; 32]);
        let forged = listed(&other, "ink-lab", "6.6.6", 0);
        let r = sync_with(&site(200, vec![forged]).url, "good-token", &keys, &root).unwrap();
        assert_eq!(r.refused.len(), 1);
        assert!(r.note().contains("wasn’t added"));
        assert_eq!(installed_in(&root)[0].version, "1.0.0");
        // a file that isn't what was signed
        let (l, mut f) = listed(&sk, "ink-lab", "3.0.0", 0);
        f.insert("ink-lab-dip-pen.myb".into(), b"changed".to_vec());
        let r = sync_with(&site(200, vec![(l, f)]).url, "good-token", &keys, &root).unwrap();
        assert_eq!(r.refused[0].1, "ink-lab-dip-pen.myb isn't what was signed");
        assert_eq!(installed_in(&root)[0].version, "1.0.0");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn not_subscribed_any_more_deletes_them_and_an_unknown_token_is_unlinked() {
        let (sk, keys) = key();
        let root = tmp("ended");
        sync_with(
            &site(200, vec![listed(&sk, "ink-lab", "1.0.0", 0)]).url,
            "good-token",
            &keys,
            &root,
        )
        .unwrap();
        let ended = sync_with(&site(403, vec![]).url, "good-token", &keys, &root).unwrap();
        assert_eq!(ended.ended, Some(vec!["Ink Lab".to_string()]));
        assert!(ended.note().contains("Your subscription ended"));
        assert!(installed_in(&root).is_empty());
        assert_eq!(
            sync_with(&site(200, vec![]).url, "stale-token", &keys, &root),
            Err(SyncError::Unlinked)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn monthly_packs_stay_when_the_subscription_ends_and_come_to_a_new_computer() {
        let (sk, keys) = key();
        let root = tmp("monthly");
        sync_with(
            &site(
                200,
                vec![
                    listed(&sk, "ink-lab", "1.0.0", 0),
                    monthly(&sk, "dec-2026", "2026-12"),
                ],
            )
            .url,
            "good-token",
            &keys,
            &root,
        )
        .unwrap();
        assert_eq!(month_of(&root.join("dec-2026")).as_deref(), Some("2026-12"));
        // the subscription ends: the monthly pack stays, and still shows
        let ended = sync_with(&site(403, vec![]).url, "good-token", &keys, &root).unwrap();
        assert_eq!(ended.ended, Some(vec!["Ink Lab".to_string()]));
        assert!(ended.note().contains("monthly packs are yours to keep"));
        let left: Vec<String> = installed_in(&root).into_iter().map(|l| l.id).collect();
        assert_eq!(left, vec!["dec-2026".to_string()]);
        // and a former subscriber's new computer gets it from the website
        let fresh = tmp("monthly-new");
        let got = sync_with(
            &site_for(200, false, vec![monthly(&sk, "dec-2026", "2026-12")]).url,
            "good-token",
            &keys,
            &fresh,
        )
        .unwrap();
        assert_eq!(got.added, vec!["Ink Lab".to_string()]);
        assert_eq!(installed_in(&fresh).len(), 1);
        // (unlinking keeps it too)
        remove_all_in(&fresh);
        assert_eq!(installed_in(&fresh).len(), 1);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&fresh);
    }
}
