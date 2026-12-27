//! Updates for the native app's beta, from GitHub Releases: the Native release workflow puts
//! each version's packages on its release, signed with the release key, and the channel's
//! manifest (`latest.json`, Tauri's updater format) on the `native-beta-channel` release,
//! which this reads. Never installed without asking.
//!
//! - **Looking:** as the app starts (while its start-up screen shows) and every 6 hours, unless Settings says not to
//!   (`checkUpdates`); never in a development build. A version the person skipped
//!   (`skipVersion`) isn't offered again unless they press Check now.
//! - **Installing:** an AppImage replaces itself: the new one is downloaded beside it, its
//!   signature checked against the release key, then put in its place and started. On
//!   Windows, an installed copy (the setup's, with its uninstaller beside it) downloads the
//!   new setup, checks its signature, and on Restart runs it quietly once this one has
//!   closed, then starts the new version. Installed another way (a .deb, the portable .zip),
//!   the update is offered as a download from the releases page instead.
//!
//! - **Early betas for subscribers** (S17-T09, #563): a version can go out to subscribers first,
//!   on the `native-early-channel` release (the Native release workflow's "early" box). A
//!   linked app with a good subscription pass and Settings' `earlyBetas` on looks there too,
//!   and is offered whichever of the two is newer ([`newer`]); everyone else only ever looks at
//!   the beta channel.
//!
//! Everything that waits on the network runs on a thread of its own ([`Updater`]); the
//! window only reads what it found.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Deserialize;

/// Where the native beta's releases are offered.
pub const CHANNEL_URL: &str =
    "https://github.com/InfernalSugar/krayumi/releases/download/native-beta-channel/latest.json";
/// Where versions out to subscribers first are offered (S17-T09).
pub const EARLY_URL: &str =
    "https://github.com/InfernalSugar/krayumi/releases/download/native-early-channel/latest.json";

/// The early channel beside a channel's manifest (the beta channel's: [`EARLY_URL`]).
pub fn early_url_of(url: &str) -> String {
    url.replace("native-beta-channel", "native-early-channel")
}

/// The release key's public half (the current app's, in its `tauri.conf.json`): minisign's
/// public key file, base64.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDZFQThDQzI5N0M1NzM4QjMKUldTek9GZDhLY3lvYnZXWjB6Y2hpSFcxajhXV3JxbmQxVklpalNlNWxLU1BNY3NBd0U4M0hHVWkK";
/// The first look, at once (on its own thread: the start-up screen never waits for it); then
/// every few hours.
pub const FIRST_CHECK: Duration = Duration::ZERO;
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
/// This build's own version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The updater's key for this computer (as Tauri names them).
#[cfg(all(windows, target_arch = "x86_64"))]
pub const PLATFORM: &str = "windows-x86_64";
#[cfg(all(not(windows), target_arch = "x86_64"))]
pub const PLATFORM: &str = "linux-x86_64";
#[cfg(all(not(windows), target_arch = "aarch64"))]
pub const PLATFORM: &str = "linux-aarch64";
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub const PLATFORM: &str = "linux-other";
#[cfg(all(windows, target_arch = "aarch64"))]
pub const PLATFORM: &str = "windows-aarch64";

/// Where a new version is downloaded from by hand (an update this build can't install
/// itself: a .deb, or Windows, where the installer comes from the releases page).
pub const DOWNLOAD_PAGE: &str = "https://github.com/InfernalSugar/krayumi/releases";

/// The manifest the website serves (Tauri's updater format).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default)]
    pub platforms: std::collections::BTreeMap<String, Package>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Package {
    /// minisign's signature file of the package, base64
    pub signature: String,
    pub url: String,
}

/// A version found newer than this one.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub version: String,
    pub notes: String,
    /// this computer's package (None: none for it, so it's offered as a download page)
    pub package: Option<Package>,
}

