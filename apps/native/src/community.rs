//! Community brushes in the app (S21-T10, T11, T12; ADR-0018): the packs a person published
//! and the ones they favourited on krayumi.com come to the app, checked, and stay offline.
//!
//! - **Linking** (no password in the app): [`start_link`] gets a code and opens the website,
//!   the person approves it there, [`poll_link`] gets the app's own token, kept in
//!   `account.json` in the config folder (readable by the person only, like `ai.json`).
//!   [`unlink`] forgets it here and on the website.
//! - **Sync** ([`sync`]): the account's library from the website; every pack not here yet is
//!   **checked before anything is installed**: the site's Ed25519 signature over its listing
//!   (one of [`PACK_KEYS`]), then each downloaded file's SHA-256 against that listing. A pack
//!   that fails either is refused whole. Checked packs become My brushes, a set per pack,
//!   recorded in `community.json`. Packs no longer in the library are taken out, with the
//!   reason when the website gives one ("removed by its creator").
//! - **Offline:** installed packs are ordinary My brushes; nothing is fetched to use them.
//! - `KRAYUMI_SITE` points it at another website (checks, a local one); `KRAYUMI_PACK_KEY`
//!   (`<key id>:<base64 public key>`) adds a signing key (the e2e site's own).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::shell::engine::brushes::import::{self, Extras, Grey, Imported};
use crate::shell::engine::brushes::mine::{self, Custom};
use crate::shell::engine::brushes::{GrainMotion, Texture, procreate};

/// The website.
pub const SITE: &str = "https://krayumi.com";
/// The website's pack-signing public keys: (key id, raw Ed25519 public key, base64). The
/// private key lives only on the website (`apps/web/scripts/brush-signing-key.mjs`, made by the
/// owner on 2026-12-17). It signs community packs and Krayumi's own subscription packs.
pub const PACK_KEYS: &[(&str, &str)] = &[(
    "9aa8a29d00ab71aa",
    "cdSkGY97jnCE2R9kXZK6ILz4GqN48/njxg96YZH4paY=",
)];
/// The largest pack downloaded, all its files together.
pub const MAX_PACK_BYTES: u64 = 60_000_000;

pub fn site() -> String {
    // (a unit test never reaches the real one: nothing answers here)
    let usual = if cfg!(test) {
        "http://127.0.0.1:9"
    } else {
        SITE
    };
    std::env::var("KRAYUMI_SITE")
        .unwrap_or_else(|_| usual.into())
        .trim_end_matches('/')
        .to_string()
}

pub(crate) fn keys() -> Vec<(String, [u8; 32])> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut out: Vec<(String, String)> = PACK_KEYS
        .iter()
        .map(|(i, k)| (i.to_string(), k.to_string()))
        .collect();
    if let Ok(v) = std::env::var("KRAYUMI_PACK_KEY")
        && let Some((i, k)) = v.split_once(':')
    {
        out.push((i.trim().into(), k.trim().into()));
    }
    out.into_iter()
        .filter_map(|(i, k)| {
            let raw: [u8; 32] = b64.decode(k).ok()?.try_into().ok()?;
            Some((i, raw))
        })
        .collect()
}

pub(crate) fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(secs)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into()
}

// ── the account ───────────────────────────────────────────────────────────────────────

/// `account.json`: the app's token for the person's account.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub token: String,
    /// when it was linked (seconds since 1970)
    pub linked_at: u64,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("token", &if self.token.is_empty() { "" } else { "(set)" })
            .field("linked_at", &self.linked_at)
            .finish()
    }
}

fn account_file() -> PathBuf {
    crate::paths::config_dir().join("account.json")
}

pub fn load_account() -> Option<Account> {
    let a: Account = serde_json::from_slice(&std::fs::read(account_file()).ok()?).ok()?;
    (!a.token.is_empty()).then_some(a)
}

/// Writes `bytes` to `path`, readable by the person only.
pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("part");
    #[cfg(unix)]
    let f = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
    };
    #[cfg(not(unix))]
    let f = std::fs::File::create(&tmp);
    use std::io::Write;
    f.and_then(|mut f| f.write_all(bytes))
        .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn save_account(a: &Account) -> Result<(), String> {
    write_private(
        &account_file(),
        &serde_json::to_vec_pretty(a).map_err(|e| e.to_string())?,
    )
}

