//! Settings sync (S17-T18): a subscriber's settings, My brushes (with their pictures),
//! palettes, workspaces, keyboard shortcuts, quick ring and gestures, the same on every
//! computer they link, through krayumi.com (`/api/app/sync`).
//!
//! - **Items:** everything is cut into items, a key each ([`items_of`]): a setting
//!   (`s.zoomSpeed`), one entry of a list or map setting (`s.keys/<name>`: a shortcut, a
//!   palette, a workspace…, so a change to one palette on the desk and another on the laptop
//!   both stay), a brush (`brush/<id>`), a brush picture (`picture/<id>`).
//! - **Per computer:** screens, tablets and pens, folders, the update channel stay here
//!   ([`LOCAL_ONLY`]).
//! - **Newest change wins, per item** ([`plan`]): a change made here since the last sync goes
//!   up; one made on another computer comes down. When both changed the same item, the newer
//!   change wins and the other is kept as a **conflict** ([`Conflict`]), shown in Settings ›
//!   Account with *Use this one instead*: nothing is overwritten silently.
//! - What was last in step (each item's hash, the site's time of the last sync, the
//!   conflicts) is kept in `sync.json` in the config folder.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::settings::Settings;

/// Settings that belong to this computer (by their name in `settings.json`).
pub const LOCAL_ONLY: &[&str] = &[
    "deviceMaps",
    "deviceCard",
    "penPressure",
    "pressureFirmness",
    "pressurePoints",
    "penButtons",
    "uiScale",
    "projectFolder",
    "framesFolder",
    "frameMemoryMb",
    "floatingPanels",
    "checkUpdates",
    "skipVersion",
    "lastVersion",
    "setupPending",
    "tourOffered",
    "reopenLast",
    "shareRelay",
    "galleryOrder",
    "syncSettings",
    "cloudBackup",
];

/// The longest a list entry's name may be in a key before it's named by its hash instead.
const NAME_IN_KEY: usize = 90;

pub fn hash(json: &str) -> String {
    crate::community::hex(&Sha256::digest(json.as_bytes()))
}

/// A list entry's name: an object's `name` (or `id`), or a pair's first part.
fn entry_name(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) => o
            .get("name")
            .or_else(|| o.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string),
        Value::Array(a) => a.first().and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
}

/// A name as it goes in a key (letters and digits, `-` and `_`).
fn key_part(name: &str) -> String {
    let b = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(name.as_bytes());
    if b.len() <= NAME_IN_KEY {
        b
    } else {
        format!("h{}", &hash(name)[..40])
    }
}

/// How a setting is cut: whole, by its map's keys, or by its list entries' names (only when
/// every entry has a name of its own).
fn split(v: &Value) -> Option<Vec<(String, Value)>> {
    match v {
        Value::Object(o) if !o.is_empty() => {
            Some(o.iter().map(|(k, x)| (k.clone(), x.clone())).collect())
        }
        Value::Array(a) if !a.is_empty() => {
            let names: Vec<String> = a.iter().map(entry_name).collect::<Option<_>>()?;
            let unique: BTreeSet<&String> = names.iter().collect();
            (unique.len() == names.len())
                .then(|| names.into_iter().zip(a.iter().cloned()).collect())
        }
        _ => None,
    }
}

/// The fields cut into items (the rest go whole). A list or map of named things.
pub const SPLIT: &[&str] = &[
    "keys",
    "appPalettes",
    "workspaces",
    "gamutMasks",
    "textStyles",
    "gradientPresets",
    "myCompositions",
    "actions",
    "brushSets",
    "brushSizes",
    "brushTapers",
    "brushGlazes",
    "brushSteady",
    "steadyPresets",
    "toolBrushes",
    "toolSizes",
    "gestureOn",
    "gestureDo",
];

/// Settings as items: key → its JSON.
pub fn settings_items(s: &Settings) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(Value::Object(map)) = serde_json::to_value(s) else {
        return out;
    };
    for (field, v) in map {
        if LOCAL_ONLY.contains(&field.as_str()) {
            continue;
        }
        match SPLIT.contains(&field.as_str()).then(|| split(&v)).flatten() {
            Some(parts) => {
                for (name, x) in parts {
                    out.insert(format!("s.{field}/{}", key_part(&name)), entry(&name, &x));
                }
            }
            None => {
                out.insert(format!("s.{field}"), v.to_string());
            }
        }
    }
    out
}

