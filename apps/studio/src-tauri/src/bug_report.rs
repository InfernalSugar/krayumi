//! Bug reports from the Studio (Help → Report a bug, and the bug button): sent to the
//! website, which files each as a GitHub issue (the website's `lib/server/bug-report.ts`;
//! the app holds no GitHub token). As the native app's (`apps/native/src/bug_report.rs`):
//!
//! - **Only when asked:** what the person typed, and the app's details only if they leave
//!   them on; never a project, a file path, a name or an email. The issue is public.
//! - **Offline:** a report that can't reach the website (no connection, the site down, too
//!   busy) is kept in the app's data folder (`bug-reports/`) and sent again a little after
//!   the next start. A report the website refuses isn't kept: the window says why.
//! - `KRAYUMI_BUG_URL` points it at another site (checks, a local website).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Where reports go.
pub const REPORT_URL: &str = "https://krayumi.com/api/bug-report";
/// How long after a start the kept reports are sent again.
pub const RETRY_AFTER: Duration = Duration::from_secs(45);

/// Where reports go: `KRAYUMI_BUG_URL`, or [`REPORT_URL`].
pub fn report_url() -> String {
    std::env::var("KRAYUMI_BUG_URL").unwrap_or_else(|_| REPORT_URL.into())
}

/// A report, as the website takes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub title: String,
    /// what happened
    pub what: String,
    /// how to make it happen again (may be empty)
    #[serde(default)]
    pub steps: String,
    /// the app's details (empty when the person left them out)
    #[serde(default)]
    pub app: BTreeMap<String, String>,
}

/// How a report went, for the window.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Outcome {
    /// filed as this issue
    Filed { number: u64, url: String },
    /// couldn't reach the website: kept, sent again later
    Kept,
    /// the website said no (why): not kept
    Refused { why: String },
}

/// What the website's answer means: its status and body.
pub fn outcome_of(status: u16, body: &str) -> Outcome {
    if (200..300).contains(&status) {
        #[derive(Deserialize)]
        struct Filed {
            number: u64,
            url: String,
        }
        // (taken, whatever the answer looked like)
        let f = serde_json::from_str::<Filed>(body).unwrap_or(Filed {
            number: 0,
            url: String::new(),
        });
        Outcome::Filed {
            number: f.number,
            url: f.url,
        }
    } else if status == 429 || status >= 500 {
        // busy, down or not set up yet: try again later
        Outcome::Kept
    } else {
        let why = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("The website refused it ({status})."));
        Outcome::Refused { why }
    }
}

/// Sends `r` to `url`; a report that couldn't get there is kept in `dir` for later (if it
/// can't be kept either, the window says so).
#[cfg(desktop)]
pub async fn send(url: &str, r: &Report, dir: &Path) -> Outcome {
    let outcome = post(url, r).await;
    if outcome == Outcome::Kept && keep(dir, r).is_err() {
        return Outcome::Refused {
            why: "You're offline, and it couldn't be kept to send later. Try again when you're online."
                .into(),
        };
    }
    outcome
}

/// Posts `r` to `url`: the website's answer (Kept: it couldn't get there).
#[cfg(desktop)]
async fn post(url: &str, r: &Report) -> Outcome {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("Krayumi-Studio/", env!("CARGO_PKG_VERSION")))
        .build();
    let Ok(client) = client else {
        return Outcome::Kept;
    };
    match client.post(url).json(r).send().await {
        Err(_) => Outcome::Kept,
        Ok(res) => {
            let status = res.status().as_u16();
            let body = res.text().await.unwrap_or_default();
            outcome_of(status, &body)
        }
    }
}

/// Keeps `r` in `dir` to send later.
pub fn keep(dir: &Path, r: &Report) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("{stamp}.json"));
    std::fs::write(&path, serde_json::to_vec_pretty(r).unwrap_or_default())?;
    Ok(path)
}

/// The reports waiting in `dir`, oldest first.
pub fn kept(dir: &Path) -> Vec<(PathBuf, Report)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<_> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| {
            let r = serde_json::from_slice::<Report>(&std::fs::read(&p).ok()?).ok()?;
            Some((p, r))
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// Sends the kept reports again; each one filed or refused is let go of, the rest stay.
#[cfg(desktop)]
pub async fn send_kept(url: &str, dir: &Path) -> usize {
    let mut filed = 0;
    for (path, r) in kept(dir) {
        // (let go of only once it's filed or refused: still offline, it stays as it is)
        match post(url, &r).await {
            Outcome::Filed { .. } => {
                filed += 1;
                let _ = std::fs::remove_file(&path);
            }
            Outcome::Refused { .. } => {
                let _ = std::fs::remove_file(&path);
            }
            // still offline: no use trying the others now
            Outcome::Kept => break,
        }
    }
    filed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_website_s_answers() {
        assert_eq!(
            outcome_of(200, r#"{"ok":true,"number":12,"url":"https://x/12"}"#),
            Outcome::Filed {
                number: 12,
                url: "https://x/12".into()
            }
        );
        assert_eq!(outcome_of(503, ""), Outcome::Kept);
        assert_eq!(outcome_of(429, ""), Outcome::Kept);
        assert_eq!(
            outcome_of(400, r#"{"message":"A report needs a title"}"#),
            Outcome::Refused {
                why: "A report needs a title".into()
            }
        );
        assert!(matches!(outcome_of(413, "nope"), Outcome::Refused { .. }));
    }

    #[test]
    fn kept_reports_come_back_oldest_first() {
        let dir = std::env::temp_dir().join(format!("krayumi-bugs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let r = |t: &str| Report {
            title: t.into(),
            what: "it broke".into(),
            steps: String::new(),
            app: BTreeMap::new(),
        };
        keep(&dir, &r("first")).unwrap();
        keep(&dir, &r("second")).unwrap();
        let k = kept(&dir);
        assert_eq!(
            k.iter().map(|(_, r)| r.title.as_str()).collect::<Vec<_>>(),
            ["first", "second"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
