//! The updater's rules, against the website's (`store.ts`) and the current app's
//! (`updates.svelte.ts`); the signature check against a package signed as the Release
//! workflow signs one (a throwaway test key; the signed note names the file and its version,
//! as `tauri signer` writes it).

use std::cmp::Ordering::*;

use super::*;

/// a test key's public half and a package signed with it (`test-package.bin`)
const TEST_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgM0EwMDQ3MUQ3Q0U5NTY1MApSV1JRVnVsOEhVY0FPc1d6ZUtzNEJhR0hGUUk1L3JlcUxHOTNkNkwyNnAzZ0JOZUJFOTFEWHk0TQo=";
const TEST_SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIGEgdGVzdCBrZXkKUlVSUVZ1bDhIVWNBT3FPVkRjdE9lb0VXZCt0SU9rYmV6UDA2cEdiMHprN1pLKy9XTlZObW0yY3h5N1RXUldFUVRoV1BNcmdNdXE0aUxnNjk5RmZPSEU2Unk5bmNGM2ZJTVEwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3OTg0MDAwCWZpbGU6S3JheXVtaS1iZXRhXzk5LjAuMF94ODZfNjQuQXBwSW1hZ2UKUCtRVmh4WmcrcVNQVVFXVzkxZTZzUDYvQWR1dnN0VGh2U2FGNjBHSStOYUxlMm92YjFsaFVJVnJKQjhkUWFpdDdXUTU1SXpaTzNJQ3prODEyOXhORGc9PQo=";
const PACKAGE: &[u8] = include_bytes!("test-package.bin");

#[test]
fn versions_are_ordered_as_the_website_orders_them() {
    for (a, b, o) in [
        ("1.0.0", "1.0.0", Equal),
        ("1.0.1", "1.0.0", Greater),
        ("0.10.0", "0.9.9", Greater),
        ("1.0.0-preview.1", "1.0.0", Less),
        ("1.0.0-preview.2", "1.0.0-preview.10", Less),
        ("1.0.0-beta", "1.0.0-alpha", Greater),
        ("1.0.0-alpha.1", "1.0.0-alpha", Greater),
        ("1.0.0-1", "1.0.0-alpha", Less),
        ("0.9.0-beta.2", "0.1.0", Greater),
    ] {
        assert_eq!(compare(a, b), Some(o), "{a} vs {b}");
    }
    for bad in ["1.0", "01.0.0", "1.0.0-", "x", "1.0.0.0", ""] {
        assert_eq!(compare(bad, "1.0.0"), None, "{bad}");
    }
}

/// Another computer's platform than this one's (its package is never this one's).
const OTHER: &str = if PLATFORM.as_bytes()[0] == b'w' {
    "linux-x86_64"
} else {
    "windows-x86_64"
};

fn manifest(version: &str) -> Manifest {
    serde_json::from_value(serde_json::json!({
        "version": version,
        "notes": "  What's new  ",
        "pub_date": "2026-11-30T00:00:00Z",
        "platforms": {
            (PLATFORM): { "signature": "sig", "url": "https://x/a.AppImage" },
            (OTHER): { "signature": "s2", "url": "https://x/a.exe" }
        }
    }))
    .unwrap()
}

/// A subscriber's look (S17-T09): the early channel beside the beta one, and whichever offer
/// is newer.
#[test]
fn the_early_channel_offers_the_newer_of_the_two() {
    assert_eq!(early_url_of(CHANNEL_URL), EARLY_URL);
    let beta = offer_of(&manifest("99.0.0"), "1.0.0", "");
    let early = offer_of(&manifest("99.1.0-beta.1"), "1.0.0", "");
    assert_eq!(
        newer(beta.clone(), early.clone()).unwrap().version,
        "99.1.0-beta.1"
    );
    assert_eq!(
        newer(early.clone(), beta.clone()).unwrap().version,
        "99.1.0-beta.1"
    );
    // an early one older than everyone's: everyone's
    let old = offer_of(&manifest("98.0.0"), "1.0.0", "");
    assert_eq!(newer(beta, old).unwrap().version, "99.0.0");
    assert_eq!(newer(None, early).unwrap().version, "99.1.0-beta.1");
    assert!(newer(None, None).is_none());
}

#[test]
fn only_a_newer_version_not_skipped_is_offered() {
    let o = offer_of(&manifest("0.9.0-beta.2"), "0.9.0-beta.1", "").unwrap();
    assert_eq!(o.version, "0.9.0-beta.2");
    assert_eq!(o.notes, "What's new");
    assert_eq!(
        o.package.unwrap().url,
        "https://x/a.AppImage",
        "this computer's package"
    );
    assert_eq!(
        offer_of(&manifest("0.9.0-beta.1"), "0.9.0-beta.1", ""),
        None,
        "the same"
    );
    assert_eq!(
        offer_of(&manifest("0.8.0"), "0.9.0-beta.1", ""),
        None,
        "older"
    );
    assert_eq!(
        offer_of(&manifest("0.9.0"), "0.9.0-beta.1", "0.9.0"),
        None,
        "skipped"
    );
    assert_eq!(offer_of(&manifest("nonsense"), "0.9.0", ""), None);
    // none for this computer: still offered (as a download)
    let mut m = manifest("1.0.0");
    m.platforms.remove(PLATFORM);
    assert!(offer_of(&m, "0.9.0", "").unwrap().package.is_none());
}

