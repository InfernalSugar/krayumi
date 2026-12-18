//! Signed plugins (#404): a `.krayumi-plugin` may carry its author's signature, an
//! Ed25519 one over every file in it. The app checks it when it reads the plugin: a file
//! changed after it was signed is refused, and an update must come signed with the same
//! key as the one installed (the app keeps the first key it saw for each plugin's id), so
//! nobody else can pass off a plugin as an update of yours.
//!
//! - **`signature.json`** in the zip: `{"key": <public key>, "sig": <signature>}`, both
//!   base64. The signature is over [`digest`]: every other file's name, size and SHA-256,
//!   by name.
//! - A plugin without it still installs: the app says it isn't signed.
//! - [`sign`] signs a plugin file; `krayumi-sign-plugin` (this crate's program) makes a
//!   key and signs with it.

use std::io::Read;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The signature's file in the zip.
pub const SIGNATURE: &str = "signature.json";

/// What's signed starts with this (so a plugin's signature means nothing anywhere else).
const DOMAIN: &[u8] = b"krayumi-plugin-signature-v1\0";

/// The most files a plugin holds.
const MAX_FILES: usize = 64;

type R<T> = Result<T, String>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SignatureFile {
    key: String,
    sig: String,
}

/// Every file of the zip but the signature: its name and bytes, by name.
fn files(bytes: &[u8]) -> R<Vec<(String, Vec<u8>)>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| "not a Krayumi plugin (not a zip)".to_string())?;
    if zip.len() > MAX_FILES {
        return Err(format!("too many files in it (over {MAX_FILES})"));
    }
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f
            .name()
            .map_err(|_| "a file name in it can't be read".to_string())?
            .to_string();
        if f.is_dir() || name == SIGNATURE {
            continue;
        }
        let mut b = Vec::new();
        (&mut f)
            .take(crate::MAX_FILE as u64 + 1)
            .read_to_end(&mut b)
            .map_err(|_| format!("{name} can't be read"))?;
        if b.len() > crate::MAX_FILE {
            return Err("too big for a plugin (over 1 MB)".into());
        }
        out.push((name, b));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err("two files in it have the same name".into());
    }
    Ok(out)
}

/// What's signed: the domain, then each file's name, size and SHA-256, by name.
pub fn digest(bytes: &[u8]) -> R<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(DOMAIN);
    for (name, b) in files(bytes)? {
        h.update((name.len() as u64).to_le_bytes());
        h.update(name.as_bytes());
        h.update((b.len() as u64).to_le_bytes());
        h.update(Sha256::digest(&b));
    }
    Ok(h.finalize().into())
}

/// The signature file's text, if the plugin has one.
fn signature_text(bytes: &[u8]) -> R<Option<String>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| "not a Krayumi plugin (not a zip)".to_string())?;
    let Ok(f) = zip.by_name(SIGNATURE) else {
        return Ok(None);
    };
    let mut s = String::new();
    f.take(4096)
        .read_to_string(&mut s)
        .map_err(|_| "its signature can't be read".to_string())?;
    Ok(Some(s))
}

/// Who signed a plugin file: its key (base64), checked against every file in it. None:
/// not signed. An error: signed, but changed since (or a broken signature): never use it.
pub fn signer(bytes: &[u8]) -> R<Option<String>> {
    let Some(text) = signature_text(bytes)? else {
        return Ok(None);
    };
    let bad =
        || "its signature doesn't match its files: it was changed after it was signed".to_string();
    let sf: SignatureFile = serde_json::from_str(&text).map_err(|_| bad())?;
    let key: [u8; 32] = B64
        .decode(sf.key.trim())
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or_else(bad)?;
    let sig: [u8; 64] = B64
        .decode(sf.sig.trim())
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or_else(bad)?;
    let vk = VerifyingKey::from_bytes(&key).map_err(|_| bad())?;
    vk.verify_strict(&digest(bytes)?, &Signature::from_bytes(&sig))
        .map_err(|_| bad())?;
    Ok(Some(B64.encode(key)))
}

