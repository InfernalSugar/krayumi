//! The Hub's packs got from the community (palettes, templates, gamut masks, paper textures,
//! screentones, poses), downloaded from krayumi.com into [`crate::paths::hub_packs_dir`].
//!
//! The same way as Krayumi's own content packs ([`crate::subscription_packs`]): the website
//! lists the packs this account got (Get, in the hub), each listing signed by its pack key under
//! its own header ([`HEADER`]: a Krayumi pack's signature can't pass as one, nor the other way),
//! every file checked against it, and a pack must read (tier `community`) before it's kept. A
//! pack no longer listed (taken back, or removed by its maker or by Krayumi) is deleted here.

use std::path::Path;

use crate::community::SyncError;
use crate::subscription_brushes::{self as sb, Listed, PackSource, Synced};

/// What each Hub pack's listing is signed after (the website's `hubListing`).
pub const HEADER: &str = "krayumi-community-content-v1";
/// As the website's limits for the Hub.
pub const MAX_FILE_BYTES: u64 = 4_000_000;
pub const MAX_PACK_BYTES: u64 = 30_000_000;

/// A downloaded pack is usable: it reads, it's a community pack, of the kind listed.
pub fn check(dir: &Path, l: &Listed) -> Result<(), String> {
    let tmp = dir.with_file_name(format!(".{}.check", l.id));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let named = tmp.join(&l.id);
    std::fs::rename(dir, &named).map_err(|e| e.to_string())?;
    let read = packs::read_pack(&named, packs::Source::User);
    let _ = std::fs::rename(&named, dir);
    let _ = std::fs::remove_dir_all(&tmp);
    let p = read?;
    // (the website names a Hub pack itself, and writes that id into its pack.json)
    if p.id != l.id {
        return Err("its pack.json is for another pack".into());
    }
    if p.tier != packs::Tier::Community {
        return Err("it isn't a community pack".into());
    }
    if !l.kind.is_empty() && p.kind.id() != l.kind {
        return Err(format!("it isn't the kind listed ({})", l.kind));
    }
    Ok(())
}

pub fn sync_with(
    site: &str,
    token: &str,
    keys: &[(String, [u8; 32])],
    root: &Path,
) -> Result<Synced, SyncError> {
    sb::sync_from(
        &PackSource {
            list: "/api/app/hub/library",
            file: "/api/app/hub/file",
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

/// Brings them, and reads the packs again so they show where they belong.
pub fn sync(site: &str, token: &str) -> Result<Synced, SyncError> {
    let r = sync_with(
        site,
        token,
        &crate::community::keys(),
        &crate::paths::hub_packs_dir(),
    );
    crate::packs::reload();
    r
}