#[test]
fn only_what_the_release_key_signed_installs() {
    assert_eq!(verify(PACKAGE, TEST_SIG, TEST_KEY), Ok(()));
    let mut changed = PACKAGE.to_vec();
    changed[0] ^= 1;
    assert!(
        verify(&changed, TEST_SIG, TEST_KEY).is_err(),
        "a changed byte"
    );
    assert!(
        verify(PACKAGE, TEST_SIG, PUBLIC_KEY).is_err(),
        "another key"
    );
    assert!(verify(PACKAGE, "not base64!", TEST_KEY).is_err());
    // the real key decodes
    assert!(
        verify(PACKAGE, TEST_SIG, PUBLIC_KEY)
            .unwrap_err()
            .contains("release key")
    );
}

#[test]
fn an_appimage_is_replaced_only_by_a_signed_one() {
    let d = std::env::temp_dir().join(format!("pp-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let app = d.join("Krayumi.AppImage");
    std::fs::write(&app, b"the old one").unwrap();
    let mut bad = PACKAGE.to_vec();
    bad.push(0);
    assert!(install(&app, &bad, TEST_SIG, TEST_KEY).is_err());
    assert_eq!(
        std::fs::read(&app).unwrap(),
        b"the old one",
        "left as it was"
    );
    install(&app, PACKAGE, TEST_SIG, TEST_KEY).unwrap();
    assert_eq!(std::fs::read(&app).unwrap(), PACKAGE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&app).unwrap().permissions().mode() & 0o111,
            0o111
        );
    }
    // nothing left beside it
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn progress_reads_as_the_current_apps() {
    assert_eq!(
        progress_text(1_048_576 * 3 / 2, Some(140 * 1_048_576)),
        "1.5 of 140 MB"
    );
    assert_eq!(progress_text(12 * 1_048_576, None), "12 MB");
}

/// A website of one release on this computer (each answer: the manifest, or the package), its
/// address; `package` is what it serves as the download.
fn website(package: Vec<u8>, signature: &str) -> String {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let manifest = serde_json::json!({
        "version": "99.0.0",
        "notes": "Faster brushes",
        "platforms": { (PLATFORM): { "signature": signature, "url": format!("{base}/dl/pkg.AppImage") } }
    })
    .to_string();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let mut r = BufReader::new(c.try_clone().unwrap());
            let mut first = String::new();
            let _ = r.read_line(&mut first);
            // (the rest of the request's head)
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) <= 2 {
                    break;
                }
            }
            let body: &[u8] = if first.contains("/dl/") {
                &package
            } else {
                manifest.as_bytes()
            };
            let mut c = c;
            let _ = write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = c.write_all(body);
        }
    });
    format!("{base}/updates/native-beta/latest.json")
}