/// A version's parts: the numbers and the pre-release identifiers ("0.9.0-beta.2").
fn parse(v: &str) -> Option<([u64; 3], Vec<&str>)> {
    let v = v.split('+').next()?;
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, p.split('.').collect::<Vec<_>>()),
        None => (v, Vec::new()),
    };
    let mut n = [0u64; 3];
    let mut parts = core.split('.');
    for x in &mut n {
        let p = parts.next()?;
        if p.is_empty()
            || (p.len() > 1 && p.starts_with('0'))
            || !p.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *x = p.parse().ok()?;
    }
    if parts.next().is_some() || pre.iter().any(|p| p.is_empty()) {
        return None;
    }
    Some((n, pre))
}

/// Order two versions as semver does (a preview comes before its release), as the website's
/// `compareVersions`. None: one isn't a version.
pub fn compare(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering::*;
    let (na, ra) = parse(a)?;
    let (nb, rb) = parse(b)?;
    let o = na.cmp(&nb);
    if o != Equal {
        return Some(o);
    }
    match (ra.is_empty(), rb.is_empty()) {
        (true, true) => return Some(Equal),
        (true, false) => return Some(Greater),
        (false, true) => return Some(Less),
        _ => {}
    }
    for i in 0..ra.len().max(rb.len()) {
        let (Some(x), Some(y)) = (ra.get(i), rb.get(i)) else {
            return Some(if ra.len() < rb.len() { Less } else { Greater });
        };
        let (nx, ny) = (x.parse::<u64>().ok(), y.parse::<u64>().ok());
        let o = match (nx, ny) {
            (Some(p), Some(q)) => p.cmp(&q),
            (Some(_), None) => Less,
            (None, Some(_)) => Greater,
            (None, None) => x.cmp(y),
        };
        if o != Equal {
            return Some(o);
        }
    }
    Some(Equal)
}

/// The newer of two offers (either may be none).
pub fn newer(a: Option<Offer>, b: Option<Offer>) -> Option<Offer> {
    match (a, b) {
        (Some(a), Some(b)) => {
            if compare(&b.version, &a.version) == Some(std::cmp::Ordering::Greater) {
                Some(b)
            } else {
                Some(a)
            }
        }
        (a, b) => a.or(b),
    }
}

/// What a manifest offers this build: a newer version, not the one skipped (`skip` empty:
/// none), as the current app's `shouldOffer`.
pub fn offer_of(m: &Manifest, current: &str, skip: &str) -> Option<Offer> {
    if compare(&m.version, current)? != std::cmp::Ordering::Greater || m.version == skip {
        return None;
    }
    Some(Offer {
        version: m.version.clone(),
        notes: m.notes.trim().to_string(),
        package: m.platforms.get(PLATFORM).cloned(),
    })
}

/// Whether `bytes` are what the release key signed (`signature`: minisign's signature file,
/// base64, as the manifest has it).
pub fn verify(bytes: &[u8], signature: &str, public_key: &str) -> Result<(), String> {
    use data_encoding::BASE64;
    let text = |b64: &str, what: &str| -> Result<String, String> {
        let raw = BASE64
            .decode(b64.trim().as_bytes())
            .map_err(|_| format!("the {what} isn't base64"))?;
        String::from_utf8(raw).map_err(|_| format!("the {what} isn't text"))
    };
    let key = minisign_verify::PublicKey::decode(&text(public_key, "key")?)
        .map_err(|e| format!("the release key: {e}"))?;
    let sig = minisign_verify::Signature::decode(&text(signature, "signature")?)
        .map_err(|e| format!("the signature: {e}"))?;
    key.verify(bytes, &sig, false)
        .map_err(|_| "the download isn't signed by the release key".to_string())
}

/// Whether a (verified) signature was made for the package of `version`. The signature's
/// signed note names the file it was made for (`file:Krayumi-beta_<version>_…`), and the
/// version offered comes from the update list, which isn't signed: without this, whoever
/// could change that list could offer an old, genuinely signed build as the newest one.
pub fn signed_for(signature: &str, version: &str) -> Result<(), String> {
    use data_encoding::BASE64;
    let wrong = || "the download isn't the version the update offered".to_string();
    let raw = BASE64
        .decode(signature.trim().as_bytes())
        .map_err(|_| wrong())?;
    let text = String::from_utf8(raw).map_err(|_| wrong())?;
    let sig = minisign_verify::Signature::decode(&text).map_err(|_| wrong())?;
    let file = sig
        .trusted_comment()
        .split('\t')
        .find_map(|part| part.trim().strip_prefix("file:"))
        .ok_or_else(wrong)?;
    (!version.is_empty() && file.contains(&format!("_{version}_")))
        .then_some(())
        .ok_or_else(wrong)
}