// ── linking ───────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Link {
    pub code: String,
    pub poll: String,
    pub url: String,
}

/// Starts linking: the code to show, the secret to ask with, the page to open.
pub fn start_link(site: &str, name: &str) -> Result<Link, String> {
    let mut r = agent(20)
        .post(&format!("{site}/api/app/link"))
        .send_json(serde_json::json!({ "name": name }))
        .map_err(|e| format!("couldn't reach krayumi.com: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("krayumi.com said no ({})", r.status().as_u16()));
    }
    r.body_mut()
        .with_config()
        .limit(1 << 16)
        .read_json::<Link>()
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub enum Poll {
    Pending,
    Expired,
    Linked(String),
}

/// Whether the link was approved: still waiting, run out, or the app's token.
pub fn poll_link(site: &str, poll: &str) -> Result<Poll, String> {
    #[derive(Deserialize)]
    struct Answer {
        state: String,
        #[serde(default)]
        token: String,
    }
    let mut r = agent(20)
        .post(&format!("{site}/api/app/link/poll"))
        .send_json(serde_json::json!({ "poll": poll }))
        .map_err(|e| format!("couldn't reach krayumi.com: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("krayumi.com said no ({})", r.status().as_u16()));
    }
    let a: Answer = r
        .body_mut()
        .with_config()
        .limit(1 << 16)
        .read_json()
        .map_err(|e| e.to_string())?;
    Ok(match a.state.as_str() {
        "linked" if !a.token.is_empty() => Poll::Linked(a.token),
        "pending" => Poll::Pending,
        _ => Poll::Expired,
    })
}

/// Forgets the account here, and ends the token on the website (best effort).
pub fn unlink(site: &str) {
    if let Some(a) = load_account() {
        let _ = agent(10)
            .post(&format!("{site}/api/app/unlink"))
            .header("authorization", &format!("Bearer {}", a.token))
            .send_json(serde_json::json!({}));
    }
    let _ = std::fs::remove_file(account_file());
}

// ── the library and its checks ────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PackFile {
    pub path: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pack {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub creator: String,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub key_id: Option<String>,
    pub files: Vec<PackFile>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub id: String,
    pub name: String,
    pub removed_by: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub published: Vec<Pack>,
    #[serde(default)]
    pub favourites: Vec<Pack>,
    #[serde(default)]
    pub removed: Vec<Removed>,
}

/// Why a sync stopped before it began.
#[derive(Debug, Clone, PartialEq)]
pub enum SyncError {
    /// the website doesn't know the token any more: the app is unlinked
    Unlinked,
    Other(String),
}

pub fn fetch_library(site: &str, token: &str) -> Result<Library, SyncError> {
    let mut r = agent(30)
        .get(&format!("{site}/api/community/brushes/library"))
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| SyncError::Other(format!("couldn't reach krayumi.com: {e}")))?;
    match r.status().as_u16() {
        200 => {}
        401 => return Err(SyncError::Unlinked),
        s => return Err(SyncError::Other(format!("krayumi.com said no ({s})"))),
    }
    r.body_mut()
        .with_config()
        .limit(8 << 20)
        .read_json::<Library>()
        .map_err(|e| SyncError::Other(e.to_string()))
}

/// What the website signed: the header, the pack's id, then each file (by path) with its
/// SHA-256 and size (the website's `lib/server/pack-sign.ts`).
pub fn listing(pack: &Pack) -> String {
    let mut files: Vec<&PackFile> = pack.files.iter().collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out = format!("krayumi-pack-v1\n{}\n", pack.id);
    for f in files {
        out.push_str(&format!("{} {} {}\n", f.path, f.sha256, f.bytes));
    }
    out
}

/// The pack's signature checks out with one of the website's keys.
pub fn verify_pack(pack: &Pack, keys: &[(String, [u8; 32])]) -> Result<(), String> {
    let (Some(sig), Some(key_id)) = (&pack.signature, &pack.key_id) else {
        return Err("it isn't signed".into());
    };
    let Some((_, raw)) = keys.iter().find(|(i, _)| i == key_id) else {
        return Err("it's signed with a key this app doesn't know".into());
    };
    let b64 = base64::engine::general_purpose::STANDARD;
    let sig: [u8; 64] = b64
        .decode(sig)
        .ok()
        .and_then(|s| s.try_into().ok())
        .ok_or("its signature is damaged")?;
    let key = ed25519_dalek::VerifyingKey::from_bytes(raw).map_err(|_| "a damaged key")?;
    key.verify_strict(
        listing(pack).as_bytes(),
        &ed25519_dalek::Signature::from_bytes(&sig),
    )
    .map_err(|_| "its signature doesn't match: it may have been changed".to_string())
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Every file of `pack`, downloaded and checked against its listing.
fn download_pack(site: &str, pack: &Pack) -> Result<HashMap<String, Vec<u8>>, String> {
    let total: u64 = pack.files.iter().map(|f| f.bytes).sum();
    if total > MAX_PACK_BYTES || pack.files.len() > 400 {
        return Err("it's too big".into());
    }
    let a = agent(120);
    let mut out = HashMap::new();
    for f in &pack.files {
        let url = if f.url.starts_with('/') {
            format!("{site}{}", f.url)
        } else {
            f.url.clone()
        };
        if !(url.starts_with("https://")
            || url.starts_with("http://127.0.0.1")
            || url.starts_with("http://localhost"))
        {
            return Err("a file's address isn't safe".into());
        }
        let mut r = a
            .get(&url)
            .call()
            .map_err(|e| format!("couldn't download it: {e}"))?;
        if !r.status().is_success() {
            return Err(format!("a file is missing ({})", r.status().as_u16()));
        }
        let bytes = r
            .body_mut()
            .with_config()
            .limit(f.bytes + 1)
            .read_to_vec()
            .map_err(|e| format!("couldn't download it: {e}"))?;
        if bytes.len() as u64 != f.bytes || hex(&Sha256::digest(&bytes)) != f.sha256 {
            return Err("a file doesn't match its listing: it may have been changed".into());
        }
        out.insert(f.path.clone(), bytes);
    }
    Ok(out)
}

// ── installing ────────────────────────────────────────────────────────────────────────

fn grey_png(bytes: &[u8]) -> Result<Grey, String> {
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .map_err(|_| "a damaged picture")?;
    let info = r.info();
    if info.color_type != png::ColorType::Grayscale || info.bit_depth != png::BitDepth::Eight {
        return Err("a picture that isn't plain grey".into());
    }
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return Err("a picture of the wrong size".into());
    }
    let mut px = vec![0; r.output_buffer_size().ok_or("a damaged picture")?];
    r.next_frame(&mut px).map_err(|_| "a damaged picture")?;
    px.truncate((w * h) as usize);
    Ok(Grey { w, h, px })
}

fn text_of(files: &HashMap<String, Vec<u8>>, path: &str) -> Result<String, String> {
    let b = files.get(path).ok_or("a file it names is missing")?;
    String::from_utf8(b.clone()).map_err(|_| "a damaged settings file".into())
}

fn f32_of(v: &Value) -> Option<f32> {
    v.as_f64().filter(|f| f.is_finite()).map(|f| f as f32)
}

/// A checked pack's brushes, kept as My brushes: what was added, with its tapers and glazes.
pub fn install(files: &HashMap<String, Vec<u8>>) -> Result<Vec<(Custom, Extras)>, String> {
    let manifest: Value =
        serde_json::from_slice(files.get("pack.json").ok_or("it has no pack.json")?)
            .map_err(|_| "a damaged pack.json")?;
    if manifest["krayumiPack"].as_i64() != Some(1) {
        return Err("a pack this app doesn't read".into());
    }
    let mut imported = Vec::new();
    let mut added = Vec::new();
    for b in manifest["brushes"]
        .as_array()
        .into_iter()
        .flatten()
        .take(100)
    {
        let name = b["name"].as_str().unwrap_or("Brush").to_string();
        let pic = |k: &str| -> Result<Option<Grey>, String> {
            match b[k].as_str() {
                Some(p) => Ok(Some(grey_png(
                    files.get(p).ok_or("a picture it names is missing")?,
                )?)),
                None => Ok(None),
            }
        };
        if b["from"] == "krayumi" {
            // one of someone's own Krayumi brushes, rebuilt as the app keeps it
            let source = match b["myb"].as_str() {
                Some(p) => Some(
                    import::parse_myb(&text_of(files, p)?, &name)?
                        .myb
                        .unwrap_or_default(),
                ),
                None => None,
            };
            let kept = mine::save(Custom {
                id: String::new(),
                name: name.clone(),
                // (a brush with no base isn't kept: the usual new brush's, then)
                base: b["base"]
                    .as_str()
                    .filter(|b| !b.is_empty())
                    .unwrap_or(mine::NEW_BRUSH_BASE)
                    .to_string(),
                tweaks: b["tweaks"].as_object().cloned().unwrap_or_default(),
                source,
            });
            if let Some(t) = b["texture"].as_object() {
                let mut t = Value::Object(t.clone());
                for k in ["tip", "grain", "dual"] {
                    if let Some(p) = t[k].as_str().map(str::to_string) {
                        let g = grey_png(files.get(&p).ok_or("a picture it names is missing")?)?;
                        t[k] = mine::save_picture(&name, k, g.w, g.h, g.px)
                            .map_or(Value::Null, Value::String);
                    }
                }
                if let Ok(t) = serde_json::from_value::<Texture>(t) {
                    mine::set_texture_of(&kept.id, Some(t));
                }
            }
            added.push((
                kept,
                Extras {
                    taper: b["taper"].as_f64().map_or(0.0, |t| t as f32),
                    glaze: b["glaze"].as_bool().unwrap_or(false),
                },
            ));
            continue;
        }
        let myb = match b["myb"].as_str() {
            Some(p) => import::parse_myb(&text_of(files, p)?, &name)?.myb,
            None => None,
        };
        let settings = b["settings"].as_object().map(|s| procreate::Settings {
            name: Some(name.clone()),
            tweaks: s
                .get("tweaks")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(Map::new),
            grain_scale: s.get("grainScale").and_then(f32_of),
            grain_strength: s.get("grainStrength").and_then(f32_of),
            grain_motion: s
                .get("grainMotion")
                .and_then(|g| serde_json::from_value::<GrainMotion>(g.clone()).ok())
                .unwrap_or_default(),
            taper: s.get("taper").and_then(f32_of).unwrap_or(0.0),
            glaze: s.get("glaze").and_then(Value::as_bool).unwrap_or(false),
            ..Default::default()
        });
        imported.push(Imported {
            name,
            myb,
            tip: pic("tip")?,
            grain: pic("grain")?,
            settings,
            ..Default::default()
        });
    }
    added.extend(import::keep(imported));
    if added.is_empty() {
        return Err("it has no brushes".into());
    }
    Ok(added)
}

/// `community.json`: the packs installed here, by id: their name and their brushes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Installed {
    pub packs: BTreeMap<String, InstalledPack>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstalledPack {
    pub name: String,
    pub creator: String,
    /// the My brushes it became
    pub brushes: Vec<String>,
}

fn installed_file() -> PathBuf {
    crate::paths::config_dir().join("community.json")
}

pub fn load_installed() -> Installed {
    std::fs::read(installed_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_installed(i: &Installed) -> Result<(), String> {
    write_private(
        &installed_file(),
        &serde_json::to_vec_pretty(i).map_err(|e| e.to_string())?,
    )
}

// ── sync ──────────────────────────────────────────────────────────────────────────────

/// What a sync did, for the window to finish on its own thread (the brush sets and tapers
/// are kept in Settings).
#[derive(Debug, Default)]
pub struct Synced {
    /// each pack installed: its name (the set's) and its brushes
    pub added: Vec<(String, Vec<(Custom, Extras)>)>,
    /// each pack taken out: its name and its brushes' ids
    pub removed: Vec<(String, Vec<String>)>,
    /// one line a pack that was refused or taken out, said plainly
    pub notes: Vec<String>,
}

/// Brings the account's library here: new packs checked and installed, gone ones taken out.
pub fn sync(site: &str, token: &str) -> Result<Synced, SyncError> {
    sync_with(site, token, &keys())
}

/// [`sync`] with the signing keys given (checks).
pub fn sync_with(
    site: &str,
    token: &str,
    keys: &[(String, [u8; 32])],
) -> Result<Synced, SyncError> {
    let lib = fetch_library(site, token)?;
    let mut inst = load_installed();
    let mut out = Synced::default();
    let mut wanted: Vec<&Pack> = Vec::new();
    for p in lib.published.iter().chain(&lib.favourites) {
        if !wanted.iter().any(|w| w.id == p.id) {
            wanted.push(p);
        }
    }
    for p in &wanted {
        if inst.packs.contains_key(&p.id) {
            continue;
        }
        let checked = verify_pack(p, keys).and_then(|()| download_pack(site, p));
        match checked.and_then(|files| install(&files)) {
            Ok(added) => {
                inst.packs.insert(
                    p.id.clone(),
                    InstalledPack {
                        name: p.name.clone(),
                        creator: p.creator.clone(),
                        brushes: added.iter().map(|(c, _)| c.id.clone()).collect(),
                    },
                );
                out.added.push((p.name.clone(), added));
            }
            Err(e) => out.notes.push(format!("“{}” wasn’t added: {e}.", p.name)),
        }
    }
    let gone: Vec<String> = inst
        .packs
        .keys()
        .filter(|id| !wanted.iter().any(|w| &&w.id == id))
        .cloned()
        .collect();
    for id in gone {
        let Some(p) = inst.packs.remove(&id) else {
            continue;
        };
        for b in &p.brushes {
            mine::delete(b);
        }
        let why = lib
            .removed
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.removed_by.as_str());
        out.notes.push(match why {
            Some("creator") => format!("“{}” was removed by its creator.", p.name),
            Some(_) => format!("“{}” was taken down by Krayumi.", p.name),
            None => format!("“{}” is no longer in your library.", p.name),
        });
        out.removed.push((p.name, p.brushes));
    }
    save_installed(&inst).map_err(SyncError::Other)?;
    Ok(out)
}

/// Takes every community pack out (the app was unlinked): their brush ids.
pub fn uninstall_all() -> Vec<(String, Vec<String>)> {
    let inst = load_installed();
    let mut out = Vec::new();
    for (_, p) in inst.packs {
        for b in &p.brushes {
            mine::delete(b);
        }
        out.push((p.name, p.brushes));
    }
    let _ = std::fs::remove_file(installed_file());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer as _, SigningKey};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// The stand-in website's answers, by path: (status, body).
    type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

    const MYB: &[u8] = br#"{"version":3,"settings":{"opaque":{"base_value":0.9,"inputs":{}}}}"#;

    fn home(name: &str) {
        let d = crate::paths::test_root().join(format!(
            "community-{name}-{:?}",
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d));
    }

    fn key() -> (SigningKey, Vec<(String, [u8; 32])>) {
        let k = SigningKey::from_bytes(&[7u8; 32]);
        let keys = vec![("site-key".to_string(), k.verifying_key().to_bytes())];
        (k, keys)
    }

    /// A pack as the website makes it: converted, listed by SHA-256, signed.
    fn made(
        id: &str,
        name: &str,
        bytes: &[u8],
        k: &SigningKey,
        base: &str,
    ) -> (Pack, HashMap<String, Vec<u8>>) {
        let p = krayumi_brush_convert::convert(name, bytes, 50).unwrap();
        let mut files = HashMap::new();
        let mut listed = Vec::new();
        for f in p.files {
            let sha = hex(&Sha256::digest(&f.bytes));
            listed.push(PackFile {
                url: format!("{base}/f/{sha}"),
                sha256: sha,
                bytes: f.bytes.len() as u64,
                path: f.path.clone(),
            });
            files.insert(f.path, f.bytes);
        }
        let mut pack = Pack {
            id: id.into(),
            name: name.trim_end_matches(".myb").into(),
            creator: "Ann".into(),
            signature: None,
            key_id: Some("site-key".into()),
            files: listed,
        };
        let b64 = base64::engine::general_purpose::STANDARD;
        pack.signature = Some(b64.encode(k.sign(listing(&pack).as_bytes()).to_bytes()));
        (pack, files)
    }

    #[test]
    fn the_listing_is_what_the_website_signs() {
        let p = Pack {
            id: "pk1".into(),
            name: "x".into(),
            creator: String::new(),
            signature: None,
            key_id: None,
            files: vec![
                PackFile {
                    path: "pack.json".into(),
                    url: String::new(),
                    sha256: "a".repeat(64),
                    bytes: 10,
                },
                PackFile {
                    path: "brush-01.myb".into(),
                    url: String::new(),
                    sha256: "b".repeat(64),
                    bytes: 20,
                },
            ],
        };
        // (apps/web/src/lib/server/pack-sign.test.ts expects exactly this)
        assert_eq!(
            listing(&p),
            format!(
                "krayumi-pack-v1\npk1\nbrush-01.myb {} 20\npack.json {} 10\n",
                "b".repeat(64),
                "a".repeat(64)
            )
        );
    }

    #[test]
    fn only_a_pack_signed_by_a_known_key_and_unchanged_passes() {
        let (k, keys) = key();
        let (p, _) = made("pk1", "Soft.myb", MYB, &k, "");
        assert_eq!(verify_pack(&p, &keys), Ok(()));
        let mut changed = p.clone();
        changed.files[0].sha256 = "0".repeat(64);
        assert!(
            verify_pack(&changed, &keys)
                .unwrap_err()
                .contains("doesn't match")
        );
        let mut renamed = p.clone();
        renamed.id = "pk2".into();
        assert!(verify_pack(&renamed, &keys).is_err());
        let mut unsigned = p.clone();
        unsigned.signature = None;
        assert_eq!(verify_pack(&unsigned, &keys), Err("it isn't signed".into()));
        assert!(
            verify_pack(&p, &[])
                .unwrap_err()
                .contains("key this app doesn't know")
        );
        let (other, _) = (SigningKey::from_bytes(&[9u8; 32]), ());
        let wrong = vec![("site-key".to_string(), other.verifying_key().to_bytes())];
        assert!(verify_pack(&p, &wrong).is_err());
    }

    #[test]
    fn a_checked_pack_becomes_my_brushes() {
        home("install");
        let (k, _) = key();
        let (_, files) = made("pk1", "Soft.myb", MYB, &k, "");
        let added = install(&files).unwrap();
        assert_eq!(added.len(), 1);
        let kept = mine::get(&added[0].0.id).unwrap();
        assert_eq!(kept.name, "Soft");
        assert!(kept.source.as_deref().unwrap().contains("opaque"));
        // a picture tip comes in as one of My brushes with its picture
        let png = {
            let mut out = Vec::new();
            let mut e = png::Encoder::new(&mut out, 8, 8);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()
                .unwrap()
                .write_image_data(&[0u8; 8 * 8 * 4].map(|_| 200))
                .unwrap();
            out
        };
        let (_, files) = made("pk2", "Dry tip.png", &png, &k, "");
        let added = install(&files).unwrap();
        let t = crate::shell::engine::brushes::texture(&added[0].0.id);
        assert!(t.tip.is_some(), "its tip picture kept");
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    /// The website draws each community brush's sample stroke from the pack alone
    /// (`krayumi_brush_look::pack`, in its converter, #757): it must be the very picture the
    /// brush picker draws once the pack is installed here.
    #[test]
    fn the_websites_stroke_previews_are_the_pickers() {
        use crate::shell::engine::brushes::{self, preview};
        home("previews");
        let grey = |w: u32, h: u32, f: &dyn Fn(u32, u32) -> u8| {
            let mut out = Vec::new();
            let mut e = png::Encoder::new(&mut out, w, h);
            e.set_color(png::ColorType::Grayscale);
            e.set_depth(png::BitDepth::Eight);
            let px: Vec<u8> = (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .map(|(x, y)| f(x, y))
                .collect();
            e.write_header().unwrap().write_image_data(&px).unwrap();
            out
        };
        let mut files: HashMap<String, Vec<u8>> = HashMap::new();
        files.insert(
            "t.png".into(),
            grey(32, 32, &|x, y| {
                if (x as i32 - 16).pow(2) + (y as i32 - 16).pow(2) < 150 {
                    255
                } else {
                    0
                }
            }),
        );
        files.insert(
            "g.png".into(),
            grey(16, 16, &|x, y| ((x * 37 + y * 91) % 256) as u8),
        );
        files.insert(
            "b.myb".into(),
            brushes::bundled("deevad-liner")
                .unwrap()
                .myb
                .as_bytes()
                .to_vec(),
        );
        files.insert(
            "pack.json".into(),
            serde_json::to_vec(&serde_json::json!({"krayumiPack": 1, "brushes": [
                {"name": "Tip", "from": "import", "tip": "t.png",
                 "settings": {"tweaks": {"size": 4.0}, "grainScale": 1.5}},
                {"name": "Own", "from": "krayumi", "base": "deevad-2b-pencil",
                 "tweaks": {"hardness": 0.4},
                 "texture": {"grain": "g.png", "grainStrength": 0.6, "grainScale": 0.5}},
                {"name": "File", "from": "import", "myb": "b.myb"},
            ]}))
            .unwrap(),
        );
        let added = install(&files).unwrap();
        let manifest: Value = serde_json::from_slice(&files["pack.json"]).unwrap();
        let text = |p: &str| files.get(p).and_then(|b| String::from_utf8(b.clone()).ok());
        let library = |id: &str| brushes::bundled(id).map(|b| b.myb.to_string());
        let site = krayumi_brush_look::pack::brushes(&manifest, &text, &library);
        assert_eq!(site.len(), 3);
        assert_eq!(added.len(), 3);
        // (installed in its own order: own brushes, then imported ones)
        for b in &site {
            let b = b.as_ref().unwrap();
            let (kept, _) = added.iter().find(|(c, _)| c.name == b.name).unwrap();
            assert_eq!(brushes::source(&kept.id).unwrap(), b.myb, "{}", b.name);
            let app = preview::draw(&b.myb, &brushes::texture(&kept.id), 112, 112);
            let web = krayumi_brush_look::preview::draw(&b.myb, &b.texture, 112, 112, &mut |p| {
                grey_png(files.get(p)?)
                    .ok()
                    .map(|g| krayumi_brush_look::Grey {
                        w: g.w,
                        h: g.h,
                        px: g.px,
                    })
            });
            assert!(
                app == web,
                "{}: the website's picture differs from the picker's",
                b.name
            );
            assert!(
                app.chunks(4).filter(|p| p[0] < 240).count() > 50,
                "{}: a stroke",
                b.name
            );
        }
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    #[test]
    fn install_refuses_what_isnt_a_pack() {
        home("refuse");
        let mut files = HashMap::new();
        assert!(install(&files).is_err());
        files.insert(
            "pack.json".into(),
            br#"{"krayumiPack":2,"brushes":[]}"#.to_vec(),
        );
        assert!(install(&files).is_err());
        files.insert(
            "pack.json".into(),
            br#"{"krayumiPack":1,"brushes":[{"name":"x","from":"import","tip":"brush-01-tip.png"}]}"#.to_vec(),
        );
        assert!(install(&files).unwrap_err().contains("missing"));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    /// A stand-in website: the library and the files, by path.
    fn site(routes: Routes) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let routes = routes.clone();
                std::thread::spawn(move || {
                    let mut r = BufReader::new(c.try_clone().unwrap());
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let mut auth = String::new();
                    loop {
                        let mut h = String::new();
                        if r.read_line(&mut h).unwrap() <= 2 {
                            break;
                        }
                        if h.to_lowercase().starts_with("authorization:") {
                            auth = h[14..].trim().to_string();
                        }
                    }
                    let (status, body) =
                        if path.starts_with("/api/") && auth != "Bearer good-token-good-token" {
                            (401, b"{}".to_vec())
                        } else {
                            routes
                                .lock()
                                .unwrap()
                                .get(&path)
                                .cloned()
                                .unwrap_or((404, Vec::new()))
                        };
                    let mut c = c;
                    let _ = write!(
                        c,
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = c.write_all(&body);
                });
            }
        });
        base
    }

    #[test]
    fn sync_installs_checked_packs_drops_removed_ones_and_refuses_changed_ones() {
        home("sync");
        let (k, keys) = key();
        let routes: Routes = Default::default();
        let base = site(routes.clone());
        let (good, good_files) = made("pk-good", "Soft.myb", MYB, &k, &base);
        let other = br#"{"version":3,"settings":{"opaque":{"base_value":0.5,"inputs":{}}}}"#;
        let (bad, bad_files) = made("pk-bad", "Changed.myb", other, &k, &base);
        let serve = |files: &HashMap<String, Vec<u8>>, pack: &Pack, tamper: bool| {
            let mut r = routes.lock().unwrap();
            for f in &pack.files {
                let mut b = files[&f.path].clone();
                if tamper && f.path.ends_with(".myb") {
                    b[10] ^= 1;
                }
                r.insert(format!("/f/{}", f.sha256), (200, b));
            }
        };
        serve(&good_files, &good, false);
        serve(&bad_files, &bad, true);
        let lib = |packs: &[&Pack], removed: &str| {
            let packs: Vec<Value> = packs
                .iter()
                .map(|p| {
                    serde_json::json!({
                        "id": p.id, "name": p.name, "creator": p.creator,
                        "signature": p.signature, "keyId": p.key_id,
                        "files": p.files.iter().map(|f| serde_json::json!({
                            "path": f.path, "url": f.url, "sha256": f.sha256, "bytes": f.bytes
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect();
            let body = format!(
                r#"{{"published":[],"favourites":{},"removed":{removed}}}"#,
                Value::Array(packs)
            );
            routes.lock().unwrap().insert(
                "/api/community/brushes/library".into(),
                (200, body.into_bytes()),
            );
        };
        let token = "good-token-good-token";

        // the good pack comes in; the changed one is refused whole
        lib(&[&good, &bad], "[]");
        let s = sync_with(&base, token, &keys).unwrap();
        assert_eq!(s.added.len(), 1, "{:?}", s.notes);
        assert_eq!(s.added[0].0, "Soft");
        assert!(
            s.notes.iter().any(
                |n| n.contains("“Changed” wasn’t added") && n.contains("may have been changed")
            )
        );
        let id = s.added[0].1[0].0.id.clone();
        assert!(mine::get(&id).is_some());
        assert!(load_installed().packs.contains_key("pk-good"));
        // a second sync adds nothing again
        assert!(sync_with(&base, token, &keys).unwrap().added.is_empty());

        // its creator removed it: it leaves this app, and the app says who removed it
        lib(
            &[],
            r#"[{"id":"pk-good","name":"Soft","removedBy":"creator","removedAt":1}]"#,
        );
        let s = sync_with(&base, token, &keys).unwrap();
        assert_eq!(s.removed, vec![("Soft".to_string(), vec![id.clone()])]);
        assert!(
            s.notes
                .contains(&"“Soft” was removed by its creator.".to_string())
        );
        assert!(mine::get(&id).is_none());

        // unlinked on the website: the sync says so
        assert_eq!(
            sync_with(&base, "stale-token-stale-token", &keys).unwrap_err(),
            SyncError::Unlinked
        );
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    #[test]
    fn the_account_file_is_private_and_its_token_never_printed() {
        home("account");
        assert!(load_account().is_none());
        save_account(&Account {
            token: "secret-token".into(),
            linked_at: 1,
        })
        .unwrap();
        assert_eq!(load_account().unwrap().token, "secret-token");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(account_file())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "only its owner can read it");
        }
        assert!(!format!("{:?}", load_account().unwrap()).contains("secret-token"));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }
}