/// A plugin file signed with `key`: every file kept as it is, its signature added (one it
/// had is replaced).
pub fn sign(bytes: &[u8], key: &SigningKey) -> R<Vec<u8>> {
    use std::io::Write;
    let d = digest(bytes)?;
    let sf = SignatureFile {
        key: B64.encode(key.verifying_key().to_bytes()),
        sig: B64.encode(key.sign(&d).to_bytes()),
    };
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut out);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, b) in files(bytes)? {
            z.start_file(name.as_str(), opts)
                .map_err(|e| e.to_string())?;
            z.write_all(&b).map_err(|e| e.to_string())?;
        }
        z.start_file(SIGNATURE, opts).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(&sf).map_err(|e| e.to_string())?;
        z.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok(out.into_inner())
}

/// A key as it's kept in a key file: its 32 secret bytes, base64.
pub fn key_from_text(text: &str) -> R<SigningKey> {
    let b: [u8; 32] = B64
        .decode(text.trim())
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or_else(|| "not a Krayumi plugin key".to_string())?;
    Ok(SigningKey::from_bytes(&b))
}

/// A key's text for its key file.
pub fn key_to_text(key: &SigningKey) -> String {
    B64.encode(key.to_bytes())
}

/// A public key, short, as the app shows it ("K3fA 9xQ2 …": its first 16 characters in
/// fours).
pub fn short(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect::<Vec<_>>()
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Vec<u8> {
        crate::sample().write().unwrap()
    }

    #[test]
    fn a_signed_plugin_names_its_key_and_an_unsigned_one_none() {
        let k = SigningKey::from_bytes(&[3u8; 32]);
        assert_eq!(signer(&file()).unwrap(), None);
        let signed = sign(&file(), &k).unwrap();
        assert_eq!(
            signer(&signed).unwrap(),
            Some(B64.encode(k.verifying_key().to_bytes()))
        );
        // it reads as the same plugin, with its signer
        let p = crate::Plugin::read(&signed).unwrap();
        assert_eq!(p.manifest, crate::sample().manifest);
        assert_eq!(p.signer, signer(&signed).unwrap());
        // signed again by another key: that one's
        let k2 = SigningKey::from_bytes(&[4u8; 32]);
        let re = sign(&signed, &k2).unwrap();
        assert_eq!(
            signer(&re).unwrap(),
            Some(B64.encode(k2.verifying_key().to_bytes()))
        );
    }

    #[test]
    fn a_file_changed_after_signing_is_refused() {
        use std::io::Write;
        let k = SigningKey::from_bytes(&[3u8; 32]);
        let signed = sign(&file(), &k).unwrap();
        // the code changed, the signature kept
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&signed[..])).unwrap();
        let mut sig = String::new();
        zip.by_name(SIGNATURE)
            .unwrap()
            .read_to_string(&mut sig)
            .unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut out);
            let o = zip::write::SimpleFileOptions::default();
            for (name, b) in files(&signed).unwrap() {
                z.start_file(name.as_str(), o).unwrap();
                if name == "filter.wgsl" {
                    z.write_all(&b).unwrap();
                    z.write_all(b"\n// changed").unwrap();
                } else {
                    z.write_all(&b).unwrap();
                }
            }
            z.start_file(SIGNATURE, o).unwrap();
            z.write_all(sig.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let tampered = out.into_inner();
        assert!(signer(&tampered).is_err());
        assert!(crate::Plugin::read(&tampered).is_err());
        // a broken signature file too
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut out);
            let o = zip::write::SimpleFileOptions::default();
            for (name, b) in files(&signed).unwrap() {
                z.start_file(name.as_str(), o).unwrap();
                z.write_all(&b).unwrap();
            }
            z.start_file(SIGNATURE, o).unwrap();
            z.write_all(b"{\"key\":\"nope\",\"sig\":\"nope\"}").unwrap();
            z.finish().unwrap();
        }
        assert!(crate::Plugin::read(&out.into_inner()).is_err());
    }

    #[test]
    fn keys_round_trip_and_show_short() {
        let k = SigningKey::from_bytes(&[5u8; 32]);
        assert_eq!(
            key_from_text(&key_to_text(&k)).unwrap().to_bytes(),
            k.to_bytes()
        );
        assert!(key_from_text("nope").is_err());
        assert_eq!(short("ab+cd/efGHijklmnopqrstu="), "abcd efGH ijkl mnop");
    }
}
