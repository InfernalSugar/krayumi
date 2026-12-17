//! The subscription in the app (S17-T01): whether the linked krayumi.com account is subscribed.
//!
//! **Nothing in the app is locked by it.** Every tool works, every file opens and saves, with or
//! without an account. This only lets the app know, so subscriber content and services (later
//! S17 tasks) can show up.
//!
//! - **Asking** ([`check`]): `GET /api/app/subscription` with the linked app's token
//!   ([`crate::community::Account`]). The website answers with the plan, when the paid period
//!   ends, whether it's cancelling, and for a subscriber a signed **pass**.
//! - **The pass** (`<payload>.<signature>`, both base64url): JSON (`v`, `sub`, `plan`, `until`,
//!   `cancelling`, `iat`, `exp`, times in ms) signed by the website's subscription key (Ed25519)
//!   over `krayumi-sub-v1.<payload>` (the website's `lib/server/subscription.ts`). The app
//!   checks it with one of [`SUB_KEYS`] and trusts it **offline until `exp`** (at most 14 days,
//!   never past the period's end plus 3 days). It's kept in `subscription.json` in the config
//!   folder, readable by the person only.
//! - **Fail closed:** no key, a bad signature or an expired pass means "not shown as a
//!   subscriber", nothing else. `KRAYUMI_SUB_KEY` (a raw base64 Ed25519 public key) adds a key
//!   (the e2e site's own, a local website).

use std::path::PathBuf;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::community::SyncError;

/// The website's subscription-pass public keys (raw Ed25519, base64). The private key lives only
/// on the website (`SUBSCRIPTION_SIGNING_KEY_FILE`). Empty until the owner makes it: until then
/// no pass checks, so no one shows as a subscriber (fail closed).
pub const SUB_KEYS: &[&str] = &[];
/// What every pass is signed after.
pub const PASS_HEADER: &str = "krayumi-sub-v1";
/// A gift with no end, in a pass: 9999-12-31 (the website's `NO_END`).
pub const NO_END: u64 = 253_402_300_799_000;
/// How often a linked app asks again while it runs.
pub const CHECK_EVERY_MS: u64 = 12 * 3600 * 1000;

fn keys() -> Vec<[u8; 32]> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut out: Vec<String> = SUB_KEYS.iter().map(|k| k.to_string()).collect();
    if let Ok(k) = std::env::var("KRAYUMI_SUB_KEY") {
        out.push(k.trim().into());
    }
    out.into_iter()
        .filter_map(|k| b64.decode(k).ok()?.try_into().ok())
        .collect()
}

/// What a pass says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pass {
    pub v: u32,
    /// the account
    pub sub: String,
    /// `monthly`, `yearly` (or `other`)
    pub plan: String,
    /// when the paid period ends (ms since 1970)
    pub until: u64,
    /// cancelled: ends at `until`, won't renew
    pub cancelling: bool,
    pub iat: u64,
    /// trusted until (ms)
    pub exp: u64,
}

/// Checks a pass's signature with one of `keys`, and that it hasn't run out at `now_ms`.
pub fn verify_pass(pass: &str, keys: &[[u8; 32]], now_ms: u64) -> Result<Pass, String> {
    let (payload, sig) = pass.split_once('.').ok_or("not a pass")?;
    let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let sig: [u8; 64] = url
        .decode(sig)
        .ok()
        .and_then(|s| s.try_into().ok())
        .ok_or("its signature is damaged")?;
    let sig = ed25519_dalek::Signature::from_bytes(&sig);
    let signed = format!("{PASS_HEADER}.{payload}");
    let good = keys.iter().any(|raw| {
        ed25519_dalek::VerifyingKey::from_bytes(raw)
            .is_ok_and(|k| k.verify_strict(signed.as_bytes(), &sig).is_ok())
    });
    if !good {
        return Err("it isn't signed by krayumi.com".into());
    }
    let body: Pass = serde_json::from_slice(&url.decode(payload).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if body.v != 1 {
        return Err("a pass this app doesn't understand".into());
    }
    if body.exp <= now_ms {
        return Err("it ran out".into());
    }
    Ok(body)
}

// ── what's kept ───────────────────────────────────────────────────────────────────────

/// `subscription.json`: the last pass, and when the website was last asked.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub pass: Option<String>,
    /// ms since 1970
    pub checked_at: u64,
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kept")
            .field("pass", &self.pass.as_ref().map(|_| "(set)"))
            .field("checked_at", &self.checked_at)
            .finish()
    }
}

fn kept_file() -> PathBuf {
    crate::paths::config_dir().join("subscription.json")
}