/// The AppImage this app runs from (it can replace itself), if it runs from one.
pub fn appimage() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("APPIMAGE")?);
    p.is_file().then_some(p)
}

/// What this copy can update: its AppImage (Linux), or its program when the setup installed
/// it (Windows: its uninstaller is beside it; a portable copy has none). None: it can't
/// update itself.
pub fn updatable() -> Option<PathBuf> {
    if cfg!(windows) {
        let exe = std::env::current_exe().ok()?;
        exe.parent()?.join("uninstall.exe").is_file().then_some(exe)
    } else {
        appimage()
    }
}

/// Windows: the new setup, checked and waiting for Restart.
static WAITING_SETUP: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Windows: the new version's setup (`bytes`, checked against the release key) kept in the
/// temporary folder until Restart runs it.
pub fn keep_setup(bytes: &[u8], signature: &str, public_key: &str) -> Result<PathBuf, String> {
    verify(bytes, signature, public_key)?;
    let dir = std::env::temp_dir().join("krayumi-update");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("couldn't make a folder for the update: {e}"))?;
    let p = dir.join("Krayumi-beta-setup.exe");
    std::fs::write(&p, bytes).map_err(|e| format!("couldn't write the update: {e}"))?;
    if let Ok(mut w) = WAITING_SETUP.lock() {
        *w = Some(p.clone());
    }
    Ok(p)
}

/// The command that, once this app has closed, runs the setup quietly and starts the new
/// version (Windows' `cmd`: a short wait, the setup with /S, then the program).
pub fn setup_command(setup: &Path, program: &Path) -> String {
    format!(
        "ping -n 3 127.0.0.1 >nul & \"{}\" /S & start \"\" \"{}\"",
        setup.display(),
        program.display()
    )
}

/// The update put in place of the AppImage at `target`: `bytes` checked against the release
/// key, written beside it, made runnable, then renamed over it (the running app keeps its
/// old file open until it restarts).
pub fn install(
    target: &Path,
    bytes: &[u8],
    signature: &str,
    public_key: &str,
) -> Result<(), String> {
    verify(bytes, signature, public_key)?;
    let dir = target.parent().ok_or("the AppImage has no folder")?;
    let name = target
        .file_name()
        .ok_or("the AppImage has no name")?
        .to_string_lossy()
        .to_string();
    // (a new file of this app's own, under a name nobody could have put there first: in a
    // folder others can write to, a file waiting under a known name could be swapped for
    // another between the check and the rename)
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let next = dir.join(format!(".{name}.update-{}-{stamp:x}", std::process::id()));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o755);
    }
    let written = open
        .open(&next)
        .and_then(|mut f| std::io::Write::write_all(&mut f, bytes).and_then(|()| f.sync_all()));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&next);
        return Err(format!("couldn't write the update: {e}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("couldn't make the update runnable: {e}"))?;
    }
    std::fs::rename(&next, target).map_err(|e| {
        let _ = std::fs::remove_file(&next);
        format!("couldn't put the update in place: {e}")
    })
}

/// The largest download taken (an AppImage is ~100 MB).
const MAX_BYTES: u64 = 1 << 30;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// The manifest at `url`.
pub fn fetch_manifest(url: &str) -> Result<Manifest, String> {
    let mut r = agent()
        .get(url)
        .call()
        .map_err(|e| format!("couldn't reach GitHub to look for updates: {e}"))?;
    r.body_mut()
        .with_config()
        .limit(1 << 20)
        .read_json::<Manifest>()
        .map_err(|e| format!("the update channel's answer: {e}"))
}