/// A split entry's JSON: its name with it (a map's key isn't in its value).
fn entry(name: &str, v: &Value) -> String {
    serde_json::json!({ "k": name, "v": v }).to_string()
}

/// My brushes and their pictures as items.
pub fn brush_items() -> BTreeMap<String, String> {
    crate::shell::engine::brushes::mine::sync_items()
        .into_iter()
        .map(|(k, v)| (k, v.to_string()))
        .collect()
}

/// Everything synced, as items.
pub fn items_of(s: &Settings) -> BTreeMap<String, String> {
    let mut out = settings_items(s);
    out.extend(brush_items());
    out
}

/// Settings with items put in (`None`: deleted). Lists keep this computer's order, new
/// entries at the end; settings left out of [`LOCAL_ONLY`] only.
pub fn apply_settings(s: &Settings, items: &[(String, Option<String>)]) -> Settings {
    let Ok(Value::Object(mut map)) = serde_json::to_value(s) else {
        return s.clone();
    };
    for (key, value) in items {
        let Some(rest) = key.strip_prefix("s.") else {
            continue;
        };
        let new: Option<Value> = value.as_deref().and_then(|v| serde_json::from_str(v).ok());
        match rest.split_once('/') {
            None => {
                if LOCAL_ONLY.contains(&rest) {
                    continue;
                }
                match new {
                    Some(v) => {
                        map.insert(rest.to_string(), v);
                    }
                    // (deleted: the default)
                    None => {
                        if let Ok(Value::Object(d)) = serde_json::to_value(Settings::default())
                            && let Some(v) = d.get(rest)
                        {
                            map.insert(rest.to_string(), v.clone());
                        }
                    }
                }
            }
            Some((field, part)) => {
                let slot = map
                    .entry(field.to_string())
                    .or_insert_with(|| Value::Array(Vec::new()));
                let (name, v) = match &new {
                    Some(e) => (e["k"].as_str().map(str::to_string), Some(e["v"].clone())),
                    None => (None, None),
                };
                put_entry(slot, part, name.as_deref(), v);
            }
        }
    }
    Settings::parse(&Value::Object(map).to_string())
}

/// One entry of a list or map setting put in (or taken out), found by its key part.
fn put_entry(slot: &mut Value, part: &str, name: Option<&str>, v: Option<Value>) {
    match slot {
        Value::Object(o) => {
            let found = o.keys().find(|k| key_part(k) == part).cloned();
            match (v, name) {
                (Some(v), Some(n)) => {
                    if let Some(old) = found.filter(|f| f != n) {
                        o.remove(&old);
                    }
                    o.insert(n.to_string(), v);
                }
                _ => {
                    if let Some(k) = found {
                        o.remove(&k);
                    }
                }
            }
        }
        Value::Array(a) => {
            let at = a
                .iter()
                .position(|x| entry_name(x).is_some_and(|n| key_part(&n) == part));
            match (v, at) {
                (Some(v), Some(i)) => a[i] = v,
                (Some(v), None) => a.push(v),
                (None, Some(i)) => {
                    a.remove(i);
                }
                (None, None) => {}
            }
        }
        _ => {
            // (a field that was whole here: start it as a list)
            if let Some(v) = v {
                *slot = Value::Array(vec![v]);
            }
        }
    }
}

// ── what was last in step ─────────────────────────────────────────────────────────────

/// A change both computers made to one item: the one that lost, kept to bring back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub key: String,
    /// what it is, in words ("Shortcut: Undo")
    pub what: String,
    /// the change that lost (JSON; None: it deleted the item)
    pub value: Option<String>,
    /// where it was made ("this computer", or the other's name)
    pub from: String,
    /// where the one kept was made
    pub kept_from: String,
    /// when it was found (ms)
    pub at: u64,
}

/// `sync.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// the site's time of the last sync
    pub since: u64,
    /// each item's hash when last in step
    pub seen: BTreeMap<String, String>,
    /// when a change to an item was first noticed here (ms)
    pub touched: BTreeMap<String, u64>,
    /// the items' hashes when last looked at (to notice changes between syncs)
    pub looked: BTreeMap<String, String>,
    pub conflicts: Vec<Conflict>,
}