pub fn load() -> Kept {
    std::fs::read(kept_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(k: &Kept) -> Result<(), String> {
    crate::community::write_private(
        &kept_file(),
        &serde_json::to_vec_pretty(k).map_err(|e| e.to_string())?,
    )
}

/// Forgets the pass (the app was unlinked).
pub fn forget() {
    let _ = std::fs::remove_file(kept_file());
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The subscription as the app knows it now: a kept pass that still checks out, else none.
pub fn current() -> Option<Pass> {
    current_with(&load(), &keys(), now_ms())
}

pub fn current_with(k: &Kept, keys: &[[u8; 32]], now_ms: u64) -> Option<Pass> {
    verify_pass(k.pass.as_deref()?, keys, now_ms).ok()
}

// ── asking the website ────────────────────────────────────────────────────────────────

/// The website's answer.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Answer {
    pub subscribed: bool,
    pub plan: Option<String>,
    pub until: Option<u64>,
    pub cancelling: bool,
    pub past_due: bool,
    pub pass: Option<String>,
}

/// What asking found.
#[derive(Debug, Clone, PartialEq)]
pub enum Checked {
    /// the website isn't offering the subscription (yet)
    NotOffered,
    /// what the website said, and the pass if it checked out
    Answer(Answer, Option<Pass>),
}

/// Asks the website, keeps the pass (or forgets it when there's none), and says what it found.
pub fn check(site: &str, token: &str) -> Result<Checked, SyncError> {
    check_with(site, token, &keys(), now_ms(), &mut |k| save(k))
}

pub fn check_with(
    site: &str,
    token: &str,
    keys: &[[u8; 32]],
    now_ms: u64,
    keep: &mut dyn FnMut(&Kept) -> Result<(), String>,
) -> Result<Checked, SyncError> {
    let mut r = crate::community::agent(20)
        .get(&format!("{site}/api/app/subscription"))
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| SyncError::Other(format!("couldn't reach krayumi.com: {e}")))?;
    match r.status().as_u16() {
        200 => {}
        401 => return Err(SyncError::Unlinked),
        404 => return Ok(Checked::NotOffered),
        s => return Err(SyncError::Other(format!("krayumi.com said no ({s})"))),
    }
    let a: Answer = r
        .body_mut()
        .with_config()
        .limit(64 << 10)
        .read_json()
        .map_err(|e| SyncError::Other(e.to_string()))?;
    let pass = a
        .pass
        .as_deref()
        .and_then(|p| verify_pass(p, keys, now_ms).ok());
    keep(&Kept {
        pass: pass.as_ref().and(a.pass.clone()),
        checked_at: now_ms,
    })
    .map_err(SyncError::Other)?;
    Ok(Checked::Answer(a, pass))
}

/// The pass in a sentence, for Settings › Account (a gift from Krayumi says so).
pub fn describe(p: &Pass) -> String {
    let day = day_of(p.until);
    // a subscription the owner gave (S17-T01): nothing to pay or manage
    if p.plan == "gift" {
        return if p.until >= NO_END {
            "You have a subscription from Krayumi, with no end date. Thank you for being here!"
                .into()
        } else {
            format!("You have a subscription from Krayumi until {day}. Thank you for being here!")
        };
    }
    let plan = match p.plan.as_str() {
        "monthly" => " (monthly)",
        "yearly" => " (yearly)",
        _ => "",
    };
    if p.cancelling {
        format!("You’re a subscriber until {day}. It won’t renew.")
    } else {
        format!("You’re a subscriber{plan}. Thank you! It renews on {day}.")
    }
}

/// A date as `17 Dec 2026` (UTC), from ms since 1970.
pub fn day_of(ms: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    // civil-from-days (Howard Hinnant)
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer as _, SigningKey};

    const DAY: u64 = 86_400_000;
    const NOW: u64 = 1_797_508_800_000; // 2026-12-17 12:00 UTC

    fn key() -> (SigningKey, Vec<[u8; 32]>) {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        (sk, vec![pk])
    }

    fn pass(sk: &SigningKey, body: &Pass) -> String {
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let payload = url.encode(serde_json::to_vec(body).unwrap());
        let sig = sk.sign(format!("{PASS_HEADER}.{payload}").as_bytes());
        format!("{payload}.{}", url.encode(sig.to_bytes()))
    }

    fn body(exp: u64) -> Pass {
        Pass {
            v: 1,
            sub: "u_1".into(),
            plan: "monthly".into(),
            until: NOW + 20 * DAY,
            cancelling: false,
            iat: NOW,
            exp,
        }
    }

    #[test]
    fn a_signed_pass_checks_until_it_runs_out() {
        let (sk, keys) = key();
        let p = pass(&sk, &body(NOW + 14 * DAY));
        assert_eq!(verify_pass(&p, &keys, NOW).unwrap(), body(NOW + 14 * DAY));
        assert_eq!(
            verify_pass(&p, &keys, NOW + 14 * DAY).unwrap_err(),
            "it ran out"
        );
    }

    #[test]
    fn a_pass_from_another_key_or_changed_is_refused() {
        let (_, keys) = key();
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let p = pass(&other, &body(NOW + DAY));
        assert!(verify_pass(&p, &keys, NOW).is_err());
        // a changed payload (a later `exp`) with the old signature
        let (sk, keys) = key();
        let good = pass(&sk, &body(NOW + DAY));
        let sig = good.split_once('.').unwrap().1;
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let forged = format!(
            "{}.{sig}",
            url.encode(serde_json::to_vec(&body(NOW + 365 * DAY)).unwrap())
        );
        assert!(verify_pass(&forged, &keys, NOW).is_err());
        assert!(verify_pass("nonsense", &keys, NOW).is_err());
        // no keys at all (before the owner makes one): nothing checks
        assert!(verify_pass(&good, &[], NOW).is_err());
    }

    #[test]
    fn the_kept_pass_is_the_current_subscription() {
        let (sk, keys) = key();
        let k = Kept {
            pass: Some(pass(&sk, &body(NOW + DAY))),
            checked_at: NOW,
        };
        assert!(current_with(&k, &keys, NOW).is_some());
        assert!(current_with(&k, &keys, NOW + 2 * DAY).is_none());
        assert!(current_with(&Kept::default(), &keys, NOW).is_none());
        // (the pass never shows in logs)
        assert!(!format!("{k:?}").contains(k.pass.as_deref().unwrap()));
    }

    #[test]
    fn days_read_plainly() {
        assert_eq!(day_of(NOW), "17 Dec 2026");
        assert_eq!(day_of(0), "1 Jan 1970");
        assert_eq!(day_of(951_782_400_000), "29 Feb 2000");
        let mut b = body(NOW + DAY);
        assert_eq!(
            describe(&b),
            "You’re a subscriber (monthly). Thank you! It renews on 6 Jan 2027."
        );
        b.cancelling = true;
        assert_eq!(
            describe(&b),
            "You’re a subscriber until 6 Jan 2027. It won’t renew."
        );
        b.plan = "gift".into();
        assert_eq!(
            describe(&b),
            "You have a subscription from Krayumi until 6 Jan 2027. Thank you for being here!"
        );
        b.until = NO_END;
        assert_eq!(
            describe(&b),
            "You have a subscription from Krayumi, with no end date. Thank you for being here!"
        );
        assert_eq!(day_of(NO_END), "31 Dec 9999");
    }

    /// A stand-in website (one request), answering `/api/app/subscription`.
    fn site(status: u16, body: String) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            if let Ok((mut s, _)) = l.accept() {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, body) = if req.contains("authorization: Bearer good-token")
                    || req.contains("Authorization: Bearer good-token")
                {
                    (status, body)
                } else {
                    (401, "{}".into())
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn checking_keeps_a_good_pass_and_forgets_a_missing_one() {
        let (sk, keys) = key();
        let p = pass(&sk, &body(NOW + 14 * DAY));
        let answer = format!(
            r#"{{"subscribed":true,"plan":"monthly","until":{},"cancelling":false,"pastDue":false,"pass":"{p}"}}"#,
            NOW + 20 * DAY
        );
        let mut kept = Kept::default();
        let got = check_with(&site(200, answer), "good-token", &keys, NOW, &mut |k| {
            kept = k.clone();
            Ok(())
        })
        .unwrap();
        let Checked::Answer(a, Some(pass_body)) = got else {
            panic!("{got:?}")
        };
        assert!(a.subscribed);
        assert_eq!(pass_body.plan, "monthly");
        assert_eq!(kept.pass.as_deref(), Some(p.as_str()));

        // not subscribed (any more): the kept pass goes
        let none = r#"{"subscribed":false,"plan":null,"until":null,"cancelling":false,"pastDue":false,"pass":null}"#;
        check_with(
            &site(200, none.into()),
            "good-token",
            &keys,
            NOW,
            &mut |k| {
                kept = k.clone();
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(kept.pass, None);
    }

    #[test]
    fn an_unknown_token_is_unlinked_and_no_offer_is_said_so() {
        let (_, keys) = key();
        let mut keep = |_: &Kept| Ok(());
        assert_eq!(
            check_with(
                &site(200, "{}".into()),
                "stale-token",
                &keys,
                NOW,
                &mut keep
            ),
            Err(SyncError::Unlinked)
        );
        assert_eq!(
            check_with(&site(404, "{}".into()), "good-token", &keys, NOW, &mut keep),
            Ok(Checked::NotOffered)
        );
    }
}