/// A package's bytes, `progress(got, total)` as they come.
pub fn download(url: &str, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<Vec<u8>, String> {
    let dl = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .build();
    let agent: ureq::Agent = dl.into();
    let mut r = agent
        .get(url)
        .call()
        .map_err(|e| format!("couldn't download the update: {e}"))?;
    let total = r
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let mut out = Vec::with_capacity(total.unwrap_or(0).min(MAX_BYTES) as usize);
    let mut rd = r.body_mut().with_config().limit(MAX_BYTES).reader();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = rd
            .read(&mut buf)
            .map_err(|e| format!("the download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        progress(out.len() as u64, total);
    }
    Ok(out)
}

/// What the corner card shows (the current app's `UpdateStage`).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Stage {
    #[default]
    None,
    Offered(Offer),
    Downloading {
        offer: Offer,
        got: u64,
        total: Option<u64>,
    },
    /// put in place: restarting starts the new version
    Ready(Offer),
    Failed {
        offer: Option<Offer>,
        message: String,
    },
}

/// What the window asks of the updater's thread, and what it hears back.
enum Ask {
    /// (early: look at the early channel too)
    Check {
        skip: String,
        asked: bool,
        early: bool,
    },
    Install(Offer),
}

#[derive(Debug)]
pub enum Heard {
    /// (asked: the person pressed Check now)
    Found {
        offer: Option<Offer>,
        asked: bool,
    },
    Progress {
        got: u64,
        total: Option<u64>,
    },
    Installed,
    Failed(String),
}

/// The updater's thread and its timing.
pub struct Updater {
    tx: mpsc::Sender<Ask>,
    rx: mpsc::Receiver<Heard>,
    next: Option<Instant>,
    /// a look is under way
    busy: bool,
    /// a download is
    installing: bool,
    /// Settings lets it look at the early channel (it does when the subscription pass is good
    /// too, S17-T09)
    pub early_on: bool,
}

impl Updater {
    /// The thread, looking at `url` (`KRAYUMI_UPDATES_URL` can point it elsewhere).
    pub fn start(url: String) -> Updater {
        Updater::start_with(url, PUBLIC_KEY.to_string(), updatable)
    }

    /// The thread, with the key the packages are checked against and where this app runs
    /// from (the checks' own).
    // (a thread the system can't start: out of resources, nothing to carry on with)
    #[allow(clippy::expect_used)]
    pub fn start_with(url: String, key: String, target: fn() -> Option<PathBuf>) -> Updater {
        let (tx, ask_rx) = mpsc::channel::<Ask>();
        let (heard_tx, rx) = mpsc::channel::<Heard>();
        std::thread::Builder::new()
            .name("updates".into())
            .spawn(move || {
                for a in ask_rx {
                    let said = match a {
                        Ask::Check { skip, asked, early } => {
                            let skip = if asked { "" } else { skip.as_str() };
                            // (a subscriber's: the early channel too, whichever is newer)
                            let soon = early
                                .then(|| fetch_manifest(&early_url_of(&url)).ok())
                                .flatten()
                                .and_then(|m| offer_of(&m, VERSION, skip));
                            match fetch_manifest(&url) {
                                Ok(m) => Heard::Found {
                                    offer: newer(offer_of(&m, VERSION, skip), soon),
                                    asked,
                                },
                                Err(_) if soon.is_some() => Heard::Found { offer: soon, asked },
                                Err(e) => Heard::Failed(e),
                            }
                        }
                        Ask::Install(offer) => install_offer(&offer, &heard_tx, &key, target()),
                    };
                    if heard_tx.send(said).is_err() {
                        break;
                    }
                }
            })
            .expect("the updates thread");
        Updater {
            tx,
            rx,
            next: Some(Instant::now() + FIRST_CHECK),
            busy: false,
            installing: false,
            early_on: false,
        }
    }

    /// Whether this build looks for updates at all (not a development build, nor when
    /// `KRAYUMI_UPDATES=off`).
    pub fn wanted() -> bool {
        !cfg!(debug_assertions) && std::env::var_os("KRAYUMI_UPDATES").is_none_or(|v| v != "off")
    }

    /// Look now (the timer's look, or the person's Check now).
    pub fn check(&mut self, skip: &str, asked: bool) {
        if self.busy {
            return;
        }
        self.busy = true;
        // (the pass checked only now, when it looks: not every frame)
        let early = self.early_on && crate::subscription::current().is_some();
        let _ = self.tx.send(Ask::Check {
            skip: skip.to_string(),
            asked,
            early,
        });
        self.next = Some(Instant::now() + CHECK_EVERY);
    }

    pub fn install(&mut self, offer: Offer) {
        self.installing = true;
        let _ = self.tx.send(Ask::Install(offer));
    }

    /// (checks: the timer's look made due now)
    #[cfg(test)]
    pub fn make_due(&mut self) {
        self.next = Some(Instant::now());
    }

    /// The timer's look when it's due (`on`: Settings lets it look).
    pub fn tick(&mut self, on: bool, skip: &str) {
        if on && self.next.is_some_and(|t| Instant::now() >= t) {
            self.check(skip, false);
        }
    }

    /// When the timer next looks.
    pub fn next_at(&self) -> Option<Instant> {
        self.next
    }

    /// Whether an answer is awaited (a look or a download under way).
    pub fn waiting(&self) -> bool {
        self.busy || self.installing
    }

    /// What the thread said since.
    pub fn heard(&mut self) -> Vec<Heard> {
        let v: Vec<Heard> = self.rx.try_iter().collect();
        for h in &v {
            match h {
                Heard::Found { .. } => self.busy = false,
                Heard::Installed => self.installing = false,
                // (a look's failure or a download's: whichever was under way)
                Heard::Failed(_) => {
                    if self.installing {
                        self.installing = false;
                    } else {
                        self.busy = false;
                    }
                }
                Heard::Progress { .. } => {}
            }
        }
        v
    }
}

fn install_offer(
    offer: &Offer,
    tx: &mpsc::Sender<Heard>,
    key: &str,
    target: Option<PathBuf>,
) -> Heard {
    let (Some(p), Some(target)) = (&offer.package, target) else {
        return Heard::Failed(
            "this copy can't update itself: download the new one from the website".into(),
        );
    };
    let mut last = Instant::now();
    let bytes = match download(&p.url, &mut |got, total| {
        if last.elapsed() >= Duration::from_millis(200) {
            last = Instant::now();
            let _ = tx.send(Heard::Progress { got, total });
        }
    }) {
        Ok(b) => b,
        Err(e) => return Heard::Failed(e),
    };
    // (checked against the release key, and that it's the version offered, before anything
    // is kept or put in place)
    let checked =
        verify(&bytes, &p.signature, key).and_then(|()| signed_for(&p.signature, &offer.version));
    let done = checked.and_then(|()| {
        if cfg!(windows) {
            keep_setup(&bytes, &p.signature, key).map(|_| ())
        } else {
            install(&target, &bytes, &p.signature, key)
        }
    });
    match done {
        Ok(()) => Heard::Installed,
        Err(e) => Heard::Failed(e),
    }
}

/// Start the new version as this one leaves: the AppImage put in place; on Windows, the
/// setup waiting (run quietly once this has closed, then the program).
pub fn start_new() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let setup = WAITING_SETUP.lock().ok().and_then(|w| w.clone());
        if let (Some(setup), Ok(exe)) = (setup, std::env::current_exe()) {
            // (no console window)
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = std::process::Command::new("cmd")
                .arg("/C")
                .raw_arg(setup_command(&setup, &exe))
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
    }
    #[cfg(not(windows))]
    if let Some(p) = appimage() {
        let _ = std::process::Command::new(p).spawn();
    }
}

/// "12.3 of 140 MB" (the current app's `progressText`).
pub fn progress_text(got: u64, total: Option<u64>) -> String {
    let mb = |n: u64| {
        let v = n as f64 / 1_048_576.0;
        if n < 10 * 1_048_576 {
            format!("{v:.1}")
        } else {
            format!("{v:.0}")
        }
    };
    match total {
        Some(t) if t > 0 => format!("{} of {} MB", mb(got), mb(t)),
        _ => format!("{} MB", mb(got)),
    }
}

#[cfg(test)]
mod tests;