fn kept_file() -> std::path::PathBuf {
    crate::paths::config_dir().join("sync.json")
}

pub fn load() -> Kept {
    std::fs::read(kept_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(k: &Kept) {
    if let Ok(b) = serde_json::to_vec(k) {
        let _ = crate::paths::write_atomic(&kept_file(), &b);
    }
}

/// Forgets what was in step (the app was unlinked): a later link starts afresh.
pub fn forget() {
    let _ = std::fs::remove_file(kept_file());
}

/// Notes when each item changed here (looked at now and then, so the newest change wins by
/// when it was made, not when it was synced).
pub fn look(k: &mut Kept, items: &BTreeMap<String, String>, now: u64) {
    let hashes: BTreeMap<String, String> = items
        .iter()
        .map(|(key, v)| (key.clone(), hash(v)))
        .collect();
    for key in hashes.keys().chain(k.looked.keys()) {
        if hashes.get(key) != k.looked.get(key) {
            k.touched.insert(key.clone(), now);
        }
    }
    k.looked = hashes;
}

/// This computer's name, as other computers' conflicts show it.
pub fn device_name() -> String {
    let n = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .unwrap_or_default();
    let n = n.trim();
    if n.is_empty() {
        "A computer".into()
    } else {
        n.chars().take(60).collect()
    }
}

/// An item in words.
pub fn describe(key: &str, value: Option<&str>) -> String {
    let name = value
        .and_then(|v| serde_json::from_str::<Value>(v).ok())
        .and_then(|v| {
            v.get("k")
                .and_then(Value::as_str)
                .or_else(|| {
                    v.get("brush")
                        .and_then(|b| b.get("name"))
                        .and_then(Value::as_str)
                })
                .or_else(|| v.get("name").and_then(Value::as_str))
                .map(str::to_string)
        });
    let (what, field) = match key.split_once('/') {
        Some(("s.keys", _)) => ("Shortcut", None),
        Some(("s.appPalettes", _)) => ("Palette", None),
        Some(("s.workspaces", _)) => ("Workspace", None),
        Some(("s.gamutMasks", _)) => ("Gamut mask", None),
        Some(("s.textStyles", _)) => ("Text style", None),
        Some(("s.gradientPresets", _)) => ("Gradient", None),
        Some(("s.gestureOn" | "s.gestureDo", _)) => ("Gesture", None),
        Some(("brush", _)) => ("Brush", None),
        Some(("picture", _)) => ("Brush picture", None),
        Some((f, _)) => ("Setting", Some(f.trim_start_matches("s."))),
        None => ("Setting", Some(key.trim_start_matches("s."))),
    };
    match (name, field) {
        (Some(n), _) => format!("{what}: {n}"),
        (None, Some(f)) => format!("{what}: {}", words(f)),
        (None, None) => what.to_string(),
    }
}

/// `zoomSpeed` → `zoom speed`.
fn words(camel: &str) -> String {
    let mut out = String::new();
    for c in camel.chars() {
        if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

// ── a sync ────────────────────────────────────────────────────────────────────────────

/// An item from the website.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Remote {
    pub key: String,
    pub value: Option<String>,
    pub hash: String,
    pub changed_at: u64,
    pub device: String,
}

/// What a sync decided: items to put in here, items to send, conflicts found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// put in here (None: delete)
    pub take: Vec<(String, Option<String>)>,
    /// sent: key, value (None: deleted), the version it's on, when it changed here
    pub send: Vec<(String, Option<String>, Option<String>, u64)>,
    pub conflicts: Vec<Conflict>,
}

/// Decides a sync: what came from the website (`remote`, changed since the last sync), what's
/// here now (`items`), and what was last in step (`k`). An item changed in one place goes the
/// other way; changed in both, the newer change wins and the other is a conflict.
pub fn plan(
    k: &Kept,
    items: &BTreeMap<String, String>,
    remote: &[Remote],
    device: &str,
    now: u64,
) -> Plan {
    let mut out = Plan::default();
    let here = |key: &str| items.get(key).map(|v| hash(v));
    let changed_here = |key: &str| {
        here(key) != k.seen.get(key).cloned() && !(here(key).is_none() && !k.seen.contains_key(key))
    };
    let mut handled = BTreeSet::new();
    for r in remote {
        handled.insert(r.key.clone());
        let theirs = r.value.as_ref().map(|_| r.hash.clone());
        if here(&r.key) == theirs {
            continue;
        }
        if !changed_here(&r.key) {
            out.take.push((r.key.clone(), r.value.clone()));
            continue;
        }
        // changed in both places: the newer wins
        let ours_at = k.touched.get(&r.key).copied().unwrap_or(now);
        let ours = items.get(&r.key).cloned();
        let what = describe(&r.key, ours.as_deref().or(r.value.as_deref()));
        if r.changed_at > ours_at {
            out.take.push((r.key.clone(), r.value.clone()));
            out.conflicts.push(Conflict {
                key: r.key.clone(),
                what,
                value: ours,
                from: "this computer".into(),
                kept_from: r.device.clone(),
                at: now,
            });
        } else {
            out.send
                .push((r.key.clone(), ours, theirs.or(Some(String::new())), ours_at));
            out.conflicts.push(Conflict {
                key: r.key.clone(),
                what,
                value: r.value.clone(),
                from: r.device.clone(),
                kept_from: device.to_string(),
                at: now,
            });
        }
    }
    let keys: BTreeSet<&String> = items.keys().chain(k.seen.keys()).collect();
    for key in keys {
        if handled.contains(key) || !changed_here(key) {
            continue;
        }
        out.send.push((
            key.clone(),
            items.get(key).cloned(),
            k.seen.get(key).cloned(),
            k.touched.get(key).copied().unwrap_or(now),
        ));
    }
    out
}

/// The website's answer to a change.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Outcome {
    key: String,
    ok: bool,
    hash: String,
    current: Option<Remote>,
    replaced: Option<Remote>,
}

/// What a sync found, for the window's thread to put in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Done {
    pub take: Vec<(String, Option<String>)>,
    pub conflicts: Vec<Conflict>,
    /// the site's time now, and each item's hash as it now stands
    pub since: u64,
    pub seen: BTreeMap<String, String>,
    pub sent: usize,
}