fn wait_for(u: &mut Updater, done: impl Fn(&Heard) -> bool) -> Vec<Heard> {
    let t = Instant::now();
    let mut all = Vec::new();
    while t.elapsed() < Duration::from_secs(20) {
        for h in u.heard() {
            let end = done(&h);
            all.push(h);
            if end {
                return all;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no answer: {all:?}");
}

static TARGET: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
fn test_target() -> Option<PathBuf> {
    TARGET.lock().unwrap().clone()
}

/// (Linux: the AppImage is replaced in place. Windows runs the downloaded setup once the
/// app has closed instead, `start_new`, so there's no file to compare here.)
#[cfg(not(windows))]
#[test]
fn the_updater_finds_downloads_checks_and_puts_the_update_in_place() {
    let d = std::env::temp_dir().join(format!("pp-updater-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let app = d.join("Krayumi.AppImage");
    std::fs::write(&app, b"the old one").unwrap();
    *TARGET.lock().unwrap() = Some(app.clone());
    let url = website(PACKAGE.to_vec(), TEST_SIG);
    let mut u = Updater::start_with(url, TEST_KEY.into(), test_target);
    // a look: the new version offered
    u.check("", false);
    assert!(u.waiting());
    let heard = wait_for(&mut u, |h| {
        matches!(h, Heard::Found { .. } | Heard::Failed(_))
    });
    let Some(Heard::Found {
        offer: Some(o),
        asked: false,
    }) = heard.last()
    else {
        panic!("{heard:?}")
    };
    assert_eq!(o.version, "99.0.0");
    assert_eq!(o.notes, "Faster brushes");
    // skipped: not offered, unless asked
    u.check("99.0.0", false);
    let heard = wait_for(&mut u, |h| matches!(h, Heard::Found { .. }));
    assert!(matches!(
        heard.last(),
        Some(Heard::Found { offer: None, .. })
    ));
    u.check("99.0.0", true);
    let heard = wait_for(&mut u, |h| matches!(h, Heard::Found { .. }));
    assert!(matches!(
        heard.last(),
        Some(Heard::Found {
            offer: Some(_),
            asked: true
        })
    ));
    // installed: the AppImage is the new one
    u.install(o.clone());
    let heard = wait_for(&mut u, |h| matches!(h, Heard::Installed | Heard::Failed(_)));
    assert!(matches!(heard.last(), Some(Heard::Installed)), "{heard:?}");
    assert!(!u.waiting());
    assert_eq!(std::fs::read(&app).unwrap(), PACKAGE);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_download_not_signed_by_the_key_is_turned_down() {
    let d = std::env::temp_dir().join(format!("pp-updater-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let app = d.join("Krayumi.AppImage");
    std::fs::write(&app, b"the old one").unwrap();
    // (a website serving something else under the package's signature)
    let url = website(b"something else".to_vec(), TEST_SIG);
    static BAD: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    *BAD.lock().unwrap() = Some(app.clone());
    fn bad_target() -> Option<PathBuf> {
        BAD.lock().unwrap().clone()
    }
    let mut u = Updater::start_with(url, TEST_KEY.into(), bad_target);
    u.check("", false);
    let heard = wait_for(&mut u, |h| matches!(h, Heard::Found { .. }));
    let Some(Heard::Found { offer: Some(o), .. }) = heard.last() else {
        panic!("{heard:?}")
    };
    u.install(o.clone());
    let heard = wait_for(&mut u, |h| matches!(h, Heard::Installed | Heard::Failed(_)));
    let Some(Heard::Failed(m)) = heard.last() else {
        panic!("{heard:?}")
    };
    assert!(m.contains("release key"), "{m}");
    assert_eq!(
        std::fs::read(&app).unwrap(),
        b"the old one",
        "left as it was"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// Windows: the new setup is kept only when the release key signed it, and the command
/// Restart leaves behind waits for this app to close, runs it quietly, then starts the app.
#[test]
fn a_windows_setup_is_kept_only_when_signed_and_run_quietly_after() {
    assert!(keep_setup(b"not the package", TEST_SIG, PUBLIC_KEY).is_err());
    let cmd = setup_command(
        std::path::Path::new(r"C:\Temp\krayumi-update\Krayumi-beta-setup.exe"),
        std::path::Path::new(r"C:\Users\Ana\AppData\Local\Programs\Krayumi beta\krayumi-beta.exe"),
    );
    assert!(cmd.starts_with("ping -n 3 127.0.0.1 >nul & "), "{cmd}");
    assert!(
        cmd.contains(r#""C:\Temp\krayumi-update\Krayumi-beta-setup.exe" /S"#),
        "{cmd}"
    );
    assert!(
        cmd.ends_with(
            r#"start "" "C:\Users\Ana\AppData\Local\Programs\Krayumi beta\krayumi-beta.exe""#
        ),
        "{cmd}"
    );
}

/// The channel is the native-beta-channel release on GitHub; downloads by hand go to the
/// releases page.
#[test]
fn updates_come_from_github_releases() {
    assert!(CHANNEL_URL.starts_with(
        "https://github.com/InfernalSugar/krayumi/releases/download/native-beta-channel/"
    ));
    assert!(CHANNEL_URL.ends_with("/latest.json"));
    assert_eq!(
        DOWNLOAD_PAGE,
        "https://github.com/InfernalSugar/krayumi/releases"
    );
}

/// (beta.9's AppImage signature, as its release has it)
const BETA_9_SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTek9GZDhLY3lvYnAvZm1iUFQ5TWZPOG90eWVqVG1qN2Y1dXQ0ZXZZSTg1a2c1NWV2dVRWems1NnpTQXVIbWpjdUlyL3czaE0vMHZ2THQxKzM1cTBQVk9GNzVMdGtsWndZPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3OTQ1NjU1CWZpbGU6S3JheXVtaS1iZXRhXzAuMS4xLWJldGEuOV94ODZfNjQuQXBwSW1hZ2UKME81dUlHMkNrWHhQd3JsK0lTQTg1UThEU0pJMUs4a3VFRkwvZUppSnhTdEE0R0lOWE40MWJlNThLdjIxRDRFckZvRzM3M1VwQlRmcnB0bUtZRWpyQWc9PQo=";

#[test]
fn a_signature_only_counts_for_the_version_its_file_was() {
    assert_eq!(signed_for(BETA_9_SIG, "0.1.1-beta.9"), Ok(()));
    // an old build offered as a newer version (or any other) isn't taken
    assert!(signed_for(BETA_9_SIG, "0.1.1-beta.10").is_err());
    assert!(signed_for(BETA_9_SIG, "0.1.1-beta").is_err());
    assert!(signed_for(BETA_9_SIG, "").is_err());
    assert!(signed_for("not a signature", "0.1.1-beta.9").is_err());
    assert_eq!(signed_for(TEST_SIG, "99.0.0"), Ok(()));
}