/// Why a sync didn't happen.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Unlinked,
    NotSubscribed,
    Other(String),
}

/// A sync with the website: what changed there since the last one, then the changes from
/// here. Runs off the window's thread; [`Done`] is put in on it.
pub fn sync(
    site: &str,
    token: &str,
    k: &Kept,
    items: &BTreeMap<String, String>,
    device: &str,
    now: u64,
) -> Result<Done, Problem> {
    let auth = format!("Bearer {token}");
    let agent = crate::community::agent(60);
    let status = |s: u16| match s {
        401 => Problem::Unlinked,
        403 => Problem::NotSubscribed,
        404 => Problem::Other("sync isn't open on krayumi.com yet".into()),
        s => Problem::Other(format!("krayumi.com said no ({s})")),
    };
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Changed {
        now: u64,
        items: Vec<Remote>,
    }
    let mut r = agent
        .get(&format!("{site}/api/app/sync?since={}", k.since))
        .header("authorization", &auth)
        .call()
        .map_err(|e| Problem::Other(format!("couldn't reach krayumi.com: {e}")))?;
    if r.status().as_u16() != 200 {
        return Err(status(r.status().as_u16()));
    }
    let changed: Changed = r
        .body_mut()
        .with_config()
        .limit(200 << 20)
        .read_json()
        .map_err(|e| Problem::Other(e.to_string()))?;
    let p = plan(k, items, &changed.items, device, now);
    let mut done = Done {
        take: p.take.clone(),
        conflicts: p.conflicts,
        since: changed.now,
        seen: k.seen.clone(),
        sent: 0,
    };
    for r in &changed.items {
        match &r.value {
            Some(_) => done.seen.insert(r.key.clone(), r.hash.clone()),
            None => done.seen.remove(&r.key),
        };
    }
    // (sent in batches the website takes)
    for batch in p.send.chunks(400) {
        let body = serde_json::json!({
            "device": device,
            "items": batch.iter().map(|(key, v, base, at)| serde_json::json!({
                "key": key, "value": v, "base": base, "changedAt": at
            })).collect::<Vec<_>>()
        });
        let mut r = agent
            .post(&format!("{site}/api/app/sync"))
            .header("authorization", &auth)
            .send_json(&body)
            .map_err(|e| Problem::Other(format!("couldn't reach krayumi.com: {e}")))?;
        if r.status().as_u16() != 200 {
            return Err(status(r.status().as_u16()));
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Pushed {
            now: u64,
            results: Vec<Outcome>,
        }
        let pushed: Pushed = r
            .body_mut()
            .with_config()
            .limit(200 << 20)
            .read_json()
            .map_err(|e| Problem::Other(e.to_string()))?;
        done.since = done.since.max(pushed.now);
        for o in pushed.results {
            if o.ok {
                if o.hash.is_empty() {
                    done.seen.remove(&o.key);
                } else {
                    done.seen.insert(o.key.clone(), o.hash.clone());
                }
                done.sent += 1;
                // (a newer change from here went over one from another computer: kept)
                if let Some(x) = o.replaced
                    && !done.conflicts.iter().any(|c| c.key == o.key)
                {
                    done.conflicts.push(Conflict {
                        key: o.key.clone(),
                        what: describe(&o.key, x.value.as_deref()),
                        value: x.value.clone(),
                        from: x.device.clone(),
                        kept_from: device.to_string(),
                        at: now,
                    });
                }
            } else if let Some(cur) = o.current {
                // (another computer's newer change came in between: it stays, ours is kept)
                let ours = items.get(&o.key).cloned();
                done.take.push((o.key.clone(), cur.value.clone()));
                match &cur.value {
                    Some(_) => done.seen.insert(o.key.clone(), cur.hash.clone()),
                    None => done.seen.remove(&o.key),
                };
                done.conflicts.retain(|c| c.key != o.key);
                done.conflicts.push(Conflict {
                    key: o.key.clone(),
                    what: describe(&o.key, ours.as_deref().or(cur.value.as_deref())),
                    value: ours,
                    from: "this computer".into(),
                    kept_from: cur.device.clone(),
                    at: now,
                });
            }
        }
    }
    Ok(done)
}

/// Puts a sync's items in: settings (a new [`Settings`] to use), My brushes and their
/// pictures (kept at once). Returns the settings.
pub fn take(s: &Settings, items: &[(String, Option<String>)]) -> Settings {
    let brushes: Vec<(String, Option<Value>)> = items
        .iter()
        .filter(|(k, _)| k.starts_with("brush/") || k.starts_with("picture/"))
        .map(|(k, v)| {
            (
                k.clone(),
                v.as_deref().and_then(|v| serde_json::from_str(v).ok()),
            )
        })
        .collect();
    if !brushes.is_empty() {
        crate::shell::engine::brushes::mine::take_synced(&brushes);
    }
    apply_settings(s, items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_become_items_and_come_back() {
        let mut s = Settings::default();
        s.keys.insert("Undo".into(), "Ctrl+Z".into());
        s.keys.insert("Redo".into(), "Ctrl+Y".into());
        s.app_palettes = vec![
            ("Dusk".into(), vec![("Sky".into(), "#203050".into())]),
            ("Sea".into(), vec![]),
        ];
        s.ui_scale = 1.5;
        let items = settings_items(&s);
        let undo = format!("s.keys/{}", key_part("Undo"));
        assert!(items.contains_key(&undo));
        assert!(items.contains_key(&format!("s.appPalettes/{}", key_part("Dusk"))));
        // per computer: never an item
        assert!(!items.keys().any(|k| k.starts_with("s.uiScale")));
        // one shortcut changed, one palette deleted, one added, on another computer
        let mut other = s.clone();
        other.keys.insert("Undo".into(), "Ctrl+Alt+Z".into());
        other.app_palettes.remove(1);
        other.app_palettes.push(("Moss".into(), vec![]));
        other.ui_scale = 1.0;
        let theirs = settings_items(&other);
        let changes: Vec<(String, Option<String>)> = theirs
            .iter()
            .filter(|(k, v)| items.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), Some(v.clone())))
            .chain(
                items
                    .keys()
                    .filter(|k| !theirs.contains_key(*k))
                    .map(|k| (k.clone(), None)),
            )
            .collect();
        let got = apply_settings(&s, &changes);
        assert_eq!(got.keys["Undo"], "Ctrl+Alt+Z");
        assert_eq!(got.keys["Redo"], "Ctrl+Y");
        let names: Vec<&str> = got.app_palettes.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["Dusk", "Moss"]);
        assert_eq!(got.ui_scale, 1.5, "this computer's own stays");
    }

    fn kept(seen: &BTreeMap<String, String>) -> Kept {
        Kept {
            seen: seen.iter().map(|(k, v)| (k.clone(), hash(v))).collect(),
            ..Default::default()
        }
    }

    fn remote(key: &str, value: Option<&str>, at: u64) -> Remote {
        Remote {
            key: key.into(),
            value: value.map(str::to_string),
            hash: value.map(hash).unwrap_or_default(),
            changed_at: at,
            device: "Laptop".into(),
        }
    }

    #[test]
    fn one_side_changed_goes_the_other_way_both_changed_the_newer_wins() {
        let before: BTreeMap<String, String> = [
            ("s.zoomSpeed".to_string(), "1".to_string()),
            ("s.theme".to_string(), "\"light\"".to_string()),
            ("s.accent".to_string(), "\"blue\"".to_string()),
        ]
        .into();
        let mut k = kept(&before);
        // here: the theme and the accent changed (the accent at 500)
        let mut now: BTreeMap<String, String> = before.clone();
        now.insert("s.theme".into(), "\"dark\"".into());
        now.insert("s.accent".into(), "\"red\"".into());
        k.touched.insert("s.accent".into(), 500);
        k.touched.insert("s.theme".into(), 500);
        // there: the zoom speed changed, and the accent too (at 900: newer)
        let there = [
            remote("s.zoomSpeed", Some("2"), 800),
            remote("s.accent", Some("\"green\""), 900),
        ];
        let p = plan(&k, &now, &there, "Desk", 1000);
        assert!(
            p.take
                .contains(&("s.zoomSpeed".to_string(), Some("2".to_string())))
        );
        assert!(
            p.take
                .contains(&("s.accent".to_string(), Some("\"green\"".to_string())))
        );
        assert_eq!(p.send.len(), 1, "the theme goes up");
        assert_eq!(p.send[0].0, "s.theme");
        // the accent clashed: ours kept, to bring back
        assert_eq!(p.conflicts.len(), 1);
        let c = &p.conflicts[0];
        assert_eq!(
            (c.value.as_deref(), c.kept_from.as_str()),
            (Some("\"red\""), "Laptop")
        );
        assert_eq!(c.what, "Setting: accent");
    }

    #[test]
    fn a_change_here_newer_than_theirs_goes_up_and_theirs_is_kept() {
        let before: BTreeMap<String, String> =
            [("s.theme".to_string(), "\"light\"".to_string())].into();
        let mut k = kept(&before);
        let mut now = before.clone();
        now.insert("s.theme".into(), "\"dark\"".into());
        k.touched.insert("s.theme".into(), 2000);
        let p = plan(
            &k,
            &now,
            &[remote("s.theme", Some("\"sepia\""), 1000)],
            "Desk",
            3000,
        );
        assert!(p.take.is_empty());
        assert_eq!(p.send[0].1.as_deref(), Some("\"dark\""));
        assert_eq!(p.conflicts[0].value.as_deref(), Some("\"sepia\""));
        assert_eq!(p.conflicts[0].from, "Laptop");
    }

    #[test]
    fn changes_are_noticed_when_they_happen() {
        let mut k = Kept::default();
        let a: BTreeMap<String, String> = [("s.theme".to_string(), "1".to_string())].into();
        look(&mut k, &a, 100);
        let b: BTreeMap<String, String> = [("s.theme".to_string(), "2".to_string())].into();
        look(&mut k, &b, 200);
        look(&mut k, &b, 300);
        assert_eq!(k.touched["s.theme"], 200);
        assert_eq!(
            describe("s.keys/x", Some(r#"{"k":"Undo","v":"Ctrl+Z"}"#)),
            "Shortcut: Undo"
        );
        assert_eq!(describe("s.zoomSpeed", None), "Setting: zoom speed");
    }
}
